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

Benchmark *apples-to-apples* menggunakan Criterion (`cargo bench --bench orm_comparison`) pada SQLite in-memory (`1.000` baris data awal) setelah tuning production:

| Skenario | `sqlx_raw` (Baseline) | `pakem_orm_native` | `pakem_orm_query_builder` | `sea_orm` | `diesel_async` |
| --- | ---: | ---: | ---: | ---: | ---: |
| **1. `SELECT` 1 baris by PK (`id = 42`)** | 20.34 µs | 21.50 µs | 20.42 µs | 37.93 µs | **19.98 µs** |
| **2. `SELECT` filter + order + `LIMIT 50`** | 199.29 µs | 200.71 µs | 199.15 µs | 175.93 µs | **135.67 µs** |
| **3. `SELECT` semua `1.000` baris** | 2.33 ms | 2.34 ms | 2.58 ms | 1.46 ms | **0.86 ms** |
| **4. `INSERT` 1 baris (`save` / `insert`)** | 23.75 µs | **27.88 µs** (`save`) | — | 86.26 µs | **18.12 µs** |

- **Zero-overhead di atas `sqlx`:** `pakem_orm_native` menempel ketat `sqlx_raw` di seluruh skenario `SELECT` (< 1–6% selisih), **~1.8× lebih cepat** dari `sea_orm` pada PK lookup, dan `save()` **~3.1× lebih cepat** dari `sea_orm` pada single `INSERT`.
- **Batch decode SQLite vs Production TCP DB:** `diesel_async` unggul pada batch decode 50–1.000 baris di SQLite karena membungkus FFI C sinkron (sedangkan `sqlx-sqlite` memakai worker channel per-row). Pada **PostgreSQL, MySQL, dan MSSQL** (TCP async murni), penalti channel SQLite tidak berlaku.
- Detail metodologi jujur & 3 tuning production: lihat [`.github/BENCHMARKS.md`](.github/BENCHMARKS.md) dan [`benches/orm_comparison.rs`](benches/orm_comparison.rs).

## MSRV

Requires Rust **1.85+** (Edition 2024).

## License

MIT
