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

## Benchmark (`pakem-orm` vs `sqlx` vs `sea-orm` vs `diesel-async`)

Benchmark *apples-to-apples* menggunakan Criterion (`cargo bench --bench orm_comparison`) pada SQLite in-memory dengan `1.000` baris data awal:

| Skenario | `sqlx_raw` (Baseline) | `pakem_orm_native` | `pakem_orm_query_builder` | `sea_orm` | `diesel_async` |
| --- | ---: | ---: | ---: | ---: | ---: |
| **1. `SELECT` 1 baris by PK (`id = 42`)** | 17.53 µs | **16.22 µs** | 20.78 µs | 37.62 µs | 20.13 µs |
| **2. `SELECT` filter + order + `LIMIT 50`** | 200.84 µs | 205.42 µs | 193.74 µs | 172.38 µs | **148.52 µs** |
| **3. `SELECT` semua `1.000` baris** | 2.42 ms | 2.27 ms | 2.53 ms | 1.41 ms | **0.89 ms** |
| **4. `INSERT` 1 baris (`save` / `insert`)** | 26.44 µs | **28.90 µs** (`save`) | — | 92.70 µs | **20.80 µs** |

- **Query titik & insert:** `pakem_orm_native` tercepat pada `SELECT` by PK (**16.22 µs**, ~2.3× lebih cepat dari `sea_orm`) dan hampir menyamai `sqlx_raw` pada `INSERT` (**28.90 µs** vs `26.44 µs`, ~3.2× lebih cepat dari `sea_orm`).
- **Batch decode besar:** `diesel_async` (via `SyncConnectionWrapper` FFI C `diesel`) dan `sea_orm` unggul pada decoding massal 50–1.000 baris di SQLite dibanding `sqlx::FromRow`.
- Detail metodologi jujur & cara reproduksi: lihat [`.github/BENCHMARKS.md`](.github/BENCHMARKS.md) dan [`benches/orm_comparison.rs`](benches/orm_comparison.rs).

## MSRV

Requires Rust **1.85+** (Edition 2024).

## License

MIT
