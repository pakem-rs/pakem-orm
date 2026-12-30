use crate::connection::DatabaseKind;
use chrono::{NaiveDate, NaiveDateTime};
use rust_decimal::Decimal;
use uuid::Uuid;

/// Nilai ter-bind yang aman dan bertipe untuk pohon kondisi (`Cond`) dan QueryBuilder.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Int(i64),
    UInt(u64),
    Float(f64),
    Text(String),
    Bytes(Vec<u8>),
    Date(NaiveDate),
    DateTime(NaiveDateTime),
    Decimal(Decimal),
    Uuid(Uuid),
}

impl Value {
    /// Placeholder SQL per dialek untuk nilai ini (`?` atau `CAST(? AS ...)` untuk MSSQL).
    /// Untuk `Value::Null`, mengembalikan `"NULL"` dan **tidak** menambah bind parameter.
    pub fn placeholder(&self, dialect: DatabaseKind) -> &'static str {
        match self {
            Value::Null => "NULL",
            Value::Bool(_)
            | Value::Int(_)
            | Value::UInt(_)
            | Value::Float(_)
            | Value::Text(_)
            | Value::Bytes(_) => "?",
            Value::Date(_) => match dialect {
                DatabaseKind::Mssql => "CAST(? AS DATE)",
                DatabaseKind::Postgres | DatabaseKind::MySql | DatabaseKind::Sqlite => "?",
            },
            Value::DateTime(_) => match dialect {
                DatabaseKind::Mssql => "CAST(? AS DATETIME2)",
                DatabaseKind::Postgres | DatabaseKind::MySql | DatabaseKind::Sqlite => "?",
            },
            Value::Decimal(_) => match dialect {
                DatabaseKind::Mssql => "CAST(? AS DECIMAL(38,10))",
                DatabaseKind::Postgres | DatabaseKind::MySql | DatabaseKind::Sqlite => "?",
            },
            Value::Uuid(_) => match dialect {
                DatabaseKind::Mssql => "CAST(? AS UNIQUEIDENTIFIER)",
                DatabaseKind::Postgres | DatabaseKind::MySql | DatabaseKind::Sqlite => "?",
            },
        }
    }

    /// Tambahkan nilai ke `sqlx::any::AnyArguments` (melewati `Value::Null` karena literal `NULL`).
    #[cfg(feature = "any-fallback")]
    pub fn bind_to(&self, args: &mut sqlx::any::AnyArguments<'_>) {
        use sqlx::Arguments;
        match self {
            Value::Null => {}
            Value::Bool(v) => {
                let _ = args.add(*v);
            }
            Value::Int(v) => {
                let _ = args.add(*v);
            }
            Value::UInt(v) => {
                if let Ok(i) = i64::try_from(*v) {
                    let _ = args.add(i);
                } else {
                    let _ = args.add(v.to_string());
                }
            }
            Value::Float(v) => {
                let _ = args.add(*v);
            }
            Value::Text(s) => {
                let _ = args.add(s.clone());
            }
            Value::Bytes(b) => {
                let _ = args.add(b.clone());
            }
            Value::Date(d) => {
                let _ = args.add(d.format("%Y-%m-%d").to_string());
            }
            Value::DateTime(dt) => {
                let _ = args.add(dt.format("%Y-%m-%d %H:%M:%S%.f").to_string());
            }
            Value::Decimal(dec) => {
                let _ = args.add(dec.to_string());
            }
            Value::Uuid(u) => {
                let _ = args.add(u.to_string());
            }
        }
    }

    /// Tambahkan nilai ke `AnyArguments` tanpa melewati `Null` (untuk `UPDATE col = ?` atau `Raw`).
    #[cfg(feature = "any-fallback")]
    pub fn bind_literal_to(&self, args: &mut sqlx::any::AnyArguments<'_>) {
        use sqlx::Arguments;
        match self {
            Value::Null => {
                let _ = args.add(Option::<String>::None);
            }
            _ => self.bind_to(args),
        }
    }

    /// Tambahkan nilai ke `sqlx::Arguments` native (`SqliteArguments`, `PgArguments`, `MySqlArguments`).
    /// Aturan tunggal: `Value::Null` di daftar bind selalu mengikat `NULL`.
    pub fn bind_to_native<'q, DB>(&self, args: &mut DB::Arguments<'q>)
    where
        DB: sqlx::Database,
        bool: sqlx::Encode<'q, DB> + sqlx::Type<DB>,
        i64: sqlx::Encode<'q, DB> + sqlx::Type<DB>,
        f64: sqlx::Encode<'q, DB> + sqlx::Type<DB>,
        String: sqlx::Encode<'q, DB> + sqlx::Type<DB>,
        Option<String>: sqlx::Encode<'q, DB> + sqlx::Type<DB>,
    {
        use sqlx::Arguments;
        match self {
            Value::Null => {
                let _ = args.add(Option::<String>::None);
            }
            Value::Bool(v) => {
                let _ = args.add(*v);
            }
            Value::Int(v) => {
                let _ = args.add(*v);
            }
            Value::UInt(v) => {
                if let Ok(i) = i64::try_from(*v) {
                    let _ = args.add(i);
                } else {
                    let _ = args.add(v.to_string());
                }
            }
            Value::Float(v) => {
                let _ = args.add(*v);
            }
            Value::Text(s) => {
                let _ = args.add(s.clone());
            }
            Value::Bytes(b) => {
                let _ = args.add(String::from_utf8_lossy(b).into_owned());
            }
            Value::Date(d) => {
                let _ = args.add(d.format("%Y-%m-%d").to_string());
            }
            Value::DateTime(dt) => {
                let _ = args.add(dt.format("%Y-%m-%d %H:%M:%S%.f").to_string());
            }
            Value::Decimal(dec) => {
                let _ = args.add(dec.to_string());
            }
            Value::Uuid(u) => {
                let _ = args.add(u.to_string());
            }
        }
    }

    /// Tambahkan nilai ke `sqlx::Arguments` native tanpa melewati `Value::Null`.
    pub fn bind_literal_to_native<'q, DB>(&self, args: &mut DB::Arguments<'q>)
    where
        DB: sqlx::Database,
        bool: sqlx::Encode<'q, DB> + sqlx::Type<DB>,
        i64: sqlx::Encode<'q, DB> + sqlx::Type<DB>,
        f64: sqlx::Encode<'q, DB> + sqlx::Type<DB>,
        String: sqlx::Encode<'q, DB> + sqlx::Type<DB>,
        Option<String>: sqlx::Encode<'q, DB> + sqlx::Type<DB>,
    {
        use sqlx::Arguments;
        match self {
            Value::Null => {
                let _ = args.add(Option::<String>::None);
            }
            _ => self.bind_to_native::<DB>(args),
        }
    }
}

