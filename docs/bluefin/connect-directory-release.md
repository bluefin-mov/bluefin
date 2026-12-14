# Ship the shared Connect directory

A release contains one trusted directory descriptor for Apple, Android, desktop, and browser clients. The descriptor contains a server endpoint, certificate pin, service, and approved relay routes. It contains no invitation, account, session, or device enrollment secret. A short code never supplies a new trust anchor.

## Prepare the release artifact

Configure `BLUEFIN_RELEASE_DIRECTORY_ORIGIN` in the authorized release environment with the product's trusted HTTPS origin. Keep deployment URLs and downloaded descriptors outside the repository. Create a fresh output path in the release evidence directory.

Run the following as a step in a source-bound standalone Forge workflow:

```sh
cargo +1.99.1 run --locked -p mesh-connect --no-default-features \
  --example provision-connect-directory -- \
  --origin "$BLUEFIN_RELEASE_DIRECTORY_ORIGIN" \
  --out "$BLUEFIN_RELEASE_DIRECTORY_FILE"
```

The helper requests `/Bluefin/Connect/Directory` over HTTPS without redirects. It validates the typed descriptor, refuses unapproved relay routes, requires at least one of the two existing Bluefin relays, and removes every direct IP address. It writes canonical JSON to a new file and reports the SHA-256 of the exact bytes. Preserve that file and receipt with the source commit and release manifest. An unavailable endpoint or invalid descriptor must fail the release step.

## Build every client with the same descriptor

Read the validated file into the `BLUEFIN_CONNECT_DIRECTORY_JSON` environment variable before the Forge steps that compile each platform's Rust core. Pass the same value to Apple, Android/JNI, desktop, and browser/WASM builds. Record the descriptor hash with each resulting package. For Apple candidates, set `BLUEFIN_BUILD_NUMBER` before the maintained `BuildApps.rs` driver; it forwards the validated build number for personal candidates as well as TestFlight archives, together with the configured directory and public catalog settings. This variable is consumed by `ConnectDirectory::compiled()` at Rust compilation time, so changing it requires rebuilding the relevant core.

The native `meshConnectDirectoryDefault` operation exposes this compiled value to platform adapters. Browser adapters use the same shared configuration. Explicit deployment configuration remains validated and pinned through the normal typed admission path. No runtime HTTPS discovery is necessary for a shipped client to use its short-code directory.

An absent or empty compiled value returns `None` for development and isolated tests. Invalid nonempty configuration returns an error. The shipping workflow must require a populated, validated descriptor for every supported client; QR fallback alone does not qualify the general short-code release.

## Verify and rotate

Verify a fresh installation publishes an eight-symbol code without an existing library account; a second fresh installation resolves it through the compiled directory and completes ordinary reciprocal pairing. Include a connected authorizer so the receiver then gets its own account-bound library session. Check that a wrong certificate, unsupported relay, HTTP redirect, and changed request replay fail without changing authorization flows.

A directory identity rotation is a release change. Fetch and review a new descriptor through the configured HTTPS origin, retain its new hash, and rebuild all client cores. Keep the preceding directory available while supported installed versions still pin it. Retain the preceding packages and descriptor together for rollback; clients must not silently replace their pins from a runtime response.
