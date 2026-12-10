use sqlx::any::AnyRow;
use sqlx::{Error, Row};

/// Membaca kolom string secara toleran dari `AnyRow`:
/// - `NULL` -> `""` (aman untuk field `String` non-`Option`)
/// - `TEXT` / `BLOB` -> `String::from_utf8_lossy`
/// - `INT` / `BIGINT` / `FLOAT` / `DOUBLE` / `DECIMAL` -> `.to_string()`
pub fn try_get_string_lenient(row: &AnyRow, col: &str) -> Result<String, Error> {
    Ok(try_get_opt_string_lenient(row, col)?.unwrap_or_default())
}

/// Versi `Option<String>` dari [`try_get_string_lenient`] (menjaga nilai `NULL` tetap `None`).
pub fn try_get_opt_string_lenient(row: &AnyRow, col: &str) -> Result<Option<String>, Error> {
    if let Ok(opt) = row.try_get::<Option<String>, _>(col) {
        return Ok(opt);
    }
    if let Ok(opt_bytes) = row.try_get::<Option<Vec<u8>>, _>(col) {
        return Ok(opt_bytes.map(|b| String::from_utf8_lossy(&b).into_owned()));
    }
    if let Ok(opt_i64) = row.try_get::<Option<i64>, _>(col) {
        return Ok(opt_i64.map(|v| v.to_string()));
    }
    if let Ok(opt_i32) = row.try_get::<Option<i32>, _>(col) {
        return Ok(opt_i32.map(|v| v.to_string()));
    }
    if let Ok(opt_f64) = row.try_get::<Option<f64>, _>(col) {
        return Ok(opt_f64.map(|v| v.to_string()));
    }
    if let Ok(opt_f32) = row.try_get::<Option<f32>, _>(col) {
        return Ok(opt_f32.map(|v| v.to_string()));
    }
    row.try_get::<Option<String>, _>(col)
}

/// Membaca kolom integer `i64` secara toleran:
/// - `NULL` -> `0` (aman untuk field `i64` non-`Option`)
/// - `BIGINT UNSIGNED` / `INT` 32-bit / `DOUBLE` / string numerik -> `i64`
pub fn try_get_i64_lenient(row: &AnyRow, col: &str) -> Result<i64, Error> {
    Ok(try_get_opt_i64_lenient(row, col)?.unwrap_or(0))
}

