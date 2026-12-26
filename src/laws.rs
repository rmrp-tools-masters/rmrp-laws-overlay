use serde::Deserialize;
use std::path::PathBuf;

const BUNDLED_LAWS_JSON: &str = include_str!("../data/laws.json");
const BUNDLED_RULES_JSON: &str = include_str!("../data/rules.json");

#[derive(Debug, Clone, Deserialize, serde::Serialize)]
pub struct LawsDatabase {
    pub source: String,
    pub fetched_at: String,
    pub laws: Vec<LawDocument>,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize, serde::Serialize)]
pub struct LawDocument {
    pub id: String,
    pub short_name: String,
    pub title: String,
    pub category: String,
    #[serde(default)]
    pub order: i32,
    pub url: String,
    #[serde(default)]
    pub article_count: usize,
    #[serde(default)]
    pub updates_count: usize,
    #[serde(default)]
    pub last_update: String,
    pub items: Vec<LawItem>,
}

#[derive(Debug, Clone, Deserialize, serde::Serialize)]
pub struct LawItem {
    /// "preamble" | "section" | "chapter" | "article" | "text"
    pub kind: String,
    pub header: String,
    #[serde(default)]
    pub number: String,
    #[serde(default)]
    pub body: String,
    #[serde(skip)]
    pub header_lc: String,
    #[serde(skip)]
    pub body_lc: String,
    #[serde(skip)]
    pub number_lc: String,
}

impl LawsDatabase {
    pub fn load() -> Self {
        Self::load_with("laws.json", BUNDLED_LAWS_JSON, "Встроенная база законов data/laws.json повреждена")
    }

    pub fn load_rules() -> Self {
        Self::load_with("rules.json", BUNDLED_RULES_JSON, "Встроенная база правил data/rules.json повреждена")
    }

    pub fn precompute_search_fields(&mut self) {
        for law in &mut self.laws {
            for item in &mut law.items {
                item.header_lc = item.header.to_lowercase();
                item.body_lc = item.body.to_lowercase();
                item.number_lc = item.number.to_lowercase();
            }
        }
    }

    fn load_with(filename: &str, bundled: &str, err_msg: &str) -> Self {
        let mut db: LawsDatabase = Self::try_load_external(filename)
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| serde_json::from_str(bundled).expect(err_msg));

        db.precompute_search_fields();
        db
    }

    fn try_load_external(filename: &str) -> Option<String> {
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                candidates.push(dir.join(filename));
                candidates.push(dir.join("data").join(filename));
            }
        }
        if let Some(appdata) = crate::config::AppConfig::appdata_dir() {
            candidates.push(appdata.join(filename));
        }
        for path in candidates {
            if path.exists() {
                if let Ok(text) = std::fs::read_to_string(&path) {
                    let trimmed = text.trim_start_matches('\u{feff}');
                    if !trimmed.trim().is_empty() {
                        return Some(trimmed.to_string());
                    }
                }
            }
        }
        None
    }

    pub fn total_articles(&self) -> usize {
        self.laws.iter().map(|l| l.article_count).sum()
    }
}

#[derive(Debug, Clone)]
pub struct SearchHit {
    pub law_idx: usize,
    pub item_idx: usize,
    pub score: u8,
}

