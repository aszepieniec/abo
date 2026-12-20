//! The making of a change (MODEL.md §5.6). Given on the books `Store` was
//! read with, it is made on those their home holds last, or refused for what
//! it would replace there; where the home's log is not seen to hold it, it waits,
//! and the next change or page takes it up here first (`current`).

use crate::home::{self, NotTaken, Told};
use crate::log::{self, Line};
use crate::model::{self, change::{replaced, Replaced, Value}, Books, Op};
use crate::repo::{self, Came, Stamp};
use crate::cli::ops::Asked;
use crate::store::{self, today, Made, Store};
use anyhow::{bail, Context as _, Result};
use std::path::Path;

/// What a change does.
#[derive(Clone, Debug)]
pub(crate) enum Work {
    Op(Op),
    /// A command that makes several operations as one change, and the hash of
    /// the file it writes, if one: what it makes is read from its words, by
    /// what reads the log, and is said nowhere else. So is it on other
    /// books: a payment of the bill before it, by the id that has there.
    Command(Vec<String>, Option<String>),
    /// The change of this name (`Line::name`) taken back.
    Undo(String),
    /// A command under `corporate/`, outside the state.
    Corporate(Vec<String>),
}

/// Whose name a change is made under, and when.
#[derive(Clone, Debug)]
pub(crate) struct Who {
    pub stamp: Stamp,
    /// The gateway's user, where it came through one.
    pub user: Option<String>,
}

impl Who {
    pub fn now(root: &Path) -> Result<Who> {
        Ok(Who { stamp: Stamp::now(root)?, user: repo::USER.try_with(Clone::clone).ok() })
    }
}

/// A change as given.
#[derive(Clone, Debug)]
pub(crate) struct Change {
    pub id: String,
    pub work: Work,
    /// The files it brings: a document, found by its hash; under
    /// `corporate/`, each by its name.
    pub files: Vec<(String, Vec<u8>)>,
    /// None where it is made now, by whoever runs this.
    pub who: Option<Who>,
}

/// What a change comes to on some books, worked out and not yet made.
pub(crate) struct Plan {
    pub after: Books,
    pub argv: Vec<String>,
    /// The line's file field.
    pub file: Option<String>,
    /// What each operation did, in turn; the commit's subject is all of it.
    pub whats: Vec<String>,
    pub puts: Vec<(String, Vec<u8>)>,
    pub gone: Vec<String>,
    pub exec: Vec<String>,
}

/// A change refused, as it would replace other things than it was given on:
/// each part, with its value in the books it was given on, where those are
/// known, and in these. Read from the books, not from what it replaces, which
/// holds no part that the change leaves as it is.
#[derive(Debug)]
pub struct Differs(Vec<(String, Option<Option<Value>>, Option<Value>)>);

/// The books a change was given on: what it replaces there, and what they
/// hold; none where that is not known.
struct Given {
    replaces: Replaced,
    on: Option<Store>,
}

impl std::fmt::Display for Differs {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "the books changed since this was given, in what it replaces, and it is not made:")?;
        for (part, was, is) in &self.0 {
            let part = part.strip_prefix("config.").unwrap_or(part);
            let said = |v: &Option<Value>| v.as_ref().map_or_else(|| Some("not there".into()), Value::said);
            match (was.as_ref().and_then(said), said(is)) {
                (Some(a), Some(b)) if a != b => write!(f, "\n  {part}: {a} then, {b} now")?,
                (None, Some(b)) => write!(f, "\n  {part}: {b} now")?,
                _ => write!(f, "\n  {part}: not as it was")?,
            }
        }
        write!(f, "\nLook at them as they are now, and give it again if it is still what is meant")
    }
}

impl std::error::Error for Differs {}

/// Whether `e` is the change's own refusal, final, and not a failure of this
/// computer's, which another try may get past.
fn ended(e: &anyhow::Error) -> bool {
    e.is::<store::Refused>() || e.is::<Differs>() || e.is::<crate::input::NotFound>()
}

impl Change {
    /// A change given now, by whoever runs this.
    pub fn new(work: Work, files: Vec<(String, Vec<u8>)>) -> Result<Change> {
        Ok(Change { id: store::change_id()?, work, files, who: None })
    }

