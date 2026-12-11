use super::connection::DatabasePool;
use super::orm::QueryBuilder;
use async_trait::async_trait;

/// Trait yang wajib diimplementasikan oleh setiap Model.
///
/// Menyediakan interface CRUD async yang seragam.
/// Implementasi detail query ada di masing-masing struct model.
///
/// # Contoh
/// ```rust,ignore
/// let user = User::find(&pool, 1).await?;
/// let all  = User::all(&pool).await?;
/// ```
#[cfg(feature = "any-fallback")]
pub trait ModelAnyRowCompat: for<'r> sqlx::FromRow<'r, sqlx::any::AnyRow> {}
#[cfg(feature = "any-fallback")]
impl<T: for<'r> sqlx::FromRow<'r, sqlx::any::AnyRow>> ModelAnyRowCompat for T {}

#[cfg(not(feature = "any-fallback"))]
pub trait ModelAnyRowCompat {}
#[cfg(not(feature = "any-fallback"))]
impl<T> ModelAnyRowCompat for T {}

#[async_trait]
pub trait Model:
    Sized + Send + Sync + ModelAnyRowCompat + Unpin + serde::de::DeserializeOwned
{
    /// Nama tabel di database (konstanta compile-time)
    const TABLE: &'static str;

    /// Apakah model ini mengaktifkan Soft Deletes (kolom deleted_at)
    const HAS_SOFT_DELETES: bool = false;

    /// Daftar nama kolom valid milik model (diisi oleh `#[derive(PakemModel)]`)
    const COLUMNS: &'static [&'static str] = &[];

    /// Daftar kolom lazy (`#[pakem(lazy)]`) yang dikeluarkan dari `SELECT` bawaan.
    const LAZY_COLUMNS: &'static [&'static str] = &[];

    /// Nilai primary key record ini
    fn primary_key(&self) -> i64 {
        0
    }

    /// Ambil satu record berdasarkan primary key.
    /// Mengembalikan error jika tidak ditemukan.
    async fn find(pool: &DatabasePool, id: i64) -> Result<Self, sqlx::Error>;

    /// Ambil semua record yang aktif (bukan soft-deleted).
    async fn all(pool: &DatabasePool) -> Result<Vec<Self>, sqlx::Error>;

    /// Simpan record ini ke database.
    /// Mengembalikan `last_insert_rowid` jika sukses.
    async fn save(&self, pool: &DatabasePool) -> Result<i64, sqlx::Error>;

    /// Soft delete — set `deleted_at = NOW()` tanpa menghapus baris.
    async fn delete(pool: &DatabasePool, id: i64) -> Result<bool, sqlx::Error>;

    /// Kembalikan daftar kolom yang di-select secara aman sesuai dialect database.
    /// Override otomatis dihasilkan oleh #[derive(PakemModel)].
    fn select_clause(_kind: super::connection::DatabaseKind) -> &'static str {
        "*"
    }

    /// Decode satu baris `SqliteRow` berdasarkan posisi kolom (di-generate oleh `#[derive(PakemModel)]`).
    #[cfg(feature = "sqlite")]
    fn from_sqlite_row(_row: &sqlx::sqlite::SqliteRow) -> Result<Self, sqlx::Error> {
        Err(sqlx::Error::Protocol(
            "Model::from_sqlite_row belum diimplementasikan (gunakan #[derive(PakemModel)])".into(),
        ))
    }

    /// Decode satu baris `PgRow` berdasarkan posisi kolom (di-generate oleh `#[derive(PakemModel)]`).
    #[cfg(feature = "postgres")]
    fn from_pg_row(_row: &sqlx::postgres::PgRow) -> Result<Self, sqlx::Error> {
        Err(sqlx::Error::Protocol(
            "Model::from_pg_row belum diimplementasikan (gunakan #[derive(PakemModel)])".into(),
        ))
    }

    /// Decode satu baris `tokio_postgres::Row` berdasarkan posisi kolom (di-generate oleh `#[derive(PakemModel)]`).
    #[cfg(feature = "pg-fast")]
    fn from_tokio_pg_row(_row: &tokio_postgres::Row) -> Result<Self, tokio_postgres::Error> {
        unreachable!(
            "Model::from_tokio_pg_row belum diimplementasikan (gunakan #[derive(PakemModel)])"
        )
    }

    /// Decode satu baris `MySqlRow` berdasarkan posisi kolom (di-generate oleh `#[derive(PakemModel)]`).
    #[cfg(feature = "mysql")]
    fn from_mysql_row(_row: &sqlx::mysql::MySqlRow) -> Result<Self, sqlx::Error> {
        Err(sqlx::Error::Protocol(
            "Model::from_mysql_row belum diimplementasikan (gunakan #[derive(PakemModel)])".into(),
        ))
    }

    /// Decode satu baris `AnyRow` secara toleran (di-generate oleh `#[derive(PakemModel)]`).
    #[cfg(feature = "any-fallback")]
    fn from_any_row(row: &sqlx::any::AnyRow) -> Result<Self, sqlx::Error> {
        <Self as sqlx::FromRow<'_, sqlx::any::AnyRow>>::from_row(row)
    }

    /// Decode satu baris `tiberius::Row` untuk MSSQL (di-generate oleh `#[derive(PakemModel)]` atau fallback `row_to_model`).
    #[cfg(feature = "mssql")]
    fn from_mssql_row(row: &tiberius::Row) -> Result<Self, sqlx::Error> {
        crate::mssql_adapter::row_to_model::<Self>(row)
    }

    /// Inisialisasi QueryBuilder untuk model ini.
    fn query(pool: &DatabasePool) -> QueryBuilder<'_, Self> {
        let mut b = QueryBuilder::new(pool, Self::TABLE).with_allowed_columns(Self::COLUMNS);
        b.has_soft_deletes = Self::HAS_SOFT_DELETES;
        let clause = Self::select_clause(pool.kind);
        if clause != "*" {
            b = b.with_default_select(clause);
        }
        b
    }

    /// Inisialisasi NativeQueryBuilder (eksekusi langsung pada `SqlitePool`/`PgPool`/`MySqlPool`
    /// dengan positional `FromRow` decode, tanpa `sqlx::Any`).
    fn native(pool: &DatabasePool) -> super::native::NativeQueryBuilder<'_, Self> {
        super::native::NativeQueryBuilder::new(pool)
    }

    /// Shortcut query WHERE column = value
    fn where_eq<'a, V>(pool: &'a DatabasePool, column: &'a str, value: V) -> QueryBuilder<'a, Self>
    where
        V: Into<crate::cond::Value>,
    {
        Self::query(pool).where_eq(column, value)
    }

    /// Shortcut query WHERE column LIKE pattern
    fn where_like<'a, V>(
        pool: &'a DatabasePool,
        column: &'a str,
        pattern: V,
    ) -> QueryBuilder<'a, Self>
    where
        V: Into<crate::cond::Value>,
    {
        Self::query(pool).where_like(column, pattern)
    }

    /// Shortcut query WHERE column IS NULL
    fn where_null<'a>(pool: &'a DatabasePool, column: &'a str) -> QueryBuilder<'a, Self> {
        Self::query(pool).where_null(column)
    }

    /// Shortcut query WHERE column IS NOT NULL
    fn where_not_null<'a>(pool: &'a DatabasePool, column: &'a str) -> QueryBuilder<'a, Self> {
        Self::query(pool).where_not_null(column)
    }

    /// Shortcut ORDER BY created_at DESC
    fn latest<'a>(pool: &'a DatabasePool) -> QueryBuilder<'a, Self> {
        Self::query(pool).latest()
    }

    /// Shortcut ORDER BY created_at ASC
    fn oldest<'a>(pool: &'a DatabasePool) -> QueryBuilder<'a, Self> {
        Self::query(pool).oldest()
    }

    /// Shortcut query WHERE EXISTS relasi (Laravel: Model::whereHas)
    fn where_has<'a>(
        pool: &'a DatabasePool,
        relation_table: &'a str,
        foreign_key: &'a str,
        local_key: &'a str,
    ) -> QueryBuilder<'a, Self> {
        Self::query(pool).where_has(relation_table, foreign_key, local_key)
    }

    /// Shortcut query WHERE NOT EXISTS relasi (Laravel: Model::whereDoesntHave)
    fn where_doesnt_have<'a>(
        pool: &'a DatabasePool,
        relation_table: &'a str,
        foreign_key: &'a str,
        local_key: &'a str,
    ) -> QueryBuilder<'a, Self> {
        Self::query(pool).where_doesnt_have(relation_table, foreign_key, local_key)
    }

    /// Hitung total record aktif di database
    async fn count(pool: &DatabasePool) -> Result<i64, sqlx::Error> {
        Self::query(pool).count().await
    }

    /// Ambil data terpaginasi langsung dari Model
    async fn paginate(
        pool: &DatabasePool,
        page: usize,
        per_page: usize,
    ) -> Result<super::orm::LengthAwarePaginator<Self>, sqlx::Error> {
        Self::query(pool).paginate(page, per_page).await
    }

    /// Hapus record berdasarkan ID (alias delete ala Laravel Destroy)
    async fn destroy(pool: &DatabasePool, id: i64) -> Result<bool, sqlx::Error> {
        Self::delete(pool, id).await
    }

    /// Cek apakah terdapat record yang memenuhi kriteria
    async fn exists(pool: &DatabasePool) -> Result<bool, sqlx::Error> {
        Self::query(pool).exists().await
    }

    /// Ambil record berdasarkan ID atau return Error.
    async fn find_or_fail(pool: &DatabasePool, id: i64) -> Result<Self, sqlx::Error> {
        Self::find(pool, id).await
    }

    /// Cari record berdasarkan kriteria, atau buat baru jika tidak ditemukan.
    async fn first_or_create<K, V>(
        pool: &DatabasePool,
        attributes: impl IntoIterator<Item = (K, V)> + Send,
        values: impl IntoIterator<Item = (K, V)> + Send,
    ) -> Result<Self, sqlx::Error>
    where
        K: AsRef<str>,
        V: ToString,
    {
        let attr_vec: Vec<(String, String)> = attributes
            .into_iter()
            .map(|(k, v)| (k.as_ref().to_string(), v.to_string()))
            .collect();

        let val_vec: Vec<(String, String)> = values
            .into_iter()
            .map(|(k, v)| (k.as_ref().to_string(), v.to_string()))
            .collect();

        let mut builder = Self::query(pool);
        for (k, v) in &attr_vec {
            builder = builder.where_eq_str(k, v);
        }

        if let Some(item) = builder.first().await? {
            return Ok(item);
        }

        let mut create_map: Vec<(String, String)> = attr_vec;
        for (key, val) in val_vec {
            if !create_map.iter().any(|(existing_k, _)| existing_k == &key) {
                create_map.push((key, val));
            }
        }

        Self::create(pool, create_map).await
    }

    /// Update record jika ditemukan berdasarkan atribut, atau buat baru jika tidak ada (Laravel: updateOrCreate).
    async fn update_or_create<K, V>(
        pool: &DatabasePool,
        attributes: impl IntoIterator<Item = (K, V)> + Send,
        values: impl IntoIterator<Item = (K, V)> + Send,
    ) -> Result<Self, sqlx::Error>
    where
        K: AsRef<str>,
        V: ToString,
    {
        let attr_vec: Vec<(String, String)> = attributes
            .into_iter()
            .map(|(k, v)| (k.as_ref().to_string(), v.to_string()))
            .collect();

        let val_vec: Vec<(String, String)> = values
            .into_iter()
            .map(|(k, v)| (k.as_ref().to_string(), v.to_string()))
            .collect();

        let mut builder = Self::query(pool);
        for (k, v) in &attr_vec {
            builder = builder.where_eq_str(k, v);
        }

        if let Some(_item) = builder.first().await? {
            if !val_vec.is_empty() {
                let mut update_builder = Self::query(pool);
                for (k, v) in &attr_vec {
                    update_builder = update_builder.where_eq_str(k, v);
                }
                update_builder.update(val_vec).await?;
            }

            let mut refetch = Self::query(pool);
            for (k, v) in &attr_vec {
                refetch = refetch.where_eq_str(k, v);
            }
            return refetch.first_or_fail().await;
        }

        let mut create_map: Vec<(String, String)> = attr_vec;
        for (key, val) in val_vec {
            if !create_map.iter().any(|(existing_k, _)| existing_k == &key) {
                create_map.push((key, val));
            }
        }

        Self::create(pool, create_map).await
    }

    /// Ambil sekumpulan record berdasarkan array of primary key IDs (Laravel: findMany).
    async fn find_many(pool: &DatabasePool, ids: &[i64]) -> Result<Vec<Self>, sqlx::Error> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Self::query(pool).where_in("id", ids.to_vec()).get().await
    }

    /// Pulihkan record yang telah di-soft-delete (Laravel: restore)
    async fn restore(pool: &DatabasePool, id: i64) -> Result<bool, sqlx::Error> {
        let sql = format!("UPDATE {} SET deleted_at = NULL WHERE id = ?", Self::TABLE);
        let sql = pool.prepare_sql(&sql);
        let rows =
            crate::facade::execute_raw_mutation(pool, &sql, &[crate::native::NativeBind::I64(id)])
                .await?;
        Ok(rows > 0)
    }

    /// Hapus record secara permanen (Hard Delete) dari database (Laravel: forceDelete)
    async fn force_delete(pool: &DatabasePool, id: i64) -> Result<bool, sqlx::Error> {
        let sql = format!("DELETE FROM {} WHERE id = ?", Self::TABLE);
        let sql = pool.prepare_sql(&sql);
        let rows =
            crate::facade::execute_raw_mutation(pool, &sql, &[crate::native::NativeBind::I64(id)])
                .await?;
        Ok(rows > 0)
    }

    /// Kosongkan seluruh data tabel model (Laravel: truncate)
    async fn truncate(pool: &DatabasePool) -> Result<(), sqlx::Error> {
        let sql = format!("DELETE FROM {}", Self::TABLE);
        pool.execute_raw(&sql).await?;
        Ok(())
    }

    /// Shortcut query yang menyertakan data yang sudah di-soft-delete (Laravel: withTrashed)
    fn with_trashed<'a>(pool: &'a DatabasePool) -> QueryBuilder<'a, Self> {
        Self::query(pool).with_trashed()
    }

    /// Shortcut query yang HANYA mengambil data yang telah di-soft-delete (Laravel: onlyTrashed)
    fn only_trashed<'a>(pool: &'a DatabasePool) -> QueryBuilder<'a, Self> {
        Self::query(pool).only_trashed()
    }

    /// Buat record baru dari key-value pairs secara dinamis.
    async fn create<K, V>(
        pool: &DatabasePool,
        data: impl IntoIterator<Item = (K, V)> + Send,
    ) -> Result<Self, sqlx::Error>
    where
        K: AsRef<str>,
        V: ToString,
    {
        let pairs: Vec<(String, String)> = data
            .into_iter()
            .map(|(k, v)| (k.as_ref().to_string(), v.to_string()))
            .collect();

        if pairs.is_empty() {
            return Err(sqlx::Error::Decode("No fields provided for create".into()));
        }

        let keys: Vec<String> = pairs.iter().map(|p| p.0.clone()).collect();
        let placeholders = vec!["?"; keys.len()].join(", ");
        let sql = format!(
            "INSERT INTO {} ({}) VALUES ({})",
            Self::TABLE,
            keys.join(", "),
            placeholders
        );

        let sql = pool.prepare_sql(&sql);
        let binds: Vec<crate::native::NativeBind<'_>> = pairs
            .iter()
            .map(|p| crate::native::NativeBind::Str(p.1.as_str()))
            .collect();
        let _ = crate::facade::execute_raw_mutation(pool, &sql, &binds).await?;

        let last_item = Self::query(pool)
            .order_by("id", "DESC")
            .first_or_fail()
            .await?;
        Ok(last_item)
    }

    async fn has_many<R>(
        pool: &DatabasePool,
        foreign_key: &str,
        local_id: i64,
    ) -> Result<Vec<R>, sqlx::Error>
    where
        R: Model,
    {
        R::query(pool)
            .filter(foreign_key, "=", local_id)
            .get()
            .await
    }

    /// Definisi relasi Has-One.
    /// Contoh: `user.has_one::<Profile>(db, "user_id", user.id).await`
    async fn has_one<R>(
        pool: &DatabasePool,
        foreign_key: &str,
        local_id: i64,
    ) -> Result<R, sqlx::Error>
    where
        R: Model,
    {
        R::query(pool)
            .filter(foreign_key, "=", local_id)
            .first_or_fail()
            .await
    }

    async fn belongs_to<R>(pool: &DatabasePool, foreign_key_id: i64) -> Result<R, sqlx::Error>
    where
        R: Model,
    {
        if foreign_key_id <= 0 {
            return Err(sqlx::Error::RowNotFound);
        }
        R::find(pool, foreign_key_id).await
    }

    /// Definisi relasi Many-To-Many.
    /// Contoh: `post.belongs_to_many::<Tag>(db, "post_tag", "post_id", "tag_id", post.id).await`
    async fn belongs_to_many<R>(
        pool: &DatabasePool,
        pivot_table: &str,
        foreign_key: &str,
        related_key: &str,
        local_id: i64,
    ) -> Result<Vec<R>, sqlx::Error>
    where
        R: Model,
    {
        // SELECT tags.* FROM tags INNER JOIN post_tag AS p ON tags.id = p.tag_id WHERE p.post_id = ?
        R::query(pool)
            .select(&format!("{}.*", R::TABLE))
            .join(
                &format!("{} AS p", pivot_table),
                format!("{}.id", R::TABLE),
                format!("p.{}", related_key),
            )
            .filter(&format!("p.{}", foreign_key), "=", local_id)
            .get()
            .await
    }

    /// Eager Load relasi untuk sekumpulan model (N+1 Solution).
    /// Di-override oleh model untuk mendukung .with("relation")
    async fn eager_load(
        _relation: &str,
        _items: &mut [Self],
        _pool: &DatabasePool,
    ) -> Result<(), sqlx::Error> {
        Ok(())
    }
}

