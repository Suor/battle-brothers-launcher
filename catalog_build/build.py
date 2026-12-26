"""Build the launcher's catalog: the newest releases of the mods in ../mods/.

mods/<id>/ is what we write of a mod by hand, its presence lists the mod:
    mod.toml   category = one of CATEGORIES
               added = the date we took it into the catalog
               fits = {add, remove: in a started campaign, legends, reforged = true|false}, only
                      what is known; what it requires or conflicts with goes without saying,
                      legends and reforged are also known from players' logs (PLAYED)
               instead = {legends, reforged = the id of the mod's version for it}
               titled = true: its name is drawn on its banner
               banner = a file of ../../mods/_images to show instead of its page's one
               nexus = its page
               github = "owner/repo", when the service's registry lacks it
               file = of the page's files, those with this name (prep.name_stem): for a page of
                      many mods or of variants, and for a mod that registers nothing
               discord = where it's posted, for a mod that isn't on Nexus or GitHub
               name, summary = in Russian; no name: as in English
               author = when its page names another one
               ru_from = "bbloncher": the Russian texts are based on theirs
               [en] name, summary, author = for a mod with no page of its own
               source = hash of the English text these and ru.md were made of
               russian = {id: spec}: what its Russian build from BBLoncher needs besides what it
                      declares; false: the build is of no use now
               part = true: a piece of another mod, not to offer by itself
               skip = its versions which are older than their numbers say
               release = a store zip's name, to take instead of the author's newest
    ru.md      the full description in Russian, links to other mods are [name](id)
    changes.ru.md  its changes in Russian: "# version", then "- line" for each English one

Writes into OUT, touching only what changed, as launchers ask by date and ETag:
    catalog.json, images/
    files/<sha256>.zip   links to the zips offered
    known.json           {sha256: [id, version, our build or null]} of every zip of these mods we
                         know, to tell what a player has; true after them: a build in Russian
Nexus pages, their galleries and pictures are asked for
once and kept in service/sources/; --pages asks for the pages again, --refresh for the galleries
and BBLoncher's list too. Galleries need
the browser logged into Nexus (gallery.py), without it the pictures are those of the description.
Usage: build.py OUT [--pages | --refresh]
"""
import collections, datetime, hashlib, html, io, json, os, re, sys, tomllib, zipfile
from pathlib import Path
from urllib.parse import quote
import requests
from PIL import Image

HERE = Path(__file__).resolve().parent
BBM = HERE.parents[1]
SRC, MODS = BBM / "service/sources", HERE.parent / "mods"
sys.path.insert(0, str(BBM / "bbtales"))
sys.path.append(str(BBM / "service/prep"))
import store, builds, gallery, russian as ru  # noqa: E402
from prep import name_stem  # noqa: E402
from gh_release_assets import releases as gh_releases  # noqa: E402

PAGES, IMAGES = SRC / "nexus_pages_api.json", SRC / "nexus_images"
GALLERIES, CHANGES = SRC / "nexus_galleries.json", SRC / "nexus_changes.json"
RELEASES = SRC / "gh_changes.json"
LONCHER, LONCHER_ZIPS = SRC / "bbloncher_settings.json", SRC / "bbloncher"
TRANSLATIONS, ROSETTA = "mod_hackflows_translations", "mod_rosetta"
OURS = BBM / "mods/_images"  # pictures
OUR_REPO = "Suor/battle-brothers-mods"
LARGE = {"mod_reforged": "reforged", "mod_legends": "legends"}
PLAYED = 5  # logs with two mods to believe they get along
BUILDS = Path("~/.cache/bbm-launcher/builds").expanduser()
API, GAME = "https://api.nexusmods.com/v2/graphql", 1688
FIELDS = "modId name version summary description pictureUrl author uploader { name }"
CATEGORIES = ("overhaul", "content", "comfort", "helpers", "editors", "fixes", "base")
CUT = 225  # a summary this long with no end is a cut one
SOURCES = ("bbtales", "gh", "nexus")  # Discord and local zips are test builds and repacks
IMAGE_HOSTS = ("https://staticdelivery.nexusmods.com/", "https://i.imgur.com/",
               "https://raw.githubusercontent.com/")
PICTURE = (1600, 1000)  # at most
PICTURES = 8
CHANGED = 5  # releases to tell the changes of


def warn(text):
    print(f"WARNING {text}", file=sys.stderr)


def put(path, data):
    """Write unless it's there already: a new date makes every launcher download it again."""
    if path.exists() and path.read_bytes() == data:
        return
    tmp = path.with_name(f"{path.name}.{os.getpid()}.tmp")
    tmp.write_bytes(data)
    tmp.replace(path)


# --- Descriptions ---

BULLET = re.compile(r"\s*(?:[-•*–]\s+|-(?=[A-Za-z])|\d+[.)]\s+)")
TAG = re.compile(r"\[(/?)(\w+|\*)(?:=[^\]]*)?\]|<(/?)(\w+)[^>]*>")


