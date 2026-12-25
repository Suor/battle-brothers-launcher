//! What tests share.
use crate::catalog::Catalog;
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU32, Ordering},
};

/// A dir gone after the test.
pub struct Temp(PathBuf);

impl Temp {
    pub fn new() -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!("bbm-launcher-test-{}-{n}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    pub fn put(&self, name: &str, text: &str) {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// Files of the dir and their text.
    pub fn files(&self, dir: &str) -> Vec<(String, String)> {
        files(&self.path(dir))
    }
}

fn files(dir: &Path) -> Vec<(String, String)> {
    let mut found = vec![];
    for entry in fs::read_dir(dir).into_iter().flatten() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_string();
        if path.is_dir() {
            found.extend(files(&path).into_iter().map(|(f, text)| (format!("{name}/{f}"), text)));
        } else {
            found.push((name, fs::read_to_string(path).unwrap()));
        }
    }
    found.sort();
    found
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn sha(text: &str) -> String {
    crate::source::hex(Sha256::new_with_prefix(text))
}

/// The text of a mod's zip of that version.
pub fn body(id: &str, version: &str) -> String {
    format!("{id} {version}")
}

/// A mod for `catalog`: `reqs` and `conflicts` are "id>=1 other".
pub fn entry(id: &str, version: &str, category: &str, reqs: &str, conflicts: &str) -> String {
    let specs = |text: &str, tail: &str| {
        let one = |s: &str| {
            let at = s.find(['<', '>', '=', '!', '~']).unwrap_or(s.len());
            format!("[\"{}\", \"{}\"{tail}]", &s[..at], &s[at..])
        };
        text.split_whitespace().map(one).collect::<Vec<_>>().join(", ")
    };
    let (body, part) = (body(id, version), id.ends_with("_part"));
    format!(
        r#"{{"id": "{id}", "name": "{id}", "version": "{version}", "build": null,
        "category": "{category}", "part": {part}, "broken": null, "author": "", "summary": "",
        "description": [], "ru": null, "images": [], "reqs": [{}], "conflicts": [{}],
        "dlc": [], "links": {{}},
        "file": {{"name": "{id}-{version}.zip", "sha256": "{}", "size": {}}}}}"#,
        specs(reqs, ""),
        specs(conflicts, ", \"why\""),
        sha(&body),
        body.len(),
    )
}

/// The texts of catalog.json and known.json, where `old` are ids and versions out of the catalog.
pub fn texts(entries: &[String], old: &[(&str, &str)]) -> [String; 2] {
    let catalog = format!(r#"{{"mods": [{}], "names": {{}}}}"#, entries.join(","));
    let mods = serde_json::from_str::<serde_json::Value>(&catalog).unwrap();
    let text = |v: &serde_json::Value| v.as_str().unwrap().to_string();
    let ours = mods["mods"].as_array().unwrap().iter();
    let ours = ours.map(|m| (text(&m["id"]), text(&m["version"])));
    let old = old.iter().map(|(id, v)| (id.to_string(), v.to_string()));
    let known = old.chain(ours).map(|(id, v)| {
        format!(r#""{}": ["{id}", "{v}", null]"#, sha(&body(&id, &v)))
    });
    [catalog, format!("{{{}}}", known.collect::<Vec<_>>().join(","))]
}

pub fn catalog(entries: &[String], old: &[(&str, &str)]) -> Catalog {
    let [catalog, known] = texts(entries, old);
    Catalog::parse(catalog.as_bytes(), known.as_bytes()).unwrap()
}
