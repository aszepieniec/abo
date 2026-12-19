# The foundation, rewritten: text for MODEL.md

Proposed 2026-12-19, after swarm round 28. No code follows it yet. Each part
says which sections of MODEL.md it replaces; once agreed, it goes into them
with the code that keeps it, and this file goes.

One rule of §1 is changed, and the rest follows from it.

**A fact is held where it was settled.** A field of the state is an input, a
check (§1), or a value **settled** by an operation: a function of the
operation and of the books it was applied to. Nothing booked, set or declared
later is an argument of that function, so nothing later changes its value.
What is left to derive is a sum of such values, or a question about the books
as they now stand, such as what is open on a debt.

---

## 1. Worth
*Replaces: cost in §2.3; the exchange part of §5.2; "the opposite" in §2.4;
I-E1, I-E2, I-E4's last clause, N14; G-H3, G-H5, G-H6, G-P1.*

```rust
struct Posting {
    account: Account,
    amount:  Amount,    // what moves in the account
    worth:   Decimal,   // the same in the company's currency, settled when booked
    lots:    Lots,      // what it took out of a holding, and what it put in
}
struct Lot { day: Date, quantity: Decimal, worth: Decimal }
```

**A holding** is what is held, or owed, in one commodity other than the
company's: each asset or liability account has one for each such commodity,
and each debt has one of its own. A holding is a list of **lots**, all above
nought or all below it. Its quantity and its worth are the sums of theirs.
Income, expenses and equity have none.

**The worth of a posting** `p` of quantity `q` in commodity `c`, of an entry
on day `d`, is settled on the books before the entry:

1. `c` is the company's currency: `q`.
2. `p` is to a holding whose lots have the other sign. `p` takes lots out
   until `q` or the holding is used up, and is worth what they were worth.
   Where `p` undoes part of an earlier entry (a reversal, a credit note, the
   VAT a credit takes back), the lots that entry put in go first. Then, by
   `company.cost_method` as it is set at that moment: `fifo`, the earliest
   day first; `average`, the same share of each lot. Part of a lot is worth
   its share of the lot, rounded to the currency's places and no more than is
   left of it; the whole of what is left is worth all that is left. No share
   is of more than is still to be taken.
3. What remains of `q` is **new**, and is worth the first of these there is:
   - what was typed as its cost, `@@`; a cost in a third commodity, at that
     commodity's price on `d`;
   - to a holding, what another holding gave up of `c` in the same entry:
     the same lots, with their days;
   - its quantity at the latest price of `c` on or before `d`. Of several
     such in one entry, with `Sᵢ` the sum of the first `i` quantities and `k`
     the price, the `i`th is worth `round(k·Sᵢ) − round(k·Sᵢ₋₁)`: what they
     come to together is rounded once, and is nought where they sum to nought.
   Where there is none, the entry is refused, and the price is wanted (N14).
   New in a holding, it is a lot of it.

**The exchange posting.** Let `s` be the sum of the worths of an entry's
postings. Where `s` is not nought, the entry has one posting more, of `−s`:
to `Income:ExchangeGains` where `−s` is below nought, else to
`Expenses:ExchangeLosses`. It comes last, so no other posting's place
changes.

**A reversal** has each posting of the entry it names, the exchange posting
too, with its quantity negated. A posting to a holding gives back the lots it
took, with their days and worths, and takes out the lots it put in. Each
other posting is worth the opposite of what it was. Where those lots have
been used since, rule 2 takes others, and the difference is an exchange
posting of the reversal, on its own day.

**The first price.** An exchange of a commodity against the company's
currency, where no price of that commodity can be worked out for its day,
declares one: what one unit cost. It is a price like any other, and stays if
the entry is reverted.

**Rules.**
- **I-E1** The worths of an entry's postings sum to nought.
- **I-E2** A worth has the sign of its quantity, or is nought.
- **I-E5** A holding has lots of one sign; where its quantity is nought, so
  is its worth.
- **N14** An entry holding an amount whose worth is not known is refused.
- **N17** What is typed balances as typed: for each commodity, amounts
  without a cost and the costs of the others sum to nought. A slip in an
  amount is so refused, and never booked as an exchange difference.

**What follows, with no rule of its own:**

| | By |
|---|---|
| A booked figure never changes | no later entry, price or setting is an argument |
| The balance sheet comes out nil, on any day | sums of entries, each summing to nought |
| Months add up to their quarter, lines to their total | the same sums, taken in parts |
| An entry reverted leaves nothing, where its lots were not used since | it takes out what it put in, and gives back what it took |
| A bill in another commodity books no exchange difference, over however many lines | its lines and its debt sum to nought, and so do their worths |
| A transfer between own accounts realises nothing | the lots go across as they are |
| A debt paid in parts holds no worth once paid | the last part takes all that is left |
| More spent than is held | the part beyond is new, at the day's price |
| `company.cost_method` changed | later entries alone take lots by it |

**Reports.** The journal writes each amount in another commodity as `0.01 BTC
@@ 800.00 EUR`, its worth. Profit and loss is the sum of worths over the
period, which is hledger's `-B`. The balance sheet is that sum through the
day; beside it, what is held at the latest price, and as one line for each
commodity the difference between the two, not realised. That difference is a
question about the day asked for, and is never booked.