pub fn search_laws(
    db: &LawsDatabase,
    query: &str,
    scope_law_idx: Option<usize>,
    max_results: usize,
) -> Vec<SearchHit> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    // Clean "ст." / "статья" / "п." / "пункт" prefix for numeric article/rule lookup
    let q_num = q
        .trim_start_matches("статья")
        .trim_start_matches("ст.")
        .trim_start_matches("ст")
        .trim_start_matches("пункт")
        .trim_start_matches("п.")
        .trim_start_matches("п ")
        .trim()
        .to_string();
    let tokens: Vec<&str> = q.split_whitespace().filter(|s| !s.is_empty()).collect();

    let mut hits: Vec<SearchHit> = Vec::new();

    let law_range: Vec<usize> = match scope_law_idx {
        Some(idx) if idx < db.laws.len() => vec![idx],
        _ => (0..db.laws.len()).collect(),
    };

    for law_idx in law_range {
        let law = &db.laws[law_idx];
        for (item_idx, item) in law.items.iter().enumerate() {
            if item.kind == "chapter" || item.kind == "section" {
                if item.body.is_empty() && !item.header_lc.contains(&q) {
                    continue;
                }
            }

            let score = if !q_num.is_empty()
                && !item.number_lc.is_empty()
                && item.number_lc == q_num
            {
                0 // Exact article number match
            } else if !q_num.is_empty()
                && !item.number_lc.is_empty()
                && item.number_lc.starts_with(&q_num)
                && q_num.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false)
            {
                1 // Prefix article number match (e.g. "12" matches "12.1")
            } else if item.header_lc.contains(&q) {
                2 // Exact phrase in header
            } else if tokens.len() > 1
                && tokens.iter().all(|t| item.header_lc.contains(t))
            {
                3 // All tokens in header
            } else if item.body_lc.contains(&q) {
                4 // Exact phrase in body
            } else if tokens.len() > 1
                && tokens
                    .iter()
                    .all(|t| item.header_lc.contains(t) || item.body_lc.contains(t))
            {
                5 // All tokens across header+body
            } else {
                continue;
            };

            hits.push(SearchHit {
                law_idx,
                item_idx,
                score,
            });
        }
    }

    hits.sort_by_key(|h| (h.score, h.law_idx, h.item_idx));
    hits.truncate(max_results);
    hits
}

pub fn make_snippet(body: &str, query: &str, max_chars: usize) -> String {
    let flat: String = body
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if flat.chars().count() <= max_chars {
        return flat;
    }

    let q_lc = query.trim().to_lowercase();
    let flat_lc = flat.to_lowercase();
    if !q_lc.is_empty() {
        if let Some(byte_pos) = flat_lc.find(&q_lc) {
            let char_pos = flat_lc[..byte_pos].chars().count();
            let start_char = char_pos.saturating_sub(45);
            let slice: String = flat.chars().skip(start_char).take(max_chars).collect();
            let prefix = if start_char > 0 { "…" } else { "" };
            return format!("{}{}…", prefix, slice.trim());
        }
    }
    let slice: String = flat.chars().take(max_chars).collect();
    format!("{}…", slice.trim())
}

/// Builds a clean one-click RP / admin citation template for copying into chat or report.
pub fn format_copy_template(is_admin: bool, doc: &LawDocument, item: &LawItem) -> String {
    if is_admin {
        let punishment = extract_punishment(&item.body);
        let base = if !item.number.is_empty() {
            format!("п. {} {}", item.number, doc.short_name)
        } else {
            format!("{} ({})", item.header, doc.short_name)
        };
        match punishment {
            Some(p) => format!("{} [{}]", base, p),
            None => base,
        }
    } else if !item.number.is_empty() {
        format!("ст. {} {}", item.number, doc.short_name)
    } else {
        format!("{} ({})", item.header, doc.short_name)
    }
}

/// Extracts the last bracketed punishment measure like `[Demorgan 120 минут]` or `[Ban 3-7 дней]`.
pub fn extract_punishment(body: &str) -> Option<String> {
    let mut found: Option<String> = None;
    let mut rest = body;
    while let Some(start) = rest.find('[') {
        let after = &rest[start + 1..];
        let Some(end) = after.find(']') else {
            break;
        };
        let inside = after[..end].trim();
        let low = inside.to_lowercase();
        let looks_like_punishment = [
            "demorgan", "деморган", "ban", "бан", "warn", "варн", "mute", "мут",
            "kick", "кик", "выговор", "предупрежд", "снят", "чс", "jail", "джайл",
            "увольнен", "откат", "штраф", "блокировк", "минут", "дней", "часов",
        ]
        .iter()
        .any(|k| low.contains(k));
        if !inside.is_empty() && inside.chars().count() <= 90 && looks_like_punishment {
            found = Some(inside.to_string());
        }
        rest = &after[end + 1..];
    }
    found
}
