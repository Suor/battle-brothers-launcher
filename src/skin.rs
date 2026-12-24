//! The game's art: its frames, scaled without their corners, fonts and colors.
use gpui::{
    App, Bounds, Canvas, Global, Hsla, Pixels, RenderImage, Styled, Window, canvas, point, px, rgb,
    size,
};
use std::{borrow::Cow, collections::HashMap, fs, path::Path, sync::Arc};

pub const TITLE_FONT: &str = "Cinzel";
pub const TEXT_FONT: &str = "FreeUniversal";

pub fn title() -> Hsla {
    rgb(0xe8c987).into()
}
pub fn text() -> Hsla {
    rgb(0xd9cfbc).into()
}
pub fn dim() -> Hsla {
    rgb(0xa0927a).into()
}
pub fn danger() -> Hsla {
    rgb(0xd9735a).into()
}

pub struct Skin(HashMap<String, Arc<RenderImage>>);

impl Global for Skin {}

impl Skin {
    pub fn load(dir: &Path, cx: &mut App) {
        let files = |dir: &Path, ext: &str| {
            let entries = fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
            let mut paths: Vec<_> = entries.map(|e| e.unwrap().path()).collect();
            paths.retain(|p| p.extension().is_some_and(|e| e == ext));
            paths
        };
        let mut images = HashMap::new();
        for path in files(dir, "png") {
            let mut pixels = image::open(&path).unwrap().into_rgba8();
            // gpui takes BGRA
            pixels.pixels_mut().for_each(|p| p.0.swap(0, 2));
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            images.insert(
                name,
                Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])),
            );
        }
        cx.set_global(Skin(images));
        let fonts = files(&dir.join("fonts"), "ttf");
        let fonts = fonts
            .iter()
            .map(|p| Cow::Owned(fs::read(p).unwrap()))
            .collect();
        cx.text_system().add_fonts(fonts).unwrap();
    }
}

/// How much of an image's sides keeps its size: top, right, bottom, left.
pub type Cut = [f32; 4];

pub fn paint(name: &str, cut: Cut, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let image = cx
        .global::<Skin>()
        .0
        .get(name)
        .unwrap_or_else(|| panic!("no {name}.png"))
        .clone();
    let full = image.size(0);
    let (w, h) = (full.width.0 as f32, full.height.0 as f32);
    let [top, right, bottom, left] = cut;
    // each strip as (start, length) in the image and in the bounds
    let strips = |near: f32, far: f32, from: f32, to: f32| {
        let k = (to / (near + far).max(1.)).min(1.);
        let (n, f) = (near * k, far * k);
        [
            ((0., near), (0., n)),
            ((near, from - near - far), (n, to - n - f)),
            ((from - far, far), (to - f, f)),
        ]
    };
    let columns = strips(left, right, w, bounds.size.width.into());
    let rows = strips(top, bottom, h, bounds.size.height.into());
    for ((sy, sh), (dy, dh)) in rows {
        for ((sx, sw), (dx, dw)) in columns {
            if sw <= 0. || sh <= 0. || dw <= 0. || dh <= 0. {
                continue;
            }
            let (kx, ky) = (dw / sw, dh / sh);
            let at = bounds.origin + point(px(dx), px(dy));
            let cell = Bounds::new(at, size(px(dw), px(dh)));
            let whole = Bounds::new(
                at - point(px(sx * kx), px(sy * ky)),
                size(px(w * kx), px(h * ky)),
            );
            window
                .paint_image(cell, whole, Default::default(), image.clone(), 0, false)
                .unwrap();
        }
    }
}

/// A frame filling its parent, under the siblings after it.
pub fn frame(name: impl Into<String>, cut: Cut) -> Canvas<()> {
    let name = name.into();
    canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| paint(&name, cut, bounds, window, cx),
    )
    .absolute()
    .size_full()
}
