//! `abo partner` and `abo agreement`: whom invoices go to and bills come
//! from, and the contracts with them (MODEL.md §2.9, §5.5).

use super::args::{AgreementCmd, PartnerCmd, PartnerFlags, VersionFlags};
use super::prompt::*;
use super::run::{changed, changed_as, emit, still};
use crate::model::{self, Op};
use crate::store::{self, Store};
use crate::{input, views};
use anyhow::{bail, Context as _, Result};
use std::path::Path;

pub(crate) fn partner(here: &Path, json: bool, change: Option<PartnerCmd>) -> Result<()> {
    let mut s = Store::open(here)?;
    let op = match change {
        None => return list(&s, json, false),
        Some(PartnerCmd::List { former }) => return list(&s, json, former),
        // ponytail: three questions, asked here; the web's form has the same
        // three fields. Into questions.rs should a third place ask them.
        Some(PartnerCmd::Add { id, details, employee, shareholder }) => {
            let employee = yes_no("employee", employee)?.unwrap_or(false);
            let shareholder = yes_no("shareholder", shareholder)?.unwrap_or(false);
            let (name, address, tax_id) = if details.given() || ni() {
                (details.name.clone().context("a partner's name is needed: --name")?, details.address.join("\n"), details.tax_id.clone().unwrap_or_default())
            } else {
                let name = prompt_until("Name", "", |a| if a.trim().is_empty() { Err("a partner is named".into()) } else { Ok(a.trim().to_string()) })?;
                let address = prompt_lines_over("Address", &[])?.join("\n");
                let tax_id = read("Tax number (blank for none)", "")?.unwrap_or_default();
                (name, address, tax_id)
            };
            Op::PartnerAdd { id, partner: model::Partner { lines: joined(&name, &address)?, tax_id, employee, shareholder } }
        }
        Some(PartnerCmd::Edit { id, details, employee, shareholder }) => {
            let p = s.books.partners.get(&id);
            let lines = p.map_or("", |p| p.lines.as_str());
            let (name, address) = lines.split_once('\n').unwrap_or((lines, ""));
            let employee = yes_no("employee", employee)?;
            let shareholder = yes_no("shareholder", shareholder)?;
            if details.given() || employee.is_some() || shareholder.is_some() || ni() {
                let lines = (details.name.is_some() || !details.address.is_empty()).then(|| {
                    let address = if details.address.is_empty() { address.to_string() } else { details.address.join("\n") };
                    // Of a partner there is none of, the model says so, not
                    // that a name is blank.
                    match p {
                        Some(_) => joined(details.name.as_deref().unwrap_or(name), &address),
                        None => Ok(address),
                    }
                }).transpose()?;
                Op::PartnerEdit { id, lines, tax_id: details.tax_id.clone(), employee, shareholder }
            } else {
                // Refused as the model refuses it, before any question.
                let Some(p) = p else { bail!("there is no partner {id}") };
                let name = prompt_over_until("Name", name, |a| if a.trim().is_empty() { Err("a partner is named".into()) } else { Ok(a.trim().to_string()) })?;
                let address = prompt_lines_over("Address", &address.lines().collect::<Vec<_>>())?.join("\n");
                let tax_id = read_over("Tax number (blank for none)", &p.tax_id)?.unwrap_or_default();
                Op::PartnerEdit { id, lines: Some(joined(&name, &address)?), tax_id: Some(tax_id), employee: None, shareholder: None }
            }
        }
        Some(PartnerCmd::Remove { id }) => Op::PartnerRemove { id },
    };
    changed(&mut s, &op, &[], json)
}

fn yes_no(flag: &str, e: Option<String>) -> Result<Option<bool>> {
    e.map(|e| match e.as_str() {
        "yes" => Ok(true),
        "no" => Ok(false),
        _ => bail!("--{flag} takes yes or no, not {e}"),
    })
    .transpose()
}

/// A name and an address as a partner's lines: the first the name, which no
/// line of the address takes the place of.
pub(crate) fn joined(name: &str, address: &str) -> Result<String> {
    // Here, not in the model, which drops blank lines and would take the
    // address's first line for the name: said in the model's words.
    anyhow::ensure!(!name.trim().is_empty(), "I-T1 ({}): a partner needs a name, on their first line", crate::model::rule("I-T1"));
    Ok([name, address].iter().filter(|l| !l.trim().is_empty()).copied().collect::<Vec<_>>().join("\n"))
}

