# Finance

A personal Quicken alternative in Rust. It shows balances and spending and categorizes transactions automatically. It runs on Linux, Windows, and macOS, with a UI styled after the Quickshell theme in [hyprland-dotfiles](https://github.com/maxgreene123/hyprland-dotfiles).

## Run

```sh
cargo run --release      # the app
cargo run -- help        # CLI commands
```

On Linux, install `fontconfig`, `libxkbcommon`, `wayland`, `dbus`, `xdg-desktop-portal`, and a Secret Service (gnome-keyring or KWallet).

## Connect banks

Finance gets read-only bank data from [SimpleFIN Bridge](https://bridge.simplefin.org) ($1.50/month).

1. On the Bridge, add your banks and create an app connection. Copy the **setup token**.
2. In Finance, paste the token and click `[CONNECT]`.

Good to know:
- The Bridge refreshes about once a day and returns at most 90 days per request. Import older history from OFX, QFX, or CSV files in `[ACCOUNTS]`.
- When a bank needs a new sign-in, click `[FIX]`, sign in on the Bridge, then click `[SYNC NOW]`.

## Categories

The first match wins:

1. A category you set by hand.
2. Your rules.
3. Transfers and card payments, which are left out of spending totals.
4. Built-in merchant rules (`src/categorize/defaults.rs`).

When you change a category, Finance offers `[ALWAYS: "MERCHANT" → Category]` to make it a rule.

## Data

- **Database:** `finance.db` (SQLite, not encrypted). It's in `~/.config/finance-app` on macOS and Linux, and in `Documents\finance-data` on Windows. Set `FINANCE_DATA_DIR` to use a different folder.
- **Secrets:** the SimpleFIN access key is kept in the OS keychain, not in the database.

To move to another computer, use `[SETTINGS]` → `[EXPORT BACKUP]`. This creates a `.finbak` file encrypted with your passphrase (Argon2id and XChaCha20-Poly1305). On the other computer, click `[IMPORT BACKUP]` and enter the same passphrase. Importing replaces all data there. The old data is saved to `backups/` first. Anyone with the file and the passphrase can read your bank data, so keep both private.

## Build

| OS | Command | Output |
|---|---|---|
| macOS | `./scripts/release.sh` | `dist/Finance.dmg` |
| Linux | `./scripts/release.sh` | `dist/Finance.flatpak` |
| Arch | `cd packaging/arch && makepkg -si` | installed package |
| Windows | `powershell -ExecutionPolicy Bypass -File scripts\release.ps1` | `dist\finance_<version>_x64-setup.exe` |

- **Linux:** needs `flatpak-builder`. Install the result with `flatpak install --user dist/Finance.flatpak`.
- **Windows:** needs Visual Studio Build Tools (C++ workload and a Windows SDK).
- **Builds are unsigned.** On macOS, right-click the app → **Open** the first time, then click **Always Allow** at the Keychain prompt after each update. On Windows, click **More info** → **Run anyway** at the SmartScreen warning.

CI (`.github/workflows/build.yml`) tests and packages on all three operating systems.
