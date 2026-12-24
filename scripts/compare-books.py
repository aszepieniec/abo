#!/usr/bin/env python3
"""Compare books brought into abo with the hledger journal they came from.

    scripts/compare-books.py OLD NEW [--alias OLD=NEW]... [--partner OLD=ID]... [--currency C]

OLD is an hledger journal. NEW is abo's books, a directory holding abo.toml,
or another hledger journal. Both are read by hledger, as it reads them.

The balance of an account in a commodity at a month end is the sum of the
quantities of that commodity posted to the account up to and including that
day. An account `A:C` in NEW, where C is a commodity NEW uses, is counted as
`A` (MODEL.md §2.2). Each `--alias OLD=NEW` is passed to hledger as it
reads OLD, one for each account renamed in NEW, and renames the accounts
under it too: `--alias Assets:Receivables:Acme=Assets:Receivable`.
hledger applies them in the order given, each to the name the ones before
it made, so the longer of two that overlap comes first.

Each `--partner OLD=ID` names an account in OLD that holds what one partner
owes or is owed, `Assets:Receivables:Acme=acme`, ID the partner's id in NEW.
What a partner's accounts hold in OLD is the balance of the postings to
the OLDs given that ID and the accounts under them, each posting once: two
accounts of one partner, `Assets:Receivables:Acme` and `Assets:Receivables:Acme Ltd`,
are summed. What they hold in NEW is the balance of the postings of the
partner's entries to the accounts the aliases rename those OLDs to, and
the accounts under them, each posting once. A partner's entries are those
whose `partner:` tag names them, and the payments, credit notes and
reversals of those (MODEL.md §2.7). The two are compared as an account of
its own, `OLD (partner ID)`, its OLDs joined by ` + `, at every month end
as the others are; and, for each month, by what is debited to it in the
month, the sum of the quantities above nought posted to it, and what is
credited, the sum of those below nought, so that a debt opened and settled
between two month ends is compared too. The day's gross of a partner's
account in a commodity is two sums: what is debited to it that day, and
what is credited. A pair of NEW is a bill or an invoice, an entry with an
`id:` tag, with its payments, the entries whose `pays:` tag names that id,
dated on its own date: a debt paid when it came. A pair netted counts as
one posting of the sum of its postings to the account, or none where it
is nought; so netting a pair takes from both sides of the day's gross the
less of its debits and its credits. Of each partner, day and commodity,
the books agree where OLD's gross equals NEW's with the pairs of some set
netted, the empty set or all of them included: OLD's postings that day
then count in both. Where they do not, each book's postings count as
they are, none netted, so that a pair both books hold counts alike in
both and what differs is the day's difference itself.
So the old books may settle a day's debts with postings of other sizes,
one payment for two invoices or two for one; a bill paid when it came,
which abo books as the bill and its payment through the payable and the
old books straight to the expense, is not said on a day whose other
postings agree, and on a day that differs is among the postings NEW
counts; and a debt booked to the wrong partner
and settled the day it was booked is said, as the other partner's
account in OLD holds postings NEW does not. A NEW without `id:` and
`pays:` tags, a journal abo did not write, has no pairs: each of its
postings counts as it is. An OLD that no posting of OLD is in and no declaration hledger
reads in OLD names, its included files' too, or an ID no partner of NEW
has, is an error: the partners of abo's books are those partners.toml
declares, of a journal those its `partner:` tags name.

For every month end from the first entry of either to the last, the script
prints each account and commodity whose balance in OLD and NEW differ, and
the difference; and each partner's account and commodity whose debits or
credits in the month to it differ. A commodity's smallest unit is 10^-n, n the most digits
after the point its amounts are written with in either books: 0.01 for
`1000.00 EUR`, 0.1 for `0.5 BTC`. A difference smaller than it is marked
rounding. Then, apart, each balance's
value in the company's currency at cost, where the two differ: the quantity
itself in that currency, else its cost where every posting gives one. An
account with a posting in another commodity that gives no cost, as abo books
a debt paid in its own commodity, has no value here: such accounts are
listed once, at the end, and `abo bs` gives their value.

The exit status is 1 if any difference is at least the commodity's smallest
unit, and 0 otherwise. A difference of value alone does not set it: the
procedure in IMPORT.md expects some, and has each explained.

    scripts/compare-books.py --self-test

runs the script's own check.
"""

