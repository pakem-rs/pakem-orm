#[cfg(feature = "any-fallback")]
use sqlx::{Any, Pool, any::AnyPoolOptions};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DatabaseKind {
    Sqlite,
    Postgres,
    MySql,
    Mssql,
}

/// Pakem DatabasePool — wrapper di atas pool native per backend (`SqlitePool`, `PgPool`, `MySqlPool`, `Mssql`).
#[derive(Clone)]
pub struct DatabasePool {
    #[cfg(feature = "any-fallback")]
    pub pool: Pool<Any>,
    pub kind: DatabaseKind,
    #[cfg(feature = "postgres")]
    pub pg_pool: Option<sqlx::PgPool>,
    #[cfg(feature = "pg-fast")]
    pub tokio_pg: Option<std::sync::Arc<tokio_postgres::Client>>,
    #[cfg(feature = "pg-fast")]
    pub tokio_pg_stmts: std::sync::Arc<
        std::sync::Mutex<std::collections::HashMap<String, tokio_postgres::Statement>>,
    >,
    #[cfg(feature = "sqlite")]
    pub sqlite_pool: Option<sqlx::SqlitePool>,
    #[cfg(feature = "mysql")]
    pub mysql_pool: Option<sqlx::MySqlPool>,
    #[cfg(feature = "mssql")]
    pub mssql_pool: Option<bb8::Pool<bb8_tiberius::ConnectionManager>>,
}

/// Konfigurasi pool & statement cache untuk `DatabasePool`.
#[derive(Debug, Clone)]
pub struct PoolConfig {
    pub max_connections: u32,
    pub min_connections: u32,
    pub acquire_timeout: std::time::Duration,
    pub max_lifetime: std::time::Duration,
    pub idle_timeout: std::time::Duration,
    pub test_before_acquire: bool,
    /// Kapasitas cache prepared statement per koneksi (`0` untuk mode transaksi PgBouncer).
    pub statement_cache_capacity: usize,
}

impl Default for PoolConfig {
    fn default() -> Self {
        Self {
            max_connections: 20,
            min_connections: 2,
            acquire_timeout: std::time::Duration::from_secs(5),
            max_lifetime: std::time::Duration::from_secs(1800),
            idle_timeout: std::time::Duration::from_secs(300),
            test_before_acquire: true,
            statement_cache_capacity: 100,
        }
    }
}

impl PoolConfig {
    pub fn from_env() -> Self {
        let mut cfg = Self::default();
        if let Some(v) = std::env::var("DB_MAX_CONNECTIONS")
            .ok()
            .and_then(|s| s.parse::<u32>().ok())
            .filter(|&v| v > 0)
        {
            cfg.max_connections = v;
        }
        if let Some(v) = std::env::var("DB_MIN_CONNECTIONS")
            .ok()
            .and_then(|s| s.parse::<u32>().ok())
        {
            cfg.min_connections = v.min(cfg.max_connections);
        } else {
            cfg.min_connections = cfg.min_connections.min(cfg.max_connections);
        }
        if let Some(v) = std::env::var("DB_ACQUIRE_TIMEOUT_SECS")
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
            .filter(|&v| v > 0)
        {
            cfg.acquire_timeout = std::time::Duration::from_secs(v);
        }
        if let Some(v) = std::env::var("DB_MAX_LIFETIME_SECS")
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
            .filter(|&v| v > 0)
        {
            cfg.max_lifetime = std::time::Duration::from_secs(v);
        }
        if let Some(v) = std::env::var("DB_IDLE_TIMEOUT_SECS")
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
            .filter(|&v| v > 0)
        {
            cfg.idle_timeout = std::time::Duration::from_secs(v);
        }
        if let Ok(v) = std::env::var("DB_TEST_BEFORE_ACQUIRE") {
            let lower = v.trim().to_ascii_lowercase();
            cfg.test_before_acquire = !matches!(lower.as_str(), "0" | "false" | "no");
        }
        if let Some(v) = std::env::var("DB_STATEMENT_CACHE_CAPACITY")
            .ok()
            .and_then(|s| s.parse::<usize>().ok())
        {
            cfg.statement_cache_capacity = v;
        }
        cfg
    }
}

/// Alias ringkas & manusiawi untuk DatabasePool
pub type Db = DatabasePool;

