//! The books as one JSON object, the difference between two, and what puts a
//! difference onto an object (RESULTS.md, 1): what a line of the log holds of
//! the change it records, and all that is read of it.

use super::{Accounts, Agreement, Amount, Books, Comment, Config, Document, Entry, EntryId, Hash, Id, Partner, Statement};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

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
    #[serde(default)]
    moved: Accounts,
}

/// `obj(m)`: no value in it is null. Every field of `Books` is named: one
/// added to it does not compile until it is here.
pub fn obj(m: &Books) -> Value {
    // What is held is the sum of the lots the entries keep.
    let Books { config, accounts, commodities, prices, entries, statements, documents, partners, agreements, comments, moved, holdings: _ } = m;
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
        moved: moved.clone(),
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
    (m.documents, m.partners, m.agreements, m.comments, m.moved) = (o.documents, o.partners, o.agreements, o.comments, o.moved);
    m.hold();
    Ok(m)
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
