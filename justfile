# Pilot justfile
# Daily development recipes + modular packaging, release, and service workflows.

mod flatpak 'just/flatpak.just'
mod service 'just/service.just'
mod release 'just/release.just'

# List available recipes and submodules
default:
    @just --list --list-submodules

# ── Daily Development ────────────────────────────────────────────────────────

# Run Pilot locally with cargo
run *args:
    cargo run -- {{args}}

# Fast compiler syntax and type check
check:
    cargo check

# Run all cargo unit tests
test:
    cargo test

# Build optimized native release binary
build:
    cargo build --release

# Clean build artifacts, temporary caches, and packaging outputs
clean:
    #!/usr/bin/env bash
    set -euo pipefail
    rm -rf build dist target/release target/debug .flatpak-builder
    find . -type d -name "__pycache__" -exec rm -rf {} + 2>/dev/null || true
    echo "Cleaned build directories, packaging outputs, and caches."

# Safely pull latest commits with rebase on the current branch
sync:
    git pull --rebase origin $(git rev-parse --abbrev-ref HEAD)
