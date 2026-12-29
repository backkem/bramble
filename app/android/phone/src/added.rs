//! An app added to the phone's own from a file: opened with this app from another one, sent to it, or picked here.
//!
//! It is copied into the app's own directory first, a piece at a time: a workbench's (decision 0119) is of hundreds of
//! megabytes, more than an app has memory for. What is there half, or was not asked about to the end, goes at the next
//! start. Then it is looked at, and the owner is asked, once, in a dialog of Android's own. What is no app is refused in
//! words, as soon as its beginning says so, and so is one that the phone has no room or no memory for.
//!
//! An app is compiled then, on a thread beside, and kept. One that is called as another that was added is likely a later
//! version of it: then the question is whether it takes that one's place, with its card and all that is its own, or is one
//! more. A workbench is the box's, which makes it ready by itself; there is one, so another takes its place. So is a
//! development environment for it (decision 0124), which the box starts anew for.
//!
//! Whoever has the file is asked for it by its `content` address, which Android lends this app for that: nothing is asked of the owner's files at large.

#![forbid(unsafe_code)]

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use bramble_native_host::components::hex;
use bramble_native_host::free;
use framework::android::app::{
    Activity, AlertDialogBuilder, NativeActivityImpl, NativeActivityRust,
};
use framework::android::content::{
    Context, DialogInterfaceOnClickListener, DialogInterfaceOnClickListenerRust, Intent,
};
use framework::android::database::Cursor;
use framework::android::net::Uri;
use framework::java::lang::RunnableRust;
use jrt::{ByteArray, Env, Error, Global, JString, Local};
use screens::{Comes, Devenv, WORKBENCH};
use sha2::{Digest as _, Sha256};

use crate::phone::{files, home, node};
use crate::{naming, own};

/// By what the picker's answer is known.
const PICKED: i32 = 47;

/// What an activity of this app hears that its Java class alone is told.
struct Hears;

impl NativeActivityImpl for Hears {
    fn on_new_intent<'l>(
        &self,
        env: &mut Env<'l>,
        this: &NativeActivityRust,
        intent: Option<&Intent>,
    ) -> Result<(), Error<'l>> {
        this.super_on_new_intent(env, intent)?;
        if let Some(intent) = intent {
            asked(env, this, intent);
        }
        Ok(())
    }

    fn on_activity_result<'l>(
        &self,
        env: &mut Env<'l>,
        this: &NativeActivityRust,
        request: i32,
        result: i32,
        data: Option<&Intent>,
    ) -> Result<(), Error<'l>> {
        this.super_on_activity_result(env, request, result, data)?;
        // Nothing was picked, or it is somebody else's.
        if let Some(data) = data.filter(|_| request == PICKED && result == Activity::RESULT_OK)
            && let Some(uri) = data.get_data(env)?
        {
            takes(env, this, &uri);
        }
        Ok(())
    }
}

/// Has every activity of this app be one that hears of files. In `JNI_OnLoad`: whether it was the first to ask.
pub(crate) fn loaded() -> bool {
    NativeActivityRust::set_factory(|| Hears)
}

/// What the app was asked for: a file to be opened with it, or sent to it, or none of that. On the main thread.
pub(crate) fn asked(env: &mut Env<'_>, activity: &Activity, intent: &Intent) {
    match handed(env, intent) {
        Ok(Some(uri)) => takes(env, activity, &uri),
        Ok(None) => {}
        Err(e) => {
            let words = e.describe(env);
            node().tell(&format!(
                "what the app was opened with was not read: {words}"
            ));
        }
    }
}

fn handed<'l>(env: &mut Env<'l>, intent: &Intent) -> Result<Option<Local<'l, Uri>>, Error<'l>> {
    // Opened again from the list of recent apps: that file was asked about when it was opened.
    if intent.get_flags(env)? & Intent::FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0 {
        return Ok(None);
    }
    let Some(action) = intent.get_action(env)? else {
        return Ok(None);
    };
    match action.to_rust(env)?.as_str() {
        Intent::ACTION_VIEW => intent.get_data(env),
        Intent::ACTION_SEND => {
            let stream = JString::new(env, Intent::EXTRA_STREAM)?;
            intent.get_parcelable_extra::<Uri>(env, Some(&stream))
        }
        _ => Ok(None),
    }
}

