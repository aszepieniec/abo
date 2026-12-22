# Workflows

What a person using abo sets out to do, and what counts as done. DESIGN.md says
how abo is built and why; this file says what it is for. Each workflow is
written so that someone who has not read the code can try it and tell whether
it worked: the steps name what is on screen, and **Done when** names what must
then be true of the books.

Status is one of:

- **Supported** — works in the interfaces listed.
- **Partial** — works, with the gap stated.
- **Missing** — wanted, not built; the decision still open is stated.
- **Deferred** — in DESIGN.md §11 or §12, with its trigger or why not; listed so the list is complete.

Verification is by a fresh agent that has read this file and not the source,
working a copy of the demo books through the browser and the CLI, and checking
the result against the journal and `git log`. "Verified" below records the
last such run.

---

## After round 31: the model gone through, fact by fact, 2026-12-21

Each found by reading MODEL.md for what is worked out from the books as they
are now, and tried on the build of f7eb1d7.

1. Mended: what an entry was when booked was guessed from its postings and
   the settings as they are now. An entry keeps which of its postings are VAT,
   and a payment whether it is a credit; a log that says neither is read by
   the settings of each entry's own line.
2. Mended: a move was an entry of its own amounts. It is a change of name,
   and books nothing.
3. Left, as decided: which account of a commodity a posting goes to (N12) is
   told by what the account holds that day. What an account is called no longer
   changes it.
4. Mended: abo-web kept the words of its notices in memory, and showed others
   after a restart. abo works them out from the log.

## The rough points mended, and faults looked for in the code, 2026-12-21

**The lists of rounds 23 to 31 gone through:** each rough point still there on
the build of 3eb4a2a is mended, among them:
- a signal to abo stops the typst it runs, and leaves no part of a file;
- what a clone brings in from its home is said by its changes, after a refusal
  and by `abo restore`;
- a bill credited whole is listed as credited, and the credit answered so;
- an invoice under an agreement alone is told which `--partner` it wants;
- a form of abo-web shown again has its fields in words; a change that waits
  is shown with no form;
- a file put in `bills/` or `invoices/` by hand is noted by `abo check`;
- the receivable is no account in a commodity; a VAT method is refused with
  how one is set; an agreement ended has no version in force; the reconcile
  of an account names the other commodities it holds; a description may be as
  long as one likes.

**Then, for each fact the model works out, every place that read it otherwise
than through the one function that gives it:**
1. An account's name before it moved was known whole in a report, and nowhere
   else: not part of one in a query, not in `abo entries`, `abo reconcile`,
   the hand journal, abo-web's Reconcile page or its cards; nor did the
   Accounts page know that a name dropped on was another account's.
2. Which accounts money moves through was told by the configuration as it is
   now. With another receivable or input VAT account set, the one before was
   counted as money, and offered to pay from.
3. An account that only an agreement's template named lost its old name when
   it moved, and the template named an account not declared.
4. A name left twice was refused twice, by two days.
5. `abo check` in a clone behind its home named the files the home had
   changed as edited by hand or missing. Found by the random test of clones,
   `tests/fuzz/clones.py`, added after; it finds round 29's double booking in
   the abo of that round, and nothing else in this one.
Held: closed periods, statements across moves, documents over the life of
their bill, partners, agreements replaced and ended, payment options renamed.

## A. Setting up

### A1. Open the books — Supported (CLI, browser)
`abo init <name>` (its words need no quotes) opens the books in the working
directory, or `--dir`, as `git init` does: a directory that is there, made
first, and empty, since abo commits all it holds. One that is not there, not
empty, or inside a company's books is refused before any question. It then
asks, one per
line: the company's address (a line at a time, ended by an empty line),
country, tax number, where invoices ask to be paid (payment options: a kind
from a list, or skip, then its questions, as in A4; after each, another only
if asked for with yes), currency and VAT method (chosen from a
list: up and down or a letter, then space); then what the
method needs — for `effective` the input and the output VAT accounts, for
`flat` the rate remitted and the VAT account, for `none` nothing — and, unless
the method is `none`, the rate charged to customers; and last git's
`user.name` and `user.email` for the new repository, offering the global
ones. Blank
takes the default shown in brackets; without a terminal, where the default
cannot be put on the line to edit, every question that has one shows it so. A wrong answer is asked again with what
was wrong: a currency must be three letters or more (`eur` is taken as EUR), a VAT method
may be the start of one (`e`, `f`, `n`), a rate must be a number from 0 up to
100. Refused before any question is asked: a
directory of that name already there, a name with no letters or digits,
`--dir`, and running it inside a company's books. The accounts the payment
options name are declared along with the default ones.
With any flag, `abo init` asks nothing: `--address` (a line each),
`--country`, `--tax-id`, `--currency`, `--vat`, `--vat-input`, `--vat-output`,
`--flat-rate`, `--flat-account`, `--sales-rate`, `--git-name`, `--git-email`,
and `--payment '{ kind = "bank", iban = "..." }'` per payment option. What is
not given is what the question offers; what is given is checked as a typed
answer is, and a wrong one is refused.
In the browser, `abo-web serve` on an empty directory offers the same questions as
one form, at `/` and `/new`, and opens the books in that directory itself: both are drawn from one description of them
(`src/questions.rs`), so they come in the same order, with the same checks and
the same defaults for a blank answer, and the same answers open the same books. The fields of a payment option's kind and of the
VAT method show once it is chosen (CSS, no script); another payment option
only when asked for with its button. Each wrong answer says why under it and
the form comes back as filled in; sent twice, it opens one company. A flag
no question asks for with the other answers — a sales rate under `--vat
none`, a network on a bank option — is refused, not dropped; and input that
runs out mid-way stops init, naming the question it ran out at, rather than
taking the rest as blank; on a terminal, Ctrl-D on an empty line is a blank
answer, and where one is not enough init stops there, saying what was
needed, rather than asking again as it does after Enter. A failure, the first commit's
included — no git identity, say — leaves no directory behind.
**Done when** the company's directory is a git repository with one commit
holding `abo.toml`, `journal/main.journal`, `journal/accounts.journal` (the
default accounts, plus the VAT accounts the method needs) and `.gitignore`,
and the first line of `abo log` is the `abo init` with flags that opens the
same books without asking.

### A2. Declare an account, a commodity or a price — Supported (browser, CLI)
Browser: **Declarations**, from the company's page: the accounts, the
commodities and the prices, each with Add and Remove. CLI: `abo account add
<Account>`, `abo commodity add <CODE> <places>`, `abo price add <date> <CODE>
<amount>`, each with `list` and `remove`.
**Done when** the new account or commodity can be posted to, as one commit.
Refused (MODEL.md §5.1): an account whose first segment names no class, one
under an account posted to, a commodity not of three or more capital letters
or of more than 8 places, a removal of one in use, and a price on or before
the closing date. `abo account move [--date <date>] <from> <to>` gives `from`,
and what is under it, another name from that day on: nothing is booked, the
entries keep the name they were booked by, and every page, report and command
takes the two as one account; a report that ends before that day has the old
name (MODEL.md §5.1). Refused: a move of a class, into another class, under
itself or onto its own name, onto an account entries name, to a name another
account had, dated in a period closed or before it got the name it has, of an
account in a commodity alone (it moves with its account), or of the accounts
abo books exchange differences to.

### A3. Start the web interface — Supported
`abo-web serve [--dir x]` serves one company: the one whose books `x` (default:
the working directory) is inside; or, when `x` is empty, the form that opens
the books in it (A1), and from then on that company. A directory that holds
no books and is not empty is refused. A missing `x` is created after a y/n
question that counts down five seconds and takes silence as no. `abo-web demo`
serves throwaway toy books. A missing `git` or `hledger` stops startup with a message naming
what it is for; a missing `typst` is a warning. The server reads `abo.toml` and
the journal afresh on every request, so an edit to either — a closed period, a
new rate, a declared account — applies without a restart. Served for others
behind a gateway, the gateway's config for abo must hold what DESIGN §8, "Behind
a gateway: what the gateway's config for abo must say", lists: every top-level route in
`reserved`, and the download link's paths in `token_paths` and
`token_post_paths`.
**Done when** the front page shows the company, its balances and recent
entries; on an empty directory, the form that opens the books (A1), and once
it has, the company at the same address.

