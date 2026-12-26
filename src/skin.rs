//! The game's art and fonts.
use crate::{Launcher, Look, Skin};
use image::{DynamicImage, RgbaImage, imageops, imageops::FilterType};
use slint::{ComponentHandle, Image, fontique_012};
use std::{cell::RefCell, collections::HashMap, sync::Arc};

macro_rules! files {
    ($($name:literal)*) => { [$(($name, include_bytes!(concat!("../skin/", $name)))),*] };
}

const ART: [(&str, &[u8]); 82] = files![
    "alarm_banner.jpg" "alarm_coal.jpg" "alarm_forest.jpg" "alarm_leather.jpg" "alarm_linen.jpg"
    "alarm_north.jpg" "alarm_parchment.jpg" "alarm_steel.jpg" "alarm_wood.jpg" "arrow_left.png"
    "arrow_right.png" "back_banner.jpg" "back_coal.jpg" "back_forest.jpg" "back_leather.jpg"
    "back_linen.jpg" "back_north.jpg" "back_steel.jpg" "barber_textbox.png" "button_azure.png"
    "button_azure_hovered.png" "button_copper.png" "button_copper_hovered.png" "button_crimson.png"
    "button_crimson_hovered.png" "button_gold.png" "button_gold_hovered.png" "button_iron.png"
    "button_iron_hovered.png" "button_leather.png" "button_leather_hovered.png" "button_moss.png"
    "button_moss_hovered.png" "button_pressed.png" "button_steel.png" "button_steel_hovered.png"
    "dialog_background_01.png" "main_menu_logo.png" "panel_banner.png" "panel_coal.png"
    "panel_forest.png" "panel_leather.png" "panel_linen.png" "panel_north.png" "panel_parchment.png"
    "panel_steel.png" "panel_wood.png" "row_banner.jpg" "row_banner_hovered.jpg" "row_coal.jpg"
    "row_coal_hovered.jpg" "row_forest.jpg" "row_forest_hovered.jpg" "row_leather.jpg"
    "row_leather_hovered.jpg" "row_linen.jpg" "row_linen_hovered.jpg" "row_north.jpg"
    "row_north_hovered.jpg" "row_parchment.jpg" "row_parchment_hovered.jpg" "row_steel.jpg"
    "row_steel_hovered.jpg" "row_wood.jpg" "row_wood_hovered.jpg" "sheet_parchment.png"
    "sign_english.png" "sign_unfinished.png" "sign_updated.png" "sign_warning.png"
    "slider_button.png" "small_banner.jpg" "small_coal.jpg" "small_forest.jpg" "small_leather.jpg"
    "small_linen.jpg" "small_north.jpg" "small_parchment.jpg" "small_steel.jpg" "small_wood.jpg"
    "text_input_300x40_default.png" "text_input_300x40_selected.png"
];
/// Ids and names of the looks; their colors are in theme.slint.
pub const LOOKS: [(&str, &str, &str); 9] = [
    ("wood", "Дерево", "Wood"),
    ("banner", "Знамя", "Banner"),
    ("north", "Север", "North"),
    ("forest", "Чаща", "Forest"),
    ("parchment", "Пергамент", "Parchment"),
    ("coal", "Уголь", "Coal"),
    ("leather", "Кожа", "Leather"),
    ("steel", "Сталь", "Steel"),
    ("linen", "Холст", "Linen"),
];
/// Those of buttons; the plain ones have no art.
pub const BUTTONS: [(&str, &str, &str); 9] = [
    ("copper", "Медные", "Copper"),
    ("steel", "Стальные", "Steel"),
    ("leather", "Кожаные", "Leather"),
    ("gold", "Золочёные", "Gilded"),
    ("iron", "Железные", "Iron"),
    ("crimson", "Багряные", "Crimson"),
    ("moss", "Зелёные", "Green"),
    ("azure", "Синие", "Blue"),
    ("plain", "Простые", "Plain"),
];
const FONTS: [(&str, &[u8]); 5] = files![
    "fonts/Cinzel-Bold.ttf" "fonts/FreeUniversal-Bold-edited.ttf"
    "fonts/FreeUniversal-BoldItalic.ttf" "fonts/FreeUniversal-Italic-edited.ttf"
    "fonts/FreeUniversal-Regular-edited.ttf"
];
pub const ICON: &[u8] = include_bytes!("../skin/icon.png");

