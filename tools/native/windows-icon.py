# SPDX-License-Identifier: MIT
"""Add the viewer's icon group to the staged PE with the Windows resource API."""
import ctypes
from pathlib import Path
import struct
import sys


def resources(ico):
    reserved, kind, count = struct.unpack_from("<HHH", ico)
    if reserved or kind != 1 or not count:
        raise ValueError("invalid application icon")
    group = ico[:6]
    for index in range(count):
        entry = 6 + 16 * index
        size, offset = struct.unpack_from("<II", ico, entry + 8)
        image = ico[offset:offset + size]
        if len(image) != size or not image.startswith(b"\x89PNG\r\n\x1a\n"):
            raise ValueError("missing PNG in icon")
        # A group uses resource IDs in place of the ICO file offsets.
        group += ico[entry:entry + 12] + struct.pack("<H", index + 1)
        yield 3, index + 1, image  # RT_ICON
    yield 14, 1, group  # RT_GROUP_ICON


def install(executable, ico):
    dll = ctypes.WinDLL("kernel32", use_last_error=True)
    pointer = ctypes.c_void_p
    begin = dll.BeginUpdateResourceW
    begin.argtypes = [ctypes.c_wchar_p, ctypes.c_int]
    begin.restype = pointer
    update = dll.UpdateResourceW
    update.argtypes = [pointer, pointer, pointer, ctypes.c_ushort, pointer, ctypes.c_uint32]
    end = dll.EndUpdateResourceW
    end.argtypes = [pointer, ctypes.c_int]
    handle = begin(executable, False)
    if not handle:
        raise ctypes.WinError(ctypes.get_last_error())
    discard = True
    try:
        for kind, number, data in resources(ico):
            if not update(handle, kind, number, 0, data, len(data)):
                raise ctypes.WinError(ctypes.get_last_error())
        discard = False
    finally:
        if not end(handle, discard):
            raise ctypes.WinError(ctypes.get_last_error())


if __name__ == "__main__":
    install(sys.argv[1], Path(sys.argv[2]).read_bytes())
