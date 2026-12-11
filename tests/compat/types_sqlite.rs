use crate::compat::connect_sqlite_with_fixture;
use crate::type_case;
use pakem_derive::PakemModel;
use pakem_orm::{DB, IntoNativeBind};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PakemModel)]
#[pakem(table = "events", crate = "::pakem_orm")]
struct EventCompat {
    #[primary_key]
    pub id: i64,
    pub title: String,
    pub date_start: Option<String>,
    pub date_end: Option<String>,
    pub time_start: Option<String>,
    pub time_end: Option<String>,
    pub published_at: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PakemModel)]
#[pakem(table = "compat_matrix", crate = "::pakem_orm")]
struct MatrixRow {
    #[primary_key]
    pub id: i64,
    pub label: String,
    pub val_int: Option<i64>,
    pub val_real: Option<f64>,
    pub val_text: Option<String>,
    pub val_decimal: Option<String>,
    pub val_bool: Option<i64>,
    pub val_date: Option<String>,
    pub val_datetime: Option<String>,
    pub val_time: Option<String>,
}

type_case!(
    sqlite,
    sqlite_case_date_basic,
    "DATE",
    "'2026-12-11'",
    Some("2026-12-11")
);
type_case!(
    sqlite,
    sqlite_case_date_min,
    "DATE",
    "'1000-01-01'",
    Some("1000-01-01")
);
type_case!(
    sqlite,
    sqlite_case_date_max,
    "DATE",
    "'9999-12-31'",
    Some("9999-12-31")
);
type_case!(
    sqlite,
    sqlite_case_time_over_24h,
    "TIME",
    "'838:59:59'",
    Some("838:59:59")
);
type_case!(
    sqlite,
    sqlite_case_decimal_numeric,
    "NUMERIC",
    "'0.10'",
    Some("0.1")
);
type_case!(
    sqlite,
    sqlite_case_decimal_text,
    "TEXT",
    "'0.10'",
    Some("0.10")
);
type_case!(
    sqlite,
    sqlite_case_bigint_max,
    "INTEGER",
    "9223372036854775807",
    Some("9223372036854775807")
);
type_case!(sqlite, sqlite_case_null_value, "TEXT", "NULL", None::<&str>);