impl DatabasePool {
    /// Error standar ketika pool native untuk `DatabaseKind` tidak tersedia dan `any-fallback` nonaktif.
    pub fn no_native_pool_err(kind: DatabaseKind) -> sqlx::Error {
        sqlx::Error::Configuration(
            format!(
                "pool ini tidak memiliki pool native ({kind:?}); aktifkan feature any-fallback atau bangun pool dengan DatabasePool::connect"
            )
            .into(),
        )
    }

    /// Petakan `sqlx::Error` ke kode status HTTP yang sesuai (`503` untuk `PoolTimedOut`, `404` untuk `RowNotFound`, selainnya `500`).
    pub fn http_status_for_error(err: &sqlx::Error) -> u16 {
        match err {
            sqlx::Error::PoolTimedOut => 503,
            sqlx::Error::RowNotFound => 404,
            _ => 500,
        }
    }

    /// Escape hatch ke `sqlx::Pool<Any>` mentah untuk query kustom yang membutuhkan kontrol penuh.
    #[cfg(feature = "any-fallback")]
    pub fn raw_pool(&self) -> &Pool<Any> {
        &self.pool
    }

    /// Siapkan atau ambil `tokio_postgres::Statement` dari statement cache (zero re-prepare).
    #[cfg(feature = "pg-fast")]
    pub async fn prepare_cached_pg(
        &self,
        client: &tokio_postgres::Client,
        sql: &str,
    ) -> Result<tokio_postgres::Statement, tokio_postgres::Error> {
        if let Ok(guard) = self.tokio_pg_stmts.lock() {
            if let Some(stmt) = guard.get(sql) {
                return Ok(stmt.clone());
            }
        }
        let stmt = client.prepare(sql).await?;
        if let Ok(mut guard) = self.tokio_pg_stmts.lock() {
            guard.insert(sql.to_string(), stmt.clone());
        }
        Ok(stmt)
    }

    /// Buat koneksi pool baru dari `database_url` dengan konfigurasi environment (`PoolConfig::from_env()`).
    pub async fn connect(database_url: &str) -> Result<Self, sqlx::Error> {
        Self::connect_with_config(database_url, &PoolConfig::from_env()).await
    }

