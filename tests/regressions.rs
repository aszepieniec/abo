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
    copy_dir(&initialised(&args), &books);
    books
}

/// Books `abo init` with `args` opened, once a run: copied for each test.
fn initialised(args: &[&str]) -> PathBuf {
    static MADE: std::sync::Mutex<Vec<(Vec<String>, PathBuf)>> = std::sync::Mutex::new(vec![]);
    let key: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let mut made = MADE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, p)) = made.iter().find(|(k, _)| *k == key) {
        return p.clone();
    }
    // Swept as every test's books are, by the run's pid.
    let books = std::env::temp_dir().join(format!("abo-reg-made{}-{}", made.len(), std::process::id())).join("test-ltd");
    let _ = std::fs::remove_dir_all(&books);
    std::fs::create_dir_all(&books).unwrap();
    let o = abo(&books, args);
    assert!(o.status.success(), "init failed: {}", err(&o));
    made.push((key, books.clone()));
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
/// and runs without a panic. One offered whole, with no blank to fill, is
/// also taken by the books, as they are or after those offered before it;
/// but for `abo check`, which fails where it finds a problem.
fn typed(dir: &Path, o: &Output) {
    let said = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    let whole: Vec<Vec<String>> = suggested::tick().captures_iter(&said).filter(|c| suggested::fill(&c[1]) == c[1]).filter_map(|c| suggested::words(&c[1])).collect();
    // The books with what was offered so far made, for `A, then B`.
    let then = dir.with_extension(format!("then-{}", std::process::id()));
    let offered = suggested::suggested(&said);
    let copy_to = |copy: &Path| {
        let _ = std::fs::remove_dir_all(copy);
        copy_dir(dir, copy);
        // Its own home: a command tried in the copy sends nothing home.
        let git = |args: &[&str]| Command::new("git").args(args).current_dir(copy).output().is_ok_and(|o| o.status.success());
        if git(&["branch", "--unset-upstream"]) {
            git(&["config", "abo.home", "self"]);
        }
    };
    if offered.len() > 1 {
        copy_to(&then);
    }
    for argv in &offered {
        let copy = dir.with_extension(format!("typed-{}", std::process::id()));
        copy_to(&copy);
        let words: Vec<&str> = argv[1..].iter().map(String::as_str).collect();
        let t = run(&copy, &words);
        let _ = std::fs::remove_dir_all(&copy);
        let after = then.exists().then(|| run(&then, &words));
        // Said with what it is refused for still, it is refused so.
        let still = said.lines().filter(|l| l.ends_with("`, which is refused still:")).any(|l| suggested::suggested(l).last() == Some(argv));
        if still {
            assert!(!t.status.success(), "abo says {argv:?} is refused still, and takes it\nIt was said in: {said}");
        } else if whole.contains(argv) && argv[1] != "check" {
            let taken = t.status.success() || after.is_some_and(|o| o.status.success());
            assert!(taken, "abo offers {argv:?}, and refuses it: {}\nIt was said in: {said}", err(&t));
        }
        assert!(
            !matches!(t.status.code(), Some(2) | Some(101) | None) && !err(&t).contains("panicked"),
            "abo said to type {argv:?}, which does not run ({:?}): {}\nIt was said in: {said}",
            t.status.code(),
            err(&t)
        );
    }
    let _ = std::fs::remove_dir_all(&then);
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

/// No commit of the books' history holds abo.log, as none of an abo before
/// the log did: taken out of each, and of the files on disk.
fn logless(dir: &Path) {
    let o = Command::new("git")
        .args(["filter-branch", "-f", "--index-filter", "git rm -q --cached --ignore-unmatch abo.log", "HEAD"])
        .env("FILTER_BRANCH_SQUELCH_WARNING", "1")
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", err(&o));
    let _ = std::fs::remove_file(dir.join("abo.log"));
}

/// The books as `edit` changes them, as JSON: their log one line, written as
/// abo at 391260d gave books from before the log theirs (MODEL §9). How books come to hold a problem, now that no hand edit
/// changes them.
fn opened_from(dir: &Path, edit: impl Fn(String) -> String) {
    use abo::model::object;
    let (m, _) = abo::log::replay(&read(dir, "abo.log")).unwrap();
    let was = object::obj(&m).to_string();
    let now = edit(was.clone());
    let m = object::books(&serde_json::from_str(&now).unwrap()).unwrap();
    for (f, text) in abo::model::render(&m) {
        let f = dir.join(f);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, text).unwrap();
    }
    std::fs::write(dir.join("abo.log"), format!("2026-01-01T10:00:00+01:00\tt\tt@example.invalid\t\t-\t\t{}\tabo upgrade\tGive the books a log\t{}\n", "0".repeat(32), object::obj(&m))).unwrap();
    git(dir, &["add", "-A"]);
    // As that abo commits it: its message holds the log's line.
    by_hand(dir, "Give the books a log\n\nabo upgrade");
    from_before(dir);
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
    // Nor is a document filed; one no entry books is taken out (round 29).
    ok(&dir, &["unfile", &path]);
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
    // And an undo leaves it be, staged as it was.
    ok(&dir, &["undo"]);
    assert_eq!(git_out(&dir, &["status", "--porcelain"]).trim(), "A  notes.txt");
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
    // Edited by hand, it changes nothing: the books are the log's.
    std::fs::write(dir.join("abo.toml"), toml.replace("Liabilities:VAT:Output", "Liabilities:VAT:Owed")).unwrap();
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "Fees", "Expenses:General=5.00", "Assets:Bank=-5.00"]);
    assert_eq!(read(&dir, "abo.toml"), toml);
    // Read from an opening, what it breaks is said, and nothing is added.
    for (from, to, says) in [("\"receivable\":\"Assets:Receivable\"", "\"receivable\":\"Income:Sales\"", "I-C3"),
                             ("\"output\":\"Liabilities:VAT:Output\"", "\"output\":\"Liabilities:VAT:Owed\"", "I-A1 (what is named is declared): Liabilities:VAT:Owed is not declared")] {
        let dir = books(&format!("config-check-{}", says.len()), &[]);
        opened_from(&dir, |t| t.replacen(from, to, 1));
        let o = abo(&dir, &["check"]);
        assert!(!o.status.success() && String::from_utf8_lossy(&o.stdout).contains(says), "{says}: {}", String::from_utf8_lossy(&o.stdout));
        refused(&dir, &["post", "--date", "2026-03-01", "--desc", "Fees", "Expenses:General=5.00", "Assets:Bank=-5.00"], "does not mend");
    }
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
        // Its own home: what it does stays in it.
        git(&c, &["config", "abo.home", "self"]);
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

/// With an account in use taken out of the declarations, declaring it again
/// was refused: the books held a problem, the one it mends.
#[test]
fn a_change_that_mends_a_problem_goes_ahead() {
    let dir = books("mend", &[]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "Fees", "Expenses:General=5.00", "Assets:Bank=-5.00"]);
    opened_from(&dir, |t| t.replace("\"Expenses:General\":{},", ""));
    let o = abo(&dir, &["check"]);
    let said = String::from_utf8_lossy(&o.stdout);
    assert!(said.contains("journal/2026.journal:") && said.contains("I-A1") && said.contains("abo account add Expenses:General"), "{said}");
    ok(&dir, &["account", "add", "Expenses:General"]);
    ok(&dir, &["check"]);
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
    refused(&dir, &["invoice", "--to", "X", "--item", "1|100|a", "--currency", "USD", "--date", "2026-03-01"], "`abo price add --help`");
    refused(&dir, &["invoice", "--to", "X", "--item", "1|100|a", "--vat-rate", "0", "--date", "2026-03-01"], "as --vat-reason");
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

/// A change made on books holding a problem went ahead without a word.
#[test]
fn a_change_on_books_with_problems_says_they_remain() {
    // Fifth run: an entry booked on top of one that does not balance went
    // ahead with a warning. Now nothing is added until the books are mended,
    // but what mends them; the warning stays for what a change leaves.
    let dir = books("still", &[]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "Fees", "Expenses:General=5.00", "Assets:Bank=-5.00"]);
    opened_from(&dir, |t| t.replace("-5 EUR", "-4 EUR"));
    refused(&dir, &["post", "--date", "2026-03-02", "--desc", "More", "Expenses:General=1.00", "Assets:Bank=-1.00"], "does not mend");
    assert!(String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).contains("its postings sum to 1.00 EUR, not nought"));
}

/// Fifth run: with a declaration taken out and committed, declaring it again
/// mends the books, and is made; a booking is not.
#[test]
fn only_a_change_that_mends_goes_ahead_on_broken_books() {
    let dir = books("mends-only", &[]);
    ok(&dir, &["post", "--date", "2026-03-01", "--desc", "Fees", "Expenses:General=5.00", "Assets:Bank=-5.00"]);
    opened_from(&dir, |t| t.replace("\"Expenses:General\":{},", ""));
    refused(&dir, &["post", "--date", "2026-03-02", "--desc", "More", "Assets:Cash=1.00", "Assets:Bank=-1.00"], "does not mend");
    ok(&dir, &["account", "add", "Expenses:General"]);
    ok(&dir, &["post", "--date", "2026-03-02", "--desc", "More", "Assets:Cash=1.00", "Assets:Bank=-1.00"]);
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
        assert!(bal.lines().any(|l| l.contains("-2.31 EUR") && l.ends_with("Exchange differences not realised")), "{bal}");
        assert!(bal.contains("Exchange differences") && !bal.contains("equity") && bal.trim_end().ends_with("0.00 EUR"), "{bal}");
    }
}

