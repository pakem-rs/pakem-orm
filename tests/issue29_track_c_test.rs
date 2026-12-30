use pakem_orm::cond::{date_next_day_bound, date_start_bound};
use pakem_orm::connection::DatabasePool;
use pakem_orm::transaction::Transaction;

#[test]
fn date_bounds_handle_year_rollover_leap_year_and_invalid_dates() {
    assert_eq!(date_start_bound("2026-12-01").unwrap(), "2026-12-01 00:00:00");
    assert_eq!(
        date_start_bound("2026-12-01 14:30:00").unwrap(),
        "2026-12-01 00:00:00"
    );
    // Year rollover
    assert_eq!(
        date_next_day_bound("2026-12-31").unwrap(),
        "2027-01-01 00:00:00"
    );
    // Leap year Feb 29 -> Mar 1
    assert_eq!(
        date_next_day_bound("2024-02-29").unwrap(),
        "2024-03-01 00:00:00"
    );
    // Non-leap Feb 28 -> Mar 1
    assert_eq!(
        date_next_day_bound("2025-02-28").unwrap(),
        "2025-03-01 00:00:00"
    );
    // Invalid date rejected without panic
    assert!(date_next_day_bound("2025-02-29").is_err());
    assert!(date_start_bound("not-a-date").is_err());
}

#[tokio::test]
async fn table_query_builder_half_open_date_and_any_like_sqlite() {
    let pool = DatabasePool::connect("sqlite::memory:")
        .await
        .expect("sqlite memory pool");
    let sqlx_pool = pool.sqlite().expect("sqlite pool");
    sqlx::query(
        "CREATE TABLE transaksi (id INTEGER PRIMARY KEY, tanggal TEXT, no_spj TEXT, nama_suplier TEXT)",
    )
    .execute(sqlx_pool)
    .await
    .unwrap();
    for (id, tgl, spj, sup) in [
        (1, "2026-11-30 23:59:59", "SPJ-001", "PT Obat Sehat"),
        (2, "2026-12-01 00:00:00", "SPJ-002", "CV Alkes"),
        (3, "2026-12-31 23:59:59.997", "OBAT-003", "CV Medika"),
        (4, "2027-01-01 00:00:00", "SPJ-004", "PT Obat Baru"),
    ] {
        sqlx::query("INSERT INTO transaksi (id, tanggal, no_spj, nama_suplier) VALUES (?, ?, ?, ?)")
            .bind(id)
            .bind(tgl)
            .bind(spj)
            .bind(sup)
            .execute(sqlx_pool)
            .await
            .unwrap();
    }

    let tx = Transaction::from_sqlite(sqlx_pool.begin().await.unwrap());
    let rows = tx
        .table("transaksi")
        .where_date_between("tanggal", "2026-12-01", "2026-12-31")
        .where_any_like(&["no_spj", "nama_suplier"], "%OBAT%")
        .get()
        .await
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].int("id").unwrap(), 3);

    // where_date_gte only
    let gte_rows = tx
        .table("transaksi")
        .where_date_gte("tanggal", "2026-12-31")
        .get()
        .await
        .unwrap();
    assert_eq!(gte_rows.len(), 2);

    // where_date_lte only
    let lte_rows = tx
        .table("transaksi")
        .where_date_lte("tanggal", "2026-12-01")
        .get()
        .await
        .unwrap();
    assert_eq!(lte_rows.len(), 2);

    // Empty columns slice is a safe no-op
    let all_rows = tx
        .table("transaksi")
        .where_any_like(&[], "%OBAT%")
        .get()
        .await
        .unwrap();
    assert_eq!(all_rows.len(), 4);

    // Invalid date records error instead of panicking
    let err = tx
        .table("transaksi")
        .where_date_lte("tanggal", "2026-13-45")
        .get()
        .await;
    assert!(err.is_err());
}
