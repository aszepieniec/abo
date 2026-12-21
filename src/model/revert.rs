//! What taking an entry back takes back with it (MODEL.md §5.9): later
//! entries that pay it, that used what it put into an account, or that stand
//! in its place.

use super::{apply, Books, Date, EntryId, Kind, Op, Violation};
use std::collections::BTreeSet;

/// The entries reverted for `of` to be, the last first and `of` last, and the
/// day they are reverted on: `date`, or the latest of theirs. Those only
/// without which it is refused; or why it is, whatever is reverted with it, or
/// for its day alone.
pub fn reverting(m: &Books, of: EntryId, date: Date, today: Date) -> Result<(Vec<EntryId>, Date), Vec<Violation>> {
    let day = |ids: &BTreeSet<EntryId>| ids.iter().filter(|&&id| id != of).filter_map(|&id| Some(m.entry(id)?.date)).fold(date, Date::max);
    let tried_on = |ids: &BTreeSet<EntryId>, on: Date| {
        ids.iter().rev().try_fold(m.clone(), |n, &entry| apply(&n, &Op::Revert { entry, date: on, number: None, document: None }, today))
    };
    let tried = |ids: &BTreeSet<EntryId>| tried_on(ids, day(ids));
    let mut with = BTreeSet::from([of]);
    let Err(why) = tried(&with) else { return Ok((vec![of], date)) };
    let standing = m.standing();
    if !standing.get(of).is_some_and(|&s| s) || m.entry(of).is_none_or(|e| fixed(&e.kind)) {
        return Err(why);
    }
    // One reversed since comes to nought with its reversal: neither is taken
    // back, which would make the one stand again.
    let undone = |k: &Kind| k.reverses().is_some_and(|x| x > of);
    let later: Vec<EntryId> = (of + 1..=m.entries.len()).filter(|&id| standing[id] && !fixed(&m.entries[id - 1].kind) && !undone(&m.entries[id - 1].kind)).collect();
    // Those that name one of them, or took of what one put in.
    for &id in &later {
        let e = &m.entries[id - 1];
        if e.kind.names().is_some_and(|n| with.contains(&n) && e.kind.reverses().is_none()) || e.lots.values().flat_map(|s| &s.took).any(|(l, _)| with.contains(&l.0)) {
            with.insert(id);
        }
    }
    let rests = with.clone();
    // Else as many of the latest that move an account of theirs, or are on a
    // debt of theirs, as it takes: twice as many each time.
    let accounts: BTreeSet<_> = with.iter().flat_map(|&id| m.postings(id)).map(|p| p.account).collect();
    let near: Vec<EntryId> = later.into_iter().rev().filter(|id| !with.contains(id) && m.postings(*id).iter().any(|p| accounts.contains(&p.account))).collect();
    let mut n = 0;
    while tried(&with).is_err() {
        if n == near.len() {
            return Err(why);
        }
        let more = near.len().min((2 * n).max(1));
        with.extend(&near[n..more]);
        n = more;
    }
    // None that need not be: in halves, down to one at a time.
    // ponytail: each try books all of them again; narrow by account first if
    // books of many thousand entries make this slow.
    let mut size = with.len() / 2;
    while size > 0 {
        for some in with.iter().copied().filter(|&id| id != of).collect::<Vec<_>>().chunks(size) {
            let less: BTreeSet<EntryId> = with.iter().copied().filter(|id| !some.contains(id)).collect();
            if tried(&less).is_ok() {
                with = less;
            }
        }
        size /= 2;
    }
    let on = day(&with);
    // Taken without them on their day: it is the day that is refused, closed
    // say, and nothing else need go back.
    if with != rests && on > day(&rests) && tried_on(&rests, on).is_ok() {
        return Err(tried(&rests).err().unwrap_or(why));
    }
    Ok((with.into_iter().rev().collect(), on))
}

/// An invoice abo issued, or a credit note: the customer has the paper, so
/// it is not reverted (I-R1).
fn fixed(k: &Kind) -> bool {
    k.issued().is_some() || k.credits().is_some()
}
