"""Скрипт для загрузки и обновления правил проекта RMRP (для режима админа)."""
import urllib.request
import re
import html
import json
import sys
import time
import os
from html.parser import HTMLParser

sys.stdout.reconfigure(encoding="utf-8")

BASE = "https://forum.rmrp.ru"
HEADERS = {"User-Agent": "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36"}
OUT_DIR = os.path.join(os.path.dirname(os.path.abspath(__file__)), "data")
os.makedirs(OUT_DIR, exist_ok=True)

RULE_FORUMS = [
    ("/forums/obschie-pravila-proekta.308/", "Общие правила", 0),
    ("/forums/pravila-kriminalnyx-organizacij.309/", "Крайм организации", 10),
    ("/forums/pravila-gosudarstvennyx-organizacij.310/", "Гос организации", 20),
]


def fetch(url):
    if url.startswith("/"):
        url = BASE + url
    req = urllib.request.Request(url, headers=HEADERS)
    return urllib.request.urlopen(req, timeout=30).read().decode("utf-8", errors="replace")


class TextExtractor(HTMLParser):
    def __init__(self):
        super().__init__()
        self.parts = []
        self.skip_depth = 0

    def handle_starttag(self, tag, attrs):
        if tag in ("script", "style", "noscript"):
            self.skip_depth += 1
            return
        if self.skip_depth > 0:
            return
        if tag == "br":
            self.parts.append("\n")
        elif tag in ("p", "div", "li", "tr", "h1", "h2", "h3", "h4", "h5", "blockquote"):
            self.parts.append("\n")
        elif tag == "hr":
            self.parts.append("\n---\n")

    def handle_endtag(self, tag):
        if tag in ("script", "style", "noscript"):
            if self.skip_depth > 0:
                self.skip_depth -= 1
            return
        if self.skip_depth > 0:
            return
        if tag in ("p", "div", "tr", "h1", "h2", "h3", "h4", "h5"):
            self.parts.append("\n")

    def handle_data(self, data):
        if self.skip_depth == 0:
            self.parts.append(data)

    def get_text(self):
        raw = "".join(self.parts)
        for ch in ("\u200b", "\ufeff", "\u2060", "\u200c", "\u200d", "\u00ad"):
            raw = raw.replace(ch, "")
        raw = raw.replace("\r\n", "\n").replace("\r", "\n").replace("\xa0", " ")
        lines = []
        for line in raw.split("\n"):
            line = re.sub(r"[ \t]+", " ", line).strip()
            if line in ("Нажмите для раскрытия...", "Нажмите, чтобы раскрыть..."):
                continue
            if re.match(r"^Посмотреть вложение \d+$", line):
                continue
            if line.startswith("Спойлер:"):
                continue
            lines.append(line)
        return re.sub(r"\n{3,}", "\n\n", "\n".join(lines)).strip()


def extract_posts(page_html):
    posts = []
    idx = 0
    marker = '<div class="bbWrapper">'
    while True:
        pos = page_html.find(marker, idx)
        if pos == -1:
            break
        start = pos + len(marker)
        depth = 1
        cur = start
        while depth > 0 and cur < len(page_html):
            no = page_html.find("<div", cur)
            nc = page_html.find("</div>", cur)
            if nc == -1:
                break
            if no != -1 and no < nc:
                if page_html[no + 4 : no + 5] in (" ", ">", "\n", "\r", "\t"):
                    depth += 1
                cur = no + 4
            else:
                depth -= 1
                if depth == 0:
                    body_html = re.sub(r'<div class="bbCodeBlock-expandLink.*?</div>', "", page_html[start:nc], flags=re.S)
                    p = TextExtractor()
                    p.feed(body_html)
                    t = p.get_text()
                    if t:
                        posts.append(t)
                cur = nc + 6
        idx = cur
    return posts


