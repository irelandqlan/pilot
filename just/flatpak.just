# Pilot Flatpak packaging & bundle recipes.

set working-directory := '..'

[private]
default:
    @just --list flatpak

manifest := 'io.github.irelandqlan.Pilot.yml'
app_id := 'io.github.irelandqlan.Pilot'

# Build and install Flatpak package locally
build:
    echo "==> Building and installing Flatpak package locally..."
    flatpak-builder --disable-rofiles-fuse --force-clean --user --install build/flatpak {{manifest}}

# Build standalone .flatpak bundle in dist/
bundle:
    #!/usr/bin/env bash
    set -euo pipefail
    version=$(grep '^version =' Cargo.toml | head -n1 | cut -d'"' -f2)
    mkdir -p dist build/flatpak-repo
    echo "==> Building Flatpak ostree repository..."
    flatpak-builder --disable-rofiles-fuse --force-clean --repo=build/flatpak-repo build/flatpak {{manifest}}
    echo "==> Creating standalone bundle dist/pilot-v${version}.flatpak..."
    flatpak build-bundle build/flatpak-repo "dist/pilot-v${version}.flatpak" {{app_id}} master
    echo "Flatpak bundle ready at dist/pilot-v${version}.flatpak"

# Run the installed Flatpak package
run *args:
    echo "==> Running Flatpak application {{app_id}}..."
    flatpak run {{app_id}} {{args}}
