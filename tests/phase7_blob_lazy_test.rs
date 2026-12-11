use pakem_orm::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Clone, Default, PakemModel)]
#[pakem(table = "pegawai_lazy", crate = "::pakem_orm")]
pub struct PegawaiLazy {
    #[primary_key]
    pub kd_pegawai: i64,
    pub nama: String,
    #[pakem(lazy)]
    pub foto: Option<Vec<u8>>,
}

#[tokio::test]
async fn wp3_lazy_column_excluded_from_default_select_and_loaded_via_value_and_blob_len() {
    let pool = DatabasePool::connect("sqlite:file:phase7_lazy_test?mode=memory&cache=shared")
        .await
        .unwrap();

    pool.execute_raw(
        r#"
        CREATE TABLE pegawai_lazy (
            kd_pegawai INTEGER PRIMARY KEY AUTOINCREMENT,
            nama TEXT NOT NULL,
            foto BLOB
        )
        "#,
    )
    .await
    .unwrap();

    let png_bytes: Vec<u8> = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
    let p1 = PegawaiLazy {
        kd_pegawai: 0,
        nama: "Budi".to_string(),
        foto: Some(png_bytes.clone()),
    };
    let id1 = p1.save(&pool).await.unwrap();

    let p2 = PegawaiLazy {
        kd_pegawai: 0,
        nama: "Siti".to_string(),
        foto: None,
    };
    let id2 = p2.save(&pool).await.unwrap();

    // 1. #[pakem(lazy)] kolom `foto` TIDAK ikut dalam SELECT bawaan to_sql()
    let sql = PegawaiLazy::native(&pool).to_sql();
    assert!(
        !sql.contains("foto"),
        "kolom lazy tidak boleh ikut SELECT bawaan: {}",
        sql
    );
    assert_eq!(PegawaiLazy::LAZY_COLUMNS, &["foto"]);

    // 2. get() mengisi field lazy dengan Default (None) tanpa mengangkut BLOB
    let fetched = PegawaiLazy::native(&pool)
        .where_col(PegawaiLazy::KD_PEGAWAI.eq(id1))
        .first()
        .await
        .unwrap()
        .unwrap();
    assert_eq!(fetched.nama, "Budi");
    assert_eq!(fetched.foto, None);

    // 3. value(PegawaiLazy::FOTO) mengambil Option<Vec<u8>> bertipe
    let loaded_foto: Option<Vec<u8>> = PegawaiLazy::native(&pool)
        .where_col(PegawaiLazy::KD_PEGAWAI.eq(id1))
        .value(PegawaiLazy::FOTO)
        .await
        .unwrap();
    assert_eq!(loaded_foto.as_deref(), Some(png_bytes.as_slice()));

    // 4. blob_len(PegawaiLazy::FOTO) mengembalikan panjang byte, dan None untuk NULL
    let len1 = PegawaiLazy::native(&pool)
        .where_col(PegawaiLazy::KD_PEGAWAI.eq(id1))
        .blob_len(PegawaiLazy::FOTO)
        .await
        .unwrap();
    assert_eq!(len1, Some(png_bytes.len() as i64));

    let len2 = PegawaiLazy::native(&pool)
        .where_col(PegawaiLazy::KD_PEGAWAI.eq(id2))
        .blob_len(PegawaiLazy::FOTO)
        .await
        .unwrap();
    assert_eq!(len2, None);
}

#[test]
fn wp3_row_bytes_opt_bytes_and_base64_decode_both_array_and_base64() {
    let raw = vec![0xFF_u8, 0xD8, 0xFF, 0xE0];
    let row_b64 = pakem_orm::Row(serde_json::json!({
        "foto": "/9j/4A==",
        "kosong": null
    }));
    assert_eq!(row_b64.bytes("foto").unwrap(), raw);
    assert_eq!(row_b64.opt_bytes("foto").as_deref(), Some(raw.as_slice()));
    assert_eq!(row_b64.base64("foto").unwrap(), "/9j/4A==");
    assert_eq!(row_b64.opt_bytes("kosong"), None);
    assert!(row_b64.bytes("kosong").is_err());

    let row_arr = pakem_orm::Row(serde_json::json!({
        "foto": [0x89, 0x50, 0x4E, 0x47]
    }));
    assert_eq!(row_arr.bytes("foto").unwrap(), vec![0x89, 0x50, 0x4E, 0x47]);
    assert_eq!(row_arr.base64("foto").unwrap(), "iVBORw==");
}
