use crate::laws::{LawDocument, LawItem, LawsDatabase};

#[derive(Debug, Clone)]
pub struct ParsedVariant {
    /// E.g. "ч.1", "ч.2", or "" for single-part articles
    pub part_label: String,
    /// Full numeric ref e.g. "37.1" or "39"
    pub full_num: String,
    /// Prison term in years (УК)
    pub years: u32,
    /// Administrative arrest in days (КоАП)
    pub arrest_days: u32,
    /// Fine range in rubles
    pub fine_min: u32,
    pub fine_max: u32,
    /// Wanted stars from `СПРП «★...»`
    pub stars: u8,
    /// Includes driving license revocation
    pub license_revoke: bool,
}

impl ParsedVariant {
    pub fn summary(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if self.years > 0 {
            parts.push(format_years(self.years));
        }
        if self.arrest_days > 0 {
            parts.push(format!("{} сут. арест", self.arrest_days));
        }
        if self.fine_max > 0 {
            if self.fine_min == self.fine_max {
                parts.push(format!("{} ₽", format_rub(self.fine_max)));
            } else {
                parts.push(format!(
                    "{}–{} ₽",
                    format_rub(self.fine_min),
                    format_rub(self.fine_max)
                ));
            }
        }
        if self.license_revoke {
            parts.push("лиш. прав".into());
        }
        if self.stars > 0 {
            parts.push("★".repeat(self.stars as usize));
        }
        if parts.is_empty() {
            "без срока".into()
        } else {
            parts.join(" • ")
        }
    }
}

#[derive(Debug, Clone)]
pub struct CalcEntry {
    pub doc_id: String,
    /// Short code tag for generated text, e.g. "УК" or "КоАП"
    pub code_tag: String,
    /// Article number e.g. "38" or "9.1"
    pub article_num: String,
    /// Human title snippet
    pub title: String,
    /// Parsed parts/variants (always >= 1)
    pub variants: Vec<ParsedVariant>,
    /// Index into `variants`
    pub selected_variant: usize,
}

impl CalcEntry {
    pub fn active(&self) -> &ParsedVariant {
        &self.variants[self.selected_variant.min(self.variants.len().saturating_sub(1))]
    }

    pub fn short_label(&self) -> String {
        let v = self.active();
        if !v.part_label.is_empty() {
            format!("{} {}", v.full_num, self.code_tag)
        } else {
            format!("{} {}", self.article_num, self.code_tag)
        }
    }

    pub fn full_label(&self) -> String {
        let v = self.active();
        let law_full = match self.doc_id.as_str() {
            "uk" => "УК РФ",
            "koap" => "КоАП РФ",
            _ => &self.code_tag,
        };
        if !v.part_label.is_empty() {
            format!("{} ст. {} {}", v.part_label, self.article_num, law_full)
        } else {
            format!("ст. {} {}", self.article_num, law_full)
        }
    }
}

#[derive(Debug, Clone)]
pub struct CalcSummary {
    pub raw_years: u32,
    pub total_years: u32,
    pub capped_by_30_2: bool,
    pub koap_arrest_converted: bool,
    pub arrest_days_only: u32,
    pub fine_min: u32,
    pub fine_max: u32,
    pub max_stars: u8,
    pub license_revoke: bool,
}

pub fn is_calculable_doc(doc_id: &str) -> bool {
    doc_id == "uk" || doc_id == "koap"
}

pub fn code_tag_for(doc: &LawDocument) -> String {
    match doc.id.as_str() {
        "uk" => "УК".into(),
        "koap" => "КоАП".into(),
        "pdd" => "ПДД".into(),
        "upk" => "УПК".into(),
        "pk" => "ПК".into(),
        "tk" => "ТК".into(),
        _ => doc.short_name.clone(),
    }
}

