//! # pakem-orm vs diesel vs sqlx-raw Benchmark
//!
//! Mirror dari skenario diesel_bench (diesel-rs/metrics):
//!   1. bench_trivial_query    — SELECT * FROM bench_users
//!   2. bench_medium_complex   — SELECT + WHERE + ORDER BY + LIMIT
//!   3. bench_insert           — INSERT N rows
//!   4. bench_loading_assoc    — users + posts (eager 2-query vs JOIN)
//!
//! Backend: SQLite (file per skenario, agar state bersih)
//!
//! Contestants:
//!   • pakem-orm  — Model::query(&DatabasePool).get().await
//!   • sqlx-raw   — sqlx::query_as() langsung ke AnyPool (baseline terbaik sqlx)
//!   • diesel     — sync r2d2 pool (setara diesel-async on SQLite — cara resmi diesel_bench)

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use diesel::prelude::*;
use diesel::r2d2::{ConnectionManager, Pool};
use pakem_orm::prelude::*;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use std::sync::Arc;
use std::time::Duration;
use tokio::runtime::Runtime;

// ─── Schema DDL ──────────────────────────────────────────────────────────────

const CREATE_USERS: &str = "
CREATE TABLE IF NOT EXISTS bench_users (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    name       TEXT    NOT NULL,
    hair_color TEXT,
    score      INTEGER NOT NULL DEFAULT 0
)";

const CREATE_POSTS: &str = "
CREATE TABLE IF NOT EXISTS bench_posts (
    id      INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL,
    title   TEXT    NOT NULL
)";

// ─── pakem-orm Models ────────────────────────────────────────────────────────

#[derive(Debug, Serialize, Deserialize, FromRow, Clone, Default, PakemModel)]
#[pakem(crate = "::pakem_orm")]
#[table("bench_users")]
pub struct BenchUser {
    pub id: i64,
    pub name: String,
    pub hair_color: Option<String>,
    pub score: i64,
}

#[derive(Debug, Serialize, Deserialize, FromRow, Clone, Default, PakemModel)]
#[pakem(crate = "::pakem_orm")]
#[table("bench_posts")]
pub struct BenchPost {
    pub id: i64,
    pub user_id: i64,
    pub title: String,
}

// ─── Diesel Schema & Models ──────────────────────────────────────────────────

diesel::table! {
    bench_users (id) {
        id -> Integer,
        name -> Text,
        hair_color -> Nullable<Text>,
        score -> Integer,
    }
}

diesel::table! {
    bench_posts (id) {
        id -> Integer,
        user_id -> Integer,
        title -> Text,
    }
}

diesel::allow_tables_to_appear_in_same_query!(bench_users, bench_posts);
diesel::joinable!(bench_posts -> bench_users (user_id));

#[derive(Queryable, Selectable, Debug)]
#[diesel(table_name = bench_users)]
pub struct DUser {
    pub id: i32,
    pub name: String,
    pub hair_color: Option<String>,
    pub score: i32,
}

#[derive(Queryable, Selectable, Debug)]
#[diesel(table_name = bench_posts)]
pub struct DPost {
    pub id: i32,
    pub user_id: i32,
    pub title: String,
}

#[derive(Insertable)]
#[diesel(table_name = bench_users)]
pub struct NewDUser<'a> {
    pub name: &'a str,
    pub hair_color: Option<&'a str>,
    pub score: i32,
}

#[derive(Insertable)]
#[diesel(table_name = bench_posts)]
pub struct NewDPost<'a> {
    pub user_id: i32,
    pub title: &'a str,
}

// ─── Pool Factories ──────────────────────────────────────────────────────────

type DieselPool = Pool<ConnectionManager<SqliteConnection>>;

/// Buat pakem DatabasePool ke file SQLite. Tiap tag unik → DB bersih.
async fn make_pakem_pool(path: &str) -> Arc<DatabasePool> {
    let url = format!("sqlite:{path}?mode=rwc");
    let pool = DatabasePool::connect(&url).await.expect("pakem pool");
    Arc::new(pool)
}

/// Buat Diesel r2d2 pool ke file SQLite yang sama.
fn make_diesel_pool(path: &str) -> Arc<DieselPool> {
    let manager = ConnectionManager::<SqliteConnection>::new(path);
    let pool = Pool::builder().max_size(4).build(manager).expect("diesel pool");
    Arc::new(pool)
}

