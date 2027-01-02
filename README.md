# Bluefin

[Open Bluefin](https://bluefin.mov/) · [Build the app](apps/bluefin-gpui/README.md) · [Report an issue](https://github.com/bluefin-mov/bluefin/issues)

Bluefin is a private media player for films, shows, music, sports, live TV,
podcasts, audiobooks and books. Start with the included public collections,
open a file on your device or link a library with Bluefin Connect.

The [web app](apps/bluefin-gpui/site/README.md) runs Rust and WebAssembly in
your browser. A passkey unlocks an encrypted local profile. Bluefin has no
central account directory. Your browser contacts publishers when you use
their catalogs. A synced passkey alone does not transfer library permissions
or recover a deleted profile.

The [standalone desktop build](apps/bluefin-runtime/README.md) combines the
GPUI app and a local media server. A browser session needs a connected host
for library administration, transcoding and recording.

## Using Bluefin

**Start watching.** The Apple and Android apps can open Home and play eligible
free titles without an account. Use the source controls to choose which
collections appear. On Apple TV, select a playable Home card to play or
resume it. Hold Select and choose **Details** for the full description.

**Find your collections.** Open **Collections** on Home to browse your saved
media. Open **Settings** to manage sources, Bluefin Connect, appearance and
playback.

**Bring your music together.** On the web, open **Music → Add Music**.
[Music Assistant](docs/MUSIC_ASSISTANT_CONNECTION.md) is an optional way
to import playlists, favorites and saved songs or control speakers. You can
also [add Bluefin to Music Assistant](docs/MUSIC_ASSISTANT_PROVIDER.md).

**Control a room with Home Assistant.** [Connect Bluefin](docs/HOME_ASSISTANT.md)
to play titles by voice on compatible players, set lighting and shades from
playback state, or mute a receiver during marked commercial breaks.

**Navigate on Apple TV.** In the [GPUI app](apps/bluefin-gpui/tvos/README.md),
press Left from the first item in a row to reach the sidebar. Back from a
main page also reaches it, even after scrolling through many rows. Use Up
and Down to highlight a section and click the center button to open it.
Right always returns to your spot on the current page. Moving Up to the
featured title brings its artwork back into view.

**Find something.** Search across the sources you have enabled. On Apple,
open **Advanced search** to narrow by year, type or library. A channel can
still play when its schedule is unavailable. For a game, the available
watch options depend on the channel lineup and the event time.

**Connect a library.** In Bluefin Connect, choose **Show my code** on one
device. On the other, scan it in Bluefin or enter the eight characters
shown with it. Confirm the device and which library to share. A short code
needs a reachable library or configured directory. If lookup is unavailable,
use the QR code or invitation link. Keep the library host reachable during
playback. Media stays where the library stores it. Linking devices does
not pool their disk space.

**Request a title.** A library administrator can enable
[discovery and requests](docs/bluefin/discovery-boundary.md). When an
eligible result offers **Request**, open its details to submit it. Approval,
acquisition and library import depend on the configured services. A submitted
request does not mean the title is ready to play.

**Play a game.** Open **Games** in the sidebar or **More → Games** on
a phone. All four [included games](apps/bluefin-gpui/GAMES.md) work with
the Apple TV remote. In Soundings, choose **Menu → Invite phones** on
Apple TV, desktop or the public web app to let up to four guests join.

**Sing along.** Open **Sing** in Now Playing. See the
[device guide](docs/bluefin/karaoke.md) for timed lyrics, vocal controls
and microphone support.

The apps are in development and device support varies. No App Store or
TestFlight release has been submitted.

Bluefin's source and releases contain generic code and original demo samples,
not an operator's media, accounts or private deployment configuration. The arr
stack stays in separate projects; Bluefin can integrate with user-configured
external services through supported APIs. See the
[public-source and integration boundaries](docs/bluefin/public-release.md).

The project identity is Bluefin. The executable is still `ferrofin-server`, the crates are still `ferrofin-*`, and configuration uses `FERROFIN_*`. These names are compatibility contracts for current consumers. See the [design and divergence record](docs/DIVERGENCE.md) before changing them.

## Current state

This is an existing Rust server implementation, not a newly completed port. Its workspace includes API handlers, SQLite persistence, media encoding, providers, Live TV, and WASM plugins. [Feature status](docs/FEATURES.md) describes the inherited implementation. The results below are inherited measurements of the named Ferrofin commits, not fresh Bluefin build or deployment qualification. In particular, the recorded parity gate did not pass.

Full native Rust conversion and 100% memory-safe Rust using Lustr/BlueFe are future goals. The current toolchain is pinned in [rust-toolchain.toml](rust-toolchain.toml). The workspace still uses native dependencies including SQLite and jemalloc, external ffmpeg/ffprobe, and a separately built Jellyfin web client. This repository does not establish whole-stack memory safety or current Lustr/BlueFe support.

<a id="quickstart"></a>

## Start from source

Use the pinned Rust toolchain and install CMake and NASM on x86-64. The build script verifies and compiles the pinned libjpeg-turbo release.

```sh
scripts/libjpeg-turbo.sh
cargo run --locked -p ferrofin-server -- --data-dir ./data --bind 127.0.0.1 --port 8096
```

This command starts a server and creates data. On a fresh database the inherited server seeds an `admin` account without a password. Keep it on loopback until setup is complete, or configure `FERROFIN_ADMIN_PASSWORD` before first start. A web setup also needs the Jellyfin web assets configured through `FERROFIN_WEB_DIR`; a native Jellyfin client can connect to the HTTP endpoint. ffmpeg/ffprobe provide transcoding. See [configuration](docs/CONFIG.md) and [installation reference](docs/INSTALL.md).

The installation reference and Helm chart retain upstream artifact locations. Images, packages, release badges, and benchmark claims published by Ferrofin do not establish a Bluefin release. Build and qualify the exact source and artifact you intend to use.

## Migrating from Jellyfin

Database adoption is one-way. Back up the entire data and configuration state, including database WAL/SHM companions, before attempting it. Never run two servers against the same database. Read the [migration procedure](docs/INSTALL.md#migrate-an-existing-jellyfin-installation), [adoption matrix](gates/adoption/README.md), [upgrade notes](docs/UPGRADING.md), and [Jellyfin export guide](docs/EXPORT.md). Rollback requires the original backup; it cannot recover new activity recorded after adoption.

## Source map

| Path | Role |
| --- | --- |
| [apps/bluefin-gpui](apps/bluefin-gpui) | Adaptive Rust interface, browser builds and navigation tests |
| [apps/bluefin-runtime](apps/bluefin-runtime) | Desktop launcher and private local library |
| [apps/bluefin-apple](apps/bluefin-apple) | Apple apps and native playback |
| [apps/bluefin-android](apps/bluefin-android) | Android and Android TV |
| [apps/bluefin-universal](apps/bluefin-universal) | Desktop, web and shared browser player |
| [apps/bluefin-smarttv](apps/bluefin-smarttv) | Smart TV interfaces |
| [apps/ferrofin-server](apps/ferrofin-server) | Server executable, composition root, startup and configuration |
| [crates/ferrofin-api](crates/ferrofin-api) | Jellyfin-compatible HTTP routes |
| [crates/ferrofin-core](crates/ferrofin-core) | Core media-server behavior |
| [crates/ferrofin-db](crates/ferrofin-db) | Database access and migrations |
| [crates](crates) | Models, traits, providers, encoding, extensions and other workspace libraries |
| [contracts](contracts) | Plugin contracts |
| [contrib](contrib) and [charts/ferrofin](charts/ferrofin) | Packaging and deployment definitions with retained compatibility names |
| [gates](gates) and [Makefile](Makefile) | Verification, adoption, parity and benchmark tooling |
| [docs](docs) | Architecture, operation references and historical results |
| [vendor](vendor) | Retained vendored source; see the workspace patch configuration |

Workspace tests use `cargo test --locked`; formatting uses `cargo fmt --all --check`. The [CI workflow](.github/workflows/ci.yml) defines additional checks. Gates that launch servers, containers, or adoption tests require their documented fixtures and isolated state. A documentation change does not qualify those paths.

<details>
<summary>Historical compatibility and benchmark results</summary>

<!-- BEGIN GENERATED RESULTS — do not edit by hand. Regenerate with: make publish-results (gates/publish.py) -->
> Measured before the v1.6.0 tag: results below come from commit `28f0726b0`, not the tag's (`15e94940c8c0`). Each section names the commit it measured.

### Speed and memory against Jellyfin

Ferrofin **v1.6.0** against **Jellyfin 12.4.0**: the median of 3 runs on one host (32 cores, 125 GiB), each server alone in its container, over the same library (3,001 movies, 250 series, 7,490 episodes, 50 HDR videos), 2026-12-13. One host and one library: other hardware and libraries give other numbers.

**13.2× faster cold start** · **2.6–5.3× the speed on 5 screens at 5 screens/s** · **3.4× lighter peak memory under load** · **3.1× lighter idle memory**

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/results/v1.6.0/screens-loaded-dark.svg">
  <img alt="Screens at 5 screens/s (loaded): p50 latency: Ferrofin against Jellyfin 12.4.0 on 5 comparable cells, as fast or faster on 5; from 2.6× faster to 5.3× faster." src="docs/results/v1.6.0/screens-loaded.svg">
</picture>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/results/v1.6.0/startup-dark.svg">
  <img alt="Time to first screen: speed-up: Ferrofin against Jellyfin 12.4.0 on 3 comparable cells, as fast or faster on 3; from 2.5× faster to 13.2× faster." src="docs/results/v1.6.0/startup.svg">
</picture>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/results/v1.6.0/memory-dark.svg">
  <img alt="Memory: Ferrofin against Jellyfin 12.4.0 on 2 comparable cells, as fast or faster on 2; from 3.1× lighter to 3.4× lighter." src="docs/results/v1.6.0/memory.svg">
</picture>

Not compared in this release, because the two servers did different work there or the evidence is incomplete: the search screen, the search endpoints, CPU per screen. The search screen therefore has no comparison yet.

Measured from commit `28f0726b0`. Every graph and table, the withheld cells and the sources: [docs/results/v1.6.0/README.md](docs/results/v1.6.0/README.md); every number with its range: [`docs/BENCHMARKS.md`](docs/BENCHMARKS.md).

### Adopting an existing Jellyfin database

Each supported Jellyfin version and upgrade route, adopted in place by Ferrofin **v1.6.0** (commit `28f0726b0ac3`, 2026-12-13): **21 of 21 passed**. See [Migrating from Jellyfin](#migrating-from-jellyfin). Every route: [docs/results/v1.6.0/README.md](docs/results/v1.6.0/README.md).

### Answering like Jellyfin

The parity gate replays the **2,353** requests jellyfin-web makes against Jellyfin 12.4.0 and Ferrofin **v1.6.0** (commit `28f0726b0`, 2026-12-13) and compares the answers. Of the 2,309 it could compare, **2,215 are identical**, **2 hold the same answer in another order** (each order recorded in the ledger), and **84 are known differences**, each recorded in the parity ledger with the issue that tracks it, or the parity row that accepts it; **0 are filed as issues** and **8 are new**. 44 were not compared because Jellyfin itself failed them. Every API area: [docs/results/v1.6.0/README.md](docs/results/v1.6.0/README.md).

### Release over release

The same headline numbers for every release published so far (v1.4.0, v1.5.0, v1.6.0), each against the Jellyfin release it was measured with. Only releases measured on the same host class and fixture are joined by a line.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/results/history-dark.svg">
  <img alt="Release over release: 3 releases, v1.4.0 to v1.6.0, on 1 host and fixture series; the latest, v1.6.0 against Jellyfin 12.4.0: cold start 250 ms vs 3311 ms, screens at 5 screens/s 9 ms vs 32 ms, peak memory under load 129 MiB vs 445 MiB, idle memory 86.4 MiB vs 270 MiB." src="docs/results/history.svg">
</picture>

<!-- END GENERATED RESULTS -->

</details>

## Development and provenance

The library host is a Rust fork of [Ferrofin](https://github.com/mangoleaf/ferrofin)
with a Jellyfin-compatible API. The historical results above identify the
implementations and commits measured at the time.

Read the [architecture](docs/ARCHITECTURE.md), [extension model](docs/EXTENSIONS.md), and [design and divergence record](docs/DIVERGENCE.md). Existing contributor and release documents describe inherited workflows; Bluefin changes should target this repository. The former upstream project pitch and personal release narrative have been replaced by this source map and current-state description; their originals remain in Git history.

Bluefin retains the [GPL license](LICENSE), source history, and upstream notices. It is independently maintained and is not affiliated with or endorsed by Jellyfin. Ferrofin and Jellyfin contributors supplied the implementation and compatibility work on which this fork builds.
