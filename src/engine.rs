//! modern-bb-engine: plays the game in place of its own program, in the developer's mode only.
use crate::{failure::Failure, source::{Build, Source}};
use serde::{Deserialize, Serialize};
use std::{
    cell::Cell,
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

const TOLD: &str = "build.json";

/// The one that is there.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Engine {
    pub version: String,
    pub sha256: String,
}

fn dir(home: &Path) -> PathBuf {
    home.join("engine")
}

fn program(home: &Path) -> PathBuf {
    dir(home).join(format!("bb{}", env::consts::EXE_SUFFIX))
}

/// By the name of a build in the catalog.
pub fn offered(source: &Source) -> Result<Option<Build>, Failure> {
    source.build(&format!("engine-{}", env::consts::OS))
}

pub fn there(home: &Path) -> Option<Engine> {
    let told = fs::read(dir(home).join(TOLD)).ok()?;
    serde_json::from_slice(&told).ok().filter(|_| program(home).is_file())
}

/// `go_on` hears how much has come.
pub fn put(
    build: &Build,
    source: &Source,
    home: &Path,
    go_on: &dyn Fn(u64) -> bool,
) -> Result<(), Failure> {
    let [parts, new, old] = ["part", "new", "old"].map(|e| home.join(format!("engine.{e}")));
    let come = Cell::new(0);
    let zip = source.file_to(&parts, &build.file, &|n| {
        come.set(come.get() + n);
        go_on(come.get())
    })?;
    for left in [&new, &old] {
        let _ = fs::remove_dir_all(left);
    }
    let bad = |_| Failure::BadFile(build.file.name.clone());
    let mut archive = zip::ZipArchive::new(fs::File::open(zip)?).map_err(bad)?;
    archive.extract(&new).map_err(|e| match e {
        zip::result::ZipError::Io(e) => e.into(),
        e => bad(e),
    })?;
    let told = Engine { version: build.version.clone(), sha256: build.file.sha256.clone() };
    fs::write(new.join(TOLD), serde_json::to_vec(&told).unwrap())?;
    let dir = dir(home);
    if dir.exists() {
        // Fails on Windows while it runs, and nothing is changed then.
        fs::rename(&dir, &old)?;
    }
    fs::rename(&new, &dir)?;
    for left in [&old, &parts] {
        let _ = fs::remove_dir_all(left);
    }
    Ok(())
}

pub fn remove(home: &Path) -> Result<(), Failure> {
    let old = home.join("engine.old");
    let _ = fs::remove_dir_all(&old);
    fs::rename(dir(home), &old)?;
    Ok(fs::remove_dir_all(old)?)
}

pub fn play(home: &Path, data: &Path) -> std::io::Result<()> {
    let mut engine = Command::new(program(home));
    engine.arg("--data").arg(data).current_dir(dir(home));
    crate::game::start(engine)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Temp;
    use sha2::{Digest, Sha256};
    use std::io::Write;

    #[test]
    fn puts_and_removes() {
        let t = Temp::new();
        let name = format!("engine-{}.zip", env::consts::OS);
        let offer = |text: &str| {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
            let mode = zip::write::SimpleFileOptions::default().unix_permissions(0o755);
            zip.start_file(format!("bb{}", env::consts::EXE_SUFFIX), mode).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
            let zip = zip.finish().unwrap().into_inner();
            let sha = crate::source::hex(Sha256::new_with_prefix(&zip));
            fs::create_dir_all(t.path("shop/launcher")).unwrap();
            fs::write(t.path("shop/launcher").join(&name), &zip).unwrap();
            let builds = format!(
                r#"{{"engine-{}": {{"name": "{name}", "sha256": "{sha}", "size": {},
                    "url": "launcher/{name}", "version": "{text}"}}}}"#,
                env::consts::OS,
                zip.len()
            );
            t.put("shop/launcher/builds.json", &builds);
            let source = Source::new(t.path("shop").to_str().unwrap(), &t.path("home"));
            (offered(&source).unwrap().unwrap(), source)
        };
        let home = t.path("home");
        assert_eq!(there(&home), None);
        for text in ["one", "two"] {
            let (build, source) = offer(text);
            assert_eq!(put(&build, &source, &home, &|_| true), Ok(()));
            assert_eq!(there(&home).map(|e| e.version), Some(text.into()));
            assert_eq!(fs::read_to_string(program(&home)).unwrap(), text);
            #[cfg(unix)]
            {
                let mode = std::os::unix::fs::PermissionsExt::mode(
                    &fs::metadata(program(&home)).unwrap().permissions(),
                );
                assert_eq!(mode & 0o777, 0o755);
            }
        }
        let (build, source) = offer("three");
        assert_eq!(put(&build, &source, &home, &|_| false), Err(Failure::Cancelled));
        assert_eq!(there(&home).map(|e| e.version), Some("two".into()));
        let _ = fs::remove_dir_all(home.join("engine.part"));
        assert_eq!(remove(&home), Ok(()));
        assert_eq!(t.files("home"), []);
    }
}
