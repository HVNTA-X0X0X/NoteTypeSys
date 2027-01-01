#!/usr/bin/env python3
"""Writes what build.sh cannot copy: help.html, changes.html, a page per language,
search engine data, robots.txt and sitemap.xml. Standard library only.

Usage: python3 pages.py <out folder>"""
import html, json, posixpath, re, shutil, sys
from html.parser import HTMLParser
from pathlib import Path

WEB = Path(__file__).resolve().parent
REPO = WEB.parent
SITE = "https://notetypesys.github.io/"
GITHUB = "https://github.com/HVNTA-X0X0X/NoteTypeSys"
# The address of the Ko-fi page, once there is one. Without it, no link is shown.
KOFI = ""
TONGUES = ["de", "fr", "it", "es", "pt", "nl", "pl", "zh", "ja", "ar", "af", "ko", "ru", "tr", "hi", "te", "ta", "pa", "ur"]
HEADLINE = "Best choice you’ve ever made. Full stop."
VOID = {"area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track", "wbr"}


def esc(text):
    return html.escape(text, quote=True)


def tidy(text):
    return re.sub(r"\s+", " ", text).strip()


# ---------- Markdown, as much of it as the guide and the changelog use ----------

def slug(text, seen):
    """Heading ids the way GitHub makes them, so links in the files keep working."""
    base = re.sub(r"[^\w\- ]", "", text.lower()).replace(" ", "-")
    n = seen.get(base, 0)
    seen[base] = n + 1
    return f"{base}-{n}" if n else base


class Markdown:
    def __init__(self, out, seen, here):
        self.out, self.seen = out, seen
        self.here = here  # files whose text is on the page being written
        self.folder = ""

    def target(self, url):
        """Where a link leads: on this page, on this site, or to the file on GitHub."""
        if url.startswith("#") or re.match(r"[a-z][a-z0-9+.-]*:", url, re.I):
            return url
        path, _, part = url.partition("#")
        path = posixpath.normpath(posixpath.join(self.folder, path))
        if path in self.here:
            return "#" + (part or self.here[path])
        if path == "docs/USER_GUIDE.md" or path == "docs/TROUBLESHOOTING.md":
            return "help.html" + (f"#{part}" if part else "")
        if path == "CHANGELOG.md":
            return "changes.html" + (f"#{part}" if part else "")
        return f"{GITHUB}/blob/main/{path}" + (f"#{part}" if part else "")

    def picture(self, url):
        if re.match(r"https?:", url):
            return url  # not copied
        path = posixpath.normpath(posixpath.join(self.folder, url))
        name = "images/" + (path[len("docs/images/"):] if path.startswith("docs/images/") else posixpath.basename(path))
        (self.out / name).parent.mkdir(parents=True, exist_ok=True)
        shutil.copy(REPO / path, self.out / name)
        return name

    def inline(self, text):
        kept = []

        def keep(piece):
            kept.append(piece)
            return f"\0{len(kept) - 1}\0"

        text = re.sub(r"`([^`]+)`", lambda m: keep(f"<code>{esc(m[1])}</code>"), text)
        text = re.sub(r"!\[([^\]]*)\]\(([^)\s]+)\)",
                      lambda m: keep(f'<img loading="lazy" src="{esc(self.picture(m[2]))}" alt="{esc(m[1])}">'), text)
        text = re.sub(r"\[([^\]]+)\]\(([^)\s]+)\)",
                      lambda m: keep(f'<a href="{esc(self.target(m[2]))}">') + m[1] + keep("</a>"), text)
        text = esc(text)
        text = re.sub(r"\*\*(.+?)\*\*", r"<b>\1</b>", text)
        text = re.sub(r"(?<![\w*])\*(?!\s)(.+?)(?<!\s)\*(?![\w*])", r"<i>\1</i>", text)
        while "\0" in text:
            text = re.sub(r"\0(\d+)\0", lambda m: kept[int(m[1])], text)
        return text

    def blocks(self, source):
        """Returns [(level, id, title)] and the blocks: ("h", level, id, html) or ("x", html)."""
        lines = source.split("\n")
        out, i = [], 0
        item = re.compile(r"^(\s*)([-*+]|\d+\.)\s+(.*)")
        starts = re.compile(r"^(#{1,6}\s|```|>|\||\s*([-*+]|\d+\.)\s)")
        while i < len(lines):
            line = lines[i]
            if not line.strip():
                i += 1
            elif m := re.match(r"^(#{1,6})\s+(.*)", line):
                # "[0.7.1] - 2026-12-28" is the way a changelog is written, not one to read.
                inner = self.inline(re.sub(r"^\[([^\]]+)\](?!\()", r"\1", m[2].strip()).replace(" - 20", " · 20"))
                plain = html.unescape(re.sub(r"<[^>]+>", "", inner))
                out.append(("h", len(m[1]), slug(plain, self.seen), inner))
                i += 1
            elif line.startswith("```"):
                i += 1
                code = []
                while i < len(lines) and not lines[i].startswith("```"):
                    code.append(lines[i])
                    i += 1
                i += 1
                out.append(("x", f'<pre tabindex="0"><code>{esc(chr(10).join(code))}</code></pre>'))
            elif line.startswith(">"):
                quote = []
                while i < len(lines) and lines[i].startswith(">"):
                    quote.append(lines[i][1:].strip())
                    i += 1
                out.append(("x", f"<blockquote><p>{self.inline(' '.join(quote))}</p></blockquote>"))
            elif line.startswith("|"):
                rows = []
                while i < len(lines) and lines[i].startswith("|"):
                    rows.append([c.strip() for c in re.split(r"(?<!\\)\|", lines[i].strip().strip("|"))])
                    i += 1
                cells = lambda row, tag: "".join(f"<{tag}>{self.inline(c)}</{tag}>" for c in row)
                body = "".join(f"<tr>{cells(r, 'td')}</tr>" for r in rows[2:])
                out.append(("x", f'<div class="table" tabindex="0"><table><thead><tr>{cells(rows[0], "th")}</tr></thead><tbody>{body}</tbody></table></div>'))
            elif item.match(line):
                items, ordered = [], line.lstrip()[0].isdigit()
                while i < len(lines) and lines[i].strip():
                    if m := item.match(lines[i]):
                        items.append([len(m[1]), m[3]])
                    elif lines[i].startswith(" "):
                        items[-1][1] += " " + lines[i].strip()
                    else:
                        break
                    i += 1
                tag = "ol" if ordered else "ul"
                text, depths = f"<{tag}>", [items[0][0]]
                for n, (depth, body) in enumerate(items):
                    if depth > depths[-1]:
                        text += f"<{tag}>"
                        depths.append(depth)
                    elif n:
                        while depth < depths[-1] and len(depths) > 1:
                            text += f"</li></{tag}>"
                            depths.pop()
                        text += "</li>"
                    text += f"<li>{self.inline(body)}"
                out.append(("x", text + f"</li></{tag}>" * len(depths)))
            else:
                para = [line.strip()]
                i += 1
                while i < len(lines) and lines[i].strip() and not starts.match(lines[i]):
                    para.append(lines[i].strip())
                    i += 1
                out.append(("x", f"<p>{self.inline(' '.join(para))}</p>"))
        return out


