import datetime, os, subprocess, zipfile
import build as lc
import russian as ru
import builds, store


def test_blocks_bbcode_with_html():
    text = "First &amp; [b]bold [i]both[/i][/b].\n<br />" \
           "\n<br />[size=5][b]Install\n<br />[/b][/size]" \
           "\n<br />[list]\n[*]One [url=https://x.y]link[/url]\n[*]Two\n[/list]" \
           "\n<br />- dashed\n<br />-glued\n<br />[img]https://i.imgur.com/a.png[/img]Last"
    assert lc.blocks(text) == [
        {"kind": "p", "runs": [["First & ", ""], ["bold ", "b"], ["both", "bi"], [".", ""]]},
        {"kind": "h", "runs": [["Install", ""]]},
        {"kind": "li", "runs": [["One ", ""], ["link", " https://x.y"]]},
        {"kind": "li", "runs": [["Two", ""]]},
        {"kind": "li", "runs": [["dashed", ""]]},
        {"kind": "li", "runs": [["glued", ""]]},
        {"kind": "p", "runs": [["Last", ""]]},
    ]


def test_blocks_short_bold_line_is_heading():
    assert lc.blocks("[b]Known issues:[/b]\n[b]Note:[/b] none") == [
        {"kind": "h", "runs": [["Known issues:", ""]]},
        {"kind": "p", "runs": [["Note:", "b"], [" none", ""]]},
    ]


def test_picture_urls():
    page = {"pictureUrl": "https://staticdelivery.nexusmods.com/a.png",
            "description": "[img]https://i.imgur.com/b.png[/img] "
                           "[img]https://evil.example/c.png[/img]"
                           "[img]https://i.imgur.com/b.png[/img]"}
    assert lc.picture_urls(page) == ["https://staticdelivery.nexusmods.com/a.png",
                                     "https://i.imgur.com/b.png"]


def test_game_version():
    assert [lc.game_version(s) for s in (">=1.5.2-3", "<1.5.3")] == [">=1.5.2.3", "<1.5.3"]


def test_newest_skips_test_builds():
    releases = {"1.0": "nexus", "1.2": "gh", "1.3-beta": "gh", "1.9": "discord", "2": "local"}
    entries = [store.Entry("m", v, None, s) for v, s in releases.items()]
    assert lc.newest(entries, {}).version == "1.2"


def test_newest_skips_broken(monkeypatch):
    monkeypatch.setitem(store.REGISTRY["mods"], "m", {"==1.2": {"broken": "Eats saves"}})
    entries = [store.Entry("m", v, None, "gh") for v in ("1.0", "1.2")]
    assert [lc.newest(entries, {}).version, lc.newest(entries[1:], {}).version] == ["1.0", "1.2"]


def test_md_blocks():
    assert lc.md_blocks("""
# Head
A line
goes on, **bold** and *so [it](mod_x) is*.

- one
  goes on
- two
1. first

## Sub
Last""") == [
        {"kind": "h", "runs": [["Head", ""]]},
        {"kind": "p", "runs": [["A line goes on, ", ""], ["bold", "b"], [" and ", ""],
                               ["so ", "i"], ["it", "i mod_x"], [" is", "i"], [".", ""]]},
        {"kind": "li", "runs": [["one goes on", ""]]},
        {"kind": "li", "runs": [["two", ""]]},
        {"kind": "li", "runs": [["first", ""]]},
        {"kind": "h", "runs": [["Sub", ""]]},
        {"kind": "p", "runs": [["Last", ""]]},
    ]


def test_shown_version():
    def shown(version, name, page, declared=None):
        return lc.shown_version(store.Entry("m", version, None, "gh", name=name), page, declared)
    assert [shown("1", "m.zip", {"version": "1.0"}), shown("1", "m-1.0.zip", None),
            shown("1.2", "m-1.2.zip", {"version": "1.3"}), shown("2", "m.zip", None),
            shown("1.0.0", "m.zip", {"version": "1"})] == ["1.0", "1.0", "1.2", "2", "1.0.0"]
    # Many register the same version in each release
    assert [shown("4", "m_4.0.7.zip", {"version": "4.0.7"}),
            shown("16.0", "m.zip", None, "4.32")] == ["4.0.7", "4.32"]


def entry(version, source, name, sha=None):
    return store.Entry("m", version, None, source, None, sha or name, {"m": version}, name=name)


