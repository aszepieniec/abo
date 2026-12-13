# abo — the model of the books

DESIGN.md says how abo is built and why; WORKFLOWS.md what it is for. This
document defines what the books *are*: a set of states, the invariants every
state satisfies, the operations that take one state to the next, and the one
text that represents each state. Where it departs from how abo works today, it
says so.

The definitions are also code: `src/model`, whose types, `check`, `apply`,
`render` and `parse` are the ones below, and whose tests are the claims this
document makes (§11). Where the two differ, the code is wrong or this is, and
a test is what says which.

---

## 1. Definitions

**The model** is a set M of states. A state `m ∈ M` is a value of the type
`Books` below whose invariants (§4) all hold.

**The representation** is a function `render: Books → Files`, from a state
to the contents of the text files in the books' directory: `abo.toml`, the
journal, each invoice's `.json`, `partners.toml`, each agreement's
`contracts/<id>.toml`, `bills/index` and `contracts/index`. It is injective: two
different states render to different files. The image of `render` is the set
of *canonical* files. The binary files — bills' and agreements' documents,
invoices' PDFs —
are not rendered but kept as they came or were made; the state holds the hash
of each (§2.5).

**Reading** is a function `parse: Files → Books ∪ {Problems}`, with

    parse(render(m)) = m        for every m ∈ M.

On files that are not canonical — a hand edit, books written by an older abo —
`parse` returns the state it can read and the list of places where the files
depart from canonical form, each named by file and line. It never refuses to
read the books on that account (§8).

**An operation** is a partial function `M → M`: defined where its
preconditions hold, and then giving a state that again satisfies every
invariant. Every command abo has that changes the state — booking, issuing
an invoice, recording a payment, reverting, undoing — is an operation, and
nothing else changes it. The corporate commands change only `corporate/`,
which is outside the state (§10).

**Each fact is held once.** A field of the state is one of two things:

- an *input*: something said from outside that nothing else in the state
  determines — a posting a person wrote, an invoice's lines, a document's
  date; or
- a *check*: a value from outside that the state also determines, kept to be
  compared with it — a statement's balance, which the bank states and the
  cleared postings sum to; a PDF's or a document's hash, which the file on
  disk has.

Everything else is a function of the state (§2.7): an invoice's number, its
amounts and its postings; a reversal's postings; a document's path; whether
a debt is settled. A value stored twice can disagree with itself, and needs an
invariant to say it does not; a value derived cannot. So an invariant (§4)
says only that an input is well formed, or that a check agrees.

**hledger compatibility** is the condition that for every `m ∈ M`:

1. hledger reads `render(m)` without error, with `check accounts balanced
   ordereddates` and its balance assertions; and
2. for every account, commodity and period, the balance hledger computes from
   `render(m)` equals the balance the model gives for it (§2.7).

The model may use hledger to compute balances and reports. It may not use
hledger to decide any fact of its own — which entries are invoices, what a
payment pays, whether something is reversed. Those are read by `parse` alone.

Three consequences follow from the definitions, and are why they are chosen:

- A disagreement between two parts of abo about what the books say is
  impossible: there is one `parse`, and every page, command and check reads
  its result.
- A rule is stated once, as an invariant of M, and holds whichever command
  makes the change, because every command is an operation and an operation
  preserves the invariants.
- A text abo did not write is recognisable as such, because it is not
  canonical.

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
    notes:       Notes,                                       // the journals' comments, which abo reads nothing of (§2.11)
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
(I-A0), and none is declared (N13). A segment may also be a currency's sign
alone, `€`: a commodity's, which names an account's account in it,
`Assets:Bank:€` (§2.6). `Commodity` is three or more capital letters, A to
Z: EUR, CHF, BTC; or a currency's sign alone, `$`, `€`, which hledger takes
as a commodity of its own, not as USD or EUR. `Places` is the digits after the point, 0 to 8:
`commodity 1000.00 EUR` declares 2, BTC has 8. A price `P 2026-09-30 BTC
60000.00 EUR` says that on that date one BTC was worth 60000.00 EUR; hledger
reads it to value amounts in another commodity.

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
`Assets:Bank:CHF`, and only `Assets:Bank` and CHF are declared by hand;
emptied, it takes EUR again itself.

Postings go to leaves alone (I-A2), a leaf being an account with none under
it but its accounts in commodities. So the balance of an account is the sum
of its own postings and of those to the accounts under it, and a parent's
balance is the sum of its own and its children's — which is how hledger's
reports roll accounts up.

Prices are read by an invoice in another commodity, which states its VAT in
the company's currency at the latest price on or before its date, and keeps that price. A price says what a
commodity was worth; what one was exchanged for in an entry is a posting's
cost (§2.3).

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
}

