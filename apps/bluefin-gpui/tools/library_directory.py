"""Reproduce the offline US public library name index from IMLS FY 2024.

Run python3 tools/library_directory.py /path/to/pls_fy2024_csv.zip.
The survey is a directory, never evidence of a digital subscription.
To review new Palace matches, pass a local directory of consecutive production
OPDS registry pages as the second argument (0.json, 1.json, ...). Start at
https://registry.thepalaceproject.org/libraries/crawlable?availability=production
and follow rel=next. Only matched public system IDs enter the offline index.
"""
import csv
import hashlib
import io
import json
from pathlib import Path
import re
import sys
from zipfile import ZipFile

# https://catalog.data.gov/dataset/public-libraries-survey-pls-fiscal-year-2024
DIGEST = "73910b723f23d5ab6a45d472195621d5733a26c79e089494ae1e45f908bbbb8c"


def rows(archive, filename, include_closed=False):
    with archive.open("CSV/" + filename) as stream:
        for row in csv.DictReader(io.TextIOWrapper(stream, encoding="cp1252")):
            if include_closed or row["STATSTRU"] != "23":  # Temporarily closed in this survey year.
                yield row


def place(row):
    return [" ".join(row[key].split()) for key in ("LIBNAME", "CITY", "ZIP")]


def canonical(name):
    upper = name.upper().replace("SAINT ", "ST ")
    reduced = re.sub(r"\b(PUBLIC|LIBRARY|LIBRARIES|DISTRICT|SYSTEM|THE|BRANCH|FREE)\b", "", upper)
    return re.sub("[^A-Z0-9]", "", reduced)


def palace_matches(systems, folder):
    seen, matches = set(), set()
    page = 0
    while True:
        data = json.loads((folder / f"{page}.json").read_bytes())
        count = data["metadata"]["numberOfItems"]
        for entry in data["catalogs"]:
            metadata = entry["metadata"]
            if metadata["id"] in seen:
                raise ValueError("Duplicate registry entry")
            seen.add(metadata["id"])
            for link in entry["links"]:
                if link["rel"] != "http://opds-spec.org/catalog":
                    continue
                route = re.fullmatch(r"https://([a-z]{2})\.thepalaceproject\.org/([A-Z]{2}[0-9]{4})/?", link["href"])
                if not route or route[2] not in systems:
                    continue
                key = route[2]
                state, name = systems[key][1:3]
                if state != route[1].upper() or not key.startswith(state):
                    continue
                title = metadata["title"]
                if name.upper() == title.upper() or (len(canonical(name)) >= 4 and canonical(name) == canonical(title)):
                    matches.add(key)
        if not any(link["rel"] == "next" for link in data["links"]):
            if len(seen) != count or not matches:
                raise ValueError("Incomplete registry")
            return matches
        page += 1


def generate(path, registry=None):
    data = path.read_bytes()
    if hashlib.sha256(data).hexdigest() != DIGEST:
        raise ValueError("Review the edition and schema before updating the directory")
    with ZipFile(io.BytesIO(data)) as archive:
        # Some agencies with a temporarily closed central library still have active branches.
        systems = {
            row["FSCSKEY"]: [row["FSCSKEY"], row["STABR"], *place(row), []]
            for row in rows(archive, "PLS_FY24_AE_pud24i.csv", include_closed=True)
        }
        outlets = 0
        for row in rows(archive, "pls_fy24_outlet_pud24i.csv"):
            system = systems[row["FSCSKEY"]]
            branch = place(row)
            if branch != system[2:5] and branch not in system[5]:
                system[5].append(branch)
            outlets += 1
    if (len(systems), outlets) != (9249, 17539):
        raise ValueError("Unexpected system or service outlet count")
    routes = Path(__file__).with_name("palace-us.txt")
    if registry:
        matches = palace_matches(systems, registry)
        routes.write_text("".join(key + "\n" for key in sorted(matches)), encoding="ascii")
    for key in routes.read_text(encoding="ascii").splitlines():
        systems[key].append(True)
    directory = sorted(systems.values(), key=lambda system: (system[2], system[0]))
    output = Path(__file__).resolve().parents[1] / "site" / "libraries-us.json"
    output.write_text("[\n" + ",\n".join(json.dumps(s, ensure_ascii=False, separators=(",", ":"))
                                        for s in directory) + "\n]\n", encoding="utf8")


if __name__ == "__main__":
    generate(Path(sys.argv[1]), Path(sys.argv[2]) if len(sys.argv) > 2 else None)
