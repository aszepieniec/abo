//! `abo balance` and `abo register`: what hledger says of the files abo writes,
//! to whatever query and options it takes.

use crate::store::Store;
use crate::figures::Valued;
use crate::statement::{decimal, hledger_json, Bag};
use anyhow::{bail, Context as _, Result};
use std::collections::BTreeMap;

/// The options `abo balance` and `abo register` pass on: those that choose what is
/// reported and how it looks. Anything else — another file, a file of
/// arguments, a config, a file written — is refused, as is any not listed:
/// a list of what is safe holds where a list of what is not did not.
const PASSED: [&str; 47] = [
    "-b", "--begin", "-e", "--end", "-p", "--period", "-D", "--daily", "-W", "--weekly", "-M", "--monthly",
    "-Q", "--quarterly", "-Y", "--yearly", "--depth", "-V", "--market", "-B", "--cost", "-X", "--exchange",
    "--value", "-O", "--output-format", "-E", "--empty", "-R", "--real", "-U", "--unmarked", "-P", "--pending",
    "-C", "--cleared", "-H", "--historical", "-A", "--average", "-T", "--row-total", "-N", "--no-total",
    "--flat", "--tree", "--layout",
];

pub fn run(s: &Store, cmd: &str, args: &[String], json: bool) -> Result<String> {
    // A query is a word; an option is passed on if it is listed.
    for a in args {
        let option = a.starts_with('-') && a.parse::<f64>().is_err();
        let name = a.split('=').next().unwrap_or_default();
        if a.starts_with('@') || option && !PASSED.contains(&name) {
            bail!("{a} is not an option abo {cmd} takes: it takes those that choose what is reported, which `abo {cmd} --help` lists, and reads these books alone");
        }
    }
    // An option that takes a value, given none: said, not read as the next.
    let valued = ["-b", "--begin", "-e", "--end", "-p", "--period", "--depth", "-X", "--exchange", "--value", "-O", "--output-format", "--layout"];
    for (i, a) in args.iter().enumerate() {
        let next = args.get(i + 1).map(String::as_str);
        if valued.contains(&a.as_str()) && next.is_none_or(|n| n.starts_with('-') && n.parse::<f64>().is_err()) {
            bail!("{a} needs a value after it, such as {}", match a.as_str() {
                "-p" | "--period" => "2026, 2026q1, 2026-08, last month or ytd",
                "-b" | "--begin" | "-e" | "--end" => "2026-01-01",
                "--depth" => "2",
                "-X" | "--exchange" => "EUR",
                "--value" => "end",
                "-O" | "--output-format" => "csv",
                _ => "bare",
            });
        }
    }
    let mut a: Vec<&str> = vec![cmd];
    if json {
        a.extend(["-O", "json"]);
    }
    // A period as pl and vat take it, `ytd` and a range with its end in it,
    // in whatever form it is given (statement::hledger_period).
    let mut args: Vec<String> = args.to_vec();
    for i in 0..args.len() {
        let after_flag = i > 0 && matches!(args[i - 1].as_str(), "-p" | "--period");
        if after_flag {
            args[i] = crate::statement::hledger_period(&args[i])?;
        } else if let Some(p) = args[i].strip_prefix("--period=").or_else(|| args[i].strip_prefix("-p")).filter(|p| !p.is_empty()) {
            args[i] = format!("--period={}", crate::statement::hledger_period(p)?);
        }
    }
    // A period or a date, refused as pl and vat refuse it: hledger takes a
    // month that is not there, 2026-13, for some other period.
    for (i, x) in args.iter().enumerate() {
        let after = |f: &[&str]| i > 0 && f.contains(&args[i - 1].as_str());
        let value = if after(&["-p", "--period", "-b", "--begin", "-e", "--end"]) {
            Some(x.as_str())
        } else {
            ["--period=", "--begin=", "--end=", "-p", "-b", "-e", "date:"].iter().find_map(|f| x.strip_prefix(f)).filter(|v| !v.is_empty())
        };
        if let Some(v) = value {
            crate::statement::checked_period(v)?;
        }
    }
    let args = with_names(&s.books, args)?;
    let args = &args[..];
    // Each account in its own commodity, unless told how to value it; a
    // balance laid out as one column, with what each not in the company's
    // currency comes to in it beside it, as the balance sheet shows it.
    let told = ["-B", "--cost", "-V", "--market", "-X", "--exchange", "--value", "-O", "--output-format", "--layout", "-D", "--daily", "-W", "--weekly", "-M", "--monthly", "-Q", "--quarterly", "-Y", "--yearly", "-A", "--average", "-T", "--row-total", "--tree"];
    if cmd == "balance" && !json && !args.iter().any(|x| told.contains(&x.split('=').next().unwrap_or_default())) {
        return two_figures(s, args);
    }
    a.extend(args.iter().map(String::as_str));
    s.hledger(&a)
}

