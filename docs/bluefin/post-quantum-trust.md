# Connect, Identity and release trust

A device can keep its existing passkey and paired endpoint. A shared library
can serve another account. Sharing it gives the recipient no account,
device-management or Remote permissions. A relay is just a route.

## Migration and operator checks

1. Keep the existing account journals, device keys, recovery kits and trusted
   checkpoints. A missing checkpoint requires recovery. Never create a fresh
   owner during a retry. The native account ledger tracks separate member,
   installation and offline recovery keys. Use its enrollment and recovery
   ceremonies to migrate an existing identity with the owner present. A
   passkey login alone cannot safely seed a new root for an existing account.
2. Upgrade the participants of a library link together. Registration writes
   require the enrollment proof and a paired installation signature over the
   same request and live channel. Older writers must upgrade. Existing links
   and read-only discovery can remain in place.
3. Configure the native owner review surface **before** enabling protected
   changes. The Unix host accepts one JSON request per connection on
   `BLUEFIN_LOCAL_CONNECT_SOCKET` in an owner-only directory. The process
   checks the local peer's OS identity. Finish writing the command before
   reading the response. Alternatively start a foreground server with
   `BLUEFIN_NATIVE_REVIEW_CONSOLE=1` and an interactive terminal for input
   and error output. Never expose these controls on the network.
4. Check a device change with an authenticated session. HTTP 428 returns a
   comparison ID. On the trusted host, check the account, action, recipient
   and ID. Decline ambiguous requests. Approve only the intended change.
   Repeat the identical request in that session within two minutes of
   issuance. A successful retry consumes the approval even if a subsequent
   business rule rejects the action. Restarting the host clears the inbox.
5. Test with a second account. A library grant must still allow its specified
   reads. Device control and Remote must remain unavailable to that account.

On a headless Unix host, run `python3 scripts/bluefin-link-account.py --review`
in an interactive terminal as the service owner with the same socket setting.
Verify the displayed request and enter `approve <id>` or `deny <id>` using the
full ID. Return cancels without changing any permissions.

| Operation | Local socket | Console |
|---|---|---|
| Inspect | `{"action":"pendingApprovals"}` | `list` |
| Allow once | `{"action":"approveRequest","id":"<id>"}` | `approve <id>` |
| Decline | `{"action":"denyRequest","id":"<id>"}` | `deny <id>` |

For managed web pairing, the host validates the WebAuthn result before
requesting approval. Compare the six-character code on the pairing screen
and the longer approval ID. Use **Check approval** in the same page to retry
the exact assertion. This covers passkey registration and sign-in that pairs
a new device through this endpoint. It leaves existing sessions intact.

The production API router applies this check to account settings changes,
mesh invitations, signup decisions, library access approval and withdrawal,
device scans, management commands and administrator removal of mesh devices.
It uses authenticated session state and the exact request bytes. Client labels
cannot exempt a request. Status, refresh, network-change notifications and
ordinary playback need no new approval. Without a reviewer the protected
writes cannot complete. Limit pending requests to eight per account and 64
per host. The comparison ID alone has no authority.

Native account integrations can call `request_review`, send the public review
to the enrolled administrator, and use `redeem` under the current authorization
snapshot. The reviewer verifies the membership head. The owner checks the
exact connection, scope, grant generation, time and payload again. An
administrator cannot use this operation to replace the root or a quorum.
The server HTTP inbox uses its own native installation key. It does not
establish an enrolled membership for legacy accounts.

## Signing and verifying releases

Build the trusted companion from a reviewed revision.

```sh
cargo build --locked --release -p mesh-connect --features update-host --bin bluefin-connect-update
```

Use a distinct offline signing seed for each product and channel. Provide
exactly 32 random bytes through a protected file descriptor on an offline
signer. Keep this input out of the repository, CI, client, update transport
and deployed site. The shell variables below refer to paths, never key bytes.
Transfer only the public fingerprint to the deployment owner through a
separate authenticated provisioning step. Keep the verifier, pin and state
outside the candidate and writable only by the trusted operator.

