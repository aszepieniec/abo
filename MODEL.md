# abo — the model of the books

DESIGN.md says how abo is built and why; WORKFLOWS.md what it is for. This
document defines what the books *are*: a set of states, the invariants every
state satisfies, the operations that take one state to the next, the log
that keeps them, and the text abo writes for each state. Where it departs from how abo works today, it
says so.

The definitions are also code: `src/model`, whose types, `check`, `apply`,
`render` and `replay` are the ones below, and whose tests are the claims this
document makes (§11). Where the two differ, the code is wrong or this is, and
a test is what says which.

---

## 1. Definitions

**The model** is a set M of states. A state `m ∈ M` is a value of the type
`Books` below whose invariants (§4) all hold.

**The log** is the file `abo.log` in the books: a list of lines, oldest
first, one for each change abo made, each holding the command that made it
and its result, what it came to (§5.4). A line is only ever added at its end.

**Replay** is a function `replay: Log → Books`, the state the results of the
log's lines give, each put onto the one before, the first onto nothing
(§5.4). It reads no command, applies no operation and works out no amount.
The books' state is `replay(log)`: no other file, and no commit, says what
the books hold.

**The representation** is a function `render: Books → Files`, from a state
to the text files abo writes (§7.1): `abo.toml`, the journal, each
invoice's `.json`, `partners.toml`, each agreement's `contracts/<id>.toml`
and the indexes. abo writes each as `render(replay(log))` has it, and reads
none of them back. The binary files — bills' and agreements' documents,
invoices' PDFs — are not rendered but kept as they came or were made; the
state holds the hash of each (§2.5).

**An operation** is a partial function `M → M`: defined where its
preconditions hold, and then giving a state that again satisfies every
invariant. Every command abo has that changes the state — booking, issuing
an invoice, recording a payment, reverting, undoing — is an operation, and
nothing else changes it. The corporate commands change only `corporate/`,
which is outside the state (§10).

**A change** is an operation given once: an id, the operation, and the books
it was given on (§5.6). The log holds each id at most once. A change is
**made** where the log of the books' home (§8) holds its id, and in no other
case.

**What is git's, and what is abo's.** git keeps commits and gives them back as
they were, carries them between a copy and its home, and moves a branch from
the commit named to another, or not at all. What the books say is abo's:
whether a change is allowed, and whether it is made. abo hands git a commit,
and then reads the log. No exit status of git's and no word of its output says
whether a change is made.

**A refusal** is a rule and the values that break it; **an offer** is a
list of commands the books take (§5.7).

**Each fact is held once.** A field of the state is one of three things:

- an *input*: something said from outside that nothing else in the state
  determines — a posting a person wrote, an invoice's lines, a document's
  date;
- an *outcome*: a value booked or printed that abo works out as it makes a
  change, by a rule that rounds, chooses, counts or takes a default — what a
  posting is worth, an invoice's VAT, its number; or
- a *check*: a value from outside that the state also determines, kept to be
  compared with it — a statement's balance, which the bank states and the
  cleared postings sum to; a PDF's or a document's hash, which the file on
  disk has.

An outcome is worked out once, by the abo that makes the change, and kept. So
what was booked and printed does not depend on which abo reads it (G-F6).

Everything else is a sum, a difference or a comparison of these (§2.7): a
balance, what is open on a debt, whether it is settled; or is neither booked
nor printed: a document's path, how a file is written out. An invariant (§4)
says only that an input is well formed, that a check agrees, or that outcomes
fit one another. None works an outcome out again to compare it with the one
kept: books are not wrong because an abo rounded otherwise.

**hledger compatibility** is the condition that for every `m ∈ M`:

1. hledger reads `render(m)` without error, with `check accounts balanced
   ordereddates` and its balance assertions; and
2. for every account, commodity and period, the balance hledger computes from
   `render(m)` equals the balance the model gives for it (§2.7).

hledger gives abo no figure. `figures` gives every one, of a page and of a
report, from the state, and a test compares it with what hledger computes from
`render(m)` (G-W6). `abo balance` and `abo register`, which take hledger's own
queries and options, show what hledger says.

A **fact** is a value that the books and what a person gave determine. What a
function **presumes** is what must hold of its arguments for its value to mean
anything. A fact is **settled** where

1. one function gives it, and no other code works it out; and
2. that function is applied only where what it presumes holds.

This holds of abo-web too: where abo has the function, abo-web calls it, and
where abo has none, it is written in abo. abo-web makes every change through
abo, and works out nothing of the books itself.

**What abo says, shows and offers** is a fact too. A sentence states what a
function returned, and nothing else; a button, a choice in a list and a
command offered stand only where the function that decides whether abo takes
that command says it does; a notice that a change is made is abo's answer to
that change, given only where abo says it is made. None of them is written
beside the function, by hand.

Where 1 fails, two answers can differ. Where 2 fails, an answer is given that
means nothing. A test finds either only in the cases it tries.

| Fact | The function that gives it |
|---|---|
| The operations a command asks for | `read` (§5.6) |
| Whether a change is refused, and by which rules | `apply`, by the rules judged (§5.7) |
| What a change comes to | the operation, once; kept in the log (§5.4) |
| Whether a change is made | the log of the books' home: whether it holds the change's id (§5.6) |
| Whether abo takes a command, and so whether a page offers it | `apply`, on the words `read` gives (§5.7) |
| What became of a change, said | abo's answer to it (§5.6) |
| The state | `replay` (§5.4) |
| Which documents are not booked yet | `waiting` (§2.5) |
| A figure shown | `figures` (§2.7) |

Three consequences follow from the definitions, and are why they are chosen:

- A disagreement between two parts of abo about what the books say is
  impossible: there is one `replay`, and every page, command and check reads
  its result.
- A rule is stated once, as an invariant of M, and holds whichever command
  makes the change, because every command is an operation and an operation
  preserves the invariants.
- A change to abo's files that abo did not make changes no state: the files
  then differ from `render(replay(log))`, and abo writes them again (§8).

---

## 2. The state

As `src/model/mod.rs` writes it. `Decimal` is an exact decimal; `Date` a
calendar date; a text holds no character that `hidden` refuses (by Unicode
category, DESIGN §8), and a newline only where the field is lines; `Hash` a
SHA-256 hash, in lower-case hex; `EntryId` an entry's place in `entries`,
a gap included (§2.3).

### 2.1 The books

```rust
struct Books {
    config:      Config,                                      // abo.toml (§2.8)
    accounts:    Set<Account>,                                // the declared accounts
    commodities: Map<Commodity, Places>,                      // every commodity, with its places
    prices:      Map<(Commodity, Date), Amount>,              // what one unit was worth, in another
    entries:     Vec<Entry>,                                  // in the order added; never changed
    statements:  Map<(Account, Commodity, Date), Statement>,  // from the bank
    documents:   Map<Hash, Document>,                         // bills' and agreements' documents, by their hash
    partners:    Map<Id, Partner>,                            // whom invoices go to and bills come from (§2.9)
    agreements:  Map<Id, Agreement>,                          // contracts with partners, in versions (§2.9)
    comments:    Map<usize, Comment>,                         // what people said of bills and invoices (§2.10)
    moved:       Map<Account, Account>,                       // accounts moved, still declared, and where to (§5.1)
}
```

A map's key is what identifies its value, so what would otherwise be a rule —
one price per commodity and date, one statement per account, commodity and
date, no document filed twice — is how the state is built, and needs no
invariant.

### 2.2 Accounts, commodities and prices

`Account` is a path of segments joined by `:`: `Assets:Bank:PostFinance`. A
segment is a capital letter or a digit, then letters, digits and dashes:
`Bank`, `Büro`, `2026`, `Fx-Loss`. Nothing in it means more than itself to
hledger, git or a shell: no space, which with another ends the name; no
`;`, which begins a comment; no `,`, which ends a tag's value (§5.1); no
`:`, which separates segments. And none is begun by a small letter, so that
`Assets:Bank` has no second spelling `Assets:bank`. One rule, read and
written alike: an account in the books not so written is a problem
and none is declared (I-A0). A segment may also be a currency's sign
alone, `€`: a commodity's, which names an account's account in it,
`Assets:Bank:€` (§2.6). `Commodity` is three or more capital letters, A to
Z: EUR, CHF, BTC; or a currency's sign alone, `$`, `€`, which hledger takes
as a commodity of its own, not as USD or EUR. `Places` is the digits after the point, 0 to 8:
`commodity 1000.00 EUR` declares 2, BTC has 8. A price `P 2026-09-30 BTC
60000.00 EUR` says that on that date one BTC was worth 60000.00 EUR; hledger
reads it to value amounts in another commodity.

What one of a commodity is worth in the company's currency on a day is
worked out from the latest price of each commodity in another on or before
it: multiplied along the fewest that lead there, through other commodities
where none is in that currency itself, BTC in USD and USD in EUR say; of two
ways as short, the first by the commodities' codes. A price of the currency
in the commodity, read the other way round, counts only where no declared
prices lead there. This is hledger's `-X`, so an entry is booked at what a
report shows (`Books::price`).

The hierarchy of accounts is not stored: it is what the set of paths already
says.

| Derived | Definition |
|---|---|
| `class(a)` | its first segment: one of `Assets`, `Liabilities`, `Equity`, `Income`, `Expenses` (I-A0) |
| `under(a, b)` | `a`'s path begins with `b`'s |
| `leaf(a)` | no declared account is under `a` but `a` itself |

What kind of account something is — an asset, a liability — is read from its
class. What role an account plays — the receivable, input or output VAT, where
income goes — is read from the configuration, which names those accounts
(I-C3), never from the account's name.

Names are compared exactly, as hledger compares them: `Assets:Bank` and
`Assets:bank` are two accounts. CamelCase segments are the convention the
accounts abo declares follow, not a rule: a numbered chart such as
`Assets:1020:Bank` is an account like any other.

Every declared account `A` has, for every declared commodity `C`, an
account in `C`, `A:C`: it holds `C` alone, takes no account under it, and
is declared by the first entry or statement that uses it. No other
account's name has a commodity in it (I-A3). A posting to `A` in `C` goes
to the first of: `A`, while `A` holds `C`; `A:C`, where that is declared;
`A`, while `A` holds nothing; and `A:C` (N12). What `A` holds is what its
own balance holds on the posting's date; and `A` itself is taken only while
it holds no other commodity on any later day, so that a posting dated back
never leaves it holding two. A posting to `A:C` in `C` goes
where one to `A` in `C` does. So `Assets:Bank`, holding EUR, takes CHF as
`Assets:Bank:CHF`, and only `Assets:Bank` and CHF are declared by command;
emptied, it takes EUR again itself.

Postings go to leaves alone (I-A2), a leaf being an account with none under
it but its accounts in commodities. So the balance of an account is the sum
of its own postings and of those to the accounts under it, and a parent's
balance is the sum of its own and its children's — which is how hledger's
reports roll accounts up.

Prices are read by an invoice in another commodity, which states its VAT in
the company's currency at the latest price on or before its date, and keeps that price, with the day of
the oldest it is worked out from. A posting in another commodity is settled
at one where nothing else says what it is worth (§2.3). An entry that
exchanges a commodity against the company's currency, where no price of that
commodity can be worked out for its day, declares one: what one unit cost.
It is a price like any other, and stays if the entry is reverted.

A commodity is letters alone, written after the amount: `100.00 EUR`. hledger
also takes symbols such as `$` or `€` and quoted names, written before or after
the amount; its rules for those are where its reading and abo's could part,
and abo already asks for currencies as letters, so the model takes letters
alone.

### 2.3 Entries

Every entry has an **id**: its place in `entries`, counting from 1. A place may
hold a **gap** — `Kind::Gone` — an id given to an entry that undo took back.
The **next id** is one more than the highest id ever given: `entries` holds
every id given, gaps included, so it is `len(entries) + 1`. Adding an entry
takes it; undo takes back the entry but not its id (§5.3), so an id, once
seen in a commit, the log or a message, names that entry alone, or a gap,
ever after. Nothing names a gap, and a gap has no postings. An entry names another — a payment the debt it pays, a reversal what
it reverses, a credit note the invoice it cancels — by its id, and so does a
document or a statement; the id does not move when other entries are booked
around it. Once added, an entry never changes.

```rust
struct Entry {
    date:        Date,
    description: Text,   // not empty; every character one hledger reads as written
    kind:        Kind,
    lots:        Map<Place, Lots>,  // of postings to holdings, by their places
    vat:         Set<Place>,        // which of its postings are VAT, by their places
}

struct Posting {
    account: Account,
    amount:  Amount,           // what moves in the account
    cost:    Option<Amount>,   // its worth, where it is in another commodity
}

struct Amount { quantity: Decimal, commodity: Commodity }
```

A description is what the date line holds after the date.

**Which characters.** What hledger reads back as written is not guessed from
its grammar: `hledger_reads_these_characters` asks hledger of every character
`hidden` lets through, at the start, in the middle and at the end of a
description and of an account segment, each in an entry of its own, and
`hledger_changes` is the table it found. With hledger 1.50.3:

| | Start | Middle | End |
|---|---|---|---|
| Description | a space, `!`, `(`, `*`, `;` | `;` | a space, `;` |
| Segment | another space | another space | a space |

where *a space* is U+0020 or any other Unicode space — the no-break space,
U+2000 to U+200A, U+3000 and the rest — and *another space* any but U+0020,
which hledger reads in an account's name as U+0020. In a description, `;`
begins a comment, and `!`, `*` and `(` at the start a status or a code. The
test is slow, and is run when hledger is upgraded; it fails where the table is
no longer what hledger does.

**The worth** of a posting is its amount in the company's currency. In that
currency it is the amount itself. In another commodity it is settled when the
entry is added, kept in `cost`, and written after `@@`. It is a function of
the operation and of the books it is applied to; nothing booked, set or
declared later is an argument of it, so nothing later changes it (G-P1).

**A holding** is what is held, or owed, in one commodity other than the
company's: each asset or liability account has one for each such commodity,
and each debt (§2.4) has one of its own. A holding is a list of **lots**, each
a day, a quantity and a worth. Its **side** is given by its account: above
nought for an asset, below for a liability; for a debt, above where it is owed
to the company and below where the company owes it. Its quantity and its worth
are the sums of theirs. Income, expenses and equity have none.

**On a day.** The holding on day `d` is what the entries dated `d` or before
leave of it, taken by day, and of one day in the order added. An entry dated
`d` is settled on the holdings on `d`, whatever is booked already of a later
day. On every day all quantities of a holding are on its side, and each lot an
entry took is there, on that entry's day, to be taken (I-E5). So an entry
dated before others is refused where it takes a lot one of them took: no
booked worth changes, and the holding is not off its side on any day.

**What is typed.** An operation gives its postings amounts, and to some a
**cost**: what the whole amount was exchanged for, in another commodity. Typed,
an entry balances when, for each commodity, the amounts without a cost and the
costs of the others sum to nought, exactly (I-E1). A slip in an amount is so
refused, and never booked as an exchange difference. A unit price, `1234.57
USD @ 0.9213 EUR`, is read as its total, multiplied out exactly. A posting
typed without an amount takes what balances the others, worked out to its
commodity's places (I-K1).

**In which order.** A posting to a holding **adds** to it where its quantity
is on the holding's side, and **takes** from it where it is not. The postings
to one holding that add are settled before those that take. The holdings of
an entry are settled one after another: first those the entry only takes
from, then those it both adds to and takes from, then those it only adds to;
within each of the three, by the names of their accounts; the postings to one
holding that add, or that take, in the order typed. Which holding is settled
first does not depend on the order typed.

**What is settled.** Let `p` be a posting of quantity `q` in commodity `c`, of
an entry on day `d`. Its worth is:

1. Where `c` is the company's currency, `q`.
2. Where `p` takes from its holding, it takes lots out until `q` is used up,
   and is worth the opposite of what they were worth. Where the holding holds
   less than `q` on `d`, the entry is refused (I-E5). Where the entry names an
   earlier one (a reversal, a credit note, a payment or a credit), the lots
   that one put in go first, then those this entry gives back in its stead; a
   reversal takes first, of each, those of the day of the lot it takes out,
   and after them any other of that day, moved since with its account. Then, by
   `company.cost_method` as it is set at that moment: `fifo`, the earliest day
   first; `average`, the same share of each lot. Part of a lot is worth its
   share of the lot, rounded to the currency's places and no more than is left
   of it; the whole of what is left is worth all that is left.
3. What remains of `q` is **new**, and is worth the first of these there is:
   - what it was exchanged for in the entry, on whichever side the cost was
     typed: the amount in the company's currency, where one of the two is;
     else the cost at its price on `d`, else the amount at its own;
   - to a holding, what another holding, settled before it, gave up of `c` in
     the same entry: the same lots, with their days. What a holding gave up is
     never given back to itself;
   - its quantity at the price of `c` on `d` (§2.2). Of several such in one
     entry, with `Sᵢ` the sum of the first `i` quantities and `k` the price,
     the `i`th in the order they are settled is worth `round(k·Sᵢ) −
     round(k·Sᵢ₋₁)`: what they come to is
     rounded once, and is nought where they sum to nought.

   Where there is none, the entry is refused (N14). New in a holding, it is a
   lot of it, dated `d` but where it came with its day.

**The exchange posting.** Let `s` be the sum of the worths of an entry's
postings. Where `s` is not nought, the entry has one posting more, of `−s`: to
`Income:ExchangeGains` where `−s` is below nought, else to
`Expenses:ExchangeLosses`, declared with it where it is not. It comes last. A
write-off has none: the posting to the account it is written off to takes
`−s` instead.

**A reversal** has each posting of the entry it names, its exchange posting
too, with its quantity negated, on the same account or, where that was moved
since, on the one it was moved to; but a posting on its debt's own account
stays on it (N15). A posting to a holding gives back the lots it
took, with their days and worths, and takes out the lots it put in. Each other
posting is worth the opposite of what it was. Where those lots have been used
since, rule 2 takes others, and the difference is an exchange posting of the
reversal, on its own day.

**VAT.** An entry keeps which of its postings are VAT, settled as it is added:
of a reversal, those of what it reverses; of a credit, those that take VAT
back (N3); of any other, those to a VAT account the configuration names then,
or to its account in a commodity. Nothing set or moved later changes it.

An entry keeps the lots each of its postings to a holding took and put, but of
a posting that took none and put in all of itself on its own day. 0.01 BTC
bought for 800.00 EUR, 0.01 for 1000.00, then 0.01 spent at a price of
100,000:

```
2026-03-01 Servers
    ; id: 3
    Expenses:Servers:BTC                     0.01000000 BTC @@ 1000.00 EUR
    Assets:Wallet:BTC                       -0.01000000 BTC @@ 800.00 EUR  ; lots: 1.0.0 2026-01-05 0.01 800
    Income:ExchangeGains                        -200.00 EUR
```

What follows, with no rule of its own:

| | By |
|---|---|
| A booked figure never changes | no later entry, price or setting is an argument |
| The balance sheet comes out nil, on any day | sums of entries, each summing to nought |
| Months add up to their quarter, lines to their total | the same sums, taken in parts |
| An entry reverted leaves nothing, where its lots were not used since | it takes out what it put in, and gives back what it took |
| A bill in another commodity books no exchange difference | its lines and its debt sum to nought, and so do their worths |
| A transfer between own accounts realises nothing | the lots go across as they are |
| A debt paid in parts holds no worth once paid | the last part takes all that is left |
| More spent of another commodity than is held | refused (I-E5); an account in the company's currency may go below nought, as it has no lots |
| 0.01 BTC bought into an empty wallet, and a fee of 0.001 paid from it, in one entry | the wallet holds 0.009 |
| 100 EUR received and 40 paid out in one entry, by an account that holds EUR | the 40 are the earliest held, and their exchange difference is booked |

### 2.4 Kinds

What an entry *is* is its kind. Every kind holds its postings as they were
settled (§2.3).

