"""Build TetherCraft's i18n catalogs from one master table: python scripts/gen_i18n_catalogs.py

Master line: context|||English|||de|||fr|||es|||ja|||ko|||zh
Writes en, the six languages, and the pseudo-locales en-XA and ar-XB.
"""
import pathlib
import sys

ROOT = pathlib.Path(__file__).resolve().parents[1]
OUT = ROOT / "crates" / "tethercraft-app" / "i18n"
MASTER = OUT / "master.txt"
CODES = ["de", "fr", "es", "ja", "ko", "zh"]

ACCENT = dict(zip(
    "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ",
    "áƀçðéƒĝĥíĵķĺɱñóþǫŕšţúṽŵẋýžÁƁÇÐÉƑĜĤÍĴĶĹṀÑÓÞǪŔŠŢÚṼŴẊÝŽ",
))


def pseudo_xa(s: str) -> str:
    """Accented, bracketed and padded by about 30 %; {placeholders} untouched."""
    out, hole = [], False
    for ch in s:
        if ch == "{":
            hole = True
        out.append(ch if hole else ACCENT.get(ch, ch))
        if ch == "}":
            hole = False
    pad = "~" * max(2, -(-len(s) * 3 // 10))
    return "[" + "".join(out) + " " + pad + "]"


def pseudo_xb(s: str) -> str:
    """Right-to-left override around the English, so mirroring bugs show."""
    return "\u200f\u202e" + s + "\u202c\u200f"


HEADER = {
    "en": "# TetherCraft interface text, English source (the key). Generated from one master table\n"
    "# with the other catalogs, so every locale has every row. Columns: context, source, text.\n",
    "en-XA": "# Pseudo-locale en-XA (accented, padded): catches untranslated and truncated text. Not offered.\n",
    "ar-XB": "# Pseudo-locale ar-XB (right-to-left override): catches mirroring problems. Not offered.\n",
}
for c in CODES:
    HEADER[c] = f"# TetherCraft interface text, {c}. Machine translation, unreviewed: see docs/i18n.md.\n"

rows = {c: [HEADER[c]] for c in ["en", *CODES, "en-XA", "ar-XB"]}
n = 0
for i, line in enumerate(MASTER.read_text(encoding="utf-8").splitlines(), 1):
    if not line.strip():
        continue
    cols = line.split("|||")
    if len(cols) != 8:
        sys.exit(f"line {i}: {len(cols)} columns")
    ctx, src = cols[0], cols[1]
    rows["en"].append(f"{ctx}\t{src}\t{src}\n")
    for code, text in zip(CODES, cols[2:]):
        rows[code].append(f"{ctx}\t{src}\t{text}\n")
    if ctx == "@plural":
        forms = src.split("|")
        xa = "|".join(pseudo_xa(f) for f in forms)
        one, other = pseudo_xb(forms[0]), pseudo_xb(forms[1])
        # Arabic CLDR order: zero, one, two, few, many, other.
        xb = "|".join([other, one, other, other, other, other])
    else:
        xa, xb = pseudo_xa(src), pseudo_xb(src)
    rows["en-XA"].append(f"{ctx}\t{src}\t{xa}\n")
    rows["ar-XB"].append(f"{ctx}\t{src}\t{xb}\n")
    n += 1

for code, lines in rows.items():
    (OUT / f"{code}.tsv").write_text("".join(lines), encoding="utf-8", newline="\n")
print(f"rows={n} files={len(rows)}")