def test_releases_of_its_page():
    rows = {"a": {"nexus_mod": 7}, "b": {"nexus_mod": 8}}
    entries = [entry("1", "nexus", "m-1.zip", "a"), entry("5", "nexus", "repack-5.zip", "b"),
               entry("2", "gh", "m-2.zip"), entry("3", "gh", "pack-3.zip")]
    entries[3].provides["pack"] = "3"
    found = lambda info: [e.name for e in lc.releases("m", info, entries, rows)]
    assert [found({"nexus": 7}), found({})] == [
        ["m-1.zip", "m-2.zip"], ["m-1.zip", "repack-5.zip", "m-2.zip"]]


def test_releases_of_a_file():
    # The first two are of a mod that registers nothing, the third is known to the store
    files = {"a": ("tnf_x-7-1-1-1566748354.zip", 10, []), "b": ("tnf_x-7-1-1555255554.zip", 5, []),
             "c": ("tnf_x-7-1-2-1666748354.zip", 20, []), "d": ("tnf_y-7-3-1666748355.zip", 30, []),
             "e": ("tnf_x-8-9-1666748356.zip", 40, [])}
    rows = {sha: {"nexus_mod": int(name.split("-")[1]), "file_name": name, "uploaded": at,
                  "mods": mods, "declared": "1.1"} for sha, (name, at, mods) in files.items()}
    known = entry("1.0", "nexus", files["c"][0], "c")
    found = lc.releases("m", {"nexus": 7, "file": "tnfx"}, [known], rows)
    assert [(e.id, e.sha, e.version, e.source) for e in found] == [
        ("m", "c", "1.0", "nexus"), ("m", "a", "1.1", "nexus"), ("m", "b", "1.1", "nexus")]


def test_newest_of_equal_versions():
    entries = [entry("4", "gh", f"m_4.0.{n}.zip", str(n)) for n in (5, 7, 6)]
    origins = {str(n): (None, datetime.datetime(2026, 1, n)) for n in (5, 6, 7)}
    assert lc.newest(entries, origins).name == "m_4.0.7.zip"


def test_newest_from_discord():
    entries = [entry("1", "discord", "m_1.zip")]
    assert [lc.newest(entries, {}), lc.newest(entries, {}, ("discord",)).name] == [None, "m_1.zip"]


def fixes_repo(path, tags):
    """A repo of mod_x 1.2 with a commit and its tag per each of tags."""
    git = lambda *a: subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@t", *a],
                                    cwd=path, check=True, capture_output=True)
    (path / "scripts/!mods_preload").mkdir(parents=True)
    (path / "Makefile").write_text("SOURCES = brushes scripts\n")
    (path / ".gitignore").write_text("brushes/\n")
    (path / "brushes").mkdir()
    (path / "brushes/x.brush").write_text("packed")
    (path / "tale.nut").write_text("not of the mod")
    git("init")
    for tag in tags:
        (path / "scripts/!mods_preload/x.nut").write_text(
            f'::Hooks.register("mod_x", "1.2", "X").require("mod_n >= {tag[-1]}");')
        git("add", ".")
        git("commit", "-m", tag)
        git("tag", tag)


def test_our_builds(tmp_path):
    fixes_repo(tmp_path / "repos/x", ["1.2-hackflow-fix-9", "1.2-hackflow-fix-10", "1.2"])
    local = [store.Entry("mod_x", "1.1", None, "local", name="mod_x_1.1-hackflow-fix-11.zip"),
             store.Entry("mod_y", "3", None, "local", name="mod_y_3.0-hackflow-fix-2.zip"),
             store.Entry("mod_z", "1", None, "local", name="mod_z_1_FIXED.zip")]
    ours = builds.ours([tmp_path / "repos"], local, tmp_path / "out")
    assert {id: [(e.version, build, e.name) for e, build in found]
            for id, found in ours.items()} == {
        "mod_x": [("1.2", 10, "x_1.2-hackflow-fix-10.zip"),
                  ("1.2", 9, "x_1.2-hackflow-fix-9.zip"),
                  ("1.1", 11, "mod_x_1.1-hackflow-fix-11.zip")],
        "mod_y": [("3.0", 2, "mod_y_3.0-hackflow-fix-2.zip")]}
    assert ours["mod_x"][0][0].reqs == {"mod_n": ">=0", "mod_modern_hooks": "*"}
    files = [n for n in zipfile.ZipFile(ours["mod_x"][0][0].path).namelist() if n[-1] != "/"]
    assert files == ["scripts/!mods_preload/x.nut", "brushes/x.brush"]


