use crate::connection::{DatabaseKind, DatabasePool};
use crate::model::Model;
use crate::typed::{Condition, Order};
use sqlx::Arguments;
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::hash::Hash;
use std::marker::PhantomData;

/// Nilai bind bertipe tanpa alokasi heap untuk tipe primitif & slice (`i64`, `bool`, `&str`, `&[u8]`).
#[derive(Debug, Clone)]
pub enum NativeBind<'a> {
    Null,
    Bool(bool),
    I32(i32),
    I64(i64),
    U64(u64),
    F64(f64),
    Str(&'a str),
    String(String),
    Bytes(&'a [u8]),
    OwnedBytes(Vec<u8>),
    Date(chrono::NaiveDate),
    DateTime(chrono::NaiveDateTime),
    Decimal(rust_decimal::Decimal),
    Uuid(uuid::Uuid),
}

/// Konversi ke `NativeBind<'a>` untuk query native tanpa `sqlx::Any`.
pub trait IntoNativeBind<'a> {
    fn into_native_bind(self) -> NativeBind<'a>;
}

impl<'a> IntoNativeBind<'a> for bool {
    fn into_native_bind(self) -> NativeBind<'a> {
        NativeBind::Bool(self)
    }
}
impl<'a> IntoNativeBind<'a> for i32 {
    fn into_native_bind(self) -> NativeBind<'a> {
        NativeBind::I32(self)
    }
}
impl<'a> IntoNativeBind<'a> for i64 {
    fn into_native_bind(self) -> NativeBind<'a> {
        NativeBind::I64(self)
    }
}
impl<'a> IntoNativeBind<'a> for f64 {
    fn into_native_bind(self) -> NativeBind<'a> {
        NativeBind::F64(self)
    }
}
impl<'a> IntoNativeBind<'a> for &'a str {
    fn into_native_bind(self) -> NativeBind<'a> {
        NativeBind::Str(self)
    }
}
impl<'a> IntoNativeBind<'a> for String {
    fn into_native_bind(self) -> NativeBind<'a> {
        NativeBind::String(self)
    }
}
impl<'a> IntoNativeBind<'a> for &'a [u8] {
    fn into_native_bind(self) -> NativeBind<'a> {
        NativeBind::Bytes(self)
    }
}
impl<'a> IntoNativeBind<'a> for u32 {
    fn into_native_bind(self) -> NativeBind<'a> {
        NativeBind::U64(self as u64)
    }
}
impl<'a> IntoNativeBind<'a> for u64 {
    fn into_native_bind(self) -> NativeBind<'a> {
        NativeBind::U64(self)
    }
}
impl<'a> IntoNativeBind<'a> for Vec<u8> {
    fn into_native_bind(self) -> NativeBind<'a> {
        NativeBind::OwnedBytes(self)
    }
}
impl<'a> IntoNativeBind<'a> for chrono::NaiveDate {
    fn into_native_bind(self) -> NativeBind<'a> {
        NativeBind::Date(self)
    }
}
impl<'a> IntoNativeBind<'a> for chrono::NaiveDateTime {
    fn into_native_bind(self) -> NativeBind<'a> {
        NativeBind::DateTime(self)
    }
}
impl<'a> IntoNativeBind<'a> for rust_decimal::Decimal {
    fn into_native_bind(self) -> NativeBind<'a> {
        NativeBind::Decimal(self)
    }
}
impl<'a> IntoNativeBind<'a> for uuid::Uuid {
    fn into_native_bind(self) -> NativeBind<'a> {
        NativeBind::Uuid(self)
    }
}
impl<'a, T: IntoNativeBind<'a>> IntoNativeBind<'a> for Option<T> {
    fn into_native_bind(self) -> NativeBind<'a> {
        match self {
            Some(v) => v.into_native_bind(),
            None => NativeBind::Null,
        }
    }
}

impl<'a> IntoNativeBind<'a> for NativeBind<'a> {
    fn into_native_bind(self) -> NativeBind<'a> {
        self
    }
}

impl<'a> IntoNativeBind<'a> for &'a String {
    fn into_native_bind(self) -> NativeBind<'a> {
        NativeBind::Str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy)]
enum JoinOp {
    And,
    Or,
}

#[derive(Debug, Clone)]
enum WhereNode {
    Cond {
        join: JoinOp,
        column: &'static str,
        cast_type: Option<&'static str>,
        op: &'static str,
        has_bind: bool,
    },
    Group {
        join: JoinOp,
        nodes: Vec<WhereNode>,
    },
}

/// Native QueryBuilder yang mengeksekusi langsung pada `SqlitePool`, `PgPool`, atau `MySqlPool`
/// dengan positional `FromRow` decode (tanpa `sqlx::Any` dan tanpa `prepare_sql`).
pub struct NativeQueryBuilder<'a, T> {
    pool: &'a DatabasePool,
    nodes: Vec<WhereNode>,
    binds: Vec<NativeBind<'a>>,
    order_by: Option<(&'static str, &'static str)>,
    limit: Option<usize>,
    offset: Option<usize>,
    with_trashed: bool,
    only_trashed: bool,
    _marker: PhantomData<T>,
}

/// Sub-builder untuk membangun klausa `AND (...)` atau `OR (...)` bersarang.
pub struct WhereGroup<'a, 'b, T> {
    nodes: Vec<WhereNode>,
    binds: &'b mut Vec<NativeBind<'a>>,
    _marker: PhantomData<T>,
}

impl<'a, 'b, T: Model> WhereGroup<'a, 'b, T> {
    pub fn where_col<V: IntoNativeBind<'a>>(mut self, cond: Condition<T, V>) -> Self {
        let has_bind = cond.value.is_some();
        if let Some(val) = cond.value {
            self.binds.push(val.into_native_bind());
        }
        self.nodes.push(WhereNode::Cond {
            join: JoinOp::And,
            column: cond.column,
            cast_type: cond.cast_type,
            op: cond.op,
            has_bind,
        });
        self
    }

    pub fn or_where_col<V: IntoNativeBind<'a>>(mut self, cond: Condition<T, V>) -> Self {
        let has_bind = cond.value.is_some();
        if let Some(val) = cond.value {
            self.binds.push(val.into_native_bind());
        }
        self.nodes.push(WhereNode::Cond {
            join: JoinOp::Or,
            column: cond.column,
            cast_type: cond.cast_type,
            op: cond.op,
            has_bind,
        });
        self
    }
}

impl<'a, T: Model> NativeQueryBuilder<'a, T> {
    pub fn new(pool: &'a DatabasePool) -> Self {
        Self {
            pool,
            nodes: Vec::new(),
            binds: Vec::new(),
            order_by: None,
            limit: None,
            offset: None,
            with_trashed: false,
            only_trashed: false,
            _marker: PhantomData,
        }
    }

