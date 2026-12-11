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
    fn from(v: bool) -> Self {
        Self::Bool(v)
    }
}
impl<'a> From<i32> for MssqlParam<'a> {
    fn from(v: i32) -> Self {
        Self::I32(v)
    }
}
impl<'a> From<i64> for MssqlParam<'a> {
    fn from(v: i64) -> Self {
        Self::I64(v)
    }
}
impl<'a> From<f64> for MssqlParam<'a> {
    fn from(v: f64) -> Self {
        Self::F64(v)
    }
}
impl<'a> From<&'a str> for MssqlParam<'a> {
    fn from(v: &'a str) -> Self {
        Self::Str(v)
    }
}
impl<'a> From<String> for MssqlParam<'a> {
    fn from(v: String) -> Self {
        Self::String(v)
    }
}
impl<'a> From<&'a String> for MssqlParam<'a> {
    fn from(v: &'a String) -> Self {
        Self::Str(v.as_str())
    }
}
impl<'a> From<&'a [u8]> for MssqlParam<'a> {
    fn from(v: &'a [u8]) -> Self {
        Self::Bytes(v)
    }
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
fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as usize;
        let b1 = if chunk.len() > 1 {
            chunk[1] as usize
        } else {
            0
        };
        let b2 = if chunk.len() > 2 {
            chunk[2] as usize
        } else {
            0
        };
        out.push(TABLE[b0 >> 2] as char);
        out.push(TABLE[((b0 & 0x03) << 4) | (b1 >> 4)] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((b1 & 0x0f) << 2) | (b2 >> 6)] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[b2 & 0x3f] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Nilai kolom hasil dekode `tiberius::ColumnData` yang mempertahankan tipe asli (termasuk `Bytes`).
#[cfg(feature = "mssql")]
#[derive(Debug, Clone, PartialEq)]
pub enum MssqlValue {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(String),
    Bytes(Vec<u8>),
    Decimal(rust_decimal::Decimal),
    Uuid(uuid::Uuid),
    Date(chrono::NaiveDate),
    Time(chrono::NaiveTime),
    DateTime(chrono::NaiveDateTime),
    DateTimeOffset(chrono::DateTime<chrono::FixedOffset>),
}

#[cfg(feature = "mssql")]
impl MssqlValue {
    /// Konversi ke `serde_json::Value` untuk mode kompatibilitas JSON (`Bytes` -> base64 string).
    pub fn to_json(&self) -> Value {
        match self {
            Self::Null => Value::Null,
            Self::Bool(b) => Value::Bool(*b),
            Self::Int(i) => Value::Number((*i).into()),
            Self::Float(f) => serde_json::Number::from_f64(*f)
                .map(Value::Number)
                .unwrap_or(Value::Null),
            Self::Text(s) => Value::String(s.clone()),
            Self::Bytes(b) => Value::String(base64_encode(b)),
            Self::Decimal(d) => Value::String(d.to_string()),
            Self::Uuid(u) => Value::String(u.to_string()),
            Self::Date(d) => Value::String(d.format("%Y-%m-%d").to_string()),
            Self::Time(t) => Value::String(t.format("%H:%M:%S%.f").to_string()),
            Self::DateTime(dt) => Value::String(dt.format("%Y-%m-%dT%H:%M:%S%.f").to_string()),
            Self::DateTimeOffset(dto) => Value::String(dto.to_rfc3339()),
        }
    }

    /// Konversi ke `serde_json::Value` untuk deserialisasi model (`Bytes` -> JSON array `u8`).
    fn to_model_json(&self) -> Value {
        match self {
            Self::Bytes(b) => Value::Array(b.iter().map(|&x| Value::Number(x.into())).collect()),
            other => other.to_json(),
        }
    }
}

#[cfg(feature = "mssql")]
fn mssql_days_1900_dt(days: i32, secs_millis: i64) -> chrono::NaiveDateTime {
    let base = chrono::NaiveDate::from_ymd_opt(1900, 1, 1).unwrap_or_default();
    let date = base + chrono::Duration::days(days as i64);
    date.and_hms_opt(0, 0, 0).unwrap_or_default() + chrono::Duration::milliseconds(secs_millis)
}

