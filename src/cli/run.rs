//! Each command: read what it was given, do it through the store, and say
//! what it did, as text or, with --json, as the API.

use super::args::*;
use super::prompt::*;
use crate::model::{self, Op};
use crate::store::{self, Store};
use crate::{input, preflight, questions, repo, report, statement, views};
use anyhow::{bail, Context as _, Result};
use rust_decimal::Decimal;
use std::path::PathBuf;

/// `words`: what `cli` was read from, the flags of every command left off.
pub(crate) fn run(cli: Cli, words: Vec<String>) -> Result<()> {
    NI.store(cli.ni, std::sync::atomic::Ordering::Relaxed);
    // Run by git in the books' home, as a push comes: its git directory,
    // never the books' lock, which a change sending this push holds.
    if let Cmd::Receive { install } = cli.cmd {
        if install {
            return crate::home::install(&cli.dir.clone().unwrap_or_else(|| ".".into()));
        }
        return crate::home::receive();
    }
    let missing = preflight()?;
    // A missing optional program is said on stderr before the command does
    // anything, by the commands that need it (abo-web's server says it in its
    // log). The only optional program is typst, so the others say nothing.
    let makes_pdf = matches!(
        &cli.cmd,
        Cmd::Invoice { .. } | Cmd::Credit { .. } | Cmd::Pl { pdf: Some(_), .. } | Cmd::Bs { pdf: Some(_), .. }
    );
    if makes_pdf {
        for d in &missing {
            eprintln!(
                "warning: {} is not installed, so {} will not work.\n         Install it from {}",
                d.name, d.needed_for, d.install
            );
        }
    }
    // A directory a change emptied goes, the shell's own among them.
    let here = match cli.dir.clone() {
        Some(d) => d,
        None => std::env::current_dir().map_err(|_| match cli.cmd {
            Cmd::Init { .. } => anyhow::anyhow!("the working directory is gone, taken out by another program: cd into the directory to open the books in, or give it with --dir"),
            _ => anyhow::anyhow!("the working directory is gone, taken out as a change emptied it, or by another program: cd into the books, or give them with --dir"),
        })?,
    };
    crate::mend::given_from(&here, cli.dir.is_some());
    // One command at a time in a company's books, whoever runs it; abo-web's
    // server takes the lock per change instead, and init has no books yet.
    // ponytail: held for the whole command, questions asked on the terminal
    // included; take it after the questions if that ever holds up the server.
    let _lock = match &cli.cmd {
        Cmd::Init { .. } => None,
        _ => repo::books_root(&here).ok().flatten().map(|root| repo::lock(&root, true)).transpose()?,
    };
    let reads = matches!(cli.cmd, Cmd::Init { .. } | Cmd::Check | Cmd::Log { .. } | Cmd::Balance { .. } | Cmd::Pl { .. } | Cmd::Bs { .. } | Cmd::Invoices { .. } | Cmd::Bills { .. } | Cmd::Entries { .. } | Cmd::Comments { .. } | Cmd::Register { .. });
    let mut clone = None;
    if !reads {
        if let Some(root) = repo::books_root(&here).ok().flatten() {
            if !crate::home::is_own(&root) {
                clone = Some((crate::files::at(&root), root));
            }
        }
    }

    let r = act(cli, here, words);
    if let (Some((head, root)), Err(e)) = (clone, &r) {
        if !e.is::<crate::home::NotTaken>() {
            crate::making::behind(&root, &head);
        }
    }
    r
}

