# 📊 Benchmark Jujur: `pakem-orm` vs `sqlx` vs `sea-orm` vs `diesel-async`

Benchmark ini dijalankan menggunakan **Criterion (`0.5`)** pada skenario *apples-to-apples* dengan skema tabel dan data identik (`1.000` baris awal pada SQLite in-memory), setelah penerapan **3 tuning production** (`try_map` + `fetch_all` / `fetch_optional`, native parameterized MSSQL pada `NativeQueryBuilder`, dan pool koneksi production).

> **Catatan Metodologi & Kejujuran:**
> - Semua benchmark dijalankan pada mesin yang sama (`Windows`, Rust release/bench profile dengan optimasi penuh).
> - `sqlx_raw` menggunakan `sqlx::query_as::<_, BenchUser>` langsung sebagai baseline tanpa lapisan ORM.
> - `pakem_orm_native` menggunakan `BenchUser::native(&pool)` (typed columns + `SqlitePool`/`PgPool`/`MySqlPool`/`Tiberius` langsung).
> - `pakem_orm_query_builder` menggunakan `BenchUser::query(&pool)` (`QueryBuilder` klasik berbasis `sqlx::Any`).
> - `diesel_async` pada SQLite menggunakan `SyncConnectionWrapper<SqliteConnection>` (karena `diesel-async` tidak memiliki driver SQLite async murni dan membungkus `diesel` sinkron berbasis FFI C langsung), dibungkus `tokio::sync::Mutex` untuk akses async tunggal.
> - `sea_orm` menggunakan `SqlxSqliteConnector` (`sea-orm 1.1` di atas `sqlx 0.8`).

---

## Hasil Benchmark Pasca-Tuning (Median Criterion)

| Skenario | `sqlx_raw` (Baseline) | `pakem_orm_native` | `pakem_orm_query_builder` | `sea_orm` | `diesel_async` |
| --- | ---: | ---: | ---: | ---: | ---: |
| **1. `SELECT` 1 baris by PK (`id = 42`)** | 20.34 µs | 21.50 µs | 20.42 µs | 37.93 µs | **19.98 µs** |
| **2. `SELECT` filter + order + `LIMIT 50`** | 199.29 µs | 200.71 µs | 199.15 µs | 175.93 µs | **135.67 µs** |
| **3. `SELECT` semua `1.000` baris** | 2.33 ms | 2.34 ms | 2.58 ms | 1.46 ms | **0.86 ms** |
| **4. `INSERT` 1 baris (`save` / `insert`)** | 23.75 µs | **27.88 µs** (`save`) | — | 86.26 µs | **18.12 µs** |

---

## Analisis Jujur & Fokus Production (MSSQL, MySQL, PostgreSQL)

1. **Hampir Zero-Overhead di atas `sqlx`:** `pakem_orm_native` konsisten menempel ketat `sqlx_raw` (`21.50 µs` vs `20.34 µs` pada lookup PK, `200.71 µs` vs `199.29 µs` pada filter 50 baris, `2.34 ms` vs `2.33 ms` pada 1.000 baris — selisih < 1–6%).
2. **Keunggulan vs `sea_orm` pada Point Lookup & Single Insert:** `pakem_orm_native` dan `pakem_orm_query_builder` **~1.8× lebih cepat** daripada `sea_orm` pada `SELECT` by PK (`20.4–21.5 µs` vs `37.93 µs`), dan `save()` **~3.1× lebih cepat** daripada `sea_orm` pada single `INSERT` (`27.88 µs` vs `86.26 µs`).
3. **Kenapa `diesel_async` lebih cepat pada SQLite 50–1.000 baris?** `sqlx-sqlite` mengirim setiap baris melalui *worker-thread channel* antar-thread, sedangkan `diesel_async` membungkus C FFI sinkron `diesel`. Penalti channel ini **hanya terjadi di SQLite** — pada **PostgreSQL, MySQL, dan MSSQL** di production (yang memakai TCP async socket murni), overhead channel SQLite tersebut tidak ada.
4. **3 Tuning Production yang Sudah Diterapkan:**
   - Menghilangkan polling `stream.try_next().await` per-row di `NativeQueryBuilder::get()` (diganti `try_map(...).fetch_all(...)`) dan `Vec` allocation di `first()` (`fetch_optional(...)`).
   - Menambahkan dukungan native **MSSQL** berparameter (`@p1, @p2, ...`, `TOP (N)` / `OFFSET FETCH`) langsung ke `NativeQueryBuilder` (`get`, `first`, `count`).
   - Konfigurasi pool production (`DB_MAX_CONNECTIONS=20`, `DB_MIN_CONNECTIONS=2`, `acquire_timeout=5s`, `idle_timeout=300s`).

---

## Cara Menjalankan Ulang

```bash
cargo bench --bench orm_comparison
```

Kode benchmark lengkap tersedia di [`benches/orm_comparison.rs`](../benches/orm_comparison.rs).
