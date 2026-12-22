//! What rests on an entry, which is reverted before it (MODEL.md §5.9).

use super::{Books, Debt, EntryId, Kind};
use std::collections::BTreeSet;

/// The later entries that stand and rest on `of`: that name it or one of
/// these, as a payment names its debt, or took of a lot one of them put in;
/// of a reversal of a reversal, those that reverse what it would make
/// reversed again; of a reversal of a bill or an invoice written elsewhere,
/// one booked or made to stand again since under its number, in its place; of a reversal of a
/// payment, the debt's reversal. What a reversal gave back is a lot's, which
/// others take of too: where too little is left of it, or of a debt, for the
/// entry to stand again, it is refused for that (I-E5, I-P2). The latest first, the
/// order they are reverted in before it.
pub fn resting_on(m: &Books, of: EntryId) -> Vec<EntryId> {
    let standing = m.standing();
    let undone = m.entry(of).and_then(|e| e.kind.reverses());
    let again = undone.and_then(|x| m.entry(x)?.kind.reverses());
    let number = |k: &Kind| match k {
        Kind::Debt(Debt::Received(r)) if !r.number.trim().is_empty() => Some(format!("{:?} {}", r.side, super::ops::bill_number_key(&r.number))),
        _ => None,
    };
    let place = undone.and_then(|x| number(&m.entry(x)?.kind));
    let paid = undone.and_then(|x| match m.entry(x)?.kind {
        Kind::Payment { of, .. } => Some(of),
        _ => None,
    });
    let mut on = BTreeSet::from([of]);
    for id in of + 1..=m.entries.len() {
        let e = &m.entries[id - 1];
        if !standing[id] || matches!(e.kind, Kind::Gone) {
            continue;
        }
        let names = match e.kind.reverses() {
            Some(x) => again == Some(x) || paid == Some(x),
            None => e.kind.names().is_some_and(|n| on.contains(&n) || again == Some(n)),
        };
        // A reversal lists the lots it gives back among those it took.
        let back: BTreeSet<_> = e.kind.reverses().and_then(|x| m.entry(x)).map(|x| x.lots.values().flat_map(|s| &s.took).map(|(l, _)| *l).collect()).unwrap_or_default();
        // Of a debt, a payment takes what is left of it, whatever stood
        // before: that is I-P2's.
        let owed = match e.kind {
            Kind::Payment { of, .. } => m.debt(of).map(|d| d.account),
            _ => None,
        };
        let held = e.lots.iter().filter(|(i, _)| owed.as_ref().is_none_or(|o| m.postings(id).get(**i).is_none_or(|p| m.base_of(&p.account) != m.base_of(o)))).flat_map(|(_, s)| &s.took);
        // In its place: a bill booked since under its number, or one made to
        // stand again since, by reverting its reversal.
        let placed = number(&e.kind).or_else(|| e.kind.reverses().and_then(|x| m.entry(x)?.kind.reverses()).and_then(|y| number(&m.entry(y)?.kind)));
        if names || place.is_some() && placed == place || held.clone().any(|(l, _)| on.contains(&l.0) && !back.contains(l)) {
            on.insert(id);
        }
    }
    on.remove(&of);
    on.into_iter().rev().collect()
}

/// Of a reversal `of`, which reverted makes its entry stand again, the later
/// entries standing that took of a lot that entry took: what it would take
/// again is theirs now (I-E5). The latest first.
pub fn took_since(m: &Books, of: EntryId, date: super::Date) -> Vec<EntryId> {
    let standing = m.standing();
    let Some(again) = m.entry(of).and_then(|e| e.kind.reverses()).and_then(|x| m.entry(x)) else { return vec![] };
    // A lot and the side it is taken from: a give-back, of the other sign,
    // leaves it there to take again.
    let wanted: BTreeSet<_> = again.lots.values().flat_map(|s| &s.took).map(|(l, t)| (*l, t.quantity.is_sign_positive())).collect();
    let mut by: Vec<EntryId> = (of + 1..=m.entries.len()).filter(|&id| standing[id] && m.entries[id - 1].lots.values().flat_map(|s| &s.took).any(|(l, t)| wanted.contains(&(*l, t.quantity.is_sign_positive())))).collect();
    by.reverse();
    // Of those, as many as are in its way, the latest first: what is taken
    // of a lot is a quantity, and an entry that left enough is not named.
    // Judged by the lots alone (I-E5), not by `apply`, which says why by this.
    let revert = |entry| super::Op::Revert { entry, date, number: None, document: None };
    let fits = |k: &Books| {
        let mut t = k.clone();
        super::apply_in_place(&mut t, &revert(of)).is_ok() && t.amiss().is_empty()
    };
    let mut k = m.clone();
    for (i, &id) in by.iter().enumerate() {
        if fits(&k) {
            return by[..i].to_vec();
        }
        if super::apply_in_place(&mut k, &revert(id)).is_err() {
            break;
        }
    }
    by
}
