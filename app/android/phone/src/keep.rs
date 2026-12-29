//! "Keep running": a foreground service that keeps the process, and with it the box, in the
//! foreground while the app is away.
//!
//! The same service holds the box for a while where nobody turned that on ([`For`]). Android freezes an app within seconds of
//! its going out of sight, and what goes on in its box with it:
//!
//! - for a **page**, from when an app of the mesh is opened in the phone's browser, which is then in front of this app, until
//!   ten minutes after the last connection to the box's port. Not until the app is in sight: the owner goes back and forth;
//! - for the **workbench**, from when the app goes out of sight until that is at rest for as long, or the app is in sight
//!   again: something is computed there, or connected, or it is still made ready.
//!
//! Neither asks whether it may show its notice. There is one notice at a time, and "Keep running" goes before the others.
//!
//! The box runs while the notice is there, and no longer. Each has a Stop, which stops the box in order
//! ([`Node::rests`](home::Node::rests)): its port is closed, the mesh hears that it leaves, and what was worked on at the
//! workbench is saved, which the notice says and stays for. So does the end of those ten minutes, unless the app is in sight then.
//! Turned off in the app, which is in sight then, "Keep running" stops nothing. The box starts again when the app comes in
//! sight.
//!
//! The notification has a Stop and no tap. The service starts the box itself if it is not running yet (`phone::wakes`), so the
//! box is held by the process the service keeps, not by the activity.
//!
//! Nothing runs before the owner turns it on, opens a page or leaves a workbench. Turning it on asks for `POST_NOTIFICATIONS` once
//! (Android's dialog over the activity; never again if refused: a file in the app's directory
//! says it was asked), then starts `rust.android.app.Service$Rust`, which Android makes by name
//! from the manifest and which puts itself in the foreground with its notification. Turned off, the
//! service is stopped; the Task Manager's Stop ends the process with it, and the next start says so.
//! The service runs on while the box starts again, and its notice says nothing of that.

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use framework::android::app::{
    Activity, Notification, NotificationBuilder, NotificationChannel, NotificationManager,
    PendingIntent, Service, ServiceImpl, ServiceRust,
};
use framework::android::content::pm::{PackageManager, ServiceInfo};
use framework::android::content::{Context, Intent};
use framework::android::os::IBinder;
use framework::android::{ManifestPermission, RDrawable};
use framework::java::lang::CharSequence;
use home::away::AtPort;
use jrt::{Env, Error, Global, JString, Local};

use crate::permission::front;
use crate::{own, phone};

/// The notification channel's id and name.
const CHANNEL: &str = "keep-running";
const CHANNEL_NAME: &str = "Keep running";
/// The notification's id, the service's one.
const NOTIFICATION: i32 = 1;
const TITLE: &str = "Bramble keeps its box running";
const TEXT: &str = "The box runs while this notice is here";
/// What it says while the box saves what was worked on, as it stops.
const SAVES: &str = "Saving";
const SAVES_TEXT: &str = "What you worked on is saved, then the box stops";
/// What the notice's button says, and what the service is asked with then.
const STOP: &str = "Stop";
const STOPS: &str = "stop";

/// How long the notice waits for a box without a workbench to stop.
const STOPPING: Duration = Duration::from_secs(5);

/// How long the box is still held once nobody is at the port, or nothing goes on at the workbench.
const IDLE: Duration = Duration::from_secs(10 * 60);
/// How often that is looked at.
const LOOKS: Duration = Duration::from_secs(1);
/// How long the app is out of the front until it is taken to be out of sight, and not behind a question of Android's.
/// It may start a service from there for some seconds.
const GONE: Duration = Duration::from_millis(700);

/// What the box is held for while it is not to keep running for good.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum For {
    /// An app of the mesh, open in the browser.
    Page,
    /// The workbench.
    Bench,
}

impl For {
    const ALL: [Self; 2] = [Self::Bench, Self::Page];

    /// Whether it is held for this now.
    fn on(self) -> &'static AtomicBool {
        static ON: [AtomicBool; 2] = [const { AtomicBool::new(false) }; 2];
        &ON[self as usize]
    }

    /// The notice's title and text.
    fn notice(self) -> (&'static str, &'static str) {
        match self {
            Self::Page => (
                "Bramble serves a page",
                "The box runs while you use it in the browser",
            ),
            Self::Bench => (
                "Bramble's workbench goes on",
                "The box runs until it has nothing more to do",
            ),
        }
    }

    /// For the lines.
    fn word(self) -> &'static str {
        match self {
            Self::Page => "held for a page",
            Self::Bench => "held for the workbench",
        }
    }

    /// Whether it still wants the box: something goes on, or did since this was asked `last`.
    fn wants(self, last: &mut AtPort) -> bool {
        match self {
            Self::Page => {
                let now = phone::node().at_port();
                now.open > 0 || std::mem::replace(last, now) != now
            }
            Self::Bench => phone::node().works(),
        }
    }
}

