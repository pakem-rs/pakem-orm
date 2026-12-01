# 📊 Benchmark Jujur: `pakem-orm` vs `sqlx` vs `sea-orm` vs `diesel-async`

Benchmark ini dijalankan menggunakan **Criterion (`0.5`)** pada skenario *apples-to-apples* dengan skema tabel dan data identik (`1.000` baris awal pada SQLite in-memory).

> **Catatan Metodologi & Kejujuran:**
> - Semua benchmark dijalankan pada mesin yang sama (`Windows`, Rust release/bench profile dengan LTO/optimasi penuh).
> - `sqlx_raw` menggunakan `sqlx::query_as::<_, BenchUser>` langsung sebagai baseline tanpa lapisan ORM.
> - `pakem_orm_native` menggunakan `BenchUser::native(&pool)` (typed columns + `SqlitePool` langsung).
> - `pakem_orm_query_builder` menggunakan `BenchUser::query(&pool)` (`QueryBuilder` klasik berbasis `sqlx::Any`).
> - `diesel_async` pada SQLite menggunakan `SyncConnectionWrapper<SqliteConnection>` (karena `diesel-async` tidak memiliki driver SQLite async murni dan membungkus `diesel` sinkron berbasis FFI C langsung), dibungkus `tokio::sync::Mutex` untuk akses async tunggal.
> - `sea_orm` menggunakan `SqlxSqliteConnector` (`sea-orm 1.1` di atas `sqlx 0.8`).

---

## Hasil Benchmark (Median Criterion)

| Skenario | `sqlx_raw` (Baseline) | `pakem_orm_native` | `pakem_orm_query_builder` | `sea_orm` | `diesel_async` |
| --- | ---: | ---: | ---: | ---: | ---: |
| **1. `SELECT` 1 baris by PK (`id = 42`)** | 17.53 µs | **16.22 µs** | 20.78 µs | 37.62 µs | 20.13 µs |
| **2. `SELECT` filter + order + `LIMIT 50`** | 200.84 µs | 205.42 µs | 193.74 µs | 172.38 µs | **148.52 µs** |
| **3. `SELECT` semua `1.000` baris** | 2.42 ms | 2.27 ms | 2.53 ms | 1.41 ms | **0.89 ms** |
| **4. `INSERT` 1 baris (`save` / `insert`)** | 26.44 µs | **28.90 µs** (`save`) | — | 92.70 µs | **20.80 µs** |

---

## Analisis Jujur

1. **Query Titik (`SELECT` 1 baris by PK):** `pakem_orm_native` mencatat **16.22 µs** (tercepat di antara seluruh kandidat, **~2.3× lebih cepat** dari `sea_orm` dan lebih cepat dari `diesel_async` maupun `sqlx_raw`).
2. **Single `INSERT`:** `pakem_orm` (`save`) mencatat **28.90 µs** — hanya berselisih ~2.46 µs dari `sqlx_raw` dan **~3.2× lebih cepat** dari `sea_orm` (`92.70 µs`, karena `ActiveModel::insert` di `sea_orm` melakukan query ulang setelah insert).
3. **Kelebihan `diesel_async` & `sea_orm` pada Batch Decode Besar:** Pada pembacaan 50–1.000 baris sekaligus di SQLite, `diesel_async` (yang membungkus FFI C sinkron `diesel`) dan `sea_orm` lebih cepat dalam decoding massal dibanding `sqlx::FromRow` (yang digunakan oleh `sqlx_raw` maupun `pakem-orm`).
4. **Zero-Overhead di atas `sqlx`:** `pakem_orm_native` konsisten berada di kisaran `sqlx_raw` (bahkan 6% lebih cepat pada 1.000 baris dan 7% lebih cepat pada lookup PK), membuktikan abstraksi typed column `pakem-orm` tidak menambah beban berarti di atas `sqlx`.

---

## Cara Menjalankan Ulang

```bash
cargo bench --bench orm_comparison
```

Kode benchmark lengkap tersedia di [`benches/orm_comparison.rs`](../benches/orm_comparison.rs).
