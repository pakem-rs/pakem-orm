# Changelog — `pakem-orm`

Semua perubahan penting pada crate **`pakem-orm`** didokumentasikan di dalam berkas ini.

Format pencatatan mengacu pada [Keep a Changelog](https://keepachangelog.com/en/1.0.0/) dan mengikuti standar [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

---

## [0.9.0] - 2026-12-30

### ✨ Half-Open Date Range & Multi-Column `where_any_like` (GitHub Issue `framework#29`)
- **Helper Batas Tanggal *SARGable* (`src/cond.rs`)**:
  - Menambahkan `date_start_bound` dan `date_next_day_bound` yang aman untuk pergantian tahun, tahun kabisat, dan validasi input tanpa panic.
- **Method Baru `QueryBuilder` & `TableQueryBuilder` (`src/orm.rs`, `src/transaction.rs`)**:
  - Menambahkan `where_date_gte`, `where_date_lte`, dan `where_date_between` memakai *half-open interval* (`>= start 00:00:00` dan `< next_day 00:00:00`) agar ramah B-tree index dan akurat untuk `DATE` maupun `DATETIME`/`DATETIME2`.
  - Menambahkan `where_any_like(columns, pattern)` untuk pencarian grup `(col_a LIKE ? OR col_b LIKE ?)` dengan no-op aman saat slice kolom kosong.
- **Pengujian (`tests/issue29_track_c_test.rs`)**: Menambahkan uji batas tanggal serta uji integrasi SQLite untuk seluruh method baru.

---

## [0.8.0] - 2026-12-23

### ✨ Phase 12 — `TestTxGuard`, `CURRENT_REQUEST_ID` & Production Slow-Query Redactor
- **Auto-Rollback Test Isolation (`testing` feature, `src/ambient.rs`)**:
  - Menambahkan feature opt-in `testing = []` (tidak diaktifkan di `default` atau `all`).
  - Menambahkan `TestTxGuard` (`begin`, `tx`, `scope`, `commit_hook_names`, `commit_hook_count`, `assert_commit_hook_count`, `rollback`, `Drop` non-panic), `run_tx_test`, dan `tx_on_commit_named(name, f)` dengan `SAVEPOINT` monotonik (`pakem_sp_<n>`) serta penekanan side-effect `tx_on_commit` pada mode pengujian.
- **Request ID Context (`src/ambient.rs`)**:
  - Menambahkan `CURRENT_REQUEST_ID` (`tokio::task_local!`), `current_request_id()`, dan `scope_request_id(id, fut)`.
- **Production Slow-Query Observability (`src/ambient.rs`)**:
  - Menambahkan `QueryObsConfig` (`PAKEM_SLOW_QUERY_MS`, `PAKEM_SLOW_QUERY_ERROR_MS`, `PAKEM_QUERY_FINGERPRINT_MAX_LEN`), atomic counters (`TOTAL_QUERIES`, `SLOW_QUERIES`), `fingerprint_sql` (redaksi literal `'...'` & angka, UTF-8 safe), dan `log_slow_query_if_needed`.

---

## [0.7.1] - 2026-12-22

### 🔧 Penyelarasan Dependensi
- Menyelaraskan constraint dependensi `pakem-derive` di `Cargo.toml` ke `1.6.0` agar selaras dengan rilis ekosistem terbaru tanpa drift `Cargo.lock`.

---

## [0.7.0] - 2026-12-19

### ✨ Phase 10b — `TxScope` Hooks, Ambient `Tx`, Cross-DB `PivotSync`, `agg_counts` & `AutoSlug`
- **Unified Ambient Transaction & Savepoint-Aware `TxScope` (`src/ambient.rs`, `src/transaction.rs`, `src/facade.rs`)**:
  - Memindahkan `AMBIENT_TX` / `current_tx()` ke `pakem-orm` dan menambahkan `run_transactional_on`, `tx_on_commit` (FIFO di luar lock DB), `tx_on_rollback` (LIFO), isolasi panic `catch_unwind` + `tracing::error!`, serta `warn_if_ambient_tx_write` pada build debug.
  - Menambahkan `exec_native_raw`, `fetch_native_raw`, `model_find`, `model_update_binds`, `model_insert_binds`, `model_delete`, serta `ToModelBind: Sync`.
- **Cross-DB `PivotSync` & `find_or_create_by_names` (`src/pivot.rs`)**:
  - Sinkronisasi `belongs_to_many` (`sync`, `attach`, `detach`, `SyncReport`) bebas N+1 dengan sort+dedup ID, chunking ≤ 500 bind/statement, serta SQL idempoten lintas SQLite/Postgres/MySQL/MSSQL (`MERGE ... WITH (HOLDLOCK)`).
- **Single-Round-Trip Stats (`QueryBuilder::agg_counts`, `PublishStats`, `src/orm.rs`)**:
  - Menghitung `total`, `published`, `draft`, dan `scheduled` dalam 1 query dengan `COALESCE(SUM(...), 0)` dan filter soft-delete otomatis.
- **`AutoSlug` UTF-8 Safe & Bounded Retry (`src/observer.rs`)**:
  - Pemotongan aman `char_indices()` (`slugify_with_max`), validasi tabel `Ident::parse`, dan retry terbatas `MAX_ATTEMPTS = 16` (`base`, `base-2`, `base-3`, ...) lalu fallback UUID pendek.
- **Dev-Only Query Telemetry (`#[cfg(debug_assertions)]`)**:
  - Melacak jumlah query, durasi, dan peringatan `tracing::warn!` bila bentuk SQL yang sama dieksekusi > 5 kali dalam satu request.

---

## [0.6.0] - 2026-12-14

### ✨ Phase 10 — `Search` Multi-Kolom Aman Wildcard & Sequence Atomik (`pakem_sequences`)
- **`Search` & `TableQueryBuilder::where_search` (`src/search.rs`, `src/transaction.rs`)**:
  - Menambahkan builder `Search::new(term).columns([...]).related(table, fk, pk, [...])` dengan validasi identifier 1–4 bagian, pembatasan panjang 100 karakter, serta escape `%`, `_`, dan `\`.
  - Mendukung mode `.starts_with()`, `.exact()`, dan `.words()` (`AND` antar kata, `OR` antar kolom), memakai `ILIKE` di PostgreSQL dan `LIKE ... ESCAPE '\'` di SQLite/MySQL/SQL Server, terbungkus dalam `Cond::Group` yang aman.
- **Atomic Sequence (`Transaction::ensure_sequences_table`, `next_sequence`, `seed_sequence`)**:
  - Menambahkan operasi sequence atomik lintas dialek di `pakem_sequences` (`ON CONFLICT ... RETURNING` untuk SQLite/PostgreSQL, `LAST_INSERT_ID(last_value + 1)` pada koneksi yang sama untuk MySQL/MariaDB, dan `MERGE ... WITH (HOLDLOCK) ... OUTPUT INSERTED.last_value` untuk SQL Server).

---

## [0.5.4] - 2026-12-12

### 🐛 Perbaikan Kompilasi `--all-features` (`pg-fast` & `any-fallback`)
- **Dukungan Tipe Lanjutan di `pg-fast` (`src/row_decoder.rs`)**:
  - Menambahkan trait `FromTokioPgField` dan `try_get_tokio_pg_field` untuk `u64`, `NaiveDate`, `NaiveDateTime`, `Decimal`, `serde_json::Value`, dan `Option<T>`.
- **Binding `any-fallback` Tanpa Batas Lifetime (`src/row_decoder.rs`)**:
  - Menambahkan `bind_model_fields_to_any` agar `save()` di `pakem-derive 1.3.3` dapat mengikat `NaiveDate`, `NaiveDateTime`, `Decimal`, `serde_json::Value`, dan `u64` ke `sqlx::Any` secara aman.

---

## [0.5.3] - 2026-12-12

### 🐛 Perbaikan MSSQL `TOP (n)` & Tipe Binding `TableQueryBuilder` (`pakem-rs/framework#25`)
- **Dialect-Aware `limit` & `offset` di `TableQueryBuilder::compile_select_checked` (`src/transaction.rs`)**:
  - Untuk `DatabaseKind::Mssql` tanpa `offset`, `.limit(n)` kini menghasilkan `SELECT TOP (n) ...` (kompatibel dengan SQL Server 2008/2012+) alih-alih `LIMIT n`.
  - Untuk `DatabaseKind::Mssql` dengan `offset`, kini menghasilkan `ORDER BY (SELECT NULL) OFFSET ... ROWS` (dan `FETCH NEXT ... ROWS ONLY` bila `limit` disetel).
- **Preservasi Tipe String vs Integer pada Filter `TableQueryBuilder` (`src/transaction.rs`)**:
  - Mengubah metode filter `TableQueryBuilder` (`where_eq`, `where_ne`, `where_like`, `where_gt`, `where_gte`, `where_lt`, `where_lte`, `where_op`, `or_where`, `or_where_*`) dari `V: ToString` + `string_to_value` menjadi `V: Into<Value>`, sehingga string numerik (seperti `where_eq("username", "123456")`) tetap di-bind sebagai `NVARCHAR` dan tidak memicu error SQL Server `Error converting data type nvarchar to bigint (code: 8114)`.
  - Memperbarui `string_to_value` agar nilai dengan *leading zero* (mis. `"00123"`) tetap menjadi `Value::Text`.

---

## [0.5.2] - 2026-12-11

### 🐛 Perbaikan Parameter Binding MSSQL di `TableQueryBuilder` (`src/transaction.rs`)
- Mengganti `conn.simple_query(&compiled.sql)` dan `execute_raw(&sql)` tanpa bind pada seluruh cabang `TxInner::Mssql` di `TableQueryBuilder` (`get`, `count_expr`, `decrement`, `increment`, `insert`, `update`, `delete`, `restore`, `force_delete`) dengan `tiberius::Query::new` + helper `bind_mssql_value`, `tx_fetch_rows_mssql`, `tx_fetch_count_mssql`, dan `tx_execute_values_mssql`.
- Memperbaiki error `Must declare the scalar variable "@P1"` saat memakai `req.table(...).where_eq(...).get()` / `.first()` / `.count()` / mutasi berparameter pada SQL Server.

---

## [0.5.1] - 2026-12-11

### ✨ Ergonomi `TableQueryBuilder` & `DB::raw` Fleksibel (`pakem-rs/framework#24`)
- **Multi-Kolom `.order_by()` (`src/transaction.rs`)**:
  - `TableQueryBuilder::order_by(col, dir)` kini mendorong ekspresi ke `order_exprs` sehingga dapat dirantai untuk lebih dari satu kolom (`ORDER BY col1 DESC, col2 DESC`).
- **Filter `OR`, Raw, & Tanggal Lintas Dialek pada `TableQueryBuilder` (`src/transaction.rs`)**:
  - Menambahkan `.where_op`, `.or_where`, `.or_where_eq`, `.or_where_ne`, `.or_where_like`, `.or_where_gt`, `.or_where_gte`, `.or_where_lt`, `.or_where_lte`, `.or_where_null`, `.or_where_not_null`, serta `.or_where_group(|g| ...)`.
  - Menambahkan `.where_raw(sql, binds)` dan `.or_where_raw(sql, binds)`.
  - Menambahkan `.where_date`, `.or_where_date`, `.where_year`, `.or_where_year`, `.where_month`, dan `.or_where_month`.
- **Lifetime `DB::raw` & `DB::exec` (`src/facade.rs`)**:
  - Melonggarkan `DB::raw` ke `impl Into<Cow<'a, str>>` (`RawQueryBuilder<'a>`) dan `DB::exec` ke `impl AsRef<str>` sehingga SQL berparameter lokal (`&String` / `&str`) dapat langsung dipakai dengan tetap mempertahankan placeholder `?` + `binds`.

---

## [0.5.0] - 2026-12-11

### 🚀 Phase 8: Kompatibilitas Skema Lintas Database, Konsolidasi Jalur Native, & Penutupan `sqlx::Any`
- **WP1 — Matriks Tipe Kompatibilitas (`tests/compat/`)**:
  - Menambahkan suite matriks `tests/compat/` dengan fixture `pakem_sqlite.sql`, `pakem_mysql.sql`, `pakem_pg.sql`, dan `pakem_mssql.sql`, feature flag `mysql-tests`, `pg-tests`, `mssql-tests`, serta `docker-compose.yml` untuk MySQL 8.4, MariaDB 11.7, PostgreSQL 17, dan SQL Server 2022.
- **WP2 — Konsolidasi Eksekusi Native (`src/native.rs`, `src/facade.rs`, `src/expr.rs`, `src/cond.rs`)**:
  - Mengganti `bind_sqlite`/`bind_pg`/`bind_mysql` dengan satu trait `NativeBackend` + `bind_native_value` dan makro `dispatch_native_sql!`.
  - Menyatukan aturan `Value::Null` (selalu mengikat `NULL` di daftar bind; `IS NULL` ditulis langsung oleh kompilator kondisi) serta validasi jumlah placeholder `?` vs bind pada `DB::exec`.
  - Menambahkan `SqlType::Text` (`CHAR` pada MySQL) dan `SqlType::DateTime`, serta menghilangkan literal `CAST(... AS TEXT)` di `orm.rs`, `audit.rs`, dan `native.rs`.
- **WP3 — Bind Bertipe Asli & `Value::UInt(u64)` (`src/cond.rs`, `src/native.rs`, `src/row.rs`)**:
  - Menambahkan `Value::UInt(u64)`, `Value::Bytes(Vec<u8>)`, `Row::uint`, `Row::opt_uint`, serta `NativeValueBind` / `NativeBind` untuk `NaiveDate`, `NaiveDateTime`, `Decimal`, `Uuid`, `Vec<u8>`, dan `u64` tanpa tambalan `CAST` di PostgreSQL.
- **WP4 — Penutupan Fallback `sqlx::Any` ke Balik Feature `any-fallback`**:
  - Menghapus `"any"` dari fitur bawaan `sqlx` dan memindahkannya ke feature opsional `any-fallback` (mati secara bawaan).
  - `DatabasePool`, `Model`, `Transaction`, `Audit`, `Observer`, dan `QueryBuilder` kini berjalan langsung di pool native (`SqlitePool`, `PgPool`, `MySqlPool`, `Mssql`).
- **WP5 — Dekoder Ketat & Model Bertipe (`src/row_decoder.rs`)**:
  - Tipe tak dikenal / non-teks di `try_pg_row_to_json` dan `try_mysql_row_to_json` kini mengembalikan error bernama (tidak ada lagi `_ => Null` diam-diam), `TIME` MySQL mendukung `> 24 jam`, dan zero-date `0000-00-00` dipetakan ke `None` untuk `Option<NaiveDate>`.
  - Menambahkan dekoder lenient dan `ToModelBind` untuk `u64`, `u32`, `Decimal`, `NaiveDate`, `NaiveDateTime`, `DateTime<Utc>`, dan `serde_json::Value`.
- **WP6 — Konfigurasi Pool & Statement Cache (`src/connection.rs`)**:
  - Menambahkan `PoolConfig` (`statement_cache_capacity`, `acquire_timeout`, `max_lifetime`, `idle_timeout`, `test_before_acquire`), `DatabasePool::connect_with_config`, pengaturan sesi `UTC` pada `after_connect`, serta `DatabasePool::http_status_for_error` (`PoolTimedOut` → `503`).

### ⚠️ Catatan Migrasi (`any-fallback`)
Mulai `0.5.0`, `DatabasePool.pool` (`Pool<Any>`) dan `DatabasePool::raw_pool()` tidak lagi aktif secara bawaan:
- **Disarankan**: gunakan pool native (`pool.sqlite()`, `pool.pg()`, `pool.mysql()`, `pool.mssql()`), `DB::raw`, `DB::exec`, `Model::query`, atau `Model::native`.
- **Kompatibilitas sementara**: aktifkan feature `any-fallback` di `Cargo.toml`:
  ```toml
  pakem-orm = { version = "0.5.0", features = ["sqlite", "any-fallback"] }
  ```

---

## [0.4.1] - 2026-12-11

### 🚀 Full Native Pool Routing & Perbaikan MySQL `DATE`/`TIME`/`DATETIME`/`TIMESTAMP`/`BIGINT UNSIGNED` (Closes #1)
- **Full Native Pool Execution (`src/orm.rs`, `src/facade.rs`, `src/cond.rs`, `src/native.rs`)**:
  - `QueryBuilder` (`get`, `first`, `paginate`, `count`, `count_distinct`, `sum`, `avg`, `min`, `max`, `sum_i64`, `sum_decimal`, `value_string`, `value_int`, `value_float`, `pluck_strings`, `pluck_int`, `update`, `increment`, `decrement`, `delete`, `force_delete`, `restore`) dan `DB::raw`/`DB::exec`/`DB::proc` kini mengeksekusi langsung melalui native pool (`mysql_pool`, `pg_pool`, `sqlite_pool`) menggunakan `values_to_native_args` & `bind_mysql`/`bind_pg`/`bind_sqlite` tanpa melewati `sqlx::Any` (fallback `sqlx::Any` hanya bila native pool tidak tersedia).
  - Memperbaiki `pluck_strings` & `sum_decimal` pada MySQL agar memakai `CAST(... AS CHAR)` alih-alih `CAST(... AS TEXT)`.
- **Decoder Lenient Native (`src/row_decoder.rs`)**:
  - Menambahkan decoder lenient untuk `MySqlRow`, `PgRow`, dan `SqliteRow` serta `try_mysql_row_to_json`, `try_pg_row_to_json`, dan `try_sqlite_row_to_json` agar `DATE`, `TIME`, `DATETIME`, `TIMESTAMP`, `BIGINT UNSIGNED`, `DECIMAL`, `BLOB`, dan `NULL` langsung ter-decode tanpa error `Any driver does not support MySql type ...`.

---

## [0.4.0] - 2026-12-11

### 🚀 Phase 7: Native MSSQL Parity, BLOB/Lazy, `Column::cast`, `DB::raw`, & Fitur T-SQL
- **WP1 — Dekode `ColumnData` MSSQL Lengkap (`src/mssql_adapter.rs`)**:
  - Menghapus cabang `_ => Null` pada `decode_column`; seluruh varian `tiberius::ColumnData` (`Binary`/`Image` -> `MssqlValue::Bytes`, `Date`/`Time`/`DateTime`/`DateTime2`/`DateTimeOffset` -> ISO-8601 via `chrono`, `Numeric` -> `Decimal`, `Xml` -> `String`, dsb.) didekode secara eksplisit dan mengembalikan error bernama bila tidak didukung.
  - `try_row_to_json` / `row_to_json` menyandikan `Bytes` sebagai Base64 dan `row_to_model` memakai `to_model_json`.
- **WP2 & WP3 — Eksekusi MSSQL Native, BLOB (`Option<Vec<u8>>`), & `#[pakem(lazy)]` (`src/native.rs`, `src/model.rs`, `src/row.rs`, `src/row_decoder.rs`)**:
  - `Model::native(&pool)` dan `NativeQueryBuilder` mendukung penuh MSSQL (`@P1..`, `OFFSET ... FETCH`, `OUTPUT INSERTED.pk`, quoting `[...]`, serta `Model::from_mssql_row`).
  - Menambahkan `Model::LAZY_COLUMNS`, `NativeQueryBuilder::value(Column)`, `NativeQueryBuilder::blob_len(Column)` (`DATALENGTH`/`OCTET_LENGTH`/`LENGTH`), `try_get_bytes_lenient` / `try_get_opt_bytes_lenient`, serta `Row::bytes`, `Row::opt_bytes`, dan `Row::base64`.
- **WP4 — `Column::cast` & Konversi `Expr` (`src/typed.rs`, `src/orm.rs`, `src/native.rs`)**:
  - Menambahkan `Column::cast("VARCHAR(50)")` (`CastColumn<M>` dengan `.eq`, `.ne`, `.like`) serta `From<Column>` / `From<CastColumn>` untuk `Expr`, divalidasi lewat whitelist `SqlType::parse`.
- **WP5 — Query Mentah Berparameter (`src/facade.rs`, `src/lib.rs`, `src/mssql_adapter.rs`)**:
  - Menambahkan `DB::raw(pool, sql: &'static str, binds)` (`RawQueryBuilder`: `get`, `first`, `first_as`, `value_string`, `value_int`, `value_bytes`), `DB::exec`, `DB::proc`, dan `compile_raw_placeholders` yang menulis ulang `?` menjadi `@P1..` / `$1..` hanya di luar literal string `'...'`, identifier kutip, dan komentar `--` / `/* ... */`.
  - Menandai `mssql_adapter::query_first` dan `query_first_params` sebagai `#[deprecated(note = "gunakan DB::raw")]`.
- **WP6 — Fitur T-SQL (`src/orm.rs`, `src/expr.rs`, `src/lib.rs`)**:
  - Menambahkan `QueryBuilder::top(n)`, `table_hint("NOLOCK" | "READPAST" | "UPDLOCK" | ...)`, `with_cte`, `outer_apply_sub`, `cross_apply_sub`, `select_expr`, serta `Func::StringAgg` / `string_agg(col, sep)`.

### 📝 Catatan Migrasi (`0.3.1` -> `0.4.0`)
1. Ganti pemanggilan `mssql_adapter::query_first` / `query_first_params` (kini `#[deprecated]`) dengan `Model::native(&pool)` atau `DB::raw(&pool, "...", [...])`.
2. Pastikan model tidak lagi menyertakan `#[derive(FromRow)]` secara manual bila ingin memakai dekoder lenient `Vec<u8>` / nullable yang dibangkitkan `#[derive(PakemModel)]` (`pakem-derive 1.3.0`).
3. Untuk kolom BLOB besar (`Option<Vec<u8>>`), tambahkan `#[pakem(lazy)]` dan ambil secara spesifik lewat `.value(Model::COL)` atau `DB::raw(...).value_bytes()`.

---

## [0.3.1] - 2026-12-09

### 🛡️ Keamanan 3 Lapis: Identifier 1–4 Bagian, Ekspresi SQL Bertipe & `on_raw`
- **Lapis 1 — Tokenizer Identifier (`src/ident.rs`)**:
  - Menambahkan `Ident` & `IdentPart` (`Bare`, `BracketQuoted` `[dbo]` dengan unescape `]]`, `DoubleQuoted` `"Skema"` dengan `""`, `BacktickQuoted` `` `db` `` dengan `` `` ``, dan `Wildcard` `*` khusus bagian akhir `SELECT`).
  - Validasi batas bagian per dialek (3 bagian valid di MSSQL/PostgreSQL/MySQL; 4 bagian eksklusif MSSQL) serta `TableRef` (mendukung `dbo.pegawai AS p`, `dbo.pegawai p`, `[dbo].[pegawai] p`) dan pengecekan konsistensi alias.
- **Lapis 2 — Ekspresi SQL Whitelist (`src/expr.rs`)**:
  - Menambahkan `SqlType` (`Varchar`, `Nvarchar`, `Char`, `Int`, `BigInt`, `Decimal`, `Date`, `Bit`), `Func` (`Rtrim`, `Ltrim`, `Trim`, `Upper`, `Lower`, `Coalesce`, `Len`, `Substring`, `Concat`), `Expr`, serta helper ergonomis (`col`, `val`, `cast`, `rtrim`, `ltrim`, `trim`, `upper`, `lower`, `coalesce`, `len`, `substr`, `concat`).
- **Lapis 3 & Integrasi Builder (`src/cond.rs`, `src/transaction.rs`, `src/orm.rs`, `src/model.rs`)**:
  - `join`, `inner_join`, `left_join`, `right_join`, `join_op`, `on`, dan `or_on` kini menerima `impl Into<Expr>` (100% kompatibel mundur dengan `&str`).
  - Menambahkan `on_raw(&'static str, binds)`, `where_expr`, `or_where_expr`, `select_expr`, `order_by_expr`, `to_sql()`, dan `to_sql_with_bindings()` dengan urutan bind `SELECT` -> `JOIN` -> `WHERE` -> `ORDER BY`.
- **Pengujian**: Menambahkan [tests/expr_ident_matrix_test.rs](tests/expr_ident_matrix_test.rs) (40/40 test `pakem-orm` lolos).

---

## [0.3.0] - 2026-12-09

### ✨ Phase 6: Condition Tree, Fluent JOIN, `Row`, & Kondisi Tambahan
- **Pohon Kondisi Terstruktur (`src/cond.rs`, WP3)**:
  - Mengganti kondisi string (`wheres`/`args`) dengan AST `Cond`, `Value` (`Null`, `Bool`, `Int`, `Float`, `Text`, `Date`, `DateTime`, `Decimal`, `Uuid`), `Ident`, `Op`, `Joiner`, dan satu fungsi kompilasi `compile_conditions_with_base` dengan urutan placeholder & bind 100% sinkron.
  - Menambahkan `to_sql_with_bindings()` serta placeholder `CAST` per dialek (SQLite, PostgreSQL, MySQL, MSSQL).
- **Fluent JOIN & Multi-Table (`src/cond.rs`, `src/orm.rs`, `src/transaction.rs`, WP4)**:
  - Menambahkan `JoinSpec` bersama pada `QueryBuilder` dan `TableQueryBuilder`: `from_as`, `join`, `left_join`, `right_join`, `cross_join`, `join_op`, `on`, `or_on`, `on_value`, `join_not_deleted`, dan `count_distinct`.
  - Auto-qualify kolom tak berawalan, `deleted_at`, `order_by`, `group_by`, dan daftar kolom model saat ada `JOIN`; `paginate()` otomatis memakai `COUNT(DISTINCT <base>.id)`.
  - Menolak `update`/`delete`/`force_delete`/`increment`/`decrement`/`restore` dengan `JOIN` serta mendeteksi kolom ganda di `TableQueryBuilder` dengan saran alias `AS`.
- **`Row`, Pengambilan Data Ringkas & Helper `serde` (`src/row.rs`, `src/transaction.rs`, WP5)**:
  - `TableQueryBuilder::get()`, `first()`, `Transaction::find()`, dan `Transaction::find_or_fail()` kini mengembalikan `Row` (`Deref<Target = serde_json::Value>` & `#[serde(transparent)]`).
  - Menambahkan getter ketat (`str`, `string`, `text` auto-trim, `int`, `float`, `boolean`, `decimal`, `cast`) dan longgar (`opt_str`, `opt_int`, `str_or`, `int_or`), serta `first_or_fail`, `first_as`, `get_as`, `value_string`, `value_int`, `value_float`, `pluck_string`, `pluck_int`, dan `exists`.
  - Menambahkan modul `pakem_orm::serde`: `trim`, `trim_opt`, `empty_as_none`, `bool_from_any`, `string_from_number`, `decimal_from_any`.
  - **Breaking note**: Kode yang menulis anotasi tipe eksplisit `Vec<serde_json::Value>` untuk hasil `TableQueryBuilder::get()` perlu memakai `Vec<Row>` atau `.into_iter().map(Into::into)`.
- **Kondisi Tambahan, Subquery, Relasi, Scope & Hasil (`src/orm.rs`, `src/transaction.rs`, WP6)**:
  - Perbandingan & teks: `where_gt`/`gte`/`lt`/`lte`/`not`/`column` (+ `or_*`), `contains`/`starts_with`/`ends_with`/`search` dengan `escape_like` (`ESCAPE '\'`).
  - Tanggal & subquery: `where_date` (mendukung `NaiveDate`), `where_year`, `where_month`, `where_exists`, `where_not_exists`, `where_in_query`, `where_not_in_query`.
  - Relasi, scope, & hasil: `where_has_where` (`RelationFilter`), `has_count`, `when_some`, `scope`, `order_by_desc`, `latest_by`, `oldest_by`, `in_random_order`, `sort_by` (whitelist), `sole`, `sum_i64`, `sum_decimal`, `cursor_paginate` (`CursorPaginator`), `chunk_by_id`, dan `lock_for_update`.

---

## [0.2.3] - 2026-12-07

### 🛡️ Audit & Hardening `QueryBuilder` (`src/orm.rs`)
- **`where_in` Kosong (`1 = 0`)**: Daftar kosong pada `where_in(kolom, [])` kini menghasilkan `1 = 0` agar `.delete()` / `.get()` tidak mengenai seluruh tabel.
- **Precedence `OR` + Soft Deletes**: Membungkus `self.wheres` dalam `(...)` sebelum `AND deleted_at IS NULL` / `IS NOT NULL` di `build_sql`, `paginate`, `update`, `delete`, `increment`, `decrement`, dan `restore`.
- **`paginate()`**: Mengikat parameter filter via `query_scalar_with` dan menghormati `has_soft_deletes` / `with_trashed` / `only_trashed`.
- **Unified Typed Binds (`self.args`)**: `update`, `increment`, `decrement`, `restore`, dan `chunk` kini memakai `self.args` dengan tipe asli (`i64`, `bool`, `f64`, `String`) menggantikan `where_bind_values: Vec<String>`.
- **`where_group` & `or_where_group`**: Menambahkan pengelompokan kondisi `AND (...)` dan `OR (...)` di `QueryBuilder`.
- **Multi-Kolom `order_by` & `group_by`**: Pemanggilan berantai kini mengakumulasi kolom (`Vec<String>`) alih-alih saling menimpa.
- **Presisi 64-bit Agregat (`sum`/`avg`/`min`/`max`)**: Memakai `DOUBLE PRECISION` (Postgres/MSSQL), `DOUBLE` (MySQL), dan `REAL` (64-bit SQLite).
- **`where_has` / `where_doesnt_have`**: Tidak lagi memaksa `deleted_at IS NULL` pada tabel relasi (menambahkan varian `where_has_active` / `where_doesnt_have_active`).
- **Pengujian**: Menambahkan [tests/query_builder_audit_test.rs](tests/query_builder_audit_test.rs) (9/9 test `pakem-orm` lulus).

---

## [0.2.2] - 2026-12-07

### 🛡️ Nilai `NULL` Non-`Option` & Decoding Numerik → `String` (`row_decoder`)
- **`NULL` Fallback pada Field Non-`Option` (`src/row_decoder.rs`)**: `try_get_string_lenient`, `try_get_i64_lenient`, `try_get_i32_lenient`, `try_get_f64_lenient`, dan `try_get_bool_lenient` kini mendelegasikan ke versi `opt_*` dengan `.unwrap_or_default()` (`""`, `0`, `0.0`, `false`) sehingga kolom bernilai `NULL` pada tabel legacy tidak lagi menyebabkan error decoding.
- **Konversi Numerik → `String`**: `try_get_opt_string_lenient` menambahkan fallback `Option<i32>` dan `Option<f32>` (melengkapi `Option<i64>` & `Option<f64>`) untuk membaca kolom `INT`/`BIGINT`/`FLOAT`/`DOUBLE`/`DECIMAL` ke field `String` / `Option<String>`.
- **Fallback Lintas Tipe Numerik**: `try_get_opt_i64_lenient` & `try_get_opt_i32_lenient` menambahkan fallback `Option<f64>`, serta `try_get_opt_f64_lenient` menambahkan fallback `Option<f32>` & `Option<i32>`.
- **Pengujian (`tests/lenient_decoder_test.rs`)**: Menambahkan `lenient_any_row_handles_null_non_option_and_numeric_to_string` (8/8 test `pakem-orm` lulus).

---

## [0.2.1] - 2026-12-07

### ✨ Lenient `AnyRow` Decoder (`row_decoder` + `Model::from_any_row`)
- **Modul Baru `row_decoder` (`src/row_decoder.rs`)**: Menambahkan fungsi decoding toleran untuk `sqlx::any::AnyRow` (`try_get_string_lenient`, `try_get_opt_string_lenient`, `try_get_i64_lenient`, `try_get_opt_i64_lenient`, `try_get_i32_lenient`, `try_get_opt_i32_lenient`, `try_get_bool_lenient`, `try_get_opt_bool_lenient`, `try_get_f64_lenient`, `try_get_opt_f64_lenient`) untuk menangani kolom MySQL `TEXT`/`MEDIUMTEXT`/`LONGTEXT` (`BLOB`), `BIGINT UNSIGNED`, `TIMESTAMP`/`DATETIME`, dan `TINYINT(1)`.
- **`Model::from_any_row()` & `QueryBuilder` (`src/model.rs`, `src/orm.rs`)**: Menambahkan `Model::from_any_row` dan mengarahkan `QueryBuilder::get()` serta `QueryBuilder::first()` (dengan trait bound `T: Model` pada `first` & `first_or_fail`) melalui `T::from_any_row`.
- **Pengujian (`tests/lenient_decoder_test.rs`)**: Menambahkan uji integrasi untuk `BLOB` >70 KB, `NULL`, numeric string, `bool`, dan raw identifier `r#type` (7/7 test `pakem-orm` lulus).
- **Dependensi**: Memperbarui `pakem-derive` ke `1.1.2`.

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
