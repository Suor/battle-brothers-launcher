//! Carries a plan out: first all is downloaded and checked, then the game's folder is changed.
use crate::{catalog::File, dates, failure::Failure, game, home, source::Source};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub struct Job {
    pub put: Vec<File>,
    /// Names of zips in the game's data/.
    pub take: Vec<String>,
    /// Zips taken away before.
    pub back: Vec<PathBuf>,
}

/// To another disk too; `to` appears only whole.
fn relocate(from: &Path, to: &Path) -> io::Result<()> {
    if fs::rename(from, to).is_ok() {
        return Ok(());
    }
    let part = to.with_added_extension("part");
    let copied = fs::copy(from, &part).and_then(|_| fs::rename(&part, to));
    if copied.is_err() {
        let _ = fs::remove_file(part);
    }
    copied?;
    // While the original stays both would load.
    fs::remove_file(from).inspect_err(|_| {
        let _ = fs::remove_file(to);
    })
}

/// A new one each time, so that they sort by when they were made.
fn day_dir(replaced: &Path) -> PathBuf {
    let day = dates::text(dates::today(), false);
    let numbered = (2..).map(|n| format!("{day} {n:02}"));
    let mut dirs = [day.clone()].into_iter().chain(numbered).map(|d| replaced.join(d));
    dirs.find(|d| !d.exists()).unwrap()
}

/// The moves of a change of the game's folder, while it goes on.
fn journal(home: &Path) -> PathBuf {
    home.join("swap.json")
}

/// Finishes the change the launcher was killed amid.
pub fn finish_swap(home: &Path) -> io::Result<()> {
    let journal = journal(home);
    if !journal.exists() {
        return Ok(());
    }
    let moves: Vec<(PathBuf, PathBuf)> = home::read(&journal);
    // They go one after another, so all before the last one done are done too.
    let done = moves.iter().rposition(|(from, _)| !from.exists()).map_or(0, |i| i + 1);
    for (from, to) in &moves[done..] {
        // Copied to another disk whole, but not taken from here yet.
        if to.exists() {
            fs::remove_file(from)?;
        } else {
            fs::create_dir_all(to.parent().unwrap())?;
            relocate(from, to)?;
        }
    }
    fs::remove_file(journal)
}