**Example.** 0.01 BTC bought for 800 and 0.01 for 1,000; 0.01 spent on
servers at a price of 100,000:

```
2026-03-01 Servers
    Expenses:Servers:BTC       0.01000000 BTC @@ 1000.00 EUR
    Assets:Wallet:BTC         -0.01000000 BTC @@ 800.00 EUR
    Income:ExchangeGains        -200.00 EUR
```

**Tried.** A throwaway program of these rules booked 457,083 random entries in
12,000 books: purchases, sales, spending, transfers, loans, bills of several
lines, debts paid in parts, reversals and reversals of reversals, dated in and
out of order, under both methods, the method changed now and then. No booked
figure moved, each entry balanced, I-E2 and I-E5 held throughout, no bill
booked an exchange difference, and an entry reverted at once left nothing.
hledger read 1,020 of the books and gave the same balances. The program broken
on purpose in one line failed. It found four faults in the wordings before
this one, mended above: transfers between overdrawn accounts, reversals of an
entry that crossed nought, average shares adding up to more than was taken,
and bills of several lines a cent apart. It did not try credits, credit notes,
`account move`, a cost in a third commodity or the first price.

---

## 2. What a copy reads
*Replaces: kinds 1 to 3 of problem, "The two setups" and "A clone apart from
its home" in §8; ways 3 and 4 of §5.8; `.git/abo-changing` in §5; G-F2, G-F3,
G-O18.*

**The books' commit** `B` of a copy is the last commit of the books' home: in
books that are their own home, the commit `refs/abo/last` names; in a clone,
the home's branch as last fetched. The books a copy shows, checks and changes
are `replay(log of B)`, and its documents, its PDFs and the invoice template
are those `B` holds. A command reads all of these from git. It reads no file
on disk as the books, neither git's index nor HEAD.

A change is made on `B` and moves `B` (§5.6). Nothing on disk is part of it.

**The working files** are `B`'s files, written out so that a person can read
them. Writing them out is one function of `B` and of the disk:

1. HEAD is on the books' branch and at `B` or behind it; else nothing is
   written, and abo says why.
2. A file of abo's that differs from `B`'s is written again. Where it is
   neither as `B` holds it nor as abo last wrote it, a person edited it: it
   is first copied to `.abo/aside/<time>/`, and abo says so, with the path.
3. A file that is not abo's (`templates/`, `corporate/`, the hand journal)
   with a change not committed, where `B` has another version: nothing is
   written, HEAD stays, and abo names the file.

It runs after every change and as `abo restore`. Stopped half way, it is run
again by the next command that changes the books. It decides nothing: a
change already made is made whether or not it succeeds, and no edited file,
branch or commit in a copy holds a change up. There are three exceptions,
each asked of the one command it concerns:
- `abo corporate` refuses a path that holds a change not committed;
- an invoice or a credit note is refused while the template on disk differs
  from `B`'s, as what is issued cannot be taken back;
- on another branch than the books', abo reads HEAD's commit, to look at
  alone, and changes nothing.

**Commits made by hand.** In books that are their own home, commits on top of
`B` that change none of abo's files are taken in: `B` is then the last of
them. Any other state of the branch, a reset or a commit that changes abo's
files, is left as the branch `aside-<commit>`, and the books' branch is put
back at `B` with the next change. In a clone, commits its home does not hold
are the person's, to push or to drop; abo neither reads nor moves them.

**How a copy stands to its home** is one function of five facts, with a case
for each combination, so that none is left out:

| The home | The books hold | abo |
|---|---|---|
| this repository (`abo.home` is `self`) | anything | changes the books |
| is not set, or cannot be reached | – | shows the books as last fetched; changes wait for the home |
| is not marked as a home of abo's | – | changes nothing; names how it is made one, or the clone its own home |
| holds the branch its HEAD names | – | changes the books |
| holds no branch at all | the books | changes nothing; `git push <remote> B:refs/heads/<its HEAD's branch>` |
| holds branches, not the one its HEAD names | – | changes nothing; `git symbolic-ref HEAD refs/heads/<branch>`, to run in the home |

**A problem** is what is left of §8 that holds a change up: the row above that
the copy is in; a document or PDF that `B` itself does not hold as its hash
says; or a state that breaks a rule. Files on disk that differ are told by
`abo check` as a note.

---

## 3. An offer
*Replaces: the second half of §5.7; G-O16.*

**An offer** is a list of operations `o₁ … oₙ`, with the books `b` they are
for, such that each is defined on the state the one before leaves, the first
on `b`'s. `oₙ` is the operation refused, as given or with fields of it
changed; or, for a problem, any operation after which the problem is gone.

It is shown as `command(b, oᵢ)`, the function that writes the log's lines, led
by `--dir` where `b` is not found from the directory the person is in. So what
is shown is what was tried, and for the same books.

A candidate changes a field by its type: an account for an account, a
commodity for a commodity. No code replaces a word in text a person typed. A
command that could not be read as an operation is a usage error, and is
offered nothing but its help.

