//! The making of a change (MODEL.md §5.6): worked out on the books' commit,
//! and committed on it. One abo at a time changes the books, and what other
//! copies of them hold is git's, and whoever runs it.

use crate::log;
use crate::model::{self, Books, Op};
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

impl Change {
    /// A change given now, by whoever runs this.
    pub fn new(work: Work, files: Vec<(String, Vec<u8>)>) -> Result<Change> {
        Ok(Change { id: store::change_id()?, work, files })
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
        for (i, op) in ops.iter().enumerate() {
            let mut op = op.clone();
            let mut next = match model::apply(&n, &op, today()?) {
                Ok(next) => next,
                // Refused, and the ops after it judged all the same on the
                // books it would make: each rule broken is named (§5.7).
                Err(mut v) => {
                    let mut k = n.clone();
                    if model::apply_in_place(&mut k, &op).is_ok() {
                        for later in &ops[i + 1..] {
                            match model::apply(&k, later, today()?) {
                                Ok(after) => k = after,
                                Err(more) => {
                                    v.extend(more.into_iter().filter(|x| !v.iter().any(|y| y.code == x.code && y.what == x.what)).collect::<Vec<_>>());
                                    if model::apply_in_place(&mut k, later).is_err() {
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    return Err(self.held(v));
                }
            };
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
        let commit = self.make_change(Change::new(work, files)?)?;
        Ok(Made { commit, ops })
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
    /// where it changes nothing. These books are then those with it.
    pub(crate) fn make_change(&mut self, mut c: Change) -> Result<Option<String>> {
        if let Work::Op(op) = &mut c.work {
            *op = model::change::lean(op.clone(), &self.books, today()?);
        }
        if store::trying() {
            return Ok(self.plan(&c, false, &mut vec![])?.and_then(|p| self.tried(p)));
        }
        let given = repo::given(&c.id);
        let came = |x: Came| given.iter().for_each(|g| *g.came.lock().unwrap_or_else(|e| e.into_inner()) = x.clone());
        let r = self.run(&c);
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

    /// `c` made on the books' commit, or refused; or, where the log holds it
    /// already, as it is there (MODEL.md §5.6).
    fn run(&mut self, c: &Change) -> Result<Option<String>> {
        // Read as they were at another commit, a page's shown say.
        if self.last()?.is_none() {
            *self = Store::open(&self.root)?;
        }
        if let Some(k) = self.line_of(&c.id) {
            return self.made_before(c, k).map(Some);
        }
        self.changeable()?;
        let mut warnings = vec![];
        let Some(p) = self.plan(c, true, &mut warnings)? else { return Ok(None) };
        let commit = self.write(p, &c.id, &Who::now(&self.root)?)?;
        self.warned = warnings;
        Ok(commit)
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