# ---------- help.html and changes.html ----------

def document(out, name, title, heading, description, files, listed):
    here = {f: None for f in files}
    seen = {}
    md = Markdown(out, seen, here)
    # A link to a whole file that is on this page leads to its first heading.
    for f in files:
        first = re.search(r"^#\s+(.*)", (REPO / f).read_text("utf-8"), re.M)
        here[f] = slug(first[1], {}) if first else "main"
    blocks = []
    for f in files:
        md.folder = posixpath.dirname(f)
        found = md.blocks((REPO / f).read_text("utf-8").replace("\r\n", "\n"))
        if len(files) == 1:
            found = [b for b in found if not (b[0] == "h" and b[1] == 1)]  # the page has its own
        blocks += found

    body, contents, open_section = [], [], False
    for b in blocks:
        if b[0] == "h":
            level = min(b[1] + (1 if len(files) > 1 else 0), 6)
            if open_section:
                body.append("</section>")
            body.append(f'<section data-level="{level}"><h{level} id="{b[2]}">{b[3]}</h{level}>')
            open_section = True
            if level in listed:
                contents.append((level, b[2], re.sub(r"<[^>]+>", "", b[3])))
        else:
            if not open_section:
                body.append('<section data-level="9">')
                open_section = True
            body.append(b[1])
    if open_section:
        body.append("</section>")

    toc = "".join(f'<li class="l{level - min(listed)}"><a href="#{i}">{t}</a></li>' for level, i, t in contents)
    url = SITE + name
    current = lambda n: ' aria-current="page"' if n == name else ""
    page = f"""<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{esc(title)}</title>
<meta name="description" content="{esc(description)}">
<meta name="color-scheme" content="dark">
<meta name="theme-color" content="#000000">
<meta property="og:title" content="{esc(title)}">
<meta property="og:description" content="{esc(description)}">
<meta property="og:type" content="article">
<meta property="og:url" content="{url}">
<meta property="og:image" content="{SITE}images/notebook.png">
<meta name="twitter:card" content="summary_large_image">
<link rel="canonical" href="{url}">
<link rel="icon" href="images/icon.png">
<link rel="preload" href="fonts/allo.woff2" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="style.css">
<script src="pages.js" defer></script>
</head>
<body class="pages">
<a class="skip" href="#main">Skip to the content</a>

<header class="bar">
  <nav aria-label="Main">
    <a class="name" href="./">NoteTypeSys</a>
    <ul>
      <li><a href="help.html"{current("help.html")}>Help</a></li>
      <li><a href="changes.html"{current("changes.html")}>Changes</a></li>
      <li class="extra"><a href="{GITHUB}">GitHub</a></li>
    </ul>
    <a class="button small" href="{GITHUB}/releases/latest">Download</a>
  </nav>
</header>

<div class="reading">
  <nav class="toc" aria-label="Contents">
    <details open><summary>Contents</summary><ul>{toc}</ul></details>
  </nav>
  <main id="main" tabindex="-1">
    <h1>{esc(heading)}</h1>
    <p class="filter" role="search" hidden><label for="filter">Filter this page</label>
      <input id="filter" type="search" autocomplete="off" spellcheck="false"></p>
    <p class="none" role="status"></p>
    <div class="doc">
{chr(10).join(body)}
    </div>
  </main>
</div>
</body>
</html>
"""
    (out / name).write_text(page, "utf-8")


