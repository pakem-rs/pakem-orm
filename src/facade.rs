use crate::connection::{DatabaseKind, DatabasePool};
use crate::ident::Ident;
#[cfg(feature = "any-fallback")]
use crate::native::bind_any;
use crate::native::{
    IntoNativeBind, NativeBind, execute_native_mutation, fetch_all_native_rows,
    fetch_optional_bytes_native,
};
use crate::row::Row;
use crate::transaction::Transaction;
#[cfg(feature = "any-fallback")]
use crate::transaction::try_any_row_to_json;
use serde::de::DeserializeOwned;
#[cfg(feature = "any-fallback")]
use sqlx::Row as SqlxRow;
use std::borrow::Cow;
use std::fmt::Write;

/// Konversi argumen bind untuk `DB::raw`, `DB::exec`, dan `DB::proc`.
/// Mendukung `()`, `[T; N]`, `Vec<T>`, dan `&[T]` di mana `T: IntoNativeBind<'a>`.
pub trait IntoRawBinds<'a> {
    fn into_raw_binds(self) -> Vec<NativeBind<'a>>;
}

impl<'a> IntoRawBinds<'a> for () {
    fn into_raw_binds(self) -> Vec<NativeBind<'a>> {
        Vec::new()
    }
}

impl<'a, const N: usize, T: IntoNativeBind<'a>> IntoRawBinds<'a> for [T; N] {
    fn into_raw_binds(self) -> Vec<NativeBind<'a>> {
        self.into_iter()
            .map(IntoNativeBind::into_native_bind)
            .collect()
    }
}

impl<'a, T: IntoNativeBind<'a>> IntoRawBinds<'a> for Vec<T> {
    fn into_raw_binds(self) -> Vec<NativeBind<'a>> {
        self.into_iter()
            .map(IntoNativeBind::into_native_bind)
            .collect()
    }
}

impl<'a, T: IntoNativeBind<'a> + Clone> IntoRawBinds<'a> for &'a [T] {
    fn into_raw_binds(self) -> Vec<NativeBind<'a>> {
        self.iter()
            .cloned()
            .map(IntoNativeBind::into_native_bind)
            .collect()
    }
}

macro_rules! dispatch_native_sql {
    ($pool:expr, $fn_name:ident, $sql:expr, $binds:expr) => {{
        #[cfg(feature = "mysql")]
        if $pool.kind == DatabaseKind::MySql {
            if let Some(mysql) = $pool.mysql() {
                return $fn_name(mysql, $sql, $binds).await;
            }
        }
        #[cfg(feature = "postgres")]
        if $pool.kind == DatabaseKind::Postgres {
            if let Some(pg) = $pool.pg() {
                return $fn_name(pg, $sql, $binds).await;
            }
        }
        #[cfg(feature = "sqlite")]
        if $pool.kind == DatabaseKind::Sqlite {
            if let Some(sqlite) = $pool.sqlite() {
                return $fn_name(sqlite, $sql, $binds).await;
            }
        }
    }};
}

fn count_raw_placeholders(raw_sql: &str) -> usize {
    let bytes = raw_sql.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut count = 0;
    while i < len {
        match bytes[i] {
            b'\'' => {
                i += 1;
                while i < len {
                    if bytes[i] == b'\'' {
                        if i + 1 < len && bytes[i + 1] == b'\'' {
                            i += 2;
                            continue;
                        }
                        i += 1;
                        break;
                    }
                    i += 1;
                }
            }
            b'"' => {
                i += 1;
                while i < len && bytes[i] != b'"' {
                    i += 1;
                }
                if i < len {
                    i += 1;
                }
            }
            b'[' => {
                i += 1;
                while i < len && bytes[i] != b']' {
                    i += 1;
                }
                if i < len {
                    i += 1;
                }
            }
            b'-' if i + 1 < len && bytes[i + 1] == b'-' => {
                i += 2;
                while i < len && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if i + 1 < len && bytes[i + 1] == b'*' => {
                i += 2;
                while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    i += 1;
                }
                i = (i + 2).min(len);
            }
            b'?' => {
                count += 1;
                i += 1;
            }
            _ => i += 1,
        }
    }
    count
}

