//! The door's rules, played between several places through a signaller that matches an
//! initiator and a responder present in the same room (decision 0067). Laws: places that come one
//! after another find one keeper and are each linked to each; a place that joined is given the
//! keeper's contact; when the keeper goes, the first of the roster keeps the door at once, and a
//! place that comes after is linked to every place left. No place is special.

use std::collections::{BTreeMap, BTreeSet};

use bramble_door::{Door, Input, Line, MeetingId, Mesh, Name, Output, Phase};
use proptest::prelude::*;

const STEP: u64 = 100;

#[derive(Default)]
struct Sim {
    now: u64,
    places: Vec<Option<Door>>,
    /// Meetings waiting: (place, id) to (label, initiator).
    waiting: BTreeMap<(usize, MeetingId), (String, bool)>,
    /// Links: each end to the other.
    links: BTreeMap<(usize, MeetingId), (usize, MeetingId)>,
    /// What each place was told to enter.
    entered: BTreeMap<usize, Vec<String>>,
    /// Places cut off from the signaller: their links closed, their meetings matched with none.
    cut: BTreeSet<usize>,
}

impl Sim {
    fn contact(p: usize) -> String {
        format!("contact-of-{p}")
    }

    fn start(&mut self, seed: u64) -> usize {
        let p = self.places.len();
        // Distinct by the place's number, in an order the seed draws.
        let s = seed.to_be_bytes();
        let name = Name([s[0], s[1], s[2], p as u8]);
        let (mut door, out) = Door::new(name, self.now, seed);
        let more = door.handle(self.now, Input::Contact(Sim::contact(p)));
        self.places.push(Some(door));
        self.apply(p, out);
        self.apply(p, more);
        p
    }

    fn stop(&mut self, p: usize) {
        self.places[p] = None;
        self.waiting.retain(|(q, _), _| *q != p);
        let ends: Vec<_> = self
            .links
            .iter()
            .filter(|((q, _), _)| *q == p)
            .map(|(a, b)| (*a, *b))
            .collect();
        for (a, b) in ends {
            self.links.remove(&a);
            self.links.remove(&b);
            self.input(b.0, Input::Closed(b.1));
        }
    }

    /// Cuts `p` off, as a lost network does: each of its links closes at both ends, and the
    /// signaller matches none of its meetings until [`Sim::heal`].
    fn cut(&mut self, p: usize) {
        self.cut.insert(p);
        let ends: Vec<_> = (self.links.iter())
            .filter(|((q, _), _)| *q == p)
            .map(|(a, b)| (*a, *b))
            .collect();
        // Every link goes at once: nothing a cut place says reaches anyone, nor the reverse.
        for (a, b) in &ends {
            self.links.remove(a);
            self.links.remove(b);
        }
        for (a, b) in ends {
            self.input(b.0, Input::Closed(b.1));
            self.input(a.0, Input::Closed(a.1));
        }
    }

    fn heal(&mut self, p: usize) {
        self.cut.remove(&p);
    }

    fn input(&mut self, p: usize, input: Input) {
        let now = self.now;
        if let Some(d) = self.places[p].as_mut() {
            let out = d.handle(now, input);
            self.apply(p, out);
        }
    }

    fn apply(&mut self, p: usize, out: Vec<Output>) {
        for o in out {
            match o {
                Output::Meet {
                    id,
                    label,
                    initiator,
                    ..
                } => {
                    self.waiting.insert((p, id), (label, initiator));
                }
                Output::Stop(id) => {
                    self.waiting.remove(&(p, id));
                }
                Output::Say(id, line) => {
                    if let Some((q, m)) = self.links.get(&(p, id)).copied() {
                        self.input(q, Input::Line(m, line));
                    }
                }
                Output::Enter(c) => self.entered.entry(p).or_default().push(c),
                Output::Decided(_) => {}
                _ => {}
            }
        }
    }

