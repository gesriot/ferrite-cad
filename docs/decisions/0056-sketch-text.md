<!-- SPDX-License-Identifier: MIT -->
# 56. Portable sketch text

**Status** proposed.

## Decision

Store one `text` geometry per inscription. It owns a UTF-8 string, the face
name, collection index and BLAKE3 digest, a first-line baseline anchor,
height and rotation expressions, horizontal alignment, added spacing in
millimetres, cap height, line advance and the directed outline and advance
of each glyph occurrence. A blank advances the pen. A newline starts another
baseline. Height scales the font's cap height, with the em as the fallback
when the font provides no cap height. Positive rotation is counterclockwise
in the right-handed sketch frame, including on the bottom face.

Store unhinted outlines in font coordinates. Preserve straight segments,
elevate quadratic Béziers to cubics exactly, and retain cubic controls.
Split intersections by Bézier subdivision. Keep a piece when one side has
zero winding and the other has nonzero winding. This removes internal seams
and keeps counters open. Ordinary sketch nesting then handles islands and
other curves. DXF flattens those same boundaries at the spline tolerance.

Only the anchor has a point selector (`at`). A side derives its name from
the text curve, the occurrence ID and the local segment and split indices.
On an edit the common prefix and suffix keep their IDs. Replacing a glyph
can change the topology of joined neighbours at a shared intersection.

## Why outlines

Rebuild, placement changes, dimensional edits and export work offline from
the saved document. A font subset adds a second font writer and usually
lacks the very characters needed for an edit. A built-in-only design would
exclude system fonts. The cost of outlines is additional space per glyph.
Limit an inscription to 1,024 characters and 16,384 input spans. Layout uses
the default face, one mapped glyph per Unicode scalar in input order.
This version does not perform script shaping or bidirectional layout.

A string edit requires the original face or an explicit replacement.
A missing character, invalid file or unexpected digest refuses the edit.
Opening a document never reads a path from it. The built-in face uses the
unchanged Ubuntu Light bytes from epaint_default_fonts 0.36.1. Both products
carry these bytes. The inventory records both origins and groups binary
membership by digest. No existing geometry encoding or schema changes.
Older readers reject the unknown geometry kind.

## CLI

Use this geometry in an `add_curve` or `add_sketch` transaction. Supply a
new curve ID and set `construction` to false for a profile.

```json
{
  "kind": "text",
  "string": "Кухня\n№ 8",
  "at": {"x": {"value": 1, "unit": "in"}, "y": {"value": 8, "unit": "mm"}},
  "height": "5 mm",
  "angle": "15 deg",
  "align": "center",
  "spacing": {"value": 0.2, "unit": "mm"}
}
```

Optional `font` is a local TTF, OTF or collection path. `index` defaults
to zero. Omit the file on creation for Ubuntu Light. Alignment accepts
`left`, `center` and `right`. Use `set_curve_geometry` with the existing
ID to change the inscription. Supply `change_font: true` to replace the
face intentionally, omitting the path to switch to Ubuntu Light. For a
parameter edit use `set_expression` with a `text_height` or `text_angle`
slot and its `curve` ID. Inspect the result with `inspect --json` under
`sketches[].curves[].geometry`. Extrude with an empty region list to use
the entire inscription.
