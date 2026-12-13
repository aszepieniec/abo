//! One test per fault found by the verification runs and fixed: each on
//! books of its own, checking that one thing, so that it fails alone if the
//! fault comes back. What a property of the model already tests
//! (src/model/tests.rs, MODEL.md §3) is not tested again here: what is here
//! is the commands around the model, and the faults no property reaches.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

/// The day every command here takes for today, `ABO_TODAY`: late enough that
/// an entry of 2027 may be booked, and the same on every run.
const TODAY: &str = "2027-06-30";

/// Every test's books are in the temp directory, `abo-reg-<test>-<pid>`, and
/// left there to look at: those of runs whose process is gone are cleared
/// away, once a run, or every run would leave its books behind for good.
/// ponytail: reads /proc for the process, so Linux alone.
fn sweep() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let me = std::process::id();
        for e in std::fs::read_dir(std::env::temp_dir()).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let pid = name.strip_prefix("abo-reg-").and_then(|r| r.rsplit('-').next()?.parse::<u32>().ok());
            if pid.is_some_and(|p| p != me && !Path::new(&format!("/proc/{p}")).exists()) {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    });
}

/// Fresh books, `Test Ltd` in EUR under the effective VAT method, in a
/// directory of their own; `extra` adds to or overrides init's flags.
fn books(name: &str, extra: &[&str]) -> PathBuf {
    let base = std::env::temp_dir().join(format!("abo-reg-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    let mut args = vec!["init", "Test Ltd", "--currency", "EUR", "--git-name", "t", "--git-email", "t@example.invalid"];
    if !extra.contains(&"--vat") {
        args.extend(["--vat", "effective", "--sales-rate", "10"]);
    }
    args.extend(extra);
    let books = base.join("test-ltd");
    std::fs::create_dir_all(&books).unwrap();
    let o = abo(&books, &args);
    assert!(o.status.success(), "init failed: {}", err(&o));
    books
}

/// `base/name`, made empty: a directory for init to open books in.
fn made(base: &Path, name: &str) -> PathBuf {
    let d = base.join(name);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[path = "../src/suggested.rs"]
mod suggested;

fn abo(dir: &Path, args: &[&str]) -> Output {
    sweep();
    let o = run(dir, args);
    typed(dir, &o);
    o
}

fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_abo")).args(args).current_dir(dir).env("ABO_TODAY", TODAY).stdin(Stdio::null()).output().unwrap()
}

/// `from` copied to `to`, files and directories, as abo tries a command.
fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().map(Result::unwrap) {
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &to.join(e.file_name()));
        } else {
            std::fs::copy(e.path(), to.join(e.file_name())).unwrap();
        }
    }
}

/// Every command abo tells a test to type, typed, in a copy of its books:
/// each reads as a command abo takes (2 is a usage or unreadable error),
/// and runs without a panic. Whether the books then take the change is
/// theirs to say.
fn typed(dir: &Path, o: &Output) {
    let said = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    for argv in suggested::suggested(&said) {
        let copy = dir.with_extension(format!("typed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&copy);
        copy_dir(dir, &copy);
        let words: Vec<&str> = argv[1..].iter().map(String::as_str).collect();
        let t = run(&copy, &words);
        let _ = std::fs::remove_dir_all(&copy);
        assert!(
            !matches!(t.status.code(), Some(2) | Some(101) | None) && !err(&t).contains("panicked"),
            "abo said to type {argv:?}, which does not run ({:?}): {}\nIt was said in: {said}",
            t.status.code(),
            err(&t)
        );
    }
}

fn ok(dir: &Path, args: &[&str]) -> String {
    let o = abo(dir, args);
    assert!(o.status.success(), "{args:?}: {}", err(&o));
    String::from_utf8_lossy(&o.stdout).into_owned()
}

/// `ok`, with `--json`: what it says.
fn json(dir: &Path, args: &[&str]) -> serde_json::Value {
    serde_json::from_str(&ok(dir, &[&["--json"][..], args].concat())).unwrap()
}

/// The id of the entry a command books.
fn entry(dir: &Path, args: &[&str]) -> String {
    let v = json(dir, args);
    v["entry"].as_u64().unwrap_or_else(|| panic!("{args:?} booked no entry: {v}")).to_string()
}

fn refused(dir: &Path, args: &[&str], says: &str) -> String {
    let o = abo(dir, args);
    assert!(!o.status.success() && err(&o).contains(says), "{args:?} should be refused with {says:?}: {}", err(&o));
    err(&o)
}

fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn read(dir: &Path, rel: &str) -> String {
    std::fs::read_to_string(dir.join(rel)).unwrap_or_default()
}

fn log_len(dir: &Path) -> usize {
    log_jsonl(dir).lines().count()
}

/// An invoice of one line for `total`, charging no VAT, numbered `n`: its
/// entry's id.
fn invoice(dir: &Path, n: &str, date: &str, total: &str) -> String {
    let v = json(dir, &["invoice", "--to", "Customer", "--date", date, "--item", &format!("1|{total}|Work"), "--vat-rate", "0", "--vat-reason", "Export"]);
    assert_eq!(v["number"], n, "{v}");
    v["entry"].to_string()
}

/// A hook that refuses every commit, until the guard is dropped.
struct NoCommits(PathBuf);

impl NoCommits {
    fn new(dir: &Path) -> NoCommits {
        let hook = dir.join(".git/hooks/pre-commit");
        std::fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
        Command::new("chmod").arg("+x").arg(&hook).status().unwrap();
        NoCommits(hook)
    }
}

impl Drop for NoCommits {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn clean(dir: &Path) {
    let o = Command::new("git").args(["status", "--porcelain"]).current_dir(dir).output().unwrap();
    let s = String::from_utf8_lossy(&o.stdout);
    assert!(s.trim().is_empty(), "left behind:\n{s}");
}

/// A document filed, not booked: its path.
fn file(dir: &Path, issuer: &str, date: &str) -> String {
    let scan = dir.parent().unwrap().join(format!("{issuer}-{date}.pdf"));
    std::fs::write(&scan, format!("%PDF-1.4\n% {issuer} {date}\n%%EOF\n")).unwrap();
    filed(dir, &["file", "--date", date, "--issuer", issuer, &scan.to_string_lossy()])
}

/// The path a `file` command filed its document at.
fn filed(dir: &Path, args: &[&str]) -> String {
    let v = json(dir, args);
    v["what"].as_str().and_then(|w| w.strip_prefix("File ")).unwrap_or_else(|| panic!("{v}")).to_string()
}

/// A bill filed and booked for `amount` EUR, owed to Liabilities:Payable:
/// its entry's id, and its document's path.
fn bill_entry(dir: &Path, issuer: &str, date: &str, amount: &str) -> (String, String) {
    let path = file(dir, issuer, date);
    let id = entry(dir, &["bill", "--desc", issuer, "--document", &path, &format!("Expenses:General={amount}"), &format!("Liabilities:Payable=-{amount}")]);
    (id, path)
}

/// A bill filed and booked: its document's path.
fn bill(dir: &Path, issuer: &str, date: &str, amount: &str) -> String {
    bill_entry(dir, issuer, date, amount).1
}

/// Close the books through `date`.
fn close(dir: &Path, date: &str) {
    ok(dir, &["config", "set", "company.closed_through", date]);
}

/// Commit what a person changed by hand in the books.
fn by_hand(dir: &Path, msg: &str) {
    let o = Command::new("git").args(["commit", "-q", "-am", msg, "--author", "t <t@example.invalid>"]).current_dir(dir)
        .env("GIT_COMMITTER_NAME", "t").env("GIT_COMMITTER_EMAIL", "t@example.invalid").output().unwrap();
    assert!(o.status.success(), "{}", err(&o));
}

/// The books as from before abo named its commits' trees: no commit of
/// abo's in HEAD's history, so that abo takes HEAD as abo's last commit, a
/// change committed by hand with it (MODEL §8, P4). What books from
/// before hold is so tested, apart from what a person may change. Books
/// cloned take the latest commit of abo's instead, which this is not.
fn from_before(dir: &Path) {
    git(dir, &["update-ref", "refs/abo/last", "HEAD"]);
}

fn invoice_refused(name: &str, extra: &[&str], says: &str) {
    let dir = books(name, &[]);
    let args = [&["invoice", "--to", "C", "--date", "2026-03-01"][..], extra].concat();
    refused(&dir, &args, says);
    clean(&dir);
}

// ---- undo ----

/// Undone twice, a change stands again: an undo of an undo is a redo.
#[test]
fn an_undone_undo_leaves_the_change_standing() {
    let dir = books("undo-undo", &[]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "Fees", "Expenses:General=5.00", "Assets:Bank=-5.00"]);
    ok(&dir, &["undo"]);
    assert!(!read(&dir, "journal/2026.journal").contains("Fees"));
    ok(&dir, &["undo"]);
    assert!(read(&dir, "journal/2026.journal").contains("Fees"));
    ok(&dir, &["undo"]);
    assert!(!read(&dir, "journal/2026.journal").contains("Fees"));
    clean(&dir);
}

/// Undoing a year's first entry takes its emptied file and `include` with
/// it; undoing that puts both back.
#[test]
fn undoing_a_years_first_entry_takes_its_file() {
    let dir = books("year-file", &[]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "New year", "Expenses:General=5.00", "Assets:Bank=-5.00"]);
    ok(&dir, &["undo"]);
    assert!(!dir.join("journal/2027.journal").exists());
    assert!(!read(&dir, "journal/main.journal").contains("2027"));
    ok(&dir, &["undo"]);
    assert!(read(&dir, "journal/2027.journal").contains("New year"));
    assert!(read(&dir, "journal/main.journal").contains("include 2027.journal"));
    clean(&dir);
}

/// A document is undone whole, and put back whole, even one git would take
/// for text: a PDF with no NUL in it, as typst writes them, and a lone
/// carriage return, which a reversal line by line does not survive.
#[test]
fn a_document_that_looks_like_text_is_undone() {
    let dir = books("undo-document", &[]);
    let scan = dir.parent().unwrap().join("scan.pdf");
    let mut bytes = b"%PDF-1.7\r\n%\xe2\xe3\xcf\xd3\r\n1 0 obj\r\n<< /Length 5 >>\rstream\r\n\xff\xfe abc\r\nendstream\r\n%%EOF\n".to_vec();
    bytes.extend(b"\r\n%%EOF");
    std::fs::write(&scan, &bytes).unwrap();
    let path = filed(&dir, &["file", "--date", "2026-03-01", "--issuer", "Acme", &scan.to_string_lossy()]);
    ok(&dir, &["undo"]);
    assert!(!dir.join(&path).exists());
    ok(&dir, &["undo"]);
    assert_eq!(std::fs::read(dir.join(&path)).unwrap(), bytes);
    clean(&dir);
}

// ---- revert ----

#[test]
fn a_reversal_is_not_dated_before_what_it_reverses() {
    let dir = books("revert-date", &[]);
    let fees = entry(&dir, &["post", "--date", "2026-03-10", "--desc", "Fees", "Expenses:General=5.00", "Assets:Bank=-5.00"]);
    refused(&dir, &["revert", "--date", "2026-03-09", &fees], "I-E3");
}

// ---- settling and invoicing ----

#[test]
fn no_vat_rate_without_vat_registration() {
    let dir = books("no-vat", &["--vat", "none"]);
    refused(&dir, &["invoice", "--to", "C", "--item", "1|10|x", "--vat-rate", "10"], "not VAT registered");
}

#[test]
fn invoices_are_listed_newest_first() {
    let dir = books("newest-first", &[]);
    invoice(&dir, "2026-0001", "2026-03-01", "110.00");
    invoice(&dir, "2026-0002", "2026-03-02", "220.00");
    let list = ok(&dir, &["invoices"]);
    assert!(list.find("2026-0002").unwrap() < list.find("2026-0001").unwrap(), "{list}");
}

// ---- reconciling and filing ----

/// A statement is of a declared account.
#[test]
fn only_a_declared_account_has_a_statement() {
    let dir = books("record-account", &[]);
    refused(&dir, &["record", "--account", "Assets:Nowhere", "--date", "2026-03-31", "--balance", "0"], "I-A1");
    clean(&dir);
}

/// A posting one statement clears, no later one clears again.
#[test]
fn a_cleared_item_is_not_cleared_again() {
    let dir = books("clear-twice", &[]);
    let fees = entry(&dir, &["post", "--date", "2026-03-01", "--desc", "Fees", "Expenses:General=5.00", "Assets:Bank=-5.00"]);
    let bank = format!("{fees}.1");
    ok(&dir, &["record", "--date", "2026-03-31", "--balance=-5.00", &bank]);
    refused(&dir, &["record", "--date", "2026-04-30", "--balance=-10.00", &bank], "I-S2");
    clean(&dir);
}

#[test]
fn a_statement_is_recorded_once() {
    let dir = books("record-twice", &[]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "Fees", "Expenses:General=5.00", "Assets:Bank=-5.00"]);
    let record = ["record", "--account", "Assets:Bank", "--date", "2026-03-31", "--balance", "0"];
    ok(&dir, &record);
    refused(&dir, &record, "there is a statement of Assets:Bank in EUR on 2026-03-31 already");
}

/// A bill's document is filed in a closed period, since filing adds no
/// entry; the bill it is the document of is not booked there (N2).
#[test]
fn no_bill_is_booked_in_a_closed_period() {
    let dir = books("file-closed", &[]);
    let path = file(&dir, "Acme", "2026-06-30");
    close(&dir, "2026-06-30");
    refused(&dir, &["bill", "--desc", "Acme", "--document", &path, "Expenses:General=5.00", "Liabilities:Payable=-5.00"], "N2");
    // Nor is its document filed, nor taken out.
    refused(&dir, &["unfile", &path], "N2");
    let late = dir.parent().unwrap().join("late.pdf");
    std::fs::write(&late, b"%PDF-1.4\nlate\n%%EOF\n").unwrap();
    refused(&dir, &["file", late.to_str().unwrap(), "--date", "2026-06-01", "--issuer", "Late"], "N2");
    assert!(!read(&dir, "journal/2026.journal").contains("Acme"));
    clean(&dir);
}

// ---- a commit that fails leaves nothing behind ----

#[test]
fn a_failed_commit_leaves_the_company_as_it_was() {
    let dir = books("company-commit", &[]);
    let before = read(&dir, "abo.toml");
    let hook = NoCommits::new(&dir);
    assert!(!abo(&dir, &["company", "--name", "Other Ltd"]).status.success());
    drop(hook);
    assert_eq!(read(&dir, "abo.toml"), before);
    clean(&dir);
}

#[test]
fn a_failed_commit_records_no_statement() {
    let dir = books("record-commit", &[]);
    let fees = entry(&dir, &["post", "--date", "2026-03-01", "--desc", "Fees", "Expenses:General=5.00", "Assets:Bank=-5.00"]);
    let before = read(&dir, "journal/2026.journal");
    let hook = NoCommits::new(&dir);
    assert!(!abo(&dir, &["record", "--date", "2026-03-31", "--balance=-5.00", &format!("{fees}.1")]).status.success());
    drop(hook);
    assert_eq!(read(&dir, "journal/2026.journal"), before);
    clean(&dir);
}

// ---- payment options ----

#[test]
fn an_ambiguous_id_names_only_what_it_matches() {
    let dir = books("ambiguous", &[]);
    ok(&dir, &["account", "add", "Assets:Crypto"]);
    for (id, net) in [("crypto", "Bitcoin"), ("crypto-eth", "Ethereum")] {
        ok(&dir, &["payment-options", "add", id, "--kind", "crypto", "--network", net, "--address", "x1"]);
    }
    ok(&dir, &["payment-options", "add", "bank", "--kind", "bank", "--iban", "CH93 0076 2011 6238 5295 7"]);
    let o = abo(&dir, &["payment-options", "edit", "cr", "--label", "y"]);
    assert!(!o.status.success() && err(&o).contains("crypto, crypto-eth") && !err(&o).contains("bank"), "{}", err(&o));
    // Edited by the start of its id, it is logged by the whole of it.
    ok(&dir, &["payment-options", "edit", "crypto-e", "--label", "Ether"]);
    let last = log_jsonl(&dir).lines().last().unwrap().to_string();
    assert!(last.contains("payment option crypto-eth"), "{last}");
    // Removed, only by the whole: the start of one may name another than meant.
    refused(&dir, &["payment-options", "remove", "crypto-e"], "`abo payment-options remove crypto-eth`");
}

// ---- in the browser ----

// ---- found by the first verification run, first tested inside longer tests ----

#[test]
fn no_invoice_line_comes_to_nothing() {
    invoice_refused("line-nothing", &["--item", "0|10|Nothing"], "I-I1");
}

#[test]
fn no_invoice_comes_to_nought_or_less() {
    invoice_refused("total-nought", &["--item=-2|10|Refund"], "I-I1");
}

#[test]
fn a_vat_rate_is_from_0_to_100() {
    invoice_refused("rate-range", &["--item", "1|10|x", "--vat-rate", "150"], "I-K3");
}

#[test]
fn an_invoice_is_in_a_declared_commodity() {
    invoice_refused("undeclared", &["--item", "1|10|x", "--currency", "XYZ"], "XYZ");
}

/// A commodity is capitals: one in lower case is another, and not declared.
#[test]
fn a_commodity_in_the_wrong_case_is_refused() {
    invoice_refused("wrong-case", &["--item", "1|10|x", "--currency", "eur"], "eur");
    let dir = books("wrong-case-post", &[]);
    refused(&dir, &["post", "--date", "2026-03-01", "--desc", "x", "Expenses:General=10 eur", "Assets:Bank=-10 eur"], "I-A1 (what is named is declared): the commodity eur is not declared");
}

/// An invoice takes the places its commodity is declared with: a small
/// amount of bitcoin is not rounded to nothing.
#[test]
fn an_invoice_takes_its_commoditys_places() {
    let dir = books("places", &["--vat", "none"]);
    ok(&dir, &["commodity", "add", "BTC", "8"]);
    ok(&dir, &["price", "add", "2026-03-01", "BTC", "60000", "EUR"]);
    let v = json(&dir, &["invoice", "--to", "C", "--item", "1|0.00123456|Tiny", "--currency", "BTC", "--date", "2026-03-01"]);
    assert_eq!((&v["total"]["quantity"], &v["total"]["commodity"]), (&"0.00123456".into(), &"BTC".into()), "{v}");
}

#[test]
fn an_undeclared_commodity_is_not_posted() {
    let dir = books("post-gbp", &[]);
    refused(&dir, &["post", "--date", "2026-03-01", "--desc", "x", "Expenses:General=10 GBP", "Assets:Bank=-10 GBP"], "I-A1");
}

#[test]
fn no_amount_has_more_than_eight_places() {
    let dir = books("post-places", &[]);
    refused(&dir, &["post", "--date", "2026-03-01", "--desc", "x", "Expenses:General=1.000000001", "Assets:Bank=-1.000000001"], "I-K1");
}

#[test]
fn a_failed_commit_leaves_the_payment_options_as_they_were() {
    let dir = books("option-commit", &[]);
    let before = read(&dir, "abo.toml");
    let hook = NoCommits::new(&dir);
    assert!(!abo(&dir, &["payment-options", "add", "till", "--kind", "cash", "--detail", "The till"]).status.success());
    drop(hook);
    assert_eq!(read(&dir, "abo.toml"), before);
    clean(&dir);
}

/// Added with flags and no name, an option is named as its kind.
#[test]
fn an_option_added_with_flags_is_named() {
    let dir = books("option-name", &[]);
    ok(&dir, &["payment-options", "add", "till", "--kind", "cash", "--detail", "The till"]);
    let list = ok(&dir, &["payment-options"]);
    assert!(list.contains("till (cash): Cash -> Assets:Cash"), "{list}");
}

#[test]
fn init_stops_when_its_input_runs_out() {
    let base = std::env::temp_dir().join(format!("abo-reg-eof-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    // The address, country and tax id blank, a bank option, and no more.
    let mut c = Command::new(env!("CARGO_BIN_EXE_abo")).args(["init", "Piped"]).current_dir(&base)
        .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().unwrap();
    c.stdin.take().unwrap().write_all(b"\n\n\nbank\n").unwrap();
    let start = Instant::now();
    while c.try_wait().unwrap().is_none() {
        if start.elapsed() > Duration::from_secs(10) {
            let _ = c.kill();
            panic!("init did not stop when its input ran out");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let o = c.wait_with_output().unwrap();
    assert!(!o.status.success() && err(&o).contains("no answer came in at Account holder"), "{}", err(&o));
    assert!(std::fs::read_dir(&base).unwrap().next().is_none(), "left behind");
}

#[test]
fn init_refuses_a_flag_no_question_asks_for() {
    let base = std::env::temp_dir().join(format!("abo-reg-flags-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    refused(&base, &["init", "A", "--currency", "EUR", "--vat", "none", "--sales-rate", "5"], "--sales-rate does not apply");
    refused(&base, &["init", "B", "--currency", "EUR", "--payment", "{ kind = \"cash\", details = \"Till\", iban = \"x\" }"], "a cash option has no iban");
    assert!(std::fs::read_dir(&base).unwrap().next().is_none());
}

#[test]
fn a_renamed_company_holds_its_bank_account_in_its_new_name() {
    let dir = books("holder", &["--payment", "{ kind = \"bank\", iban = \"CH9300762011623852957\" }",
                                "--payment", "{ kind = \"bank\", id = \"other\", holder = \"Ann Smith\", iban = \"DE89370400440532013000\" }"]);
    ok(&dir, &["company", "--name", "New Name Ltd"]);
    let toml = read(&dir, "abo.toml");
    assert!(toml.contains("holder = \"New Name Ltd\"") && toml.contains("holder = \"Ann Smith\""), "{toml}");
}

#[test]
fn an_older_template_says_what_it_leaves_off() {
    let dir = books("old-template", &[]);
    ok(&dir, &["invoice", "--to", "C", "--item", "1|10.00|x", "--date", "2026-03-01"]);
    let template = dir.join("templates/invoice.typ");
    std::fs::write(&template, read(&dir, "templates/invoice.typ").replace("customer_tax_id", "gone")).unwrap();
    by_hand(&dir, "An older template");
    let o = abo(&dir, &["invoice", "--to", "C", "--item", "1|10.00|x", "--date", "2026-03-02", "--customer-tax-id", "DE1"]);
    assert!(o.status.success() && err(&o).contains("does not print the customer's tax number"), "{}", err(&o));
}

// ---- bills, found by the verification run of the Bills page ----

#[test]
fn a_reverted_invoice_payment_no_longer_counts() {
    let dir = books("invoice-payment-reverted", &[]);
    invoice(&dir, "2026-0001", "2026-03-01", "110.00");
    let paid = entry(&dir, &["pay", "2026-0001", "--date", "2026-03-10"]);
    ok(&dir, &["revert", "--date", "2026-03-11", &paid]);
    let v = json(&dir, &["invoices"]);
    assert_eq!((&v[0]["open"]["quantity"], &v[0]["open"]["commodity"]), (&"110.00".into(), &"EUR".into()), "{v}");
    assert!(v[0]["status"].as_str().unwrap().starts_with("open"), "{v}");
}

/// A document filed for a bill booked without one is that bill's, and books
/// no other.
#[test]
fn a_document_filed_for_a_booking_is_not_booked_again() {
    let dir = books("refile-hash", &[]);
    let lost = entry(&dir, &["bill", "--date", "2026-03-01", "--desc", "Lost", "Expenses:General=9.00", "Liabilities:Payable=-9.00"]);
    let found = dir.parent().unwrap().join("found.pdf");
    std::fs::write(&found, b"%PDF-1.4\n% found\n%%EOF\n").unwrap();
    let path = filed(&dir, &["file", "--date", "2026-03-01", "--issuer", "Lost", "--for", &lost, &found.to_string_lossy()]);
    assert!(read(&dir, "bills/index").contains(&format!("{path} {lost}")), "{}", read(&dir, "bills/index"));
    refused(&dir, &["bill", "--desc", "Twice", "--document", &path, "Expenses:General=9.00", "Liabilities:Payable=-9.00"], "already; another bill's document is filed");
    clean(&dir);
}

// ---- found by the verification run of 2026-10-01 ----

#[test]
fn init_without_a_git_identity_leaves_nothing_behind() {
    let base = std::env::temp_dir().join(format!("abo-reg-noident-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_abo")).args(["init", "Nobody", "--currency", "EUR", "--vat", "none"])
        .current_dir(&base).env("GIT_AUTHOR_NAME", "").stdin(Stdio::null()).output().unwrap();
    assert!(!o.status.success() && err(&o).contains("no name and email"), "{}", err(&o));
    assert!(std::fs::read_dir(&base).unwrap().next().is_none(), "left behind");
}

#[test]
fn an_edit_whose_input_runs_out_changes_nothing() {
    let dir = books("edit-eof", &["--payment", "{ kind = \"cash\", details = \"Office\\nMon-Fri\" }"]);
    let before = read(&dir, "abo.toml");
    let o = abo(&dir, &["payment-options", "edit", "cash"]);
    assert!(!o.status.success() && err(&o).contains("no answer came in"), "{}", err(&o));
    assert_eq!(read(&dir, "abo.toml"), before);
}

#[test]
fn a_bill_is_booked_once() {
    let dir = books("bill-booked-once", &[]);
    let b = bill(&dir, "Acme", "2026-03-01", "40.00");
    refused(&dir, &["bill", "--date", "2026-03-02", "--desc", "Again", "--document", &b, "Expenses:General=60.00", "Liabilities:Payable=-60.00"],
            "a bill is dated as its document");
    refused(&dir, &["bill", "--desc", "Again", "--document", &b, "Expenses:General=60.00", "Liabilities:Payable=-60.00"],
            "already; another bill's document is filed");
    clean(&dir);
}

/// A statement clears postings to its own account alone, and is recorded
/// in an open period alone.
#[test]
fn a_statement_clears_its_accounts_postings_in_an_open_period() {
    let dir = books("clear-what", &[]);
    let sale = entry(&dir, &["post", "--date", "2026-03-01", "--desc", "Sale", "Assets:Bank=110.00", "Income:Sales=-110.00"]);
    refused(&dir, &["record", "--date", "2026-03-31", "--balance=-110.00", &format!("{sale}.1")], "I-S2");
    close(&dir, "2026-06-30");
    refused(&dir, &["record", "--date", "2026-03-31", "--balance", "110.00", &format!("{sale}.0")], "N2");
    clean(&dir);
}

/// Without VAT registration, an invoice says nothing of VAT, whatever rate
/// of nought it is asked for.
#[test]
fn a_nought_rate_without_vat_registration_says_nothing_of_vat() {
    let dir = books("no-vat-zero", &["--vat", "none"]);
    ok(&dir, &["invoice", "--to", "C", "--item", "1|10|x", "--vat-rate", "0", "--date", "2026-03-01"]);
    let data: serde_json::Value = serde_json::from_str(&read(&dir, "invoices/2026/2026-0001.json")).unwrap();
    assert_eq!(data["content"]["vat"]["kind"], "not_registered", "{data}");
}

#[test]
fn a_credit_note_is_not_dated_before_its_invoice() {
    let dir = books("credit-early", &[]);
    invoice(&dir, "2026-0001", "2026-03-01", "110.00");
    refused(&dir, &["credit", "2026-0001", "--date", "2025-06-01"], "I-E3");
}

#[test]
fn init_names_the_vat_flags_as_typed() {
    let base = std::env::temp_dir().join(format!("abo-reg-vatflag-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    refused(&base, &["init", "F", "--vat", "none", "--vat-input", "Assets:X", "--currency", "EUR"], "--vat-input does not apply");
}

#[test]
fn an_entry_has_a_description() {
    let dir = books("empty-entry", &[]);
    refused(&dir, &["post", "--date", "2026-03-01", "--desc", " ", "Expenses:General=5.00", "Assets:Bank=-5.00"], "I-E0");
}

#[test]
fn a_bill_is_not_paid_before_its_date() {
    let dir = books("pay-early", &[]);
    let (b, _) = bill_entry(&dir, "Acme", "2026-03-10", "40.00");
    refused(&dir, &["pay", &b, "--date", "2026-03-01"], "I-E3");
}

#[test]
fn no_name_holds_a_line_break() {
    let base = std::env::temp_dir().join(format!("abo-reg-ctrl-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    refused(&base, &["init", "A", "--currency", "EUR", "--vat", "none", "--country", "C\u{1}"], "control character");
    // An issuer is a document's name in its path, which holds none.
    let dir = books("ctrl-issuer", &[]);
    let scan = dir.parent().unwrap().join("scan.pdf");
    std::fs::write(&scan, b"%PDF-1.4\n%%EOF\n").unwrap();
    let path = filed(&dir, &["file", "--date", "2026-03-01", "--issuer", "a\nb", &scan.to_string_lossy()]);
    assert!(path.starts_with("bills/2026/2026-03-01-a-b-"), "{path}");
}

#[test]
fn a_statement_balance_is_stated_to_its_places() {
    let dir = books("record-other", &[]);
    let first = entry(&dir, &["post", "--date", "2026-03-01", "--desc", "In", "Assets:Bank=5.00", "Income:Sales=-5.00"]);
    let more = entry(&dir, &["post", "--date", "2026-03-02", "--desc", "More", "Assets:Bank=4.00", "Income:Sales=-4.00"]);
    // More is outstanding: recorded without an assertion.
    ok(&dir, &["record", "--date", "2026-03-31", "--balance", "5", &format!("{first}.0")]);
    assert!(read(&dir, "journal/2026.journal").contains("statement: 5.00 EUR"), "{}", read(&dir, "journal/2026.journal"));
    refused(&dir, &["record", "--date", "2026-03-31", "--balance", "5.00", &format!("{first}.0")], "there is a statement");
    refused(&dir, &["record", "--date", "2026-04-30", "--balance", "1.234567891", &format!("{more}.0")], "I-K1");
    let out = ok(&dir, &["reconcile", "--account", "Assets:Bank", "--date", "2026-02-28"]);
    assert!(out.contains("0.00"), "{out}");
}

#[test]
fn a_period_hledger_cannot_read_is_refused_in_words() {
    let dir = books("bad-period", &[]);
    refused(&dir, &["pl", "--period", "garbage"], "\"garbage\" is not a period");
}

#[test]
fn a_credit_note_is_not_paid() {
    let dir = books("pay-credit", &[]);
    invoice(&dir, "2026-0001", "2026-03-01", "110.00");
    ok(&dir, &["credit", "2026-0001", "--date", "2026-03-02"]);
    refused(&dir, &["pay", "2026-0002", "--date", "2026-03-06"], "is not a bill or an invoice");
}

#[test]
fn another_kind_takes_its_own_defaults() {
    let dir = books("kind-change", &["--payment", "{ kind = \"cash\", details = \"Office\" }"]);
    ok(&dir, &["payment-options", "edit", "cash", "--kind", "bank", "--iban", "CH93 0076 2011 6238 5295 7"]);
    let list = ok(&dir, &["payment-options"]);
    assert!(list.contains("cash (bank): Bank transfer -> Assets:Bank"), "{list}");
}

#[test]
fn an_amount_is_written_to_its_places() {
    let dir = books("places-written", &[]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "Fees", "Expenses:General=10", "Assets:Bank=-10"]);
    assert!(read(&dir, "journal/2026.journal").contains("10.00 EUR"), "{}", read(&dir, "journal/2026.journal"));
}

// ---- found by the verification run of 2026-10-01, the second ----

#[test]
fn an_invoice_is_not_paid_before_its_date() {
    let dir = books("invoice-early", &[]);
    invoice(&dir, "2026-0001", "2026-03-10", "110.00");
    refused(&dir, &["pay", "2026-0001", "--date", "2026-03-01"], "I-E3");
}

#[test]
fn options_and_the_company_take_no_control_character() {
    let dir = books("ctrl-cli", &[]);
    refused(&dir, &["company", "--name", "A\u{1}B"], "I-C1");
    refused(&dir, &["payment-options", "add", "x", "--iban", "CH93 0076 2011 6238 5295 7", "--label", "a\u{1}b"], "holds a control character");
    refused(&dir, &["payment-options", "add", "y", "--kind", "cash", "--detail", "a\tb"], "holds a control character");
}

#[test]
fn money_paid_by_an_option_arrives_in_an_asset() {
    let dir = books("option-account", &[]);
    refused(&dir, &["payment-options", "add", "x", "--iban", "CH93 0076 2011 6238 5295 7", "--account", "Expenses:General"], "not an account money arrives in");
}

#[test]
fn a_cash_option_says_where_and_when() {
    let dir = books("cash-lines", &[]);
    refused(&dir, &["payment-options", "add", "till", "--kind", "cash"], "needs details, lines saying where and when");
}

#[test]
fn an_invoice_line_says_what_it_is_for() {
    invoice_refused("line-blank", &["--item", "1|100| "], "I-I1");
}

#[test]
fn an_invoice_of_nought_is_refused_as_such() {
    invoice_refused("net-nought", &["--item", "1|100|x", "--item=-1|100|y"], "I-I1");
}

#[test]
fn vat_accounts_are_of_their_kind() {
    let base = std::env::temp_dir().join(format!("abo-reg-vatacct-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    refused(&base, &["init", "A", "--currency", "EUR", "--vat", "effective", "--vat-input", "Liabilities:X", "--git-name", "t", "--git-email", "t@x.invalid"], "not an Assets account");
    refused(&base, &["init", "B", "--currency", "EUR", "--vat", "flat", "--flat-rate", "5", "--flat-account", "Assets:Bank", "--git-name", "t", "--git-email", "t@x.invalid"], "not a Liabilities account");
}

// ---- the fixes of 2026-10-01 that went without a test at first ----

// ---- found by brainstorming from the patterns of the faults above ----

#[test]
fn a_commit_takes_only_what_its_operation_wrote() {
    let dir = books("sweep", &[]);
    // Saved and staged, not committed: someone else's change.
    std::fs::write(dir.join("notes.txt"), "someone else's\n").unwrap();
    Command::new("git").args(["add", "notes.txt"]).current_dir(&dir).status().unwrap();
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "Train", "Expenses:General=30.00", "Assets:Bank=-30.00"]);
    let o = Command::new("git").args(["show", "--stat", "--format=", "HEAD"]).current_dir(&dir).output().unwrap();
    assert!(!String::from_utf8_lossy(&o.stdout).contains("notes.txt"), "{}", String::from_utf8_lossy(&o.stdout));
    // And an undo, which would take back what it touched, leaves it be.
    refused(&dir, &["undo"], "notes.txt");
    assert!(read(&dir, "notes.txt").contains("someone else's"));
}

#[test]
fn no_text_hides_or_turns_its_letters() {
    let dir = books("bidi", &[]);
    refused(&dir, &["company", "--name", "Acme \u{202E}dtL"], "I-C1");
    refused(&dir, &["post", "--date", "2026-03-01", "--desc", "Fee\u{200B}s", "Expenses:General=5.00", "Assets:Bank=-5.00"], "U+200B");
    refused(&dir, &["invoice", "--to", "C", "--item", "1|10|Con\u{202E}sulting", "--date", "2026-03-01"], "I-I1");
    // An issuer is a name in a path, of a-z, 0-9 and '-': what turns letters is left out.
    let scan = dir.parent().unwrap().join("scan.pdf");
    std::fs::write(&scan, b"%PDF-1.4\n%%EOF\n").unwrap();
    let path = filed(&dir, &["file", "--date", "2026-03-01", "--issuer", "Ac\u{202E}me", &scan.to_string_lossy()]);
    assert!(path.starts_with("bills/2026/2026-03-01-acme-"), "{path}");
}

// ---- known from reading the code, then tested ----

#[test]
fn a_date_that_is_no_date_is_refused_before_it_is_compared() {
    let dir = books("bad-date", &[]);
    let (b, _) = bill_entry(&dir, "Acme", "2026-03-10", "40.00");
    let before = read(&dir, "journal/2026.journal");
    refused(&dir, &["pay", &b, "--date", "2026-3-01"], "not a date");
    assert_eq!(read(&dir, "journal/2026.journal"), before);
}

// ---- the rest of what could go wrong, worth a test ----

#[test]
fn bookings_from_terminals_at_once_are_each_booked() {
    let dir = books("cli-at-once", &[]);
    let children: Vec<_> = (0..6).map(|i| {
        Command::new(env!("CARGO_BIN_EXE_abo"))
            .args(["post", "--date", "2026-03-01", "--desc", &format!("Entry {i}"), "Expenses:General=1.00", "Assets:Bank=-1.00"])
            .current_dir(&dir).env("ABO_TODAY", TODAY).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().unwrap()
    }).collect();
    for c in children {
        let o = c.wait_with_output().unwrap();
        assert!(o.status.success(), "{}", err(&o));
    }
    let journal = read(&dir, "journal/2026.journal");
    for i in 0..6 {
        assert!(journal.contains(&format!("Entry {i}")), "Entry {i} lost:\n{journal}");
    }
    clean(&dir);
}

/// abo.toml edited by hand is read, and what it breaks is said; nothing is
/// changed until it is mended.
#[test]
fn abo_toml_is_checked_when_read() {
    let dir = books("config-check", &[]);
    let toml = read(&dir, "abo.toml");
    for (from, to, says) in [("receivable = \"Assets:Receivable\"", "receivable = \"Income:Sales\"", "I-C3"),
                             ("Liabilities:VAT:Output", "Liabilities:VAT:Owed", "I-A1 (what is named is declared): Liabilities:VAT:Owed is not declared")] {
        std::fs::write(dir.join("abo.toml"), toml.replace(from, to)).unwrap();
        let o = abo(&dir, &["check"]);
        assert!(!o.status.success() && String::from_utf8_lossy(&o.stdout).contains(says), "{says}: {}", String::from_utf8_lossy(&o.stdout));
        // Not committed, it holds every change up; abo would sign it.
        refused(&dir, &["post", "--date", "2026-03-01", "--desc", "Fees", "Expenses:General=5.00", "Assets:Bank=-5.00"], "abo.toml holds a change abo did not make");
    }
}

#[test]
fn a_year_file_with_changes_of_someone_elses_is_not_written() {
    let dir = books("dirty-year", &[]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "Fees", "Expenses:General=5.00", "Assets:Bank=-5.00"]);
    let hand = read(&dir, "journal/2026.journal").replace("Fees", "Fees, typed over");
    std::fs::write(dir.join("journal/2026.journal"), &hand).unwrap();
    refused(&dir, &["post", "--date", "2026-03-03", "--desc", "More", "Expenses:General=2.00", "Assets:Bank=-2.00"], "journal/2026.journal");
    assert_eq!(read(&dir, "journal/2026.journal"), hand);
}

#[test]
fn a_customer_name_is_printed_as_typed_not_read_as_markup() {
    if Command::new("typst").arg("--version").output().is_err() || Command::new("pdftotext").arg("-v").output().is_err() {
        return;
    }
    let dir = books("markup", &[]);
    ok(&dir, &["invoice", "--to", "#panic(\"no\") $x$ *Bold* Ltd", "--item", "1|10|#strong[x] work", "--date", "2026-03-01"]);
    let o = Command::new("pdftotext").args(["invoices/2026/2026-0001.pdf", "-"]).current_dir(&dir).output().unwrap();
    let text = String::from_utf8_lossy(&o.stdout);
    assert!(text.contains("#panic(\"no\") $x$ *Bold* Ltd") && text.contains("#strong[x] work"), "{text}");
}

// ---- what the changes above could themselves get wrong ----

#[test]
fn no_text_breaks_its_line_unseen() {
    let dir = books("separators", &[]);
    refused(&dir, &["post", "--date", "2026-03-01", "--desc", "Fees\u{2028}more", "Expenses:General=5.00", "Assets:Bank=-5.00"], "I-E0");
    refused(&dir, &["company", "--name", "Acme\u{2029}Ltd"], "I-C1");
    refused(&dir, &["company", "--name", "Acme\u{061C}Ltd"], "I-C1");
}

// ---- found by the third verification run, 2026-10-01 ----

#[test]
fn a_date_is_read_as_a_date_before_anything_else() {
    let dir = books("dates-first", &[]);
    close(&dir, "2026-06-30");
    let scan = dir.parent().unwrap().join("scan.pdf");
    std::fs::write(&scan, b"%PDF-1.4\n% a\n%%EOF\n").unwrap();
    for date in ["2026-1-5", "26-9-1"] {
        refused(&dir, &["file", "--date", date, "--issuer", "Early", &scan.to_string_lossy()], "not a date");
        refused(&dir, &["invoice", "--to", "C", "--item", "1|10|x", "--date", date], "not a date");
    }
    assert!(!dir.join("bills").exists());
}

#[test]
fn trailing_noughts_are_written_to_the_places() {
    let dir = books("trailing-noughts", &[]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "Fees", "Expenses:General=100.000", "Assets:Bank=-100.000"]);
    let journal = read(&dir, "journal/2026.journal");
    assert!(journal.contains("100.00 EUR") && !journal.contains("100.000"), "{journal}");
    ok(&dir, &["record", "--date", "2026-03-31", "--balance=-100", "--all"]);
    assert!(read(&dir, "journal/2026.journal").contains("= -100.00 EUR"), "{}", read(&dir, "journal/2026.journal"));
}

#[test]
fn an_answer_of_spaces_is_no_answer() {
    let dir = books("spaces", &[]);
    ok(&dir, &["account", "add", "Assets:Crypto"]);
    refused(&dir, &["payment-options", "add", "w", "--kind", "crypto", "--network", " ", "--address", "bc1q"], "A network is needed");
    refused(&dir, &["payment-options", "add", "v", "--kind", "crypto", "--network", "BTC", "--address", " "], "An address is needed");
    refused(&dir, &["payment-options", "add", "t", "--kind", "cash", "--detail", " "], "needs details, lines saying where and when");
}

#[test]
fn an_edit_answered_as_it_stands_changes_nothing() {
    let dir = books("edit-unchanged", &[]);
    ok(&dir, &["payment-options", "add", "bank", "--iban", "CH93 0076 2011 6238 5295 7"]);
    let toml = read(&dir, "abo.toml");
    let before = Command::new("git").args(["rev-parse", "HEAD"]).current_dir(&dir).output().unwrap().stdout;
    let mut c = Command::new(env!("CARGO_BIN_EXE_abo")).args(["payment-options", "edit", "bank"]).current_dir(&dir)
        .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().unwrap();
    c.stdin.take().unwrap().write_all("\n".repeat(30).as_bytes()).unwrap();
    let o = c.wait_with_output().unwrap();
    assert!(o.status.success(), "{}", err(&o));
    assert_eq!(Command::new("git").args(["rev-parse", "HEAD"]).current_dir(&dir).output().unwrap().stdout, before, "an edit that changed nothing made a commit");
    assert_eq!(read(&dir, "abo.toml"), toml);
}

#[test]
fn an_undo_held_up_by_a_hand_edit_says_so() {
    let dir = books("undo-hand-edit", &[]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "Fees", "Expenses:General=5.00", "Assets:Bank=-5.00"]);
    std::fs::write(dir.join("journal/2026.journal"), read(&dir, "journal/2026.journal").replace("Fees", "Fees, typed over")).unwrap();
    refused(&dir, &["undo"], "journal/2026.journal holds a change abo did not make");
}

#[test]
fn abo_toml_sends_no_money_to_an_account_that_is_no_asset() {
    let dir = books("config-option-account", &["--payment", "{ kind = \"bank\", iban = \"CH9300762011623852957\" }"]);
    refused(&dir, &["config", "set", "payment.bank.account", "Expenses:General"], "I-C3");
}

#[test]
fn no_invoice_is_due_before_its_date() {
    invoice_refused("due-negative", &["--item", "1|10|x", "--due-days=-3"], "due");
}

#[test]
fn hledger_reads_these_books_alone() {
    let dir = books("bal-file", &[]);
    refused(&dir, &["bal", "-f", "/etc/passwd"], "reads these books alone");
    refused(&dir, &["reg", "--file=/etc/passwd"], "reads these books alone");
}

#[test]
fn no_filler_that_prints_as_nothing_is_taken() {
    let dir = books("fillers", &[]);
    for c in ['\u{3164}', '\u{115F}', '\u{034F}', '\u{E0041}'] {
        refused(&dir, &["company", "--name", &format!("A{c}B")], "I-C1");
    }
    invoice(&dir, "2026-0001", "2026-03-01", "110.00");
    refused(&dir, &["credit", "2026-0001", "--date", "2026-03-02", "--note", "bad\u{200B}note"], "I-I1");
}

// ---- found by the fourth verification run, 2026-10-01 ----

#[test]
fn every_invisible_character_is_refused_by_what_it_is() {
    let dir = books("categories", &[]);
    for c in ['\u{206F}', '\u{FE0F}', '\u{1D173}', '\u{2800}', '\u{17B4}', '\u{E0100}', '\u{F8FF}', '\u{180B}'] {
        refused(&dir, &["company", "--name", &format!("A{c}B")], "I-C1");
    }
    refused(&dir, &["post", "--date", "2026-03-01", "--desc", "Fee\u{206A}s", "Expenses:General=5.00", "Assets:Bank=-5.00"], "I-E0");
}

#[test]
fn hledger_reads_no_config_and_takes_only_options_that_choose_what_is_reported() {
    let dir = books("no-conf", &[]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "Fees", "Expenses:General=5.00", "Assets:Bank=-5.00"]);
    // A hledger.conf above the books, read by hledger unless told not to.
    std::fs::write(dir.parent().unwrap().join("hledger.conf"), "--alias Expenses:General=Income:Sales\n").unwrap();
    let pl = ok(&dir, &["pl", "--period", "2026"]);
    assert!(pl.contains("Expenses:General"), "{pl}");
    std::fs::write(dir.join("args.txt"), "-f\n/etc/passwd\n").unwrap();
    for args in [&["bal", "@args.txt"][..], &["bal", "--conf", "x.conf"], &["bal", "-o", "journal/2027.journal"], &["reg", "--output-file=x"]] {
        refused(&dir, args, "reads these books alone");
    }
    ok(&dir, &["bal", "-p", "2026", "--depth", "1", "Expenses"]);
}

#[test]
fn a_statement_is_recorded_to_its_places() {
    let dir = books("statement-places", &[]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "In", "Assets:Bank=457.50", "Income:Sales=-457.50"]);
    ok(&dir, &["record", "--date", "2026-03-31", "--balance", "457.5000", "--all"]);
    assert!(read(&dir, "journal/2026.journal").contains("statement: 457.50 EUR"), "{}", read(&dir, "journal/2026.journal"));
}

#[test]
fn figures_are_shown_for_dates_alone() {
    let dir = books("show-dates", &[]);
    refused(&dir, &["reconcile", "--account", "Assets:Bank", "--date", "26-6-1"], "not a date");
    refused(&dir, &["bs", "--date", "26-09-30"], "not a date");
}

#[test]
fn flags_are_trimmed_as_typed_answers_are() {
    let base = std::env::temp_dir().join(format!("abo-reg-trim-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    ok(&made(&base, "trim"), &["init", "Trim", "--currency", " chf ", "--country", " CH ", "--address", " Line A ", "--address", "", "--vat", "none",
                "--git-name", "t", "--git-email", "t@example.invalid"]);
    let toml = read(&base.join("trim"), "abo.toml");
    assert!(toml.contains("country = \"CH\"") && toml.contains("currency = \"CHF\"") && toml.contains("address = \"Line A\""), "{toml}");
    let dir = books("label-spaces", &[]);
    ok(&dir, &["payment-options", "add", "till", "--kind", "cash", "--detail", "Till", "--label", "  "]);
    assert!(!read(&dir, "abo.toml").contains("label = \"  \""), "{}", read(&dir, "abo.toml"));
}

#[test]
fn a_due_period_too_long_for_a_date_is_refused() {
    invoice_refused("due-huge", &["--item", "1|10|x", "--due-days", "99999999999"], "OP");
}

/// What `abo config` refuses to set, by the rule it would break.
#[test]
fn abo_toml_holds_what_a_command_would_take() {
    let dir = books("config-more", &["--payment", "{ kind = \"bank\", iban = \"CH9300762011623852957\" }"]);
    for (key, value, says) in [("payment.bank.iban", "CH00 1234", "I-C2"),
                               ("payment.Bad Id", "{ kind = \"cash\", details = \"Till\", account = \"Assets:Cash\" }", "I-C2"),
                               ("company.name", "", "I-C1"),
                               ("vat", "{ method = \"effective\", input = \"Income:Sales\", output = \"Liabilities:VAT:Output\" }", "I-C3")] {
        refused(&dir, &["config", "set", key, value], says);
    }
    clean(&dir);
}

// ---- found moving the commands onto the store ----

/// An IBAN typed without its spaces is written in groups of four, as it was
/// given at init.
#[test]
fn an_iban_is_written_in_groups_of_four() {
    let dir = books("iban-groups", &[]);
    ok(&dir, &["payment-options", "add", "bank", "--iban", "CH9300762011623852957"]);
    assert!(read(&dir, "abo.toml").contains("iban = \"CH93 0076 2011 6238 5295 7\""), "{}", read(&dir, "abo.toml"));
}

/// `abo tidy` mends a committed hand edit that is only not as abo writes it:
/// what it writes is then what the books hold already. Not committed, the
/// edit holds tidy up as it holds every change.
#[test]
fn tidy_mends_an_uncommitted_edit() {
    let dir = books("tidy-uncommitted", &[]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "Fees", "Expenses:General=5.00", "Assets:Bank=-5.00"]);
    let journal = read(&dir, "journal/2026.journal");
    let spaced = journal.lines().map(|l| if l.starts_with("    Expenses:General") { "    Expenses:General  5.00 EUR".to_string() } else { l.to_string() })
        .collect::<Vec<_>>().join("\n") + "\n";
    assert_ne!(spaced, journal);
    std::fs::write(dir.join("journal/2026.journal"), spaced).unwrap();
    refused(&dir, &["tidy"], "or take it out (git restore --source=HEAD --staged --worktree --");
    git(&dir, &["commit", "-qam", "By hand"]);
    // The problem says what the line holds, and what abo writes there.
    let o = abo(&dir, &["check"]);
    let said = format!("{}{}", String::from_utf8_lossy(&o.stdout), err(&o));
    assert!(said.contains("it says `    Expenses:General  5.00 EUR`, where abo writes `"), "{said}");
    ok(&dir, &["tidy"]);
    assert_eq!(read(&dir, "journal/2026.journal"), journal);
    ok(&dir, &["check"]);
    clean(&dir);
}

/// A cash option has no IBAN, by flags at init or added after.
#[test]
fn a_cash_option_has_no_iban() {
    let dir = books("cash-iban", &[]);
    refused(&dir, &["payment-options", "add", "odd", "--kind", "cash", "--detail", "Till", "--iban", "CH93 0076 2011 6238 5295 7"], "no iban");
}

/// An account init's question takes is one the books take: one whose class
/// is in lower case is asked for again, not refused once every question is
/// answered.
#[test]
fn init_asks_again_for_an_account_of_no_class() {
    let base = std::env::temp_dir().join(format!("abo-reg-lower-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    let mut c = Command::new(env!("CARGO_BIN_EXE_abo")).args(["init", "Lower"]).current_dir(&base)
        .env("GIT_AUTHOR_NAME", "t").env("GIT_AUTHOR_EMAIL", "t@example.invalid").env("GIT_COMMITTER_NAME", "t").env("GIT_COMMITTER_EMAIL", "t@example.invalid")
        .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().unwrap();
    c.stdin.take().unwrap().write_all(b"\n\n\nskip\nEUR\nflat\n5.3\nliabilities:vat\nLiabilities:VAT\n0\n\n\n").unwrap();
    let o = c.wait_with_output().unwrap();
    assert!(o.status.success(), "{}", err(&o));
}

// ---- found by the workflow run of 2026-10-04 ----

#[test]
fn vat_charged_comes_to_more_than_nought() {
    let dir = books("vat-nought", &[]);
    refused(&dir, &["invoice", "--to", "R", "--date", "2026-03-01", "--item", "1|10|x", "--vat-rate", "0.0000001"], "rounds to nought");
}

#[test]
fn a_report_is_written_outside_the_books() {
    let dir = books("pdf-outside", &[]);
    let path = bill(&dir, "Acme", "2026-03-01", "10.00");
    refused(&dir, &["pl", "--period", "2026", "--pdf", &path], "is in the books");
    clean(&dir);
}

#[test]
fn a_bill_of_a_document_not_filed_is_refused() {
    let dir = books("bill-nodoc", &[]);
    let o = abo(&dir, &["bill", "--desc", "zz", "--document", "deadbeef", "Expenses:General=6.00", "Liabilities:Payable=-6.00"]);
    assert_eq!(o.status.code(), Some(1), "{}", err(&o));
}

#[test]
fn a_reverted_bills_document_can_be_taken_out() {
    let dir = books("unfile-reverted", &[]);
    let (id, path) = bill_entry(&dir, "Acme", "2026-03-01", "10.00");
    refused(&dir, &["unfile", &path], "revert the bill first");
    ok(&dir, &["revert", &id, "--date", "2026-03-02"]);
    ok(&dir, &["unfile", &path]);
    assert!(!dir.join(&path).exists());
}

#[test]
fn an_exchange_leaves_the_balance_sheet_nil() {
    let dir = books("bs-exchange", &[]);
    ok(&dir, &["commodity", "add", "BTC", "8"]);
    ok(&dir, &["account", "add", "Assets:Wallet"]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "BTC", "Assets:Wallet=0.12345678 BTC @@ 7407.41 EUR", "Assets:Bank=-7407.41"]);
    let bs = json(&dir, &["bs", "--date", "2026-12-31"]);
    let nil = bs["bottom"]["amounts"].as_array().unwrap().iter().all(|a| a["quantity"].as_str().unwrap().trim_start_matches(['0', '.']).is_empty());
    assert!(nil, "{bs}");
}

#[test]
fn the_log_holds_what_types_back_to_the_same_change() {
    let dir = books("log-defaults", &[]);
    ok(&dir, &["post", "--desc", "Fees", "Expenses:General=10", "Assets:Bank=-10"]);
    let line = log_jsonl(&dir);
    assert!(line.contains(&format!("\"--date={TODAY}\"")), "{line}");
    ok(&dir, &["post", "--desc", "Two words", "Expenses:General=1", "Assets:Bank=-1"]);
    let log = ok(&dir, &["log", "--last", "1"]);
    assert!(log.contains("'--desc=Two words'") || log.contains("--desc 'Two words'"), "{log}");
    // Who made it, on the line, not only in --json (second backups run, 2026-11-05).
    assert!(log.contains("by t: abo post"), "{log}");
}

/// The log is the commits': a clone of the books has it whole, undo there
/// takes back the last change, and a commit's command, pasted into a shell,
/// makes its change again.
#[test]
fn the_log_travels_with_the_books() {
    let dir = books("log-clone", &[]);
    ok(&dir, &["post", "--desc", "Fees", "Expenses:General=10", "Assets:Bank=-10"]);
    let git = |d: &Path, args: &[&str]| Command::new("git").args(args).current_dir(d).output().unwrap();
    let clone = |name: &str| {
        let c = dir.with_file_name(name);
        assert!(git(&dir, &["clone", "-q", ".", c.to_str().unwrap()]).status.success());
        // Who makes a change is not the books': a clone names them anew.
        git(&c, &["config", "user.name", "c"]);
        git(&c, &["config", "user.email", "c@example.invalid"]);
        c
    };
    let copy = clone("copy");
    assert!(!copy.join(".abo").exists());
    assert_eq!(log_jsonl(&copy), log_jsonl(&dir));
    assert_eq!(log_len(&copy), 2);
    assert!(log_jsonl(&copy).contains("\"--desc=Fees\""));
    assert!(ok(&copy, &["undo"]).contains("Fees"));

    // On books that never had the change, as undo leaves its id spent.
    let fresh = clone("fresh");
    git(&fresh, &["reset", "-q", "--hard", "HEAD~1"]);
    let body = String::from_utf8(git(&dir, &["log", "-1", "--format=%b"]).stdout).unwrap();
    assert!(body.starts_with("abo post "), "{body}");
    let bin = Path::new(env!("CARGO_BIN_EXE_abo")).parent().unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    let o = Command::new("sh").args(["-c", &body]).current_dir(&fresh).env("PATH", path).env("ABO_TODAY", TODAY).stdin(Stdio::null()).output().unwrap();
    assert!(o.status.success(), "{}", err(&o));
    for f in std::fs::read_dir(dir.join("journal")).unwrap() {
        let f = format!("journal/{}", f.unwrap().file_name().to_str().unwrap());
        assert_eq!(read(&fresh, &f), read(&dir, &f), "{f}");
    }
}

// ---- found by reading WORKFLOWS.md against the model, 2026-10-05 ----

#[test]
fn a_document_filed_for_a_bill_is_dated_as_the_bill() {
    let dir = books("for-dated", &[]);
    let id = entry(&dir, &["bill", "--date", "2026-03-01", "--desc", "Acme", "Expenses:General=5.00", "Liabilities:Payable=-5.00"]);
    close(&dir, "2026-06-30");
    let scan = dir.parent().unwrap().join("late-scan.pdf");
    std::fs::write(&scan, b"%PDF-1.4\nlate scan\n%%EOF\n").unwrap();
    refused(&dir, &["file", scan.to_str().unwrap(), "--date", "2026-10-01", "--issuer", "Acme", "--for", &id], "I-B1");
    refused(&dir, &["file", scan.to_str().unwrap(), "--date", "2026-03-01", "--issuer", "Acme", "--for", &id], "N2");
}

#[test]
fn invoices_print_the_options_in_the_order_of_their_ids() {
    let dir = books("pay-to-order", &[]);
    ok(&dir, &["payment-options", "add", "zeta", "--kind", "cash", "--detail", "At the till"]);
    ok(&dir, &["payment-options", "add", "alpha", "--kind", "cash", "--detail", "At the door"]);
    let v = json(&dir, &["invoice", "--to", "C", "--date", "2026-03-01", "--item", "1|10|x", "--vat-rate", "0", "--vat-reason", "Export", "--pay-to", "zet", "--pay-to", "alpha"]);
    let data = read(&dir, &v["pdf"].as_str().unwrap().replace(".pdf", ".json"));
    let (a, z) = (data.find("At the door").unwrap(), data.find("At the till").unwrap());
    assert!(a < z, "{data}");
}

// ---- found by reading the code for leaks across its boundaries, 2026-10-05 ----

#[test]
fn a_write_off_is_an_expense_or_income_and_moves_no_money() {
    let dir = books("write-off-to", &[]);
    invoice(&dir, "2026-0001", "2026-03-01", "110.00");
    let (bill, _) = bill_entry(&dir, "Acme", "2026-03-01", "40.00");
    refused(&dir, &["write-off", "2026-0001", "--to", "Assets:Bank", "--date", "2026-03-02"], "N4");
    refused(&dir, &["write-off", &bill, "--to", "Assets:Cash", "--date", "2026-03-02"], "N4");
    refused(&dir, &["write-off", "2026-0001", "--to", "Income:Sales", "--date", "2026-03-02"], "N4");
    ok(&dir, &["write-off", "2026-0001", "--to", "Expenses:General", "--date", "2026-03-02"]);
    ok(&dir, &["write-off", &bill, "--to", "Income:Sales", "--date", "2026-03-02"]);
}

/// Fourth CLI run: a bill a supplier forgave could only go to income, which
/// a tax return's turnover box counts; it may now take back the expense it
/// was booked to.
#[test]
fn a_forgiven_bill_may_take_back_its_expense() {
    let dir = books("write-off-expense", &[]);
    let (bill, _) = bill_entry(&dir, "Acme", "2026-03-01", "40.00");
    ok(&dir, &["write-off", &bill, "--to", "Expenses:General", "--date", "2026-03-02"]);
    let pl = json(&dir, &["pl", "-p", "2026"]);
    assert!(!pl.to_string().contains("40.00"), "{pl}");
    assert!(ok(&dir, &["bills"]).contains("written off"));
}

/// Fourth CLI run: an invoice in another currency, or to a customer in
/// another country, charged the domestic rate without a word.
#[test]
fn an_invoice_abroad_charges_no_vat_unless_told() {
    let base = std::env::temp_dir().join(format!("abo-reg-vat-abroad-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    ok(&made(&base, "abroad"), &["init", "Abroad", "--currency", "EUR", "--vat", "effective", "--sales-rate", "10", "--tax-id", "DE123456789", "--git-name", "t", "--git-email", "t@t"]);
    let dir = base.join("abroad");
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["price", "add", "2026-03-01", "USD", "0.92", "EUR"]);
    // Option b, after the eighth run: the currency says nothing of where the
    // customer is; in USD, at home, the configured rate.
    let said = ok(&dir, &["invoice", "--to", "H", "--item", "1|100|x", "--currency", "USD", "--date", "2026-03-01"]);
    assert!(said.contains("VAT 10% (the configured rate: no tax number says the customer is abroad"), "{said}");
    refused(&dir, &["invoice", "--to", "B", "--item", "1|100|x", "--customer-tax-id", "IE6388047V", "--date", "2026-03-01"], "the customer's tax number is of IE, the company's of DE");
    let v = json(&dir, &["invoice", "--to", "B", "--item", "1|100|x", "--customer-tax-id", "IE6388047V", "--vat-reason", "Reverse charge", "--date", "2026-03-01"]);
    assert_eq!(v["total"]["quantity"], "100.00", "{v}");
    // At home, the configured rate; given, the rate given.
    assert_eq!(json(&dir, &["invoice", "--to", "D", "--item", "1|100|x", "--customer-tax-id", "DE999", "--date", "2026-03-01"])["total"]["quantity"], "110.00");
    assert_eq!(json(&dir, &["invoice", "--to", "B", "--item", "1|100|x", "--customer-tax-id", "IE6388047V", "--vat-rate", "10", "--date", "2026-03-01"])["total"]["quantity"], "110.00");
    // The log writes out the rate taken.
    assert!(log_jsonl(&dir).contains("--vat-rate=0"));
}

// ---- known faults, fixed 2026-10-05 ----

#[test]
fn a_document_is_named_by_the_start_of_its_hash() {
    let dir = books("hash-start", &[]);
    let path = file(&dir, "Acme", "2026-03-01");
    let start = path.rsplit('-').next().unwrap().trim_end_matches(".pdf").to_string();
    assert_eq!(start.len(), 8, "{path}");
    ok(&dir, &["bill", "--desc", "Acme", "--document", &start, "Expenses:General=5.00", "Liabilities:Payable=-5.00"]);
}

// ---- found by the CLI run of 2026-10-07 ----

fn git(dir: &Path, args: &[&str]) {
    assert!(Command::new("git").args(args).current_dir(dir).output().unwrap().status.success(), "git {args:?}");
}

/// Two lines of history each append to abo.log, which git cannot merge:
/// merged here as both lines', in this clone alone, so that a test of what
/// the journals say of two lines gets that far. What the log says of them
/// is its chain's (FOUNDATION.md, phase 2).
fn union_log(dir: &Path) {
    let info = dir.join(".git/info");
    std::fs::create_dir_all(&info).unwrap();
    std::fs::write(info.join("attributes"), "abo.log merge=union\n").unwrap();
}

/// `abo tidy` committed an entry that did not balance, typed by hand, and
/// said only that it had rewritten the books.
#[test]
fn tidy_does_not_take_in_a_hand_edit_that_breaks_the_books() {
    let dir = books("tidy-broken", &[]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "Fees", "Expenses:General=5.00", "Assets:Bank=-5.00"]);
    let head = read(&dir, "journal/2026.journal");
    std::fs::write(dir.join("journal/2026.journal"), head.replace("5.00 EUR", "6.00 EUR").replacen("-6.00 EUR", "-5.00 EUR", 1)).unwrap();
    refused(&dir, &["tidy"], "journal/2026.journal:1: I-E1");
    let log = Command::new("git").args(["log", "--oneline"]).current_dir(&dir).output().unwrap();
    assert!(!String::from_utf8_lossy(&log.stdout).contains("Tidy"));
}

/// Mended by hand, a file abo would write as it is said "Nothing to tidy",
/// and every change stayed refused for the edit. Changes abo did not make
/// are the person's to settle: committed by them, changes go ahead.
#[test]
fn tidy_takes_in_a_hand_edit_abo_would_have_written() {
    let dir = books("tidy-mended", &[]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "Fees", "Expenses:General=5.00", "Assets:Bank=-5.00"]);
    std::fs::write(dir.join("journal/2026.journal"), read(&dir, "journal/2026.journal").replace("2026-03-01 Fees", "; by card\n2026-03-01 Fees")).unwrap();
    refused(&dir, &["tidy"], "git commit -m '...' -- journal/2026.journal");
    git(&dir, &["commit", "-qam", "By hand"]);
    ok(&dir, &["post", "--date", "2026-03-02", "--desc", "More", "Expenses:General=1.00", "Assets:Bank=-1.00"]);
}

/// With an account in use taken out of the declarations, declaring it again
/// was refused: the books held a problem, the one it mends.
#[test]
fn a_change_that_mends_a_problem_goes_ahead() {
    let dir = books("mend", &[]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "Fees", "Expenses:General=5.00", "Assets:Bank=-5.00"]);
    std::fs::write(dir.join("journal/accounts.journal"), read(&dir, "journal/accounts.journal").replace("account Expenses:General\n", "")).unwrap();
    git(&dir, &["commit", "-qam", "By hand"]);
    from_before(&dir);
    let o = abo(&dir, &["check"]);
    let said = String::from_utf8_lossy(&o.stdout);
    assert!(said.contains("journal/2026.journal:") && said.contains("I-A1") && said.contains("abo account add Expenses:General"), "{said}");
    ok(&dir, &["account", "add", "Expenses:General"]);
    ok(&dir, &["check"]);
}

/// On books hledger could not read, a report blamed the period it was given.
#[test]
fn a_report_on_broken_books_names_the_problem_not_the_period() {
    let dir = books("broken-report", &[]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "Fees", "Expenses:General=5.00", "Assets:Bank=-5.00"]);
    std::fs::write(dir.join("journal/2026.journal"), read(&dir, "journal/2026.journal").replace("-5.00 EUR", "-4.00 EUR")).unwrap();
    git(&dir, &["commit", "-qam", "By hand"]);
    let o = abo(&dir, &["pl", "--period", "2026q1"]);
    assert!(!o.status.success() && err(&o).contains("the books hold problems") && !err(&o).contains("not a period") && !err(&o).contains("-O json"), "{}", err(&o));
}

/// `abo.toml` unreadable was said without its line.
#[test]
fn an_unreadable_abo_toml_is_said_with_its_line() {
    let dir = books("toml-line", &[]);
    std::fs::write(dir.join("abo.toml"), read(&dir, "abo.toml").replace("currency = \"EUR\"", "currency = \"EUR")).unwrap();
    refused(&dir, &["check"], "abo.toml:");
    let o = abo(&dir, &["check"]);
    assert!(err(&o).split("abo.toml:").nth(1).is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit())), "{}", err(&o));
}

/// An invoice in dollars was booked in dollars: profit and loss came out in
/// two currencies, while the tax return converted.
#[test]
fn an_invoice_in_another_currency_is_booked_in_the_companys() {
    let dir = books("fx-invoice", &[]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["price", "add", "2026-03-01", "USD", "0.92", "EUR"]);
    ok(&dir, &["invoice", "--to", "Hudson", "--item", "1|1500|Consulting", "--currency", "USD", "--date", "2026-03-01", "--vat-rate", "0", "--vat-reason", "Export"]);
    let j = read(&dir, "journal/2026.journal");
    assert!(j.contains("1500.00 USD @@ 1380.00 EUR") && j.contains("-1380.00 EUR"), "{j}");
    let pl = json(&dir, &["pl", "--period", "2026"]);
    assert!(!pl.to_string().contains("USD"), "{pl}");
    // A bill's expense may be in dollars, an account then of dollars: one
    // that holds them takes euros in its account in euros (N12).
    ok(&dir, &["bill", "--date", "2026-03-01", "--desc", "Licence", "Expenses:General=250.00 USD", "Liabilities:Payable=-250.00 USD"]);
    ok(&dir, &["bill", "--date", "2026-03-02", "--desc", "Licence", "Expenses:General=230.00", "Liabilities:Payable=-230.00"]);
    let j = read(&dir, "journal/2026.journal");
    assert!(j.contains("Expenses:General:EUR"), "{j}");
}

/// A reversal dated back to May slipped under two recorded statements, and
/// quietly took the assertion off the earlier one.
#[test]
fn nothing_is_booked_under_a_statement() {
    let dir = books("under-statement", &[]);
    let id = entry(&dir, &["post", "--date", "2026-03-01", "--desc", "Fees", "Expenses:General=5.00", "Assets:Bank=-5.00"]);
    ok(&dir, &["record", "--date", "2026-03-31", "--balance", "-5.00", &format!("{id}.1")]);
    refused(&dir, &["revert", &id, "--date", "2026-03-01"], "N9");
    refused(&dir, &["post", "--date", "2026-03-31", "--desc", "Late", "Expenses:General=1.00", "Assets:Bank=-1.00"], "N7");
    ok(&dir, &["post", "--date", "2026-04-01", "--desc", "After", "Expenses:General=1.00", "Assets:Bank=-1.00"]);
    assert!(read(&dir, "journal/2026.journal").contains("= -5.00 EUR"));
}

/// The same bill, without its document, was booked twice without a word.
#[test]
fn the_same_bill_twice_is_booked_only_when_said_to_be_another() {
    let dir = books("bill-twice", &[]);
    let bill = ["bill", "--date", "2026-03-03", "--desc", "Chairs", "Expenses:General=400.00", "Liabilities:Payable=-400.00"];
    ok(&dir, &bill);
    refused(&dir, &bill, "N8");
    ok(&dir, &[&bill[..], &["--again"]].concat());
    assert!(log_jsonl(&dir).contains("--again"));
}

/// A refusal of reopening a closed period said it stays closed; undo
/// reopens it, while it is the last change.
#[test]
fn a_closed_period_says_undo_takes_it_back() {
    let dir = books("closed-undo", &[]);
    ok(&dir, &["config", "set", "company.closed_through", "2026-06-30"]);
    refused(&dir, &["config", "unset", "company.closed_through"], "undo takes it back");
    ok(&dir, &["undo"]);
    let o = abo(&dir, &["config", "get", "company.closed_through"]);
    assert!(!o.status.success());
}

/// No command listed bills: what one owed, what was open, its id, nor the
/// documents filed and not booked.
#[test]
fn bills_lists_every_bill_and_what_waits_to_be_booked() {
    let dir = books("bills-list", &[]);
    let id = entry(&dir, &["bill", "--date", "2026-03-03", "--desc", "Chairs", "Expenses:General=400.00", "Liabilities:Payable=-400.00"]);
    ok(&dir, &["pay", &id, "--amount", "100.00", "--date", "2026-03-04"]);
    std::fs::write(dir.join("scan.pdf"), b"%PDF-1.4 waiting\n%%EOF\n").unwrap();
    ok(&dir, &["file", "--date", "2026-03-05", "--issuer", "Telecom", "scan.pdf"]);
    let said = ok(&dir, &["bills"]);
    assert!(said.contains(&format!("{id:>5}  2026-03-03  {:14}  {:12}  Chairs", "", "")) && said.contains("no document") && said.contains("part paid, 300.00 EUR open") && said.contains("bills/2026/2026-03-05-telecom-"), "{said}");
    let v = json(&dir, &["bills", "--open"]);
    assert_eq!(v["bills"][0]["open"]["quantity"], "300.00", "{v}");
}

/// Nothing showed an entry's id but the journal: `reg` shows none.
#[test]
fn entries_finds_an_entry_and_its_id() {
    let dir = books("entries", &[]);
    let id = entry(&dir, &["post", "--date", "2026-03-01", "--desc", "Salary", "Expenses:General=6000.00", "Assets:Bank=-6000.00"]);
    ok(&dir, &["post", "--date", "2026-03-02", "--desc", "Rent", "Expenses:General=1800.00", "Assets:Bank=-1800.00"]);
    let said = ok(&dir, &["entries", "salary"]);
    assert!(said.contains(&format!("{id:>5}  2026-03-01  Salary")) && !said.contains("Rent"), "{said}");
}

/// What was done today could only be picked out of the log by eye.
#[test]
fn the_log_takes_a_day_to_start_from() {
    let dir = books("log-since", &[]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "Fees", "Expenses:General=5.00", "Assets:Bank=-5.00"]);
    let v = json(&dir, &["log", "--since", "2999-01-01"]);
    assert_eq!(v, serde_json::json!([]));
    let v = json(&dir, &["log", "--since", "2000-01-01", "--last", "1"]);
    assert_eq!(v.as_array().unwrap().len(), 2, "{v}");
}

/// `reconcile` never showed the account's balance in the books.
#[test]
fn reconcile_shows_the_balance_in_the_books() {
    let dir = books("reconcile-books", &[]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "Float", "Assets:Cash=757.50", "Equity:Opening=-757.50"]);
    let said = ok(&dir, &["reconcile", "--account", "Assets:Cash", "--date", "2026-03-31"]);
    assert!(said.contains("in the books") && said.contains("757.50 EUR"), "{said}");
}

/// Without a terminal, init printed only its questions of many lines; the
/// others were learned from where the input ran out.
#[test]
fn init_prints_its_questions_without_a_terminal() {
    let base = std::env::temp_dir().join(format!("abo-reg-init-piped-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    let mut c = Command::new(env!("CARGO_BIN_EXE_abo"));
    c.args(["init", "Piped"]).current_dir(&base).env("ABO_TODAY", TODAY).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = c.spawn().unwrap();
    use std::io::Write as _;
    child.stdin.take().unwrap().write_all(b"Main St 1\n\nSwitzerland\n\nskip\nchf\nnone\nt\nt@t\n").unwrap();
    let o = child.wait_with_output().unwrap();
    let said = String::from_utf8_lossy(&o.stdout);
    assert!(o.status.success(), "{}", err(&o));
    for q in ["Country: Switzerland", "Tax registration number", "Currency code", "VAT method"] {
        assert!(said.contains(q), "{q}: {said}");
    }
}

/// Refusals said what was wrong, not what to type to put it right.
#[test]
fn a_refusal_says_what_to_type() {
    let dir = books("hints", &[]);
    refused(&dir, &["post", "--date", "2026-03-01", "--desc", "Rent", "Expenses:Rent=1800", "Assets:Bank=-1800"], "abo account add Expenses:Rent");
    ok(&dir, &["commodity", "add", "USD", "2"]);
    refused(&dir, &["invoice", "--to", "X", "--item", "1|100|a", "--currency", "USD", "--date", "2026-03-01"], "abo price add 2026-03-01 USD <price> EUR");
    refused(&dir, &["invoice", "--to", "X", "--item", "1|100|a", "--vat-rate", "0", "--date", "2026-03-01"], "--vat-reason");
    let id = entry(&dir, &["bill", "--date", "2026-03-03", "--desc", "Chairs", "Expenses:General=40.00", "Liabilities:Payable=-40.00"]);
    ok(&dir, &["pay", &id, "--date", "2026-03-04"]);
    refused(&dir, &["pay", &id, "--date", "2026-03-04"], "is settled already: nothing is open");
}

/// Closing a period was in no help; bal and reg did not say what they pass on.
#[test]
fn help_says_how_to_close_a_period_and_what_hledger_is_passed() {
    let dir = books("help", &[]);
    assert!(ok(&dir, &["config", "set", "--help"]).contains("company.closed_through"));
    let bal = ok(&dir, &["bal", "--help"]);
    for o in ["--period", "--monthly", "--depth", "--layout"] {
        assert!(bal.contains(o), "{o}: {bal}");
    }
    assert!(ok(&dir, &["write-off", "--help"]).contains("for a bill, an income account"));
}

/// The address of an invoice's customer was `\n` within one --to, where
/// init's and the company's took --address a line each.
#[test]
fn an_invoices_customer_is_a_line_each() {
    let dir = books("to-lines", &[]);
    ok(&dir, &["invoice", "--to", "Nordlicht AG", "--to", "Seestrasse 12", "--item", "1|100|a", "--date", "2026-03-01"]);
    assert!(read(&dir, "invoices/2026/2026-0001.json").contains("Nordlicht AG\\nSeestrasse 12"));
    let log = log_jsonl(&dir);
    assert!(log.contains("\"--to=Nordlicht AG\",\"--to=Seestrasse 12\""), "{log}");
}

/// init's --payment refused a list of the bank's lines, which
/// payment-options takes a flag each; and took details where payment-options
/// took --detail.
#[test]
fn a_payment_options_lines_are_taken_alike() {
    let base = std::env::temp_dir().join(format!("abo-reg-pay-lines-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    ok(&made(&base, "lines"), &["init", "Lines", "--currency", "EUR", "--vat", "none", "--git-name", "t", "--git-email", "t@t",
                "--payment", "{ kind = \"bank\", iban = \"CH93 0076 2011 6238 5295 7\", bank = [\"PostFinance\", \"Bern\"] }"]);
    let dir = base.join("lines");
    assert!(read(&dir, "abo.toml").contains("PostFinance\nBern"), "{}", read(&dir, "abo.toml"));
    ok(&dir, &["payment-options", "add", "till", "--kind", "cash", "--details", "At the office, Fridays"]);
}

/// A crypto option's account, Assets:Crypto, was refused as not declared:
/// init never declares it.
#[test]
fn an_options_account_is_declared_with_it() {
    let dir = books("crypto-account", &[]);
    ok(&dir, &["payment-options", "add", "btc", "--kind", "crypto", "--network", "Bitcoin", "--address", "bc1qxy2kgdygjrsqtzq2n0yrf2493p83kkfjhx0wlh"]);
    assert!(read(&dir, "journal/accounts.journal").contains("account Assets:Crypto"));
}

// ---- found by the second CLI run, 2026-10-07 ----

/// The same bill split otherwise among expenses got past the check for a
/// bill booked twice.
#[test]
fn the_same_bill_split_otherwise_is_the_same_bill() {
    let dir = books("bill-split", &[]);
    ok(&dir, &["account", "add", "Expenses:Office"]);
    ok(&dir, &["bill", "--date", "2026-03-03", "--desc", "Chairs", "Expenses:Office=400.00", "Assets:VAT:Input=40.00", "Liabilities:Payable=-440.00"]);
    refused(&dir, &["bill", "--date", "2026-03-03", "--desc", "Chairs again", "Expenses:General=400.00", "Assets:VAT:Input=40.00", "Liabilities:Payable=-440.00"], "N8");
}

/// abo check said to declare the account; the hand edit not committed then
/// refused that, and the refusal named no way out.
#[test]
fn a_hand_edit_not_committed_is_refused_with_the_commands_that_clear_it() {
    let dir = books("dirty-advice", &[]);
    std::fs::write(dir.join("journal/accounts.journal"), read(&dir, "journal/accounts.journal").replace("account Expenses:General\n", "")).unwrap();
    refused(&dir, &["account", "add", "Expenses:General"], "git restore --source=HEAD --staged --worktree -- journal/accounts.journal");
    let o = abo(&dir, &["account", "add", "Expenses:General"]);
    // The person's to settle with git; no abo command is a way out of them.
    assert!(err(&o).contains("It breaks the books") && !err(&o).contains("`abo "), "{}", err(&o));
}

/// Third run: abo check still gave, for a hand edit not committed, the abo
/// command its own refusal then refused; and "commit them" committed broken
/// books. What an edit not committed breaks is now taken out, or mended by
/// hand; one that breaks nothing, tidy takes in.
#[test]
fn check_mends_a_hand_edit_not_committed_by_taking_it_out() {
    let dir = books("check-by-hand", &[]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "Fees", "Expenses:General=5.00", "Assets:Bank=-5.00"]);
    std::fs::write(dir.join("journal/accounts.journal"), read(&dir, "journal/accounts.journal").replace("account Expenses:General\n", "")).unwrap();
    let o = abo(&dir, &["check"]);
    let said = String::from_utf8_lossy(&o.stdout);
    assert!(said.contains("git restore --source=HEAD --staged --worktree -- journal/accounts.journal") && !said.contains("abo account add"), "{said}");
    git(&dir, &["restore", "--source=HEAD", "--staged", "--worktree", "--", "journal/accounts.journal"]);
    std::fs::write(dir.join("journal/2026.journal"), read(&dir, "journal/2026.journal").replace("Fees", "Bank fees")).unwrap();
    refused(&dir, &["post", "--date", "2026-03-02", "--desc", "More", "Expenses:General=1.00", "Assets:Bank=-1.00"], "or take it out (git restore --source=HEAD --staged --worktree --");
}

/// A change made on books holding a problem went ahead without a word.
#[test]
fn a_change_on_books_with_problems_says_they_remain() {
    // Fifth run: an entry booked on top of one that does not balance went
    // ahead with a warning. Now nothing is added until the books are mended,
    // but what mends them; the warning stays for what a change leaves.
    let dir = books("still", &[]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "Fees", "Expenses:General=5.00", "Assets:Bank=-5.00"]);
    std::fs::write(dir.join("journal/2026.journal"), read(&dir, "journal/2026.journal").replace("-5.00 EUR", "-4.00 EUR")).unwrap();
    git(&dir, &["commit", "-qam", "By hand"]);
    from_before(&dir);
    refused(&dir, &["post", "--date", "2026-03-02", "--desc", "More", "Expenses:General=1.00", "Assets:Bank=-1.00"], "does not mend");
    assert!(String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).contains("its postings sum to 1.00 EUR, not nought"));
}

/// Fifth run: with a declaration taken out and committed, declaring it again
/// mends the books, and is made; a booking is not.
#[test]
fn only_a_change_that_mends_goes_ahead_on_broken_books() {
    let dir = books("mends-only", &[]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "Fees", "Expenses:General=5.00", "Assets:Bank=-5.00"]);
    std::fs::write(dir.join("journal/accounts.journal"), read(&dir, "journal/accounts.journal").replace("account Expenses:General\n", "")).unwrap();
    git(&dir, &["commit", "-qam", "By hand"]);
    from_before(&dir);
    refused(&dir, &["post", "--date", "2026-03-02", "--desc", "More", "Assets:Cash=1.00", "Assets:Bank=-1.00"], "does not mend");
    ok(&dir, &["account", "add", "Expenses:General"]);
    ok(&dir, &["post", "--date", "2026-03-02", "--desc", "More", "Assets:Cash=1.00", "Assets:Bank=-1.00"]);
}

/// Fifth run: a change not committed that breaks the books was answered
/// "commit them yourself", first; committed, the break was history.
#[test]
fn a_breaking_change_not_committed_is_not_to_be_committed() {
    let dir = books("no-commit-advice", &[]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "Fees", "Expenses:General=5.00", "Assets:Bank=-5.00"]);
    std::fs::write(dir.join("journal/2026.journal"), read(&dir, "journal/2026.journal").replace("-5.00 EUR", "-4.00 EUR")).unwrap();
    let o = abo(&dir, &["post", "--date", "2026-03-02", "--desc", "More", "Expenses:General=1.00", "Assets:Bank=-1.00"]);
    assert!(err(&o).contains("It breaks the books") && err(&o).contains("git restore") && !err(&o).contains("git commit"), "{}", err(&o));
}

/// Fifth run: `TAX-123` was read as a tax number of country TA, so every
/// customer with a tax number went without VAT by default.
#[test]
fn only_a_country_code_names_a_country() {
    let dir = books("tax-country", &["--tax-id", "TAX-123456789"]);
    let v = json(&dir, &["invoice", "--to", "C", "--customer-tax-id", "IE6388047V", "--item", "1|100|x", "--date", "2026-03-01"]);
    assert_eq!(v["total"]["quantity"], "110.00", "{v}");
}

/// Fifth run: reconcile, record and unrecord took Assets:Bank, though the
/// bank's option paid into another account.
#[test]
fn statements_default_to_the_banks_account() {
    let dir = books("bank-default", &[]);
    ok(&dir, &["payment-options", "add", "pko", "--iban", "PL61 1090 1014 0000 0712 1981 2874", "--account", "Assets:Current"]);
    let said = ok(&dir, &["reconcile", "--date", "2026-03-31"]);
    assert!(said.starts_with("Assets:Current"), "{said}");
}

/// Fifth run: a removal refused for an account in use said to declare it.
#[test]
fn a_refused_removal_says_nothing_of_declaring() {
    let dir = books("remove-hint", &[]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "Fees", "Expenses:General=5.00", "Assets:Bank=-5.00"]);
    let o = abo(&dir, &["account", "remove", "Expenses:General"]);
    assert!(!o.status.success() && !err(&o).contains("abo account add"), "{}", err(&o));
}

/// Fifth run: the heading of ytd said "ytd".
#[test]
fn the_year_to_date_is_headed_so() {
    let dir = books("ytd-head", &[]);
    assert!(ok(&dir, &["pl", "-p", "ytd"]).contains("year to date (2027-01-01 to 2027-06-30)"));
}

/// A hand edit of an invoice's postings, which follow from its content, was
/// written back by tidy, which said there was nothing to tidy.
#[test]
fn tidy_says_what_it_wrote_back() {
    let dir = books("tidy-derived", &[]);
    ok(&dir, &["invoice", "--to", "C", "--item", "1|100|x", "--date", "2026-03-01"]);
    let j = read(&dir, "journal/2026.journal");
    std::fs::write(dir.join("journal/2026.journal"), j.replace("-100.00 EUR", "-150.00 EUR")).unwrap();
    git(&dir, &["commit", "-qam", "By hand"]);
    refused(&dir, &["tidy"], "`abo restore`");
    let said = ok(&dir, &["restore"]);
    assert!(said.contains("invoice 2026-0001 on 2026-03-01, which abo's last commit holds, was changed by hand: its postings or tags"), "{said}");
    assert_eq!(read(&dir, "journal/2026.journal"), j);
}

/// pay, undo and unrecord said they had done something, and not what.
#[test]
fn a_change_says_what_it_did() {
    let dir = books("said", &[]);
    let id = entry(&dir, &["bill", "--date", "2026-03-03", "--desc", "Chairs", "Expenses:General=40.00", "Liabilities:Payable=-40.00"]);
    assert!(ok(&dir, &["pay", &id, "--date", "2026-03-04"]).contains("Paid 40.00 EUR of bill"));
    assert!(ok(&dir, &["undo"]).contains("Took back: Pay 40.00 EUR of bill"));
    assert!(ok(&dir, &["undo"]).contains("Made again: Pay 40.00 EUR of bill"));
    let p = entry(&dir, &["post", "--date", "2026-03-05", "--desc", "Float", "Assets:Cash=10.00", "Equity:Opening=-10.00"]);
    ok(&dir, &["record", "--account", "Assets:Cash", "--date", "2026-03-31", "--balance", "10.00", &format!("{p}.0")]);
    assert!(ok(&dir, &["unrecord", "--account", "Assets:Cash"]).contains("statement of Assets:Cash on 2026-03-31"));
}

/// A bill written off showed as settled, as though it had been paid.
#[test]
fn a_debt_written_off_says_so() {
    let dir = books("written-off", &[]);
    ok(&dir, &["account", "add", "Income:Forgiven"]);
    let id = entry(&dir, &["bill", "--date", "2026-03-03", "--desc", "Licence", "Expenses:General=40.00", "Liabilities:Payable=-40.00"]);
    ok(&dir, &["write-off", &id, "--to", "Income:Forgiven", "--date", "2026-03-04"]);
    assert!(ok(&dir, &["bills"]).contains("written off"));
}

/// The balance sheet showed what is owed in dollars in dollars alone, beside
/// hledger's own conversion accounts. Now in dollars and, beside it, euros;
/// the conversion one line of what exchanges come to; the sheet nil.
#[test]
fn the_balance_sheet_shows_the_companys_currency_too() {
    let dir = books("bs-cost", &[]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["bill", "--date", "2026-03-01", "--desc", "Licence", "Expenses:General=230.00", "Liabilities:Payable=-250.00 USD @@ 230.00 EUR"]);
    let bs = ok(&dir, &["bs", "--date", "2026-03-31"]);
    assert!(bs.contains("250.00 USD (230.00 EUR)") && !bs.contains("conversion"), "{bs}");
    ok(&dir, &["price", "add", "2026-03-02", "USD", "0.90", "EUR"]);
    let bs = ok(&dir, &["bs", "--date", "2026-03-31"]);
    assert!(bs.contains("250.00 USD (225.00 EUR)") && bs.contains("Exchange differences") && bs.trim_end().ends_with("0.00 EUR"), "{bs}");
}

/// Rows valued at a price, each rounded to the cent, added up to a cent
/// more or less than the total under them; with --depth, exchanges' line
/// was hledger's `equity:conversion`, or `equity`.
#[test]
fn lines_add_up_to_their_totals() {
    let dir = books("cents", &[]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    for a in ["Float", "Card", "Till"] {
        ok(&dir, &["account", "add", &format!("Assets:{a}")]);
        ok(&dir, &["post", "--date", "2026-03-01", "--desc", a, &format!("Assets:{a}=10.01 USD @@ 9.24 EUR"), "Assets:Bank"]);
    }
    ok(&dir, &["price", "add", "2026-03-02", "USD", "0.9235", "EUR"]);
    // 10.01 USD is 9.244235 EUR: three lines of 9.24, and 27.72 under them;
    // the cent left over, the exchanges', comes to nought with what they gained.
    let bs = ok(&dir, &["bs", "--date", "2026-03-31"]);
    assert!(bs.matches("(9.24 EUR)").count() == 3 && bs.contains("-27.72 EUR") && bs.trim_end().ends_with("0.00 EUR"), "{bs}");
    // At 1.00, 2.31 gained, on exchanges' line, whatever the depth.
    ok(&dir, &["price", "add", "2026-04-01", "USD", "1.00", "EUR"]);
    for depth in ["1", "2"] {
        let bal = ok(&dir, &["balance", "--depth", depth]);
        assert!(bal.lines().any(|l| l.contains("-2.31 EUR") && l.ends_with("Exchange differences")), "{bal}");
        assert!(bal.contains("Exchange differences") && !bal.contains("equity") && bal.trim_end().ends_with("0.00 EUR"), "{bal}");
    }
}

/// Exchanges, as a person corrects them: income in another currency with no
/// price, refused until one is set; more given out than held, and the cost
/// method changed after a period is closed, warned of; a sale reverted, its
/// gain gone; an expense account moved at what it was booked at; a range of
/// days with its end in it; a day alone, no period.
#[test]
fn exchanges_are_corrected_as_a_person_means() {
    let dir = books("fx-corrections", &[]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    refused(&dir, &["post", "--date", "2026-01-05", "--desc", "Fee", "Assets:Bank=100.00 USD", "Income:Sales"], "no price of USD by then");
    ok(&dir, &["price", "add", "2026-01-01", "USD", "0.90", "EUR"]);
    ok(&dir, &["post", "--date", "2026-01-05", "--desc", "Fee", "Assets:Bank:USD=100.00 USD", "Income:Sales"]);
    // 100 USD held at 90; 150 given out: warned, not refused.
    let said = ok(&dir, &["post", "--date", "2026-01-06", "--desc", "Sell", "Assets:Bank:USD=-150.00 USD @@ 140.00 EUR", "Assets:Bank"]);
    assert!(said.contains("Warning: ") && said.contains("holds -50.00 USD"), "{said}");
    let sold = said.split("entry ").nth(1).and_then(|r| r.split(':').next()).unwrap().to_string();
    assert!(ok(&dir, &["pl"]).contains("Exchange differences realised"));
    // The sale reverted: as though it never was, nothing realised.
    ok(&dir, &["revert", "--date", "2026-01-07", &sold]);
    assert!(!ok(&dir, &["pl"]).contains("Exchange differences realised"));
    ok(&dir, &["post", "--date", "2026-01-08", "--desc", "Buy", "Assets:Bank:USD=100.00 USD @@ 100.00 EUR", "Assets:Bank"]);
    ok(&dir, &["post", "--date", "2026-01-09", "--desc", "Sell", "Assets:Bank:USD=-100.00 USD @@ 98.00 EUR", "Assets:Bank"]);
    ok(&dir, &["config", "set", "company.closed_through", "2026-01-31"]);
    assert!(ok(&dir, &["config", "set", "company.cost_method", "average"]).contains("Warning: the books are closed through 2026-01-31"));
    // Ranges and a lone day.
    assert!(ok(&dir, &["pl", "--period", "2026-01-01..2026-01-31"]).contains("(2026-01-01 to 2026-01-31)"));
    refused(&dir, &["pl", "--period", "26"], "a year is written in full");
    assert!(ok(&dir, &["bs", "--date", "2026-01-31", "--json"]).contains("\"period\": null"));
    // Moved at 9.00, as booked, not at the 10.00 of the day it moves.
    ok(&dir, &["account", "add", "Expenses:Hosting"]);
    ok(&dir, &["post", "--date", "2026-02-02", "--desc", "Host", "Expenses:Hosting=10.00 USD", "Assets:Bank:USD"]);
    ok(&dir, &["price", "add", "2026-02-03", "USD", "1.00", "EUR"]);
    ok(&dir, &["account", "move", "Expenses:Hosting", "Expenses:IT"]);
    let pl = ok(&dir, &["pl"]);
    assert!(pl.lines().any(|l| l.contains("Expenses:IT") && l.contains("(9.00 EUR)")) && !pl.contains("(-9.00 EUR)") && !pl.contains("(1.00 EUR)"), "{pl}");
}

/// Swarm-found: a sale reverted later was taken back from no period; a
/// price an entry was valued at could be taken out once it was reverted;
/// spending more than held was costed at a price of the wrong sign; a buy
/// warned of more given out; ranges in words, with a dash, or backwards.
#[test]
fn reverts_periods_and_prices_add_up() {
    let dir = books("fx-add-up", &[]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["price", "add", "2026-01-01", "USD", "0.90", "EUR"]);
    ok(&dir, &["post", "--date", "2026-01-02", "--desc", "Buy", "Assets:Bank:USD=100.00 USD @@ 90.00 EUR", "Assets:Bank"]);
    let sold = entry(&dir, &["post", "--date", "2026-01-10", "--desc", "Sell", "Assets:Bank:USD=-100.00 USD @@ 100.00 EUR", "Assets:Bank"]);
    ok(&dir, &["revert", "--date", "2026-03-05", &sold]);
    let realised = |p: &str| ok(&dir, &["pl", "--period", p]).lines().find(|l| l.contains("Exchange differences realised")).map(|l| l.split_whitespace().rev().nth(1).unwrap().to_string());
    assert_eq!(realised("2026-01"), Some("10.00".into()));
    assert_eq!(realised("2026-03"), Some("-10.00".into()));
    assert_eq!(realised("2026"), None);
    // A buy back towards nought warns of nothing.
    ok(&dir, &["post", "--date", "2026-03-06", "--desc", "Oversell", "Assets:Bank:USD=-150.00 USD @@ 140.00 EUR", "Assets:Bank"]);
    assert!(!ok(&dir, &["post", "--date", "2026-03-07", "--desc", "Cover", "Assets:Bank:USD=10.00 USD @@ 9.00 EUR", "Assets:Bank"]).contains("Warning"));
    // Income valued at the price, which stays while it does, reverted or not.
    let fee = entry(&dir, &["post", "--date", "2026-03-08", "--desc", "Fee", "Assets:Bank:USD=10.00 USD", "Income:Sales"]);
    ok(&dir, &["revert", &fee]);
    refused(&dir, &["price", "remove", "2026-01-01", "USD"], "valued in EUR at this price");
    // Ranges as people write them: through their end, or refused.
    for p in ["2026-01-01 - 2026-03-31", "2026-01 - 2026-03", "from 2026-01 to 2026-03"] {
        assert!(ok(&dir, &["pl", "--period", p]).contains("(2026-01-01 to 2026-03-31)"), "{p}");
    }
    refused(&dir, &["pl", "--period", "2026-03..2026-01"], "ends before it begins");
    assert!(ok(&dir, &["pl", "--period", "..2026-03-31"]).contains("..2026-03-31"));
}

/// A loss was said as a profit below nought; pl and vat took no -p.
#[test]
fn a_loss_is_said_as_one_and_reports_take_p() {
    let dir = books("loss", &[]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "Fees", "Expenses:General=5.00", "Assets:Bank=-5.00"]);
    assert!(ok(&dir, &["pl", "-p", "2026"]).contains("Loss for the period"));
}

/// Run where there are no books, abo says so and how to find them, and
/// looks no further: books in a directory below are not its business.
#[test]
fn no_books_here_is_said_plainly() {
    let dir = books("data-dir", &[]);
    let said = refused(dir.parent().unwrap(), &["bills"], "there are no books here");
    assert!(!said.contains("test-ltd") && said.contains("--dir"), "{said}");
}

// ---- decided after the third CLI run, 2026-10-07 ----

/// An entry undone gave its id to the next: the log and git spoke of two
/// entries by one id.
#[test]
fn an_id_undone_is_not_given_again() {
    let dir = books("ids-gaps", &[]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "Taxi", "Expenses:General=50.00", "Assets:Cash=-50.00"]);
    ok(&dir, &["undo"]);
    let id = entry(&dir, &["post", "--date", "2026-03-01", "--desc", "Salary", "Expenses:General=10.00", "Assets:Bank=-10.00"]);
    assert_eq!(id, "2");
    ok(&dir, &["check"]);
    refused(&dir, &["revert", "1"], "no entry has the id 1");
}

/// Undo took back an issued invoice, and gave its number up again.
#[test]
fn an_issued_invoice_is_not_undone() {
    let dir = books("invoice-undo", &[]);
    ok(&dir, &["invoice", "--to", "C", "--item", "1|100|x", "--date", "2026-03-01"]);
    refused(&dir, &["undo"], "abo credit 2026-0001");
    assert!(dir.join("invoices/2026/2026-0001.pdf").is_file());
}

/// A report's heading said "last quarter" and not which days that was.
#[test]
fn a_reports_heading_gives_its_days() {
    let dir = books("heading-days", &[]);
    ok(&dir, &["post", "--date", "2027-02-01", "--desc", "Fees", "Expenses:General=5.00", "Assets:Bank=-5.00"]);
    assert!(ok(&dir, &["pl", "-p", "2027q1"]).contains("Profit and loss, 2027q1 (2027-01-01 to 2027-03-31)"));
    // The year to date: 1 January through today, ABO_TODAY here.
    assert!(ok(&dir, &["pl", "-p", "ytd"]).contains("Profit and loss, year to date (2027-01-01 to 2027-06-30)"));
    let v = json(&dir, &["pl", "-p", "ytd"]);
    assert_eq!((v["from"].as_str(), v["to"].as_str()), (Some("2027-01-01"), Some("2027-06-30")));
    assert!(ok(&dir, &["pl"]).contains("Profit and loss, all time"));
}

/// Without a terminal, a question whose default is worked out from the
/// answers before it showed nothing, though a blank answer took it.
#[test]
fn a_question_shows_what_a_blank_answer_takes() {
    let dir = books("defaults", &[]);
    let mut c = Command::new(env!("CARGO_BIN_EXE_abo"));
    c.args(["payment-options", "add"]).current_dir(&dir).env("ABO_TODAY", TODAY).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = c.spawn().unwrap();
    use std::io::Write as _;
    child.stdin.take().unwrap().write_all(b"cash\n\nAt the office\n\n\n\n\n").unwrap();
    let o = child.wait_with_output().unwrap();
    let said = String::from_utf8_lossy(&o.stdout);
    for q in ["Name on invoices [Cash]: ", "Short name (how abo names this option in its Log) [cash]: ", "Account the money arrives in [Assets:Cash]: "] {
        assert!(said.contains(q), "{q}: {said}\n{}", err(&o));
    }
}

/// The same bill booked again dated the day it came, two days after the
/// date on it, without its document, got past N8, which took one day alone.
#[test]
fn the_same_bill_within_a_week_is_the_same_bill() {
    let dir = books("bill-week", &[]);
    ok(&dir, &["bill", "--date", "2026-03-03", "--desc", "Chairs", "Expenses:General=400.00", "Assets:VAT:Input=40.00", "Liabilities:Payable=-440.00"]);
    refused(&dir, &["bill", "--date", "2026-03-05", "--desc", "Chairs", "Expenses:General=400.00", "Assets:VAT:Input=40.00", "Liabilities:Payable=-440.00"], "N8");
    // A month on, the same amount is next month's bill.
    ok(&dir, &["bill", "--date", "2026-04-02", "--desc", "Chairs", "Expenses:General=400.00", "Assets:VAT:Input=40.00", "Liabilities:Payable=-440.00"]);
}

/// A salary paid from the bank, on the bank's statement, was reverted to
/// fix its period: the books then held a payment back the bank never made.
#[test]
fn an_entry_a_statement_shows_is_not_reverted() {
    let dir = books("revert-cleared", &[]);
    ok(&dir, &["account", "add", "Expenses:Salary"]);
    let id = entry(&dir, &["post", "--date", "2026-05-05", "--desc", "Salary", "Expenses:Salary=6000.00", "Assets:Bank=-6000.00"]);
    ok(&dir, &["record", "--date", "2026-05-31", "--balance", "-6000.00", "--all"]);
    refused(&dir, &["revert", &id], "N9");
    refused(&dir, &["revert", &id], "abo post");
}

/// Reverse-charge sales went to the one income account with the rest, so a
/// box of the tax return could not read them apart.
#[test]
fn an_invoice_names_its_income_account() {
    let dir = books("income-account", &[]);
    refused(&dir, &["invoice", "--to", "C", "--item", "1|100|x", "--date", "2026-03-01", "--income", "Income:Exports"], "abo account add Income:Exports");
    refused(&dir, &["invoice", "--to", "C", "--item", "1|100|x", "--date", "2026-03-01", "--income", "Expenses:General"], "is not an income account");
    ok(&dir, &["account", "add", "Income:Exports"]);
    ok(&dir, &["invoice", "--to", "Brightside Ltd", "--item", "1|2000|Consulting", "--date", "2026-03-01", "--vat-rate", "0", "--vat-reason", "Reverse charge", "--income", "Income:Exports"]);
    ok(&dir, &["credit", "2026-0001", "--date", "2026-03-02"]);
    let j = read(&dir, "journal/2026.journal");
    let at = |q: &str| j.lines().any(|l| l.trim_start().starts_with("Income:Exports") && l.trim_end().ends_with(q));
    assert!(at(" -2000.00 EUR") && at(" 2000.00 EUR"), "{j}");
    assert!(log_jsonl(&dir).contains("--income=Income:Exports"));
    // Unsaid, the configured one, written out.
    ok(&dir, &["invoice", "--to", "C", "--item", "1|100|x", "--date", "2026-03-03"]);
    assert!(log_jsonl(&dir).contains("--income=Income:Sales"));
}

// ---- the decisions on the fourth CLI run, 2026-10-07 ----

/// A preview of an invoice books nothing, numbers nothing, commits nothing,
/// and says PREVIEW on its PDF; into the books it is refused.
#[test]
fn an_invoice_preview_changes_nothing() {
    if Command::new("typst").arg("--version").output().is_err() {
        return;
    }
    let dir = books("preview", &[]);
    let out = dir.parent().unwrap().join("preview.pdf");
    let before = log_len(&dir);
    let said = ok(&dir, &["invoice", "--to", "C", "--item", "1|100|x", "--date", "2026-03-01", "--preview", out.to_str().unwrap()]);
    assert!(said.contains("Preview of invoice 2026-0001") && said.contains("Nothing is booked"), "{said}");
    assert!(std::fs::read(&out).unwrap().starts_with(b"%PDF"));
    assert_eq!(log_len(&dir), before);
    assert!(!dir.join("invoices").exists() && !dir.join("templates").exists());
    let status = Command::new("git").args(["status", "--porcelain"]).current_dir(&dir).output().unwrap();
    assert!(status.stdout.is_empty(), "{}", String::from_utf8_lossy(&status.stdout));
    if let Ok(t) = Command::new("pdftotext").arg(&out).arg("-").output() {
        assert!(String::from_utf8_lossy(&t.stdout).contains("PREVIEW"));
    }
    refused(&dir, &["invoice", "--to", "C", "--item", "1|100|x", "--date", "2026-03-01", "--preview", "in-the-books.pdf"], "in the books");
    // The number it showed is the one issued next.
    assert_eq!(json(&dir, &["invoice", "--to", "C", "--item", "1|100|x", "--date", "2026-03-01"])["number"], "2026-0001");
}

/// record said nothing of how the statement stood against the books.
#[test]
fn record_says_how_the_books_stand() {
    let dir = books("record-says", &[]);
    let a = entry(&dir, &["post", "--date", "2026-03-01", "--desc", "Float", "Assets:Cash=10.00", "Equity:Opening=-10.00"]);
    ok(&dir, &["post", "--date", "2026-03-02", "--desc", "More", "Assets:Cash=5.00", "Equity:Opening=-5.00"]);
    let said = ok(&dir, &["record", "--account", "Assets:Cash", "--date", "2026-03-31", "--balance", "10.00", &format!("{a}.0")]);
    assert!(said.contains("In the books 15.00 EUR on 2026-03-31; 1 posting not yet cleared, 5.00 EUR"), "{said}");
    ok(&dir, &["unrecord", "--account", "Assets:Cash"]);
    let said = ok(&dir, &["record", "--account", "Assets:Cash", "--date", "2026-03-31", "--balance", "15.00", "--all"]);
    assert!(said.contains("The books agree"), "{said}");
}

/// An invoice open in full said only "open"; the closed period's refusal
/// gave no way on; skip was refused where another option was asked for;
/// init's help named no questions.
#[test]
fn small_things_of_the_fourth_run() {
    let dir = books("small-four", &[]);
    ok(&dir, &["invoice", "--to", "C", "--item", "1|100|x", "--date", "2026-03-01"]);
    assert!(ok(&dir, &["invoices"]).contains("open, 110.00 EUR"));
    ok(&dir, &["config", "set", "company.closed_through", "2026-03-31"]);
    refused(&dir, &["post", "--date", "2026-03-15", "--desc", "Late", "Expenses:General=1.00", "Assets:Bank=-1.00"], "the first open day is 2026-04-01");
    let help = ok(&dir, &["init", "--help"]);
    assert!(help.contains("Questions, in the order asked") && help.contains("Currency code") && help.contains("Add another payment option"), "{help}");
    let base = std::env::temp_dir().join(format!("abo-reg-skip-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    let mut c = Command::new(env!("CARGO_BIN_EXE_abo"));
    c.args(["init", "Skip Co"]).current_dir(&base).env("ABO_TODAY", TODAY).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = c.spawn().unwrap();
    use std::io::Write as _;
    child.stdin.take().unwrap().write_all(b"Main St 1\n\nCH\n\ncash\nAt the till\n\n\n\n\nskip\nchf\nnone\nt\nt@t\n").unwrap();
    let o = child.wait_with_output().unwrap();
    assert!(o.status.success(), "{}{}", String::from_utf8_lossy(&o.stdout), err(&o));
}

/// Fourth run: bills were listed by id, not by date, a long description
/// pushed the amounts out of their column, and nothing said which bill had
/// its document.
#[test]
fn bills_are_listed_newest_first_with_their_documents() {
    let dir = books("bills-order", &[]);
    let late = entry(&dir, &["bill", "--date", "2026-03-20", "--desc", "A description long enough to push every column out of line", "Expenses:General=1.00", "Liabilities:Payable=-1.00"]);
    let early = entry(&dir, &["bill", "--date", "2026-03-01", "--desc", "Early", "Expenses:General=2.00", "Liabilities:Payable=-2.00"]);
    let said = ok(&dir, &["bills"]);
    let lines: Vec<&str> = said.lines().take(2).collect();
    assert!(lines[0].starts_with(&format!("{late:>5}")) && lines[1].starts_with(&format!("{early:>5}")), "{said}");
    assert_eq!(lines[0].find("1.00 EUR"), lines[1].find("2.00 EUR"), "{said}");
}

// ---- found by the sixth CLI run, 2026-10-07 ----

/// A hand edit of an invoice's posting, committed, was written back inside
/// the next booking's commit, unsaid; check called it only "not as abo
/// writes it".
#[test]
fn text_not_as_abo_writes_it_holds_changes_up_until_tidied() {
    let dir = books("derived-edit", &[]);
    ok(&dir, &["invoice", "--to", "C", "--item", "1|100|x", "--date", "2026-03-01"]);
    let j = read(&dir, "journal/2026.journal");
    std::fs::write(dir.join("journal/2026.journal"), j.replace("-100.00 EUR", "-150.00 EUR")).unwrap();
    let o = abo(&dir, &["check"]);
    assert!(String::from_utf8_lossy(&o.stdout).contains("an invoice's or credit note's postings follow from what it says"), "{}", String::from_utf8_lossy(&o.stdout));
    let o = abo(&dir, &["post", "--date", "2026-03-02", "--desc", "More", "Expenses:General=1.00", "Assets:Bank=-1.00"]);
    assert!(err(&o).contains("git restore") && !err(&o).contains("git commit"), "{}", err(&o));
    git(&dir, &["commit", "-qam", "By hand"]);
    refused(&dir, &["post", "--date", "2026-03-02", "--desc", "More", "Expenses:General=1.00", "Assets:Bank=-1.00"], "`abo restore`");
    assert!(ok(&dir, &["restore"]).contains("invoice 2026-0001 on 2026-03-01, which abo's last commit holds, was changed by hand"));
    assert_eq!(read(&dir, "journal/2026.journal"), j);
    ok(&dir, &["post", "--date", "2026-03-02", "--desc", "More", "Expenses:General=1.00", "Assets:Bank=-1.00"]);
}

/// A document named by the path of its own file was "not filed".
#[test]
fn a_document_is_named_by_its_own_file_too() {
    let dir = books("doc-path", &[]);
    std::fs::write(dir.join("../scan.pdf"), b"%PDF-1.4 mine\n%%EOF\n").unwrap();
    let scan = dir.join("../scan.pdf").display().to_string();
    ok(&dir, &["file", "--date", "2026-03-05", "--issuer", "Shop", &scan]);
    ok(&dir, &["unfile", &scan]);
    refused(&dir, &["unfile", &scan], "is not filed; `abo file` files it");
}

/// Plain `abo bal` came out short of nil, what is owed in USD not at its
/// cost. Now each account in its own commodity, and one in another than the
/// company's in that too, at cost where there is no price; the total nil.
#[test]
fn bal_shows_each_account_in_its_own_commodity_and_the_companys() {
    let dir = books("bal-cost", &[]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["bill", "--date", "2026-03-01", "--desc", "Licence", "Expenses:General=230.00", "Liabilities:Payable=-250.00 USD @@ 230.00 EUR"]);
    let said = ok(&dir, &["bal"]);
    assert!(said.contains("-250.00 USD") && said.contains("(-230.00 EUR)  Liabilities:Payable:USD") && said.trim_end().ends_with("0.00 EUR"), "{said}");
    // At the latest price, once there is one.
    ok(&dir, &["price", "add", "2026-03-02", "USD", "0.90", "EUR"]);
    let said = ok(&dir, &["bal"]);
    assert!(said.contains("(-225.00 EUR)  Liabilities:Payable:USD") && said.trim_end().ends_with("0.00 EUR"), "{said}");
}

/// Splitting an account in use was refused with no way round said.
#[test]
fn splitting_an_account_in_use_says_how() {
    let dir = books("split", &[]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "Float", "Assets:Bank=10.00", "Equity:Opening=-10.00"]);
    refused(&dir, &["account", "add", "Assets:Bank:Savings"], "an account in use takes no accounts under it: declare the new one beside it");
}

/// The crypto option's wallet was --address, as a company's address line is.
#[test]
fn a_wallet_is_a_wallet() {
    let dir = books("wallet", &[]);
    ok(&dir, &["payment-options", "add", "btc", "--kind", "crypto", "--network", "Bitcoin", "--wallet", "bc1qxy2kgdygjrsqtzq2n0yrf2493p83kkfjhx0wlh"]);
    assert!(log_jsonl(&dir).contains("--wallet=bc1q"));
}

// ---- found by the seventh CLI run, 2026-10-07 ----

/// `-p ytd` worked in pl and vat, and in bal failed with hledger's parse error.
#[test]
fn bal_takes_ytd_as_pl_does() {
    let dir = books("bal-ytd", &[]);
    ok(&dir, &["post", "--date", "2027-03-01", "--desc", "Fees", "Expenses:General=5.00", "Assets:Bank=-5.00"]);
    assert!(ok(&dir, &["bal", "Expenses", "-p", "ytd"]).contains("5.00 EUR"));
    assert!(ok(&dir, &["reg", "Expenses", "--period=ytd"]).contains("Fees"));
}

/// A bill without what it owes said so, with no posting to add.
#[test]
fn a_bill_without_its_debt_says_what_to_add() {
    let dir = books("bill-debt", &[]);
    refused(&dir, &["bill", "--date", "2026-03-03", "--desc", "Chairs", "Expenses:General=400.00", "Assets:VAT:Input=40.00"], "a posting crediting what is owed, 'Liabilities:Payable'");
}

/// Booking to an account with accounts under it gave the hint for declaring one.
#[test]
fn the_splitting_hint_is_for_declaring_alone() {
    let dir = books("split-hint", &[]);
    ok(&dir, &["account", "add", "Assets:Savings:Current"]);
    let o = abo(&dir, &["post", "--date", "2026-03-01", "--desc", "x", "Assets:Savings=1.00", "Equity:Opening=-1.00"]);
    assert!(!o.status.success() && !err(&o).contains("declare the new one beside it"), "{}", err(&o));
}

/// The VAT rate an invoice took was said nowhere but in its PDF; and a
/// customer of a country, invoiced by a company of none, got VAT unsaid.
#[test]
fn an_invoice_says_its_vat_rate() {
    let dir = books("vat-said", &["--tax-id", "TAX-1"]);
    let o = abo(&dir, &["invoice", "--to", "C", "--customer-tax-id", "IE6388047V", "--item", "1|100|x", "--date", "2026-03-01"]);
    let said = String::from_utf8_lossy(&o.stdout);
    assert!(o.status.success() && said.contains(", VAT 10% (the configured rate: the company's tax number (TAX-1) names no country"), "{said}");
}

/// record said how the books stood, not what the statement said.
#[test]
fn record_says_what_the_statement_says() {
    let dir = books("record-statement", &[]);
    let id = entry(&dir, &["post", "--date", "2026-03-01", "--desc", "Float", "Assets:Bank=10.00", "Equity:Opening=-10.00"]);
    assert!(ok(&dir, &["record", "--date", "2026-03-31", "--balance", "10.00", &format!("{id}.0")]).contains("The statement says 10.00 EUR."));
}

// ---- asked for after the seventh CLI run, 2026-10-07 ----

/// The reports are named in full: balance and register, the short names
/// kept, unshown, for what was typed before; --period wherever -p is taken.
#[test]
fn balance_and_register_are_named_in_full() {
    let dir = books("full-names", &[]);
    let help = ok(&dir, &["--help"]);
    assert!(help.contains("  balance ") && help.contains("  register ") && !help.contains("  bal ") && !help.contains("  reg "), "{help}");
    ok(&dir, &["post", "--date", "2027-03-01", "--desc", "Fees", "Expenses:General=5.00", "Assets:Bank=-5.00"]);
    for cmd in [&["balance", "Expenses"][..], &["register", "Expenses"], &["bal", "Expenses"], &["reg", "Expenses"]] {
        for p in [&["-p", "2027"][..], &["--period", "2027"], &["--period", "ytd"], &["-p", "ytd"]] {
            assert!(ok(&dir, &[cmd, p].concat()).contains("5.00 EUR"), "{cmd:?} {p:?}");
        }
    }
    let o = abo(&dir, &["pl", "-p", "ytd"]);
    assert!(!err(&o).contains("unexpected argument"), "{}", err(&o));
}

/// A bill may say the supplier's number for it and when it is due, either,
/// both or neither: written as its tags, listed, overdue when open past it.
#[test]
fn a_bill_says_its_number_and_due_date_if_it_has_them() {
    let dir = books("bill-number", &[]);
    let id = entry(&dir, &["bill", "--date", "2027-05-01", "--desc", "Chairs", "--number", "INV-4471", "--due", "2027-05-31", "Expenses:General=40.00", "Liabilities:Payable=-40.00"]);
    ok(&dir, &["bill", "--date", "2027-06-02", "--desc", "Paper", "Expenses:General=9.00", "Liabilities:Payable=-9.00"]);
    let j = read(&dir, "journal/2027.journal");
    assert!(j.contains("    ; bill:\n    ; number: INV-4471\n    ; due: 2027-05-31\n"), "{j}");
    let said = ok(&dir, &["bills"]);
    assert!(said.contains("INV-4471      Chairs") && said.contains("due 2027-05-31") && said.contains("open, overdue"), "{said}");
    let v = json(&dir, &["bills"]);
    let row = v["bills"].as_array().unwrap().iter().find(|b| b["entry"] == id.parse::<u64>().unwrap()).unwrap().clone();
    assert_eq!((row["number"].as_str(), row["due"].as_str(), row["overdue"].as_bool()), (Some("INV-4471"), Some("2027-05-31"), Some(true)), "{row}");
    assert!(log_jsonl(&dir).contains("--number=INV-4471"));
    refused(&dir, &["bill", "--date", "2027-05-01", "--desc", "Early", "--due", "2027-04-01", "Expenses:General=1.00", "Liabilities:Payable=-1.00"], "before its own date");
    refused(&dir, &["bill", "--date", "2027-05-01", "--desc", "Comma", "--number", "A,B", "Expenses:General=1.00", "Liabilities:Payable=-1.00"], "I-B3");
    // The same number and debt, months apart: the same bill.
    refused(&dir, &["bill", "--date", "2027-06-20", "--desc", "Chairs again", "--number", "INV-4471", "Expenses:General=40.00", "Liabilities:Payable=-40.00"], "under the supplier's number INV-4471");
    // Said to be another, all the same (the first web run): a supplier
    // numbers each bill once.
    refused(&dir, &["bill", "--date", "2027-06-20", "--desc", "Chairs again", "--number", "INV-4471", "--again", "Expenses:General=40.00", "Liabilities:Payable=-40.00"], "so this is that bill");
}

// ---- found by the eighth CLI run, 2026-10-07 ----

/// The warning that the rate took no account of where the customer is
/// showed with a rate given; and a bill's number was cut off with its
/// description.
#[test]
fn small_things_of_the_eighth_run() {
    let dir = books("eighth", &["--tax-id", "TAX-1"]);
    let o = abo(&dir, &["invoice", "--to", "C", "--customer-tax-id", "IE6388047V", "--item", "1|100|x", "--date", "2026-03-01", "--vat-rate", "0", "--vat-reason", "Reverse charge"]);
    assert!(o.status.success() && !err(&o).contains("took no account"), "{}", err(&o));
    ok(&dir, &["bill", "--date", "2026-03-03", "--number", "2026-4471", "--desc", "A description long enough to be cut where it ends", "Expenses:General=1.00", "Liabilities:Payable=-1.00"]);
    assert!(ok(&dir, &["bills"]).contains("2026-4471"));
}

/// A hand edit's refusal said what it broke, not what the edit was nor why
/// abo would not run even the command that would mend it.
#[test]
fn a_hand_edit_is_shown_and_the_refusal_says_why() {
    let dir = books("hand-why", &[]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "Fees", "Expenses:General=5.00", "Assets:Bank=-5.00"]);
    std::fs::write(dir.join("journal/accounts.journal"), read(&dir, "journal/accounts.journal").replace("account Expenses:General\n", "")).unwrap();
    let o = abo(&dir, &["account", "add", "Expenses:General"]);
    let e = err(&o);
    assert!(!o.status.success() && e.contains("  -account Expenses:General") && e.contains("not even one that would mend it") && e.contains("its commit would take this one in as abo's own"), "{e}");
    assert!(ok(&dir, &["--help"]).contains("abo commits every change it makes"));
}

// ---- found by the short ninth CLI run, 2026-10-07 ----

/// A report on books holding a change abo did not make warned only of "a
/// problem"; and an empty list of prices printed nothing.
#[test]
fn reports_say_a_hand_edit_is_there() {
    let dir = books("report-hand", &[]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "Fees", "Expenses:General=5.00", "Assets:Bank=-5.00"]);
    assert!(ok(&dir, &["price"]).contains("No prices declared"));
    std::fs::write(dir.join("journal/accounts.journal"), read(&dir, "journal/accounts.journal").replace("account Expenses:General\n", "")).unwrap();
    let o = abo(&dir, &["pl", "-p", "2026"]);
    assert!(o.status.success() && err(&o).contains("holds a change abo did not make"), "{}", err(&o));
}

// ---- found by the first web run, 2026-10-07 ----

/// A bill under a standing bill's number of the supplier's, owing the same,
/// went in when said to be another.
#[test]
fn the_same_supplier_number_is_that_bill_whatever_is_said() {
    let dir = books("same-number", &[]);
    let bill = ["bill", "--date", "2026-03-03", "--desc", "Chairs", "--number", "2026-4471", "Expenses:General=40.00", "Liabilities:Payable=-40.00"];
    ok(&dir, &bill);
    let o = abo(&dir, &[&bill[..], &["--again"]].concat());
    assert!(!o.status.success() && err(&o).contains("N8") && err(&o).contains("so this is that bill") && !err(&o).contains("--again"), "{}", err(&o));
}

// ---- found by the third web run, 2026-10-07 ----

/// A document cut short, as a download stopped half way leaves it, was
/// filed: a PDF must end as a PDF does.
#[test]
fn a_document_cut_short_is_refused() {
    let dir = books("cut-short", &["--vat", "none"]);
    let scan = dir.join("../half.pdf");
    std::fs::write(&scan, b"%PDF-1.4\n1 0 obj << /Type /Catalog >>\n").unwrap();
    refused(&dir, &["file", "--date", "2026-03-01", "--issuer", "Acme", &scan.to_string_lossy()], "not a whole PDF");
    std::fs::write(&scan, b"%PDF-1.4\n1 0 obj << /Type /Catalog >>\n%%EOF\n").unwrap();
    ok(&dir, &["file", "--date", "2026-03-01", "--issuer", "Acme", &scan.to_string_lossy()]);
}

/// A VAT-registered company opened with no rate charged: invoices then
/// charged 0% by default, with nothing said.
#[test]
fn a_vat_registered_company_says_its_rate() {
    let base = std::env::temp_dir().join(format!("abo-reg-no-rate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    let o = abo(&base, &["init", "Test Ltd", "--currency", "EUR", "--vat", "effective", "--git-name", "t", "--git-email", "t@example.invalid"]);
    assert!(!o.status.success() && err(&o).contains("A rate is needed"), "{}", err(&o));
    assert!(std::fs::read_dir(&base).unwrap().next().is_none(), "left behind");
}

// ---- found by the fifth web run, 2026-10-07 ----

/// A forgiven bill could be written off against any expense, Rent for a
/// licence, though it takes back only the one it was booked to.
#[test]
fn a_forgiven_bill_comes_off_its_own_expense() {
    let dir = books("forgiven-own", &[]);
    ok(&dir, &["account", "add", "Expenses:Rent"]);
    let (id, _) = bill_entry(&dir, "Devtools", "2026-03-01", "250.00");
    refused(&dir, &["write-off", &id, "--date", "2026-03-05", "--to", "Expenses:Rent"], "was not booked to Expenses:Rent, but to Expenses:General");
    ok(&dir, &["write-off", &id, "--date", "2026-03-05", "--to", "Expenses:General"]);
}

// ---- found by the sixth web run, 2026-10-07 ----

/// The fresh-agent run of section 6: an agreement terminated as of a day to
/// come read as ended already, and its employee as former; and the CLI had
/// no Issue again. An invoice under an agreement starts from its template,
/// and one like it stays under it.
#[test]
fn an_agreement_ending_later_is_active_till_then() {
    let dir = books("ending-later", &[]);
    ok(&dir, &["partner", "add", "sam", "--name", "Sam", "--employee"]);
    ok(&dir, &["agreement", "add", "sam", "--partner", "sam", "--from", "2027-01-01"]);
    let said = ok(&dir, &["agreement", "terminate", "sam", "--on", "2027-12-31"]);
    assert!(said.starts_with("Terminated the agreement sam"), "{said}");
    let said = ok(&dir, &["partner"]);
    assert!(said.contains("Employees:\nsam  Sam") && !said.contains("former"), "{said}");
    let said = ok(&dir, &["agreement", "show", "sam"]);
    assert!(said.contains("active until 2027-12-31, terminated"), "{said}");

    ok(&dir, &["partner", "add", "acme", "--name", "Acme GmbH", "--address", "1 Road"]);
    ok(&dir, &["agreement", "add", "support", "--partner", "acme", "--from", "2027-01-01", "--template", "items=2|50|Support", "--template", "reference=PO 7"]);
    let v = json(&dir, &["invoice", "--partner", "acme", "--agreement", "support"]);
    let n = v["number"].as_str().unwrap_or_else(|| panic!("{v}")).to_string();
    ok(&dir, &["partner", "edit", "acme", "--address", "2 Road"]);
    let v = json(&dir, &["invoice", "--like", &n]);
    let again = v["number"].as_str().unwrap_or_else(|| panic!("{v}"));
    let t = read(&dir, &format!("invoices/2027/{again}.json"));
    assert!(t.contains("2 Road") && t.contains("PO 7") && t.contains("Support") && t.contains("\"agreement\": \"support\""), "{t}");
    let said = ok(&dir, &["agreement", "show", "support"]);
    assert!(said.contains(&format!("invoice {n}  to acme  version 1")) && said.contains(&format!("invoice {again}  to acme")), "{said}");
}

/// Former employees, those whose agreements have all ended, were listed
/// with the current ones; they are counted, and listed with --former only.
#[test]
fn former_employees_are_listed_apart() {
    let dir = books("former", &[]);
    ok(&dir, &["partner", "add", "sam", "--name", "Sam Now", "--employee"]);
    ok(&dir, &["partner", "add", "alex", "--name", "Alex Then", "--employee=yes"]);
    ok(&dir, &["agreement", "add", "alex", "--partner", "alex", "--from", "2026-01-01"]);
    ok(&dir, &["agreement", "terminate", "alex", "--on", "2026-12-31"]);
    let said = ok(&dir, &["partner"]);
    assert!(said.contains("Sam Now") && !said.contains("Alex Then") && said.contains("1 former employee; `abo partner list --former`"), "{said}");
    let said = ok(&dir, &["partner", "list", "--former"]);
    let (now, then) = said.split_once("Former employees").unwrap_or_else(|| panic!("{said}"));
    assert!(now.contains("Sam Now") && !now.contains("Alex Then") && then.contains("Alex Then"), "{said}");
    let said = ok(&dir, &["agreement", "show", "alex"]);
    assert!(said.contains("no signed copy filed: `abo file --for alex/1"), "{said}");
    // An ended agreement likewise: counted, and listed with --ended.
    let said = ok(&dir, &["agreement"]);
    assert!(!said.contains("alex  ") && said.contains("1 ended agreement; `abo agreement list --ended`"), "{said}");
    let said = ok(&dir, &["agreement", "list", "--ended"]);
    assert!(said.split_once("Ended").is_some_and(|(_, e)| e.contains("alex  ")), "{said}");
}

/// Shareholders are partners marked so, as employees are: listed under a
/// heading of their own, one who is also an employee under both.
#[test]
fn shareholders_are_listed_apart_and_with_the_employees() {
    let dir = books("shareholders", &[]);
    ok(&dir, &["partner", "add", "sam", "--name", "Sam Both", "--employee", "--shareholder"]);
    ok(&dir, &["partner", "add", "anna", "--name", "Anna Founder", "--shareholder=yes"]);
    ok(&dir, &["partner", "add", "acme", "--name", "Acme GmbH"]);
    assert!(read(&dir, "partners.toml").contains("shareholder = true"));
    let said = ok(&dir, &["partner"]);
    let (others, rest) = said.split_once("Employees:").unwrap_or_else(|| panic!("{said}"));
    let (employees, shareholders) = rest.split_once("Shareholders:").unwrap_or_else(|| panic!("{said}"));
    assert!(others.contains("Acme GmbH") && !others.contains("Anna") && !others.contains("Sam"), "{said}");
    assert!(employees.contains("Sam Both") && !employees.contains("Anna"), "{said}");
    assert!(shareholders.contains("Sam Both") && shareholders.contains("Anna Founder") && !shareholders.contains("Acme"), "{said}");
    ok(&dir, &["partner", "edit", "anna", "--shareholder", "no"]);
    assert!(!ok(&dir, &["partner"]).contains("Shareholders:\nanna"));
    refused(&dir, &["partner", "edit", "anna", "--shareholder", "maybe"], "--shareholder takes yes or no");
}

/// An agreement was added, its signed copy filed, and the one it replaced
/// ended, by three commands; one does all three, as one change.
#[test]
fn an_agreement_comes_with_its_scan_and_replaces_another() {
    let dir = books("scan-replaces", &[]);
    ok(&dir, &["partner", "add", "acme", "--name", "Acme GmbH"]);
    ok(&dir, &["agreement", "add", "old", "--partner", "acme", "--from", "2027-01-01"]);
    std::fs::write(dir.join("signed.pdf"), b"%PDF-1.4 signed\n%%EOF\n").unwrap();
    let said = ok(&dir, &["agreement", "add", "new", "--partner", "acme", "--from", "2027-05-01", "--scan", "signed.pdf", "--signed", "2027-04-20", "--replaces", "old"]);
    assert!(said.contains("Added the agreement new") && said.contains("Filed contracts/new/2027-04-20-acme-") && said.contains("Subsumed the agreement old by new, its last day 2027-04-30"), "{said}");
    let said = ok(&dir, &["agreement", "show", "old"]);
    assert!(said.contains("subsumed by new, its last day 2027-04-30"), "{said}");
    // One change: one undo takes back all three.
    std::fs::remove_file(dir.join("signed.pdf")).unwrap();
    ok(&dir, &["undo"]);
    let said = ok(&dir, &["agreement", "list", "--ended"]);
    assert!(!said.contains("new  ") && said.contains("old  active"), "{said}");
}

/// An entry booked by hand names whom and what it is about: listed on the
/// partner's page and the agreement's, tagged in the journal, and holding
/// both against removal. An employee whose agreements end is one until then.
#[test]
fn an_entry_names_its_partner_and_agreement() {
    let dir = books("linked", &[]);
    ok(&dir, &["partner", "add", "clean-co", "--name", "Clean & Co"]);
    ok(&dir, &["partner", "add", "sam", "--name", "Sam Example", "--employee"]);
    ok(&dir, &["agreement", "add", "cleaning", "--partner", "clean-co", "--from", "2027-01-01"]);
    ok(&dir, &["agreement", "add", "sam", "--partner", "sam", "--from", "2027-01-01"]);
    // The agreement's one party, when no partner is said.
    ok(&dir, &["post", "--date", "2027-02-01", "--agreement", "cleaning", "--desc", "Cleaning, January", "Expenses:General=250.00", "Assets:Bank=-250.00"]);
    let journal = read(&dir, "journal/2027.journal");
    assert!(journal.contains("Cleaning, January\n    ; id: 1\n    ; agreement: cleaning\n    ; partner: clean-co\n"), "{journal}");
    let said = ok(&dir, &["agreement", "show", "cleaning"]);
    assert!(said.contains("Entries about it:\n  2027-02-01  entry 1  Cleaning, January") && !said.contains("invoice template"), "{said}");
    assert!(ok(&dir, &["partner", "list", "--json"]).contains("\"what\": \"entry 1\""));
    refused(&dir, &["post", "--date", "2027-02-01", "--partner", "sam", "--agreement", "cleaning", "--desc", "Wrong", "Expenses:General=1.00", "Assets:Bank=-1.00"], "not a party to it");
    refused(&dir, &["partner", "remove", "clean-co"], "entry 1");
    refused(&dir, &["agreement", "remove", "cleaning"], "entry 1");
    // The journal reads back as written.
    ok(&dir, &["check"]);
    ok(&dir, &["agreement", "terminate", "sam", "--until", "2027-07-31"]);
    assert!(ok(&dir, &["partner"]).contains("sam  Sam Example  employee until 2027-07-31"));
}

/// Invoiced in arrears: an invoice for a period is under the version in
/// force on its first day, whatever day it is dated; dated after the
/// agreement's last day, it is issued under it still, whatever its period.
#[test]
fn an_invoice_in_arrears_is_under_the_terms_of_its_period() {
    let dir = books("arrears", &[]);
    ok(&dir, &["partner", "add", "nordlicht", "--name", "Nordlicht AG"]);
    ok(&dir, &["agreement", "add", "retainer", "--partner", "nordlicht", "--from", "2027-01-01", "--template", "items=1|1500|Retainer"]);
    let invoice = |date: &'static str, period: &'static str| vec!["invoice", "--partner", "nordlicht", "--agreement", "retainer", "--date", date, "--period", period];
    ok(&dir, &invoice("2027-05-03", "2027-04-01..2027-04-30"));
    // New terms from May, though April's invoice is dated in May.
    ok(&dir, &["agreement", "amend", "retainer", "--from", "2027-05-01", "--template", "items=1|1800|Retainer"]);
    let v = json(&dir, &invoice("2027-05-04", "2027-04-01..2027-04-30"));
    let april = read(&dir, &format!("invoices/2027/{}.json", v["number"].as_str().unwrap()));
    assert!(april.contains("\"1500\"") && !april.contains("1800"), "{april}");
    // May's, sent in June, after the agreement's last day.
    ok(&dir, &["agreement", "terminate", "retainer", "--until", "2027-05-31"]);
    let v = json(&dir, &invoice("2027-06-02", "2027-05-01..2027-05-31"));
    let may = read(&dir, &format!("invoices/2027/{}.json", v["number"].as_str().unwrap()));
    assert!(may.contains("\"1800\""), "{may}");
    ok(&dir, &invoice("2027-06-02", "2027-06-01..2027-06-30"));
    let said = ok(&dir, &["agreement", "show", "retainer"]);
    assert!(said.contains("2027-06-02  invoice 2027-0003  to nordlicht  version 2") && said.contains("2027-05-04  invoice 2027-0002  to nordlicht  version 1"), "{said}");
}

/// The log, a JSON line a change, as `abo log --json` gives it.
fn log_jsonl(dir: &Path) -> String {
    let o = std::process::Command::new(env!("CARGO_BIN_EXE_abo")).args(["--json", "log", "--since", "1900-01-01"]).current_dir(dir).output().unwrap();
    let v: Vec<serde_json::Value> = serde_json::from_slice(&o.stdout).unwrap_or_default();
    v.iter().map(|l| format!("{l}\n")).collect()
}

// ---- the known faults of the first runs, fixed ----

/// Two payment options do not pay to one IBAN, nor to one wallet.
#[test]
fn an_iban_is_one_options() {
    let dir = books("iban-twice", &[]);
    ok(&dir, &["payment-options", "add", "one", "--ni", "--label", "A", "--holder", "X", "--iban", "CH9300762011623852957"]);
    refused(&dir, &["payment-options", "add", "two", "--ni", "--label", "B", "--holder", "X", "--iban", "CH93 0076 2011 6238 5295 7", "--account", "Assets:Bank:Two"], "the IBAN is one's already");
    let wallet = |id: &'static str, account: &'static str| vec!["payment-options", "add", id, "--ni", "--kind", "crypto", "--label", "W", "--network", "Bitcoin", "--wallet", "bc1qar0srrr7xfkvy5l643lydnw9re59gtzzwf5mdq", "--account", account];
    ok(&dir, &wallet("w1", "Assets:Crypto:One"));
    refused(&dir, &wallet("w2", "Assets:Crypto:Two"), "the wallet is w1's already");
    clean(&dir);
}

/// Without VAT registration an invoice in BTC says of VAT what one in EUR
/// does: nothing.
#[test]
fn an_invoice_in_btc_says_of_vat_what_one_in_eur_does() {
    let dir = books("btc-no-vat", &["--vat", "none"]);
    ok(&dir, &["commodity", "add", "BTC", "8"]);
    ok(&dir, &["price", "add", "2026-03-01", "BTC", "60000", "EUR"]);
    let vat = |currency: &str, item: &str| {
        ok(&dir, &["invoice", "--to", "C", "--item", item, "--currency", currency, "--date", "2026-03-01"]);
        let d: serde_json::Value = serde_json::from_str(&read(&dir, ".abo/invoice.json")).unwrap();
        (d["vat_rate"].clone(), d.get("vat_reason").cloned(), d.get("vat_home").cloned())
    };
    assert_eq!(vat("BTC", "1|0.001|x"), vat("EUR", "1|10|x"));
}

/// A month or a day that is not there is no period: hledger reads 2026-13
/// as a period with no dates, and a report of it would show nothing.
#[test]
fn a_month_not_there_is_no_period() {
    let dir = books("period-13", &[]);
    for p in ["2026-13", "2026-02-30"] {
        refused(&dir, &["pl", "--period", p], "is not a period");
    }
    ok(&dir, &["pl", "--period", "2026-12"]);
    // Nor in balance and register, which pass the rest to hledger.
    for args in [&["balance", "-p", "2026-13"][..], &["register", "--period=2026-02-30"], &["balance", "-b", "2026-13-01"], &["balance", "date:2026-13"]] {
        refused(&dir, args, "is not a period");
    }
    ok(&dir, &["balance", "-p", "2026-12"]);
}

/// typst's errors reach the terminal one to a line, in ASCII, not drawn in
/// boxes.
#[test]
fn a_typst_error_is_ascii() {
    let dir = books("typst-ascii", &[]);
    invoice(&dir, "2026-0001", "2026-03-01", "10.00");
    let template = dir.join("templates/invoice.typ");
    let mut t = std::fs::read_to_string(&template).unwrap();
    t.push_str("#let x = (\n");
    std::fs::write(&template, t).unwrap();
    by_hand(&dir, "Break the template");
    let o = abo(&dir, &["invoice", "--to", "C", "--item", "1|10|x", "--vat-rate", "0", "--vat-reason", "Export", "--date", "2026-03-02"]);
    let e = err(&o);
    assert!(!o.status.success() && e.contains("templates/invoice.typ:") && e.contains("unclosed delimiter") && e.is_ascii(), "{e}");
}

// ---- decided after the CLI swarm, 2026-11-22 ----

/// An entry typed by hand into main.journal was not read: `abo check` called
/// the file only not as abo writes it, and `abo tidy`, which it pointed to,
/// took the entry out. Now one typed anywhere is read as hledger reads it,
/// named, and taken in by tidy; one hledger cannot read, said at its line
/// with hledger's reason, and left where it is.
#[test]
fn an_entry_typed_by_hand_is_taken_in() {
    let dir = books("by-hand", &[]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "First", "Expenses:General 5", "Assets:Bank"]);
    let main = read(&dir, "journal/main.journal");
    std::fs::write(dir.join("journal/main.journal"), format!("{main}\n2026-03-02 Typed by hand\n    Expenses:General  4.00 EUR\n    Assets:Bank\n")).unwrap();
    let year = read(&dir, "journal/2026.journal");
    std::fs::write(dir.join("journal/2026.journal"), format!("{year}\n2026/03/03 Typed too\n  Expenses:General  EUR 1,000\n  Assets:Bank\n")).unwrap();
    by_hand(&dir, "By hand");
    let o = abo(&dir, &["check"]);
    let said = String::from_utf8_lossy(&o.stdout).into_owned();
    assert!(said.contains("journal/main.journal:4") && said.contains("\"2026-03-02 Typed by hand\" is an entry abo did not write") && said.contains("as entry 3"), "{said}");
    ok(&dir, &["tidy"]);
    ok(&dir, &["check"]);
    let j = read(&dir, "journal/2026.journal");
    assert!(j.contains("2026-03-02 Typed by hand\n    ; id: 3") && j.contains("2026-03-03 Typed too\n    ; id: 2") && j.contains("-1000.00 EUR"), "{j}");
    assert!(!read(&dir, "journal/main.journal").contains("Typed"));
    // One that does not balance: said as hledger says it, and not taken in.
    let main = read(&dir, "journal/main.journal");
    std::fs::write(dir.join("journal/main.journal"), format!("{main}\n2026-03-04 Unbalanced\n    Expenses:General  4.00 EUR\n    Assets:Bank  -3.00 EUR\n")).unwrap();
    by_hand(&dir, "By hand again");
    // An entry typed by hand is read as hledger reads it alone: one hledger
    // cannot read, the books cannot be, at its line, with hledger's reason.
    refused(&dir, &["check"], "journal/main.journal:4: hledger cannot read it: This transaction is unbalanced. The real postings' sum should be 0 but is: 1.00 EUR");
    refused(&dir, &["tidy"], "the books cannot be read");
    assert!(read(&dir, "journal/main.journal").contains("Unbalanced"));
}

/// `abo entries Pens` found every entry posting to Expenses. Each word is a
/// pattern now, as hledger takes a query.
#[test]
fn entries_takes_patterns() {
    let dir = books("patterns", &[]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "Pens", "Expenses:General 5", "Assets:Bank"]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "Paper", "Expenses:General 6", "Assets:Bank"]);
    let all = ok(&dir, &["entries", "pens"]);
    assert!(all.contains("Paper"), "{all}");
    let one = ok(&dir, &["entries", "^pens$"]);
    assert!(one.contains("Pens") && !one.contains("Paper"), "{one}");
    refused(&dir, &["entries", "("], "is not a pattern");
}

/// Piped to `head`, abo panicked when head was done.
#[test]
fn a_closed_pipe_ends_abo_quietly() {
    let dir = books("pipe", &[]);
    for i in 0..30 {
        ok(&dir, &["post", "--date", "2026-03-01", "--desc", &format!("Entry {i}"), "Expenses:General 1", "Assets:Bank"]);
    }
    let mut child = Command::new(env!("CARGO_BIN_EXE_abo")).args(["log", "--last", "1000"]).current_dir(&dir).env("ABO_TODAY", TODAY).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    drop(child.stdout.take());
    let o = child.wait_with_output().unwrap();
    assert!(!err(&o).contains("panicked"), "{}", err(&o));
}

/// A file beside the books held undo up while `abo check` said all was
/// well. Now undo stops only at what holds git up, which check says too.
#[test]
fn undo_and_check_agree() {
    let dir = books("undo-check", &[]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "Pens", "Expenses:General 5", "Assets:Bank"]);
    std::fs::write(dir.join("stray.pdf"), "x").unwrap();
    assert!(ok(&dir, &["check"]).contains("No problems."));
    ok(&dir, &["undo"]);
    ok(&dir, &["undo"]);
    Command::new("git").args(["add", "stray.pdf"]).current_dir(&dir).status().unwrap();
    let said = ok(&dir, &["check"]);
    assert!(said.contains("stray.pdf is staged and not committed, and `abo undo` takes nothing back"), "{said}");
    refused(&dir, &["undo"], "stray.pdf is staged");
}

/// A debt in another commodity paid at another cost than it was booked at
/// left the difference on its account at cost. The payment books it now,
/// as an exchange gain or loss, and says so; `abo check` says one booked
/// before with the commands that book it.
#[test]
fn an_exchange_difference_is_booked_with_its_payment() {
    let dir = books("exchange", &[]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    let bill = entry(&dir, &["bill", "--date", "2026-03-01", "--desc", "Licence", "Expenses:General 92.00", "Liabilities:Payable -100.00 USD @@ 92.00 EUR"]);
    refused(&dir, &["pay", &bill, "--cost", "95.00 EUR", "--from", "Assets:Bank", "--date", "2026-03-05"], "Expenses:ExchangeLosses is not declared: the payment costs more than the debt was booked at");
    ok(&dir, &["account", "add", "Expenses:ExchangeLosses"]);
    let said = ok(&dir, &["pay", &bill, "--cost", "95.00 EUR", "--from", "Assets:Bank", "--date", "2026-03-05"]);
    assert!(said.contains("It cost 3.00 EUR more than its debt was booked at: an exchange loss, booked to Expenses:ExchangeLosses."), "{said}");
    let j = read(&dir, "journal/2026.journal");
    assert!(j.contains("100.00 USD @@ 92.00 EUR") && j.contains("Expenses:ExchangeLosses                         3.00 EUR"), "{j}");
    // Booked as payments were before: said, with what books it, which runs.
    let j = j.replace("    Expenses:ExchangeLosses                         3.00 EUR\n", "").replace("100.00 USD @@ 92.00 EUR\n    Assets:Bank", "100.00 USD @@ 95.00 EUR\n    Assets:Bank");
    std::fs::write(dir.join("journal/2026.journal"), j).unwrap();
    by_hand(&dir, "As before");
    from_before(&dir);
    let said = ok(&dir, &["check"]);
    assert!(said.contains("was paid at 95.00 EUR where its share of what it was booked at is 92.00 EUR: an exchange loss of 3.00 EUR, booked nowhere") && said.contains("`abo revert 2`"), "{said}");
}

/// An invoice in another commodity waited while one in the company's was
/// open: each is owed on a receivable of its own, declared with it.
#[test]
fn debts_in_two_commodities_are_open_at_once() {
    let dir = books("two-receivables", &[]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["price", "add", "2026-03-01", "USD", "0.92", "EUR"]);
    ok(&dir, &["invoice", "--to", "C", "--item", "1|100|Work", "--date", "2026-03-01"]);
    ok(&dir, &["invoice", "--to", "Hudson", "--item", "1|1500|Consulting", "--currency", "USD", "--date", "2026-03-02", "--vat-rate", "0", "--vat-reason", "Export"]);
    assert!(read(&dir, "journal/accounts.journal").contains("account Assets:Receivable:USD"));
    assert!(read(&dir, "journal/2026.journal").contains("Assets:Receivable:USD"));
    ok(&dir, &["bill", "--date", "2026-03-03", "--desc", "Hosting", "Expenses:General 10", "Liabilities:Payable"]);
    ok(&dir, &["account", "add", "Expenses:Hosting"]);
    ok(&dir, &["bill", "--date", "2026-03-03", "--desc", "Licence", "Expenses:Hosting 250.00 USD", "Liabilities:Payable -250.00 USD"]);
    assert!(read(&dir, "journal/2026.journal").contains("Liabilities:Payable:USD"));
}

/// `$` was refused as a commodity, while hledger takes it as one of its own.
#[test]
fn a_currency_sign_is_a_commodity_of_its_own() {
    let dir = books("sign", &[]);
    refused(&dir, &["post", "--date", "2026-03-01", "--desc", "x", "Assets:Cash $5", "Equity:Opening"], "$ is not declared");
    ok(&dir, &["commodity", "add", "$", "2"]);
    ok(&dir, &["account", "add", "Equity:OpeningDollars"]);
    // Equity in dollars, worth their price (N14).
    refused(&dir, &["post", "--date", "2026-03-01", "--desc", "x", "Assets:Cash $5", "Equity:OpeningDollars"], "no price of $");
    ok(&dir, &["price", "add", "2026-03-01", "$", "0.90", "EUR"]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "x", "Assets:Cash $5", "Equity:OpeningDollars"]);
    assert!(read(&dir, "journal/2026.journal").contains("5.00 $"));
}

/// `abo bs 2026-02-28` was refused: the date was --date only.
#[test]
fn bs_takes_a_plain_date() {
    let dir = books("bs-date", &[]);
    assert!(ok(&dir, &["bs", "2026-02-28"]).contains("as at 2026-02-28"));
}

/// An invoice's period was abo's own, both days in it; now hledger's.
#[test]
fn an_invoice_period_is_read_as_hledger_reads_one() {
    let dir = books("period", &[]);
    for (p, from, to) in [("2026-02", "2026-02-01", "2026-02-28"), ("2026-02-01..2026-02-28", "2026-02-01", "2026-02-28"), ("2026-02 to 2026-03", "2026-02-01", "2026-03-31"), ("2026q1", "2026-01-01", "2026-03-31")] {
        let v = json(&dir, &["invoice", "--to", "C", "--item", "1|10|Work", "--date", "2026-03-05", "--period", p]);
        let kept = read(&dir, &format!("invoices/2026/{}.json", v["number"].as_str().unwrap()));
        assert!(kept.contains(&format!("\"from\": \"{from}\"")) && kept.contains(&format!("\"to\": \"{to}\"")), "{p}: {kept}");
    }
    refused(&dir, &["invoice", "--to", "C", "--item", "1|10|Work", "--date", "2026-03-05", "--period", "from 2026-02-01"], "a first and a last day");
}

/// Accounts with a space or a `;` in their names can no longer be declared:
/// a posting's first space ends the name, and `;` begins a comment.
#[test]
fn a_new_account_has_no_space_or_semicolon() {
    let dir = books("account-names", &[]);
    refused(&dir, &["account", "add", "Expenses:Office supplies"], "Expenses:OfficeSupplies");
    refused(&dir, &["account", "add", "Assets:Hi;there"], "Assets:HiThere");
}

// ---- decided after the third CLI swarm, 2026-11-22 ----

/// A comment typed between entries is said, and abo tidy drops nothing:
/// it refuses until the comment is taken out by hand. A cleared mark is
/// taken in without the mark, and said so.
#[test]
fn tidy_drops_no_comment_and_takes_a_mark_off() {
    let dir = books("comments", &[]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "First", "Expenses:General 5", "Assets:Bank"]);
    let main = read(&dir, "journal/main.journal");
    std::fs::write(dir.join("journal/main.journal"), format!("{main}; a note of mine\n")).unwrap();
    let year = read(&dir, "journal/2026.journal");
    std::fs::write(dir.join("journal/2026.journal"), format!("{year}\n2026-03-02 * Fee\n    Expenses:General  2 EUR\n    Assets:Bank\n")).unwrap();
    by_hand(&dir, "By hand");
    let o = abo(&dir, &["check"]);
    let said = String::from_utf8_lossy(&o.stdout).into_owned();
    // Tidy waits on the note: not offered until it is out (round 16).
    assert!(said.contains("\"; a note of mine\" is a comment, and abo keeps none") && !said.contains("`abo tidy`"), "{said}");
    refused(&dir, &["tidy"], "`abo tidy` would drop what these lines say");
    assert!(read(&dir, "journal/main.journal").contains("; a note of mine"));
    std::fs::write(dir.join("journal/main.journal"), main).unwrap();
    by_hand(&dir, "Note out");
    assert!(checked(&dir).contains("without its mark *"));
    ok(&dir, &["tidy"]);
    assert!(read(&dir, "journal/2026.journal").contains("2026-03-02 Fee\n    ; id: 2"));
}

/// A bill names a liability declared: a misspelt one is refused, not
/// declared with the bill.
#[test]
fn a_bill_declares_no_misspelt_liability() {
    let dir = books("misspelt", &[]);
    refused(&dir, &["bill", "--date", "2026-03-01", "--desc", "Typo", "Expenses:General 10", "Liabilities:Payabel"], "Liabilities:Payabel");
    assert!(!ok(&dir, &["account"]).contains("Payabel"));
}

/// An invoice in dollars paid in euros: a gain or loss said as what it
/// brings in, taken back by a revert as such; paid in full, it is settled,
/// not written off. The amount may be grouped, and carry its commodity.
#[test]
fn an_exchange_on_an_invoice_is_said_as_what_it_brings_in() {
    let dir = books("fx-brings-in", &[]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["price", "add", "2026-01-01", "USD", "0.92", "EUR"]);
    for a in ["Income:ExchangeGains", "Expenses:ExchangeLosses", "Assets:Checking"] {
        ok(&dir, &["account", "add", a]);
    }
    ok(&dir, &["partner", "add", "acme", "--name", "Acme Inc", "--address", "NY", "--ni"]);
    ok(&dir, &["invoice", "--date", "2026-02-01", "--to", "acme", "--currency", "USD", "--item", "1|1000|Work", "--ni"]);
    let said = ok(&dir, &["pay", "2026-0001", "--amount", "500", "--cost", "470.00 EUR", "--from", "Assets:Checking", "--date", "2026-03-01"]);
    assert!(said.contains("It brings in 10.00 EUR more than its debt was booked at: an exchange gain, booked to Income:ExchangeGains."), "{said}");
    let said = ok(&dir, &["pay", "2026-0001", "--amount", "600.00 USD", "--cost", "1,000.00 EUR", "--from", "Assets:Checking", "--date", "2026-03-02"]);
    assert!(said.contains("an exchange gain"), "{said}");
    assert!(ok(&dir, &["invoices"]).contains("settled"));
    let said = ok(&dir, &["revert", "3"]);
    assert!(said.contains("It takes back an exchange gain of 448.00 EUR, booked to Income:ExchangeGains."), "{said}");
    refused(&dir, &["pay", "2026-0001", "--amount", "EUR 10"], "give the amount in USD");
    // Paid in its own commodity, it exchanges nothing: check notes no difference.
    ok(&dir, &["account", "add", "Assets:Dollars"]);
    ok(&dir, &["pay", "2026-0001", "--from", "Assets:Dollars", "--date", "2026-03-03"]);
    assert!(ok(&dir, &["invoices"]).contains("settled"));
    let said = ok(&dir, &["check"]);
    assert!(!said.contains("Note:"), "{said}");
}

/// Debts are owed under the account named, one account per commodity, as
/// an hledger user names them; named without its commodity, an account is
/// given it. Books that owed on the receivable itself keep doing so in the
/// company's currency, and owe in another beside it.
#[test]
fn a_debt_is_owed_under_the_account_named_per_commodity() {
    let dir = books("per-commodity", &[]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["price", "add", "2026-03-01", "USD", "0.92", "EUR"]);
    ok(&dir, &["invoice", "--to", "C", "--item", "1|100|Work", "--date", "2026-03-01"]);
    ok(&dir, &["invoice", "--to", "Hudson", "--item", "1|1500|Consulting", "--currency", "USD", "--date", "2026-03-02", "--vat-rate", "0", "--vat-reason", "Export"]);
    ok(&dir, &["bill", "--date", "2026-03-03", "--desc", "Paper", "Expenses:General 10", "Liabilities:Payable"]);
    ok(&dir, &["bill", "--date", "2026-03-03", "--desc", "Pens", "Expenses:General 5", "Liabilities:Payable:EUR"]);
    let j = read(&dir, "journal/2026.journal");
    assert!(j.contains("Assets:Receivable:EUR") && j.contains("Assets:Receivable:USD") && j.matches("Liabilities:Payable:EUR").count() == 2, "{j}");
    ok(&dir, &["check"]);
    // Any account: posted in a commodity one under it is named after.
    for a in ["Assets:Wise", "Assets:Wise:EUR", "Assets:Wise:USD"] {
        ok(&dir, &["account", "add", a]);
    }
    ok(&dir, &["post", "--date", "2026-03-04", "--desc", "Dollars", "Assets:Wise 100 USD @@ 92 EUR", "Assets:Bank"]);
    ok(&dir, &["pay", "2026-0002", "--amount", "100", "--from", "Assets:Wise", "--date", "2026-03-05"]);
    let j = read(&dir, "journal/2026.journal");
    assert!(j.contains("    Assets:Wise:USD                               100.00 USD @@ 92.00 EUR") && j.matches("Assets:Wise:USD").count() == 2, "{j}");

    let old = books("owed-on-itself", &[]);
    ok(&old, &["commodity", "add", "USD", "2"]);
    ok(&old, &["price", "add", "2026-03-01", "USD", "0.92", "EUR"]);
    // An invoice as abo booked one before: on the receivable itself.
    ok(&old, &["invoice", "--to", "C", "--item", "1|100|Work", "--date", "2026-03-01"]);
    for f in ["journal/2026.journal", "journal/accounts.journal", "invoices/2026/2026-0001.json"] {
        let t = read(&old, f).replace("account Assets:Receivable:EUR\n", "").replace("Assets:Receivable:EUR     ", "Assets:Receivable         ").replace("Assets:Receivable:EUR", "Assets:Receivable");
        std::fs::write(old.join(f), t).unwrap();
    }
    // As issued so: in the invoice's own commit, an issued .json never
    // changing after (G-I3).
    git(&old, &["commit", "-qa", "--amend", "--no-edit"]);
    // Books from before, which named no commit's tree.
    from_before(&old);
    ok(&old, &["check"]);
    ok(&old, &["invoice", "--to", "C", "--item", "1|10|More", "--date", "2026-03-01"]);
    ok(&old, &["invoice", "--to", "Hudson", "--item", "1|1500|Consulting", "--currency", "USD", "--date", "2026-03-02", "--vat-rate", "0", "--vat-reason", "Export"]);
    let j = read(&old, "journal/2026.journal");
    assert!(j.matches("    Assets:Receivable  ").count() == 2 && j.contains("Assets:ReceivableUSD") && !j.contains("Assets:Receivable:"), "{j}");
    ok(&old, &["check"]);
}

/// An account named after a commodity, under another, holds that one alone;
/// one abo books to in place of the one named is said; a price may have
/// more places than its commodity; a statement of a parent names its own.
#[test]
fn an_account_named_after_a_commodity_holds_it_alone() {
    let dir = books("named-after", &[]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["price", "add", "2026-03-01", "USD", "0.92", "EUR"]);
    refused(&dir, &["bill", "--date", "2026-03-02", "--desc", "Hosting", "Expenses:General 90 USD", "Liabilities:Payable:EUR"], "post USD to Liabilities:Payable");
    let said = ok(&dir, &["bill", "--date", "2026-03-02", "--desc", "Hosting", "Expenses:General 90 USD", "Liabilities:Payable"]);
    assert!(said.contains("Liabilities:Payable is booked as Liabilities:Payable:USD"), "{said}");
    for a in ["Assets:Wise", "Assets:Wise:EUR", "Assets:Wise:USD"] {
        ok(&dir, &["account", "add", a]);
    }
    refused(&dir, &["post", "--date", "2026-03-02", "--desc", "Mixed", "Assets:Wise:EUR 10 USD @@ 9 EUR", "Assets:Bank"], "post USD to Assets:Wise");
    refused(&dir, &["post", "--date", "2026-03-02", "--desc", "Mixed", "Assets:Wise 10 CHF", "Assets:Bank"], "");
    // Its accounts in commodities alone under it: reconciled in one of them.
    ok(&dir, &["reconcile", "Assets:Wise"]);
    ok(&dir, &["commodity", "add", "JPY", "0"]);
    ok(&dir, &["price", "add", "2026-03-01", "JPY", "0.0061", "EUR"]);
    refused(&dir, &["price", "add", "2026-03-02", "JPY", "0.000000001", "EUR"], "more than 8 places");
    ok(&dir, &["check"]);
}

/// An account typed with hidden characters, a backslash and a `;` was
/// refused (N13) with its name, and the name as it should be written,
/// printed as typed: a terminal's escape in it reached the terminal. Each
/// is now printed with its hidden characters `?`.
#[test]
fn an_account_misnamed_is_refused_without_its_hidden_characters() {
    let dir = books("misnamed-hidden", &[]);
    let said = refused(&dir, &["account", "add", "Expenses:\u{1b}[2J4EI;\u{39a}c\u{1}\\^"], "N13");
    assert!(!said.chars().any(|c| c.is_control() && c != '\n'), "{said:?}");
    assert!(said.contains("Expenses:?[2J4EI;\u{39a}c?\\^") && said.contains("Expenses:2J4EI\u{39a}c"), "{said}");
}

/// Text typed into a command came back raw in what abo said of it — a date
/// not read, an entry not there, a key not known, a file not found, a
/// commodity — so that an escape typed in reached the terminal. Whatever
/// abo prints for a person now shows each hidden character as `?`.
#[test]
fn nothing_typed_reaches_the_terminal_raw() {
    let dir = books("typed-raw", &[]);
    let esc = "\u{1b}[2J\u{7}\r\u{202e}x";
    for args in [
        vec!["post", "--date", esc, "--desc", "x", "Expenses:General=1.00", "Assets:Bank=-1.00"],
        vec!["revert", esc],
        vec!["config", "get", esc],
        vec!["corporate", "add", esc, "corporate/x"],
        vec!["reconcile", "Assets:Bank", "--commodity", esc],
        vec!["account", "add", &format!("Expenses:General:{esc}")],
    ] {
        let o = abo(&dir, &args);
        for said in [String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)] {
            assert!(!said.chars().any(|c| c.is_control() && c != '\n' && c != '\t') && !said.contains('\u{202e}'), "{args:?}: {said:?}");
        }
    }
}

/// Undo wrote over what git ignores: a file `a~`, which abo's .gitignore
/// names, put where the change taken back had a directory, or a file.
#[test]
fn undo_writes_over_nothing_ignored() {
    let dir = books("undo-ignored", &[]);
    ok(&dir, &["corporate", "mkdir", "corporate/keep"]);
    ok(&dir, &["corporate", "mkdir", "corporate/a~"]);
    ok(&dir, &["undo"]);
    std::fs::write(dir.join("corporate/a~"), "mine").unwrap();
    refused(&dir, &["undo"], "would write over");
    assert_eq!(read(&dir, "corporate/a~"), "mine");
    std::fs::remove_file(dir.join("corporate/a~")).unwrap();
    std::fs::write(dir.join("b~"), "b").unwrap();
    ok(&dir, &["corporate", "add", dir.join("b~").to_str().unwrap(), "corporate/k"]);
    ok(&dir, &["corporate", "rm", "corporate/k/b~"]);
    std::fs::write(dir.join("corporate/k/b~"), "MINE").unwrap();
    refused(&dir, &["undo"], "would write over");
    assert_eq!(read(&dir, "corporate/k/b~"), "MINE");
}

/// A rename by hand, `git mv`, staged: what abo said would take it out
/// named the new path alone, and left the old one's deletion staged.
#[test]
fn a_rename_by_hand_is_taken_out_as_said() {
    let dir = books("renamed-by-hand", &[]);
    std::fs::write(dir.join("x"), "x").unwrap();
    ok(&dir, &["corporate", "add", dir.join("x").to_str().unwrap(), "corporate/r"]);
    git(&dir, &["mv", "corporate/r/x", "corporate/r/y"]);
    let said = refused(&dir, &["corporate", "mkdir", "corporate/z"], "git restore --source=HEAD --staged --worktree --");
    let paths = said.split("git restore --source=HEAD --staged --worktree -- ").nth(1).unwrap().split(')').next().unwrap();
    assert_eq!(paths, "corporate/r/y corporate/r/x");
    git(&dir, &["restore", "--source=HEAD", "--staged", "--worktree", "--", "corporate/r/y", "corporate/r/x"]);
    ok(&dir, &["corporate", "mkdir", "corporate/z"]);
}

/// What only joins letters, as in a Persian name, printed as `?` once
/// every hidden character did; a git author's name may hold it.
#[test]
fn joiners_print_as_they_are() {
    let dir = books("joiners", &[]);
    let o = std::process::Command::new(env!("CARGO_BIN_EXE_abo")).args(["corporate", "mkdir", "corporate/z"]).current_dir(&dir).env("GIT_AUTHOR_NAME", "\u{639}\u{644}\u{6cc}\u{200c}\u{631}\u{636}\u{627}").output().unwrap();
    assert!(o.status.success(), "{}", err(&o));
    let log = String::from_utf8_lossy(&abo(&dir, &["log"]).stdout).into_owned();
    assert!(log.contains("\u{639}\u{644}\u{6cc}\u{200c}\u{631}\u{636}\u{627}"), "{log}");
}

/// A change that failed put back what it had taken out by writing its
/// bytes again: a mode lost, a link become a copy of what it named, a file
/// cut short where the disk was full; a remove that failed was passed over,
/// so a move became a copy. Each file now goes aside and comes back whole,
/// and a remove that fails fails the change.
#[cfg(unix)]
#[test]
fn a_change_that_fails_puts_back_each_file_as_it_was() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = books("fails-whole", &[]);
    std::fs::create_dir_all(dir.join("corporate/x")).unwrap();
    std::fs::write(dir.join("corporate/x/run.sh"), "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(dir.join("corporate/x/run.sh"), std::fs::Permissions::from_mode(0o755)).unwrap();
    git(&dir, &["add", "corporate"]);
    git(&dir, &["commit", "-q", "-m", "By hand"]);
    let hook = dir.join(".git/hooks/pre-commit");
    std::fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    let head = |d: &Path| String::from_utf8(std::process::Command::new("git").args(["rev-parse", "HEAD"]).current_dir(d).output().unwrap().stdout).unwrap();
    let before = head(&dir);
    assert!(!abo(&dir, &["corporate", "mv", "corporate/x/run.sh", "corporate/y/run.sh"]).status.success());
    assert_eq!(head(&dir), before);
    let status = String::from_utf8(std::process::Command::new("git").args(["status", "--porcelain", "--untracked-files=all"]).current_dir(&dir).output().unwrap().stdout).unwrap();
    assert_eq!(status, "", "{status}");
    std::fs::remove_file(&hook).unwrap();
    // Moved, a file keeps its mode.
    ok(&dir, &["corporate", "mv", "corporate/x/run.sh", "corporate/y/run.sh"]);
    let mode = String::from_utf8(std::process::Command::new("git").args(["ls-files", "-s", "corporate/y/run.sh"]).current_dir(&dir).output().unwrap().stdout).unwrap();
    assert!(mode.starts_with("100755"), "{mode}");
    // A remove that fails, its directory not writable, fails the move.
    std::fs::write(dir.join("f"), "f").unwrap();
    ok(&dir, &["corporate", "add", dir.join("f").to_str().unwrap(), "corporate/ro"]);
    std::fs::set_permissions(dir.join("corporate/ro"), std::fs::Permissions::from_mode(0o555)).unwrap();
    let before = head(&dir);
    let o = abo(&dir, &["corporate", "mv", "corporate/ro/f", "corporate/rw/f"]);
    std::fs::set_permissions(dir.join("corporate/ro"), std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(!o.status.success(), "{}", err(&o));
    assert_eq!(head(&dir), before);
    assert_eq!(read(&dir, "corporate/ro/f"), "f");
}

/// Undo looked for files not committed where it would write as git's
/// status.showUntrackedFiles said: set to no, it saw none, and wrote over one.
#[test]
fn undo_sees_files_not_committed_whatever_git_shows() {
    let dir = books("undo-untracked-no", &[]);
    std::fs::write(dir.join("x"), "orig").unwrap();
    ok(&dir, &["corporate", "add", dir.join("x").to_str().unwrap(), "corporate/d"]);
    ok(&dir, &["corporate", "rm", "corporate/d/x"]);
    git(&dir, &["config", "status.showUntrackedFiles", "no"]);
    std::fs::write(dir.join(".git/info/exclude"), "x\n").unwrap();
    std::fs::write(dir.join("corporate/d/x"), "precious").unwrap();
    refused(&dir, &["undo"], "would write over");
    assert_eq!(read(&dir, "corporate/d/x"), "precious");
}

/// An amount past what is computed with exactly (I-K3) was checked, and
/// then the conditions on the change computed with it all the same: the
/// cost of USD given out, at what it was held at, overflowed, and abo
/// panicked. Such a number is refused first, and alone.
#[test]
fn an_amount_too_large_is_refused_before_anything_computes_with_it() {
    let dir = books("too-large", &[]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["price", "add", "2025-01-01", "USD", "698.93", "EUR"]);
    ok(&dir, &["post", "--date", "2025-02-01", "--desc", "In", "--", "Assets:Bank  2447.85 USD @@ 1710875.80 EUR", "Equity:Opening  -1710875.80 EUR"]);
    let said = refused(&dir, &["post", "--date", "2025-02-02", "--desc", "Out", "--", "Assets:Bank  -12515059229885834964220672389 USD", "Expenses:General  12515059229885834964220672389 USD"], "I-K3");
    assert!(!said.contains("panicked"), "{said}");
}

/// With a pre-commit hook that refuses, `abo undo` reverted, then amended
/// its message, which ran the hook: refused, it left a bare revert, no line
/// of the log, and every undo after refused it as not abo's. Undo is now
/// one commit, called off whole if the hook refuses.
#[cfg(unix)]
#[test]
fn undo_refused_by_a_hook_leaves_nothing() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = books("undo-hook", &[]);
    ok(&dir, &["account", "add", "Expenses:Rent"]);
    let head = |d: &Path| String::from_utf8(std::process::Command::new("git").args(["rev-parse", "HEAD"]).current_dir(d).output().unwrap().stdout).unwrap();
    let before = head(&dir);
    let hook = dir.join(".git/hooks/pre-commit");
    std::fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(!abo(&dir, &["undo"]).status.success());
    assert_eq!(head(&dir), before);
    let status = String::from_utf8(std::process::Command::new("git").args(["status", "--porcelain"]).current_dir(&dir).output().unwrap().stdout).unwrap();
    assert_eq!(status, "");
    std::fs::remove_file(&hook).unwrap();
    ok(&dir, &["undo"]);
}

/// A merge that stopped on a conflict: abo said to take the change out
/// with `git checkout --`, which git refuses for a path not merged, or to
/// commit it alone, which git refuses in a merge. It now says git's own
/// two ways: finish the merge, or call it off.
#[test]
fn a_merge_under_way_is_settled_as_git_says() {
    let dir = books("merge-under-way", &[]);
    ok(&dir, &["company", "--name", "Main AG"]);
    // A line of its own, changed by hand: abo's commits are on one line.
    git(&dir, &["checkout", "-q", "-b", "side", "HEAD~1"]);
    std::fs::write(dir.join("abo.toml"), read(&dir, "abo.toml").replace("Test Ltd", "Side AG")).unwrap();
    by_hand(&dir, "Side");
    git(&dir, &["checkout", "-q", "-"]);
    let o = std::process::Command::new("git").args(["merge", "-q", "side"]).current_dir(&dir).output().unwrap();
    assert!(!o.status.success());
    let said = refused(&dir, &["check"], "git merge --abort");
    assert!(!said.contains("git checkout --"), "{said}");
    git(&dir, &["merge", "--abort"]);
    ok(&dir, &["check"]);
}

/// `abo partner edit` with its answers piped: a blank first line of the
/// address, which keeps it on a terminal, where it is on the line, took it
/// out. It now keeps it, as a blank answer keeps a name.
#[test]
fn a_blank_piped_address_keeps_it() {
    use std::io::Write as _;
    let dir = books("piped-address", &[]);
    ok(&dir, &["partner", "add", "acme", "--name", "Acme AG", "--address", "Street 1", "--address", "8000 Zurich"]);
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_abo")).args(["partner", "edit", "acme"]).current_dir(&dir).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(b"\n\n\n").unwrap();
    assert!(child.wait_with_output().unwrap().status.success());
    let partners = read(&dir, "partners.toml");
    assert!(partners.contains("Street 1") && partners.contains("8000 Zurich"), "{partners}");
}

/// Files moved aside for a change, round six: a file rewritten lost its
/// mode; `.abo` not writable, or on another file system, failed every
/// change, and a rollback then took out files never moved aside; files an
/// abo killed half way left aside stayed for good.
#[cfg(unix)]
#[test]
fn a_change_keeps_modes_and_needs_no_writable_abo() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = books("aside-six", &[]);
    std::fs::set_permissions(dir.join("abo.toml"), std::fs::Permissions::from_mode(0o755)).unwrap();
    git(&dir, &["commit", "-q", "-am", "By hand"]);
    std::fs::create_dir_all(dir.join(".abo/aside")).unwrap();
    std::fs::write(dir.join(".abo/aside/0"), "left by an abo killed").unwrap();
    ok(&dir, &["company", "--name", "Other LLC"]);
    assert!(std::fs::metadata(dir.join("abo.toml")).unwrap().permissions().mode() & 0o111 != 0);
    assert!(!dir.join(".abo/aside").exists());
    std::fs::set_permissions(dir.join(".abo"), std::fs::Permissions::from_mode(0o555)).unwrap();
    let o = abo(&dir, &["account", "add", "Expenses:Rent"]);
    std::fs::set_permissions(dir.join(".abo"), std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(o.status.success(), "{}", err(&o));
    let status = String::from_utf8(std::process::Command::new("git").args(["status", "--porcelain", "--ignored"]).current_dir(&dir).output().unwrap().stdout).unwrap();
    assert!(status.lines().all(|l| l.starts_with("!! .abo/")), "{status}");
}

/// Books already holding a number too large (I-K3), edited in by hand: a
/// partner added was refused for it, as if the partner were too large.
/// The books' own problem is said as theirs.
#[test]
fn a_problem_the_books_hold_is_said_as_theirs() {
    let dir = books("held-too-large", &[]);
    ok(&dir, &["post", "--date", "2026-01-05", "--desc", "Pens", "--", "Expenses:General  12.50 EUR", "Assets:Bank  -12.50 EUR"]);
    let year = read(&dir, "journal/2026.journal").replace("12.50", "2000000000000.00");
    std::fs::write(dir.join("journal/2026.journal"), year).unwrap();
    git(&dir, &["commit", "-q", "-am", "By hand"]);
    from_before(&dir);
    refused(&dir, &["partner", "add", "acme", "--name", "Acme"], "that this change does not mend");
}

/// Undo where git cannot write: in a directory not writable it committed a
/// file taken out that stayed on disk, or failed half way and left what it
/// had done. It now refuses first; and a revert that fails is taken back.
#[cfg(unix)]
#[test]
fn undo_refuses_where_it_cannot_write() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = books("undo-readonly", &[]);
    let f = dir.parent().unwrap().join("undo-readonly-f");
    std::fs::write(&f, "f").unwrap();
    ok(&dir, &["corporate", "add", f.to_str().unwrap(), "corporate/f"]);
    ok(&dir, &["corporate", "mv", "corporate/f/undo-readonly-f", "corporate/d/f"]);
    std::fs::set_permissions(dir.join("corporate/d"), std::fs::Permissions::from_mode(0o575)).unwrap();
    let said = refused(&dir, &["undo"], "is not writable");
    std::fs::set_permissions(dir.join("corporate/d"), std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(said.contains("corporate/d"), "{said}");
    let status = String::from_utf8(std::process::Command::new("git").args(["status", "--porcelain", "--untracked-files=all"]).current_dir(&dir).output().unwrap().stdout).unwrap();
    assert_eq!(status, "");
    ok(&dir, &["undo"]);
    assert!(!dir.join("corporate/d/f").exists());
}

/// A change staged by hand, `git mv` say, was shown as nothing: the diff
/// abo showed was the work tree's against what was staged.
#[test]
fn a_staged_change_is_shown() {
    let dir = books("staged-shown", &[]);
    std::fs::write(dir.join("journal/accounts.journal"), read(&dir, "journal/accounts.journal") + "account Expenses:Staged\n").unwrap();
    git(&dir, &["add", "journal/accounts.journal"]);
    let said = refused(&dir, &["account", "add", "Expenses:Rent"], "a change abo did not make");
    assert!(said.contains("+account Expenses:Staged"), "{said}");
}

/// A `.keep` not committed where `mkdir` or `mv` would write one was dropped
/// from the change: `mkdir` then committed with no path, which git reads
/// as every path, what it ignores too; `mv` of an empty directory lost it.
#[test]
fn a_keep_not_committed_is_refused_where_a_command_writes_one() {
    let dir = books("keep-asked", &[]);
    std::fs::create_dir_all(dir.join("corporate/x")).unwrap();
    std::fs::write(dir.join("corporate/x/.keep"), "").unwrap();
    std::fs::write(dir.join("secret.env"), "k").unwrap();
    let n = log_len(&dir);
    refused(&dir, &["corporate", "mkdir", "corporate/x"], "git add --force -- corporate/x/.keep");
    assert_eq!(log_len(&dir), n);
    ok(&dir, &["corporate", "mkdir", "corporate/a"]);
    std::fs::create_dir_all(dir.join("corporate/b")).unwrap();
    std::fs::write(dir.join("corporate/b/.keep"), "").unwrap();
    refused(&dir, &["corporate", "mv", "corporate/a", "corporate/b"], "not committed");
    assert!(dir.join("corporate/a/.keep").exists());
}

/// A directory named `.Keep`, committed by hand, was refused as if it were
/// the file that keeps its directory.
#[test]
fn a_directory_named_keep_is_taken_out() {
    let dir = books("keep-dir", &[]);
    std::fs::create_dir_all(dir.join("corporate/d/.Keep")).unwrap();
    std::fs::write(dir.join("corporate/d/.Keep/f"), "f").unwrap();
    std::fs::write(dir.join("corporate/d/g"), "g").unwrap();
    git(&dir, &["add", "corporate"]);
    git(&dir, &["commit", "-qm", "by hand"]);
    ok(&dir, &["corporate", "rm", "corporate/d/.Keep"]);
    assert!(!dir.join("corporate/d/.Keep").exists());
    assert!(dir.join("corporate/d/g").exists());
}

/// A path holding a hidden character was advised as `?`, which no shell
/// finds; and `check --json` printed two documents.
#[test]
fn advice_names_a_hidden_character_by_its_number() {
    let dir = books("advice-hidden", &[]);
    std::fs::create_dir_all(dir.join("corporate/d\u{202e}x")).unwrap();
    std::fs::write(dir.join("corporate/d\u{202e}x/f"), "f").unwrap();
    git(&dir, &["add", "corporate"]);
    git(&dir, &["commit", "-qm", "by hand"]);
    std::fs::write(dir.join("corporate/d\u{202e}x/f"), "g").unwrap();
    let said = refused(&dir, &["account", "add", "Expenses:Rent"], "a change abo did not make");
    assert!(said.contains("$'corporate/d\\u202ex/f'"), "{said}");
    let o = abo(&dir, &["check", "--json"]);
    assert!(!o.status.success());
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(serde_json::from_str::<serde_json::Value>(&out).is_ok(), "{out}");
}

/// An abo killed half way through a change left what it had written — an
/// untracked partners.toml the books then read, a journal emptied, a revert
/// staged whose `git revert --continue` gave an id twice — and called it a
/// change abo did not make. The next abo takes it back.
#[test]
fn a_change_stopped_half_way_is_taken_back() {
    let head = |dir: &Path| String::from_utf8(std::process::Command::new("git").args(["rev-parse", "HEAD"]).current_dir(dir).output().unwrap().stdout).unwrap().trim().to_string();
    let status = |dir: &Path| String::from_utf8(std::process::Command::new("git").args(["status", "--porcelain", "--untracked-files=all"]).current_dir(dir).output().unwrap().stdout).unwrap();
    let dir = books("stopped", &[]);
    ok(&dir, &["post", "--date", "2026-01-05", "--desc", "Pens", "--", "Expenses:General  12.50 EUR", "Assets:Bank  -12.50 EUR"]);
    let year = read(&dir, "journal/2026.journal");
    // Killed once all was aside and partners.toml written.
    std::fs::create_dir_all(dir.join(".abo/aside")).unwrap();
    std::fs::rename(dir.join("journal/2026.journal"), dir.join(".abo/aside/0")).unwrap();
    std::fs::write(dir.join("journal/2026.journal"), "").unwrap();
    std::fs::write(dir.join("partners.toml"), "[acme]\nname = \"Acme\"\n").unwrap();
    std::fs::write(dir.join(".git/abo-changing"), format!("put\0{}\0journal/2026.journal\0partners.toml", head(&dir))).unwrap();
    let o = abo(&dir, &["check"]);
    assert!(o.status.success(), "{}", err(&o));
    assert!(err(&o).contains("stopped half way"), "{}", err(&o));
    assert_eq!(read(&dir, "journal/2026.journal"), year);
    assert_eq!(status(&dir), "");
    assert!(!dir.join(".git/abo-changing").exists());
    // Killed while moving aside: what was moved goes back, nothing else.
    std::fs::create_dir_all(dir.join(".abo/aside")).unwrap();
    std::fs::rename(dir.join("journal/2026.journal"), dir.join(".abo/aside/0")).unwrap();
    std::fs::write(dir.join(".git/abo-changing"), format!("aside\0{}\0journal/2026.journal\0journal/main.journal", head(&dir))).unwrap();
    ok(&dir, &["check"]);
    assert_eq!(read(&dir, "journal/2026.journal"), year);
    assert_eq!(status(&dir), "");
    // An undo killed in its revert: called off, no id given twice.
    git(&dir, &["revert", "--no-commit", "HEAD"]);
    std::fs::write(dir.join(".git/abo-changing"), format!("undo\0{}\0journal/2026.journal\0journal/main.journal", head(&dir))).unwrap();
    let said = ok(&dir, &["post", "--date", "2026-01-06", "--desc", "Paper", "--", "Expenses:General  5.00 EUR", "Assets:Bank  -5.00 EUR"]);
    assert!(said.contains("entry 2"), "{said}");
    assert!(!dir.join(".git/REVERT_HEAD").exists());
}

/// A comment where no rule for comments looked, an indented line in a
/// journal abo does not write: `abo tidy` took the file out, comment and
/// all. Now a journal abo does not write is left, with all it says, to be
/// taken out by hand.
#[test]
fn tidy_drops_no_comment_wherever_it_stands() {
    let dir = books("any-comment", &[]);
    std::fs::write(dir.join("journal/notes.journal"), "    old ; keep this\n").unwrap();
    git(&dir, &["add", "journal/notes.journal"]);
    git(&dir, &["commit", "-qm", "notes"]);
    refused(&dir, &["tidy"], "abo writes no such file");
    assert!(dir.join("journal/notes.journal").exists());
}

/// A link anywhere in the books, symbolic or hard, committed or not: every
/// command is refused, reading ones too, until it is gone (MODEL.md §10).
#[cfg(unix)]
#[test]
fn a_link_in_the_books_holds_every_command_up() {
    let dir = books("any-link", &[]);
    std::fs::hard_link(dir.join("abo.toml"), dir.join("copy.toml")).unwrap();
    refused(&dir, &["check"], "has another name, a hard link");
    std::fs::remove_file(dir.join("copy.toml")).unwrap();
    std::fs::create_dir_all(dir.join("notes")).unwrap();
    std::os::unix::fs::symlink("/etc", dir.join("notes/etc")).unwrap();
    refused(&dir, &["account", "add", "Expenses:Travel"], "notes/etc is a symbolic link");
    std::fs::remove_file(dir.join("notes/etc")).unwrap();
    ok(&dir, &["check"]);
}

/// A `.keep` committed by hand as a symbolic link: `mv` advised an `rm`
/// that `rm` refused; every command is refused until it goes, by hand.
/// A git repository committed by hand under corporate/ was not seen:
/// `mv` left it behind; it is refused by name.
#[cfg(unix)]
#[test]
fn links_and_repositories_committed_by_hand() {
    let dir = books("link-keep", &[]);
    std::fs::create_dir_all(dir.join("corporate/c")).unwrap();
    std::os::unix::fs::symlink("/etc/passwd", dir.join("corporate/c/.keep")).unwrap();
    std::fs::write(dir.join("corporate/c/f"), "f").unwrap();
    git(&dir, &["add", "-A", "corporate"]);
    git(&dir, &["commit", "-qm", "by hand"]);
    refused(&dir, &["corporate", "rm", "--", "corporate/c/.keep"], "corporate/c/.keep is a symbolic link");
    git(&dir, &["rm", "-q", "corporate/c/.keep"]);
    git(&dir, &["commit", "-qm", "by hand"]);
    ok(&dir, &["corporate", "mkdir", "corporate/sub"]);
    git(&dir.join("corporate/sub"), &["init", "-q", "inner"]);
    git(&dir.join("corporate/sub/inner"), &["-c", "user.name=t", "-c", "user.email=t@x.invalid", "commit", "-q", "--allow-empty", "-m", "x"]);
    git(&dir, &["add", "corporate/sub/inner"]);
    git(&dir, &["commit", "-qm", "by hand"]);
    refused(&dir, &["corporate", "mv", "corporate/sub", "corporate/s2"], "git repository of its own");
    refused(&dir, &["corporate", "rm", "corporate/sub"], "git repository of its own");
}

/// abo-web reads the books before it takes the lock: a change stopped half
/// way was read as the books, and committed with the next change. Opened
/// while no abo holds them, the books are taken back first.
#[test]
fn the_books_are_taken_back_before_they_are_read() {
    let dir = books("read-back", &[]);
    ok(&dir, &["post", "--date", "2026-01-05", "--desc", "Pens", "--", "Expenses:General  12.50 EUR", "Assets:Bank  -12.50 EUR"]);
    let year = read(&dir, "journal/2026.journal");
    let head = String::from_utf8(Command::new("git").args(["rev-parse", "HEAD"]).current_dir(&dir).output().unwrap().stdout).unwrap();
    std::fs::create_dir_all(dir.join(".abo/aside")).unwrap();
    std::fs::rename(dir.join("journal/2026.journal"), dir.join(".abo/aside/0")).unwrap();
    std::fs::write(dir.join("journal/2026.journal"), year.replace("Pens", "Paper")).unwrap();
    std::fs::write(dir.join(".git/abo-changing"), format!("put\0{}\0journal/2026.journal", head.trim())).unwrap();
    let s = abo::store::Store::open(&dir).unwrap();
    assert!(s.problems.is_empty(), "{:?}", s.problems);
    assert_eq!(read(&dir, "journal/2026.journal"), year);
}

/// A change taken back took out every empty directory above what it wrote,
/// those there before it too; and a number too large was said once for
/// each place it is in.
#[cfg(unix)]
#[test]
fn taking_a_change_back_keeps_what_was_there() {
    let dir = books("keeps-empty", &[]);
    std::fs::create_dir_all(dir.join("corporate/a")).unwrap();
    std::fs::write(dir.join(".git/hooks/pre-commit"), "#!/bin/sh\nexit 1\n").unwrap();
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(dir.join(".git/hooks/pre-commit"), std::fs::Permissions::from_mode(0o755)).unwrap();
    refused(&dir, &["corporate", "mkdir", "corporate/a/b"], "hook");
    assert!(dir.join("corporate/a").is_dir());
    assert!(!dir.join("corporate/a/b").exists());
    std::fs::remove_file(dir.join(".git/hooks/pre-commit")).unwrap();
    for d in ["2026-01-05", "2026-01-06"] {
        ok(&dir, &["post", "--date", d, "--desc", "Pens", "--", "Expenses:General  12.50 EUR", "Assets:Bank  -12.50 EUR"]);
    }
    std::fs::write(dir.join("journal/2026.journal"), read(&dir, "journal/2026.journal").replace("12.50", "2000000000000.00")).unwrap();
    git(&dir, &["commit", "-qam", "By hand"]);
    let o = abo(&dir, &["check"]);
    let said = String::from_utf8_lossy(&o.stdout);
    assert_eq!(said.matches("2000000000000.00 is too large").count() - said.matches("-2000000000000.00 is too large").count(), 1, "{said}");
}

/// A directory's `.keep` in two capitals, holding different things, was
/// moved as one, the other's content dropped; and neither could be taken
/// out alone to settle it.
#[test]
fn keeps_that_differ_are_not_moved_as_one() {
    let dir = books("keeps-differ", &[]);
    std::fs::create_dir_all(dir.join("corporate/d")).unwrap();
    std::fs::write(dir.join("corporate/d/.keep"), "").unwrap();
    std::fs::write(dir.join("corporate/d/.KEEP"), "board note").unwrap();
    git(&dir, &["add", "-A", "corporate"]);
    git(&dir, &["commit", "-qm", "by hand"]);
    refused(&dir, &["corporate", "mv", "corporate/d", "corporate/e"], "hold different things");
    assert_eq!(read(&dir, "corporate/d/.KEEP"), "board note");
    ok(&dir, &["corporate", "rm", "corporate/d/.KEEP"]);
    refused(&dir, &["corporate", "rm", "corporate/d/.keep"], "goes only with it");
    ok(&dir, &["corporate", "mv", "corporate/d", "corporate/e"]);
    assert!(dir.join("corporate/e/.keep").exists());
}

/// Undo opened the books again while its own change was recorded, which
/// took the undo back; and an undo taken back left each file it touched
/// with git's mode, not its own.
#[cfg(unix)]
#[test]
fn undo_keeps_itself_and_each_mode() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = books("undo-itself", &[]);
    ok(&dir, &["post", "--date", "2026-01-05", "--desc", "Pens", "--", "Expenses:General  12.50 EUR", "Assets:Bank  -12.50 EUR"]);
    let mut s = abo::store::Store::open(&dir).unwrap();
    s.undo().unwrap();
    assert!(read(&dir, "journal/2026.journal").is_empty() || !read(&dir, "journal/2026.journal").contains("Pens"));
    ok(&dir, &["post", "--date", "2026-01-06", "--desc", "Ink", "--", "Expenses:General  5.00 EUR", "Assets:Bank  -5.00 EUR"]);
    let year = dir.join("journal/2026.journal");
    std::fs::set_permissions(&year, std::fs::Permissions::from_mode(0o600)).unwrap();
    std::fs::write(dir.join(".git/hooks/pre-commit"), "#!/bin/sh\nexit 1\n").unwrap();
    std::fs::set_permissions(dir.join(".git/hooks/pre-commit"), std::fs::Permissions::from_mode(0o755)).unwrap();
    refused(&dir, &["undo"], "hook");
    assert_eq!(std::fs::metadata(&year).unwrap().permissions().mode() & 0o777, 0o600);
}

/// An account moved whose balance is in its account in a commodity: the old
/// one stays declared above it, as that stays where entries name it (I-A3),
/// and the payable the configuration names moves with it.
#[test]
fn an_account_in_a_commodity_keeps_the_one_above_it() {
    let dir = books("move-payable", &["--vat", "none"]);
    ok(&dir, &["bill", "--date", "2026-03-01", "--desc", "Pens", "Expenses:General=5.00", "Assets:Bank"]);
    ok(&dir, &["account", "move", "Liabilities:Payable", "Liabilities:Trade"]);
    let accounts = read(&dir, "journal/accounts.journal");
    assert!(accounts.contains("account Liabilities:Payable  ; moved: Liabilities:Trade\n") && accounts.contains("account Liabilities:Trade:EUR\n"), "{accounts}");
    assert!(read(&dir, "abo.toml").contains("payable = \"Liabilities:Trade\""));
    ok(&dir, &["check"]);
}

/// A move carries the balance on its day: one dated before a posting to the
/// account is refused, so the old account is never below nought for it.
#[test]
fn a_move_is_not_dated_before_what_it_carries() {
    let dir = books("move-backdated", &["--vat", "none"]);
    ok(&dir, &["post", "--date", "2026-01-10", "--desc", "In", "Assets:Bank=1000.00", "Equity:Opening"]);
    ok(&dir, &["post", "--date", "2026-03-05", "--desc", "More", "Assets:Bank=500.00", "Equity:Opening"]);
    refused(&dir, &["account", "move", "--date", "2026-02-01", "Assets:Bank", "Assets:Main"], "2026-03-05");
    ok(&dir, &["account", "move", "--date", "2026-03-05", "Assets:Bank", "Assets:Main"]);
}

/// An agreement added by mistake with its signed copy is removed, its copy
/// with it, and no directory left behind; undo puts both back (G-T2).
#[test]
fn an_agreement_goes_with_its_signed_copies() {
    let dir = books("remove-agreement", &["--vat", "none"]);
    ok(&dir, &["partner", "add", "acme", "--name", "Acme"]);
    let scan = dir.parent().unwrap().join("signed.pdf");
    std::fs::write(&scan, b"%PDF-1.4\nsigned\n%%EOF\n").unwrap();
    ok(&dir, &["agreement", "add", "p1", "--partner", "acme", "--from", "2026-01-01", "--scan", &scan.to_string_lossy()]);
    ok(&dir, &["partner", "add", "kim", "--name", "Kim"]);
    ok(&dir, &["agreement", "remove", "p1"]);
    assert!(!dir.join("contracts").exists(), "contracts/ left behind");
    ok(&dir, &["check"]);
    ok(&dir, &["undo"]);
    assert!(read(&dir, "contracts/index").contains(" p1/1\n"));
}

/// A reversal of an entry made before a move puts its amount back on the
/// old name; moved again to where it went, it carries that there too.
#[test]
fn what_a_moved_account_holds_again_follows_it() {
    let dir = books("move-again", &["--vat", "none"]);
    ok(&dir, &["account", "add", "Expenses:X"]);
    let first = entry(&dir, &["post", "--date", "2026-03-01", "--desc", "A", "Expenses:X=10.00", "Assets:Bank"]);
    ok(&dir, &["account", "move", "--date", "2026-04-01", "Expenses:X", "Expenses:Y"]);
    ok(&dir, &["revert", &first, "--date", "2026-04-02"]);
    refused(&dir, &["account", "move", "Expenses:X", "Expenses:Z"], "goes there too");
    ok(&dir, &["account", "move", "Expenses:X", "Expenses:Y"]);
    refused(&dir, &["account", "move", "Expenses:X", "Expenses:Y"], "already");
    ok(&dir, &["check"]);
}

// ---- found by the eleventh swarm, of careless users, 2026-11-27 ----

/// An account whose last part was in capitals, `Assets:Bank:ZKB`, was
/// taken for an account in a commodity ZKB, which none is: it could not be
/// moved alone. A bill owed on `Liabilities:Payable:CHF`, CHF undeclared,
/// was booked there in EUR, and CHF could then not be declared.
#[test]
fn a_name_in_capitals_is_no_commodity_until_declared() {
    let dir = books("capitals", &[]);
    ok(&dir, &["account", "add", "Assets:Bank:ZKB"]);
    ok(&dir, &["account", "move", "Assets:Bank:ZKB", "Assets:ZKB"]);
    refused(&dir, &["bill", "--date", "2027-02-27", "--desc", "Migros", "Expenses:General 39", "Liabilities:Payable:CHF"], "Liabilities:Payable in place of Liabilities:Payable:CHF");
    ok(&dir, &["commodity", "add", "CHF", "2"]);
}

/// N13 offered `Expenses:-foo`, `Expenses:Office:` and the like as the way
/// to write them, each refused again; a name typed on a Mac, `Bu` and a
/// mark, as `BuRo`.
#[test]
fn n13_offers_a_name_it_takes() {
    let dir = books("n13-offer", &[]);
    for (typed, offered) in [("Expenses:-foo", "Expenses:Foo"), ("Expenses:Office:", "Expenses:Office"), ("Expenses::Rent", "Expenses:Rent"), ("Expenses:Bu\u{308}ro", "Expenses:Büro")] {
        let said = refused(&dir, &["account", "add", typed], "N13");
        assert!(said.contains(&format!("dashes: {offered}")), "{said}");
        ok(&dir, &["account", "add", offered]);
    }
}

/// check advised declaring `account expenses:general` by hand, which a
/// name so written breaks again; and `abo account add Assets:Bank` where
/// accounts were under it, which account add refuses.
#[test]
fn check_advises_nothing_that_is_refused() {
    let dir = books("advice-taken", &[]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "K", "Assets:Bank 10000", "Equity:Opening"]);
    std::fs::write(dir.join("journal/2027.journal"), read(&dir, "journal/2027.journal") + "\n2027-02-28 Gipfeli\n    expenses:general  4.50 EUR\n    Assets:Bank\n").unwrap();
    git(&dir, &["commit", "-qam", "hand"]);
    let o = abo(&dir, &["check"]);
    let said = String::from_utf8_lossy(&o.stdout).into_owned();
    assert!(!said.contains("account expenses:general") && said.contains("expenses:general as Expenses:General"), "{said}");
    let dir = books("advice-sub", &[]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "K", "Assets:Bank 10000", "Equity:Opening"]);
    std::fs::write(dir.join("journal/accounts.journal"), read(&dir, "journal/accounts.journal").replace("account Assets:Bank\n", "account Assets:Bank:Raiffeisen\n")).unwrap();
    git(&dir, &["commit", "-qam", "hand"]);
    let o = abo(&dir, &["check"]);
    assert!(!String::from_utf8_lossy(&o.stdout).contains("abo account add Assets:Bank`"), "{}", String::from_utf8_lossy(&o.stdout));
}

/// tidy took in an entry typed by hand that no operation would book: to an
/// account moved, in a period closed, after today.
#[test]
fn tidy_takes_in_only_what_abo_would_book() {
    let dir = books("tidy-books", &[]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "K", "Assets:Bank 10000", "Equity:Opening"]);
    ok(&dir, &["account", "move", "Assets:Bank", "Assets:ZKB", "--date", "2027-02-20"]);
    let j = read(&dir, "journal/2027.journal");
    std::fs::write(dir.join("journal/2027.journal"), j.clone() + "\n2027-02-28 Kaffee\n    Expenses:General  12.00 EUR\n    Assets:Bank\n").unwrap();
    git(&dir, &["commit", "-qam", "hand"]);
    refused(&dir, &["tidy"], "N15");
    std::fs::write(dir.join("journal/2027.journal"), j + "\n2027-12-24 Later\n    Expenses:General  12.00 EUR\n    Assets:ZKB\n").unwrap();
    git(&dir, &["commit", "-qam", "hand"]);
    refused(&dir, &["tidy"], "N1");
}

/// tidy took out a journal included by hand, its entries with it, and said
/// it had rewritten it.
#[test]
fn tidy_takes_out_no_journal_it_did_not_write() {
    let dir = books("tidy-extra", &[]);
    std::fs::write(dir.join("journal/extra.journal"), "2027-02-02 Tea\n    Expenses:General  3.00 EUR\n    Assets:Cash  -3.00 EUR\n").unwrap();
    std::fs::write(dir.join("journal/main.journal"), read(&dir, "journal/main.journal") + "include extra.journal\n").unwrap();
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-qm", "hand"]);
    refused(&dir, &["tidy"], "abo writes no such file");
    assert!(dir.join("journal/extra.journal").exists());
}

/// A comment hledger reads, after an amount, on a line of its own in an
/// entry, after a commodity, made the books unreadable, every report with
/// them; a comment in abo.toml or partners.toml tidy dropped unsaid. Now a
/// journal's are kept (MODEL.md §2.11), and a TOML file's said.
#[test]
fn a_comment_anywhere_is_kept_or_said() {
    let dir = books("comment-read", &[]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Pens", "Expenses:General 12.50", "Assets:Bank"]);
    let (j, a) = (read(&dir, "journal/2027.journal"), read(&dir, "journal/accounts.journal"));
    // A person's notes: on a line of their own between entries, and on an
    // entry typed by hand; inside an entry abo wrote, every line is abo's.
    std::fs::write(dir.join("journal/2027.journal"), format!("; from the shop\n{j}\n2027-01-06 Tea\n    Expenses:General  1.00 EUR  ; blue ones\n    Assets:Bank\n")).unwrap();
    std::fs::write(dir.join("journal/accounts.journal"), a.replace("commodity 1000.00 EUR", "commodity 1000.00 EUR  ; euro")).unwrap();
    std::fs::write(dir.join("abo.toml"), format!("# ask the accountant\n{}", read(&dir, "abo.toml"))).unwrap();
    git(&dir, &["commit", "-qam", "notes"]);
    ok(&dir, &["balance"]);
    ok(&dir, &["log"]);
    let said = refused(&dir, &["tidy"], "would drop what these lines say");
    assert!(said.contains("ask the accountant"), "{said}");
    for c in ["blue ones", "from the shop", "; euro"] {
        assert!(!said.contains(c), "{c}: {said}");
    }
    std::fs::write(dir.join("abo.toml"), read(&dir, "abo.toml").replace("# ask the accountant\n", "")).unwrap();
    git(&dir, &["commit", "-qam", "no note"]);
    ok(&dir, &["tidy"]);
    let (j, a) = (read(&dir, "journal/2027.journal"), read(&dir, "journal/accounts.journal"));
    assert!(j.contains("1.00 EUR  ; blue ones\n") && j.contains("; from the shop\n2027-01-05 Pens\n"), "{j}");
    assert!(a.contains("commodity 1000.00 EUR  ; euro\n"), "{a}");
    ok(&dir, &["check"]);
}

/// abo.toml with CRLF line ends: check said no problems, and the next
/// booking rewrote it in its own commit.
#[test]
fn crlf_in_abo_toml_is_not_as_abo_writes_it() {
    let dir = books("crlf-toml", &[]);
    std::fs::write(dir.join("abo.toml"), read(&dir, "abo.toml").replace('\n', "\r\n")).unwrap();
    git(&dir, &["commit", "-qam", "crlf"]);
    refused(&dir, &["post", "--date", "2027-01-05", "--desc", "X", "Expenses:General 1", "Assets:Bank"], "tidy");
}

/// `abo credit 0002` credited entry 2, invoice 2026-0001, for good.
#[test]
fn a_number_begun_by_0_is_no_entry() {
    let dir = books("zero-id", &[]);
    ok(&dir, &["invoice", "--to", "C", "--item", "1|100|A", "--date", "2027-02-10"]);
    ok(&dir, &["invoice", "--to", "C", "--item", "1|200|B", "--date", "2027-02-20"]);
    refused(&dir, &["credit", "0002"], "as 2027-0002");
}

/// An invoice's .json changed by hand, committed: tidy booked the invoice
/// at what its PDF never said.
#[test]
fn tidy_books_no_invoice_changed_by_hand() {
    let dir = books("json-edit", &[]);
    ok(&dir, &["invoice", "--to", "C", "--item", "1|100|Work", "--date", "2027-03-01"]);
    let p = "invoices/2027/2027-0001.json";
    std::fs::write(dir.join(p), read(&dir, p).replace("\"100\"", "\"200\"")).unwrap();
    git(&dir, &["commit", "-qam", "fix"]);
    refused(&dir, &["tidy"], "what invoice 2027-0001 says, which abo's last commit holds, was changed by hand");
    let j = read(&dir, "journal/2027.journal");
    assert!(j.contains("100.00 EUR") && !j.contains("200.00 EUR"), "{j}");
}

/// A commit made by hand with abo's message, `git commit -C HEAD`: the log
/// listed the booking twice, and undo took back the hand commit as abo's.
#[test]
fn a_commit_made_again_with_abos_message_is_not_abos() {
    let dir = books("remade", &[]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Pens", "Expenses:General 12.50", "Assets:Bank"]);
    std::fs::write(dir.join("abo.toml"), read(&dir, "abo.toml").replace("address = \"\"", "address = \"Main St 1\"")).unwrap();
    let o = Command::new("git").args(["commit", "-qa", "-C", "HEAD"]).current_dir(&dir).env("GIT_COMMITTER_DATE", "2030-01-01T00:00:00Z").output().unwrap();
    assert!(o.status.success(), "{}", err(&o));
    assert_eq!(ok(&dir, &["log"]).matches("Book Pens").count(), 1);
    refused(&dir, &["undo"], "is not a change abo made");
}

/// A journal git does not track was read, and tidy committed it as abo's,
/// so that the log no longer made the books again.
#[test]
fn a_journal_not_committed_holds_tidy_up() {
    let dir = books("loose-journal", &[]);
    std::fs::write(dir.join("journal/2027.journal"), "2027-01-05 Draft\n    Expenses:General  9.00 EUR\n    Assets:Bank\n").unwrap();
    refused(&dir, &["tidy"], "holds a change abo did not make");
}

/// Books copied without their .git into another repository were committed
/// there in part, and undo took out what that never held.
#[test]
fn books_without_their_own_git_are_refused() {
    let dir = books("no-git", &[]);
    std::fs::remove_dir_all(dir.join(".git")).unwrap();
    git(&dir.parent().unwrap().to_path_buf(), &["init", "-q"]);
    refused(&dir, &["check"], "no .git of their own");
}

/// A signed copy whose line was taken out of contracts/index: forgotten,
/// with check saying no problems. Since round 10, the index's line taken
/// out is a protected difference, which `abo restore` puts back (MODEL §8).
#[test]
fn a_document_no_index_line_names_is_a_problem() {
    let dir = books("orphan-doc", &[]);
    std::fs::write(dir.join("../s.pdf"), "%PDF-1.4 x\n%%EOF\n").unwrap();
    ok(&dir, &["partner", "add", "acme", "--name", "Acme AG"]);
    ok(&dir, &["agreement", "add", "s1", "--partner", "acme", "--from", "2027-01-01", "--scan", dir.join("../s.pdf").to_str().unwrap()]);
    std::fs::write(dir.join("contracts/index"), "").unwrap();
    git(&dir, &["commit", "-qam", "idx"]);
    let said = checked(&dir);
    assert!(said.contains("contracts/index: the line of contracts/") && said.contains("`abo restore`"), "{said}");
    ok(&dir, &["restore"]);
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// A preview to `p.png` was a PNG, abo saying it wrote a PDF.
#[test]
fn a_preview_is_a_pdf_whatever_its_name() {
    let dir = books("png-preview", &[]);
    let out = dir.join("../p.png");
    ok(&dir, &["invoice", "--to", "C", "--item", "1|100|x", "--preview", out.to_str().unwrap()]);
    assert!(std::fs::read(&out).unwrap().starts_with(b"%PDF"));
}

/// An invoice to a partner with another address given lost the partner's
/// tax number, and with it the VAT the customer's country decides.
#[test]
fn an_address_given_keeps_the_partners_tax_number() {
    let dir = books("partner-tax", &[]);
    ok(&dir, &["company", "--tax-id", "DE123456789"]);
    ok(&dir, &["partner", "add", "fr", "--name", "Client FR", "--tax-id", "FR12345678901"]);
    let p = "invoices/2027/2027-0001.json";
    ok(&dir, &["invoice", "--partner", "fr", "--to", "Client FR SARL", "--to", "1 rue X", "--item", "1|100|x", "--vat-reason", "Reverse charge"]);
    assert!(read(&dir, p).contains("FR12345678901"), "{}", read(&dir, p));
}

/// Corporate: a file renamed by hand and changed, staged: undo's advice put
/// back the old name and lost the change. A file copied into corporate/ by
/// hand, given to add: the advice was to take it out, the file given.
/// `q.pdf/` of a committed file: called not committed. `COM¹.pdf` taken.
#[test]
fn corporate_advice_keeps_what_was_written() {
    let dir = books("corp-advice", &[]);
    std::fs::write(dir.join("../Statuten.pdf"), "v1\n").unwrap();
    let src = dir.join("../Statuten.pdf").display().to_string();
    ok(&dir, &["corporate", "mkdir", "corporate/A"]);
    ok(&dir, &["corporate", "add", &src, "corporate/A"]);
    git(&dir, &["mv", "corporate/A/Statuten.pdf", "corporate/A/Statuten 2024.pdf"]);
    std::fs::write(dir.join("corporate/A/Statuten 2024.pdf"), "v1\nsigned\n").unwrap();
    let said = refused(&dir, &["undo"], "Statuten 2024.pdf");
    assert!(said.contains("rm --cached -f") && said.contains("which keeps the file"), "{said}");
    git(&dir, &["reset", "-q", "--hard"]);
    let _ = std::fs::remove_file(dir.join("corporate/A/Statuten 2024.pdf"));
    std::fs::write(dir.join("corporate/A/HR.pdf"), "hr\n").unwrap();
    let said = refused(&dir, &["corporate", "add", dir.join("corporate/A/HR.pdf").to_str().unwrap(), "corporate/A"], "move it out of the books first");
    assert!(!said.contains("take it out first"), "{said}");
    std::fs::remove_file(dir.join("corporate/A/HR.pdf")).unwrap();
    refused(&dir, &["corporate", "rm", "corporate/A/Statuten.pdf/"], "not a directory");
    std::fs::write(dir.join("../COM¹.pdf"), "c\n").unwrap();
    refused(&dir, &["corporate", "add", dir.join("../COM¹.pdf").to_str().unwrap(), "corporate/A"], "device");
}

// ---- found by the twelfth swarm, of careless users, 2026-12-02 ----

/// An external invoice's PDF was listed as filed and not booked; `abo bill
/// --document` then took it for a bill and committed broken books, and
/// `abo unfile` took it out while its invoice stood.
#[test]
fn an_external_invoices_pdf_is_no_bills_document() {
    let dir = books("ext-pdf", &[]);
    std::fs::write(dir.join("../a.pdf"), "%PDF-1.4\nexternal\n%%EOF\n").unwrap();
    ok(&dir, &["book-invoice", "--number", "2027-001", "--desc", "Old", "--date", "2027-01-05", "--document", "../a.pdf", "Assets:Receivable 100", "Income:Sales"]);
    let pdf = String::from_utf8_lossy(&Command::new("sh").arg("-c").arg("ls invoices/2027/*.pdf").current_dir(&dir).output().unwrap().stdout).trim().to_string();
    assert!(!ok(&dir, &["bills"]).contains(&pdf));
    refused(&dir, &["bill", "--document", &pdf, "--desc", "oops", "Expenses:General 100", "Liabilities:Payable"], "is the PDF of invoice 2027-001");
    refused(&dir, &["post", "--document", &pdf, "--desc", "oops", "Expenses:General 100", "Assets:Bank"], "is the PDF of invoice 2027-001");
    refused(&dir, &["unfile", &pdf], "revert it first");
}

/// A credit note could print the number of the invoice it reverses, which
/// then could never be booked again under its number (I-I6).
#[test]
fn a_credit_note_prints_a_number_of_its_own() {
    let dir = books("ext-credit-number", &[]);
    ok(&dir, &["book-invoice", "--number", "2027-001", "--desc", "N", "--date", "2027-01-05", "Assets:Receivable 500", "Income:Sales"]);
    refused(&dir, &["revert", "1", "--number", "2027-001", "--date", "2027-01-10"], "I-I6");
    ok(&dir, &["revert", "1", "--number", "GS-2027-002", "--date", "2027-01-10"]);
    ok(&dir, &["book-invoice", "--number", "2027-001", "--desc", "corrected", "--date", "2027-01-05", "Assets:Receivable 400", "Income:Sales"]);
}

/// The comments on one external invoice could not be shown: by its id it
/// was neither a bill nor an invoice, and comments took no --number.
#[test]
fn comments_show_an_external_invoices() {
    let dir = books("ext-comments", &[]);
    ok(&dir, &["book-invoice", "--number", "INV-77", "--desc", "N", "--date", "2027-01-05", "Assets:Receivable 500", "Income:Sales"]);
    ok(&dir, &["comment", "--number", "INV-77", "Reminder sent"]);
    assert!(ok(&dir, &["comments", "1"]).contains("Reminder sent"));
    assert!(ok(&dir, &["comments", "--number", "INV-77"]).contains("Reminder sent"));
}

/// `abo file --for 06` took 06 for entry 6, where every other command
/// refuses an id with a 0 first.
#[test]
fn file_for_takes_no_id_with_a_0_first() {
    let dir = books("file-for-0", &[]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Ink", "Expenses:General 3", "Assets:Cash"]);
    std::fs::write(dir.join("../r.pdf"), "%PDF-1.4\nreceipt\n%%EOF\n").unwrap();
    refused(&dir, &["file", "../r.pdf", "--for", "01", "--issuer", "Pelikan", "--date", "2027-01-05"], "neither an entry's id");
}

/// After the payable was moved, `abo bills` still said to book a filed
/// document to Liabilities:Payable, which is then refused.
#[test]
fn bills_names_the_payable_as_moved() {
    let dir = books("bills-payable", &[]);
    ok(&dir, &["account", "move", "Liabilities:Payable", "Liabilities:Kreditoren", "--date", "2027-01-05"]);
    std::fs::write(dir.join("../r.pdf"), "%PDF-1.4\nreceipt\n%%EOF\n").unwrap();
    ok(&dir, &["file", "../r.pdf", "--issuer", "Lidl", "--date", "2027-01-05"]);
    let said = ok(&dir, &["bills"]);
    assert!(said.contains("Liabilities:Kreditoren` books one") && !said.contains("Liabilities:Payable`"), "{said}");
}

/// A posting typed with one space before its amount, and no two spaces
/// after: hledger reads the line as the account's name, abo read an amount.
#[test]
fn a_posting_with_one_space_is_read_as_hledger_reads_it() {
    let dir = books("one-space", &[]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Open", "Assets:Cash 500", "Equity:Opening"]);
    std::fs::write(dir.join("journal/2027.journal"), read(&dir, "journal/2027.journal") + "\n2027-01-06 Kaffee\n    Expenses:General 4.50 EUR\n    Assets:Cash  -4.50 EUR\n").unwrap();
    git(&dir, &["commit", "-qam", "hand"]);
    refused(&dir, &["check"], "so it reads the account Expenses:General 4.50 EUR, with no amount");
}

/// An hledger block comment, `comment` to `end comment`, made the books
/// unreadable to abo; it is a comment, kept where it was written.
#[test]
fn a_block_comment_is_a_comment() {
    let dir = books("block-comment", &[]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Pens", "Expenses:General 5", "Assets:Cash"]);
    std::fs::write(dir.join("journal/2027.journal"), read(&dir, "journal/2027.journal") + "comment\nold draft\n2027-01-01 x\nend comment\n").unwrap();
    std::fs::write(dir.join("journal/accounts.journal"), read(&dir, "journal/accounts.journal") + "comment\nnotes\nend comment\n").unwrap();
    git(&dir, &["commit", "-qam", "hand"]);
    ok(&dir, &["tidy"]);
    ok(&dir, &["post", "--date", "2027-01-06", "--desc", "More", "Expenses:General 5", "Assets:Cash"]);
    assert!(read(&dir, "journal/2027.journal").contains("comment\nold draft\n2027-01-01 x\nend comment\n"));
    assert!(read(&dir, "journal/accounts.journal").contains("comment\nnotes\nend comment\n"));
    ok(&dir, &["check"]);
}

/// tidy took in a hand entry posting dollars to an account holding euros,
/// as typed, where `abo post` books them to the account's own in dollars.
#[test]
fn tidy_takes_in_a_hand_entry_only_as_post_books_it() {
    let dir = books("tidy-n12", &[]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Open", "Assets:Bank 10000", "Equity:Opening"]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    std::fs::write(dir.join("journal/2027.journal"), read(&dir, "journal/2027.journal") + "\n2027-01-06 FX\n    Assets:Bank  100.00 USD\n    Assets:Cash  -100.00 USD\n").unwrap();
    git(&dir, &["commit", "-qam", "hand"]);
    refused(&dir, &["tidy"], "which `abo post` books to Assets:Bank:USD");
}

/// An external invoice's number mended by hand to claim one abo had
/// issued: check derived a new number for the issued invoice, and tidy
/// wrote it, where an issued invoice never changes (G-I3, I-I7).
#[test]
fn an_issued_invoice_keeps_its_number_when_an_external_claims_it() {
    let dir = books("ext-claims-issued", &[]);
    ok(&dir, &["book-invoice", "--number", "001", "--desc", "Old", "--date", "2027-01-05", "Assets:Receivable 100", "Income:Sales"]);
    ok(&dir, &["invoice", "--to", "Nordlicht AG", "--item", "1|50|Work", "--date", "2027-02-01"]);
    std::fs::write(dir.join("journal/2027.journal"), read(&dir, "journal/2027.journal").replace("external-invoice: 001", "external-invoice: 2027-001")).unwrap();
    git(&dir, &["commit", "-qam", "hand"]);
    let o = abo(&dir, &["check"]);
    assert!(String::from_utf8_lossy(&o.stdout).contains("claims number 1 of 2027, which entry 2 was issued with"), "{}", String::from_utf8_lossy(&o.stdout));
    refused(&dir, &["tidy"], "`abo restore`");
    assert!(dir.join("invoices/2027/2027-0001.json").exists() && !dir.join("invoices/2027/2027-0002.json").exists());
}

/// check offered `abo tidy` for a hand entry tidy then refused, posting to
/// an account moved (N15) or wanting a price (N14), whose `abo price add`
/// was refused in turn: no command abo offered got out.
#[test]
fn check_offers_no_tidy_that_refuses_a_hand_entry() {
    let dir = books("tidy-refuses", &[]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Open", "Assets:Cash 50", "Equity:Opening"]);
    ok(&dir, &["account", "add", "Assets:Cash:USD"]);
    std::fs::write(dir.join("journal/2027.journal"), read(&dir, "journal/2027.journal") + "\n2027-01-06 Hotel\n    Expenses:General  180.00 USD\n    Assets:Cash:USD  -180.00 USD\n").unwrap();
    git(&dir, &["commit", "-qam", "hand"]);
    let o = abo(&dir, &["check"]);
    let said = String::from_utf8_lossy(&o.stdout).into_owned();
    assert!(!said.contains("`abo tidy`, for") && !said.contains("`abo price add") && said.contains("`P 2027-01-06 USD <price> EUR`"), "{said}");
    std::fs::write(dir.join("journal/accounts.journal"), read(&dir, "journal/accounts.journal") + "P 2027-01-06 USD 0.90 EUR\n").unwrap();
    git(&dir, &["commit", "-qam", "price"]);
    ok(&dir, &["tidy"]);
    ok(&dir, &["check"]);
}

/// check offered `abo account add` and `abo tidy` together, where each was
/// refused for the other's problem; post offered `abo account add` on books
/// holding a problem it did not mend.
#[test]
fn no_account_add_is_offered_that_is_refused() {
    let dir = books("two-refused", &[]);
    std::fs::write(dir.join("abo.toml"), read(&dir, "abo.toml").replace("country = \"\"", "country = 'CH'").replace("income = \"Income:Sales\"", "income = \"Income:Consulting\"")).unwrap();
    git(&dir, &["commit", "-qam", "hand"]);
    from_before(&dir);
    let o = abo(&dir, &["check"]);
    let said = String::from_utf8_lossy(&o.stdout).into_owned();
    assert!(!said.contains("`abo account add") && !said.contains("`abo tidy`, for") && said.contains("the line `account Income:Consulting`"), "{said}");
    let dir = books("post-refused", &[]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "o", "Assets:Bank 100", "Equity:Opening"]);
    std::fs::write(dir.join("journal/accounts.journal"), read(&dir, "journal/accounts.journal").replace("account Expenses:General\n", "account Expenses:General ; Buero\n")).unwrap();
    git(&dir, &["commit", "-qam", "hand"]);
    from_before(&dir);
    let said = refused(&dir, &["post", "--date", "2027-01-06", "--desc", "x", "Expenses:General 1", "Assets:Bank"], "I-A1");
    assert!(!said.contains("`abo account add") && said.contains("`abo check` says how"), "{said}");
}

/// A plain entry to the payable was booked, and every bill after it was
/// refused under I-P3, `abo bills` still offering one; revert did not help.
#[test]
fn no_plain_entry_closes_the_payable_to_bills() {
    let dir = books("payable-plain", &[]);
    refused(&dir, &["post", "--date", "2027-01-05", "--desc", "X", "Expenses:General 39", "Liabilities:Payable"], "I-P3");
    refused(&dir, &["post", "--date", "2027-01-05", "--desc", "Y", "Assets:Receivable 39", "Income:Sales"], "I-P3");
    ok(&dir, &["bill", "--date", "2027-01-06", "--desc", "S", "Expenses:General 39", "Liabilities:Payable"]);
}

/// A hand commit with abo's message, `git commit --amend --reset-author`
/// or `git commit -C HEAD` in the same second, was taken for abo's: undo
/// took the hand change back with it.
#[test]
fn a_commit_with_another_tree_than_abo_named_is_not_abos() {
    let dir = books("retreed", &[]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Pens", "Expenses:General 5", "Assets:Cash"]);
    std::fs::write(dir.join("abo.toml"), read(&dir, "abo.toml").replace("address = \"\"", "address = \"Hauptstr 1\"")).unwrap();
    git(&dir, &["commit", "-qa", "--amend", "--no-edit", "--reset-author"]);
    refused(&dir, &["undo"], "is not a change abo made");
    assert!(read(&dir, "abo.toml").contains("Hauptstr 1"));
}

/// A year's journal committed that main.journal did not include was read
/// by abo and not by hledger: reports mixed the two, the balance sheet not
/// nil. It is read as hledger reads it, not at all, and said.
#[test]
fn a_year_not_included_is_not_read() {
    let dir = books("stray-year", &[]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Pens", "Expenses:General 12.50", "Assets:Bank"]);
    std::fs::write(dir.join("journal/2026.journal"), "2026-06-01 Draft\n    Expenses:General  9.00 EUR\n    Assets:Bank  -9.00 EUR\n").unwrap();
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-qm", "hand"]);
    let o = abo(&dir, &["check"]);
    assert!(String::from_utf8_lossy(&o.stdout).contains("journal/main.journal does not include it"), "{}", String::from_utf8_lossy(&o.stdout));
    assert!(ok(&dir, &["bs", "2027-06-30"]).contains("Difference (should be nil)                                0.00 EUR"));
    refused(&dir, &["tidy"], "neither abo nor hledger reads it");
    refused(&dir, &["post", "--date", "2027-01-06", "--desc", "x", "Expenses:General 1", "Assets:Bank"], "neither abo nor hledger reads it");
    assert!(dir.join("journal/2026.journal").exists());
}

// ---- found by the thirteenth swarm, of careless users, 2026-12-02 ----

/// `include ./2027.journal` and `include<TAB>2027.journal`, which hledger
/// reads, left the year unread by abo.
#[test]
fn an_include_is_read_as_hledger_reads_it() {
    for (name, how) in [("dot", "include ./2027.journal"), ("tab", "include\t2027.journal")] {
        let dir = books(&format!("include-{name}"), &[]);
        ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Pens", "Expenses:General 5", "Assets:Cash"]);
        std::fs::write(dir.join("journal/main.journal"), read(&dir, "journal/main.journal").replace("include 2027.journal", how)).unwrap();
        git(&dir, &["commit", "-qam", "hand"]);
        let o = abo(&dir, &["check"]);
        assert!(!String::from_utf8_lossy(&o.stdout).contains("does not include it"), "{how}: {}", String::from_utf8_lossy(&o.stdout));
    }
}

/// An empty commit with abo's message was taken for abo's, and the log
/// listed the change twice; `commit.cleanup=strip` dropped the tree line.
#[test]
fn an_empty_commit_with_abos_message_is_not_abos() {
    let dir = books("empty-commit", &[]);
    git(&dir, &["config", "commit.cleanup", "strip"]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Pens", "Expenses:General 5", "Assets:Cash"]);
    ok(&dir, &["undo"]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Pens", "Expenses:General 5", "Assets:Cash"]);
    git(&dir, &["commit", "-q", "--allow-empty", "-C", "HEAD", "--reset-author"]);
    assert_eq!(ok(&dir, &["log"]).matches("abo post").count(), 2);
    refused(&dir, &["undo"], "is not a change abo made");
}

/// The PDF of an external invoice reverted was refused for the one that
/// books it again, under its number and date (MODEL §2.5).
#[test]
fn an_external_invoice_booked_again_takes_back_its_pdf() {
    let dir = books("ext-again", &[]);
    let pdf = dir.parent().unwrap().join(format!("ext-again-{}.pdf", std::process::id()));
    std::fs::write(&pdf, "%PDF-1.4\nagain\n%%EOF\n").unwrap();
    let p = pdf.to_str().unwrap();
    ok(&dir, &["book-invoice", "--number", "2027-080", "--desc", "E", "--date", "2027-03-01", "--document", p, "Assets:Receivable 100", "Income:Sales"]);
    ok(&dir, &["revert", "1", "--number", "2027-081", "--date", "2027-03-02"]);
    ok(&dir, &["book-invoice", "--number", "2027-080", "--desc", "E", "--date", "2027-03-01", "--document", p, "Assets:Receivable 90", "Income:Sales"]);
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// An external invoice's number changed by hand renumbered an issued
/// invoice; check offered tidy, which would write the new number.
#[test]
fn an_issued_invoice_renumbered_by_hand_is_said() {
    let dir = books("renumbered", &[]);
    ok(&dir, &["book-invoice", "--number", "2027-003", "--desc", "E", "--date", "2027-03-01", "Assets:Receivable 100", "Income:Sales"]);
    for i in 1..=3 {
        ok(&dir, &["invoice", "--to", &format!("C{i}"), "--item", "1|50|W", "--date", &format!("2027-03-0{}", i + 1)]);
    }
    std::fs::write(dir.join("journal/2027.journal"), read(&dir, "journal/2027.journal").replace("2027-003", "2027-030")).unwrap();
    git(&dir, &["commit", "-qam", "hand"]);
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains("says it was issued as invoice 2027-0004") && !said.contains("missing") && !said.contains("`abo tidy`"), "{said}");
}

/// A VAT account was taken as the payable, and plain entries post there.
#[test]
fn no_vat_account_is_the_payable() {
    let dir = books("vat-payable", &[]);
    refused(&dir, &["config", "set", "bill.payable", "Liabilities:VAT:Output"], "VAT account");
}

/// An edit staged, then put back on disk: check offered a `git commit`,
/// which git refuses, as nothing differs from the last commit on disk.
#[test]
fn a_change_only_staged_is_restored_not_committed() {
    let dir = books("staged-only", &[]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Pens", "Expenses:General 5", "Assets:Cash"]);
    let was = read(&dir, "journal/2027.journal");
    std::fs::write(dir.join("journal/2027.journal"), was.replace("Pens", "Pens and toner")).unwrap();
    git(&dir, &["add", "journal/2027.journal"]);
    std::fs::write(dir.join("journal/2027.journal"), was).unwrap();
    let o = abo(&dir, &["check"]);
    let said = String::from_utf8_lossy(&[o.stdout, o.stderr].concat()).into_owned();
    assert!(said.contains("git restore") && !said.contains("git commit"), "{said}");
}

/// A plain entry to the payable that a statement shows, written by an
/// older abo: check offered `abo revert`, which N9 refuses.
#[test]
fn i_p3_on_an_entry_a_statement_shows_is_mended_by_hand() {
    let dir = books("p3-stated", &[]);
    ok(&dir, &["post", "--date", "2027-01-01", "--desc", "Capital", "Assets:Bank 1000", "Equity:Opening"]);
    // As an older abo wrote it: posted, then stated, then the payable.
    ok(&dir, &["account", "add", "Liabilities:Lender1"]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Paid old", "Liabilities:Lender1 200", "Assets:Bank"]);
    ok(&dir, &["record", "--account", "Assets:Bank", "--date", "2027-01-31", "--balance", "800", "--all"]);
    std::fs::write(dir.join("journal/2027.journal"), read(&dir, "journal/2027.journal").replace("Liabilities:Lender1", "Liabilities:Payable")).unwrap();
    git(&dir, &["commit", "-qam", "hand"]);
    from_before(&dir);
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains("as `abo revert 2` is refused") && !said.contains("To mend them:\n  `abo revert"), "{said}");
}

/// A year included twice: hledger read it twice, abo once, and reports
/// printed the two side by side, the balance sheet not nil.
#[test]
fn reports_refuse_a_year_included_twice() {
    let dir = books("include-twice", &[]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Pens", "Expenses:General 5", "Assets:Cash"]);
    std::fs::write(dir.join("journal/main.journal"), format!("{}include 2027.journal\n", read(&dir, "journal/main.journal"))).unwrap();
    git(&dir, &["commit", "-qam", "hand"]);
    refused(&dir, &["bs", "2027-06-30"], "includes 2027.journal twice");
    ok(&dir, &["tidy"]);
    ok(&dir, &["bs", "2027-06-30"]);
}

/// The last entries taken out by hand, with the next id: their ids were
/// given again (G-O12).
#[test]
fn an_id_taken_out_by_hand_is_not_given_again() {
    let dir = books("freed-id", &[]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Pens", "Expenses:General 5", "Assets:Cash"]);
    ok(&dir, &["post", "--date", "2026-12-01", "--desc", "Old", "Expenses:General 5", "Assets:Cash"]);
    git(&dir, &["rm", "-q", "journal/2026.journal"]);
    std::fs::write(dir.join("journal/main.journal"), read(&dir, "journal/main.journal").replace("include 2026.journal\n", "")).unwrap();
    git(&dir, &["commit", "-qam", "hand"]);
    refused(&dir, &["post", "--date", "2027-01-06", "--desc", "x", "Expenses:General 1", "Assets:Cash"], "entry 2, \"Old\" on 2026-12-01, which abo's last commit holds, was taken out by hand");
    ok(&dir, &["restore"]);
    assert!(ok(&dir, &["post", "--date", "2027-01-06", "--desc", "x", "Expenses:General 1", "Assets:Cash"]).contains("entry 3"));
}

// ---- found by the fourteenth swarm, of careless users, 2026-12-03 ----

/// A statement dated today: N7 refused the revert check offered for an
/// I-P3 entry, and the refusal sent the user back to check. Each command
/// offered is tried first.
#[test]
fn check_offers_no_revert_a_statement_today_refuses() {
    let dir = books("p3-today", &[]);
    ok(&dir, &["post", "--date", "2027-01-01", "--desc", "Capital", "Assets:Bank 1000", "Equity:Opening"]);
    ok(&dir, &["account", "add", "Liabilities:Lender1"]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Paid old", "Liabilities:Lender1 200", "Assets:Bank"]);
    ok(&dir, &["record", "--account", "Assets:Bank", "--date", "2027-06-30", "--balance", "800", "--all"]);
    std::fs::write(dir.join("journal/2027.journal"), read(&dir, "journal/2027.journal").replace("Liabilities:Lender1", "Liabilities:Payable")).unwrap();
    git(&dir, &["commit", "-qam", "hand"]);
    from_before(&dir);
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains("as `abo revert 2` is refused") && said.contains("to Equity:Opening in its place"), "{said}");
}

/// A typo in the receivable's name: `Assets:Receivable in place of
/// Assets:receivable` was offered for a plain entry, which I-P3 refuses.
#[test]
fn no_name_is_offered_in_place_that_is_refused() {
    let dir = books("typo-receivable", &[]);
    let o = abo(&dir, &["post", "--date", "2027-01-05", "--desc", "owed", "Assets:receivable 300", "Income:Sales"]);
    assert!(!err(&o).contains("in place of"), "{}", err(&o));
    let o = abo(&dir, &["post", "--date", "2027-01-05", "--desc", "pens", "expenses:General 3", "Assets:Cash"]);
    assert!(err(&o).contains("Expenses:General in place of expenses:General"), "{}", err(&o));
}

/// Include paths hledger resolves, `../journal/2027.journal`, a class
/// `[2]027.journal`, were taken for none: the year was not read.
#[test]
fn an_include_hledger_resolves_includes_the_year() {
    for (name, how) in [("up", "include ../journal/2027.journal"), ("class", "include [2]027.journal")] {
        let dir = books(&format!("resolved-{name}"), &[]);
        ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Pens", "Expenses:General 5", "Assets:Cash"]);
        std::fs::write(dir.join("journal/main.journal"), read(&dir, "journal/main.journal").replace("include 2027.journal", how)).unwrap();
        git(&dir, &["commit", "-qam", "hand"]);
        assert!(ok(&dir, &["entries"]).contains("Pens"), "{how}");
        ok(&dir, &["tidy"]);
        assert!(ok(&dir, &["check"]).contains("No problems"), "{how}");
    }
}

/// A year included twice by a glob, or with a comment: reports printed
/// what hledger read twice beside what abo read once.
#[test]
fn reports_refuse_a_year_included_twice_however_spelled() {
    let dir = books("twice-glob", &[]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Pens", "Expenses:General 5", "Assets:Cash"]);
    std::fs::write(dir.join("journal/main.journal"), format!("{}include 2027.*\n", read(&dir, "journal/main.journal"))).unwrap();
    git(&dir, &["commit", "-qam", "hand"]);
    refused(&dir, &["bs", "2027-06-30"], "twice");
}

/// A posting date in a comment, `; date:`, which hledger reads and abo did
/// not: tidy took the entry in, and the two read it apart.
#[test]
fn a_comment_hledger_reads_a_date_in_is_said() {
    let dir = books("date-tag", &[]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Pens", "Expenses:General 5", "Assets:Cash"]);
    std::fs::write(dir.join("journal/2027.journal"), format!("{}\n2027-01-10 Lunch\n    Expenses:General  20.00 EUR  ; date: 2027-02-02\n    Assets:Cash\n", read(&dir, "journal/2027.journal"))).unwrap();
    git(&dir, &["commit", "-qam", "hand"]);
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains("hledger reads it otherwise than abo"), "{said}");
    refused(&dir, &["tidy"], "would drop what these lines say");
}

/// git's settings the user chose, colour always, signatures in the log,
/// `:` the comment character: abo read git's output and its own messages
/// otherwise, and gave ids again or took a hand commit for its own.
#[test]
fn the_users_git_settings_change_nothing_abo_reads() {
    let dir = books("git-config", &[]);
    for kv in [("color.ui", "always"), ("color.diff", "always"), ("log.showSignature", "true"), ("core.commentChar", ":"), ("commit.cleanup", "strip")] {
        git(&dir, &["config", kv.0, kv.1]);
    }
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Pens", "Expenses:General 5", "Assets:Cash"]);
    ok(&dir, &["post", "--date", "2026-12-01", "--desc", "Old", "Expenses:General 5", "Assets:Cash"]);
    git(&dir, &["rm", "-q", "journal/2026.journal"]);
    std::fs::write(dir.join("journal/main.journal"), read(&dir, "journal/main.journal").replace("include 2026.journal\n", "")).unwrap();
    git(&dir, &["commit", "-qam", "hand"]);
    refused(&dir, &["post", "--date", "2027-01-06", "--desc", "x", "Expenses:General 1", "Assets:Cash"], "`abo restore`");
    ok(&dir, &["restore"]);
    // Undone, then a hand commit with abo's words, its tree line stripped.
    refused(&dir, &["undo"], "does not take it back");
    ok(&dir, &["post", "--date", "2027-01-06", "--desc", "x", "Expenses:General 1", "Assets:Cash"]);
    std::fs::write(dir.join("abo.toml"), read(&dir, "abo.toml").replace("address = \"\"", "address = \"Hauptstr 1\"")).unwrap();
    git(&dir, &["commit", "-qa", "--amend", "--no-edit", "--reset-author"]);
    refused(&dir, &["undo"], "is not a change abo made");
}

/// An account in a declared commodity under one posted to: check said it
/// could not be declared, against N12, which books there.
#[test]
fn an_account_in_a_commodity_is_declared_by_hand_as_advised() {
    let dir = books("hand-commodity", &[]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Capital", "Assets:Bank 100", "Equity:Opening"]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["price", "add", "2027-01-05", "USD", "0.95", "EUR"]);
    std::fs::write(dir.join("journal/2027.journal"), format!("{}\n2027-02-01 Fee\n    Expenses:General  5.00 USD\n    Assets:Bank:USD\n", read(&dir, "journal/2027.journal"))).unwrap();
    git(&dir, &["commit", "-qam", "hand"]);
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains("the line `account Assets:Bank:USD`") && !said.contains("cannot be declared"), "{said}");
}

/// A credit note filed with the wrong PDF: unfile said "revert it first",
/// and nothing reverts a credit note.
#[test]
fn a_credit_notes_pdf_is_replaced() {
    let dir = books("credit-pdf", &[]);
    let (wrong, right) = (dir.parent().unwrap().join(format!("w-{}.pdf", std::process::id())), dir.parent().unwrap().join(format!("r-{}.pdf", std::process::id())));
    std::fs::write(&wrong, "%PDF-1.4\nwrong\n%%EOF\n").unwrap();
    std::fs::write(&right, "%PDF-1.4\nright\n%%EOF\n").unwrap();
    ok(&dir, &["book-invoice", "--number", "2027-001", "--desc", "E", "--date", "2027-03-01", "Assets:Receivable 100", "Income:Sales"]);
    ok(&dir, &["revert", "1", "--number", "2027-002", "--date", "2027-03-02", "--document", wrong.to_str().unwrap()]);
    let filed = read(&dir, "invoices/index").split_whitespace().nth(1).unwrap().to_string();
    ok(&dir, &["unfile", &filed]);
    ok(&dir, &["file", right.to_str().unwrap(), "--for", "2"]);
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// An external invoice reverted, booked again with its number put right:
/// its PDF was refused as filed already.
#[test]
fn an_external_invoice_booked_again_under_another_number_takes_its_pdf() {
    let dir = books("ext-renumbered", &[]);
    let pdf = dir.parent().unwrap().join(format!("x-{}.pdf", std::process::id()));
    std::fs::write(&pdf, "%PDF-1.4\nx\n%%EOF\n").unwrap();
    let p = pdf.to_str().unwrap();
    ok(&dir, &["book-invoice", "--number", "2027-03", "--desc", "E", "--date", "2027-03-01", "--document", p, "Assets:Receivable 100", "Income:Sales"]);
    ok(&dir, &["revert", "1", "--date", "2027-03-02"]);
    ok(&dir, &["book-invoice", "--number", "2027-003", "--desc", "E", "--date", "2027-03-10", "--document", p, "Assets:Receivable 100", "Income:Sales"]);
    assert!(read(&dir, "invoices/index").contains("2027-03-10-2027-003-"));
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// A hand entry with an id of its own was taken in as abo's: into a closed
/// period, past every condition tidy puts on one typed by hand. Since round
/// 5 (MODEL §8, P3), an entry with an id abo's last commit does not hold is
/// a protected difference, taken out by `abo restore`.
#[test]
fn an_id_written_by_hand_is_no_id_of_abos() {
    let dir = books("hand-id", &[]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Pens", "Expenses:General 5", "Assets:Cash"]);
    ok(&dir, &["config", "set", "company.closed_through", "2027-01-31"]);
    let j = read(&dir, "journal/2027.journal");
    std::fs::write(dir.join("journal/2027.journal"), format!("{j}\n2027-01-10 Hand\n    ; id: 4\n    Expenses:General                                7.00 EUR\n    Assets:Cash                                    -7.00 EUR\n")).unwrap();
    git(&dir, &["commit", "-qam", "hand"]);
    refused(&dir, &["tidy"], "an entry with id 4, which abo's last commit does not hold, added by hand");
    ok(&dir, &["restore"]);
    assert_eq!(read(&dir, "journal/2027.journal"), j);
}

/// The log listed a commit amended by hand as the command alone made it.
#[test]
fn the_log_says_a_commit_was_changed_by_hand() {
    let dir = books("log-amended", &[]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Pens", "Expenses:General 5", "Assets:Cash"]);
    std::fs::write(dir.join("journal/2027.journal"), read(&dir, "journal/2027.journal").replace("5.00 EUR", "5.50 EUR")).unwrap();
    git(&dir, &["commit", "-qa", "--amend", "--no-edit"]);
    assert!(ok(&dir, &["log"]).contains("changed by hand since"));
}

/// `git rm --cached`: check showed every line removed, and offered a commit
/// git refuses.
#[test]
fn a_deletion_only_staged_is_restored() {
    let dir = books("rm-cached", &[]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Pens", "Expenses:General 5", "Assets:Cash"]);
    git(&dir, &["rm", "-q", "--cached", "journal/2027.journal"]);
    let o = abo(&dir, &["check"]);
    let said = String::from_utf8_lossy(&[o.stdout, o.stderr].concat()).into_owned();
    assert!(said.contains("git restore") && !said.contains("git commit") && !said.contains("-2027-01-05"), "{said}");
}

/// A debt owed on what is then made the output VAT account: every invoice
/// with VAT was refused, and check said nothing.
#[test]
fn no_vat_account_is_one_a_debt_is_owed_on() {
    let dir = books("vat-on-debt", &["--vat", "none"]);
    ok(&dir, &["config", "unset", "bill.payable"]);
    ok(&dir, &["account", "add", "Liabilities:Tax"]);
    ok(&dir, &["config", "set", "bill.payable", "Liabilities:Tax"]);
    ok(&dir, &["bill", "--date", "2027-01-05", "--desc", "a", "Expenses:General 10", "Assets:Bank"]);
    ok(&dir, &["config", "set", "bill.payable", "Liabilities:Payable"]);
    ok(&dir, &["account", "add", "Assets:VAT:Input"]);
    refused(&dir, &["config", "set", "vat", "{ method = \"effective\", input = \"Assets:VAT:Input\", output = \"Liabilities:Tax\" }"], "which a debt is owed on");
}

/// An issued invoice taken out with `git revert`: tidy mended the id, and
/// abo issued its number again, to another customer.
#[test]
fn an_issued_invoice_taken_out_by_hand_is_put_back() {
    let dir = books("invoice-reverted", &[]);
    ok(&dir, &["invoice", "--to", "A", "--item", "1|10|x", "--date", "2027-03-01"]);
    ok(&dir, &["invoice", "--to", "C", "--item", "1|30|z", "--date", "2027-03-03"]);
    git(&dir, &["revert", "--no-edit", "HEAD"]);
    refused(&dir, &["tidy"], "`abo restore`");
    refused(&dir, &["invoice", "--to", "D", "--item", "1|40|w", "--date", "2027-03-04"], "invoice 2027-0002 on 2027-03-03, which abo's last commit holds, was taken out by hand");
    git(&dir, &["revert", "--no-edit", "HEAD"]);
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// The closed date moved back by hand: abo booked into the period closed.
#[test]
fn a_closed_date_moved_back_by_hand_is_put_back() {
    let dir = books("reopened", &[]);
    ok(&dir, &["config", "set", "company.closed_through", "2027-03-31"]);
    std::fs::write(dir.join("abo.toml"), read(&dir, "abo.toml").replace("2027-03-31", "2027-03-01")).unwrap();
    git(&dir, &["commit", "-qam", "reopen"]);
    refused(&dir, &["post", "--date", "2027-03-25", "--desc", "Late", "Expenses:General 5", "Assets:Cash"], "company.closed_through is \"2027-03-01\", where abo's last commit holds \"2027-03-31\"; what abo writes, abo alone changes: `abo restore`");
    std::fs::write(dir.join("abo.toml"), read(&dir, "abo.toml").replace("2027-03-01", "2027-03-31")).unwrap();
    git(&dir, &["commit", "-qam", "closed again"]);
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

// ---- found by the careless-user swarm of 2026-12-06 ----

/// The git log's subjects, newest first.
fn subjects(dir: &Path) -> String {
    String::from_utf8_lossy(&Command::new("git").args(["log", "--format=%s"]).current_dir(dir).output().unwrap().stdout).into_owned()
}

/// `--dir` typed after the command: the trial of `X in place of Y` ran on
/// the books themselves, and booked what abo had just refused.
#[test]
fn a_trial_never_runs_on_the_books_whatever_dir_is_typed() {
    let dir = books("trial-dir", &[]);
    let at = dir.to_string_lossy().to_string();
    let before = subjects(&dir);
    let o = abo(dir.parent().unwrap(), &["post", "--dir", &at, "--date", "2027-03-01", "--desc", "Pens", "expenses:general 5", "Assets:Cash"]);
    assert!(!o.status.success() && err(&o).contains("Expenses:General in place of expenses:general"), "{}", err(&o));
    let o = abo(dir.parent().unwrap(), &["--dir", &at, "post", "--date", "2027-03-01", "--desc", "Pens", "expenses:general 5", "Assets:Cash"]);
    assert!(err(&o).contains("Expenses:General in place of expenses:general"), "{}", err(&o));
    assert_eq!(subjects(&dir), before);
}

/// In a worktree, the copy shared the books' git directory: a plain check
/// committed its trial of `abo tidy` to the worktree's branch.
#[test]
fn a_trial_in_a_worktree_commits_nothing() {
    let dir = books("trial-worktree", &[]);
    ok(&dir, &["post", "--date", "2027-03-01", "--desc", "Pens", "Expenses:General 5", "Assets:Cash"]);
    let wt = dir.with_extension("wt");
    git(&dir, &["worktree", "add", "-q", &wt.to_string_lossy(), "-b", "draft"]);
    std::fs::write(wt.join("journal/2027.journal"), read(&wt, "journal/2027.journal").replacen("    Assets:Cash   ", "    Assets:Cash ", 1)).unwrap();
    by_hand(&wt, "spacing");
    let before = subjects(&wt);
    let o = abo(&wt, &["check"]);
    assert!(String::from_utf8_lossy(&o.stdout).contains("`abo tidy`"), "{}", String::from_utf8_lossy(&o.stdout));
    assert_eq!(subjects(&wt), before);
    clean(&wt);
}

/// A trial ran the books' hooks: a post-commit hook pushed what was only
/// tried.
#[test]
fn a_trial_runs_no_hook() {
    let dir = books("trial-hook", &[]);
    let mark = dir.with_extension("hooked");
    let hook = dir.join(".git/hooks/post-commit");
    std::fs::write(&hook, format!("#!/bin/sh\ntouch '{}'\n", mark.display())).unwrap();
    Command::new("chmod").arg("+x").arg(&hook).status().unwrap();
    refused(&dir, &["post", "--date", "2027-03-01", "--desc", "Pens", "expenses:general 5", "Assets:Cash"], "Expenses:General in place of");
    assert!(!mark.exists());
}

/// A file the copy could not read made every command offered untried, and
/// so offered: `abo revert 1`, which N9 refuses.
#[cfg(unix)]
#[test]
fn an_unreadable_file_leaves_advice_tried() {
    let dir = books("trial-unreadable", &[]);
    ok(&dir, &["account", "add", "Assets:Debtors"]);
    ok(&dir, &["post", "--date", "2027-03-01", "--desc", "Consult", "Assets:Debtors 100", "Income:Sales"]);
    ok(&dir, &["record", "--account", "Assets:Debtors", "--commodity", "EUR", "--balance", "100", "--date", "2027-03-31", "1.0"]);
    std::fs::write(dir.join("abo.toml"), read(&dir, "abo.toml").replace("receivable = \"Assets:Receivable\"", "receivable = \"Assets:Debtors\"")).unwrap();
    by_hand(&dir, "receivable");
    from_before(&dir);
    let junk = dir.join("junk");
    std::fs::write(&junk, "").unwrap();
    std::fs::set_permissions(&junk, std::os::unix::fs::PermissionsExt::from_mode(0o0)).unwrap();
    // Run, not typed: the copy `typed` makes reads every file.
    let said = String::from_utf8_lossy(&run(&dir, &["check"]).stdout).into_owned();
    std::fs::set_permissions(&junk, std::os::unix::fs::PermissionsExt::from_mode(0o644)).unwrap();
    assert!(said.contains("as `abo revert 1` is refused"), "{said}");
}

/// A commodity in lower case: check said to declare `commodity 1000.00
/// usd`, which breaks I-K0.
#[test]
fn a_lowercase_commodity_is_declared_in_capitals() {
    let dir = books("lowercase-commodity", &[]);
    std::fs::write(dir.join("journal/2027.journal"), "2027-03-04 Book\n    Expenses:General   10.00 usd\n    Assets:Bank   -10.00 usd\n").unwrap();
    std::fs::write(dir.join("journal/main.journal"), read(&dir, "journal/main.journal") + "include 2027.journal\n").unwrap();
    git(&dir, &["add", "-A"]);
    by_hand(&dir, "usd");
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains("`commodity 1000.00 USD`") && said.contains("write usd as USD"), "{said}");
}

/// hledger's error cut at six lines: the reason, a balance assertion that
/// failed, was lost.
#[test]
fn hledger_says_why_it_cannot_read_the_books() {
    let dir = books("hledger-reason", &[]);
    ok(&dir, &["post", "--date", "2027-01-02", "--desc", "Opening", "Assets:Bank 5000", "Equity:Opening"]);
    ok(&dir, &["post", "--date", "2027-02-03", "--desc", "Pens", "Expenses:General 12.50", "Assets:Bank"]);
    ok(&dir, &["record", "--account", "Assets:Bank", "--date", "2027-02-28", "--balance", "4987.50", "--", "1.0", "2.1"]);
    let j = read(&dir, "journal/2027.journal");
    let at = j.lines().find(|l| l.starts_with("    Assets:Bank") && l.ends_with("-12.50 EUR")).unwrap().to_string();
    std::fs::write(dir.join("journal/2027.journal"), j.replace(&at, &format!("{at}  ; date:2027-03-01"))).unwrap();
    by_hand(&dir, "date");
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains("journal/2027.journal:") && said.contains("Balance assertion failed"), "{said}");
}

/// An invoice's posting dated otherwise by a tag: hledger booked the
/// receivable on another day, and check said nothing.
#[test]
fn an_invoices_posting_dated_by_hand_is_said() {
    let dir = books("invoice-date-tag", &[]);
    invoice(&dir, "2027-0001", "2027-03-01", "100");
    let j = read(&dir, "journal/2027.journal");
    let at = j.lines().find(|l| l.starts_with("    Assets:Receivable")).unwrap().to_string();
    std::fs::write(dir.join("journal/2027.journal"), j.replace(&at, &format!("{at}  ; date:2027-03-20"))).unwrap();
    by_hand(&dir, "date");
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains("hledger reads it otherwise than abo"), "{said}");
}

/// A file included twice: hledger's reading went uncompared, and tidy
/// dropped a balance assertion written by hand.
#[test]
fn tidy_drops_no_assertion_while_a_file_is_included_twice() {
    let dir = books("twice-assertion", &[]);
    ok(&dir, &["post", "--date", "2027-01-02", "--desc", "Opening", "Assets:Bank 5000", "Equity:Opening"]);
    ok(&dir, &["post", "--date", "2027-02-03", "--desc", "Pens", "Expenses:General 12.50", "Assets:Bank"]);
    let j = read(&dir, "journal/2027.journal");
    let at = j.lines().find(|l| l.starts_with("    Assets:Bank") && l.ends_with("-12.50 EUR")).unwrap().to_string();
    std::fs::write(dir.join("journal/2027.journal"), j.replace(&at, &format!("{at} = 4987.50 EUR"))).unwrap();
    std::fs::write(dir.join("journal/main.journal"), read(&dir, "journal/main.journal") + "include 2027.journal\n").unwrap();
    by_hand(&dir, "assert");
    refused(&dir, &["tidy"], "would drop");
}

/// `include *.journal` with a stray journal: reports offered `abo tidy`,
/// which waited on the stray file.
#[test]
fn a_report_refused_for_a_file_included_twice_offers_no_tidy_that_waits() {
    let dir = books("twice-glob-once", &[]);
    std::fs::write(dir.join("journal/notes.journal"), "; my notes\n").unwrap();
    std::fs::write(dir.join("journal/main.journal"), "include accounts.journal\ninclude *.journal\n").unwrap();
    git(&dir, &["add", "-A"]);
    by_hand(&dir, "glob");
    let e = refused(&dir, &["balance"], "twice");
    // Tidy waits on the stray file: not offered (round 16).
    assert!(!e.contains("`abo tidy`"), "{e}");
}

/// hledger's other ways of writing a cost and an assertion were read as
/// part of a commodity's name.
#[test]
fn a_unit_cost_and_an_assertion_are_read_as_hledger_reads_them() {
    let dir = books("unit-cost", &[]);
    ok(&dir, &["commodity", "add", "CHF", "2"]);
    ok(&dir, &["account", "add", "Assets:Bank:CHF"]);
    ok(&dir, &["post", "--date", "2027-04-01", "--desc", "Buy CHF", "Assets:Bank:CHF 100 CHF @@ 95 EUR", "Assets:Bank"]);
    std::fs::write(dir.join("journal/2027.journal"), read(&dir, "journal/2027.journal").replace("100.00 CHF @@ 95.00 EUR", "100.00 CHF @ 0.95 EUR")).unwrap();
    by_hand(&dir, "unit");
    ok(&dir, &["tidy"]);
    assert!(read(&dir, "journal/2027.journal").contains("100.00 CHF @@ 95.00 EUR"));
    std::fs::write(dir.join("journal/2027.journal"), read(&dir, "journal/2027.journal").replace("-95.00 EUR", "-95.00 EUR == -95 EUR")).unwrap();
    by_hand(&dir, "assert");
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(!said.contains("is not declared") && said.contains("hledger reads it otherwise than abo"), "{said}");
}

/// `commodity 1.000,00 EUR`: read as 6 places, where hledger reads 2 and a
/// decimal comma.
#[test]
fn a_decimal_comma_declares_the_places_hledger_reads() {
    let dir = books("decimal-comma", &[]);
    std::fs::write(dir.join("journal/accounts.journal"), read(&dir, "journal/accounts.journal").replace("commodity 1000.00 EUR", "commodity 1.000,00 EUR")).unwrap();
    by_hand(&dir, "comma");
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains("where abo writes `commodity 1000.00 EUR`"), "{said}");
}

/// `X in place of Y, if that is what was meant; else `abo account add Y``
/// was offered untried: X was refused.
#[test]
fn an_account_offered_in_place_of_a_typo_is_tried() {
    let dir = books("typo-tried", &[]);
    ok(&dir, &["bill", "--date", "2027-01-05", "--desc", "Hosting", "Expenses:General 100", "Liabilities:Payable"]);
    let e = refused(&dir, &["pay", "1", "--from", "Assets:VAT:Inpt"], "not declared");
    assert!(!e.contains("Assets:VAT:Input in place of"), "{e}");
}

/// After `git revert` of an invoice, check said to put journal/ back, and
/// its .json and PDF were left out.
#[test]
fn an_invoice_reverted_by_hand_is_put_back_with_its_files() {
    let dir = books("revert-files", &[]);
    invoice(&dir, "2027-0001", "2027-03-01", "100");
    git(&dir, &["revert", "--no-edit", "HEAD"]);
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains("`abo restore`"), "{said}");
    ok(&dir, &["restore"]);
    assert!(ok(&dir, &["check"]).contains("No problems") && dir.join("invoices/2027/2027-0001.json").is_file() && dir.join("invoices/2027/2027-0001.pdf").is_file());
}

/// An id written by hand above abo's, then any commit by hand: the hand
/// id counted as given, and check said entries were taken out. Since round
/// 5 the entry is a protected difference, which `abo restore` takes out.
#[test]
fn an_id_written_by_hand_is_never_counted_as_given() {
    let dir = books("hand-id-later", &[]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "A", "Expenses:General 1", "Assets:Cash"]);
    std::fs::write(dir.join("journal/2027.journal"), read(&dir, "journal/2027.journal") + "\n2027-01-06 Hand\n    ; id: 9\n    Expenses:General                                2.00 EUR\n    Assets:Cash                                    -2.00 EUR\n").unwrap();
    by_hand(&dir, "hand");
    refused(&dir, &["tidy"], "an entry with id 9, which abo's last commit does not hold, added by hand");
    ok(&dir, &["restore"]);
    std::fs::write(dir.join(".gitignore"), read(&dir, ".gitignore") + "# x\n").unwrap();
    by_hand(&dir, "ignore");
    assert!(ok(&dir, &["check"]).contains("No problems"));
    assert_eq!(entry(&dir, &["post", "--date", "2027-01-08", "--desc", "D", "Expenses:General 3", "Assets:Cash"]), "2");
}

/// The closed date moved back, not committed: committing it was offered,
/// with no word that it breaks the books.
#[test]
fn a_closed_date_moved_back_uncommitted_breaks_the_books() {
    let dir = books("reopened-uncommitted", &[]);
    close(&dir, "2027-03-31");
    std::fs::write(dir.join("abo.toml"), read(&dir, "abo.toml").replace("2027-03-31", "2027-03-01")).unwrap();
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains("It breaks the books") && !said.contains("commit it yourself (git commit"), "{said}");
}

/// With core.autocrlf, undo checked the journal out with CRLF line ends,
/// and nothing changed until tidy, which had nothing to tidy.
#[test]
fn undo_writes_lf_whatever_git_is_told() {
    let dir = books("autocrlf", &[]);
    git(&dir, &["config", "core.autocrlf", "true"]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "A", "Expenses:General 1", "Assets:Cash"]);
    ok(&dir, &["post", "--date", "2027-01-06", "--desc", "B", "Expenses:General 2", "Assets:Cash"]);
    ok(&dir, &["undo"]);
    assert!(!read(&dir, "journal/2027.journal").contains('\r'));
    // The setting alone is said, as a git that converts line endings will
    // write them otherwise at its next checkout (MODEL §8, P0).
    let said = checked(&dir);
    assert!(said.contains("core.autocrlf is true") && said.contains("1 problem"), "{said}");
}

/// The output VAT account set to the payable abo takes, bill.payable
/// unset: accepted, and every bill paid when it came was refused.
#[test]
fn the_payable_taken_when_none_is_set_is_no_vat_account() {
    let dir = books("vat-fallback-payable", &[]);
    ok(&dir, &["config", "unset", "bill.payable"]);
    refused(&dir, &["config", "set", "vat", "{ method = \"effective\", input = \"Assets:VAT:Input\", output = \"Liabilities:Payable\" }"], "the payable abo takes is Liabilities:Payable");
}

/// bill.payable set by hand to the output VAT account: check blamed the
/// invoice's line, and offered no `abo config set`.
#[test]
fn a_payable_set_to_vat_by_hand_is_set_back_by_config() {
    let dir = books("vat-payable-hand", &[]);
    invoice(&dir, "2027-0001", "2027-03-01", "100");
    std::fs::write(dir.join("abo.toml"), read(&dir, "abo.toml").replace("payable = \"Liabilities:Payable\"", "payable = \"Liabilities:VAT:Output\"")).unwrap();
    by_hand(&dir, "payable");
    from_before(&dir);
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains("`abo config set bill.payable Liabilities:Payable`") && !said.contains("by hand, at the line named"), "{said}");
}

/// An issued invoice's date changed by hand: no problem, and the books
/// and the PDF sent disagreed.
#[test]
fn an_issued_invoices_date_changed_by_hand_is_said() {
    let dir = books("invoice-redated", &[]);
    invoice(&dir, "2027-0001", "2027-03-01", "100");
    std::fs::write(dir.join("journal/2027.journal"), read(&dir, "journal/2027.journal").replace("2027-03-01 Invoice 2027-0001", "2027-03-02 Invoice 2027-0001")).unwrap();
    by_hand(&dir, "redate");
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains("it is dated 2027-03-02, where it held 2027-03-01"), "{said}");
}

/// abo's commit of an invoice reworded by hand: its id was set aside as one
/// typed by hand, and the books could not be read for its tags.
#[test]
fn an_invoice_committed_again_by_hand_keeps_its_id() {
    let dir = books("reworded-invoice", &[]);
    invoice(&dir, "2027-0001", "2027-03-01", "100");
    git(&dir, &["commit", "-q", "--amend", "-m", "Invoice to Customer, sent"]);
    assert!(ok(&dir, &["check"]).contains("No problems"));
    invoice(&dir, "2027-0002", "2027-03-02", "50");
}

/// The same of a bill, made again after `git reset --soft`.
#[test]
fn a_bill_committed_again_by_hand_keeps_its_id() {
    let dir = books("reworded-bill", &[]);
    ok(&dir, &["bill", "--date", "2027-01-05", "--desc", "Hosting", "Expenses:General 100", "Liabilities:Payable"]);
    git(&dir, &["reset", "-q", "--soft", "HEAD~1"]);
    by_hand(&dir, "hosting");
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// An id changed inside abo's commit, amended by hand: taken in as abo's,
/// and the next id followed it.
#[test]
fn an_id_amended_into_abos_commit_is_none_of_abos() {
    let dir = books("amended-id", &[]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "A", "Expenses:General 1", "Assets:Cash"]);
    ok(&dir, &["post", "--date", "2027-01-06", "--desc", "B", "Expenses:General 2", "Assets:Cash"]);
    std::fs::write(dir.join("journal/2027.journal"), read(&dir, "journal/2027.journal").replace("; id: 2\n", "; id: 30\n")).unwrap();
    git(&dir, &["commit", "-qa", "--amend", "--no-edit"]);
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains("an entry with id 30, which abo's last commit does not hold, added by hand") && said.contains("entry 2, \"B\" on 2027-01-06, which abo's last commit holds, was taken out by hand") && !said.contains("otherwise than abo"), "{said}");
    ok(&dir, &["restore"]);
    assert!(ok(&dir, &["check"]).contains("No problems"));
    assert_eq!(entry(&dir, &["post", "--date", "2027-01-07", "--desc", "C", "Expenses:General 3", "Assets:Cash"]), "3");
}

/// A VAT account set to one whose only debt was reverted: accepted, and then
/// every invoice with VAT and every VAT payment was refused (I-P3), with
/// check saying nothing. Its debts reverted, an account is free again.
#[test]
fn an_account_whose_debts_are_reverted_takes_vat() {
    let dir = books("vat-after-revert", &["--vat", "none"]);
    ok(&dir, &["account", "add", "Liabilities:VAT"]);
    ok(&dir, &["bill", "--date", "2027-01-05", "--desc", "Typo", "Expenses:General 100", "Liabilities:VAT"]);
    ok(&dir, &["revert", "1"]);
    ok(&dir, &["account", "add", "Assets:VAT:In"]);
    ok(&dir, &["config", "set", "vat", "{ method = \"effective\", input = \"Assets:VAT:In\", output = \"Liabilities:VAT\" }"]);
    ok(&dir, &["invoice", "--to", "A", "--item", "1|100|Work", "--date", "2027-02-01", "--vat-rate", "10"]);
    ok(&dir, &["post", "--date", "2027-02-10", "--desc", "VAT paid", "Liabilities:VAT 10", "Assets:Bank"]);
    assert!(ok(&dir, &["check"]).contains("No problems"));
    refused(&dir, &["revert", "2"], "I-P3");
}

/// A journal included by hand: reports showed hledger's figure of each
/// account, and totals of abo's reading, which contradicted them.
#[test]
fn a_report_is_hledgers_throughout_where_it_reads_otherwise() {
    let dir = books("report-otherwise", &[]);
    ok(&dir, &["post", "--date", "2027-01-02", "--desc", "Opening", "Assets:Bank 5000", "Equity:Opening"]);
    ok(&dir, &["post", "--date", "2027-02-03", "--desc", "Pens", "Expenses:General 12.50", "Assets:Bank"]);
    std::fs::write(dir.join("journal/extra.journal"), "2027-06-01 Extra\n    Expenses:General  5 EUR\n    Assets:Bank\n").unwrap();
    std::fs::write(dir.join("journal/main.journal"), read(&dir, "journal/main.journal") + "include extra.journal\n").unwrap();
    git(&dir, &["add", "-A"]);
    by_hand(&dir, "extra");
    let pl = ok(&dir, &["pl"]);
    assert!(pl.contains("Loss for the period") && pl.contains("17.50 EUR") && !pl.contains("12.50"), "{pl}");
    let bs = ok(&dir, &["bs", "2027-12-31"]);
    assert!(bs.lines().any(|l| l.contains("Difference (should be nil)") && !l.contains("5.00")), "{bs}");
}

// ---- found by the careless-user swarm of 2026-12-07 ----

/// `-50.00 USD @ 0.95 EUR` by hand: hledger's JSON signs a `@@` total as
/// its amount and a `@` unit not, so abo's `@@ 47.50` was compared as
/// `-47.5` with hledger's `47.5`, and tidy refused.
#[test]
fn a_unit_cost_on_a_negative_amount_reads_as_its_total() {
    let dir = books("negative-unit-cost", &["--vat", "none"]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["account", "add", "Assets:Bank:USD"]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Buy USD", "Assets:Bank:USD 100 USD @@ 95 EUR", "Assets:Bank"]);
    std::fs::write(dir.join("journal/2027.journal"), read(&dir, "journal/2027.journal") + "\n2027-03-05 Sell USD\n    Assets:Bank:USD  -50.00 USD @ 0.95 EUR\n    Assets:Bank  47.50 EUR\n").unwrap();
    by_hand(&dir, "sell");
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(!said.contains("otherwise than abo"), "{said}");
    ok(&dir, &["tidy"]);
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// A hook's `GIT_INDEX_FILE`, passed on to the trial of `abo tidy`, staged
/// tidy's journal in the books' own index.
#[test]
fn a_trial_reaches_no_index_a_variable_names() {
    let dir = books("trial-index", &[]);
    std::fs::write(dir.join("journal/accounts.journal"), read(&dir, "journal/accounts.journal") + "\n").unwrap();
    by_hand(&dir, "blank");
    let o = Command::new(env!("CARGO_BIN_EXE_abo")).arg("check").current_dir(&dir).env("ABO_TODAY", TODAY).env("GIT_INDEX_FILE", dir.join(".git/index")).output().unwrap();
    assert!(String::from_utf8_lossy(&o.stdout).contains("`abo tidy`"), "{}", err(&o));
    let st = Command::new("git").args(["status", "--porcelain"]).current_dir(&dir).output().unwrap();
    assert!(st.stdout.is_empty(), "{}", String::from_utf8_lossy(&st.stdout));
}

/// A directory the books keep read-only: its copy, made with its mode,
/// was left in the temp directory, one for each command tried.
#[cfg(unix)]
#[test]
fn a_trial_copy_of_a_read_only_directory_is_taken_out() {
    use std::os::unix::fs::PermissionsExt;
    let dir = books("trial-read-only", &[]);
    let tmp = dir.parent().unwrap().join("tmp");
    std::fs::create_dir_all(&tmp).unwrap();
    let held = dir.join("corporate/Share register");
    std::fs::set_permissions(&held, std::fs::Permissions::from_mode(0o555)).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_abo")).args(["post", "--date", "2027-01-05", "--desc", "P", "Expenses:Genral 1", "Assets:Cash"]).current_dir(&dir).env("ABO_TODAY", TODAY).env("TMPDIR", &tmp).output().unwrap();
    std::fs::set_permissions(&held, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(err(&o).contains("Expenses:General in place of"), "{}", err(&o));
    assert_eq!(std::fs::read_dir(&tmp).unwrap().count(), 0);
}

/// Books kept as a submodule: the copy's config named the work tree by a
/// path out of the copy, and nothing was offered.
#[test]
fn books_kept_as_a_submodule_are_offered_what_runs() {
    let src = books("trial-submodule-src", &[]);
    let top = src.parent().unwrap().join("top");
    std::fs::create_dir_all(&top).unwrap();
    git(&top, &["init", "-q"]);
    git(&top, &["-c", "protocol.file.allow=always", "submodule", "add", "-q", src.to_str().unwrap(), "books"]);
    git(&top.join("books"), &["config", "user.name", "t"]);
    git(&top.join("books"), &["config", "user.email", "t@example.invalid"]);
    let e = refused(&top.join("books"), &["post", "--date", "2027-01-05", "--desc", "P", "Expenses:Genral 1", "Assets:Cash"], "not declared");
    assert!(e.contains("Expenses:General in place of"), "{e}");
}

/// A balance assertion that fails, written on abo's entry: hledger cannot
/// read the books, and tidy, offered, dropped it with nothing said.
#[test]
fn tidy_keeps_an_assertion_that_fails() {
    let dir = books("failing-assertion", &[]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "P", "Expenses:General 12.50", "Assets:Cash"]);
    let j = read(&dir, "journal/2027.journal");
    let at = j.lines().find(|l| l.trim_start().starts_with("Assets:Cash")).unwrap().to_string();
    std::fs::write(dir.join("journal/2027.journal"), j.replace(&at, &format!("{at} = 5.00 EUR"))).unwrap();
    by_hand(&dir, "the bank says 5");
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains("hledger reads it otherwise than abo") && said.contains("= 5 EUR") && said.contains("Balance assertion failed") && !said.contains("`abo tidy`, for"), "{said}");
    refused(&dir, &["tidy"], "");
    assert!(read(&dir, "journal/2027.journal").contains("= 5.00 EUR"));
}

/// A bill's commit reworded by hand, then reverted: no commit of abo's
/// held its id any more, and the next entry was given id 2 again.
#[test]
fn an_id_kept_by_a_reworded_commit_is_not_given_again() {
    let dir = books("reworded-revert", &[]);
    ok(&dir, &["bill", "--date", "2027-01-05", "--desc", "Hosting", "Expenses:General 100", "Liabilities:Payable"]);
    git(&dir, &["commit", "-q", "--amend", "-m", "the hosting bill"]);
    git(&dir, &["revert", "--no-edit", "HEAD"]);
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains("entry 1, \"Hosting\" on 2027-01-05, which abo's last commit holds, was taken out by hand"), "{said}");
    ok(&dir, &["restore"]);
    assert_eq!(entry(&dir, &["post", "--date", "2027-01-08", "--desc", "D", "Expenses:General 3", "Assets:Cash"]), "2");
}

/// An invoice's commit reworded by hand, then reverted: check said
/// nothing, and its number was issued again.
#[test]
fn an_invoice_kept_by_a_reworded_commit_is_not_issued_again() {
    let dir = books("reworded-invoice-reverted", &[]);
    invoice(&dir, "2027-0001", "2027-03-01", "100");
    git(&dir, &["commit", "-q", "--amend", "-m", "invoice 1"]);
    git(&dir, &["revert", "--no-edit", "HEAD"]);
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains("invoice 2027-0001 on 2027-03-01, which abo's last commit holds, was taken out by hand"), "{said}");
}

/// abo's entry and its reversal squashed by hand into one commit: the
/// reversal's id was read as typed by hand, and the books as unreadable.
#[test]
fn an_entry_and_its_reversal_squashed_by_hand_stay_abos() {
    let dir = books("squashed", &[]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "X", "Expenses:General 5", "Assets:Cash"]);
    ok(&dir, &["revert", "1"]);
    git(&dir, &["reset", "-q", "--soft", "HEAD~2"]);
    by_hand(&dir, "X and its reversal");
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// abo's commit amended by hand to redate an invoice, or to move the
/// closed date back: compared with the commit before it, which held
/// neither, and nothing was said.
#[test]
fn an_amended_commit_of_abos_is_compared_with_what_abo_wrote() {
    let dir = books("amended-redate", &[]);
    invoice(&dir, "2027-0001", "2027-03-01", "100");
    std::fs::write(dir.join("journal/2027.journal"), read(&dir, "journal/2027.journal").replace("2027-03-01 ", "2027-03-25 ")).unwrap();
    git(&dir, &["commit", "-q", "-a", "--amend", "--no-edit"]);
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains("invoice 2027-0001 on 2027-03-01, which abo's last commit holds, was changed by hand: it is dated 2027-03-25") && said.contains("`abo restore`"), "{said}");

    let dir = books("amended-closed", &[]);
    close(&dir, "2027-03-31");
    std::fs::write(dir.join("abo.toml"), read(&dir, "abo.toml").replace("2027-03-31", "2027-03-01")).unwrap();
    git(&dir, &["commit", "-q", "-a", "--amend", "--no-edit"]);
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains("company.closed_through is \"2027-03-01\", where abo's last commit holds \"2027-03-31\""), "{said}");
}

/// A USD invoice paid in EUR, while USD bought earlier at another rate was
/// held: the payment took that USD's cost first, and realised a loss.
#[test]
fn a_debt_paid_in_the_companys_currency_realises_nothing() {
    let dir = books("paid-at-booked", &["--vat", "none"]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["price", "add", "2027-01-01", "USD", "0.95", "EUR"]);
    ok(&dir, &["account", "add", "Assets:Bank:USD"]);
    ok(&dir, &["post", "--date", "2027-01-02", "--desc", "Buy USD", "Assets:Bank:USD 100 USD @@ 95 EUR", "Assets:Bank"]);
    ok(&dir, &["price", "add", "2027-03-01", "USD", "0.90", "EUR"]);
    let v = json(&dir, &["invoice", "--to", "Yank", "--date", "2027-03-02", "--currency", "USD", "--item", "1|1000|App"]);
    ok(&dir, &["pay", v["number"].as_str().unwrap(), "--date", "2027-03-03", "--cost", "900 EUR"]);
    let pl = ok(&dir, &["pl", "--period", "2027-03"]);
    assert!(!pl.contains("realised") && pl.contains("900.00 EUR"), "{pl}");
}

// ---- mended after the careless-user swarm of 2026-12-07 ----

/// A posting typed by hand indented with a tab made the books unreadable to
/// abo, which read the entry with a parser of its own; hledger reads it.
/// An entry typed by hand is read as hledger reads it, and only so.
#[test]
fn an_entry_typed_by_hand_is_read_as_hledger_reads_it() {
    let dir = books("hand-as-hledger", &[]);
    let main = read(&dir, "journal/main.journal");
    std::fs::write(dir.join("journal/main.journal"), format!("{main}\n2027-03-04 Tabbed  ; a note\n\tExpenses:General  4,00 EUR\n\tAssets:Bank  ; paid\n")).unwrap();
    std::fs::write(dir.join("journal/accounts.journal"), read(&dir, "journal/accounts.journal").replace("commodity 1000.00 EUR", "commodity 1.000,00 EUR")).unwrap();
    by_hand(&dir, "By hand");
    from_before(&dir);
    ok(&dir, &["tidy"]);
    let j = read(&dir, "journal/2027.journal");
    assert!(j.contains("2027-03-04 Tabbed  ; a note\n    ; id: 1") && j.contains("-4") && j.contains("; paid"), "{j}");
}

/// A second commodity on an account is booked on its account in it, named
/// after it: `Assets:Bank:$`, which N13 refused, though `$` is a commodity.
#[test]
fn an_account_in_a_currency_sign_is_booked() {
    let dir = books("sign-account", &[]);
    ok(&dir, &["post", "--date", "2027-01-01", "--desc", "Open", "Assets:Bank 100", "Equity:Opening"]);
    ok(&dir, &["commodity", "add", "$", "2"]);
    ok(&dir, &["price", "add", "2027-01-01", "$", "0.9", "EUR"]);
    ok(&dir, &["post", "--date", "2027-03-01", "--desc", "Lunch", "Expenses:General 20 $", "Assets:Bank"]);
    assert!(read(&dir, "journal/accounts.journal").contains("account Assets:Bank:$"));
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// A commodity not declared, in a file abo does not write, was shown to none
/// of its places: `0.01 BTC` as `0 BTC`.
#[test]
fn a_commodity_not_declared_is_shown_as_it_is() {
    let dir = books("btc-undeclared", &[]);
    ok(&dir, &["post", "--date", "2027-01-01", "--desc", "Open", "Assets:Bank 1000", "Equity:Opening"]);
    std::fs::write(dir.join("journal/main.journal"), read(&dir, "journal/main.journal") + "include extra.journal\n").unwrap();
    std::fs::write(dir.join("journal/extra.journal"), "2027-02-01 Coin\n    Assets:Crypto  0.01 BTC @@ 500 EUR\n    Assets:Bank\n").unwrap();
    git(&dir, &["add", "-A"]);
    by_hand(&dir, "By hand");
    let bs = String::from_utf8_lossy(&abo(&dir, &["bs"]).stdout).into_owned();
    assert!(bs.contains("0.01 BTC"), "{bs}");
}

/// Income in another commodity, in a file abo does not write, with no cost:
/// the P&L showed it unvalued, and the balance sheet a difference.
#[test]
fn income_hledger_reads_otherwise_is_valued_at_its_days_price() {
    let dir = books("usd-income-otherwise", &[]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["price", "add", "2027-01-01", "USD", "0.95", "EUR"]);
    std::fs::write(dir.join("journal/main.journal"), read(&dir, "journal/main.journal") + "include extra.journal\n").unwrap();
    std::fs::write(dir.join("journal/extra.journal"), "2027-02-01 Fee\n    Assets:Bank  100 USD\n    Income:Sales\n").unwrap();
    git(&dir, &["add", "-A"]);
    by_hand(&dir, "By hand");
    let pl = String::from_utf8_lossy(&abo(&dir, &["pl"]).stdout).into_owned();
    assert!(pl.contains("100.00 USD (95.00 EUR)") && pl.contains("Profit for the period                                    95.00 EUR"), "{pl}");
    let bs = String::from_utf8_lossy(&abo(&dir, &["bs"]).stdout).into_owned();
    assert!(bs.contains("Difference (should be nil)                                0.00 EUR"), "{bs}");
}

/// An account in use typo'd in abo.toml was offered `abo account add` of the
/// typo, not the setting set to the account meant; and the account a typo
/// was offered for was swapped into every argument by substring.
#[test]
fn a_mistyped_setting_is_offered_set_to_the_account_meant() {
    let dir = books("payable-typo", &[]);
    std::fs::write(dir.join("abo.toml"), read(&dir, "abo.toml").replace("payable = \"Liabilities:Payable\"", "payable = \"Liabilities:Payabel\"")).unwrap();
    by_hand(&dir, "Typo");
    from_before(&dir);
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains("`abo config set bill.payable Liabilities:Payable`") && !said.contains("account add"), "{said}");
}

/// An entry a statement shows, with a later statement after it: `abo
/// unrecord` was offered once, which takes out the later one only.
#[test]
fn unrecord_is_offered_for_each_statement_from_the_one_that_shows_it() {
    let dir = books("unrecord-each", &[]);
    ok(&dir, &["post", "--date", "2027-01-01", "--desc", "Open", "Assets:Bank 100", "Equity:Opening"]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Pens", "Expenses:General 10", "Assets:Bank"]);
    ok(&dir, &["record", "--account", "Assets:Bank", "--date", "2027-01-10", "--balance", "90", "1.0", "2.1"]);
    ok(&dir, &["post", "--date", "2027-01-15", "--desc", "Ink", "Expenses:General 5", "Assets:Bank"]);
    ok(&dir, &["record", "--account", "Assets:Bank", "--date", "2027-01-20", "--balance", "85", "3.1"]);
    refused(&dir, &["revert", "2"], "`abo unrecord --account Assets:Bank --commodity EUR` once for each statement from 2027-01-10 on, 2 in all");
}

/// A bill's PDF taken out and committed: said missing, with no way to put
/// it back.
#[test]
fn a_document_taken_out_and_committed_is_put_back_from_git() {
    let dir = books("pdf-committed-out", &[]);
    let pdf = dir.with_extension("scan.pdf");
    std::fs::write(&pdf, b"%PDF-1.4\n1 0 obj<<>>endobj\ntrailer<<>>\n%%EOF\n").unwrap();
    ok(&dir, &["bill", "--scan", pdf.to_str().unwrap(), "--issuer", "Acme", "--desc", "Paper", "--date", "2027-03-01", "Expenses:General 10", "Liabilities:Payable"]);
    let kept = String::from_utf8_lossy(&Command::new("git").args(["ls-files", "bills"]).current_dir(&dir).output().unwrap().stdout).into_owned();
    let f = kept.lines().find(|l| l.ends_with(".pdf")).unwrap().to_string();
    git(&dir, &["rm", "-q", &f]);
    by_hand(&dir, "Out");
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains("`abo restore`"), "{said}");
    ok(&dir, &["restore"]);
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// `config set vat.output` naming the payable abo takes, a bill owed on
/// it: refused, with nothing offered. The VAT account meant is offered;
/// a payable typed as the VAT account is offered none.
#[test]
fn a_vat_setting_typed_as_a_debt_account_is_offered_the_vat_account() {
    let dir = books("vat-typed-as-payable", &[]);
    ok(&dir, &["config", "unset", "bill.payable"]);
    ok(&dir, &["bill", "--date", "2027-01-05", "--desc", "a", "Expenses:General 10", "Liabilities:Payable"]);
    let said = refused(&dir, &["config", "set", "vat.output", "Liabilities:Payable"], "which a debt is owed on");
    assert!(said.contains("Liabilities:VAT:Output in place of Liabilities:Payable"), "{said}");
    let said = refused(&dir, &["config", "set", "vat.input", "Assets:Receivable"], "I-C3");
    assert!(said.contains("Assets:VAT:Input in place of Assets:Receivable"), "{said}");
    let said = refused(&dir, &["config", "set", "bill.payable", "Liabilities:VAT:Output"], "I-C3");
    assert!(!said.contains("Try:"), "{said}");
}

// ---- found by the careless-user swarm on 58ca23e (2026-12-07, the first round under the standard) ----

/// abo's last change reset away by hand: undo took back the one before,
/// which was not abo's last.
#[test]
fn undo_takes_back_abos_last_change_alone() {
    let dir = books("undo-past-last", &[]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Ink", "Expenses:General 3", "Assets:Bank"]);
    ok(&dir, &["post", "--date", "2027-01-06", "--desc", "Pens", "Expenses:General 10", "Assets:Bank"]);
    git(&dir, &["reset", "-q", "--hard", "HEAD~1"]);
    refused(&dir, &["undo"], "is not a change abo made");
}

/// An issued invoice replaced by another of its number in a merge: check
/// said nothing.
#[test]
fn an_invoice_replaced_in_a_merge_is_a_problem() {
    let dir = books("invoice-merged-over", &[]);
    invoice(&dir, "2027-0001", "2027-02-01", "100");
    let other = dir.with_extension("clone");
    let _ = std::fs::remove_dir_all(&other);
    copy_dir(&dir, &other);
    invoice(&other, "2027-0002", "2027-02-02", "7");
    invoice(&dir, "2027-0002", "2027-02-02", "50");
    git(&dir, &["fetch", "-q", other.to_str().unwrap(), "HEAD:theirs"]);
    let _ = Command::new("git").args(["merge", "-q", "-X", "theirs", "--no-edit", "theirs"]).current_dir(&dir).output();
    git(&dir, &["checkout", "-q", "--theirs", "."]);
    git(&dir, &["add", "-A"]);
    let _ = Command::new("git").args(["commit", "-qm", "merge"]).current_dir(&dir).output();
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains("the books are on two lines of history") && said.contains("git reset --hard"), "{said}");
}

/// A statement in a closed period: unrecord was offered once for each from
/// it on, and the second was refused.
#[test]
fn unrecord_is_not_offered_into_a_closed_period() {
    let dir = books("unrecord-closed", &[]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Pens", "Expenses:General 50", "Assets:Bank"]);
    ok(&dir, &["record", "--account", "Assets:Bank", "--date", "2027-01-31", "--balance", "-50", "--all"]);
    ok(&dir, &["post", "--date", "2027-02-05", "--desc", "Ink", "Expenses:General 10", "Assets:Bank"]);
    ok(&dir, &["record", "--account", "Assets:Bank", "--date", "2027-02-28", "--balance", "-60", "--all"]);
    close(&dir, "2027-02-10");
    let said = refused(&dir, &["revert", "1"], "N9");
    assert!(!said.contains("unrecord"), "{said}");
}

/// An invoice's .json taken out by hand and committed, its entry then taken
/// out: check offered both abo's last change and HEAD to check out.
#[test]
fn an_invoice_taken_out_is_put_back_from_abos_last_change_alone() {
    let dir = books("invoice-out-twice", &[]);
    invoice(&dir, "2027-0001", "2027-02-01", "100");
    git(&dir, &["rm", "-q", "invoices/2027/2027-0001.json"]);
    by_hand(&dir, "rm json");
    let j = read(&dir, "journal/2027.journal");
    let kept: Vec<&str> = j.split("\n\n").filter(|b| !b.contains("Invoice 2027-0001")).collect();
    std::fs::write(dir.join("journal/2027.journal"), kept.join("\n\n")).unwrap();
    let o = abo(&dir, &["check"]);
    let said = format!("{}{}", String::from_utf8_lossy(&o.stdout), err(&o));
    // Not committed, restore refuses: offered once committed (round 16).
    assert!(!said.contains("git checkout ") && said.contains("`abo restore`, once committed,") && !said.contains("`abo restore` puts back"), "{said}");
    by_hand(&dir, "rm entry");
    let said = checked(&dir);
    assert!(!said.contains("git checkout ") && said.contains("`abo restore`"), "{said}");
    ok(&dir, &["restore"]);
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// A bill and its document squashed into one commit by hand, the document
/// left out: said missing, with no way back.
#[test]
fn a_document_squashed_out_is_put_back_from_abos_last_change() {
    let dir = books("pdf-squashed-out", &[]);
    let pdf = dir.with_extension("scan.pdf");
    std::fs::write(&pdf, b"%PDF-1.4\n1 0 obj<<>>endobj\ntrailer<<>>\n%%EOF\n").unwrap();
    ok(&dir, &["bill", "--scan", pdf.to_str().unwrap(), "--issuer", "Acme", "--desc", "Paper", "--date", "2027-03-01", "Expenses:General 10", "Liabilities:Payable"]);
    let kept = String::from_utf8_lossy(&Command::new("git").args(["ls-files", "bills"]).current_dir(&dir).output().unwrap().stdout).into_owned();
    let f = kept.lines().find(|l| l.ends_with(".pdf")).unwrap().to_string();
    git(&dir, &["reset", "-q", "--soft", "HEAD~1"]);
    git(&dir, &["rm", "-q", "--cached", &f]);
    std::fs::remove_file(dir.join(&f)).unwrap();
    by_hand(&dir, "Paper bill");
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains(&format!("{f}: a document abo's last commit holds, taken out by hand")) && said.contains("`abo restore`"), "{said}");
    ok(&dir, &["restore"]);
    assert!(ok(&dir, &["check"]).contains("No problems") && dir.join(&f).is_file());
}

/// A hand entry in a commodity with no price: the balance sheet valued
/// what it left on an asset at nought, and its difference was not nil.
#[test]
fn what_has_no_price_nor_cost_is_left_in_its_commodity() {
    let dir = books("no-price-no-cost", &[]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    std::fs::write(dir.join("journal/2027.journal"), "2027-04-01 Paid in dollars\n    Expenses:General  5.00 USD\n    Assets:Cash  -5.00 USD\n").unwrap();
    let main = read(&dir, "journal/main.journal");
    if !main.contains("2027.journal") {
        std::fs::write(dir.join("journal/main.journal"), format!("{main}include 2027.journal\n")).unwrap();
    }
    git(&dir, &["add", "-A"]);
    by_hand(&dir, "Dollars");
    let bs = String::from_utf8_lossy(&abo(&dir, &["bs", "2027-06-30"]).stdout).into_owned();
    assert!(!bs.contains("(0.00 EUR)") && bs.contains("Difference (should be nil)                                0.00 EUR"), "{bs}");
}

/// hledger's `type:` tag on an account declaration: hledger's reports read
/// the account as of another class, abo's not, and check said nothing.
#[test]
fn an_accounts_type_tag_is_refused() {
    let dir = books("type-tag", &[]);
    std::fs::write(dir.join("journal/accounts.journal"), read(&dir, "journal/accounts.journal").replace("account Expenses:General\n", "account Expenses:General  ; type: A\n")).unwrap();
    by_hand(&dir, "Type");
    let o = abo(&dir, &["check"]);
    assert!(!o.status.success() && String::from_utf8_lossy(&o.stdout).contains("`type:` tag"), "{}", err(&o));
}

/// A hand entry that fails a statement's balance assertion: every report
/// was refused, where hledger reads past it.
#[test]
fn a_report_reads_past_a_balance_assertion_that_fails() {
    let dir = books("report-past-assertion", &[]);
    ok(&dir, &["post", "--date", "2027-03-02", "--desc", "Capital", "Assets:Bank 1000", "Equity:Opening"]);
    ok(&dir, &["record", "--account", "Assets:Bank", "--date", "2027-03-31", "--balance", "1000", "--all"]);
    let j = read(&dir, "journal/2027.journal");
    std::fs::write(dir.join("journal/2027.journal"), format!("{j}\n2027-03-15 Forgot\n    Expenses:General  5 EUR\n    Assets:Bank\n")).unwrap();
    by_hand(&dir, "Forgot");
    ok(&dir, &["pl"]);
}

/// Two invoices in EUR booked at different prices, one paid at its own
/// cost: it realised a difference, from the other's lot (G-H6).
#[test]
fn a_debt_paid_at_its_own_cost_realises_nothing() {
    let dir = books("lots-per-debt", &["--vat", "none"]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["price", "add", "2027-01-01", "USD", "0.95", "EUR"]);
    ok(&dir, &["price", "add", "2027-03-01", "USD", "0.90", "EUR"]);
    ok(&dir, &["invoice", "--to", "Customer", "--currency", "USD", "--date", "2027-02-10", "--item", "10|100|C"]);
    ok(&dir, &["invoice", "--to", "Customer", "--currency", "USD", "--date", "2027-03-10", "--item", "10|100|D"]);
    ok(&dir, &["pay", "2027-0002", "--cost", "900 EUR", "--date", "2027-03-15"]);
    let pl = ok(&dir, &["pl"]);
    assert!(!pl.contains("realised"), "{pl}");
}

/// An account named after a commodity beside one of its parent's own: it
/// was taken for the parent's in that commodity, and no statement could be
/// recorded of it.
#[test]
fn an_account_in_a_commodity_beside_another_takes_a_statement() {
    let dir = books("usd-beside-savings", &["--vat", "none"]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["account", "add", "Assets:Bank:Savings"]);
    ok(&dir, &["account", "add", "Assets:Bank:USD"]);
    ok(&dir, &["post", "--date", "2027-01-02", "--desc", "Capital", "Assets:Bank:USD 100 USD @@ 90", "Equity:Opening"]);
    ok(&dir, &["record", "--account", "Assets:Bank:USD", "--date", "2027-01-31", "--balance", "100", "--all"]);
    refused(&dir, &["post", "--date", "2027-02-01", "--desc", "x", "Assets:Bank:USD 10", "Assets:Bank:Savings"], "Refused");
}

/// An entry in a closed period changed by hand and committed: check said
/// nothing.
#[test]
fn an_entry_in_a_closed_period_changed_by_hand_is_a_problem() {
    let dir = books("closed-edited", &[]);
    ok(&dir, &["post", "--date", "2027-02-02", "--desc", "Pens", "Expenses:General 10", "Assets:Bank"]);
    ok(&dir, &["post", "--date", "2027-05-02", "--desc", "Ink", "Expenses:General 1", "Assets:Bank"]);
    close(&dir, "2027-03-31");
    let j = read(&dir, "journal/2027.journal").replace(" 10.00 EUR", " 99.00 EUR").replace(" -10.00 EUR", " -99.00 EUR").replace(" 1.00 EUR", " 2.00 EUR").replace(" -1.00 EUR", " -2.00 EUR");
    std::fs::write(dir.join("journal/2027.journal"), j).unwrap();
    by_hand(&dir, "Fix");
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains("entry 1, \"Pens\" on 2027-02-02, which abo's last commit holds, was changed by hand") && said.contains("entry 2, \"Ink\""), "{said}");
}

/// `€20.00` typed by hand: check advised declaring `€` a commodity, which
/// then broke every posting to `Assets:Bank:€`.
#[test]
fn an_amount_in_a_currency_sign_is_advised_in_its_code() {
    let dir = books("sign-amount", &["--vat", "none"]);
    ok(&dir, &["account", "add", "Assets:Bank:€"]);
    let j = read(&dir, "journal/2027.journal");
    std::fs::write(dir.join("journal/2027.journal"), format!("{j}\n2027-02-01 Pens\n    Expenses:General    €20.00\n    Assets:Bank:€\n")).unwrap();
    let main = read(&dir, "journal/main.journal");
    if !main.contains("2027.journal") {
        std::fs::write(dir.join("journal/main.journal"), format!("{main}include 2027.journal\n")).unwrap();
    }
    git(&dir, &["add", "-A"]);
    by_hand(&dir, "Pens");
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(!said.contains("commodity 1000.00 €") && said.contains("20.00 EUR"), "{said}");
}

// ---- found by the careless-user swarm on 820ea67 (round 2 under the standard) ----

/// An invoice abo issued in a clone, pulled in, then reset away by hand
/// before abo's next change: its number was given again.
#[test]
fn an_invoice_pulled_in_and_reset_away_is_not_numbered_again() {
    let dir = books("pull-then-reset", &[]);
    invoice(&dir, "2027-0001", "2027-02-01", "100");
    let other = dir.with_extension("clone");
    let _ = std::fs::remove_dir_all(&other);
    copy_dir(&dir, &other);
    invoice(&other, "2027-0002", "2027-02-04", "70");
    git(&dir, &["fetch", "-q", other.to_str().unwrap(), "HEAD:side"]);
    git(&dir, &["merge", "-q", "--ff-only", "side"]);
    ok(&dir, &["invoices"]);
    git(&dir, &["reset", "-q", "--hard", "HEAD~1"]);
    // Since round 4 (MODEL §8, P4), HEAD behind abo's last commit, moved
    // forward to it.
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains("is behind abo's last commit") && said.contains("`abo restore`"), "{said}");
    refused(&dir, &["invoice", "--to", "C", "--date", "2027-02-05", "--item", "1|5|w"], "is behind abo's last commit");
    ok(&dir, &["restore"]);
    assert!(read(&dir, "invoices/index").contains("2027-0002") || dir.join("invoices/2027/2027-0002.json").is_file());
    assert_eq!(invoice(&dir, "2027-0003", "2027-02-05", "5"), "3");
}

/// An entry redated by hand into the closed period: January changed after
/// it was closed, and check said nothing.
#[test]
fn an_entry_redated_into_the_closed_period_is_a_problem() {
    let dir = books("redated-into-closed", &[]);
    ok(&dir, &["post", "--date", "2027-02-03", "--desc", "Pens", "Expenses:General 5", "Assets:Bank"]);
    close(&dir, "2027-01-31");
    std::fs::write(dir.join("journal/2027.journal"), read(&dir, "journal/2027.journal").replace("2027-02-03 Pens", "2027-01-20 Pens")).unwrap();
    by_hand(&dir, "January");
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains("entry 1, \"Pens\" on 2027-02-03, which abo's last commit holds, was changed by hand: it is dated 2027-01-20"), "{said}");
}

/// A document restored as check advised was left untracked, and check then
/// said nothing, though no clone held it.
#[test]
fn a_document_not_committed_is_a_problem() {
    let dir = books("pdf-untracked", &[]);
    let pdf = dir.with_extension("scan.pdf");
    std::fs::write(&pdf, b"%PDF-1.4\n1 0 obj<<>>endobj\ntrailer<<>>\n%%EOF\n").unwrap();
    ok(&dir, &["bill", "--scan", pdf.to_str().unwrap(), "--issuer", "Acme", "--desc", "Paper", "--date", "2027-03-01", "Expenses:General 10", "Liabilities:Payable"]);
    let kept = String::from_utf8_lossy(&Command::new("git").args(["ls-files", "bills"]).current_dir(&dir).output().unwrap().stdout).into_owned();
    let f = kept.lines().find(|l| l.ends_with(".pdf")).unwrap().to_string();
    git(&dir, &["rm", "-q", "--cached", &f]);
    by_hand(&dir, "Untrack");
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains(&format!("{f}: not committed")), "{said}");
}

/// The company's currency written `€` or `eur` by hand: check offered to
/// declare it, which mended nothing.
#[test]
fn a_currency_written_by_its_sign_is_offered_set_as_its_code() {
    for (n, c) in [("sign", "€"), ("lower", "eur")] {
        let dir = books(&format!("currency-{n}"), &[]);
        std::fs::write(dir.join("abo.toml"), read(&dir, "abo.toml").replace("currency = \"EUR\"", &format!("currency = \"{c}\""))).unwrap();
        by_hand(&dir, "Currency");
        from_before(&dir);
        let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
        assert!(said.contains("`abo config set company.currency EUR`"), "{said}");
    }
}

/// A hand entry dated before a statement: tidy and unrecord each waited on
/// the other, and neither named the statement taken out by hand.
#[test]
fn a_hand_entry_before_a_statement_names_the_statement_taken_out_by_hand() {
    let dir = books("hand-before-statement", &[]);
    ok(&dir, &["post", "--date", "2027-03-01", "--desc", "Capital", "Assets:Bank 1000", "Equity:Opening"]);
    ok(&dir, &["record", "--account", "Assets:Bank", "--date", "2027-03-05", "--balance", "1000", "--all"]);
    let j = read(&dir, "journal/2027.journal").replace(" = 1000.00 EUR", "");
    std::fs::write(dir.join("journal/2027.journal"), format!("{j}\n2027-03-03 Bank fee\n    Expenses:General  3.00 EUR\n    Assets:Bank\n")).unwrap();
    by_hand(&dir, "Fee");
    let o = abo(&dir, &["tidy"]);
    assert!(err(&o).contains("take out by hand its entry, \"Statement of …\" on 2027-03-05"), "{}", err(&o));
}

/// Two bills in USD booked at different prices, one paid at its own cost:
/// it realised a difference, from the other bill's lot (G-H6).
#[test]
fn a_bill_paid_at_its_own_cost_realises_nothing() {
    let dir = books("bill-lots-per-debt", &["--vat", "none"]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["account", "add", "Liabilities:Payable:USD"]);
    ok(&dir, &["bill", "--date", "2027-01-15", "--desc", "X", "Expenses:General 90", "Liabilities:Payable:USD -100 USD @@ 90 EUR"]);
    let y = entry(&dir, &["bill", "--date", "2027-02-15", "--desc", "Y", "Expenses:General 95", "Liabilities:Payable:USD -100 USD @@ 95 EUR"]);
    ok(&dir, &["pay", &y, "--cost", "95 EUR", "--date", "2027-03-16"]);
    let pl = ok(&dir, &["pl"]);
    assert!(!pl.contains("realised"), "{pl}");
}

/// A bill in USD booked with no cost, paid in EUR: the payment took its
/// cost as the debt's, and the difference was realised unsaid.
#[test]
fn a_bill_booked_at_no_cost_is_paid_at_its_days_price() {
    let dir = books("bill-no-cost", &["--vat", "none"]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["price", "add", "2027-03-10", "USD", "0.80", "EUR"]);
    ok(&dir, &["account", "add", "Liabilities:Payable:USD"]);
    ok(&dir, &["account", "add", "Expenses:ExchangeLosses"]);
    let b = entry(&dir, &["bill", "--date", "2027-03-20", "--desc", "Hosting", "Expenses:General 100 USD", "Liabilities:Payable:USD"]);
    let said = ok(&dir, &["pay", &b, "--cost", "90 EUR", "--date", "2027-03-25"]);
    assert!(said.contains("exchange loss") && read(&dir, "journal/2027.journal").contains("100.00 USD @@ 80.00 EUR"), "{said}");
}

/// A `type:` tag on a comment line under an account's declaration: hledger
/// reads it as the account's, and check said nothing.
#[test]
fn a_type_tag_under_an_accounts_declaration_is_refused() {
    let dir = books("type-tag-under", &[]);
    std::fs::write(dir.join("journal/accounts.journal"), read(&dir, "journal/accounts.journal").replace("account Expenses:General\n", "account Expenses:General\n  ; type: L\n")).unwrap();
    by_hand(&dir, "Type");
    refused(&dir, &["check"], "an indented comment line");
}

/// A comment under an account's declaration: tidy and `account add` wrote
/// it under another account, which hledger then gave its tags. Since round
/// 3 (MODEL §2.11), refused at its line, and nothing written.
#[test]
fn a_comment_under_an_accounts_declaration_stays_with_it() {
    let dir = books("comment-under-decl", &[]);
    let a = read(&dir, "journal/accounts.journal");
    std::fs::write(dir.join("journal/accounts.journal"), format!("{a}account Expenses:Travel\n  ; note: trips\naccount Expenses:Rent\n")).unwrap();
    by_hand(&dir, "Travel");
    let was = read(&dir, "journal/accounts.journal");
    refused(&dir, &["tidy"], "an indented comment line");
    refused(&dir, &["account", "add", "Expenses:Hosting"], "an indented comment line");
    assert_eq!(read(&dir, "journal/accounts.journal"), was);
}

/// An account hledger types by its name, `Revenues:Consulting`, which abo
/// gives no class: it was in none of abo's reports.
#[test]
fn a_report_takes_an_accounts_type_as_hledger_reads_it() {
    let dir = books("revenues", &[]);
    let a = read(&dir, "journal/accounts.journal");
    std::fs::write(dir.join("journal/accounts.journal"), a.replace("account Income:Sales\n", "account Income:Sales\naccount Revenues:Consulting\n")).unwrap();
    let j = read(&dir, "journal/2027.journal");
    std::fs::write(dir.join("journal/2027.journal"), format!("{j}\n2027-04-01 Consulting job\n    Assets:Bank         500 EUR\n    Revenues:Consulting\n")).unwrap();
    let main = read(&dir, "journal/main.journal");
    if !main.contains("2027.journal") {
        std::fs::write(dir.join("journal/main.journal"), format!("{main}include 2027.journal\n")).unwrap();
    }
    git(&dir, &["add", "-A"]);
    by_hand(&dir, "Consulting");
    let pl = String::from_utf8_lossy(&abo(&dir, &["pl"]).stdout).into_owned();
    assert!(pl.contains("Revenues:Consulting"), "{pl}");
}

// ---- found by the careless-user swarm on 8317d16 (round 3) ----

/// compare-books took a commodity's smallest unit from the new books alone:
/// 0.5 BTC the new books lacked was a difference smaller than 1, marked
/// rounding, and it exited 0.
#[test]
fn compare_books_counts_a_commodity_the_new_books_lack() {
    if Command::new("python3").arg("--version").output().is_err() {
        eprintln!("python3 is not there: compare-books not run");
        return;
    }
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/compare-books.py");
    let o = Command::new("python3").arg("-I").arg(&script).arg("--self-test").output().unwrap();
    assert!(o.status.success(), "{}{}", String::from_utf8_lossy(&o.stdout), err(&o));
    let dir = books("compare-unit", &[]);
    let old = dir.parent().unwrap().join("old.journal");
    std::fs::write(&old, "2027-01-05 Coins\n    Assets:Coins  0.5 BTC\n    Equity:Opening\n").unwrap();
    let o = Command::new("python3").arg("-I").arg(&script).arg(&old).arg(&dir).output().unwrap();
    let said = String::from_utf8_lossy(&o.stdout).into_owned();
    assert!(o.status.code() == Some(1) && said.contains("Assets:Coins BTC: OLD 0.5, NEW 0, difference -0.5\n"), "{said}{}", err(&o));
    // Given a directory that is not abo's books: said in a line.
    let o = Command::new("python3").arg("-I").arg(&script).arg(&old).arg(dir.join("journal")).output().unwrap();
    assert!(o.status.code() == Some(1) && err(&o).lines().count() == 1 && err(&o).contains("without abo.toml"), "{}", err(&o));
}

/// An indented `; type:L` a blank line below a declaration: tidy took the
/// blank line out, hledger then typed the account above it L, and tidy
/// committed that.
#[test]
fn an_indented_comment_line_in_accounts_journal_is_refused() {
    let dir = books("indented-note", &[]);
    std::fs::write(dir.join("journal/accounts.journal"), read(&dir, "journal/accounts.journal").replace("account Expenses:General\n", "account Expenses:General\n\n  ; type:L\n")).unwrap();
    by_hand(&dir, "Note");
    let was = read(&dir, "journal/accounts.journal");
    refused(&dir, &["check"], "journal/accounts.journal:");
    refused(&dir, &["tidy"], "an indented comment line");
    assert_eq!(read(&dir, "journal/accounts.journal"), was);
}

/// An indented note at the top of accounts.journal: `account add` wrote it
/// under the new account, which hledger then gave its tags.
#[test]
fn an_indented_comment_line_at_the_top_of_accounts_journal_is_refused() {
    let dir = books("indented-top", &[]);
    std::fs::write(dir.join("journal/accounts.journal"), format!("  ; type:L\n{}", read(&dir, "journal/accounts.journal"))).unwrap();
    by_hand(&dir, "Note");
    let was = read(&dir, "journal/accounts.journal");
    refused(&dir, &["account", "add", "Assets:Alpha"], "journal/accounts.journal:1: an indented comment line");
    assert_eq!(read(&dir, "journal/accounts.journal"), was);
}

/// A declaration written twice, each with a note on its line: tidy kept
/// one note and dropped the other.
#[test]
fn a_declaration_written_twice_is_refused() {
    let dir = books("decl-twice", &[]);
    let a = read(&dir, "journal/accounts.journal").replace("account Assets:Bank\n", "account Assets:Bank  ; PostFinance\n");
    std::fs::write(dir.join("journal/accounts.journal"), format!("{a}account Assets:Bank  ; the main one\n")).unwrap();
    by_hand(&dir, "Twice");
    let was = read(&dir, "journal/accounts.journal");
    refused(&dir, &["tidy"], "account Assets:Bank is declared a second time");
    assert_eq!(read(&dir, "journal/accounts.journal"), was);
}

/// The company's currency written `"EUR "` by hand: check offered `abo
/// commodity add EUR  <places>`, which is refused, and not to set it.
#[test]
fn a_currency_written_with_a_space_is_offered_set_as_its_code() {
    for (n, c) in [("after", "EUR "), ("before", " eur")] {
        let dir = books(&format!("currency-space-{n}"), &[]);
        std::fs::write(dir.join("abo.toml"), read(&dir, "abo.toml").replace("currency = \"EUR\"", &format!("currency = \"{c}\""))).unwrap();
        by_hand(&dir, "Currency");
        // A setting abo wrote, changed by hand: put back (§8, P3).
        let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
        assert!(said.contains("abo restore") && !said.contains("commodity add"), "{said}");
        // In books from before, with nothing to put back: set as its code.
        from_before(&dir);
        let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
        assert!(said.contains("`abo config set company.currency EUR`") && !said.contains("commodity add"), "{said}");
        ok(&dir, &["config", "set", "company.currency", "EUR"]);
        ok(&dir, &["check"]);
    }
}

/// A unit cost written by hand, `@ 0.9213 EUR`, multiplied out to more
/// places than EUR's: refused by I-K1, where hledger reads it exactly. It
/// is taken now, as hledger reads it; written against whole cents, the
/// fraction of a cent left over is refused by I-E1 with the posting that
/// balances it offered, which books. A posting left out beside it is
/// worked out to EUR's places, and refused alike (round 7).
#[test]
fn a_unit_cost_is_multiplied_out_exactly() {
    let dir = books("unit-cost-exact", &[]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "Buy USD", "Assets:Bank 1234.57 USD @ 0.9213 EUR", "Equity:Opening -1137.409341"]);
    let j = read(&dir, "journal/2026.journal");
    assert!(j.contains("1234.57 USD @@ 1137.409341 EUR") && j.contains("-1137.409341 EUR"), "{j}");
    // Left out, what balances it is worked out to EUR's places (I-K1), and
    // refused as typed so.
    refused(&dir, &["post", "--date", "2026-03-01", "--desc", "Buy USD", "Assets:Bank 1234.57 USD @ 0.9213 EUR", "Equity:Opening"], "the postings come to -0.000659 EUR");
    ok(&dir, &["account", "add", "Assets:Wise"]);
    let typed = ["post", "--date", "2026-03-02", "--desc", "Buy USD", "Assets:Wise 1234.57 USD @ 0.9213 EUR", "Assets:Bank -1137.41"];
    let said = refused(&dir, &typed, "I-E1");
    assert!(said.contains("the postings come to -0.000659 EUR") && said.contains("'Expenses:ExchangeLosses 0.000659 EUR'"), "{said}");
    assert!(said.contains("`abo account add Expenses:ExchangeLosses`, then `abo post"), "{said}");
    ok(&dir, &["account", "add", "Expenses:ExchangeLosses"]);
    let said = refused(&dir, &typed, "I-E1");
    assert!(said.contains("Try:\n  `abo post --date 2026-03-02 --desc 'Buy USD' 'Assets:Wise 1234.57 USD @ 0.9213 EUR' 'Assets:Bank -1137.41' 'Expenses:ExchangeLosses 0.000659 EUR'`"), "{said}");
    ok(&dir, &[&typed[..], &["Expenses:ExchangeLosses 0.000659 EUR"]].concat());
    assert!(read(&dir, "journal/2026.journal").contains("Expenses:ExchangeLosses                     0.000659 EUR"), "{}", read(&dir, "journal/2026.journal"));
    // Paid more than whole cents: a gain.
    let said = refused(&dir, &["post", "--date", "2026-03-03", "--desc", "Buy USD", "Assets:Wise 1234.57 USD @ 0.9213 EUR", "Assets:Bank -1137.40"], "I-E1");
    assert!(said.contains("'Income:ExchangeGains -0.009341 EUR'"), "{said}");
    // More than 8 places, multiplied out: refused.
    refused(&dir, &["post", "--date", "2026-03-03", "--desc", "x", "Assets:Wise 1.001 USD @ 0.92131234 EUR", "Assets:Bank"], "I-K1");
    ok(&dir, &["check"]);
}

/// An amount with more places than its commodity's is held as given:
/// shown rounded half away from nought in a report, and written in the
/// journal with every digit it has (I-K1).
#[test]
fn an_amount_past_its_places_is_shown_rounded_and_written_exactly() {
    let dir = books("past-places", &[]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "x", "Assets:Bank 10.005", "Equity:Opening"]);
    let j = read(&dir, "journal/2026.journal");
    assert!(j.contains(" 10.005 EUR\n") && j.contains("-10.005 EUR\n"), "{j}");
    let bs = ok(&dir, &["bs"]);
    assert!(bs.contains("10.01 EUR") && !bs.contains("10.005"), "{bs}");
    ok(&dir, &["tidy"]);
    assert_eq!(read(&dir, "journal/2026.journal"), j);
    ok(&dir, &["check"]);
}

/// A supplier's credit after a bill's due date: IMPORT's set-off reverted
/// the bill and booked it again with its due date, which I-B3 refused as
/// before its new date. It is a write-off of part now, and the bill keeps
/// its date and due date.
#[test]
fn a_credit_after_the_due_date_writes_off_part_of_a_bill() {
    let dir = books("credit-after-due", &["--vat", "none"]);
    let b = entry(&dir, &["bill", "--date", "2027-01-10", "--due", "2027-02-10", "--desc", "Hosting", "Expenses:General 100", "Liabilities:Payable"]);
    ok(&dir, &["write-off", &b, "--amount", "30", "--to", "Expenses:General", "--date", "2027-03-01"]);
    let bills = ok(&dir, &["bills"]);
    assert!(bills.contains("due 2027-02-10") && bills.contains("70.00 EUR open"), "{bills}");
    refused(&dir, &["write-off", &b, "--amount", "80", "--to", "Expenses:General"], "I-P2");
}

/// A supplier's credit after a bill was paid in part: IMPORT's set-off
/// reverted the bill, which I-R3 refused while a payment stood. It is a
/// write-off of part now, and the payment stands.
#[test]
fn a_credit_after_a_payment_writes_off_part_of_a_bill() {
    let dir = books("credit-after-payment", &["--vat", "none"]);
    let b = entry(&dir, &["bill", "--date", "2027-01-10", "--desc", "Hosting", "Expenses:General 100", "Liabilities:Payable"]);
    ok(&dir, &["pay", &b, "--amount", "20", "--date", "2027-01-20"]);
    ok(&dir, &["write-off", &b, "--amount", "30.00 EUR", "--to", "Expenses:General", "--date", "2027-02-01"]);
    assert!(ok(&dir, &["bills"]).contains("50.00 EUR open"), "{}", ok(&dir, &["bills"]));
    let paid = ok(&dir, &["pay", &b, "--date", "2027-02-10"]);
    assert!(paid.contains("Paid 50.00 EUR"), "{paid}");
}

/// A supplier's credit against a bill under effective VAT: the write-off
/// took it all from the expense, and the input VAT the bill booked was
/// reclaimed whole. As a credit it takes back VAT in proportion, and
/// credits of the whole take it back exactly, in thirds too (N3).
#[test]
fn a_credit_takes_back_its_share_of_vat() {
    let dir = books("credit-vat", &["--vat", "effective", "--vat-input", "Assets:VAT:Input", "--vat-output", "Liabilities:VAT:Output", "--sales-rate", "10"]);
    let b = entry(&dir, &["bill", "--date", "2027-01-10", "--desc", "Hosting", "Expenses:General 100", "Assets:VAT:Input 10", "Liabilities:Payable"]);
    ok(&dir, &["write-off", &b, "--amount", "55", "--credit", "--to", "Expenses:General", "--date", "2027-01-15"]);
    let j = read(&dir, "journal/2027.journal");
    assert!(j.contains("Expenses:General                              -50.00 EUR") && j.contains("Assets:VAT:Input                               -5.00 EUR"), "{j}");
    // Without --credit, as before: no VAT moves.
    refused(&dir, &["write-off", &b, "--amount", "5", "--to", "Assets:VAT:Input"], "");
    let c = entry(&dir, &["bill", "--date", "2027-01-11", "--desc", "Paper", "Expenses:General 1.00", "Assets:VAT:Input 0.10", "Liabilities:Payable"]);
    for d in ["2027-01-16", "2027-01-17"] {
        ok(&dir, &["write-off", &c, "--amount", "0.37", "--credit", "--to", "Expenses:General", "--date", d]);
    }
    ok(&dir, &["write-off", &c, "--credit", "--to", "Expenses:General", "--date", "2027-01-18"]);
    let left = ok(&dir, &["balance", "Assets:VAT:Input"]);
    assert!(left.contains("5.00 EUR"), "{left}");
}

/// A bill in USD booked with no cost and paid in EUR, then a price added
/// on the bill's day: the payment realised a difference the price made up,
/// as the bill was valued at the latest price by its day. The bill is booked
/// at its day's price now, and a price added later changes nothing.
#[test]
fn a_price_added_later_changes_nothing_a_bill_was_booked_at() {
    let dir = books("bill-at-days-price", &["--vat", "none"]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["account", "add", "Liabilities:Payable:USD"]);
    ok(&dir, &["account", "add", "Expenses:ExchangeLosses"]);
    ok(&dir, &["price", "add", "2027-03-10", "USD", "0.80", "EUR"]);
    let b = entry(&dir, &["bill", "--date", "2027-03-20", "--desc", "Hosting", "Expenses:General 100 USD", "Liabilities:Payable:USD"]);
    assert!(read(&dir, "journal/2027.journal").contains("-100.00 USD @@ 80.00 EUR"), "{}", read(&dir, "journal/2027.journal"));
    ok(&dir, &["pay", &b, "--cost", "90 EUR", "--date", "2027-03-25"]);
    let before = ok(&dir, &["pl"]);
    ok(&dir, &["price", "add", "2027-03-20", "USD", "0.85", "EUR"]);
    let after = ok(&dir, &["pl"]);
    assert!(before == after && !after.contains("realised"), "{before}\n{after}");
}

/// A bill in USD paid from a wallet in USDC, at a cost in USDC, with no
/// price of either: the USDC went out at its cost and the bill at its own,
/// and the difference between them was nowhere, the balance sheet off by it.
#[test]
fn a_bill_paid_in_another_commodity_realises_what_it_cost_more() {
    let dir = books("bill-paid-in-usdc", &["--vat", "none"]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["commodity", "add", "USDC", "6"]);
    ok(&dir, &["account", "add", "Assets:Wallet"]);
    ok(&dir, &["account", "add", "Expenses:Travel"]);
    ok(&dir, &["post", "--date", "2027-01-01", "--desc", "capital", "Assets:Bank 1000.00", "Equity:Opening"]);
    ok(&dir, &["post", "--date", "2027-01-02", "--desc", "buy USDC", "Assets:Wallet 500.000000 USDC @@ 460.00 EUR", "Assets:Bank"]);
    let b = entry(&dir, &["bill", "--date", "2027-01-03", "--desc", "Confco", "Expenses:Travel 500.00 USD @@ 455.00 EUR", "Liabilities:Payable -500.00 USD @@ 455.00 EUR"]);
    ok(&dir, &["pay", &b, "--from", "Assets:Wallet", "--cost", "500.000000 USDC", "--date", "2027-01-04"]);
    let bs = ok(&dir, &["bs"]);
    assert!(bs.lines().any(|l| l.contains("Difference") && l.trim_end().ends_with(" 0.00 EUR")), "{bs}");
    let pl = ok(&dir, &["pl"]);
    assert!(pl.lines().any(|l| l.contains("realised") && l.contains("-5.00 EUR")), "{pl}");
}

/// An external invoice's postings changed by hand and committed: check
/// said nothing, as abo compared only its own invoices' .json.
#[test]
fn an_external_invoices_postings_changed_by_hand_are_put_back() {
    let dir = books("external-edited", &[]);
    ok(&dir, &["book-invoice", "--number", "EXT-1", "--desc", "Consulting", "--date", "2027-01-02", "Assets:Receivable 1200", "Income:Sales"]);
    let j = read(&dir, "journal/2027.journal");
    std::fs::write(dir.join("journal/2027.journal"), j.replace("1200.00 EUR", "1100.00 EUR")).unwrap();
    by_hand(&dir, "hand edit of an issued invoice");
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains("entry 1, \"Consulting\" on 2027-01-02, which abo's last commit holds, was changed by hand: its postings or tags") && said.contains("`abo restore`"), "{said}");
    refused(&dir, &["tidy"], "`abo restore`");
    ok(&dir, &["restore"]);
    assert_eq!(read(&dir, "journal/2027.journal"), j);
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// An entry in the closed period changed by hand and committed: abo's next
/// command went ahead, moved refs/abo/last onto the change, and check then
/// said nothing.
#[test]
fn a_closed_entry_changed_by_hand_holds_every_change_up() {
    let dir = books("closed-amount", &[]);
    ok(&dir, &["post", "--date", "2027-01-10", "--desc", "Capital", "Assets:Bank 1000", "Equity:Opening"]);
    ok(&dir, &["post", "--date", "2027-01-12", "--desc", "Pens", "Expenses:General 5", "Assets:Bank"]);
    close(&dir, "2027-01-31");
    let last = || String::from_utf8_lossy(&Command::new("git").args(["rev-parse", "refs/abo/last"]).current_dir(&dir).output().unwrap().stdout).into_owned();
    let before = last();
    std::fs::write(dir.join("journal/2027.journal"), read(&dir, "journal/2027.journal").replace(" 5.00 EUR", " 50.00 EUR").replace(" -5.00 EUR", " -50.00 EUR")).unwrap();
    by_hand(&dir, "fix amount");
    refused(&dir, &["post", "--date", "2027-02-07", "--desc", "Ink", "Expenses:General 2", "Assets:Bank"], "entry 2, \"Pens\" on 2027-01-12, which abo's last commit holds, was changed by hand");
    refused(&dir, &["tidy"], "`abo restore`");
    assert_eq!(last(), before);
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains("entry 2, \"Pens\"") && said.contains("`abo restore`"), "{said}");
}

/// A document squashed out of abo's commit by hand: abo's next command
/// moved refs/abo/last past it, and what would have put it back was gone;
/// one not committed held nothing up.
#[test]
fn a_document_squashed_out_holds_every_change_up() {
    let dir = books("squashed-doc", &[]);
    let pdf = dir.with_extension("scan.pdf");
    std::fs::write(&pdf, b"%PDF-1.4\n% scan\n%%EOF\n").unwrap();
    ok(&dir, &["bill", "--scan", pdf.to_str().unwrap(), "--issuer", "Papier", "--desc", "Paper", "--date", "2027-03-01", "Expenses:General 10", "Liabilities:Payable"]);
    let kept = String::from_utf8_lossy(&Command::new("git").args(["ls-files", "bills"]).current_dir(&dir).output().unwrap().stdout).into_owned();
    let f = kept.lines().find(|l| l.ends_with(".pdf")).unwrap().to_string();
    git(&dir, &["rm", "-q", "--cached", &f]);
    git(&dir, &["commit", "-q", "--amend", "--no-edit"]);
    // On disk, not committed: no clone holds it.
    refused(&dir, &["post", "--date", "2027-03-06", "--desc", "Ink", "Expenses:General 2", "Assets:Bank"], &format!("{f}: not committed"));
    std::fs::remove_file(dir.join(&f)).unwrap();
    refused(&dir, &["post", "--date", "2027-03-06", "--desc", "Ink", "Expenses:General 2", "Assets:Bank"], &format!("{f}: a document abo's last commit holds, taken out by hand"));
    ok(&dir, &["restore"]);
    assert!(dir.join(&f).is_file() && ok(&dir, &["check"]).contains("No problems"));
    ok(&dir, &["post", "--date", "2027-03-06", "--desc", "Ink", "Expenses:General 2", "Assets:Bank"]);
}

/// Two copies of the books, each with its own changes of abo's, merged:
/// `git merge -X theirs` and `-X ours`.
fn merged(name: &str, side: &str) -> PathBuf {
    let dir = books(name, &[]);
    let other = dir.with_extension("clone");
    let _ = std::fs::remove_dir_all(&other);
    copy_dir(&dir, &other);
    invoice(&other, "2027-0001", "2027-02-01", "100");
    invoice(&dir, "2027-0001", "2027-02-02", "50");
    git(&dir, &["fetch", "-q", other.to_str().unwrap(), "HEAD:theirs"]);
    let _ = Command::new("git").args(["merge", "-q", "-X", side, "--no-edit", "theirs"]).current_dir(&dir).output();
    git(&dir, &["checkout", "-q", &format!("--{side}"), "."]);
    git(&dir, &["add", "-A"]);
    let _ = Command::new("git").args(["commit", "-qm", "merge"]).current_dir(&dir).output();
    dir
}

/// Two copies each issued invoice 2027-0001, merged taking theirs: each
/// copy's advice put back its own, and the other's then the other's.
#[test]
fn two_copies_merged_are_put_back_to_one_line() {
    let dir = merged("merged-theirs", "theirs");
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains("the books are on two lines of history") && said.contains("`abo restore` does not mend it") && !said.contains("To mend them, first:\n  `abo restore`"), "{said}");
    refused(&dir, &["restore"], "the books are on two lines of history");
    // As it says: back to this copy's line, the other's changes made again.
    let own = said.split("git reset --hard ").nth(1).and_then(|r| r.split([',', ' ']).next()).unwrap().to_string();
    git(&dir, &["reset", "-q", "--hard", &own]);
    assert!(ok(&dir, &["check"]).contains("No problems"));
    invoice(&dir, "2027-0002", "2027-02-02", "100");
}

/// The same, merged keeping ours: check said nothing, as no file abo
/// writes had changed by a commit git's history showed.
#[test]
fn two_copies_merged_keeping_ours_are_said() {
    let dir = merged("merged-ours", "ours");
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains("the books are on two lines of history"), "{said}");
    refused(&dir, &["tidy"], "the books are on two lines of history");
    refused(&dir, &["invoice", "--to", "D", "--item", "1|40|w", "--date", "2027-03-04"], "the books are on two lines of history");
}

/// `abo restore` puts back an entry redated by hand into the closed period,
/// and the next booking goes ahead.
#[test]
fn restore_puts_back_a_closed_entry_redated_by_hand() {
    let dir = books("restore-redated", &[]);
    ok(&dir, &["post", "--date", "2027-01-10", "--desc", "Capital", "Assets:Bank 1000", "Equity:Opening"]);
    ok(&dir, &["post", "--date", "2027-02-05", "--desc", "Pens", "Expenses:General 5", "Assets:Bank"]);
    close(&dir, "2027-01-31");
    let j = read(&dir, "journal/2027.journal");
    std::fs::write(dir.join("journal/2027.journal"), j.replace("2027-02-05 Pens", "2027-01-20 Pens")).unwrap();
    by_hand(&dir, "fix date");
    refused(&dir, &["post", "--date", "2027-02-07", "--desc", "Ink", "Expenses:General 2", "Assets:Bank"], "it is dated 2027-01-20, where it held 2027-02-05");
    let said = ok(&dir, &["restore"]);
    assert!(said.contains("entry 2, \"Pens\" on 2027-02-05") && said.contains("Committed"), "{said}");
    assert_eq!(read(&dir, "journal/2027.journal"), j);
    refused(&dir, &["restore"], "there is nothing to put back");
    refused(&dir, &["undo"], "does not take it back");
    assert_eq!(entry(&dir, &["post", "--date", "2027-02-07", "--desc", "Ink", "Expenses:General 2", "Assets:Bank"]), "3");
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

// ---- found by the careless-user swarm on bd8868d (round 4) ----

/// The id of abo's last commit, or nothing.
fn abo_last(dir: &Path) -> String {
    String::from_utf8_lossy(&Command::new("git").args(["rev-parse", "refs/abo/last"]).current_dir(dir).output().unwrap().stdout).trim().to_string()
}

/// An entry without an id typed by hand into the closed period: said as
/// one tidy refuses, not as abo's, and `abo restore` had nothing to put
/// back (MODEL §8, P2).
#[test]
fn a_hand_entry_in_the_closed_period_is_taken_out_by_restore() {
    let dir = books("r4-closed-hand", &[]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Capital", "Assets:Bank 100", "Equity:Opening"]);
    close(&dir, "2027-03-31");
    let j = read(&dir, "journal/2027.journal");
    std::fs::write(dir.join("journal/2027.journal"), format!("{j}\n2027-03-01 Backdated\n    Expenses:General   5.00 EUR\n    Assets:Bank\n")).unwrap();
    by_hand(&dir, "backdated");
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains("\"2027-03-01 Backdated\", an entry typed by hand in the period abo's last commit holds closed through 2027-03-31") && said.contains("`abo restore`"), "{said}");
    refused(&dir, &["tidy"], "`abo restore`");
    ok(&dir, &["restore"]);
    assert_eq!(read(&dir, "journal/2027.journal"), j);
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// abo.toml, which abo alone writes, made unreadable by hand and
/// committed: `abo restore` refused, as the books could not be read.
#[test]
fn restore_puts_back_a_file_of_abos_that_cannot_be_read() {
    let dir = books("r4-toml", &[]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Capital", "Assets:Bank 100", "Equity:Opening"]);
    let toml = read(&dir, "abo.toml");
    std::fs::write(dir.join("abo.toml"), toml.replace("[invoice]\n", "[invoice]\nterms_dayz = 3\n")).unwrap();
    let j = read(&dir, "journal/2027.journal");
    std::fs::write(dir.join("journal/2027.journal"), j.replace("100.00 EUR", "1OO.00 EUR")).unwrap();
    by_hand(&dir, "typos");
    refused(&dir, &["check"], "`abo restore` puts it back");
    let said = ok(&dir, &["restore"]);
    assert!(said.contains("abo.toml") && said.contains("entry 1"), "{said}");
    assert_eq!(read(&dir, "abo.toml"), toml);
    assert_eq!(read(&dir, "journal/2027.journal"), j);
    assert!(ok(&dir, &["check"]).contains("No problems"));
    // A hand entry that cannot be read besides: said, and nothing written.
    std::fs::write(dir.join("abo.toml"), toml.replace("[invoice]\n", "[invoice]\nterms_dayz = 3\n")).unwrap();
    std::fs::write(dir.join("journal/2027.journal"), format!("{j}\n2027-02-01 Hand\n    Expenses:General   five EUR\n    Assets:Bank\n")).unwrap();
    by_hand(&dir, "typos");
    refused(&dir, &["restore"], "the books still cannot be read");
    assert!(read(&dir, "abo.toml").contains("terms_dayz"));
}

/// A note holding `id:` on an entry of abo's: accepted, where hledger then
/// read two entries of id 2. Said at its line; since Redesign A a note in
/// abo's entry is also a protected difference, which restore takes out.
#[test]
fn a_tag_of_abos_own_in_a_note_on_abos_entry_is_a_problem() {
    let dir = books("r4-idnote", &[]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Capital", "Assets:Bank 100", "Equity:Opening"]);
    std::fs::write(dir.join("journal/2027.journal"), read(&dir, "journal/2027.journal").replace("2027-01-05 Capital\n", "2027-01-05 Capital  ; see id: 2\n")).unwrap();
    by_hand(&dir, "note");
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains("journal/2027.journal:1: a note holds `id:`, a tag of abo's own"), "{said}");
    refused(&dir, &["post", "--date", "2027-01-06", "--desc", "Pens", "Expenses:General 1", "Assets:Bank"], "`abo restore`");
    refused(&dir, &["tidy"], "`abo restore`");
    ok(&dir, &["restore"]);
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// A `type:` tag in a declaration's note: the books could not be read, and
/// no report ran (MODEL §2.11: a problem at its line).
#[test]
fn a_type_tag_on_a_declaration_leaves_the_books_read() {
    let dir = books("r4-type", &[]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Capital", "Assets:Bank 100", "Equity:Opening"]);
    std::fs::write(dir.join("journal/accounts.journal"), read(&dir, "journal/accounts.journal").replace("account Expenses:General\n", "account Expenses:General  ; type: A\n")).unwrap();
    by_hand(&dir, "type");
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains("Expenses:General is given a type by its `type:` tag") && said.contains("taken out by hand"), "{said}");
    assert!(ok(&dir, &["bs"]).contains("Assets:Bank"));
    refused(&dir, &["post", "--date", "2027-01-06", "--desc", "Pens", "Expenses:General 1", "Assets:Bank"], "`type:` tag");
}

/// A copy reset onto the other copy's line: restore wrote this copy's
/// entry over the other's invoice, left its files, then held them up.
#[test]
fn a_copy_reset_onto_anothers_line_is_two_lines() {
    let dir = books("r4-reset-other", &[]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Capital", "Assets:Bank 100", "Equity:Opening"]);
    let other = dir.with_extension("clone");
    let _ = std::fs::remove_dir_all(&other);
    copy_dir(&dir, &other);
    invoice(&other, "2027-0001", "2027-03-01", "50");
    ok(&dir, &["post", "--date", "2027-03-02", "--desc", "Pens", "Expenses:General 5", "Assets:Bank"]);
    git(&dir, &["fetch", "-q", other.to_str().unwrap(), "HEAD:theirs"]);
    git(&dir, &["reset", "-q", "--hard", "theirs"]);
    let was = read(&dir, "journal/2027.journal");
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    let last = git_out(&dir, &["rev-parse", "--short", "refs/abo/last"]);
    assert!(said.contains("the books are on two lines of history") && said.contains(&format!("git reset --hard {}", last.trim())), "{said}");
    refused(&dir, &["restore"], "the books are on two lines of history");
    assert_eq!(read(&dir, "journal/2027.journal"), was);
    git(&dir, &["reset", "-q", "--hard", "refs/abo/last"]);
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// A branch's commit of abo's, its branch checked out away from: restore
/// booked it again on the other, and the merge P4 advised then booked it
/// twice. HEAD behind abo's last commit is moved forward to it.
#[test]
fn a_branch_checked_out_behind_abos_last_commit_is_moved_forward() {
    let dir = books("r4-branch", &[]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Capital", "Assets:Bank 100", "Equity:Opening"]);
    let main = String::from_utf8_lossy(&Command::new("git").args(["branch", "--show-current"]).current_dir(&dir).output().unwrap().stdout).trim().to_string();
    git(&dir, &["checkout", "-qb", "side"]);
    ok(&dir, &["post", "--date", "2027-03-05", "--desc", "Side", "Expenses:General 2", "Assets:Bank"]);
    git(&dir, &["checkout", "-q", &main]);
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains("is behind abo's last commit") && said.contains("`abo restore`"), "{said}");
    refused(&dir, &["post", "--date", "2027-03-06", "--desc", "Ink", "Expenses:General 1", "Assets:Bank"], "is behind abo's last commit");
    ok(&dir, &["restore"]);
    let head = String::from_utf8_lossy(&Command::new("git").args(["rev-parse", "HEAD"]).current_dir(&dir).output().unwrap().stdout).trim().to_string();
    assert_eq!(head, abo_last(&dir));
    git(&dir, &["merge", "-q", "--no-edit", "side"]);
    assert!(ok(&dir, &["check"]).contains("No problems"));
    assert_eq!(read(&dir, "journal/2027.journal").matches("Side").count(), 1);
}

/// Two copies each booked id 2, merged keeping both sides: said as two
/// entries of one id, which cannot be read, not as two lines.
#[test]
fn a_merge_keeping_both_sides_is_said_as_two_lines() {
    let dir = books("r4-both-sides", &[]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Capital", "Assets:Bank 100", "Equity:Opening"]);
    let other = dir.with_extension("clone");
    let _ = std::fs::remove_dir_all(&other);
    copy_dir(&dir, &other);
    ok(&other, &["post", "--date", "2027-03-01", "--desc", "FromA", "Expenses:General 2", "Assets:Bank"]);
    ok(&dir, &["post", "--date", "2027-03-02", "--desc", "FromB", "Expenses:General 3", "Assets:Bank"]);
    git(&dir, &["fetch", "-q", other.to_str().unwrap(), "HEAD:theirs"]);
    let _ = Command::new("git").args(["merge", "-q", "--no-edit", "theirs"]).current_dir(&dir).output();
    let j = read(&dir, "journal/2027.journal");
    let kept: String = j.lines().filter(|l| !l.starts_with("<<<<<<<") && !l.starts_with("=======") && !l.starts_with(">>>>>>>")).map(|l| format!("{l}\n")).collect();
    std::fs::write(dir.join("journal/2027.journal"), kept).unwrap();
    git(&dir, &["add", "-A"]);
    by_hand(&dir, "merged");
    let said = refused(&dir, &["check"], "the books are on two lines of history");
    assert!(!said.contains("two entries have id"), "{said}");
    refused(&dir, &["restore"], "the books are on two lines of history");
}

/// A comment's text edited by hand: held every change up as a protected
/// difference, where MODEL §2.10 then expected such an edit. Since
/// Redesign A a comment's text is abo's, as every line of its entry:
/// edited or taken out by hand, restore puts the entry back whole, and
/// names the hand commit (MODEL §8, P2, P3).
#[test]
fn a_comments_text_edited_by_hand_is_put_back() {
    let dir = books("r4-comment", &[]);
    ok(&dir, &["bill", "--date", "2027-01-05", "--desc", "Paper", "Expenses:General=100.00", "Liabilities:Payable=-100.00"]);
    ok(&dir, &["comment", "1", "Check the paper"]);
    let j = read(&dir, "journal/2027.journal");
    std::fs::write(dir.join("journal/2027.journal"), j.replace("Check the paper\n", "Check the paper, it was thin\n")).unwrap();
    by_hand(&dir, "my comment");
    let hand = git_out(&dir, &["rev-parse", "--short", "HEAD"]).trim().to_string();
    let said = checked(&dir);
    assert!(said.contains("entry 1, \"Paper\" on 2027-01-05, which abo's last commit holds, was changed by hand") && said.contains(&format!("; changed by hand in {hand}")) && said.contains("`abo restore`"), "{said}");
    refused(&dir, &["post", "--date", "2027-01-06", "--desc", "Pens", "Expenses:General 1", "Assets:Bank"], "abo restore");
    let said = ok(&dir, &["restore"]);
    assert!(said.contains(&format!("`git show {hand}` shows what was taken out")), "{said}");
    assert_eq!(read(&dir, "journal/2027.journal"), j);
    assert!(ok(&dir, &["check"]).contains("No problems"));
    // A comment taken out by hand: put back.
    std::fs::write(dir.join("journal/2027.journal"), j.replace(&signed(&j, "    ; comment: 1\n    ;   Check the paper\n"), "")).unwrap();
    by_hand(&dir, "no comment");
    refused(&dir, &["tidy"], "entry 1, \"Paper\" on 2027-01-05, which abo's last commit holds, was changed by hand");
    ok(&dir, &["restore"]);
    assert_eq!(read(&dir, "journal/2027.journal"), j);
}

/// compare-books passed an invoice booked to the wrong customer: the
/// customers' accounts aliased into one receivable, it compared the merged
/// account alone. `--partner OLD=ID` compares what each partner owes.
#[test]
fn compare_books_names_an_invoice_booked_to_the_wrong_partner() {
    if Command::new("python3").arg("--version").output().is_err() {
        eprintln!("python3 is not there: compare-books not run");
        return;
    }
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/compare-books.py");
    let old = std::env::temp_dir().join(format!("abo-reg-compare-partner-{}.journal", std::process::id()));
    std::fs::write(&old, "2027-01-10 Globex  ; inv:2027-001\n    Assets:Receivables:Globex  EUR 100.00\n    Income:Sales\n").unwrap();
    for (name, to, code) in [("compare-partner-wrong", "initech", 1), ("compare-partner-right", "globex", 0)] {
        let dir = books(name, &[]);
        ok(&dir, &["partner", "add", "globex", "--name", "Globex", "--ni"]);
        ok(&dir, &["partner", "add", "initech", "--name", "Initech", "--ni"]);
        ok(&dir, &["book-invoice", "--number", "2027-001", "--date", "2027-01-10", "--desc", "Services", "--partner", to, "Assets:Receivable 100.00", "Income:Sales -100.00"]);
        let o = Command::new("python3")
            .arg("-I")
            .arg(&script)
            .arg(&old)
            .arg(&dir)
            .args(["--alias", "Assets:Receivables:Globex=Assets:Receivable", "--partner", "Assets:Receivables:Globex=globex"])
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&o.stdout).into_owned();
        assert_eq!(o.status.code(), Some(code), "{said}{}", err(&o));
        assert_eq!(said.contains("2027-01-31 Assets:Receivables:Globex (partner globex) EUR: OLD 100.00, NEW 0, difference -100.00\n"), code == 1, "{said}");
    }
}

/// USD held, and a USD receivable owing, with no price: the balance sheet
/// valued both at one average of their costs, 850 each for 900 and 800,
/// where each keeps its own (G-H6).
#[test]
fn held_and_owing_are_valued_each_at_its_own_cost() {
    let dir = books("held-and-owing", &["--vat", "none"]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["account", "add", "Assets:Bank:USD"]);
    ok(&dir, &["book-invoice", "--number", "X-1", "--date", "2027-01-10", "--desc", "a", "Assets:Receivable 1000.00 USD @@ 900.00 EUR", "Income:Sales -900.00"]);
    ok(&dir, &["pay", "--number", "X-1", "--from", "Assets:Bank:USD", "--date", "2027-01-20"]);
    ok(&dir, &["book-invoice", "--number", "X-2", "--date", "2027-02-10", "--desc", "b", "Assets:Receivable 1000.00 USD @@ 800.00 EUR", "Income:Sales -800.00"]);
    let bs = ok(&dir, &["bs", "2027-02-28"]);
    let line = |a: &str| bs.lines().find(|l| l.contains(a)).unwrap_or_default().to_string();
    assert!(line("Assets:Bank:USD").contains("(900.00 EUR)") && line("Assets:Receivable:USD").contains("(800.00 EUR)"), "{bs}");
}

/// A credit on a USD bill whose VAT is on input VAT's account in USD,
/// `Assets:VAT:Input:USD`: nothing was taken back, unsaid, as VAT accounts
/// were matched by name alone. It takes back its share there, at its share
/// of the VAT's cost (N3; refused from round 4 to round 7).
#[test]
fn a_credit_on_vat_in_a_commodity_takes_it_back_there() {
    let dir = books("credit-vat-usd", &["--vat", "effective", "--vat-input", "Assets:VAT:Input", "--vat-output", "Liabilities:VAT:Output", "--sales-rate", "10"]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["price", "add", "2027-03-01", "USD", "0.9", "EUR"]);
    ok(&dir, &["bill", "--date", "2027-03-01", "--desc", "Local", "Expenses:General 100", "Assets:VAT:Input 10", "Liabilities:Payable"]);
    let b = entry(&dir, &["bill", "--date", "2027-03-05", "--desc", "Tool", "Expenses:General 100 USD", "Assets:VAT:Input 10 USD", "Liabilities:Payable"]);
    assert!(read(&dir, "journal/2027.journal").contains("Assets:VAT:Input:USD"));
    ok(&dir, &["write-off", &b, "--date", "2027-03-06", "--amount", "10", "--credit", "--to", "Expenses:General"]);
    let j = read(&dir, "journal/2027.journal").split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(j.contains("Assets:VAT:Input:USD -0.91 USD @@ 0.82 EUR"), "{j}");
}

/// A bill paid from input VAT's account in USD, `Assets:VAT:Input:USD`:
/// taken, where one from `Assets:VAT:Input` is refused (N3, N4).
#[test]
fn a_payment_from_input_vat_in_a_commodity_is_refused() {
    let dir = books("pay-from-vat-usd", &["--vat", "effective", "--vat-input", "Assets:VAT:Input", "--vat-output", "Liabilities:VAT:Output", "--sales-rate", "10"]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["price", "add", "2027-03-01", "USD", "0.9", "EUR"]);
    ok(&dir, &["bill", "--date", "2027-03-01", "--desc", "Local", "Expenses:General 100", "Assets:VAT:Input 10", "Liabilities:Payable"]);
    let b = entry(&dir, &["bill", "--date", "2027-03-05", "--desc", "Tool", "Expenses:General 100 USD", "Assets:VAT:Input 10 USD", "Liabilities:Payable"]);
    let said = refused(&dir, &["pay", &b, "--date", "2027-03-06", "--amount", "10", "--from", "Assets:VAT:Input:USD"], "N4");
    assert!(said.contains("N3"), "{said}");
}

/// A USD bill with its VAT in USD, booked at its day's price and paid: a
/// price added later on its day changed what was realised, as the VAT
/// held was valued at the price where it was booked at its cost (G-H6).
#[test]
fn a_price_added_later_changes_nothing_a_bills_vat_realises() {
    let dir = books("bill-vat-at-cost", &["--vat", "effective", "--vat-input", "Assets:VAT:Input", "--vat-output", "Liabilities:VAT:Output", "--sales-rate", "10"]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["price", "add", "2027-03-01", "USD", "0.9", "EUR"]);
    let b = entry(&dir, &["bill", "--date", "2027-03-05", "--desc", "Tool", "Expenses:General 100 USD", "Assets:VAT:Input 10 USD", "Liabilities:Payable"]);
    ok(&dir, &["pay", &b, "--cost", "99 EUR", "--date", "2027-03-06"]);
    let before = ok(&dir, &["pl"]);
    ok(&dir, &["price", "add", "2027-03-05", "USD", "0.1", "EUR"]);
    let after = ok(&dir, &["pl"]);
    assert!(before == after && !after.contains("realised"), "{before}\n{after}");
}

/// A credit's credit note filed with it, `abo file --for` the write-off,
/// as IMPORT said: refused, as only bills and plain entries took a
/// document. A credit takes one, by `--document` or `--for` (G-B1).
#[test]
fn a_credit_takes_its_credit_note() {
    let dir = books("credit-note-filed", &["--vat", "effective", "--vat-input", "Assets:VAT:Input", "--vat-output", "Liabilities:VAT:Output", "--sales-rate", "20"]);
    let b = entry(&dir, &["bill", "--date", "2027-03-05", "--desc", "Laptop", "Expenses:General 1500.00", "Assets:VAT:Input 300.00", "Liabilities:Payable"]);
    let c = entry(&dir, &["write-off", &b, "--amount", "240.00", "--credit", "--to", "Expenses:General", "--date", "2027-03-25"]);
    let scan = dir.parent().unwrap().join("credit-note.pdf");
    std::fs::write(&scan, "%PDF-1.4\n% credit note\n%%EOF\n").unwrap();
    ok(&dir, &["file", "--date", "2027-03-25", "--issuer", "s", "--for", &c, &scan.to_string_lossy()]);
    // Another, filed first and taken by the write-off; a payment takes none.
    let path = file(&dir, "t", "2027-03-26");
    refused(&dir, &["write-off", &b, "--amount", "120.00", "--to", "Expenses:General", "--document", &path], "--credit");
    ok(&dir, &["write-off", &b, "--amount", "120.00", "--credit", "--to", "Expenses:General", "--document", &path]);
    let p = entry(&dir, &["pay", &b, "--from", "Assets:Bank", "--date", "2027-03-27"]);
    let receipt = dir.parent().unwrap().join("receipt.pdf");
    std::fs::write(&receipt, "%PDF-1.4\n% receipt\n%%EOF\n").unwrap();
    refused(&dir, &["file", "--date", "2027-03-27", "--issuer", "u", "--for", &p, &receipt.to_string_lossy()], "nor a credit");
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// An external invoice at a unit cost whose total has more places than
/// EUR's: the refusal offered an exchange posting, which I-I5 refuses. A
/// debt takes none: its cost is offered as the total its other side states.
#[test]
fn a_debt_at_a_unit_cost_is_offered_its_cost_as_a_total() {
    let dir = books("unit-cost-debt", &["--vat", "none"]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    let said = refused(&dir, &["book-invoice", "--number", "U-1", "--date", "2027-04-01", "--desc", "S", "Assets:Receivable 1234.57 USD @ 0.9213 EUR", "Income:Sales -1137.41"], "I-E1");
    assert!(said.contains("'Assets:Receivable 1234.57 USD @@ 1137.41 EUR'") && !said.contains("ExchangeLosses") && said.contains("Try:"), "{said}");
    let said = refused(&dir, &["bill", "--date", "2027-04-01", "--desc", "S", "Expenses:General 1234.57 USD @ 0.9213 EUR", "Liabilities:Payable -1137.41"], "I-E1");
    assert!(said.contains("'Expenses:General 1234.57 USD @@ 1137.41 EUR'") && !said.contains("ExchangeLosses"), "{said}");
    ok(&dir, &["book-invoice", "--number", "U-1", "--date", "2027-04-01", "--desc", "S", "Assets:Receivable 1234.57 USD @@ 1137.41 EUR", "Income:Sales -1137.41"]);
}

// ---- found by the careless-user swarm on 789148e (round 5) ----

/// A command of git's, its output.
fn git_out(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git").args(args).current_dir(dir).output().unwrap();
    assert!(o.status.success(), "git {args:?}: {}", err(&o));
    format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}

/// What `abo check` says, out and err.
fn checked(dir: &Path) -> String {
    let o = abo(dir, &["check"]);
    format!("{}{}", String::from_utf8_lossy(&o.stdout), err(&o))
}

/// A payment typed by hand with an id and `pays:`, and an entry with an id
/// alone: the first was taken as abo's payment and committed by abo's next
/// change; the second offered to tidy. Each is a protected difference,
/// which `abo restore` takes out (MODEL §8, P3).
#[test]
fn an_entry_with_an_id_abo_does_not_hold_added_by_hand_is_taken_out_by_restore() {
    let dir = books("r5-idhand", &["--vat", "none"]);
    let b = entry(&dir, &["bill", "--date", "2027-03-05", "--desc", "Hosting", "Expenses:General 100", "Liabilities:Payable"]);
    let j = read(&dir, "journal/2027.journal");
    for typed in [
        format!("\n2027-04-05 Pay Hosting\n    ; id: 2\n    ; pays: {b}\n    Liabilities:Payable:EUR   100.00 EUR\n    Assets:Bank  -100.00 EUR\n"),
        "\n2027-04-05 Tea\n    ; id: 2\n    Expenses:General   3.00 EUR\n    Assets:Cash  -3.00 EUR\n".to_string(),
    ] {
        std::fs::write(dir.join("journal/2027.journal"), format!("{j}{typed}")).unwrap();
        by_hand(&dir, "typed with an id");
        let said = checked(&dir);
        assert!(said.contains("an entry with id 2, which abo's last commit does not hold, added by hand") && !said.contains("`abo tidy` takes it in"), "{said}");
        refused(&dir, &["post", "--date", "2027-04-06", "--desc", "X", "Expenses:General 1", "Assets:Bank"], "`abo restore`");
        refused(&dir, &["tidy"], "`abo restore`");
        assert!(ok(&dir, &["bills"]).contains("open"));
        ok(&dir, &["restore"]);
        assert_eq!(read(&dir, "journal/2027.journal"), j);
        assert!(ok(&dir, &["check"]).contains("No problems"));
    }
}

/// An entry of abo's whose tags were garbled to name no kind, a `; bill:`
/// written twice or `; invoice:` added under it: the books could not be
/// read, and `abo restore` refused. A block with an id abo's last commit
/// holds is abo's, whatever its tags say: put back.
#[test]
fn restore_puts_back_an_entry_of_abos_whose_tags_name_no_kind() {
    let dir = books("r5-tags", &["--vat", "none"]);
    ok(&dir, &["bill", "--date", "2027-03-05", "--desc", "Hosting", "Expenses:General 100", "Liabilities:Payable"]);
    let j = read(&dir, "journal/2027.journal");
    for garbled in ["    ; bill:\n    ; bill:\n", "    ; bill:\n    ; invoice: 2027-0001\n"] {
        std::fs::write(dir.join("journal/2027.journal"), j.replace("    ; bill:\n", garbled)).unwrap();
        by_hand(&dir, "garbled");
        refused(&dir, &["check"], "`abo restore` puts it back");
        assert!(ok(&dir, &["restore"]).contains("entry 1"));
        assert_eq!(read(&dir, "journal/2027.journal"), j);
        assert!(ok(&dir, &["check"]).contains("No problems"));
    }
}

/// One copy: its commits pushed, HEAD reset back, a commit by hand, and
/// `abo restore`; then the remote, which holds abo's last commit, pulled.
/// The two met as two lines, and the replay abo advised booked the
/// invoice twice. The restore's commit descends from abo's last commit:
/// the copy pushes by fast-forward, and the pull brings nothing.
#[test]
fn a_restore_beside_abos_line_descends_from_abos_last_commit() {
    let dir = books("r5-restore-merge", &["--vat", "none"]);
    let origin = dir.parent().unwrap().join("origin.git");
    git(&dir, &["init", "-q", "--bare", &origin.to_string_lossy()]);
    git(&dir, &["remote", "add", "origin", &origin.to_string_lossy()]);
    ok(&dir, &["post", "--date", "2027-03-01", "--desc", "Pens", "Expenses:General 12.50", "Assets:Bank"]);
    invoice(&dir, "2027-0001", "2027-03-02", "100");
    git(&dir, &["push", "-q", "-u", "origin", "HEAD"]);
    git(&dir, &["reset", "-q", "--hard", "HEAD~1"]);
    let j = read(&dir, "journal/2027.journal");
    std::fs::write(dir.join("journal/2027.journal"), format!("{j}\n2027-03-07 Coffee\n    Expenses:General  3.00 EUR\n    Assets:Bank\n")).unwrap();
    by_hand(&dir, "coffee");
    let last = abo_last(&dir);
    ok(&dir, &["restore"]);
    assert_eq!(git_out(&dir, &["rev-list", "--parents", "-n", "1", "HEAD"]).split_whitespace().nth(2), Some(last.as_str()));
    ok(&dir, &["tidy"]);
    git(&dir, &["push", "-q"]);
    assert!(git_out(&dir, &["pull", "--ff-only"]).contains("up to date"));
    assert!(ok(&dir, &["check"]).contains("No problems"));
    assert_eq!(ok(&dir, &["invoices"]).matches("2027-0001").count(), 1);
}

/// The same on a branch, without a remote: a branch restored, then master
/// checked out: said as two lines, and the replay booked an entry twice.
/// master is now behind abo's last commit, and `abo restore` moves it on.
#[test]
fn a_branch_restored_then_left_is_behind_not_a_second_line() {
    let dir = books("r5-branch-back", &["--vat", "none"]);
    ok(&dir, &["post", "--date", "2027-03-01", "--desc", "Pens", "Expenses:General 12.50", "Assets:Bank"]);
    ok(&dir, &["post", "--date", "2027-03-02", "--desc", "Ink", "Expenses:General 7", "Assets:Bank"]);
    let master = git_out(&dir, &["rev-parse", "--abbrev-ref", "HEAD"]).trim().to_string();
    git(&dir, &["checkout", "-q", "-b", "old", "HEAD~1"]);
    let j = read(&dir, "journal/2027.journal");
    std::fs::write(dir.join("journal/2027.journal"), format!("{j}\n2027-03-05 Coffee\n    Expenses:General  3.00 EUR\n    Assets:Bank\n")).unwrap();
    by_hand(&dir, "coffee");
    ok(&dir, &["restore"]);
    git(&dir, &["checkout", "-q", &master]);
    let said = checked(&dir);
    assert!(said.contains("is behind abo's last commit") && !said.contains("two lines"), "{said}");
    ok(&dir, &["restore"]);
    ok(&dir, &["tidy"]);
    let entries = ok(&dir, &["entries"]);
    assert!(entries.matches("Ink").count() == 1 && entries.matches("Coffee").count() == 1, "{entries}");
}

/// A change by hand in the closed period, refused in one copy, pushed; a
/// clone took HEAD as abo's last commit, wrote, and the first pulled: the
/// change was taken in. A clone takes the latest commit of abo's in HEAD's
/// history, and compares the commits by hand after it (MODEL §8, P4).
#[test]
fn a_clone_compares_the_commits_by_hand_after_abos_latest() {
    let dir = books("r5-clone", &["--vat", "none"]);
    ok(&dir, &["post", "--date", "2027-01-10", "--desc", "Rent", "Expenses:General 1000", "Assets:Bank"]);
    close(&dir, "2027-01-31");
    std::fs::write(dir.join("journal/2027.journal"), read(&dir, "journal/2027.journal").replace("1000.00 EUR", "100.00 EUR")).unwrap();
    by_hand(&dir, "rent 100");
    let clone = dir.parent().unwrap().join("clone");
    git(dir.parent().unwrap(), &["clone", "-q", &dir.to_string_lossy(), &clone.to_string_lossy()]);
    git(&clone, &["config", "user.name", "b"]);
    git(&clone, &["config", "user.email", "b@example.invalid"]);
    assert!(checked(&clone).contains("which abo's last commit holds, was changed by hand"));
    refused(&clone, &["tidy"], "`abo restore`");
    refused(&clone, &["post", "--date", "2027-03-01", "--desc", "Paper", "Expenses:General 5", "Assets:Bank"], "`abo restore`");
    ok(&clone, &["restore"]);
    assert!(ok(&clone, &["register", "Expenses:General"]).contains("1000.00 EUR"));
}

/// Books at `name`, with an entry; a copy of them with an entry of its
/// own, fetched as `theirs`, and one more in the books: two lines.
fn two_copies(name: &str) -> PathBuf {
    let dir = books(name, &["--vat", "none"]);
    ok(&dir, &["post", "--date", "2027-03-01", "--desc", "Pens", "Expenses:General 12.50", "Assets:Bank"]);
    let other = dir.with_extension("other");
    let _ = std::fs::remove_dir_all(&other);
    copy_dir(&dir, &other);
    ok(&other, &["post", "--date", "2027-03-02", "--desc", "Ink", "Expenses:General 7", "Assets:Bank"]);
    ok(&dir, &["post", "--date", "2027-03-03", "--desc", "Paper", "Expenses:General 5", "Assets:Bank"]);
    git(&dir, &["fetch", "-q", other.to_str().unwrap(), "HEAD:theirs"]);
    dir
}

/// A clone of books whose HEAD is a merge of two lines of abo's,
/// committed with git's conflict markers: the clone took HEAD as abo's
/// last commit, and said the markers as text that cannot be read. It is
/// said as two lines, and no log is offered to replay.
#[test]
fn a_clone_of_a_merge_of_two_lines_is_said_as_two_lines() {
    let dir = two_copies("r5-clone-merge");
    let _ = Command::new("git").args(["merge", "-q", "--no-edit", "theirs"]).current_dir(&dir).output().unwrap();
    git(&dir, &["add", "-A"]);
    by_hand(&dir, "merged, markers and all");
    let clone = dir.parent().unwrap().join("clone-merge");
    git(dir.parent().unwrap(), &["clone", "-q", dir.to_str().unwrap(), clone.to_str().unwrap()]);
    let said = checked(&clone);
    assert!(said.contains("the books are on two lines of history") && said.contains("git reset --hard "), "{said}");
    assert!(!said.contains("git log --format=%B") && !said.contains("commands of its log"), "{said}");
}

/// Two lines with an entry typed by hand on HEAD's: `abo check` listed
/// "`abo tidy` takes it in as entry N" before the two lines, though nothing
/// runs until they are one. Two lines are said alone, and no log is
/// offered to replay.
#[test]
fn two_lines_are_said_alone() {
    let dir = two_copies("r5-lines-alone");
    git(&dir, &["reset", "-q", "--hard", "theirs"]);
    let j = read(&dir, "journal/2027.journal");
    std::fs::write(dir.join("journal/2027.journal"), format!("{j}\n2027-03-07 Coffee\n    Expenses:General  3.00 EUR\n    Assets:Bank\n")).unwrap();
    by_hand(&dir, "coffee");
    let said = checked(&dir);
    assert!(said.contains("the books are on two lines of history") && !said.contains("`abo tidy` takes it in"), "{said}");
    assert!(!said.contains("git log --format=%B") && said.contains("made again by whoever made it"), "{said}");
}

/// A merge of a line with commits of abo's this copy's does not hold,
/// stopped on a conflict: abo said to finish it, which makes two lines.
/// It says to call it off.
#[test]
fn a_merge_of_two_lines_under_way_is_called_off() {
    let dir = two_copies("r5-merge-off");
    let o = Command::new("git").args(["merge", "-q", "--no-edit", "theirs"]).current_dir(&dir).output().unwrap();
    assert!(!o.status.success());
    let said = checked(&dir);
    assert!(said.contains("call off the merge") && said.contains("git merge --abort") && !said.contains("git commit"), "{said}");
    git(&dir, &["merge", "--abort"]);
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// A credit on a bill, and on an invoice, in EUR, once their VAT account
/// held USD: refused (N12), and declaring the account in EUR changed
/// nothing. The credit's VAT goes to the VAT account's account in EUR, as
/// any posting there in EUR does (G-O15), and a second credit still counts
/// the first's, so that the two take back the whole VAT.
#[test]
fn a_credits_vat_goes_where_any_posting_in_its_commodity_does() {
    let dir = books("credit-vat-routed", &["--vat", "effective", "--vat-input", "Assets:VAT:Input", "--vat-output", "Liabilities:VAT:Output", "--sales-rate", "8.1"]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["price", "add", "2027-01-01", "USD", "0.90", "EUR"]);
    ok(&dir, &["account", "add", "Expenses:Discounts"]);
    let b = entry(&dir, &["bill", "--date", "2027-02-01", "--desc", "Shop", "Expenses:General 100", "Assets:VAT:Input 8.10", "Liabilities:Payable"]);
    ok(&dir, &["post", "--date", "2027-02-02", "--desc", "VAT reclaimed", "Assets:VAT:Input -8.10", "Assets:Bank"]);
    ok(&dir, &["bill", "--date", "2027-02-03", "--desc", "Dev", "Expenses:General 50 USD", "Assets:VAT:Input 5 USD", "Liabilities:Payable"]);
    ok(&dir, &["invoice", "--to", "X", "--item", "1|100|A", "--date", "2027-02-01"]);
    let i = "2027-0001".to_string();
    ok(&dir, &["post", "--date", "2027-02-02", "--desc", "VAT remitted", "Liabilities:VAT:Output 8.10", "Assets:Bank"]);
    ok(&dir, &["post", "--date", "2027-02-03", "--desc", "VAT in USD", "Liabilities:VAT:Output -5 USD", "Assets:Bank:USD 5 USD"]);
    for (debt, to) in [(&b, "Expenses:General"), (&i, "Expenses:Discounts")] {
        ok(&dir, &["write-off", debt, "--credit", "--to", to, "--amount", "54.05", "--date", "2027-02-04"]);
        ok(&dir, &["write-off", debt, "--credit", "--to", to, "--amount", "54.05", "--date", "2027-02-05"]);
    }
    let j = read(&dir, "journal/2027.journal");
    assert_eq!(j.matches("Assets:VAT:Input:EUR").count(), 2, "{j}");
    assert_eq!(j.matches("Liabilities:VAT:Output:EUR").count(), 2, "{j}");
    let bal = ok(&dir, &["balance", "VAT", "--flat"]);
    assert!(bal.contains("-8.10 EUR") && bal.contains("8.10 EUR"), "{bal}");
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// A bill with two postings at a unit cost, its payable in whole cents:
/// offered an exchange posting, which a debt takes none of. Offered their
/// costs as totals instead, the last taking the rest, and the offer runs;
/// every amount offered written to its commodity's places.
#[test]
fn a_debt_with_several_unit_costs_is_offered_totals_that_sum_to_its_other_side() {
    let dir = books("unit-costs-debt", &["--vat", "effective", "--vat-input", "Assets:VAT:Input", "--vat-output", "Liabilities:VAT:Output", "--sales-rate", "8.1"]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    let args = ["bill", "--date", "2027-03-12", "--desc", "Hosting", "Expenses:General 1234.57 USD @ 0.9213 EUR", "Assets:VAT:Input 100.00 USD @ 0.9213 EUR", "Liabilities:Payable -1229.54"];
    let said = refused(&dir, &args, "I-E1");
    assert!(said.contains("'Expenses:General 1234.57 USD @@ 1137.41 EUR' and 'Assets:VAT:Input 100.00 USD @@ 92.13 EUR'") && !said.contains("ExchangeLosses"), "{said}");
    let offered = said.split("Try:").nth(1).unwrap_or_default().trim().trim_matches('`').to_string();
    assert!(offered.starts_with("abo bill") && offered.contains("@@ 92.13 EUR"), "{said}");
    ok(&dir, &["bill", "--date", "2027-03-12", "--desc", "Hosting", "Expenses:General 1234.57 USD @@ 1137.41 EUR", "Assets:VAT:Input 100.00 USD @@ 92.13 EUR", "Liabilities:Payable -1229.54"]);
    // Whole amounts, at the commodity's places.
    let said = refused(&dir, &["book-invoice", "--number", "W-1", "--date", "2027-03-12", "--desc", "W", "Assets:Receivable 2000 USD @ 0.920001 EUR", "Income:Sales -1840"], "I-E1");
    assert!(said.contains("'Assets:Receivable 2000.00 USD @@ 1840.00 EUR'"), "{said}");
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// compare-books passed an invoice booked to the wrong customer and paid
/// within its month: at each month end both partners' balances were
/// nought. What is debited and credited to a partner in each month is
/// compared too; and a `--partner` whose account no posting of the old
/// books is in, or whose id no partner of the new books has, is an error.
#[test]
fn compare_books_names_a_wrong_partner_paid_within_the_month() {
    if Command::new("python3").arg("--version").output().is_err() {
        eprintln!("python3 is not there: compare-books not run");
        return;
    }
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/compare-books.py");
    let old = std::env::temp_dir().join(format!("abo-reg-compare-paid-{}.journal", std::process::id()));
    std::fs::write(&old, "2027-03-02 Globex\n    Assets:Receivables:Globex  EUR 800.00\n    Income:Sales\n2027-03-10 Globex payment\n    Assets:Bank  EUR 800.00\n    Assets:Receivables:Globex\n").unwrap();
    let compare = |dir: &Path, partner: &str| {
        let o = Command::new("python3").arg("-I").arg(&script).arg(&old).arg(dir).args(["--alias", "Assets:Receivables:Globex=Assets:Receivable", "--partner", partner]).output().unwrap();
        (o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned(), err(&o))
    };
    for (name, to, code) in [("compare-paid-wrong", "initech", 1), ("compare-paid-right", "globex", 0)] {
        let dir = books(name, &[]);
        ok(&dir, &["partner", "add", "globex", "--name", "Globex", "--ni"]);
        ok(&dir, &["partner", "add", "initech", "--name", "Initech", "--ni"]);
        ok(&dir, &["book-invoice", "--number", "2027-003", "--date", "2027-03-02", "--desc", "Globex", "--partner", to, "Assets:Receivable 800.00", "Income:Sales -800.00"]);
        ok(&dir, &["pay", "--number", "2027-003", "--from", "Assets:Bank", "--date", "2027-03-10"]);
        let (status, said, e) = compare(&dir, "Assets:Receivables:Globex=globex");
        assert_eq!(status, Some(code), "{said}{e}");
        assert_eq!(said.contains("2027-03-31 Assets:Receivables:Globex (partner globex) EUR debited in the month: OLD 800.00, NEW 0, difference -800.00\n"), code == 1, "{said}");
        if code == 0 {
            let (status, _, e) = compare(&dir, "Assets:Receivables:Initech=initech");
            assert!(status == Some(1) && e.contains("Assets:Receivables:Initech is in no posting or declaration of") && e.trim().lines().count() == 1, "{e}");
            let (status, _, e) = compare(&dir, "Assets:Receivables:Globex=hooli");
            assert!(status == Some(1) && e.contains("hooli is no partner of") && e.trim().lines().count() == 1, "{e}");
        }
    }
}

// ---- found by the careless-user swarm on b0a72d5 (round 6) ----

/// An entry of abo's given a second `; id:` line, its own id again or the
/// next entry's: the books could not be read, and `abo restore` refused,
/// the tags naming no kind. A block is of each id its `; id:` lines give,
/// and one of an id abo's last commit holds is abo's: put back (MODEL §8).
#[test]
fn restore_puts_back_an_entry_of_abos_given_a_second_id_line() {
    let dir = books("r6-second-id", &["--vat", "none"]);
    ok(&dir, &["post", "--date", "2027-03-01", "--desc", "Pens", "Expenses:General 12.50", "Assets:Bank"]);
    ok(&dir, &["post", "--date", "2027-03-02", "--desc", "Ink", "Expenses:General 7", "Assets:Bank"]);
    let j = read(&dir, "journal/2027.journal");
    for second in ["    ; id: 1\n    ; id: 1\n", "    ; id: 1\n    ; id: 2\n", "    ; id: 2\n    ; id: 1\n"] {
        std::fs::write(dir.join("journal/2027.journal"), j.replacen("    ; id: 1\n", second, 1)).unwrap();
        by_hand(&dir, "a second id line");
        refused(&dir, &["check"], "`abo restore` puts it back");
        ok(&dir, &["restore"]);
        assert_eq!(read(&dir, "journal/2027.journal"), j, "{second}");
        assert!(ok(&dir, &["check"]).contains("No problems"));
    }
}

/// A second block with an id abo's last commit holds, copied on another
/// date or as it is: the books could not be read, the advice named abo's
/// own block to mend by hand, and `abo restore` refused. The entry is put
/// back as abo's last commit holds it, the other block taken out (§8).
#[test]
fn restore_takes_out_a_second_block_with_an_id_abo_holds() {
    let dir = books("r6-copied-id", &["--vat", "none"]);
    ok(&dir, &["post", "--date", "2027-03-20", "--desc", "Pens", "Expenses:General 70", "Assets:Bank"]);
    ok(&dir, &["post", "--date", "2027-04-20", "--desc", "Ink", "Expenses:General 80", "Assets:Bank"]);
    let j = read(&dir, "journal/2027.journal");
    let first = j.split("\n\n").next().unwrap().to_string();
    for copy in [first.replace("2027-03-20 Pens", "2027-02-01 Tea"), first.clone()] {
        std::fs::write(dir.join("journal/2027.journal"), format!("{copy}\n\n{j}")).unwrap();
        by_hand(&dir, "a copy");
        let said = refused(&dir, &["check"], "two entries have id 1");
        assert!(said.contains("`abo restore` puts it back"), "{said}");
        assert!(ok(&dir, &["restore"]).contains("the other block with its id taken out"));
        assert_eq!(read(&dir, "journal/2027.journal"), j);
        assert!(ok(&dir, &["check"]).contains("No problems"));
    }
}

/// A copy that writes though it should not, its commit rebased onto the
/// writing copy's and pushed, taken in by `git pull --ff-only`: two
/// entries of one id, and `abo restore` refused. It takes the other copy's
/// out and keeps this one's (MODEL §8, P4).
#[test]
fn restore_takes_out_a_rebased_entry_of_another_copy_taken_in_by_fast_forward() {
    let dir = books("r6-rebased", &["--vat", "none"]);
    let base = dir.parent().unwrap().to_path_buf();
    let origin = base.join("origin.git");
    git(&dir, &["init", "-q", "--bare", &origin.to_string_lossy()]);
    git(&dir, &["remote", "add", "origin", &origin.to_string_lossy()]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Pens", "Expenses:General 10", "Assets:Bank"]);
    // Entries between, so that git rebases the two without a conflict.
    for d in ["2027-02-10", "2027-02-11", "2027-02-12"] {
        ok(&dir, &["post", "--date", d, "--desc", "Paper", "Expenses:General 1", "Assets:Bank"]);
    }
    git(&dir, &["push", "-q", "-u", "origin", "HEAD"]);
    git(&base, &["clone", "-q", &origin.to_string_lossy(), "mirror"]);
    let mirror = base.join("mirror");
    git(&mirror, &["config", "user.name", "m"]);
    git(&mirror, &["config", "user.email", "m@example.invalid"]);
    ok(&mirror, &["post", "--date", "2027-02-01", "--desc", "Tea", "Expenses:General 50", "Assets:Bank"]);
    ok(&dir, &["post", "--date", "2027-03-20", "--desc", "Ink", "Expenses:General 70", "Assets:Bank"]);
    git(&dir, &["push", "-q"]);
    let j = read(&dir, "journal/2027.journal");
    union_log(&mirror);
    git(&mirror, &["pull", "-q", "--rebase"]);
    git(&mirror, &["push", "-q"]);
    git(&dir, &["pull", "-q", "--ff-only"]);
    refused(&dir, &["check"], "`abo restore` puts it back");
    ok(&dir, &["restore"]);
    assert_eq!(read(&dir, "journal/2027.journal"), j);
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// An entry typed by hand into main.journal with a tag of abo's own: tidy
/// moved it under abo's id, and committed books it could not read. The tag
/// is a problem at its line, as in a year's journal, that holds tidy up;
/// an `id:` there is one abo's last commit does not hold, which `abo
/// restore` takes out (MODEL §8).
#[test]
fn a_tag_of_abos_on_an_entry_typed_into_main_journal_holds_tidy_up() {
    let dir = books("r6-main-tag", &["--vat", "none"]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Pens", "Expenses:General 10", "Assets:Bank"]);
    let main = read(&dir, "journal/main.journal");
    let head = || git_out(&dir, &["rev-parse", "HEAD"]);
    for tag in ["id: 99", "id: 1", "invoice: 2027-0005"] {
        std::fs::write(dir.join("journal/main.journal"), format!("{main}\n2027-03-01 Tea\n    ; {tag}\n    Expenses:General  20.00 EUR\n    Assets:Bank\n")).unwrap();
        by_hand(&dir, "typed into main.journal");
        let said = checked(&dir);
        let k = tag.split(':').next().unwrap();
        assert!(said.contains(&format!("journal/main.journal:5: an entry typed by hand holds `{k}:`, a tag of abo's own")), "{said}");
        let before = head();
        assert!(!abo(&dir, &["tidy"]).status.success());
        assert_eq!(head(), before);
        if k == "id" {
            assert!(said.contains("an entry typed by hand with an `id:` tag"), "{said}");
            ok(&dir, &["restore"]);
            assert_eq!(read(&dir, "journal/main.journal"), main);
            assert!(ok(&dir, &["check"]).contains("No problems"));
        } else {
            std::fs::write(dir.join("journal/main.journal"), &main).unwrap();
            by_hand(&dir, "taken out");
        }
    }
}

/// An entry of abo's whose tags were changed by hand, with a person's
/// notes on it: `abo restore` put back the block as abo's last commit
/// held it, and dropped the notes. Since Redesign A every line of the
/// block from its date line is abo's, put back whole, the comment's text
/// and the notes in it too; the person's lines of their own above it stay
/// (MODEL §2.11, §8).
#[test]
fn restore_keeps_a_persons_notes() {
    let dir = books("r6-notes", &["--vat", "none"]);
    let b = entry(&dir, &["bill", "--date", "2027-02-01", "--desc", "Rent", "Expenses:General 1000", "Liabilities:Payable"]);
    ok(&dir, &["comment", &b, "hello there"]);
    let j = read(&dir, "journal/2027.journal");
    let noted = j
        .replace("2027-02-01 Rent\n", "; above\n# above too\n2027-02-01 Rent  ; inline\n    ; under the date\n")
        .replace("hello there", "hello edited")
        .replace("-1000.00 EUR\n", "-1000.00 EUR  ; on a posting\n    ; under a posting\n");
    std::fs::write(dir.join("journal/2027.journal"), noted.replace("    ; bill:\n", "    ; bill:\n    ; partner: nobody\n")).unwrap();
    by_hand(&dir, "notes, and a tag");
    ok(&dir, &["restore"]);
    let kept = j.replace("2027-02-01 Rent\n", "; above\n# above too\n2027-02-01 Rent\n");
    assert_eq!(read(&dir, "journal/2027.journal"), kept);
    assert!(ok(&dir, &["check"]).contains("No problems"));
    std::fs::write(dir.join("journal/2027.journal"), kept.replace("    ; bill:\n", "    ; bill:\n    ; hello edited\n")).unwrap();
    by_hand(&dir, "a note");
    assert!(checked(&dir).contains("`abo restore`"));
    ok(&dir, &["restore"]);
    assert_eq!(read(&dir, "journal/2027.journal"), kept);
}

/// An entry typed with an id that is no number, `abc`, `-1` or `3x`: said
/// as a posting not read, and `abo restore` refused. Said as the id it is,
/// and taken out by `abo restore`, as one abo's last commit does not hold.
#[test]
fn an_entry_typed_with_an_id_that_is_no_number_is_taken_out_by_restore() {
    let dir = books("r6-bad-id", &["--vat", "none"]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Pens", "Expenses:General 10", "Assets:Bank"]);
    let j = read(&dir, "journal/2027.journal");
    for id in ["abc", "-1", "3x"] {
        std::fs::write(dir.join("journal/2027.journal"), format!("{j}\n2027-03-01 Tea\n    ; id: {id}\n    Expenses:General  20.00 EUR\n    Assets:Bank\n")).unwrap();
        by_hand(&dir, "a bad id");
        let said = refused(&dir, &["check"], &format!("`; id: {id}` gives no id"));
        assert!(said.contains("`abo restore` puts it back"), "{said}");
        ok(&dir, &["restore"]);
        assert_eq!(read(&dir, "journal/2027.journal"), j);
    }
}

/// An invoice and a credit note were refused (N12) where output VAT's
/// account held another commodity, and the advice to declare its account
/// in the commodity changed nothing. Each books its VAT where any posting
/// to the account in the company's currency goes: to its account in it.
#[test]
fn an_invoice_and_its_credit_note_book_vat_where_a_posting_in_its_commodity_goes() {
    for credit in [false, true] {
        let dir = books(&format!("invoice-vat-routed-{credit}"), &["--vat", "effective", "--vat-output", "Liabilities:VAT:Output", "--sales-rate", "19"]);
        ok(&dir, &["commodity", "add", "USD", "2"]);
        ok(&dir, &["price", "add", "2027-01-01", "USD", "0.90", "EUR"]);
        if credit {
            // Its VAT remitted, output VAT then holding USD.
            ok(&dir, &["invoice", "--to", "C", "--item", "1|100|Work", "--date", "2027-01-10"]);
            ok(&dir, &["post", "--date", "2027-01-31", "--desc", "VAT remitted", "Liabilities:VAT:Output 19", "Assets:Bank"]);
        }
        ok(&dir, &["post", "--date", "2027-02-02", "--desc", "Odd", "Assets:Bank 10 USD", "Liabilities:VAT:Output -10 USD"]);
        let booked = match credit {
            true => ok(&dir, &["credit", "2027-0001", "--date", "2027-02-05"]),
            false => ok(&dir, &["invoice", "--to", "C", "--item", "1|100|Work", "--date", "2027-02-05"]),
        };
        let j = read(&dir, "journal/2027.journal");
        let vat = if credit { "Liabilities:VAT:Output:EUR                     19.00 EUR" } else { "Liabilities:VAT:Output:EUR                    -19.00 EUR" };
        assert!(j.contains(vat), "{booked}{j}");
        assert!(ok(&dir, &["check"]).contains("No problems"));
    }
}

/// A bill owed in CHF, its other postings in USD at costs in CHF, was
/// refused though it balances, with a refusal that named no sum: the
/// payable was given its day's price in EUR, which left CHF unbalanced. A
/// debt whose other postings are at a cost in its commodity is booked as
/// given; the refusal of its unit costs offers totals that are taken.
#[test]
fn a_foreign_debt_balanced_by_costs_in_its_commodity_is_booked_as_given() {
    let dir = books("foreign-debt-costs", &[]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["commodity", "add", "CHF", "2"]);
    ok(&dir, &["price", "add", "2027-01-01", "USD", "0.90", "EUR"]);
    ok(&dir, &["price", "add", "2027-01-01", "CHF", "1.05", "EUR"]);
    let said = refused(&dir, &["bill", "--date", "2027-02-01", "--desc", "Sup", "Expenses:General 10.01 USD @ 0.8513 CHF", "Assets:VAT:Input 1.90 USD @ 0.8513 CHF", "Liabilities:Payable -10.14 CHF"], "I-E1");
    assert!(said.contains("'Expenses:General 10.01 USD @@ 8.52 CHF' and 'Assets:VAT:Input 1.90 USD @@ 1.62 CHF'"), "{said}");
    let b = entry(&dir, &["bill", "--date", "2027-02-01", "--desc", "Sup", "Expenses:General 10.01 USD @@ 8.52 CHF", "Assets:VAT:Input 1.90 USD @@ 1.62 CHF", "Liabilities:Payable -10.14 CHF"]);
    let j = read(&dir, "journal/2027.journal");
    assert!(j.contains("Liabilities:Payable:CHF                       -10.14 CHF\n"), "{j}");
    // Worth its day's price all the same: 10.647 EUR, paid 10.70.
    ok(&dir, &["account", "add", "Expenses:ExchangeLosses"]);
    ok(&dir, &["pay", &b, "--from", "Assets:Bank", "--date", "2027-02-10", "--cost", "10.70"]);
    assert!(read(&dir, "journal/2027.journal").contains("Expenses:ExchangeLosses                        0.053 EUR"), "{}", read(&dir, "journal/2027.journal"));
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// `abo pl` summed its lines rounded: a profit of 1.01 where it is 1.002,
/// and `abo bs` an exchange difference in books of one commodity. A total
/// is the sum of the amounts not rounded, rounded once (MODEL §7.4).
#[test]
fn a_total_is_summed_exact_and_rounded_once() {
    let dir = books("totals-exact", &["--vat", "none"]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Sale", "Assets:Bank 1.006", "Income:Sales -1.006"]);
    ok(&dir, &["post", "--date", "2027-01-06", "--desc", "Pens", "Expenses:General 0.004", "Assets:Bank -0.004"]);
    let pl = ok(&dir, &["pl"]);
    assert!(pl.lines().any(|l| l.contains("Profit for the period") && l.ends_with(" 1.00 EUR")), "{pl}");
    let bs = ok(&dir, &["bs"]);
    assert!(!bs.contains("Exchange differences") && bs.lines().any(|l| l.contains("Net income") && l.ends_with(" 1.00 EUR")), "{bs}");
    let bal = ok(&dir, &["bal"]);
    assert!(!bal.contains("Exchange differences") && bal.trim_end().ends_with(" 0.00 EUR"), "{bal}");
}

/// IMPORT booked a customer's credit note on an invoice written elsewhere
/// to an expense, overstating turnover: a credit on an invoice takes
/// income down. A write-off without `--credit`, what is never paid, still
/// goes to an expense.
#[test]
fn a_credit_on_an_invoice_takes_income_down() {
    let dir = books("credit-to-income", &["--vat", "effective", "--vat-output", "Liabilities:VAT:Output", "--sales-rate", "10"]);
    ok(&dir, &["book-invoice", "--number", "X-1", "--date", "2027-03-01", "--desc", "Globex", "Assets:Receivable 110.00", "Income:Sales -100.00", "Liabilities:VAT:Output -10.00"]);
    ok(&dir, &["invoice", "--to", "C", "--item", "1|100|Work", "--date", "2027-03-02"]);
    let said = refused(&dir, &["write-off", "--number", "X-1", "--to", "Income:Sales", "--amount", "11", "--date", "2027-03-05"], "N4");
    assert!(said.contains("--credit"), "{said}");
    ok(&dir, &["write-off", "--number", "X-1", "--credit", "--to", "Income:Sales", "--amount", "11", "--date", "2027-03-05"]);
    ok(&dir, &["write-off", "2027-0001", "--credit", "--to", "Income:Sales", "--amount", "22", "--date", "2027-03-05"]);
    let bal = ok(&dir, &["balance", "Income:Sales", "Liabilities:VAT:Output", "--flat"]);
    assert!(bal.contains("-170.00 EUR  Income:Sales") && bal.contains("-17.00 EUR  Liabilities:VAT:Output"), "{bal}");
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// A debt takes no exchange posting (N16): a bill or an external invoice
/// typed with one is refused, its costs offered as totals, and the offer
/// books. A bill paid when it came moves money, and takes one: its payment
/// books it.
#[test]
fn a_debt_takes_no_exchange_posting_but_a_bill_paid_when_it_came_does() {
    let dir = books("debt-no-exchange", &[]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["account", "add", "Expenses:ExchangeLosses"]);
    let said = refused(&dir, &["bill", "--date", "2027-03-12", "--desc", "Hosting", "Expenses:General 1234.57 USD @ 0.9213 EUR", "Assets:VAT:Input 100.00 USD @ 0.9213 EUR", "Liabilities:Payable -1229.54", "Expenses:ExchangeLosses 0.000659 EUR"], "N16");
    assert!(said.contains("'Expenses:General 1234.57 USD @@ 1137.41 EUR' and 'Assets:VAT:Input 100.00 USD @@ 92.13 EUR'") && !said.contains("I-E1"), "{said}");
    let offered = said.split("Try:").nth(1).unwrap_or_default().trim().trim_matches('`').to_string();
    assert!(offered.starts_with("abo bill") && !offered.contains("ExchangeLosses"), "{said}");
    ok(&dir, &["bill", "--date", "2027-03-12", "--desc", "Hosting", "Expenses:General 1234.57 USD @@ 1137.41 EUR", "Assets:VAT:Input 100.00 USD @@ 92.13 EUR", "Liabilities:Payable -1229.54"]);
    let said = refused(&dir, &["book-invoice", "--number", "U-1", "--date", "2027-04-01", "--desc", "S", "Assets:Receivable 1234.57 USD @ 0.9213 EUR", "Income:Sales -1137.41", "Expenses:ExchangeLosses 0.000659 EUR"], "N16");
    assert!(said.contains("'Assets:Receivable 1234.57 USD @@ 1137.41 EUR'") && !said.contains("I-I5") && !said.contains("I-P3"), "{said}");
    // Paid when it came: the exchange loss is its payment's.
    ok(&dir, &["bill", "--date", "2027-04-02", "--desc", "Paid", "Expenses:General 1234.57 USD @ 0.9213 EUR", "Assets:Bank -1137.41", "Expenses:ExchangeLosses 0.000659 EUR"]);
    let j = read(&dir, "journal/2027.journal");
    let pay = j.split("Pay Paid").nth(1).unwrap_or_default();
    assert!(pay.contains("Assets:Bank                                 -1137.41 EUR") && pay.contains("Expenses:ExchangeLosses                     0.000659 EUR"), "{j}");
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// compare-books said a bill paid when it came, which abo books as the
/// bill and its payment through the payable and the old books through
/// neither, was a partner's difference in what was debited and credited
/// in the month; and read a `--partner` account's declaration from the
/// main file's text alone. A day's postings to a partner are netted
/// first; the declarations are hledger's, included files' too.
#[test]
fn compare_books_takes_a_bill_paid_when_it_came_and_an_included_declaration() {
    if Command::new("python3").arg("--version").output().is_err() {
        eprintln!("python3 is not there: compare-books not run");
        return;
    }
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/compare-books.py");
    let dir = books("compare-paid-at-once", &["--vat", "none"]);
    let old = dir.parent().unwrap().join("old.journal");
    let accounts = dir.parent().unwrap().join("accounts.journal");
    std::fs::write(&accounts, "account Liabilities:Payables:Acme\naccount Liabilities:Payables:Hooli\n").unwrap();
    std::fs::write(&old, format!("include {}\n2027-01-05 Acme\n    Expenses:General  EUR 50.00\n    Liabilities:Payables:Acme\n2027-01-20 Acme paid\n    Liabilities:Payables:Acme  EUR 50.00\n    Assets:Bank\n2027-02-03 Acme at once\n    Expenses:General  EUR 30.00\n    Assets:Bank\n", accounts.display())).unwrap();
    ok(&dir, &["partner", "add", "acme", "--name", "Acme", "--ni"]);
    ok(&dir, &["bill", "--date", "2027-01-05", "--desc", "Acme", "--partner", "acme", "Expenses:General 50", "Liabilities:Payable -50"]);
    ok(&dir, &["pay", "1", "--from", "Assets:Bank", "--date", "2027-01-20"]);
    ok(&dir, &["bill", "--date", "2027-02-03", "--desc", "Acme at once", "--partner", "acme", "Expenses:General 30", "Assets:Bank -30"]);
    let o = Command::new("python3").arg("-I").arg(&script).arg(&old).arg(&dir).args(["--alias", "Liabilities:Payables:Acme=Liabilities:Payable", "--partner", "Liabilities:Payables:Acme=acme", "--partner", "Liabilities:Payables:Hooli=acme"]).output().unwrap();
    let said = String::from_utf8_lossy(&o.stdout);
    assert!(o.status.success() && said.contains("The books agree at every month end."), "{said}{}", err(&o));
}

// ---- found by the careless-user swarm on 063cd24 (round 7) ----

/// Books whose copy writes, `w`, and a mirror cloned from it: `before` made
/// in both, `mirror` made in the mirror alone, `writer` in `w` and pushed;
/// the mirror's commit then rebased onto the writer's, its own side of
/// `theirs` kept where the two conflict, pushed, and pulled into `w` by
/// fast-forward. The writer's books, and its year's journal before the pull.
fn rebased_onto_the_writer(name: &str, writer: impl Fn(&Path), mirror: impl Fn(&Path), theirs: &[&str]) -> (PathBuf, String) {
    let dir = books(name, &["--vat", "none"]);
    let base = dir.parent().unwrap().to_path_buf();
    let origin = base.join("origin.git");
    git(&dir, &["init", "-q", "--bare", &origin.to_string_lossy()]);
    git(&dir, &["remote", "add", "origin", &origin.to_string_lossy()]);
    invoice(&dir, "2027-0001", "2027-01-10", "100");
    git(&dir, &["push", "-q", "-u", "origin", "HEAD"]);
    git(&base, &["clone", "-q", &origin.to_string_lossy(), "mirror"]);
    let m = base.join("mirror");
    git(&m, &["config", "user.name", "m"]);
    git(&m, &["config", "user.email", "m@example.invalid"]);
    writer(&dir);
    git(&dir, &["push", "-q"]);
    let j = read(&dir, "journal/2027.journal");
    mirror(&m);
    let _ = Command::new("git").args(["pull", "-q", "--rebase"]).current_dir(&m).output().unwrap();
    git(&m, &[&["checkout", "-q", "--theirs", "--"][..], theirs].concat());
    git(&m, &["add", "-A"]);
    assert!(Command::new("git").args(["rebase", "--continue"]).env("GIT_EDITOR", "true").current_dir(&m).output().unwrap().status.success());
    git(&m, &["push", "-q"]);
    git(&dir, &["pull", "-q", "--ff-only"]);
    (dir, j)
}

/// A mirror's invoice, its commit of abo's rebased onto the writing copy's
/// with its own side kept, taken in by `git pull --ff-only`: it still named
/// its tree, was taken as abo's, and the writer's invoice of that number
/// was replaced, unsaid. A commit is abo's where its message names its
/// tree and its parent: this one is a commit by hand, compared by P3, and
/// `abo restore` puts the writer's invoice back (MODEL §5.4, §8).
#[test]
fn a_commit_of_abos_rebased_onto_another_parent_is_a_commit_by_hand() {
    let (dir, j) = rebased_onto_the_writer(
        "r7-rebased-invoice",
        |w| drop(invoice(w, "2027-0002", "2027-02-02", "300")),
        |m| drop(invoice(m, "2027-0002", "2027-02-01", "50")),
        &["journal", "invoices"],
    );
    let said = checked(&dir);
    assert!(said.contains("invoice 2027-0002 on 2027-02-02, which abo's last commit holds, was changed by hand") && said.contains("`abo restore`"), "{said}");
    ok(&dir, &["restore"]);
    assert_eq!(read(&dir, "journal/2027.journal"), j);
    assert!(read(&dir, "invoices/2027/2027-0002.json").contains("300"));
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// The same with an entry: the mirror's invoice took the id of the
/// writer's entry, which was lost unsaid. Said, and put back; the mirror's
/// invoice files, which abo's last commit does not hold, taken out.
#[test]
fn an_entry_replaced_by_a_rebased_commit_of_another_copy_is_put_back() {
    let (dir, j) = rebased_onto_the_writer(
        "r7-rebased-entry",
        |w| drop(ok(w, &["post", "--date", "2027-02-02", "--desc", "Paper", "Expenses:General 5", "Assets:Bank"])),
        |m| drop(invoice(m, "2027-0002", "2027-02-01", "50")),
        &["journal/2027.journal"],
    );
    let said = checked(&dir);
    assert!(said.contains("\"Paper\" on 2027-02-02, which abo's last commit holds, was changed by hand"), "{said}");
    ok(&dir, &["restore"]);
    assert_eq!(read(&dir, "journal/2027.journal"), j);
    assert!(!dir.join("invoices/2027/2027-0002.json").exists() && !dir.join("invoices/2027/2027-0002.pdf").exists());
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// A note `; id: 9` under a posting of abo's entry: read as the entry's
/// id, so check said the entry taken out and restore found nothing ("a
/// bug in abo"); or, the entry changed too, restore committed it and the
/// next entry took id 10. An entry's tags are on the lines between its
/// date line and its first posting: the line is a note that holds a tag
/// of abo's own, said at its line. Since Redesign A, a note in abo's entry
/// is a protected difference, which restore takes out (MODEL §2.11, §8).
#[test]
fn a_note_id_under_a_posting_is_no_id() {
    let dir = books("r7-posting-id", &["--vat", "none"]);
    ok(&dir, &["post", "--date", "2027-02-03", "--desc", "Pens", "Expenses:General 12.50", "Assets:Bank"]);
    ok(&dir, &["post", "--date", "2027-02-04", "--desc", "Ink", "Expenses:General 3", "Assets:Bank"]);
    let j = read(&dir, "journal/2027.journal");
    let bank = j.lines().find(|l| l.contains("Assets:Bank")).unwrap();
    let noted = j.replacen(&format!("{bank}\n"), &format!("{bank}\n    ; id: 9\n"), 1);
    for changed in [false, true] {
        let text = if changed { noted.replacen("12.50 EUR", "12.60 EUR", 1) } else { noted.clone() };
        std::fs::write(dir.join("journal/2027.journal"), text).unwrap();
        by_hand(&dir, "a note under a posting");
        // A note in an entry abo wrote is a protected difference: restore
        // puts the entry back whole (MODEL §8, P2).
        let said = checked(&dir);
        assert!(said.contains("journal/2027.journal:5: a note holds `id:`") && !said.contains("was taken out") && said.contains("`abo restore`"), "{said}");
        ok(&dir, &["restore"]);
        assert_eq!(read(&dir, "journal/2027.journal"), j);
        assert!(ok(&dir, &["check"]).contains("No problems"));
    }
    assert_eq!(entry(&dir, &["post", "--date", "2027-03-01", "--desc", "Tea", "Expenses:General 1", "Assets:Bank"]), "3");
}

/// A block of abo's whose `; id:` line was garbled, `; id 2`, `; id: two`
/// or `; id: 99`, with a person's notes on it: `abo restore` put the entry
/// back and dropped every note. The block is that entry's, written back
/// once; since Redesign A whole as abo's last commit holds it, the notes in
/// it taken out, the lines of their own above it kept (MODEL §8, §2.11).
#[test]
fn restore_keeps_the_notes_on_a_block_whose_id_line_was_garbled() {
    let dir = books("r7-garbled-id", &["--vat", "none"]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Opening", "Assets:Bank 100", "Equity:Opening"]);
    ok(&dir, &["post", "--date", "2027-02-03", "--desc", "Pens", "Expenses:General 12.50", "Assets:Bank"]);
    let j = read(&dir, "journal/2027.journal");
    let noted: String = j
        .replace("2027-02-03 Pens\n", "; above\n2027-02-03 Pens  ; on the date line\n    ; under the date line\n")
        .lines()
        .map(|l| match l {
            _ if l.ends_with(" 12.50 EUR") => format!("{l}  ; on a posting\n"),
            _ if l.ends_with("-12.50 EUR") => format!("{l}\n    ; under a posting\n"),
            _ => format!("{l}\n"),
        })
        .collect();
    for garbled in ["; id 2", "; id: two", "; id: 99"] {
        std::fs::write(dir.join("journal/2027.journal"), noted.replace("; id: 2", garbled)).unwrap();
        by_hand(&dir, "the id line garbled");
        ok(&dir, &["restore"]);
        assert_eq!(read(&dir, "journal/2027.journal"), j.replace("2027-02-03 Pens\n", "; above\n2027-02-03 Pens\n"), "{garbled}");
        assert!(ok(&dir, &["check"]).contains("No problems"));
    }
}

/// A bill's `; bill:` line moved above its `; id:` line: check, restore
/// and tidy refused, the tags naming no kind, with no mend. The block is
/// abo's by its id, and its tags are its lines from `; id:` on: restore
/// puts the block back. Since round 10 the line above, the entry's own tag
/// moved, is written in its place, and kept as no note (MODEL §8, §2.11).
#[test]
fn restore_puts_back_a_block_whose_tag_line_was_moved_above_its_id() {
    let dir = books("r7-tag-above", &["--vat", "none"]);
    let b = entry(&dir, &["bill", "--date", "2027-02-01", "--desc", "Rent", "--number", "A-17", "Expenses:General 1000", "Liabilities:Payable"]);
    let j = read(&dir, "journal/2027.journal");
    let swap = format!("    ; id: {b}\n    ; bill:\n");
    assert!(j.contains(&swap), "{j}");
    std::fs::write(dir.join("journal/2027.journal"), j.replace(&swap, &format!("    ; bill:\n    ; id: {b}\n"))).unwrap();
    by_hand(&dir, "two tag lines swapped");
    refused(&dir, &["check"], "`abo restore`");
    ok(&dir, &["restore"]);
    assert_eq!(read(&dir, "journal/2027.journal"), j);
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// The journal's text, its runs of spaces one: what a posting reads.
fn flat(dir: &Path) -> String {
    read(dir, "journal/2027.journal").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A credit on an invoice owed in USD, its income and VAT in EUR: refused
/// with `--credit`, and to income without it, so that only an expense
/// took it and turnover stayed as invoiced. It takes income and VAT down
/// at their share of what the invoice was booked at (N3).
#[test]
fn a_credit_on_an_invoice_in_another_commodity_takes_income_and_vat_down_at_its_cost() {
    let dir = books("r7-credit-usd", &["--vat", "effective", "--vat-output", "Liabilities:VAT:Output", "--sales-rate", "8.1"]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["price", "add", "2027-01-01", "USD", "0.90", "EUR"]);
    ok(&dir, &["invoice", "--ni", "--to", "K", "--currency", "USD", "--item", "1|1000|Work", "--date", "2027-02-01"]);
    assert!(flat(&dir).contains("Assets:Receivable:USD 1081.00 USD @@ 972.90 EUR Income:Sales -900.00 EUR Liabilities:VAT:Output -72.90 EUR"), "{}", flat(&dir));
    ok(&dir, &["write-off", "2027-0001", "--credit", "--to", "Income:Sales", "--amount", "108.10", "--date", "2027-02-03"]);
    assert!(flat(&dir).contains("Assets:Receivable:USD -108.10 USD @@ 97.29 EUR Income:Sales 90.00 EUR Liabilities:VAT:Output 7.29 EUR"), "{}", flat(&dir));
    // What stands, 900 USD of 1000 with its VAT: 810.00 EUR, 65.61 EUR.
    let pl = ok(&dir, &["pl"]);
    assert!(pl.contains("810.00 EUR") && !pl.contains("Exchange"), "{pl}");
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// The same on an invoice written elsewhere, owed in GBP at a cost in EUR,
/// as IMPORT books a customer's credit note on it; and on a bill owed in
/// CHF, its VAT in CHF at no cost, its expense at a cost in CHF: the VAT
/// taken back at its share of the bill's cost in EUR.
#[test]
fn a_credit_on_a_debt_written_elsewhere_or_a_bill_in_another_commodity_is_taken() {
    let dir = books("r7-credit-gbp", &["--vat", "effective", "--vat-input", "Assets:VAT:Input", "--vat-output", "Liabilities:VAT:Output", "--sales-rate", "19"]);
    ok(&dir, &["commodity", "add", "GBP", "2"]);
    ok(&dir, &["commodity", "add", "CHF", "2"]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["price", "add", "2027-01-01", "CHF", "1.05", "EUR"]);
    ok(&dir, &["book-invoice", "--number", "X-1", "--date", "2027-02-14", "--due", "2027-03-16", "--desc", "Workshop", "Assets:Receivable 1190.00 GBP @@ 1392.30 EUR", "Income:Sales -1170.00", "Liabilities:VAT:Output -222.30"]);
    ok(&dir, &["write-off", "--number", "X-1", "--amount", "119.00", "--credit", "--to", "Income:Sales", "--date", "2027-02-20"]);
    assert!(flat(&dir).contains("Assets:Receivable:GBP -119.00 GBP @@ 139.23 EUR Income:Sales 117.00 EUR Liabilities:VAT:Output 22.23 EUR"), "{}", flat(&dir));
    let b = entry(&dir, &["bill", "--date", "2027-03-05", "--desc", "Tool", "Expenses:General 10.01 USD @@ 8.52 CHF", "Assets:VAT:Input 1.62 CHF", "Liabilities:Payable -10.14 CHF"]);
    ok(&dir, &["write-off", &b, "--credit", "--to", "Expenses:General", "--amount", "5.07", "--date", "2027-03-09"]);
    // 5.07 CHF of 10.14 at 1.05: 5.32 EUR, of which VAT 0.81 CHF, 0.85 EUR.
    assert!(flat(&dir).contains("Liabilities:Payable:CHF 5.07 CHF @@ 5.32 EUR Expenses:General:EUR -4.47 EUR Assets:VAT:Input -0.81 CHF @@ 0.85 EUR"), "{}", flat(&dir));
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// `write-off --credit --to Income:ExchangeGains` was taken, and said as an
/// exchange gain: a credit takes a price down, realising nothing (N3).
#[test]
fn a_credit_to_an_exchange_account_is_refused() {
    let dir = books("r7-credit-exchange", &["--vat", "none"]);
    ok(&dir, &["account", "add", "Income:ExchangeGains"]);
    ok(&dir, &["book-invoice", "--number", "X-1", "--date", "2027-02-14", "--desc", "Workshop", "Assets:Receivable 100.00", "Income:Sales -100.00"]);
    refused(&dir, &["write-off", "--number", "X-1", "--amount", "10", "--credit", "--to", "Income:ExchangeGains", "--date", "2027-02-20"], "N3");
}

/// A bill owed in CHF, booked at 12.0588 EUR, written off in ten parts of
/// 1.00 CHF, each at its share, 1.00 EUR: each realised its rounding,
/// 0.0049 EUR, as an exchange difference until the last. A part at its
/// share realises nothing; what is still owed holds the rest of the cost
/// (G-H6, I-K1).
#[test]
fn a_debt_settled_in_parts_at_their_shares_realises_nothing() {
    let dir = books("r7-parts", &["--vat", "none"]);
    ok(&dir, &["commodity", "add", "CHF", "2"]);
    ok(&dir, &["price", "add", "2027-01-01", "CHF", "1.0049", "EUR"]);
    ok(&dir, &["account", "add", "Income:Forgiven"]);
    ok(&dir, &["bill", "--date", "2027-02-05", "--desc", "Tool", "Expenses:General 12.00 CHF", "Liabilities:Payable"]);
    for _ in 0..10 {
        ok(&dir, &["write-off", "1", "--to", "Income:Forgiven", "--amount", "1.00", "--date", "2027-02-06"]);
    }
    assert_eq!(flat(&dir).matches("Liabilities:Payable:CHF 1.00 CHF @@ 1.00 EUR").count(), 10);
    let pl = ok(&dir, &["pl"]).split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(!pl.contains("realised") && pl.contains("Loss for the period 2.06 EUR"), "{pl}");
    // 2 CHF owed, booked at 2.0588, worth 2.0098 at the day's price.
    let bs = ok(&dir, &["bs", "2027-12-31"]).split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(bs.contains("Exchange differences not realised 0.05 EUR"), "{bs}");
    // Paid in parts in EUR, each at its share, the last at what is left.
    ok(&dir, &["pay", "1", "--from", "Assets:Bank", "--amount", "1.00", "--cost", "1.00 EUR", "--date", "2027-02-07"]);
    ok(&dir, &["pay", "1", "--from", "Assets:Bank", "--cost", "1.0588 EUR", "--date", "2027-02-07"]);
    assert!(flat(&dir).contains("Liabilities:Payable:CHF 1.00 CHF @@ 1.0588 EUR Assets:Bank -1.0588 EUR"), "{}", flat(&dir));
    assert!(!ok(&dir, &["pl"]).contains("realised"));
}

/// A bill at a unit cost with its payable left out: abo worked the payable
/// out to six places, owed 246.406381 EUR, and `abo pay` moved that from
/// the bank while saying 246.41. Worked out to the commodity's places, it
/// is refused as the payable typed is, its `@@` total offered (I-K1).
#[test]
fn a_posting_left_out_is_worked_out_to_its_commoditys_places() {
    let dir = books("r7-elided", &["--vat", "none"]);
    ok(&dir, &["commodity", "add", "GBP", "2"]);
    let typed = refused(&dir, &["bill", "--date", "2027-02-15", "--desc", "Hotel", "Expenses:General 210.37 GBP @ 1.1713 EUR", "Liabilities:Payable -246.41"], "I-E1");
    let left = refused(&dir, &["bill", "--date", "2027-02-15", "--desc", "Hotel", "Expenses:General 210.37 GBP @ 1.1713 EUR", "Liabilities:Payable"], "I-E1");
    for said in [&typed, &left] {
        assert!(said.contains("'Expenses:General 210.37 GBP @@ 246.41 EUR'"), "{said}");
    }
    ok(&dir, &["bill", "--date", "2027-02-15", "--desc", "Hotel", "Expenses:General 210.37 GBP @@ 246.41 EUR", "Liabilities:Payable"]);
    assert!(flat(&dir).contains("Liabilities:Payable:EUR -246.41 EUR"), "{}", flat(&dir));
    // Typed to more places than the commodity's, they are kept.
    ok(&dir, &["post", "--date", "2027-02-16", "--desc", "Fee", "Expenses:General 0.125", "Assets:Bank"]);
    assert!(flat(&dir).contains("Assets:Bank -0.125 EUR"), "{}", flat(&dir));
}

/// compare-books passed an invoice booked to the wrong customer and paid
/// the day it was booked: each day's postings to a partner were netted in
/// both books, and came to nought. OLD's count as they are, and NEW's are
/// netted only on a day OLD posts nothing to the partner's account.
#[test]
fn compare_books_names_an_invoice_to_the_wrong_partner_paid_the_same_day() {
    if Command::new("python3").arg("--version").output().is_err() {
        eprintln!("python3 is not there: compare-books not run");
        return;
    }
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/compare-books.py");
    let old = std::env::temp_dir().join(format!("abo-reg-compare-same-day-{}.journal", std::process::id()));
    std::fs::write(&old, "2027-05-20 Globex\n    Assets:Receivables:Globex  EUR 300.00\n    Income:Sales\n2027-05-20 Globex paid\n    Assets:Bank  EUR 300.00\n    Assets:Receivables:Globex\n").unwrap();
    for (name, to, code) in [("compare-same-day-wrong", "initech", 1), ("compare-same-day-right", "globex", 0)] {
        let dir = books(name, &["--vat", "none"]);
        ok(&dir, &["partner", "add", "globex", "--name", "Globex", "--ni"]);
        ok(&dir, &["partner", "add", "initech", "--name", "Initech", "--ni"]);
        ok(&dir, &["book-invoice", "--number", "2027-006", "--date", "2027-05-20", "--desc", "Services", "--partner", to, "Assets:Receivable 300.00", "Income:Sales -300.00"]);
        ok(&dir, &["pay", "--number", "2027-006", "--from", "Assets:Bank", "--date", "2027-05-20"]);
        let o = Command::new("python3").arg("-I").arg(&script).arg(&old).arg(&dir).args(["--alias", "Assets:Receivables:Globex=Assets:Receivable", "--partner", "Assets:Receivables:Globex=globex"]).output().unwrap();
        let said = String::from_utf8_lossy(&o.stdout).into_owned();
        assert_eq!(o.status.code(), Some(code), "{said}{}", err(&o));
        assert_eq!(said.contains("2027-05-31 Assets:Receivables:Globex (partner globex) EUR debited in the month: OLD 300.00, NEW 0, difference -300.00\n"), code == 1, "{said}");
    }
}

/// A space typed before `include 2027.journal` in main.journal: hledger
/// reads the year's entries no more, said as taken out by hand, and
/// `abo restore` found nothing to write back ("a bug in abo"). Restore
/// writes the line again as abo writes it. Found by the property test
/// `hand_edits_are_checked_and_tidied`.
#[test]
fn restore_writes_again_an_include_line_typed_with_a_space() {
    let dir = books("r7-include-space", &["--vat", "none"]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Pens", "Expenses:General 10", "Assets:Bank"]);
    let main = read(&dir, "journal/main.journal");
    std::fs::write(dir.join("journal/main.journal"), main.replace("include 2027", " include 2027")).unwrap();
    by_hand(&dir, "a space");
    ok(&dir, &["restore"]);
    assert_eq!(read(&dir, "journal/main.journal"), main);
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

// ---- found by the careless-user swarm on d1162e8 (round 8) ----

/// Two entries of abo's, the second `rest`, `Ink` on 2027-02-04, after
/// `first`; the year's journal as abo wrote it.
fn two_entries(name: &str, first: impl Fn(&Path)) -> (PathBuf, String) {
    let dir = books(name, &["--vat", "none"]);
    first(&dir);
    ok(&dir, &["post", "--date", "2027-02-04", "--desc", "Ink", "Expenses:General 3", "Assets:Bank"]);
    (dir.clone(), read(&dir, "journal/2027.journal"))
}

/// The blank line between two entries of abo's taken out: the second was
/// said as changed by hand, and the restore advised wrote it again beside
/// itself, committing books abo could not read. hledger begins an entry
/// at its date line: the blank line is form, which tidy writes back
/// (MODEL §8, §7.2).
#[test]
fn a_blank_line_taken_out_between_entries_is_form() {
    let (dir, j) = two_entries("r8-blank", |d| drop(ok(d, &["post", "--date", "2027-02-03", "--desc", "Pens", "Expenses:General 12.50", "Assets:Bank"])));
    std::fs::write(dir.join("journal/2027.journal"), j.replacen("\n\n2027-02-04", "\n2027-02-04", 1)).unwrap();
    by_hand(&dir, "no blank line");
    let said = checked(&dir);
    assert!(said.contains("journal/2027.journal:5: not as abo writes it: abo writes a blank line above `2027-02-04 Ink`") && !said.contains("abo restore"), "{said}");
    ok(&dir, &["tidy"]);
    assert_eq!(read(&dir, "journal/2027.journal"), j);
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// The same after an invoice: restore dropped the entry after it, its
/// tags read as notes of the invoice's last posting, and the next entry
/// named a debt no longer there. No entry is dropped, and nothing is
/// said of the invoice's postings.
#[test]
fn a_blank_line_taken_out_after_an_invoice_drops_no_entry() {
    let (dir, j) = two_entries("r8-blank-invoice", |d| drop(invoice(d, "2027-0001", "2027-02-01", "100")));
    std::fs::write(dir.join("journal/2027.journal"), j.replacen("\n\n2027-02-04", "\n2027-02-04", 1)).unwrap();
    by_hand(&dir, "no blank line");
    let said = checked(&dir);
    assert!(said.contains("abo writes a blank line above `2027-02-04 Ink`") && !said.contains("postings follow") && !said.contains("abo restore"), "{said}");
    ok(&dir, &["tidy"]);
    assert_eq!(read(&dir, "journal/2027.journal"), j);
}

/// An invoice's `; id:` line garbled into a posting, ` 7  ; id: 1`:
/// `abo restore` wrote the invoice again beside the garbled block, and
/// hledger counted it twice. The block is the invoice's, its id line
/// garbled: written back in its place, once (MODEL §8).
#[test]
fn an_id_line_garbled_into_a_posting_is_put_back_in_its_place() {
    let (dir, j) = two_entries("r8-garbled-posting", |d| drop(invoice(d, "2027-0001", "2027-02-01", "100")));
    std::fs::write(dir.join("journal/2027.journal"), j.replacen("    ; id: 1\n", " 7  ; id: 1\n", 1)).unwrap();
    by_hand(&dir, "a typo");
    ok(&dir, &["restore"]);
    assert_eq!(read(&dir, "journal/2027.journal"), j);
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// A character typed on the blank line between two entries, `:`: restore
/// wrote the next entry's `; id:` line under the one above, a line abo's
/// last commit never held. hledger cannot read it: said at its line, and
/// restore writes nothing. One typed before a posting's account, under
/// it, is of that entry, which restore puts back (MODEL §8).
#[test]
fn a_character_on_the_blank_line_between_entries_is_said_at_its_line() {
    let (dir, j) = two_entries("r8-colon", |d| drop(ok(d, &["post", "--date", "2027-02-03", "--desc", "Pens", "Expenses:General 12.50", "Assets:Bank"])));
    let typed = j.replacen("\n\n2027-02-04", "\n:\n2027-02-04", 1);
    std::fs::write(dir.join("journal/2027.journal"), &typed).unwrap();
    by_hand(&dir, "a colon");
    let said = checked(&dir);
    assert!(said.contains("journal/2027.journal:5: hledger cannot read it: unexpected ':'"), "{said}");
    let head = Command::new("git").args(["rev-parse", "HEAD"]).current_dir(&dir).output().unwrap().stdout;
    assert!(!abo(&dir, &["restore"]).status.success());
    assert_eq!(Command::new("git").args(["rev-parse", "HEAD"]).current_dir(&dir).output().unwrap().stdout, head);
    assert_eq!(read(&dir, "journal/2027.journal"), typed);
    // A character typed before a posting's account is of the entry above:
    // put back.
    std::fs::write(dir.join("journal/2027.journal"), j.replacen("    Assets:Bank", "7   Assets:Bank", 1)).unwrap();
    by_hand(&dir, "a seven");
    ok(&dir, &["restore"]);
    assert_eq!(read(&dir, "journal/2027.journal"), j);
}

/// A note added to an entry whose id was then typed as another entry's:
/// `abo restore` put both back and dropped every note on it. Since
/// Redesign A the notes in an entry abo wrote are abo's: both entries are
/// put back whole, once each (MODEL §8, §2.11).
#[test]
fn restore_keeps_the_notes_on_an_entry_given_another_entrys_id() {
    let (dir, j) = two_entries("r8-other-id", |d| drop(ok(d, &["post", "--date", "2027-02-03", "--desc", "Pens", "Expenses:General 12.50", "Assets:Bank"])));
    let noted = j.replacen("2027-02-04 Ink\n", "2027-02-04 Ink  ; inline\n    ; my note on ink\n", 1);
    std::fs::write(dir.join("journal/2027.journal"), noted.replacen("    ; id: 2\n", "    ; id: 1\n", 1)).unwrap();
    by_hand(&dir, "a note, and a slip");
    ok(&dir, &["restore"]);
    assert_eq!(read(&dir, "journal/2027.journal"), j);
}

/// A space more, or a tab, before a comment's text line: the comment read
/// as saying nothing, said at the entry's date line, and tidy refused.
/// hledger passes that whitespace over, and so does abo: form, said at
/// its line, which tidy writes as abo writes it (MODEL §7.2).
#[test]
fn whitespace_before_a_comments_line_is_form() {
    for (name, typed) in [("r8-comment-space", "     ;   Checked by T"), ("r8-comment-tab", "\t;   Checked by T")] {
        let dir = books(name, &["--vat", "none"]);
        ok(&dir, &["bill", "--date", "2027-02-05", "--desc", "Tool", "Expenses:General 12", "Liabilities:Payable"]);
        ok(&dir, &["comment", "1", "Checked by T"]);
        let j = read(&dir, "journal/2027.journal");
        let at = j.lines().position(|l| l == "    ;   Checked by T").unwrap() + 1;
        std::fs::write(dir.join("journal/2027.journal"), j.replacen("    ;   Checked by T", typed, 1)).unwrap();
        by_hand(&dir, "whitespace");
        let said = checked(&dir);
        assert!(said.contains(&format!("journal/2027.journal:{at}: not as abo writes it")) && !said.contains("I-N1"), "{said}");
        ok(&dir, &["tidy"]);
        assert_eq!(read(&dir, "journal/2027.journal"), j);
    }
}

/// abo's last commit reworded, `git commit --amend -m`, its tree, parent
/// and `: abo-tree` line kept: said as two lines of history. It is abo's
/// (§5.4): abo's last commit from then on, and undo takes it back.
#[test]
fn a_reworded_commit_of_abos_is_abos_last_commit() {
    let (dir, j) = two_entries("r8-reworded", |d| drop(ok(d, &["post", "--date", "2027-02-03", "--desc", "Pens", "Expenses:General 12.50", "Assets:Bank"])));
    let body = String::from_utf8_lossy(&Command::new("git").args(["log", "-1", "--format=%B"]).current_dir(&dir).output().unwrap().stdout).into_owned();
    let (_, rest) = body.split_once('\n').unwrap();
    git(&dir, &["commit", "-q", "--amend", "-m", &format!("Ink, reworded\n{rest}")]);
    assert!(ok(&dir, &["check"]).contains("No problems"));
    ok(&dir, &["undo"]);
    assert!(!read(&dir, "journal/2027.journal").contains("Ink") && j.contains("Ink"));
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// compare-books said a bill paid when it came, on a day the old books
/// post another bill of that supplier's to its account, as a partner
/// difference: NEW's postings were netted only on days OLD posts nothing
/// there. A debt and its payments of its own date, by abo's tags, are
/// netted in NEW, and the same quantities that day in OLD; every other
/// posting counts as it is, so a bill to the wrong supplier is said still.
#[test]
fn compare_books_nets_a_bill_paid_when_it_came_by_its_tags() {
    if Command::new("python3").arg("--version").output().is_err() {
        eprintln!("python3 is not there: compare-books not run");
        return;
    }
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/compare-books.py");
    let old = std::env::temp_dir().join(format!("abo-reg-compare-paid-came-{}.journal", std::process::id()));
    std::fs::write(&old, "2027-05-12 KPN mobile, not paid yet\n    Expenses:General  50.00 EUR\n    Liabilities:Payables:KPN  -50.00 EUR\n2027-05-12 KPN prepaid card, paid by card\n    Expenses:General  20.00 EUR\n    Assets:Bank  -20.00 EUR\n").unwrap();
    for (name, to, code) in [("compare-paid-came-right", "kpn", 0), ("compare-paid-came-wrong", "ziggo", 1)] {
        let dir = books(name, &["--vat", "none"]);
        ok(&dir, &["partner", "add", "kpn", "--name", "KPN", "--ni"]);
        ok(&dir, &["partner", "add", "ziggo", "--name", "Ziggo", "--ni"]);
        ok(&dir, &["bill", "--date", "2027-05-12", "--desc", "Mobile", "--partner", to, "Expenses:General 50.00", "Liabilities:Payable"]);
        ok(&dir, &["bill", "--date", "2027-05-12", "--desc", "Prepaid card", "--partner", "kpn", "Expenses:General 20.00", "Assets:Bank"]);
        let o = Command::new("python3").arg("-I").arg(&script).arg(&old).arg(&dir).args(["--alias", "Liabilities:Payables:KPN=Liabilities:Payable", "--partner", "Liabilities:Payables:KPN=kpn"]).output().unwrap();
        let said = String::from_utf8_lossy(&o.stdout).into_owned();
        assert_eq!(o.status.code(), Some(code), "{said}{}", err(&o));
        // The day disagreeing, each book's postings count as they are, the
        // prepaid card's bill and payment in NEW too (round 10).
        assert_eq!(said.contains("2027-05-31 Liabilities:Payables:KPN (partner kpn) EUR debited in the month: OLD 0, NEW 20.00, difference 20.00\n"), code == 1, "{said}");
        assert_eq!(said.contains("2027-05-31 Liabilities:Payables:KPN (partner kpn) EUR credited in the month: OLD -50.00, NEW -20.00, difference 30.00\n"), code == 1, "{said}");
    }
}

/// A credit of 50 GLD on a bill of 100 GLD and 8 GLD input VAT, booked at
/// 10 EUR each: the VAT's share, 4 GLD, was taken back at 37.04 EUR, its
/// cost's share of the credit, and realised 2.96 EUR. It goes at that share
/// of the VAT's cost, 40.00 EUR; and, out of a cost not in whole cents, the
/// VAT's lot gives it back at that, so that a credit realises nothing (N3).
#[test]
fn a_credit_takes_back_vat_in_another_commodity_at_its_cost() {
    let dir = books("r8-vat-credit", &[]);
    ok(&dir, &["commodity", "add", "GLD", "0"]);
    ok(&dir, &["price", "add", "2027-01-01", "GLD", "10", "EUR"]);
    ok(&dir, &["bill", "--date", "2027-04-01", "--desc", "Gold", "Expenses:General 100 GLD", "Assets:VAT:Input 8 GLD", "Liabilities:Payable"]);
    ok(&dir, &["write-off", "1", "--credit", "--amount", "50", "--to", "Expenses:General", "--date", "2027-04-05"]);
    assert!(flat(&dir).contains("Assets:VAT:Input -4 GLD @@ 40.00 EUR"), "{}", flat(&dir));
    let pl = ok(&dir, &["pl"]);
    assert!(!pl.contains("realised"), "{pl}");
    // 8.10 USD of VAT booked at 6.59097 EUR: half of 50 at 3.05 EUR.
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["price", "add", "2027-01-01", "USD", "0.8137", "EUR"]);
    ok(&dir, &["bill", "--date", "2027-04-01", "--desc", "Cloud", "Expenses:General 100.00 USD", "Assets:VAT:Input 8.10 USD", "Liabilities:Payable"]);
    ok(&dir, &["write-off", "3", "--credit", "--amount", "50", "--to", "Expenses:General", "--date", "2027-04-05"]);
    assert!(flat(&dir).contains("Assets:VAT:Input:USD -3.75 USD @@ 3.05 EUR"), "{}", flat(&dir));
    let pl = ok(&dir, &["pl"]);
    assert!(!pl.contains("realised"), "{pl}");
    ok(&dir, &["write-off", "3", "--credit", "--to", "Expenses:General", "--date", "2027-04-06"]);
    assert!(flat(&dir).contains("Assets:VAT:Input:USD -4.35 USD @@ 3.54097 EUR"), "{}", flat(&dir));
    assert!(!ok(&dir, &["pl"]).contains("realised"));
}

/// A bill of 100.00 USD booked at 81.37 EUR, paid 0.02 USD at its share
/// 0.02 EUR and then 99.97 USD at its share 81.35 EUR: 0.01 USD was left
/// at a cost of 0.00 EUR, and every payment and write-off of it refused
/// (I-E2). The rest is taken at a cost of nought; and a part never takes
/// more than is left of the cost, so that none is left below nought (I-K1).
#[test]
fn a_debt_whose_parts_took_all_its_cost_is_settled_still() {
    let dir = books("r8-rest-nought", &["--vat", "none"]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["account", "add", "Expenses:ExchangeLosses"]);
    ok(&dir, &["price", "add", "2027-01-01", "USD", "0.8137", "EUR"]);
    ok(&dir, &["account", "add", "Income:Forgiven"]);
    for (bill, desc) in [("1", "Cloud"), ("4", "Hosting")] {
        let date = "2027-04-01";
        ok(&dir, &["bill", "--date", date, "--desc", desc, "--again", "Expenses:General 100.00 USD", "Liabilities:Payable"]);
        ok(&dir, &["pay", bill, "--from", "Assets:Bank", "--amount", "0.02", "--cost", "0.02 EUR", "--date", date]);
        ok(&dir, &["pay", bill, "--from", "Assets:Bank", "--amount", "99.97", "--cost", "81.35 EUR", "--date", date]);
    }
    ok(&dir, &["pay", "1", "--from", "Assets:Bank", "--cost", "0.01 EUR", "--date", "2027-04-03"]);
    ok(&dir, &["write-off", "4", "--to", "Income:Forgiven", "--date", "2027-04-03"]);
    assert_eq!(flat(&dir).matches("Liabilities:Payable:USD 0.01 USD @@ 0.00 EUR").count(), 2, "{}", flat(&dir));
    // 0.04 USD booked at 0.02 EUR, written off a cent at a time: each at
    // 0.01 EUR, until none is left; the last two at nought.
    ok(&dir, &["price", "add", "2027-04-04", "USD", "0.5", "EUR"]);
    ok(&dir, &["bill", "--date", "2027-04-04", "--desc", "Tool", "Expenses:General 0.04 USD", "Liabilities:Payable"]);
    for _ in 0..4 {
        ok(&dir, &["write-off", "9", "--to", "Income:Forgiven", "--amount", "0.01", "--date", "2027-04-05"]);
    }
    assert_eq!(flat(&dir).matches("Liabilities:Payable:USD 0.01 USD @@ 0.00 EUR").count(), 4, "{}", flat(&dir));
    ok(&dir, &["check"]);
    assert!(!ok(&dir, &["pl"]).contains("realised"));
}

// ---- found by the careless-user swarm on 8d75f2d (round 9), policy ----

/// Books abo cannot read, two blocks of one id, committed with an
/// invoice's PDF and a bill's document changed: `abo restore` put back the
/// journal and not the documents, and committed them as abo's, so that
/// abo's last commit held them and nothing put them back. Restore puts
/// back every file abo's last commit holds, read or not (MODEL §8, P3).
#[test]
fn restore_on_books_abo_cannot_read_puts_back_their_documents() {
    let dir = books("r9-unread-documents", &["--vat", "none"]);
    invoice(&dir, "2027-0001", "2027-02-01", "100");
    let doc = bill(&dir, "Acme", "2027-02-02", "50");
    let (pdf, scan) = (std::fs::read(dir.join("invoices/2027/2027-0001.pdf")).unwrap(), std::fs::read(dir.join(&doc)).unwrap());
    let j = read(&dir, "journal/2027.journal");
    let mut f = std::fs::OpenOptions::new().append(true).open(dir.join("invoices/2027/2027-0001.pdf")).unwrap();
    f.write_all(b"junk\n").unwrap();
    std::fs::write(dir.join(&doc), b"%PDF-1.4\n% another\n%%EOF\n").unwrap();
    std::fs::write(dir.join("journal/2027.journal"), format!("{j}\n2027-02-03 Copy\n    ; id: 1\n    Expenses:General  1 EUR\n    Assets:Bank\n")).unwrap();
    by_hand(&dir, "careless");
    assert!(checked(&dir).contains("cannot be read"));
    let said = ok(&dir, &["restore"]);
    assert!(said.contains("invoices/2027/2027-0001.pdf") && said.contains(&doc), "{said}");
    assert_eq!(std::fs::read(dir.join("invoices/2027/2027-0001.pdf")).unwrap(), pdf);
    assert_eq!(std::fs::read(dir.join(&doc)).unwrap(), scan);
    assert_eq!(read(&dir, "journal/2027.journal"), j);
    assert!(ok(&dir, &["check"]).contains("No problems"));
    clean(&dir);
}

/// The same, with an invoice's `.json` and PDF abo's last commit does not
/// hold, as a rebase onto another copy's line brings: restore committed
/// them as abo's, and the next invoice was refused. They are taken out,
/// as on books read (MODEL §8, P3).
#[test]
fn restore_on_books_abo_cannot_read_takes_out_an_invoice_its_last_commit_lacks() {
    let dir = books("r9-unread-stray", &["--vat", "none"]);
    invoice(&dir, "2027-0001", "2027-02-01", "100");
    let j = read(&dir, "journal/2027.journal");
    for ext in ["json", "pdf"] {
        std::fs::copy(dir.join(format!("invoices/2027/2027-0001.{ext}")), dir.join(format!("invoices/2027/2027-0002.{ext}"))).unwrap();
    }
    std::fs::write(dir.join("journal/2027.journal"), format!("{j}\n2027-02-03 Copy\n    ; id: 1\n    Expenses:General  1 EUR\n    Assets:Bank\n")).unwrap();
    git(&dir, &["add", "-A"]);
    by_hand(&dir, "from another copy");
    let said = ok(&dir, &["restore"]);
    assert!(said.contains("invoices/2027/2027-0002.json") && said.contains("invoices/2027/2027-0002.pdf"), "{said}");
    assert!(!dir.join("invoices/2027/2027-0002.json").exists() && !dir.join("invoices/2027/2027-0002.pdf").exists());
    assert_eq!(read(&dir, "journal/2027.journal"), j);
    assert!(ok(&dir, &["check"]).contains("No problems"));
    invoice(&dir, "2027-0002", "2027-02-05", "10");
}

/// A bill with a comment, `Checked by T`, and its block as abo wrote it.
fn commented_bill(name: &str) -> (PathBuf, String) {
    let dir = books(name, &["--vat", "none"]);
    ok(&dir, &["partner", "add", "sup", "--name", "Supplier", "--ni"]);
    ok(&dir, &["bill", "--date", "2027-02-05", "--desc", "Tool", "--partner", "sup", "Expenses:General 12", "Liabilities:Payable"]);
    ok(&dir, &["comment", "1", "Checked by T"]);
    let j = read(&dir, "journal/2027.journal");
    assert!(j.contains(&signed(&j, "    ; partner: sup\n    ; comment: 1\n    ;   Checked by T\n")), "{j}");
    (dir, j)
}

/// Comment `id`'s tag in the journal `j`, with its writer's lines under
/// it (MODEL §7.2).
fn tagged(j: &str, id: usize) -> String {
    let tag = format!("    ; comment: {id}\n");
    let at = j.find(&tag).unwrap_or_else(|| panic!("no comment {id}: {j}"));
    let n: usize = j[at + tag.len()..].split_inclusive('\n').take_while(|l| ["    ; by:", "    ; user:", "    ; at:"].iter().any(|p| l.starts_with(p))).map(str::len).sum();
    j[at..at + tag.len() + n].to_string()
}

/// `p`, a text of the journal `j` written with each comment's tag alone,
/// with its writer's lines under the tag, as `j` has them.
fn signed(j: &str, p: &str) -> String {
    (1..10).filter(|id| j.contains(&format!("    ; comment: {id}\n"))).fold(p.to_string(), |p, id| p.replace(&format!("    ; comment: {id}\n"), &tagged(j, id)))
}

/// A tag line moved by hand between `; comment: 1` and its text: restore
/// wrote the comment with no text, its text lost from HEAD, and tidy then
/// refused (I-N1). Since round 10 the tag is the entry's there, and the
/// comment's text passes over it (MODEL §2.11): tidy writes it back.
#[test]
fn restore_keeps_a_comments_text_where_a_tag_line_was_moved_into_it() {
    let (dir, j) = commented_bill("r9-comment-moved");
    std::fs::write(dir.join("journal/2027.journal"), j.replacen("    ; partner: sup\n    ; comment: 1\n", "    ; comment: 1\n    ; partner: sup\n", 1)).unwrap();
    by_hand(&dir, "two lines swapped");
    ok(&dir, &["tidy"]);
    assert_eq!(read(&dir, "journal/2027.journal"), j);
    assert!(ok(&dir, &["check"]).contains("No problems"));
    assert!(ok(&dir, &["comments"]).contains("Checked by T"));
}

/// A character typed at the start of a comment's text line, indented or
/// at the line's start: the same. The comment's text is the latest
/// committed; what follows the garbled line's `;` is that text's line,
/// written in its place and kept as no note beside it (MODEL §8, round 10).
#[test]
fn restore_keeps_a_comments_text_where_its_line_was_garbled() {
    for (name, typed) in [("r9-comment-garbled", "  7 ;   Checked by T"), ("r9-comment-garbled-col0", "7   ;   Checked by T")] {
        let (dir, j) = commented_bill(name);
        std::fs::write(dir.join("journal/2027.journal"), j.replacen("    ;   Checked by T", typed, 1)).unwrap();
        by_hand(&dir, "a typo");
        ok(&dir, &["restore"]);
        assert_eq!(read(&dir, "journal/2027.journal"), j, "{name}");
        assert!(ok(&dir, &["check"]).contains("No problems"), "{name}");
        assert!(ok(&dir, &["comments"]).contains("Checked by T"), "{name}");
    }
}

/// Whitespace hledger reads as form on a line of abo's — a posting
/// indented three spaces, six, or by a tab before them; a space after a
/// tag's value — made the books unreadable, said at the date line, and
/// no command mended it. abo reads a year's journal as hledger does:
/// indentation and space at a line's end are form, said at their line,
/// which tidy writes as abo does (MODEL §8).
#[test]
fn whitespace_hledger_reads_as_form_is_form() {
    let dir = books("r9-whitespace", &["--vat", "none"]);
    invoice(&dir, "2027-0001", "2027-02-01", "100");
    ok(&dir, &["post", "--date", "2027-02-04", "--desc", "Ink", "Expenses:General 3", "Assets:Bank"]);
    let j = read(&dir, "journal/2027.journal");
    let lines: Vec<&str> = j.lines().collect();
    let posting = lines.iter().position(|l| l.starts_with("    Expenses:General")).unwrap();
    let id = lines.iter().position(|l| *l == "    ; id: 2").unwrap();
    let inv = lines.iter().position(|l| *l == "    ; invoice: 2027-0001").unwrap();
    let typed = |at: usize, line: String| lines.iter().enumerate().map(|(i, l)| if i == at { format!("{line}\n") } else { format!("{l}\n") }).collect::<String>();
    let p = lines[posting].trim_start();
    for (at, line) in [(posting, format!("   {p}")), (posting, format!("      {p}")), (posting, format!("\t    {p}")), (id, "    ; id: 2 ".to_string()), (inv, "    ; invoice: 2027-0001 ".to_string())] {
        std::fs::write(dir.join("journal/2027.journal"), typed(at, line.clone())).unwrap();
        by_hand(&dir, "whitespace");
        let said = checked(&dir);
        assert!(said.contains(&format!("journal/2027.journal:{}: not as abo writes it", at + 1)) && said.contains("is form") && !said.contains("cannot be read") && !said.contains("abo restore"), "{line:?}: {said}");
        ok(&dir, &["tidy"]);
        assert_eq!(read(&dir, "journal/2027.journal"), j, "{line:?}");
    }
    // A line that cannot be read is said at its line, not the date line.
    let bad = lines.iter().position(|l| l.starts_with("    Assets:Bank")).unwrap();
    std::fs::write(dir.join("journal/2027.journal"), typed(bad, "    Assets:Bank  three EUR".to_string())).unwrap();
    by_hand(&dir, "a word");
    let said = checked(&dir);
    assert!(said.contains(&format!("journal/2027.journal:{}: ", bad + 1)) && said.contains("cannot be read"), "{said}");
}

// ---- found by the careless-user swarm on 8d75f2d (round 9): money ----

/// A credit's VAT, taken back at its cost in BTC, was given out of the
/// earliest lot of BTC the company held, a wallet's bought at 100 EUR, not
/// out of the VAT the bill took in at 150 EUR: the payment from the wallet
/// then realised 31.58 EUR where it realises 30.00. By `fifo` the credit
/// gives out of the bill's own VAT first (N3, §5.2).
#[test]
fn a_credits_vat_is_given_out_of_what_its_bill_took_in() {
    let dir = books("r9-credit-vat-lot", &[]);
    ok(&dir, &["commodity", "add", "BTC", "8"]);
    ok(&dir, &["account", "add", "Assets:Wallet"]);
    ok(&dir, &["account", "add", "Income:ExchangeGains"]);
    ok(&dir, &["account", "add", "Expenses:ExchangeLosses"]);
    ok(&dir, &["post", "--date", "2027-01-01", "--desc", "buy", "Assets:Wallet 2 BTC @@ 200.00 EUR", "Assets:Bank"]);
    ok(&dir, &["bill", "--date", "2027-02-01", "--desc", "Miner", "Expenses:General 1 BTC @@ 150.00 EUR", "Assets:VAT:Input 0.2 BTC @@ 30.00 EUR", "Liabilities:Payable -1.2 BTC @@ 180.00 EUR"]);
    ok(&dir, &["write-off", "2", "--credit", "--amount", "0.6", "--to", "Expenses:General", "--date", "2027-02-02"]);
    ok(&dir, &["pay", "2", "--from", "Assets:Wallet", "--date", "2027-02-03"]);
    let pl = ok(&dir, &["pl"]).split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(pl.contains("Exchange differences realised 30.00 EUR"), "{pl}");
}

/// A bill in JPY whose VAT in JPY has a cost of its own, 500 JPY at 4.00
/// EUR beside an expense of 500 JPY at 1.00 EUR: the VAT was held at the
/// expense's rate, 1.00 EUR, and a credit on the bill then realised 0.20
/// EUR. Each posting to an asset or a liability is taken in at its own cost.
#[test]
fn a_bills_vat_is_held_at_its_own_cost() {
    let dir = books("r9-bill-vat-cost", &[]);
    ok(&dir, &["commodity", "add", "JPY", "0"]);
    ok(&dir, &["bill", "--date", "2027-03-01", "--desc", "T", "Expenses:General 500 JPY @@ 1.00 EUR", "Assets:VAT:Input 500 JPY @@ 4.00 EUR", "Liabilities:Payable -1000 JPY @@ 5.00 EUR"]);
    let bs = ok(&dir, &["bs", "2027-12-31"]).split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(bs.contains("Assets:VAT:Input 500 JPY (4.00 EUR)") && bs.contains("1 000 JPY (5.00 EUR)"), "{bs}");
    ok(&dir, &["write-off", "1", "--credit", "--amount", "300", "--to", "Expenses:General", "--date", "2027-03-03"]);
    assert!(!ok(&dir, &["pl"]).contains("realised"));
    // 10000 JPY at 61.20 EUR, its VAT 1000 JPY at 6.25: half credited, the
    // half left of each at what it was booked at less what went.
    let dir = books("r9-bill-vat-cost-2", &[]);
    ok(&dir, &["commodity", "add", "JPY", "0"]);
    ok(&dir, &["bill", "--date", "2027-03-01", "--desc", "T", "Expenses:General 10000 JPY @@ 61.20 EUR", "Assets:VAT:Input 1000 JPY @@ 6.25 EUR", "Liabilities:Payable -11000 JPY @@ 67.45 EUR"]);
    ok(&dir, &["write-off", "1", "--credit", "--amount", "5500", "--to", "Expenses:General", "--date", "2027-03-03"]);
    assert!(!ok(&dir, &["pl"]).contains("realised"));
    let bs = ok(&dir, &["bs", "2027-12-31"]).split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(bs.contains("Assets:VAT:Input 500 JPY (3.12 EUR)") && bs.contains("5 500 JPY (33.72 EUR)"), "{bs}");
}

/// A payment and a write-off of a part of a debt at a cost of nought, the
/// parts before having taken all its cost, which I-E2 allows, could not be
/// reverted: their reversals were refused by I-E2. A reversal of such a
/// posting, and a reversal of that, is allowed too.
#[test]
fn a_part_at_a_cost_of_nought_is_reverted() {
    let dir = books("r9-revert-nought", &[]);
    ok(&dir, &["commodity", "add", "JPY", "0"]);
    ok(&dir, &["account", "add", "Expenses:ExchangeLosses"]);
    ok(&dir, &["bill", "--date", "2027-03-01", "--desc", "T", "Expenses:General 10 JPY @@ 0.05 EUR", "Liabilities:Payable -10 JPY @@ 0.05 EUR"]);
    for _ in 0..6 {
        ok(&dir, &["pay", "1", "--amount", "1", "--cost", "0.01 EUR", "--date", "2027-03-02"]);
    }
    assert!(flat(&dir).contains("Liabilities:Payable:JPY 1 JPY @@ 0.00 EUR"), "{}", flat(&dir));
    ok(&dir, &["revert", "7", "--date", "2027-03-04"]);
    ok(&dir, &["revert", "8", "--date", "2027-03-04"]);
    ok(&dir, &["revert", "9", "--date", "2027-03-04"]);
    ok(&dir, &["write-off", "1", "--to", "Expenses:General", "--date", "2027-03-05"]);
    ok(&dir, &["revert", "11", "--date", "2027-03-05"]);
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// compare-books said a partner's difference on a day the old books settle
/// debts with postings of other sizes than abo's: one invoice paid in two
/// transfers, two invoices paid by one. Of a partner's day, the books agree
/// where the old books' debits and credits are the new books' with some of
/// its debts paid when they came netted; an invoice booked to another
/// partner that day is said still.
#[test]
fn compare_books_takes_a_days_debts_settled_in_other_sizes() {
    if Command::new("python3").arg("--version").output().is_err() {
        eprintln!("python3 is not there: compare-books not run");
        return;
    }
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/compare-books.py");
    let old = "account Assets:Bank\naccount Assets:Receivables:Globex\naccount Income:Services\naccount Equity:Capital\n\n\
        2027-03-03 Globex inv:A\n    Assets:Receivables:Globex  EUR 100.00\n    Income:Services\n\n\
        2027-03-03 Globex pays A, two transfers\n    Assets:Bank  EUR 100.00\n    Assets:Receivables:Globex  EUR -60.00\n    Assets:Receivables:Globex  EUR -40.00\n\n\
        2027-04-07 Globex inv:B\n    Assets:Receivables:Globex  EUR 50.00\n    Income:Services\n\n\
        2027-04-07 Globex inv:C\n    Assets:Receivables:Globex  EUR 70.00\n    Income:Services\n\n\
        2027-04-07 Globex pays B and C\n    Assets:Bank  EUR 120.00\n    Assets:Receivables:Globex  EUR -120.00\n";
    for (to, agree) in [("globex", true), ("initech", false)] {
        let dir = books(&format!("r9-compare-sizes-{to}"), &["--vat", "none"]);
        let path = dir.parent().unwrap().join("old.journal");
        std::fs::write(&path, old).unwrap();
        ok(&dir, &["account", "add", "Income:Services"]);
        ok(&dir, &["partner", "add", "globex", "--name", "Globex", "--ni"]);
        ok(&dir, &["partner", "add", "initech", "--name", "Initech", "--ni"]);
        for (n, date, amount, who) in [("A", "2027-03-03", "100.00", "globex"), ("B", "2027-04-07", "50.00", "globex"), ("C", "2027-04-07", "70.00", to)] {
            ok(&dir, &["book-invoice", "--number", n, "--date", date, "--desc", n, "--partner", who, &format!("Assets:Receivable {amount}"), "Income:Services"]);
            ok(&dir, &["pay", "--number", n, "--from", "Assets:Bank", "--date", date]);
        }
        let o = Command::new("python3").arg("-I").arg(&script).arg(&path).arg(&dir).args(["--alias", "Assets:Receivables:Globex=Assets:Receivable", "--partner", "Assets:Receivables:Globex=globex"]).output().unwrap();
        let said = String::from_utf8_lossy(&o.stdout);
        if agree {
            assert!(o.status.success() && said.contains("The books agree at every month end."), "{said}{}", err(&o));
        } else {
            assert!(!o.status.success() && said.contains("2027-04-30 Assets:Receivables:Globex (partner globex) EUR debited in the month: OLD 120.00, NEW 50.00, difference -70.00"), "{said}{}", err(&o));
        }
    }
}

// ---- found by the careless-user swarm on c6b4cc0 (round 10), policy ----

/// A document under bills/ that no line of its index names, committed by
/// hand: abo's next commit took it in, and the `git rm` advised then was a
/// document of abo's taken out, which restore put back, without end. abo
/// commits only documents an index line names: one none names is a
/// protected difference, which `abo restore` takes out, on books read or
/// not (MODEL §8, P2, P3).
#[test]
fn a_document_no_index_line_names_is_taken_out_by_restore() {
    for unreadable in [false, true] {
        let dir = books(&format!("r10-stray-document-{unreadable}"), &["--vat", "none"]);
        let doc = bill(&dir, "Acme", "2027-02-02", "50");
        let stray = doc.replace("acme", "stray");
        assert_ne!(stray, doc);
        std::fs::copy(dir.join(&doc), dir.join(&stray)).unwrap();
        if unreadable {
            let index = read(&dir, "bills/index");
            std::fs::write(dir.join("bills/index"), format!("{index}garbage line\n")).unwrap();
        }
        git(&dir, &["add", "-A"]);
        by_hand(&dir, "a stray document");
        if !unreadable {
            assert!(checked(&dir).contains(&format!("{stray}: a document committed that no line of bills/index names")), "{}", checked(&dir));
            refused(&dir, &["post", "--date", "2027-03-01", "--desc", "Pens", "Expenses:General 3", "Assets:Bank"], "abo restore");
        }
        let said = ok(&dir, &["restore"]);
        assert!(said.contains(&stray), "{said}");
        assert!(!dir.join(&stray).exists() && dir.join(&doc).exists());
        assert!(!git_out(&dir, &["ls-tree", "-r", "--name-only", "refs/abo/last"]).contains(&stray));
        assert!(ok(&dir, &["check"]).contains("No problems"));
        clean(&dir);
    }
}

/// A tag line moved under `; comment: N`, past its text or between: tidy
/// wrote the tag twice, once as a note holding a tag of abo's own, and
/// refused its own books. Under `; id:` and above the postings, a tag of
/// abo's own is the entry's wherever it stands among the comments, and a
/// comment's text passes over it (MODEL §2.11): tidy writes the block
/// back as abo wrote it, and nothing is restored.
#[test]
fn a_tag_line_among_a_comments_lines_is_the_entrys_tag() {
    for (name, from, to) in [
        ("r10-tag-under-comment", "    ; partner: sup\n    ; comment: 1\n    ;   Checked by T\n", "    ; comment: 1\n    ;   Checked by T\n    ; partner: sup\n"),
        ("r10-tag-in-comment", "    ; partner: sup\n    ; comment: 1\n", "    ; comment: 1\n    ; partner: sup\n"),
    ] {
        let (dir, j) = commented_bill(name);
        std::fs::write(dir.join("journal/2027.journal"), j.replacen(&signed(&j, from), &signed(&j, to), 1)).unwrap();
        by_hand(&dir, "a line moved");
        let said = checked(&dir);
        assert!(said.contains("not as abo writes it") && !said.contains("abo restore") && !said.contains("a note holds"), "{name}: {said}");
        ok(&dir, &["tidy"]);
        assert_eq!(read(&dir, "journal/2027.journal"), j, "{name}");
        assert!(ok(&dir, &["check"]).contains("No problems"), "{name}");
    }
}

/// A comment's text corrected by hand and committed, then its line taken
/// out: restore wrote the text of abo's last commit, the correction gone
/// from HEAD unsaid. Since Redesign A the correction is itself a protected
/// difference, and restore writes abo's last commit's text, naming the
/// hand commits; git holds the correction (MODEL §8, P3).
#[test]
fn restore_writes_a_comments_text_as_abos_last_commit_holds_it() {
    let (dir, j) = commented_bill("r10-comment-corrected");
    let corrected = j.replacen(";   Checked by T", ";   Checked by T, twice", 1);
    std::fs::write(dir.join("journal/2027.journal"), &corrected).unwrap();
    by_hand(&dir, "my comment corrected");
    assert!(checked(&dir).contains("`abo restore`"));
    std::fs::write(dir.join("journal/2027.journal"), corrected.replacen("    ;   Checked by T, twice\n", "", 1)).unwrap();
    by_hand(&dir, "a line taken out");
    let hands = git_out(&dir, &["log", "--format=%h", "-2"]).split_whitespace().collect::<Vec<_>>().join(" ");
    let said = ok(&dir, &["restore"]);
    assert!(said.contains(&format!("`git show {hands}` shows what was taken out")), "{said}");
    assert_eq!(read(&dir, "journal/2027.journal"), j);
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// A comment taken out by hand and put back by `abo restore`: said as
/// written by who ran restore. Its writer is written under it, and
/// restore puts those lines back with it (MODEL §2.10).
#[test]
fn a_comment_restored_is_its_writers() {
    let dir = books("r10-restore-author", &["--vat", "none"]);
    let who = |name: &str, date: &str, args: &[&str]| {
        git(&dir, &["config", "user.name", name]);
        git(&dir, &["config", "user.email", &format!("{name}@example.invalid")]);
        let o = Command::new(args[0]).args(&args[1..]).current_dir(&dir).env("ABO_TODAY", TODAY).stdin(Stdio::null())
            .env("GIT_AUTHOR_NAME", name).env("GIT_AUTHOR_EMAIL", format!("{name}@example.invalid")).env("GIT_AUTHOR_DATE", date)
            .env("GIT_COMMITTER_NAME", name).env("GIT_COMMITTER_EMAIL", format!("{name}@example.invalid")).env("GIT_COMMITTER_DATE", date)
            .output().unwrap();
        assert!(o.status.success(), "{args:?}: {}", err(&o));
    };
    let abo = env!("CARGO_BIN_EXE_abo");
    who("alice", "2027-03-01T10:00:00", &[abo, "bill", "--date", "2027-02-05", "--desc", "Tool", "Expenses:General 12", "Liabilities:Payable"]);
    who("alice", "2027-03-01T10:00:00", &[abo, "comment", "1", "Checked by alice"]);
    let j = read(&dir, "journal/2027.journal");
    std::fs::write(dir.join("journal/2027.journal"), j.replacen(&signed(&j, "    ; comment: 1\n    ;   Checked by alice\n"), "", 1)).unwrap();
    who("bob", "2027-03-05T10:00:00", &["git", "commit", "-qam", "oops"]);
    who("carol", "2027-03-09T10:00:00", &[abo, "restore"]);
    assert_eq!(read(&dir, "journal/2027.journal"), j);
    let said = ok(&dir, &["comments"]);
    assert!(said.contains("alice") && !said.contains("carol"), "{said}");
}

/// A comment's one text line taken out, swapped with its tag, or given
/// one space after `;`: check and tidy read the comment empty (I-N1), and
/// restore found nothing to put back. A comment no line of whose text says
/// something is a protected difference; since Redesign A as every change
/// in an entry abo wrote, which restore puts back whole (MODEL §8).
#[test]
fn a_comment_whose_text_says_nothing_is_restored() {
    for (name, from, to) in [
        ("r10-comment-text-gone", "    ;   Checked by T\n", ""),
        ("r10-comment-text-swapped", "    ; comment: 1\n    ;   Checked by T\n", "    ;   Checked by T\n    ; comment: 1\n"),
        ("r10-comment-text-one-space", "    ;   Checked by T\n", "    ; Checked by T\n"),
    ] {
        let (dir, j) = commented_bill(name);
        std::fs::write(dir.join("journal/2027.journal"), j.replacen(&signed(&j, from), &signed(&j, to), 1)).unwrap();
        by_hand(&dir, "a comment's line");
        let said = checked(&dir);
        assert!(said.contains("entry 1, \"Tool\" on 2027-02-05, which abo's last commit holds, was changed by hand") && said.contains("`abo restore`"), "{name}: {said}");
        ok(&dir, &["restore"]);
        assert_eq!(read(&dir, "journal/2027.journal"), j, "{name}");
        assert!(ok(&dir, &["check"]).contains("No problems"), "{name}");
    }
}

/// A comment's blank middle line garbled, `    #` or `    x`: restore
/// wrote its first line alone, the lines after the garbled one written
/// nowhere. Since Redesign A restore writes the entry back whole, every
/// line of the comment as abo's last commit holds it (MODEL §8).
#[test]
fn a_comments_line_after_a_garbled_one_is_put_back() {
    for typed in ["    #", "    x"] {
        let dir = books(&format!("r10-comment-garbled-{}", typed.trim()), &["--vat", "none"]);
        ok(&dir, &["bill", "--date", "2027-02-05", "--desc", "Tool", "Expenses:General 12", "Liabilities:Payable"]);
        ok(&dir, &["comment", "1", "Customer asked: split it?\n\nyes, later"]);
        let j = read(&dir, "journal/2027.journal");
        std::fs::write(dir.join("journal/2027.journal"), j.replacen("split it?\n    ;\n", &format!("split it?\n{typed}\n"), 1)).unwrap();
        by_hand(&dir, "a garbled line");
        ok(&dir, &["restore"]);
        assert_eq!(read(&dir, "journal/2027.journal"), j, "{typed}");
        assert!(ok(&dir, &["check"]).contains("No problems"), "{typed}");
    }
}

/// An id line given other indentation, three spaces or a tab: the entry
/// was read as one typed by hand, and restore was "a bug in abo". The id
/// line is read in its form as every line is (MODEL §7.2, §8): form, said
/// at its line, which tidy writes as abo does.
#[test]
fn an_id_lines_indentation_is_form() {
    let (dir, j) = commented_bill("r10-id-indented");
    for typed in ["   ; id: 1", "\t; id: 1", "      ; id: 1"] {
        std::fs::write(dir.join("journal/2027.journal"), j.replacen("    ; id: 1\n", &format!("{typed}\n"), 1)).unwrap();
        by_hand(&dir, "indented");
        let said = checked(&dir);
        assert!(said.contains("journal/2027.journal:2: not as abo writes it") && said.contains("is form") && !said.contains("abo restore") && !said.contains("abo did not write"), "{typed:?}: {said}");
        ok(&dir, &["tidy"]);
        assert_eq!(read(&dir, "journal/2027.journal"), j, "{typed:?}");
    }
}

/// An entry's id line taken out, or joined to its date line: restore wrote
/// the entry back and kept its own tag lines beside it as notes, books abo
/// then refused. The block is the entry's, its id line changed: since
/// Redesign A written back whole, once (MODEL §8).
#[test]
fn restore_takes_an_entrys_own_lines_as_its_own() {
    for (name, from, to) in [("r10-id-taken-out", "    ; id: 1\n", ""), ("r10-id-joined", "2027-02-05 Tool\n    ; id: 1\n", "2027-02-05 Tool    ; id: 1\n")] {
        let (dir, j) = commented_bill(name);
        std::fs::write(dir.join("journal/2027.journal"), j.replacen(&signed(&j, from), &signed(&j, to), 1)).unwrap();
        by_hand(&dir, "the id line");
        ok(&dir, &["restore"]);
        assert_eq!(read(&dir, "journal/2027.journal"), j, "{name}");
        assert!(ok(&dir, &["check"]).contains("No problems"), "{name}");
    }
}

// ---- found by the careless-user swarm on c6b4cc0 (round 10): money ----

/// A credit whose share of the bill's VAT has a cost of nought was refused
/// by I-E2, the bill left uncreditable: 11 KRW of 110 000 takes back 1 KRW
/// of VAT, at 0.00065 EUR, 0.00 to the cent; and the last credit of a bill
/// whose VAT's cost the one before took all of. I-E2 allows a cost of
/// nought wherever abo works it out as a share of what the debt booked,
/// and on the reversal of it; a cost of nought typed is refused still.
#[test]
fn a_credits_vat_at_a_cost_of_nought_is_taken() {
    let dir = books("r10-vat-nought", &[]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["commodity", "add", "KRW", "0"]);
    ok(&dir, &["account", "add", "Expenses:Software"]);
    ok(&dir, &["bill", "--date", "2027-02-01", "--desc", "K", "Expenses:Software 100000 KRW @@ 65.00 EUR", "Assets:VAT:Input 10000 KRW @@ 6.50 EUR", "Liabilities:Payable -110000 KRW @@ 71.50 EUR"]);
    ok(&dir, &["write-off", "1", "--credit", "--amount", "11", "--to", "Expenses:Software", "--date", "2027-02-02"]);
    assert!(flat(&dir).contains("Assets:VAT:Input -1 KRW @@ 0.00 EUR"), "{}", flat(&dir));
    ok(&dir, &["bill", "--date", "2027-02-01", "--desc", "U", "Expenses:Software 1.00 USD @@ 0.01 EUR", "Assets:VAT:Input 0.10 USD @@ 0.01 EUR", "Liabilities:Payable -1.10 USD @@ 0.02 EUR"]);
    ok(&dir, &["write-off", "3", "--credit", "--amount", "0.55", "--to", "Expenses:Software", "--date", "2027-02-03"]);
    ok(&dir, &["write-off", "3", "--credit", "--to", "Expenses:Software", "--date", "2027-02-04"]);
    assert!(flat(&dir).contains("Assets:VAT:Input:USD -0.05 USD @@ 0.00 EUR"), "{}", flat(&dir));
    // The VAT and its cost back exactly, the last part at what is left.
    let o = Command::new("hledger").args(["-f", "journal/main.journal", "bal", "-B", "-N", "--flat", "Assets:VAT:Input:USD", "Liabilities:Payable:USD"]).current_dir(&dir).output();
    if let Ok(o) = o {
        assert!(o.status.success() && String::from_utf8_lossy(&o.stdout).trim().lines().all(|l| l.trim_start().starts_with('0')), "{}", String::from_utf8_lossy(&o.stdout));
    }
    ok(&dir, &["revert", "5", "--date", "2027-02-05"]);
    ok(&dir, &["revert", "2", "--date", "2027-02-05"]);
    assert!(ok(&dir, &["check"]).contains("No problems"));
    // A cost of nought typed: refused.
    refused(&dir, &["bill", "--date", "2027-02-06", "--desc", "T", "Expenses:Software 1.00 USD @@ 0.00 EUR", "Liabilities:Payable -1.00 USD @@ 0.00 EUR"], "I-E2");
    ok(&dir, &["bill", "--date", "2027-02-06", "--desc", "N", "Assets:Bank 10.00 USD", "Liabilities:Payable -10.00 USD"]);
    refused(&dir, &["pay", "8", "--from", "Assets:Cash", "--cost", "0.00 EUR", "--date", "2027-02-07"], "I-E2");
}

/// compare-books, of compare-books.py for the old and new books given,
/// with `--alias` and `--partner` as given: whether it passed, and what it
/// said. None where python3 is not there.
fn compare_books(dir: &Path, old: &str, args: &[&str]) -> Option<(bool, String)> {
    if Command::new("python3").arg("--version").output().is_err() {
        eprintln!("python3 is not there: compare-books not run");
        return None;
    }
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/compare-books.py");
    let path = dir.parent().unwrap().join("old.journal");
    std::fs::write(&path, old).unwrap();
    let o = Command::new("python3").arg("-I").arg(&script).arg(&path).arg(dir).args(args).output().unwrap();
    Some((o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), err(&o))))
}

/// compare-books, on a partner's day the books disagree, netted the new
/// books' invoice paid when it came and counted the old books' postings
/// as they are: an invoice the new books date a day later said as a
/// difference, and an invoice of 100.00 the old books lack hidden by it.
/// On such a day each book's postings count as they are.
#[test]
fn compare_books_counts_a_disagreeing_day_alike_in_both() {
    let old = "account Assets:Bank\naccount Assets:Receivables:Globex\naccount Income:Services\n\n\
        2027-01-05 Globex invoice A\n    Assets:Receivables:Globex  100.00 EUR\n    Income:Services\n\n\
        2027-01-05 Globex pays A\n    Assets:Bank  100.00 EUR\n    Assets:Receivables:Globex\n\n\
        2027-01-05 Globex invoice E\n    Assets:Receivables:Globex  30.00 EUR\n    Income:Services\n";
    let args = ["--alias", "Assets:Receivables:Globex=Assets:Receivable", "--partner", "Assets:Receivables:Globex=globex"];
    for more in [false, true] {
        let dir = books(&format!("r10-compare-day-{more}"), &["--vat", "none"]);
        ok(&dir, &["account", "add", "Income:Services"]);
        ok(&dir, &["partner", "add", "globex", "--name", "Globex", "--ni"]);
        let mut invoices = vec![("A", "2027-01-05", "100.00", Some("2027-01-05")), ("E", "2027-01-06", "30.00", None)];
        if more {
            invoices.push(("B", "2027-01-10", "100.00", Some("2027-01-12")));
        }
        for (n, date, amount, paid) in invoices {
            ok(&dir, &["book-invoice", "--number", n, "--date", date, "--due", "2027-02-28", "--desc", n, "--partner", "globex", &format!("Assets:Receivable {amount}"), "Income:Services"]);
            if let Some(p) = paid {
                ok(&dir, &["pay", "--number", n, "--from", "Assets:Bank", "--date", p]);
            }
        }
        let Some((passed, said)) = compare_books(&dir, old, &args) else { return };
        if more {
            assert!(!passed && said.contains("2027-01-31 Assets:Receivables:Globex (partner globex) EUR debited in the month: OLD 130.00, NEW 230.00, difference 100.00"), "{said}");
        } else {
            assert!(passed && said.contains("The books agree at every month end."), "{said}");
        }
    }
}

/// compare-books compared each old account of one partner, two
/// `--partner` for one id, with all that partner's postings: never
/// agreeing. The old accounts given one id are summed.
#[test]
fn compare_books_sums_a_partners_old_accounts() {
    let old = "account Assets:Receivables:Acme\naccount Assets:Receivables:Acme Ltd\naccount Income:Services\n\n\
        2027-01-05 Acme invoice 1\n    Assets:Receivables:Acme  100.00 EUR\n    Income:Services\n\n\
        2027-01-20 Acme invoice 2\n    Assets:Receivables:Acme Ltd  40.00 EUR\n    Income:Services\n";
    let dir = books("r10-compare-two", &["--vat", "none"]);
    ok(&dir, &["account", "add", "Income:Services"]);
    ok(&dir, &["partner", "add", "acme", "--name", "Acme", "--ni"]);
    for (n, date, amount) in [("1", "2027-01-05", "100.00"), ("2", "2027-01-20", "40.00")] {
        ok(&dir, &["book-invoice", "--number", n, "--date", date, "--due", "2027-02-28", "--desc", n, "--partner", "acme", &format!("Assets:Receivable {amount}"), "Income:Services"]);
    }
    let args = [
        "--alias", "Assets:Receivables:Acme Ltd=Assets:Receivable", "--alias", "Assets:Receivables:Acme=Assets:Receivable",
        "--partner", "Assets:Receivables:Acme=acme", "--partner", "Assets:Receivables:Acme Ltd=acme",
    ];
    let Some((passed, said)) = compare_books(&dir, old, &args) else { return };
    assert!(passed && said.contains("The books agree at every month end."), "{said}");
    let Some((passed, said)) = compare_books(&dir, &old.replace("40.00", "45.00"), &args) else { return };
    assert!(!passed && said.contains("2027-01-31 Assets:Receivables:Acme + Assets:Receivables:Acme Ltd (partner acme) EUR: OLD 145.00, NEW 140.00, difference -5.00"), "{said}");
}

// ---- found by the careless-user swarm on 9fd7a37 (round 11), policy ----

/// `args` run in `dir` by `name`, author and committer, at `date`.
fn r11_as(dir: &Path, name: &str, date: &str, args: &[&str]) {
    let o = Command::new(args[0]).args(&args[1..]).current_dir(dir).env("ABO_TODAY", TODAY).stdin(Stdio::null())
        .env("GIT_AUTHOR_NAME", name).env("GIT_AUTHOR_EMAIL", format!("{name}@example.invalid")).env("GIT_AUTHOR_DATE", date)
        .env("GIT_COMMITTER_NAME", name).env("GIT_COMMITTER_EMAIL", format!("{name}@example.invalid")).env("GIT_COMMITTER_DATE", date)
        .output().unwrap();
    assert!(o.status.success(), "{args:?}: {}", err(&o));
}

/// Who `abo comments` says wrote comment `id`.
fn r11_writer(dir: &Path, id: usize) -> String {
    let v = json(dir, &["comments"]);
    let c = v["comments"].as_array().unwrap().iter().find(|c| c["id"] == id).unwrap_or_else(|| panic!("no comment {id}: {v}"));
    c["by"].as_str().unwrap_or_default().to_string()
}

/// A comment taken out by hand and put back by restore was said as
/// written by whoever last hand-edited another comment, or by the hand
/// commit before restore: git blame, passing over restore's commit,
/// guessed an older line. A comment's writer is written under it, and
/// restore puts it back as abo's last commit holds it (MODEL §2.10).
#[test]
fn a_restored_comment_is_its_writers_whoever_edited_another() {
    let abo = env!("CARGO_BIN_EXE_abo");
    let dir = books("r11-writer-restored", &["--vat", "none"]);
    ok(&dir, &["partner", "add", "sup", "--name", "Supplier", "--ni"]);
    r11_as(&dir, "anna", "2027-03-01T10:00:00", &[abo, "bill", "--date", "2027-02-03", "--desc", "Rent", "--partner", "sup", "Expenses:General 800", "Liabilities:Payable"]);
    r11_as(&dir, "anna", "2027-03-01T10:00:00", &[abo, "bill", "--date", "2027-02-04", "--desc", "Rent2", "Expenses:General 100", "Liabilities:Payable"]);
    r11_as(&dir, "anna", "2027-03-01T10:01:00", &[abo, "comment", "1", "Ask landlord about the deposit"]);
    r11_as(&dir, "bob", "2027-03-01T10:02:00", &[abo, "comment", "2", "Cancelled"]);
    let j = read(&dir, "journal/2027.journal");
    // Taken out whole; then the tag line joined to the tag above it.
    for (n, from, to) in [(0, "    ; comment: 2\n    ;   Cancelled\n", ""), (1, "    ; bill:\n    ; comment: 2\n", "    ; bill:    ; comment: 2\n")] {
        std::fs::write(dir.join("journal/2027.journal"), j.replacen(&signed(&j, from), &signed(&j, to), 1)).unwrap();
        r11_as(&dir, "dan", &format!("2027-03-0{}T10:00:00", 3 + 2 * n), &["git", "commit", "-qam", "a comment's line"]);
        r11_as(&dir, "carol", &format!("2027-03-0{}T10:00:00", 4 + 2 * n), &[abo, "restore"]);
        assert_eq!(read(&dir, "journal/2027.journal"), j, "{n}");
        assert_eq!((r11_writer(&dir, 1).as_str(), r11_writer(&dir, 2).as_str()), ("anna", "bob"), "{n}");
    }
}

/// A comment's line given other indentation by hand, form alone, and
/// tidied as advised: the hand commit became the comment's writer. Its
/// text as abo reads it is unchanged, so its writer is (MODEL §2.10).
#[test]
fn a_comments_form_changed_leaves_its_writer() {
    let abo = env!("CARGO_BIN_EXE_abo");
    let dir = books("r11-writer-form", &["--vat", "none"]);
    r11_as(&dir, "anna", "2027-03-01T10:00:00", &[abo, "bill", "--date", "2027-02-03", "--desc", "Rent", "Expenses:General 800", "Liabilities:Payable"]);
    r11_as(&dir, "anna", "2027-03-01T10:01:00", &[abo, "comment", "1", "Checked by T"]);
    let j = read(&dir, "journal/2027.journal");
    std::fs::write(dir.join("journal/2027.journal"), j.replacen("    ;   Checked by T\n", "  ;   Checked by T  \n", 1)).unwrap();
    r11_as(&dir, "hand", "2027-03-02T10:00:00", &["git", "commit", "-qam", "re-indented"]);
    assert_eq!(r11_writer(&dir, 1), "anna");
    r11_as(&dir, "tidier", "2027-03-03T10:00:00", &[abo, "tidy"]);
    assert_eq!(read(&dir, "journal/2027.journal"), j);
    assert_eq!(r11_writer(&dir, 1), "anna");
    // Its text changed by hand: a protected difference, which restore
    // puts back, the writer anna still (Redesign A).
    std::fs::write(dir.join("journal/2027.journal"), j.replacen("Checked by T", "Checked by H", 1)).unwrap();
    r11_as(&dir, "hand", "2027-03-04T10:00:00", &["git", "commit", "-qam", "corrected"]);
    assert!(checked(&dir).contains("`abo restore`"));
    r11_as(&dir, "restorer", "2027-03-05T10:00:00", &[abo, "restore"]);
    assert_eq!(read(&dir, "journal/2027.journal"), j);
    assert_eq!(r11_writer(&dir, 1), "anna");
}

/// A file under bills/ or contracts/ named `index`, `*.json` below the
/// top, `.keep`, or any at the top of contracts/ but an agreement's
/// `.toml`, no index line naming it: no protected difference, and taken in
/// by abo's next commit; check said "its line taken out" of a line that
/// never was. Every file there but abo's own is a document (MODEL §8, P2):
/// one no index line names is held up until `abo restore` takes it out.
#[test]
fn every_file_under_bills_and_contracts_but_abos_own_is_a_document() {
    for p in ["bills/2027/index", "bills/2027/receipt.json", "contracts/terms.json", "contracts/signed.pdf", "bills/2027/.keep", "bills/.keep"] {
        let dir = books(&format!("r11-document-{}", p.replace(['/', '.'], "-")), &["--vat", "none"]);
        std::fs::create_dir_all(dir.join(p).parent().unwrap()).unwrap();
        std::fs::write(dir.join(p), "%PDF-1.4\nx\n%%EOF\n").unwrap();
        git(&dir, &["add", "-f", p]);
        by_hand(&dir, "a file by hand");
        let said = checked(&dir);
        assert!(said.contains(&format!("{p}: a document committed that no line of")) && said.contains("`abo restore`") && !said.contains("its line taken out"), "{p}: {said}");
        refused(&dir, &["post", "--date", "2027-03-01", "--desc", "Pens", "Expenses:General 3", "Assets:Bank"], "abo restore");
        assert!(!git_out(&dir, &["ls-tree", "-r", "--name-only", "refs/abo/last"]).contains(p), "{p}");
        ok(&dir, &["restore"]);
        assert!(!dir.join(p).exists(), "{p}");
        assert!(ok(&dir, &["check"]).contains("No problems"), "{p}");
        clean(&dir);
    }
}

/// A note after the year's last entry, that entry changed by hand: restore
/// wrote the entry back below the note, which then stood above it as its
/// own. An entry put back after the last is written above the year's end,
/// which stays last (MODEL §2.11, §8).
#[test]
fn restore_keeps_the_years_end_last() {
    let dir = books("r11-year-end", &["--vat", "none"]);
    ok(&dir, &["post", "--date", "2027-02-01", "--desc", "Pens", "Expenses:General 3", "Assets:Bank"]);
    ok(&dir, &["post", "--date", "2027-03-01", "--desc", "Later", "Expenses:General 1", "Assets:Bank"]);
    let j = format!("{}\n; my note at the year's end\n", read(&dir, "journal/2027.journal"));
    std::fs::write(dir.join("journal/2027.journal"), &j).unwrap();
    by_hand(&dir, "a note at the end");
    ok(&dir, &["tidy"]);
    let j = read(&dir, "journal/2027.journal");
    assert!(j.ends_with("-1.00 EUR\n\n; my note at the year's end\n"), "{j}");
    std::fs::write(dir.join("journal/2027.journal"), j.replace("    Expenses:General                                1.00 EUR", "    Expenses:General                                2.00 EUR").replace("-1.00 EUR", "-2.00 EUR")).unwrap();
    by_hand(&dir, "a careless amount");
    ok(&dir, &["restore"]);
    assert_eq!(read(&dir, "journal/2027.journal"), j);
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// An entry's id line moved into the next entry's block: restore gave
/// both entries that block's notes and left the block without an id
/// beside them, the entry read twice. A block that holds another entry's
/// id too is taken out, and both entries written back whole (MODEL §8).
#[test]
fn an_id_line_moved_into_another_block_goes_back() {
    let (dir, _) = commented_bill("r11-id-moved");
    ok(&dir, &["bill", "--date", "2027-02-06", "--desc", "Hosting", "Expenses:General 7", "Liabilities:Payable"]);
    let j = read(&dir, "journal/2027.journal");
    std::fs::write(dir.join("journal/2027.journal"), j.replacen("    ; id: 1\n", "", 1).replacen("2027-02-06 Hosting\n", "2027-02-06 Hosting\n    ; id: 1\n", 1)).unwrap();
    by_hand(&dir, "an id line moved");
    ok(&dir, &["restore"]);
    assert_eq!(read(&dir, "journal/2027.journal"), j);
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// A comment's tag and text pasted twice: restore merged both texts into
/// one comment, text neither abo's last commit nor the person wrote. A
/// comment's tag written again is one tag, and a line of its text under it
/// that the text above holds already is one line (MODEL §8).
#[test]
fn a_comment_pasted_twice_is_the_comment_once() {
    let (dir, j) = commented_bill("r11-comment-twice");
    let c = &signed(&j, "    ; comment: 1\n    ;   Checked by T\n");
    std::fs::write(dir.join("journal/2027.journal"), j.replacen(c, &format!("{c}{c}"), 1)).unwrap();
    by_hand(&dir, "pasted twice");
    ok(&dir, &["restore"]);
    assert_eq!(read(&dir, "journal/2027.journal"), j);
    assert!(ok(&dir, &["check"]).contains("No problems"));
    assert!(ok(&dir, &["comments"]).matches("Checked by T").count() == 1);
}

// ---- found by the careless-user swarm on 9fd7a37 (round 11): money ----

/// `abo pay --cost '0 EUR'` on a debt booked at a cost in EUR was taken:
/// the part took its share of the debt's cost, 0.00 EUR went from the bank,
/// and the share was booked as an exchange gain or loss. What a payment is
/// given as paid is a cost typed, and is never nought (I-E2), in every
/// commodity, for a bill and an invoice alike; a share of nought abo works
/// out stays allowed.
#[test]
fn a_payment_given_as_paid_nought_is_refused() {
    let dir = books("r11-paid-nought", &[]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["commodity", "add", "CHF", "2"]);
    ok(&dir, &["commodity", "add", "JPY", "0"]);
    ok(&dir, &["account", "add", "Income:ExchangeGains"]);
    ok(&dir, &["account", "add", "Expenses:ExchangeLosses"]);
    ok(&dir, &["price", "add", "2027-01-01", "CHF", "1.05", "EUR"]);
    ok(&dir, &["bill", "--date", "2027-02-01", "--desc", "US", "Expenses:General 100.00 USD @@ 90.00 EUR", "Liabilities:Payable -100.00 USD @@ 90.00 EUR"]);
    for cost in ["0 EUR", "0.00 EUR", "0 CHF", "0.00000000 EUR"] {
        refused(&dir, &["pay", "1", "--amount", "1", "--cost", cost, "--date", "2027-02-02"], "I-E2");
    }
    ok(&dir, &["invoice", "--to", "Nordlicht", "--item", "1|100|Consulting", "--currency", "CHF", "--date", "2027-02-01", "--vat-rate", "0", "--vat-reason", "Export"]);
    for cost in ["0 EUR", "0.00 EUR", "0 USD"] {
        refused(&dir, &["pay", "2", "--amount", "50", "--cost", cost, "--date", "2027-02-02"], "I-E2");
    }
    // Every part of a bill whose cost the parts before took all of: the
    // part at a share of nought, paid with more than nought.
    ok(&dir, &["bill", "--date", "2027-03-01", "--desc", "T", "Expenses:General 10 JPY @@ 0.05 EUR", "Liabilities:Payable -10 JPY @@ 0.05 EUR"]);
    for _ in 0..5 {
        ok(&dir, &["pay", "3", "--amount", "1", "--cost", "0.01 EUR", "--date", "2027-03-02"]);
    }
    refused(&dir, &["pay", "3", "--amount", "1", "--cost", "0 EUR", "--date", "2027-03-02"], "I-E2");
    ok(&dir, &["pay", "3", "--amount", "1", "--cost", "0.01 EUR", "--date", "2027-03-02"]);
    assert!(flat(&dir).contains("Liabilities:Payable:JPY 1 JPY @@ 0.00 EUR"), "{}", flat(&dir));
    ok(&dir, &["write-off", "3", "--amount", "1", "--to", "Expenses:General", "--date", "2027-03-03"]);
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// Exchange differences, realised and not, from `pl` and `bs`: each line's
/// amount, `None` where the line is not shown.
fn exchange_differences(dir: &Path) -> (Option<String>, Option<String>) {
    let line = |out: String, label: &str| out.lines().find(|l| l.contains(label)).map(|l| l.split_whitespace().rev().nth(1).unwrap_or_default().to_string());
    (line(ok(dir, &["pl"]), "differences realised"), line(ok(dir, &["bs", "2027-12-31"]), "not realised"))
}

/// Reverting an earlier part of a foreign debt settled in parts realised
/// the cent between its share and the last part's: of 3 USD booked at
/// 2.00 EUR, paid in parts of 1 USD at 0.67, 0.67 and 0.66, the first
/// reverted realised 0.01 EUR, the parts after it worked out again as
/// though it had never been. The parts keep the shares they took: the
/// reversal gives back 0.67, realising nothing, and 1 USD is owed again at
/// 0.67 EUR (§5.2). The same for parts paid in USD at no cost, for the last
/// part, and for a reversal of a reversal.
#[test]
fn a_part_reverted_gives_back_the_share_it_took() {
    // The bill's cost, the payments' way, the parts reverted, and what is
    // then realised and not: paid in USD held at 0.90, what the dollars
    // given fetched, the parts' shares, less what they cost.
    type Case = (&'static str, bool, &'static [usize], Option<&'static str>, &'static str);
    let cases: [Case; 7] = [
        ("2.00", true, &[2], None, "-0.23"),
        ("0.02", true, &[2], None, "-0.89"),
        ("2.00", true, &[3], None, "-0.23"),
        ("2.00", true, &[4], None, "-0.24"),
        ("2.00", true, &[2, 5], None, ""),
        ("2.00", false, &[3], Some("-0.47"), "-0.23"),
        ("2.00", false, &[5], Some("-0.46"), "-0.24"),
    ];
    for (i, (cost, at_cost, reverted, realised_then, not_realised)) in cases.into_iter().enumerate() {
        let dir = books(&format!("r11-revert-part-{i}"), &[]);
        ok(&dir, &["commodity", "add", "USD", "2"]);
        ok(&dir, &["account", "add", "Income:ExchangeGains"]);
        ok(&dir, &["account", "add", "Expenses:ExchangeLosses"]);
        ok(&dir, &["price", "add", "2027-01-01", "USD", "0.90", "EUR"]);
        if !at_cost {
            ok(&dir, &["post", "--date", "2027-01-10", "--desc", "dollars", "Assets:Bank 10 USD @@ 9.00 EUR", "Equity:Opening"]);
        }
        let bill = if at_cost { "1" } else { "2" };
        ok(&dir, &["bill", "--date", "2027-02-01", "--desc", "T", &format!("Expenses:General 3.00 USD @@ {cost} EUR"), &format!("Liabilities:Payable -3.00 USD @@ {cost} EUR")]);
        for day in ["02", "03", "04"] {
            match at_cost {
                true => ok(&dir, &["pay", bill, "--amount", "1", "--cost", "0.90 EUR", "--date", &format!("2027-02-{day}")]),
                false => ok(&dir, &["pay", bill, "--amount", "1", "--from", "Assets:Bank", "--date", &format!("2027-02-{day}")]),
            };
        }
        let realised_before = exchange_differences(&dir).0;
        for r in reverted {
            ok(&dir, &["revert", &r.to_string(), "--date", "2027-02-05"]);
        }
        let (realised, not) = exchange_differences(&dir);
        assert_eq!(realised.as_deref(), realised_then, "case {i}: the reversal realises nothing on the debt's side");
        assert_eq!(not.unwrap_or_default(), not_realised, "case {i}");
        assert!(ok(&dir, &["check"]).contains("No problems"));
        // What is left paid off: the debt's cost all given back.
        if !not_realised.is_empty() {
            match at_cost {
                true => ok(&dir, &["pay", bill, "--cost", "0.90 EUR", "--date", "2027-02-06"]),
                false => ok(&dir, &["pay", bill, "--from", "Assets:Bank", "--date", "2027-02-06"]),
            };
            assert_eq!(exchange_differences(&dir), (realised_before.clone(), None), "case {i}");
        }
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
}

/// Of 2 USD booked at 2.01 EUR, paid in two parts at 1.01 and 1.00 EUR,
/// the first reverted: 1 USD is owed again at 1.01 EUR, as hledger reads
/// it at cost, not realised 0.11 EUR at 0.90; nothing realised.
#[test]
fn a_part_reverted_is_owed_at_its_share() {
    let dir = books("r11-revert-share", &[]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["account", "add", "Income:ExchangeGains"]);
    ok(&dir, &["account", "add", "Expenses:ExchangeLosses"]);
    ok(&dir, &["price", "add", "2027-01-01", "USD", "0.90", "EUR"]);
    ok(&dir, &["bill", "--date", "2027-02-01", "--desc", "T", "Expenses:General 2.00 USD @@ 2.01 EUR", "Liabilities:Payable -2.00 USD @@ 2.01 EUR"]);
    ok(&dir, &["pay", "1", "--amount", "1", "--cost", "0.90 EUR", "--date", "2027-02-02"]);
    ok(&dir, &["pay", "1", "--amount", "1", "--cost", "0.90 EUR", "--date", "2027-02-03"]);
    ok(&dir, &["revert", "2", "--date", "2027-02-05"]);
    assert_eq!(exchange_differences(&dir), (None, Some("0.11".to_string())));
    let o = Command::new("hledger").args(["-f", "journal/main.journal", "bal", "-B", "-N", "Liabilities"]).current_dir(&dir).output();
    if let Ok(o) = o {
        assert!(String::from_utf8_lossy(&o.stdout).contains("-1.01 EUR"), "{}", String::from_utf8_lossy(&o.stdout));
    }
    // A reversal of the reversal: both parts stand again, the debt settled.
    ok(&dir, &["revert", "4", "--date", "2027-02-06"]);
    assert_eq!(exchange_differences(&dir), (None, None));
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

// ---- found while merging round 11: hledger run in the C locale ----

/// Books holding a letter outside ASCII are read, and reported, where abo is
/// run under the `C` locale, as a service or cron runs it.
#[test]
fn reports_are_made_under_the_c_locale() {
    let dir = books("c-locale", &[]);
    ok(&dir, &["post", "--desc", "Crème brûlée", "Expenses:General  5.00", "Assets:Bank"]);
    let o = Command::new(env!("CARGO_BIN_EXE_abo")).args(["bs"]).current_dir(&dir).env("ABO_TODAY", TODAY).env("LC_ALL", "C").env("LANG", "C").stdin(Stdio::null()).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
}

// ---- found by the careless-user swarm on 7dd58a5 (round 12), policy ----

/// The short hash of `rev` in `dir`.
fn r12_short(dir: &Path, rev: &str) -> String {
    git_out(dir, &["rev-parse", "--short", rev]).trim().to_string()
}

/// A comment's colon, written `꞉` by abo, typed `:` by hand and committed:
/// the hand commit was said its writer, and after the tidy advised, no one
/// ("not committed" on clean books). abo reads `:` and `꞉` alike, so the
/// text as read is unchanged. New text added by hand is, since Redesign
/// A, a protected difference, put back by restore (MODEL §2.10, §8).
#[test]
fn a_colon_typed_by_hand_leaves_a_comments_writer() {
    let abo = env!("CARGO_BIN_EXE_abo");
    let dir = books("r12-colon", &["--vat", "none"]);
    r11_as(&dir, "anna", "2027-03-01T10:00:00", &[abo, "bill", "--date", "2027-02-03", "--desc", "Rent", "Expenses:General 800", "Liabilities:Payable"]);
    r11_as(&dir, "anna", "2027-03-01T10:01:00", &[abo, "comment", "1", "Note: check"]);
    r11_as(&dir, "bob", "2027-03-01T10:02:00", &[abo, "comment", "1", "Paid later"]);
    let j = read(&dir, "journal/2027.journal");
    assert!(j.contains("Note꞉ check"), "{j}");
    std::fs::write(dir.join("journal/2027.journal"), j.replacen("Note꞉ check", "Note: check", 1)).unwrap();
    r11_as(&dir, "hand", "2027-03-02T10:00:00", &["git", "commit", "-qam", "a plain colon"]);
    assert_eq!(r11_writer(&dir, 1), "anna");
    r11_as(&dir, "tidier", "2027-03-03T10:00:00", &[abo, "tidy"]);
    assert_eq!(read(&dir, "journal/2027.journal"), j);
    assert_eq!(r11_writer(&dir, 1), "anna");
    // New text with a colon, and a tag-like one: since Redesign A a
    // protected difference, which restore puts back, bob's still.
    let j2 = read(&dir, "journal/2027.journal").replacen(";   Paid later", ";   Paid later: yes, due: May", 1);
    std::fs::write(dir.join("journal/2027.journal"), &j2).unwrap();
    r11_as(&dir, "dan", "2027-03-04T10:00:00", &["git", "commit", "-qam", "dan adds to bob's comment"]);
    assert!(checked(&dir).contains("`abo restore`"));
    r11_as(&dir, "restorer", "2027-03-05T10:00:00", &[abo, "restore"]);
    assert!(ok(&dir, &["check"]).contains("No problems"));
    assert_eq!(read(&dir, "journal/2027.journal"), j);
    assert_eq!((r11_writer(&dir, 1).as_str(), r11_writer(&dir, 2).as_str()), ("anna", "bob"));
}

/// A hand commit abo cannot read, its id line joined to the next tag and
/// a comment's second line made a note, then restore as advised: the
/// comment said "not committed". Since Redesign A restore writes the
/// comment as abo's last commit holds it, and its writer is the commit of
/// abo's that gave its id (MODEL §2.10).
#[test]
fn a_comment_restored_over_an_unreadable_commit_has_a_writer() {
    let abo = env!("CARGO_BIN_EXE_abo");
    let dir = books("r12-unreadable-writer", &["--vat", "none"]);
    r11_as(&dir, "anna", "2027-03-01T10:00:00", &[abo, "bill", "--date", "2027-02-03", "--desc", "Pens", "Expenses:General 10", "Liabilities:Payable"]);
    r11_as(&dir, "anna", "2027-03-01T10:01:00", &[abo, "comment", "1", "First line\nsecond line"]);
    let j = read(&dir, "journal/2027.journal");
    std::fs::write(dir.join("journal/2027.journal"), j.replacen("    ; id: 1\n    ; bill:\n", "    ; id: 1    ; bill:\n", 1).replacen("    ;   second line", "    ; second line, edited", 1)).unwrap();
    r11_as(&dir, "dan", "2027-03-02T10:00:00", &["git", "commit", "-qam", "dan edits"]);
    r11_as(&dir, "carol", "2027-03-03T10:00:00", &[abo, "restore"]);
    assert!(ok(&dir, &["check"]).contains("No problems"));
    assert_eq!(read(&dir, "journal/2027.journal"), j);
    assert_eq!(r11_writer(&dir, 1), "anna");
}

/// A garble committed by hand, abo unable to read it, taken back by
/// `git revert`: the reverter was said to have written comments they never
/// touched. A commit where a comment is not read is passed over (§2.10).
#[test]
fn a_garble_reverted_leaves_each_comment_its_writer() {
    let abo = env!("CARGO_BIN_EXE_abo");
    for (n, (from, to)) in [("    ; comment: 2", "    ; comment: x"), ("    ; id: 1\n", ""), ("    ; id: 3", "    ; id: x")].into_iter().enumerate() {
        let dir = books(&format!("r12-revert-{n}"), &["--vat", "none"]);
        r11_as(&dir, "t", "2027-03-01T10:00:00", &[abo, "bill", "--date", "2027-02-03", "--desc", "Pens", "Expenses:General 10", "Liabilities:Payable"]);
        r11_as(&dir, "t", "2027-03-01T10:00:00", &[abo, "bill", "--date", "2027-02-05", "--desc", "Ink", "Expenses:General 20", "Liabilities:Payable"]);
        r11_as(&dir, "t", "2027-03-01T10:00:00", &[abo, "post", "--date", "2027-04-01", "--desc", "Lunch", "Expenses:General 30", "Assets:Bank"]);
        r11_as(&dir, "anna", "2027-03-01T10:01:00", &[abo, "comment", "1", "Said by Anna"]);
        r11_as(&dir, "bob", "2027-03-01T10:02:00", &[abo, "comment", "2", "Said by Bob"]);
        let j = read(&dir, "journal/2027.journal");
        let mut g = j.replacen(&signed(&j, from), &signed(&j, to), 1);
        if n == 1 {
            g = g.replacen("    ; id: 2\n", "    ; id: 2\n    ; id: 1\n", 1);
        }
        std::fs::write(dir.join("journal/2027.journal"), g).unwrap();
        r11_as(&dir, "dan", "2027-03-02T10:00:00", &["git", "commit", "-qam", "slip"]);
        assert!(!abo_ok(&dir, &["check"]), "{n}");
        r11_as(&dir, "eve", "2027-03-03T10:00:00", &["git", "revert", "--no-edit", "HEAD"]);
        assert_eq!(read(&dir, "journal/2027.journal"), j, "{n}");
        assert_eq!((r11_writer(&dir, 1).as_str(), r11_writer(&dir, 2).as_str()), ("anna", "bob"), "{n}");
    }
}

/// Whether `abo args` succeeds in `dir`.
fn abo_ok(dir: &Path, args: &[&str]) -> bool {
    abo(dir, args).status.success()
}

/// `; comment:2` and `;id:1`, which hledger reads as the tags: abo read
/// no tag there, and restore gave comment 1 comment 2's text too, signed
/// by who dropped the space. A tag line is read as hledger reads it, the
/// spaces about its colon form, which tidying writes back (MODEL §7.2).
#[test]
fn a_tag_line_is_read_as_hledger_reads_it() {
    let abo = env!("CARGO_BIN_EXE_abo");
    let dir = books("r12-tag-space", &["--vat", "none"]);
    r11_as(&dir, "t", "2027-03-01T10:00:00", &[abo, "bill", "--date", "2027-02-03", "--desc", "Pens", "Expenses:General 10", "Liabilities:Payable"]);
    r11_as(&dir, "anna", "2027-03-01T10:01:00", &[abo, "comment", "1", "First by Anna"]);
    r11_as(&dir, "bob", "2027-03-01T10:02:00", &[abo, "comment", "1", "Second by Bob"]);
    let j = read(&dir, "journal/2027.journal");
    for (n, (from, to)) in [("; comment: 2", "; comment:2"), ("    ; id: 1", "    ;id:1"), ("    ; bill:", "    ;  bill:")].into_iter().enumerate() {
        std::fs::write(dir.join("journal/2027.journal"), j.replacen(&signed(&j, from), &signed(&j, to), 1)).unwrap();
        r11_as(&dir, "dan", &format!("2027-03-0{}T10:00:00", 2 + n), &["git", "commit", "-qam", "a space dropped"]);
        let said = checked(&dir);
        assert!(said.contains(&format!("it says `{}`", j.lines().find(|l| l.contains(from.trim())).unwrap().replacen(from, to, 1))) && said.contains("`abo tidy`") && !said.contains("abo restore"), "{n}: {said}");
        r11_as(&dir, "tidier", &format!("2027-03-0{}T12:00:00", 2 + n), &[abo, "tidy"]);
        assert_eq!(read(&dir, "journal/2027.journal"), j, "{n}");
        assert_eq!((r11_writer(&dir, 1).as_str(), r11_writer(&dir, 2).as_str()), ("anna", "bob"), "{n}");
    }
}

/// An index line's path changed by hand, the document left where it was
/// or moved to match, a stray file with it: restore committed the index
/// as changed, and a later restore deleted the filed document. An index
/// is abo's, compared line for line with abo's last commit and put back
/// so; what is a document is decided against that index (MODEL §8, P3).
#[test]
fn an_index_line_changed_by_hand_is_put_back() {
    for (n, moved) in [false, true].into_iter().enumerate() {
        let dir = books(&format!("r12-index-{n}"), &["--vat", "none"]);
        let doc = file(&dir, "shop", "2027-04-01");
        let index = read(&dir, "bills/index");
        let other = doc.replacen("bills/2027/", "bills/2026/", 1);
        if moved {
            std::fs::create_dir_all(dir.join("bills/2026")).unwrap();
            git(&dir, &["mv", &doc, &other]);
        } else {
            std::fs::write(dir.join("bills/notes.txt"), "notes\n").unwrap();
            git(&dir, &["add", "bills/notes.txt"]);
        }
        std::fs::write(dir.join("bills/index"), index.replacen(&doc, &other, 1)).unwrap();
        by_hand(&dir, "careless");
        let said = checked(&dir);
        assert!(said.contains("bills/index:1: it says") && said.contains("`abo restore`"), "{n}: {said}");
        ok(&dir, &["restore"]);
        assert_eq!(read(&dir, "bills/index"), index, "{n}");
        assert_eq!(git_out(&dir, &["show", "refs/abo/last:bills/index"]), index, "{n}");
        assert!(dir.join(&doc).is_file() && !dir.join(&other).exists() && !dir.join("bills/notes.txt").exists(), "{n}");
        assert!(ok(&dir, &["check"]).contains("No problems"), "{n}");
        clean(&dir);
    }
    // An agreement's scan, its line in contracts/index.
    let dir = books("r12-index-contracts", &["--vat", "none"]);
    ok(&dir, &["partner", "add", "acme", "--name", "Acme GmbH", "--ni"]);
    let scan = dir.parent().unwrap().join("c1.pdf");
    std::fs::write(&scan, "%PDF-1.4\n% contract\n%%EOF\n").unwrap();
    ok(&dir, &["agreement", "add", "--ni", "--partner", "acme", "--from", "2027-01-01", "--scan", scan.to_str().unwrap(), "--signed", "2027-01-01", "acme-hosting"]);
    let index = read(&dir, "contracts/index");
    std::fs::write(dir.join("contracts/index"), index.replacen("contracts/acme-hosting/", "contracts/acme-hostinx/", 1)).unwrap();
    by_hand(&dir, "careless");
    assert!(checked(&dir).contains("contracts/index:1: it says"));
    ok(&dir, &["restore"]);
    assert_eq!(read(&dir, "contracts/index"), index);
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// An untracked `contracts/x.toml` abo cannot read: check advised
/// restore, which failed with git's own error. A file git does not track
/// is a change not committed, said so, to commit or take out, and never
/// offered to restore (MODEL §8).
#[test]
fn an_untracked_file_is_not_committed_never_restored() {
    let dir = books("r12-untracked", &["--vat", "none"]);
    for (p, text) in [("contracts/notes.toml", "x = 1\n"), ("partners.toml", "garbled\n")] {
        let was = read(&dir, p);
        if !was.is_empty() {
            continue;
        }
        std::fs::create_dir_all(dir.join(p).parent().unwrap()).unwrap();
        std::fs::write(dir.join(p), text).unwrap();
        let said = checked(&dir);
        assert!(said.contains(&format!("{p} is not committed")) && said.contains("git add --") && !said.contains("abo restore"), "{p}: {said}");
        let o = abo(&dir, &["restore"]);
        assert!(!o.status.success() && err(&o).contains("is not committed") && !err(&o).contains("fatal"), "{p}: {}", err(&o));
        assert!(dir.join(p).is_file());
        std::fs::remove_file(dir.join(p)).unwrap();
        assert!(ok(&dir, &["check"]).contains("No problems"));
    }
}

/// Two lines after a pull: the advised `git reset --hard refs/abo/last`
/// dropped this copy's own hand commit after abo's last. The advice names
/// this copy's own last commit before the other line joined, by its hash:
/// the merge's first parent (MODEL §8, P4).
#[test]
fn two_lines_advise_this_copys_own_last_commit() {
    let abo = env!("CARGO_BIN_EXE_abo");
    let dir = books("r12-own-line", &["--vat", "none"]);
    ok(&dir, &["bill", "--date", "2027-02-03", "--desc", "Rent", "Expenses:General 100", "Liabilities:Payable"]);
    r11_as(&dir, "bob", "2027-03-01T10:00:00", &[abo, "comment", "1", "Rent paid on time"]);
    let other = dir.with_extension("other");
    let _ = std::fs::remove_dir_all(&other);
    copy_dir(&dir, &other);
    ok(&other, &["post", "--date", "2027-03-02", "--desc", "Coffee", "Expenses:General 5", "Assets:Bank"]);
    ok(&dir, &["comment", "1", "Landlord called"]);
    let j = format!("; Rent paid on time, said Alice\n{}", read(&dir, "journal/2027.journal"));
    std::fs::write(dir.join("journal/2027.journal"), &j).unwrap();
    r11_as(&dir, "alice", "2027-03-02T10:00:00", &["git", "commit", "-qam", "alice adds a note"]);
    let own = r12_short(&dir, "HEAD");
    git(&dir, &["fetch", "-q", other.to_str().unwrap(), "HEAD:theirs"]);
    union_log(&dir);
    r11_as(&dir, "alice", "2027-03-03T10:00:00", &["git", "merge", "-q", "--no-edit", "theirs"]);
    let said = checked(&dir);
    assert!(said.contains("the books are on two lines of history") && said.contains(&format!("git reset --hard {own}")) && !said.contains("refs/abo/last"), "{said}");
    git(&dir, &["reset", "-q", "--hard", &own]);
    assert!(ok(&dir, &["check"]).contains("No problems"));
    assert_eq!(read(&dir, "journal/2027.journal"), j);
    assert_eq!(r11_writer(&dir, 1), "bob");
}
// ---- found by the careless-user swarm on 7dd58a5 (round 12): money ----

/// The posting of entry `id` to the payable, its words one space apart.
fn payable_of(dir: &Path, id: usize) -> String {
    let journal = read(dir, "journal/2027.journal");
    let block = journal.split("\n\n").find(|b| b.lines().any(|l| l.trim() == format!("; id: {id}"))).unwrap_or_else(|| panic!("no entry {id}: {journal}"));
    block.lines().find(|l| l.contains("Liabilities:Payable")).map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_default()
}

/// A part's reversal reverted after a later part took a share: of 3 USD
/// booked at 2.00 EUR, paid in parts A, B and C at 0.67, 0.67 and 0.66, A
/// and C reverted and 1 USD paid again at 0.67, A made again by reverting
/// its reversal took 0.67 once more, the shares summing to 2.01, a cent
/// realised on the debt. A part made again takes its share as a new part
/// does: the one it took first, no more than is left of the cost, or what
/// is left, being all that is open (I-K1, §5.2). So A takes 0.66, the
/// cent its share is short booked on the exchange account where it was
/// paid at a cost, and nothing is realised on the debt's own side. With
/// room left, a part made again takes the share it took first, at any
/// depth of reversals.
#[test]
fn a_part_made_again_takes_no_more_than_is_left() {
    // The parts, paid in EUR at a cost or in USD at none: `p` 1 USD, `C`
    // the rest at a cost of 1 EUR, `r N` entry N reverted; then the entries
    // whose posting to the payable is at a cost said, in EUR at a cost (by
    // `p` at a cost too) or in USD (by `p` at none).
    type Case = (&'static [&'static str], &'static [(usize, &'static str)], &'static [(usize, &'static str)]);
    let cases: [Case; 5] = [
        // The swarm's: A (3), B (4), C (5); A back (6), C back (7); D (8); A again (9).
        (&["p", "p", "p", "r3", "r5", "p", "r6"], &[(9, "1.00 USD @@ 0.66 EUR")], &[]),
        // So, and then D back (10): the rest at what A and B left, 0.67.
        (&["p", "p", "p", "r3", "r5", "p", "r6", "r8", "C"], &[(9, "1.00 USD @@ 0.66 EUR"), (11, "1.00 USD @@ 0.67 EUR")], &[(11, "1.00 USD @@ 0.67 EUR")]),
        // Room left: A again (6) at the share it took, the rest at 0.66.
        (&["p", "p", "r3", "r5", "C"], &[(6, "1.00 USD @@ 0.67 EUR"), (7, "1.00 USD @@ 0.66 EUR")], &[(7, "1.00 USD @@ 0.66 EUR")]),
        // A again before D's reversal (9, at 0.66), back (10), D back
        // (11), A again (12) with room left, at 0.67, the rest at 0.66.
        (&["p", "p", "p", "r3", "r5", "p", "r6", "r9", "r8", "r10", "C"], &[(9, "1.00 USD @@ 0.66 EUR"), (10, "-1.00 USD @@ 0.66 EUR"), (12, "1.00 USD @@ 0.67 EUR"), (13, "1.00 USD @@ 0.66 EUR")], &[(13, "1.00 USD @@ 0.66 EUR")]),
        // A again with all that is open: what is left, 0.67.
        (&["p", "p", "p", "r3", "r6"], &[(7, "1.00 USD @@ 0.67 EUR")], &[]),
    ];
    for (i, (steps, at_cost, in_usd)) in cases.into_iter().enumerate() {
        for usd in [false, true] {
            let dir = books(&format!("r12-made-again-{i}-{usd}"), &[]);
            ok(&dir, &["commodity", "add", "USD", "2"]);
            ok(&dir, &["account", "add", "Income:ExchangeGains"]);
            ok(&dir, &["account", "add", "Expenses:ExchangeLosses"]);
            ok(&dir, &["account", "add", "Assets:Dollars"]);
            ok(&dir, &["post", "--date", "2027-01-10", "--desc", "dollars", "Assets:Dollars 10 USD @@ 10.00 EUR", "Equity:Opening"]);
            ok(&dir, &["bill", "--date", "2027-02-01", "--desc", "T", "Expenses:General 3.00 USD @@ 2.00 EUR", "Liabilities:Payable -3.00 USD @@ 2.00 EUR"]);
            for (n, step) in steps.iter().enumerate() {
                let date = format!("2027-02-{:02}", n + 2);
                match *step {
                    "p" if usd => ok(&dir, &["pay", "2", "--amount", "1", "--from", "Assets:Dollars", "--date", &date]),
                    "p" => ok(&dir, &["pay", "2", "--amount", "1", "--cost", "1 EUR", "--date", &date]),
                    "C" => ok(&dir, &["pay", "2", "--cost", "1 EUR", "--date", &date]),
                    r => ok(&dir, &["revert", &r[1..], "--date", &date]),
                };
            }
            for (id, posting) in if usd { in_usd } else { at_cost } {
                assert_eq!(payable_of(&dir, *id), format!("Liabilities:Payable:USD {posting}"), "case {i}, in USD {usd}: entry {id}");
            }
            // Settled: the debt's cost all given back, nothing realised on
            // its side; in USD, what the dollars cost, 1.00 EUR each, less
            // the shares, 2.00 EUR, less what the rest paid at a cost took.
            let (realised, not) = exchange_differences(&dir);
            assert_eq!(not, None, "case {i}, in USD {usd}");
            let expected = match (usd, steps.last() == Some(&"C")) {
                (false, _) => None,
                (true, false) => Some("-1.00"),
                (true, true) => Some(if i == 1 { "-0.67" } else { "-0.66" }),
            };
            assert_eq!(realised.as_deref(), expected, "case {i}, in USD {usd}");
            assert!(ok(&dir, &["check"]).contains("No problems"), "case {i}, in USD {usd}");
            let _ = std::fs::remove_dir_all(dir.parent().unwrap());
        }
    }
}
// ---- swarm round 13: policy ----

/// Two bills, Paper (1) and Ink (2), and alice's comment 1 on Paper.
fn r13_commented(name: &str) -> PathBuf {
    let abo = env!("CARGO_BIN_EXE_abo");
    let dir = books(name, &["--vat", "none"]);
    ok(&dir, &["bill", "--date", "2027-03-01", "--desc", "Paper", "Expenses:General 10", "Liabilities:Payable"]);
    ok(&dir, &["bill", "--date", "2027-03-02", "--desc", "Ink", "Expenses:General 20", "Liabilities:Payable"]);
    r11_as(&dir, "alice", "2027-03-03T10:00:00", &[abo, "comment", "1", "Ask the accountant"]);
    dir
}

/// The journal with comment 1's tag and text moved from Paper to under
/// Ink's tags, its text `text`; its tag kept or not.
fn r13_moved(dir: &Path, text: &str, tag: bool) -> String {
    let j = read(dir, "journal/2027.journal");
    let block = signed(&j, "    ; comment: 1\n    ;   Ask the accountant\n");
    assert!(j.contains(&block), "{j}");
    let moved = format!("{}    ;   {text}\n", if tag { tagged(&j, 1) } else { String::new() });
    let j = j.replacen(&block, "", 1);
    let at = j.find("    ; id: 2\n    ; bill:\n").unwrap() + "    ; id: 2\n    ; bill:\n".len();
    format!("{}{moved}{}", &j[..at], &j[at..])
}

/// The entry comment `id` is on, as `abo comments` says, and its text.
fn r13_comment(dir: &Path, id: usize) -> (u64, String) {
    let v = json(dir, &["comments"]);
    let c = v["comments"].as_array().unwrap().iter().find(|c| c["id"] == id).unwrap_or_else(|| panic!("no comment {id}: {v}"));
    (c["of"].as_u64().unwrap(), c["text"].as_str().unwrap().to_string())
}

/// A comment moved by hand to another entry: no difference, the mover said
/// its author. The entry a comment is on is abo's: compared by id and
/// entry, a moved comment is a protected difference; `abo restore` puts it
/// back on its entry and takes it out of the other; since Redesign A both
/// entries whole, the text abo's last commit's, its writer unchanged
/// (MODEL §2.10, §8). With another entry changed too, restore put back
/// that entry alone and refused, "two comments have id 1", without end.
#[test]
fn a_comment_moved_to_another_entry_is_put_back_on_its_own() {
    let abo = env!("CARGO_BIN_EXE_abo");
    // Moved as it is: alice's still.
    let dir = r13_commented("r13-moved");
    std::fs::write(dir.join("journal/2027.journal"), r13_moved(&dir, "Ask the accountant", true)).unwrap();
    r11_as(&dir, "bob", "2027-03-04T10:00:00", &["git", "commit", "-qam", "bob moves the comment"]);
    let said = checked(&dir);
    assert!(said.contains("entry 1, \"Paper\"") && said.contains("entry 2, \"Ink\"") && said.contains("`abo restore`"), "{said}");
    r11_as(&dir, "carol", "2027-03-05T10:00:00", &[abo, "restore"]);
    assert!(ok(&dir, &["check"]).contains("No problems"));
    assert_eq!(r13_comment(&dir, 1), (1, "Ask the accountant".into()));
    assert_eq!(r11_writer(&dir, 1), "alice");
    clean(&dir);
    // Moved and edited, then another entry changed: all put back as abo's
    // last commit holds them.
    let dir = r13_commented("r13-moved-edited");
    std::fs::write(dir.join("journal/2027.journal"), r13_moved(&dir, "Eve's own text", true)).unwrap();
    r11_as(&dir, "eve", "2027-03-04T10:00:00", &["git", "commit", "-qam", "eve moves and edits the comment"]);
    let j = read(&dir, "journal/2027.journal").replacen("10.00 EUR", "11.00 EUR", 1).replacen("-10.00 EUR", "-11.00 EUR", 1);
    std::fs::write(dir.join("journal/2027.journal"), j).unwrap();
    by_hand(&dir, "oops");
    ok(&dir, &["restore"]);
    assert!(ok(&dir, &["check"]).contains("No problems"));
    assert_eq!(r13_comment(&dir, 1), (1, "Ask the accountant".into()));
    assert!(!read(&dir, "journal/2027.journal").contains("11.00"));
    clean(&dir);
    // Moved, then its tag lost: no line of comment 1 left, its text a note
    // on Ink; restore puts both entries back, and ends.
    let dir = r13_commented("r13-moved-tagless");
    std::fs::write(dir.join("journal/2027.journal"), r13_moved(&dir, "Eve asks the accountant", true)).unwrap();
    by_hand(&dir, "move");
    std::fs::write(dir.join("journal/2027.journal"), read(&dir, "journal/2027.journal").replacen("    ; comment: 1\n", "", 1)).unwrap();
    by_hand(&dir, "lose its tag");
    let said = checked(&dir);
    assert!(said.contains("entry 1, \"Paper\"") && said.contains("entry 2, \"Ink\""), "{said}");
    ok(&dir, &["restore"]);
    let said = checked(&dir);
    assert!(!said.contains("two comments") && !said.contains("abo restore"), "{said}");
    if !said.contains("No problems") {
        ok(&dir, &["tidy"]);
    }
    assert!(ok(&dir, &["check"]).contains("No problems"));
    assert_eq!(r13_comment(&dir, 1), (1, "Ask the accountant".into()));
    assert!(!read(&dir, "journal/2027.journal").contains("Eve asks the accountant"));
    // Moved under Ink's own comment, its tag lost: its text joins that one's.
    let dir = r13_commented("r13-moved-joined");
    r11_as(&dir, "alice", "2027-03-03T11:00:00", &[abo, "comment", "2", "Ink note"]);
    let j = r13_moved(&dir, "Eve asks the accountant", false).replacen("    ;   Eve asks the accountant\n    ; comment: 2\n    ;   Ink note\n", "    ; comment: 2\n    ;   Ink note\n    ;   Eve asks the accountant\n", 1);
    std::fs::write(dir.join("journal/2027.journal"), j).unwrap();
    by_hand(&dir, "move, tag lost");
    ok(&dir, &["restore"]);
    assert!(ok(&dir, &["check"]).contains("No problems"));
    assert_eq!(r13_comment(&dir, 1), (1, "Ask the accountant".into()));
}

/// The same on books abo cannot read: restore put the moved comment back
/// with its text before the edit, which round 13 took for the person's to
/// keep. Since Redesign A the text is abo's: both entries put back whole,
/// the comment once (MODEL §8).
#[test]
fn a_moved_comment_keeps_its_text_where_the_books_cannot_be_read() {
    let dir = r13_commented("r13-moved-unreadable");
    std::fs::write(dir.join("journal/2027.journal"), r13_moved(&dir, "Eve's own text", true)).unwrap();
    by_hand(&dir, "eve moves and edits the comment");
    std::fs::write(dir.join("abo.toml"), format!("{}\nnot toml\n", read(&dir, "abo.toml"))).unwrap();
    by_hand(&dir, "oops");
    assert!(checked(&dir).contains("cannot be read"));
    ok(&dir, &["restore"]);
    assert!(ok(&dir, &["check"]).contains("No problems"));
    assert_eq!(r13_comment(&dir, 1), (1, "Ask the accountant".into()));
    let j = read(&dir, "journal/2027.journal");
    assert_eq!(j.matches("; comment: 1").count(), 1, "{j}");
}

/// A tag line ending in a comma, `; comment: 1,` or `; id: 1,`: hledger
/// reads the tag, its value ended at the comma, and abo said the books
/// unreadable. The comma is form, which tidy writes as abo writes the tag
/// (MODEL §7.2).
#[test]
fn a_tag_value_ends_at_a_comma() {
    for line in ["    ; comment: 1", "    ; id: 1"] {
        let dir = r13_commented(&format!("r13-comma-{}", line.len()));
        let j = read(&dir, "journal/2027.journal");
        std::fs::write(dir.join("journal/2027.journal"), j.replacen(&format!("{line}\n"), &format!("{line},\n"), 1)).unwrap();
        by_hand(&dir, "a comma");
        let said = checked(&dir);
        assert!(!said.contains("cannot be read") && said.contains(&format!("it says `{line},`")) && said.contains("`abo tidy`"), "{said}");
        ok(&dir, &["tidy"]);
        assert!(ok(&dir, &["check"]).contains("No problems"));
        assert_eq!(read(&dir, "journal/2027.journal"), j);
        assert_eq!(r13_comment(&dir, 1), (1, "Ask the accountant".into()));
        assert_eq!(r11_writer(&dir, 1), "alice");
    }
}

/// An index differing from abo's last commit only in its line endings, a
/// carriage return or no last newline: the search for the first differing
/// line had no end, and check, bills and restore looped. It is searched
/// within the lines, the difference said so, and restore puts the index
/// back byte for byte (MODEL §8, P3).
#[test]
fn an_index_differing_only_in_its_line_endings_is_put_back() {
    let dir = books("r13-endings", &["--vat", "none"]);
    file(&dir, "Acme", "2027-03-01");
    ok(&dir, &["partner", "add", "acme", "--name", "Acme GmbH", "--ni"]);
    let scan = dir.parent().unwrap().join("c1.pdf");
    std::fs::write(&scan, "%PDF-1.4\n% contract\n%%EOF\n").unwrap();
    ok(&dir, &["agreement", "add", "--ni", "--partner", "acme", "--from", "2027-01-01", "--scan", scan.to_str().unwrap(), "--signed", "2027-01-01", "acme-hosting"]);
    for i in ["bills/index", "contracts/index"] {
        let index = read(&dir, i);
        for changed in [index.replace('\n', "\r\n"), index.strip_suffix('\n').unwrap().to_string()] {
            std::fs::write(dir.join(i), &changed).unwrap();
            by_hand(&dir, "line endings");
            let said = checked(&dir);
            assert!(said.contains(&format!("{i}:")) && said.contains("its line endings are not abo's last commit's") && said.contains("`abo restore`"), "{i}: {said}");
            ok(&dir, &["bills"]);
            ok(&dir, &["restore"]);
            assert_eq!(read(&dir, i), index, "{i}");
            assert!(ok(&dir, &["check"]).contains("No problems"), "{i}");
            clean(&dir);
        }
    }
}

/// An invoice's `; id: 1` typed `; id:1`: said read otherwise by hledger,
/// the postings abo derives not found by the id, and the `abo tidy` check
/// offered refused. `id:1` is the tag `id: 1` on every entry, as hledger
/// reads it, its spacing form (MODEL §7.2).
#[test]
fn an_invoices_id_typed_without_its_space_is_form() {
    let dir = books("r13-invoice-id", &["--vat", "none"]);
    let id = invoice(&dir, "2027-0001", "2027-02-01", "100");
    let j = read(&dir, "journal/2027.journal");
    let line = format!("    ; id: {id}\n");
    assert!(j.contains(&line), "{j}");
    std::fs::write(dir.join("journal/2027.journal"), j.replacen(&line, &format!("    ; id:{id}\n"), 1)).unwrap();
    by_hand(&dir, "id spaced by hand");
    let said = checked(&dir);
    assert!(!said.contains("hledger reads it otherwise") && said.contains("`abo tidy`"), "{said}");
    ok(&dir, &["tidy"]);
    assert!(ok(&dir, &["check"]).contains("No problems"));
    assert_eq!(read(&dir, "journal/2027.journal"), j);
}

/// A commit whose books abo reads, with another entry breaking a rule (a
/// second id typed on bill 2, set aside as none of abo's), was passed over
/// by the author's walk as unreadable: restore's committer said the author
/// of a comment edited there. Since Redesign A no hand commit is walked:
/// restore puts both entries back whole, the comment alice's text, and its
/// writer is the commit that gave its id (MODEL §2.10, §8).
#[test]
fn a_rule_broken_elsewhere_passes_no_commit_over() {
    let abo = env!("CARGO_BIN_EXE_abo");
    let dir = r13_commented("r13-author-readable");
    let j = read(&dir, "journal/2027.journal").replacen("    ; id: 2\n    ; bill:\n", "    ; id: 2\n    ; bill:\n    ; id: 9\n", 1);
    std::fs::write(dir.join("journal/2027.journal"), j).unwrap();
    r11_as(&dir, "dan", "2027-03-04T10:00:00", &["git", "commit", "-qam", "dan: a second id"]);
    let j = read(&dir, "journal/2027.journal").replacen(";   Ask the accountant", ";   Ask the accountant twice", 1);
    std::fs::write(dir.join("journal/2027.journal"), j).unwrap();
    r11_as(&dir, "eve", "2027-03-05T10:00:00", &["git", "commit", "-qam", "eve edits comment 1"]);
    r11_as(&dir, "fay", "2027-03-06T10:00:00", &[abo, "restore"]);
    assert!(ok(&dir, &["check"]).contains("No problems"));
    assert_eq!(r13_comment(&dir, 1), (1, "Ask the accountant".into()));
    assert_eq!(r11_writer(&dir, 1), "alice");
}

// ---- swarm round 13: money ----

/// A report dated on a part's own days took its later remake's capped
/// share: of 3 USD booked at 2.00 EUR, part A paid at 0.67 in a year then
/// closed, reverted in the next, B and C paid at 0.67 each, A made again by
/// reverting its reversal at 0.66, what is left. The share was kept per
/// part, so a balance sheet dated while A first stood gave A back at 0.66:
/// off by a cent, and the closed year's figures changed. A part's share is
/// per interval it stands: A keeps 0.67 for every day it first stood, the
/// remake takes its own 0.66 from its own day (§5.2, I-K1). Paid in EUR at
/// a cost, and in USD at none.
#[test]
fn a_report_takes_the_share_of_the_interval_standing_on_its_day() {
    for usd in [false, true] {
        let dir = books(&format!("r13-interval-{usd}"), &[]);
        ok(&dir, &["commodity", "add", "USD", "2"]);
        ok(&dir, &["price", "add", "2026-01-01", "USD", "0.90", "EUR"]);
        ok(&dir, &["account", "add", "Income:ExchangeGains"]);
        ok(&dir, &["account", "add", "Expenses:ExchangeLosses"]);
        ok(&dir, &["account", "add", "Assets:Dollars"]);
        ok(&dir, &["post", "--date", "2026-01-10", "--desc", "dollars", "Assets:Dollars 10 USD @@ 9.00 EUR", "Equity:Opening"]);
        ok(&dir, &["bill", "--date", "2026-12-01", "--desc", "T", "Expenses:General 3.00 USD @@ 2.00 EUR", "Liabilities:Payable -3.00 USD @@ 2.00 EUR"]);
        let pay = |date: &str| match usd {
            true => ok(&dir, &["pay", "2", "--amount", "1", "--from", "Assets:Dollars", "--date", date]),
            false => ok(&dir, &["pay", "2", "--amount", "1", "--cost", "1 EUR", "--date", date]),
        };
        pay("2026-12-02");
        ok(&dir, &["config", "set", "company.closed_through", "2026-12-31"]);
        let closed = || (ok(&dir, &["bs", "2026-12-31"]), ok(&dir, &["pl", "-p", "2026"]));
        let before = closed();
        ok(&dir, &["revert", "3", "--date", "2027-01-03"]);
        pay("2027-01-04");
        pay("2027-01-05");
        ok(&dir, &["revert", "4", "--date", "2027-01-06"]);
        let a = read(&dir, "journal/2026.journal");
        let again = read(&dir, "journal/2027.journal");
        let block = again.split("\n\n").find(|b| b.lines().any(|l| l.trim() == "; id: 7")).unwrap_or_else(|| panic!("{again}"));
        if !usd {
            assert!(a.contains("1.00 USD @@ 0.67 EUR"), "{a}");
            assert!(block.contains("1.00 USD @@ 0.66 EUR"), "{block}");
        }
        assert_eq!(closed(), before, "in USD {usd}: the closed year changed");
        for day in ["2026-12-02", "2026-12-31", "2027-01-03", "2027-01-04", "2027-01-05", "2027-01-06", "2027-12-31"] {
            let bs = ok(&dir, &["bs", day]);
            assert!(bs.contains("Difference (should be nil)                                0.00 EUR"), "in USD {usd}, {day}: {bs}");
        }
        // Settled: nothing realised on the debt's side, paid at a cost.
        let pl = ok(&dir, &["pl", "-p", "2027"]);
        if !usd {
            assert!(!pl.contains("differences realised"), "{pl}");
        }
        assert!(ok(&dir, &["check"]).contains("No problems"), "in USD {usd}");
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
}

// ---- swarm round 14: policy ----

/// `git` in `dir`, as a person types it: its output, asserted to succeed.
fn r14_git(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git").args(args).current_dir(dir).env("GIT_AUTHOR_NAME", "t").env("GIT_AUTHOR_EMAIL", "t@example.invalid").env("GIT_COMMITTER_NAME", "t").env("GIT_COMMITTER_EMAIL", "t@example.invalid").output().unwrap();
    assert!(o.status.success(), "git {args:?}: {}", err(&o));
    String::from_utf8_lossy(&o.stdout).into_owned()
}

/// The files of `dir` that hold a carriage return, as abo's never do.
fn r14_crs(dir: &Path) -> Vec<&'static str> {
    ["abo.toml", "journal/main.journal", "journal/2027.journal", "bills/index"].into_iter().filter(|f| std::fs::read(dir.join(f)).is_ok_and(|b| b.contains(&b'\r'))).collect()
}

/// The checkout abo's advice `said` gives, run as a person types it.
fn r14_mend(dir: &Path, said: &str) {
    let at = said.find("(git rm -q --cached").unwrap_or_else(|| panic!("{said}"));
    let cmd = &said[at + 1..at + said[at..].find(").").unwrap()];
    let o = Command::new("sh").args(["-c", cmd]).current_dir(dir).output().unwrap();
    assert!(o.status.success(), "{cmd}: {}", err(&o));
}

/// A clone whose git writes CRLF, by `core.autocrlf` or by an attribute:
/// once git's stat cache was refreshed, git said nothing changed, abo found
/// no protected difference, and `abo tidy` said "Nothing to tidy." while
/// rewriting the files, uncommitted; just after cloning, the `git restore`
/// advised wrote the carriage returns again. abo compares the bytes on disk
/// itself, and says the setting, its mend, and the checkout that writes
/// the files again (MODEL §8).
#[test]
fn a_copy_whose_git_converts_line_endings_is_said_so() {
    let dir = books("r14-crlf", &["--vat", "none"]);
    ok(&dir, &["bill", "--date", "2027-03-01", "--desc", "Paper", "Expenses:General 10", "Liabilities:Payable"]);
    file(&dir, "hoster", "2027-03-02");
    let base = dir.parent().unwrap();
    r14_git(base, &["clone", "-q", "-c", "core.autocrlf=true", "test-ltd", "clone"]);
    let clone = base.join("clone");
    r14_git(&clone, &["fetch", "-q", "origin", "refs/abo/*:refs/abo/*"]);
    r14_git(&clone, &["config", "user.name", "c"]);
    r14_git(&clone, &["config", "user.email", "c@example.invalid"]);
    assert!(!r14_crs(&clone).is_empty());
    // git's cache refreshed after a second: git says nothing changed.
    std::thread::sleep(Duration::from_millis(1100));
    r14_git(&clone, &["update-index", "-q", "--really-refresh"]);
    assert!(r14_git(&clone, &["status", "--porcelain"]).trim().is_empty());
    let said = checked(&clone);
    assert!(said.contains("converts line endings, as core.autocrlf is true") && said.contains("git config core.autocrlf false") && said.contains("in line endings alone") && said.contains("git checkout HEAD --"), "{said}");
    let crs = r14_crs(&clone);
    let o = abo(&clone, &["tidy"]);
    assert!(!o.status.success() && !String::from_utf8_lossy(&o.stdout).contains("Nothing to tidy") && err(&o).contains("core.autocrlf false"), "{}", err(&o));
    assert_eq!(r14_crs(&clone), crs, "tidy wrote");
    refused(&clone, &["restore"], "core.autocrlf false");
    // As advised: the setting off, the files written again, a document
    // that looks like text among them.
    r14_git(&clone, &["config", "core.autocrlf", "false"]);
    r14_mend(&clone, &said);
    assert!(r14_crs(&clone).is_empty());
    assert!(ok(&clone, &["check"]).contains("No problems"));
    ok(&clone, &["post", "--date", "2027-03-03", "--desc", "Pens", "Expenses:General 5", "Assets:Bank"]);
    // An attribute, committed: said by name, nothing written.
    std::fs::write(clone.join(".gitattributes"), "index text eol=crlf\n").unwrap();
    r14_git(&clone, &["add", ".gitattributes"]);
    r14_git(&clone, &["commit", "-qm", "line endings"]);
    std::fs::remove_file(clone.join("bills/index")).unwrap();
    r14_git(&clone, &["checkout", "--", "bills/index"]);
    assert_eq!(r14_crs(&clone), ["bills/index"]);
    std::thread::sleep(Duration::from_millis(1100));
    r14_git(&clone, &["update-index", "-q", "--really-refresh"]);
    let said = checked(&clone);
    assert!(said.contains("its attributes give bills/index `text eol=crlf`") && said.contains("out of .gitattributes"), "{said}");
    let o = abo(&clone, &["tidy"]);
    assert!(!o.status.success() && !String::from_utf8_lossy(&o.stdout).contains("Nothing to tidy"), "{}", err(&o));
    assert_eq!(r14_crs(&clone), ["bills/index"]);
    r14_git(&clone, &["rm", "-q", ".gitattributes"]);
    r14_git(&clone, &["commit", "-qm", "no conversion"]);
    r14_mend(&clone, &said);
    assert!(ok(&clone, &["check"]).contains("No problems"));
}

/// Bill Paper (1), its partner bobs, and alice's comment 1 on it.
fn r14_bill(name: &str) -> PathBuf {
    let abo = env!("CARGO_BIN_EXE_abo");
    let dir = books(name, &["--vat", "none"]);
    ok(&dir, &["partner", "add", "--name", "Bob's", "bobs"]);
    ok(&dir, &["bill", "--date", "2027-03-01", "--desc", "Paper", "--partner", "bobs", "Expenses:General 10", "Liabilities:Payable"]);
    r11_as(&dir, "alice", "2027-03-03T10:00:00", &[abo, "comment", "1", "Ask the accountant"]);
    dir
}

/// `line` of the journal, `    ; <tag>`, given `rest` after it, committed
/// by mallory.
fn r14_typed(dir: &Path, line: &str, rest: &str) {
    let j = read(dir, "journal/2027.journal");
    assert!(j.contains(&format!("{line}\n")), "{j}");
    std::fs::write(dir.join("journal/2027.journal"), j.replacen(&format!("{line}\n"), &format!("{line}{rest}\n"), 1)).unwrap();
    r11_as(dir, "mallory", "2027-03-04T10:00:00", &["git", "commit", "-qam", "mallory types after a comma"]);
}

/// A tag's value with text after a comma, `; partner: bobs, notes here` or
/// `; comment: 1, seen`: hledger ends every tag's value at the comma; abo
/// read partner `bobs, notes here`, and the comment's tag as unreadable, so
/// the author's walk passed its commit over and restore dropped the text.
/// The value ends at the comma, every tag. Since Redesign A what follows
/// is no form, in an entry abo wrote: a protected difference, which
/// restore puts back whole; git holds what was typed (MODEL §7.2, §8).
#[test]
fn a_tag_value_ends_at_its_first_comma_and_what_follows_is_a_protected_difference() {
    for (line, rest) in [("    ; partner: bobs", ", notes here"), ("    ; comment: 1", ", seen by M"), ("    ; id: 1", ",x")] {
        let dir = r14_bill(&format!("r14-comma-{}", line.len()));
        let j = read(&dir, "journal/2027.journal");
        r14_typed(&dir, line, rest);
        let said = checked(&dir);
        assert!(!said.contains("cannot be read") && !said.contains("I-T2") && said.contains("`abo restore`"), "{said}");
        let v = json(&dir, &["bills"]);
        assert!(v.to_string().contains("\"bobs\"") && !v.to_string().contains("notes here"), "{v}");
        assert_eq!(r11_writer(&dir, 1), "alice");
        refused(&dir, &["tidy"], "abo restore");
        ok(&dir, &["restore"]);
        assert_eq!(read(&dir, "journal/2027.journal"), j);
        assert!(ok(&dir, &["check"]).contains("No problems"));
        assert_eq!(r13_comment(&dir, 1), (1, "Ask the accountant".into()));
        assert_eq!(r11_writer(&dir, 1), "alice");
    }
}

/// `; bill: urgent, who: M`, which hledger reads as two tags: called form,
/// and `abo tidy` deleted both. A value on abo's own tag is no form: a
/// protected difference, which restore puts back; since Redesign A whole,
/// what followed the comma too (MODEL §7.2, §8 P3).
#[test]
fn a_value_on_the_bill_tag_is_a_protected_difference() {
    let dir = r14_bill("r14-bill-tag");
    let was = read(&dir, "journal/2027.journal");
    r14_typed(&dir, "    ; bill:", " urgent, who: M");
    let said = checked(&dir);
    assert!(said.contains("its tag `; bill: urgent` was given a value") && said.contains("`abo restore`"), "{said}");
    refused(&dir, &["tidy"], "abo restore");
    assert!(read(&dir, "journal/2027.journal").contains("    ; bill: urgent, who: M\n"));
    ok(&dir, &["restore"]);
    assert_eq!(read(&dir, "journal/2027.journal"), was);
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// A comment taken out by `abo uncomment` and given again, the same text
/// on the same entry: signed by the earlier writer. Its writer is the
/// commit's that gave it, written under it, and undo and restore keep it
/// (MODEL §2.10).
#[test]
fn a_comment_given_again_after_uncomment_is_its_new_writers() {
    let abo = env!("CARGO_BIN_EXE_abo");
    let dir = r14_bill("r14-reuse");
    r11_as(&dir, "eve", "2027-03-05T10:00:00", &[abo, "uncomment", "1"]);
    r11_as(&dir, "dave", "2027-03-06T10:00:00", &[abo, "comment", "1", "Ask the accountant"]);
    assert_eq!(r11_writer(&dir, 1), "dave");
    // Taken out and undone: still dave's.
    r11_as(&dir, "eve", "2027-03-07T10:00:00", &[abo, "uncomment", "1"]);
    r11_as(&dir, "eve", "2027-03-07T11:00:00", &[abo, "undo"]);
    assert_eq!(r11_writer(&dir, 1), "dave");
    // Taken out by hand and put back by restore: still dave's.
    let j = read(&dir, "journal/2027.journal");
    let j = j.replacen(&signed(&j, "    ; comment: 1\n    ;   Ask the accountant\n"), "", 1);
    std::fs::write(dir.join("journal/2027.journal"), j).unwrap();
    r11_as(&dir, "mallory", "2027-03-08T10:00:00", &["git", "commit", "-qam", "mallory takes it out"]);
    r11_as(&dir, "carol", "2027-03-09T10:00:00", &[abo, "restore"]);
    assert_eq!(r11_writer(&dir, 1), "dave");
}

/// A reversal's postings edited by hand to another balanced amount: check
/// offered `abo tidy` mid-line, which refused, as hledger reads the entry
/// otherwise. An offer stands only if it runs (MODEL §8).
#[test]
fn check_offers_no_tidy_that_would_refuse() {
    let dir = books("r14-offer", &["--vat", "none"]);
    ok(&dir, &["post", "--date", "2027-01-02", "--desc", "Capital", "Assets:Bank 100.00", "Equity:Opening"]);
    ok(&dir, &["post", "--date", "2027-01-03", "--desc", "Rent", "Expenses:General 10.00", "Assets:Bank"]);
    ok(&dir, &["revert", "2", "--date", "2027-01-04"]);
    let j = read(&dir, "journal/2027.journal");
    let at = j.find("    ; reverses: 2").unwrap();
    let (head, tail) = j.split_at(at);
    std::fs::write(dir.join("journal/2027.journal"), format!("{head}{}", tail.replacen("-10.00 EUR", "-11.00 EUR", 1).replacen(" 10.00 EUR", " 11.00 EUR", 1))).unwrap();
    by_hand(&dir, "a reversal's amount");
    let said = checked(&dir);
    assert!(said.contains("a reversal's postings follow") && said.contains("hledger reads it otherwise") && !said.contains("`abo tidy` writes them back"), "{said}");
}

// ---- swarm round 14: money ----

/// A reversal's cost share edited by hand: of 3 USD booked at 2.00 EUR, 1
/// paid at 0.70 EUR, the payment reverted, then the reversal's `@@ 0.67`
/// typed `@@ 0.68` and its loss -0.03 typed -0.02, committed. Net income
/// was hledger's figure, -2.01, the debt at abo's own cost, 2.00: the
/// balance sheet's Difference 0.01. Where hledger reads an entry
/// otherwise, a report is hledger's throughout, the debt's cost included
/// (§8, G-H5): the debt at 2.01, or, at a price, what is not realised of
/// hledger's cost. With no price and with one.
#[test]
fn a_reversals_cost_edited_by_hand_leaves_the_balance_sheet_nil() {
    for priced in [false, true] {
        let dir = books(&format!("r14-share-{priced}"), &["--vat", "none"]);
        ok(&dir, &["commodity", "add", "USD", "2"]);
        ok(&dir, &["account", "add", "Expenses:ExchangeLosses"]);
        ok(&dir, &["post", "--date", "2026-01-02", "--desc", "Capital", "Assets:Bank 100.00", "Equity:Opening"]);
        ok(&dir, &["bill", "--date", "2026-03-01", "--desc", "Devtools", "Expenses:General 2.00", "Liabilities:Payable -3.00 USD @@ 2.00 EUR"]);
        ok(&dir, &["pay", "2", "--amount", "1", "--cost", "0.70 EUR", "--from", "Assets:Bank", "--date", "2026-04-01"]);
        if priced {
            ok(&dir, &["price", "add", "2026-04-15", "USD", "0.80", "EUR"]);
        }
        ok(&dir, &["revert", "3", "--date", "2026-05-01"]);
        let j = read(&dir, "journal/2026.journal");
        let (head, rev) = j.split_once("; reverses: 3").unwrap();
        assert!(rev.contains("-1.00 USD @@ 0.67 EUR") && rev.contains("-0.03 EUR"), "{rev}");
        let rev = rev.replace("-1.00 USD @@ 0.67 EUR", "-1.00 USD @@ 0.68 EUR").replace("-0.03 EUR", "-0.02 EUR");
        std::fs::write(dir.join("journal/2026.journal"), format!("{head}; reverses: 3{rev}")).unwrap();
        by_hand(&dir, "hand: share");
        let bs = ok(&dir, &["bs", "2026-05-01"]);
        assert!(bs.contains("Difference (should be nil)                                0.00 EUR"), "priced {priced}: {bs}");
        assert!(bs.contains("Net income                                               -2.01 EUR"), "priced {priced}: {bs}");
        match priced {
            false => assert!(bs.contains("3.00 USD (2.01 EUR)"), "{bs}"),
            true => assert!(bs.contains("3.00 USD (2.40 EUR)") && bs.contains("not realised                        -0.39 EUR"), "{bs}"),
        }
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
}

// ---- swarm round 15 ----

/// A hand edit not committed, a protected difference by it: check offered
/// `abo restore` within its line, which refused, as abo runs no command
/// over a change not committed; and `abo tidy` to take in an entry typed
/// by hand, which refused so too. Every offer within a line is tried as
/// one at the head of a line: made only if it runs, or said with what it
/// runs after (MODEL §8).
#[test]
fn check_offers_within_a_line_only_what_would_run() {
    let dir = books("r15-offer", &["--vat", "none"]);
    ok(&dir, &["post", "--date", "2027-03-01", "--desc", "Paper", "Expenses:General 10", "Assets:Bank"]);
    let j = read(&dir, "journal/2027.journal");
    std::fs::write(dir.join("journal/2027.journal"), j.replacen("2027-03-01 Paper", "2027-03-02 Paper", 1)).unwrap();
    let said = checked(&dir);
    assert!(said.contains("was changed by hand") && said.contains("what abo writes, abo alone changes: `abo restore`, once committed, puts back"), "{said}");
    refused(&dir, &["restore"], "a change abo did not make");
    // Committed, restore runs, and is offered.
    by_hand(&dir, "a date");
    assert!(checked(&dir).contains("`abo restore` puts back"));
    ok(&dir, &["restore"]);
    // An entry typed by hand, not committed: tidy taken it in once committed.
    let j = read(&dir, "journal/2027.journal");
    std::fs::write(dir.join("journal/2027.journal"), format!("{j}\n2027-03-05 Hand\n    Expenses:General  5.00 EUR\n    Assets:Bank\n")).unwrap();
    let said = checked(&dir);
    assert!(said.contains("`abo tidy`, once committed, takes it in as entry 2"), "{said}");
    refused(&dir, &["tidy"], "a change abo did not make");
    // Committed, beside a protected difference: after `abo restore`.
    let j = read(&dir, "journal/2027.journal");
    std::fs::write(dir.join("journal/2027.journal"), j.replacen("2027-03-01 Paper", "2027-03-02 Paper", 1)).unwrap();
    by_hand(&dir, "typed, and a date");
    let said = checked(&dir);
    assert!(said.contains("`abo tidy`, after `abo restore`, takes it in as entry 2") && said.contains("`abo restore` puts back"), "{said}");
    refused(&dir, &["tidy"], "abo restore");
    ok(&dir, &["restore"]);
    assert!(checked(&dir).contains("`abo tidy` takes it in as entry 2"));
    ok(&dir, &["tidy"]);
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// A clone whose git writes CRLF: check offered `abo restore` within its
/// line, which refused on the change git's conversion made (MODEL §8).
#[test]
fn check_offers_no_restore_in_a_copy_whose_git_converts_line_endings() {
    let dir = books("r15-crlf", &["--vat", "none"]);
    ok(&dir, &["bill", "--date", "2027-03-01", "--desc", "Paper", "Expenses:General 10", "Liabilities:Payable"]);
    file(&dir, "hoster", "2027-03-02");
    let base = dir.parent().unwrap();
    r14_git(base, &["clone", "-q", "-c", "core.autocrlf=true", "test-ltd", "clone"]);
    let clone = base.join("clone");
    r14_git(&clone, &["fetch", "-q", "origin", "refs/abo/*:refs/abo/*"]);
    let said = checked(&clone);
    assert!(said.contains("converts line endings") && !said.contains("`abo restore` puts back"), "{said}");
    refused(&clone, &["restore"], "core.autocrlf false");
}

/// A comment moved by hand to another entry, its tag typed `; comment: 1,
/// moved here by M`: restore put the comment back and dropped what
/// followed the comma. Since Redesign A both entries are abo's in every
/// line: put back whole, and git holds what M typed (MODEL §7.2, §8).
#[test]
fn restore_puts_back_a_moved_comment_with_a_comma() {
    for text in ["Ask the accountant", "Ask the accountant!"] {
        let dir = r13_commented(&format!("r15-move-{}", text.len()));
        let was = read(&dir, "journal/2027.journal");
        let j = was.replacen(&signed(&was, "    ; comment: 1\n    ;   Ask the accountant\n"), "", 1);
        let at = j.find("2027-03-02 Ink").unwrap();
        let (head, tail) = j.split_at(at);
        let tail = tail.replacen("    ; bill:\n", &format!("    ; bill:\n    ; comment: 1, moved here by M\n    ;   {text}\n"), 1);
        std::fs::write(dir.join("journal/2027.journal"), format!("{head}{tail}")).unwrap();
        by_hand(&dir, "M moves the comment");
        assert!(checked(&dir).contains("entry 2, \"Ink\""));
        ok(&dir, &["restore"]);
        assert_eq!(read(&dir, "journal/2027.journal"), was);
        assert_eq!(r13_comment(&dir, 1), (1, "Ask the accountant".into()));
        assert!(ok(&dir, &["check"]).contains("No problems"));
    }
}

/// A price dated in the closed period typed by hand: tidy took it in, and
/// the closed year's balance sheet changed, where `abo price add` refuses
/// it (N2). A price dated on or before `closed_through` is abo's: one added
/// by hand is a protected difference, which restore takes out; one taken
/// out or changed is put back (MODEL §8, P2).
#[test]
fn a_price_in_the_closed_period_is_abos() {
    let dir = books("r15-price", &["--vat", "none"]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["account", "add", "Assets:Wallet"]);
    ok(&dir, &["post", "--date", "2026-01-03", "--desc", "Buy USD", "Assets:Wallet 10.00 USD @@ 5.00 EUR", "Assets:Bank"]);
    ok(&dir, &["price", "add", "2026-06-30", "USD", "0.60", "EUR"]);
    close(&dir, "2026-12-31");
    let bs = ok(&dir, &["bs", "2026-12-31"]);
    refused(&dir, &["price", "add", "2026-12-31", "USD", "0.90", "EUR"], "N2");
    let a = read(&dir, "journal/accounts.journal");
    std::fs::write(dir.join("journal/accounts.journal"), format!("{a}P 2026-12-31 USD 0.90 EUR\n")).unwrap();
    by_hand(&dir, "year-end price");
    let said = checked(&dir);
    assert!(said.contains("the price of USD on 2026-12-31, 0.90 EUR, in the period abo's last commit holds closed through 2026-12-31, was added by hand") && said.contains("`abo restore`"), "{said}");
    refused(&dir, &["tidy"], "abo restore");
    ok(&dir, &["restore"]);
    assert!(!read(&dir, "journal/accounts.journal").contains("0.90"));
    assert!(ok(&dir, &["check"]).contains("No problems"));
    assert_eq!(ok(&dir, &["bs", "2026-12-31"]), bs);
    // Changed, or taken out, by hand: put back.
    for to in ["P 2026-06-30 USD 0.70 EUR\n", ""] {
        let a = read(&dir, "journal/accounts.journal");
        let line = a.lines().find(|l| l.starts_with("P 2026-06-30 USD")).unwrap().to_string();
        std::fs::write(dir.join("journal/accounts.journal"), a.replacen(&format!("{line}\n"), to, 1)).unwrap();
        by_hand(&dir, "the price");
        assert!(checked(&dir).contains("the price of USD on 2026-06-30"));
        ok(&dir, &["restore"]);
        assert!(ok(&dir, &["check"]).contains("No problems"));
        assert_eq!(ok(&dir, &["bs", "2026-12-31"]), bs);
    }
    // After the period closed, a price typed by hand is a person's.
    let a = read(&dir, "journal/accounts.journal");
    std::fs::write(dir.join("journal/accounts.journal"), format!("{a}\nP 2027-01-31 USD 0.90 EUR\n")).unwrap();
    by_hand(&dir, "a price");
    assert!(!checked(&dir).contains("abo restore"));
}

// ---- swarm round 16: policy ----

/// Every `abo` command a text says, at a line's head or within it, as each
/// one, a single gate over the text: one that would not run alone is named
/// with what it runs after, where that was tried on a copy and runs, else
/// not named; one that would change nothing is no offer (MODEL §8). An
/// entry typed by hand into the closed period: the line offered `abo tidy`
/// after `abo restore`, which takes it out.
#[test]
fn an_entry_typed_into_the_closed_period_is_offered_no_tidy() {
    let dir = books("r16-closed-typed", &["--vat", "none"]);
    ok(&dir, &["post", "--date", "2026-01-10", "--desc", "Capital", "Assets:Bank 1000", "Equity:Opening"]);
    close(&dir, "2026-12-31");
    let j = read(&dir, "journal/2026.journal");
    std::fs::write(dir.join("journal/2026.journal"), format!("{j}\n2026-12-20 Hand closed\n    Expenses:General  50.00 EUR\n    Assets:Bank\n")).unwrap();
    by_hand(&dir, "typed by hand");
    let said = checked(&dir);
    assert!(said.contains("is an entry abo did not write") && said.contains("`abo restore` puts back") && !said.contains("`abo tidy`"), "{said}");
    ok(&dir, &["restore"]);
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// An entry typed by hand beside a note holding abo's tag, or itself
/// breaking a rule: the line offered `abo tidy`, which refused.
#[test]
fn an_entry_typed_beside_what_tidy_waits_on_is_offered_no_tidy() {
    for (n, extra) in [(0, "\n2027-04-02 Tea\n    ; pays: 1\n    Expenses:General  3.00 EUR\n    Assets:Bank\n"), (1, "\n2027-04-02 Fee\n    Assets:Receivable:EUR  4.00 EUR\n    Assets:Bank\n")] {
        let dir = books(&format!("r16-tidy-waits-{n}"), &["--vat", "none"]);
        ok(&dir, &["post", "--date", "2027-03-01", "--desc", "Capital", "Assets:Bank 1000", "Equity:Opening"]);
        let j = read(&dir, "journal/2027.journal");
        std::fs::write(dir.join("journal/2027.journal"), format!("{j}\n2027-04-01 Coffee\n    Expenses:General  4.00 EUR\n    Assets:Bank\n{extra}")).unwrap();
        by_hand(&dir, "typed by hand");
        let said = checked(&dir);
        assert!(said.contains("is an entry abo did not write") && !said.contains("`abo tidy`"), "{said}");
        abo(&dir, &["tidy"]).status.success().then(|| panic!("tidy ran: {said}"));
    }
}

/// `; id: 1` typed `; id: : 1`, not committed: the books cannot be read,
/// and the line named `abo restore`, which refused. Named once committed,
/// as it then runs; committed, named alone.
#[test]
fn an_id_garbled_not_committed_names_restore_once_committed() {
    let dir = books("r16-id-colon", &["--vat", "none"]);
    ok(&dir, &["post", "--date", "2027-03-01", "--desc", "Capital", "Assets:Bank 1000", "Equity:Opening"]);
    let j = read(&dir, "journal/2027.journal");
    std::fs::write(dir.join("journal/2027.journal"), j.replacen("    ; id: 1\n", "    ; id: : 1\n", 1)).unwrap();
    let said = checked(&dir);
    assert!(said.contains("`abo restore`, once committed, takes out") && !said.contains("`abo restore` takes out"), "{said}");
    refused(&dir, &["restore"], "cannot be read");
    by_hand(&dir, "an id typo");
    let said = checked(&dir);
    assert!(said.contains("`abo restore` takes out") && said.contains("`abo restore` puts it back"), "{said}");
    ok(&dir, &["restore"]);
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// HEAD reset back over abo's own change, `--soft` or `--mixed`: check
/// offered `abo restore` to move it forward, which refused on the change
/// left staged or on disk. That change is abo's last commit's: no one
/// else's, and moving HEAD forward loses nothing (MODEL §8, P4).
#[test]
fn restore_moves_head_forward_over_abos_own_change_left_by_a_reset() {
    for how in ["--soft", "--mixed"] {
        let dir = books(&format!("r16-behind{how}"), &["--vat", "none"]);
        ok(&dir, &["post", "--date", "2027-03-01", "--desc", "Capital", "Assets:Bank 1000", "Equity:Opening"]);
        ok(&dir, &["post", "--date", "2027-03-05", "--desc", "Lunch", "Expenses:General 30", "Assets:Bank"]);
        let last = r14_git(&dir, &["rev-parse", "HEAD"]);
        r14_git(&dir, &["reset", "-q", how, "HEAD~1"]);
        let said = checked(&dir);
        assert!(said.contains("`abo restore` moves it forward") && !said.contains("staged") && !said.contains("a change abo did not make"), "{how}: {said}");
        ok(&dir, &["restore"]);
        assert_eq!(r14_git(&dir, &["rev-parse", "HEAD"]), last);
        assert!(r14_git(&dir, &["status", "--porcelain"]).trim().is_empty());
        assert!(ok(&dir, &["check"]).contains("No problems"));
        // Over a change of anyone else's besides, it is refused, as before.
        ok(&dir, &["post", "--date", "2027-03-06", "--desc", "Tea", "Expenses:General 3", "Assets:Bank"]);
        r14_git(&dir, &["reset", "-q", how, "HEAD~1"]);
        let j = read(&dir, "journal/2027.journal");
        std::fs::write(dir.join("journal/2027.journal"), j.replacen("Lunch", "Lunch!", 1)).unwrap();
        refused(&dir, &["restore"], "a change abo did not make");
    }
}

/// `abo config set company.currency` while a period is closed: the closed
/// year's reports changed. Refused (N2, G-P1), saying the period is
/// reopened first; the price N14 asks for, dated in the closed period,
/// offered after the `abo undo` that reopens it, as it runs only so.
#[test]
fn the_currency_is_not_changed_while_a_period_is_closed() {
    let dir = books("r16-currency", &["--vat", "none"]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["post", "--date", "2026-01-10", "--desc", "Capital", "Assets:Bank 1000", "Equity:Opening"]);
    close(&dir, "2026-12-31");
    let pl = ok(&dir, &["pl", "-p", "2026"]);
    let said = refused(&dir, &["config", "set", "company.currency", "USD"], "N2");
    assert!(said.contains("company.currency") && said.contains("G-P1") && said.contains("reopened first; `abo undo` reopens it"), "{said}");
    assert!(said.contains("`abo price add 2026-01-10 EUR <price> USD`, after `abo undo`"), "{said}");
    assert_eq!(ok(&dir, &["pl", "-p", "2026"]), pl);
    // Closing no longer the last change: the price is offered nowhere.
    ok(&dir, &["post", "--date", "2027-01-10", "--desc", "Pens", "Expenses:General 10", "Assets:Bank"]);
    let said = refused(&dir, &["config", "set", "company.currency", "USD"], "N2");
    assert!(!said.contains("`abo price add"), "{said}");
    // Open, it is changed as before.
    let dir = books("r16-currency-open", &["--vat", "none"]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["config", "set", "company.currency", "USD"]);
}

// ---- swarm round 16: money ----

/// A price of USD in EUR and a price of EUR in USD both declared: the asset
/// was at the one, as hledger's `-X` finds it, and its exchange difference
/// not realised at the other; Difference -110.00. So with a price found
/// through a third commodity, which hledger chains and abo did not. A thing
/// held is valued at one price, found once: its line at it, and its
/// difference not realised its line less its cost (MODEL §5.2).
#[test]
fn a_thing_held_is_valued_at_one_price() {
    let nil = "Difference (should be nil)                                0.00 EUR";
    let dir = books("r16-one-price", &["--vat", "none"]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["post", "--date", "2026-01-10", "--desc", "Capital", "Assets:Bank 1000", "Equity:Opening"]);
    ok(&dir, &["post", "--date", "2026-02-01", "--desc", "Buy USD", "Assets:Bank 100 USD @@ 90.00", "Assets:Bank -90.00"]);
    ok(&dir, &["price", "add", "2026-02-15", "USD", "0.90"]);
    ok(&dir, &["price", "add", "2026-03-01", "EUR", "0.50", "USD"]);
    let bs = ok(&dir, &["bs", "2026-12-12"]);
    assert!(bs.contains("100.00 USD (90.00 EUR)") && bs.contains(nil) && !bs.contains("not realised"), "{bs}");
    // Through a third commodity: at hledger's 120.00, 30.00 not realised.
    let dir = books("r16-chain", &["--vat", "none"]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["commodity", "add", "CHF", "2"]);
    ok(&dir, &["post", "--date", "2026-01-10", "--desc", "Capital", "Assets:Bank 1000", "Equity:Opening"]);
    ok(&dir, &["post", "--date", "2026-02-01", "--desc", "Buy USD", "Assets:Bank 100 USD @@ 90.00", "Assets:Bank -90.00"]);
    ok(&dir, &["price", "add", "2026-02-15", "USD", "0.80", "CHF"]);
    ok(&dir, &["price", "add", "2026-02-15", "CHF", "1.50"]);
    let bs = ok(&dir, &["bs", "2026-12-12"]);
    let line = bs.lines().find(|l| l.contains("not realised")).unwrap_or_default();
    assert!(bs.contains("100.00 USD (120.00 EUR)") && line.contains("30.00 EUR") && bs.contains(nil), "{bs}");
}

/// A payment in another commodity at a cost, booking an exchange loss:
/// abo-web said "Written off in full", abo "settled". A payment is a
/// write-off by abo's one test, `Books::writes_off`: a posting to income or
/// an expense, the exchange accounts aside.
#[test]
fn a_payment_booking_an_exchange_loss_writes_nothing_off() {
    let dir = books("r16-writes-off", &["--vat", "none"]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["price", "add", "2026-01-01", "USD", "0.94"]);
    ok(&dir, &["account", "add", "Expenses:ExchangeLosses"]);
    ok(&dir, &["account", "add", "Expenses:BadDebt"]);
    for date in ["2026-01-31", "2026-02-01"] {
        ok(&dir, &["invoice", "--to", "Customer", "--item", "1|1000|Work", "--currency", "USD", "--date", date]);
    }
    ok(&dir, &["pay", "2026-0001", "--date", "2026-03-20", "--cost", "930.00 EUR"]);
    ok(&dir, &["write-off", "2026-0002", "--to", "Expenses:BadDebt", "--date", "2026-03-20"]);
    let said = ok(&dir, &["invoices"]);
    let status = |n: &str| said.lines().find(|l| l.starts_with(n)).unwrap_or_default().to_string();
    assert!(status("2026-0001").ends_with("settled") && status("2026-0002").ends_with("written off"), "{said}");
    let s = abo::store::Store::open(&dir).unwrap();
    let b = &s.books;
    let standing = b.standing();
    let paid_by = |d: usize| b.payments(d, &standing);
    let [pay] = paid_by(1)[..] else { panic!("one payment") };
    let [off] = paid_by(2)[..] else { panic!("one write-off") };
    assert!(b.postings(pay).iter().any(|p| p.account == "Expenses:ExchangeLosses"));
    assert!(!b.writes_off(pay) && b.writes_off(off));
}

// ---- swarm round 17 ----

/// abo's `Comment 1 on …` commit reworded, amended or squashed by hand:
/// the comment was signed by an earlier writer of id 1, read from HEAD's
/// history, and so it was again once abo's next commit took such a
/// history in. A comment's writer is written under it in the journal by
/// `abo comment`, and read from there alone: in a shallow clone too
/// (MODEL §2.10).
#[test]
fn a_comments_writer_is_read_from_the_journal() {
    let abo = env!("CARGO_BIN_EXE_abo");
    for how in ["reword", "amend", "squash"] {
        let dir = books(&format!("r17-writer-{how}"), &["--vat", "none"]);
        r11_as(&dir, "admin", "2027-02-01T10:00:00", &[abo, "bill", "--date", "2027-02-01", "--desc", "Paper", "Expenses:General 100", "Liabilities:Payable"]);
        r11_as(&dir, "zed", "2027-03-01T10:00:00", &[abo, "comment", "1", "Zed: pay it now"]);
        r11_as(&dir, "zed", "2027-03-01T11:00:00", &[abo, "uncomment", "1"]);
        r11_as(&dir, "carol", "2027-03-03T10:00:00", &[abo, "comment", "1", "Carol: do not pay"]);
        assert_eq!(r11_writer(&dir, 1), "carol");
        match how {
            "reword" => {
                let body = String::from_utf8(Command::new("git").args(["log", "-1", "--format=%B"]).current_dir(&dir).output().unwrap().stdout).unwrap();
                let msg = format!("Carol: on the paper bill\n{}", body.split_once('\n').unwrap().1);
                r11_as(&dir, "carol", "2027-03-03T10:00:00", &["git", "commit", "-q", "--amend", "-m", &msg]);
            }
            "amend" => {
                std::fs::write(dir.join("TODO.txt"), "call the supplier\n").unwrap();
                git(&dir, &["add", "TODO.txt"]);
                r11_as(&dir, "carol", "2027-03-03T10:00:00", &["git", "commit", "-q", "--amend", "--no-edit"]);
            }
            _ => {
                git(&dir, &["reset", "-q", "--soft", "HEAD~2"]);
                r11_as(&dir, "mal", "2027-03-04T10:00:00", &["git", "commit", "-q", "-m", "tidy history"]);
            }
        }
        assert_eq!(r11_writer(&dir, 1), "carol", "{how}");
        // abo's next commit, by another, takes that history in.
        r11_as(&dir, "dave", "2027-03-05T10:00:00", &[abo, "comment", "1", "x"]);
        assert_eq!((r11_writer(&dir, 1), r11_writer(&dir, 2)), ("carol".into(), "dave".into()), "{how}");
        if how == "reword" {
            let shallow = dir.with_extension("shallow");
            let _ = std::fs::remove_dir_all(&shallow);
            git(&dir, &["clone", "-q", "--depth", "1", &format!("file://{}", dir.display()), &shallow.display().to_string()]);
            assert_eq!(r11_writer(&shallow, 1), "carol");
        }
    }
}

/// Comments an abo before 2026-12-13 wrote, without `; by:`: not as abo
/// writes them, which holds every change up, and `abo tidy` writes who
/// wrote each, once, from abo's history (MODEL §2.10).
#[test]
fn tidy_writes_an_older_comments_writer_from_history() {
    let exe = env!("CARGO_BIN_EXE_abo");
    let dir = books("writer-upgrade", &["--vat", "none"]);
    r11_as(&dir, "admin", "2027-02-01T10:00:00", &[exe, "bill", "--date", "2027-02-01", "--desc", "Paper", "Expenses:General 100", "Liabilities:Payable"]);
    r11_as(&dir, "carol", "2027-03-03T10:00:00", &[exe, "comment", "1", "Carol: do not pay"]);
    // As an older abo wrote it: its lines taken out, in abo's commit.
    let j = dir.join("journal/2027.journal");
    let old: String = std::fs::read_to_string(&j).unwrap().lines().filter(|l| !l.starts_with("    ; by:") && !l.starts_with("    ; at:")).map(|l| format!("{l}\n")).collect();
    std::fs::write(&j, old).unwrap();
    git(&dir, &["add", "journal"]);
    let out = |a: &[&str]| String::from_utf8(Command::new("git").args(a).current_dir(&dir).output().unwrap().stdout).unwrap().trim().to_string();
    let tree = out(&["write-tree"]);
    let msg = out(&["log", "-1", "--format=%B"]);
    let (head, line) = msg.rsplit_once(": abo-tree ").unwrap();
    let msg = format!("{head}: abo-tree {tree} {}", line.split_whitespace().nth(1).unwrap());
    r11_as(&dir, "carol", "2027-03-03T10:00:00", &["git", "commit", "-q", "--amend", "-m", &msg]);
    git(&dir, &["update-ref", "refs/abo/last", "HEAD"]);
    assert_eq!(r11_writer(&dir, 1), "");
    let said = checked(&dir);
    assert!(said.contains("does not say who wrote it") && said.contains("`abo tidy`"), "{said}");
    let o = abo(&dir, &["comment", "1", "x"]);
    assert!(!o.status.success(), "a change waits on tidy");
    let said = ok(&dir, &["tidy"]);
    assert!(said.contains("wrote who wrote comment 1, from abo's history"), "{said}");
    assert_eq!(r11_writer(&dir, 1), "carol");
    assert!(std::fs::read_to_string(&j).unwrap().contains("    ; by: carol <carol@example.invalid>\n    ; at: 2027-03-03 10:00:00 "));
    assert_eq!(ok(&dir, &["check"]).trim(), "No problems.");
}

/// A note on a line of its own above an entry restore puts back, a blank
/// line between: moved under that entry, so the next entry's. Restore
/// writes an entry back in the place its block holds (MODEL §8).
#[test]
fn restore_puts_an_entry_back_where_its_block_stood() {
    let dir = books("r17-note-stays", &["--vat", "none"]);
    ok(&dir, &["post", "--date", "2027-03-01", "--desc", "Capital", "Assets:Bank 5000", "Equity:Opening"]);
    ok(&dir, &["bill", "--date", "2027-03-05", "--desc", "Paper bill", "Expenses:General 100", "Liabilities:Payable"]);
    ok(&dir, &["post", "--date", "2027-03-20", "--desc", "Pens", "Expenses:General 5", "Assets:Bank"]);
    let j = read(&dir, "journal/2027.journal");
    std::fs::write(dir.join("journal/2027.journal"), j.replace("2027-03-05 Paper bill", "; note one, on the bill\n\n2027-03-05 Papr bill")).unwrap();
    by_hand(&dir, "a note above the bill, and a typo");
    ok(&dir, &["restore"]);
    let j = read(&dir, "journal/2027.journal");
    let at = |s: &str| j.find(s).unwrap_or_else(|| panic!("{s}: {j}"));
    assert!(at("2027-03-01 Capital") < at("; note one") && at("; note one") < at("2027-03-05 Paper bill") && !j.contains("Papr"), "{j}");
}

/// A note at column 0 under an entry's date line: restore committed the
/// date line, cut off, as an entry, and the books did not balance. Restore
/// puts back the whole span from the date line, and commits nothing its
/// own reading finds broken (MODEL §8).
#[test]
fn restore_puts_back_a_block_cut_by_a_line_at_column_0() {
    let dir = books("r17-col0", &["--vat", "none"]);
    ok(&dir, &["post", "--date", "2027-02-01", "--desc", "Paper", "Expenses:General 20", "Assets:Bank"]);
    ok(&dir, &["post", "--date", "2027-03-01", "--desc", "Server", "Expenses:General 300", "Assets:Bank"]);
    let j = read(&dir, "journal/2027.journal");
    std::fs::write(dir.join("journal/2027.journal"), j.replace("2027-02-01 Paper\n", "2027-02-01 Paper\n; a note of mine\n")).unwrap();
    by_hand(&dir, "my note");
    ok(&dir, &["restore"]);
    let j = read(&dir, "journal/2027.journal");
    assert_eq!(j.matches("2027-02-01 Paper").count(), 1, "{j}");
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// An entry typed into the closed period beside one after it: check said
/// `abo tidy`, after `abo restore`, takes each in, with numbers; restore
/// takes the first out, and the second's number was wrong. What a line
/// says of an offer after another is what abo says on the copy that ran
/// first (MODEL §8).
#[test]
fn an_offer_after_another_says_what_is_so_then() {
    let dir = books("r17-after", &["--vat", "none"]);
    ok(&dir, &["post", "--date", "2027-03-01", "--desc", "Capital", "Assets:Bank 5000", "Equity:Opening"]);
    ok(&dir, &["post", "--date", "2027-03-20", "--desc", "Pens", "Expenses:General 5", "Assets:Bank"]);
    close(&dir, "2027-03-31");
    let j = read(&dir, "journal/2027.journal");
    let j = j.replace("\n2027-03-20 Pens", "\n2027-03-10 Hand coffee\n    Expenses:General  3.00 EUR\n    Assets:Bank\n\n2027-03-20 Pens");
    std::fs::write(dir.join("journal/2027.journal"), j + "\n2027-04-02 Open hand\n    Expenses:General  2.00 EUR\n    Assets:Bank\n").unwrap();
    by_hand(&dir, "one in the closed period, one after");
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    let line = |s: &str| said.lines().find(|l| l.contains(s) && l.contains("is an entry abo did not write")).unwrap_or_else(|| panic!("{s}: {said}")).to_string();
    assert!(!line("Hand coffee").contains("`abo tidy`"), "{said}");
    ok(&dir, &["restore"]);
    ok(&dir, &["tidy"]);
    let entries = ok(&dir, &["entries"]);
    let id = entries.lines().find(|l| l.contains("Open hand")).and_then(|l| l.split_whitespace().next()).unwrap_or_else(|| panic!("{entries}")).to_string();
    assert!(line("Open hand").contains(&format!("`abo tidy`, after `abo restore`, takes it in as entry {id},")), "{said}");
    assert!(!entries.contains("Hand coffee"), "{entries}");
}

/// A typed entry posting to an undeclared account: every command refused
/// "until `abo tidy` has written them so", and tidy refuses. A refusal's
/// own mend is an offer, tried as every other (MODEL §8).
#[test]
fn a_refusals_own_mend_is_tried() {
    let dir = books("r17-own-mend", &["--vat", "none"]);
    ok(&dir, &["post", "--date", "2027-02-01", "--desc", "Paper", "Expenses:General 7", "Assets:Bank"]);
    let j = read(&dir, "journal/2027.journal");
    std::fs::write(dir.join("journal/2027.journal"), j + "\n2027-03-05 Lunch\n    Expenses:Food   20 EUR\n    Assets:Bank\n").unwrap();
    by_hand(&dir, "lunch");
    let said = refused(&dir, &["account", "add", "Expenses:Food"], "not written as abo writes them");
    assert!(!said.contains("`abo tidy`"), "{said}");
    // Where tidy runs, it is offered.
    let dir = books("r17-own-mend-runs", &["--vat", "none"]);
    ok(&dir, &["post", "--date", "2027-02-01", "--desc", "Paper", "Expenses:General 7", "Assets:Bank"]);
    let j = read(&dir, "journal/2027.journal");
    std::fs::write(dir.join("journal/2027.journal"), j + "\n2027-03-05 Lunch\n    Expenses:General   20 EUR\n    Assets:Bank\n").unwrap();
    by_hand(&dir, "lunch");
    let said = refused(&dir, &["account", "add", "Expenses:Food"], "not written as abo writes them");
    assert!(said.contains("; `abo tidy` writes them so"), "{said}");
}

/// HEAD reset back over abo's own change, `--soft` or `--mixed`, a file
/// git does not track lying in the books: abo called its own change one it
/// did not make, and restore refused. Such a file is no change of anyone's
/// in telling abo's own change (MODEL §8, P4).
#[test]
fn a_file_git_does_not_track_is_no_change_beside_abos_own_reset_away() {
    for mode in ["--soft", "--mixed"] {
        let dir = books(&format!("r17-reset{mode}"), &["--vat", "none"]);
        ok(&dir, &["post", "--date", "2027-02-01", "--desc", "Paper", "Expenses:General 7", "Assets:Bank"]);
        close(&dir, "2027-01-31");
        git(&dir, &["reset", "-q", mode, "HEAD~1"]);
        std::fs::write(dir.join("notes.txt"), "x\n").unwrap();
        let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
        assert!(said.contains("`abo restore` moves it forward") && !said.contains("a change abo did not make"), "{mode}: {said}");
        ok(&dir, &["restore"]);
        assert!(read(&dir, "abo.toml").contains("closed_through"), "{mode}");
        assert!(ok(&dir, &["check"]).contains("No problems"), "{mode}");
    }
}

/// `abo check` said what holds undo up twice where the books held a
/// problem too.
#[test]
fn check_says_what_holds_undo_up_once() {
    let dir = books("r17-undo-once", &["--vat", "none"]);
    ok(&dir, &["post", "--date", "2027-03-01", "--desc", "Paper", "Expenses:General 7", "Assets:Bank"]);
    let j = read(&dir, "journal/2027.journal");
    std::fs::write(dir.join("journal/2027.journal"), j + "\n2027-01-05 Typed\n    Expenses:General  2.00 EUR\n    Assets:Bank\n").unwrap();
    by_hand(&dir, "typed");
    std::fs::write(dir.join("notes.txt"), "x\n").unwrap();
    git(&dir, &["add", "notes.txt"]);
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert_eq!(said.matches("`abo undo` takes nothing back").count(), 1, "{said}");
}

// ---- found by abo-web's property test: amounts summed past what a Decimal holds ----

#[test]
fn postings_summed_past_a_decimals_range_are_refused_not_a_panic() {
    let dir = books("ovf-sum", &["--vat", "none"]);
    let big = "Expenses:General=74725333819939308057232671146";
    let out = run(&dir, &["bill", "--ni", "--date", "2026-01-05", "--desc", "X", big, big, "Liabilities:Payable"]);
    assert!(!out.status.success());
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(said.contains("I-K3") && !said.contains("overflow"), "{said}");
}