def blocks(text):
    """BBCode with HTML as [{kind: h|p|li, runs: [[text, style]]}]; styles: "", "b", "i", "bi",
    of a link its address goes after a space."""
    text = re.sub(r"\[(img|youtube|video)[^\]]*\].*?\[/\1\]", "", text, flags=re.S | re.I)
    if re.search(r"<br\s*/?>", text):  # the newlines next to these only wrap the source
        text = re.sub(r"\n?<br\s*/?>", "\n", text.replace("\r", ""))
    out, runs, kind, link = [], [], "p", ""
    on = collections.Counter()

    def flush(next_kind="p"):
        nonlocal runs, kind
        plain = "".join(t for t, _ in runs).strip()
        if plain:
            runs[0][0], runs[-1][0] = runs[0][0].lstrip(), runs[-1][0].rstrip()
            runs = [r for r in runs if r[0]]
            # authors make headings of short lines all in bold
            bold = all("b" in s.split(" ")[0] for t, s in runs if t.strip())
            whole = kind == "p" and len(plain) < 60 and bold
            if kind == "h" or whole:
                out.append({"kind": "h", "runs": [[plain, ""]]})
            else:
                out.append({"kind": kind, "runs": runs})
        runs, kind = [], next_kind

    def add(s):
        s = re.sub(r"[ \t\xa0\ufeff]+", " ", html.unescape(s))
        for i, line in enumerate(s.split("\n")):
            if i:
                flush("h" if on["size"] else "p")
            if m := kind == "p" and not runs and BULLET.match(line):
                flush("li")
                line = line[m.end():]
            style = ("b" if on["b"] else "") + ("i" if on["i"] else "") + link
            if line and runs and runs[-1][1] == style:
                runs[-1][0] += line
            elif line:
                runs.append([line, style])

    at = 0
    for m in TAG.finditer(text):
        add(text[at:m.start()])
        at = m.end()
        close, tag = m[1] or m[3], (m[2] or m[4]).lower()
        tag = {"strong": "b", "em": "i", "heading": "size", "h1": "size", "h2": "size",
               "h3": "size"}.get(tag, tag)
        if tag in ("*", "li") and not close:
            flush("li")
        elif tag in ("list", "ul", "ol", "p", "div", "quote", "code", "spoiler", "line", "hr"):
            flush()
        elif tag == "size":
            big = re.search(r"=\"?([5-9])", m[0]) or not m[0].startswith("[size")
            if close:
                on["size"] = 0
            elif big:
                on["size"] = 1
                kind = "h" if not runs else kind
        elif tag in ("url", "a"):
            found = not close and re.search(r"(?:=|href=)[\"']?(https?://[^\s\"'\]>]+)", m[0])
            link = " " + html.unescape(found[1]) if found else ""
        elif tag in ("b", "i"):
            on[tag] = 0 if close else 1
    add(text[at:])
    flush()
    return out


MARK = re.compile(r"\*\*(.+?)\*\*|\*(.+?)\*|\[([^\]]+)\]\((https?://[^\s)]+|\w+)\)")


def md_runs(text, style="", link=""):
    runs, at = [], 0
    for m in [*MARK.finditer(text), None]:
        if plain := text[at:m.start() if m else len(text)]:
            runs.append([plain, style + link])
        if m:
            runs += md_runs(m[3], style, " " + m[4]) if m[3] else \
                md_runs(m[1] or m[2], style + ("b" if m[1] else "i"), link)
            at = m.end()
    return runs


def md_blocks(text):
    """The same blocks of ru.md: `#` headings, `-` or `1.` items, paragraphs, **bold**, *italic*,
    [link](address or id of a mod)."""
    out = []
    text = re.sub(r"^(#.*)$", r"\n\1\n", text, flags=re.M)
    for part in re.split(r"\n\s*\n|\n(?=\s*(?:-|\d+\.) )", text):
        if not (part := " ".join(part.split())):
            continue
        kind = "h" if part[0] == "#" else "li" if re.match(r"(-|\d+\.) ", part) else "p"
        part = re.sub(r"^(#+|-|\d+\.) ", "", part)
        out.append({"kind": kind, "runs": md_runs(part)})
    return out


NEXUS_MOD = re.compile(r"https?://(?:www\.)?nexusmods\.com/(?:games/)?battlebrothers/mods/(\d+)")


def page_mods(infos):
    """{page: its mod}, where it's clear which one."""
    found = collections.defaultdict(list)
    for id, info in infos.items():
        if "nexus" in info and not info.get("part"):
            found[str(info["nexus"])].append(id)
    return {page: ids[0] for page, ids in found.items() if len(ids) == 1}


def link_mods(mods, infos):
    """Points the links of descriptions to the mods of the catalog instead of their pages."""
    pages, listed = page_mods(infos), {m["id"] for m in mods}
    for m in mods:
        for run in (r for b in m["description"] + m["ru"]["description"] for r in b["runs"]):
            style, _, link = run[1].partition(" ")
            if link and "://" not in link and link not in listed:
                warn(f"{m['id']}: a link to unknown {link}")
            page = NEXUS_MOD.match(link)
            if page and pages.get(page[1]) in listed:
                link = pages[page[1]]
            run[1] = f"{style} {link}" if link and link != m["id"] else style


