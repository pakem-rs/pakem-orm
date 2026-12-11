use pakem_orm::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Clone, Default, PakemModel)]
#[pakem(table = "standalone_items", crate = "::pakem_orm")]
pub struct Item {
    pub id: i64,
    pub title: String,
}

#[tokio::test]
async fn test_standalone_pakem_orm_without_web_framework() {
    let pool = DatabasePool::connect("sqlite::memory:").await.unwrap();
    let sqlite = pool.sqlite_pool.as_ref().unwrap();
    pakem_orm::sqlx::query(
        "CREATE TABLE standalone_items (id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL)",
    )
    .execute(sqlite)
    .await
    .unwrap();

    let id = Item {
        id: 0,
        title: "Batik Pekalongan".to_string(),
    }
    .save(&pool)
    .await
    .unwrap();
    assert_eq!(id, 1);

    let loaded = Item::native(&pool)
        .where_col(Item::TITLE.eq("Batik Pekalongan"))
        .order_col(Item::ID.desc())
        .get()
        .await
        .unwrap();
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].title, "Batik Pekalongan");
}

#[tokio::test]
async fn test_table_query_builder_insert_batch() {
    let pool = DatabasePool::connect("sqlite:file:pakem_batch_test?mode=memory&cache=shared")
        .await
        .unwrap();
    let sqlite_pool = pool.sqlite().expect("native sqlite pool");
    pakem_orm::sqlx::query(
        "CREATE TABLE IF NOT EXISTS batch_items (id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL)",
    )
    .execute(sqlite_pool)
    .await
    .unwrap();

    let tx = DB::begin(&pool).await.unwrap();
    let rows = vec![
        vec![("title", "Item A")],
        vec![("title", "Item B")],
        vec![("title", "Item C")],
    ];
    let affected = tx.table("batch_items").insert_batch(rows).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(affected, 3);
}
