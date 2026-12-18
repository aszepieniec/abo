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

pub(crate) fn run(cli: Cli) -> Result<()> {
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
    // One command at a time in a company's books, whoever runs it; abo-web's
    // server takes the lock per change instead, and init has no books yet.
    // ponytail: held for the whole command, questions asked on the terminal
    // included; take it after the questions if that ever holds up the server.
    let _lock = match &cli.cmd {
        Cmd::Init { .. } => None,
        _ => repo::books_root(&here).ok().flatten().map(|root| repo::lock(&root, true)).transpose()?,
    };
    // A change is made on the home's last commit (MODEL.md §8): fetched,
    // and brought forward to it, before the books are read for it.
    let reads = matches!(cli.cmd, Cmd::Init { .. } | Cmd::Check | Cmd::Log { .. } | Cmd::Balance { .. } | Cmd::Pl { .. } | Cmd::Bs { .. } | Cmd::Invoices { .. } | Cmd::Bills { .. } | Cmd::Entries { .. } | Cmd::Comments { .. } | Cmd::Register { .. });
    if !reads {
        if let Some(root) = repo::books_root(&here).ok().flatten() {
            // `abo upgrade` makes books that follow no home their own (§8).
            if matches!(cli.cmd, Cmd::Upgrade) && crate::home::of(&root).is_none() {
                let branch = repo::git_in(&root, &["symbolic-ref", "-q", "--short", "HEAD"]).ok();
                crate::home::own(&root, branch.as_deref().map(str::trim));
            }
            // `abo upgrade` reads no home: it refuses a clone, naming the
            // home, which a clone made its own home is then upgraded for.
            if !matches!(cli.cmd, Cmd::Upgrade) {
                // What is changed, or how much, is what the books say: the
                // last statement, all that is open, all a directory holds.
                // `abo undo` says so itself, naming what it would take back.
                let by_the_books = match &cli.cmd {
                    Cmd::Unrecord { .. } | Cmd::Pay { amount: None, .. } | Cmd::WriteOff { amount: None, .. } | Cmd::Record { all: true, .. } => true,
                    Cmd::Corporate { change } => matches!(change, Some(CorporateCmd::Rm { .. } | CorporateCmd::Mv { .. })),
                    _ => false,
                };
                crate::home::synced(&root, by_the_books)?;
            } else if crate::home::is_own(&root) {
                crate::home::setup(&root).map_err(anyhow::Error::msg)?;
            }
        }
    }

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
        Cmd::Post { date, description, document, partner, agreement, postings } => {
            let mut s = Store::open(&here)?;
            let postings = input::postings(&s.books, &postings)?;
            let document = document.map(|d| input::filed(&s.books, &d)).transpose()?;
            // Dated as its document, unless said, as a bill is.
            let date = match (date.as_deref(), document.as_ref().and_then(|h| s.books.documents.get(h))) {
                (None, Some(d)) => d.date,
                (d, _) => input::day(d)?,
            };
            let op = Op::Post { date, description, postings, link: model::Link { partner, agreement }, document };
            changed(&mut s, &op, &[], cli.json)
        }
        Cmd::File { date, issuer, bill, src } => {
            let mut s = Store::open(&here)?;
            let bytes = std::fs::read(&src).with_context(|| format!("{}", src.display()))?;
            // What it is, from what it holds, not from its name.
            let ext = store::sniff(&bytes).with_context(|| format!("{}", src.display()))?.0.to_string();
            // An invoice written elsewhere, or its credit note: its PDF, named
            // after the number it prints, and dated as it.
            // `06` is no id, as abo writes none so (MODEL.md §2.7).
            let id_of = |b: &str| b.parse::<usize>().ok().filter(|_| !b.starts_with('0'));
            let printed = bill.as_deref().and_then(id_of).and_then(|id| {
                let e = s.books.entry(id)?;
                let credit = matches!(e.kind, model::Kind::Reversal { of, .. } if matches!(s.books.entry(of).map(|x| &x.kind), Some(model::Kind::External(..))));
                match &e.kind {
                    model::Kind::External(..) => Some((model::Of::External(id), e.kind.printed().unwrap_or_default().to_string(), e.date)),
                    _ if credit => Some((model::Of::Reversal(id), e.kind.printed().unwrap_or("credit note").to_string(), e.date)),
                    _ => None,
                }
            });
            if let Some((of, number, day)) = printed {
                let date = date.as_deref().map(|d| input::day(Some(d))).transpose()?.unwrap_or(day);
                let doc = model::Document { date, name: model::number_name(&number), ext, of: Some(of) };
                let sha256 = store::sha256(&bytes);
                let path = doc.path(&sha256);
                let op = Op::File { sha256, date, name: doc.name.clone(), ext: doc.ext.clone(), of: doc.of.clone() };
                return changed(&mut s, &op, &[(path, bytes)], cli.json);
            }
            let (Some(date), Some(issuer)) = (date, issuer) else { bail!("--date and --issuer are needed: the date on it, and who issued it") };
            let name = repo::slug(&issuer);
            if name.is_empty() {
                bail!("an issuer is needed, with letters or digits to name the file after");
            }
            let sha256 = store::sha256(&bytes);
            // A bill's id, or an agreement's version: `acme-hosting/2`.
            let of = match bill.as_deref().map(|b| b.rsplit_once('/')) {
                None => None,
                Some(Some((a, n))) => Some(model::Of::Version(a.to_string(), n.parse().map_err(|_| anyhow::anyhow!("--for {a}/{n}: {n} is not a version's number, such as 1"))?)),
                Some(None) => Some(model::Of::Entry(bill.as_deref().and_then(id_of).ok_or_else(|| input::Unreadable(format!("--for {} is neither an entry's id, as `abo entries` shows it, nor an agreement's version, such as acme-hosting/2", bill.as_deref().unwrap_or_default())))?)),
            };
            let doc = model::Document { date: input::day(Some(&date))?, name, ext, of };
            let path = doc.path(&sha256);
            let op = Op::File { sha256, date: doc.date, name: doc.name.clone(), ext: doc.ext.clone(), of: doc.of.clone() };
            changed(&mut s, &op, &[(path.clone(), bytes)], cli.json)
        }
        Cmd::Comment { entry, text, number } => {
            let mut s = Store::open(&here)?;
            // By --number, the one word given is what to say.
            let (entry, text) = match (text, &number) {
                (Some(t), None) => (Some(entry), t),
                (None, Some(_)) => (None, entry),
                _ => bail!("give the bill's id or the invoice's number and what to say; or --number and what to say"),
            };
            let of = input::debt_or_number(&s.books, entry.as_deref(), number.as_deref())?;
            changed(&mut s, &Op::Comment { of, text }, &[], cli.json)
        }
        Cmd::Uncomment { id } => {
            let mut s = Store::open(&here)?;
            let id = id.trim().parse().map_err(|_| input::not_found(format!("there is no comment {id}: give its id, as `abo comments` shows it")))?;
            changed(&mut s, &Op::Uncomment { id }, &[], cli.json)
        }
        Cmd::Comments { entry, number } => {
            let s = Store::open(&here)?;
            still(&s);
            let of = (entry.is_some() || number.is_some()).then(|| input::debt_or_number(&s.books, entry.as_deref(), number.as_deref())).transpose()?;
            if let Some(o) = of {
                match s.books.entry(o).map(|e| &e.kind) {
                    Some(model::Kind::Bill(..) | model::Kind::Invoice { .. } | model::Kind::External(..)) => {}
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
        Cmd::Unfile { document } => {
            let mut s = Store::open(&here)?;
            let sha256 = input::filed(&s.books, &document)?;
            changed(&mut s, &Op::Unfile { sha256 }, &[], cli.json)
        }
        Cmd::Bill { date, description, document, again, number, due, partner, paid_on, scan, issuer, postings } => {
            let mut s = Store::open(&here)?;
            // A scan filed with it, dated as the bill: filed and booked as one change.
            let filing = match &scan {
                Some(src) => {
                    let bytes = std::fs::read(src).with_context(|| format!("{}", src.display()))?;
                    let ext = store::sniff(&bytes).with_context(|| format!("{}", src.display()))?.0.to_string();
                    let name = repo::slug(issuer.as_deref().unwrap_or_default());
                    if name.is_empty() {
                        bail!("--issuer: an issuer is needed, with letters or digits to name the file after");
                    }
                    let (sha256, day) = (store::sha256(&bytes), input::day(date.as_deref())?);
                    // Filed already and waiting to be booked, or its bill
                    // reverted: booked by --document.
                    let standing = s.books.standing();
                    if let Some(d) = s.books.documents.get(&sha256).filter(|d| match d.of {
                        None => true,
                        Some(model::Of::Entry(b)) => !standing.get(b).copied().unwrap_or(false),
                        _ => false,
                    }) {
                        let path = d.path(&sha256);
                        let why = format!("this document is filed already, as {path}, and no standing bill books it: `abo bill --document {path} --desc <description> <postings>` books it");
                        return Err(store::Refused(vec![model::Violation::new("OP", why)]).into());
                    }
                    let path = model::Document { date: day, name: name.clone(), ext: ext.clone(), of: None }.path(&sha256);
                    Some((Op::File { sha256, date: day, name, ext, of: None }, path, bytes))
                }
                None => None,
            };
            let document = match &filing {
                Some((Op::File { sha256, .. }, ..)) => Some(sha256.clone()),
                _ => document.map(|d| input::filed(&s.books, &d)).transpose()?,
            };
            // Dated as its document, unless said; the model refuses another
            // date, and a document not filed.
            let date = match (date.as_deref(), document.as_ref().and_then(|h| s.books.documents.get(h))) {
                (None, Some(d)) => d.date,
                (d, _) => input::day(d)?,
            };
            let postings: Vec<model::Posting> = input::postings(&s.books, &postings)?;
            let more = model::BillMore { number: number.unwrap_or_default(), due: due.map(|d| input::day(Some(&d))).transpose()?, partner };
            // Paid when it came: the bill and its payment, as one change; the
            // payment dated --paid-on, else as the bill.
            let paid_on = paid_on.map(|d| input::day(Some(&d))).transpose()?;
            let typed = postings.clone();
            let (file, also): (Option<Op>, Vec<(String, Vec<u8>)>) = match filing {
                Some((op, path, bytes)) => (Some(op), vec![(path, bytes)]),
                None => (None, vec![]),
            };
            // Logged as typed, the one command of all it makes (MODEL.md §5.4).
            let scanned = |s: &Store, bill: &Op, paid: Option<model::Date>| {
                let at = also.first().map(|(p, _)| p.as_str());
                let name = match &file {
                    Some(Op::File { name, .. }) => name.as_str(),
                    _ => "",
                };
                crate::command::bill(bill, &typed, paid, at.map(|p| (p, name)), &s.books)
            };
            match s.books.paid_at_once(&postings) {
                Ok(Some(p)) => {
                    let bill = Op::Bill { date, description, postings: p.postings, document, again, more };
                    let from = p.from.clone();
                    let pay = Op::Pay { debt: s.books.entries.len() + 1, date: paid_on.unwrap_or(date), amount: p.amount, from: p.from, cost: p.cost };
                    let argv = scanned(&s, &bill, paid_on);
                    let ops: Vec<&Op> = file.iter().chain([&bill, &pay]).collect();
                    // A statement before the payment: the payment is what
                    // moves, by --paid-on, not the bill's date with it.
                    changed_as(&mut s, &ops, &also, argv, cli.json).map_err(|e| match e.downcast::<store::Refused>() {
                        Ok(store::Refused(v)) => store::Refused(
                            v.into_iter()
                                .map(|mut x| {
                                    if x.code == "N7" && matches!(&x.of, model::Subject::Account(a) if s.books.base_of(a) == s.books.base_of(&from)) {
                                        x.what = x.what.replace("and this is dated", "and its payment is dated").replace("; date it after ", "; pay it, with --paid-on, after ");
                                    }
                                    x
                                })
                                .collect(),
                        )
                        .into(),
                        Err(e) => e,
                    })
                }
                // Nothing for --paid-on to date: refused as the bill alone
                // would be, in its own words, or else said so.
                _ if paid_on.is_some() => {
                    let filed = match &file {
                        Some(f) => model::apply(&s.books, f, store::today()?).map_err(store::Refused)?,
                        None => s.books.clone(),
                    };
                    model::apply(&filed, &Op::Bill { date, description, postings, document, again, more }, store::today()?).map_err(store::Refused)?;
                    bail!("--paid-on dates the payment of a bill paid when it came, and these postings book a bill as they stand, not a bill and its payment (MODEL.md G-O13): leave --paid-on out; to pay it on another day, book the bill crediting what is owed, then `abo pay <id> --date <date>`")
                }
                _ => {
                    let bill = Op::Bill { date, description, postings, document, again, more };
                    match &file {
                        Some(f) => {
                            let argv = scanned(&s, &bill, None);
                            changed_as(&mut s, &[f, &bill], &also, argv, cli.json)
                        }
                        None => changed(&mut s, &bill, &[], cli.json),
                    }
                }
            }
        }
        Cmd::Invoice { mut to, mut partner, mut agreement, period, like, items, date, due_days, vat_rate, currency, reference, pay_to, note, mut customer_tax_id, income, preview, vat_reason } => {
            let mut s = Store::open(&here)?;
            let date = input::day(date.as_deref())?;
            // Like another: what it says, to whom it was, unless given.
            let like = match &like {
                Some(n) => {
                    let id = input::debt(&s.books, n)?;
                    let Some(model::Kind::Invoice { content: c, .. }) = s.books.entry(id).map(|e| &e.kind) else { bail!("--like {n}: {n} is not an invoice") };
                    if agreement.is_none() {
                        agreement = c.agreement.clone();
                    }
                    if to.is_empty() && partner.is_none() {
                        match s.books.partner_of(id) {
                            Some(p) => partner = Some(p.clone()),
                            None => {
                                to = c.customer.lines().map(String::from).collect();
                                if customer_tax_id.is_empty() {
                                    customer_tax_id = c.customer_tax_id.clone();
                                }
                            }
                        }
                    }
                    views::fields_of(&s.books, id)
                }
                None => None,
            };
            let period = period.as_deref().map(input::period).transpose()?;
            if to.is_empty() && partner.is_none() {
                bail!("a customer is needed: --partner <id>, one `abo partner` lists, or --to <name>, once for each line of their name and address");
            }
            // Under an agreement, what is not given is its invoice template's,
            // of the version in force on the day it is for: its period's first.
            let day = period.as_ref().map_or(date, |p| p.from);
            let template = agreement.as_ref().and_then(|a| s.books.agreements.get(a)).and_then(|a| a.template_on(day)).cloned();
            let draft = like.or(template).unwrap_or_default();
            let from = |given: Option<String>, k: &str| given.or_else(|| draft.get(k).cloned()).unwrap_or_default();
            let (reference, note, vat_reason) = (from(reference, "reference"), from(note, "note"), from(vat_reason, "vat_reason"));
            let currency = currency.or_else(|| draft.get("currency").cloned());
            let income = income.or_else(|| draft.get("income").cloned());
            let number = |k: &str| draft.get(k).map(|v| v.parse().with_context(|| format!("the invoice template: {k} {v} is not a number"))).transpose();
            let vat_rate = match vat_rate {
                Some(r) => Some(r),
                None => number("vat_rate")?,
            };
            let due_days = match due_days {
                Some(d) => Some(d),
                None => number("due_days")?.map(|d: Decimal| d.try_into().unwrap_or(i64::MAX)),
            };
            let items = if items.is_empty() { draft.get("items").map(|i| i.lines().map(String::from).collect()).unwrap_or_default() } else { items };
            let lines: Vec<model::Line> = items.iter().enumerate().map(|(n, raw)| input::line(n + 1, raw)).collect::<Result<_>>()?;
            let commodity = currency.unwrap_or_else(|| s.books.config.company.currency.clone());
            // An option's id, or the start of one alone; anything else the model refuses.
            let pay_to = pay_to
                .into_iter()
                .map(|id| match s.books.config.payment.keys().filter(|k| k.starts_with(&id)).collect::<Vec<_>>()[..] {
                    [k] if !s.books.config.payment.contains_key(&id) => k.clone(),
                    _ => id,
                })
                .collect();
            let more = model::InvoiceMore { customer_tax_id, income, due_days, pay_to, to: partner, agreement, period };
            // A line each; `\n` within one, as logs written before take it.
            let customer = to.iter().map(|l| l.replace("\\n", "\n")).collect::<Vec<_>>().join("\n");
            let op = |pdf: String| Op::Invoice {
                date,
                customer: customer.clone(),
                commodity: commodity.clone(),
                lines: lines.clone(),
                rate: vat_rate,
                reason: vat_reason.clone(),
                reference: reference.clone(),
                note: note.clone(),
                pdf,
                more: more.clone(),
            };
            if let Some(path) = preview {
                outside(&s, &path, "a preview")?;
                let number = crate::invoice::preview(&s, &op("0".repeat(64)), &path)?;
                let vat = model::apply(&s.books, &op("0".repeat(64)), store::today()?)
                    .ok()
                    .and_then(|n| match &n.entries.last()?.kind {
                        model::Kind::Invoice { content, .. } => Some(vat_said(&n, content, vat_rate.is_some())),
                        _ => None,
                    })
                    .unwrap_or_default();
                let r = serde_json::json!({ "number": number, "preview": path });
                return emit(cli.json, &r, || format!("Preview of invoice {number}{vat}, as it would be issued now, written to {}. Nothing is booked.", path.display()));
            }
            issue(&mut s, op, cli.json, vat_rate.is_some())
        }
        Cmd::Partner { change } => super::partners::partner(&here, cli.json, change),
        Cmd::Agreement { change } => super::partners::agreement(&here, cli.json, change),
        Cmd::Credit { date, note, number } => {
            let mut s = Store::open(&here)?;
            let invoice = input::debt(&s.books, &number)?;
            let date = input::day(date.as_deref())?;
            issue(&mut s, |pdf| Op::Credit { invoice, date, note: note.clone(), pdf }, cli.json, true)
        }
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
                    out += &format!("\n\nFiled, not booked yet; `abo bill --document <path> --desc <description> '<expense account> <amount>' {payable}` books one:\n  {}", waiting.join("\n  "));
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
        Cmd::Pay { debt: d, number, amount, from, cost, date } => {
            let mut s = Store::open(&here)?;
            let id = input::debt_or_number(&s.books, d.as_deref(), number.as_deref())?;
            let owed = s.books.debt(id).map(|d| d.owed.commodity).unwrap_or_default();
            let amount = match debt_amount(&s.books, id, amount.as_deref(), true)? {
                Some(q) => q,
                None => s.books.to_pay(id),
            };
            let cost = cost.map(|c| input::amount(&s.books, &c)).transpose()?;
            // In what is paid: the debt's commodity, or the cost's.
            // Not named: the option's account, which the payment books in
            // its commodity's, and says so (`filled`).
            let from = from.unwrap_or_else(|| {
                let a = s.books.paid_from_in(cost.as_ref().map_or(&owed, |c| &c.commodity));
                let base = s.books.base_of(&a);
                // Its option's account, where it is that account's in the
                // commodity, so that what is booked says so (`filled`).
                let options = || s.books.config.payment.values();
                if options().any(|o| o.account == base) && !options().any(|o| o.account == a) { base.to_string() } else { a }
            });
            let date = input::day(date.as_deref())?;
            let op = Op::Pay { debt: id, date, amount, from, cost };
            changed(&mut s, &op, &[], cli.json)
        }
        Cmd::WriteOff { debt: d, number, amount, credit, to, date, document } => {
            let mut s = Store::open(&here)?;
            let id = input::debt_or_number(&s.books, d.as_deref(), number.as_deref())?;
            let amount = debt_amount(&s.books, id, amount.as_deref(), false)?;
            let document = document.map(|d| input::filed(&s.books, &d)).transpose()?;
            // Dated as its document, unless said, as a bill is.
            let date = match (date.as_deref(), document.as_ref().and_then(|h| s.books.documents.get(h))) {
                (None, Some(d)) => d.date,
                (date, _) => input::day(date)?,
            };
            changed(&mut s, &Op::WriteOff { debt: id, date, to, amount, credit, document }, &[], cli.json)
        }
        Cmd::Revert { date, entry, number, document } => {
            let mut s = Store::open(&here)?;
            let id = input::debt(&s.books, &entry)?;
            let date = input::day(date.as_deref())?;
            let next = s.books.entries.len() + 1;
            let printed = number.clone().unwrap_or_else(|| "credit note".into());
            let (document, files) = pdf(document.as_deref(), date, &printed, model::Of::Reversal(next))?;
            changed(&mut s, &Op::Revert { entry: id, date, number, document }, &files, cli.json)
        }
        Cmd::BookInvoice { number, description, date, due, partner, agreement, document, postings } => {
            let mut s = Store::open(&here)?;
            let postings = input::postings(&s.books, &postings)?;
            let date = input::day(date.as_deref())?;
            let due = due.map(|d| input::day(Some(&d))).transpose()?;
            let next = s.books.entries.len() + 1;
            let (document, files) = pdf(document.as_deref(), date, &number, model::Of::External(next))?;
            let op = Op::External { date, description, postings, more: model::ExternalMore { number, due, partner, agreement }, document };
            changed(&mut s, &op, &files, cli.json)
        }
        Cmd::Reconcile { account, at, commodity, date, balance } => {
            let account = account.or(at);
            let s = Store::open(&here)?;
            let (account, commodity) = statement_account(&s.books, account.unwrap_or_else(|| s.books.paid_from()), commodity, "reconcile")?;
            if !s.books.accounts.contains(&account) {
                bail!("{account} is not declared; `abo account` lists those that are");
            }
            let date = input::day(date.as_deref())?;
            let r = views::reconciled(&s.books, &account, &commodity, date, balance);
            emit(cli.json, &r, || {
                let mut out = format!("{account} at {date} ({commodity})\n  in the books          {:>14}\n  cleared               {:>14}\n", r.books.text(" "), r.cleared.text(" "));
                if let (Some(st), Some(d)) = (&r.statement, &r.difference) {
                    out += &format!("  per the statement     {:>14}\n  to clear              {:>14}\n", st.text(" "), d.text(" "));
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
        Cmd::Record { account, commodity, date, balance, all, clears } => {
            let mut s = Store::open(&here)?;
            let (account, commodity) = statement_account(&s.books, account.unwrap_or_else(|| s.books.paid_from()), commodity, "record --account")?;
            let date = input::day(date.as_deref())?;
            let mut refs: std::collections::BTreeSet<model::PostingRef> = clears.iter().map(|c| input::posting_ref(c)).collect::<Result<_>>()?;
            if all {
                let cleared: std::collections::BTreeSet<_> = s.books.statements.values().flat_map(|st| st.clears.iter().copied()).collect();
                // Of `Assets:Bank` in CHF: its postings and `Assets:Bank:CHF`'s alike.
                refs.extend(s.books.all_postings().into_iter().filter(|(r, d, p)| s.books.same(&p.account, &account) && p.amount.commodity == commodity && *d <= date && !cleared.contains(r)).map(|(r, ..)| r));
            }
            let op = Op::Record { account: account.clone(), commodity: commodity.clone(), date, balance, clears: refs };
            changed(&mut s, &op, &[], cli.json)?;
            // How what it shows stands against the books, on its day.
            if !cli.json {
                let r = views::reconciled(&s.books, &account, &commodity, date, None);
                let n = r.outstanding.len();
                println!("{}", crate::model::answer::printed(&format!("The statement says {}.", views::Amount::new(&s.books, balance, &commodity).text(" "))));
                match n {
                    0 => println!("{}", crate::model::answer::printed(&format!("The books agree: {} in the books, all of it cleared.", r.books.text(" ")))),
                    _ => {
                        let left: rust_decimal::Decimal = r.outstanding.iter().filter_map(|o| o.amount.quantity.parse::<rust_decimal::Decimal>().ok()).sum();
                        let left = views::Amount::new(&s.books, left, &commodity);
                        println!("{}", crate::model::answer::printed(&format!("In the books {} on {date}; {n} posting{} not yet cleared, {} in all (`abo reconcile` lists them).", r.books.text(" "), if n == 1 { "" } else { "s" }, left.text(" "))));
                    }
                }
            }
            Ok(())
        }
        Cmd::Unrecord { account, commodity } => {
            let mut s = Store::open(&here)?;
            // The commodity as `record` and `reconcile` take it.
            let (account, commodity) = statement_account(&s.books, account.unwrap_or_else(|| s.books.paid_from()), commodity, "unrecord --account")?;
            let op = Op::Unrecord { account: account.clone(), commodity };
            changed(&mut s, &op, &[], cli.json)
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
        Cmd::Undo => {
            let mut s = Store::open(&here)?;
            let commit = s.undo()?;
            // As the log says it now: its last line's.
            let said = s.whats().last().cloned().unwrap_or_default().replacen("Take back: ", "Took back: ", 1).replacen("Make again: ", "Made again: ", 1);
            emit(cli.json, &serde_json::json!({ "commit": commit, "what": said }), || format!("{said}. Committed {commit}."))
        }
        Cmd::Receive { .. } => crate::home::receive(),
        Cmd::Restore => {
            let (commit, said) = Store::restore_at(&here)?;
            emit(cli.json, &serde_json::json!({ "commit": commit, "restored": said }), || match commit.is_empty() {
                true if said.is_empty() => "abo's files are as abo writes them, from the log: there is nothing to write again.".to_string(),
                true => format!("Wrote abo's files again, from the log, as the last commit holds them:\n  {}", said.join("\n  ")),
                false => format!("Wrote abo's files again, from the log:\n  {}\nCommitted {commit}.", said.join("\n  ")),
            })
        }
        Cmd::Company { name, address, country, tax_id } => {
            let mut s = Store::open(&here)?;
            let c = &s.books.config.company;
            if name.is_none() && address.is_empty() && country.is_none() && tax_id.is_none() {
                let shown = serde_json::json!({ "name": c.name, "address": c.address, "country": c.country, "tax_id": c.tax_id });
                return emit(cli.json, &shown, || {
                    [&c.name, &c.address, &c.country, &c.tax_id].iter().filter(|v| !v.is_empty()).map(|v| v.as_str()).collect::<Vec<_>>().join("\n")
                });
            }
            let address = (!address.is_empty()).then(|| address.join("\n"));
            changed(&mut s, &Op::Company { name, address, country, tax_id }, &[], cli.json)
        }
        Cmd::PaymentOptions { change } => {
            let mut s = Store::open(&here)?;
            let options = &s.books.config.payment;
            // An option by its id, or the start of one alone; an id that
            // names none is the model's to refuse.
            let find = |id: &str| -> Result<String> {
                if options.contains_key(id) {
                    return Ok(id.to_string());
                }
                match &options.keys().filter(|k| k.starts_with(id)).collect::<Vec<_>>()[..] {
                    [k] => Ok((*k).clone()),
                    [] => Ok(id.to_string()),
                    some => bail!("{id} is the start of more than one payment option: {}", some.iter().map(|k| k.as_str()).collect::<Vec<_>>().join(", ")),
                }
            };
            let others = |id: &str| options.keys().filter(|k| *k != id).cloned().collect::<Vec<_>>();
            let op = match change {
                None | Some(PaymentCmd::List) => None,
                // The flags answer the option's questions, as the terminal
                // and the form do: what is not given is what they offer.
                Some(PaymentCmd::Add { id, parts }) if parts.given() || ni() => {
                    let id = id.context("an option added with flags, or --ni, needs an id, a word of small letters, digits and dashes, given after add: `abo payment-options add <id> --kind <kind> --ni`, with its details as flags")?;
                    let mut answers = parts.answers();
                    answers.insert("id".into(), id);
                    let (id, option) = flagged_option(&s, answers, others(""))?;
                    Some(Op::OptionAdd { id, option })
                }
                Some(PaymentCmd::Add { id, .. }) => {
                    let start = id.map(|id| questions::Answers::from([("id".into(), id)])).unwrap_or_default();
                    let Some((id, option)) = ask_option(&s, start, others(""))? else {
                        println!("Nothing added.");
                        return Ok(());
                    };
                    Some(Op::OptionAdd { id, option })
                }
                Some(PaymentCmd::Edit { id, new_id, parts }) if new_id.is_some() || parts.given() || ni() => Some(Op::OptionEdit { id: find(&id)?, new_id, change: parts.change() }),
                Some(PaymentCmd::Edit { id, .. }) => {
                    let id = find(&id)?;
                    // Refused as the model refuses it, before any question.
                    let Some(o) = options.get(&id) else { bail!("there is no payment option {id}") };
                    let mut start = questions::option_answers(&id, o);
                    for k in ["label", "holder", "iban", "bic", "bank", "network", "address", "details"] {
                        start.entry(k.into()).or_default();
                    }
                    let Some((new, o)) = ask_option(&s, start, others(&id))? else {
                        println!("Nothing changed.");
                        return Ok(());
                    };
                    Some(Op::OptionEdit { new_id: (new != id).then_some(new), id, change: model::OptionChange::all(&o) })
                }
                // Removed by its whole id alone: the start of one may name another than meant.
                Some(PaymentCmd::Remove { id }) if !options.contains_key(&id) && find(&id).is_ok_and(|k| k != id) => {
                    bail!("there is no payment option {id}: {} is, and an option is removed by its whole id: `abo payment-options remove {0}`", find(&id)?)
                }
                Some(PaymentCmd::Remove { id }) => Some(Op::OptionRemove { id }),
            };
            let what = op.is_some();
            let commit = match &op {
                Some(op) => s.change(op, &[])?,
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
        Cmd::Config { change } => {
            let mut s = Store::open(&here)?;
            let keys = |s: &Store| flat(&toml::Value::try_from(&s.books.config).unwrap_or(toml::Value::Boolean(false)), "");
            match change {
                None | Some(ConfigCmd::List) => {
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
                Some(ConfigCmd::Set { after_today, key, value }) => {
                    changed(&mut s, &Op::ConfigSet { key, value, after_today }, &[], cli.json)
                }
                Some(ConfigCmd::Unset { key }) => {
                    changed(&mut s, &Op::ConfigUnset { key }, &[], cli.json)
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
        Cmd::Account { change } => {
            let mut s = Store::open(&here)?;
            match change {
                None | Some(AccountCmd::List) => {
                    let all: Vec<_> = s.books.accounts.iter().cloned().collect();
                    emit(cli.json, &all, || all.join("\n"))
                }
                Some(AccountCmd::Add { account }) => changed(&mut s, &Op::AccountAdd(account.clone()), &[], cli.json),
                Some(AccountCmd::Remove { account }) => changed(&mut s, &Op::AccountRemove(account.clone()), &[], cli.json),
                Some(AccountCmd::Move { date, names }) => {
                    let date = input::day(date.as_deref())?;
                    let ops = super::ops::moves(&names, date)?;
                    match &ops[..] {
                        [op] => changed(&mut s, op, &[], cli.json),
                        _ => changed_as(&mut s, &ops.iter().collect::<Vec<_>>(), &[], crate::command::moves(&names, date), cli.json),
                    }
                }
            }
        }
        Cmd::Commodity { change } => {
            let mut s = Store::open(&here)?;
            match change {
                None | Some(CommodityCmd::List) => {
                    let all = s.books.commodities.clone();
                    emit(cli.json, &all, || all.iter().map(|(c, p)| format!("{c} {p}")).collect::<Vec<_>>().join("\n"))
                }
                Some(CommodityCmd::Add { code, places }) => changed(&mut s, &Op::CommodityAdd(code.clone(), places), &[], cli.json),
                Some(CommodityCmd::Remove { code }) => changed(&mut s, &Op::CommodityRemove(code.clone()), &[], cli.json),
            }
        }
        Cmd::Price { change } => {
            let mut s = Store::open(&here)?;
            match change {
                None | Some(PriceCmd::List) => {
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
                            a.quantity = p.quantity.normalize().to_string();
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
                Some(PriceCmd::Add { date, code, price }) => {
                    // The date first, as typed: left out, the commodity takes its place.
                    if model::ymd(&date).is_none() && date.starts_with(|c: char| c.is_alphabetic()) {
                        bail!("{date} is not a date: a price is added as `abo price add <date> <c> <price>`, the date first, such as 2026-09-30");
                    }
                    let date = input::day(Some(&date))?;
                    let price = input::amount(&s.books, &price.join(" "))?;
                    changed(&mut s, &Op::PriceAdd { of: code.clone(), date, price }, &[], cli.json)
                }
                Some(PriceCmd::Remove { date, code }) => {
                    let date = input::day(Some(&date))?;
                    changed(&mut s, &Op::PriceRemove { of: code.clone(), date }, &[], cli.json)
                }
            }
        }
        Cmd::Check => {
            // The home fetched, and nothing here changed: books not as it
            // holds them fail, that the first problem.
            let why = repo::books_root(&here)?.and_then(|root| crate::home::compared(&root));
            let s = Store::open(&here)?.found(why);
            if let Some(said) = s.taken() {
                eprintln!("Note: {}.", said.said);
            }
            // A change abo did not make holds every change up, though the
            // books read without a problem: one under corporate/, say.
            if let (true, Some(why)) = (s.problems.is_empty(), s.hand_edit()?) {
                emit(cli.json, &[&why], || why.clone())?;
                // Under --json the array is the answer, one document: the
                // exit status says it is a problem.
                if cli.json {
                    std::process::exit(1);
                }
                bail!("the books hold a change abo did not make");
            }
            // What holds undo up is said here too: check and undo agree.
            let undo = s.git_holds_undo_up()?.into_iter().chain(exchange_notes(&s.books)).reduce(|a, b| format!("{a}\n{b}"));
            // The hand journal's entries, each with its command: no problem.
            let hand: Vec<String> = match s.hand() {
                Ok(es) => es.into_iter().map(|e| e.said).collect(),
                Err(e) => vec![e],
            };
            let said: Vec<String> = s.problems.iter().chain(&undo).cloned().chain((!cli.json && !s.problems.is_empty()).then(|| mending(&s))).chain(hand).collect();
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
        Cmd::Upgrade => {
            let (commit, said) = crate::upgrade::upgrade(&here)?;
            emit(cli.json, &serde_json::json!({ "commit": commit, "said": said }), || {
                let more: String = said.iter().map(|l| format!("\n{l}")).collect();
                format!("Gave the books a log, abo.log, from what the abo before it kept. Committed {commit}.{more}")
            })
        }
        Cmd::Balance { args } => passthrough(&here, "balance", &args, cli.json),
        Cmd::Register { args } => passthrough(&here, "register", &args, cli.json),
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

/// Operations as one change logged as one command (`Store::change_as`),
/// each said as done.
pub(crate) fn changed_as(s: &mut Store, ops: &[&Op], also: &[(String, Vec<u8>)], argv: Vec<String>, json: bool) -> Result<()> {
    let before = s.books.entries.len();
    let (commit, what) = s.change_as(ops, also, argv)?;
    // The entries it made: the first as `entry`, as a change of one says it.
    let entries: Vec<usize> = (before + 1..=s.books.entries.len()).collect();
    let warnings = commit.as_ref().map(|_| cautions(&s.books, ops, entries.last().copied())).unwrap_or_default();
    let r = serde_json::json!({ "commit": commit, "entry": entries.first(), "entries": entries, "what": what, "warnings": warnings });
    let warned: String = warnings.iter().map(|w| format!("\nWarning: {w}.")).collect();
    emit(json, &r, || match &commit {
        None => "Nothing to change: the books say that already.".to_string(),
        Some(c) => format!("{}.{}{warned}\nCommitted {c}.", what.iter().map(|w| past(w)).collect::<Vec<_>>().join(".\n"), filled(&s.books, ops, before)),
    })?;
    still_after(s);
    Ok(())
}

/// The account a statement is of, and its commodity: under one with an
/// account for each commodity, the commodity's, or the one alone; the
/// commodity, as given, or the one the account is named after or holds,
/// else the company's.
/// `--amount` of pay or write-off: in the debt's commodity, written or not;
/// none where not given. Of what is no debt, what it owes is not asked:
/// paying it, or writing it off, is refused as it is. `cost`: what was
/// paid in another commodity is `--cost`, as the refusal says.
pub(crate) fn debt_amount(b: &model::Books, id: usize, amount: Option<&str>, cost: bool) -> Result<Option<Decimal>> {
    let (Some(a), Some(d)) = (amount, b.debt(id)) else { return Ok(None) };
    let owed = d.owed.commodity;
    match input::amount_in(Some(&owed), a) {
        Ok(x) if x.commodity == owed => Ok(Some(x.quantity)),
        Ok(x) => {
            let also = if cost { format!("; what was paid in {} is --cost '{a}'", x.commodity) } else { String::new() };
            bail!("--amount {a} is in {}, and {} is owed in {owed}: give the amount in {owed}{also}", x.commodity, model::name(b, id))
        }
        Err(e) => bail!("--amount {a}: {e}"),
    }
}

fn statement_account(b: &model::Books, account: String, commodity: Option<String>, cmd: &str) -> Result<(String, String)> {
    let mut account = account;
    if b.accounts.contains(&account) && !b.postable(&account) {
        let per: Vec<&String> = b.accounts.iter().filter(|a| a.len() > account.len() && a.starts_with(&account) && b.base_of(a) == account).collect();
        match (&commodity, &per[..]) {
            (Some(c), _) => account = model::suffixed(b, &account, c),
            (None, [one]) => account = (*one).clone(),
            (None, [first, ..]) => bail!(
                "{account} has an account under it for each commodity, {}: a statement is of one, `abo {cmd} {first}`",
                per.iter().map(|a| a.as_str()).collect::<Vec<_>>().join(", ")
            ),
            (None, []) => {}
        }
    }
    // What it holds with its accounts in commodities: one account in each.
    let mut held: Vec<String> = b.balances().into_keys().filter(|(a, _)| b.same(a, &account)).map(|(_, c)| c).collect();
    held.dedup();
    let commodity = commodity
        .or_else(|| account.rsplit_once(':').map(|(_, c)| c.to_string()).filter(|c| b.commodities.contains_key(c)))
        .or_else(|| (held.len() == 1).then(|| held[0].clone()))
        .unwrap_or_else(|| b.config.company.currency.clone());
    Ok((account, commodity))
}

/// The accounts abo booked to in place of those named, the commodity's own
/// under or beside them, said: `Liabilities:Payable` as
/// `Liabilities:Payable:EUR`. Of `ops`, which made the entries after `before`.
fn filled(b: &model::Books, ops: &[&Op], before: usize) -> String {
    let mut said: Vec<String> = vec![];
    // Each operation that makes an entry, in turn: a document filed makes none.
    for (k, op) in ops.iter().filter(|o| !matches!(o, Op::File { .. })).enumerate() {
        let id = before + 1 + k;
        let Some(e) = b.entries.get(id - 1) else { continue };
        let postings = match &e.kind {
            model::Kind::Plain(ps, _) | model::Kind::Bill(ps, _) => ps.clone(),
            model::Kind::Payment { postings, .. } => postings.clone(),
            _ => continue,
        };
        let named: Vec<(String, String)> = match op {
            Op::Post { postings: ps, .. } | Op::Bill { postings: ps, .. } => ps.iter().zip(&postings).map(|(a, b)| (a.account.clone(), b.account.clone())).collect(),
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

/// What to warn of after `ops` (Books::cautions): the key they set, and
/// the last entry they booked.
fn cautions(b: &model::Books, ops: &[&Op], entry: Option<usize>) -> Vec<String> {
    let key = ops.iter().find_map(|op| match op {
        Op::ConfigSet { key, .. } | Op::ConfigUnset { key } => Some(key.as_str()),
        _ => None,
    });
    b.cautions(key, entry)
}

/// Make a change, and say what it made.
/// A PDF given with an invoice written elsewhere, or its credit note: its
/// hash and extension, for the operation, and the file as it is filed,
/// named after the number it prints and dated as its entry.
fn pdf(src: Option<&std::path::Path>, date: model::Date, number: &str, of: model::Of) -> Result<(Option<(String, String)>, Vec<(String, Vec<u8>)>)> {
    let Some(src) = src else { return Ok((None, vec![])) };
    let bytes = std::fs::read(src).with_context(|| format!("{}", src.display()))?;
    let ext = store::sniff(&bytes).with_context(|| format!("{}", src.display()))?.0.to_string();
    let sha256 = store::sha256(&bytes);
    let path = model::Document { date, name: model::number_name(number), ext: ext.clone(), of: Some(of) }.path(&sha256);
    Ok((Some((sha256, ext)), vec![(path, bytes)]))
}

pub(crate) fn changed(s: &mut Store, op: &Op, also: &[(String, Vec<u8>)], json: bool) -> Result<()> {
    let before = s.books.entries.len();
    let commit = s.change(op, also)?;
    // As the log has it, which is the commit's subject.
    let what = s.whats().last().cloned().unwrap_or_default();
    let what = what.as_str();
    let entry = (s.books.entries.len() > before).then_some(s.books.entries.len());
    let description = entry.map(|id| s.books.entries[id - 1].description.clone());
    let warnings = commit.as_ref().map(|_| cautions(&s.books, &[op], entry)).unwrap_or_default();
    let r = serde_json::json!({ "commit": commit, "entry": entry, "what": what, "warnings": warnings });
    let warned: String = warnings.iter().map(|w| format!("\nWarning: {w}.")).collect();
    emit(json, &r, || match (&commit, entry, description) {
        (None, ..) => "Nothing to change: the books say that already.".to_string(),
        // What moves money is said with its amount, as the log says it.
        (Some(c), Some(id), Some(_)) if matches!(op, Op::Pay { .. } | Op::WriteOff { .. } | Op::Revert { .. }) => format!("{}: entry {id}.{}{}{warned}\nCommitted {c}.", past(what), exchanged(&s.books, id), filled(&s.books, &[op], before)),
        (Some(c), Some(id), Some(d)) => format!("Booked entry {id}: {d}.{}{warned}\nCommitted {c}.", filled(&s.books, &[op], before)),
        (Some(c), ..) => format!("{}.{warned} Committed {c}.", past(what)),
    })?;
    still_after(s);
    Ok(())
}

/// Exchange gains and losses payments booked before abo booked them, each
/// said with the commands that book it: its payments taken back, and paid
/// again, at what they cost.
fn exchange_notes(b: &model::Books) -> Vec<String> {
    b.exchange_unbooked()
        .into_iter()
        .map(|(debt, pays, took, difference)| {
            let what = if difference.quantity > rust_decimal::Decimal::ZERO { "loss" } else { "gain" };
            let id = b.number_text(debt).unwrap_or_else(|| debt.to_string());
            let reverts: Vec<String> = pays.iter().map(|(p, ..)| format!("`abo revert {p}`")).collect();
            let again: Vec<String> = pays.iter().map(|(_, a, k, from)| format!("`abo pay {id} --amount {} --cost '{} {}' --from {from}`", a.quantity, k.quantity, k.commodity)).collect();
            format!(
                "Note: {} was paid at {} {} where its share of what it was booked at is {} {}: an exchange {what} of {} {}, booked nowhere. {}, then {}, books it.",
                model::name(b, debt),
                took.quantity,
                took.commodity,
                took.quantity + difference.quantity * b.debt(debt).map_or(rust_decimal::Decimal::ONE, |d| d.sign),
                took.commodity,
                difference.quantity.abs(),
                difference.commodity,
                reverts.join(", "),
                again.join(", ")
            )
        })
        .collect()
}

/// What a payment booked as an exchange gain or loss, said: it cost more,
/// or less, than its debt was booked at; or brought in less, or more. A
/// reversal takes it back; one that makes a part stand again books it as
/// the part does.
fn exchanged(b: &model::Books, id: usize) -> String {
    let e = &b.entries[id - 1];
    let of = match model::remakes(b, id).map_or(&e.kind, |a| &b.entries[a - 1].kind) {
        model::Kind::Payment { of, .. } => Some(*of),
        _ => None,
    };
    let invoice = of.and_then(|d| b.debt(d)).is_some_and(|d| d.sign > rust_decimal::Decimal::ZERO);
    b.postings(id)
        .iter()
        .filter(|p| p.account == model::EXCHANGE_LOSSES || p.account == model::EXCHANGE_GAINS)
        .map(|p| {
            let loss = p.account == model::EXCHANGE_LOSSES;
            let (what, q, c) = (if loss { "loss" } else { "gain" }, p.amount.quantity.abs(), &p.amount.commodity);
            match (of, invoice, loss) {
                (None, ..) => format!("\nIt takes back an exchange {what} of {q} {c}, booked to {}.", p.account),
                (_, true, _) => format!("\nIt brings in {q} {c} {} than its debt was booked at: an exchange {what}, booked to {}.", if loss { "less" } else { "more" }, p.account),
                (_, false, _) => format!("\nIt cost {q} {c} {} than its debt was booked at: an exchange {what}, booked to {}.", if loss { "more" } else { "less" }, p.account),
            }
        })
        .collect()
}

/// Problems the books hold still after a change, read afresh: a change may
/// mend one, and goes ahead on the others, which are said, so that it does
/// so knowingly.
fn still_after(s: &Store) {
    say_still(s, || Store::open(&s.root).map_or(0, |now| now.problems.len()));
}

/// Problems the books hold, as a command that changes nothing read them.
pub(crate) fn still(s: &Store) {
    say_still(s, || s.problems.len());
}

fn say_still(s: &Store, problems: impl FnOnce() -> usize) {
    // A change abo did not make is what most needs saying: abo changes
    // nothing while it is there, though it still reports.
    if let Ok(files) = s.edited() {
        if !files.is_empty() {
            eprintln!("warning: {} {} a change abo did not make, and abo changes nothing until it is taken out or committed; `abo check` shows it", crate::model::answer::printed(&files.join(" ")), if files.len() == 1 { "holds" } else { "hold" });
            return;
        }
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


/// Issue an invoice or a credit note, and say so.
/// `given`: the VAT rate was given, not chosen by abo's default.
pub(crate) fn issue(s: &mut Store, op: impl Fn(String) -> Op, json: bool, given: bool) -> Result<()> {
    let r = crate::invoice::issue(s, op)?;
    for w in &r.warnings {
        eprintln!("Warning: {}", crate::model::answer::printed(w));
    }
    let e = &s.books.entries[r.entry - 1];
    let what = if matches!(e.kind, model::Kind::CreditNote { .. }) { "Credit note" } else { "Invoice" };
    let vat = match &e.kind {
        model::Kind::Invoice { content, .. } => vat_said(&s.books, content, given),
        _ => String::new(),
    };
    emit(json, &r, || format!("{what} {} for {}{vat}: {}\nCommitted {}.", r.number, r.total.text(" "), r.pdf, r.commit))
}

/// The VAT an invoice charges, as its line says it: ", VAT 10%", ", no VAT";
/// and a warning where its customer's tax number names a country and the
/// company's names none, which the default rate cannot then tell apart.
pub(crate) fn vat_said(b: &model::Books, c: &model::Content, given: bool) -> String {
    let (rate, why, configured) = views::vat_taken(b, c, given);
    // A rate abo chose may be another: the flag that says so.
    let tail = if configured { "; --vat-rate gives another" } else { "" };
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
    if json {
        println!("{}", serde_json::to_string_pretty(value)?);
    } else {
        // Whatever it says back of what was typed, nothing hidden.
        println!("{}", crate::model::answer::printed(&human()));
    }
    Ok(())
}


/// `abo config set` of the setting that names account `a`, to the declared
/// account `a` is a typo of, where that runs.
fn setting_meant(s: &Store, a: &str) -> Option<String> {
    fn key(v: &toml::Value, a: &str, at: String) -> Option<String> {
        match v {
            toml::Value::String(x) if x == a => Some(at),
            toml::Value::Table(t) => t.iter().find_map(|(k, v)| key(v, a, if at.is_empty() { k.clone() } else { format!("{at}.{k}") })),
            _ => None,
        }
    }
    let key = key(&toml::Value::try_from(&s.books.config).ok()?, a, String::new())?;
    let to = model::near(&s.books, a)?;
    let line = format!("`abo config set {key} {to}`");
    Some(line)
}

/// `abo config set company.currency` of the code the currency set by
/// hand is written for, `€`, `eur` or `EUR ` for EUR, where that is another.
fn currency_meant(s: &Store) -> Option<String> {
    let c = &s.books.config.company.currency;
    let t = c.trim();
    let currency = input::sign_code(t).map(str::to_string).unwrap_or_else(|| t.to_uppercase());
    (currency != *c && model::commodity_ok(&currency)).then(|| format!("`abo config set company.currency {currency}`"))
}

/// How the problems `abo check` lists are mended, from what each is of.
fn mending(s: &Store) -> String {
    // The books' setup, or how they stand to their home: abo changes
    // nothing until it is mended, as the first problem says.
    if let Some(why) = s.apart() {
        // Merely behind, the next change brings them forward itself.
        // As a change sent and not settled: the next change settles it.
        if why.starts_with("these books are behind") || why.contains(", is not settled: ") {
            return "To mend them: as it says".into();
        }
        return "To mend them, first:\n  the first, as it says: abo makes no change until then".into();
    }
    // Changes abo did not make come first: abo changes nothing while they
    // are there, so no abo command is a way out of them.
    if let Ok(Some(why)) = s.hand_edit() {
        return format!("To mend them, first:\n{why}");
    }
    // What differs from abo's last commit holds every change up but
    // `abo restore`, which is the one mend.
    if let Some(mend) = s.restore_mend() {
        return format!("To mend them, first:\n  {mend}");
    }
    let mut how: Vec<String> = vec![];
    let broken = model::check(&s.books);
    let mut by_hand = s.problems.len();
    // The receivable or payable a VAT account, as a setting says: set to
    // another, of its kind and no VAT account, where that runs; what it
    // breaks besides, an invoice's postings to both, is mended with it.
    let vats: Vec<String> = s.books.vat_accounts().into_iter().cloned().collect();
    let resettable = |v: &model::Violation| {
        let (key, class, word) = if v.what.starts_with("invoice.receivable names ") {
            ("invoice.receivable", "Assets", "receivable")
        } else if v.what.starts_with("bill.payable ") {
            ("bill.payable", "Liabilities", "payable")
        } else {
            return None;
        };
        (v.code == "I-C3" && v.what.contains(", which is the VAT account ")).then_some(())?;
        let near = |a: &str| vats.iter().any(|x| a == x || a.starts_with(&format!("{x}:")) || x.starts_with(&format!("{a}:")));
        let to = s.books.accounts.iter().find(|a| model::class(a) == class && a.to_lowercase().contains(word) && s.books.base_of(a) == a.as_str() && !near(a))?;
        Some(format!("`abo config set {key} {to}`"))
    };
    let reset: Vec<String> = broken.iter().filter_map(resettable).collect();
    for v in &broken {
        let line = match (&v.of, v.code) {
            (_, "I-C3") if resettable(v).is_some_and(|l| reset.contains(&l)) => resettable(v).unwrap_or_default(),
            (model::Subject::Entry(id), "I-P3") if !reset.is_empty() && !matches!(s.books.entry(*id).map(|e| &e.kind), Some(model::Kind::Plain(..))) => {
                by_hand = by_hand.saturating_sub(1);
                continue;
            }
            // A name no account takes (N13): nothing to declare; mended by hand.
            (model::Subject::Account(a), "I-A1") if !model::account_canonical(a) => continue,
            // The company's currency written by its sign, or not in
            // capitals: set as its code, which mends what it breaks too.
            (_, "I-A1" | "I-E4") if currency_meant(s).is_some() => currency_meant(s).unwrap_or_default(),
            // A setting that names it, mistyped: set to the account meant.
            (model::Subject::Account(a), "I-A1") if setting_meant(s, a).is_some() => setting_meant(s, a).unwrap_or_default(),
            (model::Subject::Account(a), "I-A1") if addable(Some(&s.books), a) => format!("`abo account add {a}`"),
            (model::Subject::Account(_), "I-A1") => continue,
            (model::Subject::Commodity(c), "I-A1") if c.to_uppercase() != *c => format!("`abo commodity add {} <places>`, and {c} written {0}", c.to_uppercase()),
            (model::Subject::Commodity(c), "I-A1") => format!("`abo commodity add {c} <places>`"),
            // A plain entry to the receivable or payable: reverted, it moves nothing there.
            (model::Subject::Entry(id), "I-P3") if matches!(s.books.entry(*id).map(|e| &e.kind), Some(model::Kind::Plain(..))) => {
                // Reverted where a change may move it; where N9 refuses,
                // as a statement shows it, its posting moved by hand to an
                // account of its own.
                let revert = format!("`abo revert {id}`, and what is owed booked as a bill or an invoice");
                if store::today().is_ok_and(|t| model::apply(&s.books, &Op::Revert { entry: *id, date: t, number: None, document: None }, t).is_ok()) {
                    revert
                } else {
                    // Refused, as a statement shows it or a closed period
                    // holds it: its posting there moved by hand, to an
                    // account of its own in its commodity, and a statement
                    // of that account, which shows it, with it.
                    let debts = [Some(s.books.config.invoice.receivable.clone()), s.books.payable()];
                    let all = s.books.postings(*id);
                    let on: Vec<&model::Posting> = all.iter().filter(|p| debts.iter().flatten().any(|d| s.books.base_of(&p.account) == d.as_str())).collect();
                    let to: Vec<String> = on.iter().map(|p| if p.amount.commodity == s.books.config.company.currency { "Equity:Opening".to_string() } else { format!("Equity:Opening:{}", p.amount.commodity) }).collect();
                    let stated: Vec<String> = on.iter().filter(|p| s.books.statements.keys().any(|k| k.0 == p.account)).map(|p| p.account.clone()).collect();
                    let with = if stated.is_empty() { String::new() } else { format!(", and the statements of {} with it, as they show it", stated.join(", ")) };
                    format!(
                        "by hand, as `abo revert {id}` is refused: at its line, post what it posts to {} to {} in its place, declared in journal/accounts.journal{with}, and commit that; then what is owed booked as a bill or an invoice",
                        on.iter().map(|p| p.account.as_str()).collect::<Vec<_>>().join(" and "),
                        to.join(" and "),
                    )
                }
            }
            _ => continue,
        };
        by_hand = by_hand.saturating_sub(1);
        if !how.contains(&line) {
            how.push(line);
        }
    }
    if by_hand > 0 {
        let rest = if how.is_empty() { "" } else { ", for the rest" };
        how.push(format!("by hand, at the line named{rest}, then committed yourself; git log -p shows what changed there"));
    }
    format!("To mend them:\n  {}", how.join("\n  "))
}

/// Whether `abo account add a` would be taken by `books`, if known.
fn addable(books: Option<&model::Books>, a: &str) -> bool {
    // Taken by the model, and on books that break a rule, mending one (MODEL.md §8).
    books.is_none_or(|m| {
        let held = model::check(m).len();
        store::today().is_ok_and(|t| model::apply(m, &model::Op::AccountAdd(a.into()), t).is_ok_and(|n| held == 0 || model::check(&n).len() < held))
    })
}

/// Whether the books take the commands `text` offers, each on those before
/// it: tried in memory, on the state alone (`model::apply`). One with a blank
/// left, one that only reads, and one whose words leave a default to the
/// command itself are not tried: None where none is.
pub(crate) fn takes(m: &model::Books, text: &str, today: model::Date) -> Option<Result<(), String>> {
    let mut n = m.clone();
    let mut tried = false;
    // In backticks, as abo writes one it offers.
    for cmd in text.split('`').skip(1).step_by(2).filter(|c| c.starts_with("abo ")) {
        if cmd.contains('<') && cmd.contains('>') || cmd.contains("...") {
            continue;
        }
        let Some(argv) = crate::command::unshell(cmd).filter(|a| !a.iter().all(|w| w.chars().all(|c| c.is_ascii_lowercase() || c == '-'))) else { continue };
        // As given, else on today, the day a command takes where it is
        // given none.
        let mut dated = argv.clone();
        dated.insert(1, format!("--date={today}"));
        let Some(ops) = [&argv, &dated].into_iter().find_map(|a| super::ops::ops(a, &n, None).ok()) else { continue };
        for op in ops {
            tried = true;
            match model::apply(&n, &op, today) {
                Ok(next) => n = next,
                Err(v) => return Some(Err(format!("`{cmd}`: {}", v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join("; ")))),
            }
        }
    }
    tried.then_some(Ok(()))
}

/// What to type to get past a refusal, where what it is of says: the
/// commands that declare, price or take out what it lacks, and the flags it
/// wants.
pub(crate) fn hints(r: &store::Refused, books: Option<&model::Books>) -> Vec<String> {
    use model::Subject;
    let addable = |a: &str| addable(books, a);
    let mut v: Vec<String> = vec![];
    for x in &r.0 {
        let h = match (x.code, &x.of) {
            // A sign, as hledger reads it, is a commodity of its own.
            ("I-A1", Subject::Commodity(c)) if input::sign_code(c).is_some() => format!(
                "{}, if that is what is meant, in its place: {c} is a commodity of its own, as hledger reads it; else `abo commodity add {c} <places>`",
                input::sign_code(c).unwrap_or_default()
            ),
            ("I-A1", Subject::Commodity(c)) if c.to_uppercase() != *c => format!("{c} written in capitals, {}; and, if {0} is not declared, `abo commodity add {0} <places>`, its places the digits after the point, 2 for most currencies", c.to_uppercase()),
            ("I-A1", Subject::Commodity(c)) => format!("`abo commodity add {c} <places>`, its places the digits after the point, 2 for most currencies"),
            // ponytail: the account likely meant, read back from the message's end.
            // Not a name an account can have: nothing to declare.
            ("I-A1", _) if x.what.contains(", and cannot be:") => continue,
            ("I-A1", Subject::Account(a)) if x.what.ends_with(", which is declared first") && addable(a.rsplit_once(':').map_or(a.as_str(), |(x, _)| x)) => format!("`abo account add {}`", a.rsplit_once(':').map_or(a.as_str(), |(x, _)| x)),
            ("I-A1", Subject::Account(_)) if x.what.ends_with(", which is declared first") => continue,
            ("I-A1", of) => match (x.what.strip_suffix(" is").and_then(|w| w.rsplit_once(": ")), of) {
                // The account a commodity's is under: that one, in that commodity.
                (Some((_, meant)), Subject::Account(a)) if a.strip_prefix(meant).is_some_and(|r| r.starts_with(':')) => format!("{meant} in place of {a}"),
                (Some((_, meant)), Subject::Account(a)) if addable(a) => format!("{meant} in place of {a}, if that is what was meant; else `abo account add {a}`"),
                (Some((_, meant)), Subject::Account(a)) => format!("{meant} in place of {a}"),
                // Not a name an account can have: only the one meant.
                (Some((typed, meant)), _) => format!("{meant} in place of {}", typed.strip_suffix(" is not declared").unwrap_or(typed)),
                (None, Subject::Account(a)) if !model::account_canonical(a) || !addable(a) => continue,
                (None, Subject::Account(a)) => format!("`abo account add {a}`"),
                (None, _) => continue,
            },
            ("I-E4", Subject::Commodity(c)) => {
                // As the refusal says them: `no price of USD in EUR on or before 2026-03-01`.
                let after = |w: &str| x.what.split(w).nth(1).and_then(|r| r.split([' ', ':']).next()).map(str::to_string);
                let (home, date) = (after(&format!("no price of {c} in ")).unwrap_or("<company currency>".into()), after("on or before ").unwrap_or("<date>".into()));
                // Priced that day in another, with no price: that one.
                let c = after(", nor of ").map_or(c.clone(), |c| c.trim_end_matches(',').to_string());
                let date = date.trim_end_matches(',');
                format!("`abo price add {date} {c} <price> {home}`")
            }
            ("I-I1", Subject::Field("reason")) => "--vat-reason '<why no VAT is charged>'".into(),
            ("I-I1", Subject::Field("default rate")) => "--vat-reason '<why no VAT is charged>'; or --vat-rate <percent>, to charge VAT after all".into(),
            ("N12", _) if x.what.contains("is given with no cost") => {
                let there = x.what.split(" itself or in ").nth(1).and_then(|r| r.split(", to pay").next()).unwrap_or("the account in the cost's commodity");
                format!("the payment in the debt's own commodity, at no cost; or {there} funded first, by an entry of the money that came in")
            }
            // As `X in place of Y`, so that it is tried, and offered only if it runs.
            ("N12", Subject::Account(_)) if x.what.ends_with(" to an account of its own") => continue,
            ("N12", Subject::Account(a)) if x.what.contains(" is named after ") => {
                let to = x.what.rsplit(" to ").next().unwrap_or_default();
                format!("{to} in place of {a}")
            }
            // Dated back into another commodity's days: the refusal says when.
            ("N12", _) if x.what.contains(" would hold ") && x.what.contains("a reversal moves") => "the opposite as an entry of its own, `abo post`".into(),
            ("N12", _) if x.what.contains(" would hold ") => continue,
            // A reversal, which moves what its entry moved, where: the
            // opposite as an entry of its own goes to the account in it.
            ("N12", Subject::Account(a)) if x.what.contains("a reversal moves") => {
                let c = x.what.split_once(" through it").and_then(|(m, _)| m.rsplit(' ').next()).unwrap_or("<commodity>");
                format!("the opposite as an entry of its own, `abo post`, which books {c} to {a}:{c}, its account in {c}; or this, once {a} holds {c} again")
            }
            // Any other change: to the account in its commodity, declared.
            ("N12", Subject::Account(a)) => {
                let c = x.what.split_once(" through it").and_then(|(m, _)| m.rsplit(' ').next()).unwrap_or("<commodity>");
                format!("`abo account add {a}:{c}`, then {a}:{c} in place of {a}; or this, once {a} holds {c} again")
            }
            // Of `Assets:Bank in CHF`, as the refusal names it.
            ("N7", Subject::Account(a)) => match x.what.split(" has a statement on ").next().and_then(|n| n.split_once(" in ")) {
                Some((account, commodity)) => format!("`abo unrecord --account {account} --commodity {commodity}`, which takes out its latest statement"),
                None => format!("`abo unrecord --account {a} --commodity <commodity>`, which takes out its latest statement"),
            },
            // The money moved as booked: what was wrong is the other side.
            ("N9", Subject::Account(a)) => {
                let commodity = x.what.split(" on ").next().and_then(|w| w.rsplit_once(" in ")).map_or("", |(_, c)| c);
                // unrecord takes out the latest: the one that shows it, and each after it.
                let on = x.what.split(" on ").nth(1).and_then(|r| r.split(' ').next()).and_then(model::ymd);
                let after = books.zip(on).map_or(0, |(m, d)| m.statements.keys().filter(|k| k.0 == *a && k.1 == commodity && k.2 > d).count());
                let times = match (after, on) {
                    (n, Some(d)) if n > 0 => format!(" once for each statement from {d} on, {} in all", n + 1),
                    _ => String::new(),
                };
                // The other side of a payment is the debt's account, which
                // takes no plain entry (I-P3): what it paid for is corrected.
                let post = match x.what.split_once("; it paid ") {
                    Some((_, debt)) => format!("an entry of its own for what {debt} was booked to, if that was wrong, as `abo post --desc <description> '<account it belongs to> <amount>' <account it was booked to, or was moved to since>`"),
                    None => "an entry of its own for what was wrong on the other side, as `abo post --desc <description> '<account it belongs to> <amount>' <account it was booked to, or was moved to since>`".into(),
                };
                // A statement in a closed period stays (N2): unrecord never reaches it.
                let closed = books.and_then(|m| m.config.company.closed_through).zip(on).is_some_and(|(c, d)| d <= c);
                if closed {
                    post
                } else {
                    format!("{post}; or `abo unrecord --account {a} --commodity {commodity}`{times}, if the statement was wrong")
                }
            }
            // A name retired by a move: the one it was moved to, wherever
            // the command took the old one from.
            // Given where another class belongs: that is what to put right.
            ("N15", _) if r.0.iter().any(|v| v.code == "I-I1" && v.what.contains("income")) => continue,
            ("N15", Subject::Account(a)) => {
                let to = x.what.split(" was moved to ").nth(1).and_then(|r| r.split(':').next().map(|_| r.split(": ").next().unwrap_or(r))).unwrap_or("its new name");
                format!("{to} in place of {a}, wherever this takes {a} from: a posting or flag given (`--income`, `--from`, `--to`), an invoice copied by `--like`, an agreement's invoice template (amended to name {to}), or a setting")
            }
            // A VAT setting typed with a debt account, the receivable or the
            // payable: the VAT account likely meant in its place, the one
            // set now, else one declared of its kind with VAT in its name.
            ("I-C3", _) if x.what.contains("the VAT account ") => {
                let v = x.what.split("the VAT account ").nth(1).and_then(|r| r.split([',', ' ']).next()).unwrap_or_default();
                let Some(m) = books.filter(|m| !m.vat_accounts().iter().any(|a| a.as_str() == v)) else { continue };
                let debt = |a: &str| a == v || a.starts_with(&format!("{v}:")) || v.starts_with(&format!("{a}:"));
                let fits = |a: &&String| model::class(a) == model::class(v) && m.postable(a) && !debt(a);
                let set = m.vat_accounts().into_iter().find(fits).cloned();
                let Some(meant) = set.or_else(|| m.accounts.iter().filter(fits).find(|a| a.to_lowercase().contains("vat")).cloned()) else { continue };
                format!("{meant} in place of {v}")
            }
            // Short of nought by less than a unit shown: the command typed,
            // with the posting the refusal names, and its account declared
            // first where it is not.
            ("I-E1", _) if x.what.contains("a posting of its own: '") => {
                let said = x.what.split("a posting of its own: ").nth(1).unwrap_or_default();
                let postings: Vec<&str> = said.split('\'').skip(1).step_by(2).collect();
                let typed: Vec<String> = std::env::args().skip(1).chain(postings.iter().map(|p| p.to_string())).collect();
                let cmd = format!("`{}`", crate::command::shell(&typed.iter().map(String::as_str).collect::<Vec<_>>()));
                let lacking: std::collections::BTreeSet<&str> = postings.iter().filter_map(|p| p.split(' ').next()).filter(|a| books.is_some_and(|m| !m.accounts.contains(*a))).collect();
                match lacking.is_empty() {
                    true => cmd,
                    false => format!("{}, then {cmd}", lacking.iter().map(|a| format!("`abo account add {a}`")).collect::<Vec<_>>().join(", then ")),
                }
            }
            // A debt's cost as the total its other side states: the command
            // typed, with each posting in place of the one typed at a cost,
            // in turn, of those to its account.
            // An exchange posting on a debt (N16): the command typed without
            // it, and with the costs offered.
            ("I-E1" | "N16", _) if x.what.contains("written after @@: '") => {
                let said = x.what.split("written after @@: ").nth(1).unwrap_or_default();
                let mut typed: Vec<String> = std::env::args().skip(1).collect();
                if x.code == "N16" {
                    typed.retain(|t| !books.is_some_and(|m| t.split([' ', '=']).next().is_some_and(|a| model::exchange(m, a))));
                }
                let mut done = vec![false; typed.len()];
                for p in said.split('\'').skip(1).step_by(2) {
                    let account = p.split(' ').next().unwrap_or_default();
                    if let Some(i) = (0..typed.len()).find(|&i| !done[i] && typed[i].split_whitespace().next() == Some(account) && typed[i].contains('@')) {
                        typed[i] = p.to_string();
                        done[i] = true;
                    }
                }
                format!("`{}`", crate::command::shell(&typed.iter().map(String::as_str).collect::<Vec<_>>()))
            }
            // Under the same number it is that bill: no flag makes it another.
            ("N8", Subject::Field("number")) => continue,
            ("N8", _) => "--again, if it is another bill just like it".into(),
            // Paid from two accounts, say: the refusal says how to book it.
            ("I-B2", _) if x.what.contains("a bill is a debt") || x.what.contains("in one posting") => continue,
            // The payable, as the refusal names it: `bill.payable`, or the one it falls back on.
            ("I-B2", _) => {
                let payable = x.what.rsplit("such as ").next().and_then(|p| p.split([',', ';']).next()).filter(|p| p.starts_with("Liabilities")).unwrap_or("Liabilities:Payable");
                // With no payable set, a bill paid when it came is refused: not offered.
                match x.what.contains("declared first") || x.what.contains("no payable is set") {
                    true => format!("a posting crediting what is owed, '{payable}', which takes what balances the others"),
                    false => format!("a posting crediting what is owed, '{payable}', which takes what balances the others; a bill paid when it came credits the money account instead, and is booked as paid"),
                }
            }
            // To split an account in use: what names it moves under it first.
            // Said of a declaration only: a posting's own says what to post to.
            ("I-A2", _) if !x.what.contains("cannot be declared under") || x.what.contains("named after a commodity declared") => continue,
            ("I-A2", Subject::Account(a)) if x.what.contains("payment option") && !x.what.contains("entries post to it") && !x.what.contains("statement") => format!(
                "an account in use takes no accounts under it: declare the new one beside it, or move the payment option under it first (`abo payment-options edit <id> --account {a}:<name>`)"
            ),
            ("I-A2", _) => "an account in use takes no accounts under it: declare the new one beside it".into(),
            // A count or a statement the books disagree with: what it shows and
            // the books lack is booked first, a shortage say.
            // On an account debts are on, only a debt or its payment (I-P3).
            ("I-S3", Subject::Statement(a, _)) if books.is_some_and(|m| (1..=m.entries.len()).any(|i| m.debt(i).is_some_and(|d| m.base_of(&d.account) == m.base_of(a)))) => "name each posting the statement shows, by the first column of `abo reconcile`: `abo record --account <account> --commodity <commodity> --balance <balance> <ENTRY.N>`; what it shows and the books lack is booked first, as a bill, an invoice or a payment; and what it does not show is left out".into(),
            ("I-S3", _) => "name each posting the statement shows, by the first column of `abo reconcile`: `abo record --account <account> --commodity <commodity> --balance <balance> <ENTRY.N>`; what it shows and the books lack, a fee say, is booked first, `abo post --desc <description> '<expense account> <amount> <commodity>' <account>`; and what it does not show is left out".into(),
            _ => continue,
        };
        if !v.contains(&h) {
            v.push(h);
        }
    }
    // Books that break a rule take only a change that mends one: no other
    // command is offered, but a declaration that mends (`addable`), and
    // what they hold is mended first.
    if books.is_some_and(|m| !model::check(m).is_empty()) {
        let (cmd, add) = (format!("\u{60}abo "), format!("\u{60}abo {} ", "account add"));
        v.retain(|h| !h.contains(&cmd) || h.contains(&add));
    }
    // None is offered that the books would refuse.
    if let (Some(m), Ok(today)) = (books, store::today()) {
        v.retain(|h| !matches!(takes(m, h, today), Some(Err(_))));
    }
    if v.is_empty() && books.is_some_and(|m| !model::check(m).is_empty()) {
        v.push("the books hold a problem already, which abo mends first: `abo check` says how".into());
    }
    v
}
