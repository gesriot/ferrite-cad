# SPDX-License-Identifier: MIT
"""Install the SDK's compiled icon and version resources in the two staged PEs."""
import ctypes
from pathlib import Path
import re
import struct
import subprocess
import sys
import tempfile


def script(executable, version):
    match = re.fullmatch(r"(\d+)\.(\d+)\.(\d+)(?:[-+][\w.+-]+)?", version)
    if not match or any(int(n) > 65535 for n in match.groups()):
        raise ValueError(f"cannot encode {version!r} as a Windows version")
    numbers = ",".join(match.groups()) + ",0"
    description = {"ferritecad": "FerriteCAD command line",
                   "ferritecad-viewer": "FerriteCAD viewer"}[executable.stem]
    return f'''LANGUAGE 9, 1
1 ICON "FerriteCAD.ico"
1 VERSIONINFO
 FILEVERSION {numbers}
 PRODUCTVERSION {numbers}
 FILEOS 0x40004
 FILETYPE 1
BEGIN
 BLOCK "StringFileInfo"
 BEGIN
  BLOCK "040904B0"
  BEGIN
   VALUE "CompanyName", "FerriteCAD contributors"
   VALUE "FileDescription", "{description}"
   VALUE "FileVersion", "{version}"
   VALUE "InternalName", "{executable.stem}"
   VALUE "OriginalFilename", "{executable.name}"
   VALUE "ProductName", "FerriteCAD"
   VALUE "ProductVersion", "{version}"
  END
 END
 BLOCK "VarFileInfo"
 BEGIN
  VALUE "Translation", 0x0409, 1200
 END
END
'''


def records(data):
    # SDK .res records start on DWORD boundaries. The initial null record
    # and all resources in this script have ordinal types and names.
    offset = 0
    while offset < len(data):
        size, header, tag, kind, marker, number = struct.unpack_from("<II4H", data, offset)
        if header != 32 or tag != 0xffff or marker != 0xffff:
            raise ValueError("expected an ordinal resource")
        language, = struct.unpack_from("<H", data, offset + 22)
        start = offset + header
        if size:
            if kind not in (3, 14, 16) or start + size > len(data):
                raise ValueError("unexpected or truncated resource")
            yield kind, number, language, data[start:start + size]
        offset = (start + size + 3) & ~3


def install(executable, resources):
    dll = ctypes.WinDLL("kernel32", use_last_error=True)
    pointer = ctypes.c_void_p
    begin = dll.BeginUpdateResourceW
    begin.argtypes = [ctypes.c_wchar_p, ctypes.c_int]
    begin.restype = pointer
    update = dll.UpdateResourceW
    update.argtypes = [pointer, pointer, pointer, ctypes.c_ushort, pointer, ctypes.c_uint32]
    end = dll.EndUpdateResourceW
    end.argtypes = [pointer, ctypes.c_int]
    handle = begin(str(executable), False)
    if not handle:
        raise ctypes.WinError(ctypes.get_last_error())
    discard = True
    try:
        for kind, number, language, data in resources:
            if not update(handle, kind, number, language, data, len(data)):
                raise ctypes.WinError(ctypes.get_last_error())
        discard = False
    finally:
        if not end(handle, discard):
            raise ctypes.WinError(ctypes.get_last_error())


if __name__ == "__main__":
    version, ico, *binaries = sys.argv[1:]
    with tempfile.TemporaryDirectory() as directory:
        work = Path(directory)
        (work / "FerriteCAD.ico").write_bytes(Path(ico).read_bytes())
        for binary in map(Path, binaries):
            (work / "app.rc").write_text(script(binary, version), encoding="ascii")
            subprocess.run(["rc.exe", "/nologo", "/fo", "app.res", "app.rc"],
                           cwd=work, check=True)
            install(binary, records((work / "app.res").read_bytes()))