impl Job {
    /// `go_on` hears of each piece downloaded and may stop it, `swap` is called when it no longer
    /// can. A failure leaves the game's folder as it was; `finish_swap` ends what was cut short.
    pub fn run(
        &self,
        data: &Path,
        home: &Path,
        source: &Source,
        go_on: &dyn Fn(u64) -> bool,
        swap: &dyn Fn(),
    ) -> Result<(), Failure> {
        let back = self.back.iter().map(|p| (p, p.file_name().unwrap().to_string_lossy()));
        let back: Vec<_> = back.collect();
        let names = self.put.iter().map(|f| f.name.as_str()).chain(back.iter().map(|b| &*b.1));
        let taken = |n: &&str| data.join(n).exists() && !self.take.iter().any(|t| t == n);
        if let Some(name) = names.into_iter().find(taken) {
            return Err(Failure::Taken(name.into()));
        }
        if game::runs(data) {
            return Err(Failure::GameRuns);
        }
        let get = |f: &File| Ok((source.file(f, go_on)?, data.join(&f.name)));
        let put = self.put.iter().map(get).collect::<Result<Vec<_>, Failure>>()?;
        swap();
        if game::runs(data) {
            return Err(Failure::GameRuns);
        }
        let away = day_dir(&home.join("replaced"));
        if !self.take.is_empty() {
            fs::create_dir_all(&away)?;
        }
        let taken = self.take.iter().map(|name| (data.join(name), away.join(name)));
        let back = back.into_iter().map(|(p, name)| (p.clone(), data.join(&*name)));
        let moves: Vec<_> = taken.chain(put).chain(back).collect();
        let journal = journal(home);
        home::save(&journal, &moves)?;
        fs::File::options().write(true).open(&journal)?.sync_all()?;
        for (i, (from, to)) in moves.iter().enumerate() {
            // Fonts lie deep.
            let made = fs::create_dir_all(to.parent().unwrap());
            let Err(why) = made.and_then(|_| relocate(from, to)) else { continue };
            for (from, to) in moves[..i].iter().rev() {
                let lost = |_| Failure::HalfDone(away.display().to_string());
                relocate(to, from).map_err(lost)?;
            }
            fs::remove_file(&journal)?;
            return Err(why.into());
        }
        Ok(fs::remove_file(journal)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{plan::{Installed, Plan}, testing::{Temp, body, catalog, entry, sha, texts}};
    use std::cell::Cell;

    fn shop(t: &Temp) -> Source {
        let entries = entries();
        let [catalog, known] = texts(&entries, &[("big", "1")]);
        t.put("shop/catalog.json", &catalog);
        t.put("shop/known.json", &known);
        for (id, v) in [("big", "2"), ("lib", "1")] {
            t.put(&format!("shop/files/{}.zip", sha(&body(id, v))), &body(id, v));
        }
        t.put("game/data/data_001.dat", "");
        t.put("game/data/my.zip", "unknown");
        Source::new(t.path("shop").to_str().unwrap(), &t.path("home"))
    }

    fn entries() -> [String; 2] {
        [entry("big", "2", "content", "lib", ""), entry("lib", "1", "base", "", "")]
    }

    fn job(plan: impl Fn(&Installed, &crate::Catalog) -> Plan, t: &Temp) -> Job {
        let c = catalog(&entries(), &[("big", "1")]);
        let zips = game::zips(&t.path("game/data"), &t.path("home")).unwrap();
        let plan = plan(&Installed::new(&zips, &c), &c);
        let put = plan.put.iter().map(|p| p.release.file.clone()).collect();
        let back = plan.back.map_or(vec![], |r| r.zips);
        Job { put, take: plan.take.into_iter().map(|t| t.zip).collect(), back }
    }

    fn run(job: &Job, t: &Temp, source: &Source) -> Result<(), Failure> {
        job.run(&t.path("game/data"), &t.path("home"), source, &|_| true, &|| {})
    }

    fn data(t: &Temp) -> Vec<(String, String)> {
        t.files("game/data").into_iter().filter(|(name, _)| name != "data_001.dat").collect()
    }

    fn named(files: &[(&str, &str)]) -> Vec<(String, String)> {
        files.iter().map(|(n, t)| (n.to_string(), t.to_string())).collect()
    }

    #[test]
    fn update_with_a_dependency_then_removal() {
        let t = Temp::new();
        let shop = shop(&t);
        t.put("game/data/old big.zip", "big 1");
        run(&job(|at, c| Plan::install(&["big"], at, c), &t), &t, &shop).unwrap();
        let mine = ("my.zip", "unknown");
        assert_eq!(data(&t), named(&[("big-2.zip", "big 2"), ("lib-1.zip", "lib 1"), mine]));
        run(&job(|at, c| Plan::remove("big", at, c), &t), &t, &shop).unwrap();
        assert_eq!(data(&t), named(&[("lib-1.zip", "lib 1"), mine]));
        let day = dates::text(dates::today(), false);
        let (old, new) = (format!("{day}/old big.zip"), format!("{day} 02/big-2.zip"));
        let kept = [(new.as_str(), "big 2"), (old.as_str(), "big 1")];
        let mut kept = named(&kept);
        kept.sort();
        assert_eq!(t.files("home/replaced"), kept);
        assert_eq!(t.files("home/downloads"), []);
        let back = |at: &Installed, c: &crate::Catalog| {
            let kept = game::removed(&t.path("home")).unwrap();
            let [removed] = at.removed(&kept, c).try_into().unwrap();
            assert_eq!((removed.id.as_str(), removed.version.as_str()), ("big", "2"));
            Plan::restore(removed, at, c)
        };
        run(&job(back, &t), &t, &shop).unwrap();
        assert_eq!(data(&t), named(&[("big-2.zip", "big 2"), ("lib-1.zip", "lib 1"), mine]));
        assert_eq!(t.files("home/replaced"), named(&[(&old, "big 1")]));
    }

    #[test]
    fn a_wrong_file_changes_nothing() {
        let t = Temp::new();
        let shop = shop(&t);
        t.put("game/data/old big.zip", "big 1");
        t.put(&format!("shop/files/{}.zip", sha("lib 1")), "bil 1");
        let got = run(&job(|at, c| Plan::install(&["big"], at, c), &t), &t, &shop);
        assert_eq!(got, Err(Failure::BadFile("lib-1.zip".into())));
        assert_eq!(data(&t), named(&[("my.zip", "unknown"), ("old big.zip", "big 1")]));
        assert_eq!(t.files("home/downloads"), named(&[(&sha("big 2"), "big 2")]));
    }

    #[test]
    fn cancelled_download_changes_nothing() {
        let t = Temp::new();
        let shop = shop(&t);
        let (job, heard) = (job(|at, c| Plan::install(&["big"], at, c), &t), Cell::new(0));
        let go_on = |n| {
            heard.set(heard.get() + n);
            false
        };
        let got = job.run(&t.path("game/data"), &t.path("home"), &shop, &go_on, &|| {});
        assert_eq!((got, heard.get()), (Err(Failure::Cancelled), 5));
        assert_eq!(data(&t), named(&[("my.zip", "unknown")]));
        assert_eq!(t.files("home/downloads"), []);
    }

    #[test]
    fn an_unknown_file_is_not_overwritten() {
        let t = Temp::new();
        let shop = shop(&t);
        t.put("game/data/big-2.zip", "mine");
        let got = run(&job(|at, c| Plan::install(&["big"], at, c), &t), &t, &shop);
        assert_eq!(got, Err(Failure::Taken("big-2.zip".into())));
        assert_eq!(data(&t), named(&[("big-2.zip", "mine"), ("my.zip", "unknown")]));
    }

    #[test]
    fn a_failed_swap_is_undone() {
        let t = Temp::new();
        let shop = shop(&t);
        t.put("game/data/old big.zip", "big 1");
        let mut job = job(|at, c| Plan::install(&["big"], at, c), &t);
        job.take.push("not there.zip".into());
        assert!(matches!(run(&job, &t, &shop), Err(Failure::Disk(_))));
        assert_eq!(data(&t), named(&[("my.zip", "unknown"), ("old big.zip", "big 1")]));
    }

    #[test]
    fn a_swap_cut_short_is_finished() {
        // A new zip under the old one's name: taken away, then put.
        let states: [&[(&str, &str)]; 5] = [
            &[("game/a.zip", "old"), ("home/new", "new")],
            &[("game/a.zip", "old"), ("home/away/a.zip", "old"), ("home/new", "new")],
            &[("home/away/a.zip", "old"), ("home/new", "new")],
            &[("game/a.zip", "new"), ("home/away/a.zip", "old"), ("home/new", "new")],
            &[("game/a.zip", "new"), ("home/away/a.zip", "old")],
        ];
        for files in states {
            let t = Temp::new();
            files.iter().for_each(|(name, text)| t.put(name, text));
            let moves = [("game/a.zip", "home/away/a.zip"), ("home/new", "game/a.zip")];
            let moves = moves.map(|(from, to)| (t.path(from), t.path(to)));
            home::save(&t.path("home/swap.json"), &moves).unwrap();
            finish_swap(&t.path("home")).unwrap();
            assert_eq!(t.files(""), named(&[("game/a.zip", "new"), ("home/away/a.zip", "old")]));
        }
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_running_game_is_left_alone() {
        let t = Temp::new();
        let shop = shop(&t);
        let archive = fs::File::open(t.path("game/data/data_001.dat")).unwrap();
        let mut game = std::process::Command::new("cat")
            .stdin(std::process::Stdio::piped())
            .stdout(archive)
            .spawn()
            .unwrap();
        let got = run(&job(|at, c| Plan::install(&["big"], at, c), &t), &t, &shop);
        game.kill().unwrap();
        game.wait().unwrap();
        assert_eq!((got, data(&t)), (Err(Failure::GameRuns), named(&[("my.zip", "unknown")])));
    }
}
