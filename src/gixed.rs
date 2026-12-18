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
            ["GIT_AUTHOR_", "GIT_COMMITTER_", "GIT_TRACE", "GIT_SSH", "GIT_ADVICE"].iter().any(|p| k.starts_with(p))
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
        use std::io::Read as _;
        plain(dir)?;
        let one = |p: &&str| -> Option<String> {
            let mut f = std::fs::File::open(dir.join(p)).ok()?;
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
            (read == long).then(|| h.try_finalize().ok().map(|id| id.to_string())).flatten()
        };
        files.iter().map(one).collect()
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
