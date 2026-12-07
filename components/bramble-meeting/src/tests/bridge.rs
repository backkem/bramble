//! Port 1's bridge (decision 0067, section 12.2). Laws: a frame from a link goes to the port or
//! nowhere, never to a link; a frame from the port goes to the one link its destination was last
//! seen on while that is fresh, and otherwise to every open link; a closed link gets nothing and
//! is forgotten; no bytes panic it.

use bramble_meeting::bridge::{AGE_MS, Bridge, MAX_LEARNED};
use proptest::prelude::*;

fn frame(dst: [u8; 6], src: [u8; 6]) -> Vec<u8> {
    let mut f = dst.to_vec();
    f.extend_from_slice(&src);
    f.extend_from_slice(&[0x08, 0x00, 0xaa]);
    f
}

fn mac(n: u8) -> [u8; 6] {
    [0x02, 0, 0, 0, 0, n]
}

#[test]
fn a_learned_mac_is_sent_to_its_link_alone() {
    let mut b = Bridge::new();
    b.open(1);
    b.open(2);
    b.open(3);
    // Unknown: every link.
    assert_eq!(b.from_port(0, &frame(mac(9), mac(1))), vec![1, 2, 3]);
    // Heard on link 2: from then on, link 2 alone.
    assert!(b.from_link(10, 2, &frame(mac(1), mac(9))));
    assert_eq!(b.from_port(20, &frame(mac(9), mac(1))), vec![2]);
    // A group address: every link.
    assert_eq!(b.from_port(20, &frame([0xff; 6], mac(1))), vec![1, 2, 3]);
    // Not seen for AGE_MS: every link again.
    assert_eq!(
        b.from_port(10 + AGE_MS, &frame(mac(9), mac(1))),
        vec![1, 2, 3]
    );
}

#[test]
fn a_closed_link_is_forgotten() {
    let mut b = Bridge::new();
    b.open(1);
    b.open(2);
    assert!(b.from_link(0, 1, &frame(mac(1), mac(7))));
    b.close(1);
    assert_eq!(b.from_port(1, &frame(mac(7), mac(1))), vec![2]);
    assert!(!b.from_link(2, 1, &frame(mac(1), mac(7))));
}

#[test]
fn the_table_is_bounded() {
    let mut b = Bridge::new();
    b.open(1);
    for i in 0..(MAX_LEARNED as u32 + 10) {
        let [_, _, x, y] = i.to_be_bytes();
        assert!(b.from_link(u64::from(i), 1, &frame(mac(0), [0x02, 0, 0, 0, x, y])));
    }
    // The first learned is forgotten; the last is not.
    b.open(2);
    assert_eq!(
        b.from_port(5_000, &frame([0x02, 0, 0, 0, 0, 0], mac(0))),
        vec![1, 2]
    );
}

proptest! {
    #[test]
    fn no_bytes_panic_and_links_get_only_what_the_port_sends(
        ops in proptest::collection::vec(
            (any::<bool>(), 0u64..4, proptest::collection::vec(any::<u8>(), 0..40), 0u64..1_000_000),
            0..200,
        ),
    ) {
        let mut b = Bridge::new();
        let mut now = 0;
        for (from_port, link, bytes, dt) in ops {
            now += dt;
            if link == 3 {
                b.close(0);
                b.open(0);
            } else {
                b.open(link);
            }
            if from_port {
                let to = b.from_port(now, &bytes);
                // Only open links, each once, in order.
                let open: Vec<u64> = b.links().collect();
                prop_assert!(to.iter().all(|l| open.contains(l)));
                prop_assert!(to.windows(2).all(|w| w[0] < w[1]));
                prop_assert!(bytes.len() >= 14 || to.is_empty());
            } else {
                // The answer is a yes or no for the port: no link is ever named.
                let _: bool = b.from_link(now, link, &bytes);
            }
        }
    }
}
