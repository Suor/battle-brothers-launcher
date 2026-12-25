//! Where the catalog, its pictures and mods come from: a dir or a server.
use crate::{catalog::{Catalog, File}, failure::Failure, home};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use ureq::{Agent, RequestBuilder, tls::TlsConfig, typestate::WithoutBody};

/// For the catalog and for a picture, and for a file to bring anything at all.
const PATIENCE: Duration = Duration::from_secs(60);

const PARTS: [&str; 2] = ["catalog.json", "known.json"];

enum Place {
    Dir(PathBuf),
    Web(String),
}

pub struct Source {
    place: Place,
    home: PathBuf,
    agent: Agent,
}

/// What the kept catalog is a copy of.
#[derive(Serialize, Deserialize, Default)]
struct Origin {
    address: String,
    /// When the server last confirmed it, in seconds of Unix.
    checked: u64,
    tags: HashMap<String, Tags>,
}

#[derive(Serialize, Deserialize, Default, Clone)]
struct Tags {
    etag: Option<String>,
    modified: Option<String>,
}

/// Of the launcher itself or of the engine.
#[derive(Deserialize, Clone)]
pub struct Build {
    #[serde(flatten)]
    pub file: File,
    /// The same by gzip.
    #[serde(default)]
    pub packed: Option<File>,
    #[serde(default)]
    pub version: String,
}

pub struct Kept {
    pub catalog: Catalog,
    pub checked: u64,
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

pub fn hex(hash: Sha256) -> String {
    hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap()
}

impl Source {
    pub fn new(address: &str, home: &Path) -> Self {
        let web = ["http://", "https://"].iter().any(|p| address.starts_with(p));
        // It has no post-quantum algorithms, but the other provider needs a build of much C.
        #[allow(deprecated)]
        let crypto = rustls::crypto::ring::default_provider();
        let tls = TlsConfig::builder()
            .unversioned_rustls_crypto_provider(Arc::new(crypto))
            .build();
        let config = Agent::config_builder()
            .tls_config(tls)
            .http_status_as_error(false)
            .user_agent("bbm-launcher")
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_recv_response(Some(Duration::from_secs(20)));
        let place = match web {
            true => Place::Web(address.trim_end_matches('/').into()),
            false => Place::Dir(address.into()),
        };
        Self { place, home: home.into(), agent: config.build().into() }
    }

    fn kept_dir(&self) -> PathBuf {
        self.home.join("catalog")
    }

    fn origin(&self) -> Origin {
        let kept: Origin = home::read(&self.kept_dir().join("origin.json"));
        match &self.place {
            Place::Web(address) if *address == kept.address => kept,
            _ => Origin::default(),
        }
    }

    /// The catalog this server gave the last time.
    pub fn kept(&self) -> Option<Kept> {
        let checked = Some(self.origin().checked).filter(|t| *t > 0)?;
        let [catalog, known] = PARTS.map(|p| fs::read(self.kept_dir().join(p)));
        Some(Kept { catalog: Catalog::parse(&catalog.ok()?, &known.ok()?).ok()?, checked })
    }

    /// The catalog, None when it is still the kept one.
    pub fn refresh(&self) -> Result<Option<Catalog>, Failure> {
        let address = match &self.place {
            Place::Web(address) => address,
            Place::Dir(dir) => {
                let read = |p| fs::read(dir.join(p));
                let read = |p| read(p).map_err(|e| Failure::BadCatalog(format!("{p}: {e}")));
                return Catalog::parse(&read(PARTS[0])?, &read(PARTS[1])?).map(Some);
            }
        };
        // Tags of an unreadable copy would keep it forever.
        let mut origin = if self.kept().is_some() { self.origin() } else { Origin::default() };
        origin.address = address.clone();
        let mut fresh = HashMap::new();
        for part in PARTS {
            if let Some((bytes, tags)) = self.ask(part, origin.tags.get(part))? {
                origin.tags.insert(part.into(), tags);
                fresh.insert(part, bytes);
            }
        }
        origin.checked = now();
        let dir = self.kept_dir();
        let mut catalog = None;
        if !fresh.is_empty() {
            let part = |p| fresh.get(p).cloned().map_or_else(|| fs::read(dir.join(p)), Ok);
            catalog = Some(Catalog::parse(&part(PARTS[0])?, &part(PARTS[1])?)?);
            // While its parts are of different times the copy belongs to none.
            let _ = fs::remove_file(dir.join("origin.json"));
            for (part, bytes) in &fresh {
                home::write(&dir.join(part), bytes)?;
            }
        }
        home::save(&dir.join("origin.json"), &origin)?;
        if let Some(catalog) = &catalog {
            self.drop_old_pictures(catalog);
        }
        Ok(catalog)
    }

