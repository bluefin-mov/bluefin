#!/usr/bin/env bash
# Test the server from this source revision with new identities and private
# loopback state only. Keep the executable and its digest outside the checkout.
set -euo pipefail
umask 077
out="${BLUEFIN_RECEIPTS:?}/candidate"
mkdir "$out"
unset BLUEFIN_TEST_RELAY_URL
export CARGO_TARGET_DIR="$PWD/target/ci-process" CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
# Keep the Unix socket path within sockaddr_un even on a long build mount.
export TMPDIR=/tmp
export BLUEFIN_TEST_FFMPEG="${BLUEFIN_TEST_FFMPEG:-$(command -v ffmpeg)}"
export BLUEFIN_TEST_FFPROBE="${BLUEFIN_TEST_FFPROBE:-$(command -v ffprobe)}"
test -x "$BLUEFIN_TEST_FFMPEG" && test -x "$BLUEFIN_TEST_FFPROBE" || exit 1
cargo build --locked --bin ferrofin-server -p ferrofin-server \
    --message-format json-render-diagnostics >"$out/build.jsonl"
python3 - "$out" <<'PY'
import json
from pathlib import Path
import shutil
import sys

out = Path(sys.argv[1])
with (out / 'build.jsonl').open() as lines:
    [binary] = [Path(r['executable']) for r in map(json.loads, lines)
                if r.get('executable') and r['target']['name'] == 'ferrofin-server']
shutil.copy2(binary, out / 'server')
PY
export BLUEFIN_TEST_SERVER_BINARY="$out/server"
sha256sum "$BLUEFIN_TEST_SERVER_BINARY" | tee "$out/server.sha256"
read -r BLUEFIN_TEST_SERVER_SHA256 _ < "$out/server.sha256"
export BLUEFIN_TEST_SERVER_SHA256
for name in \
    actual_binary_device_approval_enrolls_and_recovers_without_passkey_profile \
    actual_binary_native_connect_enrolls_and_recovers_over_pq \
    actual_binary_restore_retires_old_mesh_authority \
    receiver::actual_binary_receiver_isolates_public_http_and_retires_idle_browser \
    standalone_peer::actual_binary_standalone_pairing_preserves_library_identity_and_requires_admin \
    local_owner::actual_binary_local_owner_shares_only_selected_existing_library_with_linked_peer \
    delegated::actual_binary_delegated_viewing_is_isolated_and_revocable
do
    options=()
    if [[ $name == actual_binary_device_approval_enrolls_and_recovers_without_passkey_profile ]]; then
        options=(--show-output)
    fi
    cargo test --locked -p ferrofin-api --test mesh_restore_process -- --ignored --exact "$name" "${options[@]}" \
        | tee "$out/$name.log"
    grep -Fxq "test $name ... ok" "$out/$name.log"
done
sha256sum --check "$out/server.sha256"
