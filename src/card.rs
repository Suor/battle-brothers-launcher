use crate::{
    Launcher,
    catalog::{Block, Kind, Mod, dlc_name, spec_text},
    skin,
};
use gpui::{
    AnyElement, Context, Div, FontStyle, FontWeight, HighlightStyle, Pixels, SharedString,
    StyledText, div, img, prelude::*, px,
};

fn heading(text: impl Into<SharedString>) -> Div {
    div()
        .font_family(skin::TITLE_FONT)
        .text_size(px(18.))
        .text_color(skin::title())
        .child(text.into())
}

fn section(title: &'static str) -> Div {
    div().flex().flex_col().gap_2().child(heading(title))
}

fn block(b: &Block) -> Div {
    let mut text = String::new();
    let mut styles = vec![];
    for (run, style) in &b.runs {
        let start = text.len();
        text += run;
        let style = HighlightStyle {
            font_weight: style.contains('b').then_some(FontWeight::BOLD),
            font_style: style.contains('i').then_some(FontStyle::Italic),
            ..Default::default()
        };
        styles.push((start..text.len(), style));
    }
    match b.kind {
        Kind::Heading => heading(text).pt_3(),
        Kind::Paragraph => div().child(StyledText::new(text).with_highlights(styles)),
        Kind::Item => div()
            .flex()
            .gap_2()
            .pl_2()
            .child(div().flex_none().text_color(skin::title()).child("•"))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(StyledText::new(text).with_highlights(styles)),
            ),
    }
}

fn link(name: &'static str, url: &str) -> impl IntoElement {
    let url = url.to_string();
    div()
        .id(name)
        .group(name)
        .relative()
        .w(px(130.))
        .h(px(43.))
        .cursor_pointer()
        .on_click(move |_, _, cx| cx.open_url(&url))
        .child(skin::frame("button_04_default", [14.; 4]))
        .child(
            div()
                .absolute()
                .size_full()
                .invisible()
                .group_hover(name, |s| s.visible())
                .child(skin::frame("button_04_hovered", [14.; 4])),
        )
        .child(
            div()
                .absolute()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(name),
        )
}