    /// Buat koneksi pool baru dari `database_url` dengan `PoolConfig` eksplisit
    /// (`statement_cache_capacity`, `acquire_timeout`, `max_lifetime`, `idle_timeout`, `test_before_acquire`).
    pub async fn connect_with_config(
        database_url: &str,
        config: &PoolConfig,
    ) -> Result<Self, sqlx::Error> {
        #[cfg(feature = "any-fallback")]
        sqlx::any::install_default_drivers();

        // 1. Tentukan jenis database dari URL
        let kind = if database_url.starts_with("sqlite:") {
            DatabaseKind::Sqlite
        } else if database_url.starts_with("postgres:") || database_url.starts_with("postgresql:") {
            DatabaseKind::Postgres
        } else if database_url.starts_with("mysql:") {
            DatabaseKind::MySql
        } else if database_url.starts_with("mssql:")
            || database_url.starts_with("sqlserver:")
            || database_url.starts_with("jdbc:sqlserver:")
            || database_url.to_ascii_lowercase().starts_with("server=")
        {
            DatabaseKind::Mssql
        } else {
            // Default atau fallback (misal SQLite file tanpa prefix sqlite:)
            DatabaseKind::Sqlite
        };

        // 2. Normalisasi URL agar aman dari relative URL tanpa skema
        let normalized_url = if database_url.contains("://")
            || database_url.starts_with("sqlite:")
            || database_url.starts_with("jdbc:")
            || database_url.to_ascii_lowercase().starts_with("server=")
        {
            database_url.to_string()
        } else {
            let trimmed = database_url.trim();
            if trimmed.starts_with("./")
                || trimmed.starts_with('/')
                || trimmed.contains(":\\")
                || trimmed.contains(":/")
            {
                format!("sqlite:{}", trimmed)
            } else {
                format!("sqlite:./{}", trimmed)
            }
        };

        // 3. Khusus SQLite: pastikan mode=rwc dan direktori induk dibuat otomatis
        let effective_url = if kind == DatabaseKind::Sqlite {
            let mut u = normalized_url;
            if !u.contains(":memory:") && !u.contains("mode=") {
                if u.contains('?') {
                    u.push_str("&mode=rwc");
                } else {
                    u.push_str("?mode=rwc");
                }
            }
            if let Some(path_part) = u.strip_prefix("sqlite:") {
                let clean_path = path_part.split('?').next().unwrap_or(path_part);
                let p = std::path::Path::new(clean_path);
                if let Some(parent) = p.parent() {
                    if !parent.as_os_str().is_empty() && !parent.exists() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                }
            }
            u
        } else {
            normalized_url
        };

        let max_conns = config.max_connections;
        #[allow(unused_variables)]
        let min_conns = config.min_connections.min(max_conns);

        #[cfg(feature = "any-fallback")]
        let pool = {
            static ANY_WARNED: std::sync::Once = std::sync::Once::new();
            ANY_WARNED.call_once(|| {
                eprintln!("⚠️  [pakem-orm] Feature `any-fallback` aktif; jalur `sqlx::Any` hanya untuk kompatibilitas lama.");
            });
            if kind == DatabaseKind::Mssql {
                AnyPoolOptions::new()
                    .max_connections(1)
                    .connect("sqlite::memory:")
                    .await
                    .unwrap_or_else(|_| {
                        AnyPoolOptions::new()
                            .connect_lazy("sqlite::memory:")
                            .unwrap()
                    })
            } else {
                AnyPoolOptions::new()
                    .max_connections(max_conns)
                    .acquire_timeout(std::time::Duration::from_secs(5))
                    .idle_timeout(std::time::Duration::from_secs(300))
                    .connect(&effective_url)
                    .await?
            }
        };

        #[cfg(feature = "postgres")]
        let pg_pool = if kind == DatabaseKind::Postgres {
            let connect_opts: sqlx::postgres::PgConnectOptions = effective_url
                .parse::<sqlx::postgres::PgConnectOptions>()?
                .statement_cache_capacity(config.statement_cache_capacity);
            Some(
                sqlx::postgres::PgPoolOptions::new()
                    .max_connections(max_conns)
                    .min_connections(min_conns)
                    .acquire_timeout(config.acquire_timeout)
                    .max_lifetime(config.max_lifetime)
                    .idle_timeout(config.idle_timeout)
                    .test_before_acquire(config.test_before_acquire)
                    .after_connect(|conn, _| {
                        Box::pin(async move {
                            let _ = sqlx::Executor::execute(conn, "SET TIME ZONE 'UTC'").await;
                            Ok(())
                        })
                    })
                    .connect_with(connect_opts)
                    .await?,
            )
        } else {
            None
        };

        #[cfg(feature = "sqlite")]
        let sqlite_pool = if kind == DatabaseKind::Sqlite {
            let connect_opts: sqlx::sqlite::SqliteConnectOptions = effective_url
                .parse::<sqlx::sqlite::SqliteConnectOptions>()?
                .statement_cache_capacity(config.statement_cache_capacity);
            Some(
                sqlx::sqlite::SqlitePoolOptions::new()
                    .max_connections(if effective_url.contains(":memory:") {
                        1
                    } else {
                        max_conns
                    })
                    .acquire_timeout(config.acquire_timeout)
                    .max_lifetime(config.max_lifetime)
                    .idle_timeout(config.idle_timeout)
                    .test_before_acquire(config.test_before_acquire)
                    .connect_with(connect_opts)
                    .await?,
            )
        } else {
            None
        };

        #[cfg(feature = "mysql")]
        let mysql_pool = if kind == DatabaseKind::MySql {
            let connect_opts: sqlx::mysql::MySqlConnectOptions = effective_url
                .parse::<sqlx::mysql::MySqlConnectOptions>()?
                .statement_cache_capacity(config.statement_cache_capacity);
            Some(
                sqlx::mysql::MySqlPoolOptions::new()
                    .max_connections(max_conns)
                    .min_connections(min_conns)
                    .acquire_timeout(config.acquire_timeout)
                    .max_lifetime(config.max_lifetime)
                    .idle_timeout(config.idle_timeout)
                    .test_before_acquire(config.test_before_acquire)
                    .after_connect(|conn, _| {
                        Box::pin(async move {
                            let _ = sqlx::Executor::execute(conn, "SET time_zone = '+00:00'").await;
                            Ok(())
                        })
                    })
                    .connect_with(connect_opts)
                    .await?,
            )
        } else {
            None
        };

        #[cfg(feature = "mssql")]
        let mssql_pool = if kind == DatabaseKind::Mssql {
            match Self::connect_mssql(&effective_url).await {
                Ok(p) => {
                    println!("  🚀 MSSQL Connection Pool (Tiberius TDS) connected successfully!");
                    Some(p)
                }
                Err(e) => {
                    eprintln!("  ⚠️ Gagal menghubungkan MSSQL Pool: {}", e);
                    None
                }
            }
        } else {
            None
        };

        #[cfg(feature = "pg-fast")]
        let tokio_pg = if kind == DatabaseKind::Postgres {
            match tokio_postgres::connect(&effective_url, tokio_postgres::NoTls).await {
                Ok((client, connection)) => {
                    tokio::spawn(async move {
                        if let Err(e) = connection.await {
                            eprintln!("tokio-postgres connection error: {}", e);
                        }
                    });
                    Some(std::sync::Arc::new(client))
                }
                Err(_) => None,
            }
        } else {
            None
        };

        println!("📦 Database connected: {:?}", kind);
        Ok(Self {
            #[cfg(feature = "any-fallback")]
            pool,
            kind,
            #[cfg(feature = "postgres")]
            pg_pool,
            #[cfg(feature = "pg-fast")]
            tokio_pg,
            #[cfg(feature = "pg-fast")]
            tokio_pg_stmts: std::sync::Arc::new(std::sync::Mutex::new(
                std::collections::HashMap::new(),
            )),
            #[cfg(feature = "sqlite")]
            sqlite_pool,
            #[cfg(feature = "mysql")]
            mysql_pool,
            #[cfg(feature = "mssql")]
            mssql_pool,
        })
    }

