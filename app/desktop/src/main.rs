//! Bramble in a window on a computer.
//!
//! ```text
//! bramble-desktop [<app.wasm>...] [options]     a window, with these files as apps of this computer's own
//! bramble-desktop do <step>                     has the one that runs do a step, and prints its answer
//! bramble-desktop play <steps> [<app.wasm>...] [options]    does steps by itself with no window, and ends
//! ```
//!
//! The options and the steps are `bramble-window`'s; `bramble-desktop help` says the steps. Its own options:
//!
//! ```text
//! --made-up             no box runs, and the screens have a made-up mesh ([`screens::made_up`])
//! --components <directory>   the box's components, where not those that are built in
//! --workbench <file>|<directory>   the workbench this box runs, which stays where it is; or that of a `brambled` on this
//!                       computer, by its box's directory, where what opens it is kept (decision 0127)
//! --port <number>       where this computer's browser opens the mesh's apps, 47090; 0 for any that is free
//! --relay <url>|none    where a mesh meets that is begun here or gone into by its key; what the build named
//! --way-out, --stun, --roots   what the box may reach, as for `brambled`; `--stun none` for no server
//! ```
//!
//! `--home` is the window's, and its directory has the box in it, the owner's key, the apps that were added and what views
//! keep: `bramble-desktop` where the system has such things.
//!
//! With no file named, the apps that lie beside the program are here too: a view to be opened, and neither added nor
//! removed; one that runs on the boxes of a mesh to be added to it, which is done when its owner says so.
//!
//! Its own steps, with no window: `pick <file>` picks what the owner is asked for (`pick` alone, nothing), `page` says
//! the page their browser would have been sent to last, and `icon <choice>` chooses at the icon by the clock (`icon`
//! alone says what there is).

// Started by a double click it has its window alone.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bench;
mod desk;
mod hands;
mod input;
mod shelf;
mod starting;
mod told;
#[cfg(windows)]
mod windows;

use bramble_window::{Front, Program};

/// The apps that lie beside the program.
fn beside() -> Vec<String> {
    let program = std::env::current_exe().ok();
    let files = program.and_then(|program| std::fs::read_dir(program.parent()?).ok());
    let paths = files
        .into_iter()
        .flatten()
        .flatten()
        .map(|file| file.path());
    let mut views: Vec<_> = paths
        .filter(|path| path.extension().is_some_and(|is| is == "wasm"))
        // A workbench says so at its beginning, and is hundreds of megabytes: it is not read whole at every start.
        .filter(|path| home::workbench::read(path).is_err())
        .filter(|path| desk::read(path).is_ok())
        .map(|path| path.to_string_lossy().into_owned())
        .collect();
    views.sort();
    views
}

fn main() -> std::process::ExitCode {
    #[cfg(windows)]
    windows::console();
    bramble_window::run(Program {
        name: told::NAME,
        size: (1280.0, 860.0),
        front: Some(Box::new(|start| {
            let dir = start.home.clone();
            let dir = dir.ok_or("the system names no directory for programs")?;
            let mut told = told::told(start.words.clone(), dir)?;
            if told.files.is_empty() {
                told.files = beside();
            }
            Ok(Box::new(desk::Desk::new(&told, &start)?) as Box<dyn Front>)
        })),
    })
}