# ---------- The main page: translated copies and search engine data ----------

def figures(text, region):
    """The same as figures() in site.js."""
    if region.startswith("ar") and re.match(r"^[0-9.,]+( ms| s)$", text):
        text = re.sub(r"\.(?=\d)", "٫", re.sub(r",(?=\d{3})", "٬", text))
        text = text.translate(str.maketrans("0123456789", "٠١٢٣٤٥٦٧٨٩"))
        return text.replace("ms", "م.ث").replace("s", "ث")
    if not re.match(r"^[0-9.,]+( ms| s)$", text) or re.match(r"(en|ja|zh|ar|ko|hi|te|ta|pa|ur)", region):
        return text
    thin = "\u202f" if region in ("pl", "fr", "ru") else "."
    return re.sub(r"[.,]", lambda m: "," if m[0] == "." else thin, text)


class Rewrite(HTMLParser):
    """The page again, with the texts translated by the rules of site.js and paths from a subfolder."""

    def __init__(self, words, tongue):
        super().__init__(convert_charrefs=True)
        self.words, self.tongue = words, tongue
        self.out, self.open, self.text = [], [], []

    def flush(self):
        text = "".join(self.text)
        self.text = []
        if not text:
            return
        if any(t in ("script", "style") for t in self.open):
            self.out.append(text)
            return
        plain = tidy(text)
        if plain and "body" in self.open and "pre" not in self.open:
            lead, tail = re.match(r"\s*", text)[0], re.search(r"\s*$", text)[0]
            text = lead + self.words.get(plain, figures(plain, self.tongue)) + tail
        self.out.append(html.escape(text, quote=False))

    def tag(self, tag, attrs, end):
        body = tag == "body" or "body" in self.open
        made = []
        for name, value in attrs:
            if value is not None:
                if body and name in ("data-bro", "aria-label", "alt") and value:
                    value = self.words.get(value, value)
                if name in ("href", "src", "poster", "data-clip") and not re.match(r"#|/|[a-z][a-z0-9+.-]*:", value, re.I):
                    value = "../" + value
                if name in ("src", "poster"):
                    value = re.sub(r"film/en\.(mp4|jpg)$", rf"film/{self.tongue}.\1", value)
            made.append(name if value is None else f'{name}="{esc(value)}"')
        self.out.append(f"<{' '.join([tag, *made])}{end}")

    def handle_starttag(self, tag, attrs):
        self.flush()
        self.tag(tag, attrs, ">")
        if tag not in VOID:
            self.open.append(tag)

    def handle_startendtag(self, tag, attrs):
        self.flush()
        self.tag(tag, attrs, "/>")

    def handle_endtag(self, tag):
        self.flush()
        self.out.append(f"</{tag}>")
        if tag in self.open:
            del self.open[len(self.open) - 1 - self.open[::-1].index(tag):]

    def handle_data(self, data):
        self.text.append(data)

    def handle_comment(self, data):
        self.flush()
        self.out.append(f"<!--{data}-->")

    def handle_decl(self, decl):
        self.out.append(f"<!{decl}>")


class Questions(HTMLParser):
    """The questions and answers that are on the page, inside #questions."""

    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.inside, self.part, self.found = False, None, []

    def handle_starttag(self, tag, attrs):
        if tag == "section":
            self.inside = dict(attrs).get("id") == "questions"
        elif self.inside and tag == "details":
            self.found.append({"summary": "", "p": ""})
        elif self.inside and tag in ("summary", "p"):
            self.part = tag

    def handle_endtag(self, tag):
        if tag == "section":
            self.inside = False
        elif tag == self.part:
            self.part = None

    def handle_data(self, data):
        if self.inside and self.part and self.found:
            self.found[-1][self.part] += data


