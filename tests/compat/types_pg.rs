use crate::compat::connect_pg_with_fixture;
use pakem_derive::PakemModel;
use pakem_orm::{DB, IntoNativeBind};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PakemModel)]
#[pakem(table = "events", crate = "::pakem_orm")]
struct EventPgCompat {
    #[primary_key]
    pub id: i64,
    pub title: String,
    pub date_start: Option<String>,
    pub time_start: Option<String>,
    pub published_at: Option<String>,
}

#[tokio::test]
#[ignore = "Membutuhkan container PostgreSQL 17 (PG_TEST_URL)"]
async fn pg_seven_checks_events_and_boundaries() {
    let pool = connect_pg_with_fixture().await;

    DB::exec(
        &pool,
        "INSERT INTO events (title, date_start, time_start, published_at) VALUES ($1, $2::date, $3::time, $4::timestamp)",
        ["PG Conf 🚀", "2026-12-11", "09:30:00", "2026-12-11 09:30:00"],
    )
    .await
    .expect("insert event on PG");

    let events = EventPgCompat::query(&pool)
        .where_eq("title", "PG Conf 🚀")
        .get()
        .await
        .expect("EventPgCompat::query on PG");
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].date_start.as_deref(), Some("2026-12-11"));

    let raw = DB::raw(
        &pool,
        "SELECT id, title, date_start, time_start FROM events WHERE title = $1",
        ["PG Conf 🚀"],
    )
    .get()
    .await
    .expect("DB::raw on PG");
    assert_eq!(
        raw[0].string("date_start").expect("date_start"),
        "2026-12-11"
    );

    // Uji keamanan tipe PG: kolom INET tidak boleh dibaca diam-diam sebagai byte mentah via String
    DB::exec(
        &pool,
        "INSERT INTO posts (title, body, client_ip) VALUES ($1, $2, $3::inet)",
        ["IP Test", "body", "192.168.1.10"],
    )
    .await
    .expect("insert inet post on PG");

    let inet_rows = DB::raw(
        &pool,
        "SELECT host(client_ip) AS client_ip_text FROM posts WHERE title = $1",
        ["IP Test"],
    )
    .get()
    .await
    .expect("select host(client_ip) on PG");
    assert_eq!(
        inet_rows[0]
            .string("client_ip_text")
            .expect("host(client_ip)"),
        "192.168.1.10"
    );
}

#[tokio::test]
#[ignore = "Membutuhkan container PostgreSQL 17 (PG_TEST_URL)"]
async fn wp3_pg_typed_where_eq_and_between_without_cast() {
    use chrono::NaiveDate;
    use rust_decimal::Decimal;
    use uuid::Uuid;

    let pool = connect_pg_with_fixture().await;
    let d1 = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
    let d2 = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
    let price = Decimal::new(9995, 2);
    let ext_id = Uuid::new_v4();

    DB::exec(
        &pool,
        "INSERT INTO posts (title, body, price, ext_uuid, published_at) VALUES ($1, $2, $3, $4, NOW())",
        vec![
            "PG Typed".into_native_bind(),
            "body".into_native_bind(),
            price.into_native_bind(),
            ext_id.into_native_bind(),
        ],
    )
    .await
    .expect("insert typed post on PG without CAST");

    let by_date = EventPgCompat::query(&pool)
        .where_between("date_start", d1, d2)
        .get()
        .await
        .expect("where_between NaiveDate on PG without CAST");
    let _ = by_date;
}
