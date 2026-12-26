//! The game's folder: where it is, which zips lie in it, whether the game runs.
use crate::{
    contents::{self, Registered},
    home,
    source::hex,
    translation::{FONTS, There},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{SystemTime, UNIX_EPOCH},
};

const ARCHIVE: &str = "data_001.dat";
/// The game in Russian.
pub const TRANSLATION: &str = "data_014.dat";
const NAME: &str = "Battle Brothers";

#[derive(Clone, Debug, PartialEq)]
pub struct Zip {
    pub name: String,
    pub sha: String,
    pub mods: Vec<Registered>,
}

/// The data/ of the game's folder or of any dir in it a user may point at.
pub fn data_of(dir: &Path) -> Option<PathBuf> {
    let tries = [dir.join("data"), dir.to_path_buf(), dir.parent()?.join("data")];
    tries.into_iter().find(|d| d.join(ARCHIVE).is_file())
}

/// The dirs of Steam's libraries listed in its libraryfolders.vdf.
fn libraries(vdf: &str) -> Vec<PathBuf> {
    let path = |line: &str| {
        let rest = line.trim().strip_prefix("\"path\"")?.trim();
        Some(rest.trim_matches('"').replace("\\\\", "\\").into())
    };
    vdf.lines().filter_map(path).collect()
}

/// data/ of each copy of the game Steam and GOG know of.
pub fn find() -> Vec<PathBuf> {
    let (steams, mut games) = places();
    for steam in steams {
        let vdf = fs::read_to_string(steam.join("steamapps/libraryfolders.vdf"));
        let all = [steam].into_iter().chain(libraries(&vdf.unwrap_or_default()));
        games.extend(all.map(|l| l.join("steamapps").join("common").join(NAME)));
    }
    let mut seen = HashSet::new();
    let found = games.iter().filter_map(|g| data_of(g));
    found.filter(|d| seen.insert(d.canonicalize().unwrap_or(d.clone()))).collect()
}

/// Dirs of Steam and of games.
#[cfg(not(windows))]
fn places() -> (Vec<PathBuf>, Vec<PathBuf>) {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let steams = [
        ".local/share/Steam",
        ".steam/steam",
        ".var/app/com.valvesoftware.Steam/.local/share/Steam",
        "snap/steam/common/.local/share/Steam",
    ];
    (steams.map(|s| home.join(s)).into(), vec![])
}

#[cfg(windows)]
fn places() -> (Vec<PathBuf>, Vec<PathBuf>) {
    use winreg::{RegKey, enums::*};
    let machine = RegKey::predef(HKEY_LOCAL_MACHINE);
    let software = ["SOFTWARE", "SOFTWARE\\WOW6432Node"];
    let dir = |key: &RegKey, path: &str, name: &str| {
        key.open_subkey(path).and_then(|k| k.get_value::<String, _>(name)).ok().map(PathBuf::from)
    };
    let mut steams: Vec<_> = ["C:\\Program Files (x86)\\Steam", "C:\\Program Files\\Steam"]
        .map(PathBuf::from)
        .into();
    let mut games = vec![PathBuf::from("C:\\GOG Games").join(NAME)];
    let user = RegKey::predef(HKEY_CURRENT_USER);
    steams.extend(dir(&user, "Software\\Valve\\Steam", "SteamPath"));
    for s in software {
        steams.extend(dir(&machine, &format!("{s}\\Valve\\Steam"), "InstallPath"));
        let Ok(gog) = machine.open_subkey(format!("{s}\\GOG.com\\Games")) else { continue };
        games.extend(gog.enum_keys().flatten().filter_map(|id| dir(&gog, &id, "path")));
    }
    // GOG lists all its games: only a dir with our name is worth a look.
    games.retain(|g| g.to_string_lossy().contains(NAME));
    (steams, games)
}

#[derive(Serialize, Deserialize)]
struct Hashed {
    size: u64,
    modified: u128,
    sha: String,
    mods: Vec<Registered>,
}

/// Files hashed, which is done again only for a changed one.
struct Hashes {
    kept: PathBuf,
    all: BTreeMap<PathBuf, Hashed>,
    counted: bool,
}

