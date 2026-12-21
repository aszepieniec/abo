#!/usr/bin/env python3
"""Clones of one home changed at random over lines that fail: pushes lost,
taken and not answered, or landing late; the home away; another clone's change
made between a command's fetch and its push; and several at once. After each
step, what abo said of each change is compared with the home's log, by the
change's id (MODEL.md 5.6): one said made is there, once; one said not made is
never there; one that waits is neither, until abo says which; nothing else is.

Usage: clones.py ABO WORKDIR SEED STEPS. Exits 1 on any issue, printing each
with the steps before it. tests/fuzz.rs runs it. A seed gives the same steps;
which of the commands given at once is first is the system's to say."""
import json, os, random, shlex, subprocess, sys

ABO, HERE = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
SEED, STEPS = int(sys.argv[3]), int(sys.argv[4])
ENV = dict(os.environ, ABO_TODAY='2027-06-30', GIT_CONFIG_GLOBAL='/dev/null', GIT_CONFIG_NOSYSTEM='1',
           GIT_AUTHOR_NAME='t', GIT_AUTHOR_EMAIL='t@x.invalid', GIT_COMMITTER_NAME='t', GIT_COMMITTER_EMAIL='t@x.invalid')
rng = random.Random(SEED)
HOME = f'{HERE}/home.git'
CLONES = [f'{HERE}/c{n}' for n in range(3)]
trace = []

# ssh, as a clone's git runs it: `$1` the clone. The file `<clone>.line` says
# how its line is, `<clone>.race` what happens just before its next push.
SSH = f'''#!/bin/bash
at="$1"; c="${{@: -1}}"; line=$(cat "$at.line" 2>/dev/null)
case "$line" in away) exit 255;; esac
case "$c" in *receive-pack*)
  if [ -e "$at.race" ]; then mv "$at.race" "$at.raced"; bash "$at.raced" < /dev/null; fi
  case "$line" in
    lost|once) [ "$line" = once ] && rm "$at.line"
      git-receive-pack --http-backend-info-refs '{HOME}'; timeout 0.1 cat > /dev/null; exit 255;;
    unheard|deaf) [ "$line" = deaf ] && echo away > "$at.line" || rm "$at.line"
      touch '{HOME}/unheard';;
    dropped) eval "$c"; echo away > "$at.line"; echo Connection closed by remote host >&2; exit 255;;
  esac;;
esac
eval "$c"
'''
# The home's push taken, and its answer lost: git there ends as it is moved.
POST = '#!/bin/bash\n[ -e unheard ] && rm unheard && kill -9 $PPID\nexit 0\n'


def git(cwd, *a):
    return subprocess.run(['git', *a], cwd=cwd, env=ENV, capture_output=True, text=True)


def fail(why, *more):
    print(f'seed {SEED}: {why}', *more, sep='\n')
    print('--- the steps', *trace, sep='\n')
    sys.exit(1)


def lines(repo, at='HEAD'):
    p = git(repo, 'show', f'{at}:abo.log')
    return [l.split('\t') for l in p.stdout.splitlines()] if p.returncode == 0 else []


ident = lambda l: l[6]


def waiting(clone):
    """The change that waits in `clone`: its commit and its id."""
    c = git(clone, 'rev-parse', '-q', '--verify', 'refs/abo/sent').stdout.strip()
    return (c, ident(lines(clone, c)[-1])) if c else None


def write(path, text):
    with open(path, 'w') as f:
        f.write(text)
    os.chmod(path, 0o755)


def line(clone, how=None):
    p = f'{clone}.line'
    if how:
        write(p, how)
    elif os.path.exists(p):
        os.remove(p)


class Said:
    """A command given in a clone, and what came of it as abo says it."""
    def __init__(s, clone, args, code, out, before):
        s.clone, s.args, s.code, s.out, s.before = clone, args, code, out, before
        s.after = waiting(clone)
        said = [l.split()[-1].rstrip('.') for l in out.splitlines() if 'Committed ' in l]
        s.made = ident(lines(clone, said[-1])[-1]) if said else None
        trace.append(f'{os.path.basename(clone)}$ abo {shlex.join(args)}\n    -> {code} {out.strip()}'.replace('\n', '\n    '))


