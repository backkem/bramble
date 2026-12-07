//! The relay's proof of work, as places solve it (decision 0067, stage b1): places meet through a
//! relay that asks it for every Connect and Send; and a measure of one solution at 10 and 16
//! bits, natively and (`--target wasm32-wasip2`) inside wasmtime.

use std::sync::Arc;
use std::time::Instant;

use super::common::{Sim, T0};
use bramble_meeting::Place;
use siggy_admission::{Policy, PolicyEntry};
use siggy_admission_pow::PowScheme;

fn pow(bits: u8) -> Policy {
    let entry = || {
        PolicyEntry::new(Arc::new(
            PowScheme::new(bits).expect("a difficulty in range"),
        ))
    };
    Policy {
        connect: vec![entry()],
        send: vec![entry()],
        ..Policy::default()
    }
}

#[test]
fn places_meet_through_a_relay_that_asks_proof_of_work() {
    let mut sim = Sim::new(pow(10));
    sim.start([0x33; 32], 5);
    sim.run_until(T0 + 7_000, |_| false);
    sim.start([0x33; 32], 5);
    sim.run_until(T0 + 120_000, |s| {
        (0..2).all(|p| {
            s.places[p]
                .as_ref()
                .and_then(Place::door)
                .is_some_and(|d| d.open_links().count() == 1)
        })
    });
    for p in 0..2 {
        let links = sim.places[p]
            .as_ref()
            .and_then(Place::door)
            .map_or(0, |d| d.open_links().count());
        assert_eq!(links, 1, "place {p}: {:?}", sim.records[p].said());
    }
}

/// One solution's time at 10 and 16 bits, over 64 request proofs each: the mean and the most.
#[test]
#[ignore = "a measure, not a check"]
fn measure_proof_of_work() {
    for bits in [10u8, 16] {
        let mut times = Vec::new();
        for i in 0u32..64 {
            let proof: Vec<u8> = (0..96u32).map(|j| (i * 31 + j * 7) as u8).collect();
            let start = Instant::now();
            let solution = siggy_admission_pow::solve(&proof, bits);
            times.push(start.elapsed().as_secs_f64() * 1000.0);
            assert!(siggy_admission_pow::verify(&proof, &solution, bits));
        }
        let mean = times.iter().sum::<f64>() / times.len() as f64;
        let most = times.iter().copied().fold(0.0, f64::max);
        println!("proof of work at {bits} bits: mean {mean:.2} ms, most {most:.2} ms, over 64");
    }
}