// ─────────────────────────────────────────────────────────────────────────────
//  HUMAN ELOQUENT RELATIONSHIP MACROS (Laravel-Style Declarations)
// ─────────────────────────────────────────────────────────────────────────────

/// Trait untuk konversi foreign key id (baik i64 maupun Option<i64>) secara otomatis.
pub trait IntoForeignKey {
    fn into_fk(self) -> i64;
}

impl IntoForeignKey for i64 {
    fn into_fk(self) -> i64 {
        self
    }
}

impl IntoForeignKey for Option<i64> {
    fn into_fk(self) -> i64 {
        self.unwrap_or(0)
    }
}

impl IntoForeignKey for i32 {
    fn into_fk(self) -> i64 {
        self as i64
    }
}

impl IntoForeignKey for Option<i32> {
    fn into_fk(self) -> i64 {
        self.map(|v| v as i64).unwrap_or(0)
    }
}

/// Macro deklarasi relasi Belongs To (N to 1) bergaya Laravel.
///
/// # Contoh Penggunaan:
/// ```rust,ignore
/// impl Post {
///     // Sintaks 1 baris manusiawi:
///     belongs_to!(author: User, user_id);
/// }
/// ```
#[macro_export]
macro_rules! belongs_to {
    ($fn_name:ident : $related:ident, $fk:ident) => {
        pub async fn $fn_name(
            &self,
            db: &$crate::connection::DatabasePool,
        ) -> $crate::orm::OrmResult<$related> {
            #[allow(unused_imports)]
            use $crate::model::IntoForeignKey;
            self.belongs_to(db, self.$fk.into_fk()).await
        }
    };
    ($fn_name:ident : $related:ident) => {
        pub async fn $fn_name(
            &self,
            db: &$crate::connection::DatabasePool,
        ) -> $crate::orm::OrmResult<$related> {
            #[allow(unused_imports)]
            use $crate::model::IntoForeignKey;
            self.belongs_to(db, self.user_id.into_fk()).await
        }
    };
}

