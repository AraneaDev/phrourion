"""Package the two native commands, then exercise the extracted release."""

import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


def output(*args):
    return subprocess.check_output(args, text=True, timeout=60).strip()


def smoke_test(folder, version, suffix):
    phro = folder / ("phro" + suffix)
    phrourion = folder / ("phrourion" + suffix)
    for binary in (phro, phrourion):
        if output(binary, "--version").split()[-1] != version:
            raise RuntimeError(f"Unexpected version in {binary}")
        output(binary, "--help")

    config = folder.parent / "repos.toml"
    projects = folder.parent / "sample projects"
    repo = projects / "checkout"
    repo.mkdir(parents=True)
    output("git", "init", "-q", "-b", "main", repo)
    output("git", "-C", repo, "-c", "user.name=Test", "-c",
           "user.email=test@example.org", "commit", "--allow-empty", "-qm", "base")
    (repo / "untracked.txt").write_text("sample", encoding="utf-8")
    output(phro, "--config", config, "discover", projects, "--add")
    states = json.loads(output(phrourion, "--config", config, "status"))
    if len(states) != 1 or states[0]["repo"]["name"] != "checkout":
        raise RuntimeError(f"Discovery failed: {states}")
    local = states[0]["local"]["data"]
    if local["branch"] != "main" or local["untracked"] != 1:
        raise RuntimeError(f"Unexpected checkout state: {local}")
    print(f"Verified both commands and local status for {version}")


def main(target):
    host = output("rustc", "-vV").split("host: ")[1].splitlines()[0]
    if target != host:
        raise RuntimeError(f"Native runner required for {target}, got {host}")
    meta = json.loads(output("cargo", "metadata", "--locked", "--no-deps",
                             "--format-version", "1"))
    version = meta["packages"][0]["version"]
    build = Path(meta["target_directory"])
    dest = build / "downloads"
    dest.mkdir(exist_ok=True)
    name = f"phrourion-{version}-{host}"
    suffix = ".exe" if sys.platform == "win32" else ""
    with tempfile.TemporaryDirectory() as work:
        folder = Path(work) / name
        folder.mkdir()
        for command in ("phro", "phrourion"):
            shutil.copy2(build / "release" / (command + suffix), folder)
        for doc in ("LICENSE", "README.md"):
            shutil.copy2(doc, folder)
        archive = Path(shutil.make_archive(str(dest / name), "zip" if suffix else "gztar",
                                           root_dir=work, base_dir=name))
    with tempfile.TemporaryDirectory() as fresh:
        shutil.unpack_archive(archive, fresh)
        smoke_test(Path(fresh) / name, version, suffix)
    digest = hashlib.sha256(archive.read_bytes()).hexdigest()
    archive.with_name(archive.name + ".sha256").write_text(
        f"{digest}  {archive.name}\n", encoding="ascii", newline="\n"
    )


if __name__ == "__main__":
    main(sys.argv[1])