/// Has the owner pick a file. On the main thread.
pub(crate) fn picks<'l>(env: &mut Env<'l>, activity: &Activity) -> Result<(), Error<'l>> {
    let action = JString::new(env, Intent::ACTION_OPEN_DOCUMENT)?;
    let intent = Intent::new_string_uri(env, Some(&action), None)?;
    let openable = JString::new(env, Intent::CATEGORY_OPENABLE)?;
    intent.add_category(env, Some(&openable))?;
    // Of every kind: what a file of this one is said to be differs from one app to the next, and what is not of the
    // kind asked for could not be picked.
    let every = JString::new(env, "*/*")?;
    intent.set_type(env, Some(&every))?;
    let picks = activity.start_activity_for_result(env, Some(&intent), PICKED);
    if let Err(e) = picks {
        let words = e.describe(env);
        node().tell(&format!("no file was picked: {words}"));
        return says(
            env,
            activity,
            "No file can be picked",
            "This phone has no app for that.",
        );
    }
    Ok(())
}

/// Looks at the file, on a thread beside, and then asks the owner. On the main thread.
fn takes(env: &mut Env<'_>, activity: &Activity, uri: &Uri) {
    let kept = Global::new(env, activity).and_then(|a| Ok((a, Global::new(env, uri)?)));
    let (activity, uri) = match kept {
        Ok(kept) => kept,
        Err(e) => {
            let words = e.describe(env);
            return node().tell(&format!("a file was not taken: {words}"));
        }
    };
    beside("file", move |env| {
        let read = read(env, &activity, &uri);
        on_main(env, activity, move |env, activity| match read {
            Ok(file) => asks(env, activity, file),
            Err(why) => {
                node().tell(&format!("a file was refused: {why}"));
                says(env, activity, "Not added", &why)
            }
        });
    });
}

/// A copy of a file that nobody has decided about, gone with this unless it was moved.
struct Copied(PathBuf);

