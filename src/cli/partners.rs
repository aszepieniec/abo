//! `abo partner` and `abo agreement`: whom invoices go to and bills come
//! from, and the contracts with them (MODEL.md §2.9, §5.5).

use super::args::{AgreementCmd, PartnerCmd, PartnerFlags};
use super::prompt::*;
use super::run::{changed, emit, still};
use crate::command::with;
use crate::model;
use crate::store::{self, Store};
use crate::{input, views};
use anyhow::{bail, Result};
use std::path::Path;

pub(crate) fn partner(here: &Path, json: bool, change: Option<PartnerCmd>, words: Vec<String>) -> Result<()> {
    let mut s = Store::open(here)?;
    // Without a flag, its questions are asked: each answer is a word more.
    let answered = |name: String, address: Vec<String>, tax_id: String| [crate::command::lines_flags(&format!("{name}\n{}", address.join("\n"))), vec![format!("--tax-id={tax_id}")]].concat();
    let named = |a: &str| if a.trim().is_empty() { Err("a partner is named".into()) } else { Ok(a.trim().to_string()) };
    let answers = match change {
        None => return list(&s, json, false),
        Some(PartnerCmd::List { former }) => return list(&s, json, former),
        // ponytail: three questions, asked here; the web's form has the same
        // three fields. Into questions.rs should a third place ask them.
        Some(PartnerCmd::Add { details, .. }) if !details.given() && !ni() => {
            let name = prompt_until("Name", "", named)?;
            let address = prompt_lines_over("Address", &[])?;
            answered(name, address, read("Tax number (blank for none)", "")?.unwrap_or_default())
        }
        Some(PartnerCmd::Edit { id, details, employee: None, shareholder: None }) if !details.given() && !ni() => {
            // Refused as the model refuses it, before any question.
            let Some(p) = s.books.partners.get(&id) else { bail!("there is no partner {id}") };
            let (name, address) = p.lines.split_once('\n').unwrap_or((&p.lines, ""));
            let name = prompt_over_until("Name", name, named)?;
            let address = prompt_lines_over("Address", &address.lines().collect::<Vec<_>>())?;
            answered(name, address, read_over("Tax number (blank for none)", &p.tax_id)?.unwrap_or_default())
        }
        Some(_) => vec![],
    };
    changed(&mut s, with(words, answers), None, json).map(drop)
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

pub(crate) fn agreement(here: &Path, json: bool, change: Option<AgreementCmd>, words: Vec<String>) -> Result<()> {
    let mut s = Store::open(here)?;
    let today = store::today()?;
    match change {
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
        Some(change) => {
            let (scan, signed) = match &change {
                AgreementCmd::Add { scan, signed, .. } | AgreementCmd::Amend { scan, signed, .. } => (scan.as_ref(), signed.is_some()),
                _ => (None, false),
            };
            let asked = changed(&mut s, words, scan.map(|p| super::read(p)).transpose()?, json)?;
            // Dated as it takes effect for want of --signed: said once filed.
            if let Some(date) = asked.ops.iter().find_map(|o| match o { model::Op::File { date, .. } => Some(date), _ => None }).filter(|_| !signed && !store::trying()) {
                eprintln!("The signed copy is dated {date}, the day it takes effect; --signed gives the day it was signed.");
            }
            Ok(())
        }
    }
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
            out += &format!("\n    no signed copy filed; `abo file --help` says how, --for {}/{}", a.id, v.n);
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
