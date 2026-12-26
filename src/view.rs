//! Fills the window with what the state holds.
use crate::{
    Act, Art, Block, Card, HeldBack, Launcher, Mark, Notice, Owned, Page, Point, Row, Server, Shot,
    Part, Renewal, ShotRow, State, Tab, Update,
    catalog::{Block as Text, Mod, Release, dlc_name, spec_text},
    dates, game,
    jobs::{Deed, Running, Task, doubts, language},
    plan::{Held, Plan, Problem, Removed, State as Has},
    skin,
    suspects::{Suspect, suspects},
    translation::{self, State as Texts},
    versions::{compare, matches},
};
use slint::{ModelRc, SharedString, StyledText, VecModel};
use std::{cmp::{Ordering, Reverse}, iter};

/// Ids of the catalog's categories to pick and their names; the others are only among all.
const CATEGORIES: [(&str, &str, &str); 5] = [
    ("", "Все", "All"),
    ("overhaul", "Глобальные", "Overhauls"),
    ("content", "Геймплей", "Gameplay"),
    ("comfort", "Интерфейс", "Interface"),
    ("helpers", "Упрощения", "Quality of life"),
];
pub const ORDERS: [(&str, &str, &str); 3] = [
    ("popular", "популярные", "popular"),
    ("updated", "обновлённые", "updated"),
    ("name", "по алфавиту", "by name"),
];

/// Mods the most others are for or against.
pub const LARGE: [(&str, &str); 2] = [("mod_reforged", "Reforged"), ("mod_legends", "Legends")];
const DLCS: usize = 5;

/// How a mod gets along with a large one.
#[derive(Clone, Copy, PartialEq, Debug)]
enum With {
    Needs,
    Good,
    Bad,
    Unknown,
}

pub fn model<T: Clone + 'static>(items: impl IntoIterator<Item = T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from_iter(items))
}

/// The only one after a space, several each on its own line.
fn listed<T: std::fmt::Display>(names: &[T]) -> String {
    match names {
        [name] => format!(" {name}"),
        _ => names.iter().map(|name| format!("\n•  {name}")).collect(),
    }
}

pub fn part_name(id: &str, ru: bool) -> &'static str {
    match (id, ru) {
        ("text", true) => "Текст игры",
        ("text", false) => "The game's text",
        ("fonts", true) => "Шрифты",
        ("fonts", false) => "Fonts",
        (_, true) => "Названия на карте",
        (_, false) => "Names on the map",
    }
}

pub fn size_text(bytes: u64, ru: bool) -> String {
    let (kb, mb) = if ru { ("КБ", "МБ") } else { ("KB", "MB") };
    let size = bytes as f64 / 1e6;
    let text = match bytes {
        0..1_000_000 => format!("{} {kb}", bytes.div_ceil(1000)),
        1_000_000..10_000_000 => format!("{size:.1} {mb}"),
        _ => format!("{size:.0} {mb}"),
    };
    if ru { text.replace('.', ",") } else { text }
}

fn styled(block: &Text) -> StyledText {
    // Runs of one style go under the same marks: two marks in a row are another one.
    let (mut text, mut open, mut gap) = (String::new(), "", String::new());
    for (run, style) in &block.runs {
        let (style, link) = style.split_once(' ').unwrap_or((style, ""));
        let mark = match style {
            "b" => "**",
            "i" => "*",
            "bi" => "***",
            _ => "",
        };
        // Marks next to a space don't count in markdown.
        let inner = run.trim();
        if inner.is_empty() {
            gap += run;
            continue;
        }
        gap += &run[..run.len() - run.trim_start().len()];
        if mark != open {
            text += open;
        }
        text += &std::mem::take(&mut gap);
        if mark != open {
            text += mark;
            open = mark;
        }
        text += if link.is_empty() { "" } else { "[" };
        for c in inner.chars() {
            if c.is_ascii_punctuation() {
                text.push('\\');
            }
            text.push(c);
        }
        if !link.is_empty() {
            text += &format!("](<{}>)", link.replace(['<', '>'], ""));
        }
        gap += &run[run.trim_end().len()..];
    }
    text += open;
    text += &gap;
    StyledText::from_markdown(&text).unwrap_or_else(|_| {
        StyledText::from_plain_text(&block.runs.iter().map(|(t, _)| t.as_str()).collect::<String>())
    })
}

/// The text on two lines, broken after that of `marks` which is the closest to the middle.
pub fn halves(text: &str, marks: &str) -> Option<String> {
    let middle = text.chars().count() / 2;
    let chars = text.chars().zip(text.char_indices().skip(1));
    let breaks = chars.enumerate().filter(|(_, (c, (_, next)))| marks.contains(*c) && *next == ' ');
    let (_, (_, (at, _))) = breaks.min_by_key(|(i, _)| i.abs_diff(middle))?;
    Some(format!("{}\n{}", &text[..at], &text[at + 1..]))
}

fn rows<T: Clone + 'static>(items: &[T], n: usize) -> impl Iterator<Item = ModelRc<T>> {
    items.chunks(n.max(1)).map(|r| model(r.iter().cloned()))
}

/// Where the pictures of a page stand.
#[derive(Clone, Copy)]
enum Shots {
    Column,
    Page,
    Strip,
}

/// By how many times wider than high each is: narrow ones stand by twos and threes.
fn shot_rows(shapes: &[f32], place: Shots) -> Vec<ShotRow> {
    let (least, most, count) = match place {
        Shots::Column => (1., 2.2, 3),
        Shots::Page => (3., 5.4, 3),
        Shots::Strip => (5.4, 7.6, 6),
    };
    let mut rows: Vec<(Vec<i32>, f32)> = vec![];
    for (i, shape) in shapes.iter().enumerate() {
        match rows.last_mut() {
            Some((row, sum)) if row.len() < count && *sum + shape <= most => {
                row.push(i as i32);
                *sum += shape;
            }
            _ => rows.push((vec![i as i32], *shape)),
        }
    }
    let row = |(shots, sum)| ShotRow { shots: model(shots), shape: f32::max(sum, least) };
    rows.into_iter().map(row).collect()
}

fn art(m: &Mod) -> Art {
    let is_banner = m.banner.is_some();
    Art { file: m.face().unwrap_or("").into(), is_banner, titled: is_banner && m.titled }
}

/// Changes of the versions above `from`, of the last one when only our build is newer.
fn changes(m: &Mod, from: &str, ru: bool) -> Vec<Block> {
    let newer = |v: &str| compare(v, from) == Some(Ordering::Greater);
    let mut found: Vec<_> = m.changes(ru).filter(|(v, _)| newer(v)).collect();
    if found.is_empty() && !newer(&m.release.version) {
        found.extend(m.changes(ru).next());
    }
    let is_one = found.len() == 1;
    let of_version = |(version, lines): &(String, Vec<String>)| {
        let heading = (!is_one).then(|| plain("h", version));
        heading.into_iter().chain(change_lines(lines)).collect::<Vec<_>>()
    };
    found.into_iter().flat_map(of_version).collect()
}

/// Changes of all the versions told of, with the one there marked.
fn history(m: &Mod, there: Option<&str>, ru: bool) -> Vec<Block> {
    let of_version = |(version, lines): &(String, Vec<String>)| {
        let is_there = there.is_some_and(|t| compare(version, t) == Some(Ordering::Equal));
        let heading = match (is_there, ru) {
            (false, _) => version.clone(),
            (true, true) => format!("{version}, стоит сейчас"),
            (true, false) => format!("{version}, installed"),
        };
        iter::once(plain("h", &heading)).chain(change_lines(lines)).collect::<Vec<_>>()
    };
    m.changes(ru).flat_map(of_version).collect()
}

fn plain(kind: &str, text: &str) -> Block {
    Block { kind: kind.into(), text: StyledText::from_plain_text(text) }
}

fn change_lines(lines: &[String]) -> impl Iterator<Item = Block> {
    lines.iter().map(|line| {
        let title = line.len() < 40 && line.ends_with(':');
        plain(if title { "p" } else { "li" }, line)
    })
}

/// Only brings translations of other mods.
const TRANSLATIONS: &str = "mod_hackflows_translations";
/// So many mods are named in a notice.
const TOLD: usize = 6;
/// So many lines of changes are shown at once.
const CHANGES: usize = 7;

/// Whether the verb after this count is singular.
fn is_one(n: usize, ru: bool) -> bool {
    n == 1 || ru && n % 10 == 1 && n % 100 != 11
}

fn count_of_mods(n: usize, ru: bool) -> String {
    let word = match (ru, n % 10, n % 100) {
        (false, ..) if n == 1 => "mod",
        (false, ..) => "mods",
        _ if is_one(n, ru) => "мод",
        (_, 2..=4, tens) if !(12..=14).contains(&tens) => "мода",
        _ => "модов",
    };
    format!("{n} {word}")
}

/// Only the developer's mode shows them in the catalog.
fn is_cheat(m: &Mod) -> bool {
    m.category.as_deref() == Some("editors")
}

fn is_library(m: &Mod) -> bool {
    m.category.as_deref() == Some("base")
}

impl State {
    pub fn say<'a>(&self, ru: &'a str, en: &'a str) -> &'a str {
        if self.settings.ru { ru } else { en }
    }

    /// How much of how much has been downloaded.
    pub fn come_text(&self, come: u64, size: u64) -> String {
        let [come, size] = [come, size].map(|n| size_text(n, self.settings.ru));
        format!("{come} {} {size}", self.say("из", "of"))
    }

    /// Turns to a screen; new lists of the same would only make it slow.
    pub fn turn(&self, ui: &Launcher) {
        ui.set_section(self.section.into());
        self.show_page(ui);
    }

    pub fn show(&self, ui: &Launcher) {
        self.turn(ui);
        ui.set_trouble(self.trouble.as_str().into());
        ui.set_can_try_again(!self.failed.is_empty());
        self.show_home(ui);
        self.show_owned(ui);
        self.show_updates(ui);
        self.show_parts(ui);
        self.show_cards(ui);
        self.show_engine_part(ui);
    }

