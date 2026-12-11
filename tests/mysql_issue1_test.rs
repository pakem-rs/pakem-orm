use pakem_derive::PakemModel;
use pakem_orm::{DB, DatabasePool, Model};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PakemModel)]
#[pakem(table = "events", crate = "::pakem_orm")]
struct EventIssue1 {
    #[primary_key]
    pub id: i64,
    pub title: String,
    pub date_start: Option<String>,
    pub time_start: Option<String>,
    pub published_at: Option<String>,
    pub created_at: Option<String>,
}

#[test]
fn issue1_mysql_date_time_timestamp_model_compiles_for_query_and_native() {
    assert_eq!(EventIssue1::TABLE, "events");
    assert!(EventIssue1::COLUMNS.contains(&"date_start"));
    assert!(EventIssue1::COLUMNS.contains(&"time_start"));
    assert!(EventIssue1::COLUMNS.contains(&"published_at"));
}

#[tokio::test]
#[ignore = "Membutuhkan container MySQL / MYSQL_TEST_URL"]
async fn issue1_mysql_native_pool_handles_date_time_datetime_timestamp_bigint_unsigned() {
    let url = std::env::var("MYSQL_TEST_URL")
        .unwrap_or_else(|_| "mysql://root:password@127.0.0.1:3306/pakem_test".to_string());
    let pool = DatabasePool::connect(&url).await.expect("connect mysql");

    DB::exec(
        &pool,
        "CREATE TABLE IF NOT EXISTS events (
            id BIGINT UNSIGNED AUTO_INCREMENT PRIMARY KEY,
            title VARCHAR(255) NOT NULL,
            date_start DATE NULL,
            time_start TIME NULL,
            published_at DATETIME NULL,
            created_at TIMESTAMP NULL DEFAULT CURRENT_TIMESTAMP
        )",
        (),
    )
    .await
    .expect("create events table");

    DB::exec(
        &pool,
        "INSERT INTO events (title, date_start, time_start, published_at) VALUES (?, ?, ?, ?)",
        [
            "Pakem Conf",
            "2026-12-11",
            "09:30:00",
            "2026-12-11 09:30:00",
        ],
    )
    .await
    .expect("insert event");

    let via_query = EventIssue1::query(&pool)
        .where_col(EventIssue1::TITLE.eq("Pakem Conf"))
        .get()
        .await
        .expect("EventIssue1::query on MySQL must succeed");
    assert!(!via_query.is_empty());
    assert_eq!(via_query[0].date_start.as_deref(), Some("2026-12-11"));
    assert_eq!(via_query[0].time_start.as_deref(), Some("09:30:00"));

    let via_native = EventIssue1::native(&pool)
        .where_col(EventIssue1::TITLE.eq("Pakem Conf"))
        .get()
        .await
        .expect("EventIssue1::native on MySQL must succeed");
    assert!(!via_native.is_empty());

    let via_raw = DB::raw(
        &pool,
        "SELECT id, title, date_start, time_start, published_at FROM events WHERE title = ?",
        ["Pakem Conf"],
    )
    .get()
    .await
    .expect("DB::raw on MySQL must succeed");
    assert!(!via_raw.is_empty());
    assert_eq!(
        via_raw[0].string("date_start").ok().as_deref(),
        Some("2026-12-11")
    );
}
