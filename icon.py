"""Draw the program's icon: the shield and weapons of the game's logo without its letters.

Usage: icon.py LOGO OUT  -- writes OUT.png and OUT.ico
"""
import sys
import numpy as np
from PIL import Image, ImageFilter

CX, CY, R, RIM = 202, 178, 117, 9  # of the shield in the logo
TOP, BOTTOM = 113, 238  # the letters are between these rows
GROWN = 1.22  # the shield, for small sizes


def planks(logo):
    """The shield's wood; under the letters each column goes on as it is above and below them."""
    out = logo.copy()
    y = np.arange(TOP, BOTTOM)
    t = ((y - TOP) / (BOTTOM - TOP))[:, None]
    for x in range(CX - R, CX + R):
        # By the sides there is no clean wood in the column itself
        dx = x - CX
        near = CX + int(np.sign(dx)) * min(abs(dx), 2 * 80 - abs(dx))
        high = int((max((R - RIM - 3) ** 2 - (near - CX) ** 2, 0)) ** .5)
        above = max(TOP - (CY - high), 1)
        below = max(CY + high - BOTTOM, 1)
        fold = lambda d, n: np.abs((d + n) % (2 * n) - n).clip(0, n - 1)
        up = logo[TOP - 1 - fold(y - TOP, above), near]
        down = logo[BOTTOM + fold(BOTTOM - 1 - y, below), near]
        out[TOP:BOTTOM, x] = up * (1 - t) + down * t
    return out


def draw(logo):
    h, w = logo.shape[:2]
    yy, xx = np.mgrid[:h, :w].astype(float)
    dx, dy = xx - CX, yy - CY
    r, light = np.hypot(dx, dy), (-dx * .5 - dy * .85)
    shield = planks(logo)
    shield[..., :3] = shield[..., :3] * 1.5 + [14, 6, 0]
    shield *= 1 - .3 * (r / R)[..., None] ** 4

    def metal(mask, color, shade):
        shield[mask, :3] = (np.array(color) * shade[..., None])[mask]
    around = light / np.maximum(r, 1)
    metal(r > R - RIM - 3, (40, 24, 12), np.ones_like(r))
    across = 1 - ((r - (R - RIM / 2)) / RIM) ** 2 * 2
    metal(r > R - RIM, (205, 150, 62), (.72 + .38 * around) * across)
    boss = 31
    metal(r < boss + 5, (30, 18, 10), np.ones_like(r))
    metal(r < boss + 2, (120, 84, 38), .9 + .5 * around)
    dome = np.exp(-((dx + 9) ** 2 + (dy + 12) ** 2) / 420)
    metal(r < boss - 3, (232, 172, 74), .5 + .3 * light / boss + .55 * dome)
    shield[..., 3] = 255 * np.clip(R + .5 - r, 0, 1)

    arms = logo.copy()
    lettered = (yy >= TOP + 3) & (yy < BOTTOM) & ~((yy < 134) & ((xx < 70) | (xx > 323)))
    arms[lettered, 3] = 0
    arms[..., :3] = arms[..., :3] * 1.35 + 8
    return [Image.fromarray(a.clip(0, 255).astype("uint8")) for a in (arms, shield)]


def main(logo, out):
    arms, shield = draw(np.asarray(Image.open(logo).convert("RGBA")).astype(float))
    side = 380
    icon = Image.new("RGBA", (side, side))
    icon.alpha_composite(arms.crop((CX - 190, CY - 190, CX + 190, CY + 190)))
    d = round(2 * R * GROWN)
    shield = shield.crop((CX - R, CY - R, CX + R, CY + R)).resize((d, d), Image.LANCZOS)
    dark = Image.new("RGBA", icon.size)
    dark.paste((0, 0, 0, 150), ((side - d) // 2,) * 2, shield)
    icon.alpha_composite(dark.filter(ImageFilter.GaussianBlur(5)))
    icon.alpha_composite(shield, ((side - d) // 2,) * 2)
    # Cut to what is drawn, but square
    box = icon.getbbox()
    half = max(side / 2 - box[0], side / 2 - box[1], box[2] - side / 2, box[3] - side / 2)
    cut = tuple(round(side / 2 + s * half) for s in (-1, -1, 1, 1))
    icon = icon.crop(cut).resize((256, 256), Image.LANCZOS)
    icon.save(f"{out}.png")
    icon.save(f"{out}.ico", sizes=[(s, s) for s in (16, 24, 32, 48, 64, 128, 256)])


main(*sys.argv[1:])
