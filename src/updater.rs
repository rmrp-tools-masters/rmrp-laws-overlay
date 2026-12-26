use crate::config::AppConfig;
use crate::laws::{LawDocument, LawItem, LawsDatabase};
use std::collections::HashMap;
use std::process::Command;
use std::sync::{Arc, Mutex};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

const BASE_URL: &str = "https://forum.rmrp.ru";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Default)]
pub struct UpdateState {
    pub running: bool,
    pub progress: String,
    pub last_result: Option<Result<String, String>>,
    pub new_laws: Option<LawsDatabase>,
    pub new_rules: Option<LawsDatabase>,
}

pub fn spawn_update(state: Arc<Mutex<UpdateState>>, ctx: eframe::egui::Context) {
    {
        let mut s = state.lock().unwrap();
        if s.running {
            return;
        }
        s.running = true;
        s.last_result = None;
        s.progress = "Подключение к forum.rmrp.ru…".into();
    }
    ctx.request_repaint();

    std::thread::spawn(move || {
        let res = run_full_update(&state, &ctx);
        {
            let mut s = state.lock().unwrap();
            s.running = false;
            match res {
                Ok((laws_db, rules_db)) => {
                    let msg = format!(
                        "Обновлено: {} законов, {} разделов правил",
                        laws_db.laws.len(),
                        rules_db.laws.len()
                    );
                    s.progress.clear();
                    s.new_laws = Some(laws_db);
                    s.new_rules = Some(rules_db);
                    s.last_result = Some(Ok(msg));
                }
                Err(e) => {
                    s.progress.clear();
                    s.last_result = Some(Err(e));
                }
            }
        }
        ctx.request_repaint();
    });
}

fn run_full_update(
    state: &Arc<Mutex<UpdateState>>,
    ctx: &eframe::egui::Context,
) -> Result<(LawsDatabase, LawsDatabase), String> {
    let laws_db = fetch_laws(state, ctx)?;
    let rules_db = fetch_rules(state, ctx)?;

    if let Some(dir) = AppConfig::appdata_dir() {
        if let Ok(json) = serde_json::to_string(&laws_db) {
            let _ = std::fs::write(dir.join("laws.json"), json);
        }
        if let Ok(json) = serde_json::to_string(&rules_db) {
            let _ = std::fs::write(dir.join("rules.json"), json);
        }
    }

    Ok((laws_db, rules_db))
}

fn set_progress(state: &Arc<Mutex<UpdateState>>, ctx: &eframe::egui::Context, msg: String) {
    if let Ok(mut s) = state.lock() {
        s.progress = msg;
    }
    ctx.request_repaint();
}

