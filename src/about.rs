//! What the game itself is: its version, its shop and its translation.
use crate::game;
use regex_lite::Regex;
use std::{fs, io::Read, path::Path};
use zip::ZipArchive;

#[derive(Default, Debug, PartialEq)]
pub struct About {
    pub version: Option<String>,
    pub shop: Option<&'static str>,
    /// Of the game's translation into Russian, "" when it doesn't tell.
    pub translation: Option<String>,
}

pub fn read(data: &Path) -> About {
    let dir = data.parent().unwrap_or(data);
    let exe = fs::read(dir.join("win32/BattleBrothers.exe"));
    let translation = data.join(game::TRANSLATION);
    About {
        version: exe.ok().and_then(|bytes| file_version(&bytes)),
        shop: shop(data, dir),
        translation: translation.is_file().then(|| told_by_menu(&translation).unwrap_or_default()),
    }
}

fn shop(data: &Path, dir: &Path) -> Option<&'static str> {
    if game::is_steams(data) {
        return Some("Steam");
    }
    let names = fs::read_dir(dir).into_iter().flatten().flatten().map(|f| f.file_name());
    let mut names = names.map(|n| n.to_string_lossy().to_lowercase());
    names.any(|n| n.starts_with("goggame")).then_some("GOG")
}

/// From the resources of an exe.
fn file_version(exe: &[u8]) -> Option<String> {
    let wide = |s: &str| s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
    let name = wide("FileVersion");
    let at = exe.windows(name.len()).position(|w| w == name)? + name.len();
    let chars = exe[at..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]]));
    let value = chars.skip_while(|c| *c == 0).take(32).take_while(|c| *c != 0);
    let value = String::from_utf16_lossy(&value.collect::<Vec<_>>());
    Some(value.replace(',', ".").replace(' ', "")).filter(|v| v.starts_with(char::is_numeric))
}

/// The main menu shows the version of the translation.
fn told_by_menu(translation: &Path) -> Option<String> {
    let mut zip = ZipArchive::new(fs::File::open(translation).ok()?).ok()?;
    let mut script = vec![];
    let name = "scripts/ui/screens/menu/main_menu_screen.cnut";
    zip.by_name(name).ok()?.read_to_end(&mut script).ok()?;
    let version = Regex::new(r"Русификатор\D*(\d+(?:\.\d+)*)").unwrap();
    strings(&script).find_map(|s| Some(version.captures(&s)?[1].to_string()))
}

/// The strings of a compiled script.
fn strings(script: &[u8]) -> impl Iterator<Item = String> {
    const STRING: [u8; 4] = 0x0800_0010_u32.to_le_bytes();
    let found = script.windows(4).enumerate().filter(|(_, w)| *w == STRING);
    found.filter_map(|(i, _)| {
        let size = u32::from_le_bytes(script.get(i + 4..i + 8)?.try_into().unwrap());
        let mut text = script.get(i + 8..i + 8 + size as usize)?.to_vec();
        decrypt(&mut text);
        String::from_utf8(text).ok()
    })
}

/// The game's cipher, XXTEA with a key of its own; the tail less than a word is left as it is.
fn decrypt(bytes: &mut [u8]) {
    const KEY: [u32; 4] = [238_473_842, 20_047_425, 14_005, 978_629_342];
    const DELTA: u32 = 0x9e37_79b9;
    let words = bytes.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap()));
    let mut v: Vec<u32> = words.collect();
    let n = v.len();
    if n < 2 {
        return;
    }
    for round in (1..=6 + 52 / n as u32).rev() {
        let sum = round.wrapping_mul(DELTA);
        for p in (0..n).rev() {
            let (y, z) = (v[(p + 1) % n], v[(p + n - 1) % n]);
            let a = ((z >> 5) ^ (y << 2)).wrapping_add((y >> 3) ^ (z << 4));
            let key = KEY[(p & 3) ^ (sum >> 2 & 3) as usize];
            v[p] = v[p].wrapping_sub(a ^ (sum ^ y).wrapping_add(key ^ z));
        }
    }
    for (c, word) in bytes.chunks_exact_mut(4).zip(v) {
        c.copy_from_slice(&word.to_le_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Temp;

    #[test]
    fn version_of_an_exe() {
        let wide = |s: &str| s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
        let exe = [b"MZ1".to_vec(), wide("FileVersion\0\0"), wide("1, 5,2,3\0\0x")].concat();
        assert_eq!(file_version(&exe), Some("1.5.2.3".into()));
        assert_eq!(file_version(b"MZ"), None);
    }

    #[test]
    fn shops() {
        let t = Temp::new();
        t.put("game/goggame-1.info", "");
        t.put("other/data/data_001.dat", "");
        let of = |dir: &str| shop(&t.path(dir).join("data"), &t.path(dir));
        assert_eq!([of("game"), of("other")], [Some("GOG"), None]);
        assert_eq!(of("steamapps/common/game"), Some("Steam"));
    }

    /// "MainMenuScreen", as the game's own menu keeps it.
    #[test]
    fn strings_of_a_script() {
        let text = include_bytes!("../tests/menu_string.bin");
        assert_eq!(strings(text).collect::<Vec<_>>(), ["MainMenuScreen"]);
    }
}
