use rust_decimal::Decimal;
use serde::Serialize;
use std::ops::Deref;
use std::str::FromStr;

/// Pembungkus ergonomis untuk satu baris hasil query dinamis (`TableQueryBuilder`).
///
/// Mendukung `Deref<Target = serde_json::Value>` dan `#[serde(transparent)]`,
/// sehingga kode lama yang memanggil `row.get("kolom")` atau `req.ok(row)` tetap berjalan.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Row(pub serde_json::Value);

impl Deref for Row {
    type Target = serde_json::Value;

    fn deref(&self) -> &serde_json::Value {
        &self.0
    }
}

impl From<Row> for serde_json::Value {
    fn from(r: Row) -> Self {
        r.0
    }
}

impl From<serde_json::Value> for Row {
    fn from(v: serde_json::Value) -> Self {
        Self(v)
    }
}

fn json_type_name(v: &serde_json::Value) -> &'static str {
    match v {
        serde_json::Value::Null => "NULL",
        serde_json::Value::Bool(_) => "Bool",
        serde_json::Value::Number(_) => "Number",
        serde_json::Value::String(_) => "String",
        serde_json::Value::Array(_) => "Array",
        serde_json::Value::Object(_) => "Object",
    }
}

impl Row {
    /// Ambil referensi nilai JSON mentah dari kolom, atau error yang menyebut kolom tersedia.
    fn col(&self, k: &str) -> Result<&serde_json::Value, sqlx::Error> {
        self.0.get(k).ok_or_else(|| {
            let available = self
                .0
                .as_object()
                .map(|m| {
                    let mut keys: Vec<&str> = m.keys().map(String::as_str).collect();
                    keys.sort_unstable();
                    keys.join(", ")
                })
                .unwrap_or_default();
            sqlx::Error::Protocol(format!(
                "kolom `{}` tidak ada di hasil query. Kolom tersedia: [{}]",
                k, available
            ))
        })
    }

    /// Ambil kolom wajib bertipe teks sebagai `&str`.
    /// Mengembalikan error bila kolom hilang, `NULL`, atau bukan teks.
    pub fn str(&self, k: &str) -> Result<&str, sqlx::Error> {
        let val = self.col(k)?;
        val.as_str().ok_or_else(|| {
            sqlx::Error::Protocol(format!(
                "kolom `{}` diharapkan bertipe String, tetapi bertipe {}",
                k,
                json_type_name(val)
            ))
        })
    }

    /// Ambil kolom wajib bertipe teks sebagai `String`.
    pub fn string(&self, k: &str) -> Result<String, sqlx::Error> {
        Ok(self.str(k)?.to_string())
    }

    /// Ambil kolom wajib bertipe teks sebagai `String` dengan spasi kiri/kanan dibuang
    /// (berguna untuk kolom `CHAR(n)` di SQL Server/PostgreSQL).
    pub fn text(&self, k: &str) -> Result<String, sqlx::Error> {
        Ok(self.str(k)?.trim().to_string())
    }

    /// Ambil kolom wajib bertipe bilangan bulat (`Number` atau `String` berisi angka).
    pub fn int(&self, k: &str) -> Result<i64, sqlx::Error> {
        let val = self.col(k)?;
        match val {
            serde_json::Value::Number(n) => {
                if let Some(i) = n.as_i64() {
                    Ok(i)
                } else if let Some(u) = n.as_u64() {
                    i64::try_from(u).map_err(|_| {
                        sqlx::Error::Protocol(format!(
                            "kolom `{}` terlalu besar untuk i64: {}",
                            k, u
                        ))
                    })
                } else {
                    Err(sqlx::Error::Protocol(format!(
                        "kolom `{}` bernilai desimal ({}), bukan bilangan bulat",
                        k, n
                    )))
                }
            }
            serde_json::Value::String(s) => s.trim().parse::<i64>().map_err(|_| {
                sqlx::Error::Protocol(format!(
                    "kolom `{}` berisi teks '{}', tidak dapat dikonversi ke i64",
                    k, s
                ))
            }),
            other => Err(sqlx::Error::Protocol(format!(
                "kolom `{}` diharapkan bertipe Integer, tetapi bertipe {}",
                k,
                json_type_name(other)
            ))),
        }
    }

