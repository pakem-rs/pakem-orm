use super::connection::DatabasePool;
use async_trait::async_trait;

/// Trait untuk siklus hidup model (Model Lifecycle Events)
///
/// Memungkinkan pengeksekusian logika otomatis (side-effects) sebelum atau sesudah
/// data disimpan (INSERT/UPDATE) atau dihapus (DELETE).
///
/// # Contoh Penggunaan:
/// ```rust,ignore
/// #[async_trait::async_trait]
/// impl ModelLifecycle for Article {
///     async fn creating(&mut self, pool: &DatabasePool) -> Result<(), sqlx::Error> {
///         self.slug = AutoSlug::generate(pool, "articles", &self.title, None).await?;
///         Ok(())
///     }
/// }
/// ```
#[async_trait]
pub trait ModelLifecycle: Sized + Send + Sync {
    /// Berjalan sebelum data disimpan (baik operasi INSERT maupun UPDATE).
    async fn saving(&mut self, _pool: &DatabasePool) -> Result<(), sqlx::Error> {
        Ok(())
    }

    /// Berjalan setelah data berhasil disimpan ke database.
    async fn saved(&self, _pool: &DatabasePool) -> Result<(), sqlx::Error> {
        Ok(())
    }

    /// Berjalan sebelum data baru di-insert ke database (id == 0).
    async fn creating(&mut self, _pool: &DatabasePool) -> Result<(), sqlx::Error> {
        Ok(())
    }

    /// Berjalan setelah data baru berhasil di-insert ke database.
    async fn created(&self, _pool: &DatabasePool) -> Result<(), sqlx::Error> {
        Ok(())
    }

    /// Berjalan sebelum data lama diperbarui (id > 0).
    async fn updating(&mut self, _pool: &DatabasePool) -> Result<(), sqlx::Error> {
        Ok(())
    }

    /// Berjalan setelah data lama berhasil diperbarui di database.
    async fn updated(&self, _pool: &DatabasePool) -> Result<(), sqlx::Error> {
        Ok(())
    }

    /// Berjalan sebelum data dihapus (baik soft-delete maupun hard-delete).
    async fn deleting(&self, _pool: &DatabasePool) -> Result<(), sqlx::Error> {
        Ok(())
    }

    /// Berjalan setelah data berhasil dihapus dari database.
    async fn deleted(&self, _pool: &DatabasePool) -> Result<(), sqlx::Error> {
        Ok(())
    }
}

/// Trait untuk Observer mandiri yang mengamati model dari class terpisah (Separation of Concerns).
///
/// Contoh implementasi lifecycle observer pada model `User` (`PakemModel`).
#[async_trait]
pub trait Observer<T>: Send + Sync {
    async fn saving(&self, _model: &mut T, _pool: &DatabasePool) -> Result<(), sqlx::Error> {
        Ok(())
    }

    async fn saved(&self, _model: &T, _pool: &DatabasePool) -> Result<(), sqlx::Error> {
        Ok(())
    }

    async fn creating(&self, _model: &mut T, _pool: &DatabasePool) -> Result<(), sqlx::Error> {
        Ok(())
    }

    async fn created(&self, _model: &T, _pool: &DatabasePool) -> Result<(), sqlx::Error> {
        Ok(())
    }

    async fn updating(&self, _model: &mut T, _pool: &DatabasePool) -> Result<(), sqlx::Error> {
        Ok(())
    }

    async fn updated(&self, _model: &T, _pool: &DatabasePool) -> Result<(), sqlx::Error> {
        Ok(())
    }

    async fn deleting(&self, _model: &T, _pool: &DatabasePool) -> Result<(), sqlx::Error> {
        Ok(())
    }

    async fn deleted(&self, _model: &T, _pool: &DatabasePool) -> Result<(), sqlx::Error> {
        Ok(())
    }
}

// =========================================================================
// 🧰 Helper Bawaan: AutoSlug (SEO Friendly URL Slug Generator)
// =========================================================================

pub struct AutoSlug;

impl AutoSlug {
    /// Batas percobaan pencarian kandidat slug berurutan (`base`, `base-2`, ... `base-16`)
    /// sebelum jatuh ke akhiran acak pendek.
    pub const MAX_ATTEMPTS: usize = 16;