    /// Filter AND bertipe (`User::EMAIL.eq("a@b.id")`).
    pub fn where_col<V: IntoNativeBind<'a>>(mut self, cond: Condition<T, V>) -> Self {
        let has_bind = cond.value.is_some();
        if let Some(val) = cond.value {
            self.binds.push(val.into_native_bind());
        }
        self.nodes.push(WhereNode::Cond {
            join: JoinOp::And,
            column: cond.column,
            cast_type: cond.cast_type,
            op: cond.op,
            has_bind,
        });
        self
    }

    /// Filter OR bertipe.
    pub fn or_where_col<V: IntoNativeBind<'a>>(mut self, cond: Condition<T, V>) -> Self {
        let has_bind = cond.value.is_some();
        if let Some(val) = cond.value {
            self.binds.push(val.into_native_bind());
        }
        self.nodes.push(WhereNode::Cond {
            join: JoinOp::Or,
            column: cond.column,
            cast_type: cond.cast_type,
            op: cond.op,
            has_bind,
        });
        self
    }

    /// Grup kondisi `AND ( ... )` untuk mengelompokkan ekspresi `OR` secara aman.
    pub fn where_group<F>(mut self, f: F) -> Self
    where
        F: for<'b> FnOnce(WhereGroup<'a, 'b, T>) -> WhereGroup<'a, 'b, T>,
    {
        let group = WhereGroup {
            nodes: Vec::new(),
            binds: &mut self.binds,
            _marker: PhantomData,
        };
        let built = f(group);
        if !built.nodes.is_empty() {
            self.nodes.push(WhereNode::Group {
                join: JoinOp::And,
                nodes: built.nodes,
            });
        }
        self
    }

    /// Grup kondisi `OR ( ... )`.
    pub fn or_where_group<F>(mut self, f: F) -> Self
    where
        F: for<'b> FnOnce(WhereGroup<'a, 'b, T>) -> WhereGroup<'a, 'b, T>,
    {
        let group = WhereGroup {
            nodes: Vec::new(),
            binds: &mut self.binds,
            _marker: PhantomData,
        };
        let built = f(group);
        if !built.nodes.is_empty() {
            self.nodes.push(WhereNode::Group {
                join: JoinOp::Or,
                nodes: built.nodes,
            });
        }
        self
    }

    pub fn order_col(mut self, order: Order<T>) -> Self {
        self.order_by = Some((order.column, order.dir));
        self
    }

    pub fn limit(mut self, limit: usize) -> Self {
        self.limit = Some(limit);
        self
    }

    pub fn offset(mut self, offset: usize) -> Self {
        self.offset = Some(offset);
        self
    }

    pub fn with_trashed(mut self) -> Self {
        self.with_trashed = true;
        self
    }

    pub fn only_trashed(mut self) -> Self {
        self.only_trashed = true;
        self
    }

    fn write_nodes(
        nodes: &[WhereNode],
        out: &mut String,
        kind: DatabaseKind,
        param_idx: &mut usize,
    ) {
        for (i, node) in nodes.iter().enumerate() {
            if i > 0 {
                match node {
                    WhereNode::Cond { join, .. } | WhereNode::Group { join, .. } => match join {
                        JoinOp::And => out.push_str(" AND "),
                        JoinOp::Or => out.push_str(" OR "),
                    },
                }
            }
            match node {
                WhereNode::Cond {
                    column,
                    cast_type,
                    op,
                    has_bind,
                    ..
                } => {
                    if let Some(ct) = cast_type {
                        if let Ok(st) = crate::expr::SqlType::parse(ct) {
                            let _ = write!(out, "CAST({} AS {})", column, st.to_sql(kind));
                        } else {
                            out.push_str(column);
                        }
                    } else {
                        out.push_str(column);
                    }
                    out.push(' ');
                    out.push_str(op);
                    if *has_bind {
                        out.push(' ');
                        match kind {
                            DatabaseKind::Postgres => {
                                let _ = write!(out, "${}", *param_idx);
                                *param_idx += 1;
                            }
                            DatabaseKind::Mssql => {
                                let _ = write!(out, "@p{}", *param_idx);
                                *param_idx += 1;
                            }
                            _ => out.push('?'),
                        }
                    }
                }
                WhereNode::Group { nodes: inner, .. } => {
                    out.push('(');
                    Self::write_nodes(inner, out, kind, param_idx);
                    out.push(')');
                }
            }
        }
    }

    /// Bangun SQL langsung ke satu `String` buffer dengan placeholder native (`$1` atau `?`).
    pub fn to_sql(&self) -> String {
        self.build_select_sql(T::select_clause(self.pool.kind))
    }

    fn build_select_sql(&self, select_cols: &str) -> String {
        let mut sql = String::with_capacity(128);
        sql.push_str("SELECT ");
        if self.pool.kind == DatabaseKind::Mssql && self.offset.is_none() {
            if let Some(lim) = self.limit {
                let _ = write!(sql, "TOP ({}) ", lim);
            }
        }
        sql.push_str(select_cols);
        sql.push_str(" FROM ");
        sql.push_str(T::TABLE);

        let mut param_idx = 1usize;
        let has_nodes = !self.nodes.is_empty();
        let soft_clause = if T::HAS_SOFT_DELETES {
            if self.only_trashed {
                Some("deleted_at IS NOT NULL")
            } else if !self.with_trashed {
                Some("deleted_at IS NULL")
            } else {
                None
            }
        } else {
            None
        };

        if has_nodes || soft_clause.is_some() {
            sql.push_str(" WHERE ");
            if has_nodes {
                if soft_clause.is_some() {
                    sql.push('(');
                    Self::write_nodes(&self.nodes, &mut sql, self.pool.kind, &mut param_idx);
                    sql.push(')');
                } else {
                    Self::write_nodes(&self.nodes, &mut sql, self.pool.kind, &mut param_idx);
                }
            }
            if let Some(sc) = soft_clause {
                if has_nodes {
                    sql.push_str(" AND ");
                }
                sql.push_str(sc);
            }
        }

        if let Some((col, dir)) = self.order_by {
            sql.push_str(" ORDER BY ");
            sql.push_str(col);
            sql.push(' ');
            sql.push_str(dir);
        }
        if self.pool.kind == DatabaseKind::Mssql {
            if let Some(off) = self.offset {
                if self.order_by.is_none() {
                    sql.push_str(" ORDER BY (SELECT NULL)");
                }
                let _ = write!(sql, " OFFSET {} ROWS", off);
                if let Some(lim) = self.limit {
                    let _ = write!(sql, " FETCH NEXT {} ROWS ONLY", lim);
                }
            }
        } else {
            if let Some(lim) = self.limit {
                let _ = write!(sql, " LIMIT {}", lim);
            }
            if let Some(off) = self.offset {
                let _ = write!(sql, " OFFSET {}", off);
            }
        }
        sql
    }

    /// Eksekusi query secara native pada `SqlitePool` / `PgPool` / `MySqlPool` / `MSSQL` dengan positional/parameterized decode.
    pub async fn get(self) -> Result<Vec<T>, sqlx::Error> {
        let sql = self.to_sql();

        #[cfg(feature = "sqlite")]
        if self.pool.kind == DatabaseKind::Sqlite {
            if let Some(ref sqlite) = self.pool.sqlite_pool {
                let mut args = sqlx::sqlite::SqliteArguments::default();
                for b in &self.binds {
                    bind_native_value::<sqlx::Sqlite>(&mut args, b)?;
                }
                let raw_rows = sqlx::query_with(&sql, args).fetch_all(sqlite).await?;
                let mut out = Vec::with_capacity(raw_rows.len());
                for row in &raw_rows {
                    out.push(T::from_sqlite_row(row)?);
                }
                return Ok(out);
            }
        }

        #[cfg(feature = "pg-fast")]
        if self.pool.kind == DatabaseKind::Postgres {
            if let Some(ref client) = self.pool.tokio_pg {
                use futures::TryStreamExt;
                let stmt = self
                    .pool
                    .prepare_cached_pg(client, &sql)
                    .await
                    .map_err(|e| sqlx::Error::Protocol(e.to_string()))?;
                let mut out = Vec::with_capacity(self.limit.unwrap_or(16));
                if self.binds.is_empty() {
                    let empty: [&(dyn tokio_postgres::types::ToSql + Sync); 0] = [];
                    let stream = client
                        .query_raw(&stmt, empty)
                        .await
                        .map_err(|e| sqlx::Error::Protocol(e.to_string()))?;
                    tokio::pin!(stream);
                    while let Some(row) = stream
                        .try_next()
                        .await
                        .map_err(|e| sqlx::Error::Protocol(e.to_string()))?
                    {
                        out.push(
                            T::from_tokio_pg_row(&row)
                                .map_err(|e| sqlx::Error::Protocol(e.to_string()))?,
                        );
                    }
                    return Ok(out);
                }
            }
        }

        #[cfg(feature = "postgres")]
        if self.pool.kind == DatabaseKind::Postgres {
            if let Some(ref pg) = self.pool.pg_pool {
                use futures::TryStreamExt;
                let mut out = Vec::with_capacity(self.limit.unwrap_or(16));
                if self.binds.is_empty() {
                    let mut stream = sqlx::query(&sql).persistent(true).fetch(pg);
                    while let Some(row) = stream.try_next().await? {
                        out.push(T::from_pg_row(&row)?);
                    }
                } else {
                    let mut args = sqlx::postgres::PgArguments::default();
                    for b in &self.binds {
                        bind_native_value::<sqlx::Postgres>(&mut args, b)?;
                    }
                    let mut stream = sqlx::query_with(&sql, args).persistent(true).fetch(pg);
                    while let Some(row) = stream.try_next().await? {
                        out.push(T::from_pg_row(&row)?);
                    }
                }
                return Ok(out);
            }
        }

        #[cfg(feature = "mysql")]
        if self.pool.kind == DatabaseKind::MySql {
            if let Some(ref mysql) = self.pool.mysql_pool {
                let mut args = sqlx::mysql::MySqlArguments::default();
                for b in &self.binds {
                    bind_native_value::<sqlx::MySql>(&mut args, b)?;
                }
                let raw_rows = sqlx::query_with(&sql, args).fetch_all(mysql).await?;
                let mut out = Vec::with_capacity(raw_rows.len());
                for row in &raw_rows {
                    out.push(T::from_mysql_row(row)?);
                }
                return Ok(out);
            }
        }

        #[cfg(feature = "mssql")]
        if self.pool.kind == DatabaseKind::Mssql {
            if let Some(mssql_pool) = self.pool.mssql() {
                let mut conn = mssql_pool.get().await.map_err(|e| {
                    sqlx::Error::Configuration(format!("Gagal acquire koneksi MSSQL: {}", e).into())
                })?;
                let mut query = tiberius::Query::new(&sql);
                for b in &self.binds {
                    bind_mssql(&mut query, b);
                }
                let stream = query.query(&mut *conn).await.map_err(|e| {
                    sqlx::Error::Configuration(format!("MSSQL query error: {}", e).into())
                })?;
                let rows = stream.into_first_result().await.map_err(|e| {
                    sqlx::Error::Configuration(format!("MSSQL stream error: {}", e).into())
                })?;
                let mut out = Vec::with_capacity(rows.len());
                for r in &rows {
                    out.push(T::from_mssql_row(r)?);
                }
                return Ok(out);
            }
        }

        // Fallback sqlx::Any
        #[cfg(feature = "any-fallback")]
        {
            let mut args = sqlx::any::AnyArguments::default();
            for b in &self.binds {
                bind_any(&mut args, b);
            }
            return sqlx::query_as_with::<sqlx::Any, T, _>(&sql, args)
                .fetch_all(&self.pool.pool)
                .await;
        }
        #[cfg(not(feature = "any-fallback"))]
        Err(DatabasePool::no_native_pool_err(self.pool.kind))
    }

    /// Ambil satu baris pertama secara native tanpa alokasi `Vec` berlebih.
    pub async fn first(mut self) -> Result<Option<T>, sqlx::Error> {
        self.limit = Some(1);
        let sql = self.to_sql();

        #[cfg(feature = "sqlite")]
        if self.pool.kind == DatabaseKind::Sqlite {
            if let Some(ref sqlite) = self.pool.sqlite_pool {
                let mut args = sqlx::sqlite::SqliteArguments::default();
                for b in &self.binds {
                    bind_native_value::<sqlx::Sqlite>(&mut args, b)?;
                }
                return sqlx::query_with(&sql, args)
                    .try_map(|row| T::from_sqlite_row(&row))
                    .fetch_optional(sqlite)
                    .await;
            }
        }

        #[cfg(feature = "postgres")]
        if self.pool.kind == DatabaseKind::Postgres {
            if let Some(ref pg) = self.pool.pg_pool {
                let mut args = sqlx::postgres::PgArguments::default();
                for b in &self.binds {
                    bind_native_value::<sqlx::Postgres>(&mut args, b)?;
                }
                return sqlx::query_with(&sql, args)
                    .try_map(|row| T::from_pg_row(&row))
                    .fetch_optional(pg)
                    .await;
            }
        }

        #[cfg(feature = "mysql")]
        if self.pool.kind == DatabaseKind::MySql {
            if let Some(ref mysql) = self.pool.mysql_pool {
                let mut args = sqlx::mysql::MySqlArguments::default();
                for b in &self.binds {
                    bind_native_value::<sqlx::MySql>(&mut args, b)?;
                }
                return sqlx::query_with(&sql, args)
                    .try_map(|row| T::from_mysql_row(&row))
                    .fetch_optional(mysql)
                    .await;
            }
        }

        #[cfg(feature = "mssql")]
        if self.pool.kind == DatabaseKind::Mssql {
            let mut items = self.get().await?;
            return Ok(items.pop());
        }

        #[cfg(feature = "any-fallback")]
        {
            let mut args = sqlx::any::AnyArguments::default();
            for b in &self.binds {
                bind_any(&mut args, b);
            }
            return sqlx::query_as_with::<sqlx::Any, T, _>(&sql, args)
                .fetch_optional(&self.pool.pool)
                .await;
        }
        #[cfg(not(feature = "any-fallback"))]
        Err(DatabasePool::no_native_pool_err(self.pool.kind))
    }

    /// Ambil satu nilai kolom bertipe (termasuk kolom lazy seperti `#[pakem(lazy)] pub foto: Option<Vec<u8>>`).
    pub async fn value<C>(
        mut self,
        col: crate::typed::Column<T, C>,
    ) -> Result<Option<C::Inner>, sqlx::Error>
    where
        C: NativeColumnValue,
        C::Inner: NativeScalarDecode,
    {
        self.limit = Some(1);
        let col_quoted = match self.pool.kind {
            DatabaseKind::Postgres | DatabaseKind::Sqlite => format!("\"{}\"", col.name()),
            DatabaseKind::MySql => format!("`{}`", col.name()),
            DatabaseKind::Mssql => format!("[{}]", col.name()),
        };
        let sql = self.build_select_sql(&col_quoted);

        #[cfg(feature = "mssql")]
        if self.pool.kind == DatabaseKind::Mssql {
            if let Some(mssql_pool) = self.pool.mssql() {
                let mut conn = mssql_pool.get().await.map_err(|e| {
                    sqlx::Error::Configuration(format!("Gagal acquire koneksi MSSQL: {}", e).into())
                })?;
                let mut query = tiberius::Query::new(&sql);
                for b in &self.binds {
                    bind_mssql(&mut query, b);
                }
                let stream = query.query(&mut *conn).await.map_err(|e| {
                    sqlx::Error::Configuration(format!("MSSQL query error: {}", e).into())
                })?;
                let rows = stream.into_first_result().await.map_err(|e| {
                    sqlx::Error::Configuration(format!("MSSQL stream error: {}", e).into())
                })?;
                let Some(row) = rows.first() else {
                    return Ok(None);
                };
                if let Some((c, data)) = row.cells().next() {
                    let val = crate::mssql_adapter::decode_column(c.name(), data)?;
                    return C::from_mssql_value(c.name(), val);
                }
                return Ok(None);
            }
        }

        #[cfg(feature = "sqlite")]
        if self.pool.kind == DatabaseKind::Sqlite {
            if let Some(ref sqlite) = self.pool.sqlite_pool {
                return fetch_optional_scalar_native_binds::<sqlx::Sqlite, C::Inner>(
                    sqlite,
                    &sql,
                    &self.binds,
                )
                .await;
            }
        }
        #[cfg(feature = "postgres")]
        if self.pool.kind == DatabaseKind::Postgres {
            if let Some(ref pg) = self.pool.pg_pool {
                return fetch_optional_scalar_native_binds::<sqlx::Postgres, C::Inner>(
                    pg,
                    &sql,
                    &self.binds,
                )
                .await;
            }
        }
        #[cfg(feature = "mysql")]
        if self.pool.kind == DatabaseKind::MySql {
            if let Some(ref mysql) = self.pool.mysql_pool {
                return fetch_optional_scalar_native_binds::<sqlx::MySql, C::Inner>(
                    mysql,
                    &sql,
                    &self.binds,
                )
                .await;
            }
        }

        #[cfg(feature = "any-fallback")]
        {
            let mut args = sqlx::any::AnyArguments::default();
            for b in &self.binds {
                bind_any(&mut args, b);
            }
            let res: Option<Option<C::Inner>> = sqlx::query_scalar_with(&sql, args)
                .fetch_optional(&self.pool.pool)
                .await?;
            Ok(res.flatten())
        }
        #[cfg(not(feature = "any-fallback"))]
        Err(DatabasePool::no_native_pool_err(self.pool.kind))
    }

    /// Hitung panjang byte kolom BLOB tanpa mengangkut isi kolomnya (`DATALENGTH` di MSSQL, `LENGTH` di dialek lain).
    pub async fn blob_len<V>(
        mut self,
        col: crate::typed::Column<T, V>,
    ) -> Result<Option<i64>, sqlx::Error> {
        self.limit = Some(1);
        let big_int_ty = crate::expr::SqlType::BigInt.to_sql(self.pool.kind);
        let expr = match self.pool.kind {
            DatabaseKind::Mssql => format!("CAST(DATALENGTH([{}]) AS {})", col.name(), big_int_ty),
            DatabaseKind::Postgres => {
                format!("CAST(OCTET_LENGTH(\"{}\") AS {})", col.name(), big_int_ty)
            }
            DatabaseKind::MySql => {
                format!("CAST(OCTET_LENGTH(`{}`) AS {})", col.name(), big_int_ty)
            }
            DatabaseKind::Sqlite => format!("LENGTH(\"{}\")", col.name()),
        };
        let sql = self.build_select_sql(&expr);

        #[cfg(feature = "mssql")]
        if self.pool.kind == DatabaseKind::Mssql {
            if let Some(mssql_pool) = self.pool.mssql() {
                let mut conn = mssql_pool.get().await.map_err(|e| {
                    sqlx::Error::Configuration(format!("Gagal acquire koneksi MSSQL: {}", e).into())
                })?;
                let mut query = tiberius::Query::new(&sql);
                for b in &self.binds {
                    bind_mssql(&mut query, b);
                }
                let stream = query.query(&mut *conn).await.map_err(|e| {
                    sqlx::Error::Configuration(format!("MSSQL query error: {}", e).into())
                })?;
                let rows = stream.into_first_result().await.map_err(|e| {
                    sqlx::Error::Configuration(format!("MSSQL stream error: {}", e).into())
                })?;
                let Some(row) = rows.first() else {
                    return Ok(None);
                };
                if let Some((c, data)) = row.cells().next() {
                    return match crate::mssql_adapter::decode_column(c.name(), data)? {
                        crate::mssql_adapter::MssqlValue::Null => Ok(None),
                        crate::mssql_adapter::MssqlValue::Int(n) => Ok(Some(n)),
                        other => Err(sqlx::Error::Decode(
                            format!(
                                "blob_len `{}` mengharapkan integer, dapat {:?}",
                                col.name(),
                                other
                            )
                            .into(),
                        )),
                    };
                }
                return Ok(None);
            }
        }

        #[cfg(feature = "sqlite")]
        if self.pool.kind == DatabaseKind::Sqlite {
            if let Some(ref sqlite) = self.pool.sqlite_pool {
                return fetch_optional_scalar_native_binds::<sqlx::Sqlite, i64>(
                    sqlite,
                    &sql,
                    &self.binds,
                )
                .await;
            }
        }
        #[cfg(feature = "postgres")]
        if self.pool.kind == DatabaseKind::Postgres {
            if let Some(ref pg) = self.pool.pg_pool {
                return fetch_optional_scalar_native_binds::<sqlx::Postgres, i64>(
                    pg,
                    &sql,
                    &self.binds,
                )
                .await;
            }
        }
        #[cfg(feature = "mysql")]
        if self.pool.kind == DatabaseKind::MySql {
            if let Some(ref mysql) = self.pool.mysql_pool {
                return fetch_optional_scalar_native_binds::<sqlx::MySql, i64>(
                    mysql,
                    &sql,
                    &self.binds,
                )
                .await;
            }
        }

        #[cfg(feature = "any-fallback")]
        {
            let mut args = sqlx::any::AnyArguments::default();
            for b in &self.binds {
                bind_any(&mut args, b);
            }
            let res: Option<Option<i64>> = sqlx::query_scalar_with(&sql, args)
                .fetch_optional(&self.pool.pool)
                .await?;
            Ok(res.flatten())
        }
        #[cfg(not(feature = "any-fallback"))]
        Err(DatabasePool::no_native_pool_err(self.pool.kind))
    }

    /// Hitung jumlah baris secara native (`SELECT COUNT(*)`).
    pub async fn count(mut self) -> Result<i64, sqlx::Error> {
        self.order_by = None;
        self.limit = None;
        self.offset = None;
        let sql = self.build_select_sql("COUNT(*)");

        #[cfg(feature = "sqlite")]
        if self.pool.kind == DatabaseKind::Sqlite {
            if let Some(ref sqlite) = self.pool.sqlite_pool {
                let mut args = sqlx::sqlite::SqliteArguments::default();
                for b in &self.binds {
                    bind_native_value::<sqlx::Sqlite>(&mut args, b)?;
                }
                return sqlx::query_scalar_with(&sql, args).fetch_one(sqlite).await;
            }
        }

        #[cfg(feature = "postgres")]
        if self.pool.kind == DatabaseKind::Postgres {
            if let Some(ref pg) = self.pool.pg_pool {
                let mut args = sqlx::postgres::PgArguments::default();
                for b in &self.binds {
                    bind_native_value::<sqlx::Postgres>(&mut args, b)?;
                }
                return sqlx::query_scalar_with(&sql, args).fetch_one(pg).await;
            }
        }

        #[cfg(feature = "mysql")]
        if self.pool.kind == DatabaseKind::MySql {
            if let Some(ref mysql) = self.pool.mysql_pool {
                let mut args = sqlx::mysql::MySqlArguments::default();
                for b in &self.binds {
                    bind_native_value::<sqlx::MySql>(&mut args, b)?;
                }
                return sqlx::query_scalar_with(&sql, args).fetch_one(mysql).await;
            }
        }

        #[cfg(feature = "mssql")]
        if self.pool.kind == DatabaseKind::Mssql {
            if let Some(mssql_pool) = self.pool.mssql() {
                let mut conn = mssql_pool.get().await.map_err(|e| {
                    sqlx::Error::Configuration(format!("Gagal acquire koneksi MSSQL: {}", e).into())
                })?;
                let mut query = tiberius::Query::new(&sql);
                for b in &self.binds {
                    bind_mssql(&mut query, b);
                }
                let stream = query.query(&mut *conn).await.map_err(|e| {
                    sqlx::Error::Configuration(format!("MSSQL count query error: {}", e).into())
                })?;
                let row = stream.into_row().await.map_err(|e| {
                    sqlx::Error::Configuration(format!("MSSQL count row error: {}", e).into())
                })?;
                let count = row
                    .and_then(|r| {
                        r.try_get::<i64, _>(0)
                            .ok()
                            .flatten()
                            .or_else(|| r.try_get::<i32, _>(0).ok().flatten().map(|v| v as i64))
                    })
                    .unwrap_or(0);
                return Ok(count);
            }
        }

        #[cfg(feature = "any-fallback")]
        {
            let mut args = sqlx::any::AnyArguments::default();
            for b in &self.binds {
                bind_any(&mut args, b);
            }
            return sqlx::query_scalar_with(&sql, args)
                .fetch_one(&self.pool.pool)
                .await;
        }
        #[cfg(not(feature = "any-fallback"))]
        Err(DatabasePool::no_native_pool_err(self.pool.kind))
    }

    /// Keyset chunking (`WHERE id > last_id ORDER BY id ASC LIMIT chunk_size`) —
    /// memori tetap konstan dan bebas degradasi `OFFSET` pada tabel jutaan baris.
    pub async fn chunk_by_id<F, Fut>(
        self,
        chunk_size: usize,
        mut callback: F,
    ) -> Result<(), sqlx::Error>
    where
        F: FnMut(Vec<T>) -> Fut,
        Fut: std::future::Future<Output = Result<(), sqlx::Error>>,
    {
        let chunk_size = chunk_size.max(1);
        let mut last_id: i64 = 0;

        loop {
            let mut batch_nodes = self.nodes.clone();
            batch_nodes.push(WhereNode::Cond {
                join: JoinOp::And,
                column: "id",
                cast_type: None,
                op: ">",
                has_bind: true,
            });
            let mut batch_binds = self.binds.clone();
            batch_binds.push(NativeBind::I64(last_id));

            let batch_q = NativeQueryBuilder::<T> {
                pool: self.pool,
                nodes: batch_nodes,
                binds: batch_binds,
                order_by: Some(("id", "ASC")),
                limit: Some(chunk_size),
                offset: None,
                with_trashed: self.with_trashed,
                only_trashed: self.only_trashed,
                _marker: PhantomData,
            };

            let items = batch_q.get().await?;
            if items.is_empty() {
                break;
            }
            let count = items.len();
            if let Some(last) = items.last() {
                last_id = last.primary_key();
            }
            callback(items).await?;
            if count < chunk_size {
                break;
            }
        }

        Ok(())
    }
}