pub fn build_entry(doc: &LawDocument, item: &LawItem) -> CalcEntry {
    let variants = parse_article_variants(&item.number, &item.body);
    // Clean short title without leading "Статья X. "
    let title = if let Some(rest) = item.header.strip_prefix("Статья ") {
        let trimmed = rest
            .trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == '-' || c == ' ');
        trimmed.trim().to_string()
    } else {
        item.header.clone()
    };
    CalcEntry {
        doc_id: doc.id.clone(),
        code_tag: code_tag_for(doc),
        article_num: item.number.clone(),
        title,
        variants,
        selected_variant: 0,
    }
}

pub fn compute_summary(entries: &[CalcEntry], apply_cap_15: bool) -> CalcSummary {
    let mut uk_years = 0u32;
    let mut has_uk_prison = false;
    let mut total_arrest_days = 0u32;
    let mut fine_min = 0u32;
    let mut fine_max = 0u32;
    let mut max_stars = 0u8;
    let mut license_revoke = false;

    for e in entries {
        let v = e.active();
        if v.years > 0 {
            uk_years += v.years;
            has_uk_prison = true;
        }
        if v.arrest_days > 0 {
            total_arrest_days += v.arrest_days;
        }
        fine_min += v.fine_min;
        fine_max += v.fine_max;
        if v.stars > max_stars {
            max_stars = v.stars;
        }
        if v.license_revoke {
            license_revoke = true;
        }
    }

    // Per ст. 30.4 УК РФ: if subjected to UK imprisonment AND KoAP arrest, arrest converts to +1 year
    let koap_arrest_converted = has_uk_prison && total_arrest_days > 0;
    let raw_years = uk_years + if koap_arrest_converted { 1 } else { 0 };
    let capped_by_30_2 = apply_cap_15 && raw_years > 15;
    let total_years = if apply_cap_15 {
        raw_years.min(15)
    } else {
        raw_years
    };

    CalcSummary {
        raw_years,
        total_years,
        capped_by_30_2,
        koap_arrest_converted,
        arrest_days_only: if koap_arrest_converted {
            0
        } else {
            total_arrest_days
        },
        fine_min,
        fine_max,
        max_stars,
        license_revoke,
    }
}

pub fn format_reason_text(entries: &[CalcEntry], full_style: bool) -> String {
    if entries.is_empty() {
        return String::new();
    }
    let mut sorted: Vec<&CalcEntry> = entries.iter().collect();
    sorted.sort_by(|a, b| {
        let ca = if a.doc_id == "uk" {
            0
        } else if a.doc_id == "koap" {
            1
        } else {
            2
        };
        let cb = if b.doc_id == "uk" {
            0
        } else if b.doc_id == "koap" {
            1
        } else {
            2
        };
        ca.cmp(&cb)
            .then_with(|| cmp_article_num(&a.article_num, &b.article_num))
    });

    sorted
        .into_iter()
        .map(|e| {
            if full_style {
                e.full_label()
            } else {
                e.short_label()
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn cmp_article_num(a: &str, b: &str) -> std::cmp::Ordering {
    let parse_parts = |s: &str| -> Vec<u32> {
        s.split(|c: char| c == '.' || c == '-')
            .filter_map(|p| p.parse::<u32>().ok())
            .collect()
    };
    parse_parts(a).cmp(&parse_parts(b)).then_with(|| a.cmp(b))
}

pub fn search_calculable<'a>(
    db: &'a LawsDatabase,
    query: &str,
    max_results: usize,
) -> Vec<(usize, usize, &'a LawDocument, &'a LawItem)> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let q_clean = q
        .replace("ук", "")
        .replace("коап", "")
        .replace("статья", "")
        .replace("ст.", "")
        .trim()
        .to_string();

    let mut out: Vec<(u8, usize, usize, &'a LawDocument, &'a LawItem)> = Vec::new();
    for (di, doc) in db.laws.iter().enumerate() {
        if !is_calculable_doc(&doc.id) {
            continue;
        }
        // Optional filter by "ук" / "коап"
        if q.contains("ук") && doc.id != "uk" {
            continue;
        }
        if q.contains("коап") && doc.id != "koap" {
            continue;
        }
        for (ii, item) in doc.items.iter().enumerate() {
            if item.kind != "article" {
                continue;
            }
            let num_query = if !q_clean.is_empty() { &q_clean } else { &q };
            let score = if item.number_lc == *num_query {
                0
            } else if item.number_lc.starts_with(num_query)
                && num_query.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false)
            {
                1
            } else if item.header_lc.contains(num_query) {
                2
            } else if item.body_lc.contains(num_query) {
                3
            } else {
                continue;
            };
            out.push((score, di, ii, doc, item));
        }
    }
    out.sort_by_key(|t| (t.0, if t.3.id == "uk" { 0 } else { 1 }, t.2));
    out.truncate(max_results);
    out.into_iter().map(|t| (t.1, t.2, t.3, t.4)).collect()
}

pub fn format_years(n: u32) -> String {
    let mod100 = n % 100;
    let mod10 = n % 10;
    let word = if (11..=14).contains(&mod100) {
        "лет"
    } else if mod10 == 1 {
        "год"
    } else if (2..=4).contains(&mod10) {
        "года"
    } else {
        "лет"
    };
    format!("{} {}", n, word)
}

pub fn format_rub(n: u32) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + 3);
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(' ');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