/// Macro deklarasi relasi Has Many (1 to N) bergaya Laravel.
///
/// # Contoh Penggunaan:
/// ```rust,ignore
/// impl User {
///     // Sintaks 1 baris manusiawi:
///     has_many!(posts: Post, "user_id");
///     // Atau otomatis foreign key "user_id":
///     has_many!(posts: Post);
/// }
/// ```
#[macro_export]
macro_rules! has_many {
    ($fn_name:ident : $related:ident, $fk:expr) => {
        pub async fn $fn_name(
            &self,
            db: &$crate::connection::DatabasePool,
        ) -> $crate::orm::OrmResult<Vec<$related>> {
            self.has_many(db, $fk).await
        }
    };
    ($fn_name:ident : $related:ident) => {
        pub async fn $fn_name(
            &self,
            db: &$crate::connection::DatabasePool,
        ) -> $crate::orm::OrmResult<Vec<$related>> {
            let fk = format!("{}_id", Self::TABLE.trim_end_matches('s'));
            self.has_many(db, &fk).await
        }
    };
}

/// Macro deklarasi relasi Has One (1 to 1) bergaya Laravel.
///
/// # Contoh Penggunaan:
/// ```rust,ignore
/// impl User {
///     has_one!(profile: Profile, "user_id");
///     // Atau otomatis:
///     has_one!(profile: Profile);
/// }
/// ```
#[macro_export]
macro_rules! has_one {
    ($fn_name:ident : $related:ident, $fk:expr) => {
        pub async fn $fn_name(
            &self,
            db: &$crate::connection::DatabasePool,
        ) -> $crate::orm::OrmResult<$related> {
            self.has_one(db, $fk).await
        }
    };
    ($fn_name:ident : $related:ident) => {
        pub async fn $fn_name(
            &self,
            db: &$crate::connection::DatabasePool,
        ) -> $crate::orm::OrmResult<$related> {
            let fk = format!("{}_id", Self::TABLE.trim_end_matches('s'));
            self.has_one(db, &fk).await
        }
    };
}

