# 0088. The meeting's wait by the wall clock

Status: accepted for rung E2 (a member of a mesh by the meeting, on a phone), 2026-12-22. Mends
the meeting's timer, which decision 0087 lists among the places that measure an age in virtual
time ("The meeting's timer").

## Question

E2's first question (a rung of the Android app's plan): is the meeting's capability, 3600 s
of wall time, minted again when a sleep has outlived it, or does the keeper of the door stay shut
out?

It is minted again. At the capability's end the meeting's session fails `AuthorizationExpired`
(siggy's session, spec §6.3), the meeting ends, closes its relay and its sockets, and tells the
door `Closed`; the door makes a new meeting, whose capability is minted for an hour from then
(`session.rs`, `CAPABILITY_S`). That end is a deadline of the wall clock, and the component waited
for it with one wait of the monotonic clock: `deadline - now`, read when the wait began. A
machine's monotonic clock stops while it sleeps (Linux, Android, macOS; decision 0087), so after
a sleep the wait went on for what was left of it in waking time, up to an hour. Any other event
woke the loop sooner and the deadline was read again, so in practice the end came at the next
event: the doorbell's keepalive (a listen is pinged 30 s after it last heard anything), a frame on
a link. A meeting with nothing of the kind had nothing to bound it.

## Decision

1. **The wait is by the wall.** The component waits on its monotonic clock a slice at a time, at
   most `WALL_SLICE` (5 s), and reads the wall clock after each: `bramble_meeting::wait_for(deadline,
   now)` says how long the next slice is, or that the deadline has come. A deadline a sleep passed
   is seen at most a slice of waking time after the wake, whatever else the meeting is doing.
2. **What the doorbell hands the session is acted on at once.** The check found a second fault
   behind the first. At the wake the doorbell's timer is due before the session's, and its commands
   reach the session by `Meeting::later`, which leaves the session's outputs queued; the session
   fails `AuthorizationExpired` there (siggy checks the expiry on every input), and the failure was
   carried out only at the meeting's next event: the relay's word that the listen ended, when the
   relay can still say it, or, when it cannot, whatever came next (11 s later in the check).
   `Meeting::tick` now drains what is queued after the doorbell's tick.
3. **Nothing else changes.** The place's deadlines were already readings of the wall clock; the
   session, the door and the relay decide as before. The capability's end is heard, the listen
   believed alive closed, a new meeting made with a new hour, and its listen is a new socket.
4. **The check.** `scenarios/tests/meeting.rs`,
   `a_keepers_hour_that_passed_in_a_sleep_ends_by_the_wall_and_it_listens_again`: the keeper alone,
   no link and no frames, every device's wall clock stepped 3,600 s at 30 s with virtual time still
   (wasmnet's `Op::WallStep`, as `bramble-native-host` puts it after a sleep), and its uplink down
   from the step for 20 s, so that what the relay says of the old listen never reaches it, as after
   a real sleep. The keeper must say the authorization expired within 6 s of the step, close the
   sockets open at the step and open new ones, and a place arriving after the step must meet it at
   the door. It fails without either mend: the end heard at 44.1 s (the doorbell's ping) with one
   monotonic wait, at 42.3 s (the next event) without the drain; with both, at 31.2 s. The laws of `wait_for` and a machine that
   sleeps through a deadline are in the crate's tests (`src/tests/wall.rs`).

## Consequences

- **A cost E4 measures.** Five-second slices wake the meeting twelve times a minute for as long as
  it lives, each wake a read of the clock and a poll of what is pending. Next to the fabric's
  heartbeat a second it is nothing today; E4 ("a phone's manners", a day's battery) must count it,
  and it is written down there.
- **Later, the host's own notice.** The native host knows the step when it sees it
  (`bramble-native-host`'s `Watch::at`, which puts `Op::WallStep`); were wasmnet to wake every
  device's pending monotonic waits at a wall step, the meeting would read the wall then, and the
  slice could grow to a minute or go. Not now: it is a change to wasmnet's clock for one reader.
- **The listen is new.** After a sleep that outlived the hour, the listen the meeting believed alive
  is closed by the meeting itself and a new one opened on a new socket for the new hour (the check
  shows both). After a sleep shorter than the hour the capability is still good and the meeting
  believes its listen alive while the relay dropped it long ago; when the box learns that is the
  WebSocket's and the doorbell's matter (its keepalive at 30 s), not the timer's, and E2's design
  takes it up.

## Not chosen

- **One monotonic wait, recomputed on every event** (as before): right whenever something wakes
  the loop, unbounded when nothing does.
- **A shorter slice** (1 s): five times the wakes for a lateness that no deadline of the meeting
  needs; the doorbell's own timing is in seconds and already wakes the loop.
- **Waking by the host's step now**: see above; it needs wasmnet to deliver a wall step to the
  devices that wait, which no other reader needs yet.