/// The app's own directory, for the two files below.
static FILES: OnceLock<PathBuf> = OnceLock::new();
/// Whether the box is to keep running: as the owner asked, until the service says otherwise.
static ON: AtomicBool = AtomicBool::new(false);

/// The service, while it is in the foreground.
static SERVICE: Mutex<Option<Global<ServiceRust>>> = Mutex::new(None);

fn running() -> std::sync::MutexGuard<'static, Option<Global<ServiceRust>>> {
    SERVICE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The file that says the dialog was asked once.
const ASKED: &str = "notifications-asked";
/// The file the service leaves while it runs in the foreground.
const RUNNING: &str = "service-running";

fn file(name: &str) -> Option<PathBuf> {
    FILES.get().map(|dir| dir.join(name))
}

/// Whether the box is to keep running while the app is out of sight.
pub fn on() -> bool {
    ON.load(Ordering::SeqCst)
}

/// The same, for the log.
pub fn word() -> &'static str {
    match on() {
        true => "to keep running",
        false => "not to keep running",
    }
}

/// It is so now, and what is to be said of it.
fn is(on: bool, words: &str) {
    ON.store(on, Ordering::SeqCst);
    phone::node().tell(&format!("keep running: {words}"));
}

/// Whether anything holds the box while the app is out of sight.
pub(crate) fn holds() -> bool {
    on() || For::ALL.iter().any(|held| held.on().load(Ordering::SeqCst))
}

/// The app's directory, at the first activity of the process. A service left in the foreground by the last
/// process (its file still there) is said.
pub fn begins(files: PathBuf) {
    if FILES.set(files).is_err() {
        return;
    }
    if let Some(running) = file(RUNNING).filter(|r| r.exists()) {
        let _ = std::fs::remove_file(running);
        is(false, "Android or its Task Manager ended the app last time");
    }
}

/// The owner turned it on or off. On the main thread, with the activity in front: Android lets no other
/// start a service so.
pub fn wished<'l>(env: &mut Env<'l>, activity: &Activity, on: bool) {
    ON.store(on, Ordering::SeqCst);
    let done = match on {
        true => asks(env, activity).and_then(|()| start(env, activity)),
        false => service(env, activity)
            .and_then(|intent| activity.stop_service(env, Some(&*intent)).map(|_| ())),
    };
    if let Err(e) = done {
        let words = e.describe(env);
        is(!on, &format!("not done: {words}"));
    }
}

/// What it is held for, if it is not to keep running for good.
fn why() -> Option<For> {
    let mut all = For::ALL.into_iter();
    all.find(|held| held.on().load(Ordering::SeqCst))
}

/// Nothing holds the box for a while any more.
fn lets_go() {
    for held in For::ALL {
        held.on().store(false, Ordering::SeqCst);
    }
}

/// The app is out of the front: with a workbench the box is held, if the app stays away. It returns at once.
pub(crate) fn left() {
    // Beside a page too, which is over sooner than what goes on at a workbench may be.
    let held = on() || For::Bench.on().load(Ordering::SeqCst);
    if held || !(phone::node().running() && phone::node().has_workbench()) {
        return;
    }
    let holds_it = || {
        std::thread::sleep(GONE);
        if let Some(phone) = own::phone_there().filter(|_| !front::here()) {
            phone.on_main("the workbench goes on", |env, activity| {
                if !front::here() {
                    holds_for(For::Bench, env, activity);
                }
                Ok(())
            });
        }
    };
    // Without the thread the box rests, and what was worked on is saved.
    let _ = std::thread::Builder::new()
        .name("gone".into())
        .spawn(holds_it);
}

/// The box is held for this from now on, unless it is to keep running anyway. On the main thread, with the activity in
/// front until now.
pub(crate) fn holds_for(why: For, env: &mut Env<'_>, activity: &Activity) {
    if on() || why.on().load(Ordering::SeqCst) {
        return;
    }
    let word = why.word();
    // The service itself comes on this thread too, after this.
    if let Err(e) = start(env, activity) {
        let words = e.describe(env);
        phone::node().tell(&format!("{word}: not done: {words}"));
        return;
    }
    why.on().store(true, Ordering::SeqCst);
    let watch = std::thread::Builder::new().name("held".into());
    if let Err(e) = watch.spawn(move || watch_over(why)) {
        // Held until the owner ends it, then.
        phone::node().tell(&format!("{word}: no thread to end it: {e}"));
    }
}

