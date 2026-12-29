//! Devices on the same Wi-Fi: Android 17's local network permission, which an app of target level
//! 37 must hold to send to, connect to or hear from an address of its own network (the PC on the
//! same Wi-Fi is one), and which Android asks as finding and connecting to nearby devices
//! (decision 0089). Asked when the box is about to meet for the first time: a code was read, or the owner's
//! block holds a meeting line; never at the first start. Without it the meeting goes on:
//! the relay and the places beyond this Wi-Fi are reached as before, and only a peer's candidate on
//! this network is lost (the router's uplink drops a datagram the system refuses and keeps its
//! socket). Allowed later in Settings, the next start of the box takes it.

#![forbid(unsafe_code)]

use std::sync::atomic::{AtomicBool, Ordering};

use framework::android::app::Activity;
use jrt::{Env, JString};

use crate::permission;

/// What is said when the owner did not allow it.
const REFUSED: &str = "devices on this Wi-Fi: not allowed, so the box meets through the relay only (to allow it: Settings, \
                       Apps, Bramble, Permissions, Nearby devices; then open the app again)";

/// The permission (`Manifest.permission.ACCESS_LOCAL_NETWORK`, level 37).
pub const PERMISSION: &str = "android.permission.ACCESS_LOCAL_NETWORK";

/// Whether the owner has not allowed it, as far as was asked: Android tells nobody when that changes.
static KEPT_OFF: AtomicBool = AtomicBool::new(false);

/// Whether this phone may not reach the devices on its Wi-Fi.
pub fn kept_off() -> bool {
    KEPT_OFF.load(Ordering::SeqCst)
}

/// Whether this Android asks for it at all.
fn asks() -> bool {
    let level =
        oxidroid_activity::property(c"ro.build.version.sdk").and_then(|v| v.parse::<u32>().ok());
    level.is_none_or(|level| level >= 37)
}

/// Looks whether it is allowed, and asks nobody.
pub fn look(env: &mut Env<'_>, activity: &Activity) {
    let allowed =
        JString::new(env, PERMISSION).and_then(|p| permission::granted(env, activity, &p));
    KEPT_OFF.store(asks() && !matches!(allowed, Ok(true)), Ordering::SeqCst);
}

/// Asks for the permission unless it is held, `first` called before Android's dialog, and waits for the
/// owner's answer: what to say. On a thread attached to Java's runtime, and not the main one.
pub fn ask(env: &mut Env<'_>, activity: &Activity, first: &dyn Fn()) -> String {
    let asked = match asks() {
        true => permission::ask(env, activity, PERMISSION, first),
        false => Ok(true),
    };
    match asked {
        Ok(allowed) => {
            KEPT_OFF.store(!allowed, Ordering::SeqCst);
            match allowed {
                true => "devices on this Wi-Fi: allowed".to_owned(),
                false => REFUSED.to_owned(),
            }
        }
        Err(e) => format!("devices on this Wi-Fi: not asked: {e}"),
    }
}
