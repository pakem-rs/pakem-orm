use crate::connection::{DatabaseKind, DatabasePool};
use serde::{Deserialize, Serialize};
use sqlx::{any::AnyArguments, Arguments, FromRow};
use std::marker::PhantomData;

/// Result alias ramah developer untuk operasi database & ORM (menggantikan Result<T, sqlx::Error>)
pub type OrmResult<T> = Result<T, sqlx::Error>;

/// Struct untuk menampung hasil pagination bergaya Laravel LengthAwarePaginator.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LengthAwarePaginator<T> {
    pub items: Vec<T>,
    pub total: i64,
    pub per_page: usize,
    pub current_page: usize,
    pub last_page: usize,
}

fn is_valid_ident_part(s: &str) -> bool {
    !s.is_empty()
        && !s.bytes().next().is_some_and(|b| b.is_ascii_digit())
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn validate_ident(name: &str, kind: &str) -> Result<(), String> {
    if is_valid_ident_part(name) {
        Ok(())
    } else {
        Err(format!("Invalid SQL {} identifier: '{}'", kind, name))
    }
}

fn validate_column_name(col: &str, allowed: &[&str]) -> Result<(), String> {
    if let Some((tbl, col_part)) = col.split_once('.') {
        if !is_valid_ident_part(tbl) || !is_valid_ident_part(col_part) {
            return Err(format!("Invalid SQL column identifier: '{}'", col));
        }
        return Ok(());
    }
    if !is_valid_ident_part(col) {
        return Err(format!("Invalid SQL column identifier: '{}'", col));
    }
    if !allowed.is_empty() && !allowed.contains(&col) {
        return Err(format!("Unknown model column: '{}'", col));
    }
    Ok(())
}

fn validate_operator(op: &str) -> Result<&'static str, String> {
    match op.trim().to_ascii_uppercase().as_str() {
        "=" => Ok("="),
        "!=" => Ok("!="),
        "<>" => Ok("<>"),
        ">" => Ok(">"),
        ">=" => Ok(">="),
        "<" => Ok("<"),
        "<=" => Ok("<="),
        "LIKE" => Ok("LIKE"),
        "NOT LIKE" => Ok("NOT LIKE"),
        "ILIKE" => Ok("ILIKE"),
        "IS" => Ok("IS"),
        "IS NOT" => Ok("IS NOT"),
        _ => Err(format!("Invalid SQL operator: '{}'", op)),
    }
}

fn validate_direction(dir: &str) -> Result<&'static str, String> {
    match dir.trim().to_ascii_uppercase().as_str() {
        "ASC" => Ok("ASC"),
        "DESC" => Ok("DESC"),
        _ => Err(format!("Invalid ORDER BY direction: '{}'", dir)),
    }
}

/// Clone `AnyArguments<'q>` untuk dipakai ulang di `paginate()` dan `chunk()`.
fn clone_any_args<'q>(src: &AnyArguments<'q>) -> AnyArguments<'q> {
    let mut dst = AnyArguments::default();
    dst.values.0 = src.values.0.clone();
    dst
}

/// QueryBuilder — Fluent API untuk membangun SQL query secara dinamis.
pub struct QueryBuilder<'a, T> {
    pool: &'a DatabasePool,
    table: &'static str,
    allowed_columns: &'static [&'static str],
    validation_error: Option<String>,
    select: String,
    wheres: Vec<String>,
    args: AnyArguments<'a>,
    limit: Option<usize>,
    offset: Option<usize>,
    order_bys: Vec<String>,
    group_bys: Vec<String>,
    havings: Vec<String>,
    joins: Vec<String>,
    eager_with: Vec<String>,
    with_trashed: bool,
    only_trashed: bool,
    pub has_soft_deletes: bool,
    _marker: PhantomData<T>,
}

