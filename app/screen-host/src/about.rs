//! What a file is, before anything of it is compiled.

use std::fmt;
use wasmparser::{Chunk, ComponentName, Encoding, KnownCustom, Parser, Payload};

/// How a component begins: the four bytes of all WebAssembly, and the version and the layer of a component.
const COMPONENT: [u8; 8] = [0, b'a', b's', b'm', 13, 0, 1, 0];
/// What all of what a view and its host say to each other is named by, and the version of it that this host speaks:
/// `bramble:screen` in the bindings.
const SCREEN: &str = "bramble:screen/";
const VIEW: &str = "bramble:screen/view@";
const SPEAKS: (u64, u64) = (0, 1);

/// What a view says of itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct About {
    /// The name its maker gave it, if any: the component's own (`wasm-tools metadata add --name`). Whatever is
    /// written there, of any length.
    pub name: Option<String>,
    /// Whether it may ask for what is written, for the speaker, for the microphone (decision 0112). One that does not
    /// import it cannot.
    pub writes: bool,
    /// As before.
    pub sounds: bool,
    /// As before.
    pub hears: bool,
}

/// Why a file is no view for this host. Its `Display` is a sentence for the person who opened it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum NoView {
    /// It is something else altogether.
    Other,
    /// It ends before its end.
    Cut,
    /// It is not what it begins as.
    Damaged,
    /// It is a component, or a module, of another kind.
    NotDrawing,
    /// It speaks a later version of `bramble:screen`.
    TooNew,
    /// It speaks an earlier one.
    TooOld,
}

impl fmt::Display for NoView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            NoView::Other => "This file is no app for Bramble.",
            NoView::Cut => "Part of this file is missing. Get it once more.",
            NoView::Damaged => "This file is damaged. Get it once more.",
            NoView::NotDrawing => "This file is a program, but no app that draws on a screen.",
            NoView::TooNew => "This app was made for a newer Bramble. Update this one first.",
            NoView::TooOld => {
                "This app was made for an older Bramble, and does not run in this one."
            }
        })
    }
}

impl std::error::Error for NoView {}

/// Whether a file that begins with these bytes may be a view: eight are enough, so that no other file, however large,
/// is read to its end.
///
/// # Errors
/// It is none.
pub fn begins(first: &[u8]) -> Result<(), NoView> {
    if first.starts_with(&COMPONENT) {
        return Ok(());
    }
    if COMPONENT.starts_with(first) {
        return Err(NoView::Cut);
    }
    Err(match first.starts_with(&COMPONENT[..4]) {
        true => NoView::NotDrawing,
        false => NoView::Other,
    })
}

/// What the file in `bytes` says of itself, if it is a view that speaks this host's `bramble:screen`. Nothing is
/// compiled, and what is inside the component's own modules is not looked at: whether it runs here, [`crate::Host::fits`]
/// says of what was compiled.
///
/// # Errors
/// It is none, or cut short, or of another version.
pub fn about(bytes: &[u8]) -> Result<About, NoView> {
    begins(bytes)?;
    let mut about = About::default();
    let mut draws = false;
    let mut parser = Parser::new(0);
    let mut rest = bytes;
    while !rest.is_empty() {
        let (consumed, payload) = match parser.parse(rest, false) {
            Ok(Chunk::Parsed { consumed, payload }) => (consumed, payload),
            // A section says how long it is.
            Ok(Chunk::NeedMoreData(_)) => return Err(NoView::Cut),
            Err(_) => return Err(NoView::Damaged),
        };
        rest = rest.get(consumed..).ok_or(NoView::Damaged)?;
        match payload {
            Payload::Version { encoding, .. } if encoding != Encoding::Component => {
                return Err(NoView::NotDrawing);
            }
            // What lies in it is a parser's of its own, and nothing that says what the whole is.
            Payload::ModuleSection {
                unchecked_range: inside,
                ..
            }
            | Payload::ComponentSection {
                unchecked_range: inside,
                ..
            } => {
                let long = usize::try_from(inside.end.saturating_sub(inside.start));
                let long = long.map_err(|_| NoView::Cut)?;
                rest = rest.get(long..).ok_or(NoView::Cut)?;
            }
            Payload::ComponentImportSection(imports) => {
                for import in imports {
                    let name = import.map_err(|_| NoView::Damaged)?.name.full_name();
                    speaks(&name)?;
                    about.writes |= name.starts_with("bramble:text/host@");
                    about.sounds |= name.starts_with("bramble:speaker/");
                    about.hears |= name.starts_with("bramble:microphone/");
                }
            }
            Payload::ComponentExportSection(exports) => {
                for export in exports {
                    let name = export.map_err(|_| NoView::Damaged)?.name.full_name();
                    speaks(&name)?;
                    draws |= name.starts_with(VIEW);
                }
            }
            Payload::CustomSection(custom) => {
                // One that cannot be read harms nothing: then it has no name.
                if let KnownCustom::ComponentName(names) = custom.as_known() {
                    about.name = names
                        .into_iter()
                        .map_while(Result::ok)
                        .find_map(|said| match said {
                            ComponentName::Component { name, .. } => Some(name.to_owned()),
                            _ => None,
                        })
                        .or(about.name);
                }
            }
            Payload::UnknownSection { .. } => return Err(NoView::Damaged),
            _ => {}
        }
    }
    if draws {
        Ok(about)
    } else {
        Err(NoView::NotDrawing)
    }
}

