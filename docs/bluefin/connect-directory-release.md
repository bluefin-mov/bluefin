# Ship the shared Connect directory

A release contains one trusted directory descriptor for Apple, Android, desktop, and browser clients. The descriptor contains a server endpoint, certificate pin, service, and approved relay routes. It contains no invitation, account, session, or device enrollment secret. A short code never supplies a new trust anchor.

## Prepare the release artifact

Obtain the descriptor through one authorized release channel. The preferred deployment path reads `/Bluefin/Connect/Directory` on the running service's loopback interface through the existing verified SSH connection or an equivalent authenticated deployment channel. Retain that exported JSON and the deployment receipt outside the repository. The export must come from the verified service identity; a user-supplied file, invitation, QR code, or first unverified network response is not a trust source.

Run the following as a step in a source-bound standalone Forge workflow:

```sh
cargo +1.99.1 run --locked -p mesh-connect --no-default-features \
  --example provision-connect-directory -- \
  --descriptor-file "$BLUEFIN_DEPLOYMENT_DIRECTORY_EXPORT" \
  --out "$BLUEFIN_RELEASE_DIRECTORY_FILE"
```

An independently configured trusted HTTPS origin is an alternative release channel. Use `--origin "$BLUEFIN_RELEASE_DIRECTORY_ORIGIN"` instead of `--descriptor-file`. The helper accepts exactly one source and never falls back from one channel to the other. HTTPS requests must return 200 without redirects. No deployment URL is stored in the repository.

Both paths enforce the same 8 KiB limit, typed descriptor validation, and existing relay allowlist. The helper refuses unapproved relay routes, requires at least one of the two existing Bluefin relays, and removes every direct IP address. It writes canonical JSON to a new file and reports the SHA-256 of the exact bytes. Preserve that file and receipt with the source commit and release manifest. An unavailable source or invalid descriptor must fail the release step.

Release signing and the recorded deployment provenance distribute the trusted public descriptor to users. End users do not need the deployment SSH connection, an HTTPS bootstrap service, or an account on the directory server. This is a release-time trust decision, not trust on first use.

## Build every client with the same descriptor

Read the validated file into the `BLUEFIN_CONNECT_DIRECTORY_JSON` environment variable before the Forge steps that compile each platform's Rust core. Pass the same value to Apple, Android/JNI, desktop, and browser/WASM builds. Record the descriptor hash with each resulting package. For Apple candidates, set `BLUEFIN_BUILD_NUMBER` before the maintained `BuildApps.rs` driver; it forwards the validated build number for personal candidates as well as TestFlight archives, together with the configured directory and public catalog settings. This variable is consumed by `ConnectDirectory::compiled()` at Rust compilation time, so changing it requires rebuilding the relevant core.

The native `meshConnectDirectoryDefault` operation exposes this compiled value to platform adapters. Browser adapters use the same shared configuration. Explicit deployment configuration remains validated and pinned through the normal typed admission path. No runtime HTTPS discovery is necessary for a shipped client to use its short-code directory.

An absent or empty compiled value returns `None` for development and isolated tests. Invalid nonempty configuration returns an error. The shipping workflow must require a populated, validated descriptor for every supported client; QR fallback alone does not qualify the general short-code release.

## Verify and rotate

Verify a fresh installation publishes an eight-symbol code without an existing library account; a second fresh installation resolves it through the compiled directory and completes ordinary reciprocal pairing. Include a connected authorizer so the receiver then gets its own account-bound library session. Check that a wrong certificate, unsupported relay, HTTP redirect, and changed request replay fail without changing authorization flows.

A directory identity rotation is a release change. Obtain and review a new descriptor through an authenticated deployment export or the configured HTTPS origin, retain its new hash, and rebuild all client cores. Keep the preceding directory available while supported installed versions still pin it. Retain the preceding packages and descriptor together for rollback; clients must not silently replace their pins from a runtime response.


## Maintained default for future builds

The reviewed canonical public descriptor is committed at
crates/mesh-connect/release/connect-directory.json. ConnectDirectory::compiled
includes this file in all maintained Rust cores, so fresh Apple, Android, browser,
TV browser, and desktop builds inherit the release directory without local
environment or runtime configuration. Cargo tracks changes to the included asset.

After obtaining a new authenticated deployment export, produce a fresh canonical
file with the helper, review its public identity and approved relay routes, then
copy those exact bytes into the release asset and commit it. Retain the helper
hash and deployment receipt. The asset must contain no direct IPs or personal or
account data. The same release commit is the input for every platform.

BLUEFIN_CONNECT_DIRECTORY_JSON remains an explicit build override. An invalid
override fails instead of falling back to the committed authority; an explicitly
empty override is reserved for deliberately unconfigured development fixtures.
An empty committed asset is also only a development placeholder. Neither may be
used to qualify a shipping build. Before packaging, run the helper against the
nonempty committed asset and require its canonical output hash to equal the
committed file hash. Verify default discovery in fresh clients with the override
absent, then record that asset hash with each signed package.


## Verify the deployed pin before packaging

After canonicalization, run the maintained probe through Forge:

    cargo run --locked -p mesh-connect --no-default-features --features native-account \
      --example probe-connect-directory -- --descriptor-file CANONICAL_DESCRIPTOR.json

This creates a new ephemeral identity and connects only through the two approved
relays. It verifies the advertised endpoint, service, and pinned inner
post-quantum certificate, then closes the channel. It sends no invitation,
lookup, publication, account, or authorization request. Its receipt contains the
descriptor SHA-256 and bounded handshake outcome, without credentials.

A public-only descriptor exported through the authenticated deployment channel
may be qualified against the existing live identity before upgrading the server.
The deployment must then prove that the new HTTP directory endpoint returns the
same canonical public descriptor after upgrade. Identity rotation requires a
separate reviewed release; it is never silently accepted during rollout.