```rust
enum Kind {
    Plain(Vec<Posting>, Link),                 // booked by hand: anything that balances
    Debt(Debt),
    Payment { of: EntryId, postings: Vec<Posting>, credit: bool },   // taken off debt `of`; `credit`: its price reduced (N3)
    Reversal { of: EntryId, postings: Vec<Posting>, paper: Option<Paper> },
    Gone,                                      // a gap (§2.3)
}

enum Debt {
    Issued { content: Content, pdf: Hash, made: Made },  // by abo; its PDF's hash is a check
    Received(Received),                        // written elsewhere, booked as it says
}

struct Received {
    side:      Side,          // ToPay or ToCollect
    postings:  Vec<Posting>,
    number:    Text,          // as printed; empty on a bill that gives none
    due:       Option<Date>,  // on or after its date
    partner:   Option<Id>,    // who sent it, or whom it is to (§2.9)
    agreement: Option<Id>,    // what it is issued under, if any (§2.9)
    version:   Option<usize>, // the agreement's, in force on its date when it was booked
}

/// The outcomes of issuing an invoice, as printed and booked.
struct Made {
    number:   Text,           // 2026-0017 (§2.7)
    version:  Option<usize>,  // the agreement's, in force on the day it is for (§2.9)
    amounts:  Vec<Decimal>,   // of each line (§2.5)
    net: Decimal, vat: Decimal, total: Decimal,
    home_net: Decimal, home_vat: Decimal,   // in the company's currency
    postings: Vec<Posting>,
}

enum Paper {                                   // the credit note a reversal is
    Issued { number: Text, note: Text, pdf: Hash },  // by abo, numbered in the invoices' series
    Received(Text),                            // written elsewhere, by its number
}
```

A **debt** is an entry of kind `Debt`. Of every debt are defined:

| | `Issued` | `Received` |
|---|---|---|
| `side` | `ToCollect` | `side` |
| `due` | `content.due` | `due` |
| `partner` | `content.to` | `partner` |
| `agreement` | `content.agreement` | `agreement` |
| `version` | `made.version` | `version` |

and what it owes, `debt(e)` (§2.7). What is asked of debts is asked of these:
what is owed, when, and by or to whom. Which of the two it is decides only
where its postings come from, and what abo guarantees of its number and its
PDF.

A **bill** is a debt with `side = ToPay`; an **invoice**, one with `side =
ToCollect`. An **external invoice** is an invoice received. A **credit note**
is a reversal with a paper. Only abo issues an invoice, so a debt issued is to
collect. A bill has no agreement.

A `Link` is a partner and an agreement, each optional: `Link { partner:
Option<Id>, agreement: Option<Id> }`. It says only whom the entry is about;
no schedule follows from it, and nothing is due by it. With both, the
partner is a party to the agreement (I-T4).

A bill may say, besides its postings, its supplier's own number for it, the day
it is due and who sent it; each or none, as the bill gives them. They are inputs, said by whoever books the bill. The partner is said when
the bill is booked, or never: the entry does not change after. A bill booked
without one, or with the wrong one, is reverted and booked again. A bill with something open
past its due date is overdue, as an invoice is.

An **external invoice** is booked as a bill is, on the other side:
postings the person writes, one of which debits what the customer owes; its
PDF as it was sent, kept as it came (§2.5); and its number as the PDF prints
it. Its booking is what its PDF says. The three things an invoice abo issued
has and an external one does not, content abo reads, a PDF abo made and a
number abo counted, are what abo needs to make the PDF and to guarantee its
arithmetic (G-I1); of an external invoice, abo guarantees what it guarantees
of a bill: that it balances, that what it owes is what is open, and that its
document is the one filed. It is cancelled by a reversal, as a bill is: the
credit note that cancels it whole is written where it was, and booked here as its
reversal, with that note's printed number and its PDF, if given. A credit
note for a part is a credit, `write_off` with `credit`, to the income the
invoice was booked to (N4), its PDF filed with it; the invoice stands, and
what is open on it is what stands.

`postings(e)` is the entry's own postings, as booked. Of these they are worked
out, as the entry is added:

- **An invoice's**: the receivable debited with the total; then income
  credited with the net and output VAT with the VAT, or, where the invoice
  books no output VAT (`accounts.output` is none), income credited with the
  total. Its accounts are those its content names, which `invoice` sets
  where a posting to them in the company's currency goes on its day (N12):
  `Liabilities:VAT:Output:EUR` while `Liabilities:VAT:Output` holds USD.
- **A reversal's**: those of the entry it names, negated (§2.3).
- **A credit note's**: those of the invoice it names, negated; each to its
  account's account in its commodity, `Liabilities:VAT:Output:EUR`, where
  the account holds another commodity on the credit note's day or a later
  one.

The amounts are those of §2.5, and a credit note's its invoice's, negated. The
entry balances by construction as it is added, and is kept.

Whether a debt is settled is not stored: it is settled when its payments have
taken off all it owes (§2.7). It is cancelled when it is reversed.

What today's tags say, and where it is held:

- `takes-back:` and `cancels:` are what a reversal *means*: the reversal of a
  payment takes it back, of a bill's booking cancels the bill, of a reversal
  puts back what it reversed.
- `settles:` is what the amounts say: a payment settles a debt when it brings
  what is paid up to what is owed. `abo settle --by`, which adds the tag to a
  payment booked without it, is no longer needed.
- `sha256:` belongs to the bill's document (§2.5), not to the entry that books
  it.
- `reconciled:` is the date of a statement, which is not an entry (§2.6).
- `invoice:` — the number — is kept with the invoice or the credit note
  (§2.7).

### 2.5 Bills' documents, and invoices' contents and PDFs

Two kinds of file sit beside the journal, and have almost nothing in common:

| | A bill's document | An invoice's content and PDF |
|---|---|---|
| Comes | from outside: the supplier's PDF, a photograph | from abo, made when it issues the invoice |
| Against its entry | independent: filed before it is booked, or booked before it is filed | made with its entry, in one commit, never apart from it |
| Known by | its hash, which is also the duplicate check | its entry |
| Its contents | bytes abo never reads | data abo reads back: lines, customer, due date, how it asked to be paid |

So they are not two kinds of one thing, and the model does not make them one.

**A bill's document** is a file under `bills/`, kept as it came, and known by
its hash; **an agreement's**, a contract or an amendment as signed, likewise
under `contracts/` (§2.9). **A `Plain` entry's document**, a receipt or the
record of a trade, is kept as a bill's is, under `bills/`: its path is fixed
when it is filed, before what books it is known. What this section says of
a bill and its document holds of a `Plain` entry and its.

```rust
struct Document {
    date: Date,
    name: Text,              // the issuer, as the path says it: a-z, 0-9 and '-'
    ext:  Text,              // pdf, jpg: a-z and 0-9
    of:   Option<Of>,        // what it is the document of; none: not booked yet
}

enum Of {
    Entry(EntryId),          // the Bill or Plain entry it is the document of, once booked
    Version(Id, usize),      // an agreement, and the place of the version it is of
    External(EntryId),       // an external invoice: its PDF as sent
    Reversal(EntryId),       // the reversal of an external invoice: its credit note's PDF
}
```

Its path follows from these and its hash:
`bills/<year>/<date>-<name>-<first 8 digits of the hash>.<ext>`, or, of a
version of agreement `<id>`, `contracts/<id>/<date>-<name>-<first 8 digits
of the hash>.<ext>`, or, of an external invoice or its credit note,
`invoices/<year>/<date>-<name>-<first 8 digits of the hash>.<ext>`, `<name>`
its printed number's letters and digits, folded to ASCII and in lower case,
each run of anything else one `-`, and `invoice` where nothing is left. Such
a PDF is filed with its entry or after it, never before, and is dated as it:
the company has its PDF in hand when it books it, so none waits to be
booked. Beside abo's own `invoices/2026/2026-0017.pdf`, which has no date in
front, it is never one of those. The hash is a check: the file at that path has it, or
abo says it does not (§8). One map holds both, so a file is filed once, as an
entry's document or as an agreement's, not as both.

The document names its entry, not the entry its document: a booking and its
document come in either order, and the one that comes second records the link
— on the document — so that no entry changes, as a statement names the
postings it clears. What the set of documents says:

- **Filed, not booked yet:** a document whose `of` is none, or names an
  entry that does not stand. `waiting` lists those not booked yet that a bill
  can book: the PDF of an external invoice is none of them, as an external
  invoice books it. It may be taken out again (`unfile`), in a closed period
  too (N2), or booked; one that names a standing entry may not be taken out, but for a
  credit note's, as nothing reverts a credit note (I-R1): taken out, the
  right one is filed for it.
- **Booked, document missing:** a bill or a `Plain` entry no document names.
  An ordinary state, not an error: filing the document later, for that
  booking, sets its `of`.
- **Booked again:** a document whose entry is reversed may name another, so
  that an entry booked wrongly, reverted, and booked again keeps its
  document. An external invoice's PDF is then filed under the date and
  number of the one that books it again, which may put either right.
- **Duplicates:** filing a document whose hash is filed already is refused.

An agreement's document is filed with the version it is of, in one
operation, and so is never without one: a document without one is a bill
not booked yet, and the Bills page lists it as one. It names its version and
the version does not name it, so a contract's scan is filed for version 1
after version 3 is added, and no version changes. It is not taken out: the
agreement is kept as a record, and its documents with it. Filed by mistake,
it is taken back by undo while nothing has happened since; an agreement
added by mistake is removed with its documents, while nothing else names
it.

**An invoice's content** is what it says. Its amounts are not in it: they
follow.

```rust
struct Content {
    to:        Option<Id>,            // the partner it is issued to (§2.9)
    agreement: Option<Id>,            // the agreement it is issued under, if any (§2.9)
    period:    Option<Period>,        // what it is for, when it is for a period: printed
    customer:  Lines,                 // name, then address
    commodity: Commodity,
    home:      Option<Price>,         // in another commodity: what one unit was worth in the company's
    lines:     Vec<Line>,
    vat:       InvoiceVat,
    due:       Date,
    pay_to:    Vec<PayOut>,           // the payment options, as printed
    reference: Text,
    note:      Lines,
    accounts:  InvoiceAccounts,       // what its entry posts to
}

struct Line { description: Text, quantity: Decimal, unit_price: Decimal }

struct PayOut { label: Text, lines: Vec<Text> }

/// As configured when it was issued; income as the operation named it, the
/// configured one unless it named another (an export's, a reverse charge's).
struct InvoiceAccounts { receivable: Account, income: Account, output: Option<Account> }

enum InvoiceVat {
    /// Issued while the company was not VAT registered: it says nothing of VAT.
    NotRegistered,
    /// Registered, charging none — an export, an exempt supply — and why.
    Exempt { reason: Text },
    /// Charged at `rate` percent.
    Charged { rate: Decimal },
}

struct Price { date: Date, price: Amount }

struct Period { from: Date, to: Date }   // both days included
```

`to` names the partner the invoice is issued to, and `agreement` the
agreement it is issued under, if any: then `to` is one of its parties
(I-T4). `customer` and `customer_tax_id` are what the
invoice printed, copied from the partner when it was issued and kept as
printed: the partner's address may change after, and the invoice does not.
An invoice issued before partners were, or to someone who is not one, has
no `to`. `period` is what the invoice is for, printed on it, as an invoice
must say when its supply was made; it says nothing more, under an agreement
or not.

The amounts, worked out as the invoice is issued, each rounded half away from
nought to the commodity's places:

    amount(line) = quantity × unit_price
    net          = Σ amount(line)
    vat          = net × rate / 100    when Charged, else nought
    total        = net + vat

In another commodity than the company's, net and VAT are also taken at the
home price, each rounded to the company currency's places:

    net_home     = net × home.price
    vat_home     = vat × home.price

and the entry is booked in the company's currency (I-E4): the receivable in
the invoice's commodity at a cost of `net_home + vat_home`, income and output
VAT at `net_home` and `vat_home`. The PDF states the VAT at `vat_home` too.

Everything an invoice depends on that can change later — the configured
accounts, the VAT rate, the payment options, a price — it holds as it was when
issued. Those are inputs to it, not copies: the configuration says what holds
now, the invoice what held then. The amounts are kept too, and read as kept:
the ones printed, whatever rounds later (G-F6).

**An invoice's PDF** is made once, when the invoice is issued, from its content
and the company's template, and kept as made; a credit note's from the
invoice's content, negated, and its note. It is not made again: the template
is the company's to change, and an invoice already sent must not change with
it. Its hash is a check, so that a PDF changed or lost since is a problem
abo reports (§8).

An external invoice (§2.4) has neither: its PDF is the document it came as.

**Other supporting documents** — a receipt, a bank's confirmation — are left
out of the model. Should they be wanted, they would be kept as bills' and
agreements' documents are.

### 2.6 Statements

A statement records what the bank's statement says of an account in a
commodity on a date: its balance, and which postings it shows. It moves
nothing, so it is not an entry, and the postings it clears are its own, not
marks on entries — so that entries never change, and so that which statement
cleared a posting is known.

```rust
/// Keyed by its account, commodity and date.
struct Statement {
    balance: Decimal,          // what the bank says: a check
    clears:  Set<PostingRef>,  // the postings it shows
}

/// Posting `n` of entry `entry`, counting from 0.
struct PostingRef { entry: EntryId, n: usize }
```

A posting is cleared by the statement that shows it. A payment dated 28
September that the bank shows only on October's statement is cleared by
October's: September's balance, which does not include it, still agrees with
what September's statement clears (I-S3).

An account and its account in a commodity are one account in that
commodity (§2.2): a statement of `Assets:Bank` in CHF is of the postings in
CHF to `Assets:Bank` and to `Assets:Bank:CHF` alike, and is recorded on
`Assets:Bank`, its assertion taking in what is under it (`=*`) where that
has an account in CHF. So a posting that moved from one to the other, as the
account changed commodity, is cleared, reconciled and guarded (N7) all the
same.

### 2.7 What is derived

| Derived | Definition |
|---|---|
| `postings(e)` | those its kind holds (§2.4) |
| `claims(e)` | of an external invoice or its credit note, the number of its year its printed number claims: its date's year, then digits, with something but letters and digits between them: `2026-003` and `2026/0003` claim 3, `2026-0020` 20, `INV-77` none |
| `next(y)` | the number the next invoice or credit note of year `y` is given, and keeps: the lowest above nought that no entry of that year claims or has: `2026-0017` |
| `path(document)` | §2.5 |
| `balance(account, commodity, period)` | the sum of the postings, in that commodity and period, to the accounts under it; hledger computes the same (§1) |
| `value(account, period)` | in the company's currency: of an asset or a liability, its balances at the latest prices by the period's last day, where each commodity in it has one; else the sum of its postings' worths (§2.3). A profit and loss and a balance sheet are sums of these |
| `reversed(e)` | a standing `Reversal` names `e` |
| `standing(e)` | `e` is not reversed |
| `account(d)` | the debt's account: the one liability a bill's booking credits (I-B2), an invoice's receivable, the one account an external invoice debits (I-I5) |
| `owed(d)` | what the debt's entry put on `account(d)`: the credit, the total, or the debit |
| `paid(d)` | the sum, over standing payments of `d`, of what each took off `account(d)` |
| `open(d)` | nought if `d` is reversed, else `owed − paid` |
| `settled(d)` | `d` stands, and `open(d)` is nought, exactly: less than a unit shown open leaves it part paid |
| `cleared(p)` | some statement clears posting `p` |
| `whole(s)` | every posting to the statement's account, in its commodity, dated on or before it, is cleared by it or an earlier statement: its balance is then the account's, and hledger checks it too (§7.3) |
| `partner(e)` | of a bill or an external invoice, its `partner`; of an invoice, its `to`; of a plain entry, its link's partner; of a credit note, a payment or a reversal, that of the entry it names; else none |
| `customer(p)`, `supplier(p)` | an invoice, a bill, has `partner` p |
| `agreements(p)` | the agreements `p` is a party to |
| `active(a)` | `a`'s status is `Active` |
| `last_day(a)` | the earlier of the `until` of `a`'s version in force and the day its status ends it, where either is |
| `in_force(a, d)` | the last added of `a`'s versions whose `from` is on or before `d` (§2.9) |
| `under(a)` | the standing invoices, issued by abo or not, whose `agreement` is `a` |
| `owed_to(p, c)`, `owed_by(p, c)` | the sum of `open(d)` over the standing invoices, the standing bills, `d` in commodity `c` with `partner(d) = p` |

`reversed` and `standing` are defined by each other; since a reverser has a
greater id than what it reverses (I-E3), they are defined by induction on the
id, from the last entry down.

An invoice's number is counted as it is issued, and kept. Without external invoices, the
numbers of a year run 1, 2, 3, … with no gap and no repeat. Twelve invoices
written before abo, printed 2026-001 to 2026-012 and booked first, make
abo's first 2026-0013. One printed 2026-0020, booked later, leaves 20 out of
abo's series: abo goes on 13 to 19, then 21. A gap is left only where an
external invoice claims a number above abo's latest, and abo fills it as it
issues. An external invoice whose number claims none, `INV-77`, takes
nothing from abo's series. Nothing removes a number: undo does not take back
an invoice or a credit note abo issued (§5.3), and every external one, standing or
not, keeps what it claims from abo's.

Because a payment names one debt, `paid` and `open` are always known. The `?`
of today's Bills page cannot occur.

### 2.8 Configuration

`Config` is `abo.toml`: the company's name, address, tax number and currency,
and the date the books are closed through; the VAT method and its accounts;
the receivable, income, terms and VAT rate invoices are issued with; the
payable a bill paid when it came is owed on; and the payment options, by
id. Its invariants
are in §4.8. It is part of the state, so changing it is an operation like any
other (§5.2).

### 2.9 Partners and agreements

*Built 2026-11-04: the state, its rules, guarantees and operations, and
the commands and pages of §5.5.*

A **partner** is someone the company invoices or is billed by, pays or is
paid by, held so that what an invoice prints of them is said once:

```rust
struct Partner {
    lines:    Lines,   // their name, then their address, if given, as an invoice prints them
    tax_id:   Text,    // as an invoice prints it; empty where none is given
    employee:    bool, // one the company employs
    shareholder: bool, // one who holds shares in the company
}
```

A partner's name is all that is asked of them: an address or a tax number
is given where something prints it, and an employee's, which nothing
prints, may be left out. A partner has two marks, each a yes or a no: an
**employee** is a partner the company employs, a **shareholder** one who
holds shares in it, and each is listed apart, one who is both under each.
abo keeps no share register: how many shares, of which class, since when,
is the company's register's to say. Whether a partner is a
customer, a supplier or both is what names them: an invoice, a bill (§2.7).
A partner's **agreements** are those they are a party to, none or more: the
agreement holds its parties, and the partner's list is derived from them,
so it is held once.

An employee is **former** once they have agreements and every one has
ended before today: their contract terminated. It is derived, not held, and
the Partners page folds former employees into the employees' table, under
a heading of their own, shown by the table's toggle. An agreement is
**ended** once its last day is before today; ended agreements are folded
into the agreements' table likewise, and `abo agreement` counts them.

An `Id` is a-z, 0-9 and `-`, as a document's name: it is written in the
journal as a tag's value, which hledger ends at a comma, and typed on the
command line. An id is not changed, since invoices and bills name it and
they do not change. A partner's details are changed at any time; what an
invoice printed of them is in its content, and does not change with them. A
partner is removed only while nothing names them: an id removed and added
again would otherwise name another person on the first one's invoices and
bills.

An **agreement** is a contract between the company and one or more
partners, held as its parties, its status and the list of its versions. A
change to its terms adds a version; the versions before stay as they were,
the record of what was agreed when.

```rust
struct Agreement {
    parties:  Vec<Id>,           // the partners party to it, one or more, as given
    status:   Status,
    versions: Vec<Version>,      // in the order added; never changed
}

enum Status {
    Active,
    Terminated { on: Date },     // its last day
    /// Replaced by another agreement, which holds what it agreed from the day after.
    Subsumed { by: Id, on: Date },
}

struct Version {
    from:     Date,              // when it takes effect: any day
    until:    Option<Date>,      // the agreement's last day, if it ends
    template: Option<Fields>,    // what an invoice issued under it starts from
}
```

A version's number is its place in the list, from 1: `acme-hosting/2`. The
parties are the agreement's, not a version's: a contract with other partners
is another agreement. An agreement is a contract on record: it holds no
schedule, and nothing is due under it. What is paid or received under it —
a salary, a rent — is booked as any entry is; what the company invoices
under it is an invoice that names it (`agreement` in its content) and is to
one of its parties. An agreement posts nothing itself.

