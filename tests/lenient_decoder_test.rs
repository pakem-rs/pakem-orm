use pakem_orm::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Clone, Default, PakemModel)]
#[pakem(table = "lenient_posts", crate = "::pakem_orm")]
pub struct LenientPost {
    pub id: i64,
    pub title: String,
    pub body: Option<String>,
    pub r#type: String,
    pub is_published: bool,
    pub views: i64,
    pub created_at: Option<String>,
}

#[tokio::test]
async fn lenient_any_row_decodes_blob_string_int_bool_and_raw_ident() {
    let pool = DatabasePool::connect("sqlite:file:lenient_test?mode=memory&cache=shared")
        .await
        .unwrap();

    pool.execute_raw(
        r#"
        CREATE TABLE lenient_posts (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            title BLOB NOT NULL,
            body BLOB,
            type TEXT NOT NULL,
            is_published INTEGER NOT NULL,
            views TEXT NOT NULL,
            created_at TEXT
        )
        "#,
    )
    .await
    .unwrap();

    // Uji 1: BLOB > 65 KB untuk body + BLOB UTF-8 untuk title + numeric string untuk views + raw ident `type`
    let large_body = "Artikel panjang — ".repeat(4000); // > 70 KB
    sqlx::query(
        "INSERT INTO lenient_posts (title, body, type, is_published, views, created_at) VALUES (?, ?, ?, ?, ?, NULL)",
    )
    .bind(b"Judul Dari Blob".to_vec())
    .bind(large_body.as_bytes().to_vec())
    .bind("article")
    .bind(1_i64)
    .bind("42000")
    .execute(pool.sqlite().expect("native sqlite pool"))
    .await
    .unwrap();

    // Uji 2: body NULL, is_published = 0
    sqlx::query(
        "INSERT INTO lenient_posts (title, body, type, is_published, views, created_at) VALUES (?, NULL, ?, ?, ?, ?)",
    )
    .bind(b"Draft Kedua".to_vec())
    .bind("draft")
    .bind(0_i64)
    .bind("0")
    .bind("2026-12-06 23:00:00")
    .execute(pool.sqlite().expect("native sqlite pool"))
    .await
    .unwrap();

    // Pakai QueryBuilder::get() (melalui sqlx::Any + Model::from_any_row)
    let posts = LenientPost::query(&pool)
        .order_by("id", "ASC")
        .get()
        .await
        .unwrap();

    assert_eq!(posts.len(), 2);

    assert_eq!(posts[0].id, 1);
    assert_eq!(posts[0].title, "Judul Dari Blob");
    assert_eq!(posts[0].body.as_deref(), Some(large_body.as_str()));
    assert_eq!(posts[0].r#type, "article");
    assert!(posts[0].is_published);
    assert_eq!(posts[0].views, 42_000);
    assert_eq!(posts[0].created_at, None);

    assert_eq!(posts[1].id, 2);
    assert_eq!(posts[1].title, "Draft Kedua");
    assert_eq!(posts[1].body, None);
    assert_eq!(posts[1].r#type, "draft");
    assert!(!posts[1].is_published);
    assert_eq!(posts[1].views, 0);
    assert_eq!(posts[1].created_at.as_deref(), Some("2026-12-06 23:00:00"));

    // Pakai QueryBuilder::first()
    let first = LenientPost::query(&pool)
        .where_eq("type", "article")
        .first()
        .await
        .unwrap()
        .expect("should find article");
    assert_eq!(first.title, "Judul Dari Blob");
}

#[derive(Debug, Serialize, Deserialize, Clone, Default, PakemModel)]
#[pakem(table = "lenient_orders", crate = "::pakem_orm")]
pub struct LenientOrder {
    pub id: i64,
    pub kasir_id: i64,
    pub qty: i32,
    pub discount: f64,
    pub payment_date: String,
    pub grand_total: String,
    pub tax: String,
    pub is_paid: bool,
}

#[tokio::test]
async fn lenient_any_row_handles_null_non_option_and_numeric_to_string() {
    let pool = DatabasePool::connect("sqlite:file:lenient_orders_test?mode=memory&cache=shared")
        .await
        .unwrap();

    pool.execute_raw(
        r#"
        CREATE TABLE lenient_orders (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            kasir_id INTEGER,
            qty INTEGER,
            discount REAL,
            payment_date TEXT,
            grand_total INTEGER NOT NULL,
            tax REAL NOT NULL,
            is_paid INTEGER
        )
        "#,
    )
    .await
    .unwrap();

    // Order online: kasir_id, qty, discount, payment_date, is_paid semuanya NULL; grand_total INT & tax REAL ke String
    sqlx::query(
        "INSERT INTO lenient_orders (kasir_id, qty, discount, payment_date, grand_total, tax, is_paid) VALUES (NULL, NULL, NULL, NULL, ?, ?, NULL)",
    )
    .bind(150_000_i64)
    .bind(15000.5_f64)
    .execute(pool.sqlite().expect("native sqlite pool"))
    .await
    .unwrap();

    let orders = LenientOrder::query(&pool).get().await.unwrap();
    assert_eq!(orders.len(), 1);
    assert_eq!(orders[0].id, 1);
    assert_eq!(orders[0].kasir_id, 0);
    assert_eq!(orders[0].qty, 0);
    assert_eq!(orders[0].discount, 0.0);
    assert_eq!(orders[0].payment_date, "");
    assert_eq!(orders[0].grand_total, "150000");
    assert_eq!(orders[0].tax, "15000.5");
    assert!(!orders[0].is_paid);
}
