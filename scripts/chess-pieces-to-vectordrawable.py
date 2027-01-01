#!/usr/bin/env python3
"""Convert the twelve Staunton SVGs into Android VectorDrawables.

The website draws the set from inlined markup (`website/src/components/games/play/ChessPieces.tsx`); the phone has
to draw the same twelve shapes. A VectorDrawable is not an SVG: it has no `style` attribute, no arbitrary `matrix()`
transform, and its defaults differ (an unpainted path is transparent, not black). So this converts properly —
inheriting fill/stroke down the tree, reading `style` as well as attributes, and expressing each transform as the
group attributes VectorDrawable does support — rather than copying path data into a template.

Usage:
    python3 scripts/chess-pieces-to-vectordrawable.py --source /tmp/pieces
        --drawable android-app/app/src/main/res/drawable

`--source` must hold the upstream files `{l,d}{k,q,r,b,n,p}.svg` from
<https://commons.wikimedia.org/wiki/Category:SVG_chess_pieces> (Colin M.L. Burnett, 2008, GPLv2+/BSD/CC-BY-SA 3.0 —
see `CHESS-PIECES-NOTICE.md`).

Colour mapping is the website's, exactly: a light piece is a light body with a dark contour, a dark piece a dark body
with a light contour. The two source colours (`#ffffff`, `#000000`) become `@color/` references, so the palette lives
in one place the theme and the drawables share.
"""

from __future__ import annotations

import argparse
import math
import re
import xml.etree.ElementTree as ET
from pathlib import Path

SVG_NS = "{http://www.w3.org/2000/svg}"

# Upstream tint -> the colour the drawable is painted in, per side. Light pieces draw their body in `#ffffff` and
# their outline in `#000000`; dark pieces the reverse, including the light details (the knight's eye) that sit inside a
# dark shape.
#
# The values are the website's `--color-piece-*` tokens verbatim. They are written into the drawable rather than
# referenced as `@color/…`, because this module's minSdk is 23 and Gradle rasterises any vector that uses a feature
# newer than that (here `fillType="evenOdd"`, API 24) into PNGs — and rasterisation cannot resolve a resource
# reference. `ChessPieceArtTest` pins the four values to the tokens, so the copy cannot drift silently.
TOKENS = {
    "white": {"ffffff": "#FFFDF7", "000000": "#09121A"},
    "black": {"000000": "#050B11", "ffffff": "#F2F3F4"},
}

KINDS = {"k": "king", "q": "queen", "r": "rook", "b": "bishop", "n": "knight", "p": "pawn"}

# The one piece upstream draws with no light element at all: the dark pawn's fill and stroke are both black, so it is
# a silhouette with no contour. The website renders it the same way, and this converter must not invent an edge the
# other client does not have — a piece that differed between the two is exactly what this port exists to prevent.
CONTOURLESS = {"black_pawn"}

# Properties a path inherits from its ancestors, and the VectorDrawable attribute each becomes.
INHERITED = (
    "fill",
    "fill-rule",
    "stroke",
    "stroke-width",
    "stroke-linecap",
    "stroke-linejoin",
    "stroke-miterlimit",
    "stroke-dasharray",
)


def parse_style(element: ET.Element) -> dict[str, str]:
    """Attributes and `style` merged, `style` winning — the order SVG itself applies them."""
    props = {key: value for key, value in element.attrib.items() if key != "style"}
    for declaration in element.attrib.get("style", "").split(";"):
        if ":" in declaration:
            key, value = declaration.split(":", 1)
            props[key.strip()] = value.strip()
    return props


def expand_hex(value: str) -> str:
    """`#abc` becomes `#aabbcc`; anything that is not a hex colour is returned untouched."""
    match = re.fullmatch(r"#([0-9a-fA-F]{3})", value.strip())
    if match:
        return "#" + "".join(ch * 2 for ch in match.group(1))
    return value.strip()


def token_for(colour: str, side: str) -> str:
    """The colour resource a source tint maps to. Anything unexpected is a hard error, never a guess."""
    hex_value = expand_hex(colour).lower()
    key = hex_value.lstrip("#")
    if len(key) != 6 or not re.fullmatch(r"[0-9a-f]{6}", key):
        raise ValueError(f"{side}: not a hex colour: {colour!r}")
    if key not in TOKENS[side]:
        raise ValueError(f"{side}: unexpected colour {colour!r}; the set should only use black and white")
    return TOKENS[side][key]