    /// Ambil kolom wajib bertipe `u64` (menolak angka negatif atau teks non-numerik).
    pub fn uint(&self, k: &str) -> Result<u64, sqlx::Error> {
        let val = self.col(k)?;
        match val {
            serde_json::Value::Number(n) => {
                if let Some(u) = n.as_u64() {
                    Ok(u)
                } else if let Some(i) = n.as_i64() {
                    u64::try_from(i).map_err(|_| {
                        sqlx::Error::Protocol(format!(
                            "kolom `{}` bernilai negatif ({}), tidak dapat dibaca sebagai u64",
                            k, i
                        ))
                    })
                } else {
                    Err(sqlx::Error::Protocol(format!(
                        "kolom `{}` bernilai desimal ({}), bukan bilangan bulat tak bertanda",
                        k, n
                    )))
                }
            }
            serde_json::Value::String(s) => s.trim().parse::<u64>().map_err(|_| {
                sqlx::Error::Protocol(format!(
                    "kolom `{}` berisi teks '{}', tidak dapat dikonversi ke u64",
                    k, s
                ))
            }),
            other => Err(sqlx::Error::Protocol(format!(
                "kolom `{}` diharapkan bertipe Unsigned Integer, tetapi bertipe {}",
                k,
                json_type_name(other)
            ))),
        }
    }

    /// Ambil kolom opsional bertipe `u64`.
    pub fn opt_uint(&self, k: &str) -> Option<u64> {
        self.uint(k).ok()
    }

    /// Ambil kolom wajib bertipe bilangan pecahan (`Number` atau `String` berisi angka).
    pub fn float(&self, k: &str) -> Result<f64, sqlx::Error> {
        let val = self.col(k)?;
        match val {
            serde_json::Value::Number(n) => n.as_f64().ok_or_else(|| {
                sqlx::Error::Protocol(format!(
                    "kolom `{}` tidak dapat dikonversi ke f64: {}",
                    k, n
                ))
            }),
            serde_json::Value::String(s) => s.trim().parse::<f64>().map_err(|_| {
                sqlx::Error::Protocol(format!(
                    "kolom `{}` berisi teks '{}', tidak dapat dikonversi ke f64",
                    k, s
                ))
            }),
            other => Err(sqlx::Error::Protocol(format!(
                "kolom `{}` diharapkan bertipe Float, tetapi bertipe {}",
                k,
                json_type_name(other)
            ))),
        }
    }

    /// Ambil kolom wajib bertipe boolean (`true`, `1`, `"1"`, `"t"`, `"true"`, `"yes"`).
    pub fn boolean(&self, k: &str) -> Result<bool, sqlx::Error> {
        let val = self.col(k)?;
        parse_bool_value(val).ok_or_else(|| {
            sqlx::Error::Protocol(format!(
                "kolom `{}` tidak dapat dikonversi ke bool (nilai bertipe {})",
                k,
                json_type_name(val)
            ))
        })
    }

    /// Ambil kolom wajib bertipe `Decimal` (dari `String` atau `Number`).
    pub fn decimal(&self, k: &str) -> Result<Decimal, sqlx::Error> {
        let val = self.col(k)?;
        match val {
            serde_json::Value::String(s) => Decimal::from_str(s.trim()).map_err(|e| {
                sqlx::Error::Protocol(format!(
                    "kolom `{}` berisi '{}', gagal parse Decimal: {}",
                    k, s, e
                ))
            }),
            serde_json::Value::Number(n) => Decimal::from_str(&n.to_string()).map_err(|e| {
                sqlx::Error::Protocol(format!(
                    "kolom `{}` bernilai {}, gagal parse Decimal: {}",
                    k, n, e
                ))
            }),
            other => Err(sqlx::Error::Protocol(format!(
                "kolom `{}` diharapkan bertipe Decimal, tetapi bertipe {}",
                k,
                json_type_name(other)
            ))),
        }
    }

