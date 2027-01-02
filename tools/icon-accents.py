"""Splits ribbon icons into two layers, so part of each can be drawn in the accent color.

    python tools/icon-accents.py        (needs: pip install fonttools)

Adds two glyphs per icon in ACCENTS to assets/FluentSystemIcons-Regular.ttf, the icon without
its accent and the accent alone, and writes src/app/view/icon_layers.rs, which pairs them with
the icon's own glyph. The outlines are the font's own, sorted into two glyphs and never redrawn,
so both layers are drawn just as the whole icon is. tools/fluent-icons.ps1 downloads a fresh
font: run this after it. Running it twice does no harm.

An icon is a list of outlines ("contours"). ACCENTS says which are the accent; a shape's holes
go with it. Icons left out stay in one color: letters (Bold, Italic), and those drawn as a
single outline, which have no part to pick out.
"""

import copy
import pathlib
import re

from fontTools.ttLib import TTFont
from fontTools.ttLib.tables._g_l_y_f import GlyphCoordinates

ROOT = pathlib.Path(__file__).resolve().parent.parent
FONT = ROOT / "assets/FluentSystemIcons-Regular.ttf"
ICONS = ROOT / "src/app/view/icons.rs"
LAYERS = ROOT / "src/app/view/icon_layers.rs"

# The layers' code points: a private use plane Microsoft's font leaves empty.
FIRST = 0x100000

ACCENTS = {
    "PASTE": [2, 3],  # the page
    "CUT": [1, 2, 4, 5],  # the handles (4 and 5 come from SPLITS)
    "COPY": [1, 2],  # the front page
    "CHANGE_CASE": [2, 3],  # the small a
    "CLEAR_FORMATTING": [3, 4, 5],  # the eraser
    "MATH": [1],  # the x
    "BULLETS": [0, 4, 5],
    "NUMBERED": [0, 1, 2, 3, 4],
    "TASKS": [0, 4, 5],
    "OUTDENT": [1],
    "INDENT": [3],
    "LINK": [2],  # the middle bar
    "PAGE_LINK": [2, 3, 4, 5],
    "TABLE": [6, 7],  # the plus
    "PICTURE": [0, 1],  # the sun
    "PICTURE_EDIT": [3],  # the pencil
    "PICTURE_FORMAT": [0, 1],
    "CODE_BLOCK": [2, 3],  # the brackets
    "VISUAL": [1, 2],  # the iris
    "SOURCE": [0],  # the slash
    "REPLACE": [4, 5],
    "PROPERTIES": [0],
    "ZOOM_IN": [0],
    "ZOOM_OUT": [0],
    "INFO": [0, 1],
    "HELP": [2, 3],
    "NEW_PAGE": [2, 3],
    "SAVE_AS": [2],  # the pencil
    "RENAME": [0],  # the caret
    "PAGE_WIDTH": [0, 1],  # the arrows
    "RECENT": [1],  # the hands
    "DICTIONARY": [2, 3],  # the letter
    "PROOFING": [6],  # the check mark
    "EXPORT": [2, 3],
    "IMPORT": [2, 3],
    "THEMES": [2, 3],  # the front A
    "TEMPLATES": [3],  # the tag behind
    "SHARE": [1, 2],  # the arrow
    "ONLINE": [1, 2],  # the database
    "ACCESSIBILITY": [2, 3],
    "MARKDOWN": [0],  # the arrow
    "TABLE_SELECT": [6],  # the pointer
    "TABLE_DELETE": [6, 7],
    "ROW_ABOVE": [0],
    "ROW_BELOW": [0],
    "COLUMN_LEFT": [0],
    "COLUMN_RIGHT": [0],
    "TABLE_SPLIT": [2],
    "SORT": [3],  # the arrow
    "TO_TEXT": [0, 1],  # the pilcrow
    "LINK_EDIT": [3],  # the pencil
    "LINK_OPEN": [1],  # the arrow
    "LINK_COPY": [1, 2],
    "LINK_REMOVE": [3, 4],
    "FEEDBACK": [3, 5],  # the speech bubble
}

