#!/usr/bin/env bash
# Runs a program on Linux with a Vulkan layer (lose.c) that says its graphics device is lost when told, as a driver that resets
# does, for what the app does then (patch 189). It needs a C compiler and Vulkan's headers (libvulkan-dev).
#
#   bash scripts/loseDevice/run.sh /tmp/lose target/release/althar-native
#   touch /tmp/lose   # loses the device there is now, once; again loses the one made after
#
# The layer says each device made and lost on stderr. Every way of drawing by Vulkan goes by it, Mesa's lavapipe too.
set -euo pipefail
trigger="$1"
shift
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
layer="$(mktemp -d)"
trap 'rm -rf "$layer"' EXIT
cc -shared -fPIC -O1 -o "$layer/liblose.so" "$here/lose.c"
cat > "$layer/lose.json" <<JSON
{"file_format_version":"1.0.0","layer":{"name":"VK_LAYER_ALTHAR_lose","type":"GLOBAL","library_path":"$layer/liblose.so",
"api_version":"1.3.0","implementation_version":"1","description":"loses the device",
"functions":{"vkGetInstanceProcAddr":"lose_gipa","vkGetDeviceProcAddr":"lose_gdpa"}}}
JSON
VK_LAYER_PATH="$layer" VK_INSTANCE_LAYERS=VK_LAYER_ALTHAR_lose LOSE_DEVICE="$trigger" "$@"
