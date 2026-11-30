# `pakem-orm`

Standalone Eloquent-style async ORM for Rust — **without any web framework dependencies**.

- **Compile-time SQL & Typed Columns**: `User::EMAIL.eq("a@b.id")`, `User::ID.desc()`
- **Native SQLx Pool Execution**: `Model::native(&pool)` executes directly on `SqlitePool`, `PgPool`, and `MySqlPool` with positional `FromRow` decoding
- **Safety First**: Identifier/operator whitelisting, `RETURNING` / connection-scoped insert IDs (no `MAX(id)` race)
- **DSL Breadth**: `where_group` / `or_where_group`, keyset `chunk_by_id`, batched eager loading (`batch_load_has_many`, `batch_load_belongs_to`)

## Quickstart

```rust
use pakem_orm::prelude::*;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

#[derive(Debug, Serialize, Deserialize, FromRow, Clone, Default, PakemModel)]
#[pakem(table = "users", crate = "::pakem_orm")]
pub struct User {
    pub id: i64,
    pub name: String,
    pub email: String,
}

#[tokio::main]
async fn main() -> Result<(), sqlx::Error> {
    let pool = DatabasePool::connect("sqlite::memory:").await?;
    let users = User::native(&pool)
        .where_col(User::EMAIL.eq("a@b.id"))
        .order_col(User::ID.desc())
        .limit(10)
        .get()
        .await?;
    println!("{:?}", users);
    Ok(())
}
```

## MSRV

Requires Rust **1.85+** (Edition 2024).

## License

MIT
