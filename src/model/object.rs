//! The books as one JSON object, the difference between two, and what puts a
//! difference onto an object (MODEL.md §5.4): what a line of the log holds of
//! the change it records, and all that is read of it.

use super::{Date, Agreement, Amount, Books, Comment, Config, Document, Entry, EntryId, Hash, Id, Partner, Renamed, Statement};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

/// What a member of a set has as its value: nothing.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct There {}

/// The books' fields as the object has them, each map's keys as one text. A
/// field added later has its default where a line from before it has none;
/// one this abo does not know is refused, as a newer abo's.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Object {
    config: Config,
    #[serde(default)]
    accounts: BTreeMap<String, There>,
    #[serde(default)]
    commodities: BTreeMap<String, u32>,
    /// By `USD 2026-01-31`.
    #[serde(default)]
    prices: BTreeMap<String, Amount>,
    /// Each but the gaps.
    #[serde(default)]
    entries: BTreeMap<EntryId, std::sync::Arc<Entry>>,
    /// The highest id given.
    #[serde(default)]
    ids: EntryId,
    /// By `Assets:Bank EUR 2026-01-31`.
    #[serde(default)]
    statements: BTreeMap<String, Statement>,
    #[serde(default)]
    documents: BTreeMap<Hash, Document>,
    #[serde(default)]
    partners: BTreeMap<Id, Partner>,
    #[serde(default)]
    agreements: BTreeMap<Id, Agreement>,
    #[serde(default)]
    comments: BTreeMap<usize, Comment>,
    renamed: Vec<Renamed>,
}

/// `obj(m)`: no value in it is null. Every field of `Books` is named: one
/// added to it does not compile until it is here.
pub fn obj(m: &Books) -> Value {
    // What is held is the sum of the lots the entries keep.
    let Books { config, accounts, commodities, prices, entries, statements, documents, partners, agreements, comments, renamed, holdings: _ } = m;
    let o = Object {
        config: config.clone(),
        accounts: accounts.iter().map(|a| (a.clone(), There {})).collect(),
        commodities: commodities.clone(),
        prices: prices.iter().map(|((c, d), a)| (format!("{c} {d}"), a.clone())).collect(),
        entries: entries.iter().enumerate().filter(|(_, e)| !matches!(e.kind, super::Kind::Gone)).map(|(i, e)| (i + 1, e.clone())).collect(),
        ids: entries.len(),
        statements: statements.iter().map(|((a, c, d), s)| (format!("{a} {c} {d}"), s.clone())).collect(),
        documents: documents.clone(),
        partners: partners.clone(),
        agreements: agreements.clone(),
        comments: comments.clone(),
        renamed: renamed.clone(),
    };
    let mut v = serde_json::to_value(o).expect("the books are written as JSON");
    valued(&mut v);
    v
}

/// `v` without the fields that have no value.
fn valued(v: &mut Value) {
    match v {
        Value::Object(o) => {
            o.retain(|_, x| !x.is_null());
            o.values_mut().for_each(valued);
        }
        Value::Array(a) => a.iter_mut().for_each(valued),
        _ => {}
    }
}

/// The books whose object `v` is; or why it is none of this abo's.
pub fn books(v: &Value) -> Result<Books, String> {
    let o = Object::deserialize(v).map_err(|e| e.to_string())?;
    let date = |s: &str| super::ymd(s).ok_or_else(|| format!("{s} is not a date"));
    let mut m = Books::new(o.config);
    m.accounts = o.accounts.into_keys().collect();
    m.commodities = o.commodities;
    m.prices = BTreeMap::new();
    for (k, a) in o.prices {
        let (c, d) = k.split_once(' ').ok_or_else(|| format!("{k} is no price's day"))?;
        m.prices.insert((c.into(), date(d)?), a);
    }
    if let Some(id) = o.entries.keys().find(|id| **id == 0 || **id > o.ids) {
        return Err(format!("entry {id} has an id never given"));
    }
    let mut entries = o.entries;
    m.entries = (1..=o.ids).map(|id| entries.remove(&id).unwrap_or_else(|| Entry::gone().into())).collect();
    for (k, s) in o.statements {
        // An account's name may hold a space; the two after it hold none.
        let mut w = k.rsplitn(3, ' ');
        let (Some(d), Some(c), Some(a)) = (w.next(), w.next(), w.next()) else { return Err(format!("{k} is no statement's account, commodity and day")) };
        m.statements.insert((a.into(), c.into(), date(d)?), s);
    }
    (m.documents, m.partners, m.agreements, m.comments, m.renamed) = (o.documents, o.partners, o.agreements, o.comments, o.renamed);
    m.hold();
    Ok(m)
}

