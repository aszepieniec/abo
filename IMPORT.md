# abo — bringing in books kept in hledger

An **import** makes abo's books from an hledger journal kept by hand. Its
result is a shell script of `abo` commands, `import.sh`, that run in an empty
directory make books whose balance in each account and each commodity, at
each month end, is the old journal's, but for the differences listed in a
report and explained there. The script is kept with the old books; its
commands are the new books' log, so that running it again makes them again.

This file is the procedure, for whoever carries it out: an agent, or a
person. It names no company and no books: what one set of books holds is
found in them, and what is decided for them is in their `import.sh`.

It needs `abo`, `hledger`, `git` and `python3`, the old journal, and the
documents its entries cite. `scripts/compare-books.py`, beside this file,
does the comparison. Rule ids, such as I-E4 or N12, and section numbers are
MODEL.md's, beside this file; what each says is said here where it is used.

## Rules

- **The journal is read as hledger reads it**: `hledger -f OLD print -O json`,
  with `hledger accounts`, `commodities` and `files` beside it. Never a parse
  of the text of one's own.
- **The new books change by `abo` commands alone.** Nothing in them is
  edited by hand, and nothing is committed but by abo. What no command can
  say is asked of the user, and left out or said otherwise as they decide.
- **Entries are booked in date order**, the earliest first, so that ids
  follow dates. An entry booked on another date than the journal's, and an
  entry the journal does not hold, are in the report.
- **The documents stay outside the new books' directory** until a command
  files them: a document there that git does not track is one abo does not
  hold, and the import's books would differ from the script's.
  The script names them from where it is, `$(dirname "$0")/docs/…`.
- **A difference is said, never hidden.** No amount is changed to make one
  disappear. Each difference compare-books finds is in the report, with its
  reason.
- **The user decides**: each question below is put to them, one at a time,
  with the choices and what each makes of the books.

## 1. The conventions

Find, and have the user confirm:

- **The company**: its name, its currency, and how it accounts for VAT
  (`none`, `flat` with its rate and account, or `effective` with its input
  and output accounts), as `abo init --help` names them.
- **The accounts**: the money accounts (bank, cash, wallets, exchanges), the
  accounts customers owe on, the accounts the company owes suppliers on, and
  the income accounts.
- **How an entry says what it is about**: a debt's number, a document's
  path, a partner. Old journals say these in comments, each in a way of its
  own: `inv:2026-001`, `doc:receipts/x.pdf`, `; ref: …`.
- **The partners**: each customer, supplier, employee and shareholder an
  entry names. Where an entry names none that it is about, who paid in the
  capital say, the user names them, and the entry is booked with
  `--partner`. A bank, an authority or an exchange that only issues
  documents is no partner; one that sends bills is.
