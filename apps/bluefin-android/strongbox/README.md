# Physical StrongBox journal checks

Use two owned disposable physical Android 12 or later devices with StrongBox.
The debug-only target `org.bluefin.android.strongbox` compiles the client's
`MeshVault.kt` and `MeshRecord.kt` under its own UID. It has no network
permission, account code, backup or JNI. Use only the two fixture APKs.
Never supply a client journal, grant, account or key.

From the Android project, with the [Android build tools](../../../docs/bluefin/android.md#build-and-integration)
and dependencies available, build without connecting a device.

```sh
gradle --offline --no-daemon --max-workers 2 --project-cache-dir "$ANDROID_BUILD/cache" \
    -PbluefinBuildDir="$ANDROID_BUILD/output" -PbluefinStrongBoxTests=true \
    :strongbox:assembleDebug :strongbox:assembleDebugAndroidTest
```

Under `$ANDROID_BUILD/output/strongbox/outputs/apk`, use the same
`debug/strongbox-debug.apk` and `androidTest/debug/strongbox-debug-androidTest.apk`
on both devices. Record their SHA-256 digests and the source revision privately.
Use a runner that retains the final instrumentation result bundle. The component
is `org.bluefin.android.strongbox.test/androidx.test.runner.AndroidJUnitRunner`.
Set `bluefinDisposableDevice=true` on both runs. Use the `class` filter below
and run tests serially.

1. On the original device select `org.bluefin.android.StrongBoxJournalTest`.
   Require all five tests to pass. They check v1 rotation with the exact
   revision, pending request and session, stale writes, legacy retirement,
   refusal of a non-StrongBox alias, a decrypt-only hardware key refusing
   encryption, interrupted directory sync and loss of the published key.
   Copy only `bluefinReplacementJournal` and `bluefinJournalSha256` from the
   final results. They contain a synthetic encrypted v2 snapshot and its digest.
2. On the second device select `org.bluefin.android.StrongBoxReplacementTest`.
   Pass those two unchanged values as instrumentation arguments. Require one
   passing test and the same digest in the results. Reading or overwriting the
   snapshot must fail both without a key and with a new StrongBox key under
   the same alias. The retained bytes and the new journal must both survive.

Each run requires a generated, nonexportable 256-bit key with
`KeyInfo.securityLevel == SECURITY_LEVEL_STRONGBOX`. The fixture refuses
existing aliases and cleans up its own files and keys. If interrupted, remove
only the two disposable fixture packages before retrying. Missing hardware,
skips, incomplete results and a repeated run on one device cannot qualify
physical replacement. The operator must verify that the devices are distinct.
These tests exercise local key custody. Account recovery and backup restoration
through the full client need separate qualification.
