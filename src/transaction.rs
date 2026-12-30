#[cfg(feature = "any-fallback")]
use crate::cond::values_to_any_args;
use crate::cond::{
    Compiled, Cond, Ident, JoinKind, JoinOn, JoinOnKind, JoinSpec, Joiner, NativeValueBind, OnRhs,
    Op, Value, build_joins_checked, compile_conditions_with_base, escape_like, parse_table_ref,
    try_values_to_native_args,
};
use crate::connection::{DatabaseKind, DatabasePool};
use crate::expr::Expr;
use crate::native::{NativeBackend, NativeQueryResultRows};
use crate::row::Row;
use sqlx::Transaction as SqlxTransaction;
#[cfg(feature = "any-fallback")]
use sqlx::{Any, Column, Row as _};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::Mutex;

/// Jenis koneksi aktif di dalam transaksi.
#[allow(clippy::large_enum_variant)]
pub enum TxInner {
    #[cfg(feature = "sqlite")]
    Sqlite(Option<SqlxTransaction<'static, sqlx::Sqlite>>),
    #[cfg(feature = "postgres")]
    Postgres(Option<SqlxTransaction<'static, sqlx::Postgres>>),
    #[cfg(feature = "mysql")]
    MySql(Option<SqlxTransaction<'static, sqlx::MySql>>),
    #[cfg(feature = "any-fallback")]
    Sqlx(Option<SqlxTransaction<'static, Any>>),
    #[cfg(feature = "mssql")]
    Mssql(Option<bb8::PooledConnection<'static, bb8_tiberius::ConnectionManager>>),
}

#[cfg(feature = "mssql")]
fn bind_mssql_value<'a>(query: &mut tiberius::Query<'a>, val: &'a Value) {
    match val {
        Value::Null => query.bind(Option::<i64>::None),
        Value::Bool(v) => query.bind(*v),
        Value::Int(v) => query.bind(*v),
        Value::UInt(v) => {
            if let Ok(i) = i64::try_from(*v) {
                query.bind(i);
            } else {
                query.bind(v.to_string());
            }
        }
        Value::Float(v) => query.bind(*v),
        Value::Text(s) => query.bind(s.as_str()),
        Value::Bytes(b) => query.bind(b.as_slice()),
        Value::Date(d) => query.bind(*d),
        Value::DateTime(dt) => query.bind(*dt),
        Value::Decimal(dec) => query.bind(dec.to_string()),
        Value::Uuid(u) => query.bind(*u),
    }
}

#[cfg(feature = "mssql")]
async fn tx_fetch_rows_mssql(
    conn: &mut bb8::PooledConnection<'static, bb8_tiberius::ConnectionManager>,
    sql: &str,
    binds: &[Value],
) -> Result<Vec<Row>, sqlx::Error> {
    let mut query = tiberius::Query::new(sql);
    for b in binds {
        bind_mssql_value(&mut query, b);
    }
    let stream = query
        .query(conn)
        .await
        .map_err(|e| sqlx::Error::Configuration(format!("Error query MSSQL: {}", e).into()))?;
    let rows = stream
        .into_first_result()
        .await
        .map_err(|e| sqlx::Error::Configuration(format!("Error row MSSQL: {}", e).into()))?;
    rows.iter()
        .map(|r| crate::mssql_adapter::try_row_to_json(r).map(Row))
        .collect()
}

#[cfg(feature = "mssql")]
async fn tx_execute_values_mssql(
    conn: &mut bb8::PooledConnection<'static, bb8_tiberius::ConnectionManager>,
    sql: &str,
    binds: &[Value],
) -> Result<u64, sqlx::Error> {
    let mut query = tiberius::Query::new(sql);
    for b in binds {
        bind_mssql_value(&mut query, b);
    }
    let res = query
        .execute(conn)
        .await
        .map_err(|e| sqlx::Error::Configuration(format!("Error execute MSSQL: {}", e).into()))?;
    Ok(res.total())
}

#[cfg(feature = "mssql")]
async fn tx_fetch_count_mssql(
    conn: &mut bb8::PooledConnection<'static, bb8_tiberius::ConnectionManager>,
    sql: &str,
    binds: &[Value],
) -> Result<i64, sqlx::Error> {
    let mut rows = tx_fetch_rows_mssql(conn, sql, binds).await?;
    let Some(first) = rows.drain(..).next() else {
        return Ok(0);
    };
    first.int("count")
}

async fn tx_fetch_rows_native<DB>(
    tx: &mut SqlxTransaction<'static, DB>,
    sql: &str,
    binds: &[Value],
) -> Result<Vec<Row>, sqlx::Error>
where
    DB: NativeBackend + NativeValueBind,
    for<'c> &'c mut <DB as sqlx::Database>::Connection: sqlx::Executor<'c, Database = DB>,
    for<'q> DB::Arguments<'q>: Default + sqlx::IntoArguments<'q, DB>,
{
    let args = try_values_to_native_args::<DB>(binds)?;
    let rows = sqlx::query_with(sql, args).fetch_all(&mut **tx).await?;
    rows.iter()
        .map(|r| DB::decode_row_json(r).map(Row))
        .collect()
}

async fn tx_execute_values_native<DB>(
    tx: &mut SqlxTransaction<'static, DB>,
    sql: &str,
    binds: &[Value],
) -> Result<u64, sqlx::Error>
where
    DB: NativeValueBind,
    for<'c> &'c mut <DB as sqlx::Database>::Connection: sqlx::Executor<'c, Database = DB>,
    for<'q> DB::Arguments<'q>: Default + sqlx::IntoArguments<'q, DB>,
    <DB as sqlx::Database>::QueryResult: NativeQueryResultRows,
{
    let args = try_values_to_native_args::<DB>(binds)?;
    let res = sqlx::query_with(sql, args).execute(&mut **tx).await?;
    Ok(res.rows_affected_u64())
}

async fn tx_fetch_count_native<DB>(
    tx: &mut SqlxTransaction<'static, DB>,
    sql: &str,
    binds: &[Value],
) -> Result<i64, sqlx::Error>
where
    DB: NativeValueBind,
    for<'c> &'c mut <DB as sqlx::Database>::Connection: sqlx::Executor<'c, Database = DB>,
    for<'q> DB::Arguments<'q>: Default + sqlx::IntoArguments<'q, DB>,
    for<'r> i64: sqlx::Decode<'r, DB> + sqlx::Type<DB>,
    usize: sqlx::ColumnIndex<DB::Row>,
{
    let args = try_values_to_native_args::<DB>(binds)?;
    sqlx::query_scalar_with(sql, args)
        .fetch_one(&mut **tx)
        .await
}

/// Helper untuk mengonversi AnyRow ke serde_json::Value secara transparan tanpa generic `<>`.
#[cfg(feature = "any-fallback")]
pub fn any_row_to_json(row: &sqlx::any::AnyRow) -> serde_json::Value {
    let mut map = serde_json::Map::new();
    for col in row.columns() {
        let name = col.name().to_string();
        let val = any_col_to_json(row, &name);
        map.insert(name, val);
    }
    serde_json::Value::Object(map)
}

#[cfg(feature = "any-fallback")]
fn any_col_to_json(row: &sqlx::any::AnyRow, name: &str) -> serde_json::Value {
    if let Ok(v) = row.try_get::<i64, _>(name) {
        serde_json::Value::Number(v.into())
    } else if let Ok(v) = row.try_get::<f64, _>(name) {
        serde_json::Number::from_f64(v)
            .map(serde_json::Value::Number)
            .unwrap_or(serde_json::Value::Null)
    } else if let Ok(v) = row.try_get::<bool, _>(name) {
        serde_json::Value::Bool(v)
    } else if let Ok(v) = row.try_get::<String, _>(name) {
        serde_json::Value::String(v)
    } else {
        serde_json::Value::Null
    }
}

/// Konversi `AnyRow` ke `serde_json::Value` dengan deteksi kolom ganda (error jika ada nama kolom duplikat).
#[cfg(feature = "any-fallback")]
pub fn try_any_row_to_json(row: &sqlx::any::AnyRow) -> Result<serde_json::Value, sqlx::Error> {
    let mut map = serde_json::Map::new();
    for col in row.columns() {
        let name = col.name().to_string();
        if map.contains_key(&name) {
            return Err(sqlx::Error::Protocol(format!(
                "Kolom ganda '{}' ditemukan pada hasil query; gunakan alias kolom dengan AS (mis. SELECT a.{} AS a_{}, b.{} AS b_{})",
                name, name, name, name, name
            )));
        }
        let val = any_col_to_json(row, &name);
        map.insert(name, val);
    }
    Ok(serde_json::Value::Object(map))
}

fn string_to_value(s: String) -> Value {
    if s.len() > 1 && s.starts_with('0') && !s.starts_with("0.") {
        return Value::Text(s);
    }
    if let Ok(n) = s.parse::<i64>() {
        Value::Int(n)
    } else if let Ok(f) = s.parse::<f64>() {
        Value::Float(f)
    } else if s == "true" {
        Value::Bool(true)
    } else if s == "false" {
        Value::Bool(false)
    } else {
        Value::Text(s)
    }
}

/// Pakem Transaction Handle — representasi transaksi database ACID yang ergonomis,
/// bebas anotasi seumur hidup (lifetimes), thread-safe, dan auto-rollback on drop.
#[derive(Clone)]
pub struct Transaction {
    pub(crate) kind: DatabaseKind,
    pub(crate) inner: Arc<Mutex<TxInner>>,
    pub(crate) committed: Arc<AtomicBool>,
}

impl Transaction {
    /// Membuat instance transaksi baru dari sqlx::Any transaction.
    #[cfg(feature = "any-fallback")]
    pub fn from_sqlx(kind: DatabaseKind, tx: SqlxTransaction<'static, Any>) -> Self {
        Self {
            kind,
            inner: Arc::new(Mutex::new(TxInner::Sqlx(Some(tx)))),
            committed: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Membuat instance transaksi baru dari `Sqlite` transaction native.
    #[cfg(feature = "sqlite")]
    pub fn from_sqlite(tx: SqlxTransaction<'static, sqlx::Sqlite>) -> Self {
        Self {
            kind: DatabaseKind::Sqlite,
            inner: Arc::new(Mutex::new(TxInner::Sqlite(Some(tx)))),
            committed: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Membuat instance transaksi baru dari `Postgres` transaction native.
    #[cfg(feature = "postgres")]
    pub fn from_pg(tx: SqlxTransaction<'static, sqlx::Postgres>) -> Self {
        Self {
            kind: DatabaseKind::Postgres,
            inner: Arc::new(Mutex::new(TxInner::Postgres(Some(tx)))),
            committed: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Membuat instance transaksi baru dari `MySql` transaction native.
    #[cfg(feature = "mysql")]
    pub fn from_mysql(tx: SqlxTransaction<'static, sqlx::MySql>) -> Self {
        Self {
            kind: DatabaseKind::MySql,
            inner: Arc::new(Mutex::new(TxInner::MySql(Some(tx)))),
            committed: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Membuat instance transaksi baru dari koneksi MSSQL Tiberius.
    #[cfg(feature = "mssql")]
    pub fn from_mssql(
        conn: bb8::PooledConnection<'static, bb8_tiberius::ConnectionManager>,
    ) -> Self {
        Self {
            kind: DatabaseKind::Mssql,
            inner: Arc::new(Mutex::new(TxInner::Mssql(Some(conn)))),
            committed: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Jenis driver database transaksi ini.
    pub fn kind(&self) -> DatabaseKind {
        self.kind
    }

    /// Menyesuaikan placeholder SQL query (?, $1, @p1) sesuai driver database.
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

    /// Commit seluruh perubahan data dalam transaksi ini ke database secara permanen.
    pub async fn commit(&self) -> Result<(), sqlx::Error> {
        if self.committed.swap(true, Ordering::SeqCst) {
            return Ok(()); // Sudah pernah di-commit
        }

        let mut lock = self.inner.lock().await;
        match &mut *lock {
            #[cfg(feature = "sqlite")]
            TxInner::Sqlite(opt) => {
                if let Some(tx) = opt.take() {
                    tx.commit().await?;
                }
                Ok(())
            }
            #[cfg(feature = "postgres")]
            TxInner::Postgres(opt) => {
                if let Some(tx) = opt.take() {
                    tx.commit().await?;
                }
                Ok(())
            }
            #[cfg(feature = "mysql")]
            TxInner::MySql(opt) => {
                if let Some(tx) = opt.take() {
                    tx.commit().await?;
                }
                Ok(())
            }
            #[cfg(feature = "any-fallback")]
            TxInner::Sqlx(opt) => {
                if let Some(tx) = opt.take() {
                    tx.commit().await?;
                }
                Ok(())
            }
            #[cfg(feature = "mssql")]
            TxInner::Mssql(opt) => {
                if let Some(conn) = opt.as_mut() {
                    conn.simple_query("COMMIT TRANSACTION").await.map_err(|e| {
                        sqlx::Error::Configuration(
                            format!("Gagal commit transaksi MSSQL: {}", e).into(),
                        )
                    })?;
                }
                Ok(())
            }
        }
    }

    /// Batalkan seluruh perubahan data dalam transaksi ini (Rollback manual).
    pub async fn rollback(&self) -> Result<(), sqlx::Error> {
        if self.committed.swap(true, Ordering::SeqCst) {
            return Ok(());
        }

        let mut lock = self.inner.lock().await;
        match &mut *lock {
            #[cfg(feature = "sqlite")]
            TxInner::Sqlite(opt) => {
                if let Some(tx) = opt.take() {
                    tx.rollback().await?;
                }
                Ok(())
            }
            #[cfg(feature = "postgres")]
            TxInner::Postgres(opt) => {
                if let Some(tx) = opt.take() {
                    tx.rollback().await?;
                }
                Ok(())
            }
            #[cfg(feature = "mysql")]
            TxInner::MySql(opt) => {
                if let Some(tx) = opt.take() {
                    tx.rollback().await?;
                }
                Ok(())
            }
            #[cfg(feature = "any-fallback")]
            TxInner::Sqlx(opt) => {
                if let Some(tx) = opt.take() {
                    tx.rollback().await?;
                }
                Ok(())
            }
            #[cfg(feature = "mssql")]
            TxInner::Mssql(opt) => {
                if let Some(conn) = opt.as_mut() {
                    let _ = conn.simple_query("ROLLBACK TRANSACTION").await;
                }
                Ok(())
            }
        }
    }

    /// Buat Savepoint bertingkat di dalam transaksi aktif.
    pub async fn savepoint(&self, name: &str) -> Result<(), sqlx::Error> {
        let clean_name = name.replace(|c: char| !c.is_alphanumeric() && c != '_', "");
        let sql = match self.kind {
            DatabaseKind::Mssql => format!("SAVE TRANSACTION {}", clean_name),
            _ => format!("SAVEPOINT {}", clean_name),
        };
        self.execute_raw(&sql).await?;
        Ok(())
    }

    /// Batalkan perubahan hanya sampai ke titik Savepoint tertentu.
    pub async fn rollback_to(&self, name: &str) -> Result<(), sqlx::Error> {
        let clean_name = name.replace(|c: char| !c.is_alphanumeric() && c != '_', "");
        let sql = match self.kind {
            DatabaseKind::Mssql => format!("ROLLBACK TRANSACTION {}", clean_name),
            _ => format!("ROLLBACK TO SAVEPOINT {}", clean_name),
        };
        self.execute_raw(&sql).await?;
        Ok(())
    }

    /// Eksekusi SQL raw sederhana di dalam transaksi.
    pub async fn execute_raw(&self, sql: &str) -> Result<u64, sqlx::Error> {
        let mut lock = self.inner.lock().await;
        match &mut *lock {
            #[cfg(feature = "sqlite")]
            TxInner::Sqlite(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                let res = sqlx::query(sql).execute(&mut **tx).await?;
                Ok(res.rows_affected())
            }
            #[cfg(feature = "postgres")]
            TxInner::Postgres(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                let res = sqlx::query(sql).execute(&mut **tx).await?;
                Ok(res.rows_affected())
            }
            #[cfg(feature = "mysql")]
            TxInner::MySql(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                let res = sqlx::query(sql).execute(&mut **tx).await?;
                Ok(res.rows_affected())
            }
            #[cfg(feature = "any-fallback")]
            TxInner::Sqlx(opt) => {
                if let Some(tx) = opt.as_mut() {
                    let res = sqlx::query(sql).execute(&mut **tx).await?;
                    Ok(res.rows_affected())
                } else {
                    Err(sqlx::Error::Configuration("Transaksi sudah ditutup".into()))
                }
            }
            #[cfg(feature = "mssql")]
            TxInner::Mssql(opt) => {
                if let Some(conn) = opt.as_mut() {
                    let stream = conn.simple_query(sql).await.map_err(|e| {
                        sqlx::Error::Configuration(format!("Error execute raw MSSQL: {}", e).into())
                    })?;
                    let results = stream.into_results().await.map_err(|e| {
                        sqlx::Error::Configuration(format!("Error stream raw MSSQL: {}", e).into())
                    })?;
                    let total = results.iter().map(|v| v.len() as u64).sum();
                    Ok(total)
                } else {
                    Err(sqlx::Error::Configuration("Transaksi sudah ditutup".into()))
                }
            }
        }
    }

    /// Eksekusi SQL mutasi berparameter menggunakan `NativeBind` di dalam transaksi ini.
    pub async fn exec_native_raw(
        &self,
        sql: &str,
        binds: &[crate::native::NativeBind<'_>],
    ) -> Result<u64, sqlx::Error> {
        let start = std::time::Instant::now();
        let mut lock = self.inner.lock().await;
        let res = match &mut *lock {
            #[cfg(feature = "sqlite")]
            TxInner::Sqlite(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                let mut args = sqlx::sqlite::SqliteArguments::default();
                for b in binds {
                    <sqlx::Sqlite as crate::native::NativeBackend>::bind_native(&mut args, b)?;
                }
                Ok(sqlx::query_with(sql, args).execute(&mut **tx).await?.rows_affected())
            }
            #[cfg(feature = "postgres")]
            TxInner::Postgres(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                let mut args = sqlx::postgres::PgArguments::default();
                for b in binds {
                    <sqlx::Postgres as crate::native::NativeBackend>::bind_native(&mut args, b)?;
                }
                Ok(sqlx::query_with(sql, args).execute(&mut **tx).await?.rows_affected())
            }
            #[cfg(feature = "mysql")]
            TxInner::MySql(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                let mut args = sqlx::mysql::MySqlArguments::default();
                for b in binds {
                    <sqlx::MySql as crate::native::NativeBackend>::bind_native(&mut args, b)?;
                }
                Ok(sqlx::query_with(sql, args).execute(&mut **tx).await?.rows_affected())
            }
            #[cfg(feature = "any-fallback")]
            TxInner::Sqlx(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                let mut args = sqlx::any::AnyArguments::default();
                for b in binds {
                    crate::native::bind_any(&mut args, b);
                }
                Ok(sqlx::query_with(sql, args).execute(&mut **tx).await?.rows_affected())
            }
            #[cfg(feature = "mssql")]
            TxInner::Mssql(opt) => {
                let conn = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                let mut q = tiberius::Query::new(sql);
                for b in binds {
                    crate::native::bind_mssql(&mut q, b);
                }
                let result = q
                    .execute(&mut *conn)
                    .await
                    .map_err(|e| sqlx::Error::Protocol(format!("MSSQL tx exec error: {e}")))?;
                Ok(result.total())
            }
        };
        crate::ambient::record_query_telemetry(sql, start.elapsed());
        res
    }

    /// Eksekusi SQL SELECT berparameter menggunakan `NativeBind` di dalam transaksi ini.
    pub async fn fetch_native_raw(
        &self,
        sql: &str,
        binds: &[crate::native::NativeBind<'_>],
    ) -> Result<Vec<Row>, sqlx::Error> {
        let start = std::time::Instant::now();
        let mut lock = self.inner.lock().await;
        let res = match &mut *lock {
            #[cfg(feature = "sqlite")]
            TxInner::Sqlite(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                let mut args = sqlx::sqlite::SqliteArguments::default();
                for b in binds {
                    <sqlx::Sqlite as crate::native::NativeBackend>::bind_native(&mut args, b)?;
                }
                let rows = sqlx::query_with(sql, args).fetch_all(&mut **tx).await?;
                let mut out = Vec::with_capacity(rows.len());
                for r in &rows {
                    out.push(Row(
                        <sqlx::Sqlite as crate::native::NativeBackend>::decode_row_json(r)?,
                    ));
                }
                Ok(out)
            }
            #[cfg(feature = "postgres")]
            TxInner::Postgres(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                let mut args = sqlx::postgres::PgArguments::default();
                for b in binds {
                    <sqlx::Postgres as crate::native::NativeBackend>::bind_native(&mut args, b)?;
                }
                let rows = sqlx::query_with(sql, args).fetch_all(&mut **tx).await?;
                let mut out = Vec::with_capacity(rows.len());
                for r in &rows {
                    out.push(Row(
                        <sqlx::Postgres as crate::native::NativeBackend>::decode_row_json(r)?,
                    ));
                }
                Ok(out)
            }
            #[cfg(feature = "mysql")]
            TxInner::MySql(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                let mut args = sqlx::mysql::MySqlArguments::default();
                for b in binds {
                    <sqlx::MySql as crate::native::NativeBackend>::bind_native(&mut args, b)?;
                }
                let rows = sqlx::query_with(sql, args).fetch_all(&mut **tx).await?;
                let mut out = Vec::with_capacity(rows.len());
                for r in &rows {
                    out.push(Row(
                        <sqlx::MySql as crate::native::NativeBackend>::decode_row_json(r)?,
                    ));
                }
                Ok(out)
            }
            #[cfg(feature = "any-fallback")]
            TxInner::Sqlx(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                let mut args = sqlx::any::AnyArguments::default();
                for b in binds {
                    crate::native::bind_any(&mut args, b);
                }
                let rows = sqlx::query_with(sql, args).fetch_all(&mut **tx).await?;
                let mut out = Vec::with_capacity(rows.len());
                for r in &rows {
                    out.push(Row(try_any_row_to_json(r)?));
                }
                Ok(out)
            }
            #[cfg(feature = "mssql")]
            TxInner::Mssql(opt) => {
                let conn = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                let mut q = tiberius::Query::new(sql);
                for b in binds {
                    crate::native::bind_mssql(&mut q, b);
                }
                let stream = q
                    .query(&mut *conn)
                    .await
                    .map_err(|e| sqlx::Error::Protocol(format!("MSSQL tx query error: {e}")))?;
                let rows = stream
                    .into_first_result()
                    .await
                    .map_err(|e| sqlx::Error::Protocol(format!("MSSQL tx result error: {e}")))?;
                let mut out = Vec::with_capacity(rows.len());
                for r in &rows {
                    out.push(Row(crate::mssql_adapter::try_row_to_json(r)?));
                }
                Ok(out)
            }
        };
        crate::ambient::record_query_telemetry(sql, start.elapsed());
        res
    }

    /// Eksekusi `Model::find` di dalam transaksi ambient aktif.
    pub async fn model_find<M: crate::model::Model>(
        &self,
        sql_sqlite: &str,
        sql_pg: &str,
        sql_mysql: &str,
        id: i64,
    ) -> Result<M, sqlx::Error> {
        let _ = (sql_pg, sql_mysql);
        let mut lock = self.inner.lock().await;
        match &mut *lock {
            #[cfg(feature = "sqlite")]
            TxInner::Sqlite(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                sqlx::query(sql_sqlite)
                    .bind(id)
                    .try_map(|row: sqlx::sqlite::SqliteRow| M::from_sqlite_row(&row))
                    .fetch_one(&mut **tx)
                    .await
            }
            #[cfg(feature = "postgres")]
            TxInner::Postgres(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                sqlx::query(sql_pg)
                    .bind(id)
                    .try_map(|row: sqlx::postgres::PgRow| M::from_pg_row(&row))
                    .fetch_one(&mut **tx)
                    .await
            }
            #[cfg(feature = "mysql")]
            TxInner::MySql(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                sqlx::query(sql_mysql)
                    .bind(id)
                    .try_map(|row: sqlx::mysql::MySqlRow| M::from_mysql_row(&row))
                    .fetch_one(&mut **tx)
                    .await
            }
            #[cfg(feature = "any-fallback")]
            TxInner::Sqlx(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                let sql = match self.kind {
                    DatabaseKind::Postgres => sql_pg,
                    DatabaseKind::MySql => sql_mysql,
                    _ => sql_sqlite,
                };
                sqlx::query(sql)
                    .bind(id)
                    .try_map(|row: sqlx::any::AnyRow| M::from_any_row(&row))
                    .fetch_one(&mut **tx)
                    .await
            }
            #[allow(unreachable_patterns)]
            _ => Err(DatabasePool::no_native_pool_err(self.kind)),
        }
    }

    /// Eksekusi `Model::save` (UPDATE) di dalam transaksi ambient aktif.
    pub async fn model_update_binds(
        &self,
        sql_other: &str,
        sql_pg: &str,
        sql_mysql: &str,
        binds: &[&dyn crate::row_decoder::ToModelBind],
    ) -> Result<(), sqlx::Error> {
        let _ = (sql_pg, sql_mysql);
        let mut lock = self.inner.lock().await;
        match &mut *lock {
            #[cfg(feature = "sqlite")]
            TxInner::Sqlite(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                let mut args = sqlx::sqlite::SqliteArguments::default();
                crate::row_decoder::bind_model_fields_to_native::<sqlx::Sqlite>(&mut args, binds)?;
                sqlx::query_with(sql_other, args).execute(&mut **tx).await?;
                Ok(())
            }
            #[cfg(feature = "postgres")]
            TxInner::Postgres(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                let mut args = sqlx::postgres::PgArguments::default();
                crate::row_decoder::bind_model_fields_to_native::<sqlx::Postgres>(&mut args, binds)?;
                sqlx::query_with(sql_pg, args).execute(&mut **tx).await?;
                Ok(())
            }
            #[cfg(feature = "mysql")]
            TxInner::MySql(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                let mut args = sqlx::mysql::MySqlArguments::default();
                crate::row_decoder::bind_model_fields_to_native::<sqlx::MySql>(&mut args, binds)?;
                sqlx::query_with(sql_mysql, args).execute(&mut **tx).await?;
                Ok(())
            }
            #[allow(unreachable_patterns)]
            _ => Err(DatabasePool::no_native_pool_err(self.kind)),
        }
    }

    /// Eksekusi `Model::save` (INSERT) di dalam transaksi ambient aktif dan kembalikan ID baru.
    pub async fn model_insert_binds(
        &self,
        sql_sqlite: &str,
        sql_pg: &str,
        sql_mysql: &str,
        binds: &[&dyn crate::row_decoder::ToModelBind],
    ) -> Result<i64, sqlx::Error> {
        let _ = (sql_pg, sql_mysql);
        let mut lock = self.inner.lock().await;
        match &mut *lock {
            #[cfg(feature = "sqlite")]
            TxInner::Sqlite(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                let mut args = sqlx::sqlite::SqliteArguments::default();
                crate::row_decoder::bind_model_fields_to_native::<sqlx::Sqlite>(&mut args, binds)?;
                let row: (i64,) = sqlx::query_as_with(sql_sqlite, args)
                    .fetch_one(&mut **tx)
                    .await?;
                Ok(row.0)
            }
            #[cfg(feature = "postgres")]
            TxInner::Postgres(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                let mut args = sqlx::postgres::PgArguments::default();
                crate::row_decoder::bind_model_fields_to_native::<sqlx::Postgres>(&mut args, binds)?;
                let row: (i64,) = sqlx::query_as_with(sql_pg, args)
                    .fetch_one(&mut **tx)
                    .await?;
                Ok(row.0)
            }
            #[cfg(feature = "mysql")]
            TxInner::MySql(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                let mut args = sqlx::mysql::MySqlArguments::default();
                crate::row_decoder::bind_model_fields_to_native::<sqlx::MySql>(&mut args, binds)?;
                let res = sqlx::query_with(sql_mysql, args)
                    .execute(&mut **tx)
                    .await?;
                Ok(res.last_insert_id() as i64)
            }
            #[allow(unreachable_patterns)]
            _ => Err(DatabasePool::no_native_pool_err(self.kind)),
        }
    }

    /// Eksekusi `Model::delete` di dalam transaksi ambient aktif.
    pub async fn model_delete(
        &self,
        sql_other: &str,
        sql_pg: &str,
        id: i64,
    ) -> Result<bool, sqlx::Error> {
        let _ = sql_pg;
        let mut lock = self.inner.lock().await;
        match &mut *lock {
            #[cfg(feature = "sqlite")]
            TxInner::Sqlite(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                let res = sqlx::query(sql_other).bind(id).execute(&mut **tx).await?;
                Ok(res.rows_affected() > 0)
            }
            #[cfg(feature = "postgres")]
            TxInner::Postgres(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                let res = sqlx::query(sql_pg).bind(id).execute(&mut **tx).await?;
                Ok(res.rows_affected() > 0)
            }
            #[cfg(feature = "mysql")]
            TxInner::MySql(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                let res = sqlx::query(sql_other).bind(id).execute(&mut **tx).await?;
                Ok(res.rows_affected() > 0)
            }
            #[allow(unreachable_patterns)]
            _ => Err(DatabasePool::no_native_pool_err(self.kind)),
        }
    }

    /// Inisialisasi query builder berbasis nama tabel langsung TANPA sintaks generic `<>`.
    /// Contoh: `tx.table("accounts").where_eq("id", 1).decrement("balance", 50000).await?;`
    pub fn table(&self, name: &'static str) -> TableQueryBuilder {
        TableQueryBuilder::new(self.clone(), name)
    }

    /// Cari satu baris data berdasarkan ID langsung dari nama tabel tanpa generic `<>`.
    /// Contoh: `let user = tx.find("users", 1).await?;`
    pub async fn find(&self, table: &'static str, id: i64) -> Result<Option<Row>, sqlx::Error> {
        self.table(table).where_eq("id", id).first().await
    }

    /// Cari satu baris data atau return Error RowNotFound jika tidak ada.
    pub async fn find_or_fail(&self, table: &'static str, id: i64) -> Result<Row, sqlx::Error> {
        self.find(table, id)
            .await?
            .ok_or_else(|| sqlx::Error::RowNotFound)
    }

    /// Pastikan tabel `pakem_sequences` tersedia di database saat ini.
    pub async fn ensure_sequences_table(&self) -> Result<(), sqlx::Error> {
        let ddl = match self.kind {
            DatabaseKind::MySql => {
                "CREATE TABLE IF NOT EXISTS pakem_sequences (\
                 name VARCHAR(100) NOT NULL, \
                 scope VARCHAR(50) NOT NULL, \
                 last_value BIGINT NOT NULL, \
                 updated_at TIMESTAMP NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP, \
                 PRIMARY KEY (name, scope)\
                 )"
            }
            DatabaseKind::Mssql => {
                "IF OBJECT_ID(N'pakem_sequences', N'U') IS NULL \
                 CREATE TABLE pakem_sequences (\
                 name NVARCHAR(100) NOT NULL, \
                 scope NVARCHAR(50) NOT NULL, \
                 last_value BIGINT NOT NULL, \
                 updated_at DATETIME2 NULL, \
                 CONSTRAINT PK_pakem_sequences PRIMARY KEY (name, scope)\
                 )"
            }
            _ => {
                "CREATE TABLE IF NOT EXISTS pakem_sequences (\
                 name VARCHAR(100) NOT NULL, \
                 scope VARCHAR(50) NOT NULL, \
                 last_value BIGINT NOT NULL, \
                 updated_at TIMESTAMP NULL, \
                 PRIMARY KEY (name, scope)\
                 )"
            }
        };
        self.execute_raw(ddl).await?;
        Ok(())
    }

    /// Naikkan dan kembalikan nomor urut berikutnya secara atomik untuk `(name, scope)`
    /// pada koneksi/transaksi aktif ini.
    pub async fn next_sequence(&self, name: &str, scope: &str) -> Result<i64, sqlx::Error> {
        let mut lock = self.inner.lock().await;
        match &mut *lock {
            #[cfg(feature = "sqlite")]
            TxInner::Sqlite(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                let next: i64 = sqlx::query_scalar(
                    "INSERT INTO pakem_sequences (name, scope, last_value, updated_at) \
                     VALUES (?1, ?2, 1, CURRENT_TIMESTAMP) \
                     ON CONFLICT (name, scope) DO UPDATE \
                     SET last_value = pakem_sequences.last_value + 1, updated_at = CURRENT_TIMESTAMP \
                     RETURNING last_value",
                )
                .bind(name)
                .bind(scope)
                .fetch_one(&mut **tx)
                .await?;
                Ok(next)
            }
            #[cfg(feature = "postgres")]
            TxInner::Postgres(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                let next: i64 = sqlx::query_scalar(
                    "INSERT INTO pakem_sequences (name, scope, last_value, updated_at) \
                     VALUES ($1, $2, 1, NOW()) \
                     ON CONFLICT (name, scope) DO UPDATE \
                     SET last_value = pakem_sequences.last_value + 1, updated_at = NOW() \
                     RETURNING last_value",
                )
                .bind(name)
                .bind(scope)
                .fetch_one(&mut **tx)
                .await?;
                Ok(next)
            }
            #[cfg(feature = "mysql")]
            TxInner::MySql(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                sqlx::query(
                    "INSERT INTO pakem_sequences (name, scope, last_value) \
                     VALUES (?, ?, LAST_INSERT_ID(1)) \
                     ON DUPLICATE KEY UPDATE last_value = LAST_INSERT_ID(last_value + 1)",
                )
                .bind(name)
                .bind(scope)
                .execute(&mut **tx)
                .await?;
                let next: u64 = sqlx::query_scalar("SELECT LAST_INSERT_ID()")
                    .fetch_one(&mut **tx)
                    .await?;
                Ok(next as i64)
            }
            #[cfg(feature = "any-fallback")]
            TxInner::Sqlx(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                match self.kind {
                    DatabaseKind::MySql => {
                        sqlx::query(
                            "INSERT INTO pakem_sequences (name, scope, last_value) \
                             VALUES (?, ?, LAST_INSERT_ID(1)) \
                             ON DUPLICATE KEY UPDATE last_value = LAST_INSERT_ID(last_value + 1)",
                        )
                        .bind(name)
                        .bind(scope)
                        .execute(&mut **tx)
                        .await?;
                        let next: i64 = sqlx::query_scalar("SELECT CAST(LAST_INSERT_ID() AS SIGNED)")
                            .fetch_one(&mut **tx)
                            .await?;
                        Ok(next)
                    }
                    DatabaseKind::Postgres => {
                        let next: i64 = sqlx::query_scalar(
                            "INSERT INTO pakem_sequences (name, scope, last_value, updated_at) \
                             VALUES ($1, $2, 1, NOW()) \
                             ON CONFLICT (name, scope) DO UPDATE \
                             SET last_value = pakem_sequences.last_value + 1, updated_at = NOW() \
                             RETURNING last_value",
                        )
                        .bind(name)
                        .bind(scope)
                        .fetch_one(&mut **tx)
                        .await?;
                        Ok(next)
                    }
                    _ => {
                        let next: i64 = sqlx::query_scalar(
                            "INSERT INTO pakem_sequences (name, scope, last_value, updated_at) \
                             VALUES (?1, ?2, 1, CURRENT_TIMESTAMP) \
                             ON CONFLICT (name, scope) DO UPDATE \
                             SET last_value = pakem_sequences.last_value + 1, updated_at = CURRENT_TIMESTAMP \
                             RETURNING last_value",
                        )
                        .bind(name)
                        .bind(scope)
                        .fetch_one(&mut **tx)
                        .await?;
                        Ok(next)
                    }
                }
            }
            #[cfg(feature = "mssql")]
            TxInner::Mssql(opt) => {
                let conn = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                let sql = "MERGE pakem_sequences WITH (HOLDLOCK) AS t \
                           USING (SELECT @P1 AS name, @P2 AS scope) AS s \
                           ON t.name = s.name AND t.scope = s.scope \
                           WHEN MATCHED THEN UPDATE SET last_value = t.last_value + 1, updated_at = SYSUTCDATETIME() \
                           WHEN NOT MATCHED THEN INSERT (name, scope, last_value, updated_at) \
                           VALUES (s.name, s.scope, 1, SYSUTCDATETIME()) \
                           OUTPUT INSERTED.last_value;";
                let mut q = tiberius::Query::new(sql);
                q.bind(name);
                q.bind(scope);
                let row = q
                    .query(&mut **conn)
                    .await
                    .map_err(|e| sqlx::Error::Configuration(format!("MSSQL sequence error: {}", e).into()))?
                    .into_row()
                    .await
                    .map_err(|e| sqlx::Error::Configuration(format!("MSSQL sequence row error: {}", e).into()))?
                    .ok_or_else(|| sqlx::Error::RowNotFound)?;
                let val: i64 = row.get::<i64, _>(0).ok_or_else(|| sqlx::Error::RowNotFound)?;
                Ok(val)
            }
        }
    }

    /// Set nilai awal `last_value` untuk `(name, scope)` di `pakem_sequences` (idempoten).
    pub async fn seed_sequence(&self, name: &str, scope: &str, value: i64) -> Result<(), sqlx::Error> {
        let mut lock = self.inner.lock().await;
        match &mut *lock {
            #[cfg(feature = "sqlite")]
            TxInner::Sqlite(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                sqlx::query(
                    "INSERT INTO pakem_sequences (name, scope, last_value, updated_at) \
                     VALUES (?1, ?2, ?3, CURRENT_TIMESTAMP) \
                     ON CONFLICT (name, scope) DO UPDATE \
                     SET last_value = excluded.last_value, updated_at = CURRENT_TIMESTAMP",
                )
                .bind(name)
                .bind(scope)
                .bind(value)
                .execute(&mut **tx)
                .await?;
                Ok(())
            }
            #[cfg(feature = "postgres")]
            TxInner::Postgres(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                sqlx::query(
                    "INSERT INTO pakem_sequences (name, scope, last_value, updated_at) \
                     VALUES ($1, $2, $3, NOW()) \
                     ON CONFLICT (name, scope) DO UPDATE \
                     SET last_value = excluded.last_value, updated_at = NOW()",
                )
                .bind(name)
                .bind(scope)
                .bind(value)
                .execute(&mut **tx)
                .await?;
                Ok(())
            }
            #[cfg(feature = "mysql")]
            TxInner::MySql(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                sqlx::query(
                    "INSERT INTO pakem_sequences (name, scope, last_value) \
                     VALUES (?, ?, ?) \
                     ON DUPLICATE KEY UPDATE last_value = VALUES(last_value)",
                )
                .bind(name)
                .bind(scope)
                .bind(value)
                .execute(&mut **tx)
                .await?;
                Ok(())
            }
            #[cfg(feature = "any-fallback")]
            TxInner::Sqlx(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                match self.kind {
                    DatabaseKind::MySql => {
                        sqlx::query(
                            "INSERT INTO pakem_sequences (name, scope, last_value) \
                             VALUES (?, ?, ?) \
                             ON DUPLICATE KEY UPDATE last_value = VALUES(last_value)",
                        )
                        .bind(name)
                        .bind(scope)
                        .bind(value)
                        .execute(&mut **tx)
                        .await?;
                    }
                    DatabaseKind::Postgres => {
                        sqlx::query(
                            "INSERT INTO pakem_sequences (name, scope, last_value, updated_at) \
                             VALUES ($1, $2, $3, NOW()) \
                             ON CONFLICT (name, scope) DO UPDATE \
                             SET last_value = excluded.last_value, updated_at = NOW()",
                        )
                        .bind(name)
                        .bind(scope)
                        .bind(value)
                        .execute(&mut **tx)
                        .await?;
                    }
                    _ => {
                        sqlx::query(
                            "INSERT INTO pakem_sequences (name, scope, last_value, updated_at) \
                             VALUES (?1, ?2, ?3, CURRENT_TIMESTAMP) \
                             ON CONFLICT (name, scope) DO UPDATE \
                             SET last_value = excluded.last_value, updated_at = CURRENT_TIMESTAMP",
                        )
                        .bind(name)
                        .bind(scope)
                        .bind(value)
                        .execute(&mut **tx)
                        .await?;
                    }
                }
                Ok(())
            }
            #[cfg(feature = "mssql")]
            TxInner::Mssql(opt) => {
                let conn = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                let sql = "MERGE pakem_sequences WITH (HOLDLOCK) AS t \
                           USING (SELECT @P1 AS name, @P2 AS scope, @P3 AS val) AS s \
                           ON t.name = s.name AND t.scope = s.scope \
                           WHEN MATCHED THEN UPDATE SET last_value = s.val, updated_at = SYSUTCDATETIME() \
                           WHEN NOT MATCHED THEN INSERT (name, scope, last_value, updated_at) \
                           VALUES (s.name, s.scope, s.val, SYSUTCDATETIME());";
                let mut q = tiberius::Query::new(sql);
                q.bind(name);
                q.bind(scope);
                q.bind(value);
                q.execute(&mut **conn)
                    .await
                    .map_err(|e| sqlx::Error::Configuration(format!("MSSQL seed sequence error: {}", e).into()))?;
                Ok(())
            }
        }
    }
}

impl Drop for Transaction {
    fn drop(&mut self) {
        // Rollback HANYA jika ini adalah referensi TERAKHIR yang tersisa (strong_count == 1)
        // dan transaksi belum pernah di-commit!
        if Arc::strong_count(&self.inner) == 1 && !self.committed.load(Ordering::SeqCst) {
            self.committed.store(true, Ordering::SeqCst);
            let inner = self.inner.clone();
            tokio::spawn(async move {
                let mut lock = inner.lock().await;
                match &mut *lock {
                    #[cfg(feature = "sqlite")]
                    TxInner::Sqlite(opt) => {
                        if let Some(tx) = opt.take() {
                            let _ = tx.rollback().await;
                        }
                    }
                    #[cfg(feature = "postgres")]
                    TxInner::Postgres(opt) => {
                        if let Some(tx) = opt.take() {
                            let _ = tx.rollback().await;
                        }
                    }
                    #[cfg(feature = "mysql")]
                    TxInner::MySql(opt) => {
                        if let Some(tx) = opt.take() {
                            let _ = tx.rollback().await;
                        }
                    }
                    #[cfg(feature = "any-fallback")]
                    TxInner::Sqlx(opt) => {
                        if let Some(tx) = opt.take() {
                            let _ = tx.rollback().await;
                        }
                    }
                    #[cfg(feature = "mssql")]
                    TxInner::Mssql(opt) => {
                        if let Some(conn) = opt.as_mut() {
                            let _ = conn.simple_query("ROLLBACK TRANSACTION").await;
                        }
                    }
                }
            });
        }
    }
}

/// Query Builder khusus tabel yang sangat mudah diketik tanpa anotasi `<>`.
pub struct TableQueryBuilder {
    tx: Transaction,
    table: String,
    table_key: String,
    base_alias: Option<String>,
    validation_error: Option<String>,
    select: String,
    select_exprs: Vec<(Expr, Option<String>)>,
    conds: Vec<(Joiner, Cond)>,
    joins: Vec<JoinSpec>,
    order_exprs: Vec<(Expr, &'static str)>,
    limit: Option<usize>,
    offset: Option<usize>,
    has_soft_deletes: bool,
    with_trashed: bool,
    only_trashed: bool,
}

impl TableQueryBuilder {
    pub fn new(tx: Transaction, table: &'static str) -> Self {
        let (table_name, table_key, base_alias, mut validation_error) = match parse_table_ref(table)
        {
            Ok(tref) => {
                let err = tref.validate_for_dialect(tx.kind()).err();
                (
                    tref.table_sql(),
                    tref.table_ident.normalized_key(),
                    tref.alias.map(|a| a.to_sql()),
                    err,
                )
            }
            Err(e) => (table.to_string(), table.to_ascii_lowercase(), None, Some(e)),
        };
        if validation_error.is_none() && table_name.is_empty() {
            validation_error = Some("Invalid SQL table identifier: empty".to_string());
        }
        Self {
            tx,
            table: table_name,
            table_key,
            base_alias,
            validation_error,
            select: "*".to_string(),
            select_exprs: Vec::new(),
            conds: Vec::new(),
            joins: Vec::new(),
            order_exprs: Vec::new(),
            limit: None,
            offset: None,
            has_soft_deletes: false,
            with_trashed: false,
            only_trashed: false,
        }
    }

    fn record_error(&mut self, msg: String) {
        if self.validation_error.is_none() {
            self.validation_error = Some(msg);
        }
    }

    fn check_valid(&self) -> Result<(), sqlx::Error> {
        if let Some(ref msg) = self.validation_error {
            return Err(sqlx::Error::Protocol(msg.clone()));
        }
        Ok(())
    }

    fn reject_join_mutation(&self, op_name: &str) -> Result<(), sqlx::Error> {
        if !self.joins.is_empty() {
            return Err(sqlx::Error::Protocol(format!(
                "{} dengan JOIN tidak didukung; gunakan subquery where_in sebagai gantinya",
                op_name
            )));
        }
        Ok(())
    }

    fn base_ref(&self) -> &str {
        self.base_alias.as_deref().unwrap_or(&self.table)
    }

    fn build_from_clause(&self) -> String {
        match &self.base_alias {
            Some(alias) => format!("{} AS {}", self.table, alias),
            None => self.table.clone(),
        }
    }

    /// Tetapkan alias untuk tabel utama (contoh: `.from_as("u")`).
    #[allow(clippy::wrong_self_convention)]
    pub fn from_as(mut self, alias: &str) -> Self {
        let trimmed = alias.trim();
        if trimmed.contains('.') {
            self.record_error(format!("Invalid SQL alias identifier: '{}'", alias));
            return self;
        }
        match Ident::parse(trimmed, &[]) {
            Ok(_) => self.base_alias = Some(trimmed.to_string()),
            Err(e) => self.record_error(e),
        }
        self
    }

    fn alias_map(&self) -> Vec<(String, String)> {
        let mut map = Vec::new();
        if let Some(ref alias) = self.base_alias {
            map.push((self.table_key.clone(), alias.clone()));
        }
        for j in &self.joins {
            if j.has_alias {
                map.push((j.table_key.clone(), j.alias_or_table.clone()));
            }
        }
        map
    }

    /// Tentukan kolom yang akan diambil (default: "*")
    pub fn select(mut self, cols: &str) -> Self {
        self.select = cols.to_string();
        self
    }

    /// Tambahkan ekspresi bertipe di `SELECT` dengan alias (`select_expr(trim("p.nama"), "nama")`).
    pub fn select_expr(mut self, expr: impl Into<Expr>, alias: &str) -> Self {
        let expr = expr.into();
        if let Err(e) = expr.validate(self.tx.kind(), &[], true) {
            self.record_error(e);
            return self;
        }
        let alias_ident = match crate::ident::Ident::parse(alias, false) {
            Ok(id) if id.parts.len() == 1 => id.to_sql(),
            Ok(_) => {
                self.record_error(format!("Alias SELECT harus 1 bagian: '{}'", alias));
                return self;
            }
            Err(e) => {
                self.record_error(e);
                return self;
            }
        };
        self.select_exprs.push((expr, Some(alias_ident)));
        self
    }

    fn push_join_cmp(
        mut self,
        kind: JoinKind,
        table: &str,
        left: impl Into<Expr>,
        operator: &str,
        right: impl Into<Expr>,
    ) -> Self {
        let tref = match parse_table_ref(table) {
            Ok(t) => t,
            Err(e) => {
                self.record_error(e);
                return self;
            }
        };
        if let Err(e) = tref.validate_for_dialect(self.tx.kind()) {
            self.record_error(e);
            return self;
        }
        let op = match Op::parse(operator) {
            Ok(op) => op,
            Err(e) => {
                self.record_error(e);
                return self;
            }
        };
        let left_expr = left.into();
        let right_expr = right.into();
        if let Err(e) = left_expr.validate(self.tx.kind(), &[], false) {
            self.record_error(e);
            return self;
        }
        if let Err(e) = right_expr.validate(self.tx.kind(), &[], false) {
            self.record_error(e);
            return self;
        }
        self.joins.push(JoinSpec {
            kind,
            table: tref.from_sql(),
            table_key: tref.table_ident.normalized_key(),
            alias_or_table: tref.alias_or_table_sql(),
            has_alias: tref.alias.is_some(),
            ons: vec![JoinOn {
                joiner: Joiner::And,
                kind: JoinOnKind::Cmp {
                    left: left_expr,
                    op,
                    rhs: OnRhs::Expr(right_expr),
                },
            }],
        });
        self
    }

    fn push_join_on_col(
        mut self,
        joiner: Joiner,
        left: impl Into<Expr>,
        operator: &str,
        right: impl Into<Expr>,
    ) -> Self {
        let op = match Op::parse(operator) {
            Ok(op) => op,
            Err(e) => {
                self.record_error(e);
                return self;
            }
        };
        let left_expr = left.into();
        let right_expr = right.into();
        if let Err(e) = left_expr.validate(self.tx.kind(), &[], false) {
            self.record_error(e);
            return self;
        }
        if let Err(e) = right_expr.validate(self.tx.kind(), &[], false) {
            self.record_error(e);
            return self;
        }
        let Some(last) = self.joins.last_mut() else {
            self.record_error("on()/or_on() dipanggil sebelum ada join()".to_string());
            return self;
        };
        if last.kind == JoinKind::Cross {
            self.record_error("CROSS JOIN tidak mendukung klausa ON".to_string());
            return self;
        }
        last.ons.push(JoinOn {
            joiner,
            kind: JoinOnKind::Cmp {
                left: left_expr,
                op,
                rhs: OnRhs::Expr(right_expr),
            },
        });
        self
    }

    /// Tambahkan INNER JOIN (`INNER JOIN <table> ON <left> = <right>`).
    pub fn join(self, table: &str, left: impl Into<Expr>, right: impl Into<Expr>) -> Self {
        self.push_join_cmp(JoinKind::Inner, table, left, "=", right)
    }

    /// Alias eksplisit untuk `join` (`INNER JOIN <table> ON <left> = <right>`).
    pub fn inner_join(self, table: &str, left: impl Into<Expr>, right: impl Into<Expr>) -> Self {
        self.push_join_cmp(JoinKind::Inner, table, left, "=", right)
    }

    /// Tambahkan LEFT JOIN (`LEFT JOIN <table> ON <left> = <right>`).
    pub fn left_join(self, table: &str, left: impl Into<Expr>, right: impl Into<Expr>) -> Self {
        self.push_join_cmp(JoinKind::Left, table, left, "=", right)
    }

    /// Tambahkan RIGHT JOIN (`RIGHT JOIN <table> ON <left> = <right>`).
    pub fn right_join(self, table: &str, left: impl Into<Expr>, right: impl Into<Expr>) -> Self {
        self.push_join_cmp(JoinKind::Right, table, left, "=", right)
    }

    /// Tambahkan CROSS JOIN tanpa klausa ON.
    pub fn cross_join(mut self, table: &str) -> Self {
        match parse_table_ref(table) {
            Ok(tref) => {
                if let Err(e) = tref.validate_for_dialect(self.tx.kind()) {
                    self.record_error(e);
                    return self;
                }
                self.joins.push(JoinSpec {
                    kind: JoinKind::Cross,
                    table: tref.from_sql(),
                    table_key: tref.table_ident.normalized_key(),
                    alias_or_table: tref.alias_or_table_sql(),
                    has_alias: tref.alias.is_some(),
                    ons: Vec::new(),
                });
            }
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Tambahkan INNER JOIN dengan operator perbandingan kustom (`<`, `>=`, `!=`, dll.).
    pub fn join_op(
        self,
        table: &str,
        left: impl Into<Expr>,
        op: &str,
        right: impl Into<Expr>,
    ) -> Self {
        self.push_join_cmp(JoinKind::Inner, table, left, op, right)
    }

    /// Tambahkan kondisi `AND <left> <op> <right>` pada JOIN terakhir.
    pub fn on(self, left: impl Into<Expr>, op: &str, right: impl Into<Expr>) -> Self {
        self.push_join_on_col(Joiner::And, left, op, right)
    }

    /// Tambahkan kondisi `OR <left> <op> <right>` pada JOIN terakhir.
    pub fn or_on(self, left: impl Into<Expr>, op: &str, right: impl Into<Expr>) -> Self {
        self.push_join_on_col(Joiner::Or, left, op, right)
    }

    /// Escape hatch statis untuk kondisi JOIN kompleks (`&'static str` mencegah `format!`).
    pub fn on_raw(mut self, sql: &'static str, binds: impl IntoIterator<Item = Value>) -> Self {
        let Some(last) = self.joins.last_mut() else {
            self.record_error("on_raw() dipanggil sebelum ada join()".to_string());
            return self;
        };
        if last.kind == JoinKind::Cross {
            self.record_error("CROSS JOIN tidak mendukung klausa ON".to_string());
            return self;
        }
        last.ons.push(JoinOn {
            joiner: Joiner::And,
            kind: JoinOnKind::Raw {
                sql,
                binds: binds.into_iter().collect(),
            },
        });
        self
    }

    /// Tambahkan kondisi `AND <left> <op> <value>` dengan nilai bind pada JOIN terakhir.
    pub fn on_value<V: Into<Value>>(mut self, left: &str, operator: &str, value: V) -> Self {
        let left_ident = match Ident::parse(left, &[]) {
            Ok(id) => id,
            Err(e) => {
                self.record_error(e);
                return self;
            }
        };
        let op = match Op::parse(operator) {
            Ok(op) => op,
            Err(e) => {
                self.record_error(e);
                return self;
            }
        };
        let Some(last) = self.joins.last_mut() else {
            self.record_error("on_value() dipanggil sebelum ada join()".to_string());
            return self;
        };
        if last.kind == JoinKind::Cross {
            self.record_error("CROSS JOIN tidak mendukung klausa ON".to_string());
            return self;
        }
        last.ons.push(JoinOn {
            joiner: Joiner::And,
            kind: JoinOnKind::Cmp {
                left: Expr::Col(left_ident.inner().clone()),
                op,
                rhs: OnRhs::Val(value.into()),
            },
        });
        self
    }

    /// Tambahkan `AND <alias_atau_tabel_terakhir>.deleted_at IS NULL` pada JOIN terakhir.
    pub fn join_not_deleted(mut self) -> Self {
        let Some(last) = self.joins.last_mut() else {
            self.record_error("join_not_deleted() dipanggil sebelum ada join()".to_string());
            return self;
        };
        if last.kind == JoinKind::Cross {
            self.record_error("CROSS JOIN tidak mendukung join_not_deleted()".to_string());
            return self;
        }
        let col_str = format!("{}.deleted_at", last.alias_or_table);
        match Ident::parse(&col_str, &[]) {
            Ok(left) => last.ons.push(JoinOn {
                joiner: Joiner::And,
                kind: JoinOnKind::Cmp {
                    left: Expr::Col(left.inner().clone()),
                    op: Op::Eq,
                    rhs: OnRhs::IsNull(false),
                },
            }),
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Tambahkan kondisi WHERE berbasis `Expr` (`where_expr(trim("p.kode"), "=", val("A"))`).
    pub fn where_expr(self, left: impl Into<Expr>, operator: &str, right: impl Into<Expr>) -> Self {
        self.push_where_expr(Joiner::And, left, operator, right)
    }

    /// Tambahkan kondisi OR WHERE berbasis `Expr`.
    pub fn or_where_expr(
        self,
        left: impl Into<Expr>,
        operator: &str,
        right: impl Into<Expr>,
    ) -> Self {
        self.push_where_expr(Joiner::Or, left, operator, right)
    }

    fn push_where_expr(
        mut self,
        joiner: Joiner,
        left: impl Into<Expr>,
        operator: &str,
        right: impl Into<Expr>,
    ) -> Self {
        let op = match Op::parse(operator) {
            Ok(op) => op,
            Err(e) => {
                self.record_error(e);
                return self;
            }
        };
        let left_expr = left.into();
        let right_expr = right.into();
        if let Err(e) = left_expr.validate(self.tx.kind(), &[], false) {
            self.record_error(e);
            return self;
        }
        if let Err(e) = right_expr.validate(self.tx.kind(), &[], false) {
            self.record_error(e);
            return self;
        }
        self.conds
            .push((joiner, Cond::ExprCmp(left_expr, op, right_expr)));
        self
    }

    /// Tambahkan `ORDER BY` berbasis `Expr` (`order_by_expr(len("p.nama"), "DESC")`).
    pub fn order_by_expr(mut self, expr: impl Into<Expr>, direction: &str) -> Self {
        let expr = expr.into();
        if let Err(e) = expr.validate(self.tx.kind(), &[], false) {
            self.record_error(e);
            return self;
        }
        let dir = match direction.trim().to_ascii_uppercase().as_str() {
            "ASC" => "ASC",
            "DESC" => "DESC",
            _ => {
                self.record_error(format!("Invalid ORDER BY direction: '{}'", direction));
                return self;
            }
        };
        self.order_exprs.push((expr, dir));
        self
    }

    /// Aktifkan mode soft deletes pada query tabel ini
    pub fn soft_deletes(mut self) -> Self {
        self.has_soft_deletes = true;
        self
    }

    /// Sertakan data yang telah di-soft-delete dalam query
    pub fn with_trashed(mut self) -> Self {
        self.has_soft_deletes = true;
        self.with_trashed = true;
        self
    }

    /// Ambil HANYA data yang telah di-soft-delete (Recycle Bin)
    pub fn only_trashed(mut self) -> Self {
        self.has_soft_deletes = true;
        self.only_trashed = true;
        self
    }

    /// Urutkan hasil query (dapat dipanggil berantai untuk multi-kolom).
    pub fn order_by(mut self, column: &str, direction: &str) -> Self {
        let ident = match Ident::parse(column, &[]) {
            Ok(id) => id,
            Err(e) => {
                self.record_error(e);
                return self;
            }
        };
        let dir = match direction.trim().to_ascii_uppercase().as_str() {
            "ASC" => "ASC",
            "DESC" => "DESC",
            _ => {
                self.record_error(format!("Invalid ORDER BY direction: '{}'", direction));
                return self;
            }
        };
        self.order_exprs
            .push((Expr::Col(ident.inner().clone()), dir));
        self
    }

    /// Shortcut `ORDER BY column DESC`.
    pub fn order_by_desc(self, column: &str) -> Self {
        self.order_by(column, "DESC")
    }

    /// Shortcut urutkan dari yang terbaru (created_at DESC)
    pub fn latest(self) -> Self {
        self.order_by("created_at", "DESC")
    }

    /// Shortcut urutkan dari yang terlama (created_at ASC)
    pub fn oldest(self) -> Self {
        self.order_by("created_at", "ASC")
    }

    /// Batasi jumlah baris hasil query
    pub fn limit(mut self, n: usize) -> Self {
        self.limit = Some(n);
        self
    }

    /// Lewati sejumlah baris
    pub fn offset(mut self, n: usize) -> Self {
        self.offset = Some(n);
        self
    }

    fn push_cmp<V: Into<Value>>(mut self, joiner: Joiner, column: &str, op: Op, value: V) -> Self {
        match Ident::parse(column, &[]) {
            Ok(ident) => {
                self.conds.push((joiner, Cond::Cmp(ident, op, value.into())));
            }
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Filter WHERE column = value
    pub fn where_eq<V: Into<Value>>(self, column: &str, value: V) -> Self {
        self.push_cmp(Joiner::And, column, Op::Eq, value)
    }

    /// Filter WHERE column != value
    pub fn where_ne<V: Into<Value>>(self, column: &str, value: V) -> Self {
        self.push_cmp(Joiner::And, column, Op::Ne, value)
    }

    /// Filter WHERE column LIKE pattern
    pub fn where_like<V: Into<Value>>(self, column: &str, pattern: V) -> Self {
        self.push_cmp(Joiner::And, column, Op::Like, pattern)
    }

    /// Filter WHERE column IS NULL
    pub fn where_null(mut self, column: &str) -> Self {
        match Ident::parse(column, &[]) {
            Ok(ident) => self.conds.push((Joiner::And, Cond::Null(ident, false))),
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Filter WHERE column IS NOT NULL
    pub fn where_not_null(mut self, column: &str) -> Self {
        match Ident::parse(column, &[]) {
            Ok(ident) => self.conds.push((Joiner::And, Cond::Null(ident, true))),
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Filter WHERE column > value
    pub fn where_gt<V: Into<Value>>(self, column: &str, value: V) -> Self {
        self.push_cmp(Joiner::And, column, Op::Gt, value)
    }

    /// Filter WHERE column >= value
    pub fn where_gte<V: Into<Value>>(self, column: &str, value: V) -> Self {
        self.push_cmp(Joiner::And, column, Op::Gte, value)
    }

    /// Filter WHERE column < value
    pub fn where_lt<V: Into<Value>>(self, column: &str, value: V) -> Self {
        self.push_cmp(Joiner::And, column, Op::Lt, value)
    }

    /// Filter WHERE column <= value
    pub fn where_lte<V: Into<Value>>(self, column: &str, value: V) -> Self {
        self.push_cmp(Joiner::And, column, Op::Lte, value)
    }

    /// Filter `WHERE column LIKE '%escaped%' ESCAPE '\'`
    pub fn contains(mut self, column: &str, needle: &str) -> Self {
        match Ident::parse(column, &[]) {
            Ok(ident) => self.conds.push((
                Joiner::And,
                Cond::LikeEscaped(ident, false, format!("%{}%", escape_like(needle))),
            )),
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Filter `WHERE column LIKE 'escaped%' ESCAPE '\'`
    pub fn starts_with(mut self, column: &str, prefix: &str) -> Self {
        match Ident::parse(column, &[]) {
            Ok(ident) => self.conds.push((
                Joiner::And,
                Cond::LikeEscaped(ident, false, format!("{}%", escape_like(prefix))),
            )),
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Filter `WHERE column LIKE '%escaped' ESCAPE '\'`
    pub fn ends_with(mut self, column: &str, suffix: &str) -> Self {
        match Ident::parse(column, &[]) {
            Ok(ident) => self.conds.push((
                Joiner::And,
                Cond::LikeEscaped(ident, false, format!("%{}", escape_like(suffix))),
            )),
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Pencarian teks di beberapa kolom sekaligus: `AND (col1 LIKE ? OR col2 LIKE ?)`.
    pub fn search(mut self, columns: &[&str], term: &str) -> Self {
        if columns.is_empty() || term.is_empty() {
            return self;
        }
        let pattern = format!("%{}%", escape_like(term));
        let mut group = Vec::with_capacity(columns.len());
        for col in columns {
            match Ident::parse(col, &[]) {
                Ok(ident) => {
                    group.push((Joiner::Or, Cond::LikeEscaped(ident, false, pattern.clone())))
                }
                Err(e) => {
                    self.record_error(e);
                    return self;
                }
            }
        }
        self.conds.push((Joiner::And, Cond::Group(group)));
        self
    }

    /// Grup kondisi `AND (...)`.
    pub fn where_group<F>(mut self, f: F) -> Self
    where
        F: FnOnce(Self) -> Self,
    {
        let sub = Self::new(self.tx.clone(), "sub");
        let sub = f(sub);
        if let Some(err) = sub.validation_error {
            self.record_error(err);
            return self;
        }
        if !sub.conds.is_empty() {
            self.conds.push((Joiner::And, Cond::Group(sub.conds)));
        }
        self
    }

    /// Grup kondisi `OR (...)`.
    pub fn or_where_group<F>(mut self, f: F) -> Self
    where
        F: FnOnce(Self) -> Self,
    {
        let sub = Self::new(self.tx.clone(), "sub");
        let sub = f(sub);
        if let Some(err) = sub.validation_error {
            self.record_error(err);
            return self;
        }
        if !sub.conds.is_empty() {
            self.conds.push((Joiner::Or, Cond::Group(sub.conds)));
        }
        self
    }

    fn push_cmp_op<V: Into<Value>>(
        mut self,
        joiner: Joiner,
        column: &str,
        operator: &str,
        value: V,
    ) -> Self {
        let op = match Op::parse(operator) {
            Ok(op) => op,
            Err(e) => {
                self.record_error(e);
                return self;
            }
        };
        match Ident::parse(column, &[]) {
            Ok(ident) => {
                self.conds.push((joiner, Cond::Cmp(ident, op, value.into())));
            }
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Filter `AND <column> <op> <value>` dengan operator tervalidasi (`=`, `!=`, `<`, `<=`, `>`, `>=`, `LIKE`, `NOT LIKE`).
    pub fn where_op<V: Into<Value>>(self, column: &str, operator: &str, value: V) -> Self {
        self.push_cmp_op(Joiner::And, column, operator, value)
    }

    /// Filter `OR <column> <op> <value>` dengan operator tervalidasi (`=`, `!=`, `<`, `<=`, `>`, `>=`, `LIKE`, `NOT LIKE`).
    pub fn or_where<V: Into<Value>>(self, column: &str, operator: &str, value: V) -> Self {
        self.push_cmp_op(Joiner::Or, column, operator, value)
    }

    /// Filter `OR column = value`.
    pub fn or_where_eq<V: Into<Value>>(self, column: &str, value: V) -> Self {
        self.push_cmp(Joiner::Or, column, Op::Eq, value)
    }

    /// Filter `OR column != value`.
    pub fn or_where_ne<V: Into<Value>>(self, column: &str, value: V) -> Self {
        self.push_cmp(Joiner::Or, column, Op::Ne, value)
    }

    /// Filter `OR column LIKE pattern`.
    pub fn or_where_like<V: Into<Value>>(self, column: &str, pattern: V) -> Self {
        self.push_cmp(Joiner::Or, column, Op::Like, pattern)
    }

    /// Filter `OR column > value`.
    pub fn or_where_gt<V: Into<Value>>(self, column: &str, value: V) -> Self {
        self.push_cmp(Joiner::Or, column, Op::Gt, value)
    }

    /// Filter `OR column >= value`.
    pub fn or_where_gte<V: Into<Value>>(self, column: &str, value: V) -> Self {
        self.push_cmp(Joiner::Or, column, Op::Gte, value)
    }

    /// Filter `OR column < value`.
    pub fn or_where_lt<V: Into<Value>>(self, column: &str, value: V) -> Self {
        self.push_cmp(Joiner::Or, column, Op::Lt, value)
    }

    /// Filter `OR column <= value`.
    pub fn or_where_lte<V: Into<Value>>(self, column: &str, value: V) -> Self {
        self.push_cmp(Joiner::Or, column, Op::Lte, value)
    }

    /// Filter `OR column IS NULL`.
    pub fn or_where_null(mut self, column: &str) -> Self {
        match Ident::parse(column, &[]) {
            Ok(ident) => self.conds.push((Joiner::Or, Cond::Null(ident, false))),
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Filter `OR column IS NOT NULL`.
    pub fn or_where_not_null(mut self, column: &str) -> Self {
        match Ident::parse(column, &[]) {
            Ok(ident) => self.conds.push((Joiner::Or, Cond::Null(ident, true))),
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Tambahkan pencarian banyak kolom & relasi aman wildcard lewat [`crate::search::Search`].
    /// Bila kata kunci kosong, builder dikembalikan apa adanya tanpa menambah kondisi.
    pub fn where_search(mut self, search: crate::search::Search) -> Self {
        let qualify = if self.joins.is_empty() {
            None
        } else {
            Some(self.base_ref())
        };
        match search.compile(self.tx.kind(), qualify) {
            Ok(Some(cond)) => {
                self.conds.push((Joiner::And, cond));
            }
            Ok(None) => {}
            Err(err) => {
                self.record_error(err);
            }
        }
        self
    }

    /// Escape hatch statis `AND (<raw_sql>)` dengan parameter bind terpisah (`?`).
    pub fn where_raw(
        mut self,
        raw_sql: &'static str,
        binds: impl IntoIterator<Item = Value>,
    ) -> Self {
        self.conds.push((
            Joiner::And,
            Cond::Raw(raw_sql.to_string(), binds.into_iter().collect()),
        ));
        self
    }

    /// Escape hatch statis `OR (<raw_sql>)` dengan parameter bind terpisah (`?`).
    pub fn or_where_raw(
        mut self,
        raw_sql: &'static str,
        binds: impl IntoIterator<Item = Value>,
    ) -> Self {
        self.conds.push((
            Joiner::Or,
            Cond::Raw(raw_sql.to_string(), binds.into_iter().collect()),
        ));
        self
    }

    /// Filter berdasarkan tanggal (tanpa komponen waktu) lintas dialek (`DATE(...)` / `CAST(... AS DATE)`).
    pub fn where_date(mut self, column: &str, date: impl std::fmt::Display) -> Self {
        match Ident::parse(column, &[]) {
            Ok(ident) => self
                .conds
                .push((Joiner::And, Cond::DateEq(ident, Value::Text(date.to_string())))),
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Filter OR berdasarkan tanggal (tanpa komponen waktu) lintas dialek.
    pub fn or_where_date(mut self, column: &str, date: impl std::fmt::Display) -> Self {
        match Ident::parse(column, &[]) {
            Ok(ident) => self
                .conds
                .push((Joiner::Or, Cond::DateEq(ident, Value::Text(date.to_string())))),
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Filter tanggal inklusif mulai dari `date` (`col >= 'YYYY-MM-DD 00:00:00'`, SARGable / index-friendly).
    pub fn where_date_gte(mut self, column: &str, date: impl std::fmt::Display) -> Self {
        let bound = match crate::cond::date_start_bound(&date.to_string()) {
            Ok(b) => b,
            Err(e) => {
                self.record_error(e);
                return self;
            }
        };
        match Ident::parse(column, &[]) {
            Ok(ident) => self.conds.push((
                Joiner::And,
                Cond::Cmp(ident, crate::cond::Op::Gte, Value::Text(bound)),
            )),
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Filter tanggal inklusif sampai akhir hari `date` menggunakan *half-open interval*
    /// (`col < 'next_day 00:00:00'`, SARGable / aman untuk `DATE` & `DATETIME` / `DATETIME2`).
    pub fn where_date_lte(mut self, column: &str, date: impl std::fmt::Display) -> Self {
        let bound = match crate::cond::date_next_day_bound(&date.to_string()) {
            Ok(b) => b,
            Err(e) => {
                self.record_error(e);
                return self;
            }
        };
        match Ident::parse(column, &[]) {
            Ok(ident) => self.conds.push((
                Joiner::And,
                Cond::Cmp(ident, crate::cond::Op::Lt, Value::Text(bound)),
            )),
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Filter rentang tanggal inklusif `[start, end]` menggunakan *half-open interval*
    /// (`col >= 'start 00:00:00' AND col < 'end_next_day 00:00:00'`).
    pub fn where_date_between(
        mut self,
        column: &str,
        start: impl std::fmt::Display,
        end: impl std::fmt::Display,
    ) -> Self {
        let start_bound = match crate::cond::date_start_bound(&start.to_string()) {
            Ok(b) => b,
            Err(e) => {
                self.record_error(e);
                return self;
            }
        };
        let end_bound = match crate::cond::date_next_day_bound(&end.to_string()) {
            Ok(b) => b,
            Err(e) => {
                self.record_error(e);
                return self;
            }
        };
        match Ident::parse(column, &[]) {
            Ok(ident) => {
                self.conds.push((
                    Joiner::And,
                    Cond::Cmp(ident.clone(), crate::cond::Op::Gte, Value::Text(start_bound)),
                ));
                self.conds.push((
                    Joiner::And,
                    Cond::Cmp(ident, crate::cond::Op::Lt, Value::Text(end_bound)),
                ));
            }
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Pencarian `LIKE` lintas banyak kolom dalam satu grup `OR`: `(col_a LIKE ? OR col_b LIKE ?)`.
    /// No-op aman jika `columns` kosong.
    pub fn where_any_like<V: Into<Value>>(mut self, columns: &[&str], pattern: V) -> Self {
        if columns.is_empty() {
            return self;
        }
        let val = pattern.into();
        let mut group = Vec::with_capacity(columns.len());
        for (idx, col) in columns.iter().enumerate() {
            match Ident::parse(col, &[]) {
                Ok(ident) => {
                    let joiner = if idx == 0 { Joiner::And } else { Joiner::Or };
                    group.push((joiner, Cond::Cmp(ident, crate::cond::Op::Like, val.clone())));
                }
                Err(e) => {
                    self.record_error(e);
                    return self;
                }
            }
        }
        self.conds.push((Joiner::And, Cond::Group(group)));
        self
    }

    /// Filter berdasarkan tahun dari kolom tanggal lintas dialek (`YEAR(...)` / `EXTRACT(YEAR FROM ...)` / `strftime('%Y', ...)`).
    pub fn where_year(mut self, column: &str, year: i32) -> Self {
        match Ident::parse(column, &[]) {
            Ok(ident) => self.conds.push((Joiner::And, Cond::YearEq(ident, year))),
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Filter OR berdasarkan tahun dari kolom tanggal lintas dialek.
    pub fn or_where_year(mut self, column: &str, year: i32) -> Self {
        match Ident::parse(column, &[]) {
            Ok(ident) => self.conds.push((Joiner::Or, Cond::YearEq(ident, year))),
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Filter berdasarkan bulan (`1..=12`) dari kolom tanggal lintas dialek.
    pub fn where_month(mut self, column: &str, month: u32) -> Self {
        match Ident::parse(column, &[]) {
            Ok(ident) => self.conds.push((Joiner::And, Cond::MonthEq(ident, month))),
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Filter OR berdasarkan bulan (`1..=12`) dari kolom tanggal lintas dialek.
    pub fn or_where_month(mut self, column: &str, month: u32) -> Self {
        match Ident::parse(column, &[]) {
            Ok(ident) => self.conds.push((Joiner::Or, Cond::MonthEq(ident, month))),
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Terapkan filter kondisional jika `condition == true`.
    pub fn when<F>(self, condition: bool, callback: F) -> Self
    where
        F: FnOnce(Self) -> Self,
    {
        if condition { callback(self) } else { self }
    }

    /// Terapkan filter kondisional jika `opt` adalah `Some(v)`.
    pub fn when_some<V, F>(self, opt: Option<V>, callback: F) -> Self
    where
        F: FnOnce(Self, V) -> Self,
    {
        match opt {
            Some(v) => callback(self, v),
            None => self,
        }
    }

    fn compile_where(&self, include_soft_deletes: bool) -> Compiled {
        let qualify = if self.joins.is_empty() {
            None
        } else {
            Some(self.base_ref())
        };
        let soft_delete = if !include_soft_deletes || !self.has_soft_deletes {
            None
        } else if self.only_trashed {
            Some((qualify.unwrap_or(""), true))
        } else if self.with_trashed {
            None
        } else {
            Some((qualify.unwrap_or(""), false))
        };
        compile_conditions_with_base(&self.conds, soft_delete, qualify, self.tx.kind())
    }

    /// Bangun query SELECT lengkap beserta bind values (`SELECT` -> `JOIN` -> `WHERE` -> `ORDER BY`).
    fn compile_select_checked(&self) -> Result<Compiled, String> {
        if let Some(ref msg) = self.validation_error {
            return Err(msg.clone());
        }
        let dialect = self.tx.kind();
        let has_joins = !self.joins.is_empty();
        let base_ref = self.base_ref();
        let alias_map = self.alias_map();
        let qualify = if has_joins { Some(base_ref) } else { None };
        let mut binds = Vec::new();

        // 1. SELECT (termasuk validasi alias & dialek pada select / select_expr)
        let select_clause = if !self.select_exprs.is_empty() {
            let mut cols = Vec::with_capacity(self.select_exprs.len());
            for (expr, alias) in &self.select_exprs {
                let (expr_sql, expr_binds) =
                    expr.compile(dialect, &alias_map, qualify, alias.is_none())?;
                binds.extend(expr_binds);
                if let Some(a) = alias {
                    cols.push(format!("{} AS {}", expr_sql, a));
                } else {
                    cols.push(expr_sql);
                }
            }
            cols.join(", ")
        } else if has_joins && self.select == "*" {
            format!("{}.*", base_ref)
        } else {
            if self.select != "*" && !alias_map.is_empty() {
                for raw_item in self.select.split(',') {
                    let trimmed = raw_item.trim();
                    if trimmed.is_empty() || trimmed.contains('(') {
                        continue;
                    }
                    let col_part = trimmed
                        .split_once(" AS ")
                        .or_else(|| trimmed.split_once(" as "))
                        .map(|(l, _)| l.trim())
                        .unwrap_or(trimmed);
                    if let Ok(ident) = crate::ident::Ident::parse(col_part, true) {
                        ident.validate_for_dialect(dialect)?;
                        ident.check_alias_consistency(&alias_map)?;
                    }
                }
            }
            self.select.clone()
        };

        let use_mssql_top =
            dialect == DatabaseKind::Mssql && self.limit.is_some() && self.offset.is_none();
        let mut sql = if use_mssql_top {
            format!(
                "SELECT TOP ({}) {} FROM {}",
                self.limit.unwrap_or(0),
                select_clause,
                self.build_from_clause()
            )
        } else {
            format!("SELECT {} FROM {}", select_clause, self.build_from_clause())
        };

        // 2. JOIN
        if has_joins {
            let compiled_joins = build_joins_checked(&self.joins, &alias_map, dialect)?;
            sql.push(' ');
            sql.push_str(&compiled_joins.sql);
            binds.extend(compiled_joins.binds);
        }

        // 3. WHERE
        let compiled_where = self.compile_where(true);
        binds.extend(compiled_where.binds);
        if !compiled_where.sql.is_empty() {
            sql.push_str(" WHERE ");
            sql.push_str(&compiled_where.sql);
        }

        // 4. ORDER BY
        let mut order_parts = Vec::with_capacity(self.order_exprs.len());
        for (expr, dir) in &self.order_exprs {
            let (ord_sql, ord_binds) = expr.compile(dialect, &alias_map, qualify, false)?;
            binds.extend(ord_binds);
            order_parts.push(format!("{} {}", ord_sql, dir));
        }
        if !order_parts.is_empty() {
            sql.push_str(&format!(" ORDER BY {}", order_parts.join(", ")));
        }

        if dialect == DatabaseKind::Mssql {
            if !use_mssql_top && (self.limit.is_some() || self.offset.is_some()) {
                if order_parts.is_empty() {
                    sql.push_str(" ORDER BY (SELECT NULL)");
                }
                let off = self.offset.unwrap_or(0);
                sql.push_str(&format!(" OFFSET {} ROWS", off));
                if let Some(lim) = self.limit {
                    sql.push_str(&format!(" FETCH NEXT {} ROWS ONLY", lim));
                }
            }
        } else {
            if let Some(lim) = self.limit {
                sql.push_str(&format!(" LIMIT {}", lim));
            }
            if let Some(off) = self.offset {
                sql.push_str(&format!(" OFFSET {}", off));
            }
        }

        Ok(Compiled {
            sql: self.tx.prepare_sql(&sql),
            binds,
        })
    }

    /// Debugging: mengembalikan SQL final (error jika ada `Expr::Invalid` / pelanggaran alias atau dialek).
    pub fn to_sql(&self) -> Result<String, sqlx::Error> {
        self.compile_select_checked()
            .map(|c| c.sql)
            .map_err(sqlx::Error::Protocol)
    }

    /// Debugging: mengembalikan SQL final dan daftar bind values berurutan.
    pub fn to_sql_with_bindings(&self) -> Result<(String, Vec<Value>), sqlx::Error> {
        self.compile_select_checked()
            .map(|c| (c.sql, c.binds))
            .map_err(sqlx::Error::Protocol)
    }

    /// Ambil semua baris data sebagai `Vec<Row>`.
    pub async fn get(&self) -> Result<Vec<Row>, sqlx::Error> {
        let compiled = self
            .compile_select_checked()
            .map_err(sqlx::Error::Protocol)?;
        let mut lock = self.tx.inner.lock().await;
        match &mut *lock {
            #[cfg(feature = "sqlite")]
            TxInner::Sqlite(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                tx_fetch_rows_native(tx, &compiled.sql, &compiled.binds).await
            }
            #[cfg(feature = "postgres")]
            TxInner::Postgres(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                tx_fetch_rows_native(tx, &compiled.sql, &compiled.binds).await
            }
            #[cfg(feature = "mysql")]
            TxInner::MySql(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                tx_fetch_rows_native(tx, &compiled.sql, &compiled.binds).await
            }
            #[cfg(feature = "any-fallback")]
            TxInner::Sqlx(opt) => {
                if let Some(tx) = opt.as_mut() {
                    let rows = sqlx::query_with(&compiled.sql, values_to_any_args(&compiled.binds))
                        .fetch_all(&mut **tx)
                        .await?;
                    rows.iter()
                        .map(|r| try_any_row_to_json(r).map(Row))
                        .collect()
                } else {
                    Err(sqlx::Error::Configuration("Transaksi sudah ditutup".into()))
                }
            }
            #[cfg(feature = "mssql")]
            TxInner::Mssql(opt) => {
                let conn = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                tx_fetch_rows_mssql(conn, &compiled.sql, &compiled.binds).await
            }
        }
    }

    /// Ambil satu baris data pertama sebagai `Option<Row>`.
    pub async fn first(&self) -> Result<Option<Row>, sqlx::Error> {
        let mut items = self.get().await?;
        if items.is_empty() {
            Ok(None)
        } else {
            Ok(Some(items.remove(0)))
        }
    }

    /// Ambil satu baris data pertama atau kembalikan `sqlx::Error::RowNotFound`.
    pub async fn first_or_fail(&self) -> Result<Row, sqlx::Error> {
        self.first().await?.ok_or(sqlx::Error::RowNotFound)
    }

    /// Ambil satu baris data pertama dan konversi ke struct `T` melalui `serde`.
    pub async fn first_as<T: serde::de::DeserializeOwned>(&self) -> Result<Option<T>, sqlx::Error> {
        match self.first().await? {
            Some(row) => row.cast::<T>().map(Some),
            None => Ok(None),
        }
    }

    /// Ambil semua baris data dan konversi ke `Vec<T>` melalui `serde`.
    pub async fn get_as<T: serde::de::DeserializeOwned>(&self) -> Result<Vec<T>, sqlx::Error> {
        self.get().await?.into_iter().map(Row::cast::<T>).collect()
    }

    /// Ambil satu nilai string dari baris pertama pada kolom tertentu (`None` jika tidak ada baris atau `NULL`).
    pub async fn value_string(&self, col: &str) -> Result<Option<String>, sqlx::Error> {
        match self.first().await? {
            Some(row) => {
                if matches!(row.0.get(col), Some(serde_json::Value::Null)) {
                    Ok(None)
                } else {
                    row.string(col).map(Some)
                }
            }
            None => Ok(None),
        }
    }

    /// Ambil satu nilai `i64` dari baris pertama pada kolom tertentu (`None` jika tidak ada baris atau `NULL`).
    pub async fn value_int(&self, col: &str) -> Result<Option<i64>, sqlx::Error> {
        match self.first().await? {
            Some(row) => {
                if matches!(row.0.get(col), Some(serde_json::Value::Null)) {
                    Ok(None)
                } else {
                    row.int(col).map(Some)
                }
            }
            None => Ok(None),
        }
    }

    /// Ambil satu nilai `f64` dari baris pertama pada kolom tertentu (`None` jika tidak ada baris atau `NULL`).
    pub async fn value_float(&self, col: &str) -> Result<Option<f64>, sqlx::Error> {
        match self.first().await? {
            Some(row) => {
                if matches!(row.0.get(col), Some(serde_json::Value::Null)) {
                    Ok(None)
                } else {
                    row.float(col).map(Some)
                }
            }
            None => Ok(None),
        }
    }

    /// Ambil seluruh nilai non-NULL dari satu kolom sebagai `Vec<String>`.
    pub async fn pluck_string(&self, col: &str) -> Result<Vec<String>, sqlx::Error> {
        let rows = self.get().await?;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            if !matches!(row.0.get(col), Some(serde_json::Value::Null)) {
                out.push(row.string(col)?);
            }
        }
        Ok(out)
    }

    /// Ambil seluruh nilai non-NULL dari satu kolom sebagai `Vec<i64>`.
    pub async fn pluck_int(&self, col: &str) -> Result<Vec<i64>, sqlx::Error> {
        let rows = self.get().await?;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            if !matches!(row.0.get(col), Some(serde_json::Value::Null)) {
                out.push(row.int(col)?);
            }
        }
        Ok(out)
    }

    /// Periksa apakah terdapat minimal satu baris yang cocok.
    pub async fn exists(&self) -> Result<bool, sqlx::Error> {
        Ok(self.count().await? > 0)
    }

    /// Hitung jumlah baris data yang cocok dengan kriteria filter
    pub async fn count(&self) -> Result<i64, sqlx::Error> {
        self.count_expr("COUNT(*)").await
    }

    /// Hitung jumlah baris unik berdasarkan kolom tertentu (`COUNT(DISTINCT col)`).
    pub async fn count_distinct(&self, column: &str) -> Result<i64, sqlx::Error> {
        Ident::parse(column, &[]).map_err(sqlx::Error::Protocol)?;
        let col = if !self.joins.is_empty() && !column.contains('.') {
            format!("{}.{}", self.base_ref(), column.trim())
        } else {
            column.trim().to_string()
        };
        let expr = format!("COUNT(DISTINCT {})", col);
        self.count_expr(&expr).await
    }

    async fn count_expr(&self, count_expr: &str) -> Result<i64, sqlx::Error> {
        self.check_valid()?;
        let mut binds = Vec::new();
        let joins_clause = if self.joins.is_empty() {
            String::new()
        } else {
            let compiled_joins =
                build_joins_checked(&self.joins, &self.alias_map(), self.tx.kind())
                    .map_err(sqlx::Error::Protocol)?;
            binds.extend(compiled_joins.binds);
            format!(" {}", compiled_joins.sql)
        };
        let compiled_where = self.compile_where(true);
        binds.extend(compiled_where.binds);
        let where_clause = if compiled_where.sql.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", compiled_where.sql)
        };
        let raw_sql = format!(
            "SELECT {} as count FROM {}{}{}",
            count_expr,
            self.build_from_clause(),
            joins_clause,
            where_clause
        );
        let sql = self.tx.prepare_sql(&raw_sql);
        let mut lock = self.tx.inner.lock().await;
        match &mut *lock {
            #[cfg(feature = "sqlite")]
            TxInner::Sqlite(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                tx_fetch_count_native(tx, &sql, &binds).await
            }
            #[cfg(feature = "postgres")]
            TxInner::Postgres(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                tx_fetch_count_native(tx, &sql, &binds).await
            }
            #[cfg(feature = "mysql")]
            TxInner::MySql(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                tx_fetch_count_native(tx, &sql, &binds).await
            }
            #[cfg(feature = "any-fallback")]
            TxInner::Sqlx(opt) => {
                if let Some(tx) = opt.as_mut() {
                    let row = sqlx::query_with(&sql, values_to_any_args(&binds))
                        .fetch_one(&mut **tx)
                        .await?;
                    let count: i64 = row.try_get(0)?;
                    Ok(count)
                } else {
                    Err(sqlx::Error::Configuration("Transaksi sudah ditutup".into()))
                }
            }
            #[cfg(feature = "mssql")]
            TxInner::Mssql(opt) => {
                let conn = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                tx_fetch_count_mssql(conn, &sql, &binds).await
            }
        }
    }

    /// Kurangkan nilai kolom secara atomik di database.
    pub async fn decrement(&self, column: &str, amount: i64) -> Result<u64, sqlx::Error> {
        self.check_valid()?;
        self.reject_join_mutation("decrement")?;
        let compiled_where = self.compile_where(true);
        let where_clause = if compiled_where.sql.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", compiled_where.sql)
        };
        let raw_sql = format!(
            "UPDATE {} SET {} = {} - ?{}",
            self.table, column, column, where_clause
        );
        let sql = self.tx.prepare_sql(&raw_sql);
        let mut all_binds = Vec::with_capacity(1 + compiled_where.binds.len());
        all_binds.push(Value::Int(amount));
        all_binds.extend(compiled_where.binds);

        let mut lock = self.tx.inner.lock().await;
        match &mut *lock {
            #[cfg(feature = "sqlite")]
            TxInner::Sqlite(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                tx_execute_values_native(tx, &sql, &all_binds).await
            }
            #[cfg(feature = "postgres")]
            TxInner::Postgres(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                tx_execute_values_native(tx, &sql, &all_binds).await
            }
            #[cfg(feature = "mysql")]
            TxInner::MySql(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                tx_execute_values_native(tx, &sql, &all_binds).await
            }
            #[cfg(feature = "any-fallback")]
            TxInner::Sqlx(opt) => {
                if let Some(tx) = opt.as_mut() {
                    let res = sqlx::query_with(&sql, values_to_any_args(&all_binds))
                        .execute(&mut **tx)
                        .await?;
                    Ok(res.rows_affected())
                } else {
                    Err(sqlx::Error::Configuration("Transaksi sudah ditutup".into()))
                }
            }
            #[cfg(feature = "mssql")]
            TxInner::Mssql(opt) => {
                let conn = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                tx_execute_values_mssql(conn, &sql, &all_binds).await
            }
        }
    }

    /// Tambahkan nilai kolom secara atomik di database.
    pub async fn increment(&self, column: &str, amount: i64) -> Result<u64, sqlx::Error> {
        self.check_valid()?;
        self.reject_join_mutation("increment")?;
        let compiled_where = self.compile_where(true);
        let where_clause = if compiled_where.sql.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", compiled_where.sql)
        };
        let raw_sql = format!(
            "UPDATE {} SET {} = {} + ?{}",
            self.table, column, column, where_clause
        );
        let sql = self.tx.prepare_sql(&raw_sql);
        let mut all_binds = Vec::with_capacity(1 + compiled_where.binds.len());
        all_binds.push(Value::Int(amount));
        all_binds.extend(compiled_where.binds);

        let mut lock = self.tx.inner.lock().await;
        match &mut *lock {
            #[cfg(feature = "sqlite")]
            TxInner::Sqlite(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                tx_execute_values_native(tx, &sql, &all_binds).await
            }
            #[cfg(feature = "postgres")]
            TxInner::Postgres(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                tx_execute_values_native(tx, &sql, &all_binds).await
            }
            #[cfg(feature = "mysql")]
            TxInner::MySql(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                tx_execute_values_native(tx, &sql, &all_binds).await
            }
            #[cfg(feature = "any-fallback")]
            TxInner::Sqlx(opt) => {
                if let Some(tx) = opt.as_mut() {
                    let res = sqlx::query_with(&sql, values_to_any_args(&all_binds))
                        .execute(&mut **tx)
                        .await?;
                    Ok(res.rows_affected())
                } else {
                    Err(sqlx::Error::Configuration("Transaksi sudah ditutup".into()))
                }
            }
            #[cfg(feature = "mssql")]
            TxInner::Mssql(opt) => {
                let conn = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                tx_execute_values_mssql(conn, &sql, &all_binds).await
            }
        }
    }

    /// Insert baris baru ke tabel.
    pub async fn insert<K, V>(
        &self,
        values: impl IntoIterator<Item = (K, V)>,
    ) -> Result<u64, sqlx::Error>
    where
        K: AsRef<str>,
        V: ToString,
    {
        let pairs: Vec<(String, String)> = values
            .into_iter()
            .map(|(k, v)| (k.as_ref().to_string(), v.to_string()))
            .collect();

        if pairs.is_empty() {
            return Ok(0);
        }

        let cols: Vec<String> = pairs.iter().map(|(k, _)| k.clone()).collect();
        let placeholders: Vec<&str> = pairs.iter().map(|_| "?").collect();

        let raw_sql = format!(
            "INSERT INTO {} ({}) VALUES ({})",
            self.table,
            cols.join(", "),
            placeholders.join(", ")
        );
        let sql = self.tx.prepare_sql(&raw_sql);

        let mut lock = self.tx.inner.lock().await;
        let insert_binds: Vec<Value> = pairs
            .iter()
            .map(|(_, v)| string_to_value(v.clone()))
            .collect();
        match &mut *lock {
            #[cfg(feature = "sqlite")]
            TxInner::Sqlite(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                tx_execute_values_native(tx, &sql, &insert_binds).await
            }
            #[cfg(feature = "postgres")]
            TxInner::Postgres(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                tx_execute_values_native(tx, &sql, &insert_binds).await
            }
            #[cfg(feature = "mysql")]
            TxInner::MySql(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                tx_execute_values_native(tx, &sql, &insert_binds).await
            }
            #[cfg(feature = "any-fallback")]
            TxInner::Sqlx(opt) => {
                if let Some(tx) = opt.as_mut() {
                    let mut q = sqlx::query(&sql);
                    for (_, val) in &pairs {
                        if let Ok(num) = val.parse::<i64>() {
                            q = q.bind(num);
                        } else if let Ok(flt) = val.parse::<f64>() {
                            q = q.bind(flt);
                        } else {
                            q = q.bind(val);
                        }
                    }
                    let res = q.execute(&mut **tx).await?;
                    Ok(res.rows_affected())
                } else {
                    Err(sqlx::Error::Configuration("Transaksi sudah ditutup".into()))
                }
            }
            #[cfg(feature = "mssql")]
            TxInner::Mssql(opt) => {
                let conn = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                tx_execute_values_mssql(conn, &sql, &insert_binds).await
            }
        }
    }

    /// Batch-insert banyak baris sekaligus menjadi satu `INSERT INTO ... VALUES (...), (...), (...)`
    /// dalam satu round-trip jaringan di dalam transaksi ACID (otomatis di-chunk agar aman dari batas parameter DB).
    pub async fn insert_batch<R, K, V>(&self, rows: R) -> Result<u64, sqlx::Error>
    where
        R: IntoIterator,
        R::Item: IntoIterator<Item = (K, V)>,
        K: AsRef<str>,
        V: ToString,
    {
        let parsed_rows: Vec<Vec<(String, String)>> = rows
            .into_iter()
            .map(|r| {
                r.into_iter()
                    .map(|(k, v)| (k.as_ref().to_string(), v.to_string()))
                    .collect::<Vec<_>>()
            })
            .filter(|r| !r.is_empty())
            .collect();

        if parsed_rows.is_empty() {
            return Ok(0);
        }

        let cols: Vec<String> = parsed_rows[0].iter().map(|(k, _)| k.clone()).collect();
        let col_count = cols.len().max(1);
        let row_placeholder = format!("({})", vec!["?"; col_count].join(", "));
        let max_rows_per_chunk = (900 / col_count).clamp(1, 500);
        let cols_joined = cols.join(", ");

        let mut total_affected = 0u64;

        for chunk in parsed_rows.chunks(max_rows_per_chunk) {
            let values_clause = vec![row_placeholder.as_str(); chunk.len()].join(", ");
            let raw_sql = format!(
                "INSERT INTO {} ({}) VALUES {}",
                self.table, cols_joined, values_clause
            );
            let sql = self.tx.prepare_sql(&raw_sql);

            let mut lock = self.tx.inner.lock().await;
            let batch_binds: Vec<Value> = chunk
                .iter()
                .flat_map(|row| row.iter().map(|(_, v)| string_to_value(v.clone())))
                .collect();
            match &mut *lock {
                #[cfg(feature = "sqlite")]
                TxInner::Sqlite(opt) => {
                    let tx = opt.as_mut().ok_or_else(|| {
                        sqlx::Error::Configuration("Transaksi sudah ditutup".into())
                    })?;
                    total_affected += tx_execute_values_native(tx, &sql, &batch_binds).await?;
                }
                #[cfg(feature = "postgres")]
                TxInner::Postgres(opt) => {
                    let tx = opt.as_mut().ok_or_else(|| {
                        sqlx::Error::Configuration("Transaksi sudah ditutup".into())
                    })?;
                    total_affected += tx_execute_values_native(tx, &sql, &batch_binds).await?;
                }
                #[cfg(feature = "mysql")]
                TxInner::MySql(opt) => {
                    let tx = opt.as_mut().ok_or_else(|| {
                        sqlx::Error::Configuration("Transaksi sudah ditutup".into())
                    })?;
                    total_affected += tx_execute_values_native(tx, &sql, &batch_binds).await?;
                }
                #[cfg(feature = "any-fallback")]
                TxInner::Sqlx(opt) => {
                    if let Some(tx) = opt.as_mut() {
                        let mut q = sqlx::query(&sql);
                        for row in chunk {
                            for (_, val) in row {
                                if let Ok(num) = val.parse::<i64>() {
                                    q = q.bind(num);
                                } else if let Ok(flt) = val.parse::<f64>() {
                                    q = q.bind(flt);
                                } else {
                                    q = q.bind(val);
                                }
                            }
                        }
                        let res = q.execute(&mut **tx).await?;
                        total_affected += res.rows_affected();
                    } else {
                        return Err(sqlx::Error::Configuration("Transaksi sudah ditutup".into()));
                    }
                }
                #[cfg(feature = "mssql")]
                TxInner::Mssql(opt) => {
                    if let Some(conn) = opt.as_mut() {
                        let mut q = tiberius::Query::new(&sql);
                        for row in chunk {
                            for (_, val) in row {
                                if let Ok(num) = val.parse::<i64>() {
                                    q.bind(num);
                                } else if let Ok(flt) = val.parse::<f64>() {
                                    q.bind(flt);
                                } else {
                                    q.bind(val.as_str());
                                }
                            }
                        }
                        let res = q.execute(&mut **conn).await.map_err(|e| {
                            sqlx::Error::Configuration(
                                format!("MSSQL insert_batch error: {}", e).into(),
                            )
                        })?;
                        total_affected += res.rows_affected().iter().sum::<u64>();
                    } else {
                        return Err(sqlx::Error::Configuration(
                            "Transaksi MSSQL sudah ditutup".into(),
                        ));
                    }
                }
            }
        }

        Ok(total_affected)
    }

    /// Update baris pada tabel berdasarkan filter WHERE yang ditentukan.
    pub async fn update<K, V>(
        &self,
        values: impl IntoIterator<Item = (K, V)>,
    ) -> Result<u64, sqlx::Error>
    where
        K: AsRef<str>,
        V: ToString,
    {
        self.check_valid()?;
        self.reject_join_mutation("update")?;
        let pairs: Vec<(String, String)> = values
            .into_iter()
            .map(|(k, v)| (k.as_ref().to_string(), v.to_string()))
            .collect();

        if pairs.is_empty() {
            return Ok(0);
        }

        let set_clause: Vec<String> = pairs.iter().map(|(k, _)| format!("{} = ?", k)).collect();
        let compiled_where = self.compile_where(true);
        let where_clause = if compiled_where.sql.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", compiled_where.sql)
        };

        let raw_sql = format!(
            "UPDATE {} SET {}{}",
            self.table,
            set_clause.join(", "),
            where_clause
        );
        let sql = self.tx.prepare_sql(&raw_sql);
        let mut all_binds: Vec<Value> = pairs
            .iter()
            .map(|(_, val)| string_to_value(val.clone()))
            .collect();
        all_binds.extend(compiled_where.binds);

        let mut lock = self.tx.inner.lock().await;
        match &mut *lock {
            #[cfg(feature = "sqlite")]
            TxInner::Sqlite(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                tx_execute_values_native(tx, &sql, &all_binds).await
            }
            #[cfg(feature = "postgres")]
            TxInner::Postgres(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                tx_execute_values_native(tx, &sql, &all_binds).await
            }
            #[cfg(feature = "mysql")]
            TxInner::MySql(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                tx_execute_values_native(tx, &sql, &all_binds).await
            }
            #[cfg(feature = "any-fallback")]
            TxInner::Sqlx(opt) => {
                if let Some(tx) = opt.as_mut() {
                    let res = sqlx::query_with(&sql, values_to_any_args(&all_binds))
                        .execute(&mut **tx)
                        .await?;
                    Ok(res.rows_affected())
                } else {
                    Err(sqlx::Error::Configuration("Transaksi sudah ditutup".into()))
                }
            }
            #[cfg(feature = "mssql")]
            TxInner::Mssql(opt) => {
                let conn = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                tx_execute_values_mssql(conn, &sql, &all_binds).await
            }
        }
    }

    /// Hapus baris dari tabel. Jika `soft_deletes` aktif, set `deleted_at = CURRENT_TIMESTAMP`.
    /// Jika tidak aktif, lakukan penghapusan fisik permanen (`DELETE FROM`).
    pub async fn delete(&self) -> Result<u64, sqlx::Error> {
        self.check_valid()?;
        self.reject_join_mutation("delete")?;
        if self.has_soft_deletes {
            let compiled_where = self.compile_where(true);
            let where_clause = if compiled_where.sql.is_empty() {
                String::new()
            } else {
                format!(" WHERE {}", compiled_where.sql)
            };
            let raw_sql = format!(
                "UPDATE {} SET deleted_at = CURRENT_TIMESTAMP{}",
                self.table, where_clause
            );
            let sql = self.tx.prepare_sql(&raw_sql);

            let mut lock = self.tx.inner.lock().await;
            match &mut *lock {
                #[cfg(feature = "sqlite")]
                TxInner::Sqlite(opt) => {
                    let tx = opt.as_mut().ok_or_else(|| {
                        sqlx::Error::Configuration("Transaksi sudah ditutup".into())
                    })?;
                    tx_execute_values_native(tx, &sql, &compiled_where.binds).await
                }
                #[cfg(feature = "postgres")]
                TxInner::Postgres(opt) => {
                    let tx = opt.as_mut().ok_or_else(|| {
                        sqlx::Error::Configuration("Transaksi sudah ditutup".into())
                    })?;
                    tx_execute_values_native(tx, &sql, &compiled_where.binds).await
                }
                #[cfg(feature = "mysql")]
                TxInner::MySql(opt) => {
                    let tx = opt.as_mut().ok_or_else(|| {
                        sqlx::Error::Configuration("Transaksi sudah ditutup".into())
                    })?;
                    tx_execute_values_native(tx, &sql, &compiled_where.binds).await
                }
                #[cfg(feature = "any-fallback")]
                TxInner::Sqlx(opt) => {
                    if let Some(tx) = opt.as_mut() {
                        let res = sqlx::query_with(&sql, values_to_any_args(&compiled_where.binds))
                            .execute(&mut **tx)
                            .await?;
                        Ok(res.rows_affected())
                    } else {
                        Err(sqlx::Error::Configuration("Transaksi sudah ditutup".into()))
                    }
                }
                #[cfg(feature = "mssql")]
                TxInner::Mssql(opt) => {
                    let conn = opt.as_mut().ok_or_else(|| {
                        sqlx::Error::Configuration("Transaksi sudah ditutup".into())
                    })?;
                    tx_execute_values_mssql(conn, &sql, &compiled_where.binds).await
                }
            }
        } else {
            self.force_delete().await
        }
    }

    /// Pulihkan data yang terhapus sementara (Soft Delete Restore: set `deleted_at = NULL`).
    pub async fn restore(&self) -> Result<u64, sqlx::Error> {
        self.check_valid()?;
        self.reject_join_mutation("restore")?;
        let compiled_where =
            compile_conditions_with_base(&self.conds, Some(("", true)), None, self.tx.kind());
        let where_clause = if compiled_where.sql.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", compiled_where.sql)
        };

        let raw_sql = format!(
            "UPDATE {} SET deleted_at = NULL{}",
            self.table, where_clause
        );
        let sql = self.tx.prepare_sql(&raw_sql);

        let mut lock = self.tx.inner.lock().await;
        match &mut *lock {
            #[cfg(feature = "sqlite")]
            TxInner::Sqlite(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                tx_execute_values_native(tx, &sql, &compiled_where.binds).await
            }
            #[cfg(feature = "postgres")]
            TxInner::Postgres(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                tx_execute_values_native(tx, &sql, &compiled_where.binds).await
            }
            #[cfg(feature = "mysql")]
            TxInner::MySql(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                tx_execute_values_native(tx, &sql, &compiled_where.binds).await
            }
            #[cfg(feature = "any-fallback")]
            TxInner::Sqlx(opt) => {
                if let Some(tx) = opt.as_mut() {
                    let res = sqlx::query_with(&sql, values_to_any_args(&compiled_where.binds))
                        .execute(&mut **tx)
                        .await?;
                    Ok(res.rows_affected())
                } else {
                    Err(sqlx::Error::Configuration("Transaksi sudah ditutup".into()))
                }
            }
            #[cfg(feature = "mssql")]
            TxInner::Mssql(opt) => {
                let conn = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                tx_execute_values_mssql(conn, &sql, &compiled_where.binds).await
            }
        }
    }

    /// Hapus fisik permanen dari database (Hard Delete).
    pub async fn force_delete(&self) -> Result<u64, sqlx::Error> {
        self.check_valid()?;
        self.reject_join_mutation("force_delete")?;
        let compiled_where = self.compile_where(false);
        let where_clause = if compiled_where.sql.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", compiled_where.sql)
        };

        let raw_sql = format!("DELETE FROM {}{}", self.table, where_clause);
        let sql = self.tx.prepare_sql(&raw_sql);

        let mut lock = self.tx.inner.lock().await;
        match &mut *lock {
            #[cfg(feature = "sqlite")]
            TxInner::Sqlite(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                tx_execute_values_native(tx, &sql, &compiled_where.binds).await
            }
            #[cfg(feature = "postgres")]
            TxInner::Postgres(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                tx_execute_values_native(tx, &sql, &compiled_where.binds).await
            }
            #[cfg(feature = "mysql")]
            TxInner::MySql(opt) => {
                let tx = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                tx_execute_values_native(tx, &sql, &compiled_where.binds).await
            }
            #[cfg(feature = "any-fallback")]
            TxInner::Sqlx(opt) => {
                if let Some(tx) = opt.as_mut() {
                    let res = sqlx::query_with(&sql, values_to_any_args(&compiled_where.binds))
                        .execute(&mut **tx)
                        .await?;
                    Ok(res.rows_affected())
                } else {
                    Err(sqlx::Error::Configuration("Transaksi sudah ditutup".into()))
                }
            }
            #[cfg(feature = "mssql")]
            TxInner::Mssql(opt) => {
                let conn = opt
                    .as_mut()
                    .ok_or_else(|| sqlx::Error::Configuration("Transaksi sudah ditutup".into()))?;
                tx_execute_values_mssql(conn, &sql, &compiled_where.binds).await
            }
        }
    }
}

/// Sumber koneksi database: dapat berupa Pool koneksi atau Transaksi aktif.
#[derive(Clone)]
pub enum DbSource<'a> {
    Pool(&'a DatabasePool),
    Tx(&'a Transaction),
}

impl<'a> From<&'a DatabasePool> for DbSource<'a> {
    fn from(pool: &'a DatabasePool) -> Self {
        DbSource::Pool(pool)
    }
}

impl<'a> From<&'a Transaction> for DbSource<'a> {
    fn from(tx: &'a Transaction) -> Self {
        DbSource::Tx(tx)
    }
}

impl<'a> DbSource<'a> {
    pub fn kind(&self) -> DatabaseKind {
        match self {
            DbSource::Pool(p) => p.kind,
            DbSource::Tx(t) => t.kind(),
        }
    }

    pub fn prepare_sql(&self, sql: &str) -> String {
        match self {
            DbSource::Pool(p) => p.prepare_sql(sql),
            DbSource::Tx(t) => t.prepare_sql(sql),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn issue25_mssql_table_limit_emits_top_and_preserves_string_binds() {
        let pool = DatabasePool::connect("sqlite::memory:").await.unwrap();
        let mut tx = pool.begin().await.unwrap();
        tx.kind = DatabaseKind::Mssql;

        let (sql_top, _) = TableQueryBuilder::new(tx.clone(), "dbo.ap_spj_header as h")
            .limit(100)
            .to_sql_with_bindings()
            .unwrap();
        assert!(
            sql_top.starts_with("SELECT TOP (100) "),
            "expected SELECT TOP (100), got: {sql_top}"
        );
        assert!(
            !sql_top.contains(" LIMIT "),
            "MSSQL SQL must not contain LIMIT: {sql_top}"
        );

        let (sql_page, _) = TableQueryBuilder::new(tx.clone(), "dbo.ap_spj_header as h")
            .limit(50)
            .offset(10)
            .to_sql_with_bindings()
            .unwrap();
        assert!(
            sql_page.contains("ORDER BY (SELECT NULL) OFFSET 10 ROWS FETCH NEXT 50 ROWS ONLY"),
            "unexpected MSSQL offset/fetch SQL: {sql_page}"
        );

        let (sql_where, binds) = TableQueryBuilder::new(tx, "dbo.users")
            .where_eq("username", "123456")
            .where_eq("id", 42i64)
            .to_sql_with_bindings()
            .unwrap();
        let upper_where = sql_where.to_ascii_uppercase();
        assert!(
            upper_where.contains("@P1") && upper_where.contains("@P2"),
            "unexpected where SQL: {sql_where}"
        );
        assert_eq!(
            binds,
            vec![Value::Text("123456".to_string()), Value::Int(42)]
        );
    }
}
