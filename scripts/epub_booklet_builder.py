#!/usr/bin/env python3
# Vendored booklet/EPUB generator (auto-synced; edit canonical source, not this copy).
"""Reflowable EPUB 3 builder for Craft & MCP Studio Owner's Manuals.

Called automatically by build_booklet.py (zero external dependencies).
"""

from __future__ import annotations

import html
import mimetypes
import re
import uuid
import xml.etree.ElementTree as ET
import zipfile
from datetime import UTC, datetime
from pathlib import Path

EPUB_CSS = """\
:root {
  color-scheme: light dark;
  --bg: #ffffff;
  --fg: #141a26;
  --muted: #4b5563;
  --accent: #d97706;
  --accent-bar: #f59e0b;
  --surface: #f5f2ea;
  --code-bg: #f1f5f9;
  --border: #d1d5db;
  --hero-bg: #101622;
  --hero-fg: #f8fafc;
}
@media (prefers-color-scheme: dark) {
  :root {
    --bg: #0f141e;
    --fg: #f1f5f9;
    --muted: #94a3b8;
    --accent: #fbbf24;
    --accent-bar: #f59e0b;
    --surface: #1a2232;
    --code-bg: #1e293b;
    --border: #334155;
  }
}
body {
  font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, Helvetica, Arial, sans-serif;
  line-height: 1.6;
  color: var(--fg);
  background: var(--bg);
  margin: 0;
  padding: 1.1em 1.2em;
}
.chapter-header {
  background: var(--hero-bg);
  color: var(--hero-fg);
  padding: 0.9em 1em;
  border-bottom: 4px solid var(--accent-bar);
  border-radius: 6px;
  margin-bottom: 1.1em;
}
.chapter-header h1 {
  margin: 0;
  font-size: 1.35em;
  line-height: 1.25;
  color: #ffffff;
}
.chapter-header .kicker {
  font-size: 0.78em;
  letter-spacing: 0.08em;
  text-transform: uppercase;
  color: #cbd5e1;
  margin-bottom: 0.25em;
}
h2 {
  font-size: 1.15em;
  margin: 1.3em 0 0.4em 0;
  padding-bottom: 0.2em;
  border-bottom: 1px solid var(--border);
  color: var(--fg);
}
h3 {
  font-size: 1.0em;
  margin: 1.0em 0 0.35em 0;
  color: var(--accent);
}
p { margin: 0.55em 0; }
ul, ol { margin: 0.5em 0 0.7em 1.2em; padding: 0; }
li { margin: 0.28em 0; }
figure.hero-shot {
  margin: 0.8em 0 1.1em 0;
  padding: 0.5em;
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: 8px;
  text-align: center;
}
figure.hero-shot img {
  max-width: 100%;
  height: auto;
  border-radius: 4px;
  display: block;
  margin: 0 auto;
}
figcaption {
  font-size: 0.82em;
  color: var(--muted);
  margin-top: 0.45em;
}
pre {
  background: var(--code-bg);
  border: 1px solid var(--border);
  border-radius: 6px;
  padding: 0.7em 0.85em;
  overflow-x: auto;
  font-size: 0.84em;
  line-height: 1.45;
}
code {
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  font-size: 0.88em;
  background: var(--code-bg);
  padding: 0.1em 0.3em;
  border-radius: 3px;
}
pre code { background: transparent; padding: 0; }
blockquote {
  margin: 0.8em 0;
  padding: 0.6em 0.9em;
  background: var(--surface);
  border-left: 4px solid var(--accent-bar);
  border-radius: 0 6px 6px 0;
}
table {
  width: 100%;
  border-collapse: collapse;
  margin: 0.8em 0;
  font-size: 0.88em;
}
th, td {
  border: 1px solid var(--border);
  padding: 0.42em 0.55em;
  text-align: left;
  vertical-align: top;
}
th {
  background: var(--surface);
  font-weight: 600;
}
.cover-page {
  text-align: center;
  padding: 0;
  margin: 0;
}
.cover-page img {
  max-width: 100%;
  max-height: 98vh;
  height: auto;
}
a { color: var(--accent); text-decoration: none; }
"""