/// Batched Eager Loading (1 `WHERE fk IN (...)` query per batch 500 keys) untuk relasi `has_many`.
/// Mengeliminasi N+1 query menjadi `1 + 1` query!
pub async fn batch_load_has_many<P, C, K, FParentKey, FChildFk, FAttach>(
    pool: &DatabasePool,
    parents: &mut [P],
    foreign_key: &'static str,
    parent_key: FParentKey,
    child_fk: FChildFk,
    mut attach: FAttach,
) -> Result<(), sqlx::Error>
where
    C: Model,
    K: Eq + Hash + Copy + Into<i64>,
    FParentKey: Fn(&P) -> K,
    FChildFk: Fn(&C) -> K,
    FAttach: FnMut(&mut P, Vec<C>),
{
    if parents.is_empty() {
        return Ok(());
    }

    let mut seen = HashSet::with_capacity(parents.len());
    let mut keys: Vec<i64> = Vec::with_capacity(parents.len());
    for p in parents.iter() {
        let k = parent_key(p).into();
        if seen.insert(k) {
            keys.push(k);
        }
    }

    let mut grouped: HashMap<i64, Vec<C>> = HashMap::with_capacity(keys.len());
    for chunk in keys.chunks(500) {
        let children = fetch_where_in_i64::<C>(pool, foreign_key, chunk).await?;
        for c in children {
            let fk = child_fk(&c).into();
            grouped.entry(fk).or_default().push(c);
        }
    }

    for p in parents.iter_mut() {
        let k = parent_key(p).into();
        let list = grouped.remove(&k).unwrap_or_default();
        attach(p, list);
    }
    Ok(())
}

