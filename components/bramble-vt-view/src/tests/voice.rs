use crate::voice::{PATIENCE, SPOKEN, Voice};

const TENTH: u64 = 100_000_000;

#[test]
fn nobody_is_heard_who_pressed_nothing() {
    let mut voice = Voice::default();
    assert_eq!(voice.want(0), (false, false));
    voice.press(TENTH);
    assert_eq!(voice.want(TENTH + PATIENCE + 1), (false, false));
    assert_eq!(voice.want(TENTH + PATIENCE), (true, true));
    // Once.
    assert_eq!(voice.want(TENTH + PATIENCE), (true, false));
}

#[test]
fn the_first_words_are_not_lost() {
    let (mut voice, mut given) = (Voice::default(), Vec::new());
    assert!(voice.speak(0));
    assert!(!voice.speak(1), "one microphone");
    assert!(voice.hear(&[0.5, -1.0], TENTH));
    voice.take(&mut given);
    assert!(given.is_empty(), "nobody wants it yet");
    assert_eq!(voice.want(SPOKEN - TENTH), (true, false));
    assert!(voice.hear(&[2.0], SPOKEN));
    voice.take(&mut given);
    assert_eq!(given, [16384, -32767, 32767]);
    assert!(
        voice.hear(&[0.0], 100 * PATIENCE),
        "for as long as it is wanted"
    );
}

#[test]
fn a_program_that_does_not_come_is_not_waited_for() {
    let (mut voice, mut given) = (Voice::default(), Vec::new());
    assert!(voice.speak(0));
    assert!(voice.hear(&[1.0], SPOKEN));
    // The key held down does not hold it open.
    voice.press(SPOKEN);
    assert!(!voice.hear(&[1.0], SPOKEN + 1));
    voice.end();
    // What was heard then is nobody's.
    assert_eq!(voice.want(SPOKEN + 2), (true, true));
    voice.take(&mut given);
    assert!(given.is_empty());
}
