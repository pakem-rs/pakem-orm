pub mod ambient;
pub mod audit;
pub mod cond;
pub mod connection;
pub mod expr;
pub mod facade;
pub mod factory;
pub mod faker;
pub mod grammar;
pub mod ident;
#[cfg(feature = "any-fallback")]
pub mod migration;
pub mod model;
pub mod mssql_adapter;
pub mod native;
pub mod observer;
pub mod orm;
pub mod pivot;
pub mod row;
pub mod row_decoder;
pub mod schema;
pub mod search;
pub mod seeder;
pub mod transaction;
pub mod typed;

pub use ambient::{
    TxHook, current_tx, run_transactional_on, tx_on_commit, tx_on_rollback,
    warn_if_ambient_tx_write,
};
pub use audit::{Audit, AuditLog, AuditRecordBuilder};
pub use connection::{DatabaseKind, DatabasePool, Db, PoolConfig};
pub use expr::{
    Expr, Func, SqlType, VarcharLen, cast, coalesce, col, concat, len, lower, ltrim, rtrim,
    string_agg, substr, trim, upper, val,
};
pub use facade::{DB, IntoRawBinds, RawQueryBuilder, compile_raw_placeholders};
pub use factory::{Factory, FactoryBuilder, HasFactory};
pub use faker::Faker;
pub use model::{IntoForeignKey, Model};
pub use native::{
    IntoNativeBind, NativeBind, NativeQueryBuilder, batch_load_belongs_to, batch_load_has_many,
};
pub use observer::{AutoHash, AutoSlug, ModelLifecycle, Observer};
pub use orm::{
    CursorPaginator, LengthAwarePaginator, OrmResult, PublishStats, QueryBuilder, RelationFilter,
};
pub use pivot::{PivotSync, SyncReport, find_or_create_by_names};
pub use row::{Row, serde_helpers as serde};
pub use search::{Search, SearchMode};
pub use seeder::{DatabaseSeeder, Seeder, SeederRegistry, call_seeder};
pub use transaction::{TableQueryBuilder, Transaction};
pub use typed::{Column, ColumnValue, Condition, Order};

pub use pakem_derive::PakemModel;
pub use sqlx;
#[cfg(feature = "pg-fast")]
pub use tokio_postgres;

/// Re-export struktur modul `database` agar `#[pakem(crate = "::pakem_orm")]` dan
/// `#[pakem(crate = "::pakem")]` memakai layout path yang identik.
pub mod database {
    #[cfg(feature = "any-fallback")]
    pub use crate::migration;
    pub use crate::{
        ambient, audit, cond, connection, expr, facade, factory, faker, grammar, ident, model,
        mssql_adapter, native, observer, orm, pivot, row, row_decoder, schema, seeder,
        transaction, typed,
    };
}

pub mod prelude {
    pub use crate::ambient::{
        TxHook, current_tx, run_transactional_on, tx_on_commit, tx_on_rollback,
    };
    pub use crate::audit::{Audit, AuditLog, AuditRecordBuilder};
    pub use crate::cond::{Compiled, Cond, Ident, Joiner, Op, SubQuery, Value};
    pub use crate::connection::{DatabaseKind, DatabasePool, Db, PoolConfig};
    pub use crate::expr::{
        Expr, Func, SqlType, VarcharLen, cast, coalesce, col, concat, len, lower, ltrim, rtrim,
        substr, trim, upper, val,
    };
    pub use crate::facade::DB;
    pub use crate::factory::{Factory, FactoryBuilder, HasFactory};
    pub use crate::faker::Faker;
    pub use crate::model::{IntoForeignKey, Model};
    pub use crate::native::{
        IntoNativeBind, NativeQueryBuilder, batch_load_belongs_to, batch_load_has_many,
    };
    pub use crate::observer::{AutoHash, AutoSlug, ModelLifecycle, Observer};
    pub use crate::orm::{
        CursorPaginator, LengthAwarePaginator, OrmResult, PublishStats, QueryBuilder,
        RelationFilter,
    };
    pub use crate::pivot::{PivotSync, SyncReport, find_or_create_by_names};
    pub use crate::row::Row;
    pub use crate::seeder::{DatabaseSeeder, Seeder, SeederRegistry, call_seeder};
    pub use crate::transaction::{TableQueryBuilder, Transaction};
    pub use crate::typed::{Column, ColumnValue, Condition, Order};
    pub use pakem_derive::PakemModel;
}

#[doc(hidden)]
pub mod __private {
    pub use crate::database;
    pub use async_trait;
    pub use sqlx;
}

#[cfg(feature = "sqlite")]
#[doc(hidden)]
#[macro_export]
macro_rules! __pakem_if_sqlite {
    ($($tt:tt)*) => { $($tt)* };
}
#[cfg(not(feature = "sqlite"))]
#[doc(hidden)]
#[macro_export]
macro_rules! __pakem_if_sqlite {
    ($($tt:tt)*) => {};
}

#[cfg(feature = "postgres")]
#[doc(hidden)]
#[macro_export]
macro_rules! __pakem_if_postgres {
    ($($tt:tt)*) => { $($tt)* };
}
#[cfg(not(feature = "postgres"))]
#[doc(hidden)]
#[macro_export]
macro_rules! __pakem_if_postgres {
    ($($tt:tt)*) => {};
}

#[cfg(feature = "pg-fast")]
#[doc(hidden)]
#[macro_export]
macro_rules! __pakem_if_pg_fast {
    ($($tt:tt)*) => { $($tt)* };
}
#[cfg(not(feature = "pg-fast"))]
#[doc(hidden)]
#[macro_export]
macro_rules! __pakem_if_pg_fast {
    ($($tt:tt)*) => {};
}

#[cfg(feature = "mysql")]
#[doc(hidden)]
#[macro_export]
macro_rules! __pakem_if_mysql {
    ($($tt:tt)*) => { $($tt)* };
}
#[cfg(not(feature = "mysql"))]
#[doc(hidden)]
#[macro_export]
macro_rules! __pakem_if_mysql {
    ($($tt:tt)*) => {};
}

#[cfg(feature = "any-fallback")]
#[doc(hidden)]
#[macro_export]
macro_rules! __pakem_if_any_fallback {
    ($($tt:tt)*) => { $($tt)* };
}
#[cfg(not(feature = "any-fallback"))]
#[doc(hidden)]
#[macro_export]
macro_rules! __pakem_if_any_fallback {
    ($($tt:tt)*) => {};
}

#[cfg(not(feature = "any-fallback"))]
#[doc(hidden)]
#[macro_export]
macro_rules! __pakem_if_not_any_fallback {
    ($($tt:tt)*) => { $($tt)* };
}
#[cfg(feature = "any-fallback")]
#[doc(hidden)]
#[macro_export]
macro_rules! __pakem_if_not_any_fallback {
    ($($tt:tt)*) => {};
}
