//! What a change replaces (MODEL.md §5.6), which tells whether it still
//! applies to books other than those it was given on. `making` makes it.

use super::{apply, Agreement, Amount, Books, Comment, Date, Document, Entry, Op, Statement};
use rust_decimal::Decimal;
use std::collections::BTreeMap;

/// What an operation takes out or gives another value: each part of the
/// books by its name, with the value it had.
pub type Replaced = BTreeMap<String, Value>;

/// The value of a part, compared as what it is: -3 and -3.00 are one number.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// It is there, and that is all there is of it.
    There,
    Text(String),
    Number(Decimal),
    Price(Amount),
    Entry(std::sync::Arc<Entry>),
    Statement(Statement),
    Document(Document),
    Agreement(Agreement),
    Comment(Comment),
    /// A file outside the state, by git's name for its bytes; none: no file.
    File(Option<String>),
}

impl Value {
    /// As a person reads it, where a few words say it.
    pub fn said(&self) -> Option<String> {
        match self {
            Value::There => Some("there".into()),
            Value::File(None) => Some("not there".into()),
            Value::Number(n) => Some(n.normalize().to_string()),
            Value::Price(a) => Some(format!("{} {}", a.quantity, a.commodity)),
            Value::Text(t) if t.is_empty() => Some("blank".into()),
            Value::Text(t) if t.chars().count() < 80 && !t.contains('\n') => Some(t.clone()),
            Value::Statement(s) => Some(format!("balance {}", s.balance)),
            Value::Entry(e) => Some(format!("{} {}", e.date, e.description)),
            _ => None,
        }
    }
}

/// `op` without the fields it gives the value it has in `m`: a page sends
/// each field it shows, and changes those that were typed over. One that
/// changes none is left as it is, and changes nothing.
pub fn lean(mut op: Op, m: &Books, today: Date) -> Op {
    // Given alone, it gives the books back: it is the value they have.
    let held = |alone: Op| apply(m, &alone, today).is_ok_and(|n| n == *m);
    macro_rules! lean {
        ($from:expr, $alone:expr; $($field:ident)*) => {{
            let was = $from.clone();
            $( if was.$field.is_some() && held($alone(Fields { $field: was.$field.clone(), ..Default::default() })) { $from.$field = None; } )*
        }};
    }
    match op.clone() {
        Op::Company { name, address, country, tax_id } => {
            #[derive(Clone, Default)]
            struct Fields {
                name: Option<String>,
                address: Option<String>,
                country: Option<String>,
                tax_id: Option<String>,
            }
            let of = |f: Fields| Op::Company { name: f.name, address: f.address, country: f.country, tax_id: f.tax_id };
            let mut f = Fields { name, address, country, tax_id };
            lean!(f, of; name address country tax_id);
            if f.name.is_some() || f.address.is_some() || f.country.is_some() || f.tax_id.is_some() {
                op = of(f);
            }
        }
        Op::PartnerEdit { id, name, address, tax_id, employee, shareholder } => {
            #[derive(Clone, Default)]
            struct Fields {
                name: Option<String>,
                address: Option<String>,
                tax_id: Option<String>,
                employee: Option<bool>,
                shareholder: Option<bool>,
            }
            let of = |f: Fields| Op::PartnerEdit { id: id.clone(), name: f.name, address: f.address, tax_id: f.tax_id, employee: f.employee, shareholder: f.shareholder };
            let mut f = Fields { name, address, tax_id, employee, shareholder };
            lean!(f, of; name address tax_id employee shareholder);
            if f.name.is_some() || f.address.is_some() || f.tax_id.is_some() || f.employee.is_some() || f.shareholder.is_some() {
                op = of(f);
            }
        }
        Op::OptionEdit { id, new_id, change } => {
            use super::OptionChange as Fields;
            let of = |change: Fields| Op::OptionEdit { id: id.clone(), new_id: None, change };
            let mut f = change;
            lean!(f, of; kind label holder iban bic bank network address details account);
            if new_id.is_some() || f != Fields::default() {
                op = Op::OptionEdit { id: id.clone(), new_id, change: f };
            }
        }
        _ => {}
    }
    op
}

/// `R(op, m)`: the parts of `m` that are not in `n`, or have another value
/// there, each with its value in `m`. What `n` adds is none of them.
pub fn replaced(m: &Books, n: &Books) -> Replaced {
    let (was, is) = (parts(m), parts(n));
    was.into_iter().filter(|(k, v)| is.get(k) != Some(v)).collect()
}

/// The parts of the books, by name, each with its value. Every field of
/// `Books` is named: one added to it does not compile until it is here.
pub fn parts(m: &Books) -> Replaced {
    let Books { config, accounts, commodities, prices, entries, statements, documents, partners, agreements, comments, renamed, holdings: _ } = m;
    let mut p = BTreeMap::new();
    let mut put = |k: String, v: Value| {
        p.insert(k, v);
    };
    let text = |s: &str| Value::Text(s.to_string());
    let json = serde_json::to_value(config).unwrap_or_default();
    let mut left = vec![("config".to_string(), &json)];
    while let Some((k, v)) = left.pop() {
        match v {
            serde_json::Value::Object(o) => left.extend(o.iter().map(|(f, v)| (format!("{k}.{f}"), v))),
            serde_json::Value::String(s) => match s.parse().ok().filter(|_| k.contains("vat")) {
                Some(rate) => put(k, Value::Number(rate)),
                None => put(k, text(s)),
            },
            _ => put(k, Value::Text(v.to_string())),
        }
    }
    entries.iter().enumerate().for_each(|(i, e)| put(format!("entry {}", i + 1), Value::Entry(e.clone())));
    accounts.iter().for_each(|a| put(format!("account {a}"), Value::There));
    commodities.iter().for_each(|(c, n)| put(format!("commodity {c}"), Value::Text(format!("{n} places"))));
    prices.iter().for_each(|((c, d), a)| put(format!("price {c} {d}"), Value::Price(a.clone())));
    statements.iter().for_each(|((a, c, d), s)| put(format!("statement {a} {c} {d}"), Value::Statement(s.clone())));
    documents.iter().for_each(|(h, d)| put(format!("document {h}"), Value::Document(d.clone())));
    for (id, super::Partner { lines, tax_id, employee, shareholder }) in partners {
        put(format!("partner {id} lines"), text(lines));
        put(format!("partner {id} tax_id"), text(tax_id));
        put(format!("partner {id} employee"), Value::Text(employee.to_string()));
        put(format!("partner {id} shareholder"), Value::Text(shareholder.to_string()));
    }
    agreements.iter().for_each(|(id, a)| put(format!("agreement {id}"), Value::Agreement(a.clone())));
    comments.iter().for_each(|(id, c)| put(format!("comment {id}"), Value::Comment(c.clone())));
    renamed.iter().enumerate().for_each(|(i, r)| put(format!("renamed {i}"), Value::Text(format!("{} {} {}", r.on, r.from, r.to))));
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Round 28, 12: the balance of a statement recorded again as -3.00, where
    /// it was -3, was another, as their debug text is.
    #[test]
    fn a_part_is_compared_by_its_value() {
        let price = |q: &str| Value::Price(Amount { quantity: q.parse().unwrap(), commodity: "EUR".into() });
        assert_eq!(price("-3"), price("-3.00"));
        assert_ne!(price("-3"), price("-3.01"));
        let of = |b: &str| Value::Statement(Statement { balance: b.parse().unwrap(), clears: Default::default() });
        assert_eq!(of("-3"), of("-3.00"));
    }
}
