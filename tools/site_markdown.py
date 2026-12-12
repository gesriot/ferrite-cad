# SPDX-License-Identifier: MIT
"""Find repository Markdown destinations without changing offsets inside examples."""
import re

DEST = r'(?:<([^>\n]+)>|((?:\\.|[^\s()<>]|\([^()\n]*\))+))'
LINK = re.compile(r'(?<!\\)\[(?:\\.|[^\[\]]|\[[^\]]*\])*\]\(\s*' + DEST)
DEFINITION = re.compile(r'^ {0,3}\[[^\]\n]+\]:\s*' + DEST, re.M)
FENCE = re.compile(r'^ {0,3}(`{3,}|~{3,})')


def prose(text):
    fence = ''
    for line in text.splitlines(keepends=True):
        mark = FENCE.match(line)
        if fence:
            if mark and mark[1].startswith(fence) and not line[mark.end():].strip():
                fence = ''
            yield mask(line)
        elif mark:
            fence = mark[1]
            yield mask(line)
        else:
            yield line


def mask(text):
    return re.sub(r'[^\n\r]', ' ', text)


def destinations(text):
    body = ''.join(prose(text))
    body = re.sub(r'<!--.*?-->|(`+).*?\1', lambda m: mask(m[0]), body, flags=re.S)
    for pattern in (LINK, DEFINITION):
        for match in pattern.finditer(body):
            yield match.span(1 if match[1] is not None else 2)