    /// Ambil kolom wajib bertipe biner (`Vec<u8>`) dari JSON array byte atau string base64.
    pub fn bytes(&self, k: &str) -> Result<Vec<u8>, sqlx::Error> {
        let val = self.col(k)?;
        decode_json_bytes(val).ok_or_else(|| {
            sqlx::Error::Protocol(format!(
                "kolom `{}` diharapkan bertipe biner (Bytes/Base64), tetapi bertipe {}",
                k,
                json_type_name(val)
            ))
        })
    }

    /// Ambil kolom opsional bertipe biner (`Option<Vec<u8>>`). Mengembalikan `None` bila hilang atau `NULL`.
    pub fn opt_bytes(&self, k: &str) -> Option<Vec<u8>> {
        self.0.get(k).and_then(decode_json_bytes)
    }

    /// Ambil kolom biner sebagai string Base64 standar.
    pub fn base64(&self, k: &str) -> Result<String, sqlx::Error> {
        let raw = self.bytes(k)?;
        Ok(encode_base64(&raw))
    }

    /// Ambil kolom opsional bertipe `&str` (`None` jika hilang, `NULL`, atau bukan string).
    pub fn opt_str(&self, k: &str) -> Option<&str> {
        self.0.get(k).and_then(|v| v.as_str())
    }

    /// Ambil kolom opsional bertipe `i64` (`None` jika hilang, `NULL`, atau gagal parse).
    pub fn opt_int(&self, k: &str) -> Option<i64> {
        let val = self.0.get(k)?;
        match val {
            serde_json::Value::Null => None,
            serde_json::Value::Number(n) => n.as_i64(),
            serde_json::Value::String(s) => s.trim().parse::<i64>().ok(),
            _ => None,
        }
    }

    /// Ambil kolom opsional bertipe `&str` dengan nilai default jika `NULL` atau hilang.
    pub fn str_or<'a>(&'a self, k: &str, default: &'a str) -> &'a str {
        self.opt_str(k).unwrap_or(default)
    }

    /// Ambil kolom opsional bertipe `i64` dengan nilai default jika `NULL` atau hilang.
    pub fn int_or(&self, k: &str, default: i64) -> i64 {
        self.opt_int(k).unwrap_or(default)
    }

    /// Konversi seluruh `Row` menjadi struct `T` melalui `serde`.
    pub fn cast<T: serde::de::DeserializeOwned>(self) -> Result<T, sqlx::Error> {
        serde_json::from_value(self.0)
            .map_err(|e| sqlx::Error::Decode(format!("Gagal konversi Row ke struct: {}", e).into()))
    }
}

pub(crate) fn parse_bool_value(val: &serde_json::Value) -> Option<bool> {
    match val {
        serde_json::Value::Bool(b) => Some(*b),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                match i {
                    1 => Some(true),
                    0 => Some(false),
                    _ => None,
                }
            } else {
                None
            }
        }
        serde_json::Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "1" | "t" | "true" | "y" | "yes" => Some(true),
            "0" | "f" | "false" | "n" | "no" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

/// Helper deserialisasi `serde` untuk DTO & `Row::cast` / `first_as` / `get_as`.
pub mod serde_helpers {
    use rust_decimal::Decimal;
    use serde::{Deserialize, Deserializer};
    use std::str::FromStr;