impl Drop for Copied {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Where such copies lie.
fn coming(files: &Path) -> PathBuf {
    files.join("coming")
}

impl Copied {
    /// It, to be somebody else's.
    fn gives(mut self) -> PathBuf {
        std::mem::take(&mut self.0)
    }
}

/// Takes away what was left there when the app ended.
pub(crate) fn begins(files: &Path) {
    let _ = std::fs::remove_dir_all(coming(files));
}

/// A file that is one to add, and that the owner has not been asked about.
struct File {
    /// What it will be called.
    name: String,
    copy: Copied,
    size: u64,
    sha256: String,
    is: Is,
}

/// What it is.
enum Is {
    /// An app; it may ask for the microphone.
    App { hears: bool },
    /// A workbench, of this version.
    Bench(String),
    /// A development environment for the workbench, and what is to be asked.
    Devenv(Comes),
}

/// The file, or in a sentence why it is none to be added.
fn read(env: &mut Env<'_>, activity: &Activity, uri: &Uri) -> Result<File, String> {
    let (called, size) = env
        .frame(16, |env| said(env, activity, uri))
        // Whoever has it says nothing of it; it may be read all the same.
        .unwrap_or_default();
    let dir = coming(files()?);
    let copied = env.frame(16, |env| {
        Ok(
            copies(env, activity, uri, &dir, (called.as_deref(), size)).map_err(|e| match e {
                Unread::Not(why) => why,
                Unread::Java(e) => {
                    let words = e.describe(env);
                    node().tell(&format!("a file was not read: {words}"));
                    "The app that has this file did not give it to Bramble.".to_owned()
                }
            }),
        )
    });
    own::coming(None);
    let (copy, size, sha256) = copied.map_err(|e| e.to_string())??;
    let file = |name, copy, sha256, is| File {
        name,
        copy,
        size,
        sha256,
        is,
    };
    if let Some(new) = home::devenv::find(&copy.0)? {
        let comes = home()?.asks_devenv(&new, free::at(&dir))?;
        return Ok(file(
            comes.name.to_string(),
            copy,
            sha256,
            Is::Devenv(comes),
        ));
    }
    if let Ok(says) = home::workbench::read(&copy.0) {
        // The box keeps its code compiled beside it, which takes as much again.
        has_disk(&dir, size)?;
        let name = naming::of_an_app(Some(&says.name), None);
        return Ok(file(name, copy, sha256, Is::Bench(says.version.clone())));
    }
    if let Some(name) = own::has_file(&sha256) {
        return Err(format!("{name} is among this phone's apps already."));
    }
    // Weighed by its sections, before all of it is in memory.
    let takes = std::fs::File::open(&copy.0).and_then(|mut file| stage::takes(&mut file));
    has_memory(&dir, takes.map_err(|e| unwritten(&e))?)?;
    let bytes = std::fs::read(&copy.0).map_err(|e| unwritten(&e))?;
    let about = stage::about(&bytes).map_err(|why| why.to_string())?;
    let name = naming::of_an_app(about.name.as_deref(), called.as_deref());
    Ok(file(name, copy, sha256, Is::App { hears: about.hears }))
}

/// What the system says of a copy, in a sentence.
fn unwritten(e: &std::io::Error) -> String {
    format!("The file could not be kept on this phone: {e}.")
}

/// What whoever has the file calls it, and how many bytes it has, as far as that is said.
fn said<'l>(
    env: &mut Env<'l>,
    activity: &Activity,
    uri: &Uri,
) -> Result<(Option<String>, Option<u64>), Error<'l>> {
    let context: &Context = activity;
    let Some(resolver) = context.get_content_resolver(env)? else {
        return Ok((None, None));
    };
    // `android.provider.OpenableColumns`.
    let (name, size) = (
        JString::new(env, "_display_name")?,
        JString::new(env, "_size")?,
    );
    let columns: [&JString; 2] = [&name, &size];
    let Some(rows) = resolver.query(env, uri, Some(&columns), None, None, None)? else {
        return Ok((None, None));
    };
    let read = row(env, &rows, &name, &size);
    rows.close(env)?;
    read
}

fn row<'l>(
    env: &mut Env<'l>,
    rows: &Cursor,
    name: &JString,
    size: &JString,
) -> Result<(Option<String>, Option<u64>), Error<'l>> {
    if !rows.move_to_first(env)? {
        return Ok((None, None));
    }
    let column = |env: &mut Env<'l>, name| -> Result<Option<i32>, Error<'l>> {
        let column = rows.get_column_index(env, Some(name))?;
        Ok((column >= 0 && !rows.is_null(env, column)?).then_some(column))
    };
    let (name, size) = (column(env, name)?, column(env, size)?);
    let name = match name {
        Some(column) => rows.get_string(env, column)?,
        None => None,
    };
    let name = name.map(|name| name.to_rust(env)).transpose()?;
    let size = size.map(|column| rows.get_long(env, column)).transpose()?;
    Ok((name, size.and_then(|size| u64::try_from(size).ok())))
}

/// Why a file was not read.
enum Unread<'l> {
    /// In a sentence.
    Not(String),
    Java(Error<'l>),
}

impl<'l> From<Error<'l>> for Unread<'l> {
    fn from(e: Error<'l>) -> Self {
        Unread::Java(e)
    }
}

