//! A mouse and a keyboard, in the words that Masonry has for them.

use bramble_window::{Button, Deed, Held, Press, Scroll};
use masonry::core::keyboard::{Code, Key, KeyState, Modifiers, NamedKey};
use masonry::core::{
    KeyboardEvent, PointerButton, PointerButtonEvent, PointerEvent, PointerId, PointerInfo,
    PointerScrollEvent, PointerState, PointerType, PointerUpdate, ScrollDelta,
};
use masonry::dpi::PhysicalPosition;

const MOUSE: PointerInfo = PointerInfo {
    pointer_id: Some(PointerId::PRIMARY),
    persistent_device_id: None,
    pointer_type: PointerType::Mouse,
};

/// The mouse over a window: what it is at.
#[derive(Default)]
pub(crate) struct Mouse {
    /// With the buttons that are down.
    is: PointerState,
}

impl Mouse {
    fn state(&self, (x, y): (f64, f64), scale: f64) -> PointerState {
        PointerState {
            position: PhysicalPosition::new(x, y),
            scale_factor: scale,
            count: 1,
            ..self.is.clone()
        }
    }

    /// What it did there.
    pub(crate) fn does(&mut self, deed: Deed, at: (f64, f64), scale: f64) -> PointerEvent {
        let button = |button| match button {
            Button::Main => PointerButton::Primary,
            Button::Second => PointerButton::Secondary,
            Button::Middle => PointerButton::Auxiliary,
        };
        match deed {
            Deed::Move => PointerEvent::Move(PointerUpdate {
                pointer: MOUSE,
                current: self.state(at, scale),
                coalesced: Vec::new(),
                predicted: Vec::new(),
            }),
            Deed::Down(which) => {
                self.is.buttons.insert(button(which));
                PointerEvent::Down(PointerButtonEvent {
                    button: Some(button(which)),
                    pointer: MOUSE,
                    state: self.state(at, scale),
                })
            }
            Deed::Up(which) => {
                self.is.buttons.remove(button(which));
                PointerEvent::Up(PointerButtonEvent {
                    button: Some(button(which)),
                    pointer: MOUSE,
                    state: self.state(at, scale),
                })
            }
            Deed::Gone => {
                self.is = PointerState::default();
                PointerEvent::Leave(MOUSE)
            }
        }
    }

    /// Its wheel. What is said is what is to be seen, further down or right; Masonry has it the other way.
    pub(crate) fn scrolls(&self, scroll: Scroll, scale: f64) -> PointerEvent {
        PointerEvent::Scroll(PointerScrollEvent {
            pointer: MOUSE,
            delta: ScrollDelta::PixelDelta(PhysicalPosition::new(-scroll.right, -scroll.down)),
            state: self.state((scroll.x, scroll.y), scale),
        })
    }
}

/// A key, by its place on the keyboard; what it types is what the person's layout says.
pub(crate) fn key(press: Press, place: &str, text: Option<&str>, held: Held) -> KeyboardEvent {
    let mut modifiers = Modifiers::empty();
    modifiers.set(Modifiers::SHIFT, held.shift);
    modifiers.set(Modifiers::CONTROL, held.control);
    modifiers.set(Modifiers::ALT, held.alt);
    modifiers.set(Modifiers::META, held.command);
    let letter = |place: &str| {
        let letter = place.strip_prefix("Key")?;
        Some(match held.shift {
            true => letter.to_owned(),
            false => letter.to_lowercase(),
        })
    };
    let text = text.filter(|text| !text.is_empty() && !text.chars().any(char::is_control));
    let key = match (place.parse::<NamedKey>(), text) {
        (Ok(named), _) => Key::Named(named),
        (_, Some(text)) => Key::Character(text.into()),
        // With Control it types nothing, and is the letter all the same.
        _ => letter(place).map_or(Key::Named(NamedKey::Unidentified), |letter| {
            Key::Character(letter)
        }),
    };
    KeyboardEvent {
        state: match press {
            Press::Up => KeyState::Up,
            Press::Down | Press::Again => KeyState::Down,
        },
        key,
        code: place.parse::<Code>().unwrap_or(Code::Unidentified),
        modifiers,
        repeat: press == Press::Again,
        ..KeyboardEvent::default()
    }
}
