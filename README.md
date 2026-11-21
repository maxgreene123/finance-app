# Finance for Linux

Personal finance app in Rust. It shows balances and spending and categorizes transactions automatically.

Also available for [Windows](https://github.com/maxgreene123/finance-app-windows) and [iPhone and Mac](https://github.com/maxgreene123/finance-app-osx). All versions use the same data.

## Setup

1. On [SimpleFIN Bridge](https://bridge.simplefin.org) ($1.50/month), add your banks and create an app connection. Copy the **setup token**.
2. Open Finance, paste the token, and click `[CONNECT]`.

The Bridge refreshes about once a day and keeps 90 days of history. For older history, import OFX, QFX, or CSV files in `[ACCOUNTS]`. When a bank needs a new sign-in, click `[FIX]`.

## Categories

The first match wins: your manual choice, your rules, transfers, then the built-in rules in `src/categorize/defaults.rs`. When you change a category by hand, Finance offers to make it a rule. Transfers don't count as spending.

## Data

Data is in `~/.config/finance-app/finance.db`, an unencrypted SQLite file. Set `FINANCE_DATA_DIR` to use another folder. The SimpleFIN key is in the system keyring.

To move to another computer, click `[EXPORT BACKUP]` to save a passphrase-encrypted `.finbak` file. On the other computer, click `[IMPORT BACKUP]`. Importing replaces that computer's data, after saving a copy to `backups/`.

## Command line

Run `finance-app help` for the commands, such as `sync`, `import`, and `export-backup`. The Arch package adds `finance-app` to your PATH. With the Flatpak, run `flatpak run io.github.maxgreene123.Finance help`.

## Develop

```sh
cargo run --release    # app
cargo run -- help      # command line
cargo test
```

Needs `fontconfig`, `libxkbcommon`, `wayland`, `dbus`, `xdg-desktop-portal`, and a Secret Service such as gnome-keyring.

## Build

```sh
./scripts/release.sh                 # dist/Finance.flatpak (needs flatpak-builder)
cd packaging/arch && makepkg -si     # Arch package
```