/// The entries `d` put onto `v` that an abo before entries said which of
/// their postings are VAT, and which payments are credits, wrote: that said
/// of each, from the settings then, those of `v`. `credit`: whether the
/// command was a write-off's as one, of entry `id`.
pub fn filled(v: &mut Value, d: &Value, day: &str, credit: impl Fn(&str) -> bool) {
    renames(v, d, day);
    let vat: Vec<String> = ["input", "output", "account"].iter().filter_map(|k| v.pointer(&format!("/config/vat/{k}"))?.as_str().map(String::from)).collect();
    // In the order of their ids: a reversal reads what it reverses.
    let mut ids: Vec<(usize, &String)> = d.get("entries").and_then(Value::as_object).into_iter().flatten().filter(|(_, e)| !e.is_null()).filter_map(|(k, _)| Some((k.parse().ok()?, k))).collect();
    ids.sort();
    for (_, id) in ids {
        let Some(e) = v.pointer(&format!("/entries/{id}")).filter(|e| e.get("vat").is_none()) else { continue };
        let Some((kind, what)) = e.get("kind").and_then(Value::as_object).and_then(|k| k.iter().next()) else { continue };
        let is_vat = |p: &Value| {
            let (Some(a), Some(c)) = (p["account"].as_str(), p["amount"].as_str().and_then(|a| a.split_once(' '))) else { return false };
            vat.iter().any(|v| v == a || a.strip_prefix(v.as_str()).and_then(|r| r.strip_prefix(':')) == Some(c.1))
        };
        let places = match what.get("of").and_then(Value::as_u64).filter(|_| kind == "reversal") {
            Some(of) => v.pointer(&format!("/entries/{of}/vat")).cloned().unwrap_or_else(|| Value::Array(vec![])),
            None => posted_by(e).iter().enumerate().filter(|(_, p)| is_vat(p)).map(|(n, _)| Value::from(n)).collect(),
        };
        let credit = (kind == "payment").then(|| credit(id) || places.as_array().is_some_and(|p| !p.is_empty()));
        let e = &mut v["entries"][id.as_str()];
        if let Some(c) = credit {
            e["kind"]["payment"]["credit"] = c.into();
        }
        e["vat"] = places;
    }
}