/// Batched Eager Loading untuk relasi `belongs_to` (1 `WHERE pk IN (...)` query per batch 500 keys).
pub async fn batch_load_belongs_to<P, R, FChildFk, FRelatedPk, FAttach>(
    pool: &DatabasePool,
    children: &mut [P],
    related_pk_col: &'static str,
    child_fk: FChildFk,
    related_pk: FRelatedPk,
    mut attach: FAttach,
) -> Result<(), sqlx::Error>
where
    R: Model + Clone,
    FChildFk: Fn(&P) -> i64,
    FRelatedPk: Fn(&R) -> i64,
    FAttach: FnMut(&mut P, Option<R>),
{
    if children.is_empty() {
        return Ok(());
    }

    let mut seen = HashSet::with_capacity(children.len());
    let mut keys: Vec<i64> = Vec::with_capacity(children.len());
    for c in children.iter() {
        let fk = child_fk(c);
        if fk > 0 && seen.insert(fk) {
            keys.push(fk);
        }
    }
    if keys.is_empty() {
        return Ok(());
    }

    let mut map: HashMap<i64, R> = HashMap::with_capacity(keys.len());
    for chunk in keys.chunks(500) {
        let related = fetch_where_in_i64::<R>(pool, related_pk_col, chunk).await?;
        for r in related {
            map.insert(related_pk(&r), r);
        }
    }

    for c in children.iter_mut() {
        let fk = child_fk(c);
        attach(c, map.get(&fk).cloned());
    }
    Ok(())
}

