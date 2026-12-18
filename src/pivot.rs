//! Sinkronisasi tabel pivot lintas-database (`PivotSync`) tanpa N+1 query,
//! serta helper `find_or_create_by_names` untuk tag/kategori.

use crate::ambient::current_tx;
use crate::connection::{DatabaseKind, DatabasePool};
use crate::facade::{compile_raw_placeholders, execute_raw_mutation, execute_raw_rows};
use crate::ident::Ident;
use crate::native::NativeBind;
use crate::observer::AutoSlug;
use crate::transaction::Transaction;
use std::collections::{BTreeSet, HashMap};

/// Batas parameter per statement agar aman di bawah limit SQLite (999) dan MSSQL (2100).
pub const MAX_BINDS_PER_STMT: usize = 500;

/// Ringkasan hasil sinkronisasi relasi `belongs_to_many`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SyncReport {
    pub attached: usize,
    pub detached: usize,
    pub unchanged: usize,
}

fn validate_simple_ident(raw: &str, label: &str) -> Result<String, sqlx::Error> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        || trimmed.bytes().next().is_some_and(|b| b.is_ascii_digit())
    {
        return Err(sqlx::Error::Protocol(format!(
            "Identifier {} '{}' tidak valid; hanya [a-zA-Z0-9_] yang diizinkan",
            label, raw
        )));
    }
    Ident::parse(trimmed, false).map_err(sqlx::Error::Protocol)?;
    Ok(trimmed.to_string())
}

/// Sinkronisasi relasi many-to-many (`belongs_to_many`) lintas SQLite, Postgres, MySQL, dan MSSQL.
#[derive(Debug, Clone)]
pub struct PivotSync {
    pivot_table: String,
    local_fk: String,
    related_fk: String,
}

impl PivotSync {
    pub fn new(pivot_table: &str, local_fk: &str, related_fk: &str) -> Result<Self, sqlx::Error> {
        Ok(Self {
            pivot_table: validate_simple_ident(pivot_table, "tabel pivot")?,
            local_fk: validate_simple_ident(local_fk, "kolom local_fk")?,
            related_fk: validate_simple_ident(related_fk, "kolom related_fk")?,
        })
    }

    /// Bangun SQL `INSERT` / `MERGE` idempoten lintas dialek untuk `pair_count` pasangan `(local_id, related_id)`.
    pub fn build_attach_sql(
        kind: DatabaseKind,
        pivot: &str,
        local_fk: &str,
        related_fk: &str,
        pair_count: usize,
    ) -> String {
        let mut values = String::with_capacity(pair_count * 7);
        for i in 0..pair_count {
            if i > 0 {
                values.push_str(", ");
            }
            values.push_str("(?, ?)");
        }

        let raw = match kind {
            DatabaseKind::Sqlite | DatabaseKind::Postgres => format!(
                "INSERT INTO {} ({}, {}) VALUES {} ON CONFLICT ({}, {}) DO NOTHING",
                pivot, local_fk, related_fk, values, local_fk, related_fk
            ),
            DatabaseKind::MySql => format!(
                "INSERT IGNORE INTO {} ({}, {}) VALUES {}",
                pivot, local_fk, related_fk, values
            ),
            DatabaseKind::Mssql => format!(
                "MERGE INTO {} WITH (HOLDLOCK) AS t USING (VALUES {}) AS s(a, b) ON t.{} = s.a AND t.{} = s.b WHEN NOT MATCHED THEN INSERT ({}, {}) VALUES (s.a, s.b);",
                pivot, values, local_fk, related_fk, local_fk, related_fk
            ),
        };
        compile_raw_placeholders(&raw, kind)
    }

    /// Bangun SQL `DELETE ... IN (...)` berparameter untuk `count` ID terkait.
    pub fn build_detach_sql(
        kind: DatabaseKind,
        pivot: &str,
        local_fk: &str,
        related_fk: &str,
        count: usize,
    ) -> String {
        let placeholders = std::iter::repeat_n("?", count)
            .collect::<Vec<_>>()
            .join(", ");
        let raw = format!(
            "DELETE FROM {} WHERE {} = ? AND {} IN ({})",
            pivot, local_fk, related_fk, placeholders
        );
        compile_raw_placeholders(&raw, kind)
    }