A mend that is a git command is shown the same way, `git -C <copy> …` where
the person is elsewhere.

---

## 4. A debt
*Replaces: `Bill`, `Invoice`, `External`, `CreditNote` in §2.4.*

```rust
enum Kind {
    Plain(Vec<Posting>, Link),
    Debt(Debt),
    Payment { of: EntryId, postings: Vec<Posting> },
    Reversal { of: EntryId, paper: Option<Paper> },   // its credit note, if any
}
struct Debt {
    side:   Side,            // ToPay or ToCollect
    number: Option<Text>,    // as printed; abo's own is counted (§2.7)
    due:    Option<Date>,
    partner: Option<Id>, agreement: Option<Id>,
    postings: Vec<Posting>,
    origin: Origin,          // Issued { content, pdf }, by abo; or Received, its document filed
}
```

A bill is a debt to pay, received. An invoice is a debt to collect, issued.
An external invoice is a debt to collect, received. What is asked of a debt is
asked of its fields: who owes whom, of `side`; when, of `due`; whose, of
`partner`; which document, of `origin`. There is no list of kinds to leave one
out of. `origin` alone decides what abo guarantees of the number and the PDF.

---

## 5. What a change did
*Adds to §5.6.*

A command's result is data, settled as the change ends: its id, and one of
**made**, with the ids and numbers given; **refused**, with the rule and its
values; **waits**; or **not made**, with what stood in its way. Where the
command ended another change first, that change has a result of its own.
Every sentence, line of JSON and notice is written from it, and nothing read
afterwards changes it.

`R(op, m)` compares values: −3 and −3.00 are one number. Where 3 of §5.6
fails, each part is shown with its value in `m₀` and in `m`, both read from
those books.

---

## 6. What someone using abo notices

- An exchange gain or loss is a posting of the entry that made it.
- A new cost method applies from then on. Today it changes the past.
- An entry dated back changes no gain booked already.
- An amount whose worth is not known is refused, until a price is given.
- Gains are counted account by account (decided by the user, 2026-12-19): coins spent from one wallet cost what
  that wallet's coins cost. Today all accounts are counted together.
- A file of abo's edited by hand is written again, the edited one kept aside.
- An offer is written in full, with the values the command took by default.

## 7. Books kept until now
*Adds to §9.*

No abo released has written a log: the one on master keeps the books in their
files. So the only books to convert are those `abo upgrade` gives a log, and
it settles their worths as it does. Nothing marks the log, and no abo from
before reads it: the first line of `abo.toml` refuses it already (§7.5).

The opening holds the entries as the abo before wrote them, without worths.
Replay settles them by the rules above, in the order of their ids, by the
opening's prices and its `company.cost_method`. An amount with no known worth,
which abo no longer books, is worth what its holdings gave up in its entry,
else nought.

Before it makes anything, `abo upgrade` works out the figures both ways and
shows each that differs: by year, the income and expenses of each account; at
the end of each year, and at `closed_through`, the worth of each; and each
entry with no known worth. Where a figure differs on a day on or before
`closed_through`, it makes nothing and says so (decided by the user,
2026-12-19). Told to, with `--change-closed`, it goes on. The code that works
out today's figures stays in `upgrade/` for this alone.

Books opened by a build of an unreleased branch are not converted.

---

## 8. The findings of rounds 23 to 28, against this text

All 76, doubtful ones included. This is worked out on paper: it says which
text leaves no place for the finding, not that code has been tested.

| Round | 1 Worth | 2 What is read | 3 Offers | 4 Debt | 5 Result | Text agreed before (§5.4, §5.6, §5.8) | Out of scope, or decided | None |
|---|---|---|---|---|---|---|---|---|
| 23 | 18 | 2, 4, 7, 10, 11, 12 | | | | 1, 3, 8, 9, 13, 14 | | 5, 6, 15, 16, 17 |
| 24 | 5, 6 | | 7, 8 | | | 1, 2, 3, 4 | | 9 |
| 25 | 1 | 4 | 8, 10 | | | 2, 3, 5, 6, 7, 9 | | |
| 26 | | 5 | 3, 4 | | 7 | 1 | | 2, 6, both doubtful |
| 27 | | 5 | 9 | | 2 | 3, 4 | 1, 6, 7, 8, 12 | 10, 11 |
| 28 | 1 to 5, 18 | 11, 13, 16, 17 | 14, 15 | 6, 7, 8 | 9, 10, 12 | | | |
| **76** | **10** | **13** | **9** | **3** | **5** | **19** | **5** | **12** |

**The twelve no text removes.** Ten were mended on their own, each with a
test: `abo init` stopped (23.5), an undo stopped (23.6), a blank name
(23.15), a merge offered (23.16), a reversal that skipped two rules (23.17),
a home's hook not written (24.9) or written in place (26.6), a list of fields
kept twice (26.2), and hledger's numbers and date ranges (27.10, 27.11). The
two doubtful ones of round 26 stand: the fate of a change not heard of is said
once, to whichever terminal asks first; and abo killed just after a change is
made says nothing of it next time.
