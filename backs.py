"""Makes the backgrounds, panels, buttons and signs of the skins from the game's art: UI_DIR OUT."""
import sys
from pathlib import Path
from PIL import Image, ImageChops, ImageDraw, ImageOps

SIZE = (1600, 1000)
# The screen, how much of its light stays, and the tint of the panel.
SCREENS = {
    "banner": ("inventory_background.png", 0.62, (74, 30, 24)),
    "north": ("loading_screen_06.jpg", 0.27, (30, 44, 56)),
    "forest": ("loading_screen_05.jpg", 0.29, (36, 46, 24)),
}

BUTTONS = {
    "copper": ("button_04_default.png", "button_04_hovered.png"),
    "steel": ("button_tab_default.png", "button_tab_hovered.png"),
    "leather": ("list_item_02.png", "list_item_02_hovered.png"),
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
        lit = 1.08 if name == "parchment" else 1.45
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


def main(ui, out):
    for name, files in BUTTONS.items():
        for file, end in zip(files, ("", "_hovered")):
            button = Image.open(ui / "skin" / file).convert("RGBA")
            if name == "leather":
                # The others have empty edges
                button = ImageOps.expand(button, 6, (0, 0, 0, 0))
            centered(button).save(out / f"button_{name}{end}.png")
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
        panel = Image.open(ui / "skin/dialog_panel_02.png").convert("RGBA")
        tinted = ImageOps.colorize(ImageOps.autocontrast(panel.convert("L"), 1), (6, 6, 6), tint)
        tinted.putalpha(panel.getchannel("A"))
        tinted.save(out / f"panel_{name}.png")
    sheet = parchment(ui)
    sheet.save(out / "panel_parchment.png")
    # Mirrored by the side, its stains don't grow too large.
    inner = sheet.crop((24, 24, sheet.width - 24, sheet.height // 2)).convert("RGB")
    wide = Image.new("RGB", (inner.width * 2, inner.height))
    wide.paste(inner, (0, 0))
    wide.paste(ImageOps.mirror(inner), (inner.width, 0))
    ImageOps.fit(wide, SIZE).save(out / "back_parchment.jpg", quality=88)


if __name__ == "__main__":
    main(*map(Path, sys.argv[1:]))