    fn version_there(&self, id: &str) -> String {
        let star = if self.installed.is_modified(id) { "*" } else { "" };
        self.installed.version(id).map_or(String::new(), |v| {
            format!("{v}{star}{}", self.tongue(self.installed.speaks_russian(id, &self.catalog)))
        })
    }

    /// Goes after a version in the other language than the one the user has all in.
    fn tongue(&self, in_russian: bool) -> &str {
        match in_russian {
            _ if in_russian == self.catalog.russian => "",
            true => " ru",
            false => " en",
        }
    }

    fn is_in_russian(&self, id: &str, r: &Release) -> bool {
        r.is_russian_build() || self.catalog.speaks_russian(id, Some(r))
    }

    /// Whether the release is in the language the user has all in.
    fn fits(&self, id: &str, r: &Release) -> bool {
        self.is_in_russian(id, r) == self.catalog.russian
    }

    fn told(&self, id: &str, r: &Release) -> String {
        format!("{}{}", r.version, self.tongue(self.is_in_russian(id, r)))
    }

    fn told_there(&self, id: &str) -> String {
        let version = self.installed.version(id).unwrap_or_default();
        format!("{version}{}", self.tongue(self.installed.speaks_russian(id, &self.catalog)))
    }

    /// Of a mod or a part of the translation, when something is being done with it.
    fn doing(&self, id: &str) -> Option<Act> {
        let of = |t: &Task| t.ids.iter().any(|i| i == id);
        if self.running.as_ref().is_some_and(|r| of(&r.task)) {
            return Some(Act::Busy);
        }
        self.queue.iter().chain(&self.doubted).any(of).then_some(Act::Waits)
    }

    fn act(&self, m: &Mod) -> Act {
        if let Some(act) = self.doing(&m.id) {
            return act;
        }
        match self.installed.state(m, &self.catalog) {
            _ if !self.scanned => Act::None,
            Has::Absent => Act::Install,
            Has::Installed(_) => Act::There,
            Has::Outdated(_) => Act::Update,
            Has::Incomplete(_) => Act::Repair,
        }
    }

    /// The version to put or to update to.
    fn offered<'a>(&'a self, m: &'a Mod) -> &'a Release {
        self.installed.pick(m, "", &self.catalog).unwrap_or(&m.release)
    }

    /// The mods to show and their places in the catalog.
    fn whole(&self) -> impl Iterator<Item = (usize, &Mod)> {
        self.catalog.mods.iter().enumerate().filter(|(_, m)| !m.part)
    }

    /// Why there may be nothing to show at all.
    fn silence(&self) -> Option<String> {
        let ru = self.settings.ru;
        match &self.server {
            Server::Failed(why) if self.catalog.mods.is_empty() => Some(why.text(ru)),
            _ if self.catalog.mods.is_empty() => {
                Some(self.say("Загружаю каталог…", "Loading the catalog…").into())
            }
            _ => None,
        }
    }

    /// The same of the game's folder.
    fn blindness(&self) -> Option<String> {
        let text = match &self.scan_failure {
            Some(why) => return Some(why.text(self.settings.ru)),
            _ if !self.scanned => self.say("Читаю папку игры…", "Reading the game's folder…"),
            _ if self.data.is_none() => self.say(
                "Папка игры не найдена",
                "The game isn't found",
            ),
            _ => return None,
        };
        Some(text.into())
    }

    /// How the game is, in a few short lines.
    fn summary(&self) -> Vec<String> {
        let Some(data) = &self.data else { return vec![] };
        let about = &self.about;
        let game = about.version.as_ref().map(|v| format!("{} {v}", self.say("Игра", "Game")));
        let translation = about.translation.as_ref().map(|v| {
            format!("{} {v}", self.say("русификатор", "Russian translation")).trim_end().into()
        });
        let engine = self.engine.as_ref().filter(|_| self.settings.dev);
        let engine = engine.map(|e| format!("{} {}", self.say("движок", "engine"), e.version));
        let shop = about.shop.map(String::from);
        let game: Vec<_> = [game, shop, translation, engine].into_iter().flatten().collect();
        let mut lines = vec![];
        if !game.is_empty() {
            lines.push(game.join(", "));
        }
        if !self.catalog.mods.is_empty() {
            let there = self.mods_there();
            let count = format!("{} {there}", self.say("Модов:", "Mods:"));
            let in_russian =
                |m: &Mod| !self.installed.in_english(m, &self.catalog).is_empty();
            let held: usize = match self.catalog.russian {
                true => self.held().iter().map(|h| h.newer.len()).sum(),
                false => self.whole().filter(|(_, m)| in_russian(m)).count(),
            };
            let what = match self.catalog.russian {
                true => self.say("ждут перевода:", "wait for Russian:"),
                false => self.say("на русском:", "in Russian:"),
            };
            let is_fresh = matches!(self.server, Server::Answered);
            lines.push(match self.installed.outdated(&self.catalog).is_empty() && is_fresh {
                _ if held > 0 => format!("{count}, {what} {held}"),
                true if there > 0 => {
                    format!("{count}, {}", self.say("все обновлены", "all up to date"))
                }
                _ => count,
            });
        }
        let lacks: Vec<_> = game::lacks_dlc(data).into_iter().map(dlc_name).collect();
        lines.push(match lacks.len() {
            0 => self.say("Есть все DLC", "All the DLC are there").into(),
            DLCS => self.say("Без DLC", "No DLC").into(),
            _ => format!("{} {}", self.say("Нет DLC:", "DLC lacking:"), lacks.join(", ")),
        });
        lines
    }

    fn held(&self) -> Vec<Held> {
        self.installed.held(&self.catalog)
    }

    fn modified(&self) -> &str {
        self.say("модифицированный", "modified")
    }

    /// Id of what translates the mod and is not there.
    pub fn translated_by(&self, id: &str) -> Option<String> {
        let all = self.installed.untranslated(&self.catalog);
        all.into_iter().find(|(_, ids)| ids.iter().any(|i| i == id)).map(|(by, _)| by)
    }

    /// How the mod is in the other language than the launcher, and what to press to change it.
    fn other_language(&self, m: &Mod) -> (String, &str) {
        if self.catalog.russian {
            let button = self.say("На русский", "To Russian");
            return if self.installed.in_russian(m, &self.catalog).is_some() {
                let note = self.say(
                    "на английском, есть русская сборка",
                    "in English, there is a Russian build",
                );
                (note.into(), button)
            } else if self.translated_by(&m.id).is_some() {
                let note = self.say("на английском, есть перевод", "in English, can be translated");
                (note.into(), button)
            } else if let Some(old) = self.installed.older_in_russian(m, &self.catalog) {
                let note = self.say("на английском, по-русски есть", "in English, in Russian is");
                (format!("{note} {}", old.version), button)
            } else {
                Default::default()
            };
        }
        match self.installed.in_english(m, &self.catalog).is_empty() {
            true => Default::default(),
            false => (
                self.say("на русском", "in Russian").into(),
                self.say("На английский", "To English"),
            ),
        }
    }

    /// The mods in the other language than the game's that can be in it.
    pub fn to_switch(&self) -> Vec<String> {
        let (there, catalog) = (&self.installed, &self.catalog);
        let mut ids: Vec<String> = vec![];
        for (_, m) in self.whole() {
            let more = match there.in_russian(m, catalog) {
                Some(_) => vec![m.id.clone()],
                None if there.older_in_russian(m, catalog).is_some() => vec![m.id.clone()],
                None => there.in_english(m, catalog),
            };
            ids.extend(more.into_iter().filter(|id| !ids.contains(id)).collect::<Vec<_>>());
        }
        ids
    }

    /// Of an older version of the mods put in place of the one there.
    fn danger_to_campaign(&self, ids: &[&str]) -> &str {
        let is_large = |id: &&str| {
            let category = self.catalog.get(id).and_then(|m| m.category.as_deref());
            matches!(category, Some("overhaul" | "content"))
        };
        match ids.iter().any(is_large) {
            true => self.say(
                " Начатая кампания на старой версии может не загрузиться.",
                " A campaign begun may not load with an old version.",
            ),
            false => "",
        }
    }

    fn other_way(&self) -> &str {
        match self.catalog.russian {
            true => self.say("На русский", "To Russian"),
            false => self.say("На английский", "To English"),
        }
    }

    /// What the mod waits a translation of, told at the main one for all bound with it.
    fn waiting(&self, m: &Mod, held: &[Held]) -> String {
        let is_new = |h: &&Held| h.newer.iter().any(|(id, ..)| *id == m.id);
        if let Some(h) = held.iter().find(is_new) {
            let (_, _, to) = h.newer.iter().find(|(id, ..)| *id == m.id).unwrap();
            let along = match (h.ids.len() - 1, self.settings.ru) {
                (0, _) => String::new(),
                (n, true) => {
                    let will_be = match is_one(n, true) {
                        true => "английским станет",
                        false => "английскими станут",
                    };
                    format!(", с ним {will_be} ещё {}", count_of_mods(n, true))
                }
                (n, false) => format!(", {} more become English with it", n),
            };
            let wait = self.say("пока без русского", "not in Russian yet");
            return format!("{to}{} {wait}{along}", self.tongue(false));
        }
        let Some(h) = held.iter().find(|h| h.ids[0] == m.id) else { return String::new() };
        let one = |(id, _, to): &(String, String, String)| {
            format!("{} {to}{}", self.catalog.name_of(id, self.settings.ru), self.tongue(false))
        };
        let new: Vec<_> = h.newer.iter().map(one).collect();
        format!("{} {}", self.say("ждёт перевода:", "waits for Russian:"), new.join(", "))
    }

    fn note(&self, m: &Mod, held: &[Held]) -> String {
        match self.waiting(m, held) {
            waiting if !waiting.is_empty() => waiting,
            _ if !self.other_language(m).0.is_empty() => self.other_language(m).0,
            _ if self.installed.is_modified(&m.id) => self.modified().into(),
            _ => String::new(),
        }
    }