/// Trait bind `Value` bertipe asli untuk backend native `sqlx::Database`.
pub trait NativeValueBind: sqlx::Database {
    fn bind_native_typed<'q>(args: &mut Self::Arguments<'q>, v: &Value) -> Result<(), sqlx::Error>;
}

#[cfg(feature = "sqlite")]
impl NativeValueBind for sqlx::Sqlite {
    fn bind_native_typed<'q>(
        args: &mut sqlx::sqlite::SqliteArguments<'q>,
        v: &Value,
    ) -> Result<(), sqlx::Error> {
        use sqlx::Arguments;
        match v {
            Value::Null => {
                let _ = args.add(Option::<String>::None);
            }
            Value::Bool(b) => {
                let _ = args.add(*b);
            }
            Value::Int(i) => {
                let _ = args.add(*i);
            }
            Value::UInt(u) => {
                let i = i64::try_from(*u).map_err(|_| {
                    sqlx::Error::Protocol(format!(
                        "Nilai u64 ({u}) melebihi batas i64::MAX pada SQLite"
                    ))
                })?;
                let _ = args.add(i);
            }
            Value::Float(f) => {
                let _ = args.add(*f);
            }
            Value::Text(s) => {
                let _ = args.add(s.clone());
            }
            Value::Bytes(b) => {
                let _ = args.add(b.clone());
            }
            Value::Date(d) => {
                let _ = args.add(d.format("%Y-%m-%d").to_string());
            }
            Value::DateTime(dt) => {
                let _ = args.add(dt.format("%Y-%m-%d %H:%M:%S%.f").to_string());
            }
            Value::Decimal(dec) => {
                let _ = args.add(dec.to_string());
            }
            Value::Uuid(u) => {
                let _ = args.add(u.to_string());
            }
        }
        Ok(())
    }
}

