//! The component's one call is the encoder's code, module for module, and its refusals the
//! encoder's words.

use bramble_qr_modules::modules;

#[test]
fn the_modules_are_the_encoders() {
    for text in [
        "",
        "HELLO WORLD",
        "BRAMBLE-JOIN:AEDQ HTTPS://SIGGY.BACKKEM.ME",
    ] {
        let code = bramble_qr::encode(text).unwrap();
        let (size, dark) = modules(text).unwrap();
        assert_eq!(size, code.size());
        assert_eq!(dark.len(), usize::from(size) * usize::from(size));
        for (i, &d) in dark.iter().enumerate() {
            let (x, y) = (i % usize::from(size), i / usize::from(size));
            assert_eq!(d == 1, code.dark(x as i32, y as i32), "{text}: ({x}, {y})");
            assert!(d <= 1);
        }
    }
}

#[test]
fn a_refusal_is_the_encoders_words() {
    assert_eq!(
        modules("bramble"),
        Err(bramble_qr::encode("bramble").unwrap_err().to_string())
    );
}