/// Macro deklarasi relasi Belongs To Many (Many to Many / Pivot Table) bergaya Laravel.
///
/// # Contoh Penggunaan:
/// ```rust,ignore
/// impl Post {
///     belongs_to_many!(tags: Tag, "post_tag", "post_id", "tag_id");
///     // Atau otomatis foreign key & related key:
///     belongs_to_many!(tags: Tag, "post_tag");
/// }
/// ```
#[macro_export]
macro_rules! belongs_to_many {
    ($fn_name:ident : $related:ident, $pivot:expr, $fk:expr, $rk:expr) => {
        pub async fn $fn_name(
            &self,
            db: &$crate::connection::DatabasePool,
        ) -> $crate::orm::OrmResult<Vec<$related>> {
            self.belongs_to_many(db, $pivot, $fk, $rk).await
        }
    };
    ($fn_name:ident : $related:ident, $pivot:expr) => {
        pub async fn $fn_name(
            &self,
            db: &$crate::connection::DatabasePool,
        ) -> $crate::orm::OrmResult<Vec<$related>> {
            let fk = format!("{}_id", Self::TABLE.trim_end_matches('s'));
            let rk = format!(
                "{}_id",
                <$related as $crate::model::Model>::TABLE.trim_end_matches('s')
            );
            self.belongs_to_many(db, $pivot, &fk, &rk).await
        }
    };
}