async fn fetch_where_in_i64<M: Model>(
    pool: &DatabasePool,
    column: &str,
    ids: &[i64],
) -> Result<Vec<M>, sqlx::Error> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    if !column
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err(sqlx::Error::Protocol(format!(
            "Invalid column identifier in batch_load: '{}'",
            column
        )));
    }

    #[cfg(feature = "postgres")]
    if pool.kind == DatabaseKind::Postgres {
        if let Some(ref pg) = pool.pg_pool {
            let mut pg_sql = String::with_capacity(96);
            pg_sql.push_str("SELECT ");
            pg_sql.push_str(M::select_clause(DatabaseKind::Postgres));
            pg_sql.push_str(" FROM ");
            pg_sql.push_str(M::TABLE);
            pg_sql.push_str(" WHERE ");
            pg_sql.push_str(column);
            pg_sql.push_str(" = ANY($1)");
            if M::HAS_SOFT_DELETES {
                pg_sql.push_str(" AND deleted_at IS NULL");
            }
            let mut args = sqlx::postgres::PgArguments::default();
            let _ = args.add(ids);
            return sqlx::query_with(&pg_sql, args)
                .try_map(|row: sqlx::postgres::PgRow| M::from_pg_row(&row))
                .fetch_all(pg)
                .await;
        }
    }

    let mut sql = String::with_capacity(96 + ids.len() * 3);
    sql.push_str("SELECT ");
    sql.push_str(M::select_clause(pool.kind));
    sql.push_str(" FROM ");
    sql.push_str(M::TABLE);
    sql.push_str(" WHERE ");
    sql.push_str(column);
    sql.push_str(" IN (");
    for i in 0..ids.len() {
        if i > 0 {
            sql.push_str(", ");
        }
        match pool.kind {
            DatabaseKind::Postgres => {
                let _ = write!(sql, "${}", i + 1);
            }
            DatabaseKind::Mssql => {
                let _ = write!(sql, "@p{}", i + 1);
            }
            _ => sql.push('?'),
        }
    }
    sql.push(')');
    if M::HAS_SOFT_DELETES {
        sql.push_str(" AND deleted_at IS NULL");
    }

    #[cfg(feature = "sqlite")]
    if pool.kind == DatabaseKind::Sqlite {
        if let Some(ref sqlite) = pool.sqlite_pool {
            let mut args = sqlx::sqlite::SqliteArguments::default();
            for &id in ids {
                let _ = args.add(id);
            }
            return sqlx::query_with(&sql, args)
                .try_map(|row: sqlx::sqlite::SqliteRow| M::from_sqlite_row(&row))
                .fetch_all(sqlite)
                .await;
        }
    }

    #[cfg(feature = "postgres")]
    if pool.kind == DatabaseKind::Postgres {
        if let Some(ref pg) = pool.pg_pool {
            let mut args = sqlx::postgres::PgArguments::default();
            for &id in ids {
                let _ = args.add(id);
            }
            return sqlx::query_with(&sql, args)
                .try_map(|row: sqlx::postgres::PgRow| M::from_pg_row(&row))
                .fetch_all(pg)
                .await;
        }
    }

    #[cfg(feature = "mysql")]
    if pool.kind == DatabaseKind::MySql {
        if let Some(ref mysql) = pool.mysql_pool {
            let mut args = sqlx::mysql::MySqlArguments::default();
            for &id in ids {
                let _ = args.add(id);
            }
            return sqlx::query_with(&sql, args)
                .try_map(|row: sqlx::mysql::MySqlRow| M::from_mysql_row(&row))
                .fetch_all(mysql)
                .await;
        }
    }

    #[cfg(feature = "any-fallback")]
    {
        let mut args = sqlx::any::AnyArguments::default();
        for &id in ids {
            let _ = args.add(id);
        }
        return sqlx::query_as_with::<sqlx::Any, M, _>(&sql, args)
            .fetch_all(&pool.pool)
            .await;
    }
    #[cfg(not(feature = "any-fallback"))]
    Err(DatabasePool::no_native_pool_err(pool.kind))
}

