//! The commands, as properties: the binary, run on plans of operations,
//! does what the model does (MODEL.md §5) and nothing else; and whatever it
//! is given, it answers in words.
// Only the tests use some of this; another crate's, by testkit, use the rest.
#![cfg_attr(not(test), allow(dead_code, unused_imports))]

use crate::model::tests::{self as mt, Draw, Step};
use crate::model::{self, Books, Date, Op};
use crate::store;
use proptest::collection::vec;
use proptest::prelude::*;
use proptest_arbitrary_interop::arb;
use rust_decimal::Decimal;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use test_strategy::{proptest, Arbitrary};

/// `n` cases, or ABO_CLI_CASES: each case runs the binary, often many
/// times, so PROPTEST_CASES, sized for the model, is not taken here.
fn cases(n: u32) -> ProptestConfig {
    let mut c = ProptestConfig::with_cases(std::env::var("ABO_CLI_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(n));
    // No seeds are saved: proptest runs each saved for a file in every test
    // of it, not only in the one it failed, and a seed means another input
    // once a strategy changes. A failure prints its input, to be made a
    // regression test.
    c.failure_persistence = None;
    c
}

/// Any text an argument can be: anything but a NUL, which no argument holds.
pub fn arg_text() -> impl Strategy<Value = String> {
    arb::<String>().prop_map(|s| s.replace('\0', ""))
}

/// The binary beside this test, built from the source as it is now:
/// `cargo test --bin abo` builds the tests alone, so a binary older than
/// `src/` is built again here, once, before any test runs it.
pub fn exe() -> PathBuf {
    static BUILT: std::sync::OnceLock<Result<PathBuf, String>> = std::sync::OnceLock::new();
    BUILT.get_or_init(build).clone().unwrap_or_else(|e| panic!("{e}"))
}

fn build() -> Result<PathBuf, String> {
    let me = std::env::current_exe().unwrap();
    // target/<profile>/deps/<this test>, or deeper in cargo's newer layout,
    // target/<profile>/build/abo/<hash>/…: the binary is in target/<profile> in both.
    let profile = me.ancestors().find(|p| p.file_name().is_some_and(|n| n == "release" || n == "debug")).unwrap();
    let abo = profile.join(format!("abo{}", std::env::consts::EXE_SUFFIX));
    let at = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    // Files compiled into the tests alone do not make the binary stale.
    let newest = || walk(&src).iter().filter(|p| !p.to_string_lossy().ends_with("tests.rs") && !p.ends_with("suggested.rs")).filter_map(|p| at(p)).max();
    if at(&abo) >= newest() {
        return Ok(abo);
    }
    // Where and as this test was built, so the binary lands beside it.
    let mut c = Command::new(env!("CARGO"));
    c.args(["build", "--quiet", "--bin", "abo", "--manifest-path", concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml"), "--target-dir"]);
    c.arg(profile.parent().unwrap());
    if profile.file_name().is_some_and(|n| n == "release") {
        c.arg("--release");
    }
    let ok = c.status().map_err(|e| format!("cargo build: {e}"))?.success();
    if !ok || at(&abo) < newest() {
        return Err(format!("{} is older than src/, and cargo build did not build it again: run it yourself", abo.display()));
    }
    Ok(abo)
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir).into_iter().flatten().flatten().flat_map(|e| if e.path().is_dir() { walk(&e.path()) } else { vec![e.path()] }).collect()
}

/// A directory of its own, gone with the value.
pub struct Dir(pub PathBuf);

impl Dir {
    pub fn new() -> Dir {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let d = std::env::temp_dir().join(format!("abo-cli-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub struct Out {
    pub ok: bool,
    pub code: Option<i32>,
    pub json: Option<serde_json::Value>,
    pub stderr: String,
}

/// `abo --json ARGS` in `dir`, on `today`.
pub fn abo(dir: &Path, today: Date, args: &[String]) -> Out {
    abo_env(dir, today, args, &[])
}

/// `abo`, with `env` besides.
pub fn abo_env(dir: &Path, today: Date, args: &[String], env: &[(&str, String)]) -> Out {
    let o = Command::new(exe())
        .envs(env.iter().map(|(k, v)| (k, v)))
        .arg("--json")
        .args(args)
        .current_dir(dir)
        .env("ABO_TODAY", today.to_string())
        .env("GIT_AUTHOR_NAME", "abo test")
        .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
        .env("GIT_COMMITTER_NAME", "abo test")
        .env("GIT_COMMITTER_EMAIL", "test@example.invalid")
        .output()
        .unwrap();
    Out { ok: o.status.success(), code: o.status.code(), json: serde_json::from_slice(&o.stdout).ok(), stderr: String::from_utf8_lossy(&o.stderr).into_owned() }
}

pub fn args(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

pub fn start() -> Date {
    "2025-12-01".parse().unwrap()
}

/// Books as `abo init` opens them, with what the model tests' plans name
/// declared by commands: the parent directory, and the books' own.
pub fn opened() -> (Dir, PathBuf) {
    // Made once a run, and copied: six commands for every case otherwise.
    // ponytail: a static is never dropped, so each run leaves these books
    // in the temp directory; sweep by pid, as tests/regressions.rs does, if
    // they pile up.
    static MADE: std::sync::OnceLock<(Dir, PathBuf)> = std::sync::OnceLock::new();
    let (_, made) = MADE.get_or_init(open);
    let parent = Dir::new();
    let books = parent.0.join("test-llc");
    std::fs::create_dir(&books).unwrap();
    copy_into(made, &books, &[]).unwrap();
    (parent, books)
}

fn open() -> (Dir, PathBuf) {
    let parent = Dir::new();
    let init = args(&[
        "init", "Test", "LLC", "--currency", "EUR", "--vat", "effective", "--vat-input", mt::INPUT, "--vat-output", mt::OUTPUT,
        "--sales-rate", "8.1", "--git-name", "abo test", "--git-email", "test@example.invalid",
        "--payment", r#"{ kind = "bank", iban = "CH93 0076 2011 6238 5295 7" }"#,
    ]);
    let books = parent.0.join("test-llc");
    std::fs::create_dir_all(&books).unwrap();
    let o = abo(&books, start(), &init);
    assert!(o.ok, "init: {}", o.stderr);
    for a in [
        &["account", "add", "Expenses:Hosting"][..],
        &["account", "add", "Expenses:Other"],
        &["commodity", "add", "USD", "2"],
        &["commodity", "add", "BTC", "8"],
        &["price", "add", "2025-12-01", "USD", "0.90", "EUR"],
    ] {
        let o = abo(&books, start(), &args(a));
        assert!(o.ok, "{a:?}: {}", o.stderr);
    }
    (parent, books)
}

fn amount(a: &model::Amount) -> String {
    format!("{} {}", a.quantity, a.commodity)
}

pub fn posting(p: &model::Posting) -> String {
    let mut s = format!("{}={}", p.account, amount(&p.amount));
    if let Some(c) = &p.cost {
        s += &format!(" @@ {} {}", c.quantity.abs(), c.commodity);
    }
    s
}

fn flag(name: &str, v: impl std::fmt::Display) -> String {
    format!("--{name}={v}")
}

/// What abo is told for `op`, and the op the model is to apply for it: the
/// same, but where the command decides a part itself — a document's hash and
/// its issuer's name in the path — as the command decides it. None where
/// the command refuses before the model is asked: an issuer with nothing to
/// name a file after.
fn command(op: &Op, m: &Books, src: &Path) -> (Vec<String>, Option<Op>) {
    match op {
        Op::File { sha256, date, name, ext, of } => {
            // A PDF's header, then what makes it this one; one file to each
            // document, so a logged `file` reads its own again.
            let bytes = [b"%PDF-1.4\n%%EOF\n".as_slice(), sha256.as_bytes()].concat();
            let path = src.join(format!("doc-{}.{ext}", &store::sha256(sha256.as_bytes())[..16]));
            std::fs::write(&path, &bytes).unwrap();
            let slug = crate::repo::slug(name);
            let model_op = (!slug.is_empty()).then(|| Op::File { sha256: store::sha256(&bytes), date: *date, name: slug, ext: ext.clone(), of: of.clone() });
            // Typed as a person would, the file named where it lies.
            let mut a = crate::command::argv(op, m);
            *a.last_mut().unwrap() = path.display().to_string();
            (a, model_op)
        }
        // With its PDF: a file of its own, whose hash the model op takes,
        // typed where `--document` names it.
        Op::External { document: Some((h, ext)), .. } | Op::Revert { document: Some((h, ext)), .. } => {
            let bytes = [b"%PDF-1.4\n%%EOF\n".as_slice(), h.as_bytes()].concat();
            let path = src.join(format!("pdf-{}.{ext}", &store::sha256(h.as_bytes())[..16]));
            std::fs::write(&path, &bytes).unwrap();
            let doc = Some((store::sha256(&bytes), ext.clone()));
            let model_op = match op.clone() {
                Op::External { date, description, postings, more, .. } => Op::External { date, description, postings, more, document: doc },
                Op::Revert { entry, date, number, .. } => Op::Revert { entry, date, number, document: doc },
                o => o,
            };
            let mut a = crate::command::argv(&model_op, m);
            for w in a.iter_mut().filter(|w| w.starts_with("--document=")) {
                *w = format!("--document={}", path.display());
            }
            (a, Some(model_op))
        }
        // Added through its questions: what is blank is what they offer.
        Op::OptionAdd { id, option } => (crate::command::argv(op, m), Some(Op::OptionAdd { id: id.clone(), option: offered(m, option.clone()) })),
        _ => (crate::command::argv(op, m), Some(op.clone())),
    }
}

/// An option as its questions make it: a blank label is the kind's own,
/// and a bank's blank holder the company.
pub fn offered(m: &Books, mut o: model::PayOption) -> model::PayOption {
    if o.label.trim().is_empty() {
        o.label = model::PayOption { kind: o.kind, network: o.network.clone(), ..Default::default() }.printed().label;
    }
    if o.kind == model::PayKind::Bank && o.holder.trim().is_empty() {
        o.holder = m.config.company.name.clone();
    }
    o
}

pub fn head(dir: &Path) -> String {
    crate::repo::git_in(dir, &["rev-parse", "HEAD"]).unwrap()
}

/// MODEL.md §5: run as commands, a plan does what the model does. After every
/// step, abo succeeds exactly when the model takes the operation; taken, the
/// files say the model's state, and every document and PDF is there with its
/// hash; refused, nothing on disk and no commit has changed, and the refusal
/// names the rules the model names. Undo gives back the state before the
/// last change, and undo again the state after it: an undo is a change, and
/// its undo a redo (§5.3). The log has a line for each change, naming its
/// commit.
#[proptest(cases(24))]
fn the_cli_is_the_model(#[strategy(vec(any::<Step>(), 1..30))] plan: Vec<Step>) {
    let (_parent, books) = opened();
    let src = Dir::new();
    // The state now, and the one before the last change; none before the
    // plan's first, as the setup's are not what this tests.
    let mut now = store::Store::open(&books).unwrap().books;
    let mut previous: Option<Books> = None;
    let mut today = start();
    let mut changes = store::lines(&books).len();
    for step in &plan {
        today = today.checked_add(jiff::Span::new().days(step.advance)).unwrap();
        let m = now.clone();
        let before = (head(&books), store::text_files(&books).unwrap());
        let Some(op) = mt::op(&step.draw, &m, today) else {
            let Some(p) = previous.take() else { continue };
            let o = abo(&books, today, &args(&["undo"]));
            match model::undo(&now, &p) {
                Ok(n) => {
                    prop_assert!(o.ok, "undo: {}", o.stderr);
                    previous = Some(std::mem::replace(&mut now, n));
                    changes += 1;
                }
                // An invoice issued is not taken back.
                Err(_) => {
                    prop_assert!(!o.ok, "an invoice issued was taken back");
                    previous = Some(p);
                }
            }
            prop_assert_eq!(store::text_files(&books).unwrap(), model::render(&now), "after undo");
            replays(&books).map_err(TestCaseError::fail)?;
            continue;
        };
        let (argv, model_op) = command(&op, &m, &src.0);
        if argv.iter().any(|a| a.contains('\0')) {
            continue;
        }
        let o = abo(&books, today, &argv);
        prop_assert!(o.json.is_some(), "{:?}: not JSON; {}", argv, o.stderr);
        let model_op = model_op.map(|op| match (&op, o.json.as_ref().and_then(|j| j["pdf"].as_str())) {
            (Op::Invoice { .. } | Op::Credit { .. }, Some(pdf)) => {
                let hash = store::sha256(&std::fs::read(books.join(pdf)).unwrap());
                match op {
                    Op::Invoice { date, customer, commodity, lines, rate, reason, reference, note, more, .. } => Op::Invoice { date, customer, commodity, lines, rate, reason, reference, note, pdf: hash, more },
                    Op::Credit { invoice, date, note, .. } => Op::Credit { invoice, date, note, pdf: hash },
                    other => other,
                }
            }
            _ => op,
        });
        let expected = model_op.as_ref().map(|op| model::apply(&m, op, today));
        match (o.ok, expected) {
            (true, Some(Ok(mut n))) => {
                let s = store::Store::open(&books).unwrap();
                // A comment added is signed with its commit's author and
                // date, which the store gives (MODEL.md §2.10).
                let author = crate::repo::git_in(&books, &["log", "-1", "--format=%an <%ae> %at"]).unwrap();
                for (id, c) in n.comments.iter_mut().filter(|(id, c)| c.by.is_none() && !m.comments.contains_key(*id)) {
                    c.by = s.books.comments.get(id).and_then(|c| c.by.clone());
                    prop_assert!(c.by.as_ref().is_some_and(|w| format!("{} {}", w.by(), w.time) == author.trim()), "{:?}: comment {} signed {:?}, its commit {}", argv, id, c.by, author);
                }
                prop_assert_eq!(store::text_files(&books).unwrap(), model::render(&n), "{:?}", argv);
                prop_assert_eq!(s.problems, vec![], "{:?}", argv);
                // A change that changes nothing makes no commit, for undo
                // to take back.
                if n != m {
                    prop_assert!(head(&books) != before.0, "{:?} changed the books and made no commit", argv);
                    replays(&books).map_err(|e| TestCaseError::fail(format!("{argv:?}: {e}")))?;
                    previous = Some(std::mem::replace(&mut now, n));
                    changes += 1;
                } else {
                    prop_assert_eq!(head(&books), before.0.clone(), "{:?} changed nothing and made a commit", argv);
                }
            }
            (false, Some(Err(v))) => {
                let theirs: BTreeSet<String> = o.json.as_ref().unwrap()["rules"].as_array().into_iter().flatten().filter_map(|r| r.as_str().map(String::from)).collect();
                let ours: BTreeSet<String> = v.iter().map(|v| v.code.to_string()).collect();
                // An option's questions may refuse an answer before the model
                // is asked, in their own words: the model refuses it too.
                let asked = matches!(op, Op::OptionAdd { .. }) && theirs.is_empty();
                // A date outside the years 1 to 9999 cannot be written
                // yyyy-mm-dd: it is refused as unreadable, before the model.
                let unreadable = theirs.is_empty() && model::tests::has_unwritable_date(&argv.join(" ")) && o.json.as_ref().is_some_and(|j| j["error"].as_str().is_some_and(|e| e.contains("yyyy-mm-dd")));
                let asked = asked || unreadable;
                prop_assert!(asked || theirs == ours, "{:?}: rules {:?} where the model {:?}: {}", argv, theirs, ours, o.stderr);
                prop_assert_eq!((head(&books), store::text_files(&books).unwrap()), before, "{:?} was refused and changed something", argv);
            }
            (false, None) => prop_assert_eq!((head(&books), store::text_files(&books).unwrap()), before),
            // A date outside the years 1 to 9999 is refused as unreadable
            // before the model is asked, whatever it would say.
            (false, Some(Ok(_))) if model::tests::has_unwritable_date(&argv.join(" ")) && o.json.as_ref().is_some_and(|j| j["error"].as_str().is_some_and(|e| e.contains("yyyy-mm-dd"))) => {
                prop_assert_eq!((head(&books), store::text_files(&books).unwrap()), before, "{:?} was refused and changed something", argv);
            }
            (ok, expected) => prop_assert!(false, "{:?}: abo {} where the model {:?}; {}", argv, if ok { "took it" } else { "refused" }, expected.map(|r| r.map(|_| ()).map_err(|v| v.iter().map(|v| v.code).collect::<Vec<_>>())), o.stderr),
        }
    }
    let log = store::lines(&books);
    prop_assert_eq!(log.len(), changes);
    let history = crate::repo::git_in(&books, &["log", "--format=%h"]).unwrap();
    for c in store::Store::open(&books).unwrap().commits(1, log.len()) {
        prop_assert!(!c.is_empty() && history.lines().any(|h| h.starts_with(c.as_str()) || c.starts_with(h)), "the log names {} and git has no such commit", c);
    }
}

#[derive(Arbitrary, Debug, Clone)]
enum Cmd {
    Post,
    File,
    Unfile,
    Bill,
    Invoice,
    Credit,
    Pay,
    WriteOff,
    Revert,
    Record,
    Unrecord,
    Reconcile,
    Invoices,
    Config,
    Account,
    Commodity,
    Price,
    Company,
    PaymentOptions,
    Log,
    Undo,
    Check,
    Tidy,
    Bal,
    Reg,
    Pl,
    Bs,
}

/// Whatever abo is given, it answers: done, refused in words, or a usage
/// message — never a panic.
#[proptest(cases(64))]
fn no_argument_makes_abo_panic(command: Cmd, #[strategy(vec(prop_oneof![3 => arg_text(), 1 => "-{1,2}[a-z-]{1,12}(=[ -~]{0,8})?", 1 => "[0-9]{1,4}(\\.[0-9]{1,3})?", 1 => "20[0-9]{2}-[0-9]{2}-[0-9]{2}"], 0..5))] given: Vec<String>) {
    let (_parent, books) = opened();
    let name = match command {
        Cmd::WriteOff => "write-off".to_string(),
        Cmd::PaymentOptions => "payment-options".to_string(),
        other => format!("{other:?}").to_lowercase(),
    };
    let mut a = vec![name];
    a.extend(given);
    let o = abo(&books, start(), &a);
    prop_assert!(matches!(o.code, Some(0..=2)), "{:?} ended {:?}: {}", a, o.code, o.stderr);
    if !o.ok {
        prop_assert!(!o.stderr.trim().is_empty() || o.json.as_ref().is_some_and(|j| j["error"].is_string()), "{:?} failed without a word", a);
    }
}

/// Changes sent at once are each made, one after another: the books are
/// held for one change at a time.
#[proptest(cases(8))]
fn changes_at_once_are_each_made(#[strategy(2usize..6)] n: usize) {
    let (_parent, books) = opened();
    let children: Vec<_> = (0..n)
        .map(|i| {
            Command::new(exe())
                .args(["post", "--desc", &format!("At once {i}"), "Assets:Bank=1 EUR", "Equity:Opening=-1 EUR"])
                .current_dir(&books)
                .env("ABO_TODAY", start().to_string())
                .output()
        })
        .collect();
    for c in children {
        let c = c.unwrap();
        prop_assert!(c.status.success(), "{}", String::from_utf8_lossy(&c.stderr));
    }
    let s = store::Store::open(&books).unwrap();
    prop_assert_eq!(s.books.entries.len(), n);
    prop_assert!(s.problems.is_empty());
}

/// `abo bill` given a bill paid when it came books it and its payment as
/// one change: the bill settled, one commit and one line of the log, the
/// command as typed, and one undo taking back both.
#[test]
fn abo_bill_books_a_bill_paid_when_it_came() {
    let (_parent, books) = opened();
    let before = store::lines(&books).len();
    let o = abo(&books, start(), &args(&["bill", "--desc", "Pens", "Expenses:Hosting=12.00", "Assets:Bank=-12.00"]));
    assert!(o.ok, "{}", o.stderr);
    let j = o.json.unwrap();
    assert_eq!((j["entry"].as_u64(), j["entries"].as_array().map(Vec::len)), (Some(1), Some(2)), "{j}");
    let s = store::Store::open(&books).unwrap();
    assert_eq!(s.books.status(1, &s.books.standing()), Some(model::Status::Settled));
    let lines = store::lines(&books);
    assert!(lines.len() == before + 1 && lines[before]["argv"].to_string().contains("Assets:Bank"), "{lines:?}");
    assert!(abo(&books, start(), &args(&["undo"])).ok);
    // Both ids taken back: gaps, which no entry fills.
    let s = store::Store::open(&books).unwrap();
    assert!(s.books.entry(1).is_none() && s.books.entry(2).is_none());
}

/// `abo bill --paid-on` dates the payment apart from the bill, on or after
/// it; without a money account to pay it from, it is refused.
#[test]
fn abo_bill_paid_on_dates_the_payment() {
    let (_parent, books) = opened();
    let o = abo(&books, start(), &args(&["bill", "--date", "2025-11-20", "--paid-on", "2025-11-25", "--desc", "Pens", "Expenses:Hosting=12.00", "Assets:Bank=-12.00"]));
    assert!(o.ok, "{}", o.stderr);
    let s = store::Store::open(&books).unwrap();
    let dates: Vec<String> = [1, 2].map(|id| s.books.entry(id).unwrap().date.to_string()).into();
    assert_eq!(dates, ["2025-11-20", "2025-11-25"]);
    assert_eq!(s.books.status(1, &s.books.standing()), Some(model::Status::Settled));
    // Before the bill: I-E3.
    let o = abo(&books, start(), &args(&["bill", "--date", "2025-11-20", "--paid-on", "2025-11-19", "--desc", "Ink", "Expenses:Hosting=13.00", "Assets:Bank=-13.00"]));
    assert!(!o.ok && o.json.as_ref().is_some_and(|j| j["rules"].to_string().contains("I-E3")), "{:?} {}", o.json, o.stderr);
    // Owed, not paid: nothing for --paid-on to date.
    let o = abo(&books, start(), &args(&["bill", "--paid-on", "2025-11-25", "--desc", "Ink", "Expenses:Hosting=13.00", "Liabilities:Payable=-13.00"]));
    assert!(!o.ok && o.json.as_ref().is_some_and(|j| j["error"].as_str().unwrap_or("").contains("--paid-on")), "{:?} {}", o.json, o.stderr);
    // A bill the rules refuse is refused in their words: I-A1, not --paid-on.
    let o = abo(&books, start(), &args(&["bill", "--paid-on", "2025-11-25", "--desc", "Ink", "Expenses:Hosting=13.00", "Assets:Bnak=-13.00"]));
    assert!(!o.ok && o.json.as_ref().is_some_and(|j| j["rules"].to_string().contains("I-A1")), "{:?} {}", o.json, o.stderr);
}

/// An invoice written elsewhere: booked with its PDF, under `invoices/`, its
/// number claimed, so that abo's own goes on past it; paid and commented on
/// by --number; listed with abo's; and corrected by a credit note, booked
/// as its reversal with that note's number and PDF.
#[test]
fn an_invoice_written_elsewhere_is_booked_and_claims_its_number() {
    let (_parent, books) = opened();
    let src = Dir::new();
    let pdf = |n: &str| {
        let p = src.0.join(format!("{n}.pdf"));
        std::fs::write(&p, format!("%PDF-1.4\n{n}\n%%EOF\n")).unwrap();
        p.display().to_string()
    };
    let book = |number: &str, doc: &str| args(&["book-invoice", "--date", "2025-11-03", "--number", number, "--desc", "Dupemine Limited, consulting", "--document", doc, "Assets:Receivable=108.10", "Income:Sales=-100.00", &format!("{}=-8.10", mt::OUTPUT)]);
    let o = abo(&books, start(), &book("2025-001", &pdf("a")));
    assert!(o.ok, "{}", o.stderr);
    let index = std::fs::read_to_string(books.join("invoices/index")).unwrap();
    assert!(index.contains(" invoices/2025/2025-11-03-2025-001-") && index.trim_end().ends_with(" 1"), "{index}");
    // Its number is its own: claimed twice, refused.
    assert!(!abo(&books, start(), &book("2025-001", &pdf("b"))).ok);
    // abo's own invoice of the year takes the lowest number free.
    let o = abo(&books, start(), &args(&["invoice", "--to", "C", "--item", "1|100|A", "--date", "2025-11-10"]));
    assert!(o.ok, "{}", o.stderr);
    let s = store::Store::open(&books).unwrap();
    assert_eq!(s.books.number_text(2).as_deref(), Some("2025-0002"));
    // Paid in part and commented on by the number it prints; listed.
    assert!(abo(&books, start(), &args(&["pay", "--number", "2025-001", "--amount", "50.00", "--date", "2025-11-20"])).ok);
    assert!(abo(&books, start(), &args(&["comment", "--number", "2025-001", "asked for the rest"])).ok);
    let o = abo(&books, start(), &args(&["invoices"]));
    let rows = o.json.as_ref().unwrap().as_array().unwrap().clone();
    assert!(rows.iter().any(|r| r["number"] == "2025-001" && r["status"] == "part paid"), "{rows:?}");
    // The payment taken back, the invoice corrected by a credit note.
    assert!(abo(&books, start(), &args(&["revert", "--date", "2025-11-21", "3"])).ok);
    let o = abo(&books, start(), &args(&["revert", "--date", "2025-11-21", "--number", "2025-CN1", "--document", &pdf("c"), "1"]));
    assert!(o.ok, "{}", o.stderr);
    assert!(std::fs::read_to_string(books.join("invoices/index")).unwrap().lines().count() == 2);
    assert!(abo(&books, start(), &args(&["check"])).ok);
    // The log, run again, makes the same books (G-O8).
    let (_d, again) = replayed(&books, start()).unwrap();
    assert_eq!(without_pdfs(store::Store::open(&again).unwrap().books), without_pdfs(store::Store::open(&books).unwrap().books));
}

/// An entry booked by hand takes a document as a bill does: booked with one
/// filed, dated as it, or given one after; one each, and none it is not
/// dated as.
#[test]
fn an_entry_booked_by_hand_takes_a_document() {
    let (_parent, books) = opened();
    let src = Dir::new();
    let doc = |n: &str| {
        let p = src.0.join(format!("{n}.pdf"));
        std::fs::write(&p, format!("%PDF-1.4\n{n}\n%%EOF\n")).unwrap();
        p.display().to_string()
    };
    let has = |id: usize| store::Store::open(&books).unwrap().books.documents.values().any(|d| d.of == Some(model::Of::Entry(id)));
    let trade = |date: &str, doc: Option<&str>| {
        let mut a = args(&["post", "--desc", "Kraken trade", "Assets:Bank=-10.00", "Expenses:Other"]);
        a.extend(doc.map(|d| format!("--document={d}")));
        a.extend(Some(date).filter(|d| !d.is_empty()).map(|d| format!("--date={d}")));
        a
    };
    // Booked with one filed, and dated as it.
    assert!(abo(&books, start(), &args(&["file", "--date", "2025-11-20", "--issuer", "Kraken", &doc("a")])).ok);
    let filed = store::Store::open(&books).unwrap().books.documents.iter().map(|(h, d)| d.path(h)).next().unwrap();
    let o = abo(&books, start(), &trade("", Some(&filed)));
    assert!(o.ok, "{}", o.stderr);
    let s = store::Store::open(&books).unwrap();
    assert_eq!(s.books.entry(1).map(|e| e.date.to_string()), Some("2025-11-20".into()));
    assert!(has(1));
    assert!(std::fs::read_to_string(books.join("bills/index")).unwrap().trim_end().ends_with(" 1"));
    // One each: not booked again, and not taken out under it.
    assert!(!abo(&books, start(), &trade("", Some(&filed))).ok);
    assert!(!abo(&books, start(), &args(&["unfile", &filed])).ok);
    assert!(!abo(&books, start(), &args(&["file", "--date", "2025-11-20", "--issuer", "Kraken", "--for", "1", &doc("b")])).ok);
    // Given one after it is booked, dated as it, and not another day's.
    assert!(abo(&books, start(), &trade("2025-11-21", None)).ok);
    assert!(!abo(&books, start(), &args(&["file", "--date", "2025-11-22", "--issuer", "Kraken", "--for", "2", &doc("c")])).ok);
    let o = abo(&books, start(), &args(&["file", "--date", "2025-11-21", "--issuer", "Kraken", "--for", "2", &doc("c")]));
    assert!(o.ok, "{}", o.stderr);
    assert!(has(2));
    // Reverted, its document is free for the entry booked in its place.
    assert!(abo(&books, start(), &args(&["revert", "1"])).ok);
    assert!(abo(&books, start(), &trade("", Some(&filed))).ok);
    assert!(has(4));
    assert!(abo(&books, start(), &args(&["check"])).ok);
}

/// A bill filed with its scan and paid when it came, and an agreement added
/// or amended with its signed copy, or replacing another, are each one
/// change, logged as the one command that makes it: run again, the log
/// makes the same books, an undo of it included (G-O8, MODEL.md §5.4).
#[test]
fn a_change_of_several_operations_is_one_line_of_the_log() {
    let (_parent, books) = opened();
    let src = Dir::new();
    let scan = src.0.join("receipt.pdf");
    std::fs::write(&scan, "%PDF-1.4\nreceipt\n%%EOF\n").unwrap();
    let scan = scan.display().to_string();
    let bill = |desc: &str, amount: &str| args(&["bill", "--date", "2025-11-20", "--scan", &scan, "--issuer", "Kiosk AG", "--paid-on", "2025-11-22", "--desc", desc, &format!("Expenses:Hosting={amount}"), "Assets:Bank"]);
    let before = store::lines(&books).len();
    let o = abo(&books, start(), &bill("Stamps", "3.00"));
    assert!(o.ok, "{}", o.stderr);
    assert_eq!(store::lines(&books).len(), before + 1);
    let s = store::Store::open(&books).unwrap();
    assert_eq!(s.books.status(1, &s.books.standing()), Some(model::Status::Settled));
    assert!(s.books.documents.values().any(|d| d.of == Some(model::Of::Entry(1))));
    // Taken back as one, and booked again: the log, run again, agrees.
    assert!(abo(&books, start(), &args(&["undo"])).ok);
    assert!(abo(&books, start(), &bill("Stamps again", "3.00")).ok);
    assert!(abo(&books, start(), &args(&["bill", "--date", "2025-11-21", "--paid-on", "2025-11-23", "--desc", "Pens", "Expenses:Hosting=12.00", "Assets:Bank"])).ok);
    assert!(abo(&books, start(), &args(&["undo"])).ok);
    // An agreement added with its signed copy, amended with another, and
    // replaced by one more, each one change: the last taken back.
    let copy = |n: &str| {
        let p = src.0.join(format!("{n}.pdf"));
        std::fs::write(&p, format!("%PDF-1.4\n{n}\n%%EOF\n")).unwrap();
        p.display().to_string()
    };
    assert!(abo(&books, start(), &args(&["partner", "add", "acme", "--name", "Acme"])).ok);
    let (one, two, three) = (copy("one"), copy("two"), copy("three"));
    for argv in [
        vec!["agreement", "add", "acme-hosting", "--partner", "acme", "--from", "2025-10-01", "--scan", &one, "--signed", "2025-09-28"],
        vec!["agreement", "amend", "acme-hosting", "--from", "2025-11-01", "--scan", &two],
        vec!["agreement", "add", "acme-hosting-2", "--partner", "acme", "--from", "2025-11-15", "--scan", &three, "--replaces", "acme-hosting"],
    ] {
        let o = abo(&books, start(), &args(&argv));
        assert!(o.ok, "{argv:?}: {}", o.stderr);
    }
    assert!(store::lines(&books).iter().rev().take(3).all(|l| l["argv"][0] == "agreement"), "one line each");
    assert!(abo(&books, start(), &args(&["undo"])).ok);
    let (_again_parent, again) = replayed(&books, start()).unwrap();
    let theirs = store::Store::open(&books).unwrap().books;
    let ours = store::Store::open(&again).unwrap().books;
    assert_eq!(without_pdfs(ours), without_pdfs(theirs));
}

/// `abo invoices` and `abo reconcile` show what the model says: every
/// invoice's number and what is open, and an account's cleared balance.
#[proptest(cases(16))]
fn what_abo_shows_is_the_models(#[strategy(vec(any::<Step>(), 1..20))] plan: Vec<Step>) {
    let (_parent, books) = opened();
    let src = Dir::new();
    let mut today = start();
    for step in &plan {
        today = today.checked_add(jiff::Span::new().days(step.advance)).unwrap();
        let m = store::Store::open(&books).unwrap().books;
        let Some(op) = mt::op(&step.draw, &m, today) else { continue };
        let (argv, _) = command(&op, &m, &src.0);
        if !argv.iter().any(|a| a.contains('\0')) {
            abo(&books, today, &argv);
        }
    }
    let m = store::Store::open(&books).unwrap().books;
    let standing = m.standing();
    let shown = abo(&books, today, &args(&["invoices"])).json.unwrap();
    let rows = shown.as_array().unwrap();
    let numbered: Vec<usize> = (1..=m.entries.len()).filter(|&id| m.number_text(id).is_some()).collect();
    prop_assert_eq!(rows.len(), numbered.len());
    for (row, id) in rows.iter().zip(numbered) {
        prop_assert_eq!(row["number"].as_str().unwrap(), m.number_text(id).unwrap());
        if let model::Kind::Debt(model::Debt::Issued { content, .. }) = &m.entries[id - 1].kind {
            let open: Decimal = row["open"]["quantity"].as_str().unwrap().parse().unwrap();
            prop_assert_eq!(open, m.open(id, &standing), "invoice {} in {}", id, content.commodity);
        }
    }
    // A plan may take the bank out once nothing names it.
    if !m.accounts.contains(mt::BANK) {
        return Ok(());
    }
    let r = abo(&books, today, &args(&["reconcile", "--account", mt::BANK, "--commodity", "EUR"])).json.unwrap();
    let cleared: BTreeSet<model::PostingRef> = m.statements.iter().filter(|(k, _)| k.0 == mt::BANK && k.1 == "EUR" && k.2 <= today).flat_map(|(_, s)| s.clears.iter().copied()).collect();
    let sum: Decimal = m.all_postings().into_iter().filter(|(r, ..)| cleared.contains(r)).map(|(_, _, p)| p.amount.quantity).sum();
    prop_assert_eq!(r["cleared"]["quantity"].as_str().unwrap().parse::<Decimal>().unwrap(), sum);
}

#[derive(Arbitrary, Debug, Clone)]
enum Method {
    Effective,
    Flat(#[strategy(prop_oneof![Just("6.5".to_string()), arg_text()])] String),
    None,
    Other(#[strategy(arg_text())] String),
}

/// `abo init`, whatever it is told: books that read with no problem, their
/// configuration what it was told; or a refusal, and nothing left behind.
#[proptest(cases(48))]
fn init_opens_valid_books_or_nothing(
    #[strategy(prop_oneof![3 => "[A-Z][a-z]{1,8}( [A-Z][a-z]{1,8}){0,2}", 1 => arg_text()])] name: String,
    #[strategy(prop_oneof![3 => Just("EUR".to_string()), 1 => "[A-Za-z]{2,4}", 1 => arg_text()])] currency: String,
    method: Method,
    #[strategy(prop_oneof![Just("8.1".to_string()), Just("0".to_string()), "[0-9]{1,3}(\\.[0-9]{1,2})?", arg_text()])] rate: String,
    #[strategy(prop_oneof![Just(String::new()), Just("CH93 0076 2011 6238 5295 7".to_string()), arg_text()])] iban: String,
) {
    let parent = Dir::new();
    let mut a = vec!["init".to_string(), name.clone(), flag("currency", &currency), flag("git-name", "abo test"), flag("git-email", "test@example.invalid")];
    match &method {
        Method::Effective => a.extend([flag("vat", "effective"), flag("sales-rate", &rate)]),
        Method::Flat(r) => a.extend([flag("vat", "flat"), flag("flat-rate", r), flag("sales-rate", &rate)]),
        Method::None => a.push(flag("vat", "none")),
        Method::Other(m) => a.push(flag("vat", m)),
    }
    if !iban.is_empty() {
        a.push(flag("payment", format!("{{ kind = \"bank\", iban = {} }}", toml::Value::from(iban.as_str()))));
    }
    // Asked nothing: what is not given is what the question offers, and
    // input that runs out stops it.
    let o = Command::new(exe()).arg("--json").args(&a).current_dir(&parent.0).env("ABO_TODAY", start().to_string()).stdin(std::process::Stdio::null()).output().unwrap();
    prop_assert!(matches!(o.status.code(), Some(0..=2)), "{:?}: {}", a, String::from_utf8_lossy(&o.stderr));
    // Opened in the directory itself, as git init.
    let made: Vec<_> = std::fs::read_dir(&parent.0).unwrap().flatten().collect();
    if o.status.success() {
        let s = store::Store::open(&parent.0).unwrap();
        prop_assert_eq!(s.problems, vec![]);
        prop_assert_eq!(&s.books.config.company.name, name.trim());
        prop_assert!(model::check(&s.books).is_empty());
    } else {
        prop_assert!(made.is_empty(), "{:?} was refused and left {:?}", a, made.iter().map(|e| e.path()).collect::<Vec<_>>());
    }
}

/// `config set`, then `config get`: what was set.
#[proptest(cases(32))]
fn a_key_set_reads_back_through_the_cli(key: mt::Key) {
    let (_parent, books) = opened();
    let m = store::Store::open(&books).unwrap().books;
    let Some(Op::ConfigSet { key, value, .. }) = mt::op(&Draw::Config(key), &m, start()) else { return Ok(()) };
    // The model's text may hold a NUL, which no argument can.
    if key.contains('\0') || value.contains('\0') {
        return Ok(());
    }
    let set = abo(&books, start(), &args(&["config", "set", "--", &key, &value]));
    if !set.ok {
        return Ok(());
    }
    let got = abo(&books, start(), &args(&["config", "get", "--", &key]));
    prop_assert!(got.ok, "{}", got.stderr);
    let shown = got.json.unwrap()["value"].as_str().unwrap().to_string();
    // A table, `{ ... }`, as TOML reads it; else the text as given, `{` too.
    let parse = |v: &str| toml::from_str::<toml::Table>(&format!("v = {v}")).ok().map(|t| t["v"].clone());
    if let Some(table) = parse(&value).filter(|_| value.starts_with('{')) {
        prop_assert_eq!(parse(&shown), Some(table));
    } else {
        prop_assert_eq!(shown, value);
    }
}


/// Books after a plan run as commands, and the day it ended.
pub fn after(plan: &[Step]) -> (Dir, PathBuf, Date) {
    run(plan, false)
}

/// `after`, the commands `terse`: a date that is today's, and a commodity
/// that is the company's, left to abo, as a person typing them would.
fn run(plan: &[Step], terse: bool) -> (Dir, PathBuf, Date) {
    let (parent, books) = opened();
    // Beside the books, so what the log names stays while they do.
    let src = parent.0.join("scans");
    std::fs::create_dir_all(&src).unwrap();
    let mut today = start();
    for step in plan {
        today = today.checked_add(jiff::Span::new().days(step.advance)).unwrap();
        let m = store::Store::open(&books).unwrap().books;
        let mut argv = match mt::op(&step.draw, &m, today) {
            Some(op) => command(&op, &m, &src).0,
            None => args(&["undo"]),
        };
        if terse && argv[0] != "file" {
            let currency = &m.config.company.currency;
            let defaults = [flag("date", today), flag("currency", currency), flag("commodity", currency)];
            argv.retain(|a| !defaults.contains(a));
        }
        if !argv.iter().any(|a| a.contains('\0')) {
            abo(&books, today, &argv);
        }
    }
    (parent, books, today)
}

pub fn plan() -> impl Strategy<Value = Vec<Step>> {
    vec(any::<Step>(), 1..20)
}

#[derive(Arbitrary, Debug, Clone)]
struct CompanyFlags {
    #[strategy(proptest::option::of(prop_oneof![3 => "[A-Z][a-z]{1,8}( [A-Z][a-z]{1,8}){0,2}", 1 => arg_text()]))]
    name: Option<String>,
    #[strategy(vec(prop_oneof![3 => "[A-Z][a-z]{1,8} [0-9]{1,3}", 1 => arg_text()], 0..3))]
    address: Vec<String>,
    #[strategy(proptest::option::of(prop_oneof![3 => "[A-Z][a-z]{3,10}", 1 => arg_text()]))]
    country: Option<String>,
    #[strategy(proptest::option::of(prop_oneof![3 => "[A-Z]{3}-[0-9]{3}\\.[0-9]{3}", 1 => arg_text()]))]
    tax_id: Option<String>,
}

/// `abo company`: what a flag gives changes, what none gives stays; taken
/// exactly when the model takes the company so changed.
#[proptest(cases(32))]
fn company_changes_only_what_it_is_told(flags: CompanyFlags) {
    let all: Vec<&String> = flags.name.iter().chain(&flags.address).chain(&flags.country).chain(&flags.tax_id).collect();
    let (_parent, books) = opened();
    let m = store::Store::open(&books).unwrap().books;
    let mut a = vec!["company".to_string()];
    a.extend(flags.name.iter().map(|v| flag("name", v)));
    a.extend(flags.address.iter().map(|v| flag("address", v)));
    a.extend(flags.country.iter().map(|v| flag("country", v)));
    a.extend(flags.tax_id.iter().map(|v| flag("tax-id", v)));
    let o = abo(&books, start(), &a);
    let n = store::Store::open(&books).unwrap().books;
    let (was, now) = (&m.config.company, &n.config.company);
    if all.is_empty() {
        prop_assert!(o.ok);
        prop_assert_eq!(was, now);
        return Ok(());
    }
    // What the model makes of what was told: the CLI is to do just that.
    let address = (!flags.address.is_empty()).then(|| flags.address.join("\n"));
    let expected = model::apply(&m, &Op::Company { name: flags.name.clone(), address, country: flags.country.clone(), tax_id: flags.tax_id.clone() }, start());
    prop_assert_eq!(o.ok, expected.is_ok(), "{:?}: {}", a, o.stderr);
    prop_assert_eq!(now, expected.as_ref().map_or(was, |e| &e.config.company));
}

#[derive(Arbitrary, Debug, Clone)]
enum OptionStep {
    Add(#[strategy("[a-z][a-z0-9-]{0,6}")] String, #[strategy(prop_oneof![Just("CH93 0076 2011 6238 5295 7".to_string()), Just("DE89 3704 0044 0532 0130 00".to_string()), arg_text()])] String),
    Edit(#[strategy("[a-z][a-z0-9-]{0,6}")] String, #[strategy("[A-Z][a-z]{1,8}( [a-z]{1,8})?")] String),
    Remove(#[strategy("[a-z][a-z0-9-]{0,6}")] String),
}

/// `abo payment-options add/edit/remove`, any number of them: the options
/// are what a map of them says, and whatever is refused leaves them as
/// they were.
#[proptest(cases(24))]
fn payment_options_follow_add_edit_remove(#[strategy(vec(any::<OptionStep>(), 1..8))] steps: Vec<OptionStep>) {
    let (_parent, books) = opened();
    for step in &steps {
        let m = store::Store::open(&books).unwrap().books;
        let before = m.config.payment.clone();
        let (a, expected): (Vec<String>, Option<std::collections::BTreeMap<String, model::PayOption>>) = match step {
            OptionStep::Add(id, iban) => {
                let mut e = before.clone();
                // The label and holder its questions offer.
                let o = offered(&m, model::PayOption { iban: iban.clone(), ..model::PayOption::new(model::PayKind::Bank) });
                let fresh = !e.contains_key(id);
                e.insert(id.clone(), o);
                (args(&["payment-options", "add", id, "--iban", iban]), fresh.then_some(e))
            }
            OptionStep::Edit(id, label) => {
                let mut e = before.clone();
                let found = e.get_mut(id).map(|o| o.label = label.clone()).is_some();
                (args(&["payment-options", "edit", id, "--label", label]), found.then_some(e))
            }
            OptionStep::Remove(id) => {
                let mut e = before.clone();
                let found = e.remove(id).is_some();
                (args(&["payment-options", "remove", id]), found.then_some(e))
            }
        };
        let o = abo(&books, start(), &a);
        let now = store::Store::open(&books).unwrap().books.config.payment;
        match expected {
            // Taken as the model takes the options so changed.
            Some(e) => {
                let mut m = store::Store::open(&books).unwrap().books;
                m.config.payment = e.clone();
                let valid = model::check(&m).is_empty();
                prop_assert_eq!(o.ok, valid, "{:?}: {}", a, o.stderr);
                prop_assert_eq!(&now, if valid { &e } else { &before });
            }
            None => {
                // An id another starts with is that one; else refused.
                if !o.ok {
                    prop_assert_eq!(&now, &before);
                }
            }
        }
    }
}

/// The lists show what the books hold, and `config get` of every key
/// `config list` shows gives its value.
#[proptest(cases(12))]
fn lists_show_what_the_books_hold(#[strategy(plan())] plan: Vec<Step>) {
    let (_parent, books, today) = after(&plan);
    let m = store::Store::open(&books).unwrap().books;
    let list = |a: &[&str]| abo(&books, today, &args(a)).json.unwrap();
    let accounts: Vec<String> = serde_json::from_value(list(&["account"])).unwrap();
    prop_assert_eq!(accounts, m.accounts.iter().cloned().collect::<Vec<_>>());
    let commodities: std::collections::BTreeMap<String, u32> = serde_json::from_value(list(&["commodity"])).unwrap();
    prop_assert_eq!(commodities, m.commodities.clone());
    prop_assert_eq!(list(&["price"]).as_array().unwrap().len(), m.prices.len());
    let config: Vec<(String, String)> = serde_json::from_value(list(&["config"])).unwrap();
    for (k, v) in config {
        let got = abo(&books, today, &args(&["config", "get", "--", &k])).json.unwrap();
        prop_assert_eq!(got["value"].as_str().unwrap(), v.as_str(), "{}", k);
    }
}

/// The reports read the books as the model does: `abo bal`'s balances are
/// the model's, and the statements answer.
#[proptest(cases(12))]
fn reports_read_the_books_as_the_model_does(#[strategy(plan())] plan: Vec<Step>) {
    let (_parent, books, today) = after(&plan);
    let m = store::Store::open(&books).unwrap().books;
    let o = Command::new(exe()).args(["bal", "-N", "-O", "csv", "--layout=bare"]).current_dir(&books).output().unwrap();
    prop_assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let mut theirs = std::collections::BTreeMap::new();
    for row in String::from_utf8_lossy(&o.stdout).lines().skip(1) {
        let cells: Vec<String> = row.split(',').map(|c| c.trim_matches('"').to_string()).collect();
        if let [a, c, q] = &cells[..] {
            let q: Decimal = q.parse().unwrap();
            if !q.is_zero() {
                theirs.insert((a.clone(), c.clone()), q);
            }
        }
    }
    // Each in its own commodity, as abo bal reports unless told.
    let mut ours = std::collections::BTreeMap::new();
    for (_, _, p) in m.all_postings() {
        let a = p.amount;
        *ours.entry((p.account, a.commodity)).or_insert(Decimal::ZERO) += a.quantity;
    }
    ours.retain(|_, q: &mut Decimal| !q.is_zero());
    prop_assert_eq!(theirs, ours);
    for r in [&["pl"][..], &["bs"]] {
        let o = abo(&books, today, &args(r));
        prop_assert!(o.ok && o.json.is_some(), "{:?}: {}", r, o.stderr);
    }
}

/// §8 through the commands: a hand edit of abo's files, committed by hand or
/// not, changes nothing in the books and holds nothing up; `abo check` says
/// it; `abo restore` writes the files again, with no line of the log, and the
/// edit is kept: the commit as a branch, the file aside.
#[proptest(cases(24))]
fn hand_edits_are_checked_and_restored(#[strategy(plan())] plan: Vec<Step>, file: proptest::sample::Index, edit: mt::Edit) {
    let (_parent, books, today) = after(&plan);
    let m = store::Store::open(&books).unwrap().books;
    let lines = store::lines(&books).len();
    let f = mt::edited(&m, &file, &edit);
    for (rel, text) in &f {
        std::fs::write(books.join(rel), text).unwrap();
    }
    crate::repo::git_in(&books, &["commit", "-qam", "A hand edit"]).unwrap();
    let s = store::Store::open(&books).unwrap();
    prop_assert_eq!(&s.books, &m, "a hand edit changed the books");
    prop_assert_eq!(s.problems.clone(), vec![]);
    prop_assert!(!s.notes_on_disk().is_empty(), "a hand edit is not said");
    prop_assert!(abo(&books, today, &args(&["check"])).ok);
    let edit = crate::repo::git_in(&books, &["rev-parse", "HEAD"]).unwrap();
    let restore = abo(&books, today, &args(&["restore"]));
    prop_assert!(restore.ok, "{:?} {}", restore.json, restore.stderr);
    let s = store::Store::open(&books).unwrap();
    prop_assert_eq!(&s.books, &m);
    prop_assert_eq!(s.notes_on_disk(), vec![]);
    prop_assert_eq!(crate::repo::git_in(&books, &["status", "--porcelain"]).unwrap(), "");
    prop_assert_eq!(crate::repo::git_in(&books, &["rev-parse", &format!("aside-{}", &edit[..7])]).unwrap(), edit);
    prop_assert_eq!(store::lines(&books).len(), lines, "restore added a line");
    prop_assert!(abo(&books, today, &args(&["check"])).ok);
}

/// M-1: each problem abo reports after a hand edit names a file that is
/// there, and a line of it that is there where it names one.
#[proptest(cases(24))]
fn problems_name_lines_that_are_there(#[strategy(plan())] plan: Vec<Step>, file: proptest::sample::Index, edit: mt::Edit) {
    let (_parent, books, _) = after(&plan);
    let m = store::Store::open(&books).unwrap().books;
    let f = mt::edited(&m, &file, &edit);
    for (rel, text) in &f {
        std::fs::write(books.join(rel), text).unwrap();
    }
    let s = store::Store::open(&books).unwrap();
    for p in &s.notes_on_disk() {
        let p = p.to_string();
        let Some((name, rest)) = p.split_once(':') else { continue };
        if !name.contains('/') && !name.contains('.') {
            continue;
        }
        prop_assert!(books.join(name).exists() || p.contains("missing"), "{} names no file that is there", p);
        let Some(line) = rest.split(':').next().and_then(|l| l.parse::<usize>().ok()) else { continue };
        let n = f.get(name).map_or(0, |t| t.lines().count());
        prop_assert!((1..=n.max(1)).contains(&line), "{} names line {} of {} lines", p, line, n);
    }
}

/// §8: `abo restore` is idempotent: run on books it wrote, it writes
/// nothing, and commits nothing.
#[proptest(cases(12))]
fn restoring_is_idempotent(#[strategy(plan())] plan: Vec<Step>, file: proptest::sample::Index, edit: mt::Edit) {
    let (_parent, books, today) = after(&plan);
    let m = store::Store::open(&books).unwrap().books;
    for (rel, text) in &mt::edited(&m, &file, &edit) {
        std::fs::write(books.join(rel), text).unwrap();
    }
    prop_assert!(abo(&books, today, &args(&["restore"])).ok);
    let head = crate::repo::git_in(&books, &["rev-parse", "HEAD"]).unwrap();
    let files = store::text_files(&books).unwrap();
    prop_assert_eq!(&files, &model::render(&m));
    prop_assert!(abo(&books, today, &args(&["restore"])).ok, "nothing to write again");
    prop_assert_eq!(crate::repo::git_in(&books, &["rev-parse", "HEAD"]).unwrap(), head);
    prop_assert_eq!(store::text_files(&books).unwrap(), files);
}

/// §8: what `abo check` offers to mend a hand edit with, each command at
/// the head of a line, runs: none is refused.
#[proptest(cases(16))]
fn every_command_check_offers_runs(#[strategy(plan())] plan: Vec<Step>, file: proptest::sample::Index, edit: mt::Edit) {
    let (_parent, books, today) = after(&plan);
    let m = store::Store::open(&books).unwrap().books;
    for (rel, text) in &mt::edited(&m, &file, &edit) {
        std::fs::write(books.join(rel), text).unwrap();
    }
    crate::repo::git_in(&books, &["commit", "-qam", "A hand edit"]).unwrap();
    let run = |dir: &Path, a: &[String]| Command::new(exe()).args(a).current_dir(dir).env("ABO_TODAY", today.to_string()).env("GIT_AUTHOR_NAME", "t").env("GIT_AUTHOR_EMAIL", "t@example.invalid").env("GIT_COMMITTER_NAME", "t").env("GIT_COMMITTER_EMAIL", "t@example.invalid").output().unwrap();
    let o = run(&books, &args(&["check"]));
    let said = String::from_utf8_lossy(&[o.stdout, o.stderr].concat()).into_owned();
    for line in said.lines() {
        let Some(cmd) = line.trim_start().strip_prefix('`').and_then(|r| r.split_once('`')).map(|(c, _)| c) else { continue };
        let Some(argv) = cmd.starts_with("abo ").then(|| crate::command::unshell(cmd)).flatten() else { continue };
        // Named with what it runs after: tried so, not alone.
        if cmd.contains('<') || cmd.contains("...") || line.contains(&format!("`{cmd}`, once committed")) || line.contains(&format!("`{cmd}`, after `")) {
            continue;
        }
        let copy = books.with_extension("try");
        let _ = std::fs::remove_dir_all(&copy);
        prop_assert!(copy_books(&books, &copy).is_ok());
        let r = run(&copy, &argv);
        let _ = std::fs::remove_dir_all(&copy);
        prop_assert!(r.status.success(), "check offered `{}`, which is refused: {}\n{}", cmd, String::from_utf8_lossy(&r.stderr), said);
    }
}

/// `abo pay` without an amount pays what is open, from the first payment
/// option's account that holds the debt's commodity (`paid_from_in`): taken,
/// the debt is settled.
#[proptest(cases(12))]
fn pay_takes_what_is_open_from_money(#[strategy(plan())] plan: Vec<Step>, debt: proptest::sample::Index) {
    let (_parent, books, today) = after(&plan);
    let m = store::Store::open(&books).unwrap().books;
    let standing = m.standing();
    let open: Vec<usize> = (1..=m.entries.len()).filter(|&d| m.debt(d).is_some_and(|x| x.owed.commodity == "EUR") && m.open(d, &standing) > Decimal::ZERO).collect();
    let Some(d) = mt::pick(&debt, &open) else { return Ok(()) };
    let o = abo(&books, today, &args(&["pay", "--", &d.to_string()]));
    let n = store::Store::open(&books).unwrap().books;
    if o.ok {
        prop_assert_eq!(n.open(d, &n.standing()), Decimal::ZERO);
        let Some(model::Kind::Payment { postings, .. }) = n.entries.last().map(|e| &e.kind) else { panic!("no payment") };
        // From where a payment comes unless said, as the model says.
        prop_assert!(postings.iter().any(|p| p.account == m.paid_from_in("EUR")), "{postings:?} {}", m.paid_from_in("EUR"));
    } else {
        prop_assert_eq!(n, m);
    }
}

/// `abo record --all`, at the balance that clears it, makes the statement
/// whole: every posting to the account on or before it, cleared.
#[proptest(cases(12))]
fn record_all_clears_everything(#[strategy(plan())] plan: Vec<Step>) {
    let (_parent, books, today) = after(&plan);
    let m = store::Store::open(&books).unwrap().books;
    // A plan may take the bank out once nothing names it: no statement then.
    if !m.accounts.contains(mt::BANK) {
        return Ok(());
    }
    let r = abo(&books, today, &args(&["reconcile", "--account", mt::BANK, "--commodity", "EUR"])).json.unwrap();
    let cleared: Decimal = r["cleared"]["quantity"].as_str().unwrap().parse().unwrap();
    let rest: Decimal = r["outstanding"].as_array().unwrap().iter().map(|i| i["amount"]["quantity"].as_str().unwrap().parse::<Decimal>().unwrap()).sum();
    let o = abo(&books, today, &args(&["record", "--all", "--account", mt::BANK, "--commodity", "EUR", &flag("balance", cleared + rest)]));
    let n = store::Store::open(&books).unwrap().books;
    if o.ok {
        prop_assert!(n.whole(&(mt::BANK.to_string(), "EUR".to_string(), today)));
    } else {
        prop_assert_eq!(n, m, "{}", o.stderr);
    }
}

/// `abo file --for BILL`: the document names the bill.
#[proptest(cases(12))]
fn a_document_filed_for_a_bill_names_it(#[strategy(plan())] plan: Vec<Step>, bill: proptest::sample::Index, #[strategy("%PDF-1.4\n[a-z0-9]{8,24}\n%%EOF")] bytes: String) {
    let (_parent, books, today) = after(&plan);
    let m = store::Store::open(&books).unwrap().books;
    let bills: Vec<usize> = (1..=m.entries.len()).filter(|&d| m.entries[d - 1].kind.owed(model::Side::ToPay)).collect();
    let Some(b) = mt::pick(&bill, &bills) else { return Ok(()) };
    let src = Dir::new();
    let path = src.0.join("bill.pdf");
    std::fs::write(&path, &bytes).unwrap();
    let o = abo(&books, today, &args(&["file", "--date", &today.to_string(), "--issuer", "Acme AG", "--for", &b.to_string(), "--", &path.display().to_string()]));
    let n = store::Store::open(&books).unwrap().books;
    let hash = store::sha256(bytes.as_bytes());
    if o.ok {
        prop_assert_eq!(n.documents[&hash].entry(), Some(b));
        prop_assert!(books.join(n.documents[&hash].path(&hash)).is_file());
    } else {
        prop_assert!(m.documents.contains_key(&hash) || m.documents.values().any(|d| d.entry() == Some(b)) || model::apply(&m, &Op::File { sha256: hash, date: today, name: "acme-ag".into(), ext: "pdf".into(), of: Some(model::Of::Entry(b)) }, today).is_err(), "{}", o.stderr);
    }
}

/// Without --json, a refusal says in words the rules it breaks, as the
/// model names them.
#[proptest(cases(24))]
fn refusals_in_words_name_their_rules(#[strategy(plan())] plan: Vec<Step>, next: Draw) {
    let (_parent, books, today) = after(&plan);
    let m = store::Store::open(&books).unwrap().books;
    let Some(op) = mt::op(&next, &m, today) else { return Ok(()) };
    let src = Dir::new();
    let (argv, model_op) = command(&op, &m, &src.0);
    if argv.iter().any(|a| a.contains('\0')) {
        return Ok(());
    }
    let Some(Err(v)) = model_op.map(|op| model::apply(&m, &op, today)) else { return Ok(()) };
    let o = Command::new(exe()).args(&argv).current_dir(&books).env("ABO_TODAY", today.to_string()).output().unwrap();
    prop_assert!(!o.status.success());
    let words = String::from_utf8_lossy(&o.stderr);
    // An option's questions may refuse first, in their own words: those
    // are said once each, as sentences.
    if matches!(op, Op::OptionAdd { .. }) && !v.iter().any(|v| words.contains(&format!("{} ({}): ", v.code, model::rule(v.code)))) {
        let lines: Vec<&str> = words.lines().filter(|l| !l.trim().is_empty()).collect();
        let unique: BTreeSet<&str> = lines.iter().copied().collect();
        prop_assert_eq!(unique.len(), lines.len(), "{:?} says a problem twice: {}", argv, words);
        prop_assert!(!words.contains(".."), "{:?}: {}", argv, words);
        return Ok(());
    }
    // A date outside the years 1 to 9999 cannot be written yyyy-mm-dd: it
    // is refused as unreadable, before the model.
    if model::tests::has_unwritable_date(&argv.join(" ")) && words.contains("yyyy-mm-dd") {
        return Ok(());
    }
    for code in v.iter().map(|v| v.code) {
        prop_assert!(words.contains(&format!("{code} ({}): ", model::rule(code))), "{:?}: {} is not said in {}", argv, code, words);
    }
}

/// The invoices' and credit notes' PDFs set aside: a PDF made again carries
/// the moment it was made.
pub fn without_pdfs(mut m: Books) -> Books {
    for e in &mut m.entries {
        if let model::Kind::Debt(model::Debt::Issued { pdf, .. }) | model::Kind::Reversal { paper: Some(model::Paper::Issued { pdf, .. }), .. } = &mut std::sync::Arc::make_mut(e).kind {
            pdf.clear();
        }
    }
    m
}

/// The log of `books`, replayed, gives the books as read from their files
/// (`the_log_replays_to_the_books`); and the commit that appended its last
/// line holds its command (`each_commit_holds_its_line`).
pub fn replays(books: &Path) -> Result<(), String> {
    let log = std::fs::read_to_string(books.join(crate::log::PATH)).map_err(|e| format!("{}: {e}", crate::log::PATH))?;
    let (replayed, _) = crate::log::replay(&log)?;
    let read = store::Store::open(books).map_err(|e| format!("{e:#}"))?.books;
    if replayed != read {
        let (ours, theirs) = (model::render(&replayed), model::render(&read));
        let differs: Vec<String> = theirs
            .iter()
            .filter(|(k, v)| ours.get(*k) != Some(v))
            .map(|(k, v)| {
                let o = ours.get(k).map(String::as_str).unwrap_or_default();
                let at = v.lines().zip(o.lines()).position(|(a, b)| a != b).unwrap_or(v.lines().count().min(o.lines().count()));
                format!("{k}:{}: the books {:?}, replayed {:?}", at + 1, v.lines().nth(at), o.lines().nth(at))
            })
            .collect();
        return Err(format!("the log, replayed, is not the books:
{}
{log}{}", differs.join("
"), if differs.is_empty() { format!("
the books {read:?}
replayed {replayed:?}") } else { String::new() }));
    }
    let last = crate::log::lines(&log)?.pop().ok_or("an empty log")?;
    let body = crate::repo::git_in(books, &["log", "-1", "--format=%B"]).map_err(|e| e.to_string())?;
    if !body.lines().any(|l| l == last.command) {
        return Err(format!("the last commit does not hold its line's command {:?}:
{body}", last.command));
    }
    Ok(())
}

/// G-O8: every command of the log of `books`, `abo init` first, run in
/// order in an empty directory on `day`, each document read from the
/// commit that appended its line. The books it makes, or the command that
/// did not run.
pub fn replayed(books: &Path, day: Date) -> Result<(Dir, PathBuf), String> {
    let parent = Dir::new();
    let again = parent.0.join("again");
    std::fs::create_dir_all(&again).unwrap();
    // Each line, with the commit that appended it.
    let blame = crate::repo::git_in(books, &["blame", "-l", "-s", "--", crate::log::PATH]).map_err(|e| e.to_string())?;
    let log = std::fs::read_to_string(books.join(crate::log::PATH)).map_err(|e| e.to_string())?;
    let lines = crate::log::lines(&log)?;
    for (l, b) in lines.iter().zip(blame.lines()) {
        let commit = b.split_whitespace().next().unwrap_or_default().trim_start_matches('^').to_string();
        let l = serde_json::json!({ "argv": l.argv().ok_or("not a command")?, "commit": commit, "date": l.date });
        let mut argv: Vec<String> = l["argv"].as_array().unwrap().iter().filter_map(|a| a.as_str().map(String::from)).collect();
        // The document from the commit that filed it: it may be taken out since.
        if argv[0] == "file" {
            let at = argv.len() - 1;
            let bytes = Command::new("git").args(["show", &format!("{}:{}", l["commit"].as_str().unwrap(), argv[at])]).current_dir(books).output().unwrap().stdout;
            let doc = parent.0.join(argv[at].replace('/', "-"));
            std::fs::write(&doc, bytes).unwrap();
            argv[at] = doc.display().to_string();
        }
        // A bill or an agreement filed with its scan: the scan, likewise.
        if let Some(i) = argv.iter().position(|a| ["bill", "agreement"].contains(&argv[0].as_str()) && a.starts_with("--scan=")) {
            let at = argv[i]["--scan=".len()..].to_string();
            let bytes = Command::new("git").args(["show", &format!("{}:{}", l["commit"].as_str().unwrap(), at)]).current_dir(books).output().unwrap().stdout;
            let doc = parent.0.join(at.replace('/', "-"));
            std::fs::write(&doc, bytes).unwrap();
            argv[i] = format!("--scan={}", doc.display());
        }
        // An invoice written elsewhere, or its credit note, with its PDF: likewise.
        if let Some(i) = argv.iter().position(|a| ["book-invoice", "revert"].contains(&argv[0].as_str()) && a.starts_with("--document=")) {
            let at = argv[i]["--document=".len()..].to_string();
            let bytes = Command::new("git").args(["show", &format!("{}:{}", l["commit"].as_str().unwrap(), at)]).current_dir(books).output().unwrap().stdout;
            let doc = parent.0.join(at.replace('/', "-"));
            std::fs::write(&doc, bytes).unwrap();
            argv[i] = format!("--document={}", doc.display());
        }
        // Each corporate document from the commit that added it, under its own name.
        if argv.starts_with(&["corporate".into(), "add".into()]) {
            let last = argv.len() - 1;
            for (i, p) in argv[3..last].iter_mut().enumerate() {
                let bytes = Command::new("git").args(["show", &format!("{}:{}", l["commit"].as_str().unwrap(), p)]).current_dir(books).output().unwrap().stdout;
                let doc = parent.0.join(format!("corporate-{}-{i}", l["commit"].as_str().unwrap())).join(p.rsplit('/').next().unwrap());
                std::fs::create_dir_all(doc.parent().unwrap()).unwrap();
                std::fs::write(&doc, bytes).unwrap();
                *p = doc.display().to_string();
            }
        }
        // Run again, the change it takes back has another id: the last one.
        if argv[0] == "undo" {
            argv.truncate(1);
        }
        // As its line's date: a comment is signed with it (G-O8).
        let o = abo_env(&again, day, &argv, &[("GIT_AUTHOR_DATE", l["date"].as_str().unwrap().to_string())]);
        if !o.ok {
            return Err(format!("{argv:?} did not run again: {}", o.stderr));
        }
    }
    Ok((parent, again))
}

/// The log holds each change as the command that makes it again: a plan run
/// as a person would type it, defaults left to abo, then the commands its
/// commits hold run in an empty directory, a year and more later, give the
/// same books.
#[proptest(cases(12))]
fn the_log_makes_each_change_again(#[strategy(plan())] plan: Vec<Step>) {
    let (_parent, books, today) = run(&plan, true);
    let (_again_parent, again) = replayed(&books, today.checked_add(jiff::Span::new().days(400)).unwrap()).map_err(TestCaseError::fail)?;
    let theirs = store::Store::open(&books).unwrap().books;
    let ours = store::Store::open(&again).unwrap().books;
    prop_assert_eq!(without_pdfs(ours), without_pdfs(theirs));
}

/// The log, replayed, gives the state the live run gave: a plan run as a
/// person types it, a date and a commodity left to abo, every default the
/// command read from the books or the day written out in its line
/// (MODEL.md §5.4, G-O8).
#[proptest(cases(12))]
fn replay_gives_the_live_state(#[strategy(plan())] plan: Vec<Step>) {
    let (_parent, books, _) = run(&plan, true);
    replays(&books).map_err(TestCaseError::fail)?;
}

/// Every commit that appends a line to the log holds that line's command
/// in its message, the one value both are written from (MODEL.md §5.4):
/// undo's and a corporate command's too.
#[proptest(cases(8))]
fn each_commit_holds_its_line(#[strategy(plan())] plan: Vec<Step>) {
    let (_parent, books, today) = after(&plan);
    prop_assert!(abo(&books, today, &args(&["corporate", "mkdir", "corporate/minutes/2025"])).ok);
    let commits = crate::repo::git_in(&books, &["log", "--reverse", "--format=%H", "--", crate::log::PATH]).unwrap();
    let mut seen = 0;
    for c in commits.lines() {
        let log = crate::repo::git_in(&books, &["show", &format!("{c}:{}", crate::log::PATH)]).unwrap();
        let lines = crate::log::lines(&log).map_err(TestCaseError::fail)?;
        prop_assert_eq!(lines.len(), seen + 1, "{} appended one line", c);
        seen = lines.len();
        let body = crate::repo::git_in(&books, &["log", "-1", "--format=%B", c]).unwrap();
        let last = lines.last().unwrap();
        prop_assert!(body.lines().any(|l| l == last.command), "{}: {:?} is not in\n{}", c, last.command, body);
        let stamp = crate::repo::git_in(&books, &["log", "-1", "--format=%an%x09%ae%x09%aI", c]).unwrap();
        prop_assert_eq!(stamp.trim(), format!("{}\t{}\t{}", last.name, last.email, last.date));
    }
    prop_assert_eq!(seen, crate::repo::git_in(&books, &["rev-list", "--count", "HEAD"]).unwrap().trim().parse::<usize>().unwrap());
}

/// The balance sheet comes out nil, whatever the books hold: exchanges at a
/// cost, VAT, payments in another commodity.
#[proptest(cases(12))]
fn the_balance_sheet_comes_out_nil(#[strategy(plan())] plan: Vec<Step>) {
    let (_parent, books, today) = after(&plan);
    let o = abo(&books, today, &args(&["bs"]));
    prop_assert!(o.ok, "{}", o.stderr);
    let bottom = o.json.unwrap()["bottom"]["amounts"].clone();
    let nil = bottom.as_array().unwrap().iter().all(|a| a["quantity"].as_str().unwrap().parse::<Decimal>().unwrap().is_zero());
    prop_assert!(nil, "{}", bottom);
}

#[derive(Arbitrary, Debug, Clone)]
enum Report {
    Pl,
    Bs,
    Bal,
    Reg,
}

/// A report changes nothing in the books, wherever it is told to write: a
/// PDF over a filed document or a journal, into the books' directories, or
/// hledger's own output file.
#[proptest(cases(16))]
fn a_report_changes_nothing_in_the_books(#[strategy(plan())] plan: Vec<Step>, report: Report, pick: proptest::sample::Index, #[strategy(0usize..4)] at: usize) {
    let (parent, books, today) = after(&plan);
    let mine = |p: &Path| !p.starts_with(books.join(".git")) && !p.starts_with(books.join(".abo"));
    let files: Vec<PathBuf> = walk(&books).into_iter().filter(|p| mine(p)).collect();
    let snapshot = || -> Vec<(PathBuf, Vec<u8>)> { walk(&books).into_iter().filter(|p| mine(p)).map(|p| { let b = std::fs::read(&p).unwrap(); (p, b) }).collect() };
    let before = (head(&books), snapshot());
    let path = match at {
        0 => pick.get(&files).clone(),
        1 => books.join("new.pdf"),
        2 => books.join("journal"),
        _ => parent.0.join("out.pdf"),
    };
    let path = path.display().to_string();
    let argv = match report {
        Report::Pl => args(&["pl", "--period", "2026", "--pdf", &path]),
        Report::Bs => args(&["bs", "--pdf", &path]),
        Report::Bal => args(&["bal", &format!("--output-file={path}")]),
        Report::Reg => args(&["reg", "-o", &path]),
    };
    abo(&books, today, &argv);
    prop_assert_eq!((head(&books), snapshot()), before, "{:?} changed the books", argv);
}

/// Every amount a command's JSON holds is `{quantity, commodity}`: the
/// number to its commodity's places, the commodity apart; never money run
/// together in one string, nor any text of how to write it, which is the
/// reader's to choose.
#[proptest(cases(12))]
fn amounts_in_json_are_quantity_and_commodity(#[strategy(plan())] plan: Vec<Step>) {
    let (_parent, books, today) = after(&plan);
    let m = store::Store::open(&books).unwrap().books;
    let mut commands: Vec<Vec<String>> = [
        &["invoices"][..], &["invoices", "--open"], &["price"], &["pl"], &["bs"], &["payment-options"],
        &["config"], &["account"], &["commodity"], &["log"], &["check"],
    ]
    .iter()
    .map(|a| args(a))
    .collect();
    for a in m.accounts.iter().filter(|a| a.starts_with("Assets:")) {
        commands.push(args(&["reconcile", "--account", a, "--balance", "1"]));
    }
    // `1 760.00 EUR`: a number, its thousands apart or not, then a code.
    let run_together = |s: &str| {
        s.rsplit_once(' ').is_some_and(|(q, c)| c.len() >= 3 && c.bytes().all(|b| b.is_ascii_uppercase()) && q.replace([' ', '\''], "").parse::<Decimal>().is_ok())
    };
    fn walk(v: &serde_json::Value, key: &str, out: &mut Vec<(String, serde_json::Value)>) {
        match v {
            serde_json::Value::Object(o) => {
                if o.contains_key("quantity") {
                    out.push((key.into(), v.clone()));
                }
                for (k, x) in o {
                    walk(x, k, out);
                }
            }
            serde_json::Value::Array(a) => a.iter().for_each(|x| walk(x, key, out)),
            _ => out.push((key.into(), v.clone())),
        }
    }
    for a in &commands {
        let o = abo(&books, today, a);
        let Some(json) = o.json else { continue };
        let mut found = vec![];
        walk(&json, "", &mut found);
        for (key, v) in found {
            if let Some(o) = v.as_object() {
                let keys: BTreeSet<&str> = o.keys().map(String::as_str).collect();
                prop_assert_eq!(keys, BTreeSet::from(["commodity", "quantity"]), "{:?}: {}", a, v);
                let commodity = o["commodity"].as_str().unwrap();
                let q: Decimal = o["quantity"].as_str().unwrap().parse().unwrap();
                // A price is as it was declared, to more places where it has them.
                let exact = q.scale() == m.places(commodity) || a[0] == "price" && q.scale() > m.places(commodity);
                prop_assert!(exact, "{:?}: {} is not to {}'s places", a, v, commodity);
            } else if let Some(s) = v.as_str() {
                prop_assert!(!run_together(s), "{:?}: {} holds {:?}, money run together", a, key, s);
                // In what shows money, a bare number is a quantity, its
                // commodity beside it; a posting's `ref`, ENTRY.N, looks like one.
                let money = ["invoices", "price", "pl", "bs", "reconcile"].contains(&a[0].as_str());
                // Names are text, whatever they say: a company called 6.
                let text = ["ref", "quantity", "company", "customer", "description", "label", "title"];
                prop_assert!(!money || s.parse::<Decimal>().is_err() || text.contains(&key.as_str()), "{:?}: {} holds {:?}, a number with no commodity", a, key, s);
            }
        }
    }
}

/// What cannot be read as a date ends abo with 2, as a flag it does not
/// know: a usage error, not a refusal of a change never asked for.
#[proptest(cases(16))]
fn an_unreadable_date_exits_2(#[strategy("[a-z0-9 -]{0,10}")] junk: String, #[strategy(0usize..7)] which: usize) {
    let (_parent, books) = opened();
    let date = format!("x{junk}");
    let argv = match which {
        0 => args(&["post", "--desc", "d", "--date", &date, "Assets:Bank=1", "Equity:Opening=-1"]),
        1 => args(&["pay", "1", "--date", &date]),
        2 => args(&["revert", "1", "--date", &date]),
        3 => args(&["write-off", "1", "--to", "Expenses:Other", "--date", &date]),
        4 => args(&["credit", "1", "--date", &date]),
        5 => args(&["record", "--account", "Assets:Bank", "--balance", "0", "--date", &date]),
        _ => args(&["invoice", "--to", "C", "--item", "1|1|x", "--date", &date]),
    };
    let o = abo(&books, start(), &argv);
    prop_assert_eq!(o.code, Some(2), "{:?}: {}", argv, o.stderr);
}

/// G-N2: who wrote a comment, and when, is the writer and date of the log
/// line that added it — whoever comments after, through any undo, redo or
/// restore, and read again from the log alone, the state kept in `.abo/`
/// taken out.
#[test]
fn comments_are_signed_by_their_line() {
    let (_parent, books) = opened();
    let o = abo(&books, start(), &args(&["bill", "--desc", "Pens", "--", "Expenses:Hosting=12.00", "Liabilities:Payable=-12.00"]));
    assert!(o.ok, "{}", o.stderr);
    let comment = |who: &str, when: &str, a: &[&str]| {
        let o = Command::new(exe())
            .arg("--json")
            .args(a)
            .current_dir(&books)
            .env("ABO_TODAY", start().to_string())
            .env("GIT_AUTHOR_NAME", who)
            .env("GIT_AUTHOR_EMAIL", format!("{}@example.invalid", who.to_lowercase()))
            .env("GIT_AUTHOR_DATE", when)
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    };
    // Alike in their lines, so that git could take one's for another's.
    comment("Ann", "1764590400 +0100", &["comment", "1", "ok"]);
    comment("Bea", "1764594000 +0100", &["comment", "1", "ok"]);
    comment("Cy", "1764597600 +0100", &["comment", "1", "Note: ask"]);
    comment("Ann", "1764601200 +0100", &["uncomment", "1"]);
    // Undone and redone by others, taken out and put back: still theirs.
    comment("Dan", "1764604800 +0100", &["uncomment", "2"]);
    comment("Eve", "1764608400 +0100", &["undo"]);
    comment("Fay", "1764612000 +0100", &["undo"]);
    comment("Gil", "1764615600 +0100", &["undo"]);
    std::fs::write(books.join("journal/2025.journal"), "").unwrap();
    comment("Hal", "1764619200 +0100", &["restore"]);
    std::fs::remove_dir_all(books.join(".abo")).unwrap();
    let o = abo(&books, start(), &args(&["comments"]));
    let got: Vec<(u64, String, String, String)> = o.json.unwrap()["comments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (c["id"].as_u64().unwrap(), c["by"].as_str().unwrap().into(), c["at"].as_str().unwrap().into(), c["text"].as_str().unwrap().into()))
        .collect();
    assert_eq!(got, vec![(2, "Bea".into(), "2025-12-01T13:00:00Z".into(), "ok".into()), (3, "Cy".into(), "2025-12-01T14:00:00Z".into(), "Note: ask".into())]);
}

/// Every command abo tells a reader to type, in a message or the help, is
/// written in backticks, and reads as a command abo takes: its blanks, a
/// format's `{name}` and a reader's `<what>`, filled in as below. A command
/// named in words, `abo record` say, reads as far as it goes. The commands
/// a test is told to type are run too, where the regression tests meet them
/// (tests/regressions.rs, `typed`).
#[test]
fn every_command_abo_suggests_reads() {
    let subcommands: Vec<String> = crate::cli::command().get_subcommands().map(|c| c.get_name().to_string()).collect();
    let tick = crate::suggested::tick();
    let named = regex::Regex::new(r"\babo ([a-z][a-z-]*)").unwrap();
    let blank = regex::Regex::new(r"<[^>]+>|\.\.\.").unwrap();
    let mut wrong = vec![];
    let mut files = vec![];
    let mut dirs = vec![std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/src"))];
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                dirs.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") && !["tests.rs", "cli_tests.rs"].contains(&p.file_name().unwrap().to_str().unwrap()) {
                files.push(p);
            }
        }
    }
    for p in files {
        let help = p.ends_with("cli/args.rs");
        for (i, line) in std::fs::read_to_string(&p).unwrap().lines().enumerate() {
            let t = line.trim_start();
            // What a reader sees: a string, or the help's doc comments.
            let said = if help && t.starts_with("///") { true } else { !t.starts_with("//") && t.contains('"') && !t.contains("assert") && !line.ends_with("// not said") };
            if !said {
                continue;
            }
            let at = format!("{}:{}", p.strip_prefix(env!("CARGO_MANIFEST_DIR")).unwrap().display(), i + 1);
            let ticked: Vec<std::ops::Range<usize>> = tick.find_iter(line).map(|m| m.range()).collect();
            for m in named.captures_iter(line) {
                let whole = m.get(0).unwrap();
                if subcommands.contains(&m[1].to_string()) && !ticked.iter().any(|r| r.contains(&whole.start())) {
                    wrong.push(format!("{at}: {:?} names a command outside backticks", whole.as_str()));
                }
            }
            for c in tick.captures_iter(line) {
                // Complete, but for what the help says of the command's own
                // words: nothing offered has a blank (G-O16).
                if !help && blank.is_match(&c[1]) {
                    wrong.push(format!("{at}: `{}` has a blank", &c[1]));
                }
                let typed = crate::suggested::fill(&c[1]);
                // One that changes the books, whole, stands nowhere in a
                // sentence: it is offered by its words, once tried (G-O16).
                // But for those no trial can make: a home's own, git's.
                let w: Vec<&str> = typed.split(' ').collect();
                let reads = ["check", "log", "balance", "pl", "bs", "invoices", "bills", "entries", "comments", "register", "reconcile", "receive", "git"].contains(w.get(1).unwrap_or(&"")) || w.get(2) == Some(&"list");
                if !help && w[0] == "abo" && !reads && !typed.contains("--help") && !crate::suggested::named(&w.iter().map(|w| w.to_string()).collect::<Vec<_>>()) {
                    wrong.push(format!("{at}: `{}` is offered in a sentence, untried: give the refusal its words, `Subject::Do` or `First`", &c[1]));
                }
                let argv = match crate::suggested::words(&typed) {
                    Some(a) => a,
                    None => {
                        wrong.push(format!("{at}: `{}` does not split into words", &c[1]));
                        continue;
                    }
                };
                match crate::cli::command().try_get_matches_from(&argv) {
                    Ok(_) => {}
                    Err(e) if matches!(e.kind(), clap::error::ErrorKind::DisplayHelp | clap::error::ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand) => {}
                    // A command named, with its flags, not given: as far as
                    // it goes, every word one abo knows.
                    Err(e) if !matches!(e.kind(), clap::error::ErrorKind::UnknownArgument | clap::error::ErrorKind::InvalidSubcommand) && crate::suggested::named(&argv) => {}
                    Err(e) => wrong.push(format!("{at}: `{}`, filled in as {argv:?}: {}", &c[1], e.to_string().lines().next().unwrap_or_default())),
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{} commands abo suggests do not read:\n{}", wrong.len(), wrong.join("\n"));
}

fn git_at(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git").args(args).current_dir(dir).output().unwrap();
    assert!(o.status.success(), "git {args:?} in {}: {}", dir.display(), String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

/// A program that ends with its input unread gives its answer, and abo
/// writes to none but by `repo::fed`: a git that failed as abo wrote to it
/// ended abo by the closed pipe, with nothing said and the change made.
#[cfg(unix)]
#[test]
fn a_program_that_ends_early_does_not_end_abo() {
    let o = crate::repo::fed(Command::new("sh").args(["-c", "echo why >&2; exit 3"]), vec![b'x'; 1 << 22]).unwrap();
    assert_eq!((o.status.code(), &o.stderr[..]), (Some(3), &b"why\n"[..]));
    let (mut dirs, mut wrong) = (vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("src")], vec![]);
    while let Some(d) = dirs.pop() {
        for p in std::fs::read_dir(d).unwrap().flatten().map(|e| e.path()) {
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            if p.is_dir() {
                dirs.push(p);
            } else if name.ends_with(".rs") && !name.contains("tests") && name != "repo.rs" && std::fs::read_to_string(&p).unwrap().replace("std::process::", "").contains("stdin(Stdio::piped") {
                wrong.push(p);
            }
        }
    }
    assert!(wrong.is_empty(), "a program is written to other than by repo::fed: {wrong:?}");
}

/// Every command git is given in a change fails in turn, undone or done:
/// said made exactly when it is made, with what failed after (G-O19).
#[cfg(unix)]
#[test]
fn a_change_made_is_never_said_to_have_failed() {
    use std::os::unix::fs::PermissionsExt as _;
    let (parent, books) = opened();
    for a in [&["commodity", "add", "CHF", "2"][..], &["post", "--desc", "Pens", "Expenses:Hosting 1", "Assets:Bank"]] {
        assert!(abo(&books, start(), &args(a)).ok);
    }
    let real = crate::found("git").unwrap();
    let bin = parent.0.join("bin");
    std::fs::create_dir(&bin).unwrap();
    let n = bin.join("n");
    // Git's own calls of git are not abo's.
    std::fs::write(bin.join("git"), format!("#!/bin/bash\n[ -n \"$ABO_IN\" ] && exec '{r}' \"$@\"\nexport ABO_IN=1\nread n 2>/dev/null < '{n}' || n=0; n=$((n + 1)); echo $n > '{n}'\n[ $n = $ABO_AT ] || exec '{r}' \"$@\"\n[ -n \"$ABO_DONE\" ] && '{r}' \"$@\" >/dev/null\necho 'made to fail' >&2; exit 1\n", r = real.display(), n = n.display())).unwrap();
    std::fs::set_permissions(bin.join("git"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    let copy = parent.0.join("copy");
    let mut after = 0;
    for command in [&["post", "--desc", "Ink", "Expenses:Hosting 2", "Assets:Bank"][..], &["account", "add", "Expenses:Car"], &["undo"]] {
        for done in ["", "1"] {
            for at in 1.. {
                let _ = std::fs::remove_dir_all(&copy);
                let _ = std::fs::remove_file(&n);
                std::fs::create_dir(&copy).unwrap();
                copy_into(&books, &copy, &[]).unwrap();
                let was = git_at(&copy, &["rev-parse", "HEAD"]);
                let o = abo_env(&copy, start(), &args(command), &[("PATH", path.clone()), ("ABO_AT", at.to_string()), ("ABO_DONE", done.into())]);
                let is = git_at(&copy, &["rev-parse", "HEAD"]) != was;
                assert_eq!(o.ok, is, "{command:?}, git call {at} failed{}: made {is}: {:?} {}", if done.is_empty() { "" } else { " once done" }, o.json, o.stderr);
                after += usize::from(is && o.stderr.contains("could not all be written"));
                // And the next abo finds the books whole.
                assert!(abo(&copy, start(), &args(&["check"])).ok, "{command:?}, git call {at}: {}", o.stderr);
                assert_eq!(git_at(&copy, &["status", "--porcelain"]), "", "{command:?}, git call {at}");
                if std::fs::read_to_string(&n).unwrap().trim().parse::<usize>().unwrap() < at {
                    break;
                }
            }
        }
    }
    assert!(after > 0, "nothing failed after a change was made");
}

/// The commands a setup's refusal names, each run as written in a copy of
/// that setup: abo then changes the books (G-O18).
#[cfg(unix)]
#[test]
fn the_mend_of_a_setup_mends_it() {
    let (parent, made) = opened();
    // Each in a directory of its own, where `at` is the copy refused.
    let setup = |name: &str, root: &Path| {
        let _ = std::fs::remove_dir_all(root);
        std::fs::create_dir(root).unwrap();
        let (own, home, at) = (root.join("own"), root.join("home.git"), root.join("at"));
        std::fs::create_dir(&own).unwrap();
        copy_into(&made, &own, &[]).unwrap();
        let branch = git_at(&own, &["symbolic-ref", "--short", "HEAD"]);
        let clone = |of: &Path, to: &Path, bare: bool| {
            git_at(root, &[&["clone", "-q"][..], if bare { &["--bare"] } else { &[] }, &[of.to_str().unwrap(), to.to_str().unwrap()]].concat());
        };
        if let Some(how) = name.strip_prefix("own, ") {
            git_at(&own, if how == "detached" { &["checkout", "-q", "--detach"] } else { &["checkout", "-q", "-b", "wip"] });
            return own;
        }
        if name == "clone of books" {
            clone(&own, &at, false);
            return at;
        }
        clone(&own, &home, true);
        if name != "clone of a backup" {
            assert!(abo(&home, start(), &args(&["receive", "--install"])).ok);
        }
        if name == "clone of a clone" {
            clone(&home, &root.join("first"), false);
            clone(&root.join("first"), &at, false);
            return at;
        }
        clone(&home, &at, false);
        match name {
            "clone, detached" => drop(git_at(&at, &["checkout", "-q", "--detach"])),
            "clone on a branch of its own" => drop(git_at(&at, &["checkout", "-q", "--no-track", "-b", "wip"])),
            "clone on another branch of the home's" => {
                git_at(&home, &["branch", "side"]);
                git_at(&at, &["fetch", "-q"]);
                git_at(&at, &["checkout", "-q", "--track", "origin/side"]);
                git_at(&at, &["branch", "-q", "-D", &branch]);
            }
            "made its own home, following one" => drop(git_at(&at, &["config", "abo.home", "self"])),
            "clone of a backup" => {}
            _ => unreachable!("{name}"),
        }
        at
    };
    let path = format!("{}:{}", exe().parent().unwrap().display(), std::env::var("PATH").unwrap());
    let add = args(&["account", "add", "Expenses:Car"]);
    let mut run = 0;
    for name in ["own, detached", "own, on another branch", "clone of books", "clone of a backup", "clone of a clone", "clone, detached", "clone on a branch of its own", "clone on another branch of the home's", "made its own home, following one"] {
        let root = parent.0.join("setup");
        let said = {
            let o = abo(&setup(name, &root), start(), &add);
            assert!(!o.ok, "{name}: taken");
            o.json.unwrap()["error"].as_str().unwrap().to_string()
        };
        let mends: Vec<&str> = said.split('`').skip(1).step_by(2).filter(|c| !c.ends_with("--help")).collect();
        assert!(!mends.is_empty(), "{name}: {said}");
        for mend in mends {
            let at = setup(name, &root);
            // Said to be run in the home.
            let dir = if mend == "abo receive --install" { root.join("home.git") } else { at.clone() };
            let o = Command::new("sh").args(["-c", mend]).current_dir(&dir).env("PATH", &path).output().unwrap();
            assert!(o.status.success(), "{name}: `{mend}`: {}\n{said}", String::from_utf8_lossy(&o.stderr));
            let o = abo(&at, start(), &add);
            assert!(o.ok, "{name}: after `{mend}`, refused: {:?}\nsaid: {said}", o.json);
            run += 1;
        }
    }
    assert!(run >= 9, "{run}");
}

/// But where a line ends in `// shown`, as it shortens the words to show
/// them, or in `// git's words`.
/// No code reads a refusal's sentence: what is offered, and what a page
/// says, is told from its rule and its values (G-O16).
pub fn sentences_read(src: &Path) -> Vec<String> {
    // A refusal's or a problem's sentence, an error's or a report's label.
    let read = regex::Regex::new(r#"\b(what|said|e\.to_string\(\)|p\.to_string\(\)|format!\("\{e(:#)?\}"\))\s*\.(as_str\(\)\s*\.)?(contains|starts_with|ends_with|strip_prefix|strip_suffix|rsplit_once|split_once)\w*\("#).unwrap();
    // A list that holds a thing, and a letter a word begins with.
    let listed = regex::Regex::new(r"said\.contains\((&line|prefix)\)|what\.starts_with\(\['a'").unwrap();
    let (mut dirs, mut wrong) = (vec![src.to_path_buf()], vec![]);
    while let Some(d) = dirs.pop() {
        for p in std::fs::read_dir(d).unwrap().flatten().map(|e| e.path()) {
            if p.is_dir() {
                dirs.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") && !p.to_string_lossy().contains("tests") {
                let text = std::fs::read_to_string(&p).unwrap();
                wrong.extend(text.lines().enumerate().filter(|(_, l)| !l.trim_start().starts_with("//") && !listed.is_match(l) && !l.ends_with("// git's words") && !l.ends_with("// shown") && read.is_match(l)).map(|(i, l)| format!("{}:{}: {}", p.display(), i + 1, l.trim())));
            }
        }
    }
    wrong
}

/// The mends a sentence names, each run as written, its blanks filled in.
#[test]
fn the_mends_named_in_sentences_mend() {
    use crate::mend::Mend;
    let (parent, made) = opened();
    let run = |at: &Path, m: Mend, blanks: &[(&str, &str)]| {
        let cmd = blanks.iter().fold(m.run(), |c, (b, v)| {
            assert!(c.contains(b), "{c}: no {b}");
            c.replace(b, v)
        });
        let o = Command::new("sh").args(["-c", &cmd]).current_dir(at).env("HOME", &parent.0).env_remove("GIT_CONFIG_GLOBAL").env_remove("XDG_CONFIG_HOME").output().unwrap();
        assert!(o.status.success(), "{cmd}: {}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8_lossy(&o.stdout).into_owned()
    };
    for everywhere in [true, false] {
        run(&made, Mend::Identity { everywhere }, &[("<name>", "Ann"), ("<email>", "ann@example.invalid")]);
        let at = if everywhere { parent.0.join(".gitconfig") } else { made.join(".git/config") };
        assert!(std::fs::read_to_string(at).unwrap().contains("email = ann@example.invalid"));
    }
    // A name that git would read as a pattern, or as ignored.
    std::fs::write(made.join(".git/info/exclude"), "*.log\n").unwrap();
    for (file, force) in [("my [a] note.txt", false), ("x.log", true)] {
        std::fs::write(made.join(file), "mine").unwrap();
        run(&made, Mend::Commit { file: file.into(), force }, &[]);
        assert_eq!(run(&made, Mend::Show { commit: "HEAD".into(), file: file.into() }, &[]), "mine");
        run(&made, Mend::TakeOut(file.into()), &[]);
        assert!(!made.join(file).exists());
    }
    git_at(&made, &["commit", "-q", "-m", "Taken out"]);
    let clone = parent.0.join("clone of");
    git_at(&parent.0, &["clone", "-q", made.to_str().unwrap(), clone.to_str().unwrap()]);
    let branch = git_at(&clone, &["symbolic-ref", "--short", "HEAD"]);
    git_at(&clone, &["branch", "--unset-upstream"]);
    run(&clone, Mend::Upstream, &[("<remote>", "origin"), ("<branch>", &branch)]);
    git_at(&made, &["commit", "-q", "--allow-empty", "-m", "After"]);
    run(&clone, Mend::Pull, &[]);
    assert_eq!(git_at(&clone, &["rev-parse", "HEAD"]), git_at(&made, &["rev-parse", "HEAD"]));
    git_at(&clone, &["reset", "-q", "--hard", "HEAD~2"]);
    run(&clone, Mend::TakeHistory, &[("<copy>", &crate::command::quoted(made.to_str().unwrap()))]);
    assert_eq!(git_at(&clone, &["rev-parse", "HEAD"]), git_at(&made, &["rev-parse", "HEAD"]));
}

/// Every command of git's that a sentence names is a `Mend`, written out for
/// the books it is for in one place (G-O18): none is typed in a sentence.
/// What git was doing as it failed is no command: `git show: ...`. The old
/// books' reader says what the abo that kept them said.
pub fn commands_typed(src: &Path) -> Vec<String> {
    let typed = regex::Regex::new(r#"\bgit (-C|add|am|apply|branch|checkout|cherry-pick|clean|clone|commit|config|fetch|log|merge|mv|pull|push|rebase|remote|reset|restore|revert|rm|stash|switch|symbolic-ref|update-ref)\b[^:.]"#).unwrap();
    let (mut dirs, mut wrong) = (vec![src.to_path_buf()], vec![]);
    while let Some(d) = dirs.pop() {
        for p in std::fs::read_dir(d).unwrap().flatten().map(|e| e.path()) {
            let name = p.to_string_lossy();
            if p.is_dir() {
                dirs.push(p);
            } else if name.ends_with(".rs") && !name.contains("tests") && !name.ends_with("src/mend.rs") {
                let text = std::fs::read_to_string(&p).unwrap();
                // In a string, of a line that is no comment.
                let said = |l: &str| !l.trim_start().starts_with("//") && l.split('"').skip(1).step_by(2).any(|s| typed.is_match(s));
                wrong.extend(text.lines().enumerate().filter(|(_, l)| said(l)).map(|(i, l)| format!("{}:{}: {}", p.display(), i + 1, l.trim())));
            }
        }
    }
    wrong
}

#[test]
fn no_command_of_gits_is_typed_in_a_sentence() {
    let wrong = commands_typed(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")));
    assert!(wrong.is_empty(), "a command of git's in a sentence, and no Mend:\n{}", wrong.join("\n"));
}

#[test]
fn no_sentence_is_read_back() {
    let wrong = sentences_read(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")));
    assert!(wrong.is_empty(), "a refusal's sentence read:\n{}", wrong.join("\n"));
}

/// What a person slips in: the commands of a plan, each with one name in it
/// misspelt, or one commodity for another. Every offer made, its commands
/// run in turn in a copy of the books, is taken, the last of them too
/// (G-O16).
#[proptest(cases(12))]
fn an_offer_is_taken_whole(#[strategy(plan())] plan: Vec<Step>, slips: Vec<(proptest::sample::Index, proptest::sample::Index)>) {
    let (parent, books, today) = after(&plan[..plan.len() / 2]);
    let src = parent.0.join("scans");
    let m = store::Store::open(&books).unwrap().books;
    let slip = regex::Regex::new(r"(Assets|Expenses|Income|Liabilities)(:[A-Za-z]+)+|\b[A-Z]{3}\b").unwrap();
    for (step, (at, how)) in plan[plan.len() / 2..].iter().zip(&slips) {
        let Some(op) = mt::op(&step.draw, &m, today) else { continue };
        let mut argv = command(&op, &m, &src).0;
        let named: Vec<(usize, std::ops::Range<usize>)> = argv.iter().enumerate().flat_map(|(i, w)| slip.find_iter(w).map(move |x| (i, x.range()))).collect();
        if named.is_empty() || argv.iter().any(|a| a.contains('\0')) {
            continue;
        }
        let (i, r) = at.get(&named).clone();
        let name = argv[i][r.clone()].to_string();
        let slipped = match how.index(3) {
            0 if name.len() > 3 => name[..name.len() - 1].to_string(),
            1 => name.to_lowercase(),
            _ if name.len() == 3 => if name == "USD" { "BTC".into() } else { "USD".into() },
            _ => format!("{name}s"),
        };
        argv[i].replace_range(r, &slipped);
        // As a person reads it, not as --json gives it.
        let typed = |dir: &Path, argv: &[String]| Command::new(exe()).args(argv).current_dir(dir).env("ABO_TODAY", today.to_string()).stdin(std::process::Stdio::null()).output().unwrap();
        let copy = parent.0.join("typed");
        let fresh = || {
            let _ = std::fs::remove_dir_all(&copy);
            std::fs::create_dir(&copy).unwrap();
            copy_into(&books, &copy, &[]).unwrap();
        };
        fresh();
        let o = typed(&copy, &argv);
        let said = String::from_utf8_lossy(&o.stderr).into_owned();
        let Some(offers) = said.split("Try:\n").nth(1) else { continue };
        for line in offers.lines().take_while(|l| l.starts_with("  ")).filter(|l| !l.starts_with("    ")) {
            let mut run: Vec<Vec<String>> = line.split('`').skip(1).step_by(2).map(|c| crate::command::unshell(c).unwrap()).collect();
            if line.contains("first, then this again") {
                run.push(argv.clone());
            }
            // Refused still, as it says: all but its last is taken.
            let still = line.ends_with(", which is refused still:").then(|| run.pop().unwrap());
            fresh();
            for c in run {
                let o = typed(&copy, &c);
                prop_assert!(o.status.success(), "{:?} was offered\n{}\nand {:?} is refused: {}", argv, line, c, String::from_utf8_lossy(&o.stderr));
            }
            if let Some(c) = still {
                prop_assert!(!typed(&copy, &c).status.success(), "{:?} was offered as refused still, and is taken", c);
            }
        }
    }
}

/// An error thrown away says why that is safe, in a comment at it: one that
/// was not, `abo receive --install`'s hook not written, had abo say it was
/// done. A file taken out that may not be there says it itself.
pub fn ignored_errors(src: &Path) -> Vec<String> {
    let (mut dirs, mut wrong) = (vec![src.to_path_buf()], vec![]);
    while let Some(d) = dirs.pop() {
        for p in std::fs::read_dir(d).unwrap().flatten().map(|e| e.path()) {
            let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
            if p.is_dir() {
                dirs.push(p);
            } else if name.ends_with(".rs") && !name.contains("tests") {
                let text = std::fs::read_to_string(&p).unwrap();
                let lines: Vec<&str> = text.lines().collect();
                let said = |i: usize| lines[i].contains("//") || i > 0 && (lines[i - 1].trim_start().starts_with("//") || lines[i - 1].trim_start().starts_with("#["));
                wrong.extend((0..lines.len()).filter(|&i| lines[i].contains("let _ =") && !lines[i].contains("remove_") && !said(i)).map(|i| format!("{}:{}: {}", p.display(), i + 1, lines[i].trim())));
            }
        }
    }
    wrong
}

#[test]
fn no_error_is_ignored_unsaid() {
    let wrong = ignored_errors(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")));
    assert!(wrong.is_empty(), "errors ignored with no reason given:\n{}", wrong.join("\n"));
}

/// Every path the books hold, but under `corporate/` and the log, with its blob: what
/// the corporate commands may not change.
fn outside_corporate(books: &Path) -> Vec<String> {
    // The log aside: a corporate command appends its line (MODEL.md §5.4).
    let ours = |p: &str| p.starts_with("corporate/") || p == crate::log::PATH;
    crate::repo::git_in(books, &["ls-tree", "-r", "-z", "HEAD"]).unwrap().split('\0').filter(|l| !l.is_empty() && !ours(l.split('\t').nth(1).unwrap_or_default())).map(String::from).collect()
}

/// What a directory holds, by name, through every directory under it, no
/// link followed.
fn everything(dir: &Path) -> BTreeSet<PathBuf> {
    let mut all = BTreeSet::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if e.file_type().unwrap().is_dir() {
            all.extend(everything(&p));
        }
        all.insert(p);
    }
    all
}

/// A path as anyone might give one: `corporate/` first or not, names
/// that pass and names that do not, and one through a symbolic link.
fn corporate_path() -> impl Strategy<Value = String> {
    let name = prop_oneof![
        4 => prop::sample::select(vec!["a", "A", "b c", "minutes", "evil", "aΣ", "aσ", "ß", "SS", "*", "[a]", "a?", "x~", "Ma\u{308}rz", "M\u{e4}rz"]).prop_map(String::from),
        2 => prop::sample::select(vec!["..", ".", "", ".git", ".keep", "x.", "x ", "x\u{a0}", "a\\b", "\u{202E}x", "a\nb"]).prop_map(String::from),
        1 => arg_text(),
    ];
    (prop::sample::select(vec!["corporate/", "corporate/", "corporate/", "", "/", "corporate", "../"]), vec(name, 0..4), any::<bool>()).prop_map(|(first, names, into)| format!("{first}{}{}", names.join("/"), if into { "/" } else { "" }))
}

/// G-C1: whatever paths the corporate commands are given — `..`, `.git`,
/// a symbolic link out of the books — every path they write is under
/// `corporate/`, made of names that pass, or a `.keep`: nothing else in the
/// books changes, and nothing outside them.
#[proptest(cases(12))]
fn corporate_paths_stay_inside(#[strategy(vec((0usize..4, corporate_path(), corporate_path(), any::<bool>()), 1..8))] steps: Vec<(usize, String, String, bool)>) {
    let (parent, books) = opened();
    let sources = parent.0.join("sources");
    std::fs::create_dir_all(&sources).unwrap();
    for n in ["ok.pdf", ".hidden"] {
        std::fs::write(sources.join(n), "%PDF-1.4\n").unwrap();
    }
    let ok = abo(&books, start(), &args(&["corporate", "mkdir", "corporate/a"]));
    prop_assert!(ok.ok, "{}", ok.stderr);
    // A link in the books: every command refused until it is gone (MODEL.md §10).
    // Made where a link is made without rights an administrator gives.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&parent.0, books.join("corporate/evil")).unwrap();
        let o = abo(&books, start(), &args(&["corporate", "mkdir", "corporate/b"]));
        prop_assert!(!o.ok && format!("{:?}{}", o.json, o.stderr).contains("corporate/evil is a symbolic link"), "{:?} {}", o.json, o.stderr);
        std::fs::remove_file(books.join("corporate/evil")).unwrap();
    }
    let (kept, around) = (outside_corporate(&books), everything(&parent.0).into_iter().filter(|p| !p.starts_with(&books)).collect::<BTreeSet<_>>());
    for (kind, a, b, hidden) in &steps {
        let given = match kind {
            0 => vec!["corporate".into(), "add".into(), "--".into(), sources.join(if *hidden { ".hidden" } else { "ok.pdf" }).display().to_string(), a.clone()],
            1 => vec!["corporate".into(), "mkdir".into(), "--".into(), a.clone()],
            2 => vec!["corporate".into(), "mv".into(), "--".into(), a.clone(), b.clone()],
            _ => vec!["corporate".into(), "rm".into(), "--".into(), a.clone()],
        };
        abo(&books, start(), &given);
        prop_assert_eq!(&outside_corporate(&books), &kept, "{:?}", given);
        let now: BTreeSet<PathBuf> = everything(&parent.0).into_iter().filter(|p| !p.starts_with(&books)).collect();
        prop_assert_eq!(&now, &around, "{:?} wrote outside the books", given);
        let tree = crate::corporate::files(&books).unwrap();
        for p in tree.keys() {
            let names: Vec<&str> = p.split('/').skip(1).collect();
            let (last, dirs) = names.split_last().unwrap();
            prop_assert!(dirs.iter().all(|n| crate::corporate::bad_name(n).is_none()) && (*last == crate::corporate::KEEP || crate::corporate::bad_name(last).is_none()), "{:?} wrote {}", given, p);
            prop_assert_eq!(&crate::corporate::nfc(p), p, "{:?} wrote a name not in NFC", given);
        }
        // No two names in a directory the same but for case.
        let mut seen = std::collections::BTreeMap::new();
        for p in tree.keys() {
            let mut at = p.as_str();
            while let Some((d, n)) = at.rsplit_once('/') {
                let was = seen.insert((d.to_string(), crate::corporate::folded(n)), n.to_string());
                prop_assert!(was.as_deref().is_none_or(|w| w == n), "{:?}: {}/{} beside {:?}", given, d, n, was);
                at = d;
            }
        }
    }
}


/// New books, their directories taken out at once: the tree from nothing.
fn opened_bare() -> (Dir, PathBuf) {
    let (parent, books) = opened();
    let layout: Vec<String> = crate::corporate::LAYOUT.iter().map(|d| format!("corporate/{d}")).collect();
    let o = abo(&books, start(), &args(&["corporate", "rm"].into_iter().chain(layout.iter().map(String::as_str)).collect::<Vec<_>>()));
    assert!(o.ok, "{}", o.stderr);
    assert!(crate::corporate::files(&books).unwrap().is_empty());
    (parent, books)
}

/// G-C2: each corporate command changes its part of the tree and nothing
/// else, or refuses and changes nothing; every directory holds `.keep`;
/// undo takes one back; and the log makes the tree again (G-O8).
#[test]
fn corporate_commands_change_only_their_tree() {
    let (parent, books) = opened_bare();
    let state = store::Store::open(&books).unwrap().books;
    let kept = outside_corporate(&books);
    for (n, bytes) in [("articles.pdf", "%PDF-1.4\na"), ("extract.pdf", "%PDF-1.4\nb"), ("Articles.pdf", "%PDF-1.4\nc")] {
        std::fs::write(parent.0.join(n), bytes).unwrap();
    }
    let src = |n: &str| parent.0.join(n).display().to_string();
    let tree = || crate::corporate::files(&books).unwrap().into_keys().collect::<Vec<_>>();
    let every_dir_kept = |t: &[String]| t.iter().all(|p| {
        let mut d = p.rsplit_once('/').unwrap().0;
        loop {
            if d == "corporate" { return true; }
            if !t.contains(&format!("{d}/.keep")) { return false; }
            d = d.rsplit_once('/').unwrap().0;
        }
    });
    let take = |a: &[&str], then: &[&str]| {
        let o = abo(&books, start(), &args(a));
        assert!(o.ok, "{a:?}: {}", o.stderr);
        assert_eq!(tree(), then.iter().map(|s| s.to_string()).collect::<Vec<_>>(), "{a:?}");
        assert!(every_dir_kept(&tree()), "{a:?}");
        assert_eq!(store::Store::open(&books).unwrap().books, state, "{a:?}");
        assert_eq!(outside_corporate(&books), kept, "{a:?}");
    };
    let refuse = |a: &[&str]| {
        let (before, files) = (head(&books), tree());
        let o = abo(&books, start(), &args(a));
        assert!(!o.ok, "{a:?} was taken");
        assert_eq!((head(&books), tree()), (before, files), "{a:?}");
        assert_eq!(crate::repo::git_in(&books, &["status", "--porcelain"]).unwrap(), "", "{a:?}");
    };
    take(&["corporate", "add", &src("articles.pdf"), &src("extract.pdf"), "corporate/statutes/2024"], &[
        "corporate/statutes/.keep", "corporate/statutes/2024/.keep", "corporate/statutes/2024/articles.pdf", "corporate/statutes/2024/extract.pdf",
    ]);
    refuse(&["corporate", "add", &src("articles.pdf"), "corporate/statutes/2024"]);
    refuse(&["corporate", "add", &src("Articles.pdf"), "corporate/statutes/2024"]);
    refuse(&["corporate", "add", &src("articles.pdf"), "statutes"]);
    take(&["corporate", "mkdir", "corporate/minutes"], &[
        "corporate/minutes/.keep", "corporate/statutes/.keep", "corporate/statutes/2024/.keep", "corporate/statutes/2024/articles.pdf", "corporate/statutes/2024/extract.pdf",
    ]);
    refuse(&["corporate", "mkdir", "corporate/minutes"]);
    refuse(&["corporate", "mkdir", "corporate/Minutes"]);
    refuse(&["corporate", "mv", "corporate/statutes", "corporate/statutes/2024"]);
    refuse(&["corporate", "mv", "corporate", "corporate/minutes"]);
    refuse(&["corporate", "mv", "corporate/nothing", "corporate/minutes"]);
    refuse(&["corporate", "rm", "corporate"]);
    refuse(&["corporate", "rm", "corporate/nothing"]);
    take(&["corporate", "mv", "corporate/statutes/2024/extract.pdf", "corporate/minutes"], &[
        "corporate/minutes/.keep", "corporate/minutes/extract.pdf", "corporate/statutes/.keep", "corporate/statutes/2024/.keep", "corporate/statutes/2024/articles.pdf",
    ]);
    refuse(&["corporate", "mv", "corporate/minutes/extract.pdf", "corporate/statutes/2024/articles.pdf"]);
    take(&["corporate", "mv", "corporate/statutes", "corporate/minutes"], &[
        "corporate/minutes/.keep", "corporate/minutes/extract.pdf", "corporate/minutes/statutes/.keep", "corporate/minutes/statutes/2024/.keep", "corporate/minutes/statutes/2024/articles.pdf",
    ]);
    take(&["corporate", "mv", "corporate/minutes/extract.pdf", "corporate/registry/2025/extract.pdf"], &[
        "corporate/minutes/.keep", "corporate/minutes/statutes/.keep", "corporate/minutes/statutes/2024/.keep", "corporate/minutes/statutes/2024/articles.pdf",
        "corporate/registry/.keep", "corporate/registry/2025/.keep", "corporate/registry/2025/extract.pdf",
    ]);
    take(&["corporate", "rm", "corporate/minutes/statutes"], &["corporate/minutes/.keep", "corporate/registry/.keep", "corporate/registry/2025/.keep", "corporate/registry/2025/extract.pdf"]);
    refuse(&["corporate", "mv", "corporate/registry/2025", "corporate/registry"]);
    refuse(&["corporate", "mkdir", "corporate/REGISTRY"]);
    assert!(!books.join("corporate/minutes/statutes").exists());
    take(&["undo"], &[
        "corporate/minutes/.keep", "corporate/minutes/statutes/.keep", "corporate/minutes/statutes/2024/.keep", "corporate/minutes/statutes/2024/articles.pdf",
        "corporate/registry/.keep", "corporate/registry/2025/.keep", "corporate/registry/2025/extract.pdf",
    ]);
    // Into a directory that is not there, named with a slash after it.
    take(&["corporate", "mv", "corporate/registry/2025/extract.pdf", "corporate/old/"], &[
        "corporate/minutes/.keep", "corporate/minutes/statutes/.keep", "corporate/minutes/statutes/2024/.keep", "corporate/minutes/statutes/2024/articles.pdf",
        "corporate/old/.keep", "corporate/old/extract.pdf", "corporate/registry/.keep", "corporate/registry/2025/.keep",
    ]);
    // Names git would read as patterns are refused; one its .gitignore
    // names, beside files it does not track: those are neither committed
    // nor taken out.
    let t0 = [
        "corporate/minutes/.keep", "corporate/minutes/statutes/.keep", "corporate/minutes/statutes/2024/.keep", "corporate/minutes/statutes/2024/articles.pdf",
        "corporate/old/.keep", "corporate/old/extract.pdf", "corporate/registry/.keep", "corporate/registry/2025/.keep",
    ];
    for n in ["corporate/old/.env", "corporate/old/d"] {
        std::fs::write(books.join(n), "untracked").unwrap();
    }
    for n in ["*", "[d] x.pdf", "contract~"] {
        std::fs::write(parent.0.join(n), n).unwrap();
    }
    for n in ["*", "[d] x.pdf"] {
        let o = abo(&books, start(), &args(&["corporate", "add", &src(n), "corporate/old"]));
        assert!(!o.ok && format!("{:?}{}", o.json, o.stderr).contains("reads as more than a letter"), "{:?} {}", o.json, o.stderr);
    }
    take(&["corporate", "add", &src("contract~"), "corporate/old"], &[
        "corporate/minutes/.keep", "corporate/minutes/statutes/.keep", "corporate/minutes/statutes/2024/.keep", "corporate/minutes/statutes/2024/articles.pdf",
        "corporate/old/.keep", "corporate/old/contract~", "corporate/old/extract.pdf", "corporate/registry/.keep", "corporate/registry/2025/.keep",
    ]);
    take(&["undo"], &t0);
    for n in ["corporate/old/.env", "corporate/old/d"] {
        assert_eq!(std::fs::read_to_string(books.join(n)).unwrap(), "untracked");
        std::fs::remove_file(books.join(n)).unwrap();
    }
    refuse(&["corporate", "rm", "corporate/old/.keep"]);
    // Committed by hand: a directory without .keep, a name abo would not
    // give. Moved, each directory gets one; the name is taken away all the
    // same. A symbolic link committed holds every command up until it goes.
    std::fs::create_dir_all(books.join("corporate/hand/deep")).unwrap();
    std::fs::write(books.join("corporate/hand/deep/a.pdf"), "a").unwrap();
    std::fs::write(books.join("corporate/hand/bad."), "b").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("../../abo.toml", books.join("corporate/hand/link")).unwrap();
    crate::repo::git_in(&books, &["add", "corporate"]).unwrap();
    crate::repo::git_in(&books, &["commit", "-q", "-m", "By hand"]).unwrap();
    #[cfg(unix)]
    {
        refuse(&["corporate", "rm", "corporate/hand/bad."]);
        crate::repo::git_in(&books, &["rm", "-q", "corporate/hand/link"]).unwrap();
        crate::repo::git_in(&books, &["commit", "-q", "-m", "Link out"]).unwrap();
    }
    let o = abo(&books, start(), &args(&["corporate", "rm", "corporate/hand/bad."]));
    assert!(o.ok, "{}", o.stderr);
    assert!(books.join("abo.toml").is_file());
    take(&["corporate", "mv", "corporate/hand", "corporate/kept"], &[
        "corporate/kept/.keep", "corporate/kept/deep/.keep", "corporate/kept/deep/a.pdf", "corporate/minutes/.keep", "corporate/minutes/statutes/.keep", "corporate/minutes/statutes/2024/.keep",
        "corporate/minutes/statutes/2024/articles.pdf", "corporate/old/.keep", "corporate/old/extract.pdf", "corporate/registry/.keep", "corporate/registry/2025/.keep",
    ]);
    // Commits abo did not make are outside the log (G-O8): up to the one made by hand, it makes the tree again.
    let by_hand = crate::repo::git_in(&books, &["log", "--format=%H", "--grep=^By hand$"]).unwrap();
    let before = format!("{}~1", by_hand.trim());
    let (_again_parent, again) = {
        let copy = parent.0.join("copy");
        crate::repo::git_in(&parent.0, &["clone", "-q", books.to_str().unwrap(), copy.to_str().unwrap()]).unwrap();
        crate::repo::git_in(&copy, &["reset", "-q", "--hard", &before]).unwrap();
        replayed(&copy, start()).unwrap()
    };
    assert_eq!(crate::repo::git_in(&again, &["ls-tree", "-r", "HEAD", "--", "corporate"]).unwrap(), crate::repo::git_in(&books, &["ls-tree", "-r", &before, "--", "corporate"]).unwrap());

    // A name however it is written, `ä` as a Mac writes it, `a` and a mark,
    // or as it is typed: kept as typed (NFC), one name either way, found
    // either way. Several moved or taken out are one commit.
    let (parent, books) = opened_bare();
    let mac = parent.0.join("Ma\u{308}rz.pdf");
    std::fs::write(&mac, "mac").unwrap();
    std::fs::write(parent.0.join("M\u{e4}rz.pdf"), "typed").unwrap();
    std::fs::write(parent.0.join("b.pdf"), "b").unwrap();
    let run = |a: &[&str]| abo(&books, start(), &args(a));
    assert!(run(&["corporate", "add", mac.to_str().unwrap(), &parent.0.join("b.pdf").display().to_string(), "corporate/Ma\u{308}rz"]).ok);
    let tree = || crate::corporate::files(&books).unwrap().into_keys().collect::<Vec<_>>();
    assert_eq!(tree(), ["corporate/M\u{e4}rz/.keep", "corporate/M\u{e4}rz/M\u{e4}rz.pdf", "corporate/M\u{e4}rz/b.pdf"]);
    let before = head(&books);
    assert!(!run(&["corporate", "add", &parent.0.join("M\u{e4}rz.pdf").display().to_string(), "corporate/M\u{e4}rz"]).ok);
    assert_eq!(head(&books), before);
    assert!(run(&["corporate", "mv", "corporate/Ma\u{308}rz/Ma\u{308}rz.pdf", "corporate/Ma\u{308}rz/b.pdf", "corporate/old"]).ok);
    assert_eq!(tree(), ["corporate/M\u{e4}rz/.keep", "corporate/old/.keep", "corporate/old/M\u{e4}rz.pdf", "corporate/old/b.pdf"]);
    assert_eq!(crate::repo::git_in(&books, &["rev-list", "--count", &format!("{}..HEAD", before.trim())]).unwrap().trim(), "1");
    assert!(!run(&["corporate", "mv", "corporate/old", "corporate/old/b.pdf", "corporate/M\u{e4}rz"]).ok);
    assert!(run(&["corporate", "rm", "corporate/old/M\u{e4}rz.pdf", "corporate/M\u{e4}rz"]).ok);
    assert_eq!(tree(), ["corporate/old/.keep", "corporate/old/b.pdf"]);
    assert_eq!(crate::repo::git_in(&books, &["rev-list", "--count", &format!("{}..HEAD", before.trim())]).unwrap().trim(), "2");
    assert!(run(&["undo"]).ok);
    assert_eq!(tree(), ["corporate/M\u{e4}rz/.keep", "corporate/old/.keep", "corporate/old/M\u{e4}rz.pdf", "corporate/old/b.pdf"]);
    let (_again_parent, again) = replayed(&books, start()).unwrap();
    assert_eq!(crate::repo::git_in(&again, &["ls-tree", "-r", "HEAD", "--", "corporate"]).unwrap(), crate::repo::git_in(&books, &["ls-tree", "-r", "HEAD", "--", "corporate"]).unwrap());

    // Committed by hand, both ways: two names the same once folded, which
    // nothing moved onto either may write over; a directory as a Mac writes
    // it, which a path typed finds, and a rename to how it is typed fixes.
    let (_parent, books) = opened_bare();
    for (p, b) in [("corporate/a\u{308}", "nfd"), ("corporate/\u{e4}", "nfc"), ("corporate/dup/A", "1"), ("corporate/dup/a", "2"), ("corporate/Pru\u{308}f/x", "x"), ("corporate/m/B\u{e4}r", "b")] {
        std::fs::create_dir_all(books.join(p).parent().unwrap()).unwrap();
        std::fs::write(books.join(p), b).unwrap();
    }
    crate::repo::git_in(&books, &["add", "corporate"]).unwrap();
    crate::repo::git_in(&books, &["commit", "-q", "-m", "By hand"]).unwrap();
    let run = |a: &[&str]| abo(&books, start(), &args(a));
    let refused = |a: &[&str]| {
        let before = head(&books);
        assert!(!run(a).ok, "{a:?} was taken");
        assert_eq!(head(&books), before, "{a:?}");
    };
    refused(&["corporate", "mv", "corporate/a\u{308}", "corporate/\u{e4}"]);
    refused(&["corporate", "mv", "corporate/dup/A", "corporate/dup/a"]);
    refused(&["corporate", "mv", "corporate/dup", "corporate/z"]);
    refused(&["corporate", "mv", "corporate/m/.keep", "corporate/k"]);
    refused(&["corporate", "rm", "corporate/m/B\u{e4}r", "corporate/m/Ba\u{308}r"]);
    assert_eq!(std::fs::read_to_string(books.join("corporate/\u{e4}")).unwrap(), "nfc");
    assert!(run(&["corporate", "mkdir", "corporate/Pr\u{fc}f/sub"]).ok);
    assert!(books.join("corporate/Pru\u{308}f/sub/.keep").is_file());
    assert!(run(&["corporate", "mv", "corporate/Pru\u{308}f", "corporate/Pr\u{fc}f"]).ok);
    let tree = crate::corporate::files(&books).unwrap().into_keys().filter(|p| p.contains("Pr")).collect::<Vec<_>>();
    assert_eq!(tree, ["corporate/Pr\u{fc}f/.keep", "corporate/Pr\u{fc}f/sub/.keep", "corporate/Pr\u{fc}f/x"]);
    // `ẞ` is `ß` is `SS` once folded.
    std::fs::write(_parent.0.join("\u{df}"), "s").unwrap();
    std::fs::write(_parent.0.join("\u{1e9e}"), "S").unwrap();
    assert!(run(&["corporate", "add", &_parent.0.join("\u{df}").display().to_string(), "corporate/sz"]).ok);
    refused(&["corporate", "add", &_parent.0.join("\u{1e9e}").display().to_string(), "corporate/sz"]);

    // Twins committed by hand stay theirs to settle, and hold nothing else
    // up; a move carrying them, or a name abo would not give, is refused;
    // a `.Keep` keeps its directory, beside which no `.keep` is written.
    for (p, b) in [("corporate/h/.Keep", "k"), ("corporate/h/f", "f"), ("corporate/w/\u{e4}/x", "x"), ("corporate/w/a\u{308}/y", "y"), ("corporate/c/K/x", "1"), ("corporate/c/k/y", "2"), ("corporate/b/x.", "b")] {
        std::fs::create_dir_all(books.join(p).parent().unwrap()).unwrap();
        std::fs::write(books.join(p), b).unwrap();
    }
    crate::repo::git_in(&books, &["add", "corporate"]).unwrap();
    crate::repo::git_in(&books, &["commit", "-q", "-m", "By hand again"]).unwrap();
    assert!(run(&["corporate", "add", &_parent.0.join("\u{df}").display().to_string(), "corporate/h"]).ok);
    assert!(!crate::corporate::files(&books).unwrap().contains_key("corporate/h/.keep"));
    refused(&["corporate", "mv", "corporate/w", "corporate/e"]);
    refused(&["corporate", "mv", "corporate/c", "corporate/e"]);
    refused(&["corporate", "mv", "corporate/b", "corporate/e"]);
    refused(&["corporate", "mv", "corporate/w/a\u{308}", "corporate/w/a\u{308}/"]);
    assert!(run(&["corporate", "mv", "corporate/b/x.", "corporate/b/x"]).ok);
    // A `.Keep` moves with its directory, as its keep; a directory `.keep`
    // committed by hand holds nothing up; a twin is not written into.
    assert!(run(&["corporate", "mv", "corporate/h", "corporate/hh"]).ok);
    assert!(crate::corporate::files(&books).unwrap().keys().filter(|p| p.starts_with("corporate/hh/")).all(|p| !p.ends_with("/.keep")));
    std::fs::create_dir_all(books.join("corporate/k/.keep")).unwrap();
    std::fs::write(books.join("corporate/k/.keep/x"), "x").unwrap();
    crate::repo::git_in(&books, &["add", "corporate"]).unwrap();
    crate::repo::git_in(&books, &["commit", "-q", "-m", "By hand a third time"]).unwrap();
    assert!(run(&["corporate", "mkdir", "corporate/yy"]).ok);
    refused(&["corporate", "add", &_parent.0.join("\u{df}").display().to_string(), "corporate/c/K"]);
    // A twin emptied goes; a file given as a directory, `x/`, is refused;
    // a file not committed where a `.keep` would go holds nothing up.
    assert!(run(&["corporate", "rm", "corporate/c/k/y"]).ok);
    assert!(!crate::corporate::files(&books).unwrap().keys().any(|p| p.starts_with("corporate/c/k/")));
    refused(&["corporate", "rm", "corporate/hh/f/"]);
    std::fs::create_dir_all(books.join("corporate/u")).unwrap();
    std::fs::write(books.join("corporate/u/f"), "f").unwrap();
    crate::repo::git_in(&books, &["add", "corporate/u/f"]).unwrap();
    crate::repo::git_in(&books, &["commit", "-q", "-m", "By hand once more"]).unwrap();
    std::fs::write(books.join("corporate/u/.keep"), "untracked").unwrap();
    assert!(run(&["corporate", "mkdir", "corporate/vv"]).ok);
    assert_eq!(std::fs::read_to_string(books.join("corporate/u/.keep")).unwrap(), "untracked");
    // Nor below it; and a `.Keep` is a `.keep`: not moved or taken out alone.
    assert!(run(&["corporate", "add", &_parent.0.join("\u{df}").display().to_string(), "corporate/u/sub"]).ok);
    assert_eq!(std::fs::read_to_string(books.join("corporate/u/.keep")).unwrap(), "untracked");
    refused(&["corporate", "mv", "corporate/hh/.Keep", "corporate/q"]);
    refused(&["corporate", "rm", "corporate/hh/.Keep"]);
}

/// G-C3: whatever is committed under `corporate/` — what looks like abo's
/// own files, bytes that are no text — the books read the same, with the
/// same problems.
#[test]
fn the_books_do_not_read_corporate() {
    let (_parent, books) = opened();
    let before = store::Store::open(&books).unwrap();
    let junk: [(&str, &[u8]); 6] = [
        ("corporate/abo.toml", b"[company]\nname = 1\n"),
        ("corporate/journal/main.journal", b"2020-01-01 x\n    a  1 EUR\n"),
        ("corporate/bills/index", b"nonsense\n"),
        ("corporate/contracts/x.toml", b"= =\n"),
        ("corporate/raw", &[0xff, 0xfe, 0]),
        ("corporate/x/abo.toml", b"[company]\nname = 'Other'\n"),
    ];
    for (p, bytes) in junk {
        std::fs::create_dir_all(books.join(p).parent().unwrap()).unwrap();
        std::fs::write(books.join(p), bytes).unwrap();
    }
    crate::repo::git_in(&books, &["add", "corporate"]).unwrap();
    crate::repo::git_in(&books, &["commit", "-q", "-m", "By hand"]).unwrap();
    let after = store::Store::open(&books).unwrap();
    assert_eq!(after.books, before.books);
    assert_eq!(after.problems, before.problems);
    assert!(abo(&books, start(), &args(&["check"])).ok);
    // Run from inside corporate/, an abo.toml there is a file kept, not books.
    let inside = store::Store::open(&books.join("corporate/x")).unwrap();
    assert_eq!(inside.root, books.canonicalize().unwrap());
    assert!(abo(&books.join("corporate/x"), start(), &args(&["check"])).ok);
}

/// What `from` holds, copied into `to`, which is there, over what it holds;
/// the names in `skip` left out at the top. A file or directory that cannot
/// be read is made, empty, with its permissions, as abo would find it; a
/// fifo or a socket is left out, as nothing abo reads.
fn copy_into(from: &std::path::Path, to: &std::path::Path, skip: &[&str]) -> std::io::Result<()> {
    for e in std::fs::read_dir(from)? {
        let e = e?;
        if skip.iter().any(|s| e.file_name() == *s) {
            continue;
        }
        let (kind, target) = (e.file_type()?, to.join(e.file_name()));
        if kind.is_dir() {
            if !target.is_dir() {
                std::fs::create_dir(&target)?;
            }
            if let Err(err) = copy_into(&e.path(), &target, &[]) {
                if err.kind() != std::io::ErrorKind::PermissionDenied {
                    return Err(err);
                }
            }
            std::fs::set_permissions(&target, e.metadata()?.permissions())?;
        } else if kind.is_file() {
            if std::fs::copy(e.path(), &target).is_err_and(|err| err.kind() == std::io::ErrorKind::PermissionDenied) {
                std::fs::File::create(&target)?;
                std::fs::set_permissions(&target, e.metadata()?.permissions())?;
            }
        } else if kind.is_symlink() {
            return Err(std::io::Error::other(format!("{} is a link", e.path().display())));
        }
    }
    Ok(())
}

/// The books at `root` copied to `to`, made new and private, with a git
/// repository of their own: where `.git` names one elsewhere, as a
/// worktree's does, that one is copied, so that nothing done to the copy
/// reaches the books' history. Its objects are the books' own, read where
/// they are (git's alternates), never written: what the copy writes is its
/// own, and a copy is made in the time its files take, not its history's.
pub(crate) fn copy_books(root: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    let mut b = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
    b.create(to)?;
    copy_into(root, to, &[".git"])?;
    let at = |flag: &str| crate::repo::git_in(root, &["rev-parse", "--path-format=absolute", flag]).map(|p| std::path::PathBuf::from(p.trim())).map_err(std::io::Error::other);
    let (own, common) = (at("--git-dir")?, at("--git-common-dir")?);
    let git = to.join(".git");
    std::fs::create_dir(&git)?;
    // The other worktrees are none of the copy's.
    copy_into(&common, &git, &["worktrees", "objects"])?;
    std::fs::create_dir_all(git.join("objects").join("info"))?;
    std::fs::write(git.join("objects").join("info").join("alternates"), format!("{}\n", common.join("objects").display()))?;
    if own != common {
        copy_into(&own, &git, &["commondir", "gitdir"])?;
    }
    // A submodule's names its work tree elsewhere: the copy is its own.
    let _ = std::process::Command::new("git").args(["config", "--file"]).arg(git.join("config")).args(["--unset", "core.worktree"]).status();
    Ok(())
}


/// G-F3: the log on disk, broken or taken out, changes nothing the books say
/// and holds nothing up; and a branch reset by hand past abo's last commit
/// is put back where abo left it.
#[test]
fn a_broken_log_is_written_back() {
    let (_parent, books) = opened();
    let m = store::Store::open(&books).unwrap().books;
    let log = std::fs::read_to_string(books.join("abo.log")).unwrap();
    let lines: Vec<&str> = log.lines().collect();
    let changed: String = lines.iter().enumerate().map(|(i, l)| if i == 1 { l.replacen("account add", "account  add", 1) } else { l.to_string() } + "\n").collect();
    let short: String = lines[..lines.len() - 1].iter().map(|l| format!("{l}\n")).collect();
    for broken in [changed, short, format!("{log}junk\n"), String::new()] {
        std::fs::write(books.join("abo.log"), &broken).unwrap();
        let s = store::Store::open(&books).unwrap();
        assert_eq!((&s.books, &s.problems), (&m, &vec![]), "{broken:?}");
        assert!(s.notes_on_disk().iter().any(|p| p.to_string().starts_with("abo.log")), "{:?}", s.notes_on_disk());
        let r = abo(&books, start(), &args(&["restore"]));
        assert!(r.ok, "{}", r.stderr);
        assert_eq!(std::fs::read_to_string(books.join("abo.log")).unwrap(), log);
        assert_eq!(store::Store::open(&books).unwrap().notes_on_disk(), vec![]);
    }
    // A change made over it writes it again, whole, with its line.
    std::fs::write(books.join("abo.log"), "junk\n").unwrap();
    let o = abo(&books, start(), &args(&["post", "--desc", "Later", "Assets:Bank=1 EUR", "Equity:Opening=-1 EUR"]));
    assert!(o.ok, "{}", o.stderr);
    assert!(std::fs::read_to_string(books.join("abo.log")).unwrap().starts_with(&log));
    let n = store::Store::open(&books).unwrap().books;
    crate::repo::git_in(&books, &["reset", "-q", "--hard", "HEAD~1"]).unwrap();
    assert_eq!(store::Store::open(&books).unwrap().books, n);
    assert!(abo(&books, start(), &args(&["restore"])).ok);
    let s = store::Store::open(&books).unwrap();
    assert_eq!((&s.books, s.notes_on_disk()), (&n, vec![]));
}

/// G-F6: a log another abo wrote replays to the state it made, as the files
/// say it, whatever that abo's rules were: this one rounded down and counted
/// otherwise, so that a VAT of 0.02 is kept where this abo's rules give 0.03,
/// and 2025-0007 where they give 2025-0003. A line a newer abo wrote is said
/// so, and nothing is changed.
#[test]
fn old_logs_replay_as_made() {
    let log = include_str!("model/format/old.log");
    let files: model::Files = serde_json::from_str(include_str!("model/format/old.json")).unwrap();
    let (m, violations) = crate::log::replay(log).unwrap();
    assert_eq!(violations, vec![]);
    assert_eq!(model::render(&m), files);
    let made = |id: usize| m.entries[id - 1].kind.made().unwrap();
    assert_eq!((made(5).vat.to_string(), made(5).total.to_string(), m.number_text(7).unwrap()), ("0.02".into(), "0.33".into(), "2025-0007".into()));
    assert_eq!(m.next_number(2025), "2025-0003");
    let (_parent, books) = opened();
    let text = std::fs::read_to_string(books.join("abo.log")).unwrap();
    let mut newer = crate::log::appended(&text, &crate::repo::Stamp { name: "A B".into(), email: "a@b.c".into(), time: 1_764_590_400, tz: "+0100".into() }, None, &crate::log::drawn().unwrap(), &crate::log::Did { argv: &args(&["frobnicate", "--all"]), file: None, what: "Frobnicate", result: &serde_json::json!({ "frobs": {} }) }).unwrap();
    std::fs::write(books.join("abo.log"), &newer).unwrap();
    // Committed as that abo commits it: its message holds the line.
    crate::repo::git_in(&books, &["commit", "-q", "-am", "Frobnicate\n\nabo frobnicate --all"]).unwrap();
    let s = store::Store::open(&books).unwrap();
    assert!(s.problems.iter().any(|p| p.to_string().contains("a newer abo may have written it")), "{:?}", s.problems);
    let post = abo(&books, start(), &args(&["post", "--desc", "After", "Assets:Bank=1 EUR", "Equity:Opening=-1 EUR"]));
    assert!(!post.ok);
    newer.clear();
}

/// The hand journal's text, typed by hand: a bill paid at once, and an
/// entry that books as `abo post`.
const TYPED: &str = "2025-12-01 Pens\n    Expenses:Hosting   12.00 EUR\n    Assets:Bank\n\n2025-12-01 Moved\n    Expenses:Other  3.00 EUR\n    Expenses:Hosting\n";

/// G-F8: for each entry of the hand journal abo says the command that
/// books it, which, run, books it as typed; then that abo's books hold it.
#[test]
fn hand_entries_are_offered_their_command() {
    let (_parent, books) = opened();
    std::fs::write(books.join(store::HAND), TYPED).unwrap();
    let s = store::Store::open(&books).unwrap();
    let hand = s.hand().unwrap();
    assert_eq!(hand.len(), 2, "{hand:?}");
    assert_eq!(hand[0].command.as_ref().unwrap()[0], "bill", "{hand:?}");
    assert_eq!(hand[1].command.as_ref().unwrap()[0], "post", "{hand:?}");
    let check = abo(&books, start(), &args(&["check"]));
    assert!(check.ok, "{}", check.stderr);
    let said = check.json.unwrap().to_string();
    assert!(hand.iter().all(|e| said.contains(&e.said.replace('"', "\\\""))), "{said}");
    for e in &hand {
        let before = store::Store::open(&books).unwrap().books;
        let o = abo(&books, start(), e.command.as_ref().unwrap());
        assert!(o.ok, "{:?}: {}", e.command, o.stderr);
        let after = store::Store::open(&books).unwrap().books;
        // What it moves, as typed.
        let moved = |m: &model::Books| {
            let mut v: std::collections::BTreeMap<String, Decimal> = Default::default();
            for (_, _, p) in m.all_postings() {
                *v.entry(p.account.clone()).or_default() += p.amount.quantity;
            }
            v
        };
        let (a, b) = (moved(&before), moved(&after));
        let delta: std::collections::BTreeMap<&String, Decimal> = b.iter().map(|(k, q)| (k, *q - a.get(k).copied().unwrap_or_default())).filter(|(_, q)| !q.is_zero()).collect();
        let want: std::collections::BTreeMap<&str, Decimal> = match e.command.as_ref().unwrap()[0].as_str() {
            "bill" => [("Expenses:Hosting", Decimal::new(12, 0)), ("Assets:Bank", Decimal::new(-12, 0))].into(),
            _ => [("Expenses:Other", Decimal::new(3, 0)), ("Expenses:Hosting", Decimal::new(-3, 0))].into(),
        };
        let delta: std::collections::BTreeMap<&str, Decimal> = delta.into_iter().map(|(k, q)| (k.as_str(), q.normalize())).collect();
        assert_eq!(delta, want, "{:?}", e.command);
    }
    let hand = store::Store::open(&books).unwrap().hand().unwrap();
    assert!(hand.iter().all(|e| e.command.is_none() && e.booked.is_some()), "{hand:?}");
}

/// G-F8: the hand journal is the person's: no change of abo's, undo or
/// restore writes, commits or takes it out, and no report reads it.
#[test]
fn the_hand_journal_is_the_persons() {
    let (_parent, books) = opened();
    let bs = |b: &Path| abo(b, start(), &args(&["bs"])).json.unwrap()["bottom"].clone();
    let before = bs(&books);
    std::fs::write(books.join(store::HAND), TYPED).unwrap();
    assert_eq!(bs(&books), before);
    for a in [&["post", "--desc", "After", "Assets:Bank=1 EUR", "Equity:Opening=-1 EUR"][..], &["undo"], &["undo"]] {
        let o = abo(&books, start(), &args(a));
        assert!(o.ok, "{a:?}: {}", o.stderr);
    }
    std::fs::write(books.join("journal/main.journal"), "").unwrap();
    assert!(abo(&books, start(), &args(&["restore"])).ok);
    assert_eq!(std::fs::read_to_string(books.join(store::HAND)).unwrap(), TYPED);
    assert!(crate::repo::git_in(&books, &["ls-files", "--", store::HAND]).unwrap().is_empty());
    assert!(!std::fs::read_to_string(books.join("journal/main.journal")).unwrap().contains("hand"));
    assert!(abo(&books, start(), &args(&["check"])).ok);
}

/// Commands that change `dir`'s books, each in turn, taken.
#[cfg(unix)]
fn all_taken(dir: &Path, commands: &[&[&str]]) {
    for c in commands {
        let o = abo(dir, start(), &args(c));
        assert!(o.ok, "{c:?}: {} {:?}", o.stderr, o.json);
    }
}

/// `books` in a bare home of abo's in `parent`, and `n` clones of it.
#[cfg(unix)]
fn cloned(parent: &Path, books: &Path, n: usize) -> (PathBuf, Vec<PathBuf>) {
    let home = parent.join("home.git");
    git_at(parent, &["clone", "-q", "--bare", books.to_str().unwrap(), home.to_str().unwrap()]);
    assert!(abo(&home, start(), &args(&["receive", "--install"])).ok);
    let clones = (0..n).map(|i| {
        let c = parent.join(format!("clone{i}"));
        git_at(parent, &["clone", "-q", home.to_str().unwrap(), c.to_str().unwrap()]);
        c
    });
    let clones = clones.collect();
    (home, clones)
}

/// Each row of MODEL.md §5.6's table: given in a clone that does not hold a
/// teammate's change yet, so on the books before it, and judged on those
/// after it.
#[cfg(unix)]
#[test]
fn a_change_given_before_anothers_stands_as_the_table_says() {
    let (_parent, books) = opened();
    let post = |d: &'static str, q: &'static str| ["post", "--date", "2025-11-03", "--desc", d, q, "Assets:Bank"];
    all_taken(&books, &[
        &["partner", "add", "acme", "--name", "Acme", "--address", "Old Street"],
        &post("First", "Expenses:Other 10"),
        &["bill", "--date", "2025-11-03", "--desc", "Chair", "Expenses:Other 100", "Liabilities:Payable"],
        &["pay", "2", "--amount", "60", "--date", "2025-11-04"],
        &["record", "--date", "2025-11-03", "--balance=-10", "1.1"],
    ]);
    type Row = (&'static [&'static str], &'static [&'static str], Result<&'static str, &'static str>);
    let rows: [Row; 10] = [
        (&["undo"], &["account", "add", "Expenses:Car"], Err("OP")),
        (&["unrecord"], &["record", "--date", "2025-11-04", "--balance=-70", "3.1"], Err("")),
        // Forty open as it was given, a hundred now: forty are written off.
        (&["write-off", "2", "--to", "Income:Sales"], &["revert", "3"], Ok("40.00")),
        (&["pay", "2"], &["pay", "2", "--amount", "10"], Err("I-P2")),
        (&["partner", "edit", "acme", "--address", "New Street"], &["partner", "edit", "acme", "--tax-id", "DE123456789"], Ok("New Street")),
        (&["partner", "edit", "acme", "--address", "New Street"], &["partner", "edit", "acme", "--address", "Third Street"], Err("")),
        (&["corporate", "rm", "corporate/minutes"], &["corporate", "mkdir", "corporate/minutes/2025"], Err("")),
        (&["post", "--date", "2025-11-05", "--desc", "Mine", "Expenses:Other 5", "Assets:Bank"], &["post", "--date", "2025-11-05", "--desc", "Theirs", "Expenses:Other 6", "Assets:Bank"], Ok("Mine")),
        (&["account", "remove", "Expenses:Hosting"], &["post", "--date", "2025-11-05", "--desc", "Host", "Expenses:Hosting 6", "Assets:Bank"], Err("OP")),
        (&["account", "add", "Expenses:Car"], &["account", "add", "Expenses:Van"], Ok("Expenses:Car")),
    ];
    for (i, (mine, theirs, then)) in rows.iter().enumerate() {
        let at = Dir::new();
        all_taken(&books, &[&["corporate", "mkdir", &format!("corporate/row{i}")]]);
        if !books.join("corporate/minutes").exists() {
            all_taken(&books, &[&["corporate", "mkdir", "corporate/minutes"]]);
        }
        let (home, clones) = cloned(&at.0, &books, 2);
        all_taken(&clones[1], &[theirs]);
        let was = git_at(&home, &["rev-parse", "HEAD"]);
        let o = abo(&clones[0], start(), &args(mine));
        let now = git_at(&home, &["rev-parse", "HEAD"]);
        match then {
            Ok(holds) => {
                assert!(o.ok && was != now, "{mine:?} after {theirs:?}: {:?}", o.json);
                assert!(git_at(&home, &["show", "HEAD"]).contains(holds), "{mine:?}: {holds}");
            }
            Err(rule) => {
                assert!(!o.ok && was == now, "{mine:?} after {theirs:?}: taken");
                assert!(rule.is_empty() || o.json.as_ref().unwrap()["rules"].to_string().contains(rule), "{mine:?}: {:?}", o.json);
            }
        }
    }
}

/// What becomes of one push.
#[cfg(unix)]
#[derive(Arbitrary, Clone, Copy, Debug)]
enum Line {
    #[weight(3)]
    Heard,
    /// The home takes or refuses it, and its answer is lost.
    #[weight(2)]
    Unanswered,
    /// Not there yet: it arrives later.
    #[weight(4)]
    Late,
    /// The home refuses it for a reason of its own.
    Locked,
    /// Another's change reaches the home first.
    #[weight(2)]
    Raced,
}

#[cfg(unix)]
#[derive(Arbitrary, Clone, Debug)]
enum Event {
    #[weight(5)]
    Post(bool),
    /// An account declared, or taken out, of two: refused as often as not.
    #[weight(3)]
    Account(bool, bool, bool),
    /// One partner's address, which each change replaces.
    #[weight(3)]
    Address(bool),
    #[weight(2)]
    Undo(bool),
    /// A file of abo's committed by hand in no way, but taken out of the
    /// home's books by a commit of abo's alone: written again.
    #[weight(1)]
    Restore(bool),
    /// A push sent before arrives, for the first time or once more.
    #[weight(5)]
    Arrives(u8),
}

/// Whatever is lost, late, refused or raced, between the abo people run, in
/// clones, and the hook it installs: a change said made is in the home's log
/// once; one refused is in it never, then or later; one that waits ends, as
/// soon as the home is heard, and what is said of it is so (G-O6).
#[cfg(unix)]
#[proptest(cases(3))]
fn a_change_is_in_the_log_once_or_refused(#[strategy(vec(any::<Event>(), 4..14))] events: Vec<Event>, #[strategy(vec(any::<Line>(), 0..14))] lines: Vec<Line>) {
    given_over(&events, &lines)?;
}

/// The same, of the sequences chance seldom draws: both pushes of a change
/// late, and one there before the home takes anything else, or after; and
/// an answer lost of a change the home took, or refused as another's came.
#[cfg(unix)]
#[test]
fn a_change_unheard_waits_until_the_home_is_heard() {
    use Line::*;
    let (first, post) = (Event::Arrives, Event::Post);
    for (events, lines) in [
        (vec![post(false), first(0), post(true)], vec![Late, Late]),
        (vec![post(false), post(true), first(0), post(false)], vec![Late, Late]),
        (vec![post(false), post(false)], vec![Unanswered]),
        (vec![post(false), post(false)], vec![Raced, Late, Late]),
    ] {
        given_over(&events, &lines).unwrap_or_else(|e| panic!("{events:?} over {lines:?}: {e}"));
    }
}

#[cfg(unix)]
fn given_over(events: &[Event], lines: &[Line]) -> std::result::Result<(), TestCaseError> {
    use std::os::unix::fs::PermissionsExt as _;
    let (parent, books) = opened();
    all_taken(&books, &[&["partner", "add", "acme", "--name", "Acme", "--address", "Old Street"], &["account", "add", "Expenses:Car"]]);
    let (home, clones) = cloned(&parent.0, &books, 3);
    let (clones, racer) = (&clones[..2], &clones[2]);
    // The line: what becomes of each push, a word a line, the first first.
    let (ssh, plan, late) = (parent.0.join("ssh"), parent.0.join("plan"), parent.0.join("late"));
    std::fs::create_dir(&late).unwrap();
    std::fs::write(&plan, lines.iter().map(|l| format!("{l:?}\n")).collect::<String>()).unwrap();
    let script = r#"#!/bin/bash
c="${@: -1}"
case "$c" in *receive-pack*) ;; *) eval "$c"; exit;; esac
how=$(head -n 1 'PLAN'); sed -i 1d 'PLAN'
case "$how" in
Unanswered) git-receive-pack --http-backend-info-refs 'HOME'; git-receive-pack --stateless-rpc 'HOME' > /dev/null 2>&1; exit 255;;
Late) git-receive-pack --http-backend-info-refs 'HOME'; timeout 0.2 cat > "$(mktemp 'LATE'/XXXXXX)"; exit 255;;
Locked) touch 'HOME'/refs/heads/master.lock; (sleep 2; rm -f 'HOME'/refs/heads/master.lock) > /dev/null 2>&1 & ;;
Raced) (cd 'RACER' && unset ${!GIT_@} && 'ABO' --json post --desc "Race $RANDOM$RANDOM" 'Expenses:Other 1' Assets:Bank) > /dev/null 2>&1;;
esac
eval "$c"
"#;
    let s = |p: &Path| p.to_str().unwrap().to_string();
    std::fs::write(&ssh, script.replace("PLAN", &s(&plan)).replace("HOME", &s(&home)).replace("LATE", &s(&late)).replace("RACER", &s(racer)).replace("ABO", &s(&exe()))).unwrap();
    std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o755)).unwrap();
    for c in clones {
        for (k, v) in [("remote.origin.url", format!("ssh://x{}", s(&home))), ("core.sshCommand", s(&ssh)), ("ssh.variant", "ssh".into())] {
            git_at(c, &["config", k, &v]);
        }
    }
    let log = || git_at(&home, &["show", "HEAD:abo.log"]);
    let opened_with = log().lines().count();
    let arrives = |p: &Path| {
        // Taken or not, as the home then stands.
        let _ = Command::new("git-receive-pack").arg("--stateless-rpc").arg(&home).stdin(std::fs::File::open(p).unwrap()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
    };
    let sent = |c: &Path| Command::new("git").args(["rev-parse", "-q", "--verify", "refs/abo/sent"]).current_dir(c).output().unwrap().status.success();
    // The id of the line a clone's waiting commit adds.
    let last = |c: &Path, rev: &str| git_at(c, &["show", &format!("{rev}:abo.log")]).lines().last().and_then(crate::log::Line::read).map(|l| l.id).unwrap_or_default();
    // By id: whether it was said made, and not made; by clone, what waits.
    let mut said: std::collections::BTreeMap<String, bool> = Default::default();
    let mut waits: [Option<String>; 2] = [None, None];
    let mut n = 0;
    let mut give = |which: usize, argv: &[String], waits: &mut [Option<String>; 2]| -> std::result::Result<Out, TestCaseError> {
        let (c, before) = (&clones[which], log());
        let o = abo(c, start(), argv);
        let now = log();
        // What waited before ended, if none waits, or another does.
        let still = sent(c).then(|| last(c, "refs/abo/sent"));
        if let Some(id) = waits[which].take() {
            if still.as_ref() != Some(&id) {
                let held = now.contains(&id);
                prop_assert!(said.insert(id.clone(), held).is_none());
                prop_assert!(o.stderr.contains("given before"), "what became of {} is not said: {}", id, o.stderr);
                prop_assert!(!held || !o.stderr.contains(", given before, is not made"), "{}", o.stderr);
            }
        }
        waits[which] = still;
        let made = o.json.as_ref().and_then(|j| j["commit"].as_str()).is_some_and(|c| !c.is_empty());
        if o.ok && made {
            let id = last(c, "HEAD");
            prop_assert!(!before.contains(&id) && now.contains(&id), "{:?} is said made, and is not", argv);
            said.insert(id, true);
        }
        if !o.ok && waits[which].is_none() {
            // Refused: the home holds no line more of this clone's.
            let mine = now.strip_prefix(before.as_str()).unwrap_or_default().lines().filter_map(crate::log::Line::read).map(|l| l.id).filter(|id| !said.contains_key(id)).count();
            let raced = now.strip_prefix(before.as_str()).unwrap_or_default().matches("--desc=Race").count() + now.strip_prefix(before.as_str()).unwrap_or_default().matches("--desc='Race").count();
            prop_assert!(mine <= raced, "{:?} is refused, and made: {:?}", argv, o.json);
        }
        Ok(o)
    };
    for e in events {
        n += 1;
        let words: Vec<String> = match e {
            Event::Arrives(i) => {
                let mut all: Vec<PathBuf> = std::fs::read_dir(&late).unwrap().flatten().map(|e| e.path()).collect();
                all.sort();
                if !all.is_empty() {
                    arrives(&all[*i as usize % all.len()]);
                }
                continue;
            }
            Event::Post(_) => args(&["post", "--desc", &format!("Post {n}"), "Expenses:Other 5", "Assets:Bank"]),
            Event::Account(_, add, car) => args(&["account", if *add { "add" } else { "remove" }, if *car { "Expenses:Car" } else { "Expenses:Van" }]),
            Event::Address(_) => args(&["partner", "edit", "acme", "--address", &format!("Street {n}")]),
            Event::Undo(_) => args(&["undo"]),
            Event::Restore(_) => args(&["restore"]),
        };
        let (Event::Post(c) | Event::Account(c, ..) | Event::Address(c) | Event::Undo(c) | Event::Restore(c)) = e else { continue };
        give(*c as usize, &words, &mut waits)?;
    }
    // The line is good again: every copy changes the books, whatever it held.
    std::fs::write(&plan, "").unwrap();
    let _ = std::fs::remove_file(home.join("refs/heads/master.lock"));
    for which in [0, 1] {
        n += 1;
        let o = give(which, &args(&["post", "--desc", &format!("Post {n}"), "Expenses:Other 5", "Assets:Bank"]), &mut waits)?;
        prop_assert!(o.ok && waits[which].is_none(), "nothing can be changed any more: {:?} {}", o.json, o.stderr);
    }
    // Whatever arrives still changes nothing.
    let was = log();
    for p in std::fs::read_dir(&late).unwrap().flatten() {
        arrives(&p.path());
    }
    prop_assert_eq!(&log(), &was);
    // Every line but the racer's is of a change said made: one refused, or
    // dropped, has none, however late what was sent of it arrives.
    for l in was.lines().skip(opened_with).filter_map(crate::log::Line::read).filter(|l| !l.command.contains("Race ")) {
        prop_assert_eq!(said.get(&l.id), Some(&true), "{} is in the log, and was never said made", l.command);
    }
    for (id, made) in &said {
        prop_assert_eq!(was.matches(id.as_str()).count() >= 1, *made, "{}", id);
        let lines = was.lines().filter_map(crate::log::Line::read).filter(|l| l.id == *id).count();
        prop_assert_eq!(lines, *made as usize, "{} is in the log {} times", id, lines);
    }
    let o = abo(&clones[1], start(), &args(&["check"]));
    prop_assert!(o.ok, "{:?}", o.json);
    Ok(())
}

/// §5.8: one function moves HEAD of books that are there, and one sends a
/// commit to the home.
#[test]
fn the_books_move_in_one_place() {
    let src = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src"));
    let (mut moves, mut sends) = (vec![], vec![]);
    for p in walk(src) {
        let name = p.strip_prefix(src).unwrap().display().to_string();
        // The tests of each file come last in it.
        let text = std::fs::read_to_string(&p).unwrap();
        let text = text.split("\nmod tests").next().unwrap();
        // What a person is to run, which abo does not.
        if name.ends_with("tests.rs") || name == "mend.rs" {
            continue;
        }
        for l in text.lines().filter(|l| !l.trim_start().starts_with("//")) {
            if l.contains("update HEAD ") || ["\"merge\"", "\"pull\"", "\"rebase\"", "\"reset\", \"--hard\"", "\"reset\", \"--soft\""].iter().any(|w| l.contains(&format!("&[{w}"))) {
                moves.push(format!("{name}: {}", l.trim()));
            }
            if l.contains("send(root") && !l.contains("fn send(") {
                sends.push(name.clone());
            }
        }
    }
    assert_eq!(moves.len(), 1, "the books' commit is moved in other places than files::moved: {moves:?}");
    sends.sort();
    assert_eq!(sends, ["files.rs", "home.rs"], "a commit is sent by other than a change and one that waits");
}

/// Every command in the list of mends, run as written where it is named,
/// ends what it is named for (G-O18). Those of a setup are run by
/// `the_mend_of_a_setup_mends_it`.
#[cfg(unix)]
#[test]
fn every_mend_mends() {
    use crate::mend::Mend;
    use std::os::unix::fs::PermissionsExt as _;
    // The case that shows each: a mend added to the list is added here.
    let case = |m: &Mend| match m {
        Mend::Restore => "a file of abo's changed",
        Mend::Checkout(_) | Mend::Track { .. } | Mend::OwnHome | Mend::NotOwn | Mend::NoUpstream | Mend::Follow { .. } | Mend::BareHome { .. } | Mend::Install => "a setup",
        Mend::PushThere { .. } => "pushes go elsewhere",
        Mend::GiveUp => "a change waits",
        Mend::PushNew { .. } => "a home with no branch",
        Mend::Push { .. } => "ahead",
        Mend::Rebase { .. } => "parted, the hand journal alone",
        Mend::Aside { .. } => "parted",
        Mend::CommitAll => "never committed",
        Mend::SetHead(_) => "a home whose branch is another",
        Mend::Untrack(_) => "a corporate file staged",
        Mend::CallOff(_) | Mend::GoOn(_) => "a merge under way",
        // Named in a sentence alone; `the_mends_named_in_sentences_mend` runs them.
        Mend::Commit { .. } | Mend::TakeOut(_) | Mend::Show { .. } | Mend::Identity { .. } | Mend::Upstream | Mend::TakeHistory | Mend::Pull => "a sentence",
        Mend::Unshallow => "a shallow clone",
    };
    let (parent, made) = opened();
    all_taken(&made, &[&["corporate", "mkdir", "corporate/minutes"]]);
    std::fs::write(parent.0.join("notes.txt"), "One\n").unwrap();
    all_taken(&made, &[&["corporate", "add", parent.0.join("notes.txt").to_str().unwrap(), "corporate/minutes"]]);
    let hand = crate::store::HAND;
    std::fs::write(made.join(hand), "; mine\n").unwrap();
    git_at(&made, &["add", "--", hand]);
    git_at(&made, &["-c", "user.name=t", "-c", "user.email=t@example.invalid", "commit", "-q", "-m", "Hand"]);
    all_taken(&made, &[&["account", "add", "Expenses:Van"]]);
    let add = ["account", "add", "Expenses:Car"];
    let by_hand = |d: &Path, what: &str| {
        git_at(d, &["-c", "user.name=t", "-c", "user.email=t@example.invalid", "commit", "-q", "--allow-empty", "-am", what]);
    };
    let setup = |name: &str, root: &Path| -> PathBuf {
        let _ = std::fs::remove_dir_all(root);
        std::fs::create_dir(root).unwrap();
        let own = root.join("own");
        std::fs::create_dir(&own).unwrap();
        copy_into(&made, &own, &[]).unwrap();
        let clone = || {
            let (home, mut c) = cloned(root, &own, 2);
            let (b, a) = (c.pop().unwrap(), c.pop().unwrap());
            for c in [&a, &b] {
                git_at(c, &["config", "user.name", "t"]);
                git_at(c, &["config", "user.email", "t@example.invalid"]);
            }
            (home, a, b)
        };
        let write = |p: &Path, t: &str| std::fs::write(p, t).unwrap();
        match name {
            "a file of abo's changed" => write(&own.join("abo.toml"), "nothing"),
            "a corporate file staged" => {
                write(&own.join("corporate/minutes/new.txt"), "Two\n");
                git_at(&own, &["add", "corporate/minutes/new.txt"]);
            }
            "a merge under way" => {
                let was = git_at(&own, &["rev-parse", "HEAD"]);
                for (branch, text) in [("side", "; a\n"), ("other", "; b\n")] {
                    git_at(&own, &["checkout", "-q", "-B", branch, &was]);
                    write(&own.join(hand), text);
                    by_hand(&own, branch);
                }
                let first = git_at(&made, &["symbolic-ref", "--short", "HEAD"]);
                git_at(&own, &["checkout", "-q", "-B", &first, "side"]);
                assert!(!Command::new("git").args(["merge", "-q", "other"]).current_dir(&own).output().unwrap().status.success());
            }
            "never committed" => {
                std::fs::remove_dir_all(own.join(".git")).unwrap();
                git_at(&own, &["init", "-q"]);
                git_at(&own, &["config", "abo.home", "self"]);
                git_at(&own, &["config", "user.name", "t"]);
                git_at(&own, &["config", "user.email", "t@example.invalid"]);
            }
            _ => {
                let (home, a, b) = clone();
                match name {
                    "behind" => all_taken(&b, &[&add]),
                    "ahead" => {
                        write(&a.join(hand), "; a\n");
                        by_hand(&a, "Hand");
                    }
                    "parted, the hand journal alone" => {
                        all_taken(&b, &[&add]);
                        write(&a.join(hand), "; a\n");
                        by_hand(&a, "Hand");
                    }
                    "parted" => {
                        all_taken(&b, &[&add]);
                        write(&a.join("corporate/minutes/notes.txt"), "Two\n");
                        write(&a.join("abo.log"), "nothing\n");
                        by_hand(&a, "Both");
                    }
                    "a home with no branch" => {
                        let first = git_at(&b, &["symbolic-ref", "--short", "HEAD"]);
                        git_at(&home, &["update-ref", "-d", &format!("refs/heads/{first}")]);
                    }
                    "a home whose branch is another" => drop(git_at(&home, &["symbolic-ref", "HEAD", "refs/heads/another"])),
                    "pushes go elsewhere" => {
                        let elsewhere = root.join("elsewhere.git");
                        git_at(root, &["clone", "-q", "--bare", home.to_str().unwrap(), elsewhere.to_str().unwrap()]);
                        git_at(&a, &["remote", "set-url", "--push", "origin", elsewhere.to_str().unwrap()]);
                    }
                    "a change waits" => {
                        let ssh = root.join("ssh");
                        write(&ssh, &format!("#!/bin/bash\nc=\"${{@: -1}}\"\ncase \"$c\" in *receive-pack*) git-receive-pack --http-backend-info-refs '{}'; timeout 0.2 cat > /dev/null; exit 255;; esac\neval \"$c\"\n", home.display()));
                        std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o755)).unwrap();
                        for (k, v) in [("remote.origin.url", format!("ssh://x{}", home.display())), ("core.sshCommand", ssh.display().to_string()), ("ssh.variant", "ssh".into())] {
                            git_at(&a, &["config", k, &v]);
                        }
                        assert!(!abo(&a, start(), &args(&add)).ok);
                    }
                    _ => unreachable!("{name}"),
                }
                return a;
            }
        }
        own
    };
    let path = format!("{}:{}", exe().parent().unwrap().display(), std::env::var("PATH").unwrap());
    // Each mend abo names in `at`, as data.
    let named = |at: &Path| -> Vec<Mend> {
        let mut all = vec![];
        let pulled = crate::home::compared(at);
        match store::Store::open(at) {
            Ok(s) => {
                let s = s.found(pulled);
                all.extend(s.problems.iter().chain(&s.notes_on_disk()).flat_map(|p| p.mends().to_vec()));
            }
            Err(e) => all.extend(crate::mend::Problem::from(e).mends().to_vec()),
        }
        all
    };
    let mut ran = BTreeSet::new();
    let cases = ["a file of abo's changed", "a merge under way", "never committed", "behind", "ahead", "parted, the hand journal alone", "parted", "a home with no branch", "a home whose branch is another", "a change waits"];
    for name in cases {
        let root = parent.0.join("mend");
        let mends = named(&setup(name, &root));
        assert!(mends.iter().any(|m| case(m) == name || name == "behind" && *m == Mend::Restore), "{name}: names {mends:?}");
        for mend in mends {
            let at = setup(name, &root);
            // What it goes on with is settled first, by the person.
            if matches!(mend, Mend::GoOn(_)) {
                std::fs::write(at.join(hand), "; both\n").unwrap();
                git_at(&at, &["add", "--", hand]);
                git_at(&at, &["config", "core.editor", "true"]);
            }
            let run_in = if matches!(mend, Mend::SetHead(_)) { root.join("home.git") } else { at.clone() };
            let o = Command::new("sh").args(["-c", &mend.run()]).current_dir(&run_in).env("PATH", &path).output().unwrap();
            assert!(o.status.success(), "{name}: {mend}: {}", String::from_utf8_lossy(&o.stderr));
            let left = named(&at);
            assert!(!left.contains(&mend), "{name}: {mend} is named still: {left:?}");
            ran.insert(if name == "behind" { name } else { case(&mend) });
        }
    }
    // Named in a sentence alone, not by a problem: run as they stand.
    let root = parent.0.join("mend");
    for name in ["pushes go elsewhere", "a corporate file staged"] {
        let at = setup(name, &root);
        let mend = match name {
            "pushes go elsewhere" => Mend::PushThere { remote: "origin".into(), url: root.join("home.git").display().to_string() },
            _ => Mend::Untrack(vec!["corporate/minutes/new.txt".into()]),
        };
        let o = Command::new("sh").args(["-c", &mend.run()]).current_dir(&at).env("PATH", &path).output().unwrap();
        assert!(o.status.success(), "{name}: {mend}: {}", String::from_utf8_lossy(&o.stderr));
        all_taken(&at, &[&add]);
        ran.insert(name);
    }
    let shallow = root.join("shallow");
    git_at(&root, &["clone", "-q", "--depth", "1", &format!("file://{}", made.display()), shallow.to_str().unwrap()]);
    git_at(&shallow, &["fetch", "-q", "--unshallow"]);
    assert_eq!(Mend::Unshallow.run(), "git fetch --unshallow");
    ran.insert(case(&Mend::Unshallow));
    assert_eq!(ran.len(), cases.len() + 3, "{ran:?}");
}

/// Every figure `figures` works out is hledger's, of the journal the books
/// write (G-W6): what each account holds, and with those under it; what is
/// posted to one by month, and in all; what is worth at the latest prices.
#[proptest(cases(8))]
fn the_figures_are_hledgers(#[strategy(plan())] plan: Vec<Step>) {
    use crate::figures;
    let (_parent, books, _) = after(&plan);
    let m = store::Store::open(&books).unwrap().books;
    let hledger = |a: &[&str]| -> std::collections::BTreeMap<(String, String), Decimal> {
        let o = crate::hledger().args(["-f", "journal/main.journal", "-I"]).args(a).args(["-O", "csv", "--layout=bare"]).current_dir(&books).output().unwrap();
        assert!(o.status.success(), "{a:?}: {}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8_lossy(&o.stdout).lines().skip(1).filter_map(|l| {
            let f: Vec<&str> = l.trim_matches('"').split("\",\"").collect();
            let q: Decimal = f[2].parse().unwrap();
            (!q.is_zero()).then(|| ((f[0].to_string(), f[1].to_string()), q))
        }).collect()
    };
    let flat = |v: Vec<(String, crate::statement::Bag)>| -> std::collections::BTreeMap<(String, String), Decimal> {
        v.into_iter().flat_map(|(a, bag)| bag.into_iter().filter(|(_, q)| !q.is_zero()).map(move |(c, q)| ((a.clone(), c), q.normalize()))).collect()
    };
    let norm = |v: std::collections::BTreeMap<(String, String), Decimal>| -> std::collections::BTreeMap<(String, String), Decimal> { v.into_iter().map(|(k, q)| (k, q.normalize())).collect() };
    let bags = figures::bags(&m);
    prop_assert_eq!(flat(bags.clone()), norm(hledger(&["bal", "--flat", "-N"])));
    // The lines of a balance sheet on the last day booked, and those of a
    // profit and loss of its month, as hledger has them.
    let s = store::Store::open(&books).unwrap();
    if let Some(last) = m.all_postings().iter().map(|(_, d, _)| *d).max() {
        // An inverted price has no end: to six places.
        let shown = |v: Vec<figures::Valued>| -> Vec<_> {
            let six = |b: crate::statement::Bag| -> Vec<(String, Decimal)> { b.into_iter().map(|(c, q)| (c, crate::model::round(q, 6).normalize())).filter(|(_, q)| !q.is_zero()).collect() };
            v.into_iter().map(|l| (l.account, six(l.own), six(l.value))).collect()
        };
        let (first, after) = (last.first_of_month().to_string(), last.tomorrow().unwrap().to_string());
        prop_assert_eq!(shown(figures::valued(&m, None, Some(last)).0), shown(crate::report::valued(&s, &["-H", "-e", &after]).unwrap()));
        prop_assert_eq!(shown(figures::valued(&m, Some(last.first_of_month()), Some(last)).0), shown(crate::report::valued(&s, &["-b", &first, "-e", &after]).unwrap()));
    }
    let names: BTreeSet<String> = bags.iter().flat_map(|(a, _)| figures::up(a)).collect();
    // Each name's own, and what is under it, of hledger's.
    let leaves = hledger(&["bal", "--flat", "-N"]);
    let mut tree = std::collections::BTreeMap::new();
    for ((a, c), q) in leaves {
        for up in figures::up(&a) {
            *tree.entry((up, c.clone())).or_insert(Decimal::ZERO) += q;
        }
    }
    tree.retain(|_, q| !q.is_zero());
    let tree = norm(tree);
    let held: Vec<_> = names.iter().map(|a| (a.clone(), figures::held(&m, &bags, a))).collect();
    prop_assert_eq!(flat(held.clone()), tree);
    for (a, h) in held.iter().take(6) {
        let r = figures::register(&m, a, None, None);
        prop_assert_eq!(flat(vec![(a.clone(), r.in_all.clone())]), flat(vec![(a.clone(), h.clone())]), "{}", a);
        if let Some(last) = r.rows.last() {
            prop_assert_eq!(flat(vec![(a.clone(), last.balance.clone())]), flat(vec![(a.clone(), h.clone())]), "{}", a);
        }
        for (month, bag) in r.months.iter().take(3) {
            let theirs = hledger(&["bal", &format!("^{}(:|$)", regex::escape(a)), "-N", "--flat", "-p", month]);
            let mut sum = crate::statement::Bag::new();
            for ((_, c), q) in theirs {
                *sum.entry(c).or_default() += q;
            }
            prop_assert_eq!(flat(vec![(a.clone(), bag.clone())]), flat(vec![(a.clone(), sum)]), "{} in {}", a, month);
        }
    }
}

/// A refusal's sentence names no command (§5.7): what gets past it is data.
#[test]
fn the_model_names_no_command() {
    for p in walk(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src/model"))).into_iter().filter(|p| !p.ends_with("tests.rs")) {
        for (i, l) in std::fs::read_to_string(&p).unwrap().lines().enumerate().filter(|(_, l)| !l.trim_start().starts_with("//")) {
            assert!(!l.contains("`abo ") && !l.contains("`git "), "{}:{}: {}", p.display(), i + 1, l.trim());
        }
    }
}
