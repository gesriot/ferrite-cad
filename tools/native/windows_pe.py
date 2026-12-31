# SPDX-License-Identifier: MIT
"""Read the x64 PE data directories of packaged files without loading them."""
from pathlib import Path
import struct
import sys


class Image:
    def __init__(self, path):
        self.path = path
        self.data = path.read_bytes()
        pe, = self.unpack("I", 60)
        magic, machine, count, optional_size = self.unpack("4sHH12xH", pe)
        optional = pe + 24
        if (magic, machine) != (b"PE\0\0", 0x8664) or self.unpack("H", optional) != (0x20b,):
            raise ValueError(f"{path}: expected an x64 PE32+ image")
        self.directories = optional + 112
        self.sections = [self.unpack("III", optional + optional_size + i * 40 + 12)
                         for i in range(count)]

    def unpack(self, fmt, offset):
        return struct.unpack_from("<" + fmt, self.data, offset)

    def offset(self, rva):
        for base, size, raw in self.sections:
            if base <= rva < base + size:
                return raw + rva - base
        raise ValueError(f"{self.path}: unmapped address {rva:#x}")

    def directory(self, index):
        return self.unpack("II", self.directories + 8 * index)

    def imports(self):
        # IMAGE_IMPORT_DESCRIPTOR and ImgDelayDescr store the name RVA
        # in different fields. Both tables end with a null descriptor.
        for index, fields, name in ((1, 5, 3), (13, 8, 1)):
            rva, size = self.directory(index)
            if not rva and not size:
                continue
            table = self.offset(rva)
            for pos in range(table, table + size - fields * 4 + 1, fields * 4):
                entry = self.unpack(f"{fields}I", pos)
                if not any(entry):
                    break
                if index == 13 and entry[0] != 1:
                    raise ValueError(f"{self.path}: unsupported delay import")
                start = self.offset(entry[name])
                yield self.data[start:self.data.index(0, start)].decode("ascii").lower()
            else:
                raise ValueError(f"{self.path}: unterminated import directory")

    def resource(self, kind, number):
        base = self.offset(self.directory(2)[0])
        table = base
        # Numeric type, numeric identifier, then the single language we ship.
        for key in (kind, number, None):
            names, count = self.unpack("HH", table + 12)
            entries = [self.unpack("II", table + 16 + 8 * i)
                       for i in range(names, names + count)]
            matches = [value for name, value in entries if key is None or name == key]
            if len(matches) != 1 or bool(matches[0] >> 31) != (key is not None):
                raise ValueError(f"{self.path}: missing or ambiguous resource {kind}/{number}")
            table = base + (matches[0] & 0x7fffffff)
        rva, size = self.unpack("II", table)
        start = self.offset(rva)
        return self.data[start:start + size]


def check_resources(image, version):
    group = image.resource(14, 1)  # RT_GROUP_ICON
    reserved, kind, count = struct.unpack_from("<HHH", group)
    if reserved or kind != 1 or len(group) != 6 + count * 14:
        raise ValueError(f"{image.path}: invalid icon group")
    sizes = set()
    for i in range(count):
        width, height, size, number = struct.unpack_from("<BB6xIH", group, 6 + 14 * i)
        png = image.resource(3, number)  # RT_ICON
        dimensions = (width or 256, height or 256)
        if (len(png) != size or not png.startswith(b"\x89PNG\r\n\x1a\n")
                or struct.unpack_from(">II", png, 16) != dimensions or width != height):
            raise ValueError(f"{image.path}: bad icon image {number}")
        sizes.add(dimensions[0])
    if not {16, 24, 32, 48, 64, 128, 256} <= sizes:
        raise ValueError(f"{image.path}: incomplete icon sizes {sorted(sizes)}")

    # VS_FIXEDFILEINFO follows the aligned VS_VERSION_INFO key.
    info = image.resource(16, 1)
    signature, _, file_ms, file_ls, product_ms, product_ls = struct.unpack_from("<6I", info, 40)
    major, minor, patch = map(int, version.split("-")[0].split("+")[0].split("."))
    wanted = (major << 16 | minor, patch << 16)
    if (signature != 0xfeef04bd or (file_ms, file_ls) != wanted
            or (product_ms, product_ls) != wanted):
        raise ValueError(f"{image.path}: wrong file or product version, expected {version}")
    for key, expected in (("FileVersion", version), ("ProductVersion", version),
                          ("ProductName", "FerriteCAD"), ("OriginalFilename", image.path.name)):
        prefix = (key + "\0").encode("utf-16le")
        start = info.index(prefix) + len(prefix)
        if not info.startswith((expected + "\0").encode("utf-16le"), (start + 3) & ~3):
            raise ValueError(f"{image.path}: incorrect {key}")
    print(f"{image.path.name}: file and product {version}, icons {sorted(sizes)}")


def check_imports(directory):
    # A runner has more installed than a new Windows does, so nothing here
    # asks the machine. Both the package and the list answer for a name.
    listed = (Path(__file__).parent / "windows-system.txt").read_text(encoding="ascii")
    system = {line for line in listed.splitlines() if line and not line.startswith("#")}
    images = [p for p in sorted(directory.iterdir()) if p.suffix.lower() in (".exe", ".dll")]
    if not images:
        raise ValueError(f"{directory}: no programs or libraries")
    packaged = {p.name.lower() for p in images}
    missing = [f"{p.name} needs {name}" for p in images for name in sorted(set(Image(p).imports()))
               if name not in packaged and name not in system]
    if missing:
        raise ValueError("neither the package nor a new Windows 11 has: " + "; ".join(missing))
    print(f"{len(images)} images import only packaged and Windows libraries")


if __name__ == "__main__":
    for binary in sys.argv[2:]:
        check_resources(Image(Path(binary)), sys.argv[1])
    check_imports(Path(sys.argv[2]).parent)
