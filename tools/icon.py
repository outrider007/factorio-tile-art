#!/usr/bin/env python3
"""Draws the icon of the page: a ship of concrete tiles. Needs Chrome for the PNG files."""
import os
from browser import Page

SHIP = """
......##......
......##......
.....####.....
.....#oo#.....
.....#oo#.....
.....####.....
#....####....#
#...######...#
##.########.##
##############
.############.
...###..###...
...yy....yy...
...y......y...
"""
COLORS = {'#': ('#a9a79f', '#9d9b93'), 'o': ('#3a3f45', '#3a3f45'), 'y': ('#f0c02c', '#f0c02c')}
rows = SHIP.split()
cells = ''.join(f'<rect x="{x * 32 + 34}" y="{y * 32 + 34}" width="28" height="28" fill="{COLORS[c][(x + y) % 2]}"/>'
                for y, row in enumerate(rows) for x, c in enumerate(row) if c != '.')
svg = f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512"><rect width="512" height="512" fill="#4b4a2d"/>{cells}</svg>\n'
out = os.path.join(os.path.dirname(os.path.abspath(__file__)), '../crates/web/public/')
with open(out + 'icon.svg', 'w') as f:
    f.write(svg)
for size in (192, 512):
    p = Page(size, size)
    p.js(f"document.body.style.margin=0;document.body.innerHTML={svg!r};document.querySelector('svg').style.cssText='display:block;width:100vw;height:100vh'")
    p.shot(f'{out}icon-{size}.png')
    p.close()
