#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Verify the files and fragment identifiers reached by the published HTML."""
from argparse import ArgumentParser
from html.parser import HTMLParser
from functools import cache
from pathlib import Path
import sys
from urllib.parse import unquote, urljoin, urlsplit
from xml.etree import ElementTree

from site_book import BASE, ORIGIN


class Page(HTMLParser):
    def __init__(self, file):
        super().__init__()
        self.base = ''
        self.ids = set()
        self.links = []
        self.feed(file.read_text())
        self.close()

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        if 'id' in attrs:
            self.ids.add(attrs['id'])
        if tag == 'base':
            self.base = attrs.get('href', '')
            return
        for key in ('href', 'src', 'poster'):
            if key in attrs:
                self.links.append((self.getpos()[0], tag, attrs[key]))


@cache
def svg_ids(path):
    return {node.get('id') for node in ElementTree.parse(path).iter() if node.get('id')}


def check(site):
    pages = {p: Page(p) for p in site.rglob('*.html')}
    errors = []
    for file, page in pages.items():
        path = file.relative_to(site)
        base = urljoin(ORIGIN + BASE + path.as_posix(), page.base)
        for line, tag, link in page.links:
            url = urlsplit(urljoin(base, link))
            if url.scheme == 'data':
                continue
            if url.netloc != urlsplit(ORIGIN).netloc or url.scheme != 'https':
                if tag != 'a':
                    errors.append(f'{path}:{line}: external resource: {link}')
                elif unquote(url.path).lower().endswith('.md') and not (
                    url.hostname == 'github.com' and '/blob/' in url.path
                ):
                    errors.append(f'{path}:{line}: Markdown link in HTML: {link}')
                continue
            name = unquote(url.path)
            error = None
            if not name.startswith(BASE):
                error = 'outside the published site'
            else:
                target = (site / name.removeprefix(BASE)).resolve()
                if target.is_dir():
                    target = target / 'index.html'
                if target.suffix.lower() == '.md':
                    error = 'Markdown link in HTML'
                elif not target.is_relative_to(site) or not target.is_file():
                    error = 'missing file'
                elif url.fragment:
                    ids = pages[target].ids if target in pages else (
                        svg_ids(target) if target.suffix.lower() == '.svg' else set()
                    )
                    if unquote(url.fragment) not in ids:
                        error = 'missing anchor'
            if error:
                errors.append(f'{path}:{line}: {error}: {link}')
    if not (site / 'index.html').is_file():
        errors.append('missing home page')
    if errors:
        sys.exit('\n'.join(errors))
    print(f'Checked {len(pages)} HTML files and {sum(len(p.links) for p in pages.values())} links.')


if __name__ == '__main__':
    parser = ArgumentParser(description=__doc__)
    parser.add_argument('site', type=Path)
    check(parser.parse_args().site.resolve())