def make_short_and_id(title, default_slug):
    tl = title.lower()
    if title.strip().lower() == "правила проекта":
        return ("main", "Правила проекта", 0)
    if "обязанности администраторов" in tl:
        return ("admins", "Админы", 1)
    if "обязанности лидеров" in tl:
        return ("leaders", "Лидеры", 2)
    if "проверок на читы" in tl:
        return ("cheats", "Проверки читов", 3)
    if "правила семей" in tl:
        return ("families", "Семьи", 4)
    if "похищений" in tl:
        return ("kidnap", "Похищения", 5)
    if "ограблений игроков" in tl:
        return ("robbery_players", "Ограбл. игроков", 6)
    if "ограблений и поставок" in tl:
        return ("robbery_supply", "Поставки/Ограбл.", 7)
    if "федеральной тюрьмы" in tl:
        return ("prison", "Тюрьма (ФСИН)", 8)
    if "войны за кр" in tl:
        return ("kraz", "КрАЗ", 9)
    if "налетов" in tl:
        return ("raids_crime", "Налеты", 10)
    if "криминальных событий" in tl:
        return ("crime_events", "Крайм события", 11)
    if "мероприятий" in tl:
        return ("events", "Мероприятия", 12)
    if "союзов" in tl:
        return ("alliances", "Союзы", 13)
    if "blueberries" in tl:
        return ("marketplace", "Blueberries", 14)
    if "предвыборной" in tl:
        return ("elections", "Выборы", 15)
    if "основные правила криминальных" in tl:
        return ("crime_main", "Крайм (осн.)", 20)
    if "титульные территории криминальных" in tl:
        return ("crime_zones", "Титулки крайм", 21)
    if "войны за бизнес" in tl:
        return ("bizwar", "Бизвар", 22)
    if "airdrop" in tl:
        return ("airdrop", "AirDrop", 23)
    if tl.strip() == "правила войны":
        return ("war", "Правила войны", 24)
    if "основные правила государственных" in tl:
        return ("gos_main", "Гос (осн.)", 30)
    if "следственного комитета" in tl:
        return ("sk_proc", "СК и Прокуратура", 31)
    if "судебной власти" in tl:
        return ("court", "Судебная власть", 32)
    if "титульные районы государственных" in tl:
        return ("gos_zones", "Титулки гос", 33)
    if "правила рейдов" in tl:
        return ("raids_gos", "Рейды", 34)
    if "правила допросов" in tl:
        return ("interrogations", "Допросы", 35)
    short = re.sub(r"^Правила\s+", "", title).strip()
    if len(short) > 22:
        short = short[:20].rstrip() + "…"
    return (default_slug, short, 50)


def split_rules(full_text):
    """Split rules text by Раздел / Глава / numbered rule (e.g. 1.1. ...)."""
    rule_re = re.compile(
        r"^(Раздел[ \t]+[IVXLC\d]+\.?(?:[ \t]+[^\n]*)?|Глава[ \t]+[IVXLC\d]+\.?(?:[ \t]+[^\n]*)?|\d+(?:\.\d+)+\.?(?:[ \t]+[^\n]*)?)",
        re.M,
    )
    matches = list(rule_re.finditer(full_text))
    if not matches:
        return [{"kind": "article", "header": "Текст правил", "number": "", "body": full_text}]

    items = []
    preamble = full_text[: matches[0].start()].strip()
    if preamble:
        items.append({"kind": "preamble", "header": "Введение", "number": "", "body": preamble})

    for i, m in enumerate(matches):
        raw_hdr = m.group(1).strip()
        start = m.end()
        end = matches[i + 1].start() if i + 1 < len(matches) else len(full_text)
        body = full_text[start:end].strip()

        if raw_hdr.startswith("Раздел"):
            items.append({"kind": "section", "header": raw_hdr, "number": "", "body": body})
        elif raw_hdr.startswith("Глава"):
            items.append({"kind": "chapter", "header": raw_hdr, "number": "", "body": body})
        else:
            nm = re.match(r"^(\d+(?:\.\d+)+)", raw_hdr)
            num = nm.group(1) if nm else ""
            # Put short label in header and full text in body so long single-line rules wrap cleanly
            if len(raw_hdr) > 95:
                # Split first clause cleanly into header, rest goes to start of body
                cut = raw_hdr.rfind(" ", 45, 95)
                if cut == -1:
                    cut = 90
                hdr_short = f"п. {num}" if num else raw_hdr[:cut]
                combined_body = (raw_hdr[len(num):].lstrip(". ") + ("\n" + body if body else "")).strip()
                items.append({"kind": "article", "header": hdr_short, "number": num, "body": combined_body})
            else:
                # Keep full concise line as header if body is empty, or split neatly
                if body:
                    items.append({"kind": "article", "header": f"п. {num}" if num else raw_hdr, "number": num, "body": (raw_hdr[len(num):].lstrip(". ") + "\n" + body).strip() if num else body})
                else:
                    hdr_label = f"п. {num}" if num else raw_hdr
                    rest = raw_hdr[len(num):].lstrip(". ").strip() if num else ""
                    if rest:
                        items.append({"kind": "article", "header": hdr_label, "number": num, "body": rest})
                    else:
                        items.append({"kind": "article", "header": raw_hdr, "number": num, "body": body})

    return items