// ---------- Punishment Text Parser (tuned for exact RMRP UK/KoAP wording) ----------
fn parse_article_variants(article_num: &str, body: &str) -> Vec<ParsedVariant> {
    let parts = split_article_parts(article_num, body);
    if !parts.is_empty() {
        let mut variants = Vec::new();
        for (part_num, part_text) in parts {
            let v = parse_single_punishment(&part_num, part_text);
            if v.years > 0 || v.arrest_days > 0 || v.fine_max > 0 || v.stars > 0 || v.license_revoke {
                let short_part = part_num
                    .rsplit('.')
                    .next()
                    .map(|p| format!("ч.{}", p))
                    .unwrap_or_default();
                variants.push(ParsedVariant {
                    part_label: short_part,
                    full_num: part_num,
                    ..v
                });
            }
        }
        if !variants.is_empty() {
            return variants;
        }
    }

    vec![parse_single_punishment(article_num, body)]
}

fn split_article_parts<'a>(article_num: &str, body: &'a str) -> Vec<(String, &'a str)> {
    if article_num.is_empty() {
        return Vec::new();
    }
    let prefix = format!("{}.", article_num);
    let mut markers: Vec<(String, usize)> = Vec::new();
    let mut offset = 0usize;
    for line in body.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed.strip_prefix(&prefix) {
            let sub_digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if !sub_digits.is_empty() {
                let after = &rest[sub_digits.len()..];
                if after.starts_with('.') || after.starts_with(' ') || after.starts_with('\t') {
                    let full_num = format!("{}.{}", article_num, sub_digits);
                    markers.push((full_num, offset));
                }
            }
        }
        offset += line.len();
    }
    if markers.len() < 2 {
        return Vec::new();
    }
    let mut result = Vec::new();
    for i in 0..markers.len() {
        let start = markers[i].1;
        let end = if i + 1 < markers.len() {
            markers[i + 1].1
        } else {
            body.len()
        };
        result.push((markers[i].0.clone(), &body[start..end]));
    }
    result
}

fn parse_single_punishment(full_num: &str, text: &str) -> ParsedVariant {
    let low = text.to_lowercase();
    let years = parse_years(&low).unwrap_or(0);
    let arrest_days = parse_arrest_days(&low).unwrap_or(0);
    let (fine_min, fine_max) = parse_fines(text);
    let stars = parse_stars(text);
    let license_revoke = low.contains("лишение права на управление")
        || low.contains("лишением права на управление");

    ParsedVariant {
        part_label: String::new(),
        full_num: full_num.to_string(),
        years,
        arrest_days,
        fine_min,
        fine_max,
        stars,
        license_revoke,
    }
}