    /// The change whose commit `c` is, read back with the books it was given
    /// on; or why it is none abo makes on other books, which ends it (MODEL.md
    /// §5.6). An error is this computer's, and another try may get past it.
    fn read(root: &Path, c: &str, now: &Store) -> Result<std::result::Result<(Change, Store), &'static str>> {
        let log = |rev: &str| store::log_at(root, rev).unwrap_or_default();
        let (was, text) = (log(&format!("{c}^")), log(c));
        if text == was {
            return Ok(Err("it wrote abo's files again and changed nothing the books say; `abo check` says whether any is amiss still"));
        }
        if !now.log_text().starts_with(&was) {
            return Ok(Err("the log it was given on is not the home's"));
        }
        let Some(raw) = text.strip_prefix(&was).and_then(|l| l.strip_suffix('\n')).filter(|l| !l.contains('\n')) else { return Ok(Err("it is no one change of the log's")) };
        const UNREAD: &str = "its line of the log does not read";
        let Some(Line { id, file, user, command, .. }) = Line::read(raw) else { return Ok(Err(UNREAD)) };
        let (Some(line), Some(argv)) = (Line::read(raw).and_then(|l| l.writer()), crate::command::unshell(&command)) else { return Ok(Err(UNREAD)) };
        let parent = now.as_of(&format!("{c}^"))?;
        let who = Who { stamp: Stamp { name: line.name, email: line.email, time: line.time, tz: line.tz }, user: Some(user).filter(|u| !u.is_empty()) };
        // Each file its commit brings, as its tree holds it.
        let brought = repo::git_in(root, &["diff-tree", "--no-commit-id", "--name-only", "--no-renames", "--diff-filter=AM", "-r", "-z", c])?;
        let mut files = vec![];
        for p in brought.split('\0').filter(|p| ["bills/", "contracts/", "invoices/", "corporate/"].iter().any(|d| p.starts_with(d)) && !p.ends_with("/index")) {
            files.push((p.to_string(), repo::git_bytes(root, &format!("{c}:{p}"))?));
        }
        let work = match argv.first().map(String::as_str) {
            Some("undo") => Work::Undo(argv.get(1).cloned().unwrap_or_default()),
            Some("corporate") => {
                // By its name, as `corporate add` is given each.
                for (p, _) in &mut files {
                    *p = p.rsplit('/').next().unwrap_or_default().to_string();
                }
                files.retain(|(n, _)| argv.get(1).is_some_and(|w| w == "add") && argv.iter().any(|a| a.rsplit('/').next() == Some(n)));
                Work::Corporate(argv)
            }
            _ => {
                let file = Some(file).filter(|f| !f.is_empty());
                let Ok(mut ops) = crate::command::ops(&argv, &parent.books, file.as_deref()) else { return Ok(Err(UNREAD)) };
                match ops.len() {
                    1 => Work::Op(ops.remove(0)),
                    _ => Work::Command(argv, file),
                }
            }
        };
        Ok(Ok((Change { id, work, files, who: Some(who) }, parent)))
    }

    /// Written out for books other than those it was given on: each value
    /// it took from them without naming it, named.
    fn resolved(&mut self, on: &Store, p: &Plan) {
        if let Work::Op(op) = &mut self.work {
            if let Some(named) = crate::command::ops(&p.argv, &on.books, p.file.as_deref()).ok().and_then(|o| o.into_iter().next()) {
                *op = named;
            }
        }
    }
}

/// `op` with its PDF's hash, where it has one to be made.
fn with_pdf(op: &Op, hash: &str) -> Option<Op> {
    let mut op = op.clone();
    match &mut op {
        Op::Invoice { pdf, .. } | Op::Credit { pdf, .. } => *pdf = hash.into(),
        _ => return None,
    }
    Some(op)
}