#[cfg(feature = "mssql")]
fn mssql_days_0001_date(days: u32) -> chrono::NaiveDate {
    let base = chrono::NaiveDate::from_ymd_opt(1, 1, 1).unwrap_or_default();
    base + chrono::Duration::days(days as i64)
}

#[cfg(feature = "mssql")]
fn mssql_time_from_parts(increments: u64, scale: u8) -> chrono::NaiveTime {
    let factor = 10u64.pow(9u32.saturating_sub(scale as u32));
    let nanos = increments.saturating_mul(factor);
    let secs = (nanos / 1_000_000_000) as u32;
    let rem_nanos = (nanos % 1_000_000_000) as u32;
    chrono::NaiveTime::from_num_seconds_from_midnight_opt(secs, rem_nanos).unwrap_or_default()
}

/// Dekode satu kolom `tiberius::ColumnData` secara menyeluruh tanpa cabang `_ => Null`.
#[cfg(feature = "mssql")]
pub fn decode_column(name: &str, data: &ColumnData<'_>) -> Result<MssqlValue, sqlx::Error> {
    use tiberius::ColumnData as C;
    Ok(match data {
        C::U8(v) => v
            .map(|x| MssqlValue::Int(x.into()))
            .unwrap_or(MssqlValue::Null),
        C::I16(v) => v
            .map(|x| MssqlValue::Int(x.into()))
            .unwrap_or(MssqlValue::Null),
        C::I32(v) => v
            .map(|x| MssqlValue::Int(x.into()))
            .unwrap_or(MssqlValue::Null),
        C::I64(v) => v.map(MssqlValue::Int).unwrap_or(MssqlValue::Null),
        C::F32(v) => v
            .map(|x| MssqlValue::Float(x.into()))
            .unwrap_or(MssqlValue::Null),
        C::F64(v) => v.map(MssqlValue::Float).unwrap_or(MssqlValue::Null),
        C::Bit(v) => v.map(MssqlValue::Bool).unwrap_or(MssqlValue::Null),
        C::String(v) => v
            .as_deref()
            .map(|s| MssqlValue::Text(s.to_string()))
            .unwrap_or(MssqlValue::Null),
        C::Guid(v) => v.map(MssqlValue::Uuid).unwrap_or(MssqlValue::Null),
        C::Binary(v) => v
            .as_deref()
            .map(|b| MssqlValue::Bytes(b.to_vec()))
            .unwrap_or(MssqlValue::Null),
        C::Numeric(v) => match v {
            Some(n) => {
                let dec =
                    rust_decimal::Decimal::try_from_i128_with_scale(n.value(), n.scale() as u32)
                        .map_err(|e| {
                            sqlx::Error::Decode(
                                format!(
                                    "kolom \"{}\": gagal konversi Numeric ke Decimal: {}",
                                    name, e
                                )
                                .into(),
                            )
                        })?;
                MssqlValue::Decimal(dec)
            }
            None => MssqlValue::Null,
        },
        C::Xml(v) => v
            .as_ref()
            .map(|x| MssqlValue::Text(x.as_ref().to_string()))
            .unwrap_or(MssqlValue::Null),
        C::DateTime(v) => v
            .map(|dt| {
                let millis = (dt.seconds_fragments() as i64 * 1000) / 300;
                MssqlValue::DateTime(mssql_days_1900_dt(dt.days(), millis))
            })
            .unwrap_or(MssqlValue::Null),
        C::SmallDateTime(v) => v
            .map(|dt| {
                let millis = (dt.seconds_fragments() as i64) * 60_000;
                MssqlValue::DateTime(mssql_days_1900_dt(dt.days() as i32, millis))
            })
            .unwrap_or(MssqlValue::Null),
        C::DateTime2(v) => v
            .map(|dt| {
                let date = mssql_days_0001_date(dt.date().days());
                let time = mssql_time_from_parts(dt.time().increments(), dt.time().scale());
                MssqlValue::DateTime(chrono::NaiveDateTime::new(date, time))
            })
            .unwrap_or(MssqlValue::Null),
        C::Date(v) => v
            .map(|d| MssqlValue::Date(mssql_days_0001_date(d.days())))
            .unwrap_or(MssqlValue::Null),
        C::Time(v) => v
            .map(|t| MssqlValue::Time(mssql_time_from_parts(t.increments(), t.scale())))
            .unwrap_or(MssqlValue::Null),
        C::DateTimeOffset(v) => match v {
            Some(dto) => {
                let dt2 = dto.datetime2();
                let date = mssql_days_0001_date(dt2.date().days());
                let time = mssql_time_from_parts(dt2.time().increments(), dt2.time().scale());
                let naive = chrono::NaiveDateTime::new(date, time);
                let offset =
                    chrono::FixedOffset::east_opt((dto.offset() as i32) * 60).ok_or_else(|| {
                        sqlx::Error::Decode(
                            format!("kolom \"{}\": offset DateTimeOffset tidak valid", name).into(),
                        )
                    })?;
                let utc_dt =
                    chrono::DateTime::<chrono::Utc>::from_naive_utc_and_offset(naive, chrono::Utc);
                MssqlValue::DateTimeOffset(utc_dt.with_timezone(&offset))
            }
            None => MssqlValue::Null,
        },
    })
}