/// Copies the file into `dir`, a piece at a time, if its beginning is that of an app and there is room for it: the copy, its
/// length and its SHA-256. It is `said` to be called so and to be so long.
fn copies<'l>(
    env: &mut Env<'l>,
    activity: &Activity,
    uri: &Uri,
    dir: &Path,
    said: (Option<&str>, Option<u64>),
) -> Result<(Copied, u64, String), Unread<'l>> {
    /// How long that is until there is a card that says so.
    const LONG: Duration = Duration::from_secs(1);
    static NUMBER: AtomicU64 = AtomicU64::new(0);

    let not = |e: std::io::Error| Unread::Not(unwritten(&e));
    let (called, size) = said;
    std::fs::create_dir_all(dir).map_err(not)?;
    has_disk(dir, size.unwrap_or(0)).map_err(Unread::Not)?;

    let context: &Context = activity;
    let none = || Error::Null("no stream of the file".into());
    let resolver = context.get_content_resolver(env)?.ok_or_else(none)?;
    let stream = resolver.open_input_stream(env, uri)?.ok_or_else(none)?;
    let buffer: Local<'l, ByteArray> = ByteArray::new(env, &[0; 256 * 1024])?;

    let number = NUMBER.fetch_add(1, Ordering::Relaxed);
    let copy = Copied(dir.join(format!("{number}.wasm")));
    let mut to = std::fs::File::create(&copy.0).map_err(not)?;
    let (mut hash, mut long) = (Sha256::new(), 0_u64);
    // Eight bytes say whether the rest is worth it.
    let mut head = Some(Vec::with_capacity(8));
    let mut since = Some(Instant::now());
    let read = loop {
        let read = usize::try_from(stream.read(env, Some(&buffer))?).ok();
        let all = buffer.to_vec(env)?;
        let part = read.map_or(&[][..], |read| all.get(..read).unwrap_or(&all));
        if let Some(first) = &mut head {
            first.extend(part.iter().take(8 - first.len()));
            if first.len() == 8 || read.is_none() {
                if let Err(why) = stage::begins(first) {
                    break Err(Unread::Not(why.to_string()));
                }
                head = None;
            }
        }
        hash.update(part);
        long += part.len() as u64;
        if let Err(e) = to.write_all(part) {
            break Err(not(e));
        }
        if read.is_none() {
            break to.sync_all().map_err(not);
        }
        if since.is_some_and(|since| since.elapsed() > LONG) {
            since = None;
            own::coming(Some(own::Coming {
                sha256: String::new(),
                name: naming::of_an_app(None, called),
                instead: None,
            }));
        }
    };
    let _ = stream.close(env);
    read.map(|()| (copy, long, hex(&hash.finalize())))
}

/// Whether so many bytes more fit on the phone, with something left for all else; or a sentence.
fn has_disk(dir: &Path, more: u64) -> Result<(), String> {
    const LEFT: u64 = 200_000_000;
    // Not known, it is tried.
    let Some(free) = free::at(dir).disk else {
        return Ok(());
    };
    let wants = more.saturating_add(LEFT);
    if free >= wants {
        return Ok(());
    }
    let (wants, free) = (size(wants), size(free));
    Err(format!(
        "This phone has not enough room for it: {wants} are wanted, and {free} are free."
    ))
}

/// Whether the phone has so many bytes of memory to give, which make an app ready; or a sentence. Android ends an app that takes
/// what there is none of, and the box with it.
pub(crate) fn has_memory(dir: &Path, takes: u64) -> Result<(), String> {
    let free = free::at(dir).memory;
    // Not known, it is tried.
    match free {
        Some(free) if takes > free => {
            node().tell(&format!(
                "an app wants {takes} bytes of memory: {free} are free"
            ));
            Err("This phone has not enough free memory to make this app ready.".to_owned())
        }
        _ => Ok(()),
    }
}

