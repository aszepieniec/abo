//! typst: a template and its data made a PDF. Reports and invoices are laid
//! out by their templates; this only writes the data where a template reads
//! it, and runs typst.

use anyhow::{bail, Context as _, Result};
use serde::Serialize;
use std::path::Path;
use std::process::Command;

/// Write `data` where the template reads it and compile the template to `out`:
/// the books' own, or where they hold none, `template_src`, from `.abo/`,
/// which git ignores. Whether it was that: the caller commits it with what
/// was made from it, and nothing is left in the books until it does.
pub fn compile(root: &Path, template_rel: &str, template_src: &str, data_rel: &str, data: &impl Serialize, out: &Path) -> Result<bool> {
    let json = root.join(data_rel);
    std::fs::create_dir_all(json.parent().unwrap())?;
    scratch(&json, &serde_json::to_vec_pretty(data)?)?;
    let theirs = root.join(template_rel);
    if theirs.exists() {
        return typst(root, &theirs, out).map(|()| false);
    }
    let ours = root.join(".abo").join(theirs.file_name().unwrap_or_default());
    scratch(&ours, template_src.as_bytes())?;
    typst(root, &ours, out).map(|()| true)
}

/// A scratch file of abo's own, `.abo/…`.
pub fn scratch(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    crate::store::write_whole(path, bytes, false)
}

/// Compile a template to PDF. The one place abo runs typst.
pub fn typst(root: &Path, template: &Path, out: &Path) -> Result<()> {
    let mut typst = Command::new("typst");
    // A diagnostic on a line of its own, file:line:col: error: ..., not
    // drawn in boxes: the CLI shows only ASCII.
    // A PDF, whatever the path given ends with: typst would write a PNG
    // for `.png`, and fill in a `{p}` in it.
    typst.arg("compile").arg("--format").arg("pdf").arg("--diagnostic-format").arg("short").arg("--root").arg(root);
    // Dated by the operation's stamp, as its commit is.
    if let Ok(s) = crate::repo::Stamp::now(root) {
        typst.arg("--creation-timestamp").arg(s.time.to_string());
    }
    // Beside where it goes, then in its place at once: stopped half way, what
    // was there is as it was. Not where that is no file, as /dev/stdout.
    let file = !out.exists() || out.is_file();
    let part = match file {
        true => crate::store::part_of(out),
        false => out.to_path_buf(),
    };
    // Stopped, it leaves nothing beside it.
    let clear = || file.then(|| std::fs::remove_file(&part));
    let _held = crate::repo::Unstopped::new();
    let result = match crate::repo::waited(typst.arg(template).arg(&part), crate::repo::signals()) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            bail!("typst is not installed; see https://github.com/typst/typst#installation")
        }
        other => match other.context("running typst")? {
            Some(o) => o,
            None => {
                let _ = clear(); // not there yet, there is nothing to take out
                bail!("stopped while typst made the PDF")
            }
        },
    };
    if !result.status.success() {
        let _ = clear(); // typst may have written none
        bail!("typst: {}", in_books(root, String::from_utf8_lossy(&result.stderr).trim()));
    }
    if file {
        std::fs::rename(&part, out).with_context(|| format!("{} could not be written", out.display()))?;
    }
    Ok(())
}

/// What typst `said`, a file of the books named by its path in them: on
/// Windows typst gives the whole one, `\\?\C:\…`.
fn in_books(root: &Path, said: &str) -> String {
    let Ok(root) = std::fs::canonicalize(root) else { return said.into() };
    let root = format!("{}{}", root.display(), std::path::MAIN_SEPARATOR);
    let line = |l: &str| match l.strip_prefix(&root).and_then(|l| l.split_once(':')) {
        Some((file, rest)) => format!("{}:{rest}", crate::repo::slashed(Path::new(file))),
        None => l.into(),
    };
    said.lines().map(line).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_file_of_the_books_is_named_by_its_path_in_them() {
        let root = std::fs::canonicalize(env!("CARGO_MANIFEST_DIR")).unwrap();
        let file = root.join("templates").join("invoice.typ");
        let said = format!("{}:138:9: error: unclosed delimiter\nelsewhere.typ:1:2: error: x", file.display());
        assert_eq!(super::in_books(&root, &said), "templates/invoice.typ:138:9: error: unclosed delimiter\nelsewhere.typ:1:2: error: x");
    }
}