impl<'a, T> QueryBuilder<'a, T>
where
    T: for<'r> FromRow<'r, sqlx::any::AnyRow> + Send + Unpin + serde::de::DeserializeOwned,
{
    pub fn new(pool: &'a DatabasePool, table: &'static str) -> Self {
        Self {
            pool,
            table,
            allowed_columns: &[],
            validation_error: None,
            select: "*".to_string(),
            wheres: Vec::new(),
            args: AnyArguments::default(),
            limit: None,
            offset: None,
            order_bys: Vec::new(),
            group_bys: Vec::new(),
            havings: Vec::new(),
            joins: Vec::new(),
            eager_with: Vec::new(),
            with_trashed: false,
            only_trashed: false,
            has_soft_deletes: false,
            _marker: PhantomData,
        }
    }

    pub fn with_allowed_columns(mut self, columns: &'static [&'static str]) -> Self {
        self.allowed_columns = columns;
        self
    }

    fn record_error(&mut self, msg: String) {
        if self.validation_error.is_none() {
            self.validation_error = Some(msg);
        }
    }

    fn check_valid(&self) -> Result<(), sqlx::Error> {
        if let Some(ref msg) = self.validation_error {
            return Err(sqlx::Error::Protocol(msg.clone().into()));
        }
        Ok(())
    }

    /// Eager load relasi.
    /// Contoh: `.with("posts")`
    pub fn with(mut self, relation: &str) -> Self {
        self.eager_with.push(relation.to_string());
        self
    }

    /// Tambahkan JOIN.
    /// Contoh: `.join("JOIN posts p ON p.user_id = users.id")`
    pub fn join(mut self, join_clause: &str) -> Self {
        self.joins.push(join_clause.to_string());
        self
    }

    /// Tentukan kolom yang akan diambil.
    pub fn select(mut self, columns: &str) -> Self {
        self.select = columns.to_string();
        self
    }

    /// Tambahkan klausa WHERE bertipe (compile-time checked, zero validation overhead).
    /// Contoh: `User::query(&pool).where_col(User::EMAIL.eq("a@b.id"))`
    pub fn where_col<V>(mut self, cond: crate::typed::Condition<T, V>) -> Self
    where
        V: 'a + Send + sqlx::Encode<'a, sqlx::Any> + sqlx::Type<sqlx::Any>,
    {
        let prefix = if self.wheres.is_empty() { "" } else { "AND " };
        if let Some(val) = cond.value {
            self.wheres.push(format!("{}{} {} ?", prefix, cond.column, cond.op));
            let _ = self.args.add(val);
        } else {
            self.wheres.push(format!("{}{} {}", prefix, cond.column, cond.op));
        }
        self
    }

    /// Tambahkan klausa OR WHERE bertipe (compile-time checked).
    pub fn or_where_col<V>(mut self, cond: crate::typed::Condition<T, V>) -> Self
    where
        V: 'a + Send + sqlx::Encode<'a, sqlx::Any> + sqlx::Type<sqlx::Any>,
    {
        let prefix = if self.wheres.is_empty() { "" } else { "OR " };
        if let Some(val) = cond.value {
            self.wheres.push(format!("{}{} {} ?", prefix, cond.column, cond.op));
            let _ = self.args.add(val);
        } else {
            self.wheres.push(format!("{}{} {}", prefix, cond.column, cond.op));
        }
        self
    }

    /// Tambahkan ORDER BY bertipe (compile-time checked, mendukung multi-kolom).
    /// Contoh: `User::query(&pool).order_col(User::ID.desc())`
    pub fn order_col(mut self, order: crate::typed::Order<T>) -> Self {
        self.order_bys.push(format!("{} {}", order.column, order.dir));
        self
    }

    /// Tambahkan klausa WHERE.
    /// Contoh: `.filter("email", "=", "user@example.com")`
    pub fn filter<V>(mut self, column: &str, operator: &str, value: V) -> Self
    where
        V: 'a + Send + sqlx::Encode<'a, sqlx::Any> + sqlx::Type<sqlx::Any>,
    {
        if let Err(e) = validate_column_name(column, self.allowed_columns) {
            self.record_error(e);
            return self;
        }
        let op = match validate_operator(operator) {
            Ok(op) => op,
            Err(e) => {
                self.record_error(e);
                return self;
            }
        };
        let prefix = if self.wheres.is_empty() { "" } else { "AND " };
        self.wheres.push(format!("{}{} {} ?", prefix, column, op));
        let _ = self.args.add(value);
        self
    }

    /// Shortcut WHERE column = value
    pub fn where_eq<V>(self, column: &str, value: V) -> Self
    where
        V: 'a + Send + sqlx::Encode<'a, sqlx::Any> + sqlx::Type<sqlx::Any>,
    {
        self.filter(column, "=", value)
    }

    /// Dynamically add a equality condition with owned String or &str column and value
    pub fn where_eq_str(mut self, column: &str, value: &str) -> Self {
        if let Err(e) = validate_column_name(column, self.allowed_columns) {
            self.record_error(e);
            return self;
        }
        let prefix = if self.wheres.is_empty() { "" } else { "AND " };
        self.wheres.push(format!("{}{} = ?", prefix, column));
        let _ = self.args.add(value.to_string());
        self
    }

    /// Shortcut WHERE column != value
    pub fn where_ne<V>(self, column: &str, value: V) -> Self
    where
        V: 'a + Send + sqlx::Encode<'a, sqlx::Any> + sqlx::Type<sqlx::Any>,
    {
        self.filter(column, "!=", value)
    }

    /// Shortcut WHERE column LIKE value
    pub fn where_like<V>(self, column: &str, value: V) -> Self
    where
        V: 'a + Send + sqlx::Encode<'a, sqlx::Any> + sqlx::Type<sqlx::Any>,
    {
        self.filter(column, "LIKE", value)
    }

    /// Shortcut WHERE column IS NULL
    pub fn where_null(mut self, column: &str) -> Self {
        if let Err(e) = validate_column_name(column, self.allowed_columns) {
            self.record_error(e);
            return self;
        }
        let prefix = if self.wheres.is_empty() { "" } else { "AND " };
        self.wheres.push(format!("{}{} IS NULL", prefix, column));
        self
    }

    /// Shortcut WHERE column IS NOT NULL
    pub fn where_not_null(mut self, column: &str) -> Self {
        if let Err(e) = validate_column_name(column, self.allowed_columns) {
            self.record_error(e);
            return self;
        }
        let prefix = if self.wheres.is_empty() { "" } else { "AND " };
        self.wheres
            .push(format!("{}{} IS NOT NULL", prefix, column));
        self
    }

    /// Tambahkan klausa OR WHERE.
    pub fn or_filter<V>(mut self, column: &str, operator: &str, value: V) -> Self
    where
        V: 'a + Send + sqlx::Encode<'a, sqlx::Any> + sqlx::Type<sqlx::Any>,
    {
        if let Err(e) = validate_column_name(column, self.allowed_columns) {
            self.record_error(e);
            return self;
        }
        let op = match validate_operator(operator) {
            Ok(op) => op,
            Err(e) => {
                self.record_error(e);
                return self;
            }
        };
        let prefix = if self.wheres.is_empty() { "" } else { "OR " };
        self.wheres.push(format!("{}{} {} ?", prefix, column, op));
        let _ = self.args.add(value);
        self
    }

    /// Tambahkan klausa WHERE IN.
    pub fn where_in<V>(mut self, column: &str, values: Vec<V>) -> Self
    where
        V: 'a + Send + sqlx::Encode<'a, sqlx::Any> + sqlx::Type<sqlx::Any>,
    {
        if let Err(e) = validate_column_name(column, self.allowed_columns) {
            self.record_error(e);
            return self;
        }
        if values.is_empty() {
            let prefix = if self.wheres.is_empty() { "" } else { "AND " };
            self.wheres.push(format!("{}1 = 0", prefix));
            return self;
        }

        let placeholders = vec!["?"; values.len()].join(", ");
        let prefix = if self.wheres.is_empty() { "" } else { "AND " };
        self.wheres
            .push(format!("{}{} IN ({})", prefix, column, placeholders));

        for val in values {
            let _ = self.args.add(val);
        }
        self
    }

    /// Shortcut untuk ORDER BY created_at DESC.
    pub fn latest(self) -> Self {
        self.order_by("created_at", "DESC")
    }

    /// Shortcut untuk ORDER BY created_at ASC.
    pub fn oldest(self) -> Self {
        self.order_by("created_at", "ASC")
    }

    /// Tambahkan ORDER BY (mendukung pemanggilan berantai untuk multi-kolom).
    pub fn order_by(mut self, column: &str, direction: &str) -> Self {
        if let Err(e) = validate_column_name(column, self.allowed_columns) {
            self.record_error(e);
            return self;
        }
        let dir = match validate_direction(direction) {
            Ok(d) => d,
            Err(e) => {
                self.record_error(e);
                return self;
            }
        };
        self.order_bys.push(format!("{} {}", column, dir));
        self
    }

    /// Batasi jumlah record.
    pub fn limit(mut self, limit: usize) -> Self {
        self.limit = Some(limit);
        self
    }

    /// Tentukan offset query.
    pub fn offset(mut self, offset: usize) -> Self {
        self.offset = Some(offset);
        self
    }

    /// Tambahkan klausa WHERE BETWEEN min AND max.
    pub fn where_between<V1, V2>(mut self, column: &str, min: V1, max: V2) -> Self
    where
        V1: 'a + Send + sqlx::Encode<'a, sqlx::Any> + sqlx::Type<sqlx::Any>,
        V2: 'a + Send + sqlx::Encode<'a, sqlx::Any> + sqlx::Type<sqlx::Any>,
    {
        if let Err(e) = validate_column_name(column, self.allowed_columns) {
            self.record_error(e);
            return self;
        }
        let prefix = if self.wheres.is_empty() { "" } else { "AND " };
        self.wheres
            .push(format!("{}{} BETWEEN ? AND ?", prefix, column));
        let _ = self.args.add(min);
        let _ = self.args.add(max);
        self
    }

    /// Tambahkan klausa WHERE NOT IN.
    pub fn where_not_in<V>(mut self, column: &str, values: Vec<V>) -> Self
    where
        V: 'a + Send + sqlx::Encode<'a, sqlx::Any> + sqlx::Type<sqlx::Any>,
    {
        if let Err(e) = validate_column_name(column, self.allowed_columns) {
            self.record_error(e);
            return self;
        }
        if values.is_empty() {
            let prefix = if self.wheres.is_empty() { "" } else { "AND " };
            self.wheres.push(format!("{}1 = 0", prefix));
            return self;
        }

        let placeholders = vec!["?"; values.len()].join(", ");
        let prefix = if self.wheres.is_empty() { "" } else { "AND " };
        self.wheres
            .push(format!("{}{} NOT IN ({})", prefix, column, placeholders));

        for val in values {
            let _ = self.args.add(val);
        }
        self
    }

    /// Shortcut OR WHERE.
    pub fn or_where<V>(self, column: &str, operator: &str, value: V) -> Self
    where
        V: 'a + Send + sqlx::Encode<'a, sqlx::Any> + sqlx::Type<sqlx::Any>,
    {
        self.or_filter(column, operator, value)
    }

    /// Tambahkan GROUP BY (mendukung pemanggilan berantai untuk multi-kolom).
    pub fn group_by(mut self, column: &str) -> Self {
        if let Err(e) = validate_column_name(column, self.allowed_columns) {
            self.record_error(e);
            return self;
        }
        self.group_bys.push(column.to_string());
        self
    }

    /// Tambahkan HAVING.
    pub fn having<V>(mut self, column: &str, operator: &str, value: V) -> Self
    where
        V: 'a + Send + sqlx::Encode<'a, sqlx::Any> + sqlx::Type<sqlx::Any>,
    {
        if let Err(e) = validate_column_name(column, self.allowed_columns) {
            self.record_error(e);
            return self;
        }
        let op = match validate_operator(operator) {
            Ok(op) => op,
            Err(e) => {
                self.record_error(e);
                return self;
            }
        };
        self.havings.push(format!("{} {} ?", column, op));
        let _ = self.args.add(value);
        self
    }

    /// Tambahkan grup kondisi `AND (...)` (contoh: `status = ? AND (judul LIKE ? OR isi LIKE ?)`).
    pub fn where_group<F>(mut self, f: F) -> Self
    where
        F: FnOnce(Self) -> Self,
    {
        let sub = Self::new(self.pool, self.table).with_allowed_columns(self.allowed_columns);
        let sub = f(sub);
        if let Some(err) = sub.validation_error {
            self.record_error(err);
            return self;
        }
        if !sub.wheres.is_empty() {
            let prefix = if self.wheres.is_empty() { "" } else { "AND " };
            self.wheres.push(format!("{}({})", prefix, sub.wheres.join(" ")));
            self.args.values.0.extend(sub.args.values.0);
        }
        self
    }

    /// Tambahkan grup kondisi `OR (...)`.
    pub fn or_where_group<F>(mut self, f: F) -> Self
    where
        F: FnOnce(Self) -> Self,
    {
        let sub = Self::new(self.pool, self.table).with_allowed_columns(self.allowed_columns);
        let sub = f(sub);
        if let Some(err) = sub.validation_error {
            self.record_error(err);
            return self;
        }
        if !sub.wheres.is_empty() {
            let prefix = if self.wheres.is_empty() { "" } else { "OR " };
            self.wheres.push(format!("{}({})", prefix, sub.wheres.join(" ")));
            self.args.values.0.extend(sub.args.values.0);
        }
        self
    }

    /// Tambahkan klausa WHERE EXISTS untuk relasi (Laravel: whereHas).
    /// Contoh: `query.where_has("posts", "user_id", "id")`
    pub fn where_has(mut self, relation_table: &str, foreign_key: &str, local_key: &str) -> Self {
        if let Err(e) = validate_ident(relation_table, "relation_table")
            .and_then(|_| validate_ident(foreign_key, "foreign_key"))
            .and_then(|_| validate_column_name(local_key, self.allowed_columns))
        {
            self.record_error(e);
            return self;
        }
        let prefix = if self.wheres.is_empty() { "" } else { "AND " };
        self.wheres.push(format!(
            "{}EXISTS (SELECT 1 FROM {} WHERE {}.{} = {}.{})",
            prefix, relation_table, relation_table, foreign_key, self.table, local_key
        ));
        self
    }

    /// Varian `where_has` yang juga memfilter `relation_table.deleted_at IS NULL`.
    pub fn where_has_active(mut self, relation_table: &str, foreign_key: &str, local_key: &str) -> Self {
        if let Err(e) = validate_ident(relation_table, "relation_table")
            .and_then(|_| validate_ident(foreign_key, "foreign_key"))
            .and_then(|_| validate_column_name(local_key, self.allowed_columns))
        {
            self.record_error(e);
            return self;
        }
        let prefix = if self.wheres.is_empty() { "" } else { "AND " };
        self.wheres.push(format!(
            "{}EXISTS (SELECT 1 FROM {} WHERE {}.{} = {}.{} AND {}.deleted_at IS NULL)",
            prefix, relation_table, relation_table, foreign_key, self.table, local_key, relation_table
        ));
        self
    }

    /// Tambahkan klausa WHERE NOT EXISTS untuk relasi (Laravel: whereDoesntHave).
    /// Contoh: `query.where_doesnt_have("posts", "user_id", "id")`
    pub fn where_doesnt_have(mut self, relation_table: &str, foreign_key: &str, local_key: &str) -> Self {
        if let Err(e) = validate_ident(relation_table, "relation_table")
            .and_then(|_| validate_ident(foreign_key, "foreign_key"))
            .and_then(|_| validate_column_name(local_key, self.allowed_columns))
        {
            self.record_error(e);
            return self;
        }
        let prefix = if self.wheres.is_empty() { "" } else { "AND " };
        self.wheres.push(format!(
            "{}NOT EXISTS (SELECT 1 FROM {} WHERE {}.{} = {}.{})",
            prefix, relation_table, relation_table, foreign_key, self.table, local_key
        ));
        self
    }

    /// Varian `where_doesnt_have` yang memfilter `relation_table.deleted_at IS NULL`.
    pub fn where_doesnt_have_active(mut self, relation_table: &str, foreign_key: &str, local_key: &str) -> Self {
        if let Err(e) = validate_ident(relation_table, "relation_table")
            .and_then(|_| validate_ident(foreign_key, "foreign_key"))
            .and_then(|_| validate_column_name(local_key, self.allowed_columns))
        {
            self.record_error(e);
            return self;
        }
        let prefix = if self.wheres.is_empty() { "" } else { "AND " };
        self.wheres.push(format!(
            "{}NOT EXISTS (SELECT 1 FROM {} WHERE {}.{} = {}.{} AND {}.deleted_at IS NULL)",
            prefix, relation_table, relation_table, foreign_key, self.table, local_key, relation_table
        ));
        self
    }

    /// Sertakan baris yang telah di-soft-delete dalam query (Laravel: withTrashed)
    /// Aktifkan mode soft deletes pada query ini
    pub fn soft_deletes(mut self) -> Self {
        self.has_soft_deletes = true;
        self
    }

    /// Sertakan baris yang telah di-soft-delete dalam query (Laravel: withTrashed)
    pub fn with_trashed(mut self) -> Self {
        self.has_soft_deletes = true;
        self.with_trashed = true;
        self
    }

    /// Ambil HANYA baris yang telah di-soft-delete (Laravel: onlyTrashed)
    pub fn only_trashed(mut self) -> Self {
        self.has_soft_deletes = true;
        self.only_trashed = true;
        self
    }



    /// Terapkan filter query secara kondisional jika kondisi bernilai true (Laravel: when)
    pub fn when<F>(self, condition: bool, callback: F) -> Self
    where
        F: FnOnce(Self) -> Self,
    {
        if condition {
            callback(self)
        } else {
            self
        }
    }

    /// Terapkan filter query secara kondisional jika kondisi bernilai false (Laravel: unless)
    pub fn unless<F>(self, condition: bool, callback: F) -> Self
    where
        F: FnOnce(Self) -> Self,
    {
        if !condition {
            callback(self)
        } else {
            self
        }
    }

    /// Tentukan kolom SELECT kustom atau ekspresi SQL mentah (Laravel: selectRaw)
    pub fn select_raw(mut self, raw_sql: &str) -> Self {
        self.select = raw_sql.to_string();
        self
    }

    /// Tambahkan klausa WHERE mentah (Laravel: `whereRaw`).
    ///
    /// # Keamanan
    /// Jangan pernah memasukkan input pengguna langsung ke `raw_sql`!
    /// Gunakan [`Self::where_raw_bind`] untuk klausa mentah yang membutuhkan parameter.
    pub fn where_raw(mut self, raw_sql: &str) -> Self {
        let prefix = if self.wheres.is_empty() { "" } else { "AND " };
        self.wheres.push(format!("{}{}", prefix, raw_sql));
        self
    }

    /// Tambahkan klausa WHERE mentah dengan 1 parameter binding aman (`?`),
    /// mencegah SQL Injection dibanding menyisipkan nilai langsung ke string SQL.
    pub fn where_raw_bind<V>(mut self, raw_sql: &str, value: V) -> Self
    where
        V: 'a + Send + sqlx::Encode<'a, sqlx::Any> + sqlx::Type<sqlx::Any>,
    {
        let prefix = if self.wheres.is_empty() { "" } else { "AND " };
        self.wheres.push(format!("{}{}", prefix, raw_sql));
        let _ = self.args.add(value);
        self
    }

    /// Shortcut OR WHERE column = value
    pub fn or_where_eq<V>(self, column: &str, value: V) -> Self
    where
        V: 'a + Send + sqlx::Encode<'a, sqlx::Any> + sqlx::Type<sqlx::Any>,
    {
        self.or_filter(column, "=", value)
    }

    /// Tambahkan klausa WHERE column NOT BETWEEN min AND max.
    pub fn where_not_between<V1, V2>(mut self, column: &str, min: V1, max: V2) -> Self
    where
        V1: 'a + Send + sqlx::Encode<'a, sqlx::Any> + sqlx::Type<sqlx::Any>,
        V2: 'a + Send + sqlx::Encode<'a, sqlx::Any> + sqlx::Type<sqlx::Any>,
    {
        if let Err(e) = validate_column_name(column, self.allowed_columns) {
            self.record_error(e);
            return self;
        }
        let prefix = if self.wheres.is_empty() { "" } else { "AND " };
        self.wheres
            .push(format!("{}{} NOT BETWEEN ? AND ?", prefix, column));
        let _ = self.args.add(min);
        let _ = self.args.add(max);
        self
    }

    /// Tambahkan klausa WHERE DATE(column) = date
    pub fn where_date(mut self, column: &str, date: &str) -> Self {
        if let Err(e) = validate_column_name(column, self.allowed_columns) {
            self.record_error(e);
            return self;
        }
        let prefix = if self.wheres.is_empty() { "" } else { "AND " };
        self.wheres.push(format!("{}DATE({}) = ?", prefix, column));
        let _ = self.args.add(date.to_string());
        self
    }

    /// Tambahkan nilai suatu kolom secara atomik di database (Laravel: increment)
    pub async fn increment(self, column: &str, amount: i64) -> Result<u64, sqlx::Error> {
        self.check_valid()?;
        validate_column_name(column, self.allowed_columns)
            .map_err(|e| sqlx::Error::Protocol(e.into()))?;
        let where_clause = self.build_where_clause(true);
        let sql = format!("UPDATE {} SET {} = {} + ?{}", self.table, column, column, where_clause);
        let sql = self.pool.prepare_sql(&sql);
        let mut combined = AnyArguments::default();
        let _ = combined.add(amount);
        combined.values.0.extend(self.args.values.0);
        let res = sqlx::query_with(&sql, combined).execute(&self.pool.pool).await?;
        Ok(res.rows_affected())
    }

    /// Kurangkan nilai suatu kolom secara atomik di database (Laravel: decrement)
    pub async fn decrement(self, column: &str, amount: i64) -> Result<u64, sqlx::Error> {
        self.check_valid()?;
        validate_column_name(column, self.allowed_columns)
            .map_err(|e| sqlx::Error::Protocol(e.into()))?;
        let where_clause = self.build_where_clause(true);
        let sql = format!("UPDATE {} SET {} = {} - ?{}", self.table, column, column, where_clause);
        let sql = self.pool.prepare_sql(&sql);
        let mut combined = AnyArguments::default();
        let _ = combined.add(amount);
        combined.values.0.extend(self.args.values.0);
        let res = sqlx::query_with(&sql, combined).execute(&self.pool.pool).await?;
        Ok(res.rows_affected())
    }

    /// Pulihkan record yang terhapus (Soft Delete Restore ala Laravel)
    pub async fn restore(self) -> Result<u64, sqlx::Error> {
        self.check_valid()?;
        let where_clause = if !self.wheres.is_empty() {
            format!(" WHERE ({}) AND deleted_at IS NOT NULL", self.wheres.join(" "))
        } else {
            " WHERE deleted_at IS NOT NULL".to_string()
        };
        let sql = format!("UPDATE {} SET deleted_at = NULL{}", self.table, where_clause);
        let prepared_sql = self.pool.prepare_sql(&sql);
        let res = sqlx::query_with(&prepared_sql, self.args)
            .execute(&self.pool.pool)
            .await?;
        Ok(res.rows_affected())
    }

    /// Ambil satu kolom tertentu sebagai Vec<String> (Laravel: pluck)
    pub async fn pluck_strings(mut self, column: &str) -> Result<Vec<String>, sqlx::Error> {
        self.check_valid()?;
        validate_column_name(column, self.allowed_columns)
            .map_err(|e| sqlx::Error::Protocol(e.into()))?;
        self.select = format!("CAST({} AS TEXT)", column);
        let sql = self.build_sql();
        let rows: Vec<(Option<String>,)> = sqlx::query_as_with::<sqlx::Any, (Option<String>,), _>(&sql, self.args)
            .fetch_all(&self.pool.pool)
            .await?;
        Ok(rows.into_iter().filter_map(|r| r.0).collect())
    }

    /// Debugging: Mengambil string SQL yang dihasilkan.
    pub fn to_sql(&self) -> String {
        self.build_sql()
    }

    /// Ambil semua record yang cocok.
    pub async fn get(self) -> Result<Vec<T>, sqlx::Error>
    where
        T: crate::model::Model,
    {
        self.check_valid()?;
        if self.pool.kind == crate::connection::DatabaseKind::Mssql {
            let sql = self.build_sql();
            let mut items = crate::mssql_adapter::query_models::<T>(self.pool, &sql).await?;
            for relation in self.eager_with {
                T::eager_load(&relation, &mut items, self.pool).await?;
            }
            return Ok(items);
        }

        let sql = self.build_sql();
        let mut items = sqlx::query_with::<sqlx::Any, _>(&sql, self.args)
            .try_map(|row: sqlx::any::AnyRow| T::from_any_row(&row))
            .fetch_all(&self.pool.pool)
            .await?;

        // Jalankan Eager Loading jika ada relasi yang diminta
        for relation in self.eager_with {
            T::eager_load(&relation, &mut items, self.pool).await?;
        }

        Ok(items)
    }

    /// Ambil record pertama yang cocok.
    pub async fn first(mut self) -> Result<Option<T>, sqlx::Error>
    where
        T: crate::model::Model,
    {
        self.check_valid()?;
        self.limit = Some(1);
        let sql = self.build_sql();

        if self.pool.kind == crate::connection::DatabaseKind::Mssql {
            return crate::mssql_adapter::query_first::<T>(self.pool, &sql).await;
        }

        sqlx::query_with::<sqlx::Any, _>(&sql, self.args)
            .try_map(|row: sqlx::any::AnyRow| T::from_any_row(&row))
            .fetch_optional(&self.pool.pool)
            .await
    }

    /// Ambil record pertama yang cocok, atau buat baru dengan data yang diberikan jika tidak ditemukan.
    pub async fn first_or_create<K, V>(
        self,
        data: impl IntoIterator<Item = (K, V)>,
    ) -> Result<T, sqlx::Error>
    where
        K: AsRef<str>,
        V: ToString,
        T: crate::model::Model,
    {
        let pool = self.pool;
        let table = self.table;
        let allowed_columns = self.allowed_columns;

        if let Some(item) = self.first().await? {
            return Ok(item);
        }

        // Tidak ketemu, lakukan INSERT ke tabel
        let pairs: Vec<(String, String)> = data
            .into_iter()
            .map(|(k, v)| (k.as_ref().to_string(), v.to_string()))
            .collect();
        for pair in &pairs {
            validate_column_name(&pair.0, allowed_columns)
                .map_err(|e| sqlx::Error::Protocol(e.into()))?;
        }

        if pairs.is_empty() {
            return Err(sqlx::Error::Decode("No fields provided for first_or_create".into()));
        }

        let keys: Vec<String> = pairs.iter().map(|p| p.0.clone()).collect();
        let placeholders = vec!["?"; keys.len()].join(", ");
        let supports_returning = matches!(
            pool.kind,
            DatabaseKind::Postgres | DatabaseKind::Sqlite
        );

        let pk = if supports_returning {
            let sql = format!(
                "INSERT INTO {} ({}) VALUES ({}) RETURNING id",
                table,
                keys.join(", "),
                placeholders
            );
            let prepared_sql = pool.prepare_sql(&sql);
            let mut query = sqlx::query_as::<_, (i64,)>(&prepared_sql);
            for pair in &pairs {
                query = query.bind(&pair.1);
            }
            let row = query.fetch_one(&pool.pool).await?;
            row.0
        } else {
            let sql = format!(
                "INSERT INTO {} ({}) VALUES ({})",
                table,
                keys.join(", "),
                placeholders
            );
            let prepared_sql = pool.prepare_sql(&sql);
            let mut conn = pool.pool.acquire().await?;
            let mut query = sqlx::query(&prepared_sql);
            for pair in &pairs {
                query = query.bind(&pair.1);
            }
            let res = query.execute(&mut *conn).await?;
            if let Some(inserted_id) = res.last_insert_id() {
                inserted_id
            } else {
                let row: (i64,) = sqlx::query_as("SELECT CAST(LAST_INSERT_ID() AS SIGNED)")
                    .fetch_one(&mut *conn)
                    .await?;
                row.0
            }
        };

        T::find(pool, pk).await
    }

    /// Cari record berdasarkan kriteria query. Jika ditemukan, perbarui dengan data yang diberikan.
    /// Jika tidak ditemukan, buat record baru dengan data tersebut (Laravel: updateOrCreate).
    pub async fn update_or_create<K, V>(
        self,
        values: impl IntoIterator<Item = (K, V)>,
    ) -> Result<T, sqlx::Error>
    where
        K: AsRef<str>,
        V: ToString,
        T: crate::model::Model,
    {
        let pool = self.pool;
        let table = self.table;
        let allowed_columns = self.allowed_columns;

        let pairs: Vec<(String, String)> = values
            .into_iter()
            .map(|(k, v)| (k.as_ref().to_string(), v.to_string()))
            .collect();
        for pair in &pairs {
            validate_column_name(&pair.0, allowed_columns)
                .map_err(|e| sqlx::Error::Protocol(e.into()))?;
        }

        if let Some(existing) = self.first().await? {
            let pk = existing.primary_key();
            if !pairs.is_empty() {
                let mut q_update = Self::new(pool, table);
                q_update = q_update.where_eq_str("id", &pk.to_string());
                q_update.update(pairs).await?;
            }
            T::find(pool, pk).await
        } else {
            let keys: Vec<String> = pairs.iter().map(|p| p.0.clone()).collect();
            let placeholders = vec!["?"; keys.len()].join(", ");
            let supports_returning = matches!(
                pool.kind,
                DatabaseKind::Postgres | DatabaseKind::Sqlite
            );

            let pk = if supports_returning {
                let sql = format!(
                    "INSERT INTO {} ({}) VALUES ({}) RETURNING id",
                    table,
                    keys.join(", "),
                    placeholders
                );
                let prepared_sql = pool.prepare_sql(&sql);
                let mut query = sqlx::query_as::<_, (i64,)>(&prepared_sql);
                for pair in &pairs {
                    query = query.bind(&pair.1);
                }
                let row = query.fetch_one(&pool.pool).await?;
                row.0
            } else {
                let sql = format!(
                    "INSERT INTO {} ({}) VALUES ({})",
                    table,
                    keys.join(", "),
                    placeholders
                );
                let prepared_sql = pool.prepare_sql(&sql);
                let mut conn = pool.pool.acquire().await?;
                let mut query = sqlx::query(&prepared_sql);
                for pair in &pairs {
                    query = query.bind(&pair.1);
                }
                let res = query.execute(&mut *conn).await?;
                if let Some(inserted_id) = res.last_insert_id() {
                    inserted_id
                } else {
                    let row: (i64,) = sqlx::query_as("SELECT CAST(LAST_INSERT_ID() AS SIGNED)")
                        .fetch_one(&mut *conn)
                        .await?;
                    row.0
                }
            };

            T::find(pool, pk).await
        }
    }

    /// Memproses data dalam potongan batch secara bertahap (Laravel: chunk).
    /// Sangat ramah memori (RAM-efficient) saat memproses data berjumlah besar.
    pub async fn chunk<F, Fut>(
        self,
        chunk_size: usize,
        mut callback: F,
    ) -> Result<(), sqlx::Error>
    where
        T: crate::model::Model,
        F: FnMut(Vec<T>) -> Fut,
        Fut: std::future::Future<Output = Result<(), sqlx::Error>>,
    {
        let pool = self.pool;
        let table = self.table;
        let mut page = 1;

        loop {
            let offset = (page - 1) * chunk_size;
            let mut q = Self::new(pool, table).with_allowed_columns(self.allowed_columns);
            q.select = self.select.clone();
            q.wheres = self.wheres.clone();
            q.order_bys = if self.order_bys.is_empty() {
                vec!["id ASC".to_string()]
            } else {
                self.order_bys.clone()
            };
            q.group_bys = self.group_bys.clone();
            q.havings = self.havings.clone();
            q.joins = self.joins.clone();
            q.has_soft_deletes = self.has_soft_deletes;
            q.with_trashed = self.with_trashed;
            q.only_trashed = self.only_trashed;
            q.limit = Some(chunk_size);
            q.offset = Some(offset);
            q.args = clone_any_args(&self.args);

            let items = q.get().await?;
            if items.is_empty() {
                break;
            }

            let count = items.len();
            callback(items).await?;

            if count < chunk_size {
                break;
            }
            page += 1;
        }

        Ok(())
    }

    /// Lakukan mass update pada record yang memenuhi kriteria query.
    pub async fn update<K, V>(
        self,
        data: impl IntoIterator<Item = (K, V)>,
    ) -> Result<u64, sqlx::Error>
    where
        K: AsRef<str>,
        V: ToString,
    {
        self.check_valid()?;
        let pairs: Vec<(String, String)> = data
            .into_iter()
            .map(|(k, v)| (k.as_ref().to_string(), v.to_string()))
            .collect();

        if pairs.is_empty() {
            return Ok(0);
        }
        for pair in &pairs {
            validate_column_name(&pair.0, self.allowed_columns)
                .map_err(|e| sqlx::Error::Protocol(e.into()))?;
        }

        let set_clause = pairs
            .iter()
            .map(|p| format!("{} = ?", p.0))
            .collect::<Vec<_>>()
            .join(", ");

        let sql = format!("UPDATE {} SET {}{}", self.table, set_clause, self.build_where_clause(true));

        let prepared_sql = self.pool.prepare_sql(&sql);
        let mut combined = AnyArguments::default();
        for pair in &pairs {
            let _ = combined.add(pair.1.clone());
        }
        combined.values.0.extend(self.args.values.0);

        let res = sqlx::query_with(&prepared_sql, combined)
            .execute(&self.pool.pool)
            .await?;
        Ok(res.rows_affected())
    }

    /// Ambil record pertama yang cocok, atau return Error jika tidak ditemukan.
    pub async fn first_or_fail(self) -> Result<T, sqlx::Error>
    where
        T: crate::model::Model,
    {
        self.first()
            .await?
            .ok_or(sqlx::Error::RowNotFound)
    }

    /// Ambil record berdasarkan ID atau return Error.
    pub async fn find_or_fail(pool: &'a DatabasePool, id: i64) -> Result<T, sqlx::Error>
    where
        T: crate::model::Model,
    {
        T::find(pool, id).await
    }

    /// Count total rows.
    pub async fn count(mut self) -> Result<i64, sqlx::Error> {
        self.check_valid()?;
        self.select = "COUNT(*)".to_string();
        self.limit = None;
        self.offset = None;
        self.order_bys.clear();
        let sql = self.build_sql();
        let row: (i64,) = sqlx::query_as_with::<sqlx::Any, (i64,), _>(&sql, self.args)
            .fetch_one(&self.pool.pool)
            .await?;
        Ok(row.0)
    }

    /// Melakukan paginasi query dan mengembalikan `LengthAwarePaginator<T>`.
    pub async fn paginate(
        mut self,
        page: usize,
        per_page: usize,
    ) -> Result<LengthAwarePaginator<T>, sqlx::Error>
    where
        T: crate::model::Model,
    {
        self.check_valid()?;
        let page = page.max(1);
        let per_page = per_page.max(1);

        let offset = (page - 1) * per_page;

        let joins_clause = if self.joins.is_empty() {
            String::new()
        } else {
            format!(" {}", self.joins.join(" "))
        };
        let count_sql = format!(
            "SELECT COUNT(*) FROM {}{}{}",
            self.table,
            joins_clause,
            self.build_where_clause(true)
        );
        let count_sql = self.pool.prepare_sql(&count_sql);
        let count_args = clone_any_args(&self.args);

        let total: i64 = sqlx::query_scalar_with(&count_sql, count_args)
            .fetch_one(&self.pool.pool)
            .await?;

        self.limit = Some(per_page);
        self.offset = Some(offset);

        let items = self.get().await?;
        let last_page = ((total as f64) / (per_page as f64)).ceil() as usize;

        Ok(LengthAwarePaginator {
            items,
            total,
            per_page,
            current_page: page,
            last_page: last_page.max(1),
        })
    }

    /// Soft delete semua record yang cocok dengan kriteria query.
    pub async fn delete(self) -> Result<u64, sqlx::Error> {
        self.check_valid()?;
        let where_clause = if !self.wheres.is_empty() {
            format!(" WHERE ({}) AND deleted_at IS NULL", self.wheres.join(" "))
        } else {
            " WHERE deleted_at IS NULL".to_string()
        };
        let sql = format!("UPDATE {} SET deleted_at = CURRENT_TIMESTAMP{}", self.table, where_clause);
        let sql = self.pool.prepare_sql(&sql);
        let res = sqlx::query_with(&sql, self.args).execute(&self.pool.pool).await?;
        Ok(res.rows_affected())
    }

    /// Hard delete (permanen) semua record yang cocok dengan kriteria query.
    pub async fn force_delete(self) -> Result<u64, sqlx::Error> {
        self.check_valid()?;
        let where_clause = self.build_where_clause(false);
        let sql = format!("DELETE FROM {}{}", self.table, where_clause);
        let sql = self.pool.prepare_sql(&sql);
        let res = sqlx::query_with(&sql, self.args).execute(&self.pool.pool).await?;
        Ok(res.rows_affected())
    }

    /// Alias eksplisit untuk delete() (Soft Delete semua record yang cocok).
    pub async fn soft_delete(self) -> Result<u64, sqlx::Error> {
        self.delete().await
    }

    /// Check if any matching rows exist.
    pub async fn exists(self) -> Result<bool, sqlx::Error> {
        Ok(self.count().await? > 0)
    }

    /// Check if no matching rows exist.
    pub async fn doesnt_exist(self) -> Result<bool, sqlx::Error> {
        Ok(self.count().await? == 0)
    }

    #[inline]
    fn float64_sql_type(&self) -> &'static str {
        match self.pool.kind {
            crate::connection::DatabaseKind::Sqlite => "REAL",
            crate::connection::DatabaseKind::MySql => "DOUBLE",
            crate::connection::DatabaseKind::Postgres
            | crate::connection::DatabaseKind::Mssql => "DOUBLE PRECISION",
        }
    }

    /// Hitung SUM dari sebuah kolom.
    pub async fn sum(mut self, column: &str) -> Result<f64, sqlx::Error> {
        self.check_valid()?;
        validate_column_name(column, self.allowed_columns)
            .map_err(|e| sqlx::Error::Protocol(e.into()))?;
        self.select = format!("CAST(COALESCE(SUM({}), 0) AS {})", column, self.float64_sql_type());
        let sql = self.build_sql();
        let row: (f64,) = sqlx::query_as_with::<sqlx::Any, (f64,), _>(&sql, self.args)
            .fetch_one(&self.pool.pool)
            .await?;
        Ok(row.0)
    }

    /// Hitung AVG dari sebuah kolom.
    pub async fn avg(mut self, column: &str) -> Result<f64, sqlx::Error> {
        self.check_valid()?;
        validate_column_name(column, self.allowed_columns)
            .map_err(|e| sqlx::Error::Protocol(e.into()))?;
        self.select = format!("CAST(COALESCE(AVG({}), 0) AS {})", column, self.float64_sql_type());
        let sql = self.build_sql();
        let row: (f64,) = sqlx::query_as_with::<sqlx::Any, (f64,), _>(&sql, self.args)
            .fetch_one(&self.pool.pool)
            .await?;
        Ok(row.0)
    }

    /// Cari MIN dari sebuah kolom.
    pub async fn min(mut self, column: &str) -> Result<Option<f64>, sqlx::Error> {
        self.check_valid()?;
        validate_column_name(column, self.allowed_columns)
            .map_err(|e| sqlx::Error::Protocol(e.into()))?;
        self.select = format!("CAST(MIN({}) AS {})", column, self.float64_sql_type());
        let sql = self.build_sql();
        let row: (Option<f64>,) = sqlx::query_as_with::<sqlx::Any, (Option<f64>,), _>(&sql, self.args)
            .fetch_one(&self.pool.pool)
            .await?;
        Ok(row.0)
    }

    /// Cari MAX dari sebuah kolom.
    pub async fn max(mut self, column: &str) -> Result<Option<f64>, sqlx::Error> {
        self.check_valid()?;
        validate_column_name(column, self.allowed_columns)
            .map_err(|e| sqlx::Error::Protocol(e.into()))?;
        self.select = format!("CAST(MAX({}) AS {})", column, self.float64_sql_type());
        let sql = self.build_sql();
        let row: (Option<f64>,) = sqlx::query_as_with::<sqlx::Any, (Option<f64>,), _>(&sql, self.args)
            .fetch_one(&self.pool.pool)
            .await?;
        Ok(row.0)
    }

    fn build_where_clause(&self, include_soft_deletes: bool) -> String {
        let soft_delete_clause = if !include_soft_deletes || !self.has_soft_deletes {
            ""
        } else if self.only_trashed {
            "deleted_at IS NOT NULL"
        } else if self.with_trashed {
            ""
        } else {
            "deleted_at IS NULL"
        };

        if !self.wheres.is_empty() {
            if !soft_delete_clause.is_empty() {
                format!(" WHERE ({}) AND {}", self.wheres.join(" "), soft_delete_clause)
            } else {
                format!(" WHERE {}", self.wheres.join(" "))
            }
        } else if !soft_delete_clause.is_empty() {
            format!(" WHERE {}", soft_delete_clause)
        } else {
            String::new()
        }
    }

    /// Bangun string SQL otomatis disesuaikan dengan driver database.
    fn build_sql(&self) -> String {
        let mut sql = format!("SELECT {} FROM {}", self.select, self.table);

        if !self.joins.is_empty() {
            sql.push(' ');
            sql.push_str(&self.joins.join(" "));
        }

        sql.push_str(&self.build_where_clause(true));

        if !self.group_bys.is_empty() {
            sql.push_str(&format!(" GROUP BY {}", self.group_bys.join(", ")));
        }

        if !self.havings.is_empty() {
            sql.push_str(" HAVING ");
            sql.push_str(&self.havings.join(" AND "));
        }

        if !self.order_bys.is_empty() {
            sql.push_str(&format!(" ORDER BY {}", self.order_bys.join(", ")));
        }

        if self.pool.kind == crate::connection::DatabaseKind::Mssql {
            if self.limit.is_some() || self.offset.is_some() {
                if self.order_bys.is_empty() {
                    sql.push_str(" ORDER BY (SELECT NULL)");
                }
                let offset = self.offset.unwrap_or(0);
                sql.push_str(&format!(" OFFSET {} ROWS", offset));
                if let Some(limit) = self.limit {
                    sql.push_str(&format!(" FETCH NEXT {} ROWS ONLY", limit));
                }
            }
        } else {
            if let Some(limit) = self.limit {
                sql.push_str(&format!(" LIMIT {}", limit));
            }

            if let Some(offset) = self.offset {
                sql.push_str(&format!(" OFFSET {}", offset));
            }
        }

        self.pool.prepare_sql(&sql)
    }
}