def test_put_keeps_unchanged(tmp_path):
    path = tmp_path / "x.json"
    lc.put(path, b"one")
    os.utime(path, (1, 1))
    lc.put(path, b"one")
    kept = path.stat().st_mtime
    lc.put(path, b"two")
    assert (kept, path.read_bytes(), os.listdir(tmp_path)) == (1, b"two", ["x.json"])


def test_sizes_with_parts():
    # The assets come with Legends, so they don't weigh in the mod that needs both
    mods = [{"id": id, "part": part, "file": {"size": size}, "reqs": [[r, ""] for r in reqs]}
            for id, part, size, reqs in (("legends", False, 10, ["assets", "hooks"]),
                                         ("assets", True, 500, ["sounds"]),
                                         ("sounds", True, 7, []), ("hooks", False, 1, []),
                                         ("addon", False, 3, ["legends", "assets"]),
                                         ("alone", False, 2, ["sounds", "absent"]))]
    assert lc.full_sizes(mods) == {"legends": 517, "assets": 507, "sounds": 7, "hooks": 1,
                                   "addon": 3, "alone": 9}


def test_main_mod_of_a_zip():
    legends = ["mod_hooks", "mod_legends_compat_check", "mod_legends"]
    assert [lc.main_id(legends, "mod_legends-19.4.22.zip"),
            lc.main_id(["mod_career_stats", "mod_legacy"], "mod_Legacy_2_5.zip"),
            lc.main_id(["mod_LuftVampiresOrigin"], "mod_zzz_RedCourtV3.8.4.zip")] == [
        "mod_legends", "mod_legacy", "mod_LuftVampiresOrigin"]


def test_russian_name_is_english_unless_given(tmp_path):
    assert [lc.russian(info, tmp_path, "Swifter") for info in ({}, {"name": "Быстрее"})] == [
        {"name": "Swifter", "summary": None, "description": []},
        {"name": "Быстрее", "summary": None, "description": []}]


def test_summary_cut_by_nexus():
    whole, cut = "It adds things. ", "word " * 45 + "wor"
    text = "[b]Main:[/b]\n- Adds words"
    page = lambda summary: {"summary": summary, "description": text}
    assert [lc.summary(page(s)) for s in (
        "No dot", whole + cut + ".", whole + cut, "Ends here.Then " + cut, "Tired? " + cut)] == [
        "No dot", whole + cut + ".", "It adds things.", "Ends here.", "Adds words"]


def test_changes_by_version():
    files = [{"version": "1.0", "date": 1, "changelogText": None},
             {"version": "1.1", "date": 3, "changelogText": []},
             {"version": "1.1", "date": 2, "changelogText": ["- one &amp; two", "", "Fixes:"]}]
    assert lc.by_version(files) == [["1.1", ["one & two", "Fixes:"]], ["1.0", []]]


def test_changes_told_in_description():
    text = """[b]What it does[/b]
        [list][*]All[/list][b]Changelog versions 1.3.4 & 1.3.5[/b]
        [list][*]Older[/list][b]Changelog version 1.4.0[/b]
        [list][*]First[/list][b]Changelog 1.6.1[/b]
        [b]Icons[/b]
        [list][*]New [b]one[/b][*]Fixed[/list]"""
    assert lc.told_changes(lc.blocks(text)) == \
        [["1.6.1", ["New one", "Fixed"]], ["1.4.0", ["First"]]]


def test_russian_files():
    def release(name, russian):
        return {"file": {"name": name}, "russian": russian}

    mods = [{**release("en", None), "others": [release("ru", {"by": []})]},
            {**release("by", {"by": ["translation"]}), "others": []}]
    assert [f["name"] for f in lc.russian_files(mods)] == ["ru"]


def test_release_notes():
    body = """Requires MSU.\r
## FEATURES\r
- feat: add **OnShow** callbacks [8a0cf48c9965c77ebb7287bcbd273002ea26bd57]
   - Pass `showArrow:false` to [hide](http://x) it.
## EMPTY
## Fixes:
- fix(vanilla): weak ref (#110)
- feat(del)!: old fix (#25 1477cc1)
"""
    assert lc.release_notes(body) == [
        "Features:", "Add OnShow callbacks", "Pass showArrow:false to hide it.",
        "Fixes:", "Weak ref", "Removed: old fix"]
    assert lc.release_notes("Install it.\n- by hand\n## Changelog:\n- New") == ["New"]
    assert lc.release_notes("A hotfix (#5).\n\nThanks") == ["A hotfix."]
    assert lc.release_notes(None) == []


