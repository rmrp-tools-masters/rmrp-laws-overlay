"""Скрипт для обновления базы законов RMRP с forum.rmrp.ru/forums/laws/."""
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
        text = "\n".join(lines)
        return re.sub(r"\n{3,}", "\n\n", text).strip()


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
            next_open = page_html.find("<div", cur)
            next_close = page_html.find("</div>", cur)
            if next_close == -1:
                break
            if next_open != -1 and next_open < next_close:
                after = page_html[next_open + 4 : next_open + 5]
                if after in (" ", ">", "\n", "\r", "\t"):
                    depth += 1
                cur = next_open + 4
            else:
                depth -= 1
                if depth == 0:
                    body_html = page_html[start:next_close]
                    body_html = re.sub(r'<div class="bbCodeBlock-expandLink.*?</div>', "", body_html, flags=re.S)
                    parser = TextExtractor()
                    parser.feed(body_html)
                    txt = parser.get_text()
                    if txt:
                        posts.append(txt)
                cur = next_close + 6
        idx = cur
    return posts


def is_continuation(post_text):
    t = post_text.strip()
    if len(t) < 200:
        return False
    first_lines = t[:250].lower()
    if any(
        first_lines.startswith(p)
        for p in (
            "обновлено", "добавлено", "утратило силу", "изменено", "поправка",
            "внесён", "внесен", "редакция от", "исключено", "удалено",
            "корректировк", "исправлен", "заменён", "заменен",
        )
    ):
        return False
    return bool(re.match(r"^(глава|раздел|статья|ст\.|часть|приложение|\d+\.)\b", first_lines) or len(t) > 1500)


def classify(title):
    tl = title.lower()
    if "уголовно-процессуальный" in tl:
        return ("УПК РФ", "Кодексы", 2)
    if "процессуальный кодекс" in tl:
        return ("ПК РФ", "Кодексы", 5)
    if "уголовный кодекс" in tl:
        return ("УК РФ", "Кодексы", 1)
    if "административных" in tl:
        return ("КоАП РФ", "Кодексы", 4)
    if "правила дорожного" in tl:
        return ("ПДД (ДК) №90-ФЗ", "Кодексы", 3)
    if "организации дорожного" in tl:
        return ("ОДД №99-ФЗ", "Дорожное право", 20)
    if "конституция" in tl:
        return ("Конституция РФ", "Кодексы", 0)
    if "трудовой кодекс" in tl:
        return ("ТК РФ", "Кодексы", 6)
    if "бюджетный кодекс" in tl:
        return ("БК РФ", "Кодексы", 7)
    if "избирательный кодекс" in tl:
        return ("ИК РФ", "Кодексы", 8)
    if "конституционный закон" in tl:
        m = re.search(r"«([^»]+)»", title)
        nm = m.group(1) if m else title
        return (f"ФКЗ «{nm}»", "ФКЗ", 10)
    m = re.search(r"«([^»]+)»", title)
    num_m = re.search(r"(?:№\s*)?(\d+)\s*-\s*ФЗ", title, re.I)
    if m:
        nm = m.group(1)
        if len(nm) > 26:
            nm = nm[:24].rstrip() + "…"
        suffix = f" №{num_m.group(1)}" if num_m else ""
        return (f"ФЗ «{nm}»{suffix}", "ФЗ", 30)
    return (title[:28], "ФЗ", 50)