- **Who signs the commits**: the user's git name and email, as `git config
  user.name` and `user.email` give them where the user works.

## 2. Opening the books

The script begins:

```sh
set -e
D=$(dirname "$0")
abo init NAME --currency C --vat METHOD … --ni
abo commodity add CODE PLACES        # each commodity but the company's
abo price add DATE CODE PRICE        # each price the journal holds, in date order
abo account add ACCOUNT              # each account the journal posts to that init has not declared
abo config set invoice.income ACCOUNT
abo config set bill.payable ACCOUNT
abo partner add ID --name NAME --ni  # each partner, with --employee or --shareholder
```

- **What init declares**: `Assets:Bank`, `Assets:Cash`, `Assets:Receivable`,
  `Equity:Opening`, `Expenses:General`, `Income:Sales` and
  `Liabilities:Payable`; `invoice.receivable` is `Assets:Receivable`,
  `invoice.income` `Income:Sales`, `bill.payable` `Liabilities:Payable`. A
  key is set only to an account declared already, so the `config set` lines
  follow the `account add` lines; one whose account is init's is left out.
  init takes the git name and email of §1 as `--git-name` and `--git-email`.
- **Places.** A commodity takes 0 to 8 places, which say only how its
  amounts are shown: abo books every amount as written, up to 8 digits after
  the point, and rounds none (I-K1). Give each the places its amounts are
  shown with. The company's currency has the places init gives it, 2.
- **Prices.** Each `P` line of the journal, `P 2026-03-31 USD 0.92 EUR`,
  is `abo price add 2026-03-31 USD '0.92 EUR'`, before the entries, in date
  order. An invoice in another commodity states its VAT at the latest price
  on or before its date, and what its payments realise follows from it: a
  price left out changes both. A price dated after today is refused (N1:
  nothing is dated after the day it is added); it is left out, and said in
  the report.
- **Account names.** An account's first segment is its class, one of
  `Assets`, `Liabilities`, `Equity`, `Income` and `Expenses` (I-A0); one
  whose first segment names none, `Revenues:Consulting` say, is renamed
  into its class, `Income:Consulting`. Postings go to an account with no
  account under it but its accounts in commodities (I-A2); where the
  journal posts both to an account and to one under it, `Income:Sales` and
  `Income:Sales:Licences` say, the one under it is renamed beside it,
  `Income:Licences`. Each account renamed is given to compare-books as one
  `--alias OLD=NEW`.
- **One receivable.** The accounts customers owe on, one per customer in
  many journals, `Assets:Receivables:Acme`, become one, the configured
  receivable: an invoice says whom it is to by `--partner`, and abo keeps
  what each partner owes. The receivable is an account no other is under,
  init's `Assets:Receivable` unless the user names another: abo counts the
  accounts under it as receivable too. An account the old journal has
  beside the customers' that no invoice is on, a refund owed by an
  authority say, stays an account of its own, posted to by plain entries.
  The payable likewise. Each account renamed is given to compare-books as
  one `--alias OLD=NEW`, and each customer's or supplier's account as one
  `--partner OLD=ID` too, ID the partner's id, so that what each partner
  owes and is owed is compared, not only the receivable's sum. A partner
  with two accounts in the old journal, `Assets:Receivables:Acme` and
  `Assets:Receivables:Acme Ltd`, has a `--partner` for each, both with
  their ID: compare-books sums them.
- **The order of the aliases.** compare-books passes them to hledger, which
  applies them in the order given, each to the name the ones before it
  made. Of two where one renames accounts under the other's, the longer,
  `Assets:Receivables:Acme=…`, is given first: after
  `Assets:Receivables=Assets:Receivable`, no account is named
  `Assets:Receivables:Acme` any more.
- **Accounts in a commodity.** An account holding several commodities is
  declared once, without a commodity in its name: a posting in another
  commodity than the one it holds goes to `A:C`, which abo declares and names
  in what it prints (N12: an account holds one commodity at a time).
  compare-books counts `A:C` as `A`.

## 3. The entries

Each entry of the journal, in date order, is one of these, by its postings:

| The entry | It is booked by |
|---|---|
| Debits what a customer owes and credits income (and output VAT), with an invoice the company sent | `abo book-invoice --number N --date D --due D --desc … --partner P --document PDF POSTINGS` |
| Takes what a customer owes down, against a money account | `abo pay --number N --from ACCOUNT --date D`, with `--amount` for part of it, `--cost` where paid in another commodity (§4) |
| Credits what the company owes a supplier, against expenses | `abo bill --date D --desc … --number N --due D --partner P --scan DOC --issuer ISSUER POSTINGS`, the payable among them |
| Takes what the company owes a supplier down, against a money account | `abo pay ID --from ACCOUNT --date D` |
| Debits expenses against a money account, with a supplier's document | `abo bill … POSTINGS --scan DOC --issuer ISSUER`, the money account among the postings: a bill paid when it came, booked as the bill and its payment |
| Anything else: a salary, an exchange, a transfer, a loan, a correction | `abo post --date D --desc … POSTINGS`, with `--partner P` where it is about one, an employee's salary say, and `--document HASH` where it has a document, filed first by `abo file DOC --date D --issuer ISSUER` |

- **Ids.** A bill's payment names it by its id. With `--json` a command
  prints the id it gave, as `entry`. The script keeps it with a function
  that, where abo refuses, prints abo's reason and stops:

  ```sh
  entry() { out=$("$@" --json) || { printf '%s\n' "$out" >&2; exit 1; }
            printf '%s' "$out" | python3 -c 'import json,sys; print(json.load(sys.stdin)["entry"])'; }
  id=$(entry abo bill …)
  ```
- **Documents by hash.** `abo post --document` takes a filed document by its
  path or its hash; the hash, `sha256sum DOC`, is known before it is filed.
  A document is filed under `bills/`, named after its date and its issuer,
  the bank or the authority that wrote it where there is no supplier.
- **Balance assertions**, `= 1000.00 EUR` after a posting's amount, are
  left out of the entries. Where one stands for a statement, a bank's or a
  count of the cash box, the statement is recorded with `abo record
  --account ACCOUNT --date D --balance AMOUNT --all`, after the entries it
  shows, before those of the next day: nothing is booked to the account on
  or before its date after it.
- **Descriptions** are one line, and hold no `;`, which hledger would read
  as a comment (I-E0).
- **Invoice numbers.** An invoice written elsewhere claims its number from
  abo's series: after `2026-001` to `2026-012`, abo's next is `2026-0013`.
- **Costs.** abo books a cost as a total, `@@`. A unit cost, `@`, is
  multiplied out exactly: `1234.57 USD @ 0.9213 EUR` is `@@ 1137.409341 EUR`.
  An entry balances exactly; where the journal's other side is in whole
  cents, `-1137.41 EUR`, the difference is a posting of its own to the
  exchange account, `Expenses:ExchangeLosses 0.000659 EUR`, as the refusal
  offers, and is in the report. A debt, a bill or an invoice written
  elsewhere, moves no money when booked and takes no such posting: its
  cost is the total its other side states, `1234.57 USD @@ 1137.41 EUR`,
  as the refusal offers.

## 4. What does not fit, and what is asked

Each of these is found in the entries and put to the user, with the choice
this file proposes first.

- **A debt booked in another commodity than its document states.** An
  invoice for 1000.00 USD booked as 900.00 EUR. It is booked as the document
  says, owed in its commodity at that cost (I-E4: an invoice's income is in
  the company's currency, what is owed in the document's). The report lists
  each such debt and what it moves.
- **A payment of several debts.** One payment of each, the same day, what
  each settles.
- **A payment that is several transfers.** One payment, of their sum. The
  transfers' references go in a comment on the debt (below).
- **A payment net of a fee.** The payment of what arrived, and `abo
  write-off --number N --to EXPENSE` for the fee. The write-off is in the
  company's currency, at the cost the debt was booked at, where the journal
  may have it in the debt's commodity: a difference the report gives.
- **A payment in another commodity than the debt's.** `abo pay … --cost
  'AMOUNT COMMODITY'`. abo refuses it from an account that holds the debt's
  commodity and none of the cost's (N12), and from that account's `A:C` in
  the cost's commodity too. Then the payment is made into another money
  account, one that holds neither commodity, the bank in the company's
  currency say, where abo books it to that account's `A:C`; and an `abo
  post` the same day moves what came in to the account the journal has it
  in: an entry the journal does not hold, in the report.
- **An exchange difference booked on a payment.** A debt paid in its own
  commodity is paid at the cost it was booked at (G-H6), so the difference
  is not booked there: it is realised when the commodity is given out, by
  `company.cost_method`. The report gives the difference in value this makes,
  account by account.
- **An exchange difference booked on a sale.** abo reckons what a commodity
  given out realises, what it fetched less what it cost, and reports it on
  the P&L (G-H6). A sale is booked at what it fetched, `-100.00 USD @@ 92.00
  EUR` beside `92.00 EUR`, and the journal's own gain or loss line is left
  out. Kept instead, at the journal's cost, it is booked as written, and abo
  realises besides any difference between that cost and its own.
- **A cost of nought** (I-E2: a cost is of the same sign as its amount, and
  so not nought). Where the entry exchanges nothing, a commodity moved from
  one account to another, the cost is left out. Where it exchanges one
  commodity for another, the cost becomes a smallest unit, and the posting
  on the entry's other side, the one given out, takes it too.
- **A credit set off against a debt.** An entry that takes part of a bill
  or an invoice down, but is no payment of it: a supplier's credit for a
  fault, say. It is written off on the credit's date, `abo write-off ID
  --amount A --credit --to ACCOUNT`: for a bill, against the expense it was
  booked to, or to income; for an invoice, to the income it was booked
  to, which it takes down: a customer's credit note on an invoice written
  elsewhere is `abo write-off --number N --credit --to <income account>`.
  `--credit` takes back the VAT the debt booked, in proportion, at what
  the debt booked it at: on a debt in another commodity, VAT and income in
  the company's currency at their share of the debt's cost. The debt
  keeps its
  date, due date, number and document, and a payment before or after the
  credit stands. The credit's own document, its credit note, if any, is
  filed first, `abo file`, and taken by the write-off, `--document`; or
  filed with it after, `abo file --for` the write-off's id. An entry that moves the receivable
  or the payable and is neither a debt, a payment nor such a credit is
  asked: abo takes no plain entry there (I-P3).
- **A document cited by several entries.** A document belongs to one entry.
  A debt's document cited by its payment is the debt's alone. A receipt
  covering two purchases: the two booked as one entry, or the document filed
  with the first.
- **Several documents on one entry.** One is filed with it. The entry is
  split, one document each, where it is several things. A document that is
  no record of the entry, terms of service say, is left out. Otherwise it
  is filed with no entry, `abo file` without `--for`, and `abo bills` lists
  it as filed and not booked.
- **References and comments.** What matters of them goes in the
  description; of a payment, which takes none, in a comment on its debt,
  `abo comment --number N TEXT` for an invoice written elsewhere, `abo
  comment ID TEXT` for a bill. The rest stays in the old books, which are
  kept.

## 5. Running and checking

1. The user reads `import.sh`, and the script is changed as they ask.
2. It runs in a new, empty directory:
   `mkdir NEW && cd NEW && sh ../OLD/import.sh`. It stops at the first
   command abo refuses (`set -e`); the script is mended and run again in a
   new, empty directory.
3. `abo check` says `No problems.`
4. `scripts/compare-books.py OLD/JOURNAL NEW --alias A=B … --partner A=ID …`,
   one `--alias` for each account renamed, the longer of two that overlap
   first, and one `--partner` for each account in OLD that is one
   customer's or one supplier's, ID their partner id in NEW (an account no
   posting of OLD is in and no declaration hledger reads in OLD names, or
   an ID no partner of NEW has, is an error at once), prints for each month end each account and commodity whose
   balance differs, and each partner whose accounts in OLD, the OLDs given
   their ID summed, hold other than the postings of their entries to the
   accounts those are renamed to in NEW, as `OLD (partner ID)`, two OLDs
   of one ID joined by ` + `; for each month, each partner whose debits in the
   month, or credits, differ between the two. A day's gross, of a
   partner's account in a commodity, is what is debited to it that day and
   what is credited. A pair of NEW is a bill or invoice and its payments
   (`pays:` its id) dated on its own date, a debt paid when it came; netted,
   it counts as one posting of its sum, which takes the less of its debits
   and its credits off both sums of the day's gross. The two books agree on
   a partner's day where OLD's gross is NEW's with the pairs of some set
   netted, none or all among them; OLD's postings that day then count in
   both, and otherwise each book's postings count as they are, none
   netted, so that a pair both books hold counts alike in both.
   So the old books may settle a day's debts with postings of other sizes,
   one payment for two invoices or two payments for one; an invoice booked to another partner
   and paid within its month, even on its day, is found; and a bill paid
   when it came is not, whether OLD books it straight to the expense or
   through the supplier's account, on a day whose other postings agree; on
   a day that differs, it is among the postings NEW counts. A NEW that is a journal without abo's `id:` and
   `pays:` tags has no pairs: each of its postings counts as it is. Then
   each value
   in the company's currency that differs, then the accounts whose value it
   cannot know: those a posting in another commodity without a cost
   reaches, a debt paid in its own commodity say. Their value is `abo bs`
   or `abo pl`'s in the new books, and `hledger -f OLD bal -B` in the old.
   A commodity's smallest unit is the least its amounts in either books are
   written to: 0.01 for `1000.00 EUR`, 0.1 for `0.5 BTC`. It exits with 1
   where a balance, a debit or a credit differs by a smallest unit or more.

Most imports leave differences: a debt booked as its document states, an
exchange difference realised elsewhere, a fee in the company's currency.
The import is done when each difference compare-books prints is in the
report, with its reason, and the user has read the report and accepted it.

## 6. The report

Kept beside `import.sh`, it lists:

- each difference compare-books prints, and its reason, from §4;
- each entry booked otherwise than the journal held it, on another date, or
  not held by it, and why;
- each question asked, and the user's answer;
- what was left out: notes, documents, comments.