# Contours cut in two or more first: {icon: (contour, [(first, last), ...])}. The points from
# `first` to `last` become a contour of their own, added after the others, closed by a straight
# line that both sides share. The scissors' handles are one outline with a blade.
SPLITS = {"CUT": (0, [(7, 16), (18, 27)])}


def contours(glyph, table):
    """The glyph's outlines, each a list of (point, flag)."""
    points, ends, flags = glyph.getCoordinates(table)
    result, start = [], 0
    for end in ends:
        result.append(list(zip(points[start : end + 1], flags[start : end + 1])))
        start = end + 1
    return result


def split(shapes, contour, ranges):
    points = shapes[contour]
    inside = {i for first, last in ranges for i in range(first + 1, last)}
    parts = [points[first : last + 1] for first, last in ranges]
    for first, last in ranges:
        assert points[first][1] & 1 and points[last][1] & 1, "cut at on-curve points"
    shapes[contour] = [point for i, point in enumerate(points) if i not in inside]
    return shapes + parts


def layer(source, shapes):
    """A glyph like `source` with only these outlines."""
    glyph = copy.deepcopy(source)
    glyph.numberOfContours = len(shapes)
    flat = [point for shape in shapes for point in shape]
    glyph.coordinates = GlyphCoordinates([point for point, _ in flat])
    glyph.flags = bytearray(flag for _, flag in flat)
    ends, end = [], -1
    for shape in shapes:
        end += len(shape)
        ends.append(end)
    glyph.endPtsOfContours = ends
    # The bounding box stays the source's. Microsoft's are not tight (they start at 0, 0, as the
    # side bearing does); a renderer places the outline by the two together, so a tight box
    # would move the layer.
    return glyph


def main():
    # No recalculated boxes, for the same reason: it would move every icon in the font.
    font = TTFont(FONT, recalcBBoxes=False, recalcTimestamp=False)
    table, metrics, cmap = font["glyf"], font["hmtx"], font.getBestCmap()
    icons = dict(re.findall(r'pub const (\w+): &str = "\\u\{(\w+)\}"', ICONS.read_text("utf-8")))
    order = font.getGlyphOrder()
    code, arms, done = FIRST, [], {}
    for name, accent in ACCENTS.items():
        whole = icons[name]
        if whole in done:  # the same icon under two names (Copy, Copy link)
            assert done[whole] == accent, name
            continue
        done[whole] = accent
        source_name = cmap[int(whole, 16)]
        source = table[source_name]
        shapes = contours(source, table)
        if name in SPLITS:
            shapes = split(shapes, *SPLITS[name])
        assert max(accent) < len(shapes) and len(accent) < len(shapes), name
        for suffix, part in (
            ("base", [s for i, s in enumerate(shapes) if i not in accent]),
            ("accent", [s for i, s in enumerate(shapes) if i in accent]),
        ):
            glyph_name = f"{source_name}.{suffix}"
            if glyph_name not in table.glyphs:
                order.append(glyph_name)
            table.glyphs[glyph_name] = layer(source, part)
            metrics[glyph_name] = metrics[source_name]
            for sub in font["cmap"].tables:
                if sub.format == 12:
                    sub.cmap[code] = glyph_name
            code += 1
        arms.append(
            f'        icons::{name} => ("\\u{{{code - 2:X}}}", "\\u{{{code - 1:X}}}"),'
        )
    font.setGlyphOrder(order)
    table.glyphOrder = order
    font.save(FONT)
    lines = [
        "//! The two-color icons' layers, as glyphs added to the icon font. Generated by",
        "//! tools/icon-accents.py, which says which part of each icon is the accent.",
        "",
        "use super::icons;",
        "",
        "/// The glyphs that draw the icon `glyph` in two colors, one over the other: the icon without",
        "/// its accent, and the accent alone. None for an icon in one color.",
        "pub fn layers(glyph: &str) -> Option<(&'static str, &'static str)> {",
        "    Some(match glyph {",
        *arms,
        "        _ => return None,",
        "    })",
        "}",
        "",
    ]
    LAYERS.write_text("\n".join(lines), "utf-8", newline="\n")
    print(f"{len(arms)} icons in two colors")


if __name__ == "__main__":
    main()