impl Hashes {
    fn of(kept: PathBuf) -> Self {
        Self { all: home::read(&kept), kept, counted: false }
    }

    fn get(&mut self, path: &Path, meta: &fs::Metadata) -> io::Result<&Hashed> {
        let modified = meta.modified()?.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let same = |h: &Hashed| (h.size, h.modified) == (meta.len(), modified);
        if !self.all.get(path).is_some_and(same) {
            let mut hash = Sha256::new();
            io::copy(&mut fs::File::open(path)?, &mut hash)?;
            self.counted = true;
            let (size, sha, mods) = (meta.len(), hex(hash), contents::read(path));
            self.all.insert(path.into(), Hashed { size, modified, sha, mods });
        }
        Ok(&self.all[path])
    }

    fn save(mut self) -> io::Result<()> {
        if self.counted {
            self.all.retain(|path, _| path.exists());
            home::save(&self.kept, &self.all)?;
        }
        Ok(())
    }
}

/// Sizes and times of all that matters in the game's folder and among the zips taken away.
#[derive(Clone, Default, PartialEq)]
pub struct Glance(BTreeMap<PathBuf, (u64, SystemTime)>);

impl Glance {
    pub fn at(data: Option<&Path>, home: &Path) -> Self {
        let inside = |dir: &Path| {
            let files = fs::read_dir(dir).into_iter().flatten().flatten();
            files.map(|f| f.path()).collect::<Vec<_>>()
        };
        let mut paths = vec![];
        if let Some(data) = data {
            paths.extend(data.parent().map(|dir| dir.join("win32/BattleBrothers.exe")));
            paths.extend(inside(data));
            paths.extend(inside(&data.join(FONTS)).iter().flat_map(|d| inside(d)));
        }
        paths.extend(inside(&home.join("replaced")).iter().flat_map(|d| inside(d)));
        let told = |path: PathBuf| {
            let meta = path.metadata().ok()?;
            Some((path, (meta.len(), meta.modified().ok()?)))
        };
        Self(paths.into_iter().filter_map(told).collect())
    }

    /// Whether what differs from the old look can be read: Windows locks a file being copied.
    pub fn is_free(&self, old: &Glance) -> bool {
        let changed = self.0.iter().filter(|(path, told)| old.0.get(*path) != Some(told));
        let mut files = changed.map(|(path, _)| path).filter(|path| path.is_file());
        files.all(|path| fs::File::open(path).is_ok())
    }
}

/// The zips the game loads.
pub fn zips(data: &Path, home: &Path) -> io::Result<Vec<Zip>> {
    let mut hashes = Hashes::of(home.join("hashes.json"));
    let mut zips = vec![];
    for entry in fs::read_dir(data)? {
        let path = entry?.path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        // A link to nowhere is not the game's either.
        let Ok(meta) = path.metadata() else { continue };
        if !meta.is_file() || !name.to_lowercase().ends_with(".zip") {
            continue;
        }
        let Hashed { sha, mods, .. } = hashes.get(&path, &meta)?;
        zips.push(Zip { name, sha: sha.clone(), mods: mods.clone() });
    }
    hashes.save()?;
    zips.sort_by_key(|z| z.name.to_lowercase());
    Ok(zips)
}

/// What the game's translation has there, by names in data/.
pub fn texts(data: &Path, home: &Path) -> io::Result<There> {
    let mut hashes = Hashes::of(home.join("texts.json"));
    let mut names = vec![TRANSLATION.to_string(), "data_022.dat".into()];
    for family in fs::read_dir(data.join(FONTS)).into_iter().flatten().flatten() {
        for font in fs::read_dir(family.path()).into_iter().flatten().flatten() {
            let [dir, name] = [family.file_name(), font.file_name()];
            names.push(format!("{FONTS}/{}/{}", dir.to_string_lossy(), name.to_string_lossy()));
        }
    }
    let mut there = There::new();
    for name in names {
        let path = data.join(&name);
        let Ok(meta) = path.metadata() else { continue };
        if meta.is_file() {
            there.insert(name, hashes.get(&path, &meta)?.sha.clone());
        }
    }
    hashes.save()?;
    Ok(there)
}