fn http_get(path_or_url: &str) -> Result<String, String> {
    let url = if path_or_url.starts_with("http") {
        path_or_url.to_string()
    } else {
        format!("{}{}", BASE_URL, path_or_url)
    };
    let mut cmd = Command::new("curl.exe");
    cmd.args([
        "-sSL",
        "--ssl-no-revoke",
        "--max-time",
        "25",
        "--retry",
        "2",
        "-A",
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36",
        &url,
    ]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let out = cmd
        .output()
        .map_err(|e| format!("Не удалось запустить curl.exe: {}", e))?;
    if !out.status.success() {
        return Err(format!("Ошибка загрузки {}: код {:?}", url, out.status.code()));
    }
    let body = String::from_utf8_lossy(&out.stdout).to_string();
    if body.len() < 200 {
        return Err(format!("Пустой ответ от {}", url));
    }
    Ok(body)
}

fn fetch_laws(
    state: &Arc<Mutex<UpdateState>>,
    ctx: &eframe::egui::Context,
) -> Result<LawsDatabase, String> {
    set_progress(state, ctx, "Загрузка списка законов…".into());
    let index_html = http_get("/forums/laws/")?;
    let threads = extract_threads(&index_html);
    if threads.is_empty() {
        return Err("Не удалось найти темы в разделе законов (сайт мог поменяться)".into());
    }

    let total = threads.len();
    let mut docs = Vec::new();
    for (i, (href, title)) in threads.into_iter().enumerate() {
        let (short_name, category, order) = classify_law(&title);
        set_progress(
            state,
            ctx,
            format!("Законы {}/{}: {}", i + 1, total, short_name),
        );
        let full_url = format!("{}{}", BASE_URL, href);
        let Ok(page_html) = http_get(&full_url) else {
            continue;
        };
        let posts = extract_bb_posts(&page_html);
        if posts.is_empty() {
            continue;
        }
        let mut combined = vec![posts[0].clone()];
        for p in &posts[1..] {
            if is_law_continuation(p) {
                combined.push(p.clone());
            }
        }
        let full_text = combined.join("\n\n");
        let id = law_id_from(&short_name, &href, i + 1);
        let items = split_law_articles(&full_text);
        let article_count = items.iter().filter(|a| a.kind == "article").count();
        docs.push(LawDocument {
            id,
            short_name,
            title,
            category,
            order,
            url: full_url,
            article_count,
            updates_count: 0,
            last_update: String::new(),
            items,
        });
    }

    if docs.is_empty() {
        return Err("Не удалось загрузить ни одного закона".into());
    }
    docs.sort_by(|a, b| a.order.cmp(&b.order).then_with(|| a.short_name.cmp(&b.short_name)));

    let mut db = LawsDatabase {
        source: format!("{}/forums/laws/", BASE_URL),
        fetched_at: current_date_label(),
        laws: docs,
    };
    db.precompute_search_fields();
    Ok(db)
}

fn fetch_rules(
    state: &Arc<Mutex<UpdateState>>,
    ctx: &eframe::egui::Context,
) -> Result<LawsDatabase, String> {
    let forums: &[(&str, &str)] = &[
        ("/forums/obschie-pravila-proekta.308/", "Общие правила"),
        ("/forums/pravila-kriminalnyx-organizacij.309/", "Крайм организации"),
        ("/forums/pravila-gosudarstvennyx-organizacij.310/", "Гос организации"),
    ];

    let mut queue: Vec<(String, String, String)> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for &(fh, cat) in forums {
        set_progress(state, ctx, format!("Загрузка списка: {}…", cat));
        let Ok(page) = http_get(fh) else {
            continue;
        };
        for (href, title) in extract_threads(&page) {
            if !seen.contains(&href) {
                seen.push(href.clone());
                queue.push((href, title, cat.to_string()));
            }
        }
    }

    if queue.is_empty() {
        return Err("Не удалось найти темы в разделах правил".into());
    }

    let total = queue.len();
    let mut docs = Vec::new();
    for (i, (href, title, category)) in queue.into_iter().enumerate() {
        let (rule_id, short_name, order) = classify_rule(&title, &href, i + 1);
        set_progress(
            state,
            ctx,
            format!("Правила {}/{}: {}", i + 1, total, short_name),
        );
        let full_url = format!("{}{}", BASE_URL, href);
        let Ok(page_html) = http_get(&full_url) else {
            continue;
        };
        let posts = extract_bb_posts(&page_html);
        if posts.is_empty() {
            continue;
        }
        let mut combined = vec![posts[0].clone()];
        for p in &posts[1..] {
            let low = take_chars(p, 120).to_lowercase();
            let is_changelog = ["обновлено", "изменено", "добавлено", "исправлен", "убрано"]
                .iter()
                .any(|k| low.starts_with(k));
            if p.chars().count() > 400 && !is_changelog {
                combined.push(p.clone());
            }
        }
        let full_text = combined.join("\n\n");
        let items = split_rule_items(&full_text);
        let article_count = items.iter().filter(|a| a.kind == "article").count();
        docs.push(LawDocument {
            id: rule_id,
            short_name,
            title,
            category,
            order,
            url: full_url,
            article_count,
            updates_count: 0,
            last_update: String::new(),
            items,
        });
    }

    if docs.is_empty() {
        return Err("Не удалось загрузить ни одного раздела правил".into());
    }
    docs.sort_by(|a, b| a.order.cmp(&b.order).then_with(|| a.short_name.cmp(&b.short_name)));

    let mut db = LawsDatabase {
        source: format!("{}/forums/obschie-pravila-proekta.308/", BASE_URL),
        fetched_at: current_date_label(),
        laws: docs,
    };
    db.precompute_search_fields();
    Ok(db)
}

fn current_date_label() -> String {
    #[cfg(windows)]
    {
        let mut cmd = Command::new("powershell");
        cmd.args(["-NoProfile", "-Command", "Get-Date -Format 'yyyy-MM-dd HH:mm:ss'"]);
        cmd.creation_flags(CREATE_NO_WINDOW);
        if let Ok(out) = cmd.output() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                return s;
            }
        }
    }
    "только что".into()
}

