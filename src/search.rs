use crate::cond::{Cond, Ident, Joiner, Op, SubQuery, Value, escape_like, parse_table_ref};
use crate::connection::DatabaseKind;
use crate::ident::TableRef;

const MAX_TERM_CHARS: usize = 100;

/// Mode pencocokan kata kunci pada [`Search`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SearchMode {
    /// Pencarian substring `%kata%` (default).
    #[default]
    Contains,
    /// Pencarian awalan `kata%` (lebih ramah indeks B-Tree).
    StartsWith,
    /// Pencocokan persis `= kata`.
    Exact,
    /// Tiap kata (dipisah spasi) harus cocok pada salah satu kolom (`AND` antar kata, `OR` antar kolom).
    Words,
}

#[derive(Debug, Clone)]
struct RelatedSearch {
    table: String,
    fk: String,
    pk: String,
    columns: Vec<String>,
}

/// Builder pencarian multi-kolom dan relasi `EXISTS` yang aman dari injeksi SQL & wildcard.
///
/// ```rust,ignore
/// qb = qb.where_search(
///     Search::new(term)
///         .columns(["h.no_spj", "h.nama_spj", "s.nama_detail"])
///         .related("dbo.ap_spj_detail AS d", "d.no_spj", "h.no_spj", ["d.no_faktur", "d.nota_beli"]),
/// );
/// ```
///
/// - Kata kunci kosong atau hanya spasi **tidak** menambah kondisi apa pun.
/// - Karakter `%`, `_`, dan `\` di-escape otomatis agar tidak menjadi wildcard.
/// - PostgreSQL memakai `ILIKE`; SQL Server mengikuti collation kolom (case-sensitivity bergantung pada collation).
#[derive(Debug, Clone)]
pub struct Search {
    term: String,
    columns: Vec<String>,
    related: Vec<RelatedSearch>,
    mode: SearchMode,
}

impl Search {
    /// Buat builder pencarian baru dari input pengguna (otomatis di-`trim`).
    pub fn new(term: impl Into<String>) -> Self {
        Self {
            term: term.into().trim().to_string(),
            columns: Vec::new(),
            related: Vec::new(),
            mode: SearchMode::Contains,
        }
    }

    /// Tambahkan daftar kolom utama yang dicari (mendukung 1–4 bagian identifier seperti `"h.no_spj"`).
    pub fn columns<I, S>(mut self, cols: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.columns.extend(cols.into_iter().map(Into::into));
        self
    }

    /// Tambahkan satu kolom utama ke daftar pencarian.
    pub fn column(mut self, col: impl Into<String>) -> Self {
        self.columns.push(col.into());
        self
    }

