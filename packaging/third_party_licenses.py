#!/usr/bin/env python3
import argparse
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
APP = "adminer-instrument"
TARGETS = ["x86_64-unknown-linux-musl", "aarch64-unknown-linux-musl", "aarch64-apple-darwin", "x86_64-pc-windows-msvc"]
LICENSE_FILE = re.compile(r"^((un)?licen[cs]e|copying|copyright|notice)([-_.].*)?$", re.I)
NOT_A_TEXT = {".rs", ".toml", ".json", ".js", ".ts", ".py", ".sh", ".html"}
BUILD_TOOLS_IN_THE_PAGE = ["tailwindcss", "vite"]
MIT = """\
Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE."""
PUBLIC_DOMAIN = "The authors of SQLite have dedicated its code to the public domain: https://sqlite.org/copyright.html"


def output(*command, cwd=ROOT):
    return subprocess.run(command, cwd=cwd, check=True, stdout=subprocess.PIPE, text=True).stdout


def rust_packages():
    found = {}
    for target in TARGETS:
        data = json.loads(output("cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", target))
        packages = {package["id"]: package for package in data["packages"]}
        nodes = {node["id"]: node["deps"] for node in data["resolve"]["nodes"]}
        waiting, seen = [id for id, package in packages.items() if package["name"] == APP], set()
        while waiting:
            id = waiting.pop()
            if id not in seen:
                seen.add(id)
                waiting += [dep["pkg"] for dep in nodes[id] if any(kind["kind"] is None for kind in dep["dep_kinds"])]
        found |= {id: packages[id] for id in seen if packages[id]["source"]}
    for package in found.values():
        name, version = package["name"], package["version"]
        yield (name, version, package["license"] or "", f"https://crates.io/crates/{name}/{version}",
               Path(package["manifest_path"]).parent, package["authors"])


def script_packages():
    ui = ROOT / "ui"
    listed = json.loads(output("corepack", "pnpm", "licenses", "list", "--prod", "--json", cwd=ui))
    folders = {Path(path) for packages in listed.values() for package in packages for path in package["paths"]}
    folders |= {(ui / "node_modules" / name).resolve() for name in BUILD_TOOLS_IN_THE_PAGE}
    for folder in folders:
        package = json.loads((folder / "package.json").read_text())
        name, version = package["name"], package["version"]
        author = package.get("author") or name
        author = author if isinstance(author, str) else author.get("name", name)
        yield name, version, package["license"], f"https://www.npmjs.com/package/{name}/v/{version}", folder, [author]


def license_texts(name, license, folder, authors):
    files = [path for path in sorted(folder.rglob("*")) if path.is_file() and LICENSE_FILE.match(path.name)
             and path.suffix.lower() not in NOT_A_TEXT and "node_modules" not in path.relative_to(folder).parts]
    texts = [path.read_text(errors="replace").replace("\r\n", "\n").strip() for path in files]
    if any(texts):
        return [text for text in texts if text]
    if "Apache-2.0" in license:
        return [(ROOT / "LICENSE").read_text().strip()]
    if "MIT" in license:
        people = ", ".join(re.sub(r"\s*[<(].*", "", author) for author in authors) or f"The {name} authors"
        return [f"MIT License\n\nCopyright (c) {people}\n\n{MIT}"]
    sys.exit(f"{name} has no licence text")


def main():
    parser = argparse.ArgumentParser(description="Write the licences of everything inside the released files")
    parser.add_argument("file", type=Path)
    target = parser.parse_args().file

    index, used_by = [], {}

    def add(name, version, license, source, texts):
        title = f"{name} {version}".strip()
        index.append((title.lower(), f"{title}  |  {license}  |  {source}"))
        for text in texts:
            users = used_by.setdefault(" ".join(text.split()), (text, []))[1]
            if title not in users:
                users.append(title)

    for packages in (rust_packages(), script_packages()):
        for name, version, license, source, folder, authors in packages:
            add(name, version, license, source, license_texts(name, license, folder, authors))
    add("Rust standard library", "", "MIT OR Apache-2.0", "https://github.com/rust-lang/rust",
        [f"Copyright (c) The Rust Project Contributors\n\n{MIT}"])
    add("musl (Linux files)", "", "MIT", "https://musl.libc.org/", [f"Copyright (c) 2005-2020 Rich Felker, et al.\n\n{MIT}"])
    add("SQLite", "", "public domain", "https://sqlite.org/", [PUBLIC_DOMAIN])

    line = "=" * 78
    parts = ["Adminer Instrument includes the work of others. Each part keeps its own licence.\n"
             "This list covers the files for every system. The source code of each part is at its link.",
             "\n".join(entry for _, entry in sorted(index))]
    for text, users in sorted(used_by.values(), key=lambda item: sorted(item[1])[0].lower()):
        parts.append(f"{line}\nUsed by: {', '.join(sorted(users, key=str.lower))}\n{line}\n\n{text}")
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text("\n\n".join(parts) + "\n", newline="\n")
    print(f"{target}: {len(index)} parts, {len(used_by)} licence texts, {target.stat().st_size:,} bytes")


if __name__ == "__main__":
    main()