/// The accounts `v` holds as an abo before a move was a rename wrote them:
/// `moved`, each old name, still declared, with where it went, its balance
/// taken there by an entry. Each is called so from the day of that entry,
/// or `day`; and the entry, both its sides one account's, moves nothing.
/// Where a name was another's too, the two stay accounts apart.
fn renames(v: &mut Value, d: &Value, day: &str) {
    let Value::Object(o) = v else { return };
    o.remove("moved");
    let mut list: Vec<Renamed> = o.get("renamed").and_then(|r| Vec::deserialize(r).ok()).unwrap_or_default();
    let commodity = |c: &str| o.get("commodities").and_then(|x| x.get(c)).is_some();
    let marks = d.get("moved").and_then(Value::as_object);
    // An account posted to by an entry of a line before, itself or in a
    // commodity.
    let new = |id: &String| d.pointer(&format!("/entries/{id}")).is_some();
    let posted = |a: &str| {
        let of = |x: &str| x == a || x.strip_prefix(a).and_then(|r| r.strip_prefix(':')).is_some_and(commodity);
        o.get("entries").and_then(Value::as_object).into_iter().flatten().filter(|(id, _)| !new(id)).any(|(_, e)| posted_by(e).iter().any(|p| p["account"].as_str().is_some_and(of)))
    };
    let now = |list: &[Renamed], a: &str| list.iter().fold(a.to_string(), |x, r| if r.from == x { r.to.clone() } else { x });
    let mut there: Vec<String> = vec![];
    let own = |a: &str| a.rsplit_once(':').filter(|(_, c)| commodity(c)).map(|(x, _)| x.to_string());
    if let Some(marks) = marks {
        let dated = d.get("entries").and_then(Value::as_object).into_iter().flatten().filter_map(|(_, e)| e.get("date")?.as_str()).max().unwrap_or(day);
        let on = super::ymd(dated).unwrap_or(Date::MIN);
        // A mark taken out: the name is in use again, by an undo, or moved
        // back to from one nothing names.
        for a in marks.iter().filter(|(a, to)| to.is_null() && !marks.values().any(|x| x.as_str() == Some(a))).map(|(a, _)| a) {
            if let Some(i) = list.iter().rposition(|r| r.from == *a) {
                list.remove(i);
            }
            there.push(a.clone());
        }
        // Those marked first; then those whose mark follows an account that
        // nothing names, and so has none.
        let marked = || marks.iter().filter_map(|(a, to)| Some((a, to.as_str()?)));
        for (first, (a, to)) in marked().map(|m| (true, m)).chain(marked().map(|m| (false, m))) {
            let from = now(&list, a);
            // An account in a commodity goes with the one it is of.
            if from == to || first && from != *a || own(a).is_some_and(|x| now(&list, &x) != x) {
                continue;
            }
            let back = now(&list, to) == from;
            if !back && (posted(to) || list.iter().any(|r| r.from == to)) {
                // The name was another account's: that one keeps it.
                there.extend(list.iter().filter(|r| r.from == to).map(|r| r.from.clone()));
                list.retain(|r| r.from != to);
                continue;
            }
            list.push(Renamed { on, from, to: to.into() });
            there.push(to.into());
        }
    }
    // An account declared at a name one had before, or under it: they are
    // two, and the one before keeps its own.
    for a in d.get("accounts").and_then(Value::as_object).into_iter().flatten().filter(|(_, x)| !x.is_null()).map(|(a, _)| a) {
        let was = |r: &Renamed| now(&list, &r.from) != r.from && (r.from == *a || a.strip_prefix(r.from.as_str()).is_some_and(|x| x.starts_with(':')) && own(a).as_ref() != Some(&r.from));
        if let Some(f) = list.iter().find(|r| was(r)).map(|r| r.from.clone()) {
            list.retain(|r| r.from != f);
            there.push(f);
        }
    }
    // A name an account has no more is not declared: the one it has is, and
    // its accounts in commodities, by that.
    let gone: BTreeSet<String> = list.iter().map(|r| r.from.clone()).filter(|a| now(&list, a) != *a).collect();
    if gone.is_empty() && there.is_empty() {
        o.insert("renamed".into(), serde_json::to_value(list).unwrap_or_default());
        return;
    }
    let kids: Vec<String> = o.get("accounts").and_then(Value::as_object).into_iter().flatten().map(|(a, _)| a.clone()).filter(|a| own(a).is_some_and(|x| gone.contains(&x))).collect();
    // With a name in use again, its accounts in commodities that entries name.
    let held: BTreeSet<String> = o.get("entries").and_then(Value::as_object).into_iter().flatten().flat_map(|(_, e)| posted_by(e)).filter_map(|p| p["account"].as_str()).filter(|a| own(a).is_some_and(|x| there.contains(&x))).map(String::from).collect();
    there.extend(held.into_iter().filter(|a| own(a).is_some_and(|x| !gone.contains(&x))));
    if let Some(Value::Object(accounts)) = o.get_mut("accounts") {
        for a in gone.iter().chain(&kids) {
            accounts.remove(a);
        }
        for a in there.into_iter().filter(|a| !gone.contains(a)) {
            accounts.entry(a).or_insert_with(|| Value::Object(Map::new()));
        }
        for k in kids {
            let (x, c) = k.rsplit_once(':').unwrap_or_default();
            accounts.entry(format!("{}:{c}", now(&list, x))).or_insert_with(|| Value::Object(Map::new()));
        }
    }
    o.insert("renamed".into(), serde_json::to_value(list).unwrap_or_default());
}

/// The postings of `e`, an entry as the log holds it.
fn posted_by(e: &Value) -> &[Value] {
    let what = e.get("kind").and_then(Value::as_object).and_then(|k| k.values().next());
    let ps = what.and_then(|w| ["/postings", "/received/postings", "/issued/made/postings", "/0"].iter().find_map(|p| w.pointer(p)?.as_array()));
    ps.map_or(&[], |v| &v[..])
}

/// `diff(a, b)`, of two objects: the names `a` has and `b` has not, null;
/// those `b` has otherwise, as `b` has them, or, of two objects, their
/// difference.
pub fn diff(a: &Value, b: &Value) -> Value {
    let none = Map::new();
    let (a, b) = (a.as_object().unwrap_or(&none), b.as_object().unwrap_or(&none));
    let mut d: Map<String, Value> = a.keys().filter(|k| !b.contains_key(*k)).map(|k| (k.clone(), Value::Null)).collect();
    for (k, now) in b {
        match a.get(k) {
            Some(was) if was == now => {}
            Some(was) if was.is_object() && now.is_object() => drop(d.insert(k.clone(), diff(was, now))),
            _ => drop(d.insert(k.clone(), now.clone())),
        }
    }
    Value::Object(d)
}

/// `patch(a, d)`: `d` put onto `a`, as RFC 7396 defines a JSON merge patch.
pub fn patch(a: &mut Value, d: &Value) {
    let Value::Object(d) = d else { return *a = d.clone() };
    if !a.is_object() {
        *a = Value::Object(Map::new());
    }
    let Value::Object(a) = a else { return };
    for (k, v) in d {
        match v {
            Value::Null => drop(a.remove(k)),
            v => patch(a.entry(k.clone()).or_insert(Value::Null), v),
        }
    }
}
