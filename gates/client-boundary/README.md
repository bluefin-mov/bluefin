# Native client dependency boundary

Run this check from the repository root, with `CARGO_TARGET_DIR` set to bounded
build storage outside source:

```sh
cargo run --locked --manifest-path gates/client-boundary/Cargo.toml -- .
```

Append `android`, `universal` or `all` to select additional clients. The default
is `apple`, so existing Apple build invocations retain their behavior.

The check resolves each selected client's locked Cargo graph with all features. It
rejects any local crate outside the explicit client/transport/wire-contract
allowlist, including renamed server crates. It also rejects known credentialed
service markers in native source. Generic Bluefin discovery protocol calls are
allowed. The tool itself is development tooling and is not a client dependency.
`BuildCore.rs` runs it before producing Apple Rust libraries, and CI runs it.

Apple, Android JNI/Kotlin and Universal Rust/browser sources are registered.
Universal checks include the embedded web player, media worker and vendored HLS
adapter. The removed external browser companion is no longer an input.
Run checks on a stable source candidate; other clients may still be under active
development. This guard does not establish installed platform acceptance. Review
source and final packaged resources as well. A marker scan cannot prove that
arbitrary code never makes a forbidden network call.

Keep credentialed provider adapters and web administration bundles outside these
allowlisted paths. The public catalog's optional HTTP clients acquire keyless
metadata and watch pages. Private provider configuration, credentials and API
request adapters live in the server-owned discovery crate. Shared wire contracts
contain only generic Bluefin types.

The source scan intentionally includes every file beneath the registered client
roots, including files behind disabled features. Moving server code behind a
cfg condition does not exempt it. Cargo's all-features graph independently
rejects an optional feature that pulls a server crate into the native dependency
closure, even when that dependency is renamed. Gate unit fixtures use the same
bounded CARGO_TARGET_DIR required for the check itself.


## Official native YouTube player exception

The Apple client remains a SwiftUI and AVFoundation app. Its official YouTube
player boundary is `apps/bluefin-apple/Sources/YouTubeVideo.swift`: an OS-provided
WKWebView for YouTube's official visible player. This does not admit a web app
shell or a general provider browser. Rust validates the exact video and fresh
authenticated server eligibility before this component is created.

The source gate checks two existing application surfaces separately and rejects
new WebKit or JavaScript-runtime entry points elsewhere. In the named component it requires server admission, the
actual installed bundle identity, the fixed official SDK/embed endpoints,
visible provider controls, user-initiated playback and lifecycle suspension/
disposal. Arbitrary URL loads, HTML/script loaders, extra JavaScript engines and
unreviewed HTTPS origins remain rejected. The exception has positive and
negative regression tests; it does not suppress existing package or server
connector checks. See `docs/YOUTUBE-PLAYER.md` for the provider boundary and
qualification requirements.

## GPUI and Remote

Two existing Swift files contain WebKit for other purposes. The gate pins their
full contents with SHA-256. Adding a new web view, script or origin even in
one of these files requires another review. Changing the filename also fails.
Do not update the pins automatically.

* `GPUIWebHost.swift` serves packaged assets, checks local navigation and
  scopes native messages to the active view. The separate assistant surface
  checks its URL and current account and denies media capture.
* `RemoteView.swift` offers a separately confirmed legacy gateway. Its
  disposable view denies capture and checks the selected main-frame URL
  and response. The native Connect path never sends grants to this view.
  Browser passkey approval uses an OS authentication session.

The Apple and Android all-feature graphs include the exact local native
Remote and Mac capture manifests. The gate checks the package names and
canonical paths, rejects registry substitutions, and scans their source,
the C boundary, the browser approval assets and the shared input decoder.
The Universal client receives no additional dependencies through this rule.
