//! What the catalog builder writes.
use crate::{failure::Failure, versions::key};
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Deserialize, Default)]
pub struct Catalog {
    pub mods: Vec<Mod>,
    /// Zips of all mods and versions we have met, by their sha256.
    #[serde(skip)]
    pub known: HashMap<String, Known>,
    /// Versions in Russian are preferred, see `speak`.
    #[serde(skip)]
    pub russian: bool,
    #[serde(default)]
    pub translation: Translation,
    /// Names of the mods others mention that aren't in the catalog.
    names: HashMap<String, String>,
}

/// Of the game itself into Russian; names of files are those in data/.
#[derive(Deserialize, Default)]
pub struct Translation {
    /// By the game's version.
    pub games: HashMap<String, GameTexts>,
    pub fonts: Vec<File>,
}

#[derive(Deserialize)]
pub struct GameTexts {
    pub text: File,
    /// Names on the world map.
    #[serde(default)]
    pub map: Option<File>,
}

/// The id, the version, the number of our build of it, whether it is a build in Russian.
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[rustfmt::skip]
pub struct Known(pub String, pub String, pub Option<u32>, #[serde(default)] pub bool);

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct File {
    pub name: String,
    pub sha256: String,
    pub size: u64,
    /// Where its author keeps it, ours is the spare one.
    #[serde(default)]
    pub url: Option<String>,
}

/// A version of a mod.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    #[serde(default)]
    pub build: Option<u32>,
    pub file: File,
    pub reqs: Vec<(String, String)>,
    pub conflicts: Vec<(String, String, Option<String>)>,
    pub dlc: Vec<String>,
    /// Why this version shouldn't be used.
    #[serde(default)]
    pub broken: Option<String>,
    #[serde(default)]
    pub russian: Option<Russian>,
    /// What it registers itself as where that isn't its version.
    #[serde(default)]
    pub registered: Option<String>,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Russian {
    /// Ids of the mods that translate it, none for a build in Russian.
    pub by: Vec<String>,
    /// Translated by a machine.
    pub machine: bool,
}

#[derive(Deserialize)]
pub struct Mod {
    pub id: String,
    /// When, in ISO.
    #[serde(default)]
    pub updated: String,
    /// How many players' logs we have seen it in.
    #[serde(default)]
    pub logs: u32,
    #[serde(flatten)]
    en: Texts,
    #[serde(default)]
    ru: Option<Texts>,
    /// The one to put: the newest, or the last translated one, see `Catalog::speak`.
    #[serde(flatten)]
    pub release: Release,
    /// The rest of those there are, the better first, put when another mod needs them.
    #[serde(default)]
    pub others: Vec<Release>,
    pub author: String,
    /// The file under catalog/, its width and height.
    pub images: Vec<(String, u32, u32)>,
    #[serde(default)]
    pub banner: Option<(String, u32, u32)>,
    /// The name is drawn on the banner.
    #[serde(default)]
    pub titled: bool,
    #[serde(default)]
    pub fits: Fits,
    /// Its versions for the large mods, their ids by "legends" and "reforged".
    #[serde(default)]
    pub instead: HashMap<String, String>,
    pub links: Links,
    #[serde(default)]
    pub category: Option<String>,
    /// A part of another mod, of no use alone.
    #[serde(default)]
    pub part: bool,
}

/// What is known of it.
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Fits {
    /// To a started campaign and out of it.
    pub add: Option<bool>,
    pub remove: Option<bool>,
    pub legends: Option<bool>,
    pub reforged: Option<bool>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Texts {
    pub name: String,
    pub summary: String,
    pub description: Vec<Block>,
    /// Versions, the newest first, and what is new in them; in Russian of those translated.
    pub changes: Vec<(String, Vec<String>)>,
}

#[derive(Deserialize)]
pub struct Links {
    pub nexus: Option<String>,
    pub github: Option<String>,
}

#[derive(Deserialize)]
pub struct Block {
    /// "h", "p" or "li".
    pub kind: String,
    /// Text and its style: "", "b", "i" or "bi".
    pub runs: Vec<(String, String)>,
}

impl Catalog {
    pub fn parse(catalog: &[u8], known: &[u8]) -> Result<Self, Failure> {
        let bad = |e: serde_json::Error| Failure::BadCatalog(e.to_string());
        let mut catalog: Self = serde_json::from_slice(catalog).map_err(bad)?;
        catalog.known = serde_json::from_slice(known).map_err(bad)?;
        // They become paths, which must not lead out of our dirs.
        let plain = |s: &str| !s.contains(['/', '\\', ':']) && !s.starts_with('.');
        let files = catalog.mods.iter().flat_map(|m| m.releases().map(|r| &r.file));
        let bad_name = |f: &&File| {
            !plain(&f.name) || !f.name.to_lowercase().ends_with(".zip") || !plain(&f.sha256)
        };
        if let Some(f) = files.into_iter().find(bad_name) {
            return Err(Failure::BadCatalog(format!("a file named {}", f.name)));
        }
        Ok(catalog)
    }

    /// Chooses which versions to put: in Russian the last translated ones, where there are any.
    pub fn speak(&mut self, russian: bool) {
        self.russian = russian;
        let rank = |r: &Release| {
            (if russian { r.russian.is_some() } else { !r.is_russian_build() }, key(&r.version))
        };
        for m in &mut self.mods {
            m.others.insert(0, m.release.clone());
            m.others.sort_by_key(|r| std::cmp::Reverse(rank(r)));
            m.release = m.others.remove(0);
        }
    }

    /// Whether the mod's release, the newest for None, is in Russian for the game in it. What
    /// translates others is too.
    pub fn speaks_russian(&self, id: &str, release: Option<&Release>) -> bool {
        let is_translated = |m: &Mod| {
            let r = release.unwrap_or(&m.release);
            r.russian.as_ref().is_some_and(|r| release.is_some() || !r.by.is_empty())
        };
        let translates = |m: &Mod| {
            m.release.russian.as_ref().is_some_and(|r| r.by.iter().any(|by| by == id))
        };
        let is_so = || self.get(id).is_some_and(is_translated) || self.mods.iter().any(translates);
        self.russian && is_so()
    }

    /// The parts of a mod: those it requires, and those of its kind that require it.
    pub fn parts<'a>(&'a self, m: &'a Mod) -> impl Iterator<Item = &'a Mod> {
        self.mods.iter().filter(move |p| {
            let requires = |a: &Mod, b: &Mod| a.release.needs(&b.id);
            p.part && !m.part && (requires(m, p) || p.category == m.category && requires(p, m))
        })
    }

    /// Itself or through what it needs.
    pub fn needs(&self, m: &Mod, id: &str) -> bool {
        let (mut seen, mut queue) = (vec![m.id.as_str()], vec![m]);
        while let Some(m) = queue.pop() {
            for (need, _) in &m.release.reqs {
                if need == id {
                    // Its own parts may need it back
                    return seen[0] != id;
                }
                if !seen.contains(&need.as_str()) {
                    seen.push(need);
                    queue.extend(self.get(need));
                }
            }
        }
        false
    }

    pub fn position(&self, id: &str) -> Option<usize> {
        self.mods.iter().position(|m| m.id == id)
    }

    pub fn get(&self, id: &str) -> Option<&Mod> {
        self.mods.iter().find(|m| m.id == id)
    }

    pub fn name_of<'a>(&'a self, id: &'a str, ru: bool) -> &'a str {
        match self.position(id) {
            Some(i) => self.mods[i].name(ru),
            None => self.names.get(id).map_or(id, String::as_str),
        }
    }
}

impl Release {
    pub fn is_russian_build(&self) -> bool {
        self.russian.as_ref().is_some_and(|r| r.by.is_empty())
    }

    pub fn needs(&self, id: &str) -> bool {
        self.reqs.iter().any(|(i, _)| i == id)
    }
}

impl Mod {
    /// The newest one but builds in Russian.
    pub fn english(&self) -> Option<&Release> {
        let all: Vec<_> = self.releases().filter(|r| !r.is_russian_build()).collect();
        all.into_iter().rev().max_by_key(|r| key(&r.version))
    }

    pub fn russian_build(&self) -> Option<&Release> {
        let all = self.releases().filter(|r| r.is_russian_build());
        all.max_by_key(|r| key(&r.version))
    }

    /// The one to put goes first.
    pub fn releases(&self) -> impl Iterator<Item = &Release> {
        [&self.release].into_iter().chain(&self.others)
    }

    pub fn of_version(&self, version: &str) -> Option<&Release> {
        self.releases().find(|r| r.version == version)
    }

    fn text<'a, T: ?Sized>(
        &'a self,
        ru: bool,
        get: impl Fn(&'a Texts) -> Option<&'a T>,
    ) -> Option<&'a T> {
        let translated = self.ru.as_ref().filter(|_| ru).and_then(&get);
        translated.or_else(|| get(&self.en))
    }

    pub fn name(&self, ru: bool) -> &str {
        self.text(ru, |t| Some(t.name.as_str()).filter(|s| !s.is_empty())).unwrap_or(&self.id)
    }

    pub fn summary(&self, ru: bool) -> &str {
        self.text(ru, |t| Some(t.summary.as_str()).filter(|s| !s.is_empty())).unwrap_or("")
    }

    pub fn description(&self, ru: bool) -> &[Block] {
        let get = |t| Some(&Texts::blocks(t)[..]).filter(|b| !b.is_empty());
        self.text(ru, get).unwrap_or(&[])
    }

    /// Of each version, in Russian where they are translated.
    pub fn changes(&self, ru: bool) -> impl Iterator<Item = &(String, Vec<String>)> {
        let translated = self.ru.as_ref().filter(|_| ru).map_or(&[][..], |t| &t.changes);
        let all = self.en.changes.iter();
        all.map(|c| translated.iter().find(|(v, _)| *v == c.0).unwrap_or(c))
    }

    /// The picture to know it by.
    pub fn face(&self) -> Option<&str> {
        self.banner.as_ref().or(self.images.first()).map(|p| p.0.as_str())
    }

    pub fn authors(&self) -> impl Iterator<Item = &str> {
        let all = self.author.split(", ").flat_map(|a| a.split(" and "));
        all.flat_map(|a| a.split(" - ")).filter(|a| !a.is_empty())
    }

    pub fn is_by(&self, author: &str) -> bool {
        // "MSU Team" and "MSUTeam" are the same ones.
        let plain = |a: &str| a.replace(' ', "").to_lowercase();
        self.authors().any(|a| plain(a) == plain(author))
    }

    /// Whether every word of the query is in a name, in either language, in the id or the author.
    pub fn matches(&self, query: &str) -> bool {
        let names = [self.name(true), self.name(false), &self.id, &self.author];
        let text = names.join(" ").to_lowercase();
        query.to_lowercase().split_whitespace().all(|word| text.contains(word))
    }
}

impl Texts {
    fn blocks(&self) -> &Vec<Block> {
        &self.description
    }
}

/// `>=1.2,<2` in words.
pub fn spec_text(spec: &str, ru: bool) -> String {
    let words = [
        (">=", "от", "from"),
        ("<=", "до", "up to"),
        ("==", "только", "only"),
        ("!=", "кроме", "except"),
        (">", "выше", "above"),
        ("<", "ниже", "below"),
    ];
    if ["", "*"].contains(&spec) {
        return if ru { "любая версия" } else { "any version" }.into();
    }
    let clause = |c: &str| {
        let found = words
            .iter()
            .find_map(|(op, r, e)| Some((if ru { r } else { e }, c.strip_prefix(op)?)));
        found.map_or(c.to_string(), |(word, version)| format!("{word} {version}"))
    };
    spec.split(',').map(clause).collect::<Vec<_>>().join(", ")
}

/// The DLC's title in shops, which has no translation.
pub fn dlc_name(id: &str) -> &str {
    match id {
        "dlc_lindwurm" => "Lindwurm",
        "dlc_unhold" => "Beasts & Exploration",
        "dlc_wildmen" => "Warriors of the North",
        "dlc_desert" => "Blazing Deserts",
        "dlc_paladins" => "Of Flesh and Faith",
        _ => id,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{catalog, entry, texts};

    fn eimo(extra: &str) -> Mod {
        let json = r#"{"id": "mod_EIMO", "name": "End's Inventory", "version": "1", "author": "",
            "summary": "Sorts", "description": [], "images": [], "thumb": null, "reqs": [],
            "conflicts": [], "game": [], "dlc": [], "links": {}, "updated": "", "added": "",
            "size": 1, "file": {"name": "a.zip", "sha256": "0", "size": 1}"#;
        serde_json::from_str(&format!("{json}{extra}}}")).unwrap()
    }

    #[test]
    fn specs_in_words() {
        let ru = [">=1.2,<2", "", "*", "==1.0", "<=1.0-beta"].map(|s| spec_text(s, true));
        let any = "любая версия";
        assert_eq!(ru, ["от 1.2, ниже 2", any, any, "только 1.0", "до 1.0-beta"]);
        assert_eq!(spec_text("!=3,>1", false), "except 3, above 1");
    }

    #[test]
    fn a_file_out_of_the_dir_is_refused() {
        let entry = entry("a", "1", "base", "", "").replace("a-1.zip", "../a-1.zip");
        let [catalog, known] = texts(&[entry], &[]);
        let why = Catalog::parse(catalog.as_bytes(), known.as_bytes()).err();
        assert_eq!(why, Some(Failure::BadCatalog("a file named ../a-1.zip".into())));
    }

    #[test]
    fn parts_of_a_mod() {
        let c = catalog(&[
            entry("big", "1", "overhaul", "lib art_part", ""),
            entry("other", "1", "overhaul", "lib", ""),
            entry("lib", "1", "base", "", ""),
            entry("art_part", "1", "overhaul", "", ""),
            entry("more_part", "1", "overhaul", "other lib", ""),
        ], &[]);
        let parts = |i: usize| c.parts(&c.mods[i]).map(|p| p.id.as_str()).collect::<Vec<_>>();
        assert_eq!([parts(0), parts(1), parts(2)], [vec!["art_part"], vec!["more_part"], vec![]]);
    }

    #[test]
    fn matches_all_words_in_both_languages() {
        let mut m = eimo(r#", "ru": {"name": "Инвентарь Энда"}"#);
        m.author = "Enduriel".into();
        let queries = ["", "eimo", "inv END", "инв", "enduriel инв", "inv legends"];
        assert_eq!(queries.map(|q| m.matches(q)), [true, true, true, true, true, false]);
    }

    #[test]
    fn tells_authors_apart() {
        let mut m = eimo("");
        assert_eq!(m.authors().count(), 0);
        m.author = "Vilain Joueur - Sato - Bringer and MSU Team".into();
        let authors: Vec<_> = m.authors().collect();
        assert_eq!(authors, ["Vilain Joueur", "Sato", "Bringer", "MSU Team"]);
        assert_eq!(["Sato", "MSUTeam", "jcsato"].map(|a| m.is_by(a)), [true, true, false]);
    }

    #[test]
    fn untranslated_falls_back_to_english() {
        let m = eimo(r#", "ru": {"name": "Инвентарь"}"#);
        assert_eq!((m.name(true), m.name(false)), ("Инвентарь", "End's Inventory"));
        assert_eq!((m.summary(true), m.category.is_none(), m.part), ("Sorts", true, false));
    }
}