import argparse
import calendar
import contextlib
import io
import json
import subprocess
import sys
import tempfile
import tomllib
from collections import defaultdict
from datetime import date
from decimal import Decimal
from pathlib import Path


def dec(q):
    return Decimal(q["decimalMantissa"]).scaleb(-q["decimalPlaces"])


def read(journal, aliases=()):
    """hledger's reading: (date, account, commodity, quantity, cost in each commodity or None) per posting, each commodity's places, the most digits after the point it is written with, and per posting the partner of its entry or None, and its entry's (date, `id:`, `pays:`), each None where there is none."""
    args = ["hledger", "-f", str(journal), "print", "-O", "json"]
    for a in aliases:
        args += ["--alias", a]
    out = subprocess.run(args, capture_output=True, text=True)
    if out.returncode:
        sys.exit(f"hledger cannot read {journal}:\n{out.stderr}")
    postings, places, who, links = [], {}, [], []
    entries = json.loads(out.stdout)
    tags = [dict(t["ttags"]) for t in entries]
    by_id = {g["id"]: g for g in tags if "id" in g}

    def partner(g):
        seen = []
        while "partner" not in g and g not in seen:
            seen.append(g)
            named = next((g[k] for k in ("pays", "credits", "reverses") if k in g), None)
            g = by_id.get(named, {})
        return g.get("partner")

    for t, g in zip(entries, tags):
        for p in t["tpostings"]:
            day = date.fromisoformat(p["pdate"] or t["tdate"])
            for a in p["pamount"]:
                q, c = dec(a["aquantity"]), a["acommodity"]
                places[c] = max(places.get(c, 0), a["aquantity"]["decimalPlaces"])
                cost = None
                if a["acost"]:
                    k = a["acost"]["contents"]
                    v = dec(k["aquantity"])
                    v = abs(v * q) if a["acost"]["tag"] == "UnitCost" else abs(v)
                    cost = (k["acommodity"], v.copy_sign(q))
                postings.append((day, p["paccount"], c, q, cost))
                who.append(partner(g))
                links.append((date.fromisoformat(t["tdate"]), g.get("id"), g.get("pays")))
    return postings, places, who, links


def declared_accounts(journal):
    """The accounts hledger reads declared in `journal`, and in the files it includes."""
    out = subprocess.run(["hledger", "-f", str(journal), "accounts", "--declared"], capture_output=True, text=True)
    if out.returncode:
        sys.exit(f"hledger cannot read {journal}:\n{out.stderr}")
    return set(out.stdout.split())


def renamed(accounts, aliases):
    """Each account as hledger's aliases rename it."""
    if not accounts:
        return []
    text = "".join(f"2000-01-01\n    {a}  0\n" for a in accounts)
    args = ["hledger", "-f", "-", "print", "-O", "json"]
    for a in aliases:
        args += ["--alias", a]
    out = subprocess.run(args, input=text, capture_output=True, text=True)
    if out.returncode:
        sys.exit(f"hledger cannot read the --partner accounts:\n{out.stderr}")
    return [t["tpostings"][0]["paccount"] for t in json.loads(out.stdout)]


def under(acct, top):
    return acct == top or acct.startswith(top + ":")