fn validate_placeholder_binds(raw_sql: &str, binds: &[NativeBind<'_>]) -> Result<(), sqlx::Error> {
    let expected = count_raw_placeholders(raw_sql);
    if expected != binds.len() {
        return Err(sqlx::Error::Protocol(format!(
            "Jumlah placeholder '?' ({expected}) tidak cocok dengan jumlah bind ({}) pada SQL: {raw_sql}",
            binds.len()
        )));
    }
    Ok(())
}

/// Mengganti placeholder `?` menjadi `@P1, @P2, ...` (MSSQL) atau `$1, $2, ...` (Postgres)
/// **hanya di luar** literal string `'...'`, identifier kutip `"..."` / `[...]`,
/// komentar baris `-- ...`, dan komentar blok `/* ... */`.
pub fn compile_raw_placeholders(sql: &str, kind: DatabaseKind) -> String {
    match kind {
        DatabaseKind::Sqlite | DatabaseKind::MySql => return sql.to_string(),
        DatabaseKind::Postgres | DatabaseKind::Mssql => {}
    }

    let mut out = String::with_capacity(sql.len() + 16);
    let bytes = sql.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut param_idx = 0usize;

    while i < len {
        let b = bytes[i];
        match b {
            // Single-quoted string literal ('...' with '' escape)
            b'\'' => {
                let start = i;
                i += 1;
                while i < len {
                    if bytes[i] == b'\'' {
                        i += 1;
                        if i < len && bytes[i] == b'\'' {
                            i += 1;
                        } else {
                            break;
                        }
                    } else {
                        i += 1;
                    }
                }
                out.push_str(&sql[start..i]);
            }
            // Double-quoted identifier ("..." with "" escape)
            b'"' => {
                let start = i;
                i += 1;
                while i < len {
                    if bytes[i] == b'"' {
                        i += 1;
                        if i < len && bytes[i] == b'"' {
                            i += 1;
                        } else {
                            break;
                        }
                    } else {
                        i += 1;
                    }
                }
                out.push_str(&sql[start..i]);
            }
            // Bracketed MSSQL identifier ([...] with ]] escape)
            b'[' => {
                let start = i;
                i += 1;
                while i < len {
                    if bytes[i] == b']' {
                        i += 1;
                        if i < len && bytes[i] == b']' {
                            i += 1;
                        } else {
                            break;
                        }
                    } else {
                        i += 1;
                    }
                }
                out.push_str(&sql[start..i]);
            }
            // Line comment (-- ... \n)
            b'-' if i + 1 < len && bytes[i + 1] == b'-' => {
                let start = i;
                i += 2;
                while i < len && bytes[i] != b'\n' {
                    i += 1;
                }
                out.push_str(&sql[start..i]);
            }
            // Block comment (/* ... */)
            b'/' if i + 1 < len && bytes[i + 1] == b'*' => {
                let start = i;
                i += 2;
                while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    i += 1;
                }
                if i + 1 < len {
                    i += 2;
                } else {
                    i = len;
                }
                out.push_str(&sql[start..i]);
            }
            // Parameter placeholder outside literals & comments
            b'?' => {
                param_idx += 1;
                match kind {
                    DatabaseKind::Postgres => {
                        let _ = write!(out, "${param_idx}");
                    }
                    DatabaseKind::Mssql => {
                        let _ = write!(out, "@P{param_idx}");
                    }
                    DatabaseKind::Sqlite | DatabaseKind::MySql => out.push('?'),
                }
                i += 1;
            }
            _ => {
                let ch_start = i;
                // Advance to next UTF-8 char boundary
                i += 1;
                while i < len && (bytes[i] & 0b1100_0000) == 0b1000_0000 {
                    i += 1;
                }
                out.push_str(&sql[ch_start..i]);
            }
        }
    }

    out
}