    /// Deserialisasi `String` dengan membuang spasi di kiri dan kanan (`trim`).
    pub fn trim<'de, D>(deserializer: D) -> Result<String, D::Error>
    where
        D: Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;
        Ok(s.trim().to_string())
    }

    /// Deserialisasi `Option<String>` dengan `trim`; string kosong setelah trim menjadi `None`.
    pub fn trim_opt<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let opt = Option::<String>::deserialize(deserializer)?;
        Ok(opt.and_then(|s| {
            let trimmed = s.trim().to_string();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed)
            }
        }))
    }

    /// Deserialisasi `Option<String>`; string kosong `""` menjadi `None`.
    pub fn empty_as_none<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let opt = Option::<String>::deserialize(deserializer)?;
        Ok(opt.filter(|s| !s.is_empty()))
    }

    /// Deserialisasi `bool` dari `bool`, angka `1`/`0`, atau teks `"1"`, `"t"`, `"true"`, `"yes"`.
    pub fn bool_from_any<'de, D>(deserializer: D) -> Result<bool, D::Error>
    where
        D: Deserializer<'de>,
    {
        let val = serde_json::Value::deserialize(deserializer)?;
        super::parse_bool_value(&val).ok_or_else(|| {
            serde::de::Error::custom(format!("nilai '{}' tidak dapat dikonversi ke bool", val))
        })
    }

    /// Deserialisasi `String` dari angka maupun string (berguna untuk kode yang disimpan sebagai angka).
    pub fn string_from_number<'de, D>(deserializer: D) -> Result<String, D::Error>
    where
        D: Deserializer<'de>,
    {
        let val = serde_json::Value::deserialize(deserializer)?;
        match val {
            serde_json::Value::String(s) => Ok(s),
            serde_json::Value::Number(n) => Ok(n.to_string()),
            serde_json::Value::Bool(b) => Ok(b.to_string()),
            other => Err(serde::de::Error::custom(format!(
                "nilai '{}' tidak dapat dikonversi ke String",
                other
            ))),
        }
    }

    /// Deserialisasi `Decimal` dari teks maupun angka.
    pub fn decimal_from_any<'de, D>(deserializer: D) -> Result<Decimal, D::Error>
    where
        D: Deserializer<'de>,
    {
        let val = serde_json::Value::deserialize(deserializer)?;
        match val {
            serde_json::Value::String(s) => {
                Decimal::from_str(s.trim()).map_err(serde::de::Error::custom)
            }
            serde_json::Value::Number(n) => {
                Decimal::from_str(&n.to_string()).map_err(serde::de::Error::custom)
            }
            other => Err(serde::de::Error::custom(format!(
                "nilai '{}' tidak dapat dikonversi ke Decimal",
                other
            ))),
        }
    }
}

fn decode_json_bytes(val: &serde_json::Value) -> Option<Vec<u8>> {
    match val {
        serde_json::Value::Array(arr) => arr
            .iter()
            .map(|v| v.as_u64().and_then(|n| u8::try_from(n).ok()))
            .collect(),
        serde_json::Value::String(s) => decode_base64(s),
        _ => None,
    }
}

pub(crate) fn encode_base64(input: &[u8]) -> String {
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

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let bytes: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if bytes.len() % 4 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
    for chunk in bytes.chunks_exact(4) {
        let mut vals = [0u8; 4];
        let mut pad = 0usize;
        for (i, &b) in chunk.iter().enumerate() {
            if b == b'=' {
                if i < 2 {
                    return None;
                }
                pad += 1;
                vals[i] = 0;
            } else if pad > 0 {
                return None;
            } else {
                vals[i] = match b {
                    b'A'..=b'Z' => b - b'A',
                    b'a'..=b'z' => b - b'a' + 26,
                    b'0'..=b'9' => b - b'0' + 52,
                    b'+' => 62,
                    b'/' => 63,
                    _ => return None,
                };
            }
        }
        out.push((vals[0] << 2) | (vals[1] >> 4));
        if pad < 2 {
            out.push((vals[1] << 4) | (vals[2] >> 2));
        }
        if pad == 0 {
            out.push((vals[2] << 6) | vals[3]);
        }
    }
    Some(out)
}