    /// Of the mod's page: that it is in the other language.
    fn language_there(&self, m: &Mod, held: &[Held]) -> HeldBack {
        if let Some(h) = held.iter().find(|h| h.ids.contains(&m.id)) {
            return self.held_back(h);
        }
        // The update is in the right language itself.
        if self.act(m) == Act::Update && self.fits(&m.id, self.offered(m)) {
            return HeldBack::default();
        }
        let ru = self.settings.ru;
        let along = self.installed.in_english(m, &self.catalog);
        if !along.is_empty() {
            let others = along.iter().filter(|id| **id != m.id);
            let others: Vec<_> = others.map(|id| self.catalog.name_of(id, ru)).collect();
            let text = self.say("Стоит русская сборка.", "It is in Russian.");
            let text = match others.is_empty() {
                true => text.into(),
                false => {
                    let along = self.say(
                        "Вместе с ним английскими станут:",
                        "These become English along with it:",
                    );
                    format!("{text} {along}{}", listed(&others))
                }
            };
            return HeldBack {
                index: self.catalog.position(&m.id).unwrap() as i32,
                id: m.id.as_str().into(),
                text: text.into(),
                button: self.say("Перейти на английский", "Switch to English").into(),
                act: self.act(m),
            };
        }
        let (text, button) = match self.installed.in_russian(m, &self.catalog) {
            Some(r) if ru => {
                (format!("Стоит английская версия, но есть русская сборка {}.", r.version), "")
            }
            Some(r) => (format!("It is in English, there is a Russian build {}.", r.version), ""),
            None => match self.translated_by(&m.id) {
                Some(by) => {
                    let by = self.catalog.name_of(&by, ru);
                    let what =
                        self.say("Мод остаётся на английском без", "It is in English without");
                    (format!("{what} {by}."), self.say("Поставить перевод", "Install translation"))
                }
                None => {
                    let old = self.installed.older_in_russian(m, &self.catalog);
                    let Some(old) = old else { return HeldBack::default() };
                    let (there, old) = (self.told_there(&m.id), self.told(&m.id, old));
                    let text = match ru {
                        true => "Стоит английская версия, русская старше:",
                        false => "It is in English, the Russian build is older:",
                    };
                    (format!("{text} {there} → {old}.{}", self.danger_to_campaign(&[&m.id])), "")
                }
            },
        };
        let button = if button.is_empty() { self.say("На русский", "To Russian") } else { button };
        HeldBack {
            index: self.catalog.position(&m.id).unwrap() as i32,
            id: m.id.as_str().into(),
            text: text.into(),
            button: button.into(),
            act: self.act(m),
        }
    }

    fn held_back(&self, h: &Held) -> HeldBack {
        let name = |id: &str| self.catalog.name_of(id, self.settings.ru).to_string();
        let newer = h.newer.iter().map(|(id, from, to)| match h.ids.len() {
            1 => format!("{from} → {to}{}", self.tongue(false)),
            _ => format!("{} {from} → {to}{}", name(id), self.tongue(false)),
        });
        let newer: Vec<_> = newer.collect();
        let newer = match &newer[..] {
            [one] => format!("{one}, {}. ", self.say("пока без русского", "not in Russian yet")),
            _ => {
                let wait = self.say("Пока без русского:", "Not in Russian yet:");
                format!("{wait}{}\n", listed(&newer))
            }
        };
        let others = h.ids.len() - 1;
        let along = match (others, self.settings.ru) {
            (0, _) => String::new(),
            (_, true) => format!(
                "Они связаны с русской сборкой, поэтому английскими станут все сразу: {} и ещё \
                 модов: {others}.",
                name(&h.ids[0])
            ),
            (_, false) => format!(
                "They are bound to the Russian build, so all become English at once: {} and \
                 {others} more.",
                name(&h.ids[0])
            ),
        };
        let index = self.catalog.position(&h.ids[0]).unwrap();
        HeldBack {
            index: index as i32,
            id: h.ids[0].as_str().into(),
            text: format!("{newer}{along}").trim_end().into(),
            button: self.say("Перейти на английский", "Switch to English").into(),
            act: self.act(&self.catalog.mods[index]),
        }
    }

    /// But libraries.
    fn mods_there(&self) -> usize {
        let known = self.whole().filter(|(_, m)| !is_library(m));
        let known = known.filter(|(_, m)| self.installed.version(&m.id).is_some());
        known.count() + self.strangers().count()
    }