/// Asks the owner whether it is to be added. On the main thread.
fn asks<'l>(env: &mut Env<'l>, activity: &Activity, file: File) -> Result<(), Error<'l>> {
    node().tell(&format!(
        "asked whether to add {}, {} bytes, sha256:{}",
        file.name, file.size, file.sha256
    ));
    let long = size(file.size);
    let hears = " It can hear you too, once you allow Bramble the microphone.";
    match &file.is {
        Is::Bench(version) => {
            let stays = own::bench(|bench| (bench.stays(), bench.is_there()));
            let (stays, there) = stays.unwrap_or((None, false));
            if let Some(why) = stays {
                return says(env, activity, "Not added", &format!("{why}."));
            }
            let (title, message, yes) = match there {
                true => (
                    "Replace the workbench?".to_owned(),
                    format!(
                        "{}, {version}, takes its place. What you worked on stays; what runs there ends.",
                        file.name
                    ),
                    "Replace",
                ),
                false => (
                    format!("Add {}?", file.name),
                    format!(
                        "A workbench, {version}, {long}: a computer with its own tools, which runs in this app. It reaches the Internet, and none of your files.{hears}"
                    ),
                    "Add",
                ),
            };
            let its = Global::new(env, activity)?;
            let does = Box::new(move || adds_bench(its, file));
            dialog(
                env,
                activity,
                &title,
                &message,
                ("Cancel", None),
                Some((yes, does)),
            )
        }
        Is::Devenv(comes) => {
            let (says, tight) = comes.says();
            let says = tight.map_or_else(|| says.clone(), |tight| format!("{says}\n\n{tight}"));
            let (title, yes) = (comes.asks(), comes.yes());
            let its = Global::new(env, activity)?;
            let does = Box::new(move || adds_devenv(its, file));
            dialog(
                env,
                activity,
                &title,
                &says,
                ("Cancel", None),
                Some((yes, does)),
            )
        }
        Is::App { hears: may } => {
            let hears = if *may { hears } else { "" };
            let is = format!(
                "{long}. While it is open it can draw on the screen and feel your touch.{hears} It gets none of your files, and no network."
            );
            asks_app(env, activity, file, &is)
        }
    }
}

fn asks_app<'l>(
    env: &mut Env<'l>,
    activity: &Activity,
    file: File,
    is: &str,
) -> Result<(), Error<'l>> {
    let there = own::called(&file.name);
    let file = Arc::new(file);
    let mut adds = |instead: Option<String>| -> Result<Does, Error<'l>> {
        let (its, file) = (Global::new(env, activity)?, file.clone());
        Ok(Box::new(move || adds(its, file, instead)))
    };
    let Some(there) = there else {
        let title = format!("Add {}?", file.name);
        let yes = Some(("Add", adds(None)?));
        return dialog(env, activity, &title, is, ("Cancel", None), yes);
    };
    let title = format!("Replace {}?", file.name);
    let message = format!(
        "An app of that name is there already. Replacing it keeps its card, and what it remembers. {is}"
    );
    let (yes, or) = (adds(Some(there.id))?, adds(None)?);
    let or = ("Add as another", Some(or));
    dialog(env, activity, &title, &message, or, Some(("Replace", yes)))
}

/// Has the box work at it, in the place of the one that is there if there is one: it makes it ready beside whatever runs, and
/// the card says how far it is.
fn adds_bench(activity: Global<Activity>, file: File) {
    beside("add", move |env| {
        let added = home().and_then(|home| {
            let added = own::bench(|bench| {
                if let Some(why) = bench.stays() {
                    return Err(format!("{why}."));
                }
                let its = bench.files().takes(&file.copy.0);
                bench.works_at(home, Some(its.map_err(|e| unwritten(&e))?))
            });
            added.unwrap_or_else(|| Err("This app has not begun yet.".to_owned()))
        });
        own::looks();
        let File { name, sha256, .. } = &file;
        let why = match added {
            Ok(()) => {
                node().tell(&format!("the workbench is {name}, sha256:{sha256}"));
                return tells_where(env, activity, name, ADDED);
            }
            Err(why) => why,
        };
        node().tell(&format!("{name} was not added: {why}"));
        let title = format!("{name} is not added");
        on_main(env, activity, move |env, activity| {
            says(env, activity, &title, &why)
        });
    });
}

/// Has the box take the environment, which starts anew for it and makes it ready beside the workbench; the page behind that's
/// card says how far it is, or why it was not added.
fn adds_devenv(activity: Global<Activity>, file: File) {
    beside("add", move |env| {
        let File { name, copy, .. } = file;
        if let Ok(home) = home() {
            home.adds_devenv(copy.gives(), true);
        }
        let there = "It is on the workbench's page, which this phone shows once it is in a mesh.";
        tells_where(env, activity, &name, there);
    });
}

