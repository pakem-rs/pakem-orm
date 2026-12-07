use pakem_orm::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Clone, Default, PakemModel)]
#[pakem(table = "audit_items", crate = "::pakem_orm")]
pub struct AuditItem {
    pub id: i64,
    pub status: String,
    pub category: String,
    pub title: String,
    pub qty: i64,
    pub amount: f64,
    pub deleted_at: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default, PakemModel)]
#[pakem(table = "audit_plain", crate = "::pakem_orm")]
pub struct AuditPlain {
    pub id: i64,
    pub name: String,
    pub item_id: i64,
}

#[tokio::test]
async fn query_builder_audit_fixes_regression() {
    let pool = DatabasePool::connect("sqlite:file:qb_audit_test?mode=memory&cache=shared")
        .await
        .unwrap();

    pool.execute_raw(
        r#"
        CREATE TABLE audit_items (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            status TEXT NOT NULL,
            category TEXT NOT NULL,
            title TEXT NOT NULL,
            qty INTEGER NOT NULL,
            amount REAL NOT NULL,
            deleted_at TEXT
        );
        CREATE TABLE audit_plain (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            item_id INTEGER NOT NULL
        );
        "#,
    )
    .await
    .unwrap();

    // Seed: 1 active paid, 1 active pending, 1 soft-deleted paid, 1 active other
    pool.execute_raw(
        r#"
        INSERT INTO audit_items (status, category, title, qty, amount, deleted_at) VALUES
            ('paid',    'A', 'Alpha', 10, 25000000.5, NULL),
            ('pending', 'B', 'Beta',  20, 100.25,     NULL),
            ('paid',    'A', 'Ghost', 30, 500.0,      '2026-01-01 00:00:00'),
            ('other',   'B', 'Gamma', 40, 200.0,      NULL);
        INSERT INTO audit_plain (name, item_id) VALUES ('P1', 1), ('P2', 2);
        "#,
    )
    .await
    .unwrap();

    // 1. where_in(col, []) -> 1 = 0, TIDAK menghapus seluruh tabel!
    let empty_ids: Vec<i64> = vec![];
    let deleted = AuditItem::query(&pool)
        .where_in("id", empty_ids)
        .delete()
        .await
        .unwrap();
    assert_eq!(deleted, 0);
    assert_eq!(AuditItem::query(&pool).count().await.unwrap(), 3);

    // 2. where_eq(a).or_where_eq(b) membungkus (...) sebelum AND deleted_at IS NULL
    let sql = AuditItem::query(&pool)
        .where_eq("status", "paid")
        .or_where_eq("status", "pending")
        .to_sql();
    assert!(
        sql.contains("WHERE (status = ? OR status = ?) AND deleted_at IS NULL"),
        "unexpected sql: {}",
        sql
    );
    let rows = AuditItem::query(&pool)
        .where_eq("status", "paid")
        .or_where_eq("status", "pending")
        .get()
        .await
        .unwrap();
    assert_eq!(rows.len(), 2); // Ghost (soft-deleted) tidak ikut lolos!

    // 3. paginate() mengikat parameter filter & bekerja di tabel tanpa deleted_at
    let page_items = AuditItem::query(&pool)
        .where_eq("status", "paid")
        .paginate(1, 10)
        .await
        .unwrap();
    assert_eq!(page_items.total, 1);
    assert_eq!(page_items.items.len(), 1);

    let plain_page = AuditPlain::query(&pool).paginate(1, 10).await.unwrap();
    assert_eq!(plain_page.total, 2);
    assert_eq!(plain_page.items.len(), 2);

    // 4. update, increment, decrement, restore, chunk memakai self.args (termasuk where_eq integer)
    let updated = AuditItem::query(&pool)
        .where_eq("id", 1_i64)
        .update([("title", "Alpha Updated")])
        .await
        .unwrap();
    assert_eq!(updated, 1);

    let inc = AuditItem::query(&pool)
        .where_eq("id", 1_i64)
        .increment("qty", 5)
        .await
        .unwrap();
    assert_eq!(inc, 1);

    let dec = AuditItem::query(&pool)
        .where_eq("id", 1_i64)
        .decrement("qty", 2)
        .await
        .unwrap();
    assert_eq!(dec, 1);
    assert_eq!(AuditItem::find(&pool, 1).await.unwrap().unwrap().qty, 13);

    let mut chunk_ids = Vec::new();
    AuditItem::query(&pool)
        .where_eq("category", "B")
        .chunk(1, |batch| {
            for b in batch {
                chunk_ids.push(b.id);
            }
            async { Ok(()) }
        })
        .await
        .unwrap();
    assert_eq!(chunk_ids, vec![2, 4]);

    let restored = AuditItem::query(&pool)
        .where_eq("id", 3_i64)
        .restore()
        .await
        .unwrap();
    assert_eq!(restored, 1);

    // 5. where_group: category = 'A' AND (title LIKE 'Alpha%' OR title LIKE 'Ghost%')
    let grouped = AuditItem::query(&pool)
        .where_eq("category", "A")
        .where_group(|q| {
            q.where_like("title", "Alpha%")
                .or_where_eq("title", "Ghost")
        })
        .get()
        .await
        .unwrap();
    assert_eq!(grouped.len(), 2);

    // 6. Multi-column order_by & group_by
    let multi_sql = AuditItem::query(&pool)
        .group_by("status")
        .group_by("category")
        .order_by("status", "ASC")
        .order_by("id", "DESC")
        .to_sql();
    assert!(multi_sql.contains("GROUP BY status, category"));
    assert!(multi_sql.contains("ORDER BY status ASC, id DESC"));

    // 7. where_has pada tabel relasi tanpa kolom deleted_at
    let has_plain = AuditItem::query(&pool)
        .where_has("audit_plain", "item_id", "id")
        .get()
        .await
        .unwrap();
    assert_eq!(has_plain.len(), 2);

    // 8. Presisi 64-bit di sum (> 16.7M)
    let total_amount = AuditItem::query(&pool)
        .where_eq("id", 1_i64)
        .sum("amount")
        .await
        .unwrap();
    assert!((total_amount - 25_000_000.5).abs() < 1e-6);
}
