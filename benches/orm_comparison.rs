use criterion::{Criterion, black_box, criterion_group, criterion_main};
use pakem_orm::prelude::*;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

// ============================================================================
// 1. Pakem ORM & Raw SQLx Model
// ============================================================================

#[derive(Debug, Serialize, Deserialize, FromRow, Clone, Default, PakemModel)]
#[pakem(table = "bench_users", crate = "::pakem_orm")]
pub struct BenchUser {
    pub id: i64,
    pub name: String,
    pub email: String,
    pub score: i64,
    pub is_active: i64,
}

// ============================================================================
// 2. SeaORM Entity
// ============================================================================

mod sea_user {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
    #[sea_orm(table_name = "bench_users")]
    pub struct Model {
        #[sea_orm(primary_key)]
        pub id: i64,
        pub name: String,
        pub email: String,
        pub score: i64,
        pub is_active: i64,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}

// ============================================================================
// 3. Diesel / Diesel-Async Schema & Model
// ============================================================================

mod diesel_schema {
    diesel::table! {
        bench_users (id) {
            id -> BigInt,
            name -> Text,
            email -> Text,
            score -> BigInt,
            is_active -> BigInt,
        }
    }
}

#[derive(diesel::Queryable, diesel::Selectable, Debug, Clone)]
#[diesel(table_name = diesel_schema::bench_users)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct DieselUser {
    pub id: i64,
    pub name: String,
    pub email: String,
    pub score: i64,
    pub is_active: i64,
}

#[derive(diesel::Insertable)]
#[diesel(table_name = diesel_schema::bench_users)]
pub struct NewDieselUser<'a> {
    pub name: &'a str,
    pub email: &'a str,
    pub score: i64,
    pub is_active: i64,
}

// ============================================================================
// Setup Helpers
// ============================================================================

const CREATE_TABLE_SQL: &str = "
    CREATE TABLE bench_users (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        name TEXT NOT NULL,
        email TEXT NOT NULL,
        score INTEGER NOT NULL,
        is_active INTEGER NOT NULL
    )
";