def picture_urls(page, shots=()):
    """The page's main picture, its gallery and those of its description, each once."""
    inline = re.findall(r"\[img[^\]]*\]\s*(.*?)\s*\[/img\]", page["description"], re.S | re.I)
    urls = dict.fromkeys([page["pictureUrl"], *shots, *inline])
    return [u for u in urls if u and u.startswith(IMAGE_HOSTS)]


# --- Mods ---

def releases(id, info, entries, rows):
    """Entries of a mod but reposts from other pages; by file: its page's files, the newest first.
    rows: {sha256: a line of the Nexus index}."""
    page = info.get("nexus")
    own = [e for e in entries if e.id == id and main_id(e.provides, e.name) == id]
    if "file" not in info:
        return [e for e in own if e.source != "nexus" or not page
                or rows[e.sha]["nexus_mod"] == page]
    known = {e.sha: e for e in own}
    found = [(r["uploaded"], sha, r) for sha, r in rows.items()
             if r["nexus_mod"] == page and name_stem(r["file_name"]) == info["file"]]
    return [known.get(sha) or
            store.Entry(id, r["declared"], None, "nexus", SRC / "nexus" / r["file_name"], sha,
                        {id: r["declared"]}, name=r["file_name"])
            for _, sha, r in sorted(found, key=lambda f: f[0], reverse=True)]


def language(file_name):
    """Of a translated file of a Nexus page, by its name: mod-1-6-1-ru 1326 1.6.1 …"""
    m = re.search(r"-([a-z]{2}(?:-[A-Z][a-z]+)?) \d+ ", file_name)
    return m and m[1]


def github_urls(st):
    """Addresses of the release zips on GitHub, for a launcher to take them there: by sha256, and
    by (repo, size) for those we have from elsewhere; it checks what it gets by the hash."""
    address = lambda r, name: "https://github.com/{}/releases/download/{}/{}".format(
        r["repo"], quote(r["tag"], safe=""), quote(name))
    read = lambda index: map(json.loads, (SRC / index).read_text().splitlines())
    found = {(r["repo"], r["size"]): address(r, r["name"]) for r in read("gh_releases.jsonl")}
    for r in read("gh_assets.jsonl"):
        path = SRC / "gh_assets" / r["file_name"]
        if path.exists():
            found[st._sha(path)] = address(r, store.clean_name("gh", r["file_name"]))
    return found


def newest(entries, origins, also=()):
    """The newest release we don't know for broken, or the newest one."""
    # Of those registering the same version, the later one goes first
    at = lambda e: origins[e.sha][1].timestamp() if e.sha in origins else 0
    released = sorted([e for e in entries if e.source in (*SOURCES, *also) and e.variant is None],
                      key=at, reverse=True)
    sound = [e for e in released if "broken" not in store.overridden(e, {})]
    return store.best(sound, "") or store.best(released, "")


def shown_version(e, page, declared=None):
    """The version as its author writes it: many register the same one in each release, and
    mod_hooks makes 1 of a registered 1.0. declared: what Nexus says of the file."""
    declared = declared or store.declared_version(None, e.name)
    own = declared if declared and store.vkey(declared) else e.version
    written = [e.version, page and page["version"], declared]
    return max((v.removeprefix("v") for v in written
                if v and store.vkey(v) == store.vkey(own)), key=len)


def summary(page):
    """The short text. Nexus cuts it at some 240 characters: then its whole sentences, or how the
    full one starts."""
    text = html.unescape(page["summary"] or "")
    if len(text) < CUT or text[-1] in ".!?)":
        return text
    if whole := re.match(r".*\.(?=\s|[A-Z])", text, re.S):
        return whole[0]
    return next(("".join(t for t, _ in b["runs"]) for b in blocks(page["description"] or "")
                 if b["kind"] != "h"), text)


def source_hash(page):
    """What the English text of a page is known by."""
    return hashlib.sha1(f"{page['summary']}\n{page['description']}".encode()).hexdigest()[:12]


def our_dirs(root):
    """{id: the dir of the mod in our repo of many}, by where it registers."""
    found = {}
    for path in sorted(root.glob("*/scripts/!mods_preload/*.nut")):
        for id in re.findall(r'(?:\bID\s*=|mods_registerMod\()\s*"(\w+)"', path.read_text()):
            found.setdefault(id, path.relative_to(root).parts[0])
    return found


def github_page(repo, dir):
    return f"https://github.com/{repo}" + (f"/tree/master/{dir}" if dir else "")


def repo_of(mod):
    return mod["links"].get("github", "").removeprefix("https://github.com/").split("/tree/")[0]


