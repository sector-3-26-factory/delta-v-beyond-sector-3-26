#!/bin/sh
# AGENTS: before modifying this file, read AGENTS.md at the repository root.
# Run Delta-V with the discrete NVIDIA GPU.
#
# Usage: ./scripts/run-with-nvidia.sh [world]
#
# Prerequisites (run once per session on the host):
#   xhost +local:
#   NVIDIA container toolkit configured so /dev/nvidia* devices are
#   passed into the devcontainer (--gpus all in docker run).
#
# Environment:
#   - DISPLAY=:0 (X11 forwarding to host)
#   - WAYLAND_DISPLAY unset (force X11, not Wayland)
#   - XDG_RUNTIME_DIR=/tmp/xvfb-run (required by Vulkan/wgpu)
#   - VK_ICD_FILENAMES pointing at the host-mounted NVIDIA ICD
#   - GPU device permissions fixed via sudo chmod 666 /dev/dri/renderD*

set -eu

cd "$(dirname "$0")/.."

WORLD="${1:-solar-system}"
XDG_RUNTIME_DIR="/tmp/xvfb-run"

mkdir -p "$XDG_RUNTIME_DIR"
chmod 700 "$XDG_RUNTIME_DIR"

# Fix GPU device permissions (needed each container start)
sudo chmod 666 /dev/dri/renderD128 /dev/dri/renderD129 /dev/dri/card1 /dev/dri/card2 2>/dev/null || true

# The NVIDIA ICD JSON references libGLX_nvidia.so.0, but only the versioned
# .so.620.70.06 is mounted from the host. Create the symlink so the loader
# can find it.
if [ ! -e /usr/lib/x86_64-linux-gnu/libGLX_nvidia.so.0 ]; then
    sudo ln -sf libGLX_nvidia.so.620.70.06 /usr/lib/x86_64-linux-gnu/libGLX_nvidia.so.0 2>/dev/null || true
fi

exec env -u WAYLAND_DISPLAY \
    XDG_RUNTIME_DIR="$XDG_RUNTIME_DIR" \
    VK_ICD_FILENAMES="/usr/share/vulkan/icd.d/nvidia_icd.json" \
    cargo run --bin delta-v -- --world "$WORLD"