/// The game's folders lying unpacked by the zips: their files go before those of mods.
/// Fonts lie so in the game itself.
pub fn unpacked(data: &Path) -> Vec<String> {
    let dirs = ["brushes", "gfx", "scripts", "sounds", "ui"];
    let is_alien = |d: &&&str| {
        let mut inside = fs::read_dir(data.join(d)).into_iter().flatten().flatten();
        inside.any(|f| **d != "gfx" || f.file_name() != "fonts")
    };
    dirs.iter().filter(is_alien).map(|d| d.to_string()).collect()
}

/// Each DLC has an archive of its own.
const DLCS: [(&str, &str); 5] = [
    ("data_003.dat", "dlc_lindwurm"),
    ("data_004.dat", "dlc_unhold"),
    ("data_006.dat", "dlc_wildmen"),
    ("data_008.dat", "dlc_desert"),
    ("data_010.dat", "dlc_paladins"),
];

/// Ids of the DLC the game lacks.
pub fn lacks_dlc(data: &Path) -> Vec<&'static str> {
    DLCS.iter().filter(|(file, _)| !data.join(file).exists()).map(|d| d.1).collect()
}

/// The zips taken away from the game's folder, the last ones first.
pub fn removed(home: &Path) -> io::Result<Vec<(PathBuf, Zip)>> {
    let dirs = fs::read_dir(home.join("replaced")).into_iter().flatten();
    let mut dirs = dirs.map(|d| Ok(d?.path())).collect::<io::Result<Vec<_>>>()?;
    dirs.sort();
    let mut found = vec![];
    for dir in dirs.iter().rev().filter(|d| d.is_dir()) {
        found.extend(zips(dir, home)?.into_iter().map(|z| (dir.join(&z.name), z)));
    }
    Ok(found)
}

pub fn is_steams(data: &Path) -> bool {
    data.iter().any(|d| d.eq_ignore_ascii_case("steamapps"))
}

/// An address or a dir, by what the system opens it with.
fn opener(what: impl AsRef<OsStr>) -> Command {
    let mut open = Command::new(if cfg!(windows) { "explorer" } else { "xdg-open" });
    open.arg(what);
    open
}

pub fn start(mut command: Command) -> io::Result<()> {
    let mut child = command.spawn()?;
    // Else it would stay a zombie until we exit.
    thread::spawn(move || child.wait());
    Ok(())
}

/// Shows the dir in the system's file manager.
pub fn show_dir(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    start(opener(dir))
}

/// Starts the game: by Steam when it is Steam's.
pub fn play(data: &Path) -> io::Result<()> {
    const STEAM: &str = "steam://rungameid/365360";
    start(if is_steams(data) {
        opener(STEAM)
    } else {
        let dir = data.with_file_name("win32");
        let mut game = Command::new(dir.join("BattleBrothers.exe"));
        game.current_dir(dir);
        game
    })
}

/// Whether a game of this folder runs: it has the archives open.
#[cfg(target_os = "linux")]
pub fn runs(data: &Path) -> bool {
    let Ok(data) = data.canonicalize() else { return false };
    let archive = data.join(ARCHIVE);
    let me = std::process::id().to_string();
    let processes = fs::read_dir("/proc").into_iter().flatten().flatten();
    processes.filter(|p| p.file_name() != *me).any(|p| {
        let open = fs::read_dir(p.path().join("fd")).into_iter().flatten().flatten();
        let root = data.parent().unwrap();
        fs::read_link(p.path().join("exe")).is_ok_and(|exe| exe.starts_with(root))
            || open.into_iter().any(|f| fs::read_link(f.path()).is_ok_and(|f| f == archive))
    })
}

