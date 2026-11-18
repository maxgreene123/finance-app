// Hide the console window on Windows release builds.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

slint::include_modules!();

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result};
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, Utc};
use rusqlite::Connection;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use finance::model::*;
use finance::{backup, categorize, db, import, secrets, simplefin, sync};

const INTERVAL_HOURS: [i64; 5] = [0, 1, 6, 12, 24];
const META_INTERVAL: &str = "sync_interval_hours";

struct State {
    conn: Connection,
    data_dir: PathBuf,
    month: NaiveDate,
    txn_month: NaiveDate,
    categories: Vec<Category>,
    /// Account filter combo index → account id (index 0 = all).
    filter_accounts: Vec<Option<String>>,
    txn_model: Rc<VecModel<TxnRow>>,
    learn: Option<(String, i64)>,
    pending_import: Option<PathBuf>,
}

type Shared = Rc<RefCell<State>>;

fn main() {
    if let Err(e) = run() {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Accept "connect" and "--connect" alike.
    let cmd = args
        .first()
        .map(|a| a.trim_start_matches("--"))
        .unwrap_or("");
    let data_dir = db::data_dir()?;
    if let Some(old) = db::adopt_legacy_data(&data_dir)? {
        eprintln!(
            "Moved your data to {}. The old copy in {} can be deleted.",
            data_dir.display(),
            old.display()
        );
    }
    let db_path = db::db_path(&data_dir);
    match cmd {
        "" => {
            let conn = db::open(&db_path)?;
            run_gui(conn, db_path, data_dir)
        }
        "sync" => {
            let conn = db::open(&db_path)?;
            let bridge = require_bridge()?;
            println!("{}", sync::sync_all(&conn, &bridge)?.summary());
            Ok(())
        }
        "connect" => {
            let token = args
                .get(1)
                .context("usage: finance connect <simplefin-setup-token>")?;
            let conn = db::open(&db_path)?;
            println!("{}", connect(&conn, token)?);
            Ok(())
        }
        "import" => {
            let path = args
                .get(1)
                .context("usage: finance import <file> [account-id]")?;
            let conn = db::open(&db_path)?;
            let r = import::import_file(&conn, Path::new(path), args.get(2).map(String::as_str))?;
            println!(
                "{}: {} added, {} already present",
                r.account_id, r.added, r.skipped
            );
            Ok(())
        }
        "export-backup" => {
            let out = args
                .get(1)
                .context("usage: finance export-backup <file.finbak> [--no-connection]")?;
            let conn = db::open(&db_path)?;
            let include = !args.iter().any(|a| a == "--no-connection");
            let pass = cli_passphrase()?;
            let summary = backup::export(&conn, &data_dir, Path::new(out), &pass, include)?;
            println!("exported {} to {out}", summary.describe());
            Ok(())
        }
        "import-backup" => {
            let file = args
                .get(1)
                .context("usage: finance import-backup <file.finbak>")?;
            let mut conn = db::open(&db_path)?;
            let pass = cli_passphrase()?;
            let (summary, safety) = backup::import(&mut conn, &data_dir, Path::new(file), &pass)?;
            println!(
                "imported {}; previous data saved to {}",
                summary.describe(),
                safety.display()
            );
            Ok(())
        }
        "recategorize" => {
            let conn = db::open(&db_path)?;
            sync::post_process(&conn)?;
            println!("re-applied transfer detection and rules");
            Ok(())
        }
        "accounts" => {
            let conn = db::open(&db_path)?;
            for a in db::accounts(&conn)? {
                println!(
                    "{}\t{} {}\t{}",
                    a.id,
                    a.institution,
                    a.name,
                    format_money(a.balance_cents)
                );
            }
            Ok(())
        }
        _ => {
            println!(
                "finance            open the app\n\
                 finance connect <token>   connect SimpleFIN Bridge with a setup token\n\
                 finance sync       sync all banks on SimpleFIN Bridge\n\
                 finance import <file> [account-id]   import OFX/QFX/CSV\n\
                 finance accounts   list account ids\n\
                 finance recategorize   re-run rules on all transactions\n\
                 finance export-backup <file> [--no-connection]   encrypted backup of everything\n\
                 finance import-backup <file>   replace all data with a backup\n\
                   (passphrase from FINANCE_BACKUP_PASSPHRASE, or typed when asked)\n\
                 \n\
                 Data folder: {} (override with FINANCE_DATA_DIR)\n\
                 SimpleFIN: [SETTINGS] in the app, or SIMPLEFIN_ACCESS_URL",
                data_dir.display()
            );
            Ok(())
        }
    }
}

/// Passphrase from FINANCE_BACKUP_PASSPHRASE, or one line from stdin.
fn cli_passphrase() -> Result<String> {
    if let Ok(p) = std::env::var("FINANCE_BACKUP_PASSPHRASE") {
        return Ok(p);
    }
    eprint!("Backup passphrase: ");
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    Ok(line.trim_end_matches(['\r', '\n']).to_string())
}

fn require_bridge() -> Result<simplefin::Bridge> {
    simplefin::Bridge::from_settings()?
        .context("SimpleFIN is not connected: paste a setup token in [SETTINGS]")
}

/// Claims a setup token, stores the access URL in the keychain, and syncs.
fn connect(conn: &Connection, token: &str) -> Result<String> {
    let access = simplefin::claim(token)?;
    secrets::set(secrets::SIMPLEFIN_ACCESS_URL, &access)?;
    let bridge = simplefin::Bridge::from_access_url(&access)?;
    Ok(format!(
        "SimpleFIN connected · {}",
        sync::sync_all(conn, &bridge)?.summary()
    ))
}
// ---------- helpers ----------

fn first_of_month(d: NaiveDate) -> NaiveDate {
    d.with_day(1).unwrap()
}

fn add_months(d: NaiveDate, n: i32) -> NaiveDate {
    let total = d.year() * 12 + d.month0() as i32 + n;
    NaiveDate::from_ymd_opt(total.div_euclid(12), total.rem_euclid(12) as u32 + 1, 1).unwrap()
}

fn month_end(d: NaiveDate) -> NaiveDate {
    add_months(d, 1) - Duration::days(1)
}

fn age_label(ts: &str) -> Option<(String, i64)> {
    let t = DateTime::parse_from_rfc3339(ts).ok()?.with_timezone(&Utc);
    let mins = (Utc::now() - t).num_minutes().max(0);
    let label = match mins {
        0 => "now".to_string(),
        m if m < 60 => format!("{m}m"),
        m if m < 60 * 24 => format!("{}h", m / 60),
        m => format!("{}d", m / (60 * 24)),
    };
    Some((label, mins))
}

fn s(v: impl AsRef<str>) -> SharedString {
    SharedString::from(v.as_ref())
}

fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

fn strings(v: impl IntoIterator<Item = String>) -> ModelRc<SharedString> {
    model(v.into_iter().map(SharedString::from).collect())
}

fn account_label(a: &Account) -> String {
    match &a.mask {
        Some(m) if !m.is_empty() => format!("{} •{m}", a.name),
        _ => a.name.clone(),
    }
}

fn category_index(st: &State, id: Option<i64>) -> i32 {
    id.and_then(|id| st.categories.iter().position(|c| c.id == id))
        .map_or(0, |p| p as i32 + 1)
}

fn txn_row(st: &State, r: &db::TxnListRow, short_date: bool) -> TxnRow {
    let t = &r.txn;
    TxnRow {
        id: s(&t.id),
        date: s(t
            .date
            .format(if short_date { "%m/%d" } else { "%m/%d/%y" })
            .to_string()),
        name: s(categorize::display_name(t)),
        account: s(&r.account_label),
        category: s(r.category_name.as_deref().unwrap_or("Uncategorized")),
        category_index: category_index(st, t.category_id),
        amount: s(format_money(t.amount_cents)),
        inflow: t.amount_cents > 0,
        pending: t.pending,
        transfer: t.is_transfer,
    }
}

// ---------- refresh ----------

fn refresh_all(st: &mut State, ui: &AppWindow) {
    if let Err(e) = try_refresh_all(st, ui) {
        show_error(ui, &e);
    }
}

fn try_refresh_all(st: &mut State, ui: &AppWindow) -> Result<()> {
    st.categories = db::categories(&st.conn)?;
    let names: Vec<String> = st.categories.iter().map(|c| c.name.clone()).collect();
    ui.set_category_names(strings(
        std::iter::once("Uncategorized".to_string()).chain(names.iter().cloned()),
    ));
    ui.set_category_filter_names(strings(
        ["All categories".to_string(), "Uncategorized".to_string()]
            .into_iter()
            .chain(names.iter().cloned()),
    ));
    ui.set_rule_category_names(strings(names));
    refresh_bar(st, ui)?;
    refresh_dashboard(st, ui)?;
    refresh_accounts(st, ui)?;
    refresh_txns(st, ui)?;
    refresh_rules(st, ui)?;
    Ok(())
}

fn refresh_bar(st: &State, ui: &AppWindow) -> Result<()> {
    let net = db::net_worth(&st.conn)?;
    ui.set_net_label(s(format_money_short(net)));
    ui.set_net_negative(net < 0);
    let items = db::items(&st.conn)?;
    let broken = items.iter().any(|i| i.status != "ok");
    let age = db::meta_get(&st.conn, "last_sync")?.and_then(|t| age_label(&t));
    let (label, warn) = if ui.get_busy() {
        ("SYNC …".to_string(), false)
    } else if broken {
        ("SYNC !".to_string(), true)
    } else {
        match age {
            Some((l, mins)) => (format!("SYNC {l}"), mins > 24 * 60 && !items.is_empty()),
            None => ("SYNC".to_string(), false),
        }
    };
    ui.set_sync_label(s(label));
    ui.set_sync_warning(warn);
    Ok(())
}

fn refresh_dashboard(st: &State, ui: &AppWindow) -> Result<()> {
    let (from, to) = (st.month, month_end(st.month));
    ui.set_month_label(s(st.month.format("%B %Y").to_string()));
    let spend = db::spending_by_category(&st.conn, from, to)?;
    let max = spend.first().map_or(1, |c| c.spent_cents.max(1));
    ui.set_spending(model(
        spend
            .iter()
            .take(12)
            .map(|c| SpendRow {
                category: s(&c.name),
                amount: s(format_money(c.spent_cents)),
                fraction: c.spent_cents as f32 / max as f32,
            })
            .collect(),
    ));
    let cf = db::cashflow(&st.conn, from, to)?;
    ui.set_income(s(format_money(cf.income)));
    ui.set_outflow(s(format_money(cf.spending)));
    ui.set_net(s(format_money(cf.income - cf.spending)));
    ui.set_cashflow_negative(cf.income < cf.spending);
    // Group header (with subtotal) followed by its accounts.
    let accounts: Vec<Account> = db::accounts(&st.conn)?
        .into_iter()
        .filter(|a| !a.hidden)
        .collect();
    let mut rows = Vec::new();
    for group in AccountGroup::ALL {
        let members: Vec<&Account> = accounts
            .iter()
            .filter(|a| AccountGroup::of(a) == group)
            .collect();
        if members.is_empty() {
            continue;
        }
        let total: Cents = members.iter().map(|a| a.balance_cents).sum();
        rows.push(AccountRow {
            is_header: true,
            label: s(group.label()),
            balance: s(format_money(total)),
            negative: total < 0,
            ..Default::default()
        });
        rows.extend(members.iter().map(|a| AccountRow {
            id: s(&a.id),
            label: s(institution_and_account(a)),
            balance: s(format_money(a.balance_cents)),
            negative: a.balance_cents < 0,
            ..Default::default()
        }));
    }
    ui.set_dash_accounts(model(rows));
    ui.set_net_worth(s(format_money(db::net_worth(&st.conn)?)));
    let recent = db::list_txns(
        &st.conn,
        &db::TxnFilter {
            limit: Some(10),
            ..Default::default()
        },
    )?;
    ui.set_recent(model(recent.iter().map(|r| txn_row(st, r, true)).collect()));
    Ok(())
}

/// "Amex Blue Cash •1005", without repeating the bank ("Discover it Card •3321").
fn institution_and_account(a: &Account) -> String {
    let inst = short_institution(&a.institution);
    let label = account_label(a);
    if label.to_lowercase().starts_with(&inst.to_lowercase()) {
        label
    } else {
        format!("{inst} {label}")
    }
}

fn refresh_accounts(st: &mut State, ui: &AppWindow) -> Result<()> {
    let items: HashMap<String, Item> = db::items(&st.conn)?
        .into_iter()
        .map(|i| (i.item_id.clone(), i))
        .collect();
    let accounts = db::accounts(&st.conn)?;
    let mut rows = Vec::new();
    let mut last_group: Option<(String, Option<String>)> = None;
    for a in &accounts {
        let group = (a.institution.clone(), a.item_id.clone());
        if last_group.as_ref() != Some(&group) {
            let item = a.item_id.as_ref().and_then(|id| items.get(id));
            let (status, detail) = match item {
                Some(i) => {
                    let synced = i
                        .last_sync
                        .as_deref()
                        .and_then(age_label)
                        .map_or("never synced".to_string(), |(l, _)| {
                            format!("synced {l} ago")
                        });
                    let detail = match (&i.status[..], &i.error) {
                        ("ok", _) => synced,
                        (_, Some(e)) => e.clone(),
                        _ => synced,
                    };
                    (i.status.clone(), detail)
                }
                None => ("file".to_string(), "imported from files".to_string()),
            };
            rows.push(AccountRow {
                is_header: true,
                item_id: s(a.item_id.clone().unwrap_or_default()),
                label: s(a.institution.to_uppercase()),
                detail: s(detail),
                status: s(status),
                ..Default::default()
            });
            last_group = Some(group);
        }
        rows.push(AccountRow {
            id: s(&a.id),
            label: s(account_label(a)),
            detail: s(&a.kind),
            balance: s(format_money(a.balance_cents)),
            negative: a.balance_cents < 0,
            hidden: a.hidden,
            ..Default::default()
        });
    }
    // Items whose accounts have not arrived yet (first sync pending).
    for i in items.values() {
        if !accounts
            .iter()
            .any(|a| a.item_id.as_deref() == Some(&i.item_id))
        {
            rows.push(AccountRow {
                is_header: true,
                item_id: s(&i.item_id),
                label: s(i.institution_name.to_uppercase()),
                detail: s(i
                    .error
                    .clone()
                    .unwrap_or_else(|| "waiting for first sync".into())),
                status: s(&i.status),
                ..Default::default()
            });
        }
    }
    ui.set_account_rows(model(rows));
    st.filter_accounts = std::iter::once(None)
        .chain(accounts.iter().map(|a| Some(a.id.clone())))
        .collect();
    ui.set_account_names(strings(
        std::iter::once("All accounts".to_string())
            .chain(accounts.iter().map(institution_and_account)),
    ));
    if ui.get_account_filter() as usize >= st.filter_accounts.len() {
        ui.set_account_filter(0);
    }
    Ok(())
}

fn refresh_txns(st: &State, ui: &AppWindow) -> Result<()> {
    let search = ui.get_search().to_string();
    let all_time = !search.trim().is_empty();
    let cat_filter = ui.get_category_filter();
    let category_id = match cat_filter {
        0 => None,
        1 => Some(None),
        n => st.categories.get(n as usize - 2).map(|c| Some(c.id)),
    };
    let filter = db::TxnFilter {
        from: (!all_time).then_some(st.txn_month),
        to: (!all_time).then(|| month_end(st.txn_month)),
        account_id: st
            .filter_accounts
            .get(ui.get_account_filter() as usize)
            .cloned()
            .flatten(),
        category_id,
        search: all_time.then_some(search),
        limit: None,
    };
    let rows = db::list_txns(&st.conn, &filter)?;
    let out: Cents = rows
        .iter()
        .filter(|r| r.txn.amount_cents < 0 && !r.txn.is_transfer)
        .map(|r| r.txn.amount_cents)
        .sum();
    let inn: Cents = rows
        .iter()
        .filter(|r| r.txn.amount_cents > 0 && !r.txn.is_transfer)
        .map(|r| r.txn.amount_cents)
        .sum();
    let uncategorized = rows.iter().filter(|r| r.txn.category_id.is_none()).count();
    ui.set_txn_month_label(s(if all_time {
        "all dates".to_string()
    } else {
        st.txn_month.format("%B %Y").to_string()
    }));
    ui.set_txn_footer(s(format!(
        "{} transactions · income {} · spending {} · {} uncategorized · transfers excluded from totals",
        rows.len(),
        format_money(inn),
        format_money(-out),
        uncategorized
    )));
    st.txn_model.set_vec(
        rows.iter()
            .map(|r| txn_row(st, r, false))
            .collect::<Vec<_>>(),
    );
    Ok(())
}

fn refresh_rules(st: &State, ui: &AppWindow) -> Result<()> {
    let names: HashMap<i64, String> = st
        .categories
        .iter()
        .map(|c| (c.id, c.name.clone()))
        .collect();
    let rules = db::rules(&st.conn)?;
    ui.set_rules(model(
        rules
            .iter()
            .map(|r| {
                let mut d = format!("{} \"{}\"", r.match_type.as_str(), r.pattern);
                if r.field != RuleField::Any {
                    d = format!("{} {d}", r.field.as_str());
                }
                if let Some(acc) = &r.account_id {
                    d += &format!(" in {acc}");
                }
                RuleRow {
                    id: r.id as i32,
                    description: s(d),
                    category: s(names.get(&r.category_id).cloned().unwrap_or_default()),
                }
            })
            .collect(),
    ));
    Ok(())
}

fn load_settings(st: &State, ui: &AppWindow) {
    ui.set_data_dir(s(st.data_dir.display().to_string()));
    let hours: i64 = db::meta_get(&st.conn, META_INTERVAL)
        .ok()
        .flatten()
        .and_then(|v| v.parse().ok())
        .unwrap_or(6);
    ui.set_interval_index(INTERVAL_HOURS.iter().position(|h| *h == hours).unwrap_or(2) as i32);
    match secrets::get(secrets::SIMPLEFIN_ACCESS_URL) {
        Ok(v) => ui.set_sfin_connected(v.is_some()),
        Err(e) => show_error(ui, &e),
    }
}

fn show_error(ui: &AppWindow, e: &anyhow::Error) {
    ui.set_message(s(format!("{e:#}")));
    ui.set_message_error(true);
}

fn show_info(ui: &AppWindow, msg: impl AsRef<str>) {
    ui.set_message(s(msg));
    ui.set_message_error(false);
}

// ---------- background jobs ----------

/// Runs network work off the UI thread with its own DB connection, then
/// reports back and refreshes on the UI thread.
fn spawn_job<F>(ui: &AppWindow, busy: &Arc<AtomicBool>, db_path: &Path, label: &str, job: F)
where
    F: FnOnce(&Connection) -> Result<String> + Send + 'static,
{
    if busy.swap(true, Ordering::SeqCst) {
        show_info(ui, "Already syncing…");
        return;
    }
    ui.set_busy(true);
    show_info(ui, label);
    let weak = ui.as_weak();
    let busy = busy.clone();
    let db_path = db_path.to_path_buf();
    std::thread::spawn(move || {
        let result = db::open(&db_path).and_then(|conn| job(&conn));
        busy.store(false, Ordering::SeqCst);
        let _ = weak.upgrade_in_event_loop(move |ui| {
            ui.set_busy(false);
            match result {
                Ok(msg) => show_info(&ui, msg),
                Err(e) => show_error(&ui, &e),
            }
            ui.invoke_navigated(ui.get_panel());
        });
    });
}

fn start_sync(ui: &AppWindow, busy: &Arc<AtomicBool>, db_path: &Path) {
    spawn_job(ui, busy, db_path, "Syncing with SimpleFIN…", |conn| {
        let bridge = require_bridge()?;
        Ok(format!(
            "Sync done · {}",
            sync::sync_all(conn, &bridge)?.summary()
        ))
    });
}

fn sync_due(conn: &Connection, interval_index: i32) -> bool {
    let hours = INTERVAL_HOURS
        .get(interval_index as usize)
        .copied()
        .unwrap_or(0);
    if hours == 0 || db::items(conn).map(|i| i.is_empty()).unwrap_or(true) {
        return false;
    }
    match db::meta_get(conn, "last_sync")
        .ok()
        .flatten()
        .and_then(|t| age_label(&t))
    {
        Some((_, mins)) => mins >= hours * 60,
        None => true,
    }
}

// ---------- GUI ----------

fn run_gui(conn: Connection, db_path: PathBuf, data_dir: PathBuf) -> Result<()> {
    let ui = AppWindow::new()?;
    let today = Local::now().date_naive();
    let txn_model = Rc::new(VecModel::<TxnRow>::default());
    ui.set_txns(ModelRc::from(txn_model.clone()));
    let st: Shared = Rc::new(RefCell::new(State {
        conn,
        data_dir,
        month: first_of_month(today),
        txn_month: first_of_month(today),
        categories: Vec::new(),
        filter_accounts: vec![None],
        txn_model,
        learn: None,
        pending_import: None,
    }));
    let busy = Arc::new(AtomicBool::new(false));
    // Open on a given panel (dash, accts, txns, rules, set); handy for screenshots.
    if let Ok(p) = std::env::var("FINANCE_START_PANEL") {
        ui.set_panel(s(p));
    }

    {
        let st = st.borrow();
        load_settings(&st, &ui);
    }
    refresh_all(&mut st.borrow_mut(), &ui);
    // First run: nothing connected and no data yet.
    if db::accounts(&st.borrow().conn)?.is_empty() && !ui.get_sfin_connected() {
        ui.set_panel(s("welcome"));
    }

    // Navigation and generic refresh.
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        ui.on_navigated(move |_| {
            let ui = weak.unwrap();
            refresh_all(&mut st.borrow_mut(), &ui);
        });
    }
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        ui.on_month_prev(move || {
            let mut st = st.borrow_mut();
            st.month = add_months(st.month, -1);
            let _ = refresh_dashboard(&st, &weak.unwrap());
        });
    }
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        ui.on_month_next(move || {
            let mut st = st.borrow_mut();
            st.month = add_months(st.month, 1);
            let _ = refresh_dashboard(&st, &weak.unwrap());
        });
    }
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        ui.on_txn_month_prev(move || {
            let mut st = st.borrow_mut();
            st.txn_month = add_months(st.txn_month, -1);
            let _ = refresh_txns(&st, &weak.unwrap());
        });
    }
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        ui.on_txn_month_next(move || {
            let mut st = st.borrow_mut();
            st.txn_month = add_months(st.txn_month, 1);
            let _ = refresh_txns(&st, &weak.unwrap());
        });
    }
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        ui.on_txn_filters_changed(move || {
            let _ = refresh_txns(&st.borrow(), &weak.unwrap());
        });
    }

    // Sync and linking.
    {
        let (busy, weak, path) = (busy.clone(), ui.as_weak(), db_path.clone());
        ui.on_sync_now(move || start_sync(&weak.unwrap(), &busy, &path));
    }
    // Banks are added and repaired on the SimpleFIN Bridge website.
    {
        let weak = ui.as_weak();
        ui.on_link_bank(move || {
            open_bridge(
                &weak.unwrap(),
                "Add banks on SimpleFIN Bridge, then come back and click [SYNC NOW].",
            )
        });
    }
    {
        let weak = ui.as_weak();
        ui.on_relink(move |_| {
            open_bridge(
                &weak.unwrap(),
                "Fix the connection on SimpleFIN Bridge (usually a new sign-in), then click [SYNC NOW].",
            )
        });
    }
    {
        let weak = ui.as_weak();
        ui.on_open_bridge(move || {
            open_bridge(&weak.unwrap(), "Opened SimpleFIN Bridge in your browser.")
        });
    }

    // Accounts.
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        ui.on_toggle_hidden(move |id| {
            let ui = weak.unwrap();
            let mut st = st.borrow_mut();
            let result = db::account(&st.conn, &id)
                .and_then(|a| a.context("account not found"))
                .and_then(|a| db::set_account_hidden(&st.conn, &a.id, !a.hidden));
            if let Err(e) = result {
                show_error(&ui, &e);
            }
            refresh_all(&mut st, &ui);
        });
    }
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        ui.on_import_file(move |target| {
            let ui = weak.unwrap();
            let Some(path) = rfd::FileDialog::new()
                .set_title("Import transactions")
                .add_filter("Bank files", &["ofx", "qfx", "qbo", "csv"])
                .pick_file()
            else {
                return;
            };
            let mut st = st.borrow_mut();
            let target = (!target.is_empty()).then(|| target.to_string());
            match import::import_file(&st.conn, &path, target.as_deref()) {
                Ok(r) => show_info(
                    &ui,
                    format!(
                        "Imported {}: {} added, {} already present.",
                        path.display(),
                        r.added,
                        r.skipped
                    ),
                ),
                Err(e) => show_error(&ui, &e),
            }
            refresh_all(&mut st, &ui);
        });
    }

    // Categorization.
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        ui.on_set_category(move |txn_id, index| {
            let ui = weak.unwrap();
            let mut st = st.borrow_mut();
            let cat = (index > 0)
                .then(|| st.categories.get(index as usize - 1).cloned())
                .flatten();
            let result = (|| -> Result<()> {
                db::set_txn_category(
                    &st.conn,
                    &txn_id,
                    cat.as_ref().map(|c| c.id),
                    CategorySource::User,
                )?;
                let t = db::txn(&st.conn, &txn_id)?.context("transaction not found")?;
                st.learn = None;
                ui.set_learn_visible(false);
                if let Some(c) = &cat {
                    let pattern = categorize::learn_pattern(&t);
                    if !pattern.is_empty() {
                        ui.set_learn_text(s(format!("[ALWAYS: \"{pattern}\" → {}]", c.name)));
                        ui.set_learn_visible(true);
                        st.learn = Some((pattern, c.id));
                    }
                }
                // Update the row in place so the list keeps its scroll position.
                for i in 0..st.txn_model.row_count() {
                    if let Some(mut row) = st.txn_model.row_data(i)
                        && row.id == txn_id
                    {
                        row.category_index = index;
                        row.category = s(cat.as_ref().map_or("Uncategorized", |c| c.name.as_str()));
                        st.txn_model.set_row_data(i, row);
                    }
                }
                refresh_dashboard(&st, &ui)?;
                Ok(())
            })();
            if let Err(e) = result {
                show_error(&ui, &e);
            }
        });
    }
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        ui.on_learn_accept(move || {
            let ui = weak.unwrap();
            let mut st = st.borrow_mut();
            if let Some((pattern, category_id)) = st.learn.take() {
                let result = add_contains_rule(&st.conn, &pattern, category_id);
                match result {
                    Ok(n) => show_info(
                        &ui,
                        format!("Rule added for \"{pattern}\" · {n} other transactions updated."),
                    ),
                    Err(e) => show_error(&ui, &e),
                }
            }
            ui.set_learn_visible(false);
            refresh_all(&mut st, &ui);
        });
    }
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        ui.on_learn_dismiss(move || {
            st.borrow_mut().learn = None;
            weak.unwrap().set_learn_visible(false);
        });
    }
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        ui.on_add_rule(move || {
            let ui = weak.unwrap();
            let mut st = st.borrow_mut();
            let pattern = ui.get_rule_pattern().trim().to_string();
            let Some(cat) = st.categories.get(ui.get_rule_category() as usize).cloned() else {
                return;
            };
            if pattern.is_empty() {
                show_error(
                    &ui,
                    &anyhow::anyhow!("Enter text the description should contain."),
                );
                return;
            }
            match add_contains_rule(&st.conn, &pattern, cat.id) {
                Ok(n) => {
                    show_info(&ui, format!("Rule added · {n} transactions updated."));
                    ui.set_rule_pattern(s(""));
                }
                Err(e) => show_error(&ui, &e),
            }
            refresh_all(&mut st, &ui);
        });
    }
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        ui.on_delete_rule(move |id| {
            let ui = weak.unwrap();
            let mut st = st.borrow_mut();
            let result =
                db::delete_rule(&st.conn, id as i64).and_then(|_| categorize::apply_all(&st.conn));
            match result {
                Ok(n) => show_info(&ui, format!("Rule deleted · {n} transactions updated.")),
                Err(e) => show_error(&ui, &e),
            }
            refresh_all(&mut st, &ui);
        });
    }
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        ui.on_reapply_rules(move || {
            let ui = weak.unwrap();
            let mut st = st.borrow_mut();
            let result = sync::post_process(&st.conn).and_then(|_| categorize::apply_all(&st.conn));
            match result {
                Ok(_) => show_info(
                    &ui,
                    "Rules re-applied. Categories you set by hand were kept.",
                ),
                Err(e) => show_error(&ui, &e),
            }
            refresh_all(&mut st, &ui);
        });
    }
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        ui.on_add_category(move || {
            let ui = weak.unwrap();
            let mut st = st.borrow_mut();
            let name = ui.get_category_name().trim().to_string();
            let kind = [
                CategoryKind::Expense,
                CategoryKind::Income,
                CategoryKind::Transfer,
            ][ui.get_category_kind().clamp(0, 2) as usize];
            if name.is_empty() {
                return;
            }
            match db::add_category(&st.conn, &name, kind) {
                Ok(_) => {
                    show_info(&ui, format!("Category \"{name}\" added."));
                    ui.set_category_name(s(""));
                }
                Err(e) => show_error(&ui, &e),
            }
            refresh_all(&mut st, &ui);
        });
    }
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        ui.on_rename_category(move || {
            let ui = weak.unwrap();
            let mut st = st.borrow_mut();
            let name = ui.get_category_name().trim().to_string();
            let Some(cat) = st.categories.get(ui.get_category_pick() as usize).cloned() else {
                return;
            };
            if name.is_empty() {
                show_error(
                    &ui,
                    &anyhow::anyhow!("Type the new name in the Category name field first."),
                );
                return;
            }
            match db::rename_category(&st.conn, cat.id, &name) {
                Ok(()) => {
                    show_info(&ui, format!("Renamed \"{}\" to \"{name}\".", cat.name));
                    ui.set_category_name(s(""));
                }
                Err(e) => show_error(&ui, &e),
            }
            refresh_all(&mut st, &ui);
        });
    }

    // Settings.
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        ui.on_save_settings(move || {
            let ui = weak.unwrap();
            let st = st.borrow();
            let result = (|| -> Result<()> {
                let hours = INTERVAL_HOURS
                    .get(ui.get_interval_index() as usize)
                    .copied()
                    .unwrap_or(6);
                db::meta_set(&st.conn, META_INTERVAL, &hours.to_string())?;
                Ok(())
            })();
            match result {
                Ok(()) => show_info(&ui, "Settings saved."),
                Err(e) => show_error(&ui, &e),
            }
        });
    }
    {
        let (busy, weak, path) = (busy.clone(), ui.as_weak(), db_path.clone());
        ui.on_connect_simplefin(move || {
            let ui = weak.unwrap();
            let token = ui.get_setup_token().trim().to_string();
            if token.is_empty() {
                show_error(
                    &ui,
                    &anyhow::anyhow!("Paste the setup token from SimpleFIN Bridge first."),
                );
                return;
            }
            ui.set_setup_token(s(""));
            ui.set_sfin_connected(false);
            let weak2 = ui.as_weak();
            spawn_job(
                &ui,
                &busy,
                &path,
                "Connecting to SimpleFIN…",
                move |conn| {
                    let msg = connect(conn, &token)?;
                    let _ = weak2.upgrade_in_event_loop(|ui| {
                        ui.set_sfin_connected(true);
                        if ui.get_panel() == "welcome" {
                            ui.set_panel(s("dash"));
                        }
                    });
                    Ok(msg)
                },
            );
        });
    }
    {
        let weak = ui.as_weak();
        ui.on_disconnect_simplefin(move || {
            let ui = weak.unwrap();
            if !ui.get_confirm_disconnect() {
                ui.set_confirm_disconnect(true);
                show_info(&ui, "Click [CONFIRM DISCONNECT] to remove the SimpleFIN access key. Your saved data stays.");
                return;
            }
            ui.set_confirm_disconnect(false);
            match secrets::delete(secrets::SIMPLEFIN_ACCESS_URL) {
                Ok(()) => {
                    ui.set_sfin_connected(false);
                    show_info(&ui, "Disconnected. To reconnect, create a new setup token on SimpleFIN Bridge.");
                }
                Err(e) => show_error(&ui, &e),
            }
        });
    }
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        ui.on_export_backup(move || {
            let ui = weak.unwrap();
            let pass = ui.get_backup_passphrase().to_string();
            if pass.chars().count() < backup::MIN_PASSPHRASE {
                show_error(&ui, &anyhow::anyhow!("Enter a passphrase of at least {} characters first.", backup::MIN_PASSPHRASE));
                return;
            }
            let name = format!("finance-backup-{}.{}", Local::now().format("%Y-%m-%d"), backup::EXTENSION);
            let Some(path) = rfd::FileDialog::new()
                .set_title("Export backup")
                .set_file_name(&name)
                .add_filter("Finance backup", &[backup::EXTENSION])
                .save_file()
            else {
                return;
            };
            let st = st.borrow();
            match backup::export(&st.conn, &st.data_dir, &path, &pass, ui.get_include_connection()) {
                Ok(summary) => show_info(
                    &ui,
                    format!(
                        "Exported {} to {}. Keep the file and passphrase private: together they unlock your bank data.",
                        summary.describe(),
                        path.display()
                    ),
                ),
                Err(e) => show_error(&ui, &e),
            }
        });
    }
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        ui.on_import_backup(move || {
            let ui = weak.unwrap();
            let Some(path) = rfd::FileDialog::new()
                .set_title("Import backup")
                .add_filter("Finance backup", &[backup::EXTENSION])
                .pick_file()
            else {
                return;
            };
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            st.borrow_mut().pending_import = Some(path);
            ui.set_import_pending(s(name));
            show_info(
                &ui,
                "Enter the backup's passphrase above, then click [CONFIRM IMPORT].",
            );
        });
    }
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        ui.on_cancel_import(move || {
            st.borrow_mut().pending_import = None;
            let ui = weak.unwrap();
            ui.set_import_pending(s(""));
            show_info(&ui, "Import cancelled. Nothing changed.");
        });
    }
    {
        let (st, weak, busy) = (st.clone(), ui.as_weak(), busy.clone());
        ui.on_confirm_import(move || {
            let ui = weak.unwrap();
            if busy.load(Ordering::SeqCst) {
                show_error(
                    &ui,
                    &anyhow::anyhow!("Wait for the sync to finish, then try again."),
                );
                return;
            }
            let mut st = st.borrow_mut();
            let Some(path) = st.pending_import.clone() else {
                return;
            };
            let pass = ui.get_backup_passphrase().to_string();
            let data_dir = st.data_dir.clone();
            match backup::import(&mut st.conn, &data_dir, &path, &pass) {
                Ok((summary, safety)) => {
                    st.pending_import = None;
                    ui.set_import_pending(s(""));
                    ui.set_backup_passphrase(s(""));
                    if ui.get_panel() == "welcome" {
                        ui.set_panel(s("dash"));
                    }
                    show_info(
                        &ui,
                        format!(
                            "Imported {}. Your previous data was saved to {}.",
                            summary.describe(),
                            safety.display()
                        ),
                    );
                }
                Err(e) => show_error(&ui, &e),
            }
            drop(st);
            if let Ok(v) = secrets::get(secrets::SIMPLEFIN_ACCESS_URL) {
                ui.set_sfin_connected(v.is_some());
            }
            ui.invoke_navigated(ui.get_panel());
        });
    }
    {
        let (st, weak, busy, path) = (st.clone(), ui.as_weak(), busy.clone(), db_path.clone());
        ui.on_reset_app(move || {
            let ui = weak.unwrap();
            if !ui.get_confirm_reset() {
                ui.set_confirm_reset(true);
                show_info(&ui, "This deletes all data on this computer. Click [YES, DELETE ALL DATA] to continue.");
                return;
            }
            ui.set_confirm_reset(false);
            if busy.load(Ordering::SeqCst) {
                show_error(&ui, &anyhow::anyhow!("Wait for the sync to finish, then try again."));
                return;
            }
            let mut st = st.borrow_mut();
            let result = (|| -> Result<()> {
                // Close the database before deleting it.
                st.conn = db::open_in_memory()?;
                db::wipe_files(&st.data_dir, true)?;
                secrets::delete(secrets::SIMPLEFIN_ACCESS_URL)?;
                st.conn = db::open(&path)?;
                Ok(())
            })();
            let today = first_of_month(Local::now().date_naive());
            st.month = today;
            st.txn_month = today;
            st.learn = None;
            st.pending_import = None;
            ui.set_sfin_connected(false);
            ui.set_setup_token(s(""));
            ui.set_backup_passphrase(s(""));
            ui.set_import_pending(s(""));
            ui.set_search(s(""));
            ui.set_account_filter(0);
            ui.set_category_filter(0);
            ui.set_learn_visible(false);
            ui.set_interval_index(2);
            refresh_all(&mut st, &ui);
            match result {
                Ok(()) => {
                    ui.set_panel(s("welcome"));
                    show_info(&ui, "All data was deleted. Finance is back to its first-run state.");
                }
                Err(e) => show_error(&ui, &e),
            }
        });
    }
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        ui.on_open_data_folder(move || {
            let ui = weak.unwrap();
            let dir = st.borrow().data_dir.clone();
            match reveal_in_file_manager(&dir) {
                Ok(()) => show_info(&ui, format!("Opened {}", dir.display())),
                Err(e) => show_error(&ui, &e),
            }
        });
    }
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        ui.on_export_csv(move || {
            let ui = weak.unwrap();
            let Some(path) = rfd::FileDialog::new()
                .set_file_name("transactions.csv")
                .save_file()
            else {
                return;
            };
            match export_csv(&st.borrow().conn, &path) {
                Ok(n) => show_info(
                    &ui,
                    format!("Exported {n} transactions to {}.", path.display()),
                ),
                Err(e) => show_error(&ui, &e),
            }
        });
    }

    // Auto sync: once at launch if due, then checked every minute.
    if sync_due(&st.borrow().conn, ui.get_interval_index()) {
        start_sync(&ui, &busy, &db_path);
    }
    let timer = slint::Timer::default();
    {
        let (st, weak, busy, path) = (st.clone(), ui.as_weak(), busy.clone(), db_path.clone());
        timer.start(
            slint::TimerMode::Repeated,
            std::time::Duration::from_secs(60),
            move || {
                let ui = weak.unwrap();
                let st = st.borrow();
                let _ = refresh_bar(&st, &ui);
                if !busy.load(Ordering::SeqCst) && sync_due(&st.conn, ui.get_interval_index()) {
                    start_sync(&ui, &busy, &path);
                }
            },
        );
    }

    ui.run()?;
    Ok(())
}

