//! The bytes of the lease of kind `sign-in`: the device's answers and the lease's texts, read and
//! written back byte for byte, and the forms refused (decision 0091). Each runs natively and as
//! wasm.

use bramble_out_rules::LeaseText;
use bramble_sign_in_lease::{Answer, Settings};

/// A vector's text with `\n`, `\r` and `\t` for its line feeds, carriage returns and tabs.
fn unescape(s: &str) -> Vec<u8> {
    s.replace("\\n", "\n")
        .replace("\\r", "\r")
        .replace("\\t", "\t")
        .into_bytes()
}

/// The lines of a vector file that are not comments: `(ok, fields)`.
fn lines(text: &str) -> Vec<(bool, Vec<&str>)> {
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .map(|l| {
            let mut f: Vec<&str> = l.split('\t').collect();
            let ok = match f.remove(0) {
                "ok" => true,
                "no" => false,
                other => panic!("a vector's first field: {other}"),
            };
            (ok, f)
        })
        .collect()
}

#[test]
fn the_devices_answers() {
    let (mut ok, mut no) = (0, 0);
    for (good, f) in lines(include_str!("vectors/answers.txt")) {
        let status: u16 = f[0].parse().unwrap();
        let body = unescape(f.get(1).copied().unwrap_or_default());
        let read = Answer::read(status, &body);
        if good {
            let answer = read.unwrap_or_else(|e| panic!("{f:?}: {e}"));
            assert_eq!(answer.encode(), (status, body), "{f:?}");
            ok += 1;
        } else {
            assert!(read.is_err(), "{f:?} was read");
            no += 1;
        }
    }
    assert!(ok >= 7 && no >= 22, "{ok} {no}");
}

#[test]
fn the_lease_texts() {
    let (mut ok, mut no) = (0, 0);
    for (good, f) in lines(include_str!("vectors/leases.txt")) {
        let bytes = unescape(f[0]);
        let read = LeaseText::decode(&bytes)
            .map_err(|e| e.to_string())
            .and_then(|t| Settings::from_text(&t).map_err(|e| e.to_string()));
        if good {
            let settings = read.unwrap_or_else(|e| panic!("{f:?}: {e}"));
            assert_eq!(settings.lease_text().unwrap().encode(), bytes, "{f:?}");
            ok += 1;
        } else {
            assert!(read.is_err(), "{f:?} was read");
            no += 1;
        }
    }
    assert!(ok >= 4 && no >= 16, "{ok} {no}");
}
