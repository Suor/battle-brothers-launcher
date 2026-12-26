//! What to do with the game's zips to install or remove mods, and what is wrong with that.
use crate::{
    catalog::{Catalog, File, Known, Mod, Release},
    game::Zip,
    versions::{compare, key, matches},
};
use std::{
    cmp::{Ordering, Reverse},
    collections::{BTreeMap, HashMap},
    path::PathBuf,
};

/// What lies in the game's folder, as far as the catalog knows it.
#[derive(Default)]
pub struct Installed {
    /// By mod id; more than one zip of a mod is an accident.
    mods: BTreeMap<String, Vec<(Zip, Known)>>,
    pub unknown: Vec<Zip>,
    /// Ids of mods and the unknown zips that look like them.
    alike: HashMap<String, String>,
}

#[derive(Debug, PartialEq)]
pub enum State<'a> {
    Absent,
    /// The version there, which may be newer than the catalog's.
    Installed(&'a str),
    Outdated(&'a str),
    /// It is fine itself, but not all it needs is.
    Incomplete(&'a str),
}

#[derive(Debug, PartialEq, Clone)]
pub struct Put {
    /// In the catalog.
    pub index: usize,
    pub release: Release,
    /// The version it takes the place of.
    pub from: Option<String>,
}

#[derive(Debug, PartialEq, Clone)]
pub struct Taken {
    pub id: String,
    pub version: String,
    pub zip: String,
}

/// A mod taken away before, which can be put back as it was.
#[derive(Debug, PartialEq, Clone)]
pub struct Removed {
    pub id: String,
    /// As it calls itself, "" when it doesn't.
    pub name: String,
    pub version: String,
    pub modified: bool,
    pub in_russian: bool,
    /// Its own and those of its parts.
    pub zips: Vec<PathBuf>,
    /// All that is in them, with versions.
    pub mods: Vec<(String, String)>,
}

/// New versions not translated yet of mods that are in Russian now.
#[derive(Debug, PartialEq, Clone)]
pub struct Held {
    /// All that become English with them, the main one first.
    pub ids: Vec<String>,
    /// Ids, the versions there and the new ones.
    pub newer: Vec<(String, String, String)>,
}

/// Ids of mods and what is wrong with them.
#[derive(Debug, PartialEq, Clone)]
pub enum Problem {
    Broken { id: String, why: String },
    /// `has`: the version that is or will be there, None for no such mod.
    Lacks { id: String, needs: String, spec: String, has: Option<String> },
    Conflict { id: String, with: String, spec: String, why: Option<String> },
    /// The mod would go while this one needs it.
    Needed { id: String, by: String },
    /// They are in Russian now, what comes isn't.
    English { ids: Vec<String> },
    /// Someone's own builds, in whose place come the usual ones of the same version.
    Modified { ids: Vec<String> },
    /// These would go with the mod, being in the same zip.
    Together { id: String, with: Vec<String> },
    /// An unknown zip that looks like the mod: one needed is not put then.
    Lookalike { id: String, zip: String },
}

#[derive(Debug, Default, PartialEq, Clone)]
pub struct Plan {
    pub put: Vec<Put>,
    /// Of the game's translation.
    pub files: Vec<File>,
    /// The zips to take away: of versions replaced and of mods removed.
    pub take: Vec<Taken>,
    pub back: Option<Removed>,
    pub problems: Vec<Problem>,
}

fn is_older(there: &Known, r: &Release) -> bool {
    match compare(&there.1, &r.version) {
        Some(Ordering::Less) => true,
        Some(Ordering::Equal) => there.2 < r.build,
        Some(Ordering::Greater) => false,
        None => there.1 != r.version,
    }
}

/// Names of zips and ids spelled alike.
fn stem(s: &str) -> String {
    let plain = s.to_lowercase().replace(|c: char| !c.is_alphanumeric(), "_");
    plain.strip_prefix("mod_").unwrap_or(&plain).to_string()
}

/// The mod whose id the zip's name begins with, the longest of them.
fn looks_like(zip: &str, catalog: &Catalog) -> Option<String> {
    let name = stem(zip);
    let begins = |id: &String| {
        let rest = name.strip_prefix(&stem(id));
        rest.is_some_and(|r| r.is_empty() || r.starts_with('_'))
    };
    catalog.mods.iter().map(|m| &m.id).filter(|id| begins(id)).max_by_key(|id| id.len()).cloned()
}

/// Of a zip we didn't make or meet: newer than any build of ours of the same version.
const MODIFIED: Option<u32> = Some(u32::MAX);

/// The mods of a zip: of one met before by its hash, else by what it registers.
fn in_zip(zip: &Zip, catalog: &Catalog) -> Vec<Known> {
    let met = catalog.known.get(&zip.sha);
    let is_russian = met.is_some_and(|k| k.3) || zip.name.to_lowercase().contains("russian");
    let listed = |id: &str| catalog.get(id).is_some();
    let several = zip.mods.iter().filter(|r| listed(&r.id)).count() > 1;
    if let Some(k) = met.filter(|_| !several) {
        return vec![k.clone()];
    }
    let build = if met.is_some() { None } else { MODIFIED };
    let told = zip.mods.iter().filter(|r| !r.version.is_empty());
    told.map(|r| {
        let mut releases = catalog.get(&r.id).into_iter().flat_map(|m| m.releases());
        let same = releases.find(|x| {
            let told = x.registered.as_ref().and_then(|v| compare(v, &r.version));
            told == Some(Ordering::Equal)
        });
        let version = same.map_or(&r.version, |x| &x.version).clone();
        Known(r.id.clone(), version, build, is_russian)
    })
    .collect()
}

/// The one the zip is: others only register from it. The catalog's go first, then one the zip is
/// named for.
fn main_of<'a>(zip: &Zip, mods: &'a [Known], catalog: &Catalog) -> Option<&'a Known> {
    let name = stem(&zip.name);
    let named = |id: &str| if name.starts_with(&stem(id)) { id.len() } else { 0 };
    // Of equal ones max_by_key gives the last
    mods.iter().rev().max_by_key(|k| (catalog.position(&k.0).is_some(), named(&k.0)))
}

impl Installed {
    pub fn new(zips: &[Zip], catalog: &Catalog) -> Self {
        let mut found = Self::default();
        for zip in zips {
            let known = in_zip(zip, catalog);
            if known.is_empty() {
                let id = looks_like(&zip.name, catalog);
                found.alike.extend(id.map(|id| (id, zip.name.clone())));
                found.unknown.push(zip.clone());
            }
            for k in known {
                found.mods.entry(k.0.clone()).or_default().push((zip.clone(), k));
            }
        }
        found
    }

    pub fn version(&self, id: &str) -> Option<&str> {
        self.version_without(id, &[])
    }