def owed(old, new, who, links, partners, renames):
    """For each partner ID of `--partner OLD=ID`, the postings of old to its OLD accounts, all of them summed, and of ID's entries in new to what those are renamed to, as one account `OLD (partner ID)`, its OLDs joined by ` + `; and, for what is debited and credited, of each day and commodity old's postings in both where old's debits and credits are new's with some of its pairs netted, a debt and its payments dated on its own date, and each book's postings as they are where not."""
    # The debts new pays on their own date: a bill or invoice paid when it came.
    dated = {i: day for day, i, _ in links if i}
    at_once = {d for day, _, d in links if d and dated.get(d) == day}
    accounts = defaultdict(list)
    for (acct, pid), to in zip(partners, renames):
        accounts[pid].append((acct, to))
    o, n, of, nf = [], [], [], []
    for pid, named in accounts.items():
        label = " + ".join(dict.fromkeys(a for a, _ in named)) + f" (partner {pid})"
        mine = defaultdict(list)
        for day, a, c, q, cost in old:
            if any(under(a, acct) for acct, _ in named):
                o.append((day, label, c, q, cost))
                mine[(day, c)].append((day, label, c, q, cost))
        theirs, pairs = defaultdict(list), defaultdict(lambda: defaultdict(list))
        for (day, a, c, q, cost), w, (on, i, d) in zip(new, who, links):
            if w == pid and any(under(a, to) for _, to in named):
                n.append((day, label, c, q, cost))
                theirs[(day, c)].append((day, label, c, q, cost))
                debt = d if d in at_once and dated[d] == on else i if i in at_once else None
                if debt:
                    pairs[(day, c)][debt].append(q)
        gross = lambda ps: (sum((p[3] for p in ps if p[3] > 0), Decimal(0)), sum((p[3] for p in ps if p[3] < 0), Decimal(0)))
        for key in sorted(set(mine) | set(theirs)):
            (od, oc), (nd, nc) = gross(mine[key]), gross(theirs[key])
            # A pair netted takes as much off new's debits as off its
            # credits: the less of its debits and its credits.
            can = {Decimal(0)}
            for qs in pairs[key].values():
                r = min(sum((q for q in qs if q > 0), Decimal(0)), -sum((q for q in qs if q < 0), Decimal(0)))
                can |= {x + r for x in can}
            agree = nd - od == oc - nc and nd - od in can
            of += mine[key]
            nf += mine[key] if agree else theirs[key]
    return o, n, of, nf


def unsplit(postings, commodities):
    """`A:C` counted as `A`, C a commodity."""
    out = []
    for day, acct, c, q, cost in postings:
        head, _, last = acct.rpartition(":")
        out.append((day, head if head and last in commodities else acct, c, q, cost))
    return out


def month_ends(first, last):
    y, m = first.year, first.month
    while (y, m) <= (last.year, last.month):
        yield date(y, m, calendar.monthrange(y, m)[1])
        y, m = (y + 1, 1) if m == 12 else (y, m + 1)


def balances(postings, currency, ends):
    """At each month end: {(account, commodity): quantity} and {account: value in currency, or None}."""
    postings = sorted(postings, key=lambda p: p[0])
    qty, val, out, i = defaultdict(Decimal), defaultdict(Decimal), [], 0
    for end in ends:
        while i < len(postings) and postings[i][0] <= end:
            _, acct, c, q, cost = postings[i]
            qty[(acct, c)] += q
            if val[acct] is not None:
                if c == currency:
                    val[acct] += q
                elif cost and cost[0] == currency:
                    val[acct] += cost[1]
                else:
                    val[acct] = None
            i += 1
        out.append((end, dict(qty), dict(val)))
    return out


def moved(postings, accounts, ends):
    """In each month, to each end: {(account, commodity, side): quantity}, side `debited` the sum of the quantities above nought posted to the account in the month, `credited` of those below, of the accounts given."""
    out = []
    for i, end in enumerate(ends):
        start = ends[i - 1] if i else date.min
        sums = defaultdict(Decimal)
        for day, acct, c, q, _ in postings:
            if acct in accounts and start < day <= end and q:
                sums[(acct, c, "debited" if q > 0 else "credited")] += q
        out.append(dict(sums))
    return out