def russian(info, dir, en_name):
    """What we wrote of the mod; no description: there is only the English one."""
    path = dir / "ru.md"
    return {"name": info.get("name", en_name), "summary": info.get("summary"),
            "description": md_blocks(path.read_text()) if path.exists() else []}


def russian_changes(id, path, changes):
    """Of the versions translated line by line; one whose English lines are others is left out."""
    if not path.exists():
        return []
    parts = re.split(r"^# (.+)$", path.read_text(), flags=re.M)[1:]
    told = {v.strip(): re.findall(r"^- (.+)$", text, re.M)
            for v, text in zip(parts[::2], parts[1::2])}
    for v, lines in changes:
        if v in told and len(told[v]) != len(lines):
            warn(f"{id}: {len(told.pop(v))} lines of {v} in {path.name}, {len(lines)} in English")
    return [[v, told[v]] for v, _ in changes if v in told]


def game_version(spec):
    """The game's own numbers: the hooks see its 1.5.1.5 as 1.5.1-5."""
    return re.sub(r"(\d+\.\d+\.\d+)-(\d+)", r"\1.\2", spec)


def nexus_pages(wanted, refresh):
    pages = json.loads(PAGES.read_text()) if PAGES.exists() else {}
    todo = sorted(p for p in wanted if refresh or str(p) not in pages)
    for i in range(0, len(todo), 20):
        ids = ",".join(f'{{gameDomain:"battlebrothers",modId:{p}}}' for p in todo[i:i + 20])
        query = f"{{ legacyModsByDomain(ids: [{ids}]) {{ nodes {{ {FIELDS} }} }} }}"
        r = requests.post(API, json={"query": query}, timeout=60)
        r.raise_for_status()
        for node in r.json()["data"]["legacyModsByDomain"]["nodes"]:
            pages[str(node["modId"])] = node
    if todo:
        PAGES.write_text(json.dumps(pages, ensure_ascii=False, indent=1))
    return pages


def galleries(wanted, refresh):
    """{page: {"banner": URL or "", "pictures": URLs}}, asked for once."""
    kept = json.loads(GALLERIES.read_text()) if GALLERIES.exists() else {}

    def keep(page, seen):
        if seen is None:
            return warn(f"Nexus page {page}: its pictures didn't load")
        kept[str(page)] = seen
        GALLERIES.write_text(json.dumps(kept, indent=1))
    if todo := sorted(p for p in wanted if refresh or str(p) not in kept):
        try:
            gallery.fetch(todo, keep)
        except OSError as e:
            warn(f"no browser to read galleries with: {e}")
    return kept


def fetch_image(url):
    """The kept copy of a picture, None when it is gone; an empty file marks that."""
    path = IMAGES / (hashlib.sha1(url.encode()).hexdigest()[:16] + ".img")
    if not path.exists():
        IMAGES.mkdir(exist_ok=True)
        r = requests.get(url, timeout=60)
        path.write_bytes(r.content if r.ok else b"")
    return path if path.stat().st_size else None


def put_image(path, out):
    """Its (file, width, height) in out/images, None when it isn't a picture."""
    # Launchers keep a picture by its name for good.
    name = f"images/{hashlib.sha1(path.read_bytes()).hexdigest()[:16]}.jpg" \
        if path.parent == OURS else f"images/{path.stem}.jpg"
    try:
        with Image.open(path) as im:
            im = im.convert("RGBA")
    except OSError:
        return None
    im.thumbnail(PICTURE, Image.Resampling.LANCZOS)
    flat = Image.new("RGB", im.size)
    flat.paste(im, mask=im)
    flat.save(data := io.BytesIO(), "JPEG", quality=88)
    put(out / name, data.getvalue())
    return [name, *im.size]


def changelogs(latest):
    """{page: [[version, lines]]}, the newest first. latest: {page: version}, one not met yet makes
    us ask again."""
    kept = json.loads(CHANGES.read_text()) if CHANGES.exists() else {}
    todo = sorted(p for p, v in latest.items() if v not in [c[0] for c in kept.get(str(p), ())])
    for i in range(0, len(todo), 20):
        query = " ".join(f"p{p}: modFiles(modId: {p}, gameId: {GAME}) "
                         "{ version date changelogText }" for p in todo[i:i + 20])
        r = requests.post(API, json={"query": f"{{ {query} }}"}, timeout=60)
        r.raise_for_status()
        for page, files in r.json()["data"].items():
            kept[page[1:]] = by_version(files)
    if todo:
        CHANGES.write_text(json.dumps(kept, ensure_ascii=False, indent=1))
    return kept


CONVENTION = re.compile(r"(?:feat|fix|refactor|chore|docs|perf|style)(\((?:.*?)\))?!?:\s*(?=\S)")
# "(#110)", "[8a0cf48]", "(#25 1477cc1)"
COMMIT = re.compile(r"\s*[\[(](?:(?:#\d+|[0-9a-f]{7,40})[\s,]*)+[\])](?:\(http[^)]*\))?")