/// Asks whether the development environment of this name is to be removed. On the main thread.
pub(crate) fn removes_devenv<'l>(
    env: &mut Env<'l>,
    activity: &Activity,
    name: Arc<str>,
) -> Result<(), Error<'l>> {
    let (title, message) = Devenv::leaves(&name);
    let removes = move || {
        if let Ok(home) = home() {
            home.removes_devenv(name);
        }
    };
    let yes = Some(("Remove", Box::new(removes) as Does));
    dialog(env, activity, &title, &message, ("Cancel", None), yes)
}

const ADDED: &str = "It is added, and stands among the apps once this phone is in a mesh.";

/// The cards are on the page of apps, which a phone in no mesh does not have: says so there.
fn tells_where(env: &mut Env<'_>, activity: Global<Activity>, name: &str, tells: &'static str) {
    if node().shown().mesh_id().is_none() {
        let name = name.to_owned();
        on_main(env, activity, move |env, activity| {
            says(env, activity, &name, tells)
        });
    }
}

/// Adds it, in the place `instead` of an earlier version if there is one, on a thread beside: it takes some seconds, in
/// which its card says so.
fn adds(activity: Global<Activity>, file: Arc<File>, instead: Option<String>) {
    beside("add", move |env| {
        let File { name, sha256, .. } = &*file;
        own::coming(Some(own::Coming {
            sha256: sha256.clone(),
            name: name.clone(),
            instead: instead.clone(),
        }));
        let (before, most) = (own::memory(), Most::watch());
        let bytes = std::fs::read(&file.copy.0).map_err(|e| unwritten(&e));
        let added = bytes.and_then(|bytes| stage::add(name, &bytes, instead.as_deref()));
        let most = most.ends();
        own::coming(None);
        let why = match added {
            Ok(added) => {
                node().tell(&format!(
                    "added {name} as {}, sha256:{}: {} bytes, compiled in {} ms to {}; memory {before} MB, at most {most}",
                    added.kept.id,
                    added.kept.sha256,
                    file.size,
                    added.took.as_millis(),
                    added.code,
                ));
                return tells_where(env, activity, name, ADDED);
            }
            Err(why) => why,
        };
        node().tell(&format!("{name} was not added: {why}"));
        let title = format!("{name} is not added");
        on_main(env, activity, move |env, activity| {
            says(env, activity, &title, &why)
        });
    });
}

/// Asks whether this one is to be removed. On the main thread.
pub(crate) fn removes<'l>(
    env: &mut Env<'l>,
    activity: &Activity,
    id: Arc<str>,
) -> Result<(), Error<'l>> {
    let Some((name, sha256)) = own::has(&id) else {
        return Ok(());
    };
    let title = format!("Remove {name}?");
    let message = "It is deleted from this app, with all that it has here. To have it again, open its file again.";
    let its = Global::new(env, activity)?;
    let removes = move || {
        beside("remove", move |env| {
            let removed = stage::remove(&id);
            own::looks();
            match removed {
                Ok(()) => node().tell(&format!("removed {name}, sha256:{sha256}")),
                Err(why) => {
                    node().tell(&format!("{name} was not removed: {why}"));
                    on_main(env, its, move |env, activity| {
                        says(env, activity, "Not removed", &why)
                    });
                }
            }
        });
    };
    dialog(
        env,
        activity,
        &title,
        message,
        ("Cancel", None),
        Some(("Remove", Box::new(removes))),
    )
}

/// Asks whether the workbench is to be removed, and what was worked on there with it. On the main thread.
pub(crate) fn removes_bench<'l>(env: &mut Env<'l>, activity: &Activity) -> Result<(), Error<'l>> {
    let Some((name, _)) = own::has(WORKBENCH) else {
        return Ok(());
    };
    let title = format!("Remove {name}?");
    let message = "What runs there ends. What you worked on stays, for the next workbench.";
    let (one, other) = (Global::new(env, activity)?, Global::new(env, activity)?);
    let called = name.clone();
    let only = move || beside("remove", move |env| ends_bench(env, one, &called, false));
    // Asked once more, by itself.
    let all = move || {
        beside("remove", move |env| {
            on_main(env, other, move |env, activity| {
                deletes_bench(env, activity, name)
            });
        });
    };
    let all: (_, Option<Does>) = ("Delete all in it too", Some(Box::new(all)));
    dialog(
        env,
        activity,
        &title,
        message,
        all,
        Some(("Remove", Box::new(only))),
    )
}

