use sqlx::any::AnyRow;
use sqlx::{Error, Row};

/// Membaca kolom string secara toleran dari `AnyRow`.
///
/// Urutan percobaan:
/// 1. `Option<String>` (VARCHAR / TEXT standar)
/// 2. `Option<Vec<u8>>` -> `String::from_utf8_lossy` (mengatasi kolom MySQL TEXT/MEDIUMTEXT/LONGTEXT/TIMESTAMP yang terbaca sebagai BLOB)
/// 3. `Option<i64>` / `Option<f64>` -> `.to_string()`
pub fn try_get_string_lenient(row: &AnyRow, col: &str) -> Result<String, Error> {
    match row.try_get::<Option<String>, _>(col) {
        Ok(Some(val)) => Ok(val),
        Ok(None) => Ok(String::new()),
        Err(first_err) => {
            if let Ok(opt_bytes) = row.try_get::<Option<Vec<u8>>, _>(col) {
                return Ok(opt_bytes
                    .map(|b| String::from_utf8_lossy(&b).into_owned())
                    .unwrap_or_default());
            }
            if let Ok(Some(v)) = row.try_get::<Option<i64>, _>(col) {
                return Ok(v.to_string());
            }
            if let Ok(Some(v)) = row.try_get::<Option<f64>, _>(col) {
                return Ok(v.to_string());
            }
            Err(first_err)
        }
    }
}

/// Versi `Option<String>` dari [`try_get_string_lenient`] (menjaga nilai `NULL` tetap `None`).
pub fn try_get_opt_string_lenient(row: &AnyRow, col: &str) -> Result<Option<String>, Error> {
    match row.try_get::<Option<String>, _>(col) {
        Ok(val) => Ok(val),
        Err(first_err) => {
            if let Ok(opt_bytes) = row.try_get::<Option<Vec<u8>>, _>(col) {
                return Ok(opt_bytes.map(|b| String::from_utf8_lossy(&b).into_owned()));
            }
            if let Ok(opt_i) = row.try_get::<Option<i64>, _>(col) {
                return Ok(opt_i.map(|v| v.to_string()));
            }
            if let Ok(opt_f) = row.try_get::<Option<f64>, _>(col) {
                return Ok(opt_f.map(|v| v.to_string()));
            }
            Err(first_err)
        }
    }
}

/// Membaca kolom integer `i64` secara toleran (termasuk `BIGINT UNSIGNED`, `INT` 32-bit, atau string/bytes).
pub fn try_get_i64_lenient(row: &AnyRow, col: &str) -> Result<i64, Error> {
    if let Ok(Some(v)) = row.try_get::<Option<i64>, _>(col) {
        return Ok(v);
    }
    if let Ok(Some(v)) = row.try_get::<Option<i32>, _>(col) {
        return Ok(v as i64);
    }
    if let Ok(Some(s)) = try_get_opt_string_lenient(row, col)
        && let Ok(parsed) = s.trim().parse::<i64>()
    {
        return Ok(parsed);
    }
    row.try_get::<i64, _>(col)
}

/// Versi `Option<i64>` dari [`try_get_i64_lenient`].
pub fn try_get_opt_i64_lenient(row: &AnyRow, col: &str) -> Result<Option<i64>, Error> {
    if let Ok(opt) = row.try_get::<Option<i64>, _>(col) {
        return Ok(opt);
    }
    if let Ok(opt) = row.try_get::<Option<i32>, _>(col) {
        return Ok(opt.map(|v| v as i64));
    }
    match try_get_opt_string_lenient(row, col) {
        Ok(Some(s)) => Ok(s.trim().parse::<i64>().ok()),
        Ok(None) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Membaca kolom integer `i32` secara toleran.
pub fn try_get_i32_lenient(row: &AnyRow, col: &str) -> Result<i32, Error> {
    if let Ok(Some(v)) = row.try_get::<Option<i32>, _>(col) {
        return Ok(v);
    }
    if let Ok(Some(v)) = row.try_get::<Option<i64>, _>(col) {
        return Ok(v as i32);
    }
    if let Ok(Some(s)) = try_get_opt_string_lenient(row, col)
        && let Ok(parsed) = s.trim().parse::<i32>()
    {
        return Ok(parsed);
    }
    row.try_get::<i32, _>(col)
}

/// Versi `Option<i32>` dari [`try_get_i32_lenient`].
pub fn try_get_opt_i32_lenient(row: &AnyRow, col: &str) -> Result<Option<i32>, Error> {
    if let Ok(opt) = row.try_get::<Option<i32>, _>(col) {
        return Ok(opt);
    }
    if let Ok(opt) = row.try_get::<Option<i64>, _>(col) {
        return Ok(opt.map(|v| v as i32));
    }
    match try_get_opt_string_lenient(row, col) {
        Ok(Some(s)) => Ok(s.trim().parse::<i32>().ok()),
        Ok(None) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Membaca kolom `bool` secara toleran (mendukung `TINYINT(1)` / `0` / `1` pada MySQL & SQLite).
pub fn try_get_bool_lenient(row: &AnyRow, col: &str) -> Result<bool, Error> {
    if let Ok(Some(b)) = row.try_get::<Option<bool>, _>(col) {
        return Ok(b);
    }
    if let Ok(Some(i)) = row.try_get::<Option<i64>, _>(col) {
        return Ok(i != 0);
    }
    if let Ok(Some(i)) = row.try_get::<Option<i32>, _>(col) {
        return Ok(i != 0);
    }
    if let Ok(Some(s)) = try_get_opt_string_lenient(row, col) {
        let t = s.trim();
        return Ok(t == "1" || t.eq_ignore_ascii_case("true"));
    }
    Ok(false)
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

/// Membaca kolom `f64` secara toleran (mendukung integer/string/decimal bytes).
pub fn try_get_f64_lenient(row: &AnyRow, col: &str) -> Result<f64, Error> {
    if let Ok(Some(v)) = row.try_get::<Option<f64>, _>(col) {
        return Ok(v);
    }
    if let Ok(Some(v)) = row.try_get::<Option<i64>, _>(col) {
        return Ok(v as f64);
    }
    if let Ok(Some(s)) = try_get_opt_string_lenient(row, col)
        && let Ok(parsed) = s.trim().parse::<f64>()
    {
        return Ok(parsed);
    }
    row.try_get::<f64, _>(col)
}

/// Versi `Option<f64>` dari [`try_get_f64_lenient`].
pub fn try_get_opt_f64_lenient(row: &AnyRow, col: &str) -> Result<Option<f64>, Error> {
    if let Ok(opt) = row.try_get::<Option<f64>, _>(col) {
        return Ok(opt);
    }
    if let Ok(opt) = row.try_get::<Option<i64>, _>(col) {
        return Ok(opt.map(|v| v as f64));
    }
    match try_get_opt_string_lenient(row, col) {
        Ok(Some(s)) => Ok(s.trim().parse::<f64>().ok()),
        Ok(None) => Ok(None),
        Err(e) => Err(e),
    }
}