def split_articles(full_text):
    art_re = re.compile(
        r"^(Статья[ \t]+\d+(?:[.\-]\d+)*\.?(?:[ \t]+[^\n]*)?|Раздел[ \t]+[IVXLC\d]+\.?(?:[ \t]+[^\n]*)?|Глава[ \t]+[IVXLC\d]+\.?(?:[ \t]+[^\n]*)?)",
        re.M,
    )
    matches = list(art_re.finditer(full_text))
    if not matches:
        return [{"kind": "text", "header": "Текст закона", "number": "", "body": full_text}]

    raw_items = []
    preamble = full_text[: matches[0].start()].strip()
    if preamble:
        raw_items.append({"kind": "preamble", "header": "Преамбула", "number": "", "body": preamble})

    for i, m in enumerate(matches):
        hdr = m.group(1).strip()
        start = m.end()
        end = matches[i + 1].start() if i + 1 < len(matches) else len(full_text)
        body = full_text[start:end].strip()
        if hdr.startswith("Раздел"):
            kind, num = "section", ""
        elif hdr.startswith("Глава"):
            kind, num = "chapter", ""
        else:
            kind = "article"
            nm = re.match(r"^Статья[ \t]+([\d.\-]+)", hdr)
            num = nm.group(1).rstrip(".") if nm else ""
        raw_items.append({"kind": kind, "header": hdr, "number": num, "body": body})

    counts = {}
    for idx, it in enumerate(raw_items):
        if it["kind"] == "article" and it["number"]:
            counts.setdefault(it["number"], []).append(idx)

    dup_nums = [n for n, idxs in counts.items() if len(idxs) >= 2]
    if len(dup_nums) >= 3:
        first_second = min(counts[n][1] for n in dup_nums)
        body_start = first_second
        while body_start > 0 and raw_items[body_start - 1]["kind"] in ("section", "chapter"):
            body_start -= 1
        preamble_items = [x for x in raw_items[:1] if x["kind"] == "preamble"]
        raw_items = preamble_items + raw_items[body_start:]

    cleaned = []
    for i, it in enumerate(raw_items):
        if it["kind"] == "article" and not it["body"].strip():
            if not re.search(r"(утратил|исключен|отменен)", it["header"], re.I):
                continue
        if it["kind"] in ("section", "chapter") and not it["body"].strip():
            if i + 1 < len(raw_items) and raw_items[i + 1]["kind"] in ("section", "chapter"):
                if it["kind"] == "chapter":
                    continue
        cleaned.append(it)

    return cleaned if cleaned else raw_items


def main():
    index_html = fetch("/forums/laws/")
    threads = re.findall(r'<div class="structItem-title"[^>]*>(.*?)</div>', index_html, re.S)
    law_list, seen_urls = [], set()
    for block in threads:
        m = re.findall(r'<a href="(/threads/[^"]+)"[^>]*>(.*?)</a>', block, re.S)
        if m:
            href, title = m[-1]
            title = re.sub(r"\s+", " ", re.sub(r"<[^>]+>", "", html.unescape(title))).strip()
            if href not in seen_urls:
                seen_urls.add(href)
                law_list.append((href, title))

    print(f"Найдено тем с законами: {len(law_list)}")
    results = []
    for idx, (href, title) in enumerate(law_list, 1):
        full_url = BASE + href
        try:
            page_html = fetch(full_url)
            posts = extract_posts(page_html)
            if not posts:
                continue
            combined = [posts[0]]
            updates = []
            for p in posts[1:]:
                if is_continuation(p):
                    combined.append(p)
                else:
                    updates.append(p[:400])
            full_text = "\n\n".join(combined)
            short_name, category, order = classify(title)
            slug_m = re.search(r"\.(\d+)/?$", href)
            law_id = f"law_{slug_m.group(1)}" if slug_m else f"law_{idx}"
            id_map = {
                "УК РФ": "uk", "УПК РФ": "upk", "ПК РФ": "pk",
                "КоАП РФ": "koap", "Конституция РФ": "constitution",
                "ТК РФ": "tk", "БК РФ": "bk", "ИК РФ": "ik",
            }
            law_id = id_map.get(short_name, "pdd" if "ПДД" in short_name else law_id)
            articles = split_articles(full_text)
            art_count = sum(1 for a in articles if a["kind"] == "article")
            results.append({
                "id": law_id, "short_name": short_name, "title": title,
                "category": category, "order": order, "url": full_url,
                "article_count": art_count, "updates_count": len(updates),
                "last_update": updates[-1] if updates else "", "items": articles,
            })
            print(f"  [{idx}/{len(law_list)}] {short_name} ({art_count} ст.)")
            time.sleep(0.15)
        except Exception as e:
            print(f"  [{idx}/{len(law_list)}] Ошибка {title}: {e}")

    results.sort(key=lambda x: (x["order"], x["short_name"]))
    out_path = os.path.join(OUT_DIR, "laws.json")
    with open(out_path, "w", encoding="utf-8") as f:
        json.dump({"source": "https://forum.rmrp.ru/forums/laws/", "fetched_at": time.strftime("%Y-%m-%d %H:%M:%S"), "laws": results}, f, ensure_ascii=False)
    print(f"\nГотово: {out_path} ({len(results)} законов)")


if __name__ == "__main__":
    main()