// ---------- Minimal HTML & XenForo Extractors ----------
fn extract_threads(html: &str) -> Vec<(String, String)> {
    let mut res = Vec::new();
    let mut seen = Vec::new();
    let marker = r#"<div class="structItem-title""#;
    let mut idx = 0;
    while let Some(pos) = html[idx..].find(marker) {
        let start = idx + pos + marker.len();
        let Some(end_rel) = html[start..].find("</div>") else {
            break;
        };
        let block = &html[start..start + end_rel];
        idx = start + end_rel + 6;

        // Find the last <a href="/threads/...">...</a> in the block (skips prefix badge links)
        let mut last_match: Option<(String, String)> = None;
        let mut a_idx = 0;
        let a_marker = r#"href="/threads/"#;
        while let Some(ap) = block[a_idx..].find(a_marker) {
            let h_start = a_idx + ap + 6;
            let Some(h_end_rel) = block[h_start..].find('"') else {
                break;
            };
            let href = block[h_start..h_start + h_end_rel].to_string();
            let Some(gt_rel) = block[h_start + h_end_rel..].find('>') else {
                break;
            };
            let t_start = h_start + h_end_rel + gt_rel + 1;
            let Some(close_rel) = block[t_start..].find("</a>") else {
                break;
            };
            let raw_title = &block[t_start..t_start + close_rel];
            let title = normalize_spaces(&decode_html_entities(&strip_tags(raw_title)));
            if !title.is_empty() {
                last_match = Some((href, title));
            }
            a_idx = t_start + close_rel + 4;
        }

        if let Some((href, title)) = last_match {
            if !seen.contains(&href) {
                seen.push(href.clone());
                res.push((href, title));
            }
        }
    }
    res
}

fn extract_bb_posts(html: &str) -> Vec<String> {
    let mut posts = Vec::new();
    let marker = r#"<div class="bbWrapper">"#;
    let mut idx = 0;
    while let Some(pos) = html[idx..].find(marker) {
        let start = idx + pos + marker.len();
        let mut depth = 1usize;
        let mut cur = start;
        while depth > 0 && cur < html.len() {
            let next_open = html[cur..].find("<div").map(|o| cur + o);
            let next_close = html[cur..].find("</div>").map(|c| cur + c);
            let Some(nc) = next_close else {
                break;
            };
            if let Some(no) = next_open {
                if no < nc {
                    let after = html.as_bytes().get(no + 4).copied().unwrap_or(0);
                    if matches!(after, b' ' | b'>' | b'\n' | b'\r' | b'\t') {
                        depth += 1;
                    }
                    cur = no + 4;
                    continue;
                }
            }
            depth -= 1;
            if depth == 0 {
                let body = &html[start..nc];
                let txt = html_to_clean_text(body);
                if !txt.is_empty() {
                    posts.push(txt);
                }
            }
            cur = nc + 6;
        }
        idx = cur;
    }
    posts
}