def release_notes(body):
    """The lines of a release on GitHub that tell its changes: the items with the headings over
    them, or the first paragraph when there are none."""
    body = re.sub(r"<!--.*?-->|!\[[^\]]*\]\([^)]*\)", "", body or "", flags=re.S)
    if m := re.search(r"^#+ *change ?log\b.*$", body, re.M | re.I):
        body = body[m.end():]
    lines, heading, paragraph = [], None, []
    for line in body.replace("\r", "").split("\n"):
        text = COMMIT.sub("", line)
        text = re.sub(r"\[([^\]]+)\]\([^)]*\)", r"\1", text)
        text = re.sub(r"\*\*|__|`", "", text).strip()
        if m := re.match(r"#+\s*(.+?):?$", text):
            heading = m[1].capitalize() if m[1].isupper() else m[1]
        elif m := re.match(r"[-*•]\s+(.+)$", text):
            lines += [f"{heading}:"] if heading else []
            text, heading = m[1], None
            if m := CONVENTION.match(text):
                text = ("Removed: " if m[1] == "(del)" else "") + text[m.end():]
            lines.append(text[0].upper() + text[1:])
        elif text and not lines:
            paragraph.append(text)
    return lines or paragraph[:1]


def github_changes(latest):
    """As changelogs(), of repos by their releases. latest: {repo: version}."""
    kept = json.loads(RELEASES.read_text()) if RELEASES.exists() else {}
    number = lambda tag: (m := re.search(r"\d+(?:\.\d+)+", tag)) and m[0]
    for repo, v in latest.items():
        if any(store.vkey(number(r[0])) == store.vkey(v) for r in kept.get(repo, ())):
            continue
        kept[repo] = [[r["tag_name"], r["body"]] for r in gh_releases(repo)
                      if not r["prerelease"] and number(r["tag_name"])]
    RELEASES.write_text(json.dumps(kept, ensure_ascii=False, indent=1))
    return {repo: [[number(tag), release_notes(body)] for tag, body in kept[repo]]
            for repo in latest}


def told_changes(blocks):
    """Changes as changelogs() gives, of a page that has them in its description only."""
    found, lines = [], None
    for b in blocks:
        text = "".join(t for t, _ in b["runs"]).strip()
        if b["kind"] == "h" and (m := re.match(r"Changelog (?:version )?(\d[\d.]*)$", text)):
            found.append([m[1], lines := []])
        elif b["kind"] == "li" and lines is not None:
            lines.append(text)
    return sorted(found, key=lambda c: store.vkey(c[0]), reverse=True)


def by_version(files):
    """Of the files of a version one may have no changes told."""
    found = {}
    for f in sorted(files, key=lambda f: -f["date"]):
        lines = [html.unescape(x).strip() for x in f["changelogText"] or ()]
        lines = [re.sub(r"^[-*•]\s*", "", x) for x in lines if x]
        found[f["version"]] = found.get(f["version"]) or lines
    return [[v, lines] for v, lines in found.items()]


# --- Files ---

def published(st):
    """{sha256: (file name as a player gets it, its release's time)} of the store's zips."""
    out, uploaded = {}, {}
    # The later ones win: a mod's own releases tell more than reposts
    for source in ("local", "discord", "nexus", "gh"):
        index, dir = next(i[1:] for i in store.INDICES if i[0] == source)
        for r in map(json.loads, (SRC / index).read_text().splitlines()):
            path = SRC / dir / r["file_name"]
            if path.exists():
                at = r.get("published") or r.get("time") or r.get("uploaded") or r["mtime"]
                at = datetime.datetime.fromisoformat(at) if isinstance(at, str) else \
                    datetime.datetime.fromtimestamp(at, datetime.UTC)
                name = store.clean_name(source, r["file_name"])
                sha = r.get("sha256") or st._sha(path)
                if source == "nexus":
                    uploaded[sha] = at
                # Old releases may come to GitHub long after
                out[sha] = name, min(at, uploaded.get(sha, at))
    return out


def iso(at):
    return at.astimezone(datetime.UTC).strftime("%Y-%m-%dT%H:%M:%SZ")


def main_id(ids, file_name):
    """The mod a zip is named by; the others come in it."""
    plain = lambda s: re.sub(r"[^a-z0-9]", "", s.lower())
    name = plain(file_name.removesuffix(".zip"))
    # The length the id goes beyond the name counts against it: legends, not legends_compat
    common = lambda id: len(os.path.commonprefix([plain(id), name]))
    return max(ids, key=lambda id: (common(id), -len(id)))


def full_sizes(mods):
    """{id: bytes of its zip with its parts}, but for the parts another mod it needs brings."""
    by_id = {m["id"]: m for m in mods}

    def reach(id, part):
        """The mods needed through parts only, or through the others."""
        found, todo = set(), [id]
        while todo:
            for r, _ in by_id[todo.pop()]["reqs"]:
                if r in by_id and by_id[r]["part"] == part and r not in found:
                    found.add(r)
                    todo.append(r)
        return found
    parts = {id: reach(id, True) for id in by_id}
    return {id: sum(by_id[i]["file"]["size"] for i in
                    {id} | parts[id] - set().union(*(parts[r] for r in reach(id, False))))
            for id in by_id}


