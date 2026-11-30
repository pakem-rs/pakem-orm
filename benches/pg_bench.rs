//! # pakem-orm vs diesel-async vs sqlx-raw (PostgreSQL Benchmark)
//!
//! Mirror dari skenario `diesel_bench` (diesel-rs/metrics) pada PostgreSQL
//! dengan koneksi async murni (Tokio + TCP, tanpa `libpq`):
//!   1. `01_pg_trivial_select`        — SELECT * FROM pg_bench_users
//!   2. `02_pg_medium_complex`        — SELECT + WHERE + ORDER BY + LIMIT + OFFSET
//!   3. `03_pg_insert`                — INSERT N rows
//!   4. `04_pg_loading_associations`  — users + posts (eager batch IN vs LEFT JOIN)
//!
//! Cara menjalankan:
//!   1. Jalankan PostgreSQL (mis. via Docker):
//!      `docker run --name pakem-pg -e POSTGRES_PASSWORD=postgres -e POSTGRES_DB=pakem_bench -p 5432:5432 -d postgres:16`
//!   2. Set env `DATABASE_URL` (opsional, default: `postgres://postgres:postgres@localhost:5432/pakem_bench`):
//!      `$env:DATABASE_URL="postgres://postgres:postgres@localhost:5432/pakem_bench"`
//!   3. Jalankan benchmark:
//!      `cargo bench --bench pg_bench --features postgres`

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use diesel::prelude::*;
use diesel_async::RunQueryDsl;
use diesel_async::pooled_connection::AsyncDieselConnectionManager;
use diesel_async::pooled_connection::deadpool::Pool as DieselAsyncPool;
use pakem_orm::prelude::*;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use std::sync::Arc;
use std::time::Duration;
use tokio::runtime::Runtime;

// ─── Schema DDL ──────────────────────────────────────────────────────────────

const DROP_TABLES: &str = "
DROP TABLE IF EXISTS pg_bench_posts;
DROP TABLE IF EXISTS pg_bench_users;
";

const CREATE_USERS: &str = "
CREATE TABLE IF NOT EXISTS pg_bench_users (
    id         BIGSERIAL PRIMARY KEY,
    name       TEXT      NOT NULL,
    hair_color TEXT,
    score      BIGINT    NOT NULL DEFAULT 0
)";

const CREATE_POSTS: &str = "
CREATE TABLE IF NOT EXISTS pg_bench_posts (
    id      BIGSERIAL PRIMARY KEY,
    user_id BIGINT    NOT NULL,
    title   TEXT      NOT NULL
)";

// ─── pakem-orm Models ────────────────────────────────────────────────────────

#[derive(Debug, Serialize, Deserialize, FromRow, Clone, Default, PakemModel)]
#[pakem(crate = "::pakem_orm")]
#[table("pg_bench_users")]
pub struct PgBenchUser {
    pub id: i64,
    pub name: String,
    pub hair_color: Option<String>,
    pub score: i64,
}

#[derive(Debug, Serialize, Deserialize, FromRow, Clone, Default, PakemModel)]
#[pakem(crate = "::pakem_orm")]
#[table("pg_bench_posts")]
pub struct PgBenchPost {
    pub id: i64,
    pub user_id: i64,
    pub title: String,
}

// ─── Diesel Schema & Models ──────────────────────────────────────────────────

diesel::table! {
    pg_bench_users (id) {
        id -> BigInt,
        name -> Text,
        hair_color -> Nullable<Text>,
        score -> BigInt,
    }
}

diesel::table! {
    pg_bench_posts (id) {
        id -> BigInt,
        user_id -> BigInt,
        title -> Text,
    }
}

diesel::allow_tables_to_appear_in_same_query!(pg_bench_users, pg_bench_posts);
diesel::joinable!(pg_bench_posts -> pg_bench_users (user_id));

#[derive(Queryable, Selectable, Debug)]
#[diesel(table_name = pg_bench_users)]
pub struct DUser {
    pub id: i64,
    pub name: String,
    pub hair_color: Option<String>,
    pub score: i64,
}

#[derive(Queryable, Selectable, Debug)]
#[diesel(table_name = pg_bench_posts)]
pub struct DPost {
    pub id: i64,
    pub user_id: i64,
    pub title: String,
}