impl Store {
    /// `c` worked out on these books, refused where its operation is. None
    /// where it changes nothing. `made`: to be made, with its files; else
    /// what it replaces is all that is wanted.
    fn plan(&self, c: &Change, made: bool, warnings: &mut Vec<String>) -> Result<Option<Plan>> {
        let ops = match &c.work {
            Work::Corporate(argv) => return crate::corporate::plan(self, argv, &c.files, made).map(Some),
            Work::Undo(name) => return self.plan_undo(name).map(Some),
            Work::Command(argv, file) => crate::command::ops(argv, &self.books, file.as_deref()).map_err(anyhow::Error::msg)?,
            Work::Op(op) => vec![op.clone()],
        };
        let (mut n, mut whats, mut done) = (self.books.clone(), vec![], vec![]);
        let mut puts: Vec<(String, Vec<u8>)> = vec![];
        for op in &ops {
            let mut op = op.clone();
            let mut next = model::apply(&n, &op, today()?).map_err(|v| self.held(v))?;
            self.mends(&next)?;
            // Its number is known, so that its PDF is made, and its hash.
            if let Some(blank) = with_pdf(&op, &"0".repeat(64)).filter(|_| made) {
                let trial = model::apply(&n, &blank, today()?).map_err(|v| self.held(v))?;
                let id = trial.entries.len();
                let number = trial.number_text(id).context("what was issued is not numbered")?;
                let (bytes, seeded, warned) = crate::invoice::pdf_of(&self.root, &self.at(), &trial, id)?;
                warnings.extend(warned);
                op = with_pdf(&op, &store::sha256(&bytes)).unwrap_or(op);
                next = model::apply(&n, &op, today()?).map_err(|v| self.held(v))?;
                puts.push((model::invoice_path(&number, "pdf"), bytes));
                // abo's own template, where the books held none, committed with it.
                puts.extend(seeded.map(|(t, src)| (t.to_string(), src.as_bytes().to_vec())));
            }
            whats.push(crate::command::subject(&op, &n, &next));
            n = next;
            done.push(op);
        }
        // A document the books after hold, and these do not, or elsewhere:
        // written where they have it; one they no longer have there, gone.
        let mut gone = vec![];
        for (h, d) in &n.documents {
            let path = d.path(h);
            if made && self.books.documents.get(h).is_none_or(|was| was.path(h) != path) {
                let bytes = c.files.iter().find(|(_, b)| store::sha256(b) == *h).map(|(_, b)| b.clone());
                let moved = || self.books.documents.get(h).and_then(|was| store::bytes_of(&self.root, &self.at(), &was.path(h), h));
                puts.push((path.clone(), bytes.or_else(moved).with_context(|| format!("{path}: its bytes are not given, and the books do not hold them"))?));
            }
        }
        for (h, d) in &self.books.documents {
            if n.documents.get(h).is_none_or(|e| e.path(h) != d.path(h)) {
                gone.push(d.path(h));
            }
        }
        if n == self.books && puts.is_empty() && gone.is_empty() {
            return Ok(None);
        }
        let argv = match &c.work {
            Work::Op(_) => crate::command::argv(&done[0], &self.books),
            Work::Command(argv, _) | Work::Corporate(argv) => argv.clone(),
            Work::Undo(_) => vec![],
        };
        let file = log::file_of(&done.iter().collect::<Vec<_>>());
        // The log is what the books are read from: a line that would be read
        // as another change is not written.
        if made {
            let mut read = self.books.clone();
            for op in crate::command::ops(&argv, &self.books, file.as_deref()).map_err(anyhow::Error::msg)? {
                model::apply_in_place(&mut read, &op).map_err(anyhow::Error::msg)?;
            }
            if read != n {
                let line = crate::command::shell(&argv.iter().map(String::as_str).collect::<Vec<_>>());
                bail!("the line the log would hold makes other books than this change, and nothing is made; this is a bug in abo: {line}");
            }
        }
        Ok(Some(Plan { after: n, argv, file, whats, puts, gone, exec: vec![] }))
    }

    /// `R(op, m)`: what `p` takes out of these books, or gives another value.
    fn replaces(&self, p: &Plan) -> Replaced {
        let mut r = replaced(&self.books, &p.after);
        let at = self.at();
        let outside = |f: &String| !store::ours(f) && !f.starts_with("templates/");
        for f in p.gone.iter().chain(p.puts.iter().map(|(f, _)| f)).filter(|f| outside(f)) {
            // Where it goes is part of what it does; a `.keep` is not.
            let blob = repo::git_in(&self.root, &["rev-parse", "--verify", "-q", &format!("{at}:{f}")]).map(|b| b.trim().to_string()).ok();
            match blob {
                None if f.ends_with("/.keep") => {}
                b => drop(r.insert(f.clone(), Value::File(b))),
            }
        }
        r
    }

    /// What these books hold under the name `k` of a part of `R`.
    fn part(&self, k: &str, parts: &Replaced) -> Option<Value> {
        match k.starts_with("corporate/") {
            true => Some(Value::File(repo::git_in(&self.root, &["rev-parse", "--verify", "-q", &format!("{}:{k}", self.at())]).map(|b| b.trim().to_string()).ok())),
            false => parts.get(k).cloned(),
        }
    }

