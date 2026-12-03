# Changelog — `pakem-orm`

Semua perubahan penting pada crate **`pakem-orm`** didokumentasikan di dalam berkas ini.

Format pencatatan mengacu pada [Keep a Changelog](https://keepachangelog.com/en/1.0.0/) dan mengikuti standar [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

---

## [0.2.0] - 2026-12-04

### ⚡ Backend Opsional `pg-fast` (`tokio-postgres`) & Streaming Decode (Lolos `G-perf-async`)
- **Fitur Opsional `pg-fast`**: Menambahkan driver opsional `tokio-postgres` + statement cache `DatabasePool::prepare_cached_pg()` + `Model::from_tokio_pg_row()` dan makro `__pakem_if_pg_fast!`.
- **Streaming `NativeQueryBuilder::get()` untuk Postgres**: Jalur `pg-fast` memakai `client.query_raw` streaming, sedangkan jalur `sqlx::PgPool` memakai `fetch()` streaming + `.persistent(true)` tanpa alokasi buffer `Vec<PgRow>` maupun `PgArguments` saat tidak ada bind.
- **Benchmark `diesel_bench` (PostgreSQL lokal)**: Memenuhi gate `G-perf-async` (lebih cepat dari `diesel-async` di seluruh skenario) dan `G-hard`.
- **Dependensi**: Memperbarui `pakem-derive` ke `1.1.1`.

---

## [0.1.3] - 2026-12-03

### 🚀 MSSQL Parameterized Adapter, `insert_batch` & CI
- **MSSQL Parameter Binding (`mssql_adapter`)**: Menambahkan `MssqlParam`, `query_params`, `query_first_params`, dan `execute_params` dengan placeholder `@P1, @P2, ...` (`tiberius::Query`) agar bebas SQL injection tanpa `format!()` / escaping manual.
- **Serialisasi `DATETIME` & `NUMERIC` Tiberius**: Memperbaiki `row_to_json` agar `DateTime`, `SmallDateTime`, `DateTime2`, `Date`, dan `Time` diformat ke ISO-8601 (`YYYY-MM-DD HH:MM:SS`) serta `Numeric` menjadi angka JSON.
- **Batch Insert ACID (`TableQueryBuilder::insert_batch`)**: Menggabungkan banyak baris menjadi satu `INSERT INTO ... VALUES (...), (...), (...)` di dalam `DB::transaction` dengan auto-chunking (terverifikasi lewat `test_table_query_builder_insert_batch`).
- **CI All-Features & Dokumentasi**: Menambahkan `.github/workflows/ci.yml` (`cargo check/test --all-features`) dan menyelaraskan `README.md` dengan filosofi PAKEM.

---

## [0.1.2] - 2026-12-01

### ⚡ Optimasi Performa & Dukungan Production
- **Batch Decoding Sinkron (`NativeQueryBuilder::get`)**: Mengganti `try_map(...).fetch_all(...)` dengan `fetch_all(...)` + loop *positional decode* sinkron (`T::from_sqlite_row`, `from_pg_row`, `from_mysql_row`), memangkas latensi query batch SQLite 50–1.000 baris hingga mengungguli `sea-orm` dan `sqlx_raw`.
- **Single-Row `first()`**: Menggunakan `fetch_optional` langsung tanpa alokasi `Vec`.
- **Native Parameterized MSSQL (`NativeQueryBuilder`)**: Menambahkan dukungan `#[cfg(feature = "mssql")]` pada `get()`, `first()`, `count()`, serta `TOP (N)` / `OFFSET FETCH` pada `build_select_sql` dengan binding parameter `@p1, @p2, ...`.
- **Tuning Pool Production**: Konfigurasi `PgPoolOptions`, `MySqlPoolOptions`, dan `SqlitePoolOptions` dengan `DB_MAX_CONNECTIONS` (default `20`), `DB_MIN_CONNECTIONS` (default `2`), `acquire_timeout(5s)`, dan `idle_timeout(300s)`.

---

## [0.1.1] - 2026-12-01

### 🐛 Perbaikan Bug
- Menambahkan dependensi `url = "2"` (opsional, aktif bersama fitur `mssql`) pada `Cargo.toml` untuk memperbaiki error kompilasi `E0433: cannot find module or crate 'url'` pada `ConnectionManager::url_to_jdbc` saat fitur `mssql` diaktifkan.

---

## [0.1.0] - 2026-11-30

### 🚀 Ekstraksi ORM Core Mandiri (Bebas Web Framework)
- Memisahkan seluruh lapisan database & ORM (`connection`, `model`, `orm`, `native`, `typed`, `transaction`, `migration`, `schema`, `factory`, `faker`, `observer`, `seeder`, `audit`, `facade`, `grammar`, `mssql_adapter`) dari `pakem` ke crate mandiri `pakem-orm`.
- Mendukung `#[pakem(crate = "::pakem_orm")]` untuk pemakaian standalone di luar `pakem` (Tokio, Axum, Actix, CLI, dll.).
- Fitur backend terpisah (`sqlite`, `postgres`, `mysql`, `mssql`), MSRV Rust `1.85` (Edition 2024).
