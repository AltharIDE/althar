# /// script
# requires-python = ">=3.11"
# dependencies = ["fonttools==4.69.1", "brotli==1.2.1"]
# ///
"""The kit's fonts for the native app, made from the files the web kit loads.

The web kit loads Inter and JetBrains Mono from @fontsource-variable (packages/ui/.storybook/preview.tsx and the
desktop's renderer import their index.css): one variable woff2 per script, each named by its @font-face's
unicode-range. GPUI reads neither woff2 nor a variable font's weight axis (its Linux text system shapes and draws a
variable font at its default instance only), so this writes, for each family and each weight the kit's CSS asks for,
one static TrueType file: every script's file of the family pinned at that weight, merged in the order the browser
tries them (the last @font-face first, as CSS Fonts says for overlapping ranges), and named as the CSS names the
family ("Inter Variable", not the "Inter" the files carry inside, which would mix with an Inter the system has).
Each file gives only the characters a browser takes from it: those of its unicode-range that no file tried before it
has. A file also maps characters outside its range (latin-ext's has a space and a ’ of its own), which a browser
never draws; left in, the merge swaps them in for latin's wherever the script is Latin (a `locl` it adds), and they
kern with none of latin's letters ("ana’s" was 0.1em wider than Chromium's).

The glyphs, their outlines at that weight, the kerning and the features are the woff2s' own: nothing is added, so
a character the web kit's files leave out (↵, ⌘) falls back to the next font in the stack on both sides. It also
writes src/fonts/files.rs, which includes the files in the kit, and copies each family's OFL beside its files.

  uv run apps/native/crates/kit/scripts/fonts.py [--check]

With --check it writes nothing and fails where a file isn't what it would write.
"""

import io
import re
import shutil
import sys
from pathlib import Path

from fontTools.merge import Merger, Options
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

KIT = Path(__file__).resolve().parents[1]
ROOT = KIT.parents[3]
UI = ROOT / "packages/ui"
PACKAGES = UI / "node_modules/@fontsource-variable"
OUT = KIT / "assets/fonts"
RUST = KIT / "src/fonts/files.rs"

# The families the kit's tokens name first (--font and --mono), and the package each comes from.
FAMILIES = [
    ("Inter Variable", "inter"),
    ("JetBrains Mono Variable", "jetbrains-mono"),
]

# Weights a browser gives on its own: normal, bold (a heading, <b>), and bolder over the kit's heaviest.
BROWSER_WEIGHTS = {400, 700, 900}


def fail(why: str):
    print(f"fonts: {why}", file=sys.stderr)
    sys.exit(1)


def kit_weights() -> list[int]:
    """Every weight the kit's CSS sets, as `font-weight` or the weight of a `font` shorthand."""
    weights = set(BROWSER_WEIGHTS)
    for css in (UI / "src").rglob("*.css"):
        text = css.read_text()
        for value in re.findall(r"font-weight:\s*([^;}\s]+)", text):
            if value.isdigit():
                weights.add(int(value))
            elif value in ("bold", "normal"):
                weights.add(700 if value == "bold" else 400)
            elif value not in ("inherit", "var(--weight)"):
                fail(f"{css.relative_to(ROOT)}: a weight this doesn't read: {value}")
        for value in re.findall(r"\bfont:\s*(\d{3})\b", text):
            weights.add(int(value))
    return sorted(weights)


def faces(package: str) -> list[dict]:
    """The package's @font-face rules in index.css, the order the browser tries them: the last first."""
    css = (PACKAGES / package / "index.css").read_text()
    found = []
    for block in re.findall(r"@font-face\s*{([^}]*)}", css):
        src = re.search(r"url\(\./files/([^)]+)\)", block)
        weight = re.search(r"font-weight:\s*(\d+)\s+(\d+)", block)
        style = re.search(r"font-style:\s*(\w+)", block)
        if not (src and weight and style):
            fail(f"{package}/index.css: a @font-face this doesn't read: {block.strip()}")
        if style.group(1) != "normal":
            continue
        found.append(
            {
                "file": src.group(1),
                "min": int(weight.group(1)),
                "max": int(weight.group(2)),
                "range": unicode_range(package, block),
            }
        )
    if not found:
        fail(f"{package}/index.css has no @font-face")
    return list(reversed(found))