    /// Mulai transaksi database baru (ACID Transaction) yang aman, otomatis rollback jika gagal.
    pub async fn begin(&self) -> Result<crate::transaction::Transaction, sqlx::Error> {
        self.begin_transaction().await
    }

    /// Mulai transaksi database baru (ACID Transaction) dengan gaya imperatif tanpa closure.
    pub async fn begin_transaction(&self) -> Result<crate::transaction::Transaction, sqlx::Error> {
        #[cfg(feature = "mssql")]
        if self.kind == DatabaseKind::Mssql {
            if let Some(pool) = &self.mssql_pool {
                let mut conn = pool.get_owned().await.map_err(|e| {
                    sqlx::Error::Configuration(
                        format!("Gagal mengambil koneksi MSSQL untuk transaksi: {}", e).into(),
                    )
                })?;
                conn.simple_query("BEGIN TRANSACTION").await.map_err(|e| {
                    sqlx::Error::Configuration(
                        format!("Gagal memulai transaksi MSSQL: {}", e).into(),
                    )
                })?;
                return Ok(crate::transaction::Transaction::from_mssql(conn));
            } else {
                return Err(sqlx::Error::Configuration("MSSQL pool belum siap".into()));
            }
        }

        #[cfg(feature = "sqlite")]
        if self.kind == DatabaseKind::Sqlite {
            if let Some(pool) = &self.sqlite_pool {
                let tx = pool.begin().await?;
                return Ok(crate::transaction::Transaction::from_sqlite(tx));
            }
        }
        #[cfg(feature = "postgres")]
        if self.kind == DatabaseKind::Postgres {
            if let Some(pool) = &self.pg_pool {
                let tx = pool.begin().await?;
                return Ok(crate::transaction::Transaction::from_pg(tx));
            }
        }
        #[cfg(feature = "mysql")]
        if self.kind == DatabaseKind::MySql {
            if let Some(pool) = &self.mysql_pool {
                let tx = pool.begin().await?;
                return Ok(crate::transaction::Transaction::from_mysql(tx));
            }
        }

        #[cfg(feature = "any-fallback")]
        {
            let tx = self.pool.begin().await?;
            Ok(crate::transaction::Transaction::from_sqlx(self.kind, tx))
        }
        #[cfg(not(feature = "any-fallback"))]
        Err(Self::no_native_pool_err(self.kind))
    }

    /// Eksekusi SQL raw langsung pada database pool
    pub async fn execute_raw(&self, sql: &str) -> Result<u64, sqlx::Error> {
        #[cfg(feature = "sqlite")]
        if self.kind == DatabaseKind::Sqlite {
            if let Some(pool) = &self.sqlite_pool {
                let res = sqlx::query(sql).execute(pool).await?;
                return Ok(res.rows_affected());
            }
        }
        #[cfg(feature = "postgres")]
        if self.kind == DatabaseKind::Postgres {
            if let Some(pool) = &self.pg_pool {
                let res = sqlx::query(sql).execute(pool).await?;
                return Ok(res.rows_affected());
            }
        }
        #[cfg(feature = "mysql")]
        if self.kind == DatabaseKind::MySql {
            if let Some(pool) = &self.mysql_pool {
                let res = sqlx::query(sql).execute(pool).await?;
                return Ok(res.rows_affected());
            }
        }
        #[cfg(feature = "mssql")]
        if self.kind == DatabaseKind::Mssql {
            if let Some(pool) = &self.mssql_pool {
                let mut conn = pool
                    .get()
                    .await
                    .map_err(|e| sqlx::Error::Protocol(format!("MSSQL pool error: {e}")))?;
                let res = tiberius::Query::new(sql)
                    .execute(&mut conn)
                    .await
                    .map_err(|e| sqlx::Error::Protocol(format!("MSSQL exec error: {e}")))?;
                return Ok(res.total());
            }
        }
        #[cfg(feature = "any-fallback")]
        {
            let res = sqlx::query(sql).execute(&self.pool).await?;
            Ok(res.rows_affected())
        }
        #[cfg(not(feature = "any-fallback"))]
        Err(Self::no_native_pool_err(self.kind))
    }

