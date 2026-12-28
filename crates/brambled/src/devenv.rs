//! `brambled ctl <box dir> devenv`: the development environments installed in a box, one file each
//! (decision 0117). The files are the host's to keep (`bramble_native_host::devenv`); here are the
//! owner's words around them.

use std::path::Path;

use bramble_native_host::devenv::{self, Installed};

const USAGE: &str = "usage: brambled ctl <box dir> devenv, brambled ctl <box dir> devenv add \
     <file.wasm>, or brambled ctl <box dir> devenv remove <name>";

/// The command's words after `devenv`.
pub(crate) fn ctl(dir: &str, words: &[String]) -> Result<(), String> {
    let dir = Path::new(dir);
    if !dir.is_dir() {
        return Err(format!("{}: no box's directory", dir.display()));
    }
    match words.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => list(dir),
        ["add", file] => {
            // Asked before the copy, which takes some of it; said after it, and keeps nobody from it.
            let free = bramble_native_host::free::at(dir);
            let (new, hash) = devenv::add(dir, Path::new(file))?;
            println!("{}", line(&new));
            println!("sha256:{hash}");
            if let Some(why) = new.tight(free) {
                println!(
                    "note: {why}. It is installed all the same; `devenv remove {}` takes it out again.",
                    new.devenv.name
                );
            }
            println!("{RESTART}");
        }
        ["remove", name] => {
            devenv::remove(dir, name)?;
            println!(
                "{name} is removed. What its device kept, if it kept anything, stays in {}",
                dir.join(format!("beside-{name}")).display()
            );
            println!("{RESTART}");
        }
        _ => return Err(USAGE.to_owned()),
    }
    Ok(())
}

const RESTART: &str = "This counts from the box's next start: if it runs, stop it and start it \
     again, with its --workbench.";

fn list(dir: &Path) {
    let all = devenv::installed(dir);
    if all.is_empty() {
        println!("none is installed: brambled ctl <box dir> devenv add <file.wasm>");
    }
    for one in all {
        match one {
            Ok(one) => println!("{}", line(&one)),
            Err(why) => println!("not used: {why}"),
        }
    }
}

fn line(i: &Installed) -> String {
    let verbs: Vec<_> = i.devenv.verbs.iter().map(|(v, _)| v.as_str()).collect();
    format!(
        "{} {}: {}; for a folder with {}; {}; {} MB",
        i.devenv.name,
        i.devenv.version,
        i.devenv.about,
        i.devenv.mark,
        verbs.join(", "),
        i.bytes.div_ceil(1_000_000)
    )
}
