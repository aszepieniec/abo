/// On a thread with a stack of its own: a debug build takes more than the
/// 1 MB Windows gives the main one, to read its arguments alone.
fn main() -> std::process::ExitCode {
    let run = std::thread::Builder::new().stack_size(8 << 20).spawn(abo::cli_main).expect("a thread to run on");
    // A panic has been said by then: its exit code, as from main.
    run.join().unwrap_or(std::process::ExitCode::from(101))
}