fn html_to_clean_text(src: &str) -> String {
    let mut out = String::with_capacity(src.len() / 2);
    let bytes = src.as_bytes();
    let mut i = 0;
    let mut skip_tag: Option<&'static str> = None;

    while i < bytes.len() {
        if let Some(end_name) = skip_tag {
            if let Some(pos) = src[i..].find(end_name) {
                i += pos + end_name.len();
                skip_tag = None;
                continue;
            }
            break;
        }
        if bytes[i] == b'<' {
            let Some(gt_rel) = src[i..].find('>') else {
                break;
            };
            let tag_raw = &src[i + 1..i + gt_rel];
            let tag_lc = tag_raw.trim().to_ascii_lowercase();
            let name = tag_lc
                .trim_start_matches('/')
                .split_whitespace()
                .next()
                .unwrap_or("");
            let is_close = tag_lc.starts_with('/');

            if !is_close && (name == "script") {
                skip_tag = Some("</script>");
            } else if !is_close && (name == "style") {
                skip_tag = Some("</style>");
            } else if name == "br"
                || matches!(
                    name,
                    "p" | "div" | "li" | "tr" | "h1" | "h2" | "h3" | "h4" | "h5" | "blockquote"
                )
            {
                out.push('\n');
            } else if name == "hr" {
                out.push_str("\n---\n");
            }
            i += gt_rel + 1;
        } else {
            let next_lt = src[i..].find('<').map(|p| i + p).unwrap_or(src.len());
            out.push_str(&src[i..next_lt]);
            i = next_lt;
        }
    }

    let decoded = decode_html_entities(&out);
    let mut lines: Vec<String> = Vec::new();
    let mut empty_run = 0usize;
    for raw_line in decoded.replace("\r\n", "\n").replace('\r', "\n").split('\n') {
        let cleaned = raw_line
            .replace('\u{200b}', "")
            .replace('\u{feff}', "")
            .replace('\u{2060}', "")
            .replace('\u{200c}', "")
            .replace('\u{200d}', "")
            .replace('\u{00ad}', "")
            .replace('\u{00a0}', " ");
        let norm = normalize_spaces(&cleaned);
        if norm == "Нажмите для раскрытия..."
            || norm == "Нажмите, чтобы раскрыть..."
            || norm.starts_with("Спойлер:")
            || is_attachment_line(&norm)
        {
            continue;
        }
        if norm.is_empty() {
            empty_run += 1;
            if empty_run <= 1 && !lines.is_empty() {
                lines.push(String::new());
            }
        } else {
            empty_run = 0;
            lines.push(norm);
        }
    }
    while lines.last().map(|l| l.is_empty()).unwrap_or(false) {
        lines.pop();
    }
    lines.join("\n")
}

fn is_attachment_line(s: &str) -> bool {
    if let Some(rest) = s.strip_prefix("Посмотреть вложение ") {
        return !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit());
    }
    false
}

fn strip_tags(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut in_tag = false;
    for ch in src.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}

fn decode_html_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';') {
            if semi > 0 && semi <= 10 {
                let ent = &after[..semi];
                let decoded = match ent {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    "nbsp" => Some(' '),
                    "laquo" => Some('«'),
                    "raquo" => Some('»'),
                    "ndash" => Some('–'),
                    "mdash" => Some('—'),
                    "hellip" => Some('…'),
                    "numero" => Some('№'),
                    _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                        u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32)
                    }
                    _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(char::from_u32),
                    _ => None,
                };
                if let Some(c) = decoded {
                    out.push(c);
                    rest = &after[semi + 1..];
                    continue;
                }
            }
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    out
}

fn normalize_spaces(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn take_chars(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

fn is_law_continuation(text: &str) -> bool {
    let t = text.trim();
    if t.chars().count() < 200 {
        return false;
    }
    let first = take_chars(t, 250).to_lowercase();
    let skip_prefixes = [
        "обновлено", "добавлено", "утратило силу", "изменено", "поправка",
        "внесён", "внесен", "редакция от", "исключено", "удалено",
        "корректировк", "исправлен", "заменён", "заменен",
    ];
    if skip_prefixes.iter().any(|p| first.starts_with(p)) {
        return false;
    }
    ["глава", "раздел", "статья", "ст.", "часть", "приложение"]
        .iter()
        .any(|p| first.starts_with(p))
        || t.chars().count() > 1500
}

fn extract_between_guillemets(s: &str) -> Option<&str> {
    let start = s.find('«')? + '«'.len_utf8();
    let end = s[start..].find('»')? + start;
    Some(&s[start..end])
}

fn extract_fz_number(title: &str) -> Option<String> {
    let low = title.to_lowercase();
    let pos = low.find("-фз")?;
    let before = title[..pos].trim_end();
    let digits: String = before
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit())
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if digits.is_empty() {
        None
    } else {
        Some(digits)
    }
}

fn extract_thread_id(href: &str) -> Option<String> {
    let trimmed = href.trim_end_matches('/');
    let dot = trimmed.rfind('.')?;
    let id = &trimmed[dot + 1..];
    if !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()) {
        Some(id.to_string())
    } else {
        None
    }
}