def compare(old, new, currency, places, partners=(), flows=None):
    """Lines to print, and whether any difference is at least a smallest unit. Of each account in `partners`, also what is debited and credited in each month, of `flows`, old's and new's postings as `owed` gives them, where given."""
    days = [p[0] for p in old + new]
    ends = list(month_ends(min(days), max(days)))
    lines, failed = [], False
    both = list(zip(balances(old, currency, ends), balances(new, currency, ends)))
    of, nf = flows or (old, new)
    flows = list(zip(moved(of, partners, ends), moved(nf, partners, ends)))
    for ((end, oq, _), (_, nq, _)), (of, nf) in zip(both, flows):
        for key in sorted(set(oq) | set(nq)):
            d = nq.get(key, Decimal(0)) - oq.get(key, Decimal(0))
            if d:
                unit = Decimal(1).scaleb(-places.get(key[1], 0))
                rounding = abs(d) < unit
                failed |= not rounding
                lines.append(f"{end} {key[0]} {key[1]}: OLD {oq.get(key, 0)}, NEW {nq.get(key, 0)}, difference {d}" + (" (rounding)" if rounding else ""))
        for key in sorted(set(of) | set(nf)):
            d = nf.get(key, Decimal(0)) - of.get(key, Decimal(0))
            if d:
                unit = Decimal(1).scaleb(-places.get(key[1], 0))
                rounding = abs(d) < unit
                failed |= not rounding
                lines.append(f"{end} {key[0]} {key[1]} {key[2]} in the month: OLD {of.get(key, 0)}, NEW {nf.get(key, 0)}, difference {d}" + (" (rounding)" if rounding else ""))
    unit = Decimal(1).scaleb(-places.get(currency, 2))
    unknown = {"OLD": set(), "NEW": set()}
    for (end, _, ov), (_, _, nv) in both:
        for acct in sorted(set(ov) | set(nv)):
            o, n = ov.get(acct, Decimal(0)), nv.get(acct, Decimal(0))
            if o is None or n is None:
                for side, v in (("OLD", o), ("NEW", n)):
                    if v is None:
                        unknown[side].add(acct)
            elif abs(n - o) >= unit:
                lines.append(f"value {end} {acct}: OLD {o} {currency}, NEW {n} {currency}")
    for side, accts in unknown.items():
        if accts:
            lines.append(f"value not known in {side}, a posting in another commodity having no cost: " + ", ".join(sorted(accts)))
    return lines, failed


def main(argv):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("old")
    ap.add_argument("new")
    ap.add_argument("--alias", action="append", default=[])
    ap.add_argument("--partner", action="append", default=[])
    ap.add_argument("--currency", help="the company's; read from NEW's abo.toml when NEW is abo's books")
    a = ap.parse_args(argv)
    for x in a.alias:
        if "=" not in x:
            sys.exit(f"--alias {x}: not OLD=NEW, an account in OLD and its name in NEW")
    partners = []
    for x in a.partner:
        if "=" not in x:
            sys.exit(f"--partner {x}: not OLD=ID, an account in OLD and the id of the partner whose it is in NEW")
        partners.append(tuple(x.split("=", 1)))
    new = Path(a.new)
    currency = a.currency
    declared = None
    if new.is_dir():
        if not (new / "abo.toml").is_file():
            sys.exit(f"{new}: a directory without abo.toml; NEW is abo's books, the directory holding abo.toml, or an hledger journal")
        try:
            currency = currency or tomllib.loads((new / "abo.toml").read_text())["company"]["currency"]
        except (tomllib.TOMLDecodeError, KeyError, TypeError) as e:
            sys.exit(f"{new / 'abo.toml'}: no company.currency read from it ({e}); give --currency")
        declared = new / "partners.toml"
        new = new / "journal" / "main.journal"
    if not currency:
        sys.exit("--currency is needed when NEW is a journal")
    old_p, old_places, _, _ = read(a.old, a.alias)
    new_p, new_places, who, links = read(new)
    unaliased = read(a.old)[0] if partners else []
    named = declared_accounts(a.old) if partners else set()
    # The partners abo's books declare; of a journal, those its entries name.
    ids = set(who) - {None}
    if declared and declared.is_file():
        try:
            ids = set(tomllib.loads(declared.read_text()).get("partner", {}))
        except tomllib.TOMLDecodeError as e:
            sys.exit(f"{declared}: not read ({e})")
    for acct, pid in partners:
        if not any(under(p[1], acct) for p in unaliased) and not any(under(x, acct) for x in named):
            sys.exit(f"--partner {acct}={pid}: {acct} is in no posting or declaration of {a.old}")
        if pid not in ids:
            sys.exit(f"--partner {acct}={pid}: {pid} is no partner of {a.new}")
    commodities = set(new_places)
    places = {c: max(old_places.get(c, 0), new_places.get(c, 0)) for c in old_places.keys() | new_places.keys()}
    old_p, new_p = unsplit(old_p, commodities), unsplit(new_p, commodities)
    flows = None
    if partners:
        o, n, of, nf = owed(unaliased, new_p, who, links, partners, renamed([p[0] for p in partners], a.alias))
        old_p, new_p = old_p + o, new_p + n
        flows = (of, nf)
    labels = {p[1] for p in flows[0] + flows[1]} if flows else set()
    lines, failed = compare(old_p, new_p, currency, places, labels, flows)
    print("\n".join(lines) if lines else "The books agree at every month end.")
    return 1 if failed else 0


