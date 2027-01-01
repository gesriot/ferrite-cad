# Expressions and named parameters

A parameter gives a dimension a name that several features can share. For a 10 mm
stock plate with a 2 mm allowance, use `stock - allowance` as its extrusion distance.
Changing either parameter recomputes the distance and its dependent geometry in the
same accepted version.

## In the window

Open **Parameters…** on the **Model** tab. Select a parameter in Model first to
open its fields directly.
Add a length, angle or scalar and enter its expression. The table sorts names
bytewise and shows source text, accepted value and consumer count. Select a
row to see the consumers by object, kind and slot. Rename a parameter here to
rewrite its name references. Lengths and angles use the document units. Scalars have no unit.

To change a feature expression, select the object in Model. Under **Values** enter
the expression for its slot and choose **Apply value**. Use **Apply parameter** for
a parameter expression. You can also change the expression in the operation form. Each accepted edit takes one document Undo
step. The form stays open; closing it discards unsubmitted text.

A failed parameter or an object the rebuild could not build shows the tree's full
status sentence instead of a number. This also applies to slot values on a geometry
failure. The saved expression remains editable. A refused edit retains the typed
text and reports the reason. Independent objects can still build.

## Part sizes

For a family of plates, add a length parameter such as `depth` and use it as
the extrusion distance. In **Parameters…**, choose **Create sizes from
parameters**. Use **Copy** to add a row and **Add column** to include a
feature's enabled state. Blank cells inherit the input captured when the
column was added. Select a row to make it active.

Tab and Shift+Tab select the next and previous cells. Typing replaces a
selection. While editing text, Left and Right move the caret until it
reaches the edge. Choose **Apply sizes** before checking or saving.