    /// The signaller: an initiator and a responder of one room, both waiting, meet and link.
    fn meet(&mut self) {
        let waiting: Vec<_> = self.waiting.iter().map(|(k, v)| (*k, v.clone())).collect();
        for (a, (label, init)) in &waiting {
            if !init || !self.waiting.contains_key(a) || self.cut.contains(&a.0) {
                continue;
            }
            let b = waiting
                .iter()
                .find(|(b, (l, i))| {
                    !i && l == label
                        && b.0 != a.0
                        && self.waiting.contains_key(b)
                        && !self.cut.contains(&b.0)
                })
                .map(|(b, _)| *b);
            if let Some(b) = b {
                self.waiting.remove(a);
                self.waiting.remove(&b);
                self.links.insert(*a, b);
                self.links.insert(b, *a);
                self.input(a.0, Input::Answered(a.1));
                self.input(b.0, Input::Answered(b.1));
                self.input(a.0, Input::Opened(a.1));
                self.input(b.0, Input::Opened(b.1));
            }
        }
    }

    fn run(&mut self, ms: u64) {
        let end = self.now + ms;
        while self.now < end {
            self.now += STEP;
            for p in 0..self.places.len() {
                let due = self.places[p]
                    .as_ref()
                    .and_then(Door::poll_timeout)
                    .is_some_and(|t| t <= self.now);
                if due {
                    self.input(p, Input::Tick);
                }
            }
            self.meet();
        }
    }

    fn alive(&self) -> Vec<usize> {
        (0..self.places.len())
            .filter(|p| self.places[*p].is_some())
            .collect()
    }

    fn door(&self, p: usize) -> &Door {
        self.places[p].as_ref().unwrap()
    }

    fn keepers(&self) -> Vec<usize> {
        self.alive()
            .into_iter()
            // A keeper alone that calls in for a moment to check keeps its door all the same.
            .filter(|p| matches!(self.door(*p).phase(), Phase::Keeping | Phase::Checking))
            .collect()
    }

