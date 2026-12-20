# What a change came to is kept

Text for MODEL.md, proposed 2026-12-20. No code yet. Each part names the
sections it replaces; it goes into them as the code does, and this file then
goes.

## 1. Definitions (§1, §5.4)

**An outcome** is a value that is booked or printed, and that abo works out as
it makes a change by a rule that rounds, chooses, counts or takes a default. A field of the state is an *input*, a *check* or an *outcome*. An
outcome is worked out once, by the abo that makes the change, and kept.

A value that is neither kept nor typed is a sum, a difference or a comparison
of values that are: a balance, what is open on a debt, whether it is settled.

**The state as an object.** `obj(m)` is the state `m` written as one JSON
object. Each map of §2.1 is an object under its name, by its keys; each set,
an object by its members, each with the value `{}`; each number a string in
its shortest form, so that −3 and −3.00 are written alike; a field with no value is left out. No value is `null`.

**A difference.** For objects `a` and `b`, `diff(a, b)` is the object that
holds, for each name `k`:

- `null`, where `a` has `k` and `b` has not;
- `diff(a.k, b.k)`, where both are objects and they differ;
- `b.k`, where `b` has `k`, and `a` has not or has another value there, one of
  the two being no object;
- and nothing, where they are equal.

`patch(a, d)` is the JSON merge patch of RFC 7396, and as no value is `null`,

    patch(a, diff(a, b)) = b        for all a, b.

**The result** of a change that takes the books from `m` to `n` is
`diff(obj(m), obj(n))`. The line of the log that records the change holds it.

**Replay.** With `r₁ … rₖ` the results of a log's lines, in order,

    obj(replay(log)) = patch(… patch(patch({}, r₁), r₂) …, rₖ).

Replay reads no command, applies no operation, and works out no amount.

## 2. A line of the log (§5.4)

A line is ten fields, separated by tabs. The first seven are as now: date,
name, email, user, before, file, id. Then:

| Field | What it holds |
|---|---|
| command | the command, resolved, as now: what was asked |
| what | what the change did, as its commit's subject says it |
| result | the result of the change, as JSON on one line, names in order |

A bill of 12.00 EUR, the first entry of its books:

    abo bill --date=2026-01-15 --desc=Pens -- 'Expenses:General  12.00 EUR' 'Liabilities:Payable  -12.00 EUR'
    Book bill 1: Pens
    {"accounts":{"Liabilities:Payable:EUR":{}},"entries":{"1":{"bill":{},"date":"2026-01-15","description":"Pens","postings":[["Expenses:General","12.00 EUR"],["Liabilities:Payable:EUR","-12.00 EUR"]]}},"ids":1}

(The names of the fields are settled with the code.)

`before` is the hash of the whole line above, its result included, so a result
changed later breaks the chain.

What follows, with no rule of its own:

| Line | Its result |
|---|---|
| the first: `abo init`, or `abo upgrade` of books from before the log | the whole state, as the books before it are `{}` |
| an undo | what puts back each value the change above it replaced, and takes out what it added; `ids`, the highest id given, stays |
| an undo of an undo | the same |
| a command under `corporate/` | `{}` |
| a comment | the comment, with who wrote it and when |
| several operations as one change | one result: the books before the first and after the last |

**The command is kept** for three uses: a person reads what was asked; the
commit's message holds it; and a change that waits is made again from it on
other books (§5.6), where it has another result. Replay does not read it. The
result of a change that waits is never applied to other books than those it
was made on.

**Command and result agree** when the line is written: before the commit is
made, the command is read back and applied to the books before it, and the
result is patched onto them. Where either gives other books than the change,
nothing is made. After that the result is what the books are. So the property
that the log's commands make the same books again (G-O8) is of one abo, the
one that wrote them.

## 3. The outcomes kept (§2.4, §2.5, §2.7, §2.9)

| Outcome | Now | Then |
|---|---|---|
| a posting's account, worth and lots; the exchange posting | kept in the state, worked out again at each replay | kept |
| the postings of an invoice abo issued | worked out at each reading, from what it says | kept in the entry, as every other kind's are |
| an invoice's line amounts, net, VAT and total, and net and VAT in the company's currency | worked out at each reading | kept with its content, as printed |
| the number of an invoice or a credit note | counted at each reading | kept, as printed |
| the version an invoice is under, issued by abo or not | the version in force on the day it is for, found at each reading | kept with the invoice; none, where no version was in force |

