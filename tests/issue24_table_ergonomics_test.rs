use pakem_orm::cond::Value;
use pakem_orm::connection::DatabasePool;
use pakem_orm::expr::cast;
use pakem_orm::facade::DB;
use pakem_orm::native::{IntoNativeBind, NativeBind};

async fn setup_spj_sqlite() -> DatabasePool {
    let pool = DatabasePool::connect("sqlite::memory:").await.unwrap();
    DB::exec(
        &pool,
        "CREATE TABLE ap_suplier (kdsuplier TEXT PRIMARY KEY, nama_detail TEXT NOT NULL)",
        (),
    )
    .await
    .unwrap();
    DB::exec(
        &pool,
        "CREATE TABLE users (username TEXT PRIMARY KEY, name TEXT NOT NULL, kode_pegawai INTEGER NOT NULL)",
        (),
    )
    .await
    .unwrap();
    DB::exec(
        &pool,
        "CREATE TABLE pegawai (kode_pegawai TEXT PRIMARY KEY, nip TEXT NOT NULL)",
        (),
    )
    .await
    .unwrap();
    DB::exec(
        &pool,
        "CREATE TABLE ap_spj_header (no_spj TEXT PRIMARY KEY, kode_suplier TEXT NOT NULL, created_by TEXT NOT NULL, tanggal_spj TEXT NOT NULL, total INTEGER NOT NULL)",
        (),
    )
    .await
    .unwrap();

    DB::exec(
        &pool,
        "INSERT INTO ap_suplier (kdsuplier, nama_detail) VALUES (?, ?), (?, ?)",
        ["S01", "PT Medika", "S02", "CV Farmasi"],
    )
    .await
    .unwrap();
    DB::exec(
        &pool,
        "INSERT INTO users (username, name, kode_pegawai) VALUES (?, ?, ?)",
        [
            "budi".into_native_bind(),
            "Budi Santoso".into_native_bind(),
            101i64.into_native_bind(),
        ],
    )
    .await
    .unwrap();
    DB::exec(
        &pool,
        "INSERT INTO pegawai (kode_pegawai, nip) VALUES (?, ?)",
        ["101", "199001012020121001"],
    )
    .await
    .unwrap();
    DB::exec(
        &pool,
        "INSERT INTO ap_spj_header (no_spj, kode_suplier, created_by, tanggal_spj, total) VALUES (?, ?, ?, ?, ?)",
        [
            "SPJ-001".into_native_bind(),
            "S01".into_native_bind(),
            "budi".into_native_bind(),
            "2026-03-15".into_native_bind(),
            1_500_000i64.into_native_bind(),
        ],
    )
    .await
    .unwrap();
    DB::exec(
        &pool,
        "INSERT INTO ap_spj_header (no_spj, kode_suplier, created_by, tanggal_spj, total) VALUES (?, ?, ?, ?, ?)",
        [
            "SPJ-002".into_native_bind(),
            "S02".into_native_bind(),
            "budi".into_native_bind(),
            "2026-03-15".into_native_bind(),
            2_500_000i64.into_native_bind(),
        ],
    )
    .await
    .unwrap();
    DB::exec(
        &pool,
        "INSERT INTO ap_spj_header (no_spj, kode_suplier, created_by, tanggal_spj, total) VALUES (?, ?, ?, ?, ?)",
        [
            "SPJ-003".into_native_bind(),
            "S01".into_native_bind(),
            "budi".into_native_bind(),
            "2025-11-20".into_native_bind(),
            500_000i64.into_native_bind(),
        ],
    )
    .await
    .unwrap();

    pool
}

#[tokio::test]
async fn issue24_table_aliases_join_cast_date_filters_and_chained_order_by() {
    let pool = setup_spj_sqlite().await;
    let tx = pool.begin_transaction().await.unwrap();

    let rows = tx
        .table("ap_spj_header as spj_h")
        .select("spj_h.no_spj, sp.nama_detail as nama_suplier, u.name as created_by, p.nip as nip")
        .join("ap_suplier as sp", "spj_h.kode_suplier", "sp.kdsuplier")
        .left_join("users u", "spj_h.created_by", "u.username")
        .left_join(
            "pegawai as p",
            cast("u.kode_pegawai", "TEXT"),
            "p.kode_pegawai",
        )
        .where_year("spj_h.tanggal_spj", 2026)
        .where_month("spj_h.tanggal_spj", 3)
        .where_date("spj_h.tanggal_spj", "2026-03-15")
        .order_by("spj_h.tanggal_spj", "DESC")
        .order_by("spj_h.no_spj", "DESC")
        .get()
        .await
        .unwrap();

    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].string("no_spj").unwrap(), "SPJ-002");
    assert_eq!(rows[0].string("nama_suplier").unwrap(), "CV Farmasi");
    assert_eq!(rows[0].string("created_by").unwrap(), "Budi Santoso");
    assert_eq!(rows[0].string("nip").unwrap(), "199001012020121001");
    assert_eq!(rows[1].string("no_spj").unwrap(), "SPJ-001");

    tx.commit().await.unwrap();
}

#[tokio::test]
async fn issue24_table_or_where_where_group_and_where_raw() {
    let pool = setup_spj_sqlite().await;
    let tx = pool.begin_transaction().await.unwrap();

    let q = tx
        .table("ap_spj_header as spj_h")
        .join("ap_suplier sp", "spj_h.kode_suplier", "sp.kdsuplier")
        .where_year("spj_h.tanggal_spj", 2026)
        .where_group(|g| {
            g.where_like("spj_h.no_spj", "%001%")
                .or_where("sp.nama_detail", "LIKE", "%Farmasi%")
        })
        .where_raw("spj_h.total >= ?", [Value::Int(1_000_000)])
        .order_by("spj_h.no_spj", "ASC");

    let sql = q.to_sql().unwrap();
    assert!(
        sql.contains("ORDER BY spj_h.no_spj ASC"),
        "Unexpected SQL: {sql}"
    );
    assert!(
        sql.contains("(spj_h.no_spj LIKE ? OR sp.nama_detail LIKE ?)"),
        "Expected grouped OR in SQL: {sql}"
    );

    let rows = q.get().await.unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].string("no_spj").unwrap(), "SPJ-001");
    assert_eq!(rows[1].string("no_spj").unwrap(), "SPJ-002");

    // Juga cek or_where langsung di level top
    let rows_or = tx
        .table("ap_spj_header")
        .where_eq("no_spj", "SPJ-001")
        .or_where("no_spj", "=", "SPJ-003")
        .order_by("no_spj", "ASC")
        .get()
        .await
        .unwrap();
    assert_eq!(rows_or.len(), 2);

    tx.commit().await.unwrap();
}

#[tokio::test]
async fn issue24_db_raw_accepts_non_static_local_string() {
    let pool = setup_spj_sqlite().await;

    let mut where_parts: Vec<&'static str> = vec!["1 = 1"];
    let mut binds: Vec<NativeBind<'_>> = Vec::new();
    let filter_supplier = Some("S01");
    if let Some(kode) = filter_supplier {
        where_parts.push("kode_suplier = ?");
        binds.push(kode.into_native_bind());
    }
    let dynamic_sql = format!(
        "SELECT no_spj, total FROM ap_spj_header WHERE {} ORDER BY no_spj ASC",
        where_parts.join(" AND ")
    );

    let rows = DB::raw(&pool, &dynamic_sql, binds).get().await.unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].string("no_spj").unwrap(), "SPJ-001");
    assert_eq!(rows[1].string("no_spj").unwrap(), "SPJ-003");
}