fn decoded(bytes: &[u8]) -> RgbaImage {
    image::load_from_memory(bytes).unwrap().to_rgba8()
}

fn art(name: &str) -> RgbaImage {
    decoded(ART.iter().find(|(n, _)| n.split('.').next() == Some(name)).unwrap().1)
}

/// The bare boards of the game's window, with their mirror by the side for a wide place.
fn planks(window: &RgbaImage) -> RgbaImage {
    let (w, h) = (715, 580);
    let half = imageops::crop_imm(window, 155, 124, w, h).to_image();
    let mut both = RgbaImage::new(w * 2, h);
    imageops::replace(&mut both, &half, 0, 0);
    imageops::replace(&mut both, &imageops::flip_horizontal(&half), w as i64, 0);
    both
}

fn back(id: &str) -> DynamicImage {
    DynamicImage::ImageRgba8(match id {
        "wood" | "parchment" => planks(&art("dialog_background_01")),
        _ => art(&format!("back_{id}")),
    })
}

fn filled(back: &DynamicImage, w: u32, h: u32) -> Image {
    let i = back.resize_to_fill(w, h, FilterType::Triangle).to_rgb8();
    Image::from_rgb8(slint::SharedPixelBuffer::clone_from_slice(i.as_raw(), w, h))
}

/// The background in as many pixels as asked for: scaled ones are slow to draw on each frame.
pub fn boards() -> impl Fn(&str, f32, f32) -> Image + 'static {
    let art = RefCell::new((String::new(), DynamicImage::default()));
    let made = RefCell::new((0, 0, Image::default()));
    move |id, w, h| {
        let (w, h) = ((w as u32).max(1), (h as u32).max(1));
        let (mut art, mut made) = (art.borrow_mut(), made.borrow_mut());
        let is_other = art.0 != id;
        if is_other {
            *art = (id.into(), back(id));
        }
        if is_other || (made.0, made.1) != (w, h) {
            *made = (w, h, filled(&art.1, w, h));
        }
        made.2.clone()
    }
}

/// What things lie on over the background, in as many pixels as asked for. Each screen has its own
/// size of it: the art is smoothed once, then only picked from, which is not seen on its grain.
pub fn sheet() -> impl Fn(f32, f32) -> Image + 'static {
    let art = std::cell::LazyCell::new(|| {
        let art = art("sheet_parchment");
        imageops::resize(&art, art.width() * 2, art.height() * 2, FilterType::Triangle)
    });
    let made = RefCell::new((0, 0, Image::default()));
    move |w, h| {
        let (w, h) = ((w as u32).max(1), (h as u32).max(1));
        let mut made = made.borrow_mut();
        if (made.0, made.1) != (w, h) {
            let columns: Vec<_> = (0..w).map(|x| (x * art.width() / w * 4) as usize).collect();
            let mut picked = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(w, h);
            let rows = picked.make_mut_bytes().chunks_exact_mut(w as usize * 4);
            for (y, row) in (0..h).zip(rows) {
                let from = (y * art.height() / h * art.width() * 4) as usize;
                for (to, x) in row.chunks_exact_mut(4).zip(&columns) {
                    to.copy_from_slice(&art.as_raw()[from + x..][..4]);
                }
            }
            *made = (w, h, Image::from_rgba8(picked));
        }
        made.2.clone()
    }
}

/// The logo in as many pixels as asked for, smoothed; there are only a few sizes of it.
pub fn logo() -> impl Fn(f32, f32) -> Image + 'static {
    let logo = DynamicImage::ImageRgba8(art("main_menu_logo"));
    let made = RefCell::new(HashMap::new());
    move |w, h| {
        let (w, h) = ((w as u32).max(1), (h as u32).max(1));
        let make = || {
            let i = logo.resize_exact(w, h, FilterType::CatmullRom).to_rgba8();
            Image::from_rgba8(slint::SharedPixelBuffer::clone_from_slice(i.as_raw(), w, h))
        };
        made.borrow_mut().entry((w, h)).or_insert_with(make).clone()
    }
}

fn shown(i: RgbaImage) -> Image {
    let (w, h) = i.dimensions();
    Image::from_rgba8(slint::SharedPixelBuffer::clone_from_slice(i.as_raw(), w, h))
}

