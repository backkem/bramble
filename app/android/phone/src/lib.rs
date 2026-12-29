//! Bramble on a phone: one box in the app's own directory, let into its owner's mesh by a code that another of their screens
//! shows, or with what `brambled admit` printed.
//!
//! The box is `bramble-home-node` and its screens are `bramble-screens`, the same as in Bramble's app for a computer;
//! their host is `oxidroid-xilem`: the window, the frames, the fingers, the way back, and a card that says how
//! the app last ended if it ended badly. What is here is what a phone has of its own:
//!
//! - `machine`: the machine code of the box's components, built in (`../make`) and found by their SHA-256; what the owner brings
//!   is compiled here. `place`: where the box lies, and how it runs.
//! - [`scan`]: how the camera reads a code. `network`: which one the phone uses, and what to say where no link comes.
//! - On Android: `phone`, the box and the screens' wishes; `own`, the phone's own apps and the workbench, and `added`,
//!   those that come as a file; `making`, what a workbench cost to make ready; `keep` ("Keep running", a foreground service, which
//!   also holds the box for a while), `clipboard`,
//!   `permission`, and `nearby` (the devices on this Wi-Fi).
//!
//! Unsafe code is in `machine` (the loading of machine code built into this library), in `in_place` (making it executable
//! where it lies), and the entry the runtime calls (`JNI_OnLoad`). Everything else denies it.

#![deny(unsafe_code)]

#[cfg(target_os = "android")]
#[allow(unsafe_code)]
mod in_place;
#[allow(unsafe_code)]
mod machine;
pub mod naming;
mod network;
#[cfg(any(target_os = "android", test))]
mod once;
mod place;
pub mod scan;

#[cfg(target_os = "android")]
mod added;
#[cfg(target_os = "android")]
mod clipboard;
#[cfg(target_os = "android")]
mod keep;
#[cfg(target_os = "android")]
mod making;
#[cfg(target_os = "android")]
mod nearby;
#[cfg(target_os = "android")]
mod own;
#[cfg(target_os = "android")]
mod permission;
#[cfg(target_os = "android")]
mod phone;
#[cfg(target_os = "android")]
mod rename;

/// This build. `BRAMBLE_BUILD` is what `cargo run -p xtask -- android` built it from.
#[cfg(target_os = "android")]
const BUILD: oxidroid_xilem::Build = oxidroid_xilem::Build {
    name: "Bramble",
    version: env!("CARGO_PKG_VERSION"),
    commit: match option_env!("BRAMBLE_BUILD") {
        Some(commit) => commit,
        None => "a build by hand",
    },
};

/// Called by Java when the application's static initializer loads the library: the way into Java is kept, and
/// the service's factory set beside the application's.
///
/// # Safety
/// Called by the runtime only, as `JNI_OnLoad`, with its VM, on the thread loading the library.
#[cfg(target_os = "android")]
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn JNI_OnLoad(
    vm: *mut core::ffi::c_void,
    _reserved: *mut core::ffi::c_void,
) -> i32 {
    use oxidroid_activity::{Priority, log};
    // SAFETY: the caller's guarantee.
    let version = unsafe { oxidroid_xilem::on_load(vm, c"bramble") };
    let service = keep::loaded();
    let files = added::loaded();
    log(
        Priority::Info,
        &format!(
            "JNI_OnLoad: the APK's class loader kept: {}; the service's factory set: {service}, the activity's: {files}",
            version > 0
        ),
    );
    version
}

#[cfg(target_os = "android")]
oxidroid_activity::activity!(begin);

/// An activity is made: the host's part, then the box started, once per process.
#[cfg(target_os = "android")]
fn begin(born: oxidroid_activity::Born<'_>) -> Box<dyn oxidroid_activity::Life> {
    let life = oxidroid_xilem::start::<phone::Bramble, ()>(born, BUILD);
    // After the host's own hook, which this one goes before.
    panics();
    let files = born.files.map(std::path::Path::to_owned);
    // One that Android ended out of sight and makes again has the intent it had: that was heard then.
    let again = !born.saved.is_empty();
    oxidroid_xilem::with_activity(born.java, "the box not started", |env, activity| {
        made(env, activity, files, again)
    });
    life
}

/// Has a panic of the reader of codes be only its own: it is said and caught where it was looked at the picture.
/// Any other goes on to the host's hook, which writes why and ends the app.
#[cfg(target_os = "android")]
fn panics() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let others = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if codereader::may_panic() {
                let at = info.location().map(ToString::to_string);
                let at = at.as_deref().unwrap_or("a place not known");
                oxidroid_activity::log(
                    oxidroid_activity::Priority::Warn,
                    &format!("the reader of codes lost a picture, at {at}"),
                );
                return;
            }
            others(info);
        }));
    });
}

/// An activity was made.
#[cfg(target_os = "android")]
fn made<'l>(
    env: &mut jrt::Env<'l>,
    activity: &framework::android::app::Activity,
    files: Option<std::path::PathBuf>,
    again: bool,
) -> Result<(), jrt::Error<'l>> {
    phone::created(env, activity, files);
    if let Some(intent) = activity.get_intent(env)?.filter(|_| !again) {
        added::asked(env, activity, &intent);
    }
    Ok(())
}
