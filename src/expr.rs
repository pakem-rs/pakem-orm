use crate::cond::Value;
use crate::connection::DatabaseKind;
use crate::ident::Ident;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VarcharLen {
    Len(u32),
    Max,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SqlType {
    Text,
    Varchar(VarcharLen),
    Nvarchar(VarcharLen),
    Char(u32),
    Int,
    BigInt,
    Decimal(u8, u8),
    Date,
    DateTime,
    Bit,
}

impl SqlType {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let up = raw.trim().to_ascii_uppercase();
        if up == "TEXT" {
            return Ok(SqlType::Text);
        }
        if up == "INT" {
            return Ok(SqlType::Int);
        }
        if up == "BIGINT" {
            return Ok(SqlType::BigInt);
        }
        if up == "DATE" {
            return Ok(SqlType::Date);
        }
        if up == "DATETIME" {
            return Ok(SqlType::DateTime);
        }
        if up == "BIT" {
            return Ok(SqlType::Bit);
        }
        if let Some(inner) = up
            .strip_prefix("VARCHAR(")
            .and_then(|s| s.strip_suffix(')'))
        {
            let inner = inner.trim();
            return if inner == "MAX" {
                Ok(SqlType::Varchar(VarcharLen::Max))
            } else {
                inner
                    .parse::<u32>()
                    .map(|n| SqlType::Varchar(VarcharLen::Len(n)))
                    .map_err(|_| format!("Panjang VARCHAR tidak valid: {raw}"))
            };
        }
        if let Some(inner) = up
            .strip_prefix("NVARCHAR(")
            .and_then(|s| s.strip_suffix(')'))
        {
            let inner = inner.trim();
            return if inner == "MAX" {
                Ok(SqlType::Nvarchar(VarcharLen::Max))
            } else {
                inner
                    .parse::<u32>()
                    .map(|n| SqlType::Nvarchar(VarcharLen::Len(n)))
                    .map_err(|_| format!("Panjang NVARCHAR tidak valid: {raw}"))
            };
        }
        if let Some(inner) = up.strip_prefix("CHAR(").and_then(|s| s.strip_suffix(')')) {
            return inner
                .trim()
                .parse::<u32>()
                .map(SqlType::Char)
                .map_err(|_| format!("Panjang CHAR tidak valid: {raw}"));
        }
        if let Some(inner) = up
            .strip_prefix("DECIMAL(")
            .and_then(|s| s.strip_suffix(')'))
        {
            if let Some((p_str, s_str)) = inner.split_once(',') {
                let p = p_str
                    .trim()
                    .parse::<u8>()
                    .map_err(|_| format!("Presisi DECIMAL tidak valid: {raw}"))?;
                let s = s_str
                    .trim()
                    .parse::<u8>()
                    .map_err(|_| format!("Skala DECIMAL tidak valid: {raw}"))?;
                return Ok(SqlType::Decimal(p, s));
            }
            return Err(format!("Format DECIMAL harus DECIMAL(p,s): {raw}"));
        }
        Err(format!(
            "Tipe SQL tidak diizinkan dalam daftar putih: {raw}"
        ))
    }

    pub fn to_sql(self, dialect: DatabaseKind) -> String {
        match (self, dialect) {
            (SqlType::Text, DatabaseKind::MySql) => "CHAR".into(),
            (SqlType::Text, DatabaseKind::Mssql) => "NVARCHAR(MAX)".into(),
            (SqlType::Text, _) => "TEXT".into(),
            (SqlType::Varchar(VarcharLen::Len(n)), DatabaseKind::MySql) => format!("CHAR({n})"),
            (SqlType::Varchar(VarcharLen::Max), DatabaseKind::MySql) => "CHAR".into(),
            (SqlType::Varchar(_), DatabaseKind::Sqlite) => "TEXT".into(),
            (SqlType::Varchar(VarcharLen::Len(n)), _) => format!("VARCHAR({n})"),
            (SqlType::Varchar(VarcharLen::Max), _) => "VARCHAR(MAX)".into(),
            (SqlType::Nvarchar(_), DatabaseKind::Sqlite) => "TEXT".into(),
            (SqlType::Nvarchar(VarcharLen::Len(n)), DatabaseKind::MySql) => format!("CHAR({n})"),
            (SqlType::Nvarchar(VarcharLen::Max), DatabaseKind::MySql) => "CHAR".into(),
            (SqlType::Nvarchar(VarcharLen::Len(n)), DatabaseKind::Postgres) => {
                format!("VARCHAR({n})")
            }
            (SqlType::Nvarchar(VarcharLen::Max), DatabaseKind::Postgres) => "TEXT".into(),
            (SqlType::Nvarchar(VarcharLen::Len(n)), DatabaseKind::Mssql) => {
                format!("NVARCHAR({n})")
            }
            (SqlType::Nvarchar(VarcharLen::Max), DatabaseKind::Mssql) => "NVARCHAR(MAX)".into(),
            (SqlType::Char(_), DatabaseKind::Sqlite) => "TEXT".into(),
            (SqlType::Char(n), _) => format!("CHAR({n})"),
            (SqlType::Int, DatabaseKind::Sqlite) => "INTEGER".into(),
            (SqlType::Int, DatabaseKind::MySql) => "SIGNED".into(),
            (SqlType::Int, _) => "INT".into(),
            (SqlType::BigInt, DatabaseKind::MySql) => "SIGNED".into(),
            (SqlType::BigInt, DatabaseKind::Sqlite) => "INTEGER".into(),
            (SqlType::BigInt, _) => "BIGINT".into(),
            (SqlType::Decimal(p, s), _) => format!("DECIMAL({p},{s})"),
            (SqlType::Date, DatabaseKind::Sqlite) => "TEXT".into(),
            (SqlType::Date, _) => "DATE".into(),
            (SqlType::DateTime, DatabaseKind::Postgres) => "TIMESTAMP".into(),
            (SqlType::DateTime, DatabaseKind::MySql) => "DATETIME".into(),
            (SqlType::DateTime, DatabaseKind::Sqlite) => "TEXT".into(),
            (SqlType::DateTime, DatabaseKind::Mssql) => "DATETIME2".into(),
            (SqlType::Bit, DatabaseKind::Postgres) => "BOOLEAN".into(),
            (SqlType::Bit, DatabaseKind::Sqlite) => "INTEGER".into(),
            (SqlType::Bit, _) => "BIT".into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Func {
    Rtrim,
    Ltrim,
    Trim,
    Upper,
    Lower,
    Coalesce,
    Len,
    Substring,
    Concat,
    StringAgg,
}

impl Func {
    pub fn to_sql(self, dialect: DatabaseKind, args: Vec<String>) -> String {
        match (self, dialect) {
            (Func::Rtrim, _) => format!("RTRIM({})", args.join(", ")),
            (Func::Ltrim, _) => format!("LTRIM({})", args.join(", ")),
            (Func::Trim, DatabaseKind::Mssql) => format!("LTRIM(RTRIM({}))", args.join(", ")),
            (Func::Trim, _) => format!("TRIM({})", args.join(", ")),
            (Func::Upper, _) => format!("UPPER({})", args.join(", ")),
            (Func::Lower, _) => format!("LOWER({})", args.join(", ")),
            (Func::Coalesce, _) => format!("COALESCE({})", args.join(", ")),
            (Func::Len, DatabaseKind::Mssql) => format!("LEN({})", args.join(", ")),
            (Func::Len, DatabaseKind::MySql) => format!("CHAR_LENGTH({})", args.join(", ")),
            (Func::Len, _) => format!("LENGTH({})", args.join(", ")),
            (Func::Substring, _) => format!("SUBSTRING({})", args.join(", ")),
            (Func::Concat, DatabaseKind::Sqlite) => format!("({})", args.join(" || ")),
            (Func::Concat, _) => format!("CONCAT({})", args.join(", ")),
            (Func::StringAgg, DatabaseKind::Mssql | DatabaseKind::Postgres) => {
                format!(
                    "STRING_AGG({}, {})",
                    args.first().map(|s| s.as_str()).unwrap_or(""),
                    args.get(1).map(|s| s.as_str()).unwrap_or("','")
                )
            }
            (Func::StringAgg, DatabaseKind::MySql) => {
                format!(
                    "GROUP_CONCAT({} SEPARATOR {})",
                    args.first().map(|s| s.as_str()).unwrap_or(""),
                    args.get(1).map(|s| s.as_str()).unwrap_or("','")
                )
            }
            (Func::StringAgg, DatabaseKind::Sqlite) => {
                format!(
                    "GROUP_CONCAT({}, {})",
                    args.first().map(|s| s.as_str()).unwrap_or(""),
                    args.get(1).map(|s| s.as_str()).unwrap_or("','")
                )
            }
        }
    }
}

/// AST Ekspresi SQL bertipe dan tervalidasi untuk `SELECT`, `JOIN`, `WHERE`, dan `ORDER BY`.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Col(Ident),
    Val(Value),
    Cast(Box<Expr>, SqlType),
    Func(Func, Vec<Expr>),
    Invalid(String),
}

impl From<&str> for Expr {
    fn from(s: &str) -> Self {
        match Ident::parse(s, false) {
            Ok(id) => Expr::Col(id),
            Err(e) => Expr::Invalid(e),
        }
    }
}

impl From<String> for Expr {
    fn from(s: String) -> Self {
        Expr::from(s.as_str())
    }
}

impl From<&String> for Expr {
    fn from(s: &String) -> Self {
        Expr::from(s.as_str())
    }
}

impl From<Ident> for Expr {
    fn from(id: Ident) -> Self {
        Expr::Col(id)
    }
}

impl Expr {
    /// Periksa validitas ekspresi (termasuk error `Expr::Invalid`, batas dialek, wildcard, dan konsistensi alias).
    pub fn validate(
        &self,
        dialect: DatabaseKind,
        alias_map: &[(String, String)],
        allow_wildcard: bool,
    ) -> Result<(), String> {
        match self {
            Expr::Invalid(msg) => Err(msg.clone()),
            Expr::Val(_) => Ok(()),
            Expr::Col(ident) => {
                if !allow_wildcard
                    && ident
                        .parts
                        .iter()
                        .any(|p| matches!(p, crate::ident::IdentPart::Wildcard))
                {
                    return Err("Wildcard '*' hanya diizinkan di dalam klausa SELECT".into());
                }
                ident.validate_for_dialect(dialect)?;
                ident.check_alias_consistency(alias_map)?;
                Ok(())
            }
            Expr::Cast(inner, _) => inner.validate(dialect, alias_map, false),
            Expr::Func(_, args) => {
                for arg in args {
                    arg.validate(dialect, alias_map, false)?;
                }
                Ok(())
            }
        }
    }

    /// Kompilasi `Expr` menjadi SQL dan daftar parameter `Value` yang terurut.
    pub fn compile(
        &self,
        dialect: DatabaseKind,
        alias_map: &[(String, String)],
        base_ref: Option<&str>,
        allow_wildcard: bool,
    ) -> Result<(String, Vec<Value>), String> {
        self.validate(dialect, alias_map, allow_wildcard)?;
        let mut binds = Vec::new();
        let sql = self.compile_inner(dialect, base_ref, &mut binds);
        Ok((sql, binds))
    }

    fn compile_inner(
        &self,
        dialect: DatabaseKind,
        base_ref: Option<&str>,
        binds: &mut Vec<Value>,
    ) -> String {
        match self {
            Expr::Invalid(_) => String::new(),
            Expr::Col(ident) => ident.qualify(base_ref).to_sql(),
            Expr::Val(val) => {
                let ph = val.placeholder(dialect).to_string();
                if !matches!(val, Value::Null) {
                    binds.push(val.clone());
                }
                ph
            }
            Expr::Cast(inner, ty) => {
                let inner_sql = inner.compile_inner(dialect, base_ref, binds);
                format!("CAST({} AS {})", inner_sql, ty.to_sql(dialect))
            }
            Expr::Func(func, args) => {
                let arg_sqls = args
                    .iter()
                    .map(|a| a.compile_inner(dialect, base_ref, binds))
                    .collect();
                func.to_sql(dialect, arg_sqls)
            }
        }
    }

    /// Shortcut kompilasi SQL tanpa prefix tabel (untuk snapshot / testing).
    pub fn to_sql(&self, dialect: DatabaseKind) -> Result<String, String> {
        self.compile(dialect, &[], None, false).map(|(sql, _)| sql)
    }
}

pub fn col(ident: &str) -> Expr {
    Expr::from(ident)
}

pub fn val<T: Into<Value>>(v: T) -> Expr {
    Expr::Val(v.into())
}

pub fn cast(expr: impl Into<Expr>, sql_type: &str) -> Expr {
    let inner = expr.into();
    if let Expr::Invalid(msg) = inner {
        return Expr::Invalid(msg);
    }
    match SqlType::parse(sql_type) {
        Ok(ty) => Expr::Cast(Box::new(inner), ty),
        Err(msg) => Expr::Invalid(msg),
    }
}

pub fn rtrim(expr: impl Into<Expr>) -> Expr {
    Expr::Func(Func::Rtrim, vec![expr.into()])
}

pub fn string_agg(expr: impl Into<Expr>, sep: &str) -> Expr {
    Expr::Func(
        Func::StringAgg,
        vec![expr.into(), Expr::Val(Value::Text(sep.to_string()))],
    )
}

pub fn ltrim(expr: impl Into<Expr>) -> Expr {
    Expr::Func(Func::Ltrim, vec![expr.into()])
}

pub fn trim(expr: impl Into<Expr>) -> Expr {
    Expr::Func(Func::Trim, vec![expr.into()])
}

pub fn upper(expr: impl Into<Expr>) -> Expr {
    Expr::Func(Func::Upper, vec![expr.into()])
}

pub fn lower(expr: impl Into<Expr>) -> Expr {
    Expr::Func(Func::Lower, vec![expr.into()])
}

pub fn coalesce(a: impl Into<Expr>, b: impl Into<Expr>) -> Expr {
    Expr::Func(Func::Coalesce, vec![a.into(), b.into()])
}

pub fn len(expr: impl Into<Expr>) -> Expr {
    Expr::Func(Func::Len, vec![expr.into()])
}

pub fn substr(expr: impl Into<Expr>, start: i64, length: i64) -> Expr {
    Expr::Func(
        Func::Substring,
        vec![
            expr.into(),
            Expr::Val(Value::Int(start)),
            Expr::Val(Value::Int(length)),
        ],
    )
}

pub fn concat(exprs: impl IntoIterator<Item = Expr>) -> Expr {
    Expr::Func(Func::Concat, exprs.into_iter().collect())
}