    /// When those zips are taken away.
    fn version_without(&self, id: &str, gone: &[Taken]) -> Option<&str> {
        self.newest(id, gone).map(|k| k.1.as_str())
    }

    fn newest(&self, id: &str, gone: &[Taken]) -> Option<&Known> {
        let newest = |a: &&(Zip, Known), b: &&(Zip, Known)| {
            compare(&a.1.1, &b.1.1).unwrap_or(Ordering::Equal).then(a.1.2.cmp(&b.1.2))
        };
        let left = |(z, _): &&(Zip, Known)| !gone.iter().any(|t| t.zip == z.name);
        self.mods.get(id)?.iter().filter(left).max_by(newest).map(|(_, k)| k)
    }

    /// Whether it is neither its author's nor ours.
    pub fn is_modified(&self, id: &str) -> bool {
        self.mods.get(id).into_iter().flatten().any(|(_, k)| k.2 == MODIFIED)
    }

    /// As it calls itself, of a mod the catalog lacks.
    pub fn name_of(&self, id: &str) -> Option<&str> {
        let zips = self.mods.get(id)?.iter();
        let mut names = zips.flat_map(|(z, _)| &z.mods).filter(|r| r.id == id).map(|r| &r.name);
        names.find(|n| !n.is_empty()).map(String::as_str)
    }

    /// The zips with mods known of them.
    pub fn by_zip(&self) -> Vec<(&Zip, Vec<Known>)> {
        let mut zips: BTreeMap<&str, (&Zip, Vec<Known>)> = BTreeMap::new();
        for (z, k) in self.mods.values().flatten() {
            zips.entry(&z.name).or_insert((z, vec![])).1.push(k.clone());
        }
        zips.into_values().collect()
    }

    /// The mods the catalog lacks, one of a zip.
    pub fn strangers(&self, catalog: &Catalog) -> Vec<&Known> {
        let zips = self.by_zip();
        let mains = zips.iter().filter_map(|(z, all)| main_of(z, all, catalog));
        let ids: Vec<_> = mains.map(|k| k.0.clone()).collect();
        let lacked = ids.iter().filter(|id| catalog.position(id).is_none());
        let mut found: Vec<_> = lacked.map(|id| &self.mods[id][0].1).collect();
        found.sort_by(|a, b| a.0.cmp(&b.0));
        found.dedup_by(|a, b| a.0 == b.0);
        found
    }

    /// The mods of `kept`, the zips taken away with the last ones first, that aren't there now
    /// or are others.
    pub fn removed(&self, kept: &[(PathBuf, Zip)], catalog: &Catalog) -> Vec<Removed> {
        let there: Vec<_> = self.mods.values().flatten().map(|(z, _)| &z.sha).collect();
        let mut gone: Vec<(&(PathBuf, Zip), Known)> = vec![];
        for one in kept.iter().filter(|(_, z)| !there.contains(&&z.sha)) {
            let zip = &one.1;
            let mods = in_zip(zip, catalog);
            let main = main_of(zip, &mods, catalog);
            if let Some(k) = main.filter(|k| !gone.iter().any(|(_, g)| g.0 == k.0 && g.3 == k.3)) {
                gone.push((one, k.clone()));
            }
        }
        let is_part = |id: &str| catalog.get(id).is_some_and(|m| m.part);
        let whole = gone.iter().filter(|(_, k)| !is_part(&k.0));
        whole
            .map(|((path, zip), k)| {
                let own = zip.mods.iter().find(|r| r.id == k.0);
                let parts = catalog.get(&k.0).into_iter().flat_map(|m| catalog.parts(m));
                let parts = parts.filter_map(|p| {
                    let same = gone.iter().find(|(_, g)| g.0 == p.id && g.3 == k.3);
                    same.or_else(|| gone.iter().find(|(_, g)| g.0 == p.id))
                });
                let zips: Vec<_> = [(path, zip)]
                    .into_iter()
                    .chain(parts.map(|(one, _)| (&one.0, &one.1)))
                    .collect();
                let mods = zips.iter().flat_map(|(_, z)| in_zip(z, catalog));
                Removed {
                    id: k.0.clone(),
                    name: own.map_or(String::new(), |r| r.name.clone()),
                    version: k.1.clone(),
                    modified: k.2 == MODIFIED,
                    in_russian: k.3,
                    mods: mods.map(|k| (k.0, k.1)).collect(),
                    zips: zips.iter().map(|(path, _)| path.to_path_buf()).collect(),
                }
            })
            .collect()
    }

    /// Ids of the other mods in the zip.
    fn beside(&self, id: &str, zip: &str) -> Vec<String> {
        let has = |all: &[(Zip, Known)]| all.iter().any(|(z, _)| z.name == zip);
        let others = self.mods.iter().filter(|(other, all)| *other != id && has(all));
        let mut others: Vec<_> = others.map(|(other, _)| other.clone()).collect();
        others.sort();
        others
    }

    /// Ids and versions.
    pub fn all(&self) -> impl Iterator<Item = (&str, &str)> {
        self.mods.keys().map(|id| (id.as_str(), self.version(id).unwrap()))
    }

    fn has_older(&self, id: &str, r: &Release) -> bool {
        self.newest(id, &[]).is_some_and(|k| is_older(k, r))
    }

    pub fn is_in_russian(&self, id: &str) -> bool {
        self.mods.get(id).into_iter().flatten().any(|(_, k)| k.3)
    }

    pub fn is_zip_in_russian(&self, id: &str, zip: &str) -> bool {
        self.mods.get(id).into_iter().flatten().any(|(z, k)| z.name == zip && k.3)
    }

