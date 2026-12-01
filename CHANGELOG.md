# Changelog — `pakem-orm`

Semua perubahan penting pada crate **`pakem-orm`** didokumentasikan di dalam berkas ini.

Format pencatatan mengacu pada [Keep a Changelog](https://keepachangelog.com/en/1.0.0/) dan mengikuti standar [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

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