/// Asks whether what was worked on goes too, which is for good.
fn deletes_bench<'l>(
    env: &mut Env<'l>,
    activity: &Activity,
    name: String,
) -> Result<(), Error<'l>> {
    let its = Global::new(env, activity)?;
    let deletes = move || beside("remove", move |env| ends_bench(env, its, &name, true));
    dialog(
        env,
        activity,
        "Delete all that is in it?",
        "Your projects and files there, its development environments, and who is signed in, are deleted with the workbench, for good.",
        ("Cancel", None),
        Some(("Delete", Box::new(deletes))),
    )
}

/// The workbench goes, with `all` that was worked on there or without.
fn ends_bench(env: &mut Env<'_>, activity: Global<Activity>, name: &str, all: bool) {
    let removed = home().and_then(|home| {
        let removed = own::bench(|bench| match all {
            true => bench.deletes_work(home),
            false => bench.works_at(home, None),
        });
        removed.unwrap_or(Ok(()))
    });
    own::looks();
    let with = if all { ", with all that was in it" } else { "" };
    match removed {
        Ok(()) => node().tell(&format!("removed {name}{with}")),
        Err(why) => {
            node().tell(&format!("{name} was not removed{with}: {why}"));
            on_main(env, activity, move |env, activity| {
                says(env, activity, "Not removed", &why)
            });
        }
    }
}

/// Tells the owner something that is not to be missed.
pub(crate) fn says<'l>(
    env: &mut Env<'l>,
    activity: &Activity,
    title: &str,
    what: &str,
) -> Result<(), Error<'l>> {
    dialog(env, activity, title, what, ("Close", None), None)
}

/// Asks something that is to be read before what was wanted goes on, and waits for a yes. Not on the main thread. No answer in
/// a minute is a no: the window may be gone, and the question with it.
pub(crate) fn agrees(
    env: &mut Env<'_>,
    activity: Global<Activity>,
    title: &str,
    what: &str,
) -> bool {
    const WATCH: Duration = Duration::from_secs(60);
    let (yes, answer) = sync_channel(1);
    let no = yes.clone();
    let (title, what) = (title.to_owned(), what.to_owned());
    on_main(env, activity, move |env, activity| {
        let no: Does = Box::new(move || {
            let _ = no.try_send(false);
        });
        let yes: Does = Box::new(move || {
            let _ = yes.try_send(true);
        });
        asks_of(
            env,
            activity,
            &title,
            &what,
            ("Cancel", Some(no)),
            Some(("Continue", yes)),
            true,
        )
    });
    answer.recv_timeout(WATCH).unwrap_or(false)
}

/// What a dialog's button does.
type Does = Box<dyn FnOnce() + Send>;

/// Its press, which does that once, however often Android says so.
fn press<'l>(
    env: &mut Env<'l>,
    does: Does,
) -> Result<Local<'l, DialogInterfaceOnClickListener>, Error<'l>> {
    let does = Mutex::new(Some(does));
    DialogInterfaceOnClickListenerRust::from_fn(env, move |_, _dialog, _which| {
        let does = does.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(does) = does {
            does();
        }
        Ok(())
    })
}

/// A dialog with one button or two, each of which closes it, as the way back does, and may do something. On the main
/// thread.
fn dialog<'l>(
    env: &mut Env<'l>,
    activity: &Activity,
    title: &str,
    message: &str,
    no: (&str, Option<Does>),
    yes: Option<(&str, Does)>,
) -> Result<(), Error<'l>> {
    asks_of(env, activity, title, message, no, yes, false)
}

