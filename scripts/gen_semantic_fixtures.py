#!/usr/bin/env python3
"""Generate synthetic `.logic` fixtures for the semantic-parser tests.

These streams are hand-built to the Java serialization grammar subset the
parser implements (see docs/FORMAT.md). They are **parser-level fixtures**:
field sets are plausible subsets of the real model classes, so they are not
loadable by the simulator itself — use the real files under `assets/` for
that. What they exercise is exactly what real saved files rarely contain:
duplicate identity labels, a label nested inside a Circuit, a shared
string reference, a TC_LONGSTRING label, a null label text, and no label.

Handle allocation mirrors the JDK encoder order (classdesc handle right
after the serialVersionUID, object/array handle after its descriptor,
string handles at their tokens) so references resolve identically.

Run: python3 scripts/gen_semantic_fixtures.py
Output: crates/logic-patcher-core/tests/fixtures/*.logic
"""

import struct
from pathlib import Path

BASE = 0x7E0000
GEF = "org.eclipse.gef.examples.logicdesigner.model."

CLASSES = {
    GEF + "LogicElement": dict(svuid=1, flags=0x02, fields=[], sup=None),
    GEF + "LogicSubpart": dict(
        svuid=1,
        flags=0x02,
        fields=[("L", "id", "Ljava/lang/String;"), ("Z", "selectable", None)],
        sup=GEF + "LogicElement",
    ),
    GEF + "LogicDiagram": dict(
        svuid=1,
        flags=0x02,
        fields=[("L", "children", "Ljava/util/List;"), ("[", "bits", "[B")],
        sup=GEF + "LogicSubpart",
    ),
    GEF + "Circuit": dict(
        svuid=1,
        flags=0x02,
        fields=[("L", "pin_config", "Ljava/lang/String;")],
        sup=GEF + "LogicDiagram",
    ),
    GEF + "LogicLabelId": dict(
        svuid=1,
        flags=0x02,
        fields=[("L", "color", "Ljava/lang/Object;"), ("L", "text", "Ljava/lang/String;")],
        sup=GEF + "LogicSubpart",
    ),
    GEF + "LogicLabel": dict(
        svuid=1,
        flags=0x02,
        fields=[("L", "color", "Ljava/lang/Object;"), ("L", "text", "Ljava/lang/String;")],
        sup=GEF + "LogicSubpart",
    ),
    "java.util.ArrayList": dict(
        svuid=1, flags=0x0B, fields=[("I", "size", None)], sup=None
    ),
    "[B": dict(svuid=1, flags=0x02, fields=[], sup=None),
}


def hierarchy(cls):
    chain = []
    while cls:
        chain.append(cls)
        cls = CLASSES[cls]["sup"]
    return list(reversed(chain))


def mutf8(s):
    data = s.encode("utf-16-be", "surrogatepass")
    out = bytearray()
    for i in range(0, len(data), 2):
        u = struct.unpack(">H", data[i : i + 2])[0]
        if u == 0:
            out += b"\xc0\x80"
        elif u < 0x80:
            out.append(u)
        elif u < 0x800:
            out += bytes([0xC0 | (u >> 6), 0x80 | (u & 0x3F)])
        else:
            out += bytes([0xE0 | (u >> 12), 0x80 | ((u >> 6) & 0x3F), 0x80 | (u & 0x3F)])
    return bytes(out)