/// Konversi baris `tiberius::Row` ke `serde_json::Value` (mengembalikan error jika ada tipe kolom tak dikenal).
#[cfg(feature = "mssql")]
pub fn try_row_to_json(row: &tiberius::Row) -> Result<Value, sqlx::Error> {
    let mut map = serde_json::Map::new();
    for (col, data) in row.cells() {
        let decoded = decode_column(col.name(), data)?;
        map.insert(col.name().to_string(), decoded.to_json());
    }
    Ok(Value::Object(map))
}

/// Konversi baris `tiberius::Row` ke `serde_json::Value` (Map JSON).
#[cfg(feature = "mssql")]
pub fn row_to_json(row: &tiberius::Row) -> Value {
    try_row_to_json(row).unwrap_or(Value::Null)
}

/// Konversi satu baris `tiberius::Row` langsung menjadi instance Model `T`
#[cfg(feature = "mssql")]
pub fn row_to_model<T: DeserializeOwned>(row: &tiberius::Row) -> Result<T, sqlx::Error> {
    let mut map = serde_json::Map::new();
    for (col, data) in row.cells() {
        let decoded = decode_column(col.name(), data)?;
        map.insert(col.name().to_string(), decoded.to_model_json());
    }
    serde_json::from_value::<T>(Value::Object(map)).map_err(|e| sqlx::Error::Decode(Box::new(e)))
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

    let mut conn = mssql_pool.get().await.map_err(|e| {
        sqlx::Error::Configuration(format!("Gagal acquire koneksi MSSQL: {}", e).into())
    })?;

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
#[deprecated(note = "gunakan DB::raw")]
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

    let mut conn = mssql_pool.get().await.map_err(|e| {
        sqlx::Error::Configuration(format!("Gagal acquire koneksi MSSQL: {}", e).into())
    })?;

    let stream = conn.simple_query(sql).await.map_err(|e| {
        sqlx::Error::Configuration(format!("MSSQL count query error: {}", e).into())
    })?;

    let rows = stream.into_first_result().await.map_err(|e| {
        sqlx::Error::Configuration(format!("MSSQL count stream error: {}", e).into())
    })?;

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

    let mut conn = mssql_pool.get().await.map_err(|e| {
        sqlx::Error::Configuration(format!("Gagal acquire koneksi MSSQL: {}", e).into())
    })?;

    let stream = conn.simple_query(sql).await.map_err(|e| {
        sqlx::Error::Configuration(format!("MSSQL execute query error: {}", e).into())
    })?;

    let results = stream.into_first_result().await.map_err(|e| {
        sqlx::Error::Configuration(format!("MSSQL execute stream error: {}", e).into())
    })?;

    Ok(results.len() as u64)
}

