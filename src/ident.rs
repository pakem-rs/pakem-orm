use crate::connection::DatabaseKind;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdentPart {
    Bare(String),
    BracketQuoted(String),
    DoubleQuoted(String),
    BacktickQuoted(String),
    Wildcard,
}

impl IdentPart {
    pub fn to_sql(&self) -> String {
        match self {
            IdentPart::Bare(s) => s.clone(),
            IdentPart::Wildcard => "*".to_string(),
            IdentPart::BracketQuoted(s) => format!("[{}]", s.replace(']', "]]")),
            IdentPart::DoubleQuoted(s) => format!("\"{}\"", s.replace('"', "\"\"")),
            IdentPart::BacktickQuoted(s) => format!("`{}`", s.replace('`', "``")),
        }
    }

    pub fn raw_name(&self) -> Option<&str> {
        match self {
            IdentPart::Bare(s)
            | IdentPart::BracketQuoted(s)
            | IdentPart::DoubleQuoted(s)
            | IdentPart::BacktickQuoted(s) => Some(s.as_str()),
            IdentPart::Wildcard => None,
        }
    }
}

/// Identifier SQL terstruktur 1–4 bagian (`[A-Za-z_][A-Za-z0-9_$#@]*`, `[...]`, `"..."`, `` `...` ``).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ident {
    pub parts: Vec<IdentPart>,
}

fn is_valid_bare_ident(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '$' | '#' | '@'))
}

/// Parse satu bagian identifier dari awal `s`, mengembalikan `(IdentPart, sisa_string)`.
fn parse_one_part(s: &str) -> Result<(IdentPart, &str), String> {
    let bytes = s.as_bytes();
    if bytes.is_empty() {
        return Err("Bagian identifier tidak boleh kosong".to_string());
    }

    match bytes[0] {
        b'[' => {
            let mut out = String::new();
            let mut idx = 1;
            while idx < bytes.len() {
                if bytes[idx] == b']' {
                    if idx + 1 < bytes.len() && bytes[idx + 1] == b']' {
                        out.push(']');
                        idx += 2;
                        continue;
                    }
                    if out.is_empty() {
                        return Err("Quoted identifier '[]' tidak boleh kosong".to_string());
                    }
                    return Ok((IdentPart::BracketQuoted(out), &s[idx + 1..]));
                }
                let ch = s[idx..].chars().next().ok_or("Invalid UTF-8")?;
                out.push(ch);
                idx += ch.len_utf8();
            }
            Err("Bracket identifier '[' tidak ditutup".to_string())
        }
        b'"' => {
            let mut out = String::new();
            let mut idx = 1;
            while idx < bytes.len() {
                if bytes[idx] == b'"' {
                    if idx + 1 < bytes.len() && bytes[idx + 1] == b'"' {
                        out.push('"');
                        idx += 2;
                        continue;
                    }
                    if out.is_empty() {
                        return Err("Quoted identifier '\"\"' tidak boleh kosong".to_string());
                    }
                    return Ok((IdentPart::DoubleQuoted(out), &s[idx + 1..]));
                }
                let ch = s[idx..].chars().next().ok_or("Invalid UTF-8")?;
                out.push(ch);
                idx += ch.len_utf8();
            }
            Err("Double-quoted identifier '\"' tidak ditutup".to_string())
        }
        b'`' => {
            let mut out = String::new();
            let mut idx = 1;
            while idx < bytes.len() {
                if bytes[idx] == b'`' {
                    if idx + 1 < bytes.len() && bytes[idx + 1] == b'`' {
                        out.push('`');
                        idx += 2;
                        continue;
                    }
                    if out.is_empty() {
                        return Err("Quoted identifier '``' tidak boleh kosong".to_string());
                    }
                    return Ok((IdentPart::BacktickQuoted(out), &s[idx + 1..]));
                }
                let ch = s[idx..].chars().next().ok_or("Invalid UTF-8")?;
                out.push(ch);
                idx += ch.len_utf8();
            }
            Err("Backtick identifier '`' tidak ditutup".to_string())
        }
        b'*' => Ok((IdentPart::Wildcard, &s[1..])),
        _ => {
            let mut end = 0;
            for (i, ch) in s.char_indices() {
                if ch == '.' || ch.is_ascii_whitespace() {
                    break;
                }
                end = i + ch.len_utf8();
            }
            let token = &s[..end];
            if !is_valid_bare_ident(token) {
                return Err(format!("Invalid SQL identifier: '{}'", token));
            }
            Ok((IdentPart::Bare(token.to_string()), &s[end..]))
        }
    }
}

/// Parse chain identifier `part(.part)*` dari awal string dan kembalikan `(Ident, sisa_string)`.
fn parse_ident_prefix(input: &str, allow_wildcard: bool) -> Result<(Ident, &str), String> {
    let mut rest = input.trim_start();
    if rest.is_empty() {
        return Err("Identifier tidak boleh kosong".to_string());
    }

    let mut parts = Vec::new();
    loop {
        let (part, after) = parse_one_part(rest)?;
        let is_wildcard = matches!(part, IdentPart::Wildcard);
        parts.push(part);

        if parts.len() > 4 {
            return Err(format!(
                "Identifier '{}' melebihi batas maksimal 4 bagian",
                input.trim()
            ));
        }

        if let Some(next) = after.strip_prefix('.') {
            if is_wildcard {
                return Err("Wildcard '*' hanya diizinkan pada bagian terakhir".to_string());
            }
            if next.is_empty() || next.starts_with('.') {
                return Err(format!("Bagian kosong pada identifier: '{}'", input.trim()));
            }
            rest = next;
        } else {
            if is_wildcard && !allow_wildcard {
                return Err("Wildcard '*' hanya diizinkan di dalam klausa SELECT".to_string());
            }
            return Ok((Ident { parts }, after));
        }
    }
}

