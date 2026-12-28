# Development iPhone renewal

A signed-in Mac can prepare a replacement copy of Bluefin before the earliest
of the app, watch and widget profiles expires. This is a local development tool
for a single paired iPhone. It opens no network port. Only the local release
process can request a new version. A library share or a Connect peer cannot
trigger an install.

## Enroll

Use the non-root Xcode account that already installed the app. Keep the
matching signed app, trusted minimal Xcode project with the Mobile scheme,
pairing, and private bundle identifiers on the Mac. Check the project and
its build phases before enrolling it for unattended builds. Xcode must have
a valid account and signing key. Run once from the checkout on the Mac.

```sh
umask 077
dir="$HOME/Library/Application Support/Bluefin/PhoneUpdates"
mkdir -p -m 700 "$dir"
cp apps/bluefin-apple/tools/{phone_renewal.py,device_profiles.py,release_bundle.py,issue_phone.applescript} "$dir/"
/usr/bin/python3 -I -B "$dir/phone_renewal.py" enroll "$DEVICE_UUID" "$BUNDLE_ID" "$PROJECT" "$SIGNED_APP"
/usr/bin/python3 -I -B "$dir/phone_renewal.py" enable
```

Enrollment reads the installed build from the paired physical iPhone. The
tool pins the device, team, target identities and entitlements. Replacing an
enrollment requires a separate local decision. Keep the state, signing project,
profiles and signed snapshots private.

## Release and recovery

The per-user LaunchAgent runs at graphical login and every 30 minutes while
the Mac is awake and the session is available. It starts renewal with 72 hours
remaining and retries failed profile requests after three hours. It uses
a generic iOS destination, tries Xcode's command line first and can ask the
signed-in Xcode application to build the dedicated project. The first use of
that fallback can require macOS automation consent. It restores parked
profiles after issuing new ones. It signs a copy and verifies every target
before switching snapshots. Free space and an accessible login keychain
are required.

Run the [paired installer](../../apps/bluefin-apple/README.md#updating-a-paired-device)
on the Mac. Use its signed inventory workflow for a distributed update.
Use the following local commands only for a trusted development build.
For the enrolled device and product, it submits a newer signed app to the
worker before device discovery. It attempts installation immediately. A
queued install reports a nonzero exit until device confirmation. The worker
also accepts a trusted local submission and can report its current state.

```sh
python3 apps/bluefin-apple/tools/install-device.py --local-development "$DEVICE_UUID" "$SIGNED_APP"
# Alternatively, queue a release for background delivery.
/usr/bin/python3 -I -B "$dir/phone_renewal.py" queue "$SIGNED_APP"
# Read the last verified build and Apple's current paired-device tunnel state.
/usr/bin/python3 -I -B "$dir/phone_renewal.py" status
# Read the last result of the scheduled job.
cat "$dir/status.json"
launchctl print "gui/$(id -u)/local.bluefin.phone.renew"
```

The worker checks the distributed release on a private copy, keeps the
previous signed app and binds retries to the original verifier and publisher
pin. Keep those files and the protected checkpoint available at stable paths.
A changed or expired release stops delivery. After an ambiguous install, a
retry checks the actual device build before deciding whether to install again.
Only matching readback allows the worker to record the new checkpoint. If
the worker stopped between recording and saving local state, reconcile both
records against the physical device before continuing.

To abandon a pending signed update, first establish that no installation is
still running. Run `phone_renewal.py cancel-release` with the isolated Python
invocation above. This requires a live readback of the previous build and
verifies the previous snapshot. It restores normal renewal without installing
anything. It preserves the release checkpoint and reservation. Follow the
paired installer recovery instructions before submitting a new release.

The agent never scans developer builds or downloads arbitrary executables.
Use a higher build number for new code. The Mac retries pending deliveries
without an unlock precondition. It checks the pairing, reads the installed
build, installs in place using CoreDevice and checks the resulting build.
A missing app, changed pairing, unexpected version or changed entitlements
requires local review. A status of current describes the retained signed
copy. It does not poll the phone. A status of confirmed requires matching device readback. The expiry comes from the
signed copy on the Mac.

The read-only `status` command asks CoreDevice for its list of paired devices.
It checks the enrolled hardware identity and reports only the Apple tunnel
state, build numbers, timestamps and queue flags. A remembered transport such
as a previous local network connection does not count as a live tunnel. A
connected tunnel alone cannot identify cellular service or confirm an install.
An absent expiry for an older enrollment means the worker has no independent
record of that expiry. The command never submits a package or requests a
device connection.

To stop automatic installs, unload the agent and move the plist out of the
LaunchAgents directory. Retain private state for recovery.

```sh
launchctl bootout "gui/$(id -u)/local.bluefin.phone.renew"
mv "$HOME/Library/LaunchAgents/local.bluefin.phone.renew.plist" "$dir/"
```

## Installation boundary

[Personal Team profiles](https://developer.apple.com/help/account/basics/about-your-developer-account/)
last seven days. The installed copy keeps its original expiry until installation
succeeds. Being able to sign while the phone is away does not guarantee
delivery. Apple documents [paired device connections in Xcode](https://developer.apple.com/documentation/xcode/managing-your-simulated-and-physical-devices-in-device-hub/).
A locked phone may still require first unlock after reboot or additional
approval from iOS. [Connect package staging](connect-updates.md) has its own
authorization and cannot install a native iOS app. Verify any remote route
with Wi-Fi disabled on the phone, no cable or substitute VPN, an observed
transfer, a successful platform installation and an independent device
readback before calling it cellular delivery.


## Testing away from the Mac

Keep router port mappings disabled. Leave the iPhone VPN settings unchanged.
Bluefin uses [iroh NAT traversal](https://docs.iroh.computer/concepts/nat-traversal)
for its own authenticated streams. The [built-in IKEv2 client](https://support.apple.com/guide/deployment/ikev2-settings-dep4ce9487d/web)
requires a VPN server address. It has no option to dial an iroh endpoint ID.
An app running in the foreground also cannot promise persistent system
connectivity through [iOS suspension](https://developer.apple.com/forums/thread/685525).

To measure reachability without scheduling a later install, keep the device off
Wi-Fi and unplugged and check `status` on the signing Mac. If the Apple tunnel
is disconnected, a staged update or a successful Connect request does not
resolve that condition. Keep the signing receipt, transport observations and
live installation readback separate. Do not submit any release to the scheduled worker for a
cellular-only trial, since it retries opportunistically when the device returns.
