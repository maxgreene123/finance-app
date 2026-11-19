# Finance

Personal finance app in Rust for Linux, Windows, and macOS. It shows balances and spending and categorizes transactions automatically.

## Setup

1. On [SimpleFIN Bridge](https://bridge.simplefin.org) ($1.50/month), add your banks and create an app connection. Copy the **setup token**.
2. Open Finance, paste the token, and click `[CONNECT]`.

The Bridge refreshes about once a day and returns at most 90 days of history. For older history, import OFX, QFX, or CSV files in `[ACCOUNTS]`. When a bank needs a new sign-in, click `[FIX]`.

## Categories

The first match wins: your manual choice, your rules, transfers, then the built-in merchant rules in `src/categorize/defaults.rs`. When you change a category by hand, Finance offers to make it a rule. Transfers don't count as spending.

## Data

Finance keeps everything in `finance.db`, an unencrypted SQLite file. The folder is `~/.config/finance-app` on macOS and Linux and `Documents\finance-data` on Windows. Set `FINANCE_DATA_DIR` to use a different folder. The SimpleFIN key is kept in the OS keychain.

To move to another computer, use `[EXPORT BACKUP]` to save a passphrase-encrypted `.finbak` file. Then use `[IMPORT BACKUP]` on the other computer. Importing replaces that computer's data. Its old data is saved to `backups/` first.

## Command line

The Windows installer, the macOS `.pkg`, and the Arch package add a `finance-app` command to your PATH. Run `finance-app help` to list its commands: `sync`, `import`, `accounts`, `export-backup`, and more. Flatpak apps can't add commands to your PATH, so with the Flatpak, run `flatpak run io.github.maxgreene123.Finance help` instead.

## Develop

```sh
cargo run --release    # app
cargo run -- help      # CLI
cargo test
```

Linux needs `fontconfig`, `libxkbcommon`, `wayland`, `dbus`, `xdg-desktop-portal`, and a Secret Service such as gnome-keyring.

## Build

| OS | Command | Output |
|---|---|---|
| macOS | `./scripts/release.sh` | `dist/Finance.pkg` |
| Linux | `./scripts/release.sh` | `dist/Finance.flatpak` |
| Arch | `cd packaging/arch && makepkg -si` | installed package |
| Windows | `powershell -ExecutionPolicy Bypass -File scripts\release.ps1` | `dist\finance_<version>_x64-setup.exe` |

- **Linux:** needs `flatpak-builder`.
- **Windows:** needs Visual Studio Build Tools with C++ and a Windows SDK.
- **Unsigned builds:** on macOS, right-click the `.pkg` and choose **Open**. On Windows, click **More info** → **Run anyway**.
