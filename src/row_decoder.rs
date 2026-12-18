#[cfg(feature = "any-fallback")]
use sqlx::any::AnyRow;
use sqlx::{Error, Row};

/// Membaca kolom string secara toleran dari `AnyRow`:
/// - `NULL` -> `""` (aman untuk field `String` non-`Option`)
/// - `TEXT` / `BLOB` -> `String::from_utf8_lossy`
/// - `INT` / `BIGINT` / `FLOAT` / `DOUBLE` / `DECIMAL` -> `.to_string()`
#[cfg(feature = "any-fallback")]
pub fn try_get_string_lenient(row: &AnyRow, col: &str) -> Result<String, Error> {
    Ok(try_get_opt_string_lenient(row, col)?.unwrap_or_default())
}

/// Versi `Option<String>` dari [`try_get_string_lenient`] (menjaga nilai `NULL` tetap `None`).
#[cfg(feature = "any-fallback")]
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
#[cfg(feature = "any-fallback")]
pub fn try_get_i64_lenient(row: &AnyRow, col: &str) -> Result<i64, Error> {
    Ok(try_get_opt_i64_lenient(row, col)?.unwrap_or(0))
}

/// Versi `Option<i64>` dari [`try_get_i64_lenient`].
#[cfg(feature = "any-fallback")]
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
#[cfg(feature = "any-fallback")]
pub fn try_get_i32_lenient(row: &AnyRow, col: &str) -> Result<i32, Error> {
    Ok(try_get_opt_i32_lenient(row, col)?.unwrap_or(0))
}

/// Versi `Option<i32>` dari [`try_get_i32_lenient`].
#[cfg(feature = "any-fallback")]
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
#[cfg(feature = "any-fallback")]
pub fn try_get_bool_lenient(row: &AnyRow, col: &str) -> Result<bool, Error> {
    Ok(try_get_opt_bool_lenient(row, col)?.unwrap_or(false))
}

/// Versi `Option<bool>` dari [`try_get_bool_lenient`].
#[cfg(feature = "any-fallback")]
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
#[cfg(feature = "any-fallback")]
pub fn try_get_f64_lenient(row: &AnyRow, col: &str) -> Result<f64, Error> {
    Ok(try_get_opt_f64_lenient(row, col)?.unwrap_or(0.0))
}

/// Versi `Option<f64>` dari [`try_get_f64_lenient`].
#[cfg(feature = "any-fallback")]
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
#[cfg(feature = "any-fallback")]
pub fn try_get_bytes_lenient(row: &AnyRow, col: &str) -> Result<Vec<u8>, Error> {
    Ok(try_get_opt_bytes_lenient(row, col)?.unwrap_or_default())
}