/// Eksekusi perintah INSERT dan kembalikan SCOPE_IDENTITY() pada MSSQL
#[cfg(feature = "mssql")]
pub async fn execute_insert_and_get_id(pool: &DatabasePool, sql: &str) -> Result<i64, sqlx::Error> {
    let mssql_pool = pool.mssql().ok_or_else(|| {
        sqlx::Error::Configuration("MSSQL pool belum terhubung atau fitur mssql tidak aktif".into())
    })?;

    let mut conn = mssql_pool.get().await.map_err(|e| {
        sqlx::Error::Configuration(format!("Gagal acquire koneksi MSSQL: {}", e).into())
    })?;

    let full_sql = format!(
        "{}; SELECT CAST(SCOPE_IDENTITY() AS BIGINT) AS inserted_id;",
        sql
    );
    let stream = conn.simple_query(&full_sql).await.map_err(|e| {
        sqlx::Error::Configuration(format!("MSSQL insert query error: {}", e).into())
    })?;

    let rows = stream.into_first_result().await.map_err(|e| {
        sqlx::Error::Configuration(format!("MSSQL insert stream error: {}", e).into())
    })?;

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

    let mut conn = mssql_pool.get().await.map_err(|e| {
        sqlx::Error::Configuration(format!("Gagal acquire koneksi MSSQL: {}", e).into())
    })?;

    let mut query = tiberius::Query::new(sql);
    for p in params {
        bind_mssql_param(&mut query, p);
    }

    let stream = query.query(&mut *conn).await.map_err(|e| {
        sqlx::Error::Configuration(format!("MSSQL query_params error: {}", e).into())
    })?;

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
#[deprecated(note = "gunakan DB::raw")]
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

    let mut conn = mssql_pool.get().await.map_err(|e| {
        sqlx::Error::Configuration(format!("Gagal acquire koneksi MSSQL: {}", e).into())
    })?;

    let mut query = tiberius::Query::new(sql);
    for p in params {
        bind_mssql_param(&mut query, p);
    }

    let res = query.execute(&mut *conn).await.map_err(|e| {
        sqlx::Error::Configuration(format!("MSSQL execute_params error: {}", e).into())
    })?;

    Ok(res.rows_affected().iter().sum())
}

// =========================================================================
// Fallback Stubs ketika fitur `mssql` tidak aktif di Cargo
// =========================================================================

#[cfg(not(feature = "mssql"))]
pub async fn query_models<T>(_pool: &DatabasePool, _sql: &str) -> Result<Vec<T>, sqlx::Error> {
    Err(sqlx::Error::Configuration(
        "Fitur mssql tidak diaktifkan pada build ini".into(),
    ))
}

#[deprecated(note = "gunakan DB::raw")]
#[cfg(not(feature = "mssql"))]
pub async fn query_first<T>(_pool: &DatabasePool, _sql: &str) -> Result<Option<T>, sqlx::Error> {
    Err(sqlx::Error::Configuration(
        "Fitur mssql tidak diaktifkan pada build ini".into(),
    ))
}

#[cfg(not(feature = "mssql"))]
pub async fn count(_pool: &DatabasePool, _sql: &str) -> Result<i64, sqlx::Error> {
    Err(sqlx::Error::Configuration(
        "Fitur mssql tidak diaktifkan pada build ini".into(),
    ))
}

#[cfg(not(feature = "mssql"))]
pub async fn execute(_pool: &DatabasePool, _sql: &str) -> Result<u64, sqlx::Error> {
    Err(sqlx::Error::Configuration(
        "Fitur mssql tidak diaktifkan pada build ini".into(),
    ))
}

#[cfg(not(feature = "mssql"))]
pub async fn execute_insert_and_get_id(
    _pool: &DatabasePool,
    _sql: &str,
) -> Result<i64, sqlx::Error> {
    Err(sqlx::Error::Configuration(
        "Fitur mssql tidak diaktifkan pada build ini".into(),
    ))
}

