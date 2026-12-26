"""Makes the backgrounds, panels, buttons and signs of the skins from the game's art: UI_DIR OUT."""
import random
import sys
from pathlib import Path
from PIL import Image, ImageChops, ImageDraw, ImageFilter, ImageOps

SIZE = (1600, 1000)
# The screen, how much of its light stays, and the tint of the panel.
SCREENS = {
    "banner": ("inventory_background.png", 0.62, (74, 30, 24)),
    "north": ("loading_screen_06.jpg", 0.27, (30, 44, 56)),
    "forest": ("loading_screen_05.jpg", 0.29, (36, 46, 24)),
}

# Looks of a bare material: the darkest and the lightest of it, and the tint of the panel.
MATERIALS = {
    "coal": ((15, 15, 16), (34, 33, 33), ((5, 5, 5), (46, 44, 42))),
    "leather": ((26, 14, 8), (70, 42, 24), ((8, 4, 2), (72, 46, 28))),
    "steel": ((28, 31, 35), (56, 61, 67), ((6, 7, 8), (54, 60, 66))),
    "linen": ((186, 178, 160), (232, 226, 210), ((128, 118, 98), (244, 240, 228))),
}

BUTTONS = {
    "copper": ("button_04_default.png", "button_04_hovered.png"),
    "steel": ("button_tab_default.png", "button_tab_hovered.png"),
    "leather": ("list_item_02.png", "list_item_02_hovered.png"),
    "gold": ("lvl_up_button_default.png", "lvl_up_button_hovered.png"),
}

# Of the grey ones: the darkest and the lightest, as they are and under the mouse.
TINTED = {
    "iron": (((4, 4, 5), (150, 152, 156)), ((16, 17, 19), (214, 218, 224))),
    "crimson": (((14, 2, 2), (200, 74, 56)), ((40, 4, 4), (255, 120, 92))),
    "moss": (((4, 9, 3), (128, 160, 84)), ((12, 26, 8), (178, 214, 120))),
    "azure": (((2, 7, 14), (96, 146, 190)), ((6, 20, 38), (142, 196, 240))),
}

# Of notices, by numbers of the game's pictures of what happens to settlements.
SIGNS = {"unfinished": 6, "updated": 45}

# The darkest and the lightest of rows of lists in each skin.
ROWS = {
    "wood": ((8, 6, 4), (66, 50, 32)),
    "banner": ((10, 5, 4), (78, 36, 28)),
    "north": ((5, 7, 9), (42, 60, 74)),
    "forest": ((6, 8, 4), (48, 60, 32)),
    "parchment": ((150, 116, 70), (246, 234, 206)),
    "coal": ((6, 6, 6), (52, 50, 48)),
    "leather": ((10, 5, 3), (84, 54, 34)),
    "steel": ((8, 9, 11), (68, 75, 82)),
    "linen": ((140, 130, 110), (250, 247, 238)),
}


def centered(button):
    """Its shadow makes it look shifted from the text."""
    box = button.getchannel("A").point(lambda a: 255 * (a > 200)).getbbox()
    return ImageChops.offset(button, 0, round((button.height - box[1] - box[3]) / 2))


def warning():
    """The game's own one is too small."""
    n = 4
    sign = Image.new("RGBA", (56 * n, 56 * n))
    draw = ImageDraw.Draw(sign)
    draw.ellipse([v * n for v in (2, 2, 54, 54)], fill=(40, 4, 2, 255))
    for i in range(24 * n):
        left = 1 - i / (24 * n)
        draw.ellipse([v * n + d * i for d, v in zip((1, 1, -1, -1), (4, 4, 52, 52))],
                     fill=(int(214 - 84 * left), int(16 - 10 * left), 6, 255))
    white = (250, 240, 232, 255)
    draw.polygon([v * n for v in (23, 12, 33, 12, 31, 34, 25, 34)], fill=white)
    draw.ellipse([v * n for v in (23.5, 37, 32.5, 46)], fill=white)
    return sign.resize((56, 56), Image.LANCZOS)


