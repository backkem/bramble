//! What the person says: from the microphone to the program, by what [`Voice`] lets.

use super::clock::monotonic_clock::now;
use super::microphone::{Trouble, listen};
use super::tty::hearing;
use super::{View, tty, with};
use crate::voice::{RATE, Voice};
use wit_bindgen::StreamResult;
use wit_bindgen::rt::async_support::{StreamWriter, spawn_local};

/// Who is heard, and the way to the program from the moment it wants that.
#[derive(Default)]
pub(super) struct Speech {
    voice: Voice,
    to: Option<StreamWriter<i16>>,
}

impl View {
    /// Something was typed, and may be what the program begins to listen for.
    pub(super) fn acts(&mut self) {
        if self.can_hear {
            self.speech.voice.press(now());
        }
    }

    /// The key for speaking: to the program it is the space bar, held as long as that is.
    pub(super) fn speak(&mut self) {
        if self.speech.voice.speak(now()) {
            spawn_local(records());
        }
        self.press_space();
    }

    pub(super) fn is_heard(&self) -> bool {
        self.speech.voice.is_open()
    }
}

/// Waits for the program to want to hear, again and again, if it can.
pub(super) async fn hears() {
    if !hearing::offered().await {
        return;
    }
    with(|view| {
        view.can_hear = true;
        view.show_keys();
    });
    loop {
        hearing::wanted().await;
        let is_new = with(|view| {
            let (is_let, is_new) = view.speech.voice.want(now());
            if is_let {
                // Said at once: the microphone may take as long as the person takes to answer their system.
                let (to, sound) = tty::wit_stream::new();
                hearing::hear(sound);
                view.speech.to = Some(to);
            }
            is_new
        });
        if is_new {
            spawn_local(records());
        }
    }
}

/// Opens the microphone, and closes it when nobody wants it.
async fn records() {
    if let Err(trouble) = gives().await {
        with(|view| {
            view.say_to_person(match trouble {
                Trouble::NotAllowed => "The microphone may not be used here.",
                Trouble::NotReadable => "The microphone is taken by another program.",
                _ => "There is no microphone.",
            });
        });
    }
    with(|view| {
        view.speech = Speech::default();
        view.show_keys();
    });
}

async fn gives() -> Result<(), Trouble> {
    let mut sound = listen(RATE, true).await?;
    with(View::show_keys);
    let mut piece = Vec::with_capacity(RATE as usize / 10);
    let (mut to, mut says) = (None, Vec::new());
    loop {
        let (result, heard) = sound.read(piece).await;
        let stays = with(|view| {
            let stays = view.speech.voice.hear(&heard, now());
            view.speech.voice.take(&mut says);
            to = view.speech.to.take().or(to.take());
            stays
        });
        piece = heard;
        piece.clear();
        if let Some(program) = &mut to {
            let (result, rest) = program.write(std::mem::take(&mut says)).await;
            says = rest.into_vec();
            // It wants no more, unless it came anew meanwhile.
            if !matches!(result, StreamResult::Complete(_))
                && !with(|view| view.speech.to.is_some())
            {
                return Ok(());
            }
        }
        if !stays || !matches!(result, StreamResult::Complete(_)) {
            return Ok(());
        }
    }
}