def known_files(id, entries, page, rows, fixed):
    """{sha256: [id, version, build]} of a mod's zips and our builds of it."""
    out = {e.sha: [id, shown_version(e, page, rows.get(e.sha, {}).get("declared")), None]
           for e in entries}
    return out | {e.sha: [id, e.version, build] for e, build in fixed}


def russian_files(mods):
    """Files of the builds in Russian: the launcher tells by them which language is there."""
    return [r["file"] for m in mods for r in [m, *m["others"]]
            if r["russian"] and not r["russian"]["by"]]


def readable(e):
    """The zip to read dependencies from: scripts of a compiled one are decompiled."""
    if not store.read_all([e.path])[e.path]["compiled"]:
        return e.path
    from pack_delta import strip
    path = BUILDS.with_name("decompiled") / f"{e.sha}.zip"
    if not path.exists():
        path.parent.mkdir(parents=True, exist_ok=True)
        strip(str(e.path), str(path))
    return path


def put_file(e, out):
    link = out / "files" / f"{e.sha}.zip"
    if not (link.is_symlink() and link.readlink() == e.path):
        link.unlink(missing_ok=True)
        link.symlink_to(e.path)


def logged_names():
    """({mod id: the name it registers with}, {mod id: logs with it}, {large mod: {mod id: logs
    with both}}), by the players' logs."""
    names = collections.defaultdict(collections.Counter)
    beside = {large: collections.Counter() for large in LARGE}
    for v in json.loads((BBM / "service/prep/mods.json").read_text()).values():
        for name, id, _ in v["mh"]:
            names[id][name] += 1
        there = {id for _, id, _ in v["mh"]}
        for large in there & LARGE.keys():
            beside[large].update(there)
    return {id: c.most_common(1)[0][0] for id, c in names.items()}, \
           {id: c.total() for id, c in names.items()}, beside


def fits(told, id, beside):
    """Whether it goes with the large mods: as told, else good when enough players have both."""
    seen = {key: True for large, key in LARGE.items() if beside[large][id] >= PLAYED}
    return seen | told


def release(e, version, build, name, out, more={}):
    """A version of a mod as the launcher puts it. more: {id: spec} it needs besides declared."""
    path = readable(e)
    deps = store.overridden(e, store.read_all([path])[path])
    for id, spec in more.items():
        deps["reqs"] = {**deps["reqs"], id: store.join_specs([deps["reqs"].get(id, "*"), spec])}
    any_as_empty = lambda spec: "" if spec == "*" else spec
    put_file(e, out)
    return {
        "version": version,
        "registered": e.version if store.vkey(e.version) != store.vkey(version) else None,
        "build": build,
        "file": {"name": name, "sha256": e.sha, "size": e.path.stat().st_size},
        "broken": deps.get("broken"),
        "reqs": [[i, any_as_empty(s)] for i, s in deps["reqs"].items()],
        "conflicts": [[i, any_as_empty(s), d]
                      for i, s, d in store.conflict_specs(deps["conflicts"])]
                     + (refused_by_legends(path) if e.id == "mod_legends" else []),
        "game": [game_version(s) for s in deps["game"].split(",") if s != "*"],
        "dlc": deps["dlc"],
        "russian": None,
    }


def add_russian(mods, infos, old, out):
    """Tells of each mod what its newest version is translated by. When it isn't: puts its last
    Russian build to the others, and the versions of mods that build needs."""
    by_id = {m["id"]: m for m in mods}
    path = lambda m: out / "files" / f"{m['file']['sha256']}.zip"
    ours = ru.translates(path(by_id[TRANSLATIONS]))

    def other(e, more={}):
        return release(e, e.version, None, e.path.name, out, more)
    for m in mods:
        id = m["id"]
        if id in (TRANSLATIONS, ROSETTA):
            continue
        if ru.translates(path(m)):
            m["russian"] = {"by": [ROSETTA], "machine": False}
        elif id in ours:
            m["russian"] = {"by": [TRANSLATIONS], "machine": False}
        elif (needs := infos[id].get("russian", {})) is not False:
            if last := next((b for b in old.get(id, ()) if b[1]), None):
                e, _, machine = last
                m["others"].append(other(e, needs) | {"russian": {"by": [], "machine": machine}})
    has = lambda id, spec: any(store.match(r["version"], spec)
                               for r in [by_id[id], *by_id[id]["others"]])
    for m in mods:
        for r in m["others"][:]:
            for id, spec in r["reqs"] if r["russian"] else ():
                if id in by_id and has(id, spec):
                    continue
                fits = (b[0] for b in old.get(id, ()) if store.match(b[0].version, spec))
                if id not in by_id or not (e := next(fits, None)):
                    warn(f"{m['id']} {r['version']} in Russian: no {id} {spec}")
                    m["others"].remove(r)
                    break
                by_id[id]["others"].append(other(e))


