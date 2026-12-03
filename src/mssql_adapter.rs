//! MSSQL Execution Adapter untuk Pakem ORM & QueryBuilder
//! Mengonversi baris data Tiberius TDS menjadi Struct Model melalui deserialisasi JSON cerdas.

use crate::connection::DatabasePool;
#[allow(unused_imports)]
use serde::de::DeserializeOwned;

#[cfg(feature = "mssql")]
use serde_json::Value;

#[cfg(feature = "mssql")]
use tiberius::ColumnData;

/// Parameter terikat aman (parameterized) untuk query MSSQL `@P1, @P2, ...`.
#[derive(Debug, Clone)]
pub enum MssqlParam<'a> {
    Null,
    Bool(bool),
    I32(i32),
    I64(i64),
    F64(f64),
    Str(&'a str),
    String(String),
    Bytes(&'a [u8]),
}

impl<'a> From<bool> for MssqlParam<'a> {
    fn from(v: bool) -> Self { Self::Bool(v) }
}
impl<'a> From<i32> for MssqlParam<'a> {
    fn from(v: i32) -> Self { Self::I32(v) }
}
impl<'a> From<i64> for MssqlParam<'a> {
    fn from(v: i64) -> Self { Self::I64(v) }
}
impl<'a> From<f64> for MssqlParam<'a> {
    fn from(v: f64) -> Self { Self::F64(v) }
}
impl<'a> From<&'a str> for MssqlParam<'a> {
    fn from(v: &'a str) -> Self { Self::Str(v) }
}
impl<'a> From<String> for MssqlParam<'a> {
    fn from(v: String) -> Self { Self::String(v) }
}
impl<'a> From<&'a String> for MssqlParam<'a> {
    fn from(v: &'a String) -> Self { Self::Str(v.as_str()) }
}
impl<'a> From<&'a [u8]> for MssqlParam<'a> {
    fn from(v: &'a [u8]) -> Self { Self::Bytes(v) }
}
impl<'a, T: Into<MssqlParam<'a>>> From<Option<T>> for MssqlParam<'a> {
    fn from(v: Option<T>) -> Self {
        match v {
            Some(inner) => inner.into(),
            None => Self::Null,
        }
    }
}

#[cfg(feature = "mssql")]
fn format_mssql_days_1900(days: i32, secs_millis: i64) -> String {
    let base = chrono::NaiveDate::from_ymd_opt(1900, 1, 1).unwrap();
    let date = base + chrono::Duration::days(days as i64);
    let dt = date.and_hms_opt(0, 0, 0).unwrap() + chrono::Duration::milliseconds(secs_millis);
    dt.format("%Y-%m-%d %H:%M:%S").to_string()
}

#[cfg(feature = "mssql")]
fn format_mssql_days_0001(days: u32) -> chrono::NaiveDate {
    let base = chrono::NaiveDate::from_ymd_opt(1, 1, 1).unwrap();
    base + chrono::Duration::days(days as i64)
}

