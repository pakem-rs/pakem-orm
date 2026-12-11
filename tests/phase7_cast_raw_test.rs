use pakem_derive::PakemModel;
use pakem_orm::{DB, DatabaseKind, DatabasePool, Expr, NativeBind, compile_raw_placeholders};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PakemModel)]
#[pakem(table = "pegawai", crate = "::pakem_orm")]
struct PegawaiCast {
    pub id: i64,
    pub kd_pegawai: String,
    pub nama: String,
    #[pakem(lazy)]
    pub foto: Option<Vec<u8>>,
}

#[test]
fn wp4_compile_cast_column_and_expr_conversions() {
    let _cond = PegawaiCast::KD_PEGAWAI.cast("VARCHAR(50)").eq("001");
    let _expr_col: Expr = PegawaiCast::KD_PEGAWAI.into();
    let _expr_cast: Expr = PegawaiCast::KD_PEGAWAI.cast("VARCHAR(50)").into();
}

#[test]
fn wp5_compile_raw_placeholders_skips_strings_and_comments() {
    let sql =
        "SELECT '?' AS literal, /* why? */ kd -- comment ?\nFROM pegawai WHERE id = ? AND kd = ?";

    let mssql = compile_raw_placeholders(sql, DatabaseKind::Mssql);
    assert_eq!(
        mssql,
        "SELECT '?' AS literal, /* why? */ kd -- comment ?\nFROM pegawai WHERE id = @P1 AND kd = @P2"
    );

    let pg = compile_raw_placeholders(sql, DatabaseKind::Postgres);
    assert_eq!(
        pg,
        "SELECT '?' AS literal, /* why? */ kd -- comment ?\nFROM pegawai WHERE id = $1 AND kd = $2"
    );

    let sqlite = compile_raw_placeholders(sql, DatabaseKind::Sqlite);
    assert_eq!(sqlite, sql);

    // Escaped single quotes inside string literal should also keep `?` intact
    let escaped = "SELECT 'it''s ? ok' FROM t WHERE a = ?";
    assert_eq!(
        compile_raw_placeholders(escaped, DatabaseKind::Mssql),
        "SELECT 'it''s ? ok' FROM t WHERE a = @P1"
    );
}

#[tokio::test]
async fn wp4_wp5_sqlite_cast_raw_exec_and_bytes() {
    #[cfg(feature = "any-fallback")]
    sqlx::any::install_default_drivers();
    let pool = DatabasePool::connect("sqlite:file:phase7_cast_raw_test?mode=memory&cache=shared")
        .await
        .expect("connect sqlite memory");

    DB::exec(
        &pool,
        "CREATE TABLE pegawai (id INTEGER PRIMARY KEY AUTOINCREMENT, kd_pegawai TEXT NOT NULL, nama TEXT NOT NULL, foto BLOB)",
        (),
    )
    .await
    .expect("create table");

    let foto_bytes: Vec<u8> = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
    let affected = DB::exec(
        &pool,
        "INSERT INTO pegawai (kd_pegawai, nama, foto) VALUES (?, ?, ?)",
        [
            NativeBind::Str("PG-001"),
            NativeBind::Str("O'Brien; -- DROP TABLE pegawai;"),
            NativeBind::Bytes(&foto_bytes),
        ],
    )
    .await
    .expect("insert row");
    assert_eq!(affected, 1);

    // WP4: Column::cast via Eloquent QueryBuilder
    let via_eloquent = PegawaiCast::query(&pool)
        .where_col(PegawaiCast::KD_PEGAWAI.cast("VARCHAR(50)").eq("PG-001"))
        .get()
        .await
        .expect("eloquent cast query");
    assert_eq!(via_eloquent.len(), 1);
    assert_eq!(via_eloquent[0].nama, "O'Brien; -- DROP TABLE pegawai;");

    // WP4: Column::cast via NativeQueryBuilder
    let via_native = PegawaiCast::native(&pool)
        .where_col(PegawaiCast::KD_PEGAWAI.cast("VARCHAR(50)").like("PG-%"))
        .get()
        .await
        .expect("native cast query");
    assert_eq!(via_native.len(), 1);
    assert_eq!(via_native[0].kd_pegawai, "PG-001");

    // WP4: Invalid cast type must be rejected safely
    let invalid_cast = PegawaiCast::query(&pool)
        .where_col(
            PegawaiCast::KD_PEGAWAI
                .cast("VARCHAR(50); DROP TABLE pegawai")
                .eq("PG-001"),
        )
        .get()
        .await;
    assert!(invalid_cast.is_err());

    // WP5: DB::raw scalar & model deserialization & value_bytes
    let nama = DB::raw(
        &pool,
        "SELECT nama FROM pegawai WHERE kd_pegawai = ?",
        ["PG-001"],
    )
    .value_string()
    .await
    .expect("value_string");
    assert_eq!(nama.as_deref(), Some("O'Brien; -- DROP TABLE pegawai;"));

    let total = DB::raw(&pool, "SELECT COUNT(*) AS total FROM pegawai", ())
        .value_int()
        .await
        .expect("value_int");
    assert_eq!(total, Some(1));

    let fetched_foto = DB::raw(
        &pool,
        "SELECT foto FROM pegawai WHERE kd_pegawai = ?",
        ["PG-001"],
    )
    .value_bytes()
    .await
    .expect("value_bytes");
    assert_eq!(fetched_foto.as_deref(), Some(foto_bytes.as_slice()));

    #[derive(Debug, Deserialize)]
    struct PegawaiMini {
        kd_pegawai: String,
        nama: String,
    }
    let mini: Option<PegawaiMini> = DB::raw(
        &pool,
        "SELECT kd_pegawai, nama FROM pegawai WHERE nama = ?",
        ["O'Brien; -- DROP TABLE pegawai;"],
    )
    .first_as()
    .await
    .expect("first_as");
    let mini = mini.expect("expected row");
    assert_eq!(mini.kd_pegawai, "PG-001");
    assert_eq!(mini.nama, "O'Brien; -- DROP TABLE pegawai;");

    // DB::proc on SQLite returns explicit Configuration error
    let proc_err = DB::proc(&pool, "dbo.sp_test", [1i64]).await;
    assert!(proc_err.is_err());
}
