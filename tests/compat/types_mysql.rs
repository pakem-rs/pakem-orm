use crate::compat::connect_mysql_with_fixture;
use pakem_derive::PakemModel;
use pakem_orm::{DB, IntoNativeBind};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PakemModel)]
#[pakem(table = "events", crate = "::pakem_orm")]
struct EventMysqlCompat {
    #[primary_key]
    pub id: i64,
    pub title: String,
    pub date_start: Option<String>,
    pub date_end: Option<String>,
    pub time_start: Option<String>,
    pub time_end: Option<String>,
    pub published_at: Option<String>,
    pub created_at: Option<String>,
}

// Kasus regresi Issue #1 (proyek thegege): QueryBuilder::get() pada MySQL gagal untuk
// kolom DATE, TIME, DATETIME, TIMESTAMP, dan BIGINT UNSIGNED pada jalur sqlx::Any.
#[tokio::test]
#[ignore = "Membutuhkan container MySQL 8.4 / MariaDB 11.7 (MYSQL_TEST_URL)"]
async fn mysql_issue1_date_time_datetime_timestamp_bigint_unsigned() {
    let pool = connect_mysql_with_fixture().await;

    let ev = EventMysqlCompat {
        id: 0,
        title: "Pakem Conf Issue1 🚀".to_string(),
        date_start: Some("2026-12-11".to_string()),
        date_end: Some("2026-12-12".to_string()),
        time_start: Some("09:30:00".to_string()),
        time_end: Some("25:00:00".to_string()),
        published_at: Some("2026-12-11 09:30:00".to_string()),
        created_at: None,
    };
    let created = EventMysqlCompat::create(&pool, ev)
        .await
        .expect("EventMysqlCompat::create on MySQL");
    assert!(created.id > 0);

    DB::exec(
        &pool,
        "INSERT INTO events (title, date_start, time_start, published_at) VALUES (?, ?, ?, ?)",
        vec![
            "Raw Null Event".into_native_bind(),
            Option::<String>::None.into_native_bind(),
            Option::<String>::None.into_native_bind(),
            Option::<String>::None.into_native_bind(),
        ],
    )
    .await
    .expect("raw insert null event on MySQL");

    let via_query = EventMysqlCompat::query(&pool)
        .where_eq("title", "Pakem Conf Issue1 🚀")
        .get()
        .await
        .expect("EventMysqlCompat::query on MySQL must succeed");
    assert!(!via_query.is_empty());
    assert_eq!(via_query[0].date_start.as_deref(), Some("2026-12-11"));
    assert_eq!(via_query[0].time_start.as_deref(), Some("09:30:00"));
    assert_eq!(via_query[0].time_end.as_deref(), Some("25:00:00"));

    let via_native = EventMysqlCompat::native(&pool)
        .where_col(EventMysqlCompat::TITLE.eq("Pakem Conf Issue1 🚀"))
        .get()
        .await
        .expect("EventMysqlCompat::native on MySQL must succeed");
    assert!(!via_native.is_empty());

    let via_raw = DB::raw(
        &pool,
        "SELECT id, title, date_start, time_start, published_at FROM events WHERE title = ?",
        ["Pakem Conf Issue1 🚀"],
    )
    .get()
    .await
    .expect("DB::raw on MySQL must succeed");
    assert_eq!(
        via_raw[0].string("date_start").expect("date_start"),
        "2026-12-11"
    );

    let null_rows = EventMysqlCompat::query(&pool)
        .where_null("date_start")
        .get()
        .await
        .expect("where_null on MySQL");
    assert!(!null_rows.is_empty());
}

#[tokio::test]
#[ignore = "Membutuhkan container MySQL 8.4 / MariaDB 11.7 (MYSQL_TEST_URL)"]
async fn mysql_seven_checks_posts_and_boundaries() {
    let pool = connect_mysql_with_fixture().await;

    // Uji DECIMAL eksak, ENUM, SET, JSON, BLOB 2MB, UTF-8 4-byte emoji
    let big_blob = vec![0xCDu8; 2 * 1024 * 1024];
    let long_body = "B".repeat(20_000);
    DB::exec(
        &pool,
        "INSERT INTO posts (title, body, is_published, views, rating, price, status, tags, meta, attachment, uuid) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        vec![
            "Judul Emoji 🔥".into_native_bind(),
            long_body.as_str().into_native_bind(),
            1i64.into_native_bind(),
            4294967295i64.into_native_bind(),
            4.5f64.into_native_bind(),
            "0.10".into_native_bind(),
            "published".into_native_bind(),
            "rust,orm".into_native_bind(),
            r#"{"lang":"rust","v":8}"#.into_native_bind(),
            big_blob.into_native_bind(),
            "550e8400-e29b-41d4-a716-446655440000".into_native_bind(),
        ],
    )
    .await
    .expect("insert post on MySQL");

    let rows = DB::raw(
        &pool,
        "SELECT title, is_published, views, price, status, tags, meta, uuid FROM posts WHERE title = ?",
        ["Judul Emoji 🔥"],
    )
    .get()
    .await
    .expect("select post on MySQL");
    assert_eq!(rows[0].string("price").expect("price"), "0.10");
    assert_eq!(rows[0].string("status").expect("status"), "published");
    assert_eq!(rows[0].int("views").expect("views"), 4294967295i64);
}