    /// Where a build of the launcher is downloaded.
    pub fn update_dir(&self) -> PathBuf {
        self.home.join("update")
    }

    /// The newest one: of the launcher by the system's name.
    pub fn build(&self, name: &str) -> Result<Option<Build>, Failure> {
        let mut text = vec![];
        let read = self.open("launcher/builds.json", PATIENCE)?.read_to_end(&mut text);
        read.map_err(|_| Failure::NoConnection)?;
        let builds: HashMap<String, Build> =
            serde_json::from_slice(&text).map_err(|e| Failure::BadCatalog(e.to_string()))?;
        Ok(builds.into_iter().find(|(system, _)| system == name).map(|b| b.1))
    }

    fn drop_old_pictures(&self, catalog: &Catalog) {
        let shots = catalog.mods.iter().flat_map(|m| &m.images);
        let used: HashSet<&str> = shots.map(|i| file_name(&i.0)).collect();
        for f in fs::read_dir(self.home.join("pictures")).into_iter().flatten().flatten() {
            if !f.file_name().to_str().is_some_and(|n| used.contains(n)) {
                let _ = fs::remove_file(f.path());
            }
        }
    }

    /// None when what the tags are of hasn't changed.
    fn ask(&self, name: &str, tags: Option<&Tags>) -> Result<Option<(Vec<u8>, Tags)>, Failure> {
        let mut request = self.get(name, PATIENCE);
        let tags = tags.cloned().unwrap_or_default();
        for (header, tag) in [("If-None-Match", tags.etag), ("If-Modified-Since", tags.modified)] {
            if let Some(tag) = tag {
                request = request.header(header, tag);
            }
        }
        let mut answer = request.call().map_err(|_| Failure::NoConnection)?;
        match answer.status().as_u16() {
            200 => {}
            304 => return Ok(None),
            code => return Err(Failure::Status(code)),
        }
        let tag = |name| Some(answer.headers().get(name)?.to_str().ok()?.to_string());
        let tags = Tags { etag: tag("etag"), modified: tag("last-modified") };
        let body = answer.body_mut().with_config().limit(1 << 28).read_to_vec();
        Ok(Some((body.map_err(|_| Failure::NoConnection)?, tags)))
    }

    fn get(&self, name: &str, patience: Duration) -> RequestBuilder<WithoutBody> {
        let Place::Web(address) = &self.place else { unreachable!() };
        let request = self.agent.get(match name.contains("://") {
            true => name.into(),
            false => format!("{address}/{name}"),
        });
        request.config().timeout_global(Some(patience)).build()
    }

    fn open(&self, name: &str, patience: Duration) -> Result<Box<dyn Read>, Failure> {
        self.open_at(name, patience, 0).map(|(reader, _)| reader)
    }

