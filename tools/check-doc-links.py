#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Check local Markdown links and docs/ paths in every file git tracks."""
from functools import cache
from html import unescape
from pathlib import Path
import re
import subprocess
import sys
from unicodedata import category
from urllib.parse import unquote, urlsplit

from site_markdown import destinations, prose

ROOT = Path(__file__).resolve().parents[1]
DOC_PATH = re.compile(r'(?<![\w-])docs/(?:[\w.-]+/)*[\w.-]+\.md\b')


@cache
def anchors(path):
    result, previous = set(), ''
    for raw in prose(path.read_text(encoding='utf-8')):
        line = raw.rstrip('\r\n')
        result.update(re.findall(r'<a\s+(?:name|id)=["\']([^"\']+)', line, re.I))
        heading = re.match(r'^ {0,3}#{1,6}[ \t]+(.+?)\s*$', line)
        title = (re.sub(r'\s+#+$', '', heading[1]) if heading else
                 previous if re.fullmatch(r' {0,3}(?:=+|-+)\s*', line) else '')
        previous = line.strip()
        if title:
            title = re.sub(r'\[([^\]]+)\]\([^)]+\)', r'\1', title)
            title = unescape(re.sub(r'<[^>]+>', '', title)).lower()
            base = ''.join(c for c in title if category(c)[0] in 'LMN' or c in ' _-').replace(' ', '-')
            slug, i = base, 0
            while slug in result:
                i += 1
                slug = f'{base}-{i}'
            result.add(slug)
    return result


def check_link(path, target):
    url = urlsplit(re.sub(r'\\([^\w\s])', r'\1', target))
    if url.scheme or url.netloc:
        return
    dest = path if not url.path else (path.parent / unquote(url.path)).resolve()
    if not dest.is_relative_to(ROOT) or not dest.exists():
        return 'missing target'
    if url.fragment and dest.is_dir():
        dest = dest / 'README.md'
    if url.fragment:
        fragment = unquote(url.fragment)
        if dest.is_file() and dest.suffix.lower() == '.md' and fragment in anchors(dest):
            return
        lines = re.fullmatch(r'L([1-9][0-9]*)(?:-L([1-9][0-9]*))?', fragment)
        if lines and dest.is_file():
            with dest.open('rb') as source:
                if int(lines[1]) <= int(lines[2] or lines[1]) <= sum(1 for _ in source):
                    return
        return 'missing anchor'


def tracked():
    # Untracked trees (vendor checkouts, build output) are not the repository's text.
    names = subprocess.run(['git', 'ls-files', '-z'], cwd=ROOT, capture_output=True, check=True)
    return [p for p in sorted(ROOT / n for n in names.stdout.decode().split('\0') if n) if p.is_file()]


def main():
    errors = []
    files = tracked()
    for path in (p for p in files if p.suffix.lower() == '.md'):
        body = path.read_text(encoding='utf-8')
        for start, end in destinations(body):
            target = body[start:end]
            error = check_link(path, target)
            if error:
                line = body.count('\n', 0, start) + 1
                errors.append(f'{path.relative_to(ROOT)}:{line}: {error}: {target}')
    for path in (p for p in files if not p.is_relative_to(ROOT / 'docs')):
        try:
            body = path.read_text(encoding='utf-8')
        except UnicodeDecodeError:
            continue
        for i, line in enumerate(body.splitlines(), 1):
            local = re.sub(r'https?://[^\s)>"\']+', '', line)
            for name in DOC_PATH.findall(local):
                if not (ROOT / name).is_file():
                    errors.append(f'{path.relative_to(ROOT)}:{i}: missing file: {name}')
    if errors:
        sys.exit('\n'.join(errors))


if __name__ == '__main__':
    main()