    /// Every two places alive are linked, each knowing the other's name.
    fn all_linked(&self) -> bool {
        let alive = self.alive();
        alive.iter().all(|p| {
            let names: Vec<Name> = self
                .door(*p)
                .open_links()
                .filter_map(|(_, _, n)| n)
                .collect();
            alive
                .iter()
                .filter(|q| *q != p)
                .all(|q| names.contains(&self.door(*q).me()))
        })
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Places that come one after another (each after the last has settled) find one keeper,
    /// the first, and each is linked to each; every other place joined and was given the keeper's
    /// contact once.
    #[test]
    fn places_one_after_another_are_one_mesh(n in 1usize..6, seed in any::<u64>(), gaps in proptest::collection::vec(21_000u64..40_000, 5)) {
        let mut sim = Sim::default();
        for (k, gap) in gaps.iter().enumerate().take(n) {
            sim.start(seed.wrapping_add(k as u64));
            sim.run(*gap);
        }
        sim.run(20_000);
        prop_assert_eq!(sim.keepers(), vec![0]);
        prop_assert!(sim.all_linked());
        prop_assert_eq!(sim.door(0).mesh(), Some(Mesh::Founder));
        for p in 1..n {
            prop_assert_eq!(sim.door(p).mesh(), Some(Mesh::Joined));
            prop_assert_eq!(sim.entered.get(&p).cloned(), Some(vec![Sim::contact(0)]));
        }
        prop_assert!(!sim.entered.contains_key(&0));
    }

    /// The keeper goes: the first place of the roster still here keeps the door at once (within
    /// a step), and a place that comes after is linked to every place left and given the new
    /// keeper's contact.
    #[test]
    fn the_door_moves_when_its_keeper_goes(n in 2usize..5, seed in any::<u64>()) {
        let mut sim = Sim::default();
        for k in 0..n {
            sim.start(seed.wrapping_add(k as u64));
            sim.run(21_000);
        }
        sim.run(10_000);
        prop_assert!(sim.all_linked());
        let roster = sim.door(1).roster().to_vec();
        sim.stop(0);
        sim.run(STEP);
        let next = (1..n).find(|p| roster.get(1) == Some(&sim.door(*p).me())).unwrap();
        prop_assert_eq!(sim.keepers(), vec![next]);
        let late = sim.start(seed ^ 0xdead);
        sim.run(30_000);
        prop_assert_eq!(sim.keepers(), vec![next]);
        prop_assert!(sim.all_linked());
        prop_assert_eq!(sim.entered.get(&late).cloned(), Some(vec![Sim::contact(next)]));
    }

    /// A place cut off a while (a phone whose Wi-Fi went) keeps a door of its own, and so do the
    /// others if it kept theirs; once it is back, a check of a keeper alone brings the two doors
    /// together: one keeper, each linked to each, within 6 minutes (decision 0089).
    #[test]
    fn a_split_is_mended_by_the_checks(n in 2usize..5, seed in any::<u64>(), which in 0usize..4, gap in 10_000u64..180_000) {
        let mut sim = Sim::default();
        for k in 0..n {
            sim.start(seed.wrapping_add(k as u64));
            sim.run(21_000);
        }
        sim.run(10_000);
        prop_assert!(sim.all_linked());
        let p = which % n;
        sim.cut(p);
        sim.run(gap);
        prop_assert!(
            matches!(sim.door(p).phase(), Phase::Keeping | Phase::Checking),
            "the place cut off keeps a door of its own"
        );
        sim.heal(p);
        let mut waited = 0;
        while !(sim.keepers().len() == 1 && sim.all_linked()) && waited < 360_000 {
            sim.run(1_000);
            waited += 1_000;
        }
        prop_assert_eq!(sim.keepers().len(), 1, "keepers after {} ms", waited);
        prop_assert!(sim.all_linked(), "not each linked to each after {} ms", waited);
    }
}

/// Two places that start at the same instant both keep a door at first; a check brings one to
/// the other's, and that one is demoted and joins (here at a seed where the checks do not
/// collide, as is likely).
#[test]
fn two_at_once_meet_by_a_check() {
    let mut met = 0;
    for seed in 1..20u64 {
        let mut sim = Sim::default();
        sim.start(seed);
        sim.start(seed.wrapping_mul(7919));
        sim.run(5_500);
        assert_eq!(sim.keepers().len(), 2, "both keep a door first");
        sim.run(40_000);
        if sim.keepers().len() == 1 && sim.all_linked() {
            met += 1;
            let demoted: Vec<bool> = (0..2).map(|p| sim.door(p).checks().1).collect();
            assert_eq!(demoted.iter().filter(|d| **d).count(), 1);
        }
    }
    assert!(
        met >= 15,
        "two places at one instant met in {met} of 19 seeds"
    );
}

/// A line that came over a link is the only way the door learns another place's name: before
/// it, a link counts for nothing in the roster.
#[test]
fn the_keeper_answers_an_ask_with_its_contact_only_once_it_knows_it() {
    let (mut door, _) = Door::new(Name([1, 2, 3, 4]), 0, 7);
    let out = door.handle(5_000, Input::Tick);
    let keep = out.iter().find_map(|o| match o {
        Output::Meet {
            id,
            initiator: false,
            ..
        } => Some(*id),
        _ => None,
    });
    let keep = keep.expect("keeps the door after nobody answered");
    door.handle(6_000, Input::Opened(keep));
    door.handle(
        6_000,
        Input::Line(
            keep,
            Line::Tab {
                id: Name([9; 4]),
                keeper: false,
            },
        ),
    );
    let out = door.handle(6_000, Input::Line(keep, Line::Want { boxes: 0 }));
    assert!(
        !out.iter()
            .any(|o| matches!(o, Output::Say(_, Line::Mesh { .. })))
    );
    let out = door.handle(6_100, Input::Contact("c".into()));
    assert!(out.contains(&Output::Say(
        keep,
        Line::Mesh {
            contact: "c".into(),
            invites: vec![]
        }
    )));
}
