mod common;

use common::sqlite_pool;
use pakem_orm::cond::Value;
use pakem_orm::connection::DatabaseKind;
use pakem_orm::expr::{
    Expr, cast, coalesce, col, concat, len, lower, ltrim, rtrim, substr, trim, upper, val,
};
use pakem_orm::ident::{Ident, TableRef};

#[test]
fn test_ident_parser_cases() {
    let valid_cases = [
        ("a", false),
        ("t.c", false),
        ("dbo.users.kode", false),
        ("server.db.dbo.pegawai", false),
        ("[dbo].[users].[kode pegawai]", false),
        ("\"S\".\"T\"", false),
        ("`db`.`tabel`", false),
        ("[a]]b]", false),
        ("\"a\"\"b\"", false),
        ("t.*", true),
        ("[dbo].[t].*", true),
    ];
    for (input, allow_wildcard) in valid_cases {
        assert!(
            Ident::parse(input, allow_wildcard).is_ok(),
            "seharusnya valid: '{}' (wildcard={})",
            input,
            allow_wildcard
        );
    }

    let invalid_cases = [
        ("", false),
        ("a.b.c.d.e", false), // 5 bagian
        ("a;b", false),       // SQL injection semicolon
        ("a--", false),       // SQL comment injection
        ("a..b", false),      // bagian kosong
        (".a", false),        // diawali titik
        ("a.", false),        // diakhiri titik
        ("t.*", false),       // wildcard di luar SELECT
        ("*.id", true),       // wildcard bukan bagian terakhir
        ("[unclosed", false), // bracket tidak ditutup
    ];
    for (input, allow_wildcard) in invalid_cases {
        assert!(
            Ident::parse(input, allow_wildcard).is_err(),
            "seharusnya invalid: '{}' (wildcard={})",
            input,
            allow_wildcard
        );
    }
}

#[test]
fn test_expr_dialect_compilation() {
    let cast_v = cast("p.kd", "VARCHAR(50)");
    assert_eq!(
        cast_v.to_sql(DatabaseKind::Mssql).unwrap(),
        "CAST(p.kd AS VARCHAR(50))"
    );
    assert_eq!(
        cast_v.to_sql(DatabaseKind::Postgres).unwrap(),
        "CAST(p.kd AS VARCHAR(50))"
    );
    assert_eq!(
        cast_v.to_sql(DatabaseKind::MySql).unwrap(),
        "CAST(p.kd AS CHAR(50))"
    );
    assert_eq!(
        cast_v.to_sql(DatabaseKind::Sqlite).unwrap(),
        "CAST(p.kd AS TEXT)"
    );

    let cast_big = cast("p.kd", "BIGINT");
    assert_eq!(
        cast_big.to_sql(DatabaseKind::MySql).unwrap(),
        "CAST(p.kd AS SIGNED)"
    );
    assert_eq!(
        cast_big.to_sql(DatabaseKind::Sqlite).unwrap(),
        "CAST(p.kd AS INTEGER)"
    );

    let trim_e = trim("p.nama");
    assert_eq!(
        trim_e.to_sql(DatabaseKind::Mssql).unwrap(),
        "LTRIM(RTRIM(p.nama))"
    );
    assert_eq!(
        trim_e.to_sql(DatabaseKind::Postgres).unwrap(),
        "TRIM(p.nama)"
    );
    assert_eq!(
        rtrim("p.nama").to_sql(DatabaseKind::Mssql).unwrap(),
        "RTRIM(p.nama)"
    );
    assert_eq!(
        ltrim("p.nama").to_sql(DatabaseKind::Sqlite).unwrap(),
        "LTRIM(p.nama)"
    );
    assert_eq!(
        upper("p.nama").to_sql(DatabaseKind::Postgres).unwrap(),
        "UPPER(p.nama)"
    );
    assert_eq!(
        lower("p.nama").to_sql(DatabaseKind::Postgres).unwrap(),
        "LOWER(p.nama)"
    );
    assert_eq!(
        coalesce("p.nama", val("N/A"))
            .to_sql(DatabaseKind::Sqlite)
            .unwrap(),
        "COALESCE(p.nama, ?)"
    );
    assert_eq!(
        substr("p.nama", 1, 5).to_sql(DatabaseKind::Mssql).unwrap(),
        "SUBSTRING(p.nama, ?, ?)"
    );

    let len_e = len("p.nama");
    assert_eq!(len_e.to_sql(DatabaseKind::Mssql).unwrap(), "LEN(p.nama)");
    assert_eq!(
        len_e.to_sql(DatabaseKind::MySql).unwrap(),
        "CHAR_LENGTH(p.nama)"
    );
    assert_eq!(
        len_e.to_sql(DatabaseKind::Postgres).unwrap(),
        "LENGTH(p.nama)"
    );
    assert_eq!(
        len_e.to_sql(DatabaseKind::Sqlite).unwrap(),
        "LENGTH(p.nama)"
    );

    let concat_e = concat([col("a"), col("b")]);
    assert_eq!(concat_e.to_sql(DatabaseKind::Sqlite).unwrap(), "(a || b)");
    assert_eq!(
        concat_e.to_sql(DatabaseKind::Mssql).unwrap(),
        "CONCAT(a, b)"
    );
    assert_eq!(
        concat_e.to_sql(DatabaseKind::Postgres).unwrap(),
        "CONCAT(a, b)"
    );

    // Tipe di luar daftar putih menghasilkan Expr::Invalid
    let bad = cast("p.kd", "JSONB");
    assert!(matches!(bad, Expr::Invalid(_)));
    assert!(bad.to_sql(DatabaseKind::Sqlite).is_err());
}