The rules that give them stay as they are, and are read when a change is made
and at no other time. The number is still the lowest that no entry of its year
claims or has. A credit note's amounts are its invoice's, negated.

Not kept, as neither is booked or printed: how the files are written out
(`render`), and at which path a document stands. A path worked out otherwise
names no file, or one of another hash, and abo says so at the next command
(§8); an amount worked out otherwise would be said by nothing.

**Invariants.** An invoice's kept total is its net and its VAT; its postings
sum to nought, as every entry's do (I-E1); no two invoices or credit notes of
a year have one number; a version kept is one its agreement has (I-T2). No
invariant works out an amount again and compares it
with the one kept: books are not wrong because an abo rounded otherwise.

## 4. What goes

- **N10**, in both its parts. It is there because the version was derived
  (§2.9), and no guarantee needs it once the version is kept. An external
  invoice that stands again is under the version it was booked under. A new
  version may take effect on a day already invoiced: what was issued keeps its
  version and its amounts, and the next invoice takes the new terms. `abo
  agreement amend` and the page say which standing invoices are for that day
  or a later one, and under which version they stay: a note, no refusal, as
  the day may be a slip.
- **`opening.json`**, and the check that it is there: the first line holds the
  state.
- **`parse`**, the reading of abo's own files back into the state. The opening
  and the state kept in `.abo/` were its uses; both are objects now. The old
  reader of `abo upgrade` stays until the upgrade goes.
- The lines of seven and eight fields, and the undo that names no change. No
  books hold one: master writes no log.
- The promise of §7.5 that a later abo reads a logged command as it was meant.
  Nothing depends on it.

**The state kept in `.abo/`** is `obj(m)`, for the last line and the one
before it, by the hash of the log. No rule of abo's is in it, so it is the
same whichever abo wrote it.

## 5. Guarantees (§3)

- **G-F1** abo's files say the state: each is what `render(replay(log))`
  writes; and `replay` gives back the state each change was made to:
  `patch(a, diff(a, b)) = b`, over books drawn at random.
- **G-F6** What is booked does not depend on which abo reads it. Replay
  applies no rule, so a log gives every abo that reads its fields the same
  state. An abo that meets a field it does not know says that a newer abo may
  have written it, and changes nothing. A field added later is left out where
  it has the value that books without it had.
- **G-T3** An invoice under an agreement is to one of its parties, and stays
  under the version it was issued under.
- **G-O8** as now, of the abo that wrote the log.

How G-F6 is kept: the rules that give the outcomes of §3 are private to the
module that applies an operation, so that no other code can call them, replay,
`check`, the pages and the reports among it: the compiler refuses it. What
else wants such a value before it is booked, a preview or a form, applies the
operation and reads the state it gives. And as a check of the whole: books made by abo are read with
every rule that rounds or chooses set otherwise, and give the same reports,
invoices and files. That is the experiment that found this.

## 6. Found, and what becomes of each

| | Now | Then |
|---|---|---|
| A rounding rule changed: January, closed, has a VAT of 0.02 where 0.03 was booked and printed | `abo check` says nothing | 0.03: no rule is read |
| The next change by the changed abo writes January's entry anew, unsaid | yes | the entry is written as kept |
| Two copies of one log, one with a state kept in `.abo/`, read by two abos | two answers | one |
| An external invoice, reverted, its agreement amended, to stand again | refused, N10 | stands, under its version |
| A command given a new meaning or taken out in a later abo | old books read otherwise, or not at all | read as before |
| An invoice's number, should counting change | another than printed | as printed |

## 7. What it costs

- A longer log. A result is about as long as the entry it adds, and an
  invoice's as its `.json`. A change to an agreement holds the fields changed,
  but a list whole. The first line of upgraded books holds all of them. How
  much longer is measured, and said here, before this goes to master.
- A change works out `obj` of the books before and after it, in time linear in
  the books, as `render` does now. Replay does less than now.
- A fault of abo's that booked a wrong amount is no longer put right by a
  newer abo. It stays as booked, and is corrected by an entry, as bookkeeping
  does it.

## 8. Order of the work

1. `obj`, `diff` and `patch`, with their property.
2. The outcomes of §3 kept in the state; N10 out.
3. The line of ten fields; replay from results; undo, the opening and the kept
   state by them; `parse` out.
4. abo-web: it reads the kept values through abo, and its pages change only
   where they show N10.
5. MODEL.md, with this text in its sections; both suites, abo's in both
   builds; timed.