#[cfg(feature = "postgres")]
impl NativeValueBind for sqlx::Postgres {
    fn bind_native_typed<'q>(
        args: &mut sqlx::postgres::PgArguments,
        v: &Value,
    ) -> Result<(), sqlx::Error> {
        use sqlx::Arguments;
        match v {
            Value::Null => {
                let _ = args.add(Option::<String>::None);
            }
            Value::Bool(b) => {
                let _ = args.add(*b);
            }
            Value::Int(i) => {
                let _ = args.add(*i);
            }
            Value::UInt(u) => {
                if let Ok(i) = i64::try_from(*u) {
                    let _ = args.add(i);
                } else {
                    let _ = args.add(Decimal::from(*u));
                }
            }
            Value::Float(f) => {
                let _ = args.add(*f);
            }
            Value::Text(s) => {
                let _ = args.add(s.clone());
            }
            Value::Bytes(b) => {
                let _ = args.add(b.clone());
            }
            Value::Date(d) => {
                let _ = args.add(*d);
            }
            Value::DateTime(dt) => {
                let _ = args.add(*dt);
            }
            Value::Decimal(dec) => {
                let _ = args.add(*dec);
            }
            Value::Uuid(u) => {
                let _ = args.add(*u);
            }
        }
        Ok(())
    }
}

#[cfg(feature = "mysql")]
impl NativeValueBind for sqlx::MySql {
    fn bind_native_typed<'q>(
        args: &mut sqlx::mysql::MySqlArguments,
        v: &Value,
    ) -> Result<(), sqlx::Error> {
        use sqlx::Arguments;
        match v {
            Value::Null => {
                let _ = args.add(Option::<String>::None);
            }
            Value::Bool(b) => {
                let _ = args.add(*b);
            }
            Value::Int(i) => {
                let _ = args.add(*i);
            }
            Value::UInt(u) => {
                let _ = args.add(*u);
            }
            Value::Float(f) => {
                let _ = args.add(*f);
            }
            Value::Text(s) => {
                let _ = args.add(s.clone());
            }
            Value::Bytes(b) => {
                let _ = args.add(b.clone());
            }
            Value::Date(d) => {
                let _ = args.add(*d);
            }
            Value::DateTime(dt) => {
                let _ = args.add(*dt);
            }
            Value::Decimal(dec) => {
                let _ = args.add(*dec);
            }
            Value::Uuid(u) => {
                let _ = args.add(u.to_string());
            }
        }
        Ok(())
    }
}

/// Konversi slice `Value` ke `DB::Arguments` native dengan bind bertipe asli per backend.
pub fn try_values_to_native_args<'q, DB: NativeValueBind>(
    binds: &[Value],
) -> Result<DB::Arguments<'q>, sqlx::Error>
where
    DB::Arguments<'q>: Default,
{
    let mut args = <DB::Arguments<'q> as Default>::default();
    for b in binds {
        DB::bind_native_typed(&mut args, b)?;
    }
    Ok(args)
}

/// Konversi slice `Value` ke `DB::Arguments` native (melewati `Value::Null`).
pub fn values_to_native_args<'q, DB>(binds: &[Value]) -> DB::Arguments<'q>
where
    DB: sqlx::Database,
    bool: sqlx::Encode<'q, DB> + sqlx::Type<DB>,
    i64: sqlx::Encode<'q, DB> + sqlx::Type<DB>,
    f64: sqlx::Encode<'q, DB> + sqlx::Type<DB>,
    String: sqlx::Encode<'q, DB> + sqlx::Type<DB>,
    Option<String>: sqlx::Encode<'q, DB> + sqlx::Type<DB>,
{
    let mut args = <DB::Arguments<'q> as Default>::default();
    for b in binds {
        b.bind_to_native::<DB>(&mut args);
    }
    args
}