/// Ends the holding once nothing wanted the box for [`IDLE`]; for the workbench also once the app is in sight.
fn watch_over(why: For) {
    let mut last = phone::node().at_port();
    let mut since = Instant::now();
    let held = || why.on().load(Ordering::SeqCst);
    while held() && since.elapsed() < IDLE {
        std::thread::sleep(LOOKS);
        if why == For::Bench && (front::here() || !phone::node().running()) {
            break;
        }
        if why.wants(&mut last) {
            since = Instant::now();
        }
    }
    if !why.on().swap(false, Ordering::SeqCst) || holds() {
        return;
    }
    let word = why.word();
    match front::here() {
        true => phone::node().tell(&format!("{word}: the box runs on, the app is in sight")),
        false => rests(word, || !front::here() && !holds()),
    }
    ends();
}

/// Has the box stop, and waits for that: no longer than [`STOPPING`], or with a workbench until what was worked on there is
/// saved, which the notice says.
fn rests(why: &'static str, still: fn() -> bool) {
    let (done, is_done) = std::sync::mpsc::channel();
    let has_work = phone::node().has_workbench();
    let stops = move || {
        phone::node().rests(why, &still);
        let _ = done.send(());
    };
    let spawned = std::thread::Builder::new()
        .name("rests".into())
        .spawn(stops);
    if let Err(e) = spawned {
        return phone::node().tell(&format!("{why}: no thread to stop the box on: {e}"));
    }
    let (since, mut said) = (Instant::now(), false);
    // It goes on by itself if it takes longer.
    while has_work || since.elapsed() < STOPPING {
        let over = is_done.recv_timeout(STOPPING / 20);
        if !matches!(over, Err(std::sync::mpsc::RecvTimeoutError::Timeout)) {
            return;
        }
        if !said && phone::node().shown().saving().is_some() {
            said = true;
            says_saving();
        }
    }
}

/// The notice says that what was worked on is being saved.
fn says_saving() {
    let said = jrt::attach("saving", |env| {
        let service = running();
        let said = service.as_ref().map(|service| foreground(env, service));
        said.map_or(Ok(()), |said| said.map_err(|e| e.describe(env)))
    });
    if !matches!(said, Ok(Ok(()))) {
        phone::node().tell(&format!("the notice does not say it saves: {said:?}"));
    }
}

/// Ends the service, and its notice with it, unless the box is to be held again by now.
fn ends() {
    if holds() {
        return;
    }
    let ended = jrt::attach("ends", |env| {
        let service = running().take();
        service.is_none_or(|service| service.stop_self(env).is_ok())
    });
    if !matches!(ended, Ok(true)) {
        phone::node().tell("the service did not end");
    }
}

fn service<'l>(env: &mut Env<'l>, activity: &Activity) -> Result<Local<'l, Intent>, Error<'l>> {
    let class = env.class_object::<ServiceRust>()?;
    let context: &Context = activity;
    Intent::new_context_class(env, Some(context), Some(&*class))
}

/// Asks the owner, once, whether the notice may be shown.
fn asks<'l>(env: &mut Env<'l>, activity: &Activity) -> Result<(), Error<'l>> {
    let permission = JString::new(env, ManifestPermission::POST_NOTIFICATIONS)?;
    if !granted(env, activity, &permission)?
        && let Some(asked) = file(ASKED).filter(|f| !f.exists())
    {
        // Refused, the service runs all the same, without a notice.
        let _ = std::fs::write(asked, b"");
        activity.request_permissions(env, &[&*permission], 1)?;
    }
    Ok(())
}

fn start<'l>(env: &mut Env<'l>, activity: &Activity) -> Result<(), Error<'l>> {
    let intent = service(env, activity)?;
    activity
        .start_foreground_service(env, Some(&*intent))?
        .ok_or_else(|| Error::Null("startForegroundService: no service".into()))?;
    Ok(())
}

fn granted<'l>(
    env: &mut Env<'l>,
    activity: &Activity,
    permission: &JString,
) -> Result<bool, Error<'l>> {
    Ok(activity.check_self_permission(env, permission)? == PackageManager::PERMISSION_GRANTED)
}

/// Sets the service's factory, in `JNI_OnLoad`: whether it was set.
pub fn loaded() -> bool {
    ServiceRust::set_factory(|| KeepRunning)
}

/// The service's Rust side.
pub struct KeepRunning;