#[derive(Insertable)]
#[diesel(table_name = pg_bench_users)]
pub struct NewDUser<'a> {
    pub name: &'a str,
    pub hair_color: Option<&'a str>,
    pub score: i64,
}

// ─── Helpers ─────────────────────────────────────────────────────────────────

static SIZES: &[usize] = &[10, 100, 1_000];

fn database_url() -> String {
    std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://postgres:postgres@localhost:5432/pakem_bench".to_string())
}

async fn make_pakem_pool(url: &str) -> Arc<DatabasePool> {
    let pool = DatabasePool::connect(url)
        .await
        .unwrap_or_else(|e| {
            panic!(
                "Gagal terhubung ke PostgreSQL ({url}): {e}\n\
                 Pastikan PostgreSQL aktif dan env DATABASE_URL sudah diset."
            )
        });
    Arc::new(pool)
}

fn make_diesel_async_pool(url: &str) -> Arc<DieselAsyncPool<diesel_async::AsyncPgConnection>> {
    let config = AsyncDieselConnectionManager::<diesel_async::AsyncPgConnection>::new(url);
    let pool = DieselAsyncPool::builder(config)
        .max_size(8)
        .build()
        .expect("diesel-async deadpool");
    Arc::new(pool)
}

async fn reset_and_seed(pool: &DatabasePool, n: usize) {
    let pg = pool.pg_pool.as_ref().expect("pg_pool harus tersedia");
    sqlx::raw_sql(DROP_TABLES).execute(pg).await.unwrap();
    sqlx::query(CREATE_USERS).execute(pg).await.unwrap();
    sqlx::query(CREATE_POSTS).execute(pg).await.unwrap();

    for i in 0..n {
        let hair: Option<&str> = if i % 3 == 0 { Some("black") } else { None };
        let row: (i64,) = sqlx::query_as(
            "INSERT INTO pg_bench_users (name, hair_color, score) VALUES ($1, $2, $3) RETURNING id",
        )
        .bind(format!("User {i}"))
        .bind(hair)
        .bind(i as i64)
        .fetch_one(pg)
        .await
        .unwrap();

        sqlx::query("INSERT INTO pg_bench_posts (user_id, title) VALUES ($1, $2)")
            .bind(row.0)
            .bind(format!("Post for user {i}"))
            .execute(pg)
            .await
            .unwrap();
    }
}

async fn reset_empty_users(pool: &DatabasePool) {
    let pg = pool.pg_pool.as_ref().expect("pg_pool harus tersedia");
    sqlx::raw_sql(DROP_TABLES).execute(pg).await.unwrap();
    sqlx::query(CREATE_USERS).execute(pg).await.unwrap();
    sqlx::query(CREATE_POSTS).execute(pg).await.unwrap();
}

// ─── Scenario 1: Trivial SELECT ALL ──────────────────────────────────────────

fn bench_pg_trivial_query(c: &mut Criterion) {
    let rt = Runtime::new().unwrap();
    let url = database_url();
    let pool_p = rt.block_on(make_pakem_pool(&url));
    let pool_d = make_diesel_async_pool(&url);

    let mut group = c.benchmark_group("01_pg_trivial_select");
    group.sample_size(50).measurement_time(Duration::from_secs(10));

    for &n in SIZES {
        rt.block_on(reset_and_seed(&pool_p, n));

        // — pakem-orm (QueryBuilder / AnyPool) —
        group.bench_with_input(BenchmarkId::new("pakem-orm", n), &n, |b, _| {
            let pool = pool_p.clone();
            b.to_async(&rt)
                .iter(|| async { PgBenchUser::query(&pool).get().await.unwrap() });
        });

        // — pakem-native (NativeQueryBuilder / PgPool + positional decode) —
        group.bench_with_input(BenchmarkId::new("pakem-native", n), &n, |b, _| {
            let pool = pool_p.clone();
            b.to_async(&rt)
                .iter(|| async { PgBenchUser::native(&pool).get().await.unwrap() });
        });

        // — sqlx-raw (native PgPool baseline) —
        group.bench_with_input(BenchmarkId::new("sqlx-raw", n), &n, |b, _| {
            let pool = pool_p.clone();
            b.to_async(&rt).iter(|| async {
                sqlx::query_as::<_, PgBenchUser>(
                    "SELECT id, name, hair_color, score FROM pg_bench_users",
                )
                .fetch_all(pool.pg_pool.as_ref().unwrap())
                .await
                .unwrap()
            });
        });

        // — diesel-async (AsyncPgConnection + deadpool) —
        group.bench_with_input(BenchmarkId::new("diesel-async", n), &n, |b, _| {
            let pool = pool_d.clone();
            b.to_async(&rt).iter(|| async {
                let mut conn = pool.get().await.unwrap();
                pg_bench_users::table
                    .select(DUser::as_select())
                    .load::<DUser>(&mut conn)
                    .await
                    .unwrap()
            });
        });
    }
    group.finish();
}

