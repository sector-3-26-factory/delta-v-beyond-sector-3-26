# Dev container for Delta-V beyond Sector 3.26
#
# Provides a reproducible Linux build environment with all system libraries
# Bevy needs (audio, input, windowing, Vulkan). The Rust toolchain version
# is managed dynamically via `rust-toolchain.toml` at the repository root so
# Rust or Bevy updates do not require rebuilding the container image.

FROM mcr.microsoft.com/devcontainers/rust:1-bookworm

ARG DEBIAN_FRONTEND=noninteractive

# System dependencies required by Bevy on Linux.
#
# Build-time (-dev packages provide headers + .so symlinks):
#  - libasound2-dev        : ALSA, audio
#  - libasound2-plugins    : ALSA-PulseAudio bridge modules
#  - libpulse-dev          : PulseAudio client library
#  - libudev-dev           : gamepad / input hotplug
#  - libwayland-dev        : Wayland windowing
#  - libxkbcommon-dev      : keyboard handling (Wayland + X11) core
#  - libxkbcommon-x11-dev  : X11 backend for xkbcommon
#  - libx11-dev, libxi-dev,
#    libxcursor-dev,
#    libxrandr-dev,
#    libxinerama-dev       : X11 windowing + input
#  - libxcb1-dev,
#    libxcb-render0-dev,
#    libxcb-shape0-dev,
#    libxcb-xfixes0-dev    : XCB bits some winit/wgpu paths need
#  - libvulkan-dev         : Vulkan loader headers
#
# Runtime / drivers:
#  - libpulse0             : PulseAudio client library (runtime)
#  - libvulkan1            : Vulkan loader runtime
#  - mesa-vulkan-drivers   : Vulkan ICD for AMD/Intel HW + software rendering (llvmpipe/lavapipe)
#  - libgl1, libglx-mesa0,
#    libegl1               : OpenGL / GLX / EGL runtime libraries
#  - vulkan-tools          : `vulkaninfo` for debugging
#  (NVIDIA runtime libraries are bind-mounted from the host via devcontainer.json.)
#
# Testing:
#  - xvfb                  : Virtual framebuffer for headless testing
#
# Tooling:
#  - pkg-config            : build glue
#  - mold                  : fast linker (recommended by Bevy)
#  - clang                 : required by some -sys crates
RUN apt-get update && apt-get install -y --no-install-recommends \
        pkg-config \
        clang \
        mold \
        libasound2-dev \
        libasound2-plugins \
        libpulse-dev \
        libpulse0 \
        libudev-dev \
        libwayland-dev \
        libxkbcommon-dev \
        libxkbcommon-x11-dev \
        libx11-dev \
        libxi-dev \
        libxcursor-dev \
        libxrandr-dev \
        libxinerama-dev \
        libxcb1-dev \
        libxcb-render0-dev \
        libxcb-shape0-dev \
        libxcb-xfixes0-dev \
        libvulkan-dev \
        libvulkan1 \
        mesa-vulkan-drivers \
        libgl1 \
        libglx-mesa0 \
        libegl1 \
        vulkan-tools \
        ca-certificates \
        python3-pip \
        npm \
        xvfb \
        xauth \
    && rm -rf /var/lib/apt/lists/*

# Configure ALSA to use PulseAudio as the default audio output.
# This allows Bevy's cpal/rodio to route audio through the PulseAudio socket
# mounted from the host. Without this, ALSA cannot find any audio devices.
RUN echo 'pcm.!default { type pulse }' > /etc/asound.conf && \
    echo 'ctl.!default { type pulse }' >> /etc/asound.conf

# Prepare /home/vscode/.local/bin on PATH and ensure vscode owns Rust dirs.
# The cargo symlink to /workspaces/delta-v/scripts/cargo-wrapper.sh is set
# after container start once the workspace is mounted.
RUN mkdir -p /home/vscode/.local/bin && \
    chown -R vscode:vscode /home/vscode/.local /usr/local/rustup /usr/local/cargo

# Pre-install useful cargo subcommands for the workflow.
# (Kept minimal; add more on demand to keep image size reasonable.)
USER vscode
RUN rustup component add rustfmt clippy && \
    cargo install cargo-sweep && \
    cargo install cargo-deny && \
    cargo install tokei

# Install Python dependencies for mesh processing scripts (calc_mesh_bounds.py, etc.)
RUN pip install --break-system-packages numpy trimesh