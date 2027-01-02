#!/usr/bin/env python3
"""Print the licenses of everything that is compiled into the program."""

import json
import pathlib
import subprocess

RUSTC = subprocess.check_output(["rustc", "-vV"], text=True)
TARGET = next(line[6:] for line in RUSTC.splitlines() if line.startswith("host: "))
NAMES = ("license", "licence", "copying", "copyright", "notice", "unlicense", "ofl", "ufl")

metadata = json.loads(
    subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version=1", f"--filter-platform={TARGET}"]
    )
)
packages = {package["id"]: package for package in metadata["packages"]}
nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}

# Leave out what is only used for building or testing.
root = metadata["resolve"]["root"]
used, todo = set(), [root]
while todo:
    current = todo.pop()
    if current in used:
        continue
    used.add(current)
    for dep in nodes[current]["deps"]:
        if any(kind["kind"] is None for kind in dep["dep_kinds"]):
            todo.append(dep["pkg"])
used.remove(root)

texts = {}
print("xmv contains the following software.\n")
for package in sorted((packages[i] for i in used), key=lambda p: (p["name"], p["version"])):
    name = f"{package['name']} {package['version']}"
    print(f"* {name}: {package['license'] or 'see below'}")
    folder = pathlib.Path(package["manifest_path"]).parent
    for path in sorted(folder.rglob("*")):
        if path.is_file() and path.name.lower().startswith(NAMES) and path.suffix != ".rs":
            text = path.read_text(errors="replace").strip()
            if text:
                texts.setdefault(text, set()).add(name)

for text, names in texts.items():
    print(f"\n{'-' * 80}\n{', '.join(sorted(names))}\n{'-' * 80}\n\n{text}")
