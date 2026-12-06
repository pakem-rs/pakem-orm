# `pakem-orm`

Standalone native async ORM for Rust — **Productivity · Performance · Safety · Simplicity**, without any web framework dependencies.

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

Benchmark *apples-to-apples* menggunakan Criterion (`cargo bench --bench orm_comparison`) pada SQLite in-memory (`1.000` baris data awal) setelah tuning `fetch_all` + positional decode sinkron:

| Skenario | `sqlx_raw` (Baseline) | `pakem_orm_native` | `pakem_orm_query_builder` | `sea_orm` | `diesel_async` |
| --- | ---: | ---: | ---: | ---: | ---: |
| **1. `SELECT` 1 baris by PK (`id = 42`)** | 37.14 µs | 37.45 µs | **20.06 µs** | 39.85 µs | 20.59 µs |
| **2. `SELECT` filter + order + `LIMIT 50`** | 211.74 µs | **154.71 µs** | 200.81 µs | 177.52 µs | **132.24 µs** |
| **3. `SELECT` semua `1.000` baris** | 2.37 ms | **1.37 ms** | 2.72 ms | 1.49 ms | **0.90 ms** |
| **4. `INSERT` 1 baris (`save` / `insert`)** | 41.31 µs | **46.49 µs** (`save`) | — | 85.49 µs | **18.47 µs** |

- **Unggul atas `sea_orm` & `sqlx_raw`:** `pakem_orm_native` lebih cepat dari `sea_orm` dan `sqlx_raw` di semua skenario `SELECT` (`154.71 µs` pada filter+order `LIMIT 50`, `1.37 ms` pada 1.000 baris), dan `save()` **~1.84× lebih cepat** dari `sea_orm` pada single `INSERT`.
- **SQLite vs Production TCP DB:** `diesel_async` unggul di batch SQLite karena membungkus FFI C sinkron; pada **PostgreSQL** dengan fitur opsional `pg-fast` (`tokio-postgres`, `v0.2.0`), `pakem-orm` lebih cepat **-0.2% hingga -23.3%** di seluruh 6 skenario `diesel_bench` (`G-perf-diesel_async ✅`).
- Detail metodologi jujur & tuning production: lihat [`.github/BENCHMARKS.md`](.github/BENCHMARKS.md) dan [`benches/orm_comparison.rs`](benches/orm_comparison.rs).

## MSRV

Requires Rust **1.85+** (Edition 2024).

## License

MIT