fn word_to_num(tok: &str) -> Option<u32> {
    if let Ok(n) = tok.parse::<u32>() {
        return Some(n);
    }
    let n = match tok {
        "одного" | "один" | "одной" | "одну" => 1,
        "двух" | "два" | "две" => 2,
        "трех" | "трёх" | "три" => 3,
        "четырех" | "четырёх" | "четыре" => 4,
        "пяти" | "пять" => 5,
        "шести" | "шесть" => 6,
        "семи" | "семь" => 7,
        "восьми" | "восемь" => 8,
        "девяти" | "девять" => 9,
        "десяти" | "десять" => 10,
        "одиннадцати" | "одиннадцать" => 11,
        "двенадцати" | "двенадцать" => 12,
        "тринадцати" | "тринадцать" => 13,
        "четырнадцати" | "четырнадцать" => 14,
        "пятнадцати" | "пятнадцать" => 15,
        "шестнадцати" | "шестнадцать" => 16,
        "семнадцати" | "семнадцать" => 17,
        "восемнадцати" | "восемнадцать" => 18,
        "девятнадцати" | "девятнадцать" => 19,
        "двадцати" | "двадцать" => 20,
        "тридцати" | "тридцать" => 30,
        _ => return None,
    };
    Some(n)
}

fn parse_years(low: &str) -> Option<u32> {
    let mut search = low;
    while let Some(pos) = search.find("лишени") {
        let slice = &search[pos..];
        if let Some(sv) = slice.find("свободы") {
            let after = &slice[sv + "свободы".len()..];
            let tokens: Vec<&str> = after
                .split(|c: char| !c.is_alphabetic() && !c.is_ascii_digit())
                .filter(|s| !s.is_empty())
                .take(8)
                .collect();
            for i in 0..tokens.len() {
                if let Some(val) = word_to_num(tokens[i]) {
                    if let Some(next) = tokens.get(i + 1) {
                        if next.starts_with("год") || *next == "лет" {
                            if val <= 50 {
                                return Some(val);
                            }
                        }
                    }
                }
            }
        }
        search = &slice["лишени".len()..];
    }
    None
}

fn parse_arrest_days(low: &str) -> Option<u32> {
    let pos = low.find("арест")?;
    let after = &low[pos..];
    let tokens: Vec<&str> = after
        .split(|c: char| !c.is_alphabetic() && !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .take(10)
        .collect();
    for i in 0..tokens.len() {
        if let Some(val) = word_to_num(tokens[i]) {
            if let Some(next) = tokens.get(i + 1) {
                if next.starts_with("сут") {
                    return Some(val);
                }
            }
        }
    }
    None
}

fn parse_fines(text: &str) -> (u32, u32) {
    let mut nums = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('(') {
        let after = &rest[open + 1..];
        let Some(close) = after.find(')') else {
            break;
        };
        let inside = after[..close].trim();
        let cleaned = inside.replace(['.', ' ', '\u{00a0}'], "");
        if cleaned.len() >= 4
            && cleaned.len() <= 8
            && cleaned.chars().all(|c| c.is_ascii_digit())
        {
            if let Ok(v) = cleaned.parse::<u32>() {
                nums.push(v);
            }
        }
        rest = &after[close + 1..];
    }
    if nums.is_empty() {
        (0, 0)
    } else {
        (nums[0], *nums.last().unwrap())
    }
}

fn parse_stars(text: &str) -> u8 {
    if let Some(pos) = text.find("СПРП") {
        let after = &text[pos..];
        let star_count = after
            .chars()
            .take(24)
            .filter(|&c| c == '★')
            .count();
        return star_count.min(6) as u8;
    }
    0
}