/// Builder untuk eksekusi query SQL mentah berparameter (`DB::raw`).
pub struct RawQueryBuilder<'a> {
    pool: &'a DatabasePool,
    sql: Cow<'a, str>,
    binds: Vec<NativeBind<'a>>,
}

impl<'a> RawQueryBuilder<'a> {
    /// Eksekusi query dan kembalikan seluruh baris sebagai `Vec<Row>`.
    pub async fn get(self) -> Result<Vec<Row>, sqlx::Error> {
        let compiled = compile_raw_placeholders(self.sql.as_ref(), self.pool.kind);
        execute_raw_rows(self.pool, &compiled, &self.binds).await
    }

    /// Eksekusi query dan kembalikan baris pertama (`Option<Row>`).
    pub async fn first(self) -> Result<Option<Row>, sqlx::Error> {
        let mut rows = self.get().await?;
        if rows.is_empty() {
            Ok(None)
        } else {
            Ok(Some(rows.swap_remove(0)))
        }
    }

    /// Eksekusi query dan deserialize baris pertama menjadi `T`.
    pub async fn first_as<T: DeserializeOwned>(self) -> Result<Option<T>, sqlx::Error> {
        let Some(row) = self.first().await? else {
            return Ok(None);
        };
        serde_json::from_value::<T>(row.0)
            .map(Some)
            .map_err(|e| sqlx::Error::Decode(Box::new(e)))
    }

    /// Ambil nilai kolom pertama baris pertama sebagai `String`.
    pub async fn value_string(self) -> Result<Option<String>, sqlx::Error> {
        let Some(row) = self.first().await? else {
            return Ok(None);
        };
        let Some(first_val) = row.0.as_object().and_then(|m| m.values().next()) else {
            return Ok(None);
        };
        match first_val {
            serde_json::Value::Null => Ok(None),
            serde_json::Value::String(s) => Ok(Some(s.clone())),
            serde_json::Value::Bool(b) => Ok(Some(b.to_string())),
            serde_json::Value::Number(n) => Ok(Some(n.to_string())),
            other => Ok(Some(other.to_string())),
        }
    }

    /// Ambil nilai kolom pertama baris pertama sebagai `i64`.
    pub async fn value_int(self) -> Result<Option<i64>, sqlx::Error> {
        let Some(row) = self.first().await? else {
            return Ok(None);
        };
        let Some(first_val) = row.0.as_object().and_then(|m| m.values().next()) else {
            return Ok(None);
        };
        match first_val {
            serde_json::Value::Null => Ok(None),
            serde_json::Value::Number(n) => {
                if let Some(i) = n.as_i64() {
                    Ok(Some(i))
                } else if let Some(u) = n.as_u64() {
                    i64::try_from(u)
                        .map(Some)
                        .map_err(|e| sqlx::Error::Decode(Box::new(e)))
                } else {
                    Err(sqlx::Error::Decode(
                        format!("Kolom angka bukan integer: {n}").into(),
                    ))
                }
            }
            serde_json::Value::String(s) => s
                .trim()
                .parse::<i64>()
                .map(Some)
                .map_err(|e| sqlx::Error::Decode(Box::new(e))),
            other => Err(sqlx::Error::Decode(
                format!("Tidak dapat mengonversi nilai ke integer: {other}").into(),
            )),
        }
    }