The **invoice template** is the invoice form's fields, by their names —
`items`, `reference`, `note`, `currency`, `vat_rate`, `vat_reason`,
`income`, `due_days` — none blank: an invoice issued under the agreement
starts from the template of the version in force on the day it is for,
and the person issuing it says what changes. It is a form's fields, not an invoice:
checked as any text is (I-C1), and for nothing it names, so a template
naming an account moved since is refused when an invoice is issued from
it (N15), as the form refuses one typed. It is corrected in a new version.

**Status.** An agreement is active until it is terminated, or subsumed by
another — a framework contract replacing the separate ones it gathers, a
renegotiation that starts afresh — on a day, its last. One not active stays
as it is: no version is added to it, and its status does not change but by
undo. What was done under it stays done, and it is kept as a record, with
its documents. `until` is what a version says of when the contract ends;
the status is what became of it. **The agreement's last day** is the
earlier of the two, where either is. It is **in force** on a day from its
first version's `from` through its last day.

**The version in force** on a day is the last added of those whose `from` is
on or before it. Two versions may have the same `from`: the later is in
force, and the earlier stays as the record of what it replaced — a mistake
corrected, or terms changed again before they took effect. To end an
agreement as its terms say is to add a version with an `until`; to end it
otherwise, to terminate it.

**The day an invoice is for** is its period's first day, if it has a
period, else its date. An invoice under an agreement is issued under the
version in force on that day, and holds which it is: November's, invoiced in arrears on 3 December, is
under November's terms, even if new terms began on 1 December. For the
same reason it may be dated after the agreement's last day; so may any
invoice under it (I-T4). One for a day before the first version is under
none.

**What was issued keeps its version**, its amounts with it, whatever version
is added after, and when it is reversed and made to stand again. A version may
take effect on a day already invoiced: the next invoice for such a day is
under it. As the day may be a slip, `abo agreement amend` and the agreement's
page then say which standing invoices are for that day or a later one, and
under which version they stay.

An agreement's documents — the contract, each amendment — are kept as bills'
documents are, each naming its version (§2.5).

### 2.10 Comments

A **comment** is a text a person wrote of one bill or one invoice:

```rust
struct Comment {
    of:   EntryId,         // a Bill, an Invoice or an External entry
    text: Lines,           // not empty; no U+A789 (§7.2)
    by:   Option<Writer>,  // name, email, gateway user if any, date
}
```

A comment's id is one more than the highest id held; the id of the last
comment taken out is therefore given again. Nothing but `uncomment` names a
comment, and only `comment` and `uncomment` change one; abo-web calls them.

Its **writer** is the name, email, gateway user and date of the log line
whose `comment` added it (§5.4), and is in that line's result, so undo, redo
and restore keep it. It is none only for a comment
of books from before the log that says none (§9).

A comment moves nothing and is not an entry. It is written in the journal,
under the entry it is on (§7.2), for whoever reads the journal; that entry's
text therefore changes when a comment on it is added or taken out, and only
then.

### 2.11 The hand journal

**The hand journal** is the file `journal/hand.journal`, the person's own:
entries they have typed and abo has not yet booked. abo never writes it,
commits it or takes it out; the state holds nothing of it. No journal
includes it and no report reads it: its entries count in nothing until abo
books them.

abo reads it alone, as hledger reads a journal (`hledger print -O json -f
journal/hand.journal`), and says, for each entry in the order of the
file, that it is booked already, the command that books it, or that no
command books it as typed. An amount with no commodity is in the company's
currency, as `abo post` reads one. An entry abo books has one date: one
with a second date, `=DATE`, or a posting's date, `; date:`, is said at its
line as not booked as typed. The hand journal is one file of entries: an
`include`, a periodic entry (`~`) and an auto posting rule (`=`) are each
said at their line as not taken, and read as empty lines.

Two lists of entries are **equal** where every entry of both is dated the
same day, the first of each has the same description, and their postings,
taken together, sum to the same amount and the same cost on each account,
in each commodity and each commodity of a cost; an account whose amounts
sum to nought counts as none. An entry typed is taken as hledger reads it,
an amount it leaves out written in, a unit cost as its total.

An entry typed is **booked already** where entries of abo's that stand
equal it: one entry, or a bill and the payment booked right after it, as
`abo bill` books a bill paid when it came (G-O13). Each entry of abo's is
taken for one entry typed at most, those above in the hand journal first:
two alike entries typed are booked already by two alike entries of abo's,
not by one.

The **command offered** for an entry not booked already is the first of
these whose operations, applied to the books after the commands offered
for the entries above it in the file and accepted as abo accepts a change (§5), book
entries equal to it:

- `abo bill` of its date, description and postings, then the same with
  `--again`;
- `abo post` of the same;
- `abo book-invoice` of the same, its number the entry's code,
  `2026-02-03 (2026-017) Sold`, where it has one;
- for each debt open on an account the entry posts to in the debt's
  commodity, of what the entry posts there: `abo pay` from each other
  account the entry names, at a cost of what that account posts where its
  commodity is not the debt's; and `abo write-off` to each.

It is written out whole, as the log writes a command (§5.4). Where the
entry names an account not declared, `abo account add` of each such
account is offered to run first, and the commands are tried after them.
Where no command of the list books entries equal to it, none is offered:
abo says that no command of abo's books it as typed, the rule broken by the
first command refused, `abo account add` among them, in that rule's own
words, and names, with no arguments, those whose operations were
accepted. So a payment typed is
offered `abo pay` only where it is described as `abo pay` describes it,
`Pay` and the bill's description, and posts to the debt's account as abo
keeps it, `Liabilities:Payable:EUR`. The person runs the commands, and
takes the entry out of the file.

An entry hledger cannot read is said at its line with hledger's reason, and
the rest is read without it: its lines, from its date line to the next
line at column 0, read as empty; a line in no entry, from itself. `abo check` and the pages say it
all, but it is no problem of the books (§8): it holds nothing up, and `abo
check` does not fail for it.

A **note**, a person's remark on an entry, an account or a period, may be
kept in the hand journal as a comment. abo reads none, and no one else
does. A note written into one of abo's files is a change abo did not make,
and goes when abo writes that file again (§8).

---

## 3. Guarantees

A **guarantee** is a property of the books that something reading them relies
on. The readers are hledger; the files on disk, the log and the hand
journal, and whoever reads them; the record of what each debt owes; an invoice and the customer who
received it; the bank statement; the reports and the periods closed; a bill's
document; a partner, an employee, and their agreements; the corporate documents; and whoever runs a command. The list below is closed: it is what
the books promise, and nothing else is promised.

Three rules tie it to the rest of this document:

- Every rule of §4 is there because a guarantee needs it, and the table says
  which. A rule no guarantee needs is removed.
- Every guarantee has the properties of §11 that test it, and the table names
  them; `every_guarantee_is_tested` checks that each property named exists
  and that every property is named. A property named `abo-web::name` is
  abo-web's, in its `tests/props.rs`, and abo-web's `every_web_guarantee_is_tested`
  checks it. A property no guarantee needs is removed.
- A new property is written when a new reader is added, with its guarantee —
  not otherwise.

A property that fails then means that the rules do not imply a guarantee, or
that the code does not keep the rules; it never means that a guarantee was
missing, because the list says what is guaranteed.

The guarantees are of the books: broken, the books contradict themselves or
lose something. The last table holds what is not: the messages abo gives, and
the checks that this document and its tests stay in step with the code. Their
tests stay, and a failure there is a defect in a message or in this document,
not in the books.

### hledger

| | Guarantee | Rules | Properties |
|---|---|---|---|
| G-H1 | hledger reads the journal without error, checking its accounts, commodities, balance, date order and balance assertions | I-A1, I-K0, I-K1, I-D1, I-E0, I-E1, I-E2, I-S3, §7 | `hledger_agrees` |
| G-H2 | hledger reads every entry, account, commodity and price exactly as abo holds it: date, description, tags, account, amount, cost | I-A0, I-K0, I-K3, I-D1, I-E0, §7 | `hledger_reads_entries_as_written`, `hledger_reads_declarations`, `hledger_reads_these_characters`, `any_text_the_rules_allow_survives`, `extremes_survive_hledger`, `prices_are_worked_out_as_hledger_does` |
| G-H3 | hledger's balance of every account, in every commodity, through any date, at any depth and at cost, is the model's | I-A2, I-E1, I-E2, I-E5 | `hledger_agrees`, `hledger_agrees_through_any_date`, `hledger_rolls_parents_up`, `at_cost_everything_sums_to_nought` |
| G-H4 | hledger checks every whole statement, every entry's balance and every account's declaration on its own, so that a fault in `check` shows as a disagreement | I-S3, §7.3 | `hledger_catches_what_check_catches` |
| G-H5 | The balance sheet comes out nil, on any day, and the parts of a period sum to it: each entry's worths sum to nought; an entry reverted at once leaves nothing | I-E1, I-E2 | `the_balance_sheet_comes_out_nil`, `a_reversal_is_worth_what_it_takes_back`, `hledger_sums_the_same_worths` |
| G-H6 | What is held or owed is worth what it cost until it is given out, by `company.cost_method` as it is set then: the earliest taken in first, or the same share of each lot; what it fetches more or less is booked in its entry, as an exchange gain or loss | I-E2, I-E5 | `exchanges_realise_by_the_cost_method`, `a_coin_spent_is_worth_its_price_and_costs_its_lot` |
| G-H7 | The books at the end of any day are books: every rule of amounts, of debts and of reversals holds of the entries dated that day or before | I-E5, I-P2, I-R1, I-R3, I-E3 | `the_books_of_every_day_are_books` |

### The files

| | Guarantee | Rules | Properties |
|---|---|---|---|
| G-F1 | abo's files say the state: each is what `render(replay(log))` writes; and what a change came to, put onto the books before it, gives the books after it | §1, §5.4, §7 | `a_result_gives_the_books_after` |
| G-F2 | A change to abo's files on disk, by hand or by git, changes no state, no report, no document and no change made after it: `abo check` notes it, at its file and line; abo writes the file again, by `abo restore` or with its next change, and keeps the edited one; restoring again changes nothing | §8 | `edits_are_noticed`, `restoring_is_idempotent` |
| G-F3 | The books are those of one commit, read from git: whatever the files on disk, git's index or the branch hold, the books are as abo left them, and a commit by hand that changes abo's files is kept as another branch | §5.4, §8 | `edits_are_noticed`, `a_broken_log_is_written_back` |
| G-F5 | Books holding a problem are read; while their state breaks a rule, the only change made is one that mends one and brings none, and none while one is I-K3's or I-D1's; `abo check` fails exactly while one is there, and every command it offers to mend them runs | §8 | `hand_edits_are_checked_and_restored`, `every_command_check_offers_runs` |
| G-F6 | What is booked does not depend on which abo reads it: replay applies no rule that rounds, chooses or counts, so a log gives every abo that reads its fields the same state, and the same amounts, numbers and files; a line a newer abo wrote is said so, and nothing is changed; what fresh books' `abo.toml` holds is frozen | §5.4, §7.5 | `abo_toml_keeps_its_format`, `old_logs_replay_as_made` |
| G-F8 | The hand journal is the person's: abo writes, commits and takes out nothing there, and no report reads it. For each entry abo says that its books hold it already, where entries of abo's equal it (§2.11), each taken for one entry typed at most; or the command that books it, offered only where the entries it books, applied to the books, equal the entry typed: its date, its description, and its postings by account, amount and cost; or that no command of abo's books it as typed, the rule the first command refused breaks said and the nearest named with no arguments | §2.11 | `the_hand_journal_is_the_persons`, `hand_entries_are_offered_their_command` |

### Debts

What is owed, debt by debt: read by the Bills and Invoices pages, by `pay`
and `write_off`, and by whoever reconciles the receivable and the payable
with the ledger. Broken, the ledger and the debts in it disagree.

| | Guarantee | Rules | Properties |
|---|---|---|---|
| G-D1 | For every debt, what it owes, what is paid and what is open are defined; what is open is between nought and what it owes, and nought once it is cancelled | I-B2, I-P1, I-P2, I-R1, I-R3, I-E3 | `open_lies_between_nought_and_owed`, `standing_and_paid_by_their_definitions` |
| G-D2 | On every account a debt is on, the balance is what the debts there have open | I-P3 | `open_debts_are_the_balances` |
| G-D3 | A debt is settled by payments and write-offs, through money accounts, and cancelled by its reversal or credit note, in no other way; what pays it is reverted before it is cancelled | I-P1, I-P2, I-R1, I-R3, N4 | `paying_what_is_open_settles`, `paying_in_parts_settles`, `writing_off_settles`, `crediting_cancels`, `payments_are_reverted_first`, `reverting_twice_restores`, `payments_move_through_money_accounts` |
| G-D4 | A debt books no exchange gain or loss: a bill, an invoice or an external invoice posting to the accounts exchange differences are booked to is refused, its costs offered as totals; a bill paid when it came books its exchange difference with its payment | N16, I-E1 | `a_debt_takes_no_exchange_posting` |

### An invoice, and its customer

| | Guarantee | Rules | Properties |
|---|---|---|---|
| G-I1 | An invoice's entry posts what the invoice says, its amounts rounded commercially | §2.4, §2.5 | `invoices_post_what_they_say`, `rounding_is_half_away_from_nought` |
| G-I2 | Within each year no number is given twice, by abo or claimed by an external invoice or credit note; abo's own take the lowest number free, so without external invoices they run 1, 2, 3, … in date order, without gap or repeat | I-I2, I-I7, §2.7 | `invoice_numbers_run_without_gaps`, `external_invoices_claim_numbers`, `an_invoice_written_elsewhere_is_booked_and_claims_its_number` |
| G-I3 | An invoice, once issued, never changes — its number, amounts and postings — whatever is configured, declared or booked after it; it is corrected by a credit note | I-K0, I-R1, §5.1 | `entries_never_change`, `invoices_are_credited_not_reverted` |
| G-I4 | An invoice is issued as the configuration and the declarations stand on its day | I-I1, I-C1, I-C2, I-K2, N3 | `issuing_follows_the_configuration` |

### The bank statement

| | Guarantee | Rules | Properties |
|---|---|---|---|
| G-S1 | A posting is cleared by one statement at most; a statement's balance is what it and the account's earlier ones clear, and a whole one is the account's balance | I-S2, I-S3 | `whole_statements_are_the_balance`, `clearing_everything_makes_a_statement_whole`, `unrecording_and_recording_again_restores` |
| G-S2 | A statement once recorded is not undermined: nothing is added before it that it would have shown, so a whole one stays whole | N7 | `statements_stay_whole` |
| G-S3 | What a statement shows is not reversed: an entry whose posting it clears is not reverted, so the books hold no movement the bank never made | N9 | `cleared_entries_are_not_reverted` |

### The reports, and periods closed

| | Guarantee | Rules | Properties |
|---|---|---|---|
| G-P1 | Nothing dated on or before `closed_through` changes, nor any figure of it, whatever is booked, set or declared since, but that a document no standing entry names may be taken out; and it never moves back | N2, N6 | `closed_periods_stay_closed`, `closed_dates_are_refused`, `what_is_booked_is_worth_the_same_ever_after`, `a_holding_moved_both_ways_takes_after_it_adds`; a_document_no_entry_books_leaves_a_closed_period, in the regression tests |
| G-P2 | Nothing is dated after the day it is added | N1 | `nothing_is_dated_after_today` |
| G-P4 | An invoice's income and VAT are in the company's currency, so VAT is reckoned in one currency; an account holds one commodity at a time, and reports show each in it and in the company's currency | I-E4, N12 | `an_invoice_is_booked_in_the_company_currency`, `an_account_holds_one_commodity_at_a_time` |
| G-P3 | VAT accounts are posted to only as the VAT method in force allows: input VAT by bills, output VAT by invoices, a flat rate's account by neither; each also by plain entries, and by reversals and credit notes, which undo what was booked under the method of its day; none by a payment or a write-off | N3, I-C3 | `vat_accounts_move_as_the_method_says` |

### A bill's document

| | Guarantee | Rules | Properties |
|---|---|---|---|
| G-B1 | Each document has a path of its own and is filed once; it keeps its entry, a bill, a plain entry or a credit, while the entry stands, and follows it when it is booked again | I-B1 | `document_paths_are_distinct`, `documents_alike_are_refused`, `documents_keep_their_bill`, `a_document_follows_its_bill`, `an_entry_booked_by_hand_takes_a_document` |
| G-B2 | A bill is not booked twice by mistake: one owing what a standing bill owes, within a week of it or under the same number of the supplier's, is booked only when said to be another; one under a standing bill's number of the supplier's, owing the same, never; one from a partner under a number of theirs a standing bill of theirs has, never, whatever either owes | N8 | `bills_alike_are_refused_unless_another` |
| G-B3 | What a bill says of itself besides its postings, the supplier's number, when it is due and who sent it, is read back as said, by abo and by hledger alike, and a due date is never before the bill | I-B3 | `hledger_reads_entries_as_written` |

### A partner, and their agreements

| | Guarantee | Rules | Properties |
|---|---|---|---|
| G-T1 | Whatever names a partner or an agreement — an invoice, a bill, an entry, an agreement, a document — names one there is; one is removed exactly when nothing names it, an agreement's own signed copies aside, which go with it | I-T1, I-T2 | `a_partner_is_removable_iff_unnamed`, `an_agreement_is_removable_iff_unnamed` |
| G-T2 | An agreement is kept as a record: a version once added never changes, and is not removed, nor is a document of one, but by undo, or with its agreement, removed while nothing else names it; one terminated or subsumed stays so and takes no new version, and no agreement is subsumed, through others, by itself | I-T3, I-T5, N11 | `versions_are_kept`, `ended_agreements_stay_ended` |
| G-T3 | An invoice under an agreement is to one of its parties, on any day; it is issued under the version in force on the day it is for, and stays under it, with its amounts | I-T4, I-T2, §2.9 | `invoices_under_an_agreement_are_to_its_parties`, `what_is_issued_keeps_its_version` |
| G-T4 | What a partner owes, and is owed, in each commodity, is what their debts have open | I-T2, I-P1 | `partners_owe_what_their_debts_have_open` |

### Comments

| | Guarantee | Rules | Properties |
|---|---|---|---|
| G-N1 | A comment is on a bill or an invoice, and is read back as written; no entry changes for one but in the comments written under it, and hledger reads none of its text as a tag | I-N1, §7 | `a_result_gives_the_books_after`, `entries_never_change`, `hledger_reads_entries_as_written` |
| G-N2 | Who wrote a comment, and when, is the writer and date of the log line that added it, through any undo, redo or restore since | §2.10, §5.4 | `comments_are_signed_by_their_line` |
| G-N3 | On the pages, a comment is taken out only by whoever wrote it, or by an admin: behind the gateway, by their user name, its `user:`; else by name and email both | §2.10 | `abo-web::comments_are_taken_out_by_their_author_or_an_admin` |

### Corporate documents

A *name* is a part of a path under `corporate/`: a text (§2) of at most 255
bytes, not empty, that a file can have on Linux, macOS and Windows alike
and git reads as no pattern: it holds no `/`, `\`, `<`, `>`, `:`, `"`, `|`,
`?`, `*`, `[`, `]` or newline, is no name Windows keeps for a device (`CON`,
`PRN`, `AUX`, `NUL`, `CONIN$`, `CONOUT$`, `COM0` to `COM9`, `LPT0` to
`LPT9`, and `COM¹` to `COM³`, `LPT¹` to `LPT³`, with any extension), does not begin with `.`
or with a mark that joins the character before it, and does not end with a space of any kind or a `.`. Within a directory no two
names are the same once their case is folded — `ß` as `ss`, `Σ`, `σ` and `ς`
as one — so that a copy of the books on a computer that ignores case keeps
every file; two such names are *twins*. A name is kept in NFC, `ä` one character as it is typed, not
`a` and a mark as a Mac writes it in a file's name; given either way, it
is one name, and finds a name committed by hand the other way. New books
open with five directories, `corporate::LAYOUT`: Articles of association,
Commercial register, Shareholder meetings, Board meetings and Share
register, each with its `.keep`, in the commit that opens them; books
opened before they did are replayed with them too. Which paths there are is the company's
choice, so what is guaranteed is only where abo writes, what each command
does, and that the books do not depend on the tree.

