"""Our fixed builds of others' mods: tags `<version>-hackflow-fix-<N>` of the repos in 3rdparty/ and
mods/, zipped as their Makefiles do, and zips named so in the store."""
import os, re, subprocess, zipfile
from pathlib import Path
import store

FIX = re.compile(r"(\d[\w.+-]*?)-hackflow-fix-(\d+)")


def git(repo, *args):
    return subprocess.run(["git", "-C", repo, *args], check=True, capture_output=True,
                          text=True).stdout


def tagged(repo):
    """[(version, build, tag)] of a repo."""
    return [(m[1], int(m[2]), tag) for tag in git(repo, "tag").split()
            if (m := FIX.fullmatch(tag.removeprefix("v")))]


def zip_tag(repo, tag, out):
    """The tag's zip in out, built once: a tag doesn't move."""
    path = out / f"{repo.name}_{tag.removeprefix('v')}.zip"
    if not path.exists():
        out.mkdir(parents=True, exist_ok=True)
        makefile = git(repo, "show", f"{tag}:Makefile")
        sources = re.search(r"^SOURCES\s*=\s*(.*)", makefile, re.M)[1].split()
        tracked = [s for s in sources if git(repo, "ls-tree", tag, s)]
        # Packed brushes aren't in git: those of the working copy are the nearest to the tag's
        made = git(repo, "ls-files", "-z", "--others", "--ignored", "--exclude-standard", "--",
                   *sources).split("\0")[:-1]
        if lost := [s for s in sources if s not in tracked and not (repo / s).exists()]:
            raise FileNotFoundError(f"{repo}: {tag} needs {', '.join(lost)}, build it there")
        tmp = path.with_suffix(".tmp")
        git(repo, "archive", "--format=zip", f"--output={tmp}", tag, *tracked)
        with zipfile.ZipFile(tmp, "a", zipfile.ZIP_DEFLATED) as z:
            for name in made:
                z.write(repo / name, name)
        released = int(git(repo, "log", "-1", "--format=%ct", tag))
        os.utime(tmp, (released, released))
        tmp.replace(path)
    return path


def ours(roots, local, out):
    """{mod id: [(entry, build)]}, the newest version's latest build first; local: store entries."""
    found = []
    for repo in sorted(p.parent for root in roots for p in Path(root).glob("*/.git")):
        for version, build, tag in tagged(repo):
            path = zip_tag(repo, tag, out)
            for id, _ in store.read_zip(path)["ids"]:
                found.append((store.zip_entry(id, path), version, build))
    found += [(e, m[1], int(m[2])) for e in local if (m := FIX.search(e.name))]
    out = {}
    order = lambda f: (store.vkey(f[1]), f[2])
    for entry, version, build in sorted(found, key=order, reverse=True):
        entry.version = version
        out.setdefault(entry.id, []).append((entry, build))
    return out