fn classify_law(title: &str) -> (String, String, i32) {
    let tl = title.to_lowercase();
    if tl.contains("уголовно-процессуальный") {
        return ("УПК РФ".into(), "Кодексы".into(), 2);
    }
    if tl.contains("процессуальный кодекс") {
        return ("ПК РФ".into(), "Кодексы".into(), 5);
    }
    if tl.contains("уголовный кодекс") {
        return ("УК РФ".into(), "Кодексы".into(), 1);
    }
    if tl.contains("административных") {
        return ("КоАП РФ".into(), "Кодексы".into(), 4);
    }
    if tl.contains("правила дорожного") {
        return ("ПДД (ДК) №90-ФЗ".into(), "Кодексы".into(), 3);
    }
    if tl.contains("организации дорожного") {
        return ("ОДД №99-ФЗ".into(), "Дорожное право".into(), 20);
    }
    if tl.contains("конституция") {
        return ("Конституция РФ".into(), "Кодексы".into(), 0);
    }
    if tl.contains("трудовой кодекс") {
        return ("ТК РФ".into(), "Кодексы".into(), 6);
    }
    if tl.contains("бюджетный кодекс") {
        return ("БК РФ".into(), "Кодексы".into(), 7);
    }
    if tl.contains("избирательный кодекс") {
        return ("ИК РФ".into(), "Кодексы".into(), 8);
    }
    if tl.contains("конституционный закон") {
        let nm = extract_between_guillemets(title).unwrap_or(title);
        return (format!("ФКЗ «{}»", nm), "ФКЗ".into(), 10);
    }
    if let Some(nm) = extract_between_guillemets(title) {
        let mut short = nm.to_string();
        if short.chars().count() > 26 {
            short = take_chars(&short, 24).trim_end().to_string() + "…";
        }
        let suffix = extract_fz_number(title)
            .map(|n| format!(" №{}", n))
            .unwrap_or_default();
        return (format!("ФЗ «{}»{}", short, suffix), "ФЗ".into(), 30);
    }
    (take_chars(title, 28), "ФЗ".into(), 50)
}

fn law_id_from(short_name: &str, href: &str, fallback_idx: usize) -> String {
    match short_name {
        "УК РФ" => "uk".into(),
        "УПК РФ" => "upk".into(),
        "ПК РФ" => "pk".into(),
        "КоАП РФ" => "koap".into(),
        "Конституция РФ" => "constitution".into(),
        "ТК РФ" => "tk".into(),
        "БК РФ" => "bk".into(),
        "ИК РФ" => "ik".into(),
        s if s.contains("ПДД") => "pdd".into(),
        _ => extract_thread_id(href)
            .map(|id| format!("law_{}", id))
            .unwrap_or_else(|| format!("law_{}", fallback_idx)),
    }
}