    fn show_home(&self, ui: &Launcher) {
        let ru = self.settings.ru;
        let notice = |sign: &str, title: &str, text: String, id: &str, button: &str| Notice {
            bad: sign == "warning",
            warns: sign == "english",
            sign: skin::sign(sign),
            title: title.into(),
            text: text.into(),
            id: id.into(),
            button: button.into(),
            ..Notice::default()
        };
        let points = |lines: Vec<String>| {
            model(lines.iter().map(|l| Point { text: l.into(), back: "".into() }))
        };
        let mut notices = vec![];
        match &self.renewal {
            Some(Renewal::Coming) => {
                let title = self.say("Лаунчер обновляется", "The launcher is being updated");
                let n = notice("updated", title, String::new(), "", "");
                notices.push(Notice { going: true, ..n });
            }
            Some(Renewal::Done(Ok(()))) => {
                let title = self.say("Лаунчер обновлён", "The launcher is updated");
                let text = self.say(
                    "Новая сборка заработает после перезапуска",
                    "The new build will work after a restart",
                );
                let button = self.say("Перезапустить", "Restart");
                notices.push(notice("updated", title, text.into(), "restart", button));
            }
            Some(Renewal::Done(Err(why))) => {
                let title = self.say("Лаунчер не обновился", "The launcher wasn't updated");
                let button = self.say("Повторить", "Try again");
                notices.push(notice("warning", title, why.text(ru), "renew", button));
            }
            None => {}
        }
        let is_known = self.scanned && !self.catalog.mods.is_empty();
        let is_left = |t: &&Task| {
            let plan = t.plan(self);
            let puts = !plan.put.is_empty() || !plan.files.is_empty();
            puts || !plan.take.is_empty() || plan.back.is_some()
        };
        let left: Vec<_> = self.left.iter().filter(|_| is_known).filter(is_left).collect();
        if !left.is_empty() {
            let names = left.iter().map(|t| t.name(self).to_string()).collect();
            let title = self.say("Не закончено в прошлый раз", "Not finished the last time");
            let go_on = self.say("Продолжить", "Go on");
            notices.push(Notice {
                other_id: "drop".into(),
                other: self.say("Не надо", "Forget it").into(),
                points: points(names),
                ..notice("unfinished", title, String::new(), "go on", go_on)
            });
        }
        if self.scanned && self.data.is_none() {
            let title = self.say("Папка игры не найдена", "The game isn't found");
            let button = self.say("Указать", "Set it");
            notices.push(notice("warning", title, String::new(), "settings", button));
        } else if let Some(why) = &self.scan_failure {
            let button = self.say("Настройки", "Settings");
            notices.push(notice("warning", &why.text(ru), String::new(), "settings", button));
        }
        if let Server::Failed(why) = &self.server {
            let mut text = String::new();
            if !self.catalog.mods.is_empty() {
                let day = dates::text((self.checked / 86400) as i64, ru);
                text = match ru {
                    true => format!("Каталог от {day}"),
                    false => format!("The catalog is of {day}"),
                };
            }
            let button = self.say("Повторить", "Try again");
            notices.push(notice("warning", &why.text(ru), text, "retry", button));
        }
        let mut untranslated = self.installed.untranslated(&self.catalog);
        // One that doesn't work is told of once.
        let is_broken = |id: &String| {
            let m = self.catalog.get(id);
            m.is_some_and(|m| self.act(m) == Act::Repair)
        };
        untranslated.iter_mut().for_each(|(_, ids)| ids.retain(|id| !is_broken(id)));
        untranslated.retain(|(_, ids)| !ids.is_empty());
        let mut broken: Vec<(String, Vec<&Mod>)> = vec![];
        for (_, m) in self.whole().filter(|(_, m)| self.act(m) == Act::Repair) {
            let lacks = self.lacking(m);
            match broken.iter_mut().find(|(l, _)| *l == lacks) {
                Some((_, mods)) => mods.push(m),
                None => broken.push((lacks, vec![m])),
            }
        }
        let put = self.say("Поставить", "Install");
        let subject = |ids: &[&str]| match ids {
            [id] => format!("{}{}", self.say("Мод ", ""), self.catalog.name_of(id, ru)),
            _ => count_of_mods(ids.len(), ru),
        };
        let verb = |n: usize, ru_one, ru_many, one, many| match is_one(n, ru) {
            true => self.say(ru_one, one),
            false => self.say(ru_many, many),
        };
        let stay = |n| verb(n, "остаётся", "остаются", "stays", "stay");
        let named = |ids: &[&str], more: &str| -> Vec<String> {
            let shown = if ids.len() > TOLD + 1 { TOLD } else { ids.len() };
            let name = |id: &&str| format!("{}{more}", self.catalog.name_of(id, ru));
            let mut names: Vec<_> = ids[..shown].iter().map(name).collect();
            if shown < ids.len() {
                let n = ids.len() - shown;
                names.push(if ru { format!("и ещё {n}{more}") } else { format!("{n} more{more}") });
            }
            names
        };
        // The only one is named in the title.
        let list = |ids: &[&str]| if ids.len() > 1 { named(ids, "") } else { vec![] };
        for (lacks, mods) in broken {
            let is_same = |id: &str| lacks.split(", ").any(|l| l == self.catalog.name_of(id, ru));
            let same = untranslated.iter().position(|(id, _)| is_same(id));
            // What only translates is told of by what it translates.
            let ids: Vec<_> = mods.iter().map(|m| m.id.as_str()).collect();
            let ids: Vec<_> =
                ids.into_iter().filter(|id| same.is_none() || *id != TRANSLATIONS).collect();
            let Some(first) = ids.first() else { continue };
            let fails = verb(ids.len(), "не работает", "не работают", "doesn't work", "don't work");
            let without = lacks.replace(", ", self.say(" и ", " and "));
            let without = format!("{} {without}", self.say("без", "without"));
            let title = format!("{} {fails} {without}", subject(&ids));
            let mut names = list(&ids);
            if let Some(at) = same {
                let ids = untranslated.remove(at).1;
                let ids: Vec<_> = ids.iter().map(String::as_str).collect();
                names.extend(named(&ids, self.say(": на английском", ": in English")));
            }
            let n = notice("warning", &title, String::new(), first, put);
            notices.push(Notice { points: points(names), ..n });
        }
        for (by, ids) in &untranslated {
            let ids: Vec<_> = ids.iter().map(String::as_str).collect();
            let (who, stay) = (subject(&ids), stay(ids.len()));
            let by_name = self.catalog.name_of(by, ru);
            let title = match ru {
                true => format!("{who} без {by_name} {stay} на английском"),
                false => format!("{who} {stay} in English without {by_name}"),
            };
            let n = notice("english", &title, String::new(), by, put);
            notices.push(Notice { points: points(list(&ids)), ..n });
        }
        // The fonts come along with the texts.
        let is_english = ru
            && self.data.is_some()
            && translation::state("text", &[], &self.texts) == Texts::Absent
            && !translation::files("text", self.about.version.as_deref(), &self.catalog).is_empty();
        let ids = self.to_switch();
        // To the game that isn't in Russian the mods in Russian are not all that is wrong.
        if !ids.is_empty() && !is_english {
            let ids: Vec<_> = ids.iter().map(String::as_str).collect();
            let title = match (self.catalog.russian, ru, ids.len()) {
                (true, _, 1) => format!("{} на английском", subject(&ids)),
                (true, ..) => format!("{} на английском, а есть русские сборки", subject(&ids)),
                (false, true, _) => format!("{} на русском, а игра на английском", subject(&ids)),
                (false, false, 1) => format!("{} is in Russian", subject(&ids)),
                (false, false, _) => format!("{} are in Russian", subject(&ids)),
            };
            let older = |id: &str| {
                let old = self.installed.older_in_russian(self.catalog.get(id)?, &self.catalog)?;
                Some((format!("{} →", self.told_there(id)), self.told(id, old)))
            };
            let back: Vec<_> = ids.iter().copied().filter(|id| older(id).is_some()).collect();
            let danger = self.danger_to_campaign(&back);
            let text = match (&ids[..], &back[..]) {
                ([_], [_]) => format!("Русская версия старше.{danger}"),
                ([_], _) if self.catalog.russian => "Есть русская сборка".into(),
                _ => danger.trim_start().into(),
            };
            let one = |id: &&str| {
                let name = self.catalog.name_of(id, ru);
                match older(id) {
                    Some((from, to)) => {
                        Point { text: format!("{name} {from}").into(), back: to.into() }
                    }
                    None => Point { text: name.into(), back: "".into() },
                }
            };
            // The versions that change are all told.
            let points = match back.is_empty() {
                true => points(list(&ids)),
                false => model(ids.iter().map(one)),
            };
            let n = notice("english", &title, text, "switch all", self.other_way());
            notices.push(Notice { points, ..n });
        }
        let open = self.say("Открыть папку", "Open the folder");
        let tidy = self.say("Убрать лишнее", "Put it away");
        for suspect in suspects(&self.installed) {
            let (title, text, lines, spare) = self.suspect_text(&suspect);
            let (id, button) = match spare.is_empty() {
                true => ("show data".into(), open),
                false => (format!("tidy {spare}"), tidy),
            };
            let n = notice("warning", &title, text, &id, button);
            notices.push(Notice { points: points(lines), ..n });
        }
        let version = self.about.version.as_deref();
        if is_english {
            let (title, text) = ("Игра на английском", "Русификатор не стоит.");
            notices.push(notice("english", title, text.into(), "part text", put));
        }
        let trouble = self.trouble_with_texts().filter(|t| !is_english || t.2 != "fonts");
        notices.extend(trouble.map(|(title, text, part)| {
            let has = !translation::files(part, version, &self.catalog).is_empty();
            let remove = self.say("Удалить", "Remove");
            let (does, button) = if has { ("part", put) } else { ("remove part", remove) };
            notice("warning", title, text.into(), &format!("{does} {part}"), button)
        }));
        let unpacked = self.data.as_deref().map_or(vec![], game::unpacked);
        if !unpacked.is_empty() {
            let title = match (ru, unpacked.len()) {
                (true, 1) => "Рядом с модами лежит распакованная папка",
                (true, _) => "Рядом с модами лежат распакованные папки",
                (false, 1) => "There is an unpacked folder by the mods",
                (false, _) => "There are unpacked folders by the mods",
            };
            let dirs: Vec<_> = unpacked.iter().map(|d| format!("data/{d}")).collect();
            let why = self.say(
                "Игра берёт файлы оттуда, а не из модов. Если вы не клали их нарочно, удалите.",
                "The game takes files from there over those of mods. Delete it unless you mean it.",
            );
            let text = format!("{}. {why}", dirs.join(", "));
            notices.push(notice("warning", title, text, "show data", open));
        }
        for (id, with, text) in self.clashes() {
            let remove = |id: &str| {
                let name = self.catalog.name_of(id, ru);
                (format!("remove {id}"), format!("{} {name}", self.say("Удалить", "Remove")))
            };
            let ((id, button), (other_id, other)) = (remove(&id), remove(&with));
            let (other_id, other) = (other_id.into(), other.into());
            let n = notice("warning", &text, String::new(), &id, &button);
            notices.push(Notice { other_id, other, ..n });
        }
        if let Some(Running { task, comes: true, .. }) = &self.running {
            let outdated = self.installed.outdated(&self.catalog);
            // An update tells of itself.
            if !task.ids.iter().any(|id| outdated.contains(&id.as_str())) {
                let asked = |id: &str| match task.deed {
                    Deed::Russian | Deed::English => id == "switch all",
                    Deed::PutPart => id == format!("part {}", task.ids[0]),
                    _ => task.ids.iter().any(|i| i == id),
                };
                notices.retain(|n| !asked(&n.id));
                let what = self.say("Скачивается", "Downloading");
                let title = format!("{what}: {}", task.name(self));
                let id = format!("cancel {}", task.ids[0]);
                let button = self.say("Отменить", "Cancel");
                let n = notice("updated", &title, String::new(), &id, button);
                notices.insert(0, Notice { coming: true, ..n });
            }
        }
        ui.set_notices(model(notices));
        ui.set_summary(model(self.summary().iter().map(|line| line.as_str().into())));
    }

    /// What is wrong with the game's translation and its fonts and which part mends it.
    fn trouble_with_texts(&self) -> Option<(&str, &str, &'static str)> {
        self.data.as_ref()?;
        let state = |part| {
            let files = translation::files(part, self.about.version.as_deref(), &self.catalog);
            (translation::state(part, &files, &self.texts), files)
        };
        let ((text, texts), (fonts, files)) = (state("text"), state("fonts"));
        if files.is_empty() {
            return None;
        }
        if translation::is_of_another(&texts, &self.texts, &self.catalog) {
            return Some((
                self.say(
                    "Русификатор от другой версии игры",
                    "The Russian translation is of another version of the game",
                ),
                self.say(
                    "Он подменяет скрипты игры старыми, бывают ошибки и вылеты.",
                    "It puts old scripts over the game's, which may cause errors and crashes.",
                ),
                "text",
            ));
        }
        match fonts {
            Texts::Absent => Some((
                self.say("В игре не хватает шрифтов", "The game lacks fonts"),
                self.say(
                    "Они должны лежать в папке data/gfx/fonts.",
                    "They should be in the folder data/gfx/fonts.",
                ),
                "fonts",
            )),
            Texts::Other if text != Texts::Absent => Some((
                self.say("Русификатору нужны свои шрифты", "The translation needs its own fonts"),
                self.say(
                    "С обычными русский текст мельче и съезжает.",
                    "With the usual ones Russian text is smaller and out of place.",
                ),
                "fonts",
            )),
            _ => None,
        }
    }

    fn is_open(&self, m: &Mod) -> bool {
        self.settings.dev || !is_cheat(m)
    }

    fn show_engine_part(&self, ui: &Launcher) {
        ui.set_dev(self.settings.dev);
        let offered = self.engine_offered.as_ref();
        let state = match (&self.engine, offered) {
            _ if !self.engine_trouble.is_empty() => self.engine_trouble.clone(),
            (Some(e), _) => format!("{} {}", self.say("Стоит", "Installed"), e.version),
            (None, Some(b)) => {
                let size = size_text(b.file.size, self.settings.ru);
                format!("{}, {} {}, {size}", self.say("Не стоит", "Not installed"),
                    self.say("есть", "there is"), b.version)
            }
            (None, None) => {
                self.say("Для этой системы сборки нет", "There is no build for this system").into()
            }
        };
        let button = match (&self.engine, offered) {
            (_, None) => "",
            (None, _) => self.say("Поставить", "Install"),
            (Some(e), Some(b)) if e.sha256 != b.file.sha256 => self.say("Обновить", "Update"),
            _ => "",
        };
        let act = match (&self.engine_coming, &self.engine) {
            (Some(_), _) => Act::Busy,
            (_, Some(_)) => Act::There,
            _ => Act::Install,
        };
        ui.set_engine(Part {
            id: "engine".into(),
            name: "modern-bb-engine".into(),
            text: self.say(
                "Новый движок игры. Пока он стоит, «Играть» запускает его.",
                "A new engine of the game. While it is installed, Play runs it.",
            ).into(),
            state: state.into(),
            bad: !self.engine_trouble.is_empty(),
            act,
            button: button.into(),
            removable: self.engine.is_some(),
        });
    }