    async fn exec_in_tx(
        &self,
        tx: &Transaction,
        sql: &str,
        binds: &[NativeBind<'_>],
    ) -> Result<u64, sqlx::Error> {
        tx.exec_native_raw(sql, binds).await
    }

    async fn fetch_existing_tx(
        &self,
        tx: &Transaction,
        local_id: i64,
    ) -> Result<Vec<i64>, sqlx::Error> {
        let sql = compile_raw_placeholders(
            &format!(
                "SELECT {} AS rel_id FROM {} WHERE {}",
                self.related_fk,
                self.pivot_table,
                format_args!("{} = ?", self.local_fk)
            ),
            tx.kind(),
        );
        let rows = tx
            .fetch_native_raw(&sql, &[NativeBind::I64(local_id)])
            .await?;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            out.push(row.int("rel_id")?);
        }
        Ok(out)
    }

    async fn detach_chunked_tx(
        &self,
        tx: &Transaction,
        local_id: i64,
        ids: &[i64],
    ) -> Result<usize, sqlx::Error> {
        if ids.is_empty() {
            return Ok(0);
        }
        let max_ids = (MAX_BINDS_PER_STMT - 1).max(1);
        let mut total = 0usize;
        for chunk in ids.chunks(max_ids) {
            let sql = Self::build_detach_sql(
                tx.kind(),
                &self.pivot_table,
                &self.local_fk,
                &self.related_fk,
                chunk.len(),
            );
            let mut binds = Vec::with_capacity(chunk.len() + 1);
            binds.push(NativeBind::I64(local_id));
            for &id in chunk {
                binds.push(NativeBind::I64(id));
            }
            total += self.exec_in_tx(tx, &sql, &binds).await? as usize;
        }
        Ok(total)
    }

    async fn attach_chunked_tx(
        &self,
        tx: &Transaction,
        local_id: i64,
        ids: &[i64],
    ) -> Result<usize, sqlx::Error> {
        if ids.is_empty() {
            return Ok(0);
        }
        let max_pairs = (MAX_BINDS_PER_STMT / 2).max(1);
        let mut total = 0usize;
        for chunk in ids.chunks(max_pairs) {
            let sql = Self::build_attach_sql(
                tx.kind(),
                &self.pivot_table,
                &self.local_fk,
                &self.related_fk,
                chunk.len(),
            );
            let mut binds = Vec::with_capacity(chunk.len() * 2);
            for &id in chunk {
                binds.push(NativeBind::I64(local_id));
                binds.push(NativeBind::I64(id));
            }
            total += self.exec_in_tx(tx, &sql, &binds).await? as usize;
        }
        Ok(total)
    }

    /// Sinkronkan penuh relasi `local_id` agar sama persis dengan `related_ids`.
    /// Memanfaatkan `current_tx()` jika aktif, atau membuka transaksi baru pada `pool`.
    pub async fn sync(
        &self,
        pool: &DatabasePool,
        local_id: i64,
        related_ids: &[i64],
    ) -> Result<SyncReport, sqlx::Error> {
        let mut desired = related_ids.to_vec();
        desired.sort_unstable();
        desired.dedup();

        if let Some(tx) = current_tx() {
            return self.sync_on_tx(&tx, local_id, &desired).await;
        }
        let tx = pool.begin_transaction().await?;
        let report = self.sync_on_tx(&tx, local_id, &desired).await?;
        tx.commit().await?;
        Ok(report)
    }

    async fn sync_on_tx(
        &self,
        tx: &Transaction,
        local_id: i64,
        desired_sorted: &[i64],
    ) -> Result<SyncReport, sqlx::Error> {
        let existing_vec = self.fetch_existing_tx(tx, local_id).await?;
        let existing: BTreeSet<i64> = existing_vec.into_iter().collect();
        let desired: BTreeSet<i64> = desired_sorted.iter().copied().collect();

        let to_detach: Vec<i64> = existing.difference(&desired).copied().collect();
        let to_attach: Vec<i64> = desired.difference(&existing).copied().collect();
        let unchanged = existing.intersection(&desired).count();

        let detached = self.detach_chunked_tx(tx, local_id, &to_detach).await?;
        let attached = self.attach_chunked_tx(tx, local_id, &to_attach).await?;

        Ok(SyncReport {
            attached,
            detached,
            unchanged,
        })
    }

    /// Tambahkan relasi `related_ids` secara idempoten tanpa menghapus relasi lama.
    pub async fn attach(
        &self,
        pool: &DatabasePool,
        local_id: i64,
        related_ids: &[i64],
    ) -> Result<usize, sqlx::Error> {
        let mut ids = related_ids.to_vec();
        ids.sort_unstable();
        ids.dedup();
        if let Some(tx) = current_tx() {
            return self.attach_chunked_tx(&tx, local_id, &ids).await;
        }
        let tx = pool.begin_transaction().await?;
        let count = self.attach_chunked_tx(&tx, local_id, &ids).await?;
        tx.commit().await?;
        Ok(count)
    }

