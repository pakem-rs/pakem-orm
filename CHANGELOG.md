# Changelog — `pakem-orm`

Semua perubahan penting pada crate **`pakem-orm`** didokumentasikan di dalam berkas ini.

Format pencatatan mengacu pada [Keep a Changelog](https://keepachangelog.com/en/1.0.0/) dan mengikuti standar [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

---

## [Unreleased]

### ⚡ Benchmark Suite
- Menambahkan benchmark Criterion SQLite di `benches/orm_bench.rs` (`pakem-orm`, `pakem-native`, `sqlx-raw`, `diesel` sync `r2d2`).
- Menambahkan benchmark Criterion PostgreSQL async di `benches/pg_bench.rs` (`pakem-orm`, `pakem-native`, `sqlx-raw`, `diesel-async` + `deadpool`) dengan fitur `postgres`.

## [0.1.0] - 2026-11-30

### 🚀 Ekstraksi ORM Core Mandiri (Bebas Web Framework)
- Memisahkan seluruh lapisan database & ORM (`connection`, `model`, `orm`, `native`, `typed`, `transaction`, `migration`, `schema`, `factory`, `faker`, `observer`, `seeder`, `audit`, `facade`, `grammar`, `mssql_adapter`) dari `pakem` ke crate mandiri `pakem-orm`.
- Mendukung `#[pakem(crate = "::pakem_orm")]` untuk pemakaian standalone di luar `pakem` (Tokio, Axum, Actix, CLI, dll.).
- Fitur backend terpisah (`sqlite`, `postgres`, `mysql`, `mssql`), MSRV Rust `1.85` (Edition 2024).
