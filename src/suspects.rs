//! Zips in the game's folder that are there by mistake: extra copies of a mod and packs that mix.
//! The rules are those of `suspicious` in the service.
use crate::{game::Zip, plan::Installed, versions::compare};
use regex_lite::Regex;
use std::{cell::RefCell, cmp::Ordering, collections::HashMap};

/// A zip's name and the version of the mod in it.
pub type Copy = (String, String);

#[derive(Debug, PartialEq)]
pub enum Suspect {
    Copies { id: String, keep: Copy, extra: Vec<Copy> },
    /// Of what they are only the names tell.
    Alike { zips: Vec<String> },
    /// All the zip has comes in the others too.
    Inside { id: String, zip: String, within: Vec<String> },
    /// Both have these mods, of different versions.
    Mixed { ids: Vec<String>, zips: [String; 2] },
}

struct Content<'a> {
    zip: &'a Zip,
    /// Ids and versions, sorted.
    mods: Vec<(String, String)>,
    /// Of the first mod, None for a build of nobody we know.
    build: Option<u32>,
    stem: String,
}

impl Content<'_> {
    fn ids(&self) -> Vec<&str> {
        self.mods.iter().map(|(id, _)| id.as_str()).collect()
    }

    fn version(&self) -> &str {
        self.mods.first().map_or("", |(_, v)| v)
    }

    fn copy(&self) -> Copy {
        (self.zip.name.clone(), self.version().into())
    }

    fn is_within(&self, other: &Self) -> bool {
        let ids = other.ids();
        !self.mods.is_empty() && self.ids().iter().all(|id| ids.contains(id))
    }
}

/// What a zip's name says of its mod, without the tail of Nexus, a version, marks of copies.
fn stem(name: &str) -> String {
    thread_local! {
        static KNOWN: RefCell<HashMap<String, String>> = RefCell::default();
    }
    let make = || stem_of(name);
    KNOWN.with(|k| k.borrow_mut().entry(name.into()).or_insert_with(make).clone())
}

fn stem_of(name: &str) -> String {
    let dated = r" \d+ \S+ \d{4}-\d\d-\d\dT\d\d-\d\dZ \w+";
    let nexus = format!(r"(-\d+-[\w-]*?-?\d{{10}}|{dated})(\.\d+| ?\(\d+\))?\.zip$");
    let marks = r"(\.zip|[ _.-]*(\(\d+\)|tmp|russian|eng|english|v?\d+([._-]\d+)*[a-z]?))$";
    let marks = Regex::new(marks).unwrap();
    let mut left = Regex::new(&nexus).unwrap().replace(name, "").to_lowercase();
    while let Some(m) = marks.find(&left) {
        left.truncate(m.start());
    }
    left.retain(|c| c.is_ascii_alphanumeric());
    left
}

fn contents(at: &Installed) -> Vec<Content<'_>> {
    let mut found: Vec<_> = at
        .by_zip()
        .into_iter()
        .map(|(zip, known)| {
            let told = zip.mods.iter().map(|r| (r.id.clone(), r.version.clone()));
            let mut mods: Vec<_> = told.collect();
            // The catalog tells versions better than the zips themselves.
            for k in &known {
                mods.retain(|(id, _)| *id != k.0);
                mods.push((k.0.clone(), k.1.clone()));
            }
            // Modern Hooks stands for the old ones too.
            if mods.len() > 1 {
                mods.retain(|(id, _)| id != "mod_hooks");
            }
            mods.sort();
            mods.dedup_by(|a, b| a.0 == b.0);
            let build = known.iter().find(|k| Some(&k.0) == mods.first().map(|m| &m.0));
            Content { zip, mods, build: build.and_then(|k| k.2), stem: stem(&zip.name) }
        })
        .collect();
    let unknown = at.unknown.iter();
    found.extend(unknown.map(|zip| {
        Content { zip, mods: vec![], build: None, stem: stem(&zip.name) }
    }));
    found.sort_by_key(|c| c.zip.name.to_lowercase());
    found
}

