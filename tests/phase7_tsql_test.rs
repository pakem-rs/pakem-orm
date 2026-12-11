use pakem_derive::PakemModel;
use pakem_orm::{DB, DatabaseKind, DatabasePool, string_agg};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PakemModel)]
#[pakem(table = "pegawai", crate = "::pakem_orm")]
struct PegawaiTsql {
    pub id: i64,
    pub kd_pegawai: String,
    pub nama: String,
    pub dept: String,
}

#[test]
fn wp6_string_agg_compiles_for_all_dialects() {
    let expr = string_agg(PegawaiTsql::NAMA, ",");
    assert_eq!(
        expr.compile(DatabaseKind::Mssql, &[], None, true)
            .expect("mssql")
            .0,
        "STRING_AGG(nama, ?)"
    );
    assert_eq!(
        expr.compile(DatabaseKind::Postgres, &[], None, true)
            .expect("pg")
            .0,
        "STRING_AGG(nama, ?)"
    );
    assert_eq!(
        expr.compile(DatabaseKind::MySql, &[], None, true)
            .expect("mysql")
            .0,
        "GROUP_CONCAT(nama SEPARATOR ?)"
    );
    assert_eq!(
        expr.compile(DatabaseKind::Sqlite, &[], None, true)
            .expect("sqlite")
            .0,
        "GROUP_CONCAT(nama, ?)"
    );
}

#[tokio::test]
async fn wp6_tsql_top_hint_cte_apply_and_string_agg_sqlite() {
    #[cfg(feature = "any-fallback")]
    sqlx::any::install_default_drivers();
    let pool = DatabasePool::connect("sqlite:file:phase7_tsql_test?mode=memory&cache=shared")
        .await
        .expect("connect sqlite memory");

    DB::exec(
        &pool,
        "CREATE TABLE pegawai (id INTEGER PRIMARY KEY AUTOINCREMENT, kd_pegawai TEXT NOT NULL, nama TEXT NOT NULL, dept TEXT NOT NULL)",
        (),
    )
    .await
    .expect("create table");

    DB::exec(
        &pool,
        "INSERT INTO pegawai (kd_pegawai, nama, dept) VALUES (?, ?, ?), (?, ?, ?), (?, ?, ?)",
        [
            "P01", "Ani", "IT", "P02", "Budi", "IT", "P03", "Citra", "HR",
        ],
    )
    .await
    .expect("seed");

    // 1. top(n) on SQLite emits LIMIT n and returns at most n rows
    let top2 = PegawaiTsql::query(&pool)
        .top(2)
        .order_col(PegawaiTsql::ID.asc())
        .get()
        .await
        .expect("top 2");
    assert_eq!(top2.len(), 2);
    assert_eq!(top2[0].nama, "Ani");

    // 2. with_cte executes cleanly on SQLite
    let sub_it = PegawaiTsql::query(&pool).where_col(PegawaiTsql::DEPT.eq("IT"));
    let via_cte = PegawaiTsql::query(&pool)
        .with_cte("it_staff", sub_it)
        .where_col(PegawaiTsql::DEPT.eq("IT"))
        .get()
        .await
        .expect("cte query");
    assert_eq!(via_cte.len(), 2);

    // 3. outer_apply_sub / cross_apply_sub & table_hint SQL generation
    let sub_latest = PegawaiTsql::query(&pool).top(1);
    let apply_sql = PegawaiTsql::query(&pool)
        .table_hint("NOLOCK")
        .outer_apply_sub(sub_latest, "latest_p")
        .to_sql();
    assert!(apply_sql.contains("LEFT JOIN LATERAL"));
    assert!(apply_sql.contains("latest_p"));

    // Invalid table hint must be rejected
    let invalid_hint = PegawaiTsql::query(&pool)
        .table_hint("NOLOCK; DROP TABLE pegawai")
        .get()
        .await;
    assert!(invalid_hint.is_err());

    // 4. select_expr with string_agg
    let agg_sql = PegawaiTsql::query(&pool)
        .select_expr(string_agg(PegawaiTsql::NAMA, ","), Some("daftar_nama"))
        .where_col(PegawaiTsql::DEPT.eq("IT"))
        .to_sql();
    assert!(
        agg_sql.contains("GROUP_CONCAT(pegawai.nama, ?) AS \"daftar_nama\""),
        "unexpected agg_sql: {agg_sql}"
    );
}