def widened(frame, size):
    """Its corners at those of the size, its sides without drops between them."""
    (w, h), (width, height) = frame.size, size
    left, right, low = 40, 54, 20
    tall = Image.new(frame.mode, (w, height))
    tall.paste(frame.crop((0, 0, w, height - low)), (0, 0))
    tall.paste(frame.crop((0, h - low, w, h)), (0, height - low))
    wide = tall.crop((200, 0, 201, height)).resize(size)
    wide.paste(tall.crop((0, 0, left, height)), (0, 0))
    wide.paste(tall.crop((w - right, 0, w, height)), (width - right, 0))
    # The line below is lighter by the corner.
    line = wide.crop((200, height - low, 201, height)).resize((left - 16, low))
    wide.paste(line, (16, height - low))
    return wide


def rows(ui, out):
    """Rows of lists, the same under the mouse, and those that warn, with blood on the frame."""
    plain = Image.open(ui / "skin/list_item_03.png").convert("L")
    bloody = Image.open(ui / "skin/result_panel_03.png").convert("RGB")
    red, green, _ = bloody.split()
    blood = ImageChops.subtract(red, green).point(lambda v: min(255, v * 4 if v > 24 else 0))
    bloody, blood = widened(bloody, plain.size), widened(blood, plain.size)
    grey = ImageOps.autocontrast(plain, 1)
    for name, (dark, light) in ROWS.items():
        row = ImageOps.colorize(grey, dark, light)
        row.save(out / f"row_{name}.jpg", quality=92)
        lit = 1.08 if name in ("parchment", "linen") else 1.45
        bright = row.point(lambda v, lit=lit: min(255, int(v * lit)))
        bright.save(out / f"row_{name}_hovered.jpg", quality=92)
        row.paste(bloody, (0, 0), blood)
        row.save(out / f"alarm_{name}.jpg", quality=92)


