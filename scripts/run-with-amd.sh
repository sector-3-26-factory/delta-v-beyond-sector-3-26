#!/bin/sh
# AGENTS: before modifying this file, read AGENTS.md at the repository root.
# Run Delta-V with the integrated AMD GPU.
#
# Usage: ./scripts/run-with-amd.sh [world]
#
# Prerequisites (run once per session on the host):
#   xhost +local:
#
# Environment:
#   - DISPLAY=:0 (X11 forwarding to host)
#   - WAYLAND_DISPLAY unset (force X11, not Wayland)
#   - XDG_RUNTIME_DIR=/tmp/xvfb-run (required by Vulkan/wgpu)
#   - VK_ICD_FILENAMES pointing at the host-mounted AMD/Mesa ICD
#   - GPU device permissions fixed via sudo chmod 666 /dev/dri/renderD*

set -eu

cd "$(dirname "$0")/.."

WORLD="${1:-solar-system}"
XDG_RUNTIME_DIR="/tmp/xvfb-run"

mkdir -p "$XDG_RUNTIME_DIR"
chmod 700 "$XDG_RUNTIME_DIR"

# Fix GPU device permissions (needed each container start)
sudo chmod 666 /dev/dri/renderD128 /dev/dri/renderD129 /dev/dri/card1 /dev/dri/card2 2>/dev/null || true

exec env -u WAYLAND_DISPLAY \
    XDG_RUNTIME_DIR="$XDG_RUNTIME_DIR" \
    VK_ICD_FILENAMES="/usr/share/vulkan/icd.d/radeon_icd.x86_64.json" \
    cargo run --bin delta-v -- --world "$WORLD"