/// Konversi baris `tiberius::Row` ke `serde_json::Value` (Map JSON)
#[cfg(feature = "mssql")]
pub fn row_to_json(row: &tiberius::Row) -> Value {
    let mut map = serde_json::Map::new();
    for (col, data) in row.cells() {
        let key = col.name().to_string();
        let val = match data {
            ColumnData::U8(v) => v.map(|x| Value::Number(x.into())).unwrap_or(Value::Null),
            ColumnData::I16(v) => v.map(|x| Value::Number(x.into())).unwrap_or(Value::Null),
            ColumnData::I32(v) => v.map(|x| Value::Number(x.into())).unwrap_or(Value::Null),
            ColumnData::I64(v) => v.map(|x| Value::Number(x.into())).unwrap_or(Value::Null),
            ColumnData::F32(v) => v
                .and_then(|x| serde_json::Number::from_f64(x as f64))
                .map(Value::Number)
                .unwrap_or(Value::Null),
            ColumnData::F64(v) => v
                .and_then(serde_json::Number::from_f64)
                .map(Value::Number)
                .unwrap_or(Value::Null),
            ColumnData::Bit(v) => v.map(Value::Bool).unwrap_or(Value::Null),
            ColumnData::String(v) => v
                .as_deref()
                .map(|s| Value::String(s.to_string()))
                .unwrap_or(Value::Null),
            ColumnData::Guid(v) => v.map(|g| Value::String(g.to_string())).unwrap_or(Value::Null),
            ColumnData::Numeric(v) => v
                .map(|n| {
                    let s = n.to_string();
                    s.parse::<f64>()
                        .ok()
                        .and_then(serde_json::Number::from_f64)
                        .map(Value::Number)
                        .unwrap_or(Value::String(s))
                })
                .unwrap_or(Value::Null),
            ColumnData::DateTime(v) => v
                .map(|dt| {
                    let millis = (dt.seconds_fragments() as i64 * 1000) / 300;
                    Value::String(format_mssql_days_1900(dt.days(), millis))
                })
                .unwrap_or(Value::Null),
            ColumnData::SmallDateTime(v) => v
                .map(|dt| {
                    let millis = (dt.seconds_fragments() as i64) * 60_000;
                    Value::String(format_mssql_days_1900(dt.days() as i32, millis))
                })
                .unwrap_or(Value::Null),
            ColumnData::DateTime2(v) => v
                .map(|dt| {
                    let date = format_mssql_days_0001(dt.date().days());
                    let nanos = dt.time().increments() * 10u64.pow(9 - dt.time().scale() as u32);
                    let secs = (nanos / 1_000_000_000) as u32;
                    let rem_nanos = (nanos % 1_000_000_000) as u32;
                    let time = chrono::NaiveTime::from_num_seconds_from_midnight_opt(secs, rem_nanos)
                        .unwrap_or_default();
                    Value::String(chrono::NaiveDateTime::new(date, time).format("%Y-%m-%d %H:%M:%S").to_string())
                })
                .unwrap_or(Value::Null),
            ColumnData::Date(v) => v
                .map(|d| Value::String(format_mssql_days_0001(d.days()).format("%Y-%m-%d").to_string()))
                .unwrap_or(Value::Null),
            ColumnData::Time(v) => v
                .map(|t| {
                    let nanos = t.increments() * 10u64.pow(9 - t.scale() as u32);
                    let secs = (nanos / 1_000_000_000) as u32;
                    let rem_nanos = (nanos % 1_000_000_000) as u32;
                    let time = chrono::NaiveTime::from_num_seconds_from_midnight_opt(secs, rem_nanos)
                        .unwrap_or_default();
                    Value::String(time.format("%H:%M:%S").to_string())
                })
                .unwrap_or(Value::Null),
            _ => Value::Null,
        };
        map.insert(key, val);
    }
    Value::Object(map)
}

/// Konversi satu baris `tiberius::Row` langsung menjadi instance Model `T`
#[cfg(feature = "mssql")]
pub fn row_to_model<T: DeserializeOwned>(row: &tiberius::Row) -> Result<T, sqlx::Error> {
    let json_val = row_to_json(row);
    serde_json::from_value::<T>(json_val)
        .map_err(|e| sqlx::Error::Decode(Box::new(e)))
}

/// Eksekusi SELECT query pada MSSQL dan petakan ke koleksi model `Vec<T>`
#[cfg(feature = "mssql")]
pub async fn query_models<T: DeserializeOwned>(
    pool: &DatabasePool,
    sql: &str,
) -> Result<Vec<T>, sqlx::Error> {
    let mssql_pool = pool.mssql().ok_or_else(|| {
        sqlx::Error::Configuration("MSSQL pool belum terhubung atau fitur mssql tidak aktif".into())
    })?;

    let mut conn = mssql_pool
        .get()
        .await
        .map_err(|e| sqlx::Error::Configuration(format!("Gagal acquire koneksi MSSQL: {}", e).into()))?;

    let stream = conn
        .simple_query(sql)
        .await
        .map_err(|e| sqlx::Error::Configuration(format!("MSSQL query error: {}", e).into()))?;

    let rows = stream
        .into_first_result()
        .await
        .map_err(|e| sqlx::Error::Configuration(format!("MSSQL stream error: {}", e).into()))?;

    let mut result = Vec::with_capacity(rows.len());
    for row in rows {
        let model: T = row_to_model(&row)?;
        result.push(model);
    }

    Ok(result)
}

/// Eksekusi query SELECT satu baris pada MSSQL
#[cfg(feature = "mssql")]
pub async fn query_first<T: DeserializeOwned>(
    pool: &DatabasePool,
    sql: &str,
) -> Result<Option<T>, sqlx::Error> {
    let models: Vec<T> = query_models(pool, sql).await?;
    Ok(models.into_iter().next())
}