def format_number(value: float) -> str:
    """Fixed-point without trailing zeros, so the XML stays readable and diffable.

    Values within a thousandth of an integer are snapped to it: `atan2` over `matrix(0.866,0.5,…)` yields
    30.0007 degrees, and a board that says `rotation="30.0007"` invites a reader to believe the skew is real.
    """
    if abs(value - round(value)) < 1e-3:
        value = float(round(value))
    text = f"{value:.4f}".rstrip("0").rstrip(".")
    return text if text not in ("", "-0") else "0"


def transform_to_group(transform: str) -> dict[str, str]:
    """Express an SVG transform as VectorDrawable group attributes, or refuse it.

    Only what the set actually uses is accepted: a translation, or a rotation with uniform scale. VectorDrawable
    groups compose as translate * rotate * scale about a pivot, which is exactly an SVG `matrix` of that shape with
    pivot 0 — so the result is not an approximation. An arbitrary skew has no representation here and raises.
    """
    transform = transform.strip()
    if not transform:
        return {}
    match = re.fullmatch(r"translate\(\s*([-\d.]+)\s*[, ]\s*([-\d.]+)\s*\)", transform)
    if match:
        return {"translateX": format_number(float(match.group(1))), "translateY": format_number(float(match.group(2)))}
    match = re.fullmatch(
        r"matrix\(\s*([-\d.]+)[, ]([-\d.]+)[, ]([-\d.]+)[, ]([-\d.]+)[, ]([-\d.]+)[, ]([-\d.]+)\s*\)",
        transform,
    )
    if not match:
        raise ValueError(f"unsupported transform: {transform!r}")
    a, b, c, d, e, f = (float(value) for value in match.groups())
    # Decompose M = T(e,f) * R(theta) * S(s). A rotation with uniform scale has d == a and c == -b.
    if not (math.isclose(a, d, abs_tol=1e-6) and math.isclose(c, -b, abs_tol=1e-6)):
        raise ValueError(f"transform is not a rotation with uniform scale: {transform!r}")
    scale = math.hypot(a, b)
    rotation = math.degrees(math.atan2(b, a))
    group = {"translateX": format_number(e), "translateY": format_number(f), "rotation": format_number(rotation)}
    if not math.isclose(scale, 1.0, abs_tol=1e-3):
        group["scaleX"] = format_number(scale)
        group["scaleY"] = format_number(scale)
    return group


