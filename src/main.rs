#![windows_subsystem = "windows"]

mod about;
mod catalog;
mod contents;
mod dates;
#[cfg(target_os = "linux")]
mod desktop;
mod engine;
mod failure;
mod game;
mod home;
mod install;
mod jobs;
mod pictures;
mod plan;
mod skin;
#[cfg(target_os = "linux")]
mod touchpad;
mod source;
mod suspects;
#[cfg(test)]
mod testing;
mod translation;
mod update;
mod versions;
mod view;
#[cfg(windows)]
mod win7;
mod window;

use about::About;
use catalog::Catalog;
use engine::Engine;
use failure::Failure;
use game::{Glance, Zip};
use home::Settings;
use jobs::{Deed, Running, Task};
use pictures::Pictures;
use plan::Installed;
use slint::{
    CloseRequestResponse, ComponentHandle, Timer, TimerMode, Weak, platform::WindowEvent,
};
use source::{Build, Source};
use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    thread,
    time::{Duration, Instant},
};
use translation::There;

slint::include_modules!();

thread_local! {
    /// Never dropped: at exit its threads are dead, and Windows 7 would wait forever to wake one.
    static APP: OnceCell<&'static App> = const { OnceCell::new() };
}

/// Where bugs of the launcher are told of.
const ISSUES: &str = "https://github.com/Suor/battle-brothers-launcher/issues";
/// The address of the catalog, given to cargo in the environment.
const OURS: &str = match option_env!("BBM_CATALOG") {
    Some(address) => address,
    None => "",
};

/// How things are with the catalog's server.
enum Server {
    Asked,
    Answered,
    Failed(Failure),
}

/// How it goes to bring a new build of the launcher.
enum Renewal {
    Coming,
    Done(Result<(), Failure>),
}