/// Seed pakem pool: buat tabel + isi N baris.
async fn seed_pakem(pool: &DatabasePool, n: usize) {
    sqlx::query(CREATE_USERS)
        .execute(pool.raw_pool())
        .await
        .unwrap();
    sqlx::query(CREATE_POSTS)
        .execute(pool.raw_pool())
        .await
        .unwrap();
    for i in 0..n {
        let hair: Option<&str> = if i % 3 == 0 { Some("black") } else { None };
        sqlx::query("INSERT INTO bench_users (name, hair_color, score) VALUES (?, ?, ?)")
            .bind(format!("User {i}"))
            .bind(hair)
            .bind(i as i64)
            .execute(pool.raw_pool())
            .await
            .unwrap();
        sqlx::query("INSERT INTO bench_posts (user_id, title) VALUES (?, ?)")
            .bind(i as i64 + 1)
            .bind(format!("Post for user {i}"))
            .execute(pool.raw_pool())
            .await
            .unwrap();
    }
}

/// Seed diesel conn: buat tabel + isi N baris.
fn seed_diesel(conn: &mut SqliteConnection, n: usize) {
    diesel::sql_query(CREATE_USERS).execute(conn).unwrap();
    diesel::sql_query(CREATE_POSTS).execute(conn).unwrap();
    for i in 0..n {
        let hair: Option<&str> = if i % 3 == 0 { Some("black") } else { None };
        diesel::insert_into(bench_users::table)
            .values(&NewDUser { name: &format!("User {i}"), hair_color: hair, score: i as i32 })
            .execute(conn)
            .unwrap();
        diesel::insert_into(bench_posts::table)
            .values(&NewDPost { user_id: i as i32 + 1, title: &format!("Post for user {i}") })
            .execute(conn)
            .unwrap();
    }
}

// ─── Helpers ─────────────────────────────────────────────────────────────────

static SIZES: &[usize] = &[10, 100, 1_000];

fn db_path(tag: &str) -> String {
    let _ = std::fs::create_dir_all("target");
    let p = format!("target/bench_{tag}.sqlite");
    let _ = std::fs::remove_file(&p);
    let _ = std::fs::remove_file(format!("{p}-wal"));
    let _ = std::fs::remove_file(format!("{p}-shm"));
    p
}

// ─── Scenario 1: Trivial SELECT ALL ──────────────────────────────────────────

fn bench_trivial_query(c: &mut Criterion) {
    let rt = Runtime::new().unwrap();
    let mut group = c.benchmark_group("01_trivial_select");
    group.sample_size(50).measurement_time(Duration::from_secs(10));

    for &n in SIZES {
        // — pakem-orm (QueryBuilder / AnyPool) —
        let path_p = db_path(&format!("trvl_p{n}"));
        let pool_p: Arc<DatabasePool> = rt.block_on(async {
            let p = make_pakem_pool(&path_p).await;
            seed_pakem(&p, n).await;
            p
        });
        group.bench_with_input(BenchmarkId::new("pakem-orm", n), &n, |b, _| {
            let pool = pool_p.clone();
            b.to_async(&rt).iter(|| async {
                BenchUser::query(&pool).get().await.unwrap()
            });
        });

        // — pakem-native (NativeQueryBuilder / SqlitePool + positional decode) —
        group.bench_with_input(BenchmarkId::new("pakem-native", n), &n, |b, _| {
            let pool = pool_p.clone();
            b.to_async(&rt).iter(|| async {
                BenchUser::native(&pool).get().await.unwrap()
            });
        });

        // — sqlx-raw (native SqlitePool baseline) —
        let path_s = db_path(&format!("trvl_s{n}"));
        let pool_s: Arc<DatabasePool> = rt.block_on(async {
            let p = make_pakem_pool(&path_s).await;
            seed_pakem(&p, n).await;
            p
        });
        group.bench_with_input(BenchmarkId::new("sqlx-raw", n), &n, |b, _| {
            let pool = pool_s.clone();
            b.to_async(&rt).iter(|| async {
                sqlx::query_as::<_, BenchUser>(
                    "SELECT id, name, hair_color, score FROM bench_users",
                )
                .fetch_all(pool.sqlite_pool.as_ref().unwrap())
                .await
                .unwrap()
            });
        });

        // — diesel (r2d2 sync) —
        let path_d = db_path(&format!("trvl_d{n}"));
        let dp: Arc<DieselPool> = {
            let mut conn = SqliteConnection::establish(&path_d).unwrap();
            seed_diesel(&mut conn, n);
            make_diesel_pool(&path_d)
        };
        group.bench_with_input(BenchmarkId::new("diesel", n), &n, |b, _| {
            let pool = dp.clone();
            b.iter(|| {
                let mut conn = pool.get().unwrap();
                bench_users::table
                    .select(DUser::as_select())
                    .load::<DUser>(&mut conn)
                    .unwrap()
            });
        });
    }
    group.finish();
}

