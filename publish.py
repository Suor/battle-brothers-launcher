"""Give builds to the launchers, they take them themselves.

publish.py SYSTEM FILE: the launcher's own.
publish.py engine SYSTEM DIR VERSION: modern-bb-engine packed by its bb-package, for the
    developer's mode.
"""
import gzip, hashlib, io, json, os, sys, zipfile
from pathlib import Path

HOME = Path(__file__).resolve().parent / "catalog" / "launcher"


def put(path, data):
    """Never seen half-written by those who download."""
    tmp = path.with_name(path.name + ".tmp")
    tmp.write_bytes(data)
    os.replace(tmp, path)


def file(home, name, data):
    put(home / name, data)
    return {"name": name, "sha256": hashlib.sha256(data).hexdigest(), "size": len(data),
            "url": f"launcher/{name}"}


def tell(home, name, build):
    builds = home / "builds.json"
    known = json.loads(builds.read_text()) if builds.exists() else {}
    known[name] = build
    put(builds, json.dumps(known, indent=1).encode())


def publish_engine(system, dir, version, home=HOME):
    home.mkdir(parents=True, exist_ok=True)
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        for path in sorted(p for p in dir.rglob("*") if p.is_file()):
            z.write(path, path.relative_to(dir))
    name = f"engine-{system}"
    tell(home, name, file(home, f"{name}.zip", out.getvalue()) | {"version": version})


def publish(system, program, home=HOME):
    home.mkdir(parents=True, exist_ok=True)
    data = program.read_bytes()
    packed = file(home, f"{program.name}.gz", gzip.compress(data, mtime=0))
    # Launchers of before take the plain one
    tell(home, system, file(home, program.name, data) | {"packed": packed})


if __name__ == "__main__":
    if sys.argv[1] == "engine":
        publish_engine(sys.argv[2], Path(sys.argv[3]), sys.argv[4])
    else:
        publish(sys.argv[1], Path(sys.argv[2]))
