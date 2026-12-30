#[cfg(feature = "any-fallback")]
use crate::cond::values_to_any_args;
use crate::cond::{
    Compiled, Cond, Ident, JoinKind, JoinOn, JoinOnKind, JoinSpec, Joiner, OnRhs, Op, SubQuery,
    Value, build_joins, compile_conditions, compile_conditions_with_base, escape_like,
    parse_table_ref, try_values_to_native_args,
};
use crate::connection::{DatabaseKind, DatabasePool};
use crate::expr::Expr;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::marker::PhantomData;
use std::str::FromStr;

/// Result alias ramah developer untuk operasi database & ORM (menggantikan Result<T, sqlx::Error>)
pub type OrmResult<T> = Result<T, sqlx::Error>;

/// Struct untuk menampung hasil pagination terstruktur Pakem (`LengthAwarePaginator`).
/// Hasil agregasi statistik publikasi dalam satu round-trip query (`agg_counts`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PublishStats {
    pub total: i64,
    pub published: i64,
    pub draft: i64,
    pub scheduled: i64,
}

pub struct LengthAwarePaginator<T> {
    pub items: Vec<T>,
    pub total: i64,
    pub per_page: usize,
    pub current_page: usize,
    pub last_page: usize,
}

/// Struct untuk menampung hasil cursor pagination (`cursor_paginate`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CursorPaginator<T> {
    pub items: Vec<T>,
    pub next_cursor: Option<i64>,
    pub per_page: usize,
    pub has_more: bool,
}

/// Filter kondisi untuk relasi pada `where_has_where` / `has_count_where`.
pub struct RelationFilter {
    pub(crate) conds: Vec<(Joiner, Cond)>,
    pub(crate) validation_error: Option<String>,
}

impl RelationFilter {
    fn new() -> Self {
        Self {
            conds: Vec::new(),
            validation_error: None,
        }
    }

    fn record_error(&mut self, msg: String) {
        if self.validation_error.is_none() {
            self.validation_error = Some(msg);
        }
    }

    fn push_cmp<V: Into<Value>>(mut self, joiner: Joiner, col: &str, op: Op, val: V) -> Self {
        match Ident::parse(col, &[]) {
            Ok(id) => self.conds.push((joiner, Cond::Cmp(id, op, val.into()))),
            Err(e) => self.record_error(e),
        }
        self
    }

    pub fn where_eq<V: Into<Value>>(self, col: &str, val: V) -> Self {
        self.push_cmp(Joiner::And, col, Op::Eq, val)
    }

    pub fn where_ne<V: Into<Value>>(self, col: &str, val: V) -> Self {
        self.push_cmp(Joiner::And, col, Op::Ne, val)
    }

    pub fn where_gt<V: Into<Value>>(self, col: &str, val: V) -> Self {
        self.push_cmp(Joiner::And, col, Op::Gt, val)
    }

    pub fn where_gte<V: Into<Value>>(self, col: &str, val: V) -> Self {
        self.push_cmp(Joiner::And, col, Op::Gte, val)
    }

    pub fn where_lt<V: Into<Value>>(self, col: &str, val: V) -> Self {
        self.push_cmp(Joiner::And, col, Op::Lt, val)
    }

    pub fn where_lte<V: Into<Value>>(self, col: &str, val: V) -> Self {
        self.push_cmp(Joiner::And, col, Op::Lte, val)
    }

    pub fn where_like<V: Into<Value>>(self, col: &str, val: V) -> Self {
        self.push_cmp(Joiner::And, col, Op::Like, val)
    }

    pub fn where_null(mut self, col: &str) -> Self {
        match Ident::parse(col, &[]) {
            Ok(id) => self.conds.push((Joiner::And, Cond::Null(id, false))),
            Err(e) => self.record_error(e),
        }
        self
    }

    pub fn where_not_null(mut self, col: &str) -> Self {
        match Ident::parse(col, &[]) {
            Ok(id) => self.conds.push((Joiner::And, Cond::Null(id, true))),
            Err(e) => self.record_error(e),
        }
        self
    }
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

fn validate_direction(dir: &str) -> Result<&'static str, String> {
    match dir.trim().to_ascii_uppercase().as_str() {
        "ASC" => Ok("ASC"),
        "DESC" => Ok("DESC"),
        _ => Err(format!("Invalid ORDER BY direction: '{}'", dir)),
    }
}

/// QueryBuilder — Fluent API untuk membangun SQL query secara dinamis berbasis pohon kondisi (`Cond`).
pub struct QueryBuilder<'a, T> {
    pool: &'a DatabasePool,
    table: &'static str,
    base_alias: Option<String>,
    allowed_columns: &'static [&'static str],
    validation_error: Option<String>,
    select: String,
    select_is_custom: bool,
    select_binds: Vec<Value>,
    conds: Vec<(Joiner, Cond)>,
    limit: Option<usize>,
    top: Option<usize>,
    offset: Option<usize>,
    order_bys: Vec<String>,
    group_bys: Vec<String>,
    having_conds: Vec<(String, Op, Value)>,
    joins: Vec<JoinSpec>,
    applies: Vec<(bool, String, String, Vec<Value>)>,
    ctes: Vec<(String, String, Vec<Value>)>,
    table_hints: Vec<&'static str>,
    eager_with: Vec<String>,
    lock_for_update: bool,
    with_trashed: bool,
    only_trashed: bool,
    pub has_soft_deletes: bool,
    _marker: PhantomData<T>,
}