/// `args`, where a pattern of accounts matches a name one had before, with
/// that account by its name now: hledger knows it by that alone.
fn with_names(b: &crate::model::Books, args: Vec<String>) -> Result<Vec<String>> {
    let former = b.former();
    let mut out: Vec<String> = vec![];
    for a in args {
        let (not, term) = a.strip_prefix("not:").map_or(("", a.as_str()), |t| ("not:", t));
        let pattern = term.strip_prefix("acct:").unwrap_or(term);
        // A flag, a term of something else than an account, or a flag's value.
        let of_account = !term.starts_with('-') && (pattern != term || !["date:", "desc:", "amt:", "cur:", "code:", "depth:", "note:", "payee:", "real:", "status:", "tag:", "type:", "expr:", "any:", "all:", "date2:"].iter().any(|k| term.starts_with(k)));
        let value = out.last().is_some_and(|f| takes_value(f));
        let named = regex::RegexBuilder::new(pattern).case_insensitive(true).build().ok().filter(|_| of_account && !value && !pattern.is_empty());
        let now: std::collections::BTreeSet<&String> = named.iter().flat_map(|r| former.iter().filter(|(was, _)| r.is_match(was)).map(|(_, now)| now)).collect();
        let more: Vec<String> = now.into_iter().map(|n| format!("{not}acct:^{}(:|$)", regex::escape(n))).collect();
        out.push(a.clone());
        out.extend(more);
    }
    Ok(out)
}

/// Whether `flag` is one of hledger's whose value is the word after it.
fn takes_value(flag: &str) -> bool {
    flag.starts_with('-') && !flag.contains('=') && !["-E", "--empty", "-H", "--historical", "-R", "--real", "-U", "--unmarked", "-P", "--pending", "-C", "--cleared", "-N", "--no-total", "--flat"].contains(&flag)
}

/// `hledger balance` with `flags`, as account -> bag.
fn balances(s: &Store, flags: &[&str]) -> Result<BTreeMap<String, Bag>> {
    let out = s.hledger(&[&["balance", "--flat", "-O", "json"], flags].concat())?;
    let v = hledger_json(out.as_bytes()).context("reading hledger balance")?;
    let mut all = BTreeMap::new();
    for row in v.get(0).and_then(|v| v.as_array()).context("no rows in balance report")? {
        let bag: &mut Bag = all.entry(row[0].as_str().unwrap_or_default().to_string()).or_default();
        for a in row[3].as_array().into_iter().flatten() {
            *bag.entry(a["acommodity"].as_str().unwrap_or_default().to_string()).or_default() += decimal(&a["aquantity"])?;
        }
    }
    Ok(all)
}

/// The accounts' lines as hledger has them, asked with `flags`: what
/// `figures::valued` gives of days, hledger gives of any query.
pub(crate) fn valued(s: &Store, flags: &[&str]) -> Result<Vec<Valued>> {
    let home = &s.books.config.company.currency;
    // An amount may come to nought and its worth not, `-E`.
    let with = |more: &[&str]| balances(s, &[flags, &["-E"], more].concat());
    let (mut own, mut worth, mut at_price) = (with(&[])?, with(&["-B"])?, with(&["-X", home])?);
    for a in worth.keys() {
        own.entry(a.clone()).or_default();
    }
    let nought = |b: &Bag| b.values().all(|q| q.is_zero());
    let line = |(account, own): (String, Bag)| {
        let value = crate::figures::value(home, &account, worth.remove(&account).unwrap_or_default(), at_price.remove(&account));
        Valued { account, own, value }
    };
    Ok(own.into_iter().map(line).filter(|l| !nought(&l.own) || !nought(&l.value)).collect())
}