    /// Ambil nilai kolom pertama baris pertama sebagai `Vec<u8>` (BLOB / VARBINARY / BYTEA).
    pub async fn value_bytes(self) -> Result<Option<Vec<u8>>, sqlx::Error> {
        let compiled = compile_raw_placeholders(self.sql.as_ref(), self.pool.kind);

        #[cfg(feature = "mssql")]
        if self.pool.kind == DatabaseKind::Mssql {
            let mssql_pool = self.pool.mssql().ok_or_else(|| {
                sqlx::Error::Configuration(
                    "MSSQL pool belum terhubung atau fitur mssql tidak aktif".into(),
                )
            })?;
            let mut conn = mssql_pool
                .get()
                .await
                .map_err(|e| sqlx::Error::Protocol(format!("MSSQL pool error: {e}")))?;
            let mut query = tiberius::Query::new(&compiled);
            for b in &self.binds {
                crate::native::bind_mssql(&mut query, b);
            }
            let stream = query
                .query(&mut conn)
                .await
                .map_err(|e| sqlx::Error::Protocol(format!("MSSQL query error: {e}")))?;
            let rows = stream
                .into_first_result()
                .await
                .map_err(|e| sqlx::Error::Protocol(format!("MSSQL result error: {e}")))?;
            let Some(row) = rows.into_iter().next() else {
                return Ok(None);
            };
            let col_name = row
                .columns()
                .first()
                .map(|c| c.name().to_string())
                .unwrap_or_default();
            let Some(col_data) = row.into_iter().next() else {
                return Ok(None);
            };
            return match crate::mssql_adapter::decode_column(&col_name, &col_data)? {
                crate::mssql_adapter::MssqlValue::Null => Ok(None),
                crate::mssql_adapter::MssqlValue::Bytes(bytes) => Ok(Some(bytes)),
                other => Err(sqlx::Error::Decode(
                    format!("Kolom '{col_name}' bukan tipe binary/BLOB: {other:?}").into(),
                )),
            };
        }

        dispatch_native_sql!(
            self.pool,
            fetch_optional_bytes_native,
            &compiled,
            &self.binds
        );

        #[cfg(feature = "any-fallback")]
        {
            let mut args = sqlx::any::AnyArguments::default();
            for b in &self.binds {
                bind_any(&mut args, b);
            }
            let maybe_row = sqlx::query_with(&compiled, args)
                .fetch_optional(&self.pool.pool)
                .await?;
            let Some(row) = maybe_row else {
                return Ok(None);
            };
            row.try_get::<Option<Vec<u8>>, usize>(0)
        }
        #[cfg(not(feature = "any-fallback"))]
        Err(DatabasePool::no_native_pool_err(self.pool.kind))
    }
}