/// Shows the data folder in Finder / Explorer (with finance.db selected) or
/// the Linux file manager.
fn reveal_in_file_manager(dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    let db = db::db_path(dir);
    let mut cmd = if cfg!(target_os = "macos") {
        let mut c = std::process::Command::new("open");
        if db.exists() {
            c.arg("-R").arg(&db);
        } else {
            c.arg(dir);
        }
        c
    } else if cfg!(windows) {
        let mut c = std::process::Command::new("explorer");
        if db.exists() {
            c.arg(format!("/select,{}", db.display()));
        } else {
            c.arg(dir);
        }
        c
    } else {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(dir);
        c
    };
    cmd.spawn()
        .with_context(|| format!("opening {} in the file manager", dir.display()))?;
    Ok(())
}

fn open_bridge(ui: &AppWindow, msg: &str) {
    match webbrowser::open(simplefin::BRIDGE_URL) {
        Ok(()) => show_info(ui, msg),
        Err(e) => show_error(
            ui,
            &anyhow::anyhow!("could not open {}: {e}", simplefin::BRIDGE_URL),
        ),
    }
}

fn add_contains_rule(conn: &Connection, pattern: &str, category_id: i64) -> Result<usize> {
    db::add_rule(
        conn,
        &Rule {
            id: 0,
            field: RuleField::Any,
            match_type: MatchType::Contains,
            pattern: pattern.to_string(),
            account_id: None,
            min_cents: None,
            max_cents: None,
            category_id,
            priority: 0,
        },
    )?;
    categorize::apply_all(conn)
}

fn export_csv(conn: &Connection, path: &Path) -> Result<usize> {
    let rows = db::list_txns(conn, &db::TxnFilter::default())?;
    let mut w = csv::Writer::from_path(path)?;
    w.write_record([
        "date",
        "account",
        "description",
        "merchant",
        "category",
        "amount",
        "pending",
        "transfer",
        "notes",
    ])?;
    for r in &rows {
        let t = &r.txn;
        w.write_record([
            t.date.to_string(),
            r.account_label.clone(),
            t.name.clone(),
            t.merchant_name.clone().unwrap_or_default(),
            r.category_name.clone().unwrap_or_default(),
            format!("{:.2}", t.amount_cents as f64 / 100.0),
            t.pending.to_string(),
            t.is_transfer.to_string(),
            t.notes.clone().unwrap_or_default(),
        ])?;
    }
    w.flush()?;
    Ok(rows.len())
}