/// Mengikat satu `NativeBind` ke `sqlx::Arguments` backend native melalui `NativeBackend`.
pub(crate) fn bind_native_value<'q, DB: NativeBackend>(
    args: &mut DB::Arguments<'q>,
    b: &NativeBind<'_>,
) -> Result<(), sqlx::Error> {
    DB::bind_native(args, b)
}

/// Trait pemersatu backend native `sqlx::Database` untuk bind bertipe & eksekusi generik.
pub trait NativeBackend: sqlx::Database {
    fn bind_native<'q>(
        args: &mut Self::Arguments<'q>,
        b: &NativeBind<'_>,
    ) -> Result<(), sqlx::Error>;
    fn decode_row_json(row: &Self::Row) -> Result<serde_json::Value, sqlx::Error>;
}

#[cfg(feature = "sqlite")]
impl NativeBackend for sqlx::Sqlite {
    fn bind_native<'q>(
        args: &mut sqlx::sqlite::SqliteArguments<'q>,
        b: &NativeBind<'_>,
    ) -> Result<(), sqlx::Error> {
        match b {
            NativeBind::Null => {
                let _ = args.add(Option::<i64>::None);
            }
            NativeBind::Bool(v) => {
                let _ = args.add(*v);
            }
            NativeBind::I32(v) => {
                let _ = args.add(*v);
            }
            NativeBind::I64(v) => {
                let _ = args.add(*v);
            }
            NativeBind::U64(v) => {
                let i = i64::try_from(*v).map_err(|_| {
                    sqlx::Error::Protocol(format!(
                        "Nilai u64 ({v}) melebihi batas i64::MAX pada SQLite"
                    ))
                })?;
                let _ = args.add(i);
            }
            NativeBind::F64(v) => {
                let _ = args.add(*v);
            }
            NativeBind::Str(v) => {
                let _ = args.add(v.to_string());
            }
            NativeBind::String(v) => {
                let _ = args.add(v.clone());
            }
            NativeBind::Bytes(v) => {
                let _ = args.add(v.to_vec());
            }
            NativeBind::OwnedBytes(v) => {
                let _ = args.add(v.clone());
            }
            NativeBind::Date(d) => {
                let _ = args.add(d.format("%Y-%m-%d").to_string());
            }
            NativeBind::DateTime(dt) => {
                let _ = args.add(dt.format("%Y-%m-%d %H:%M:%S%.f").to_string());
            }
            NativeBind::Decimal(dec) => {
                let _ = args.add(dec.to_string());
            }
            NativeBind::Uuid(u) => {
                let _ = args.add(u.to_string());
            }
        }
        Ok(())
    }

    fn decode_row_json(row: &Self::Row) -> Result<serde_json::Value, sqlx::Error> {
        crate::row_decoder::try_sqlite_row_to_json(row)
    }
}

#[cfg(feature = "postgres")]
impl NativeBackend for sqlx::Postgres {
    fn bind_native<'q>(
        args: &mut sqlx::postgres::PgArguments,
        b: &NativeBind<'_>,
    ) -> Result<(), sqlx::Error> {
        match b {
            NativeBind::Null => {
                let _ = args.add(Option::<i64>::None);
            }
            NativeBind::Bool(v) => {
                let _ = args.add(*v);
            }
            NativeBind::I32(v) => {
                let _ = args.add(*v);
            }
            NativeBind::I64(v) => {
                let _ = args.add(*v);
            }
            NativeBind::U64(v) => {
                if let Ok(i) = i64::try_from(*v) {
                    let _ = args.add(i);
                } else {
                    let _ = args.add(rust_decimal::Decimal::from(*v));
                }
            }
            NativeBind::F64(v) => {
                let _ = args.add(*v);
            }
            NativeBind::Str(v) => {
                let _ = args.add(v.to_string());
            }
            NativeBind::String(v) => {
                let _ = args.add(v.clone());
            }
            NativeBind::Bytes(v) => {
                let _ = args.add(v.to_vec());
            }
            NativeBind::OwnedBytes(v) => {
                let _ = args.add(v.clone());
            }
            NativeBind::Date(d) => {
                let _ = args.add(*d);
            }
            NativeBind::DateTime(dt) => {
                let _ = args.add(*dt);
            }
            NativeBind::Decimal(dec) => {
                let _ = args.add(*dec);
            }
            NativeBind::Uuid(u) => {
                let _ = args.add(*u);
            }
        }
        Ok(())
    }

    fn decode_row_json(row: &Self::Row) -> Result<serde_json::Value, sqlx::Error> {
        crate::row_decoder::try_pg_row_to_json(row)
    }
}

#[cfg(feature = "mysql")]
impl NativeBackend for sqlx::MySql {
    fn bind_native<'q>(
        args: &mut sqlx::mysql::MySqlArguments,
        b: &NativeBind<'_>,
    ) -> Result<(), sqlx::Error> {
        match b {
            NativeBind::Null => {
                let _ = args.add(Option::<i64>::None);
            }
            NativeBind::Bool(v) => {
                let _ = args.add(*v);
            }
            NativeBind::I32(v) => {
                let _ = args.add(*v);
            }
            NativeBind::I64(v) => {
                let _ = args.add(*v);
            }
            NativeBind::U64(v) => {
                let _ = args.add(*v);
            }
            NativeBind::F64(v) => {
                let _ = args.add(*v);
            }
            NativeBind::Str(v) => {
                let _ = args.add(v.to_string());
            }
            NativeBind::String(v) => {
                let _ = args.add(v.clone());
            }
            NativeBind::Bytes(v) => {
                let _ = args.add(v.to_vec());
            }
            NativeBind::OwnedBytes(v) => {
                let _ = args.add(v.clone());
            }
            NativeBind::Date(d) => {
                let _ = args.add(*d);
            }
            NativeBind::DateTime(dt) => {
                let _ = args.add(*dt);
            }
            NativeBind::Decimal(dec) => {
                let _ = args.add(*dec);
            }
            NativeBind::Uuid(u) => {
                let _ = args.add(u.to_string());
            }
        }
        Ok(())
    }

    fn decode_row_json(row: &Self::Row) -> Result<serde_json::Value, sqlx::Error> {
        crate::row_decoder::try_mysql_row_to_json(row)
    }
}

