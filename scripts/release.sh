#!/usr/bin/env bash
# Builds release packages for the current OS into dist/.
#   macOS: dist/Finance.app and dist/Finance.dmg
#   Linux: AppImage and .deb (Arch: use packaging/arch/PKGBUILD instead)
# Windows: run `cargo packager --release --formats nsis` in PowerShell.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"

command -v cargo-packager >/dev/null || cargo install cargo-packager --locked

case "$(uname -s)" in
  Darwin)
    rm -rf dist/Finance.app dist/Finance.dmg dist/.dmg-staging
    cargo packager --release --formats app
    # Sign with a stable identity so a Keychain "Always Allow" survives
    # rebuilds: $FINANCE_SIGN_IDENTITY, else the first valid Apple Development
    # or Developer ID certificate, else ad hoc (macOS then asks again after
    # every rebuild).
    identity="${FINANCE_SIGN_IDENTITY:-}"
    if [ -z "$identity" ]; then
      identity=$(security find-identity -v -p codesigning 2>/dev/null \
        | grep -E '"(Apple Development|Developer ID Application):' | head -1 | awk '{print $2}' || true)
    fi
    if [ -n "$identity" ]; then
      codesign --force --deep --sign "$identity" dist/Finance.app
      echo "Signed with $(codesign -dvv dist/Finance.app 2>&1 | sed -n 's/^Authority=//p' | head -1)"
    else
      codesign --force --deep --sign - dist/Finance.app
      echo "Signed ad hoc (no certificate found); macOS will ask for Keychain access after each rebuild."
    fi
    # Build the DMG directly instead of cargo-packager's dmg step, which
    # scripts Finder and can time out.
    mkdir -p dist/.dmg-staging
    cp -R dist/Finance.app dist/.dmg-staging/
    ln -s /Applications dist/.dmg-staging/Applications
    if diskutil image create from --help >/dev/null 2>&1; then
      # Its progress meter is noise; show the output only if it fails.
      if ! out=$(diskutil image create from --format UDZO --volumeName Finance dist/.dmg-staging dist/Finance.dmg 2>&1); then
        echo "$out" >&2
        exit 1
      fi
    else
      # Older macOS (and CI runners) without `diskutil image`.
      hdiutil create -volname Finance -srcfolder dist/.dmg-staging -ov -format UDZO dist/Finance.dmg >/dev/null
    fi
    rm -rf dist/.dmg-staging
    echo "Built dist/Finance.app and dist/Finance.dmg"
    ;;
  Linux)
    cargo packager --release --formats appimage,deb
    echo "Built packages in dist/"
    ;;
  *)
    echo "On Windows run: cargo packager --release --formats nsis" >&2
    exit 1
    ;;
esac
