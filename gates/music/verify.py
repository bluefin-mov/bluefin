"""Verify Bluefin music decisions with the release host's pinned proof tools."""
import argparse
import json
import os
from pathlib import Path
import re
import sys
from tempfile import TemporaryDirectory

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
CONTRACT = ROOT / "crates/bluefin-contract/src"
GPUI = ROOT / "apps/bluefin-gpui/src"
PLAYBACK = HERE.parent / "playback"

# The playback driver owns the tool pins, Forge contract and receipt checks.
# Importing it must leave a clean release checkout unchanged.
sys.dont_write_bytecode = True
sys.path.insert(0, str(HERE.parent))
from playback import verify as forge

require = forge.require
require(forge.HERE == PLAYBACK, "Unexpected proof driver")
POLICY = GPUI / "music_policy.rs"
DECISION = CONTRACT / "music_services/decision.rs"
LIBRARY = CONTRACT / "music_services/library.rs"
IDENTITY = CONTRACT / "unified_music/identity.rs"
SERVICES = CONTRACT / "music_services.rs"
FAVORITES = GPUI / "music_favorites.rs"
MUSIC = GPUI / "music_library.rs"
IMPORT = CONTRACT / "music_services/import.rs"
HARNESS = HERE / "decisions.in"
OCCURRENCE = HERE / "occurrence.in"
FILES = (
    HERE / "verify.py", HARNESS, OCCURRENCE, PLAYBACK / "verify.py", PLAYBACK / "tools.sha256",
    DECISION, LIBRARY, IDENTITY, SERVICES, CONTRACT / "unified_music.rs",
    POLICY, FAVORITES, MUSIC, IMPORT, GPUI / "data_flow.rs", GPUI / "lib.rs",
)
COVERS = dict(conflict_across_component=4, consistent_recording_evidence=4, favorite_scope=4,
              merge_only_requested_components=3,
              playable_source_preference=4, positive_song_favorites=5, prefer_recording=4,
              selection_step=5, toggle_song_favorite=3)

# A type error, timeout or a failed unrelated assertion cannot count as a counterexample.
FAULTS = (
    ("conflict_across_component", "lib.rs", "versions.len() > 1", "versions.len() > 2",
     "component must reject every contradiction"),
    ("consistent_recording_evidence", "decision.rs", "!edition || ", "",
     "recording requires agreement"),
    ("favorite_scope", "lib.rs", "library.is_some() && ", "", "favorite requires the active scope"),
    ("selection_step", "lib.rs", "result == Evidence::Recording);", "result != Evidence::Rejected);",
     "exact match count changed"),
    ("prefer_recording", "decision.rs", "Selection::Missing => metadata",
     "Selection::Missing | Selection::Ambiguous => metadata", "ambiguity cannot downgrade"),
    ("playable_source_preference", "music_policy.rs", "next < old", "next > old",
     "playable source priority changed"),
    ("toggle_song_favorite", "music_policy.rs", "selected || provider == Some(true)", "selected",
     "toggle changes effective star"),
    ("positive_song_favorites", "music_policy.rs", "local.or(provider)", "provider.or(local)",
     "favorite requires positive evidence"),
)


def check_tools():
    tools = forge.check_tools()
    require(tools.keys() == {"forge", "verus", "z3", "tla2tools.jar", "java", "kani-driver",
                             "kani-compiler", "cbmc"}, "Incomplete or changed tool manifest")
    return tools


def read_inputs():
    data = {}
    for path in FILES:
        require(path.resolve(strict=True) == path and path.is_file(), f"Invalid proof input {path.name}")
        data[path] = path.read_bytes()
    return data


def snapshot(inputs):
    return {str(path.relative_to(ROOT)): forge.digest(inputs[path]) for path in sorted(inputs)}


def unique(text, pattern, description):
    matches = re.findall(pattern, text, re.M | re.S)
    require(len(matches) == 1, f"Review production extraction for {description}")
    return matches[0]


def replace_once(text, before, after):
    require(text.count(before) == 1, f"Expected exactly one {before}")
    return text.replace(before, after)


