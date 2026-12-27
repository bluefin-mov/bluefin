# Personal game sources

A person can add local game files or select a mounted library folder. Native desktop can remember up to 32 selected folders on that device. Legacy single-folder settings migrate when changed. Sources reload into the same personal game shelf. Forgetting a source stops future scans and keeps the current session's imports.

Each folder scan inspects up to 200,000 entries at 12 levels, retains up to 5,000 records and ignores symbolic links. Small cartridge copies are compared using immutable exact content captured on the background import worker. Identity bytes use up to 64 MiB per process, with up to 64 MiB captured per source scan and at most 8 MiB per file. UI equality performs no disk I/O. Larger images and files beyond that scan budget retain their path identity. Identical Steam IDs and CHIP-8 programs merge independently of file names. Memory cartridge imports share a 64 MiB cap. A changed file must pass runtime validation again before play.

Generate a source manifest using `python3 tools/game-source.py /path/to/games`. It writes `games.bluefin-games` in that folder. Existing manifests require the explicit `--replace` option. Add `--watch 60` to rescan every minute and publish changes atomically. Keep the process running on the computer hosting your authorized collection. The tool checks sizes, escapes filename characters in links and computes the checksum for every entry. Serve the folder with your existing HTTPS host, then import the HTTPS manifest address. It does not start a server or upload files.

The browser picker accepts `.bluefin-games` manifests, alongside `.ch8`, `.sc8`, `.sch8`, `.nes`, `.gb`, `.gbc` and `.bluefin-level`. The Add game source action also accepts a manifest's HTTPS address. The browser reads the manifest and its games only after the person confirms the host. A manifest contains version 1 and up to 128 entries. Each entry specifies the title, URL and lowercase SHA-256 of the game bytes.

```json
{"version":1,"games":[{"title":"My homebrew","url":"homebrew.ch8","sha256":"PUT_THE_64_CHARACTER_SHA256_HERE"}]}
```

Host the manifest and game files on the same HTTPS origin. A downloaded manifest needs an absolute URL for its first game. Later addresses can be relative to that first game's URL. Servers must allow the browser's origin through CORS. Responses must permit anonymous reads. The importer omits credentials and referrers and rejects redirects, executable formats, credentials in URLs and fragments. The timeout is 45 seconds, the manifest limit 64 KiB, and the complete selection limit 64 MiB. Per-game limits match local imports. The entire source import fails if a file exceeds its limit or checksum. The address is stored on this device only when you choose Remember. Choose Auto-sync on each device for a shared collection. Bluefin checks for revisions while browsing Games and revalidates changed downloads. Only the selected host is contacted. Forget removes the address and its sync permission. Files added independently or still present in another collection survive a source update.

Only publish or import games and assets whose use you have permission for. These are personal library sources. Bluefin does not supply a commercial ROM download service or execute source-provided JavaScript or native plugins.
