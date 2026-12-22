//! The command line: what clap reads, what each command does, and the
//! questions it asks on the terminal.

pub(crate) mod arg;
pub(crate) mod args;
pub(crate) mod partners;
pub(crate) mod ops;
pub mod offer;
mod prompt;
pub(crate) mod run;

pub(crate) use args::{command, Cli};
#[cfg(test)]
pub(crate) use args::PASSED_HELP;
pub(crate) use run::{run, tried};
pub use prompt::{confirm, NI};

/// The files a command read to file them, each by the start of its hash, as
/// its path in the books has it, and by the path it was given at.
static READ: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(vec![]);

/// The bytes of the file at `path`, given to be filed.
pub(crate) fn read(path: &std::path::Path) -> anyhow::Result<Vec<u8>> {
    use anyhow::Context as _;
    let bytes = std::fs::read(path).with_context(|| format!("{}", path.display()))?;
    crate::store::sniff(&bytes).with_context(|| format!("{}", path.display()))?;
    let start = crate::store::sha256(&bytes).chars().take(8).collect();
    READ.lock().unwrap_or_else(|e| e.into_inner()).push((start, path.to_string_lossy().into_owned()));
    Ok(bytes)
}

/// `words` with each file this command read named where it was read: the
/// books, which refused it, hold it nowhere.
pub(crate) fn where_read(words: Vec<String>) -> Vec<String> {
    let read = READ.lock().unwrap_or_else(|e| e.into_inner());
    let at = |v: &str| read.iter().find(|(h, _)| ["bills/", "invoices/", "contracts/"].iter().any(|d| v.starts_with(d)) && v.contains(&format!("-{h}."))).map(|(_, p)| p.clone());
    words
        .into_iter()
        .map(|w| match w.split_once('=') {
            Some((f, v)) if f.starts_with("--") => at(v).map_or(w.clone(), |p| format!("{f}={p}")),
            _ => at(&w).unwrap_or(w),
        })
        .collect()
}

/// `words` without the flags every command takes, which say nothing of what
/// it asks for. ponytail: one of these as another flag's value, `--item
/// --json`, is left out too; nothing it could mean is a value abo takes.
pub(crate) fn own(words: Vec<String>) -> Vec<String> {
    let (mut out, mut it) = (vec![], words.into_iter());
    while let Some(w) = it.next() {
        match w.as_str() {
            "--json" | "--ni" => {}
            "--dir" => drop(it.next()),
            d if d.starts_with("--dir=") => {}
            "--" => {
                out.push(w);
                out.extend(it.by_ref());
            }
            _ => out.push(w),
        }
    }
    out
}

/// The words of a command, `abo` left off, as clap reads them.
pub(crate) fn parsed(argv: &[String]) -> Result<Cli, String> {
    use clap::FromArgMatches as _;
    // Made once a thread: replay reads every line of the log with it.
    thread_local!(static COMMAND: std::cell::RefCell<clap::Command> = std::cell::RefCell::new(command()));
    let m = COMMAND.with(|c| c.borrow_mut().try_get_matches_from_mut(std::iter::once("abo".to_string()).chain(argv.iter().cloned()))).map_err(|e| e.to_string().trim().to_string())?;
    Cli::from_arg_matches(&m).map_err(|e| e.to_string().trim().to_string())
}

/// The configuration `abo init` with the words `argv` opens books with:
/// its flags answering its questions, as they do with `--ni`.
#[cfg(test)]
pub(crate) fn init_config(argv: &[String]) -> Result<crate::model::Config, String> {
    let args::Cmd::Init { name, flags } = parsed(argv)?.cmd else { return Err("not `abo init`".into()) };
    let mut given = flags.answers().map_err(|e| format!("{e:#}"))?.unwrap_or_default();
    given.insert("name".into(), name.join(" "));
    let mut answers = crate::questions::Answers::new();
    let mut f = prompt::Flags::new(given);
    crate::questions::walk(crate::questions::INIT, "", &mut answers, &Default::default(), &mut f).map_err(|e| format!("{e:#}"))?;
    f.done().map_err(|e| format!("{e:#}"))?;
    Ok(crate::questions::books(&answers).config)
}
