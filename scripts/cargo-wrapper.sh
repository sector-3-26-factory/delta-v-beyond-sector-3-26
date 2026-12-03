#!/bin/sh
# AGENTS: before modifying this file, read AGENTS.md at the repository root.
# Wrapper around /usr/local/cargo/bin/cargo.
#
# Bevy tests that use WinitPlugin (any test with `harness = false` in
# Cargo.toml) require a virtual display. This wrapper automatically runs
# `cargo test` under `xvfb-run -a` so agents don't have to remember to do
# it manually. All other cargo subcommands are passed through unchanged.
#
# Stored in scripts/ (version-controlled) and symlinked into
# /home/vscode/.local/bin/cargo by the devcontainer Dockerfile so it
# survives container rebuilds.

REAL_CARGO="/usr/local/cargo/bin/cargo"

# Detect whether the first argument is a `test` subcommand.
is_test=0
if [ "$#" -gt 0 ]; then
    case "$1" in
        test) is_test=1 ;;
    esac
fi

if [ "$is_test" -eq 1 ]; then
    exec xvfb-run -a "$REAL_CARGO" "$@"
else
    exec "$REAL_CARGO" "$@"
fi