def test_languages_of_files():
    names = ["mod_x-1-6-1-ru 1326 1.6.1 2026-12-24T22-27Z Ks0c.zip", "mod_x-1-6-1 1326 1.6.1 Q.zip",
             "mod_x-1-6-1-zh-Hans 1326 1.6.1 2026-12-24T22-27Z IofqJ.zip"]
    assert [lc.language(n) for n in names] == ["ru", None, "zh-Hans"]


def test_changes_in_russian(tmp_path, capsys):
    (path := tmp_path / "changes.ru.md").write_text("# 1.1\n- раз\n- два\n\n# 1.0\n- три\n")
    changes = [["1.2", ["new"]], ["1.1", ["one", "two"]], ["1.0", ["three", "four"]]]
    assert lc.russian_changes("mod_a", path, changes) == [["1.1", ["раз", "два"]]]
    assert capsys.readouterr().err == \
        "WARNING mod_a: 1 lines of 1.0 in changes.ru.md, 2 in English\n"
    assert lc.russian_changes("mod_a", tmp_path / "none", changes) == []


def test_refused_by_legends(tmp_path):
    with zipfile.ZipFile(tmp_path / "x.zip", "w") as z:
        z.writestr("mod_legends/compat_defs.nut", """
            ::Legends.Compat.HardIncompat.add("mod_a", "2.6"); // By someone
            ::Legends.Compat.HardIncompat.add("mod_b", null, "Use ours (new) instead");
            //::Legends.Compat.HardIncompat.add("mod_c");
            ::Legends.Compat.HardIncompat.add("mod_a");
            ::Legends.Compat.HardIncompat.add("mod_b", "1.0");
            ::Legends.Compat.SoftIncompat.add("mod_d", "3.4");
        """)
    assert lc.refused_by_legends(tmp_path / "x.zip") == [
        ["mod_a", "", None], ["mod_b", "", "Use ours (new) instead"]]


def make_zip(path, id, version, text="", reqs=""):
    with zipfile.ZipFile(path, "w") as z:
        z.writestr("scripts/!mods_preload/x.nut",
                   f'::Hooks.register("{id}", "{version}", "X").require("{reqs}");')
        z.writestr("x/ru.nut", text)


def test_translated_by_rosetta(tmp_path):
    make_zip(tmp_path / "own.zip", "mod_a", "1", """
        local rosetta = { mod = {id = def.ID, version = def.Version}, lang = "ru" }""")
    make_zip(tmp_path / "pack.zip", "mod_t", "1", """
        local rosetta = { mod = {id = "mod_b", version = 6}
            lang = "ru" }""")
    make_zip(tmp_path / "ja.zip", "mod_c", "1", """
        local rosetta = { mod = {id = def.ID, version = def.Version}, lang = "ja" }""")
    assert [ru.translates(tmp_path / f"{n}.zip") for n in ("own", "pack", "ja")] == [
        {"def.ID"}, {"mod_b"}, set()]


def test_russian_builds_and_what_they_need(tmp_path):
    words = "// десять слов " + "слово " * 10
    zips = {"big-1": ("mod_big", "1", words, "mod_art >= 1"), "art-1": ("mod_art", "1", "", ""),
            "big-0": ("mod_big", "0.9", words, ""), "odd-1": ("mod_odd", "1", words, "mod_no > 1"),
            "same-1": ("mod_same", "1", "", "")}
    for name, args in zips.items():
        make_zip(tmp_path / f"{name}.zip", *args)
    settings = {"Mods2": [{"Versions": [
        {"VersionName": f"v.{name[-1]} *МАШИННЫЙ ПЕРЕВОД*",
         "Files": [{"Url": f"http://x/{name}.zip"}]}
        for name in zips]}]}
    ids = "mod_big", "mod_art", "mod_odd", "mod_same", lc.TRANSLATIONS, "mod_modern_hooks"
    old = ru.builds(settings, tmp_path, {id: {id} for id in ids})
    assert {id: [(e.version, is_ru, machine) for e, is_ru, machine in all]
            for id, all in old.items()} == {
        "mod_big": [("1", True, True), ("0.9", True, True)], "mod_art": [("1", False, True)],
        "mod_odd": [("1", True, True)], "mod_same": [("1", False, True)]}
    (tmp_path / "out/files").mkdir(parents=True)
    make_zip(tmp_path / "out/files/new.zip", "mod_x", "2")
    mods = [{"id": id, "version": "2", "russian": None, "others": [], "file": {"sha256": "new"}}
            for id in ids]
    lc.add_russian(mods, {id: {"russian": {"mod_art": "<2"}} for id in ids}, old, tmp_path / "out")
    assert {m["id"]: [(r["version"], r["reqs"], r["russian"]) for r in m["others"]]
            for m in mods if m["others"]} == {
        "mod_big": [("1", [["mod_art", ">=1,<2"], ["mod_modern_hooks", ""]],
                     {"by": [], "machine": True})],
        "mod_art": [("1", [["mod_modern_hooks", ""]], None)]}


