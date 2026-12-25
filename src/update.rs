//! The launcher's own update: it takes its new build where the catalog is.
use crate::{failure::Failure, source::{Build, Source, hex}};
use flate2::read::GzDecoder;
use sha2::{Digest, Sha256};
use std::{
    cell::Cell,
    env, fs, io,
    path::{Path, PathBuf},
    sync::OnceLock,
};

/// Where the program lies. Once its file is replaced the system tells another name, so it is
/// to be asked for at the start.
pub fn exe() -> &'static Path {
    static EXE: OnceLock<PathBuf> = OnceLock::new();
    EXE.get_or_init(|| env::current_exe().unwrap())
}

fn sha_of(path: &Path) -> io::Result<String> {
    let mut hash = Sha256::new();
    io::copy(&mut fs::File::open(path)?, &mut hash)?;
    Ok(hex(hash))
}

/// What the build that runs is known by.
pub fn id() -> &'static str {
    static ID: OnceLock<String> = OnceLock::new();
    ID.get_or_init(|| sha_of(running()).map_or(String::new(), |sha| sha[..8].into()))
}

/// The file that runs, whatever lies in its place.
fn running() -> &'static Path {
    if cfg!(target_os = "linux") { Path::new("/proc/self/exe") } else { exe() }
}

/// The build moved aside: Windows doesn't let the one that runs be replaced or removed.
fn aside(exe: &Path) -> PathBuf {
    exe.with_added_extension("old")
}

pub fn clean() {
    let _ = fs::remove_file(aside(exe()));
}

/// Whether another build is in place now, to be there after a restart. `told` hears how much of
/// how much has come.
pub fn update(source: &Source, told: &dyn Fn(u64, u64)) -> Result<bool, Failure> {
    bring(source, running(), exe(), told)
}

fn bring(
    source: &Source,
    running: &Path,
    exe: &Path,
    told: &dyn Fn(u64, u64),
) -> Result<bool, Failure> {
    let Some(build) = source.build(env::consts::OS)? else { return Ok(false) };
    let Build { file: build, packed, .. } = build;
    if sha_of(running)? == build.sha256 {
        return Ok(false);
    }
    if sha_of(exe).ok().as_ref() != Some(&build.sha256) {
        let (is_packed, file) = (packed.is_some(), packed.unwrap_or_else(|| build.clone()));
        // What came the last time stays, but not of another build.
        let dir = source.update_dir();
        for old in fs::read_dir(&dir).into_iter().flatten().flatten() {
            if !old.file_name().to_string_lossy().starts_with(&file.sha256) {
                let _ = fs::remove_file(old.path());
            }
        }
        let come = Cell::new(0);
        let mut got = source.file_to(&dir, &file, &|n| {
            come.set(come.get() + n);
            told(come.get(), file.size);
            true
        })?;
        if is_packed {
            let plain = dir.join(&build.sha256);
            let mut from = GzDecoder::new(fs::File::open(&got)?);
            io::copy(&mut from, &mut fs::File::create(&plain)?)?;
            if sha_of(&plain)? != build.sha256 {
                let _ = fs::remove_dir_all(&dir);
                return Err(Failure::BadFile(build.name));
            }
            got = plain;
        }
        put(&got, exe)?;
        let _ = fs::remove_dir_all(dir);
    }
    Ok(true)
}

fn put(from: &Path, exe: &Path) -> io::Result<()> {
    let new = exe.with_added_extension("new");
    fs::copy(from, &new)?;
    fs::set_permissions(&new, fs::metadata(exe)?.permissions())?;
    if fs::rename(&new, exe).is_ok() {
        return Ok(());
    }
    let old = aside(exe);
    let _ = fs::remove_file(&old);
    fs::rename(exe, &old)?;
    fs::rename(&new, exe).inspect_err(|_| {
        let _ = fs::rename(&old, exe);
    })
}

/// Runs what is in place now, as this one was run.
pub fn restart() {
    let mut next = std::process::Command::new(exe());
    next.args(env::args_os().skip(1));
    #[cfg(unix)]
    let _ = std::os::unix::process::CommandExt::exec(&mut next);
    #[cfg(not(unix))]
    let _ = next.spawn();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Temp, sha};
    use std::io::Write;

    /// Only by gzip.
    fn packed(t: &Temp) {
        let mut gz = flate2::write::GzEncoder::new(vec![], flate2::Compression::default());
        gz.write_all(b"three").unwrap();
        let gz = gz.finish().unwrap();
        fs::write(t.path("shop/launcher/new.gz"), &gz).unwrap();
        let file = |name: &str, sha: String, size| {
            format!(
                r#""name": "{name}", "sha256": "{sha}", "size": {size}, "url": "launcher/{name}""#
            )
        };
        let sha_gz = sha_of(&t.path("shop/launcher/new.gz")).unwrap();
        let (plain, gz) = (file("new", sha("three"), 5), file("new.gz", sha_gz, gz.len()));
        let builds = format!(r#"{{"{}": {{{plain}, "packed": {{{gz}}}}}}}"#, env::consts::OS);
        t.put("shop/launcher/builds.json", &builds);
    }

    #[test]
    fn brings_the_new_build() {
        let t = Temp::new();
        t.put("bin/launcher", "one");
        t.put("running", "one");
        let source = |text: &str| {
            t.put("shop/launcher/new", text);
            let file = |sha: String| {
                let size = text.len();
                format!(
                    r#"{{"name": "new", "sha256": "{sha}", "size": {size}, "url": "launcher/new"}}"#
                )
            };
            let system = env::consts::OS;
            let builds = format!(r#"{{"{system}": {}}}"#, file(sha(text)));
            t.put("shop/launcher/builds.json", &builds);
            Source::new(t.path("shop").to_str().unwrap(), &t.path("home"))
        };
        let bring = |s: Source| {
            bring(&s, &t.path("running"), &t.path("bin/launcher"), &|_, _| {})
        };
        let there = || t.files("bin");
        assert_eq!(bring(source("one")), Ok(false));
        assert_eq!(there(), [("launcher".into(), "one".into())]);
        assert_eq!(bring(source("two")), Ok(true));
        assert_eq!(there(), [("launcher".into(), "two".into())]);
        assert_eq!(t.files("home"), []);
        // It is there already, waiting for the restart.
        let again = source("two");
        fs::remove_file(t.path("shop/launcher/new")).unwrap();
        assert_eq!(bring(again), Ok(true));
        packed(&t);
        assert_eq!(bring(Source::new(t.path("shop").to_str().unwrap(), &t.path("home"))), Ok(true));
        assert_eq!(there(), [("launcher".into(), "three".into())]);
        assert_eq!(t.files("home"), []);
        t.put("shop/launcher/builds.json", "{}");
        let none = Source::new(t.path("shop").to_str().unwrap(), &t.path("home"));
        assert_eq!(bring(none), Ok(false));
    }
}
