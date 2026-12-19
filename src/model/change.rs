//! What a change replaces (MODEL.md §5.6), which tells whether it still
//! applies to books other than those it was given on. `making` makes it.

use super::{apply, Books, Date, Op};
use std::collections::BTreeMap;

/// What an operation takes out or gives another value: each part of the
/// books by its name, with the value it had.
pub type Replaced = BTreeMap<String, String>;

/// `ops` without the fields they give the value it has in `m`: a page sends
/// each field it shows, and changes those that were typed over. One that
/// changes none is left as it is, and changes nothing. Of several made as
/// one, the later are given on books not there yet: they are left too.
pub fn lean(mut ops: Vec<Op>, m: &Books, today: Date) -> Vec<Op> {
    let [op] = &mut ops[..] else { return ops };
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
                *op = of(f);
            }
        }
        Op::PartnerEdit { id, lines, tax_id, employee, shareholder } => {
            #[derive(Clone, Default)]
            struct Fields {
                lines: Option<String>,
                tax_id: Option<String>,
                employee: Option<bool>,
                shareholder: Option<bool>,
            }
            let of = |f: Fields| Op::PartnerEdit { id: id.clone(), lines: f.lines, tax_id: f.tax_id, employee: f.employee, shareholder: f.shareholder };
            let mut f = Fields { lines, tax_id, employee, shareholder };
            lean!(f, of; lines tax_id employee shareholder);
            if f.lines.is_some() || f.tax_id.is_some() || f.employee.is_some() || f.shareholder.is_some() {
                *op = of(f);
            }
        }
        Op::OptionEdit { id, new_id, change } => {
            use super::OptionChange as Fields;
            let of = |change: Fields| Op::OptionEdit { id: id.clone(), new_id: None, change };
            let mut f = change;
            lean!(f, of; kind label holder iban bic bank network address details account);
            if new_id.is_some() || f != Fields::default() {
                *op = Op::OptionEdit { id: id.clone(), new_id, change: f };
            }
        }
        _ => {}
    }
    ops
}

/// `R(op, m)`: the parts of `m` that are not in `n`, or have another value
/// there, each with its value in `m`. What `n` adds is none of them.
pub fn replaced(m: &Books, n: &Books) -> Replaced {
    let mut out = Replaced::new();
    for (i, e) in m.entries.iter().enumerate() {
        // Shared between a state and the next, unless replaced.
        if !n.entries.get(i).is_some_and(|x| std::sync::Arc::ptr_eq(x, e) || x == e) {
            out.insert(format!("entry {}", i + 1), format!("{e:?}"));
        }
    }
    let (was, is) = (parts(m), parts(n));
    out.extend(was.into_iter().filter(|(k, v)| is.get(k) != Some(v)));
    out
}

/// The parts of the books but their entries, by name. Every field of `Books`
/// is named: one added to it does not compile until it is here.
fn parts(m: &Books) -> BTreeMap<String, String> {
    let Books { config, accounts, commodities, prices, entries: _, statements, documents, partners, agreements, comments, moved, holdings: _ } = m;
    let mut p = BTreeMap::new();
    let mut put = |k: String, v: String| {
        p.insert(k, v);
    };
    let json = serde_json::to_value(config).unwrap_or_default();
    let mut left = vec![("config".to_string(), &json)];
    while let Some((k, v)) = left.pop() {
        match v {
            serde_json::Value::Object(o) => left.extend(o.iter().map(|(f, v)| (format!("{k}.{f}"), v))),
            _ => put(k, v.to_string()),
        }
    }
    accounts.iter().for_each(|a| put(format!("account {a}"), String::new()));
    commodities.iter().for_each(|(c, n)| put(format!("commodity {c}"), n.to_string()));
    prices.iter().for_each(|((c, d), a)| put(format!("price {c} {d}"), format!("{a:?}")));
    statements.iter().for_each(|((a, c, d), s)| put(format!("statement {a} {c} {d}"), format!("{s:?}")));
    documents.iter().for_each(|(h, d)| put(format!("document {h}"), format!("{d:?}")));
    for (id, super::Partner { lines, tax_id, employee, shareholder }) in partners {
        put(format!("partner {id} lines"), lines.clone());
        put(format!("partner {id} tax_id"), tax_id.clone());
        put(format!("partner {id} employee"), employee.to_string());
        put(format!("partner {id} shareholder"), shareholder.to_string());
    }
    agreements.iter().for_each(|(id, a)| put(format!("agreement {id}"), format!("{a:?}")));
    comments.iter().for_each(|(id, c)| put(format!("comment {id}"), format!("{c:?}")));
    moved.iter().for_each(|(a, b)| put(format!("moved {a}"), b.clone()));
    p
}
