use pakem_orm::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Clone, Default, PakemModel)]
#[pakem(table = "users", crate = "::pakem_orm")]
pub struct User {
    pub id: i64,
    pub name: String,
    pub email: String,
    pub status: String,
    pub views: i64,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
    pub deleted_at: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default, PakemModel)]
#[pakem(table = "posts", crate = "::pakem_orm")]
pub struct Post {
    pub id: i64,
    pub user_id: i64,
    pub title: String,
    pub status: String,
    pub views: i64,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
    pub deleted_at: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default, PakemModel)]
#[pakem(table = "tags", crate = "::pakem_orm")]
pub struct Tag {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default, PakemModel)]
#[pakem(table = "profiles", crate = "::pakem_orm")]
pub struct Profile {
    pub id: i64,
    pub user_id: i64,
    pub kode_pegawai: String,
}

/// Buat SQLite in-memory pool dengan skema & seed fixture WP0.
pub async fn sqlite_pool() -> DatabasePool {
    let url = format!(
        "sqlite:file:phase6_{}?mode=memory&cache=shared",
        uuid::Uuid::new_v4()
    );
    let pool = DatabasePool::connect(&url)
        .await
        .expect("connect sqlite shared memory");

    sqlx::query(
        r#"CREATE TABLE users (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            email TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'active',
            views INTEGER NOT NULL DEFAULT 0,
            created_at TEXT DEFAULT CURRENT_TIMESTAMP,
            updated_at TEXT DEFAULT CURRENT_TIMESTAMP,
            deleted_at TEXT
        )"#,
    )
    .execute(pool.sqlite().expect("native sqlite pool"))
    .await
    .unwrap();

    sqlx::query(
        r#"CREATE TABLE posts (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            user_id INTEGER NOT NULL,
            title TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'published',
            views INTEGER NOT NULL DEFAULT 10,
            created_at TEXT DEFAULT CURRENT_TIMESTAMP,
            updated_at TEXT DEFAULT CURRENT_TIMESTAMP,
            deleted_at TEXT
        )"#,
    )
    .execute(pool.sqlite().expect("native sqlite pool"))
    .await
    .unwrap();

    sqlx::query(
        r#"CREATE TABLE tags (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL
        )"#,
    )
    .execute(pool.sqlite().expect("native sqlite pool"))
    .await
    .unwrap();

    sqlx::query(
        r#"CREATE TABLE profiles (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            user_id INTEGER NOT NULL,
            kode_pegawai CHAR(10) NOT NULL
        )"#,
    )
    .execute(pool.sqlite().expect("native sqlite pool"))
    .await
    .unwrap();

    // Seed users: 1 (A, active, soft-deleted), 2 (B, active), 3 (C, nonaktif)
    sqlx::query(
        "INSERT INTO users (id, name, email, status, views, deleted_at) VALUES
         (1, 'A', 'a@pakem.dev', 'active', 10, '2026-01-01 00:00:00'),
         (2, 'B', 'b@pakem.dev', 'active', 20, NULL),
         (3, 'C', 'c@pakem.dev', 'nonaktif', 5, NULL)",
    )
    .execute(pool.sqlite().expect("native sqlite pool"))
    .await
    .unwrap();

    // Seed posts: 5 published + 1 draft + 1 soft-deleted
    sqlx::query(
        "INSERT INTO posts (id, user_id, title, status, views, deleted_at) VALUES
         (1, 2, 'Post 1', 'published', 10, NULL),
         (2, 2, 'Post 2', 'published', 20, NULL),
         (3, 2, 'Post 3', 'published', 30, NULL),
         (4, 3, 'Post 4', 'published', 40, NULL),
         (5, 3, 'Post 5', 'published', 50, NULL),
         (6, 3, 'Draft 6', 'draft', 5, NULL),
         (7, 2, 'Deleted 7', 'published', 99, '2026-01-01 00:00:00')",
    )
    .execute(pool.sqlite().expect("native sqlite pool"))
    .await
    .unwrap();

    // Seed tags: 4 rows (tanpa deleted_at & timestamp)
    sqlx::query(
        "INSERT INTO tags (id, name) VALUES
         (1, 'rust'),
         (2, 'pakem'),
         (3, 'orm'),
         (4, 'sql')",
    )
    .execute(pool.sqlite().expect("native sqlite pool"))
    .await
    .unwrap();

    // Seed profiles: 1 row dengan spasi di kanan pada CHAR(10)
    sqlx::query("INSERT INTO profiles (id, user_id, kode_pegawai) VALUES (1, 2, 'PEG001    ')")
        .execute(pool.sqlite().expect("native sqlite pool"))
        .await
        .unwrap();

    sqlx::query(
        r#"CREATE TABLE comments (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            post_id INTEGER NOT NULL,
            body TEXT NOT NULL,
            deleted_at TEXT
        )"#,
    )
    .execute(pool.sqlite().expect("native sqlite pool"))
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO comments (id, post_id, body, deleted_at) VALUES
         (1, 1, 'Komentar 1', NULL),
         (2, 1, 'Komentar 2', NULL),
         (3, 4, 'Komentar 3 (deleted)', '2026-01-01 00:00:00')",
    )
    .execute(pool.sqlite().expect("native sqlite pool"))
    .await
    .unwrap();

    pool
}
