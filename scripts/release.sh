#!/usr/bin/env bash
# Builds a release package for the current OS into dist/.
#   Linux: dist/Finance.flatpak (Arch: packaging/arch/PKGBUILD)
# Windows: use scripts\release.ps1.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

case "$(uname -s)" in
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