def main(out, refresh, pages_too):
    for dir in ("images", "files"):
        (out / dir).mkdir(parents=True, exist_ok=True)
    infos = {p.parent.name: tomllib.loads(p.read_text()) for p in MODS.glob("*/mod.toml")}
    dirs = our_dirs(BBM / "mods")
    if bad := [id for id, i in infos.items() if i.get("category") not in CATEGORIES]:
        sys.exit(f"no category or an unknown one: {', '.join(bad)}")
    if bad := [id for id, i in infos.items() if "added" not in i]:
        sys.exit(f"no date added: {', '.join(bad)}")
    names, logs, beside = logged_names()
    ids = sorted(infos, key=lambda id: (CATEGORIES.index(infos[id]["category"]),
                                        infos[id].get("part", False), -logs.get(id, 0), id))
    wanted = {i["nexus"] for i in infos.values() if "nexus" in i}
    pages, shots = nexus_pages(wanted, pages_too), galleries(wanted, refresh)
    reg, st = json.loads((SRC / "registry.json").read_text()), store.Store()
    origins = published(st)
    rows = {r["sha256"]: r for r in map(json.loads, open(SRC / "nexus_zips.jsonl"))}
    fixed = builds.ours([BBM / "3rdparty", BBM / "mods"],
                        [e for e in st.entries if e.source == "local"], BUILDS)
    mods, others, known, in_russian = [], {}, {}, {}
    for id in ids:
        info = infos[id]
        page = pages.get(str(info.get("nexus")))
        found, build = releases(id, info, st.entries, rows), None
        if "file" in info:
            authors = found[0] if found else None
        else:
            plain = [e for e in found if not language(e.name)
                     and e.version not in info.get("skip", ())]
            authors = newest(plain, origins, ("discord",) if "discord" in info else ())
            in_russian[id] = sorted((e for e in found if language(e.name) == "ru"),
                                    key=lambda e: origins[e.sha][1], reverse=True)
        e = next((e for e in st.entries if e.id == id and e.name == info.get("release")), authors)
        if id in fixed:
            e, build = fixed[id][0]
            if authors and store.vkey(authors.version) > store.vkey(e.version):
                warn(f"{id}: the author has {authors.version}, our build is of {e.version}")
        if not e:
            warn(f"{id}: no release")
            continue
        en = info.get("en", {})
        own = page if not info.get("part") and not en else None
        if own and info.get("source") != source_hash(own):
            warn(f"{id}: the Russian text is of an older English one, now {source_hash(own)}")
        seen = shots.get(str(info.get("nexus")), {"banner": "", "pictures": []})
        urls = picture_urls(own, seen["pictures"]) if own else []
        banner = OURS / info["banner"] if "banner" in info else \
            own and seen["banner"] and fetch_image(seen["banner"])
        images = [(p, i) for u in urls if (p := fetch_image(u)) and (i := put_image(p, out))]
        images = images[:PICTURES]
        github = None if "discord" in info else \
            info.get("github") or reg.get(id, {}).get("github")
        name, at = origins.get(e.sha) or (e.name, datetime.datetime.fromtimestamp(
            e.path.stat().st_mtime, datetime.UTC))
        known |= known_files(id, found, page, rows, fixed.get(id, ()))
        version = e.version if build else \
            shown_version(e, page, rows.get(e.sha, {}).get("declared"))
        name_en = own["name"] if own else en.get("name") or names.get(id, id)
        mod = {
            "id": id, "name": name_en, **release(e, version, build, name, out),
            "others": [], "category": info["category"],
            "part": info.get("part", False), "added": info["added"].isoformat(),
            "updated": iso(at), "logs": logs.get(id, 0),
            "author": info.get("author") or (
                page["author"] or page["uploader"]["name"] if page else
                en.get("author") or (github.split("/")[0] if github else "")),
            "summary": summary(own) if own else en.get("summary", ""),
            "description": blocks(own["description"] or "") if own else [],
            "ru": russian(info, MODS / id, name_en),
            "images": [i for _, i in images],
            "banner": put_image(banner, out) if banner else None,
            "titled": info.get("titled", False), "fits": fits(info.get("fits", {}), id, beside),
            "instead": info.get("instead", {}), "changes": [],
            "links": {k: v for k, v in {
                "nexus": page and f"https://www.nexusmods.com/battlebrothers/mods/{page['modId']}",
                "github": github and github_page(github, github == OUR_REPO and dirs.get(id)),
                "discord": info.get("discord")}.items() if v},
        }
        known[e.sha] = [id, mod["version"], build]
        mods.append(mod)
        others |= {d[0]: names[d[0]] for d in mod["reqs"] + mod["conflicts"] if d[0] in names}
        print(f"{id} {mod['version']} ({e.source}): {len(images)} pictures")
    paged = [(m, infos[m["id"]]["nexus"]) for m in mods
             if "nexus" in infos[m["id"]] and not m["part"]]
    changes = changelogs({page: m["version"] for m, page in paged})
    repos = collections.Counter(repo_of(m) for m in mods if not m["part"])
    apart = {repo for repo, n in repos.items() if repo and n == 1 and repo != OUR_REPO}
    hub = github_changes({repo_of(m): m["version"] for m in mods
                          if not m["part"] and repo_of(m) in apart})
    pages_of = {m["id"]: page for m, page in paged}
    for m in (m for m in mods if not m["part"]):
        told = [c for c in changes.get(str(pages_of.get(m["id"])), ()) if c[1]] \
            or told_changes(m["description"])
        # Many stopped telling of their changes on Nexus
        last = max((store.vkey(v) for v, _ in told), default=())
        told = [c for c in hub.get(repo_of(m), ()) if c[1] and store.vkey(c[0]) > last] + told
        # A page may have a newer variant of the mod
        m["changes"] = [c for c in told if store.vkey(c[0]) <= store.vkey(m["version"])][:CHANGED]
        m["ru"]["changes"] = russian_changes(
            m["id"], MODS / m["id"] / "changes.ru.md", m["changes"])
    zips = {m["id"]: out / "files" / f"{m['file']['sha256']}.zip" for m in mods}
    bundled = {id: {i for i, _ in store.read_zip(zip)["ids"]} for id, zip in zips.items()}
    loncher = ru.fetch(LONCHER_ZIPS, LONCHER, refresh)
    old = ru.builds(loncher, LONCHER_ZIPS, bundled)
    for id, entries in in_russian.items():
        old[id] = [(e, True, False) for e in entries] + old.get(id, [])
        for e in entries:
            known[e.sha] = [*known[e.sha][:3], True]
    add_russian(mods, infos, old, out)
    packed = ru.packed(loncher, LONCHER_ZIPS, zips)
    for m in mods:
        has_none = infos[m["id"]].get("russian") is False
        if m["id"] in packed and not (
                has_none or any(r["russian"] for r in [m, *m["others"]])):
            m["russian_in"] = packed[m["id"]]
    urls = github_urls(st)
    for m in mods:
        repo = repo_of(m)
        for f in (r["file"] for r in [m, *m["others"]]):
            if url := urls.get(f["sha256"]) or urls.get((repo, f["size"])):
                f["url"] = url
    known |= {e.sha: [id, e.version, None] + [True] * is_ru
              for id, all in old.items() for e, is_ru, _ in all if e.sha not in known}
    for f in russian_files(mods):
        known[f["sha256"]] = [*known[f["sha256"]][:3], True]
    link_mods(mods, infos)
    listed = {m["id"] for m in mods}
    for id, size in full_sizes(mods).items():
        next(m for m in mods if m["id"] == id)["size"] = size
    translation = ru.game(loncher, LONCHER_ZIPS.with_name("game_ru"), out / "files")
    catalog = {"mods": mods, "names": {i: n for i, n in others.items() if i not in listed},
               "translation": translation}
    before = out / "catalog.json"
    # An open launcher still asks for what the catalog before mentions
    used = mentioned(catalog) | (mentioned(json.loads(before.read_text())) if before.exists()
                                 else set())
    put(out / "known.json", json.dumps(dict(sorted(known.items())), indent=0).encode())
    put(before, json.dumps(catalog, ensure_ascii=False, indent=1).encode())
    for f in [*(out / "images").iterdir(), *(out / "files").iterdir()]:
        if f"{f.parent.name}/{f.name}" not in used:
            f.unlink()


