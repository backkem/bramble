//! How the places of one key find each other through the signaller, and what they say over the
//! owner channel of every link between two of them (decisions 0061, 0064 and 0067).
//!
//! A **place** is a linked tab of the page or a `brambled` box that meets them. Every place of a
//! key derives the same rooms from the key's signaller root: the **door**, one room where one place
//! (the **keeper**) waits and every other calls in, and a **pair room** for every two places,
//! where they meet once the keeper's **roster** names them both. Each meeting gives one WebRTC
//! connection with three negotiated data channels ([`SIGNALING_CHANNEL`], [`OWNER_CHANNEL`],
//! [`FRAMES_CHANNEL`]).
//!
//! This crate holds the **owner lines**: what two places say over the owner channel, one JSON
//! object per message, each in exactly one canonical text ([`Line`], [`encode`], [`decode`]). The
//! page speaks the same lines (`web/src/lines.ts`), checked against this crate's vectors.
//!
//! ```text
//!   {"tab":{"id":"0a1b2c3d","keeper":true}}            a place's name, and whether it keeps the door
//!   {"roster":["0a1b2c3d","ffffffff"]}                 the keeper's roster, keeper first
//!   {"want":"invites","boxes":0}                       an ask for the keeper's contact (and invites)
//!   {"mesh":{"contact":"…","invites":[]}}              the keeper's answer: its reachable box
//!   {"held":["00…","ff…"]}                             the objects a place's boxes hold, ascending
//! ```
//!
//! [`Door`] holds the door's rules as a state machine (when to call, keep, check and pair, what
//! to say over each link); the caller makes the meetings and links it asks for.
//!
//! The crate is sans-IO: no clock, no randomness, no sockets. The caller gives the time and a
//! seed.

#![no_std]

extern crate alloc;

mod door;
mod join;
mod lines;

pub use door::{
    APP, DOOR_LABEL, Door, FIND_MS, Input, MeetingId, Mesh, Output, Phase, Via, pair_room,
};
pub use join::{
    JoinLine, JoinLineError, MAX_ADMITTED, MAX_NAME, decode_join, encode_join, name_ok,
};
pub use lines::{
    Channel, FRAMES_CHANNEL, Line, LineError, MAX_CONTACT, MAX_HELD, MAX_INVITE, MAX_INVITES,
    MAX_LINE, MAX_ROSTER, Name, OWNER_CHANNEL, SIGNALING_CHANNEL, decode, encode,
};