#[tokio::test]
async fn sqlite_seven_checks_events_and_matrix() {
    let pool = connect_sqlite_with_fixture().await;

    // 1. Tulis lewat model
    let ev = EventCompat {
        id: 0,
        title: "Konferensi Pakem 🚀".to_string(),
        date_start: Some("2026-12-11".to_string()),
        date_end: Some("2026-12-12".to_string()),
        time_start: Some("09:30:00".to_string()),
        time_end: Some("25:00:00".to_string()),
        published_at: Some("2026-12-11 09:30:00".to_string()),
    };
    let created = EventCompat::create(&pool, ev)
        .await
        .expect("create EventCompat");
    assert!(created.id > 0);

    // 2. Tulis lewat SQL mentah (termasuk baris NULL)
    DB::exec(
        &pool,
        "INSERT INTO events (title, date_start, time_start, published_at) VALUES (?, ?, ?, ?)",
        vec![
            "Acara Kosong".into_native_bind(),
            Option::<String>::None.into_native_bind(),
            Option::<String>::None.into_native_bind(),
            "2026-12-12T10:00:00.123Z".into_native_bind(),
        ],
    )
    .await
    .expect("raw insert EventCompat");

    // 3. Baca lewat model (get & first)
    let all = EventCompat::query(&pool)
        .order_by("id", "ASC")
        .get()
        .await
        .expect("EventCompat::query get");
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].title, "Konferensi Pakem 🚀");
    assert_eq!(all[0].date_start.as_deref(), Some("2026-12-11"));
    assert_eq!(all[0].time_end.as_deref(), Some("25:00:00"));

    let first = EventCompat::query(&pool)
        .where_eq("title", "Konferensi Pakem 🚀")
        .first()
        .await
        .expect("EventCompat::query first")
        .expect("row exists");
    assert_eq!(first.id, created.id);

    // 4. Baca lewat Row / DB::raw
    let raw_rows = DB::raw(
        &pool,
        "SELECT id, title, date_start, time_start, published_at FROM events WHERE id = ?",
        [created.id],
    )
    .get()
    .await
    .expect("DB::raw EventCompat");
    assert_eq!(raw_rows[0].int("id").expect("row.int"), created.id);
    assert_eq!(
        raw_rows[0].string("date_start").expect("row.string"),
        "2026-12-11"
    );

    // 5. Filter where_eq, where_between, where_in
    let filtered = EventCompat::query(&pool)
        .where_between("date_start", "2026-12-01", "2026-12-31")
        .where_in("title", vec!["Konferensi Pakem 🚀", "Lainnya"])
        .get()
        .await
        .expect("where_between + where_in");
    assert_eq!(filtered.len(), 1);

    // 6. NULL & where_null
    let null_rows = EventCompat::query(&pool)
        .where_null("date_start")
        .get()
        .await
        .expect("where_null date_start");
    assert_eq!(null_rows.len(), 1);
    assert_eq!(null_rows[0].title, "Acara Kosong");
    assert!(null_rows[0].date_start.is_none());

    // 7. Nilai batas: teks 20.000 karakter, emoji, decimal eksak, i64::MAX, BLOB 0 byte & 2 MB
    let long_text = "A".repeat(20_000);
    let m = MatrixRow {
        id: 0,
        label: "boundary".to_string(),
        val_int: Some(i64::MAX),
        val_real: Some(1.25),
        val_text: Some(long_text.clone()),
        val_decimal: Some("0.10".to_string()),
        val_bool: Some(1),
        val_date: Some("9999-12-31".to_string()),
        val_datetime: Some("2026-12-11T23:59:59.999".to_string()),
        val_time: Some("838:59:59".to_string()),
    };
    let saved = MatrixRow::create(&pool, m)
        .await
        .expect("MatrixRow::create");
    let fetched = MatrixRow::find(&pool, saved.id)
        .await
        .expect("MatrixRow::find")
        .expect("MatrixRow exists");
    assert_eq!(fetched.val_int, Some(i64::MAX));
    assert_eq!(fetched.val_text.as_deref(), Some(long_text.as_str()));
    assert_eq!(fetched.val_decimal.as_deref(), Some("0.10"));
    assert_eq!(fetched.val_time.as_deref(), Some("838:59:59"));

    // BLOB 0 byte dan 2 MB via Row / DB::raw
    let empty_blob: Vec<u8> = Vec::new();
    let big_blob: Vec<u8> = vec![0xAB; 2 * 1024 * 1024];
    DB::exec(
        &pool,
        "INSERT INTO compat_matrix (label, val_blob, val_json) VALUES (?, ?, ?)",
        vec![
            "blob_empty".into_native_bind(),
            empty_blob.clone().into_native_bind(),
            r#"{"ok":true}"#.into_native_bind(),
        ],
    )
    .await
    .expect("insert empty blob");
    DB::exec(
        &pool,
        "INSERT INTO compat_matrix (label, val_blob, val_json) VALUES (?, ?, ?)",
        vec![
            "blob_2mb".into_native_bind(),
            big_blob.clone().into_native_bind(),
            "[1,2,3]".into_native_bind(),
        ],
    )
    .await
    .expect("insert 2mb blob");

    let blob_rows = DB::raw(
        &pool,
        "SELECT label, val_blob, val_json FROM compat_matrix WHERE label IN ('blob_empty', 'blob_2mb') ORDER BY id ASC",
        (),
    )
    .get()
    .await
    .expect("select blobs");
    assert_eq!(
        blob_rows[0].bytes("val_blob").expect("empty bytes"),
        empty_blob
    );
    assert_eq!(
        blob_rows[1].bytes("val_blob").expect("2mb bytes").len(),
        2 * 1024 * 1024
    );
}

#[tokio::test]
async fn sqlite_type_mismatch_returns_named_error_never_silent_null() {
    let pool = connect_sqlite_with_fixture().await;
    DB::exec(
        &pool,
        "INSERT INTO compat_matrix (label, val_text, val_json) VALUES (?, ?, ?)",
        ["bad_types", "bukan_angka", "{invalid_json"],
    )
    .await
    .expect("insert bad_types");

    let rows = DB::raw(
        &pool,
        "SELECT val_text, val_json FROM compat_matrix WHERE label = ?",
        ["bad_types"],
    )
    .get()
    .await
    .expect("select bad_types");

    let err_int = rows[0].int("val_text");
    assert!(
        err_int.is_err(),
        "reading non-numeric TEXT as i64 must error, not return 0/null"
    );
    let err_msg = format!("{:?}", err_int.unwrap_err());
    assert!(
        err_msg.contains("val_text"),
        "error must mention column name `val_text`, got: {}",
        err_msg
    );
}

