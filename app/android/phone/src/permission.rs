//! Asking the owner for one of Android's permissions, and hearing the answer: NativeActivity hears no
//! `onRequestPermissionsResult`, so the answer is looked for.

#![forbid(unsafe_code)]

use std::time::{Duration, Instant};

use framework::android::app::Activity;
use framework::android::content::pm::PackageManager;
use jrt::{Env, Error, JString};

/// How long the owner is given to answer Android's dialog.
const WATCH: Duration = Duration::from_secs(60);
/// How long the app is in front again, with nothing allowed, until that is a no: a dialog that was put away,
/// or one Android shows no more because it was answered with no twice before.
const STEADY: Duration = Duration::from_secs(3);
const EVERY: Duration = Duration::from_millis(250);

/// Whether the app is in front.
pub(crate) mod front {
    use std::sync::{Mutex, PoisonError};
    use std::time::{Duration, Instant};

    /// Since when it is, if it is.
    static SINCE: Mutex<Option<Instant>> = Mutex::new(None);

    /// It is now, or no longer.
    pub(crate) fn is(here: bool) {
        let mut since = SINCE.lock().unwrap_or_else(PoisonError::into_inner);
        *since = here.then(|| since.unwrap_or_else(Instant::now));
    }

    /// For how long it is, if it is.
    pub(crate) fn lasts() -> Option<Duration> {
        let since = SINCE.lock().unwrap_or_else(PoisonError::into_inner);
        since.map(|since| since.elapsed())
    }

    pub(crate) fn here() -> bool {
        lasts().is_some()
    }
}

/// Whether `name` is allowed; the owner is asked unless it is, `first` called before Android's dialog. On a
/// thread attached to Java's runtime, and not the main one. An error in words.
pub(crate) fn ask(
    env: &mut Env<'_>,
    activity: &Activity,
    name: &str,
    first: &dyn Fn(),
) -> Result<bool, String> {
    env.frame(16, |env| {
        Ok(ask_in(env, activity, name, first).map_err(|e| e.describe(env)))
    })
    .unwrap_or_else(|e| Err(e.to_string()))
}

fn ask_in<'l>(
    env: &mut Env<'l>,
    activity: &Activity,
    name: &str,
    first: &dyn Fn(),
) -> Result<bool, Error<'l>> {
    let name = JString::new(env, name)?;
    if granted(env, activity, &name)? {
        return Ok(true);
    }
    first();
    let before = activity.should_show_request_permission_rationale(env, &name)?;
    activity.request_permissions(env, &[&*name], 2)?;
    let start = Instant::now();
    while start.elapsed() < WATCH {
        std::thread::sleep(EVERY);
        if env.frame(8, |env| granted(env, activity, &name))? {
            return Ok(true);
        }
        // A no in the dialog: Android now asks for a reason to be shown, or no longer does.
        let now = env.frame(8, |env| {
            activity.should_show_request_permission_rationale(env, &name)
        })?;
        let steady = front::lasts().is_some_and(|lasts| lasts.min(start.elapsed()) > STEADY);
        if now != before || steady {
            return Ok(false);
        }
    }
    Ok(false)
}

/// Whether it is allowed now; nobody is asked.
pub(crate) fn granted<'l>(
    env: &mut Env<'l>,
    activity: &Activity,
    name: &JString,
) -> Result<bool, Error<'l>> {
    Ok(activity.check_self_permission(env, name)? == PackageManager::PERMISSION_GRANTED)
}