/// The command itself, the books held.
fn act(cli: Cli, here: PathBuf, words: Vec<String>) -> Result<()> {
    match cli.cmd {
        Cmd::Init { name, flags } => {
            // `abo init Test LLC` is one name, its words one space apart.
            let name = name.join(" ");
            // Refusals before the questions, not after them. As git init:
            // the directory is the one there, made first. Empty, as abo
            // commits all it holds: a stray file would be in the books.
            if !here.is_dir() {
                bail!("{} is not a directory: make it first, then open the books in it", here.display());
            }
            if let Some(books) = repo::books_root(&here)? {
                bail!("{} is inside the books in {}; open new books outside them", here.display(), books.display());
            }
            if !store::vacant(&here)? {
                bail!("{} is not empty: `abo init` opens the books in an empty directory", here.display());
            }
            let dir = here.clone();
            let context = questions::Context { identity: repo::git_identity(), ..Default::default() };
            let mut answers = questions::Answers::new();
            match flags.answers()?.or_else(|| ni().then(Default::default)) {
                Some(mut given) => {
                    given.insert("name".into(), name);
                    let mut flags = Flags::new(given.clone());
                    questions::walk(questions::INIT, "", &mut answers, &context, &mut flags)?;
                    // A flag no question asked for would be dropped without
                    // a word: a network on a bank option, a rate under none.
                    for k in given.keys().filter(|k| !answers.contains_key(*k)) {
                        flags.problems.push(match k.split_once('.') {
                            Some((p, field)) => {
                                let n: usize = p.trim_start_matches('p').parse().unwrap_or(0);
                                let kind = answers.get(&format!("{p}.kind")).cloned().unwrap_or_default();
                                format!("--payment number {}: a {kind} option has no {field}", n + 1)
                            }
                            None => {
                                // As typed: the keys of the VAT method's own questions are not their flags.
                                let flag = match k.as_str() {
                                    "method" => "vat".to_string(),
                                    "input" | "output" => format!("vat-{k}"),
                                    _ => k.replace('_', "-"),
                                };
                                let method = answers.get("method").map_or("none", String::as_str);
                                format!("--{flag} does not apply with the other answers given (the VAT method is {method})")
                            }
                        });
                    }
                    // Every problem with the flags, said at once.
                    flags.done()?;
                }
                None => {
                    let mut term = Terminal { given: questions::Answers::from([("name".into(), name)]), start: Default::default(), moved: Default::default() };
                    questions::walk(questions::INIT, "", &mut answers, &context, &mut term)?;
                }
            }
            let b = questions::books(&answers);
            let commit = store::init(&dir, b.config.clone(), b.author.clone(), crate::command::init(&b))?;
            let r = serde_json::json!({ "root": dir.display().to_string(), "commit": commit });
            emit(cli.json, &r, || format!("Books opened in {} ({commit}).\nNext: `abo account add` and `abo post`.", dir.display()))
        }
        Cmd::Comments { entry, number } => {
            let s = Store::open(&here)?;
            still(&s);
            let of = (entry.is_some() || number.is_some()).then(|| input::debt_or_number(&s.books, entry.as_deref(), number.as_deref())).transpose()?;
            if let Some(o) = of {
                match s.books.entry(o).map(|e| &e.kind) {
                    Some(model::Kind::Debt(_)) => {}
                    Some(_) => anyhow::bail!("{} is neither a bill nor an invoice, which alone hold comments", model::name(&s.books, o)),
                    None => return Err(input::not_found(format!("there is no entry {o}"))),
                }
            }
            let all: Vec<_> = s.books.comments.iter().filter(|(_, c)| of.is_none_or(|o| c.of == o)).collect();
            let at = |c: &model::Comment| c.by.as_ref().and_then(|w| jiff::Timestamp::from_second(w.time).ok());
            let json: Vec<_> = all
                .iter()
                .map(|(id, c)| {
                    let w = c.by.as_ref();
                    serde_json::json!({ "id": id, "of": c.of, "on": model::name(&s.books, c.of), "by": w.map(|w| &w.name), "email": w.map(|w| &w.email), "at": at(c).map(|t| t.to_string()), "text": c.text })
                })
                .collect();
            emit(cli.json, &serde_json::json!({ "comments": json }), || {
                if all.is_empty() {
                    return "No comments.".to_string();
                }
                let block = |(id, c): &(&usize, &model::Comment)| {
                    let who = match (at(c), &c.by) {
                        (Some(t), Some(w)) => format!("{}  {}", t.to_zoned(jiff::tz::TimeZone::system()).strftime("%Y-%m-%d %H:%M"), w.name),
                        _ => "who wrote it, the journal does not say,".into(),
                    };
                    let text: String = c.text.lines().map(|l| if l.is_empty() { "\n".to_string() } else { format!("\n    {l}") }).collect();
                    format!("{id}  {who} on {}{text}", model::name(&s.books, c.of))
                };
                all.iter().map(block).collect::<Vec<_>>().join("\n\n")
            })
        }
        Cmd::Invoice { preview: Some(path), .. } => {
            let s = Store::open(&here)?;
            outside(&s, &path, "a preview")?;
            let (number, trial, op) = crate::invoice::preview(&s, &words, &path)?;
            let vat = vat_of(&trial, trial.entries.len(), &op, RATE_FLAG);
            let r = serde_json::json!({ "number": number, "preview": path });
            emit(cli.json, &r, || format!("Preview of invoice {number}{vat}, as it would be issued now, written to {}. Nothing is booked.", path.display()))
        }
        Cmd::Invoice { .. } | Cmd::Credit { .. } => {
            let mut s = Store::open(&here)?;
            let (r, op) = crate::invoice::issue(&mut s, words)?;
            for w in r.warnings.iter().filter(|_| !store::trying()) {
                eprintln!("Warning: {}", crate::model::answer::printed(w));
            }
            let what = if matches!(op, Op::Credit { .. }) { "Credit note" } else { "Invoice" };
            emit(cli.json, &r, || format!("{what} {} for {}{}: {}\nCommitted {}.", r.number, r.total.text(" "), vat_of(&s.books, r.entry, &op, RATE_FLAG), r.pdf, r.commit))
        }
        Cmd::Partner { change } => super::partners::partner(&here, cli.json, change, words),
        Cmd::Agreement { change } => super::partners::agreement(&here, cli.json, change, words),
        Cmd::Invoices { open } => {
            let s = Store::open(&here)?;
            still(&s);
            let all = views::invoices(&s.books, store::today()?);
            let all: Vec<_> = all.into_iter().filter(|i| !open || i.has_open).collect();
            emit(cli.json, &all, || {
                if all.is_empty() {
                    return if open { "No invoice is open." } else { "No invoices yet." }.to_string();
                }
                all.iter()
                    .rev()
                    .map(|i| format!("{}  {}  {:<24}  {:>16}  {:<14}  {}", i.number, i.date, i.customer, i.total.text(" "), if i.due.is_empty() { String::new() } else { format!("due {}", i.due) }, i.said(" ")))
                    .collect::<Vec<_>>()
                    .join("\n")
            })
        }
        Cmd::Bills { open } => {
            let s = Store::open(&here)?;
            still(&s);
            let all: Vec<_> = views::bills(&s.books, store::today()?).into_iter().filter(|b| !open || matches!(b.status, "open" | "part paid")).collect();
            let waiting = views::waiting(&s.books);
            emit(cli.json, &serde_json::json!({ "bills": all, "waiting": waiting }), || {
                let mut out = if all.is_empty() {
                    if open { "No bill is open." } else { "No bills yet." }.to_string()
                } else {
                    // Newest first, by the date on the bill; a long description
                    // cut, so that the amounts stay in their column.
                    let mut rows: Vec<_> = all.iter().collect();
                    rows.sort_by(|a, b| (&b.date, b.entry).cmp(&(&a.date, a.entry)));
                    let cut = |d: &str| if d.chars().count() > 36 { format!("{}...", d.chars().take(33).collect::<String>()) } else { d.to_string() };
                    let lines: Vec<String> = rows
                        .iter()
                        .map(|b| {
                            let mut said = if b.status == "part paid" { format!("part paid, {} open", b.open.text(" ")) } else { b.status.to_string() };
                            if b.overdue {
                                said += ", overdue";
                            }
                            let doc = if b.document.is_some() { "document" } else { "no document" };
                            // The supplier's number in a column of its own, never cut:
                            // it is what a supplier's reminder is matched against.
                            let number = b.number.clone().unwrap_or_default();
                            let due = b.due.as_ref().map_or(String::new(), |d| format!("due {d}"));
                            let partner = b.partner.clone().unwrap_or_default();
                            format!("{:>5}  {}  {:<14}  {:<12}  {:<36}  {:>16}  {:<14}  {:<11}  {}", b.entry, b.date, partner, number, cut(&b.description), b.owed.text(" "), due, doc, said)
                        })
                        .collect();
                    lines.join("\n")
                };
                if !waiting.is_empty() {
                    let payable = s.books.payable().unwrap_or("<what is owed>".into());
                    out += &format!("\n\nFiled, not booked yet; `abo bill --help` says how one is booked, with --document and its path, crediting {payable}:\n  {}", waiting.join("\n  "));
                }
                out
            })
        }
        Cmd::Entries { patterns: words } => {
            let s = Store::open(&here)?;
            still(&s);
            let all = views::entries(&s.books, &words)?;
            emit(cli.json, &all, || {
                if all.is_empty() {
                    return if words.is_empty() { "No entries yet." } else { "No entry matches those patterns." }.into();
                }
                all.iter()
                    .map(|e| {
                        let amount = e.amount.iter().map(|a| a.text(" ")).collect::<Vec<_>>().join(", ");
                        format!("{:>5}  {}  {:<40}  {:>16}{}", e.entry, e.date, e.description, amount, if e.reversed { "  reversed" } else { "" })
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            })
        }
        Cmd::Reconcile { account, at, commodity, date, balance } => {
            let account = account.or(at);
            let s = Store::open(&here)?;
            let (account, commodity) = super::ops::statement_account(&s.books, account.unwrap_or_else(|| s.books.paid_from()), commodity, "reconcile")?;
            if !s.books.accounts.contains(&account) {
                bail!("{account} is not declared; `abo account` lists those that are");
            }
            let date = input::day(date.as_deref())?;
            let r = views::reconciled(&s.books, &account, &commodity, date, balance.map(|b| input::balance(&commodity, &b)).transpose()?);
            emit(cli.json, &r, || {
                let mut out = format!("{account} at {date} ({commodity})\n  in the books          {:>14}\n  cleared               {:>14}\n", r.books.text(" "), r.cleared.text(" "));
                if let (Some(st), Some(d)) = (&r.statement, &r.difference) {
                    out += &format!("  per the statement     {:>14}\n  to clear              {:>14}\n", st.text(" "), d.text(" "));
                }
                let held: Vec<String> = s.books.held_on(&account, Some(date)).into_keys().filter(|c| *c != commodity).collect();
                if !held.is_empty() {
                    out += &format!("\nThe account holds {} too: --commodity says which is meant.\n", held.join(" and "));
                }
                let rows = &r.outstanding;
                if rows.is_empty() {
                    out += "\nNothing outstanding.";
                } else {
                    out += "\nNot yet cleared; `abo record` takes them by the first column:\n";
                    for i in rows {
                        out += &format!("  {:<8} {} {:>14}  {}\n", i.posting, i.date, i.amount.text(" "), i.description);
                    }
                }
                out.trim_end().to_string()
            })
        }
        Cmd::Pl { period, pdf } => {
            let s = Store::open(&here)?;
            statement(&s, statement::profit_and_loss(&s, &period)?, pdf, cli.json)?;
            still(&s);
            Ok(())
        }
        Cmd::Bs { date, at, pdf } => {
            let date = date.or(at);
            let s = Store::open(&here)?;
            statement(&s, statement::balance_sheet(&s, &input::day(date.as_deref())?.to_string())?, pdf, cli.json)?;
            still(&s);
            Ok(())
        }
        Cmd::Log { last, since, until } => {
            let s = Store::open(&here)?;
            let mut all = s.lines();
            let day = |d: Option<String>| d.map(|d| input::day(Some(&d))).transpose().map(|d| d.map(|d| d.to_string()));
            let (since, until) = (day(since)?, day(until)?);
            let skip = if since.is_some() || until.is_some() { 0 } else { all.len().saturating_sub(last) };
            // Each line's commit, of those shown, as `git blame` finds it.
            let from = skip + 1;
            for (l, c) in all.iter_mut().skip(skip).zip(s.commits(from, s.lines().len())) {
                l["commit"] = c.into();
            }
            let on = |l: &serde_json::Value| l["at"].as_str().unwrap_or_default().get(..10).unwrap_or_default().to_string();
            let rows: Vec<serde_json::Value> = all
                .iter()
                .enumerate()
                .skip(skip)
                .filter(|(_, l)| since.as_ref().is_none_or(|d| on(l) >= *d) && until.as_ref().is_none_or(|d| on(l) <= *d))
                .map(|(_, l)| l.clone())
                .collect();
            emit(cli.json, &rows, || {
                rows.iter()
                    .map(|l| {
                        let argv: Vec<&str> = l["argv"].as_array().into_iter().flatten().filter_map(|a| a.as_str()).collect();
                        // Who made it, as the commit names them: the question a log is asked first.
                        format!(
                            "{:>4}  {}  {:<9} {}\n      by {}: {}",
                            l["line"].as_u64().unwrap_or_default(),
                            l["at"].as_str().unwrap_or_default().get(..16).unwrap_or_default().replace('T', " "),
                            l["commit"].as_str().unwrap_or_default(),
                            l["what"].as_str().unwrap_or_default(),
                            l["who"].as_str().filter(|w| !w.is_empty()).unwrap_or("someone unnamed"),
                            crate::command::shell(&argv),
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            })
        }
        Cmd::Undo { change } => {
            let mut s = Store::open(&here)?;
            let commit = match &change {
                Some(name) => s.undo_of(name)?,
                None => s.undo()?,
            };
            let said = s.answered(s.whats().len()).unwrap_or_default();
            emit(cli.json, &serde_json::json!({ "commit": commit, "what": said.trim_end_matches('.') }), || format!("{said} Committed {commit}."))
        }
        Cmd::Receive { .. } => crate::home::receive(),
        Cmd::GiveUp => {
            let root = repo::books_root(&here)?.context("not in a company's books")?;
            let what = crate::home::given_up(&root)?;
            emit(cli.json, &serde_json::json!({ "given_up": what.as_ref().map(|w| &w.0), "made": what.as_ref().map(|w| w.1) }), || match &what {
                None => "No change waits.".to_string(),
                Some((w, true)) => format!("{w} is made: the books' home holds it."),
                Some((w, false)) => format!("{w} was not in the books when they were last read. abo no longer tries to make it. If it turns up in them later, it is made: `abo log` shows it."),
            })
        }
        Cmd::Restore => {
            let said = Store::open(&here)?.restore()?;
            emit(cli.json, &serde_json::json!({ "restored": said }), || match said.is_empty() {
                true => "The files on disk are as the books hold them: there is nothing to write again.".to_string(),
                false => said.join("\n"),
            })
        }
        Cmd::Company { name: None, address, country: None, tax_id: None } if address.is_empty() => {
            let s = Store::open(&here)?;
            let c = &s.books.config.company;
            let shown = serde_json::json!({ "name": c.name, "address": c.address, "country": c.country, "tax_id": c.tax_id });
            emit(cli.json, &shown, || [&c.name, &c.address, &c.country, &c.tax_id].iter().filter(|v| !v.is_empty()).map(|v| v.as_str()).collect::<Vec<_>>().join("\n"))
        }
        Cmd::PaymentOptions { change } => {
            let mut s = Store::open(&here)?;
            let options = &s.books.config.payment;
            let others = |id: &str| options.keys().filter(|k| *k != id).cloned().collect::<Vec<_>>();
            // Without a flag, its questions are asked: the answers are its words.
            let words = match change {
                None | Some(PaymentCmd::List) => None,
                Some(PaymentCmd::Add { id, parts }) if !parts.given() && !ni() => {
                    let start = id.map(|id| questions::Answers::from([("id".into(), id)])).unwrap_or_default();
                    let Some((id, option)) = ask_option(&s.books, start, others(""))? else {
                        println!("Nothing added.");
                        return Ok(());
                    };
                    Some(crate::command::option_flags(&["payment-options", "add", &id], &model::OptionChange::all(&option), false))
                }
                Some(PaymentCmd::Edit { id, new_id: None, parts }) if !parts.given() && !ni() => {
                    let id = super::ops::option_named(&s.books, &id)?;
                    // Refused as the model refuses it, before any question.
                    let Some(o) = options.get(&id) else { bail!("there is no payment option {id}") };
                    let mut start = questions::option_answers(&id, o);
                    for k in ["label", "holder", "iban", "bic", "bank", "network", "address", "details"] {
                        start.entry(k.into()).or_default();
                    }
                    let Some((new, o)) = ask_option(&s.books, start, others(&id))? else {
                        println!("Nothing changed.");
                        return Ok(());
                    };
                    let rename = (new != id).then(|| format!("--id={new}"));
                    let edit: Vec<&str> = ["payment-options", "edit", &id].into_iter().chain(rename.as_deref()).collect();
                    Some(crate::command::option_flags(&edit, &model::OptionChange::all(&o), true))
                }
                Some(_) => Some(words),
            };
            let what = words.is_some();
            let commit = match words {
                Some(words) => s.make(words, None)?.commit,
                None => None,
            };
            let options = s.books.config.payment.clone();
            let r = serde_json::json!({ "options": options, "commit": commit });
            emit(cli.json, &r, || {
                let mut out: String = options
                    .iter()
                    .map(|(id, o)| {
                        let p = o.printed();
                        let lines: String = p.lines.iter().map(|l| format!("    {l}\n")).collect();
                        format!("{id} ({}): {} -> {}\n{lines}", serde_json::to_value(o.kind).unwrap().as_str().unwrap_or_default(), p.label, o.account)
                    })
                    .collect();
                if options.is_empty() {
                    out += "No payment options; invoices say only when to pay.\n";
                }
                match (what, &commit) {
                    (true, Some(c)) => out += &format!("{}. Committed {c}.", past(s.whats().last().map(String::as_str).unwrap_or_default())),
                    (true, None) => out += "Nothing to change: the options are as given.",
                    _ => {}
                }
                out.trim_end().to_string()
            })
        }
        Cmd::Config { change: change @ (None | Some(ConfigCmd::List | ConfigCmd::Get { .. })) } => {
            let s = Store::open(&here)?;
            let keys = |s: &Store| flat(&toml::Value::try_from(&s.books.config).unwrap_or(toml::Value::Boolean(false)), "");
            match change {
                Some(ConfigCmd::Get { key }) => {
                    let mut at = toml::Value::try_from(&s.books.config)?;
                    for part in key.split('.') {
                        // A key the schema has, not set; or one it has not.
                        at = at.get(part).cloned().with_context(|| if model::key_known(&s.books.config, &key) { format!("{key} is not set") } else { match toml::Value::try_from(&s.books.config).ok().and_then(|r| model::key_meant(&r, &key)) {
                            Some(m) => format!("{key} names no key of abo.toml; the key is {m}"),
                            None => format!("{key} names no key of abo.toml; `abo config` lists those set"),
                        } })?;
                    }
                    let shown = match &at {
                        toml::Value::String(v) => v.clone(),
                        other => other.to_string(),
                    };
                    emit(cli.json, &serde_json::json!({ "key": key, "value": shown }), || shown.clone())
                }
                _ => {
                    let all = keys(&s);
                    // A value of more than one line, such as an address, its lines
                    // beneath its key; an empty one, the key alone.
                    emit(cli.json, &all, || {
                        all.iter()
                            .map(|(k, v)| match v.as_str() {
                                "" => format!("{k} ="),
                                v if v.contains('\n') => format!("{k} =\n{}", v.lines().map(|l| format!("    {l}")).collect::<Vec<_>>().join("\n")),
                                v => format!("{k} = {v}"),
                            })
                            .collect::<Vec<_>>()
                            .join("\n")
                    })
                }
            }
        }
        Cmd::Corporate { change } => {
            let mut s = Store::open(&here)?;
            let commit = match change {
                None | Some(CorporateCmd::List) => {
                    let l = crate::corporate::list(&s.root)?;
                    // As people count bytes: a kB is 1000 of them.
                    let size = |n: u64| if n < 1000 { format!("{n} B") } else if n < 1_000_000 { format!("{:.1} kB", n as f64 / 1e3) } else { format!("{:.1} MB", n as f64 / 1e6) };
                    return emit(cli.json, &l, || {
                        let mut lines: Vec<(String, String)> = l.directories.iter().map(|d| (format!("{d}/"), String::new())).collect();
                        lines.extend(l.files.iter().map(|f| (f.path.clone(), format!("{:>8}  {}", size(f.size), f.modified))));
                        lines.sort();
                        // Wide as it shows: a name committed as `a` and a mark is one letter.
                        let shows = |p: &str| crate::corporate::nfc(p).chars().count();
                        let wide = lines.iter().map(|(p, _)| shows(p)).max().unwrap_or(0);
                        if lines.is_empty() { "No corporate documents.".into() } else { lines.iter().map(|(p, n)| if n.is_empty() { p.clone() } else { format!("{p}{}  {n}", " ".repeat(wide - shows(p))) }).collect::<Vec<_>>().join("\n") }
                    });
                }
                Some(CorporateCmd::Add { files, directory }) => {
                    let given = files
                        .iter()
                        .map(|p| {
                            let shown = p.display();
                            match std::fs::metadata(p) {
                                Err(_) => return Err(input::not_found(format!("there is no file {shown}"))),
                                Ok(m) if m.is_dir() => bail!("{shown} is a directory, and add takes files: give each file in it, then the directory under corporate/ they go into"),
                                Ok(_) => {}
                            }
                            let name = p.file_name().and_then(|n| n.to_str()).with_context(|| format!("{shown}: its name is not text abo can keep: give the file another name first"))?;
                            Ok((name.to_string(), std::fs::read(p).with_context(|| format!("{shown}"))?))
                        })
                        .collect::<Result<Vec<_>>>()?;
                    crate::corporate::add(&mut s, &given, &directory)?
                }
                Some(CorporateCmd::Mkdir { directory }) => crate::corporate::mkdir(&mut s, &directory)?,
                Some(CorporateCmd::Mv { from, to }) => crate::corporate::mv(&mut s, &from, &to)?,
                Some(CorporateCmd::Rm { paths }) => crate::corporate::rm(&mut s, &paths)?,
            };
            // The log as the change left it: its own line last.
            let what = Store::open(&s.root)?.whats().last().cloned().unwrap_or_default();
            emit(cli.json, &serde_json::json!({ "commit": commit, "what": what }), || format!("{}. Committed {commit}.", past(&what)))
        }
        Cmd::Account { change: None | Some(AccountCmd::List) } => {
            let all = Store::open(&here)?.books.accounts;
            emit(cli.json, &all, || all.iter().cloned().collect::<Vec<_>>().join("\n"))
        }
        Cmd::Commodity { change: None | Some(CommodityCmd::List) } => {
            let all = Store::open(&here)?.books.commodities;
            emit(cli.json, &all, || all.iter().map(|(c, p)| format!("{c} {p}")).collect::<Vec<_>>().join("\n"))
        }
        Cmd::Price { change: None | Some(PriceCmd::List) } => {
            let s = Store::open(&here)?;
            #[derive(serde::Serialize)]
            struct Price {
                date: String,
                of: String,
                price: statement::Amount,
            }
            let all: Vec<Price> = s.books.prices.iter().map(|((c, d), p)| Price { date: d.to_string(), of: c.clone(), price: {
                // As declared, to more places than its commodity's where it has them.
                let mut a = statement::Amount::new(&s.books, p.quantity, &p.commodity);
                if p.quantity.normalize().scale() > s.books.places(&p.commodity) {
                    a.quantity = p.quantity.normalize();
                }
                a
            } }).collect();
            emit(cli.json, &all, || {
                if all.is_empty() {
                    return "No prices declared; `abo price add` declares one.".into();
                }
                all.iter().map(|p| format!("{} {} {}", p.date, p.of, p.price.text(" "))).collect::<Vec<_>>().join("\n")
            })
        }
        Cmd::Check => {
            // The home fetched, and nothing here changed: books not as it
            // holds them fail, that the first problem.
            let why = repo::books_root(&here)?.and_then(|root| crate::home::compared(&root));
            let s = Store::open(&here)?.found(why);
            if let Some(said) = s.taken() {
                eprintln!("Note: {}.", said.said);
            }
            // The hand journal's entries, each with its command: no problem.
            let hand: Vec<String> = match s.hand() {
                Ok(es) => es.into_iter().map(|e| e.said).collect(),
                Err(e) => vec![e],
            };
            // The files on disk, which are not what the books are read from.
            let disk = s.notes_on_disk().into_iter().map(|p| p.to_string());
            let said: Vec<String> = s.problems.iter().map(|p| p.to_string()).chain((!cli.json && !s.problems.is_empty()).then(|| mending(&s))).chain(disk).chain(hand).collect();
            emit(cli.json, &said, || match (s.problems.is_empty(), said.is_empty()) {
                (true, true) => "No problems.".to_string(),
                (true, false) => format!("{}\nThe books hold no problem.", said.join("\n")),
                (false, _) => said.join("\n"),
            })?;
            if !s.problems.is_empty() && cli.json {
                std::process::exit(1);
            }
            if !s.problems.is_empty() {
                bail!("the books hold {} problem{}", s.problems.len(), if s.problems.len() == 1 { "" } else { "s" });
            }
            Ok(())
        }
        Cmd::Balance { args } => passthrough(&here, "balance", &args, cli.json),
        Cmd::Register { args } => passthrough(&here, "register", &args, cli.json),
        // Every other is a change, which its words ask for (MODEL.md §5.6).
        cmd => {
            let mut s = Store::open(&here)?;
            let asked = changed(&mut s, words, paper(&cmd).map(super::read).transpose()?, cli.json)?;
            // How what a statement shows stands against the books, on its day.
            if let ([Op::Record { account, commodity, date, balance, .. }], false, false) = (&asked.ops[..], cli.json, store::trying()) {
                let r = views::reconciled(&s.books, account, commodity, *date, None);
                let n = r.outstanding.len();
                println!("{}", crate::model::answer::printed(&format!("The statement says {}.", views::Amount::new(&s.books, *balance, commodity).text(" "))));
                match n {
                    0 => println!("{}", crate::model::answer::printed(&format!("The books agree: {} in the books, all of it cleared.", r.books.text(" ")))),
                    _ => {
                        let left: Decimal = r.outstanding.iter().map(|o| o.amount.quantity).sum();
                        let left = views::Amount::new(&s.books, left, commodity);
                        println!("{}", crate::model::answer::printed(&format!("In the books {} on {date}; {n} posting{} not yet cleared, {} in all (`abo reconcile` lists them).", r.books.text(" "), if n == 1 { "" } else { "s" }, left.text(" "))));
                    }
                }
            }
            Ok(())
        }
    }
}


/// What changes nothing in the books is written outside them: a report, a
/// preview.
fn outside(books: &Store, path: &std::path::Path, what: &str) -> Result<()> {
    use std::path::Component;
    // Where it lands, resolved as the system will once the directories
    // missing are made: a part at a time, a link followed where it is met,
    // `..` taking back the part before it as resolved; a part not there yet
    // a directory to be made.
    let mut todo: std::collections::VecDeque<std::ffi::OsString> = std::path::absolute(path)?.components().filter_map(|c| match c {
        Component::Normal(n) => Some(n.to_os_string()),
        Component::ParentDir => Some("..".into()),
        _ => None,
    }).collect();
    let mut at = PathBuf::from("/");
    let mut hops = 0;
    while let Some(part) = todo.pop_front() {
        if part == ".." {
            at.pop();
            continue;
        }
        let next = at.join(&part);
        match std::fs::symlink_metadata(&next) {
            Ok(m) if m.is_symlink() => {
                hops += 1;
                anyhow::ensure!(hops <= 40, "{}: too many links to follow", path.display());
                let to = std::fs::read_link(&next)?;
                if to.is_absolute() {
                    at = PathBuf::from("/");
                }
                for c in to.components().rev() {
                    match c {
                        Component::Normal(n) => todo.push_front(n.to_os_string()),
                        Component::ParentDir => todo.push_front("..".into()),
                        _ => {}
                    }
                }
            }
            _ => at = next,
        }
    }
    if at.starts_with(books.root.canonicalize()?) {
        bail!("{} is in the books, or leads there; {what} is written outside them", path.display());
    }
    Ok(())
}

pub(crate) fn statement(
    books: &Store,
    s: statement::Statement,
    pdf: Option<PathBuf>,
    json: bool,
) -> Result<()> {
    if let Some(path) = &pdf {
        outside(books, path, "a report")?;
        statement::pdf(books, &s, path)?;
    }
    emit(json, &s, || {
        let money = statement::money;
        let mut out = format!("{}\n{}, {}\n", s.company, s.title, statement::when(&s));
        for section in &s.sections {
            if !section.title.is_empty() {
                out += &format!("\n{}\n", section.title);
            }
            for l in &section.lines {
                out += &format!("  {:<49} {:>16}\n", l.label, l.shown());
                for p in &l.parts {
                    out += &format!("    {:<47} {:>16}\n", p.label, p.shown());
                }
            }
            if !section.total.is_empty() {
                out += &format!("  {:<49} {:>16}\n", "", money(&section.total));
            }
        }
        if let Some(b) = &s.bottom {
            out += &format!("\n  {:<49} {:>16}", b.label, money(&b.amounts));
        }
        if let Some(p) = &pdf {
            out += &format!("\n\nWrote {}.", p.display());
        }
        out
    })
}

/// The accounts abo booked to in place of those named, the commodity's own
/// under or beside them, said: `Liabilities:Payable` as
/// `Liabilities:Payable:EUR`. Of `ops`, which made the entries after `before`.
fn filled(b: &model::Books, ops: &[Op], before: usize) -> String {
    let mut said: Vec<String> = vec![];
    // Each operation that makes an entry, in turn: a document filed makes none.
    for (k, op) in ops.iter().filter(|o| !matches!(o, Op::File { .. })).enumerate() {
        let id = before + 1 + k;
        let Some(e) = b.entries.get(id - 1) else { continue };
        let postings = match &e.kind {
            model::Kind::Reversal { .. } | model::Kind::Gone => continue,
            // None of an invoice abo issues, whose accounts are none typed.
            k => k.postings().to_vec(),
        };
        let named: Vec<(String, String)> = match op {
            Op::Post { postings: ps, .. } | Op::Bill { postings: ps, .. } | Op::External { postings: ps, .. } => ps.iter().zip(&postings).map(|(a, b)| (a.account.clone(), b.account.clone())).collect(),
            Op::Pay { from, .. } | Op::WriteOff { to: from, .. } => postings.get(1).map(|p| (from.clone(), p.account.clone())).into_iter().collect(),
            _ => vec![],
        };
        for (typed, booked) in named.into_iter().filter(|(a, b)| a != b) {
            let line = match (b.base_of(&booked) != booked, b.base_of(&typed) == booked) {
                (true, _) => format!("\n{typed} is booked as {booked}, the account for its commodity."),
                (false, true) => format!("\n{typed} is booked as {booked}: in its commodity they are one account."),
                // Books that owed on the payable itself owe another commodity beside it (N12).
                (false, false) => format!("\n{typed} is booked as {booked}, beside it: what is owed in another commodity than {typed} holds is owed there."),
            };
            if !said.contains(&line) {
                said.push(line);
            }
        }
    }
    said.concat()
}

/// The file a command names, to be read and given with its words.
fn paper(cmd: &Cmd) -> Option<&std::path::Path> {
    match cmd {
        Cmd::File { src, .. } => Some(src),
        Cmd::Bill { scan, .. } => scan.as_deref(),
        Cmd::Revert { document, .. } | Cmd::BookInvoice { document, .. } => document.as_deref(),
        Cmd::Agreement { change: Some(AgreementCmd::Add { scan, .. } | AgreementCmd::Amend { scan, .. }) } => scan.as_deref(),
        _ => None,
    }
}

/// Make the change `words` ask for, with the file they name, and say what it
/// made.
pub(crate) fn changed(s: &mut Store, words: Vec<String>, file: Option<Vec<u8>>, json: bool) -> Result<store::Made> {
    let asked = s.make(words, file)?;
    let commit = &asked.commit;
    let before = if commit.is_some() { s.entries_before() } else { s.books.entries.len() };
    let entries: Vec<usize> = (before + 1..=s.books.entries.len()).collect();
    let warnings: Vec<String> = vec![];
    let answer = commit.as_ref().and_then(|_| s.answered(s.whats().len())).unwrap_or_default();
    // One that may make more than one entry says each: the first as `entry`,
    // as a change of one says it.
    if asked.ops.len() > 1 || matches!(asked.ops[..], [Op::AgreementAdd { .. } | Op::Amend { .. }]) {
        let what = if commit.is_some() { s.did().to_vec() } else { vec![] };
        let r = serde_json::json!({ "commit": commit, "entry": entries.first(), "entries": entries, "what": what, "warnings": warnings });
        emit(json, &r, || match commit {
            None => "Nothing to change: the books say that already.".to_string(),
            Some(c) => format!("{answer}\nCommitted {c}."),
        })?;
        still_after(s);
        return Ok(asked);
    }
    // As the log has it, which is the commit's subject.
    let what = s.whats().last().cloned().unwrap_or_default();
    let entry = entries.last().copied();
    let r = serde_json::json!({ "commit": commit, "entry": entry, "what": what, "warnings": warnings });
    emit(json, &r, || match (commit, entry) {
        (None, _) => "Nothing to change: the books say that already.".to_string(),
        (Some(c), Some(_)) => format!("{answer}\nCommitted {c}."),
        (Some(c), None) => format!("{answer} Committed {c}."),
    })?;
    still_after(s);
    Ok(asked)
}

/// What `ops`, which made `b` of the books `was`, and whose subject is
/// `what`, are answered with (`Store::answered`, G-W7). None for none.
pub(crate) fn answer(was: &model::Books, b: &model::Books, ops: &[Op], what: &str) -> Option<String> {
    let before = was.entries.len();
    Some(if let [Op::Invoice { .. } | Op::Credit { .. }] = ops {
        format!("{}.", issued(b, &ops[0]))
    } else if ops.len() > 1 || matches!(ops, [Op::AgreementAdd { .. } | Op::Amend { .. }]) {
        let (mut at, mut did) = (was.clone(), vec![]);
        for op in ops {
            let from = at.clone();
            model::apply_in_place(&mut at, op).ok()?;
            did.push(past(&crate::command::subject(op, &from, &at)));
        }
        format!("{}.{}", did.join(".\n"), filled(b, ops, before))
    } else {
        let (what, id) = (past(what), b.entries.len());
        match ops {
            [] => return None,
        _ if id <= before => format!("{what}."),
        // What moves money is said with its amount, as the log says it.
        [Op::Pay { .. } | Op::WriteOff { .. } | Op::Revert { .. }] => format!("{what}: entry {id}.{}{}", exchanged(b, id), filled(b, ops, before)),
        _ => format!("Booked entry {id}: {}.{}{}", b.entries[id - 1].description, exchanged(b, id), filled(b, ops, before)),
        }
    })
}

/// The invoice or credit note `op` issued, the last entry: its number, what
/// it comes to and its VAT.
fn issued(b: &model::Books, op: &Op) -> String {
    let id = b.entries.len();
    let what = if matches!(op, Op::Credit { .. }) { "Credit note" } else { "Invoice" };
    let total = crate::invoice::total(b, id).text(" ");
    format!("{what} {} for {total}{}", b.number_text(id).unwrap_or_default(), vat_of(b, id, op, ""))
}

/// What entry `id` booked as an exchange gain or loss, said: a payment that
/// cost more, or less, than its debt was booked at, or brought in less, or
/// more; a reversal that takes one back; or any other entry.
fn exchanged(b: &model::Books, id: usize) -> String {
    let nought = rust_decimal::Decimal::ZERO;
    let of = match b.entries[id - 1].kind {
        model::Kind::Payment { of, .. } => b.debt(of),
        _ => None,
    };
    b.postings(id)
        .iter()
        .filter(|p| model::exchange(b, &p.account))
        .map(|p| {
            let loss = b.base_of(&p.account) == model::EXCHANGE_LOSSES;
            let (what, q, c) = (if loss { "loss" } else { "gain" }, model::padded(p.amount.quantity.abs(), b.places(&p.amount.commodity)), &p.amount.commodity);
            let side = |d: &model::Owed| if d.sign > nought { ("brings in", if loss { "less" } else { "more" }) } else { ("costs", if loss { "more" } else { "less" }) };
            match &of {
                _ if loss != (p.amount.quantity > nought) => format!("\nIt takes back an exchange {what} of {q} {c}, booked to {}.", p.account),
                Some(d) => format!("\nIt {} {q} {c} {} than its debt was booked at: an exchange {what}, booked to {}.", side(d).0, side(d).1, p.account),
                None => format!("\nIt realises an exchange {what} of {q} {c}, booked to {}.", p.account),
            }
        })
        .collect()
}

/// Problems the books hold still after a change, read afresh: a change may
/// mend one, and goes ahead on the others, which are said, so that it does
/// so knowingly.
fn still_after(s: &Store) {
    say_still(|| Store::open(&s.root).map_or(0, |now| now.problems.len()));
}

/// Problems the books hold, as a command that changes nothing read them.
pub(crate) fn still(s: &Store) {
    say_still(|| s.problems.len());
}

fn say_still(problems: impl FnOnce() -> usize) {
    if store::trying() {
        return;
    }
    let n = problems();
    if n > 0 {
        eprintln!("warning: the books hold {n} problem{}; `abo check` lists them", if n == 1 { "" } else { "s" });
    }
}


/// A change as done: `what`, which names it as a commit does, in the past.
pub(crate) fn past(what: &str) -> String {
    let (verb, rest) = crate::command::done(what);
    if rest.is_empty() { verb } else { format!("{verb} {rest}") }
}


/// How a command says another VAT rate than the one abo chose.
const RATE_FLAG: &str = "; --vat-rate gives another";

/// The VAT invoice `id` charges, which `op` issued, as its line says it: ",
/// VAT 10%", ", no VAT"; and why. Nothing of a credit note.
fn vat_of(b: &model::Books, id: usize, op: &Op, flag: &str) -> String {
    let (Op::Invoice { rate, .. }, Some(model::Kind::Debt(model::Debt::Issued { content, .. }))) = (op, b.entry(id).map(|e| &e.kind)) else { return String::new() };
    let (rate, why, configured) = views::vat_taken(b, content, rate.is_some());
    // A rate abo chose may be another: `flag` says how.
    let tail = if configured { flag } else { "" };
    format!(", {rate} ({why}{tail})")
}

/// Every key of a table, dotted, with its value.
pub(crate) fn flat(v: &toml::Value, prefix: &str) -> Vec<(String, String)> {
    match v {
        toml::Value::Table(t) => t.iter().flat_map(|(k, v)| flat(v, &if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") })).collect(),
        toml::Value::String(s) => vec![(prefix.to_string(), s.clone())],
        other => vec![(prefix.to_string(), other.to_string())],
    }
}

pub(crate) fn passthrough(here: &std::path::Path, cmd: &str, args: &[String], json: bool) -> Result<()> {
    let s = Store::open(here)?;
    let out = report::run(&s, cmd, args, json)?;
    print!("{}", if json { out } else { crate::model::answer::printed(&out) });
    still(&s);
    Ok(())
}

/// The one place that renders. Workflow functions return structs; they never print.
pub(crate) fn emit<T: serde::Serialize>(json: bool, value: &T, human: impl FnOnce() -> String) -> Result<()> {
    if store::trying() {
        return Ok(());
    }
    if json {
        println!("{}", serde_json::to_string_pretty(value)?);
    } else {
        // Whatever it says back of what was typed, nothing hidden.
        println!("{}", crate::model::answer::printed(&human()));
    }
    Ok(())
}


/// The setting that names account `a`, set to the declared account `a` is a
/// typo of.
fn setting_meant(m: &model::Books, a: &str) -> Option<Op> {
    fn key(v: &toml::Value, a: &str, at: String) -> Option<String> {
        match v {
            toml::Value::String(x) if x == a => Some(at),
            toml::Value::Table(t) => t.iter().find_map(|(k, v)| key(v, a, if at.is_empty() { k.clone() } else { format!("{at}.{k}") })),
            _ => None,
        }
    }
    let key = key(&toml::Value::try_from(&m.config).ok()?, a, String::new())?;
    Some(Op::ConfigSet { key, value: model::near(m, a)?, after_today: false })
}

/// The company's currency set to the code it is written for: `€`, `eur` or
/// `EUR ` for EUR, where that is another.
fn currency_meant(m: &model::Books) -> Option<Op> {
    let c = &m.config.company.currency;
    let t = c.trim();
    let currency = input::sign_code(t).map(str::to_string).unwrap_or_else(|| t.to_uppercase());
    (currency != *c && model::commodity_ok(&currency)).then(|| Op::ConfigSet { key: "company.currency".into(), value: currency, after_today: false })
}

/// How the problems `abo check` lists are mended, from what each is of.
fn mending(s: &Store) -> String {
    // The books' setup, or how they stand to their home: abo changes
    // nothing until it is mended, as the first problem says.
    if s.apart().is_some() {
        return "To mend them, first:\n  the first, as it says: abo makes no change until then".into();
    }
    if s.behind && s.problems.len() == 1 {
        return "To mend them: as it says".into();
    }
    // Each tried, in memory, on the books the ones before it leave: shown
    // where its problem is gone after it, and none is brought.
    let (mut m, mut how) = (s.books.clone(), vec![]);
    let Ok(today) = store::today() else { return String::new() };
    while let Some((op, next)) = model::check(&m).iter().find_map(|v| {
        let held = model::check(&m);
        mends(&m, v, today).into_iter().find_map(|op| {
            let next = model::apply(&m, &op, today).ok()?;
            let left = model::check(&next);
            (left.len() < held.len() && !left.contains(v)).then_some((op, next))
        })
    }) {
        let argv = super::offer::plain(crate::command::argv(&op, &m));
        how.push(format!("`{}`", crate::command::shell(&argv.iter().map(String::as_str).collect::<Vec<_>>())));
        m = next;
    }
    let left = model::check(&m);
    how.extend(super::offer::wanted(&left).iter().map(super::offer::Wanted::to_string));
    // A problem of the books' own, none of the files': `abo restore` mends those.
    if how.is_empty() {
        how.push("no one command of abo's mends what is left: each change that mends one problem, and brings none, is made".into());
    }
    format!("To mend them:\n  {}", how.join("\n  "))
}

/// What may mend `v`, each to be tried.
fn mends(m: &model::Books, v: &model::Violation, today: model::Date) -> Vec<Op> {
    let set = |key: &str, value: &str| Op::ConfigSet { key: key.into(), value: value.into(), after_today: false };
    match (&v.of, v.code) {
        // The receivable or payable a VAT account, as a setting says: set to
        // another of its kind.
        (_, "I-C3") => [("invoice.receivable", "Assets", "receivable"), ("bill.payable", "Liabilities", "payable")]
            .into_iter()
            .flat_map(|(key, class, word)| m.accounts.iter().filter(move |a| model::class(a) == class && a.to_lowercase().contains(word) && m.base_of(a) == a.as_str()).map(move |a| set(key, a)))
            .collect(),
        // The company's currency written by its sign, or not in capitals;
        // a setting that names an account mistyped; else declared.
        (model::Subject::Account(a), "I-A1") => currency_meant(m).into_iter().chain(setting_meant(m, a)).chain([Op::AccountAdd(a.clone())]).collect(),
        (_, "I-A1" | "I-E4") => currency_meant(m).into_iter().collect(),
        // A plain entry to the receivable or payable: reverted, it moves nothing there.
        (model::Subject::Entry(id), "I-P3") => vec![Op::Revert { entry: *id, date: today, number: None, document: None }],
        _ => vec![],
    }
}

/// `commands` tried in turn on books `s`, in memory, as the command line
/// runs them: what refuses the last of them, nothing where it is taken; or
/// None, where one before it is refused, or it fails of anything but a rule.
pub(crate) fn tried(s: &Store, commands: &[Vec<String>]) -> Option<Vec<model::Violation>> {
    let (last, first) = commands.split_last()?;
    let asks = NI.swap(true, std::sync::atomic::Ordering::Relaxed);
    let r = store::on_trial(s.clone(), || {
        let run = |words: &Vec<String>| -> Option<Result<()>> {
            let cli = super::parsed(words).ok()?;
            // Those make no change of these books' log.
            if matches!(cli.cmd, Cmd::Init { .. } | Cmd::Receive { .. }) {
                return None;
            }
            Some(act(cli, s.root.clone(), words.clone()))
        };
        for c in first {
            run(c)?.ok()?;
        }
        match run(last)? {
            Ok(()) => Some(vec![]),
            Err(e) => e.downcast::<store::Refused>().ok().map(|r| r.0),
        }
    });
    NI.store(asks, std::sync::atomic::Ordering::Relaxed);
    r
}
