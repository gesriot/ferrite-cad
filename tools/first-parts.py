#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Replay the three First parts chapters and publish their window captures."""
from collections import Counter
import json
import os
import re
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import zlib

ROOT = Path(__file__).resolve().parents[1]
IMAGES = ROOT / 'docs/images'


def chunk(kind, data):
    return struct.pack('>I', len(data)) + kind + data + struct.pack('>I', zlib.crc32(kind + data))


def png(frame):
    name, width, _ = frame.name.rsplit('.', 2)
    width = int(width)
    pixels = frame.read_bytes()
    stride = 4 * width
    height, extra = divmod(len(pixels), stride)
    if not height or extra:
        raise ValueError(f'Incomplete frame {name}')
    # Keep the most frequent colours at full precision. Map rare shades of
    # antialiasing to the closest palette entry, once per distinct colour.
    colours = memoryview(pixels).cast('I')

    def rgb(value):
        return (value >> 16 & 255, value >> 8 & 255, value & 255)

    counts = Counter(colours)
    indices = {value: i for i, (value, _) in enumerate(counts.most_common(256))}
    palette = [rgb(value) for value in indices]
    for value in counts.keys() - indices.keys():
        r, g, b = rgb(value)
        indices[value] = min(range(len(palette)), key=lambda i:
                             (r - palette[i][0])**2 + (g - palette[i][1])**2 + (b - palette[i][2])**2)
    indexed = bytes(map(indices.__getitem__, colours))
    rows = b''.join(b'\0' + indexed[y:y + width] for y in range(0, len(indexed), width))
    header = struct.pack('>2I5B', width, height, 8, 3, 0, 0, 0)
    return (b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', header)
            + chunk(b'PLTE', b''.join(map(bytes, palette)))
            + chunk(b'IDAT', zlib.compress(rows, 9)) + chunk(b'IEND', b''))


def build():
    common = ['--locked', '-j', '6', '--all-features']
    subprocess.run(['cargo', 'build', *common, '-p', 'ferritecad-cli'], check=True)
    output = subprocess.check_output(['cargo', 'test', *common, '-p', 'ferritecad-app',
                                      '--no-run', '--message-format=json-render-diagnostics'], text=True)
    for line in output.splitlines():
        item = json.loads(line)
        if (item.get('executable') and item['target']['name'] == 'ferritecad-viewer'
                and item['profile']['test']):
            return item['executable']
    raise RuntimeError('No viewer test executable')


def main():
    os.chdir(ROOT)
    with tempfile.TemporaryDirectory(prefix='first-parts-evidence-') as folder:
        root = Path(folder)
        os.environ.update(TMPDIR=folder, RUNNER_TEMP=folder, FCAD_FIRST_PARTS=folder,
                          FERRITECAD_REQUIRE_PLANEGCS='1', FERRITECAD_REQUIRE_OCCT='1',
                          FERRITECAD_REQUIRE_GPU='1')
        command = [build(), 'interface_frame::tests::first_parts::', '--nocapture', '--test-threads=1']
        if sys.platform == 'darwin':
            command = [sys.executable, ROOT / 'tools/watch-viewer-memory.py',
                       '--log', root / 'viewer.jsonl', '--', *command]
        result = subprocess.run(command, cwd=ROOT / 'crates/ferritecad-app')
        for log in sorted(root.glob('viewer.*')):
            if log.suffix in ('.stdout', '.stderr') or result.returncode == 125:
                print(log.read_text(), end='')
        if result.returncode:
            sys.exit(result.returncode)
        frames = {p.name.split('.')[0]: png(p) for p in root.glob('*.bgra')}
        expected = {name for page in (ROOT / 'docs/first-parts').glob('*.md')
                    for name in re.findall(r'!\[.*?\]\(\.\./images/([a-z-]+)\.png\)', page.read_text(encoding='utf-8'))}
        if not frames or frames.keys() != expected:
            sys.exit(f'Unexpected image set: {frames.keys() ^ expected}')
        # Include the existing illustrations and application icons once.
        assets = ROOT / 'crates/ferritecad-ui/assets'
        total = sum(map(len, frames.values())) + sum(
            p.stat().st_size for p in IMAGES.glob('*.png') if p.stem not in frames)
        total += sum(p.stat().st_size for p in assets.glob('FerriteCAD.*'))
        if total > 2_000_000:
            sys.exit(f'Repository images exceed 2 MB: {total:,} bytes')
        print(f'Repository images: {total:,} bytes')
        for name, data in sorted(frames.items()):
            print(f'{name}.png {len(data):,} bytes')
            (IMAGES / (name + '.png')).write_bytes(data)


if __name__ == '__main__':
    main()