pub(crate) async fn execute_raw_rows(
    pool: &DatabasePool,
    compiled_sql: &str,
    binds: &[NativeBind<'_>],
) -> Result<Vec<Row>, sqlx::Error> {
    if let Some(tx) = crate::ambient::current_tx() {
        return tx.fetch_native_raw(compiled_sql, binds).await;
    }
    let start = std::time::Instant::now();
    let res = execute_raw_rows_on_pool(pool, compiled_sql, binds).await;
    crate::ambient::record_query_telemetry(compiled_sql, start.elapsed());
    res
}

async fn execute_raw_rows_on_pool(
    pool: &DatabasePool,
    compiled_sql: &str,
    binds: &[NativeBind<'_>],
) -> Result<Vec<Row>, sqlx::Error> {
    #[cfg(feature = "mssql")]
    if pool.kind == DatabaseKind::Mssql {
        let mssql_pool = pool.mssql().ok_or_else(|| {
            sqlx::Error::Configuration(
                "MSSQL pool belum terhubung atau fitur mssql tidak aktif".into(),
            )
        })?;
        let mut conn = mssql_pool
            .get()
            .await
            .map_err(|e| sqlx::Error::Protocol(format!("MSSQL pool error: {e}")))?;
        let mut query = tiberius::Query::new(compiled_sql);
        for b in binds {
            crate::native::bind_mssql(&mut query, b);
        }
        let stream = query
            .query(&mut conn)
            .await
            .map_err(|e| sqlx::Error::Protocol(format!("MSSQL query error: {e}")))?;
        let rows = stream
            .into_first_result()
            .await
            .map_err(|e| sqlx::Error::Protocol(format!("MSSQL result error: {e}")))?;
        let mut out = Vec::with_capacity(rows.len());
        for r in &rows {
            out.push(Row(crate::mssql_adapter::try_row_to_json(r)?));
        }
        return Ok(out);
    }

    dispatch_native_sql!(pool, fetch_all_native_rows, compiled_sql, binds);

    #[cfg(feature = "any-fallback")]
    {
        let mut args = sqlx::any::AnyArguments::default();
        for b in binds {
            bind_any(&mut args, b);
        }
        let rows = sqlx::query_with(compiled_sql, args)
            .fetch_all(&pool.pool)
            .await?;
        let mut out = Vec::with_capacity(rows.len());
        for r in &rows {
            out.push(Row(try_any_row_to_json(r)?));
        }
        Ok(out)
    }
    #[cfg(not(feature = "any-fallback"))]
    Err(DatabasePool::no_native_pool_err(pool.kind))
}

pub(crate) async fn execute_raw_mutation(
    pool: &DatabasePool,
    compiled_sql: &str,
    binds: &[NativeBind<'_>],
) -> Result<u64, sqlx::Error> {
    if let Some(tx) = crate::ambient::current_tx() {
        return tx.exec_native_raw(compiled_sql, binds).await;
    }
    let start = std::time::Instant::now();
    let res = execute_raw_mutation_on_pool(pool, compiled_sql, binds).await;
    crate::ambient::record_query_telemetry(compiled_sql, start.elapsed());
    res
}

async fn execute_raw_mutation_on_pool(
    pool: &DatabasePool,
    compiled_sql: &str,
    binds: &[NativeBind<'_>],
) -> Result<u64, sqlx::Error> {
    #[cfg(feature = "mssql")]
    if pool.kind == DatabaseKind::Mssql {
        let mssql_pool = pool.mssql().ok_or_else(|| {
            sqlx::Error::Configuration(
                "MSSQL pool belum terhubung atau fitur mssql tidak aktif".into(),
            )
        })?;
        let mut conn = mssql_pool
            .get()
            .await
            .map_err(|e| sqlx::Error::Protocol(format!("MSSQL pool error: {e}")))?;
        let mut query = tiberius::Query::new(compiled_sql);
        for b in binds {
            crate::native::bind_mssql(&mut query, b);
        }
        let res = query
            .execute(&mut conn)
            .await
            .map_err(|e| sqlx::Error::Protocol(format!("MSSQL exec error: {e}")))?;
        return Ok(res.total());
    }

    dispatch_native_sql!(pool, execute_native_mutation, compiled_sql, binds);

    #[cfg(feature = "any-fallback")]
    {
        let mut args = sqlx::any::AnyArguments::default();
        for b in binds {
            bind_any(&mut args, b);
        }
        let res = sqlx::query_with(compiled_sql, args)
            .execute(&pool.pool)
            .await?;
        Ok(res.rows_affected())
    }
    #[cfg(not(feature = "any-fallback"))]
    Err(DatabasePool::no_native_pool_err(pool.kind))
}

/// Facade `DB` bergaya Laravel untuk akses database dan transaksi cepat tanpa repot.
pub struct DB;

impl DB {
    /// Mulai query SQL mentah berparameter (`?` otomatis dikompilasi ke `@P1` / `$1` per dialek).
    /// Menerima `&'static str`, `&str` lokal, maupun `String` (misalnya untuk `WHERE` dinamis);
    /// jangan pernah menyisipkan input user langsung ke string SQL — selalu gunakan placeholder `?` + `binds`.
    pub fn raw<'a>(
        pool: &'a DatabasePool,
        sql: impl Into<Cow<'a, str>>,
        binds: impl IntoRawBinds<'a>,
    ) -> RawQueryBuilder<'a> {
        RawQueryBuilder {
            pool,
            sql: sql.into(),
            binds: binds.into_raw_binds(),
        }
    }

    /// Eksekusi perintah mutasi SQL mentah berparameter (`INSERT`, `UPDATE`, `DELETE`) dan kembalikan jumlah baris terdampak.
    /// Jangan pernah menyisipkan input user langsung ke string SQL — selalu gunakan placeholder `?` + `binds`.
    pub async fn exec<'a>(
        pool: &'a DatabasePool,
        sql: impl AsRef<str>,
        binds: impl IntoRawBinds<'a>,
    ) -> Result<u64, sqlx::Error> {
        let sql = sql.as_ref();
        let bound = binds.into_raw_binds();
        if count_raw_placeholders(sql) > 0 || !bound.is_empty() {
            // Hanya validasi bila memakai placeholder `?` gaya Pakem (bukan `$1`/`@P1` langsung).
            if !sql.contains("$1") && !sql.contains("@P1") {
                validate_placeholder_binds(sql, &bound)?;
            }
        }
        let compiled = compile_raw_placeholders(sql, pool.kind);
        execute_raw_mutation(pool, &compiled, &bound).await
    }

    /// Eksekusi stored procedure berparameter dan kembalikan baris hasilnya.
    /// Nama prosedur divalidasi lewat `Ident` dan di-quote sesuai dialek.
    pub async fn proc<'a>(
        pool: &'a DatabasePool,
        proc_name: &'static str,
        binds: impl IntoRawBinds<'a>,
    ) -> Result<Vec<Row>, sqlx::Error> {
        let ident = Ident::parse(proc_name, false).map_err(|e| {
            sqlx::Error::Configuration(format!("Invalid stored procedure name: {e}").into())
        })?;
        ident
            .validate_for_dialect(pool.kind)
            .map_err(|e| sqlx::Error::Configuration(e.into()))?;
        let quoted_proc = ident.to_sql();
        let bound = binds.into_raw_binds();

        let sql = match pool.kind {
            DatabaseKind::Sqlite => {
                return Err(sqlx::Error::Configuration(
                    "SQLite tidak mendukung stored procedure (DB::proc)".into(),
                ));
            }
            DatabaseKind::Mssql => {
                if bound.is_empty() {
                    format!("EXEC {quoted_proc}")
                } else {
                    let params: Vec<String> = (1..=bound.len()).map(|i| format!("@P{i}")).collect();
                    format!("EXEC {quoted_proc} {}", params.join(", "))
                }
            }
            DatabaseKind::Postgres => {
                let params: Vec<String> = (1..=bound.len()).map(|i| format!("${i}")).collect();
                format!("SELECT * FROM {quoted_proc}({})", params.join(", "))
            }
            DatabaseKind::MySql => {
                let params: Vec<&str> = vec!["?"; bound.len()];
                format!("CALL {quoted_proc}({})", params.join(", "))
            }
        };

        execute_raw_rows(pool, &sql, &bound).await
    }

    /// Mulai transaksi database baru (ACID Transaction) menggunakan pool yang diberikan.
    /// Contoh: `let tx = DB::begin(req.db()).await?;`
    pub async fn begin(pool: &DatabasePool) -> Result<Transaction, sqlx::Error> {
        pool.begin().await
    }

    /// Alias untuk `begin()`
    pub async fn begin_transaction(pool: &DatabasePool) -> Result<Transaction, sqlx::Error> {
        pool.begin_transaction().await
    }

    /// Jalankan blok transaksi otomatis (Commit jika Ok, Rollback otomatis jika Err).
    pub async fn transaction<F, Fut, R, E>(pool: &DatabasePool, callback: F) -> Result<R, E>
    where
        F: FnOnce(Transaction) -> Fut,
        Fut: std::future::Future<Output = Result<R, E>>,
        E: From<sqlx::Error>,
    {
        let tx = pool.begin().await?;
        let res = callback(tx.clone()).await;
        match res {
            Ok(val) => {
                tx.commit().await?;
                Ok(val)
            }
            Err(err) => {
                let _ = tx.rollback().await;
                Err(err)
            }
        }
    }
}