#[tokio::test]
async fn wp2_null_bind_rule_and_placeholder_mismatch_error() {
    use pakem_orm::{DatabaseKind, NativeBind, SqlType};

    let pool = connect_sqlite_with_fixture().await;

    // 1. Aturan tunggal Null: NativeBind::Null di daftar bind selalu mengikat NULL
    let rows = DB::raw(&pool, "SELECT ? AS v_null", [NativeBind::Null])
        .get()
        .await
        .expect("SELECT ? with NativeBind::Null");
    assert_eq!(rows[0].opt_str("v_null"), None);

    // 2. Ketidakcocokan jumlah placeholder vs bind menghasilkan error bernama
    let err = DB::exec(
        &pool,
        "INSERT INTO events (title, date_start) VALUES (?, ?)",
        ["Hanya Satu Bind"],
    )
    .await
    .expect_err("placeholder count mismatch must fail");
    let msg = err.to_string();
    assert!(
        msg.contains("placeholder") || msg.contains("bind"),
        "expected named placeholder mismatch error, got: {msg}"
    );

    // 3. Snapshot SqlType::Text & DateTime per dialek (termasuk koreksi MySQL CHAR)
    assert_eq!(SqlType::Text.to_sql(DatabaseKind::MySql), "CHAR");
    assert_eq!(SqlType::Text.to_sql(DatabaseKind::Postgres), "TEXT");
    assert_eq!(SqlType::Text.to_sql(DatabaseKind::Sqlite), "TEXT");
    assert_eq!(SqlType::Text.to_sql(DatabaseKind::Mssql), "NVARCHAR(MAX)");
    assert_eq!(SqlType::DateTime.to_sql(DatabaseKind::MySql), "DATETIME");
    assert_eq!(
        SqlType::DateTime.to_sql(DatabaseKind::Postgres),
        "TIMESTAMP"
    );
    assert_eq!(SqlType::DateTime.to_sql(DatabaseKind::Sqlite), "TEXT");
    assert_eq!(SqlType::DateTime.to_sql(DatabaseKind::Mssql), "DATETIME2");
}

#[tokio::test]
async fn wp3_typed_binds_uint_date_decimal_uuid_and_row_uint() {
    use chrono::{NaiveDate, NaiveDateTime};
    use rust_decimal::Decimal;
    use uuid::Uuid;

    let pool = connect_sqlite_with_fixture().await;

    let d = NaiveDate::from_ymd_opt(2026, 12, 11).unwrap();
    let dt = NaiveDateTime::parse_from_str("2026-12-11 09:30:00", "%Y-%m-%d %H:%M:%S").unwrap();
    let dec = Decimal::new(12550, 2);
    let uid = Uuid::nil();

    // 1. Bind NaiveDate, NaiveDateTime, Decimal, Uuid, u64 lewat DB::exec & DB::raw
    DB::exec(
        &pool,
        "INSERT INTO compat_matrix (label, val_int, val_text, val_decimal, val_date, val_datetime) VALUES (?, ?, ?, ?, ?, ?)",
        vec![
            "wp3_typed".into_native_bind(),
            42u64.into_native_bind(),
            uid.into_native_bind(),
            dec.into_native_bind(),
            d.into_native_bind(),
            dt.into_native_bind(),
        ],
    )
    .await
    .expect("insert wp3 typed binds");

    let rows = DB::raw(
        &pool,
        "SELECT val_int, val_text, val_decimal, val_date, val_datetime FROM compat_matrix WHERE label = ?",
        ["wp3_typed"],
    )
    .get()
    .await
    .expect("select wp3 typed binds");
    assert_eq!(rows[0].uint("val_int").expect("Row::uint"), 42u64);
    assert_eq!(rows[0].opt_uint("val_int"), Some(42u64));
    assert_eq!(
        rows[0].string("val_decimal").expect("val_decimal"),
        "125.50"
    );
    assert_eq!(rows[0].string("val_date").expect("val_date"), "2026-12-11");

    // 2. Row::uint menolak nilai negatif
    DB::exec(
        &pool,
        "INSERT INTO compat_matrix (label, val_int) VALUES (?, ?)",
        vec!["neg_int".into_native_bind(), (-5i64).into_native_bind()],
    )
    .await
    .expect("insert negative int");
    let neg_rows = DB::raw(
        &pool,
        "SELECT val_int FROM compat_matrix WHERE label = ?",
        ["neg_int"],
    )
    .get()
    .await
    .expect("select negative int");
    assert!(neg_rows[0].uint("val_int").is_err());

    // 3. u64 > i64::MAX pada SQLite mengembalikan error bernama (bukan wrap diam-diam)
    let overflow_err = DB::exec(
        &pool,
        "INSERT INTO compat_matrix (label, val_int) VALUES (?, ?)",
        vec![
            "overflow_u64".into_native_bind(),
            u64::MAX.into_native_bind(),
        ],
    )
    .await
    .expect_err("u64 > i64::MAX must error on SQLite");
    assert!(overflow_err.to_string().contains("i64::MAX"));

    // 4. Filter where_eq & where_between memakai NaiveDate langsung
    let filtered = EventCompat::query(&pool)
        .where_between("date_start", d, d)
        .get()
        .await;
    assert!(filtered.is_ok());
}