    /// Akses direct native PgPool (hanya tersedia jika fitur `postgres` aktif)
    #[cfg(feature = "postgres")]
    pub fn pg(&self) -> Option<&sqlx::PgPool> {
        self.pg_pool.as_ref()
    }

    /// Akses direct native SqlitePool (hanya tersedia jika fitur `sqlite` aktif)
    #[cfg(feature = "sqlite")]
    pub fn sqlite(&self) -> Option<&sqlx::SqlitePool> {
        self.sqlite_pool.as_ref()
    }

    /// Akses direct native MySqlPool (hanya tersedia jika fitur `mysql` aktif)
    #[cfg(feature = "mysql")]
    pub fn mysql(&self) -> Option<&sqlx::MySqlPool> {
        self.mysql_pool.as_ref()
    }

    /// Akses direct native MSSQL Pool (hanya tersedia jika fitur `mssql` aktif)
    #[cfg(feature = "mssql")]
    pub fn mssql(&self) -> Option<&bb8::Pool<bb8_tiberius::ConnectionManager>> {
        self.mssql_pool.as_ref()
    }

    /// Eksekusi raw query sederhana pada MSSQL
    #[cfg(feature = "mssql")]
    pub async fn query_mssql_simple(
        &self,
        sql: &str,
    ) -> Result<Vec<tiberius::Row>, Box<dyn std::error::Error + Send + Sync>> {
        if let Some(pool) = &self.mssql_pool {
            let mut conn = pool.get().await?;
            let stream = conn.simple_query(sql).await?;
            let rows = stream.into_first_result().await?;
            Ok(rows)
        } else {
            Err("MSSQL Pool belum diinisialisasi atau fitur mssql tidak aktif".into())
        }
    }

    /// Mengonversi format URL standard (sqlserver:// atau mssql://) menjadi JDBC connection string
    #[cfg(feature = "mssql")]
    pub fn url_to_jdbc(database_url: &str) -> Option<String> {
        let normalized = if let Some(stripped) = database_url.strip_prefix("mssql://") {
            format!("sqlserver://{}", stripped)
        } else {
            database_url.to_string()
        };

        if let Ok(url) = url::Url::parse(&normalized) {
            if url.scheme() == "sqlserver" {
                let host = url.host_str().unwrap_or("localhost");
                let path = url.path().trim_matches('/');
                let segments: Vec<&str> = if path.is_empty() {
                    Vec::new()
                } else {
                    path.split('/').collect()
                };

                let mut db_name = None;
                let mut other_params = Vec::new();

                for (k, v) in url.query_pairs() {
                    if k.eq_ignore_ascii_case("database") || k.eq_ignore_ascii_case("databaseName")
                    {
                        db_name = Some(v.to_string());
                    } else {
                        other_params.push(format!("{}={}", k, v));
                    }
                }

                // Format host dan target instance
                let (target_server, resolved_db) = if let Some(port) = url.port() {
                    let db = db_name.or_else(|| segments.first().map(|s| s.to_string()));
                    (format!("{}:{}", host, port), db)
                } else if segments.len() >= 2 {
                    let instance = segments[0];
                    let db = db_name.unwrap_or_else(|| segments[1].to_string());
                    (format!("{}\\{}", host, instance), Some(db))
                } else if segments.len() == 1 && db_name.is_some() {
                    let instance = segments[0];
                    (format!("{}\\{}", host, instance), db_name)
                } else if segments.len() == 1 {
                    let db = segments[0].to_string();
                    (host.to_string(), Some(db))
                } else {
                    (host.to_string(), db_name)
                };

                let mut jdbc = format!("jdbc:sqlserver://{}", target_server);

                if !url.username().is_empty() {
                    jdbc.push_str(&format!(";user={}", url.username()));
                }
                if let Some(pass) = url.password() {
                    jdbc.push_str(&format!(";password={}", pass));
                }
                if let Some(db) = resolved_db {
                    jdbc.push_str(&format!(";database={}", db));
                }

                for p in other_params {
                    jdbc.push_str(&format!(";{}", p));
                }

                return Some(jdbc);
            }
        }
        None
    }

