#!/usr/bin/env python3
# Vendored booklet/EPUB generator (auto-synced; edit canonical source, not this copy).
r"""Owner's Manual Booklet (DesignCraft A5 PDF + Reflowable EPUB 3) Generator.

Usage:
  uv run python scripts/build_booklet.py --repo .
  uv run python scripts/build_booklet.py --repo . --epub-only
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from epub_booklet_builder import build_epub

DC_CLI = Path(r"C:\Program Files\DesignCraft\designcraft-cli.exe")
W = 420.0  # A5 width in pt
H = 595.0  # A5 height in pt
M = 30.0  # Margin in pt


def clean_md(text: str) -> str:
    text = re.sub(r"\[!\[[^\]]*\]\([^)]+\)\]\([^)]+\)", "", text)  # linked badges
    text = re.sub(r"!\[[^\]]*\]\([^)]+\)", "", text)
    text = re.sub(r"\[([^\]]+)\]\([^)]+\)", r"\1", text)
    text = re.sub(r"\*\*([^*]+)\*\*", r"\1", text)
    text = re.sub(r"\*([^*]+)\*", r"\1", text)
    text = re.sub(r"`([^`]+)`", r"\1", text)
    text = re.sub(r"\\([\\`*_{}\[\]()#+\-.!$|])", r"\1", text)  # markdown escapes such as \$
    return re.sub(r"\s+", " ", text).strip()


def detect_version(repo: Path) -> str:
    cargo = repo / "Cargo.toml"
    if cargo.exists():
        m = re.search(r'(?m)^version\s*=\s*"([^"]+)"', cargo.read_text(encoding="utf-8", errors="ignore"))
        if m:
            return m.group(1)
    pyproj = repo / "pyproject.toml"
    if pyproj.exists():
        m = re.search(r'(?m)^version\s*=\s*"([^"]+)"', pyproj.read_text(encoding="utf-8", errors="ignore"))
        if m:
            return m.group(1)
    pkg = repo / "package.json"
    if pkg.exists():
        try:
            data = json.loads(pkg.read_text(encoding="utf-8"))
            if isinstance(data.get("version"), str):
                return data["version"]
        except (OSError, json.JSONDecodeError) as exc:
            print(f"Skipping package.json version parse: {exc}")
    return "0.1.0"


def trim_clean(text: str, limit: int) -> str:
    if len(text) <= limit:
        return text
    cut = text[:limit]
    last_dot = cut.rfind(". ")
    if last_dot >= limit // 2:
        return cut[: last_dot + 1].strip()
    last_sp = cut.rfind(" ")
    return (cut[:last_sp] if last_sp > 20 else cut).rstrip(" ,;-+&(")


def fit_lines(text: str, limit: int) -> str:
    """Keep whole lines up to limit characters, so no bullet is cut mid-word."""
    kept: list[str] = []
    for line in text.split("\n"):
        if kept and len("\n".join([*kept, line])) > limit:
            break
        kept.append(line)
    return "\n".join(kept)


def detect_title_and_tagline(repo: Path) -> tuple[str, str]:
    readme = repo / "README.md"
    title = repo.name
    tagline = f"{repo.name} Studio Owner's Manual & Reference Guide"
    if not readme.exists():
        return title, tagline
    lines = readme.read_text(encoding="utf-8", errors="ignore").splitlines()
    for line in lines:
        s = line.strip()
        if s.startswith("# "):
            title = clean_md(s[2:])
            break
    in_code = False
    for line in lines:
        s = line.strip()
        if s.startswith("```"):
            in_code = not in_code
            continue
        if (
            in_code
            or not s
            or s.startswith("#")
            or s.startswith("![")
            or s.startswith("[![")
            or s.startswith("<")
            or s.startswith(">")
            or s.startswith("|")
        ):
            continue
        cleaned = clean_md(s)
        if cleaned.endswith(":") or cleaned.lower().startswith(
            (
                "tell claude",
                "tell cursor",
                "installs the windows",
                "from a local checkout",
                "or from a local checkout",
                "powershell ",
                "cargo ",
            )
        ):
            continue
        if len(cleaned) >= 25:
            tagline = trim_clean(cleaned, 210)
            break
    return title, tagline


def collect_chapters(repo: Path, max_chapters: int = 16) -> list[dict]:
    docs_dir = repo / "docs"
    wb_dir = docs_dir / "workbenches"
    candidates: list[Path] = []
    if wb_dir.is_dir():
        candidates.extend(sorted(wb_dir.glob("*.md")))
    if docs_dir.is_dir():
        for p in sorted(docs_dir.glob("*.md")):
            if p.name.upper().startswith("ANALYSIS_") or p.name.upper().startswith("STORYTOLD_"):
                continue
            candidates.append(p)
    if not candidates and (repo / "HELP.md").exists():
        candidates.append(repo / "HELP.md")

    chapters: list[dict] = []
    for md_path in candidates[:max_chapters]:
        raw = md_path.read_text(encoding="utf-8", errors="ignore")
        title = md_path.stem.replace("_", " ").title()
        bullets: list[str] = []
        paras: list[str] = []
        in_code = False
        for line in raw.splitlines():
            s = line.strip()
            if s.startswith("```"):
                in_code = not in_code
                continue
            if in_code or not s or s == "---" or s.startswith("|"):
                continue
            if s.startswith("# ") and title == md_path.stem.replace("_", " ").title():
                title = clean_md(s[2:])
            elif s.startswith("## "):
                bullets.append(clean_md(s[3:]))
            elif s.startswith("- ") and len(bullets) < 10:
                bullets.append(trim_clean(clean_md(s[2:]), 130))
            elif not s.startswith("#") and len(paras) < 3:
                c = clean_md(s)
                if len(c) >= 20:
                    paras.append(c)
        chapters.append(
            {
                "title": trim_clean(title, 72),
                "file": md_path.name,
                "summary": trim_clean(" ".join(paras), 460) or f"Documentation chapter from {md_path.name}.",
                "bullets": bullets[:10],
                "raw_md": raw,
            }
        )
    return chapters


def find_images(repo: Path, cover_override: Path | None) -> tuple[Path | None, list[Path]]:
    cover = cover_override if (cover_override and cover_override.exists()) else None
    assets_dir = repo / "docs" / "assets"
    shots: list[Path] = []
    for folder in (repo / "docs" / "screenshots", repo / "docs" / "images", repo / "assets"):
        if folder.is_dir():
            shots.extend(sorted([p for p in folder.iterdir() if p.suffix.lower() in {".png", ".jpg", ".jpeg"}]))
    if cover is None and assets_dir.is_dir():
        imgs = sorted([p for p in assets_dir.iterdir() if p.suffix.lower() in {".png", ".jpg", ".jpeg"}])
        if imgs:
            cover = imgs[0]
    if cover is None and shots:
        # Prefer battle/main console shot for cover when available
        preferred = [s for s in shots if any(k in s.stem.lower() for k in ("battle", "studio", "main", "cover"))]
        cover = preferred[0] if preferred else shots[0]
    return cover, shots


def match_chapter_screenshot(ch_file: str, ch_title: str, shots: list[Path]) -> Path | None:
    """Match a chapter markdown file to an inline UI screenshot by stem, numeric prefix, or keywords."""
    if not shots:
        return None
    ch_stem = Path(ch_file).stem.lower()
    for s in shots:
        if s.stem.lower() == ch_stem:
            return s
    # Keyword & domain-alias overlap (e.g. audio/mixing -> console/4deck, skins/midi -> panel/settings)
    aliases = {
        "audio": ("console", "4deck", "battle", "mixer"),
        "mixing": ("console", "4deck", "battle"),
        "crates": ("crates", "crate", "split", "prep"),
        "skins": ("panel", "settings", "daylight"),
        "midi": ("settings", "panel", "console"),
        "lighting": ("battle", "daylight", "panel"),
        "fleet": ("battle", "console", "split"),
        "organ": ("organ", "pipe"),
    }
    raw_tokens = {t for t in re.split(r"[^a-z0-9]+", f"{ch_stem} {ch_title.lower()}") if len(t) >= 4}
    ch_tokens = set(raw_tokens)
    for tok in raw_tokens:
        ch_tokens.update(aliases.get(tok, ()))
    best_shot: Path | None = None
    best_score = 0
    for s in shots:
        s_tokens = {t for t in re.split(r"[^a-z0-9]+", s.stem.lower()) if len(t) >= 4}
        score = len(ch_tokens & s_tokens)
        if score > best_score:
            best_score = score
            best_shot = s
    if best_shot is not None:
        return best_shot
    # Numeric prefix match only if screenshot starts with the exact chapter prefix (e.g. 01_ vs 01_)
    m = re.match(r"^(\d{2})_", ch_stem)
    if m:
        prefix = m.group(1) + "_"
        for s in shots:
            if s.stem.lower().startswith(prefix):
                return s
    return None


def add_rect(steps: list, spread: int, rect: list[float], swatch: str) -> None:
    steps.append({"command": "frame.create", "params": {"spread": spread, "rect": rect, "content": "unassigned"}})
    steps.append({"command": "object.fill", "params": {"swatch": swatch}})


def add_text(steps: list, spread: int, rect: list[float], text: str, style_name: str) -> None:
    steps.append(
        {
            "command": "frame.create",
            "params": {"spread": spread, "rect": rect, "content": "text", "text": text, "caret": True},
        }
    )
    steps.append({"command": "edit.selectAll", "params": {}})
    steps.append({"command": "style.paragraph.apply", "params": {"name": style_name, "clearOverrides": True}})


def add_image(steps: list, spread: int, rect: list[float], img_path: Path) -> None:
    if not img_path.exists():
        return
    steps.append({"command": "place.load", "params": {"path": str(img_path), "embed": True}})
    steps.append({"command": "place.drop", "params": {"spread": spread, "x": rect[0], "y": rect[1], "rect": rect}})


def build_steps(
    repo: Path,
    title: str,
    tagline: str,
    version: str,
    chapters: list[dict],
    cover_img: Path | None,
    shots: list[Path],
) -> list[dict]:
    has_gallery = len(shots) >= 2
    total_pages = 2 + (1 if has_gallery else 0) + len(chapters) + 1  # Cover + TOC + [Gallery] + Chapters + Back

    steps: list[dict] = [
        {
            "command": "file.new",
            "params": {
                "intent": "print",
                "units": "points",
                "width": W,
                "height": H,
                "pages": total_pages,
                "facingPages": False,
                "margins": M,
                "title": f"{title} v{version} Manual",
            },
        },
        # WCAG AAA Hardware Manual Palette (strictly high-contrast light text on dark backgrounds)
        {"command": "swatch.create", "params": {"name": "Obsidian", "color": "#101622"}},
        {"command": "swatch.create", "params": {"name": "WarmAmber", "color": "#F59E0B"}},
        {"command": "swatch.create", "params": {"name": "CoverCream", "color": "#F1F5F9"}},
        {"command": "swatch.create", "params": {"name": "SoftCream", "color": "#F5F2EA"}},
        {"command": "swatch.create", "params": {"name": "TintCyan", "color": "#EBF5FB"}},
        {"command": "swatch.create", "params": {"name": "InkDark", "color": "#141A26"}},
        {"command": "swatch.create", "params": {"name": "MutedSlate", "color": "#4B5563"}},
        # Paragraph Styles
        {
            "command": "style.paragraph.create",
            "params": {
                "name": "CoverTitle",
                "chars": {
                    "fontFamily": "Segoe UI",
                    "fontStyle": "Bold",
                    "size": 24,
                    "leading": {"kind": "points", "value": 28},
                    "fill": "[Paper]",
                },
            },
        },
        {
            "command": "style.paragraph.create",
            "params": {
                "name": "CoverSub",
                "chars": {
                    "fontFamily": "Segoe UI",
                    "size": 10.5,
                    "leading": {"kind": "points", "value": 15},
                    "fill": "CoverCream",
                },
            },
        },
        {
            "command": "style.paragraph.create",
            "params": {
                "name": "PageHeader",
                "chars": {
                    "fontFamily": "Segoe UI",
                    "fontStyle": "Bold",
                    "size": 13.0,
                    "leading": {"kind": "points", "value": 16.5},
                    "fill": "[Paper]",
                },
            },
        },
        {
            "command": "style.paragraph.create",
            "params": {
                "name": "BodyText",
                "chars": {
                    "fontFamily": "Segoe UI",
                    "size": 8.8,
                    "leading": {"kind": "points", "value": 12.6},
                    "fill": "InkDark",
                },
            },
        },
        {
            "command": "style.paragraph.create",
            "params": {
                "name": "CalloutText",
                "chars": {
                    "fontFamily": "Segoe UI",
                    "size": 8.2,
                    "leading": {"kind": "points", "value": 11.6},
                    "fill": "InkDark",
                },
            },
        },
        {
            "command": "style.paragraph.create",
            "params": {
                "name": "FooterText",
                "chars": {
                    "fontFamily": "Segoe UI",
                    "size": 7.5,
                    "leading": {"kind": "points", "value": 10},
                    "fill": "MutedSlate",
                },
            },
        },
    ]

    # Page 1: Cover
    add_rect(steps, 0, [0, 0, W, 200], "Obsidian")
    add_rect(steps, 0, [0, 200, W, 206], "WarmAmber")
    add_text(steps, 0, [M, 34, W - M, 106], f"{title.upper()} v{version}\nOWNER'S MANUAL", "CoverTitle")
    add_text(steps, 0, [M, 114, W - M, 188], tagline, "CoverSub")
    if cover_img is not None:
        add_image(steps, 0, [M, 224, W - M, 488], cover_img)
    else:
        add_rect(steps, 0, [M, 240, W - M, 460], "SoftCream")
        add_text(
            steps,
            0,
            [M + 16, 265, W - M - 16, 440],
            (
                f"{title} v{version}\n\n"
                f"{len(chapters)} Documentation Chapters\n"
                f"Auto-generated from {repo.name}/docs\n"
                "Laid out natively with Storytold DesignCraft."
            ),
            "BodyText",
        )
    add_text(
        steps,
        0,
        [M, 512, W - M, 565],
        f"github.com/sandraschi/{repo.name}  |  v{version}\nTypeset natively with Storytold DesignCraft",
        "FooterText",
    )

    # Page 2: Table of Contents
    add_rect(steps, 1, [0, 0, W, 54], "Obsidian")
    add_rect(steps, 1, [0, 54, W, 58], "WarmAmber")
    add_text(steps, 1, [M, 16, W - M, 46], "CONTENTS & OVERVIEW", "PageHeader")
    toc = ["1. Cover", "2. Contents & Overview"]
    ch_start = 3
    if has_gallery:
        toc.append("3. Visual Tour (Screenshots)")
        ch_start = 4
    for i, ch in enumerate(chapters, start=ch_start):
        toc.append(f"{i}. {ch['title']}")
    toc.append(f"{ch_start + len(chapters)}. Back Cover & Quick Start")
    add_text(steps, 1, [M, 74, W - M, 415], "\n".join(toc), "BodyText")
    add_rect(steps, 1, [M, 430, W - M, 540], "SoftCream")
    add_text(steps, 1, [M + 10, 440, W - M - 10, 532], f"ABOUT {title.upper()}\n{tagline}", "CalloutText")
    add_text(steps, 1, [M, 560, W - M, 580], f"{title} v{version} Manual  |  Page 2", "FooterText")

    # Optional Page 3: Screenshots Gallery
    next_sp = 2
    if has_gallery:
        add_rect(steps, next_sp, [0, 0, W, 54], "Obsidian")
        add_rect(steps, next_sp, [0, 54, W, 58], "WarmAmber")
        add_text(steps, next_sp, [M, 16, W - M, 46], "VISUAL TOUR", "PageHeader")
        boxes = [
            ([M, 76, 202, 246], [M, 250, 202, 272]),
            ([218, 76, W - M, 246], [218, 250, W - M, 272]),
            ([M, 294, 202, 464], [M, 468, 202, 490]),
            ([218, 294, W - M, 464], [218, 468, W - M, 490]),
        ]
        for shot, (irect, crect) in zip(shots, boxes, strict=False):
            add_image(steps, next_sp, irect, shot)
            add_text(steps, next_sp, crect, shot.stem.replace("_", " ").title(), "FooterText")
        add_text(
            steps, next_sp, [M, 560, W - M, 580], f"{title} v{version} Manual  |  Page {next_sp + 1}", "FooterText"
        )
        next_sp += 1

    # Chapter Pages (with inline subsection screenshot whenever a matching screenshot exists)
    for ch in chapters:
        add_rect(steps, next_sp, [0, 0, W, 54], "Obsidian")
        add_rect(steps, next_sp, [0, 54, W, 58], "WarmAmber")
        add_text(steps, next_sp, [M, 16, W - M, 46], ch["title"].upper(), "PageHeader")

        shot = match_chapter_screenshot(ch["file"], ch["title"], shots)
        if shot is not None:
            add_image(steps, next_sp, [M, 66, W - M, 232], shot)
            cap = f"UI View: {shot.stem.replace('_', ' ').title()}"
            add_text(steps, next_sp, [M, 235, W - M, 249], cap, "FooterText")
            add_text(steps, next_sp, [M, 253, W - M, 368], trim_clean(ch["summary"], 290), "BodyText")
            add_rect(steps, next_sp, [M, 376, W - M, 544], "TintCyan")
            b_txt = "KEY TOPICS & HIGHLIGHTS\n" + (
                "\n".join(f"- {b}" for b in ch["bullets"][:6]) if ch["bullets"] else f"- Source: {ch['file']}"
            )
            add_text(steps, next_sp, [M + 10, 384, W - M - 10, 538], fit_lines(b_txt, 540), "CalloutText")
        else:
            add_text(steps, next_sp, [M, 72, W - M, 275], ch["summary"], "BodyText")
            add_rect(steps, next_sp, [M, 290, W - M, 540], "TintCyan")
            b_txt = "KEY TOPICS & HIGHLIGHTS\n" + (
                "\n".join(f"- {b}" for b in ch["bullets"]) if ch["bullets"] else f"- Source: {ch['file']}"
            )
            add_text(steps, next_sp, [M + 10, 300, W - M - 10, 532], fit_lines(b_txt, 950), "CalloutText")

        add_text(
            steps, next_sp, [M, 560, W - M, 580], f"{title} v{version} Manual  |  Page {next_sp + 1}", "FooterText"
        )
        next_sp += 1

    # Back Cover
    add_rect(steps, next_sp, [0, 0, W, H], "Obsidian")
    add_rect(steps, next_sp, [0, 0, W, 8], "WarmAmber")
    add_rect(steps, next_sp, [0, H - 8, W, H], "WarmAmber")
    add_text(steps, next_sp, [M, 130, W - M, 200], f"{title.upper()} v{version}", "CoverTitle")
    add_text(
        steps,
        next_sp,
        [M, 215, W - M, 430],
        f"{tagline}\n\n"
        f"Source & Releases:\n  https://github.com/sandraschi/{repo.name}\n\n"
        "Typeset natively with Storytold DesignCraft\n"
        "Parallel EPUB 3 edition available on GitHub Releases",
        "CoverSub",
    )

    return steps


def main() -> None:
    parser = argparse.ArgumentParser(description="Build a Storytold DesignCraft A5 Owner's Manual Booklet")
    parser.add_argument("--repo", required=True, help="Path to target Craft or MCP repository")
    parser.add_argument("--title", default=None, help="Override booklet title")
    parser.add_argument("--version", default=None, help="Override version string")
    parser.add_argument("--cover", default=None, help="Optional cover image path")
    parser.add_argument("--out-dir", default=None, help="Output directory (default: <repo>/docs/booklet)")
    parser.add_argument("--no-epub", action="store_true", help="Skip parallel EPUB 3 generation")
    parser.add_argument("--epub-only", action="store_true", help="Build only the parallel EPUB 3 manual")
    parser.add_argument(
        "--sync-vendor",
        action="store_true",
        help="Vendor this script and epub_booklet_builder.py into <repo>/scripts/",
    )
    args = parser.parse_args()

    repo = Path(args.repo).resolve()
    if args.sync_vendor:
        src_dir = Path(__file__).resolve().parent
        dst_dir = repo / "scripts"
        dst_dir.mkdir(parents=True, exist_ok=True)
        banner = "# Vendored booklet/EPUB generator (auto-synced; edit canonical source, not this copy).\n"
        for src_name, dst_name in (
            ("build_craft_booklet.py", "build_booklet.py"),
            ("epub_booklet_builder.py", "epub_booklet_builder.py"),
        ):
            src_file = src_dir / src_name
            if src_file.exists():
                text = src_file.read_text(encoding="utf-8")
                if not text.startswith(banner):
                    lines = text.splitlines(keepends=True)
                    if lines and lines[0].startswith("#!"):
                        text = lines[0] + banner + "".join(lines[1:])
                    else:
                        text = banner + text
                (dst_dir / dst_name).write_text(text, encoding="utf-8", newline="\n")
        print(f"Vendored booklet scripts into {dst_dir}")

    if not args.epub_only and not DC_CLI.exists():
        raise SystemExit(f"Storytold DesignCraft CLI not found at {DC_CLI}")

    version = args.version or detect_version(repo)
    det_title, tagline = detect_title_and_tagline(repo)
    title = args.title or det_title
    chapters = collect_chapters(repo)
    cover_img, shots = find_images(repo, Path(args.cover) if args.cover else None)
    for ch in chapters:
        ch["shot"] = match_chapter_screenshot(ch["file"], ch["title"], shots)

    out_dir = Path(args.out_dir).resolve() if args.out_dir else (repo / "docs" / "booklet")
    out_dir.mkdir(parents=True, exist_ok=True)
    slug = repo.name.lower()
    out_dc = out_dir / f"{slug}-manual-v{version}.designcraft"
    out_pdf = out_dir / f"{slug}-manual-v{version}.pdf"
    out_epub = out_dir / f"{slug}-manual-v{version}.epub"
    out_thumb = out_dir / "cover_preview.png"

    if not args.epub_only:
        steps = build_steps(repo, title, tagline, version, chapters, cover_img, shots)
        with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False, encoding="utf-8") as tf:
            json.dump(steps, tf, indent=2)
            script_path = Path(tf.name)

        try:
            res = subprocess.run(  # noqa: S603
                [str(DC_CLI), "script", str(script_path), "--save", str(out_dc), "--export", str(out_pdf)],
                capture_output=True,
                text=True,
            )
            if res.returncode != 0:
                print("STDOUT:", res.stdout)
                print("STDERR:", res.stderr)
                raise SystemExit(res.returncode)
        finally:
            script_path.unlink(missing_ok=True)

        subprocess.run(  # noqa: S603
            [str(DC_CLI), "thumbnail", str(out_dc), str(out_thumb), "1200"],
            check=True,
        )

    if not args.no_epub:
        epub_cover = out_thumb if out_thumb.exists() else cover_img
        build_epub(out_epub, repo.name, title, tagline, version, chapters, epub_cover, shots)

    parts_msg = [f"Built {repo.name} v{version} manual ({len(chapters)} chapters):"]
    if out_pdf.exists() and not args.epub_only:
        parts_msg.append(f"{out_pdf.name} ({out_pdf.stat().st_size:,} B)")
    if out_epub.exists() and not args.no_epub:
        parts_msg.append(f"{out_epub.name} ({out_epub.stat().st_size:,} B)")
    print(" ".join(parts_msg))


if __name__ == "__main__":
    main()
