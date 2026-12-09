#!/usr/bin/env bash
# Pilot Packaging Utility
# Handles Flatpak (Bundle, Install, Run) and Native development run targets.

set -euo pipefail

usage() {
    local code="${1:-0}"
    cat << 'EOF'
Usage: just pkg flatpak <subcommand>

Flatpak targets:
  just pkg flatpak install  Build and install Flatpak package locally into user environment
  just pkg flatpak bundle   Build standalone .flatpak ostree bundle in dist/

Run targets:
  just run native           Launch native development GUI with cargo
  just run flatpak          Launch installed Flatpak application
EOF
    exit "$code"
}

# --- Flatpak Subcommands ---

cmd_flatpak_install() {
    echo "==> Building and installing Flatpak package locally..."
    flatpak-builder --disable-rofiles-fuse --force-clean --user --install build/flatpak io.github.irelandqlan.Pilot.yml
}

cmd_flatpak_bundle() {
    local version
    version=$(grep '^version =' Cargo.toml | head -n1 | cut -d'"' -f2)
    mkdir -p dist build/flatpak-repo
    echo "==> Building Flatpak ostree repository..."
    flatpak-builder --disable-rofiles-fuse --force-clean --repo=build/flatpak-repo build/flatpak io.github.irelandqlan.Pilot.yml
    echo "==> Creating standalone bundle dist/pilot-v${version}.flatpak..."
    flatpak build-bundle build/flatpak-repo "dist/pilot-v${version}.flatpak" io.github.irelandqlan.Pilot master
    echo "Flatpak bundle ready at dist/pilot-v${version}.flatpak"
}

cmd_flatpak_run() {
    echo "==> Running Flatpak application io.github.irelandqlan.Pilot..."
    flatpak run io.github.irelandqlan.Pilot "$@"
}

# --- Dispatcher ---

TARGET="${1:-help}"
shift || true
ACTION="${1:-}"
if [ -n "$ACTION" ]; then
    shift || true
fi

case "$TARGET" in
    flatpak)
        case "$ACTION" in
            bundle)        cmd_flatpak_bundle ;;
            install|"")    cmd_flatpak_install ;;
            run)           cmd_flatpak_run "$@" ;;
            help|--help|-h) usage ;;
            *)
                echo "Error: Unknown flatpak action: $ACTION"
                usage 1
                ;;
        esac
        ;;
    bundle)   cmd_flatpak_bundle ;;
    install)  cmd_flatpak_install ;;
    run)      cmd_flatpak_run "$@" ;;
    help|--help|-h)
        usage
        ;;
    *)
        echo "Error: Unknown packaging target: $TARGET"
        usage 1
        ;;
esac
