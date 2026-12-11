#[path = "compat/mod.rs"]
mod compat;

#[path = "compat/types_sqlite.rs"]
mod types_sqlite;

#[cfg(feature = "mysql-tests")]
#[path = "compat/types_mysql.rs"]
mod types_mysql;

#[cfg(feature = "pg-tests")]
#[path = "compat/types_pg.rs"]
mod types_pg;

#[cfg(feature = "mssql-tests")]
#[path = "compat/types_mssql.rs"]
mod types_mssql;