impl PartnerFlags {
    fn given(&self) -> bool {
        self.name.is_some() || !self.address.is_empty() || self.tax_id.is_some()
    }
}

fn amounts(v: &[views::Amount]) -> String {
    v.iter().map(|a| a.text(" ")).collect::<Vec<_>>().join(", ")
}

fn list(s: &Store, json: bool, with_former: bool) -> Result<()> {
    still(s);
    let all: Vec<_> = views::partners(&s.books, store::today()?).into_iter().collect();
    let shown: Vec<&views::PartnerRow> = all.iter().filter(|p| with_former || !p.former || p.shareholder).collect();
    emit(json, &shown, || {
        if all.is_empty() {
            return "No partners yet; `abo partner add` adds one.".into();
        }
        let row = |p: &views::PartnerRow| {
            let mut out = format!("{}  {}", p.id, p.name);
            if !p.tax_id.is_empty() {
                out += &format!("  ({})", p.tax_id);
            }
            if let Some(u) = &p.until {
                out += &format!("  employee until {u}");
            }
            if !p.owed_by.is_empty() {
                out += &format!("\n    owes {}", amounts(&p.owed_by));
            }
            if !p.owed_to.is_empty() {
                out += &format!("\n    is owed {}", amounts(&p.owed_to));
            }
            if !p.agreements.is_empty() {
                out += &format!("\n    agreements: {}", p.agreements.join(", "));
            }
            out
        };
        // A row under each heading that is theirs: an employee who is a
        // shareholder under both.
        let others = all.iter().filter(|p| !p.employee && !p.shareholder);
        let (former, employees): (Vec<_>, Vec<_>) = all.iter().filter(|p| p.employee).partition(|p| p.former);
        let shareholders: Vec<_> = all.iter().filter(|p| p.shareholder).collect();
        let mut out: Vec<String> = others.map(row).collect();
        if !employees.is_empty() {
            out.push("Employees:".into());
            out.extend(employees.into_iter().map(row));
        }
        match (former.len(), with_former) {
            (0, _) => {}
            (_, true) => {
                out.push("Former employees (every agreement with them has ended):".into());
                out.extend(former.into_iter().map(row));
            }
            (1, false) => out.push("1 former employee; `abo partner list --former` lists them.".into()),
            (n, false) => out.push(format!("{n} former employees; `abo partner list --former` lists them.")),
        }
        if !shareholders.is_empty() {
            out.push("Shareholders:".into());
            out.extend(shareholders.into_iter().map(row));
        }
        out.join("\n")
    })
}

