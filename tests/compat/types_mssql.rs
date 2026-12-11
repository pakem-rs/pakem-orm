use crate::compat::connect_mssql_with_fixture;
use pakem_orm::{DB, IntoNativeBind};

#[tokio::test]
#[ignore = "Membutuhkan container SQL Server 2022 (MSSQL_TEST_URL)"]
async fn mssql_seven_checks_legacy_char_date_and_image() {
    let pool = connect_mssql_with_fixture().await;

    // 1. CHAR(10) berspasi kanan, DATE/DATETIME 1900-01-01, IMAGE dengan header OLE
    let ole_like = vec![0x15u8, 0x1C, 0x2F, 0x00, 0x42, 0x4D];
    DB::exec(
        &pool,
        "INSERT INTO dbo.posts (title, code, body, is_published, price, legacy_photo, legacy_date) VALUES (?, ?, ?, ?, ?, ?, ?)",
        vec![
            "MSSQL Legacy".into_native_bind(),
            "KODE1     ".into_native_bind(),
            "Isi panjang".into_native_bind(),
            1i64.into_native_bind(),
            "125000.50".into_native_bind(),
            ole_like.clone().into_native_bind(),
            "1900-01-01 00:00:00".into_native_bind(),
        ],
    )
    .await
    .expect("insert legacy mssql row");

    let rows = DB::raw(
        &pool,
        "SELECT title, code, legacy_photo, legacy_date FROM dbo.posts WHERE title = ?",
        ["MSSQL Legacy"],
    )
    .get()
    .await
    .expect("select legacy mssql row");
    assert_eq!(rows[0].string("title").expect("title"), "MSSQL Legacy");
    assert_eq!(
        rows[0].bytes("legacy_photo").expect("legacy_photo"),
        ole_like
    );
}