1. Choose **Save CSV…**. Tick **Semicolon** for decimal commas. Edit the
   [spreadsheet](cli.md#part-sizes) and save it as UTF-8 CSV. Exported
   files start with a UTF-8 byte order mark (BOM) so spreadsheets can
   detect the encoding. Loading accepts UTF-8 with or without the mark.
2. Choose **Load CSV…**, review new, removed and changed rows and select the
   active size. **Apply CSV**
   replaces the table in one edit. **Check all** shows the volume and bounds
   of each size. Hover over a failed check to read the reason.
3. Choose **Export sizes…**, a format, rows and a folder. **Review files**
   shows every filename before writing. Confirm replacement once for the
   listed files. Cancel keeps completed files. A failed size appears in the
   final report and the other rows continue. Choose **Show folder** to see
   the results.

**Remove table** keeps the active inputs, including feature switches. Undo
restores the table in one step. Removing just a column restores its original input.

## Grammar and units

| Input | Interpretation |
| --- | --- |
| `10`, `-2.5`, `3e-2` alone | A literal in the document unit in a window field, or the base unit in stored expression text. |
| `10 mm`, `2 in`, `90 deg` | Length units are mm, cm, m, in and ft. Angular units are rad and deg. Units are case-sensitive. |
| `stock + 5 mm`, `2 * stock` | Inside a compound expression a bare number is scalar. Addition and subtraction require matching dimensions. |
| `stock * stock / 1 mm` | Multiplication adds dimension exponents and division subtracts them. The final dimension must match the slot. |

Use parentheses to group terms. Unary minus binds first, then multiplication and
division, then addition and subtraction. Binary operators at the same precedence
associate left to right. Decimal literals can have a decimal point and exponent.
Identifiers start with an ASCII letter or underscore and continue with letters,
digits or underscores. Names are unique and case-sensitive; unit names are reserved.
Functions, powers, division by zero and non-finite results are refused.

## CLI and refusals

Use `inspect --json` to find parameter IDs, the version and expression slots. Submit
a [versioned edit](edit-transactions.md) with a text expression or a numeric value
and unit. For example:

```json
{"request_version":1,"changes":[
  {"kind":"add_parameter","object":"<new UUID>","name":"stock","dimension":"length","expression":"10 mm"},
  {"kind":"set_expression","object":"<Extrude UUID>","slot":{"kind":"extrude_distance"},"expression":"stock - 2 mm"}
]}
```

For a [variable fillet](fillets-and-chamfers.md#variable-radius), `fillet_radius`
sets the length at the named start vertex and `fillet_end_radius` sets the
length at the opposite end. A constant fillet has only `fillet_radius`.

For a [Helix](helix.md), set `slot.kind` to `helix_pitch` for a length or to
`helix_turns` for a positive scalar up to 100. A fractional turn is valid.

Use `set_parameter` to update the source and `rename_parameter` to rename the
identifier. A rename changes only matching tokens. `remove_object` refuses if a
retained object still depends on the parameter. A slot edit supplies either a text
expression or a numeric value and unit. A numeric edit refuses to overwrite a formula.

The document checks syntax, references, dependency rows and cycles. Syntax positions
are one-based byte offsets. The rebuild evaluates in dependency order, checks dimensions
and compares computed and stored values. A directly dependent parameter or feature
identifies the failed parameter in its own failure. Equivalent spelling can reuse the
same geometry because the value enters its cache key. See [expressions and parameters](decisions/0009-expressions-and-parameters.md).

## Executable CLI recipe

Set `FERRITECAD` to the CLI. This example drives the height of a sample plate, renames a
parameter, and checks that a refused edit leaves both source and destination intact.

```python
# EXPRESSIONS_RECIPE
import json
import os
from pathlib import Path
import subprocess
import tempfile
import uuid

cli = os.environ["FERRITECAD"]
root = Path(tempfile.mkdtemp(prefix="expressions-"))
original = root / "plate.fcad"


def call(*args):
    return subprocess.run([cli, *map(str, args)], capture_output=True, text=True)


def inspect(path):
    result = call("inspect", path, "--json")
    assert result.returncode == 0, result.stderr
    return json.loads(result.stdout)["result"]


def edit(path, filename, changes):
    request = root / "request.json"
    request.write_text(json.dumps({"request_version": 1, "changes": changes}), encoding="utf-8")
    return call("edit", path, "--request", request, "--expect-version",
                inspect(path)["content_version"], "-o", root / filename, "--json")


def identity():
    # A document object uses a UUIDv7.
    import time
    data = bytearray(int(time.time() * 1000).to_bytes(6, "big") + os.urandom(10))
    data[6] = (data[6] & 15) | 112
    data[8] = (data[8] & 63) | 128
    return str(uuid.UUID(bytes=bytes(data)))


assert call("create", original, "--sample").returncode == 0
feature = inspect(original)["features"][0]["feature_id"]
height, offset = identity(), identity()
first = root / "driven.fcad"
create = edit(original, first.name, [
    {"kind": "add_parameter", "object": height, "name": "h", "dimension": "length",
     "expression": "1 cm"},
    {"kind": "add_parameter", "object": offset, "name": "allowance", "dimension": "length",
     "expression": "h / 5"},
    {"kind": "set_expression", "object": feature, "slot": {"kind": "extrude_distance"},
     "expression": "h - allowance"},
])
if create.returncode:
    error = json.loads(create.stdout)["error"]
    assert error["kind"] == "unsupported" and "Open CASCADE" in error["message"], error
    assert not first.exists()
    print("EXPRESSIONS_STUB edit reports unavailable geometry")
    raise SystemExit(0)
assert inspect(first)["expression_slots"][0]["expression"]["value"] == 8
final = root / "renamed.fcad"
changed = edit(first, final.name, [
    {"kind": "set_parameter", "object": height, "expression": "25 mm"},
    {"kind": "rename_parameter", "object": height, "name": "stock"},
])
assert changed.returncode == 0, changed.stderr
facts = inspect(final)
assert facts["expression_slots"][0]["expression"] == {"source": "stock - allowance", "value": 20}
stock = next(p for p in facts["parameters"] if p["name"] == "stock")
assert stock["value"] == 25 and set(stock["dependents"]) == {feature, offset}
assert "stock = 25 mm" in call("inspect", final).stdout
for change, words in [
    ({"kind": "remove_object", "object": height}, [feature, offset]),
    ({"kind": "set_parameter", "object": height, "expression": "allowance"},
     ["cycle", "stock", "allowance"]),
]:
    before = final.read_bytes()
    rejected = edit(final, "refused.fcad", [change])
    assert rejected.returncode == 2, rejected.stdout
    error = json.loads(rejected.stdout)["error"]
    assert error["kind"] == "input" and all(w in error["message"] for w in words), error
    assert final.read_bytes() == before and not (root / "refused.fcad").exists()
mode = "SOLVER" if os.environ.get("FCAD_EXPECT_SOLVER") == "1" else "NO_SOLVER"
print("EXPRESSIONS_" + mode + " values, dependencies, rename and atomic refusals")
```