pub(crate) fn agreement(here: &Path, json: bool, change: Option<AgreementCmd>) -> Result<()> {
    let mut s = Store::open(here)?;
    let today = store::today()?;
    let op = match change {
        None | Some(AgreementCmd::List { .. }) => {
            still(&s);
            let with_ended = matches!(change, Some(AgreementCmd::List { ended: true }));
            let all = views::agreements(&s.books, today);
            let shown: Vec<&views::AgreementView> = all.iter().filter(|a| with_ended || !a.ended).collect();
            return emit(json, &shown, || {
                if all.is_empty() {
                    return "No agreements yet; `abo agreement add` adds one.".into();
                }
                let line = |a: &&views::AgreementView| {
                    let v: Vec<String> = a.versions.iter().filter(|v| v.documents.is_empty()).map(|v| v.n.to_string()).collect();
                    let unsigned = match v.len() {
                        0 => String::new(),
                        1 => format!(", version {}: no signed copy", v[0]),
                        _ => format!(", versions {}: no signed copy", v.join(", ")),
                    };
                    format!("{}  {}  {}{unsigned}", a.id, status(a), a.parties.join(", "))
                };
                let (ended, active): (Vec<_>, Vec<_>) = shown.iter().partition(|a| a.ended);
                let mut out: Vec<String> = active.iter().map(line).collect();
                let n = all.iter().filter(|a| a.ended).count();
                match (n, with_ended) {
                    (0, _) => {}
                    (_, true) => {
                        out.push("Ended (terminated, subsumed, or past their last day):".into());
                        out.extend(ended.iter().map(line));
                    }
                    (1, false) => out.push("1 ended agreement; `abo agreement list --ended` lists it.".into()),
                    (n, false) => out.push(format!("{n} ended agreements; `abo agreement list --ended` lists them.")),
                }
                out.join("\n")
            });
        }
        Some(AgreementCmd::Show { id }) => {
            still(&s);
            let a = views::agreement(&s.books, &id, today).ok_or_else(|| input::not_found(format!("there is no agreement {id}")))?;
            return emit(json, &a, || show(&a));
        }
        Some(AgreementCmd::Add { id, parties, version, scan, signed, replaces }) => {
            let v = version.version(&s.books, None, false)?;
            // Added, its signed copy filed, the one it replaces ended: one change.
            let filed = scan.as_ref().map(|p| scanned(p, signed.as_deref(), v.from, &id, 1, parties.first().map_or("", String::as_str))).transpose()?;
            let ended = replaces.clone().map(|old| -> Result<Op> { Ok(Op::AgreementEnd { id: old, status: model::AgreementStatus::Subsumed { by: id.clone(), on: v.from.yesterday()? } }) }).transpose()?;
            let from = v.from;
            let add = Op::AgreementAdd { id, parties, version: v };
            let mut ops: Vec<&Op> = vec![&add];
            ops.extend(filed.as_ref().map(|(op, _)| op));
            ops.extend(ended.as_ref());
            let also: Vec<_> = filed.iter().map(|(_, f)| f.clone()).collect();
            // Logged as the one command of all it makes (MODEL.md §5.4).
            let argv = crate::command::agreement(&add, filed.as_ref().map(|(op, _)| op), replaces.as_deref(), &s.books);
            changed_as(&mut s, &ops, &also, argv, json)?;
            dated(scan.is_some() && signed.is_none(), from);
            return Ok(());
        }
        Some(AgreementCmd::Amend { id, version, no_template, scan, signed }) => {
            // What is not given is the version's in force from then.
            let from = version.from.as_deref().map(|d| input::day(Some(d))).transpose()?.context("--from is needed: the day the new terms begin")?;
            let a = s.books.agreements.get(&id);
            let base = a.and_then(|a| a.versions.get(a.in_force(from).unwrap_or(a.versions.len()).checked_sub(1)?)).cloned();
            let (n, party) = a.map_or((1, String::new()), |a| (a.versions.len() + 1, a.parties.first().cloned().unwrap_or_default()));
            // Of no agreement: refused as without a scan, not for its name.
            let filed = scan.as_ref().filter(|_| a.is_some()).map(|p| scanned(p, signed.as_deref(), from, &id, n, &party)).transpose()?;
            let amend = Op::Amend { version: version.version(&s.books, base.as_ref(), no_template)?, id };
            let mut ops: Vec<&Op> = vec![&amend];
            ops.extend(filed.as_ref().map(|(op, _)| op));
            let also: Vec<_> = filed.iter().map(|(_, f)| f.clone()).collect();
            let argv = crate::command::agreement(&amend, filed.as_ref().map(|(op, _)| op), None, &s.books);
            changed_as(&mut s, &ops, &also, argv, json)?;
            dated(filed.is_some() && signed.is_none(), from);
            return Ok(());
        }
        Some(AgreementCmd::Terminate { id, until }) => Op::AgreementEnd { id, status: model::AgreementStatus::Terminated { on: input::day(until.as_deref())? } },
        Some(AgreementCmd::Subsume { id, by, until }) => Op::AgreementEnd { id, status: model::AgreementStatus::Subsumed { by, on: input::day(until.as_deref())? } },
        Some(AgreementCmd::Remove { id }) => Op::AgreementRemove { id },
    };
    changed(&mut s, &op, &[], json)
}

/// The scan at `path`, filed as version `n`'s of agreement `id`, dated
/// `signed` or else `from`, in the name of `party`: the operation and the
/// file, as `abo file --for` files it.
fn scanned(path: &std::path::Path, signed: Option<&str>, from: model::Date, id: &str, n: usize, party: &str) -> Result<(Op, (String, Vec<u8>))> {
    let bytes = std::fs::read(path).with_context(|| format!("{}", path.display()))?;
    let ext = store::sniff(&bytes).with_context(|| format!("{}", path.display()))?.0.to_string();
    let name = crate::repo::slug(party);
    if name.is_empty() {
        bail!("a party is needed, to name the signed copy after");
    }
    let date = match signed {
        Some(d) => input::day(Some(d))?,
        None => from,
    };
    let sha256 = store::sha256(&bytes);
    let of = Some(model::Of::Version(id.into(), n));
    let path = model::Document { date, name: name.clone(), ext: ext.clone(), of: of.clone() }.path(&sha256);
    Ok((Op::File { sha256, date, name, ext, of }, (path, bytes)))
}