def _inline_md(text: str) -> str:
    """Convert inline Markdown to valid XHTML while escaping XML entities safely."""
    # Strip markdown images inside prose (handled via dedicated figure blocks)
    text = re.sub(r"!\[[^\]]*\]\([^)]+\)", "", text)
    # Extract inline code spans first so formatting inside code is untouched
    code_tokens: list[str] = []

    def _stash_code(m: re.Match[str]) -> str:
        code_tokens.append(f"<code>{html.escape(m.group(1))}</code>")
        return f"\x00CODE{len(code_tokens) - 1}\x00"

    text = re.sub(r"`([^`]+)`", _stash_code, text)
    escaped = html.escape(text)

    # Links: keep http(s) clickable; render relative repo links as styled text
    def _link(m: re.Match[str]) -> str:
        label, url = m.group(1), m.group(2)
        if url.startswith(("http://", "https://")):
            return f'<a href="{url}">{label}</a>'
        return f"<strong>{label}</strong>"

    escaped = re.sub(r"\[([^\]]+)\]\(([^)]+)\)", _link, escaped)
    escaped = re.sub(r"\*\*([^*]+)\*\*", r"<strong>\1</strong>", escaped)
    escaped = re.sub(r"(?<!\*)\*([^*]+)\*(?!\*)", r"<em>\1</em>", escaped)

    for idx, code_html in enumerate(code_tokens):
        escaped = escaped.replace(f"\x00CODE{idx}\x00", code_html)
    return escaped


def markdown_to_xhtml(md_text: str) -> str:
    """Convert Markdown documentation to clean, well-formed XHTML5 body fragments."""
    lines = md_text.splitlines()
    out: list[str] = []
    i = 0
    n = len(lines)
    skipped_h1 = False

    while i < n:
        line = lines[i]
        s = line.strip()

        if not s or s == "---" or s == "***":
            i += 1
            continue

        # Skip raw HTML blocks (badges/align divs from GitHub READMEs)
        if s.startswith("<") and s.endswith(">"):
            i += 1
            continue

        # Fenced code block
        if s.startswith("```"):
            code_lines: list[str] = []
            i += 1
            while i < n and not lines[i].strip().startswith("```"):
                code_lines.append(lines[i])
                i += 1
            i += 1
            out.append(f"<pre><code>{html.escape(chr(10).join(code_lines))}</code></pre>")
            continue

        # Headings (skip first H1 because chapter header banner renders it)
        if s.startswith("# "):
            if not skipped_h1:
                skipped_h1 = True
                i += 1
                continue
            out.append(f"<h2>{_inline_md(s[2:].strip())}</h2>")
            i += 1
            continue
        if s.startswith("## "):
            out.append(f"<h2>{_inline_md(s[3:].strip())}</h2>")
            i += 1
            continue
        if s.startswith("### ") or s.startswith("#### "):
            heading = re.sub(r"^#+\s+", "", s)
            out.append(f"<h3>{_inline_md(heading)}</h3>")
            i += 1
            continue

        # Blockquote
        if s.startswith(">"):
            q_lines: list[str] = []
            while i < n and lines[i].strip().startswith(">"):
                q_lines.append(lines[i].strip().lstrip(">").strip())
                i += 1
            out.append(f"<blockquote><p>{_inline_md(' '.join(q_lines))}</p></blockquote>")
            continue

        # Markdown table
        if s.startswith("|") and i + 1 < n and re.match(r"^\|[\s:|-]+\|?$", lines[i + 1].strip()):
            hdr_cells = [c.strip() for c in s.strip("|").split("|")]
            i += 2
            rows: list[list[str]] = []
            while i < n and lines[i].strip().startswith("|"):
                rows.append([c.strip() for c in lines[i].strip().strip("|").split("|")])
                i += 1
            th_html = "".join(f"<th>{_inline_md(c)}</th>" for c in hdr_cells)
            body_html = "".join(
                "<tr>" + "".join(f"<td>{_inline_md(c)}</td>" for c in r[: len(hdr_cells)]) + "</tr>" for r in rows
            )
            out.append(f"<table><thead><tr>{th_html}</tr></thead><tbody>{body_html}</tbody></table>")
            continue

        # Unordered list
        if re.match(r"^[-*]\s+", s):
            items: list[str] = []
            while i < n and re.match(r"^[-*]\s+", lines[i].strip()):
                items.append(f"<li>{_inline_md(re.sub(r'^[-*]\\s+', '', lines[i].strip()))}</li>")
                i += 1
            out.append("<ul>" + "".join(items) + "</ul>")
            continue

        # Ordered list
        if re.match(r"^\d+\.\s+", s):
            items = []
            while i < n and re.match(r"^\d+\.\s+", lines[i].strip()):
                items.append(f"<li>{_inline_md(re.sub(r'^\\d+\\.\\s+', '', lines[i].strip()))}</li>")
                i += 1
            out.append("<ol>" + "".join(items) + "</ol>")
            continue

        # Paragraph
        p_lines: list[str] = [s]
        i += 1
        while i < n:
            nxt = lines[i].strip()
            if not nxt or nxt.startswith(("#", "```", ">", "|", "- ", "* ", "<")) or re.match(r"^\d+\.\s+", nxt):
                break
            p_lines.append(nxt)
            i += 1
        rendered = _inline_md(" ".join(p_lines)).strip()
        if rendered:
            out.append(f"<p>{rendered}</p>")

    return "\n".join(out)