impl Ident {
    /// Parse identifier 1–4 bagian menggunakan tokenizer deterministik.
    pub fn parse(input: &str, allow_wildcard: bool) -> Result<Self, String> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err("Identifier tidak boleh kosong".to_string());
        }
        let (ident, rest) = parse_ident_prefix(trimmed, allow_wildcard)?;
        if !rest.trim().is_empty() {
            return Err(format!("Invalid SQL identifier: '{}'", input));
        }
        Ok(ident)
    }

    /// Parse identifier dengan validasi whitelist kolom (untuk `Model::COLUMNS` pada kolom 1-bagian).
    pub fn parse_with_allowed(input: &str, allowed: &[&str]) -> Result<Self, String> {
        let ident = Self::parse(input, false)?;
        if !allowed.is_empty() && ident.parts.len() == 1 {
            if let Some(col) = ident.parts[0].raw_name() {
                if !allowed.contains(&col) {
                    return Err(format!(
                        "Column '{}' is not in the model's allowed columns",
                        input
                    ));
                }
            }
        }
        Ok(ident)
    }

    pub fn validate_for_dialect(&self, dialect: DatabaseKind) -> Result<(), String> {
        match (self.parts.len(), dialect) {
            (1..=2, _) => Ok(()),
            (3, DatabaseKind::Mssql | DatabaseKind::Postgres | DatabaseKind::MySql) => Ok(()),
            (3, DatabaseKind::Sqlite) => Err("Identifier 3 bagian tidak didukung di SQLite".into()),
            (4, DatabaseKind::Mssql) => Ok(()),
            (4, _) => Err("Identifier 4 bagian hanya didukung di SQL Server".into()),
            _ => Err("Identifier maksimal 4 bagian".into()),
        }
    }

    pub fn to_sql(&self) -> String {
        self.parts
            .iter()
            .map(IdentPart::to_sql)
            .collect::<Vec<_>>()
            .join(".")
    }

    pub fn normalized_key(&self) -> String {
        self.parts
            .iter()
            .filter_map(IdentPart::raw_name)
            .map(|s| s.to_ascii_lowercase())
            .collect::<Vec<_>>()
            .join(".")
    }

    /// Prefix identifier 1-bagian (non-wildcard) dengan `base_ref` jika `base_ref` diberikan.
    pub fn qualify(&self, base_ref: Option<&str>) -> Self {
        if self.parts.len() == 1 && !matches!(self.parts[0], IdentPart::Wildcard) {
            if let Some(base) = base_ref.filter(|b| !b.is_empty()) {
                if let Ok(base_ident) = Ident::parse(base, false) {
                    let mut parts = base_ident.parts;
                    parts.push(self.parts[0].clone());
                    if parts.len() <= 4 {
                        return Ident { parts };
                    }
                }
            }
        }
        self.clone()
    }

    /// Periksa konsistensi alias: jika `dbo.pegawai` sudah punya alias `p`, tolak `dbo.pegawai.kolom`.
    pub fn check_alias_consistency(&self, alias_map: &[(String, String)]) -> Result<(), String> {
        if self.parts.len() < 2 || alias_map.is_empty() {
            return Ok(());
        }
        let table_prefix_ident = Ident {
            parts: self.parts[..self.parts.len() - 1].to_vec(),
        };
        let prefix_key = table_prefix_ident.normalized_key();
        for (tbl_key, alias) in alias_map {
            if prefix_key == *tbl_key {
                return Err(format!(
                    "Tabel '{}' sudah memiliki alias; gunakan alias '{}'",
                    table_prefix_ident.to_sql(),
                    alias
                ));
            }
        }
        Ok(())
    }
}

/// Hasil parsing referensi tabel + opsional alias (`dbo.pegawai AS p`, `[dbo].[pegawai] p`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableRef {
    pub table_ident: Ident,
    pub alias: Option<Ident>,
}

impl TableRef {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err("Invalid SQL table identifier: empty".to_string());
        }
        let (table_ident, rest) = parse_ident_prefix(trimmed, false)?;
        let rest_trimmed = rest.trim();
        if rest_trimmed.is_empty() {
            return Ok(Self {
                table_ident,
                alias: None,
            });
        }

        // Harus diawali spasi sebelum `AS <alias>` atau `<alias>`
        if !rest.starts_with(char::is_whitespace) {
            return Err(format!("Invalid SQL table or alias identifier: '{}'", raw));
        }

        let after_as = if rest_trimmed.len() >= 2
            && rest_trimmed[..2].eq_ignore_ascii_case("as")
            && rest_trimmed[2..].starts_with(char::is_whitespace)
        {
            rest_trimmed[2..].trim_start()
        } else {
            rest_trimmed
        };

        let alias_ident = Ident::parse(after_as, false)?;
        if alias_ident.parts.len() != 1 {
            return Err(format!("Alias tabel harus 1 bagian: '{}'", after_as));
        }

        Ok(Self {
            table_ident,
            alias: Some(alias_ident),
        })
    }

    pub fn table_sql(&self) -> String {
        self.table_ident.to_sql()
    }

    pub fn from_sql(&self) -> String {
        match &self.alias {
            Some(a) => format!("{} AS {}", self.table_ident.to_sql(), a.to_sql()),
            None => self.table_ident.to_sql(),
        }
    }

    pub fn alias_or_table_sql(&self) -> String {
        match &self.alias {
            Some(a) => a.to_sql(),
            None => self.table_ident.to_sql(),
        }
    }

    pub fn validate_for_dialect(&self, dialect: DatabaseKind) -> Result<(), String> {
        self.table_ident.validate_for_dialect(dialect)
    }
}