def unicode_range(package: str, block: str) -> list[range]:
    """A @font-face's unicode-range: the characters a browser takes from its file."""
    found = re.search(r"unicode-range:\s*([^;]+);", block)
    if not found:
        fail(f"{package}/index.css: a @font-face with no unicode-range: {block.strip()}")
    ranges = []
    for part in found.group(1).split(","):
        one = re.fullmatch(r"U\+([0-9A-Fa-f]+)(?:-([0-9A-Fa-f]+))?", part.strip())
        if not one:
            fail(f"{package}/index.css: a unicode-range this doesn't read: {part.strip()}")
        first = int(one.group(1), 16)
        ranges.append(range(first, int(one.group(2) or one.group(1), 16) + 1))
    return ranges


def slug(family: str) -> str:
    return family.lower().replace(" ", "-")


def build(family: str, package: str, weight: int, scratch: Path) -> bytes:
    """The family's scripts at `weight`, merged into one static font named as the CSS names it."""
    pinned = []
    created = None
    taken: set[int] = set()
    for index, face in enumerate(faces(package)):
        font = TTFont(PACKAGES / package / "files" / face["file"])
        created = created or font["head"].created
        font.flavor = None
        # Only the characters a browser takes from this file: in its range, and in no file it tries first.
        for table in font["cmap"].tables:
            if table.isUnicode():
                table.cmap = {
                    char: glyph
                    for char, glyph in table.cmap.items()
                    if char not in taken and any(char in part for part in face["range"])
                }
        taken.update(font.getBestCmap())
        static = instancer.instantiateVariableFont(
            font, {"wght": max(face["min"], min(face["max"], weight))}, updateFontNames=False
        )
        path = scratch / f"{index}.ttf"
        static.save(path)
        pinned.append(str(path))
    merged = Merger(options=Options(drop_tables=[])).merge(pinned)

    name = merged["name"]
    postscript = family.replace(" ", "")
    for name_id, value in {
        1: family,
        2: "Regular",
        3: f"{postscript}-{weight};althar",
        4: f"{family} {weight}",
        6: f"{postscript}-{weight}",
        16: family,
        17: str(weight),
    }.items():
        name.removeNames(nameID=name_id)
        name.setName(value, name_id, 3, 1, 0x409)
    # What a variable font says of its instances no longer holds for one weight.
    name.removeNames(nameID=25)
    merged["OS/2"].usWeightClass = weight
    # One weight, as its own face: not the regular of a family with bold beside it.
    merged["OS/2"].fsSelection &= ~(1 << 6 | 1 << 5)
    merged["head"].macStyle &= ~1
    # Merging stamps the font with the time it ran; it keeps its source's, so the same files are written each time.
    merged["head"].created = merged["head"].modified = created

    out = io.BytesIO()
    merged.recalcTimestamp = False
    merged.save(out)
    return out.getvalue()


def main():
    check = "--check" in sys.argv[1:]
    if not PACKAGES.exists():
        fail(f"{PACKAGES.relative_to(ROOT)} is missing: run `bun install` first")
    weights = kit_weights()
    scratch = Path("/tmp") / "althar-kit-fonts"
    scratch.mkdir(exist_ok=True)

    written: dict[Path, bytes] = {}
    rust = [
        "// @generated by apps/native/crates/kit/scripts/fonts.py from @fontsource-variable's files, which the web kit",
        "// loads. Don't edit it: run `uv run apps/native/crates/kit/scripts/fonts.py`.",
        "",
        "/// Each family the kit draws with, at each weight its CSS asks for: the family as the CSS names it, the weight,",
        "/// and the file.",
        "pub(crate) const FILES: &[(&str, u16, &[u8])] = &[",
    ]
    for family, package in FAMILIES:
        for weight in weights:
            file = OUT / f"{slug(family)}-{weight}.ttf"
            written[file] = build(family, package, weight, scratch)
            rust.append(
                f'    ("{family}", {weight}, include_bytes!("../../assets/fonts/{file.name}")),'
            )
        written[OUT / f"{slug(family)}-OFL.txt"] = (PACKAGES / package / "LICENSE").read_bytes()
    rust.append("];")
    written[RUST] = ("\n".join(rust) + "\n").encode()

    stale = [path for path, data in written.items() if not path.exists() or path.read_bytes() != data]
    extra = [path for path in OUT.glob("*") if path not in written]
    if check:
        if stale or extra:
            fail("stale: " + ", ".join(str(path.relative_to(KIT)) for path in stale + extra))
        return
    OUT.mkdir(parents=True, exist_ok=True)
    RUST.parent.mkdir(parents=True, exist_ok=True)
    for path in extra:
        path.unlink()
    for path, data in written.items():
        path.write_bytes(data)
    shutil.rmtree(scratch, ignore_errors=True)
    print(f"fonts: {len(weights)} weights of {len(FAMILIES)} families, {sum(len(d) for d in written.values()) // 1024} KB")


if __name__ == "__main__":
    main()