class W:
    def __init__(self):
        self.buf = bytearray(b"\xac\xed\x00\x05")
        self.next = BASE
        self.desc_cache = {}
        self.type_cache = {}

    def alloc(self):
        h = self.next
        self.next += 1
        return h

    def utf(self, s):
        p = mutf8(s)
        self.buf += struct.pack(">H", len(p)) + p

    def string_token(self, s):
        p = mutf8(s)
        self.buf += b"\x74" + struct.pack(">H", len(p)) + p
        return self.alloc()

    def longstring_token(self, payload):
        self.buf += b"\x7c" + struct.pack(">Q", len(payload)) + payload
        return self.alloc()

    def ref_token(self, h):
        self.buf += b"\x71" + struct.pack(">I", h)

    def type_string(self, ts):
        if ts in self.type_cache:
            self.ref_token(self.type_cache[ts])
        else:
            self.type_cache[ts] = self.string_token(ts)

    def classdesc(self, name):
        if name in self.desc_cache:
            self.ref_token(self.desc_cache[name])
            return
        info = CLASSES[name]
        self.buf += b"\x72"
        self.utf(name)
        self.buf += struct.pack(">q", info["svuid"])
        self.desc_cache[name] = self.alloc()
        self.buf.append(info["flags"])
        self.buf += struct.pack(">H", len(info["fields"]))
        for code, fname, ts in info["fields"]:
            self.buf += code.encode("ascii")
            self.utf(fname)
            if ts is not None:
                self.type_string(ts)
        self.buf += b"\x78"
        if info["sup"] is None:
            self.buf += b"\x70"
        else:
            self.classdesc(info["sup"])

    def object(self, class_name, data_fn):
        self.buf += b"\x73"
        self.classdesc(class_name)
        self.alloc()
        data_fn(self)

    def default_data(self, class_name, values):
        for cls in hierarchy(class_name):
            for code, fname, ts in CLASSES[cls]["fields"]:
                v = values[(cls, fname)]
                if ts is None:
                    self.buf += v  # raw primitive bytes
                else:
                    v(self)

    def arraylist(self, elements):
        def data(w):
            w.buf += b"\x77\x04" + struct.pack(">i", len(elements))
            for el in elements:
                el(w)
            w.buf += b"\x70\x78"

        self.object("java.util.ArrayList", data)

    def byte_array(self, b):
        self.buf += b"\x75"
        self.classdesc("[B")
        self.alloc()
        self.buf += struct.pack(">i", len(b)) + b


def null(w):
    w.buf += b"\x70"


def S(s):
    return lambda w: w.string_token(s)


def _subpart_values(id_text, selectable):
    return {
        (GEF + "LogicSubpart", "id"): S(id_text),
        (GEF + "LogicSubpart", "selectable"): selectable,
    }


def label(text_writer):
    def mk(w):
        vals = _subpart_values("id-label", b"\x00")
        vals[(GEF + "LogicLabelId", "color")] = null
        vals[(GEF + "LogicLabelId", "text")] = text_writer
        w.object(
            GEF + "LogicLabelId",
            lambda ww: ww.default_data(GEF + "LogicLabelId", vals),
        )

    return mk


def plain_label(text):
    def mk(w):
        vals = _subpart_values("id-plain", b"\x01")
        vals[(GEF + "LogicLabel", "color")] = null
        vals[(GEF + "LogicLabel", "text")] = S(text)
        w.object(
            GEF + "LogicLabel", lambda ww: ww.default_data(GEF + "LogicLabel", vals)
        )

    return mk


def diagram(children, cls=GEF + "LogicDiagram", extra=None):
    def mk(w):
        vals = _subpart_values("root", b"\x01")
        vals[(GEF + "LogicDiagram", "children")] = lambda ww: ww.arraylist(children)
        vals[(GEF + "LogicDiagram", "bits")] = lambda ww: ww.byte_array(b"\x01\x02")
        if extra:
            vals.update(extra)
        w.object(cls, lambda ww: ww.default_data(cls, vals))

    return mk


def circuit(children):
    return diagram(
        children,
        cls=GEF + "Circuit",
        extra={(GEF + "Circuit", "pin_config"): S("pins")},
    )


def build(root_writer):
    w = W()
    root_writer(w)
    return bytes(w.buf)


def main():
    out_dir = (
        Path(__file__).resolve().parent.parent
        / "crates"
        / "logic-patcher-core"
        / "tests"
        / "fixtures"
    )
    out_dir.mkdir(parents=True, exist_ok=True)

    shared_handle = []

    def shared_first(w):
        shared_handle.append(w.string_token("Shared Name SH1"))

    def shared_second(w):
        w.ref_token(shared_handle[0])

    fixtures = {
        "two_labels": diagram(
            [label(S("Old Name OLD1")), label(S("Old Name OLD1"))]
        ),
        "nested_label": diagram(
            [
                circuit([label(S("Nested Label NEST1"))]),
                label(S("Top Name TOP1")),
            ]
        ),
        "shared_string": diagram([label(shared_first), label(shared_second)]),
        "longstring_label": diagram(
            [label(lambda w: w.longstring_token(b"x" * 70000))]
        ),
        "null_label": diagram([label(null)]),
        "empty_label": diagram([label(S(""))]),
        "unicode_label": diagram([label(S("José 😀 OLD1"))]),
        "no_label": diagram([plain_label("just a label"), plain_label("another")]),
    }

    for name, writer in fixtures.items():
        data = build(writer)
        path = out_dir / f"{name}.logic"
        path.write_bytes(data)
        print(f"{path.name}: {len(data)} bytes")


if __name__ == "__main__":
    main()
