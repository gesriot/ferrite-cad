#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Build the documentation from the tracked chapters and the repository README."""
import argparse
from collections import Counter
import os
from pathlib import Path
import re
import shutil
import subprocess
from tempfile import TemporaryDirectory
import tomllib
from urllib.parse import quote, unquote, urlsplit, urlunsplit
from xml.etree import ElementTree

from site_markdown import destinations

ROOT = Path(__file__).resolve().parents[1]
DOCS = ROOT / 'docs'
CONFIG = ROOT / 'site/book.toml'
BASE = tomllib.loads(CONFIG.read_text())['output']['html']['site-url']
ORIGIN = 'https://gesriot.github.io'
REPO = 'https://github.com/gesriot/ferrite-cad'
ENTRY = re.compile(r'( *)(?:- )?\[([^\]]+)\]\(([^()]+)\)')


def tracked():
    names = subprocess.check_output(['git', 'ls-files', '-z'], cwd=ROOT)
    return {ROOT / os.fsdecode(p) for p in names.split(b'\0') if p}


def chapters():
    summary = DOCS / 'SUMMARY.md'
    files = tracked()
    expected = {p for p in files if p.is_relative_to(DOCS) and p.suffix == '.md'} - {summary}
    rows = []
    for number, line in enumerate(summary.read_text().splitlines(), 1):
        if not line.strip() or line == '# Summary':
            continue
        match = ENTRY.fullmatch(line)
        if not match:
            raise ValueError(f'{summary.name}:{number}: invalid chapter: {line}')
        indent, title, link = match.groups()
        path = (DOCS / link).resolve()
        if not path.exists():
            raise ValueError(f'{summary.name}:{number}: missing target: {link}')
        if path != ROOT / 'README.md' and path not in expected and not (
            path.is_relative_to(DOCS) and path.is_dir()
        ):
            raise ValueError(f'{summary.name}:{number}: not a documentation chapter: {link}')
        rows.append((indent, title, path))
    counts = Counter(path for _, _, path in rows)
    for path in sorted(expected | {ROOT / 'README.md'} | counts.keys()):
        if counts[path] != 1:
            raise ValueError(f'{path.relative_to(ROOT)} occurs {counts[path]} times in SUMMARY.md')
    return rows


def chapter_path(path):
    if path == ROOT / 'README.md':
        return Path('index.md')
    rel = path.relative_to(ROOT)
    return rel / 'index.md' if path.is_dir() else rel


def chapter_text(path, sha):
    text = path.read_text()
    for start, end in sorted(destinations(text), reverse=True):
        url = urlsplit(text[start:end])
        if url.scheme or url.netloc or not url.path:
            continue
        target = (path.parent / unquote(url.path)).resolve()
        if target == ROOT / 'README.md':
            dest = BASE
        elif target.is_relative_to(DOCS):
            continue  # Keep the documentation hierarchy and let mdBook render the link.
        else:
            route = 'tree' if target.is_dir() else 'blob'
            dest = f'{REPO}/{route}/{sha}/{quote(target.relative_to(ROOT).as_posix())}'
        dest = urlunsplit(urlsplit(dest)._replace(query=url.query, fragment=url.fragment))
        text = text[:start] + dest + text[end:]
    return text


def stage(src, rows, sha):
    contents = ['# Summary', '']
    for indent, title, path in rows:
        target = chapter_path(path)
        contents.append(f'{indent}- [{title}]({target.as_posix()})')
        out = src / target
        out.parent.mkdir(parents=True, exist_ok=True)
        if path.is_file():
            out.write_text(chapter_text(path, sha))
        else:
            links = [f'- [{name}]({child.name})' for _, name, child in rows if child.parent == path]
            out.write_text(f'# {title}\n\n' + '\n'.join(links) + '\n')
    for image in tracked():
        if image.is_relative_to(DOCS / 'images') and image.suffix == '.png':
            target = src / chapter_path(image)
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(image, target)
    (src / 'SUMMARY.md').write_text('\n'.join(contents) + '\n')


def build(output):
    robots = f'User-agent: *\nAllow: /\nSitemap: {ORIGIN}{BASE}sitemap.xml\n'
    if output.exists() and any(output.iterdir()):
        marker = output / 'robots.txt'
        if not marker.is_file() or marker.read_text() != robots:
            raise SystemExit('Choose an empty directory or a previous documentation build.')
    rows = chapters()
    sha = subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=ROOT, text=True).strip()
    readme = (ROOT / 'README.md').read_text()
    description = ' '.join(readme.split('\n\n', 2)[1].split()).replace('`', '')
    env = dict(os.environ, MDBOOK_BOOK__DESCRIPTION=description)
    with TemporaryDirectory() as tmp:
        book = Path(tmp)
        shutil.copyfile(CONFIG, book / 'book.toml')
        stage(book / 'src', rows, sha)
        subprocess.run(['mdbook', 'build', book, '--dest-dir', output], check=True, env=env)
    # Relative fragments on the error page resolve against mdBook's project-wide base.
    error = output / '404.html'
    error.write_text(error.read_text().replace('href="#', 'href="404.html#'))
    sidebar = output / 'toc.html'
    sidebar.write_text(sidebar.read_text().replace('<head>', '<head><title>Contents - FerriteCAD</title>'))
    sitemap = ElementTree.Element('urlset', xmlns='http://www.sitemaps.org/schemas/sitemap/0.9')
    for _, _, path in rows:
        html = chapter_path(path).with_suffix('.html')
        page = html.parent.as_posix() + '/' if html.name == 'index.html' else html.as_posix()
        url = ElementTree.SubElement(sitemap, 'url')
        ElementTree.SubElement(url, 'loc').text = ORIGIN + BASE + quote(page.removeprefix('./'))
    ElementTree.ElementTree(sitemap).write(output / 'sitemap.xml', encoding='utf-8', xml_declaration=True)
    (output / 'robots.txt').write_text(robots)
    # Files a host or search engine expects at the site root, copied byte for byte.
    for extra in sorted((ROOT / 'site/static').iterdir()):
        shutil.copyfile(extra, output / extra.name)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path, help='generated site directory (mdBook replaces its contents)')
    build(parser.parse_args().output.resolve())
