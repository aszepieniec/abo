//! What abo only reads of git, read by gix in this process rather than by a
//! git started for it: the same bytes git would write, or None, for git
//! itself to be asked. None wherever gix might read otherwise than git, and
//! wherever git would refuse, so that what is refused is said in git's words.
//! Whatever changes the repository is git's alone.

#[cfg(not(all(unix, feature = "gix")))]
mod by_gix {
    pub fn read(_: &std::path::Path, _: &[&str]) -> Option<Vec<u8>> {
        None
    }
    pub fn hashes(_: &std::path::Path, _: &[&str]) -> Option<Vec<String>> {
        None
    }
}

#[cfg(all(unix, feature = "gix"))]
mod by_gix {
    use std::path::Path;

    /// The repository at `dir`, where it is plain: `.git` a directory of its
    /// own, all of it this user's, in git's first format, nothing of where it
    /// keeps what set by the environment, and no commit standing for another.
    fn plain(dir: &Path) -> Option<gix::Repository> {
        use std::os::unix::fs::MetadataExt as _;
        // Of git's variables those that bear on no answer here; any other,
        // one of a git to come too, is for git to read.
        let known = |k: &str| {
            ["GIT_AUTHOR_", "GIT_COMMITTER_", "GIT_TRACE", "GIT_SSH", "GIT_ADVICE", "GIT_HTTP_"].iter().any(|p| k.starts_with(p))
                || ["GIT_CONFIG_GLOBAL", "GIT_CONFIG_SYSTEM", "GIT_CONFIG_NOSYSTEM", "GIT_OPTIONAL_LOCKS", "GIT_TERMINAL_PROMPT", "GIT_ASKPASS", "GIT_EDITOR", "GIT_SEQUENCE_EDITOR", "GIT_PAGER", "GIT_CEILING_DIRECTORIES", "GIT_EXEC_PATH", "GIT_MERGE_AUTOEDIT", "GIT_PROMPT_DISABLED"].contains(&k)
        };
        if std::env::vars_os().any(|(k, _)| k.to_str().is_some_and(|k| k.starts_with("GIT_") && !known(k))) {
            return None;
        }
        let git = dir.join(".git");
        let me = nix::unistd::geteuid().as_raw();
        if !std::fs::symlink_metadata(&git).ok()?.is_dir() || [dir, &git].iter().any(|p| std::fs::metadata(p).map_or(true, |m| m.uid() != me)) {
            return None;
        }
        if ["shallow", "info/grafts", "refs/replace", "commondir"].iter().any(|p| git.join(p).exists()) || std::fs::read(git.join("packed-refs")).is_ok_and(|b| b.windows(13).any(|w| w == b"refs/replace/")) {
            return None;
        }
        let repo = gix::open_opts(&git, gix::open::Options::isolated().open_path_as_is(true).bail_if_untrusted(true)).ok()?;
        let config = repo.config_snapshot();
        let set = |k: &str| config.string(k).is_some();
        let first = config.integer("core.repositoryFormatVersion").unwrap_or(0) == 0;
        if !first || set("core.worktree") || set("include.path") || config.boolean("core.bare") == Some(true) {
            return None;
        }
        drop(config);
        Some(repo)
    }

    /// Whether `p` is a path as git keeps one, from the root: no pattern, and
    /// nothing in it to be worked out.
    fn path(p: &str) -> bool {
        !p.starts_with(':') && !p.contains(['*', '?', '[', '\\']) && p.split('/').all(|s| !["", ".", ".."].contains(&s))
    }

    /// Whether `p` is one of `paths`, or under one; all are where none is given.
    fn under(paths: &[&str], p: &[u8]) -> bool {
        paths.is_empty() || paths.iter().any(|a| p.strip_prefix(a.as_bytes()).is_some_and(|rest| rest.is_empty() || rest[0] == b'/'))
    }