    /// Ids of the catalog's mods with a newer version than there is.
    pub fn outdated<'a>(&self, catalog: &'a Catalog) -> Vec<&'a str> {
        let is_old = |m: &&Mod| matches!(self.state(m, catalog), State::Outdated(_));
        catalog.mods.iter().filter(is_old).map(|m| m.id.as_str()).collect()
    }

    fn is_absent(&self, id: &str) -> bool {
        self.version(id).is_none() && !self.alike.contains_key(id)
    }

    /// Of what translates the mod and what that needs, the first that isn't there.
    fn lack_to_translate<'a>(&self, m: &'a Mod, catalog: &'a Catalog) -> Option<&'a String> {
        let by = m.release.russian.iter().flat_map(|r| &r.by);
        let mut all = by.flat_map(|by| {
            let needs = catalog.get(by).into_iter().flat_map(|b| &b.release.reqs);
            [by].into_iter().chain(needs.map(|(id, _)| id))
        });
        all.find(|id| self.is_absent(id))
    }

    /// Whether the mod there speaks Russian: is a build in it or is translated by others there.
    pub fn speaks_russian(&self, id: &str, catalog: &Catalog) -> bool {
        self.is_in_russian(id)
            || catalog.speaks_russian(id, None)
                && catalog.get(id).is_none_or(|m| self.lack_to_translate(m, catalog).is_none())
    }

    /// Mods that stay in English though there is a translation, by what it lacks to work.
    pub fn untranslated(&self, catalog: &Catalog) -> Vec<(String, Vec<String>)> {
        let mut found: Vec<(String, Vec<String>)> = vec![];
        let is_english = |m: &&Mod| !self.is_absent(&m.id) && !self.is_in_russian(&m.id);
        for m in catalog.mods.iter().filter(|m| catalog.russian && !m.part).filter(is_english) {
            let Some(lack) = self.lack_to_translate(m, catalog) else { continue };
            match found.iter_mut().find(|(id, _)| id == lack) {
                Some((_, mods)) => mods.push(m.id.clone()),
                None => found.push((lack.clone(), vec![m.id.clone()])),
            }
        }
        found
    }

    /// The best release that fits the spec and what there is: what it needs may be updated for
    /// it, but not taken back to an older version.
    pub fn pick<'a>(&self, m: &'a Mod, spec: &str, catalog: &Catalog) -> Option<&'a Release> {
        let fits = |v: &str, spec: &str| matches(v, spec) == Some(true);
        let is_newer = |v: &str, than: &str| compare(v, than) == Some(Ordering::Greater);
        let is_met = |(id, spec): &(String, String)| {
            let (Some(has), Some(m)) = (self.version(id), catalog.get(id)) else { return true };
            let mut all = m.releases().map(|r| r.version.as_str());
            fits(has, spec) || all.any(|v| fits(v, spec) && is_newer(v, has))
        };
        let mut all: Vec<_> = m.releases().filter(|r| fits(&r.version, spec)).collect();
        // Who plays it in English has no use for an older one in Russian.
        if self.version(&m.id).is_some() && !self.is_in_russian(&m.id) {
            all.sort_by_key(|r| Reverse(key(&r.version)));
        }
        let met = all.iter().find(|r| r.reqs.iter().all(is_met));
        met.or(all.first()).copied()
    }

    /// Whether it is updated only when translated.
    fn waits(&self, id: &str, catalog: &Catalog) -> bool {
        self.is_in_russian(id) && catalog.russian
    }

    pub fn held(&self, catalog: &Catalog) -> Vec<Held> {
        let mut found: Vec<Held> = vec![];
        for m in catalog.mods.iter().filter(|m| self.waits(&m.id, catalog)) {
            let there = self.version(&m.id).unwrap();
            let is_newer = |r: &&Release| compare(&r.version, there) == Some(Ordering::Greater);
            let Some(new) = m.english().filter(is_newer) else { continue };
            // One in Russian is on offer as any other.
            let offered = self.pick(m, "", catalog).filter(is_newer);
            if offered.is_some_and(|r| r.russian.is_some()) {
                continue;
            }
            let newer = (m.id.clone(), there.to_string(), new.version.clone());
            match found.iter_mut().find(|h| h.ids.contains(&m.id)) {
                Some(held) => held.newer.push(newer),
                None => found.push(Held { ids: self.bound(&m.id, catalog), newer: vec![newer] }),
            }
        }
        found
    }

    /// The build in Russian to put in place of the one in English, but not an older one.
    pub fn in_russian<'a>(&self, m: &'a Mod, catalog: &Catalog) -> Option<&'a Release> {
        let there = self.version(&m.id).filter(|_| !self.is_in_russian(&m.id))?;
        let is_older = |r: &&Release| compare(&r.version, there) == Some(Ordering::Less);
        m.russian_build().filter(|r| catalog.russian && !is_older(r))
    }

    /// The build in Russian of a mod in English, when it is older and those there work with it.
    pub fn older_in_russian<'a>(&self, m: &'a Mod, catalog: &Catalog) -> Option<&'a Release> {
        let there = self.version(&m.id).filter(|_| !self.is_in_russian(&m.id))?;
        let old = m.russian_build().filter(|_| catalog.russian)?;
        let fits = |user: &Mod| {
            let there = self.version(&user.id);
            let there = there.map(|v| user.of_version(v).unwrap_or(&user.release));
            let mut reqs = there.into_iter().flat_map(|r| &r.reqs);
            reqs.all(|(id, spec)| *id != m.id || matches(&old.version, spec) != Some(false))
        };
        let is_older = compare(&old.version, there) == Some(Ordering::Less);
        (is_older && catalog.mods.iter().all(fits)).then_some(old)
    }

    /// The mod in Russian and all that become English along with it, for the game in English.
    pub fn in_english(&self, m: &Mod, catalog: &Catalog) -> Vec<String> {
        match !catalog.russian && self.is_in_russian(&m.id) && m.english().is_some() {
            true => self.bound(&m.id, catalog),
            false => vec![],
        }
    }

    /// The mod, those in Russian of the same zips and those that need any of them.
    fn bound(&self, id: &str, catalog: &Catalog) -> Vec<String> {
        let (mut ids, mut i) = (vec![id.to_string()], 0);
        while let Some(id) = ids.get(i).cloned() {
            let zips = self.mods.get(&id).into_iter().flatten();
            let beside = zips.flat_map(|(z, _)| self.beside(&id, &z.name));
            let users = catalog.mods.iter().filter(|m| m.release.needs(&id));
            let users = users.map(|m| m.id.clone()).filter(|id| self.is_in_russian(id));
            let all = beside.chain(users).filter(|id| catalog.position(id).is_some());
            for id in all.collect::<Vec<_>>() {
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
            i += 1;
        }
        let is_large = |id: &String| {
            let m = catalog.get(id).unwrap();
            let is_large = m.category.as_deref() == Some("overhaul") && !m.part;
            // Not an addition to another large one
            (is_large, Reverse(ids.iter().filter(|i| catalog.needs(m, i)).count()), m.logs)
        };
        // Of equal ones max_by_key gives the last, the first is the one asked for.
        let main = ids.iter().rev().max_by_key(|id| is_large(id)).cloned();
        ids.sort_by_key(|id| Some(id) != main.as_ref());
        ids
    }

    fn zips(&self, id: &str) -> impl Iterator<Item = Taken> {
        let zips = self.mods.get(id).into_iter().flatten();
        zips.map(|(z, k)| Taken { id: k.0.clone(), version: k.1.clone(), zip: z.name.clone() })
    }

    pub fn state(&self, m: &Mod, catalog: &Catalog) -> State<'_> {
        let Some(version) = self.version(&m.id) else { return State::Absent };
        let put = Plan::install(&[&m.id], self, catalog).put;
        let is_its = |id: &str| id == m.id || catalog.parts(m).any(|p| p.id == id);
        match put.iter().any(|p| p.from.is_some() && is_its(&catalog.mods[p.index].id)) {
            true => State::Outdated(version),
            false if put.is_empty() => State::Installed(version),
            false => State::Incomplete(version),
        }
    }
}