| | Guarantee | Rules | Properties |
|---|---|---|---|
| G-C1 | Every path abo writes under `corporate/` is `corporate/` and names, each checked as above, except the `.keep` files it writes; every name it gives is in NFC, and so is every name `mv` carries, though a directory committed by hand that it writes into keeps its spelling; nothing it is given — `..`, a leading `/`, a symbolic link, `.git`, a name git would read as a pattern, as `*` or `[a]` — makes it write, take out or commit any path but those it was given and their `.keep` | §10 | `corporate_paths_stay_inside` |
| G-C2 | `add` puts each file in the directory it is told, under the file's own name; `mkdir` makes a directory; `mv` moves files or directories with all they hold, into `to` if `to` is a directory, ends with `/`, or more than one is moved, else the one to the path `to`; `rm` takes out files or directories with all they hold; a directory needed and not there is made. Each is one commit, however many it is given. Nothing else changes: not the state, not any other file. Each refuses, changing nothing, a name taken or another the same once folded, but for a name renamed in other capitals; a path not there; a file where a directory is needed; a file not committed, a symbolic link, or a git repository of its own, where it would write or on the way there, or committed by hand where it would move or take out; `corporate/` itself moved or taken out; a `.keep` moved, or taken out but with its directory; a directory moved into itself; a symbolic link committed by hand moved, which `rm` takes out instead; a path given twice, or one moved with a directory it is in; a move that would make two names one. After each, every directory under `corporate/` holds `.keep`, in any capitals, one made by hand too, but for one with a name abo would not give, one with a twin, and one where a file not committed sits at its `.keep` | §10 | `corporate_commands_change_only_their_tree` |
| G-C3 | Whatever `corporate/` holds, the books read the same, with the same problems | §8, §10 | `the_books_do_not_read_corporate` |

### Whoever runs a command

| | Guarantee | Rules | Properties |
|---|---|---|---|
| G-O1 | An operation changes what it names, and nothing else; an entry once added never changes; the opposite of an operation gives back the books as they were | §5 | `each_operation_changes_only_its_part`, `balances_move_by_the_new_entry`, `entries_never_change`, `inverses_restore`, `setting_twice_is_setting_once`, `reverting_twice_restores` |
| G-O2 | Balances depend on the entries alone: not on the order they are booked in, nor on the names of the accounts — roles come from the configuration | I-C3, I-A0 | `the_order_of_entries_does_not_change_balances`, `names_mean_nothing` |
| G-O3 | A declaration is removed exactly when nothing uses it, an account's when it has no account under it too, and nothing is declared under an account posted to but its accounts in commodities | I-A1, I-A2 | `an_account_is_removable_iff_unused`, `a_commodity_is_removable_iff_unused`, `declaring_under_a_posted_account_is_refused` |
| G-O4 | A configuration key reads back as set; a key that names nothing is refused | I-C1, I-C2, I-C3, §5.2 | `a_key_set_reads_back`, `unknown_keys_are_refused` |
| G-O5 | Every command does what its operation does in the model: taken exactly when the model takes it; then the files say the model's state, with every document and PDF beside them; refused, with the rules the model names, in JSON and in words, and nothing written; undo as §5.3. What the commands show is the model's | §5 | `the_cli_is_the_model`, `refusals_in_words_name_their_rules`, `what_abo_shows_is_the_models`, `lists_show_what_the_books_hold`, `reports_read_the_books_as_the_model_does`, `a_key_set_reads_back_through_the_cli`, `company_changes_only_what_it_is_told`, `payment_options_follow_add_edit_remove`, `pay_takes_what_is_open_from_money`, `record_all_clears_everything`, `a_document_filed_for_a_bill_names_it` |
| G-O6 | Changes given at once, in one copy or several, are each made once at most, one after another, whatever is lost, late or repeated between a copy and its home; abo says of one that it is in the books, that it is not in them as last read, or that they cannot be read now, and each is so | §5.6, §5.8 | `changes_at_once_are_each_made`, `a_change_is_in_the_log_once_or_refused`, `a_change_unheard_waits_until_the_home_is_heard`, `a_change_given_before_anothers_stands_as_the_table_says`, `a_part_is_compared_by_its_value`; only_the_homes_log_says_whether_a_change_is_made, in the regression tests |
| G-O7 | `abo init`, and the form that asks its questions in the browser, open books that read with no problem, configured as told; or refuse and leave nothing behind | §2.8 | `init_opens_valid_books_or_nothing`, `abo-web::a_new_company_opens_like_init` |
| G-O8 | Every change abo makes is one line of the log, appended by its commit, whose message holds the line's command; a change of several operations, the one command that makes them all (§5.4). The command is written resolved, every default the CLI read from the books written out, a document named where it is filed (§5.4), so that the log's commands, run in order by the abo that wrote them, in an empty directory on any later day, each document read from the books or from the commit that filed it, make the same books, invoice PDFs aside: one made again is made at another moment, by whatever typst and fonts are there. One function writes an operation as its command, another reads a command back into operations, and reading what the first wrote gives the operation back | §5.4 | `the_log_makes_each_change_again`, `a_change_of_several_operations_is_one_line_of_the_log`, `each_commit_holds_its_line`, `commands_read_back_as_written`, `replay_gives_the_live_state`, `abo-web::the_web_is_the_model` |
| G-O9 | A report changes nothing in the books, wherever it is told to write: a PDF, or hledger's output file, goes outside them or is refused | §5 | `a_report_changes_nothing_in_the_books` |
| G-O11 | Every amount in a command's JSON is `{quantity, commodity}`: the number to its commodity's places, the commodity apart, and nothing of how to write it, which is the reader's to choose; what cannot be read as typed ends abo with 2, as a usage error | §5 | `amounts_in_json_are_quantity_and_commodity`, `an_unreadable_date_exits_2` |
| G-O12 | An id once given names that entry, or a gap, ever after: no operation and no undo gives it again, nor does a reset of HEAD, as the log on disk must extend abo's last commit's, nor another copy, as each change is made on the home's last commit and the home's log only grows (§8); an invoice or credit note issued is not undone | §2.3, §5.3, §8 | `ids_are_never_given_twice`, `issued_invoices_are_not_undone` |
| G-O10 | A refusal says what is wrong with what the operation was given, of the books before it: it names no entry that is not there yet, an invoice or a credit note by its number and never by its id, and quotes nothing as Rust's debug format does | §5 | `refusals_speak_of_the_books_before` |
| G-O13 | A bill's postings that credit one money account and no other credit but an expense or the payable (`Books::payable`: `bill.payable`, never what earlier bills were owed on), and debit neither, are read as a bill crediting the payable with all it owes and a payment of what the money account paid; the two, booked in turn, leave open what the liability was credited. Postings that move money in, debit a liability, or credit any other account are not read so. `abo bill`, and a form, given such postings book the two as one change, which one undo takes back; `abo bill --paid-on` dates the payment on that day, on or after the bill's (I-E3). Postings that credit two money accounts so are refused (I-B2) in words that say a bill is paid from one, and to book a payment from each | §4.3, §5 | `a_bill_paid_when_it_came`, `abo_bill_books_a_bill_paid_when_it_came`, `abo_bill_paid_on_dates_the_payment` |
| G-O14 | An account refused as not declared (I-A1) is said with the declared one likely meant, the same but for case, by its last part, or two letters off; one with accounts under it is said as such, and is nothing to declare; one declared with a part begun by a small letter, or with a space or `;`, is refused (I-A0), written as it should be, and books holding one from before stay as they are | §4.1, §5 | `an_account_misnamed` |
| G-O15 | An account holds one commodity at a time: an entry posting another commodity to one whose balance is not nought posts it to the account's account in that commodity, declared with it (N12), whatever operation adds it; a payment at a cost from an account holding the debt's own commodity and none of the cost's is refused; one empty, never used or emptied, takes any | §4.9, §5 | `an_account_holds_one_commodity_at_a_time`, `accounts_in_commodities_are_their_accounts_own` |
| G-O16 | Every command abo offers is complete, with no blank, and none is git's; the books take each, after those named before it, and the last is the command refused, as given or with values of it replaced, taken out or added, or leaves the problem it is offered for gone; a command refused still, for what the first refusal did not name, is shown with that refusal. None says for a person what is theirs to say. Every command abo names otherwise, in its help, reads as a command abo takes. No code reads a sentence abo wrote | §5.7 | `every_command_abo_suggests_reads`, `a_name_is_swapped_in_no_text`, `an_offer_is_taken_whole`, `an_offer_is_taken_whole_whatever_was_moved`, `no_sentence_is_read_back`, `the_model_names_no_command`; an_offer_says_nothing_for_the_person, in the regression tests |
| G-O18 | A setup abo refuses is said as what it is, and names no command: setting git up is git's; every command in the list of mends, abo's own, run where it is named, does what it is named for; no command of git's is typed in a sentence | §8 | `a_setup_refused_names_no_command`, `every_mend_mends`, `no_command_of_gits_is_typed_in_a_sentence` |
| G-O20 | Books move by a change, an opening, commits taken in or being brought forward, and in no other way: one function moves them, and one sends them | §5.8 | `the_books_move_in_one_place` |
| G-O21 | An account moved is the account it was: each change is taken or refused as in books where it kept its name, but for N12, and leaves every account and every debt at what it is there | N15, N3 | `a_move_changes_nothing_but_the_name` |
| G-O19 | A file abo writes is, whenever it is read, the old one whole or the new one whole; and once a change is made, abo says it is made, whatever fails after, and Ctrl-C ends nothing until it has but a wait for the home, of which abo then says that the home cannot be read now | §5 | `a_change_made_is_never_said_to_have_failed`, `a_program_that_ends_early_does_not_end_abo`; ctrl_c_is_not_heard_before_the_answer, in the regression tests; killed at each git command, in the regression tests |
| G-O17 | An account moved takes nothing new: an entry posting to it, or to its accounts in commodities, is refused, naming where it went, but on a debt's own account, by what follows that debt; a reversal posts where the account went; the old name is kept where entries name it, and says where it went | N15, I-A4, §5.1 | `moved_accounts_take_nothing_new` |

### Whoever uses the pages

The web pages read the books through the store and change them by the same
operations, each logged as the command that makes the same change.

| | Guarantee | Rules | Properties |
|---|---|---|---|
| G-W1 | A form does what its operation does in the model: taken exactly when the model takes it, and then the files say the model's state; refused, the page names the model's rules, and nothing changes. What a form is given is read by the functions that read the command line (`input`), and what it makes as several operations is read from its command (§5.4) | §5, §5.4 | `abo-web::the_web_is_the_model`, `a_document_is_filed_as_what_it_is_of`, `postings_as_hledger_writes_them` |
| G-W2 | Every page answers, whatever the books hold: none fails | §5 | `abo-web::every_page_answers` |
| G-W3 | A form sent twice is one change, abo-web started anew between the two or not: the change's id is the form's (§5.6) | §5.6 | `abo-web::a_form_sent_twice_changes_once`, `abo-web::a_form_sent_again_after_a_restart_is_made_once` |
| G-W4 | A post from another site changes nothing | §5 | `abo-web::cross_site_posts_are_refused` |
| G-W5 | A form is a change given on the books its page showed, named by their commit: it is made only where that is the books' commit as it comes; else it is refused, and shown again as filled in, on the books as they are (§5.6). While the books' home cannot be read, no form can be sent, and one that comes is not processed (§8) | §5.6 | `abo-web::every_form_names_the_books_it_shows`, `abo-web::a_form_on_what_has_changed_since_makes_nothing`, `abo-web::pages_read_the_home_and_forms_write_to_it` |
| G-W6 | Every figure on a page is abo's: a line of a report, or worked out by `figures`, and equal to what hledger gives of the same journal; abo-web adds up nothing | §5 | `the_figures_are_hledgers`, `abo-web::the_web_adds_up_nothing` |
| G-W7 | A page says of a refusal what abo does, the ways out of it too, each as the page that does it; and it offers a button for a command only where abo would take that command; a notice that a change is made is abo's answer (`Store::answer`), as the command line gives it, but for the commit, and is given only where abo says it is made | §5.7 | `abo-web::a_refusal_says_abos_ways_out`; abo-web's the_bills_page_offers_what_abo_takes, in its regression tests |

### Messages, and checks of this document

Not guarantees of the books: broken, a message is less use, or this document
and the code have drifted apart; the books are as they were.

| | What | Rules | Tests |
|---|---|---|---|
| M-1 | Each problem abo reports names a file that is there, and a line of it that is there where it names one | §8 | `problems_name_lines_that_are_there` |
| M-2 | Every refusal names a rule this document defines | §4 | `refusals_name_a_rule` |
| M-3 | Every rule this document defines is checked in the model's code | §4 | `every_rule_is_checked` |
| M-4 | Every test a row of §3 names exists, and every test is named by a row | §3 | `every_guarantee_is_tested` |
| M-5 | Refusing is not all the rules do: of the steps plans draw, a third or more are taken | §4 | `enough_is_taken` |
| M-6 | Whatever abo is given, it answers: done, refused in words, or a usage message — never a panic | §5 | `no_argument_makes_abo_panic` |
| M-7 | An error the code goes on past says beside it why that is safe | §5 | `no_error_is_ignored_unsaid` |

### What the list leaves out

- **G-F4, G-F7 and G-N4 are gone** with what they guaranteed: tidying,
  reading `abo.toml` back, and notes kept inside abo's files (§8).
- **Five tests served no guarantee:** `rendered_text_is_tidy`,
  `amounts_are_written_to_their_places`, `the_journal_is_in_order`,
  `the_files_are_exactly_the_states` and `canonical_text` tested §7's
  description of the text, which no reader relies on beyond G-F1 and G-H1.
  They are removed.
- Every number the books hold or compute is exact — no overflow, and no
  rounding but where §2.5 says — is not a guarantee of its own: it is what
  G-H2, G-I1 and G-I3 need, and I-K0, I-K3 and I-D1 are its rules.

---

## 4. Invariants

The invariants and conditions below are the rules that imply the guarantees
of §3; each is there because a guarantee needs it, and §3 says which. Each is
checked in one place, `check`, on the state an operation produces and on the
state replay gives (§5.4).

Each is numbered so that tests and refusals can name it. An invariant is a
property of the state alone, and says that an input is well formed, that a
check agrees or that outcomes fit one another (§1). Rules that also need the day a change is made, or today's
configuration, are conditions on the change, in §4.9. Numbers once used are
not reused: those missing below were rules about a value now derived, or, N10,
about one now kept.

### 4.1 Accounts and commodities

- **I-A0** Every declared account's segments are as §2.2 says, and its first
  names a class. The refusal offers a name so written: `assets:petty cash` as
  `Assets:PettyCash`.
- **I-A1** Every account and every commodity that an entry, a statement, a
  price, an invoice or the configuration names is declared.
- **I-A2** Postings go to leaves alone: every account an entry posts to, a
  statement is of, or the configuration names for postings is a `leaf`,
  an account with no account under it but its accounts in commodities,
  `A:C` for `C` declared. Declaring any other account under one of those
  breaks it, and is refused; to split an account, its balance is moved by
  an entry to new accounts beside it.
- **I-A3** A commodity is a part of an account's name only as its last
  part, `A:C`, with `A` declared: `A`'s account in `C`. Every posting to it
  and every statement of it is in `C`. So `Assets:Wallet:BTC` is declared
  with `Assets:Wallet`, `Assets:BTC:Cold` is not declared, and a commodity
  is not declared while an account named after it holds another.
- **I-A4** An account moved (§5.1) names where it went: another account
  of its class, declared, with none under it but its accounts in
  commodities, and not moved itself. So the account it names is not taken
  out, nor is one declared under it, while the mark stands. So its successor takes postings, and a
  move of that successor carries the mark on with it.
- **I-K0** A commodity is three or more capital letters, A to Z, or a
  currency's sign alone, such as `$` or `€`, with 0 to 8
  places — BTC's eight. With the 12 digits I-K3 allows before the point, an
  amount has 20 digits at most, of the 28 an exact decimal holds: a sum of
  fewer than 10^8 amounts then has 28 at most, and is exact.
- **I-K1** No amount, cost, statement balance or price has more than 8
  digits after the point, whatever its commodity's places, so that the sums
  of I-K0 stay exact: one yen is worth 0.0061 EUR. abo holds every number
  as it was given and rounds none; a commodity's places say only how its
  amounts are shown (§7.4). What abo works out itself, rather than is
  given, is worked out to the commodity's places: an invoice's lines and
  VAT, as printed (G-I1); the worth of a posting (§2.3); a credit's share of
  the debt's VAT; and the amount of a
  posting typed without one, to the places of the amounts typed in its
  commodity where those are more (§2.3). An amount times a price, where no
  places of a commodity bound it, is rounded to 8 places (`model::times`),
  wherever abo works one out.
- **I-K2** A price is above nought, and in another commodity than its own.
- **I-K3** Every number the state holds — an amount, a cost, a price, a
  statement's balance, an invoice line's quantity and unit price — is below
  10^12 in magnitude, and every VAT rate is 0 to 100 percent. Within these
  and I-K0, every sum the books take is exact, and every product an invoice
  takes fits.
  Checked first, and alone: the rest computes with these numbers. So while
  the books hold one, no change is made, not even one that takes out
  another. No operation makes one.
- **I-D1** Every date is in the years 1 to 9999, which the files write as four
  digits and hledger reads. Checked first, and alone, with I-K3.

### 4.2 Entries

- **I-E0** Every description is not empty, and every character in it one
  hledger reads as written where it stands (§2.3).
- **I-E1** Every entry has two postings or more, and its worths sum to nought,
  exactly. What is typed balances as typed (§2.3), or is refused so.
- **I-E2** A posting in another commodity than the company's has a cost in the
  company's, and no other posting has one; it has the amount's sign, or is
  nought: a share of a lot too small for a cent, or of a debt whose parts
  before took all its worth. A cost typed is never nought, nor is what a
  payment from money (N4) is given as paid.
- **I-E3** An entry that names another names one with a smaller id, and is
  dated on or after it.
- **I-E4** An invoice or a credit note posts to its income and VAT accounts
  in the company's currency, and an invoice is owed in its own commodity at
  the price it keeps, so that VAT is reckoned in one currency.
- **I-E5** On every day, a holding's lots are all on its side of nought, and
  one whose quantity is nought has no worth (§2.3): no asset holds less than
  nought of another commodity than the company's, and no liability or debt
  more; and no entry takes a lot that is not there on its day.

### 4.3 Bills

- **I-B1** A document's name and extension are well formed, and no two
  documents have one path — which takes two of one issuer and day whose hashes
  share their first 32 bits. Its `of`, when an entry, names a bill or
  `Plain` entry, or a credit, dated as the document, and no two documents name the same
  entry; when a version, one the agreement has (I-T2). A credit is held as a
  write-off: a `Payment` whose second posting, what takes it off its debt,
  is to income or an expense, as no payment from money is (N4); one that
  takes back no VAT is held as what is never paid is, and takes a
  document alike, though `write_off` files one with a credit alone.
- **I-B2** A bill's booking credits exactly one liability account.
- **I-B3** A bill's number of the supplier's is one line, trimmed, with nothing
  hidden and no comma — hledger ends a tag's value at a comma — and its due
  date, if it has one, is on or after its own.

### 4.4 Invoices

- **I-I1** An invoice has a line or more, each saying what it is for, a total
  above nought, a customer named on the first line,
  and a due date on or after its own; its period, if it has one, ends on
  or after the day it begins. It books output VAT only when it charges
  VAT, and VAT it charges comes to more than nought once rounded to the
  commodity's places; its receivable is an asset, its income an income account,
  its output VAT a liability. An exempt invoice says why. Its total does not come to nought at its home price. A home price is above nought and in
  another commodity. The total it keeps is its net and its VAT, and each of its
  lines has an amount. A credit note's `of` is an invoice.
- **I-I2** Within a year, invoices and credit notes abo issued are dated in
  the order of their ids, so their numbers follow their dates. External
  invoices are dated as they were written.
- **I-I5** An external invoice debits exactly one account, with what the
  customer owes: the configured receivable or an account under it
  (`Assets:Receivable:Acme`, or one in a commodity by N12). So no money
  account is a debt's account, which I-P3 would close to every other
  posting. A condition on the change (§4.9), since it reads the
  configuration.