#[test]
fn test_dialect_bounds_and_table_ref_aliases() {
    let four_part = Ident::parse("server.db.dbo.pegawai", false).unwrap();
    assert!(four_part.validate_for_dialect(DatabaseKind::Mssql).is_ok());
    assert!(
        four_part
            .validate_for_dialect(DatabaseKind::Postgres)
            .is_err()
    );
    assert!(four_part.validate_for_dialect(DatabaseKind::MySql).is_err());
    assert!(
        four_part
            .validate_for_dialect(DatabaseKind::Sqlite)
            .is_err()
    );

    let three_part = Ident::parse("dbo.users.id", false).unwrap();
    assert!(three_part.validate_for_dialect(DatabaseKind::Mssql).is_ok());
    assert!(
        three_part
            .validate_for_dialect(DatabaseKind::Postgres)
            .is_ok()
    );
    assert!(three_part.validate_for_dialect(DatabaseKind::MySql).is_ok());
    assert!(
        three_part
            .validate_for_dialect(DatabaseKind::Sqlite)
            .is_err()
    );

    let t1 = TableRef::parse("dbo.pegawai AS p").unwrap();
    assert_eq!(t1.from_sql(), "dbo.pegawai AS p");
    assert_eq!(t1.alias_or_table_sql(), "p");

    let t2 = TableRef::parse("[dbo].[pegawai] p").unwrap();
    assert_eq!(t2.from_sql(), "[dbo].[pegawai] AS p");
    assert_eq!(t2.alias_or_table_sql(), "p");
}

#[tokio::test]
async fn test_table_builder_alias_enforcement_bind_order_and_sqlite_execution() {
    let pool = sqlite_pool().await;
    let tx = pool.begin().await.unwrap();

    // 1. Bind order: SELECT -> JOIN -> WHERE -> ORDER BY
    let (sql, binds) = tx
        .table("users AS u")
        .select_expr(coalesce("u.name", val("Anon")), "disp_name")
        .left_join(
            "profiles AS pr",
            cast("pr.user_id", "VARCHAR(50)"),
            cast("u.id", "VARCHAR(50)"),
        )
        .on_raw("pr.kode_pegawai != ?", [Value::Text("NONE".into())])
        .where_expr(trim("u.status"), "=", val("active"))
        .order_by_expr(coalesce("pr.kode_pegawai", val("ZZZ")), "ASC")
        .to_sql_with_bindings()
        .unwrap();

    assert!(
        sql.contains("SELECT COALESCE(u.name, ?) AS disp_name FROM users AS u LEFT JOIN profiles AS pr ON CAST(pr.user_id AS TEXT) = CAST(u.id AS TEXT) AND pr.kode_pegawai != ? WHERE TRIM(u.status) = ? ORDER BY COALESCE(pr.kode_pegawai, ?) ASC"),
        "sql was: {sql}"
    );
    assert_eq!(
        binds,
        vec![
            Value::Text("Anon".into()),
            Value::Text("NONE".into()),
            Value::Text("active".into()),
            Value::Text("ZZZ".into()),
        ]
    );

    // 2. Alias consistency error: `posts AS p` lalu merujuk `posts.title`
    let alias_err = tx
        .table("users AS u")
        .select("u.id, posts.title")
        .left_join("posts AS p", "p.user_id", "u.id")
        .to_sql()
        .unwrap_err()
        .to_string();
    assert!(
        alias_err.contains("posts") && alias_err.contains("p"),
        "alias error was: {alias_err}"
    );

    // 3. Invalid cast whitelist ditolak saat .to_sql() & .get()
    let bad_cast = tx
        .table("users AS u")
        .select_expr(cast("u.id", "MONEY_BAD"), "x")
        .to_sql();
    assert!(bad_cast.is_err());

    // 4. Eksekusi nyata di SQLite in-memory dengan cast + trim + lower
    let rows = tx
        .table("users AS u")
        .select_expr(trim("pr.kode_pegawai"), "kode")
        .left_join(
            "profiles AS pr",
            cast("pr.user_id", "VARCHAR(20)"),
            cast("u.id", "VARCHAR(20)"),
        )
        .where_expr(lower("u.name"), "=", val("b"))
        .get()
        .await
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].string("kode").unwrap(), "PEG001");

    tx.rollback().await.unwrap();
}
