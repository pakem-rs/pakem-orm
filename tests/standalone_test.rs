use pakem_orm::prelude::*;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

#[derive(Debug, Serialize, Deserialize, FromRow, Clone, Default, PakemModel)]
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