/// Versi `Option<Vec<u8>>` dari [`try_get_bytes_lenient`] (`NULL` -> `None`).
#[cfg(feature = "any-fallback")]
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
pub fn try_get_mysql_string_lenient(
    row: &sqlx::mysql::MySqlRow,
    col: &str,
) -> Result<String, Error> {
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
            Some(v) => i64::try_from(v).map(Some).map_err(|e| Error::ColumnDecode {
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
                source: format!(
                    "Kolom duplikat '{}' pada hasil query; gunakan alias AS",
                    name
                )
                .into(),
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
                .try_get::<Option<String>, _>(idx)
                .ok()
                .flatten()
                .or_else(|| {
                    row.try_get::<Option<chrono::NaiveTime>, _>(idx)
                        .ok()
                        .flatten()
                        .map(|t| t.format("%H:%M:%S").to_string())
                })
                .map(serde_json::Value::String)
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
            "CHAR" | "VARCHAR" | "TINYTEXT" | "TEXT" | "MEDIUMTEXT" | "LONGTEXT" | "ENUM"
            | "SET" => row
                .try_get::<Option<String>, _>(idx)
                .ok()
                .flatten()
                .map(serde_json::Value::String)
                .unwrap_or(serde_json::Value::Null),
            _ => {
                return Err(Error::ColumnDecode {
                    index: name.to_string(),
                    source: format!(
                        "kolom \"{}\": tipe MySQL {} tidak didukung oleh dekoder Pakem",
                        name, type_name
                    )
                    .into(),
                });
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
                source: format!(
                    "Kolom duplikat '{}' pada hasil query; gunakan alias AS",
                    name
                )
                .into(),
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
                .try_get::<Option<String>, _>(idx)
                .ok()
                .flatten()
                .or_else(|| {
                    row.try_get::<Option<chrono::NaiveTime>, _>(idx)
                        .ok()
                        .flatten()
                        .map(|t| t.format("%H:%M:%S").to_string())
                })
                .map(serde_json::Value::String)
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
            "TEXT" | "VARCHAR" | "BPCHAR" | "CHAR" | "NAME" | "CITEXT" | "UNKNOWN" => row
                .try_get::<Option<String>, _>(idx)
                .ok()
                .flatten()
                .map(serde_json::Value::String)
                .unwrap_or(serde_json::Value::Null),
            _ => {
                return Err(Error::ColumnDecode {
                    index: name.to_string(),
                    source: format!(
                        "kolom \"{}\": tipe PostgreSQL {} tidak bisa dibaca sebagai teks/JSON secara langsung",
                        name, type_name
                    )
                    .into(),
                });
            }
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
                source: format!(
                    "Kolom duplikat '{}' pada hasil query; gunakan alias AS",
                    name
                )
                .into(),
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
pub fn try_get_sqlite_i64_lenient(row: &sqlx::sqlite::SqliteRow, col: &str) -> Result<i64, Error> {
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
pub fn try_get_sqlite_i32_lenient(row: &sqlx::sqlite::SqliteRow, col: &str) -> Result<i32, Error> {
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
pub fn try_get_sqlite_f64_lenient(row: &sqlx::sqlite::SqliteRow, col: &str) -> Result<f64, Error> {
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
pub fn try_get_pg_string_lenient(row: &sqlx::postgres::PgRow, col: &str) -> Result<String, Error> {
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
pub fn try_get_pg_bytes_lenient(row: &sqlx::postgres::PgRow, col: &str) -> Result<Vec<u8>, Error> {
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

fn col_decode_err(col: &str, msg: impl Into<String>) -> Error {
    Error::ColumnDecode {
        index: col.to_string(),
        source: msg.into().into(),
    }
}

fn is_mysql_zero_date(s: &str) -> bool {
    let t = s.trim();
    t == "0000-00-00" || t.starts_with("0000-00-00 00:00:00")
}

fn parse_naive_date_str(col: &str, s: &str) -> Result<chrono::NaiveDate, Error> {
    let t = s.trim();
    chrono::NaiveDate::parse_from_str(t, "%Y-%m-%d")
        .or_else(|_| {
            t.get(..10)
                .ok_or(())
                .and_then(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").map_err(|_| ()))
        })
        .map_err(|_| {
            col_decode_err(
                col,
                format!("kolom \"{col}\": '{t}' tidak bisa dibaca sebagai NaiveDate"),
            )
        })
}

fn parse_naive_datetime_str(col: &str, s: &str) -> Result<chrono::NaiveDateTime, Error> {
    let t = s.trim();
    const FMTS: &[&str] = &[
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%dT%H:%M:%S%.fZ",
        "%Y-%m-%dT%H:%M:%SZ",
    ];
    for fmt in FMTS {
        if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(t, fmt) {
            return Ok(dt);
        }
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(t) {
        return Ok(dt.naive_utc());
    }
    Err(col_decode_err(
        col,
        format!("kolom \"{col}\": '{t}' tidak bisa dibaca sebagai NaiveDateTime"),
    ))
}

fn parse_datetime_utc_str(col: &str, s: &str) -> Result<chrono::DateTime<chrono::Utc>, Error> {
    let t = s.trim();
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(t) {
        return Ok(dt.with_timezone(&chrono::Utc));
    }
    let naive = parse_naive_datetime_str(col, t)?;
    Ok(chrono::DateTime::<chrono::Utc>::from_naive_utc_and_offset(
        naive,
        chrono::Utc,
    ))
}

macro_rules! maybe_try_get {
    (true, $row:expr, $col:expr, $ty:ty) => {
        if let Ok(opt) = $row.try_get::<Option<$ty>, _>($col) {
            return Ok(opt);
        }
    };
    (false, $row:expr, $col:expr, $ty:ty) => {};
}

macro_rules! impl_extended_lenient_decoders {
    (
        $row_ty:ty,
        $opt_str_fn:ident,
        $supports_u64_native:tt,
        $supports_decimal_native:tt,
        $supports_chrono_native:tt,
        $supports_json_native:tt,
        $fn_u64:ident, $fn_opt_u64:ident,
        $fn_u32:ident, $fn_opt_u32:ident,
        $fn_dec:ident, $fn_opt_dec:ident,
        $fn_date:ident, $fn_opt_date:ident,
        $fn_dt:ident, $fn_opt_dt:ident,
        $fn_utc:ident, $fn_opt_utc:ident,
        $fn_json:ident, $fn_opt_json:ident
    ) => {
        pub fn $fn_u64(row: &$row_ty, col: &str) -> Result<u64, Error> {
            Ok($fn_opt_u64(row, col)?.unwrap_or(0))
        }

        pub fn $fn_opt_u64(row: &$row_ty, col: &str) -> Result<Option<u64>, Error> {
            maybe_try_get!($supports_u64_native, row, col, u64);
            if let Ok(opt) = row.try_get::<Option<i64>, _>(col) {
                return match opt {
                    None => Ok(None),
                    Some(v) => u64::try_from(v).map(Some).map_err(|_| {
                        col_decode_err(
                            col,
                            format!("kolom \"{col}\": nilai negatif {v} tidak bisa dibaca sebagai u64"),
                        )
                    }),
                };
            }
            if let Some(s) = $opt_str_fn(row, col)? {
                let parsed = s.trim().parse::<u64>().map_err(|_| {
                    col_decode_err(
                        col,
                        format!("kolom \"{col}\": '{s}' tidak bisa dibaca sebagai u64"),
                    )
                })?;
                return Ok(Some(parsed));
            }
            Ok(None)
        }

        pub fn $fn_u32(row: &$row_ty, col: &str) -> Result<u32, Error> {
            Ok($fn_opt_u32(row, col)?.unwrap_or(0))
        }

        pub fn $fn_opt_u32(row: &$row_ty, col: &str) -> Result<Option<u32>, Error> {
            match $fn_opt_u64(row, col)? {
                None => Ok(None),
                Some(v) => u32::try_from(v).map(Some).map_err(|_| {
                    col_decode_err(col, format!("kolom \"{col}\": nilai {v} melebihi batas u32"))
                }),
            }
        }

        pub fn $fn_dec(row: &$row_ty, col: &str) -> Result<rust_decimal::Decimal, Error> {
            $fn_opt_dec(row, col)?.ok_or_else(|| {
                col_decode_err(
                    col,
                    format!("kolom \"{col}\": bernilai NULL, tidak bisa dibaca sebagai Decimal"),
                )
            })
        }

        pub fn $fn_opt_dec(
            row: &$row_ty,
            col: &str,
        ) -> Result<Option<rust_decimal::Decimal>, Error> {
            maybe_try_get!($supports_decimal_native, row, col, rust_decimal::Decimal);
            if let Ok(opt_s) = row.try_get::<Option<String>, _>(col) {
                return match opt_s {
                    None => Ok(None),
                    Some(s) => s.trim().parse::<rust_decimal::Decimal>().map(Some).map_err(|_| {
                        col_decode_err(
                            col,
                            format!("kolom \"{col}\": '{s}' tidak bisa dibaca sebagai Decimal"),
                        )
                    }),
                };
            }
            if let Ok(opt_i) = row.try_get::<Option<i64>, _>(col) {
                return Ok(opt_i.map(rust_decimal::Decimal::from));
            }
            if let Ok(opt_f) = row.try_get::<Option<f64>, _>(col) {
                return match opt_f {
                    None => Ok(None),
                    Some(f) => rust_decimal::Decimal::try_from(f).map(Some).map_err(|_| {
                        col_decode_err(
                            col,
                            format!("kolom \"{col}\": float {f} tidak bisa dibaca sebagai Decimal"),
                        )
                    }),
                };
            }
            Ok(None)
        }

        pub fn $fn_date(row: &$row_ty, col: &str) -> Result<chrono::NaiveDate, Error> {
            $fn_opt_date(row, col)?.ok_or_else(|| {
                col_decode_err(
                    col,
                    format!("kolom \"{col}\": bernilai NULL atau zero-date, tidak bisa dibaca sebagai NaiveDate"),
                )
            })
        }

        pub fn $fn_opt_date(row: &$row_ty, col: &str) -> Result<Option<chrono::NaiveDate>, Error> {
            maybe_try_get!($supports_chrono_native, row, col, chrono::NaiveDate);
            if let Some(s) = $opt_str_fn(row, col)? {
                if is_mysql_zero_date(&s) {
                    eprintln!("⚠️  [pakem-orm] Zero-date pada kolom \"{col}\" dibaca sebagai None");
                    return Ok(None);
                }
                return parse_naive_date_str(col, &s).map(Some);
            }
            Ok(None)
        }

        pub fn $fn_dt(row: &$row_ty, col: &str) -> Result<chrono::NaiveDateTime, Error> {
            $fn_opt_dt(row, col)?.ok_or_else(|| {
                col_decode_err(
                    col,
                    format!("kolom \"{col}\": bernilai NULL atau zero-datetime, tidak bisa dibaca sebagai NaiveDateTime"),
                )
            })
        }

        pub fn $fn_opt_dt(
            row: &$row_ty,
            col: &str,
        ) -> Result<Option<chrono::NaiveDateTime>, Error> {
            maybe_try_get!($supports_chrono_native, row, col, chrono::NaiveDateTime);
            if let Some(s) = $opt_str_fn(row, col)? {
                if is_mysql_zero_date(&s) {
                    eprintln!("⚠️  [pakem-orm] Zero-datetime pada kolom \"{col}\" dibaca sebagai None");
                    return Ok(None);
                }
                return parse_naive_datetime_str(col, &s).map(Some);
            }
            Ok(None)
        }

        pub fn $fn_utc(row: &$row_ty, col: &str) -> Result<chrono::DateTime<chrono::Utc>, Error> {
            $fn_opt_utc(row, col)?.ok_or_else(|| {
                col_decode_err(
                    col,
                    format!("kolom \"{col}\": bernilai NULL, tidak bisa dibaca sebagai DateTime<Utc>"),
                )
            })
        }

        pub fn $fn_opt_utc(
            row: &$row_ty,
            col: &str,
        ) -> Result<Option<chrono::DateTime<chrono::Utc>>, Error> {
            maybe_try_get!($supports_chrono_native, row, col, chrono::DateTime<chrono::Utc>);
            if let Some(s) = $opt_str_fn(row, col)? {
                if is_mysql_zero_date(&s) {
                    return Ok(None);
                }
                return parse_datetime_utc_str(col, &s).map(Some);
            }
            Ok(None)
        }

        pub fn $fn_json(row: &$row_ty, col: &str) -> Result<serde_json::Value, Error> {
            Ok($fn_opt_json(row, col)?.unwrap_or(serde_json::Value::Null))
        }

        pub fn $fn_opt_json(
            row: &$row_ty,
            col: &str,
        ) -> Result<Option<serde_json::Value>, Error> {
            maybe_try_get!($supports_json_native, row, col, serde_json::Value);
            if let Some(s) = $opt_str_fn(row, col)? {
                let v = serde_json::from_str::<serde_json::Value>(&s).map_err(|e| {
                    col_decode_err(col, format!("kolom \"{col}\": JSON tidak valid ({e})"))
                })?;
                return Ok(Some(v));
            }
            Ok(None)
        }
    };
}

#[cfg(feature = "sqlite")]
impl_extended_lenient_decoders!(
    sqlx::sqlite::SqliteRow,
    try_get_sqlite_opt_string_lenient,
    false,
    false,
    true,
    false,
    try_get_sqlite_u64_lenient,
    try_get_sqlite_opt_u64_lenient,
    try_get_sqlite_u32_lenient,
    try_get_sqlite_opt_u32_lenient,
    try_get_sqlite_decimal_lenient,
    try_get_sqlite_opt_decimal_lenient,
    try_get_sqlite_naive_date_lenient,
    try_get_sqlite_opt_naive_date_lenient,
    try_get_sqlite_naive_datetime_lenient,
    try_get_sqlite_opt_naive_datetime_lenient,
    try_get_sqlite_datetime_utc_lenient,
    try_get_sqlite_opt_datetime_utc_lenient,
    try_get_sqlite_json_value_lenient,
    try_get_sqlite_opt_json_value_lenient
);

#[cfg(feature = "postgres")]
impl_extended_lenient_decoders!(
    sqlx::postgres::PgRow,
    try_get_pg_opt_string_lenient,
    false,
    true,
    true,
    true,
    try_get_pg_u64_lenient,
    try_get_pg_opt_u64_lenient,
    try_get_pg_u32_lenient,
    try_get_pg_opt_u32_lenient,
    try_get_pg_decimal_lenient,
    try_get_pg_opt_decimal_lenient,
    try_get_pg_naive_date_lenient,
    try_get_pg_opt_naive_date_lenient,
    try_get_pg_naive_datetime_lenient,
    try_get_pg_opt_naive_datetime_lenient,
    try_get_pg_datetime_utc_lenient,
    try_get_pg_opt_datetime_utc_lenient,
    try_get_pg_json_value_lenient,
    try_get_pg_opt_json_value_lenient
);

#[cfg(feature = "mysql")]
impl_extended_lenient_decoders!(
    sqlx::mysql::MySqlRow,
    try_get_mysql_opt_string_lenient,
    true,
    true,
    true,
    true,
    try_get_mysql_u64_lenient,
    try_get_mysql_opt_u64_lenient,
    try_get_mysql_u32_lenient,
    try_get_mysql_opt_u32_lenient,
    try_get_mysql_decimal_lenient,
    try_get_mysql_opt_decimal_lenient,
    try_get_mysql_naive_date_lenient,
    try_get_mysql_opt_naive_date_lenient,
    try_get_mysql_naive_datetime_lenient,
    try_get_mysql_opt_naive_datetime_lenient,
    try_get_mysql_datetime_utc_lenient,
    try_get_mysql_opt_datetime_utc_lenient,
    try_get_mysql_json_value_lenient,
    try_get_mysql_opt_json_value_lenient
);

#[cfg(feature = "any-fallback")]
impl_extended_lenient_decoders!(
    sqlx::any::AnyRow,
    try_get_opt_string_lenient,
    false,
    false,
    false,
    false,
    try_get_u64_lenient,
    try_get_opt_u64_lenient,
    try_get_u32_lenient,
    try_get_opt_u32_lenient,
    try_get_decimal_lenient,
    try_get_opt_decimal_lenient,
    try_get_naive_date_lenient,
    try_get_opt_naive_date_lenient,
    try_get_naive_datetime_lenient,
    try_get_opt_naive_datetime_lenient,
    try_get_datetime_utc_lenient,
    try_get_opt_datetime_utc_lenient,
    try_get_json_value_lenient,
    try_get_opt_json_value_lenient
);

/// Helper untuk mengikat field model Rust bertipe ke `NativeBind` agar `save()` mendukung
/// `u64`, `u32`, `Decimal`, `NaiveDate`, `NaiveDateTime`, `DateTime<Utc>`, dan `serde_json::Value`.
pub trait ToModelBind: Sync {
    fn to_model_bind(&self) -> crate::native::NativeBind<'_>;
}

impl ToModelBind for String {
    fn to_model_bind(&self) -> crate::native::NativeBind<'_> {
        crate::native::NativeBind::Str(self.as_str())
    }
}
impl ToModelBind for i64 {
    fn to_model_bind(&self) -> crate::native::NativeBind<'_> {
        crate::native::NativeBind::I64(*self)
    }
}
impl ToModelBind for i32 {
    fn to_model_bind(&self) -> crate::native::NativeBind<'_> {
        crate::native::NativeBind::I32(*self)
    }
}
impl ToModelBind for i16 {
    fn to_model_bind(&self) -> crate::native::NativeBind<'_> {
        crate::native::NativeBind::I32(*self as i32)
    }
}
impl ToModelBind for i8 {
    fn to_model_bind(&self) -> crate::native::NativeBind<'_> {
        crate::native::NativeBind::I32(*self as i32)
    }
}
impl ToModelBind for u64 {
    fn to_model_bind(&self) -> crate::native::NativeBind<'_> {
        crate::native::NativeBind::U64(*self)
    }
}
impl ToModelBind for u32 {
    fn to_model_bind(&self) -> crate::native::NativeBind<'_> {
        crate::native::NativeBind::U64(*self as u64)
    }
}
impl ToModelBind for bool {
    fn to_model_bind(&self) -> crate::native::NativeBind<'_> {
        crate::native::NativeBind::Bool(*self)
    }
}
impl ToModelBind for f64 {
    fn to_model_bind(&self) -> crate::native::NativeBind<'_> {
        crate::native::NativeBind::F64(*self)
    }
}
impl ToModelBind for f32 {
    fn to_model_bind(&self) -> crate::native::NativeBind<'_> {
        crate::native::NativeBind::F64(*self as f64)
    }
}
impl ToModelBind for Vec<u8> {
    fn to_model_bind(&self) -> crate::native::NativeBind<'_> {
        crate::native::NativeBind::Bytes(self.as_slice())
    }
}
impl ToModelBind for chrono::NaiveDate {
    fn to_model_bind(&self) -> crate::native::NativeBind<'_> {
        crate::native::NativeBind::Date(*self)
    }
}
impl ToModelBind for chrono::NaiveDateTime {
    fn to_model_bind(&self) -> crate::native::NativeBind<'_> {
        crate::native::NativeBind::DateTime(*self)
    }
}
impl ToModelBind for chrono::DateTime<chrono::Utc> {
    fn to_model_bind(&self) -> crate::native::NativeBind<'_> {
        crate::native::NativeBind::DateTime(self.naive_utc())
    }
}
impl ToModelBind for rust_decimal::Decimal {
    fn to_model_bind(&self) -> crate::native::NativeBind<'_> {
        crate::native::NativeBind::Decimal(*self)
    }
}
impl ToModelBind for serde_json::Value {
    fn to_model_bind(&self) -> crate::native::NativeBind<'_> {
        crate::native::NativeBind::String(self.to_string())
    }
}
impl ToModelBind for uuid::Uuid {
    fn to_model_bind(&self) -> crate::native::NativeBind<'_> {
        crate::native::NativeBind::Uuid(*self)
    }
}
impl<T: ToModelBind> ToModelBind for Option<T> {
    fn to_model_bind(&self) -> crate::native::NativeBind<'_> {
        match self {
            Some(v) => v.to_model_bind(),
            None => crate::native::NativeBind::Null,
        }
    }
}

