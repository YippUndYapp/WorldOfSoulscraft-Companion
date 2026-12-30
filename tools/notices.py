"""Schreibt THIRD_PARTY_NOTICES.txt: Lizenztexte aller Bibliotheken und Schriften, die in der Exe stecken."""
import json, pathlib, re, subprocess

ROOT = pathlib.Path(__file__).resolve().parent.parent
TARGET = "x86_64-pc-windows-msvc"


def cargo(*args):
    return subprocess.run(["cargo", *args, "--locked"], cwd=ROOT, check=True, capture_output=True, encoding="utf-8").stdout


used = set(re.findall(r"^(\S+) v(\S+)", cargo("tree", "-e", "normal", "--target", TARGET, "--prefix", "none"), re.M))
packages = json.loads(cargo("metadata", "--format-version", "1", "--filter-platform", TARGET))["packages"]
texts, missing = {}, []
for p in sorted(packages, key=lambda p: p["name"]):
    if not p["source"] or (p["name"], p["version"]) not in used:
        continue
    name = f'{p["name"]} {p["version"]} ({p["license"]})'
    folder = pathlib.Path(p["manifest_path"]).parent
    files = [f for f in folder.iterdir() if f.is_file() and re.match(r"(?i)licen[sc]e|copying|copyright|notice|unlicense", f.name)]
    files += [f for f in folder.glob("fonts/*.txt")]
    if not files:
        missing.append(f'{name} - {p["repository"]}')
    for f in sorted(files):
        texts.setdefault(f.read_text("utf-8", "replace").replace("\r\n", "\n").strip(), []).append(name)

out = ["World of Soulscraft Companion contains the following third-party software.\n"]
if missing:
    out.append("Packages that ship no license text of their own (license in brackets, standard text):\n" + "\n".join(missing) + "\n")
for text, names in texts.items():
    out.append("=" * 78 + "\n" + "\n".join(dict.fromkeys(names)) + "\n" + "=" * 78 + "\n" + text + "\n")
(ROOT / "THIRD_PARTY_NOTICES.txt").write_text("\n".join(out), "utf-8", newline="\n")
print(f"{len(used)} Pakete, {len(texts)} Texte, ohne eigenen Text: {len(missing)}")
print("\n".join(missing))
