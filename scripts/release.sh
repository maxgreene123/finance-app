#!/usr/bin/env bash
# Builds a release package for the current OS into dist/.
#   macOS: dist/Finance.pkg (installs Finance.app and the finance-app command)
#   Linux: dist/Finance.flatpak (Arch: packaging/arch/PKGBUILD)
# Windows: use scripts\release.ps1.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"

case "$(uname -s)" in
  Darwin)
    command -v cargo-packager >/dev/null || cargo install cargo-packager --locked
    rm -rf dist/Finance.app dist/Finance.pkg dist/.pkg
    cargo packager --release --formats app
    # Unsigned. A .pkg rather than a DMG so installing also links the command.
    mkdir -p dist/.pkg/root dist/.pkg/scripts
    cp -R dist/Finance.app dist/.pkg/root/
    cat > dist/.pkg/scripts/postinstall <<'EOF'
#!/bin/sh
mkdir -p /usr/local/bin
ln -sf /Applications/Finance.app/Contents/MacOS/finance /usr/local/bin/finance-app
EOF
    chmod +x dist/.pkg/scripts/postinstall
    # Always install to /Applications, where the link points.
    pkgbuild --analyze --root dist/.pkg/root dist/.pkg/component.plist >/dev/null
    plutil -replace 0.BundleIsRelocatable -bool NO dist/.pkg/component.plist
    version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
    pkgbuild --root dist/.pkg/root --component-plist dist/.pkg/component.plist \
      --install-location /Applications --scripts dist/.pkg/scripts \
      --identifier local.finance.app --version "$version" dist/Finance.pkg >/dev/null
    rm -rf dist/.pkg
    echo "Built dist/Finance.pkg"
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