def start(clone, args):
    return waiting(clone), subprocess.Popen([ABO, *args], cwd=clone, env=ENV, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)


def end(clone, args, began):
    before, p = began
    try:
        out, _ = p.communicate(timeout=60)
    except subprocess.TimeoutExpired:
        p.kill()
        fail(f'abo {shlex.join(args)} did not end')
    return Said(clone, args, p.returncode, out, before)


class Books:
    def __init__(s):
        s.seen = [ident(l) for l in lines(HOME)]
        s.known = set(s.seen)   # what the log may hold: said made, or landed late
        s.dead = {}             # id -> said not made: never in the log
        s.late = []             # (clone, commit, id): sent once, and may land yet
        s.sent = {}             # clone -> the command it gave that waited last
        s.n = 0

    def judge(s, said):
        """What was said since the last look, against the home's log."""
        now = [ident(l) for l in lines(HOME)]
        if now[:len(s.seen)] != s.seen:
            fail('the home\'s log is not what it was and more')
        if len(set(now)) != len(now):
            fail('a change is in the home\'s log twice', *[i for i in now if now.count(i) > 1])
        for r in said:
            what = f'{os.path.basename(r.clone)}: abo {shlex.join(r.args)}'
            if 'panicked' in r.out:
                fail(f'{what} panicked', r.out)
            if 'these books are behind' in r.out and ('not as the books hold it' in r.out or 'missing on disk' in r.out):
                fail(f'{what} speaks of files nobody changed', r.out)
            changes = r.args[0] not in ('check', 'restore', 'give-up')
            if changes and (r.code == 0) != (r.made is not None):
                fail(f'{what} ended with {r.code}, and says {"a" if r.made else "no"} commit', r.out)
            if r.made:
                if r.made not in now:
                    fail(f'{what} is said made, and is not in the home', r.out)
                s.known.add(r.made)
            old, new = (w and w[1] for w in (r.before, r.after))
            if new:
                s.late.append((r.clone, *r.after))
                if new != old:
                    s.sent[r.clone] = r.args
                # Its own change waits, or the one before does still.
                s.known.add(new)
                if new != old and (r.code == 0 or 'waits' not in r.out or 'is not made' in r.out.split('waits')[-1]):
                    fail(f'{what} waits, and is not said to', r.out)
            if old and new != old:
                there = old in now
                if r.args[0] == 'give-up':
                    if there and 'is made' not in r.out and not r.away:
                        fail(f'{what}: the home holds it, and that is not said', r.out)
                elif there != ('given before, is made' in r.out) or there == ('given before, is not made' in r.out):
                    fail(f'{what}: what waited is {"" if there else "not "}in the home, and that is not what is said', r.out)
                elif not there:
                    s.dead[old] = what
            elif old and changes and r.code == 0:
                fail(f'{what} is made while another change waits', r.out)
        for i in now:
            if i in s.dead:
                fail(f'a change said not made is in the home: {s.dead[i]}')
            if i not in s.known:
                fail('the home holds a change nobody was told of', next('\t'.join(l) for l in lines(HOME) if ident(l) == i))
        s.seen = now

    def command(s, clone=None):
        """A change drawn at random; some are refused for what they ask. In a
        `clone`, now and then what waits in another, which can be made once."""
        once = [a for c, a in s.sent.items() if c != clone and a[0] in ('pay', 'account', 'partner', 'revert', 'credit') and waiting(c)]
        if clone and once and rng.random() < 0.5:
            return rng.choice(once)
        s.n += 1
        t, n = f'T{s.n}', str(rng.randint(1, 40))
        # Mostly what is there, and the latest of it, so that two clones
        # change one thing; now and then what may not be.
        held = {}
        for l in lines(HOME):
            held.update(json.loads(l[9]).get('entries') or {})
        held = {i: e for i, e in held.items() if e}

        def one(all, other):
            if not all or rng.random() < 0.08:
                return other
            return all[-1] if rng.random() < 0.6 else rng.choice(all)
        debts = [i for i, e in held.items() if 'debt' in e['kind']]
        numbers = [e['description'].split()[1] for e in held.values() if 'issued' in e['kind'].get('debt', {})]
        some, debt = one(list(held), '99'), one(debts, '99')
        day = ['--date', '2027-01-05']
        cmds = [l[7].split() for l in lines(HOME)]
        moved = one([c[-1] for c in cmds if c[1:3] == ['account', 'add']], 'Expenses:General')
        return rng.choice([
            ['post', *day, '--desc', t, f'Expenses:General {n}', 'Assets:Bank'],
            ['post', *day, '--desc', t, f'Expenses:General {n}', 'Assets:Bank'],
            ['bill', *day, '--desc', t, f'Expenses:General {s.n}', 'Liabilities:Payable'],
            ['bill', *day, '--desc', t, f'Expenses:General {s.n}', 'Liabilities:Payable'],
            ['invoice', '--ni', '--to', t, '--item', f'1|{n}|{t}', *day],
            ['invoice', '--ni', '--to', t, '--item', f'1|{n}|{t}', *day],
            ['pay', debt, *day, '--from', 'Assets:Bank'],
            ['pay', debt, *day, '--from', 'Assets:Bank'],
            ['pay', debt, *day, '--from', 'Assets:Bank', '--amount', '1'],
            ['revert', some, *day],
            ['credit', one(numbers, '2027-0099'), *day],
            ['comment', debt, t],
            ['account', 'add', f'Expenses:{t}'],
            ['account', 'move', *day, moved, f'Expenses:Was{t}'],
            ['account', 'remove', moved],
            ['partner', 'add', t.lower(), '--name', t],
            ['corporate', 'mkdir', f'corporate/{t}'],
            ['undo'], ['undo'],
        ])

    def race(s, clone):
        """What happens in another clone, or of an earlier push, between
        `clone`'s fetch and its push."""
        mine = [l for l in s.late if l[0] == clone]
        if mine and rng.random() < 0.4:
            write(f'{clone}.race', deliver(*mine[-1][:2]))
            return None
        other = rng.choice([c for c in CLONES if c != clone])
        args = s.command(other)
        write(f'{clone}.race', f"cd {shlex.quote(other)}; env -u GIT_DIR {shlex.quote(ABO)} {shlex.join(args)} > '{clone}.other' 2>&1; echo $? >> '{clone}.other'\n")
        return other, args, waiting(other)

    def step(s):
        kind = rng.random()
        said, away = [], False
        if kind < 0.12 and s.late:
            clone, c, _ = rng.choice(s.late)
            trace.append(f'{os.path.basename(clone)}: a push of {c[:7]} lands late, if it can')
            subprocess.run(['bash', '-c', deliver(clone, c)], env=ENV, capture_output=True)
        elif kind < 0.27:
            given = [(c, s.command()) for c in CLONES]
            trace.append('at once:')
            began = [start(*g) for g in given]
            said = [end(*g, b) for g, b in zip(given, began)]
        else:
            # Rather one whose change does not wait: what waits is overtaken.
            free = [c for c in CLONES if not waiting(c)]
            clone = rng.choice(free if free and rng.random() < 0.6 else CLONES)
            how = rng.choice([None, None, 'lost', 'lost', 'once', 'unheard', 'deaf', 'dropped', 'dropped', 'away'])
            args = rng.choice([['check'], ['restore'], ['give-up'], *[None] * 12]) or s.command(clone)
            raced = None
            racing = rng.random() < 0.35
            line(clone, how)
            if racing:
                raced = s.race(clone)
            trace.append(f'{os.path.basename(clone)}: its line is {how or "good"}{", raced" if racing else ""}')
            said = [end(clone, args, start(clone, args))]
            away = os.path.exists(f'{clone}.line')
            line(clone)
            ran = os.path.exists(f'{clone}.raced')
            for f in ('race', 'raced'):
                if os.path.exists(f'{clone}.{f}'):
                    os.remove(f'{clone}.{f}')
            if raced and ran:
                other, given, before = raced
                out = open(f'{clone}.other').read().rstrip().rsplit('\n', 1)
                said.append(Said(other, given, int(out[-1]), out[0] if len(out) > 1 else '', before))
            if os.path.exists(f'{HOME}/unheard'):
                os.remove(f'{HOME}/unheard')
        for r in said:
            r.away = away
        s.judge(said)

    def close(s):
        """The lines good again, what waits is settled, each clone holds what
        the home does, and the books what their log says."""
        for clone in CLONES:
            args = ['post', '--date', '2027-01-06', '--desc', f'Last {clone[-1]}', 'Expenses:General 1', 'Assets:Bank']
            s.judge([end(clone, args, start(clone, args))])
        for clone, c, _ in s.late:
            subprocess.run(['bash', '-c', deliver(clone, c)], env=ENV, capture_output=True)
        s.judge([])
        log = lines(HOME)
        for above, l in zip(log, log[1:]):
            if l[7].startswith('abo undo ') and l[7].split()[-1] != ident(above):
                fail('an undo took back another change than the last', '\t'.join(l))
        held = {}
        for l in log:
            for i, e in (json.loads(l[9]).get('entries') or {}).items():
                held[i] = e and e.get('description')
        held = {int(i): d for i, d in held.items() if d is not None}
        tip = git(HOME, 'rev-parse', 'HEAD').stdout
        for clone in CLONES:
            p = subprocess.run([ABO, 'restore'], cwd=clone, env=ENV, capture_output=True, text=True)
            if p.returncode or git(clone, 'rev-parse', 'HEAD').stdout != tip or git(clone, 'status', '--porcelain').stdout:
                fail(f'{clone} is not at its home\'s last commit after restore', p.stdout + p.stderr, git(clone, 'status', '--porcelain').stdout)
            p = subprocess.run([ABO, 'check'], cwd=clone, env=ENV, capture_output=True, text=True)
            if p.returncode or 'No problems' not in p.stdout:
                fail(f'{clone}: abo check', p.stdout + p.stderr)
        p = subprocess.run([ABO, '--json', 'entries'], cwd=CLONES[0], env=ENV, capture_output=True, text=True)
        got = json.loads(p.stdout)
        got = got if isinstance(got, list) else got['entries']
        got = {e['entry']: e['description'] for e in got}
        if got.keys() != held.keys() or any(d and got[i] != d for i, d in held.items()):
            fail('the entries are not those of the log', got, held)
        for d in {d for d in got.values() if d.startswith(('T', 'Last'))}:
            if list(got.values()).count(d) != 1:
                fail(f'{d} is booked twice')
        numbers = [i['number'] for i in json.loads(subprocess.run([ABO, '--json', 'invoices'], cwd=CLONES[0], env=ENV, capture_output=True, text=True).stdout)]
        if sorted(numbers) != [f'2027-{n + 1:04}' for n in range(len(numbers))]:
            fail('the invoices are not numbered in a row', numbers)


