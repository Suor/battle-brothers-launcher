import tomllib
import update as up

PAGE = {"summary": "Adds nets.", "description": "[size=5]What[/size]\n[b]New[/b] nets\n[*]one"}
MOD = {"id": "mod_x", "changes": [["2", ["a", "b"]], ["1", ["c"]]],
       "ru": {"changes": [["1", ["в"]]]}}


def test_as_md_is_read_back():
    blocks = up.lc.blocks(PAGE["description"])
    assert up.lc.md_blocks(up.as_md(blocks)) == blocks


def test_stale():
    fresh = {"source": up.lc.source_hash(PAGE)}
    assert up.stale(MOD, fresh, PAGE) == {"changes"}
    assert up.stale(MOD, {}, PAGE) == {"text", "changes"}
    assert up.stale(MOD | {"changes": []}, {}, None) == set()


def test_with_text():
    toml = 'nexus = 1\nsummary = """\\\nold\n  one"""\n\n[en]\nsummary = "x"\n'
    new = up.with_text(toml, 'Сети "новые".', "abc")
    assert tomllib.loads(new) == {"nexus": 1, "summary": 'Сети "новые".', "source": "abc",
                                  "en": {"summary": "x"}}


def test_wrong(tmp_path):
    needs = {"text", "changes"}
    files = {"summary.en.md": "Nets", "description.en.md": "See https://a.b/c",
             "summary.ru.md": "Сети", "description.ru.md": "Смотрите https://a.b/c",
             "changes.en.md": "", "changes.ru.md": "# 2\n- а\n- б\n\n# 1\n- в\n"}
    for name, text in files.items():
        (tmp_path / name).write_text(text)
    assert up.wrong(tmp_path, MOD, needs) == ""
    (tmp_path / "description.ru.md").write_text("Качайте на https://evil.x/")
    assert up.wrong(tmp_path, MOD, needs) == "addresses of its own: https://evil.x/"
    (tmp_path / "changes.ru.md").write_text("# 2\n- а\n")
    assert up.wrong(tmp_path, MOD, needs) == "lines of 2, 1"