    /// Lepaskan relasi `related_ids` secara chunked.
    pub async fn detach(
        &self,
        pool: &DatabasePool,
        local_id: i64,
        related_ids: &[i64],
    ) -> Result<usize, sqlx::Error> {
        let mut ids = related_ids.to_vec();
        ids.sort_unstable();
        ids.dedup();
        if let Some(tx) = current_tx() {
            return self.detach_chunked_tx(&tx, local_id, &ids).await;
        }
        let tx = pool.begin_transaction().await?;
        let count = self.detach_chunked_tx(&tx, local_id, &ids).await?;
        tx.commit().await?;
        Ok(count)
    }
}

fn normalize_tag_name(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Temukan atau buat tag/kategori berdasarkan daftar nama dalam batch (zero N+1, lintas DB).
pub async fn find_or_create_by_names(
    pool: &DatabasePool,
    table: &str,
    name_col: &str,
    slug_col: &str,
    names: &[&str],
) -> Result<Vec<i64>, sqlx::Error> {
    let table = validate_simple_ident(table, "tabel")?;
    let name_col = validate_simple_ident(name_col, "kolom name")?;
    let slug_col = validate_simple_ident(slug_col, "kolom slug")?;

    let mut entries: Vec<(String, String)> = Vec::new();
    let mut seen_slugs = BTreeSet::new();
    for raw in names {
        let clean = normalize_tag_name(raw);
        if clean.is_empty() {
            continue;
        }
        let slug = AutoSlug::slugify(&clean);
        if seen_slugs.insert(slug.clone()) {
            entries.push((clean, slug));
        }
    }

    if entries.is_empty() {
        return Ok(Vec::new());
    }

    let mut id_by_slug: HashMap<String, i64> = HashMap::with_capacity(entries.len());
    let slugs: Vec<String> = entries.iter().map(|(_, s)| s.clone()).collect();

    // 1. Batch SELECT existing rows
    for chunk in slugs.chunks(MAX_BINDS_PER_STMT) {
        let placeholders = std::iter::repeat_n("?", chunk.len())
            .collect::<Vec<_>>()
            .join(", ");
        let raw_sql = format!(
            "SELECT id, {} AS slug_val FROM {} WHERE {} IN ({})",
            slug_col, table, slug_col, placeholders
        );
        let sql = compile_raw_placeholders(&raw_sql, pool.kind);
        let binds: Vec<NativeBind<'_>> = chunk.iter().map(|s| NativeBind::Str(s)).collect();
        let rows = if let Some(tx) = current_tx() {
            tx.fetch_native_raw(&sql, &binds).await?
        } else {
            execute_raw_rows(pool, &sql, &binds).await?
        };
        for row in rows {
            id_by_slug.insert(row.string("slug_val")?, row.int("id")?);
        }
    }

    // 2. Batch INSERT missing rows with dialect-safe conflict handling
    let missing: Vec<&(String, String)> = entries
        .iter()
        .filter(|(_, slug)| !id_by_slug.contains_key(slug))
        .collect();

    if !missing.is_empty() {
        let max_pairs = (MAX_BINDS_PER_STMT / 2).max(1);
        for chunk in missing.chunks(max_pairs) {
            let mut values = String::with_capacity(chunk.len() * 7);
            for i in 0..chunk.len() {
                if i > 0 {
                    values.push_str(", ");
                }
                values.push_str("(?, ?)");
            }
            let raw_sql = match pool.kind {
                DatabaseKind::Sqlite | DatabaseKind::Postgres => format!(
                    "INSERT INTO {} ({}, {}) VALUES {} ON CONFLICT ({}) DO NOTHING",
                    table, name_col, slug_col, values, slug_col
                ),
                DatabaseKind::MySql => format!(
                    "INSERT IGNORE INTO {} ({}, {}) VALUES {}",
                    table, name_col, slug_col, values
                ),
                DatabaseKind::Mssql => format!(
                    "MERGE INTO {} WITH (HOLDLOCK) AS t USING (VALUES {}) AS s(n, sl) ON t.{} = s.sl WHEN NOT MATCHED THEN INSERT ({}, {}) VALUES (s.n, s.sl);",
                    table, values, slug_col, name_col, slug_col
                ),
            };
            let sql = compile_raw_placeholders(&raw_sql, pool.kind);
            let mut binds = Vec::with_capacity(chunk.len() * 2);
            for (name, slug) in chunk {
                binds.push(NativeBind::Str(name));
                binds.push(NativeBind::Str(slug));
            }
            if let Some(tx) = current_tx() {
                tx.exec_native_raw(&sql, &binds).await?;
            } else {
                execute_raw_mutation(pool, &sql, &binds).await?;
            }
        }

        // 3. Batch SELECT back newly created IDs
        let missing_slugs: Vec<&str> = missing.iter().map(|(_, s)| s.as_str()).collect();
        for chunk in missing_slugs.chunks(MAX_BINDS_PER_STMT) {
            let placeholders = std::iter::repeat_n("?", chunk.len())
                .collect::<Vec<_>>()
                .join(", ");
            let raw_sql = format!(
                "SELECT id, {} AS slug_val FROM {} WHERE {} IN ({})",
                slug_col, table, slug_col, placeholders
            );
            let sql = compile_raw_placeholders(&raw_sql, pool.kind);
            let binds: Vec<NativeBind<'_>> = chunk.iter().map(|s| NativeBind::Str(s)).collect();
            let rows = if let Some(tx) = current_tx() {
                tx.fetch_native_raw(&sql, &binds).await?
            } else {
                execute_raw_rows(pool, &sql, &binds).await?
            };
            for row in rows {
                id_by_slug.insert(row.string("slug_val")?, row.int("id")?);
            }
        }
    }

    let mut result = Vec::with_capacity(entries.len());
    for (_, slug) in entries {
        if let Some(id) = id_by_slug.get(&slug) {
            result.push(*id);
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pivot_attach_sql_snapshots_all_dialects() {
        assert_eq!(
            PivotSync::build_attach_sql(DatabaseKind::Sqlite, "post_tag", "post_id", "tag_id", 2),
            "INSERT INTO post_tag (post_id, tag_id) VALUES (?, ?), (?, ?) ON CONFLICT (post_id, tag_id) DO NOTHING"
        );
        assert_eq!(
            PivotSync::build_attach_sql(DatabaseKind::Postgres, "post_tag", "post_id", "tag_id", 2),
            "INSERT INTO post_tag (post_id, tag_id) VALUES ($1, $2), ($3, $4) ON CONFLICT (post_id, tag_id) DO NOTHING"
        );
        assert_eq!(
            PivotSync::build_attach_sql(DatabaseKind::MySql, "post_tag", "post_id", "tag_id", 2),
            "INSERT IGNORE INTO post_tag (post_id, tag_id) VALUES (?, ?), (?, ?)"
        );
        assert_eq!(
            PivotSync::build_attach_sql(DatabaseKind::Mssql, "post_tag", "post_id", "tag_id", 2),
            "MERGE INTO post_tag WITH (HOLDLOCK) AS t USING (VALUES (@P1, @P2), (@P3, @P4)) AS s(a, b) ON t.post_id = s.a AND t.tag_id = s.b WHEN NOT MATCHED THEN INSERT (post_id, tag_id) VALUES (s.a, s.b);"
        );
    }

    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn test_pivot_sync_dedup_chunking_and_find_or_create_sqlite() {
        let pool = DatabasePool::connect("sqlite::memory:").await.unwrap();
        crate::facade::DB::exec(
            &pool,
            "CREATE TABLE post_tag (post_id INTEGER NOT NULL, tag_id INTEGER NOT NULL, PRIMARY KEY (post_id, tag_id))",
            (),
        )
        .await
        .unwrap();
        crate::facade::DB::exec(
            &pool,
            "CREATE TABLE tags (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL, slug TEXT NOT NULL UNIQUE)",
            (),
        )
        .await
        .unwrap();

        let pivot = PivotSync::new("post_tag", "post_id", "tag_id").unwrap();

        // > 500 items chunking + duplicate input IDs
        let many: Vec<i64> = (1..=620).chain(vec![1, 2, 3, 620]).collect();
        let rep1 = pivot.sync(&pool, 10, &many).await.unwrap();
        assert_eq!(rep1.attached, 620);
        assert_eq!(rep1.detached, 0);

        // Sync ke subset -> detach sisanya secara chunked
        let subset: Vec<i64> = (1..=5).collect();
        let rep2 = pivot.sync(&pool, 10, &subset).await.unwrap();
        assert_eq!(rep2.unchanged, 5);
        assert_eq!(rep2.detached, 615);
        assert_eq!(rep2.attached, 0);

        // find_or_create_by_names idempoten + normalisasi spasi
        let ids1 = find_or_create_by_names(
            &pool,
            "tags",
            "name",
            "slug",
            &["  Batik   Tulis ", "batik tulis", "Tenun Ikat"],
        )
        .await
        .unwrap();
        assert_eq!(ids1.len(), 2);

        let ids2 = find_or_create_by_names(
            &pool,
            "tags",
            "name",
            "slug",
            &["Batik Tulis", "Tenun   Ikat", "Lurik"],
        )
        .await
        .unwrap();
        assert_eq!(ids2.len(), 3);
        assert_eq!(&ids2[..2], &ids1[..]);
    }
}