    fn commit<'r>(repo: &'r gix::Repository, dir: &Path, rev: &str) -> Option<gix::Commit<'r>> {
        let full = |r: &str| r.len() == 40 && r.bytes().all(|b| b.is_ascii_hexdigit());
        let id = match rev {
            "HEAD" => crate::repo::read_ref(dir, &["rev-parse", "HEAD"])?.trim().to_string(),
            r if full(r) => r.to_string(),
            _ => return None,
        };
        repo.find_commit(gix::ObjectId::from_hex(id.as_bytes()).ok()?).ok()
    }

    /// A commit's message, as `%B` gives it.
    fn message(c: &gix::Commit) -> Option<Vec<u8>> {
        // One said to be in another encoding git writes in this one.
        let m = c.decode().ok().filter(|d| d.encoding.is_none())?.message.to_vec();
        (!m.contains(&0)).then_some(m)
    }

    fn answer(dir: &Path, args: &[&str]) -> Option<Vec<u8>> {
        match args {
            ["show", spec] => {
                let (rev, p) = spec.split_once(':').filter(|(_, p)| path(p))?;
                let repo = plain(dir)?;
                let entry = commit(&repo, dir, rev)?.tree().ok()?.lookup_entry_by_path(p).ok()??;
                let mut held = entry.object().ok().filter(|o| o.kind == gix::object::Kind::Blob)?;
                Some(std::mem::take(&mut held.data))
            }
            ["config", "-z", "--list"] => settings(dir),
            ["--literal-pathspecs", "check-attr", "-z", "text", "eol", "crlf", "--", files @ ..] if files.iter().all(|f| path(&f.replace([':', '*', '?', '[', '\\'], "_"))) => {
                let repo = plain(dir)?;
                unattributed(&repo, dir, files.iter().map(|f| f.as_bytes()))?;
                Some(files.iter().flat_map(|f| ["text", "eol", "crlf"].map(|a| format!("{f}\0{a}\0unspecified\0"))).collect::<String>().into_bytes())
            }
            ["status", "--porcelain", "-z", untracked @ ("--untracked-files=no" | "--untracked-files=all"), "--", paths @ ..] if !paths.is_empty() && paths.iter().all(|p| path(p)) => {
                unchanged(dir, paths, untracked.ends_with("all"))?;
                Some(vec![])
            }
            ["diff-tree", "--name-only", "-r", "-z", old, new] => {
                let repo = plain(dir)?;
                differing(&repo, root(&repo, dir, old)?, root(&repo, dir, new)?)
            }
            // What the last commit changed: of a merge, and of the first, git
            // says nothing.
            ["diff-tree", "--no-commit-id", "--name-only", "-z", "-r", "HEAD"] => {
                let repo = plain(dir)?;
                let c = commit(&repo, dir, "HEAD")?;
                let up: Vec<_> = c.parent_ids().map(|p| p.detach()).collect();
                let [up] = up[..] else { return Some(vec![]) };
                let up = repo.find_commit(up).ok()?.tree_id().ok()?.detach();
                differing(&repo, up, c.tree_id().ok()?.detach())
            }
            ["ls-files", "-z"] => files(dir, &[]),
            ["ls-files", "-z", "--", paths @ ..] if paths.iter().all(|p| path(p)) => files(dir, paths),
            ["ls-tree", "-r", "-z", rev, "--", paths @ ..] if paths.iter().all(|p| path(p)) => {
                let mut out = vec![];
                for (p, mode, kind, id) in tree(dir, rev, paths)? {
                    out.extend(format!("{mode:06o} {kind} {id}\t").bytes().chain(p).chain([0]));
                }
                Some(out)
            }
            ["ls-tree", "-r", "--name-only", rev, "--", paths @ ..] if paths.iter().all(|p| path(p)) => {
                let mut out = vec![];
                for (p, ..) in tree(dir, rev, paths)? {
                    // A name git would write in quotes.
                    if p.iter().any(|b| !(b' '..=b'~').contains(b) || [b'"', b'\\'].contains(b)) {
                        return None;
                    }
                    out.extend(p.into_iter().chain([b'\n']));
                }
                Some(out)
            }
            ["log", "--first-parent", "-z", "--format=%H%x01%B", rev, "--"] => {
                let repo = plain(dir)?;
                let mut at = commit(&repo, dir, rev)?;
                let mut out = vec![];
                loop {
                    out.extend(format!("{}\x01", at.id).bytes().chain(message(&at)?).chain([0]));
                    let Some(up) = at.parent_ids().next().map(|p| p.detach()) else { return Some(out) };
                    at = repo.find_commit(up).ok()?;
                }
            }
            ["log", "-1", "--format=%B", rev] => {
                let repo = plain(dir)?;
                let m = message(&commit(&repo, dir, rev)?)?;
                Some(m.into_iter().chain([b'\n']).collect())
            }
            _ => None,
        }
    }

    /// The paths git tracks, NUL after each. None where one is not a file's
    /// own, in an index kept sparse.
    fn files(dir: &Path, paths: &[&str]) -> Option<Vec<u8>> {
        let repo = plain(dir)?;
        let index = repo.open_index().ok().filter(|i| !i.is_sparse())?;
        let mut out = vec![];
        for e in index.entries() {
            let p: &[u8] = e.path(&index);
            if under(paths, p) {
                out.extend(p.iter().copied().chain([0]));
            }
        }
        Some(out)
    }

    type Entry = (Vec<u8>, u32, &'static str, gix::ObjectId);

    /// The files `rev`'s tree holds under `paths`, in git's order: of their
    /// paths, byte by byte. None where another repository is among them.
    fn tree(dir: &Path, rev: &str, paths: &[&str]) -> Option<Vec<Entry>> {
        let repo = plain(dir)?;
        let root = commit(&repo, dir, rev)?.tree_id().ok()?.detach();
        held(&repo, root, paths)
    }

    /// The tree `rev` names: a commit's, or itself one.
    fn root(repo: &gix::Repository, dir: &Path, rev: &str) -> Option<gix::ObjectId> {
        match commit(repo, dir, rev) {
            Some(c) => Some(c.tree_id().ok()?.detach()),
            None => Some(repo.find_tree(gix::ObjectId::from_hex(rev.as_bytes()).ok()?).ok()?.id),
        }
    }

    /// The files two trees hold otherwise than each other, NUL after each.
    fn differing(repo: &gix::Repository, old: gix::ObjectId, new: gix::ObjectId) -> Option<Vec<u8>> {
        use std::collections::BTreeSet;
        let (old, new): (BTreeSet<Entry>, BTreeSet<Entry>) = (held(repo, old, &[])?.into_iter().collect(), held(repo, new, &[])?.into_iter().collect());
        let paths: BTreeSet<&[u8]> = old.symmetric_difference(&new).map(|e| e.0.as_slice()).collect();
        Some(paths.into_iter().flat_map(|p| p.iter().copied().chain([0])).collect())
    }

    /// The files tree `root` holds under `paths`, as `tree` gives them.
    fn held(repo: &gix::Repository, root: gix::ObjectId, paths: &[&str]) -> Option<Vec<Entry>> {
        let mut out = vec![];
        let mut todo = vec![(vec![], root)];
        while let Some((at, id)) = todo.pop() {
            for e in repo.find_tree(id).ok()?.decode().ok()?.entries {
                let p: Vec<u8> = at.iter().chain(e.filename.iter()).copied().collect();
                if e.mode.is_tree() {
                    // Into a tree under one asked for, or on the way to one.
                    let within: Vec<u8> = p.iter().copied().chain([b'/']).collect();
                    if under(paths, &p) || paths.iter().any(|a| a.as_bytes().starts_with(&within)) {
                        todo.push((within, e.oid.to_owned()));
                    }
                } else if e.mode.is_commit() {
                    return None;
                } else if under(paths, &p) {
                    out.push((p, u32::from(e.mode.value()), "blob", e.oid.to_owned()));
                }
            }
        }
        out.sort();
        Some(out)
    }

    /// `hash-object --no-filters` of each of `files`.
    pub fn hashes(dir: &Path, files: &[&str]) -> Option<Vec<String>> {
        plain(dir)?;
        files.iter().map(|p| hash(&dir.join(p)).map(|id| id.to_string())).collect()
    }

    /// The name git gives a file's bytes as they are.
    fn hash(file: &Path) -> Option<gix::ObjectId> {
        use std::io::Read as _;
        let mut f = std::fs::File::open(file).ok()?;
        let long = f.metadata().ok()?.len();
        let mut h = gix::hash::hasher(gix::hash::Kind::Sha1);
        h.update(format!("blob {long}\0").as_bytes());
        let (mut read, mut part) = (0, vec![0; 1 << 16]);
        loop {
            match f.read(&mut part).ok()? {
                0 => break,
                n => {
                    h.update(&part[..n]);
                    read += n as u64;
                }
            }
        }
        // Written to meanwhile: for git to read.
        (read == long).then(|| h.try_finalize().ok()).flatten()
    }

    /// Where git keeps what is set for the whole machine and for this user:
    /// `/etc`, and the directories that hold `git/config` and `.gitconfig`.
    /// None where the git abo runs may keep the first elsewhere.
    fn outside() -> Option<(&'static Path, std::path::PathBuf, std::path::PathBuf)> {
        if !cfg!(target_os = "linux") || crate::repo::git_path() != "/usr/bin/git" || std::env::vars_os().any(|(k, _)| k.to_str().is_some_and(|k| k.starts_with("GIT_CONFIG"))) {
            return None;
        }
        let home = std::path::PathBuf::from(std::env::var_os("HOME").filter(|h| !h.is_empty())?);
        let xdg = std::env::var_os("XDG_CONFIG_HOME").filter(|d| !d.is_empty()).map_or_else(|| home.join(".config"), std::path::PathBuf::from);
        Some((Path::new("/etc"), xdg.join("git"), home))
    }

    /// Every setting git has here, as `config -z --list` writes them, with
    /// those abo gives it last. None where one file names another.
    fn settings(dir: &Path) -> Option<Vec<u8>> {
        if std::env::var_os("ABO_TRYING").is_some() {
            return None;
        }
        plain(dir)?;
        let (etc, xdg, home) = outside()?;
        let mut out = vec![];
        for file in [etc.join("gitconfig"), xdg.join("config"), home.join(".gitconfig"), dir.join(".git/config")] {
            let text = match std::fs::read(&file) {
                Ok(t) => t,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(_) => return None,
            };
            let held = gix::config::File::from_bytes_no_includes(&text, gix::config::file::Metadata::api(), Default::default()).ok()?;
            for s in held.sections() {
                let (header, body) = (s.header(), s.body());
                let section = header.name().to_string().to_lowercase();
                // `[a.b]`, the old way to write a name between; a copy's own file.
                if header.is_legacy() || section.starts_with("include") || section == "extensions" {
                    return None;
                }
                let between = header.subsection_name().map(|n| n.to_vec());
                let names: Vec<String> = body.value_names().collect();
                for (i, n) in names.iter().enumerate() {
                    let alike = |m: &&String| m.eq_ignore_ascii_case(n);
                    let values = body.values(n);
                    // One given with no value reads as an empty one, and git
                    // tells the two apart.
                    if values.len() != names.iter().filter(alike).count() || values.iter().any(|v| v.is_empty()) {
                        return None;
                    }
                    out.extend(section.bytes().chain([b'.']));
                    if let Some(b) = &between {
                        out.extend(b.iter().copied().chain([b'.']));
                    }
                    out.extend(n.to_lowercase().bytes().chain([b'\n']));
                    out.extend(values[names[..i].iter().filter(alike).count()].iter().copied().chain([0]));
                }
            }
        }
        for kv in crate::repo::FIXED {
            let (k, v) = kv.split_once('=')?;
            out.extend(format!("{}\n{v}\0", k.to_lowercase()).bytes());
        }
        Some(out)
    }

    /// Nothing gives any of `files` an attribute: no file of them is there.
    fn unattributed<'a>(repo: &gix::Repository, dir: &Path, files: impl Iterator<Item = &'a [u8]>) -> Option<()> {
        use std::os::unix::ffi::OsStrExt as _;
        let there = |p: std::path::PathBuf| p.symlink_metadata().is_ok();
        let (etc, xdg, _) = outside()?;
        let set = settings(dir)?;
        if set.split(|b| *b == 0).any(|s| s.starts_with(b"core.attributesfile\n") || s.starts_with(b"attr.")) || there(etc.join("gitattributes")) || there(xdg.join("attributes")) || there(dir.join(".git/info/attributes")) {
            return None;
        }
        // One in the index alone is read too.
        let index = repo.open_index().ok().filter(|i| !i.is_sparse())?;
        if index.entries().iter().any(|e| e.path(&index).ends_with(b".gitattributes")) {
            return None;
        }
        let within: std::collections::BTreeSet<&Path> = files.flat_map(|f| Path::new(std::ffi::OsStr::from_bytes(f)).ancestors().skip(1)).collect();
        within.into_iter().all(|d| !there(dir.join(d).join(".gitattributes"))).then_some(())
    }

    /// Nothing under `paths` differs between HEAD, the index and the disk,
    /// nor, where `all`, is there a file besides. None wherever something
    /// does, or may: what, is for git to say.
    fn unchanged(dir: &Path, paths: &[&str], all: bool) -> Option<()> {
        use gix::index::entry::{Flags, Stat};
        use std::os::unix::ffi::OsStrExt as _;
        use std::os::unix::fs::MetadataExt as _;
        let repo = plain(dir)?;
        if settings(dir)?.split(|b| *b == 0).any(|s| [&b"core.filemode\nfalse"[..], b"core.filemode\nno", b"core.filemode\n0", b"core.filemode\noff", b"core.filemode\n\0"].contains(&s)) {
            return None;
        }
        let index = repo.open_index().ok().filter(|i| !i.is_sparse())?;
        let staged: Vec<(&[u8], _)> = index.entries().iter().map(|e| (AsRef::<[u8]>::as_ref(e.path(&index)), e)).filter(|(p, _)| under(paths, p)).collect();
        let head = tree(dir, "HEAD", paths)?;
        if staged.len() != head.len() || !staged.iter().zip(&head).all(|((p, e), (q, mode, _, id))| *p == &q[..] && e.mode.bits() == *mode && e.id == *id) {
            return None;
        }
        unattributed(&repo, dir, staged.iter().map(|(p, _)| *p))?;
        let on_disk = |p: &[u8]| dir.join(std::ffi::OsStr::from_bytes(p));
        // As git's own stat: one written since the index was, or as it was,
        // is read; and one whose stat git kept less of.
        let by = gix::index::entry::stat::Options { trust_ctime: true, check_stat: true, use_nsec: true, use_stdev: false };
        for (p, e) in &staged {
            if e.flags.intersects(Flags::STAGE_MASK | Flags::ASSUME_VALID | Flags::INTENT_TO_ADD | Flags::SKIP_WORKTREE) {
                return None;
            }
            let file = on_disk(p);
            let m = std::fs::symlink_metadata(&file).ok().filter(|m| m.is_file())?;
            if e.mode.bits() != if m.mode() & 0o100 != 0 { 0o100755 } else { 0o100644 } {
                return None;
            }
            let now = Stat::from_fs(&gix::index::fs::Metadata::from_path_no_follow(&file).ok()?).ok()?;
            if (!e.stat.matches(&now, by) || e.stat.is_racy(index.timestamp(), by)) && hash(&file)? != e.id {
                return None;
            }
        }
        if all {
            let known: std::collections::BTreeSet<&[u8]> = staged.iter().map(|(p, _)| *p).collect();
            let mut todo: Vec<Vec<u8>> = paths.iter().map(|p| p.as_bytes().to_vec()).collect();
            while let Some(p) = todo.pop() {
                let at = on_disk(&p);
                match std::fs::symlink_metadata(&at) {
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Ok(m) if m.is_dir() => {
                        for e in std::fs::read_dir(&at).ok()? {
                            todo.push([&p[..], b"/", e.ok()?.file_name().as_bytes()].concat());
                        }
                    }
                    Ok(_) if known.contains(&p[..]) => {}
                    _ => return None,
                }
            }
        }
        Some(())
    }

    pub fn read(dir: &Path, args: &[&str]) -> Option<Vec<u8>> {
        let said = answer(dir, args)?;
        #[cfg(feature = "gix-check")]
        {
            let out = crate::repo::git().current_dir(dir).args(args).output().unwrap();
            // One killed, as a test of interruptions does, gave no answer.
            assert!(out.status.code().is_none() || out.status.success() && out.stdout == said, "gix and git differ on {args:?} in {}:\n{}\n--\n{}", dir.display(), String::from_utf8_lossy(&said), String::from_utf8_lossy(&out.stdout));
        }
        Some(said)
    }
}