- **I-I6** An external invoice's number, and its credit note's, is one
  line, trimmed, not empty, with nothing hidden and no comma; no two
  standing external invoices have the same number, compared by their
  letters and digits in lower case; its due date, if it has one, is on or
  after its own. Among standing ones only, so that one reversed and booked
  again keeps its number. Only the reversal of an external invoice prints a
  number, and not the number of the invoice it reverses.
- **I-I7** No number of a year is taken twice: a number claimed by a
  standing external invoice or by an external credit note is claimed by no
  other, and is no number abo gave. Since abo takes the lowest number free,
  only booking an external invoice or credit note can break it.

### 4.5 Payments

- **I-P1** A standing payment names a debt that stands, and has exactly one
  posting to the debt's account: in the debt's commodity, taking something
  off it. Paid in another commodity, that posting carries the cost. Where a
  payment stands and its debt does not, the later of the two, the payment or
  the debt's reversal, is at fault: the payment by this rule, the reversal by
  I-R3.
- **I-P2** `paid(d) ≤ owed(d)`, at every debt that stands, and at the end of
  every day: the postings on a debt to its account, of the entries dated
  that day or before, never sum to less than nought owed. A payment reverted
  is owed again from the reversal's day on, so what pays it again is dated
  then or later.
- **I-P3** An account a debt is on — `account(d)` of any debt `d` that
  stands; one whose debts are all reverted takes plain entries again — and,
  before any debt is, the configured receivable and payable and their
  accounts in a commodity, is posted to only by a debt's own posting there,
  by a payment's posting to its debt's account, and by their reversals; a
  plain entry reversed moves nothing there with its reversal, and does not
  count. An entry has at most one posting to such an account. So on each of them, the balance is what the debts there have open
  — what Bills and Invoices show open and the books agree. What was owed
  before abo — an opening balance — goes to a leaf of its own, beside the
  receivable, such as `Assets:OpeningReceivable`, which no debt is on, and is
  paid off there by plain entries.

  This was N5, a condition on `post`: it looked only at the debts there were
  when the entry was posted, so an entry to the receivable before the first
  invoice passed it, and the balance and what is open disagreed from the
  first invoice on. The property test of §11 found it.

### 4.6 Reversals

- **I-R1** An entry is reversed by at most one standing entry, at the end of
  every day: a reversal reverted stands until the day it is reverted on, so
  what reverses its entry again is dated then or later. An invoice abo
  issued is reversed by a credit note alone, and an external invoice, as a
  bill, by a reversal alone — it is corrected by a credit note, DESIGN
  M3 — and a credit note by nothing.
- **I-R3** An entry is not reversed while another standing entry, other than
  its reversal, names it. So a bill's booking is not reverted, nor an invoice
  credited, while a payment of it stands: the payment is reverted first.

### 4.7 Statements

- **I-S2** A statement clears postings that exist, to its account, in its
  commodity, dated on or before it, and cleared by no other statement.
- **I-S3** A statement's balance is the sum of the postings it and the
  account's earlier statements, in its commodity, clear.

### 4.8 Configuration

- **I-C1** The company has a name; no text in the configuration holds a hidden
  character.
- **I-C2** Payment option ids are well formed; each option has what its kind
  needs (DESIGN, A4), and nothing another kind has — a cash option no IBAN — and an IBAN or BIC that is valid, in its canonical form,
  if given. No two options pay to the same IBAN, or to the same wallet on the
  same network.
- **I-C3** Every account the configuration names is of its kind: money arrives
  in an asset, the receivable is an asset, income is income, input VAT is an
  asset, a payment option's account neither the receivable nor input VAT
  nor under either, output and flat-rate VAT are liabilities, the payable is a
  liability, and not an account in a commodity, since it owes in one for
  each under it; neither the receivable nor the payable is a VAT account,
  nor under or above one, as plain entries post to those (I-P3), and no
  VAT account is an account a standing debt is owed on, nor beside one;
  and none
  is an account moved (§5.1), as the settings
  follow a move. A flat rate is above nought; terms and the VAT rate are
  not below it.

### 4.9 Conditions on a change

These hold of each change when it is made, not of the state: they need the
day it is made, or the configuration in force then, and the state remembers
neither for an entry made long ago.

The days N1 and N2 are asked of are read off the two states, whatever the
operation: the day of each entry, statement, price and document the new
state holds and the old does not, or holds otherwise; and for N2 the day of
each the new state holds no more. An agreement's document has none for N2.

- **N1** No entry, statement, document or price is dated after the day it is
  added. `closed_through` is set to no day after the day it is set, unless
  the operation says that such a day is meant (`--after-today`): until that
  day is past, N2 refuses every entry.
- **N2** On or before `closed_through`, no entry is added, no statement
  recorded or removed, no bill's document filed, none that a standing entry
  names taken out, and no price added or removed. A document no standing entry
  names may be taken out: no figure is of it. It may then be filed again on an
  open day, and booked there. `company.currency` is not changed once an entry is
  booked: every worth is in it (§2.3). An agreement's document changes no figure of a period,
  so a contract signed in a period closed is filed when it is scanned.
- **N3** VAT accounts, and their accounts in a commodity (I-A3), are posted
  to only as the VAT method allows (DESIGN §6):
  a bill posts nothing to output VAT, nor, under a flat rate, to the flat
  rate's account; a payment or a write-off posts nothing to any VAT account —
  the VAT was booked with the debt, and writing a bill off to input VAT would
  change what is reclaimed — but a write-off as a credit, which takes back
  the VAT the debt booked, in proportion to what it credits of the debt's
  total: a price reduced reduces its VAT. A VAT posting's share is its
  amount times what the credits of the debt credit, this one with those
  before it, over the debt's total, worked out to its commodity's places
  (I-K1), less what those before took back. Each takes the lots the debt put
  in first (§2.3), and what the credit writes off to `to` is what the debt and
  the VAT leave, so it realises nothing.
  A credit goes to no account exchange differences are booked to (N16).
  An invoice books output VAT as the method in force says, which `invoice`
  does by construction.
- **N4** `pay` moves the money through a money account: an asset, not the
  receivable, not input VAT, nor its account in a commodity. `write_off` moves none: it writes an invoice off
  to an expense account, and a bill to an income account, or against an
  expense account the bill posts to, or the one that account was since moved
  to (§5.1), taking back the cost it was booked to.
  A credit, `write_off` with `credit`, on an invoice or an external invoice
  may also go to an income account: a price reduced takes income down. A
  debt never paid, written off without `credit`, goes to an expense.
- **N5** is now I-P3.
- **N6** `closed_through` only moves forward: a period closed stays closed.
- **N7** No entry is added with a posting to an account, in a commodity,
  dated on or before a statement of that account in that commodity. What a
  statement shows stays shown: a whole statement stays whole, and its
  assertion stays written.
- **N9** An entry is not reverted while a statement clears a posting of it:
  the statement shows that the money moved as booked, so the opposite would
  book a movement that never was. What was wrong is corrected on the other
  side, by an entry of its own — an expense moved to the right period — or
  the statement is taken out first, if it was wrong.
- **N8** A bill is not added that owes what a standing bill owes — the same
  amount, in the same commodity, on the same account — dated within 7 days
  of it either side, unless the operation says it is another (`again`). How
  either is split among expenses does not tell two bills apart, nor a day or
  two between the date on it and the day it came: what is owed does. A bill
  that comes monthly, for the same amount, is a month apart. Nor is a bill
  added that owes what a standing bill owes under the same number of the
  supplier's, whatever the dates of the two, and whether or not the
  operation says it is another: a supplier numbers each bill once, so it is
  that bill. Two numbers are the same when their letters and digits are,
  in lower case: `OW-1042`, `ow 1042` and `OW1042` are one number, as a
  supplier's number is copied by hand and its marks with it; one with
  neither letters nor digits is the same as none. Where both bills name the same partner, the number alone says
  so, whatever either owes; where they name two, their numbers say nothing
  of each other.
- **N11** An agreement not active stays as it is: no version is added to it,
  and its status does not change (§2.9).
- **N12** An account holds one commodity at a time, that of its latest
  posting, and reports show it in that commodity. A posting to it in
  another goes as §2.2 says: to its account in that commodity,
  `Assets:Bank:CHF`, declared with the entry, while it holds another: so the
  bank's account in the company's currency never holds a foreign amount no
  bank would show, and an expense in dollars is an account of dollars.
  Emptied, an account takes another commodity itself. A statement of an
  account in a commodity is of the account that holds it. One named after a
  commodity, under another, `Assets:Wise:USD`, holds that one alone, empty
  or not (I-A3). No entry, dated back, leaves an account holding two
  commodities on a later day where it held one. A payment
  at a cost from an account holding the debt's own commodity, and none of
  the cost's, itself or in its account for it, is refused: the cost is what
  is amiss. A debt is owed on an
  account of its own for its commodity, under the one named:
  `Assets:Receivable:EUR`, `Assets:Receivable:USD`,
  `Liabilities:Payable:USD`, which the invoice or the bill declares, so
  that debts in several commodities are open at once; the one named holds
  nothing itself, and abo.toml naming the receivable is no use of it (I-A2).
  Named without its commodity, the account is given it: by a bill's debt,
  and, for any posting, as above.
  Books that owed on the one named itself before keep doing so in the
  company's currency, and owe in another beside it, `Assets:ReceivableUSD`:
  an account posted to has none under it (I-A2).
- **N13** is now I-A0: one rule, of an account held and of one declared.
- **N14** No amount is booked in another commodity than the company's whose
  worth nothing says (§2.3): the refusal names the price wanted, `abo price
  add`, by its day. A price is taken out whatever was settled by it: what was
  settled stays.

- **N15** Nothing new is booked to an account moved (§5.1), nor to its
  accounts in commodities: an entry, a bill, an invoice, a payment from it
  or a write-off to it is refused, naming the account it was moved to.
  A reversal and a credit note of an entry made before the move post where
  the account went, so that the old one stays at nought from the move on.
  A debt is owed on its own account, whatever was moved since: what pays it,
  takes a payment of it back or reverses it posts there. None of these is
  dated before the old account's last posting, the move's. A move is not
  reverted: both its postings would be to one account. Nor do the
  settings name one: they follow a move, and are not set back. So the old
  name, kept where entries name it, takes no new figure by mistake: a
  template, a habit, a script naming it.

- **N16** A debt — a bill, an invoice, an external invoice — posts
  nothing to an account abo books exchange differences to,
  `Income:ExchangeGains` or `Expenses:ExchangeLosses`, nor to their
  accounts in a commodity: it moves no money when it is booked, and an
  exchange difference arises when it is paid, which its payment books. The
  refusal offers the costs as totals instead. A bill paid when it
  came moves money, and may take one: typed with its money account in the
  company's currency, the rest in one other commodity at costs in the
  company's currency, it is booked as a bill owing that commodity at what
  the rest cost, and a payment of it at what was paid, which books the
  difference as any payment does (G-O13).

The conditions hold of every operation but `undo`, which takes back the last
one and makes no change of its own: a period closed by mistake is reopened by
undo, while nothing has happened since.

### 4.10 Partners and agreements

- **I-T1** Partner and agreement ids are well formed: one or more of a-z, 0-9
  and `-`; and no agreement's is `index`, which `contracts/index` is. A partner is named on their first line, and their tax number, if
  any, is one line.
- **I-T2** What names a partner or an agreement names one there is: a bill's
  partner, an invoice's `to` and `agreement`, a plain entry's link's partner
  and agreement, an agreement's parties, the
  agreement one is subsumed by, a document's version, the version an invoice is
  under.
- **I-T3** An agreement has a party or more, none twice, and a version or
  more. A version's `from` is on or after the `from` of the version added
  before it, and its `until`, if it has one, on or after its `from`. An
  ended agreement's day is on or after the day before its first version's
  `from`. A version's invoice template holds nothing I-C1 refuses in a
  text, and no field but the invoice form's.
- **I-T4** An invoice under an agreement is to one of its parties, on any
  day: the agreement's period limits no invoice, as one may come before its
  first version's `from` or after its last day. A plain entry linked to
  an agreement and a partner names one of its parties; on any day, as a
  salary is paid after the contract ends.
- **I-T5** An agreement is not subsumed by itself, nor by one subsumed,
  through others, by it.

### 4.11 Comments

- **I-N1** A comment is on a debt;
  its text is not blank, holds nothing hidden but newlines, no U+A789, which the journal
  writes for a colon (§7.2), and at most 10 000 characters, so that its
  command fits in its line of the log and its commit's message (§5.4).

---

## 5. Operations

Each operation is `op(m, args) → m'`, defined when its preconditions hold.
`apply` builds `m'`, then checks the invariants on it (`check`) and the
conditions on the change, before anything is written; if one fails, the
operation is refused with its number and nothing is written. Most
preconditions are therefore not listed: they are the invariants. The few that
are not — the debt paid is a debt, the statement removed exists — refuse as
`OP`.

What breaks a rule is found once, as data: `broken(m)` is the faults of a
state, each a rule's number and the values that break it, with no sentence.
One function, `said`, writes a fault out, and has a case for each kind of
fault: of books read, as they are; of an operation refused, of what it was
given and of the books before it — `the postings sum to 1.00 EUR, not
nought`, not `entry 17 does not balance`; `only 100.00 EUR is open on bill 19
(Hosting)`, not `19 is paid more than it owes`. So the reason said is the
reason found. The faults of an operation are those of the books after it that
the books before it have not, compared as data; of them, those that only
follow from another are left out: a commodity removed while in use is not
also said to have too few places for every amount in it. Never are all of
them left out. A condition (§4.9) is asked of changes alone, and is said
where it is asked.

