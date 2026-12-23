# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Draws the chart in the README, once for bright and once for dark pages.

    python tools/chart.py docs/pictures

The numbers and where they come from are in docs/tests.md.
"""

import sys
from pathlib import Path
from xml.sax.saxutils import escape

LINE = Path(__file__).read_text(encoding="utf-8").split("\n", 1)[0].removeprefix("# ")
ROWS = [  # who, about them, squares hit in 60 seconds
    ("Skydive, Fastest", "in ChatGPT’s Pro 500 plan", 322),
    ("Skydive, Default", "in ChatGPT’s Pro and Business Premium plans", 210),
    ("Lightsuit", "with Gemini Decision 2 on Google’s free plan", 92),
    ("ChatGPT Computer Use", "before Skydive", 12),
]
TITLE = "The same test for everyone: squares hit in one minute"
RULES = "One of 256 squares is lit, and it jumps the moment it is hit. A model has to look every time."
SOURCE = (
    "Skydive and ChatGPT: shown by OpenAI on 14 December 2026.",
    "Lightsuit: the middle one of five runs (80 to 104), without a miss, on another computer.",
)
LOOKS = {  # ink, softer ink, hairline, Lightsuit, the others
    "light": ("#1f2328", "#59636e", "#d1d9e0", "#007f9f", "#a8b0bb"),
    "dark": ("#f0f6fc", "#9198a1", "#3d444d", "#0fa3c9", "#5f6772"),
}
LEFT, WIDE, BAR, ROW, TOP = 336, 440, 20, 54, 96


def draw(look: str) -> str:
    ink, soft, hair, ours, theirs = LOOKS[look]
    height = TOP + ROW * len(ROWS) + 62
    out = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 860 {height}" width="860" height="{height}" '
        f'role="img" font-family="\'Segoe UI\', -apple-system, BlinkMacSystemFont, Helvetica, Arial, sans-serif">',
        f"<!-- {LINE} -->",
        f"<title>{escape(TITLE)}</title>",
        f"<desc>{escape('; '.join(f'{who}: {hits}' for who, _, hits in ROWS))}</desc>",
        f'<text x="0" y="24" font-size="19" font-weight="600" fill="{ink}">{escape(TITLE)}</text>',
        f'<text x="0" y="50" font-size="14" fill="{soft}">{escape(RULES)}</text>',
    ]
    for i, (who, about, hits) in enumerate(ROWS):
        middle = TOP + ROW * i + ROW / 2 - 6
        long, end = WIDE * hits / ROWS[0][2], middle + BAR / 2
        us = who == "Lightsuit"
        out += [
            f'<text x="0" y="{middle - 1:.0f}" font-size="15" font-weight="{600 if us else 400}" fill="{ink}">'
            f"{escape(who)}</text>",
            f'<text x="0" y="{middle + 17:.0f}" font-size="12.5" fill="{soft}">{escape(about)}</text>',
            f'<path d="M{LEFT} {end - BAR:.1f}h{long - 4:.1f}a4 4 0 0 1 4 4v{BAR - 8}a4 4 0 0 1 -4 4h{4 - long:.1f}z" '
            f'fill="{ours if us else theirs}"/>',
            f'<text x="{LEFT + long + 10:.1f}" y="{middle + 6:.0f}" font-size="16" font-weight="600" fill="{ink}">'
            f"{hits}</text>",
        ]
    foot = TOP + ROW * len(ROWS)
    out.append(f'<path d="M{LEFT} {TOP - 4}V{foot - 8}" stroke="{hair}"/>')
    for i, line in enumerate(SOURCE):
        out.append(f'<text x="0" y="{foot + 24 + 19 * i}" font-size="12.5" fill="{soft}">{escape(line)}</text>')
    out.append(
        f'<text x="860" y="{foot + 43}" font-size="12.5" font-weight="600" text-anchor="end" fill="{soft}">'
        "Lightsuit, developed by Pedro</text>"
    )
    return "\n".join([*out, "</svg>", ""])


if __name__ == "__main__":
    for look in LOOKS:
        file = Path(sys.argv[1]) / f"grid-{look}.svg"
        file.write_text(draw(look), encoding="utf-8", newline="\n")
        print(file)