// ─── Scenario 2: Medium Complex SELECT ───────────────────────────────────────

fn bench_pg_medium_complex(c: &mut Criterion) {
    let rt = Runtime::new().unwrap();
    let url = database_url();
    let pool_p = rt.block_on(make_pakem_pool(&url));
    let pool_d = make_diesel_async_pool(&url);

    let mut group = c.benchmark_group("02_pg_medium_complex");
    group.sample_size(50).measurement_time(Duration::from_secs(10));

    for &n in SIZES {
        rt.block_on(reset_and_seed(&pool_p, n));

        // — pakem-orm —
        group.bench_with_input(BenchmarkId::new("pakem-orm", n), &n, |b, _| {
            let pool = pool_p.clone();
            b.to_async(&rt).iter(|| async {
                PgBenchUser::query(&pool)
                    .where_col(PgBenchUser::SCORE.gt(10i64))
                    .order_by("name", "ASC")
                    .limit(100)
                    .offset(0)
                    .get()
                    .await
                    .unwrap()
            });
        });

        // — pakem-native —
        group.bench_with_input(BenchmarkId::new("pakem-native", n), &n, |b, _| {
            let pool = pool_p.clone();
            b.to_async(&rt).iter(|| async {
                PgBenchUser::native(&pool)
                    .where_col(PgBenchUser::SCORE.gt(10i64))
                    .order_col(PgBenchUser::NAME.asc())
                    .limit(100)
                    .offset(0)
                    .get()
                    .await
                    .unwrap()
            });
        });

        // — sqlx-raw —
        group.bench_with_input(BenchmarkId::new("sqlx-raw", n), &n, |b, _| {
            let pool = pool_p.clone();
            b.to_async(&rt).iter(|| async {
                sqlx::query_as::<_, PgBenchUser>(
                    "SELECT id, name, hair_color, score FROM pg_bench_users \
                     WHERE score > $1 ORDER BY name ASC LIMIT $2 OFFSET $3",
                )
                .bind(10i64)
                .bind(100i64)
                .bind(0i64)
                .fetch_all(pool.pg_pool.as_ref().unwrap())
                .await
                .unwrap()
            });
        });

        // — diesel-async —
        group.bench_with_input(BenchmarkId::new("diesel-async", n), &n, |b, _| {
            let pool = pool_d.clone();
            b.to_async(&rt).iter(|| async {
                let mut conn = pool.get().await.unwrap();
                pg_bench_users::table
                    .select(DUser::as_select())
                    .filter(pg_bench_users::score.gt(10))
                    .order(pg_bench_users::name.asc())
                    .limit(100)
                    .offset(0)
                    .load::<DUser>(&mut conn)
                    .await
                    .unwrap()
            });
        });
    }
    group.finish();
}

// ─── Scenario 3: INSERT N rows ────────────────────────────────────────────────