def _wrap_xhtml(page_title: str, body_html: str) -> str:
    doc = (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        "<!DOCTYPE html>\n"
        '<html xmlns="http://www.w3.org/1999/xhtml" '
        'xmlns:epub="http://www.idpf.org/2007/ops" xml:lang="en" lang="en">\n'
        "<head>\n"
        '  <meta charset="UTF-8"/>\n'
        f"  <title>{html.escape(page_title)}</title>\n"
        '  <link rel="stylesheet" type="text/css" href="style.css"/>\n'
        "</head>\n"
        f"<body>\n{body_html}\n</body>\n"
        "</html>\n"
    )
    ET.fromstring(doc.encode("utf-8"))  # noqa: S314  # Validate XML well-formedness
    return doc


def _mime_for(path: Path) -> str:
    mt, _ = mimetypes.guess_type(path.name)
    return mt or "image/png"


def build_epub(
    out_epub: Path,
    repo_name: str,
    title: str,
    tagline: str,
    version: str,
    chapters: list[dict],
    cover_img: Path | None,
    shots: list[Path],
) -> None:
    """Build a valid, reflowable EPUB 3.0 manual with cover and inline screenshots."""
    book_uuid = str(uuid.uuid5(uuid.NAMESPACE_URL, f"https://github.com/sandraschi/{repo_name}/v{version}"))
    modified = datetime.now(tz=UTC).strftime("%Y-%m-%dT%H:%M:%SZ")

    manifest_items: list[tuple[str, str, str, str]] = []  # (id, href, media_type, properties)
    spine_ids: list[str] = []
    nav_entries: list[tuple[str, str]] = []  # (href, label)
    files_to_write: dict[str, bytes] = {}

    # Register embedded images without duplication
    img_map: dict[Path, tuple[str, str]] = {}

    def _register_image(img_path: Path, item_id: str | None = None, props: str = "") -> str:
        resolved = img_path.resolve()
        if resolved in img_map:
            return img_map[resolved][1]
        idx = len(img_map) + 1
        iid = item_id or f"img-{idx:02d}"
        safe_name = f"images/{idx:02d}_{re.sub(r'[^a-zA-Z0-9._-]', '_', img_path.name)}"
        img_map[resolved] = (iid, safe_name)
        manifest_items.append((iid, safe_name, _mime_for(img_path), props))
        files_to_write[f"OEBPS/{safe_name}"] = img_path.read_bytes()
        return safe_name

    # CSS
    manifest_items.append(("style-css", "style.css", "text/css", ""))
    files_to_write["OEBPS/style.css"] = EPUB_CSS.encode("utf-8")

    # Cover Page
    cover_meta = ""
    if cover_img is not None and cover_img.exists():
        cover_href = _register_image(cover_img, item_id="cover-img", props="cover-image")
        cover_meta = '<meta name="cover" content="cover-img"/>'
        cover_body = (
            '<div class="cover-page">'
            f'<img src="{cover_href}" alt="{html.escape(title)} v{html.escape(version)} Cover"/>'
            "</div>"
        )
        files_to_write["OEBPS/cover.xhtml"] = _wrap_xhtml(f"{title} Cover", cover_body).encode("utf-8")
        manifest_items.append(("cover-page", "cover.xhtml", "application/xhtml+xml", ""))
        spine_ids.append("cover-page")
        nav_entries.append(("cover.xhtml", "Cover"))

    # Overview Page
    ov_body = (
        '<div class="chapter-header">'
        f'<div class="kicker">Studio Owner\'s Manual | v{html.escape(version)}</div>'
        f"<h1>{html.escape(title)}</h1>"
        "</div>"
        f"<p>{html.escape(tagline)}</p>"
        "<blockquote>"
        f"<p><strong>Source &amp; Releases:</strong> "
        f'<a href="https://github.com/sandraschi/{html.escape(repo_name)}">'
        f"github.com/sandraschi/{html.escape(repo_name)}</a></p>"
        "<p>Parallel EPUB 3 edition paired with the Storytold DesignCraft A5 PDF manual.</p>"
        "</blockquote>"
    )
    files_to_write["OEBPS/00_overview.xhtml"] = _wrap_xhtml(f"{title} Overview", ov_body).encode("utf-8")
    manifest_items.append(("overview", "00_overview.xhtml", "application/xhtml+xml", ""))
    spine_ids.append("overview")
    nav_entries.append(("00_overview.xhtml", "Overview"))

    # Optional Visual Tour
    if len(shots) >= 2:
        figs: list[str] = []
        for s in shots[:8]:
            if s.exists():
                href = _register_image(s)
                cap = html.escape(s.stem.replace("_", " ").replace("-", " ").title())
                figs.append(
                    f'<figure class="hero-shot"><img src="{href}" alt="{cap}"/><figcaption>{cap}</figcaption></figure>'
                )
        gal_body = (
            '<div class="chapter-header"><div class="kicker">Visual Tour</div><h1>Interface Screenshots</h1></div>'
            + "\n".join(figs)
        )
        files_to_write["OEBPS/01_gallery.xhtml"] = _wrap_xhtml("Visual Tour", gal_body).encode("utf-8")
        manifest_items.append(("gallery", "01_gallery.xhtml", "application/xhtml+xml", ""))
        spine_ids.append("gallery")
        nav_entries.append(("01_gallery.xhtml", "Visual Tour"))

    # Chapters with inline subsection screenshots and full Markdown prose
    for idx, ch in enumerate(chapters, start=1):
        ch_id = f"ch-{idx:02d}"
        ch_href = f"ch_{idx:02d}.xhtml"
        ch_title = ch["title"]
        parts = [
            '<div class="chapter-header">'
            f'<div class="kicker">Chapter {idx:02d} | {html.escape(ch["file"])}</div>'
            f"<h1>{html.escape(ch_title)}</h1>"
            "</div>"
        ]
        shot: Path | None = ch.get("shot")
        if shot is not None and shot.exists():
            sh_href = _register_image(shot)
            cap = html.escape(shot.stem.replace("_", " ").replace("-", " ").title())
            parts.append(
                f'<figure class="hero-shot"><img src="{sh_href}" alt="{cap}"/>'
                f"<figcaption>UI View: {cap}</figcaption></figure>"
            )
        raw_md = ch.get("raw_md") or ch.get("summary", "")
        parts.append(markdown_to_xhtml(raw_md))
        files_to_write[f"OEBPS/{ch_href}"] = _wrap_xhtml(ch_title, "\n".join(parts)).encode("utf-8")
        manifest_items.append((ch_id, ch_href, "application/xhtml+xml", ""))
        spine_ids.append(ch_id)
        nav_entries.append((ch_href, f"{idx}. {ch_title}"))

    # EPUB 3 Navigation Document (nav.xhtml)
    nav_lis = "".join(f'<li><a href="{href}">{html.escape(label)}</a></li>' for href, label in nav_entries)
    nav_body = (
        '<div class="chapter-header"><div class="kicker">Navigation</div><h1>Table of Contents</h1></div>'
        f'<nav epub:type="toc" id="toc"><ol>{nav_lis}</ol></nav>'
    )
    files_to_write["OEBPS/nav.xhtml"] = _wrap_xhtml("Table of Contents", nav_body).encode("utf-8")
    manifest_items.append(("nav", "nav.xhtml", "application/xhtml+xml", "nav"))

    # EPUB 2 Fallback TOC (toc.ncx)
    ncx_points = "".join(
        f'<navPoint id="np-{i}" playOrder="{i}">'
        f"<navLabel><text>{html.escape(label)}</text></navLabel>"
        f'<content src="{href}"/></navPoint>'
        for i, (href, label) in enumerate(nav_entries, start=1)
    )
    toc_ncx = (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1">\n'
        f'<head><meta name="dtb:uid" content="urn:uuid:{book_uuid}"/></head>\n'
        f"<docTitle><text>{html.escape(title)} v{html.escape(version)}</text></docTitle>\n"
        f"<navMap>{ncx_points}</navMap>\n"
        "</ncx>\n"
    )
    ET.fromstring(toc_ncx.encode("utf-8"))  # noqa: S314
    files_to_write["OEBPS/toc.ncx"] = toc_ncx.encode("utf-8")
    manifest_items.append(("ncx", "toc.ncx", "application/x-dtbncx+xml", ""))

    # Package OPF (content.opf)
    manifest_xml = "\n    ".join(
        f'<item id="{iid}" href="{href}" media-type="{mt}"' + (f' properties="{props}"' if props else "") + "/>"
        for iid, href, mt, props in manifest_items
    )
    spine_xml = "\n    ".join(f'<itemref idref="{sid}"/>' for sid in spine_ids)
    content_opf = (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="bookid">\n'
        '  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">\n'
        f'    <dc:identifier id="bookid">urn:uuid:{book_uuid}</dc:identifier>\n'
        f"    <dc:title>{html.escape(title)} v{html.escape(version)} Owner's Manual</dc:title>\n"
        "    <dc:creator>Sandra Schipal</dc:creator>\n"
        "    <dc:language>en</dc:language>\n"
        f"    <dc:description>{html.escape(tagline)}</dc:description>\n"
        f'    <meta property="dcterms:modified">{modified}</meta>\n'
        f"    {cover_meta}\n"
        "  </metadata>\n"
        f"  <manifest>\n    {manifest_xml}\n  </manifest>\n"
        f'  <spine toc="ncx">\n    {spine_xml}\n  </spine>\n'
        "</package>\n"
    )
    ET.fromstring(content_opf.encode("utf-8"))  # noqa: S314
    files_to_write["OEBPS/content.opf"] = content_opf.encode("utf-8")

    container_xml = (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">\n'
        "  <rootfiles>\n"
        '    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>\n'
        "  </rootfiles>\n"
        "</container>\n"
    )
    ibooks_xml = (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        "<display_options>\n"
        '  <platform name="*"><option name="specified-fonts">true</option></platform>\n'
        "</display_options>\n"
    )

    out_epub.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(out_epub, "w") as zf:
        # EPUB spec: mimetype MUST be first and uncompressed
        zf.writestr("mimetype", b"application/epub+zip", compress_type=zipfile.ZIP_STORED)
        zf.writestr("META-INF/container.xml", container_xml.encode("utf-8"), compress_type=zipfile.ZIP_DEFLATED)
        zf.writestr(
            "META-INF/com.apple.ibooks.display-options.xml",
            ibooks_xml.encode("utf-8"),
            compress_type=zipfile.ZIP_DEFLATED,
        )
        for arc_name, payload in files_to_write.items():
            zf.writestr(arc_name, payload, compress_type=zipfile.ZIP_DEFLATED)