    /// Ubah teks biasa menjadi format slug URL (lowercase, hyphen-separated, bersih dari simbol).
    ///
    /// Contoh: `"Promo Diskon 50%! (Spesial 2026)"` ➔ `"promo-diskon-50-spesial-2026"`
    pub fn slugify(text: &str) -> String {
        Self::slugify_with_max(text, usize::MAX)
    }

    /// Ubah teks menjadi slug URL dengan batas panjang maksimum (`max_len` dalam byte UTF-8)
    /// secara aman melalui `char_indices()`, tanpa memotong karakter multibyte di tengah
    /// dan tanpa menyisakan tanda `-` di akhir.
    pub fn slugify_with_max(text: &str, max_len: usize) -> String {
        if max_len == 0 {
            return String::new();
        }

        let mut slug = String::with_capacity(text.len().min(max_len));
        let mut prev_is_dash = false;

        for c in text.chars() {
            if c.is_alphanumeric() {
                for lc in c.to_lowercase() {
                    slug.push(lc);
                }
                prev_is_dash = false;
            } else if !prev_is_dash && !slug.is_empty() {
                slug.push('-');
                prev_is_dash = true;
            }
        }

        while slug.ends_with('-') {
            slug.pop();
        }

        if slug.is_empty() {
            let fallback = "n-a";
            if max_len >= fallback.len() {
                return fallback.to_string();
            }
            let cut = fallback
                .char_indices()
                .take_while(|(idx, ch)| idx + ch.len_utf8() <= max_len)
                .last()
                .map(|(idx, ch)| idx + ch.len_utf8())
                .unwrap_or(0);
            return fallback[..cut].trim_end_matches('-').to_string();
        }

        if slug.len() > max_len {
            let cut = slug
                .char_indices()
                .take_while(|(idx, ch)| idx + ch.len_utf8() <= max_len)
                .last()
                .map(|(idx, ch)| idx + ch.len_utf8())
                .unwrap_or(0);
            slug.truncate(cut);
            while slug.ends_with('-') {
                slug.pop();
            }
        }

        if slug.is_empty() {
            "n-a".chars().take(max_len).collect()
        } else {
            slug
        }
    }

    async fn slug_exists(
        pool: &DatabasePool,
        table_ident: &str,
        candidate: &str,
        exclude_id: Option<i64>,
    ) -> Result<bool, sqlx::Error> {
        let count = if let Some(id) = exclude_id {
            let sql = format!(
                "SELECT COUNT(*) as count FROM {} WHERE slug = ? AND id != ?",
                table_ident
            );
            let rows = crate::facade::execute_raw_rows(
                pool,
                &pool.prepare_sql(&sql),
                &[
                    crate::native::NativeBind::Str(candidate),
                    crate::native::NativeBind::I64(id),
                ],
            )
            .await?;
            rows.first()
                .map(|r| r.int("count"))
                .transpose()?
                .unwrap_or(0)
        } else {
            let sql = format!("SELECT COUNT(*) as count FROM {} WHERE slug = ?", table_ident);
            let rows = crate::facade::execute_raw_rows(
                pool,
                &pool.prepare_sql(&sql),
                &[crate::native::NativeBind::Str(candidate)],
            )
            .await?;
            rows.first()
                .map(|r| r.int("count"))
                .transpose()?
                .unwrap_or(0)
        };
        Ok(count > 0)
    }

    /// Hasilkan slug unik dengan memeriksa benturan data di database secara terbatas (`MAX_ATTEMPTS`).
    /// Urutan kandidat: `base`, `base-2`, `base-3`, ..., hingga `base-16`, lalu fallback ke akhiran UUID pendek.
    pub async fn generate(
        pool: &DatabasePool,
        table: &str,
        source_text: &str,
        exclude_id: Option<i64>,
    ) -> Result<String, sqlx::Error> {
        Self::generate_with_max(pool, table, source_text, exclude_id, 120, Self::MAX_ATTEMPTS).await
    }

