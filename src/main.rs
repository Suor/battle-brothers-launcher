#![windows_subsystem = "windows"]

mod card;
mod catalog;
mod scrollbar;
mod search;
mod skin;
mod viewer;
#[cfg(windows)]
mod win7;

use catalog::Catalog;
use gpui::{
    App, Bounds, Context, Entity, TitlebarOptions, Window, WindowBounds, WindowOptions, div, img,
    prelude::*, px, size,
};
use scrollbar::Scroll;
use search::Search;
use std::{path::PathBuf, rc::Rc};
use viewer::Viewer;

pub struct Launcher {
    catalog: Rc<Catalog>,
    /// Where the catalog's pictures are.
    dir: PathBuf,
    selected: usize,
    search: Entity<Search>,
    list_scroll: Scroll,
    card_scroll: Scroll,
    viewer: Option<Entity<Viewer>>,
}

impl Launcher {
    fn new(dir: PathBuf, cx: &mut Context<Self>) -> Self {
        let search = cx.new(Search::new);
        cx.observe(&search, |this, _, cx| {
            this.list_scroll.to_top();
            cx.notify();
        })
        .detach();
        Self {
            catalog: Rc::new(Catalog::load(&dir)),
            dir,
            selected: 0,
            search,
            list_scroll: Scroll::default(),
            card_scroll: Scroll::default(),
            viewer: None,
        }
    }

    fn select(&mut self, i: usize, cx: &mut Context<Self>) {
        self.selected = i;
        self.card_scroll.to_top();
        cx.notify();
    }

    fn view(&mut self, picture: usize, window: &mut Window, cx: &mut Context<Self>) {
        let list = self.catalog.mods[self.selected].images.clone();
        let viewer = cx.new(|cx| Viewer::new(self.dir.clone(), list, picture, cx));
        viewer.read(cx).focus.clone().focus(window, cx);
        cx.subscribe(&viewer, |this, _, _: &viewer::Closed, cx| {
            this.viewer = None;
            cx.notify();
        })
        .detach();
        self.viewer = Some(viewer);
        cx.notify();
    }

    fn list_item(&self, i: usize, narrow: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let m = &self.catalog.mods[i];
        let selected = i == self.selected;
        let (w, h) = if narrow {
            (px(78.), px(44.))
        } else {
            (px(106.), px(60.))
        };
        let thumb = div()
            .w(w)
            .h(h)
            .flex_none()
            .overflow_hidden()
            .bg(gpui::black());
        let thumb = match &m.thumb {
            Some(file) => thumb.child(img(self.dir.join(file)).size_full()),
            None => thumb.child(skin::frame("inventory_tent", [0.; 4]).ml((w - h) / 2.).w(h)),
        };
        let frame = if selected {
            "list_item_01_hovered"
        } else {
            "list_item_01"
        };
        div()
            .id(i)
            .group("item")
            .relative()
            .h(px(84.))
            .flex_none()
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| this.select(i, cx)))
            .child(skin::frame(frame, [16.; 4]))
            .child(
                div()
                    .absolute()
                    .size_full()
                    .invisible()
                    .group_hover("item", |s| s.visible())
                    .child(skin::frame("list_item_01_hovered", [16.; 4])),
            )
            .child(
                div()
                    .absolute()
                    .size_full()
                    .px(px(14.))
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(thumb)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .line_clamp(2)
                                    .text_ellipsis()
                                    .line_height(px(19.))
                                    .text_color(if selected {
                                        skin::title()
                                    } else {
                                        skin::text()
                                    })
                                    .child(m.name.clone()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .justify_between()
                                    .gap_2()
                                    .text_sm()
                                    .text_color(skin::dim())
                                    .child(div().truncate().child(m.author.clone()))
                                    .child(div().flex_none().child(m.version.clone())),
                            ),
                    ),
            )
    }

    fn list(&self, narrow: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let query = &self.search.read(cx).text;
        let mods = self.catalog.mods.iter().enumerate();
        let found: Vec<_> = mods
            .filter(|(_, m)| m.matches(query))
            .map(|(i, _)| i)
            .collect();
        let nothing = found.is_empty();
        let items: Vec<_> = found
            .into_iter()
            .map(|i| self.list_item(i, narrow, cx).into_any_element())
            .collect();
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .gap_1()
            .child(
                div()
                    .id("list")
                    .track_scroll(&self.list_scroll.handle)
                    .overflow_y_scroll()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .when(nothing, |d| {
                        d.child(
                            div()
                                .p_4()
                                .text_color(skin::dim())
                                .child("Ничего не найдено"),
                        )
                    })
                    .children(items),
            )
            .child(self.list_scroll.bar())
    }
}

/// A panel of the game on the wood of its dialogs.
fn panel() -> gpui::Div {
    div()
        .relative()
        .h_full()
        .child(skin::frame("dialog_panel_01", [24.; 4]))
}

impl Render for Launcher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = window.viewport_size().width;
        let list_width = (width * 0.33).clamp(px(300.), px(420.));
        // the paddings around the card and its bar
        let card_width = width - list_width - px(110.);
        let list = div()
            .absolute()
            .size_full()
            .p(px(16.))
            .flex()
            .flex_col()
            .gap_3()
            .child(self.search.clone())
            .child(self.list(list_width < px(350.), cx));
        let card = div()
            .absolute()
            .size_full()
            .p(px(16.))
            .flex()
            .gap_2()
            .child(
                div()
                    .id("card")
                    .track_scroll(&self.card_scroll.handle)
                    .overflow_y_scroll()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(self.card(card_width, cx)),
            )
            .child(self.card_scroll.bar());
        div()
            .size_full()
            .relative()
            .bg(gpui::black())
            .font_family(skin::TEXT_FONT)
            .text_size(px(16.))
            .text_color(skin::text())
            // its footer goes below the window
            .child(
                div()
                    .absolute()
                    .w_full()
                    .top_0()
                    .bottom(px(-66.))
                    .child(skin::frame(
                        "dialog_background_02",
                        [100., 130., 130., 130.],
                    )),
            )
            .child(
                div()
                    .absolute()
                    .size_full()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .h(px(64.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .font_family(skin::TITLE_FONT)
                            .text_size(px(28.))
                            .text_color(skin::title())
                            .child("Моды"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .p(px(20.))
                            .pt(px(48.))
                            .flex()
                            .gap(px(14.))
                            .child(panel().w(list_width).flex_none().child(list))
                            .child(panel().flex_1().min_w_0().child(card)),
                    ),
            )
            .children(self.viewer.clone())
    }
}

/// The dir with skin/ and catalog/: the program's own, or the current one under cargo.
fn data_dir() -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    let own = exe.parent().unwrap();
    if own.join("catalog").exists() {
        own.into()
    } else {
        std::env::current_dir().unwrap()
    }
}

fn main() {
    gpui_platform::application().run(|cx: &mut App| {
        let dir = data_dir();
        skin::Skin::load(&dir.join("skin"), cx);
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some("Моды Battle Brothers".into()),
                ..Default::default()
            }),
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1280.), px(840.)),
                cx,
            ))),
            window_min_size: Some(size(px(820.), px(560.))),
            ..Default::default()
        };
        cx.open_window(options, |_, cx| {
            cx.new(|cx| Launcher::new(dir.join("catalog"), cx))
        })
        .unwrap();
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.activate(true);
    });
}