    fn show_parts(&self, ui: &Launcher) {
        let version = self.about.version.as_deref();
        let bad = self.trouble_with_texts().map(|t| t.2);
        let parts = translation::PARTS.map(|id| {
            let files = translation::files(id, version, &self.catalog);
            let there = match translation::state(id, &files, &self.texts) {
                // There is none for this version to compare with.
                Texts::There if bad == Some(id) => Texts::Other,
                there => there,
            };
            let size = files.iter().map(|f| f.size).sum();
            let size = size_text(size, self.settings.ru);
            let label = self.about.translation.as_ref().filter(|_| id == "text");
            let label = label.map_or(String::new(), |v| format!(" {v}"));
            let is_offered = !files.is_empty();
            let state = match (&there, id) {
                _ if self.data.is_none() => self.blindness().unwrap_or_default(),
                (Texts::Absent, _) if !is_offered => match version {
                    _ if self.catalog.mods.is_empty() => self.silence().unwrap_or_default(),
                    Some(v) if self.settings.ru => format!("Для игры {v} пока нет"),
                    _ => self.say("Пока нет", "There is none yet for this game").into(),
                },
                (Texts::Absent, "fonts") => {
                    format!("{}, {size}", self.say("Не хватает", "Lacking"))
                }
                (Texts::Absent, _) => {
                    format!("{}, {size}", self.say("Не стоит", "Not installed"))
                }
                (Texts::There, "fonts") => self.say("Стоят", "Installed").into(),
                (Texts::There, _) => format!("{}{label}", self.say("Стоит", "Installed")),
                (Texts::Other, "fonts") => {
                    self.say("Стоят другие", "There are other ones").into()
                }
                (Texts::Other, _) => {
                    let other = self.say("не для этой версии игры", "not for this game version");
                    format!("{}{label}, {other}", self.say("Стоит", "Installed"))
                }
            };
            let act = self.doing(id).unwrap_or(match there {
                Texts::There => Act::There,
                _ => Act::Install,
            });
            let button = match there {
                Texts::There => "",
                _ if !is_offered || self.data.is_none() => "",
                Texts::Absent => self.say("Поставить", "Install"),
                Texts::Other => self.say("Заменить", "Replace"),
            };
            Part {
                id: id.into(),
                name: part_name(id, self.settings.ru).into(),
                text: self.part_text(id).into(),
                state: state.into(),
                bad: bad == Some(id),
                act,
                button: button.into(),
                removable: id != "fonts" && there != Texts::Absent,
            }
        });
        ui.set_parts(model(parts));
        let lacks = self.data.as_deref().map_or(vec![], game::lacks_dlc);
        let told = match lacks.is_empty() {
            true => self.say("Перевод самой игры от ZoG Forum Team.",
                "The game itself in Russian, by ZoG Forum Team."),
            false => self.say(
                "Перевод самой игры от ZoG Forum Team. Ему нужны все DLC, а у вас есть не все.",
                "The game itself in Russian, by ZoG Forum Team. It needs all the DLC, and you \
                 don't have them all.",
            ),
        };
        ui.set_translation(told.into());
    }

    fn part_text(&self, id: &str) -> &str {
        match id {
            "text" => self.say(
                "Меню, события, навыки, предметы. Нужные шрифты поставятся вместе с ним.",
                "Menus, events, skills, items. The fonts it needs come along.",
            ),
            "fonts" => self.say(
                "Файлы самой игры, поэтому удалить их нельзя. Без них текст мельче и съезжает.",
                "Files of the game itself, so they can't be removed. Without them text is \
                 smaller and out of place.",
            ),
            _ => self.say(
                "Названия городов, земель и отрядов на карте мира. Ставьте и убирайте только \
                 перед новой кампанией: начатая может испортиться. С Legends часть названий \
                 останется на английском.",
                "Names of towns, lands and parties on the world map. Install and remove it only \
                 before a new campaign: one begun may break. With Legends some names stay \
                 in English.",
            ),
        }
    }

    /// Names of what the mod needs and the game's folder lacks.
    fn lacking(&self, m: &Mod) -> String {
        let plan = Plan::install(&[&m.id], &self.installed, &self.catalog);
        let names = plan.put.iter().map(|p| {
            let name = self.catalog.mods[p.index].name(self.settings.ru);
            // There is one, but too old.
            let id = &self.catalog.mods[p.index].id;
            p.from.as_ref().map_or(name.into(), |_| format!("{name} {}", self.told(id, &p.release)))
        });
        names.collect::<Vec<_>>().join(", ")
    }

    /// What is wrong, what to do with it, also point by point, and the zips to take away, with
    /// slashes between.
    fn suspect_text(&self, suspect: &Suspect) -> (String, String, Vec<String>, String) {
        let ru = self.settings.ru;
        let name = |id: &String| {
            let own = self.installed.name_of(id).filter(|_| self.catalog.get(id).is_none());
            own.unwrap_or(self.catalog.name_of(id, ru)).to_string()
        };
        let one = |r: String, e: String| if ru { r } else { e };
        match suspect {
            Suspect::Copies { id, keep, extra } => {
                let differ = extra.iter().any(|(_, v)| *v != keep.1);
                let told = |what: &str, (zip, v): &(String, String)| {
                    let tongue = self.tongue(self.installed.is_zip_in_russian(id, zip));
                    match (differ, ru) {
                        (true, true) => format!("{what} версию {v}{tongue}: {zip}"),
                        (true, false) => format!("{what} version {v}{tongue}: {zip}"),
                        (false, _) => format!("{what} {zip}"),
                    }
                };
                let id = name(id);
                let mut points = vec![told(self.say("Оставить", "Keep"), keep)];
                let gone = self.say("Убрать", "Put away");
                points.extend(extra.iter().map(|e| told(gone, e)));
                let title = match extra.len() {
                    1 => one(format!("Мод {id} стоит дважды"), format!("{id} is there twice")),
                    n => one(
                        format!("Мод {id} стоит несколько раз"),
                        format!("{id} is there {} times", n + 1),
                    ),
                };
                let spare: Vec<_> = extra.iter().map(|(zip, _)| zip.as_str()).collect();
                (title, String::new(), points, spare.join("/"))
            }
            Suspect::Alike { zips } => {
                let title = self.say("Похоже на копии одного мода", "These look like one mod");
                let why = self.say("Если это так, оставьте один файл.", "If so, keep one file.");
                (title.into(), why.into(), zips.clone(), String::new())
            }
            Suspect::Inside { id, zip, within } => {
                let (id, within) = (name(id), within.join(", "));
                let title = one(format!("Мод {id} стоит дважды"), format!("{id} is there twice"));
                let text = one(
                    format!("Он уже есть внутри {within}, отдельный {zip} не нужен"),
                    format!("It comes in {within}, {zip} isn't needed"),
                );
                (title, text, vec![], zip.clone())
            }
            Suspect::Mixed { ids, zips: [a, b] } => {
                let ids: Vec<_> = ids.iter().map(name).collect();
                let of = if ids.len() == 1 { listed(&ids) } else { String::new() };
                let title = one(
                    format!("Два архива с разными версиями{}", of.replacen(' ', ": ", 1)),
                    match of.is_empty() {
                        true => "Two zips with different versions of the same mods".into(),
                        false => format!("Two zips with different versions of{of}"),
                    },
                );
                let text = self.say(
                    "Игра перемешает их файлы, оставьте один из архивов.",
                    "The game will mix their files, keep one of them.",
                );
                let text = match ids.len() {
                    1 => text.into(),
                    _ => format!("{}{}\n{text}", self.say("В обоих:", "In both:"), listed(&ids)),
                };
                (title, text, vec![a.clone(), b.clone()], String::new())
            }
        }
    }

    /// Of the mods there with each other: ids of both and what is wrong.
    fn clashes(&self) -> Vec<(String, String, String)> {
        let mods = self.whole().filter(|(_, m)| self.installed.version(&m.id).is_some());
        let ids: Vec<_> = mods.map(|(_, m)| m.id.as_str()).collect();
        let plan = Plan::install(&ids, &self.installed, &self.catalog);
        let clashes = plan.problems.clone().into_iter();
        // Libraries of a mod clash along with it.
        let is_main =
            |id: &str| self.catalog.get(id).is_none_or(|m| m.category.as_deref() != Some("base"));
        let mut found: Vec<(String, String, String)> = vec![];
        for p in clashes {
            let Problem::Conflict { id, with, .. } = &p else { continue };
            // Both may tell of it.
            let is_told = found.iter().any(|(a, b, _)| (a, b) == (with, id));
            if is_main(id) && is_main(with) && !is_told {
                found.push((id.clone(), with.clone(), self.problem_text(&p, &plan)));
            }
        }
        found
    }