### A3b. Change the company's details — Supported
Name, address, country and tax registration number: what invoices print about
who sends them. The company page (the company's name in the sidebar) shows
them as init's questions, filled in, and saving runs `abo company --name ...
--address ... --country ... --tax-id ...` with every detail as it now stands,
an address line to each `--address`. Saved as it stood, nothing changes and
nothing is said.
`abo company` alone prints them. A bank option held in the company's old name
is held in its new one, in the same commit. The directory keeps its name; currency and
VAT method are shown there, not changed there. Payment options are below, see
A4.
**Done when** a change shows on the next invoice, is one line in the log, and
undo puts it back.

### A4. Change where invoices ask to be paid — Supported (browser, CLI)
A payment option is one of three kinds. A **bank** option has an account
holder, an IBAN (its check digits checked, and kept in groups of four), a BIC
and the bank's name and address; it needs an IBAN or, for places without
IBANs, further lines such as account and routing numbers. A **crypto** option
has a network and a wallet address, both needed. A **cash** option has lines
saying where and when. Each also has an id for commands (`postfinance`:
lower-case letters, digits, dashes), a name for invoices, further lines, and
the declared account the money arrives in, an asset (by kind `Assets:Bank`,
`Assets:Cash` or `Assets:Crypto`).
`abo payment-options` (or `... list`) shows them in the order invoices print
them. `... add` puts up a list: bank, cash, crypto or skip, chosen as the VAT
method is; then the questions for the kind chosen, each answer starting on the
line as most would give it (the company as holder, "Bank transfer" as the
name, the kind as the id). `... add <id> --kind ... --iban ... --bic ...
--bank ... --network ... --address ... --detail ... --label ... --account ...`
answers the same questions from its flags (`--details` and `--bank` a
line each, as `init --payment` takes them a line or a list): what is not given is what they
offer, as a blank answer is (the company as holder, "Bank transfer" as the
name), a flag of another kind is refused, and every problem is said at once. `... edit <id>` asks again, each answer on the line
as it stands, or changes just the parts given as flags (and `--id`); another
kind drops the old kind's fields. `... remove <id>` removes one. Wherever an
id is asked for, its start will do when it names one option. A taken id, a
bad IBAN or BIC, a field of another kind, too little to pay by (a cash
option without its lines among it), a control character, or an account
that is no asset are refused; an account not declared yet is declared
along with the option, as init declares it; asked on the terminal, the
question comes again. An edit that changes nothing makes no commit. Each
change is a commit to `abo.toml`, written as abo writes it (a comment there is
a change no abo command made, and refused as one), logged and undoable like
any other. Invoices print the options in the order of their ids, as the list
shows them. The company page lists them, each
with Edit and Remove, and a button to add one: the same questions as a form,
each problem under its field, saving by the same commands.
**Done when** the next invoice prints the options as they now stand.

### A5. Keep partners — Supported (browser, CLI)
A partner is someone the company invoices or is billed by, pays or is paid
by: their name, then their address and tax number, either of which may be
blank, whether the company employs them, and whether they hold shares in
it. **Partners** lists them with what each owes and is owed, and their
agreements; the employees apart, former employees — every agreement with
them ended — folded into the same table under their own heading, shown by
**Show former employees** in its header; and the
shareholders apart, one who is also an employee in both tables. A partner's
page marks them Employee, Former employee or Shareholder. **Add a partner** asks a short name
(`acme`: a-z, 0-9 and `-`, not changed after), the name, the address a line
each, and the tax number. A partner's page has their invoices, bills and
agreements, and their details as a form; a change to them changes no
invoice issued. One nothing names may be removed. CLI: `abo partner [list]`,
`abo partner add <id>` (asking the name, address and tax number, or
`--name --address... --tax-id --employee [yes|no] --shareholder [yes|no]`),
`edit <id>`, `remove <id>`; `abo partner list --former` lists former
employees too. No share register is kept: only the mark.
**Done when** `partners.toml` holds them, and an invoice to one prints their
name, address and tax number as they were when it was issued.

### A6. Keep an agreement — Supported (browser, CLI)
An agreement is a contract with one or more partners, kept in versions: a
change of terms adds a version from a day, and those before stay as they
were. Each version comes with its signed copy, a PDF or a scan, and may
have an invoice template: the invoice form's fields an invoice issued under
it starts from. It holds no schedule: nothing falls due under it, and a
salary or a rent paid under it is booked as any entry is. **Add an
agreement** (Partners, or a partner's page) asks first for its signed
copy, the scan at hand and the day it was signed (left out, it is uploaded
on the agreement's page later); then its short name, its parties (a select
each, **Add a party** for another), its first version (with no invoice
template unless **Add an invoice template** opens one), and the agreement it
**Replaces**, if any, which ends subsumed by it the day before it takes
effect. Added, filed and replaced is one change, which one undo takes back;
**Amend** asks for the amendment's signed copy first likewise. Its page lists the invoices issued under it, with the version each
was issued under, and an **Invoice** button for each party; its versions,
one not yet in force marked, each with its signed copy to download, or a
warning and an upload where none is filed; and forms to amend it (filled in
from the latest version, from today), end it (terminated, or subsumed by
another, on a day, today unless said), and remove it while nothing names
it. A version that would take effect on or before the date of an invoice
issued under it is refused, saying from when one may; so is ending it
before such an invoice. Ended agreements are folded into the Partners page's
agreements table, shown by **Show ended agreements**. CLI: `abo agreement
[list [--ended]]` (ended ones counted, listed with `--ended`), `show <id>`, `add <id>
--partner ... --from ... [--until <date>] [--template field=value ... |
--template-from <invoice>] [--scan <file> [--signed <date>]] [--replaces
<old>]`, `amend <id> --from ... [--scan
<file> [--signed <date>]]` (what it is not given kept from the version in
force; `--no-template` for none), `terminate <id> [--until <date>]`, `subsume <id> --by <other> [--until <date>]`,
`remove <id>`; `abo file --for <id>/<n>` files a version's signed copy under
`contracts/`.
**Done when** `contracts/<id>.toml` holds its versions as added, and an
agreement ended takes no new version.

### A6b. Keep the corporate documents — Supported (CLI, browser)
The articles, an extract of the commercial registry, the minutes of a
general meeting: files kept in the books under `corporate/`, in directories
named and arranged as the company likes; new books start with Articles of
association, Commercial register, Shareholder meetings, Board meetings and
Share register, each renamed, moved or taken out as any. abo reads nothing
of them. CLI:
`abo corporate [list]` shows the tree, each file with its size and the day
it last changed; `abo corporate add <file>... <dir>`
puts files in, each under its own name, the directory made if it is not
there (`abo corporate add Statuten.pdf corporate/statutes`); `abo corporate
mkdir <dir>` makes a directory; `abo corporate mv <from>... <to>` moves files
or directories into `<to>` if it is a directory, ends with `/`, or more than
one is moved, and otherwise renames the one `<to>`; `abo corporate rm
<path>...` takes out files, or directories with all they hold. However many
paths it is given, a command is one change. The files `add` is given are read relative to
the working directory; every other path is relative to the books and begins
with `corporate/`. A name is refused if it begins with a dot or a mark,
ends with a space or a dot, holds a backslash or a character that does not
show — a joiner too, as in an emoji or a Persian word — is
longer than 255 bytes, or is taken in its directory, even with other
capitals, or with `ä` written as a Mac writes it, `a` and a mark: nothing is
written over.
To replace a document — this year's registry extract, say — `rm` the old
one and `add` the new, or keep both under names of their own. Each command
is one commit, which `abo undo` takes back while it is the last. A document
taken out longer ago is in the git history: `git log --diff-filter=D --
<path>` names the commit that took it out, and `git show <commit>^:<path> >
<file>` gets it back, to `add` again. A whole directory comes back with `git
restore --source=<commit>^ --staged --worktree -- <dir>`, then `git commit`;
that commit is yours, not abo's, and not in its log.
In the browser, **Corporate documents** is second on the Company page,
under Details, a tree by names: drag a file or directory onto a directory to move it, or onto the
heading for the top; drop files from the computer onto a directory to add
them; double-click a name to rename it; a directory's icons make a directory
in it or add files to it; the download icon opens or downloads a file, and
Remove takes it out. Each is the command above, in the log as such, and its
notice carries Undo. A PDF, PNG or JPEG opens in the browser; any other file is
downloaded, never shown as a page.
**Done when** `abo corporate` lists the tree as arranged, a copy of the
books holds it, and no command has written over a name taken or outside
`corporate/`.

### A7. Download the books — Supported (browser)
**Download the books** on **Backups**, in the sidebar, gives one file, the books and
their whole history (`git bundle create - --all`): every entry, document
and change, and who made it, each commit with its command. It is named for
the company and the moment, to the second, in the server's local time
(`example-ltd-2026-11-05-134205.bundle`). `git clone <file>` opens it, and there `abo log` and undo work as they did. Behind
a gateway, for its admin role alone; without a gateway, for anyone. On the CLI it
is `git bundle` itself. Refused while a change abo did not make is there
(F8). For a script, an admin makes a **download link** on the same page:
an address that is its own key (`curl -fOJ <address>`, or `git clone
<address>` and then `git pull`, never a push; no sign-in), with
a label and a last day, or none; listed with who made it and when it was
last used, and revoked there (DESIGN §8).
**Done when** the file clones into the same books with the same log, and
no role but admin gets it.

### A8. Open, or bring up to date, books from such a file — Supported (browser)
Two places take a file A7 gave, each checked as any books are before they
are brought in: read with no problem (MODEL.md §4), hledger reads the journal,
and only plain files, no link or submodule.
- **Where no books are yet**, beside the questions of A1: **Or open books
  kept elsewhere** clones the file there, with the name and email for its
  commits (the gateway names them itself). Opened, it is the Log, which says the
  history came with them. Refused, the directory is left empty.
- **On Backups, Bring the books up to date**, admin only: a
  newer copy brought in, only forward: when the file holds every change these do and
  more since. The page then names each change brought in. A file of the
  same books says nothing to bring in; an older one, nothing brought in.
  When each has changes of its own, nothing is brought in, and the page
  lists the changes each holds that the other does not: those the file
  alone holds are made again here, each as the books are now. Books have one
  history, and abo merges no two (MODEL.md §8).
On the CLI both are git: `git clone <file>`, and `git pull <file>`.
**Done when** a file opens the same books with the same log, a newer one
brings them forward, and nothing made here is ever lost to one.

---

## B. Everyday booking

### B1. Book an entry by hand — Supported (browser, CLI)
Browser: **Entry**, fill in date, description and one posting per line
as hledger writes them (`Expenses:General  12.50`; `account=amount` is read too, and one may leave its amount out). CLI: `abo post`.
**Done when** the entry is in the year's journal file in date order, one commit
holds it, and the front page says **Booked** with that commit. An entry that
does not balance, names an undeclared account, or falls in a closed period is
refused (a VAT account may be posted to by hand: an entry by hand is how a
correction is made) with the reason, and the
form comes back filled in; so is one in an undeclared commodity or with more
places than its commodity has (A2), and one carrying a tag abo writes itself
— `reverses`, `takes-back`, `cancels`, `invoice`, `credits`, `bill`, `sha256`
— which only the command that keeps it true writes. Sending the same form twice — a double
click, a reload — books it once.

### B2. Book a supplier bill from a document — Supported (browser, CLI)
Browser: **Book a bill**, choose a PDF or take a photograph, give the date on
it, who issued it, a description and the postings, **File and book it**. CLI:
`abo file <scan> --date <date> --issuer <name>`, which says where it filed the
document, then `abo bill --desc <text> --document <that path> <postings>`.
Where the bill gives them, the supplier's own number for it and when it is
due go with it, either, both or neither: `--number`, `--due`, and the two
fields of the same names on the form (MODEL.md I-B3). A bill owing what
another owes under the same number of the supplier's is the same bill,
whatever their dates, and is refused even when said to be another (N8).
**Done when** the document is filed as
`bills/<year>/<date>-<issuer>-<hash>.<ext>`, its type read from
its bytes, and the bill is booked, dated as the document, the
document naming it in `bills/index`: in the browser one change, which one
Undo takes back (MODEL.md §5.4); in a terminal two, or one,
`abo bill --scan <file> --issuer <name> --desc <text> <postings>`, which
files and books as one change. **File it, to book
later** on the form files the document alone, as `abo file` does. In the browser a bill the rules refuse
files nothing, and the form comes back filled in but for the document. A
document filed and not booked is listed under the form as **Filed, not booked
yet**; **Book it** opens the form with that document. A bill may be booked
with no document, and its document filed later (**Upload** on the bill, which
asks who issued it, or `abo file --for <bill>`). `abo bill --date`, given with
a document, must be the document's date.

**Paid when it came.** A bill whose postings credit a money account in
place of a liability — `'Expenses:Office 70.95' Assets:Bank`, a receipt
paid by card — is booked as the bill, owed on the payable (`bill.payable`, which
`abo init` sets to `Liabilities:Payable` and `abo config set
bill.payable` changes), and its payment
from that account, as one change, which one Undo takes back (MODEL.md
§5.4); the bill shows as settled. On the form, the same postings do the
same. The payment is dated as the bill, or, in a terminal, `abo bill
--paid-on <date>`: on or after the bill's date (I-E3), so a bill paid by
transfer days after its date is booked with the day the money left. Paid from two money
accounts, in two commodities, or from one account in two postings at a
cost, it is refused with how to book it: the
bill crediting the payable with its total, then a payment from each
(B4). `--paid-on` with postings not read as a bill and its payment is
refused: by the rule the bill breaks, or, where they make a bill as they
stand, as having no payment to date.

### B3. The same bill twice — Supported
Filing a document already filed is refused; booking a document a standing
bill has is refused (MODEL.md I-B1); so is a bill owing what a standing
one owes, on the same account, dated within 7 days of it either side,
document or not and however it is split among expenses, unless it is said
to be another — `abo bill
--again`, or the checkbox on the form (N8). Under the same number of the supplier's
it is that bill whatever is said; two numbers are the same when their
letters and digits are, in lower case, so `OW-1042` and `ow 1042` are one.
A bill may name the partner who sent it (**From**, or `abo bill
--partner`): then two of theirs under one number are one bill, whatever
each owes.

### B4. Pay a bill, or receive an invoice's payment — Supported (browser, CLI)
A payment names the one bill or invoice it pays, by its id; whether that is
settled is what the amounts say. Browser: **Pay** on a bill or an invoice: the
date, the amount (what is open, to start with; less pays a part), the money
account it is paid from or into, and, paid in another commodity, what was
paid. CLI: `abo pay <id or invoice number>` (`--amount`, `--from`, `--cost`,
`--date`).
**Done when** the payment takes the amount off the debt's account, the debt
shows as part paid or paid, and the payable or receivable and what is open
agree (MODEL.md I-P3). Refused: more than is open, a debt that does not stand,
an account that is no money account, a date before the debt's.

**Bills** lists every bill and every document not booked yet, newest first,
each with its amount, what is open and where it stands; **Pay**, **Upload** for
a document the books lack, **Book it** and **Delete** for one not booked.
CLI: `abo bills [--open] [--json]`, each bill with its id, which `pay`,
`write-off` and `revert` take, and the documents filed and not booked. A
bill's number of the supplier's shows beside its description, its due date
beside its amount, and one with something open past it is overdue, there and
on the page, as an invoice is.

### B5. Write off what will not be paid — Supported (browser, CLI)
What a customer will never pay, or a supplier forgave. Browser: **Write off**
on the Pay page, to an account chosen for it. CLI: `abo write-off <id>
--to <account>`. An invoice is written off to an expense account; a bill to
an income account, or against the expense account it was booked to, which
takes the cost back. A
write-off moves no money, so another account is refused (MODEL.md N4).
**Done when** nothing is open, what was open is in that account, and the
debt shows as written off, not settled.

---

## C. Invoicing

### C1. Issue an invoice — Supported (browser, CLI)
**Issue an invoice**: customer (`--to` a line each, name first), one line per item
(`quantity|unit price|description`), optionally date, VAT rate, commodity,
the customer's tax number (printed under their address), why no VAT is
charged, the income account, which payment options it prints, their
reference and a note. CLI: `abo invoice`, with `--customer-tax-id`,
`--vat-reason`, `--income` and `--pay-to <id>`, repeatable. The income
account is `invoice.income` unless said: an export or a reverse-charge sale
may go to an account of its own, `Income:Exports` say, declared first, so
that a query reads them apart (`acct:^Income:Exports`); a
credit note takes back what its invoice booked, there. One that is no
income account is refused. With no option chosen it prints them all. With
none it says only when to pay; with one or more, "to the following" or "to
any of the following" and each option's name and details, side by side.
An invoice is stated to the places its commodity is declared with (A2).
Its VAT rate, unless given: none to a customer known to be in another
country — their tax number and the company's each name a country, as EU VAT
numbers do, and the two differ; the configured `invoice.vat_rate`
otherwise. The commodity it is in does not count: it says nothing of where
the customer is. `--vat-rate` (the form's VAT rate) is always the rate. The
invoice, and its preview, say the rate taken and why. At none, a
VAT-registered company says why no VAT is charged, and the refusal says the
rate defaulted and why. The log writes out the rate taken. `--preview <file.pdf>` (the
form's **Preview**) writes the PDF it would have, with the number it would
take, outside the books, PREVIEW across every page, and books, numbers and
commits nothing.
**Done when** the invoice is numbered next in its year (its place among the
year's invoices and credit notes), its PDF is under `invoices/<year>/`, the receivable, income and (under
the effective method) output VAT are booked, and the PDF and entry are in one
commit. VAT follows the configured method: none charged when not registered,
the gross booked to income under a flat scheme. Sending the form twice issues
one invoice. A failure — typst missing, say — leaves no commit, no files and
the number unused. Refused: an invoice at 0% VAT, given or by default, from a
company that is VAT registered, that does not say why; one dated before the invoice numbered
ahead of it (numbers follow dates), or after today (dated ahead by mistake,
it would hold every later one back); and one in another commodity charging VAT
when the books have no price for it in the company currency on or before its
date — the VAT is printed in the company currency too, with the price used.
Refused as well: an undeclared commodity; a VAT rate outside 0 to 100, or any
rate at all when the company is not VAT registered; a line that does not say
what it is for; and a total that is not above nought (to take an invoice back,
a credit note, F5). Issued with a field the books' own
template does not print — one copied in before the field existed — it says
so, naming the field, on the terminal and in the notice.

### C2. Find an issued invoice again — Supported (browser, CLI)
**Invoices** lists every invoice and credit note, newest first: number, date,
customer, total, due date, status, and a **PDF** button — greyed out, saying
why, when the books lack the PDF. Clicking elsewhere in a row opens the
invoice's page. The status is what the amounts say: open, part paid (and what
is open), settled, cancelled, or for a credit note the invoice it credits; an
invoice with something open past its due date is also overdue. **Open** shows
only those with something open. CLI: `abo invoices [--open] [--json]`. An
invoice's page lists what paid it, and what is open.
**Done when** each invoice shows where it stands.

### C3. Invoice in another commodity — Supported
The commodity field (`--currency`), declared with its places; the invoice is
stated to those. It needs a price of its commodity in the company's
currency on or before its date, which it keeps: its VAT is stated in the
company's currency at it, and its entry booked at it (MODEL.md I-E4).
**Done when** the PDF is in that commodity, and the entry has the
receivable in it at its cost in the company's currency, on a receivable of
its own for that commodity (`Assets:Receivable:USD`, declared with it, MODEL.md
N12), and income and VAT in the company's currency. A bill owed in another
commodity is owed on a payable of its own likewise. Paid at another cost
than it was booked at, the payment books the difference to
`Income:ExchangeGains` or `Expenses:ExchangeLosses`, and says so.

### C4. Invoice a partner, or under an agreement — Supported (browser, CLI)
The invoice form's **Partner** fills in their name and address when the
customer is left blank, and their tax number when that is; the invoice
keeps them as printed. A
period, from and to, may be printed on it. **Invoice** on an agreement's
page opens the form under it, to that party, filled in from the invoice
template of the version in force today; what is different this time is
changed there. An invoice under an agreement is to one of its parties;
the agreement's period limits none: one dated after it has ended is
booked too, a last invoice for what was done under it. CLI: `abo invoice --partner <id>
[--agreement <id>] ...`, what is not given taken from the template; the
log writes out what it copied and what was left blank, so the command run
again issues the same invoice.
**Done when** the invoice's page names the agreement, the agreement's page
lists the invoice, and `hledger reg tag:agreement=<id>` and
`tag:partner=<id>` list it.

### C5. Issue again — Supported (browser, CLI)
On an invoice's page, **Issue again** opens the form filled in as it was —
lines, terms, reference, partner, agreement — for another like it, dated today. To a
partner, it is to them as their details are now; the customer is left
blank. CLI: `abo invoice --like <number>`, what else is given taken over it.
**Done when** the new invoice says what the old one did, numbered next.

---

## D. Reconciling

### D1. Reconcile an account with a statement — Supported (browser, CLI)
**Reconcile**: account, commodity, statement date and the closing balance on
the statement. Tick every posting the statement shows and **Record the
statement**; **Take out the statement** takes out the latest. CLI: `abo
reconcile` to see, `abo record --balance <b> <ENTRY.N…>` (or `--all`), `abo
unrecord`. **Show** updates the figures without changing anything.
`abo reconcile` shows the balance in the books beside what is cleared;
`abo record` says, once it has recorded, whether the books agree, or what is
not yet cleared.
**Done when** the statement is recorded with the postings it clears, as one
commit, and its balance is what they and the earlier statements clear (MODEL.md
I-S3); when every posting to it on or before its date is cleared, the journal
asserts the balance for hledger to check too. Refused: a balance that is not
what is cleared, a posting cleared twice or to another account, a statement in
a closed period. Once it is recorded, nothing is booked to the account in its
commodity on or before its date (N7): dated after it, or the statement taken
out first.

### D2. Reconcile cash or a wallet — Supported (as D1)
Any asset account and any commodity.

---

## E. Reports

### E1. Profit and loss for a period — Supported (browser, CLI)
**Reports**, Profit and loss, a period (`2026`, `2026q1`, `last month`, or
`ytd`, 1 January through today). CLI: `abo pl --period …` (or `-p`), with
`--json` or `--pdf`. The heading names the period's first and last day, as
hledger reads it: `Profit and loss, last quarter (2026-07-01 to 2026-09-30)`.
**Done when** income and expenses are listed with totals and the profit for
the period, matching `hledger balance` over the same period. Downloading a PDF
changes nothing in the books.

### E2. Balance sheet at a date — Supported
CLI: `abo bs 2026-12-31`, or `--date`.
**Done when** assets, liabilities and equity are listed, each account in its
own commodity and, where that is not the company's, in the company's
currency beside it — at the latest price, or at cost where there is none —
with totals in the company's currency; what exchanges come to against their
cost is one equity line; unclosed profit shows as an equity line; and the
bottom line (assets less liabilities and equity) is nil.

### E3. Ask hledger anything — Supported (CLI)
`abo balance …` and `abo register …` pass their arguments to hledger: a query, and the
options that choose what is reported and how — periods, depth, value,
the output format. Each account is in its own commodity; a plain `abo
balance` shows beside one not in the company's currency what it comes to in
it, as the balance sheet does. `abo entries` takes patterns, as hledger takes
a query: `^pens$` for the description Pens alone. (A statement clears postings in abo's own tags, not
hledger's cleared mark, so `--cleared` says nothing of reconciling.) Any other option is refused, so that they
read the books and no other file, write none, and take no `hledger.conf`;
neither does any report abo makes.

---

## F. Checking and correcting

### F1. See what was done — Supported (browser)
**Log**: every change to the books, oldest first, in words — "Booked bill 3:
Hosting"; reads and refusals change nothing and are not there. Each opens to
the `abo` command that made it, every default it used written out, and the
diff its commit made, documents shown as binary. The last 50 show, and **Show all** the rest.
CLI: `abo log` (`--since <date>` for a day's changes), and `abo entries
<words>` to find an entry and its id.
**Done when** the last change appears as a command that, typed, would make it
again.

### F2. Undo something just done — Supported (browser, CLI)
Every change that succeeds says so in a green notice that fades after ten
seconds, with **Undo** on it while it is the last change; the **Log** offers
**Undo** on the last change. An Undo button takes back only the change it
was shown with: one made since, in a terminal say, refuses it. CLI: `abo
undo`. The Log shows each change as the command that makes it, quoted as a
shell takes it, with every default it used written out.
**Done when** the books are as they were before the last change, as a new
commit, so git keeps both; an entry taken back keeps its id, which no later
entry is given. Undo again, and the change is made again. Refused when the
last commit is not abo's last change; and when the last change issued an
invoice or a credit note, which may be with the customer: it is cancelled by a
credit note (F5), and the refusal names the command. Refused too, changing
nothing, where it would write over a file of the person's own that is not
committed, or when a git hook
refuses its commit. Anything older is reverted (F7).

### F8. Changes not made by abo — Supported (CLI, browser)
The books are what abo's commits hold, read from git. A file of abo's edited
on disk changes nothing they say and holds nothing up: `abo check` notes it at
its line, and `abo restore`, or the next change, writes it again and keeps the
edited one under `.abo/aside/`, saying where. A commit made by hand that
changes abo's files, or a branch reset, is the same: the next change puts the
branch back where abo left it, and keeps the commit as the branch
`aside-<commit>`. A commit that changes none of abo's files, a template or a
corporate document say, is taken in as it is. A template edited and not
committed holds up invoices alone, and a corporate document edited holds up
the command that would write over it.
**Done when** every figure and every change is as if the edit were not there,
and what was typed is still to be found.

### F9. After abo was stopped half way — Supported (CLI, browser)
A change is made whole or not at all (MODEL.md §5). abo killed in the middle
of one — the terminal closed, the server restarted, the power cut — leaves
the books as they were, or with the change made; the files on disk may then
be behind, and the next command that changes the books writes them. Nothing is
to be done by hand. What it does not cover is in MODEL.md §5.

Where the books are a copy of others, abo changes the copy it is run in, and
git brings the two together (MODEL.md §8). abo-web does so for the copy it
serves: where a change is made and cannot be pushed, it says so, keeps it,
pushes it again as each page is opened, and takes no other until it is there.
**Done when** the books are as the last commit has them, or the change is
committed whole, and `abo check` says no problem.

### F3. Take out a statement recorded by mistake — Supported (browser, CLI)
**Take out the statement** on Reconcile, or `abo unrecord`: the latest
statement of the account, as only the latest can go (MODEL.md §5).

### F4. Take back a filed document — Supported (browser, CLI)
**Delete** on a document not booked, or a reverted bill's, or `abo unfile
<path>`. One a standing bill has stays; so does one dated in a closed period.

### F7. Revert a booking — Supported (browser, CLI)
For a booking that stands and turns out wrong, the bookkeeping way: open its
page and **Revert**. CLI: `abo revert <id>`, dated today unless `--date` says
otherwise.
**Done when** a new entry carries the opposite amounts and names the one it
reverses, which stays. What rests on it goes with it, in the same change: the
payments of a bill, what was spent of an amount bought (MODEL.md §5.9). abo
says each. Refused: one already reversed, an invoice (corrected by a credit
note, F5), and a credit note.

### F5. Correct an issued invoice — Supported (browser, CLI)
An issued invoice is a document the customer has; it is corrected by a credit
note that cancels it in full, and a new invoice. Browser: open the invoice and
**Correct**, which asks first, saying what the credit note will do, and
**Issue the credit note**: it is issued, dated today, and the invoice form opens
filled in as the cancelled invoice was. CLI: `abo credit <number>` (`--date`,
`--note`), then `abo invoice` as usual.
**Done when** the credit note has the next number in the series, its PDF says
"Credit note" and repeats the invoice's lines negated, and its entry negates
the invoice's. Refused: an invoice a standing payment pays (revert it first),
one cancelled already, and a credit note.

### F6. Close a period — Supported (browser, CLI)
**Closing a period** on the company page, or `abo config set
company.closed_through 2026-06-30`. Nothing dated on or
before it is added, no document there filed or taken out, and no statement
or price there added or taken out; the date only moves forward (MODEL.md N2,
N6). A date after today is refused, as today's entries could not be booked
either; on the CLI alone, `--after-today` says it is meant (N1). Setting it is a change like any other: while it is the last, Undo takes
it back, for a date typed wrong, as the refusal to move it back says.

---

## G. Phone

### G1. Photograph and book a bill on a phone — Partial
The pages work at phone width, and the upload offers the camera, the photo
library or a file. Each company's pages carry a web app manifest of their own
(DESIGN M6), so each set of books installs as its own app, named for the
company. Chrome finds them installable with no errors, for one company served
under a prefix too (`node tests/installable.mjs
<url>`). An iPhone takes the icon from `apple-touch-icon`.
Behind TLS under a real host name it installs too; over plain HTTP there,
Chrome refuses it (`not-from-secure-origin`).
**Open:** not yet added to a real phone's home screen, on Android or on an
iPhone. A phone offers to install only over HTTPS, so try it behind the TLS
that `abo-web serve` expects in front of it. On the iPhone, see whether an
invoice's PDF or a bill's document, opened from the app, leaves a way back:
they open in the same window, and an app on the home screen has no back
button there.

---

## H. Deferred

Listed so the list is complete; each has its trigger in DESIGN.md.

- **Bank import** (§12) — not on the roadmap: banks' exports vary too much.
- **Payroll** (§12) — not on the roadmap: a salary is a posting template on
  the employee's agreement.
- **Year-end closing entries** (§12) — until then unclosed profit is a computed equity line.
- **Tax return** (§12) — not on the roadmap: each country's form is its own.

---

## Swarm testing: when a swarm is done, and how progress is judged

Decided with the user on 2026-12-07; what is tested narrowed by the user on
2026-12-16, from round 23 on.

**A round** is five testers, each playing a careless user of abo's commands
and of abo-web (typos, wrong flags, flags against the settings, wrong order), on
one commit, each with the same budget of turns. Counts are compared only
between rounds of the same budget and the same scope: rounds 1 to 22 tested
hand edits and git carelessness too.

**In scope:** books changed by one abo at a time, in a terminal; and books
served by abo-web to several people at once, alone or as a clone of a bare
home that others push to. Of git, only what setting these up takes.

**Out of scope:** files in the books edited by hand, the hand journal, and
git commands that rewrite, merge, branch or commit in the books; a disk that
is full or read-only, and a git that is killed (the user, 2026-12-18); a
command interrupted, a signal, and two people running abo on copies of their
own at once, whose copies git brings together (the user, 2026-12-21). One tester
checks one thing of these: an edit by hand of a file abo writes is said by
`abo check`, changes no report, and is undone by `abo restore`. Anything
else found there is recorded as rough.

**Each finding is of one class.**
- **Wrong:** after commands a careless user might give, the
  books, or what abo reports of them, are not what MODEL says; or abo
  changed or lost something committed without being asked; or a guarantee
  of MODEL's (ids, invoice numbers, the closed date) fails without abo
  saying so.
- **Stuck:** the books are in a state from which no command abo offers and
  no step it names leads to books abo accepts; or a command abo offers is
  refused.
- **Rough:** any other finding: wording, a suggestion missing or less apt
  than it could be. Recorded in the round's section, not chased.

**A finding is of a family:** the mechanism in abo that produced it,
stated as "abo does X where Y". Before a wrong or stuck finding is
mended, its family is named. Where a change to the mechanism takes away
the whole family, that change is made, or put to the user where it is
a decision; a patch for the one finding is made only where the mechanism
stays, and the reason it stays is recorded. Families are listed below.

**The stopping rule.** A swarm ends at the first round that finds nothing
wrong and nothing stuck on the commit it runs on. Until then, the findings
are mended and another round runs on the mended commit, since a mend
can bring a finding of its own. Rough findings never keep a swarm going.

**Progress** is judged from round to round on four numbers, each of which
should fall to nought:
1. wrong and stuck findings;
2. of those, the share brought by the mends of the round before; a share
   that rises says the mends bring more than they take away;
3. families never seen before;
4. findings in a family recorded as closed; each reopens its family.

The rough count is no measure of progress: testers report rough edges
without end.

**As recorded so far** (rounds before this rule; their counts mix the
classes and their budgets differ, so they give only a direction):

| Round | Findings | Brought by the mends before |
|---|---|---|
| 2026-12-03 | 27 | 10 (37%) |
| 2026-12-06 | 26 | 10 (38%) |
| 2026-12-07 | 13 | 7 (54%) |

Findings fell, and the share the mends brought rose.

**Measured under the rule** (five testers, about 80 tool calls each; only
wrong and stuck findings, each verified before it is counted):

| Round, on | Wrong or stuck | Brought by the mends before | New families | In a family closed |
|---|---|---|---|---|
| 1, 58ca23e | 13 | 4 (31%) | 1 | 7 |
| 2, 820ea67 | 10 | not counted | 0 | 10 |
| 3, 8317d16 | 15 | 1 (7%) | 5 | 10 |
| 4, bd8868d | 15 | 10 (67%) | 3 | 5 |
| 5, 789148e | 10 | 8 (80%) | 1 | 9 |
| 6, b0a72d5 | 9 | 5 (56%) | 0 | 9 |
| 7, 063cd24 | 8 | 3 (38%) | 1 | 7 |
| 8, d1162e8 | 10 | 5 (50%) | 1 | 9 |
| 9, 8d75f2d | 8 | 5 (62%) | 1 | 7 |
| 10, c6b4cc0 | 11 | 7 (64%) | 1 | 6 |
| 11, 9fd7a37 | 8 | 5 (62%) | 0 | 8 |
| 12, 7dd58a5 | 11 | 9 (82%) | 0 | 10 |
| 13, c5960f5 | 8 | 6 (75%) | 1 | 7 |
| 14, c6d947d | 9 | 5 (56%) | 2 | 7 |
| 15, 07a0eea | 3 | 2 (67%) | 1 | 2 |
| 16, 8876068 | 10 | 4 (40%) | 2 | 8 |
| 17, ff26462 | 6 | 5 (83%) | 1 | 5 |
| 18, d7f9d4b | 9 | 8 (89%) | 1 | 8 |
| 19, c0b47d9 | 15 | 13 (87%) | 2 | 7 |
| 20, 17692da | 18 | 15 (83%) | 3 | 4 |
| 21, 36eb30a | 23 | 17 (74%) | 6 | 9 |
| 22, c172b38 | 8 | 7 (88%) | 1 | 6 |
| 23, 10bd034 | 18 | 0 (0%) | not counted | not counted |
| 24, d660299 | 9 | 2 (22%) | not counted | not counted |
| 25, f9a3e2f | 8, and 2 doubtful | not counted | not counted | not counted |
| 26, 61873a8 | 7, and 2 doubtful | not counted | not counted | not counted |
| 27, a14d60c | 9, and 3 doubtful | not counted | not counted | not counted |
| 28, fceaf52 | 15, and 3 doubtful | not counted | not counted | not counted |
| 29, bfb24f6 | 10, and 4 doubtful | not counted | not counted | not counted |
| 31, 57e88d4 | 6, and 3 doubtful | not counted | not counted | not counted |
| 32, a38e9dd | 15, and 5 doubtful | 4 of the 15 | not counted | not counted |
| 33, bccb133 | 16, and 9 doubtful | 3 of the 16 | not counted | not counted |
| 34, ebfa6d0 | 11, and 8 doubtful | 8 of the 11 | not counted | not counted |
| 35, 943c3dc | 1, and 4 doubtful | 1 of the 1 | not counted | not counted |
| 36, 2d78566 | 3, and 6 doubtful | 1 of the 3 | not counted | not counted |
| 37, 91d5dd9 | 7 | 5 of the 7 | not counted | not counted |
| 38, 78fa500 | 3 | 2 of the 3 | not counted | not counted |
| 39, f742458 | 2, and 4 doubtful | 1 of the 2 | not counted | not counted |
| 40, d338de7 | 1, and 2 doubtful | 0 of the 1 | not counted | not counted |
| 41, 577123d | 0, and 1 doubtful | none | not counted | not counted |

**Families**, as of 2026-12-07:

| Family | Status |
|---|---|
| abo and hledger read the same text apart | Reopened by round 1: an account's `type:` tag, and the reports' hledger not told to read past a failed assertion. Closed for hand entries by the one reader (§8, 2026-12-07); a declaration's tags and the flags of each run of hledger are what remain |
| What abo's commits gave is read from a history a person rewrites | Reopened by round 1, five findings: undo, an invoice replaced in a merge, an entry in a closed period changed, a document squashed out, a checkout of HEAD offered. Each now compares with `refs/abo/last`; open until a round finds none |
| Advice is written apart from the rule that judges it | Open: round 1 found an offer that escaped the trial by its wording, a count of commands the trial cannot try, and advice by hand that is never tried. Narrowed by trying each command on a copy (2026-12-03); a hint is made by reading the refusal's wording |
| The trial copy reaches past itself | Brought by the copy (2026-12-03); patched 2026-12-06 and 07; open |
| git's output is read as the user's settings shape it | Closed by running git with fixed settings (2026-12-03) |
| A hand change waits on tidy, which refuses it | Kept by decision: each deadlock is mended where it is |
| An amount in a commodity other than the company's is shown or valued otherwise than booked | Open (2026-12-07: BTC shown to no places, USD income not valued; round 1: what has no cost valued at nought, a receivable's lots shared between its debts) |
| An account named after a commodity is read as its parent's in it | New in round 1: so read where the parent has an account of its own under it, and takes no postings (I-A2); now only where every account under the parent is in a commodity. Open |

## CLI swarms of 2026-11-26 and 27: wording still to mend

The six swarms that tested paying on another day, one log line per change,
`bill.payable`, retired names (N15, I-A4) and agreement removal found, besides
what was fixed, messages that say something untrue, unclear or unfollowable.
None changes what the books hold. Recorded here, to mend together:

- **A parent's move refused for a retired child holding a balance again**
  suggests `abo account move <child> <mark>` without the refused move's
  `--date`; run as given, it dates the child's move today, and the parent's
  move at its own date is then refused.
- **A move onto the parent of a retired account**, refused under I-A2, names
  the account moved as the one that stays under it, not the retired one.
- **I-A2 on a posting to an account with accounts under it** offers a
  retired child as one to post to.
- **`account remove` of a mark's target with an account in a commodity**
  says "take those out first", where taking that one out is refused under
  I-A4: the I-A4 reason is the one to give first.
- **`payment-options add --help`** does not say that the default account
  follows a move.
- **`abo check`'s undo note** tells to "move elsewhere" a tracked file edited
  by hand; and, for a file the last change took out, says the change
  "wrote" there.
- **N15 with a broken mark** (marked moved to itself, or to an undeclared
  account) says it was moved to that account: the I-A4 problem is the one
  to say.
- **`abo check` of a stray untracked file** under `invoices/` or `journal/`
  says "by hand, then committed yourself", where the commands say to move
  it out.
- **A document changed by hand** (its hash no longer the one filed) is
  offered "commit it yourself", which leaves the books broken; a tracked
  file deleted by hand is told to be "moved elsewhere".
- **A bill paid from two money accounts with no payable set** names an
  undeclared `Liabilities:Payable` where a liability is declared.
- **N15 for `config set bill.payable <old>:CHF`** says it was moved to the
  base account, not its account in CHF.
- **Payment option refusals** name the question's key or label, not the
  flag given (`address` for `--wallet`; "Account the money arrives in:").
- **N15's Try for a payment option** lists `--income`, `--from`, `--to`, not
  `--account`, the flag given.
- **A payment option's kind changed** stores an empty label, not the new
  kind's default, as an add stores it.
- **A move of an account in a commodity onto a declared parent** says "post
  to Assets:Z"; the "moves with its account" reason is the one to give.
- **`corporate rm` of a directory holding an untracked file** says
  "Removed", though the directory stays for that file.
- **A bill paid when it came, the payable typed without its commodity**,
  gets no "is booked as … :CHF" notice in one case where a plain bill does.
- **A dangling symlink at an untracked `contracts/<id>.toml`,
  `invoices/**/*.json` or `journal/*.journal`** stops every command with a
  raw "No such file or directory", where it is a change abo did not make
  and is to be moved out.
- **A journal file renamed by hand** (`mv journal/2026.journal journal/x.journal`)
  is refused naming the old path alone; following that, the new one is
  refused next: both are named at once for `invoices/` and `contracts/`.
- **A comment committed by hand in a journal** makes every change say to run
  `abo tidy`, which then refuses, rightly, as it would drop the comment.
- **`abo.toml` deleted or renamed by hand** is said as "there are no books
  here", with `abo init`, where it is a change abo did not make, restored
  from the last commit.
- **`abo check`'s mend for a payment option on the receivable** says "at the
  line named" and names none; `abo payment-options edit <id> --account …`
  mends it.
- **A bill paid when it came with no payable set** suggests
  `abo config set bill.payable <a retired account>`, which N15 refuses.
- **I-C3 for an account under the receivable as a payment option's** gives
  the receivable itself as the one meant, which I-C3 refuses too.
- **Two different marks on one line** are said with a value repeated
  ("Assets:Bank and Assets:Cash and Assets:Bank").
- **Raw words for odd template paths:** a file at `templates`, or a
  directory at `templates/invoice.typ`, gives the system's or typst's own
  words, the latter with advice to commit it, which git cannot.
- **A document changed by hand and committed** (an issued invoice's PDF) is
  told "by hand, at the line named": a PDF has no line; reverting the hand
  commit is the way.
- **The revert advice for books that cannot be read** pointed to `abo log`,
  which cannot run on them; it now names the commits made by hand.
- **A staged journal file that `main.journal` does not include** is offered
  "commit it yourself"; committed, `abo tidy` takes it out and says
  "Rewrote". Nothing is lost (undo puts it back), but "Rewrote" for a
  deletion, and the offer, mislead.
- **A file not tracked, refused as a change abo did not make,** shows nothing
  after "holds a change abo did not make:".
- **Asked on the terminal, a payment option's account** that N15 or I-C3
  refuses ends the command, where one not an asset is asked again; changed
  to a bank, an option is offered no account holder, where `add` offers the
  company.
- **A report or preview path through a dangling directory link** gets the
  system's "File exists"; one through a link outside the books into them is
  said to be "in the books, or leads there", without naming the link.
- **I-C3 for a setting naming a moved account** names no key, says two
  options' alike, and points to a line it does not name; the mend is
  `abo payment-options edit <id> --account <new>` or `abo config set <key>`.
- **N15 for a setting** says "the settings name" the new account, where they
  would name the old; a change refused over problems already there names
  an account not yet declared.
- **`abo check` for a payment option on an account in a commodity of a moved
  account** advises declaring that account, which leaves the problem.
- **`abo undo` with several files staged** names one at a time.
- **Advice for an edit already committed** says "or … is committed as it is"
  after "Mend it by hand"; one clause would do.
- **A no-break space** where abo writes a plain one is shown as a plain one in
  "it says … where abo writes …", so the two quoted lines look alike.
- **A comment after a posting's amount** is reported at the entry's date line,
  not the posting's; an indented comment line under a posting is said to be
  "a comment after its amount".
- **`abo undo` blocked by a hand commit** points to `abo revert <entry>`, where
  abo's change was a corporate one, which `abo corporate rm` takes back.
- **`abo undo` with a hand file staged under `corporate/`** says to move it out
  of the books; unstaging alone is enough.
- **A problem in an invoice's content** is said at its entry in the journal,
  which then gets "mend by hand" advice besides the right one for the
  content.
- **An option's label stored empty** (following its network or kind) is
  offered as no default when asked again.
- **A file where the `invoices` directory goes** gives the system's "Not a
  directory".
- **Not built: replaying `corporate add` in place.** Its log line names each
  document where it landed in the books; replayed with the document copied
  to that same place, the add refuses the file there as not committed. A
  replay copies it elsewhere first, as the tests' does. (Taking such a file
  in was tried and taken out again: undoing it could not tell a file that
  lay there from one brought from elsewhere without keeping copies aside,
  which brought problems of its own.)
- **Suggestions, not defects:** `abo account list` could show where a moved
  account went; `agreement remove` could name the copies it takes out; the
  `unfile` refusal of a contract copy could point to `agreement remove`.

## Swarm round 41, on abo's commands and abo-web (577123d): clean 2026-12-22

abo-web at 9d66957. Nothing wrong or stuck; 1 doubtful, of abo, mended with
a test in `tests/regressions.rs`. Testers 1, 3, 4 and 5 found nothing doubtful
either.

1. Doubtful: a revert refused under I-E5 named, among those to revert first,
   an entry that took of the same lot and left enough for the entry made to
   stand again. Of those, only as many as stand in its way are named, the
   latest first, judged by the lots.

## Swarm round 40, on abo's commands and abo-web (d338de7): found and mended 2026-12-22

abo-web at da729ce. 1 wrong and 2 doubtful, none stuck; all of abo, none
brought by round 39's mends. Each mended with a test in
`tests/regressions.rs`. Testers 1, 3 and 5 found nothing wrong or stuck.

1. Wrong: I-E5 was judged by the day alone. A reversal dated back took a
   lot a later entry took that day, which a reversal the same day gave back:
   the day netted, and it was taken. Each entry is judged too, net of what
   it gives and takes itself, against a lot of an earlier day.
2. Doubtful: an agreement ended one way and ended again the other way lost
   how it ended (G-T2 "stays so"); that is refused, and only the day moves.
3. Doubtful: a bill paid in the same change, refused by N8, did not name the
   payment's own fault (I-E3); the operations after a refused one are judged
   on the books it would make, and what they break is named too (§5.7).

Rough, mended besides: abo-web's hint for a command no page does said
"abo abo".

## Swarm round 39, on abo's commands and abo-web (f742458): found and mended 2026-12-22

abo-web at 2b7031f. 2 wrong and 4 doubtful, none stuck; all of abo. Each
mended with a test in `tests/regressions.rs`. Tester 5, on abo-web shared,
found nothing wrong or stuck.

1. Wrong, of round 38's mend 2: re-standing a reversal named, as having taken
   a lot since, a reversal that gave it back; following the advice put back a
   payment never meant. `took_since` counts a take only on the lot's side.
2. Wrong: `unrecord --account A:USD --commodity EUR` took out A's statement
   in EUR; an account in a commodity holds that one alone, and it is refused.
3. Doubtful: `--vat-reason` with a rate above nought was taken and dropped
   unsaid (testers 3 and 4). It is refused; of a template's rate and reason,
   one typed, or amended, takes the other's place; I-T3 refuses a template
   with both.
4. Doubtful: reverting a reversal whose bill's number another bill had again,
   by its reversal reverted, was refused by N8 alone, naming nothing to
   revert. That reversal is named under I-R3, which N8 needs.
5. Doubtful: an invoice in a commodity not declared nor priced was refused by
   I-E5 too, judging amounts it could not; I-E5 needs I-A1 and I-E4.
6. Doubtful: `bill --for` with postings was taken and dropped (clap waives
   `requires` beside a conflict); it is refused.

Rough, mended besides: a write-off of a bill booked to no expense said "but
to ;"; the bill's `vat.input` refusal named a class and a command.

## Swarm round 38, on abo's commands and abo-web (78fa500): found and mended 2026-12-22

abo-web at 1f12370, the first round of abo VAT-agnostic. 2 wrong, 1 stuck and
1 doubtful; 2 of the 3 brought by the VAT change. Each mended with a test in
`tests/regressions.rs` of either repository. Testers 2 and 5 found nothing
wrong or stuck.

1. Wrong, of the VAT change: a rate left blank under an agreement whose
   template gives one was logged by leaving `--vat-rate` out, so the line read
   back took the template's rate ("a bug in abo"); it is logged blank.
2. Wrong: reverting a reversal whose entry's lot a later entry took since was
   refused with advice to date it later, which did not help; the refusal
   names what took the lot, to be reverted first (`revert::took_since`).
3. Stuck, of abo-web and the VAT change: with `vat.output` unset a rate was
   refused, sending the user to the Company page, where no VAT account could
   be set; the page sets both.
4. Doubtful: an exchange account could be named as a VAT account, leaving
   every invoice or bill with VAT refused with advice no command could follow;
   I-C3 refuses it.

Rough, mended besides: the README's `abo init` gave the removed `--vat`; the
bill form hid its VAT field where `vat.input` was unset, so VAT typed was
dropped unsaid; a page waited on a home that did not answer twice over, 40
seconds, not 20; `--due-days` took more than the ten years terms are held to.

## Swarm round 37, on abo's commands and abo-web (91d5dd9): found and mended 2026-12-22

abo-web at 268a687. 4 wrong and 3 stuck, 5 of the 7 brought by the changes
before it (revert of one entry, agreements as information, typed flags);
each mended with a test in `tests/regressions.rs` of either repository.

1. Wrong (three testers): an agreement's template refused lines and rates
   its flags take (`2|1,500.00|x`, `8,1`); I-T3 and the template's readers
   read them by the flags' types.
2. Wrong: `--item=` given blank took the template's or `--like`'s lines; it
   is no line, refused as such (5.6).
3. Wrong: crediting or reverting a debt named only what paid it, oldest
   first; it names all that rests on it, the latest first.
4. Wrong, of abo-web: a notice dropped abo's warnings (an invoice outside its
   agreement); abo works them out from the log, for the command line and the
   page alike (`views::warnings`, `Store::warned_of`).
5. Stuck: a credit note was named to be reverted first; where one rests on
   an entry, the refusal says the entry stays.
6. Stuck: an account moved in as another's account in a commodity was lost
   when that one moved; it moves with it (`Books::now`).
7. Stuck, of abo-web (two testers): a reverted bill's document could not be
   booked again from any page; Bills offers "Book it again".

## Swarm round 36, on abo's commands and abo-web (2d78566): found and mended 2026-12-22

abo-web at aa869d2. 3 wrong and 6 doubtful; each mended with a test in
`tests/regressions.rs` of either repository.

1. Wrong: a bill booked again with the document of one reverted kept it when
   the first stood again; a document keeps the bills it was of, and goes back
   to the one that stands again.
2. Wrong: a revert that nothing cures was refused for all later entries tried
   with it, naming a payment of another; it is refused for itself.
3. Wrong, of round 35's mend 5: abo-web asked the home its branch, but read
   the books' branch off the note git made at clone; the note is set from the
   home's answer at each request.
4. Doubtful: `--with` kept the day asked, and said that what went with it
   rested on it; the day is the latest of them all, and it goes with it.
5. Doubtful: a terminated agreement's last day was said to be the day given,
   where its own end came earlier.
6. Doubtful: a bill paid before its day was refused with I-P2 beside I-E3;
   I-P2 needs I-E3.
7. Doubtful: `--commodity`, `--from` and `--account` given blank were taken
   as named.
8. Doubtful, of abo-web: a bill form's VAT where none is reclaimed was taken
   off the total and dropped; it is refused.
9. Doubtful, of abo-web: a bill paid when it came, of lines, came back to be
   booked again unpaid, or refused; its lines say what paid it.

Mended as rough: edits set aside twice in a second no longer share a directory.

## Swarm round 35, on abo's commands and abo-web (943c3dc): found and mended 2026-12-21

abo-web at bb08083. 1 wrong, found by two testers, and 4 doubtful; each mended
with a test in `tests/regressions.rs` of either repository.

1. Wrong, of round 34's mend 3: a revert searching all later entries took an
   id undo had taken back for one, and was refused "no entry has the id N",
   or refused where it is taken. Gaps are left out of the search.
2. Doubtful: an entry reverted twice was refused with I-E5 and I-P2 beside
   I-R1, of holdings that mean nothing; both need I-R1 now.
3. Doubtful: books opened in BTC had two places; BTC's are eight (I-K0).
4. Doubtful: a document filed for a day closed since was offered Delete alone
   in abo-web, and its form gave the closed day. It is booked on the first
   open day, by the terminal too where no date is given.
5. Doubtful: the home's HEAD moved to another branch was not seen, as git
   notes it at clone; abo-web asks the home at each fetch, and is read only
   where the copy follows another branch.

Mended as rough: `--document`, `--amount` and `--like` given blank are none;
an invoice's line reads a comma as an amount does.

## Swarm round 34, on abo's commands and abo-web (ebfa6d0): found and mended 2026-12-21

abo-web at c26c5bc. 10 wrong, 1 stuck, 8 doubtful, each made again from fresh
books by the tester's script, and each mended, with a test in
`tests/regressions.rs` of either repository. Eight of the eleven came of round
33's mends: the cascade of reversals, the bill form, a form mended on its page.

**abo.**
1. Wrong: `0,125` was booked as 125 and `1,2345` as 12,345. A comma that groups
   no thousands is now a decimal point; `1,234`, which is either, is refused.
2. Wrong: a revert asked on a closed day took an unrelated later entry back,
   only to move its day past the closing. Such an entry is no part of it: the
   day is refused (MODEL §5.9, step 5).
3. Wrong: a revert that needed a later entry not sharing an account was
   refused. The search goes on to all later entries, latest first, and is
   then narrowed again (step 3).
4. Wrong: a revert held up by a statement on what rests on the entry was told
   of the entry alone, with advice that did not help. It is now told of all
   that would go back, N7 and `abo unrecord` included.
5. Wrong: an external invoice's credit note could be reverted. It stands, as
   abo's own do (I-R1).
6. Wrong: a debt could be written off to an exchange account (N16).
7. Stuck: a bill whose document's day was closed could not be booked. An entry
   is now dated on or after its document (I-B1), the first open day say; a
   date given blank is the document's.
8. Wrong: the Accounts page valued income and expenses in another currency at
   the latest price; now at what they were booked at, as the P&L has them.
9. Doubtful, mended: a VAT account in a commodity, or the account payments come
   from, is refused as a VAT account; an agreement's template is held to the
   settings' bounds; `--pay-to` given blank is every option; MODEL §5.7's
   example agrees with its rule.

**abo-web.**
10. Wrong: a form mended on its page ("Add … as a new account") carried the
    short commit, which no change since was compared with: made on books
    changed meanwhile. It carries the whole commit.
11. Wrong: a partner added under an id in use was shown again as that
    partner's form, whose Save overwrote them.
12. Wrong: a bill's lines written beside "Paid already?", the VAT or what it
    is for dropped those; refused now, saying why.
13. Wrong: Undo refused and sent again went to a page that answered nothing.
14. Doubtful, mended: a bill paid when it came, corrected, came back unpaid;
    one corrected after its period closed is dated on the first open day.

**Rough, left:** amounts in a VAT rate, a price or terms take no comma; a
form refused for books changed meanwhile asks for its document again and
labels its fields raw; a stale company form puts back fields another
changed; success messages name no amount; list orders; search by part of a
number.

## Round 33's findings mended, and two people new to abo-web, 2026-12-21

**Reverting.** A reversal is the exact opposite of its entry, posting by posting
and lot by lot (MODEL.md §2.3); where other entries rest on it, they go back
with it, as few as will do (§5.9). This answers 1 and 14. Of 60,000 random
books, every entry could be taken back but where a customer holds the paper. A
day that is refused, closed say, takes nothing else back.

**The rest, in abo.** Each rule names the rules it needs, and I-E5's three
faults are told apart (2 to 6); what a template or an old invoice brings along
is fitted to the settings as they are (7, 8); a filed PDF knows what books it
(15); the exchange accounts are guarded on every side (16).

**The rest, in abo-web.** A page goes on from its own change (9, 10); a
document kept for a form is kept a day (11); a button is shown where abo would
take it (12); the home is the remote the branch follows (13). A form refused
keeps what was typed, the small ones too.

**Two simulated users**, a café owner on a phone and a bookkeeper on a laptop,
each did a list of jobs in a browser. What hindered them, and what became of it:

| Found | Now |
|---|---|
| A bill was its lines in hledger's writing | Its total, the VAT in it, what it is for, paid or not; lines for the rest |
| `50,00` was no amount, a machine paid by card no bill | Both are taken, by abo |
| An account declared from a form: "book it now", and a countdown; two thought it was booked | "Not booked yet", with the button |
| A misspelt account: one button, which declared the misspelling | The account meant, first |
| A bill paid was reverted, dated today, and typed again | Reverted on its own day where that is open, and opened again as it was |
| The bank check lost ticks, date and balance to a missing fee | "Still to explain", and the fee booked from there and ticked |
| Eleven icons without words on a phone | A menu with words |
| An invoice's lines as `1\|100\|Work` | A box for each part |
| VAT "Not registered" unless looked at, as books are opened | Asked, with no answer offered |
| No bill found by its supplier; no account renamed; no amounts on a partner's page; no month in reports; a PDF of another period than shown | Each is there |
| Nothing for the accountant | One zip of a year, under Backups |

**Left as it is.** The bookkeeper missed a VAT report. abo makes no tax return
(DESIGN.md §12); a VAT account's page gives a quarter by one press.

## Swarm round 33, on abo's commands and abo-web (bccb133): found 2026-12-21

abo-web at 0cefe1b. 13 wrong, 3 stuck, 9 doubtful; each of the 16 made again
from fresh books by the tester's script. All are mended; how is in the section
above this one. "New" marks what the mends since round 32 brought, told by running the
same scripts on that round's build. One finding, 1, books a wrong figure.

**What an entry gives back is taken in the wrong order.**
1. Wrong: an entry that adds lots of two days to a holding and takes from it,
   reverted, leaves an exchange difference: 0.50 CHF where nought is due.
   Another day's lots of the entry taken back go before the reversal's own of
   that day (`worth.rs`, 117-123). MODEL §2.3 reads so, G-H5 does not. Round
   31's finding 4, of another shape.

**A rule is judged of books that another broken rule leaves without meaning.**
`needs` lacks what I-E5 and I-C3 presume, and I-E5 tells three faults apart by
the sign of one number.
2. Wrong: an entry that does not balance, or lacks a price, is refused for a
   lot not there too.
3. Wrong: an entry dated back that takes exactly what a later one took is told
   the account "holds 0.00 USD", and no reason.
4. Wrong: `pay --cost` of nought, or in the debt's commodity, is told the
   payable holds 0.00 USD, "above nought".
5. Wrong: one of several debts overpaid: the payable is said to hold what that
   debt would.
6. Wrong, new: an external invoice booked to the bank blames the payment
   option, which is right; changed as told, the refusal stays.

**What is brought along from a template or an old invoice is judged as typed.**
7. Wrong, new: a reason for no VAT brought by a template or `--like` refuses
   the invoice where a rate is charged or VAT is off, for a flag not given.
8. Wrong: with VAT off, abo-web's forms are filled in with the old rate and
   reason, and refused as shown; Correct, after its credit note is issued.

**abo-web works out for itself what abo knows.**
9. Wrong: a form that changes nothing (terms, cost method, closing date) is
   answered with the last change of the log, another person's, and its Undo.
10. Stuck: "Declare it now", then "Book it": refused as shown on other books,
    as the page holds the commit from before its own declaring.
11. Wrong: a bill's form refused once, mended, and sent twice is told it says
    something else now: the document kept for it is gone.
12. Stuck: two buttons abo refuses: a statement taken out in a closed period,
    and an agreement removed that another, or an entry, names.
13. Wrong, new: the books' branch is that of the first remote by name, not of
    the one the branch follows. With a second remote, the right branch is
    refused, or a wrong one taken.

**Advice is one fixed sentence, whatever the case.**
14. Stuck: a payment whose account has since taken another commodity cannot be
    reverted; N12 says to post the opposite, which I-P3 refuses. The other
    commodity posted elsewhere first, the revert is taken; abo does not say so.
15. Wrong: an external invoice's PDF, filed again, is said to be booked by
    nothing, and to be booked by its path; that is refused.

**A name abo keeps for itself is guarded on one side.**
16. Wrong: an account may be moved onto `Income:ExchangeGains` or
    `Expenses:ExchangeLosses`, and not off again: sales are shown as exchange
    gains, and each invoice is refused. `invoice.income` may be set to it too.

**Doubtful:** what was typed is gone after a refusal on 11 smaller forms of
abo-web; an invoice's page says "as given" of a configured rate once the setting
changes; `--like` drops the payment options asked for; `bill --document
--issuer` takes an issuer that does nothing; an offer to set what is set; `pay`
from `Assets:Bank` where that was moved before any entry; `undo 77`, of no
change, offers `undo`; terms of 99,999,999 days are taken; a home that answers
http 200 with nothing counts as read.

**Held:** 2,446 random entries, 555 reversals and 993 debts against sums made
apart, but for finding 1 and one run stopped at a cent of rounding; 498 reports
against hledger; 2,193 random changes out of the order of their dates; 250
random invoices; 520 histories of settings; up to 36 forms sent at once, on
plain books and on a clone, one made each time; pushes refused, dropped and
late, none lost or made twice.

## Round 32's findings, by cause: decided and mended 2026-12-21

The user's decision: abo makes a change once, on the books in the directory it
is run in, or refuses it. It does not make one again on other books, does not
keep one to be made later, and does nothing of git's; keeping changes made at
once apart is abo-web's, which compares the commit a form was shown on with
the books' commit as it comes. A change whose push fails is kept, and said.

- **1 to 7, 18 to 20: taken away with their mechanism.** abo no longer fetches,
  pushes, waits, makes a change again, or judges how a copy is set up; `abo
  give-up`, `abo receive` and the hook are gone, and so are two decisions made
  before, that `abo check` and `abo undo` fetch. abo-web pulls before each page
  and form, and pushes after each change (MODEL.md §8).
- **8 to 10, a refusal's reasons.** A rule on statements needs the one on
  accounts, and the one on payables the one on the configuration; an entry
  dated back is told which later entry it takes from; a move onto an account
  with others under it names the one that is there.
- **11, 12, a move.** Its day is judged as any day, by N1 and N2, whatever it
  moves; an old name is known with its commodity too.
- **13, 14, 17, a setting against a flag.** With VAT off, no rate is the
  default, and a rate, a reason for none, or a sales rate set is refused as
  against `vat.method`; a payment option's account is one that money moves
  through; a rate left blank is not "as given". Each flag was then tried
  against each setting that leaves it without meaning: `--vat-reason` with a
  rate, `--after-today` of a key that is no closing date, a VAT rate in an
  agreement's template with VAT off, a key of another VAT method, and a number
  not in quotes were taken or said wrongly, and are not.
- **15, 16, abo-web's own knowledge.** A form shown again keeps its kind and
  its id; whether anything is open to pay is asked of abo.

Of the rough: `Expenses:Bad debts` is `Expenses:BadDebts`, and a comment refused
is there to be mended. **Open:** "File it, to book later" still drops what else
was typed on the form.

## Swarm round 32, on abo's commands and abo-web (a38e9dd): found 2026-12-21

abo-web at 93b2f46. 15 wrong or stuck, and 5 doubtful; each made again from
fresh books by the tester's script. What became of each is in the section above
this one.
"New" marks what the mends since round 31 brought, told by the builds of
bfb24f6 and f7eb1d7 and by the code. No amount booked by one command was wrong.

**A change made again on other books, from words that mean something else
there.** `Op` does not hold all that its command meant.
1. Wrong: `abo unrecord` holds no day. Two people take out the same statement
   at once, or one waits: the second takes out the one before it too.
2. Wrong: a setting that waits, and that a teammate set alike meanwhile, is
   said to be "made now", and no line of the log is its. `abo undo` then takes
   back the teammate's.
3. Doubtful: `agreement amend` holds a whole version. Amending the reference
   while a teammate amends the price puts the old price in force again, and
   the next invoice has it. Round 31's finding 5, of another thing.
4. Doubtful: an id of a comment is given again (MODEL 2.10), so a waiting
   `uncomment 1` takes out a teammate's later comment.

**What became of a change that waits is known to one process, and lost.**
5. Wrong: abo-web, the line dropped after the push: the change waits. The
   request sent again with the home away is shown as a form with a new token;
   that sent, the thing is booked twice (`given.rs`, `again`).
6. Wrong: a form's change that waits and is then refused as the books changed
   is said to be "shown again as it was filled in", on a page or in a terminal
   that shows no form; what was typed is lost (`making.rs`, `Differs`).
7. Wrong: Ctrl-C to the command that settles a waiting change: made or
   refused, it is said nowhere, as `refs/abo/sent` goes before the word is
   printed.

**A refusal's reasons.**
8. Wrong: `account add` under an account in use with a statement: I-S2 and
   I-S3 are named beside I-A2, and are not so. Likewise `bill.payable` set to
   a bank account asks for "a debt or its payment".
9. Wrong, new: an entry dated back that takes what a later one took: "holds
   50.00 USD ... nothing below nought". Its reason, the lot, is not said. A
   change of the company's currency says the same of 90.00 EUR.
10. Wrong: `account move` onto an account with others under it says that the
    account moved is under it.

**A move, a change of name.**
11. Wrong, new: a move dated in a closed period is taken, and that period's
    reports name the account otherwise. MODEL 5.1 says N2 dates it; `days`
    leaves `renamed` out.
12. Wrong, new: an old name with its commodity, `Assets:Bank:USD`, finds
    nothing in `entries`, `balance`, `register`.

**A setting that is no longer of use, still used.**
13. Wrong: the VAT method set to none, the sales rate stays the default, and
    an invoice given no rate is refused for charging one.
14. Doubtful: a payment option may name a former receivable that a debt is
    on; `abo pay` is then refused for it with no way out named.

**abo-web's own knowledge.**
15. Stuck: the form that books a filed document, refused and shown again, is
    sent in an encoding `/bill` does not read: "Invalid `boundary`".
16. Stuck: the pages to pay or write off a debt written off or credited show
    their button; abo refuses it.
17. Wrong, new: the notice of an invoice with the rate left blank says "as
    given", as it is read from the log, which names every value.

**Signals and git.**
18. Stuck: Ctrl-C reaches the `git push` abo runs, and by it the
    `receive-pack` of a home on the same computer; its lock may stay, and no
    clone changes the books any more. 2 in 452 aimed tries.
19. Doubtful, new: SIGTERM has abo kill its fetch; a lock may stay in the
    clone, and the home is said not to be reached. Only with the moment made
    longer; not in 1,200 tries without.
20. Doubtful: in a clone, a file put in `corporate/` by hand where the home
    adds one: "Commit it", followed, parts the clone from its home for good.

**Rough:** `abo restore` in a clone behind after `abo check` says there is
nothing to write, and writes; it exits 0 where a file holds it up. The home's
HEAD on a missing branch: a garbled sentence. `corporate rm DIR` that waits
takes out a teammate's file added since. A slip in an account's old name is
offered `account add` alone. An asset paid at once: "Wanted" asks for the
money account, which was given. abo-web suggests `Expenses:Bad debts`, a name
abo refuses; loses a comment too long; "File it, to book later" drops what was
typed; asked to stop while its home hangs on a read, it runs on (5 s and more),
and SIGTERM to abo leaves its `git ls-remote`. `abo log` in a shallow clone.

**Held:** 1,861 entries at random against lots, each day's holdings and the
reports; 18 random histories of clones (856 changes) of documents, settings,
agreements and statements, but for finding 2; about 6,000 interruptions, each
change whole or not made; 41 kinds of form with the home away; about 240
refusals, each offer followed.

## Swarm round 31, on abo's commands and abo-web (57e88d4): found 2026-12-21

abo-web at df97f9e. 9 wrong or stuck, three of them doubtful; each made again
from fresh books. The user decided each cause, and all are mended, in
`tests/regressions.rs`, round 31, and abo-web's.

**Undo had no rule of its own.** Decided: it takes back whatever change is last.
1. Wrong: `abo undo` in a clone was read on the books as last fetched. It
   fetches first, as every command does.
2. No fault, by that rule: abo-web's undo form, refused on books that changed
   and sent again, takes back a teammate's change. It now says which.

**A holding was settled in the order booked, not by day (MODEL §2.3).** Decided:
by day, I-E5 on every day; an entry dated back is refused where it would take
what a later one took.
3. Wrong: a spend dated before the purchase was booked, below nought between.
   abo's own offer after a move led there.
4. Wrong: an entry that adds to a holding and takes from it, reverted, left an
   exchange gain: the reversal took another lot than the one put in.

**One field for two values, one name for two fields.**
5. Wrong: a partner's name and address were one field: set by two people at
   once, one of the two was lost, in 6 of 6 trials.
6. Stuck: the form that ends an agreement named its date `on`, as the hidden
   field of the commit: shown again, it had no date, and was refused.

**Sentences not abo's.**
7. Wrong: the Backups page named `git clone` and `git pull`.
8. Wrong: a commodity not declared was refused for I-A2 too. (And, rough, a
   notice was the log's line, not abo's answer: `Store::answer` is both now.)

**A move (N15).** Doubtful, and decided:
9. A payment reverted after its money account moved left the old account off
   nought. A reversal posts where the account went; a debt stays on its own.

**Rough, mended since:** SIGTERM to abo alone while typst writes a named PDF
leaves `.FILE.abo-part~` beside it, and while it fetches, its `git fetch` runs
on. After a refusal in a clone that was behind, "the command was read on the
books as they were before" is not so. `abo restore` says nothing is to be
written again where it brings commits in. An invoice under an agreement alone is
told to give `--to`, which I-T4 then refuses. A form shown again lists its
fields by their raw names. A change left waiting: the page says not to give it
again, beside a form that would.

**Held:** a year's books in three currencies by hand and against hledger; eight
clones and 49 entries, no id or number twice; about 800 interruptions, each
change whole or not made; every kind of form sent with the home away.

## Swarm round 30, on abo's commands and abo-web (2c68926): found 2026-12-20

abo-web at 63aac34. Each finding counted was made again from fresh books, and
run on round 29's build too. 8 wrong, 5 stuck (two of them doubtful), and 5
doubtful besides. Mended since in d69bf10, as the user decided, but 6. Brought by the mends of round
29: 1, 2 and 3, three of the 13. The others are older.

**Said without asking the function that knows it:**
1. Wrong: `abo give-up` says the change "was not in the books when they were
   last read" without looking: they may hold it, and show it (`home::given_up`,
   `run.rs`).
2. Wrong: abo-web, the home away, answers a form that "what was typed is on
   this page still" where the handler shows no form again: comment, revert,
   upload, closing date, new account, commodity, price and download link.
3. Wrong: abo-web says the home cannot be read where HEAD is on another branch
   or a change waits: `Pulled::Apart` is several facts, read as one.
4. Wrong (G-O12): the push offered for an empty home names HEAD, where MODEL §8
   says `B`: from a clone that is behind, a teammate's changes are not in the
   new home, and an invoice number is given again (`mend.rs`, `PushNew`).
5. Stuck (G-W7): Remove is shown for every commodity and price, abo not asked.
6. Stuck, doubtful: a write-off's list holds an account named after another
   commodity than the debt's, which I-A3 refuses (`write_off_accounts`).

**Known, and dropped on the way:**
7. Wrong (§5.7): a bill typed again with a slip in the payable, `Payabl`, is
   offered `abo account add Liabilities:Payabl` alone, and so booked twice: an
   offer refused still is dropped where any other is taken (`offer::offers`).

**The order of settling is not MODEL's (§2.3):**
8. Wrong: holdings only added to, or only taken from, are settled in the order
   typed, not by name: one entry typed in two orders gives a later sale a gain
   of 5.00 or a loss of 10.00 (`worth.rs`, `others`).
9. Wrong: what is new in a holding taken past nought is settled last, where
   MODEL has that holding first. The code's way realises nothing between own
   accounts; which of the two is right is for the user.

**A form read on books gone by:**
10. Stuck: a bill's form, shown again after a refusal, stays on the commit it
    was first shown on: paid from an account declared or moved since, as the
    page said to, it is refused by I-B2 for ever, for a reason not so.

**What git is asked, not named whole:**
11. Wrong: `refs/abo/sent` is deleted without the commit it is to hold: the git
    of an abo killed, running late, deletes the record of a later change that
    waits, which is lost without a word.
12. Stuck: an empty home whose HEAD names another branch than the clone's:
    the push offered is refused by the home, and offered again.
13. Stuck, doubtful: a remote with two push addresses: git refuses the
    `set-url --push` offered.

**Doubtful:** a git that records `refs/abo/sent` late, after abo was killed:
the change given again meanwhile is booked twice (§10 lists a like limit). A
home that hangs during a push: no signal but SIGKILL ends abo, which says
nothing, and other commands there wait with it. abo-web drops a SIGTERM that
comes during a change, and runs on. The Backups page makes a download link
where the books are only looked at. An undeclared commodity is refused with two
reasons that are not so beside the one that is (I-I1, I-A2).

**Held:** figures of reports and pages against hledger, in about 150 random
books and by hand; ids and invoice numbers of clones at once; about 2,880
interruptions in books that are their own home and 2,300 in a clone, and 500 at
random moments, no change half made; 27 kinds of form sent with the home away,
none processed.

## Swarm round 29, on abo's commands and abo-web (bfb24f6): found 2026-12-20

abo-web at d3e3054. Each finding counted was made again from fresh books.
8 wrong, 2 stuck, 4 doubtful. Put to the user one by one; mended as decided, see below.

**What became of a change, or how the books stand, said without knowing it:**
1. Wrong: the home takes a push and the line then drops: abo says "the change
   is not made ... run the command again", and given again it is booked twice;
   an invoice is issued twice. A push that failed is read as refused by the
   words git's error lacks (`home::push`, `hook`), where 5.6 has it wait.
2. Wrong: the same, where the remote has a push address of its own and the
   home cannot be read after (`home::send`, `elsewhere`).
3. Wrong: Ctrl-C as git moves abo's last commit and the branch: abo says
   "Committed" with the branch left behind. One of the two is read as proof of
   both (`files.rs`). Twice in 1,500 random Ctrl-C's; the next change or `abo
   restore` mends it.
4. Wrong (G-O19): Ctrl-C just after a change is made ends abo without a word;
   given again, it is booked twice. 23 in 1,500 (`store.rs`, the signals let
   through before the answer is printed). The tester had it doubtful.
5. Wrong: a form sent while the home is not reached is answered that the books
   do not hold together. The one fact is in `apart` and in `problems`, and
   `make_change` clears the first alone.
6. Doubtful: `abo check` offers to give up a waiting change, "and it is not
   made"; a push delivered late makes it.
7. Doubtful: `abo restore` says there is nothing to write where a git it asked
   failed (`files.rs`).

**A way out offered that does not do, or does not say, what it is:**
8. Wrong: a bill booked already, typed again with a slip in an account, is
   offered with the slip mended and `--again`: that it is booked already is
   not said. `offer::offers` drops what refused the steps on its way. So too
   with a statement (N7) and an account moved (N15).
9. Stuck: a document filed, and not booked as its period is closed: Book it,
   Delete and Upload are offered on the page, and N2 refuses each.
10. Stuck: the PDF of an external invoice reverted is offered as a bill to
    book. abo-web has a `waiting` of its own, beside `views::waiting`.
11. Doubtful: a bill's expense account moved, what is forgiven of it is written
    off against neither name: N15 refuses the old and N4 the new. Income does.

**What a posting is worth:**
12. Wrong: an entry with two postings of opposite sign to one holding, which
    holds less than goes out, is refused by I-E5, for a reason that is not so.
    `Holdings::settle` takes lots out for every posting before it puts any in.
13. Wrong: the same where it holds enough: the entry is taken, and its exchange
    gain is not booked. What was given up is kept by commodity, not by holding,
    where 2.3 says "another holding".
14. Doubtful: an invoice in a commodity priced through another is booked at a
    price rounded to 8 places, and a report uses the whole product: 0.05 in
    50,189.65 apart.

MODEL 5.6 says a flag left blank means none; for an invoice's terms, VAT rate
and tax number the code takes the books' default: text and code differ, not
counted.

**Held:** some 7,900 figures of reports and pages against hledger; about 12,000
faulted runs, no change half made; 197 ids and 51 invoice numbers of five random
runs over a failing line, all distinct; 657 commands offered, none refused.

**Decided and mended, 2026-12-20:**
- 1, 2, 6: a change is made where the log of the books' home holds its id, and
  in no other case (MODEL §5.6). git's exit status and words decide nothing,
  and abo says of a change that it is in the books, that it is not in them as
  last read, or that they cannot be read now. `abo give-up` has abo no longer
  try, and does not say "not made".
- 3, 4: Ctrl-C does nothing from the change's commit until the answer is
  printed, and abo reads both refs after git moved them.
- 5: while the home cannot be read, abo-web's pages hold no form, one that
  comes is not processed, and what was typed is shown again.
- 7: a git that fails when asked to read is outside the model.
- 8: no offer holds `--again`; one refused still is shown with what refuses
  it; a statement is taken out only for a rule the refusal names.
- 9: a document no standing entry names is taken out in a closed period too;
  closing a period names those in it; pages show a button only where abo
  takes the command.
- 10: abo-web asks abo which documents wait, what is overdue, what a write-off
  may go to, which day is closed and whether an entry can be reverted.
- 11: a forgiven bill goes back to the account its expense was moved to.
- 12, 13: what an entry adds to a holding goes in before what it takes out.
- 14: stays, a limit in MODEL §10. A blank invoice field takes the usual
  default, as MODEL now says.

## Swarm round 28, on abo's commands and abo-web (fceaf52): found 2026-12-19

abo-web at c58a382. Each finding counted was made again from fresh books.
12 wrong, 3 stuck, 3 doubtful; mended, see below. What they share: abo knows a
fact at one moment, does not keep it, and works it out again later from
something else.

**What an amount was worth, worked out again from the purchases as they stand
(a commodity with no price):**
1. Wrong: two commodities with no price exchanged, and one with a price for
   the same one: the balance sheet's difference is not nil (G-H5).
2. Wrong: an entry reverted later changes what an expense before it cost, in
   the report of the quarter and not in those of its months.
3. Wrong: an expense moved by `account move`, then the cost method changed:
   the lines of the profit and loss do not sum to its total.
4. Wrong: an expense of unknown worth is booked at 0.00, unsaid (N14): a cost
   of nought stands for "not known", and is read as known (`Books::unpriced`).
5. Stuck: "Wanted:" names a price on a day in a closed period, refused by N2.

**What kind of entry it is, listed by hand, external invoices left out:**
6. Wrong: "Customers owe us" on the Books page leaves out what external
   invoices are owed (`figures::open_debts`); older than this round.
7. Wrong: a partner only an external invoice names is said to be named by
   nothing, and Remove, offered, is refused (`views::partners`).
8. Wrong: an external invoice's PDF is said not to be in the books
   (`Store::has_pdf`).

**What was done, said from something else than what was done:**
9. Wrong: a waiting invoice made under another number is said to be made under
   the first (`making::current`).
10. Wrong, narrow: what a change replaces is said to be "not there now" where
    it is there (`Differs`, made from what is replaced, not from the books).
11. Wrong: any failure to bring HEAD forward is said to be over "a change not
    committed here"; "it is made" beside it reads as the command's, which is
    not made, and committing as told parts the clone from its home
    (`Seen::forward`).
12. Wrong: `unrecord` or `price remove` refused as "the books changed" where
    they did not: parts are compared by their debug text, in which -3 and
    -3.00 differ (`model::change::parts`).
13. Doubtful: what became of a waiting change is not said where HEAD then
    cannot be brought forward over an untracked file.

**Which word was wrong, and in which books, worked out from the text typed:**
14. Wrong: an offer replaces the wrong value in `--dir`, `--to`, `--number`,
    `--label` and `--details` too (`offer::swapped`): with books in `chf` and
    `CHF`, the one offered books in the other company's.
15. Stuck: the commands an offer gives first leave out `--dir`: refused, or,
    run in other books, taken there.

**How a clone stands to its home, judged in parts:**
16. Stuck: the home's HEAD names a branch it does not hold: the mend checks
    it out, and cannot (`home::judge`).
17. Doubtful, as it takes a hand edit: a clone behind its home, with a file
    of abo's edited: `git pull` and `abo restore` are offered, and refused.

18. Doubtful, MODEL does not say: more of a commodity spent than is held, with
    no price, is worth what the last held cost.

**Held:** 9,200 figures of pages and 4,085 commands' reports, all with prices,
against hledger or an independent working; 6,400 faulted runs, no change half
made; 1,100 random steps in clones over a failing line, none lost, made twice
or given another's id; 335 offers taken inside the books.

**Mended, by what made them possible, not one by one** (2026-12-19). A fact is
held where it was settled, and MODEL says so for each:
- 1 to 5 and 18: what a posting is worth is settled as its entry is added, and
  held in the state (§2.3). Gains are counted account by account (the user).
- 6 to 8: what is owed, when and by whom is asked of a debt in one place,
  whatever kind of entry it is (§2.4).
- 9, 10 and 12: what a change did is data, settled as it ends, and values are
  compared as what they are (§5.6).
- 11, 13, 16 and 17: the books are those of one commit, read from git, and the
  files on disk are written out of it and never read back (§8). An edited file
  or a commit by hand holds nothing up, and is kept aside.
- 14 and 15: an offer is the operation refused with a field of it changed, as
  it was tried, and not the words typed with one replaced (§5.7).

Each has a test, in `tests/regressions.rs`. No swarm round has looked at this
yet.

## One question answered in more than one place: found by reading, 2026-12-19

Before round 28, the cause that the rounds' findings share was looked for, and
found to be one: the same question was answered in more than one place, and
the answers parted. Where it was so still, and what was changed:

| Question | Answered in | Now |
|---|---|---|
| What may move the books? | Changes by MODEL §5.6; restore, upgrade, a file taken in and catching up each by code of its own | MODEL §5.8 names the four ways; one function moves HEAD, one sends (G-O20) |
| What becomes of a commit that waits? | A change by its line; a restoration by nothing, so it could wait for ever | Every commit that waits ends once the home is reached (§5.8) |
| Does a change stand on newer books? | `making`, and a second copy of it that its tests ran | `making` alone, tested through the binary, over a line that loses, delays and repeats pushes (G-O6) |
| Where did an account move? | The books; and abo-web, from the words of entries | The books |
| What is wrong, and what mends it? | A sentence, read again for "`abo restore`" | `Problem` and `Mend`, as data; a test runs each mend (G-O18) |
| What gets past a refusal? | abo's offers; and abo-web's own list of hints | abo's offers and `Wanted`, which a page puts in its own words (G-W7) |
| What does a page's figure come to? | Reports by hledger; pages by sums of their own | `figures` in abo, held to hledger's (G-W6) |

Defects that came of it, each with a test now:

- A clone that took in a file of books, its upload's answer lost, could change
  nothing any more (`a_change_is_in_the_log_once_or_refused`; a clone takes in
  no file now).
- Accounts said "Moved to ..." of an account named in an entry described
  "Move X to Y" (`abo-web: a_description_moves_no_account`).
- `abo bill --paid-on` on or before a statement was to say that the payment's
  date is what is wrong; the code that reworded the sentence looked for
  another kind of refusal, and never ran. The rule says it now.
- A clone whose home lost its branch was told the home "cannot be reached",
  and never the push that mends it: the code that says so stood after a fetch
  that had failed by then (`every_mend_mends`).
- `abo restore` was offered beside the mend of a clone parted from its home,
  which comes first, and refused it (`every_mend_mends`).
- abo-web chose between Undo and Redo by the first word of its own notice.
  It counts the log's undos now.

## Swarm round 27, on abo's commands and abo-web (a14d60c): found 2026-12-18

abo-web at 32d48e4. The first round on changes with an id (MODEL.md §5.6)
and offers tried first (§5.7). Each finding was made again from fresh books
before it was counted. The user agreed to a change for each cause, and that
a full disk is too far-fetched to be a case abo supports (2026-12-18): 1
was found with one, and 8 needs one.

**abo infers what became of a change from something near it:**
1. Wrong: "the change is not made … run the command again" is said where
   `refs/abo/sent` could not be deleted, the disk full or read-only
   (`home::drop_sent` ignores it). The next command sends what is recorded
   there, and the one given again as told: booked twice.
2. Wrong: a command given while another change waits, the line failing again,
   is answered with the other's answer alone, "Do not give it again"
   (`making::current`). It is neither made nor kept, and that is not said.
3. Wrong, narrow: with a push address of its own (`git remote set-url
   --push`), git's success there is taken for the home's (`home::push`): said
   made, the home not holding it, and one id given twice.
4. Doubtful: an undo or a corporate document's form sent twice, unchanged, is
   told it "says something else now": `made_before` works the change out
   again, where both read git's HEAD as it is now. Made once, nothing lost.

**What ends a change stopped half way does not know every way one is made:**
5. Wrong: `abo upgrade` killed between its two refs leaves abo's last commit
   moved and HEAD not (`store::follow` records no new commit). Upgrade is then
   refused, and `abo restore`, as offered, takes entries typed by hand out of
   the journal; they are in git's history alone, and it names the command
   that brings them back.
6. Stuck: `abo upgrade` killed as git writes `abo-upgrade-index.lock` cannot
   be run again until that file is deleted by hand.
7. Stuck: a clone killed as git writes the lock of its copy of the home's
   branch says the home "cannot be reached", for ever, the lock not named.
8. Wrong, narrow: `abo upgrade` made, its files not written out for a full
   disk, says so and ends with 1.

**Advice is written apart from the rule that judges it:**
9. Stuck: `abo undo <id>` of a change not the last offers `abo undo` in its
   sentence, refused where the last issued an invoice. Only what is under
   "Try:" is tried.

**abo and hledger read the same text apart:**
10. Wrong: hledger writes a large mantissa in scientific form, and abo reads
   digits alone (`statement::decimal`): no balance sheet once a converted
   sum passes about 10^9. `hand.rs` and the upgrade read it as an i64.
11. Doubtful: `-p 2026-03-01-2026-03-31` leaves out its last day, where the
   same range with `..` has it. The heading says the day it ends.

**MODEL does not say:**
12. Doubtful: `account move` of a group that holds an account in a commodity
   with entries, beside another, is refused by I-A4, with no way out named;
   §5.1 says a group moves with all under it and does not list this.

**Mended**, each first made again by a test of its own:
- 1 to 4: what became of a change is said from its id and the home's log.
  "Not made" is said once nothing is left that may send it; a command given
  while another waits is said to be neither made nor kept; a push taken at
  another address than the home's is looked up at the home; a form sent
  again is compared on the books its change was made on, git's files too.
- 5 to 8: `abo upgrade` records the commit its two refs move to, as every
  change does, so that they are put together, and takes out a lock left on
  its index; what fails once the upgrade is made is a warning. 7 is not
  mended: it takes a git that is killed, which abo need not support (the
  user, 2026-12-18).
- 9: no sentence holds a command, with its words, that changes the books
  (`every_command_abo_suggests_reads` refuses one): it is a candidate, and is
  shown under "Try:" where it is taken.
- 10 and 11: one reader of hledger's amounts, every digit kept; a range typed
  `a-b` holds its last day, and one whose end has no year is refused.
- 12: refused still, by the user's word, saying why, with the moves that do
  it under "Try:".

**Held:** 19 balance sheets and 36 periods worked out apart; 1,332 commands
in three clones over a failing line, no id or number twice; 1,054 offers
taken; some 10,000 faulted runs, no change of an ordinary command half made.

**Rough:** a web form sent while the home is away is told "The books do not
hold together"; a bill in an undeclared commodity is also told that the
payable has accounts under it; `abo undo` in a clone made with `--depth 1`
says the last change opened the books; the web's reversed invoice period
names an id not given yet; a killed `--pdf` leaves its part file beside the
person's until the next run; `refs/abo/last` emptied by a power cut is not
said by `abo check`.

## Swarm round 26, on abo's commands and abo-web (61873a8): found 2026-12-18

abo-web at f2e2952. The first round with gix reading git. The tests of what
is mended are in `tests/regressions.rs`, round 26, and abo-web's.

**abo takes a push refused for the fate of the one before it** (`home::sync`;
round 24's "the home not holding a commit yet", in its last place):
1. Wrong: a change sent and not heard of is sent again by the next command;
   refused, as the home's branch was still held by the first push, or by a
   hook, it was said to be not made. The first then landed, and the command
   given again, as told, was booked twice. The home's last commit is read
   again now, and alone says it; until it does, the change is not settled.

**abo-web keeps a list of its own of what abo has a function for:**
2. Wrong: Issue again and Correct left out the invoice's payment terms,
   unsaid: due in the company's 30 days, not the 10 agreed. The form is
   filled in by `views::fields_of`, as `--like` is; the web's list is gone.
   Found in mending it: `--like` left out VAT charged a customer abroad at
   the company's own rate, who was then charged none, and named an income
   account moved since, which was refused (N15).

**Advice is written apart from the rule that judges it:**
3. Stuck: `abo revert` of a payment a statement shows offered `abo post`
   against the debt's account, which takes none (I-P3); so did `abo record`
   on such an account. What the bill was booked to is corrected instead.
4. Stuck: `abo revert` through an account that holds another commodity since
   offered another account in its place, where a reversal takes none. Found
   by two testers. The opposite as an entry of its own is offered.
5. Stuck: the home's branch renamed and the old one pruned in the clone, the
   branch HEAD is on already was offered to check out.

**Not mended, the foundations being reconsidered first** (the user,
2026-12-18); reported by the tester of interruptions, whose some 15,000
faulted runs left no change half made in the books:
6. Wrong: `abo receive --install` writes its hook in place. Stopped or out of
   disk as it rewrites one, it leaves it empty: the repository is still
   marked a home, takes a forced push, and an id is given twice.
7. Wrong, narrow: `abo undo` and `abo corporate` read the books again after
   the commit to word their answer, and where that read fails say its error
   alone. The undo given again puts the entry back.

**Doubtful, not mended:** what became of a change not heard of is said once,
to whichever terminal asks first, and not to the one that made it. abo
killed just after HEAD moved leaves the change made, and the next abo does
not say so.

**Rough, not mended:** no notice and no Undo on abo-web after a change of
partners, agreements, comments, corporate documents or accounts moved, though
the Log has it; `/invoice/N/correct` of a cancelled invoice promises a credit
note, then refuses it; a file not abo's and not committed in `bills/` or
`invoices/` is not said by `abo check`; `invoice.receivable` takes an account
in one commodity, where `bill.payable` does not; `vat.method none` is refused
without naming what to write; an agreement terminated shows a later version
as in force.

## Swarm round 25, on abo's commands and abo-web (f9a3e2f): found 2026-12-18

abo-web at 4dbb3c5. Held: 40 random histories of 2505 steps, the reports
checked after each change; 141 changes from four clones over a line that
failed at random, none lost or made twice; 40 kills of abo-web within a form;
374 commands abo offered, on books with every default moved; some 16,000
interruptions, none of which left a change half made but by 4. The tests of
what is mended are in `tests/regressions.rs`, round 25.

**abo values what an entry holds by the day of each posting, where exchanges
take an entry reverted and its reversal as though neither were:**
1. Wrong: a plain entry in another commodity, reverted once its price had
   changed, leaves the difference: the balance sheet does not come out nil.
   No random plan drew a plain entry in another commodity; the property for
   it now makes one (`a_reversal_is_worth_what_it_takes_back`).

**abo makes a command that goes by what the books hold on books whoever gave
it has not seen** (round 24's finding 1, in a terminal):
2. Wrong: an undo not made, as the home moved on, was told to be given
   again, and took a teammate's bill back; `abo unrecord` likewise. What is
   now the last change is named.
3. Wrong: `abo write-off` with no amount, `abo unrecord` and `abo corporate
   rm` in a clone behind its home took in a teammate's change unsaid. Not
   made now, on books brought forward by the same command.

**abo takes git failing for git's answer:**
4. Wrong: one `git cat-file` that failed as HEAD was brought forward was read
   as "the last commit does not hold this file", and the file was taken out:
   a journal, or the person's hand journal at `abo upgrade`, which nothing
   then put back. Any failure now stops there, for the next abo to end.
   `abo upgrade`, made, also said git's error alone where git failed after.

**On their own:**
5. Wrong: stopped once the home took its change, abo said "it is taken back"
   in the clone. It says to ask `abo check`.
6. Wrong: one change made in two clones under one name in one second is one
   commit, and both said theirs was booked. Found by reading what the push
   says; not seen again in six tries.
7. Wrong: a file of books taken in by abo-web moved the branch without
   asking the home, and on a branch that is not the books'. It goes as every
   change does (`Store::update`).
8. Stuck: a price offered for a commodity not declared, which takes none.
9. Doubtful: a form sent again after its change was undone said "Booked".
   It goes to the Log.
10. Doubtful: a paid invoice reverted offered `abo credit`, refused while the
   payment stands.

**Found by a saved random case, the same day:** a partner's blank name,
refused before the model was asked, hid the model's other reasons. The model
refuses it.

**Doubtful, not mended:** abo alone killed, its git moving HEAD later than
the next abo waits (MODEL §10, Limits). **Stuck, not mended, a known limit:**
a ref or the index left empty by the machine stopping is git's to mend, and
abo says git's error alone.

**Rough, not mended:** a balance sheet at 9999-12-31, and a text
of 120,000 characters, give another program's error; `abo reconcile` names no
other commodity the account holds; an agreement's days of payment take any
text until an invoice is made; forms on a branch only looked at are answered
with the wrong reason; `/backups` offers a download link there.

## Swarm round 24, on abo's commands and abo-web (d660299): found 2026-12-16

abo-web at a3139d9. Held: a year of books checked by hand, 659 random changes
in seven histories, 36 changes from four clones at once, 47 commands of the
web's log replayed in a terminal, and some 4700 interruptions, none of which
left a change half made. Nine findings, each reproduced by its tester and
again from fresh books; 3 and 4 were brought by round 23's mends. All nine
are mended, with what let each kind of them in:
- 1, 2: nothing held for every form, as each handler was written alone. One
  layer (`src/web/stale.rs`) now stamps and compares every form, and a test
  goes through every page and every address a form is sent to (G-W5, G-W3).
- 3, 4: three places each read the home's last commit their own way. One
  function (`home::fate`) says made, not made or open, and an open change is
  sent again as the same commit (§8, step 4).
- 5 to 7: the product of an amount and a price was written in several places,
  each with its own rounding or none. One function (`model::times`) has it.
- 7, 8: no test ran the commands abo offers. Each offered is now tried on the
  books before it is shown, and one they refuse is not shown; the regression
  tests run every one they meet, and two model tests try them on books drawn
  at random and on books with every default moved (G-O16).
- 9: an error was thrown away. Every place that does so now says why that is
  safe, and a test fails where one does not (`no_error_is_ignored_unsaid`).
- Shortcuts known in the code were not known to anyone using abo: those that
  can be met are now listed in MODEL §10, Limits.

**abo-web makes a form's change on the books as they stand when it is sent,
and does not compare them with those its page showed:**
1. Wrong: a form open while the books change, by a teammate, a terminal or
   another tab, puts back every field it shows (an IBAN, an address, an
   agreement's price); "Take out the statement of 2026-11-30" takes out
   October's; "Write off 100.00" writes off 400.00; a corporate directory
   shown empty is removed with the document put in it since.
2. Wrong: a form sent again after the server was started again is made twice:
   the tokens of forms made are kept in memory alone (`once`).

**abo takes the home not holding a commit yet for the home not taking it**
(`home::send`, `sync`, `compared`):
3. Wrong: the line drops, abo says "not made", the home finishes the push a
   moment later, and the command given again is booked twice.
4. Wrong: after a push whose answer was not heard, `abo check` is silent on
   the change where the home has moved on without it, and where it was pulled
   by git first; the next change drops the record unsaid.

**abo multiplies an amount by a price and does not round it** (I-K1):
5. Wrong: a bill in another commodity whose cost would take more than 8
   places is booked at no cost, unsaid (`at_price`): a price added later
   changes the reports, and its payment books an exchange loss that is none.
6. Stuck: `abo account move` is refused for such a cost, which abo made.
7. Stuck: `abo post` offers a posting for what is left over of such a cost,
   and refuses it; `@@` with the total is the way out.

**On their own:**
8. Stuck: with the payable moved and `bill.payable` unset, the setting
   offered names the account moved away (`payable_free` does not ask).
9. Wrong: `abo receive --install` that cannot write its hook, or finds
   another's there, says nothing, exits 0 and marks the repository a home,
   which then takes a forced push, and an id is given twice.

**Doubtful:** a home's branch renamed, and the `git checkout` offered fails,
as the clone has no such branch; a report from year 1 is not answered (by
day over 2025 years), and the tester saw the web server wait on it; `abo
upgrade` failing once HEAD has moved says only git's error, though the
upgrade is made (the tester's, not reproduced again). All three are mended.

**Rough**, the ones nearest to more: a scan of no bytes is dropped by the bill
form without a word; `/backups` shows its forms where the books are only
looked at; "abo makes no change until then" is said of a clone merely behind
its home; an index abo cannot rename into place leaves its own lock; stdout on
a full disk panics after the change; a request whose Host and Origin agree on
another name is taken. The first three are mended, the last three are not.

## Swarm round 23, on abo's commands and abo-web (10bd034): found 2026-12-16

The first round on the narrowed scope, abo-web at fae6957. Held: a year of
books checked by hand, 13 random years against hledger, parallel work in
clones (275 commits, 39 invoices, no number twice), replay of the log, the
upgrade of old books, a bare home's too, the import and compare-books, and
the one check of a hand edit. Eighteen findings, each reproduced twice; none
brought by round 22's mends.

**abo-web reads the books before they are brought forward to the home's last
commit, and makes the change after** (1 to 3: serving a clone that is behind):
1. Wrong: an invoice or a credit note issued there is written over a
   teammate's invoice PDF, and pushed; `abo restore` cannot mend it.
2. Stuck: where a teammate issued the books' first invoice, the page's own
   is refused each time, over the template it wrote itself.
3. Wrong: a bill paid when it came is committed as paying a teammate's bill.

**What an interruption leaves is not all taken back:**
4. Wrong: `refs/abo/last` is moved before HEAD and not moved back where HEAD
   is not: a change said to have failed is listed, every change is refused,
   and `abo restore` books it (three testers).
5. Stuck: Ctrl-C in `abo init` leaves books that no command opens or mends.
6. Stuck: an undo killed leaves git in a revert; of the two mends named,
   `git revert --continue` is refused and `git revert --abort` works.
7. Wrong: Ctrl-C in the first invoice or credit note leaves the template,
   and each later one is refused until it is moved or committed by hand.

**A clone and its home:**
8. Wrong: the home takes the push and the line drops before its answer: abo
   says the change is not made, and to run it again, which books it twice.
9. Stuck: `abo check` compares with the home as last fetched, and offers a
   `git push` that is refused, again and again.

**A command of the log is offered to be made again on other books than it was
made on** (after the set-aside mend):
10. Wrong: `abo undo` takes back a teammate's change.
11. Wrong: `abo pay ... -- 2` pays another bill, the home's 2.
12. Stuck: `abo bill --scan` names a file the mend has taken out.

**Single ones:**
13. Wrong: a page sent, gone back to, changed and sent again: the second is
    dropped, and the page says the first is booked (over HTTP; not tried in
    a browser).
14. Wrong: several account moves confirmed together, one refused: "Not done",
    and those before it are made.
15. Wrong: a partner's name of one space is replaced by the address's first
    line, on the page and by `abo partner add`.
16. Stuck: Backups offers `git merge refs/abo/imported`, which abo refuses.
17. Wrong: reverting a reversal skips N8 and N10: a supplier's bill number
    stands twice; an invoice changes the agreement's version it is under.
18. Stuck: `abo check` notes an exchange gain of a fraction of a cent that
    there is not, and offers an `abo pay` that N4 refuses.

**Doubtful, not counted:** `company.closed_through` typed in the future, then
any other change, and nothing can be booked until that day (three testers; by
N1, N2 and N6 as written); a stale `.git/abo-index.lock` refuses every change
until taken out by hand; a credit above what is open in another commodity is
refused with a false reason and a step that is refused.

**Decided by the user (2026-12-16).** abo-web writes to the books' own branch
alone, and may serve another to look at; it pulls before each read and pushes
after each write. Every command of abo is atomic, not `abo init` alone. No
command abo offers holds a constant that another book makes wrong. A closing
date after today is refused unless a flag overrides it.

**Mended**, the tests named where one is of the finding alone:
- 1 to 3: a page pulls the books first, and a change made on books that
  moved since they were read is not made (`pages_read_the_home_and_forms_write_to_it`);
  abo's own template is committed with the first invoice, and written
  nowhere before.
- 4 to 7, 12 in part: each change has one instant (MODEL.md §5), undo without
  `git revert` (`killed_whole`: killed at each git command).
- 8: the push comes before HEAD moves, and a push whose answer was not heard
  is settled at the next fetch (`a_change_the_home_took_unheard_is_not_made_twice`).
- 9: `abo check` fetches first, changes nothing, and fails where the books and
  their home are not at one commit (decided by the user).
- 10 to 12: what is to be made again is said by what it did, not as a command
  (`changes_to_make_again_are_said_by_what_they_did`).
- 13: a form sent again with other fields is refused.
- 14: `abo account move` takes several pairs, one change.
- 15: a blank name is refused. 16: no merge is offered.
- 17: a bill made to stand again is held to N8, an invoice to N10; where two
  versions took effect by the invoice's day, abo does not know which it was
  booked under, and refuses.
- 18: a difference is said where it is a unit shown or more, and of payments
  alone.
- The doubtful ones: N1 for `closed_through`; abo takes out its own stale
  index; the credit is refused for being more than is open.

**The sweep of the commands abo offers.** Each constant in one, and what
stands there now:

| Offered | Constant | Now |
|---|---|---|
| a bill for a filed document | `Expenses:General`, and `Liabilities:Payable` where none is set | blanks; the books' payable where set |
| an entry beside a statement | `Expenses:General`, `Expenses:Other` | blanks |
| an option moved under an account | `:Current` | a blank |
| a payment option added | `main`, `cash`, `Office, weekdays` | blanks |
| a commodity declared | 2 places | a blank |
| an account in a commodity; `unrecord` | `USD` where none was read; none | a blank |
| commits sent or rebased | `git push`, `git pull --rebase`, which depend on git's settings | the home's remote and branch named |
| commits set aside | `git branch aside-…`, refused a second time | `git branch -f`, the name that of the commit |
| changes to make again | the ids, numbers and paths of the log's commands | what each did |
| pages: a bill's and an entry's examples | `Liabilities:Payable`, `Assets:Bank` | the books' payable, and the account they pay from |
| pages: an entry between two periods | `Liabilities:Accrued` | an account to be declared |
| a file's clone | the remote `origin`, which git's settings may name otherwise | the name given to git |

Left as they are: the examples in `--help`, which know no books; the branch
`master`, named once, where `abo init` makes it, and read from git
everywhere else; and `Expenses:ExchangeLosses` and `Income:ExchangeGains`,
which the model fixes (N16).

## Swarm round 22, on the two setups (c172b38): found 2026-12-13

The first round held to the two setups. A year of books that are their own
home, a team on a bare home, the inbox, the upgrade and the server held, the
figures checked by hand. Eight findings, each reproduced twice, all in the
mends abo names and what it says:

1. A clone of an ordinary bare backup: abo made the backup a home at its
   first change (the hook installed at each fetch from a bare repo on the
   same computer), where it is to refuse the clone with the mend.
2. A clone of a clone told to make its own bare home, a second home.
3. A clone told `git config abo.home self` while it still follows the home:
   it pushes there, the books forked.
4. The set-aside mend restores one person's hand journal whole over the
   home's, a teammate's entries lost unsaid.
5. `abo check` in a clone of a download link says "No problems" while every
   change is refused.
6. An indented line above the first entry of the hand journal hides every
   entry below it.
7. A bare home cannot be upgraded by the mend the upgrade names (stuck).
8. `abo restore` over a hand commit does not say what the commit held, as a
   change does.

## Swarm round 21, on the foundation (36eb30a): found 2026-12-13

Old books upgraded with every report equal, then half a year of work checked
by hand; replay byte for byte; about 400 random kills never left books
broken. Twenty-three findings, each reproduced twice: most in setups of
several copies (a second branch of the home, a clone used as a home, a
detached HEAD or a branch without upstream in a clone, a home with a working
tree taking pushes), the rest at the edges of one copy (a kill between the
commit and refs/abo/last, abo.toml and abo.log removed by hand, an unborn
HEAD), the inbox (date order against file order, an include of abo's
journals, a posting's date) and the upgrade (books copied with `cp -a`, a
typed entry breaking a rule, an upgrade in a clone not pushed).

**Decided by the user (2026-12-13): two setups, then release.** abo works
in two setups and refuses every other with the mend named: books that are
their own home, and clones of a bare home on one branch. The release
follows one round on those two setups that finds nothing wrong or stuck.

**As built.** Books are their own home where git's configuration sets
`abo.home=self` (by `abo init`, `abo upgrade`, a downloaded file, or `git
config abo.home self`, the mend named), changed on the branch recorded as
`abo.branch`, taking no push: abo's hook refuses each, and
`receive.denyCurrentBranch` is `refuse`. A clone is changed where its
branch follows the branch a bare home holds, the home holding
`refs/abo/home`; the home refuses any other branch. Every
other setup is refused, first in `abo check`, with its mend. abo's last
commit moves before HEAD; a commit's refs move and its push is made with
Ctrl-C ignored; a change that writes over a commit not abo's says what it
held; the set-aside mend writes the hand journal back. Gone: a working tree
taking pushes (`updateInstead`, the `post-receive` hook), and an upstream
lost making a copy its own home.

## Swarm round 20, on the foundation (17692da): found 2026-12-13

A year of every operation replayed byte for byte (no cache, another day, a
clone, the log and documents alone), its figures checked by hand; abo-web
held but for one finding. Eighteen findings, each reproduced twice, in three
places:

1. Copies (clones, merges with `-X theirs` or `-s ours`, rebases,
   cherry-picks, squashes, resets in a clone, an orphan history, an old abo
   on a copy not upgraded): an issued invoice is taken out, said or not, and
   its number given again; or the books cannot be read and no mend is named.
   No copy sees what another did.
2. The inbox reads what a typed entry means: one payment said to book two
   entries; a payment at a cost offered a command that books a gain the
   entry does not hold; one debt tried, another that would be accepted
   missed.
3. The upgrade: an upgrade over a reverted one gives a number again; notes
   in an agreement's file, and notes and typed entries inside abo's or a
   closed year's entries, lost by following its advice; Ctrl-C after its
   commit loses the typed entries; a shallow clone loses every writer.

Also: abo-web's restore does not say what it took out.

**Decided by the user (2026-12-13): the books have one home.** abo makes a
change only on the home's last commit, and the home takes only a push whose
log extends its own. History then only moves forward; no merge is read.

**To mend**, by mechanism:
- One home: a change is made on the home's last commit and reaches the home
  before it is said made; the home refuses every other push (1).
- An offered command is one whose entry, booked, is the typed entry; an
  entry booked already is one of abo's equal to it, one to one (2).
- The upgrade writes the person's text before its commit, refuses where any
  commit holds a log, carries every note and typed entry, and in a shallow
  clone says so (3).
- A restore from the web says what it took out.

**Mended (1), as built.** A copy's home is the upstream of its branch, or
itself where it has none. A change fetches the home, brings HEAD forward,
and pushes its commit before saying it made, taking it back where the home
refuses it; a copy apart from its home is told to push, or to set its
commits aside and take the home's, with each line they hold said as its
command. The home's hooks (`abo receive`) take only fast-forwards adding no
merge, whose log extends the home's and whose commits that change abo's
files are abo's. The walk is along first parents; the merge rule, and
`refs/abo/last` in copies with a home, are gone. Where no commit of abo's
holds a log (an orphan history, books committed from their log alone),
`abo restore` takes HEAD's as the books. The round's repros of copies end
with no number given twice, or refused with the mend named (MODEL.md §8).

## Swarm round 19, on the foundation (c0b47d9): found 2026-12-13

The first round on books that are the replay of `abo.log`. A year of every
operation replayed exactly (no cache, another day, a fresh clone, the log
and documents alone), and real books upgraded with every report equal.
Fifteen findings, each reproduced twice, all of the new foundation:

1. In a copy without refs/abo/last (a clone), a committed hand edit of
   abo.log: an edit of the last line is the books (a receivable of 1 000
   against an invoice of 100); an edit above it makes restore cut every
   later line and issue an invoice number again; a cut-short last line
   replays into a broken invoice, every change refused; two copies merged
   take out each other's line forever. A missing abo.toml or abo.log stops
   every command, restore too.
2. After a reset to before `abo upgrade`, restore commits books without
   opening.json and cannot put it back.
3. The old abo, run on upgraded books, issues an invoice the new abo issues
   again.
4. `abo undo` right after a restore undoes the restore, a filed scan with it.
5. The inbox offers commands that are refused: two alike entries, an entry
   on the payable or receivable (`abo pay`, `abo book-invoice` named
   nowhere), an undeclared account.
6. `abo upgrade` drops notes above a typed entry, and in main.journal,
   abo.toml and partners.toml.
7. abo-web reads the books while a terminal change runs: the change fails
   on git's index.lock, the page says the books were changed outside abo.

**To mend**, by mechanism (the user's decision for 1: the commits guard
the log):
- The last commit that changed abo.log is abo's: its message holds the
  log's last line. Else the log is a hand change in every copy, and restore
  takes abo.log, and the opening and documents, from the last commit of
  abo's that changed it; it never cuts committed lines (1, 2, 4).
- Upgraded books are refused by the old reader (3).
- An offered command is the operation tried on the books (5).
- Every note is carried, wherever it stood (6).
- A read takes no lock of git's (7).

## Swarm round 18, on d7f9d4b: found 2026-12-13

Nine findings, eight wrong and one stuck, each reproduced twice; eight
brought by round 17's mends and the writer in the journal. A year of
everyday use, the import, abo-web, gateway writers and G-N3, and hand
edits of each line kind inside abo's entries held.

**Findings.**
1. A protected difference not committed: check named "changed by hand in
   <hash>", the hash of the trial copy's commit, in no object of the repo
   (four testers).
2. A blank line or a column-0 line inside abo's entry, below its date
   line: restore put back the part to the cut, refused, the books left
   unreadable.
3. An entry typed by hand pasted inside a bill, above its postings: restore
   wrote the bill back and left its old postings under the typed entry,
   the payable booked twice.
4. A second `; by:` or `; at:` under a comment's: called form, tidy
   dropping it.
5. `;by:` and `;at:` without the space: a hand change, or unreadable;
   `;id:` beside them form.
6. Books from before the writer: a commit of abo's reworded to another
   comment's subject, believed over the tag its change adds; tidy signed
   comment 4 with comment 5's writer, and 5 with none.
7. Books from before the writer, in a shallow clone: tidy said it wrote who
   wrote comments 1–4, and wrote `by:` alone for each, lost for good after.
8. HEAD reset back over abo's own change: `abo undo` called abo's commit
   one abo did not make, naming no `abo restore`.
9. `git reset --mixed` over `abo file`: check said "To mend them, first:"
   and nothing, restore failed on git's untracked files. Stuck.

**To mend as MODEL says**, by mechanism:
- What check says is said of the books, never of a trial copy: a hash
  the copy made is not said (1).
- Restore takes an entry's whole span, from its date line to the next
  block of abo's, across blank lines and lines at column 0, and leaves
  none of its lines behind (2, 3).
- The writer lines are tags as every other: their spacing form, a second
  one a hand change (4, 5).
- The upgrade reads a comment's id from the tag its change adds, never
  the subject; where history cannot say, it says so and writes nothing
  (6, 7).
- Where HEAD is behind abo's last commit, every command says so with
  `abo restore`, and restore moves HEAD forward whatever files git does
  not track (8, 9).

## Swarm round 17, on ff26462: found 2026-12-13

Six findings, five wrong and one stuck, each reproduced twice; five
brought by round 16's changes and Redesign A. Hand edits inside abo's
entries were each a protected difference, put back whole, with the hand
commit named; form went to tidy; a person's own lines and entries held;
import, abo-web and the reports held.

**Findings.**
1. abo's `Comment N on …` commit reworded, amended, squashed or cut off
   by a shallow clone: the comment signed by an earlier writer of id N,
   or by none ("not committed"), check silent.
2. A note on a line of its own above an entry restore puts back, a blank
   line between: moved under that entry, so the next entry's.
3. An entry typed into the closed period beside one after it: check said
   "`abo tidy`, after `abo restore`, takes it in as entry N"; restore
   takes it out, and the other entry's number was wrong too (three
   testers).
4. HEAD reset back over abo's own change, an untracked file lying in the
   books: abo's change said one it did not make, restore refusing.
5. A typed entry posting to an undeclared account: every command refused
   "until `abo tidy` has written them so", and tidy refuses (I-A1). Stuck.
6. A note at column 0 under an entry's date line: restore committed the
   cut-off date line as an entry, `refs/abo/last` moved onto books that
   do not balance.

**To mend as MODEL says**, by mechanism:
- A comment's writer is read from `refs/abo/last`'s history, which only
  abo moves; where it cannot be read there (a shallow clone) it is said
  so (1).
- Restore writes an entry back in the place its block holds, moving no
  line of a person's across an entry (2); it commits nothing its own
  reading finds broken in what abo alone writes, putting back the whole
  span from an entry's date line to the next of abo's (6).
- An offer is tried for what its line says of it, not only that it runs;
  every text abo prints passes the gate, refusals' fixed mends too (3, 5).
- A file git does not track is no change of the person's in telling
  abo's own change left by a reset (4).

**Mended** so: a comment's writer read from the history of
`refs/abo/last`, its id from the subject or, the commit reworded, from
the `; comment:` tag its change adds; in a shallow clone that does not
hold it, said so (`Store::written`, `Store::shallow`) (1). Restore writes
an entry back where its block stood, a mark left in its place, where its
date and id place it there, else by order (`placed`); a block cut by a
line at column 0 is taken from its date line (`takings`); and restore
refuses what its reading of the books it would leave finds broken that
the books before did not (`breaks`) (2, 6). The gate takes what a line of a
place in the books says after an offer that runs after another from
`abo check` on the copy where that other ran, once a copy, and strikes the offer where no such
line is there (`checked`, `unplaced`, `of_a_file`); the refusal's fixed mend names
`abo tidy` in a clause of its own, so tried (3, 5). `forwards` reads git
status without files git does not track (4). `abo check` says what holds
undo up once. Left: a writer read from `refs/abo/last` holds only until
abo's next commit, made on HEAD, takes a squashed or amended history in.

**Writer in the journal** (decided 2026-12-13): `abo comment` writes the
comment's writer under its tag, `; by: <name> <<email>>`, `; user:` where
the gateway gives one, and `; at:` the commit's author date as git's `%ai`
writes it; abo reads them from there alone, and no history (MODEL §2.10).
A hand change to them is a protected difference; undo, redo, tidy and
restore keep them, uncomment takes them out. A writer holding a comma,
`<` or `>` is refused. Comments written before lack `; by:`, not as abo
writes them; `abo tidy` writes it once, from `refs/abo/last`'s history.
`Store::shallow` is gone, and so is the case left above: the round 17
repros print Carol, and still do after another's `abo comment`.

## Swarm round 16, on 8876068: found 2026-12-12

Ten findings, nine wrong and one stuck, each reproduced twice; four
brought by round 15's changes, all in its gate for offers within a line.
Closed-period prices, moved comments' comma notes, line-ending copies,
the author walk, import and the reports held.

**Findings.**
1. A comment tag abo's last commit does not hold on that entry (added by
   hand, split off, copied, its id garbled): restore took it out and its
   text lines with it; split off, a line abo itself committed.
2. abo-web called a payment with `--cost` that books an exchange loss
   "Written off in full"; abo says settled.
3. `abo config set company.currency` while a period is closed: the closed
   year's reports changed, said nowhere. Decided: refused.
4. That change refused under N14: the refusal offered `abo price add`
   dated in the closed period, which N2 refuses.
5. An entry typed by hand into the closed period: the line offered tidy
   "after `abo restore` and once mended"; restore takes it out.
6. A price of USD and a price of CHF in USD both declared: the asset at
   one, its not-realised difference at the other; Difference -110.00.
7. A typed entry beside a broken rule or a note holding abo's tag: the
   line offered `abo tidy` unconditioned, tidy refused (two testers).
8. `; id: : 3`, not committed: the unreadable-books message named
   `abo restore`, which refused.
9. HEAD reset back over abo's own change (`--soft`, `--mixed`): check
   offered `abo restore` to move it forward, which refused. Stuck.
10. A tag line moved above `; id:` with a comma note: restore wrote the
    tag again and left the moved line, hledger reading it twice.

**To mend as MODEL says**, by mechanism:
- Every command any advice names, in check's lines and in refusals, at a
  line's head or within it, is tried on a copy before it is named, by one
  gate over the text said, not by constants or reasons; one that would
  not run is named only with what it runs after, where that was tried
  (4, 5, 7, 8, 9).
- Restore taking out a comment tag keeps the lines under it: those abo's
  last commit holds as a comment's text go back into it, the rest stay as
  notes (1).
- A tag line moved above `; id:` is read with the comma rule: the tag
  moved, what follows a note (10).
- `company.currency` is refused while any period is closed (3).
- A thing held is valued at one price for its line and its difference
  (6); a payment is a write-off by abo's one test, the exchange accounts
  aside, in abo and abo-web alike (2).

**Mended** so: every `abo` command any advice names, in check's lines
and in refusals, tried on a copy before it is named, else named with what
it runs after or not at all (`src/cli/offers.rs`); restore moving HEAD
forward over abo's own change staged; `company.currency` refused while a
period is closed (f8db9e9); a thing held valued at one price for its line
and its difference; `Books::writes_off`, one test of a write-off (5fa7e6c).
Not mended, by the user's decision of 2026-12-13 (Redesign A): 1 and 10,
moot once every line inside an entry abo wrote is abo's. Rough, left:
check over a protected difference takes about 1 s more, the offers tried.

**Redesign A** (decided 2026-12-13): inside an entry abo wrote, only abo
writes. Every line of its block from its date line is abo's: a comment's
text edited, a note added, `; comment: 1, x`, a comment moved, each is a
protected difference, said with the hand commit's hash; `abo restore`
puts the entry back whole and says `git show <hash>` for what it took
out. A person's own lines stay theirs: entries typed by hand, notes on
lines of their own, declarations. A comment's writer is the author of
the `Comment <id> on …` commit of abo's that gave its id; the walk
through hand commits is gone, and so is restore's weaving of a person's
text into abo's entries.

## Swarm round 15, on 07a0eea: found 2026-12-12

Three findings wrong, none stuck, each reproduced twice; two brought by
round 14's changes. Line endings, comma notes on every tag, the author
walk (about 1490 fuzzed cases), reports against hledger, import, abo-web
and closed years held. Rough, newly seen: check and tidy take time
growing as the square of the entries typed by hand and not yet tidied (8 s
at 1000, 183 s at 5000).

**Findings.**
1. An uncommitted hand edit, or a copy whose git converts line endings:
   a check line offered `abo restore`, which refused (round 14's offer
   mend reached tidy only).
2. A comment moved by hand, its tag typed `; comment: 4, moved here`:
   restore put the comment back and dropped what followed the comma (two
   testers).
3. A price dated on or before `closed_through` typed by hand: tidy took it
   in, the closed year's balance sheet changed; `abo price add` refuses it
   (N2).

**To mend as MODEL says**, by mechanism:
- Every offer within a check line is tried as at the head of one: made
  only if it would run (1).
- Restore taking a moved comment out of another entry keeps what follows
  its tag's comma as a note there, as every comma note (2).
- A price dated in a closed period is abo's: one typed by hand there is a
  protected difference, restore takes it out (3).

**Mended** so: one gate over every offer within a check line, as abo
opens the books: `abo restore` offered nowhere a change not committed
stands, its line ending at "what abo writes, abo alone changes"; `abo
tidy` taking in an entry typed by hand, or writing `; next id:`, said
"once committed", "after `abo restore`" or "once mended", as each applies;
a moved comment's tag, taken out of the entry it was moved to, leaves what
followed its comma as a note under that entry's date line; a price dated
on or before `closed_through` that abo's last commit does not hold is a
protected difference, restore taking it out, its notes with it, MODEL P2
and P3 saying so. Rough, left: an offer is still judged by abo's own
reasoning of the command, not run on a copy as one at the head of a line
is; a `; next id:` or typed entry beside a difference restore renumbers
names the entry it would be before restore.

## Swarm round 14, on c6d947d: found 2026-12-12

Nine findings, eight wrong and one stuck, each reproduced twice; five
brought by round 13's changes. Moved comments, a part's share per
interval, import, abo-web and closed years held. The scripted tester ran
about 2100 hand edits in 993 cases.

**Findings.**
1. A clone where git writes CRLF (`core.autocrlf`, or `.gitattributes`
   `eol=crlf`), once git's cache is refreshed: the index's CRs no
   protected difference, restore finding nothing, `abo tidy` saying
   "Nothing to tidy." while rewriting files on disk, uncommitted.
2. The same clone just after cloning: the advised `git restore` writes the
   CRs again, "commit it yourself" commits nothing. Stuck.
3. A bill's `; partner: bobs, notes here`: abo read partner
   `bobs, notes here` (I-T2, `abo bills`), hledger `bobs`.
4. `; comment: 4, seen` committed: the books said unreadable, so the
   author walk passed over that commit and named a later writer.
5. `; comment: 1, moved by M`: unreadable, and restore dropped the text
   after the comma.
6. `; bill: urgent, who: M`, which hledger reads as two tags: called form,
   `abo tidy` deleted both.
7. A comment taken out by `abo uncomment` and given again, same text on
   the same entry: signed by the earlier writer, not who wrote it again
   (G-N2).
8. A reversal's postings edited by hand to another balanced amount: check
   offered `abo tidy` mid-line, which refused.
9. A reversal's cost share edited by hand: the balance sheet's
   Difference 0.01, income at hledger's figure, the debt at abo's cost.

**To mend as MODEL says**, by mechanism:
- abo compares the bytes on disk with HEAD's itself, never through git's
  cache or its line-ending conversion; a copy whose git converts line
  endings is said so, the setting and the checkout that mend it named
  (1, 2).
- A tag's value ends at the first comma, every tag, as hledger reads it;
  what follows is the person's, never dropped: tidy writes it on a note
  line of its own (3–5). A value on abo's own tag (`bill: urgent`) is not
  form: a protected difference (6).
- A commit of abo's that took a comment out ends the author walk: the
  comment given again is new (7).
- An offer stands in check's advice only if it runs (8). Where hledger
  reads an entry otherwise, a report takes hledger's figures throughout,
  the debt's cost included (9).

**Mended** so: abo hashes the bytes on disk against HEAD's and abo's last
commit's itself, a copy whose git converts line endings said so with the
setting and the checkout that mend it, tidy and restore refusing there; a
tag's value ends at its first comma on every tag, what follows a note kept;
a value on `bill:` a protected difference; a commit of abo's that took a
comment out ends the author walk (0c46078); an asset or liability's cost
compared with hledger's, the debt at hledger's where they differ (7549c87).
Rough, left: a clean copy with `autocrlf` set fails check on that setting
alone; the advice for a committed edit to a derived posting still names
`git restore`; the P&L's realised differences take abo's share of the cost.

## Swarm round 13, on c5960f5: found 2026-12-12

Eight findings, six wrong and two stuck, each reproduced twice; six
brought by round 12's changes. Import, abo-web and the reports held. The
scripted tester ran about 2900 hand edits in 1303 cases.

**Findings.**
1. A comment moved by hand to another entry: no protected difference, the
   mover said its author (two testers). Comments were compared by id alone.
2. The same, the comment's tag then lost: restore refused, "two comments
   have id 1", at a line the person cannot mend, without end. Stuck.
3. The same on books abo cannot read: restore dropped the moved comment's
   edited text.
4. A tag line ending in a comma (`; comment: 1,`), which hledger reads as
   the tag: the books said unreadable.
5. A report dated on a part's own days took its later remake's capped
   share: the balance sheet off by a cent, a closed year's figures changed.
6. An index differing from abo's last commit only in its line endings (CR,
   no last newline, a clone under `autocrlf`): check, bills and restore
   looped without end (two testers). Stuck.
7. An invoice's `; id: 3` typed `; id:3`: said read otherwise by hledger,
   and the `abo tidy` check offered refused.
8. A commit whose books abo reads, with another entry breaking a rule,
   passed over as unreadable by the author's walk: restore's committer
   said a comment's author.

**To mend as MODEL says**, by mechanism:
- The entry a comment is on is abo's: comments are compared by id and
  entry; restore puts a moved comment back on its entry, its text kept as
  the person's (1–3).
- A tag's value ends at a comma, as hledger reads it (4); `id:3` is the tag
  `id: 3` on every entry, its spacing form (7).
- A part's share is per interval it stands: the part keeps the share it
  took, a remake takes its own (5).
- The first differing line is searched within the lines; texts differing
  only in line endings are said so, and restore puts the index back (6).
- The walk passes over only commits whose books abo cannot read at all,
  never one with a rule broken elsewhere (8).

**Mended** so: comments compared by id and entry, restore taking a moved
comment back to its entry with its text (992b738); a tag's value ends at a
comma; an invoice's id read from the tags hledger reads; the first
differing index line searched within the lines, line endings said and put
back byte for byte; the walk reads each commit as `Store::open` does; a
part's share kept per interval it stands (455c465). Rough, left: a moved
comment whose text was also edited is said written by restore; a clone
under `autocrlf` reads every text file and document as changed.

## Swarm round 12, on 7dd58a5: found 2026-12-12

Eleven findings, ten wrong and one stuck, each reproduced twice; nine
brought by round 11's changes, six of them in how a comment's author is
found. abo and abo-web held under `env -i`, the `C` locale and books full
of letters outside ASCII. The scripted tester ran 2886 hand edits; round
11's comparison of authors had never run (`abo --ni comments` refused).

**Findings.**
1. A comment's colon typed `:` by hand: the hand commit said its author,
   though abo reads `:` and `꞉` alike (three testers).
2. The same, tidied as advised: the comment said "not committed" on clean
   books; so too for tag-like text typed into a comment.
3. A hand commit abo cannot read, then restore: the comment said "not
   committed".
4. A garble taken back by `git revert`: the reverter said the author of
   comments they never wrote.
5. `; comment:2` (no space), which hledger reads as the tag: abo read no
   tag, restore gave comment 1 both texts, signed by who dropped the space.
6. An index line's path changed by hand: restore committed the index so,
   and a later restore deleted the filed document (also contracts).
7. An untracked `contracts/x.toml` abo cannot read: check advised restore,
   which failed with a raw git error. Stuck.
8. Two lines after a pull: the advised `git reset --hard refs/abo/last`
   dropped this copy's own hand commits after abo's last. MODEL P4 names
   the same command.
9. A part's reversal reverted after a later part took a share: the shares
   summed to 2.01 against a cost of 2.00, a cent realised on the debt.
   MODEL's "a part keeps the share it took" and I-K1's "no more than is
   left" disagree here.

**To mend as MODEL says**, by mechanism:
- A comment's author: walk HEAD's history from HEAD; a commit where the
  comment is not read (absent, or its books unreadable) is passed over; the
  walk stops at the first commit holding the comment, on its entry, with
  another text; the author is the earliest commit after it holding HEAD's
  text. Text is compared as abo reads it, `꞉` as `:`, form aside. No list of
  commits to pass over (1–4).
- Tag lines are read as hledger reads them, `comment:2` and `id:1` alike (5).
- An index is abo's: its lines are compared exactly with abo's last commit
  and put back so; what is a document is decided against that index (6).
- A file git does not track is a change not committed, said so, never
  offered to restore (7).
- The two-lines advice names this copy's own last commit, the merge's first
  parent, not `refs/abo/last`; MODEL P4 says so (8).
- A part made again by reverting its reversal takes its share capped at
  what is left of the cost, as any new part (I-K1 settles it), the rest
  falling on the exchange account; decided by default, the user to confirm
  (9).

**Mended** so: the author by the walk above, the list of commits passed
over gone; tag lines under a date line read as hledger reads them; the
indexes compared line for line; an untracked file said not committed; the
two-lines advice names a hash on this copy's own line; a part made again
capped at what is left. Rough, left: a report dated between two remakes
of one part takes its later share; a text restore wrote that no readable
commit held is said written by restore.

## Swarm round 11, on 9fd7a37: found 2026-12-12

Eight findings wrong, none stuck, each reproduced twice; five brought by
round 10's changes. compare-books and the import held: one tester's 510
generated cases found no false agreement or difference. The scripted
tester ran about 2400 hand edits.

**Findings.**
1. A comment put back by restore said as written by another person: who
   last hand-edited another comment, or the hand commit before restore.
   git blame, told to pass over restore's commit, guesses an older line.
2. A form-only change to a comment's line (indentation), tidied as
   advised, makes the hand commit the comment's author.
3. Documents named `index`, `*.json` in a subdirectory, `.keep`, or any
   file at the top of `contracts/`, no index line naming them, taken in by
   abo's next commit.
4. Restore wrote the year's last entry below the notes at the year's end.
5. An id line moved into another entry's block: restore gave both entries
   that block's notes and left the id-less block beside them, the invoice
   read twice.
6. A comment's two lines pasted twice: restore merged both texts into one
   comment, text neither abo's last commit nor the person wrote.
7. `abo pay --cost '0 EUR'` accepted on a debt booked at a cost in EUR
   (I-E2: a cost typed is never nought).
8. Reverting an earlier part of a foreign debt settled in parts realised
   the cent between its share and the last part's.

**To mend as MODEL says**, by mechanism:
- A comment's author is the latest commit in HEAD's history that changed
  its text as abo reads it, form aside, passing over abo's tidy and
  restore commits; read by abo through `roles`, not guessed by git blame
  (1, 2).
- What is a document is said by the index alone: every file under `bills/`
  and `contracts/` but abo's own named files is a document, filed where an
  index line names it (3).
- Restore writes an entry back in the block that held it: the notes of a
  block go with the entry whose id was there before, an entry's own lines
  found in another block are taken out of it, and a tag or text line
  repeated is one line (4, 5, 6).
- Money: a cost typed is refused at nought in every commodity (7); a
  reversal gives the debt back the cost share its part took, realising
  nothing on the debt's own side (8).

**Mended** so (263fff1): a comment's author found by abo walking HEAD's
history through `roles`; `last::own` names abo's files under `bills/` and
`contracts/`, every other a document; restore writes an entry back in its
own block; I-E2 refuses a payment given as paid nought; a part's share is
the one it took when made, a reversal giving it back. Found while
merging: hledger, under the `C` locale of a service or cron, could not
read books holding a letter outside ASCII; abo now runs it in a UTF-8
locale (670a86b).

## Swarm round 10, on c6b4cc0: found 2026-12-12

Eleven findings wrong or stuck, each reproduced twice; seven brought by
round 9's changes. The scripted tester ran 2906 hand edits.

**Findings.**
1. compare-books, on a day the books disagree, netted NEW's same-day
   pairs and counted OLD's gross: an invoice of 100.00 to a partner hidden
   by an unrelated invoice a day later (said to agree), and identical books
   said to differ.
2. compare-books compared each old account of one partner (two `--partner`
   for one id) with all the partner's postings: never agreeing.
3. A credit whose share of the bill's VAT has a cost of nought refused
   (I-E2), the bill left uncreditable: stuck.
4. A document under `bills/` or `contracts/` no index line names taken in
   by abo's next commit; the advised `git rm` then said a hand change and
   restore put it back, without end.
5. A tag line moved under `; comment: N`: tidy wrote it twice, a note
   holding abo's tag, and refused its own books.
6. A comment's text corrected by hand and committed, then a tag line moved
   under it: restore put back the older text of abo's last commit, the
   correction gone from HEAD unsaid.
7. A comment restored by `abo restore` said as written by who ran restore.
8. A comment's one text line deleted, swapped or given one space: check
   and tidy read the comment empty (I-N1), restore found nothing: stuck.
9. A comment's blank middle line garbled: restore committed the first
   line alone, the lines after it written nowhere.
10. An id line given other indentation: the entry read as a hand entry,
    restore "a bug in abo": stuck. The id line escaped round 9's `formed`.
11. An entry's id line deleted or joined to its date line: restore wrote
    the entry back and kept its own tag lines beside it as notes, books
    abo then refuses.

**To mend as MODEL says**, by mechanism:
- One reading of an entry's block for check, tidy and restore, the id line
  through `formed` as every line (10); the lines of a block abo writes back
  that are that entry's own tags or comment text are taken as the entry's,
  never kept as notes (5, 11); a line under a comment's tag that cannot be
  read as its text is kept as a note, never dropped (9).
- A comment's text, where no line under its tag says something, is the
  text of the latest commit in HEAD's history where one did, not of abo's
  last commit (6, 8); its author passes over restore's commits as over
  tidy's (7).
- abo commits only documents an index line names; restore takes out one
  that none names, as it does invoice files (4).
- I-E2 allows a cost of nought wherever abo works the cost out as a share
  (3).
- compare-books counts a disagreeing day gross on both sides, and sums all
  old accounts given one partner (1, 2).

## Swarm round 9, on 8d75f2d: found 2026-12-12

Eight findings wrong or stuck, each reproduced twice; five brought by
round 8's changes. One tester again ran hand edits by script: 7540, each
committed, abo's advice followed after each, on all eight files abo writes.

**Findings.**
1. compare-books said as a partner difference a day on which the old
   books settle two debts with one payment, or one debt with two.
2. Restore, on books abo cannot read, put back the journal and the
   invoice's .json but not its PDF, and committed as abo's an invoice
   file abo's last commit does not hold.
3. The same for a bill's document.
4. A credit's VAT at its cost given back to the first lot of any asset
   account, not the debt's own: 31.58 realised where 30.00 is.
5. A bill whose VAT in its commodity has a cost of its own valued at the
   expense's rate; a credit on it realised 0.20.
6. A part of a debt at a cost share of nought could not be reverted
   (I-E2 on the reversal): stuck.
7. A line under `; comment: N` moved or garbled by hand: restore wrote the
   comment empty, its text lost from HEAD, and tidy refused (I-N1).
8. Whitespace hledger reads as form (a posting indented 3 or 6 spaces or
   by a tab, a space after a tag's value): the books said unreadable at the
   date line, nothing named the space, no command helped. Stuck; round 8's
   finding 6 again, mended there for the space before `;` only.

**To mend as MODEL says**, 8 by its mechanism: abo reads a line of its
own as hledger does, indentation and trailing whitespace a matter of form.
1 by a rule that counts, not pairs: per partner and day, the new books
agree where their postings, gross, equal the old books' as they stand or
with some of abo's bill-paid-on-arrival pairs taken out.

**Mended** so: 8 by `formed`, one reading of a line's form for parser and
restore; 2 and 3 by restore on unreadable books putting back every part in
one commit; 7 by the comment's text taken from abo's last commit; 4 and 5
by each posting held at its own cost, a credit's VAT given out of its own
bill's lot; 6 by I-E2 allowing the reversal; 1 by the counting rule.

## Swarm round 8, on d1162e8: found 2026-12-12

Ten findings wrong or stuck, each reproduced twice; five brought by round
7's changes. One tester ran 4923 single-character hand edits by script,
each committed, and followed abo's advice after each: five of the ten are
its, all in the year journals. The budget so differs from the rounds
before; the count is not compared with theirs.

**Findings.**
1. A blank line between two entries of abo's taken out: the second said as
   changed by hand, and the advised restore booked it twice, committing
   books abo could not read.
2. The same after an invoice: restore dropped the bill after it, its tags
   left as notes, and a payment named a debt no longer there.
3. A `; id:` line garbled into a posting (` 7  ; id: 3`): restore wrote the
   entry again beside the garbled block, the invoice counted twice.
4. A character typed on the blank line between entries: restore wrote a
   line `; id: N` of the next entry under the one above.
5. An entry given another entry's id, with notes on it: restore dropped
   every note on it, those committed before too.
6. One space more before a comment's text: said at the date line,
   garbled; tidy and restore refused, nothing named the space.
7. A reworded commit of abo's, tree and parent kept, said as two lines.
8. compare-books said a bill paid when it came, on a day the old books post
   to that partner too, as a partner difference.
9. A credit on a bill in another commodity, its VAT in that commodity:
   an exchange difference realised.
10. A foreign debt paid in parts left a rest at a cost of 0.00: every
    payment and write-off of it refused (I-E2).

**Mended as MODEL says**, the family of 1 to 4 by its mechanism: a year's
journal is read in entries as hledger reads it, each beginning at a date
line, blank lines a matter of form.

## Swarm round 7, on 063cd24: found 2026-12-12

Eight findings wrong or stuck, each reproduced twice, two of them by two
testers; three brought by round 6's changes. None needed a decision: each
breaks a guarantee MODEL states, or falls short of a decision taken.

**Findings.**
1. A mirror's commit of abo's, rebased onto the writing copy's line with
   its own side kept, still named its tree: the writing copy took it in as
   abo's, and an invoice it had issued was replaced, number and all.
2. The same with an entry: an id given twice, the writing copy's entry
   lost, unsaid.
3. A note `; id: N` under a posting read as the entry's id: restore found
   nothing ("a bug in abo"), or committed it and skipped ids.
4. Restore of a block whose `; id:` line was garbled dropped the person's
   notes on it.
5. A tag line moved above `; id:`: restore and tidy refused, naming no mend.
6. compare-books passed an invoice booked to the wrong customer and paid
   the same day: each day's postings per partner were netted in both books.
7. A credit on an invoice owed in another commodity, with VAT: refused with
   `--credit`, and to income without it; turnover overstated.
8. A foreign debt written off or paid in parts realised each part's
   rounding as an exchange difference, until the last part.

**Mended as MODEL says**, the family of 1 and 2 by its mechanism: a commit
is abo's where its message names its tree and its parent, so one made again
on another parent is a commit by hand, compared by P3.

## Swarm round 6, on b0a72d5: found, and decided 2026-12-12

Nine findings wrong or stuck, each reproduced twice; five brought by round
5's changes. One copy writing held: no id or number given twice on the
writing copy's line.

**Findings.**
1. An invoice and a credit note refused (N12) where their VAT or income
   account held another commodity; the advice to declare its account in
   the commodity changed nothing.
2. A bill owed in CHF, its other postings at costs in CHF, refused though
   it balances: the payable was priced at its day's price in EUR.
3. `abo pl` summed rounded lines: a profit of 1.01 where it is 1.002, and
   an exchange difference in books of one commodity.
4. A block of abo's given a second `; id:` line: restore refused.
5. A second block with an id abo holds, by a copy-paste or a writing
   mirror's rebase fast-forwarded: restore refused, and the advice named
   abo's own block.
6. A hand entry in `main.journal` kept abo's tags; tidy moved them into
   abo's block and committed books it could not read.
7. Restore of a block whose tags were changed dropped the person's notes on
   it.
8. IMPORT booked a customer's credit note on an invoice written elsewhere
   to an expense: turnover overstated.
9. compare-books said a bill paid when it came, booked as IMPORT says, as a
   partner difference.

**Decided.**
- **Restore keeps a person's notes** (7): it puts back what is abo's, date,
  description, postings, tags and comment; notes stay where they were.
- **A credit on an invoice may go to income** (8): `write-off --credit` on
  an invoice takes income down; a debt never paid goes to an expense,
  without `--credit`.
- **A debt takes no exchange posting**: a bill, an invoice or an external
  invoice with a posting to an exchange gain or loss account is refused,
  its `@@` totals offered; a bill paid when it came may take one.
- 1 to 6 and 9 are mended as MODEL says.

## Swarm round 5, on 789148e: found, and decided 2026-12-11

Ten findings wrong or stuck, each reproduced twice; eight brought by round
4's changes. Four come from two copies of the books that each write, and the
log replay P4 advised to bring one onto the other: one decision takes that
family away.

**Findings.**
1. An entry typed by hand with a `; id:` abo does not hold was taken in as
   abo's, and committed by its next change.
2. `abo restore` refused an entry of abo's whose tags were garbled to name
   no kind.
3. Restore onto a side line, then the old line met: the advised replay
   booked the restored entries twice.
4. A copy reset onto another's mended line: the advised replay booked this
   copy's own entry twice.
5. A hand change in the closed period, refused in one copy, was taken in
   once a clone of it committed and the first pulled.
6. The advised replay of the other line's invoice was refused (I-I2) where
   this line's was dated later.
7. A credit refused (N12) once its VAT account held another commodity; the
   advice to declare its account in the commodity changed nothing.
8. A bill with two unit costs was offered, and took, an exchange posting.
9. compare-books passed an invoice booked to the wrong customer and paid
   within the month.
10. The same as 3 on a branch, without a remote: a branch restored, then
    master checked out, and the replay booked an entry twice.

**Decided.**
- **One copy writes** (3 to 6, MODEL §8, P4): the books have one copy that
  changes them; another takes its commits by fast-forward only. Two lines
  are mended one way, HEAD back to `refs/abo/last`; a change of the other
  line is made again by whoever made it, in a fresh clone. No log is
  replayed by abo's advice. A restore's commit descends from the commit it
  restores from, so it makes no second line.
- 1, 2 and 7 to 9 are mended as MODEL says.

## Swarm round 4, on bd8868d: found, and decided 2026-12-11

Fifteen findings wrong or stuck, each reproduced twice; ten brought by
round 3's changes, at the edges of the mechanisms it brought: `abo
restore`, the line of history, `--credit`.

**Findings.**
1. A hand entry dated into the closed period was one tidy refuses, not a
   protected difference.
2. `abo restore` refused where a file abo's alone could not be read.
3. A note holding `id:` on an entry of abo's was accepted; hledger read two
   ids.
4. A `type:` tag in a declaration's note left the books unreadable, where
   MODEL said it was the author's.
5. The balance sheet valued a commodity held and one owing on a receivable
   at one average cost.
6. `--credit` on a bill whose VAT is on its VAT account in a commodity took
   back nothing, unsaid.
7. A payment from input VAT's account in a commodity was taken.
8. A price added later changed what a foreign bill's VAT realised.
9. compare-books passed an invoice booked to the wrong customer.
10. A copy reset onto another's line: restore wrote its entry over the
    other's invoice, left its files, and then held them.
11. A branch's commit of abo's, restored onto another branch, then merged:
    the replay P4 advised booked it twice.
12. A merge resolved by keeping both sides: said as two entries of one id,
    not as P4.
13. A comment's text edited by hand was a protected difference, where MODEL
    §2.10 expects such an edit.
14. IMPORT's credit note filed with its credit: refused.
15. IMPORT's own unit-cost example on an external invoice: the exchange
    posting offered was refused.

**Decided.**
- **Where HEAD is** (10 to 12, MODEL §8, P4): compared before any file.
  `refs/abo/last` an ancestor of HEAD, P3 and `abo restore`; HEAD an
  ancestor of it, `abo restore` moves HEAD forward; else two lines, no
  change until the books are on one, said before they are read.
- **A comment's text** (13) is a person's to edit by hand; a comment added or
  taken out by hand is abo's.
- **A credit takes a document** (14), its credit note, as a bill does.
- **A debt takes no exchange posting** (15): it moves no money when booked;
  its refusal offers the cost as the total its other side states.
- 1 to 9 are mended as MODEL says; 4 is said in §2.11 now: a tag of abo's
  own, or `type:` on a declaration, is a problem at its line.

## Swarm round 3, on 8317d16: found, and decided 2026-12-11

Fifteen findings wrong or stuck, each reproduced twice. Nine come from
changes made between abo's commits, by hand or by git; rather than patch
them, a policy on such changes was decided (MODEL §8), which takes their
families away. The six others were decided one by one.

**Findings.**
1. compare-books takes a commodity's smallest unit from the new books alone:
   one they lack has a unit of 1, so 0.5 BTC left out passes as rounding.
2. IMPORT §4's credit set-off books the bill again with its due date: refused
   (I-B3) where the credit is after it.
3. IMPORT §4's credit set-off reverts the bill: refused (I-R3) where it was
   paid in part.
4. A unit cost, `@ 0.9213 EUR`, whose total has more places than EUR's:
   refused (I-K1), though IMPORT says it is read as hledger reads it.
5. An external invoice's postings changed by hand and committed: no problem.
6. A hand change in the closed period: abo's next command moves
   `refs/abo/last` onto it, and it is accepted.
7. A document squashed out: abo's next command loses its restore source; an
   untracked document holds nothing up.
8. Two clones each issue 2026-0001, merged `--theirs`: each clone's advice
   undoes the other's.
9. The same, merged `--ours`: no problem (`git log` sees no merge's change).
10. tidy takes out a blank line, and an indented `; type:L` comes under
    another declaration, which hledger then types L; committed.
11. An indented comment with no declaration above: `account add` puts it under
    the new account.
12. A declaration written twice, each with a comment: tidy keeps one.
13. The company's currency written `"EUR "`: check offers a command that is
    refused.
14. A bill at no cost, paid in EUR, then a price added on or before its day:
    the payment realises a difference (brought by round 2's mend).
15. A bill paid at a cost in another commodity: nothing realised on the
    debt's side; the balance sheet's difference is not nil.

**Decided.**
- **Changes between abo's commits** (1 to 9 of the families above, MODEL §8):
  P1, abo compares HEAD's tree with `refs/abo/last`'s, and reads no history
  else; P2, what abo writes changes by abo's commands alone, and a person
  adds entries in the open period, declarations and comments in fixed
  places; P3, a difference in what abo writes holds every change up,
  tidying included, and `abo restore` puts it back as abo's last commit
  holds it, as a commit of abo's; P4, the books' history is one line: a
  merge of two copies that each changed them is refused, and one side's
  changes are made again from its log. A clone with no `refs/abo/last`
  takes HEAD as abo's last commit.
- **A credit set off against a debt** (2, 3): `abo write-off ID --amount A`,
  part of what is open, on the credit's date.
- **Precision** (4): abo holds every amount, cost and price as given and never
  rounds it; a commodity's places say only how it is shown. An entry
  balances exactly (I-E1); where the bank moved whole cents, the difference
  is an exchange loss or gain of its own posting. An invoice's lines and VAT
  are worked out to the commodity's places, as printed: what is booked is
  what is printed.
- **A debt at no cost** (14): booked in another commodity than the
  company's, it is booked at its day's price, `@@`, so that a price added
  later changes neither it nor what its payment realises.
- **A commodity's declaration changed by hand** (`1.000,00 EUR`): a
  difference in what abo writes (P3); reports meanwhile as they are, said.

## Swarm round 2, on 820ea67: found and mended

Ten findings wrong or stuck, each mended with a test under "found by the
careless-user swarm on 820ea67" in `tests/regressions.rs`. All ten are in
families already open; none new. The share brought by round 1's mends was
not counted.
- *What abo's commits gave is read from a history a person rewrites:* an
  invoice pulled in from a clone and reset away was numbered again; an
  entry redated by hand into the closed period was not said; a document
  restored as check advised was left untracked, and check then said
  nothing: it is a problem, and the advice restores it staged.
- *abo and hledger read the same text apart:* a `type:` tag on a comment
  line under an account's declaration is refused; such a comment stays
  with its declaration through tidy and `account add`; a report takes an
  account's type as hledger reads it, so `Revenues:Consulting` is in one.
- *An amount in a commodity other than the company's is valued otherwise
  than booked:* each bill keeps its own lots, so one paid at its own cost
  realises nothing; a bill booked at no cost is paid at its day's price.
- *Advice is written apart from the rule that judges it:* the company's
  currency written `€` or `eur` is offered set as its code, not declared.
- *A hand change waits on tidy:* a hand entry before a statement names the
  statement taken out by hand, where tidy and unrecord waited on each other.

## Swarm round 1 of 2026-12-07, on 58ca23e: found and mended

The first round measured by the standard above. Thirteen findings wrong or
stuck, each verified and mended, with a test under "found by the
careless-user swarm on 58ca23e" in `tests/regressions.rs`:
- `abo undo` took back a change that was not abo's last, after a reset or
  on another branch: undo now refuses unless HEAD is `refs/abo/last`.
- An issued invoice replaced by another of its number in a merge: its
  `.json` is compared with abo's last change.
- An entry in a closed period changed or taken out by hand and committed:
  each entry abo's last change held in the closed period is compared.
- A document squashed out of history is offered `git restore` from
  `refs/abo/last`; an invoice taken out is offered a checkout of abo's last
  change alone, not of HEAD as well.
- `abo unrecord` was offered for a statement in a closed period.
- An offer worded "X in its place" escaped the trial; it is "X in place of
  Y" now, and tried.
- check advised declaring `€` as a commodity, which broke every posting to
  `Assets:Bank:€`: it advises the amount in EUR.
- A hand entry in a commodity with no price nor cost was valued at nought
  on the balance sheet: it is left in its commodity, as hledger leaves it.
- A debt paid at its own cost realised a difference, from another debt's
  lot: each debt owed to the company keeps its own lots (G-H6).
- Reports were refused while a balance assertion failed: they read past it,
  as abo does.
- An account's `type:` tag, which hledger reads and abo not, is refused at
  its line.
- `Assets:Bank:USD` beside `Assets:Bank:Savings` was read as Assets:Bank in
  USD, and took no statement: it is an account of its own, and still holds
  USD alone (I-A3, N12).

Rough, recorded, not mended:
- `abo log` refuses on unreadable books, where git could still show it.
- Two entries with one id after a merge name no way to mend them.
- A typo of an account moved is offered `account add` of the typo; one in
  an agreement's template likewise; a lowercase account in a setting gets
  "by hand", where `config set` runs.
- "By hand, at the line named" where no line is named (a document missing
  or changed, an I-C3 problem in abo.toml).
- A document renamed with `git mv` is "its line taken out by hand".
- `abo init` and `config set bill.payable` naming a VAT account offer
  nothing; `Assets:Bnk:EUR` is offered `account add Assets:Bnk`;
  `reconcile` of a typo offers no near name.
- A posting date (`; date:`, `[2026-04-09]`) is said as read otherwise, not
  refused; `P`, `D`, `alias` lines in a year are "not an entry".
- `4,50 EUR` is 450 EUR, as hledger reads it, unwarned.
- `abo post --help` shows `Assets:Bank:USD`, which the default accounts
  refuse.
- Valuation rounds half away from nought where hledger rounds half to even.
- `abo record --balance '2637.50 USD'` is refused as no decimal.
- `@` on a BTC amount is refused by I-K1 with no hint of `@@`.
- `$` is no sign of USD in an account's name, as `€` is of EUR.
- `closed_through` after today is taken without a word.
- External invoices: `pay 2026-0005` says no invoice; one numbered out of
  date order is taken unsaid.
- `abo agreement show` says a version of a terminated agreement is in
  force.

## Careless-user swarm of 2026-12-07: found, decided and fixed

A fifth swarm, on c8905bc, found 13 issues, seven of them brought by the
fixes of 2026-12-06 or by the trial copy of 2026-12-03; each fixed has a
test under "found by the careless-user swarm of 2026-12-07" in
`tests/regressions.rs`. The issues fall into the kinds the swarms of
2026-12-02 to 06 found: abo's reading of hledger's text and hledger's own,
which differ; what abo's commits gave, read from a history a person
rewrites; and advice written apart from the rule that judges it.

Decided with the user: **abo's last commit is kept as `refs/abo/last`**,
and what its commits gave, the highest id, the invoice numbers and the
closed date, is read from it, not from HEAD's history (MODEL §5.4, §8).
A commit of abo's reworded and then reverted gave its id, and an
invoice's number, again; an amend that redated an invoice or moved the
closed date back was compared with the commit before it, and said
nothing; abo's entry and its reversal squashed into one commit by hand
made the books unreadable. Each is now a hand change against abo's last
commit. A reset past abo's commits keeps what they gave too, which
2026-12-06 had given up; books cloned have no such ref.

Decided with the user besides: **an agreement's period limits no
invoice** under it: one dated, or for a period, before it begins or after
it ends is booked, a last invoice coming after its end (I-T4, G-T3).

Mended besides: a trial of a command run from a git hook, with
`GIT_INDEX_FILE` or `GIT_DIR` set, reached the books' own repository and
committed tidy there; the trial now runs with no `GIT_` variable. Books
kept as a submodule were offered nothing, as the copy's `core.worktree`
named a path out of it. A read-only directory left its copy in the temp
directory. A balance assertion that fails stopped hledger, and tidy,
offered, dropped it: abo reads past it with `--ignore-assertions`, says
it as read otherwise, with hledger's reason, and tidy waits. A unit cost
on a negative amount, `-50.00 USD @ 0.95 EUR`, was compared as a total of
`-47.5`: hledger signs a `@@` total as its amount and a `@` unit not. A
debt in another commodity paid in the company's currency took the cost of
that commodity the company held, and realised a difference: a
receivable's lots are kept apart from what is held (G-H6).

Decided with the user after: **an entry typed by hand is read as hledger
reads it, and only so** (MODEL §8). abo's own reader of hand text is gone:
the entry's date, description, postings, amounts and costs are those of
`hledger print -O json`, so the two cannot read it apart. A posting
indented with a tab, which abo could not read, is read. An entry hledger
cannot read, one that does not balance, leaves the books unreadable, with
hledger's reason at its line, where abo read it and said I-E1. Each fixed
has a test under "mended after the careless-user swarm of 2026-12-07".

Mended with it: a currency's sign is a segment of an account's name, so
that the account a second commodity is booked on, `Assets:Bank:€`, passes
N13. A commodity not declared is shown as it is, not to none of its places:
`0.01 BTC`, not `0 BTC`. Income in another commodity that hledger reads
otherwise is valued at its cost, else at its day's price, as abo values its
own, so that the balance sheet's difference is nil. An account a setting in
abo.toml names, mistyped, is offered `abo config set` of the account meant,
not `abo account add` of the typo. The account offered for a typo is
swapped into an argument only as a whole name. `abo unrecord`, offered for
an entry a statement shows, is offered once for each statement from that
one on. A document taken out and committed is offered `git restore` from
the commit before.

`abo config set vat.output` of the payable abo takes is refused, and
offered no `config set bill.payable`: where a debt is owed on it, as there
was, moving the payable leaves the refusal standing, and the likelier
mistake is the VAT account typed. A VAT setting refused as it names the
receivable or the payable is now offered the VAT account meant in its
place: the one set, else one declared of its kind with VAT in its name.

Wording, recorded, not mended:
- I-E3 on the squash said "names 2, which is not an earlier entry", 2
  being there.
- WORKFLOWS 2026-12-03 says "the log marks a commit amended by hand"; it
  leaves it out.
- A credit note is "invoice 2026-0002" in the taken-out and redated
  messages; I-P3 says an invoice "is not a debt or its payment"; tidy says
  "abo writes `` after it"; an I-P3 refusal lists a reverted bill.
- An uncommitted PDF taken out shows its binary diff.
- hledger's error "in file included from" is placed at main.journal with
  absolute paths. (One at a range, `2026.journal:12-14:`, is placed at its
  first line since the one reader.)
- `* Assets:Bank` on abo's posting is said as an account not declared; a
  `*` or a code on abo's date line is I-E0.
- `commodity 1 000,00 EUR` and `commodity EUR 1000.00` are "no point"; a
  `P`, `Y` or `alias` line in a year is "not a date".
- `abo agreement show` lists an invoice for a day before the first version
  as under "version 0".
- "It brings in 50.0 EUR more" has one place; `abo init` asks "vAT
  method"; `abo entries` says "reversed" where `abo invoices` says
  "cancelled"; `abo bill --document` and `--scan` say a booking two ways.

## Careless-user swarm of 2026-12-06: found, decided and fixed

A fourth swarm, on the fixes of 2026-12-03 and the Rust copy of the books,
found 26 issues, ten of them brought by those changes; each fixed has a
test under "found by the careless-user swarm of 2026-12-06" in
`tests/regressions.rs`. The trial of a command on a copy of the books
reached past the copy: a `--dir` typed after the command ran it on the
books themselves; in a worktree the copy shared the books' git directory;
the books' hooks and commit signing ran. The copy is now private, has a
git directory of its own, runs no hook and signs nothing, and books that
cannot be copied are not tried, so nothing is offered untried; a file the
copy cannot read is made there, empty. An account offered in place of a
typo, with `abo account add` as the other way, is tried both ways.

Mended besides: hledger's `@` unit cost, `@@95.00` without a space, a lot's
`{…}`, and an assertion in any of its forms (`==`, `=*`, `==*`) are read as
hledger reads them, not as part of a commodity's name; a commodity
declared with a decimal comma has the places hledger reads; an invoice's
or credit note's dates are compared with hledger's reading too; the
comparison runs while a file is included twice, on each read once, so
tidy drops no hand assertion then; hledger's error is said at the line it
names, with its reason; a report refused for a file included twice offers
`abo tidy` only after what tidy waits on; a commodity in lower case is
declared in capitals; an invoice taken out by `git revert` is put back
with its files; an id written by hand counts as given by no commit but
abo's own, and only as a commit adds it; a change not committed that
takes out an invoice, moves the closed date back or redates an issued
invoice breaks the books, mended by hand; an issued invoice's date changed
by hand is a problem; git runs with `core.autocrlf=false`, so undo writes
LF; the payable abo takes with `bill.payable` unset is no VAT account, and
bill.payable set to one by hand is set back by `abo config set`, which
check offers.

Decided with the user, one by one:
- **An entry only abo writes keeps its id**, whoever committed it: one with
  a bill's, a payment's, a reversal's or an external invoice's tag, or an
  invoice's with its `.json` there. So abo's commit reworded, amended or
  made again by hand leaves the books as abo wrote them; they had become
  unreadable. And a commit of abo's amended by hand is not abo's (§5.4):
  an id it wrote is one typed by hand, which tidy books with the next id.
- **abo reads git's reflog for nothing, nor another branch.** The check of
  2026-12-03 for a commit of abo's reset away while the reflog holds it is
  taken out: who resets the books past abo's changes loses abo's guarantees
  on the ids, invoice numbers and closed date they gave. So an invoice
  number kept only on another branch can be given again.
- **An account whose debts are all reverted takes plain entries again**
  (I-P3), so it may become a VAT account; reverting the reversal is then
  refused. I-C3 counted only standing debts and I-P3 every debt, so every
  invoice with VAT was refused, and check said nothing.
- **Where hledger reads an account otherwise than abo, a report is
  hledger's throughout**: its figure and the totals made of it, which had
  been abo's and contradicted the rows.

The trial copy, in the temp directory, readable by any user, is private
now (refuted by the swarm as outside MODEL, mended as uncontroversial).

## Careless-user swarm of 2026-12-03: found and fixed

A third swarm on the fixes of 2026-12-02 found 27 issues, ten of them
brought by those fixes. Most came from abo copying how hledger reads, from
advice written apart from the rules that judge it, and from reading git's
output as the user's settings shaped it; so three changes were made for
each kind, not for each finding. abo asks hledger which files it reads,
and where text is not as abo writes it compares hledger's reading of it
with its reading of abo's, without the comments abo keeps: a difference,
a `; date:` tag say, is mended by hand (§8). Each command abo offers, and
each account offered in place of one typed, is tried on a copy of the books
first, and offered only if it runs. abo runs git with the settings it
reads by fixed: no colour, no signatures in the log, `#` the comment
character.

Mended besides: an account in a declared commodity is declared by hand as
advised; a credit note's PDF is taken out and the right one filed; an
external invoice booked again with its number or date put right takes its
PDF, moved; an id written by hand above abo's is none of abo's, its entry
one typed by hand; the log marks a commit amended by hand; a deletion only
staged is restored; no VAT account is one a debt is owed on, and the
payable offered is Liabilities:Payable alone; undoing a tidy that wrote
only the next id says there is nothing to take back; the I-P3 mend by hand
names an account in the entry's commodity, and the statements to move with
it. Decided with the user, one by one: an invoice abo's last commit held,
taken out by hand (`git revert`), a commit of abo's reset away while the
reflog holds it, and a closed date moved back by hand are each a problem
every change waits on until put back.

## Careless-user swarm of 2026-12-02: found and fixed

Five testers played careless users of what the commits of 2026-11-27 to
30 brought: bills paid when they came, the rules tidy and check keep,
hledger's comments, documents on plain entries, invoices written
elsewhere. Links were out of scope (MODEL §10). Fixed, with the tests
under "found by the twelfth swarm" in `tests/regressions.rs`: an external
invoice's PDF listed as filed and not booked, booked as a bill's by `abo
bill` or `abo post --document`, and taken out by `abo unfile` while its
invoice stood; a credit note printing the number of the invoice it
reverses, which could then never be booked again (I-I6); `abo comments`
unable to show an external invoice's, now also by `--number`; `abo file
--for 06` taken for entry 6; `abo bills` naming the payable as it was
before a move; a posting in a journal with one space before its amount
and no two after, which hledger reads as the account's name; an hledger
block comment, `comment` to `end comment`, making the books unreadable;
tidy taking in a hand entry as typed where `abo post` books it to an
account of its own for its commodity (N12).

Decided with the user, one by one, and fixed: an external invoice's number
mended by hand to claim one abo had issued is an I-I7 problem, mended by
hand, and tidy never gives an issued invoice a number anew (G-I3). The rule
that nothing changes until `abo tidy` stays; each deadlock around it is
mended where it is, so that abo offers no command that is refused: check
says why tidy would not take a hand entry in (N12, N14, N15) and the mend
by hand, a price as a `P` line; while text is not as abo writes it and a
rule is broken, check gives the declaration to write by hand, not `abo
account add`; on books that break a rule, `abo account add` is offered
only where it mends one, else `abo check`. A plain entry to the
receivable or the payable is refused before any debt is on it (I-P3),
where it closed them to every bill to come; one booked before is mended by
`abo revert`, which check offers. A commit with abo's message and
another tree, `git commit --amend --reset-author` or `git commit -C HEAD`
within the second, was taken for abo's, and undo took the hand change
back: each commit of abo's now names its tree, `: abo-tree <id>`, after
its commands, and one whose tree is not that is not abo's. A year's
journal main.journal does not include was read by abo and not by hledger,
and reports mixed the two; abo reads it as hledger does, not at all, and
says so, every change and tidy waiting until it is included or taken out
by hand. Found by the property tests
meanwhile: a hand entry's comment that hledger reads a tag of abo's in,
`; id: 4`, was written back as the entry's and read as abo's; it is
refused, to be written without the colon.

A second swarm, on these fixes, found and had mended: a posting with one
space or tab before its amount, or a comment after one space, is read as
hledger reads it, the account's name ending at two spaces or tabs; a
block comment is one only from a line `comment` to a line `end comment`,
in main.journal too; `include ./2027.journal`, `include` before a tab and
a glob are read as hledger reads them, and a year not included is mended
by including it, not by taking it out, which would free its ids; an
issued invoice numbered anew by any external number changed by hand is
said, without the PDFs and the tidy that follow from the new number; the
PDF of an external invoice reverted is taken back by the one that books it
again, under its number and date (§2.5); the commit's tree is named on a
line `: abo-tree <id>`, which `commit.cleanup=strip` keeps, and a commit
made again by hand with `-c`, or with nothing in it, is not abo's, nor
listed twice in the log; a change only staged, put back on disk, is
restored, not offered to `git commit`; while tidy waits on a line, check
gives only its mend by hand; on books that break a rule, no command is
offered that the rule refuses; the hand advice names no account I-A2
refuses, and for a posting whose amount is left out, in two commodities,
the line to write; I-P3 counts no plain entry reversed; neither the
receivable nor the payable is a VAT account (I-C3), and no payable is
offered that `config set` refuses. Decided with the user: a plain entry
to the receivable or payable stays a problem of the books (I-P3) where an
older abo wrote it; where a statement shows it, and N9 refuses `abo
revert`, check gives the mend by hand, its posting moved to an account of
its own. While main.journal includes a file twice, which hledger reads
twice and abo once, reports are refused until `abo tidy` writes it once.
The last entries taken out by hand, with the next id, freed their ids;
abo keeps the highest id the commits' journals ever held, and tidy writes
the next id after it (G-O12).

Wording, recorded, not mended:
- **A `comment` line never ended** makes each line after it "not a
  date"; hledger reads it as a comment to the end of the file.
- **A bare external number** in pay, write-off or comment is "no invoice
  X: `abo invoices` lists those issued", which lists it; `--number` is
  not offered.
- **`partner remove`** refused over an external invoice names no subject.
- **An external invoice with its signs swapped** gets three I-P3 lines
  before the I-I5 reason.
- **`abo invoices --json`** is in entry order, not in the order of the
  numbers its help says, and marks no invoice as external.
- **I-I5 and `book-invoice --help`** name `Assets:Receivable:Acme`, an
  account under the receivable, which I-A2 does not let be declared.
- **I-I7's tail** and `revert --document` on a bill, which names an entry
  and path not there yet, are unclear.
- **A note under `; id:`** starting with one of abo's tag words is read
  as the tag, and said so unhelpfully; a hand note under an issued
  invoice's `; id:` is said to change nothing and to break the books,
  though tidy keeps it.
- **A note at column 0 between postings** is `"" is not a date`.
- **`abo file --for`** an id not there runs two messages together; it asks
  for --date and --issuer together when one is missing, and does not take
  the entry's date; I-B1's label is used for a document dated otherwise
  than its entry.
- **Help and listings** speak of documents as bills' only, now that a
  plain entry takes one.
- **check's hand advice** for an undeclared account named after a
  commodity leads to an I-A3 problem; an NFD name's offer prints as typed;
  I-A0's offer for a declaration with a one-space comment glues the
  comment into the name; an account in an edited abo entry gets no "write
  it as".
- **A document copied into bills/ or contracts/ by hand** is said to have
  had "its line taken out by hand"; an empty bills/index is put "by hand",
  though tidy mends it; an index renamed with `git mv` is offered "commit
  it yourself".
- **An invoice .json changed by hand** blames the journal line; an
  unreadable one is said at a journal line.
- **A date typo in abo.toml** gives the raw parser error.
- **The invoice notice** shows `()` for a missing company tax number.
- **An id-tagged hand entry with an amount left out** is "not a posting",
  at its date line.
- **`abo revert 03`** advises an invoice number, which revert refuses.
- **MODEL G-O14** still says books with a badly formed account from
  before "stay as they are".
- **An unpaid bill booked with --scan** is said without its id.
- **pay's default --from** does not say which account it took.
- **`config get
  bill.payable`** says "not set" while bills are owed on the payable abo
  falls back to; a bill paid when it came says the payable "is booked as"
  its commodity's account, unasked.
- **An asset bought and paid when it came** is refused with a hint to do
  what was done; a bill paid in two postings at a cost does not name the
  payable.
- **`agreement add --scan` without --signed**, --from after today, does
  not say the copy was dated --from.
- **`abo bill --scan` without --issuer** shows --date as required.
- **tidy writes a moved account's mark twice** when the declaration's note
  holds it.

## Careless-user swarm of 2026-11-27: found and fixed

Five testers played ordinary but error-prone users: account names typed
loosely, hand edits of the journal, real corporate file names, invoices
and paths, git carelessness. Links in the books were out of scope, as
abo now refuses every command while one is there (MODEL §10). Fixed, with
the tests under "found by the eleventh swarm" in `tests/regressions.rs`:
a name in capitals taken for a commodity not declared; N13 offering names
it refuses; check advising declarations that are refused; tidy taking in
hand entries no operation would book, rewriting books that break a rule,
dropping an included journal, booking an invoice whose `.json` was
changed by hand, and dropping `#` comments in TOML files; a comment
hledger reads making the whole books unreadable; CRLF in abo.toml swept
into the next commit; `0002` taken for entry 2; a hand commit with abo's
message taken for abo's; an untracked journal taken in as abo's; books
without their own `.git`; a signed copy forgotten when its index line
went; a preview to `.png` written as PNG; `--to` dropping the partner's
tax number; corporate advice that lost a renamed file's change or the
file given; `q.pdf/` called not committed; Windows' `COM¹`, `COM0`,
`CONIN$` taken.

Wording, recorded, not mended:
- **payment-options add/edit with a misspelt --account** declares the new
  account, as specified, without saying so.
- **`abo revert` of an entry made before a move** leaves the old account
  holding a balance again, as §5.1 says, without saying to move it on.
- **A move to a lower-case name** is refused as changing its class, not as
  misspelt; payment-options and config refusals of a lower-case account
  offer no spelling.
- **Refusals naming an account undeclared or moved** give no "likely
  meant" in several commands (G-O14).
- **I-C3 problems in abo.toml** say "at the line named" and name none, nor
  the option.
- **`payment-options remove` help** says an id's start will do; the whole
  id is needed.
- **"not as abo writes it"** compares a line with an unrelated one when
  declarations are out of order.
- **Problems are said at an entry's first line**, not the line that holds
  them; some name no line, and "mend it by hand at the line named" then
  names none.
- **check's undo warning** says "move it elsewhere first" for an ordinary
  edit not committed; refusals say nothing changes "until `abo tidy`",
  where tidy refuses the same problem; a trailing space on a date line is
  an I-E0 problem "by hand".
- **account add with a hand entry** posting to an account not declared
  points to `abo tidy`, which refuses; check advises otherwise.
- **A file renamed by hand with plain mv** is named as deleted only.
- **Undo of mkdir or mv** says "Took back" where an untracked file keeps
  the directory.
- **`abo corporate add FILE`** with no directory says FILES is missing;
  arguments the wrong way round get advice to list a directory; paths as
  the shell completes them (`./corporate/…`, absolute, or from inside a
  directory of `corporate/`) are refused.
- **A binary file changed by hand** shows nothing after "holds a change abo
  did not make:".
- **Refusals' phrasing:** "is not moved onto itself", "reads as more than a
  letter", "move them apart", mkdir of a file "is there already"; an NFD
  name renamed to NFC says "Moved X to X".
- **0% VAT by default** is refused without saying the rate was defaulted.
- **An agreement's invoice template** takes `vat_rate=abc`, `due_days=x`;
  its invoices then fail with a raw decimal error.
- **A PDF or document deleted by hand** gets "commit it yourself", "move it
  elsewhere" and "take it out", which puts it back; `abo unfile` mends it,
  unsaid.
- **Raw system or typst errors** for a preview or report path that is a
  directory, has no extension, or runs through a file; a raw git error when
  `.git` is gone; `abo init` offered when abo.toml is deleted from books git
  tracks.
- **Undo refused over an unrelated edit** offers `git restore`, which drops
  it, and not `git stash`.
- **Smaller oddities** in check's labels and messages, seen in passing.

## Web swarm of 2026-11-22: found and fixed

Four testers on abo-web, forms sent as a browser sends them, the layout
seen in screenshots at desktop and phone widths. No page failed. Fixed,
with abo-web's `the_web_says_its_own_words` and the tests beside the ones
changed: refusals named commands, `abo record` and `abo entries` — the web
says the page that does it; the rules folded away for whoever runs abo are
said in words; a refusal's `--cost` is "its cost"; `€12.50` was told to
declare € — it is told EUR is likely meant, as `usd` is told USD, which the
page had made `Usd`; an invoice in `usd` also blamed `Assets:Receivable:usd`;
an account name with a space, typed with hledger's two spaces, was only "not
declared"; "Invalid decimal: unknown character" for an amount, a price or a
VAT rate — said in words, the Pay amount read as the CLI reads it; a price
typed as `abc` came back as "Abc EUR"; one amount's places were refused
twice, once negated; an invoice template took `2|abc|Hosting` (I-T3); the
import of a file not books showed git's output and a temporary path; a
stale Undo named a commit's code; the toast after a bill did not say it was
booked to `Liabilities:Payable:EUR`; an account's page showed a foreign
account at cost in the company's currency and a parent as empty — each in
its own commodity, the parent with those under it; Show on Reconcile
dropped the ticks; the hint to declare an account under one in use offered
a payment option's account where none was.

Not changed: the Log's command and file changes, which are folded away as a
record; postings of nought or below, as hledger takes them; one refusal at a
time on a form; the phone's row of icons.

## Fourth CLI swarm of 2026-11-22: debts per commodity

Four testers on debts owed under the account named, `Assets:Receivable:USD`,
and on the commodity supplied where it is left out. Fixed, with a test under
"an account named after a commodity": `Liabilities:Payable:EUR` and
`Assets:Bank:EUR`, empty, took dollars, and later euros were refused — an
account named after a commodity holds it alone (MODEL.md N12); hints named
`Assets:Bank:EURUSD` and `Liabilities:Payable:USDUSD` — now the account for
the commodity beside one named after another; a posting to a parent moved
away still reached its old sub-account — only a declared parent is given
one; abo booked to `…:EUR` unsaid — it says which account it booked to in
place of the one named; a parent in a commodity none under it is named
after said only "post to one of those" — it names the one to declare;
`Liabilities:Payable:EUR` in books that owe on the payable itself was
refused as if the parent were at fault — read as those books owe; the
receivable and a payable with accounts under it were no "did you mean"; an
invoice in a commodity not declared also blamed the receivable; a price of
one yen, 0.0061 EUR, was refused — a price takes up to 8 places; `abo
reconcile Assets:Wise` showed nothing — it names the account of each
commodity; `pay` without `--from` took an account in another commodity — it
takes the first payment option's in the debt's; a figure with no price was
shown twice; a refusal under the receivable named the setting vaguely, and
offered a payment option's edit where none named it.

## Third CLI swarm of 2026-11-22: found and fixed

Five testers again, on the release just fixed. Fixed, each with a test under
"decided after the third CLI swarm" or beside the test it changed: `abo tidy`
dropped a comment typed between entries — `check` names it, and `tidy`
refuses until it is taken out by hand; a cleared mark `*` made the books
unreadable — the entry is taken in without it, and said so; `abo bill`
declared a misspelt liability with the bill — only a declared one is split
per commodity; an exchange difference on an invoice was said as what it
"costs", and a revert said a gain it took back as a loss; an invoice paid in
full with an exchange gain was listed as written off; `check` noted a loss
of the whole debt for a debt paid in its own commodity, with a command that
booked a cost of nought — only what was paid at a cost is weighed, against
its share of what the debt was booked at; `payment-options remove main`
removed `main2` — a removal takes the whole id. Hints that failed when typed:
`abo commodity add eur`, now in capitals; `payment-options add main --kind
bank --ni`, now one that adds; N12's `Assets:Bank:CurrentEURUSD`, now named
after the commodity moved, and through an account in the debt's own
commodity, "without --cost". Said better: a day a month lacks, a date left
out of `price add`, a missing `--dir`, git with no identity, `--amount` with
digit groups or its commodity, five rules' words. Decided after: a debt is
owed under the account named, `Assets:Receivable:USD`, as an hledger user
expects, and an account named without its commodity is given it (MODEL.md
N12).

## CLI swarm of 2026-11-22: found, decided and fixed

Six testers on the CLI, made to slip as a person does. Fixed, each with a
test under "decided after the CLI swarm": an entry typed by hand into
`main.journal` was not read, and `abo tidy` took it out — one typed anywhere
is now read as hledger reads it, named by `check`, and taken in by `tidy`,
unless it breaks a rule, which is said at its line; `abo entries Pens` found
every expense — it takes patterns; piped to `head`, abo panicked; a file
beside the books held `undo` up while `check` said nothing — undo stops
only at what holds git up, which `check` says too; a debt in another
commodity paid at another cost left the difference on its account — the
payment books it as an exchange gain or loss; `$` was refused as a commodity.
Decided: postings are written as hledger writes them, `=` read too; a new
account's name holds no space or `;`; an account holds one commodity at a
time, a debt in another on an account of its own; reports show each account
in its own commodity and the company's; an invoice's period is hledger's;
every refusal says its rule in words; every command abo suggests is in
backticks and read by a test, and run where a regression test meets it;
outside any books, abo says so and looks no further.

## Backups, web and CLI runs of 2026-11-05: found and fixed

Section 7 (S32 to S36): two people in the browser, on a copy of the demo
books and on an empty directory, and one on the command line, fetching
the books through a download link. All finished; all three copies of the
books passed `abo check`. Fixed, each with a test:

- The download links' table ran past its box in a narrower window,
  hiding Revoke and Copy. Revoke sits beside Copy under each link, the
  columns are text that wraps (a date never splitting), and in a narrow
  box Creator, Made and Last used give way.
- Two copies gone apart was a dead end in the browser: shell commands for
  someone with no shell. The page lists the changes each holds that the
  other does not, says that whoever runs abo's server puts them together,
  and folds the commands away for them.
- `abo log` said who made a change only under `--json`: each line now
  says `by <name>`.
- A newer copy brought in said how many changes, not which: it names
  them. Opening books from a file landed on Books with no word: it is the
  Log, which says the history came with them.
- The upload sat in a box headed "The books, whole": Download and Bring
  the books up to date are boxes of their own, and the act is "brought
  in" throughout.
- A link's last day came filled in 90 days on, so a link nobody looked at
  would stop by itself: it starts blank, answering until revoked.
- Nothing said that an address gives the books away: Download links says
  so.

Reported and left as decided:
- Making and revoking links is not in the Log: links are outside the
  books, and the server's log records them.
- No abo command opens a fetched file: `git clone` does, as A8 says.
- The undo of person 7 was written as "Office", not the name they gave:
  the run's servers had `GIT_AUTHOR_NAME` set in their environment, which
  git puts first. Not abo's.

## Partners and agreements, second CLI and web runs of 2026-11-04: found and fixed

Section 6 again (S27 to S31), after schedules were taken out, the signed
copy was put first on the forms and the invoice template made optional.
Both agents finished; both copies of the books passed `abo check`, with no
file edited by hand. Fixed, each with a test:

- A payment without a bill named no one: cleaning paid from the bank left
  Clean & Co's page empty. An entry takes a partner and an agreement
  (**Book an entry**, `abo post --partner --agreement`), tagged as bills
  and invoices are, and listed on the partner's page and under **Entries
  about it** on the agreement's. With an agreement alone, its party is the
  partner. It is a link only: nothing falls due by it.
- A supplier's or an employee's agreement offered **Invoice ...** and
  **Invoices under it**: shown only for an agreement with an invoice
  template, or invoices under it. Employees are not offered **Invoice
  them**, nor listed under a bill's **From** or an invoice's **Partner**.
- An employee whose agreements all end reads **Employee until <day>**,
  saying they are listed as former from the day after.
- "End it otherwise than its terms say" reads **Terminate it, or replace it
  by another**, saying when to amend instead; **Replaced by** offers only
  active agreements with a shared party. `terminate` and `subsume` take
  `--until`, as `add` and `amend` do (`--on` still works).
- "no signed copy" names the version that lacks one.
- `abo agreement show` says its last day once and which version an invoice
  dated today starts from; CLI help no longer names the web's Issue again.
- `--signed` left out says the copy is dated `--from`.
- The partner page has **Book a bill** and **Book an entry**; a bill's
  issuer defaults to its partner; **Issue again** says which invoice it
  was filled in from; the duplicate-bill refusal links to the bill; the
  bill form's postings hint says to write the line crediting what is owed.
- N8's third message lacked a comma; the partner form says "Their tax
  number", as the invoice form does.
- Demo: the retainer's template line reads "Retainer"; Sam's salaries are
  entries about their agreement.

After the run, invoicing in arrears: an invoice under an agreement is
under the version in force on the day it is for, its period's first, not
its date; and it may be dated after the agreement's last day, its period
beginning by then. November's retainer, sent on 3 December, is under
November's terms, and new terms may begin on 1 December.

Reported and left as decided:
- A contract's terms (250 EUR a month) have no field: the signed copy holds
  them, and the model holds no schedule.
- October's cleaning booked in November: dating or accruing it is the
  bookkeeper's.
- Preview and Download "did nothing": a new tab and a download, which the
  agent's browser tool does not show.

## Partners and agreements, CLI and web runs of 2026-11-04: found and fixed

One agent on the CLI and one in the browser did section 6 of SCENARIOS.md
(S27 to S31). Both finished; both copies of the books passed `abo check`.
Fixed, each with a test:

- An agreement terminated or subsumed as of a day to come read as ended
  already: its status said "Terminated on" a day not yet come. It is active
  until its last day.
- The same bill went in twice as `OW-1042` and `ow-1042` (N8): supplier
  numbers now compare by their letters and digits, in lower case.
- The amend form started from the version in force today; it starts from
  the latest. A version not yet in force is marked.
- Amend, terminate and subsume were confirmed as instructions ("Amend the
  agreement"); they read "Amended", "Terminated", "Subsumed".
- **Issue again** copied a partner's address as typed text: it is left
  blank, so their details as they are now are printed.
- **Back** after adding a partner or an agreement led to the form just
  sent; Back never leads to a form.
- `abo file --help` spoke of bills alone; it names contracts too.
- `partner add --employee` was a bare flag and `edit --employee` took yes
  or no: both take either.
- The CLI had no Issue again: `abo invoice --like <number>`.
- `abo bills` has a partner column.
- Demo: Acme's tax number was the company's own; the retainer's template
  reference named a year.

After the run, schedules were taken out of agreements: an agreement is a
contract on record, with its signed copy and, if wanted, an invoice
template, and nothing falls due under it. The findings about periods, due
and paying a period went with them.

Reported and left as decided:
- Preview "showed nothing": it opens the PDF in a new tab, which the
  agent's browser tool closed.

## Fifth and sixth web runs of 2026-10-07: found and fixed

Agents again worked in the browser alone. The sixth run was clean by the
stop condition in SCENARIOS.md: everyone finished every scenario, no one got
stuck or misread a page, and every refusal said what to do instead. Fixed,
each with a test (tests/regressions.rs):

- Fifth run:
  - A cash count is of the whole box. Its page ticks every movement up to
    the count's date. The row once labelled **To clear** now reads "Per the
    count, less what is cleared". A refused statement or count says to tick
    what it shows.
  - A revert refused for a statement (N9) no longer also advises dating it
    after the statement (N7), since no date makes it allowed. Its advice on
    moving an expense to another period names `Liabilities:Accrued`.
  - **Log** takes a **Since** day, as `abo log --since` does.
  - A forgiven bill is written off to income, or against an expense the
    bill posts to and no other (N4). The Pay page names that expense.
- Sixth run: once a statement is recorded, Reconcile's balance field
  starts empty. It used to keep the figure, and **Show** for the cash box
  then offered the bank's closing balance as what was counted.

Reported and left as decided:
- The VAT default goes by tax numbers alone.
- No confirmation before what undo takes back.
- Nothing is changed while there is a change abo did not make, a mend
  included.
- Log entries are under the git user who made them ("abo demo" for the
  demo books).

## Fourth web run of 2026-10-07: found and fixed

Agents again worked in the browser alone. Fixed, each with a test
(abo-web's tests/web.rs `fourth_web_run`):

- A report refused because of a change made outside abo now gives, under
  **For whoever runs abo**, the same remedy as the notice: take it out
  (git checkout), or mend it and commit it. It no longer says "abo check
  says how each is mended".
- The companies list flags a company whose books hold problems or a change
  abo did not make, in plain words, with a link to the company.
- Write-off (B5): **To** leaves out `invoice.income` and every account an
  invoice was booked to. Its hint names an account such as Income:Forgiven
  to declare first, with a link to **Accounts and currencies**. N4 is
  unchanged. A bill's or an invoice's page has a **Write off** button next
  to **Pay**.
- A refused posting to an account that a debt is on (I-P3) says where to go
  instead, with links.
- Every list of accounts offered for postings shows only leaves (I-A2): the
  entry form, Pay, Reconcile, and a payment option's account.
- Correct (F5): the new invoice form is filled in as the cancelled invoice
  was given. A VAT rate or income account that came from the default is
  left blank. Its note starts "Replaces invoice N, cancelled by credit
  note M.", which can be edited.
- Words:
  - Books' tiles give accounts in full.
  - The **Short name** hint no longer mentions the command line.
  - Every period hint lists "last quarter" and "this year".
  - Reconcile says what it is for under its heading. Before an account is
    chosen, its amount and date labels fit both a statement and a count.
    When nothing is left to clear, it says "The books agree: ... in the
    books, as counted" (or "as the statement says").

## Third web run of 2026-10-07: found and fixed

Agents again worked in the browser alone. Fixed, each with a test
(abo-web's tests/web.rs `third_web_run`, tests/regressions.rs):

- Gaps left by the second run. The invoice form can now declare a missing
  currency or account, or add a currency's missing price, and then come
  back as it was left, as the entry and bill forms do. The Pay page needed
  none: it names only accounts that are already declared. A refusal keeps
  "abo check", `abo.toml` and other file names under **For whoever runs
  abo**; above it, the settings are "the company's settings".
- **Revert** takes a date (today unless one is given), as `abo revert
  --date` does.
- A PDF, JPEG, PNG or WebP that was cut short is refused, in the terminal
  too: it must end the way its kind of file ends. The bill form does not
  keep such a document for the next try.
- A VAT-registered company has to give the rate it charges, both on the
  terminal and in the form. A blank rate had charged 0% without saying so.
- Reconcile lists only the accounts money moves through. When a statement
  is taken out, its figures go with it.
- An invoice's page now words its VAT the same way however it is opened:
  the rate, why that rate, and at 0% the reason given. A corrected invoice
  keeps the reason, such as reverse charge.
- Words:
  - A cash box is counted. Reconcile says **Counted**, "the count", and
    "Count of ... recorded", and the advice for a difference covers cash
    over or short.
  - Payment terms have a label.
  - A company that charges no VAT has no tax-return boxes.
  - A bill's description is needed only to book it, not to file it.
  - A bill's page lists its payments and write-offs with their amounts.
  - The Log keeps the diff behind **Show the change to the files**.

## Second web run of 2026-10-07: found and fixed

Agents again worked in the browser alone. Fixed, each with a test
(abo-web's tests/web.rs `second_web_run`, tests/regressions.rs):

- A change made outside abo, or books that break a rule (F8), showed only on
  Books: every page of the company now says so at the top, says that its
  figures may be wrong, and says whether a report can still be made. A
  report that cannot be made says so in words, not hledger's.
- Forms dropped what was entered. A refused bill keeps its document, so it
  need not be chosen again, and names every problem at once. An account or
  currency not yet declared can be declared from the entry or bill form,
  which comes back as it was left (A2, B1). Reconcile keeps what was ticked.
- Reconcile (D1, F3): the take-out button names the statement's account, and the
  currency too when it is not the company's. Account and Currency are lists.
- Words: notices and the Log say what was done in a sentence, an Undo with
  what it took back; a bill is "bill N" and the supplier's number is "their
  number"; a write-off is not called a payment, and its hints say where
  to declare the account first; each VAT method has a single name, given
  with the word the terminal uses; the VAT hint on an invoice states the
  default in full; a payment option's id is its **Short name**.
- Payment terms can be changed from the company page (A3b).
- A company whose books cannot be read is listed by its name, with a link.
- An account's months: every month of the period is listed, nil ones too.
- Books' tiles group their figures by thousands, as the tables do.

## First web run of 2026-10-07: found and fixed

Agents worked through the workflows in the browser alone. Fixed, each with
a test (abo-web's tests/web.rs `first_web_run`, tests/regressions.rs):

- Missing against the terminal: closing a period (F6) and the tax return's
  boxes (E3) from the company page; filing a bill to book later (B2); an
  account's page by period, with each month's total.
- Said in the computer's words: refusals named rule codes and files, and
  the hint the terminal gives was missing; a change made outside abo, or
  problems in the books, showed git's text; an unreadable `abo.toml` a bare
  error. Now said in words, with what is technical folded under **For
  whoever runs abo**, and the hint chosen by the rule broken and the field
  it is about, never by its wording.
- Notices named commit hashes and doubled their verbs; the Log was newest
  first in commands, now oldest first in words (F1).
- **Correct** issued a credit note at one click; it asks first (F5).
- **File and book it** was two changes, and one Undo took back half (B2).
- The same supplier number, said to be another bill, was booked: it is
  that bill whatever is said (B3, N8; in the terminal too).
- The issued invoice did not say which VAT rate it took and why; reports
  took a bad period as an error page, now said on the page; Books valued
  holdings at a price, not at cost; the last booked showed by id, not
  date; PDFs downloaded without their number as their name; Reconcile's
  **Show** without an action was an error.
- Words: "Declarations" is **Accounts and currencies**; the company is in
  the sidebar; the VAT methods say what each means; the new-company form
  asks who keeps the books in plain words, folded, without git's.

## Short ninth CLI run of 2026-10-07: the two changes read as meant

Two agents, setting up and invoicing, to try the VAT default by tax numbers
and the hand edit's refusal. Both read as meant: each invoice said its rate
and why, and the refusal's diff and reason took the agent straight to `git
checkout`. Fixed, with a test: reports on books holding a change abo did
not make warned only of "a problem", where they now say what it is; the
derived-line message offered `abo tidy`, which a change not committed
holds up; `abo price` with none printed nothing.

## After the eighth run: the VAT default by tax numbers alone

The default VAT rate went by currency as well as tax numbers: a Polish
customer billed in USD got none, a Swiss one billed in EUR the full rate,
the same customer two ways by currency alone. Now tax numbers alone decide
(none when both name countries and they differ, the configured rate
otherwise), and every invoice and preview says the rate it took and why.

## After the eighth run: a hand edit's refusal says what and why

What the agents ranked first in the eighth run was a rule kept: while the
books' files hold a change abo did not make, abo runs no command, not even
the one that would mend what the change broke. Kept, strict; its messages
were not good enough, and now are: the refusal shows the change itself,
line by line, what it breaks, why abo runs nothing while it is there (its
commit would take the change in as abo's own), and the two ways out; `abo
check` says the same first; `abo --help` and `abo check --help` state the
rule.

## Eighth CLI run of 2026-10-07: clean but for decisions taken

Every scenario done; every refusal met said what to do next; every hand
edit caught, with its file and line; output held to ASCII. What the agents
ranked first was what was decided: `abo account add` refused while a change
abo did not make is there (F8), and the VAT default by currency where no
tax number names a country. Fixed, each with a test under "the eighth CLI
run": `abo vat` needs its period, a return for all time never being filed;
the warning that the rate took no account of where the customer is showed
with a rate given; `bills`, `invoices` and `entries` did not warn of
problems the books hold; a bill's number was cut off with its description,
and now has a column of its own; `abo bill --help`'s example named an
account fresh books lack.

## Seventh CLI run of 2026-10-07: found and fixed

Every scenario done; no agent stuck for more than about two minutes; every
refusal met said what to do next; output held to ASCII. Fixed, each with a
test under "the seventh CLI run": `bal` and `reg` refused `-p ytd`, which
`pl` and `vat` take; `abo bill --help` read as though abo wrote the debt's
posting, and its refusal gave no posting to add; reports on broken books
did not point to `abo check`; the hint for splitting an account showed on a
booking; an invoice named its VAT rate only in its PDF, and a customer of a
country, invoiced by a company whose tax number names none, got the
company's rate unsaid; `record` did not repeat what the statement says.

Open, as before: a bill has no number of the supplier's and no due date.
Not abo's to fix: the demo's tax number names no country, so its VAT
default cannot tell a customer abroad; a VAT return without a box for the
VAT payable is the configuration's.

## Sixth CLI run of 2026-10-07: found and fixed

Every scenario was done; no agent was stuck for more than about a minute.
Found and fixed, each with a test under "the sixth CLI run": a hand edit of
an invoice's derived postings, committed, was written back inside the next
booking's commit, unsaid — text not as abo writes it now holds every change
up until `abo tidy`, and `check` says the line is derived; a document named
by the path of its own file was "not filed"; plain `abo bal` came out short
of nil, what is owed in USD not at its cost — `bal` and `reg` are at cost
unless told; the N9 hint named an account the books lacked; `undo` still
offered to commit what breaks the books; splitting an account in use said
no way round; a crypto option's wallet was `--address`, now `--wallet`.

Open, for a decision: a bill has no number of the supplier's and no due
date.

## Fourth and fifth CLI runs of 2026-10-07: found and fixed

The fourth run, after the decisions of the third (ids given once, no undo of
an issued invoice, dated headings, defaults shown, N8 within a week, N9,
`ytd`, `--income`), was stuck nowhere but over a hand edit; its findings
were decided (F8, VAT abroad, a bill written back to its expense, preview,
a VAT company's empty return) and made. The fifth, on those, found: an
entry booked on top of one that does not balance, once that was committed,
went ahead with a warning — now nothing is added to books that break a rule
but what mends one (MODEL.md §8); a change not committed that breaks the
books was answered "commit them yourself" first — now only taken out, or
mended first; `TAX-123` read as a tax number of country TA, so a customer
with any tax number went without VAT — now only a country's code followed
by a digit (or `ATU`, `CHE`) names one; reconcile, record and unrecord took
`Assets:Bank` whatever the bank's option pays into; a refused removal said
to declare the account; an unbalanced entry did not say by how much; `ytd`
headed a report as "ytd"; an entry without an id was "the tags [] say no
kind of entry". Each has a test under "the fifth run".

## Third CLI run of 2026-10-07: found and fixed

Not clean, though no agent was stuck for long but over a hand edit, and
what remains is mostly for a decision rather than a fix. Fixed, each with a
test under "the second CLI run": `abo check`, for a hand edit not committed,
still gave the abo command that the edit then held up, and the refusal's
"commit them" led to committing broken books. The advice now follows from
what the edit breaks: if nothing, `abo tidy` takes it in; if something, it
is taken out with `git checkout`, or mended by hand. Also: the files an
unreadable file's message names, `today` as a date, the help of
`payment-options edit` and `remove`, an option's account declared with it as
its help now says, N8 writing an amount to its places.

Open, for a decision: a bill booked twice a few days apart is not caught
(N8 is the same day); an entry's id is taken again after an undo; an issued
invoice taken back by undo gives its number up again; a reversal dated today
of what moved money leaves the bank with a movement no statement will show;
a period's heading names no dates; reverse-charge sales share an income
account with the rest.

## Second CLI run of 2026-10-07: found and fixed

The same four scenarios' agents, afresh, on the fixes of the first. Not
clean: three of four went round in a loop over a hand edit. Each fault has
a test under "the second CLI run, 2026-10-07". Output held to ASCII.

| Workflow | Found, fixed |
|---|---|
| (S26) | `abo check` said to declare an account; the hand edit not committed then refused that, naming no way out. The refusal now gives the git commands that commit or take out the edit. A change made on books holding a problem went ahead silently; it now warns that they hold problems. `tidy` wrote back a hand edit of an invoice's derived postings and said "Nothing to tidy"; it now says what it wrote back, and why. An unreadable file now says how to mend it |
| B3 | The same bill split otherwise among expenses got past N8, which now compares what is owed, not every posting |
| E2 | The balance sheet showed what is owed in USD in USD, beside hledger's conversion accounts; it is now at cost, in the company's currency |
| B5 | A debt written off showed as settled; now "written off" |
| B4, F2, D1 | pay, write-off and revert said "Booked entry N" and not the amount; undo said only "Took back the last change"; unrecord named no statement. Each now says what it did |
| E1 | A loss was "Profit for the period" below nought; `pl` and `vat` took no `-p` |
| A3 | A command run in a data directory named none of the companies there |
| B3 | Filing a document twice did not say which bill it is the document of |

Not abo's: messages init printed after the next question came from the run's
own wrapper, which showed what abo wrote to stdout before what it wrote to
stderr. Left as they are: a period's heading says `last quarter` without its
dates; entry ids follow from their place (see below); a reverse-charge sale
is booked to the same income account as any other.

## CLI run of 2026-10-07: found and fixed

The first run of SCENARIOS.md, the command line alone: four fresh agents
with a shell, the books and no source, judged on the books afterwards. Not
clean: each got stuck somewhere. Each fault has a test in
`tests/regressions.rs`, under "the CLI run of 2026-10-07". Its output held
to ASCII throughout.

| Workflow | Found, fixed |
|---|---|
| C1, C3, E1, E2 | An invoice in USD was booked in USD, so profit and loss and the balance sheet came out in two currencies while the tax return converted. Income and expenses are now in the company's currency (I-E4), an invoice in another commodity always priced, and booked at that price |
| D1, F7 | A reversal dated back to May went under two recorded statements and took the assertion off the first; nothing is now booked on or before a statement of its account (N7) |
| B3 | The same bill, without its document, was booked twice without a word; now only with `--again` (N8) |
| F6 | The refusal to move a closing date back said the books "stay closed", where undo reopens them while it is the last change; it now says so |
| (S26) | Hand edits: `abo tidy` committed an entry that did not balance and called it tidied; declaring an account in use was refused for the very problem it mended; a report blamed its period, or showed hledger's command line; `abo check` named no line, abo.toml's error no line; a canonical hand edit was "nothing to tidy" while every change stayed refused for it |
| B2, B4 | No CLI list of bills, their ids and what is open, nor of documents filed and not booked: `abo bills` |
| F1, F7 | No command showed an entry's id: `abo entries`; no day to start the log from: `abo log --since` |
| A1 | Without a terminal, init printed only its questions of several lines |
| A4 | A crypto option's default account was refused as undeclared; an option's account is now declared with it. `--detail` is `--details`, as abo.toml has it, and init's `--payment` takes a list of lines |
| C1 | `--to` took `\n` within one argument; now a line each, as `--address` |
| D2 | `abo reconcile` never showed the book balance |
| (all) | Refusals said what was wrong and not what to type: they now end with the command or flag that puts it right; paying a settled bill said "the amount must be above nought". Help: closing a period, write-off's account, price, record and unrecord's arguments, the options bal and reg pass on, a report's default period |

Left as they are: an entry's id is its place among the entries, so an
undone entry's id is the next one's (MODEL.md §2.1: only appended, undo
removes the last); `reg --json` is hledger's JSON, not abo's.

## Verified: 2026-10-04

A fifth run, after the CLI and the web moved onto the model: four fresh agents,
working from this file as before. Each fault found has a test in
`tests/regressions.rs`, under "the workflow run of 2026-10-04".

| Workflow | Fifth run |
|---|---|
| A3b, B1, B3, B4, B5, C2, C3, D1, D2, E1, E3, F3, F5, F7 | Verified |
| A1, F1, F2 | Failed, fixed: the Log showed a command unquoted, and one typed in a terminal without the defaults it took, so neither typed back to the same change; it showed `bills/index` as binary; an Undo button left on screen took back a change made since in a terminal |
| A2, A3, A4, F6 | Failed, fixed: a refused removal said "is not declared"; `abo demo --dir` was ignored, every demo sharing one directory; the help said an added option prints last. Written down: an unchanged option changes nothing, as the company form; a comment in `abo.toml` is a hand edit; Undo takes back a closing date while it is the last change |
| B2, F4 | Failed, fixed: `abo bill` crashed on a document not filed, and took a date other than its document's; `abo file` filed into a closed period; a document uploaded later was named after the description; a reverted bill's document was offered for Delete, and Delete refused it |
| C1, G1 | Failed, fixed: a VAT rate so small its VAT rounds to nought got past the reason 0% needs; I-I1 said only "not one abo could have issued"; a stray brace left most of the stylesheet to phone width alone, so notices never faded on a desktop |
| E2, E4 | Failed, fixed: an exchange booked at cost left the balance sheet short of nil; a VAT box's query could be an hledger option writing a file; `--pdf` could write over a filed document |

## Verified: 2026-10-01

Run four times that day, by four fresh agents each time, each with its own copy of
the demo books and its own server, typst installed, working from this file
and not the source: setting up (A, F6); booking, reconciling and reports
(B1–B3, D, E); invoicing and corrections (C1, C3, F5, F7, G1); bills,
settling, the Log and undo (B4–B6, C2, F1–F4). Every fault of the first run
held fixed in the second, and of the 40-odd fixed after the second all but
three held in the third, those three having been fixed too narrowly. What the
third found was fixed the same day, with a test for each in
`tests/regressions.rs`, under rules 3, and not yet verified again.

The fourth run found that fixing each fault where it showed had stopped
converging: tags typed by hand got past every check made for one tag alone,
undo was checked for bills but not invoices, invisible characters slipped a
list kept by hand. Under rules 4, abo's own tags are reserved to the commands
that write them, a payment pays one bill or invoice, an undo may leave no new
problem anywhere in the books, characters are refused by their Unicode
category, and hledger reads no config and takes only listed options.

| Workflow | Fourth run |
|---|---|
| A2, B1–B3, C3, E1–E3, F1, F3, F6, F7 | Verified |
| B4, B5, B6, C2, F2, F4 | Failed, fixed: a hand-typed `reverses:`, `credits:` or `invoice:` was taken — reversing twice, cancelling any invoice, duplicating a number; a `?` bill could be settled for 0.01, and an invoice overpaid or paid in another commodity; an undo could settle an invoice twice, bring back a credit note without its invoice, or leave a reversal taking back what is not there; an undo of an undo, an entry booked above it since, failed with hledger's error |
| A1, A3, A3b, A4 | Failed, fixed: flags to init, and a label, were not trimmed; saving an option unchanged in the browser added the company as holder; more invisible characters slipped through; a data directory served `-lead` and listed `Odd_Name`; `abo.toml` could hold an IBAN, id, name or VAT account no command would take; a value of `ABO_RULES` naming no rules said nothing, and pages never said older rules applied |
| D1, D2, E4 | Failed, fixed: a recorded balance was still written as typed; showing figures took dates recording refused; `abo bal` read other files, by `@args`, `--conf` or a `hledger.conf` above the books, and wrote them with `-o` |
| C1, G1 | Failed, fixed: a huge due period crashed abo; numbering stopped at 9999; the Log could not be read at phone width, and a bill page with a long path scrolled sideways |

| Workflow | Third run |
|---|---|
| A2, A3, B3, B5, C1, C2, C3, D1, D2, E1–E4, F1, F3, F4, F6, F7 | Verified |
| B4, B6, F2 | Failed, fixed: an undo or a revert could leave a bill paid more than it owes, or shown settled with money still owed, while Bills showed nothing open; a `takes-back:` typed by hand counted as a reversal's, so a bill could be cancelled under its payment and an invoice settled twice; a part paying all a `?` bill owed was taken |
| B1, B2 | Failed, fixed: `abo file` and `abo invoice` compared a date as text before reading it — `2026-1-5` was filed in a closed period, `26-9-1` as the year 0026; the browser's File and book filed the document and then refused the booking, over a hand edit in the year file; `100.000 EUR` was written and reported as typed, and a recorded balance too |
| F5 | Failed, fixed: Correct forgot where the invoice asked to be paid and the places it was stated to; the form now has Places |
| G1 | Failed, fixed: at phone width the invoice list hid each invoice's date and due date |
| A1, A3b, A4 | Failed, fixed: an answer of spaces was taken from flags; a bad line in an address hid every other problem in the form; an edit answered as it stood still changed the holder; `abo.toml` could send money to an account that is no asset; `credit --note` and a few rare invisible characters slipped through |
| (in passing) | Fixed: Pay pages took money in another commodity than the bill's or invoice's; a negative due period, and a reversal dated after today, were taken; an undo held up by a hand edit blamed "something since"; a company form missing a field cleared it; `abo bal -f` read another file. The tests' servers now bind a port the system picks, and each run clears away the books of runs gone before |

| Workflow | Second run |
|---|---|
| A1, A2, A3, B1–B3, B5, C1, C2, C3, E1–E4, F1, F3, F5, F6, F7, G1 | Verified |
| A3b, A4 | Failed, fixed: `abo company` and `payment-options add` with flags took control characters; a cash option without lines was taken; money could arrive in an expense or income account. Also: init took VAT accounts of the wrong kind |
| B4, F2 | Failed, fixed: an undo could leave a bill part paid and cancelled, or paid and not booked; a payment of a bill whose open amount is `?` could be any amount; a `pays:` of all that was open left a bill that could never be settled |
| B6 | Failed, fixed: an invoice could be settled or paid before its own date |
| D1, D2 | Failed, fixed: a statement recorded could be recorded again, unasserted, at another balance; the browser's clear took an undeclared or other commodity, a balance that is no number, and any action |
| F4 | Failed, fixed: the undo of an undone Upload was refused, for the payment the upload had moved |
| (found writing a test) | Fixed: an undo checked the books before putting back a year file's `include`, so an entry it put back in another year went unchecked — a payment of a bill no longer booked among them |
| (thought of, then tested) | Fixed: a link or key made before another entry of the same day was booked above it reached that other entry — keys now carry a fingerprint of their entry; a commit swept up whatever else was staged; an invoice could be dated ahead, holding every later one back; an invoice below the last numbered could be undone, leaving a gap; zero-width and right-to-left characters were taken in text; one company's form token was taken as sent in another's; `abo settle --by` took a reversed payment, or one dated before the invoice; a document could be filed for a booking in a closed period, rewriting its tags; an asset declared in lower case was not offered to pay from; a description could make the Log take a commit for undone; a key could reach a twin entry that differed only in its tags; one inconsistency made by hand refused every later undo; an `abo` at a terminal and the server could write the books at once, colliding on git's index — the books are now held for one change at a time; a clearing could be undone under a statement recorded since; `abo.toml` edited by hand was not checked (a payment id twice, a receivable that is no asset, an account not declared); abo wrote into a year file holding someone else's uncommitted change; a log taken under laxer rules could not be replayed — each line now names its rules, and a replay takes it under them, and abo says so whenever it checks by older ones; a page read while a terminal's abo was mid-change could show what was never booked — it now waits for the change; line and paragraph separators and a few other invisible characters were still taken; a stale link's page did not say what to do |
| (in passing) | Fixed: an invoice line without a description; a nought total refused in the wrong words; a credit note of an invoice paid on the spot shown positive, its VAT as `-0`; `abo post` and recorded statements echoing amounts as typed; `reconcile --help` saying `--record` always asserts |

Known then, not fixed, and each since put right, with a test in
`tests/regressions.rs` unless said: a page of something the books do not have
(an account, an agreement, a document asked for by name) answered 200, now
404, and a direct POST missing a field gets the page, 422; at 0% a BTC invoice
says of VAT what a EUR one does; a unit price is stated to its commodity's
places, finer only where it is (`src/invoice.rs`); two payment options do not
pay to one IBAN, or one wallet (I-C2); a month or a day not there, `2026-13`
or `2026-02-30`, is no period, in `abo balance` and `register` too; a period
open at an end, `from 2026-03-01`, says no day there, where it said its
first, and the account page took it for that day alone; the Log offers Undo only where undo would
take it, the two asking one function; a typst error reaches the terminal one
to a line, in ASCII. Not a fault: a reversal can be reverted, which puts back
what it reversed (MODEL.md §2.4), and so can an opening balance, an entry
like any other.
