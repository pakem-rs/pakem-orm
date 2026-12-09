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
    Float(f64),
    Text(String),
    Date(NaiveDate),
    DateTime(NaiveDateTime),
    Decimal(Decimal),
    Uuid(Uuid),
}

impl Value {
    /// Placeholder SQL per dialek untuk nilai ini (`?` atau `CAST(? AS ...)`).
    /// Untuk `Value::Null`, mengembalikan `"NULL"` dan **tidak** menambah bind parameter.
    pub fn placeholder(&self, dialect: DatabaseKind) -> &'static str {
        match self {
            Value::Null => "NULL",
            Value::Bool(_) | Value::Int(_) | Value::Float(_) | Value::Text(_) => "?",
            Value::Date(_) => match dialect {
                DatabaseKind::Postgres | DatabaseKind::Mssql => "CAST(? AS DATE)",
                DatabaseKind::MySql | DatabaseKind::Sqlite => "?",
            },
            Value::DateTime(_) => match dialect {
                DatabaseKind::Postgres => "CAST(? AS TIMESTAMP)",
                DatabaseKind::Mssql => "CAST(? AS DATETIME2)",
                DatabaseKind::MySql | DatabaseKind::Sqlite => "?",
            },
            Value::Decimal(_) => match dialect {
                DatabaseKind::Postgres => "CAST(? AS NUMERIC)",
                DatabaseKind::MySql | DatabaseKind::Mssql => "CAST(? AS DECIMAL(38,10))",
                DatabaseKind::Sqlite => "?",
            },
            Value::Uuid(_) => match dialect {
                DatabaseKind::Postgres => "CAST(? AS UUID)",
                DatabaseKind::Mssql => "CAST(? AS UNIQUEIDENTIFIER)",
                DatabaseKind::MySql | DatabaseKind::Sqlite => "?",
            },
        }
    }

    /// Tambahkan nilai ke `sqlx::any::AnyArguments` (melewati `Value::Null` karena literal `NULL`).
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
            Value::Float(v) => {
                let _ = args.add(*v);
            }
            Value::Text(s) => {
                let _ = args.add(s.clone());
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
    pub fn bind_literal_to(&self, args: &mut sqlx::any::AnyArguments<'_>) {
        use sqlx::Arguments;
        match self {
            Value::Null => {
                let _ = args.add(Option::<String>::None);
            }
            _ => self.bind_to(args),
        }
    }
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
        Value::Int(v as i64)
    }
}
impl From<u64> for Value {
    fn from(v: u64) -> Self {
        Value::Int(v as i64)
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

/// Identifier kolom/tabel yang sudah tervalidasi (`col` atau `table.col`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ident(String);

impl Ident {
    pub fn parse(raw: &str, allowed: &[&str]) -> Result<Self, String> {
        let trimmed = raw.trim();
        let valid_part = |p: &str| {
            let mut chars = p.chars();
            let Some(first) = chars.next() else {
                return false;
            };
            (first.is_ascii_alphabetic() || first == '_')
                && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        };
        let parts: Vec<&str> = trimmed.split('.').collect();
        let is_valid = match parts.as_slice() {
            [col] => valid_part(col),
            [tbl, col] => valid_part(tbl) && valid_part(col),
            _ => false,
        };
        if !is_valid {
            return Err(format!("Invalid SQL column identifier: '{}'", raw));
        }
        if !allowed.is_empty() {
            let col_only = parts.last().copied().unwrap_or(trimmed);
            if !allowed.contains(&col_only) && !allowed.contains(&trimmed) {
                return Err(format!(
                    "Column '{}' is not in the model's allowed columns",
                    raw
                ));
            }
        }
        Ok(Self(trimmed.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn qualify<'a>(&'a self, base_ref: Option<&str>) -> std::borrow::Cow<'a, str> {
        match base_ref {
            Some(base) if !base.is_empty() && !self.0.contains('.') => {
                std::borrow::Cow::Owned(format!("{}.{}", base, self.0))
            }
            _ => std::borrow::Cow::Borrowed(&self.0),
        }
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
            let suffix = if *is_not_null { "IS NOT NULL" } else { "IS NULL" };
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
        let null_kw = if only_trashed { "IS NOT NULL" } else { "IS NULL" };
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
}

#[derive(Debug, Clone, PartialEq)]
pub struct JoinOn {
    pub joiner: Joiner,
    pub left: Ident,
    pub op: Op,
    pub rhs: OnRhs,
}

#[derive(Debug, Clone, PartialEq)]
pub struct JoinSpec {
    pub kind: JoinKind,
    pub table: String,
    pub alias_or_table: String,
    pub ons: Vec<JoinOn>,
}

fn is_valid_ident_segment(part: &str) -> bool {
    let mut chars = part.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Validasi nama tabel atau `tabel AS alias` sesuai pola
/// `^[A-Za-z_][A-Za-z0-9_]*(\.[A-Za-z_][A-Za-z0-9_]*)?( +(?i:as) +[A-Za-z_][A-Za-z0-9_]*)?$`.
/// Mengembalikan `(table_expr, alias_or_table)`.
pub fn parse_table_and_alias(raw: &str) -> Result<(String, String), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Invalid SQL table identifier: empty".to_string());
    }
    let tokens: Vec<&str> = trimmed.split_whitespace().collect();
    let validate_table = |t: &str| {
        let parts: Vec<&str> = t.split('.').collect();
        match parts.as_slice() {
            [tbl] => is_valid_ident_segment(tbl),
            [schema, tbl] => is_valid_ident_segment(schema) && is_valid_ident_segment(tbl),
            _ => false,
        }
    };
    match tokens.as_slice() {
        [tbl] if validate_table(tbl) => Ok(((*tbl).to_string(), (*tbl).to_string())),
        [tbl, kw, alias]
            if kw.eq_ignore_ascii_case("as")
                && validate_table(tbl)
                && is_valid_ident_segment(alias) =>
        {
            Ok((format!("{} AS {}", tbl, alias), (*alias).to_string()))
        }
        _ => Err(format!("Invalid SQL table or alias identifier: '{}'", raw)),
    }
}

/// Kompilasi daftar `JoinSpec` menjadi string SQL (`INNER JOIN ... ON ...`) dan daftar bind values.
pub fn build_joins(joins: &[JoinSpec], dialect: DatabaseKind) -> Compiled {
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
                match &on.rhs {
                    OnRhs::Col(right) => {
                        sql.push_str(&format!(
                            "{} {} {}",
                            on.left.as_str(),
                            on.op.as_sql(),
                            right.as_str()
                        ));
                    }
                    OnRhs::Val(val) => match (on.op, val) {
                        (Op::Eq, Value::Null) => {
                            sql.push_str(&format!("{} IS NULL", on.left.as_str()));
                        }
                        (Op::Ne, Value::Null) => {
                            sql.push_str(&format!("{} IS NOT NULL", on.left.as_str()));
                        }
                        _ => {
                            sql.push_str(&format!(
                                "{} {} {}",
                                on.left.as_str(),
                                on.op.as_sql(),
                                val.placeholder(dialect)
                            ));
                            if !matches!(val, Value::Null) {
                                binds.push(val.clone());
                            }
                        }
                    },
                    OnRhs::IsNull(is_not_null) => {
                        let kw = if *is_not_null { "IS NOT NULL" } else { "IS NULL" };
                        sql.push_str(&format!("{} {}", on.left.as_str(), kw));
                    }
                }
            }
        }
    }

    Compiled { sql, binds }
}