#[test]
fn wp4_no_native_pool_error_explains_any_fallback_option() {
    use pakem_orm::DatabaseKind;

    let err = pakem_orm::DatabasePool::no_native_pool_err(DatabaseKind::Postgres);
    let msg = err.to_string();
    assert!(msg.contains("any-fallback"), "got: {msg}");
    assert!(msg.contains("DatabasePool::connect"), "got: {msg}");
}

#[tokio::test]
#[ignore = "Benchmark pengukuran WP5 (1000 baris JSON hop vs dekode langsung)"]
async fn wp5_bench_json_hop_vs_positional_1000_rows() {
    use pakem_orm::{Model, row_decoder::try_sqlite_row_to_json};
    use std::time::Instant;

    let pool = connect_sqlite_with_fixture().await;
    let sqlite = pool.sqlite().expect("sqlite pool");

    // Seed 1.000 baris
    for i in 0..1000 {
        DB::exec(
            &pool,
            "INSERT INTO events (title, date_start, time_start, published_at) VALUES (?, ?, ?, ?)",
            [
                &format!("Event #{i}"),
                "2026-12-11",
                "09:30:00",
                "2026-12-11 09:30:00",
            ],
        )
        .await
        .unwrap();
    }

    let raw_rows: Vec<pakem_orm::sqlx::sqlite::SqliteRow> = pakem_orm::sqlx::query(
        "SELECT id, title, date_start, date_end, time_start, time_end, published_at FROM events",
    )
    .fetch_all(sqlite)
    .await
    .unwrap();
    assert_eq!(raw_rows.len(), 1000);

    // 1. JSON hop: try_sqlite_row_to_json -> serde_json::from_value
    let t0 = Instant::now();
    let mut json_models = Vec::with_capacity(1000);
    for r in &raw_rows {
        let j = try_sqlite_row_to_json(r).unwrap();
        let m: EventCompat = serde_json::from_value(j).unwrap();
        json_models.push(m);
    }
    let json_dur = t0.elapsed();

    // 2. Direct Model::from_sqlite_row
    let t1 = Instant::now();
    let mut direct_models = Vec::with_capacity(1000);
    for r in &raw_rows {
        let m = EventCompat::from_sqlite_row(r).unwrap();
        direct_models.push(m);
    }
    let direct_dur = t1.elapsed();

    assert_eq!(json_models.len(), direct_models.len());
    println!(
        "[WP5 BENCH 1000 rows] json_hop={:?} | direct_from_sqlite_row={:?} | speedup={:.2}x",
        json_dur,
        direct_dur,
        json_dur.as_secs_f64() / direct_dur.as_secs_f64().max(1e-9)
    );
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, pakem_derive::PakemModel)]
#[pakem(table = "wp5_typed_events", crate = "::pakem_orm")]
struct Wp5TypedEvent {
    #[primary_key]
    pub id: u64,
    pub title: String,
    pub date_start: Option<chrono::NaiveDate>,
    pub time_start: Option<String>,
    pub published_at: Option<chrono::NaiveDateTime>,
    pub price: rust_decimal::Decimal,
    pub is_active: bool,
    pub meta: serde_json::Value,
}