#[cfg(not(feature = "mssql"))]
pub async fn query_params<T>(
    _pool: &DatabasePool,
    _sql: &str,
    _params: &[MssqlParam<'_>],
) -> Result<Vec<T>, sqlx::Error> {
    Err(sqlx::Error::Configuration(
        "Fitur mssql tidak diaktifkan pada build ini".into(),
    ))
}

#[deprecated(note = "gunakan DB::raw")]
#[cfg(not(feature = "mssql"))]
pub async fn query_first_params<T>(
    _pool: &DatabasePool,
    _sql: &str,
    _params: &[MssqlParam<'_>],
) -> Result<Option<T>, sqlx::Error> {
    Err(sqlx::Error::Configuration(
        "Fitur mssql tidak diaktifkan pada build ini".into(),
    ))
}

#[cfg(not(feature = "mssql"))]
pub async fn execute_params(
    _pool: &DatabasePool,
    _sql: &str,
    _params: &[MssqlParam<'_>],
) -> Result<u64, sqlx::Error> {
    Err(sqlx::Error::Configuration(
        "Fitur mssql tidak diaktifkan pada build ini".into(),
    ))
}

#[cfg(all(test, feature = "mssql"))]
mod tests {
    use super::*;
    use std::borrow::Cow;

    #[test]
    fn wp1_decode_column_handles_binary_numeric_xml_datetime_and_null() {
        // Binary -> Bytes, to_json -> base64, to_model_json -> Vec<u8> array
        let png_bytes: &[u8] = &[0x89, 0x50, 0x4E, 0x47];
        let val =
            decode_column("foto", &ColumnData::Binary(Some(Cow::Borrowed(png_bytes)))).unwrap();
        assert_eq!(val, MssqlValue::Bytes(png_bytes.to_vec()));
        assert_eq!(val.to_json(), Value::String("iVBORw==".to_string()));
        assert_eq!(
            val.to_model_json(),
            serde_json::json!([0x89, 0x50, 0x4E, 0x47])
        );

        assert_eq!(
            decode_column("foto", &ColumnData::Binary(None)).unwrap(),
            MssqlValue::Null
        );

        // Numeric -> exact Decimal without f64 loss
        let num = tiberius::numeric::Numeric::new_with_scale(123456789012345_i128, 2);
        let dec_val = decode_column("gaji", &ColumnData::Numeric(Some(num))).unwrap();
        assert_eq!(
            dec_val,
            MssqlValue::Decimal(rust_decimal::Decimal::new(123456789012345, 2))
        );
        assert_eq!(
            dec_val.to_json(),
            Value::String("1234567890123.45".to_string())
        );

        // Xml -> Text
        let xml = tiberius::xml::XmlData::new("<root>ok</root>");
        let xml_val = decode_column("payload", &ColumnData::Xml(Some(Cow::Owned(xml)))).unwrap();
        assert_eq!(xml_val, MssqlValue::Text("<root>ok</root>".to_string()));

        // Date & Time & DateTimeOffset
        let d = tiberius::time::Date::new(739_000);
        assert!(matches!(
            decode_column("lahir", &ColumnData::Date(Some(d))).unwrap(),
            MssqlValue::Date(_)
        ));
        let t = tiberius::time::Time::new(36_000_000_000, 7);
        assert!(matches!(
            decode_column("jam", &ColumnData::Time(Some(t))).unwrap(),
            MssqlValue::Time(_)
        ));
        let dto = tiberius::time::DateTimeOffset::new(tiberius::time::DateTime2::new(d, t), 420);
        let dto_val = decode_column("masuk", &ColumnData::DateTimeOffset(Some(dto))).unwrap();
        assert!(matches!(dto_val, MssqlValue::DateTimeOffset(_)));
        assert!(dto_val.to_json().as_str().unwrap().contains("+07:00"));
    }
}