def main():
    results = []
    seen_urls = set()
    idx_global = 0
    for forum_href, category, cat_order in RULE_FORUMS:
        page = fetch(forum_href)
        threads = re.findall(r'<div class="structItem-title"[^>]*>(.*?)</div>', page, re.S)
        print(f"=== {category}: {len(threads)} тем ===")
        for block in threads:
            m = re.findall(r'<a href="(/threads/[^"]+)"[^>]*>(.*?)</a>', block, re.S)
            if not m:
                continue
            href, title = m[-1]
            title = re.sub(r"\s+", " ", re.sub(r"<[^>]+>", "", html.unescape(title))).strip()
            if href in seen_urls:
                continue
            seen_urls.add(href)
            idx_global += 1
            full_url = BASE + href
            try:
                posts = extract_posts(fetch(full_url))
                if not posts:
                    continue
                # Merge long continuation posts (ignore tiny reply/changelog notes)
                parts = [posts[0]]
                for p in posts[1:]:
                    if len(p) > 400 and not p[:120].lower().startswith(("обновлено", "изменено", "добавлено", "исправлен", "убрано")):
                        parts.append(p)
                full_text = "\n\n".join(parts)
                slug_m = re.search(r"\.(\d+)/?$", href)
                default_slug = f"rule_{slug_m.group(1)}" if slug_m else f"rule_{idx_global}"
                rule_id, short_name, order = make_short_and_id(title, default_slug)
                items = split_rules(full_text)
                art_count = sum(1 for a in items if a["kind"] == "article")
                results.append({
                    "id": rule_id,
                    "short_name": short_name,
                    "title": title,
                    "category": category,
                    "order": order,
                    "url": full_url,
                    "article_count": art_count,
                    "updates_count": 0,
                    "last_update": "",
                    "items": items,
                })
                print(f"  OK {short_name:20s} chars={len(full_text):6d} pts={art_count:3d} cont={len(parts)-1}")
                time.sleep(0.12)
            except Exception as e:
                print(f"  ERR {title}: {e}")

    results.sort(key=lambda x: (x["order"], x["short_name"]))
    out_path = os.path.join(OUT_DIR, "rules.json")
    with open(out_path, "w", encoding="utf-8") as f:
        json.dump(
            {
                "source": "https://forum.rmrp.ru/forums/obschie-pravila-proekta.308/",
                "fetched_at": time.strftime("%Y-%m-%d %H:%M:%S"),
                "laws": results,
            },
            f,
            ensure_ascii=False,
        )
    mb = os.path.getsize(out_path) / (1024 * 1024)
    print(f"\nDONE! Saved {len(results)} rule docs to {out_path} ({mb:.2f} MB)")


if __name__ == "__main__":
    main()