```sh
"$TOOL" publisher-pin < "$OFFLINE_SEED" > "$PIN"
"$TOOL" sign "$PLATFORM" "$BUILD" "$EXPIRES" "$PACKAGE" < "$OFFLINE_SEED" > "$SIGNATURE"
```

The platform is one of `ios`, `tvos`, `macos`, `visionos`, `watchos`, `android`,
`linux`, `windows`, `server`, `smart_tv` or `web`. Use a positive installed
build and a strictly larger new build. Expiration is exclusive Unix time
in seconds, at most 30 days from signing. The manifest covers platform,
build, length, digest, lifetime, format version and publisher. Verification
requires ML-DSA-65 and Ed25519. Platform package signing still applies.

Initialize the local checkpoint once from an independently confirmed current
build. Use a separate protected state file per product, channel and platform.

```sh
"$TOOL" initialize "$PLATFORM" "$INSTALLED" "$PIN" "$STATE"
```

Before installation, check the exact staged package against the observed
installed version and the local checkpoint. Keep the staged bytes immutable
and serialize deployment. After successful installation and readback, record
the new floor with the **previous** observed build as the compare value.

```sh
"$TOOL" check "$PLATFORM" "$INSTALLED" "$PIN" "$SIGNATURE" "$PACKAGE" "$STATE"
# Install and independently confirm the new build before recording it.
"$TOOL" record "$PLATFORM" "$INSTALLED" "$PIN" "$SIGNATURE" "$PACKAGE" "$STATE"
```

Both commands verify the package. A concurrent change, missing state or
mismatched installed version stops the operation. Recover the checkpoint
from trusted records after interrupted deployment. Do not auto-initialize
or accept the offered build as the floor. Protect the independent installed
version against restoration of an older database. The stateless `verify`
command is for diagnostics. The transfer commands `offer` and `stage` require
the local owner pipe, authorized peers and the signed manifest. They transfer
at most 512 MiB and never launch the result. See the
[owner approval and staging protocol](connect-updates.md) and
[enrolled iPhone worker](phone-renewal.md) for delivery boundaries.

For iOS and tvOS, the [paired installer](../../apps/bluefin-apple/README.md#updating-a-paired-device)
verifies a private copy of the final bundle before CoreDevice receives it.
Update local Xcode development jobs to select `--local-development` explicitly.
Distributed updates require the release inputs and retain a pending reservation
until independent readback and checkpoint advancement.

## Static site

Run the [web qualification steps](../../apps/bluefin-gpui/site/README.md)
and [Forge suites](../../gates/PROOFS.md) on the candidate. For this
channel use `PLATFORM=web` and a fresh inventory file as `PACKAGE`.

```sh
CHECK=apps/bluefin-gpui/site/check-release.py
python3 -B "$CHECK" --signing-input "$PACKAGE" "$SITE"
# Sign the inventory offline with the web publisher as above.
python3 -B "$CHECK" --verifier "$TOOL" --installed "$INSTALLED" --publisher-pin "$PIN" --signature "$SIGNATURE" --state "$STATE" "$SITE"
```

After publication and independent byte-for-byte readback, repeat the final
command with `--record`. Local packaging uses `--preflight` only. That step
does not authorize publication. The inventory includes every file name, size
and SHA-256 digest. Linked entries are refused.

## Evidence boundary

The Connect Forge suite checks authorization predicates, both-signature
acceptance, release and review lifetimes and a bounded concurrency model.
The archive check matches covered source files. Neither proves the full
cryptographic implementation, compiler output, platform keystore or device
state. The native and WebAssembly builds share verification code. Each
installer must still supply its independently provisioned pin and installed
version. The website publication check cannot authenticate a browser's
initial download independently of its web trust store. Platform passkeys,
public certificate chains and OS code signing can still use classical
algorithms. Browser-hosted Remote still depends on its local host key and
personal passkey check. Require a separately trusted native host for an
independent confirmation boundary.