impl Plan {
    /// Puts the catalog's versions of the mods, all they need and all their parts.
    pub fn install(ids: &[&str], there: &Installed, catalog: &Catalog) -> Self {
        Self::put(ids, &[], Mod::english, there, catalog)
    }

    /// Puts the newest versions in English in place of those in Russian, see `Installed::held`.
    pub fn english(ids: &[&str], there: &Installed, catalog: &Catalog) -> Self {
        let mut plan = Self::put(ids, ids, Mod::english, there, catalog);
        plan.problems.retain(|p| !matches!(p, Problem::English { .. }));
        plan
    }

    /// Puts builds in Russian of the mods and of all they need in place of those in English.
    pub fn russian(ids: &[&str], there: &Installed, catalog: &Catalog) -> Self {
        let asked: Vec<_> = ids.iter().filter_map(|id| catalog.get(id)).collect();
        let is_along = |other: &&Mod| {
            !ids.contains(&other.id.as_str())
                && asked.iter().any(|m| catalog.needs(m, &other.id))
                && there.in_russian(other, catalog).is_some()
        };
        let along = catalog.mods.iter().filter(is_along).map(|m| m.id.as_str());
        let ids: Vec<_> = ids.iter().copied().chain(along).collect();
        Self::put(&ids, &ids, Mod::russian_build, there, catalog)
    }

    /// `forced` get the release `chosen`, whatever is there.
    fn put(
        ids: &[&str],
        forced: &[&str],
        chosen: fn(&Mod) -> Option<&Release>,
        there: &Installed,
        catalog: &Catalog,
    ) -> Self {
        let mut plan = Self::default();
        let mut forced: Vec<_> = forced.iter().map(|id| id.to_string()).collect();
        let asked = ids.iter().filter_map(|id| catalog.position(id));
        let mut queue: Vec<(usize, &str)> = asked.map(|i| (i, "")).collect();
        let mut seen: Vec<usize> = vec![];
        while !queue.is_empty() {
            let (i, spec) = queue.remove(0);
            if seen.contains(&i) {
                continue;
            }
            seen.push(i);
            let m = &catalog.mods[i];
            let is_forced = forced.contains(&m.id);
            let release = if is_forced { chosen(m) } else { there.pick(m, spec, catalog) };
            let Some(release) = release else { continue };
            let is_there = |id: &str| there.version(id).is_some() || there.alike.contains_key(id);
            let from = there.version(&m.id);
            let left = there.version_without(&m.id, &plan.take);
            let stays = left.filter(|v| matches(v, spec) == Some(true));
            let waits = release.russian.is_none() && there.waits(&m.id, catalog);
            let is_old = !waits && there.has_older(&m.id, release);
            let will_be = if is_forced || stays.is_none() || is_old {
                let from = from.map(str::to_string);
                plan.put.push(Put { index: i, release: release.clone(), from });
                for t in there.zips(&m.id) {
                    if plan.take.iter().any(|old| old.zip == t.zip) {
                        continue;
                    }
                    // The rest of its zip is put anew.
                    let (listed, lost): (Vec<_>, Vec<_>) = there
                        .beside(&m.id, &t.zip)
                        .into_iter()
                        .partition(|id| catalog.position(id).is_some());
                    let again = listed.iter().filter_map(|id| catalog.position(id));
                    let again = again.filter(|i| !plan.put.iter().any(|p| p.index == *i));
                    for i in again.collect::<Vec<_>>() {
                        seen.retain(|s| *s != i);
                        queue.push((i, ""));
                    }
                    if !lost.is_empty() {
                        plan.problems.push(Problem::Together { id: m.id.clone(), with: lost });
                    }
                    plan.take.push(t);
                }
                // Others in Russian don't work with one in English.
                for id in there.in_english(m, catalog) {
                    if id != m.id && !forced.contains(&id) {
                        let at = catalog.position(&id).unwrap();
                        seen.retain(|s| *s != at);
                        if !plan.put.iter().any(|p| p.index == at) {
                            queue.push((at, ""));
                        }
                        forced.push(id);
                    }
                }
                // What translates it isn't needed for it to work.
                let by = release.russian.iter().filter(|_| catalog.russian).flat_map(|r| &r.by);
                let by = by.filter(|id| !is_there(id)).filter_map(|id| catalog.position(id));
                queue.extend(by.map(|i| (i, "")));
                release
            } else {
                stays.and_then(|v| m.of_version(v)).unwrap_or(release)
            };
            for part in catalog.parts(m) {
                if there.version(&part.id).is_some() || !there.alike.contains_key(&part.id) {
                    let spec = will_be.reqs.iter().find(|(id, _)| *id == part.id);
                    let at = catalog.position(&part.id);
                    queue.extend(at.map(|i| (i, spec.map_or("", |s| s.1.as_str()))));
                }
            }
            for (id, spec) in &will_be.reqs {
                let Some(at) = catalog.position(id) else { continue };
                let fits = |v| matches(v, spec) == Some(true);
                // What is there and fits stays as it is.
                let has = there.version(id);
                let alike = has.is_none() && there.alike.contains_key(id);
                if !has.is_some_and(fits) && !alike {
                    queue.push((at, spec));
                }
            }
        }
        plan.look_for_problems(there, catalog, &seen);
        plan
    }

    /// Takes away the mod and those of its parts nobody else needs.
    pub fn remove(id: &str, there: &Installed, catalog: &Catalog) -> Self {
        let mut plan = Self::default();
        let beside: Vec<_> = there.zips(id).flat_map(|t| there.beside(id, &t.zip)).collect();
        let mut gone = vec![id];
        gone.extend(beside.iter().map(String::as_str));
        let needs = |m: &Mod, id: &str| m.release.needs(id);
        let left = |gone: &[&str]| {
            let mods = catalog.mods.iter();
            mods.filter(|m| there.version(&m.id).is_some() && !gone.contains(&m.id.as_str()))
                .collect::<Vec<_>>()
        };
        if let Some(i) = catalog.position(id) {
            for part in catalog.parts(&catalog.mods[i]) {
                let mut others = left(&gone).into_iter().filter(|m| m.id != part.id);
                if !others.any(|m| needs(m, &part.id)) {
                    gone.push(&part.id);
                }
            }
        }
        for t in gone.iter().flat_map(|id| there.zips(id)) {
            if !plan.take.iter().any(|old| old.zip == t.zip) {
                plan.take.push(t);
            }
        }
        if !beside.is_empty() {
            plan.problems.push(Problem::Together { id: id.into(), with: beside.clone() });
        }
        for m in left(&gone) {
            for id in gone.iter().filter(|id| needs(m, id)) {
                let (id, by) = (id.to_string(), m.id.clone());
                plan.problems.push(Problem::Needed { id, by });
            }
        }
        plan
    }