def test_russian_of_a_pack_apart(tmp_path):
    words = "// десять слов " + "слово " * 10
    preload = "scripts/!mods_preload/{}.nut".format
    register = '::Hooks.register("{}", "{}", "X");'.format
    for name, version, more in ("pack-1", "1", words), ("pack-2", "1.1", words), ("none", "3", ""):
        with zipfile.ZipFile(tmp_path / f"{name}.zip", "w") as z:
            for id in "mod_a", "mod_b":
                z.writestr(preload(id), register(id, version))
            z.writestr("texts.nut", more)
            z.writestr("ui/a/old.js", "")
            z.writestr("b/code.nut", "")
    for id, file in ("mod_a", "texts.nut"), ("mod_b", "b/code.nut"):
        with zipfile.ZipFile(tmp_path / f"{id}.zip", "w") as z:
            z.writestr(preload(id), register(id, "2"))
            z.writestr(file, "")
    settings = {"Mods2": [{"Versions": [
        {"VersionName": "v.1", "Files": [{"Url": f"http://x/{name}.zip"}]}
        for name in ("pack-1", "pack-2", "none", "mod_a")]}]}
    zips = {id: tmp_path / f"{id}.zip" for id in ("mod_a", "mod_b")}
    made = lambda: ru.apart(settings, tmp_path, zips, tmp_path / "apart")
    told = lambda: {id: [(e.version, is_ru, machine, e.sha, zipfile.ZipFile(e.path).namelist())
                         for e, is_ru, machine in all] for id, all in made().items()}
    names = [preload("mod_a"), "texts.nut", "ui/a/old.js"]
    sha = store.sha256(tmp_path / "apart/mod_a-1.1-russian.zip") if made() else None
    assert told() == {"mod_a": [("1.1", True, False, sha, names)]}


def test_our_dirs(tmp_path):
    for path, text in [("AC/scripts/!mods_preload/mod_AC.nut", 'mods_registerMod("mod_AC", 2.2);'),
                       ("few/scripts/!mods_preload/z_few.nut", '{\n    ID = "mod_few"\n}'),
                       ("few/tales/probe/scripts/!mods_preload/p.nut", 'ID = "mod_probe"')]:
        (tmp_path / path).parent.mkdir(parents=True)
        (tmp_path / path).write_text(text)
    assert lc.our_dirs(tmp_path) == {"mod_AC": "AC", "mod_few": "few"}


def test_fits_by_logs():
    beside = {"mod_reforged": {"a": 5, "b": 4}, "mod_legends": {"a": 9, "b": 0}}
    assert lc.fits({}, "a", beside) == {"reforged": True, "legends": True}
    assert lc.fits({"add": True, "legends": False}, "a", beside) == \
        {"add": True, "reforged": True, "legends": False}
    assert lc.fits({}, "b", beside) == {}


def test_link_mods():
    page = "https://www.nexusmods.com/battlebrothers/mods/"
    infos = {"a": {"nexus": 1}, "b": {"nexus": 2}, "c": {"nexus": 3}, "d": {"nexus": 3}}
    text = f"[own]({page}1) **[two]({page}2?tab=files)** [many]({page}3) [other]({page}9) [b](b)"
    mod = {"id": "a", "description": lc.md_blocks(text), "ru": {"description": []}}
    lc.link_mods([mod, *({"id": i, "description": [], "ru": {"description": []}} for i in "bcd")],
                 infos)
    assert mod["description"][0]["runs"] == [
        ["own", ""], [" ", ""], ["two", "b b"], [" ", ""], ["many", f" {page}3"], [" ", ""],
        ["other", f" {page}9"], [" ", ""], ["b", " b"]]