/// A balance: each account in its own commodity, and in the company's
/// where that is another, at the latest price or at cost (`valued`); of the whole books, what that comes to over what it was worth as
/// booked as one line; the total in the company's.
fn two_figures(s: &Store, args: &[String]) -> Result<String> {
    use crate::statement::{amounts, money, NOT_REALISED};
    let home = &s.books.config.company.currency;
    let mut query = vec![];
    let mut flags: Vec<&str> = vec![];
    for (i, x) in args.iter().enumerate() {
        let value_of_flag = i > 0 && takes_value(&args[i - 1]);
        if x.starts_with('-') || value_of_flag {
            flags.push(x);
        } else {
            query.push(x.as_str());
        }
    }
    let no_total = flags.iter().any(|f| *f == "-N" || *f == "--no-total");
    // --depth N, --depth=N or -N: each account valued as itself, then summed
    // up to N parts, so that a parent is what its accounts are.
    let mut depth = None;
    let mut i = 0;
    while i < flags.len() {
        let f = flags[i];
        let n = match f.strip_prefix("--depth") {
            Some("") => flags.get(i + 1).and_then(|n| n.parse().ok()).map(|n| (n, 2)),
            Some(n) => n.strip_prefix('=').and_then(|n| n.parse().ok()).map(|n| (n, 1)),
            None => f.strip_prefix('-').filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).and_then(|n| n.parse().ok()).map(|n| (n, 1)),
        };
        match n {
            Some((n, taken)) => {
                depth = Some(n);
                flags.drain(i..i + taken);
            }
            None => i += 1,
        }
    }
    let whole = query.is_empty();
    let cut = |a: &str| depth.map_or(a.to_string(), |n: usize| a.split(':').take(n.max(1)).collect::<Vec<_>>().join(":"));
    let mut accounts: Vec<(String, Bag, Bag)> = vec![];
    // Each term an argument of its own, as hledger takes a query.
    flags.extend(query);
    for Valued { account, own, value: valued } in valued(s, &flags)? {
        let name = cut(&account);
        if accounts.last().is_none_or(|(n, ..)| *n != name) {
            accounts.push((name.clone(), Bag::new(), Bag::new()));
        }
        let (_, o, v) = accounts.last_mut().unwrap();
        own.iter().for_each(|(c, q)| *o.entry(c.clone()).or_default() += q);
        valued.iter().for_each(|(c, q)| *v.entry(c.clone()).or_default() += q);
    }
    let mut rows: Vec<(String, String, String)> = vec![];
    let mut total = Bag::new();
    for (account, own, valued) in &accounts {
        valued.iter().for_each(|(c, q)| *total.entry(c.clone()).or_default() += q);
        let own: Bag = own.iter().filter(|(_, q)| !q.is_zero()).map(|(c, q)| (c.clone(), *q)).collect();
        let foreign = own.iter().any(|(c, _)| c != home) && valued != &own;
        rows.push((money(&amounts(&s.books, &own)), if foreign { format!("({})", money(&amounts(&s.books, valued))) } else { String::new() }, account.clone()));
    }
    // Every entry's worths sum to nought, so what the whole books come to is
    // what is not realised.
    if whole {
        let line: Bag = total.iter().map(|(c, q)| (c.clone(), -q)).collect();
        total.clear();
        if line.iter().any(|(c, q)| !crate::model::round(*q, s.books.places(c)).is_zero()) {
            rows.push((money(&amounts(&s.books, &line)), String::new(), NOT_REALISED.into()));
        }
    }
    // A commodity come to nought, `0.00000000 BTC`, is not said beside the
    // rest; summed exact, the total is rounded once, where it is shown.
    let total: Bag = total.into_iter().filter(|(c, q)| !crate::model::round(*q, s.books.places(c)).is_zero()).collect();
    let width = |f: fn(&(String, String, String)) -> usize| rows.iter().map(f).max().unwrap_or(0);
    let (w1, w2) = (width(|r| r.0.chars().count()).max(20), width(|r| r.1.chars().count()));
    let mut out = String::new();
    for (a, b, account) in &rows {
        out += &match w2 {
            0 => format!("{a:>w1$}  {account}\n"),
            _ => format!("{a:>w1$}  {b:>w2$}  {account}\n"),
        };
    }
    if !no_total {
        out += &format!("{}\n{:>w1$}\n", "-".repeat(w1 + if w2 > 0 { w2 + 2 } else { 0 }), money(&amounts(&s.books, &total)));
    }
    Ok(out)
}

#[test]
fn the_help_of_bal_and_reg_lists_what_is_passed() {
    let words: Vec<&str> = crate::cli::PASSED_HELP.split([' ', '.', ',']).collect();
    for p in PASSED {
        assert!(words.contains(&p), "{p} is passed on, and the help does not say so");
    }
}
