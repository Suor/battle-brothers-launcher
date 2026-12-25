//! The game in Russian: its texts, the map's names and the fonts with the letters.
use crate::{catalog::{Catalog, File}, plan::{Plan, Taken}, versions::key};
use std::collections::BTreeMap;

/// Shas of the files there by their names in data/.
pub type There = BTreeMap<String, String>;

pub const FONTS: &str = "gfx/fonts";
/// Ids of the parts, for tasks too.
pub const PARTS: [&str; 3] = ["text", "fonts", "map"];

#[derive(Debug, PartialEq)]
pub enum State {
    Absent,
    There,
    /// Not the one for this version of the game.
    Other,
}

/// What there is to put for a version of the game; when it is unknown, for the newest one.
pub fn files<'a>(part: &str, version: Option<&str>, catalog: &'a Catalog) -> Vec<&'a File> {
    let all = &catalog.translation;
    let game = match version {
        Some(v) => all.games.get(v),
        None => all.games.iter().max_by_key(|(v, _)| key(v)).map(|(_, g)| g),
    };
    match part {
        "fonts" => all.fonts.iter().collect(),
        "text" => game.map(|g| &g.text).into_iter().collect(),
        _ => game.and_then(|g| g.map.as_ref()).into_iter().collect(),
    }
}

fn name(part: &str) -> &'static str {
    if part == "text" { crate::game::TRANSLATION } else { "data_022.dat" }
}

pub fn state(part: &str, wanted: &[&File], there: &There) -> State {
    let is_there = match part {
        "fonts" => !wanted.is_empty() && wanted.iter().all(|f| there.contains_key(&f.name)),
        _ => there.contains_key(name(part)),
    };
    match is_there {
        false => State::Absent,
        true if wanted.iter().all(|f| there.get(&f.name) == Some(&f.sha256)) => State::There,
        true => State::Other,
    }
}

/// Whether the texts there are known to be of another version of the game.
pub fn is_of_another(wanted: &[&File], there: &There, catalog: &Catalog) -> bool {
    let sha = there.get(name("text"));
    let is_known = catalog.translation.games.values().any(|g| Some(&g.text.sha256) == sha);
    is_known && !wanted.iter().any(|f| Some(&f.sha256) == sha)
}

fn taken(name: &str) -> Taken {
    Taken { id: String::new(), version: String::new(), zip: name.into() }
}

/// The texts go with the fonts.
pub fn put(part: &str, version: Option<&str>, there: &There, catalog: &Catalog) -> Plan {
    let mut wanted = files(part, version, catalog);
    if part == "text" && !wanted.is_empty() {
        wanted.extend(files("fonts", version, catalog));
    }
    wanted.retain(|f| there.get(&f.name) != Some(&f.sha256));
    let old = wanted.iter().filter(|f| there.contains_key(&f.name));
    Plan {
        take: old.map(|f| taken(&f.name)).collect(),
        files: wanted.into_iter().cloned().collect(),
        ..Plan::default()
    }
}

/// The map's names go with the texts, the fonts stay: they are good for English too.
pub fn remove(part: &str, there: &There) -> Plan {
    let parts: &[&str] = if part == "text" { &["text", "map"] } else { &["map"] };
    let names = parts.iter().map(|p| name(p)).filter(|n| there.contains_key(*n));
    Plan { take: names.map(taken).collect(), ..Plan::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, sha: &str) -> File {
        File { name: name.into(), sha256: sha.into(), size: 1, url: None }
    }

    fn catalog() -> Catalog {
        serde_json::from_str(
            r#"{"mods": [], "names": {}, "translation": {
                "games": {
                    "1.5.2": {"text": {"name": "data_014.dat", "sha256": "t2", "size": 1},
                              "map": {"name": "data_022.dat", "sha256": "m2", "size": 1}},
                    "1.5.10": {"text": {"name": "data_014.dat", "sha256": "t10", "size": 1}}
                },
                "fonts": [{"name": "gfx/fonts/a.ttf", "sha256": "f", "size": 1}]}}"#,
        )
        .unwrap()
    }

    fn there(files: &[(&str, &str)]) -> There {
        files.iter().map(|(n, s)| (n.to_string(), s.to_string())).collect()
    }

    fn names(plan: &Plan) -> (Vec<&str>, Vec<&str>) {
        let put = plan.files.iter().map(|f| f.sha256.as_str()).collect();
        (put, plan.take.iter().map(|t| t.zip.as_str()).collect())
    }

    #[test]
    fn by_the_version_of_the_game() {
        let c = catalog();
        assert_eq!(files("text", Some("1.5.2"), &c), [&file("data_014.dat", "t2")]);
        assert_eq!(files("text", None, &c), [&file("data_014.dat", "t10")]);
        assert_eq!(files("map", None, &c), Vec::<&File>::new());
        assert_eq!(files("text", Some("2"), &c), Vec::<&File>::new());
    }

    #[test]
    fn states() {
        let c = catalog();
        let wanted = files("text", Some("1.5.2"), &c);
        let texts = |sha| there(&[("data_014.dat", sha)]);
        assert_eq!(state("text", &wanted, &there(&[])), State::Absent);
        assert_eq!(state("text", &wanted, &texts("t2")), State::There);
        assert_eq!(state("text", &wanted, &texts("t10")), State::Other);
        let another = ["t2", "t10", "own"].map(|sha| is_of_another(&wanted, &texts(sha), &c));
        assert_eq!(another, [false, true, false]);
        // The game is newer than any translation.
        assert_eq!(is_of_another(&[], &texts("t2"), &c), true);
        assert_eq!(state("fonts", &[], &texts("t2")), State::Absent);
        assert_eq!(state("fonts", &files("fonts", None, &c), &texts("t2")), State::Absent);
    }

    #[test]
    fn texts_bring_fonts_and_take_the_map_away() {
        let c = catalog();
        let old = there(&[("data_014.dat", "t10"), ("data_022.dat", "m2")]);
        let plan = put("text", Some("1.5.2"), &old, &c);
        assert_eq!(names(&plan), (vec!["t2", "f"], vec!["data_014.dat"]));
        assert_eq!(names(&put("text", Some("2"), &old, &c)), (vec![], vec![]));
        assert_eq!(names(&remove("text", &old)), (vec![], vec!["data_014.dat", "data_022.dat"]));
        assert_eq!(names(&remove("map", &old)), (vec![], vec!["data_022.dat"]));
    }
}