pub fn bind_model_fields_to_native<'a, DB: crate::native::NativeBackend>(
    args: &mut DB::Arguments<'a>,
    fields: &[&dyn ToModelBind],
) -> Result<(), Error> {
    for f in fields {
        let nb = f.to_model_bind();
        DB::bind_native(args, &nb)?;
    }
    Ok(())
}

#[cfg(feature = "any-fallback")]
pub fn bind_model_fields_to_any(
    args: &mut sqlx::any::AnyArguments<'_>,
    fields: &[&dyn ToModelBind],
) -> Result<(), Error> {
    use sqlx::Arguments;
    for f in fields {
        match f.to_model_bind() {
            crate::native::NativeBind::Null => {
                let _ = args.add(Option::<i64>::None);
            }
            crate::native::NativeBind::Bool(v) => {
                let _ = args.add(v);
            }
            crate::native::NativeBind::I32(v) => {
                let _ = args.add(v);
            }
            crate::native::NativeBind::I64(v) => {
                let _ = args.add(v);
            }
            crate::native::NativeBind::U64(v) => {
                let _ = args.add(v as i64);
            }
            crate::native::NativeBind::F64(v) => {
                let _ = args.add(v);
            }
            crate::native::NativeBind::Str(v) => {
                let _ = args.add(v.to_string());
            }
            crate::native::NativeBind::String(v) => {
                let _ = args.add(v);
            }
            crate::native::NativeBind::Bytes(v) => {
                let _ = args.add(v.to_vec());
            }
            crate::native::NativeBind::OwnedBytes(v) => {
                let _ = args.add(v);
            }
            crate::native::NativeBind::Date(d) => {
                let _ = args.add(d.format("%Y-%m-%d").to_string());
            }
            crate::native::NativeBind::DateTime(dt) => {
                let _ = args.add(dt.format("%Y-%m-%d %H:%M:%S%.f").to_string());
            }
            crate::native::NativeBind::Decimal(dec) => {
                let _ = args.add(dec.to_string());
            }
            crate::native::NativeBind::Uuid(u) => {
                let _ = args.add(u.to_string());
            }
        }
    }
    Ok(())
}