def scroll(ui):
    """The scroll of contracts in the frame of other signs."""
    sign = Image.open(ui / "settlement_status/settlement_effect_11.png").convert("RGBA")
    ImageDraw.Draw(sign).ellipse((5, 5, 50, 50), fill=(38, 32, 28, 255))
    paper = Image.open(ui / "icons/contract_scroll.png").convert("RGBA")
    sign.alpha_composite(paper, ((56 - paper.width) // 2, (56 - paper.height) // 2))
    return sign


def parchment(ui):
    """The sheet with torn edges all around and without its seal."""
    sheet = Image.open(ui / "skin/panel_quest4.png").convert("RGBA")
    box = sheet.getchannel("A").point(lambda a: 255 * (a > 200)).crop((0, 0, 364, 440)).getbbox()
    top = sheet.crop((box[0], box[1], box[2], 330))
    whole = Image.new("RGBA", (top.width, top.height * 2))
    whole.paste(top, (0, 0))
    whole.paste(ImageOps.flip(top), (0, top.height))
    return whole


def sheet(torn):
    """The one things lie on: on its side, with the grain of a paper."""
    whole = torn.transpose(Image.ROTATE_90).resize((1160, 640), Image.LANCZOS)
    grain = noise(SIZE, 4).crop((0, 0, *whole.size))
    soft = ImageChops.soft_light(whole.convert("RGB"), Image.merge("RGB", [grain] * 3))
    paper = Image.blend(whole.convert("RGB"), soft, 0.4)
    paper.putalpha(whole.getchannel("A"))
    return paper


def noise(size, seed, blur=0):
    """Scaled up to the background."""
    grey = Image.frombytes("L", size, random.Random(seed).randbytes(size[0] * size[1]))
    grey = grey.resize(SIZE, Image.BICUBIC).filter(ImageFilter.GaussianBlur(blur))
    return ImageOps.autocontrast(grey, 1)


def weave():
    """Threads over and under each other."""
    tile = Image.new("L", (6, 6))
    for x in range(6):
        for y in range(6):
            over = (x // 3 + y // 3) % 2
            tile.putpixel((x, y), (120, 215, 150)[x % 3] if over else (105, 195, 135)[y % 3])
    whole = Image.new("L", SIZE)
    for x in range(0, SIZE[0], 6):
        for y in range(0, SIZE[1], 6):
            whole.paste(tile, (x, y))
    return whole


def materials(out, stained):
    """All have some stains of the parchment."""
    stains = ImageOps.autocontrast(stained.convert("L"), 1)
    pores = noise(SIZE, 1, 1.6).filter(ImageFilter.EMBOSS)
    greys = {
        "coal": stains,
        "leather": Image.blend(ImageOps.autocontrast(pores, 2), stains, 0.6),
        "steel": Image.blend(noise((100, 1000), 2, 0.8), stains, 0.35),
        "linen": Image.blend(Image.blend(weave(), noise((60, 40), 3), 0.2), stains, 0.2),
    }
    for name, grey in greys.items():
        back = ImageOps.colorize(ImageOps.autocontrast(grey, 1), *MATERIALS[name][:2])
        back.save(out / f"back_{name}.jpg", quality=88)


def tinted_panel(ui, dark, light):
    panel = Image.open(ui / "skin/dialog_panel_02.png").convert("RGBA")
    tinted = ImageOps.colorize(ImageOps.autocontrast(panel.convert("L"), 1), dark, light)
    tinted.putalpha(panel.getchannel("A"))
    return tinted


def small(ui, out):
    """The backgrounds to choose from: scaling the large ones each time is slow."""
    # As planks() in skin.rs
    half = Image.open(ui / "skin/dialog_background_01.png").convert("RGB")
    half = half.crop((155, 124, 870, 704))
    wood = Image.new("RGB", (half.width * 2, half.height))
    wood.paste(half, (0, 0))
    wood.paste(ImageOps.mirror(half), (half.width, 0))
    backs = {b.stem[5:]: Image.open(b) for b in out.glob("back_*.jpg")}
    for name, back in {"wood": wood, "parchment": wood, **backs}.items():
        back = ImageOps.fit(back, (304, 190))
        if name == "parchment":
            paper = Image.open(out / "sheet_parchment.png").resize((244, 160), Image.LANCZOS)
            back.paste(paper, (48, 18), paper)
        back.save(out / f"small_{name}.jpg", quality=92)


def main(ui, out):
    for name, files in BUTTONS.items():
        for file, end in zip(files, ("", "_hovered")):
            button = Image.open(ui / "skin" / file).convert("RGBA")
            if name == "leather":
                # The others have empty edges
                button = ImageOps.expand(button, 6, (0, 0, 0, 0))
            centered(button).save(out / f"button_{name}{end}.png")
    for name, tints in TINTED.items():
        grey = centered(Image.open(ui / "skin/button_04_inactive.png").convert("RGBA"))
        for (dark, light), end in zip(tints, ("", "_hovered")):
            button = ImageOps.colorize(ImageOps.autocontrast(grey.convert("L"), 0.5), dark, light)
            button.putalpha(grey.getchannel("A"))
            button.save(out / f"button_{name}{end}.png")
    pressed = Image.open(ui / "skin/button_02_pressed.png").convert("RGBA")
    centered(pressed).save(out / "button_pressed.png")
    rows(ui, out)
    warning().save(out / "sign_warning.png")
    for name, number in SIGNS.items():
        sign = Image.open(ui / f"settlement_status/settlement_effect_{number:02}.png")
        sign.save(out / f"sign_{name}.png")
    scroll(ui).save(out / "sign_english.png")
    Image.open(ui / "skin/dialog_panel_02.png").save(out / "panel_wood.png")
    for name, (screen, light, tint) in SCREENS.items():
        back = ImageOps.fit(Image.open(ui / "screens" / screen).convert("RGB"), SIZE)
        back.point(lambda v, light=light: int(v * light)).save(out / f"back_{name}.jpg", quality=88)
        tinted_panel(ui, (6, 6, 6), tint).save(out / f"panel_{name}.png")
    for name, (*_, tints) in MATERIALS.items():
        tinted_panel(ui, *tints).save(out / f"panel_{name}.png")
    torn = parchment(ui)
    torn.save(out / "panel_parchment.png")
    sheet(torn).save(out / "sheet_parchment.png")
    # Mirrored by the side, its stains don't grow too large.
    inner = torn.crop((24, 24, torn.width - 24, torn.height // 2)).convert("RGB")
    wide = Image.new("RGB", (inner.width * 2, inner.height))
    wide.paste(inner, (0, 0))
    wide.paste(ImageOps.mirror(inner), (inner.width, 0))
    stained = ImageOps.fit(wide, SIZE)
    materials(out, stained)
    small(ui, out)


if __name__ == "__main__":
    main(*map(Path, sys.argv[1:]))
