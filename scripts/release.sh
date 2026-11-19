#!/usr/bin/env bash
# Builds a release package for the current OS into dist/.
#   macOS: dist/Finance.app and dist/Finance.dmg
#   Linux: dist/Finance.flatpak (Arch: packaging/arch/PKGBUILD)
# Windows: use scripts\release.ps1.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"

case "$(uname -s)" in
  Darwin)
    command -v cargo-packager >/dev/null || cargo install cargo-packager --locked
    rm -rf dist/Finance.app dist/Finance.dmg dist/.dmg-staging
    cargo packager --release --formats app
    # Unsigned. cargo-packager's dmg step scripts Finder and can time out,
    # so build the DMG directly.
    mkdir -p dist/.dmg-staging
    cp -R dist/Finance.app dist/.dmg-staging/
    ln -s /Applications dist/.dmg-staging/Applications
    if diskutil image create from --help >/dev/null 2>&1; then
      # Show output only on failure; the progress meter is noise.
      if ! out=$(diskutil image create from --format UDZO --volumeName Finance dist/.dmg-staging dist/Finance.dmg 2>&1); then
        echo "$out" >&2
        exit 1
      fi
    else
      # Older macOS and CI runners lack `diskutil image`.
      hdiutil create -volname Finance -srcfolder dist/.dmg-staging -ov -format UDZO dist/Finance.dmg >/dev/null
    fi
    rm -rf dist/.dmg-staging
    echo "Built dist/Finance.app and dist/Finance.dmg"
    ;;
  Linux)
    command -v flatpak-builder >/dev/null || { echo "Install flatpak-builder first" >&2; exit 1; }
    app=io.github.maxgreene123.Finance
    flathub=https://flathub.org/repo/flathub.flatpakrepo
    work=target/flatpak
    flatpak remote-add --user --if-not-exists flathub "$flathub"
    flatpak-builder --user --install-deps-from=flathub --force-clean \
      --state-dir="$work/state" --repo="$work/repo" "$work/build" "packaging/flatpak/$app.yml"
    mkdir -p dist
    flatpak build-bundle --runtime-repo="$flathub" "$work/repo" dist/Finance.flatpak "$app"
    echo "Built dist/Finance.flatpak"
    ;;
  *)
    echo "On Windows run: powershell -ExecutionPolicy Bypass -File scripts\\release.ps1" >&2
    exit 1
    ;;
esac