/// Of a notice.
pub fn sign(name: &str) -> Image {
    shown(art(&format!("sign_{name}")))
}

/// Without the empty edges, for what is seen of it to stand in line with the rest.
fn trimmed(i: RgbaImage) -> RgbaImage {
    let seen = |(x, y, p): (u32, u32, &image::Rgba<u8>)| (p.0[3] > 100).then_some((x, y));
    let (mut left, mut top, mut right, mut bottom) = (u32::MAX, u32::MAX, 0, 0);
    for (x, y) in i.enumerate_pixels().filter_map(seen) {
        (left, right) = (left.min(x), right.max(x));
        (top, bottom) = (top.min(y), bottom.max(y));
    }
    imageops::crop_imm(&i, left, top, right + 1 - left, bottom + 1 - top).to_image()
}

/// `edges` from the top, the right, the bottom and the left keep their size too.
fn cut_by(name: &str, [top, right, bottom, left]: [u16; 4]) -> Image {
    let mut i = shown(trimmed(art(name)));
    i.set_nine_slice_edges(top, right, bottom, left);
    i
}

/// `edge` by each side keeps its size when the art is stretched.
fn cut(name: &str, edge: u16) -> Image {
    cut_by(name, [edge; 4])
}

/// Of a kind, as they are and under the mouse.
fn buttons(kind: &str) -> [Image; 2] {
    match kind {
        "plain" => Default::default(),
        _ => ["", "_hovered"].map(|end| cut(&format!("button_{kind}{end}"), 9)),
    }
}

/// The one of the id, else the first.
fn known(all: &[(&'static str, &str, &str)], id: &str) -> &'static str {
    all.iter().find(|l| l.0 == id).unwrap_or(&all[0]).0
}

pub fn wear(ui: &Launcher, id: &str) {
    let (skin, id) = (ui.global::<Skin>(), known(&LOOKS, id));
    skin.set_panel(cut(&format!("panel_{id}"), 40));
    skin.set_row(cut(&format!("row_{id}"), 16));
    skin.set_row_hovered(cut(&format!("row_{id}_hovered"), 16));
    // The blood runs down the right.
    skin.set_alarm(cut_by(&format!("alarm_{id}"), [42, 54, 16, 20]));
    skin.set_id(id.into());
}

pub fn set_buttons(ui: &Launcher, kind: &str) {
    let (skin, kind) = (ui.global::<Skin>(), known(&BUTTONS, kind));
    let [button, hovered] = buttons(kind);
    skin.set_button(button);
    skin.set_button_hovered(hovered);
    skin.set_buttons(kind.into());
}

/// All there is to choose from: the looks and the buttons.
pub fn choices(ru: bool) -> (Vec<Look>, Vec<Look>) {
    let look = |&(id, r, e): &(&str, &str, &str), [picture, hovered]: [Image; 2]| Look {
        id: id.into(),
        name: if ru { r } else { e }.into(),
        picture,
        hovered,
    };
    let small = |id| shown(art(&format!("small_{id}")));
    let looks = LOOKS.iter().map(|l| look(l, [small(l.0), Image::default()]));
    (looks.collect(), BUTTONS.iter().map(|b| look(b, buttons(b.0))).collect())
}

pub fn load(ui: &Launcher) {
    let skin = ui.global::<Skin>();
    skin.set_plate(cut("barber_textbox", 8));
    skin.set_input(cut("text_input_300x40_default", 10));
    skin.set_input_selected(cut("text_input_300x40_selected", 10));
    skin.set_option(cut("button_steel", 9));
    skin.set_option_hovered(cut("button_steel_hovered", 9));
    skin.set_option_down(cut("button_pressed", 9));
    skin.set_slider(cut("slider_button", 4));
    skin.set_wood(shown(planks(&art("dialog_background_01"))));
    skin.set_icon(shown(decoded(ICON)));
    skin.set_left(shown(art("arrow_left")));
    skin.set_right(shown(art("arrow_right")));
}

/// Before any window: Slint keeps the font it found for a text till the first frame.
pub fn load_fonts() {
    let mut fonts = fontique_012::shared_collection();
    for (_, font) in FONTS {
        fonts.register_fonts(fontique_012::fontique::Blob::new(Arc::new(font)), None);
    }
}