def self_test():
    old = """2026-01-05 a
    Assets:Bank  100.004 EUR
    Equity:Capital
2026-02-10 b
    Assets:Wallet  10 USD @@ 9.00 EUR
    Assets:Bank
2026-03-01 c
    Assets:Receivables:Acme  5 USD @ 0.9 EUR
    Income:Sales
2026-03-02 d
    Assets:Savings  10 USD @@ 9.00 EUR
    Assets:Wallet  -10 USD @@ 9.00 EUR
2026-03-03 e
    Assets:Gift  1 USD
    Income:Other  -1 USD
2026-03-04 f
    Assets:Coins  0.5 BTC
    Equity:Capital
"""
    new = """commodity 1000.00 EUR
commodity 1000.00 USD
2026-01-05 a
    Assets:Bank  100.00 EUR
    Equity:Capital
2026-02-10 b
    Assets:Wallet:USD  10.00 USD @@ 9.00 EUR
    Assets:Bank
2026-03-01 c
    Assets:Receivable  5.00 USD @@ 4.50 EUR
    Income:Sales
2026-03-02 d
    Assets:Savings  10.00 USD @@ 9.10 EUR
    Assets:Wallet:USD  -10.00 USD @@ 9.10 EUR
2026-03-03 e
    Assets:Gift  1.00 USD
    Income:Other  -1.00 USD
"""
    with tempfile.TemporaryDirectory() as d:
        (Path(d) / "old.journal").write_text(old)
        (Path(d) / "new.journal").write_text(new)
        alias = "Assets:Receivables:Acme=Assets:Receivable"
        # 0.5 BTC, which NEW lacks, differs by 5 of its smallest unit, 0.1
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            status = main([str(Path(d) / "old.journal"), str(Path(d) / "new.journal"), "--currency", "EUR", "--alias", alias])
        assert status == 1 and "2026-03-31 Assets:Coins BTC: OLD 0.5, NEW 0, difference -0.5\n" in out.getvalue(), out.getvalue()
        # what each partner owes: an invoice of Globex's booked to Initech,
        # in abo's books, which declare both
        books = Path(d) / "books"
        (books / "journal").mkdir(parents=True)
        (books / "abo.toml").write_text('[company]\ncurrency = "EUR"\n')
        (books / "partners.toml").write_text('[partner.globex]\nlines = "Globex"\n\n[partner.initech]\nlines = "Initech"\n')
        (Path(d) / "p-old.journal").write_text("""2026-01-10 a
    Assets:Receivables:Globex  100.00 EUR
    Income:Sales
2026-02-01 b
    Assets:Bank  40.00 EUR
    Assets:Receivables:Globex
""")
        p_new = """2026-01-10 a
    ; id: 1
    ; partner: {}
    Assets:Receivable:EUR  100.00 EUR
    Income:Sales
2026-02-01 b
    ; id: 2
    ; pays: 1
    Assets:Receivable:EUR  -40.00 EUR
    Assets:Bank
"""

        def run(old, pid, *more):
            (Path(d) / "p-old.journal").write_text(old)
            (books / "journal" / "main.journal").write_text(p_new.format(pid))
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                status = main([str(Path(d) / "p-old.journal"), str(books), "--alias", "Assets:Receivables:Globex=Assets:Receivable",
                               "--partner", "Assets:Receivables:Globex=globex", *more])
            return status, out.getvalue()

        p_old = (Path(d) / "p-old.journal").read_text()
        for pid, want in (("initech", 1), ("globex", 0)):
            status, out = run(p_old, pid)
            assert status == want, out
        assert "2026-02-28 Assets:Receivables:Globex (partner globex) EUR: OLD 60.00, NEW 0, difference -60.00\n" in run(p_old, "initech")[1]
        # booked to Initech and paid in full within its month: no month end
        # sees it open, what is debited and credited in the month does
        p_paid = p_old.replace("2026-02-01", "2026-01-20").replace("40.00", "100.00")
        p_new = p_new.replace("2026-02-01", "2026-01-20").replace("40.00", "100.00")
        status, out = run(p_paid, "initech")
        assert status == 1 and "2026-01-31 Assets:Receivables:Globex (partner globex) EUR debited in the month: OLD 100.00, NEW 0, difference -100.00\n" in out, out
        assert "2026-01-31 Assets:Receivables:Globex (partner globex) EUR credited in the month: OLD -100.00, NEW 0, difference 100.00\n" in out, out
        assert run(p_paid, "globex")[0] == 0
        # paid on another day of the month: the same sums
        assert run(p_paid.replace("2026-01-20", "2026-01-25"), "globex")[0] == 0
        # a --partner naming an account no posting of OLD is in, or no partner of NEW
        for more, says in ((["--partner", "Assets:Receivables:Hooli=globex"], "Assets:Receivables:Hooli is in no posting or declaration of"),
                           (["--partner", "Assets:Receivables:Globex=hooli"], "hooli is no partner of")):
            try:
                run(p_paid, "globex", *more)
                raise AssertionError(more)
            except SystemExit as e:
                assert says in str(e) and "\n" not in str(e), e
        # a bill paid when it came: abo's bill and payment through the
        # payable on one day, the old books through neither
        once = """2026-01-28 c
    ; id: 3
    ; partner: globex
    Expenses:General  30.00 EUR
    Assets:Receivable:EUR  -30.00 EUR
2026-01-28 d
    ; id: 4
    ; pays: 3
    Assets:Receivable:EUR  30.00 EUR
    Assets:Bank
"""
        p_new += once
        p_once = p_paid + "2026-01-28 c\n    Expenses:General  30.00 EUR\n    Assets:Bank\n"
        status, out = run(p_once, "globex")
        assert status == 0, out
        # paid on another day than the bill: what is debited and credited differs
        p_new = p_new.replace("2026-01-28 d", "2026-02-02 d")
        status, out = run(p_once, "globex")
        assert status == 1 and "2026-01-31 Assets:Receivables:Globex (partner globex) EUR credited in the month: OLD -100.00, NEW -130.00" in out, out
        p_new = p_new.replace("2026-02-02 d", "2026-01-28 d")
        # booked to Initech and paid the day it was booked: OLD posts to
        # Globex that day, so neither book's postings that day are netted
        kept = p_new
        p_new = p_new.replace("2026-01-20 b", "2026-01-10 b")
        p_same = p_once.replace("2026-01-20 b", "2026-01-10 b")
        status, out = run(p_same, "initech")
        assert status == 1 and "2026-01-31 Assets:Receivables:Globex (partner globex) EUR debited in the month: OLD 100.00, NEW 0, difference -100.00\n" in out, out
        assert run(p_same, "globex")[0] == 0
        p_new = kept
        # a bill paid when it came, which OLD books through the supplier's
        # account and pays that day: booked to the wrong supplier, said
        p_through = p_paid + "2026-01-28 c\n    Expenses:General  30.00 EUR\n    Assets:Receivables:Globex\n" + "2026-01-28 d\n    Assets:Receivables:Globex  30.00 EUR\n    Assets:Bank\n"
        assert run(p_through, "globex")[0] == 0
        p_new = p_new.replace("; partner: globex", "; partner: initech")
        status, out = run(p_through, "globex")
        assert status == 1 and "2026-01-31 Assets:Receivables:Globex (partner globex) EUR credited in the month: OLD -130.00, NEW -100.00, difference 30.00\n" in out, out
        p_new = kept
        # a bill paid when it came, on a day OLD posts another bill of the
        # supplier's to its account: the pair netted all the same, whether
        # OLD books it straight to the expense or through that account
        busy = "2026-01-28 e\n    Expenses:General  50.00 EUR\n    Assets:Receivables:Globex  -50.00 EUR\n"
        p_new += "2026-01-28 e\n    ; id: 5\n    ; partner: globex\n    Expenses:General  50.00 EUR\n    Assets:Receivable:EUR  -50.00 EUR\n"
        status, out = run(p_once + busy, "globex")
        assert status == 0, out
        assert run(p_through + busy, "globex")[0] == 0
        # and booked to the wrong supplier that day: said
        p_new = p_new.replace("; id: 3\n    ; partner: globex", "; id: 3\n    ; partner: initech")
        status, out = run(p_through + busy, "globex")
        assert status == 1 and "2026-01-31 Assets:Receivables:Globex (partner globex) EUR credited in the month: OLD -180.00, NEW -150.00, difference 30.00\n" in out, out
        p_new = kept
        # the old books settle debts of one day with postings of other sizes:
        # one debt in two payments, two debts by one payment
        def books_of(new_journal, old_journal, *more):
            (books / "journal" / "main.journal").write_text(new_journal)
            (Path(d) / "s-old.journal").write_text(old_journal)
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                status = main([str(Path(d) / "s-old.journal"), str(books), "--alias", "Assets:Receivables:Globex=Assets:Receivable",
                               "--partner", "Assets:Receivables:Globex=globex", *more])
            return status, out.getvalue()

        def debt(i, who, day, q):
            return f"{day} d{i}\n    ; id: {i}\n    ; partner: {who}\n    Assets:Receivable:EUR  {q} EUR\n    Income:Sales\n"

        def pays(i, of, day, q):
            return f"{day} p{i}\n    ; id: {i}\n    ; pays: {of}\n    Assets:Receivable:EUR  -{q} EUR\n    Assets:Bank\n"

        split = debt(1, "globex", "2026-08-03", "100.00") + pays(2, 1, "2026-08-03", "100.00")
        split_old = "2026-08-03 a\n    Assets:Receivables:Globex  100.00 EUR\n    Income:Sales\n" + \
            "2026-08-03 b\n    Assets:Bank  100.00 EUR\n    Assets:Receivables:Globex  -60.00 EUR\n    Assets:Receivables:Globex  -40.00 EUR\n"
        status, out = books_of(split, split_old)
        assert status == 0, out
        two = debt(3, "globex", "2026-09-07", "50.00") + debt(4, "globex", "2026-09-07", "70.00") + \
            pays(5, 3, "2026-09-07", "50.00") + pays(6, 4, "2026-09-07", "70.00")
        two_old = "2026-09-07 a\n    Assets:Receivables:Globex  50.00 EUR\n    Income:Sales\n" + \
            "2026-09-07 b\n    Assets:Receivables:Globex  70.00 EUR\n    Income:Sales\n" + \
            "2026-09-07 c\n    Assets:Bank  120.00 EUR\n    Assets:Receivables:Globex  -120.00 EUR\n"
        status, out = books_of(two, two_old)
        assert status == 0, out
        # one of the two booked to Initech that day: said, the day's
        # postings of each book counted as they are
        status, out = books_of(two.replace("; id: 4\n    ; partner: globex", "; id: 4\n    ; partner: initech"), two_old)
        assert status == 1 and "2026-09-30 Assets:Receivables:Globex (partner globex) EUR debited in the month: OLD 120.00, NEW 50.00, difference -70.00\n" in out, out
        # two paid when they came, one of them through the customer's
        # account in the old books and one not: that one's pair netted
        status, out = books_of(two, "2026-09-07 a\n    Assets:Receivables:Globex  50.00 EUR\n    Income:Sales\n" +
                               "2026-09-07 b\n    Assets:Bank  50.00 EUR\n    Assets:Receivables:Globex\n" +
                               "2026-09-07 c\n    Assets:Bank  70.00 EUR\n    Income:Sales\n")
        assert status == 0, out
        # a debt paid when it came, on a day OLD also invoices what NEW
        # invoices the day after: the day disagrees, so neither book's pair
        # is netted, and the month agrees
        late = debt(1, "globex", "2026-10-05", "100.00") + pays(2, 1, "2026-10-05", "100.00") + debt(3, "globex", "2026-10-06", "30.00")
        late_old = "2026-10-05 a\n    Assets:Receivables:Globex  100.00 EUR\n    Income:Sales\n" + \
            "2026-10-05 b\n    Assets:Bank  100.00 EUR\n    Assets:Receivables:Globex\n" + \
            "2026-10-05 c\n    Assets:Receivables:Globex  30.00 EUR\n    Income:Sales\n"
        status, out = books_of(late, late_old)
        assert status == 0, out
        # and NEW invoices 100.00 more, paid days later, which OLD lacks:
        # said, not hidden by the pair's day counted netted in NEW alone
        status, out = books_of(late + debt(4, "globex", "2026-10-10", "100.00") + pays(5, 4, "2026-10-12", "100.00"), late_old)
        assert status == 1 and "2026-10-31 Assets:Receivables:Globex (partner globex) EUR debited in the month: OLD 130.00, NEW 230.00, difference 100.00\n" in out, out
        # a difference on a pair's day itself: OLD invoices and is paid
        # 30.00 more that day, which NEW books to Initech
        status, out = books_of(debt(1, "globex", "2026-10-05", "100.00") + pays(2, 1, "2026-10-05", "100.00"),
                               "2026-10-05 a\n    Assets:Receivables:Globex  130.00 EUR\n    Income:Sales\n" +
                               "2026-10-05 b\n    Assets:Bank  130.00 EUR\n    Assets:Receivables:Globex\n")
        assert status == 1 and "2026-10-31 Assets:Receivables:Globex (partner globex) EUR debited in the month: OLD 130.00, NEW 100.00, difference -30.00\n" in out, out
        # two accounts of OLD given one partner: summed, and compared as one
        both = "2026-11-02 a\n    Assets:Receivables:Globex  100.00 EUR\n    Income:Sales\n" + \
            "2026-11-20 b\n    Assets:Receivables:Globex Ltd  40.00 EUR\n    Income:Sales\n"
        more = ["--alias", "Assets:Receivables:Globex Ltd=Assets:Receivable", "--partner", "Assets:Receivables:Globex Ltd=globex"]
        mine = debt(1, "globex", "2026-11-02", "100.00") + debt(2, "globex", "2026-11-20", "40.00")
        status, out = books_of(mine, both, *more)
        assert status == 0, out
        status, out = books_of(mine, both.replace("40.00", "45.00"), *more)
        assert status == 1 and "2026-11-30 Assets:Receivables:Globex + Assets:Receivables:Globex Ltd (partner globex) EUR: OLD 145.00, NEW 140.00, difference -5.00\n" in out, out
        # a NEW without abo's tags has no pairs: each posting as it is
        day, label = date(2026, 1, 28), "Assets:Receivables:Globex"
        pair = [(day, label, "EUR", Decimal(q), None) for q in ("-30", "30")]
        _, _, _, nf = owed([], pair, ["globex"] * 2, [(day, None, None)] * 2, [(label, "globex")], [label])
        assert sorted(p[3] for p in nf) == [-30, 30], nf
        _, _, _, nf = owed([], pair, ["globex"] * 2, [(day, "3", None), (day, "4", "3")], [(label, "globex")], [label])
        assert nf == [], nf
        # an account declared in a file the old books include, in no posting
        (Path(d) / "accounts.journal").write_text("account Assets:Receivables:Hooli\n")
        status, out = run(f"include {Path(d) / 'accounts.journal'}\n" + p_once, "globex", "--partner", "Assets:Receivables:Hooli=initech")
        assert status == 0, out
        o, _, _, _ = read(Path(d) / "old.journal", [alias])
        n, places, _, _ = read(Path(d) / "new.journal")
    c = set(places)
    o, n = unsplit([p for p in o if p[2] != "BTC"], c), unsplit(n, c)
    lines, failed = compare(o, n, "EUR", places)
    text = "\n".join(lines)
    assert not failed, text  # 0.004 EUR is rounding; Wallet:USD is Wallet; the alias renames
    assert "2026-01-31 Assets:Bank EUR: OLD 100.004, NEW 100.00, difference -0.004 (rounding)" in text, text
    assert "value 2026-03-31 Assets:Savings: OLD 9 EUR, NEW 9.1 EUR" in text, text
    assert "Receivable" not in text, text
    assert "value not known in OLD, a posting in another commodity having no cost: Assets:Gift, Income:Other" in text, text
    # a smallest unit of difference fails
    n = [(day, acct, cm, q + Decimal("0.01") if acct == "Assets:Receivable" else q, cost) for day, acct, cm, q, cost in n]
    lines, failed = compare(o, n, "EUR", places)
    assert failed and "2026-03-31 Assets:Receivable USD: OLD 5, NEW 5.01, difference 0.01" in "\n".join(lines), lines
    print("self-test passed")


if __name__ == "__main__":
    sys.stdout.reconfigure(newline="\n")  # on Windows too, as abo writes
    if sys.argv[1:] == ["--self-test"]:
        self_test()
    else:
        sys.exit(main(sys.argv[1:]))
