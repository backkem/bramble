//! Files that lie in a WebAssembly component as data, and the way in and out that needs no WebAssembly tool.
//!
//! An app that is made of a folder (decision 0117) is a component composed once, the **template**, with an empty
//! **place** in it, a small component of its own (`place.wat`): `size` says how many bytes lie there, `read` gives some
//! of them. To make an app is to put bytes there. Only those bytes and the lengths around them change, so the same folder gives the
//! same app, and whoever makes one needs neither a compiler nor the whole template in memory: [`pieces`] says which parts of the
//! template follow each other and what stands between them, [`fill`] does it at once.
//!
//! What lies in a place is any bytes. [`folder`] writes files as such bytes, and [`Folder`] is what the app itself reads of
//! them: where each file is.
//!
//! An app may also carry the **project** it was made of ([`Source`], decision 0111), in a custom section, which no host
//! reads to run it: its text goes where the app goes. [`source`] reads it back.
//!
//! What is read here came with a file from anywhere: every reader refuses what is not of the one form, and none panics.
#![no_std]

extern crate alloc;

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

mod folder;
mod form;
mod pieces;
mod place;
mod source;

pub use folder::{File, Folder, folder};
pub use pieces::{Piece, pieces};
pub use place::{fill, held};
pub use source::{Source, source, with_source};

/// A project's files, by their paths in it.
pub type Files = BTreeMap<String, Vec<u8>>;