impl ServiceImpl for KeepRunning {
    fn on_create<'l>(&self, env: &mut Env<'l>, this: &ServiceRust) -> Result<(), Error<'l>> {
        this.super_on_create(env)
    }

    fn on_start_command<'l>(
        &self,
        env: &mut Env<'l>,
        this: &ServiceRust,
        intent: Option<&Intent>,
        _flags: i32,
        _start_id: i32,
    ) -> Result<i32, Error<'l>> {
        let action = intent.map(|intent| intent.get_action(env)).transpose()?;
        if let Some(action) = action.flatten()
            && action.to_rust(env)? == STOPS
        {
            const WHY: &str = "Stop on the notice";
            lets_go();
            is(false, WHY);
            let stops = || {
                rests(WHY, || true);
                ends();
            };
            if std::thread::Builder::new()
                .name("stop".into())
                .spawn(stops)
                .is_err()
            {
                phone::node().stop();
                this.stop_self(env)?;
            }
            return Ok(Service::START_NOT_STICKY);
        }
        // What the service is there for, if the activity has not started it.
        phone::wakes();
        let held = foreground(env, this).and_then(|()| Global::new(env, this));
        match held {
            Ok(service) => {
                let held = holds();
                *running() = held.then_some(service);
                if let Some(f) = file(RUNNING) {
                    let _ = std::fs::write(f, b"");
                }
                if on() {
                    is(true, "the service in the foreground");
                } else if let Some(why) = why() {
                    let word = why.word();
                    phone::node().tell(&format!("{word}: the service in the foreground"));
                } else {
                    // It was let go before the service was there.
                    this.stop_self(env)?;
                }
            }
            Err(e) => {
                let words = e.describe(env);
                lets_go();
                is(false, &format!("not in the foreground: {words}"));
                this.stop_self(env)?;
            }
        }
        Ok(Service::START_NOT_STICKY)
    }

    fn on_bind<'l>(
        &self,
        _env: &mut Env<'l>,
        _this: &ServiceRust,
        _intent: Option<&Intent>,
    ) -> Result<Option<Local<'l, IBinder>>, Error<'l>> {
        Ok(None)
    }

    fn on_destroy<'l>(&self, env: &mut Env<'l>, this: &ServiceRust) -> Result<(), Error<'l>> {
        if let Some(f) = file(RUNNING) {
            let _ = std::fs::remove_file(f);
        }
        lets_go();
        *running() = None;
        is(false, "the service stopped");
        this.super_on_destroy(env)
    }
}

/// The channel, the notification, and `startForeground` with the special-use type.
fn foreground<'l>(env: &mut Env<'l>, this: &ServiceRust) -> Result<(), Error<'l>> {
    let context: &Context = this;
    let manager = context
        .get_system_service_class::<NotificationManager>(env)?
        .ok_or_else(|| Error::Null("getSystemService(NotificationManager.class)".into()))?;
    let id = JString::new(env, CHANNEL)?;
    let name = JString::new(env, CHANNEL_NAME)?;
    let channel = NotificationChannel::new(
        env,
        Some(&*id),
        Some(text(&name)),
        NotificationManager::IMPORTANCE_LOW,
    )?;
    manager.create_notification_channel(env, &channel)?;
    let notification = notification(env, context, &id)?;
    this.start_foreground(
        env,
        NOTIFICATION,
        &notification,
        ServiceInfo::FOREGROUND_SERVICE_TYPE_SPECIAL_USE,
    )
}

/// The notification: ongoing, with no tap, and Stop.
fn notification<'l>(
    env: &mut Env<'l>,
    context: &Context,
    channel: &JString,
) -> Result<Local<'l, Notification>, Error<'l>> {
    let saves = phone::node().shown().saving().is_some();
    let (title, words) = match why() {
        _ if saves => (SAVES, SAVES_TEXT),
        Some(why) if !on() => why.notice(),
        _ => (TITLE, TEXT),
    };
    let title = JString::new(env, title)?;
    let words = JString::new(env, words)?;
    let builder = NotificationBuilder::new(env, Some(context), Some(channel))?;
    builder.set_content_title(env, Some(text(&title)))?;
    builder.set_content_text(env, Some(text(&words)))?;
    builder.set_small_icon(env, RDrawable::STAT_SYS_UPLOAD)?;
    builder.set_ongoing(env, true)?;
    if saves {
        // It is on its way to the end already.
        return builder.build(env);
    }
    let class = env.class_object::<ServiceRust>()?;
    let stops = Intent::new_context_class(env, Some(context), Some(&*class))?;
    let action = JString::new(env, STOPS)?;
    stops.set_action(env, Some(&action))?;
    let stops =
        PendingIntent::get_service(env, Some(context), 0, &stops, PendingIntent::FLAG_IMMUTABLE)?;
    let word = JString::new(env, STOP)?;
    builder.add_action(
        env,
        RDrawable::STAT_SYS_UPLOAD,
        Some(text(&word)),
        stops.as_deref(),
    )?;
    builder.build(env)
}

fn text(s: &JString) -> &CharSequence {
    jrt::up(s)
}