/// Exchanges, as a person corrects them: income in another currency with no
/// price, refused until one is set; more given out than held, refused; the
/// cost method changed after a period is closed; a sale reverted, its
/// gain gone; an expense account moved at what it was booked at; a range of
/// days with its end in it; a day alone, no period.
#[test]
fn exchanges_are_corrected_as_a_person_means() {
    let dir = books("fx-corrections", &[]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    refused(&dir, &["post", "--date", "2026-01-05", "--desc", "Fee", "Assets:Bank=100.00 USD", "Income:Sales"], "no price of USD by then");
    ok(&dir, &["price", "add", "2026-01-01", "USD", "0.90", "EUR"]);
    ok(&dir, &["post", "--date", "2026-01-05", "--desc", "Fee", "Assets:Bank:USD=100.00 USD", "Income:Sales"]);
    // 100 USD held at 90; 150 given out: refused, as an asset holds none
    // below nought (I-E5).
    refused(&dir, &["post", "--date", "2026-01-06", "--desc", "Sell", "Assets:Bank:USD=-150.00 USD @@ 140.00 EUR", "Assets:Bank"], "holds -50.00 USD");
    let sold = entry(&dir, &["post", "--date", "2026-01-06", "--desc", "Sell", "Assets:Bank:USD=-100.00 USD @@ 93.33 EUR", "Assets:Bank"]);
    assert_eq!(exchange_differences(&dir).0.as_deref(), Some("3.33"));
    // The sale reverted: as though it never was, nothing realised.
    ok(&dir, &["revert", "--date", "2026-01-07", &sold]);
    assert_eq!(exchange_differences(&dir).0, None);
    ok(&dir, &["post", "--date", "2026-01-08", "--desc", "Buy", "Assets:Bank:USD=100.00 USD @@ 100.00 EUR", "Assets:Bank"]);
    ok(&dir, &["post", "--date", "2026-01-09", "--desc", "Sell", "Assets:Bank:USD=-100.00 USD @@ 98.00 EUR", "Assets:Bank"]);
    ok(&dir, &["config", "set", "company.closed_through", "2026-01-31"]);
    let pl = ok(&dir, &["pl"]);
    ok(&dir, &["config", "set", "company.cost_method", "average"]);
    assert_eq!(ok(&dir, &["pl"]), pl);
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
/// price taken out moved what an entry was worth;
/// spending more than held, refused since; ranges in words, with a dash, or
/// backwards.
#[test]
fn reverts_periods_and_prices_add_up() {
    let dir = books("fx-add-up", &[]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["price", "add", "2026-01-01", "USD", "0.90", "EUR"]);
    ok(&dir, &["post", "--date", "2026-01-02", "--desc", "Buy", "Assets:Bank:USD=100.00 USD @@ 90.00 EUR", "Assets:Bank"]);
    let sold = entry(&dir, &["post", "--date", "2026-01-10", "--desc", "Sell", "Assets:Bank:USD=-100.00 USD @@ 100.00 EUR", "Assets:Bank"]);
    ok(&dir, &["revert", "--date", "2026-03-05", &sold]);
    let realised = |p: &str| ok(&dir, &["pl", "--period", p]).lines().find(|l| l.contains("Income:ExchangeGains")).map(|l| l.split_whitespace().rev().nth(1).unwrap().to_string());
    assert_eq!(realised("2026-01"), Some("10.00".into()));
    assert_eq!(realised("2026-03"), Some("-10.00".into()));
    assert_eq!(realised("2026"), None);
    // More given out than held is refused (I-E5).
    refused(&dir, &["post", "--date", "2026-03-06", "--desc", "Oversell", "Assets:Bank:USD=-150.00 USD @@ 140.00 EUR", "Assets:Bank"], "I-E5");
    // Income valued at the price stays at it, the price taken out or not.
    let fee = entry(&dir, &["post", "--date", "2026-03-08", "--desc", "Fee", "Assets:Bank:USD=10.00 USD", "Income:Sales"]);
    ok(&dir, &["revert", &fee]);
    let pl = ok(&dir, &["pl"]);
    ok(&dir, &["price", "remove", "2026-01-01", "USD"]);
    assert_eq!(ok(&dir, &["pl"]), pl);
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
    refused(&dir, &["revert", &id], "is put right by an entry of its own");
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
    refused(&dir, &["account", "add", "Assets:Bank:Savings"], "an account in use takes no accounts under it, so declare the new one beside it");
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
    refused(&dir, &["bill", "--date", "2026-03-03", "--desc", "Chairs", "Expenses:General=400.00", "Assets:VAT:Input=40.00"], "'Assets:VAT:Input  40.00 EUR' Liabilities:Payable`");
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

// ---- found by the short ninth CLI run, 2026-10-07 ----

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
    assert!(said.contains("no signed copy filed; `abo file --help` says how, --for alex/1"), "{said}");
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
    assert!(april.contains("\"1500\"") && !april.contains("\"1800\""), "{april}");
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
    // Staged, it holds nothing up either.
    ok(&dir, &["account", "add", "Expenses:Rent"]);
    assert!(ok(&dir, &["check"]).contains("No problems."));
    ok(&dir, &["undo"]);
    assert_eq!(git_out(&dir, &["status", "--porcelain"]).trim(), "A  stray.pdf");
}

/// A debt in another commodity paid at another cost than it was booked at
/// left the difference on its account at cost. The payment books it now,
/// as an exchange gain or loss, declares its account, and says so.
#[test]
fn an_exchange_difference_is_booked_with_its_payment() {
    let dir = books("exchange", &[]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    let bill = entry(&dir, &["bill", "--date", "2026-03-01", "--desc", "Licence", "Expenses:General 92.00", "Liabilities:Payable -100.00 USD @@ 92.00 EUR"]);
    let said = ok(&dir, &["pay", &bill, "--cost", "95.00 EUR", "--from", "Assets:Bank", "--date", "2026-03-05"]);
    assert!(said.contains("It costs 3.00 EUR more than its debt was booked at: an exchange loss, booked to Expenses:ExchangeLosses."), "{said}");
    let j = read(&dir, "journal/2026.journal");
    assert!(j.contains("100.00 USD @@ 92.00 EUR") && j.contains("Expenses:ExchangeLosses                         3.00 EUR"), "{j}");
    assert!(ok(&dir, &["check"]).contains("No problems"));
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
    let said = ok(&dir, &["revert", "3", "--date", "2026-03-03"]);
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
    // Opened from what an abo before wrote so (MODEL §9).
    opened_from(&old, |t| t.replace("Assets:Receivable:EUR", "Assets:Receivable"));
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
/// refused (I-A0) with its name, and the name as it should be written,
/// printed as typed: a terminal's escape in it reached the terminal. Each
/// is now printed with its hidden characters `?`.
#[test]
fn an_account_misnamed_is_refused_without_its_hidden_characters() {
    let dir = books("misnamed-hidden", &[]);
    let said = refused(&dir, &["account", "add", "Expenses:\u{1b}[2J4EI;\u{39a}c\u{1}\\^"], "I-A0");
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
    refused(&dir, &["undo"], "where this change has a directory");
    assert_eq!(read(&dir, "corporate/a~"), "mine");
    std::fs::remove_file(dir.join("corporate/a~")).unwrap();
    std::fs::write(dir.join("b~"), "b").unwrap();
    ok(&dir, &["corporate", "add", dir.join("b~").to_str().unwrap(), "corporate/k"]);
    ok(&dir, &["corporate", "rm", "corporate/k/b~"]);
    std::fs::write(dir.join("corporate/k/b~"), "MINE").unwrap();
    refused(&dir, &["undo"], "would write over");
    assert_eq!(read(&dir, "corporate/k/b~"), "MINE");
}

/// A rename by hand, `git mv`, staged: another change of corporate/ leaves
/// it as it is.
#[test]
fn a_rename_by_hand_is_left_staged() {
    let dir = books("renamed-by-hand", &[]);
    std::fs::write(dir.join("../x"), "x").unwrap();
    ok(&dir, &["corporate", "add", dir.join("../x").to_str().unwrap(), "corporate/r"]);
    git(&dir, &["mv", "corporate/r/x", "corporate/r/y"]);
    ok(&dir, &["corporate", "mkdir", "corporate/z"]);
    assert_eq!(git_out(&dir, &["status", "--porcelain"]).trim(), "R  corporate/r/x -> corporate/r/y");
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
    // Made in git, a move is made where a file on disk cannot be taken out:
    // said, and written once it can.
    std::fs::write(dir.join("f"), "f").unwrap();
    ok(&dir, &["corporate", "add", dir.join("f").to_str().unwrap(), "corporate/ro"]);
    std::fs::set_permissions(dir.join("corporate/ro"), std::fs::Permissions::from_mode(0o555)).unwrap();
    let before = head(&dir);
    let o = abo(&dir, &["corporate", "mv", "corporate/ro/f", "corporate/rw/f"]);
    std::fs::set_permissions(dir.join("corporate/ro"), std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(o.status.success() && err(&o).contains("could not all be written"), "{}", err(&o));
    assert_ne!(head(&dir), before);
    ok(&dir, &["restore"]);
    assert!(read(&dir, "corporate/rw/f") == "f" && !dir.join("corporate/ro/f").exists());
    assert_eq!(git_out(&dir, &["status", "--porcelain"]).trim(), "?? f");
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
    let said = ok(&dir, &["check"]);
    assert!(said.contains("git is in the middle of a merge") && !said.contains("`git"), "{said}");
    // It holds no change up, and no file is written over it.
    let o = abo(&dir, &["account", "add", "Expenses:Rent"]);
    assert!(o.status.success() && err(&o).contains("git is in the middle of a merge"), "{}", err(&o));
    assert!(read(&dir, "abo.toml").contains("<<<<<<<"));
    git(&dir, &["merge", "--abort"]);
    ok(&dir, &["restore"]);
    as_the_books(&dir, "after");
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
    std::fs::set_permissions(dir.join("abo.toml"), std::fs::Permissions::from_mode(0o640)).unwrap();
    ok(&dir, &["company", "--name", "Other LLC"]);
    assert_eq!(std::fs::metadata(dir.join("abo.toml")).unwrap().permissions().mode() & 0o777, 0o640);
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
    opened_from(&dir, |t| t.replace("12.5 EUR", "2000000000000 EUR"));
    refused(&dir, &["partner", "add", "acme", "--name", "Acme"], "that this change does not mend");
}

/// Undo where a file on disk cannot be taken out: it is made, in git, says
/// what it could not write, and `abo restore` writes it once it can.
#[cfg(unix)]
#[test]
fn undo_says_what_it_cannot_write() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = books("undo-readonly", &[]);
    let f = dir.parent().unwrap().join("undo-readonly-f");
    std::fs::write(&f, "f").unwrap();
    ok(&dir, &["corporate", "add", f.to_str().unwrap(), "corporate/f"]);
    ok(&dir, &["corporate", "mv", "corporate/f/undo-readonly-f", "corporate/d/f"]);
    std::fs::set_permissions(dir.join("corporate/d"), std::fs::Permissions::from_mode(0o575)).unwrap();
    let o = abo(&dir, &["undo"]);
    std::fs::set_permissions(dir.join("corporate/d"), std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(o.status.success() && err(&o).contains("corporate/d") && err(&o).contains("could not all be written"), "{}", err(&o));
    ok(&dir, &["restore"]);
    let status = String::from_utf8(std::process::Command::new("git").args(["status", "--porcelain", "--untracked-files=all"]).current_dir(&dir).output().unwrap().stdout).unwrap();
    assert_eq!(status, "");
    assert!(!dir.join("corporate/d/f").exists());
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
    refused(&dir, &["corporate", "mkdir", "corporate/x"], "corporate/x/.keep is there, and not committed");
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
    // Another change goes ahead, and leaves it as it is.
    let o = abo(&dir, &["account", "add", "Expenses:Rent"]);
    assert!(o.status.success() && err(&o).is_empty(), "{}", err(&o));
    assert_eq!(read(&dir, "corporate/d\u{202e}x/f"), "g");
    let o = abo(&dir, &["check", "--json"]);
    assert!(o.status.success());
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(serde_json::from_str::<serde_json::Value>(&out).is_ok(), "{out}");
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
    opened_from(&dir, |t| t.replace("12.5 EUR", "2000000000000 EUR"));
    let o = abo(&dir, &["check"]);
    let said = String::from_utf8_lossy(&o.stdout);
    assert_eq!(said.matches("2000000000000 is too large").count() - said.matches("-2000000000000 is too large").count(), 1, "{said}");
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

/// An account moved with its account in a commodity: each is declared by
/// its new name alone, and the payable the configuration names moves too.
#[test]
fn an_account_in_a_commodity_moves_with_the_one_above_it() {
    let dir = books("move-payable", &["--vat", "none"]);
    ok(&dir, &["bill", "--date", "2026-03-01", "--desc", "Pens", "Expenses:General=5.00", "Assets:Bank"]);
    let year = read(&dir, "journal/2026.journal");
    ok(&dir, &["account", "move", "Liabilities:Payable", "Liabilities:Trade"]);
    let accounts = read(&dir, "journal/accounts.journal");
    assert!(!accounts.contains("Payable") && accounts.contains("account Liabilities:Trade:EUR\n"), "{accounts}");
    assert!(read(&dir, "journal/main.journal").contains("alias Liabilities:Payable = Liabilities:Trade\n"));
    assert_eq!(read(&dir, "journal/2026.journal"), year);
    assert!(read(&dir, "abo.toml").contains("payable = \"Liabilities:Trade\""));
    ok(&dir, &["check"]);
}

/// A move is another name, from a day on, and books nothing: the profit and
/// loss of its month had the balance out of the old name and into the new,
/// and an entry could be booked before a statement by the new name. A report
/// that ends before it has the name of then; hledger reads both as one.
#[test]
fn a_move_is_another_name() {
    let dir = books("move-name", &["--vat", "none"]);
    ok(&dir, &["post", "--date", "2026-01-10", "--desc", "Tea", "Expenses:General 100", "Assets:Bank"]);
    ok(&dir, &["record", "--account", "Assets:Bank", "--date", "2026-01-31", "--balance", "-100", "1.1"]);
    let before = ok(&dir, &["pl", "--period", "2026-01"]);
    ok(&dir, &["account", "move", "--date", "2026-06-05", "Expenses:General", "Expenses:Office", "Assets:Bank", "Assets:Giro"]);
    assert_eq!(ok(&dir, &["pl", "--period", "2026-01"]), before);
    let june = ok(&dir, &["pl", "--period", "2026-06"]);
    assert!(!june.contains("100.00") && !june.contains("General"), "{june}");
    let year = ok(&dir, &["pl", "--period", "2026"]);
    assert!(year.contains("Expenses:Office") && !year.contains("General"), "{year}");
    refused(&dir, &["post", "--date", "2026-01-20", "--desc", "Late", "Expenses:Office 5", "Assets:Giro"], "N7");
    // The old name typed is the account; none other is declared by it.
    ok(&dir, &["post", "--date", "2026-06-06", "--desc", "Tea", "Expenses:General 1", "Assets:Bank"]);
    assert!(ok(&dir, &["balance", "Expenses"]).contains("101.00 EUR  Expenses:Office"));
    assert!(ok(&dir, &["balance", "Expenses:General"]).contains("101.00 EUR  Expenses:Office"));
    refused(&dir, &["account", "add", "Expenses:General"], "I-A4");
    refused(&dir, &["account", "add", "Expenses:General:Tea"], "I-A4");
    // And back.
    refused(&dir, &["account", "move", "--date", "2026-06-04", "Expenses:Office", "Expenses:General"], "2026-06-05");
    ok(&dir, &["account", "move", "--date", "2026-06-07", "Expenses:Office", "Expenses:General"]);
    assert!(ok(&dir, &["balance", "Expenses"]).contains("101.00 EUR  Expenses:General"));
    ok(&dir, &["check"]);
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

/// A reversal of an entry made before a move is on the one account the two
/// names are, and so on nothing; an entry from an account to itself was
/// taken for a move, and not reverted.
#[test]
fn a_reversal_across_a_move_leaves_nothing() {
    let dir = books("move-again", &["--vat", "none"]);
    ok(&dir, &["account", "add", "Expenses:X"]);
    let first = entry(&dir, &["post", "--date", "2026-03-01", "--desc", "A", "Expenses:X=10.00", "Assets:Bank"]);
    let itself = entry(&dir, &["post", "--date", "2026-03-01", "--desc", "B", "Expenses:X=10.00", "Expenses:X=-10.00"]);
    ok(&dir, &["account", "move", "--date", "2026-04-01", "Expenses:X", "Expenses:Y"]);
    ok(&dir, &["revert", &first, "--date", "2026-03-20"]);
    ok(&dir, &["revert", &itself, "--date", "2026-04-02"]);
    assert!(!ok(&dir, &["balance", "Expenses"]).contains("Expenses:"));
    ok(&dir, &["check"]);
}

/// The payment of a debt settled before both its accounts moved: the money is
/// taken back where it went, and the debt is owed on its account as it is
/// called now. A holding bought before the move is
/// taken back at what it cost, though another lot is older.
#[test]
fn a_payment_reverted_after_its_accounts_moved() {
    let dir = books("r31-move-pay", &["--vat", "none"]);
    ok(&dir, &["bill", "--date", "2027-01-02", "--desc", "Pens", "Expenses:General 100", "Liabilities:Payable"]);
    let paid = entry(&dir, &["pay", "1", "--date", "2027-01-03"]);
    ok(&dir, &["account", "move", "--date", "2027-01-04", "Assets:Bank", "Assets:Money:Bank"]);
    ok(&dir, &["account", "move", "--date", "2027-01-04", "Liabilities:Payable", "Liabilities:Trade"]);
    ok(&dir, &["revert", &paid, "--date", "2027-01-05"]);
    let left = |a: &str| ok(&dir, &["balance", "-N", &format!("^{a}$|^{a}:EUR$")]);
    assert_eq!(left("Assets:Bank").trim(), "");
    assert_eq!(left("Assets:Money:Bank").trim(), "");
assert!(left("Liabilities:Trade").contains("-100.00"), "{}", left("Liabilities:Trade"));
    ok(&dir, &["pay", "1", "--date", "2027-01-06"]);
    // Two lots; the later taken back after the move, at its own cost.
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["price", "add", "2027-01-01", "USD", "1.00", "EUR"]);
    ok(&dir, &["account", "add", "Assets:W"]);
    ok(&dir, &["post", "--date", "2027-02-01", "--desc", "One", "Assets:W 10 USD @@ 5 EUR", "Assets:Money:Bank"]);
    let two = entry(&dir, &["post", "--date", "2027-02-02", "--desc", "Two", "Assets:W 10 USD @@ 15 EUR", "Assets:Money:Bank"]);
    ok(&dir, &["account", "move", "--date", "2027-02-03", "Assets:W", "Assets:V"]);
    ok(&dir, &["revert", &two, "--date", "2027-02-04"]);
    assert_eq!(exchange_differences(&dir).0, None);
    assert!(ok(&dir, &["balance", "-B", "-N", "Assets:V"]).contains("5.00 EUR"));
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
    refused(&dir, &["bill", "--date", "2027-02-27", "--desc", "Migros", "Expenses:General 39", "Liabilities:Payable:CHF"], "'Expenses:General  39 EUR' 'Liabilities:Payable  -39 EUR'`");
    ok(&dir, &["commodity", "add", "CHF", "2"]);
}

/// I-A0 offered `Expenses:-foo`, `Expenses:Office:` and the like as the way
/// to write them, each refused again; a name typed on a Mac, `Bu` and a
/// mark, as `BuRo`.
#[test]
fn i_a0_offers_a_name_it_takes() {
    let dir = books("n13-offer", &[]);
    for (typed, offered) in [("Expenses:-foo", "Expenses:Foo"), ("Expenses:Office:", "Expenses:Office"), ("Expenses::Rent", "Expenses:Rent"), ("Expenses:Bu\u{308}ro", "Expenses:Büro")] {
        let said = refused(&dir, &["account", "add", typed], "I-A0");
        assert!(said.contains(&format!("dashes: {offered}")), "{said}");
        ok(&dir, &["account", "add", offered]);
    }
}

/// `abo credit 0002` credited entry 2, invoice 2026-0001, for good.
#[test]
fn a_number_begun_by_0_is_no_entry() {
    let dir = books("zero-id", &[]);
    ok(&dir, &["invoice", "--to", "C", "--item", "1|100|A", "--date", "2027-02-10"]);
    ok(&dir, &["invoice", "--to", "C", "--item", "1|200|B", "--date", "2027-02-20"]);
    refused(&dir, &["credit", "0002"], "as 2027-0002");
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

/// Books copied without their .git into another repository were committed
/// there in part, and undo took out what that never held.
#[test]
fn books_without_their_own_git_are_refused() {
    let dir = books("no-git", &[]);
    std::fs::remove_dir_all(dir.join(".git")).unwrap();
    git(&dir.parent().unwrap().to_path_buf(), &["init", "-q"]);
    refused(&dir, &["check"], "no .git of their own");
}

/// A preview to `p.png` was a PNG, abo saying it wrote a PDF.
#[test]
fn a_preview_is_a_pdf_whatever_its_name() {
    let dir = books("png-preview", &[]);
    let out = dir.join("../p.png");
    ok(&dir, &["invoice", "--to", "C", "--item", "1|100|x", "--preview", out.to_str().unwrap()]);
    assert!(std::fs::read(&out).unwrap().starts_with(b"%PDF"));
}

/// What is offered is tried first: a preview tried writes no file, and a
/// statement tried says nothing.
#[test]
fn a_command_tried_leaves_no_file_and_says_nothing() {
    let dir = books("tried-quiet", &[]);
    let out = dir.join("../tried.pdf");
    let o = run(&dir, &["invoice", "--to", "C", "--item", "1|100|x", "--income", "Income:Slaes", "--preview", out.to_str().unwrap()]);
    assert!(err(&o).contains("--income=Income:Sales"), "{}", err(&o));
    assert!(!out.exists() && o.stdout.is_empty());
    let o = run(&dir, &["record", "--account", "Assets:Bnak", "--date", "2026-03-01", "--balance", "0"]);
    assert!(err(&o).contains("--account=Assets:Bank"), "{}", err(&o));
    assert!(o.stdout.is_empty(), "{}", String::from_utf8_lossy(&o.stdout));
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

/// Corporate: a file renamed by hand and changed, staged: undo leaves it as
/// it is. A file copied into corporate/ by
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
    ok(&dir, &["undo"]);
    assert_eq!(read(&dir, "corporate/A/Statuten 2024.pdf"), "v1\nsigned\n");
    git(&dir, &["rm", "-q", "-f", "corporate/A/Statuten 2024.pdf"]);
    ok(&dir, &["corporate", "add", &src, "corporate/A"]);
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
    assert!(said.contains("crediting Liabilities:Kreditoren") && !said.contains("Liabilities:Payable"), "{said}");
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

/// A VAT account was taken as the payable, and plain entries post there.
#[test]
fn no_vat_account_is_the_payable() {
    let dir = books("vat-payable", &[]);
    refused(&dir, &["config", "set", "bill.payable", "Liabilities:VAT:Output"], "VAT account");
}

// ---- found by the fourteenth swarm, of careless users, 2026-12-03 ----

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
    assert!(ok(&dir, &["check"]).contains("journal/2026.journal: missing"));
    ok(&dir, &["restore"]);
    as_the_books(&dir, "restored");
    // abo's own change, then a hand commit with abo's words over it.
    ok(&dir, &["post", "--date", "2027-01-06", "--desc", "x", "Expenses:General 1", "Assets:Cash"]);
    std::fs::write(dir.join("abo.toml"), read(&dir, "abo.toml").replace("address = \"\"", "address = \"Hauptstr 1\"")).unwrap();
    git(&dir, &["commit", "-qa", "--amend", "--no-edit", "--reset-author"]);
    ok(&dir, &["undo"]);
    assert!(!read(&dir, "abo.toml").contains("Hauptstr") && !read(&dir, "journal/2027.journal").contains("2027-01-06"));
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
    let o = run(dir.parent().unwrap(), &["post", "--dir", &at, "--date", "2027-03-01", "--desc", "Pens", "expenses:general 5", "Assets:Cash"]);
    assert!(!o.status.success() && err(&o).contains(&format!("`abo --dir={at} post ")) && err(&o).contains("--desc=Pens 'Expenses:General  5 EUR' 'Assets:Cash  -5 EUR'`"), "{}", err(&o));
    let o = run(dir.parent().unwrap(), &["--dir", &at, "post", "--date", "2027-03-01", "--desc", "Pens", "expenses:general 5", "Assets:Cash"]);
    assert!(err(&o).contains(&format!("`abo --dir={at} post ")) && err(&o).contains("--desc=Pens 'Expenses:General  5 EUR' 'Assets:Cash  -5 EUR'`"), "{}", err(&o));
    assert_eq!(subjects(&dir), before);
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
    // Not by `refused`, which types what is offered.
    let o = run(&dir, &["post", "--date", "2027-03-01", "--desc", "Pens", "expenses:general 5", "Assets:Cash"]);
    assert!(!o.status.success() && err(&o).contains("'Expenses:General  5 EUR' 'Assets:Cash  -5 EUR'`"), "{}", err(&o));
    assert!(!mark.exists());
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

/// The closed date moved back, not committed: committing it was offered,
/// with no word that it breaks the books.
#[test]
fn a_closed_date_moved_back_uncommitted_breaks_the_books() {
    let dir = books("reopened-uncommitted", &[]);
    close(&dir, "2027-03-31");
    std::fs::write(dir.join("abo.toml"), read(&dir, "abo.toml").replace("2027-03-31", "2027-03-01")).unwrap();
    // The books are the log's: the date moved back by hand changes nothing,
    // and no booking reaches into the period closed.
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains("abo.toml") && said.contains("`abo restore`") && !said.contains("git commit"), "{said}");
    ok(&dir, &["restore"]);
    refused(&dir, &["post", "--date", "2027-03-25", "--desc", "Late", "Expenses:General 5", "Assets:Cash"], "closed");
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
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// The output VAT account set to the payable abo takes, bill.payable
/// unset: accepted, and every bill paid when it came was refused.
#[test]
fn the_payable_taken_when_none_is_set_is_no_vat_account() {
    let dir = books("vat-fallback-payable", &[]);
    ok(&dir, &["config", "unset", "bill.payable"]);
    refused(&dir, &["config", "set", "vat", "{ method = \"effective\", input = \"Assets:VAT:Input\", output = \"Liabilities:Payable\" }"], "the payable abo takes is Liabilities:Payable");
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

// ---- found by the careless-user swarm of 2026-12-07 ----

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
    assert!(err(&o).contains("'Expenses:General  1 EUR' 'Assets:Cash  -1 EUR'`"), "{}", err(&o));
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
    git(&top.join("books"), &["config", "abo.home", "self"]);
    git(&top.join("books"), &["config", "user.name", "t"]);
    git(&top.join("books"), &["config", "user.email", "t@example.invalid"]);
    // Not by `abo`, whose copy would share the submodule's git directory.
    let books = top.join("books");
    let e = err(&run(&books, &["post", "--date", "2027-01-05", "--desc", "P", "Expenses:Genral 1", "Assets:Cash"]));
    sh(&books, &format!("ABO_TODAY={TODAY} {}", named(&e, "abo post").replacen("abo", env!("CARGO_BIN_EXE_abo"), 1)));
    assert!(read(&books, "journal/2027.journal").contains("Expenses:General"));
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

/// A second commodity on an account is booked on its account in it, named
/// after it: `Assets:Bank:$`, which I-A0 refused, though `$` is a commodity.
#[test]
fn an_account_in_a_currency_sign_is_booked() {
    let dir = books("sign-account", &[]);
    ok(&dir, &["post", "--date", "2027-01-01", "--desc", "Open", "Assets:Bank 100", "Equity:Opening"]);
    ok(&dir, &["commodity", "add", "$", "2"]);
    ok(&dir, &["price", "add", "2027-01-01", "$", "0.9", "EUR"]);
    ok(&dir, &["post", "--date", "2027-02-01", "--desc", "Dollars", "Assets:Bank 50 $ @@ 45 EUR", "Equity:Opening"]);
    ok(&dir, &["post", "--date", "2027-03-01", "--desc", "Lunch", "Expenses:General 20 $", "Assets:Bank"]);
    assert!(read(&dir, "journal/accounts.journal").contains("account Assets:Bank:$"));
    assert!(ok(&dir, &["check"]).contains("No problems"));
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
    refused(&dir, &["revert", "2"], "`abo unrecord --account=Assets:Bank --commodity=EUR`, then `abo unrecord --account=Assets:Bank --commodity=EUR` first, then this again");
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
    assert!(said.contains("`abo config set vat.output Liabilities:VAT:Output`"), "{said}");
    let said = refused(&dir, &["config", "set", "vat.input", "Assets:Receivable"], "I-C3");
    assert!(said.contains("`abo config set vat.input Assets:VAT:Input`"), "{said}");
    let said = refused(&dir, &["config", "set", "bill.payable", "Liabilities:VAT:Output"], "I-C3");
    assert!(!said.contains("Try:"), "{said}");
}

// ---- found by the careless-user swarm on 58ca23e (2026-12-07, the first round under the standard) ----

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
    // Read after the pull, its log is abo's last; HEAD reset behind it is
    // moved forward to it.
    let said = String::from_utf8_lossy(&abo(&dir, &["check"]).stdout).into_owned();
    assert!(said.contains("does not hold the last changes") && said.contains("`abo restore`"), "{said}");
    assert_eq!(invoice(&dir, "2027-0003", "2027-02-05", "5"), "3");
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
    assert!(said.contains("Try:\n  `abo post --date=2026-03-02 '--desc=Buy USD' 'Assets:Wise  1234.57 USD @@ 1137.409341 EUR' 'Assets:Bank  -1137.41 EUR' 'Expenses:ExchangeLosses 0.000659 EUR'`"), "{said}");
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
    assert!(ok(&dir, &["restore"]).contains("nothing to write again"));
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
    assert!(pl.lines().any(|l| l.contains("Expenses:ExchangeLosses") && l.contains(" 5.00 EUR")), "{pl}");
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

// ---- found by the careless-user swarm on bd8868d (round 4) ----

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
    let said = checked(&dir);
    assert!(said.contains("abo.toml:") && said.contains("journal/2027.journal:") && said.contains("`abo restore`"), "{said}");
    let said = ok(&dir, &["restore"]);
    assert!(said.contains("abo.toml") && said.contains("journal/2027.journal"), "{said}");
    assert_eq!(read(&dir, "abo.toml"), toml);
    assert_eq!(read(&dir, "journal/2027.journal"), j);
    assert!(ok(&dir, &["check"]).contains("No problems"));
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
/// valued both at one average of their costs, 850 each for 900 and 800.
/// Each is worth its own (G-H6); the balance sheet shows both at the latest
/// price, the first exchange's, and the rest as not realised.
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
    assert!(line("Assets:Bank:USD").contains("(900.00 EUR)") && line("Assets:Receivable:USD").contains("(900.00 EUR)") && line("not realised").contains(" 100.00 EUR"), "{bs}");
    assert_eq!([at_cost(&dir, &["Assets:Bank:USD"]), at_cost(&dir, &["Assets:Receivable:USD"])], ["900.00 EUR", "800.00 EUR"]);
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

/// A merge of a line with commits of abo's this copy's does not hold,
/// stopped on a conflict: abo said to finish it, which makes two lines.
/// It says to call it off.
#[test]
fn a_merge_of_two_lines_under_way_is_called_off() {
    let dir = two_copies("r5-merge-off");
    let o = Command::new("git").args(["merge", "-q", "--no-edit", "theirs"]).current_dir(&dir).output().unwrap();
    assert!(!o.status.success());
    let said = checked(&dir);
    assert!(said.contains("git is in the middle of a merge") && !said.contains("`git"), "{said}");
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
    // Each worth its cost in CHF at the day's price; the bill 10.65 EUR,
    // paid 10.70.
    assert!(j.contains("10.01 USD @@ 8.95 EUR") && j.contains("1.90 USD @@ 1.70 EUR") && j.contains("-10.14 CHF @@ 10.65 EUR"), "{j}");
    ok(&dir, &["account", "add", "Expenses:ExchangeLosses"]);
    ok(&dir, &["pay", &b, "--from", "Assets:Bank", "--date", "2027-02-10", "--cost", "10.70"]);
    assert!(read(&dir, "journal/2027.journal").contains("Expenses:ExchangeLosses                         0.05 EUR"), "{}", read(&dir, "journal/2027.journal"));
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
    assert!(flat(&dir).contains("Assets:Receivable:USD -108.10 USD @@ 97.29 EUR ; lots: 1.0.0 2027-02-01 108.1 97.29 Income:Sales 90.00 EUR Liabilities:VAT:Output 7.29 EUR"), "{}", flat(&dir));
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
    assert!(flat(&dir).contains("Assets:Receivable:GBP -119.00 GBP @@ 139.23 EUR ; lots: 1.0.0 2027-02-14 119 139.23 Income:Sales 117.00 EUR Liabilities:VAT:Output 22.23 EUR"), "{}", flat(&dir));
    let b = entry(&dir, &["bill", "--date", "2027-03-05", "--desc", "Tool", "Expenses:General 10.01 USD @@ 8.52 CHF", "Assets:VAT:Input 1.62 CHF", "Liabilities:Payable -10.14 CHF"]);
    ok(&dir, &["write-off", &b, "--credit", "--to", "Expenses:General", "--amount", "5.07", "--date", "2027-03-09"]);
    // Half of 10.14 CHF, worth 10.65 EUR, and of its VAT, 1.62 CHF worth 1.70.
    assert!(flat(&dir).contains("Liabilities:Payable:CHF 5.07 CHF @@ 5.33 EUR ; lots: 3.2.0 2027-03-05 -5.07 -5.33 Expenses:General:EUR -4.48 EUR Assets:VAT:Input -0.81 CHF @@ 0.85 EUR"), "{}", flat(&dir));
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
/// 0.0049 EUR, as an exchange difference until the last. What is booked is
/// worth whole cents, 12.06 EUR; a part is worth its share of what is left,
/// and realises nothing (§2.3).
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
    // 12.06 of 12: 1.00 and 1.01 in turn, half a cent rounded each way; 2.01
    // left of 2 CHF.
    let f = flat(&dir);
    assert_eq!(["1.00", "1.01"].map(|w| f.matches(&format!("Liabilities:Payable:CHF 1.00 CHF @@ {w} EUR")).count()), [5, 5], "{f}");
    let pl = ok(&dir, &["pl"]).split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(!pl.contains("Exchange") && pl.contains("Loss for the period 2.01 EUR"), "{pl}");
    assert_eq!(at_cost(&dir, &["Liabilities:Payable"]), "-2.01 EUR");
    // Paid in parts in EUR, each at its share, the last at what is left.
    ok(&dir, &["pay", "1", "--from", "Assets:Bank", "--amount", "1.00", "--cost", "1.01 EUR", "--date", "2027-02-07"]);
    ok(&dir, &["pay", "1", "--from", "Assets:Bank", "--cost", "1.00 EUR", "--date", "2027-02-07"]);
    assert_eq!(at_cost(&dir, &["Liabilities:Payable"]), "0");
    assert!(!ok(&dir, &["pl"]).contains("Exchange"));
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
    // 8.10 USD of VAT booked at 6.59 EUR: 3.75 of it at 3.05 EUR, the rest
    // at the 3.54 left.
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["price", "add", "2027-01-01", "USD", "0.8137", "EUR"]);
    ok(&dir, &["bill", "--date", "2027-04-01", "--desc", "Cloud", "Expenses:General 100.00 USD", "Assets:VAT:Input 8.10 USD", "Liabilities:Payable"]);
    ok(&dir, &["write-off", "3", "--credit", "--amount", "50", "--to", "Expenses:General", "--date", "2027-04-05"]);
    assert!(flat(&dir).contains("Assets:VAT:Input:USD -3.75 USD @@ 3.05 EUR"), "{}", flat(&dir));
    let pl = ok(&dir, &["pl"]);
    assert!(!pl.contains("realised"), "{pl}");
    ok(&dir, &["write-off", "3", "--credit", "--to", "Expenses:General", "--date", "2027-04-06"]);
    assert!(flat(&dir).contains("Assets:VAT:Input:USD -4.35 USD @@ 3.54 EUR"), "{}", flat(&dir));
    assert!(!ok(&dir, &["pl"]).contains("realised"));
}

/// A bill of 100.00 USD booked at 81.37 EUR, paid 0.02 USD at 0.02 EUR and
/// then 99.97 USD: 0.01 USD was left at a cost of 0.00 EUR, and every
/// payment and write-off of it refused (I-E2). A part is worth its share of
/// what is left, 81.34 EUR here, and the rest the cent left; and a part
/// never takes more than is left, none being left below nought (§2.3).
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
    assert_eq!(flat(&dir).matches("Liabilities:Payable:USD 0.01 USD @@ 0.01 EUR").count(), 2, "{}", flat(&dir));
    assert_eq!(at_cost(&dir, &["Liabilities:Payable"]), "0");
    // 0.04 USD booked at 0.02 EUR, written off a cent at a time: two of them
    // at 0.01 EUR, which is all there is, and two at nought.
    ok(&dir, &["price", "add", "2027-04-04", "USD", "0.5", "EUR"]);
    ok(&dir, &["bill", "--date", "2027-04-04", "--desc", "Tool", "Expenses:General 0.04 USD", "Liabilities:Payable"]);
    for _ in 0..4 {
        ok(&dir, &["write-off", "9", "--to", "Income:Forgiven", "--amount", "0.01", "--date", "2027-04-05"]);
    }
    let f = flat(&dir);
    assert_eq!(["0.00", "0.01"].map(|w| f.matches(&format!("Liabilities:Payable:USD 0.01 USD @@ {w} EUR")).count()), [2, 4], "{f}");
    assert_eq!(at_cost(&dir, &["Liabilities:Payable"]), "0");
    ok(&dir, &["check"]);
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
    let said = checked(&dir);
    assert!(said.contains("invoices/2027/2027-0001.pdf") && said.contains("journal/2027.journal:"), "{said}");
    let said = ok(&dir, &["restore"]);
    assert!(said.contains("invoices/2027/2027-0001.pdf") && said.contains(&doc), "{said}");
    assert_eq!(std::fs::read(dir.join("invoices/2027/2027-0001.pdf")).unwrap(), pdf);
    assert_eq!(std::fs::read(dir.join(&doc)).unwrap(), scan);
    assert_eq!(read(&dir, "journal/2027.journal"), j);
    assert!(ok(&dir, &["check"]).contains("No problems"));
    clean(&dir);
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
    assert!(pl.contains("Income:ExchangeGains 30.00 EUR") && !pl.contains("Losses"), "{pl}");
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
    assert!(flat(&dir).contains("Assets:VAT:Input 500 JPY @@ 4.00 EUR Liabilities:Payable:JPY -1000 JPY @@ 5.00 EUR"), "{}", flat(&dir));
    ok(&dir, &["write-off", "1", "--credit", "--amount", "300", "--to", "Expenses:General", "--date", "2027-03-03"]);
    assert!(!ok(&dir, &["pl"]).contains("realised"));
    // 10000 JPY at 61.20 EUR, its VAT 1000 JPY at 6.25: half credited, the
    // half left of each at what it was booked at less what went.
    let dir = books("r9-bill-vat-cost-2", &[]);
    ok(&dir, &["commodity", "add", "JPY", "0"]);
    ok(&dir, &["bill", "--date", "2027-03-01", "--desc", "T", "Expenses:General 10000 JPY @@ 61.20 EUR", "Assets:VAT:Input 1000 JPY @@ 6.25 EUR", "Liabilities:Payable -11000 JPY @@ 67.45 EUR"]);
    ok(&dir, &["write-off", "1", "--credit", "--amount", "5500", "--to", "Expenses:General", "--date", "2027-03-03"]);
    assert!(!ok(&dir, &["pl"]).contains("Exchange"));
    // The last takes all that is left: nothing of either is worth anything.
    ok(&dir, &["write-off", "1", "--credit", "--to", "Expenses:General", "--date", "2027-03-04"]);
    assert_eq!(at_cost(&dir, &["Assets:VAT", "Liabilities:Payable"]), "0");
    assert!(!ok(&dir, &["pl"]).contains("Exchange"));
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

/// What `accounts` hold is worth as booked, by hledger: one sum, `0` at nought.
fn at_cost(dir: &Path, accounts: &[&str]) -> String {
    let o = Command::new("hledger").args(["--no-conf", "-f", "journal/main.journal", "bal", "-B", "-1"]).args(accounts).current_dir(dir).output().unwrap();
    assert!(o.status.success(), "{}", err(&o));
    let out = String::from_utf8_lossy(&o.stdout).into_owned();
    out.lines().last().unwrap_or("0").trim().to_string()
}

/// Exchange differences, realised and not, from `pl` and `bs`: each line's
/// amount, `None` where the line is not shown.
fn exchange_differences(dir: &Path) -> (Option<String>, Option<String>) {
    let line = |out: String, label: &str| out.lines().find(|l| l.contains(label)).map(|l| l.split_whitespace().rev().nth(1).unwrap_or_default().to_string());
    let pl = ok(dir, &["pl"]);
    let of = |a: &str| line(pl.clone(), a).map_or(rust_decimal::Decimal::ZERO, |q| q.replace(',', "").parse().unwrap());
    let realised = of("Income:ExchangeGains") - of("Expenses:ExchangeLosses");
    (Some(format!("{realised:.2}")).filter(|_| !realised.is_zero()), line(ok(dir, &["bs", "2027-12-31"]), "not realised"))
}

/// Books a case is tried on: in a directory, each command run by abo, its
/// reports read; or in memory, each command read as the log's are and made
/// on the model, with no git and no hledger, thousands of times faster.
/// What is the model's alone is tried so, case by case, and one case of each
/// kind by abo too.
enum Tried {
    Run(PathBuf),
    Made(abo::model::Books),
}

impl Tried {
    /// New books, as `books` opens them: by abo where `run`, else in memory.
    fn new(name: &str, run: bool) -> Tried {
        let dir = books(name, &[]);
        if run {
            return Tried::Run(dir);
        }
        let (m, problems) = abo::log::replay(&read(&dir, "abo.log")).unwrap();
        assert_eq!(problems, vec![]);
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
        Tried::Made(m)
    }

    fn ok(&mut self, args: &[&str]) {
        let m = match self {
            Tried::Run(dir) => return drop(ok(dir, args)),
            Tried::Made(m) => m,
        };
        let mut argv: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        // As `abo pay` fills it in: the log's command names it.
        if args[0] == "pay" {
            if !args.contains(&"--from") {
                argv.extend(["--from".into(), m.paid_from()]);
            }
            if !args.contains(&"--amount") {
                argv.extend(["--amount".into(), m.open(args[1].parse().unwrap(), &m.standing()).to_string()]);
            }
        }
        for op in abo::command::ops(&argv, m, None).unwrap() {
            *m = abo::model::apply(m, &op, TODAY.parse().unwrap()).unwrap_or_else(|v| panic!("{args:?}: {v:?}"));
        }
    }

    /// As `exchange_differences`; in memory, by the model's own sums, of the
    /// same days: `abo pl` through today's year, `abo bs` through 2027.
    fn differences(&self) -> (Option<String>, Option<String>) {
        match self {
            Tried::Run(dir) => exchange_differences(dir),
            Tried::Made(m) => {
                let end: abo::model::Date = "2027-12-31".parse().unwrap();
                let said = |q| Some(abo::model::round(q, 2)).filter(|q| !q.is_zero()).map(|q| format!("{q:.2}"));
                let ps: Vec<_> = m.all_postings().into_iter().filter(|(_, d, _)| *d <= end).map(|(.., p)| p).collect();
                let realised = -ps.iter().filter(|p| abo::model::exchange(m, &p.account)).map(|p| p.worth()).sum::<rust_decimal::Decimal>();
                let held = |p: &&abo::model::Posting| p.account.starts_with("Assets") || p.account.starts_with("Liabilities");
                let open = ps.iter().filter(held).filter_map(|p| Some(p.amount.quantity * m.rate(&p.amount.commodity, end)? - p.worth())).sum();
                (said(realised), said(open))
            }
        }
    }

    fn payable_of(&self, id: usize) -> String {
        match self {
            Tried::Run(dir) => payable_in(&read(dir, "journal/2027.journal"), id),
            Tried::Made(m) => payable_in(&abo::model::render(m)["journal/2027.journal"], id),
        }
        .split(" ; lots:")
        .next()
        .unwrap()
        .to_string()
    }

    /// No problem in the books; those in a directory are taken away.
    fn sound(&self) {
        match self {
            Tried::Run(dir) => assert!(ok(dir, &["check"]).contains("No problems")),
            Tried::Made(m) => assert_eq!(abo::model::check(m), vec![]),
        }
    }

    fn done(self) {
        if let Tried::Run(dir) = self {
            let _ = std::fs::remove_dir_all(dir.parent().unwrap());
        }
    }
}

/// Reverting an earlier part of a foreign debt settled in parts realised
/// the cent between its share and the last part's: of 3 USD booked at
/// 2.00 EUR, paid in parts of 1 USD at 0.67, 0.67 and 0.66, the first
/// reverted realised 0.01 EUR, the parts after it worked out again as
/// though it had never been. The parts keep the shares they took: the
/// reversal gives back 0.67, and takes back the loss its payment booked, no
/// more; and 1 USD is owed again at 0.67 EUR (§2.3). The same for parts
/// paid in USD at no cost, for the last part, and for a reversal of a
/// reversal.
#[test]
fn a_part_reverted_gives_back_the_share_it_took() {
    // The bill's cost, the payments' way, the parts reverted, and what is
    // then realised and not: of each part that stands, its share less the
    // 0.90 paid, in euros or in dollars held at that. Of 0.02 EUR, a third
    // is 0.01, half of the rest 0.01 too, and nothing is left.
    type Case = (&'static str, bool, &'static [usize], Option<&'static str>, &'static str);
    let cases: [Case; 7] = [
        ("2.00", true, &[2], Some("-0.47"), "-0.23"),
        ("0.02", true, &[2], Some("-1.79"), "-0.89"),
        ("2.00", true, &[3], Some("-0.47"), "-0.23"),
        ("2.00", true, &[4], Some("-0.46"), "-0.24"),
        ("2.00", true, &[2, 5], Some("-0.70"), ""),
        ("2.00", false, &[3], Some("-0.47"), "-0.23"),
        ("2.00", false, &[5], Some("-0.46"), "-0.24"),
    ];
    for (i, (cost, at_cost, reverted, realised_then, not_realised)) in cases.into_iter().enumerate() {
        // By abo, one paid at a cost and one in dollars.
        let mut dir = Tried::new(&format!("r11-revert-part-{i}"), matches!(i, 0 | 5));
        dir.ok(&["commodity", "add", "USD", "2"]);
        dir.ok(&["account", "add", "Income:ExchangeGains"]);
        dir.ok(&["account", "add", "Expenses:ExchangeLosses"]);
        dir.ok(&["price", "add", "2027-01-01", "USD", "0.90", "EUR"]);
        if !at_cost {
            dir.ok(&["post", "--date", "2027-01-10", "--desc", "dollars", "Assets:Bank 10 USD @@ 9.00 EUR", "Equity:Opening"]);
        }
        let bill = if at_cost { "1" } else { "2" };
        dir.ok(&["bill", "--date", "2027-02-01", "--desc", "T", &format!("Expenses:General 3.00 USD @@ {cost} EUR"), &format!("Liabilities:Payable -3.00 USD @@ {cost} EUR")]);
        for day in ["02", "03", "04"] {
            match at_cost {
                true => dir.ok(&["pay", bill, "--amount", "1", "--cost", "0.90 EUR", "--date", &format!("2027-02-{day}")]),
                false => dir.ok(&["pay", bill, "--amount", "1", "--from", "Assets:Bank", "--date", &format!("2027-02-{day}")]),
            };
        }
        let realised_before = dir.differences().0;
        for r in reverted {
            dir.ok(&["revert", &r.to_string(), "--date", "2027-02-05"]);
        }
        let (realised, not) = dir.differences();
        assert_eq!(realised.as_deref(), realised_then, "case {i}: what the parts standing realised");
        assert_eq!(not.unwrap_or_default(), not_realised, "case {i}");
        dir.sound();
        // What is left paid off: the debt's cost all given back.
        if !not_realised.is_empty() {
            match at_cost {
                true => dir.ok(&["pay", bill, "--cost", "0.90 EUR", "--date", "2027-02-06"]),
                false => dir.ok(&["pay", bill, "--from", "Assets:Bank", "--date", "2027-02-06"]),
            };
            assert_eq!(dir.differences(), (realised_before.clone(), None), "case {i}");
        }
        dir.done();
    }
}

/// Of 2 USD booked at 2.01 EUR, paid in two parts at 1.01 and 1.00 EUR,
/// the first reverted: 1 USD is owed again at 1.01 EUR, as hledger reads
/// it at cost, not realised 0.11 EUR at 0.90; the gain of the part that
/// stands, 0.10, is realised, and 0.21 once both stand again.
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
    assert_eq!(exchange_differences(&dir), (Some("0.10".to_string()), Some("0.11".to_string())));
    let o = Command::new("hledger").args(["-f", "journal/main.journal", "bal", "-B", "-N", "Liabilities"]).current_dir(&dir).output();
    if let Ok(o) = o {
        assert!(String::from_utf8_lossy(&o.stdout).contains("-1.01 EUR"), "{}", String::from_utf8_lossy(&o.stdout));
    }
    // A reversal of the reversal: both parts stand again, the debt settled.
    ok(&dir, &["revert", "4", "--date", "2027-02-06"]);
    assert_eq!(exchange_differences(&dir), (Some("0.21".to_string()), None));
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
        assert!(abo_ok(&dir, &["check"]), "{n}");
        r11_as(&dir, "eve", "2027-03-03T10:00:00", &["git", "revert", "--no-edit", "HEAD"]);
        assert_eq!(read(&dir, "journal/2027.journal"), j, "{n}");
        assert_eq!((r11_writer(&dir, 1).as_str(), r11_writer(&dir, 2).as_str()), ("anna", "bob"), "{n}");
    }
}

/// Whether `abo args` succeeds in `dir`.
fn abo_ok(dir: &Path, args: &[&str]) -> bool {
    abo(dir, args).status.success()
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
        // The books hold no such file, and abo leaves it.
        assert!(ok(&dir, &["check"]).contains("No problems"));
        ok(&dir, &["restore"]);
        assert_eq!(read(&dir, p), text);
        if p == "partners.toml" {
            // Where abo has one to write, the person's is kept aside.
            let o = abo(&dir, &["partner", "add", "acme", "--name", "Acme", "--ni"]);
            assert!(o.status.success() && err(&o).contains("the edited one is kept, .abo/aside/"), "{}", err(&o));
            ok(&dir, &["undo"]);
            continue;
        }
        std::fs::remove_file(dir.join(p)).unwrap();
        assert!(ok(&dir, &["check"]).contains("No problems"));
    }
}

// ---- found by the careless-user swarm on 7dd58a5 (round 12): money ----

/// The posting of entry `id` to the payable, its words one space apart.
fn payable_in(journal: &str, id: usize) -> String {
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
        // (11), A again (12): the 0.66 that 10 gave back, the rest at 0.67.
        (&["p", "p", "p", "r3", "r5", "p", "r6", "r9", "r8", "r10", "C"], &[(9, "1.00 USD @@ 0.66 EUR"), (10, "-1.00 USD @@ 0.66 EUR"), (12, "1.00 USD @@ 0.66 EUR"), (13, "1.00 USD @@ 0.67 EUR")], &[(13, "1.00 USD @@ 0.67 EUR")]),
        // A again with all that is open: what is left, 0.67.
        (&["p", "p", "p", "r3", "r6"], &[(7, "1.00 USD @@ 0.67 EUR")], &[]),
    ];
    for (i, (steps, at_cost, in_usd)) in cases.into_iter().enumerate() {
        for usd in [false, true] {
            // By abo, the swarm's own.
            let mut dir = Tried::new(&format!("r12-made-again-{i}-{usd}"), i == 0);
            dir.ok(&["commodity", "add", "USD", "2"]);
            dir.ok(&["account", "add", "Income:ExchangeGains"]);
            dir.ok(&["account", "add", "Expenses:ExchangeLosses"]);
            dir.ok(&["account", "add", "Assets:Dollars"]);
            dir.ok(&["post", "--date", "2027-01-10", "--desc", "dollars", "Assets:Dollars 10 USD @@ 10.00 EUR", "Equity:Opening"]);
            dir.ok(&["bill", "--date", "2027-02-01", "--desc", "T", "Expenses:General 3.00 USD @@ 2.00 EUR", "Liabilities:Payable -3.00 USD @@ 2.00 EUR"]);
            for (n, step) in steps.iter().enumerate() {
                let date = format!("2027-02-{:02}", n + 2);
                match *step {
                    "p" if usd => dir.ok(&["pay", "2", "--amount", "1", "--from", "Assets:Dollars", "--date", &date]),
                    "p" => dir.ok(&["pay", "2", "--amount", "1", "--cost", "1 EUR", "--date", &date]),
                    "C" => dir.ok(&["pay", "2", "--cost", "1 EUR", "--date", &date]),
                    r => dir.ok(&["revert", &r[1..], "--date", &date]),
                };
            }
            for (id, posting) in if usd { in_usd } else { at_cost } {
                assert_eq!(dir.payable_of(*id), format!("Liabilities:Payable:USD {posting}"), "case {i}, in USD {usd}: entry {id}");
            }
            // Settled: 3 USD, worth 2.00 EUR, paid at 1.00 EUR each.
            let (realised, not) = dir.differences();
            assert_eq!(not, None, "case {i}, in USD {usd}");
            assert_eq!(realised.as_deref(), Some("-1.00"), "case {i}, in USD {usd}");
            dir.sound();
            dir.done();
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

/// The entry comment `id` is on, as `abo comments` says, and its text.
fn r13_comment(dir: &Path, id: usize) -> (u64, String) {
    let v = json(dir, &["comments"]);
    let c = v["comments"].as_array().unwrap().iter().find(|c| c["id"] == id).unwrap_or_else(|| panic!("no comment {id}: {v}"));
    (c["of"].as_u64().unwrap(), c["text"].as_str().unwrap().to_string())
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
        assert!(a.contains("1.00 USD @@ 0.67 EUR"), "{a}");
        // The lot it was owed at again, which the payments left.
        assert!(block.contains("1.00 USD @@ 0.6"), "{block}");
        assert_eq!(closed(), before, "in USD {usd}: the closed year changed");
        for day in ["2026-12-02", "2026-12-31", "2027-01-03", "2027-01-04", "2027-01-05", "2027-01-06", "2027-12-31"] {
            let bs = ok(&dir, &["bs", day]);
            assert!(bs.contains("Difference (should be nil)                                0.00 EUR"), "in USD {usd}, {day}: {bs}");
        }
        // Settled: the debt is worth nothing.
        assert_eq!(at_cost(&dir, &["Liabilities:Payable"]), "0", "in USD {usd}");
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

/// Bill Paper (1), its partner bobs, and alice's comment 1 on it.
fn r14_bill(name: &str) -> PathBuf {
    let abo = env!("CARGO_BIN_EXE_abo");
    let dir = books(name, &["--vat", "none"]);
    ok(&dir, &["partner", "add", "--name", "Bob's", "bobs"]);
    ok(&dir, &["bill", "--date", "2027-03-01", "--desc", "Paper", "--partner", "bobs", "Expenses:General 10", "Liabilities:Payable"]);
    r11_as(&dir, "alice", "2027-03-03T10:00:00", &[abo, "comment", "1", "Ask the accountant"]);
    dir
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

// ---- swarm round 14: money ----

// ---- swarm round 15 ----

// ---- swarm round 16: policy ----

/// `abo config set company.currency` while a period is closed: the closed
/// year's reports changed. What an entry is worth is settled in it, so it
/// is not changed once there is one (N2).
#[test]
fn the_currency_is_not_changed_once_an_entry_is_booked() {
    let dir = books("r16-currency", &["--vat", "none"]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["post", "--date", "2026-01-10", "--desc", "Capital", "Assets:Bank 1000", "Equity:Opening"]);
    close(&dir, "2026-12-31");
    let pl = ok(&dir, &["pl", "-p", "2026"]);
    let said = refused(&dir, &["config", "set", "company.currency", "USD"], "N2");
    assert!(said.contains("company.currency") && !said.contains("reopen"), "{said}");
    assert_eq!(ok(&dir, &["pl", "-p", "2026"]), pl);
    // With none, it is changed as before.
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
    ok(&dir, &["price", "add", "2026-01-15", "USD", "0.80", "CHF"]);
    ok(&dir, &["price", "add", "2026-01-15", "CHF", "1.50"]);
    ok(&dir, &["post", "--date", "2026-01-10", "--desc", "Capital", "Assets:Bank 1000", "Equity:Opening"]);
    ok(&dir, &["post", "--date", "2026-02-01", "--desc", "Buy USD", "Assets:Bank 100 USD @@ 90.00", "Assets:Bank -90.00"]);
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
        assert!(said.contains("`abo restore`") && !said.contains("notes.txt"), "{mode}: {said}");
        ok(&dir, &["restore"]);
        assert!(read(&dir, "abo.toml").contains("closed_through"), "{mode}");
        assert!(ok(&dir, &["check"]).contains("No problems"), "{mode}");
    }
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

// ---- swarm round 19: the log's guard ----

/// A clone of `dir`, beside it, with git's name and email set, made its own home.
fn cloned(dir: &Path, name: &str) -> PathBuf {
    let c = dir.with_extension(name);
    let _ = std::fs::remove_dir_all(&c);
    git(dir.parent().unwrap(), &["clone", "-q", dir.to_str().unwrap(), c.to_str().unwrap()]);
    git(&c, &["config", "user.name", "t"]);
    git(&c, &["config", "user.email", "t@example.invalid"]);
    // Its own home, with no refs/abo/last until abo reads it (MODEL §8).
    git(&c, &["config", "abo.home", "self"]);
    c
}

/// abo.toml taken out, or abo.log in a clone: every command stopped,
/// restore too. The books are found by HEAD's files, and restore writes
/// each back.
#[test]
fn a_missing_abo_toml_or_log_is_written_back() {
    let dir = books("r19-missing", &["--vat", "none"]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Pens", "Expenses:General 5", "Assets:Bank"]);
    let c = cloned(&dir, "clone");
    for (books, f) in [(&dir, "abo.toml"), (&c, "abo.log")] {
        let was = read(books, f);
        std::fs::remove_file(books.join(f)).unwrap();
        assert!(checked(books).contains("`abo restore`"), "{f}");
        ok(books, &["restore"]);
        assert_eq!(read(books, f), was, "{f}");
        assert!(checked(books).contains("No problems"), "{f}");
    }
}

/// After a reset to before the books had a log, restore committed books without
/// the opening, and could not put it back: it is the log's first line, from
/// abo's last commit.
#[test]
fn restore_after_a_reset_to_before_the_log_puts_back_the_opening() {
    let dir = books("r19-opening", &["--vat", "none"]);
    opened_from(&dir, |t| t);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Pens", "Expenses:General 5", "Assets:Bank"]);
    let log = read(&dir, "abo.log");
    git(&dir, &["reset", "-q", "--hard", "HEAD~2"]);
    ok(&dir, &["restore"]);
    assert_eq!(read(&dir, "abo.log"), log);
    assert!(checked(&dir).contains("No problems"));
}

/// Books an abo before the log kept are said to be so, and changed by nothing
/// (MODEL §9).
#[test]
fn books_from_before_the_log_are_refused() {
    let dir = books("no-log", &["--vat", "none"]);
    logless(&dir);
    std::fs::write(dir.join("abo.toml"), read(&dir, "abo.toml").replacen("log = \"abo.log\"\n", "", 1)).unwrap();
    git(&dir, &["commit", "-qam", "As before the log"]);
    git(&dir, &["update-ref", "refs/abo/last", "HEAD"]);
    let _ = std::fs::remove_dir_all(dir.join(".abo"));
    let head = git_out(&dir, &["rev-parse", "HEAD"]);
    for a in [&["check"][..], &["balance"], &["account", "add", "Expenses:New"]] {
        refused(&dir, a, "an abo before the log kept them");
    }
    assert_eq!(git_out(&dir, &["rev-parse", "HEAD"]), head);
}

/// The abo before the log, run on books after it, issued an invoice the new
/// abo issued again. abo.toml's first line is a key that abo refuses.
#[test]
fn abo_toml_holds_the_key_an_abo_before_the_log_refuses() {
    let dir = books("r19-mark", &["--vat", "none"]);
    assert!(read(&dir, "abo.toml").starts_with("log = \"abo.log\"\n"));
}

// ---- swarm round 19: inbox ----

/// What `abo check` says of each entry of the hand journal, by its line.
fn r19_inbox(dir: &Path) -> Vec<String> {
    json(dir, &["check"]).as_array().unwrap().iter().filter_map(|s| s.as_str()).filter(|s| s.starts_with("journal/hand.journal:")).map(String::from).collect()
}

/// Each command `said` offers, run in turn: those to run first, then the
/// one that books the entry.
fn r19_run(dir: &Path, said: &str) {
    let argvs = suggested::suggested(said);
    assert!(!argvs.is_empty(), "no command offered: {said}");
    for argv in argvs {
        let words: Vec<&str> = argv[1..].iter().map(String::as_str).collect();
        ok(dir, &words);
    }
}

/// Two alike entries typed: the same command offered for both, the second
/// refused by N8, then both said booked by the one entry. An offered
/// command is the operation tried on the books, after those offered above
/// it; and the hand journal's entries are matched to abo's one to one.
#[test]
fn two_alike_typed_entries_are_offered_two_bookings() {
    let dir = books("r19-alike", &["--vat", "none"]);
    let coffee = "2027-02-01 Coffee\n    Expenses:General   3.20 EUR\n    Assets:Bank\n\n";
    std::fs::write(dir.join("journal/hand.journal"), coffee.repeat(2)).unwrap();
    let said = r19_inbox(&dir);
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(!said[0].contains("--again") && said[1].contains("--again"), "{said:?}");
    for s in &said {
        r19_run(&dir, s);
    }
    let said = r19_inbox(&dir);
    assert!(said[0].contains("as entries 1 and 2:") && said[1].contains("as entries 3 and 4:"), "{said:?}");
}

/// A typed payment of a bill, and an invoice sent without abo: each was
/// offered `abo post`, which I-P3 refuses. Offered `abo pay` and `abo
/// book-invoice` instead, where what they book is the entry typed: the
/// payment's description `abo pay`'s, the debts on their accounts for the
/// commodity, the invoice's number its code (round 20).
#[test]
fn a_typed_payment_and_invoice_are_offered_pay_and_book_invoice() {
    let dir = books("r19-pay", &["--vat", "none"]);
    ok(&dir, &["bill", "--date", "2027-01-05", "--desc", "Chairs", "Expenses:General 400", "Liabilities:Payable"]);
    let typed = "2027-02-02 Pay Chairs\n    Liabilities:Payable:EUR   400.00 EUR\n    Assets:Bank\n\n\
                 2027-02-03 (2027-017) Sold consulting\n    Assets:Receivable:EUR   100.00 EUR\n    Income:Sales\n\n\
                 2027-02-04 Sold more\n    Assets:Receivable:EUR   50.00 EUR\n    Income:Sales\n";
    std::fs::write(dir.join("journal/hand.journal"), typed).unwrap();
    let said = r19_inbox(&dir);
    assert!(said[0].contains("`abo pay ") && said[0].contains("-- 1`"), "{said:?}");
    assert!(said[1].contains("`abo book-invoice ") && said[1].contains("--number=2027-017"), "{said:?}");
    assert!(said[2].contains("no command of abo's books it as typed"), "{said:?}");
    r19_run(&dir, &said[0]);
    r19_run(&dir, &said[1]);
    let said = r19_inbox(&dir);
    assert!(said[0].contains("hold it already") && said[1].contains("hold it already"), "{said:?}");
    // A payment no open bill takes: said, nothing offered.
    std::fs::write(dir.join("journal/hand.journal"), "2027-02-05 Pay Chairs\n    Liabilities:Payable:EUR   400.00 EUR\n    Assets:Bank\n").unwrap();
    let said = r19_inbox(&dir);
    assert!(said[0].contains("no command of abo's books it as typed") && suggested::suggested(&said[0]).is_empty(), "{said:?}");
}

/// A typed entry on an account not declared: offered a command I-A1
/// refuses. Offered `abo account add` first; a bare amount is in the
/// company's currency, as `abo post` takes one.
#[test]
fn a_typed_entry_on_an_undeclared_account_is_offered_its_declaration_first() {
    let dir = books("r19-undeclared", &["--vat", "none"]);
    std::fs::write(dir.join("journal/hand.journal"), "2027-02-22 Taxi\n    Expenses:Travl   35.00 EUR\n    Assets:Bank\n\n2027-02-23 Lunch\n    Expenses:General   20\n    Assets:Bank\n").unwrap();
    let said = r19_inbox(&dir);
    assert!(said[0].contains("first `abo account add Expenses:Travl`, then `abo "), "{said:?}");
    assert!(said[1].contains("'Expenses:General  20 EUR'"), "{said:?}");
    for s in &said {
        r19_run(&dir, s);
    }
    let said = r19_inbox(&dir);
    assert!(said.iter().all(|s| s.contains("hold it already")), "{said:?}");
}

/// An entry hledger cannot read hid every other: said alone, at its line;
/// the others offered their commands.
#[test]
fn an_unreadable_typed_entry_hides_only_itself() {
    let dir = books("r19-unreadable", &["--vat", "none"]);
    let typed = "2027-02-01 Off\n    Expenses:General   3 EUR\n    Assets:Bank   -4 EUR\n\n2027-13-01 Bad day\n    Expenses:General   3 EUR\n    Assets:Bank\n\n2027-02-03 Fine\n    Expenses:General   3 EUR\n    Assets:Bank\n";
    std::fs::write(dir.join("journal/hand.journal"), typed).unwrap();
    let said = r19_inbox(&dir);
    assert_eq!(said.len(), 3, "{said:?}");
    assert!(said[0].starts_with("journal/hand.journal:1: hledger cannot read it: ") && said[0].contains("unbalanced"), "{said:?}");
    assert!(said[1].starts_with("journal/hand.journal:5: hledger cannot read it: "), "{said:?}");
    assert!(said[2].starts_with("journal/hand.journal:9: 2027-02-03 Fine: `abo bill "), "{said:?}");
}

// ---- round 20: the books have one home ----

/// A clone, its home the copy it came from, made ready to change.
fn clone_of(home: &Path, name: &str, bare: bool) -> PathBuf {
    let c = home.with_extension(name);
    let _ = std::fs::remove_dir_all(&c);
    let mut args = vec!["clone", "-q"];
    if bare {
        args.push("--bare");
    }
    args.extend([home.to_str().unwrap(), c.to_str().unwrap()]);
    git(home.parent().unwrap(), &args);
    if !bare {
        git(&c, &["config", "user.name", "t"]);
        git(&c, &["config", "user.email", "t@example.invalid"]);
    }
    c
}

/// A bare home of the books `books`, beside them: the copy clones are made
/// of, made a home of abo's by `abo receive --install`.
fn bare_home(books: &Path) -> PathBuf {
    let home = clone_of(books, "git", true);
    ok(&home, &["receive", "--install"]);
    home
}

fn post(dir: &Path, desc: &str) -> String {
    entry(dir, &["post", "--date", "2027-01-05", "--desc", desc, "Expenses:General 1", "Assets:Bank"])
}

/// Two clones changed the books, each unaware of the other, and each gave
/// the same id; merged, one change was lost. Each change is made on the
/// home's last commit, and reaches it before it is said made.
#[test]
fn two_clones_never_give_one_id() {
    let home = bare_home(&books("r20-two", &[]));
    let (a, b) = (clone_of(&home, "a", false), clone_of(&home, "b", false));
    let x = post(&a, "From A");
    let y = post(&b, "From B");
    assert_ne!(x, y);
    // Both reached the home, and A, brought forward by its next change, holds both.
    let z = post(&a, "A again");
    let ids: Vec<String> = json(&a, &["entries"]).as_array().unwrap().iter().map(|e| e["entry"].to_string()).collect();
    for i in [&x, &y, &z] {
        assert!(ids.contains(i), "{i} in {ids:?}");
    }
    assert_eq!(git_out(&a, &["rev-parse", "HEAD"]), git_out(&home, &["rev-parse", "HEAD"]));
    assert!(git_out(&home, &["show", "HEAD:abo.log"]).contains("From B") && read(&a, "abo.log").contains("From B"));
}

/// A reset in a clone took the last lines out, and its next change gave
/// their ids again. The clone is behind its home, and is brought forward.
#[test]
fn a_reset_in_a_clone_is_brought_forward() {
    let home = bare_home(&books("r20-reset", &[]));
    let a = clone_of(&home, "a", false);
    let x = post(&a, "One");
    git(&a, &["reset", "-q", "--hard", "HEAD~1"]);
    let y = post(&a, "Two");
    assert_ne!(x, y);
    assert!(read(&a, "abo.log").contains("--desc=One"));
}

/// A bare home takes no push but abo's history: a hand commit of abo's
/// files, a merge, or a push that takes commits out are refused there, and
/// the clone is told to set its commits aside and take the home's.
#[test]
fn a_bare_home_takes_only_abos_history() {
    let books = books("r20-bare", &[]);
    let bare = bare_home(&books);
    let a = clone_of(&bare, "a", false);
    post(&a, "One");
    assert!(git_out(&bare, &["log", "-1", "--format=%s"]).contains("One"));
    // A hand commit of a journal: refused by the home.
    std::fs::write(a.join("journal/2027.journal"), read(&a, "journal/2027.journal") + "\n2027-01-06 Typed\n    Expenses:General  5 EUR\n    Assets:Bank\n").unwrap();
    by_hand(&a, "typed");
    let o = Command::new("git").args(["push", "-q"]).current_dir(&a).output().unwrap();
    assert!(!o.status.success() && err(&o).contains("is not a commit of abo's"), "{}", err(&o));
    // abo says so, with the mend that works, and makes a change on the
    // home's books all the same.
    let said = refused_out(&a);
    assert!(said.contains("The home would not take them") && !said.contains("`git"), "{said}");
    let typed = read(&a, "journal/2027.journal");
    let o = abo(&a, &["post", "--date", "2027-01-07", "--desc", "Two", "Expenses:General 1", "Assets:Bank"]);
    assert!(o.status.success() && err(&o).contains("the files on disk are left as they are"), "{}", err(&o));
    assert!(git_out(&bare, &["show", "HEAD:abo.log"]).contains("--desc=Two") && read(&a, "journal/2027.journal") == typed);
    git(&a, &["reset", "-q", "--hard", "origin/master"]);
    post(&a, "Three");
    // A push that takes the last commit out: refused.
    git(&a, &["reset", "-q", "--hard", "HEAD~1"]);
    let o = Command::new("git").args(["push", "-q", "-f"]).current_dir(&a).output().unwrap();
    assert!(!o.status.success() && err(&o).contains("does not follow the home's last commit"), "{}", err(&o));
}

/// A copy that made a change while it was its own home, set to follow the
/// home again: apart from it, it is told each line it holds that the home
/// does not, as the command that makes it again.
#[test]
fn a_copy_apart_from_its_home_says_each_change_it_holds() {
    let home = bare_home(&books("r20-apart", &[]));
    let (a, b) = (clone_of(&home, "a", false), clone_of(&home, "b", false));
    git(&b, &["branch", "--unset-upstream"]);
    git(&b, &["config", "abo.home", "self"]);
    post(&b, "Only in B");
    git(&b, &["config", "--unset", "abo.home"]);
    git(&b, &["branch", "-u", "origin/master"]);
    post(&a, "From A");
    let said = refused_out(&b);
    assert!(said.contains("Book Only in B") && !said.contains("`git"), "{said}");
}

/// A home that cannot be reached refuses the change, naming the mends; the
/// books still read.
#[test]
fn an_unreachable_home_refuses_a_change() {
    let home = bare_home(&books("r20-gone", &[]));
    let a = clone_of(&home, "a", false);
    std::fs::rename(&home, home.with_extension("moved")).unwrap();
    let said = refused(&a, &["post", "--date", "2027-01-07", "--desc", "X", "Expenses:General 1", "Assets:Bank"], "cannot be reached");
    assert!(!said.contains("abo.home"), "{said}");
    ok(&a, &["entries"]);
}

/// A push the home refuses — a hook of its own, not abo's, refuses it —
/// changes nothing in the clone: the change is not in the home's log, so it
/// waits, git's reason shown, until it is there or given up (round 29).
#[cfg(unix)]
#[test]
fn a_change_the_home_refuses_is_taken_back() {
    use std::os::unix::fs::PermissionsExt as _;
    let home = bare_home(&books("r20-refused", &[]));
    let a = clone_of(&home, "a", false);
    let hook = home.join("hooks/pre-receive");
    std::fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    let head = git_out(&a, &["rev-parse", "HEAD"]);
    let log = read(&a, "abo.log");
    let said = refused(&a, &["post", "--date", "2027-01-07", "--desc", "X", "Expenses:General 1", "Assets:Bank"], "is not in the books, as their home");
    assert!(said.contains("pre-receive hook declined"), "{said}");
    assert_eq!(git_out(&a, &["rev-parse", "HEAD"]), head);
    assert_eq!(read(&a, "abo.log"), log);
    assert!(git_out(&a, &["status", "--porcelain"]).trim().is_empty());
    // Given up, as it says: it holds nothing up, and is not said not made.
    assert!(named(&checked(&a), "abo give-up") == "abo give-up" && said.contains("`abo give-up`"), "{said}");
    std::fs::remove_file(&hook).unwrap();
    let said = ok(&a, &["give-up"]);
    assert!(said.contains("\"Book X\" was not in the books when they were last read") && !said.contains("not made"), "{said}");
    assert_eq!(ok(&a, &["give-up"]).trim(), "No change waits.");
    ok(&a, &["account", "add", "Expenses:Car"]);
    assert_eq!(log_len(&a), log.lines().count() + 1);
}

/// A branch from before the last change, a change made on it, and merged
/// back keeping the other side: the branch's change was out of the books,
/// unsaid. Books that are their own home are changed on their one branch
/// alone: the change on the other is refused, naming it (MODEL §8).
#[test]
fn a_change_on_another_branch_of_the_home_is_refused() {
    let dir = books("r20-ours", &[]);
    post(&dir, "One");
    post(&dir, "Two");
    git(&dir, &["checkout", "-q", "-b", "side", "HEAD~1"]);
    refused(&dir, &["restore"], "on their branch master alone; HEAD is on side");
    refused(&dir, &["post", "--date", "2027-01-05", "--desc", "On side", "Expenses:General 1", "Assets:Bank"], "on their branch master alone; HEAD is on side");
    git(&dir, &["checkout", "-q", "master"]);
    post(&dir, "After");
}

// ---- round 20: the inbox's exact rule ----

/// A bill paid when it came, and three entries typed of that day: the one
/// paid when it came, then the bill and its payment typed apart. The first
/// took the bill with its payment; the payment was said booked by that
/// payment again, one entry of abo's for two typed. Each entry of abo's
/// equals one typed at most: the two typed apart are offered the bill
/// again and its payment, and each, run, is said held by its own.
#[test]
fn one_payment_of_abos_is_held_for_one_typed_entry() {
    let dir = books("r20-twice", &["--vat", "none"]);
    ok(&dir, &["bill", "--date", "2027-02-01", "--desc", "Printer", "Expenses:General 120", "Assets:Bank"]);
    let typed = "2027-02-01 Printer\n    Expenses:General   120 EUR\n    Assets:Bank\n\n\
                 2027-02-01 Printer\n    Expenses:General   120 EUR\n    Liabilities:Payable:EUR\n\n\
                 2027-02-01 Pay Printer\n    Liabilities:Payable:EUR   120 EUR\n    Assets:Bank\n";
    std::fs::write(dir.join("journal/hand.journal"), typed).unwrap();
    let said = r19_inbox(&dir);
    assert!(said[0].contains("as entries 1 and 2:"), "{said:?}");
    assert!(said[1].contains("`abo bill ") && said[1].contains("--again"), "{said:?}");
    assert!(said[2].contains("`abo pay ") && said[2].ends_with("-- 3` books it; then take it out of the hand journal"), "{said:?}");
    r19_run(&dir, &said[1]);
    r19_run(&dir, &said[2]);
    let said = r19_inbox(&dir);
    assert!(said[0].contains("as entries 1 and 2:") && said[1].contains("as entry 3:") && said[2].contains("as entry 4:"), "{said:?}");
}

/// A bill in USD paid from the bank in EUR, typed with its cost: offered
/// the `abo pay` that books an exchange gain the entry does not hold. An
/// entry typed as `abo pay` books it, the gain written, is offered it;
/// one without the gain, none, `abo pay` only named.
#[test]
fn a_payment_at_a_cost_is_offered_only_as_it_books() {
    let dir = books("r20-cost", &["--vat", "none"]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["price", "add", "2027-01-01", "USD", "0.92", "EUR"]);
    ok(&dir, &["account", "add", "Income:ExchangeGains"]);
    ok(&dir, &["bill", "--date", "2027-01-05", "--desc", "Laptop", "Expenses:General 1200 USD", "Liabilities:Payable"]);
    let without = "2027-02-01 Pay Laptop\n    Liabilities:Payable:USD   1200 USD @@ 1100 EUR\n    Assets:Bank\n";
    std::fs::write(dir.join("journal/hand.journal"), without).unwrap();
    let said = r19_inbox(&dir);
    assert!(said[0].contains("no command of abo's books it as typed") && said[0].ends_with("; the nearest it has: `abo pay`") && suggested::suggested(&said[0]).is_empty(), "{said:?}");
    let with = "2027-02-01 Pay Laptop\n    Liabilities:Payable:USD   1200 USD @@ 1104 EUR\n    Assets:Bank   -1100 EUR\n    Income:ExchangeGains   -4 EUR\n";
    std::fs::write(dir.join("journal/hand.journal"), with).unwrap();
    let said = r19_inbox(&dir);
    assert!(said[0].contains("`abo pay ") && said[0].contains("--cost=1100 EUR") && said[0].contains("-- 1`"), "{said:?}");
    r19_run(&dir, &said[0]);
    let said = r19_inbox(&dir);
    assert!(said[0].contains("hold it already, as entry 2:"), "{said:?}");
    let gains = Command::new("hledger").args(["--no-conf", "-f", "journal/main.journal", "bal", "-N", "Income:ExchangeGains"]).current_dir(&dir).output().unwrap();
    assert!(String::from_utf8_lossy(&gains.stdout).contains("-4.00 EUR"), "{}", String::from_utf8_lossy(&gains.stdout));
}

/// Two open bills of 400, the later dated after the payment typed: the
/// first was tried alone, refused, and the payment said unbookable. Each
/// open debt is tried: the earlier bill's payment offered.
#[test]
fn a_typed_payment_tries_every_open_debt() {
    let dir = books("r20-debts", &["--vat", "none"]);
    ok(&dir, &["bill", "--date", "2027-03-01", "--desc", "Later", "Expenses:General 400", "Liabilities:Payable"]);
    ok(&dir, &["bill", "--again", "--date", "2027-01-01", "--desc", "Earlier", "Expenses:General 400", "Liabilities:Payable"]);
    // Another description first: no command books it as typed, `abo pay` named.
    let typed = "2027-02-01 Paid a 400 bill\n    Liabilities:Payable:EUR   400 EUR\n    Assets:Bank\n\n\
                 2027-02-01 Pay Earlier\n    Liabilities:Payable:EUR   400 EUR\n    Assets:Bank\n";
    std::fs::write(dir.join("journal/hand.journal"), typed).unwrap();
    let said = r19_inbox(&dir);
    assert!(said[0].contains("no command of abo's books it as typed") && said[0].ends_with("; the nearest it has: `abo pay`") && suggested::suggested(&said[0]).is_empty(), "{said:?}");
    assert!(said[1].contains("`abo pay ") && said[1].contains("-- 2`"), "{said:?}");
    r19_run(&dir, &said[1]);
    let said = r19_inbox(&dir);
    assert!(said[1].contains("hold it already, as entry 3:"), "{said:?}");
}

// ---- round 21: two setups ----

/// `abo init` makes books their own home, changed on master, taking no push.
#[test]
fn new_books_are_their_own_home_and_take_no_push() {
    let dir = books("r21-own", &[]);
    assert_eq!(git_out(&dir, &["config", "abo.home"]).trim(), "self");
    assert_eq!(git_out(&dir, &["config", "abo.branch"]).trim(), "master");
    assert_eq!(git_out(&dir, &["config", "receive.denyCurrentBranch"]).trim(), "refuse");
    // A clone pushes to them by hand: refused, on any branch.
    let c = clone_of(&dir, "c", false);
    let o = Command::new("git").args(["push", "-q", "origin", "HEAD:other"]).current_dir(&c).output().unwrap();
    assert!(!o.status.success() && err(&o).contains("take no push"), "{}", err(&o));
}

/// A clone of books with a working tree (a chain of clones, a home with a
/// working tree pushed to, a download link): every change refused, naming
/// the two mends, before anything is committed.
#[test]
fn a_clone_of_books_with_a_working_tree_is_refused() {
    let home = books("r21-worktree", &[]);
    let c = clone_of(&home, "c", false);
    let head = git_out(&c, &["rev-parse", "HEAD"]);
    let said = refused(&c, &["post", "--date", "2027-01-05", "--desc", "X", "Expenses:General 1", "Assets:Bank"], "has a working tree");
    assert!(said.contains("README") && !said.contains('`'), "{said}");
    assert_eq!(git_out(&c, &["rev-parse", "HEAD"]), head);
    assert!(checked(&c).contains("has a working tree"));
    // Made its own home, as named: it changes, alone.
    git(&c, &["config", "abo.home", "self"]);
    post(&c, "Mine");
    assert!(!read(&home, "abo.log").contains("Mine"));
}

/// A clone on another branch than the home's, or with HEAD detached: a
/// change there gave a number the home's branch had given, unsaid. The
/// home takes no other branch; the clone is told `git checkout master`.
#[test]
fn a_clone_off_the_homes_branch_is_refused() {
    let home = bare_home(&books("r21-branch", &[]));
    let a = clone_of(&home, "a", false);
    post(&a, "One");
    git(&a, &["checkout", "-q", "-b", "wip"]);
    let o = Command::new("git").args(["push", "-q", "-u", "origin", "wip"]).current_dir(&a).output().unwrap();
    assert!(!o.status.success() && err(&o).contains("holds the books on its branch master alone"), "{}", err(&o));
    refused(&a, &["post", "--date", "2027-01-05", "--desc", "On wip", "Expenses:General 1", "Assets:Bank"], "only on the branch that follows the home's");
    git(&a, &["checkout", "-q", "--detach", "master~1"]);
    refused(&a, &["post", "--date", "2027-01-05", "--desc", "Detached", "Expenses:General 1", "Assets:Bank"], "HEAD is detached");
    assert!(checked(&a).contains("HEAD is detached"));
    git(&a, &["checkout", "-q", "master"]);
    post(&a, "Two");
}

/// Books that are their own home push a backup where the person likes:
/// an earlier build set a push option on them that an ordinary remote
/// refuses. abo takes it out at the next change, and the push goes.
#[test]
fn books_that_are_their_own_home_push_a_backup() {
    let dir = books("r21-backup", &[]);
    let backup = dir.with_extension("backup.git");
    let _ = std::fs::remove_dir_all(&backup);
    git(dir.parent().unwrap(), &["init", "-q", "--bare", backup.to_str().unwrap()]);
    git(&dir, &["config", "--add", "push.pushOption", "abo-home=self"]);
    post(&dir, "One");
    let left = Command::new("git").args(["config", "--get-all", "push.pushOption"]).current_dir(&dir).output().unwrap();
    assert!(left.stdout.is_empty(), "{}", String::from_utf8_lossy(&left.stdout));
    let o = Command::new("git").args(["push", "-q"]).arg(&backup).arg("master").current_dir(&dir).output().unwrap();
    assert!(o.status.success(), "{}", err(&o));
}

/// A clone whose upstream was unset was taken for its own home: a reset
/// then gave an invoice number again. Losing an upstream makes no home;
/// made its own home as named, abo's last commit is recorded when read,
/// and a reset past it is caught.
#[test]
fn losing_an_upstream_makes_no_own_home() {
    let home = bare_home(&books("r21-unset", &["--vat", "none"]));
    let a = clone_of(&home, "a", false);
    invoice(&a, "2027-0001", "2027-01-10", "100");
    git(&a, &["branch", "--unset-upstream"]);
    let said = refused(&a, &["post", "--date", "2027-01-05", "--desc", "X", "Expenses:General 1", "Assets:Bank"], "follows no home");
    assert!(!said.contains("git config abo.home self"), "{said}");
    git(&a, &["config", "abo.home", "self"]);
    assert!(checked(&a).contains("No problems"));
    git(&a, &["reset", "-q", "--hard", "HEAD~1"]);
    assert!(checked(&a).contains("does not hold the last changes"));
    invoice(&a, "2027-0002", "2027-01-11", "50");
}

/// abo.toml and abo.log taken out and the commit made by hand: "no books
/// here", every mend named failing. The books are found by abo's last
/// commit, and restore writes both back.
#[test]
fn books_without_abo_toml_and_log_are_found_by_abos_last_commit() {
    let dir = books("r21-norecords", &[]);
    post(&dir, "One");
    git(&dir, &["rm", "-q", "abo.toml", "abo.log"]);
    git(&dir, &["commit", "-q", "-m", "cleanup"]);
    assert!(checked(&dir).contains("`abo restore`"));
    ok(&dir, &["restore"]);
    assert!(dir.join("abo.toml").is_file() && read(&dir, "abo.log").contains("--desc=One"));
    post(&dir, "Two");
}

/// An unborn branch (`git checkout --orphan`): `abo restore` was named and
/// failed on it. The checkout that mends it is named, and works.
#[test]
fn an_unborn_branch_names_the_checkout_that_mends_it() {
    let dir = books("r21-orphan", &[]);
    git(&dir, &["checkout", "-q", "--orphan", "fresh"]);
    assert!(checked(&dir).contains("on fresh, which holds no commit"));
    refused(&dir, &["restore"], "HEAD is on fresh, which holds no commit");
    git(&dir, &["checkout", "-q", "master"]);
    assert!(checked(&dir).contains("No problems"));
}

/// Ctrl-C between a clone's commit and its push left the commit unsent; the
/// next change named `git push`, which made the change never said made.
/// Ctrl-C is ignored until the push is done.
#[cfg(unix)]
#[test]
fn ctrl_c_between_commit_and_push_is_ignored() {
    use std::os::unix::fs::PermissionsExt as _;
    let home = bare_home(&books("r21-intpush", &[]));
    let a = clone_of(&home, "a", false);
    let hook = a.join(".git/hooks/post-commit");
    std::fs::write(&hook, "#!/bin/sh\nkill -INT $(ps -o ppid= -p $PPID)\nexit 0\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    post(&a, "Interrupted");
    std::fs::remove_file(&hook).unwrap();
    assert_eq!(git_out(&a, &["rev-parse", "HEAD"]), git_out(&home, &["rev-parse", "HEAD"]));
    assert!(checked(&a).contains("No problems"));
}

/// A clone's commit of its hand journal, set aside as the mend said: the
/// person's hand journal was gone. Commits of the hand journal alone are
/// put on the home's, `git pull --rebase`.
#[test]
fn commits_of_the_hand_journal_alone_are_put_on_the_homes() {
    let home = bare_home(&books("r21-aside", &[]));
    let (a, b) = (clone_of(&home, "a", false), clone_of(&home, "b", false));
    std::fs::write(a.join("journal/hand.journal"), "2027-02-05 Lunch\n    Expenses:General  40 EUR\n    Assets:Bank\n").unwrap();
    git(&a, &["add", "journal/hand.journal"]);
    git(&a, &["commit", "-q", "-m", "lunch"]);
    post(&b, "Bus");
    git(&a, &["fetch", "-q"]);
    let said = checked(&a);
    assert!(said.contains("does not follow the home's last commit") && !said.contains("`git"), "{said}");
    git(&a, &["pull", "-q", "--rebase", "origin", "master"]);
    git(&a, &["push", "-q", "origin", "HEAD:master"]);
    assert!(read(&a, "journal/hand.journal").contains("Lunch"));
    post(&a, "After");
    assert!(read(&b, "journal/hand.journal").is_empty());
    post(&b, "Later");
    assert!(read(&b, "journal/hand.journal").contains("Lunch"));
}

// ---- round 21: real use ----

/// Typed in this order: bill B, bill A dated before it, the payment of B.
/// abo worked them in hledger's order of dates: it offered `abo pay -- 2`,
/// counting on A being entry 1, and run in the file's order that paid A.
/// Worked in the file's order.
#[test]
fn the_inbox_is_worked_in_the_order_of_the_file() {
    let dir = books("r21-order", &["--vat", "none"]);
    let typed = "2027-02-02 Printer B\n    Expenses:General   100 EUR\n    Liabilities:Payable:EUR\n\n\
                 2027-02-01 Toner A\n    Expenses:General   200 EUR\n    Liabilities:Payable:EUR\n\n\
                 2027-02-03 Pay Printer B\n    Liabilities:Payable:EUR   100 EUR\n    Assets:Bank\n";
    std::fs::write(dir.join("journal/hand.journal"), typed).unwrap();
    let said = r19_inbox(&dir);
    assert!(said[0].contains("Printer B") && said[2].contains("`abo pay ") && said[2].contains("-- 1`"), "{said:?}");
    for s in &said {
        r19_run(&dir, s);
    }
    let said = r19_inbox(&dir);
    assert!(said.iter().all(|s| s.contains("hold it already")), "{said:?}");
    assert!(read(&dir, "journal/2027.journal").contains("Pay Printer B\n    ; id: 3\n    ; pays: 1\n"));
}

/// An include in the hand journal read abo's own entries as typed, and
/// offered for the typed one a command that booked it twice. The hand
/// journal is one file: the include said at its line, not taken.
#[test]
fn the_inbox_takes_no_include() {
    let dir = books("r21-include", &["--vat", "none"]);
    ok(&dir, &["post", "--date", "2027-01-03", "--desc", "Lunch", "Expenses:General 20", "Assets:Bank"]);
    std::fs::write(dir.join("journal/hand.journal"), "include main.journal\n\n2027-01-03 Lunch\n    Expenses:General   20\n    Assets:Bank\n").unwrap();
    let all: Vec<String> = json(&dir, &["check"]).as_array().unwrap().iter().filter_map(|s| s.as_str()).map(String::from).collect();
    assert!(!all.iter().any(|s| s.starts_with("journal/2027.journal")), "{all:?}");
    let said = r19_inbox(&dir);
    assert!(said[0].starts_with("journal/hand.journal:1: ") && said[0].contains("no include"), "{said:?}");
    assert!(said[1].contains("hold it already, as entry 1:"), "{said:?}");
}

/// A posting's date, `; date:`, was read as the entry's: the command
/// offered booked the bank on the entry's day. Said, as `=DATE` is, and
/// nothing offered.
#[test]
fn the_inbox_takes_no_posting_date() {
    let dir = books("r21-pdate", &["--vat", "none"]);
    std::fs::write(dir.join("journal/hand.journal"), "2027-02-01 Card purchase\n    Expenses:General   50\n    Assets:Bank   ; date:2027-02-04\n").unwrap();
    let said = r19_inbox(&dir);
    assert!(said[0].contains("date:2027-02-04") && suggested::suggested(&said[0]).is_empty(), "{said:?}");
}

/// An entry no command books said only that, not why: the rule the first
/// command refused breaks is said.
#[test]
fn the_inbox_says_the_rule_an_entry_breaks() {
    let dir = books("r21-rule", &["--vat", "none"]);
    close(&dir, "2027-01-31");
    let typed = "2027-02-04 Taxi\n    Expences:Travel   11\n    Assets:Bank\n\n\
                 2027-01-15 Late receipt\n    Expenses:General   15\n    Assets:Bank\n\n\
                 2027-02-08 Domain\n    Expenses:General   100 USD @@ 92 EUR\n    Assets:Bank\n";
    std::fs::write(dir.join("journal/hand.journal"), typed).unwrap();
    let said = r19_inbox(&dir);
    assert!(said[0].contains("no command of abo's books it as typed: Expences:Travel"), "{said:?}");
    assert!(said[1].contains("closed"), "{said:?}");
    assert!(said[2].contains("USD is not declared"), "{said:?}");
}

/// A periodic entry and an auto posting rule were dropped unsaid, as
/// hledger prints neither. Each said at its line as not taken.
#[test]
fn the_inbox_says_periodic_and_auto_entries_at_their_line() {
    let dir = books("r21-periodic", &["--vat", "none"]);
    let typed = "~ monthly\n    Expenses:General   10\n    Assets:Bank\n\n\
                 = Expenses:General\n    Assets:Bank   1\n    Equity:Opening   -1\n\n\
                 2027-02-01 Pens\n    Expenses:General   5\n    Assets:Bank\n";
    std::fs::write(dir.join("journal/hand.journal"), typed).unwrap();
    let said = r19_inbox(&dir);
    assert!(said[0].starts_with("journal/hand.journal:1: ") && said[0].contains("periodic"), "{said:?}");
    assert!(said[1].starts_with("journal/hand.journal:5: ") && said[1].contains("auto"), "{said:?}");
    assert!(said[2].starts_with("journal/hand.journal:9: ") && said[2].contains("books it"), "{said:?}");
}

/// An invoice booked with `abo book-invoice`, listed by its number, was
/// not found by it: `abo pay INV-7` said there is no entry INV-7.
#[test]
fn an_invoice_written_elsewhere_is_found_by_its_number() {
    let dir = books("r21-extnum", &["--vat", "none"]);
    ok(&dir, &["partner", "add", "acme", "--name", "Acme SA"]);
    ok(&dir, &["book-invoice", "--number", "INV-7", "--desc", "From Word", "--date", "2027-01-02", "--partner", "acme", "Assets:Receivable 500", "Income:Sales"]);
    ok(&dir, &["comment", "INV-7", "hello"]);
    ok(&dir, &["pay", "INV-7", "--amount", "100", "--date", "2027-02-01"]);
    ok(&dir, &["write-off", "INV-7", "--to", "Expenses:General", "--date", "2027-02-02"]);
}

/// `abo corporate mkdir` said the change before it, `Declared …`: the
/// store's log read before its own line.
#[test]
fn corporate_says_its_own_change() {
    let dir = books("r21-corp", &["--vat", "none"]);
    ok(&dir, &["account", "add", "Expenses:Office"]);
    let said = ok(&dir, &["corporate", "mkdir", "corporate/minutes"]);
    assert!(said.starts_with("Made the directory corporate/minutes."), "{said}");
}

// ---- round 22: what abo says ----

/// An indented line above the first entry of the hand journal: said at its
/// line, and every entry below it said nothing of, as no line at column 0
/// above it was found to blank from. Blanked from itself, the rest read.
#[test]
fn the_inbox_reads_on_past_an_indented_line_above_the_first_entry() {
    let dir = books("r22-indent", &["--vat", "none"]);
    let typed = "; February\n    (ask Anna)\n\n2027-02-01 Pens\n    Expenses:General   5\n    Assets:Bank\n\n2027-02-02 Paper\n    Expenses:General   7\n    Assets:Bank\n";
    std::fs::write(dir.join("journal/hand.journal"), typed).unwrap();
    let said = r19_inbox(&dir);
    assert!(said.len() == 3 && said[0].starts_with("journal/hand.journal:2: hledger cannot read it"), "{said:?}");
    assert!(said[1].starts_with("journal/hand.journal:4: ") && said[2].starts_with("journal/hand.journal:8: "), "{said:?}");
    // The first date line typed with a leading space: the rest read too.
    std::fs::write(dir.join("journal/hand.journal"), format!(" {}", &typed[typed.find("2027").unwrap()..])).unwrap();
    let said = r19_inbox(&dir);
    assert!(said.len() == 2 && said[0].starts_with("journal/hand.journal:1: ") && said[1].contains("Paper"), "{said:?}");
}

// ---- round 22: setups ----

fn sh(dir: &Path, cmd: &str) {
    let o = Command::new("sh").args(["-c", cmd]).current_dir(dir).output().unwrap();
    assert!(o.status.success(), "{cmd}: {}", err(&o));
}

/// The command a message names that starts with `start`.
fn named<'a>(said: &'a str, start: &str) -> &'a str {
    said.split('`').find(|s| s.starts_with(start)).unwrap_or_else(|| panic!("no `{start}` in: {said}"))
}

/// A clone of an ordinary bare backup: abo made the backup a home at its
/// first change. Only `abo receive --install` makes a home; the clone is
/// refused, first in `abo check`, with the mend.
#[test]
fn a_clone_of_an_ordinary_backup_is_refused() {
    let dir = books("r22-backup", &[]);
    let backup = clone_of(&dir, "backup", true);
    let c = clone_of(&backup, "c", false);
    let said = refused(&c, &["post", "--date", "2027-01-05", "--desc", "X", "Expenses:General 1", "Assets:Bank"], "is not a bare home of abo's");
    assert!(said.contains("README") && !said.contains('`'), "{said}");
    assert!(checked(&c).starts_with(said.trim_start_matches("Error: ").lines().next().unwrap()));
    assert!(git_out(&backup, &["for-each-ref"]).lines().all(|l| !l.contains("refs/abo/home")));
    ok(&backup, &["receive", "--install"]);
    post(&c, "Now");
}

/// A clone of a clone was told to make a bare home of its own, a second
/// home. It is told to follow the home of the clone it came from.
#[test]
fn a_clone_of_a_clone_is_told_to_follow_its_home() {
    let home = bare_home(&books("r22-cc", &[]));
    let a = clone_of(&home, "a", false);
    let c = clone_of(&a, "c", false);
    let said = refused(&c, &["post", "--date", "2027-01-05", "--desc", "X", "Expenses:General 1", "Assets:Bank"], "has a working tree, and its home is");
    assert!(said.contains(home.to_str().unwrap()) && !said.contains("`git"), "{said}");
    git(&c, &["remote", "set-url", "origin", home.to_str().unwrap()]);
    post(&c, "From C");
    assert!(git_out(&home, &["show", "master:abo.log"]).contains("From C"));
}

/// A clone was told `git config abo.home self` while it followed the home,
/// unreached: then it pushed there, and two numbers were one. It is told
/// to reach the home; and books that are their own home and follow a home
/// of abo's are refused, naming `git branch --unset-upstream`.
#[test]
fn a_clone_of_a_home_is_never_made_its_own_home() {
    let home = bare_home(&books("r22-own", &[]));
    let a = clone_of(&home, "a", false);
    let away = home.with_extension("away");
    std::fs::rename(&home, &away).unwrap();
    let said = refused(&a, &["post", "--date", "2027-01-05", "--desc", "X", "Expenses:General 1", "Assets:Bank"], "cannot be reached");
    assert!(!said.contains("abo.home"), "{said}");
    assert!(checked(&a).contains("cannot be reached"));
    std::fs::rename(&away, &home).unwrap();
    for (how, says) in [(&["checkout", "-q", "--detach"][..], "HEAD is detached"), (&["checkout", "-q", "-b", "wip"][..], "follows no home")] {
        git(&a, how);
        let said = refused(&a, &["post", "--date", "2027-01-05", "--desc", "X", "Expenses:General 1", "Assets:Bank"], says);
        assert!(!said.contains("abo.home"), "{said}");
        git(&a, &["checkout", "-q", "master"]);
    }
    git(&a, &["config", "abo.home", "self"]);
    let said = refused(&a, &["post", "--date", "2027-01-05", "--desc", "X", "Expenses:General 1", "Assets:Bank"], "two homes give one number twice");
    assert!(checked(&a).contains("a bare home of abo's: two homes"), "{said}");
    git(&a, &["config", "--unset", "abo.home"]);
    post(&a, "Clone again");
}

/// The set-aside mend wrote one person's hand journal whole over the
/// home's, a teammate's entry lost. Written back only where the home's is
/// as it was when the two parted; else both are named, to merge by hand.
#[test]
fn setting_commits_aside_loses_no_entry_of_the_homes_hand_journal() {
    for theirs in [false, true] {
        let home = bare_home(&books(&format!("r22-aside-{theirs}"), &[]));
        let (a, b) = (clone_of(&home, "a", false), clone_of(&home, "b", false));
        std::fs::write(a.join("journal/hand.journal"), "2027-02-05 Lunch\n    Expenses:General  40 EUR\n    Assets:Bank\n").unwrap();
        std::fs::write(a.join("abo.toml"), read(&a, "abo.toml") + "# mine\n").unwrap();
        git(&a, &["add", "journal/hand.journal"]);
        by_hand(&a, "lunch, and a note");
        if theirs {
            std::fs::write(b.join("journal/hand.journal"), "2027-02-06 Taxi\n    Expenses:General  20 EUR\n    Assets:Bank\n").unwrap();
            git(&b, &["add", "journal/hand.journal"]);
            by_hand(&b, "taxi");
            git(&b, &["push", "-q"]);
        }
        post(&b, "Bus");
        // What the commits hold is said; what to do with them is git's.
        let said = refused_out(&a);
        assert!(said.contains("lunch, and a note") && !said.contains("`git"), "{said}");
    }
}

// ---- round 23: every command whole or not at all ----

/// A `git` put before the real one, which kills at its `at`th call: abo and
/// itself (`abo`), or only itself, before it does its work or after.
#[cfg(unix)]
fn killing(at: &Path, n: usize, after: bool, all: bool) -> PathBuf {
    use std::os::unix::fs::PermissionsExt as _;
    let bin = at.with_extension("bin");
    let _ = std::fs::remove_dir_all(&bin);
    std::fs::create_dir_all(&bin).unwrap();
    let real = String::from_utf8(Command::new("sh").args(["-c", "command -v git"]).output().unwrap().stdout).unwrap();
    let (real, count, kill) = (real.trim(), bin.join("n"), if all { "kill -9 $PPID $$" } else { "kill -9 $$" });
    let (before, done) = if after { (String::new(), format!("[ $n = {n} ] && {{ '{real}' \"$@\"; {kill}; }}")) } else { (format!("[ $n = {n} ] && {kill}"), String::new()) };
    // Calls of abo's own alone: not those git, or a hook in the home, makes.
    // Each is a line in `n`, quoted, so that a message's lines are one.
    let text = format!("#!/bin/bash\n[ -n \"$ABO_KILLED\" ] && exec '{real}' \"$@\"\nexport ABO_KILLED=1\nprintf -v call '%q ' \"$@\"; echo \"$call\" >> '{c}'\nread n 2>/dev/null < '{c}.at' || n=0; n=$((n + 1)); echo $n > '{c}.at'\n{before}\n{done}\nexec '{real}' \"$@\"\n", c = count.display());
    std::fs::write(bin.join("git"), text).unwrap();
    std::fs::set_permissions(bin.join("git"), std::fs::Permissions::from_mode(0o755)).unwrap();
    bin
}

/// Whether a call of git, as `killing` writes one down, changes nothing.
/// One not known here is taken to change something.
fn only_reads(call: &str) -> bool {
    let mut w = call.split_whitespace();
    while let Some(x) = w.next() {
        match x {
            "-c" | "-C" => drop(w.next()),
            "config" => return w.any(|x| x == "--list" || x == "--get"),
            "cat-file" | "check-attr" | "for-each-ref" | "log" | "ls-files" | "ls-tree" | "merge-base" | "rev-list" | "rev-parse" | "show" => return true,
            _ if x.starts_with('-') => {}
            _ => return false,
        }
    }
    false
}

/// `run` once for each moment a command can be killed at: before each call
/// of git, with abo and git alone; and after it too, where the call changes
/// something, as one that only reads leaves the same before and after. `run`
/// is given the call's number, whether after, and whether abo too, and gives
/// back the calls made, until there is none of that number.
#[cfg(unix)]
fn at_every_git(mut run: impl FnMut(usize, bool, bool) -> Vec<String>) {
    for n in 1.. {
        let calls = run(n, false, true);
        let Some(call) = calls.get(n - 1) else { break };
        run(n, false, false);
        if !only_reads(call) {
            run(n, true, true);
            run(n, true, false);
        }
    }
}

/// The calls of git `killing` wrote down.
#[cfg(unix)]
fn calls(bin: &Path) -> Vec<String> {
    std::fs::read_to_string(bin.join("n")).unwrap().lines().map(String::from).collect()
}

/// `args` given in a copy of the books `of`, once for each call of git it
/// makes, killed there. Each time the next abo finds the change made or not
/// made, whole, nothing left over, and the books take another change.
#[cfg(unix)]
fn killed_at_every_git(name: &str, of: &Path, args: &[&str]) {
    let base = of.parent().unwrap().join(format!("{name}-kills"));
    let cp = |to: &Path| {
        let _ = std::fs::remove_dir_all(to);
        assert!(Command::new("cp").arg("-a").arg(of).arg(to).status().unwrap().success());
    };
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    // A clone's home is copied with it, beside it.
    let home = of.with_extension("git");
    let log = |d: &Path| read(d, "abo.log").lines().count();
    let was = log(of);
    at_every_git(|n, after, all| {
        let dir = base.join("books");
        cp(&dir);
        if home.exists() {
            let h = base.join("home.git");
            let _ = std::fs::remove_dir_all(&h);
            assert!(Command::new("cp").arg("-a").arg(&home).arg(&h).status().unwrap().success());
            git(&dir, &["remote", "set-url", "origin", h.to_str().unwrap()]);
        }
        let bin = killing(&dir, n, after, all);
        let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
        let o = Command::new(env!("CARGO_BIN_EXE_abo")).args(args).current_dir(&dir).env("ABO_TODAY", TODAY).env("PATH", path).output().unwrap();
        let calls = calls(&bin);
        let at = format!("{name}, {} git call {n}{}: {}", if after { "after" } else { "before" }, if all { "" } else { ", git alone" }, err(&o));
        // The next abo, reading and changing.
        let had = log(&dir);
        let mut c = abo(&dir, &["check"]);
        // A clone stopped once its home took the change is behind it:
        // said so, with the change, and the mend named brings it in.
        if home.exists() && err(&c).contains("the books hold 1 problem") && !String::from_utf8_lossy(&c.stdout).contains("is not in the books, as their home") {
            let said = String::from_utf8_lossy(&c.stdout).into_owned();
            assert!(said.contains("behind their home") && said.contains("is made"), "{at}\n{said}");
            assert_eq!(log(&dir), had, "{at}: check changed the books");
            ok(&dir, &["restore"]);
            c = abo(&dir, &["check"]);
        }
        // Killed once sent, before its answer: it waits, said so, and the
        // next change makes it first, below.
        let unsettled = home.exists() && String::from_utf8_lossy(&c.stdout).contains("is not in the books, as their home");
        if unsettled {
            assert!(err(&c).contains("the books hold 1 problem") && String::from_utf8_lossy(&c.stdout).contains("To mend them: as it says"), "{at}\n{}{}", String::from_utf8_lossy(&c.stdout), err(&c));
        } else {
            assert!(c.status.success(), "{at}\n--\n{}{}", String::from_utf8_lossy(&c.stdout), err(&c));
        }
        assert_eq!(git_out(&dir, &["status", "--porcelain", "--ignored=no"]), "", "{at}");
        let now = log(&dir);
        assert!(now == was || now == was + 1, "{at}: {was} lines, then {now}");
        if o.status.success() {
            assert_eq!(now, was + 1, "{at}: said made");
        } else if !all && !err(&o).contains("is made") && !err(&o).contains("waits") && !err(&o).contains("cannot be read now") {
            assert_eq!(now, was, "{at}: said not made");
        }
        for f in [".git/abo-changing", ".git/index.lock", ".git/HEAD.lock", ".git/abo-index", ".git/abo-index.lock", ".git/abo-staging", ".abo/aside"] {
            assert!(!dir.join(f).exists(), "{at}: {f} left");
        }
        ok(&dir, &["post", "--date", "2027-01-20", "--desc", "Next", "Expenses:General 1", "Assets:Bank"]);
        // The change that waits is made first: two lines more.
        let then = log(&dir);
        assert!(then == now + 1 && !unsettled || unsettled && then == was + 2, "{at}: {now} lines, then {then}");
        if unsettled {
            let c = abo(&dir, &["check"]);
            assert!(c.status.success(), "{at}: not settled by the next change\n{}{}", String::from_utf8_lossy(&c.stdout), err(&c));
        }
        if home.exists() {
            assert_eq!(git_out(&dir, &["rev-parse", "HEAD"]), git_out(&base.join("home.git"), &["rev-parse", "HEAD"]), "{at}");
        }
        if calls.len() < n {
            assert!(o.status.success(), "{at}");
        }
        calls
    });
    let _ = std::fs::remove_dir_all(&base);
}

/// The books these are tried on: a bill, a document filed, a partner, a
/// corporate document.
#[cfg(unix)]
fn to_kill(name: &str) -> PathBuf {
    let dir = books(name, &["--vat", "none"]);
    ok(&dir, &["partner", "add", "acme", "--name", "Acme", "--ni"]);
    ok(&dir, &["bill", "--date", "2027-01-03", "--desc", "Rent", "Expenses:General 10", "Liabilities:Payable"]);
    let doc = dir.with_extension("pdf");
    std::fs::write(&doc, "%PDF-1.4\n%a\n%%EOF\n").unwrap();
    ok(&dir, &["corporate", "add", doc.to_str().unwrap(), "corporate"]);
    dir
}

#[cfg(unix)]
macro_rules! killed {
    ($($name:ident: $args:expr;)*) => { $(
        #[test]
        fn $name() {
            let n = stringify!($name);
            let dir = to_kill(n);
            let doc = dir.with_extension("pdf");
            std::fs::write(&doc, "%PDF-1.4\n%b\n%%EOF\n").unwrap();
            let doc = doc.to_str().unwrap().to_string();
            let args: Vec<&str> = $args.iter().map(|a: &&str| if *a == "DOC" { doc.as_str() } else { *a }).collect();
            killed_at_every_git(n, &dir, &args);
        }
    )* };
}

#[cfg(unix)]
killed! {
    a_bill_with_its_scan_is_killed_whole: ["bill", "--date", "2027-01-05", "--desc", "Ink", "--scan", "DOC", "--issuer", "Shop", "Expenses:General 5", "Assets:Bank"];
    a_first_invoice_is_killed_whole: ["invoice", "--to", "Customer", "--date", "2027-01-11", "--item", "1|7|Work", "--vat-rate", "0", "--vat-reason", "Export"];
    a_partner_removed_is_killed_whole: ["partner", "remove", "acme"];
    a_corporate_document_moved_is_killed_whole: ["corporate", "mv", "corporate/test-ltd.pdf", "corporate/kept/x.pdf"];
}

/// An undo of a change that wrote files of every kind.
#[cfg(unix)]
#[test]
fn an_undo_is_killed_whole() {
    let dir = to_kill("r23-undo");
    killed_at_every_git("r23-undo", &dir, &["undo"]);
}

/// In a clone, a change is made once the home holds it.
#[cfg(unix)]
#[test]
fn a_change_in_a_clone_is_killed_whole() {
    let seed = to_kill("r23-seed");
    let h = bare_home(&seed);
    let c = clone_of(&h, "c", false);
    // The home moves on, so that the clone is brought forward too.
    let other = clone_of(&h, "other", false);
    post(&other, "A teammate's");
    git(&c, &["pull", "-q"]);
    killed_at_every_git("r23-clone", &c, &["post", "--date", "2027-01-05", "--desc", "Mine", "Expenses:General 1", "Assets:Bank"]);
}

/// `abo init` stopped half way left books no command opened or mended. The
/// books are there whole, or the directory is free for the next init.
#[cfg(unix)]
#[test]
fn init_is_killed_whole() {
    let base = std::env::temp_dir().join(format!("abo-r23-init-{}", std::process::id()));
    let args = ["init", "Acme", "--currency", "EUR", "--vat", "none", "--git-name", "t", "--git-email", "t@example.invalid"];
    at_every_git(|n, after, all| {
        let _ = std::fs::remove_dir_all(&base);
        let dir = base.join("b");
        std::fs::create_dir_all(&dir).unwrap();
        let bin = killing(&dir, n, after, all);
        let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
        let o = Command::new(env!("CARGO_BIN_EXE_abo")).args(args).current_dir(&dir).env("ABO_TODAY", TODAY).env("PATH", path).output().unwrap();
        let calls = calls(&bin);
        if !dir.join(".git").exists() {
            assert!(!o.status.success());
            ok(&dir, &args);
        }
        assert!(ok(&dir, &["check"]).contains("No problems"), "git call {n}: {}", err(&o));
        assert_eq!(git_out(&dir, &["status", "--porcelain"]), "", "git call {n}");
        assert!(std::fs::read_dir(&dir).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().starts_with(".abo-new")));
        post(&dir, "First");
        calls
    });
    let _ = std::fs::remove_dir_all(&base);
}

/// The home took a change and the line broke before it said so: abo said the
/// change was not made, and to run the command again, which booked it twice.
#[cfg(unix)]
#[test]
fn a_change_the_home_took_unheard_is_not_made_twice() {
    use std::os::unix::fs::PermissionsExt as _;
    let h = bare_home(&books("r23-unheard", &[]));
    let c = clone_of(&h, "c", false);
    // ssh that runs the command here; once `cut` is there, a push is taken
    // and its answer dropped, and the home is gone from then on.
    let ssh = h.with_extension("ssh");
    let cut = h.with_extension("cut");
    std::fs::write(&ssh, format!("#!/bin/bash\nc=\"${{@: -1}}\"; cut='{}'\n[ -e \"$cut\" ] && [ -e \"$cut.gone\" ] && exit 255\ncase \"$c\" in *receive-pack*) if [ -e \"$cut\" ]; then eval \"$c\" | head -c $(cat \"$cut\"); touch \"$cut.gone\"; exit 255; fi;; esac\neval \"$c\"\n", cut.display())).unwrap();
    std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o755)).unwrap();
    git(&c, &["remote", "set-url", "origin", &format!("ssh://x{}", h.display())]);
    git(&c, &["config", "core.sshCommand", ssh.to_str().unwrap()]);
    git(&c, &["config", "ssh.variant", "ssh"]);
    post(&c, "Heard");
    // As many bytes as the home sends before it answers: its refs.
    let refs = Command::new("sh").args(["-c", &format!("git-receive-pack --http-backend-info-refs '{}' | wc -c", h.display())]).output().unwrap();
    let refs: usize = String::from_utf8_lossy(&refs.stdout).trim().parse().unwrap();
    std::fs::write(&cut, refs.to_string()).unwrap();
    let args = ["post", "--date", "2027-02-01", "--desc", "Rent", "Expenses:General 1500", "Assets:Bank"];
    let said = refused(&c, &args, "cannot be read now, so abo does not know whether \"Book Rent\" is in the books");
    assert!(said.contains("Do not give it again") && !said.contains("un the command again"), "{said}");
    std::fs::remove_file(&cut).unwrap();
    let next = abo(&c, &["account", "add", "Expenses:Car"]);
    assert!(next.status.success() && err(&next).contains("\"Book Rent\", given before, is made"), "{}", err(&next));
    assert_eq!(read(&c, "abo.log").matches("--desc=Rent").count(), 1);
}

/// Closed through a day to come, the books took nothing of today's, and the
/// date does not move back: refused unless it is said to be meant.
#[test]
fn a_closing_date_after_today_is_refused_unless_meant() {
    let dir = books("r23-close", &["--vat", "none"]);
    refused(&dir, &["config", "set", "company.closed_through", "2999-12-31"], "after today");
    post(&dir, "Open");
    ok(&dir, &["config", "set", "company.closed_through", TODAY]);
    ok(&dir, &["config", "set", "--after-today", "company.closed_through", "2999-12-31"]);
    // Another key is not refused for it, and the log reads back.
    ok(&dir, &["config", "set", "invoice.terms_days", "14"]);
    assert!(read(&dir, "abo.log").contains("abo config set --after-today -- company.closed_through 2999-12-31"));
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// Several accounts moved, the second refused: the first was moved all the
/// same. All are, as one change one undo takes back, or none.
#[test]
fn several_accounts_are_moved_as_one_change() {
    let dir = books("r23-moves", &["--vat", "none"]);
    for a in ["Expenses:A", "Expenses:B"] {
        ok(&dir, &["account", "add", a]);
    }
    let was = read(&dir, "abo.log");
    refused(&dir, &["account", "move", "Expenses:A", "Expenses:X:A", "Expenses:B", "Assets:B"], "");
    refused(&dir, &["account", "move", "Expenses:A", "Expenses:X:A", "Expenses:B"], "in pairs");
    assert_eq!(read(&dir, "abo.log"), was);
    ok(&dir, &["account", "move", "Expenses:A", "Expenses:X:A", "Expenses:B", "Expenses:X:B"]);
    assert_eq!(read(&dir, "abo.log").lines().count(), was.lines().count() + 1);
    let all = ok(&dir, &["account"]);
    assert!(all.contains("Expenses:X:A") && all.contains("Expenses:X:B"), "{all}");
    ok(&dir, &["undo"]);
    assert!(!ok(&dir, &["account"]).contains("Expenses:X"));
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// A partner's name left blank took the first line of the address.
#[test]
fn a_partner_needs_a_name() {
    let dir = books("r23-noname", &["--vat", "none"]);
    refused(&dir, &["partner", "add", "acme", "--name", " ", "--address", "1 High Street", "--ni"], "name");
    ok(&dir, &["partner", "add", "acme", "--name", "Acme", "--ni"]);
    refused(&dir, &["partner", "edit", "acme", "--name", " ", "--address", "1 High Street"], "name");
    // A partner that is not there is what is wrong, not the name.
    refused(&dir, &["partner", "edit", "nobody", "--name", ""], "no partner nobody");
}

/// A bill reverted, booked again under its number, and its reversal then
/// reverted: the supplier's one bill stood twice (N8).
#[test]
fn a_bill_made_to_stand_again_is_held_to_its_number() {
    let dir = books("r23-twice", &["--vat", "none"]);
    let bill = ["bill", "--date", "2027-01-03", "--desc", "Rent", "--number", "R-1", "Expenses:General 10", "Liabilities:Payable"];
    ok(&dir, &bill);
    ok(&dir, &["revert", "1"]);
    ok(&dir, &bill);
    refused(&dir, &["revert", "2"], "numbers each bill once");
    ok(&dir, &["revert", "3"]);
    ok(&dir, &["revert", "2"]);
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// An invoice written elsewhere, reverted, its agreement amended from before
/// it, and made to stand again: it was then under another version. It keeps
/// the one it was booked under, and abo says so as it is amended.
#[test]
fn an_invoice_made_to_stand_again_keeps_its_version() {
    let dir = books("r23-version", &["--vat", "none"]);
    ok(&dir, &["partner", "add", "acme", "--name", "Acme", "--ni"]);
    ok(&dir, &["agreement", "add", "acme-work", "--partner", "acme", "--from", "2026-01-01", "--ni"]);
    ok(&dir, &["book-invoice", "--date", "2027-01-03", "--number", "X-1", "--desc", "Work", "--agreement", "acme-work", "--partner", "acme", "Assets:Receivable 10", "Income:Sales"]);
    ok(&dir, &["revert", "1"]);
    ok(&dir, &["revert", "2"]);
    ok(&dir, &["revert", "3"]);
    ok(&dir, &["agreement", "amend", "acme-work", "--from", "2026-06-01", "--ni"]);
    ok(&dir, &["revert", "4"]);
    let under = |dir: &Path| serde_json::from_str::<serde_json::Value>(&ok(dir, &["--json", "agreement", "show", "acme-work"])).unwrap()["invoices"][0]["version"].clone();
    assert_eq!(under(&dir), 1);
    let o = run(&dir, &["agreement", "amend", "acme-work", "--from", "2026-07-01", "--ni"]);
    let said = format!("{}{}", String::from_utf8_lossy(&o.stdout), err(&o));
    assert!(o.status.success() && said.contains("Version 3 of acme-work takes effect on 2026-07-01") && said.contains("X-1") && said.contains("under version 1"), "{said}");
    assert_eq!(under(&dir), 1);
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// Changes of a clone the home does not hold were offered as the commands
/// that made them: their ids and paths are others' by then, and an undo
/// among them took back a teammate's change.
#[test]
fn changes_to_make_again_are_said_by_what_they_did() {
    let h = bare_home(&books("r23-lost", &[]));
    let (mine, theirs) = (clone_of(&h, "mine", false), clone_of(&h, "theirs", false));
    git(&mine, &["branch", "--unset-upstream"]);
    git(&mine, &["config", "abo.home", "self"]);
    ok(&mine, &["bill", "--date", "2027-01-03", "--desc", "Rent", "Expenses:General 10", "Liabilities:Payable"]);
    ok(&mine, &["pay", "1", "--date", "2027-01-04", "--from", "Assets:Bank"]);
    post(&mine, "Mistaken");
    ok(&mine, &["undo"]);
    for k in ["abo.home", "abo.branch"] {
        git(&mine, &["config", "--unset", k]);
    }
    git(&mine, &["branch", "-u", "origin/master"]);
    post(&theirs, "Theirs");
    let said = checked(&mine);
    assert!(said.contains("Book the bill Rent") && said.contains("Pay "), "{said}");
    for not in ["abo bill", "abo pay", "abo undo", "Take back: Book Mistaken\n"] {
        assert!(!said.contains(not), "{not}: {said}");
    }
}

/// A bill in dollars paid in part and the rest written off: `abo check`
/// noted an exchange gain of a fraction of a cent that there is not, and
/// offered an `abo pay` from an income account, which N4 refuses. And a
/// credit above what is open was refused for its VAT, with a way out that
/// is refused too.
#[test]
fn what_a_write_off_leaves_is_no_exchange_gain() {
    let dir = books("r23-fraction", &[]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["price", "add", "2026-01-01", "USD", "0.92", "EUR"]);
    ok(&dir, &["account", "add", "Income:Other"]);
    ok(&dir, &["bill", "--date", "2026-02-06", "--desc", "Cloud", "Expenses:General 10.01 USD", "Liabilities:Payable -10.01 USD"]);
    refused(&dir, &["pay", "1", "--amount", "5", "--from", "Assets:Bank", "--date", "2026-02-13"], "Assets:Bank holds -5.00 USD");
    ok(&dir, &["post", "--date", "2026-02-12", "--desc", "Fund", "Assets:Bank=5.00 USD", "Income:Other"]);
    ok(&dir, &["pay", "1", "--amount", "5", "--from", "Assets:Bank", "--date", "2026-02-13"]);
    ok(&dir, &["write-off", "1", "--to", "Income:Other", "--date", "2026-03-03"]);
    let o = abo(&dir, &["check"]);
    let said = String::from_utf8_lossy(&o.stdout).into_owned() + &err(&o);
    assert!(said.contains("No problems") && !said.contains("exchange"), "{said}");
    ok(&dir, &["invoice", "--to", "Customer", "--date", "2026-02-01", "--currency", "USD", "--item", "1|100|Work"]);
    refused(&dir, &["write-off", "2026-0001", "--date", "2026-03-01", "--amount", "500", "--credit", "--to", "Income:Sales"], "I-P2");
}

/// `abo check` in a clone fetches, changes nothing, and fails where the
/// books and their home are not at one commit, or the home is gone.
#[test]
fn check_fetches_and_fails_where_the_home_is_elsewhere() {
    let h = bare_home(&books("r24-check", &[]));
    let (mine, theirs) = (clone_of(&h, "mine", false), clone_of(&h, "theirs", false));
    assert!(ok(&mine, &["check"]).contains("No problems"));
    post(&theirs, "Theirs");
    let head = git_out(&mine, &["rev-parse", "HEAD"]);
    let o = abo(&mine, &["check"]);
    let said = String::from_utf8_lossy(&o.stdout).into_owned();
    assert!(!o.status.success() && said.contains("behind their home") && said.contains("holds 1 commit they do not"), "{said}");
    assert_eq!(git_out(&mine, &["rev-parse", "HEAD"]), head);
    assert!(!read(&mine, "abo.log").contains("Theirs"));
    // As it says: the mend it names, or a change.
    git(&mine, &["pull", "-q", "--ff-only", "origin", "master"]);
    assert!(ok(&mine, &["check"]).contains("No problems"));
    post(&theirs, "Theirs too");
    post(&mine, "Mine");
    assert!(ok(&mine, &["check"]).contains("No problems"));
    std::fs::rename(&h, h.with_extension("gone")).unwrap();
    assert!(!abo(&mine, &["check"]).status.success());
    assert!(checked(&mine).contains("cannot be reached"));
}

/// A clone whose pushes its home may never hear, or hear late: while `lost`
/// is there, what a push sends is dropped once the home has said what it
/// holds. Returns the home, the clone and `lost`.
#[cfg(unix)]
fn over_a_bad_line(name: &str) -> (PathBuf, PathBuf, PathBuf) {
    use std::os::unix::fs::PermissionsExt as _;
    let h = bare_home(&books(name, &["--vat", "none"]));
    let c = clone_of(&h, "c", false);
    let (ssh, lost) = (h.with_extension("ssh"), h.with_extension("lost"));
    // Holding `once`, the file goes with the first push it drops.
    std::fs::write(&ssh, format!("#!/bin/bash\nc=\"${{@: -1}}\"; lost='{}'\ncase \"$c\" in *receive-pack*) if [ -e \"$lost\" ]; then [ \"$(cat \"$lost\")\" = once ] && rm \"$lost\"; git-receive-pack --http-backend-info-refs '{}'; timeout 1 cat > /dev/null; exit 255; fi;; esac\neval \"$c\"\n", lost.display(), h.display())).unwrap();
    std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o755)).unwrap();
    git(&c, &["remote", "set-url", "origin", &format!("ssh://x{}", h.display())]);
    git(&c, &["config", "core.sshCommand", ssh.to_str().unwrap()]);
    git(&c, &["config", "ssh.variant", "ssh"]);
    (h, c, lost)
}

#[cfg(unix)]
const RENT: [&str; 7] = ["post", "--date", "2027-02-01", "--desc", "Rent", "Expenses:General 1500", "Assets:Bank"];

#[cfg(unix)]
fn rents(home: &Path) -> usize {
    git_out(home, &["show", "HEAD:abo.log"]).matches("--desc=Rent").count()
}

/// A push lost on its way is sent again, the same commit, by the command
/// itself.
#[cfg(unix)]
#[test]
fn a_push_lost_is_sent_again() {
    let (h, c, lost) = over_a_bad_line("r24-again");
    std::fs::write(&lost, "once").unwrap();
    ok(&c, &RENT);
    assert_eq!(rents(&h), 1);
    assert!(ok(&c, &["check"]).contains("No problems"));
}

/// A push whose answer is not heard may yet land: the change waits, is said
/// neither made nor not made, and is made once (abo's swarm round 24).
#[test]
fn a_push_that_lands_late_is_made_once() {
    let (h, c, lost) = over_a_bad_line("r24-late");
    std::fs::write(&lost, "").unwrap();
    let said = refused(&c, &RENT, "waits");
    assert!(!said.contains("\"Book Rent\" is not made"), "{said}");
    let said = checked(&c);
    assert!(said.contains("waits") && said.contains("Book Rent"), "{said}");
    // Nor is another change made before it.
    refused(&c, &["account", "add", "Expenses:Car"], "waits");
    // The push lands now.
    git(&c, &["push", "-q", h.to_str().unwrap(), "refs/abo/sent:master"]);
    std::fs::remove_file(&lost).unwrap();
    let next = abo(&c, &["account", "add", "Expenses:Car"]);
    assert!(next.status.success() && err(&next).contains("\"Book Rent\", given before, is made"), "{}", err(&next));
    assert_eq!(rents(&h), 1);
    assert!(ok(&c, &["check"]).contains("No problems"));
    // Typed again, it is another.
    ok(&c, &RENT);
    assert_eq!(rents(&h), 2);
}

/// A change whose answer was not heard is made by the next command, on the
/// books as their home then holds them, or refused where it can no longer
/// be, and which is said (MODEL.md §5.6).
#[test]
fn what_became_of_a_change_not_heard_is_said() {
    let (h, c, lost) = over_a_bad_line("r24-fate");
    let other = clone_of(&h, "other", false);
    ok(&c, &["account", "add", "Expenses:Car"]);
    ok(&c, &["partner", "add", "acme", "--name", "Acme", "--address", "Old Road 1"]);
    let unheard = |args: &[&str]| {
        std::fs::write(&lost, "").unwrap();
        refused(&c, args, "waits");
        std::fs::remove_file(&lost).unwrap();
    };
    let next = |what: &str| {
        let o = abo(&c, &["post", "--desc", "Pens", "Expenses:General 1", "Assets:Bank"]);
        assert!(o.status.success() && err(&o).contains(what), "{what}: {}", err(&o));
        assert!(ok(&c, &["check"]).contains("No problems"));
    };
    // Where the home never moved; where it moved on without it.
    unheard(&RENT);
    next("\"Book Rent\", given before, is made: ");
    assert_eq!(rents(&h), 1);
    unheard(&RENT);
    post(&other, "One");
    let said = checked(&c);
    assert!(said.contains("\"Book Rent\"") && said.contains("waits"), "{said}");
    next("\"Book Rent\", given before, is made now");
    assert_eq!(rents(&h), 2);
    // Made, and pulled before anything said so.
    unheard(&RENT);
    git(&c, &["push", "-q", h.to_str().unwrap(), "refs/abo/sent:master"]);
    git(&c, &["pull", "-q", "--ff-only"]);
    let said = checked(&c);
    assert!(said.contains("\"Book Rent\"") && said.contains("is made") && said.contains("No problems"), "{said}");
    assert!(!checked(&c).contains("Book Rent"));
    assert_eq!(rents(&h), 3);
    // Under the number it has there, not the one it had (round 28, 9).
    unheard(&["invoice", "--to", "acme", "--item", "1|100|x", "--date", "2027-02-01"]);
    ok(&other, &["invoice", "--ni", "--to", "acme", "--item", "1|7|y", "--date", "2027-02-01"]);
    next("is made now, as \"");
    assert!(ok(&c, &["log"]).contains("2027-0002"));
    // What can no longer be, and what would replace another's: not made.
    unheard(&["account", "remove", "Expenses:Car"]);
    ok(&other, &["post", "--date", "2027-01-05", "--desc", "Taxi", "Expenses:Car 1", "Assets:Bank"]);
    next("given before, is not made: ");
    // A command, given on no books a person saw, is made on the home's
    // whatever another changed since: the later stands (MODEL.md §5.6).
    unheard(&["partner", "edit", "acme", "--address", "Mine 2"]);
    ok(&other, &["partner", "edit", "acme", "--address", "Theirs 3"]);
    next("\"Change the partner acme\", given before, is made now");
    assert!(ok(&c, &["partner", "list", "--json"]).contains("Mine 2"));
}

/// Whatever the change brings, its files come with it as it is made later:
/// an invoice with the number and the PDF it then has, a scan, a corporate
/// document.
#[test]
fn a_change_that_waits_is_made_with_its_files() {
    let (h, c, lost) = over_a_bad_line("waits-files");
    let other = clone_of(&h, "other", false);
    let scan = h.with_extension("pdf");
    std::fs::write(&scan, "%PDF-1.4\nscan\n%%EOF\n").unwrap();
    let scan = scan.to_str().unwrap();
    let invoice = ["invoice", "--to", "C", "--item", "1|10.00|x", "--date", "2027-01-05"];
    let scanned = format!("--scan={scan}");
    for args in [&invoice[..], &["bill", "--date", "2027-01-06", "--desc", "Chair", "--issuer", "Shop", &scanned, "Expenses:General 7", "Liabilities:Payable"], &["corporate", "add", scan, "corporate"], &["corporate", "mkdir", "corporate/minutes"]] {
        std::fs::write(&lost, "").unwrap();
        refused(&c, args, "waits");
        std::fs::remove_file(&lost).unwrap();
        // Another's, of the number the first would have had.
        ok(&other, &["invoice", "--to", "D", "--item", "1|20.00|y", "--date", "2027-01-05"]);
        let lines = read(&other, "abo.log").lines().count();
        let o = abo(&c, &["post", "--date", "2027-01-07", "--desc", "Pens", "Expenses:General 1", "Assets:Bank"]);
        assert!(o.status.success() && err(&o).contains("is made now"), "{args:?}: {}", err(&o));
        assert_eq!(read(&c, "abo.log").lines().count(), lines + 2, "{args:?}");
        assert!(ok(&c, &["check"]).contains("No problems"), "{args:?}");
    }
    assert!(c.join(format!("corporate/{}", Path::new(scan).file_name().unwrap().to_str().unwrap())).is_file());
    assert_eq!(git_out(&c, &["rev-parse", "HEAD"]), git_out(&h, &["rev-parse", "HEAD"]));
}

/// What keeps git from the home, a hook here or a line that never opens, is
/// no word of the home's log: the change waits, and is made once that ends.
#[cfg(unix)]
#[test]
fn a_change_kept_from_the_home_waits() {
    use std::os::unix::fs::PermissionsExt as _;
    let (h, c, _) = over_a_bad_line("r24-never");
    let hook = c.join(".git/hooks/pre-push");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(&hook, "#!/bin/sh\necho not today >&2\nexit 1\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(refused(&c, &RENT, "waits").contains("not today"));
    std::fs::remove_file(&hook).unwrap();
    git(&c, &["config", "remote.origin.pushurl", "/nowhere/books.git"]);
    refused(&c, &["account", "add", "Expenses:Car"], "\"Book Rent\" is not in the books, as their home");
    git(&c, &["config", "--unset", "remote.origin.pushurl"]);
    ok(&c, &["account", "add", "Expenses:Car"]);
    assert!(ok(&c, &["check"]).contains("No problems"));
    assert_eq!(rents(&h), 1);
}

/// The home's branch renamed: the checkout offered named a branch the clone
/// did not have.
#[test]
fn a_homes_branch_renamed_is_followed_as_said() {
    let h = bare_home(&books("r24-branch", &["--vat", "none"]));
    let c = clone_of(&h, "c", false);
    git(&h, &["branch", "-m", "master", "books"]);
    let said = checked(&c);
    assert!(said.contains("on its branch books alone") && !said.contains("`git"), "{said}");
    git(&c, &["fetch", "-q", "origin"]);
    git(&c, &["checkout", "-q", "--track", "origin/books"]);
    post(&c, "On books");
    assert!(ok(&c, &["check"]).contains("No problems"));
}

/// A hook abo could not write was said nothing of, and the repository made
/// a home all the same, which then took a forced push.
#[cfg(unix)]
#[test]
fn a_home_is_made_whole_or_not() {
    let b = books("r24-install", &[]);
    for how in ["a file", "another's"] {
        let h = clone_of(&b, "git", true);
        let hooks = h.join("hooks");
        std::fs::remove_dir_all(&hooks).unwrap();
        match how {
            "a file" => std::fs::write(&hooks, "").unwrap(),
            _ => {
                std::fs::create_dir(&hooks).unwrap();
                std::fs::write(hooks.join("pre-receive"), "#!/bin/sh\n").unwrap();
            }
        }
        refused(&h, &["receive", "--install"], "not made a home");
        assert!(!Command::new("git").args(["rev-parse", "-q", "--verify", "refs/abo/home"]).current_dir(&h).output().unwrap().status.success(), "{how}");
        if how == "a file" {
            std::fs::remove_file(&hooks).unwrap();
            ok(&h, &["receive", "--install"]);
            assert!(read(&h, "hooks/pre-receive").contains("receive"));
        }
    }
}

/// An amount at a price has as many places as both have: a bill was booked
/// at no cost for it, unsaid, so that a price added later changed what it
/// was worth; a move of its account was refused; and the posting offered
/// beside a cost given by `@` was refused itself.
#[test]
fn what_abo_works_out_of_a_price_fits_a_figure() {
    let dir = books("r24-places", &["--vat", "none"]);
    for a in ["Expenses:ExchangeLosses", "Expenses:Other", "Assets:Wallet"] {
        ok(&dir, &["account", "add", a]);
    }
    ok(&dir, &["commodity", "add", "BTC", "8"]);
    ok(&dir, &["price", "add", "2026-03-01", "BTC", "80000.12", "EUR"]);
    ok(&dir, &["bill", "--date", "2026-03-10", "--desc", "Chips", "Expenses:General 0.12345678 BTC", "Expenses:Other 0.00000001 BTC", "Liabilities:Payable"]);
    let worth = || ok(&dir, &["pl", "-p", "2026-03"]);
    let was = worth();
    assert!(was.contains("9876.56") || was.contains("9 876.56"), "{was}");
    ok(&dir, &["price", "add", "2026-03-05", "BTC", "60000", "EUR"]);
    assert_eq!(worth(), was);
    assert!(read(&dir, "journal/2026.journal").contains("@@"));
    // A move of what is in it at no cost, and at one.
    ok(&dir, &["post", "--date", "2026-03-11", "--desc", "Fund", "Assets:Wallet 0.00123457 BTC @@ 98.77 EUR", "Assets:Bank"]);
    ok(&dir, &["post", "--date", "2026-03-11", "--desc", "Swap", "Expenses:General 0.00123457 BTC", "Assets:Wallet"]);
    ok(&dir, &["account", "move", "--date", "2026-03-12", "Expenses:General", "Expenses:Parts"]);
    // What is offered is taken: `typed`, in `refused`, runs it.
    let said = refused(&dir, &["post", "--date", "2026-03-13", "--desc", "Buy", "Assets:Wallet 0.12345678 BTC @ 80000.12 EUR", "Assets:Bank"], "@@ 9876.56 EUR");
    assert!(said.contains("Try:") && said.contains("abo post"), "{said}");
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// With the payable moved and none set, the name moved away was offered.
#[test]
fn the_payable_offered_is_the_one_it_was_moved_to() {
    let dir = books("r24-payable", &["--vat", "none"]);
    ok(&dir, &["bill", "--desc", "A", "Expenses:General 5", "Liabilities:Payable"]);
    ok(&dir, &["pay", "1"]);
    ok(&dir, &["account", "move", "Liabilities:Payable", "Liabilities:Creditors"]);
    ok(&dir, &["config", "unset", "bill.payable"]);
    refused(&dir, &["bill", "--desc", "B", "Expenses:General 8", "Assets:Bank"], "`abo config set bill.payable Liabilities:Creditors`");
}

/// A period from year 1 was asked of hledger by day, two thousand years.
#[test]
fn a_period_from_the_first_year_is_read_at_once() {
    let dir = books("r24-year1", &[]);
    post(&dir, "Pens");
    let t = std::time::Instant::now();
    for p in ["0001-05-01..2027-12-31", "0001-01-01..2027-12-31", "0001..2027"] {
        assert!(ok(&dir, &["pl", "-p", p]).contains("Profit"), "{p}");
    }
    assert!(t.elapsed().as_secs() < 30, "{:?}", t.elapsed());
}

// ---- round 25 ----

/// A clone whose push the home never gets, and a teammate's; `f` is given
/// whether the line is down.
#[cfg(unix)]
fn dropping(name: &str) -> (PathBuf, PathBuf, PathBuf) {
    use std::os::unix::fs::PermissionsExt as _;
    let seed = books(name, &["--vat", "none"]);
    let h = bare_home(&seed);
    let (a, b) = (clone_of(&h, "a", false), clone_of(&h, "b", false));
    let (ssh, down) = (h.with_extension("ssh"), h.with_extension("down"));
    let _ = std::fs::remove_file(&down);
    std::fs::write(&ssh, format!("#!/bin/bash\nc=\"${{@: -1}}\"\ncase \"$c\" in *receive-pack*) [ -e '{}' ] && {{ eval \"$c\" < /dev/null; exit 255; }};; esac\neval \"$c\"\n", down.display())).unwrap();
    std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o755)).unwrap();
    git(&a, &["remote", "set-url", "origin", &format!("ssh://x{}", h.display())]);
    git(&a, &["config", "core.sshCommand", ssh.to_str().unwrap()]);
    git(&a, &["config", "ssh.variant", "ssh"]);
    (a, b, down)
}

/// An undo not made, as the home moved on: abo said to give it again, and
/// that took a teammate's bill back. The last change is named, by the next
/// change and by `abo check`.
#[cfg(unix)]
#[test]
fn an_undo_not_made_names_what_is_now_the_last_change() {
    for check in [false, true] {
        let (a, b, down) = dropping(&format!("r25-undo-{check}"));
        post(&a, "Wrong");
        std::fs::write(&down, "").unwrap();
        refused(&a, &["undo"], "waits");
        std::fs::remove_file(&down).unwrap();
        post(&b, "Theirs");
        if check {
            assert!(checked(&a).contains("waits"));
        }
        let next = abo(&a, &["account", "add", "Expenses:Car"]);
        let said = err(&next);
        assert!(next.status.success() && said.contains("\"Take back: Book Wrong\", given before, is not made") && said.contains("is now \"Book Theirs\""), "{said}");
        assert!(read(&a, "journal/2027.journal").contains("Theirs"));
    }
}

/// A change is made beside another's that the clone has not seen; and a
/// command is read on the home's last commit, fetched first, so what it
/// takes out is what the home holds (MODEL.md §5.6).
#[test]
fn a_change_is_made_beside_anothers_and_replaces_none_unseen() {
    let seed = books("r25-unseen", &["--vat", "none"]);
    ok(&seed, &["bill", "--date", "2027-01-03", "--desc", "Rent", "Expenses:General 400", "Liabilities:Payable"]);
    ok(&seed, &["corporate", "mkdir", "corporate/old"]);
    let h = bare_home(&seed);
    let (a, b) = (clone_of(&h, "a", false), clone_of(&h, "b", false));
    for args in [&["write-off", "1", "--to", "Expenses:General"][..], &["corporate", "mv", "corporate/old", "corporate/new"], &["account", "add", "Expenses:Car"]] {
        post(&b, "Theirs");
        let lines = read(&b, "abo.log").lines().count();
        ok(&a, args);
        assert_eq!(read(&a, "abo.log").lines().count(), lines + 1, "{args:?}");
    }
    ok(&a, &["record", "--account", "Assets:Cash", "--date", "2027-01-31", "--balance", "0"]);
    let note = seed.with_extension("txt");
    std::fs::write(&note, "x").unwrap();
    // Read on the home's last commit: the statement taken out is the
    // other's, the latest there.
    let two = clone_of(&h, "two", false);
    ok(&b, &["record", "--account", "Assets:Cash", "--date", "2027-02-28", "--balance", "0"]);
    ok(&two, &["unrecord", "--account", "Assets:Cash"]);
    assert!(git_out(&h, &["log", "-1", "--format=%s"]).contains("2027-02-28"), "{}", git_out(&h, &["log", "-1", "--format=%s"]));
}

/// Two copies under one name made one change in one second: one commit, which
/// git pushed once, and both were told that theirs was booked.
#[test]
fn one_commit_from_two_copies_is_one_change_and_said_so() {
    let h = bare_home(&books("r25-twins", &["--vat", "none"]));
    let (a, b) = (clone_of(&h, "a", false), clone_of(&h, "b", false));
    // The second starts before the first's push ends: the home is as it was
    // when the second reads it, and holds the first's commit as it sends.
    let args = ["post", "--date", "2027-01-05", "--desc", "Twin", "Expenses:General 1", "Assets:Bank"];
    let mut said_made = 0;
    for _ in 0..3 {
        let run = |d: &Path| Command::new(env!("CARGO_BIN_EXE_abo")).args(args).current_dir(d).env("ABO_TODAY", TODAY).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().unwrap();
        let (x, y) = (run(&a), run(&b));
        for o in [x.wait_with_output().unwrap(), y.wait_with_output().unwrap()] {
            said_made += usize::from(o.status.success());
        }
    }
    let c = clone_of(&h, "c", false);
    assert_eq!(read(&c, "abo.log").matches("--desc=Twin").count(), said_made);
}

/// A commodity not declared takes no price, and none was to be offered.
#[test]
fn no_price_is_offered_for_a_commodity_not_declared() {
    let dir = books("r25-usd", &["--vat", "none"]);
    for c in ["usd", "GBP"] {
        let said = refused(&dir, &["post", "--date", "2027-01-05", "--desc", "Pens", &format!("Expenses:General 12 {c}"), "Assets:Bank"], "I-A1");
        assert!(!said.contains("price add"), "{said}");
    }
}

/// An entry in another commodity, reverted once its price had changed, left
/// the difference on the balance sheet, which did not come out nil. With no
/// price by its day too, where it is at what was given for it.
#[test]
fn an_entry_reverted_at_another_price_leaves_nothing() {
    for priced in [true, false] {
        let dir = books(&format!("r25-price-{priced}"), &["--vat", "none"]);
        ok(&dir, &["commodity", "add", "USD", "2"]);
        ok(&dir, &["post", "--date", "2027-01-02", "--desc", "Bought", "Assets:Cash 100 USD @@ 80 EUR", "Assets:Bank"]);
        if priced {
            ok(&dir, &["price", "add", "2027-01-01", "USD", "0.90"]);
        }
        let spent = abo(&dir, &["post", "--date", "2027-01-03", "--desc", "Spent", "Expenses:General 50 USD", "Assets:Cash"]);
        if !spent.status.success() {
            assert!(!priced && err(&spent).contains("N14"), "{}", err(&spent));
            continue;
        }
        ok(&dir, &["price", "add", "2027-01-08", "USD", "1.00"]);
        for (entry, day) in [("2", "2027-01-09"), ("3", "2027-01-10"), ("4", "2027-01-11")] {
            ok(&dir, &["revert", entry, "--date", day]);
            let bs = ok(&dir, &["bs", "2027-01-15"]);
            let diff = bs.lines().find(|l| l.contains("should be nil")).unwrap();
            assert!(diff.trim_end().ends_with(" 0.00 EUR"), "{bs}");
        }
        let pl = ok(&dir, &["pl", "-p", "2027"]);
        assert!(!pl.contains("5.00") && !pl.contains("50.00"), "{pl}");
    }
}

/// A paid invoice reverted: `abo credit` was offered, and refused while the
/// payment stands.
#[test]
fn a_paid_invoice_reverted_offers_no_credit_yet() {
    let dir = books("r25-paid", &["--vat", "none"]);
    ok(&dir, &["invoice", "--ni", "--to", "X", "--date", "2027-01-03", "--item", "1|100|x"]);
    let said = refused(&dir, &["revert", "1", "--date", "2027-01-05"], "`abo credit ");
    assert!(said.contains("I-R1"), "{said}");
    ok(&dir, &["pay", "1", "--date", "2027-01-04", "--amount", "40"]);
    let said = refused(&dir, &["revert", "1", "--date", "2027-01-05"], "revert the payment first");
    assert!(!said.contains("`abo credit "), "{said}");
}

/// One call of git that failed as HEAD was brought forward was taken for
/// "the last commit does not hold this file", and the file was deleted.
/// Each call of git is failed, one at a time: no file the last commit holds
/// is gone, once the next abo has ended what was begun.
#[cfg(unix)]
#[test]
fn git_failing_takes_no_file_out() {
    use std::os::unix::fs::PermissionsExt as _;
    let failing = |dir: &Path, n: usize| {
        let bin = dir.with_extension("bin");
        let _ = std::fs::remove_dir_all(&bin);
        std::fs::create_dir_all(&bin).unwrap();
        let text = format!("#!/bin/bash\n[ -n \"$IN\" ] && PATH=\"${{PATH#*:}}\" exec git \"$@\"\nexport IN=1\nread n 2>/dev/null < '{c}' || n=0; n=$((n + 1)); echo $n > '{c}'; [ $n = {n} ] && {{ echo 'fatal: unable to create thread' >&2; exit 128; }}\nPATH=\"${{PATH#*:}}\" exec git \"$@\"\n", c = bin.join("n").display());
        std::fs::write(bin.join("git"), text).unwrap();
        std::fs::set_permissions(bin.join("git"), std::fs::Permissions::from_mode(0o755)).unwrap();
        bin
    };
    let cp = |from: &Path, to: &Path| {
        let _ = std::fs::remove_dir_all(to);
        assert!(Command::new("cp").arg("-a").arg(from).arg(to).status().unwrap().success());
    };
    // A clone behind its home.
    let h = bare_home(&books("r25-fail", &["--vat", "none"]));
    let (a, b) = (clone_of(&h, "a", false), clone_of(&h, "b", false));
    for d in ["One", "Two"] {
        post(&b, d);
    }
    let args = ["account", "add", "Expenses:New"];
    for n in 1.. {
        let dir = a.with_extension("try");
        cp(&a, &dir);
        // Its home is copied with it: each try its own.
        let home = a.with_extension("tryhome");
        cp(&h, &home);
        git(&dir, &["remote", "set-url", "origin", home.to_str().unwrap()]);
        let bin = failing(&dir, n);
        let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
        let o = Command::new(env!("CARGO_BIN_EXE_abo")).args(args).current_dir(&dir).env("ABO_TODAY", TODAY).env("PATH", path).output().unwrap();
        let calls: usize = read(&bin, "n").trim().parse().unwrap();
        // The next abo ends it.
        abo(&dir, &["check"]);
        let gone = git_out(&dir, &["ls-files", "--deleted"]);
        assert_eq!(gone, "", "{args:?}, git call {n} failed: {}{}", String::from_utf8_lossy(&o.stdout), err(&o));
        if calls < n {
            assert!(o.status.success(), "{args:?}: {}", err(&o));
            break;
        }
    }
}

/// abo killed once the home took its change: the next said "it is taken
/// back", and the change was given again.
#[cfg(unix)]
#[test]
fn a_change_the_home_took_is_not_said_taken_back() {
    use std::os::unix::fs::PermissionsExt as _;
    let h = bare_home(&books("r25-sent", &["--vat", "none"]));
    let a = clone_of(&h, "a", false);
    let bin = h.with_extension("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("git"), "#!/bin/bash\nPATH=\"${PATH#*:}\"\ncase \" $* \" in *\" push \"*) git \"$@\"; kill -9 $PPID; exit;; esac\nexec git \"$@\"\n").unwrap();
    std::fs::set_permissions(bin.join("git"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    let args = ["post", "--date", "2027-01-05", "--desc", "Mine", "Expenses:General 1", "Assets:Bank"];
    assert!(!Command::new(env!("CARGO_BIN_EXE_abo")).args(args).current_dir(&a).env("ABO_TODAY", TODAY).env("PATH", path).output().unwrap().status.success());
    let next = abo(&a, &["entries"]);
    assert!(next.status.success() && !err(&next).contains("taken back"), "{}", err(&next));
    // The next change says it is made. Typed again, it is another (§5.6).
    let next = abo(&a, &args);
    assert!(next.status.success() && err(&next).contains("\"Book Mine\", given before, is made"), "{}", err(&next));
    assert_eq!(read(&a, "abo.log").matches("--desc=Mine").count(), 2);
}

/// A price of a commodity in a third was used by the balance sheet and by no
/// entry: a bill in it was refused for want of a price.
#[test]
fn an_entry_is_priced_through_a_third_commodity_as_a_report_is() {
    let dir = books("r25-chain", &["--vat", "none"]);
    for (c, p) in [("BTC", "8"), ("USD", "2")] {
        ok(&dir, &["commodity", "add", c, p]);
    }
    ok(&dir, &["price", "add", "2027-01-02", "BTC", "60000", "USD"]);
    // With no price of the dollar, it is the one asked for, as the day's
    // price of BTC is there.
    let bill = |d: &str| vec!["bill", "--date", "2027-01-02", "--desc", d, "Expenses:General 0.01 BTC", "Liabilities:Payable"].into_iter().map(String::from).collect::<Vec<_>>();
    let run = |a: &[String]| abo(&dir, &a.iter().map(String::as_str).collect::<Vec<_>>());
    let said = run(&bill("Host"));
    assert!(err(&said).contains("the price of USD on 2027-01-02, or before: `abo price add --help`"), "{}", err(&said));
    ok(&dir, &["price", "add", "2027-01-02", "USD", "0.90"]);
    assert!(run(&bill("Host")).status.success());
    ok(&dir, &["invoice", "--ni", "--to", "X", "--date", "2027-01-03", "--currency", "BTC", "--item", "1|0.02|x"]);
    let pl = ok(&dir, &["pl", "-p", "2027"]);
    assert!(pl.contains("540.00 EUR") && pl.contains("080.00 EUR"), "{pl}");
    let bs = ok(&dir, &["bs", "2027-01-05"]);
    assert!(bs.lines().find(|l| l.contains("should be nil")).unwrap().trim_end().ends_with(" 0.00 EUR"), "{bs}");
    // Each keeps what it was worth when booked, whatever comes of the price.
    ok(&dir, &["account", "add", "Liabilities:Loan"]);
    ok(&dir, &["post", "--date", "2027-01-04", "--desc", "Fee", "Expenses:General 0.01 BTC", "Liabilities:Loan"]);
    let pl = ok(&dir, &["pl", "-p", "2027"]);
    ok(&dir, &["price", "remove", "2027-01-02", "USD"]);
    assert_eq!(ok(&dir, &["pl", "-p", "2027"]), pl);
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// What is held gained 5000 on BTC and lost 1000 on USD: said as 4000 alone.
/// Each commodity's part is under the sum; and where they come to nought,
/// the line and its parts are there all the same.
#[test]
fn what_is_not_realised_is_said_by_commodity() {
    let dir = books("not-realised-by-commodity", &["--vat", "none"]);
    for (c, places) in [("BTC", "8"), ("USD", "2")] {
        ok(&dir, &["commodity", "add", c, places]);
        ok(&dir, &["account", "add", &format!("Assets:Bank:{c}")]);
    }
    ok(&dir, &["post", "--date", "2026-01-02", "--desc", "Capital", "Assets:Bank 100000 EUR", "Equity:Opening"]);
    ok(&dir, &["post", "--date", "2026-01-03", "--desc", "Buy BTC", "Assets:Bank:BTC 0.1 BTC @@ 5000 EUR", "Assets:Bank"]);
    ok(&dir, &["post", "--date", "2026-01-03", "--desc", "Buy USD", "Assets:Bank:USD 10000 USD @@ 9000 EUR", "Assets:Bank"]);
    ok(&dir, &["price", "add", "2026-06-01", "BTC", "100000 EUR"]);
    ok(&dir, &["price", "add", "2026-06-01", "USD", "0.80 EUR"]);
    ok(&dir, &["price", "add", "2026-07-01", "USD", "0.40 EUR"]);
    let read = |day: &str| {
        let bs = ok(&dir, &["bs", day]);
        assert!(bs.contains("Difference (should be nil)                                0.00 EUR"), "{bs}");
        let lines: Vec<String> = bs.lines().skip_while(|l| !l.contains("not realised")).take(3).map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).collect();
        lines.join("; ")
    };
    assert_eq!(read("2026-06-30"), "Exchange differences not realised 4 000.00 EUR; BTC 5 000.00 EUR; USD -1 000.00 EUR");
    assert_eq!(read("2026-07-31"), "Exchange differences not realised 0.00 EUR; BTC 5 000.00 EUR; USD -5 000.00 EUR");
    // On the PDF too; and its total beside the word, not on a row of its own.
    if Command::new("typst").arg("--version").output().is_err() || Command::new("pdftotext").arg("-v").output().is_err() {
        return;
    }
    let pdf = dir.join("../bs.pdf");
    ok(&dir, &["bs", "2026-06-30", "--pdf", pdf.to_str().unwrap()]);
    let o = Command::new("pdftotext").args(["-layout", pdf.to_str().unwrap(), "-"]).output().unwrap();
    let text = String::from_utf8_lossy(&o.stdout).lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join("; ");
    assert!(text.contains("not realised 4 000.00 EUR; BTC 5 000.00 EUR; USD -1 000.00 EUR; Total 104 000.00 EUR"), "{text}");
}

// ---- round 26 ----

/// What an invoice says is carried to one like it, where a default has
/// changed or differs by customer: its income account, moved since, was
/// refused (N15), and VAT charged a customer abroad became none.
#[test]
fn an_invoice_like_another_takes_the_moved_account_and_the_rate_charged() {
    if Command::new("typst").arg("--version").output().is_err() {
        return;
    }
    let dir = books("like-moved-abroad", &["--vat", "effective", "--sales-rate", "10", "--tax-id", "NL123456789B01"]);
    ok(&dir, &["account", "add", "Income:Work"]);
    ok(&dir, &["account", "add", "Income:Services"]);
    let v = json(&dir, &["invoice", "--to", "C", "--customer-tax-id", "DE123456789", "--vat-rate", "10", "--income", "Income:Work", "--due-days", "7", "--date", "2026-01-05", "--item", "1|100|Work"]);
    ok(&dir, &["account", "move", "Income:Work", "Income:Services"]);
    let like = json(&dir, &["invoice", "--like", v["number"].as_str().unwrap(), "--date", "2026-01-06"]);
    let n = like["number"].as_str().unwrap();
    let rows = ok(&dir, &["invoices"]);
    let row = rows.lines().find(|l| l.contains(n)).unwrap_or_else(|| panic!("{rows}"));
    assert!(row.contains("110.00") && row.contains("2026-01-13"), "{row}");
    let log = read(&dir, "abo.log");
    assert!(log.lines().last().unwrap().contains("--income=Income:Services"), "{log}");
}

/// A change sent and not heard of, sent again by the next command and
/// refused, as the home was still taking the first: said to be not made, it
/// was given again, as told, and booked twice.
#[cfg(unix)]
#[test]
fn a_second_push_refused_does_not_settle_the_first() {
    let (h, c, lost) = over_a_bad_line("r26-refused");
    std::fs::write(&lost, "").unwrap();
    refused(&c, &RENT, "waits");
    std::fs::remove_file(&lost).unwrap();
    // The home's branch is held, by the first push say.
    let lock = h.join("refs/heads/master.lock");
    std::fs::write(&lock, "").unwrap();
    let said = refused(&c, &["account", "add", "Expenses:Car"], "waits");
    assert!(!said.contains("\"Book Rent\" is not made"), "{said}");
    std::fs::remove_file(&lock).unwrap();
    git(&c, &["push", "-q", h.to_str().unwrap(), "refs/abo/sent:master"]);
    ok(&c, &["account", "add", "Expenses:Car"]);
    assert_eq!(rents(&h), 1);
    assert!(ok(&c, &["check"]).contains("No problems"));
}

/// The home's branch renamed, and the old one pruned here: the branch HEAD
/// is on already was offered to check out, for ever.
#[test]
fn a_branch_whose_upstream_is_gone_is_not_offered() {
    let h = bare_home(&books("r26-pruned", &["--vat", "none"]));
    let c = clone_of(&h, "c", false);
    git(&h, &["branch", "-m", "master", "books"]);
    git(&c, &["fetch", "-q", "--prune"]);
    let said = checked(&c);
    assert!(said.contains("follows no home") && said.contains("README") && !said.contains("`git"), "{said}");
    git(&c, &["branch", "-q", "-u", "origin/books"]);
    assert!(ok(&c, &["check"]).contains("No problems"));
}

/// Advice that was refused in its turn: an entry against a debt's account
/// (I-P3), and an account in place of another, where a reversal takes none.
#[test]
fn a_reversal_refused_offers_what_is_taken() {
    let dir = books("r26-advice", &["--vat", "none"]);
    let bill = entry(&dir, &["bill", "--date", "2026-03-01", "--desc", "Paper", "Expenses:General 10", "Liabilities:Payable"]);
    let pay = entry(&dir, &["pay", &bill, "--date", "2026-03-02"]);
    ok(&dir, &["record", "--date", "2026-03-03", "--balance=-10", "--all"]);
    let said = refused(&dir, &["revert", &pay], "N9");
    assert!(said.contains("was booked to, if that was wrong") && said.contains("it paid"), "{said}");
    ok(&dir, &["account", "add", "Expenses:Rent"]);
    ok(&dir, &["post", "--desc", "Meant for rent", "Expenses:Rent 10", "Expenses:General"]);
    let said = refused(&dir, &["record", "--account", "Liabilities:Payable", "--date", "2026-03-04", "--balance", "5"], "I-S3");
    assert!(!said.contains("abo post"), "{said}");

    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["price", "add", "2026-01-01", "USD", "0.95 EUR"]);
    ok(&dir, &["account", "add", "Income:Other"]);
    ok(&dir, &["account", "add", "Assets:Till"]);
    let first = entry(&dir, &["post", "--date", "2026-03-01", "--desc", "T", "Assets:Till 5 USD", "Income:Other"]);
    ok(&dir, &["post", "--date", "2026-03-02", "--desc", "U", "Assets:Till -5 USD", "Income:Other"]);
    ok(&dir, &["post", "--date", "2026-03-03", "--desc", "V", "Assets:Till 7 EUR", "Income:Other"]);
    let said = refused(&dir, &["revert", &first], "N12");
    assert!(said.contains("the opposite as an entry of its own") && !said.contains("in place of"), "{said}");
    ok(&dir, &["account", "add", "Assets:Till:USD"]);
    // Nothing left to take: an asset holds none below nought (I-E5).
    refused(&dir, &["post", "--desc", "T undone", "Assets:Till -5 USD", "Income:Other"], "I-E5");
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

// ---- swarm round 27: one place says what became of a change ----

/// abo run in `dir` with `script` in git's place, which finds the git there
/// is on the rest of its PATH.
#[cfg(unix)]
fn with_git(dir: &Path, script: &str, args: &[&str]) -> Output {
    use std::os::unix::fs::PermissionsExt as _;
    let bin = dir.with_extension("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("git"), format!("#!/bin/bash\nPATH=\"${{PATH#*:}}\"\n{script}\nexec git \"$@\"\n")).unwrap();
    std::fs::set_permissions(bin.join("git"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    Command::new(env!("CARGO_BIN_EXE_abo")).args(args).current_dir(dir).env("ABO_TODAY", TODAY).env("PATH", path).stdin(Stdio::null()).output().unwrap()
}

/// A command given while another change waits, the line failing again, was
/// answered for the other alone: neither made nor kept, and not said.
#[cfg(unix)]
#[test]
fn a_command_refused_while_another_waits_says_it_is_not_made() {
    let (h, c, lost) = over_a_bad_line("r27-waits");
    std::fs::write(&lost, "").unwrap();
    refused(&c, &RENT, "waits");
    let said = refused(&c, &["account", "add", "Expenses:Car"], "this command is not made");
    assert!(said.contains("\"Book Rent\"") && said.contains("run it again"), "{said}");
    std::fs::remove_file(&lost).unwrap();
    ok(&c, &["account", "add", "Expenses:Car"]);
    assert_eq!((rents(&h), log_len(&h.with_extension("c"))), (1, 3));
}

/// Pushed to another place than the home, a change was said made, and the
/// home never held it.
#[test]
fn a_change_pushed_elsewhere_waits() {
    let h = bare_home(&books("r27-elsewhere", &["--vat", "none"]));
    let (c, other) = (clone_of(&h, "c", false), clone_of(&h, "other", true));
    git(&c, &["remote", "set-url", "--push", "origin", other.to_str().unwrap()]);
    let said = refused(&c, &["account", "add", "Expenses:Car"], "is not in the books, as their home");
    assert!(said.contains(other.to_str().unwrap()), "{said}");
    assert_eq!(git_out(&c, &["rev-parse", "HEAD"]), git_out(&h, &["rev-parse", "HEAD"]));
    git(&c, &["config", "--unset", "remote.origin.pushurl"]);
    ok(&c, &["account", "add", "Expenses:Van"]);
    assert!(read(&c, "abo.log").contains("Expenses:Car"));
    // The home's by another address: made.
    git(&c, &["remote", "set-url", "--push", "origin", &format!("file://{}", h.display())]);
    ok(&c, &["account", "add", "Expenses:Boat"]);
    assert_eq!(git_out(&c, &["rev-parse", "HEAD"]), git_out(&h, &["rev-parse", "HEAD"]));
}

/// "Not made, run the command again" is said where nothing is left that
/// may send the change: given again, it was booked twice.
#[cfg(unix)]
#[test]
fn what_is_still_to_be_sent_is_not_said_not_made() {
    let h = bare_home(&books("r27-kept", &["--vat", "none"]));
    let c = clone_of(&h, "c", false);
    let o = with_git(&c, "case \" $* \" in *\" push \"*) echo 'remote: no' >&2; printf '!\\tx:y\\t[remote rejected] (no)\\n'; exit 1;; *\" -d refs/abo/sent\"*) exit 1;; esac", &RENT);
    assert!(!o.status.success() && err(&o).contains("waits") && !err(&o).contains("run the command again"), "{}", err(&o));
    ok(&c, &["account", "add", "Expenses:Car"]);
    assert_eq!(rents(&h), 1);
}

/// A command to run instead stands under "Try:", and is taken: `abo undo`
/// stood in a sentence, and was refused of an invoice.
#[test]
fn an_undo_of_what_is_not_the_last_offers_what_is_taken() {
    let dir = books("r27-undo", &["--vat", "none"]);
    ok(&dir, &["account", "add", "Expenses:Car"]);
    let name = read(&dir, "abo.log").lines().last().unwrap().split('\t').nth(6).unwrap().to_string();
    ok(&dir, &["account", "add", "Expenses:Boat"]);
    let o = run(&dir, &["undo", &name]);
    let said = err(&o);
    assert!(!o.status.success() && said.contains("Try:\n  `abo undo`"), "{name}: {said}");
    invoice(&dir, "2027-0001", "2027-03-01", "100");
    let said = err(&run(&dir, &["undo", &name]));
    assert!(!said.contains("`abo undo`"), "{said}");
    // Of the invoice itself: the credit note that cancels it.
    assert!(err(&run(&dir, &["undo"])).contains("Try:\n  `abo credit 2027-0001`"));
}

/// No balance sheet once hledger wrote a sum's digits in scientific form,
/// past some 10^9 of 10 places.
#[test]
fn a_great_sum_is_read_whole() {
    let base = std::env::temp_dir().join(format!("abo-reg-r27-great-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let dir = made(&base, "b");
    ok(&dir, &["init", "Great", "--currency", "IDR", "--vat", "none", "--git-name", "t", "--git-email", "t@example.invalid"]);
    for a in [&["commodity", "add", "USD", "2"][..], &["commodity", "add", "BTC", "8"], &["price", "add", "2026-01-01", "USD", "16789.1234"], &["price", "add", "2026-01-01", "BTC", "61234.56 USD"], &["account", "add", "Assets:Wallet"]] {
        ok(&dir, a);
    }
    ok(&dir, &["post", "--date", "2026-01-02", "--desc", "Coins", "Assets:Wallet 1.12345678 BTC", "Equity:Opening"]);
    // 1.12345678 × 61234.56 × 16789.1234 = 1154997338.4036…
    let said = ok(&dir, &["bs", "2026-12-31"]).replace(['\u{202f}', ' ', ','], "");
    let exact = rust_decimal::Decimal::from_str_exact("1.12345678").unwrap() * rust_decimal::Decimal::from_str_exact("61234.56").unwrap() * rust_decimal::Decimal::from_str_exact("16789.1234").unwrap();
    assert!(said.contains(&format!("{}IDR", exact.round_dp(2))), "{exact}: {said}");
}

/// A range typed with a hyphen left out its last day, unsaid but for the
/// heading, where one with `..` holds it.
#[test]
fn a_range_holds_its_last_day_however_it_is_typed() {
    let dir = books("r27-range", &["--vat", "none"]);
    ok(&dir, &["post", "--date", "2026-03-31", "--desc", "Last", "Expenses:General 10", "Assets:Bank"]);
    ok(&dir, &["post", "--date", "2026-04-01", "--desc", "After", "Expenses:General 5", "Assets:Bank"]);
    let first = |p: &str| ok(&dir, &["pl", "-p", p]).lines().nth(1).unwrap_or_default().rsplit('(').next().unwrap().to_string();
    for p in ["2026-03-01..2026-03-31", "2026-03-01-2026-03-31", "2026/03/01-2026/03/31", "20260301-20260331", "2026-03-2026-03", "from 2026-03-01-2026-03-31", "2026-03-01to2026-03-31", "2026-03-01 - 2026-03-31"] {
        assert_eq!(first(p), "2026-03-01 to 2026-03-31)", "{p}");
        assert!(ok(&dir, &["pl", "-p", p]).contains("10.00"), "{p}");
    }
    assert_eq!(first("2026-2027"), "2026-01-01 to 2027-12-31)");
    assert_eq!(first("2026-03"), "2026-03-01 to 2026-03-31)");
    assert_eq!(first("2026-03-31"), "2026-03-31 to 2026-03-31)");
    // An end without its year: not guessed.
    refused(&dir, &["pl", "-p", "2026-03-01-03-31"], "2026-03-01..2026-03-31");
}

/// A group with an account in a commodity beside another is moved whole.
#[test]
fn a_group_is_moved_whole() {
    let dir = books("r27-group", &["--vat", "none"]);
    for a in [&["commodity", "add", "USD", "2"][..], &["account", "add", "Assets:Wise"], &["account", "add", "Assets:Wise:USD"], &["account", "add", "Assets:Wise:Pot"], &["price", "add", "2026-01-01", "USD", "0.9"]] {
        ok(&dir, a);
    }
    ok(&dir, &["post", "--date", "2026-01-02", "--desc", "a", "Assets:Wise:USD 5 USD", "Equity:Opening -5 USD"]);
    ok(&dir, &["post", "--date", "2026-01-02", "--desc", "b", "Assets:Wise:Pot 5 EUR", "Equity:Opening"]);
    ok(&dir, &["account", "move", "Assets:Wise", "Assets:Neu"]);
    let held = ok(&dir, &["balance"]);
    assert!(held.contains("Assets:Neu:USD") && held.contains("Assets:Neu:Pot") && !held.contains("Assets:Wise"), "{held}");
    ok(&dir, &["check"]);
}

/// Round 28, 1 to 5 and 18: what an amount was worth was worked out again
/// for each report, from the purchases as they then stood. Settled when it
/// is booked (MODEL §2.3), no figure moves after: not by a reversal, a
/// price, a move of its account or the cost method set since.
#[test]
fn no_figure_booked_moves_by_what_comes_after() {
    let dir = books("r28-worth", &["--vat", "none"]);
    for a in ["Assets:Coins", "Assets:Other", "Expenses:Servers"] {
        ok(&dir, &["account", "add", a]);
    }
    for c in ["ETH", "XMR"] {
        ok(&dir, &["commodity", "add", c, "8"]);
    }
    let post = |d: &str, what: &str, ps: &[&str]| entry(&dir, &[&["post", "--date", d, "--desc", what], ps].concat());
    let nil = || {
        let bs = ok(&dir, &["bs", "2027-12-31"]);
        assert!(bs.contains("Difference (should be nil)                                0.00 EUR"), "{bs}");
    };
    // 1, 4: two with no price, exchanged: what either is worth is wanted.
    refused(&dir, &["post", "--date", "2027-01-02", "--desc", "Swap", "Assets:Coins 1 ETH @@ 2 XMR", "Assets:Other -2 XMR"], "there is no price of");
    // Bought for euros, one has its first price, and the other its worth by it.
    post("2027-01-03", "Buy", &["Assets:Coins 2 ETH @@ 20 EUR", "Assets:Bank -20 EUR"]);
    post("2027-01-04", "Swap", &["Assets:Other 2 XMR @@ 1 ETH", "Assets:Coins -1 ETH"]);
    nil();
    post("2027-02-01", "Buy dearer", &["Assets:Coins 1 ETH @@ 30 EUR", "Assets:Bank -30 EUR"]);
    let spent = post("2027-03-01", "Servers", &["Expenses:Servers 1 ETH", "Assets:Coins -1 ETH"]);
    let first = ok(&dir, &["pl", "-p", "2027q1"]);
    // 18: more than is held is refused (I-E5); what is held, at its cost.
    ok(&dir, &["price", "add", "2027-04-01", "ETH", "40 EUR"]);
    refused(&dir, &["post", "--date", "2027-04-02", "--desc", "More servers", "Expenses:Servers 2 ETH", "Assets:Coins -2 ETH"], "I-E5");
    post("2027-04-02", "More servers", &["Expenses:Servers 1 ETH", "Assets:Coins -1 ETH"]);
    nil();
    let all = ok(&dir, &["pl", "-p", "2027"]);
    assert!(all.contains("Expenses:Servers") && all.contains("40.00 EUR"), "{all}");
    // 2: an entry before it reverted; 3: the account moved, and the method set.
    let quarter = || ok(&dir, &["pl", "-p", "2027q1"]);
    ok(&dir, &["config", "set", "company.cost_method", "average"]);
    ok(&dir, &["price", "remove", "2027-01-03", "ETH"]);
    assert_eq!(quarter(), first);
    ok(&dir, &["account", "move", "Expenses:Servers", "Expenses:Hosting2", "--date", "2027-04-03"]);
    assert_eq!(quarter(), first);
    nil();
    ok(&dir, &["revert", &spent, "--date", "2027-05-01"]);
    assert_eq!(quarter(), first);
    nil();
    assert!(ok(&dir, &["check"]).contains("No problems"));
    // The worths and lots the files hold are those a replay makes.
    let _ = std::fs::remove_dir_all(dir.join(".abo"));
    let before = read(&dir, "journal/2027.journal");
    assert!(before.contains("; lots: "), "{before}");
    nil();
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

/// Round 28, 6 to 8: an invoice written elsewhere was left out wherever the
/// kinds that are owed were listed by hand. What it says of what it is owed
/// is asked of it as of any debt (`Kind::terms`, MODEL §2.4).
#[test]
fn an_invoice_written_elsewhere_names_its_partner() {
    let dir = books("r28-external", &["--vat", "none"]);
    ok(&dir, &["partner", "add", "acme", "--name", "Acme SA"]);
    let x = entry(&dir, &["book-invoice", "--number", "X-1", "--date", "2027-01-10", "--partner", "acme", "--desc", "Work", "Assets:Receivable 70", "Income:Sales -70"]);
    refused(&dir, &["partner", "remove", "acme"], "invoice X-1");
    let p = json(&dir, &["partner", "list"]);
    assert!(p.to_string().contains("invoice X-1"), "{p}");
    // Refused for its text alone: an invoice holds comments.
    let said = refused(&dir, &["comment", "add", &x, " "], "");
    assert!(!said.contains("neither a bill nor an invoice"), "{said}");
}

/// Round 28, 14 and 15: a value was replaced wherever its word stood in what
/// was typed, the books' directory and a customer's name with it; and the
/// commands offered first left `--dir` out. A value is replaced in a field
/// that holds an account or a commodity, and every command offered names the
/// books where the person did (MODEL §5.7).
#[test]
fn an_offer_changes_the_field_meant_in_the_books_meant() {
    let dir = books("r28-offer-chf", &["--vat", "none"]);
    ok(&dir, &["commodity", "add", "CHF", "2"]);
    ok(&dir, &["price", "add", "2027-01-01", "CHF", "1.05"]);
    let chf = dir.parent().unwrap().join("chf");
    copy_dir(&dir, &chf);
    let base = dir.parent().unwrap().to_path_buf();
    // In the currency alone: not the directory, the customer or the line.
    let o = abo(&base, &["--dir", "chf", "invoice", "--ni", "--to", "chf", "--currency", "chf", "--item", "1|5|chf"]);
    let said = err(&o);
    let offer = said.split("Try:\n").nth(1).unwrap_or_else(|| panic!("{said}"));
    assert!(offer.contains("--dir=chf invoice") && offer.contains("--to=chf") && offer.contains("--currency=CHF") && offer.contains("|chf"), "{said}");
    // What is run first is run in those books too.
    let o = abo(&base, &["--dir", "chf", "bill", "--date", "2027-02-01", "--desc", "Pens", "Expenses:Pens 5", "Liabilities:Payable"]);
    assert!(err(&o).contains("`abo --dir=chf account add Expenses:Pens` first, then this again"), "{}", err(&o));
    // A document is named where it was read, not where it would be filed.
    std::fs::write(base.join("scan.pdf"), "%PDF-1.4\n%%EOF\n").unwrap();
    let o = abo(&base, &["--dir", "chf", "bill", "--date", "2027-02-01", "--desc", "Pens", "--scan", "scan.pdf", "--issuer", "pens", "Expenses:Genral 5", "Liabilities:Payable"]);
    assert!(err(&o).contains("--scan=scan.pdf") && err(&o).contains("Expenses:General"), "{}", err(&o));
}

/// Books with a bill and its scan, an invoice, and two entries, for what is
/// done to them by hand.
fn to_touch(name: &str) -> PathBuf {
    let dir = books(name, &["--vat", "none"]);
    bill(&dir, "Acme", "2027-02-02", "50");
    invoice(&dir, "2027-0001", "2027-02-03", "100");
    ok(&dir, &["post", "--date", "2027-03-01", "--desc", "Pens", "Expenses:General 5", "Assets:Bank"]);
    ok(&dir, &["post", "--date", "2027-03-02", "--desc", "Ink", "Expenses:General 7", "Assets:Bank"]);
    dir
}

/// Every file of abo's on disk and in git's index is as refs/abo/last holds
/// it, the branch is there, and `abo check` has nothing to say.
fn as_the_books(dir: &Path, at: &str) {
    assert_eq!(git_out(dir, &["rev-parse", "HEAD"]), git_out(dir, &["rev-parse", "refs/abo/last"]), "{at}");
    assert_eq!(git_out(dir, &["status", "--porcelain"]), "", "{at}");
    let said = ok(dir, &["check"]);
    assert!(said.contains("No problems"), "{at}: {said}");
}

/// A file of abo's changed by hand, in whatever way, and not committed: it
/// changes nothing the books say and holds no command up. `abo check` says
/// it as a note; `abo restore`, or the next change, or undo, writes the file
/// again, and what a person had written is kept aside, said where.
#[test]
fn a_file_edited_by_hand_is_written_again_and_kept_aside() {
    const J: &str = "journal/2027.journal";
    type Edit = fn(&Path);
    let edits: [(&str, &str, bool, Edit); 9] = [
        ("edited", J, true, |d| std::fs::write(d.join(J), read(d, J).replace("Pens", "Pens, typed over")).unwrap()),
        ("broken", J, true, |d| std::fs::write(d.join(J), read(d, J).replace("-5.00 EUR", "-4.00 EUR")).unwrap()),
        ("staged", J, true, |d| {
            std::fs::write(d.join(J), read(d, J).replace("Pens", "Staged")).unwrap();
            git(d, &["add", J]);
        }),
        ("account", "journal/accounts.journal", true, |d| std::fs::write(d.join("journal/accounts.journal"), read(d, "journal/accounts.journal").replace("account Expenses:General\n", "")).unwrap()),
        ("config", "abo.toml", true, |d| std::fs::write(d.join("abo.toml"), "garbled").unwrap()),
        ("log", "abo.log", true, |d| std::fs::write(d.join("abo.log"), read(d, "abo.log").replace("--desc=Pens", "--desc=Toner")).unwrap()),
        // Its line endings alone are no one's work.
        ("endings", "abo.toml", false, |d| std::fs::write(d.join("abo.toml"), read(d, "abo.toml").replace('\n', "\r\n")).unwrap()),
        ("gone", J, false, |d| std::fs::remove_file(d.join(J)).unwrap()),
        ("removed", "invoices/2027/2027-0001.json", false, |d| git(d, &["rm", "-q", "invoices/2027/2027-0001.json"])),
    ];
    let seed = to_touch("hand-edit");
    for (what, file, kept, edit) in edits {
        for then in [&["restore"][..], &["post", "--date", "2027-03-03", "--desc", "Next", "Expenses:General 1", "Assets:Bank"], &["undo"]] {
            let at = format!("{what}, then {then:?}");
            let dir = seed.with_extension("edited");
            let _ = std::fs::remove_dir_all(&dir);
            copy_dir(&seed, &dir);
            let was = ok(&dir, &["pl", "-p", "2027"]);
            edit(&dir);
            let by = std::fs::read(dir.join(file)).ok();
            let note = ok(&dir, &["check"]);
            assert!(note.contains(file) && note.contains("`abo restore`") && note.contains("it changes nothing in the books"), "{at}: {note}");
            assert_eq!(ok(&dir, &["pl", "-p", "2027"]), was, "{at}");
            let o = abo(&dir, then);
            let said = format!("{}{}", String::from_utf8_lossy(&o.stdout), err(&o));
            assert!(o.status.success(), "{at}: {said}");
            as_the_books(&dir, &at);
            assert_eq!(said.contains("the edited one is kept, .abo/aside/"), kept, "{at}: {said}");
            if kept {
                let aside = said.split("the edited one is kept, ").nth(1).unwrap().split_whitespace().next().unwrap();
                assert_eq!(std::fs::read(dir.join(aside)).ok(), by, "{at}");
            }
        }
    }
}

/// git's index changed by hand alone, the file on disk as it was: `abo
/// restore` puts the index back, and so does the next change.
#[test]
fn a_file_of_abos_only_staged_is_put_back() {
    let seed = to_touch("hand-staged");
    for rm in [false, true] {
        for then in [&["restore"][..], &["account", "add", "Expenses:Rent"]] {
            let dir = seed.with_extension("staged");
            let _ = std::fs::remove_dir_all(&dir);
            copy_dir(&seed, &dir);
            let was = read(&dir, "journal/2027.journal");
            if rm {
                git(&dir, &["rm", "-q", "--cached", "journal/2027.journal"]);
            } else {
                std::fs::write(dir.join("journal/2027.journal"), was.replace("Pens", "Toner")).unwrap();
                git(&dir, &["add", "journal/2027.journal"]);
                std::fs::write(dir.join("journal/2027.journal"), &was).unwrap();
            }
            ok(&dir, then);
            as_the_books(&dir, &format!("{rm} {then:?}"));
            assert_eq!(read(&dir, "journal/2027.journal"), was);
        }
    }
}

/// The books' branch moved by hand to anything but abo's history, or a
/// commit on it that changes a file of abo's: the books are as abo left
/// them, in every command. `abo restore` or the next change puts the branch
/// back there, and what it leaves behind is kept as a branch, said. The same
/// in a copy made its own home, where no ref says what abo's last was.
#[test]
fn a_commit_by_hand_of_abos_files_is_kept_as_another_branch() {
    const J: &str = "journal/2027.journal";
    let edit = |d: &Path, p: &str, from: &str, to: &str| {
        let was = read(d, p);
        assert!(was.contains(from), "{p} holds no {from}");
        std::fs::write(d.join(p), was.replace(from, to)).unwrap();
        by_hand(d, "by hand");
    };
    let stray = |d: &Path, p: &str| {
        std::fs::create_dir_all(d.join(p).parent().unwrap()).unwrap();
        std::fs::write(d.join(p), "%PDF-1.4\nx\n%%EOF\n").unwrap();
        git(d, &["add", "-f", p]);
        by_hand(d, "a file by hand");
    };
    // Whether a copy with no ref of abo's can tell: where abo's last commit
    // is still below the branch.
    let by: Vec<(&str, bool, Box<dyn Fn(&Path)>)> = vec![
        ("typed", true, Box::new(move |d| edit(d, J, "2027-03-02 Ink", "2027-01-06 Typed\n    Expenses:General  5 EUR\n    Assets:Bank\n\n2027-03-02 Ink"))),
        ("redated", true, Box::new(move |d| edit(d, J, "2027-03-01 Pens", "2027-01-20 Pens"))),
        ("config", true, Box::new(move |d| edit(d, "abo.toml", "currency = \"EUR\"", "currency = \"USD\""))),
        ("garbled", true, Box::new(move |d| edit(d, "bills/index", "\n", "\r\n"))),
        ("the log", true, Box::new(|d| {
            std::fs::write(d.join("abo.log"), read(d, "abo.log").replace("--desc=Pens", "--desc=Toner")).unwrap();
            by_hand(d, "fix a word");
        })),
        ("the log's last line", true, Box::new(|d| {
            let was = read(d, "abo.log");
            std::fs::write(d.join("abo.log"), &was[..was.len() - 30]).unwrap();
            by_hand(d, "typo");
        })),
        ("invoice out", true, Box::new(|d| {
            git(d, &["rm", "-q", "invoices/2027/2027-0001.json"]);
            by_hand(d, "rm json");
        })),
        ("scan out", true, Box::new(|d| {
            let f = git_out(d, &["ls-files", "bills/*.pdf"]).trim().to_string();
            git(d, &["rm", "-q", &f]);
            by_hand(d, "rm scan");
        })),
        ("stray index", true, Box::new(move |d| stray(d, "bills/2027/index"))),
        ("stray keep", true, Box::new(move |d| stray(d, "bills/2027/.keep"))),
        ("stray contract", true, Box::new(move |d| stray(d, "contracts/signed.pdf"))),
        ("stray invoice", true, Box::new(move |d| stray(d, "invoices/2027/2027-0002.pdf"))),
        ("reverted", true, Box::new(|d| git(d, &["revert", "--no-edit", "HEAD"]))),
        ("reset", false, Box::new(|d| git(d, &["reset", "-q", "--hard", "HEAD~1"]))),
        ("reset soft", false, Box::new(|d| git(d, &["reset", "-q", "--soft", "HEAD~1"]))),
        ("reset mixed", false, Box::new(|d| git(d, &["reset", "-q", "HEAD~1"]))),
        ("reworded", false, Box::new(|d| git(d, &["commit", "-q", "--amend", "-m", "Ink, sent"]))),
        ("amended", false, Box::new(|d| {
            std::fs::write(d.join("abo.toml"), read(d, "abo.toml") + "# mine\n").unwrap();
            git(d, &["commit", "-qa", "--amend", "--no-edit", "--reset-author"]);
        })),
        ("squashed", false, Box::new(|d| {
            git(d, &["reset", "-q", "--soft", "HEAD~2"]);
            by_hand(d, "both");
        })),
        ("orphan", false, Box::new(|d| {
            git(d, &["checkout", "-q", "--orphan", "fresh"]);
            git(d, &["commit", "-q", "-m", "Fresh start"]);
            git(d, &["branch", "-q", "-M", "fresh", "master"]);
        })),
    ];
    let seed = to_touch("hand-commit");
    let (was, tree) = (read(&seed, "abo.log"), git_out(&seed, &["rev-parse", "HEAD^{tree}"]));
    let last = git_out(&seed, &["rev-parse", "HEAD"]);
    for (what, below, make) in &by {
        for unmarked in [false, true].into_iter().filter(|u| !u || *below) {
            for change in [false, true] {
                let at = format!("{what}, {}{}", if unmarked { "in a copy with no ref of abo's, " } else { "" }, if change { "then a change" } else { "then restore" });
                let dir = if unmarked { cloned(&seed, "by-hand") } else { seed.with_extension("by-hand") };
                if !unmarked {
                    let _ = std::fs::remove_dir_all(&dir);
                    copy_dir(&seed, &dir);
                }
                make(&dir);
                let head = git_out(&dir, &["rev-parse", "HEAD"]).trim().to_string();
                let parted = !Command::new("git").args(["merge-base", "--is-ancestor", &head, last.trim()]).current_dir(&dir).status().unwrap().success();
                let note = ok(&dir, &["check"]);
                assert!(note.contains("the books' branch is at commit") && note.contains("`abo restore`"), "{at}: {note}");
                assert!(json(&dir, &["invoices"]).to_string().contains("2027-0001"), "{at}");
                let o = match change {
                    true => abo(&dir, &["invoice", "--to", "Customer", "--date", "2027-03-10", "--item", "1|7|Work"]),
                    false => abo(&dir, &["restore"]),
                };
                let said = format!("{}{}", String::from_utf8_lossy(&o.stdout), err(&o));
                assert!(o.status.success(), "{at}: {said}");
                as_the_books(&dir, &at);
                let aside = format!("aside-{}", &head[..7]);
                assert_eq!(said.contains(&aside), parted, "{at}: {said}");
                if parted {
                    assert_eq!(git_out(&dir, &["rev-parse", &aside]).trim(), head, "{at}");
                }
                if change {
                    // The log goes on from abo's, and no number is given again.
                    assert!(read(&dir, "abo.log").starts_with(&was), "{at}");
                    assert!(dir.join("invoices/2027/2027-0002.json").is_file(), "{at}: {said}");
                    assert_eq!(git_out(&dir, &["rev-parse", "HEAD~1"]), last, "{at}");
                } else {
                    assert_eq!(git_out(&dir, &["rev-parse", "HEAD^{tree}"]), tree, "{at}");
                    // It made no commit, so undo takes back abo's last change.
                    ok(&dir, &["undo"]);
                    assert!(!read(&dir, J).contains("Ink") && read(&dir, J).contains("Pens"), "{at}");
                }
            }
        }
    }
}

/// Two copies' lines merged, with ours, theirs or git's markers kept: the
/// books are this copy's, up to abo's last commit in it.
#[test]
fn lines_merged_by_hand_leave_the_books_as_abo_left_them() {
    for side in ["ours", "theirs"] {
        let dir = merged(&format!("merged-{side}"), side);
        assert!(json(&dir, &["invoices"]).to_string().contains("50"), "{side}");
        ok(&dir, &["restore"]);
        as_the_books(&dir, side);
        invoice(&dir, "2027-0002", "2027-03-04", "40");
    }
    let dir = two_copies("merged-markers");
    let _ = Command::new("git").args(["merge", "-q", "--no-edit", "theirs"]).current_dir(&dir).output().unwrap();
    git(&dir, &["add", "-A"]);
    by_hand(&dir, "merged, markers and all");
    let c = cloned(&dir, "clone-merge");
    ok(&c, &["restore"]);
    as_the_books(&c, "a clone");
    assert!(read(&c, "journal/2027.journal").contains("Pens"));
}

/// A clone whose git converts line endings, by its setting or by an
/// attribute: no document is said changed, nothing is called a person's
/// work, and changes are made as anywhere.
#[test]
fn a_git_that_converts_line_endings_changes_nothing() {
    let dir = to_touch("crlf");
    let base = dir.parent().unwrap();
    r14_git(base, &["clone", "-q", "-c", "core.autocrlf=true", "test-ltd", "clone"]);
    let clone = base.join("clone");
    for kv in [("user.name", "c"), ("user.email", "c@example.invalid"), ("abo.home", "self")] {
        r14_git(&clone, &["config", kv.0, kv.1]);
    }
    assert!(!r14_crs(&clone).is_empty());
    ok(&clone, &["check"]);
    let o = abo(&clone, &["post", "--date", "2027-03-03", "--desc", "Tea", "Expenses:General 5", "Assets:Bank"]);
    assert!(o.status.success() && !err(&o).contains("edited by hand"), "{}", err(&o));
    assert!(r14_crs(&clone).is_empty());
    assert!(ok(&clone, &["check"]).contains("No problems"));
    ok(&clone, &["undo"]);
    assert!(!read(&clone, "journal/2027.journal").contains('\r'));
    std::fs::write(clone.join(".gitattributes"), "index text eol=crlf\n").unwrap();
    r14_git(&clone, &["add", ".gitattributes"]);
    r14_git(&clone, &["commit", "-qm", "line endings"]);
    std::fs::remove_file(clone.join("bills/index")).unwrap();
    r14_git(&clone, &["checkout", "--", "bills/index"]);
    assert_eq!(r14_crs(&clone), ["bills/index"]);
    ok(&clone, &["restore"]);
    assert!(r14_crs(&clone).is_empty() && ok(&clone, &["check"]).contains("No problems"));
}

/// abo stopped once the books had moved, before it wrote the files on disk:
/// the next abo reads the change, says no edit by hand, and writes them.
#[cfg(unix)]
#[test]
fn files_not_yet_written_are_written_by_the_next_abo() {
    let dir = to_touch("half-shown");
    let hook = dir.join(".git/hooks/reference-transaction");
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::write(&hook, "#!/bin/sh\n[ \"$1\" = committed ] && grep -q refs/abo/last && kill -KILL $(ps -o ppid= -p $PPID)\nexit 0\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(!abo(&dir, &["post", "--date", "2027-03-03", "--desc", "Tea", "Expenses:General 5", "Assets:Bank"]).status.success());
    std::fs::remove_file(&hook).unwrap();
    assert!(!read(&dir, "journal/2027.journal").contains("Tea"));
    let s = abo::store::Store::open(&dir).unwrap();
    assert!(s.problems.is_empty(), "{:?}", s.problems);
    let o = abo(&dir, &["account", "add", "Expenses:Rent"]);
    assert!(o.status.success() && !err(&o).contains("edited by hand"), "{}", err(&o));
    assert!(read(&dir, "journal/2027.journal").contains("Tea"));
    as_the_books(&dir, "after");
}

/// What `abo check` says where it fails.
fn refused_out(dir: &Path) -> String {
    assert!(!abo(dir, &["check"]).status.success());
    checked(dir)
}

/// A clone behind its home, a file of abo's edited in it: what `abo check`
/// offered was refused (swarm round 28, 17). The mend named brings it
/// forward, and keeps what was typed.
#[test]
fn a_clone_behind_with_an_edited_file_is_brought_forward_as_said() {
    let home = bare_home(&books("r28-behind", &[]));
    let (a, b) = (clone_of(&home, "a", false), clone_of(&home, "b", false));
    post(&a, "One");
    ok(&b, &["restore"]);
    post(&a, "Two");
    let typed = read(&b, "journal/2027.journal").replace("One", "One, typed over");
    std::fs::write(b.join("journal/2027.journal"), &typed).unwrap();
    let said = refused_out(&b);
    assert!(said.contains("behind their home") && said.contains("`abo restore` brings it in") && !said.contains("git pull"), "{said}");
    let o = abo(&b, &["restore"]);
    assert!(o.status.success(), "{}", err(&o));
    let said = format!("{}{}", String::from_utf8_lossy(&o.stdout), err(&o));
    let aside = said.split("the edited one is kept, ").nth(1).unwrap_or_else(|| panic!("{said}")).split_whitespace().next().unwrap();
    assert_eq!(read(&b, aside), typed);
    assert_eq!(read(&b, "journal/2027.journal"), read(&a, "journal/2027.journal"));
    assert!(ok(&b, &["check"]).contains("No problems"));
    clean(&b);
}

/// A file of the person's where the home's books bring one of the same name:
/// the change given was refused for "a change not committed here", and what
/// became of one that waited was not said (swarm round 28, 11 and 13). The
/// change is made, the one that waited said made, and the file named.
#[test]
fn a_file_in_the_way_of_the_homes_holds_no_change_up() {
    let home = bare_home(&books("r28-in-the-way", &[]));
    let (a, b) = (clone_of(&home, "a", false), clone_of(&home, "b", false));
    post(&a, "Mine");
    // As where its answer was not heard.
    let sent = git_out(&a, &["rev-parse", "HEAD"]).trim().to_string();
    std::fs::write(b.join("../deed.txt"), "the home's").unwrap();
    ok(&b, &["corporate", "add", b.join("../deed.txt").to_str().unwrap(), "corporate"]);
    git(&a, &["update-ref", "refs/abo/sent", &sent]);
    std::fs::write(a.join("corporate/deed.txt"), "mine").unwrap();
    let o = abo(&a, &["post", "--date", "2027-01-06", "--desc", "Next", "Expenses:General 1", "Assets:Bank"]);
    let said = err(&o);
    assert!(o.status.success(), "{said}");
    assert!(said.contains("Book Mine") && said.contains("is made"), "{said}");
    assert!(said.contains("the files on disk are left as they are: corporate/deed.txt"), "{said}");
    assert!(git_out(&home, &["show", "HEAD:abo.log"]).contains("--desc=Next"));
    assert_eq!(read(&a, "corporate/deed.txt"), "mine");
    // Moved out of the way, the files are written.
    std::fs::rename(a.join("corporate/deed.txt"), a.join("../mine.txt")).unwrap();
    ok(&a, &["restore"]);
    assert_eq!(read(&a, "corporate/deed.txt"), "the home's");
    assert!(ok(&a, &["check"]).contains("No problems"));
    clean(&a);
}

/// Books read as of an earlier commit, as a page shown earlier holds them: a
/// change given on them is made on the last, and takes no change out that was
/// made since.
#[test]
fn a_change_given_on_earlier_books_is_made_on_the_last() {
    let dir = books("as-of", &[]);
    post(&dir, "First");
    let shown = git_out(&dir, &["rev-parse", "HEAD"]).trim().to_string();
    post(&dir, "Second");
    let mut s = abo::store::Store::open(&dir).unwrap().as_of(&shown).unwrap();
    s.make(["account", "add", "Expenses:Rent"].map(String::from).into(), None).unwrap();
    let log = read(&dir, "abo.log");
    assert!(log.contains("--desc=Second") && log.contains("Expenses:Rent"), "{log}");
    as_the_books(&dir, "after");
}

/// What abo offers for books named by `--dir` runs from where the person is:
/// git's commands went to whatever repository they were in.
#[test]
fn a_mend_offered_from_elsewhere_runs_there() {
    let home = bare_home(&books("mend-elsewhere", &[]));
    let a = clone_of(&home, "a b", false);
    let there = home.parent().unwrap();
    std::fs::write(a.join("templates.txt"), "mine").unwrap();
    git(&a, &["add", "templates.txt"]);
    by_hand(&a, "a file of mine");
    let from = |args: &[&str]| Command::new(env!("CARGO_BIN_EXE_abo")).args(["--dir", a.to_str().unwrap()]).args(args).current_dir(there).env("ABO_TODAY", TODAY).output().unwrap();
    let o = from(&["check"]);
    let said = String::from_utf8_lossy(&o.stdout).into_owned();
    assert!(!o.status.success() && !said.contains("`git"), "{said}");
    git(&a, &["push", "-q", "origin", "HEAD:master"]);
    assert!(ok(&a, &["check"]).contains("No problems"));
    // abo's own, and from a directory of the books.
    std::fs::write(a.join("abo.toml"), "mine").unwrap();
    let said = String::from_utf8_lossy(&from(&["check"]).stdout).into_owned();
    assert!(named(&said, "abo --dir=").ends_with(" restore"), "{said}");
    let o = Command::new(env!("CARGO_BIN_EXE_abo")).arg("check").current_dir(a.join("journal")).env("ABO_TODAY", TODAY).output().unwrap();
    assert!(String::from_utf8_lossy(&o.stdout).contains("`abo --dir="), "{}", String::from_utf8_lossy(&o.stdout));
}

/// What is said of a bill is said of an invoice written elsewhere: where
/// its amounts are booked in place of the accounts typed was said of bills
/// and entries alone.
#[test]
fn an_invoice_written_elsewhere_says_where_it_is_booked() {
    let dir = books("elsewhere-said", &[]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["price", "add", "2027-01-01", "USD", "0.90", "EUR"]);
    let said = ok(&dir, &["book-invoice", "--number", "INV-1", "--desc", "Work", "--date", "2027-01-05", "Assets:Receivable  100 USD @@ 90 EUR", "Income:Sales"]);
    assert!(said.contains("Assets:Receivable is booked as Assets:Receivable:USD"), "{said}");
}

// ---- round 29 ----

/// The home took the change, and its whole answer came, then the line went;
/// or the change went to the home by an address of its own, and the line the
/// home is read over went. git's words were read as the home's no, and the
/// change, given again as told, was booked twice. Only the home's log says.
#[cfg(unix)]
#[test]
fn only_the_homes_log_says_whether_a_change_is_made() {
    use std::os::unix::fs::PermissionsExt as _;
    for apart in [false, true] {
        let h = bare_home(&books(if apart { "r29-pushurl" } else { "r29-line" }, &["--vat", "none"]));
        let c = clone_of(&h, "c", false);
        let (ssh, down) = (h.with_extension("ssh"), h.with_extension("down"));
        std::fs::write(&ssh, format!("#!/bin/bash\nc=\"${{@: -1}}\"; down='{}'\n[ -e \"$down\" ] && exit 255\neval \"$c\"\ncase \"$c\" in *receive-pack*) touch \"$down\"; echo Connection closed by remote host >&2; exit 255;; esac\n", down.display())).unwrap();
        std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o755)).unwrap();
        git(&c, &["remote", "set-url", "origin", &format!("ssh://x{}", h.display())]);
        git(&c, &["config", "core.sshCommand", ssh.to_str().unwrap()]);
        git(&c, &["config", "ssh.variant", "ssh"]);
        if apart {
            git(&c, &["remote", "set-url", "--push", "origin", h.to_str().unwrap()]);
            let hook = h.join("hooks/post-receive");
            std::fs::write(&hook, format!("#!/bin/sh\ntouch '{}'\n", down.display())).unwrap();
            std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let said = refused(&c, &RENT, "abo does not know whether \"Book Rent\" is in the books");
        assert!(said.contains("Do not give it again") && !said.contains("not made"), "{said}");
        std::fs::remove_file(&down).unwrap();
        let o = abo(&c, &["check"]);
        assert!(String::from_utf8_lossy(&o.stdout).contains("\"Book Rent\", given before, is made"), "{}", String::from_utf8_lossy(&o.stdout));
        assert_eq!(rents(&h), 1);
    }
}

/// Ctrl-C once the change is made, its answer not printed yet: abo ended
/// without a word, and the change, given again, was booked twice.
#[cfg(unix)]
#[test]
fn ctrl_c_is_not_heard_before_the_answer() {
    let dir = books("r29-ctrl-c", &["--vat", "none"]);
    let o = with_git(&dir, "case \" $* \" in *\" --short \"*) kill -INT $PPID; sleep 0.1;; esac", &RENT);
    let said = String::from_utf8_lossy(&o.stdout);
    assert!(o.status.success() && said.contains("Committed"), "{said}{}", err(&o));
    // git's own sight of it as it moves the books: killed between the two
    // it moves, the branch is moved all the same, or said not to be.
    let o = with_git(&dir, "case \" $* \" in *\" update-ref -m \"*) if [ ! -e \"$0.once\" ]; then touch \"$0.once\"; in=$(cat | grep -v 'update HEAD'); printf '%s\\n' \"$in\" | git \"$@\"; exit 1; fi;; esac", &["post", "--date", "2027-02-02", "--desc", "Tea", "Expenses:General 3", "Assets:Bank"]);
    assert!(o.status.success(), "{}", err(&o));
    assert_eq!(git_out(&dir, &["rev-parse", "HEAD"]), git_out(&dir, &["rev-parse", "refs/abo/last"]));
    assert!(ok(&dir, &["check"]).contains("No problems"));
    clean(&dir);
}

/// A bill booked already, typed again with a slip in an account, was offered
/// with `--again`, and nothing said it was booked; and so with a statement
/// in its way, taken out. What a person is to say is left to them.
#[test]
fn an_offer_says_nothing_for_the_person() {
    let dir = books("r29-again", &["--vat", "none"]);
    let bill = |to: &str, at: &str| abo(&dir, &["bill", "--date", "2027-01-01", "--desc", "Rent", &format!("{to} 100"), at]);
    assert!(bill("Expenses:General", "Liabilities:Payable").status.success());
    let said = err(&bill("Expenses:General", "Liabilities:payable"));
    assert!(said.contains("Try:") && said.contains("'Liabilities:Payable  -100 EUR'`, which is refused still:\n    N8") && said.contains("bill 1"), "{said}");
    assert!(!said.split("Wanted:").next().unwrap().contains("--again") && said.contains("--again says it is"), "{said}");
    let said = err(&bill("Expenses:General", "Liabilities:Payable"));
    assert!(!said.contains("Try:") && said.contains("--again says it is"), "{said}");
    ok(&dir, &["record", "--account", "Assets:Bank", "--date", "2027-01-31", "--balance", "0", "--all"]);
    let said = refused(&dir, &["bill", "--date", "2027-01-10", "--desc", "Pens", "Expenses:Genera 12", "Assets:Bank"], "I-A1");
    assert!(said.contains("which is refused still:\n    N7") && !said.contains("abo unrecord"), "{said}");
}

/// A document filed, its period then closed, could be booked nowhere and
/// taken out by no one: it is no figure's, and is taken out. Closing names it.
#[test]
fn a_document_no_entry_books_leaves_a_closed_period() {
    let dir = books("r29-closed", &["--vat", "none"]);
    let scan = dir.with_extension("pdf");
    std::fs::write(&scan, "%PDF-1.4\nr29\n%%EOF\n").unwrap();
    let file = |d: &str| ok(&dir, &["file", "--date", d, "--issuer", "shop", scan.to_str().unwrap()]);
    file("2027-01-20");
    let path = git_out(&dir, &["ls-files", "bills/2027/"]).lines().find(|l| l.ends_with(".pdf")).unwrap().to_string();
    let o = abo(&dir, &["config", "set", "company.closed_through", "2027-01-31"]);
    assert!(o.status.success() && err(&o).contains(&path), "{}", err(&o));
    refused(&dir, &["bill", "--document", &path, "--desc", "Pens", "Expenses:General 5", "Liabilities:Payable"], "N2");
    ok(&dir, &["unfile", &path]);
    file("2027-02-01");
    let path = git_out(&dir, &["ls-files", "bills/2027/"]).lines().find(|l| l.ends_with(".pdf")).unwrap().to_string();
    ok(&dir, &["bill", "--document", &path, "--desc", "Pens", "Expenses:General 5", "Liabilities:Payable"]);
}

/// A bill's expense account moved, what was forgiven of it went back to
/// neither name: N15 refused the old one and N4 the new.
#[test]
fn a_forgiven_bill_goes_back_to_where_its_expense_moved() {
    let dir = books("r29-moved", &["--vat", "none"]);
    ok(&dir, &["account", "add", "Expenses:Office"]);
    ok(&dir, &["bill", "--date", "2027-01-01", "--desc", "Pens", "Expenses:Office 100", "Liabilities:Payable"]);
    ok(&dir, &["account", "move", "Expenses:Office", "Expenses:Bureau", "--date", "2027-01-05"]);
    // By either name.
    ok(&dir, &["write-off", "1", "--to", "Expenses:Office", "--amount", "10", "--date", "2027-01-06"]);
    refused(&dir, &["write-off", "1", "--to", "Expenses:General", "--amount", "10", "--date", "2027-01-06"], "N4");
    let s = abo::store::Store::open(&dir).unwrap();
    let to = s.books.write_off_accounts(1);
    assert!(to.iter().any(|a| *a == "Expenses:Bureau") && !to.iter().any(|a| *a == "Expenses:Office" || *a == "Expenses:General"), "{to:?}");
    ok(&dir, &["write-off", "1", "--to", "Expenses:Bureau", "--amount", "10", "--date", "2027-01-06"]);
}

/// A coin bought into an empty wallet with its fee paid from it, as one
/// entry: refused as held on both sides of nought.
#[test]
fn a_fee_comes_out_of_what_the_entry_bought() {
    let dir = books("r29-fee", &["--vat", "none"]);
    ok(&dir, &["commodity", "add", "BTC", "8"]);
    ok(&dir, &["account", "add", "Assets:Wallet"]);
    ok(&dir, &["account", "add", "Expenses:Fees"]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Coin", "Assets:Wallet  0.01 BTC @@ 800 EUR", "Assets:Bank  -800 EUR", "Assets:Wallet  -0.001 BTC", "Expenses:Fees  0.001 BTC"]);
    let said = ok(&dir, &["balance", "Assets:Wallet"]);
    assert!(said.contains("0.00900000 BTC"), "{said}");
    ok(&dir, &["revert", "1", "--date", "2027-01-06"]);
    assert!(ok(&dir, &["check"]).contains("No problems"));
}

// ---- round 30 ----

/// An asset holding another commodity went below nought, and a liability
/// above it; and which holding an entry settled first followed the order its
/// postings were typed in: a move of dollars between own accounts booked a
/// gain, or another loss, by that order. Each holding keeps to its side of
/// nought (I-E5), and is settled by its account's name.
#[test]
fn a_holding_keeps_to_its_side_whatever_the_order_typed() {
    let setup = |name: &str| {
        let dir = books(name, &["--vat", "none"]);
        ok(&dir, &["commodity", "add", "USD", "2"]);
        ok(&dir, &["price", "add", "2027-01-01", "USD", "1.00", "EUR"]);
        for a in ["Assets:A", "Assets:B", "Assets:C", "Expenses:X", "Liabilities:Loan"] {
            ok(&dir, &["account", "add", a]);
        }
        ok(&dir, &["post", "--date", "2027-01-02", "--desc", "A", "Assets:A 10 USD @@ 5 EUR", "Assets:Bank"]);
        ok(&dir, &["post", "--date", "2027-01-03", "--desc", "B", "Assets:B 10 USD @@ 15 EUR", "Assets:Bank"]);
        dir
    };
    let dir = setup("r30-side");
    refused(&dir, &["post", "--date", "2027-01-04", "--desc", "Over", "Assets:A -11 USD", "Expenses:X"], "Assets:A holds -1.00 USD");
    refused(&dir, &["post", "--date", "2027-01-04", "--desc", "Lent", "Liabilities:Loan 10 USD", "Assets:A -10 USD"], "I-E5");
    let worth = |order: &[&str]| {
        let dir = setup(&format!("r30-order-{}", order[0].len()));
        let mut words = vec!["post", "--date", "2027-01-05", "--desc", "Move"];
        words.extend(order);
        ok(&dir, &words);
        (ok(&dir, &["balance", "--cost", "Assets:C", "Expenses:X"]), exchange_differences(&dir))
    };
    let typed = ["Assets:A -10 USD", "Assets:B -10 USD", "Assets:C 10 USD", "Expenses:X 10 USD"];
    let back = ["Expenses:X 10 USD", "Assets:C 10 USD", "Assets:B -10 USD", "Assets:A -10 USD"];
    assert_eq!(worth(&typed), worth(&back));
}

/// `abo give-up` said a change was not in the books without looking: the
/// home held it. It reads the home's log first.
#[cfg(unix)]
#[test]
fn give_up_says_a_change_the_home_holds_is_made() {
    use std::os::unix::fs::PermissionsExt as _;
    let h = bare_home(&books("r30-give-up", &["--vat", "none"]));
    let c = clone_of(&h, "c", false);
    let (ssh, down) = (h.with_extension("ssh"), h.with_extension("down"));
    std::fs::write(&ssh, format!("#!/bin/bash\nc=\"${{@: -1}}\"; down='{}'\n[ -e \"$down\" ] && exit 255\neval \"$c\"\ncase \"$c\" in *receive-pack*) touch \"$down\"; exit 255;; esac\n", down.display())).unwrap();
    std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o755)).unwrap();
    git(&c, &["remote", "set-url", "origin", &format!("ssh://x{}", h.display())]);
    git(&c, &["config", "core.sshCommand", ssh.to_str().unwrap()]);
    git(&c, &["config", "ssh.variant", "ssh"]);
    refused(&c, &RENT, "abo does not know whether \"Book Rent\" is in the books");
    std::fs::remove_file(&down).unwrap();
    let said = ok(&c, &["give-up"]);
    assert!(said.contains("\"Book Rent\" is made") && !said.contains("not in the books"), "{said}");
    assert_eq!(ok(&c, &["give-up"]).trim(), "No change waits.");
    assert_eq!(rents(&h), 1);
}

/// A home that hung as a change was pushed: no signal but SIGKILL ended
/// abo. Ctrl-C ends the wait, and abo says the home cannot be read now, and
/// that the change waits.
#[cfg(unix)]
#[test]
fn ctrl_c_ends_a_wait_for_the_home() {
    use std::os::unix::fs::PermissionsExt as _;
    let h = bare_home(&books("r30-hung", &["--vat", "none"]));
    let c = clone_of(&h, "c", false);
    let (ssh, hung) = (h.with_extension("ssh"), h.with_extension("hung"));
    std::fs::write(&ssh, format!("#!/bin/bash\nc=\"${{@: -1}}\"\ncase \"$c\" in *receive-pack*) touch '{}'; sleep 60; exit 255;; esac\neval \"$c\"\n", hung.display())).unwrap();
    std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o755)).unwrap();
    git(&c, &["remote", "set-url", "origin", &format!("ssh://x{}", h.display())]);
    git(&c, &["config", "core.sshCommand", ssh.to_str().unwrap()]);
    git(&c, &["config", "ssh.variant", "ssh"]);
    let child = Command::new(env!("CARGO_BIN_EXE_abo")).args(RENT).current_dir(&c).env("ABO_TODAY", TODAY).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let begun = std::time::Instant::now();
    while !hung.exists() {
        assert!(begun.elapsed().as_secs() < 30, "the push never began");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let sent = std::time::Instant::now();
    assert!(Command::new("kill").args(["-INT", &child.id().to_string()]).status().unwrap().success());
    let o = child.wait_with_output().unwrap();
    let said = err(&o);
    assert!(sent.elapsed().as_secs() < 10 && !o.status.success(), "{said}");
    assert!(said.contains("cannot be read now") && said.contains("Do not give it again"), "{said}");
}

/// A bill booked already, retyped with a slip in an account: offered to
/// declare the account as typed, and not the bill with the slip mended,
/// which N8 refuses still; that one taken, the bill was booked twice. An
/// offer refused still is shown beside one taken.
#[test]
fn an_offer_refused_still_is_shown_beside_one_taken() {
    let dir = books("r30-offers", &["--vat", "none"]);
    let bill = |at: &str| abo(&dir, &["bill", "--date", "2027-01-01", "--desc", "Rent", "Expenses:General 100", at]);
    assert!(bill("Liabilities:Payable").status.success());
    let said = err(&bill("Liabilities:Payabl"));
    assert!(said.contains("abo account add Liabilities:Payabl") && said.contains("'Liabilities:Payable  -100 EUR'`, which is refused still:\n    N8"), "{said}");
}

/// A file of abo's with its last newline taken out was named at a line past
/// its end (`problems_name_lines_that_are_there`): it is named at its last.
#[test]
fn a_difference_past_the_end_names_the_last_line() {
    let dir = books("r30-last-line", &["--vat", "none"]);
    let main = read(&dir, "journal/main.journal");
    std::fs::write(dir.join("journal/main.journal"), main.trim_end_matches('\n')).unwrap();
    let n = main.lines().count();
    let said = checked(&dir);
    assert!(said.contains(&format!("journal/main.journal:{n}: not as the books hold it")), "{said}");
}

// Round 31.

/// A spend dated before the entry that put the holding there was booked:
/// the holding was settled as booked, not by day, and stood below nought on
/// the days between. A holding is what its entries come to by day (I-E5,
/// on every day); a backdated entry is settled on what was held on its day,
/// and refused where a later entry took what it would take.
#[test]
fn a_holding_keeps_to_its_side_on_every_day() {
    let dir = books("r31-days", &["--vat", "none"]);
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["price", "add", "2027-01-01", "USD", "1.00", "EUR"]);
    for a in ["Assets:A", "Assets:B", "Expenses:X"] {
        ok(&dir, &["account", "add", a]);
    }
    ok(&dir, &["post", "--date", "2027-03-01", "--desc", "Buy", "Assets:A 10 USD @@ 9 EUR", "Assets:Bank"]);
    refused(&dir, &["post", "--date", "2027-02-01", "--desc", "Early", "Expenses:X 10 USD", "Assets:A -10 USD"], "Assets:A holds -10.00 USD on 2027-02-01");
    // Spent on its day and after: what a backdated spend would take is gone.
    ok(&dir, &["post", "--date", "2027-03-05", "--desc", "Spend", "Expenses:X 10 USD", "Assets:A -10 USD"]);
    ok(&dir, &["post", "--date", "2027-03-02", "--desc", "In", "Assets:B 5 USD @@ 4 EUR", "Assets:Bank"]);
    refused(&dir, &["post", "--date", "2027-03-03", "--desc", "Also", "Expenses:X 4 USD", "Assets:A -4 USD"], "Assets:A holds -4.00 USD on 2027-03-05");
    // One that takes nothing a later one took is booked, at its day's lots.
    ok(&dir, &["post", "--date", "2027-03-03", "--desc", "Part", "Expenses:X 2 USD", "Assets:B -2 USD"]);
    ok(&dir, &["check"]);
}

/// An entry that put lots in a holding and took from them too, reverted,
/// left a gain: the reversal took the lots given back in day order, not the
/// one its entry put in. It takes the very lots, and leaves nothing.
#[test]
fn a_reversal_of_an_entry_that_adds_and_takes_leaves_nothing() {
    for method in ["fifo", "average"] {
        let dir = books(&format!("r31-revert-{method}"), &["--vat", "none"]);
        if method == "average" {
            ok(&dir, &["config", "set", "company.cost_method", method]);
        }
        ok(&dir, &["commodity", "add", "USD", "2"]);
        ok(&dir, &["price", "add", "2027-01-01", "USD", "0.95", "EUR"]);
        for a in ["Assets:W", "Expenses:X"] {
            ok(&dir, &["account", "add", a]);
        }
        ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Buy", "Assets:W 100 USD @@ 90 EUR", "Assets:Bank"]);
        let before = ok(&dir, &["balance", "--cost", "Assets:W"]);
        ok(&dir, &["post", "--date", "2027-03-06", "--desc", "X", "Assets:W -130 USD", "Assets:W 50 USD @@ 50 EUR", "Assets:Bank -50", "Expenses:X 130 USD"]);
        let v = ok(&dir, &["revert", "2", "--date", "2027-03-07"]);
        assert_eq!(ok(&dir, &["balance", "--cost", "Assets:W"]), before, "{method}: {v}");
        assert_eq!(exchange_differences(&dir).0, None, "{method}");
    }
}

/// Two people changed a partner at once, one the name, one the address: the
/// change of the address wrote the name back as it had read it. Each is a
/// field of its own, and what was not typed is no part of the change.
#[test]
fn a_partners_name_and_address_are_changed_apart() {
    let dir = books("r31-partner", &[]);
    ok(&dir, &["partner", "add", "nord", "--name", "Nord AG", "--address", "Street 1", "--address", "Town"]);
    let line = |dir: &Path| read(dir, "abo.log").lines().last().unwrap().to_string();
    ok(&dir, &["partner", "edit", "nord", "--address", "Street 2"]);
    assert!(line(&dir).contains("--address=Street 2") && !line(&dir).contains("--name"), "{}", line(&dir));
    ok(&dir, &["partner", "edit", "nord", "--name", "Nord SE"]);
    assert!(line(&dir).contains("--name=Nord SE") && !line(&dir).contains("--address"), "{}", line(&dir));
    let p = read(&dir, "partners.toml");
    assert!(p.contains("Nord SE") && p.contains("Street 2") && !p.contains("Street 1") && !p.contains("Town"), "{p}");
    ok(&dir, &["partner", "edit", "nord", "--address="]);
    assert!(!read(&dir, "partners.toml").contains("Street 2"));
    ok(&dir, &["check"]);
}

/// A bill in a commodity not declared was refused for I-A2 too, of the
/// payable, whose account in that commodity is known only once it is one.
#[test]
fn a_commodity_not_declared_is_said_alone() {
    let dir = books("r31-ia2", &["--vat", "none"]);
    ok(&dir, &["bill", "--desc", "A", "Expenses:General 5", "Liabilities:Payable"]);
    let said = refused(&dir, &["bill", "--desc", "Hosting", "Expenses:General 100 USD", "Liabilities:Payable"], "I-A1");
    assert!(!said.contains("I-A2"), "{said}");
}

/// `abo undo` in a clone behind its home was read on the books as last
/// fetched: it takes back what is last at the home.
#[test]
fn undo_takes_back_the_homes_last_change() {
    let h = bare_home(&books("r31-undo", &["--vat", "none"]));
    let (a, b) = (clone_of(&h, "a", false), clone_of(&h, "b", false));
    ok(&a, &["post", "--desc", "Of A", "Expenses:General 1", "Assets:Bank"]);
    ok(&b, &["post", "--desc", "Of B", "Expenses:General 2", "Assets:Bank"]);
    assert!(ok(&a, &["undo"]).contains("Took back: Book Of B"));
}

/// A payment reverted on 1 May could be paid again on 3 March, and the bank
/// held the invoice twice in April: what a reversal gives back is there from
/// its day on (I-P2, I-R1).
#[test]
fn nothing_is_paid_or_reverted_before_the_reversal_it_waits_for() {
    let dir = books("days-debt", &["--vat", "none"]);
    ok(&dir, &["bill", "--date", "2027-03-01", "--desc", "Pens", "Expenses:General 100", "Liabilities:Payable"]);
    ok(&dir, &["pay", "1", "--date", "2027-03-02"]);
    ok(&dir, &["revert", "2", "--date", "2027-05-01"]);
    let said = refused(&dir, &["pay", "1", "--date", "2027-03-03"], "I-P2");
    assert!(said.contains("on 2027-03-03 ") && said.contains("entry 3 gives back what was paid only on 2027-05-01"), "{said}");
    ok(&dir, &["pay", "1", "--date", "2027-05-01"]);

    ok(&dir, &["post", "--date", "2027-03-01", "--desc", "Tea", "Expenses:General 5", "Assets:Bank"]);
    ok(&dir, &["revert", "5", "--date", "2027-03-02"]);
    ok(&dir, &["revert", "6", "--date", "2027-05-01"]);
    let said = refused(&dir, &["revert", "5", "--date", "2027-03-03"], "I-R1");
    assert!(said.contains("entry 6, which reverts it, is itself reverted only on 2027-05-01"), "{said}");
    ok(&dir, &["revert", "5", "--date", "2027-05-01"]);
    ok(&dir, &["check"]);
}

/// A credit took back no VAT of a bill whose VAT account had moved since; it
/// goes where the account went (N3, N15).
#[test]
fn a_credit_takes_back_vat_through_a_move() {
    let dir = books("move-vat", &[]);
    let vat = |dir: &Path, k: &str| read(dir, "abo.toml").lines().find_map(|l| l.strip_prefix(k).map(|v| v.trim_matches([' ', '=', '"']).to_string())).unwrap();
    let input = vat(&dir, "input");
    ok(&dir, &["bill", "--date", "2027-03-01", "--desc", "Rent", "Expenses:General 100", &format!("{input} 10"), "Liabilities:Payable"]);
    // A credit before the move, and one after: the two take back all of it.
    ok(&dir, &["write-off", "1", "--credit", "--to", "Expenses:General", "--amount", "55", "--date", "2027-03-02"]);
    ok(&dir, &["account", "move", "--date", "2027-03-05", &input, "Assets:Tax:Input"]);
    assert_eq!(vat(&dir, "input"), "Assets:Tax:Input");
    ok(&dir, &["write-off", "1", "--credit", "--to", "Expenses:General", "--amount", "22", "--date", "2027-03-06"]);
    assert!(ok(&dir, &["balance", "Assets:Tax:Input"]).contains("3.00"));
    ok(&dir, &["write-off", "1", "--credit", "--to", "Expenses:General", "--date", "2027-03-07"]);
    for a in ["Assets:Tax:Input", "Expenses:General"] {
        let left = ok(&dir, &["balance", a]);
        assert!(!left.chars().any(|c| ('1'..='9').contains(&c)), "{a}: {left}");
    }
    ok(&dir, &["check"]);
}

/// What a bill booked as VAT was told by the settings of the day it was
/// credited: under another method, or with another input account named, the
/// credit took none back (§2.3, N3).
#[test]
fn a_credit_takes_back_vat_whatever_the_settings_are_now() {
    let settings: [&[&str]; 2] = [&["config", "set", "vat", r#"{ method = "flat", rate = "6.5", account = "Liabilities:VAT:Flat" }"#], &["config", "set", "vat.input", "Assets:VAT2:Input"]];
    for (i, set) in settings.into_iter().enumerate() {
        let dir = books(&format!("then-vat-{i}"), &[]);
        let input = read(&dir, "abo.toml").lines().find_map(|l| l.strip_prefix("input = ").map(|v| v.trim_matches('"').to_string())).unwrap();
        ok(&dir, &["bill", "--date", "2027-03-01", "--desc", "Rent", "Expenses:General 100", &format!("{input} 10"), "Liabilities:Payable"]);
        ok(&dir, &["account", "add", "Liabilities:VAT:Flat"]);
        ok(&dir, &["account", "add", "Assets:VAT2:Input"]);
        ok(&dir, set);
        let c = entry(&dir, &["write-off", "1", "--credit", "--to", "Expenses:General", "--amount", "55", "--date", "2027-03-06"]);
        assert!(ok(&dir, &["balance", &input]).contains(" 5.00 EUR"), "{set:?}");
        // A credit reverted, the VAT is there again; and made again, gone.
        ok(&dir, &["revert", &c, "--date", "2027-03-07"]);
        assert!(ok(&dir, &["balance", &input]).contains(" 10.00 EUR"), "{set:?}");
        ok(&dir, &["write-off", "1", "--credit", "--to", "Expenses:General", "--date", "2027-03-08"]);
        assert!(ok(&dir, &["balance", &input, "Expenses:General"]).trim_end().ends_with(" 0.00 EUR"), "{set:?}");
        ok(&dir, &["check"]);
    }
}

/// Credits too small to take back a cent of VAT were not counted as credits:
/// those of the whole left 0.01 of it (N3).
#[test]
fn small_credits_add_up_to_all_the_vat() {
    let dir = books("small-credits", &[]);
    let input = read(&dir, "abo.toml").lines().find_map(|l| l.strip_prefix("input = ").map(|v| v.trim_matches('"').to_string())).unwrap();
    ok(&dir, &["bill", "--date", "2027-03-01", "--desc", "Rent", "Expenses:General 100", &format!("{input} 10"), "Liabilities:Payable"]);
    for _ in 0..3 {
        ok(&dir, &["write-off", "1", "--credit", "--to", "Expenses:General", "--amount", "0.04", "--date", "2027-03-02"]);
    }
    ok(&dir, &["write-off", "1", "--credit", "--to", "Expenses:General", "--date", "2027-03-03"]);
    for a in [input.as_str(), "Expenses:General"] {
        let left = ok(&dir, &["balance", a]);
        assert!(!left.chars().any(|c| ('1'..='9').contains(&c)), "{a}: {left}");
    }
}

/// Books an abo wrote before entries said which of their postings are VAT:
/// the log says neither, and `.abo/` keeps a state without them. Both are
/// read, from the settings of each entry's own line (§5.4).
#[test]
fn books_that_do_not_say_what_is_vat_are_read() {
    let dir = books("older-vat", &[]);
    let input = read(&dir, "abo.toml").lines().find_map(|l| l.strip_prefix("input = ").map(|v| v.trim_matches('"').to_string())).unwrap();
    ok(&dir, &["bill", "--date", "2027-03-01", "--desc", "Rent", "Expenses:General 100", &format!("{input} 10"), "Liabilities:Payable"]);
    ok(&dir, &["write-off", "1", "--credit", "--to", "Expenses:General", "--amount", "0.04", "--date", "2027-03-02"]);
    ok(&dir, &["account", "add", "Assets:VAT2:Input"]);
    ok(&dir, &["config", "set", "vat.input", "Assets:VAT2:Input"]);
    // The state as it is, and the one read of the log with neither said.
    let log = read(&dir, "abo.log");
    let bare = log.replace(r#","vat":[1]"#, "").replace(r#","vat":[]"#, "").replace(r#""credit":true,"#, "");
    assert!(bare != log && !bare.contains(r#""vat":["#) && !bare.contains(r#""credit":"#), "{bare}");
    // Each line holds the hash of the one above, as that abo wrote it.
    let mut above: Option<String> = None;
    let bare: String = bare
        .lines()
        .map(|l| {
            let mut f: Vec<String> = l.split('\t').map(String::from).collect();
            f[4] = above.as_ref().map_or("-".into(), |a| abo::log::hash(a));
            let l = f.join("\t");
            above = Some(l.clone());
            l + "\n"
        })
        .collect();
    let (now, before) = (abo::log::Replayed::of(&log).unwrap(), abo::log::Replayed::of(&bare).unwrap());
    assert_eq!(now.now, before.now);
    // The state kept without them.
    let state = dir.join(".abo/state.json");
    let kept = std::fs::read_to_string(&state).unwrap();
    std::fs::write(&state, kept.replace(r#","vat":[1]"#, "").replace(r#","vat":[]"#, "").replace(r#""credit":true,"#, "")).unwrap();
    ok(&dir, &["check"]);
    ok(&dir, &["write-off", "1", "--credit", "--to", "Expenses:General", "--date", "2027-03-03"]);
    assert!(ok(&dir, &["balance", &input, "Expenses:General"]).trim_end().ends_with(" 0.00 EUR"));
}

/// abo with `script` as `tool`, first on PATH, which writes its process id
/// to `pid` and hangs; abo is then stopped by SIGTERM. The hanging program's
/// id, and what abo said.
#[cfg(unix)]
fn stopped_while(dir: &Path, tool: &str, script: &str, args: &[&str]) -> (String, Output) {
    use std::os::unix::fs::PermissionsExt as _;
    let (bin, pid) = (dir.with_extension("hang"), dir.with_extension("pid"));
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join(tool), format!("#!/bin/bash\nPATH=\"${{PATH#*:}}\"\nhang() {{ echo $$ > '{0}~'; mv '{0}~' '{0}'; exec sleep 60; }}\n{script}\nexec {tool} \"$@\"\n", pid.display())).unwrap();
    std::fs::set_permissions(bin.join(tool), std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    let c = Command::new(env!("CARGO_BIN_EXE_abo")).args(args).current_dir(dir).env("ABO_TODAY", TODAY).env("PATH", path).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let began = std::time::Instant::now();
    while !pid.exists() {
        assert!(began.elapsed().as_secs() < 30, "{tool} never ran");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(Command::new("kill").arg(c.id().to_string()).status().unwrap().success());
    let o = c.wait_with_output().unwrap();
    assert!(began.elapsed().as_secs() < 45, "abo waited for {tool}");
    (std::fs::read_to_string(pid).unwrap().trim().to_string(), o)
}

/// Whether a process of this id runs.
#[cfg(unix)]
fn runs(pid: &str) -> bool {
    Command::new("kill").args(["-0", pid]).stderr(Stdio::null()).status().unwrap().success()
}

/// abo stopped while typst wrote a PDF left typst running, and its half-
/// written file beside the one asked for (abo's swarm round 31).
#[cfg(unix)]
#[test]
fn stopped_abo_leaves_no_typst_and_no_part_of_a_file() {
    let dir = books("r31-typst", &[]);
    let out = dir.with_extension("out");
    std::fs::create_dir_all(&out).unwrap();
    let script = r#"if [ "$1" = compile ]; then echo half > "${@: -1}"; hang; fi"#;
    let pdf = out.join("p.pdf");
    let (pid, o) = stopped_while(&dir, "typst", script, &["invoice", "--to", "C", "--item", "1|100|x", "--date", "2026-03-01", "--preview", pdf.to_str().unwrap()]);
    assert!(!o.status.success() && !runs(&pid), "{}", err(&o));
    let left: Vec<_> = std::fs::read_dir(&out).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert!(left.is_empty(), "{left:?}");
    ok(&dir, &["check"]);
}

/// abo stopped while it fetched from the home left the fetch running.
#[cfg(unix)]
#[test]
fn stopped_abo_leaves_no_fetch() {
    let h = bare_home(&books("r31-fetch", &["--vat", "none"]));
    let c = clone_of(&h, "c", false);
    let (pid, o) = stopped_while(&c, "git", r#"for a in "$@"; do [ "$a" = fetch ] && hang; done"#, &RENT);
    assert!(!o.status.success() && !runs(&pid), "{}", err(&o));
    assert_eq!(rents(&h), 0);
    ok(&c, &RENT);
    assert_eq!(rents(&h), 1);
}

/// A refusal in a clone behind its home says the books changed under it, and
/// so does a restore that brought commits in.
#[cfg(unix)]
#[test]
fn what_the_home_brought_is_said() {
    let h = bare_home(&books("r31-behind", &["--vat", "none"]));
    let (a, b) = (clone_of(&h, "a", false), clone_of(&h, "b", false));
    post(&a, "Ink");
    let said = refused(&b, &["pay", "7", "--from", "Assets:Bank"], "behind their home by 1 change");
    assert!(said.contains("Book Ink"), "{said}");
    post(&a, "Pens");
    let o = abo(&b, &["restore"]);
    let said = String::from_utf8_lossy(&o.stdout).into_owned() + &err(&o);
    assert!(o.status.success() && said.contains("behind their home by 1 change") && said.contains("Book Pens"), "{said}");
}

/// What rounds 25 to 31 left rough: each is refused, or said, in its words.
#[test]
fn what_was_left_rough_is_said() {
    let dir = books("r31-rough", &[]);
    refused(&dir, &["config", "set", "vat", "none"], "method = \"none\"");
    refused(&dir, &["config", "set", "vat.method", "flat"], "is set with all it needs");
    ok(&dir, &["commodity", "add", "USD", "2"]);
    ok(&dir, &["price", "add", "2027-01-01", "USD", "0.9 EUR"]);
    ok(&dir, &["post", "--date", "2027-03-01", "--desc", "Dollars", "Assets:Bank 5 USD", "Equity:Opening"]);
    ok(&dir, &["post", "--date", "2027-03-01", "--desc", "Euros", "Assets:Bank 5 EUR", "Equity:Opening"]);
    let said = ok(&dir, &["reconcile", "Assets:Bank"]);
    assert!(said.contains("The account holds USD too"), "{said}");
    ok(&dir, &["partner", "add", "nord", "--name", "Nord AG"]);
    refused(&dir, &["agreement", "add", "host", "--partner", "nord", "--from", "2027-01-01", "--template", "due_days=soon"], "not a whole number of days");
    ok(&dir, &["agreement", "add", "host", "--partner", "nord", "--from", "2027-01-01", "--template", "due_days=30"]);
    let o = abo(&dir, &["invoice", "--agreement", "host", "--item", "1|100|Work", "--date", "2027-03-01"]);
    assert!(o.status.success() || err(&o).contains("--partner nord"), "{}", err(&o));
    // Ended, no version of it is in force.
    ok(&dir, &["agreement", "terminate", "host", "--until", "2027-05-31"]);
    let said = ok(&dir, &["agreement", "show", "host"]);
    assert!(said.contains("terminated") && !said.contains("in force"), "{said}");
    // One of a kind of document, put there by hand.
    std::fs::create_dir_all(dir.join("bills")).unwrap();
    std::fs::write(dir.join("bills/stray.pdf"), "%PDF-1.4").unwrap();
    let said = checked(&dir);
    assert!(said.contains("bills/stray.pdf: not in the books"), "{said}");
    // The commit's message is given to git by its input, not as an argument,
    // which a system bounds.
    let long = "a".repeat(120_000);
    ok(&dir, &["post", "--date", "2027-03-02", "--desc", &long, "Expenses:General 1", "Assets:Bank"]);
    assert!(ok(&dir, &["log"]).contains("aaaa"));
}

/// The receivable is an account over its commodities, not one of them.
#[test]
fn an_account_in_one_commodity_is_not_the_receivable() {
    let dir = books("r31-one", &["--vat", "none"]);
    invoice(&dir, "2026-0001", "2026-03-01", "100");
    refused(&dir, &["config", "set", "invoice.receivable", "Assets:Receivable:EUR"], "name Assets:Receivable");
}

/// A debt settled by credits alone is credited, not written off, and the
/// credit is answered as one.
#[test]
fn a_bill_credited_whole_is_credited() {
    let dir = books("r31-credited", &["--vat", "none"]);
    let bill = |d: &str, of: &str| entry(&dir, &["bill", "--date", "2027-03-01", "--desc", d, of, "Liabilities:Payable"]);
    let (a, b) = (bill("Rent", "Expenses:General 100"), bill("Host", "Expenses:General 90"));
    let said = ok(&dir, &["write-off", &a, "--credit", "--to", "Expenses:General", "--date", "2027-03-02"]);
    assert!(said.contains("Credited") && !said.contains("Wrote off"), "{said}");
    ok(&dir, &["account", "add", "Income:Forgiven"]);
    let said = ok(&dir, &["write-off", &b, "--to", "Income:Forgiven", "--date", "2027-03-02"]);
    assert!(said.contains("Wrote off"), "{said}");
    let said = ok(&dir, &["bills"]);
    let of = |d: &str| said.lines().find(|l| l.contains(d)).unwrap().to_string();
    assert!(of("Rent").contains("credited") && of("Host").contains("written off"), "{said}");
    refused(&dir, &["write-off", &a, "--to", "Income:Forgiven"], "credited already");
}

/// An account goes by a name it had before wherever one is typed: in a
/// query, a part of one too; in the hand journal; at a statement.
#[test]
fn an_old_name_is_known_wherever_one_is_typed() {
    let dir = books("old-names", &["--vat", "none"]);
    ok(&dir, &["post", "--date", "2027-03-01", "--desc", "Tea", "Expenses:General 7", "Assets:Bank"]);
    ok(&dir, &["account", "move", "--date", "2027-04-01", "Expenses:General", "Expenses:Office", "Assets:Bank", "Assets:Giro"]);
    for q in ["General", "Expenses:Gen", "acct:general", "Expenses:General"] {
        let said = ok(&dir, &["balance", q]);
        assert!(said.contains("7.00 EUR  Expenses:Office") && !said.contains("Giro"), "{q}: {said}");
        assert!(ok(&dir, &["register", q]).contains("Tea"), "{q}");
    }
    let said = ok(&dir, &["balance", "not:General"]);
    assert!(said.contains("Assets:Giro") && !said.contains("Expenses:Office"), "{said}");
    // The value of a flag, and a term of something else, are no account's.
    assert!(ok(&dir, &["balance", "desc:General"]).trim().starts_with("----"));
    assert!(ok(&dir, &["entries", "general"]).contains("Tea"));
    assert!(ok(&dir, &["reconcile", "Assets:Bank"]).contains("Assets:Giro at"));
    refused(&dir, &["account", "remove", "Expenses:General"], "is what Expenses:Office was called before");
    std::fs::write(dir.join("journal/hand.journal"), "2027-03-01 Tea\n    Expenses:General  7 EUR\n    Assets:Bank\n").unwrap();
    let said = checked(&dir);
    assert!(said.contains("hold it already, as entry 1"), "{said}");
}

/// An account that debts or input VAT were booked to stays one no money
/// moves through once the configuration names another for them: what
/// customers owe was counted as money, and offered to pay from.
#[test]
fn where_debts_and_vat_were_is_no_money_after_the_settings_change() {
    let dir = books("was-receivable", &["--vat-input", "Assets:VAT:Input", "--vat-output", "Liabilities:VAT:Output"]);
    ok(&dir, &["invoice", "--to", "C", "--item", "1|100|x", "--date", "2027-03-01"]);
    ok(&dir, &["bill", "--date", "2027-03-01", "--desc", "Host", "Expenses:General 50", "Assets:VAT:Input 5", "Liabilities:Payable"]);
    for a in ["Assets:Debtors", "Assets:VAT2", "Liabilities:VAT2"] {
        ok(&dir, &["account", "add", a]);
    }
    ok(&dir, &["config", "set", "invoice.receivable", "Assets:Debtors"]);
    ok(&dir, &["config", "set", "vat", "{ method = \"effective\", input = \"Assets:VAT2\", output = \"Liabilities:VAT2\" }"]);
    for a in ["Assets:Receivable", "Assets:VAT:Input"] {
        let said = refused(&dir, &["pay", "2", "--from", a, "--date", "2027-03-02"], a);
        assert!(said.contains("N4"), "{said}");
    }
    let b = abo::store::Store::open(&dir).unwrap().books;
    let money = b.money();
    assert!(money("Assets:Bank") && !["Assets:Receivable", "Assets:Receivable:EUR", "Assets:VAT:Input", "Assets:VAT2", "Assets:Debtors"].iter().any(|a| money(a)));
}

/// An account moved there and back, or an agreement's template naming one
/// moved: each is said once, by the account's name now.
#[test]
fn a_name_left_twice_is_said_once() {
    let dir = books("left-twice", &["--vat", "none"]);
    ok(&dir, &["partner", "add", "nord", "--name", "Nord AG"]);
    ok(&dir, &["agreement", "add", "host", "--partner", "nord", "--from", "2027-01-01", "--template", "income=Income:Sales"]);
    ok(&dir, &["post", "--date", "2027-01-05", "--desc", "Tea", "Expenses:General 7", "Assets:Bank"]);
    ok(&dir, &["record", "--account", "Assets:Bank", "--date", "2027-01-31", "--balance", "-7", "1.1"]);
    for (day, from, to) in [("2027-02-01", "Assets:Bank", "Assets:Giro"), ("2027-02-02", "Assets:Giro", "Assets:Bank"), ("2027-02-03", "Assets:Bank", "Assets:Konto"), ("2027-02-03", "Income:Sales", "Income:Work")] {
        ok(&dir, &["account", "move", "--date", day, from, to]);
    }
    let said = refused(&dir, &["account", "add", "Assets:Bank"], "until 2027-02-03");
    assert_eq!(said.matches("I-A4").count(), 1, "{said}");
    assert!(ok(&dir, &["agreement", "show", "host"]).contains("income: Income:Work"));
    assert!(ok(&dir, &["unrecord", "--account", "Assets:Bank"]).contains("statement of Assets:Konto"));
}

/// Something of another kind where the books keep a template was said in the
/// system's words, without its path.
#[test]
fn a_template_that_is_no_file_is_named() {
    let dir = books("template-kind", &["--vat", "none"]);
    let one = ["invoice", "--to", "C", "--item", "1|100|x", "--date", "2027-03-01"];
    std::fs::write(dir.join("templates"), "x").unwrap();
    refused(&dir, &one, "templates is a file");
    std::fs::remove_file(dir.join("templates")).unwrap();
    std::fs::create_dir_all(dir.join("templates/invoice.typ")).unwrap();
    refused(&dir, &one, "templates/invoice.typ is a directory");
    std::fs::remove_dir(dir.join("templates/invoice.typ")).unwrap();
    invoice(&dir, "2027-0001", "2027-03-01", "100");
}

/// `abo check` in a clone behind its home named each file its home had
/// changed as missing, or edited by hand, where nobody had touched one; one
/// that is edited is named still.
#[cfg(unix)]
#[test]
fn a_clone_behind_has_no_files_changed_by_hand() {
    let h = bare_home(&books("check-behind", &["--vat", "none"]));
    let (a, b) = (clone_of(&h, "a", false), clone_of(&h, "b", false));
    post(&a, "Ink");
    let said = checked(&b);
    assert!(said.contains("behind their home") && !said.contains("not as the books hold it") && !said.contains("missing on disk"), "{said}");
    std::fs::write(b.join("journal/accounts.journal"), "mine\n").unwrap();
    std::fs::remove_file(b.join("journal/main.journal")).unwrap();
    let said = checked(&b);
    assert!(said.contains("journal/accounts.journal:1: not as the books hold it") && said.contains("journal/main.journal: missing on disk") && !said.contains("abo.log"), "{said}");
}
