#!/usr/bin/env bash
# Exercise the platform adapters without installing or signing an application.
set -euo pipefail
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
(
    if [[ -n ${BLUEFIN_DESKTOP_LIBS:-} ]]; then
        export LD_LIBRARY_PATH="$BLUEFIN_DESKTOP_LIBS:${LD_LIBRARY_PATH:-}"
        export PKG_CONFIG_PATH="$BLUEFIN_DESKTOP_LIBS:${PKG_CONFIG_PATH:-}"
        export LIBRARY_PATH="$BLUEFIN_DESKTOP_LIBS:${LIBRARY_PATH:-}"
    fi
    export CARGO_TARGET_DIR="$PWD/target/gpui"
    cd apps/bluefin-gpui
    cargo test --locked --features render-tests --lib
)
export CARGO_TARGET_DIR="$PWD/target/universal"
cargo test --locked --manifest-path apps/bluefin-universal/Cargo.toml --no-default-features --lib -- --test-threads=3
cargo check --locked --manifest-path apps/bluefin-apple/rust/Cargo.toml --features iroh-probe,portable-apple-check --lib
CARGO_TARGET_DIR="$PWD/target/wasm" cargo check --locked --manifest-path apps/bluefin-universal/Cargo.toml \
    --no-default-features --lib --target wasm32-unknown-unknown
bin="${ANDROID_NDK_HOME:?}/toolchains/llvm/prebuilt/linux-x86_64/bin"
export CC_aarch64_linux_android="$bin/aarch64-linux-android26-clang"
export CXX_aarch64_linux_android="$bin/aarch64-linux-android26-clang++"
export AR_aarch64_linux_android="$bin/llvm-ar"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$CC_aarch64_linux_android"
CARGO_TARGET_DIR="$PWD/target/mobile" cargo check --locked --target aarch64-linux-android \
    --manifest-path apps/bluefin-android/rust/Cargo.toml --lib
cd apps/bluefin-android
android="${BLUEFIN_RECEIPTS:?}/android"
export ANDROID_USER_HOME="$android/home"
export JAVA_HOME="${BLUEFIN_JAVA_HOME:-${JAVA_HOME:-}}"
"${BLUEFIN_GRADLE:-gradle}" --offline --no-daemon --max-workers 3 --project-cache-dir "$android/cache" \
    -PbluefinBuildDir="$android/output" -PbluefinJniDir="${BLUEFIN_ANDROID_JNI:?}" :app:testDebugUnitTest
python3 - "$android/output/app/test-results/testDebugUnitTest" <<'PY'
from pathlib import Path
import sys
from xml.etree import ElementTree
suites = [ElementTree.parse(p).getroot() for p in Path(sys.argv[1]).glob('TEST-*.xml')]
passed = sum(int(s.attrib['tests']) - int(s.attrib['skipped']) for s in suites)
if not passed or any(int(s.attrib[k]) for s in suites for k in ('errors', 'failures')):
    sys.exit('Missing or unsuccessful Android JVM tests')
print(f'Android JVM tests passed {passed}')
PY