    /// Make the change `words` ask for, with the bytes of the file they name,
    /// if one: the one way a change of the state is made, so that none has
    /// another reader (MODEL.md §5.6).
    pub fn make(&mut self, words: Vec<String>, file: Option<Vec<u8>>) -> Result<Made> {
        let Asked { ops, words: whole } = self.asked(&words, file.as_deref())?;
        let work = match (whole, &ops[..]) {
            (Some(argv), _) => Work::Command(argv, file.as_deref().map(store::sha256)),
            (None, [op]) => Work::Op(op.clone()),
            _ => bail!("not a command that changes the books"),
        };
        let files = file.into_iter().map(|b| (String::new(), b)).collect();
        Ok(Made { commit: self.make_change(Change::new(work, files)?)?, ops })
    }

    /// What `words` ask for on these books, today; or refused, with the ways
    /// out of it.
    pub(crate) fn asked(&self, words: &[String], file: Option<&[u8]>) -> Result<Asked> {
        crate::cli::ops::read(words, &self.books, today()?, crate::cli::ops::Paper::Given(file)).map_err(|e| match e.downcast::<store::Refused>() {
            Ok(r) => self.offered(r, words.to_vec()).into(),
            Err(e) => e,
        })
    }

    /// Make `c`, given on these books: the commit that makes it, or none
    /// where it changes nothing. These books are then the home's, with it.
    pub(crate) fn make_change(&mut self, mut c: Change) -> Result<Option<String>> {
        if let Work::Op(op) = &mut c.work {
            *op = model::change::lean(op.clone(), &self.books, today()?);
        }
        if store::trying() {
            return Ok(self.plan(&c, false, &mut vec![])?.and_then(|p| self.tried(p)));
        }
        // By a setup abo does not work in; what the home holds, it is asked.
        crate::files::changed_here(&self.root)?;
        // Said once, as how they stand to their home, and asked anew now.
        if let Some(why) = self.apart.take() {
            self.problems.retain(|p| *p != why);
        }
        before_this(&self.root, &c.id)?;
        let given = repo::given(&c.id);
        let came = |x: Came| given.iter().for_each(|g| *g.came.lock().unwrap_or_else(|e| e.into_inner()) = x.clone());
        came(Came::Judged);
        let r = self.run(&mut c, given.as_ref().filter(|g| g.replaces_nothing).map(|_| Given { replaces: Replaced::new(), on: None }), false);
        if let Some(d) = r.as_ref().err().and_then(|e| e.downcast_ref::<Differs>()) {
            came(Came::Differs(d.to_string()));
        }
        let r = r.map_err(|e| match e.downcast::<store::Refused>() {
            Ok(r) => self.with_ways(r, &c.work).into(),
            Err(e) => e,
        });
        if let Ok(Some(commit)) = &r {
            store::made(commit);
            if !matches!(given.as_ref().map(|g| g.came.lock().unwrap_or_else(|e| e.into_inner()).clone()), Some(Came::Before { .. })) {
                came(Came::Made(String::new()));
            }
        }
        r
    }

    /// `r`, which refuses `work` on these books, with the ways out of it, each
    /// tried on them (MODEL.md §5.7).
    pub(crate) fn with_ways(&self, r: store::Refused, work: &Work) -> store::Refused {
        let given = match work {
            Work::Command(argv, _) | Work::Corporate(argv) => argv.clone(),
            Work::Op(op) => crate::command::argv(op, &self.books),
            Work::Undo(name) => vec!["undo".into(), name.clone()],
        };
        self.offered(r, given)
    }

    /// As `with_ways`, of the command `given`.
    pub(crate) fn offered(&self, mut r: store::Refused, given: Vec<String>) -> store::Refused {
        // Itself one tried: only whether it is refused is asked.
        if store::trying() {
            return r;
        }
        let typed = crate::cli::where_read(crate::cli::offer::plain(given));
        let offers = crate::cli::offer::offers(&self.books, &typed, &r.0, |o| crate::cli::tried(self, o));
        let read = |c: Vec<String>| {
            let ops = crate::command::ops(&c, &self.books, None).unwrap_or_default();
            (c, ops)
        };
        r.1 = crate::cli::offer::Ways { typed, offers: offers.into_iter().map(|(o, still)| crate::cli::offer::Way { steps: o.into_iter().map(read).collect(), still }).collect() };
        r
    }