    pub fn show_owned(&self, ui: &Launcher) {
        let (ru, query) = (self.settings.ru, ui.get_owned_query().to_lowercase());
        let held = self.held();
        let waits = |m: &Mod| {
            !self.waiting(m, &held).is_empty() || !self.other_language(m).0.is_empty()
        };
        let switch = |m: &Mod| match self.waiting(m, &held).is_empty() {
            // The update is in the right language itself.
            true if self.act(m) == Act::Update && self.fits(&m.id, self.offered(m)) => "",
            true => self.other_language(m).1,
            false => self.say("На английский", "To English"),
        };
        let owned = |(i, m): (usize, &Mod)| {
            let act = self.act(m);
            let version = self.installed.version(&m.id).unwrap_or_default();
            // The version stays when only a part or our build of it is newer.
            let offered = self.offered(m);
            let new = held.iter().flat_map(|h| &h.newer).find(|(id, ..)| *id == m.id);
            let older = self.installed.older_in_russian(m, &self.catalog);
            let (newer, costly) = match (act, new, older) {
                (Act::Update, ..) if *version == offered.version => {
                    (self.say("есть новее", "updated").into(), false)
                }
                (Act::Update, ..) => (self.told(&m.id, offered), false),
                (Act::There, Some((.., to)), _) => (format!("{to}{}", self.tongue(false)), true),
                (Act::There, _, Some(old)) => (self.told(&m.id, old), true),
                _ => (String::new(), false),
            };
            let trouble = match act {
                Act::Repair => {
                    format!("{} {}", self.say("не работает без", "needs"), self.lacking(m))
                }
                _ => String::new(),
            };
            Owned {
                index: i as i32,
                id: m.id.as_str().into(),
                switch: switch(m).into(),
                name: m.name(ru).into(),
                version: self.told_there(&m.id).into(),
                newer: newer.into(),
                costly,
                note: self.note(m, &held).into(),
                warns: waits(m),
                trouble: trouble.into(),
                gone: "".into(),
                art: art(m),
                act,
            }
        };
        let there = |m: &Mod| self.installed.version(&m.id).is_some() && m.matches(&query);
        let mut mods: Vec<_> = self.whole().filter(|(_, m)| there(m)).collect();
        let rank = |m: &Mod| match self.act(m) {
            Act::Repair => 0,
            _ if waits(m) => 1,
            Act::Update => 2,
            _ => 3,
        };
        mods.sort_by_cached_key(|(_, m)| (rank(m), m.name(ru).to_lowercase()));
        // One with a problem isn't hidden among the folded.
        let (libraries, mods): (Vec<_>, Vec<_>) =
            mods.into_iter().partition(|(_, m)| is_library(m) && rank(m) > 1);
        let strangers = self.strangers().filter(|s| s.name.to_lowercase().contains(&query));
        let strangers: Vec<_> = strangers.collect();
        let finds = |o: &Owned| match o.index {
            -1 => o.name.to_lowercase().contains(&query),
            i => self.catalog.mods[i as usize].matches(&query),
        };
        let gone: Vec<_> = self.gone().into_iter().filter(finds).collect();
        let empty = mods.is_empty() && libraries.is_empty() && strangers.is_empty();
        let empty = empty && gone.is_empty();
        let nothing = match () {
            _ if !empty => String::new(),
            _ if !query.is_empty() => self.say("Ничего не нашлось", "Nothing found").into(),
            _ => self.blindness().unwrap_or(self.say("Модов пока нет", "No mods yet").into()),
        };
        let (way, way_name) = match () {
            _ if !empty || !query.is_empty() || !self.scanned => ("", ""),
            _ if self.data.is_none() => {
                ("settings", self.say("Указать папку", "Set the folder"))
            }
            _ => ("catalog", self.say("Открыть каталог", "Open the catalog")),
        };
        ui.set_no_owned_way(way.into());
        ui.set_no_owned_button(way_name.into());
        ui.set_installed(self.mods_there() as i32);
        let mods: Vec<_> = mods.into_iter().map(owned).collect();
        ui.set_owned_doubled(mods.iter().any(|o| o.act == Act::Update && !o.switch.is_empty()));
        ui.set_owned(model(mods));
        ui.set_libraries(model(libraries.into_iter().map(owned)));
        ui.set_strangers(model(strangers));
        ui.set_gone(model(gone));
        let all = match (self.to_switch().len(), self.catalog.russian) {
            (0 | 1, _) => "",
            (_, true) => self.say("Все на русский", "All to Russian"),
            _ => self.say("Все на английский", "All to English"),
        };
        ui.set_switch_all(all.into());
        ui.set_no_owned(nothing.into());
    }

    /// What the catalog lacks: mods by the names they register with, and other zips.
    fn strangers(&self) -> impl Iterator<Item = Owned> {
        let one = |name: &str, version: &str| Owned {
            index: -1,
            name: name.into(),
            version: version.into(),
            ..Owned::default()
        };
        let met = self.installed.strangers(&self.catalog).into_iter().map(move |k| {
            let own = self.installed.name_of(&k.0);
            one(own.unwrap_or(self.catalog.name_of(&k.0, self.settings.ru)), &k.1)
        });
        met.chain(self.installed.unknown.iter().map(move |z| one(&z.name, "")))
    }

    pub fn removed(&self) -> Vec<Removed> {
        self.installed.removed(&self.kept, &self.catalog)
    }

    fn note_of_removed(&self, r: &Removed) -> String {
        let mut notes = vec![];
        if r.modified {
            notes.push(self.modified().to_string());
        }
        let with = r.mods.iter().map(|(id, _)| id).filter(|id| {
            **id != r.id && !self.catalog.get(id).is_some_and(|m| m.part)
        });
        match (with.count(), self.settings.ru) {
            (0, _) => {}
            (n, true) => notes.push(format!("в архиве ещё {}", count_of_mods(n, true))),
            (n, false) => notes.push(format!("{} more in the zip", n)),
        }
        let has_russian = self.catalog.get(&r.id).is_some_and(|m| m.russian_build().is_some());
        let now = self.installed.version(&r.id);
        // The language, told of here or at the one there, is how they differ.
        let differs = has_russian && r.in_russian != self.installed.is_in_russian(&r.id);
        if let Some(now) = now.filter(|now| !differs || *now != r.version) {
            let by_modified = !r.modified && self.installed.is_modified(&r.id);
            let there = self.told_there(&r.id);
            notes.push(match (now == r.version, self.settings.ru) {
                (true, true) if by_modified => "заменён модифицированным".into(),
                (true, false) if by_modified => "replaced by a modified one".into(),
                (true, true) => "заменён другой сборкой".into(),
                (true, false) => "replaced by another build".into(),
                (false, true) => format!("сейчас стоит {there}"),
                (false, false) => format!("now there is {there}"),
            });
        }
        notes.join(", ")
    }

    /// Those that can be put back, by name.
    fn gone(&self) -> Vec<Owned> {
        let one = |r: Removed| {
            let index = self.catalog.position(&r.id);
            let m = index.map(|i| &self.catalog.mods[i]);
            let name = match m {
                None if !r.name.is_empty() => &r.name,
                _ => self.catalog.name_of(&r.id, self.settings.ru),
            };
            Owned {
                index: index.map_or(-1, |i| i as i32),
                name: name.into(),
                version: match m {
                    Some(_) => format!("{}{}", r.version, self.tongue(r.in_russian)).into(),
                    None => r.version.as_str().into(),
                },
                note: self.note_of_removed(&r).into(),
                art: m.map(art).unwrap_or_default(),
                act: m.map_or(Act::None, |m| self.act(m)),
                gone: format!("{}/{}", r.id, language(r.in_russian)).into(),
                ..Owned::default()
            }
        };
        let mut gone: Vec<_> = self.removed().into_iter().map(one).collect();
        gone.sort_by_key(|o| o.name.to_lowercase());
        gone
    }

    /// What else the plan of an update changes.
    fn along(&self, m: &Mod, plan: &Plan) -> String {
        let is_its = |id: &str| id == m.id || self.catalog.parts(m).any(|p| p.id == id);
        let others = plan.put.iter().filter(|p| !is_its(&self.catalog.mods[p.index].id));
        let others = others.filter_map(|p| {
            let name = self.catalog.mods[p.index].name(self.settings.ru);
            let (id, to) = (&self.catalog.mods[p.index].id, &p.release.version);
            match &p.from {
                Some(from) if from == to => None,
                Some(_) => {
                    let from = self.told_there(id);
                    Some(format!("{name} {from} → {}", self.told(id, &p.release)))
                }
                None => Some(format!("{name} {}", self.told(id, &p.release))),
            }
        });
        let others: Vec<_> = others.collect();
        match others.is_empty() {
            true => String::new(),
            false => format!("{}{}", self.say("Вместе с ним:", "Along with it:"), listed(&others)),
        }
    }

    fn show_updates(&self, ui: &Launcher) {
        let ru = self.settings.ru;
        let outdated =
            |m: &Mod| matches!(self.installed.state(m, &self.catalog), Has::Outdated(_));
        let update = |(i, m): (usize, &Mod)| {
            let from = self.installed.version(&m.id).unwrap_or_default();
            let to = self.offered(m);
            let versions = match *from == to.version {
                true => self.told(&m.id, to),
                false => format!("{} → {}", self.told_there(&m.id), self.told(&m.id, to)),
            };
            let mut changes = changes(m, from, ru);
            if changes.is_empty() {
                let none = self.say(
                    "Что изменилось, автор не написал.",
                    "The author doesn't tell what has changed.",
                );
                let text = StyledText::from_plain_text(none);
                changes.push(Block { kind: "p".into(), text });
            }
            // A line or two aren't worth folding.
            let shown = if changes.len() > CHANGES + 2 { CHANGES } else { changes.len() };
            let more = changes.split_off(shown);
            let plan = Plan::install(&[&m.id], &self.installed, &self.catalog);
            let warnings = doubts(&plan, std::slice::from_ref(&m.id), self);
            Update {
                along: self.along(m, &plan).into(),
                warnings: model(warnings.iter().map(|w| w.as_str().into())),
                index: i as i32,
                name: m.name(ru).into(),
                versions: versions.into(),
                art: art(m),
                act: self.act(m),
                changes: model(changes),
                more: model(more),
            }
        };
        ui.set_updates(model(self.whole().filter(|(_, m)| outdated(m)).map(update)));
    }