/// The same; one that somebody `waits` for is closed by its buttons alone.
fn asks_of<'l>(
    env: &mut Env<'l>,
    activity: &Activity,
    title: &str,
    message: &str,
    (no, or): (&str, Option<Does>),
    yes: Option<(&str, Does)>,
    waits: bool,
) -> Result<(), Error<'l>> {
    let context: &Context = activity;
    let builder = AlertDialogBuilder::new(env, Some(context))?;
    let title = JString::new(env, title)?;
    builder.set_title(env, Some(jrt::up(&*title)))?;
    let message = JString::new(env, message)?;
    builder.set_message(env, Some(jrt::up(&*message)))?;
    let no = JString::new(env, no)?;
    let or = or.map(|does| press(env, does)).transpose()?;
    builder.set_negative_button(env, Some(jrt::up(&*no)), or.as_deref())?;
    if waits {
        builder.set_cancelable(env, false)?;
    }
    if let Some((yes, does)) = yes {
        let yes = JString::new(env, yes)?;
        let does = press(env, does)?;
        builder.set_positive_button(env, Some(jrt::up(&*yes)), Some(&does))?;
    }
    let dialog = builder.create(env)?;
    dialog.map_or(Ok(()), |dialog| dialog.show(env))
}

/// Does `what` on the main thread, soon; what fails there is among the box's lines. An activity that has ended shows no
/// dialog.
fn on_main(
    env: &mut Env<'_>,
    activity: Global<Activity>,
    what: impl for<'l> FnOnce(&mut Env<'l>, &Activity) -> Result<(), Error<'l>> + Send + 'static,
) {
    fn tells<'l>(env: &mut Env<'l>, e: Error<'l>) {
        let words = e.describe(env);
        node().tell(&format!("nothing was shown: {words}"));
    }
    let its = Global::new(env, &*activity);
    let what = Mutex::new(Some(what));
    let run = its.and_then(|its| {
        RunnableRust::from_fn(env, move |env| {
            let what = what.lock().unwrap_or_else(PoisonError::into_inner).take();
            if let Some(what) = what
                && let Err(e) = what(env, &its)
            {
                tells(env, e);
            }
            Ok(())
        })
    });
    if let Err(e) = run.and_then(|run| activity.run_on_ui_thread(env, Some(&run))) {
        tells(env, e);
    }
}

/// Does `what` on a thread of its own that has a way into Java.
fn beside(name: &'static str, what: impl FnOnce(&mut Env<'_>) + Send + 'static) {
    let work = move || {
        if jrt::attach(name, what).is_err() {
            node().tell(&format!("no way into Java to {name}"));
        }
    };
    let spawned = std::thread::Builder::new().name(name.into()).spawn(work);
    if spawned.is_err() {
        node().tell(&format!("no thread to {name}"));
    }
}

/// The most memory the app has while something goes on, looked at fifty times a second.
struct Most(Arc<(AtomicU64, AtomicBool)>);

impl Most {
    fn watch() -> Self {
        let seen = Arc::new((AtomicU64::new(own::memory()), AtomicBool::new(false)));
        let sees = seen.clone();
        let _ = std::thread::Builder::new()
            .name("memory".into())
            .spawn(move || {
                while !sees.1.load(Ordering::Acquire) {
                    sees.0.fetch_max(own::memory(), Ordering::AcqRel);
                    std::thread::sleep(Duration::from_millis(20));
                }
            });
        Self(seen)
    }

    fn ends(self) -> u64 {
        self.0.1.store(true, Ordering::Release);
        self.0
            .0
            .fetch_max(own::memory(), Ordering::AcqRel)
            .max(own::memory())
    }
}

fn size(bytes: u64) -> String {
    match bytes {
        0..1_000_000 => format!("{} KB", bytes.div_ceil(1000)),
        1_000_000_000.. => {
            format!("{}.{} GB", bytes / 1_000_000_000, bytes / 100_000_000 % 10)
        }
        _ => format!("{}.{} MB", bytes / 1_000_000, bytes / 100_000 % 10),
    }
}