fn bench_pg_insert(c: &mut Criterion) {
    let rt = Runtime::new().unwrap();
    let url = database_url();
    let pool_p = rt.block_on(make_pakem_pool(&url));
    let pool_d = make_diesel_async_pool(&url);

    let mut group = c.benchmark_group("03_pg_insert");
    group.sample_size(30).measurement_time(Duration::from_secs(12));

    for &n in &[10usize, 100, 500] {
        rt.block_on(reset_empty_users(&pool_p));

        // — pakem-orm —
        group.bench_with_input(BenchmarkId::new("pakem-orm", n), &n, |b, &rows| {
            let pool = pool_p.clone();
            b.to_async(&rt).iter(|| async {
                for i in 0..rows {
                    PgBenchUser {
                        id: 0,
                        name: format!("U{i}"),
                        hair_color: None,
                        score: i as i64,
                    }
                    .save(&pool)
                    .await
                    .unwrap();
                }
            });
        });

        // — sqlx-raw —
        group.bench_with_input(BenchmarkId::new("sqlx-raw", n), &n, |b, &rows| {
            let pool = pool_p.clone();
            b.to_async(&rt).iter(|| async {
                let pg = pool.pg_pool.as_ref().unwrap();
                for i in 0..rows {
                    sqlx::query(
                        "INSERT INTO pg_bench_users (name, hair_color, score) VALUES ($1, $2, $3)",
                    )
                    .bind(format!("U{i}"))
                    .bind(Option::<String>::None)
                    .bind(i as i64)
                    .execute(pg)
                    .await
                    .unwrap();
                }
            });
        });

        // — diesel-async —
        group.bench_with_input(BenchmarkId::new("diesel-async", n), &n, |b, &rows| {
            let pool = pool_d.clone();
            b.to_async(&rt).iter(|| async {
                let mut conn = pool.get().await.unwrap();
                for i in 0..rows {
                    let name = format!("U{i}");
                    diesel::insert_into(pg_bench_users::table)
                        .values(&NewDUser {
                            name: &name,
                            hair_color: None,
                            score: i as i64,
                        })
                        .execute(&mut conn)
                        .await
                        .unwrap();
                }
            });
        });
    }
    group.finish();
}

// ─── Scenario 4: Loading Associations ────────────────────────────────────────

fn bench_pg_loading_associations(c: &mut Criterion) {
    let rt = Runtime::new().unwrap();
    let url = database_url();
    let pool_p = rt.block_on(make_pakem_pool(&url));
    let pool_d = make_diesel_async_pool(&url);

    let mut group = c.benchmark_group("04_pg_loading_associations");
    group.sample_size(40).measurement_time(Duration::from_secs(10));

    for &n in SIZES {
        rt.block_on(reset_and_seed(&pool_p, n));

        // — pakem-native (eager 2-query via ANY($1)) —
        group.bench_with_input(BenchmarkId::new("pakem-native", n), &n, |b, _| {
            let pool = pool_p.clone();
            b.to_async(&rt).iter(|| async {
                let users: Vec<PgBenchUser> = PgBenchUser::native(&pool).get().await.unwrap();
                if !users.is_empty() {
                    let ids: Vec<i64> = users.iter().map(|u| u.id).collect();
                    let _posts: Vec<PgBenchPost> = sqlx::query_as(
                        "SELECT id, user_id, title FROM pg_bench_posts WHERE user_id = ANY($1)",
                    )
                    .bind(&ids)
                    .fetch_all(pool.pg_pool.as_ref().unwrap())
                    .await
                    .unwrap();
                }
                users
            });
        });

        // — sqlx-raw (LEFT JOIN) —
        group.bench_with_input(BenchmarkId::new("sqlx-raw", n), &n, |b, _| {
            let pool = pool_p.clone();
            b.to_async(&rt).iter(|| async {
                sqlx::query(
                    "SELECT u.id, u.name, u.hair_color, u.score, p.id, p.title \
                     FROM pg_bench_users u LEFT JOIN pg_bench_posts p ON p.user_id = u.id",
                )
                .fetch_all(pool.pg_pool.as_ref().unwrap())
                .await
                .unwrap()
            });
        });

        // — diesel-async (LEFT JOIN) —
        group.bench_with_input(BenchmarkId::new("diesel-async", n), &n, |b, _| {
            let pool = pool_d.clone();
            b.to_async(&rt).iter(|| async {
                let mut conn = pool.get().await.unwrap();
                pg_bench_users::table
                    .left_join(pg_bench_posts::table)
                    .select((DUser::as_select(), Option::<DPost>::as_select()))
                    .load::<(DUser, Option<DPost>)>(&mut conn)
                    .await
                    .unwrap()
            });
        });
    }
    group.finish();
}

// ─── Main ─────────────────────────────────────────────────────────────────────

criterion_group!(
    benches,
    bench_pg_trivial_query,
    bench_pg_medium_complex,
    bench_pg_insert,
    bench_pg_loading_associations
);
criterion_main!(benches);