    /// The steps of §5.6, till `c` is made, refused, or waits. `replaces`:
    /// what it replaced where it was given, where that is not here.
    /// `waiting`: it may have been sent before, and is not given up for
    /// what is wrong on this computer.
    fn run(&mut self, c: &mut Change, mut given: Option<Given>, waiting: bool) -> Result<Option<String>> {
        let give_up = |root: &Path, e: anyhow::Error| {
            if !e.is::<NotTaken>() && (!waiting || ended(&e)) {
                home::drop_sent(root);
            }
            e
        };
        // ponytail: a home that moves at each of fifty tries is said so; a
        // lock on it, if books are ever that busy.
        for tries in 0..50 {
            // The home is as it was seen just now, the first time.
            if tries > 0 {
                if let Some(seen) = home::look(&self.root)? {
                    seen.forward(&self.root);
                }
            }
            if self.last()?.is_none() {
                if given.is_none() {
                    let replaces = match self.plan(c, false, &mut vec![]) {
                        Ok(Some(p)) => {
                            c.resolved(self, &p);
                            self.replaces(&p)
                        }
                        // Not defined there, or nothing to change: it replaces nothing.
                        _ => Replaced::new(),
                    };
                    given = Some(Given { replaces, on: Some(self.clone()) });
                }
                *self = Store::open(&self.root)?;
                if let Some(why) = &self.apart {
                    bail!("{why}");
                }
            }
            if let Some(k) = self.line_of(&c.id) {
                home::drop_sent(&self.root);
                return self.made_before(c, k).map(Some);
            }
            let mut warnings = vec![];
            let r = self.changeable().and_then(|()| self.plan(c, true, &mut warnings));
            let Some(p) = r.map_err(|e| give_up(&self.root, e))? else {
                home::drop_sent(&self.root);
                return Ok(None);
            };
            if let Some(Given { replaces: was, on }) = &given {
                let is = self.replaces(&p);
                if is != *was {
                    let then = on.as_ref().map(|o| (o, model::change::parts(&o.books)));
                    let now = model::change::parts(&self.books);
                    let parts: std::collections::BTreeSet<&String> = was.keys().chain(is.keys()).filter(|k| was.get(*k) != is.get(*k)).collect();
                    let differs = Differs(parts.into_iter().map(|k| (k.clone(), then.as_ref().map(|(o, p)| o.part(k, p)), self.part(k, &now))).collect());
                    return Err(give_up(&self.root, differs.into()));
                }
            }
            let who = match &c.who {
                Some(w) => w.clone(),
                None => Who::now(&self.root)?,
            };
            match self.write(p, &c.id, &who) {
                Err(e) if matches!(e.downcast_ref(), Some(NotTaken::Moved)) => continue,
                Err(e) => return Err(give_up(&self.root, e)),
                Ok(commit) => {
                    self.warned = warnings;
                    return Ok(commit);
                }
            }
        }
        home::drop_sent(&self.root);
        bail!("the books' home took another's change each of the fifty times this one was made for it; it is not made")
    }

    /// The log holds `c`, at its line `k` (from 0): made, where that line is
    /// of the same operation, its commit; and these books as it left them.
    fn made_before(&mut self, c: &Change, k: usize) -> Result<String> {
        let (lines, _) = log::read(self.log_text());
        let last = k + 1 == lines.len();
        let commit = self.commits(k + 1, k + 1).pop().unwrap_or_default();
        let before = self.as_of(&format!("{commit}^"))?;
        // The files it wrote, whose bytes its line does not hold.
        let wrote = |p: &Plan| !matches!(c.work, Work::Corporate(_)) || p.puts.iter().all(|(f, b)| repo::git_bytes(&self.root, &format!("{commit}:{f}")).is_ok_and(|was| was == *b));
        let same = match before.plan(c, false, &mut vec![]) {
            Ok(Some(p)) => lines[k].argv().as_deref() == Some(&p.argv[..]) && wrote(&p) && (p.file.is_none() || with_file(c) || p.file.as_deref() == Some(lines[k].file.as_str())),
            _ => false,
        };
        if !same {
            return Err(store::Refused::of(vec![model::Violation::new("OP", "this form was sent before, and what it said then was made; it says something else now, of which nothing is made. The Log shows what was made, and undoes the last change; to make another, open the form again".into())]).into());
        }
        if let Some(g) = repo::given(&c.id) {
            *g.came.lock().unwrap_or_else(|e| e.into_inner()) = Came::Before { last };
        }
        if !last {
            *self = self.as_of(&commit)?;
        }
        Ok(commit)
    }
}