fn classify_rule(title: &str, href: &str, fallback_idx: usize) -> (String, String, i32) {
    let tl = title.to_lowercase();
    let table: &[(&str, &str, &str, i32)] = &[
        ("обязанности администраторов", "admins", "Админы", 1),
        ("обязанности лидеров", "leaders", "Лидеры", 2),
        ("проверок на читы", "cheats", "Проверки читов", 3),
        ("правила семей", "families", "Семьи", 4),
        ("похищений", "kidnap", "Похищения", 5),
        ("ограблений игроков", "robbery_players", "Ограбл. игроков", 6),
        ("ограблений и поставок", "robbery_supply", "Поставки/Ограбл.", 7),
        ("федеральной тюрьмы", "prison", "Тюрьма (ФСИН)", 8),
        ("войны за кр", "kraz", "КрАЗ", 9),
        ("налетов", "raids_crime", "Налеты", 10),
        ("криминальных событий", "crime_events", "Крайм события", 11),
        ("мероприятий", "events", "Мероприятия", 12),
        ("союзов", "alliances", "Союзы", 13),
        ("blueberries", "marketplace", "Blueberries", 14),
        ("предвыборной", "elections", "Выборы", 15),
        ("основные правила криминальных", "crime_main", "Крайм (осн.)", 20),
        ("титульные территории криминальных", "crime_zones", "Титулки крайм", 21),
        ("войны за бизнес", "bizwar", "Бизвар", 22),
        ("airdrop", "airdrop", "AirDrop", 23),
        ("основные правила государственных", "gos_main", "Гос (осн.)", 30),
        ("следственного комитета", "sk_proc", "СК и Прокуратура", 31),
        ("судебной власти", "court", "Судебная власть", 32),
        ("титульные районы государственных", "gos_zones", "Титулки гос", 33),
        ("правила рейдов", "raids_gos", "Рейды", 34),
        ("правила допросов", "interrogations", "Допросы", 35),
    ];
    if tl.trim() == "правила проекта" {
        return ("main".into(), "Правила проекта".into(), 0);
    }
    if tl.trim() == "правила войны" {
        return ("war".into(), "Правила войны".into(), 24);
    }
    for &(needle, id, short, order) in table {
        if tl.contains(needle) {
            return (id.into(), short.into(), order);
        }
    }
    let short = title
        .strip_prefix("Правила ")
        .unwrap_or(title)
        .trim();
    let short = if short.chars().count() > 22 {
        take_chars(short, 20).trim_end().to_string() + "…"
    } else {
        short.to_string()
    };
    let id = extract_thread_id(href)
        .map(|s| format!("rule_{}", s))
        .unwrap_or_else(|| format!("rule_{}", fallback_idx));
    (id, short, 50)
}

fn match_law_header(line: &str) -> Option<(&'static str, String)> {
    if let Some(rest) = line.strip_prefix("Раздел ") {
        if rest
            .chars()
            .next()
            .map(|c| matches!(c, 'I' | 'V' | 'X' | 'L' | 'C' | '0'..='9'))
            .unwrap_or(false)
        {
            return Some(("section", String::new()));
        }
    }
    if let Some(rest) = line.strip_prefix("Глава ") {
        if rest
            .chars()
            .next()
            .map(|c| matches!(c, 'I' | 'V' | 'X' | 'L' | 'C' | '0'..='9'))
            .unwrap_or(false)
        {
            return Some(("chapter", String::new()));
        }
    }
    if let Some(rest) = line.strip_prefix("Статья ") {
        let num_raw: String = rest
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-')
            .collect();
        let num = num_raw.trim_end_matches('.').to_string();
        if !num.is_empty() && num.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false) {
            return Some(("article", num));
        }
    }
    None
}

fn split_law_articles(full_text: &str) -> Vec<LawItem> {
    let mut raw: Vec<LawItem> = Vec::new();
    let mut cur_kind = "preamble";
    let mut cur_hdr = "Преамбула".to_string();
    let mut cur_num = String::new();
    let mut cur_lines: Vec<&str> = Vec::new();

    for line in full_text.split('\n') {
        if let Some((kind, num)) = match_law_header(line) {
            let body = cur_lines.join("\n").trim().to_string();
            if cur_kind != "preamble" || !body.is_empty() {
                raw.push(make_item(cur_kind, cur_hdr, cur_num, body));
            }
            cur_kind = kind;
            cur_hdr = line.trim().to_string();
            cur_num = num;
            cur_lines.clear();
        } else {
            cur_lines.push(line);
        }
    }
    let last_body = cur_lines.join("\n").trim().to_string();
    if cur_kind != "preamble" || !last_body.is_empty() {
        raw.push(make_item(cur_kind, cur_hdr, cur_num, last_body));
    }

    // Strip leading Table of Contents block when articles repeat
    let mut counts: HashMap<String, Vec<usize>> = HashMap::new();
    for (idx, it) in raw.iter().enumerate() {
        if it.kind == "article" && !it.number.is_empty() {
            counts.entry(it.number.clone()).or_default().push(idx);
        }
    }
    let dup_seconds: Vec<usize> = counts
        .values()
        .filter(|v| v.len() >= 2)
        .map(|v| v[1])
        .collect();
    if dup_seconds.len() >= 3 {
        let mut body_start = *dup_seconds.iter().min().unwrap_or(&0);
        while body_start > 0
            && (raw[body_start - 1].kind == "section" || raw[body_start - 1].kind == "chapter")
        {
            body_start -= 1;
        }
        let mut trimmed = Vec::new();
        if let Some(first) = raw.first() {
            if first.kind == "preamble" {
                trimmed.push(first.clone());
            }
        }
        trimmed.extend(raw.into_iter().skip(body_start));
        raw = trimmed;
    }

    let mut cleaned = Vec::new();
    for i in 0..raw.len() {
        let it = &raw[i];
        if it.kind == "article" && it.body.trim().is_empty() {
            let hl = it.header.to_lowercase();
            if !(hl.contains("утратил") || hl.contains("исключен") || hl.contains("отменен")) {
                continue;
            }
        }
        if it.kind == "chapter" && it.body.trim().is_empty() {
            if let Some(next) = raw.get(i + 1) {
                if next.kind == "section" || next.kind == "chapter" {
                    continue;
                }
            }
        }
        cleaned.push(it.clone());
    }
    if cleaned.is_empty() {
        vec![make_item("article", "Текст закона".into(), String::new(), full_text.to_string())]
    } else {
        cleaned
    }
}

