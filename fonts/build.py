#!/usr/bin/env -S uv run -q --script
# /// script
# dependencies = ["fonttools==4.60.1"]
# ///
"""Makes the four fonts in this folder from the originals.

    fonts/build.py

Fetches Nimbus Sans, keeps the characters for English and Western Europe, takes out kerning,
ligatures and hints, and fits each digit and symbol to its width and box in boxes.tsv. Letters keep
their shapes. Numbers in that table are in thousandths of the font size.
"""
import hashlib
import io
import urllib.request
from pathlib import Path

from fontTools import subset
from fontTools.pens.boundsPen import BoundsPen
from fontTools.pens.t2CharStringPen import T2CharStringPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont

HERE = Path(__file__).parent
# URW++'s files of June 2016, in the revision that put them under the Open Font License.
REVISION = "1b5267a9a14d8d5bcf261e067187e382df40c520"
SOURCE = f"https://raw.githubusercontent.com/twardoch/urw-core35-fonts/{REVISION}"
# The column in boxes.tsv, the average width that letter spacing goes by, and the SHA-256.
FACES = {
    "NimbusSans-Regular": (1, 441, "795465b47db760fd7dd40a24b52e65ba2d8cd4962cbe51069524b3f615d90a22"),
    "NimbusSans-Bold": (2, 479, "286fa05170fd8c798dd870213f8f4f2575394773429928b52d14fe2a92f17301"),
    "NimbusSansNarrow-Regular": (3, 362, "bf5501ac4ed7440f29cfdbe008fed2c059a3e0ce8eb9120327622056c6fc3166"),
    "NimbusSansNarrow-Bold": (4, 392, "395bc9a6848c8605e577b198bdf1810c21f305a294a1a5d5f99fec6f301b5e02"),
}
CHARACTERS = [*range(0x20, 0x7F), *range(0xA0, 0x100), 0x152, 0x153, 0x178]
CHARACTERS += [0x2013, 0x2014, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2026, 0x20AC, 0x2122]


def fetch(name, digest):
    with urllib.request.urlopen(f"{SOURCE}/{name}.otf", timeout=60) as r:
        data = r.read()
    if hashlib.sha256(data).hexdigest() != digest:
        raise SystemExit(f"{name}.otf isn't the file expected")
    return io.BytesIO(data)


def boxes(column):
    for line in (HERE / "boxes.tsv").read_text().splitlines()[1:]:
        cells = line.split("\t")
        yield int(cells[0], 16), [int(n) for n in cells[column].split()]


def fit(font, glyph, width, box):
    """Stretches and moves a glyph so its outline fills `box`."""
    glyphs = font.getGlyphSet()
    now = BoundsPen(glyphs)
    glyphs[glyph].draw(now)
    left, bottom, right, top = now.bounds
    x = (box[2] - box[0]) / (right - left)
    y = (box[3] - box[1]) / (top - bottom)
    pen = T2CharStringPen(width, glyphs)
    glyphs[glyph].draw(TransformPen(pen, (x, 0, 0, y, box[0] - left * x, box[1] - bottom * y)))
    cff = font["CFF "].cff.topDictIndex[0]
    old = cff.CharStrings[glyph]
    cff.CharStrings[glyph] = pen.getCharString(old.private, old.globalSubrs)
    font["hmtx"][glyph] = (width, box[0])


def build(name, column, average, digest):
    options = subset.Options()
    options.layout_features = []
    options.hinting = False
    options.notdef_outline = True
    options.name_IDs = [0, 1, 2, 3, 4, 5, 6]
    options.drop_tables += ["GPOS", "GSUB", "GDEF"]
    font = subset.load_font(fetch(name, digest), options)
    tool = subset.Subsetter(options)
    tool.populate(unicodes=CHARACTERS)
    tool.subset(font)
    cmap = font.getBestCmap()
    absent = [f"{c:04X}" for c in CHARACTERS if c not in cmap]
    if absent:
        raise SystemExit(f"{name} has no {' '.join(absent)}")
    done = {}
    for code, (width, *box) in boxes(column):
        glyph = cmap[code]
        # Some glyphs are used for two characters.
        if done.setdefault(glyph, (width, box)) != (width, box):
            raise SystemExit(f"{name}: {glyph} can't fit two boxes")
        fit(font, glyph, width, box)
    font["OS/2"].xAvgCharWidth = average
    # No limits on embedding, as the licence has it.
    font["OS/2"].fsType = 0
    names = font["name"]
    version = names.getDebugName(5)
    names.setName(f"{version}; subset and changed for lbx-render", 5, 3, 1, 0x409)
    names.setName("SIL Open Font License 1.1, see OFL.txt", 13, 3, 1, 0x409)
    font.recalcTimestamp = False
    font.save(HERE / f"{name}.otf")
    print(f"{name}.otf  {(HERE / f'{name}.otf').stat().st_size} bytes")


for name, rest in FACES.items():
    build(name, *rest)