    /// Takes away only these zips.
    pub fn tidy(zips: &[&str], there: &Installed) -> Self {
        let is_asked = |z: &Zip| zips.contains(&z.name.as_str());
        let asked = there.by_zip().into_iter().filter(|(z, _)| is_asked(z));
        let take = asked.map(|(z, known)| {
            let Known(id, version, ..) = known[0].clone();
            Taken { id, version, zip: z.name.clone() }
        });
        Self { take: take.collect(), ..Self::default() }
    }

    /// Puts back what was taken away in place of what there is of it.
    pub fn restore(removed: Removed, there: &Installed, catalog: &Catalog) -> Self {
        let mut plan = Self::default();
        let is_back = |id: &String| removed.mods.iter().any(|(back, _)| back == id);
        for (id, _) in &removed.mods {
            for t in there.zips(id) {
                if plan.take.iter().any(|old| old.zip == t.zip) {
                    continue;
                }
                let with: Vec<_> =
                    there.beside(id, &t.zip).into_iter().filter(|id| !is_back(id)).collect();
                if !with.is_empty() {
                    plan.problems.push(Problem::Together { id: id.clone(), with });
                }
                plan.take.push(t);
            }
        }
        let asked = removed.mods.iter().filter_map(|(id, _)| catalog.position(id));
        let asked: Vec<_> = asked.collect();
        plan.back = Some(removed);
        plan.look_for_problems(there, catalog, &asked);
        plan
    }