    /// From that byte on, or from the start when it can't; tells which.
    fn open_at(
        &self,
        name: &str,
        patience: Duration,
        at: u64,
    ) -> Result<(Box<dyn Read>, u64), Failure> {
        if let Place::Dir(dir) = &self.place {
            return Ok((Box::new(fs::File::open(dir.join(name))?), 0));
        }
        let mut request = self.get(name, patience);
        if at > 0 {
            request = request.header("Range", format!("bytes={at}-"));
        }
        let answer = request.call().map_err(|_| Failure::NoConnection)?;
        let at = match answer.status().as_u16() {
            200 => 0,
            206 if at > 0 => at,
            code => return Err(Failure::Status(code)),
        };
        Ok((Box::new(answer.into_body().into_reader()), at))
    }

    /// Where the picture lies or will.
    pub fn picture_path(&self, name: &str) -> PathBuf {
        match &self.place {
            Place::Dir(dir) => dir.join(name),
            Place::Web(_) => self.home.join("pictures").join(file_name(name)),
        }
    }

    /// The picture's own file, which a server is asked for only once.
    pub fn picture(&self, name: &str) -> Result<PathBuf, Failure> {
        let kept = self.picture_path(name);
        if matches!(self.place, Place::Web(_)) && !kept.exists() {
            let mut bytes = vec![];
            let read = self.open(name, PATIENCE)?.read_to_end(&mut bytes);
            read.map_err(|_| Failure::NoConnection)?;
            home::write(&kept, &bytes)?;
        }
        Ok(kept)
    }

    /// The mod's zip in our dir, checked. `go_on` hears of each piece and may stop it. What came
    /// before the connection broke is kept for the next time.
    pub fn file(&self, file: &File, go_on: &dyn Fn(u64) -> bool) -> Result<PathBuf, Failure> {
        self.file_to(&self.home.join("downloads"), file, go_on)
    }

    pub fn file_to(
        &self,
        dir: &Path,
        file: &File,
        go_on: &dyn Fn(u64) -> bool,
    ) -> Result<PathBuf, Failure> {
        fs::create_dir_all(dir)?;
        let (done, part) = (dir.join(&file.sha256), dir.join(format!("{}.part", file.sha256)));
        if done.metadata().is_ok_and(|m| m.len() == file.size) {
            go_on(file.size);
            return Ok(done);
        }
        let ours = format!("files/{}.zip", file.sha256);
        let heard = Cell::new(0);
        let hear = |at: u64| {
            let more = at.saturating_sub(heard.get());
            heard.set(heard.get() + more);
            go_on(more)
        };
        let get = |address: &str| {
            let was_begun = part.exists();
            let mut got = self.fetch_all(file, address, &part, &hear);
            // The beginning may be of a spoiled file.
            if was_begun && matches!(got, Err(Failure::BadFile(_) | Failure::Status(416))) {
                fs::remove_file(&part)?;
                got = self.fetch_all(file, address, &part, &hear);
            }
            if matches!(got, Err(Failure::BadFile(_) | Failure::Cancelled)) {
                let _ = fs::remove_file(&part);
            }
            got
        };
        let theirs = file.url.as_ref().filter(|url| match self.place {
            Place::Web(_) => true,
            Place::Dir(_) => !url.contains("://"),
        });
        match theirs.map(|url| get(url)) {
            Some(got @ (Ok(()) | Err(Failure::Cancelled | Failure::Disk(_)))) => got,
            _ => get(&ours),
        }?;
        fs::rename(part, &done)?;
        Ok(done)
    }

    /// However slow it is and often breaks, while each time brings more.
    fn fetch_all(
        &self,
        f: &File,
        address: &str,
        to: &Path,
        go_on: &dyn Fn(u64) -> bool,
    ) -> Result<(), Failure> {
        let size = || to.metadata().map_or(0, |m| m.len());
        loop {
            let before = size();
            let got = self.fetch(f, address, to, go_on);
            if got != Err(Failure::NoConnection) || size() <= before {
                return got;
            }
        }
    }