#[cfg(feature = "pg-fast")]
pub trait FromTokioPgField: Sized {
    fn from_tokio_pg(row: &tokio_postgres::Row, idx: usize) -> Result<Self, tokio_postgres::Error>;
}

#[cfg(feature = "pg-fast")]
pub fn try_get_tokio_pg_field<T: FromTokioPgField>(
    row: &tokio_postgres::Row,
    idx: usize,
) -> Result<T, tokio_postgres::Error> {
    T::from_tokio_pg(row, idx)
}

#[cfg(feature = "pg-fast")]
macro_rules! impl_from_tokio_pg_direct {
    ($($ty:ty),+ $(,)?) => {
        $(
            impl FromTokioPgField for $ty {
                #[inline]
                fn from_tokio_pg(row: &tokio_postgres::Row, idx: usize) -> Result<Self, tokio_postgres::Error> {
                    row.try_get(idx)
                }
            }
        )+
    };
}

#[cfg(feature = "pg-fast")]
impl_from_tokio_pg_direct!(i8, i16, i32, i64, u32, f32, f64, bool, String, Vec<u8>);

#[cfg(feature = "pg-fast")]
impl FromTokioPgField for u64 {
    #[inline]
    fn from_tokio_pg(row: &tokio_postgres::Row, idx: usize) -> Result<Self, tokio_postgres::Error> {
        let v: i64 = row.try_get(idx)?;
        Ok(v.max(0) as u64)
    }
}