#[cfg(windows)]
pub fn runs(data: &Path) -> bool {
    use windows_sys::Win32::{Foundation::*, System::Diagnostics::ToolHelp::*, System::Threading::*};
    let root = data.canonicalize().ok().and_then(|d| Some(d.parent()?.to_path_buf()));
    let exe_of = |pid| unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        let (mut path, mut size) = ([0u16; 1024], 1024);
        let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut size);
        CloseHandle(process);
        let path = PathBuf::from(String::from_utf16_lossy(&path[..size as usize]));
        (ok != 0).then(|| path.canonicalize().ok()).flatten()
    };
    unsafe {
        let all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        let mut one: PROCESSENTRY32W = std::mem::zeroed();
        one.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let (mut more, mut runs) = (Process32FirstW(all, &mut one), false);
        while more != 0 && !runs {
            let name = one.szExeFile.split(|c| *c == 0).next().unwrap();
            if String::from_utf16_lossy(name).eq_ignore_ascii_case("BattleBrothers.exe") {
                // A path it doesn't tell may well be ours.
                let exe = exe_of(one.th32ProcessID);
                runs = exe.is_none_or(|e| root.as_ref().is_none_or(|root| e.starts_with(root)));
            }
            more = Process32NextW(all, &mut one);
        }
        CloseHandle(all);
        runs
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn runs(_: &Path) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Temp;

    #[test]
    fn libraries_of_steam() {
        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\Steam Games\"\n\
                   \t\t\"label\"\t\t\"\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"/mnt/games\"\n";
        assert_eq!(libraries(vdf), [Path::new("D:\\Steam Games"), Path::new("/mnt/games")]);
    }

    #[test]
    fn data_from_any_dir_of_the_game() {
        let t = Temp::new();
        t.put("game/data/data_001.dat", "");
        t.put("game/win32/BattleBrothers.exe", "");
        let data = Some(t.path("game/data"));
        let found = ["game", "game/data", "game/win32", ""].map(|d| data_of(&t.path(d)));
        assert_eq!(found, [data.clone(), data.clone(), data, None]);
    }

    #[test]
    fn hashes_are_counted_once() {
        let t = Temp::new();
        t.put("data/b.ZIP", "abc");
        t.put("data/a.txt", "");
        t.put("data/BACKUP/c.zip", "");
        let sha = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let want = [Zip { name: "b.ZIP".into(), sha: sha.into(), mods: vec![] }];
        assert_eq!(zips(&t.path("data"), &t.path("")).unwrap(), want);
        let kept = fs::read_to_string(t.path("hashes.json")).unwrap();
        t.put("hashes.json", &kept.replace(sha, "remembered"));
        assert_eq!(zips(&t.path("data"), &t.path("")).unwrap()[0].sha, "remembered");
        t.put("data/b.ZIP", "abcd");
        assert_eq!(zips(&t.path("data"), &t.path("")).unwrap()[0].sha.len(), 64);
    }

    #[test]
    fn a_look_tells_of_changes() {
        let t = Temp::new();
        t.put("game/data/a.zip", "a");
        t.put("game/data/gfx/fonts/family/font.ttf", "");
        t.put("replaced/day/old.zip", "");
        let look = || Glance::at(Some(&t.path("game/data")), &t.path(""));
        let was = look();
        let is_same = |change: &dyn Fn()| {
            let before = look();
            change();
            look() == before
        };
        let remove = |path: &str| fs::remove_file(t.path(path)).unwrap();
        let same = [
            is_same(&|| ()),
            is_same(&|| t.put("game/data/b.zip", "")),
            is_same(&|| t.put("game/data/a.zip", "ab")),
            is_same(&|| remove("game/data/gfx/fonts/family/font.ttf")),
            is_same(&|| remove("replaced/day/old.zip")),
            is_same(&|| t.put("other/c.zip", "")),
        ];
        assert_eq!(same, [true, false, false, false, false, true]);
        assert_eq!(look().is_free(&was), true);
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_game_with_open_archives_runs() {
        let t = Temp::new();
        t.put("game/data/data_001.dat", "");
        let data = t.path("game/data");
        assert!(!runs(&data));
        let archive = fs::File::open(data.join(ARCHIVE)).unwrap();
        let mut game = std::process::Command::new("cat")
            .arg("-")
            .stdin(std::process::Stdio::piped())
            .stdout(archive)
            .spawn()
            .unwrap();
        assert!(runs(&data));
        game.kill().unwrap();
        game.wait().unwrap();
        assert!(!runs(&data));
    }
}