    /// Versi `generate` dengan batas panjang slug maksimum dan jumlah percobaan berurutan yang dapat diatur.
    pub async fn generate_with_max(
        pool: &DatabasePool,
        table: &str,
        source_text: &str,
        exclude_id: Option<i64>,
        max_len: usize,
        max_attempts: usize,
    ) -> Result<String, sqlx::Error> {
        let table_ident = crate::ident::Ident::parse(table, false)
            .map_err(|e| sqlx::Error::Protocol(format!("nama tabel AutoSlug tidak valid: {e}")))?
            .to_sql();

        let base_slug = Self::slugify_with_max(source_text, max_len);
        let attempts = max_attempts.max(1);

        if !Self::slug_exists(pool, &table_ident, &base_slug, exclude_id).await? {
            return Ok(base_slug);
        }

        for counter in 2..=attempts {
            let suffix = format!("-{counter}");
            let head_limit = max_len.saturating_sub(suffix.len());
            let head = Self::slugify_with_max(&base_slug, head_limit);
            let candidate = if head.is_empty() {
                format!("{counter}")
            } else {
                format!("{head}{suffix}")
            };
            if !Self::slug_exists(pool, &table_ident, &candidate, exclude_id).await? {
                return Ok(candidate);
            }
        }

        // Fallback aman jika seluruh kandidat berurutan terpakai
        let uid = uuid::Uuid::new_v4().simple().to_string();
        let short_suffix = format!("-{}", &uid[..8]);
        let head_limit = max_len.saturating_sub(short_suffix.len());
        let head = Self::slugify_with_max(&base_slug, head_limit);
        Ok(if head.is_empty() {
            uid[..max_len.min(8)].to_string()
        } else {
            format!("{head}{short_suffix}")
        })
    }
}

// =========================================================================
// 🔐 Helper Bawaan: AutoHash (Bcrypt Password Hashing)
// =========================================================================

pub struct AutoHash;

impl AutoHash {
    /// Cek apakah sebuah string sudah merupakan hash Bcrypt
    pub fn is_hashed(val: &str) -> bool {
        val.starts_with("$2a$") || val.starts_with("$2b$") || val.starts_with("$2y$")
    }

    /// Hash password jika belum berupa format Bcrypt hash
    pub fn hash(plain_or_hashed: &str) -> Result<String, bcrypt::BcryptError> {
        if Self::is_hashed(plain_or_hashed) {
            Ok(plain_or_hashed.to_string())
        } else {
            bcrypt::hash(plain_or_hashed, 10)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_auto_slug_utf8_safety_and_truncation() {
        assert_eq!(
            AutoSlug::slugify("Promo   Diskon 50%!! (Spesial   2026)---"),
            "promo-diskon-50-spesial-2026"
        );
        // Multibyte UTF-8 ("é", "ü", emoji) tidak boleh panic saat dipotong di batas byte
        let multi = AutoSlug::slugify_with_max("Café — Batik Pekalongan", 7);
        assert!(multi.len() <= 7);
        assert!(!multi.ends_with('-'));
        assert_eq!(AutoSlug::slugify_with_max("abc-def", 4), "abc");
        assert_eq!(AutoSlug::slugify("!!!"), "n-a");
    }

    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn test_auto_slug_bounded_collision_retry() {
        let pool = DatabasePool::connect("sqlite::memory:").await.unwrap();
        crate::facade::DB::exec(
            &pool,
            "CREATE TABLE articles (id INTEGER PRIMARY KEY, slug TEXT NOT NULL UNIQUE)",
            (),
        )
        .await
        .unwrap();

        let s1 = AutoSlug::generate(&pool, "articles", "Batik Tulis", None)
            .await
            .unwrap();
        assert_eq!(s1, "batik-tulis");
        crate::facade::DB::exec(
            &pool,
            "INSERT INTO articles (id, slug) VALUES (1, ?)",
            [s1.as_str()],
        )
        .await
        .unwrap();

        let s2 = AutoSlug::generate(&pool, "articles", "Batik Tulis", None)
            .await
            .unwrap();
        assert_eq!(s2, "batik-tulis-2");
        crate::facade::DB::exec(
            &pool,
            "INSERT INTO articles (id, slug) VALUES (2, ?)",
            [s2.as_str()],
        )
        .await
        .unwrap();

        let s3 = AutoSlug::generate(&pool, "articles", "Batik Tulis", None)
            .await
            .unwrap();
        assert_eq!(s3, "batik-tulis-3");

        // exclude_id mengizinkan baris yang sama mempertahankan slug-nya
        let s_same = AutoSlug::generate(&pool, "articles", "Batik Tulis", Some(1))
            .await
            .unwrap();
        assert_eq!(s_same, "batik-tulis");
    }
}
