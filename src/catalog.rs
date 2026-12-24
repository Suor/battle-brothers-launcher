//! What service/prep/launcher_catalog.py writes.
use serde::Deserialize;
use std::{collections::HashMap, fs, path::Path};

#[derive(Deserialize)]
pub struct Catalog {
    pub mods: Vec<Mod>,
    /// Names of the mods others mention that aren't in the catalog.
    names: HashMap<String, String>,
}

#[derive(Deserialize)]
pub struct Mod {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub summary: String,
    pub description: Vec<Block>,
    pub images: Vec<Picture>,
    pub thumb: Option<String>,
    pub reqs: Vec<(String, String)>,
    pub conflicts: Vec<(String, String, Option<String>)>,
    pub game: Vec<String>,
    pub dlc: Vec<String>,
    pub links: Links,
}

/// The file under catalog/, its width and height.
pub type Picture = (String, f32, f32);

#[derive(Deserialize)]
pub struct Links {
    pub nexus: Option<String>,
    pub github: Option<String>,
}

#[derive(Deserialize)]
pub struct Block {
    pub kind: Kind,
    /// Text and its style: "", "b", "i" or "bi".
    pub runs: Vec<(String, String)>,
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
pub enum Kind {
    #[serde(rename = "h")]
    Heading,
    #[serde(rename = "p")]
    Paragraph,
    #[serde(rename = "li")]
    Item,
}

impl Catalog {
    pub fn load(dir: &Path) -> Self {
        let path = dir.join("catalog.json");
        let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    pub fn position(&self, id: &str) -> Option<usize> {
        self.mods.iter().position(|m| m.id == id)
    }

    pub fn name_of(&self, id: &str) -> String {
        match self.position(id) {
            Some(i) => self.mods[i].name.clone(),
            None => self
                .names
                .get(id)
                .cloned()
                .unwrap_or_else(|| id.to_string()),
        }
    }
}

impl Mod {
    /// Whether every word of the query is in the name or the id.
    pub fn matches(&self, query: &str) -> bool {
        let text = format!("{} {}", self.name, self.id).to_lowercase();
        query
            .to_lowercase()
            .split_whitespace()
            .all(|word| text.contains(word))
    }
}

/// `>=1.2,<2` in words.
pub fn spec_text(spec: &str) -> String {
    let words = [
        (">=", "от"),
        ("<=", "до"),
        ("==", "только"),
        ("!=", "кроме"),
        (">", "выше"),
        ("<", "ниже"),
    ];
    let clause = |c: &str| {
        let found = words
            .iter()
            .find_map(|(op, word)| Some((word, c.strip_prefix(op)?)));
        found.map_or(c.to_string(), |(word, version)| format!("{word} {version}"))
    };
    spec.split(',')
        .filter(|c| !c.is_empty())
        .map(clause)
        .collect::<Vec<_>>()
        .join(", ")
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

    #[test]
    fn specs_in_words() {
        let words = [">=1.2,<2", "", "==1.0", "!=3", ">1", "<=1.0-beta"].map(spec_text);
        assert_eq!(
            words,
            [
                "от 1.2, ниже 2",
                "",
                "только 1.0",
                "кроме 3",
                "выше 1",
                "до 1.0-beta"
            ]
        );
    }

    #[test]
    fn matches_all_words() {
        let json = r#"{"id": "mod_EIMO", "name": "End's Inventory", "version": "1", "author": "",
            "summary": "", "description": [], "images": [], "thumb": null, "reqs": [],
            "conflicts": [], "game": [], "dlc": [], "links": {}}"#;
        let m: Mod = serde_json::from_str(json).unwrap();
        let found = ["", "eimo", "inv END", "inv legends"].map(|q| m.matches(q));
        assert_eq!(found, [true, true, true, false]);
    }
}
