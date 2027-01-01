# Personal Remote through the system browser

This experimental profile lets the website perform the passkey assertion.
Both apps use the same reviewed Connect link and browser profile. A sender
and a receiver must each approve one live connection. It does not enable
unattended sharing or allow a web login to replace the installation identity.

## Self-hosted qualification

1. Use a trusted HTTPS origin where the owner has already registered a Bluefin
   discoverable passkey with PRF support. The exact origin and credential ID
   participate in derivation. Moving the files to another domain does not
   transfer a passkey. Serve only the four files under [approval](approval)
   at `/remote-approval/`. Serve modules as JavaScript and the index as HTML.
   Require HTTPS, `Cache-Control: no-store`, `Referrer-Policy: no-referrer`
   and a response CSP that includes `frame-ancestors 'none'`. Keep analytics,
   third-party scripts, service worker interception and redirects off this path.
   The origin and the installed app are both trusted software. Review them
   and the updates served there before using a real credential.
2. Visit `/remote-approval/#enroll` directly on that origin. Verify the
   intended personal passkey. Only the public verification key should be
   copied. Compare the full key when preparing each build. Never package a
   PRF result, device seed, QA key or another user's account data.
3. Generate both Apple projects. Follow the [guarded pair build](../../../tools/remote-build.md)
   with the existing development team and the following environment.
   Supply the lowercase hostname and 64 lowercase hexadecimal characters
   printed by the enrollment page through your private build environment.

   ```sh
   unset BLUEFIN_PASSKEY_RP_ID
   export BLUEFIN_APP_PROFILE=personal BLUEFIN_NATIVE_REMOTE=1
   export BLUEFIN_ALLOW_PROVISIONING_UPDATES=0
   export BLUEFIN_REMOTE_BROWSER_DOMAIN BLUEFIN_REMOTE_OWNER_KEY
   ```

   Use the same configuration to check the two signed bundles with
   `python3 tools/verify-remote-apple.py IPHONE_APP CATALYST_APP --browser`.
   The check requires valid signatures and profiles. It checks both pins,
   sandbox and network entitlements, the missing native RP, and absence of
   Associated Domains and Group Activities. This test produces no AASA file.
   A development signature can expire. A successful compile does not verify
   signing, installation, WebAuthn support or permission to capture a screen.
4. Choose an already linked peer in Remote on each device. Select the same
   control and sound permissions, review the Mac's system display selection,
   and review the peer, direction and requested access on each native device.
   Choose **Approve once** and authenticate locally, then check the request
   in each system browser.
   Denial, disconnect, timeout or account change requires a fresh attempt.
   Revoke the Connect link to withdraw the peer's access. Stop old sessions
   and replace both pinned builds when changing the owner credential.

## Personal Team with existing development identifiers

For a development pair whose iPhone app uses a private ID, choose the exact
lowercase reverse-DNS ID already approved on your team. The personal project
uses it for the app and the companion reference. It appends `.watch` and
`.widgets` for those targets. All three must match active profiles. The
Mac ID remains `mov.bluefin.app.mac`. Keep identifiers, temporary build
settings, signing logs and owner details outside the repository.

Before running the same build steps, set `BLUEFIN_REMOTE_IOS_BUNDLE` in
the private build environment. Generate the personal project from
`project-personal.yml`. Keep the domain, owner pin, bundle and team settings
unchanged when invoking the development verifier from the repository root.

```sh
python3 tools/verify-remote-apple.py "$IPHONE_APP" "$CATALYST_APP" --local-browser
```

This separate local check verifies both app signatures against Apple's
trust anchor and the chosen team and identifiers. It requires an active,
exact iOS profile and the same leaf signing certificate on both apps.
When Xcode signs the Mac without a profile, only the exact three sandbox
and networking entitlements are accepted, as permitted by
[Apple TN3125](https://developer.apple.com/documentation/technotes/tn3125-inside-code-signing-provisioning-profiles).
A present Mac profile still has to verify. This mode cannot prepare an
association file, check the production site or authorize distribution.
The two-profile `--browser` mode and native association checks remain separate.

[Personal Team profiles](https://developer.apple.com/help/account/basics/about-your-developer-account)
expire after seven days. Rebuilding and reinstalling may be necessary.
This path does not provide permanent distribution, automatic startup,
or authorization to control a device without its owner's approval.

## Trust boundary

The personal profile pins an Ed25519 verification key derived from the
existing WebAuthn PRF. Domain separation includes the origin, credential ID
and purpose. The website requires a fresh, user-verified assertion for the
hash of the complete request. It validates the client data, RP hash and
user-present and verified flags and uses the PRF result locally. The native
verifier checks the derived signature, not an independently registered
WebAuthn assertion public key. This design relies on the integrity of the
origin and browser, as does the existing local PRF vault. It needs independent
security review before release.

The request includes the pinned owner, ordered installation and certificate
identifiers, connection binding, local role, exact service bits and a fresh
installation nonce. The native application checks the current paired device,
shows the requested rights and requires local owner authentication. Rust
compares the entire reviewed request before accepting a browser answer.
Only a proof for this end and a commitment to the other
end's proof travel back in the OS authentication session. The app checks
the exact callback, request hash and signature and consumes the attempt on
the first answer. The 65-second local deadline bounds approval. It never
limits an active stream. Each side independently proves its role over the
live Connect channel. A library invitation cannot produce either proof.

The browser still needs the original passkey. No cookie, vault key, reusable
grant, separate broker or paid relay travels in the response. No custom callback handler is registered
for arbitrary external links. Backgrounding, browser support for PRF and
Ed25519, real system callbacks, package signing and owner assertions still
require qualification on the intended devices. No automatic fallback changes
the provisioned profile.

[Apple system authentication sessions](https://developer.apple.com/documentation/authenticationservices/aswebauthenticationsession/)
route the authentication callback to the initiating app. Apple's
[native passkey path](https://developer.apple.com/documentation/authenticationservices/supporting-passkeys)
requires the website association. The [WebAuthn PRF extension](https://www.w3.org/TR/webauthn-3/#prf-extension)
must be available for the selected credential.

## Reproduction

From the repository root, run `node apps/bluefin-apple/native-remote/qa/browser.mjs`.
In an admitted build run `cargo test --locked --lib --manifest-path apps/bluefin-apple/native-remote/Cargo.toml browser:: -- --include-ignored`
with Node WebCrypto available. These tests use disposable material. They do
not perform an OS authentication session or use a person's passkey.