def refused_by_legends(path):
    """Conflicts of Legends' own list: it tells of these when the game starts. A version is the
    last one known not to work."""
    with zipfile.ZipFile(path) as z:
        text = store.strip_comments(z.read("mod_legends/compat_defs.nut").decode())
    found = {}
    for args in re.findall(r"HardIncompat\.add\((.*)\);", text):
        id, version, why = (*json.loads(f"[{args}]"), None, None)[:3]
        spec = f"<={version}" if version else ""
        if found.get(id, ("", "any"))[1] != "":
            found[id] = [id, spec, why]
    return list(found.values())


def mentioned(catalog):
    """The files of a catalog."""
    mods = catalog["mods"]
    return {i[0] for m in mods for i in m["images"] + [m.get("banner") or [None]]} | \
           {f"files/{r['file']['sha256']}.zip" for m in mods for r in [m, *m.get("others", ())]
            if "file" in r} | {f"files/{f['sha256']}.zip" for f in game_files(catalog)}


def game_files(catalog):
    all = catalog.get("translation", {"games": {}, "fonts": []})
    return [*all["fonts"], *(f for g in all["games"].values() for f in g.values())]


if __name__ == "__main__":
    args = [a for a in sys.argv[1:] if a not in ("--refresh", "--pages")]
    if len(args) != 1:
        sys.exit(__doc__)
    refresh = "--refresh" in sys.argv
    main(Path(args[0]), refresh, refresh or "--pages" in sys.argv)