#[tokio::test]
async fn wp5_typed_model_crud_zero_date_and_named_errors() {
    use chrono::{NaiveDate, NaiveDateTime};
    use rust_decimal::Decimal;

    let pool = connect_sqlite_with_fixture().await;
    DB::exec(
        &pool,
        "CREATE TABLE IF NOT EXISTS wp5_typed_events (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            title TEXT NOT NULL,
            date_start DATE NULL,
            time_start TIME NULL,
            published_at DATETIME NULL,
            price TEXT NOT NULL,
            is_active INTEGER NOT NULL,
            meta TEXT NOT NULL
        )",
        (),
    )
    .await
    .expect("create wp5_typed_events");

    let ev = Wp5TypedEvent {
        id: 0,
        title: "Pakem Typed Event".to_string(),
        date_start: NaiveDate::from_ymd_opt(2026, 12, 11),
        time_start: Some("838:59:59".to_string()),
        published_at: NaiveDateTime::parse_from_str("2026-12-11 09:30:00", "%Y-%m-%d %H:%M:%S")
            .ok(),
        price: Decimal::new(19995, 2),
        is_active: true,
        meta: serde_json::json!({"ok": true, "tier": 1}),
    };
    let saved_id = ev.save(&pool).await.expect("save Wp5TypedEvent");
    assert!(saved_id > 0);

    let rows = Wp5TypedEvent::query(&pool)
        .get()
        .await
        .expect("query Wp5TypedEvent");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, saved_id as u64);
    assert_eq!(rows[0].date_start, NaiveDate::from_ymd_opt(2026, 12, 11));
    assert_eq!(rows[0].time_start.as_deref(), Some("838:59:59"));
    assert_eq!(rows[0].price, Decimal::new(19995, 2));
    assert!(rows[0].is_active);
    assert_eq!(rows[0].meta["ok"], serde_json::json!(true));

    // Zero-date pada Option<NaiveDate> -> None
    DB::exec(
        &pool,
        "INSERT INTO wp5_typed_events (title, date_start, price, is_active, meta) VALUES (?, ?, ?, ?, ?)",
        ["Zero Date Event", "0000-00-00", "10.00", "0", "{}"],
    )
    .await
    .expect("insert zero-date row");

    let zero_rows = Wp5TypedEvent::query(&pool)
        .where_eq("title", "Zero Date Event")
        .get()
        .await
        .expect("query zero-date row");
    assert_eq!(zero_rows[0].date_start, None);
    assert!(!zero_rows[0].is_active);
}

#[tokio::test]
async fn wp6_pool_config_http_503_and_savepoint_harness() {
    use crate::compat::with_savepoint_test;
    use pakem_orm::{DatabasePool, PoolConfig};
    use std::time::Duration;

    // 1. PoolConfig eksplisit (termasuk statement_cache_capacity = 0 ala PgBouncer)
    let cfg = PoolConfig {
        max_connections: 4,
        min_connections: 1,
        acquire_timeout: Duration::from_secs(2),
        max_lifetime: Duration::from_secs(600),
        idle_timeout: Duration::from_secs(60),
        test_before_acquire: true,
        statement_cache_capacity: 0,
    };
    let pool = DatabasePool::connect_with_config("sqlite::memory:", &cfg)
        .await
        .expect("connect_with_config sqlite");
    DB::exec(
        &pool,
        "CREATE TABLE IF NOT EXISTS wp6_items (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL)",
        (),
    )
    .await
    .expect("create wp6_items");

    // 2. Pemetaan PoolTimedOut -> HTTP 503
    assert_eq!(
        DatabasePool::http_status_for_error(&pakem_orm::sqlx::Error::PoolTimedOut),
        503
    );
    assert_eq!(
        DatabasePool::http_status_for_error(&pakem_orm::sqlx::Error::RowNotFound),
        404
    );

    // 3. Harness savepoint: mutasi di dalam savepoint otomatis di-rollback saat selesai
    with_savepoint_test(&pool, "sp_wp6", |tx| async move {
        tx.table("wp6_items")
            .insert([("name", "sementara")])
            .await
            .expect("insert inside savepoint");
        let count = tx
            .table("wp6_items")
            .count()
            .await
            .expect("count inside tx");
        assert_eq!(count, 1);
    })
    .await;

    let rows_after = DB::raw(&pool, "SELECT id FROM wp6_items", ())
        .get()
        .await
        .expect("select after rollback");
    assert!(
        rows_after.is_empty(),
        "savepoint rollback must leave table empty"
    );
}