    pub fn show_cards(&self, ui: &Launcher) {
        let (ru, query) = (self.settings.ru, ui.get_query());
        let is_in = |tab: &str, m: &Mod| tab.is_empty() || m.category.as_deref() == Some(tab);
        let base = self.base();
        // A search finds the others too, with a mark.
        let is_for = |m: &Mod| !query.is_empty() || self.is_for(m, base);
        let is_there = |m: &Mod| {
            self.installed.version(&m.id).is_some() && !self.just_put.contains(&m.id)
        };
        // Mods bring the libraries they need, nobody chooses them.
        let is_wanted = |m: &Mod| self.is_open(m) && (!query.is_empty() || !is_library(m));
        let by = Some(&self.by).filter(|by| !by.is_empty() && query == by.as_str());
        let is_found = |m: &Mod| by.map_or_else(|| m.matches(&query), |by| m.is_by(by));
        let found = self.whole().filter(|(_, m)| is_found(m) && is_for(m) && is_wanted(m));
        let found: Vec<_> = found.collect();
        let count = |tab: &str| {
            let of_it = found.iter().filter(|(_, m)| is_in(tab, m));
            of_it.filter(|(_, m)| self.settings.show_there || !is_there(m)).count() as i32
        };
        let cheats = [("editors", "Читы", "Cheats")];
        let cheats = cheats.into_iter().filter(|_| self.settings.dev);
        ui.set_tabs(model(CATEGORIES.into_iter().chain(cheats).map(|(id, ru, en)| Tab {
            id: id.into(),
            name: self.say(ru, en).into(),
            count: count(id),
        })));
        let shown = found.into_iter().filter(|(_, m)| is_in(&self.tab, m));
        let (there, mut shown): (Vec<_>, Vec<_>) = shown.partition(|(_, m)| is_there(m));
        ui.set_there(there.len() as i32);
        let hides = !self.settings.show_there && !there.is_empty();
        if !hides {
            shown.extend(there);
            shown.sort_by_key(|(i, _)| *i);
        }
        // Everything needs libraries.
        match self.order {
            "updated" => shown.sort_by_key(|(_, m)| Reverse(&m.updated)),
            "name" => shown.sort_by_key(|(_, m)| m.name(ru).to_lowercase()),
            _ => shown.sort_by_key(|(_, m)| (is_library(m), Reverse(m.logs))),
        }
        let marks = shown.iter().map(|(_, m)| self.base_mark(m, base)).collect::<Vec<_>>();
        let cards = shown.into_iter().zip(marks).map(|((i, m), (mark, kind))| Card {
            mark: mark.into(),
            mark_kind: kind.into(),
            index: i as i32,
            name: m.name(ru).into(),
            date: dates::of_iso(&m.updated, ru)
                .filter(|_| self.order == "updated")
                .unwrap_or_default()
                .into(),
            authors: model(m.authors().map(SharedString::from)),
            summary: m.release.broken.as_deref().unwrap_or(m.summary(ru)).into(),
            broken: m.release.broken.is_some(),
            art: art(m),
            act: self.act(m),
            version: self.version_there(&m.id).into(),
        });
        let cards: Vec<_> = cards.collect();
        let none = || match hides {
            true => self.say("Здесь всё уже установлено", "All of these are there").to_string(),
            false => self.say("Ничего не нашлось", "Nothing found").to_string(),
        };
        let nothing = cards.is_empty().then(|| self.silence().unwrap_or_else(none));
        ui.set_found(cards.len() as i32);
        ui.set_shows_there(self.settings.show_there);
        let listed = self.whole().filter(|(_, m)| self.is_open(m) && !is_library(m));
        ui.set_listed(listed.count() as i32);
        ui.set_no_cards(nothing.unwrap_or_default().into());
        ui.set_failed(self.catalog.mods.is_empty() && matches!(self.server, Server::Failed(_)));
        ui.set_rows(model(rows(&cards, ui.get_columns() as usize).map(|cards| Row { cards })));
        ui.set_tab(self.tab.as_str().into());
        ui.set_orders(model(ORDERS.map(|(id, ru, en)| Tab {
            id: id.into(),
            name: self.say(ru, en).into(),
            count: 0,
        })));
        ui.set_order(self.order.into());
        let vanilla = [("", self.say("Ванила", "Vanilla"))];
        let bases = vanilla.into_iter().chain(LARGE.iter().copied());
        let tab = |(id, name): (&str, &str)| Tab { id: id.into(), name: name.into(), count: 0 };
        ui.set_bases(model(bases.map(tab)));
        ui.set_base(base.into());
    }

    /// Of the version to put, for those who want it in Russian.
    fn language(&self, m: &Mod) -> Option<String> {
        let russian = m.release.russian.as_ref().filter(|_| self.catalog.russian)?;
        let text = if russian.machine { "машинный перевод" } else { "на русском" };
        let is_newer = |v: &&str| compare(v, &m.release.version) == Some(Ordering::Greater);
        let newer = m.others.iter().map(|r| r.version.as_str()).find(is_newer);
        Some(match newer {
            Some(v) => format!("{text}, новая {v} en ещё не переведена"),
            None => text.into(),
        })
    }

    /// How a mod gets along with one of `LARGE`.
    /// The mod's version for a large one.
    fn instead(&self, m: &Mod, large: &str) -> Option<&Mod> {
        self.catalog.get(m.instead.get(large.trim_start_matches("mod_"))?)
    }

    fn with_large(&self, m: &Mod, id: &str) -> With {
        // A conflict with only old versions is of no matter to those having a newer one.
        let is_against = |a: &Mod, b: &Mod| {
            let mut all = a.release.conflicts.iter().filter(|(id, ..)| *id == b.id);
            all.any(|(_, spec, _)| matches(&b.release.version, spec) != Some(false))
        };
        if self.instead(m, id).is_some() {
            return With::Bad;
        }
        let known = if id == LARGE[0].0 { m.fits.reforged } else { m.fits.legends };
        match self.catalog.get(id) {
            _ if self.catalog.needs(m, id) => With::Needs,
            Some(large) if is_against(m, large) || is_against(large, m) => With::Bad,
            _ => known.map_or(With::Unknown, |good| if good { With::Good } else { With::Bad }),
        }
    }

