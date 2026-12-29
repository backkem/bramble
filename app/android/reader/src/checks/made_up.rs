//! The reader and the pictures made to break the library.

use std::time::Duration;

use crate::Reader;
use crate::made_up::{PANIC, picture};

/// Through a thousand of such pictures, and those that make the library panic, the reader goes on: it reads
/// the join code shown to it after each hundred and after each panic. `CODES_SEEDS=<from>..<to>` looks at
/// others instead, and names those that panic.
#[test]
fn a_reader_outlives_made_up_pictures() {
    let seeds = std::env::var("CODES_SEEDS").ok().and_then(|s| {
        let (from, to) = s.split_once("..")?;
        Some(from.parse::<u64>().ok()?..to.parse::<u64>().ok()?)
    });
    let (says, said) = std::sync::mpsc::channel();
    let reader = Reader::new(move |texts| drop(says.send(texts))).expect("a thread");
    let done = |reader: &Reader| {
        let fared = reader.fared();
        fared.looked + fared.panicked + fared.left
    };
    let known = seeds.is_none();
    let seeds: Vec<u64> = match seeds {
        Some(seeds) => seeds.collect(),
        None => (0..1000).chain(PANIC).collect(),
    };
    for seed in seeds {
        let (before, panicked) = (done(&reader), reader.fared().panicked);
        let from = std::time::Instant::now();
        reader.look(picture(seed));
        while done(&reader) == before {
            std::thread::sleep(Duration::from_micros(200));
            // As the camera goes on: a look that is too long is left at a later picture.
            if from.elapsed() > Duration::from_millis(1100) {
                reader.look(picture(seed));
            }
        }
        let panics = reader.fared().panicked > panicked;
        if panics {
            println!("seed {seed} panics");
        }
        if panics || seed % 100 == 0 {
            while said.try_recv().is_ok() {}
            reader.look(super::codes::join_code());
            let texts = said.recv_timeout(Duration::from_secs(10)).expect("a text");
            assert_eq!(texts, [super::codes::join_text()], "after seed {seed}");
        }
    }
    println!("{:?}", reader.fared());
    if known {
        assert_eq!(reader.fared().panicked, PANIC.len() as u64);
    }
}
