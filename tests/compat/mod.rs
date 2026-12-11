use pakem_orm::{DB, DatabasePool};

pub const SQLITE_FIXTURE: &str = include_str!("fixtures/pakem_sqlite.sql");
#[allow(dead_code)]
pub const MYSQL_FIXTURE: &str = include_str!("fixtures/pakem_mysql.sql");
#[allow(dead_code)]
pub const PG_FIXTURE: &str = include_str!("fixtures/pakem_pg.sql");
#[allow(dead_code)]
pub const MSSQL_FIXTURE: &str = include_str!("fixtures/pakem_mssql.sql");

pub async fn connect_sqlite_with_fixture() -> DatabasePool {
    let pool = DatabasePool::connect("sqlite::memory:")
        .await
        .expect("connect sqlite memory");
    for stmt in SQLITE_FIXTURE.split(';') {
        let trimmed = stmt.trim();
        if trimmed.is_empty() {
            continue;
        }
        DB::exec(&pool, trimmed, ())
            .await
            .unwrap_or_else(|e| panic!("sqlite fixture failed on `{}`: {:?}", trimmed, e));
    }
    pool
}

#[cfg(feature = "mysql-tests")]
pub async fn connect_mysql_with_fixture() -> DatabasePool {
    let url = std::env::var("MYSQL_TEST_URL")
        .unwrap_or_else(|_| "mysql://root:password@127.0.0.1:3306/pakem_test".to_string());
    let pool = DatabasePool::connect(&url).await.expect("connect mysql");
    for stmt in MYSQL_FIXTURE.split(';') {
        let trimmed = stmt.trim();
        if trimmed.is_empty() {
            continue;
        }
        DB::exec(&pool, trimmed, ())
            .await
            .unwrap_or_else(|e| panic!("mysql fixture failed on `{}`: {:?}", trimmed, e));
    }
    pool
}

#[cfg(feature = "pg-tests")]
pub async fn connect_pg_with_fixture() -> DatabasePool {
    let url = std::env::var("PG_TEST_URL")
        .unwrap_or_else(|_| "postgres://postgres:password@127.0.0.1:5432/pakem_test".to_string());
    let pool = DatabasePool::connect(&url).await.expect("connect postgres");
    for stmt in PG_FIXTURE.split(';') {
        let trimmed = stmt.trim();
        if trimmed.is_empty() {
            continue;
        }
        DB::exec(&pool, trimmed, ())
            .await
            .unwrap_or_else(|e| panic!("pg fixture failed on `{}`: {:?}", trimmed, e));
    }
    pool
}

#[cfg(feature = "mssql-tests")]
pub async fn connect_mssql_with_fixture() -> DatabasePool {
    let url = std::env::var("MSSQL_TEST_URL").unwrap_or_else(|_| {
        "sqlserver://sa:PakemStrong!Pass2026@127.0.0.1:1433;database=master;encrypt=DANGER_PLAINTEXT;trustServerCertificate=true".to_string()
    });
    let pool = DatabasePool::connect(&url).await.expect("connect mssql");
    for stmt in MSSQL_FIXTURE.split(';') {
        let trimmed = stmt.trim();
        if trimmed.is_empty() {
            continue;
        }
        DB::exec(&pool, trimmed, ())
            .await
            .unwrap_or_else(|e| panic!("mssql fixture failed on `{}`: {:?}", trimmed, e));
    }
    pool
}

/// Makro `type_case!` menghasilkan satu test per tipe dan backend dari satu deklarasi.
#[macro_export]
macro_rules! type_case {
    (sqlite, $name:ident, $sql_type:expr, $sql_literal:expr, $expected:expr) => {
        #[tokio::test]
        async fn $name() {
            let pool = $crate::compat::connect_sqlite_with_fixture().await;
            let create_sql: &'static str = concat!(
                "CREATE TABLE tc_",
                stringify!($name),
                " (id INTEGER PRIMARY KEY AUTOINCREMENT, v ",
                $sql_type,
                " NULL)"
            );
            pakem_orm::DB::exec(&pool, create_sql, ())
                .await
                .expect("create type_case table");
            let insert_sql: &'static str = concat!(
                "INSERT INTO tc_",
                stringify!($name),
                " (v) VALUES (",
                $sql_literal,
                ")"
            );
            pakem_orm::DB::exec(&pool, insert_sql, ())
                .await
                .expect("insert type_case value");
            let select_sql: &'static str = concat!(
                "SELECT CAST(v AS TEXT) AS v_txt FROM tc_",
                stringify!($name),
                " LIMIT 1"
            );
            let rows = pakem_orm::DB::raw(&pool, select_sql, ())
                .get()
                .await
                .expect("select type_case value");
            let actual = rows[0].opt_str("v_txt").map(str::to_string);
            assert_eq!(actual.as_deref(), $expected);
        }
    };
}

/// Harness test terisolasi berbasis `BEGIN` + `SAVEPOINT` dengan rollback otomatis saat selesai.
pub async fn with_savepoint_test<F, Fut>(pool: &DatabasePool, name: &str, f: F)
where
    F: FnOnce(pakem_orm::Transaction) -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    let tx = pool.begin().await.expect("begin transaction");
    tx.savepoint(name).await.expect("create savepoint");
    f(tx.clone()).await;
    tx.rollback_to(name).await.expect("rollback to savepoint");
    tx.rollback().await.expect("rollback transaction");
}
