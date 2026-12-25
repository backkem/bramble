//! A player who looks a second ahead: tries each direction on a copy of the round and takes the best.

use crate::{End, Phase, Play, Point, Round, Steer};
use std::f32::consts::TAU;

/// The way to go, one of `ways` around the circle, or `None` if every one of them ends the round.
pub(crate) fn best_way(play: &Play, now: f64, ways: u32) -> Option<Point> {
    let scored = (0..ways).filter_map(|way| {
        let direction = Point::toward(way as f32 * TAU / ways as f32);
        look(play.round(), now, direction).map(|score| (score, direction))
    });
    scored
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, way)| way)
}

/// How good it is to go that way for a second.
fn look(round: &Round, now: f64, direction: Point) -> Option<f32> {
    let mut round = round.clone();
    let had = round.eaten_in_all();
    round.steer(Steer::Along(direction));
    for tick in 1..=30 {
        round.advance(now + f64::from(tick) / 30.0);
        if matches!(round.phase(), Phase::Over { .. }) {
            return None;
        }
        if round.eaten_in_all() > had {
            return Some(1000.0 - tick as f32);
        }
    }
    let tip = round.tip().0;
    let near = round.berries().iter().map(|berry| berry.at.distance(tip));
    let room = round.field().room(tip).min(8.0);
    Some(room - near.fold(f32::MAX, f32::min))
}

/// Plays the round to its end by `steer`, which is given the way to go, or `None` to go straight on:
/// eats `berries`, then grows into the edge. Returns the frames it took and what ended it.
pub(crate) fn play_a_round(
    play: &mut Play,
    berries: u32,
    ways: u32,
    mut steer: impl FnMut(&mut Play, u32, Point),
) -> (u32, End) {
    for frame in 0..60 * 120 {
        let now = f64::from(frame) / 60.0;
        if let Phase::Over { end, .. } = play.round().phase() {
            return (frame, end);
        }
        // A look every tenth of a second, once the sprout has risen.
        if frame >= 75 && frame % 6 == 3 {
            let field = play.round().field();
            let tip = play.round().tip().0;
            let way = if play.round().eaten_in_all() < berries {
                best_way(play, now, ways)
            } else if tip.x < field.width / 2.0 {
                Some(Point::new(-1.0, 0.0))
            } else {
                Some(Point::new(1.0, 0.0))
            };
            if let Some(way) = way {
                steer(play, frame, way);
            }
        }
        play.advance(now);
    }
    panic!("the round has no end");
}