/// Versi `Option<i64>` dari [`try_get_i64_lenient`].
pub fn try_get_opt_i64_lenient(row: &AnyRow, col: &str) -> Result<Option<i64>, Error> {
    if let Ok(opt) = row.try_get::<Option<i64>, _>(col) {
        return Ok(opt);
    }
    if let Ok(opt) = row.try_get::<Option<i32>, _>(col) {
        return Ok(opt.map(|v| v as i64));
    }
    if let Ok(opt_f64) = row.try_get::<Option<f64>, _>(col) {
        return Ok(opt_f64.map(|v| v.round() as i64));
    }
    match try_get_opt_string_lenient(row, col) {
        Ok(Some(s)) => Ok(s.trim().parse::<i64>().ok()),
        Ok(None) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Membaca kolom integer `i32` secara toleran (`NULL` -> `0`).
pub fn try_get_i32_lenient(row: &AnyRow, col: &str) -> Result<i32, Error> {
    Ok(try_get_opt_i32_lenient(row, col)?.unwrap_or(0))
}

/// Versi `Option<i32>` dari [`try_get_i32_lenient`].
pub fn try_get_opt_i32_lenient(row: &AnyRow, col: &str) -> Result<Option<i32>, Error> {
    if let Ok(opt) = row.try_get::<Option<i32>, _>(col) {
        return Ok(opt);
    }
    if let Ok(opt) = row.try_get::<Option<i64>, _>(col) {
        return Ok(opt.map(|v| v as i32));
    }
    if let Ok(opt_f64) = row.try_get::<Option<f64>, _>(col) {
        return Ok(opt_f64.map(|v| v.round() as i32));
    }
    match try_get_opt_string_lenient(row, col) {
        Ok(Some(s)) => Ok(s.trim().parse::<i32>().ok()),
        Ok(None) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Membaca kolom `bool` secara toleran (`NULL` -> `false`, mendukung `TINYINT(1)` / `0` / `1`).
pub fn try_get_bool_lenient(row: &AnyRow, col: &str) -> Result<bool, Error> {
    Ok(try_get_opt_bool_lenient(row, col)?.unwrap_or(false))
}

/// Versi `Option<bool>` dari [`try_get_bool_lenient`].
pub fn try_get_opt_bool_lenient(row: &AnyRow, col: &str) -> Result<Option<bool>, Error> {
    if let Ok(opt) = row.try_get::<Option<bool>, _>(col) {
        return Ok(opt);
    }
    if let Ok(opt) = row.try_get::<Option<i64>, _>(col) {
        return Ok(opt.map(|i| i != 0));
    }
    if let Ok(opt) = row.try_get::<Option<i32>, _>(col) {
        return Ok(opt.map(|i| i != 0));
    }
    match try_get_opt_string_lenient(row, col) {
        Ok(Some(s)) => {
            let t = s.trim();
            Ok(Some(t == "1" || t.eq_ignore_ascii_case("true")))
        }
        Ok(None) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Membaca kolom `f64` secara toleran (`NULL` -> `0.0`, mendukung integer/string/decimal bytes).
pub fn try_get_f64_lenient(row: &AnyRow, col: &str) -> Result<f64, Error> {
    Ok(try_get_opt_f64_lenient(row, col)?.unwrap_or(0.0))
}

/// Versi `Option<f64>` dari [`try_get_f64_lenient`].
pub fn try_get_opt_f64_lenient(row: &AnyRow, col: &str) -> Result<Option<f64>, Error> {
    if let Ok(opt) = row.try_get::<Option<f64>, _>(col) {
        return Ok(opt);
    }
    if let Ok(opt) = row.try_get::<Option<f32>, _>(col) {
        return Ok(opt.map(|v| v as f64));
    }
    if let Ok(opt) = row.try_get::<Option<i64>, _>(col) {
        return Ok(opt.map(|v| v as f64));
    }
    if let Ok(opt) = row.try_get::<Option<i32>, _>(col) {
        return Ok(opt.map(|v| v as f64));
    }
    match try_get_opt_string_lenient(row, col) {
        Ok(Some(s)) => Ok(s.trim().parse::<f64>().ok()),
        Ok(None) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Membaca kolom BLOB / biner `Vec<u8>` secara toleran (`NULL` -> `vec![]`).
pub fn try_get_bytes_lenient(row: &AnyRow, col: &str) -> Result<Vec<u8>, Error> {
    Ok(try_get_opt_bytes_lenient(row, col)?.unwrap_or_default())
}

/// Versi `Option<Vec<u8>>` dari [`try_get_bytes_lenient`] (`NULL` -> `None`).
pub fn try_get_opt_bytes_lenient(row: &AnyRow, col: &str) -> Result<Option<Vec<u8>>, Error> {
    if let Ok(opt) = row.try_get::<Option<Vec<u8>>, _>(col) {
        return Ok(opt);
    }
    if let Ok(opt_s) = row.try_get::<Option<String>, _>(col) {
        return Ok(opt_s.map(|s| s.into_bytes()));
    }
    row.try_get::<Option<Vec<u8>>, _>(col)
}

#[cfg(feature = "mysql")]
pub fn try_get_mysql_string_lenient(row: &sqlx::mysql::MySqlRow, col: &str) -> Result<String, Error> {
    Ok(try_get_mysql_opt_string_lenient(row, col)?.unwrap_or_default())
}

#[cfg(feature = "mysql")]
pub fn try_get_mysql_opt_string_lenient(
    row: &sqlx::mysql::MySqlRow,
    col: &str,
) -> Result<Option<String>, Error> {
    if let Ok(opt) = row.try_get::<Option<String>, _>(col) {
        return Ok(opt);
    }
    if let Ok(opt) = row.try_get::<Option<chrono::NaiveDate>, _>(col) {
        return Ok(opt.map(|d| d.format("%Y-%m-%d").to_string()));
    }
    if let Ok(opt) = row.try_get::<Option<chrono::NaiveTime>, _>(col) {
        return Ok(opt.map(|t| t.format("%H:%M:%S").to_string()));
    }
    if let Ok(opt) = row.try_get::<Option<chrono::NaiveDateTime>, _>(col) {
        return Ok(opt.map(|dt| dt.format("%Y-%m-%d %H:%M:%S").to_string()));
    }
    if let Ok(opt) = row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>(col) {
        return Ok(opt.map(|dt| dt.to_rfc3339()));
    }
    if let Ok(opt) = row.try_get::<Option<rust_decimal::Decimal>, _>(col) {
        return Ok(opt.map(|d| d.to_string()));
    }
    if let Ok(opt) = row.try_get::<Option<i64>, _>(col) {
        return Ok(opt.map(|v| v.to_string()));
    }
    if let Ok(opt) = row.try_get::<Option<u64>, _>(col) {
        return Ok(opt.map(|v| v.to_string()));
    }
    if let Ok(opt) = row.try_get::<Option<i32>, _>(col) {
        return Ok(opt.map(|v| v.to_string()));
    }
    if let Ok(opt) = row.try_get::<Option<f64>, _>(col) {
        return Ok(opt.map(|v| v.to_string()));
    }
    if let Ok(opt) = row.try_get::<Option<f32>, _>(col) {
        return Ok(opt.map(|v| v.to_string()));
    }
    if let Ok(opt) = row.try_get::<Option<Vec<u8>>, _>(col) {
        return Ok(opt.map(|b| String::from_utf8_lossy(&b).into_owned()));
    }
    if let Ok(opt) = row.try_get::<Option<serde_json::Value>, _>(col) {
        return Ok(opt.map(|v| v.to_string()));
    }
    row.try_get::<Option<String>, _>(col)
}

#[cfg(feature = "mysql")]
pub fn try_get_mysql_i64_lenient(row: &sqlx::mysql::MySqlRow, col: &str) -> Result<i64, Error> {
    Ok(try_get_mysql_opt_i64_lenient(row, col)?.unwrap_or(0))
}

#[cfg(feature = "mysql")]
pub fn try_get_mysql_opt_i64_lenient(
    row: &sqlx::mysql::MySqlRow,
    col: &str,
) -> Result<Option<i64>, Error> {
    if let Ok(opt) = row.try_get::<Option<i64>, _>(col) {
        return Ok(opt);
    }
    if let Ok(opt) = row.try_get::<Option<u64>, _>(col) {
        return match opt {
            Some(v) => i64::try_from(v)
                .map(Some)
                .map_err(|e| Error::ColumnDecode {
                    index: col.to_string(),
                    source: Box::new(e),
                }),
            None => Ok(None),
        };
    }
    if let Ok(opt) = row.try_get::<Option<i32>, _>(col) {
        return Ok(opt.map(|v| v as i64));
    }
    if let Ok(opt) = row.try_get::<Option<u32>, _>(col) {
        return Ok(opt.map(|v| v as i64));
    }
    if let Ok(opt) = row.try_get::<Option<f64>, _>(col) {
        return Ok(opt.map(|v| v.round() as i64));
    }
    match try_get_mysql_opt_string_lenient(row, col) {
        Ok(Some(s)) => Ok(s.trim().parse::<i64>().ok()),
        Ok(None) => Ok(None),
        Err(e) => Err(e),
    }
}

#[cfg(feature = "mysql")]
pub fn try_get_mysql_i32_lenient(row: &sqlx::mysql::MySqlRow, col: &str) -> Result<i32, Error> {
    Ok(try_get_mysql_opt_i32_lenient(row, col)?.unwrap_or(0))
}

#[cfg(feature = "mysql")]
pub fn try_get_mysql_opt_i32_lenient(
    row: &sqlx::mysql::MySqlRow,
    col: &str,
) -> Result<Option<i32>, Error> {
    if let Ok(opt) = row.try_get::<Option<i32>, _>(col) {
        return Ok(opt);
    }
    if let Ok(opt) = row.try_get::<Option<u32>, _>(col) {
        return Ok(opt.map(|v| v as i32));
    }
    if let Ok(opt) = row.try_get::<Option<i64>, _>(col) {
        return Ok(opt.map(|v| v as i32));
    }
    if let Ok(opt) = row.try_get::<Option<u64>, _>(col) {
        return Ok(opt.map(|v| v as i32));
    }
    match try_get_mysql_opt_string_lenient(row, col) {
        Ok(Some(s)) => Ok(s.trim().parse::<i32>().ok()),
        Ok(None) => Ok(None),
        Err(e) => Err(e),
    }
}

#[cfg(feature = "mysql")]
pub fn try_get_mysql_bool_lenient(row: &sqlx::mysql::MySqlRow, col: &str) -> Result<bool, Error> {
    Ok(try_get_mysql_opt_bool_lenient(row, col)?.unwrap_or(false))
}

#[cfg(feature = "mysql")]
pub fn try_get_mysql_opt_bool_lenient(
    row: &sqlx::mysql::MySqlRow,
    col: &str,
) -> Result<Option<bool>, Error> {
    if let Ok(opt) = row.try_get::<Option<bool>, _>(col) {
        return Ok(opt);
    }
    if let Ok(opt) = row.try_get::<Option<i8>, _>(col) {
        return Ok(opt.map(|i| i != 0));
    }
    if let Ok(opt) = row.try_get::<Option<u8>, _>(col) {
        return Ok(opt.map(|i| i != 0));
    }
    if let Ok(opt) = row.try_get::<Option<i64>, _>(col) {
        return Ok(opt.map(|i| i != 0));
    }
    if let Ok(opt) = row.try_get::<Option<u64>, _>(col) {
        return Ok(opt.map(|i| i != 0));
    }
    match try_get_mysql_opt_string_lenient(row, col) {
        Ok(Some(s)) => {
            let t = s.trim();
            Ok(Some(t == "1" || t.eq_ignore_ascii_case("true")))
        }
        Ok(None) => Ok(None),
        Err(e) => Err(e),
    }
}

#[cfg(feature = "mysql")]
pub fn try_get_mysql_f64_lenient(row: &sqlx::mysql::MySqlRow, col: &str) -> Result<f64, Error> {
    Ok(try_get_mysql_opt_f64_lenient(row, col)?.unwrap_or(0.0))
}

#[cfg(feature = "mysql")]
pub fn try_get_mysql_opt_f64_lenient(
    row: &sqlx::mysql::MySqlRow,
    col: &str,
) -> Result<Option<f64>, Error> {
    if let Ok(opt) = row.try_get::<Option<f64>, _>(col) {
        return Ok(opt);
    }
    if let Ok(opt) = row.try_get::<Option<f32>, _>(col) {
        return Ok(opt.map(|v| v as f64));
    }
    if let Ok(opt) = row.try_get::<Option<rust_decimal::Decimal>, _>(col) {
        return Ok(opt.and_then(|d| d.to_string().parse::<f64>().ok()));
    }
    if let Ok(opt) = row.try_get::<Option<i64>, _>(col) {
        return Ok(opt.map(|v| v as f64));
    }
    if let Ok(opt) = row.try_get::<Option<u64>, _>(col) {
        return Ok(opt.map(|v| v as f64));
    }
    match try_get_mysql_opt_string_lenient(row, col) {
        Ok(Some(s)) => Ok(s.trim().parse::<f64>().ok()),
        Ok(None) => Ok(None),
        Err(e) => Err(e),
    }
}

#[cfg(feature = "mysql")]
pub fn try_get_mysql_bytes_lenient(
    row: &sqlx::mysql::MySqlRow,
    col: &str,
) -> Result<Vec<u8>, Error> {
    Ok(try_get_mysql_opt_bytes_lenient(row, col)?.unwrap_or_default())
}

#[cfg(feature = "mysql")]
pub fn try_get_mysql_opt_bytes_lenient(
    row: &sqlx::mysql::MySqlRow,
    col: &str,
) -> Result<Option<Vec<u8>>, Error> {
    if let Ok(opt) = row.try_get::<Option<Vec<u8>>, _>(col) {
        return Ok(opt);
    }
    if let Ok(opt_s) = row.try_get::<Option<String>, _>(col) {
        return Ok(opt_s.map(|s| s.into_bytes()));
    }
    row.try_get::<Option<Vec<u8>>, _>(col)
}

#[cfg(feature = "mysql")]
pub fn try_mysql_row_to_json(row: &sqlx::mysql::MySqlRow) -> Result<serde_json::Value, Error> {
    use sqlx::{Column, TypeInfo};
    let mut map = serde_json::Map::new();
    for (idx, col) in row.columns().iter().enumerate() {
        let name = col.name();
        if map.contains_key(name) {
            return Err(Error::ColumnDecode {
                index: name.to_string(),
                source: format!("Kolom duplikat '{}' pada hasil query; gunakan alias AS", name).into(),
            });
        }
        let type_name = col.type_info().name().to_ascii_uppercase();
        let val = match type_name.as_str() {
            "BOOLEAN" | "BOOL" => row
                .try_get::<Option<bool>, _>(idx)
                .ok()
                .flatten()
                .map(serde_json::Value::Bool)
                .unwrap_or(serde_json::Value::Null),
            "TINYINT" | "SMALLINT" | "MEDIUMINT" | "INT" | "BIGINT" | "YEAR" => row
                .try_get::<Option<i64>, _>(idx)
                .ok()
                .flatten()
                .map(|v| serde_json::Value::Number(v.into()))
                .unwrap_or(serde_json::Value::Null),
            "TINYINT UNSIGNED" | "SMALLINT UNSIGNED" | "MEDIUMINT UNSIGNED" | "INT UNSIGNED"
            | "BIGINT UNSIGNED" => row
                .try_get::<Option<u64>, _>(idx)
                .ok()
                .flatten()
                .map(|v| serde_json::Value::Number(v.into()))
                .unwrap_or(serde_json::Value::Null),
            "FLOAT" | "DOUBLE" => row
                .try_get::<Option<f64>, _>(idx)
                .ok()
                .flatten()
                .and_then(serde_json::Number::from_f64)
                .map(serde_json::Value::Number)
                .unwrap_or(serde_json::Value::Null),
            "DECIMAL" | "NEWDECIMAL" | "NUMERIC" => row
                .try_get::<Option<rust_decimal::Decimal>, _>(idx)
                .ok()
                .flatten()
                .map(|d| serde_json::Value::String(d.to_string()))
                .unwrap_or(serde_json::Value::Null),
            "DATE" => row
                .try_get::<Option<chrono::NaiveDate>, _>(idx)
                .ok()
                .flatten()
                .map(|d| serde_json::Value::String(d.format("%Y-%m-%d").to_string()))
                .unwrap_or(serde_json::Value::Null),
            "TIME" => row
                .try_get::<Option<chrono::NaiveTime>, _>(idx)
                .ok()
                .flatten()
                .map(|t| serde_json::Value::String(t.format("%H:%M:%S").to_string()))
                .unwrap_or(serde_json::Value::Null),
            "DATETIME" => row
                .try_get::<Option<chrono::NaiveDateTime>, _>(idx)
                .ok()
                .flatten()
                .map(|dt| serde_json::Value::String(dt.format("%Y-%m-%d %H:%M:%S").to_string()))
                .unwrap_or(serde_json::Value::Null),
            "TIMESTAMP" => row
                .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>(idx)
                .ok()
                .flatten()
                .map(|dt| serde_json::Value::String(dt.to_rfc3339()))
                .unwrap_or(serde_json::Value::Null),
            "BLOB" | "TINYBLOB" | "MEDIUMBLOB" | "LONGBLOB" | "BINARY" | "VARBINARY" => row
                .try_get::<Option<Vec<u8>>, _>(idx)
                .ok()
                .flatten()
                .map(|b| serde_json::Value::String(crate::row::encode_base64(&b)))
                .unwrap_or(serde_json::Value::Null),
            "JSON" => row
                .try_get::<Option<serde_json::Value>, _>(idx)
                .ok()
                .flatten()
                .unwrap_or(serde_json::Value::Null),
            _ => {
                if let Ok(opt_s) = row.try_get::<Option<String>, _>(idx) {
                    opt_s
                        .map(serde_json::Value::String)
                        .unwrap_or(serde_json::Value::Null)
                } else if let Ok(opt_b) = row.try_get::<Option<Vec<u8>>, _>(idx) {
                    opt_b
                        .map(|b| serde_json::Value::String(crate::row::encode_base64(&b)))
                        .unwrap_or(serde_json::Value::Null)
                } else {
                    serde_json::Value::Null
                }
            }
        };
        map.insert(name.to_string(), val);
    }
    Ok(serde_json::Value::Object(map))
}

#[cfg(feature = "postgres")]
pub fn try_pg_row_to_json(row: &sqlx::postgres::PgRow) -> Result<serde_json::Value, Error> {
    use sqlx::{Column, TypeInfo};
    let mut map = serde_json::Map::new();
    for (idx, col) in row.columns().iter().enumerate() {
        let name = col.name();
        if map.contains_key(name) {
            return Err(Error::ColumnDecode {
                index: name.to_string(),
                source: format!("Kolom duplikat '{}' pada hasil query; gunakan alias AS", name).into(),
            });
        }
        let type_name = col.type_info().name().to_ascii_uppercase();
        let val = match type_name.as_str() {
            "BOOL" => row
                .try_get::<Option<bool>, _>(idx)
                .ok()
                .flatten()
                .map(serde_json::Value::Bool)
                .unwrap_or(serde_json::Value::Null),
            "INT2" => row
                .try_get::<Option<i16>, _>(idx)
                .ok()
                .flatten()
                .map(|v| serde_json::Value::Number((v as i64).into()))
                .unwrap_or(serde_json::Value::Null),
            "INT4" => row
                .try_get::<Option<i32>, _>(idx)
                .ok()
                .flatten()
                .map(|v| serde_json::Value::Number((v as i64).into()))
                .unwrap_or(serde_json::Value::Null),
            "INT8" => row
                .try_get::<Option<i64>, _>(idx)
                .ok()
                .flatten()
                .map(|v| serde_json::Value::Number(v.into()))
                .unwrap_or(serde_json::Value::Null),
            "FLOAT4" => row
                .try_get::<Option<f32>, _>(idx)
                .ok()
                .flatten()
                .and_then(|v| serde_json::Number::from_f64(v as f64))
                .map(serde_json::Value::Number)
                .unwrap_or(serde_json::Value::Null),
            "FLOAT8" => row
                .try_get::<Option<f64>, _>(idx)
                .ok()
                .flatten()
                .and_then(serde_json::Number::from_f64)
                .map(serde_json::Value::Number)
                .unwrap_or(serde_json::Value::Null),
            "NUMERIC" => row
                .try_get::<Option<rust_decimal::Decimal>, _>(idx)
                .ok()
                .flatten()
                .map(|d| serde_json::Value::String(d.to_string()))
                .unwrap_or(serde_json::Value::Null),
            "DATE" => row
                .try_get::<Option<chrono::NaiveDate>, _>(idx)
                .ok()
                .flatten()
                .map(|d| serde_json::Value::String(d.format("%Y-%m-%d").to_string()))
                .unwrap_or(serde_json::Value::Null),
            "TIME" => row
                .try_get::<Option<chrono::NaiveTime>, _>(idx)
                .ok()
                .flatten()
                .map(|t| serde_json::Value::String(t.format("%H:%M:%S").to_string()))
                .unwrap_or(serde_json::Value::Null),
            "TIMESTAMP" => row
                .try_get::<Option<chrono::NaiveDateTime>, _>(idx)
                .ok()
                .flatten()
                .map(|dt| serde_json::Value::String(dt.format("%Y-%m-%d %H:%M:%S").to_string()))
                .unwrap_or(serde_json::Value::Null),
            "TIMESTAMPTZ" => row
                .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>(idx)
                .ok()
                .flatten()
                .map(|dt| serde_json::Value::String(dt.to_rfc3339()))
                .unwrap_or(serde_json::Value::Null),
            "UUID" => row
                .try_get::<Option<uuid::Uuid>, _>(idx)
                .ok()
                .flatten()
                .map(|u| serde_json::Value::String(u.to_string()))
                .unwrap_or(serde_json::Value::Null),
            "BYTEA" => row
                .try_get::<Option<Vec<u8>>, _>(idx)
                .ok()
                .flatten()
                .map(|b| serde_json::Value::String(crate::row::encode_base64(&b)))
                .unwrap_or(serde_json::Value::Null),
            "JSON" | "JSONB" => row
                .try_get::<Option<serde_json::Value>, _>(idx)
                .ok()
                .flatten()
                .unwrap_or(serde_json::Value::Null),
            _ => row
                .try_get::<Option<String>, _>(idx)
                .ok()
                .flatten()
                .map(serde_json::Value::String)
                .unwrap_or(serde_json::Value::Null),
        };
        map.insert(name.to_string(), val);
    }
    Ok(serde_json::Value::Object(map))
}

#[cfg(feature = "sqlite")]
pub fn try_sqlite_row_to_json(row: &sqlx::sqlite::SqliteRow) -> Result<serde_json::Value, Error> {
    use sqlx::Column;
    let mut map = serde_json::Map::new();
    for (idx, col) in row.columns().iter().enumerate() {
        let name = col.name();
        if map.contains_key(name) {
            return Err(Error::ColumnDecode {
                index: name.to_string(),
                source: format!("Kolom duplikat '{}' pada hasil query; gunakan alias AS", name).into(),
            });
        }
        let val = if let Ok(opt_i) = row.try_get::<Option<i64>, _>(idx) {
            opt_i
                .map(|v| serde_json::Value::Number(v.into()))
                .unwrap_or(serde_json::Value::Null)
        } else if let Ok(opt_f) = row.try_get::<Option<f64>, _>(idx) {
            opt_f
                .and_then(serde_json::Number::from_f64)
                .map(serde_json::Value::Number)
                .unwrap_or(serde_json::Value::Null)
        } else if let Ok(opt_s) = row.try_get::<Option<String>, _>(idx) {
            opt_s
                .map(serde_json::Value::String)
                .unwrap_or(serde_json::Value::Null)
        } else if let Ok(opt_b) = row.try_get::<Option<Vec<u8>>, _>(idx) {
            opt_b
                .map(|b| serde_json::Value::String(crate::row::encode_base64(&b)))
                .unwrap_or(serde_json::Value::Null)
        } else {
            serde_json::Value::Null
        };
        map.insert(name.to_string(), val);
    }
    Ok(serde_json::Value::Object(map))
}

#[cfg(feature = "sqlite")]
pub fn try_get_sqlite_string_lenient(
    row: &sqlx::sqlite::SqliteRow,
    col: &str,
) -> Result<String, Error> {
    Ok(try_get_sqlite_opt_string_lenient(row, col)?.unwrap_or_default())
}

#[cfg(feature = "sqlite")]
pub fn try_get_sqlite_opt_string_lenient(
    row: &sqlx::sqlite::SqliteRow,
    col: &str,
) -> Result<Option<String>, Error> {
    if let Ok(opt) = row.try_get::<Option<String>, _>(col) {
        return Ok(opt);
    }
    if let Ok(opt) = row.try_get::<Option<Vec<u8>>, _>(col) {
        return Ok(opt.map(|b| String::from_utf8_lossy(&b).into_owned()));
    }
    if let Ok(opt) = row.try_get::<Option<i64>, _>(col) {
        return Ok(opt.map(|v| v.to_string()));
    }
    if let Ok(opt) = row.try_get::<Option<f64>, _>(col) {
        return Ok(opt.map(|v| v.to_string()));
    }
    row.try_get::<Option<String>, _>(col)
}

#[cfg(feature = "sqlite")]
pub fn try_get_sqlite_i64_lenient(
    row: &sqlx::sqlite::SqliteRow,
    col: &str,
) -> Result<i64, Error> {
    Ok(try_get_sqlite_opt_i64_lenient(row, col)?.unwrap_or(0))
}

#[cfg(feature = "sqlite")]
pub fn try_get_sqlite_opt_i64_lenient(
    row: &sqlx::sqlite::SqliteRow,
    col: &str,
) -> Result<Option<i64>, Error> {
    if let Ok(opt) = row.try_get::<Option<i64>, _>(col) {
        return Ok(opt);
    }
    if let Ok(opt) = row.try_get::<Option<f64>, _>(col) {
        return Ok(opt.map(|v| v.round() as i64));
    }
    match try_get_sqlite_opt_string_lenient(row, col) {
        Ok(Some(s)) => Ok(s.trim().parse::<i64>().ok()),
        Ok(None) => Ok(None),
        Err(e) => Err(e),
    }
}

#[cfg(feature = "sqlite")]
pub fn try_get_sqlite_i32_lenient(
    row: &sqlx::sqlite::SqliteRow,
    col: &str,
) -> Result<i32, Error> {
    Ok(try_get_sqlite_opt_i32_lenient(row, col)?.unwrap_or(0))
}

#[cfg(feature = "sqlite")]
pub fn try_get_sqlite_opt_i32_lenient(
    row: &sqlx::sqlite::SqliteRow,
    col: &str,
) -> Result<Option<i32>, Error> {
    Ok(try_get_sqlite_opt_i64_lenient(row, col)?.map(|v| v as i32))
}

#[cfg(feature = "sqlite")]
pub fn try_get_sqlite_bool_lenient(
    row: &sqlx::sqlite::SqliteRow,
    col: &str,
) -> Result<bool, Error> {
    Ok(try_get_sqlite_opt_bool_lenient(row, col)?.unwrap_or(false))
}

#[cfg(feature = "sqlite")]
pub fn try_get_sqlite_opt_bool_lenient(
    row: &sqlx::sqlite::SqliteRow,
    col: &str,
) -> Result<Option<bool>, Error> {
    if let Ok(opt) = row.try_get::<Option<bool>, _>(col) {
        return Ok(opt);
    }
    if let Ok(opt) = row.try_get::<Option<i64>, _>(col) {
        return Ok(opt.map(|i| i != 0));
    }
    match try_get_sqlite_opt_string_lenient(row, col) {
        Ok(Some(s)) => {
            let t = s.trim();
            Ok(Some(t == "1" || t.eq_ignore_ascii_case("true")))
        }
        Ok(None) => Ok(None),
        Err(e) => Err(e),
    }
}

#[cfg(feature = "sqlite")]
pub fn try_get_sqlite_f64_lenient(
    row: &sqlx::sqlite::SqliteRow,
    col: &str,
) -> Result<f64, Error> {
    Ok(try_get_sqlite_opt_f64_lenient(row, col)?.unwrap_or(0.0))
}

#[cfg(feature = "sqlite")]
pub fn try_get_sqlite_opt_f64_lenient(
    row: &sqlx::sqlite::SqliteRow,
    col: &str,
) -> Result<Option<f64>, Error> {
    if let Ok(opt) = row.try_get::<Option<f64>, _>(col) {
        return Ok(opt);
    }
    if let Ok(opt) = row.try_get::<Option<i64>, _>(col) {
        return Ok(opt.map(|v| v as f64));
    }
    match try_get_sqlite_opt_string_lenient(row, col) {
        Ok(Some(s)) => Ok(s.trim().parse::<f64>().ok()),
        Ok(None) => Ok(None),
        Err(e) => Err(e),
    }
}

#[cfg(feature = "sqlite")]
pub fn try_get_sqlite_bytes_lenient(
    row: &sqlx::sqlite::SqliteRow,
    col: &str,
) -> Result<Vec<u8>, Error> {
    Ok(try_get_sqlite_opt_bytes_lenient(row, col)?.unwrap_or_default())
}

#[cfg(feature = "sqlite")]
pub fn try_get_sqlite_opt_bytes_lenient(
    row: &sqlx::sqlite::SqliteRow,
    col: &str,
) -> Result<Option<Vec<u8>>, Error> {
    if let Ok(opt) = row.try_get::<Option<Vec<u8>>, _>(col) {
        return Ok(opt);
    }
    if let Ok(opt_s) = row.try_get::<Option<String>, _>(col) {
        return Ok(opt_s.map(|s| s.into_bytes()));
    }
    row.try_get::<Option<Vec<u8>>, _>(col)
}

#[cfg(feature = "postgres")]
pub fn try_get_pg_string_lenient(
    row: &sqlx::postgres::PgRow,
    col: &str,
) -> Result<String, Error> {
    Ok(try_get_pg_opt_string_lenient(row, col)?.unwrap_or_default())
}

#[cfg(feature = "postgres")]
pub fn try_get_pg_opt_string_lenient(
    row: &sqlx::postgres::PgRow,
    col: &str,
) -> Result<Option<String>, Error> {
    if let Ok(opt) = row.try_get::<Option<String>, _>(col) {
        return Ok(opt);
    }
    if let Ok(opt) = row.try_get::<Option<chrono::NaiveDate>, _>(col) {
        return Ok(opt.map(|d| d.format("%Y-%m-%d").to_string()));
    }
    if let Ok(opt) = row.try_get::<Option<chrono::NaiveTime>, _>(col) {
        return Ok(opt.map(|t| t.format("%H:%M:%S").to_string()));
    }
    if let Ok(opt) = row.try_get::<Option<chrono::NaiveDateTime>, _>(col) {
        return Ok(opt.map(|dt| dt.format("%Y-%m-%d %H:%M:%S").to_string()));
    }
    if let Ok(opt) = row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>(col) {
        return Ok(opt.map(|dt| dt.to_rfc3339()));
    }
    if let Ok(opt) = row.try_get::<Option<rust_decimal::Decimal>, _>(col) {
        return Ok(opt.map(|d| d.to_string()));
    }
    if let Ok(opt) = row.try_get::<Option<uuid::Uuid>, _>(col) {
        return Ok(opt.map(|u| u.to_string()));
    }
    if let Ok(opt) = row.try_get::<Option<i64>, _>(col) {
        return Ok(opt.map(|v| v.to_string()));
    }
    if let Ok(opt) = row.try_get::<Option<i32>, _>(col) {
        return Ok(opt.map(|v| v.to_string()));
    }
    if let Ok(opt) = row.try_get::<Option<f64>, _>(col) {
        return Ok(opt.map(|v| v.to_string()));
    }
    if let Ok(opt) = row.try_get::<Option<Vec<u8>>, _>(col) {
        return Ok(opt.map(|b| String::from_utf8_lossy(&b).into_owned()));
    }
    row.try_get::<Option<String>, _>(col)
}

#[cfg(feature = "postgres")]
pub fn try_get_pg_i64_lenient(row: &sqlx::postgres::PgRow, col: &str) -> Result<i64, Error> {
    Ok(try_get_pg_opt_i64_lenient(row, col)?.unwrap_or(0))
}

#[cfg(feature = "postgres")]
pub fn try_get_pg_opt_i64_lenient(
    row: &sqlx::postgres::PgRow,
    col: &str,
) -> Result<Option<i64>, Error> {
    if let Ok(opt) = row.try_get::<Option<i64>, _>(col) {
        return Ok(opt);
    }
    if let Ok(opt) = row.try_get::<Option<i32>, _>(col) {
        return Ok(opt.map(|v| v as i64));
    }
    if let Ok(opt) = row.try_get::<Option<i16>, _>(col) {
        return Ok(opt.map(|v| v as i64));
    }
    if let Ok(opt) = row.try_get::<Option<f64>, _>(col) {
        return Ok(opt.map(|v| v.round() as i64));
    }
    match try_get_pg_opt_string_lenient(row, col) {
        Ok(Some(s)) => Ok(s.trim().parse::<i64>().ok()),
        Ok(None) => Ok(None),
        Err(e) => Err(e),
    }
}

#[cfg(feature = "postgres")]
pub fn try_get_pg_i32_lenient(row: &sqlx::postgres::PgRow, col: &str) -> Result<i32, Error> {
    Ok(try_get_pg_opt_i32_lenient(row, col)?.unwrap_or(0))
}

#[cfg(feature = "postgres")]
pub fn try_get_pg_opt_i32_lenient(
    row: &sqlx::postgres::PgRow,
    col: &str,
) -> Result<Option<i32>, Error> {
    Ok(try_get_pg_opt_i64_lenient(row, col)?.map(|v| v as i32))
}

#[cfg(feature = "postgres")]
pub fn try_get_pg_bool_lenient(row: &sqlx::postgres::PgRow, col: &str) -> Result<bool, Error> {
    Ok(try_get_pg_opt_bool_lenient(row, col)?.unwrap_or(false))
}

#[cfg(feature = "postgres")]
pub fn try_get_pg_opt_bool_lenient(
    row: &sqlx::postgres::PgRow,
    col: &str,
) -> Result<Option<bool>, Error> {
    if let Ok(opt) = row.try_get::<Option<bool>, _>(col) {
        return Ok(opt);
    }
    if let Ok(opt) = row.try_get::<Option<i64>, _>(col) {
        return Ok(opt.map(|i| i != 0));
    }
    match try_get_pg_opt_string_lenient(row, col) {
        Ok(Some(s)) => {
            let t = s.trim();
            Ok(Some(t == "1" || t.eq_ignore_ascii_case("true")))
        }
        Ok(None) => Ok(None),
        Err(e) => Err(e),
    }
}

#[cfg(feature = "postgres")]
pub fn try_get_pg_f64_lenient(row: &sqlx::postgres::PgRow, col: &str) -> Result<f64, Error> {
    Ok(try_get_pg_opt_f64_lenient(row, col)?.unwrap_or(0.0))
}

#[cfg(feature = "postgres")]
pub fn try_get_pg_opt_f64_lenient(
    row: &sqlx::postgres::PgRow,
    col: &str,
) -> Result<Option<f64>, Error> {
    if let Ok(opt) = row.try_get::<Option<f64>, _>(col) {
        return Ok(opt);
    }
    if let Ok(opt) = row.try_get::<Option<f32>, _>(col) {
        return Ok(opt.map(|v| v as f64));
    }
    if let Ok(opt) = row.try_get::<Option<rust_decimal::Decimal>, _>(col) {
        return Ok(opt.and_then(|d| d.to_string().parse::<f64>().ok()));
    }
    if let Ok(opt) = row.try_get::<Option<i64>, _>(col) {
        return Ok(opt.map(|v| v as f64));
    }
    match try_get_pg_opt_string_lenient(row, col) {
        Ok(Some(s)) => Ok(s.trim().parse::<f64>().ok()),
        Ok(None) => Ok(None),
        Err(e) => Err(e),
    }
}

#[cfg(feature = "postgres")]
pub fn try_get_pg_bytes_lenient(
    row: &sqlx::postgres::PgRow,
    col: &str,
) -> Result<Vec<u8>, Error> {
    Ok(try_get_pg_opt_bytes_lenient(row, col)?.unwrap_or_default())
}

#[cfg(feature = "postgres")]
pub fn try_get_pg_opt_bytes_lenient(
    row: &sqlx::postgres::PgRow,
    col: &str,
) -> Result<Option<Vec<u8>>, Error> {
    if let Ok(opt) = row.try_get::<Option<Vec<u8>>, _>(col) {
        return Ok(opt);
    }
    if let Ok(opt_s) = row.try_get::<Option<String>, _>(col) {
        return Ok(opt_s.map(|s| s.into_bytes()));
    }
    row.try_get::<Option<Vec<u8>>, _>(col)
}
