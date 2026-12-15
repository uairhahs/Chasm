"""Make Chasm's built-in font strip from a TrueType font (Saira, OFL).

The strip has rEFInd's layout: 96 equal cells for ASCII 32..=126 plus one
for anything else, white with the glyph in the alpha channel. Each glyph is
drawn against the left edge of its cell, so Chasm can space the text by
each glyph's ink width (see `font_advances` in chasm-core) instead of by
whole cells.

    uv run --no-project --with pillow python -I font.py Saira.ttf font.png
"""

import sys

from PIL import Image, ImageDraw, ImageFont

HEIGHT = 64  # strip height in pixels; chasm scales it to the screen
SIZE = 44  # font size that fits Saira's ascent and descent into HEIGHT


def main(ttf: str, out: str) -> None:
    font = ImageFont.truetype(ttf, SIZE)
    chars = [chr(c) for c in range(32, 127)] + ["?"]
    ascent, _ = font.getmetrics()
    top = (HEIGHT - (ascent + font.getmetrics()[1])) // 2
    boxes = [font.getbbox(c) for c in chars]
    cell = max(b[2] - b[0] for b in boxes) + 2
    strip = Image.new("RGBA", (cell * len(chars), HEIGHT), (255, 255, 255, 0))
    for i, (c, box) in enumerate(zip(chars, boxes)):
        glyph = Image.new("L", (cell, HEIGHT), 0)
        ImageDraw.Draw(glyph).text((-box[0], top), c, font=font, fill=255)
        strip.paste((255, 255, 255, 255), (i * cell, 0), glyph)
    strip.save(out, optimize=True)
    print(f"{out}: {len(chars)} cells of {cell}x{HEIGHT}")


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
