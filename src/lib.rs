pub mod audit;
pub mod cond;
pub mod connection;
pub mod expr;
pub mod facade;
pub mod factory;
pub mod faker;
pub mod grammar;
pub mod ident;
pub mod migration;
pub mod model;
pub mod mssql_adapter;
pub mod native;
pub mod observer;
pub mod orm;
pub mod row;
pub mod row_decoder;
pub mod schema;
pub mod seeder;
pub mod transaction;
pub mod typed;

pub use audit::{Audit, AuditLog, AuditRecordBuilder};
pub use connection::{DatabaseKind, DatabasePool, Db};
pub use expr::{
    cast, coalesce, col, concat, len, lower, ltrim, rtrim, string_agg, substr, trim, upper, val,
    Expr, Func, SqlType, VarcharLen,
};
pub use facade::{compile_raw_placeholders, IntoRawBinds, RawQueryBuilder, DB};
pub use factory::{Factory, FactoryBuilder, HasFactory};
pub use faker::Faker;
pub use model::{IntoForeignKey, Model};
pub use native::{batch_load_belongs_to, batch_load_has_many, IntoNativeBind, NativeBind, NativeQueryBuilder};
pub use observer::{AutoHash, AutoSlug, ModelLifecycle, Observer};
pub use orm::{CursorPaginator, LengthAwarePaginator, OrmResult, QueryBuilder, RelationFilter};
pub use row::{serde_helpers as serde, Row};
pub use seeder::{call_seeder, DatabaseSeeder, Seeder, SeederRegistry};
pub use transaction::{TableQueryBuilder, Transaction};
pub use typed::{Column, ColumnValue, Condition, Order};

pub use pakem_derive::PakemModel;
pub use sqlx;
#[cfg(feature = "pg-fast")]
pub use tokio_postgres;

/// Re-export struktur modul `database` agar `#[pakem(crate = "::pakem_orm")]` dan
/// `#[pakem(crate = "::pakem")]` memakai layout path yang identik.
pub mod database {
    pub use crate::{
        audit, cond, connection, expr, facade, factory, faker, grammar, ident, migration, model,
        mssql_adapter, native, observer, orm, row, row_decoder, schema, seeder, transaction,
        typed,
    };
}

pub mod prelude {
    pub use crate::audit::{Audit, AuditLog, AuditRecordBuilder};
    pub use crate::cond::{Compiled, Cond, Ident, Joiner, Op, SubQuery, Value};
    pub use crate::connection::{DatabaseKind, DatabasePool, Db};
    pub use crate::expr::{
        cast, coalesce, col, concat, len, lower, ltrim, rtrim, substr, trim, upper, val, Expr,
        Func, SqlType, VarcharLen,
    };
    pub use crate::facade::DB;
    pub use crate::factory::{Factory, FactoryBuilder, HasFactory};
    pub use crate::faker::Faker;
    pub use crate::model::{IntoForeignKey, Model};
    pub use crate::native::{
        batch_load_belongs_to, batch_load_has_many, IntoNativeBind, NativeQueryBuilder,
    };
    pub use crate::observer::{AutoHash, AutoSlug, ModelLifecycle, Observer};
    pub use crate::orm::{CursorPaginator, LengthAwarePaginator, OrmResult, QueryBuilder, RelationFilter};
    pub use crate::row::Row;
    pub use crate::seeder::{call_seeder, DatabaseSeeder, Seeder, SeederRegistry};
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
#[macro_export]
macro_rules! __pakem_if_sqlite {
    ($($tt:tt)*) => { $($tt)* };
}
#[cfg(not(feature = "sqlite"))]
#[macro_export]
macro_rules! __pakem_if_sqlite {
    ($($tt:tt)*) => {};
}

#[cfg(feature = "postgres")]
#[macro_export]
macro_rules! __pakem_if_postgres {
    ($($tt:tt)*) => { $($tt)* };
}
#[cfg(not(feature = "postgres"))]
#[macro_export]
macro_rules! __pakem_if_postgres {
    ($($tt:tt)*) => {};
}

#[cfg(feature = "pg-fast")]
#[macro_export]
macro_rules! __pakem_if_pg_fast {
    ($($tt:tt)*) => { $($tt)* };
}
#[cfg(not(feature = "pg-fast"))]
#[macro_export]
macro_rules! __pakem_if_pg_fast {
    ($($tt:tt)*) => {};
}

#[cfg(feature = "mysql")]
#[macro_export]
macro_rules! __pakem_if_mysql {
    ($($tt:tt)*) => { $($tt)* };
}
#[cfg(not(feature = "mysql"))]
#[macro_export]
macro_rules! __pakem_if_mysql {
    ($($tt:tt)*) => {};
}
