# Pilot release & branch management recipes.

set working-directory := '..'

[private]
default:
    @just --list release

# Safely merge develop into master and push
sync:
    #!/usr/bin/env bash
    set -euo pipefail

    echo "==> Checking git working directory..."
    if ! git diff-index --quiet HEAD --; then
        echo "Error: You have uncommitted changes. Please commit or stash them before merging."
        exit 1
    fi

    echo "==> Running tests before merge..."
    cargo test --quiet

    if git remote | grep -q origin; then
        echo "==> Fetching latest changes from GitHub..."
        git fetch origin || true
    fi

    echo "==> Switching to master..."
    git checkout master
    if git remote | grep -q origin; then
        git pull --rebase origin master || true
    fi

    echo "==> Merging develop into master..."
    git merge develop -m "Merge branch 'develop' into master"

    if git remote | grep -q origin; then
        echo "==> Pushing master to GitHub..."
        git push origin master
    fi

    echo "==> Switching back to develop..."
    git checkout develop
    echo "Successfully merged develop into master!"

# Roll back an interrupted/failed release and restore branch
abort version="":
    #!/usr/bin/env bash
    set -euo pipefail

    target_ver="{{version}}"
    target_tag=""
    if [ -n "$target_ver" ]; then
        target_tag="v${target_ver#v}"
    fi

    echo "==> Aborting / rolling back release state..."

    echo "==> Restoring uncommitted release file changes..."
    git checkout -- Cargo.toml Cargo.lock data/io.github.irelandqlan.Pilot.metainfo.xml 2>/dev/null || true

    current_branch=$(git rev-parse --abbrev-ref HEAD)
    commit_msg=$(git log -1 --pretty=%B 2>/dev/null || true)
    if [[ "$commit_msg" =~ ^chore:\ bump\ version\ to ]]; then
        if git rev-parse --verify "origin/${current_branch}" >/dev/null 2>&1; then
            local_rev=$(git rev-parse HEAD)
            remote_rev=$(git rev-parse "origin/${current_branch}")
            if [ "$local_rev" != "$remote_rev" ] && git merge-base --is-ancestor "origin/${current_branch}" HEAD; then
                echo "==> Resetting unpushed release commit on branch '${current_branch}' to origin/${current_branch}..."
                git reset --hard "origin/${current_branch}"
            fi
        else
            echo "==> Resetting unpushed release commit on branch '${current_branch}'..."
            git reset --hard HEAD~1
        fi
    fi

    if [ "$current_branch" != "master" ] && git rev-parse --verify master >/dev/null 2>&1; then
        master_msg=$(git log -1 --pretty=%B master 2>/dev/null || true)
        if [[ "$master_msg" =~ ^chore:\ bump\ version\ to ]]; then
            if git rev-parse --verify origin/master >/dev/null 2>&1; then
                m_local=$(git rev-parse master)
                m_remote=$(git rev-parse origin/master)
                if [ "$m_local" != "$m_remote" ] && git merge-base --is-ancestor origin/master master; then
                    echo "==> Resetting unpushed release commit on branch 'master' to origin/master..."
                    git branch -f master origin/master
                fi
            fi
        fi
    fi

    if [ -n "$target_tag" ]; then
        if git rev-parse "$target_tag" >/dev/null 2>&1; then
            echo "==> Deleting local tag $target_tag..."
            git tag -d "$target_tag" || true
        fi
    else
        for tag in $(git tag -l); do
            if git remote | grep -q origin; then
                if ! git ls-remote --tags origin "refs/tags/${tag}" 2>/dev/null | grep -q "refs/tags/${tag}"; then
                    echo "==> Deleting unpushed local tag ${tag}..."
                    git tag -d "${tag}" || true
                fi
            fi
        done
    fi

    if [ "$current_branch" = "master" ] && git rev-parse --verify develop >/dev/null 2>&1; then
        echo "==> Switching back to 'develop' branch..."
        git checkout develop
    fi

    echo "==> Cleaning release build directories..."
    rm -rf build dist .flatpak-builder

    echo ""
    echo "Release aborted and workspace cleaned successfully."
    echo "Current branch: $(git rev-parse --abbrev-ref HEAD)"
    git status --short

# Create, tag, and publish a release (e.g.: just release create 0.2.1)
create version:
    #!/usr/bin/env bash
    set -euo pipefail

    raw_ver="{{version}}"
    version="${raw_ver#v}"
    tag="v${version}"
    original_branch=$(git rev-parse --abbrev-ref HEAD)
    release_success="false"

    cleanup_on_error() {
        if [ "${release_success:-false}" != "true" ]; then
            echo ""
            echo "Warning: Release process interrupted or failed!"
            echo "To cleanly roll back changes and return to '${original_branch:-develop}', run:"
            echo "  just release abort ${version}"
        fi
    }
    trap cleanup_on_error EXIT INT TERM

    echo "==> Preparing release ${tag}..."

    if ! git diff-index --quiet HEAD --; then
        echo "Error: Working tree has uncommitted changes. Please commit or stash them first."
        exit 1
    fi

    if [ "$original_branch" != "develop" ] && [ "$original_branch" != "master" ]; then
        echo "Error: Releases must be triggered from 'develop' or 'master' branch (currently on '$original_branch')."
        exit 1
    fi

    if git rev-parse "${tag}" >/dev/null 2>&1; then
        echo "Error: Tag '${tag}' already exists locally! Run 'just release abort ${version}' if this was an interrupted release."
        exit 1
    fi
    if git remote | grep -q origin; then
        if git ls-remote --tags origin "refs/tags/${tag}" 2>/dev/null | grep -q "refs/tags/${tag}"; then
            echo "Error: Tag '${tag}' already exists on remote origin!"
            exit 1
        fi
    fi

    if [ "$original_branch" = "develop" ]; then
        echo "==> Merging develop into master first..."
        just release sync
        git checkout master
    fi

    echo "==> Running test suite..."
    cargo test --quiet

    echo "==> Updating version to ${version} in Cargo.toml..."
    sed -i -E "s/^version = \"[^\"]*\"/version = \"${version}\"/" Cargo.toml
    cargo check --quiet

    today=$(date +%Y-%m-%d)
    metainfo="data/io.github.irelandqlan.Pilot.metainfo.xml"
    if [ -f "$metainfo" ] && grep -q "<releases>" "$metainfo"; then
        if ! grep -q "version=\"${version}\"" "$metainfo"; then
            sed -i -E "s|<releases>|<releases>\n    <release version=\"${version}\" date=\"$today\" />|" "$metainfo"
        fi
    fi

    git update-index -q --refresh 2>/dev/null || true
    if ! git diff --quiet HEAD -- Cargo.toml Cargo.lock "$metainfo"; then
        echo "==> Committing release bump..."
        git commit -m "chore: bump version to ${version}" Cargo.toml Cargo.lock "$metainfo"
    else
        echo "==> Version files already up to date for ${version}, no commit needed."
    fi

    echo "==> Creating git tag ${tag}..."
    git tag -a "${tag}" -m "Release ${tag}"

    if git remote | grep -q origin; then
        echo "==> Pushing commit and tag to GitHub..."
        git push origin master
        git push origin "${tag}"
    fi

    if [ "$original_branch" = "develop" ]; then
        echo "==> Updating develop with the release commit..."
        git checkout develop
        git merge master -m "Merge master into develop after ${tag}"
        if git remote | grep -q origin; then
            git push origin develop
        fi
    fi

    release_success="true"
    echo ""
    echo "Release ${tag} created and published successfully!"