/// Whether `name`, if it is of `bramble:screen`, is of the version this host speaks: before 1.0 the second number is
/// another version.
fn speaks(name: &str) -> Result<(), NoView> {
    let Some((_, version)) = name
        .starts_with(SCREEN)
        .then(|| name.split_once('@'))
        .flatten()
    else {
        return Ok(());
    };
    let mut parts = version
        .split(['.', '-', '+'])
        .map_while(|part| part.parse::<u64>().ok());
    let its = (parts.next().unwrap_or(0), parts.next().unwrap_or(0));
    match its.cmp(&SPEAKS) {
        std::cmp::Ordering::Less => Err(NoView::TooOld),
        std::cmp::Ordering::Equal => Ok(()),
        std::cmp::Ordering::Greater => Err(NoView::TooNew),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn section(id: u8, inside: &[u8]) -> Vec<u8> {
        let long = u8::try_from(inside.len()).expect("a short one");
        assert!(long < 128);
        [&[id, long], inside].concat()
    }

    fn text(text: &str) -> Vec<u8> {
        let long = u8::try_from(text.len()).expect("a short one");
        [&[long], text.as_bytes()].concat()
    }

    /// A component that exports an instance of this name, and calls itself so.
    fn exports(name: &str, called: &str) -> Vec<u8> {
        // An instance of nothing, and its export.
        let instance = section(5, &[1, 1, 0]);
        let export = [&[1, 0], &*text(name), &[5, 0, 0]].concat();
        let said = [&[0], &*section_text(called)].concat();
        let names = [&*text("component-name"), &said].concat();
        [
            COMPONENT.to_vec(),
            instance,
            section(11, &export),
            section(0, &names),
        ]
        .concat()
    }

    fn section_text(called: &str) -> Vec<u8> {
        let called = text(called);
        [
            &[u8::try_from(called.len()).expect("a short one")],
            &*called,
        ]
        .concat()
    }

    #[test]
    fn a_view_says_its_name() {
        let view = exports("bramble:screen/view@0.1.0", "Spin");
        let about = about(&view).expect("it is a view");
        assert_eq!(about.name.as_deref(), Some("Spin"));
        // One with a later patch of the same version is the same to the host.
        let later = exports("bramble:screen/view@0.1.7", "Spin");
        assert!(super::about(&later).is_ok());
    }

    #[test]
    fn what_is_none_is_told_apart() {
        for (bytes, why) in [
            (b"%PDF-1.7 and more".to_vec(), NoView::Other),
            // A core module.
            (vec![0, b'a', b's', b'm', 1, 0, 0, 0], NoView::NotDrawing),
            (COMPONENT.to_vec(), NoView::NotDrawing),
            (Vec::new(), NoView::Cut),
            (COMPONENT[..5].to_vec(), NoView::Cut),
            (
                exports("wasi:http/handler@0.3.0", "Web"),
                NoView::NotDrawing,
            ),
            (exports("bramble:screen/view@0.2.0", "New"), NoView::TooNew),
            (exports("bramble:screen/view@1.0.0", "New"), NoView::TooNew),
            (exports("bramble:screen/view@0.0.9", "Old"), NoView::TooOld),
            // A section of a kind there is none of.
            ([&COMPONENT[..], &[99, 0]].concat(), NoView::Damaged),
        ] {
            assert_eq!(about(&bytes), Err(why), "{bytes:?}");
        }
    }

    #[test]
    fn one_cut_anywhere_is_none() {
        let view = exports("bramble:screen/view@0.1.0", "Spin");
        let export = view.len()
            - section(
                0,
                &[&*text("component-name"), &[0], &*section_text("Spin")].concat(),
            )
            .len();
        for end in 0..view.len() {
            let cut = about(&view[..end]);
            // Its name is the last thing in it: without the whole of that it is a view with no name.
            assert_eq!(cut.is_ok(), end == export, "cut at {end}: {cut:?}");
        }
    }
}