struct State {
    options: Options,
    settings: Settings,
    source: Arc<Source>,
    catalog: Catalog,
    server: Server,
    /// When the server last confirmed the catalog.
    checked: u64,
    /// The game's data/.
    data: Option<PathBuf>,
    about: About,
    /// Whether the folder has been read at least once.
    scanned: bool,
    scan_failure: Option<Failure>,
    zips: Vec<Zip>,
    /// Taken away from the game, the last ones first.
    kept: Vec<(PathBuf, Zip)>,
    installed: Installed,
    /// Of the game's translation.
    texts: There,
    /// "home", "mods", "catalog", "russian" or "settings".
    section: &'static str,
    /// "" for all or a category.
    tab: String,
    /// The author whose mods are shown while the search is for them.
    by: String,
    /// What the user picked to show the catalog for, "" or an id of `view::LARGE`.
    base: Option<&'static str>,
    /// Id of one of `view::ORDERS`.
    order: &'static str,
    /// Ids of the mods opened one from another, the last is shown.
    path: Vec<String>,
    /// Screens before the one shown: the section and the path.
    past: Vec<(&'static str, Vec<String>)>,
    /// Screens gone back from, the nearest is the last.
    future: Vec<(&'static str, Vec<String>)>,
    queue: VecDeque<Task>,
    running: Option<Running>,
    /// Waits for the user to say whether to go on.
    doubted: Option<Task>,
    /// What went wrong with the last task.
    trouble: String,
    /// That task and those after it.
    failed: Vec<Task>,
    /// Of the last time, when the launcher was closed amid them.
    left: Vec<Task>,
    /// Written on the disk.
    kept_tasks: Vec<Task>,
    /// The catalog doesn't hide them with the rest of those there.
    just_put: Vec<String>,
    /// Of the launcher itself, None when there is no new build.
    renewal: Option<Renewal>,
    /// To run it when the window closes.
    restarts: bool,
    /// The engine: the one in the catalog, the one there, what stops its download and how it
    /// failed.
    engine_offered: Option<Build>,
    engine: Option<Engine>,
    engine_coming: Option<Arc<AtomicBool>>,
    engine_trouble: String,
}

/// What the command line sets in place of the settings, until the user sets another.
#[derive(Default)]
struct Options {
    catalog: Option<String>,
    game: Option<String>,
    home: Option<PathBuf>,
}

struct App {
    ui: Weak<Launcher>,
    home: PathBuf,
    state: RefCell<State>,
    pictures: Pictures,
    /// The game's folder is being changed.
    swapping: Arc<AtomicBool>,
    /// The game's folder set and how all looked when last read.
    seen: Arc<Mutex<Option<(String, Glance)>>>,
}

/// The game's data/, "" is for one to be found.
fn data_at(set: &str) -> Option<PathBuf> {
    match set {
        "" => game::find().into_iter().next(),
        dir => game::data_of(Path::new(dir)),
    }
}

/// In the window's thread, unless the window is gone.
fn later(act: impl FnOnce(&'static App) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || act(APP.with(|a| *a.get().unwrap())));
}

fn options() -> Options {
    let (mut found, mut args) = (Options::default(), std::env::args().skip(1));
    while let Some(arg) = args.next() {
        let value = args.next().unwrap_or_else(|| panic!("{arg} what?"));
        match arg.as_str() {
            "--catalog" => found.catalog = Some(value),
            "--game" => found.game = Some(value),
            "--home" => found.home = Some(value.into()),
            _ => panic!("unknown {arg}: there are --catalog, --game and --home"),
        }
    }
    found
}

/// "" is for ours.
fn source_at(address: &str, home: &Path) -> Arc<Source> {
    Arc::new(Source::new(if address.is_empty() { OURS } else { address }, home))
}

impl State {
    /// Before another screen is shown.
    fn leave(&mut self) {
        self.past.push((self.section, self.path.clone()));
        self.future.clear();
    }

    /// To the screen before, or to the one gone back from.
    fn step(&mut self, forward: bool) {
        let (from, to) = match forward {
            true => (&mut self.future, &mut self.past),
            false => (&mut self.past, &mut self.future),
        };
        let Some((section, path)) = from.pop() else { return };
        to.push((self.section, std::mem::replace(&mut self.path, path)));
        self.section = section;
    }

    fn address(&self) -> &str {
        self.options.catalog.as_ref().unwrap_or(&self.settings.catalog)
    }

    fn game(&self) -> &str {
        self.options.game.as_ref().unwrap_or(&self.settings.game)
    }

    fn set_zips(&mut self, zips: Vec<Zip>) {
        self.zips = zips;
        self.installed = Installed::new(&self.zips, &self.catalog);
    }

    fn set_catalog(&mut self, catalog: Catalog) {
        self.catalog = catalog;
        self.speak();
        self.installed = Installed::new(&self.zips, &self.catalog);
    }

    /// The versions in Russian are for the game in Russian: only then it has the letters.
    fn speak(&mut self) {
        let is_translated = |data: &PathBuf| data.join(game::TRANSLATION).is_file();
        let russian = self.settings.ru && self.data.as_ref().is_some_and(is_translated);
        self.catalog.speak(russian);
    }
}

impl App {
    fn ui(&self) -> Launcher {
        self.ui.unwrap()
    }

    fn show(&self) {
        self.keep_tasks();
        self.state.borrow().show(&self.ui());
    }

    fn prepare_pictures(&self, size: Option<(u32, u32)>) {
        let s = self.state.borrow();
        self.pictures.prepare(s.catalog.mods.iter().filter_map(|m| m.face()), size);
    }

    fn save_settings(&self) {
        // There is nowhere to keep them on a full disk, and nothing to do about it.
        let _ = home::save(&self.home.join("settings.json"), &self.state.borrow().settings);
    }

    /// Asks for the catalog, showing the kept one meanwhile.
    fn refresh(&self) {
        let source = {
            let mut s = self.state.borrow_mut();
            s.server = Server::Asked;
            if s.catalog.mods.is_empty() && let Some(kept) = s.source.kept() {
                s.checked = kept.checked;
                s.set_catalog(kept.catalog);
            }
            s.source.clone()
        };
        self.show();
        self.prepare_pictures(None);
        thread::spawn(move || {
            let got = source.refresh();
            later(move |app| {
                {
                    let mut s = app.state.borrow_mut();
                    // The settings may have named another one since.
                    if !Arc::ptr_eq(&s.source, &source) {
                        return;
                    }
                    match got {
                        Ok(fresh) => {
                            s.server = Server::Answered;
                            if let Some(catalog) = fresh {
                                s.set_catalog(catalog);
                            }
                            app.pictures.renew(source);
                        }
                        Err(why) => s.server = Server::Failed(why),
                    }
                }
                app.show();
                app.prepare_pictures(None);
                let pics = app.ui().global::<Pics>().get_made();
                app.ui().global::<Pics>().set_made(pics + 1);
            });
        });
    }

    /// Brings the new build of the launcher, if there is one. Another's catalog can't give it.
    fn renew(&self) {
        let s = self.state.borrow();
        let is_ours = s.options.catalog.is_some() || s.settings.catalog.is_empty();
        if cfg!(debug_assertions) || !is_ours {
            return;
        }
        let source = s.source.clone();
        thread::spawn(move || {
            // A quick one isn't worth telling of.
            let next = Cell::new(Instant::now() + Duration::from_secs(1));
            let renewed = update::update(&source, &|come, size| {
                if Instant::now() > next.get() {
                    next.set(Instant::now() + Duration::from_millis(200));
                    later(move |app| app.show_renewal(come, size));
                }
            });
            let renewal = match renewed {
                Ok(true) => Some(Renewal::Done(Ok(()))),
                Err(why @ Failure::Disk(_)) => Some(Renewal::Done(Err(why))),
                // Of trouble with the server the catalog tells, there will be another time.
                _ => None,
            };
            later(move |app| {
                app.state.borrow_mut().renewal = renewal;
                app.show();
            });
        });
    }

    fn show_renewal(&self, come: u64, size: u64) {
        let ui = self.ui();
        let jobs = ui.global::<Jobs>();
        jobs.set_renewal_text(self.state.borrow().come_text(come, size).into());
        jobs.set_renewal_progress(come as f32 / size.max(1) as f32);
        if self.state.borrow().renewal.is_none() {
            self.state.borrow_mut().renewal = Some(Renewal::Coming);
            self.show();
        }
    }

    fn restart(&self) {
        if !self.swapping.load(Relaxed) {
            self.state.borrow_mut().restarts = true;
            self.ui().window().dispatch_event(WindowEvent::CloseRequested);
        }
    }

    /// Reads the game's folder, looking for it first when nobody has set it.
    fn scan(&self, then: impl FnOnce(&App) + Send + 'static) {
        let set = {
            let s = self.state.borrow();
            s.game().to_string()
        };
        let (home, swapping) = (self.home.clone(), self.swapping.clone());
        let seen = self.seen.clone();
        thread::spawn(move || {
            if !swapping.load(Relaxed) {
                // What a running game holds waits for the next time.
                let _ = install::finish_swap(&home);
            }
            let data = data_at(&set);
            *seen.lock().unwrap() = Some((set, Glance::at(data.as_deref(), &home)));
            let about = data.as_ref().map(|d| about::read(d)).unwrap_or_default();
            let zips = data.as_ref().map_or(Ok(vec![]), |d| game::zips(d, &home));
            let texts = data.as_ref().and_then(|d| game::texts(d, &home).ok()).unwrap_or_default();
            let kept = game::removed(&home).unwrap_or_default();
            later(move |app| {
                {
                    let mut s = app.state.borrow_mut();
                    s.scanned = true;
                    s.data = data;
                    s.about = about;
                    s.speak();
                    s.scan_failure = zips.as_ref().err().map(|e| Failure::Disk(e.to_string()));
                    s.kept = kept;
                    s.texts = texts;
                    s.set_zips(zips.unwrap_or_default());
                }
                app.show();
                then(app);
            });
        });
    }

    /// Reads the game's folder again when somebody else changes it.
    fn watch(&self) {
        let (home, seen) = (self.home.clone(), self.seen.clone());
        thread::spawn(move || {
            let mut last = Glance::default();
            loop {
                thread::sleep(Duration::from_secs(1));
                let Some((set, old)) = seen.lock().unwrap().clone() else { continue };
                let look = Glance::at(data_at(&set).as_deref(), &home);
                // One being copied still grows.
                if look != old && look == last && look.is_free(&old) {
                    later(|app| {
                        let is_idle = app.state.borrow().running.is_none();
                        if is_idle {
                            app.scan(|_| {});
                        }
                    });
                }
                last = look;
            }
        });
    }

    /// To a section; to the one shown: back from a page to its list, then to the list's top.
    fn go(&self, section: &'static str) {
        let ui = self.ui();
        let anew;
        {
            let mut s = self.state.borrow_mut();
            if s.section == section && s.path.is_empty() {
                ui.invoke_list_to_top();
            } else {
                s.leave();
            }
            s.section = section;
            s.path.clear();
            // Its lists are made anew only then.
            anew = section == "catalog" && !s.just_put.is_empty();
            s.just_put.clear();
        }
        if anew {
            self.state.borrow().show_cards(&ui);
        }
        if section == "settings" {
            self.open_settings();
        }
        self.state.borrow().turn(&ui);
    }

    fn play(&self) {
        let data = self.state.borrow().data.clone();
        let Some(data) = data else { return self.go("settings") };
        let by_engine = {
            let s = self.state.borrow();
            s.settings.dev && s.engine.is_some()
        };
        let played = match by_engine {
            true => engine::play(&self.home, &data),
            false => game::play(&data),
        };
        if let Err(e) = played {
            let mut s = self.state.borrow_mut();
            s.failed.clear();
            s.trouble = format!("{}: {e}", s.say("Игра не запустилась", "The game didn't start"));
        }
        self.show();
    }

    fn set_dev(&self, dev: bool) {
        {
            let mut s = self.state.borrow_mut();
            s.settings.dev = dev;
            s.tab.clear();
        }
        self.save_settings();
        self.show();
        self.look_for_engine();
    }

    fn look_for_engine(&self) {
        let s = self.state.borrow();
        if !s.settings.dev {
            return;
        }
        let source = s.source.clone();
        thread::spawn(move || {
            let Ok(offered) = engine::offered(&source) else { return };
            later(move |app| {
                app.state.borrow_mut().engine_offered = offered;
                app.show();
            });
        });
    }

    fn put_engine(&self) {
        let stop: Arc<AtomicBool> = Arc::default();
        let (build, source) = {
            let mut s = self.state.borrow_mut();
            let Some(build) = s.engine_offered.clone() else { return };
            if s.engine_coming.is_some() {
                return;
            }
            s.engine_coming = Some(stop.clone());
            s.engine_trouble.clear();
            (build, s.source.clone())
        };
        self.show_engine(0, build.file.size);
        self.show();
        let home = self.home.clone();
        thread::spawn(move || {
            let next = Cell::new(Instant::now());
            let size = build.file.size;
            let got = engine::put(&build, &source, &home, &|come| {
                if Instant::now() > next.get() {
                    next.set(Instant::now() + Duration::from_millis(200));
                    later(move |app| app.show_engine(come, size));
                }
                !stop.load(Relaxed)
            });
            later(move |app| app.engine_done(got));
        });
    }

    fn remove_engine(&self) {
        self.engine_done(engine::remove(&self.home));
    }

    fn engine_done(&self, got: Result<(), Failure>) {
        {
            let mut s = self.state.borrow_mut();
            s.engine_coming = None;
            s.engine = engine::there(&self.home);
            s.engine_trouble = match got {
                Ok(()) | Err(Failure::Cancelled) => String::new(),
                Err(why) => why.text(s.settings.ru),
            };
        }
        self.show();
    }

    fn show_engine(&self, come: u64, size: u64) {
        let ui = self.ui();
        let jobs = ui.global::<Jobs>();
        jobs.set_engine_text(self.state.borrow().come_text(come, size).into());
        jobs.set_engine_progress(come as f32 / size.max(1) as f32);
    }

    fn update_all(&self) {
        let s = self.state.borrow();
        let ids = s.installed.outdated(&s.catalog).iter().map(|id| id.to_string()).collect();
        drop(s);
        self.ask(ids, Deed::Install);
    }

    /// A button of the home screen: of a mod by its id or of something else.
    fn answer(&self, id: &str) {
        match id {
            "part engine" => self.put_engine(),
            "remove part engine" => self.remove_engine(),
            "cancel engine" => {
                if let Some(stop) = &self.state.borrow().engine_coming {
                    stop.store(true, Relaxed);
                }
            }
            "settings" => self.go("settings"),
            "catalog" => self.go("catalog"),
            "retry" => self.refresh(),
            "go on" => self.go_on(true),
            "drop" => self.go_on(false),
            "restart" => self.restart(),
            "renew" => {
                self.state.borrow_mut().renewal = None;
                self.show();
                self.renew();
            }
            "show data" => {
                let data = self.state.borrow().data.clone();
                if let Some(Err(e)) = data.map(|d| game::show_dir(&d)) {
                    self.state.borrow_mut().trouble = e.to_string();
                    self.show();
                }
            }
            "switch all" => {
                let s = self.state.borrow();
                let deed = if s.catalog.russian { Deed::Russian } else { Deed::English };
                let ids = s.to_switch();
                drop(s);
                self.ask(ids, deed);
            }
            _ if id.starts_with("cancel ") => self.cancel(&id["cancel ".len()..]),
            _ if id.starts_with("tidy ") => {
                // No name of a file has a slash.
                let zips = id["tidy ".len()..].split('/').map(str::to_string).collect();
                self.ask(zips, Deed::Tidy);
            }
            _ => {
                let deeds = [
                    ("remove part ", Deed::RemovePart),
                    ("part ", Deed::PutPart),
                    ("remove ", Deed::Remove),
                    ("", Deed::Install),
                ];
                let ask = |(start, deed)| Some((id.strip_prefix(start)?, deed));
                let (id, deed) = deeds.into_iter().find_map(ask).unwrap();
                self.ask(vec![id.into()], deed);
            }
        }
    }

    /// To the other language, along with those bound in Russian.
    fn switch(&self, id: &str) {
        let s = self.state.borrow();
        let (installed, catalog) = (&s.installed, &s.catalog);
        let held = installed.held(catalog).into_iter().find(|h| h.ids.iter().any(|i| i == id));
        let russian = catalog.get(id).is_some_and(|m| {
            let same = installed.in_russian(m, catalog);
            same.or_else(|| installed.older_in_russian(m, catalog)).is_some()
        });
        let mut along = catalog.get(id).map_or(vec![], |m| installed.in_english(m, catalog));
        // The one asked for names the task.
        along.sort_by_key(|i| i != id);
        let by = s.translated_by(id);
        drop(s);
        match (held, by) {
            (Some(held), _) => self.ask(held.ids, Deed::English),
            _ if !along.is_empty() => self.ask(along, Deed::English),
            _ if russian => self.ask(vec![id.into()], Deed::Russian),
            (_, Some(by)) => self.ask(vec![by], Deed::Install),
            _ => {}
        }
    }

    fn step(&self, forward: bool) {
        self.state.borrow_mut().step(forward);
        self.state.borrow().turn(&self.ui());
    }

    fn id_at(&self, index: i32) -> String {
        self.state.borrow().catalog.mods[index as usize].id.clone()
    }

    /// The page of a mod.
    fn open(&self, id: String) {
        let mut s = self.state.borrow_mut();
        s.leave();
        s.path.push(id);
        drop(s);
        self.ui().invoke_page_opened();
        self.show();
    }

    /// The catalog with the mods of the author.
    fn show_by(&self, author: &str) {
        let ui = self.ui();
        ui.set_query(author.into());
        {
            let mut s = self.state.borrow_mut();
            s.by = author.into();
            s.tab.clear();
        }
        self.state.borrow().show_cards(&ui);
        ui.invoke_list_to_top();
        self.go("catalog");
    }

    fn open_settings(&self) {
        let ui = self.ui();
        {
            let s = self.state.borrow();
            let game = s.data.as_ref().map_or(String::new(), |d| d.display().to_string());
            ui.set_settings_catalog(s.address().into());
            ui.set_settings_game(if s.game().is_empty() { &game } else { s.game() }.into());
            ui.set_settings_kept(self.home.join("replaced").display().to_string().into());
            ui.set_settings_ours(OURS.into());
            let (looks, kinds) = skin::choices(s.settings.ru);
            ui.set_settings_looks(view::model(looks));
            ui.set_settings_kinds(view::model(kinds));
            ui.set_settings_trouble("".into());
            let built = option_env!("BUILT").and_then(|b| b.split_once(' ')).and_then(|(d, t)| {
                Some(format!("{}, {t}", dates::of_iso(d, s.settings.ru)?))
            });
            let (version, id) = (env!("CARGO_PKG_VERSION"), update::id());
            let mut build = match s.settings.ru {
                true => format!("Версия {version}, сборка {id}"),
                false => format!("Version {version}, build {id}"),
            };
            if let Some(built) = built {
                build += &format!("{}{built}", s.say(" от ", " of "));
            }
            ui.set_settings_build(build.into());
            let game = s.about.version.as_deref().unwrap_or("?");
            let system = std::env::consts::OS;
            let body = format!("Launcher {version}, {id}, {system}, game {game}\n\n");
            let body = body.replace(' ', "%20").replace('\n', "%0A");
            ui.set_settings_report(format!("{ISSUES}/new?title=Launcher%3A%20&body={body}").into());
        }
        let home = self.home.clone();
        thread::spawn(move || {
            let (games, size) = (game::find(), home::cache_size(&home));
            later(move |app| {
                let size = view::size_text(size, app.state.borrow().settings.ru);
                app.ui().set_settings_cache(size.into());
                let games = games.iter().map(|g| g.display().to_string().into());
                app.ui().set_settings_games(view::model(games));
            });
        });
    }

    fn accept_settings(&self) {
        let ui = self.ui();
        let game = ui.get_settings_game().trim().to_string();
        if !game.is_empty() && game::data_of(Path::new(&game)).is_none() {
            let s = self.state.borrow();
            let text = s.say("В этой папке нет игры.", "There is no game in this folder.");
            return ui.set_settings_trouble(text.into());
        }
        ui.set_settings_trouble("".into());
        let (another, moved);
        {
            let mut s = self.state.borrow_mut();
            let catalog = ui.get_settings_catalog().trim().to_string();
            another = catalog != s.address();
            if another {
                s.options.catalog = None;
                s.source = source_at(&catalog, &self.home);
                s.settings.catalog = catalog;
                s.set_catalog(Catalog::default());
                self.pictures.renew(s.source.clone());
            }
            // The one found by itself is shown there too.
            let found = s.data.as_ref().map(|d| d.display().to_string());
            moved = game != s.game() && !(s.game().is_empty() && Some(&game) == found.as_ref());
            if moved {
                s.options.game = None;
                s.settings.game = game;
            }
        }
        self.save_settings();
        if another {
            self.refresh();
        }
        if moved {
            self.scan(|_| {});
        }
    }

    /// Brings the catalog and the pictures anew.
    fn purge(&self) {
        {
            let s = self.state.borrow();
            // What is being downloaded is there.
            home::purge(&self.home, s.running.is_some());
            self.pictures.renew(s.source.clone());
        }
        self.open_settings();
        self.refresh();
    }

    fn browse(&self) {
        // The dialog waits for the user, the window must not.
        thread::spawn(|| {
            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                later(move |app| {
                    app.ui().set_settings_game(dir.display().to_string().into());
                    app.accept_settings();
                });
            }
        });
    }

}

fn on(ui: &Launcher) {
    /// Changes the state and shows it.
    fn change(act: impl FnOnce(&mut State, &Launcher)) {
        run(|app| {
            act(&mut app.state.borrow_mut(), &app.ui());
            app.show();
        });
    }
    /// Of what only the catalog shows.
    fn regroup(act: impl FnOnce(&mut State, &Launcher)) {
        run(|app| {
            act(&mut app.state.borrow_mut(), &app.ui());
            app.state.borrow().show_cards(&app.ui());
        });
    }
    fn run(act: impl FnOnce(&'static App)) {
        act(APP.with(|a| *a.get().unwrap()));
    }
    ui.on_go(|section| {
        let known = ["home", "mods", "catalog", "russian", "settings"];
        run(|app| app.go(known.into_iter().find(|s| section == *s).unwrap()));
    });
    ui.on_back(|| run(|app| app.step(false)));
    ui.on_forward(|| run(|app| app.step(true)));
    ui.on_search_edited(|| {
        regroup(|s, ui| {
            if !ui.get_query().is_empty() {
                s.tab.clear();
            }
            ui.invoke_list_to_top();
        });
        // Both lists have a search.
        run(|app| app.state.borrow().show_owned(&app.ui()));
    });
    ui.on_pick_base(|id| {
        regroup(|s, ui| {
            let large = view::LARGE.iter().find(|l| id == l.0);
            s.base = Some(large.map_or("", |l| l.0));
            ui.invoke_list_to_top();
        });
    });
    ui.on_pick_order(|id| {
        regroup(|s, ui| {
            s.order = view::ORDERS.into_iter().find(|o| id == o.0).unwrap().0;
            ui.invoke_list_to_top();
        });
    });
    ui.on_pick_tab(|id| {
        regroup(|s, ui| {
            s.tab = id.into();
            ui.set_query("".into());
            ui.invoke_list_to_top();
        });
    });
    ui.on_language(|ru| {
        change(|s, ui| {
            s.settings.ru = ru;
            s.speak();
            ui.global::<Tr>().set_ru(ru);
        });
        run(|app| {
            app.save_settings();
            if app.state.borrow().section == "settings" {
                app.open_settings();
            }
        });
    });
    ui.on_wear(|id| {
        run(|app| {
            skin::wear(&app.ui(), &id);
            app.state.borrow_mut().settings.skin = id.into();
            app.save_settings();
        });
    });
    ui.on_pick_buttons(|kind| {
        run(|app| {
            skin::set_buttons(&app.ui(), &kind);
            app.state.borrow_mut().settings.buttons = kind.into();
            app.save_settings();
        });
    });
    ui.on_purge(|| run(App::purge));
    ui.on_open_kept(|| {
        run(|app| {
            if let Err(e) = game::show_dir(&app.home.join("replaced")) {
                app.ui().set_settings_trouble(e.to_string().into());
            }
        });
    });
    ui.on_pick_layout(|layout| {
        run(|app| {
            app.state.borrow_mut().settings.layout = layout.to_string();
            app.ui().global::<Skin>().set_layout(layout);
            app.save_settings();
        });
    });
    ui.on_pick_choice(|look| {
        run(|app| {
            app.state.borrow_mut().settings.choice = look.to_string();
            app.ui().global::<Skin>().set_choice(look);
            app.save_settings();
        });
    });
    ui.on_regroup(|| run(|app| app.state.borrow().show_cards(&app.ui())));
    ui.on_play(|| run(App::play));
    ui.on_answer(|id| run(|app| app.answer(&id)));
    ui.on_update_all(|| run(App::update_all));
    ui.on_retry(|| run(App::refresh));
    ui.on_forget_trouble(|| {
        change(|s, _| {
            s.trouble.clear();
            s.failed.clear();
        });
    });
    ui.on_try_again(|| run(App::try_again));
    ui.on_switch_there(|| {
        regroup(|s, ui| {
            s.settings.show_there = !s.settings.show_there;
            ui.invoke_list_to_top();
        });
        run(App::save_settings);
    });
    ui.on_doubt_answered(|go_on| run(|app| app.answer_doubt(go_on)));
    ui.on_leave(|| run(|app| app.ui().window().dispatch_event(WindowEvent::CloseRequested)));
    ui.on_set_dev(|dev| run(|app| app.set_dev(dev)));
    ui.on_browse(|| run(App::browse));
    ui.on_save_settings(|| run(App::accept_settings));
    let jobs = ui.global::<Jobs>();
    jobs.on_install(|i| run(|app| app.ask(vec![app.id_at(i)], Deed::Install)));
    jobs.on_remove(|i| run(|app| app.ask(vec![app.id_at(i)], Deed::Remove)));
    jobs.on_restore(|gone| {
        let ids = gone.split('/').map(str::to_string).collect();
        run(|app| app.ask(ids, Deed::Restore));
    });
    jobs.on_switch(|id| run(|app| app.switch(&id)));
    jobs.on_cancel(|i| run(|app| app.cancel(&app.id_at(i))));
    jobs.on_by(|author| run(|app| app.show_by(&author)));
    jobs.on_open(|i| run(|app| app.open(app.id_at(i))));
    jobs.on_follow(|link| {
        let is_mod = !link.contains("://");
        run(|app| {
            if app.state.borrow().catalog.position(&link).is_some() {
                app.open(link.into());
            }
        });
        is_mod
    });
}

fn main() -> Result<(), slint::PlatformError> {
    let placer = window::Placer::default();
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name("software".into())
        .with_winit_custom_application_handler(placer.clone())
        .select()?;
    update::exe();
    // Takes a while, and the settings show it.
    thread::spawn(update::id);
    update::clean();
    let options = options();
    let home = options.home.clone().unwrap_or_else(home::default_dir);
    let settings: Settings = home::read(&home.join("settings.json"));
    let left: Vec<Task> = home::read(&home.join(jobs::TASKS));
    if left.is_empty() {
        // Of plans not carried out, there may be hundreds of megabytes.
        let _ = fs::remove_dir_all(home.join("downloads"));
    }

    #[cfg(target_os = "linux")]
    if options.home.is_none() {
        desktop::tell();
    }

    skin::load_fonts();
    let ui = Launcher::new()?;
    *placer.0.borrow_mut() = Some((ui.as_weak(), settings.window));
    skin::load(&ui);
    skin::wear(&ui, &settings.skin);
    skin::set_buttons(&ui, &settings.buttons);
    ui.global::<Skin>().set_choice(settings.choice.as_str().into());
    ui.global::<Skin>().set_layout(settings.layout.as_str().into());
    ui.global::<Tr>().set_ru(settings.ru);
    ui.global::<Tr>().on_halves(|text, marks| {
        view::halves(&text, &marks).unwrap_or_default().into()
    });
    let source = source_at(options.catalog.as_ref().unwrap_or(&settings.catalog), &home);
    let pictures = Pictures::new(source.clone(), |key, pixels| {
        later(move |app| {
            if app.pictures.add(key, pixels) {
                let pics = app.ui().global::<Pics>().get_made();
                app.ui().global::<Pics>().set_made(pics + 1);
            }
        });
    });
    let state = State {
        options,
        settings,
        source,
        catalog: Catalog::default(),
        server: Server::Asked,
        checked: 0,
        data: None,
        about: About::default(),
        scanned: false,
        scan_failure: None,
        zips: vec![],
        kept: vec![],
        installed: Installed::default(),
        texts: There::default(),
        section: "home",
        tab: String::new(),
        by: String::new(),
        base: None,
        order: view::ORDERS[0].0,
        path: vec![],
        past: vec![],
        future: vec![],
        queue: VecDeque::new(),
        running: None,
        doubted: None,
        trouble: String::new(),
        failed: vec![],
        kept_tasks: left.clone(),
        left,
        just_put: vec![],
        renewal: None,
        restarts: false,
        engine_offered: None,
        engine: engine::there(&home),
        engine_coming: None,
        engine_trouble: String::new(),
    };
    let app = Box::leak(Box::new(App {
        ui: ui.as_weak(),
        home,
        state: RefCell::new(state),
        pictures,
        swapping: Arc::default(),
        seen: Arc::default(),
    }));
    let app: &'static App = app;
    APP.with(|a| a.set(app)).ok().unwrap();
    let pics = ui.global::<Pics>();
    pics.on_prepare(|w, h| app.prepare_pictures(Some((w as u32, h as u32))));
    pics.on_thumbnail(|f, w, h, _| app.pictures.thumbnail(&f, w as u32, h as u32));
    let boards = skin::boards();
    pics.on_boards(move |id, w, h| boards(&id, w, h));
    pics.on_sheet(skin::sheet());
    pics.on_logo(skin::logo());
    pics.on_whole(|f, w, h, _| app.pictures.whole(&f, w as u32, h as u32));
    on(&ui);

    let keep_place = || {
        let mut s = app.state.borrow_mut();
        s.settings.window = window::place(&app.ui(), s.settings.window);
    };
    // When it closes maximized, its place before that is no longer known.
    let watch = Timer::default();
    watch.start(TimerMode::Repeated, Duration::from_secs(1), keep_place);
    ui.window().on_close_requested(move || {
        if app.swapping.load(Relaxed) {
            return CloseRequestResponse::KeepWindowShown;
        }
        keep_place();
        app.save_settings();
        CloseRequestResponse::HideWindow
    });
    app.refresh();
    app.renew();
    app.look_for_engine();
    app.scan(|_| {});
    app.watch();
    #[cfg(windows)]
    let _clock = window::keep_pace(&ui);
    #[cfg(target_os = "linux")]
    touchpad::watch(&ui);
    ui.run()?;
    if app.state.borrow().restarts {
        update::restart();
    }
    Ok(())
}