def check_callers(inputs):
    # Structural checks for accidental disconnection. The proofs below cover
    # decisions, not the correctness of every caller or adapter.
    for path, pattern in (
        (GPUI / "lib.rs", r"^mod music_policy;"),
        (GPUI / "lib.rs", r"^mod music_favorites;"),
        (GPUI / "data_flow.rs", r"^\s*self\.filter_music_lane\(&mut rows\);\s*"
                                r"super::music_library::unify\(&mut rows\);"),
        (MUSIC, r"^\s*if music_policy::prefer\(rank\(rows\[position\]\), rank\(row\)\) \{\s*"
                r"rows\[position\] = row;"),
        (MUSIC, r"^\s*Ok\(library_match\(track,\s*rows\)\)"),
        (FAVORITES, r"^\s*if let Some\(selected\) = music_policy::next_favorite\("
                    r"self\.favorite\(tile\),\s*provider\)\s*\{\s*ids\.insert\(id\.into\(\), selected\);"
                    r"\s*\} else \{\s*ids\.remove\(id\);"),
        (FAVORITES, r"^\s*music_policy::favorite_visible\(\s*shuffle::song\(tile\),\s*local,\s*"
                    r'tile.plan\["favorite"\].as_bool\(\)'),
        (SERVICES, r"^mod decision;"),
        (SERVICES, r"^mod library;"),
        (CONTRACT / "unified_music.rs", r"\bidentity::project\(&observations\)"),
        (IDENTITY, r"\bcomponents\.join\("),
    ):
        require(re.search(pattern, inputs[path].decode(), re.M), f"Missing call or module in {path.name}")


def decisions(inputs):
    identity = inputs[IDENTITY].decode()
    components = unique(identity, r"^struct Components \{.*?^\}\s*impl Components \{.*?^\}", "Components")
    conflict = unique(identity, r"if (titles\.len\(\).*?)\s*\{\s*return Some\(", "component_conflict")
    library = inputs[LIBRARY].decode()
    compare = unique(library, r"^pub\(super\) fn compare\(.*?^\}", "compare")
    step = unique(library, r"let result = compare\(source, &candidate\);\s*"
                           r"(recording = select\([^;]+;\s*metadata = select\([^;]+;)\s*"
                           r"\}\s*match preferred\(recording, metadata\) \{\s*"
                           r"Selection::Missing => LibraryMatch::Missing,\s*"
                           r"Selection::Ambiguous => LibraryMatch::Ambiguous,\s*"
                           r'Selection::Unique\(index\) => rows\[index\]\["Id"\]', "library_match")
    harness = replace_once(inputs[HARNESS].decode(), "// COMPARE", compare)
    harness = replace_once(harness, "COMPONENT_CONFLICT", conflict)
    scopes = unique(inputs[FAVORITES].decode(),
                    r"let granted = match t\.source\.as_str\(\) \{\s*"
                    r"instance::LIBRARY => ([^,]+),\s*instance::DEVICE => ([^,]+),"
                    r"[^}]*\};\s*granted\s*&& if lane == Lane::Favorites \{\s*favorite\(t\)",
                    "favorite visibility")
    harness = replace_once(harness, "LIBRARY_SCOPE", scopes[0])
    harness = replace_once(harness, "DEVICE_SCOPE", scopes[1])
    return components + "\n" + replace_once(harness, "// SELECT", step)