pub fn suspects(at: &Installed) -> Vec<Suspect> {
    let all = contents(at);
    let mut found = vec![];
    let mut told: Vec<&str> = vec![];
    for (i, a) in all.iter().enumerate().filter(|(_, a)| !a.mods.is_empty()) {
        let mut same: Vec<_> = all[i..].iter().filter(|b| b.ids() == a.ids()).collect();
        if same.len() < 2 || told.contains(&a.zip.name.as_str()) {
            continue;
        }
        told.extend(same.iter().map(|c| c.zip.name.as_str()));
        same.sort_by(|a, b| {
            let newer = compare(b.version(), a.version()).unwrap_or(Ordering::Equal);
            newer.then(b.build.cmp(&a.build))
        });
        found.push(Suspect::Copies {
            id: a.mods[0].0.clone(),
            keep: same[0].copy(),
            extra: same[1..].iter().map(|c| c.copy()).collect(),
        });
    }
    // Names that say too little match others by chance.
    for (i, a) in all.iter().enumerate().filter(|(_, a)| a.stem.len() >= 4) {
        let is_same = |b: &&Content| {
            b.stem == a.stem && (a.mods.is_empty() || b.mods.is_empty())
        };
        let same: Vec<_> = all[i + 1..].iter().filter(is_same).collect();
        if same.is_empty() || told.contains(&a.zip.name.as_str()) {
            continue;
        }
        let zips: Vec<_> = [a].into_iter().chain(same).map(|c| c.zip.name.as_str()).collect();
        told.extend(&zips);
        found.push(Suspect::Alike { zips: zips.iter().map(|z| z.to_string()).collect() });
    }
    for a in all.iter().filter(|a| !told.contains(&a.zip.name.as_str())) {
        let packs = all.iter().filter(|b| a.is_within(b) && !b.is_within(a));
        let within: Vec<_> = packs.map(|b| b.zip.name.clone()).collect();
        if !within.is_empty() {
            let (id, zip) = (a.mods[0].0.clone(), a.zip.name.clone());
            found.push(Suspect::Inside { id, zip, within });
        }
    }
    for (i, a) in all.iter().enumerate() {
        for b in all[i + 1..].iter().filter(|b| !a.is_within(b) && !b.is_within(a)) {
            let differs = |(id, v): &&(String, String)| {
                b.mods.iter().any(|(other, w)| other == id && other_version(v, w))
            };
            let ids: Vec<_> = a.mods.iter().filter(differs).map(|m| m.0.clone()).collect();
            if !ids.is_empty() {
                let zips = [a.zip.name.clone(), b.zip.name.clone()];
                found.push(Suspect::Mixed { ids, zips });
            }
        }
    }
    found
}

fn other_version(a: &str, b: &str) -> bool {
    a != b && compare(a, b) != Some(Ordering::Equal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{contents::Registered, testing::{body, catalog, entry, sha}};

    fn zip(name: &str, mods: &str) -> Zip {
        let one = |m: &str| {
            let (id, version) = m.split_once(' ').unwrap();
            Registered { id: id.into(), version: version.into(), name: String::new() }
        };
        let mods = mods.split(", ").filter(|m| !m.is_empty()).map(one).collect();
        Zip { name: name.into(), sha: sha(name), mods }
    }

    fn found(zips: &[Zip]) -> Vec<Suspect> {
        let c = catalog(&[entry("stdlib", "2.7", "base", "", "")], &[]);
        suspects(&Installed::new(zips, &c))
    }

    fn copy(name: &str, version: &str) -> Copy {
        (name.into(), version.into())
    }

    #[test]
    fn copies() {
        let nexus = "stdlib_2.7 676 2.7 2026-11-29T04-35Z RHOBkXXZR.zip";
        let ours = Zip { sha: sha(&body("stdlib", "2.7")), ..zip(nexus, "stdlib 2.7") };
        let got = found(&[ours, zip("stdlib_TMP.zip", "stdlib 2.7"), zip("a.zip", "mod_a 1")]);
        let (id, extra) = ("stdlib".into(), vec![copy(nexus, "2.7")]);
        // One changed by hand is worth more.
        let keep = copy("stdlib_TMP.zip", "2.7");
        assert_eq!(got, [Suspect::Copies { id, keep, extra }]);

        let got = found(&[zip("new.zip", "mod_a 1.10"), zip("old.zip", "mod_a 1.9")]);
        let (id, extra) = ("mod_a".into(), vec![copy("old.zip", "1.9")]);
        assert_eq!(got, [Suspect::Copies { id, keep: copy("new.zip", "1.10"), extra }]);
    }

    #[test]
    fn alike_by_names_only() {
        let names = ["mod_buff-102-1-0-0-1597409312.zip", "mod_buff (1).zip", "mod_bu.zip"];
        let got = found(&names.map(|n| zip(n, "")));
        let zips = vec![names[1].to_string(), names[0].to_string()];
        assert_eq!(got, [Suspect::Alike { zips }]);
        // Different mods whatever the names are.
        assert_eq!(found(&[zip("pack 1.zip", "mod_a 1"), zip("pack 2.zip", "mod_b 1")]), []);
    }

    #[test]
    fn packs() {
        let (family, part) = (zip("Family.zip", "mod_f 1, mod_p 2"), zip("Part.zip", "mod_p 1"));
        let (id, zip_name) = ("mod_p".into(), "Part.zip".into());
        let inside = Suspect::Inside { id, zip: zip_name, within: vec!["Family.zip".into()] };
        assert_eq!(found(&[family, part]), [inside]);

        let one = zip("One.zip", "mod_a 1, mod_shared 1.3, mod_same 1.0");
        let two = zip("Two.zip", "mod_b 1, mod_shared 2.1, mod_same 1.0.0");
        let zips = ["One.zip".into(), "Two.zip".into()];
        let mixed = Suspect::Mixed { ids: vec!["mod_shared".into()], zips };
        assert_eq!(found(&[one, two]), [mixed]);
    }

    #[test]
    fn old_and_modern_hooks_live_together() {
        let modern = zip("modern.zip", "mod_hooks 21, mod_modern_hooks 0.7");
        assert_eq!(found(&[modern, zip("mod_hooks.zip", "mod_hooks 20")]), []);
    }
}
