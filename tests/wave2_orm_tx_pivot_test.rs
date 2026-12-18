#![cfg(feature = "sqlite")]

use pakem_orm::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PakemModel)]
#[pakem(crate = "::pakem_orm")]
#[table("w2_posts")]
#[soft_deletes]
pub struct W2Post {
    pub id: i64,
    pub title: String,
    pub published_at: Option<String>,
    pub deleted_at: Option<String>,
}

#[tokio::test]
async fn wave2_agg_counts_empty_soft_delete_and_mixed_statuses() {
    let pool = DatabasePool::connect("sqlite::memory:").await.unwrap();
    DB::exec(
        &pool,
        "CREATE TABLE w2_posts (id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL, published_at TEXT NULL, deleted_at TEXT NULL)",
        (),
    )
    .await
    .unwrap();

    // Tabel kosong -> semua 0 tanpa error NULL decode
    let empty = W2Post::query(&pool)
        .agg_counts("published_at", "2026-12-18")
        .await
        .unwrap();
    assert_eq!(
        empty,
        PublishStats {
            total: 0,
            published: 0,
            draft: 0,
            scheduled: 0
        }
    );

    // Masukkan draft, published (past & today), scheduled (future), dan 1 soft-deleted
    DB::exec(
        &pool,
        "INSERT INTO w2_posts (title, published_at, deleted_at) VALUES ('D1', NULL, NULL)",
        (),
    )
    .await
    .unwrap();
    DB::exec(
        &pool,
        "INSERT INTO w2_posts (title, published_at, deleted_at) VALUES ('P1', '2026-12-01', NULL)",
        (),
    )
    .await
    .unwrap();
    DB::exec(
        &pool,
        "INSERT INTO w2_posts (title, published_at, deleted_at) VALUES ('P2', '2026-12-18', NULL)",
        (),
    )
    .await
    .unwrap();
    DB::exec(
        &pool,
        "INSERT INTO w2_posts (title, published_at, deleted_at) VALUES ('S1', '2026-12-31', NULL)",
        (),
    )
    .await
    .unwrap();
    DB::exec(
        &pool,
        "INSERT INTO w2_posts (title, published_at, deleted_at) VALUES ('Del', '2026-12-01', '2026-12-10')",
        (),
    )
    .await
    .unwrap();

    let stats = W2Post::query(&pool)
        .agg_counts("published_at", "2026-12-18")
        .await
        .unwrap();
    assert_eq!(
        stats,
        PublishStats {
            total: 4,
            published: 2,
            draft: 1,
            scheduled: 1
        }
    );
}

#[tokio::test]
async fn wave2_ambient_tx_participates_in_model_create_save_and_rolls_back() {
    let pool = DatabasePool::connect("sqlite::memory:").await.unwrap();
    DB::exec(
        &pool,
        "CREATE TABLE w2_posts (id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL, published_at TEXT NULL, deleted_at TEXT NULL)",
        (),
    )
    .await
    .unwrap();

    let res: Result<(), sqlx::Error> = pakem_orm::run_transactional_on(&pool, || async {
        let created = W2Post::create(
            &pool,
            W2Post {
                title: "Artikel Ambient".to_string(),
                ..Default::default()
            },
        )
        .await?;
        assert!(created.id > 0);
        // Harus terlihat di dalam transaksi ambient yang sama
        let found = W2Post::find(&pool, created.id).await?;
        assert!(found.is_some());
        Err(sqlx::Error::RowNotFound)
    })
    .await;

    assert!(res.is_err());
    // Setelah rollback, data tidak boleh tersisa
    let count = W2Post::count(&pool).await.unwrap();
    assert_eq!(count, 0);
}
