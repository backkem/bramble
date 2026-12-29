//! How fast pictures came, and where the time of each went.

use bramble_screen_host::Drawn;
use serde_json::{Value, json};
use std::fmt::Write as _;
use std::time::{Duration, Instant};

/// The longest a picture may take to be there for every turn of a display with sixty.
const TURN: Duration = Duration::from_nanos(16_666_667);

fn millis(time: Duration) -> f64 {
    (time.as_secs_f64() * 1e5).round() / 100.0
}

/// The middle one, the one that a twentieth is over, and the longest.
fn spread(mut times: Vec<Duration>) -> Value {
    times.sort_unstable();
    let at = |part: f64| times[((times.len() - 1) as f64 * part).round() as usize];
    json!({ "middle": millis(at(0.5)), "95%": millis(at(0.95)), "most": millis(at(1.0)) })
}

/// What there is to say of these pictures, each with the moment it was there; and a table of all.
pub(crate) fn pace(times: &[(Instant, Drawn)]) -> Result<(Value, String), String> {
    let (Some((first, _)), Some((last, _))) = (times.first(), times.last()) else {
        return Err("no picture came since this was asked last".to_owned());
    };
    let gpu = |drawn: &Drawn| drawn.finished.unwrap_or_default();
    let all = |drawn: &Drawn| drawn.drew + drawn.showed + gpu(drawn);
    let each = |of: &dyn Fn(&Drawn) -> Duration| -> Vec<Duration> {
        times.iter().map(|(_, drawn)| of(drawn)).collect()
    };
    let took = each(&all);
    let mut answer = json!({
        "pictures": times.len(),
        "own_ms": spread(each(&|drawn| drawn.drew)),
        "total_ms": spread(took.clone()),
        "over_16.7ms": took.iter().filter(|took| **took > TURN).count(),
    });
    let time = last.duration_since(*first).as_secs_f64();
    if time > 0.0 {
        let a_second = (times.len() - 1) as f64 / time;
        answer["a_second"] = ((a_second * 10.0).round() / 10.0).into();
    }
    // In a window the GPU and the view work beside each other, and nobody waits for the one to be done.
    if times.iter().all(|(_, drawn)| drawn.finished.is_some()) {
        answer["gpu_after_ms"] = spread(each(&gpu));
    }
    let mut table = "came_ms,own_ms,gpu_after_ms,total_ms\n".to_owned();
    for (came, drawn) in times {
        let came = millis(came.duration_since(*first));
        let (own, gpu, total) = (millis(drawn.drew), millis(gpu(drawn)), millis(all(drawn)));
        let _ = writeln!(table, "{came},{own},{gpu},{total}");
    }
    Ok((answer, table))
}