pub(crate) use by_gix::{hashes, read};

#[cfg(all(test, unix, feature = "gix"))]
mod tests {
    use crate::repo;
    use std::path::Path;

    /// Every question gix is asked, of `dir`: each one it answers it answers
    /// as git does, byte for byte. How many it answered.
    fn alike(dir: &Path) -> usize {
        let git = |args: &[&str]| repo::git().current_dir(dir).args(args).output().unwrap();
        let head = String::from_utf8(git(&["rev-parse", "HEAD"]).stdout).unwrap().trim().to_string();
        let some = ["bills", "a.txt", "journal/2026", "none", "jour"];
        let mut asked: Vec<Vec<String>> = vec![];
        let mut ask = |a: &[&str]| asked.push(a.iter().map(|s| s.to_string()).collect());
        ask(&["ls-files", "-z"]);
        ask(&[&["ls-files", "-z", "--"][..], &some].concat());
        ask(&["config", "-z", "--list"]);
        ask(&["--literal-pathspecs", "check-attr", "-z", "text", "eol", "crlf", "--", "a.txt", "journal/2026/x", "bills/ä b.pdf", "none"]);
        for u in ["no", "all"] {
            ask(&["status", "--porcelain", "-z", &format!("--untracked-files={u}"), "--", "bills", "a.txt", "journal", "none"]);
            ask(&["status", "--porcelain", "-z", &format!("--untracked-files={u}"), "--", "a.txt", "journal.x"]);
        }
        let up = String::from_utf8(git(&["rev-parse", "-q", "--verify", "HEAD~1"]).stdout).unwrap().trim().to_string();
        let tree = String::from_utf8(git(&["rev-parse", "HEAD^{tree}"]).stdout).unwrap().trim().to_string();
        ask(&["diff-tree", "--name-only", "-r", "-z", &up, &tree]);
        ask(&["diff-tree", "--no-commit-id", "--name-only", "-z", "-r", "HEAD"]);
        for rev in ["HEAD", &head, "HEAD~1", "none"] {
            for paths in [&some[..], &[]] {
                ask(&[&["ls-tree", "-r", "-z", rev, "--"][..], paths].concat());
                ask(&[&["ls-tree", "-r", "--name-only", rev, "--"][..], paths].concat());
            }
            ask(&["log", "--first-parent", "-z", "--format=%H%x01%B", rev, "--"]);
            ask(&["log", "-1", "--format=%B", rev]);
            for p in ["a.txt", "journal/2026/x", "journal", "bills/ä b.pdf", "link", "none", "a.txt/b", "./a.txt", ""] {
                ask(&["show", &format!("{rev}:{p}")]);
            }
        }
        let mut n = 0;
        for a in &asked {
            let a: Vec<&str> = a.iter().map(String::as_str).collect();
            if let Some(said) = super::read(dir, &a) {
                let o = git(&a);
                assert!(o.status.success() && said == o.stdout, "{a:?} in {}:\n{}\n--\n{}", dir.display(), String::from_utf8_lossy(&said), String::from_utf8_lossy(&o.stdout));
                n += 1;
            }
        }
        let there: Vec<&str> = ["a.txt", "bills/ä b.pdf", "empty"].into_iter().filter(|p| dir.join(p).is_file()).collect();
        if let Some(h) = super::hashes(dir, &there) {
            for (p, h) in there.iter().zip(h) {
                assert_eq!(String::from_utf8(git(&["hash-object", "--no-filters", "--", p]).stdout).unwrap().trim(), h, "{p}");
            }
        }
        n
    }