    /// `go_on` hears how much there is.
    fn fetch(
        &self,
        f: &File,
        address: &str,
        to: &Path,
        go_on: &dyn Fn(u64) -> bool,
    ) -> Result<(), Failure> {
        let there = to.metadata().map_or(0, |m| m.len());
        let there = if there < f.size { there } else { 0 };
        let (mut from, mut size) = self.open_at(address, PATIENCE, there)?;
        // Windows doesn't let the length of one opened to append be set.
        let mut open = fs::File::options();
        let mut out = open.read(true).write(true).create(true).truncate(false).open(to)?;
        out.set_len(size)?;
        let (mut hash, mut piece) = (Sha256::new(), vec![0; 1 << 16]);
        io::copy(&mut out, &mut hash)?;
        loop {
            let n = match from.read(&mut piece) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => return Err(Failure::NoConnection),
            };
            out.write_all(&piece[..n])?;
            hash.update(&piece[..n]);
            size += n as u64;
            if size > f.size {
                break;
            }
            if !go_on(size) {
                return Err(Failure::Cancelled);
            }
        }
        out.sync_all()?;
        if size != f.size || hex(hash) != f.sha256 {
            return Err(Failure::BadFile(f.name.clone()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Temp, body, entry, sha, texts};
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
        sync::Mutex,
        thread,
    };

    /// Headers and the body for a path and the headers asked with.
    type Answer = Box<dyn Fn(&str, &str) -> (String, Vec<u8>) + Send>;

    /// A server and what it was asked for with which answer.
    struct Server {
        address: String,
        log: Arc<Mutex<Vec<String>>>,
    }

    impl Server {
        fn new(answer: Answer) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let address = format!("http://{}/shop", listener.local_addr().unwrap());
            let log = Arc::new(Mutex::new(vec![]));
            let told = log.clone();
            thread::spawn(move || {
                for stream in listener.incoming() {
                    let mut stream = stream.unwrap();
                    let lines = BufReader::new(&stream).lines().map(Result::unwrap);
                    let asked: Vec<_> = lines.take_while(|l| !l.is_empty()).collect();
                    let path = asked[0].split(' ').nth(1).unwrap();
                    let path = path.strip_prefix("/shop/").unwrap();
                    let (head, body) = answer(path, &asked.join("\n").to_lowercase());
                    told.lock().unwrap().push(format!("{path} {}", &head[..3]));
                    write!(stream, "HTTP/1.1 {head}\r\nConnection: close\r\n\r\n").unwrap();
                    stream.write_all(&body).unwrap();
                }
            });
            Self { address, log }
        }

        fn log(&self) -> Vec<String> {
            std::mem::take(&mut self.log.lock().unwrap())
        }
    }

    /// Of a catalog with the mods, told unchanged by a header asked with.
    fn tagged(tag: &'static str, asked: &'static str) -> Answer {
        let [catalog, known] = texts(&[entry("a", "1", "base", "", "")], &[]);
        Box::new(move |path, head| {
            let body = if path == "known.json" { &known } else { &catalog };
            if head.contains(asked) {
                return ("304 Not Modified".into(), vec![]);
            }
            let length = body.len();
            (format!("200 OK\r\n{tag}\r\nContent-Length: {length}"), body.clone().into_bytes())
        })
    }

    fn ids(catalog: Option<&Catalog>) -> Option<Vec<&str>> {
        catalog.map(|c| c.mods.iter().map(|m| m.id.as_str()).collect())
    }

    fn asks_once(answer: Answer) {
        let (t, server) = (Temp::new(), Server::new(answer));
        let source = Source::new(&server.address, &t.path(""));
        assert_eq!(source.kept().map(|k| k.checked), None);
        assert_eq!(ids(source.refresh().unwrap().as_ref()), Some(vec!["a"]));
        assert_eq!(server.log(), ["catalog.json 200", "known.json 200"]);
        let source = Source::new(&format!("{}/", server.address), &t.path(""));
        assert_eq!(ids(source.refresh().unwrap().as_ref()), None);
        assert_eq!(server.log(), ["catalog.json 304", "known.json 304"]);
        let kept = source.kept().unwrap();
        assert_eq!((ids(Some(&kept.catalog)), kept.catalog.known.len()), (Some(vec!["a"]), 1));
    }