#[cfg(feature = "pg-fast")]
impl FromTokioPgField for chrono::NaiveDate {
    fn from_tokio_pg(row: &tokio_postgres::Row, idx: usize) -> Result<Self, tokio_postgres::Error> {
        let s: String = row.try_get(idx)?;
        chrono::NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d")
            .or_else(|_| Err(row.try_get::<_, bool>(usize::MAX).unwrap_err()))
    }
}

#[cfg(feature = "pg-fast")]
impl FromTokioPgField for chrono::NaiveDateTime {
    fn from_tokio_pg(row: &tokio_postgres::Row, idx: usize) -> Result<Self, tokio_postgres::Error> {
        let s: String = row.try_get(idx)?;
        let t = s.trim();
        chrono::NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H:%M:%S%.f")
            .or_else(|_| chrono::NaiveDateTime::parse_from_str(t, "%Y-%m-%dT%H:%M:%S%.f"))
            .or_else(|_| chrono::NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H:%M:%S"))
            .or_else(|_| Err(row.try_get::<_, bool>(usize::MAX).unwrap_err()))
    }
}

#[cfg(feature = "pg-fast")]
impl FromTokioPgField for rust_decimal::Decimal {
    fn from_tokio_pg(row: &tokio_postgres::Row, idx: usize) -> Result<Self, tokio_postgres::Error> {
        let s: String = row.try_get(idx)?;
        <rust_decimal::Decimal as std::str::FromStr>::from_str(s.trim())
            .or_else(|_| Err(row.try_get::<_, bool>(usize::MAX).unwrap_err()))
    }
}

#[cfg(feature = "pg-fast")]
impl FromTokioPgField for serde_json::Value {
    fn from_tokio_pg(row: &tokio_postgres::Row, idx: usize) -> Result<Self, tokio_postgres::Error> {
        let s: String = row.try_get(idx)?;
        serde_json::from_str(&s)
            .or_else(|_| Err(row.try_get::<_, bool>(usize::MAX).unwrap_err()))
    }
}

#[cfg(feature = "pg-fast")]
impl<T: FromTokioPgField> FromTokioPgField for Option<T> {
    fn from_tokio_pg(row: &tokio_postgres::Row, idx: usize) -> Result<Self, tokio_postgres::Error> {
        match row.try_get::<_, Option<&str>>(idx) {
            Ok(None) => Ok(None),
            _ => T::from_tokio_pg(row, idx).map(Some),
        }
    }
}