def occurrence(inputs):
    services = inputs[SERVICES].decode()
    unique(services, r"^pub const MAX_PLAYLIST_ITEMS: usize = 10_000;", "playlist bound")
    additions = unique(services, r"^pub fn additions\(.*?^\}", "additions")
    unique(additions, r"if request.previous.len\(\) > MAX_PLAYLIST_ITEMS\s*\|\|\s*"
                      r"request.current.len\(\) > MAX_PLAYLIST_ITEMS \{\s*return Err\(", "playlist limits")
    step = unique(additions,
                  r"for id in &request.previous \{\s*\*previous.entry\(id\).or_default\(\) \+= 1;\s*\}\s*"
                  r"let mut seen = HashMap::<&str, usize>::new\(\);\s*let mut indices = Vec::new\(\);\s*"
                  r"for \(index, id\) in request.current.iter\(\).enumerate\(\) \{\s*"
                  r"let count = seen.entry\(id\).or_default\(\);\s*"
                  r"(\*count \+= 1;\s*if [^{}]+\{\s*indices.push\(index\);\s*\})\s*\}\s*"
                  r"Ok\(AdditionsResult \{ indices \}\)\s*\}$", "occurrence loop")
    # The map returns an arbitrary bounded previous count, including zero.
    step = replace_once(step, "previous.get(id.as_str()).copied().unwrap_or(0)", "prior")
    template = replace_once(inputs[OCCURRENCE].decode(), "// OCCURRENCE", step)
    decoder = inputs[IMPORT].decode()
    unique(decoder, r"^pub const MAX_IMPORT_ITEMS: usize = 5000;", "import bound")
    unique(decoder, r"if value.tracks.len\(\).saturating_add\(value.skipped\) > MAX_IMPORT_ITEMS \{"
                    r"\s*return Err\(", "skipped row bound")
    preview = unique(inputs[MUSIC].decode(),
                     r"\.buffered\(4\)\s*\.try_collect\(\)\s*\.await\?;\s*"
                     r"for result in matches \{\s*(match result \{[^{}]+\})\s*\}\s*Ok\(Preview \{",
                     "ordered playlist preview")
    return replace_once(template, "// PREVIEW", preview)


def run(out, archive=None):
    require(ROOT not in out.parents and not out.exists(), "Expected a new external receipt file")
    inputs = read_inputs()
    check_callers(inputs)
    sources = snapshot(inputs)
    source = forge.fingerprint(sources)
    report = dict(sources=sources, proofs=[], counterexamples=[])
    tools = check_tools()
    if archive:
        report["source_archive_sha256"] = forge.digest(archive.read_bytes())
        forge.verify_archive(archive, sources)

    with TemporaryDirectory(dir=out.parent) as temp:
        root = Path(temp)
        os.environ["TMPDIR"] = temp
        os.environ["RUSTFLAGS"] = "--edition=2024"

        def prove(folder, command, obligation):
            files = [p.name for p in folder.iterdir()]
            proof = forge.prove(folder, tools["forge"], command, files, obligation, source,
                                name="bluefin-music")
            report["proofs"].append(proof)

        k = root / "kani"
        k.mkdir()
        (k / "music_policy.rs").write_bytes(inputs[POLICY])
        (k / "decision.rs").write_bytes(inputs[DECISION])
        (k / "lib.rs").write_text(decisions(inputs))
        kani = [tools["kani-driver"], "lib.rs", "--solver", "cadical"]
        prove(k, kani, dict(kind="kani", harnesses=COVERS))
        for harness, file, before, after, reason in FAULTS:
            forge.reject(k, kani + ["--harness", harness], file, before, after,
                         f'Failed Checks: "{reason}"', 1)
            report["counterexamples"].append(harness)

        v = root / "verus"
        v.mkdir()
        (v / "occurrence.rs").write_text(occurrence(inputs))
        verus = [tools["verus"], "--crate-type", "lib", "occurrence.rs"]
        prove(v, verus, dict(kind="verus", verified=2))
        forge.reject(v, verus, "occurrence.rs", "*count > prior", "*count >= prior",
                     "postcondition not satisfied")
        report["counterexamples"].append("repeated_occurrence")
        forge.reject(v, verus, "occurrence.rs", "LibraryMatch::Ambiguous => ambiguous += 1",
                     "LibraryMatch::Ambiguous => missing += 1", "postcondition not satisfied")
        report["counterexamples"].append("misclassified_preview")

    if archive:
        require(report["source_archive_sha256"] == forge.digest(archive.read_bytes()),
                "Source archive changed during verification")
    require(read_inputs() == inputs and check_tools() == tools, "Inputs changed while proving")
    with out.open("x") as file:
        json.dump(report, file, indent=2)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True, help="New JSON receipt outside the checkout")
    parser.add_argument("--source-archive", type=Path, help="Check covered inputs in a site source.tar.gz")
    args = parser.parse_args()
    os.umask(0o077)
    run(args.out.resolve(), args.source_archive)
