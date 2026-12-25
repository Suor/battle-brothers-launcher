"""The cases of versions.json on the bbtales side, src/versions.rs runs them on ours."""
import json, sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1] / "bbtales"))
import store  # noqa: E402

CASES = json.loads((HERE / "versions.json").read_text())


def fits(version, spec):
    try:
        return store.match(version, spec)
    except store.SpecError:
        return None


def test_order():
    keys = [[store.vkey(v) for v in same] for same in CASES["order"]]
    assert all(k == same[0] for same in keys for k in same)
    first = [same[0] for same in keys]
    assert all(a < b for a, b in zip(first, first[1:]))


def test_matches():
    assert [[v, s, fits(v, s)] for v, s, _ in CASES["matches"]] == CASES["matches"]