// ─── Scenario 2: Medium Complex SELECT ───────────────────────────────────────

fn bench_medium_complex(c: &mut Criterion) {
    let rt = Runtime::new().unwrap();
    let mut group = c.benchmark_group("02_medium_complex");
    group.sample_size(50).measurement_time(Duration::from_secs(10));

    for &n in SIZES {
        // — pakem-orm (QueryBuilder) —
        let path_p = db_path(&format!("med_p{n}"));
        let pool_p: Arc<DatabasePool> = rt.block_on(async {
            let p = make_pakem_pool(&path_p).await;
            seed_pakem(&p, n).await;
            p
        });
        group.bench_with_input(BenchmarkId::new("pakem-orm", n), &n, |b, _| {
            let pool = pool_p.clone();
            b.to_async(&rt).iter(|| async {
                BenchUser::query(&pool)
                    .where_col(BenchUser::SCORE.gt(10i64))
                    .order_by("name", "ASC")
                    .limit(100)
                    .offset(0)
                    .get()
                    .await
                    .unwrap()
            });
        });

        // — pakem-native (NativeQueryBuilder) —
        group.bench_with_input(BenchmarkId::new("pakem-native", n), &n, |b, _| {
            let pool = pool_p.clone();
            b.to_async(&rt).iter(|| async {
                BenchUser::native(&pool)
                    .where_col(BenchUser::SCORE.gt(10i64))
                    .order_col(BenchUser::NAME.asc())
                    .limit(100)
                    .offset(0)
                    .get()
                    .await
                    .unwrap()
            });
        });

        // — sqlx-raw (native SqlitePool) —
        let path_s = db_path(&format!("med_s{n}"));
        let pool_s: Arc<DatabasePool> = rt.block_on(async {
            let p = make_pakem_pool(&path_s).await;
            seed_pakem(&p, n).await;
            p
        });
        group.bench_with_input(BenchmarkId::new("sqlx-raw", n), &n, |b, _| {
            let pool = pool_s.clone();
            b.to_async(&rt).iter(|| async {
                sqlx::query_as::<_, BenchUser>(
                    "SELECT id, name, hair_color, score FROM bench_users \
                     WHERE score > 10 ORDER BY name ASC LIMIT 100 OFFSET 0",
                )
                .fetch_all(pool.sqlite_pool.as_ref().unwrap())
                .await
                .unwrap()
            });
        });

        // — diesel —
        let path_d = db_path(&format!("med_d{n}"));
        let dp: Arc<DieselPool> = {
            let mut conn = SqliteConnection::establish(&path_d).unwrap();
            seed_diesel(&mut conn, n);
            make_diesel_pool(&path_d)
        };
        group.bench_with_input(BenchmarkId::new("diesel", n), &n, |b, _| {
            let pool = dp.clone();
            b.iter(|| {
                let mut conn = pool.get().unwrap();
                bench_users::table
                    .select(DUser::as_select())
                    .filter(bench_users::score.gt(10))
                    .order(bench_users::name.asc())
                    .limit(100)
                    .offset(0)
                    .load::<DUser>(&mut conn)
                    .unwrap()
            });
        });
    }
    group.finish();
}

// ─── Scenario 3: INSERT N rows ────────────────────────────────────────────────

fn bench_insert(c: &mut Criterion) {
    let rt = Runtime::new().unwrap();
    let mut group = c.benchmark_group("03_insert");
    group.sample_size(30).measurement_time(Duration::from_secs(12));

    for &n in &[10usize, 100, 500] {
        // — pakem-orm —
        let path_p = db_path(&format!("ins_p{n}"));
        let pool_p: Arc<DatabasePool> = rt.block_on(async {
            let p = make_pakem_pool(&path_p).await;
            sqlx::query(CREATE_USERS).execute(p.raw_pool()).await.unwrap();
            p
        });
        group.bench_with_input(BenchmarkId::new("pakem-orm", n), &n, |b, &rows| {
            let pool = pool_p.clone();
            b.to_async(&rt).iter(|| async {
                for i in 0..rows {
                    BenchUser { id: 0, name: format!("U{i}"), hair_color: None, score: i as i64 }
                        .save(&pool)
                        .await
                        .unwrap();
                }
            });
        });

        // — sqlx-raw —
        let path_s = db_path(&format!("ins_s{n}"));
        let pool_s: Arc<DatabasePool> = rt.block_on(async {
            let p = make_pakem_pool(&path_s).await;
            sqlx::query(CREATE_USERS).execute(p.raw_pool()).await.unwrap();
            p
        });
        group.bench_with_input(BenchmarkId::new("sqlx-raw", n), &n, |b, &rows| {
            let pool = pool_s.clone();
            b.to_async(&rt).iter(|| async {
                for i in 0..rows {
                    sqlx::query(
                        "INSERT INTO bench_users (name, hair_color, score) VALUES (?, ?, ?)",
                    )
                    .bind(format!("U{i}"))
                    .bind(Option::<String>::None)
                    .bind(i as i64)
                    .execute(pool.raw_pool())
                    .await
                    .unwrap();
                }
            });
        });

        // — diesel —
        let path_d = db_path(&format!("ins_d{n}"));
        let dp: Arc<DieselPool> = {
            let mut conn = SqliteConnection::establish(&path_d).unwrap();
            diesel::sql_query(CREATE_USERS).execute(&mut conn).unwrap();
            make_diesel_pool(&path_d)
        };
        group.bench_with_input(BenchmarkId::new("diesel", n), &n, |b, &rows| {
            let pool = dp.clone();
            b.iter(|| {
                let mut conn = pool.get().unwrap();
                for i in 0..rows {
                    diesel::insert_into(bench_users::table)
                        .values(&NewDUser {
                            name: &format!("U{i}"),
                            hair_color: None,
                            score: i as i32,
                        })
                        .execute(&mut conn)
                        .unwrap();
                }
            });
        });
    }
    group.finish();
}