    /// What gix reads is what git says, in books plain and odd: no commit
    /// yet, files staged, taken out and in conflict, packed, messages of
    /// every shape, merged. And where git reads more than gix is let to, or
    /// refuses, gix says nothing: a commit standing for another, a history
    /// cut short, a worktree's books, SHA-256, a variable of git's set.
    #[test]
    fn gix_reads_what_git_says() {
        let base = std::env::temp_dir().join(format!("abo-gixed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let dir = base.join("books");
        std::fs::create_dir_all(&dir).unwrap();
        let run = |dir: &Path, args: &[&str]| {
            let who = [("GIT_AUTHOR_NAME", "t"), ("GIT_AUTHOR_EMAIL", "t@x.test"), ("GIT_COMMITTER_NAME", "t"), ("GIT_COMMITTER_EMAIL", "t@x.test")];
            repo::git().current_dir(dir).args(args).envs(who).output().unwrap()
        };
        let git = |args: &[&str]| {
            let o = run(&dir, args);
            assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
            String::from_utf8_lossy(&o.stdout).trim().to_string()
        };
        let write = |p: &str, b: &[u8]| {
            std::fs::create_dir_all(dir.join(p).parent().unwrap()).unwrap();
            std::fs::write(dir.join(p), b).unwrap();
        };
        git(&["init", "-q", "-b", "master"]);
        alike(&dir);
        write("a.txt", b"one\r\n");
        write("a.txt.b", b"beside it");
        write("journal/2026/x", b"deep\0bytes\xff");
        write("journal.x", b"sorted between");
        write("empty", b"");
        git(&["add", "-A"]);
        alike(&dir);
        git(&["commit", "-q", "-m", "One"]);
        // 2 of the index, 4 of each of HEAD and its full name, and 2 files there of each.
        assert!(alike(&dir) >= 14);
        write("bills/ä b.pdf", &vec![7; 200_000]);
        std::os::unix::fs::symlink("a.txt", dir.join("link")).unwrap();
        git(&["add", "-A"]);
        git(&["update-index", "--chmod=+x", "a.txt"]);
        alike(&dir);
        for m in ["Two\n\nbody\n\n\n", "\n\n  led by blanks", "no end", "", "ü ﬁ\r\nline"] {
            git(&["commit", "-q", "--allow-empty", "--allow-empty-message", "--cleanup=verbatim", "-m", m]);
            assert!(alike(&dir) >= 12, "{m:?}");
        }
        git(&["-c", "i18n.commitEncoding=ISO-8859-1", "commit", "-q", "--allow-empty", "-m", "Latin"]);
        alike(&dir);
        // A merge, and a conflict: a path in the index at three stages.
        git(&["checkout", "-q", "-b", "side", "HEAD~2"]);
        write("a.txt", b"side\n");
        git(&["commit", "-q", "-am", "Side"]);
        git(&["checkout", "-q", "master"]);
        write("a.txt", b"master\n");
        git(&["commit", "-q", "-am", "Master"]);
        assert!(!run(&dir, &["merge", "-q", "side"]).status.success());
        assert!(alike(&dir) >= 12);
        git(&["add", "-A"]);
        git(&["commit", "-q", "-m", "Merged"]);
        git(&["rm", "-q", "journal/2026/x"]);
        assert!(alike(&dir) >= 12);
        git(&["reset", "-q", "--hard"]);
        // Nothing changed: said of every file, then of all but what differs,
        // an edit as long as what was there, made in the same instant, too.
        let status = |u: &str| super::read(&dir, &["status", "--porcelain", "-z", &format!("--untracked-files={u}"), "--", "bills", "a.txt", "journal"]);
        // Said at all only where git's settings are read here, on Linux: on a
        // Mac each is git's to say.
        let reads = super::read(&dir, &["config", "-z", "--list"]).is_some();
        let said = |a: bool| (a && reads).then(Vec::new);
        let clean = |a: bool| {
            alike(&dir);
            assert_eq!((status("no"), status("all")), (said(a), said(a)));
        };
        clean(true);
        let held = std::fs::read(dir.join("a.txt")).unwrap();
        write("a.txt", &held.iter().map(|b| b ^ 1).collect::<Vec<_>>());
        clean(false);
        write("a.txt", &held);
        clean(true);
        let mode = |m: u32| std::fs::set_permissions(dir.join("a.txt"), std::os::unix::fs::PermissionsExt::from_mode(m)).unwrap();
        let was = std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(dir.join("a.txt")).unwrap().permissions());
        mode(was ^ 0o100);
        clean(false);
        mode(was);
        std::fs::remove_file(dir.join("a.txt")).unwrap();
        clean(false);
        write("a.txt", b"staged");
        git(&["add", "a.txt"]);
        clean(false);
        git(&["reset", "-q", "--hard"]);
        git(&["update-index", "--assume-unchanged", "a.txt"]);
        clean(false);
        git(&["update-index", "--no-assume-unchanged", "a.txt"]);
        write("bills/new", b"not tracked");
        alike(&dir);
        assert_eq!((status("no"), status("all")), (said(true), None));
        std::fs::remove_file(dir.join("bills/new")).unwrap();
        std::fs::create_dir_all(dir.join("bills/empty")).unwrap();
        clean(true);
        // Attributes, wherever given, are git's to read.
        for at in [".gitattributes", "journal/2026/.gitattributes", ".git/info/attributes"] {
            write(at, b"* text eol=crlf\n");
            alike(&dir);
            assert!(super::read(&dir, &["--literal-pathspecs", "check-attr", "-z", "text", "eol", "crlf", "--", "journal/2026/x"]).is_none() && status("no").is_none(), "{at}");
            std::fs::remove_file(dir.join(at)).unwrap();
        }
        // Settings as they come: given twice, a name between in its own
        // case, quoted, over two lines; and one with no value, or of another
        // file's, not read by gix.
        let plain = std::fs::read(dir.join(".git/config")).unwrap();
        let list = |more: &str| {
            write(".git/config", &[&plain[..], more.as_bytes()].concat());
            alike(&dir);
            super::read(&dir, &["config", "-z", "--list"]).is_some()
        };
        // Where this computer's own settings let gix read any.
        if list("") {
            assert!(list("[Push]\n\tpushOption = one\n\tPushOption = two\n[branch \"Some.B\\\"r\"]\n\tmerge = \"a # b\" c ; said\n\tx = a\\tb\\\n  more\n[push]\n\tpushoption = three\n"));
            for odd in ["[a]\n\tb\n", "[a]\n\tb =\n", "[a]\n\tb\n\tb = 1\n", "[a.B]\n\tc = 1\n", "[include]\n\tpath = other\n", "[includeIf \"gitdir:/\"]\n\tpath = other\n"] {
                assert!(!list(odd), "{odd}");
            }
        }
        write(".git/config", &plain);
        git(&["config", "core.fileMode", "false"]);
        clean(false);
        git(&["config", "core.fileMode", "true"]);
        // Packed, refs and all: HEAD's commit by its name at least.
        git(&["gc", "-q"]);
        assert!(alike(&dir) >= 8);

        // Nothing said where git is to say it.
        let none = |dir: &Path, why: &str| assert_eq!(alike(dir), 0, "{why}");
        git(&["worktree", "add", "-q", "../tree", "side"]);
        none(&base.join("tree"), "a worktree");
        none(&dir.join("journal"), "under the root");
        let url = format!("file://{}", dir.display());
        assert!(run(&base, &["clone", "-q", "--depth", "1", &url, "cut"]).status.success());
        none(&base.join("cut"), "cut short");
        assert!(run(&base, &["init", "-q", "--object-format=sha256", "long"]).status.success());
        std::fs::write(base.join("long/a.txt"), "x").unwrap();
        run(&base.join("long"), &["add", "-A"]);
        run(&base.join("long"), &["commit", "-q", "-m", "One"]);
        none(&base.join("long"), "SHA-256");
        git(&["replace", "HEAD", "HEAD~1"]);
        none(&dir, "a commit standing for another");
        git(&["pack-refs", "--all"]);
        none(&dir, "the same, packed");
        std::fs::remove_dir_all(&base).unwrap();
    }
}