    /// Tambahkan subkueri `EXISTS (SELECT 1 FROM table WHERE fk = pk AND (...))` untuk tabel detail/relasi.
    pub fn related<I, S>(
        mut self,
        table: impl Into<String>,
        fk: impl Into<String>,
        pk: impl Into<String>,
        cols: I,
    ) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.related.push(RelatedSearch {
            table: table.into(),
            fk: fk.into(),
            pk: pk.into(),
            columns: cols.into_iter().map(Into::into).collect(),
        });
        self
    }

    /// Gunakan mode awalan `term%` (dapat memanfaatkan indeks pada sebagian besar database).
    pub fn starts_with(mut self) -> Self {
        self.mode = SearchMode::StartsWith;
        self
    }

    /// Gunakan mode pencocokan persis (`=`).
    pub fn exact(mut self) -> Self {
        self.mode = SearchMode::Exact;
        self
    }

    /// Gunakan mode multi-kata (`AND` antar kata, `OR` antar kolom).
    pub fn words(mut self) -> Self {
        self.mode = SearchMode::Words;
        self
    }

    fn cap_term(s: &str) -> String {
        s.chars().take(MAX_TERM_CHARS).collect()
    }

    fn like_keyword(dialect: DatabaseKind) -> &'static str {
        if dialect == DatabaseKind::Postgres {
            "ILIKE"
        } else {
            "LIKE"
        }
    }

    fn build_column_cond(
        col_ident: &Ident,
        word: &str,
        mode: SearchMode,
        dialect: DatabaseKind,
        qualify_base: Option<&str>,
    ) -> Cond {
        let col_sql = col_ident.qualify(qualify_base);
        match mode {
            SearchMode::Exact => Cond::Cmp(col_ident.clone(), Op::Eq, Value::Text(word.to_string())),
            SearchMode::StartsWith => {
                let pat = format!("{}%", escape_like(word));
                Cond::Raw(
                    format!("{} {} ? ESCAPE '\\'", col_sql, Self::like_keyword(dialect)),
                    vec![Value::Text(pat)],
                )
            }
            SearchMode::Contains | SearchMode::Words => {
                let pat = format!("%{}%", escape_like(word));
                Cond::Raw(
                    format!("{} {} ? ESCAPE '\\'", col_sql, Self::like_keyword(dialect)),
                    vec![Value::Text(pat)],
                )
            }
        }
    }

    fn build_word_group(
        parsed_cols: &[Ident],
        parsed_rel: &[(TableRef, Ident, Ident, Vec<Ident>)],
        word: &str,
        mode: SearchMode,
        dialect: DatabaseKind,
        qualify_base: Option<&str>,
    ) -> Option<Cond> {
        let mut or_items: Vec<(Joiner, Cond)> = Vec::new();

        for col_ident in parsed_cols {
            let cond = Self::build_column_cond(col_ident, word, mode, dialect, qualify_base);
            or_items.push((Joiner::Or, cond));
        }

        for (table_ref, fk_ident, pk_ident, rel_cols) in parsed_rel {
            if rel_cols.is_empty() {
                continue;
            }
            let mut rel_parts = Vec::with_capacity(rel_cols.len());
            let mut rel_binds = Vec::with_capacity(rel_cols.len());
            for rc in rel_cols {
                let rc_sql = rc.as_str();
                match mode {
                    SearchMode::Exact => {
                        rel_parts.push(format!("{} = ?", rc_sql));
                        rel_binds.push(Value::Text(word.to_string()));
                    }
                    SearchMode::StartsWith => {
                        rel_parts.push(format!("{} {} ? ESCAPE '\\'", rc_sql, Self::like_keyword(dialect)));
                        rel_binds.push(Value::Text(format!("{}%", escape_like(word))));
                    }
                    SearchMode::Contains | SearchMode::Words => {
                        rel_parts.push(format!("{} {} ? ESCAPE '\\'", rc_sql, Self::like_keyword(dialect)));
                        rel_binds.push(Value::Text(format!("%{}%", escape_like(word))));
                    }
                }
            }

            let exists_sql = format!(
                "SELECT 1 FROM {} WHERE {} = {} AND ({})",
                table_ref.from_sql(),
                fk_ident.as_str(),
                pk_ident.qualify(qualify_base),
                rel_parts.join(" OR ")
            );
            or_items.push((
                Joiner::Or,
                Cond::Exists(
                    Box::new(SubQuery {
                        sql: exists_sql,
                        binds: rel_binds,
                    }),
                    false,
                ),
            ));
        }

        if or_items.is_empty() {
            None
        } else {
            Some(Cond::Group(or_items))
        }
    }

    /// Kompilasi [`Search`] menjadi satu [`Cond::Group`] terisolasi, atau `Ok(None)` bila kata kunci kosong.
    pub fn compile(
        &self,
        dialect: DatabaseKind,
        qualify_base: Option<&str>,
    ) -> Result<Option<Cond>, String> {
        if self.term.is_empty() || (self.columns.is_empty() && self.related.is_empty()) {
            return Ok(None);
        }

        let mut parsed_cols = Vec::with_capacity(self.columns.len());
        for c in &self.columns {
            parsed_cols.push(Ident::parse(c, &[])?);
        }

        let mut parsed_rel = Vec::with_capacity(self.related.len());
        for r in &self.related {
            let tbl = parse_table_ref(&r.table)?;
            let fk = Ident::parse(&r.fk, &[])?;
            let pk = Ident::parse(&r.pk, &[])?;
            let mut rcols = Vec::with_capacity(r.columns.len());
            for rc in &r.columns {
                rcols.push(Ident::parse(rc, &[])?);
            }
            parsed_rel.push((tbl, fk, pk, rcols));
        }

        if self.mode == SearchMode::Words {
            let words: Vec<String> = self
                .term
                .split_whitespace()
                .map(Self::cap_term)
                .filter(|w| !w.is_empty())
                .collect();
            if words.is_empty() {
                return Ok(None);
            }
            let mut and_groups = Vec::with_capacity(words.len());
            for w in &words {
                if let Some(group) =
                    Self::build_word_group(&parsed_cols, &parsed_rel, w, self.mode, dialect, qualify_base)
                {
                    and_groups.push((Joiner::And, group));
                }
            }
            if and_groups.is_empty() {
                Ok(None)
            } else if and_groups.len() == 1 {
                Ok(Some(and_groups.remove(0).1))
            } else {
                Ok(Some(Cond::Group(and_groups)))
            }
        } else {
            let term = Self::cap_term(&self.term);
            Ok(Self::build_word_group(
                &parsed_cols,
                &parsed_rel,
                &term,
                self.mode,
                dialect,
                qualify_base,
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cond::compile_conditions_with_base;

    #[test]
    fn test_empty_term_produces_no_condition() {
        let s = Search::new("   ").columns(["a", "b"]);
        assert!(s.compile(DatabaseKind::Sqlite, None).unwrap().is_none());
    }

    #[test]
    fn test_search_rejects_invalid_identifiers() {
        let s = Search::new("abc").columns(["a; DROP TABLE users"]);
        assert!(s.compile(DatabaseKind::Sqlite, None).is_err());
    }

    #[test]
    fn test_search_sql_snapshot_across_dialects_and_escaping() {
        let s = Search::new("100%_obat")
            .columns(["h.no_spj", "h.nama_spj"])
            .related("dbo.ap_spj_detail AS d", "d.no_spj", "h.no_spj", ["d.no_faktur"]);

        let pg_cond = s.compile(DatabaseKind::Postgres, None).unwrap().unwrap();
        let pg_compiled = compile_conditions_with_base(&[(Joiner::And, pg_cond)], None, None, DatabaseKind::Postgres);
        assert!(pg_compiled.sql.contains("ILIKE ? ESCAPE '\\'"));
        assert!(pg_compiled.sql.contains("EXISTS (SELECT 1 FROM dbo.ap_spj_detail AS d WHERE d.no_spj = h.no_spj"));
        assert_eq!(pg_compiled.binds.len(), 3);
        assert_eq!(pg_compiled.binds[0], Value::Text("%100\\%\\_obat%".to_string()));

        let sqlite_cond = s.compile(DatabaseKind::Sqlite, None).unwrap().unwrap();
        let sqlite_compiled = compile_conditions_with_base(&[(Joiner::And, sqlite_cond)], None, None, DatabaseKind::Sqlite);
        assert!(sqlite_compiled.sql.contains("LIKE ? ESCAPE '\\'"));
        assert!(!sqlite_compiled.sql.contains("ILIKE"));
    }

    #[test]
    fn test_search_modes_and_length_cap() {
        let long_term = "a".repeat(150);
        let sw = Search::new(long_term).columns(["nama"]).starts_with();
        let cond = sw.compile(DatabaseKind::Sqlite, None).unwrap().unwrap();
        let compiled = compile_conditions_with_base(&[(Joiner::And, cond)], None, None, DatabaseKind::Sqlite);
        assert_eq!(
            compiled.binds[0],
            Value::Text(format!("{}%", "a".repeat(100)))
        );

        let words = Search::new("obat resep").columns(["nama", "kode"]).words();
        let wcond = words.compile(DatabaseKind::Sqlite, None).unwrap().unwrap();
        let wcompiled = compile_conditions_with_base(&[(Joiner::And, wcond)], None, None, DatabaseKind::Sqlite);
        assert_eq!(wcompiled.binds.len(), 4);
        assert!(wcompiled.sql.contains(" AND "));
        assert!(wcompiled.sql.contains(" OR "));
    }
}
