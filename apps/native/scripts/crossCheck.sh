#!/bin/bash
# Type-checks the native app for macOS or Windows from Linux, so a branch of code nobody here can run is at least known to
# compile before a run on that system's own runner, which costs far more:
#
#   scripts/crossCheck.sh mac -p althar-shell -p althar-native --all-targets
#   scripts/crossCheck.sh windows -p althar-native --all-targets --features test-hooks
#
# What follows the system goes to `cargo check` (`CARGO_VERB=clippy` lints instead). It needs, once:
#
#   rustup target add aarch64-apple-darwin x86_64-pc-windows-gnu
#   pip install ziglang                      # a C compiler with macOS' headers, for the crates with C in them
#   apt-get install gcc-mingw-w64-x86-64 g++-mingw-w64-x86-64
#
# It builds in a folder of its own (target/cross), and says nothing of linking, nor of anything that runs. Not for the web helper,
# whose CEF wrapper is built with each system's own CMake.
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}/cross"
system="${1:?mac or windows}"
shift
verb="${CARGO_VERB:-check}"

case "$system" in
  windows)
    exec cargo "$verb" --target x86_64-pc-windows-gnu "$@"
    ;;
  mac)
    zig="$(python3 -c 'import os, ziglang; print(os.path.join(os.path.dirname(ziglang.__file__), "zig"))')"
    tools="$CARGO_TARGET_DIR/zig"
    mkdir -p "$tools"
    # Zig names the target its own way, and refuses Apple's: what the crates' build scripts say of it is left out.
    for tool in cc c++; do
      cat > "$tools/$tool" <<TOOL
#!/bin/bash
kept=()
for given in "\$@"; do
  case "\$given" in --target=* | -mmacosx-version-min=* | -arch | arm64) ;; *) kept+=("\$given") ;; esac
done
exec "$zig" $tool -target aarch64-macos "\${kept[@]}"
TOOL
    done
    printf '#!/bin/bash\nexec "%s" ar "$@"\n' "$zig" > "$tools/ar"
    chmod +x "$tools"/*
    export CC_aarch64_apple_darwin="$tools/cc" CXX_aarch64_apple_darwin="$tools/c++" AR_aarch64_apple_darwin="$tools/ar"
    # Never read, but without it the build scripts ask xcrun for one.
    export SDKROOT=/nonexistent
    # GPUI's build script writes its Metal shaders only on a Mac, and the crate includes them: an empty file stands in for them
    # once the script has made its folder, which the first check does as it fails.
    shaders() {
      local out made=1
      for out in "$CARGO_TARGET_DIR"/aarch64-apple-darwin/debug/build/gpui_platform_apple/*/out; do
        if [ -d "$out" ] && [ ! -e "$out/stitched_shaders.metal" ]; then
          touch "$out/stitched_shaders.metal"
          made=0
        fi
      done
      return $made
    }
    shaders || true
    cargo "$verb" --target aarch64-apple-darwin "$@" && exit 0
    if shaders; then exec cargo "$verb" --target aarch64-apple-darwin "$@"; fi
    exit 1
    ;;
  *)
    echo "mac or windows, not $system" >&2
    exit 2
    ;;
esac