fn match_rule_header(line: &str) -> Option<(&'static str, String)> {
    if let Some(rest) = line.strip_prefix("Раздел ") {
        if rest
            .chars()
            .next()
            .map(|c| matches!(c, 'I' | 'V' | 'X' | 'L' | 'C' | '0'..='9'))
            .unwrap_or(false)
        {
            return Some(("section", String::new()));
        }
    }
    if let Some(rest) = line.strip_prefix("Глава ") {
        if rest
            .chars()
            .next()
            .map(|c| matches!(c, 'I' | 'V' | 'X' | 'L' | 'C' | '0'..='9'))
            .unwrap_or(false)
        {
            return Some(("chapter", String::new()));
        }
    }
    // Numbered rule like "1.1. ..." or "12.3.4 ..."
    let num_raw: String = line
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let num = num_raw.trim_end_matches('.').to_string();
    if num.contains('.')
        && num.split('.').all(|seg| !seg.is_empty() && seg.chars().all(|c| c.is_ascii_digit()))
    {
        return Some(("article", num));
    }
    None
}

fn split_rule_items(full_text: &str) -> Vec<LawItem> {
    let mut items: Vec<LawItem> = Vec::new();
    let mut cur_kind = "preamble";
    let mut cur_hdr = "Введение".to_string();
    let mut cur_num = String::new();
    let mut cur_lines: Vec<String> = Vec::new();

    for line in full_text.split('\n') {
        if let Some((kind, num)) = match_rule_header(line) {
            let body = cur_lines.join("\n").trim().to_string();
            if cur_kind != "preamble" || !body.is_empty() {
                items.push(make_item(cur_kind, cur_hdr, cur_num, body));
            }
            cur_kind = kind;
            cur_lines.clear();
            if kind == "article" {
                let rest = line[num.len()..]
                    .trim_start_matches('.')
                    .trim()
                    .to_string();
                cur_hdr = format!("п. {}", num);
                cur_num = num;
                if !rest.is_empty() {
                    cur_lines.push(rest);
                }
            } else {
                cur_hdr = line.trim().to_string();
                cur_num = String::new();
            }
        } else {
            cur_lines.push(line.to_string());
        }
    }
    let last_body = cur_lines.join("\n").trim().to_string();
    if cur_kind != "preamble" || !last_body.is_empty() {
        items.push(make_item(cur_kind, cur_hdr, cur_num, last_body));
    }
    if items.is_empty() {
        vec![make_item("article", "Текст правил".into(), String::new(), full_text.to_string())]
    } else {
        items
    }
}

fn make_item(kind: &str, header: String, number: String, body: String) -> LawItem {
    let header_lc = header.to_lowercase();
    let body_lc = body.to_lowercase();
    let number_lc = number.to_lowercase();
    LawItem {
        kind: kind.to_string(),
        header,
        number,
        body,
        header_lc,
        body_lc,
        number_lc,
    }
}