fn status(a: &views::AgreementView) -> String {
    match (a.ended, &a.ended_on, &a.subsumed_by) {
        (true, Some(on), Some(by)) => format!("subsumed by {by}, its last day {on}"),
        (true, Some(on), None) => format!("terminated, its last day {on}"),
        (false, Some(on), Some(by)) => format!("active until {on}, then subsumed by {by}"),
        (false, Some(on), None) => format!("active until {on}, terminated"),
        (true, None, _) => "ended".into(),
        (false, None, _) => "active".into(),
    }
}

fn show(a: &views::AgreementView) -> String {
    let mut out = format!("{}: {}; parties {}", a.id, status(a), a.parties.join(", "));
    // Said once: the status says the day its ending set.
    if let Some(l) = a.last_day.as_ref().filter(|_| a.ended_on.is_none()) {
        out += &format!("; last day {l}");
    }
    for v in &a.versions {
        let today = store::today().map(|d| d.to_string()).unwrap_or_default();
        let force = match (a.in_force == Some(v.n), v.from > today, a.invoiced) {
            (true, _, true) => ", in force: an invoice dated today starts from it",
            (true, _, false) => ", in force",
            (_, true, true) => ", not yet in force: an invoice dated from its first day starts from it",
            (_, true, false) => ", not yet in force",
            _ => "",
        };
        out += &format!("\nVersion {} from {}{}{force}", v.n, v.from, v.until.as_ref().map(|u| format!(" until {u}")).unwrap_or_default());
        if !v.template.is_empty() {
            out += "\n    invoice template:";
        } else if a.invoiced {
            out += "\n    no invoice template";
        }
        for (k, x) in &v.template {
            out += &format!("\n      {k}: {}", x.replace('\n', "; "));
        }
        for d in &v.documents {
            out += &format!("\n    document: {d}");
        }
        if v.documents.is_empty() {
            out += &format!("\n    no signed copy filed: `abo file --for {}/{} --date <date> --issuer <issuer> <scan>`", a.id, v.n);
        }
    }
    if !a.invoices.is_empty() {
        out += "\nInvoices under it:";
        for i in &a.invoices {
            out += &format!("\n  {}  {}  to {}  version {}", i.date, i.what, i.partner, i.version);
        }
    }
    if !a.entries.is_empty() {
        out += "\nEntries about it:";
        for e in &a.entries {
            out += &format!("\n  {}  {}  {}", e.date, e.what, e.description);
        }
    }
    out
}

impl VersionFlags {
    /// The version these flags say, over `base`, the one in force, for an
    /// amendment: what they do not give is its.
    pub(crate) fn version(&self, b: &model::Books, base: Option<&model::Version>, no_template: bool) -> Result<model::Version> {
        let from = match &self.from {
            Some(d) => input::day(Some(d))?,
            None => bail!("--from is needed: the day it takes effect"),
        };
        let until = match self.until.as_deref() {
            Some("") => None,
            Some(d) => Some(input::day(Some(d))?),
            None => base.and_then(|v| v.until),
        };
        if no_template {
            if !self.template.is_empty() || self.template_from.is_some() {
                bail!("--no-template says the new version has none; it takes no --template or --template-from");
            }
            return Ok(model::Version { from, until, template: None });
        }
        let mut template = match &self.template_from {
            Some(e) => {
                let id = input::debt(b, e)?;
                if !matches!(b.entry(id).map(|x| &x.kind), Some(model::Kind::Invoice { .. })) {
                    bail!("--template-from {e}: an invoice fills a template");
                }
                views::fields_of(b, id).unwrap_or_default()
            }
            None => base.and_then(|v| v.template.clone()).unwrap_or_default(),
        };
        // The first of a name replaces it; each after, a line more.
        let mut given: Vec<&str> = vec![];
        for f in &self.template {
            let (k, x) = f.split_once('=').with_context(|| format!("--template {f}: write it name=value"))?;
            match given.contains(&k) {
                true => template.entry(k.to_string()).or_default().push_str(&format!("\n{x}")),
                false => drop(template.insert(k.to_string(), x.to_string())),
            }
            given.push(k);
        }
        Ok(model::Version { from, until, template: Some(template) })
    }
}

/// Said once the signed copy is filed, dated as it takes effect for want of
/// --signed: never of a change refused.
fn dated(defaulted: bool, from: model::Date) {
    if defaulted {
        eprintln!("The signed copy is dated {from}, the day it takes effect; --signed gives the day it was signed.");
    }
}
