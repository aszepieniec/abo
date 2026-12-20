# One function for each fact

The text to go into MODEL.md, before the code. It is taken in there, and this
file removed, once the code is done.

## 1. Definitions

A **fact** is a value that the books and what a person gave determine: the
operation a command asks for, whether a rule is broken, what an invoice comes
to, a figure of a report.

What a function **presumes** is what must hold of its arguments for its value
to mean anything: that an account posted to is declared, say, for the account's
commodity to be asked.

A fact is **settled** where

1. one function gives it, and no other code works it out; and
2. that function is applied only where what it presumes holds.

Where 1 fails, two answers can differ. Where 2 fails, an answer is given that
means nothing. A test finds either only in the cases it tries.

Of a change, in the order it is made:

| Fact | Given by | 1 | 2 |
|---|---|---|---|
| The operation asked for | `cli/run.rs` and `cli/partners.rs`; `cli/ops.rs`, for the log; abo-web's forms | fails | holds |
| Whether it is refused, and by which rules | `check`, `conditions`, then `explain` | holds | fails |
| What it comes to | `apply`, kept in the log (§5.4) | holds | holds |
| The state | replay of the log (§5.4) | holds | holds |
| A figure shown | hledger, for a report; `figures`, for a page | fails | holds |

`abo upgrade` failed in both, for every fact: it read the old books by a second
reader, and worked out versions before the agreements were read. It is gone
(§9).

## 2. The operation asked for (MODEL §5.6)

**Words** are a list of texts: a command's name, then its flags and arguments,
as a shell would hand them over.

    read(words, m₀, day, files) → o₁ … oₙ, or a refusal

is the one function that gives operations. `m₀` is the books the change is
given on, `day` today, `files` the bytes of what the words name. Whatever the
words leave out, `read` takes from `m₀` and `day`: the date, of the document
or else today; the amount open; the account paid from; a template's field; a
partner's address.

- A command's words are what was typed. The answer to a question is a word
  added to them.
- A form's words are its fields, each the flag of its name: a field the form
  shows and the person left blank is the flag with nothing after it,
  `--reference=`; a field the form does not show is no word.
- A logged line's words are `command(o, m)`, which leave out nothing. So `read`
  takes nothing from `day`, and `read(command(o, m), m, day, files) = o` for
  every day: what is checked before each commit now (§5.4).

The only way to make a change is to give words: `Store::make(words, files)`.
No function outside abo's library takes an operation to be made, so a page or a
command that builds one of its own has nothing to give it to, and does not
compile.

What goes: the operations built in `cli/run.rs` and `cli/partners.rs`, and all
those built in abo-web; `Store::change`, which takes one.

## 3. Whether a change is refused (MODEL §4, §5.7)

A **rule** is a triple `(code, needs, broken)`:

- `needs`, the set of rules it presumes;
- `broken(p)`, whether the part `p` of the books, or of the change, breaks it.

A rule is **judged** of `p` where no rule it needs is broken by what `p` names.
A change is refused with the rules that are judged and broken, and with no
others.

`needs` has no cycle. So the rules are judged in an order in which each comes
after those it needs, and a change that breaks any rule is refused with one at
least: the first broken in that order is judged.

I-K3 and I-D1, which are judged first and alone today, are then rules every
other one needs.

A refusal that only follows from another is not found and then left out: it is
not judged. The list in `explain` that leaves them out, `codes.retain`, goes.
Of its cases, read one by one, there are three kinds:

**a. One rule needs another.** Each becomes an entry of `needs`:

| Rule | Needs |
|---|---|
| I-K1, I-E4, N13 | I-A1: the commodity is declared |
| I-B2 | I-A0, I-A1, I-A2, I-E1: the bill's postings are well formed |
| I-I2 | N2, I-E3 |
| I-E3 | N2 |
| N12 | I-A1, I-E4 |
| I-A2 | I-A3 |
| I-I5 | N16 |
| I-P3 | I-A1, I-B2, N4, N16 |
| I-P1 | N4 |
| I-P2, I-E0, I-E1, I-E2, of an invoice | I-I1 |
| I-I1 | I-T2: the partner named is there |

**b. Two rules ask one question.** Each was left out for the other, by which
operation it was, so that as `needs` they would be a cycle. One rule asks it:

| Rules | The question | Asked by |
|---|---|---|
| N12 and I-A3 | Whether a posting is in the commodity its account is named after | I-A3 |
| I-P1 and I-R3 | Whether a debt paid stands | I-P1 for the payment; I-R3 for the reversal, where it is the later of the two |
| N14 and I-E4 | Whether an invoice in another commodity has a price | N14 |
| N13 and I-A0 | Whether an account's name is well formed | N13 of one a change declares; I-A0 of one held |

**c. An operation that fails before it has a result.** Crediting what is no
invoice, or removing an account in use, is undefined (§5), and refused as
that, with no state to judge.

## 4. A figure shown (MODEL §2.7, §2.8)

`figures` gives every figure, of a page and of a report, from the state. hledger
reads the files abo writes, and a test compares what it gives with `figures`
over generated books: it is the check from outside, and gives no figure
itself. `abo balance` and `abo register`, which hand their arguments to
hledger, show what hledger says, and say so.

This replaces the line of DESIGN.md that says hledger computes every report.

## 5. The order of the code

Each step ends with both suites passing, and with the code it replaces gone.

1. `read` takes what is left out from `m₀` and `day`; `cli` gives it words.
2. abo-web gives words; `Store::change` goes.
3. `needs`, and the rules in their order; `codes.retain` goes.
4. `statement` from `figures`.