impl From<i8> for Value {
    fn from(v: i8) -> Self {
        Value::Int(v as i64)
    }
}
impl From<i16> for Value {
    fn from(v: i16) -> Self {
        Value::Int(v as i64)
    }
}
impl From<i32> for Value {
    fn from(v: i32) -> Self {
        Value::Int(v as i64)
    }
}
impl From<i64> for Value {
    fn from(v: i64) -> Self {
        Value::Int(v)
    }
}
impl From<u8> for Value {
    fn from(v: u8) -> Self {
        Value::Int(v as i64)
    }
}
impl From<u16> for Value {
    fn from(v: u16) -> Self {
        Value::Int(v as i64)
    }
}
impl From<u32> for Value {
    fn from(v: u32) -> Self {
        Value::UInt(v as u64)
    }
}
impl From<u64> for Value {
    fn from(v: u64) -> Self {
        Value::UInt(v)
    }
}
impl From<Vec<u8>> for Value {
    fn from(v: Vec<u8>) -> Self {
        Value::Bytes(v)
    }
}
impl From<&[u8]> for Value {
    fn from(v: &[u8]) -> Self {
        Value::Bytes(v.to_vec())
    }
}
impl From<isize> for Value {
    fn from(v: isize) -> Self {
        Value::Int(v as i64)
    }
}
impl From<usize> for Value {
    fn from(v: usize) -> Self {
        Value::Int(v as i64)
    }
}
impl From<f32> for Value {
    fn from(v: f32) -> Self {
        Value::Float(v as f64)
    }
}
impl From<f64> for Value {
    fn from(v: f64) -> Self {
        Value::Float(v)
    }
}
impl From<bool> for Value {
    fn from(v: bool) -> Self {
        Value::Bool(v)
    }
}
impl From<&str> for Value {
    fn from(v: &str) -> Self {
        Value::Text(v.to_string())
    }
}
impl From<String> for Value {
    fn from(v: String) -> Self {
        Value::Text(v)
    }
}
impl From<&String> for Value {
    fn from(v: &String) -> Self {
        Value::Text(v.clone())
    }
}
impl From<NaiveDate> for Value {
    fn from(v: NaiveDate) -> Self {
        Value::Date(v)
    }
}
impl From<NaiveDateTime> for Value {
    fn from(v: NaiveDateTime) -> Self {
        Value::DateTime(v)
    }
}
impl From<Decimal> for Value {
    fn from(v: Decimal) -> Self {
        Value::Decimal(v)
    }
}
impl From<Uuid> for Value {
    fn from(v: Uuid) -> Self {
        Value::Uuid(v)
    }
}
impl<T: Into<Value>> From<Option<T>> for Value {
    fn from(opt: Option<T>) -> Self {
        match opt {
            Some(v) => v.into(),
            None => Value::Null,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Joiner {
    And,
    Or,
}

impl Joiner {
    pub fn as_sql(self) -> &'static str {
        match self {
            Joiner::And => "AND",
            Joiner::Or => "OR",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Eq,
    Ne,
    Lt,
    Lte,
    Gt,
    Gte,
    Like,
    NotLike,
}

impl Op {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_uppercase().as_str() {
            "=" => Ok(Op::Eq),
            "!=" => Ok(Op::Ne),
            "<>" => Ok(Op::Ne),
            "<" => Ok(Op::Lt),
            "<=" => Ok(Op::Lte),
            ">" => Ok(Op::Gt),
            ">=" => Ok(Op::Gte),
            "LIKE" => Ok(Op::Like),
            "NOT LIKE" => Ok(Op::NotLike),
            other => Err(format!("Unsupported SQL operator: '{}'", other)),
        }
    }

    pub fn as_sql(self) -> &'static str {
        match self {
            Op::Eq => "=",
            Op::Ne => "!=",
            Op::Lt => "<",
            Op::Lte => "<=",
            Op::Gt => ">",
            Op::Gte => ">=",
            Op::Like => "LIKE",
            Op::NotLike => "NOT LIKE",
        }
    }
}

/// Identifier kolom/tabel yang sudah tervalidasi (1–4 bagian, bare atau quoted).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ident {
    sql: String,
    inner: crate::ident::Ident,
}

impl Ident {
    pub fn parse(raw: &str, allowed: &[&str]) -> Result<Self, String> {
        let inner = crate::ident::Ident::parse_with_allowed(raw, allowed)?;
        let sql = inner.to_sql();
        Ok(Self { sql, inner })
    }

    pub fn as_str(&self) -> &str {
        &self.sql
    }

    pub fn inner(&self) -> &crate::ident::Ident {
        &self.inner
    }

