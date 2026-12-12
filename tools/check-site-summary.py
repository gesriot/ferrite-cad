#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Check the book's table of contents against the tracked documentation."""
import sys

from site_book import chapters

try:
    rows = chapters()
except ValueError as error:
    sys.exit(str(error))
print(f'Checked {len(rows)} table-of-contents entries.')