    /// Among what will be there and touches the mods asked for or put.
    fn look_for_problems(&mut self, there: &Installed, catalog: &Catalog, asked: &[usize]) {
        let mut after: HashMap<&str, &str> = there.all().collect();
        for p in &self.put {
            after.insert(&catalog.mods[p.index].id, &p.release.version);
        }
        if let Some(r) = &self.back {
            after.extend(r.mods.iter().map(|(id, version)| (id.as_str(), version.as_str())));
        }
        let touched = |id: &str| asked.iter().any(|i| catalog.mods[*i].id == id);
        for m in &catalog.mods {
            // Of versions it lacks the catalog doesn't tell what they need.
            let version = after.get(m.id.as_str());
            let Some(m_after) = version.and_then(|v| m.of_version(v)) else { continue };
            let ours = touched(&m.id);
            if let Some(why) = m_after.broken.as_ref().filter(|_| ours) {
                self.problems.push(Problem::Broken { id: m.id.clone(), why: why.clone() });
            }
            for (needs, spec) in &m_after.reqs {
                let has = after.get(needs.as_str()).copied();
                let fits = has.is_some_and(|v| matches(v, spec) == Some(true));
                let alike = there.alike.get(needs).filter(|_| has.is_none());
                if let Some(zip) = alike.filter(|_| ours) {
                    let like = Problem::Lookalike { id: needs.clone(), zip: zip.clone() };
                    if !self.problems.contains(&like) {
                        self.problems.push(like);
                    }
                } else if !fits && alike.is_none() && (ours || touched(needs)) {
                    let (id, needs, spec) = (m.id.clone(), needs.clone(), spec.clone());
                    let has = has.map(str::to_string);
                    self.problems.push(Problem::Lacks { id, needs, spec, has });
                }
            }
            for (with, spec, why) in &m_after.conflicts {
                let fits = after.get(with.as_str()).is_some_and(|v| matches(v, spec) == Some(true));
                if fits && (ours || touched(with)) {
                    let (id, with, spec) = (m.id.clone(), with.clone(), spec.clone());
                    self.problems.push(Problem::Conflict { id, with, spec, why: why.clone() });
                }
            }
        }
        let ids_of = |is: &dyn Fn(&Put, &str) -> bool| -> Vec<String> {
            let puts = self.put.iter().map(|p| (p, &catalog.mods[p.index].id));
            puts.filter(|(p, id)| is(p, id)).map(|(_, id)| id.clone()).collect()
        };
        let english = ids_of(&|p, id| p.release.russian.is_none() && there.is_in_russian(id));
        let modified = ids_of(&|p, id| {
            let is_same = p.from.as_ref() == Some(&p.release.version);
            is_same && there.is_modified(id) && !english.iter().any(|e| e == id)
        });
        if !english.is_empty() {
            self.problems.push(Problem::English { ids: english });
        }
        if !modified.is_empty() {
            self.problems.push(Problem::Modified { ids: modified });
        }
        for p in self.put.iter().filter(|p| p.from.is_none()) {
            let id = &catalog.mods[p.index].id;
            if let Some(zip) = there.alike.get(id) {
                self.problems.push(Problem::Lookalike { id: id.clone(), zip: zip.clone() });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Russian;
    use crate::contents::Registered;
    use crate::testing::{body, catalog, entry, sha};

    fn there(zips: &[(&str, &str)], c: &Catalog) -> Installed {
        let zip = |(id, v): &(&str, &str)| {
            Zip { name: format!("{id}.zip"), sha: sha(&body(id, v)), mods: vec![] }
        };
        Installed::new(&zips.iter().map(zip).collect::<Vec<_>>(), c)
    }

    fn shop() -> Catalog {
        catalog(
            &[
                entry("big", "2.0", "overhaul", "art_part>=2 lib>=1.5", ""),
                entry("art_part", "2.0", "overhaul", "hooks", ""),
                entry("addon", "1", "content", "big<=2.0 lib", "rival<3 lib<1"),
                entry("rival", "2", "content", "gone>=1", ""),
                entry("strict", "1", "content", "lib<1.5", ""),
                entry("lib", "1.6", "base", "hooks", ""),
                entry("hooks", "21", "base", "lib", ""),
            ],
            &[("big", "1.0"), ("art_part", "1.0"), ("lib", "1.4"), ("lib", "2.0"), ("old", "1")],
        )
    }

    /// Ids with versions replaced, zips taken, problems.
    type Told = (Vec<String>, Vec<String>, Vec<Problem>);

    fn told(plan: &Plan, c: &Catalog) -> Told {
        let put = plan.put.iter().map(|p| match &p.from {
            Some(from) => format!("{} from {from}", c.mods[p.index].id),
            None => c.mods[p.index].id.clone(),
        });
        let take = plan.take.iter().map(|t| format!("{} {}", t.zip, t.version));
        (put.collect(), take.collect(), plan.problems.clone())
    }

    fn told_of(put: &[&str], take: &[&str], problems: &[Problem]) -> Told {
        let strings = |s: &[&str]| s.iter().map(|s| s.to_string()).collect();
        (strings(put), strings(take), problems.to_vec())
    }

    #[test]
    fn a_mod_comes_with_all_it_needs() {
        let c = shop();
        let plan = Plan::install(&["addon"], &there(&[], &c), &c);
        let all = ["addon", "big", "lib", "art_part", "hooks"];
        assert_eq!(told(&plan, &c), told_of(&all, &[], &[]));
    }

    #[test]
    fn what_fits_stays_and_the_old_is_replaced() {
        let c = shop();
        let at = there(&[("big", "1.0"), ("art_part", "1.0"), ("lib", "2.0"), ("hooks", "21")], &c);
        let take = ["big.zip 1.0", "art_part.zip 1.0"];
        let plan = Plan::install(&["big"], &at, &c);
        assert_eq!(told(&plan, &c), told_of(&["big from 1.0", "art_part from 1.0"], &take, &[]));
    }

    #[test]
    fn an_update_of_a_library_tells_whom_it_breaks() {
        let c = shop();
        let at = there(&[("strict", "1"), ("lib", "1.4"), ("hooks", "21")], &c);
        let plan = Plan::install(&["big"], &at, &c);
        let lacks = Problem::Lacks {
            id: "strict".into(),
            needs: "lib".into(),
            spec: "<1.5".into(),
            has: Some("1.6".into()),
        };
        let put = ["big", "art_part", "lib from 1.4"];
        assert_eq!(told(&plan, &c), told_of(&put, &["lib.zip 1.4"], &[lacks]));
    }

    #[test]
    fn conflicts_and_what_the_catalog_lacks() {
        let c = shop();
        let all = [("big", "2.0"), ("art_part", "2.0"), ("lib", "1.6"), ("hooks", "21")];
        let at = there(&[&all[..], &[("addon", "1")]].concat(), &c);
        let plan = Plan::install(&["rival"], &at, &c);
        let conflict = Problem::Conflict {
            id: "addon".into(),
            with: "rival".into(),
            spec: "<3".into(),
            why: Some("why".into()),
        };
        let lacks = Problem::Lacks {
            id: "rival".into(),
            needs: "gone".into(),
            spec: ">=1".into(),
            has: None,
        };
        assert_eq!(told(&plan, &c), told_of(&["rival"], &[], &[conflict, lacks]));
    }

    #[test]
    fn removal_takes_parts_and_tells_who_needs_it() {
        let c = shop();
        let all = [("big", "2.0"), ("art_part", "2.0"), ("lib", "1.6"), ("addon", "1")];
        let plan = Plan::remove("big", &there(&all, &c), &c);
        let needed = Problem::Needed { id: "big".into(), by: "addon".into() };
        assert_eq!(told(&plan, &c), told_of(&[], &["big.zip 2.0", "art_part.zip 2.0"], &[needed]));
    }

    #[test]
    fn states() {
        let c = shop();
        let state = |zips: &[(&str, &str)], i: usize| {
            format!("{:?}", there(zips, &c).state(&c.mods[i], &c))
        };
        let whole = [("big", "2.0"), ("art_part", "2.0"), ("lib", "2.0"), ("hooks", "21")];
        let old_part = [("big", "2.0"), ("art_part", "1.0")];
        let found = [
            state(&[], 0),
            state(&whole, 0),
            state(&whole, 5),
            state(&old_part, 0),
            state(&[("big", "2.0"), ("art_part", "2.0")], 0),
        ];
        let want = [
            "Absent",
            "Installed(\"2.0\")",
            "Installed(\"2.0\")",
            "Outdated(\"2.0\")",
            "Incomplete(\"2.0\")",
        ];
        assert_eq!(found, want);
    }

    /// Big 2.0 needs the art of its version and has a build in Russian of 1.9 only.
    fn russian_shop(russian: bool) -> Catalog {
        let mut mods = [
            entry("big", "2.0", "overhaul", "art_part>=2,<=2.0", ""),
            entry("big", "1.9", "overhaul", "art_part>=1.9,<=1.9", ""),
            entry("art_part", "2.0", "overhaul", "", ""),
            entry("art_part", "1.9", "overhaul", "", ""),
            entry("addon", "1", "content", "big>=2", ""),
            entry("own", "3", "content", "", ""),
            entry("words", "1", "base", "", ""),
        ]
        .map(|m| serde_json::from_str::<serde_json::Value>(&m).unwrap());
        mods[1]["russian"] = serde_json::json!({"by": [], "machine": false});
        mods[5]["russian"] = serde_json::json!({"by": ["words"], "machine": false});
        for (newest, other) in [(0, 1), (2, 3)] {
            mods[newest]["others"] = serde_json::json!([mods[other].clone()]);
        }
        let mods = [0, 2, 4, 5, 6].map(|i| mods[i].to_string());
        let mut c = catalog(&mods, &[("big", "1.9"), ("art_part", "1.9")]);
        c.known.get_mut(&sha(&body("big", "1.9"))).unwrap().3 = true;
        c.speak(russian);
        c
    }

    fn versions(plan: &Plan, c: &Catalog) -> Vec<String> {
        let one = |p: &Put| format!("{} {}", c.mods[p.index].id, p.release.version);
        plan.put.iter().map(one).collect()
    }

    #[test]
    fn the_last_version_in_russian_with_what_it_needs() {
        let install = |c: &Catalog, id| versions(&Plan::install(&[id], &there(&[], c), c), c);
        let (ru, en) = (russian_shop(true), russian_shop(false));
        assert_eq!(install(&ru, "big"), ["big 1.9", "art_part 1.9"]);
        assert_eq!(install(&en, "big"), ["big 2.0", "art_part 2.0"]);
        assert_eq!(install(&ru, "own"), ["own 3", "words 1"]);
        assert_eq!(install(&en, "own"), ["own 3"]);
        // The other language and back
        let mut c = russian_shop(true);
        c.speak(false);
        assert_eq!(install(&c, "big"), ["big 2.0", "art_part 2.0"]);
        c.speak(true);
        assert_eq!(install(&c, "big"), ["big 1.9", "art_part 1.9"]);
    }

    #[test]
    fn a_translated_version_is_no_update_and_no_downgrade() {
        let state = |russian, v| {
            let c = russian_shop(russian);
            format!("{:?}", there(&[("big", v), ("art_part", v)], &c).state(&c.mods[0], &c))
        };
        let found = [(true, "1.9"), (true, "2.0"), (false, "1.9")].map(|(ru, v)| state(ru, v));
        let want = ["Installed(\"1.9\")", "Installed(\"2.0\")", "Outdated(\"1.9\")"];
        assert_eq!(found, want);
        // One without its translation isn't broken.
        let c = russian_shop(true);
        let own = there(&[("own", "3")], &c);
        assert_eq!(own.state(&c.mods[3], &c), State::Installed("3"));
    }

    #[test]
    fn tells_when_a_mod_stops_being_in_russian() {
        let c = russian_shop(true);
        let at = there(&[("big", "1.9"), ("art_part", "1.9")], &c);
        let plan = Plan::install(&["addon"], &at, &c);
        let problem = Problem::English { ids: vec!["big".into()] };
        assert_eq!(versions(&plan, &c), ["addon 1", "big 2.0", "art_part 2.0"]);
        assert_eq!(plan.problems, [problem]);
    }

    #[test]
    fn unknown_zips_that_may_be_the_mod() {
        let c = catalog(
            &[
                entry("mod_big", "1", "content", "mod_msu mod_big_art", ""),
                entry("mod_msu", "1", "base", "", ""),
                entry("mod_big_art", "1", "content", "", ""),
            ],
            &[],
        );
        let at = |names: &[&str]| {
            let zip = |name: &&str| Zip { name: name.to_string(), sha: "?".into(), mods: vec![] };
            Installed::new(&names.iter().map(zip).collect::<Vec<_>>(), &c)
        };
        let like = |id: &str, zip: &str| Problem::Lookalike { id: id.into(), zip: zip.into() };
        let msu = like("mod_msu", "mod_MSU_TMP.zip");
        let there = at(&["mod_MSU_TMP.zip", "mod_msuper.zip", "mod_big-art-2.zip"]);
        let plan = Plan::install(&["mod_big"], &there, &c);
        let both = [msu.clone(), like("mod_big_art", "mod_big-art-2.zip")];
        assert_eq!(told(&plan, &c), told_of(&["mod_big"], &[], &both));
        let plan = Plan::install(&["mod_msu"], &there, &c);
        assert_eq!(told(&plan, &c), told_of(&["mod_msu"], &[], &[msu]));
    }

    /// A zip of nobody's with mods "id version".
    fn own(name: &str, mods: &[&str]) -> Zip {
        let one = |s: &&str| {
            let (id, version) = s.split_once(' ').unwrap();
            Registered { id: id.into(), version: version.into(), name: format!("The {id}") }
        };
        Zip { name: name.into(), sha: "?".into(), mods: mods.iter().map(one).collect() }
    }

    #[test]
    fn zips_known_by_what_they_register() {
        let c = shop();
        let at = Installed::new(&[own("a.zip", &["lib 1.6"]), own("b.zip", &["mine 3"])], &c);
        let mut all: Vec<_> = at.all().collect();
        all.sort();
        assert_eq!(all, [("lib", "1.6"), ("mine", "3")]);
        assert_eq!((at.is_modified("lib"), at.name_of("mine")), (true, Some("The mine")));
        assert_eq!(told(&Plan::install(&["lib"], &at, &c), &c), told_of(&["hooks"], &[], &[]));
        let old = Installed::new(&[own("a.zip", &["hooks 20"])], &c);
        let plan = Plan::install(&["hooks"], &old, &c);
        assert_eq!(told(&plan, &c), told_of(&["hooks from 20", "lib"], &["a.zip 20"], &[]));
    }

    #[test]
    fn the_rest_of_a_zip_is_put_anew_or_told_of() {
        let c = shop();
        let at = Installed::new(&[own("a.zip", &["hooks 20", "lib 1.6", "mine 3"])], &c);
        let plan = Plan::install(&["hooks"], &at, &c);
        let together = |id: &str, with: &[&str]| Problem::Together {
            id: id.into(),
            with: with.iter().map(|s| s.to_string()).collect(),
        };
        let put = ["hooks from 20", "lib from 1.6"];
        let lost = together("hooks", &["mine"]);
        let modified = Problem::Modified { ids: vec!["lib".into()] };
        assert_eq!(told(&plan, &c), told_of(&put, &["a.zip 20"], &[lost, modified]));
        let lost = together("mine", &["hooks", "lib"]);
        assert_eq!(
            told(&Plan::remove("mine", &at, &c), &c),
            told_of(&[], &["a.zip 3"], &[lost])
        );
    }

    #[test]
    fn untranslated() {
        let mut c = catalog(
            &[
                entry("inside", "1", "content", "", ""),
                entry("apart", "1", "content", "", ""),
                entry("english", "1", "content", "", ""),
                entry("texts", "1", "comfort", "engine", ""),
                entry("engine", "1", "base", "", ""),
            ],
            &[],
        );
        for (i, by) in [(0, "engine"), (1, "texts")] {
            c.mods[i].release.russian = Some(Russian { by: vec![by.into()], machine: false });
        }
        c.russian = true;
        let told = |ids: &[&str]| {
            let zips: Vec<_> = ids.iter().map(|id| (*id, "1")).collect();
            let found = there(&zips, &c).untranslated(&c);
            found.iter().map(|(by, ids)| format!("{by}: {}", ids.join(" "))).collect::<Vec<_>>()
        };
        assert_eq!(told(&["inside", "apart", "english"]), ["engine: inside", "texts: apart"]);
        assert_eq!(told(&["inside", "apart", "english", "texts"]), ["engine: inside apart"]);
        assert_eq!(told(&["inside", "apart", "texts", "engine"]), Vec::<String>::new());
    }

    #[test]
    fn older_in_russian() {
        let of = |id, reqs| entry(id, "2", "base", reqs, "");
        let user = of("user", "frame>=1 tool>=1.5");
        let all = [of("frame", ""), of("tool", ""), user, of("same", "")];
        let mut c = catalog(&all, &[]);
        for (i, version) in [(0, "1"), (1, "1"), (3, "2")] {
            let russian = Some(Russian { by: vec![], machine: false });
            let release = Release { version: version.into(), russian, ..c.mods[i].release.clone() };
            c.mods[i].others.push(release);
        }
        c.speak(true);
        let told = |ids: &[&str], c: &Catalog| {
            let there = there(&ids.iter().map(|id| (*id, "2")).collect::<Vec<_>>(), c);
            let older = c.mods.iter().filter(|m| there.older_in_russian(m, c).is_some());
            older.map(|m| m.id.clone()).collect::<Vec<_>>()
        };
        assert_eq!(told(&["frame", "tool", "same"], &c), ["frame", "tool"]);
        assert_eq!(told(&["frame", "tool", "user"], &c), ["frame"]);
        let english = there(&[("frame", "2")], &c);
        let plan = Plan::russian(&["frame"], &english, &c);
        let want = told_of(&["frame from 2"], &["frame.zip 2"], &[]);
        assert_eq!(super::tests::told(&plan, &c), want);
        assert_eq!(plan.put[0].release.version, "1");
        c.speak(false);
        assert_eq!(told(&["frame"], &c), Vec::<String>::new());
    }

    #[test]
    fn an_old_copy_by_the_new_one_is_no_update() {
        let c = catalog(&[entry("a", "2", "content", "", "")], &[("a", "1")]);
        let zip = |v: &str| {
            Zip { name: format!("a-{v}.zip"), sha: sha(&body("a", v)), mods: vec![] }
        };
        assert_eq!(Installed::new(&[zip("1"), zip("2")], &c).outdated(&c), Vec::<&str>::new());
        assert_eq!(Installed::new(&[zip("1")], &c).outdated(&c), ["a"]);
    }

    #[test]
    fn held_by_translation() {
        let mut c = catalog(
            &[
                entry("big", "2", "overhaul", "frame", ""),
                entry("frame", "1.1", "base", "", ""),
                entry("tool", "1", "base", "", ""),
                entry("apart", "1", "base", "", ""),
            ],
            &[],
        );
        let russian = |id: &str, version: &str| Release {
            version: version.into(),
            russian: Some(Russian { by: vec![], machine: false }),
            ..catalog(&[entry(id, version, "base", "frame", "")], &[]).mods.remove(0).release
        };
        c.mods[0].others.push(russian("big", "2"));
        c.speak(true);
        let zip = |name: &str, mods: &[(&str, &str)]| {
            let one = |(id, version): &(&str, &str)| Registered {
                id: id.to_string(),
                version: version.to_string(),
                name: String::new(),
            };
            Zip { name: name.into(), sha: name.into(), mods: mods.iter().map(one).collect() }
        };
        let zips = [
            zip("big-russian.zip", &[("big", "2")]),
            zip("all-russian.zip", &[("frame", "1"), ("tool", "1")]),
            zip("apart-russian.zip", &[("apart", "1")]),
        ];
        let there = Installed::new(&zips, &c);
        assert_eq!(there.outdated(&c), Vec::<&str>::new());
        let ids = ["big", "frame", "tool"];
        let newer = vec![("frame".into(), "1".into(), "1.1".into())];
        let held = Held { ids: ids.map(String::from).to_vec(), newer };
        assert_eq!(there.held(&c), [held.clone()]);
        c.speak(false);
        assert_eq!((there.held(&c), there.outdated(&c)), (vec![], vec!["frame"]));
        let put = ["frame from 1", "tool from 1", "big from 2"];
        let take = ["all-russian.zip 1", "big-russian.zip 2"];
        let english = Problem::English { ids: ["frame", "tool", "big"].map(String::from).to_vec() };
        let plan = Plan::install(&["frame"], &there, &c);
        assert_eq!(told(&plan, &c), told_of(&put, &take, &[english]));
        // One nobody needs goes alone.
        let along = |i: usize| there.in_english(&c.mods[i], &c);
        assert_eq!((along(0), along(1)), (vec!["big".to_string()], ids.map(String::from).to_vec()));
        c.speak(true);
        assert_eq!(there.in_english(&c.mods[0], &c), Vec::<String>::new());
        let english = Installed::new(&[zip("big.zip", &[("big", "2"), ("frame", "1.1")])], &c);
        assert_eq!(english.in_russian(&c.mods[0], &c).map(|r| r.is_russian_build()), Some(true));
        let plan = Plan::russian(&["big"], &english, &c);
        let put: Vec<_> = plan.put.iter().map(|p| p.release.is_russian_build()).collect();
        let modified = Problem::Modified { ids: ["big", "frame"].map(String::from).to_vec() };
        let want = told_of(&["big from 2", "frame from 1.1"], &["big.zip 2"], &[modified]);
        assert_eq!((told(&plan, &c), put), (want, vec![true, false]));
        assert_eq!(there.in_russian(&c.mods[0], &c), None);
        let plan = Plan::english(&ids, &there, &c);
        let put = ["big from 2", "frame from 1", "tool from 1"];
        let take = ["big-russian.zip 2", "all-russian.zip 1"];
        assert_eq!(told(&plan, &c), told_of(&put, &take, &[]));
        assert!(plan.put.iter().all(|p| p.release.russian.is_none()));
        // Then it is updated in English.
        c.mods[0].others.push(russian("big", "1"));
        c.mods[0].others.retain(|r| r.version == "1" || r.russian.is_none());
        c.speak(true);
        let there = Installed::new(&[zip("big.zip", &[("big", "1.5")])], &c);
        assert_eq!(there.outdated(&c), ["big"]);
    }

    #[test]
    fn needs_through_others() {
        let c = shop();
        let needs = |id| c.needs(c.get("addon").unwrap(), id);
        assert_eq!([needs("big"), needs("hooks"), needs("rival")], [true, true, false]);
        assert!(!c.needs(c.get("lib").unwrap(), "lib"));
    }

    #[test]
    fn a_zip_is_one_mod() {
        let c = catalog(&[entry("useful", "1", "content", "", "")], &[]);
        let zip = |name: &str, ids: &[&str]| {
            let one = |id: &&str| Registered {
                id: id.to_string(),
                version: "2".into(),
                name: String::new(),
            };
            Zip { name: name.into(), sha: name.into(), mods: ids.iter().map(one).collect() }
        };
        let zips = [zip("useful.zip", &["a_net", "useful"]), zip("own_2.zip", &["a_lib", "own"])];
        let there = Installed::new(&zips, &c);
        let ids: Vec<_> = there.strangers(&c).iter().map(|k| k.0.as_str()).collect();
        assert_eq!(ids, ["own"]);
        let kept = zips.map(|z| (PathBuf::from(&z.name), z));
        assert_eq!(there.removed(&kept, &c), []);
        let gone = Installed::default().removed(&kept, &c);
        let gone: Vec<_> = gone.iter().map(|r| (r.id.as_str(), r.modified)).collect();
        assert_eq!(gone, [("useful", true), ("own", true)]);
        // Those in each language are told of apart.
        let both = ["useful-russian.zip", "useful_2.zip", "useful_1.zip"];
        let both = both.map(|name| (PathBuf::from(name), zip(name, &["useful"])));
        let both = Installed::default().removed(&both, &c);
        let told = both.iter().map(|r| (r.zips[0].to_str().unwrap(), r.in_russian));
        let both: Vec<_> = told.collect();
        assert_eq!(both, [("useful-russian.zip", true), ("useful_2.zip", false)]);
        // Another zip of it is there now.
        let other = Installed::new(&[zip("useful_3.zip", &["useful", "beside"])], &c);
        let [_, back] = other.removed(&kept, &c).try_into().unwrap();
        assert_eq!(back.id, "own");
        let [back, _] = other.removed(&kept, &c).try_into().unwrap();
        let plan = Plan::restore(back, &other, &c);
        let take: Vec<_> = plan.take.iter().map(|t| t.zip.as_str()).collect();
        assert_eq!(take, ["useful_3.zip"]);
        let lost = Problem::Together { id: "useful".into(), with: vec!["beside".into()] };
        assert_eq!(plan.problems, [lost]);
    }
}