def convert(path: Path, side: str, indent: str = "    ") -> tuple[str, dict[str, int]]:
    """One SVG file to one VectorDrawable body.

    Returns the XML text and a count of what was emitted, which the caller prints so a silent loss (a style the
    converter did not understand, an empty piece) is visible in the run instead of on a phone.
    """
    root = ET.parse(path).getroot()
    view_box = root.attrib.get("viewBox", "0 0 45 45")
    stats = {"paths": 0, "groups": 0, "body": 0, "edge": 0}
    # The body is the tint the piece is *drawn* in — light for the light set, black for the dark one — not always
    # white. Getting this backwards only mislabels the counts, but a count nobody can trust guards nothing.
    body_token = TOKENS[side]["ffffff" if side == "white" else "000000"]

    def emit(element: ET.Element, inherited: dict[str, str], depth: int) -> list[str]:
        props = dict(inherited)
        for key in INHERITED:
            if key in element.attrib:
                props[key] = element.attrib[key]
        for key, value in parse_style(element).items():
            if key in INHERITED:
                props[key] = value

        group_attrs = transform_to_group(element.attrib.get("transform", ""))
        pad = indent * depth
        lines: list[str] = []
        child_indent = pad
        if group_attrs:
            stats["groups"] += 1
            attributes = " ".join(f'android:{key}="{value}"' for key, value in group_attrs.items())
            lines.append(f"{pad}<group {attributes}>")
            child_indent = indent * (depth + 1)

        for child in element:
            tag = child.tag.replace(SVG_NS, "")
            if tag in ("g", "svg"):
                lines.extend(emit(child, props, depth + (2 if group_attrs else 1)))
            elif tag == "path":
                lines.extend(emit_path(child, props, child_indent))
        if group_attrs:
            lines.append(f"{pad}</group>")
        return lines

    def emit_path(element: ET.Element, inherited: dict[str, str], pad: str) -> list[str]:
        props = dict(inherited)
        for key in INHERITED:
            if key in element.attrib:
                props[key] = element.attrib[key]
        for key, value in parse_style(element).items():
            if key in INHERITED:
                props[key] = value

        path_data = element.attrib.get("d", "").strip()
        if not path_data:
            raise ValueError(f"{path.name}: a path without data")
        stats["paths"] += 1

        attributes = [f'android:pathData="{path_data}"']
        fill = props.get("fill", "#000000").strip()
        if fill.lower() != "none":
            token = token_for(fill, side)
            attributes.append(f'android:fillColor="{token}"')
            stats["body" if token == body_token else "edge"] += 1
            if props.get("fill-rule", "").strip() == "evenodd":
                attributes.append('android:fillType="evenOdd"')
        stroke = props.get("stroke", "none").strip()
        if stroke.lower() != "none":
            token = token_for(stroke, side)
            attributes.append(f'android:strokeColor="{token}"')
            stats["body" if token == body_token else "edge"] += 1
            attributes.append(f'android:strokeWidth="{format_number(float(props.get("stroke-width", "1")))}"')
            for key, name, allowed in (
                ("stroke-linecap", "strokeLineCap", ("butt", "round", "square")),
                ("stroke-linejoin", "strokeLineJoin", ("miter", "round", "bevel")),
            ):
                value = props.get(key, "").strip()
                if value in allowed:
                    attributes.append(f'android:{name}="{value}"')
            miter = props.get("stroke-miterlimit", "").strip()
            if miter:
                attributes.append(f'android:strokeMiterLimit="{format_number(float(miter))}"')
            dash = props.get("stroke-dasharray", "").strip()
            if dash and dash.lower() != "none":
                raise ValueError(f"{path.name}: stroke-dasharray has no VectorDrawable equivalent ({dash!r})")

        # A path-level transform is rare in the set but supported: wrap it in its own group.
        group_attrs = transform_to_group(element.attrib.get("transform", ""))
        if group_attrs:
            stats["groups"] += 1
            attributes_text = " ".join(f'android:{key}="{value}"' for key, value in group_attrs.items())
            return [
                f"{pad}<group {attributes_text}>",
                f"{pad}    <path {' '.join(attributes)}/>",
                f"{pad}  </group>",
            ]
        return [f"{pad}<path {' '.join(attributes)}/>"]

    lines = emit(root, {}, 1)
    header = (
        '<?xml version="1.0" encoding="utf-8"?>\n'
        "<!-- Colin M.L. Burnett's Staunton set, converted from the upstream SVG. See CHESS-PIECES-NOTICE.md.\n"
        "     Generated by scripts/chess-pieces-to-vectordrawable.py; edit that, not this file. -->\n"
        f'<vector xmlns:android="http://schemas.android.com/apk/res/android"\n'
        f'    android:width="45dp"\n'
        f'    android:height="45dp"\n'
        f'    android:viewportWidth="{view_box.split()[2]}"\n'
        f'    android:viewportHeight="{view_box.split()[3]}">\n'
    )
    return header + "\n".join(lines) + "\n</vector>\n", stats


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", required=True, type=Path, help="directory holding the upstream {l,d}*.svg files")
    parser.add_argument("--drawable", required=True, type=Path, help="the module's res/drawable directory")
    args = parser.parse_args()

    args.drawable.mkdir(parents=True, exist_ok=True)
    total = 0
    for suffix, side in (("l", "white"), ("d", "black")):
        for letter, kind in KINDS.items():
            source = args.source / f"{suffix}{letter}.svg"
            if not source.exists():
                raise SystemExit(f"missing source: {source}")
            xml, stats = convert(source, side)
            name = f"{side}_{kind}"
            if stats["body"] == 0:
                # A piece must be filled: a body of nothing is a conversion bug, and it shows as a square with no
                # piece on it rather than as an error.
                raise SystemExit(f"{source.name}: no body colour; conversion lost the fill")
            if stats["edge"] == 0 and name not in CONTOURLESS:
                raise SystemExit(f"{source.name}: no contour; would differ from the set the website draws")
            target = args.drawable / f"chess_piece_{suffix}{letter}.xml"
            target.write_text(xml)
            total += 1
            print(f"{target.name:24} paths={stats['paths']:2} groups={stats['groups']} body={stats['body']:2} edge={stats['edge']:2}")
    print(f"{total} VectorDrawables written to {args.drawable}")


if __name__ == "__main__":
    main()