/// Hitung jumlah baris (COUNT) pada MSSQL
#[cfg(feature = "mssql")]
pub async fn count(pool: &DatabasePool, sql: &str) -> Result<i64, sqlx::Error> {
    let mssql_pool = pool.mssql().ok_or_else(|| {
        sqlx::Error::Configuration("MSSQL pool belum terhubung atau fitur mssql tidak aktif".into())
    })?;

    let mut conn = mssql_pool
        .get()
        .await
        .map_err(|e| sqlx::Error::Configuration(format!("Gagal acquire koneksi MSSQL: {}", e).into()))?;

    let stream = conn
        .simple_query(sql)
        .await
        .map_err(|e| sqlx::Error::Configuration(format!("MSSQL count query error: {}", e).into()))?;

    let rows = stream
        .into_first_result()
        .await
        .map_err(|e| sqlx::Error::Configuration(format!("MSSQL count stream error: {}", e).into()))?;

    if let Some(row) = rows.first() {
        if let Some(val) = row.get::<i32, _>(0) {
            return Ok(val as i64);
        }
        if let Some(val) = row.get::<i64, _>(0) {
            return Ok(val);
        }
    }

    Ok(0)
}

/// Eksekusi perintah mutasi (UPDATE, DELETE) pada MSSQL
#[cfg(feature = "mssql")]
pub async fn execute(pool: &DatabasePool, sql: &str) -> Result<u64, sqlx::Error> {
    let mssql_pool = pool.mssql().ok_or_else(|| {
        sqlx::Error::Configuration("MSSQL pool belum terhubung atau fitur mssql tidak aktif".into())
    })?;

    let mut conn = mssql_pool
        .get()
        .await
        .map_err(|e| sqlx::Error::Configuration(format!("Gagal acquire koneksi MSSQL: {}", e).into()))?;

    let stream = conn
        .simple_query(sql)
        .await
        .map_err(|e| sqlx::Error::Configuration(format!("MSSQL execute query error: {}", e).into()))?;

    let results = stream
        .into_first_result()
        .await
        .map_err(|e| sqlx::Error::Configuration(format!("MSSQL execute stream error: {}", e).into()))?;

    Ok(results.len() as u64)
}

/// Eksekusi perintah INSERT dan kembalikan SCOPE_IDENTITY() pada MSSQL
#[cfg(feature = "mssql")]
pub async fn execute_insert_and_get_id(pool: &DatabasePool, sql: &str) -> Result<i64, sqlx::Error> {
    let mssql_pool = pool.mssql().ok_or_else(|| {
        sqlx::Error::Configuration("MSSQL pool belum terhubung atau fitur mssql tidak aktif".into())
    })?;

    let mut conn = mssql_pool
        .get()
        .await
        .map_err(|e| sqlx::Error::Configuration(format!("Gagal acquire koneksi MSSQL: {}", e).into()))?;

    let full_sql = format!("{}; SELECT CAST(SCOPE_IDENTITY() AS BIGINT) AS inserted_id;", sql);
    let stream = conn
        .simple_query(&full_sql)
        .await
        .map_err(|e| sqlx::Error::Configuration(format!("MSSQL insert query error: {}", e).into()))?;

    let rows = stream
        .into_first_result()
        .await
        .map_err(|e| sqlx::Error::Configuration(format!("MSSQL insert stream error: {}", e).into()))?;

    if let Some(row) = rows.first() {
        if let Some(id) = row.get::<i64, _>(0) {
            return Ok(id);
        }
        if let Some(id) = row.get::<i32, _>(0) {
            return Ok(id as i64);
        }
    }

    Ok(0)
}

#[cfg(feature = "mssql")]
fn bind_mssql_param<'a>(query: &mut tiberius::Query<'a>, param: &'a MssqlParam<'a>) {
    match param {
        MssqlParam::Null => query.bind(Option::<i64>::None),
        MssqlParam::Bool(v) => query.bind(*v),
        MssqlParam::I32(v) => query.bind(*v),
        MssqlParam::I64(v) => query.bind(*v),
        MssqlParam::F64(v) => query.bind(*v),
        MssqlParam::Str(v) => query.bind(*v),
        MssqlParam::String(v) => query.bind(v.as_str()),
        MssqlParam::Bytes(v) => query.bind(*v),
    }
}