    #[test]
    fn unchanged_by_etag() {
        asks_once(tagged("ETag: \"v1\"", "if-none-match: \"v1\""));
    }

    #[test]
    fn unchanged_by_date() {
        let date = "Last-Modified: Thu, 24 Dec 2026 10:00:00 GMT";
        asks_once(tagged(date, "if-modified-since: thu, 24 dec 2026 10:00:00 gmt"));
    }

    #[test]
    fn a_spoiled_copy_is_asked_for_anew() {
        let t = Temp::new();
        let server = Server::new(tagged("ETag: \"v1\"", "if-none-match: \"v1\""));
        let source = Source::new(&server.address, &t.path(""));
        source.refresh().unwrap();
        t.put("catalog/known.json", "{");
        assert_eq!(ids(source.refresh().unwrap().as_ref()), Some(vec!["a"]));
    }

    #[test]
    fn no_connection_leaves_the_kept_catalog() {
        let t = Temp::new();
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let address = format!("http://127.0.0.1:{port}");
        let source = Source::new(&address, &t.path(""));
        assert_eq!(source.refresh().err(), Some(Failure::NoConnection));
        assert!(source.kept().is_none());
        let [catalog, known] = texts(&[entry("a", "1", "base", "", "")], &[]);
        t.put("catalog/catalog.json", &catalog);
        t.put("catalog/known.json", &known);
        let origin = format!(r#"{{"address": "{address}", "checked": 5, "tags": {{}}}}"#);
        t.put("catalog/origin.json", &origin);
        assert_eq!(source.refresh().err(), Some(Failure::NoConnection));
        let kept = source.kept().unwrap();
        assert_eq!((ids(Some(&kept.catalog)), kept.checked), (Some(vec!["a"]), 5));
        assert!(Source::new("http://127.0.0.1:1", &t.path("")).kept().is_none());
    }

    #[test]
    fn not_a_catalog() {
        let t = Temp::new();
        let page = |_: &str, _: &str| ("200 OK\r\nContent-Length: 6".into(), b"<html>".to_vec());
        let server = Server::new(Box::new(page));
        let got = Source::new(&server.address, &t.path("")).refresh().err();
        let why = "expected value at line 1 column 1";
        assert_eq!(got, Some(Failure::BadCatalog(why.into())));
        assert_eq!(t.files("catalog"), []);
    }

    fn zip() -> File {
        let text = body("a", "1");
        File { name: "a.zip".into(), sha256: sha(&text), size: text.len() as u64, url: None }
    }

    #[test]
    fn a_connection_that_breaks_goes_on() {
        let t = Temp::new();
        // Tells of all that is left, gives a byte.
        let server = Server::new(Box::new(|_, head| {
            let at = head.split("range: bytes=").nth(1).and_then(|s| s.split('-').next());
            let at: usize = at.map_or(0, |n| n.parse().unwrap());
            let code = if at > 0 { "206 Partial Content" } else { "200 OK" };
            let body = body("a", "1").into_bytes()[at..=at].to_vec();
            (format!("{code}\r\nContent-Length: {}", 3 - at), body)
        }));
        let got = Source::new(&server.address, &t.path("")).file(&zip(), &|_| true);
        assert_eq!(fs::read_to_string(got.unwrap()).unwrap(), body("a", "1"));
        assert_eq!(server.log().len(), 3);
    }

    fn fetched(answer: (&'static str, &'static str)) -> (Result<(), Failure>, Vec<String>) {
        let t = Temp::new();
        let server = Server::new(Box::new(move |_, _| (answer.0.into(), answer.1.into())));
        let got = Source::new(&server.address, &t.path("")).file(&zip(), &|_| true).map(|_| ());
        // Once more when a part came.
        let is_cut = got == Err(Failure::NoConnection);
        assert_eq!(server.log().len(), 1 + is_cut as usize);
        (got, t.files("downloads").into_iter().map(|(name, _)| name).collect())
    }

    #[test]
    fn downloads() {
        assert_eq!(fetched(("200 OK\r\nContent-Length: 3", "a 1")), (Ok(()), vec![zip().sha256]));
        let cut = fetched(("200 OK\r\nContent-Length: 3", "a"));
        let begun = format!("{}.part", zip().sha256);
        assert_eq!(cut, (Err(Failure::NoConnection), vec![begun]));
        let wrong = fetched(("200 OK\r\nContent-Length: 3", "a 2"));
        assert_eq!(wrong, (Err(Failure::BadFile("a.zip".into())), vec![]));
        let long = fetched(("200 OK\r\nContent-Length: 5", "a 1 1"));
        assert_eq!(long, (Err(Failure::BadFile("a.zip".into())), vec![]));
        let none = fetched(("404 Not Found\r\nContent-Length: 0", ""));
        assert_eq!(none, (Err(Failure::Status(404)), vec![]));
    }

    #[test]
    fn the_authors_file_goes_first() {
        let ask = |theirs: (&'static str, &'static str)| {
            let t = Temp::new();
            let hub = Server::new(Box::new(move |_, _| (theirs.0.into(), theirs.1.into())));
            let ok = |_: &str, _: &str| ("200 OK\r\nContent-Length: 3".into(), b"a 1".to_vec());
            let server = Server::new(Box::new(ok));
            let file = File { url: Some(format!("{}/a.zip", hub.address)), ..zip() };
            let heard = Cell::new(0);
            let got = Source::new(&server.address, &t.path("")).file(&file, &|n| {
                heard.set(heard.get() + n);
                true
            });
            assert_eq!((got.is_ok(), heard.get(), hub.log().len()), (true, 3, 1));
            server.log().len()
        };
        assert_eq!(ask(("200 OK\r\nContent-Length: 3", "a 1")), 0);
        assert_eq!(ask(("200 OK\r\nContent-Length: 3", "a 2")), 1);
        assert_eq!(ask(("404 Not Found\r\nContent-Length: 0", "")), 1);
    }

    #[test]
    fn goes_on_where_it_stopped() {
        let ask = |begun: &str, parts: bool| {
            let t = Temp::new();
            let server = Server::new(Box::new(move |_, head| {
                let at = head.split("range: bytes=").nth(1).and_then(|s| s.split('-').next());
                let at = at.filter(|_| parts).map_or(0, |n| n.parse().unwrap());
                let code = if at > 0 { "206 Partial Content" } else { "200 OK" };
                let body = body("a", "1").into_bytes()[at..].to_vec();
                (format!("{code}\r\nContent-Length: {}", body.len()), body)
            }));
            t.put(&format!("downloads/{}.part", zip().sha256), begun);
            let heard = Cell::new(0);
            let got = Source::new(&server.address, &t.path("")).file(&zip(), &|n| {
                heard.set(heard.get() + n);
                true
            });
            let text = fs::read_to_string(got.unwrap()).unwrap();
            assert_eq!((text, heard.get()), (body("a", "1"), 3));
            server.log().iter().map(|l| l[l.len() - 3..].to_string()).collect::<Vec<_>>()
        };
        assert_eq!(ask("a ", true), ["206"]);
        assert_eq!(ask("a ", false), ["200"]);
        assert_eq!(ask("b ", true), ["206", "200"]);
    }

    #[test]
    fn a_picture_is_asked_for_once() {
        let t = Temp::new();
        let png = |_: &str, _: &str| ("200 OK\r\nContent-Length: 3".into(), b"png".to_vec());
        let server = Server::new(Box::new(png));
        let source = Source::new(&server.address, &t.path(""));
        for _ in 0..2 {
            assert_eq!(source.picture("images/a.png"), Ok(t.path("pictures/a.png")));
        }
        assert_eq!(server.log(), ["images/a.png 200"]);
    }
}