| Operation | Adds or changes |
|---|---|
| `post(date, description, postings, link)` | a `Plain` entry; with an agreement and no partner, the partner is its party, if it has one alone |
| `file(bytes, date, issuer, for)` | a `Document`, by the bytes' hash; `for`, when given, a bill or a `Plain` entry, an agreement's version, or an external invoice or its credit note, it is the document of: that one's dated as its entry and named after its number |
| `unfile(document)` | removes a `Document` that names no standing bill and no version: one filed by mistake, or a reverted bill's |
| `bill(document, description, postings)` | a bill, its partner, when given, among what it says besides; `document`, when given — filed already, naming no bill or a reversed one — now names it |
| `invoice(customer, lines, rate, …)` | an invoice issued, with its content and its PDF's hash; `to`, `agreement` and `period`, when given, in its content, and the customer and their tax number, when not given, copied from the partner `to` names; the accounts, terms, payment options and, in another commodity, the price, as configured and declared now. `rate`, when not given: nought to a customer whose tax number names another country than the company's does (a country's code, then a digit, or `ATU`, `CHE`); the configured rate otherwise, whatever commodity the invoice is in, which says nothing of where the customer is |
| `credit(invoice, note)` | a `Reversal` of the invoice, with the credit note issued and its PDF; refused if `invoice` is no invoice abo issued |
| `pay(debt, date, amount, from, cost)` | a `Payment` entry, from a money account; `cost`, what was paid, when in another commodity |
| `write_off(debt, date, to, amount?, credit)` | a `Payment` entry of `amount`, or of what is open, from the account `to`: what is never paid; or, `credit`, a credit a supplier or the company gives against the debt, which takes back the VAT the debt booked in proportion, input VAT on a bill and output VAT on an invoice, as that VAT was booked, and the rest from `to`; `document`, when given, the credit note, filed with it as a bill's is |
| `revert(entry, date, number?, document?)` | a `Reversal` entry; of an external invoice, its credit note's printed number and PDF, when given, the PDF filed with it |
| `external(date, description, number, postings, more, document?)` | an external invoice, what is owed on an account of its own for its commodity under the one named (N12); `document`, when given, filed with it and naming it; with an agreement and no partner, the partner is its party, if it has one alone |
| `record(account, commodity, date, balance, postings)` | a `Statement` clearing those postings |
| `unrecord(account, commodity)` | removes the latest statement of the account in the commodity; an earlier one cannot go, since later ones count what it cleared (I-S3) |
| `config_set(key, value)`, `config_unset(key)` | `config` (§5.2) |
| `company(name?, address?, country?, tax_id?)` | the company's details given, trimmed; a payment option held in its old name is held in its new one |
| `option_add(id, option)` | a payment option, in its canonical form (an IBAN in groups of four, a BIC in capitals, lines without blank ones), and the account it names, declared if it is not, as `init` declares it; refused if the id is taken |
| `option_edit(id, new_id?, change)` | the option `id`, renamed `new_id`, with each field `change` gives, and its account declared as `option_add` does; another kind keeps only what every kind has, a label or account that was the old kind's default becoming the new one's; refused if `id` names none or `new_id` is taken |
| `option_remove(id)` | the option `id`; refused if it names none |
| `account_add(account)`, `account_remove(account)` | `accounts`; a removal is refused while the account is in use: an entry posts to it, a statement is of it, or the configuration names it |
| `commodity_add(commodity, places)`, `commodity_remove(commodity)` | `commodities`; a removal is refused while an amount, a price, a statement or the configuration is in it |
| `price_add(date, commodity, amount)`, `price_remove(date, commodity)` | `prices` |
| `partner_add(id, lines, tax_id, employee)` | a `Partner`; refused if the id is taken |
| `partner_edit(id, name?, address?, tax_id?, employee?)` | the partner's details given, each by itself: `lines` is the name, then the address; no invoice changes |
| `partner_remove(id)` | the partner, while nothing names them (I-T2) |
| `agreement_add(id, parties, version)` | an active `Agreement` of one version, its template without the fields left blank, and none if none is left; refused if the id is taken |
| `amend(agreement, version)` | a version, added after the agreement's last |
| `agreement_end(id, status)` | the agreement's status: terminated, or subsumed by another, on a day |
| `agreement_remove(id)` | an agreement nothing names but its own signed copies, and those with it: one added by mistake |
| `comment(entry, text)` | a `Comment` on the bill or invoice `entry`: a carriage return a newline, a tab four spaces, each line without the spaces it ends with, and no blank line first or last |
| `uncomment(id)` | removes comment `id` |
| `undo()` | the state before the last operation (§5.3) |

`abo restore` is no operation: it changes no state (§8).

No operation changes an entry once added, nor an agreement's version. Every
one adds something; removes a document that names no bill, an account's
latest statement, or a partner or agreement nothing names; links a document
to its bill; removes a comment; or changes the configuration, the
declarations, a partner's details or an agreement's status.

A command that changes the books is made at one instant: before it, the
books are as they were; from it on, the change is made. The instant is:

- in books that are their own home (§8), the one in which git moves abo's
  last commit (§5.4) to the change's commit. The books' branch is moved with
  it, and is read afterwards: where it is not there, it is moved there as the
  working files are written;
- in a clone, the one in which the home takes that commit (§8);
- for `abo init`, and books opened from a file, the one in which the
  directory `.git`, made whole in `.abo-new-<number>/` beside where it goes,
  is renamed into place.

Up to the instant a command writes in git's store, in `.abo/`, and in files
of its own in `.git`: no file of the books on disk, no branch, and not git's
index. So an abo stopped before it leaves nothing to take back. From the
instant on, the working files are written out (§8), which decides nothing.
An abo stopped while it writes them leaves `refs/abo/shown`, the commit
whose files are on disk, behind abo's last commit; in a clone, HEAD behind the home's.
The next abo that holds the books writes them.
Files of abo's own that a stopped abo leaves in `.git` are taken out by the
next that holds the books (`repo::lock`), as one abo at a time does. Where a
git that is not abo's holds git's index, the files on disk are written and
the index is not: abo says so, and the next change writes it.

**Every file abo writes** is written beside its place, whole, and renamed
into it, by one function: the books' files, git's index (`abo-index` or
`abo-staging` in `.git`), the hook of a home, a PDF where the person names
it. So a write stopped half way leaves the old file.

**After the instant** nothing is a failure of the change. What abo then
reads or writes, to word its answer or to end the change, can fail; abo says
that the change is made, and then what failed. From the commit of the change
(§5.6, step 3) until abo has printed its answer, Ctrl-C and the signals a
terminal or a shutdown sends stop neither abo nor the git that moves the books.
One that comes while abo waits there for the books' home ends that wait: the
home is then one that cannot be read now (§5.6), and abo says so, and ends.
abo-web sent one while it makes a change stops once that change is answered.
 The tests kill abo at each git
command of a change, before it and after it, and look at what the next abo
finds (each `…_is_killed_whole`, in `tests/regressions.rs`); a command of git that
only reads leaves the same before it and after it, and is killed before it.

**A read** is a page abo-web shows, from reading the books to the page
made. It holds the books' lock shared (`repo::read_hold`), so that no change
is made while it reads; a change waits for it, and it waits for a change. git
runs with `GIT_OPTIONAL_LOCKS=0`: `git status` takes `.git/index.lock` only
to save a later git work, and held by a read it would make a change fail.

What this does not cover: a file edited by hand and saved between abo's
reading it and its writing it is lost, and not kept aside; and git's own files
damaged by the machine stopping, which `git fsck` finds and abo does not
mend.

### 5.1 Declarations

Accounts, commodities and prices are declared by commands, as payment options
are, and listed and removed the same way:

```
abo account   add <Account>                list   remove <Account>
abo account   move [--date=<date>] <from> <to>
abo commodity add <CODE> <places>          list   remove <CODE>
abo price     add <date> <CODE> <amount>   list   remove <date> <CODE>
```

In the browser, one page lists the accounts, as their paths nest them, each
with its balance; the commodities; and the prices, each with Add and Remove.
An account dragged onto another of its class is moved under it, once the
rearrangement is confirmed: a move each, in the order made. What each refuses is what the invariants refuse:

| Refused | Because |
|---|---|
| `account add Foo:Bar` | its first segment names no class (I-A0) |
| `account add Assets:Bank:Cash` while `Assets:Bank` holds postings | postings go to leaves alone (I-A2) |
| `account remove` of one an entry, a statement or the configuration names | I-A1 |
| `commodity add eur 2` | three or more capital letters (I-K0) |
| `commodity remove` of one in use | I-A1 |
| `price add` or `price remove` dated on or before `closed_through` | N2 |
| `account move` of a class, into another class, or under itself | a balance says what its class is |
| `account move` onto an account that holds a balance | the two would be one; onto one at nought, such as the name it had before, it goes |
| `account move` of an account a standing debt is owed on | a payment takes off the debt's own account |
| `account move` dated before a posting to the account or one under it | the move carries the balance on its day, and the old account is at nought from then |
| `account move` of an account in a commodity alone, `Assets:Bank:EUR` | it is its account's, and moves with it |
| `account move` of an account moved already | it went where its mark says; that one moves on; but what it holds again, a debt's whose payment was taken back, is moved to where it went |
| `revert` of a move | a reversal posts where the account went, so nothing would move; it is moved back by a move |
| `account move` of `Income:ExchangeGains` or `Expenses:ExchangeLosses` | abo books exchange differences to them by name |
| `account move` onto its own name | there is nothing to move |
| `account move` of an account above both its account in a commodity, which stays, and others | it would stay too, marked moved to one that takes no postings (I-A4); each account under it moves by itself |

There is no edit, and no rename in place. An account's name is in every
posting to it, and entries never change; a commodity's places are in every
amount written in it. So an account that holds postings keeps its name, and a
commodity in use keeps its places; one not yet used is removed and added
again. `account move from to` is the move by an entry: `from` and every
account under it are declared under `to` in their stead, one entry dated
`date` moves each balance there, and the configuration names the new
accounts; each old one stays where an entry or a statement names it, at
nought, or above its account in a commodity that stays, and is taken out
where nothing does. One that stays is retired: `moved` holds where it went,
its declaration says so, `account Income:Consulting  ; moved:
Income:Advisory`, which hledger reads as the account's tag, and nothing
new is booked to it (N15). A mark that names an account moved on follows
it (I-A4), and an account moved stays where it is when the one above it
moves. What one holds again — a debt's own account, a payment of it taken
back and made again — is moved to where it went, by `account move` to that name. Moved back to, a name is in use again. An account
of income, expenses or equity in another commodity moves at what its postings
are worth, so that what each year made is as it was: in one posting, or,
where that has not the sign of the amount (I-E2), what was debited and what
was credited apart. Moves
made before abo kept `moved` are not in it, and those names are not
retired. Earlier periods and statements
keep the old names. A price removed changes no invoice:
each holds the price it used.

### 5.2 Configuration

The configuration is read and changed as `git config` does it, by keys named
as in `abo.toml`:

```
abo config list
abo config get   <key>
abo config set   <key> <value>
abo config unset <key>
```

`company.closed_through` closes a period (N6). The command, and the page, that
sets it lists the documents dated in the period and not booked yet, and
closes it all the same; `company.cost_method`, `fifo`
(the default) or `average`, says which lots an entry added from then on takes
(§2.3), and changes nothing booked. An asset left holding less than nought of
a commodity, more given out than it held, is warned of.

The profit and loss is the sum of the worths of income and expenses over the
period, which is hledger's `-B`; exchange gains and losses are lines of it,
by the accounts they are booked to. The balance sheet is the same sum of every
account through the day, with what is held or owed at the latest price, where
it has one. The difference between that and its worth is one line of equity,
exchange differences not realised, with each commodity's part under it. It is
a question about the day asked for, and is never booked.

`vat.input`,
`invoice.terms_days` and the like set what they name; each payment option is
keys of its own, `payment.<id>.iban`. Each key has a shape, from
`abo.toml`'s schema, and its value is read as that shape and nothing else: a
key that names a table — `vat`, `payment.<id>` — takes
its keys together, `{ … }`, for what cannot change one key at a time, such as
the VAT method and its accounts; `invoice.terms_days` takes a whole number;
every other key takes text, an address beginning with `{` as well:

```
abo config set vat '{ method = "flat", rate = "6.5", account = "Liabilities:VAT" }'
```

Every change is checked by I-C1 to I-C3 and the invariants they bear on, and
refused with the number of the one it would break; a key that names nothing,
or a value not of its key's shape, is refused. `abo company` and `abo
payment-options` stay, to ask what they need as questions; each answer is a
`config_set`.

### 5.3 Undo

Undo restores the state before the last operation, and is defined only while
that operation is the last: undo of anything older is not an operation. An
older mistake is taken back with `revert`, which adds the opposite and
removes nothing, as bookkeeping does it. In the model, undo is a function of
the states after and before the last operation, `undo(after, before)`:

- It is `before`, but that the ids `after` gave stay given: an entry the
  operation added leaves a gap where it was, so its id is never given again.
- It is not defined where the operation issued an invoice or a credit note:
  one issued may be with the customer already, and is cancelled by a credit
  note (F5), not taken back. An external invoice, or its credit note, abo
  did not send: undo takes it back, and, being the last operation, no
  invoice abo issued came after it.

`abo undo` takes back the last change of the books it is given on, whoever
made it: as any command, it is read on the home's last commit, fetched first
(§5.6). It is then a change like another, whose operation names the one it
takes back, by its id, and is defined only where that is the last: given
twice, or made as another change reaches the home, it takes back nothing else.
A page's undo form is given on the books its page showed; refused as they
changed, it is shown again with the change that is last now, which it takes
back if it is sent.

In the books, it appends the line `abo undo <id>` to the log, whose result
takes `after`, the state the line above it left, to `undo(after, before)`,
where `before` is the state before that line. The line above may
itself be an undo: undo of an undo is redo of what it took back, allowed
while nothing has happened since.

abo then writes its files from the state so replayed, and every other file
the change taken back wrote — a document, a PDF, a file under `corporate/`
— as the commit before that change holds it.
So undo is defined while the books' commit (§8) appended the log's last line,
and that line alone. It is refused where it would write over a file that is
not abo's and holds a change not committed. `abo restore` makes no commit
(§8), so an undo after one takes back the same change as before it.

### 5.4 The log

The log is the file `abo.log` at the books' root. Each change abo makes
appends one line at its end, in the commit that makes the change; no line is
changed or taken out after. A line is ten fields, separated by tabs:

| Field | What it holds |
|---|---|
| date | the commit's author date, `2026-11-04T09:12:05+01:00` |
| name | the commit's author's name |
| email | the commit's author's email |
| user | the gateway's user, where the change came through it; else empty |
| before | the first 16 hex digits of the SHA-256 of the line above, without its newline; `-` on the first line |
| file | the SHA-256 of the one file the line writes beside the state — a document filed, an invoice's or a credit note's PDF — else empty |
| id | the change's id (§5.6) |
| command | the command, as `command::shell` writes it, a newline in a word written `\n`: what was asked |
| what | what the change did, as its commit's subject says it |
| result | what the change came to, as JSON on one line |

**The state as an object.** `obj(m)` is the state `m` written as one JSON
object. Each map of §2.1 is an object under its name, by its keys; each set,
an object by its members, each with the value `{}`; each number a string in
its shortest form, so that −3 and −3.00 are written alike; a gap, and a field
with no value, is left out. No value is `null`.

**The difference** of objects `a` and `b`, `diff(a, b)`, is the object that
holds, for each name `k`: `null`, where `a` has `k` and `b` has not;
`diff(a.k, b.k)`, where both are objects and they differ; `b.k`, where `b` has
`k`, and `a` has not or has another value there, one of the two being no
object; and nothing, where they are equal. `patch(a, d)` is the JSON merge
patch of RFC 7396, and as no value is `null`,

    patch(a, diff(a, b)) = b        for all a, b.

**The result** of a change that takes the books from `m` to `n` is
`diff(obj(m), obj(n))`. So the first line's, from books that are `{}`, is the
whole state; that of a command under `corporate/` (§10) is `{}`; that of a
comment holds who wrote it; and that of several operations made as one change
is one difference.

**Replay.** With `r₁ … rₖ` the results of a log's lines, in order,

    obj(replay(log)) = patch(… patch(patch({}, r₁), r₂) …, rₖ).

The rules that round, choose and count, which give the outcomes of §1, are
private to the module that applies an operation, so no other code can call
them, replay, `check`, the pages and the reports among it: the compiler
refuses it. What wants such a value before it is booked, a preview or a form,
applies the operation and reads the state it gives. Two are not private, as
they say what would be and not what is booked: the number the next invoice
takes, and the version of an agreement in force on a day.

The invariants are checked once, on the state replay ends with (§8).

A line written before entries said which of their postings are VAT, and which
payments are credits, says neither. Replay says both, as it puts the line
onto the state: `vat` by its definition (§2.3), from the settings of the state
that line leaves; `credit`, where the line's command is `write-off` with
`--credit`, or a posting is VAT.

**The command is written resolved**: every value the operation took that
the CLI or a form read from the books or the day — a date, a default, a
template's field, a partner's address, a price, an answer to a question —
is written out in it, a document named by the path it is filed at. So the
command makes the same change on any later day, on the same state. It is kept
for a person, who reads what was asked; for the commit's message; and for a
change that waits, which is made again from it on other books (§5.6), where it
has another result. Replay does not read it. The values `apply` takes
from the books where the operation names none are written into it by one
function, `filled(op, m)`: `apply` makes `filled(op, m)`, and the command
written is of `filled(op, m)`. A name,
email or user that holds a tab or a newline is refused, as no line could
hold it.

**The `before` field** makes the lines a hash chain: a line that now follows
another line than the one it was written after — taken in from another
copy, moved, or below one changed or taken out, its result too — does not hold
the hash of the line above it. abo commits no log out of its chain, so a commit that
holds one is not abo's (§8).

**The commit.** Every commit abo makes appends one line to the log; its
message is a subject, a blank line, and the command of that line, the same
text; then the gateway's user, where there is one, as git's trailer
`Gateway-User:`. One function writes an operation as its command, another as
its commit's subject; both the line and the message are written from the one
value, and a property checks that they agree (`each_commit_holds_its_line`).
Before the commit is made, the line's command is read back and applied to the
books before it, and its result is put onto them; where either gives other
books than the change, nothing is made, and abo says that it is a bug in abo.

**A commit of abo's** is one whose message holds, as a line of its own, the
command of the last line of the log its tree holds, and whose log holds its
hash chain. Every commit abo makes is one. So are the commits of `abo
restore` by an abo before this one, whose messages name that line.

**abo's last commit** is defined in books that are their own home (§8): the
commit abo made last in them, or one after it that §8 takes in, recorded as
`refs/abo/last`, in `.git` alone. Where none is recorded, as in a clone just
made its own home, it is the last commit of abo's from HEAD back, along
first parents, or HEAD where a home would take HEAD after that one (§8). A
clone has the home's last commit in its place, and records none.

**Its cost.** abo puts the results of the whole log together for each command:
time linear in its lines, and one `check`. Less is read where `.abo/` holds
`obj` of the state a first part of the log gives, and of the one before that
part's last line, by the SHA-256 of that part: then the lines after it are put
onto it. No rule is in it, so it is the same whichever abo wrote it. It is
working state, never committed, and not read where it does not match.

A line is about 490 bytes long, of which its result is 300, measured on 2 000
changes: bills, payments, entries, invoices and comments. Without `what` and
the result the log would be 2.6 times shorter, and 1.5 times as git compresses
it.

Two or three operations may be made as one change: each applied to the
state the one before leaves, each checked as if alone, none made if any is
refused. The change is one commit and one line of the log, the one command
that makes it all, with one result, and an undo of it
takes back all. The operations are `ops(command)`, read from the command by
one function. The command line and a form write the
command, and neither makes the operations itself:

- a bill paid when it came (G-O13), the `bill` and the `pay` of what the
  money account paid, dated as the bill or `--paid-on`, logged with the
  money account's posting as given and `--paid-on`;
- a bill filed with its document, the browser's **File and book it** or
  `abo bill --scan <file> --issuer <name>`, the `file` and the `bill` that
  names it, logged with `--scan` naming the document where it is filed;
- both, the `file`, the `bill` and the `pay`;
- an agreement added or amended with its signed copy, or added in place
  of another (§5.5): the `agreement_add` or `amend`, the `file` of its
  copy and the `agreement_end` of the one replaced, logged as `abo
  agreement add` or `amend` with `--scan` naming the copy where it is
  filed, `--signed` its date, and `--replaces`;
- several accounts moved, an `account_move` of each in turn, logged as `abo
  account move` with each pair of names.

### 5.5 Partners and agreements

Partners and agreements are kept by commands, as declarations are:

```
abo partner   [list [--former]]
              add <id> [--name --address... --tax-id --employee[=yes|no] --shareholder[=yes|no]]
              edit <id> [--name --address... --tax-id --employee[=yes|no] --shareholder[=yes|no]]
              remove <id>
abo agreement [list [--ended]]   show <id>   remove <id>
abo agreement add <id> --partner=<id>... --from=<date> [--until=<date>]
                       [--template=<field>=<value>... | --template-from=<invoice>]
                       [--scan=<file> [--signed=<date>]] [--replaces=<id>]
abo agreement amend <id> --from=<date> ...  [--no-template] [--scan=<file> [--signed=<date>]]
abo agreement terminate <id> [--until=<date>]  subsume <id> --by=<id> [--until=<date>]
abo file    --for=<id>/<n> ... <file>
abo bill    --partner=<id> ...
abo invoice --partner=<id> [--agreement=<id>] [--period=<from>..<to>] ...
abo invoice --like=<number> ...
```

`partner add` and `edit`, given no flags, ask for the name, then the
address and the tax number, either of which may be left blank. `amend`
takes what `add` takes, and what it is not given it keeps from the version
in force on its `--from`: `--until=` given empty ends none, and
`--no-template` keeps no invoice template. `--partner` is given once for
each party. `--template=<field>=<value>` sets a field of the invoice
template, and again for the same field adds a line to it; `<field>=` alone
clears it. `--template-from` fills the template from an issued invoice's
content, as **Issue again** fills the form. `invoice --like` fills the
invoice as **Issue again** fills the form: to its partner as their details
are now, or to its customer as printed, under its agreement; what else is
given is taken over it. `terminate` and `subsume` end it on the day they
are run, unless `--on` says another. `abo file --for` names a bill by its
id, or an agreement's version as `<id>/<n>`. `add` and `amend` given
`--scan` file it as the new version's signed copy, dated `--signed` or
else `--from`; `add --replaces=<old>` subsumes `<old>` by the new one, its
last day the day before the new one's `--from`. What one command does is
one change, logged as that one command (§5.4). An invoice issued under an
agreement takes what it is not given from the invoice template of the
version in force on the day it is for, its `--period`'s first or else its
date; logged, what was left blank is written out
blank, so that run again it does not take the template's. An invoice
issued with `--partner` is logged with the customer and tax number it
copied, written out: run again after the partner's address has changed, it
issues the same invoice (G-O8).

In the browser, **Partners** lists each partner with what they owe and are
owed, their invoices, bills and agreements, the employees apart, former
employees folded into their table, ended agreements likewise, and the shareholders apart, one who is also an
employee in both tables; an agreement's page, its parties, status, the
invoices issued under it, its versions with their templates and signed
copies (each to download, or to upload where none is filed), and its forms:
amend, end, remove. **Invoice** a party, from the agreement's page, opens
the invoice form under it, filled in from the template of the version in
force today. Each invoice has **Issue again**, the form filled in from it.

---

### 5.6 A change

**Words** are a list of texts: a command's name, then its flags and arguments,
as a shell would hand them over.

    read(words, m₀, day, file) → o₁ … oₙ, or a refusal

is the one function that gives operations. `m₀` is the books the change is
given on, `day` today, `file` the bytes of the file the words name, if they
name one. What the words leave out, `read` takes from `m₀` and `day`: the
date, of the document or else today; the amount open; the account paid from; a
template's field; a partner's address.

- A command's words are what was typed. The answer to a question is a word
  added to them.
- A form's words are its fields, each the flag of its name. A field the form
  shows and the person left blank is the flag with nothing after it,
  `--reference=`; a field the form does not show is no word. A flag with
  nothing after it means that the agreement's value is not used: the field
  takes its usual default, and is empty where it has none. An invoice's terms,
  its VAT rate and its customer's tax number have one; its reference has none.
- A logged line's words are `command(o, m)`, which leave out nothing. So `read`
  takes nothing from `day`: `read(command(o, m), m, day, file) = o` for every
  day. A line for which that fails is not committed (§5.4).

A change is made by `Store::make(words, file)`, and by no other function: no
function of the library takes an operation to be made. So code that builds one
of its own, in a page say, has nothing to give it to, and does not compile.

A **change** is a triple `c = (id, op, m₀)`:

- `id`, 128 bits drawn at random, once: by a command as it is read, by a
  page for each form it shows;
- `op`, an operation, or several made as one (§5.4), written resolved: each
  value not typed is read from `m₀`, and a field given the value it has in
  `m₀` is left out;
- `m₀`, the **books it is given on**: for a command, those of the books'
  commit as the command is read, in a clone the home's last commit, fetched
  first; for a form, those its page showed, named by the commit the form
  carries.

`c` **applies** to books `m` where

1. the log of `m` holds no line of `id`;
2. `op` is defined on `m`; and
3. for a form, `m` is `m₀`: the commit the form carries is the books' commit.
   A command is given on no books a person saw, and has no such condition.

It then gives `op(m)`, and its line, with its `id`, is the log's next. The id
of an entry, the number of an invoice and its PDF are functions of `m`, made
as the change is applied, and no part of `c`.

Where 1 fails, the change is **made**: the log says so, and what it holds
beside the id is compared with `op`: another operation under the id is
refused. Where 2 fails, the change is refused with the operation's own
violations. Where 3 fails, the form is refused, as the books changed after its
page was shown, and abo-web shows it again as it was filled in, on the books
as they are, to be sent again (§8). What a teammate changed is not compared
part by part: any change refuses the form.

What became of `c` is settled as it ends, and said from that: one made on
other books than it was given on is named by the entry and the number it has
there.

What follows, with no rule of its own:

| Given | What the definition gives |
|---|---|
| A form sent twice | 1 fails the second time: made, and one line |
| A form sent again with other fields | 1 fails and `op` differs: refused |
| `abo undo` after a teammate's change | `m₀` is the home's last commit, and the teammate's change its last: that is taken back |
| `abo undo`, a teammate's change made between its fetch and its push | `op` names the change that was last, which is not the last of `m`: 2 fails |
| The name of a partner set by one command, the address by another | `op` holds what was typed alone: both are made |
| A form, after any change since its page was shown | 3 fails: refused, and shown again as filled in, on the books as they are |
| `abo write-off 4`, a teammate's 40.00 of 100.00 paid just before | `m₀` is the home's last commit: 60.00 is written off |
| `abo pay 4` of 100.00, 40.00 paid by a teammate in between | more than is open: 2 fails (I-P1) |
| One address set by two commands | both are made, the later last |

A value to be read from `m₀` that is not there, what is open on a bill not
booked, refuses the change before it is one.

**Making it.** A change is made by the copy it was given in, and by no other.
Books have one **home** (§8): the repository itself, or the bare one a clone
follows. Let `t` be the home's last commit, as abo reads it, or none where it
cannot be read. To make `c`:

1. Read `t`. Where it cannot be read, abo says so, and `c` is neither made
   nor kept.
2. Where the log of `t` holds `id`, `c` is made, and ends. Where a commit of
   `c` on `t` is recorded already, go to 4 with it: it is not judged again.
   Where `c` does not apply to `t`, it is refused, and ends.
3. Commit `op(t)` on `t`'s commit. In a clone, record the commit as
   `refs/abo/sent`.
4. Hand git the commit, to move the home's branch from `t` to it.
5. Read the home's last commit again, `t'`, whatever git said:
   - the log of `t'` holds `id`: `c` is made, and ends;
   - it does not, and `t'` is another commit than `t`: go to 2 with `t'`;
   - it does not, and `t'` is `t`: `c` is not in the books. Go to 4, a few
     times; then, in a clone, `c` **waits**, and in books that are their own
     home it ends;
   - `t'` cannot be read: `c` **waits**.

abo says one of three things of a change: that it is in the books; that it is
not in them, as they were last read; that the books cannot be read now. What
git said may be shown beside it, as git's words, for whoever runs the server.

A change that waits is kept in `refs/abo/sent`: `id` and `op` are the last
line of that commit's log, the files it brings are in its tree, and its
parent is the commit it was made on. The next command that
changes the books, and the next page abo-web makes, takes the waiting change
through the steps above before anything else, says what became of it, and goes
on with its own. abo writes `refs/abo/sent`, and takes it out, only where it
holds what abo read there before: a git that runs late changes no record a
later command made. A command is refused while one waits, and is said to be
neither made nor kept. No one is asked to give a command again to make a
change that waits, and abo says so as it starts to wait: given again, it is
another change, with another id.

**Giving it up.** `abo give-up` looks for `id` in the log of the books as last
read: read now where the home can be read, else as last fetched. Where that
log holds it, the change is made, and abo says so. Where it does not, abo drops
the record of the change, so that it no longer tries to make it, and says what
the change is, that it was not in the books when they were last read, and
that abo no longer tries to make it. It does not say that it is not made. Where the home's log holds the
`id` later, the change is made, and is shown as any other.

**It is made once at most.** The home's branch only moves forward (§8), from a
commit to one after it. A commit of `c` on `t` can become the branch only
while the branch is at `t`. If one does, every later `t` has `id` in its log,
and 2 ends `c`. If the branch has moved on without it, that commit never
becomes the branch, however late it arrives. So of all the commits made for
`c`, one at most is in the home's history; and a refusal by 2 is final, as it
comes before any commit of `c`, or where the branch has moved from where that
commit was made.

**Stopped.** In books that are their own home a change never waits: abo
stopped before the instant of §5 has not made it. In a clone, stopped before
its commit is recorded, the same; stopped after, the change waits. A change
that waits is not withdrawn, as it may be in the home's log already: it is
made, and then undone.

`abo check` says whether a change waits, and makes nothing.

### 5.7 A refusal, and what abo offers

A **rule** is a triple `(code, needs, broken)`:

- `needs`, the set of rules it presumes;
- `broken(c)`, whether the change `c` breaks it: whether the state `op(m)` has
  a fault of it that `m` has not, or, for a condition (§4.9), whether `c`
  fails it.

A rule is **judged** of `c` where `c` breaks none of `needs`. `c` is refused
with the rules that are judged and broken, and with no others.

`needs` has no cycle: the rules are one table, `RULES`, in which each comes
after those it needs, or abo does not compile. So `c` is refused if and only
if it breaks a rule: of those it breaks, the first in the table needs none of
the others, and is judged. Every rule needs I-D1 and I-K3, without which
nothing is computed; the others that need any are:

| Rule | Needs |
|---|---|
| I-A0, I-K1, I-E4 | I-A1 |
| I-A2 | I-A3 |
| I-I1 | I-T2 |
| I-E0, I-E1, I-P2 | I-I1 |
| I-P1 | N4 |
| I-E2 | I-I1, I-P1 |
| I-B2 | I-A0, I-A1, I-A2, I-E1 |
| I-I5 | N16 |
| I-P3 | I-A1, I-B2, N4, N16 |
| I-E3 | N2 |
| I-I2 | N2, I-E3 |
| N12 | I-A1, I-A3, I-E4 |
| N14 | I-E4 |
| N7 | N9 |

An operation that is not defined on `m` (§5) has no state `op(m)` to judge, and
is refused as that alone, by `OP`. Books as they are read are not a change:
`abo check` lists every fault they have.

A **refusal** of `op` on `m` is a list of pairs: a rule, by its number, and
the values that break it, as data — accounts, amounts, dates, entries by id.
Its sentence is written from the pair, and names no command. No code reads a
sentence abo wrote: what depends on why something was refused, or on what is
wrong in the books, is told from the data. (What git and hledger say is read:
they give no data. A page may shorten abo's words to show them, as the Log
does; nothing abo does or offers turns on that.)

An **offer** is a list of commands `o₁ … oₙ`, with no blank in any, such that
each but the last is defined on the books the one before leaves, the first on
`m`; `oₙ` is so too, or is refused there by rules of which the refusal named
none, and is then shown with that refusal; and `oₙ` is

- for a refusal, the command refused, as given, or with fields of it
  replaced, taken out or added: an account in a field that holds an account,
  a commodity in one that holds a commodity. What a person typed as text is in
  neither, and no offer changes it: `texts(op)` is every text, id and hash an
  operation holds, written with every field of every operation named, and a
  name is replaced in a word of the command only where the command then makes
  another operation of the same `texts`;
- for a problem (§8), any command, after which the problem is gone.

An offer mends a slip, and says nothing for the person:

- No offer holds a flag by which a person confirms something: that a bill is
  another just like one booked (`--again`), that a day after today is meant
  (`--after-today`). What is to be confirmed is *wanted*, below, and the
  refusal names what it is about: the bill booked already.
- An offer takes something out of the books, a statement say, only for a rule
  the refusal names.

So the rent booked already and typed again with a slip in an account is
offered with the slip mended, and shown with N8 and the bill it is like; and
so whether or not another offer is taken, declaring the account as typed say:
an offer refused still is shown beside those taken, and none is left out for
one taken.

It is shown as `command(m, oᵢ)`, the function that writes the log's lines, with
every value the command took by default; led by `--dir` where the person named
the books so; and with a document at the path it was read from, as the books
that refused it do not hold it. So what is shown is what was tried, for the
same books. abo offers no command of git's (§8).

A rule may name candidates, from its values. Each is applied, in memory, and
only an offer, so defined, is shown: `oₙ` too where a value is replaced, and
`o₁ … oₙ₋₁`, "first", where it is the command as given. Where no candidate is an
offer, the refusal is said alone, with its rule. Its sentence holds no
command, with its words, that changes the books: such a command is a
candidate.

| Refused | Shown after it |
|---|---|
| a posting to `Expenses:Genral` | the command with `Expenses:General` |
| a posting in USD to an account holding EUR | `abo account add Assets:Bank:USD`, first |
| `abo revert` of an entry a statement shows | `abo unrecord …`, first, where the statement is not in a closed period; else nothing |
| a posting in a commodity not declared | nothing to run: its number of places is known to the person alone |

Where something is **wanted** that only the person knows, the refusal says
what: a value of one type, `Wanted`, which the rule's values give.

The offers and what is wanted are worked out once, in abo. The command line
writes an offer as commands, and what is wanted with the help that takes it,
`abo commodity add --help`; a page writes an offer as the page that does each
command, and what is wanted as the field that takes it. Each is written by a
function with a case for every operation and for every `Wanted`, so a way out
added to a rule is said by both.

### 5.8 What moves the books and is no change

The books' commit of a copy (§8) moves in four ways, and in no other. Each is
a function of what git holds as it starts, and moves it at one instant,
together with the references that say what it did.

1. **A change** (§5.6) appends one line to the log.
2. **An opening** gives books their first log: `abo init`, and
   the books a file holds, taken in by books that are their own home. It is
   made where the books are their own home, and so is never sent and never
   waits. Where a log is there already it is refused, so it is made once.
   (A file taken in by books that hold a log already is their log with lines
   after it: it moves the branch forward, or is refused.)
3. **Taking in**: in books that are their own home, commits made by hand on
   top of abo's last commit that change none of abo's files are the books'
   from the next command on, and abo's last commit is the last of them (§8).
4. **Bringing forward** moves a clone's books' commit to its home's last
   commit, of which it is an ancestor, as a fetch does. It makes no commit.

Each of these may be followed by writing the working files out (§8), which
moves the branch a person sees: in a clone its HEAD, from a commit below the
books' to the books'; in books that are their own home, a branch moved by
hand, back.

In the home, `abo receive` judges what git is about to take and moves nothing:
git moves the branch. `abo receive --install` writes the hook, then
git's settings; run again, it changes nothing.

**What becomes of a commit that waits.** Let `w` be the commit recorded as
waiting, and let the home be read, its branch at `t`. One of these holds:

- The log of `t` holds the `id` of `w`: the change is made.
- `w`'s parent is `t`: `w` is handed to git again. The branch is then at `w`,
  or has moved, or is still at `t`, and `w` waits on, until it is given up.
- Else the branch never comes to `w`, as it only moves forward. Where `w`
  appends one line, the line is read back as the change it is, which applies
  to `t` or does not (§5.6). Where it appends none, `w` is a restoration by
  an abo before this one, and is dropped. Where its parent's log is no
  beginning of `t`'s, or its line does not read, `w` is no change that abo can
  make on `t`, and is dropped and said not to be in the books.

---

## 7. The files abo writes

### 7.1 Files

```
abo.log                      # the log (§5.4): the state is its replay
abo.toml                     # the configuration, written by render
journal/main.journal         # includes accounts.journal, then each year, in order; then, when the last id given is a gap, `; next id: N`
journal/accounts.journal     # declarations, written by render
journal/2026.journal         # the year's entries and statements
journal/hand.journal         # the person's own entries, not yet booked; abo never writes it, no report reads it (§2.11)
invoices/2026/2026-0017.json # invoice 2026-0017's content and its PDF's hash, written by render
invoices/2026/2026-0017.pdf  # made at issue, kept as made
bills/2026/…                 # bills' and plain entries' documents, kept as they came; known by their hash
bills/index                  # every such document: its hash, path and entry, written by render
invoices/2026/2026-05-15-2026-001-1a2b3c4d.pdf  # an external invoice's PDF, kept as it came
invoices/index               # every external invoice's or its credit note's PDF: its hash, path and entry, written by render
partners.toml                # partners, written by render
contracts/acme-hosting.toml  # an agreement: its parties, status and versions, written by render
contracts/acme-hosting/…     # an agreement's documents, kept as they came; known by their hash
contracts/index              # every agreement's document: its hash, path and version, written by render
templates/…                  # the company's, not the model's (§10)
corporate/…                  # the corporate documents, arranged as the company arranges them; not the model's (§10)
```

**abo's files** are the log, every file `render` writes, and
every file under `bills/`, `contracts/` and `invoices/`. Only abo writes
them, and no one edits them by hand. The hand journal, `templates/` and
`corporate/` are not abo's files.

`render` writes the text files: `abo.toml`, the journal, each invoice's and
credit note's `.json`, `partners.toml`, each agreement's `.toml`, and the
indexes: `bills/index`, a line for each bill's or plain entry's document,
`<hash> <path> <entry id or ->`, and `contracts/index`, a line for each
agreement's, `<hash> <path> <agreement>/<version>`, each in the order of the
hashes. An invoice's `.json` holds its content and its PDF's hash; a credit
note's, its note and its PDF's hash. The binary files are not rendered — a
bill's document is kept as it came, an invoice's PDF as it was made — and
the state holds the hash of each, so abo can tell one that is missing or
changed.

Every file above but the hand journal is committed with the change that
writes it, by abo; the hand journal, by whoever keeps it.

### 7.2 An entry

```
2026-09-21 Acme Hosting AG, hosting September
    ; id: 412
    ; bill:
    Expenses:Hosting                              100.00 EUR
    Assets:VAT:Input                               10.00 EUR
    Liabilities:Payable                          -110.00 EUR

2026-10-15 Pay Acme Hosting AG, hosting September
    ; id: 431
    ; pays: 412
    Liabilities:Payable                           110.00 EUR
    Assets:Bank                                  -110.00 EUR
```

- The date line holds the date, one space, the description, and no status
  mark.
- Then the tags, one a line, `    ; name: value`: `id` first, then the kind's
  own (below), each name in lower case.
- Then the postings — for every kind, those it holds and those it derives —
  four spaces in, the amount ending at column 60 or two spaces after a longer
  account, every amount written to its commodity's places at least, with
  every digit it has (I-K1), the commodity after it.
- A posting in another commodity has its worth after the amount, unsigned:
  `-250.00 USD @@ 230.00 EUR`. Where its lots are kept (§2.3), they follow, two
  spaces on, as the tag `; lots:`, parted by `; `: each it took as
  `<entry>.<posting>.<lot> <day> <quantity> <worth>`, what put it there, then
  each it put as `<day> <quantity> <worth>`.
- One blank line after each entry, and no line ends in a space or a tab.

The kind is written as tags, and read back from them:

| Kind | Tags |
|---|---|
| `Plain` | `agreement: <id>` and `partner: <id>`, where its link has them |
| a bill | `bill:`, then `number: <text>`, `due: <date>` and `partner: <id>` where given; then its comments |
| an invoice issued | `invoice: <number>`, then `agreement: <id>` and `partner: <id>` where it has them; then its comments; its content in its `.json` |
| a credit note issued | `invoice: <number>`, `credits: <id>` |
| `Payment` | `pays: <id>` |
| any other `Reversal` | `reverses: <id>` |

A bill's or an invoice's comments follow its tags, by id: each the tag
`comment: <id>`, then a line for each line of its text, `    ;   <line>`,
or `    ;` blank:

```
2026-11-03 Kowalczyk Office Supplies, printer and office supplies
    ; id: 4
    ; bill:
    ; number: 2026-0481
    ; comment: 1
    ;   Chair goes to equipment꞉ ask the accountant.
    Expenses:General                              897.80 EUR
    ...
```

Who wrote a comment is in the log (§2.10), not here.

hledger reads a tag wherever a word is followed by a colon in a comment, and
so would read `Note: id: 7` in a comment's text as two tags of the entry,
one of them a second id. A colon in the text is therefore written `꞉`
(U+A789), which hledger reads as a letter; I-N1 keeps U+A789 out of the text,
so that one text here is of one comment.

An entry names another by its id. What that id is — an invoice's number, a
bill's issuer — is in the description abo writes for the entry ("Pay Invoice
2026-0017 | Customer One"), for a person reading the journal. A description abo
writes begins with a word of its own — Invoice, Credit note, Pay, Write off,
Revert — so that a customer named `(Acme) GmbH` or `*Star Ltd` is not read by
hledger as a code or a status; a `;` in a name is written `,` there, and kept
as given in the invoice's content.

The files are written for hledger and for a person reading. abo reads nothing
back from them.

An external invoice carries its number as the tag's value, and its due
date, agreement and partner, each if it has one; the credit note that
reverses one, `; number:` under `reverses:`:

```
2026-05-15 Dupemine Limited, consulting May
    ; id: 9
    ; external-invoice: 2026-001
    ; due: 2026-06-14
    ; partner: dupemine
    Assets:Receivable:CHF                         9418.80 CHF
    Income:Consulting                            -9418.80 CHF
```

hledger ends a tag's value at a comma, which I-I6 keeps out of a number.

### 7.3 A statement

A statement is written as an entry of one posting of nought, without an id,
naming each posting it clears as `<entry>.<n>`, one a line:

```
2026-09-30 Statement of Assets:Bank
    ; statement: 457.50 EUR
    ; clears: 412.2
    ; clears: 431.1
    Assets:Bank                                     0.00 EUR = 457.50 EUR
```

The `= 457.50 EUR` — hledger's balance assertion — is written when the
statement is `whole` (§2.7). Then the statement's balance is the account's, and
hledger checks it on every reading: a second computation of I-S3, independent
of abo's, so that a fault in either shows as a disagreement. Otherwise it is
left off, and the model alone checks the statement.

Clearing is written here alone. hledger's own mark for it, a `*` on the
posting, is not used: writing it would change an old entry's text each time a
later statement cleared one of its postings, and an entry's text is fixed when
it is added, but for the comments under it (§2.10).

### 7.4 Order and form

- A year's entries and statements are in date order; on one date, entries by
  id, then statements by account and commodity.
- A commodity is declared with a decimal point, and its places after it:
  `commodity 1000.00 EUR`, `commodity 1000. JPY`.
- An amount is shown — in reports, pages and lists, and their JSON — rounded
  half away from nought to its commodity's places; a refusal says it with
  every digit it has, and the journal writes it padded to them, never rounded
  (I-K1). A total, a profit or a difference is the sum of the amounts not
  rounded, rounded once where it is shown: the lines above it, each
  rounded, may come to a unit more or less. A line summing them rounded
  would show a profit of 1.01 EUR where it is 1.002.
- Years are written with four digits.
- Every posting's amount is written. Today one may be left off and hledger
  infers it; then abo's reading of an amount and hledger's could differ.
  Written out, they cannot.
- A cost is a total, `@@`, never a unit price, `@`.
- Tag names are in lower case. hledger matches tag names regardless of case,
  so abo writes them in lower case alone.
- Nothing but entries and comments abo writes: no `include` but main's, no
  `alias`, no automated or periodic transactions, no hledger directive that
  changes how what follows is read.

### 7.5 abo.toml

Written by `render` from `config`, its first line `log = "abo.log"`, then
keys in a fixed order, values in their
canonical forms (an IBAN in groups of four, a BIC in capitals). In
`abo.toml` and the `.json` files a number is written in its shortest form,
`8.1`, not `8.10`, so that one value is one text. abo does not read it; every
change goes through `abo config`, `abo company` and `abo
payment-options`. A key added after the first format is written only where
its value is not its default, so that fresh books' `abo.toml` stays as
frozen in `src/model/format/abo.toml`, which a test holds `render` to: a
change to it is made on purpose.

**Results across versions.** A field of the state added later is left out
where it has the value that books without it had, and read so where it is
absent: so a log an older abo wrote is read by every later one. An abo that
meets a field it does not know, in a line whose hash chain holds, says that a
newer abo may have written it, and changes nothing. A command may change its
meaning, or go: no state is read from one.

**The first line** says that the books are the replay of their log. An abo
before the log refuses a key it does not know, and with it every command on
the books, `restore` and `tidy` included: so none commits a change the log
does not hold, an invoice number the log gives again.

### 7.6 partners.toml and contracts/

Written by `render`. `partners.toml` holds the partners in the order of
their ids, `tax_id` only when given, `employee` and `shareholder` only when
true; lines more
than one are written as TOML's multi-line string:

```toml
[partner.acme]
lines = """
Acme GmbH
Hauptstrasse 1
10115 Berlin
Germany"""
tax_id = "DE123456789"

[partner.jan]
lines = "Jan de Vries"
employee = true
shareholder = true
```

`contracts/<id>.toml` holds one agreement: its parties as given, its status
— `active`, `terminated` with its day, or `subsumed` with the agreement and
`on` — and its versions in the order added, each date a TOML date, an
invoice template the invoice form's fields by their names, in the order of
the names, those blank left out:

```toml
parties = ["acme"]
status = "active"

[[version]]
from = 2026-01-01

[version.template]
items = "1|110|Hosting"
reference = "PO 4471"

[[version]]
from = 2026-07-01

[version.template]
due_days = "60"
items = "1|320|Hosting, a quarter"
reference = "PO 4471"
```

```toml
parties = ["jan"]

[status]
terminated = 2026-12-31

[[version]]
from = 2026-03-01
```

A subsumed agreement's status is `[status]` with `subsumed = "<id>"` and
`on = <date>`. A version without a template has `from` and, if it ends,
`until`, and nothing else. An invoice's `agreement:` and `partner:` tags
are derived, written for hledger and a person reading the journal, so that
`hledger reg tag:partner=acme` lists a partner's bills and invoices, and
`tag:agreement=acme-hosting` an agreement's invoices; a bill's is what the
bill says, and a plain entry's what its link says (§2.4).

---

## 8. Changes abo did not make

**The books' commit** `B` of a copy is the last commit of the books' home: in
books that are their own home, abo's last commit (§5.4); in a clone, the
home's branch as last fetched. The books a copy shows, checks and changes are
`replay(log of B)`, and their documents, their PDFs and the templates of an
invoice are those `B` holds. Every command reads them from git. None reads a
file on disk as the books, nor git's index. HEAD is `B` in books that
are their own home with no ref of abo's, and where the setup is refused
(below), to look at alone.

A change is made on `B` and moves `B` (§5.6). No file on disk is part of it.

**The working files** are `B`'s files written out on disk, for a person to
read. One function writes them, of `B` and of the disk:

1. In a clone, HEAD is at `B` or below it, and in any copy git is not in the
   middle of a merge, a rebase, a cherry-pick or a revert; else nothing is
   written, and abo says why.
2. A file of abo's whose bytes are not `B`'s is written again, and one `B`
   does not hold that abo wrote before is taken out. Where its bytes are
   those of no commit whose files abo or git wrote there, line endings
   aside, a person edited it: it is first copied to `.abo/aside/<time>/`,
   and abo says so, with the path.
3. A file that is not abo's (`templates/`, `corporate/`, the hand journal) is
   written only where `B` holds another version than the commit written
   before. Where it then holds a change not committed, nothing is written,
   and abo names the file.

It is run after every change, and as `abo restore`, which makes no commit and
appends no line; run twice, the second writes nothing, and says so. Stopped
half way, or unable to write a file, it is run again by the next command that
changes the books. It fails no change: a change is made whether or not its
files could be written. Who may read a file abo writes again is kept as it
was.

So no edited file, no commit and no branch in a copy holds a change up. There
are two exceptions, each of the one command it concerns:
- `abo corporate`, and the undo of one, refuses a path that holds a change not
  committed;
- an invoice, a credit note or a preview is refused while a template on disk
  is not as `B` holds it, as what is issued cannot be taken back. One missing
  on disk is written again first.

**Commits made by hand.** In books that are their own home, commits on top of
`B` that a home would take (below) are taken in: `B` is then the last of
them. Such a commit changes none of abo's files, or is one of abo's. Any
other place of the branch, before `B` or at a commit that changes abo's
files, changes nothing the books say. The next change, or `abo restore`, puts
the branch back on `B`; where that would leave commits on no branch, they are
kept as the branch `aside-<commit>`, and abo says so. Ids and invoice numbers
given are so never given again (G-O12). In a clone, commits its home does not
hold are the person's, to push or to set aside; abo moves no branch that
holds them.

**A problem** is a place — a file, and a line where there is one — what is
wrong there, and its **mends**: the commands of abo's that end it, as data,
from one list (`Mend`). A problem of a setup, or of commits a clone holds,
has none: what git is to do is git's. `abo check` lists the problems, each with its mend, and fails
exactly while one is there; pages and reports still read the books. There are
three kinds, and each problem is of one. The first is not of the books: it
says nothing of whether they hold together, and a page says its reason alone.
Of the other two, every page says that the books hold problems.

1. **How the copy is set up, or stands to its home**: the two setups, and a
   clone apart from its home, below. It is said first: until it is mended no
   other mend is taken, and none is offered.
2. **What `B` holds is not whole**: a document or a PDF that it
   does not hold, or not as its hash says; or a line of its log that abo
   cannot read, where the log holds its chain: a newer abo wrote it
   (§7.5), and the state is the replay of the lines above it. No change is
   made. The mend is the history of a copy that holds the books whole, or a
   newer abo. A log that does not hold its chain, or that `B` does not hold,
   is read by no command.
3. **The state breaks a rule**: books an older abo made, under rules since
   tightened. A change is then made only if the books after it hold fewer
   violations, and brings none of its own: declaring an account in use that
   books from before do not declare goes ahead; an entry booked on top of
   one that does not balance does not. While one is I-K3's or I-D1's, no
   change is made.

**A note** is what `abo check` says that is no problem, and fails for none: a
file of abo's on disk that is not as `B` holds it, at its first differing
line; a branch that is not at `B`; git in the middle of a merge; and what abo
says of the hand journal (§2.11).

**The two setups.** abo changes books in exactly two setups, and refuses
every change in any other. Setting git up is git's, not abo's: abo says which
setup it found, and names no command of git's; its README says how each of
the two is set up.

(a) **Books that are their own home**: a repository with a working tree
    whose git configuration sets `abo.home` to `self`, changed on the one
    branch recorded as `abo.branch`. `abo init` and books
    opened from a downloaded file set both; `git config abo.home self` sets
    the first by hand, and the branch HEAD is on at the next change is
    recorded. Books that set nothing, follow no upstream and hold abo's
    last commit (§5.4) are their own home too, as an abo before this rule
    kept them so, and the key is set at their next change.
(b) **A clone of a bare home**: a repository whose HEAD is on a branch
    whose upstream is the one branch a bare repository holds, the branch
    its HEAD names, where that repository holds the ref `refs/abo/home`,
    which `abo receive --install` writes and nothing else does. The bare
    repository is the clone's **home**, and a **bare home of abo's**.

A copy is in a setup only as these define it: losing an upstream never
makes a copy its own home. Every other setup is refused, each change in it
and first among the problems `abo check` lists, said as what it is: books that
are their own home with HEAD detached or on another branch than the one
recorded; books that are their own home whose branch follows a bare home of
abo's; a clone not on the branch that follows its home's; a clone whose home
cannot be reached; a clone whose upstream is not a bare home of abo's; a clone
whose home holds no branch, or not the one its HEAD names. `abo check` reads the home as a change does (step 1 below): a setup
refused, or a home it cannot reach, is its first problem.

A change is made as §5.6 says. In a clone, what that takes of git is:

1. **The home's last commit** is read by `git ls-remote`, with
   `refs/abo/home`, and the home's branch fetched. Where the home cannot be
   reached, or is not a bare home of abo's holding the branch the clone
   follows, nothing is sent, and the change is refused.
2. **The books' commit** is then the one fetched, and the working files are
   written out of it, HEAD with them, where HEAD is behind it.
3. **The commit** is made in git's store alone, and no ref of the clone is
   moved but `refs/abo/sent`, until the home takes it; the home's branch as
   last fetched is then moved to it, and the working files written. Ctrl-C
   does nothing meanwhile (§5).

A **read** in a clone by abo-web does 1 and 2 first, and takes a waiting
change through §5.6: each page shows the books as the home holds them. Where
the home cannot be reached, the books are shown as last fetched, abo's reason
said first, and no form on the page can be sent. abo-web says that a change is
made only where abo answers that it is, in abo's words. A page open already asks
abo-web, before it sends a form, whether the home can be read; where it
cannot, nothing is sent, the page says why, and what was typed stays. A form
that comes all the same is not processed: abo-web reads the home first, and
where it cannot, makes no change, keeps none to wait, and answers with the
reason and the form as it was filled in. The other commands that only read, `abo
entries` say, read the books as last fetched, and fetch nothing.

`abo check` in a clone does 1, and brings nothing forward: it fails where HEAD
is not the home's last commit, where the home cannot be reached, and where a
change waits, and says which; behind the home, by how many commits, with `abo
restore`, which brings them in.

**The books' branch** is the branch recorded, in books that are their own
home, and the branch the home holds, in a clone. On another branch abo
changes nothing, and reads HEAD's commit. abo-web serves the books there to
look at alone: it offers no form, and says why on each page. It hands out no
download of books whose branch is not at `B`, as git would give others.

Books that are their own home fetch and push nothing; where their branch
has an upstream, a change reads whether it holds `refs/abo/home`, and
where it cannot be reached, goes on.

**What a home takes.** A repository abo installs its hook in runs `abo
receive` before each push (`pre-receive`). Books that are their own home
take no push: the hook refuses every one, and `receive.denyCurrentBranch`
is `refuse`, as abo sets it at each change. A bare home takes a push only
if:
- it is to the branch the home's HEAD names; another branch is never made
  or moved, only taken out;
- it is a fast-forward, and adds no merge;
- the log at its last commit extends the home's: holds each of its lines,
  as it holds them, first;
- each commit it adds that changes one of abo's files (§7.1), the hand
  journal aside, is a commit of abo's (§5.4).
Books that are their own home pushing into a bare home of abo's are not a
supported setup, and abo guards nothing for it. A branch a push makes is
taken where its log is that of the last commit of
abo's from its tip back; the home's branch is never deleted. abo installs
the hook in books that are their own home at each change; a bare
repository has it, with `refs/abo/home`, by `abo receive --install` alone,
run in it. Where the hook cannot be written, or another is there, the
command fails, and the repository is no home of abo's.

So the home's log only grows: no line of it is changed or taken out, and
an id or number it gave is never given again (G-O12). Each change reaches
the home on top of every change made there before it, so two clones never
give one number. A commit made by an abo from before the home or before
the log changes abo's files and is not abo's, and the home refuses it.

**A clone apart from its home.** Where HEAD holds a commit the home's last
commit, as last fetched, does not, `abo check` says so as its first problem.
Changes are made all the same, on the home's books, and the files on disk are
left as the branch has them. abo says each change of the books those commits
hold that the home does not, by what it did, its commit's subject, with who
made it and when; a change undone since, and its undoing, are left out; and
each commit that changes abo's files with no line of the log, by its subject.
It is not said as the command that made it: the ids, the numbers and the paths
of a command are those of the books it was made on, and name others in the
home's. What to do with those commits is git's: abo names no command for it.

Of git's history abo reads `B`, and the one before it for undo; in a copy with
a home, whether HEAD holds a commit the home does not; in books that are their
own home, the commits from abo's last to HEAD, and, where none is recorded,
those from HEAD back along first parents to the last of abo's.

A git that converts line endings (`core.autocrlf`, or a `text`, `eol` or
`crlf` attribute on a file of the books) changes nothing the books say: abo
writes and reads bytes as they are, and takes a file so converted for no
edit of a person's.

**The books are a git repository of their own**, `.git` at their root.

This replaces reading abo's files back as the state, and every rule that
reading needed: entries typed into abo's journals, protected differences,
restore by entry, text not as abo writes it, notes inside abo's entries,
and comparisons with git's history. Nor is any file on disk read as the
books, which needed a record of a change begun, a refusal for each edited
file, and commits that restored them.

---

## 9. Books from before

Books kept before the log have no `abo.log`, and their `abo.toml` does not
hold the key `log` (§7.5). abo does not read them: every command refuses them,
saying so, and changes nothing. The abo at commit 391260d gives such books a
log, by its `abo upgrade`; abo reads the log that one writes, whose first line
is `abo upgrade`, its result the whole state (§5.4).

---

## 10. What the model does not cover

- **A disk that is full or cannot be written, and a git that is killed or
  fails where it is asked to read what is there,** are no cases abo supports. What abo does of either is no guarantee.
- **A git that outlives the abo that ran it.** abo killed as its git records a
  change as waiting, and that git finishing after the next command: the
  change is then made besides one given again meanwhile. A record written
  late is not told apart from one written in time; one taken out late takes
  out no later record (§5.6).
- **Templates** (`templates/*.typ`) are the company's, edited by hand, and not
  part of the state. An invoice's content and its PDF's hash are.
- **Corporate documents** (`corporate/…`) — the articles, a registry extract,
  the minutes of a general meeting — are files in a tree of directories the
  company arranges as it likes. They are not `Document`s (§2.5): no hash is
  held, no path is derived, and nothing in the state names one. abo
  reads nothing under `corporate/`, so no file there is a problem (§8), and
  books with no `corporate/` read as before; an `abo.toml` there is a file
  kept, and abo run below it finds the books above it.

  `abo corporate add`, `mkdir`, `mv` and `rm` change the tree and nothing
  else (DESIGN §7). They are not operations, but are kept as operations are:
  each is one commit, its command logged (§5.4) and made again by the log
  (G-O8). `add` logs each file by the path it landed at in the books, its
  bytes read from that commit when the log is run again; replay reads
  nothing of it, and a corporate line leaves the state as it was. Undo
  takes one back while it is
  the last change, as it takes back any of abo's. Every directory under
  `corporate/` holds an empty `.keep`, which each of these commands writes
  into every directory that lacks one, so that a directory stays until it
  is removed, whether files are in it or not: git keeps no directory
  without a file. G-C1 says which paths abo writes.

  What is not committed is not the tree. A change not committed under
  `corporate/` refuses the command that would write over it, and no other
  (§8). A file there that git does not track is never written over, and stays when the directory it is in
  is moved or taken out; `list` does not show it. A commit made by hand
  under `corporate/` is outside the log, as any is (G-O8). A name it holds
  that abo would not give may be taken out, or moved alone to a name abo
  would give, but no command makes one or carries one to a new path; and
  `list` leaves out every path with a name that begins with a dot, as it
  leaves out `.keep`, and every symbolic link. A directory committed by hand that abo writes into
  keeps its spelling. Two names in a directory the same once folded,
  committed by hand, are not written into, not even a `.keep`, and one
  emptied goes; a directory's `.keep` in two capitals, both holding the same,
  is moved as one, `.keep` itself where it is one of them, and either may be
  taken out alone while the other stays; nor is a `.keep` written where a file not committed sits,
  until that is settled.
- **Links in the books.** No symbolic link and no file with a second name,
  a hard link, is anywhere in the books but `.git`, `.abo` itself among
  them: abo would read or write through one, out of the books or into
  another file. Every command, one that only reads too, is refused while
  one is there, naming it, until it is taken out by hand
  (`repo::no_links`).
- **`.abo/`** is working state, never committed; the log is not there but
  in the books (§5.4).
- **Reports** are functions of the state, not part of it.
- **Users** are the gateway's (DESIGN §8): the author of a commit is the person
  the gateway names, and no state.
- **Payroll** is booked, not computed: a salary is a posting template on the
  employee's agreement, and what is withheld and owed on it is said there, by
  whoever runs payroll. Agreements hold invoice templates alone today, so the
  entry is booked by hand from the payslip.

**Limits.** What abo does not do, and someone using it may meet:

- An account holding a commodity of no known cost beside another is on a
  balance sheet at its value.
- The invoice form filled in again from another version of the agreement
  keeps the partner, the date and the period typed, and nothing else.
- abo-web fetches the home for each page, so a page takes as long as the
  home takes to answer; a page waits 10 s for a change under way, and then
  shows the books without waiting for it.
- A form takes 32 MB, and a file of the books opened in the browser 1 GiB;
  a download is made in memory, whole.
- abo alone killed with SIGKILL, and a git it had started moving the books'
  commit after it: the change is made, and nothing said so. `abo check` and
  each report show it.
- The form for a download link, which changes no books, sent twice makes a
  second link.
- An invoice in a commodity whose price in the company's currency is worked
  out from others keeps that price rounded to 8 places. A report does not
  round it, so the two differ by at most half a cent for each million units. A price entered
  for the commodity in the company's currency ends the difference.
- A home that never takes a change, as where its files may not be written,
  leaves the change waiting, and no other is made from that copy until it is
  given up.
- A command given twice is two changes. Only a bill is held to be the same as
  one booked already (N8).

---

## 11. Testing

Every state an operation produces passes `check`, by construction: `apply`
keeps no other. What the tests check is what construction does not give. They
are properties (`src/model/tests.rs`, with proptest), each over plans of up to
60 operations on fresh books.

Each property tests a guarantee of §3, whose tables name them; that every
property there exists, and every property is there, is itself a test,
`every_guarantee_is_tested`.

Two fuzzers in `tests/fuzz/`, run by `tests/fuzz.rs` against the built
binary, check through the command line what a property cannot reach, git
and the file system: `corporate.py` runs
random corporate commands, with names chosen to collide and failures
injected (a hook refusing, git's index held, a directory not writable, a full
disk), each against a model of the tree it keeps, then replays the log
(G-C1, G-C2, G-O8); `history.py` runs long histories of every operation,
corporate ones among them, undone and redone, then replays the log. Each
seed is fixed; `ABO_FUZZ=n` runs n times as many, `ABO_FUZZ_SEED` from
another. They need python3.

A plan is a list of steps drawn without looking at the books: post, file,
unfile, bill, invoice, credit, pay, write-off, revert, record, unrecord,
config set and unset, the declarations' add and remove, comment and
uncomment, and undo. Each is read
against the state it meets — an index picks among the debts, entries,
documents and accounts there are — so that proptest shrinks a failing plan by
dropping and simplifying steps, and what is left still means something. Values
are mostly what a person would enter, and now and then whatever `arbitrary`
makes of a decimal, a date or a string. Failing plans proptest found on the
model are kept in `proptest-regressions/`, and run first every time; one found
on the commands is made a regression test. `PROPTEST_CASES` sets how
many plans each property draws; 256 by default, and 48 for hledger's.

The commands are tested the same way, through the binary
(`src/cli_tests.rs`): the model tests' plans, run as `abo` commands in books
`abo init` opened, beside `model::apply` on the same operations. After every
step, abo and the model agree on whether it is taken; the files on disk are
what `render` writes for the model's state, and the log replays to it; and a refusal names the model's
rules and changes nothing. The other CLI properties are those §3 names under
G-F5, G-C1 to G-C3 and G-O5 to G-O7; the corporate commands, which are not
operations, are tested only under G-C1 to G-C3 and G-O8. The web pages are tested so too (abo-web's `tests/props.rs`):
the same plans posted as their forms to a running `abo-web serve`, under G-W1 to
G-W4.

What the properties found, each now a rule above:

- hledger takes a total cost's sign from its amount: a cost written with a
  sign was read as the opposite one. Costs are written unsigned (§7.2).
- hledger wants a decimal point in a commodity directive: a commodity of no
  places is declared `commodity 1000. JPY` (§7.4).
- Numbers past an exact decimal's range made the model panic: I-K3.
- Dates outside four-digit years were written as nothing could read: I-D1,
  and years are written with four digits, `0841`.
- A plain entry to the receivable before the first invoice made the balance
  and what is open disagree: N5 became I-P3.
- Reading an edited `bills/index` panicked on a hash not in ASCII: `read` is
  total on any text.
- A write-off could go to a VAT account, and so change the VAT reclaimed or
  owed: N3 covers payments and write-offs too. Found by the property for
  G-P3, the first written from the list of guarantees.
- I-I2 compared an invoice's date with the one numbered just before it, so an
  invoice of the year before, between two of this year's, let them be dated
  out of order: it now compares within the year.
- An invoice's total could pass the bound its lines kept, and so be owed in
  an amount no payment could hold: I-K3 bounds totals too.
- Two documents of one issuer and day whose hashes begin alike had one path:
  I-B1 refuses the second.
- hledger reads every Unicode space in an account's name — a no-break space
  among them — as U+0020: two names abo told apart were one to hledger. A
  segment holds no other space (§2.2). Which characters hledger reads as
  written, where, is now a table asked of hledger for every character
  (§2.3), not a list of exceptions found one by one; asked, it showed that
  abo had refused `;` in an account's name, which hledger reads as written.
- abo began an invoice's description with the customer's name, so a customer
  named `(Acme) GmbH` was read by hledger as a code, and refused: the number
  comes first (§7.2). A customer whose first line was blank was refused by the
  description's rule, not the invoice's: I-I1 asks for a name.
- An amount at the bound in a commodity of 17 or 18 places is 29 or 30 digits,
  past what an exact decimal holds; and a sum of amounts of 16 places would
  lose its last digits, silently: I-K0 allows 8, which leaves 8 digits for
  sums.
- `render` rounded an amount to its commodity's places, so `abo tidy` changed
  an amount with more places than declared, or in a commodity not declared:
  it pads, and never rounds.
- `config set` read every value beginning with `{` as a table, so an address
  beginning with one could not be set: a value is read as its key's shape,
  which the schema gives (§5.2).
- A problem at a file's end — its last newline gone — named a line past it.

The 172 regression tests stay; most become tests of one invariant each, once
the commands are built on the model.
