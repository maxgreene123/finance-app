# Finance

A personal Quicken alternative in Rust. It shows balances and spending, and categorizes transactions automatically. There is no bill pay. It runs on Linux, Windows, and macOS, and its UI follows the Quickshell theme from [hyprland-dotfiles](https://github.com/maxgreene123/hyprland-dotfiles): `#181818` panels, 1px `#585858` borders, JetBrainsMono Nerd Font, and `[BRACKETED]` buttons.

## Run

```sh
cargo run --release            # the app
cargo run -- --help            # CLI: sync, link, import, accounts, sandbox tools
```

On Linux, install `fontconfig`, `libxkbcommon`, `wayland`, `dbus`, a Secret Service (gnome-keyring or KWallet), and `xdg-desktop-portal`.

## Connect banks (SimpleFIN Bridge)

SimpleFIN Bridge (bridge.simplefin.org) costs $1.50/month or $15/year. It connects to your banks and hands this app read-only data.

1. Create an account at bridge.simplefin.org and pay for the subscription.
2. In the Bridge, add each bank (Wells Fargo, Amex, Fidelity, Capital One, Discover) and complete each bank's sign-in and MFA there.
3. In the Bridge, create a new app connection to get a **setup token**. Copy it.
4. In the app, go to `[SETTINGS]`, paste the token into **Setup token**, and click `[CONNECT]`. The app claims the token, saves the access key in the OS keychain, and syncs.

From the command line instead: `cargo run -- connect <setup-token>`.

What to expect:
- **Refresh rate:** the Bridge refreshes bank data about once a day, so syncing more often than every 6 hours gains nothing.
- **History:** each request covers at most 90 days, and how far back a bank goes varies. Import older history from OFX/QFX/CSV files.
- **Categories:** SimpleFIN sends no categories. The built-in merchant rules and your learned rules do all the categorizing.
- **Account types:** guessed from the account name and balance sign.
- **Fixing a bank:** when a bank needs a new sign-in, the account shows `[FIX]`. Click it, sign in on the Bridge website, then click `[SYNC NOW]`.
- **Revoked access:** if access is revoked, create a new setup token and connect again.

## Categorization

The first match wins:

1. A category you set by hand.
2. Your rules.
3. Detected transfers and card payments.
4. Built-in merchant rules (`src/categorize/defaults.rs`).
5. Uncategorized.

When you change a category in `[TRANSACTIONS]`, the app offers `[ALWAYS: "MERCHANT" → Category]`, which turns your choice into a rule. Card payments and transfers between your own accounts are left out of spending totals.

## Files

You can import OFX/QFX/CSV files from `[ACCOUNTS]` → `[IMPORT FILE]`, or per account with `[IMPORT]`. The CSV importer detects the formats from Wells Fargo, Amex, Capital One, Discover, and Fidelity. Rows already pulled by SimpleFIN are skipped.

## Data

- **Database:** `finance.db` (SQLite), shown in `[SETTINGS]`. Its folder is `~/.config/finance-app` on macOS and Linux (`$XDG_CONFIG_HOME/finance-app` on Linux when set) and `Documents\finance-data` on Windows. Override it with `FINANCE_DATA_DIR`. It is not encrypted; it relies on OS user permissions.
- **Secrets:** the SimpleFIN access key lives in the OS keychain, never in the database.

## Move to another computer

1. On the computer that has your data, go to `[SETTINGS]` → **Move to another computer**.
2. Enter a passphrase of at least 8 characters, leave **Include SimpleFIN connection** checked, and click `[EXPORT BACKUP]`. This saves a `.finbak` file.
3. Copy the file to the other computer and open Finance there.
4. Go to `[SETTINGS]`, click `[IMPORT BACKUP]`, and pick the file.
5. Enter the same passphrase and click `[CONFIRM IMPORT]`.

What the backup contains:
- **Contents:** accounts, transactions, your categories and hand-set choices, rules, balance history, and (optionally) the SimpleFIN connection, so the other computer syncs without a new setup token.
- **Encryption:** Argon2id key derivation plus XChaCha20-Poly1305. A wrong passphrase or a damaged file is rejected.
- **Replacement:** importing replaces all data on the destination. The previous data is first saved to `<data folder>/backups/before-import-<time>.db`.
- **Safety:** together, the file and passphrase unlock read access to your bank data, so keep both private.

From the command line: `finance export-backup <file> [--no-connection]` and `finance import-backup <file>`. Both read the passphrase from `FINANCE_BACKUP_PASSPHRASE`, or ask for it.

## Build a release app

```sh
./scripts/release.sh   # macOS: dist/Finance.app + dist/Finance.dmg; Linux: AppImage + .deb
```

Other targets:
- **Arch:** `cd packaging/arch && makepkg -si`. It installs the binary, the desktop entry, and the icon.
- **Windows:** `cargo packager --release --formats nsis`. The icon is embedded in `finance.exe`.

The macOS build is not code signed. The first time you open it, right-click `Finance.app` → **Open**. Because the signature changes with every build, macOS asks again for Keychain access after you install a new build. Click **Always Allow**.

## Icon

The source is `assets/icon/icon.svg`. Re-render it on macOS with Quick Look, then regenerate `icon.icns`, `icon.ico`, and the PNGs with `iconutil` and ImageMagick.

CI (`.github/workflows/build.yml`) builds and tests on all three operating systems.