impl<'a, T> QueryBuilder<'a, T>
where
    T: crate::model::ModelAnyRowCompat + Send + Unpin + serde::de::DeserializeOwned,
{
    pub fn new(pool: &'a DatabasePool, table: &'static str) -> Self {
        Self {
            pool,
            table,
            base_alias: None,
            allowed_columns: &[],
            validation_error: None,
            select: "*".to_string(),
            select_is_custom: false,
            select_binds: Vec::new(),
            conds: Vec::new(),
            limit: None,
            top: None,
            offset: None,
            order_bys: Vec::new(),
            group_bys: Vec::new(),
            having_conds: Vec::new(),
            joins: Vec::new(),
            applies: Vec::new(),
            ctes: Vec::new(),
            table_hints: Vec::new(),
            eager_with: Vec::new(),
            lock_for_update: false,
            with_trashed: false,
            only_trashed: false,
            has_soft_deletes: false,
            _marker: PhantomData,
        }
    }

    fn base_ref(&self) -> &str {
        self.base_alias.as_deref().unwrap_or(self.table)
    }

    fn build_from_clause(&self) -> String {
        match &self.base_alias {
            Some(alias) => format!("{} AS {}", self.table, alias),
            None => self.table.to_string(),
        }
    }

    fn parse_ident_for_query(&self, column: &str) -> Result<Ident, String> {
        let allowed = if column.contains('.') {
            &[][..]
        } else {
            self.allowed_columns
        };
        Ident::parse(column, allowed)
    }

    pub fn with_allowed_columns(mut self, columns: &'static [&'static str]) -> Self {
        self.allowed_columns = columns;
        self
    }

    /// Tetapkan daftar kolom default dari `Model::select_clause` tanpa menandai sebagai custom select.
    pub fn with_default_select(mut self, columns: &str) -> Self {
        self.select = columns.to_string();
        self.select_is_custom = false;
        self
    }

    fn record_error(&mut self, msg: String) {
        if self.validation_error.is_none() {
            self.validation_error = Some(msg);
        }
    }

    fn check_valid(&self) -> Result<(), sqlx::Error> {
        if let Some(ref msg) = self.validation_error {
            return Err(sqlx::Error::Protocol(msg.clone()));
        }
        Ok(())
    }

    /// Eager load relasi.
    /// Contoh: `.with("posts")`
    pub fn with(mut self, relation: &str) -> Self {
        self.eager_with.push(relation.to_string());
        self
    }

    /// Tetapkan alias untuk tabel utama (contoh: `.from_as("u")`).
    #[allow(clippy::wrong_self_convention)]
    pub fn from_as(mut self, alias: &str) -> Self {
        let trimmed = alias.trim();
        if let Err(e) = validate_ident(trimmed, "alias") {
            self.record_error(e);
            return self;
        }
        self.base_alias = Some(trimmed.to_string());
        self
    }

    fn push_join_cmp(
        mut self,
        kind: JoinKind,
        table: &str,
        left: impl Into<Expr>,
        operator: &str,
        right: impl Into<Expr>,
    ) -> Self {
        let tref = match parse_table_ref(table) {
            Ok(t) => t,
            Err(e) => {
                self.record_error(e);
                return self;
            }
        };
        if let Err(e) = tref.validate_for_dialect(self.pool.kind) {
            self.record_error(e);
            return self;
        }
        let op = match Op::parse(operator) {
            Ok(op) => op,
            Err(e) => {
                self.record_error(e);
                return self;
            }
        };
        let left_expr = left.into();
        let right_expr = right.into();
        if let Err(e) = left_expr.validate(self.pool.kind, &[], false) {
            self.record_error(e);
            return self;
        }
        if let Err(e) = right_expr.validate(self.pool.kind, &[], false) {
            self.record_error(e);
            return self;
        }
        self.joins.push(JoinSpec {
            kind,
            table: tref.from_sql(),
            table_key: tref.table_ident.normalized_key(),
            alias_or_table: tref.alias_or_table_sql(),
            has_alias: tref.alias.is_some(),
            ons: vec![JoinOn {
                joiner: Joiner::And,
                kind: JoinOnKind::Cmp {
                    left: left_expr,
                    op,
                    rhs: OnRhs::Expr(right_expr),
                },
            }],
        });
        self
    }

    fn push_join_on_col(
        mut self,
        joiner: Joiner,
        left: impl Into<Expr>,
        operator: &str,
        right: impl Into<Expr>,
    ) -> Self {
        let op = match Op::parse(operator) {
            Ok(op) => op,
            Err(e) => {
                self.record_error(e);
                return self;
            }
        };
        let left_expr = left.into();
        let right_expr = right.into();
        if let Err(e) = left_expr.validate(self.pool.kind, &[], false) {
            self.record_error(e);
            return self;
        }
        if let Err(e) = right_expr.validate(self.pool.kind, &[], false) {
            self.record_error(e);
            return self;
        }
        let Some(last) = self.joins.last_mut() else {
            self.record_error("on()/or_on() dipanggil sebelum ada join()".to_string());
            return self;
        };
        if last.kind == JoinKind::Cross {
            self.record_error("CROSS JOIN tidak mendukung klausa ON".to_string());
            return self;
        }
        last.ons.push(JoinOn {
            joiner,
            kind: JoinOnKind::Cmp {
                left: left_expr,
                op,
                rhs: OnRhs::Expr(right_expr),
            },
        });
        self
    }

    /// Tambahkan INNER JOIN (`INNER JOIN <table> ON <left> = <right>`).
    /// Contoh: `.join("posts AS p", "p.user_id", "users.id")`
    pub fn join(self, table: &str, left: impl Into<Expr>, right: impl Into<Expr>) -> Self {
        self.push_join_cmp(JoinKind::Inner, table, left, "=", right)
    }

    /// Alias eksplisit untuk `join` (`INNER JOIN <table> ON <left> = <right>`).
    pub fn inner_join(self, table: &str, left: impl Into<Expr>, right: impl Into<Expr>) -> Self {
        self.push_join_cmp(JoinKind::Inner, table, left, "=", right)
    }

    /// Tambahkan LEFT JOIN (`LEFT JOIN <table> ON <left> = <right>`).
    pub fn left_join(self, table: &str, left: impl Into<Expr>, right: impl Into<Expr>) -> Self {
        self.push_join_cmp(JoinKind::Left, table, left, "=", right)
    }

    /// Tambahkan RIGHT JOIN (`RIGHT JOIN <table> ON <left> = <right>`).
    pub fn right_join(self, table: &str, left: impl Into<Expr>, right: impl Into<Expr>) -> Self {
        self.push_join_cmp(JoinKind::Right, table, left, "=", right)
    }

    /// Tambahkan CROSS JOIN tanpa klausa ON.
    pub fn cross_join(mut self, table: &str) -> Self {
        match parse_table_ref(table) {
            Ok(tref) => {
                if let Err(e) = tref.validate_for_dialect(self.pool.kind) {
                    self.record_error(e);
                    return self;
                }
                self.joins.push(JoinSpec {
                    kind: JoinKind::Cross,
                    table: tref.from_sql(),
                    table_key: tref.table_ident.normalized_key(),
                    alias_or_table: tref.alias_or_table_sql(),
                    has_alias: tref.alias.is_some(),
                    ons: Vec::new(),
                });
            }
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Tambahkan INNER JOIN dengan operator perbandingan kustom (`<`, `>=`, `!=`, dll.).
    pub fn join_op(
        self,
        table: &str,
        left: impl Into<Expr>,
        op: &str,
        right: impl Into<Expr>,
    ) -> Self {
        self.push_join_cmp(JoinKind::Inner, table, left, op, right)
    }

    /// Tambahkan kondisi `AND <left> <op> <right>` pada JOIN terakhir.
    pub fn on(self, left: impl Into<Expr>, op: &str, right: impl Into<Expr>) -> Self {
        self.push_join_on_col(Joiner::And, left, op, right)
    }

    /// Tambahkan kondisi `OR <left> <op> <right>` pada JOIN terakhir.
    pub fn or_on(self, left: impl Into<Expr>, op: &str, right: impl Into<Expr>) -> Self {
        self.push_join_on_col(Joiner::Or, left, op, right)
    }

    /// Escape hatch statis untuk kondisi JOIN kompleks (`&'static str` mencegah `format!`).
    pub fn on_raw(mut self, sql: &'static str, binds: impl IntoIterator<Item = Value>) -> Self {
        let Some(last) = self.joins.last_mut() else {
            self.record_error("on_raw() dipanggil sebelum ada join()".to_string());
            return self;
        };
        if last.kind == JoinKind::Cross {
            self.record_error("CROSS JOIN tidak mendukung klausa ON".to_string());
            return self;
        }
        last.ons.push(JoinOn {
            joiner: Joiner::And,
            kind: JoinOnKind::Raw {
                sql,
                binds: binds.into_iter().collect(),
            },
        });
        self
    }

    /// Tambahkan kondisi `AND <left> <op> <value>` dengan nilai bind pada JOIN terakhir.
    pub fn on_value<V: Into<Value>>(mut self, left: &str, operator: &str, value: V) -> Self {
        let left_ident = match Ident::parse(left, &[]) {
            Ok(id) => id,
            Err(e) => {
                self.record_error(e);
                return self;
            }
        };
        let op = match Op::parse(operator) {
            Ok(op) => op,
            Err(e) => {
                self.record_error(e);
                return self;
            }
        };
        let Some(last) = self.joins.last_mut() else {
            self.record_error("on_value() dipanggil sebelum ada join()".to_string());
            return self;
        };
        if last.kind == JoinKind::Cross {
            self.record_error("CROSS JOIN tidak mendukung klausa ON".to_string());
            return self;
        }
        last.ons.push(JoinOn {
            joiner: Joiner::And,
            kind: JoinOnKind::Cmp {
                left: Expr::Col(left_ident.inner().clone()),
                op,
                rhs: OnRhs::Val(value.into()),
            },
        });
        self
    }

    /// Tambahkan `AND <alias_atau_tabel_terakhir>.deleted_at IS NULL` pada JOIN terakhir.
    pub fn join_not_deleted(mut self) -> Self {
        let Some(last) = self.joins.last_mut() else {
            self.record_error("join_not_deleted() dipanggil sebelum ada join()".to_string());
            return self;
        };
        if last.kind == JoinKind::Cross {
            self.record_error("CROSS JOIN tidak mendukung join_not_deleted()".to_string());
            return self;
        }
        let col_str = format!("{}.deleted_at", last.alias_or_table);
        match Ident::parse(&col_str, &[]) {
            Ok(left) => last.ons.push(JoinOn {
                joiner: Joiner::And,
                kind: JoinOnKind::Cmp {
                    left: Expr::Col(left.inner().clone()),
                    op: Op::Eq,
                    rhs: OnRhs::IsNull(false),
                },
            }),
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Tambahkan kondisi WHERE berbasis `Expr` (`where_expr(trim("p.kode"), "=", val("A"))`).
    pub fn where_expr(self, left: impl Into<Expr>, operator: &str, right: impl Into<Expr>) -> Self {
        self.push_where_expr(Joiner::And, left, operator, right)
    }

    /// Tambahkan kondisi OR WHERE berbasis `Expr`.
    pub fn or_where_expr(
        self,
        left: impl Into<Expr>,
        operator: &str,
        right: impl Into<Expr>,
    ) -> Self {
        self.push_where_expr(Joiner::Or, left, operator, right)
    }

    fn push_where_expr(
        mut self,
        joiner: Joiner,
        left: impl Into<Expr>,
        operator: &str,
        right: impl Into<Expr>,
    ) -> Self {
        let op = match Op::parse(operator) {
            Ok(op) => op,
            Err(e) => {
                self.record_error(e);
                return self;
            }
        };
        let left_expr = left.into();
        let right_expr = right.into();
        if let Err(e) = left_expr.validate(self.pool.kind, &[], false) {
            self.record_error(e);
            return self;
        }
        if let Err(e) = right_expr.validate(self.pool.kind, &[], false) {
            self.record_error(e);
            return self;
        }
        self.conds
            .push((joiner, Cond::ExprCmp(left_expr, op, right_expr)));
        self
    }

    /// Tentukan kolom yang akan diambil.
    pub fn select(mut self, columns: &str) -> Self {
        self.select = columns.to_string();
        self.select_is_custom = true;
        self
    }

    /// Tambahkan ekspresi aman ke klausa SELECT (misal `string_agg(User::NAME, ",")`).
    pub fn select_expr(mut self, expr: crate::expr::Expr, alias: Option<&str>) -> Self {
        match expr.compile(self.pool.kind, &[], Some(self.base_ref()), true) {
            Ok((expr_sql, binds)) => {
                let item = if let Some(al) = alias {
                    match Ident::parse(al, &[]) {
                        Ok(id) => format!(
                            "{} AS {}",
                            expr_sql,
                            quote_simple_alias(&id, self.pool.kind)
                        ),
                        Err(_) => {
                            self.record_error(format!("Invalid SELECT alias identifier: '{}'", al));
                            return self;
                        }
                    }
                } else {
                    expr_sql
                };
                if !self.select_is_custom {
                    self.select = item;
                    self.select_is_custom = true;
                } else {
                    self.select.push_str(", ");
                    self.select.push_str(&item);
                }
                self.select_binds.extend(binds);
            }
            Err(msg) => self.record_error(msg),
        }
        self
    }

    /// Tambahkan klausa WHERE bertipe (compile-time checked, zero validation overhead).
    /// Contoh: `User::query(&pool).where_col(User::EMAIL.eq("a@b.id"))`
    pub fn where_col<V>(self, cond: crate::typed::Condition<T, V>) -> Self
    where
        V: Into<Value>,
    {
        self.push_where_col(Joiner::And, cond)
    }

    /// Tambahkan klausa OR WHERE bertipe (compile-time checked).
    pub fn or_where_col<V>(self, cond: crate::typed::Condition<T, V>) -> Self
    where
        V: Into<Value>,
    {
        self.push_where_col(Joiner::Or, cond)
    }

    fn push_where_col<V>(mut self, joiner: Joiner, cond: crate::typed::Condition<T, V>) -> Self
    where
        V: Into<Value>,
    {
        let Ok(ident) = Ident::parse(cond.column, &[]) else {
            self.record_error(format!("Invalid SQL column identifier: '{}'", cond.column));
            return self;
        };
        if let Some(ct) = cond.cast_type {
            if let Err(e) = crate::expr::SqlType::parse(ct) {
                self.record_error(e.to_string());
                return self;
            }
            match cond.value {
                Some(val) => {
                    let op = Op::parse(cond.op).unwrap_or(Op::Eq);
                    self.conds.push((
                        joiner,
                        Cond::ExprCmp(
                            crate::expr::cast(crate::expr::col(cond.column), ct),
                            op,
                            crate::expr::val(val),
                        ),
                    ));
                }
                None => {
                    let is_not_null = cond.op.eq_ignore_ascii_case("IS NOT NULL");
                    self.conds.push((joiner, Cond::Null(ident, is_not_null)));
                }
            }
            return self;
        }
        match cond.value {
            Some(val) => {
                let op = Op::parse(cond.op).unwrap_or(Op::Eq);
                self.conds.push((joiner, Cond::Cmp(ident, op, val.into())));
            }
            None => {
                let is_not_null = cond.op.eq_ignore_ascii_case("IS NOT NULL");
                self.conds.push((joiner, Cond::Null(ident, is_not_null)));
            }
        }
        self
    }

    /// Tambahkan ORDER BY bertipe (compile-time checked, mendukung multi-kolom).
    /// Contoh: `User::query(&pool).order_col(User::ID.desc())`
    pub fn order_col(mut self, order: crate::typed::Order<T>) -> Self {
        self.order_bys
            .push(format!("{} {}", order.column, order.dir));
        self
    }

    fn push_cmp<V: Into<Value>>(
        mut self,
        joiner: Joiner,
        column: &str,
        operator: &str,
        value: V,
    ) -> Self {
        let ident = match self.parse_ident_for_query(column) {
            Ok(id) => id,
            Err(e) => {
                self.record_error(e);
                return self;
            }
        };
        let op = match Op::parse(operator) {
            Ok(op) => op,
            Err(e) => {
                self.record_error(e);
                return self;
            }
        };
        self.conds
            .push((joiner, Cond::Cmp(ident, op, value.into())));
        self
    }

    /// Tambahkan klausa WHERE.
    /// Contoh: `.filter("email", "=", "user@example.com")`
    pub fn filter<V: Into<Value>>(self, column: &str, operator: &str, value: V) -> Self {
        self.push_cmp(Joiner::And, column, operator, value)
    }

    /// Shortcut WHERE column = value
    pub fn where_eq<V: Into<Value>>(self, column: &str, value: V) -> Self {
        self.filter(column, "=", value)
    }

    /// Dynamically add a equality condition with owned String or &str column and value
    pub fn where_eq_str(self, column: &str, value: &str) -> Self {
        self.filter(column, "=", value)
    }

    /// Shortcut WHERE column != value
    pub fn where_ne<V: Into<Value>>(self, column: &str, value: V) -> Self {
        self.filter(column, "!=", value)
    }

    /// Shortcut WHERE column LIKE value
    pub fn where_like<V: Into<Value>>(self, column: &str, value: V) -> Self {
        self.filter(column, "LIKE", value)
    }

    /// Shortcut WHERE column IS NULL
    pub fn where_null(mut self, column: &str) -> Self {
        match self.parse_ident_for_query(column) {
            Ok(ident) => self.conds.push((Joiner::And, Cond::Null(ident, false))),
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Shortcut WHERE column IS NOT NULL
    pub fn where_not_null(mut self, column: &str) -> Self {
        match self.parse_ident_for_query(column) {
            Ok(ident) => self.conds.push((Joiner::And, Cond::Null(ident, true))),
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Tambahkan klausa OR WHERE.
    pub fn or_filter<V: Into<Value>>(self, column: &str, operator: &str, value: V) -> Self {
        self.push_cmp(Joiner::Or, column, operator, value)
    }

    /// Tambahkan klausa WHERE IN.
    pub fn where_in<V: Into<Value>>(mut self, column: &str, values: Vec<V>) -> Self {
        match self.parse_ident_for_query(column) {
            Ok(ident) => {
                let vals = values.into_iter().map(Into::into).collect();
                self.conds.push((Joiner::And, Cond::In(ident, vals, false)));
            }
            Err(e) => self.record_error(e),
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
    pub fn where_between<V1: Into<Value>, V2: Into<Value>>(
        mut self,
        column: &str,
        min: V1,
        max: V2,
    ) -> Self {
        match self.parse_ident_for_query(column) {
            Ok(ident) => self.conds.push((
                Joiner::And,
                Cond::Between(ident, min.into(), max.into(), false),
            )),
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Tambahkan klausa WHERE NOT IN.
    pub fn where_not_in<V: Into<Value>>(mut self, column: &str, values: Vec<V>) -> Self {
        match self.parse_ident_for_query(column) {
            Ok(ident) => {
                let vals = values.into_iter().map(Into::into).collect();
                self.conds.push((Joiner::And, Cond::In(ident, vals, true)));
            }
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Shortcut OR WHERE.
    pub fn or_where<V: Into<Value>>(self, column: &str, operator: &str, value: V) -> Self {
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

    /// Tambahkan HAVING (mendukung kolom biasa maupun ekspresi agregat seperti `COUNT(*)`, `SUM(views)`).
    pub fn having<V: Into<Value>>(mut self, column: &str, operator: &str, value: V) -> Self {
        let expr = match validate_having_expr(column, self.allowed_columns) {
            Ok(expr) => expr,
            Err(e) => {
                self.record_error(e);
                return self;
            }
        };
        let op = match Op::parse(operator) {
            Ok(op) => op,
            Err(e) => {
                self.record_error(e);
                return self;
            }
        };
        self.having_conds.push((expr, op, value.into()));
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
        if !sub.conds.is_empty() {
            self.conds.push((Joiner::And, Cond::Group(sub.conds)));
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
        if !sub.conds.is_empty() {
            self.conds.push((Joiner::Or, Cond::Group(sub.conds)));
        }
        self
    }

    /// Tambahkan klausa `WHERE EXISTS` untuk relasi (`where_has`).
    /// Contoh: `query.where_has("posts", "user_id", "id")`
    pub fn where_has(mut self, relation_table: &str, foreign_key: &str, local_key: &str) -> Self {
        if let Err(e) = validate_ident(relation_table, "relation_table")
            .and_then(|_| validate_ident(foreign_key, "foreign_key"))
            .and_then(|_| validate_column_name(local_key, self.allowed_columns))
        {
            self.record_error(e);
            return self;
        }
        let sql = format!(
            "SELECT 1 FROM {} WHERE {}.{} = {}.{}",
            relation_table, relation_table, foreign_key, self.table, local_key
        );
        self.conds.push((
            Joiner::And,
            Cond::Exists(
                Box::new(SubQuery {
                    sql,
                    binds: Vec::new(),
                }),
                false,
            ),
        ));
        self
    }

    /// Varian `where_has` yang juga memfilter `relation_table.deleted_at IS NULL`.
    pub fn where_has_active(
        mut self,
        relation_table: &str,
        foreign_key: &str,
        local_key: &str,
    ) -> Self {
        if let Err(e) = validate_ident(relation_table, "relation_table")
            .and_then(|_| validate_ident(foreign_key, "foreign_key"))
            .and_then(|_| validate_column_name(local_key, self.allowed_columns))
        {
            self.record_error(e);
            return self;
        }
        let sql = format!(
            "SELECT 1 FROM {} WHERE {}.{} = {}.{} AND {}.deleted_at IS NULL",
            relation_table, relation_table, foreign_key, self.table, local_key, relation_table
        );
        self.conds.push((
            Joiner::And,
            Cond::Exists(
                Box::new(SubQuery {
                    sql,
                    binds: Vec::new(),
                }),
                false,
            ),
        ));
        self
    }

    /// Tambahkan klausa `WHERE NOT EXISTS` untuk relasi (`where_doesnt_have`).
    /// Contoh: `query.where_doesnt_have("posts", "user_id", "id")`
    pub fn where_doesnt_have(
        mut self,
        relation_table: &str,
        foreign_key: &str,
        local_key: &str,
    ) -> Self {
        if let Err(e) = validate_ident(relation_table, "relation_table")
            .and_then(|_| validate_ident(foreign_key, "foreign_key"))
            .and_then(|_| validate_column_name(local_key, self.allowed_columns))
        {
            self.record_error(e);
            return self;
        }
        let sql = format!(
            "SELECT 1 FROM {} WHERE {}.{} = {}.{}",
            relation_table, relation_table, foreign_key, self.table, local_key
        );
        self.conds.push((
            Joiner::And,
            Cond::Exists(
                Box::new(SubQuery {
                    sql,
                    binds: Vec::new(),
                }),
                true,
            ),
        ));
        self
    }

    /// Varian `where_doesnt_have` yang memfilter `relation_table.deleted_at IS NULL`.
    pub fn where_doesnt_have_active(
        mut self,
        relation_table: &str,
        foreign_key: &str,
        local_key: &str,
    ) -> Self {
        if let Err(e) = validate_ident(relation_table, "relation_table")
            .and_then(|_| validate_ident(foreign_key, "foreign_key"))
            .and_then(|_| validate_column_name(local_key, self.allowed_columns))
        {
            self.record_error(e);
            return self;
        }
        let sql = format!(
            "SELECT 1 FROM {} WHERE {}.{} = {}.{} AND {}.deleted_at IS NULL",
            relation_table, relation_table, foreign_key, self.table, local_key, relation_table
        );
        self.conds.push((
            Joiner::And,
            Cond::Exists(
                Box::new(SubQuery {
                    sql,
                    binds: Vec::new(),
                }),
                true,
            ),
        ));
        self
    }

    /// Sertakan baris yang telah di-soft-delete dalam query (`with_trashed`).
    /// Aktifkan mode soft deletes pada query ini
    pub fn soft_deletes(mut self) -> Self {
        self.has_soft_deletes = true;
        self
    }

    /// Sertakan baris yang telah di-soft-delete dalam query (`with_trashed`).
    pub fn with_trashed(mut self) -> Self {
        self.has_soft_deletes = true;
        self.with_trashed = true;
        self
    }

    /// Ambil HANYA baris yang telah di-soft-delete (`only_trashed`).
    pub fn only_trashed(mut self) -> Self {
        self.has_soft_deletes = true;
        self.only_trashed = true;
        self
    }

    /// Terapkan filter query secara kondisional jika kondisi bernilai `true` (`when`).
    pub fn when<F>(self, condition: bool, callback: F) -> Self
    where
        F: FnOnce(Self) -> Self,
    {
        if condition { callback(self) } else { self }
    }

    /// Terapkan filter query secara kondisional jika kondisi bernilai `false` (`unless`).
    pub fn unless<F>(self, condition: bool, callback: F) -> Self
    where
        F: FnOnce(Self) -> Self,
    {
        if !condition { callback(self) } else { self }
    }

    /// Tentukan kolom `SELECT` kustom atau ekspresi SQL mentah (`select_raw`).
    pub fn select_raw(mut self, raw_sql: &str) -> Self {
        self.select = raw_sql.to_string();
        self.select_is_custom = true;
        self
    }

    /// Tambahkan klausa `WHERE` mentah (`where_raw`).
    ///
    /// # Keamanan
    /// Jangan pernah memasukkan input pengguna langsung ke `raw_sql`!
    /// Gunakan [`Self::where_raw_bind`] untuk klausa mentah yang membutuhkan parameter.
    pub fn where_raw(mut self, raw_sql: &str) -> Self {
        self.conds
            .push((Joiner::And, Cond::Raw(raw_sql.to_string(), Vec::new())));
        self
    }

    /// Tambahkan klausa WHERE mentah dengan 1 parameter binding aman (`?`),
    /// mencegah SQL Injection dibanding menyisipkan nilai langsung ke string SQL.
    pub fn where_raw_bind<V: Into<Value>>(mut self, raw_sql: &str, value: V) -> Self {
        self.conds.push((
            Joiner::And,
            Cond::Raw(raw_sql.to_string(), vec![value.into()]),
        ));
        self
    }

    /// Shortcut OR WHERE column = value
    pub fn or_where_eq<V: Into<Value>>(self, column: &str, value: V) -> Self {
        self.or_filter(column, "=", value)
    }

    /// Shortcut WHERE column > value
    pub fn where_gt<V: Into<Value>>(self, column: &str, value: V) -> Self {
        self.push_cmp(Joiner::And, column, ">", value)
    }

    /// Shortcut OR WHERE column > value
    pub fn or_where_gt<V: Into<Value>>(self, column: &str, value: V) -> Self {
        self.push_cmp(Joiner::Or, column, ">", value)
    }

    /// Shortcut WHERE column >= value
    pub fn where_gte<V: Into<Value>>(self, column: &str, value: V) -> Self {
        self.push_cmp(Joiner::And, column, ">=", value)
    }

    /// Shortcut OR WHERE column >= value
    pub fn or_where_gte<V: Into<Value>>(self, column: &str, value: V) -> Self {
        self.push_cmp(Joiner::Or, column, ">=", value)
    }

    /// Shortcut WHERE column < value
    pub fn where_lt<V: Into<Value>>(self, column: &str, value: V) -> Self {
        self.push_cmp(Joiner::And, column, "<", value)
    }

    /// Shortcut OR WHERE column < value
    pub fn or_where_lt<V: Into<Value>>(self, column: &str, value: V) -> Self {
        self.push_cmp(Joiner::Or, column, "<", value)
    }

    /// Shortcut WHERE column <= value
    pub fn where_lte<V: Into<Value>>(self, column: &str, value: V) -> Self {
        self.push_cmp(Joiner::And, column, "<=", value)
    }

    /// Shortcut OR WHERE column <= value
    pub fn or_where_lte<V: Into<Value>>(self, column: &str, value: V) -> Self {
        self.push_cmp(Joiner::Or, column, "<=", value)
    }

    /// Shortcut WHERE column != value
    pub fn where_not<V: Into<Value>>(self, column: &str, value: V) -> Self {
        self.push_cmp(Joiner::And, column, "!=", value)
    }

    /// Shortcut OR WHERE column != value
    pub fn or_where_not<V: Into<Value>>(self, column: &str, value: V) -> Self {
        self.push_cmp(Joiner::Or, column, "!=", value)
    }

    fn push_where_column(
        mut self,
        joiner: Joiner,
        left: &str,
        operator: &str,
        right: &str,
    ) -> Self {
        let left_ident = match self.parse_ident_for_query(left) {
            Ok(id) => id,
            Err(e) => {
                self.record_error(e);
                return self;
            }
        };
        let op = match Op::parse(operator) {
            Ok(op) => op,
            Err(e) => {
                self.record_error(e);
                return self;
            }
        };
        let right_ident = match self.parse_ident_for_query(right) {
            Ok(id) => id,
            Err(e) => {
                self.record_error(e);
                return self;
            }
        };
        self.conds
            .push((joiner, Cond::Column(left_ident, op, right_ident)));
        self
    }

    /// Bandingkan dua kolom: `WHERE left <op> right`.
    pub fn where_column(self, left: &str, operator: &str, right: &str) -> Self {
        self.push_where_column(Joiner::And, left, operator, right)
    }

    /// Bandingkan dua kolom dengan `OR`: `OR left <op> right`.
    pub fn or_where_column(self, left: &str, operator: &str, right: &str) -> Self {
        self.push_where_column(Joiner::Or, left, operator, right)
    }

    /// Shortcut OR WHERE column IS NULL
    pub fn or_where_null(mut self, column: &str) -> Self {
        match self.parse_ident_for_query(column) {
            Ok(ident) => self.conds.push((Joiner::Or, Cond::Null(ident, false))),
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Shortcut OR WHERE column IS NOT NULL
    pub fn or_where_not_null(mut self, column: &str) -> Self {
        match self.parse_ident_for_query(column) {
            Ok(ident) => self.conds.push((Joiner::Or, Cond::Null(ident, true))),
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Shortcut OR WHERE IN
    pub fn or_where_in<V: Into<Value>>(mut self, column: &str, values: Vec<V>) -> Self {
        match self.parse_ident_for_query(column) {
            Ok(ident) => {
                let vals = values.into_iter().map(Into::into).collect();
                self.conds.push((Joiner::Or, Cond::In(ident, vals, false)));
            }
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Shortcut OR WHERE BETWEEN
    pub fn or_where_between<V1: Into<Value>, V2: Into<Value>>(
        mut self,
        column: &str,
        min: V1,
        max: V2,
    ) -> Self {
        match self.parse_ident_for_query(column) {
            Ok(ident) => self.conds.push((
                Joiner::Or,
                Cond::Between(ident, min.into(), max.into(), false),
            )),
            Err(e) => self.record_error(e),
        }
        self
    }

    fn push_like_escaped(mut self, joiner: Joiner, column: &str, pattern: String) -> Self {
        match self.parse_ident_for_query(column) {
            Ok(ident) => self
                .conds
                .push((joiner, Cond::LikeEscaped(ident, false, pattern))),
            Err(e) => self.record_error(e),
        }
        self
    }

    /// `WHERE column LIKE '%escaped%' ESCAPE '\'`
    pub fn contains(self, column: &str, needle: &str) -> Self {
        let pat = format!("%{}%", escape_like(needle));
        self.push_like_escaped(Joiner::And, column, pat)
    }

    /// `OR column LIKE '%escaped%' ESCAPE '\'`
    pub fn or_contains(self, column: &str, needle: &str) -> Self {
        let pat = format!("%{}%", escape_like(needle));
        self.push_like_escaped(Joiner::Or, column, pat)
    }

    /// `WHERE column LIKE 'escaped%' ESCAPE '\'`
    pub fn starts_with(self, column: &str, prefix: &str) -> Self {
        let pat = format!("{}%", escape_like(prefix));
        self.push_like_escaped(Joiner::And, column, pat)
    }

    /// `OR column LIKE 'escaped%' ESCAPE '\'`
    pub fn or_starts_with(self, column: &str, prefix: &str) -> Self {
        let pat = format!("{}%", escape_like(prefix));
        self.push_like_escaped(Joiner::Or, column, pat)
    }

    /// `WHERE column LIKE '%escaped' ESCAPE '\'`
    pub fn ends_with(self, column: &str, suffix: &str) -> Self {
        let pat = format!("%{}", escape_like(suffix));
        self.push_like_escaped(Joiner::And, column, pat)
    }

    /// `OR column LIKE '%escaped' ESCAPE '\'`
    pub fn or_ends_with(self, column: &str, suffix: &str) -> Self {
        let pat = format!("%{}", escape_like(suffix));
        self.push_like_escaped(Joiner::Or, column, pat)
    }

    fn push_search(mut self, joiner: Joiner, columns: &[&str], term: &str) -> Self {
        if columns.is_empty() || term.is_empty() {
            return self;
        }
        let pattern = format!("%{}%", escape_like(term));
        let mut group = Vec::with_capacity(columns.len());
        for col in columns {
            match self.parse_ident_for_query(col) {
                Ok(ident) => {
                    group.push((Joiner::Or, Cond::LikeEscaped(ident, false, pattern.clone())))
                }
                Err(e) => {
                    self.record_error(e);
                    return self;
                }
            }
        }
        self.conds.push((joiner, Cond::Group(group)));
        self
    }

    /// Pencarian teks di beberapa kolom sekaligus: `AND (col1 LIKE ? OR col2 LIKE ?)`.
    pub fn search(self, columns: &[&str], term: &str) -> Self {
        self.push_search(Joiner::And, columns, term)
    }

    /// Pencarian teks di beberapa kolom dengan `OR`: `OR (col1 LIKE ? OR col2 LIKE ?)`.
    pub fn or_search(self, columns: &[&str], term: &str) -> Self {
        self.push_search(Joiner::Or, columns, term)
    }

    /// Tambahkan klausa WHERE column NOT BETWEEN min AND max.
    pub fn where_not_between<V1: Into<Value>, V2: Into<Value>>(
        mut self,
        column: &str,
        min: V1,
        max: V2,
    ) -> Self {
        match self.parse_ident_for_query(column) {
            Ok(ident) => self.conds.push((
                Joiner::And,
                Cond::Between(ident, min.into(), max.into(), true),
            )),
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Tambahkan klausa WHERE DATE(column) = date (menerima `&str` maupun `chrono::NaiveDate`).
    pub fn where_date(mut self, column: &str, date: impl std::fmt::Display) -> Self {
        match self.parse_ident_for_query(column) {
            Ok(ident) => self.conds.push((
                Joiner::And,
                Cond::DateEq(ident, Value::Text(date.to_string())),
            )),
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Tambahkan klausa OR DATE(column) = date.
    pub fn or_where_date(mut self, column: &str, date: impl std::fmt::Display) -> Self {
        match self.parse_ident_for_query(column) {
            Ok(ident) => self.conds.push((
                Joiner::Or,
                Cond::DateEq(ident, Value::Text(date.to_string())),
            )),
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Filter tanggal inklusif mulai dari `date` (`col >= 'YYYY-MM-DD 00:00:00'`, SARGable / index-friendly).
    pub fn where_date_gte(mut self, column: &str, date: impl std::fmt::Display) -> Self {
        let bound = match crate::cond::date_start_bound(&date.to_string()) {
            Ok(b) => b,
            Err(e) => {
                self.record_error(e);
                return self;
            }
        };
        match self.parse_ident_for_query(column) {
            Ok(ident) => self.conds.push((
                Joiner::And,
                Cond::Cmp(ident, crate::cond::Op::Gte, Value::Text(bound)),
            )),
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Filter tanggal inklusif sampai akhir hari `date` menggunakan *half-open interval*
    /// (`col < 'next_day 00:00:00'`, SARGable / aman untuk `DATE` & `DATETIME` / `DATETIME2`).
    pub fn where_date_lte(mut self, column: &str, date: impl std::fmt::Display) -> Self {
        let bound = match crate::cond::date_next_day_bound(&date.to_string()) {
            Ok(b) => b,
            Err(e) => {
                self.record_error(e);
                return self;
            }
        };
        match self.parse_ident_for_query(column) {
            Ok(ident) => self.conds.push((
                Joiner::And,
                Cond::Cmp(ident, crate::cond::Op::Lt, Value::Text(bound)),
            )),
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Filter rentang tanggal inklusif `[start, end]` menggunakan *half-open interval*
    /// (`col >= 'start 00:00:00' AND col < 'end_next_day 00:00:00'`).
    pub fn where_date_between(
        mut self,
        column: &str,
        start: impl std::fmt::Display,
        end: impl std::fmt::Display,
    ) -> Self {
        let start_bound = match crate::cond::date_start_bound(&start.to_string()) {
            Ok(b) => b,
            Err(e) => {
                self.record_error(e);
                return self;
            }
        };
        let end_bound = match crate::cond::date_next_day_bound(&end.to_string()) {
            Ok(b) => b,
            Err(e) => {
                self.record_error(e);
                return self;
            }
        };
        match self.parse_ident_for_query(column) {
            Ok(ident) => {
                self.conds.push((
                    Joiner::And,
                    Cond::Cmp(ident.clone(), crate::cond::Op::Gte, Value::Text(start_bound)),
                ));
                self.conds.push((
                    Joiner::And,
                    Cond::Cmp(ident, crate::cond::Op::Lt, Value::Text(end_bound)),
                ));
            }
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Pencarian `LIKE` lintas banyak kolom dalam satu grup `OR`: `(col_a LIKE ? OR col_b LIKE ?)`.
    /// No-op aman jika `columns` kosong.
    pub fn where_any_like<V: Into<Value>>(mut self, columns: &[&str], pattern: V) -> Self {
        if columns.is_empty() {
            return self;
        }
        let val = pattern.into();
        let mut group = Vec::with_capacity(columns.len());
        for (idx, col) in columns.iter().enumerate() {
            match self.parse_ident_for_query(col) {
                Ok(ident) => {
                    let joiner = if idx == 0 { Joiner::And } else { Joiner::Or };
                    group.push((joiner, Cond::Cmp(ident, crate::cond::Op::Like, val.clone())));
                }
                Err(e) => {
                    self.record_error(e);
                    return self;
                }
            }
        }
        self.conds.push((Joiner::And, Cond::Group(group)));
        self
    }

    /// Filter berdasarkan tahun dari kolom tanggal (per dialek).
    pub fn where_year(mut self, column: &str, year: i32) -> Self {
        match self.parse_ident_for_query(column) {
            Ok(ident) => self.conds.push((Joiner::And, Cond::YearEq(ident, year))),
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Filter OR berdasarkan tahun dari kolom tanggal.
    pub fn or_where_year(mut self, column: &str, year: i32) -> Self {
        match self.parse_ident_for_query(column) {
            Ok(ident) => self.conds.push((Joiner::Or, Cond::YearEq(ident, year))),
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Filter berdasarkan bulan (1..=12) dari kolom tanggal (per dialek).
    pub fn where_month(mut self, column: &str, month: u32) -> Self {
        match self.parse_ident_for_query(column) {
            Ok(ident) => self.conds.push((Joiner::And, Cond::MonthEq(ident, month))),
            Err(e) => self.record_error(e),
        }
        self
    }

    /// Filter OR berdasarkan bulan (1..=12) dari kolom tanggal.
    pub fn or_where_month(mut self, column: &str, month: u32) -> Self {
        match self.parse_ident_for_query(column) {
            Ok(ident) => self.conds.push((Joiner::Or, Cond::MonthEq(ident, month))),
            Err(e) => self.record_error(e),
        }
        self
    }

    fn push_exists_subquery<S>(
        mut self,
        joiner: Joiner,
        sub: QueryBuilder<'_, S>,
        negated: bool,
    ) -> Self
    where
        S: crate::model::ModelAnyRowCompat + Send + Unpin + serde::de::DeserializeOwned,
    {
        if let Some(err) = sub.validation_error {
            self.record_error(err);
            return self;
        }
        let compiled = sub.compile_select();
        self.conds.push((
            joiner,
            Cond::Exists(
                Box::new(SubQuery {
                    sql: compiled.sql,
                    binds: compiled.binds,
                }),
                negated,
            ),
        ));
        self
    }

    /// `WHERE EXISTS (<subquery>)`
    pub fn where_exists<S>(self, sub: QueryBuilder<'_, S>) -> Self
    where
        S: crate::model::ModelAnyRowCompat + Send + Unpin + serde::de::DeserializeOwned,
    {
        self.push_exists_subquery(Joiner::And, sub, false)
    }

    /// `OR EXISTS (<subquery>)`
    pub fn or_where_exists<S>(self, sub: QueryBuilder<'_, S>) -> Self
    where
        S: crate::model::ModelAnyRowCompat + Send + Unpin + serde::de::DeserializeOwned,
    {
        self.push_exists_subquery(Joiner::Or, sub, false)
    }

    /// `WHERE NOT EXISTS (<subquery>)`
    pub fn where_not_exists<S>(self, sub: QueryBuilder<'_, S>) -> Self
    where
        S: crate::model::ModelAnyRowCompat + Send + Unpin + serde::de::DeserializeOwned,
    {
        self.push_exists_subquery(Joiner::And, sub, true)
    }

    /// `OR NOT EXISTS (<subquery>)`
    pub fn or_where_not_exists<S>(self, sub: QueryBuilder<'_, S>) -> Self
    where
        S: crate::model::ModelAnyRowCompat + Send + Unpin + serde::de::DeserializeOwned,
    {
        self.push_exists_subquery(Joiner::Or, sub, true)
    }

    fn push_in_subquery<S>(
        mut self,
        joiner: Joiner,
        column: &str,
        sub: QueryBuilder<'_, S>,
        negated: bool,
    ) -> Self
    where
        S: crate::model::ModelAnyRowCompat + Send + Unpin + serde::de::DeserializeOwned,
    {
        let ident = match self.parse_ident_for_query(column) {
            Ok(id) => id,
            Err(e) => {
                self.record_error(e);
                return self;
            }
        };
        if let Some(err) = sub.validation_error {
            self.record_error(err);
            return self;
        }
        let compiled = sub.compile_select();
        self.conds.push((
            joiner,
            Cond::InSubquery(
                ident,
                Box::new(SubQuery {
                    sql: compiled.sql,
                    binds: compiled.binds,
                }),
                negated,
            ),
        ));
        self
    }

    /// `WHERE column IN (<subquery>)`
    pub fn where_in_query<S>(self, column: &str, sub: QueryBuilder<'_, S>) -> Self
    where
        S: crate::model::ModelAnyRowCompat + Send + Unpin + serde::de::DeserializeOwned,
    {
        self.push_in_subquery(Joiner::And, column, sub, false)
    }

    /// `OR column IN (<subquery>)`
    pub fn or_where_in_query<S>(self, column: &str, sub: QueryBuilder<'_, S>) -> Self
    where
        S: crate::model::ModelAnyRowCompat + Send + Unpin + serde::de::DeserializeOwned,
    {
        self.push_in_subquery(Joiner::Or, column, sub, false)
    }

    /// `WHERE column NOT IN (<subquery>)`
    pub fn where_not_in_query<S>(self, column: &str, sub: QueryBuilder<'_, S>) -> Self
    where
        S: crate::model::ModelAnyRowCompat + Send + Unpin + serde::de::DeserializeOwned,
    {
        self.push_in_subquery(Joiner::And, column, sub, true)
    }

    /// `WHERE EXISTS` relasi dengan filter tambahan pada tabel relasi.
    pub fn where_has_where<F>(
        mut self,
        relation_table: &str,
        foreign_key: &str,
        local_key: &str,
        callback: F,
    ) -> Self
    where
        F: FnOnce(RelationFilter) -> RelationFilter,
    {
        if let Err(e) = validate_ident(relation_table, "relation_table")
            .and_then(|_| validate_ident(foreign_key, "foreign_key"))
            .and_then(|_| validate_column_name(local_key, self.allowed_columns))
        {
            self.record_error(e);
            return self;
        }
        let rf = callback(RelationFilter::new());
        if let Some(err) = rf.validation_error {
            self.record_error(err);
            return self;
        }
        let compiled =
            compile_conditions_with_base(&rf.conds, None, Some(relation_table), self.pool.kind);
        let mut sql = format!(
            "SELECT 1 FROM {} WHERE {}.{} = {}.{}",
            relation_table,
            relation_table,
            foreign_key,
            self.base_ref(),
            local_key
        );
        if !compiled.sql.is_empty() {
            sql.push_str(" AND (");
            sql.push_str(&compiled.sql);
            sql.push(')');
        }
        self.conds.push((
            Joiner::And,
            Cond::Exists(
                Box::new(SubQuery {
                    sql,
                    binds: compiled.binds,
                }),
                false,
            ),
        ));
        self
    }

    fn push_has_count(
        mut self,
        joiner: Joiner,
        relation_table: &str,
        foreign_key: &str,
        local_key: &str,
        operator: &str,
        count: i64,
    ) -> Self {
        if let Err(e) = validate_ident(relation_table, "relation_table")
            .and_then(|_| validate_ident(foreign_key, "foreign_key"))
            .and_then(|_| validate_column_name(local_key, self.allowed_columns))
        {
            self.record_error(e);
            return self;
        }
        let op = match Op::parse(operator) {
            Ok(op) => op,
            Err(e) => {
                self.record_error(e);
                return self;
            }
        };
        let sql = format!(
            "SELECT COUNT(*) FROM {} WHERE {}.{} = {}.{}",
            relation_table,
            relation_table,
            foreign_key,
            self.base_ref(),
            local_key
        );
        self.conds.push((
            joiner,
            Cond::SubqueryCmp(
                Box::new(SubQuery {
                    sql,
                    binds: Vec::new(),
                }),
                op,
                Value::Int(count),
            ),
        ));
        self
    }

    /// Filter berdasarkan jumlah record relasi: `(SELECT COUNT(*) FROM rel WHERE ...) <op> n`.
    pub fn has_count(
        self,
        relation_table: &str,
        foreign_key: &str,
        local_key: &str,
        operator: &str,
        count: i64,
    ) -> Self {
        self.push_has_count(
            Joiner::And,
            relation_table,
            foreign_key,
            local_key,
            operator,
            count,
        )
    }

    /// Versi `OR` dari `has_count`.
    pub fn or_has_count(
        self,
        relation_table: &str,
        foreign_key: &str,
        local_key: &str,
        operator: &str,
        count: i64,
    ) -> Self {
        self.push_has_count(
            Joiner::Or,
            relation_table,
            foreign_key,
            local_key,
            operator,
            count,
        )
    }

    /// Terapkan filter secara kondisional jika `opt` adalah `Some(v)`.
    pub fn when_some<V, F>(self, opt: Option<V>, callback: F) -> Self
    where
        F: FnOnce(Self, V) -> Self,
    {
        match opt {
            Some(v) => callback(self, v),
            None => self,
        }
    }

    /// Terapkan scope function pada `QueryBuilder` (contoh: `.scope(User::aktif)`).
    pub fn scope<F>(self, callback: F) -> Self
    where
        F: FnOnce(Self) -> Self,
    {
        callback(self)
    }

    /// Shortcut `ORDER BY column DESC`.
    pub fn order_by_desc(self, column: &str) -> Self {
        self.order_by(column, "DESC")
    }

    /// Shortcut `ORDER BY column DESC` untuk kolom tertentu.
    pub fn latest_by(self, column: &str) -> Self {
        self.order_by(column, "DESC")
    }

    /// Shortcut `ORDER BY column ASC` untuk kolom tertentu.
    pub fn oldest_by(self, column: &str) -> Self {
        self.order_by(column, "ASC")
    }

    /// Urutkan hasil secara acak sesuai dialek (`RANDOM()`, `RAND()`, `NEWID()`).
    pub fn in_random_order(mut self) -> Self {
        let expr = match self.pool.kind {
            DatabaseKind::Sqlite | DatabaseKind::Postgres => "RANDOM()",
            DatabaseKind::MySql => "RAND()",
            DatabaseKind::Mssql => "NEWID()",
        };
        self.order_bys.push(expr.to_string());
        self
    }

    /// Validasi pengurutan dari input pengguna menggunakan whitelist kolom yang diizinkan.
    pub fn sort_by(mut self, column: &str, direction: &str, whitelist: &[&str]) -> Self {
        if !whitelist.contains(&column) {
            self.record_error(format!(
                "Kolom sort '{}' tidak ada dalam whitelist {:?}",
                column, whitelist
            ));
            return self;
        }
        self.order_by(column, direction)
    }

    /// Tambahkan locking baris untuk UPDATE (`FOR UPDATE SKIP LOCKED` di Postgres/MySQL, `WITH (UPDLOCK, READPAST)` di MSSQL).
    pub fn lock_for_update(mut self) -> Self {
        self.lock_for_update = true;
        self
    }

    /// Batasi jumlah baris menggunakan `SELECT TOP (n)` pada MSSQL (atau `LIMIT n` pada dialek lain).
    pub fn top(mut self, n: usize) -> Self {
        self.top = Some(n);
        self
    }

    /// Tambahkan T-SQL table hint yang diizinkan (`NOLOCK`, `READPAST`, `UPDLOCK`, `ROWLOCK`, `HOLDLOCK`, `NOWAIT`).
    pub fn table_hint(mut self, hint: &'static str) -> Self {
        let upper = hint.trim();
        let allowed = [
            "NOLOCK", "READPAST", "UPDLOCK", "ROWLOCK", "HOLDLOCK", "NOWAIT",
        ];
        if let Some(canon) = allowed.iter().find(|h| h.eq_ignore_ascii_case(upper)) {
            if !self.table_hints.contains(canon) {
                self.table_hints.push(*canon);
            }
        } else {
            self.record_error(format!("Table hint tidak diizinkan: '{}'", hint));
        }
        self
    }

    /// Tambahkan Common Table Expression (`WITH alias AS (...)`) sebelum SELECT utama.
    pub fn with_cte<U>(mut self, alias: &str, subquery: QueryBuilder<'_, U>) -> Self
    where
        U: crate::model::ModelAnyRowCompat + Send + Unpin + serde::de::DeserializeOwned,
    {
        if let Err(e) = subquery.check_valid() {
            self.record_error(e.to_string());
            return self;
        }
        let Ok(ident) = Ident::parse(alias, &[]) else {
            self.record_error(format!("Invalid CTE alias identifier: '{}'", alias));
            return self;
        };
        let compiled = subquery.compile_select();
        let quoted = quote_simple_alias(&ident, self.pool.kind);
        self.ctes.push((quoted, compiled.sql, compiled.binds));
        self
    }

    /// Tambahkan `OUTER APPLY (subquery) AS alias` (MSSQL) atau `LEFT JOIN LATERAL` (dialek lain).
    pub fn outer_apply_sub<U>(self, subquery: QueryBuilder<'_, U>, alias: &str) -> Self
    where
        U: crate::model::ModelAnyRowCompat + Send + Unpin + serde::de::DeserializeOwned,
    {
        self.push_apply_sub(true, subquery, alias)
    }

    /// Tambahkan `CROSS APPLY (subquery) AS alias` (MSSQL) atau `CROSS JOIN LATERAL` (dialek lain).
    pub fn cross_apply_sub<U>(self, subquery: QueryBuilder<'_, U>, alias: &str) -> Self
    where
        U: crate::model::ModelAnyRowCompat + Send + Unpin + serde::de::DeserializeOwned,
    {
        self.push_apply_sub(false, subquery, alias)
    }

    fn push_apply_sub<U>(
        mut self,
        is_outer: bool,
        subquery: QueryBuilder<'_, U>,
        alias: &str,
    ) -> Self
    where
        U: crate::model::ModelAnyRowCompat + Send + Unpin + serde::de::DeserializeOwned,
    {
        if let Err(e) = subquery.check_valid() {
            self.record_error(e.to_string());
            return self;
        }
        let Ok(ident) = Ident::parse(alias, &[]) else {
            self.record_error(format!("Invalid APPLY alias identifier: '{}'", alias));
            return self;
        };
        let compiled = subquery.compile_select();
        let quoted = quote_simple_alias(&ident, self.pool.kind);
        self.applies
            .push((is_outer, quoted, compiled.sql, compiled.binds));
        self
    }

    fn reject_join_mutation(&self, op_name: &str) -> Result<(), sqlx::Error> {
        if !self.joins.is_empty() {
            return Err(sqlx::Error::Protocol(format!(
                "{} dengan JOIN tidak didukung; gunakan subquery where_in sebagai gantinya",
                op_name
            )));
        }
        Ok(())
    }

    /// Tambahkan nilai suatu kolom secara atomik di database (`increment`).
    pub async fn increment(self, column: &str, amount: i64) -> Result<u64, sqlx::Error> {
        self.check_valid()?;
        self.reject_join_mutation("increment")?;
        validate_column_name(column, self.allowed_columns).map_err(sqlx::Error::Protocol)?;
        let compiled = self.compile_where(true);
        let where_clause = if compiled.sql.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", compiled.sql)
        };
        let sql = format!(
            "UPDATE {} SET {} = {} + ?{}",
            self.table, column, column, where_clause
        );
        let sql = self.pool.prepare_sql(&sql);
        let mut all_binds = Vec::with_capacity(1 + compiled.binds.len());
        all_binds.push(Value::Int(amount));
        all_binds.extend(compiled.binds);
        exec_native(self.pool, &sql, &all_binds).await
    }

    /// Kurangkan nilai suatu kolom secara atomik di database (`decrement`).
    pub async fn decrement(self, column: &str, amount: i64) -> Result<u64, sqlx::Error> {
        self.check_valid()?;
        self.reject_join_mutation("decrement")?;
        validate_column_name(column, self.allowed_columns).map_err(sqlx::Error::Protocol)?;
        let compiled = self.compile_where(true);
        let where_clause = if compiled.sql.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", compiled.sql)
        };
        let sql = format!(
            "UPDATE {} SET {} = {} - ?{}",
            self.table, column, column, where_clause
        );
        let sql = self.pool.prepare_sql(&sql);
        let mut all_binds = Vec::with_capacity(1 + compiled.binds.len());
        all_binds.push(Value::Int(amount));
        all_binds.extend(compiled.binds);
        exec_native(self.pool, &sql, &all_binds).await
    }

    /// Pulihkan record yang terhapus (`restore`).
    pub async fn restore(self) -> Result<u64, sqlx::Error> {
        self.check_valid()?;
        self.reject_join_mutation("restore")?;
        let compiled = compile_conditions(&self.conds, Some(("", true)), self.pool.kind);
        let where_clause = if compiled.sql.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", compiled.sql)
        };
        let sql = format!(
            "UPDATE {} SET deleted_at = NULL{}",
            self.table, where_clause
        );
        let prepared_sql = self.pool.prepare_sql(&sql);
        exec_native(self.pool, &prepared_sql, &compiled.binds).await
    }

    /// Ambil satu kolom tertentu sebagai `Vec<String>` (`pluck`).
    pub async fn pluck_strings(mut self, column: &str) -> Result<Vec<String>, sqlx::Error> {
        self.check_valid()?;
        validate_column_name(column, self.allowed_columns).map_err(sqlx::Error::Protocol)?;
        let col = if !self.joins.is_empty() && !column.contains('.') {
            format!("{}.{}", self.base_ref(), column)
        } else {
            column.to_string()
        };
        self.select = format!("CAST({} AS {})", col, self.text_sql_type());
        self.select_is_custom = true;
        let compiled = self.compile_select();
        let rows: Vec<Option<String>> =
            fetch_all_scalars_native(self.pool, &compiled.sql, &compiled.binds).await?;
        Ok(rows.into_iter().flatten().collect())
    }

    /// Debugging: Mengambil string SQL yang dihasilkan.
    pub fn to_sql(&self) -> String {
        self.compile_select().sql
    }

    /// Debugging: Mengambil SQL final dan daftar nilai bind secara sejajar.
    pub fn to_sql_with_bindings(&self) -> (String, Vec<Value>) {
        let compiled = self.compile_select();
        (compiled.sql, compiled.binds)
    }

    /// Ambil semua record yang cocok.
    pub async fn get(mut self) -> Result<Vec<T>, sqlx::Error>
    where
        T: crate::model::Model,
    {
        self.check_valid()?;
        if !self.select_is_custom && self.select == "*" && self.joins.is_empty() {
            let cols = T::select_clause(self.pool.kind);
            if cols != "*" {
                self.select = cols.to_string();
            }
        }
        let compiled = self.compile_select();
        if self.pool.kind == crate::connection::DatabaseKind::Mssql {
            let mut items =
                crate::mssql_adapter::query_models::<T>(self.pool, &compiled.sql).await?;
            for relation in self.eager_with {
                T::eager_load(&relation, &mut items, self.pool).await?;
            }
            return Ok(items);
        }

        let mut items = fetch_models_native::<T>(self.pool, &compiled.sql, &compiled.binds).await?;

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
        if !self.select_is_custom && self.select == "*" && self.joins.is_empty() {
            let cols = T::select_clause(self.pool.kind);
            if cols != "*" {
                self.select = cols.to_string();
            }
        }
        self.limit = Some(1);
        let compiled = self.compile_select();

        if self.pool.kind == crate::connection::DatabaseKind::Mssql {
            #[allow(deprecated)]
            return crate::mssql_adapter::query_first::<T>(self.pool, &compiled.sql).await;
        }

        fetch_optional_model_native::<T>(self.pool, &compiled.sql, &compiled.binds).await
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
            validate_column_name(&pair.0, allowed_columns).map_err(sqlx::Error::Protocol)?;
        }

        if pairs.is_empty() {
            return Err(sqlx::Error::Decode(
                "No fields provided for first_or_create".into(),
            ));
        }

        let pk = insert_pairs_get_id(pool, table, &pairs).await?;
        T::find(pool, pk).await
    }

    /// Cari record berdasarkan kriteria query. Jika ditemukan, perbarui dengan data yang diberikan.
    /// Jika tidak ditemukan, buat record baru dengan data tersebut (`update_or_create`).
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
            validate_column_name(&pair.0, allowed_columns).map_err(sqlx::Error::Protocol)?;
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
            let pk = insert_pairs_get_id(pool, table, &pairs).await?;
            T::find(pool, pk).await
        }
    }

    /// Memproses data dalam potongan batch secara bertahap (`chunk`).
    /// Sangat ramah memori (RAM-efficient) saat memproses data berjumlah besar.
    pub async fn chunk<F, Fut>(self, chunk_size: usize, mut callback: F) -> Result<(), sqlx::Error>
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
            q.base_alias = self.base_alias.clone();
            q.validation_error = self.validation_error.clone();
            q.select = self.select.clone();
            q.order_bys = if self.order_bys.is_empty() {
                vec!["id ASC".to_string()]
            } else {
                self.order_bys.clone()
            };
            q.group_bys = self.group_bys.clone();
            q.having_conds = self.having_conds.clone();
            q.joins = self.joins.clone();
            q.has_soft_deletes = self.has_soft_deletes;
            q.with_trashed = self.with_trashed;
            q.only_trashed = self.only_trashed;
            q.limit = Some(chunk_size);
            q.offset = Some(offset);
            q.conds = self.conds.clone();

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
        self.reject_join_mutation("update")?;
        let pairs: Vec<(String, String)> = data
            .into_iter()
            .map(|(k, v)| (k.as_ref().to_string(), v.to_string()))
            .collect();

        if pairs.is_empty() {
            return Ok(0);
        }
        for pair in &pairs {
            validate_column_name(&pair.0, self.allowed_columns).map_err(sqlx::Error::Protocol)?;
        }

        let set_clause = pairs
            .iter()
            .map(|p| format!("{} = ?", p.0))
            .collect::<Vec<_>>()
            .join(", ");

        let compiled_where = self.compile_where(true);
        let where_sql = if compiled_where.sql.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", compiled_where.sql)
        };
        let sql = format!("UPDATE {} SET {}{}", self.table, set_clause, where_sql);

        let prepared_sql = self.pool.prepare_sql(&sql);
        let mut all_binds: Vec<Value> = pairs.into_iter().map(|p| Value::Text(p.1)).collect();
        all_binds.extend(compiled_where.binds);

        exec_native(self.pool, &prepared_sql, &all_binds).await
    }

    /// Ambil record pertama yang cocok, atau return Error jika tidak ditemukan.
    pub async fn first_or_fail(self) -> Result<T, sqlx::Error>
    where
        T: crate::model::Model,
    {
        self.first().await?.ok_or(sqlx::Error::RowNotFound)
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
        self.select_is_custom = true;
        self.limit = None;
        self.offset = None;
        self.order_bys.clear();
        let compiled = self.compile_select();
        fetch_scalar_native::<i64>(self.pool, &compiled.sql, &compiled.binds).await
    }

    /// Hitung jumlah baris unik berdasarkan kolom tertentu (`COUNT(DISTINCT col)`).
    pub async fn count_distinct(mut self, column: &str) -> Result<i64, sqlx::Error> {
        self.check_valid()?;
        validate_column_name(column, self.allowed_columns).map_err(sqlx::Error::Protocol)?;
        let col = if !self.joins.is_empty() && !column.contains('.') {
            format!("{}.{}", self.base_ref(), column)
        } else {
            column.to_string()
        };
        self.select = format!("COUNT(DISTINCT {})", col);
        self.select_is_custom = true;
        self.limit = None;
        self.offset = None;
        self.order_bys.clear();
        let compiled = self.compile_select();
        fetch_scalar_native::<i64>(self.pool, &compiled.sql, &compiled.binds).await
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

        let mut count_binds = Vec::new();
        let joins_clause = if self.joins.is_empty() {
            String::new()
        } else {
            let compiled_joins = build_joins(&self.joins, self.pool.kind);
            count_binds.extend(compiled_joins.binds);
            format!(" {}", compiled_joins.sql)
        };
        let compiled_where = self.compile_where(true);
        count_binds.extend(compiled_where.binds);
        let where_clause = if compiled_where.sql.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", compiled_where.sql)
        };
        let count_expr = if self.joins.is_empty() {
            "COUNT(*)".to_string()
        } else {
            format!("COUNT(DISTINCT {}.id)", self.base_ref())
        };
        let count_sql = format!(
            "SELECT {} FROM {}{}{}",
            count_expr,
            self.build_from_clause(),
            joins_clause,
            where_clause
        );
        let count_sql = self.pool.prepare_sql(&count_sql);

        let total: i64 = fetch_scalar_native::<i64>(self.pool, &count_sql, &count_binds).await?;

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

    /// Soft delete (jika model punya `deleted_at`) atau hard delete semua record yang cocok dengan kriteria query.
    pub async fn delete(self) -> Result<u64, sqlx::Error> {
        self.check_valid()?;
        self.reject_join_mutation("delete")?;
        let compiled = self.compile_where(true);
        let where_clause = if compiled.sql.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", compiled.sql)
        };
        let sql = if self.has_soft_deletes {
            format!(
                "UPDATE {} SET deleted_at = CURRENT_TIMESTAMP{}",
                self.table, where_clause
            )
        } else {
            format!("DELETE FROM {}{}", self.table, where_clause)
        };
        let sql = self.pool.prepare_sql(&sql);
        exec_native(self.pool, &sql, &compiled.binds).await
    }

    /// Hard delete (permanen) semua record yang cocok dengan kriteria query.
    pub async fn force_delete(self) -> Result<u64, sqlx::Error> {
        self.check_valid()?;
        self.reject_join_mutation("force_delete")?;
        let compiled = self.compile_where(false);
        let where_clause = if compiled.sql.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", compiled.sql)
        };
        let sql = format!("DELETE FROM {}{}", self.table, where_clause);
        let sql = self.pool.prepare_sql(&sql);
        exec_native(self.pool, &sql, &compiled.binds).await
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

    /// Hitung statistik status publikasi (`total`, `published`, `draft`, `scheduled`) dalam 1 query.
    ///
    /// Setiap `SUM(...)` dibungkus `COALESCE(..., 0)` agar tabel kosong tidak menghasilkan `NULL`.
    /// Otomatis menyertakan predikat soft-delete (`deleted_at IS NULL`) bila `T::HAS_SOFT_DELETES`.
    pub async fn agg_counts(
        &self,
        date_col: &str,
        cutoff: &str,
    ) -> Result<PublishStats, sqlx::Error> {
        self.check_valid()?;
        let col_ident = crate::ident::Ident::parse_with_allowed(date_col, self.allowed_columns)
            .map_err(sqlx::Error::Protocol)?;
        let col_sql = col_ident.to_sql();

        let mut all_binds: Vec<Value> = vec![
            Value::Text(cutoff.to_string()),
            Value::Text(cutoff.to_string()),
        ];

        let joins_clause = if self.joins.is_empty() {
            String::new()
        } else {
            let compiled_joins = build_joins(&self.joins, self.pool.kind);
            all_binds.extend(compiled_joins.binds);
            format!(" {}", compiled_joins.sql)
        };

        let compiled_where = self.compile_where(true);
        all_binds.extend(compiled_where.binds);
        let where_clause = if compiled_where.sql.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", compiled_where.sql)
        };

        let sql = format!(
            "SELECT \
                COUNT(*) AS total, \
                COALESCE(SUM(CASE WHEN {col} IS NOT NULL AND {col} <= ? THEN 1 ELSE 0 END), 0) AS published, \
                COALESCE(SUM(CASE WHEN {col} IS NULL THEN 1 ELSE 0 END), 0) AS draft, \
                COALESCE(SUM(CASE WHEN {col} IS NOT NULL AND {col} > ? THEN 1 ELSE 0 END), 0) AS scheduled \
             FROM {from}{joins}{where_clause}",
            col = col_sql,
            from = self.build_from_clause(),
            joins = joins_clause,
            where_clause = where_clause,
        );
        let prepared = self.pool.prepare_sql(&sql);
        let native_binds: Vec<crate::native::NativeBind<'_>> = all_binds
            .iter()
            .map(|v| match v {
                Value::Null => crate::native::NativeBind::Null,
                Value::Bool(b) => crate::native::NativeBind::Bool(*b),
                Value::Int(i) => crate::native::NativeBind::I64(*i),
                Value::UInt(u) => crate::native::NativeBind::U64(*u),
                Value::Float(f) => crate::native::NativeBind::F64(*f),
                Value::Text(s) => crate::native::NativeBind::Str(s.as_str()),
                Value::Bytes(b) => crate::native::NativeBind::Bytes(b.as_slice()),
                Value::Date(d) => crate::native::NativeBind::Date(*d),
                Value::DateTime(dt) => crate::native::NativeBind::DateTime(*dt),
                Value::Decimal(dec) => crate::native::NativeBind::Decimal(*dec),
                Value::Uuid(u) => crate::native::NativeBind::Uuid(*u),
            })
            .collect();

        let rows = crate::facade::execute_raw_rows(self.pool, &prepared, &native_binds).await?;
        let Some(row) = rows.first() else {
            return Ok(PublishStats::default());
        };
        Ok(PublishStats {
            total: row.int("total")?,
            published: row.int("published")?,
            draft: row.int("draft")?,
            scheduled: row.int("scheduled")?,
        })
    }

    #[inline]
    fn text_sql_type(&self) -> &'static str {
        match self.pool.kind {
            crate::connection::DatabaseKind::Sqlite | crate::connection::DatabaseKind::Postgres => {
                "TEXT"
            }
            crate::connection::DatabaseKind::MySql => "CHAR",
            crate::connection::DatabaseKind::Mssql => "VARCHAR(MAX)",
        }
    }

    #[inline]
    fn float64_sql_type(&self) -> &'static str {
        match self.pool.kind {
            crate::connection::DatabaseKind::Sqlite => "REAL",
            crate::connection::DatabaseKind::MySql => "DOUBLE",
            crate::connection::DatabaseKind::Postgres | crate::connection::DatabaseKind::Mssql => {
                "DOUBLE PRECISION"
            }
        }
    }

    /// Hitung SUM dari sebuah kolom.
    pub async fn sum(mut self, column: &str) -> Result<f64, sqlx::Error> {
        self.check_valid()?;
        validate_column_name(column, self.allowed_columns).map_err(sqlx::Error::Protocol)?;
        self.select = format!(
            "CAST(COALESCE(SUM({}), 0) AS {})",
            column,
            self.float64_sql_type()
        );
        self.select_is_custom = true;
        let compiled = self.compile_select();
        fetch_scalar_native::<f64>(self.pool, &compiled.sql, &compiled.binds).await
    }

    /// Hitung AVG dari sebuah kolom.
    pub async fn avg(mut self, column: &str) -> Result<f64, sqlx::Error> {
        self.check_valid()?;
        validate_column_name(column, self.allowed_columns).map_err(sqlx::Error::Protocol)?;
        self.select = format!(
            "CAST(COALESCE(AVG({}), 0) AS {})",
            column,
            self.float64_sql_type()
        );
        self.select_is_custom = true;
        let compiled = self.compile_select();
        fetch_scalar_native::<f64>(self.pool, &compiled.sql, &compiled.binds).await
    }

    /// Cari MIN dari sebuah kolom.
    pub async fn min(mut self, column: &str) -> Result<Option<f64>, sqlx::Error> {
        self.check_valid()?;
        validate_column_name(column, self.allowed_columns).map_err(sqlx::Error::Protocol)?;
        self.select = format!("CAST(MIN({}) AS {})", column, self.float64_sql_type());
        self.select_is_custom = true;
        let compiled = self.compile_select();
        let val: Option<Option<f64>> =
            fetch_optional_scalar_native(self.pool, &compiled.sql, &compiled.binds).await?;
        Ok(val.flatten())
    }

    /// Cari MAX dari sebuah kolom.
    pub async fn max(mut self, column: &str) -> Result<Option<f64>, sqlx::Error> {
        self.check_valid()?;
        validate_column_name(column, self.allowed_columns).map_err(sqlx::Error::Protocol)?;
        self.select = format!("CAST(MAX({}) AS {})", column, self.float64_sql_type());
        self.select_is_custom = true;
        let compiled = self.compile_select();
        let val: Option<Option<f64>> =
            fetch_optional_scalar_native(self.pool, &compiled.sql, &compiled.binds).await?;
        Ok(val.flatten())
    }

    /// Ambil tepat satu baris. Error `RowNotFound` jika 0 baris, `Protocol` jika > 1 baris.
    pub async fn sole(mut self) -> Result<T, sqlx::Error>
    where
        T: crate::model::Model,
    {
        self.check_valid()?;
        self.limit = Some(2);
        let mut items = self.get().await?;
        match items.len() {
            0 => Err(sqlx::Error::RowNotFound),
            1 => Ok(items.remove(0)),
            _ => Err(sqlx::Error::Protocol(
                "sole() mengharapkan tepat 1 baris, tetapi ditemukan lebih dari 1 baris"
                    .to_string(),
            )),
        }
    }

    /// Ambil satu nilai string dari baris pertama pada kolom tertentu (`None` jika tidak ada atau `NULL`).
    pub async fn value_string(mut self, column: &str) -> Result<Option<String>, sqlx::Error> {
        self.check_valid()?;
        validate_column_name(column, self.allowed_columns).map_err(sqlx::Error::Protocol)?;
        let col = if !self.joins.is_empty() && !column.contains('.') {
            format!("{}.{}", self.base_ref(), column)
        } else {
            column.to_string()
        };
        self.select = format!("CAST({} AS {})", col, self.text_sql_type());
        self.select_is_custom = true;
        self.limit = Some(1);
        let compiled = self.compile_select();
        let row: Option<Option<String>> =
            fetch_optional_scalar_native(self.pool, &compiled.sql, &compiled.binds).await?;
        Ok(row.flatten())
    }

    /// Ambil satu nilai `i64` dari baris pertama pada kolom tertentu (`None` jika tidak ada atau `NULL`).
    pub async fn value_int(mut self, column: &str) -> Result<Option<i64>, sqlx::Error> {
        self.check_valid()?;
        validate_column_name(column, self.allowed_columns).map_err(sqlx::Error::Protocol)?;
        let col = if !self.joins.is_empty() && !column.contains('.') {
            format!("{}.{}", self.base_ref(), column)
        } else {
            column.to_string()
        };
        self.select = col;
        self.select_is_custom = true;
        self.limit = Some(1);
        let compiled = self.compile_select();
        let row: Option<Option<i64>> =
            fetch_optional_scalar_native(self.pool, &compiled.sql, &compiled.binds).await?;
        Ok(row.flatten())
    }

    /// Ambil satu nilai `f64` dari baris pertama pada kolom tertentu (`None` jika tidak ada atau `NULL`).
    pub async fn value_float(mut self, column: &str) -> Result<Option<f64>, sqlx::Error> {
        self.check_valid()?;
        validate_column_name(column, self.allowed_columns).map_err(sqlx::Error::Protocol)?;
        let col = if !self.joins.is_empty() && !column.contains('.') {
            format!("{}.{}", self.base_ref(), column)
        } else {
            column.to_string()
        };
        self.select = format!("CAST({} AS {})", col, self.float64_sql_type());
        self.select_is_custom = true;
        self.limit = Some(1);
        let compiled = self.compile_select();
        let row: Option<Option<f64>> =
            fetch_optional_scalar_native(self.pool, &compiled.sql, &compiled.binds).await?;
        Ok(row.flatten())
    }

    /// Ambil satu kolom bertipe `i64` sebagai `Vec<i64>` (`pluck_i64`).
    pub async fn pluck_int(mut self, column: &str) -> Result<Vec<i64>, sqlx::Error> {
        self.check_valid()?;
        validate_column_name(column, self.allowed_columns).map_err(sqlx::Error::Protocol)?;
        let col = if !self.joins.is_empty() && !column.contains('.') {
            format!("{}.{}", self.base_ref(), column)
        } else {
            column.to_string()
        };
        self.select = col;
        self.select_is_custom = true;
        let compiled = self.compile_select();
        let rows: Vec<Option<i64>> =
            fetch_all_scalars_native(self.pool, &compiled.sql, &compiled.binds).await?;
        Ok(rows.into_iter().flatten().collect())
    }

    /// Hitung SUM sebagai `i64`.
    pub async fn sum_i64(mut self, column: &str) -> Result<i64, sqlx::Error> {
        self.check_valid()?;
        validate_column_name(column, self.allowed_columns).map_err(sqlx::Error::Protocol)?;
        self.select = format!("COALESCE(SUM({}), 0)", column);
        self.select_is_custom = true;
        let compiled = self.compile_select();
        fetch_scalar_native::<i64>(self.pool, &compiled.sql, &compiled.binds).await
    }

    /// Hitung SUM sebagai `Decimal` (presisi tinggi, tanpa kehilangan desimal).
    pub async fn sum_decimal(mut self, column: &str) -> Result<Decimal, sqlx::Error> {
        self.check_valid()?;
        validate_column_name(column, self.allowed_columns).map_err(sqlx::Error::Protocol)?;
        self.select = format!(
            "CAST(COALESCE(SUM({}), 0) AS {})",
            column,
            self.text_sql_type()
        );
        self.select_is_custom = true;
        let compiled = self.compile_select();
        let val = fetch_scalar_native::<String>(self.pool, &compiled.sql, &compiled.binds).await?;
        Decimal::from_str(val.trim()).map_err(|e| {
            sqlx::Error::Decode(format!("Gagal parse sum_decimal '{}': {}", val, e).into())
        })
    }

    /// Keyset / Cursor pagination berbasis kolom integer (mis. `"id"`), jauh lebih cepat dari `OFFSET` untuk tabel besar.
    pub async fn cursor_paginate(
        mut self,
        cursor_col: &str,
        after_id: Option<i64>,
        per_page: usize,
    ) -> Result<CursorPaginator<T>, sqlx::Error>
    where
        T: crate::model::Model + Serialize,
    {
        self.check_valid()?;
        validate_column_name(cursor_col, self.allowed_columns).map_err(sqlx::Error::Protocol)?;
        let per_page = per_page.max(1);
        if let Some(after) = after_id {
            self = self.where_gt(cursor_col, after);
        }
        self = self.order_by(cursor_col, "ASC").limit(per_page + 1);
        let mut items = self.get().await?;
        let has_more = items.len() > per_page;
        if has_more {
            items.truncate(per_page);
        }
        let col_key = cursor_col.rsplit('.').next().unwrap_or(cursor_col);
        let next_cursor = if has_more {
            items.last().and_then(|item| {
                serde_json::to_value(item)
                    .ok()
                    .and_then(|v| v.get(col_key).and_then(|c| c.as_i64()))
            })
        } else {
            None
        };
        Ok(CursorPaginator {
            items,
            next_cursor,
            per_page,
            has_more,
        })
    }

    /// Proses data per potongan berbasis keyset (`WHERE pk > last_id ORDER BY pk ASC`), aman dari offset drift.
    pub async fn chunk_by_id<F, Fut>(
        self,
        chunk_size: usize,
        pk: &str,
        mut callback: F,
    ) -> Result<(), sqlx::Error>
    where
        T: crate::model::Model + Serialize,
        F: FnMut(Vec<T>) -> Fut,
        Fut: std::future::Future<Output = Result<(), sqlx::Error>>,
    {
        self.check_valid()?;
        validate_column_name(pk, self.allowed_columns).map_err(sqlx::Error::Protocol)?;
        let chunk_size = chunk_size.max(1);
        let col_key = pk.rsplit('.').next().unwrap_or(pk);
        let mut last_id: Option<i64> = None;

        loop {
            let mut q = Self::new(self.pool, self.table).with_allowed_columns(self.allowed_columns);
            q.base_alias = self.base_alias.clone();
            q.select = self.select.clone();
            q.select_is_custom = self.select_is_custom;
            q.conds = self.conds.clone();
            q.joins = self.joins.clone();
            q.group_bys = self.group_bys.clone();
            q.having_conds = self.having_conds.clone();
            q.has_soft_deletes = self.has_soft_deletes;
            q.with_trashed = self.with_trashed;
            q.only_trashed = self.only_trashed;
            if let Some(id) = last_id {
                q = q.where_gt(pk, id);
            }
            q = q.order_by(pk, "ASC").limit(chunk_size);
            let items = q.get().await?;
            if items.is_empty() {
                break;
            }
            let next_last = items.last().and_then(|item| {
                serde_json::to_value(item)
                    .ok()
                    .and_then(|v| v.get(col_key).and_then(|c| c.as_i64()))
            });
            let count = items.len();
            callback(items).await?;
            if count < chunk_size || next_last.is_none() || next_last == last_id {
                break;
            }
            last_id = next_last;
        }
        Ok(())
    }

    /// Satu fungsi kompilasi WHERE untuk semua operasi (`get`, `first`, `count`, `paginate`, `update`, `delete`, `force_delete`, `increment`, `decrement`, `chunk`, agregat).
    fn compile_where(&self, include_soft_deletes: bool) -> Compiled {
        let qualify = if self.joins.is_empty() {
            None
        } else {
            Some(self.base_ref())
        };
        let soft_delete = if !include_soft_deletes || !self.has_soft_deletes {
            None
        } else if self.only_trashed {
            Some((qualify.unwrap_or(""), true))
        } else if self.with_trashed {
            None
        } else {
            Some((qualify.unwrap_or(""), false))
        };
        compile_conditions_with_base(&self.conds, soft_delete, qualify, self.pool.kind)
    }

    /// Kompilasi query SELECT lengkap beserta bind values dalam satu pass (`join_binds` -> `where_binds` -> `having_binds`).
    fn compile_select(&self) -> Compiled {
        let has_joins = !self.joins.is_empty();
        let base_ref = self.base_ref();
        let select_clause = if has_joins && !self.select_is_custom {
            if self.select == "*" {
                format!("{}.*", base_ref)
            } else {
                qualify_model_select_clause(&self.select, base_ref)
            }
        } else {
            self.select.clone()
        };

        let mut sql = String::new();
        let mut binds = Vec::new();

        if !self.ctes.is_empty() {
            let mut cte_parts = Vec::with_capacity(self.ctes.len());
            for (alias, sub_sql, sub_binds) in &self.ctes {
                cte_parts.push(format!("{} AS ({})", alias, sub_sql));
                binds.extend(sub_binds.clone());
            }
            sql.push_str(&format!("WITH {} ", cte_parts.join(", ")));
        }

        let use_mssql_top = self.pool.kind == crate::connection::DatabaseKind::Mssql
            && self.top.is_some()
            && self.offset.is_none()
            && self.limit.is_none();

        if use_mssql_top {
            sql.push_str(&format!(
                "SELECT TOP ({}) {} FROM {}",
                self.top.unwrap_or(0),
                select_clause,
                self.build_from_clause()
            ));
        } else {
            sql.push_str(&format!(
                "SELECT {} FROM {}",
                select_clause,
                self.build_from_clause()
            ));
        }
        binds.extend(self.select_binds.clone());

        if self.pool.kind == crate::connection::DatabaseKind::Mssql {
            let mut hints: Vec<&'static str> = self.table_hints.clone();
            if self.lock_for_update {
                for h in ["UPDLOCK", "READPAST"] {
                    if !hints.contains(&h) {
                        hints.push(h);
                    }
                }
            }
            if !hints.is_empty() {
                sql.push_str(&format!(" WITH ({})", hints.join(", ")));
            }
        }

        if has_joins {
            let compiled_joins = build_joins(&self.joins, self.pool.kind);
            sql.push(' ');
            sql.push_str(&compiled_joins.sql);
            binds.extend(compiled_joins.binds);
        }

        for (is_outer, alias, sub_sql, sub_binds) in &self.applies {
            if self.pool.kind == crate::connection::DatabaseKind::Mssql {
                let kw = if *is_outer {
                    "OUTER APPLY"
                } else {
                    "CROSS APPLY"
                };
                sql.push_str(&format!(" {} ({}) AS {}", kw, sub_sql, alias));
            } else if *is_outer {
                sql.push_str(&format!(
                    " LEFT JOIN LATERAL ({}) AS {} ON TRUE",
                    sub_sql, alias
                ));
            } else {
                sql.push_str(&format!(" CROSS JOIN LATERAL ({}) AS {}", sub_sql, alias));
            }
            binds.extend(sub_binds.clone());
        }

        let compiled_where = self.compile_where(true);
        binds.extend(compiled_where.binds);
        if !compiled_where.sql.is_empty() {
            sql.push_str(" WHERE ");
            sql.push_str(&compiled_where.sql);
        }

        if !self.group_bys.is_empty() {
            let groups: Vec<String> = self
                .group_bys
                .iter()
                .map(|g| {
                    if has_joins && !g.contains('.') {
                        format!("{}.{}", base_ref, g)
                    } else {
                        g.clone()
                    }
                })
                .collect();
            sql.push_str(&format!(" GROUP BY {}", groups.join(", ")));
        }

        if !self.having_conds.is_empty() {
            sql.push_str(" HAVING ");
            for (i, (expr, op, val)) in self.having_conds.iter().enumerate() {
                if i > 0 {
                    sql.push_str(" AND ");
                }
                sql.push_str(&format!(
                    "{} {} {}",
                    expr,
                    op.as_sql(),
                    val.placeholder(self.pool.kind)
                ));
                if !matches!(val, Value::Null) {
                    binds.push(val.clone());
                }
            }
        }

        if !self.order_bys.is_empty() {
            let orders: Vec<String> = self
                .order_bys
                .iter()
                .map(|ord| {
                    if has_joins {
                        if let Some((col, dir)) = ord.split_once(' ') {
                            if !col.contains('.') {
                                return format!("{}.{} {}", base_ref, col, dir);
                            }
                        }
                    }
                    ord.clone()
                })
                .collect();
            sql.push_str(&format!(" ORDER BY {}", orders.join(", ")));
        }

        let effective_limit = self.limit.or(self.top);
        if self.pool.kind == crate::connection::DatabaseKind::Mssql {
            if !use_mssql_top && (effective_limit.is_some() || self.offset.is_some()) {
                if self.order_bys.is_empty() {
                    sql.push_str(" ORDER BY (SELECT NULL)");
                }
                let offset = self.offset.unwrap_or(0);
                sql.push_str(&format!(" OFFSET {} ROWS", offset));
                if let Some(limit) = effective_limit {
                    sql.push_str(&format!(" FETCH NEXT {} ROWS ONLY", limit));
                }
            }
        } else {
            if let Some(limit) = effective_limit {
                sql.push_str(&format!(" LIMIT {}", limit));
            }

            if let Some(offset) = self.offset {
                sql.push_str(&format!(" OFFSET {}", offset));
            }
        }

        if self.lock_for_update
            && matches!(
                self.pool.kind,
                crate::connection::DatabaseKind::Postgres | crate::connection::DatabaseKind::MySql
            )
        {
            sql.push_str(" FOR UPDATE SKIP LOCKED");
        }

        Compiled {
            sql: self.pool.prepare_sql(&sql),
            binds,
        }
    }
}

fn quote_simple_alias(ident: &Ident, kind: crate::connection::DatabaseKind) -> String {
    match kind {
        crate::connection::DatabaseKind::Mssql => format!("[{}]", ident.as_str()),
        crate::connection::DatabaseKind::MySql => format!("`{}`", ident.as_str()),
        crate::connection::DatabaseKind::Postgres | crate::connection::DatabaseKind::Sqlite => {
            format!("\"{}\"", ident.as_str())
        }
    }
}

/// Validasi ekspresi HAVING: kolom biasa atau fungsi agregat aman (`COUNT(*)`, `COUNT(col)`, `SUM(col)`, `AVG(col)`, `MIN(col)`, `MAX(col)`).
fn validate_having_expr(expr: &str, allowed: &[&str]) -> Result<String, String> {
    let trimmed = expr.trim();
    if let Some(open_idx) = trimmed.find('(') {
        if trimmed.ends_with(')') {
            let func = trimmed[..open_idx].trim().to_ascii_uppercase();
            let inner = trimmed[open_idx + 1..trimmed.len() - 1].trim();
            if matches!(func.as_str(), "COUNT" | "SUM" | "AVG" | "MIN" | "MAX") {
                if inner == "*" && func == "COUNT" {
                    return Ok("COUNT(*)".to_string());
                }
                validate_column_name(inner, allowed)?;
                return Ok(format!("{}({})", func, inner));
            }
        }
    }
    validate_column_name(trimmed, allowed)?;
    Ok(trimmed.to_string())
}

fn qualify_model_select_clause(clause: &str, base_ref: &str) -> String {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (idx, ch) in clause.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(clause[start..idx].trim());
                start = idx + 1;
            }
            _ => {}
        }
    }
    parts.push(clause[start..].trim());

    parts
        .into_iter()
        .filter(|p| !p.is_empty())
        .map(|item| {
            if let Some(rest) = item.strip_prefix("CAST(") {
                format!("CAST({}.{}", base_ref, rest)
            } else if let Some(rest) = item.strip_prefix("CONVERT(NVARCHAR(MAX), ") {
                format!("CONVERT(NVARCHAR(MAX), {}.{}", base_ref, rest)
            } else {
                format!("{}.{}", base_ref, item)
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

async fn insert_pairs_get_id(
    pool: &DatabasePool,
    table: &str,
    pairs: &[(String, String)],
) -> Result<i64, sqlx::Error> {
    let keys: Vec<String> = pairs.iter().map(|p| p.0.clone()).collect();
    let placeholders = vec!["?"; keys.len()].join(", ");
    let binds: Vec<crate::native::NativeBind<'_>> = pairs
        .iter()
        .map(|p| crate::native::NativeBind::Str(p.1.as_str()))
        .collect();
    let supports_returning = matches!(pool.kind, DatabaseKind::Postgres | DatabaseKind::Sqlite);
    if supports_returning {
        let sql = format!(
            "INSERT INTO {} ({}) VALUES ({}) RETURNING id",
            table,
            keys.join(", "),
            placeholders
        );
        let prepared_sql = pool.prepare_sql(&sql);
        let rows = crate::facade::execute_raw_rows(pool, &prepared_sql, &binds).await?;
        let first = rows.first().ok_or(sqlx::Error::RowNotFound)?;
        first.int("id")
    } else {
        let sql = format!(
            "INSERT INTO {} ({}) VALUES ({})",
            table,
            keys.join(", "),
            placeholders
        );
        let prepared_sql = pool.prepare_sql(&sql);
        let _ = crate::facade::execute_raw_mutation(pool, &prepared_sql, &binds).await?;
        let rows = crate::facade::execute_raw_rows(
            pool,
            "SELECT CAST(LAST_INSERT_ID() AS SIGNED) AS id",
            &[],
        )
        .await?;
        let first = rows.first().ok_or(sqlx::Error::RowNotFound)?;
        first.int("id")
    }
}

async fn exec_native(pool: &DatabasePool, sql: &str, binds: &[Value]) -> Result<u64, sqlx::Error> {
    #[cfg(feature = "mysql")]
    if pool.kind == crate::connection::DatabaseKind::MySql {
        if let Some(mysql) = pool.mysql() {
            let res = sqlx::query_with(sql, try_values_to_native_args::<sqlx::MySql>(binds)?)
                .execute(mysql)
                .await?;
            return Ok(res.rows_affected());
        }
    }
    #[cfg(feature = "postgres")]
    if pool.kind == crate::connection::DatabaseKind::Postgres {
        if let Some(pg) = pool.pg() {
            let res = sqlx::query_with(sql, try_values_to_native_args::<sqlx::Postgres>(binds)?)
                .execute(pg)
                .await?;
            return Ok(res.rows_affected());
        }
    }
    #[cfg(feature = "sqlite")]
    if pool.kind == crate::connection::DatabaseKind::Sqlite {
        if let Some(sqlite) = pool.sqlite() {
            let res = sqlx::query_with(sql, try_values_to_native_args::<sqlx::Sqlite>(binds)?)
                .execute(sqlite)
                .await?;
            return Ok(res.rows_affected());
        }
    }
    #[cfg(feature = "any-fallback")]
    {
        let res = sqlx::query_with(sql, values_to_any_args(binds))
            .execute(&pool.pool)
            .await?;
        Ok(res.rows_affected())
    }
    #[cfg(not(feature = "any-fallback"))]
    Err(DatabasePool::no_native_pool_err(pool.kind))
}

async fn fetch_models_native<T: crate::model::Model>(
    pool: &DatabasePool,
    sql: &str,
    binds: &[Value],
) -> Result<Vec<T>, sqlx::Error> {
    #[cfg(feature = "mysql")]
    if pool.kind == crate::connection::DatabaseKind::MySql {
        if let Some(mysql) = pool.mysql() {
            return sqlx::query_with::<sqlx::MySql, _>(
                sql,
                try_values_to_native_args::<sqlx::MySql>(binds)?,
            )
            .try_map(|row: sqlx::mysql::MySqlRow| T::from_mysql_row(&row))
            .fetch_all(mysql)
            .await;
        }
    }
    #[cfg(feature = "postgres")]
    if pool.kind == crate::connection::DatabaseKind::Postgres {
        if let Some(pg) = pool.pg() {
            return sqlx::query_with::<sqlx::Postgres, _>(
                sql,
                try_values_to_native_args::<sqlx::Postgres>(binds)?,
            )
            .try_map(|row: sqlx::postgres::PgRow| T::from_pg_row(&row))
            .fetch_all(pg)
            .await;
        }
    }
    #[cfg(feature = "sqlite")]
    if pool.kind == crate::connection::DatabaseKind::Sqlite {
        if let Some(sqlite) = pool.sqlite() {
            return sqlx::query_with::<sqlx::Sqlite, _>(
                sql,
                try_values_to_native_args::<sqlx::Sqlite>(binds)?,
            )
            .try_map(|row: sqlx::sqlite::SqliteRow| T::from_sqlite_row(&row))
            .fetch_all(sqlite)
            .await;
        }
    }
    #[cfg(feature = "any-fallback")]
    {
        return sqlx::query_with::<sqlx::Any, _>(sql, values_to_any_args(binds))
            .try_map(|row: sqlx::any::AnyRow| T::from_any_row(&row))
            .fetch_all(&pool.pool)
            .await;
    }
    #[cfg(not(feature = "any-fallback"))]
    Err(DatabasePool::no_native_pool_err(pool.kind))
}

async fn fetch_optional_model_native<T: crate::model::Model>(
    pool: &DatabasePool,
    sql: &str,
    binds: &[Value],
) -> Result<Option<T>, sqlx::Error> {
    #[cfg(feature = "mysql")]
    if pool.kind == crate::connection::DatabaseKind::MySql {
        if let Some(mysql) = pool.mysql() {
            return sqlx::query_with::<sqlx::MySql, _>(
                sql,
                try_values_to_native_args::<sqlx::MySql>(binds)?,
            )
            .try_map(|row: sqlx::mysql::MySqlRow| T::from_mysql_row(&row))
            .fetch_optional(mysql)
            .await;
        }
    }
    #[cfg(feature = "postgres")]
    if pool.kind == crate::connection::DatabaseKind::Postgres {
        if let Some(pg) = pool.pg() {
            return sqlx::query_with::<sqlx::Postgres, _>(
                sql,
                try_values_to_native_args::<sqlx::Postgres>(binds)?,
            )
            .try_map(|row: sqlx::postgres::PgRow| T::from_pg_row(&row))
            .fetch_optional(pg)
            .await;
        }
    }
    #[cfg(feature = "sqlite")]
    if pool.kind == crate::connection::DatabaseKind::Sqlite {
        if let Some(sqlite) = pool.sqlite() {
            return sqlx::query_with::<sqlx::Sqlite, _>(
                sql,
                try_values_to_native_args::<sqlx::Sqlite>(binds)?,
            )
            .try_map(|row: sqlx::sqlite::SqliteRow| T::from_sqlite_row(&row))
            .fetch_optional(sqlite)
            .await;
        }
    }
    #[cfg(feature = "any-fallback")]
    {
        return sqlx::query_with::<sqlx::Any, _>(sql, values_to_any_args(binds))
            .try_map(|row: sqlx::any::AnyRow| T::from_any_row(&row))
            .fetch_optional(&pool.pool)
            .await;
    }
    #[cfg(not(feature = "any-fallback"))]
    Err(DatabasePool::no_native_pool_err(pool.kind))
}

trait NativeScalar: Sized + Send + Unpin + crate::native::AnyDecodeBound {
    #[cfg(feature = "mysql")]
    fn fetch_one_mysql<'a>(
        pool: &'a sqlx::MySqlPool,
        sql: &'a str,
        binds: &'a [Value],
    ) -> impl std::future::Future<Output = Result<Self, sqlx::Error>> + Send + 'a;

    #[cfg(feature = "mysql")]
    fn fetch_optional_mysql<'a>(
        pool: &'a sqlx::MySqlPool,
        sql: &'a str,
        binds: &'a [Value],
    ) -> impl std::future::Future<Output = Result<Option<Self>, sqlx::Error>> + Send + 'a;

    #[cfg(feature = "mysql")]
    fn fetch_all_mysql<'a>(
        pool: &'a sqlx::MySqlPool,
        sql: &'a str,
        binds: &'a [Value],
    ) -> impl std::future::Future<Output = Result<Vec<Self>, sqlx::Error>> + Send + 'a;

    #[cfg(feature = "postgres")]
    fn fetch_one_pg<'a>(
        pool: &'a sqlx::PgPool,
        sql: &'a str,
        binds: &'a [Value],
    ) -> impl std::future::Future<Output = Result<Self, sqlx::Error>> + Send + 'a;

    #[cfg(feature = "postgres")]
    fn fetch_optional_pg<'a>(
        pool: &'a sqlx::PgPool,
        sql: &'a str,
        binds: &'a [Value],
    ) -> impl std::future::Future<Output = Result<Option<Self>, sqlx::Error>> + Send + 'a;

    #[cfg(feature = "postgres")]
    fn fetch_all_pg<'a>(
        pool: &'a sqlx::PgPool,
        sql: &'a str,
        binds: &'a [Value],
    ) -> impl std::future::Future<Output = Result<Vec<Self>, sqlx::Error>> + Send + 'a;

    #[cfg(feature = "sqlite")]
    fn fetch_one_sqlite<'a>(
        pool: &'a sqlx::SqlitePool,
        sql: &'a str,
        binds: &'a [Value],
    ) -> impl std::future::Future<Output = Result<Self, sqlx::Error>> + Send + 'a;

    #[cfg(feature = "sqlite")]
    fn fetch_optional_sqlite<'a>(
        pool: &'a sqlx::SqlitePool,
        sql: &'a str,
        binds: &'a [Value],
    ) -> impl std::future::Future<Output = Result<Option<Self>, sqlx::Error>> + Send + 'a;

    #[cfg(feature = "sqlite")]
    fn fetch_all_sqlite<'a>(
        pool: &'a sqlx::SqlitePool,
        sql: &'a str,
        binds: &'a [Value],
    ) -> impl std::future::Future<Output = Result<Vec<Self>, sqlx::Error>> + Send + 'a;
}

macro_rules! impl_native_scalar {
    ($($ty:ty),+ $(,)?) => {
        $(
            impl NativeScalar for $ty {
                #[cfg(feature = "mysql")]
                async fn fetch_one_mysql<'a>(
                    pool: &'a sqlx::MySqlPool,
                    sql: &'a str,
                    binds: &'a [Value],
                ) -> Result<Self, sqlx::Error> {
                    sqlx::query_scalar_with::<sqlx::MySql, $ty, _>(
                        sql,
                        try_values_to_native_args::<sqlx::MySql>(binds)?,
                    )
                    .fetch_one(pool)
                    .await
                }

                #[cfg(feature = "mysql")]
                async fn fetch_optional_mysql<'a>(
                    pool: &'a sqlx::MySqlPool,
                    sql: &'a str,
                    binds: &'a [Value],
                ) -> Result<Option<Self>, sqlx::Error> {
                    sqlx::query_scalar_with::<sqlx::MySql, $ty, _>(
                        sql,
                        try_values_to_native_args::<sqlx::MySql>(binds)?,
                    )
                    .fetch_optional(pool)
                    .await
                }

                #[cfg(feature = "mysql")]
                async fn fetch_all_mysql<'a>(
                    pool: &'a sqlx::MySqlPool,
                    sql: &'a str,
                    binds: &'a [Value],
                ) -> Result<Vec<Self>, sqlx::Error> {
                    sqlx::query_scalar_with::<sqlx::MySql, $ty, _>(
                        sql,
                        try_values_to_native_args::<sqlx::MySql>(binds)?,
                    )
                    .fetch_all(pool)
                    .await
                }

                #[cfg(feature = "postgres")]
                async fn fetch_one_pg<'a>(
                    pool: &'a sqlx::PgPool,
                    sql: &'a str,
                    binds: &'a [Value],
                ) -> Result<Self, sqlx::Error> {
                    sqlx::query_scalar_with::<sqlx::Postgres, $ty, _>(
                        sql,
                        try_values_to_native_args::<sqlx::Postgres>(binds)?,
                    )
                    .fetch_one(pool)
                    .await
                }

                #[cfg(feature = "postgres")]
                async fn fetch_optional_pg<'a>(
                    pool: &'a sqlx::PgPool,
                    sql: &'a str,
                    binds: &'a [Value],
                ) -> Result<Option<Self>, sqlx::Error> {
                    sqlx::query_scalar_with::<sqlx::Postgres, $ty, _>(
                        sql,
                        try_values_to_native_args::<sqlx::Postgres>(binds)?,
                    )
                    .fetch_optional(pool)
                    .await
                }

                #[cfg(feature = "postgres")]
                async fn fetch_all_pg<'a>(
                    pool: &'a sqlx::PgPool,
                    sql: &'a str,
                    binds: &'a [Value],
                ) -> Result<Vec<Self>, sqlx::Error> {
                    sqlx::query_scalar_with::<sqlx::Postgres, $ty, _>(
                        sql,
                        try_values_to_native_args::<sqlx::Postgres>(binds)?,
                    )
                    .fetch_all(pool)
                    .await
                }

                #[cfg(feature = "sqlite")]
                async fn fetch_one_sqlite<'a>(
                    pool: &'a sqlx::SqlitePool,
                    sql: &'a str,
                    binds: &'a [Value],
                ) -> Result<Self, sqlx::Error> {
                    sqlx::query_scalar_with::<sqlx::Sqlite, $ty, _>(
                        sql,
                        try_values_to_native_args::<sqlx::Sqlite>(binds)?,
                    )
                    .fetch_one(pool)
                    .await
                }

                #[cfg(feature = "sqlite")]
                async fn fetch_optional_sqlite<'a>(
                    pool: &'a sqlx::SqlitePool,
                    sql: &'a str,
                    binds: &'a [Value],
                ) -> Result<Option<Self>, sqlx::Error> {
                    sqlx::query_scalar_with::<sqlx::Sqlite, $ty, _>(
                        sql,
                        try_values_to_native_args::<sqlx::Sqlite>(binds)?,
                    )
                    .fetch_optional(pool)
                    .await
                }

                #[cfg(feature = "sqlite")]
                async fn fetch_all_sqlite<'a>(
                    pool: &'a sqlx::SqlitePool,
                    sql: &'a str,
                    binds: &'a [Value],
                ) -> Result<Vec<Self>, sqlx::Error> {
                    sqlx::query_scalar_with::<sqlx::Sqlite, $ty, _>(
                        sql,
                        try_values_to_native_args::<sqlx::Sqlite>(binds)?,
                    )
                    .fetch_all(pool)
                    .await
                }
            }
        )+
    };
}

impl_native_scalar!(i64, f64, String, Option<i64>, Option<f64>, Option<String>);

async fn fetch_scalar_native<O: NativeScalar>(
    pool: &DatabasePool,
    sql: &str,
    binds: &[Value],
) -> Result<O, sqlx::Error> {
    #[cfg(feature = "mysql")]
    if pool.kind == crate::connection::DatabaseKind::MySql {
        if let Some(mysql) = pool.mysql() {
            return O::fetch_one_mysql(mysql, sql, binds).await;
        }
    }
    #[cfg(feature = "postgres")]
    if pool.kind == crate::connection::DatabaseKind::Postgres {
        if let Some(pg) = pool.pg() {
            return O::fetch_one_pg(pg, sql, binds).await;
        }
    }
    #[cfg(feature = "sqlite")]
    if pool.kind == crate::connection::DatabaseKind::Sqlite {
        if let Some(sqlite) = pool.sqlite() {
            return O::fetch_one_sqlite(sqlite, sql, binds).await;
        }
    }
    #[cfg(feature = "any-fallback")]
    {
        return sqlx::query_scalar_with::<sqlx::Any, O, _>(sql, values_to_any_args(binds))
            .fetch_one(&pool.pool)
            .await;
    }
    #[cfg(not(feature = "any-fallback"))]
    Err(DatabasePool::no_native_pool_err(pool.kind))
}

async fn fetch_optional_scalar_native<O: NativeScalar>(
    pool: &DatabasePool,
    sql: &str,
    binds: &[Value],
) -> Result<Option<O>, sqlx::Error> {
    #[cfg(feature = "mysql")]
    if pool.kind == crate::connection::DatabaseKind::MySql {
        if let Some(mysql) = pool.mysql() {
            return O::fetch_optional_mysql(mysql, sql, binds).await;
        }
    }
    #[cfg(feature = "postgres")]
    if pool.kind == crate::connection::DatabaseKind::Postgres {
        if let Some(pg) = pool.pg() {
            return O::fetch_optional_pg(pg, sql, binds).await;
        }
    }
    #[cfg(feature = "sqlite")]
    if pool.kind == crate::connection::DatabaseKind::Sqlite {
        if let Some(sqlite) = pool.sqlite() {
            return O::fetch_optional_sqlite(sqlite, sql, binds).await;
        }
    }
    #[cfg(feature = "any-fallback")]
    {
        return sqlx::query_scalar_with::<sqlx::Any, O, _>(sql, values_to_any_args(binds))
            .fetch_optional(&pool.pool)
            .await;
    }
    #[cfg(not(feature = "any-fallback"))]
    Err(DatabasePool::no_native_pool_err(pool.kind))
}

async fn fetch_all_scalars_native<O: NativeScalar>(
    pool: &DatabasePool,
    sql: &str,
    binds: &[Value],
) -> Result<Vec<O>, sqlx::Error> {
    #[cfg(feature = "mysql")]
    if pool.kind == crate::connection::DatabaseKind::MySql {
        if let Some(mysql) = pool.mysql() {
            return O::fetch_all_mysql(mysql, sql, binds).await;
        }
    }
    #[cfg(feature = "postgres")]
    if pool.kind == crate::connection::DatabaseKind::Postgres {
        if let Some(pg) = pool.pg() {
            return O::fetch_all_pg(pg, sql, binds).await;
        }
    }
    #[cfg(feature = "sqlite")]
    if pool.kind == crate::connection::DatabaseKind::Sqlite {
        if let Some(sqlite) = pool.sqlite() {
            return O::fetch_all_sqlite(sqlite, sql, binds).await;
        }
    }
    #[cfg(feature = "any-fallback")]
    {
        return sqlx::query_scalar_with::<sqlx::Any, O, _>(sql, values_to_any_args(binds))
            .fetch_all(&pool.pool)
            .await;
    }
    #[cfg(not(feature = "any-fallback"))]
    Err(DatabasePool::no_native_pool_err(pool.kind))
}
