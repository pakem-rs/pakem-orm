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