// ─── Scenario 4: Loading Associations ────────────────────────────────────────

fn bench_loading_associations(c: &mut Criterion) {
    let rt = Runtime::new().unwrap();
    let mut group = c.benchmark_group("04_loading_associations");
    group.sample_size(40).measurement_time(Duration::from_secs(10));

    for &n in SIZES {
        // — pakem-orm (eager 2-query batch IN) —
        let path_p = db_path(&format!("assoc_p{n}"));
        let pool_p: Arc<DatabasePool> = rt.block_on(async {
            let p = make_pakem_pool(&path_p).await;
            seed_pakem(&p, n).await;
            p
        });
        group.bench_with_input(BenchmarkId::new("pakem-orm", n), &n, |b, _| {
            let pool = pool_p.clone();
            b.to_async(&rt).iter(|| async {
                // 1) Ambil semua user
                let users: Vec<BenchUser> = BenchUser::query(&pool).get().await.unwrap();
                // 2) Eager load posts via batch IN (sama seperti with("posts"))
                if !users.is_empty() {
                    let ids: Vec<i64> = users.iter().map(|u| u.id).collect();
                    let placeholders = ids.iter().map(|_| "?").collect::<Vec<_>>().join(", ");
                    let sql = format!(
                        "SELECT id, user_id, title FROM bench_posts WHERE user_id IN ({placeholders})"
                    );
                    let mut q = sqlx::query_as::<_, BenchPost>(&sql);
                    for id in &ids { q = q.bind(*id); }
                    let _ = q.fetch_all(pool.raw_pool()).await.unwrap();
                }
                users
            });
        });

        // — sqlx-raw (LEFT JOIN) —
        let path_s = db_path(&format!("assoc_s{n}"));
        let pool_s: Arc<DatabasePool> = rt.block_on(async {
            let p = make_pakem_pool(&path_s).await;
            seed_pakem(&p, n).await;
            p
        });
        group.bench_with_input(BenchmarkId::new("sqlx-raw", n), &n, |b, _| {
            let pool = pool_s.clone();
            b.to_async(&rt).iter(|| async {
                sqlx::query(
                    "SELECT u.id, u.name, u.hair_color, u.score, p.id, p.title \
                     FROM bench_users u LEFT JOIN bench_posts p ON p.user_id = u.id",
                )
                .fetch_all(pool.raw_pool())
                .await
                .unwrap()
            });
        });

        // — diesel (LEFT JOIN) —
        let path_d = db_path(&format!("assoc_d{n}"));
        let dp: Arc<DieselPool> = {
            let mut conn = SqliteConnection::establish(&path_d).unwrap();
            seed_diesel(&mut conn, n);
            make_diesel_pool(&path_d)
        };
        group.bench_with_input(BenchmarkId::new("diesel", n), &n, |b, _| {
            let pool = dp.clone();
            b.iter(|| {
                let mut conn = pool.get().unwrap();
                bench_users::table
                    .left_join(bench_posts::table)
                    .select((DUser::as_select(), Option::<DPost>::as_select()))
                    .load::<(DUser, Option<DPost>)>(&mut conn)
                    .unwrap()
            });
        });
    }
    group.finish();
}

// ─── Main ─────────────────────────────────────────────────────────────────────

criterion_group!(
    benches,
    bench_trivial_query,
    bench_medium_complex,
    bench_insert,
    bench_loading_associations
);
criterion_main!(benches);