def deliver(clone, commit):
    """git's words for a push of `commit` to the home, on no line that fails."""
    return f"cd {shlex.quote(clone)}; env -u GIT_DIR git push -q '{HOME}' {commit}:refs/heads/master > /dev/null 2>&1\n"


def main():
    books = f'{HERE}/books'
    os.makedirs(books)
    p = subprocess.run([ABO, 'init', '--ni', '--currency', 'EUR', '--vat', 'none', '--git-name', 't', '--git-email', 't@x.invalid', 'Acme'], cwd=books, env=ENV, capture_output=True, text=True)
    assert p.returncode == 0, p.stderr
    git(HERE, 'clone', '-q', '--bare', books, HOME)
    assert subprocess.run([ABO, 'receive', '--install'], cwd=HOME, env=ENV, capture_output=True).returncode == 0
    write(f'{HOME}/hooks/post-receive', POST)
    write(f'{HERE}/ssh', SSH)
    for c in CLONES:
        git(HERE, 'clone', '-q', HOME, c)
        for k, v in [('user.name', 't'), ('user.email', 't@x.invalid'), ('remote.origin.url', f'ssh://x{HOME}'), ('ssh.variant', 'ssh'), ('core.sshCommand', f"'{HERE}/ssh' '{c}'")]:
            git(c, 'config', k, v)
    b = Books()
    for _ in range(STEPS):
        b.step()
    b.close()
    waits = sum('waits' in t for t in trace)
    if os.environ.get('SAY'):
        print(*trace, sep='\n')
    print(f'seed {SEED}: {len(b.seen)} changes, {len(b.dead)} said not made, {waits} answers of one that waits')


main()