/// Eksekusi SELECT query berparameter (`@P1, @P2, ...`) pada MSSQL dan petakan ke `Vec<T>` (aman dari SQL injection).
#[cfg(feature = "mssql")]
pub async fn query_params<T: DeserializeOwned>(
    pool: &DatabasePool,
    sql: &str,
    params: &[MssqlParam<'_>],
) -> Result<Vec<T>, sqlx::Error> {
    let mssql_pool = pool.mssql().ok_or_else(|| {
        sqlx::Error::Configuration("MSSQL pool belum terhubung atau fitur mssql tidak aktif".into())
    })?;

    let mut conn = mssql_pool
        .get()
        .await
        .map_err(|e| sqlx::Error::Configuration(format!("Gagal acquire koneksi MSSQL: {}", e).into()))?;

    let mut query = tiberius::Query::new(sql);
    for p in params {
        bind_mssql_param(&mut query, p);
    }

    let stream = query
        .query(&mut *conn)
        .await
        .map_err(|e| sqlx::Error::Configuration(format!("MSSQL query_params error: {}", e).into()))?;

    let rows = stream
        .into_first_result()
        .await
        .map_err(|e| sqlx::Error::Configuration(format!("MSSQL stream error: {}", e).into()))?;

    let mut result = Vec::with_capacity(rows.len());
    for row in rows {
        result.push(row_to_model(&row)?);
    }
    Ok(result)
}

/// Eksekusi SELECT satu baris berparameter (`@P1, @P2, ...`) pada MSSQL.
#[cfg(feature = "mssql")]
pub async fn query_first_params<T: DeserializeOwned>(
    pool: &DatabasePool,
    sql: &str,
    params: &[MssqlParam<'_>],
) -> Result<Option<T>, sqlx::Error> {
    let models: Vec<T> = query_params(pool, sql, params).await?;
    Ok(models.into_iter().next())
}

/// Eksekusi perintah mutasi (`INSERT`, `UPDATE`, `DELETE`) berparameter (`@P1, @P2, ...`) pada MSSQL.
#[cfg(feature = "mssql")]
pub async fn execute_params(
    pool: &DatabasePool,
    sql: &str,
    params: &[MssqlParam<'_>],
) -> Result<u64, sqlx::Error> {
    let mssql_pool = pool.mssql().ok_or_else(|| {
        sqlx::Error::Configuration("MSSQL pool belum terhubung atau fitur mssql tidak aktif".into())
    })?;

    let mut conn = mssql_pool
        .get()
        .await
        .map_err(|e| sqlx::Error::Configuration(format!("Gagal acquire koneksi MSSQL: {}", e).into()))?;

    let mut query = tiberius::Query::new(sql);
    for p in params {
        bind_mssql_param(&mut query, p);
    }

    let res = query
        .execute(&mut *conn)
        .await
        .map_err(|e| sqlx::Error::Configuration(format!("MSSQL execute_params error: {}", e).into()))?;

    Ok(res.rows_affected().iter().sum())
}

// =========================================================================
// Fallback Stubs ketika fitur `mssql` tidak aktif di Cargo
// =========================================================================

#[cfg(not(feature = "mssql"))]
pub async fn query_models<T>(_pool: &DatabasePool, _sql: &str) -> Result<Vec<T>, sqlx::Error> {
    Err(sqlx::Error::Configuration("Fitur mssql tidak diaktifkan pada build ini".into()))
}

#[cfg(not(feature = "mssql"))]
pub async fn query_first<T>(_pool: &DatabasePool, _sql: &str) -> Result<Option<T>, sqlx::Error> {
    Err(sqlx::Error::Configuration("Fitur mssql tidak diaktifkan pada build ini".into()))
}

#[cfg(not(feature = "mssql"))]
pub async fn count(_pool: &DatabasePool, _sql: &str) -> Result<i64, sqlx::Error> {
    Err(sqlx::Error::Configuration("Fitur mssql tidak diaktifkan pada build ini".into()))
}

#[cfg(not(feature = "mssql"))]
pub async fn execute(_pool: &DatabasePool, _sql: &str) -> Result<u64, sqlx::Error> {
    Err(sqlx::Error::Configuration("Fitur mssql tidak diaktifkan pada build ini".into()))
}

#[cfg(not(feature = "mssql"))]
pub async fn execute_insert_and_get_id(_pool: &DatabasePool, _sql: &str) -> Result<i64, sqlx::Error> {
    Err(sqlx::Error::Configuration("Fitur mssql tidak diaktifkan pada build ini".into()))
}

#[cfg(not(feature = "mssql"))]
pub async fn query_params<T>(
    _pool: &DatabasePool,
    _sql: &str,
    _params: &[MssqlParam<'_>],
) -> Result<Vec<T>, sqlx::Error> {
    Err(sqlx::Error::Configuration("Fitur mssql tidak diaktifkan pada build ini".into()))
}

#[cfg(not(feature = "mssql"))]
pub async fn query_first_params<T>(
    _pool: &DatabasePool,
    _sql: &str,
    _params: &[MssqlParam<'_>],
) -> Result<Option<T>, sqlx::Error> {
    Err(sqlx::Error::Configuration("Fitur mssql tidak diaktifkan pada build ini".into()))
}

#[cfg(not(feature = "mssql"))]
pub async fn execute_params(
    _pool: &DatabasePool,
    _sql: &str,
    _params: &[MssqlParam<'_>],
) -> Result<u64, sqlx::Error> {
    Err(sqlx::Error::Configuration("Fitur mssql tidak diaktifkan pada build ini".into()))
}
