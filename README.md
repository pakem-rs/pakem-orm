# `pakem-orm`

[![Crates.io](https://img.shields.io/crates/v/pakem-orm.svg)](https://crates.io/crates/pakem-orm)
[![CI](https://github.com/pakem-rs/pakem-orm/actions/workflows/ci.yml/badge.svg)](https://github.com/pakem-rs/pakem-orm/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-amber.svg)](LICENSE)

Standalone native async ORM for Rust — **Productivity · Performance · Safety · Simplicity**, without any web framework dependencies.

Supports **SQLite**, **PostgreSQL** (`postgres` & `pg-fast`), **MySQL**, and **Microsoft SQL Server / MSSQL** (`mssql` pure-Rust TDS 7.3+ via `tiberius`, without ODBC).

---

## ✨ Key Features

- **Eloquent-Style Active Record, PivotSync & Stats (`QueryBuilder`)**: `Model::query(&pool)`, `find`, `all`, `create`, `save`, `delete`, `restore`, `force_delete`, `paginate`, `cursor_paginate`, `chunk_by_id`, `sole`, `agg_counts` (`PublishStats`), `PivotSync` (`sync`, `attach`, `detach`, `find_or_create_by_names`), `TxScope` (`tx_on_commit` / `tx_on_rollback`), and UTF-8 safe `AutoSlug`.
- **Full Native Pool Execution (`QueryBuilder` & `NativeQueryBuilder`)**: `Model::query(&pool)` and `Model::native(&pool)` execute directly on `SqlitePool`, `PgPool` (`postgres` / `pg-fast`), `MySqlPool`, or `bb8-tiberius` (MSSQL) — `sqlx::Any` is opt-in only via `any-fallback` (disabled by default since `0.5.0`), eliminating `AnyTypeInfo` errors on MySQL `DATE`/`TIME`/`DATETIME`/`TIMESTAMP`/`BIGINT UNSIGNED`.
- **Full Rust Type Support (`PakemModel`)**: `u64`, `u32`, `Decimal`, `NaiveDate`, `NaiveDateTime`, `DateTime<Utc>`, `serde_json::Value`, `Vec<u8>`, and `Option<...>` with lenient native decoding across SQLite, PostgreSQL (`postgres` & `pg-fast`), MySQL, and MSSQL.
- **Compile-Time Typed Columns (`Model::COLUMN`)**: `User::EMAIL.eq("a@b.id")`, `User::ID.desc()`, and cross-type `Pegawai::KD_PEGAWAI.cast("VARCHAR(50)").eq(kode)`.
- **BLOB & Lazy Columns**: Native `Option<Vec<u8>>` / `Vec<u8>` support, `#[pakem(lazy)]` exclusion from default `SELECT`, single-column `.value(Col)`, `.blob_len(Col)` (`DATALENGTH`/`LENGTH`), and `Row::bytes` / `Row::opt_bytes` / `Row::base64`.
- **3-Layer SQL Injection Safety**:
  1. `Ident` parser (1–4 part identifiers: `col`, `table.col`, `dbo.table.col`, `db.dbo.table.col`, `[bracket]`, `"double"`, `` `backtick` ``) with dialect bounds & alias consistency checks.
  2. `Expr`, `SqlType`, and `Func` whitelist (`col`, `val`, `cast`, `rtrim`, `ltrim`, `trim`, `upper`, `lower`, `coalesce`, `len`, `substr`, `concat`, `string_agg`).
  3. `&'static str` enforcement on `on_raw` and dialect-safe `Ident` / `Op` / `V: Into<Value>` checks on `QueryBuilder` & `TableQueryBuilder` (preserving `NVARCHAR` vs `BIGINT` types on MSSQL).
- **Parameterized Raw SQL & Stored Procedures (`DB::raw`, `DB::exec`, `DB::proc`)**: Accepts `&str` / `String` SQL and automatically rewrites `?` placeholders to `@P1..` (MSSQL) or `$1..` (Postgres) **only outside** `'...'` string literals, `"..."`/`[...]` identifiers, and `--` / `/* ... */` comments.
- **T-SQL Enterprise Features**: `top(n)`, `table_hint("NOLOCK" | "READPAST" | "UPDLOCK" | ...)`, `lock_for_update()` (`WITH (UPDLOCK, READPAST)` on MSSQL, `FOR UPDATE SKIP LOCKED` on Postgres/MySQL), `with_cte`, `outer_apply_sub`, `cross_apply_sub`, and `string_agg`.
- **Lenient Row Decoding (`row_decoder` & `mssql_adapter::decode_column`)**: Exhaustive `tiberius::ColumnData` decoding (`Binary`/`Image` -> `Bytes`, `DateTimeOffset`/`Date`/`Time`/`DateTime2` -> ISO-8601, `Numeric` -> `Decimal`, `Xml` -> `String`) with zero `_ => Null` fallback.

---

## 📦 Installation & Feature Flags

```toml
[dependencies]
pakem-orm = { version = "0.7.0", features = ["sqlite", "postgres", "mssql"] }
pakem-derive = "1.5.0"
serde = { version = "1", features = ["derive"] }
```

| Feature | Description |
| --- | --- |
| `sqlite` *(default)* | SQLite via `sqlx/sqlite` |
| `postgres` | PostgreSQL via `sqlx/postgres` |
| `pg-fast` | PostgreSQL + `tokio-postgres` pipelined fast path |
| `mysql` | MySQL / MariaDB via `sqlx/mysql` |
| `mssql` | Pure-Rust MSSQL TDS 7.3+ via `tiberius` + `bb8-tiberius` |
| `any-fallback` | Opt-in legacy `sqlx::Any` fallback (`Pool<Any>`); mati secara bawaan sejak `0.5.0` |
| `all` | Enables `sqlite`, `postgres`, `mysql`, and `mssql` |

### Teruji pada

| Database | Versi / Image | Status CI & Cara Menjalankan |
| --- | --- | --- |
| SQLite | `3.x` (in-memory) | Otomatis di `cargo test` & CI |
| MySQL | `mysql:8.4` | `docker compose --profile test-db up -d mysql` + `--features mysql-tests -- --ignored` |
| MariaDB | `mariadb:11.7` | `docker compose --profile test-db up -d mariadb` + `--features mysql-tests -- --ignored` |
| PostgreSQL | `postgres:17` | `docker compose --profile test-db up -d postgres` + `--features pg-tests -- --ignored` |
| SQL Server | `mcr.microsoft.com/mssql/server:2022-latest` | `docker compose --profile test-db up -d mssql` + `--features mssql-tests -- --ignored` |

---

## 1. Quickstart & Connecting (`DatabasePool`)

```rust
use pakem_orm::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Clone, Default, PakemModel)]
#[pakem(table = "users", crate = "::pakem_orm")]
pub struct User {
    #[primary_key]
    pub id: i64,
    pub name: String,
    pub email: String,
    pub deleted_at: Option<String>, // Enables Smart Soft Deletes automatically
}

#[tokio::main]
async fn main() -> Result<(), sqlx::Error> {
    let pool = DatabasePool::connect("sqlite::memory:").await?;
    // Postgres: "postgres://user:pass@localhost:5432/app"
    // MySQL:    "mysql://user:pass@localhost:3306/app"
    // MSSQL:    "sqlserver://sa:Pass@localhost:1433;database=app;TrustServerCertificate=true"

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

---

## 2. Model Definition (`#[derive(PakemModel)]`)

- `#[pakem(table = "nama_tabel", crate = "::pakem_orm")]` (or `#[table("nama_tabel")]` inside `pakem` framework).
- `#[primary_key]` (defaults to `id` if omitted).
- `#[pakem(lazy)]` (or `#[lazy]`): excludes heavy columns (such as `foto: Option<Vec<u8>>` BLOBs) from default `SELECT` lists (`User::SELECT_COLUMNS`), while still allowing targeted retrieval via `.value(User::FOTO)` or `.blob_len(User::FOTO)`.
- `deleted_at: Option<String>`: automatically enables soft-delete filtering (`deleted_at IS NULL` in `find`, `all`, `query`, `native`, plus `.with_trashed()`, `.only_trashed()`, `.restore()`, `.force_delete()`).
- **No `#[derive(FromRow)]` needed**: `PakemModel` generates lenient `FromRow` implementations for `AnyRow`, `SqliteRow`, `PgRow`, `MySqlRow`, and `FromMssqlRow` (when `mssql` is enabled).

---

## 3. Typed Columns, Conditions & Nested Grouping

Every column generates an uppercase constant on the struct (`User::ID`, `User::EMAIL`, `Pegawai::KD_PEGAWAI`, etc.):

```rust
// Basic typed comparison & ordering
let rows = User::native(&pool)
    .where_col(User::NAME.like("A%"))
    .where_col(User::DELETED_AT.is_null())
    .order_col(User::ID.desc())
    .get()
    .await?;

// Cross-type CAST comparison (e.g., INT vs VARCHAR on MSSQL)
let pegawai = Pegawai::native(&pool)
    .where_col(Pegawai::KD_PEGAWAI.cast("VARCHAR(50)").eq("00123"))
    .first()
    .await?;
```

Available typed methods on `Column<M, T>`:
- Comparisons: `.eq(v)`, `.ne(v)`, `.gt(v)`, `.gte(v)`, `.lt(v)`, `.lte(v)`, `.like(v)`, `.is_null()`, `.is_not_null()`
- Ordering: `.asc()`, `.desc()`
- Type casting: `.cast("VARCHAR(50)")` -> `.eq(v)`, `.ne(v)`, `.like(v)` (validated against `SqlType` whitelist)

### Grouped Conditions (`where_group` / `or_where_group`)

```rust
let results = User::query(&pool)
    .where_eq("status", "active")
    .where_group(|q| {
        q.where_like("name", "%budi%")
         .or_where_like("email", "%budi%")
    })
    .get()
    .await?;
// Compiles to: WHERE status = ? AND (name LIKE ? OR email LIKE ?) AND deleted_at IS NULL
```

### Complete `QueryBuilder` Method Reference

- **Selection**: `.select("id, name")`, `.select_expr(expr, Some("alias"))`, `.distinct()`
- **Filtering**: `.where_eq`, `.where_ne`, `.where_gt`, `.where_gte`, `.where_lt`, `.where_lte`, `.where_like`, `.where_in`, `.where_not_in`, `.where_null`, `.where_not_null`, `.where_between`, `.where_col`, `.or_where_col`, `.where_group`, `.or_where_group`, `.where_expr`, `.or_where_expr`, `.where_column`, `.where_date`, `.where_year`, `.where_month`, `.where_has`, `.when`, `.when_some`
- **Ordering / Grouping**: `.order_by(col, dir)`, `.order_col(order)`, `.order_by_expr(expr, dir)`, `.group_by(col)`, `.having(col, op, val)`
- **Joins**: `.join`, `.inner_join`, `.left_join`, `.right_join`, `.cross_join`, `.on(left, right)`, `.or_on(left, right)`, `.on_raw("...", binds)`
- **Pagination & Chunking**: `.limit(n)`, `.offset(n)`, `.paginate(page, per_page)`, `.cursor_paginate(cursor, per_page)`, `.chunk_by_id(size, |batch| ...)`
- **Aggregates & Inspection**: `.count()`, `.exists()`, `.sum(col)`, `.avg(col)`, `.min(col)`, `.max(col)`, `.to_sql()`, `.to_sql_with_bindings()`
- **Mutations**: `.insert(...)`, `.update(...)`, `.increment(col, by)`, `.decrement(col, by)`, `.delete()`, `.force_delete()`, `.restore()`

---

## 4. BLOBs & `#[pakem(lazy)]` Columns

Mark heavy binary columns (`Option<Vec<u8>>`) with `#[pakem(lazy)]` so list queries never transfer megabytes of image data unnecessarily:

```rust
#[derive(Debug, Clone, Default, Serialize, Deserialize, PakemModel)]
#[pakem(table = "dbo.pegawai", crate = "::pakem_orm")]
pub struct Pegawai {
    #[primary_key]
    pub id: i64,
    pub kd_pegawai: String,
    pub nama: String,
    #[pakem(lazy)]
    pub foto: Option<Vec<u8>>,
}

// Default `get()` selects `id, kd_pegawai, nama` (skips `foto`)
let list = Pegawai::native(&pool).limit(50).get().await?;

// Targeted single-column BLOB fetch (no raw SQL needed!)
let foto: Option<Vec<u8>> = Pegawai::native(&pool)
    .where_col(Pegawai::KD_PEGAWAI.cast("VARCHAR(50)").eq("PG-001"))
    .value(Pegawai::FOTO)
    .await?
    .filter(|b| !b.is_empty());

// Check BLOB byte length using DATALENGTH (MSSQL) / OCTET_LENGTH (PG/MySQL) / LENGTH (SQLite)
let size: Option<i64> = Pegawai::native(&pool)
    .where_col(Pegawai::KD_PEGAWAI.eq("PG-001"))
    .blob_len(Pegawai::FOTO)
    .await?;
```

---

## 5. Safe `Expr`, `Ident` (1–4 Parts), & Dialect Functions

All identifiers pass through `Ident::parse` (1–4 parts: `col`, `table.col`, `schema.table.col`, `db.schema.table.col` on MSSQL) and all SQL types/functions are whitelisted:

```rust
use pakem_orm::{cast, coalesce, col, concat, len, lower, ltrim, rtrim, string_agg, substr, trim, upper, val};

// Cross-dialect STRING_AGG / GROUP_CONCAT
let q = Pegawai::query(&pool)
    .select_expr(string_agg(Pegawai::NAMA, ","), Some("names"))
    .group_by("dept");

// Safe CAST & function composition
let expr = trim(coalesce(vec![cast(col("dbo.pegawai.kd_pegawai"), "VARCHAR(50)"), val("")]));
```

Supported `SqlType` whitelist: `VARCHAR(n)` / `VARCHAR(MAX)`, `NVARCHAR(n)` / `NVARCHAR(MAX)`, `CHAR(n)`, `INT`, `BIGINT`, `DECIMAL(p,s)`, `DATE`, `DATETIME`, `DATETIME2`, `BIT`, `FLOAT`.

---

## 6. T-SQL & Enterprise Dialects (WP6)

```rust
// 1. SELECT TOP (n) on MSSQL (LIMIT n on SQLite/PG/MySQL)
let top5 = Pegawai::query(&pool).top(5).order_col(Pegawai::ID.desc()).get().await?;

// 2. Whitelisted Table Hints (NOLOCK, READPAST, UPDLOCK, ROWLOCK, HOLDLOCK, NOWAIT)
let fast_read = Pegawai::query(&pool).table_hint("NOLOCK").get().await?;

// 3. Row Locking (WITH (UPDLOCK, READPAST) on MSSQL, FOR UPDATE SKIP LOCKED on PG/MySQL)
let locked = Pegawai::query(&pool).lock_for_update().where_eq("status", "pending").get().await?;

// 4. CTE (WITH alias AS (...))
let active_sub = Pegawai::query(&pool).where_eq("is_active", true);
let with_cte = Pegawai::query(&pool).with_cte("active_pegawai", active_sub).get().await?;

// 5. OUTER APPLY / CROSS APPLY (LEFT JOIN LATERAL / CROSS JOIN LATERAL on PG/MySQL)
let latest_sub = Pegawai::query(&pool).top(1).order_col(Pegawai::ID.desc());
let applied = Pegawai::query(&pool).outer_apply_sub(latest_sub, "latest").get().await?;
```

---

## 7. Parameterized Raw SQL & Stored Procedures (`DB::raw`, `DB::exec`, `DB::proc`)

When you need custom SQL, `DB::raw` and `DB::exec` accept `&str` / `String` (and `DB::proc` validates procedure names via `Ident`) and automatically rewrite `?` placeholders to `@P1, @P2` (MSSQL) or `$1, $2` (Postgres) **only outside** `'...'` string literals and `--` / `/* ... */` comments:

```rust
// SELECT returning Vec<Row> / Option<Row> / Option<T> / scalars
let rows: Vec<Row> = DB::raw(&pool, "SELECT kd_pegawai, nama FROM dbo.pegawai WHERE dept = ?", ["IT"])
    .get()
    .await?;

let nama: Option<String> = DB::raw(&pool, "SELECT nama FROM dbo.pegawai WHERE kd_pegawai = ?", [kode])
    .value_string()
    .await?;

let count: Option<i64> = DB::raw(&pool, "SELECT COUNT(*) AS total FROM dbo.pegawai", ())
    .value_int()
    .await?;

let foto: Option<Vec<u8>> = DB::raw(&pool, "SELECT foto FROM dbo.pegawai WHERE kd_pegawai = ?", [kode])
    .value_bytes()
    .await?;

// Mutations (INSERT / UPDATE / DELETE) returning rows affected
let affected: u64 = DB::exec(
    &pool,
    "UPDATE dbo.pegawai SET nama = ? WHERE kd_pegawai = ?",
    ["O'Brien; -- safe", "PG-001"],
).await?;

// Stored Procedures (MSSQL EXEC / Postgres SELECT * FROM / MySQL CALL)
let sp_rows: Vec<Row> = DB::proc(&pool, "dbo.sp_rekap_absensi", [2026i64, 12i64]).await?;
```

### `Row` Dynamic Getters

For `DB::raw` or `tx.table(...)`:
- `row.string("col")?` (`Result<String, sqlx::Error>`)
- `row.text("col")?` (trimmed `String`)
- `row.int("col")?` (`i64`)
- `row.float("col")?` (`f64`)
- `row.bool("col")?` (`bool`)
- `row.bytes("col")?` (`Result<Vec<u8>, sqlx::Error>` — decodes both JSON byte arrays and Base64)
- `row.opt_bytes("col")?` (`Result<Option<Vec<u8>>, sqlx::Error>`)
- `row.base64("col")?` (`Result<String, sqlx::Error>`)
- `row.get_as::<T>("col")?`

---

## 8. Transactions & Ergonomic `TableQueryBuilder` (`DB::begin` & `DB::transaction`)

```rust
// Closure-based auto-commit / auto-rollback
let total = DB::transaction(&pool, |tx| async move {
    tx.table("accounts").where_eq("id", 1).decrement("balance", 100).await?;
    tx.table("accounts").where_eq("id", 2).increment("balance", 100).await?;
    Ok::<_, sqlx::Error>(100.0)
}).await?;

// Multi-column order_by, OR filters, date helpers, and SQL Server TOP(n) / OFFSET-FETCH
let tx = DB::begin(&pool).await?;
let rows = tx.table("dbo.users AS u")
    .where_eq("u.username", "123456") // Preserves Value::Text (NVARCHAR) — no nvarchar->bigint error
    .or_where_group(|g| g.where_year("u.created_at", 2026).where_raw("u.is_active = ?", [1]))
    .order_by("u.created_at", "DESC")
    .order_by("u.id", "DESC")
    .limit(100) // Emits `SELECT TOP (100)` on MSSQL, `LIMIT 100` on SQLite/PG/MySQL
    .get()
    .await?;
```

---

## 9. Benchmark (`pakem-orm` vs `sqlx` vs `sea-orm` vs `diesel-async`)

Criterion (`cargo bench --bench orm_comparison`) on SQLite in-memory (`1,000` rows, `pakem-orm v0.4.1+` Full Native Pool):

| Scenario | `sqlx_raw` (Baseline) | `pakem_orm_native` | `pakem_orm_query_builder` | `sea_orm` | `diesel_async` |
| --- | ---: | ---: | ---: | ---: | ---: |
| **1. `SELECT` 1 row by PK (`id = 42`)** | 70.81 µs | 64.43 µs | **46.43 µs** | 72.43 µs | **26.32 µs** |
| **2. `SELECT` filter + order + `LIMIT 50`** | 266.87 µs | **227.59 µs** | 234.99 µs | 233.29 µs | **167.05 µs** |
| **3. `SELECT` all `1,000` rows** | 2.614 ms | **1.869 ms** | 2.650 ms | 1.890 ms | **1.301 ms** |
| **4. `INSERT` 1 row (`save` / `insert`)** | 66.13 µs | **78.07 µs** (`save`) | — | 148.96 µs | **25.46 µs** |

On **PostgreSQL** with `pg-fast` (`tokio-postgres`), `pakem-orm` is **0.2% to 23.3% faster** than `diesel-async` across all 6 `diesel_bench` scenarios. See [`.github/BENCHMARKS.md`](.github/BENCHMARKS.md) and [`benches/orm_comparison.rs`](benches/orm_comparison.rs).

---

## MSRV & License

Requires Rust **1.85+** (Edition 2024). Licensed under **MIT**.