impl Launcher {
    /// A mod another one names, opening its card when it is in the catalog.
    fn mention(&self, key: String, id: &str, spec: &str, cx: &mut Context<Self>) -> AnyElement {
        let known = self.catalog.position(id);
        let row = div()
            .id(SharedString::from(key.clone()))
            .group(key.clone())
            .relative()
            .h(px(39.))
            .child(skin::frame("list_item_02", [12.; 4]))
            .when_some(known, |d, i| {
                d.cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| this.select(i, cx)))
                    .child(
                        div()
                            .absolute()
                            .size_full()
                            .invisible()
                            .group_hover(key, |s| s.visible())
                            .child(skin::frame("list_item_02_hovered", [12.; 4])),
                    )
            });
        row.child(
            div()
                .absolute()
                .size_full()
                .px(px(14.))
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .truncate()
                        .text_color(if known.is_some() {
                            skin::text()
                        } else {
                            skin::dim()
                        })
                        .child(self.catalog.name_of(id)),
                )
                .child(div().flex_none().text_sm().text_color(skin::dim()).child(
                    if spec.is_empty() {
                        "любая версия".into()
                    } else {
                        spec_text(spec)
                    },
                )),
        )
        .into_any_element()
    }

    fn pictures(&self, m: &Mod, width: Pixels, cx: &mut Context<Self>) -> Option<Div> {
        let (_, w, h) = m.images.first()?;
        let k = (width / px(*w)).min(px(300.) / px(*h)).min(1.);
        let picture = |i: usize, w: Pixels, h: Pixels, cx: &mut Context<Self>| {
            div()
                .id(("picture", i))
                .cursor_pointer()
                .border_1()
                .border_color(gpui::rgb(0x5d4a2c))
                .on_click(cx.listener(move |this, _, window, cx| this.view(i, window, cx)))
                .child(img(self.dir.join(&m.images[i].0)).w(w).h(h))
        };
        let more: Vec<_> = (1..m.images.len())
            .map(|i| {
                picture(
                    i,
                    px(m.images[i].1 / m.images[i].2 * 64.).min(width),
                    px(64.),
                    cx,
                )
            })
            .collect();
        Some(
            div()
                .flex_none()
                .flex()
                .flex_col()
                .items_start()
                .gap_2()
                .child(picture(0, px(w * k), px(h * k), cx))
                .when(!more.is_empty(), |d| {
                    d.child(div().w(width).flex().flex_wrap().gap_2().children(more))
                }),
        )
    }

    fn facts(&self, m: &Mod) -> Div {
        let row = |name: &'static str, value: String| {
            div()
                .flex()
                .gap_2()
                .child(
                    div()
                        .w(px(110.))
                        .flex_none()
                        .text_color(skin::dim())
                        .child(name),
                )
                .child(div().flex_1().min_w_0().child(value))
        };
        let game: Vec<_> = m.game.iter().map(|s| spec_text(s)).collect();
        let dlc: Vec<_> = m.dlc.iter().map(|id| dlc_name(id)).collect();
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(row("Версия", m.version.clone()))
            .when(!m.author.is_empty(), |d| {
                d.child(row("Автор", m.author.clone()))
            })
            .when(!game.is_empty(), |d| {
                d.child(row("Версия игры", game.join(", ")))
            })
            .when(!dlc.is_empty(), |d| {
                d.child(row("Нужны DLC", dlc.join(", ")))
            })
    }

    pub fn card(&self, width: Pixels, cx: &mut Context<Self>) -> impl IntoElement {
        let catalog = self.catalog.clone();
        let m = &catalog.mods[self.selected];
        let wide = width > px(700.);
        let picture_width = if wide { width * 0.48 } else { width };
        let links = [("Nexus", &m.links.nexus), ("GitHub", &m.links.github)];
        let links = links
            .into_iter()
            .filter_map(|(name, url)| Some(link(name, url.as_ref()?)));
        let about = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_4()
            .when(!m.summary.is_empty(), |d| {
                d.child(div().italic().child(m.summary.clone()))
            })
            .child(self.facts(m))
            .child(div().flex().ml(px(-7.)).children(links));
        let grid = || div().grid().grid_cols(if wide { 2 } else { 1 }).gap_2();
        let reqs: Vec<_> = m
            .reqs
            .iter()
            .enumerate()
            .map(|(i, (id, spec))| self.mention(format!("req {i}"), id, spec, cx))
            .collect();
        let conflicts: Vec<_> = m
            .conflicts
            .iter()
            .enumerate()
            .map(|(i, (id, spec, details))| {
                div()
                    .child(self.mention(format!("conflict {i}"), id, spec, cx))
                    .when_some(details.clone(), |d, why| {
                        d.child(
                            div()
                                .px(px(14.))
                                .text_sm()
                                .text_color(skin::danger())
                                .child(why),
                        )
                    })
            })
            .collect();
        div()
            .p(px(8.))
            .flex()
            .flex_col()
            .gap_5()
            .child(
                div()
                    .font_family(skin::TITLE_FONT)
                    .text_size(px(26.))
                    .line_height(px(32.))
                    .text_color(skin::title())
                    .child(m.name.clone()),
            )
            .child(
                div()
                    .flex()
                    .when(!wide, |d| d.flex_col())
                    .gap_5()
                    .children(self.pictures(m, picture_width, cx))
                    .child(about),
            )
            .when(!reqs.is_empty(), |d| {
                d.child(section("Требует").child(grid().children(reqs)))
            })
            .when(!conflicts.is_empty(), |d| {
                d.child(section("Несовместим").child(grid().children(conflicts)))
            })
            .when(!m.description.is_empty(), |d| {
                d.child(section("Описание").children(m.description.iter().map(block)))
            })
    }
}