def address(tongue):
    return SITE if tongue == "en" else f"{SITE}{tongue}/"


def data(value):
    text = json.dumps(value, ensure_ascii=False, indent=1).replace("<", "\\u003c")
    return f'<script type="application/ld+json">\n{text}\n</script>\n'


def search_data(page, tongue, version, description):
    """Sets description and addresses, and adds what search engines and link previews read."""
    title = html.unescape(re.search(r"<title>(.*?)</title>", page, re.S)[1])
    for pattern, value in [
        (r'(<meta name="description" content=")[^"]*', description),
        (r'(<meta property="og:title" content=")[^"]*', title),
        (r'(<meta property="og:description" content=")[^"]*', description),
        (r'(<meta property="og:url" content=")[^"]*', address(tongue)),
        (r'(<link rel="canonical" href=")[^"]*', address(tongue)),
        (r'(<meta name="twitter:title" content=")[^"]*', title),
        (r'(<meta name="twitter:description" content=")[^"]*', description),
    ]:
        page, n = re.subn(pattern, lambda m: m[1] + esc(value), page)
        assert n == 1, pattern
    asked = Questions()
    asked.feed(page)
    extra = "".join(f'<link rel="alternate" hreflang="{t}" href="{address(t)}">\n' for t in ["en", *TONGUES])
    extra += f'<link rel="alternate" hreflang="x-default" href="{SITE}">\n'
    extra += data({
        "@context": "https://schema.org", "@type": "SoftwareApplication", "name": "NoteTypeSys",
        "description": description, "url": address(tongue), "inLanguage": tongue,
        "applicationCategory": "ProductivityApplication", "operatingSystem": "Windows 10, Windows 11",
        "softwareVersion": version, "license": f"{GITHUB}/blob/main/LICENSE",
        "downloadUrl": f"{GITHUB}/releases/latest", "screenshot": f"{SITE}images/notebook.png",
        "offers": {"@type": "Offer", "price": "0", "priceCurrency": "USD"},
    })
    extra += data({
        "@context": "https://schema.org", "@type": "FAQPage", "inLanguage": tongue,
        "mainEntity": [{"@type": "Question", "name": tidy(q["summary"]),
                        "acceptedAnswer": {"@type": "Answer", "text": tidy(q["p"])}} for q in asked.found],
    })
    return page.replace("</head>", extra + "</head>", 1)


def main(out):
    version = re.search(r'^version = "([^"]+)"', (REPO / "Cargo.toml").read_text("utf-8"), re.M)[1]
    source = (WEB / "index.html").read_text("utf-8")
    if KOFI:
        last = 'blob/main/LICENSE">License</a></li>'
        source = source.replace(last, f'{last}\n      <li><a href="{KOFI}">Buy NoteBro a coffee</a></li>', 1)
    english = html.unescape(re.search(r'<meta name="description" content="([^"]*)"', source)[1])

    (out / "index.html").write_text(search_data(source, "en", version, english), "utf-8")
    for tongue in TONGUES:
        words = json.loads((WEB / "lang" / f"{tongue}.json").read_text("utf-8"))
        rewrite = Rewrite(words, tongue)
        rewrite.feed(source)
        rewrite.close()
        rewrite.flush()
        page = "".join(rewrite.out)
        page = page.replace("--v:143.96", f"--v:{words['bill']}", 1)
        direction = ' dir="rtl"' if tongue in ("ar", "ur") else ""
        page = page.replace('<html lang="en">', f'<html lang="{tongue}"{direction} data-tongue="{tongue}">', 1)
        title = esc(f"NoteTypeSys. {words.get(HEADLINE, HEADLINE)}")
        page = re.sub(r"<title>.*?</title>", lambda m: f"<title>{title}</title>", page, count=1, flags=re.S)
        (out / tongue).mkdir(exist_ok=True)
        (out / tongue / "index.html").write_text(search_data(page, tongue, version, words[english]), "utf-8")

    document(out, "help.html", "Help: NoteTypeSys", "Help",
             "How to use NoteTypeSys: the user guide and what to do when something goes wrong.",
             ["docs/USER_GUIDE.md", "docs/TROUBLESHOOTING.md"], (2, 3))
    document(out, "changes.html", "Changes: NoteTypeSys", "Changes",
             "What is new, changed and fixed in each version of NoteTypeSys.", ["CHANGELOG.md"], (2,))

    (out / "robots.txt").write_text(f"User-agent: *\nAllow: /\n\nSitemap: {SITE}sitemap.xml\n", "utf-8")
    urls = [address(t) for t in ["en", *TONGUES]] + [SITE + "help.html", SITE + "changes.html"]
    (out / "sitemap.xml").write_text(
        '<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n'
        + "".join(f"<url><loc>{u}</loc></url>\n" for u in urls) + "</urlset>\n", "utf-8")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
