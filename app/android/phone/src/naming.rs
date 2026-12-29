//! What an app is called that came as a file.

#![forbid(unsafe_code)]

/// What an app is called that came as a file: what it calls itself, else what its `file` is called, without its ending.
/// Whoever made it wrote either, so it is one short line, and nothing in it turns about the letters beside it.
pub fn of_an_app(itself: Option<&str>, file: Option<&str>) -> String {
    let line = |text: &str| {
        let seen = |c: &char| {
            let hidden = matches!(c, '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}');
            !hidden && (!c.is_control() || c.is_whitespace())
        };
        let text: String = text.chars().filter(seen).collect();
        let words: Vec<&str> = text.split_whitespace().collect();
        let line: String = words.join(" ").chars().take(40).collect();
        Some(line.trim_end().to_owned()).filter(|line| !line.is_empty())
    };
    let of_file = || {
        let file = file?;
        let file = file.strip_suffix(".wasm").unwrap_or(file);
        let name = line(&file.replace(['-', '_'], " "))?;
        let mut letters = name.chars();
        let first = letters.next()?.to_uppercase();
        Some(first.chain(letters).collect())
    };
    let name = itself.and_then(line).or_else(of_file);
    name.unwrap_or_else(|| "An app".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_is_called_what_it_calls_itself_or_its_file() {
        assert_eq!(of_an_app(Some("Spin"), Some("x.wasm")), "Spin");
        assert_eq!(of_an_app(None, Some("thicket")), "Thicket");
        assert_eq!(
            of_an_app(Some(" \n"), Some("my-first_game.wasm")),
            "My first game"
        );
        assert_eq!(of_an_app(Some("a\u{202e}b\n\n  c\u{0}"), None), "ab c");
        assert_eq!(of_an_app(Some(&"x".repeat(500)), None).len(), 40);
        assert_eq!(of_an_app(None, Some(".wasm")), "An app");
        assert_eq!(of_an_app(None, None), "An app");
    }
}
