//! What the launcher keeps for itself: settings, the last catalog, replaced mods.
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{env, fs, io, path::{Path, PathBuf}};

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Settings {
    /// Where the catalog is, an address or a dir; "" for the one by the program.
    pub catalog: String,
    /// The game's data/, "" to look for it.
    pub game: String,
    pub ru: bool,
    /// Ids of those in skin.rs, "" for the first.
    pub skin: String,
    pub buttons: String,
    /// How one of several is chosen, see `choice` in theme.slint.
    pub choice: String,
    /// Of a mod's page, see `layout` in theme.slint.
    pub layout: String,
    /// Whether the catalog shows mods that are there; those just put it shows anyway.
    pub show_there: bool,
    /// The developer's mode: with cheats in the catalog and the engine.
    pub dev: bool,
    pub window: Option<Place>,
}

/// Of the window while it isn't maximized, in the screen's pixels.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub struct Place {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
}

impl Default for Settings {
    fn default() -> Self {
        let (catalog, game, skin, buttons) = Default::default();
        let ru = system_is_russian();
        Self {
            catalog,
            game,
            ru,
            skin,
            buttons,
            choice: String::new(),
            layout: String::new(),
            show_there: false,
            dev: false,
            window: None,
        }
    }
}

/// What a server gives again.
const CACHE: [&str; 3] = ["downloads", "catalog", "pictures"];

pub fn cache_size(home: &Path) -> u64 {
    let files = CACHE.iter().flat_map(|d| fs::read_dir(home.join(d))).flatten().flatten();
    files.filter_map(|f| f.metadata().ok()).map(|m| m.len()).sum()
}

pub fn purge(home: &Path, but_downloads: bool) {
    for dir in &CACHE[but_downloads as usize..] {
        // What is held by something stays, and is counted.
        let _ = fs::remove_dir_all(home.join(dir));
    }
}

#[cfg(windows)]
fn system_is_russian() -> bool {
    const RUSSIAN: u16 = 0x19;
    let language = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
    // The rest is for the country.
    language & 0x3ff == RUSSIAN
}

#[cfg(not(windows))]
fn system_is_russian() -> bool {
    let set = |name| env::var(name).ok().filter(|v| !v.is_empty());
    let language = ["LC_ALL", "LC_MESSAGES", "LANG"].into_iter().find_map(set);
    language.is_some_and(|l| l.starts_with("ru"))
}

pub fn default_dir() -> PathBuf {
    let var = |name| env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = if cfg!(windows) {
        var("LOCALAPPDATA")
    } else {
        var("XDG_DATA_HOME").or_else(|| Some(var("HOME")?.join(".local/share")))
    };
    base.unwrap_or_else(env::temp_dir).join("bbm-launcher")
}

/// Never leaves half a file.
pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_added_extension("tmp");
    fs::write(&tmp, bytes)?;
    fs::rename(tmp, path)
}

/// The default when there is none or it is spoiled: it is only what we can do without.
pub fn read<T: DeserializeOwned + Default>(path: &Path) -> T {
    let text = fs::read(path).unwrap_or_default();
    serde_json::from_slice(&text).unwrap_or_default()
}

pub fn save<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    write(path, &serde_json::to_vec_pretty(value).unwrap())
}
