//! `bramble-bench`: the commands of a workbench under their names, and `start`, for one whose work is a plain shell.
//!
//! ```text
//! bramble-bench start PROGRAM [ARGS]   what the workbench runs, as root: goes on as the user 1000, whose home is $HOME, with
//!                                      this program in ~/work
//! bramble-bench NAME [ARGS]            the command of that name, as a link to it by that name is
//! ```

#[cfg(unix)]
fn main() -> std::process::ExitCode {
    use std::process::{Command, ExitCode};

    let (name, args) = bramble_workbench_commands::called("bramble-bench");
    let why = match (name.as_str(), args.split_first()) {
        ("start", Some((program, args))) => {
            bramble_workbench_commands::first::goes_on(Command::new(program).args(args)).to_string()
        }
        ("start", None) => "start PROGRAM [ARGS]".to_owned(),
        _ => match bramble_workbench_commands::run(&name, &args) {
            Some(code) => return code,
            None => format!("no command {name}"),
        },
    };
    eprintln!("bramble-bench: {why}");
    ExitCode::from(2)
}

#[cfg(not(unix))]
fn main() {
    eprintln!("bramble-bench: it runs inside a workbench, which is a Linux");
}