async fn seed_sqlx(pool: &sqlx::SqlitePool, count: i64) {
    sqlx::query(CREATE_TABLE_SQL).execute(pool).await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    for i in 1..=count {
        sqlx::query(
            "INSERT INTO bench_users (name, email, score, is_active) VALUES (?1, ?2, ?3, ?4)",
        )
        .bind(format!("User {}", i))
        .bind(format!("user{}@example.com", i))
        .bind((i * 7) % 100)
        .bind(if i % 2 == 0 { 1i64 } else { 0i64 })
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
}

async fn setup_diesel_async(
    count: i64,
) -> diesel_async::sync_connection_wrapper::SyncConnectionWrapper<diesel::SqliteConnection> {
    use diesel_async::{AsyncConnection, RunQueryDsl};

    let mut conn = diesel_async::sync_connection_wrapper::SyncConnectionWrapper::<
        diesel::SqliteConnection,
    >::establish(":memory:")
    .await
    .unwrap();
    diesel::sql_query(CREATE_TABLE_SQL)
        .execute(&mut conn)
        .await
        .unwrap();
    for i in 1..=count {
        let name = format!("User {}", i);
        let email = format!("user{}@example.com", i);
        diesel::insert_into(diesel_schema::bench_users::table)
            .values(NewDieselUser {
                name: &name,
                email: &email,
                score: (i * 7) % 100,
                is_active: if i % 2 == 0 { 1i64 } else { 0i64 },
            })
            .execute(&mut conn)
            .await
            .unwrap();
    }
    conn
}

// ============================================================================
// Benchmark Suite
// ============================================================================

fn bench_orm_comparison(c: &mut Criterion) {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();

    const SEED_ROWS: i64 = 1000;

    // 1. Pakem ORM Native + Raw SQLx pool (sqlite::memory:, max_connections=1 — apples-to-apples dengan SeaORM)
    let pakem_pool = rt.block_on(async {
        let pool = DatabasePool::connect("sqlite::memory:").await.unwrap();
        let sqlite = pool.sqlite_pool.as_ref().unwrap();
        seed_sqlx(sqlite, SEED_ROWS).await;
        pool
    });
    let raw_sqlite = pakem_pool.sqlite_pool.as_ref().unwrap().clone();

    // 1b. Pakem ORM QueryBuilder pool (AnyPool + SqlitePool berbagi cache=shared)
    let pakem_qb_pool = rt.block_on(async {
        let pool = DatabasePool::connect("sqlite:file:pakem_qb_mem?mode=memory&cache=shared")
            .await
            .unwrap();
        let sqlite = pool.sqlite_pool.as_ref().unwrap();
        seed_sqlx(sqlite, SEED_ROWS).await;
        pool
    });

    // 2. SeaORM pool (wrapping its own SQLite in-memory pool)
    let sea_db = rt.block_on(async {
        let sqlite = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        seed_sqlx(&sqlite, SEED_ROWS).await;
        sea_orm::SqlxSqliteConnector::from_sqlx_sqlite_pool(sqlite)
    });

    // 3. Diesel-Async connection (SyncConnectionWrapper<SqliteConnection>)
    let diesel_conn = std::sync::Arc::new(tokio::sync::Mutex::new(
        rt.block_on(setup_diesel_async(SEED_ROWS)),
    ));

    // ------------------------------------------------------------------------
    // Group 1: Single SELECT by Primary Key (id = 42)
    // ------------------------------------------------------------------------
    {
        let mut group = c.benchmark_group("1_select_by_id");

        group.bench_function("sqlx_raw", |b| {
            b.to_async(&rt).iter(|| async {
                let row: BenchUser = sqlx::query_as::<_, BenchUser>(
                    "SELECT id, name, email, score, is_active FROM bench_users WHERE id = ?1 LIMIT 1",
                )
                .bind(42i64)
                .fetch_one(&raw_sqlite)
                .await
                .unwrap();
                black_box(row);
            });
        });

        group.bench_function("pakem_orm_native", |b| {
            b.to_async(&rt).iter(|| async {
                let row = BenchUser::native(&pakem_pool)
                    .where_col(BenchUser::ID.eq(42i64))
                    .first()
                    .await
                    .unwrap();
                black_box(row);
            });
        });

        group.bench_function("pakem_orm_query_builder", |b| {
            b.to_async(&rt).iter(|| async {
                let row = BenchUser::query(&pakem_qb_pool)
                    .where_eq("id", 42i64)
                    .first()
                    .await
                    .unwrap();
                black_box(row);
            });
        });

        group.bench_function("sea_orm", |b| {
            use sea_orm::EntityTrait;
            b.to_async(&rt).iter(|| async {
                let row = sea_user::Entity::find_by_id(42i64)
                    .one(&sea_db)
                    .await
                    .unwrap();
                black_box(row);
            });
        });

        group.bench_function("diesel_async", |b| {
            use diesel::prelude::*;
            use diesel_async::RunQueryDsl;
            b.to_async(&rt).iter(|| async {
                let mut conn = diesel_conn.lock().await;
                let row: DieselUser = diesel_schema::bench_users::table
                    .find(42i64)
                    .select(DieselUser::as_select())
                    .first(&mut *conn)
                    .await
                    .unwrap();
                black_box(row);
            });
        });

        group.finish();
    }

    // ------------------------------------------------------------------------
    // Group 2: Filtered + Ordered + LIMIT 50
    // ------------------------------------------------------------------------
    {
        let mut group = c.benchmark_group("2_select_filtered_limit_50");

        group.bench_function("sqlx_raw", |b| {
            b.to_async(&rt).iter(|| async {
                let rows: Vec<BenchUser> = sqlx::query_as::<_, BenchUser>(
                    "SELECT id, name, email, score, is_active FROM bench_users WHERE is_active = ?1 AND score >= ?2 ORDER BY score DESC LIMIT 50",
                )
                .bind(1i64)
                .bind(50i64)
                .fetch_all(&raw_sqlite)
                .await
                .unwrap();
                black_box(rows);
            });
        });

        group.bench_function("pakem_orm_native", |b| {
            b.to_async(&rt).iter(|| async {
                let rows = BenchUser::native(&pakem_pool)
                    .where_col(BenchUser::IS_ACTIVE.eq(1i64))
                    .where_col(BenchUser::SCORE.gte(50i64))
                    .order_col(BenchUser::SCORE.desc())
                    .limit(50)
                    .get()
                    .await
                    .unwrap();
                black_box(rows);
            });
        });

        group.bench_function("pakem_orm_query_builder", |b| {
            b.to_async(&rt).iter(|| async {
                let rows = BenchUser::query(&pakem_qb_pool)
                    .where_eq("is_active", 1i64)
                    .where_col(BenchUser::SCORE.gte(50i64))
                    .order_by("score", "DESC")
                    .limit(50)
                    .get()
                    .await
                    .unwrap();
                black_box(rows);
            });
        });

        group.bench_function("sea_orm", |b| {
            use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect};
            b.to_async(&rt).iter(|| async {
                let rows = sea_user::Entity::find()
                    .filter(sea_user::Column::IsActive.eq(1i64))
                    .filter(sea_user::Column::Score.gte(50i64))
                    .order_by_desc(sea_user::Column::Score)
                    .limit(50)
                    .all(&sea_db)
                    .await
                    .unwrap();
                black_box(rows);
            });
        });

        group.bench_function("diesel_async", |b| {
            use diesel::prelude::*;
            use diesel_async::RunQueryDsl;
            b.to_async(&rt).iter(|| async {
                let mut conn = diesel_conn.lock().await;
                let rows: Vec<DieselUser> = diesel_schema::bench_users::table
                    .filter(diesel_schema::bench_users::is_active.eq(1i64))
                    .filter(diesel_schema::bench_users::score.ge(50i64))
                    .order(diesel_schema::bench_users::score.desc())
                    .limit(50)
                    .select(DieselUser::as_select())
                    .load(&mut *conn)
                    .await
                    .unwrap();
                black_box(rows);
            });
        });

        group.finish();
    }

    // ------------------------------------------------------------------------
    // Group 3: Fetch All 1,000 Rows (Decode Overhead)
    // ------------------------------------------------------------------------
    {
        let mut group = c.benchmark_group("3_select_all_1000");

        group.bench_function("sqlx_raw", |b| {
            b.to_async(&rt).iter(|| async {
                let rows: Vec<BenchUser> = sqlx::query_as::<_, BenchUser>(
                    "SELECT id, name, email, score, is_active FROM bench_users",
                )
                .fetch_all(&raw_sqlite)
                .await
                .unwrap();
                black_box(rows);
            });
        });

        group.bench_function("pakem_orm_native", |b| {
            b.to_async(&rt).iter(|| async {
                let rows = BenchUser::native(&pakem_pool).get().await.unwrap();
                black_box(rows);
            });
        });

        group.bench_function("pakem_orm_query_builder", |b| {
            b.to_async(&rt).iter(|| async {
                let rows = BenchUser::query(&pakem_qb_pool).get().await.unwrap();
                black_box(rows);
            });
        });

        group.bench_function("sea_orm", |b| {
            use sea_orm::EntityTrait;
            b.to_async(&rt).iter(|| async {
                let rows = sea_user::Entity::find().all(&sea_db).await.unwrap();
                black_box(rows);
            });
        });

        group.bench_function("diesel_async", |b| {
            use diesel::prelude::*;
            use diesel_async::RunQueryDsl;
            b.to_async(&rt).iter(|| async {
                let mut conn = diesel_conn.lock().await;
                let rows: Vec<DieselUser> = diesel_schema::bench_users::table
                    .select(DieselUser::as_select())
                    .load(&mut *conn)
                    .await
                    .unwrap();
                black_box(rows);
            });
        });

        group.finish();
    }

    // ------------------------------------------------------------------------
    // Group 4: Single INSERT (Separate clean tables per ORM)
    // ------------------------------------------------------------------------
    {
        let mut group = c.benchmark_group("4_insert_single_row");

        group.bench_function("sqlx_raw", |b| {
            b.to_async(&rt).iter(|| async {
                let res = sqlx::query(
                    "INSERT INTO bench_users (name, email, score, is_active) VALUES (?1, ?2, ?3, ?4)",
                )
                .bind("New User")
                .bind("new@example.com")
                .bind(88i64)
                .bind(1i64)
                .execute(&raw_sqlite)
                .await
                .unwrap();
                black_box(res.last_insert_rowid());
            });
        });

        group.bench_function("pakem_orm_save", |b| {
            b.to_async(&rt).iter(|| async {
                let id = BenchUser {
                    id: 0,
                    name: "New User".to_string(),
                    email: "new@example.com".to_string(),
                    score: 88,
                    is_active: 1,
                }
                .save(&pakem_pool)
                .await
                .unwrap();
                black_box(id);
            });
        });

        group.bench_function("sea_orm", |b| {
            use sea_orm::{ActiveModelTrait, Set};
            b.to_async(&rt).iter(|| async {
                let model = sea_user::ActiveModel {
                    name: Set("New User".to_owned()),
                    email: Set("new@example.com".to_owned()),
                    score: Set(88),
                    is_active: Set(1),
                    ..Default::default()
                };
                let res = model.insert(&sea_db).await.unwrap();
                black_box(res.id);
            });
        });

        group.bench_function("diesel_async", |b| {
            use diesel_async::RunQueryDsl;
            b.to_async(&rt).iter(|| async {
                let mut conn = diesel_conn.lock().await;
                let res = diesel::insert_into(diesel_schema::bench_users::table)
                    .values(NewDieselUser {
                        name: "New User",
                        email: "new@example.com",
                        score: 88,
                        is_active: 1,
                    })
                    .execute(&mut *conn)
                    .await
                    .unwrap();
                black_box(res);
            });
        });

        group.finish();
    }
}

criterion_group!(benches, bench_orm_comparison);
criterion_main!(benches);