    /// What the catalog is shown for, one of `LARGE` or "": as picked, else what is in the game.
    fn base(&self) -> &'static str {
        let there = || LARGE.iter().find(|(id, _)| self.installed.version(id).is_some());
        self.base.unwrap_or_else(|| there().map_or("", |l| l.0))
    }

    /// Whether to offer the mod to those who play `base`.
    fn is_for(&self, m: &Mod, base: &str) -> bool {
        m.id == base
            || LARGE.iter().all(|(id, _)| match self.with_large(m, id) {
                With::Needs => *id == base,
                With::Bad => *id != base,
                _ => base.is_empty() || m.id != *id,
            })
    }

    /// Of a mod shown to those who play `base`: the text and "good", "bad" or "unknown".
    fn base_mark(&self, m: &Mod, base: &str) -> (String, &'static str) {
        let name_of = |id: &str| LARGE.iter().find(|l| l.0 == id).map_or("", |l| l.1);
        let other = LARGE.iter().find(|(id, _)| *id != base && self.catalog.needs(m, id));
        if let Some((_, name)) = other {
            return (format!("{} {name}", self.say("для", "for")), "bad");
        }
        if base.is_empty() || m.id == base || m.category.as_deref() == Some("base") {
            return Default::default();
        }
        match self.with_large(m, base) {
            With::Needs | With::Good => (name_of(base).into(), "good"),
            With::Bad => (name_of(base).into(), "bad"),
            With::Unknown => (format!("{}?", name_of(base)), "unknown"),
        }
    }

    fn marks(&self, m: &Mod) -> Vec<Mark> {
        let mark = |good, text: &str| Mark { good, text: text.into(), id: "".into() };
        let mut marks = vec![];
        marks.extend(self.language(m).map(|text| mark(true, &text)));
        for (id, name) in LARGE {
            if let Some(other) = self.instead(m, id) {
                let text = match self.settings.ru {
                    true => format!("для {name} есть отдельная версия"),
                    false => format!("there is a version for {name}"),
                };
                marks.push(Mark { id: other.id.as_str().into(), ..mark(true, &text) });
                continue;
            }
            marks.extend(match self.with_large(m, id) {
                With::Needs => Some(mark(true, &format!("{} {name}", self.say("для", "for")))),
                With::Bad => Some(mark(false, name)),
                With::Good => Some(mark(true, name)),
                With::Unknown => None,
            });
        }
        marks.extend(m.fits.add.map(|good| match good {
            true => mark(true, self.say("в начатую кампанию", "in a started campaign")),
            false => mark(false, self.say("только в новую кампанию", "a new campaign only")),
        }));
        marks.extend(m.fits.remove.map(|good| match good {
            true => mark(true, self.say("можно убрать", "can be removed")),
            false => mark(false, self.say("убрать нельзя", "can't be removed")),
        }));
        let dlc: Vec<_> = m.release.dlc.iter().map(|id| dlc_name(id)).collect();
        match dlc.len() {
            0 => {}
            DLCS => marks.push(mark(true, self.say("нужны все DLC", "needs all the DLC"))),
            _ => {
                let needs = self.say("нужно", "needs");
                marks.push(mark(true, &format!("{needs} {}", dlc.join(", "))));
            }
        }
        marks
    }

    fn trouble_of(&self, m: &Mod) -> String {
        if let Some(why) = &m.release.broken {
            let what = self.say("Не ставьте эту версию:", "Don't use this version:");
            return format!("{what} {why}");
        }
        if self.act(m) != Act::Repair {
            return String::new();
        }
        let lacks = self.lacking(m);
        match self.settings.ru {
            true => format!("Мод не работает без {lacks}. «Починить» поставит всё, что нужно."),
            false => format!("Doesn't work without {lacks}. Repair installs all it needs."),
        }
    }

    fn show_page(&self, ui: &Launcher) {
        let id = self.path.last().and_then(|id| self.catalog.position(id));
        ui.set_page_open(id.is_some());
        let Some(index) = id else { return };
        let (m, ru) = (&self.catalog.mods[index], self.settings.ru);
        let shots = m.images.iter().map(|(file, w, h)| Shot {
            file: file.into(),
            width: *w as f32,
            height: *h as f32,
        });
        let shots: Vec<_> = shots.collect();
        let shapes: Vec<_> = shots.iter().map(|s| s.width / s.height).collect();
        let is_told = !m.description(ru).is_empty();
        let wide = if is_told { Shots::Strip } else { Shots::Page };
        let url = |u: &Option<String>| -> SharedString { u.as_deref().unwrap_or("").into() };
        let (offered, there) = (self.offered(m), self.installed.version(&m.id));
        ui.set_page(Page {
            held: self.language_there(m, &self.held()),
            index: index as i32,
            name: m.name(ru).into(),
            summary: m.summary(ru).into(),
            original: if m.name(ru) == m.name(false) { "" } else { m.name(false) }.into(),
            offered: match there == Some(&offered.version) {
                true => "".into(),
                false => self.told(&m.id, offered).into(),
            },
            authors: model(m.authors().map(SharedString::from)),
            broken: self.trouble_of(m).into(),
            art: art(m),
            act: self.act(m),
            version: self.version_there(&m.id).into(),
            marks: model(self.marks(m)),
            blocks: model(m.description(ru).iter().map(|b| Block {
                kind: b.kind.as_str().into(),
                text: styled(b),
            })),
            changes: model(history(m, there, ru)),
            news: there.is_some_and(|there| {
                m.changes(ru).any(|(v, _)| compare(v, there) == Some(Ordering::Greater))
            }),
            shots: model(shots),
            side_rows: model(shot_rows(&shapes, Shots::Column)),
            wide_rows: model(shot_rows(&shapes, wide)),
            nexus: url(&m.links.nexus),
            github: url(&m.links.github),
        });
    }

    pub fn problem_text(&self, p: &Problem, plan: &Plan) -> String {
        let (ru, catalog) = (self.settings.ru, &self.catalog);
        let name = |id: &str| catalog.name_of(id, ru).to_string();
        let one = |r: String, e: String| if ru { r } else { e };
        let list = |ids: &[String]| listed(&ids.iter().map(|id| name(id)).collect::<Vec<_>>());
        match p {
            Problem::Broken { id, why } => {
                let id = name(id);
                one(
                    format!("Эта версия мода {id} сломана. {why}"),
                    format!("{id} is broken. {why}"),
                )
            }
            Problem::Lacks { id, needs, spec, has } => {
                let is_on_offer = catalog.get(needs).is_some_and(|m| {
                    m.releases().any(|r| matches(&r.version, spec) == Some(true))
                });
                let (id, needs, spec) = (name(id), name(needs), spec_text(spec, ru));
                match has {
                    // One put back brings nothing along.
                    None if is_on_offer => one(
                        format!("Моду {id} нужен мод {needs}. Потом нажмите «Починить»."),
                        format!("{id} needs {needs}, which isn't there. Press Repair afterwards."),
                    ),
                    Some(has) => one(
                        format!("Моду {id} нужен мод {needs} ({spec}), а будет {has}."),
                        format!("{id} needs {needs} ({spec}), there will be {has}."),
                    ),
                    None => one(
                        format!(
                            "Моду {id} нужен мод {needs} ({spec}), но такой версии в каталоге нет."
                        ),
                        format!("{id} needs {needs} ({spec}), the catalog has none that fits."),
                    ),
                }
            }
            Problem::Conflict { id, with, spec, why } => {
                let (id, with) = (name(id), name(with));
                let only = match spec.is_empty() {
                    true => String::new(),
                    false => format!(" ({})", spec_text(spec, ru)),
                };
                let why = why.as_ref().map_or(String::new(), |w| format!(" {w}"));
                one(
                    format!("{id} и {with}{only} не работают вместе.{why}"),
                    format!("{id} is incompatible with {with}{only}.{why}"),
                )
            }
            Problem::Needed { id, by } => {
                let (id, by) = (name(id), name(by));
                one(
                    format!("Мод {by} не будет работать без мода {id}."),
                    format!("{by} will stop working: it needs {id}."),
                )
            }
            Problem::English { ids } => {
                let (all, is_one) = (list(ids), ids.len() == 1);
                one(
                    match is_one {
                        true => format!(
                            "Мод{all} станет английским. Русскую сборку можно вернуть в «Моих \
                             модах»."
                        ),
                        false => format!(
                            "Русские сборки можно вернуть в «Моих модах». Станут английскими:{all}"
                        ),
                    },
                    format!(
                        "The Russian builds can be restored in “My mods”. In Russian now, will be \
                         in English:{all}"
                    ),
                )
            }
            Problem::Modified { ids } => one(
                format!(
                    "Изменённую сборку можно будет вернуть в «Моих модах». Вместо неё встанет \
                     обычная:{}",
                    list(ids)
                ),
                format!(
                    "A modified build can be restored in “My mods”. The usual one takes its \
                     place:{}",
                    list(ids)
                ),
            ),
            Problem::Together { id, with } => {
                let own = |id: &String| self.installed.name_of(id).map(str::to_string);
                let with = with.iter().map(|id| own(id).unwrap_or_else(|| name(id).to_string()));
                let (id, with) = (name(id), listed(&with.collect::<Vec<_>>()));
                one(
                    format!("Вместе с модом {id} уйдут другие из того же архива:{with}"),
                    format!("Mods of the same zip go along with {id}:{with}"),
                )
            }
            Problem::Lookalike { id, zip } => {
                let put = plan.put.iter().any(|p| catalog.mods[p.index].id == *id);
                let id = name(id);
                if put {
                    one(
                        format!("Похоже, мод {id} уже стоит: {zip}. Вдвоём они работать не будут."),
                        format!("{id} seems to be there: {zip}. The two won't work together."),
                    )
                } else {
                    one(
                        format!("Нужен мод {id}. Похоже, он уже стоит: {zip}, второй не ставлю."),
                        format!("Needs {id}. It seems to be there: {zip}, not putting another."),
                    )
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{catalog, entry};
    use slint::Model;

    #[test]
    fn sizes() {
        let sizes = [900, 25_090, 1_299_599, 405_593_920].map(|s| size_text(s, true));
        assert_eq!(sizes, ["1 КБ", "26 КБ", "1,3 МБ", "406 МБ"]);
        assert_eq!(size_text(1_299_599, false), "1.3 MB");
    }

    #[test]
    fn counts_of_mods() {
        let counts = [1, 2, 5, 11, 12, 21, 22, 111];
        let told = counts.map(|n| count_of_mods(n, true));
        let words = ["мод", "мода", "модов", "модов", "модов", "мод", "мода", "модов"];
        let expected: [_; 8] = std::array::from_fn(|i| format!("{} {}", counts[i], words[i]));
        assert_eq!(told, expected);
        assert_eq!([1, 21].map(|n| count_of_mods(n, false)), ["1 mod", "21 mods"]);
    }

    fn texts(blocks: &[Block]) -> Vec<(String, StyledText)> {
        blocks.iter().map(|b| (b.kind.to_string(), b.text.clone())).collect()
    }

    #[test]
    fn halves_break_after_marks() {
        let text = "Наём, проверка и прочее вдвое дешевле, а с ним ещё меньше. Да, 1,5.";
        let of = |marks| halves(text, marks);
        let by_comma = "Наём, проверка и прочее вдвое дешевле,\nа с ним ещё меньше. Да, 1,5.";
        assert_eq!(of(",."), Some(by_comma.to_string()));
        let by_sentence = "Наём, проверка и прочее вдвое дешевле, а с ним ещё меньше.\nДа, 1,5.";
        assert_eq!(of("."), Some(by_sentence.to_string()));
        assert_eq!(of(";"), None);
        assert_eq!(halves("Конец.", "."), None);
    }

    #[test]
    fn narrow_pictures_stand_together() {
        let told = |shapes: &[f32], place| -> Vec<(Vec<i32>, f32)> {
            let rows = shot_rows(shapes, place);
            rows.iter().map(|r| (Model::iter(&r.shots).collect(), r.shape)).collect()
        };
        let shapes = [1.5, 1., 1., 0.5, 0.5, 0.75, 2.5, 0.5];
        let rows = [
            (vec![0], 1.5),
            (vec![1, 2], 2.),
            (vec![3, 4, 5], 1.75),
            (vec![6], 2.5),
            (vec![7], 1.),
        ];
        assert_eq!(told(&shapes, Shots::Column), rows);
        let page = [(vec![0, 1, 2], 5.25), (vec![3], 3.)];
        assert_eq!(told(&[1.75; 4], Shots::Page), page);
        assert_eq!(told(&[1.75; 5], Shots::Strip), [(vec![0, 1, 2, 3], 7.), (vec![4], 5.4)]);
    }

    #[test]
    fn changes_since_the_version_there() {
        let texts_of = r#""ru": {"changes": [["2.0", ["Второе"]]]},
            "changes": [["3.0", ["Third"]], ["2.0", ["Second"]], ["1.0", ["First"]]]"#;
        let mod_a = entry("mod_a", "3.0", "content", "", "").replace(r#""ru": null"#, texts_of);
        let c = catalog(&[mod_a], &[]);
        let m = &c.mods[0];
        let expected = |all: &[(&str, &str)]| -> Vec<_> {
            all.iter().map(|(k, t)| (k.to_string(), StyledText::from_plain_text(t))).collect()
        };
        let two = [("h", "3.0"), ("li", "Third"), ("h", "2.0"), ("li", "Second")];
        assert_eq!(texts(&changes(m, "1.0", false)), expected(&two));
        let ru = [("h", "3.0"), ("li", "Third"), ("h", "2.0"), ("li", "Второе")];
        assert_eq!(texts(&changes(m, "1.0", true)), expected(&ru));
        assert_eq!(texts(&changes(m, "2.0", false)), expected(&[("li", "Third")]));
        // Only our build of it is newer.
        assert_eq!(texts(&changes(m, "3.0", false)), expected(&[("li", "Third")]));
        let all = [
            ("h", "3.0"),
            ("li", "Third"),
            ("h", "2.0, installed"),
            ("li", "Second"),
            ("h", "1.0"),
            ("li", "First"),
        ];
        assert_eq!(texts(&history(m, Some("2.0"), false)), expected(&all));
    }
}