    pub fn qualify<'a>(&'a self, base_ref: Option<&str>) -> std::borrow::Cow<'a, str> {
        if self.inner.parts.len() == 1 {
            if let Some(base) = base_ref.filter(|b| !b.is_empty()) {
                return std::borrow::Cow::Owned(format!("{}.{}", base, self.sql));
            }
        }
        std::borrow::Cow::Borrowed(&self.sql)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SubQuery {
    pub sql: String,
    pub binds: Vec<Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Cond {
    Cmp(Ident, Op, Value),
    In(Ident, Vec<Value>, bool),
    Between(Ident, Value, Value, bool),
    Null(Ident, bool),
    Column(Ident, Op, Ident),
    ExprCmp(crate::expr::Expr, Op, crate::expr::Expr),
    DateEq(Ident, Value),
    YearEq(Ident, i32),
    MonthEq(Ident, u32),
    LikeEscaped(Ident, bool, String),
    InSubquery(Ident, Box<SubQuery>, bool),
    SubqueryCmp(Box<SubQuery>, Op, Value),
    Raw(String, Vec<Value>),
    Exists(Box<SubQuery>, bool),
    Group(Vec<(Joiner, Cond)>),
}

/// Escape karakter spesial `LIKE` (`\`, `%`, `_`) dengan backslash `\`.
pub fn escape_like(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\\' | '%' | '_' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

/// Parse string tanggal (`YYYY-MM-DD` atau prefix `YYYY-MM-DD...`) menjadi `NaiveDate`.
fn parse_iso_date(raw: &str) -> Result<NaiveDate, String> {
    let trimmed = raw.trim();
    if trimmed.len() < 10 || !trimmed.is_char_boundary(10) {
        return Err(format!(
            "Invalid date '{}': expected ISO format YYYY-MM-DD",
            raw
        ));
    }
    let date_part = &trimmed[..10];
    NaiveDate::parse_from_str(date_part, "%Y-%m-%d")
        .map_err(|e| format!("Invalid date '{}': {} (expected YYYY-MM-DD)", raw, e))
}

/// Kembalikan batas awal hari (`YYYY-MM-DD 00:00:00`) yang *SARGable* untuk `where_date_gte`.
pub fn date_start_bound(raw: &str) -> Result<String, String> {
    let d = parse_iso_date(raw)?;
    Ok(format!("{} 00:00:00", d.format("%Y-%m-%d")))
}

/// Kembalikan batas *half-open* hari berikutnya (`YYYY-MM-DD 00:00:00`) untuk `where_date_lte` (`col < next_day 00:00:00`).
pub fn date_next_day_bound(raw: &str) -> Result<String, String> {
    let d = parse_iso_date(raw)?;
    let next = d
        .succ_opt()
        .ok_or_else(|| format!("Date overflow when computing next day for '{}'", raw))?;
    Ok(format!("{} 00:00:00", next.format("%Y-%m-%d")))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Compiled {
    pub sql: String,
    pub binds: Vec<Value>,
}

fn compile_cond(
    cond: &Cond,
    dialect: DatabaseKind,
    qualify_base: Option<&str>,
    out: &mut String,
    binds: &mut Vec<Value>,
) {
    match cond {
        Cond::Cmp(col, op, val) => {
            let col_sql = col.qualify(qualify_base);
            match (op, val) {
                (Op::Eq, Value::Null) => {
                    out.push_str(&format!("{} IS NULL", col_sql));
                }
                (Op::Ne, Value::Null) => {
                    out.push_str(&format!("{} IS NOT NULL", col_sql));
                }
                _ => {
                    out.push_str(&format!(
                        "{} {} {}",
                        col_sql,
                        op.as_sql(),
                        val.placeholder(dialect)
                    ));
                    if !matches!(val, Value::Null) {
                        binds.push(val.clone());
                    }
                }
            }
        }
        Cond::In(col, values, negated) => {
            let col_sql = col.qualify(qualify_base);
            if values.is_empty() {
                out.push_str(if *negated { "1 = 1" } else { "1 = 0" });
                return;
            }
            let mut placeholders = Vec::with_capacity(values.len());
            for v in values {
                placeholders.push(v.placeholder(dialect));
                if !matches!(v, Value::Null) {
                    binds.push(v.clone());
                }
            }
            let kw = if *negated { "NOT IN" } else { "IN" };
            out.push_str(&format!("{} {} ({})", col_sql, kw, placeholders.join(", ")));
        }
        Cond::Between(col, min, max, negated) => {
            let col_sql = col.qualify(qualify_base);
            let kw = if *negated { "NOT BETWEEN" } else { "BETWEEN" };
            out.push_str(&format!(
                "{} {} {} AND {}",
                col_sql,
                kw,
                min.placeholder(dialect),
                max.placeholder(dialect)
            ));
            if !matches!(min, Value::Null) {
                binds.push(min.clone());
            }
            if !matches!(max, Value::Null) {
                binds.push(max.clone());
            }
        }
        Cond::Null(col, is_not_null) => {
            let col_sql = col.qualify(qualify_base);
            let suffix = if *is_not_null {
                "IS NOT NULL"
            } else {
                "IS NULL"
            };
            out.push_str(&format!("{} {}", col_sql, suffix));
        }
        Cond::Column(left, op, right) => {
            out.push_str(&format!(
                "{} {} {}",
                left.qualify(qualify_base),
                op.as_sql(),
                right.qualify(qualify_base)
            ));
        }
        Cond::ExprCmp(left, op, right) => {
            if let Ok((l_sql, l_binds)) = left.compile(dialect, &[], qualify_base, false) {
                if let Ok((r_sql, r_binds)) = right.compile(dialect, &[], qualify_base, false) {
                    out.push_str(&format!("{} {} {}", l_sql, op.as_sql(), r_sql));
                    binds.extend(l_binds);
                    binds.extend(r_binds);
                }
            }
        }
        Cond::DateEq(col, val) => {
            let col_sql = col.qualify(qualify_base);
            match dialect {
                DatabaseKind::Postgres | DatabaseKind::Mssql => {
                    out.push_str(&format!("CAST({} AS DATE) = ?", col_sql));
                }
                DatabaseKind::MySql | DatabaseKind::Sqlite => {
                    out.push_str(&format!("DATE({}) = ?", col_sql));
                }
            }
            binds.push(val.clone());
        }
        Cond::YearEq(col, year) => {
            let col_sql = col.qualify(qualify_base);
            match dialect {
                DatabaseKind::Sqlite => {
                    out.push_str(&format!("CAST(strftime('%Y', {}) AS INTEGER) = ?", col_sql));
                }
                DatabaseKind::Postgres => {
                    out.push_str(&format!("EXTRACT(YEAR FROM {}) = ?", col_sql));
                }
                DatabaseKind::MySql | DatabaseKind::Mssql => {
                    out.push_str(&format!("YEAR({}) = ?", col_sql));
                }
            }
            binds.push(Value::Int(i64::from(*year)));
        }
        Cond::MonthEq(col, month) => {
            let col_sql = col.qualify(qualify_base);
            match dialect {
                DatabaseKind::Sqlite => {
                    out.push_str(&format!("CAST(strftime('%m', {}) AS INTEGER) = ?", col_sql));
                }
                DatabaseKind::Postgres => {
                    out.push_str(&format!("EXTRACT(MONTH FROM {}) = ?", col_sql));
                }
                DatabaseKind::MySql | DatabaseKind::Mssql => {
                    out.push_str(&format!("MONTH({}) = ?", col_sql));
                }
            }
            binds.push(Value::Int(i64::from(*month)));
        }
        Cond::LikeEscaped(col, negated, pattern) => {
            let col_sql = col.qualify(qualify_base);
            let kw = if *negated { "NOT LIKE" } else { "LIKE" };
            out.push_str(&format!("{} {} ? ESCAPE '\\'", col_sql, kw));
            binds.push(Value::Text(pattern.clone()));
        }
        Cond::InSubquery(col, sub, negated) => {
            let col_sql = col.qualify(qualify_base);
            let kw = if *negated { "NOT IN" } else { "IN" };
            out.push_str(&format!("{} {} ({})", col_sql, kw, sub.sql));
            binds.extend(sub.binds.iter().cloned());
        }
        Cond::SubqueryCmp(sub, op, val) => {
            out.push_str(&format!(
                "({}) {} {}",
                sub.sql,
                op.as_sql(),
                val.placeholder(dialect)
            ));
            binds.extend(sub.binds.iter().cloned());
            if !matches!(val, Value::Null) {
                binds.push(val.clone());
            }
        }
        Cond::Raw(sql, raw_binds) => {
            out.push_str(sql);
            binds.extend(raw_binds.iter().cloned());
        }
        Cond::Exists(sub, negated) => {
            let kw = if *negated { "NOT EXISTS" } else { "EXISTS" };
            out.push_str(&format!("{} ({})", kw, sub.sql));
            binds.extend(sub.binds.iter().cloned());
        }
        Cond::Group(items) => {
            if items.is_empty() {
                out.push_str("1 = 1");
                return;
            }
            out.push('(');
            for (i, (joiner, c)) in items.iter().enumerate() {
                if i > 0 {
                    out.push(' ');
                    out.push_str(joiner.as_sql());
                    out.push(' ');
                }
                compile_cond(c, dialect, qualify_base, out, binds);
            }
            out.push(')');
        }
    }
}

/// Kompilasi daftar kondisi dan optional soft-delete menjadi `(sql_tanpa_WHERE, Vec<Value>)` dalam satu pass.
pub fn compile_conditions(
    conds: &[(Joiner, Cond)],
    soft_delete: Option<(&str, bool)>,
    dialect: DatabaseKind,
) -> Compiled {
    compile_conditions_with_base(conds, soft_delete, None, dialect)
}

/// Kompilasi daftar kondisi dengan opsi auto-qualify kolom tak berawalan dengan `qualify_base`.
pub fn compile_conditions_with_base(
    conds: &[(Joiner, Cond)],
    soft_delete: Option<(&str, bool)>,
    qualify_base: Option<&str>,
    dialect: DatabaseKind,
) -> Compiled {
    let mut user_sql = String::new();
    let mut binds = Vec::new();

    for (i, (joiner, cond)) in conds.iter().enumerate() {
        if i > 0 {
            user_sql.push(' ');
            user_sql.push_str(joiner.as_sql());
            user_sql.push(' ');
        }
        compile_cond(cond, dialect, qualify_base, &mut user_sql, &mut binds);
    }

    let soft_sql = soft_delete.map(|(table, only_trashed)| {
        let null_kw = if only_trashed {
            "IS NOT NULL"
        } else {
            "IS NULL"
        };
        if table.is_empty() {
            format!("deleted_at {}", null_kw)
        } else {
            format!("{}.deleted_at {}", table, null_kw)
        }
    });

    let sql = match (user_sql.is_empty(), soft_sql) {
        (true, None) => String::new(),
        (true, Some(s)) => s,
        (false, None) => user_sql,
        (false, Some(s)) => {
            let has_or = conds.iter().skip(1).any(|(j, _)| *j == Joiner::Or);
            if conds.len() > 1 || has_or {
                format!("({}) AND {}", user_sql, s)
            } else {
                format!("{} AND {}", user_sql, s)
            }
        }
    };

    Compiled { sql, binds }
}

/// Bangun `AnyArguments<'static>` dari slice `&[Value]`.
#[cfg(feature = "any-fallback")]
pub fn values_to_any_args(values: &[Value]) -> sqlx::any::AnyArguments<'static> {
    let mut args = sqlx::any::AnyArguments::default();
    for v in values {
        v.bind_to(&mut args);
    }
    args
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinKind {
    Inner,
    Left,
    Right,
    Cross,
}

impl JoinKind {
    pub fn as_sql(self) -> &'static str {
        match self {
            JoinKind::Inner => "INNER JOIN",
            JoinKind::Left => "LEFT JOIN",
            JoinKind::Right => "RIGHT JOIN",
            JoinKind::Cross => "CROSS JOIN",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum OnRhs {
    Col(Ident),
    Val(Value),
    IsNull(bool),
    Expr(crate::expr::Expr),
}

#[derive(Debug, Clone, PartialEq)]
pub enum JoinOnKind {
    Cmp {
        left: crate::expr::Expr,
        op: Op,
        rhs: OnRhs,
    },
    Raw {
        sql: &'static str,
        binds: Vec<Value>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct JoinOn {
    pub joiner: Joiner,
    pub kind: JoinOnKind,
}

#[derive(Debug, Clone, PartialEq)]
pub struct JoinSpec {
    pub kind: JoinKind,
    pub table: String,
    pub table_key: String,
    pub alias_or_table: String,
    pub has_alias: bool,
    pub ons: Vec<JoinOn>,
}

/// Validasi nama tabel atau `tabel AS alias` / `tabel alias` (1–4 bagian, bare atau quoted).
/// Mengembalikan `(from_expr, alias_or_table)`.
pub fn parse_table_and_alias(raw: &str) -> Result<(String, String), String> {
    let parsed = crate::ident::TableRef::parse(raw)?;
    Ok((parsed.from_sql(), parsed.alias_or_table_sql()))
}

/// Parse referensi tabel lengkap termasuk `table_key` untuk pelacakan konsistensi alias.
pub fn parse_table_ref(raw: &str) -> Result<crate::ident::TableRef, String> {
    crate::ident::TableRef::parse(raw)
}

/// Kompilasi daftar `JoinSpec` menjadi string SQL (`INNER JOIN ... ON ...`) dan daftar bind values,
/// sekaligus memvalidasi batas dialek dan aturan konsistensi alias.
pub fn build_joins_checked(
    joins: &[JoinSpec],
    alias_map: &[(String, String)],
    dialect: DatabaseKind,
) -> Result<Compiled, String> {
    let mut sql = String::new();
    let mut binds = Vec::new();

    for (idx, j) in joins.iter().enumerate() {
        if idx > 0 {
            sql.push(' ');
        }
        sql.push_str(j.kind.as_sql());
        sql.push(' ');
        sql.push_str(&j.table);

        if j.kind != JoinKind::Cross && !j.ons.is_empty() {
            sql.push_str(" ON ");
            for (on_idx, on) in j.ons.iter().enumerate() {
                if on_idx > 0 {
                    sql.push(' ');
                    sql.push_str(on.joiner.as_sql());
                    sql.push(' ');
                }
                match &on.kind {
                    JoinOnKind::Cmp { left, op, rhs } => {
                        let (left_sql, left_binds) =
                            left.compile(dialect, alias_map, None, false)?;
                        match rhs {
                            OnRhs::Col(right) => {
                                right.inner().validate_for_dialect(dialect)?;
                                right.inner().check_alias_consistency(alias_map)?;
                                sql.push_str(&format!(
                                    "{} {} {}",
                                    left_sql,
                                    op.as_sql(),
                                    right.as_str()
                                ));
                                binds.extend(left_binds);
                            }
                            OnRhs::Expr(right_expr) => {
                                let (right_sql, right_binds) =
                                    right_expr.compile(dialect, alias_map, None, false)?;
                                sql.push_str(&format!(
                                    "{} {} {}",
                                    left_sql,
                                    op.as_sql(),
                                    right_sql
                                ));
                                binds.extend(left_binds);
                                binds.extend(right_binds);
                            }
                            OnRhs::Val(val) => match (op, val) {
                                (Op::Eq, Value::Null) => {
                                    sql.push_str(&format!("{} IS NULL", left_sql));
                                    binds.extend(left_binds);
                                }
                                (Op::Ne, Value::Null) => {
                                    sql.push_str(&format!("{} IS NOT NULL", left_sql));
                                    binds.extend(left_binds);
                                }
                                _ => {
                                    sql.push_str(&format!(
                                        "{} {} {}",
                                        left_sql,
                                        op.as_sql(),
                                        val.placeholder(dialect)
                                    ));
                                    binds.extend(left_binds);
                                    if !matches!(val, Value::Null) {
                                        binds.push(val.clone());
                                    }
                                }
                            },
                            OnRhs::IsNull(is_not_null) => {
                                let kw = if *is_not_null {
                                    "IS NOT NULL"
                                } else {
                                    "IS NULL"
                                };
                                sql.push_str(&format!("{} {}", left_sql, kw));
                                binds.extend(left_binds);
                            }
                        }
                    }
                    JoinOnKind::Raw {
                        sql: raw_sql,
                        binds: raw_binds,
                    } => {
                        sql.push_str(raw_sql);
                        binds.extend(raw_binds.iter().cloned());
                    }
                }
            }
        }
    }

    Ok(Compiled { sql, binds })
}

/// Kompilasi daftar `JoinSpec` menjadi string SQL (`INNER JOIN ... ON ...`) dan daftar bind values.
pub fn build_joins(joins: &[JoinSpec], dialect: DatabaseKind) -> Compiled {
    build_joins_checked(joins, &[], dialect).unwrap_or(Compiled {
        sql: String::new(),
        binds: Vec::new(),
    })
}
