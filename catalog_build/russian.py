"""Which versions of mods are in Russian: translated by Rosetta, in the mod itself or in a mod of
translations, and Russian builds from the catalog of BBLoncher, the launcher Russian players had.
"""
import hashlib, json, re, sys, zipfile
import requests
import store

SETTINGS = "https://koshk.sbs/battlebrothers/settings.json"
CYRILLIC = re.compile("[а-яё]{3}", re.I)
FEW = 10  # words of Russian: with less it is only called translated
PACK = re.compile(r'\bmod\s*=\s*\{\s*id\s*=\s*("?)([\w.:]+)\1')
IS_RUSSIAN = re.compile(r'\blang\s*=\s*"ru"')


def texts(path, names=None):
    with zipfile.ZipFile(path) as z:
        for name in z.namelist():
            if name.endswith((".nut", ".js")) and (names is None or name in names):
                yield z.read(name).decode("utf-8", "replace")


def translates(path):
    """Ids of the mods a zip has Rosetta's Russian for, or names of tables' fields with them."""
    found = set()
    for text in texts(path):
        if (m := PACK.search(text)) and IS_RUSSIAN.search(text):
            found.add(m[2])
    return found


def fetch(dir, kept, refresh):
    """BBLoncher's settings, its zips that dir lacks or has others of downloaded there."""
    if refresh or not kept.exists():
        r = requests.get(SETTINGS, timeout=60)
        r.raise_for_status()
        kept.write_bytes(r.content)
    settings = json.loads(kept.read_text())
    dir.mkdir(exist_ok=True)
    for *_, file in files(settings):
        path = dir / file["Url"].rsplit("/", 1)[1]
        if path.exists() and (not refresh or md5(path) in file["Hashes"]):
            continue
        with requests.get(file["Url"], timeout=60, stream=True) as r:
            if not r.ok:
                print(f"WARNING {file['Url']}: {r.status_code}", file=sys.stderr)
                continue
            tmp = path.with_suffix(".part")
            with tmp.open("wb") as out:
                for chunk in r.iter_content(1 << 20):
                    out.write(chunk)
        tmp.replace(path)
    return settings


def md5(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "md5").hexdigest().upper()


def game(settings, dir, out):
    """The game's own translation: {"games": {version: {"text": file, "map": file}},
    "fonts": [file]}, the files linked from out by their shas. They are put into dir by hand, by
    their md5 in the settings: the server doesn't give them to scripts. A version whose files
    aren't there is left out. DLC listed there are not taken."""
    made = {}
    for g in settings["GameVersions"]:
        for f in (f for group in g["FileGroups"] for f in group["Files"]):
            name = f["Path"].removeprefix("data/")
            kind = {"data_014.dat": "text", "data_022.dat": "map"}.get(name)
            path = dir / f["Hashes"][0]
            if not (kind or name.startswith("gfx/fonts/")) or not path.exists():
                continue
            sha = hashlib.sha256(path.read_bytes()).hexdigest()
            link = out / f"{sha}.zip"
            if not link.exists():
                link.symlink_to(path)
            for version in g["ExeVersion"].split(", "):
                made.setdefault(version, {})[kind or name] = {
                    "name": name, "sha256": sha, "size": path.stat().st_size}
    return {"fonts": list(made.pop("ANY", {}).values()),
            "games": {v: g for v, g in made.items() if "text" in g}}


def apart(settings, dir, zips, out):
    """{mod id: [(entry, True, by a machine)]} of those with Russian texts inside a zip of several
    mods, the newest, each made a zip of its own in out. zips: {id: path} of the mods' own ones."""
    found = {}
    for label, _, file in files(settings):
        path = dir / file["Url"].rsplit("/", 1)[1]
        ids = store.read_all([path])[path]["ids"] if path.exists() else []
        for id, version in ids if len(ids) > 1 else ():
            if id not in zips or id in found and store.vkey(found[id][0]) >= store.vkey(version):
                continue
            names = own_files(id, path, zips)
            if sum(len(CYRILLIC.findall(t)) for t in texts(path, names)) >= FEW:
                found[id] = version, path, names, "МАШИННЫЙ" in label
    out.mkdir(parents=True, exist_ok=True)
    made = {}
    for id, (version, path, names, machine) in found.items():
        zip = out / f"{id}-{version}-russian.zip"
        with zipfile.ZipFile(path) as z, zipfile.ZipFile(zip, "w", zipfile.ZIP_DEFLATED) as new:
            for name in sorted(names):
                # Without a date the zip is the same each time
                new.writestr(zipfile.ZipInfo(name), z.read(name), zipfile.ZIP_DEFLATED)
        made[id] = [(store.zip_entry(id, zip), True, machine)]
    return made


def own_files(id, pack, zips):
    """Names of the files of the pack that are the mod's: those its own zip has too and those in
    dirs named after it, which another version may have."""
    def listed(path):
        with zipfile.ZipFile(path) as z:
            return {n for n in z.namelist() if not n.endswith("/")}
    named = {id, id.removeprefix("mod_")}
    return {n for n in listed(pack) & (listed(zips[id]) | {
        n for n in listed(pack) if named & set(n.split("/")[:-1])})}


# Of Legends too old for any mod now
OLD = "mod_legends-assets-19.1", "mod_legends-assets-19.3", "mod_Legends_Chickens_and_Demons"


def files(settings):
    """(version, whether it is of a single file, file) of each zip once."""
    seen = set()
    for mod in settings["Mods2"]:
        for v in mod["Versions"]:
            alone = len(v["Files"]) == 1
            for f in v["Files"]:
                name = f["Url"].rsplit("/", 1)[1]
                if name.endswith(".zip") and name not in seen and not name.startswith(OLD):
                    seen.add(name)
                    yield v["VersionName"], alone, f


def builds(settings, dir, bundled):
    """{mod id: [(entry, in Russian, by a machine)]}, the newest first. A zip of several mods is
    left out, unless the rest are what the mod always has in it, bundled: {id: ids}."""
    out = {}
    for label, alone, file in files(settings):
        path = dir / file["Url"].rsplit("/", 1)[1]
        if not path.exists():
            continue
        ids = [i for i, _ in store.read_all([path])[path]["ids"]]
        mains = [i for i in ids if i in bundled and set(ids) & bundled.keys() <= bundled[i] | {i}]
        if len(mains) != 1:
            continue
        e = store.zip_entry(mains[0], path)
        # Many register an older version than they are
        if alone and (m := re.match(r"v\.(\d+(?:\.\d+)+)", label)):
            e.version = m[1]
        words = sum(len(CYRILLIC.findall(t)) for t in texts(path))
        out.setdefault(e.id, []).append((e, words >= FEW, "МАШИННЫЙ" in label))
    for found in out.values():
        found.sort(key=lambda b: store.vkey(b[0].version), reverse=True)
    return out