struct Posting {
    account: Account,
    amount:  Amount,
    cost:    Option<Amount>,   // what the whole amount was exchanged for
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

**A cost** is what a posting's amount was exchanged for, in another commodity.
An entry balances when, for each commodity, its amounts sum to nought (I-E1);
an exchange of one commodity for another cannot, since neither sums to nought
on its own. With a cost it can: for the balance, a posting with a cost counts
as its cost, and only for the balance — its amount is still what moves in its
account.

```
2026-09-30 Pay Devtools Inc
    Liabilities:Payable                          250.00 USD @@ 230.00 EUR
    Assets:Bank                                 -230.00 EUR
```

The payable is reduced by 250.00 USD, the bank by 230.00 EUR, and the entry
balances: the first posting counts as +230.00 EUR, the second as −230.00 EUR.
This is how a bill in one currency is paid from an account in another, and how
money is changed, or bitcoin bought.

abo writes a cost as the total, `@@`, never as a price a unit, `@`: a total
is what was paid. A unit price written by hand is read as hledger reads it,
its total multiplied out exactly, `1234.57 USD @ 0.9213 EUR` as `@@
1137.409341 EUR`. An entry balances exactly (I-E1); where the money moved
is in whole cents and the cost is not, the difference is a posting of its
own, an exchange loss or gain (`Expenses:ExchangeLosses 0.000659 EUR`),
which a refusal of the entry offers. A debt — a bill, an invoice, an
external invoice — moves no money when it is booked, so it takes no such
posting (N16): its refusal offers instead the cost as the total its other side
states, `1234.57 USD @@ 1137.41 EUR`; where its other side is not at a
cost and several postings are, their costs sum to that total, each
worked out to its commodity's places and the last written taking the
rest. An exchange difference arises when it is paid, and its payment
books it. A posting typed without an amount takes what balances the others,
worked out to its commodity's places (I-K1): beside `210.37 GBP @ 1.1713
EUR` it is −246.41 EUR, and the entry is refused, and offered, as it is
with −246.41 EUR typed. A cost has its
amount's sign (I-E2); hledger takes it from the amount, so it is written
without one.

### 2.4 Kinds

What an entry *is* is its kind. Only the kinds whose postings a person writes
hold them; the others hold what their postings follow from.

```rust
enum Kind {
    /// Booked by hand: anything that balances. Whom and what it is
    /// about, if said: a salary, a rent, a payment without a bill.
    Plain(Vec<Posting>, Link),
    /// A supplier's bill. A debt. What the supplier says of it besides.
    Bill(Vec<Posting>, BillMore),
    /// An invoice abo issued: what it says, and its PDF's hash (a check).
    /// A debt.
    Invoice { content: Content, pdf: Hash },
    /// Cancels invoice `of` in full. Numbered in the invoices' series.
    CreditNote { of: EntryId, note: Text, pdf: Hash },
    /// Something taken off debt `of`, a `Bill`, `Invoice` or `External`
    /// entry: money paid, or the rest written off to an account for it.
    Payment { of: EntryId, postings: Vec<Posting> },
    /// The opposite of `of`. Of an external invoice, the credit note that
    /// corrects it, by the number that note prints, if it has one.
    Reversal { of: EntryId, number: Option<Text> },
    /// An invoice the company wrote and issued without abo. A debt.
    External(Vec<Posting>, ExternalMore),
}

struct ExternalMore {
    number:    Text,          // as its PDF prints it: not empty
    due:       Option<Date>,  // on or after its date
    partner:   Option<Id>,    // whom it is to (§2.9)
    agreement: Option<Id>,    // what it is issued under, if any (§2.9)
}
```

A `Link` is a partner and an agreement, each optional: `Link { partner:
Option<Id>, agreement: Option<Id> }`. It says only whom the entry is about;
no schedule follows from it, and nothing is due by it. With both, the
partner is a party to the agreement (I-T4).

A bill may say, besides its postings, what the supplier's own number for it
is and when it is due; either, both or neither, as the bill gives them:

```rust
struct BillMore {
    number:  Text,          // as the bill prints it; empty where it has none
    due:     Option<Date>,  // on or after the bill's date
    partner: Option<Id>,    // who sent it (§2.9)
}
```

They are inputs, said by whoever books the bill. The partner is said when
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
document is the one filed. It is cancelled by a `Reversal`, as a bill is: the
credit note that cancels it whole is written where it was, and booked here as its
reversal, with that note's printed number and its PDF, if given. A credit
note for a part is a credit, `write_off` with `credit`, to the income the
invoice was booked to (N4), its PDF filed with it; the invoice stands, and
what is open on it is what stands.

`postings(e)` is the entry's own postings for `Plain`, `Bill`, `Payment` and
`External`.
For the others it is defined:

- **An invoice's**: the receivable debited with the total; then income
  credited with the net and output VAT with the VAT, or, where the invoice
  books no output VAT (`accounts.output` is none), income credited with the
  total. Its accounts are those its content names, which `invoice` sets
  where a posting to them in the company's currency goes on its day (N12):
  `Liabilities:VAT:Output:EUR` while `Liabilities:VAT:Output` holds USD.
- **A reversal's**: those of the entry it names, negated; but one that
  makes a payment or write-off stand again, its posting to the debt at a
  cost, books the part's postings, that posting at the share the part
  takes again (§5.2) and the difference on the exchange account,
  `Expenses:ExchangeLosses` above nought, `Income:ExchangeGains` below. A
  reversal makes a part stand again where it reverts the part's reversal,
  or the reversal of a reversal that does.
- **A credit note's**: those of the invoice it names, negated; each to its
  account's account in its commodity, `Liabilities:VAT:Output:EUR`, where
  the account holds another commodity on the credit note's day or a later
  one, by the entries before it. It reads the entries before it alone, and
  no declaration, so what it books does not change after.

The amounts are those of §2.5. An entry so defined balances by construction,
and cannot disagree with what the invoice says or with what it reverses.

A **debt** is a `Bill`, `Invoice` or `External` entry. Whether one is settled is not
stored: it is settled when its payments have taken off all it owes (§2.7). A
debt is cancelled when it is reversed: a bill's booking by a `Reversal`, an
invoice by a `CreditNote`.

What today's tags say is derived, not stored:

- `takes-back:` and `cancels:` are what a reversal *means*: the reversal of a
  payment takes it back, of a bill's booking cancels the bill, of a reversal
  puts back what it reversed.
- `settles:` is what the amounts say: a payment settles a debt when it brings
  what is paid up to what is owed. `abo settle --by`, which adds the tag to a
  payment booked without it, is no longer needed.
- `sha256:` belongs to the bill's document (§2.5), not to the entry that books
  it.
- `reconciled:` is the date of a statement, which is not an entry (§2.6).
- `invoice:` — the number — is the invoice's place in its year (§2.7).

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
`parse` reports it (§8). One map holds both, so a file is filed once, as an
entry's document or as an agreement's, not as both.

The document names its entry, not the entry its document: a booking and its
document come in either order, and the one that comes second records the link
— on the document — so that no entry changes, as a statement names the
postings it clears. What the set of documents says:

- **Filed, not booked yet:** a document whose `of` is none, or names an
  entry that does not stand. It may be taken out again (`unfile`), or
  booked; one that names a standing entry may not be taken out, but for a
  credit note's, as nothing reverts a credit note (I-R1): taken out, the
  right one is filed for it.
- **Booked, document missing:** a `Bill` or `Plain` entry no document names.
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

The amounts, each rounded half away from nought to the commodity's places:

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
now, the invoice what held then. A commodity's places do not change while
anything is in it (§5.1), so the amounts, computed again, are always the ones
printed.

**An invoice's PDF** is made once, when the invoice is issued, from its content
and the company's template, and kept as made; a credit note's from the
invoice's content, negated, and its note. It is not made again: the template
is the company's to change, and an invoice already sent must not change with
it. Its hash is a check, so that a PDF changed or lost since is a problem
`parse` reports (§8).

Every invoice in the books is one abo issued, so every invoice has both. An
invoice issued elsewhere — before abo, or by other software — is not an
invoice to the model; DESIGN M8 specifies one, the external invoice, not
built yet.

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
| `postings(e)` | §2.4 |
| `amount`, `net`, `vat`, `total` | of an invoice: §2.5 |
| `claims(e)` | of an external invoice or its credit note, the number of its year its printed number claims: its date's year, then digits, with something but letters and digits between them: `2026-003` and `2026/0003` claim 3, `2026-0020` 20, `INV-77` none |
| `number(e)` | of an invoice or credit note abo issued: its year, and the lowest number above nought that no entry of that year with a smaller id claims or has: `2026-0017` |
| `path(document)` | §2.5 |
| `balance(account, commodity, period)` | the sum of the postings, in that commodity and period, to the accounts under it; hledger computes the same (§1) |
| `reversed(e)` | a standing `Reversal` or `CreditNote` names `e` |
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

An invoice's number is counted, not stored. Without external invoices, the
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
period, else its date. An invoice under an agreement is under the version
in force on that day: November's, invoiced in arrears on 3 December, is
under November's terms, even if new terms began on 1 December. For the
same reason it may be dated after the agreement's last day; so may any
invoice under it (I-T4). One for a day before the first version is under
none.

**What was issued keeps its version.** The version an invoice was issued
under is derived — the version in force on the day it is for — so it must
stay the one in force: a version is not added that takes effect on or
before the day a standing invoice under the agreement is for (N10). New
terms begin after what has been invoiced.

An agreement's documents — the contract, each amendment — are kept as bills'
documents are, each naming its version (§2.5).

### 2.10 Comments

A **comment** is a text a person wrote of one bill or one invoice:

```rust
struct Comment {
    of:   EntryId,     // a Bill or an Invoice entry
    text: Lines,       // not empty; no U+A789 (§7.2)
}
```

A comment's id is one more than the highest id held; the id of the last
comment taken out is therefore given again. Nothing but `uncomment` names a
comment.

Who wrote a comment, and when, is not in the state. A comment's *text as
read* at a commit is the entry it is on and its text, as abo reads the
year's journals there (§2.11, §7.2): its form aside, the whitespace before
each line's `;` and at its end, and `꞉` read as `:`. A commit *holds* the
comment where its books can be read, whatever rule another entry breaks
there, and a line of the comment's text under
its tag says something there. The comment's *writing commit* is found by a
walk of HEAD's history from HEAD, in an order that puts every commit before
its parents. A commit that does not hold the comment, or holds it on another
entry, is passed over. The walk stops at the first commit that holds it, on
its entry, with another text than HEAD's, and at the first commit of abo's
that does not hold it at all, as `uncomment` leaves, unless the commit
above it is abo's undo of it: a comment given again after abo took it out
is new, its writer whoever gave it again, whatever text it had before. The writing commit is the earliest
commit walked before that stop whose text as read is HEAD's. Who wrote the
comment, and when, is that commit's author and its author's date, as the
commit holds them, whatever a mailmap says. A comment whose text as read on
disk is not HEAD's, a hand edit not committed, has neither.

`tidy`, `undo` and `abo restore` need no rule of their own. `tidy` changes
form, which the text as read leaves aside. `undo` makes the files what they
were before the change it takes back, a text an earlier commit holds, or
none. `abo restore` writes a text an earlier commit holds (§8), over a
commit by hand that took the comment's tag out, which is passed over, or one whose
books cannot be read, passed over too. So a comment's colon typed `:` by
hand, its lines indented anew and tidied, its removal undone or redone, or
the comment restored, leave it its writer's. A comment's text is written by
`comment`, in one commit stamped as every operation's is (§5.4), and by
nothing after but a hand edit; so the writing commit is the one that added
it, or the hand edit that gave it its text. Where the text `abo restore`
writes is held by no commit whose books can be read, as a line of it made
a note by a hand commit whose books cannot be read, restore's commit is the
first to hold it, and its writing commit.

A comment moves nothing and is not an entry, but it is written in the
journal, under the entry it is on (§7.2). The entry it is on is abo's, as
its id is: a comment moved by hand to another entry is a difference from
abo's last commit (§8); a text edited on the other entry, which `abo
restore` puts back on its own, is held there first by restore's commit. That entry's text therefore
changes when a comment on it is added or taken out, and only then.

### 2.11 The journals' comments

A **note** is a comment as hledger reads one in a year's journal or in
`accounts.journal`, written by a person, not by abo. abo keeps each where it
was written, and nothing abo does reads one.

```rust
struct Notes {
    entries:   Map<EntryId, EntryNotes>,
    ends:      Map<Year, Vec<Text>>,   // lines of their own after a year's last entry
    decls:     Map<Decl, DeclNotes>,
    decls_end: Vec<Text>,              // lines of their own after the last declaration
}

struct EntryNotes {
    before:   Vec<Text>,               // lines of their own above the entry, whole
    on:       Said,                    // the entry's comment
    postings: Map<usize, Said>,        // a posting's, by its place in postings(e), from 0
}

struct Said {
    inline: Option<Text>,              // after `;` on the entry's date line, or the posting's line
    lines:  Vec<Text>,                 // after `;` on each indented line under it
}

enum Decl { Account(Account), Commodity(Commodity), Price(Commodity, Date) }

struct DeclNotes {
    before: Vec<Text>,                 // lines of their own above the declaration, whole
    inline: Option<Text>,              // after `;` on its line; a moved account's, after the comma that ends `moved:`'s value
}
```

The places are hledger's. An indented comment line under a date line, before
the first posting, belongs to the entry; one under a posting, to that
posting. An entry's tags are on the lines between its date line and its
first posting: a line `; id: N` under a posting is a note of that posting,
which holds a tag of abo's own, and gives no id. Under `; id:` and above the postings, a line `; k: v` whose key
is a tag of abo's own (§7.2) is one of the entry's tags, not a note,
wherever it stands among the entry's comments. A line of a comment's text
(§7.2) is a line of the text of the comment whose tag, `; comment: N`, is
above it, where every line between is a line of that text or one of the
entry's tags. Any other comment line there is a note of the entry, which
`render` writes above `; id:`: so a line of a comment's text under such a
note, and no comment's tag between, is a note too. check, tidy and
`abo restore` read a block so, all three. A line of its own between entries, begun by `;`, `#` or `*`,
belongs to the entry below it, past any statement between; one after the
last entry, to the year's end. In `accounts.journal`, a note is on a
declaration's line, after `;`, or on lines of their own above it, begun by
`;`, `#` or `*` at the line's start. An indented comment line there, which
hledger reads as the comment of the declaration above it, tags and all, is
refused at its line, and so is a declaration written a second time (§8),
of an account, a commodity, or a commodity's price on a day, at its second
line: abo would have to choose which declaration a note is of, and hledger
may choose otherwise.

`render` writes each note where it belongs: the entry's lines under its date
line and above `; id:`, so that no note is read as one of abo's tags; a
posting's lines under it; an inline note after two spaces and its `;`. A
note's text is what follows its `;`, trailing spaces taken off, so a note
written elsewhere in its entry, or with other spaces before its `;`, is not
canonical, and tidying writes it in its place.

**What abo reads of a note: nothing.** No rule names one, no operation takes
or is refused for one, and no page or report shows one. hledger reads its
tags (`doc:`), which may change what hledger reports; that is the note's
author's to say. Two tags are not: a tag of abo's own (`id:`, `pays:` and
the rest, §7.2), which hledger would read as abo's; and `type:` on a
declaration, by which hledger types an account where abo types it by its
name's first part. Each is a problem at its line (§8): the books are read
and reports run, and nothing is changed until it is taken out by hand. Notes are written by hand, in a commit outside the
log (G-O8). An entry never changes after it is added, so its notes stay with
its id. A declaration taken out takes its inline note with it; its lines of
their own go to `decls_end`, as no line a person wrote is dropped. Undo gives
back the books before the change, their notes with them. `abo restore`
puts back what is abo's of an entry, and its notes stay where they are
(§8).

A comment on a statement, or on a line of its own in `main.journal`, is no
note: abo keeps none there (§8).

---

## 3. Guarantees

A **guarantee** is a property of the books that something reading them relies
on. The readers are hledger; the files on disk and whoever reads or edits
them; the record of what each debt owes; an invoice and the customer who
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
| G-H2 | hledger reads every entry, account, commodity and price exactly as abo holds it: date, description, tags, account, amount, cost | I-A0, I-K0, I-K3, I-D1, I-E0, §7 | `hledger_reads_entries_as_written`, `hledger_reads_declarations`, `hledger_reads_these_characters`, `any_text_the_rules_allow_survives`, `extremes_survive_hledger` |
| G-H3 | hledger's balance of every account, in every commodity, through any date, at any depth and at cost, is the model's | I-A2, I-E1, I-E2 | `hledger_agrees`, `hledger_agrees_through_any_date`, `hledger_rolls_parents_up`, `at_cost_everything_sums_to_nought` |
| G-H4 | hledger checks every whole statement, every entry's balance and every account's declaration on its own, so that a fault in `check` shows as a disagreement | I-S3, §7.3 | `hledger_catches_what_check_catches` |
| G-H5 | The balance sheet comes out nil, whatever the books hold: an exchange at a cost is equity's conversion | I-E1, I-E2 | `the_balance_sheet_comes_out_nil` |
| G-H6 | A commodity given out realises what it fetched less what it cost, by `company.cost_method`: the earliest taken in first, or at their average cost; held, owed and owing on a receivable apart, a debt paid in its commodity, or in the company's currency, at what it was booked at | I-E2 | `exchanges_realise_by_the_cost_method` |

### The files

| | Guarantee | Rules | Properties |
|---|---|---|---|
| G-F1 | The files say the state and nothing else: `parse(render(m)) = m`, so each state has one text | §7 | `files_say_the_state` |
| G-F2 | An edit to the files is never read as the same state with no problem | §7, §8 | `edits_are_noticed` |
| G-F3 | Reading never fails, whatever the text: it gives a state, or problems | §8 | `edits_are_noticed` |
| G-F4 | `abo tidy`, which is `render(parse(f))`, gives text read as the same state, and tidying it again changes nothing | §7, §8 | `tidying_is_idempotent` |
| G-F5 | Books holding a problem — a hand edit, a file changed — are read; while they break a rule, the only change made is one that mends one and brings none, and none while one is I-K3's or I-D1's; `abo check` fails exactly while one is there, and every command it offers to mend them runs; `abo tidy` mends what is only not as abo writes it | §8 | `hand_edits_are_checked_and_tidied`, `every_command_check_offers_runs` |
| G-F6 | `abo.toml` changes format only on purpose: what fresh books get is frozen, and books an older abo wrote read in a newer one as written, with no problem | §7.5 | `abo_toml_keeps_its_format`, `abo_toml_reads_across_versions` |
| G-F7 | A key or value of `abo.toml` that abo does not know is refused, and said to be perhaps a newer abo's | §7.5 | `abo_toml_reads_across_versions` |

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
| G-P1 | Nothing dated on or before `closed_through` changes, and it never moves back | N2, N6 | `closed_periods_stay_closed`, `closed_dates_are_refused` |
| G-P2 | Nothing is dated after the day it is added | N1 | `nothing_is_dated_after_today` |
| G-P4 | An invoice's income and VAT are in the company's currency, so VAT is reckoned in one currency; an account holds one commodity at a time, and reports show each in it and in the company's currency | I-E4, N12 | `an_invoice_is_booked_in_the_company_currency`, `an_account_holds_one_commodity_at_a_time` |
| G-P3 | VAT accounts are posted to only as the VAT method in force allows: input VAT by bills, output VAT by invoices, a flat rate's account by neither; each also by plain entries, and by reversals and credit notes, which undo what was booked under the method of its day; none by a payment or a write-off | N3, I-C3 | `vat_accounts_move_as_the_method_says` |

### A bill's document

| | Guarantee | Rules | Properties |
|---|---|---|---|
| G-B1 | Each document has a path of its own and is filed once; it keeps its entry, a bill, a plain entry or a credit, while the entry stands, and follows it when it is booked again | I-B1 | `document_paths_are_distinct`, `documents_alike_are_refused`, `documents_keep_their_bill`, `a_document_follows_its_bill`, `an_entry_booked_by_hand_takes_a_document` |
| G-B2 | A bill is not booked twice by mistake: one owing what a standing bill owes, within a week of it or under the same number of the supplier's, is booked only when said to be another; one under a standing bill's number of the supplier's, owing the same, never; one from a partner under a number of theirs a standing bill of theirs has, never, whatever either owes | N8 | `bills_alike_are_refused_unless_another` |
| G-B3 | What a bill says of itself besides its postings, the supplier's number, when it is due and who sent it, is read back as said, by abo and by hledger alike, and a due date is never before the bill | I-B3 | `files_say_the_state`, `hledger_reads_entries_as_written` |

### A partner, and their agreements

| | Guarantee | Rules | Properties |
|---|---|---|---|
| G-T1 | Whatever names a partner or an agreement — an invoice, a bill, an entry, an agreement, a document — names one there is; one is removed exactly when nothing names it, an agreement's own signed copies aside, which go with it | I-T1, I-T2 | `a_partner_is_removable_iff_unnamed`, `an_agreement_is_removable_iff_unnamed` |
| G-T2 | An agreement is kept as a record: a version once added never changes, and is not removed, nor is a document of one, but by undo, or with its agreement, removed while nothing else names it; one terminated or subsumed stays so and takes no new version, and no agreement is subsumed, through others, by itself | I-T3, I-T5, N11 | `versions_are_kept`, `ended_agreements_stay_ended` |
| G-T3 | An invoice under an agreement is to one of its parties, on any day; the version in force on the day it is for stays the one it was issued under, while it stands | I-T4, N10 | `invoices_under_an_agreement_are_to_its_parties`, `what_is_issued_keeps_its_version` |
| G-T4 | What a partner owes, and is owed, in each commodity, is what their debts have open | I-T2, I-P1 | `partners_owe_what_their_debts_have_open` |

### Comments

| | Guarantee | Rules | Properties |
|---|---|---|---|
| G-N1 | A comment is on a bill or an invoice, and is read back as written; no entry changes for one but in the comments written under it, and hledger reads none of its text as a tag | I-N1, §7 | `files_say_the_state`, `entries_never_change`, `hledger_reads_entries_as_written` |
| G-N2 | Who wrote a comment, and when, is the author and date of its writing commit: the earliest in HEAD's history, walked from HEAD, that holds its text as read, after the latest that holds it on its entry with another text; so the commit that added it, through any undo, redo, tidy or restore since | §2.10, §5.4 | `comments_are_signed_by_their_commit` |
| G-N3 | On the pages, a comment is taken out only by whoever wrote it, or by an admin; behind the gateway, whoever wrote it is known by their user name, which each commit made for them says | §5 | `abo-web::comments_are_taken_out_by_their_author_or_an_admin` |
| G-N4 | A comment hledger reads in a year's journal or in `accounts.journal` is written back where it was, through every operation and tidy; no rule reads it, and no operation is taken or refused for it | §2.11 | `comments_are_kept_and_read_by_nothing` |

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
| G-O6 | Changes sent at once are each made, one after another | §5 | `changes_at_once_are_each_made` |
| G-O7 | `abo init`, and the form that asks its questions in the browser, open books that read with no problem, configured as told; or refuse and leave nothing behind | §2.8 | `init_opens_valid_books_or_nothing`, `abo-web::a_new_company_opens_like_init` |
| G-O8 | Every commit abo makes holds the command of each of its operations, or of a change of several the one command that makes them all (§5.4), whoever made it, a terminal or a form: every part of the operation written out, a document named where it is filed. The commands of all of them, run in order in an empty directory, `abo init` first, on any later day, each document read from the commit that filed it, make the same books, invoice PDFs aside: one made again is made at another moment, by whatever typst and fonts are there. Commits abo did not make, and books from before commits held their commands, are outside it. One function writes an operation as its command, another as its commit's subject. A command is one line of its commit, a newline in a word written `\n`; one over two lines, as commits made before that hold, is read back whole | §5 | `the_log_makes_each_change_again`, `a_change_of_several_operations_is_one_line_of_the_log`, `abo-web::the_web_is_the_model`, `a_command_over_two_lines_is_read_whole` |
| G-O9 | A report changes nothing in the books, wherever it is told to write: a PDF, or hledger's output file, goes outside them or is refused | §5 | `a_report_changes_nothing_in_the_books` |
| G-O11 | Every amount in a command's JSON is `{quantity, commodity}`: the number to its commodity's places, the commodity apart, and nothing of how to write it, which is the reader's to choose; what cannot be read as typed ends abo with 2, as a usage error | §5 | `amounts_in_json_are_quantity_and_commodity`, `an_unreadable_date_exits_2` |
| G-O12 | An id once given names that entry, or a gap, ever after: no operation and no undo gives it again, nor does taking the last entries out by hand, as the highest id abo's commits' journals ever held is kept; an invoice or credit note issued is not undone | §2.3, §5.3 | `ids_are_never_given_twice`, `issued_invoices_are_not_undone` |
| G-O10 | A refusal says what is wrong with what the operation was given, of the books before it: it names no entry that is not there yet, an invoice or a credit note by its number and never by its id, and quotes nothing as Rust's debug format does | §5 | `refusals_speak_of_the_books_before` |
| G-O13 | A bill's postings that credit one money account and no other credit but an expense or the payable (`Books::payable`: `bill.payable`, never what earlier bills were owed on), and debit neither, are read as a bill crediting the payable with all it owes and a payment of what the money account paid; the two, booked in turn, leave open what the liability was credited. Postings that move money in, debit a liability, or credit any other account are not read so. `abo bill`, and a form, given such postings book the two as one change, which one undo takes back; `abo bill --paid-on` dates the payment on that day, on or after the bill's (I-E3). Postings that credit two money accounts so are refused (I-B2) in words that say a bill is paid from one, and to book a payment from each | §4.3, §5 | `a_bill_paid_when_it_came`, `abo_bill_books_a_bill_paid_when_it_came`, `abo_bill_paid_on_dates_the_payment` |
| G-O14 | An account refused as not declared (I-A1) is said with the declared one likely meant, the same but for case, by its last part, or two letters off; one with accounts under it is said as such, and is nothing to declare; one declared with a part begun by a small letter, or with a space or `;`, is refused (N13), written as it should be, and books holding one from before stay as they are | §4.1, §5 | `an_account_misnamed` |
| G-O15 | An account holds one commodity at a time: an entry posting another commodity to one whose balance is not nought posts it to the account's account in that commodity, declared with it (N12), whatever operation adds it; a payment at a cost from an account holding the debt's own commodity and none of the cost's is refused; one empty, never used or emptied, takes any | §4.9, §5 | `an_account_holds_one_commodity_at_a_time`, `accounts_in_commodities_are_their_accounts_own` |
| G-O16 | Every command abo suggests, in a message or its help, is written in backticks and reads as a command abo takes, its blanks filled in; one a regression test is told to type runs, in a copy of its books, without a usage error or a panic | §5 | `every_command_abo_suggests_reads` |
| G-O17 | An account moved takes nothing new: an entry posting to it, or to its accounts in commodities, is refused, naming where it went, but for what follows an entry made before the move; the old name is kept where entries name it, and says where it went | N15, I-A4, §5.1 | `moved_accounts_take_nothing_new` |

### Whoever uses the pages

The web pages read the books through the store and change them by the same
operations, each logged as the command that makes the same change.

| | Guarantee | Rules | Properties |
|---|---|---|---|
| G-W1 | A form does what its operation does in the model: taken exactly when the model takes it, and then the files say the model's state; refused, the page names the model's rules, and nothing changes | §5 | `abo-web::the_web_is_the_model` |
| G-W2 | Every page answers, whatever the books hold: none fails | §5 | `abo-web::every_page_answers` |
| G-W3 | A form sent twice is done once | §5 | `abo-web::a_form_sent_twice_changes_once` |
| G-W4 | A post from another site changes nothing | §5 | `abo-web::cross_site_posts_are_refused` |

### Messages, and checks of this document

Not guarantees of the books: broken, a message is less use, or this document
and the code have drifted apart; the books are as they were.

| | What | Rules | Tests |
|---|---|---|---|
| M-1 | Each problem `read` reports names a line of a file that is there | §8 | `problems_name_lines_that_are_there` |
| M-2 | Every refusal names a rule this document defines | §4 | `refusals_name_a_rule` |
| M-3 | Every rule this document defines is checked in the model's code | §4 | `every_rule_is_checked` |
| M-4 | Every test a row of §3 names exists, and every test is named by a row | §3 | `every_guarantee_is_tested` |
| M-5 | Refusing is not all the rules do: of the steps plans draw, a third or more are taken | §4 | `enough_is_taken` |
| M-6 | Whatever abo is given, it answers: done, refused in words, or a usage message — never a panic | §5 | `no_argument_makes_abo_panic` |

### What the list leaves out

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
checked in one place, `check`, on the state an operation produces.

Each is numbered so that tests and refusals can name it. An invariant is a
property of the state alone, and says that an input is well formed or that a
check agrees (§1). Rules that also need the day a change is made, or today's
configuration, are conditions on the change, in §4.9. Numbers once used are
not reused: those missing below were rules about a value now derived.

### 4.1 Accounts and commodities

- **I-A0** Every declared account's segments are well formed, and its first
  names a class.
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
  VAT, as printed (G-I1); a payment's or write-off's share of a debt's
  cost, no more than is left of it, the last part taking what is left, a
  part made again by reverting its reversal as a new part is (§5.2), so
  that the parts standing sum to the cost exactly; a credit's share of the debt's VAT, and of that VAT's cost;
  and the amount of a
  posting typed without one, to the places of the amounts typed in its
  commodity where those are more (§2.3).
- **I-K2** A price is above nought, and in another commodity than its own.
- **I-K3** Every number the state holds — an amount, a cost, a price, a
  statement's balance, an invoice line's quantity and unit price — is below
  10^12 in magnitude, and every VAT rate is 0 to 100 percent. Within these
  and I-K0, every sum the books take is exact, and every product an invoice
  takes fits.
  Checked first, and alone: the rest computes with these numbers. So while
  the books hold one, no change is made, not even one that takes out another:
  it is mended by hand.
- **I-D1** Every date is in the years 1 to 9999, which the files write as four
  digits and hledger reads. Checked first, and alone, with I-K3.

### 4.2 Entries

- **I-E0** Every description is not empty, and every character in it one
  hledger reads as written where it stands (§2.3).
- **I-E1** Every entry has two postings or more, and balances: for each
  commodity, the amounts of its postings without a cost and the costs of those
  with one sum to nought, exactly. hledger checks it to the places shown; a
  difference below them is a posting of its own (§2.3).
- **I-E2** A posting's cost is in another commodity than its amount, and both
  are above nought or both below; or the posting is one of a payment's or
  write-off's on an account its debt posts to, in the commodity the debt
  posts there, at a cost of nought in the commodity the debt was booked at
  (§5.2); or that posting negated, by a reversal of the payment or
  write-off, or of a reversal of it. Such a posting's
  cost is one abo works out as a share of what the debt booked there: a
  part of the debt's cost (§5.2), or a credit's part of the cost of the
  debt's VAT (N3); worked out to the cost's places (I-K1), it is nought
  where the part is too small to come to one of them, or the parts before
  took all of it. A cost typed is never nought. Nor is what a payment from
  money (N4) is given as paid: where its posting to the debt is at a cost,
  its other postings in that cost's commodity, at no cost and to no account
  exchange differences are booked to (N16), do not sum to nought, whatever
  share of the debt's cost the posting to the debt takes; in every
  commodity, for every debt.
- **I-E3** An entry that names another names one with a smaller id, and is
  dated on or after it.
- **I-E4** An invoice or a credit note posts to its income and VAT accounts
  in the company's currency: one in another commodity is booked at the
  latest price of it on or before its date, and owed in its own commodity at
  that cost (I-E1 then balances it), so that VAT is reckoned in one currency.

### 4.3 Bills

- **I-B1** A document's name and extension are well formed, and no two
  documents have one path — which takes two of one issuer and day whose hashes
  share their first 32 bits. Its `of`, when an entry, names a `Bill` or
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
  another commodity. A credit note's `of` is an invoice.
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
  off it. Paid in another commodity, that posting carries the cost.
- **I-P2** `paid(d) ≤ owed(d)`, at every debt that stands.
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

- **I-R1** An entry is reversed by at most one standing entry. An invoice abo
  issued is reversed by a credit note alone, and an external invoice, as a
  bill, by a `Reversal` alone — it is corrected by a credit note, DESIGN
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
  character; no VAT box's query begins with `-`, as an hledger option does.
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

- **N1** No entry, statement, document or price is dated after the day it is
  added.
- **N2** On or before `closed_through`, no entry is added, no statement
  recorded or removed, no bill's document filed or taken out, and no price
  added or removed. While any period is closed, `company.currency` is not
  changed: every figure of a closed period is in it, and would change
  (G-P1); the period is reopened first, by `undo` while closing it is the
  last change. An agreement's document changes no figure of a period,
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
  (I-K1), less what those before took back; at its own cost where it has
  one, at that share times the posting's cost over its amount, worked out
  to the places of the cost's commodity, the last at what is left; and, in
  the debt's commodity at no cost on a debt written off at a cost, at its
  share of the debt's cost alike. What the credit writes off to `to` is the write-off's share of the
  debt's cost less the VAT's: the entry balances in the commodity the debt
  was booked at, and realises nothing. So a credit on a debt owed in
  another commodity takes turnover and VAT down as the debt booked them.
  A credit goes to no account exchange differences are booked to (N16).
  An invoice books output VAT as the method in force says, which `invoice`
  does by construction.
- **N4** `pay` moves the money through a money account: an asset, not the
  receivable, not input VAT, nor its account in a commodity. `write_off` moves none: it writes an invoice off
  to an expense account, and a bill to an income account, or against an
  expense account the bill posts to, taking back the cost it was booked to.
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
- **N10** No version is added to an agreement that takes effect on or before
  the day a standing invoice issued under it is for: it was issued under the
  version then in force, which is derived, and so must stay in force
  (§2.9).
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
  or not, and no entry posts another to it; and no entry, dated back, leaves
  an account holding two commodities on a later day where it held one; nor is a commodity declared
  while an account named after it, under another, holds another. A payment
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
- **N13** No account is declared, by `account add`, as where `account move`
  moves one, or as a payment option's, but one whose segments are as §2.2
  says; the refusal offers it so written: `assets:petty cash` as
  `Assets:PettyCash`.

- **N14** Nothing is booked to income, expenses or equity in another
  commodity than the company's without a price of it by its day, `abo
  price add`: what it is worth in the company's currency would not be
  known. One spent from what is held, or given for another commodity, needs
  none: it is worth what that cost. Nor is a price taken out that such a
  posting is valued at.

- **N15** Nothing new is booked to an account moved (§5.1), nor to its
  accounts in commodities: an entry, a bill, an invoice, a payment from it
  or a write-off to it is refused, naming the account it was moved to.
  What follows an entry made before the move posts where that did: a
  reversal, a credit note, and a payment's posting to its debt's own
  account; but none dated before the old account's last posting, the
  move's, so that it stays at nought from the move on. Nor do the
  settings name one: they follow a move, and are not set back. So the old
  name, kept where entries name it, takes no new figure by mistake: a
  template, a habit, a script naming it.

- **N16** A debt — a bill, an invoice, an external invoice — posts
  nothing to an account abo books exchange differences to,
  `Income:ExchangeGains` or `Expenses:ExchangeLosses`, nor to their
  accounts in a commodity: it moves no money when it is booked, and an
  exchange difference arises when it is paid, which its payment books. The
  refusal offers the costs as totals instead (§2.3). A bill paid when it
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
  agreement one is subsumed by, a document's version.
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

- **I-N1** A comment is on a `Bill`, an `Invoice` or an `External` entry;
  its text is not blank, holds nothing hidden but newlines, no U+A789, which the journal
  writes for a colon (§7.2), and at most 10 000 characters, so that its
  command fits in its commit's message (§5.4).

---

## 5. Operations

Each operation is `op(m, args) → m'`, defined when its preconditions hold.
`apply` builds `m'`, then checks the invariants on it (`check`) and the
conditions on the change, before anything is written; if one fails, the
operation is refused with its number and nothing is written. Most
preconditions are therefore not listed: they are the invariants. The few that
are not — the debt paid is a debt, the statement removed exists — refuse as
`OP`.

A refusal is said of the operation. `check` says what is wrong with a state,
which is what is wanted of books read from disk; of an operation, it would
speak of the books after it, of an entry not yet there. So `apply` passes the
violations through `explain`, which keeps each one's number and says it of
what the operation was given and of the books before it — `the postings sum
to 1.00 EUR, not nought`, not `entry 17 does not balance`; `only 100.00 EUR
is open on bill 19 (Hosting)`, not `19 is paid more than it owes` — and leaves
out those that only follow from another it keeps: a commodity removed while
in use is not also said to have too few places for every amount in it.
Violations the books held before the operation are kept as `check` says them.

| Operation | Adds or changes |
|---|---|
| `post(date, description, postings, link)` | a `Plain` entry; with an agreement and no partner, the partner is its party, if it has one alone |
| `file(bytes, date, issuer, for)` | a `Document`, by the bytes' hash; `for`, when given, a `Bill` or `Plain` entry, an agreement's version, or an external invoice or its credit note, it is the document of: that one's dated as its entry and named after its number |
| `unfile(document)` | removes a `Document` that names no standing bill and no version: one filed by mistake, or a reverted bill's |
| `bill(document, description, postings)` | a `Bill` entry, its partner, when given, among what it says besides; `document`, when given — filed already, naming no bill or a reversed one — now names it |
| `invoice(customer, lines, rate, …)` | an `Invoice` entry with its content and its PDF's hash; `to`, `agreement` and `period`, when given, in its content, and the customer and their tax number, when not given, copied from the partner `to` names; the accounts, terms, payment options and, in another commodity, the price, as configured and declared now. `rate`, when not given: nought to a customer whose tax number names another country than the company's does (a country's code, then a digit, or `ATU`, `CHE`); the configured rate otherwise, whatever commodity the invoice is in, which says nothing of where the customer is |
| `credit(invoice, note)` | a `CreditNote` entry, reversing the invoice, and its PDF |
| `pay(debt, date, amount, from, cost)` | a `Payment` entry, from a money account; `cost`, what was paid, when in another commodity |
| `write_off(debt, date, to, amount?, credit)` | a `Payment` entry of `amount`, or of what is open, from the account `to`: what is never paid; or, `credit`, a credit a supplier or the company gives against the debt, which takes back the VAT the debt booked in proportion, input VAT on a bill and output VAT on an invoice, as that VAT was booked, and the rest from `to`; `document`, when given, the credit note, filed with it as a bill's is |
| `revert(entry, date, number?, document?)` | a `Reversal` entry; of an external invoice, its credit note's printed number and PDF, when given, the PDF filed with it |
| `external(date, description, number, postings, more, document?)` | an `External` entry, what is owed on an account of its own for its commodity under the one named (N12); `document`, when given, filed with it and naming it; with an agreement and no partner, the partner is its party, if it has one alone |
| `record(account, commodity, date, balance, postings)` | a `Statement` clearing those postings |
| `unrecord(account, commodity)` | removes the latest statement of the account in the commodity; an earlier one cannot go, since later ones count what it cleared (I-S3) |
| `config_set(key, value)`, `config_unset(key)` | `config` (§5.2) |
| `company(name?, address?, country?, tax_id?)` | the company's details given, trimmed; a payment option held in its old name is held in its new one |
| `option_add(id, option)` | a payment option, in its canonical form (an IBAN in groups of four, a BIC in capitals, lines without blank ones), and the account it names, declared if it is not, as `init` declares it; refused if the id is taken |
| `option_edit(id, new_id?, change)` | the option `id`, renamed `new_id`, with each field `change` gives, and its account declared as `option_add` does; another kind keeps only what every kind has, a label or account that was the old kind's default becoming the new one's; refused if `id` names none or `new_id` is taken |
| `option_remove(id)` | the option `id`; refused if it names none |
| `account_add(account)`, `account_remove(account)` | `accounts` |
| `commodity_add(commodity, places)`, `commodity_remove(commodity)` | `commodities` |
| `price_add(date, commodity, amount)`, `price_remove(date, commodity)` | `prices` |
| `partner_add(id, lines, tax_id, employee)` | a `Partner`; refused if the id is taken |
| `partner_edit(id, lines?, tax_id?, employee?)` | the partner's details given; no invoice changes |
| `partner_remove(id)` | the partner, while nothing names them (I-T2) |
| `agreement_add(id, parties, version)` | an active `Agreement` of one version, its template without the fields left blank, and none if none is left; refused if the id is taken |
| `amend(agreement, version)` | a version, added after the agreement's last |
| `agreement_end(id, status)` | the agreement's status: terminated, or subsumed by another, on a day |
| `agreement_remove(id)` | an agreement nothing names but its own signed copies, and those with it: one added by mistake |
| `comment(entry, text)` | a `Comment` on the bill or invoice `entry`: a carriage return a newline, a tab four spaces, each line without the spaces it ends with, and no blank line first or last |
| `uncomment(id)` | removes comment `id` |
| `undo()` | the state before the last operation (§5.3) |
| `restore()` | each protected difference put back as `refs/abo/last` holds it (§8, P3); refused where there is none |

A debt in another commodity than the company's — a bill, an invoice, an
external invoice — given no cost, is booked at its day's price as its cost,
`@@`, as N14 requires a price of it by its day: what it is worth is then
written in it, and a price added later changes neither it nor what its
payment or write-off realises (G-H6). Where another of its postings is at
a cost in the debt's commodity, the entry balances in that commodity only
as given, and is booked so, the debt at no cost: `Liabilities:Payable
-10.14 CHF` beside `Expenses:General 10.01 USD @@ 8.52 CHF`. Its payment
and write-off value it at its day's price all the same.

No operation changes an entry once added, nor an agreement's version. Every
one adds something; removes a document that names no bill, an account's
latest statement, or a partner or agreement nothing names; links a document
to its bill; removes a comment; or changes the configuration, the
declarations, a partner's details or an agreement's status.

An operation is made whole or not at all. Before it writes, it records in
`.git/abo-changing` its kind, the commit it starts from and each path it
writes or takes out; it deletes the record once its commit is made. An abo
stopped half way, killed, leaves the record, and with it files half changed.
The next abo to read or change the books — every command but `init`, each
page abo-web shows and each change it makes — finds the record before it
reads anything, and where no other abo holds the books (`repo::lock`):

- where the last commit is not the one recorded, the commit was made: it
  only clears what was left aside;
- where it is, takes the operation back: each path recorded as it was before
  — a file moved aside put back, one written in its place taken out, each
  directory made for it taken out, none that was there before — and nothing
  staged; an
  undo under way called off as `git revert --abort` calls it off, each path
  as the last commit has it;

and says on stderr that it did. An operation that fails, a hook refusing it
say, is taken back the same way at once. Where that cannot be done — git's
index held by another git, `.git/index.lock` — the error says so, the
files are left as they are, and the next abo tries again; an `index.lock`
left by a git that was itself killed is taken out by hand, as git says.

What this does not cover: a file edited by hand and saved while abo is
changing that same file is lost, as the edit lands between abo's check for
hand edits and its write; and git's
own files damaged by the machine stopping, which `git fsck` finds and abo
does not mend.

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
| `account move` of an account moved already | it went where its mark says; that one moves on; but what it holds again, a reversal's, is moved to where it went |
| `account move` of `Income:ExchangeGains` or `Expenses:ExchangeLosses` | abo books exchange differences to them by name |
| `account move` onto its own name | there is nothing to move |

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
moves. What one holds again — a reversal of an entry made before the move
puts it back — is moved to where it went, by `account move` to that name. Moved back to, a name is in use again. Moves
made before abo kept `moved` are not in it, and those names are not
retired. Earlier periods and statements
keep the old names. A VAT box's query is left as written: one naming a moved
account is set again. A price removed changes no invoice:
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

`company.closed_through` closes a period (N6); `company.cost_method`,
`fifo` (the default) or `average`, says what a commodity given out cost
(`Books::exchanged`): the earliest taken in first, or a part of all of it
at its average cost. What is held, on assets, and what is owed, on
liabilities, keep their costs apart. A posting to an asset or a liability
at a cost in the company's currency takes in, or gives out, at that cost,
each posting of an entry at its own, where the entry moves none of that
commodity between what is held and what is owed; so a bill's VAT in its
commodity is held at what it was booked at, whatever the expense's rate.
What else comes in or goes out costs what it is exchanged for: the
company's currency given or fetched; another commodity, income or an expense, at its price that day, the latest by
then; with none, what was given for it, a commodity spent or exchanged at
its cost, and so a debt paid in another commodity at what that cost; a debt
in the commodity paid in it, what the debt was booked at.
Income in another commodity with no price by its day is refused until one
is set (N14). An entry reverted, with what reverts it, is to exchanges as
though neither were, from the reversal's day: a sale taken back realises
nothing. Changing the method while a period is closed is warned of, with
what exchanges realised through it before and after; so is an asset left
holding less than nought of a commodity, more given out than it held.
What a commodity given out fetched less what it cost is an exchange
difference realised: income on the P&L, part of net income on the balance
sheet. What is held or owed still, at the latest price less its cost, is
the balance sheet's exchange differences not realised; with no price, it
is at its cost. Income, expenses and equity in another commodity are at
what they cost, or the price of their day, as they were booked. A debt
paid in the company's currency is paid at what it was booked at, so its
payment realises nothing there: its difference is booked by the payment
itself, to `Expenses:ExchangeLosses` or `Income:ExchangeGains`. A part
of a debt, paid or written off, is given back to it at its share of what
the debt was booked at, the part times the debt's cost over its amount,
worked out to the places of the cost's commodity and no more than is left
of the cost, and the last part at what is left (I-K1): so a debt settled
in parts realises nothing on its own side, and what is still owed holds
the rest of its cost. A part's share is the one it took when it was made,
among the parts standing that day: the cost its posting to the debt is at,
or, paid in the debt's own commodity at no cost, what that rule gave it
then. A part reverted, with what reverts it, is to exchanges as though
neither were, and the parts after it keep the shares they took: none is
worked out again. So the reversal gives the debt back the share the part
took, realising nothing on the debt's own side, and what is owed again
holds that share: of 3 USD booked at 2.00 EUR, paid in three parts at
0.67, 0.67 and 0.66 EUR, the first reverted, 1 USD is owed at 0.67 EUR.
A part made again, by reverting its reversal, takes its share that day
as a new part of its amount does, with the one it took first for the
part times the cost over the amount: that share, no more than is left of
the cost, or what is left, its amount being all that is open. A part
made at a cost is made again at that share, and what it cost besides is
booked to the exchange account, a loss above nought, a gain below; one
paid in the debt's own commodity realises the difference on what it was
paid from. So the shares of the parts standing sum to the cost, and
nothing is realised on the debt's own side: of the same debt, the first
and the last part reverted and 1 USD paid again at 0.67 EUR, the first
made again takes 0.66 EUR, what is left; with the last not paid again,
it takes 0.67 EUR, its first share. A share is of an interval a part
stands, from the entry that makes it stand: the part keeps the share it
took for every day it first stood, and the share it takes when made again
holds from that day. A report dated on any day takes the share of the
interval standing that day, so a closed year's figures do not change when
a part of it is made again later. Parts that took all of it leave the rest at a cost
of nought, which I-E2 allows: it is paid or written off as any part is,
and what its payment cost is an exchange loss; its reversal gives the part
back at a cost of nought, which I-E2 allows too. What a credit
takes back of the debt's VAT at a cost is given out at that cost, its
share of what the VAT was booked at (N3), and realises nothing either:
a share of nought, `-1 KRW @@ 0.00 EUR`, as I-E2 allows; by
`fifo`, out of what the bill took in of the VAT first, whatever else the
company holds of the commodity, so that what is left of each keeps its
own cost.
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
the states after and before the last operation, `undo(after, before)`, which
whoever holds the states keeps — the git history, in the books:

- It is `before`, but that the ids `after` gave stay given: an entry the
  operation added leaves a gap where it was, so its id is never given again.
- It is not made where git could not make it whole: over a file not
  committed, or in a directory not writable, where git would commit a file
  taken out that it could not take out. Begun and failed, it is taken back.
- It is not defined where the operation was `restore`: taken back, a change
  by hand would be in abo's last commit (§8, P3).
- It is not defined where the operation issued an invoice or a credit note:
  one issued may be with the customer already, and is cancelled by a credit
  note (F5), not taken back. An external invoice, or its credit note, abo
  did not send: undo takes it back, and, being the last operation, no
  invoice abo issued came after it.

This replaces today's undo, which reverses the text of any past commit. Over a
state, "the last operation" is well defined; "the text of an old commit,
reversed" is not, and is where the chains the verification runs found came
from: settled twice, paid more than owed, a reversal naming what is gone, a
statement over postings no longer cleared. Undo of an undo is redo of the
last operation, and is allowed while nothing has happened since.

### 5.4 The log

Each operation writes its line into the message of the commit it makes: the
command as it would be typed, and the stamp as the commit's author and date.
A document is named where it is filed, so the bytes the command reads are in
the commit beside it. The log is a record of what was done, not a source of
the state: the state is read from the files alone. After its commands,
the message names the commit's tree and its parent, `: abo-tree <tree>
<parent>`, the parent left out where the commit has none, a line the shell
that runs them does nothing with and git keeps. A commit is abo's where its
message names its own tree and its own first parent; a message that names a
tree alone, as abo's did before they named parents, where it names its own
tree. A commit with abo's message and another tree or another parent,
amended by hand, made again with its message, or rebased onto another
commit, is not abo's, and undo does not take it back; one reworded keeps
both, and is abo's (P1). abo's last commit reworded, a commit of abo's
with its tree and its parent, is abo's last commit from then on:
`refs/abo/last` moves to it, and undo takes it back. An entry with an id abo's last
commit does not hold, written by such a commit or any commit by hand, is
none of abo's, whatever its tags: a protected difference, which `abo
restore` takes out (§8, P3). abo records its last commit as
`refs/abo/last`, in `.git` alone, and reads
what its commits gave — the highest id, the invoice numbers, the closed
date — from that commit and those before it, not from HEAD's history:
abo's commit amended, reworded, squashed or reset away by hand is still
what abo gave. Books cloned, which have no such ref, take the latest
commit of abo's in HEAD's history as abo's last commit; a later commit of
abo's taken in on one line of history moves the ref to it (§8, P4).
Replayed, it makes the same state (G-O8), but for what no command holds:
an invoice PDF made again, and what a commit abo did not make changed. So
the git history, not the log, is what restores a state.

Two or three operations may be made as one change: each applied to the
state the one before leaves, each checked as if alone, none made if any is
refused. The change is one commit, and undo takes back all, as the change
was one. It is logged as one line, the one command that makes it all, so
that the log, run again, makes it as one change, and an undo of it takes
back what the undo it records took back:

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
  filed, `--signed` its date, and `--replaces`.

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

## 6. What changes for workflows

Six workflows change shape under the model:

- **Settling** (B6). An invoice or a bill is settled when its payments reach
  what it owes; nothing marks it. A payment booked without naming what it pays
  is reverted and booked again as a payment. A debt that will not be paid in
  full is written off (`write_off`), the rest moved to an account chosen for
  it, so that the payable or receivable and what Bills and Invoices show open
  agree.
- **Declaring an account, a commodity or a price** (A2). By `abo account`,
  `abo commodity` and `abo price`, and their page in the browser, not by
  editing `accounts.journal`, which abo alone writes.
- **Closing a period, and every other setting** (F6). By `abo config`, not by
  editing `abo.toml`; a period closed is not reopened (N6).
- **Undo** (F2). Only the last change, while nothing has happened since.
  Anything older is reverted.
- **Correcting an invoice that has been paid** (F5). Its payments are reverted
  first; then it is credited (I-R3). Today a credit note is taken with
  payments standing, and leaves the receivable below nought.
- **Recording a statement** (D1). Ticking off what the statement shows is part
  of recording it: the ticks stay on the page until **Record**, which commits
  the statement and what it clears together. Once per account, commodity and
  date.

---

## 7. The canonical form

### 7.1 Files

```
abo.toml                     # the configuration, written by render
journal/main.journal         # includes accounts.journal, then each year, in order; then, when the last id given is a gap, `; next id: N`
journal/accounts.journal     # declarations, written by render
journal/2026.journal         # the year's entries and statements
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

`render` writes the text files: `abo.toml`, the journal, each invoice's and
credit note's `.json`, `partners.toml`, each agreement's `.toml`, and the two
indexes: `bills/index`, a line for each bill's or plain entry's document, `<hash> <path>
<entry id or ->`, and `contracts/index`, a line for each agreement's, `<hash> <path>
<agreement>/<version>`, each in the order of the hashes. An invoice's
`.json` holds its content and its PDF's hash; a credit note's, its note and its
PDF's hash. The two kinds of binary file are not rendered — a bill's document
is kept as it came, an invoice's PDF as it was made — and the state holds the
hash of each, so `parse` can tell one that is missing or changed.

Every file above is in the books' git repository, and committed with the
operation that writes it: an agreement's `.toml` and its documents under
`contracts/` as much as the journal.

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
- A posting with a cost has it after the amount, unsigned: `-250.00 USD @@
  230.00 EUR`.
- One blank line after each entry. hledger begins an entry at its date
  line, not at a blank line, and abo reads a year's journal so (§8): a
  blank line missing, or one too many, is a matter of form.
- No line ends in a space or a tab. A line of a year's journal is read
  as hledger reads it: a line under a date line is indented by any spaces
  and tabs, one at least, and the whitespace at a line's end is none, as
  a comment's text ends in none (§5). Four spaces are the canonical
  indentation; other indentation, and whitespace at a line's end, are a
  matter of form, said at their line, which tidying writes as abo writes
  it.

The kind is written as tags, and read back from them:

| Kind | Tags |
|---|---|
| `Plain` | `agreement: <id>` and `partner: <id>`, where its link has them |
| `Bill` | `bill:`, then `number: <text>`, `due: <date>` and `partner: <id>` where given; then its comments |
| `Invoice` | `invoice: <number>`, then `agreement: <id>` and `partner: <id>` where it has them; then its comments; its content in its `.json` |
| `CreditNote` | `invoice: <number>`, `credits: <id>` |
| `Payment` | `pays: <id>` |
| `Reversal` | `reverses: <id>` |

A bill's or an invoice's comments follow its tags, by id: each the tag
`comment: <id>`, then a line for each line of its text, `    ;   <line>`,
or `    ;` for a blank one:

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

A comment's line is read as every line under a date line is: the
whitespace before its `;` is any, four spaces canonical, and the
whitespace at its end none; and so is the `; id:` line. A tag line, under
the date line and above the first posting, is read as hledger reads it:
`; comment:2` and `;id: 1` are the tags `comment: 2` and `id: 1`, the
spaces after `;` and about the colon form, which tidying writes as abo
writes them. A tag's value ends at its first comma, every tag's, as
hledger reads it: `; comment: 1,` is the tag `comment: 1`, the comma form;
what follows the comma, `; partner: bobs, notes here`, is the person's, a
note on the entry (§2.11), never dropped, which tidying writes on a line of
its own. A value given to a tag abo writes with none, `; bill: urgent`, is
no form: the entry's tags differ, a protected difference (§8, P3). A line whose `;` is followed by three spaces or more is no
tag line: a line of a comment's text in its form, or a note. Which comment
a line of text is of, and which lines are tags, §2.11 says.

hledger reads a tag wherever a word is followed by a colon in a comment, and
so would read `Note: id: 7` in a comment's text as two tags of the entry,
one of them a second id. A colon in the text is therefore written `꞉`
(U+A789), which hledger reads as a letter, and `parse` reads back as a
colon; I-N1 keeps U+A789 out of the text, so that each is read back as
written.

An entry names another by its id. What that id is — an invoice's number, a
bill's issuer — is in the description abo writes for the entry ("Pay Invoice
2026-0017 | Customer One"), for a person reading the journal. A description abo
writes begins with a word of its own — Invoice, Credit note, Pay, Write off,
Revert — so that a customer named `(Acme) GmbH` or `*Star Ltd` is not read by
hledger as a code or a status; a `;` in a name is written `,` there, and kept
as given in the invoice's content.

A derived value written out — an invoice's postings and number, a reversal's
postings, a statement's assertion — is written for hledger and for a person
reading; `parse` does not read it as a fact. A file whose written value
differs from the derived one is not canonical (§8).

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
  `commodity 1000.00 EUR`, `commodity 1000. JPY`. hledger takes the last
  point or comma as the decimal mark, so `commodity 1.000,00 EUR` has 2
  places, as abo reads it too, and makes hledger read every amount with a
  comma: written otherwise than abo writes it, mended by hand.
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
- A cost is a total, `@@`; a unit price, `@`, is not canonical.
- Tag names are in lower case. hledger matches tag names regardless of case,
  so `Invoice:` would be an invoice to hledger and not to abo: canonical form
  has only lower case, and `parse` reports anything else.
- Nothing but entries and comments abo writes: no `include` but main's, no
  `alias`, no automated or periodic transactions, no hledger directive that
  changes how what follows is read.

### 7.5 abo.toml

Written by `render` from `config`, keys in a fixed order, values
in their canonical forms (an IBAN in groups of four, a BIC in capitals). In
`abo.toml` and the `.json` files a number is written in its shortest form,
`8.1`, not `8.10`, so that one value is one text. Only
abo writes it: every change goes through `abo config`, `abo company` and `abo
payment-options`; a comment written in it by hand, like any other hand edit,
is a problem `parse` reports (§8), and holds every change up until mended.

**Its format across versions of abo.** A key's *default* is the value abo
takes when the key is absent. Three rules:

1. A key added to `abo.toml` has a default, and that default is what abo did
   before the key was added.
2. abo writes a key added after the first format only when its value is not
   its default.
3. abo refuses an `abo.toml` that holds a key, or a value, it does not know,
   and says that a newer abo may have written it.

Books written by an older abo then read in a newer one as they were written:
each key added since is absent, so it is read at its default, which is what
the older abo did; and the newer abo writes the same text for them, so
nothing in them is not canonical. Books written by a newer abo read in an older
one exactly when they use nothing added since: a key at its default is absent,
and one that is not is refused by rule 3, since ignoring it would change
what the books say. Changing a key's default, a value's meaning, or a key's
name is outside the rules: it is made as a new key, or as a migration.

`company.cost_method` (fifo, average) is the first key added. For a while abo
wrote it at its default too, `cost_method = "fifo"`; a line that holds a key
at its default and that `render` does not write is therefore canonical too
(§8), and the next change abo makes writes the file without it. The format of
fresh books' `abo.toml` is frozen in `src/model/format/abo.toml`, and a test
holds `render` to it, so that a change to it is made on purpose.

`bill.payable` is the second. It breaks two rules on purpose. `abo init`
writes it, though fresh books' default would give the same account, so
that the payable is the configuration's, never a name's: against rule 2,
so books opened by this abo are refused by an older one, which does not
know the key (rule 3). And its default breaks rule 1: before it, the payable was the liability the last bill was
owed on, so that the same postings booked one way or another as earlier
bills had gone (G-O13). Absent, it is the first declared liability whose
name holds `payable`, and owes in its own name or in its accounts in
commodities: what abo did before any bill was booked, and never what
earlier bills did.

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

## 8. Reading what abo did not write

`read` reads every file into a state and a list of problems. A problem is a
place — file and line — and what is wrong with it: not readable (`parse` fails
there), breaking an invariant (`check` names it), or not canonical. Files are
canonical exactly when `render(parse(files)) = files`, so that last list needs
no rules of its own: it is where the two differ. One exception: a line of
`abo.toml` that holds a key at its default and that `render` does not write
(§7.5).

An entry typed by hand — a block of a year's journal with no `; id:` and
no statement's tag, or an entry in `main.journal` — is read as hledger reads
it, `hledger print -O json` of the files, and only so: its date,
description, postings, amounts and costs are hledger's, its comments
hledger's too. abo has no reader of its own for text it did not write, so
the two cannot read it apart. What hledger reads that abo keeps nowhere —
a code, a second date, a virtual posting, a balance assertion — is refused
at its line; an entry hledger cannot read, one that does not balance say,
is so read by abo neither: the books cannot be read, and the problem is
hledger's reason at its line. A tag of abo's own on an entry typed by hand,
in `main.journal` as in a year's journal, is a problem at its line, as in a
note (§2.11): the books are read, and nothing is changed until it is taken
out by hand.

Where files are not canonical, hledger's reading of them is compared with
its reading of `render(parse(files))` without the comments abo keeps (§2.11):
for each entry, its date, its description, and each posting's account,
dates, amounts, costs and balance assertion. A difference is a problem,
mended by hand, as tidy would change what hledger reads; files hledger
cannot read at all are said, and tidy writes them as abo reads them.
Whether a year's journal is included is hledger's answer, `hledger files`,
not abo's reading of include paths.

**Changes between abo's commits.** abo's last commit is the one
`refs/abo/last` names (§5.4). What a person may change by hand, committed
or not, and what abo does with what they change otherwise:

- **P0. Bytes, not git's reading of them.** A file is what its bytes
  are: abo compares the bytes on disk with HEAD's, and with
  `refs/abo/last`'s, itself, never through git's stat cache nor its
  line-ending conversion. A copy whose git converts line endings —
  `core.autocrlf` true or input, or a `text`, `eol` or `crlf` attribute
  on a file of the books — is said so, with the setting to turn off; a
  file it wrote otherwise than its commit holds is a change not committed,
  differing in its line endings alone, which is mended by writing it again
  as HEAD holds it (`git rm --cached`, then `git checkout HEAD --`), as
  git's own restore, trusting its cache, writes nothing.
- **P1. Trees, not histories.** abo compares the files at HEAD, and on
  disk, with the files at `refs/abo/last`, and reads no other commit: no
  history of a file, no reflog. How HEAD came to hold what it holds —
  amended, rebased, reset, squashed — is not abo's to read; what it holds
  is. Two things that are no comparison are read from HEAD's history: who
  wrote a comment (§2.10), and a comment's text where no line of it under
  its tag says something (§8).
- **P2. What abo writes, abo alone changes.** These are abo's: every entry
  with an id, and every entry and every price dated on or before
  `company.closed_through`; `abo.toml`; `partners.toml`, `contracts/`, and the indexes; an invoice's
  `.json` and PDF, and every document filed; and every declaration and
  price `refs/abo/last` holds. Every file under `bills/` and `contracts/`
  but abo's own there — `bills/index`, `contracts/index` and an
  agreement's `contracts/<id>.toml` (§7.6) — is a document, whatever its
  name: a `.keep`, an `index` or a `.json` in a directory below them too.
  A document is filed where a line of its index names it, and abo commits
  no other. A person adds, by hand: entries without an
  id dated after `company.closed_through`, which `abo tidy` books as `abo
  post` would; declarations not there before, and prices not there before
  dated after `company.closed_through`; notes, in the
  places §2.11 names, none holding a tag of abo's own; and the text of a
  comment (§2.10), whose author is then whoever edited it. A comment added,
  taken out or moved to another entry by hand is abo's: `abo comment` and `abo uncomment` do
  that.
- **P3. A difference in what is abo's holds every change up.** A
  *protected difference* is one between the files and `refs/abo/last`'s in
  what P2 names abo's: an entry changed or taken out, an entry with an id
  `refs/abo/last` does not hold added, a document or a `.json` changed or
  not committed, an invoice's `.json` or PDF it does not hold added, a
  document under `bills/` or `contracts/` committed that no line of its
  index at `refs/abo/last` names, a comment no line of whose text under its
  tag says something, a comment moved to another entry, a setting or a
  declaration changed, a price dated on or before `company.closed_through`
  added. An index is
  compared line for line as written, not as read: a line's path changed
  by hand is a protected difference, whatever it says of the books, and
  so are its line endings, a carriage return or the last newline, which
  `abo restore` puts back byte for byte.
  While one stands, abo makes no change but `abo restore`, tidying
  included; reading goes on. `abo restore` puts back each part that
  differs as `refs/abo/last` holds it — an entry as an entry, among the
  others of its file, an entry with an id it does not hold taken out, an
  invoice's file it does not hold and a document no line of its index
  names taken out, a price it does not hold dated on or before
  `company.closed_through` taken out, and a file abo's alone
  whole, an index line for line — and commits that as a
  change of abo's. As no other change is made, `refs/abo/last` does not move
  while one stands, and a hand change is never taken in by abo's next
  commit. Every protected difference is said with the one mend, `abo
  restore`. An entry meant otherwise is changed as abo changes one: `abo
  revert`, and booked again.
- **P4. One line of history.** The books have one copy that changes them;
  every other copy takes its commits by fast-forward only (`git pull
  --ff-only`). Before any file is compared, abo compares where HEAD and
  `refs/abo/last` are:
  1. `refs/abo/last` is HEAD, or an ancestor of it: commits by hand on top
     of abo's last, compared by P3; a later commit of abo's on that line,
     taken in as a pull does, or abo's last commit reworded (§5.4), is
     abo's last commit from then on.
  2. HEAD is an ancestor of `refs/abo/last`: HEAD moved back, by a reset or
     a branch checked out. `abo restore` moves it forward to abo's last
     commit, as `git merge --ff-only` does, and loses nothing. So too where
     what is not committed is abo's own change, left staged or on disk by
     `git reset --soft` or `--mixed`: every file HEAD and abo's last commit
     differ in is on disk as abo's last commit holds it, and no other file
     changed. That is no change of anyone else's, and is not said as one:
     HEAD and git's index are moved forward, the files left as they are.
  3. Otherwise HEAD and abo's last commit are on two lines: a branch with
     commits of its own, a reset onto another copy's line, a merge. Two
     lines are mended one way: HEAD back to this copy's own line, at its
     last commit before the other line joined it, named by its hash (`git
     reset --hard <hash>`, or its branch checked out). That commit is the
     latest on HEAD's first parents whose history holds abo's last commit,
     with no commit of abo's off that commit's line and no merge of two
     lines since: a merge's first parent, where this copy pulled the other
     line in; else abo's last commit. A commit by hand on this copy's own
     line after abo's last is so kept, and compared by P3. A change of
     the other line is made again by whoever made it, in a fresh clone of
     the books so mended. abo makes no change until then, `abo restore`
     included. This is said before the books are read, so a merge whose
     files cannot be read is said as two lines.
  So no id or invoice number is given twice, and restore never writes one
  line's content onto another. Books cloned have no `refs/abo/last`: the
  first abo to open them takes as abo's last commit the latest commit of
  abo's in HEAD's history, and compares the commits by hand after it by
  P3; where that history holds none, HEAD.

How these are read, where they leave a choice. A commit of abo's is one
whose message names its own tree and parent (§5.4): one made again on
another parent, as a rebase onto another copy's line makes one, with its
own side kept where the two conflict, is a commit by hand, and what it
changes of abo's is a protected difference (P3); `refs/abo/last` moves to the
latest such commit HEAD's history holds above it, or to abo's last commit
reworded, and commits by hand between are compared as HEAD is.

A *block* of a year's journal is a date line, with the indented lines
under it and the lines of their own begun by `;`, `#` or `*` directly above
it; a date line is any line at the line's start that is no comment, as
hledger begins an entry at each. A blank line, or one of spaces alone, ends a block
and begins none. One missing between two entries, or one too many, is a
matter of form, which tidying writes as abo writes it, and changes nothing
compared. A line at the line's start begun by no date, directly under a
block's lines and above none that begins a block, as `7` typed before a
posting's account, is a line of that block, garbled: the entry differs,
and `abo restore` puts it back. One that stands alone, as `:` typed on
the blank line between two entries, is a block of no entry: hledger
cannot read it, and it is said at its line; `abo restore` writes nothing
in its place. abo reads a line of a block as hledger does (§7.2): its
indentation, any spaces and tabs, and the whitespace at its end are form.
A line of a block that abo cannot read is said at that line; what the
entry as a whole breaks, at its date line. A line under the date line
that is no tag, no line of a comment's text and no posting — no account
and amount before its `;`, as `7` typed before a comment's text — is
garbled: `abo restore` writes what follows its `;` as a note (§2.11),
under the posting above it, or, where none is above it, under the date
line; the rest of the line it writes nowhere.

An entry is compared as read: its date,
description, postings and tags, its comments apart; an invoice's or credit
note's postings, which follow from what it says, as written. An invoice's
`.json` is compared as what it says, not how it is laid out. A document is
compared as HEAD's tree holds it; one changed on disk alone is a change not
committed. `abo restore` waits, as every command does, on a change not
committed, which its commit would take in. It writes what is
abo's of an entry's block as `refs/abo/last` holds it — its date,
description, postings, tags and comments (§2.10) — where its date and id
place it among the others; one placed after the year's last entry, above
the year's end, the lines of their own after that entry (§2.11), which
stay last. A comment's text is a person's (P2): it is
the block's lines of that comment's text (§2.11), where one of them says
something; where none does, the lines of its text on another entry's
block, where one of them says something: the entry a comment is on is
abo's, and a comment moved by hand to another entry is a difference, which
`abo restore` puts back on its entry, its text the person's, and takes out
of the other; where none does there either, as where its line was taken
out, moved above its tag or garbled, it is the text of the latest commit in HEAD's
history where a line of it did, or, where none did, the text
`refs/abo/last` holds. A comment's tag written twice in a block is one tag, and a line of its
text under the second that the text under the first holds is one line: a
comment pasted twice is the comment once. The notes on the entry (§2.11) stay as the files hold
them, above it, on its date line, under it and on each posting by its
place, one on a posting it does not hold under its last; so does a line of
a comment's text that §2.11 reads as a note, never dropped. A note that
says, as abo writes it, one of the entry's tags or a line of its
comments' text that `abo restore` writes and the block holds nowhere else,
as a tag line moved above `; id:`, an id line joined to the date line, or
the tag lines under an id line taken out, is that line, moved: it is
written in its place, and not kept as a note beside it. An entry taken
out whose date, description and postings a block still says, under an id
abo's last commit does not hold, or none, or a `; id:` line that gives no
id, or the id of another entry whose block says otherwise, is that block,
written back, the notes on it kept as on a block of its id. A block of
an entry's id that says what the block of another id it holds said in
abo's last commit, and not what the entry's said, is that other entry's:
the lines of the entry's own there — its id line, tags and comments, as
abo's last commit holds them and not as it holds the other's — are taken
out of it, the block and its notes stay with the other entry, and the
entry is written back from the block that says what its block said, as
above, where one does. In a block with
no `; id:` line, a line under the date line whose comment is `id` with one
word at most after it, as `; id 2`, is its id line garbled, not a note;
so is one with a posting typed before its `;`, as ` 7  ; id: 3`, which is
no posting either; and a `; id:` line with more after its id, as a
posting run into it, gives that id. A block so garbled is of the id its line gives, where
abo's last commit holds that entry and no other block is of it: `abo
restore` writes the entry in its place, never beside it.
A year's journal it writes is included in `main.journal`. A block is of
each id its `; id:` lines between its date line and its first posting
give. A block of an id abo's last commit holds
is abo's, whatever its tags say: one whose tags were changed to name no
kind, or another, or that was given a second `; id:` line, is put back. Its tags are its
lines from its `; id:` line to its first posting; one above `; id:` is a
note (§2.11): a tag line moved there is put back under `; id:`, as above,
and a note there that holds a tag of abo's own the entry has otherwise,
or not at all, is kept and said at its line.
More than one block of one id, as a copy of the block leaves, or a commit
of another copy taken in by fast-forward, is a protected difference: the
entry is put back as abo's last commit holds it, and the other blocks are
taken out. An entry with an id abo's last commit does not hold, added by
hand, is a protected difference, whatever its tags say, and `abo restore`
takes it out; a person adds an entry without an id (P2). abo's last commit
holds no entry in `main.journal`: an entry there with an `id:` tag is one
with an id it does not hold. Where HEAD's history does not
hold abo's last commit, as on a line by hand beside it, `abo restore`
commits with two parents, HEAD and abo's last commit, and the tree it
puts back: HEAD's history then holds abo's last commit, and the line
that holds it, pulled or checked out later, is not a second line. A merge of two lines is mended in
the copy that made it, HEAD back to its own line, as P4 says.
`abo restore` is undone by nothing (§5.3).
Two lines (P4, 3) are two that each hold commits of abo's: HEAD's history
holds one that is not abo's last commit, nor one after it, nor abo's last
commit reworded (§5.4), as a reset onto
another copy's line or a merge of it leaves; or a merge joins two lines
that each hold commits of abo's since their common one. A line of commits
by hand alone beside abo's last commit, as an amend or a squash of abo's
commit leaves, is compared by P3, as P1 says. Where the books cannot be
read, `abo restore` puts back each file abo alone writes and each
document, an invoice's file abo's last commit does not hold taken out,
and each block of abo's whose date, description, postings or tags differ
from abo's last commit's, or whose id another block has too, without the
books read; the books so put back read, it puts back in the same commit
every other part that differs from abo's last commit, as on books read.
One commit: a second would make abo's last commit one that holds what the
first left.
Read or not, if the books, so put back, cannot be read, what cannot be read
is a person's: `abo restore` writes nothing, and says what cannot be read,
at its line.

What follows are cases of these.

- **An invoice taken out by hand is put back.** An invoice number abo's
  last commit held, issued by abo or claimed by an invoice written
  elsewhere, and no longer held, was taken out by hand, as with `git
  revert`: a problem every change, tidy too, waits on until `abo restore`
  puts it back as it was (G-I3). So is an issued invoice's date changed by hand. And a
  `company.closed_through` earlier than abo's last commit held, moved
  back by hand: put back (N6, G-P1). A change not committed that does any
  of these breaks the books, and is mended by hand, not committed as it
  is. abo's last commit is the one `refs/abo/last` names (§5.4), never
  git's reflog: a commit of abo's amended, squashed or moved back over by
  hand, as by `git reset --hard`, still holds what it gave, and what it
  held is put back. Books checked out at another branch are compared with
  abo's last commit all the same. Books cloned lose the ref, and with it
  what a commit of abo's that HEAD's history no longer holds gave.
- **What abo offers is tried first.** An offer is an `abo` command a
  text abo says names in backticks — a line of `abo check`, a refusal,
  any other message — that begins a clause after a `;`, a `:` or `, or`,
  alone or after `then` or a phrase set off by a comma, or that heads a
  line, alone or set off by a comma or a bracket. One that heads a
  sentence saying what it does, stands within a clause, or is the command
  run named in its own message, is what the line says, and no offer. Every offer is
  run on a copy of the books before it is named, by one gate over the
  whole text; so is an account offered in place of one typed. It runs if
  abo takes it and, where it changes the books, it changes something: an
  offer to change what is so already is none. One that would not run
  alone is named with what it runs after, where that was tried on a copy
  and runs: what is not committed committed, said "once committed";
  another command the same text offers, said "after" it; or both.
  Otherwise it is not offered: the line ends before its clause, and a
  line it heads is left out. Not tried are a command named, not given —
  `abo post` with none of what it takes —, one with a placeholder no
  number stands for, `<date>` say, and `abo check`, which says the text.
  Each command, and each sequence, is tried once a run.
- **Reading never stops on a problem.** Pages and reports show the books, and
  every page says that the books hold problems, with a link to the list.
  Where hledger reads an account otherwise than abo, a report is hledger's
  throughout: its figure there, and the totals made of it.
- **On books that break a rule, an operation is made only if it mends.** It
  is refused for a violation the books after it hold and the books before it
  did not; and while the books before it hold a violation, it is made only
  if the books after it hold fewer. So declaring an account in use that
  books from before do not declare goes ahead; an entry booked on top of
  one that does not balance does not. While text is not as abo writes it,
  nothing is changed until `abo tidy` has written it so, and said what it
  changed: a change would rewrite it unasked.
- **Changes not committed hold every operation up, tidying included.** abo
  commits every change it makes, so a change not committed is someone
  else's, and theirs to settle: abo asks them to commit it themselves or to
  take it out, naming the files and the git commands, and changes nothing
  until they have. It says what the change breaks against the last commit,
  for information, and offers no abo command as a way out of it: abo's
  commit would sign the change as abo's own.
- **`abo check`** lists the problems, each at its file and line — an entry at
  its date line, an account where it is first posted to, a statement at its
  own line — and says how each is mended: changes not committed, by settling
  them first; then an undeclared account by declaring it, what is not
  canonical by tidying, the rest by hand at the line named, and committed.
- **`abo tidy`** rewrites what is committed canonically, as one commit, and
  says what remains that tidying cannot mend. It drops nothing a person
  wrote. A comment in a year's journal or in `accounts.journal` is kept
  (§2.11), and tidying writes it back in its place. One abo keeps none of
  — on a statement, on a line of its own in `main.journal`, a `#` comment
  in a TOML file — parse reads past, so the books are read and reports
  run, and says as a problem; tidying waits until it is taken out by
  hand. So for a journal
  abo does not write, included by hand; for a year's journal main.journal
  does not include, which abo reads as hledger does, not at all; and for
  what differs from abo's last commit in what abo alone writes, which
  `abo restore` puts back (P3). It writes no books that break a rule, as hledger
  might then read them no longer, nor books abo cannot read; and it takes in an entry typed by hand
  only as `abo post` would book it, every condition met (N1, N2, N7, N15
  and the rest), or not at all.
- **The books are a git repository of their own**, `.git` at their root,
  and a journal or other state git does not track is a change not
  committed, holding every operation up, tidying included: said so, with
  its mends, to commit it or to take it out, whether the books can be read
  or not, and whatever its path, an agreement's `contracts/<id>.toml`
  too. `abo restore` is never offered for it, and writes nothing while it
  stands: it would commit or delete a file no commit holds. A document
  committed under `bills/` or `contracts/` that no line of its index at
  abo's last commit names is a protected difference (P3), as abo commits
  none such: `abo restore` takes it out. One whose line was taken out of
  the index by hand is the index's: `abo restore` puts the line back. The
  index it compares with is abo's last commit's, and it puts that index
  back line for line, so it never commits a line abo's last commit lacks.

This replaces both today's refusal to read an `abo.toml` it would not have
written, and its sweeping a hand edit into its own commit.

---

## 9. Books from before

Books written before the model — under rules 1 to 4 — are not migrated: no real
books were written then, only the demo, which is rebuilt on every start, and
the tests', which are rebuilt with the code. `parse` reads such books as far as
it can and reports the rest as not canonical (§8). Should real books from before
ever turn up, a converter is written then, for what they hold.

With the model, one set of invariants holds, and the 76 rule-version switches are gone.

---

## 10. What the model does not cover

- **Templates** (`templates/*.typ`) are the company's, edited by hand, and not
  part of the state. An invoice's content and its PDF's hash are.
- **Corporate documents** (`corporate/…`) — the articles, a registry extract,
  the minutes of a general meeting — are files in a tree of directories the
  company arranges as it likes. They are not `Document`s (§2.5): no hash is
  held, no path is derived, and nothing in the state names one. `parse`
  reads nothing under `corporate/`, so no file there is a problem (§8), and
  books with no `corporate/` read as before; an `abo.toml` there is a file
  kept, and abo run below it finds the books above it.

  `abo corporate add`, `mkdir`, `mv` and `rm` change the tree and nothing
  else (DESIGN §7). They are not operations, but are kept as operations are:
  each is one commit, its command logged (§5.4) and made again by the log
  (G-O8). `add` logs each file by the path it landed at in the books, and
  the log reads its bytes from that commit. Undo takes one back while it is
  the last change, as it takes back any of abo's. Every directory under
  `corporate/` holds an empty `.keep`, which each of these commands writes
  into every directory that lacks one, so that a directory stays until it
  is removed, whether files are in it or not: git keeps no directory
  without a file. G-C1 says which paths abo writes.

  What is not committed is not the tree. A change not committed under
  `corporate/` holds every operation up, as one anywhere in the books does
  (§8), and `abo check` says so. A file there that git does not track holds
  nothing up, is never written over, and stays when the directory it is in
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
- **The log** and the rest of `.abo/` are working state, as today.
- **Reports** are functions of the state, not part of it.
- **Users** are the gateway's (DESIGN §8): the author of a commit is the person
  the gateway names, and no state.
- **Payroll** is booked, not computed: a salary is a posting template on the
  employee's agreement, and what is withheld and owed on it is said there, by
  whoever runs payroll. Agreements hold invoice templates alone today, so the
  entry is booked by hand from the payslip.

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
makes of a decimal, a date or a string. Failing plans proptest found are kept
in `proptest-regressions/`, and run first every time. `PROPTEST_CASES` sets how
many plans each property draws; 256 by default, and 48 for hledger's.

The commands are tested the same way, through the binary
(`src/cli_tests.rs`): the model tests' plans, run as `abo` commands in books
`abo init` opened, beside `model::apply` on the same operations. After every
step, abo and the model agree on whether it is taken; the files on disk are
what `render` writes for the model's state; and a refusal names the model's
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
