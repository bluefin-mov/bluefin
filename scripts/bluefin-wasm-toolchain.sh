#!/bin/sh
# Source from a maintained WASM build driver after setting CARGO_TARGET_DIR.
# The upstream cc build dependency accepts these target-specific tool variables.
# Keep host/native archiving untouched.
if [ "$(uname -s)" = Darwin ]; then
    bluefin_rustc=${RUSTC:-rustc}
    bluefin_host=$("$bluefin_rustc" -vV | sed -n 's/^host: //p')
    bluefin_sysroot=$("$bluefin_rustc" --print sysroot)
    bluefin_llvm_ar="$bluefin_sysroot/lib/rustlib/$bluefin_host/bin/llvm-ar"
    if [ ! -x "$bluefin_llvm_ar" ]; then
        echo "Install the llvm-tools component for the selected Rust toolchain." >&2
        return 2
    fi
    : "${CARGO_TARGET_DIR:?Set the external Cargo target directory}"
    bluefin_tools="$CARGO_TARGET_DIR/.bluefin-wasm-tools"
    mkdir -p "$bluefin_tools"
    # LLVM selects ranlib behavior from its argv[0].
    if [ -e "$bluefin_tools/llvm-ranlib" ] || [ -L "$bluefin_tools/llvm-ranlib" ]; then
        if [ "$(readlink "$bluefin_tools/llvm-ranlib")" != "$bluefin_llvm_ar" ]; then
            echo "The retained WASM ranlib belongs to a different toolchain." >&2
            return 2
        fi
    else
        ln -s "$bluefin_llvm_ar" "$bluefin_tools/llvm-ranlib"
    fi
    export AR_wasm32_unknown_unknown="$bluefin_llvm_ar"
    export RANLIB_wasm32_unknown_unknown="$bluefin_tools/llvm-ranlib"
fi