    /// Smart parser untuk konfigurasi koneksi MSSQL Tiberius:
    /// Mendukung JDBC (`jdbc:sqlserver://`), ADO (`Server=...`), dan standard URL (`sqlserver://...`).
    #[cfg(feature = "mssql")]
    pub fn parse_mssql_config(
        database_url: &str,
    ) -> Result<tiberius::Config, Box<dyn std::error::Error + Send + Sync>> {
        // 1. Jika sudah dalam format JDBC langsung
        if database_url.starts_with("jdbc:") {
            if let Ok(cfg) = tiberius::Config::from_jdbc_string(database_url) {
                return Ok(cfg);
            }
        }

        // 2. Jika dalam format ADO connection string
        if database_url.to_ascii_lowercase().starts_with("server=") {
            if let Ok(cfg) = tiberius::Config::from_ado_string(database_url) {
                return Ok(cfg);
            }
        }

        // 3. Jika dalam format URL (sqlserver:// atau mssql://), konversi cerdas ke JDBC
        if database_url.starts_with("sqlserver://") || database_url.starts_with("mssql://") {
            if let Some(jdbc_str) = Self::url_to_jdbc(database_url) {
                if let Ok(cfg) = tiberius::Config::from_jdbc_string(&jdbc_str) {
                    return Ok(cfg);
                }
            }
        }

        // 4. Fallback: coba parsing JDBC, lalu ADO
        tiberius::Config::from_jdbc_string(database_url)
            .or_else(|_| tiberius::Config::from_ado_string(database_url))
            .map_err(|e| {
                format!(
                    "Gagal mem-parsing MSSQL connection string: {}. Pastikan format berupa JDBC ('jdbc:sqlserver://...'), ADO ('Server=...'), atau URL ('sqlserver://...')",
                    e
                ).into()
            })
    }

    /// Helper internal untuk inisialisasi koneksi MSSQL menggunakan Tiberius & bb8
    #[cfg(feature = "mssql")]
    pub async fn connect_mssql(
        database_url: &str,
    ) -> Result<bb8::Pool<bb8_tiberius::ConnectionManager>, Box<dyn std::error::Error + Send + Sync>>
    {
        let config = Self::parse_mssql_config(database_url)?;
        let mgr = bb8_tiberius::ConnectionManager::new(config);
        let pool = bb8::Pool::builder()
            .max_size(15)
            .min_idle(Some(2)) // Pre-warm 2 koneksi aktif di awal untuk menghilangkan cold-start latency
            .connection_timeout(std::time::Duration::from_secs(10))
            .build(mgr)
            .await?;
        Ok(pool)
    }

    /// Helper untuk mendapatkan referensi ke pool asli
    #[cfg(feature = "any-fallback")]
    pub fn get_pool(&self) -> &Pool<Any> {
        &self.pool
    }

    /// Menyesuaikan placeholder query secara otomatis berdasarkan driver database aktif.
    /// SQLite/MySQL: tetap menggunakan `?`.
    /// PostgreSQL: mentranslasikan `?` menjadi `$1, $2, $3, ...`.
    /// MSSQL: mentranslasikan `?` menjadi `@p1, @p2, @p3, ...`.
    pub fn prepare_sql(&self, sql: &str) -> String {
        match self.kind {
            DatabaseKind::Postgres => {
                let mut result = String::with_capacity(sql.len() + 16);
                let mut idx = 1;
                for ch in sql.chars() {
                    if ch == '?' {
                        result.push('$');
                        result.push_str(&idx.to_string());
                        idx += 1;
                    } else {
                        result.push(ch);
                    }
                }
                result
            }
            DatabaseKind::Mssql => {
                let mut result = String::with_capacity(sql.len() + 16);
                let mut idx = 1;
                for ch in sql.chars() {
                    if ch == '?' {
                        result.push_str("@p");
                        result.push_str(&idx.to_string());
                        idx += 1;
                    } else {
                        result.push(ch);
                    }
                }
                result
            }
            _ => sql.to_string(),
        }
    }
}
