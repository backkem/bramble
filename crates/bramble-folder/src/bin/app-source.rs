//! `app-source source APP [FOLDER]`: what an app says it was made of (decision 0111), as a list, or laid out in a new
//! folder. A development environment hands it to the workbench as its reader (decision 0117), so its first
//! argument is the contract's.

use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "usage: app-source source APP [FOLDER]";

fn run(args: &[String]) -> Result<(), String> {
    let [what, app, folder @ ..] = args else {
        return Err(USAGE.to_owned());
    };
    if what != "source" || folder.len() > 1 {
        return Err(USAGE.to_owned());
    }
    let bytes = std::fs::read(app).map_err(|e| format!("{app}: {e}"))?;
    let source = bramble_folder::source(&bytes)
        .map_err(|e| format!("{app}: {e}"))?
        .ok_or_else(|| format!("{app} holds no source: it was built without"))?;
    println!("it says it was made by {}", source.made);
    let Some(folder) = folder.first() else {
        for (name, text) in &source.files {
            println!("{} {name}", text.len());
        }
        return Ok(());
    };
    // A new folder, so nothing of anybody's is written over.
    let at = Path::new(folder);
    std::fs::create_dir(at).map_err(|e| format!("{folder}: {e}"))?;
    for (name, text) in &source.files {
        let path = at.join(name);
        let made = path.parent().map_or(Ok(()), std::fs::create_dir_all);
        made.and_then(|()| std::fs::write(&path, text))
            .map_err(|e| format!("{}: {e}", path.display()))?;
    }
    println!("{} files in {folder}", source.files.len());
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("app-source: {why}");
            ExitCode::FAILURE
        }
    }
}