pub(crate) async fn fetch_all_native_rows<DB>(
    pool: &sqlx::Pool<DB>,
    compiled_sql: &str,
    binds: &[NativeBind<'_>],
) -> Result<Vec<crate::row::Row>, sqlx::Error>
where
    DB: NativeBackend,
    for<'e> &'e sqlx::Pool<DB>: sqlx::Executor<'e, Database = DB>,
    for<'q> DB::Arguments<'q>: Default + sqlx::IntoArguments<'q, DB>,
{
    let mut args = <DB::Arguments<'_> as Default>::default();
    for b in binds {
        bind_native_value::<DB>(&mut args, b)?;
    }
    let rows = sqlx::query_with(compiled_sql, args).fetch_all(pool).await?;
    let mut out = Vec::with_capacity(rows.len());
    for r in &rows {
        out.push(crate::row::Row(DB::decode_row_json(r)?));
    }
    Ok(out)
}

pub(crate) async fn execute_native_mutation<DB>(
    pool: &sqlx::Pool<DB>,
    compiled_sql: &str,
    binds: &[NativeBind<'_>],
) -> Result<u64, sqlx::Error>
where
    DB: NativeBackend,
    for<'e> &'e sqlx::Pool<DB>: sqlx::Executor<'e, Database = DB>,
    for<'q> DB::Arguments<'q>: Default + sqlx::IntoArguments<'q, DB>,
    <DB as sqlx::Database>::QueryResult: crate::native::NativeQueryResultRows,
{
    let mut args = <DB::Arguments<'_> as Default>::default();
    for b in binds {
        bind_native_value::<DB>(&mut args, b)?;
    }
    let res = sqlx::query_with(compiled_sql, args).execute(pool).await?;
    Ok(crate::native::NativeQueryResultRows::rows_affected_u64(
        &res,
    ))
}

pub(crate) async fn fetch_optional_bytes_native<DB>(
    pool: &sqlx::Pool<DB>,
    compiled_sql: &str,
    binds: &[NativeBind<'_>],
) -> Result<Option<Vec<u8>>, sqlx::Error>
where
    DB: NativeBackend,
    for<'e> &'e sqlx::Pool<DB>: sqlx::Executor<'e, Database = DB>,
    for<'q> DB::Arguments<'q>: Default + sqlx::IntoArguments<'q, DB>,
    for<'r> Option<Vec<u8>>: sqlx::Decode<'r, DB> + sqlx::Type<DB>,
    usize: sqlx::ColumnIndex<DB::Row>,
{
    let mut args = <DB::Arguments<'_> as Default>::default();
    for b in binds {
        bind_native_value::<DB>(&mut args, b)?;
    }
    let maybe_row = sqlx::query_with(compiled_sql, args)
        .fetch_optional(pool)
        .await?;
    Ok(match maybe_row {
        Some(row) => sqlx::Row::try_get::<Option<Vec<u8>>, usize>(&row, 0)?,
        None => None,
    })
}

pub(crate) trait NativeQueryResultRows {
    fn rows_affected_u64(&self) -> u64;
}

#[cfg(feature = "sqlite")]
impl NativeQueryResultRows for sqlx::sqlite::SqliteQueryResult {
    fn rows_affected_u64(&self) -> u64 {
        self.rows_affected()
    }
}

#[cfg(feature = "postgres")]
impl NativeQueryResultRows for sqlx::postgres::PgQueryResult {
    fn rows_affected_u64(&self) -> u64 {
        self.rows_affected()
    }
}

#[cfg(feature = "mysql")]
impl NativeQueryResultRows for sqlx::mysql::MySqlQueryResult {
    fn rows_affected_u64(&self) -> u64 {
        self.rows_affected()
    }
}

#[cfg(feature = "sqlite")]
pub trait SqliteDecodeBound:
    for<'r> sqlx::Decode<'r, sqlx::Sqlite> + sqlx::Type<sqlx::Sqlite>
{
}
#[cfg(feature = "sqlite")]
impl<T: for<'r> sqlx::Decode<'r, sqlx::Sqlite> + sqlx::Type<sqlx::Sqlite>> SqliteDecodeBound for T {}
#[cfg(not(feature = "sqlite"))]
pub trait SqliteDecodeBound {}
#[cfg(not(feature = "sqlite"))]
impl<T> SqliteDecodeBound for T {}

#[cfg(feature = "postgres")]
pub trait PgDecodeBound:
    for<'r> sqlx::Decode<'r, sqlx::Postgres> + sqlx::Type<sqlx::Postgres>
{
}
#[cfg(feature = "postgres")]
impl<T: for<'r> sqlx::Decode<'r, sqlx::Postgres> + sqlx::Type<sqlx::Postgres>> PgDecodeBound for T {}
#[cfg(not(feature = "postgres"))]
pub trait PgDecodeBound {}
#[cfg(not(feature = "postgres"))]
impl<T> PgDecodeBound for T {}

#[cfg(feature = "mysql")]
pub trait MySqlDecodeBound:
    for<'r> sqlx::Decode<'r, sqlx::MySql> + sqlx::Type<sqlx::MySql>
{
}
#[cfg(feature = "mysql")]
impl<T: for<'r> sqlx::Decode<'r, sqlx::MySql> + sqlx::Type<sqlx::MySql>> MySqlDecodeBound for T {}
#[cfg(not(feature = "mysql"))]
pub trait MySqlDecodeBound {}
#[cfg(not(feature = "mysql"))]
impl<T> MySqlDecodeBound for T {}

#[cfg(feature = "any-fallback")]
pub trait AnyDecodeBound: for<'r> sqlx::Decode<'r, sqlx::Any> + sqlx::Type<sqlx::Any> {}
#[cfg(feature = "any-fallback")]
impl<T: for<'r> sqlx::Decode<'r, sqlx::Any> + sqlx::Type<sqlx::Any>> AnyDecodeBound for T {}
#[cfg(not(feature = "any-fallback"))]
pub trait AnyDecodeBound {}
#[cfg(not(feature = "any-fallback"))]
impl<T> AnyDecodeBound for T {}

/// Trait marker untuk tipe skalar yang dapat didekode dari backend aktif.
pub trait NativeScalarDecode:
    SqliteDecodeBound
    + PgDecodeBound
    + MySqlDecodeBound
    + AnyDecodeBound
    + Sized
    + Send
    + Unpin
    + 'static
{
}
impl<T> NativeScalarDecode for T where
    T: SqliteDecodeBound
        + PgDecodeBound
        + MySqlDecodeBound
        + AnyDecodeBound
        + Sized
        + Send
        + Unpin
        + 'static
{
}

pub(crate) async fn fetch_optional_scalar_native_binds<DB, O>(
    pool: &sqlx::Pool<DB>,
    sql: &str,
    binds: &[NativeBind<'_>],
) -> Result<Option<O>, sqlx::Error>
where
    DB: NativeBackend,
    for<'e> &'e sqlx::Pool<DB>: sqlx::Executor<'e, Database = DB>,
    for<'q> DB::Arguments<'q>: Default + sqlx::IntoArguments<'q, DB>,
    O: Sized + Send + Unpin,
    Option<O>: for<'r> sqlx::Decode<'r, DB> + sqlx::Type<DB>,
    usize: sqlx::ColumnIndex<DB::Row>,
{
    let mut args = <DB::Arguments<'_> as Default>::default();
    for b in binds {
        bind_native_value::<DB>(&mut args, b)?;
    }
    let maybe_row = sqlx::query_with(sql, args).fetch_optional(pool).await?;
    Ok(match maybe_row {
        Some(row) => sqlx::Row::try_get::<Option<O>, usize>(&row, 0)?,
        None => None,
    })
}

#[cfg(feature = "any-fallback")]
pub(crate) fn bind_any<'a>(args: &mut sqlx::any::AnyArguments<'a>, b: &NativeBind<'a>) {
    match b {
        NativeBind::Null => {
            let _ = args.add(Option::<i64>::None);
        }
        NativeBind::Bool(v) => {
            let _ = args.add(*v);
        }
        NativeBind::I32(v) => {
            let _ = args.add(*v);
        }
        NativeBind::I64(v) => {
            let _ = args.add(*v);
        }
        NativeBind::U64(v) => {
            if let Ok(i) = i64::try_from(*v) {
                let _ = args.add(i);
            } else {
                let _ = args.add(v.to_string());
            }
        }
        NativeBind::F64(v) => {
            let _ = args.add(*v);
        }
        NativeBind::Str(v) => {
            let _ = args.add(*v);
        }
        NativeBind::String(v) => {
            let _ = args.add(v.clone());
        }
        NativeBind::Bytes(v) => {
            let _ = args.add(*v);
        }
        NativeBind::OwnedBytes(v) => {
            let _ = args.add(v.clone());
        }
        NativeBind::Date(d) => {
            let _ = args.add(d.format("%Y-%m-%d").to_string());
        }
        NativeBind::DateTime(dt) => {
            let _ = args.add(dt.format("%Y-%m-%d %H:%M:%S%.f").to_string());
        }
        NativeBind::Decimal(dec) => {
            let _ = args.add(dec.to_string());
        }
        NativeBind::Uuid(u) => {
            let _ = args.add(u.to_string());
        }
    }
}

#[cfg(feature = "mssql")]
pub(crate) fn bind_mssql<'a>(query: &mut tiberius::Query<'a>, b: &'a NativeBind<'a>) {
    match b {
        NativeBind::Null => query.bind(Option::<i64>::None),
        NativeBind::Bool(v) => query.bind(*v),
        NativeBind::I32(v) => query.bind(*v),
        NativeBind::I64(v) => query.bind(*v),
        NativeBind::U64(v) => {
            if let Ok(i) = i64::try_from(*v) {
                query.bind(i);
            } else {
                query.bind(v.to_string());
            }
        }
        NativeBind::F64(v) => query.bind(*v),
        NativeBind::Str(v) => query.bind(*v),
        NativeBind::String(v) => query.bind(v.as_str()),
        NativeBind::Bytes(v) => query.bind(*v),
        NativeBind::OwnedBytes(v) => query.bind(v.as_slice()),
        NativeBind::Date(d) => query.bind(*d),
        NativeBind::DateTime(dt) => query.bind(*dt),
        NativeBind::Decimal(dec) => query.bind(dec.to_string()),
        NativeBind::Uuid(u) => query.bind(*u),
    }
}

/// Trait tipe kolom yang dapat diambil langsung melalui [`NativeQueryBuilder::value`].
pub trait NativeColumnValue: Sized {
    type Inner;

    #[cfg(feature = "mssql")]
    fn from_mssql_value(
        col: &str,
        val: crate::mssql_adapter::MssqlValue,
    ) -> Result<Option<Self::Inner>, sqlx::Error>;
}

impl NativeColumnValue for Vec<u8> {
    type Inner = Vec<u8>;

    #[cfg(feature = "mssql")]
    fn from_mssql_value(
        col: &str,
        val: crate::mssql_adapter::MssqlValue,
    ) -> Result<Option<Self::Inner>, sqlx::Error> {
        match val {
            crate::mssql_adapter::MssqlValue::Null => Ok(None),
            crate::mssql_adapter::MssqlValue::Bytes(b) => Ok(Some(b)),
            crate::mssql_adapter::MssqlValue::Text(s) => Ok(Some(s.into_bytes())),
            other => Err(sqlx::Error::Decode(
                format!("kolom `{}` diharapkan biner, dapat {:?}", col, other).into(),
            )),
        }
    }
}

impl NativeColumnValue for String {
    type Inner = String;

    #[cfg(feature = "mssql")]
    fn from_mssql_value(
        col: &str,
        val: crate::mssql_adapter::MssqlValue,
    ) -> Result<Option<Self::Inner>, sqlx::Error> {
        match val {
            crate::mssql_adapter::MssqlValue::Null => Ok(None),
            crate::mssql_adapter::MssqlValue::Text(s) => Ok(Some(s)),
            crate::mssql_adapter::MssqlValue::Int(i) => Ok(Some(i.to_string())),
            crate::mssql_adapter::MssqlValue::Float(f) => Ok(Some(f.to_string())),
            crate::mssql_adapter::MssqlValue::Decimal(d) => Ok(Some(d.to_string())),
            crate::mssql_adapter::MssqlValue::Uuid(u) => Ok(Some(u.to_string())),
            other => Err(sqlx::Error::Decode(
                format!("kolom `{}` diharapkan teks, dapat {:?}", col, other).into(),
            )),
        }
    }
}

impl NativeColumnValue for i64 {
    type Inner = i64;

    #[cfg(feature = "mssql")]
    fn from_mssql_value(
        col: &str,
        val: crate::mssql_adapter::MssqlValue,
    ) -> Result<Option<Self::Inner>, sqlx::Error> {
        match val {
            crate::mssql_adapter::MssqlValue::Null => Ok(None),
            crate::mssql_adapter::MssqlValue::Int(i) => Ok(Some(i)),
            other => Err(sqlx::Error::Decode(
                format!("kolom `{}` diharapkan i64, dapat {:?}", col, other).into(),
            )),
        }
    }
}

impl NativeColumnValue for i32 {
    type Inner = i32;

    #[cfg(feature = "mssql")]
    fn from_mssql_value(
        col: &str,
        val: crate::mssql_adapter::MssqlValue,
    ) -> Result<Option<Self::Inner>, sqlx::Error> {
        match val {
            crate::mssql_adapter::MssqlValue::Null => Ok(None),
            crate::mssql_adapter::MssqlValue::Int(i) => i32::try_from(i).map(Some).map_err(|_| {
                sqlx::Error::Decode(format!("kolom `{}` overflow i32: {}", col, i).into())
            }),
            other => Err(sqlx::Error::Decode(
                format!("kolom `{}` diharapkan i32, dapat {:?}", col, other).into(),
            )),
        }
    }
}

impl NativeColumnValue for f64 {
    type Inner = f64;

    #[cfg(feature = "mssql")]
    fn from_mssql_value(
        col: &str,
        val: crate::mssql_adapter::MssqlValue,
    ) -> Result<Option<Self::Inner>, sqlx::Error> {
        match val {
            crate::mssql_adapter::MssqlValue::Null => Ok(None),
            crate::mssql_adapter::MssqlValue::Float(f) => Ok(Some(f)),
            crate::mssql_adapter::MssqlValue::Int(i) => Ok(Some(i as f64)),
            other => Err(sqlx::Error::Decode(
                format!("kolom `{}` diharapkan f64, dapat {:?}", col, other).into(),
            )),
        }
    }
}

impl NativeColumnValue for bool {
    type Inner = bool;

    #[cfg(feature = "mssql")]
    fn from_mssql_value(
        col: &str,
        val: crate::mssql_adapter::MssqlValue,
    ) -> Result<Option<Self::Inner>, sqlx::Error> {
        match val {
            crate::mssql_adapter::MssqlValue::Null => Ok(None),
            crate::mssql_adapter::MssqlValue::Bool(b) => Ok(Some(b)),
            crate::mssql_adapter::MssqlValue::Int(i) => Ok(Some(i != 0)),
            other => Err(sqlx::Error::Decode(
                format!("kolom `{}` diharapkan bool, dapat {:?}", col, other).into(),
            )),
        }
    }
}

impl<U: NativeColumnValue> NativeColumnValue for Option<U> {
    type Inner = U::Inner;

    #[cfg(feature = "mssql")]
    fn from_mssql_value(
        col: &str,
        val: crate::mssql_adapter::MssqlValue,
    ) -> Result<Option<Self::Inner>, sqlx::Error> {
        U::from_mssql_value(col, val)
    }
}
