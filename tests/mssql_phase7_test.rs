#![cfg(feature = "mssql")]

use pakem_orm::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Clone, Default, PakemModel)]
#[pakem(table = "pegawai", crate = "::pakem_orm")]
pub struct Pegawai {
    #[primary_key]
    pub kd_pegawai: i32,
    pub nama: String,
    pub foto: Option<Vec<u8>>,
    pub gaji: Option<f64>,
    pub lahir: Option<String>,
    pub masuk: Option<String>,
}

/// WP0 Test Merah S2 (Container SQL Server): membaca `foto` (`VARBINARY(MAX)` / `IMAGE`)
/// lewat ORM saat ini masih mengembalikan `Null` karena `_ => Value::Null` di `row_to_json`.
#[tokio::test]
#[ignore = "Membutuhkan container SQL Server (profile test-db) / MSSQL_TEST_URL"]
async fn wp0_red_s2_mssql_reads_binary_foto_as_bytes_not_null() {
    let dsn = std::env::var("MSSQL_TEST_URL").unwrap_or_else(|_| {
        "mssql://sa:PakemStrong!Pass2026@127.0.0.1:1433/master?TrustServerCertificate=true"
            .to_string()
    });
    let pool = DatabasePool::connect(&dsn).await.unwrap();

    let row = Pegawai::native(&pool)
        .where_col(Pegawai::KD_PEGAWAI.eq(1))
        .first()
        .await
        .unwrap()
        .expect("pegawai #1 should exist");

    assert!(
        row.foto.is_some(),
        "foto VARBINARY(MAX) tidak boleh terbaca sebagai None/Null"
    );
}

/// WP0 Test Merah S4 (Container SQL Server): nilai berisi tanda kutip `'` tidak merusak query
/// ketika dieksekusi lewat query berparameter.
#[tokio::test]
#[ignore = "Membutuhkan container SQL Server (profile test-db) / MSSQL_TEST_URL"]
async fn wp0_red_s4_mssql_single_quote_value_does_not_break_query() {
    let dsn = std::env::var("MSSQL_TEST_URL").unwrap_or_else(|_| {
        "mssql://sa:PakemStrong!Pass2026@127.0.0.1:1433/master?TrustServerCertificate=true"
            .to_string()
    });
    let pool = DatabasePool::connect(&dsn).await.unwrap();

    let rows = Pegawai::native(&pool)
        .where_col(Pegawai::NAMA.eq("O'Connor; DROP TABLE pegawai;--"))
        .get()
        .await
        .unwrap();

    assert!(rows.is_empty());
}