/// Whether `c` has a PDF made for it, whose hash is not given.
fn with_file(c: &Change) -> bool {
    matches!(&c.work, Work::Op(Op::Invoice { .. } | Op::Credit { .. }))
}

/// `current`, before the change `id` is made: what became of one that waited
/// is noted. That one waiting still, `id`, another, is said not to be made.
pub(crate) fn before_this(root: &Path, id: &str) -> Result<()> {
    match current(root) {
        Ok(told) => Ok(told.into_iter().for_each(|t| store::note(t.said))),
        Err(e) if home::waits(root).is_some_and(|w| w != id) => Err(e.context("this command is not made, nor kept: run it again once the change given before it, which waits, is made")),
        Err(e) => Err(e),
    }
}

/// The books at `root` as their home holds them: a change that waits taken
/// through §5.6 first, then HEAD brought forward. What became of it, said.
/// Refused where the home is not reached, or the change waits still.
pub fn current(root: &Path) -> Result<Vec<Told>> {
    let mut told = vec![];
    let Some(mut seen) = home::look(root)? else { return Ok(told) };
    let Some(c) = seen.waits.clone() else {
        seen.forward(root);
        return Ok(told);
    };
    let what = home::what(root, &c);
    let made = seen.again(root, &c)?;
    seen.forward(root);
    if made {
        told.push(Told { made, said: format!("{what}, given before, is made: the books' home holds it") });
        return Ok(told);
    }
    // The home moved on without it, and takes that commit no more.
    let mut s = Store::open(root)?;
    let (mut change, parent) = match Change::read(root, &c, &s)? {
        Ok(read) => read,
        Err(why) => {
            home::drop_sent(root);
            told.push(Told { made, said: format!("{what}, given before, is not made: the books' home moved on without it, and {why}") });
            return Ok(told);
        }
    };
    let was = match parent.plan(&change, false, &mut vec![]) {
        Ok(Some(p)) => parent.replaces(&p),
        _ => Replaced::new(),
    };
    told.push(match s.run(&mut change, Some(Given { replaces: was, on: Some(parent) }), true) {
        // Named by what was made: a number or an id may be another there.
        Ok(commit) => {
            let now = commit.map(|c| home::what(root, &c)).filter(|n| *n != what).map(|n| format!(", as {n}")).unwrap_or_default();
            Told { made: true, said: format!("{what}, given before, is made now{now}, on the books as their home holds them") }
        }
        Err(e) if ended(&e) => Told { made: false, said: format!("{what}, given before, is not made: {e:#}") },
        Err(e) => return Err(e.context(format!("{what}, given before, waits still"))),
    });
    Ok(told)
}

/// After a command was refused in a clone: the books at `root`, whose HEAD
/// was `head` as it was read, brought forward to their home, as what it
/// names may be a change of another's; and that said.
pub(crate) fn behind(root: &Path, head: &str) {
    // Ignored: the refusal stands, and says why.
    let told = current(root).unwrap_or_default();
    told.into_iter().for_each(|t| store::note(t.said));
    let now = crate::files::at(root);
    if now != head {
        let n = repo::git_in(root, &["rev-list", "--count", &format!("{head}..{now}")]).unwrap_or_default();
        let n = n.trim();
        store::note(format!("these books were behind their home by {n} change{}, the last {}, and hold them now: the command was read on the books as they were before", if n == "1" { "" } else { "s" }, home::what(root, &now)));
    }
}

/// The books brought forward to their home before a page reads them, a
/// change that waits made first: what there is to say of it, if anything.
pub fn pull(root: &Path) -> Option<home::Pulled> {
    match current(root) {
        Ok(told) => {
            let made = told.iter().all(|t| t.made);
            (!told.is_empty()).then(|| home::Pulled::Settled(Told { made, said: told.into_iter().map(|t| t.said).collect::<Vec<_>>().join(". ") }))
        }
        Err(e) => Some(home::Pulled::Apart(e.into())),
    }
}
