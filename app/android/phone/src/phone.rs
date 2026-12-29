//! The app on the phone: its one box, and what the screens' wishes are there.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime};

use framework::android::app::Activity;
use framework::android::content::Intent;
use framework::android::net::Uri;
use home::join::Device as Near;
use home::node::Turn;
use home::{Home, Node, Opens, away, keys};
use jrt::{Env, Error, Global, JString};
use oxidroid_activity as activity;
use oxidroid_activity::Priority;
use oxidroid_xilem::{App, Device, Input, Led, Look, Phone, Size, WayBack};
use screens::{Here, Scan, Screens, Standing, State, WORKBENCH, Wish};
use xilem_masonry::WidgetView;
use xilem_masonry::core::map_state;

use crate::keep::For;
use crate::permission::front;
use crate::scan::scan;
use crate::{added, clipboard, keep, nearby, network, own, place, rename};

/// Where a mesh meets that is gone into by its owner's key, if the build named it.
const RELAY: Option<&str> = option_env!("BRAMBLE_RELAY");
/// How long the app is out of sight until the box rests. Android freezes an app some ten seconds after it left.
const LEFT: Duration = Duration::from_secs(5);

/// The one box of the process.
static NODE: OnceLock<Arc<Node>> = OnceLock::new();
/// The app's own directory, once Android said it.
static FILES: OnceLock<PathBuf> = OnceLock::new();
/// The box with all that is the app's own of it, once that is known.
static HOME: OnceLock<Arc<Home>> = OnceLock::new();

fn log(line: &str) {
    activity::log(Priority::Info, &format!("box: {line}"));
}

pub(crate) fn node() -> &'static Arc<Node> {
    NODE.get_or_init(|| {
        let changed = Box::new(oxidroid_xilem::changed);
        Arc::new(Node::new(Here::Phone, changed, Box::new(log)))
    })
}

/// It, or in a sentence that it is not known yet where it lies.
pub(crate) fn home() -> Result<&'static Arc<Home>, String> {
    HOME.get()
        .ok_or_else(|| "The app's directory is not known yet.".to_owned())
}

/// The app's own directory; as [`home`].
pub(crate) fn files() -> Result<&'static Path, String> {
    let files = FILES.get().map(PathBuf::as_path);
    files.ok_or_else(|| "The app's directory is not known yet.".to_owned())
}

/// How many seconds the phone's clock is ahead of UTC, now.
fn east() -> i64 {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    let now = now.ok().and_then(|now| i64::try_from(now.as_secs()).ok());
    now.map_or(0, activity::seconds_east)
}

/// What the phone calls itself: its model.
pub(crate) fn model() -> String {
    let model = activity::property(c"ro.product.model").unwrap_or_default();
    // What of it may be in a name, if anything may.
    if model.chars().any(|c| c.is_ascii_graphic()) {
        model
    } else {
        "A phone".to_owned()
    }
}

/// Has the box run, soon: it returns at once.
pub(crate) fn wakes() {
    let Ok(home) = home() else { return };
    let spawned = std::thread::Builder::new()
        .name("wakes".into())
        .spawn(|| home.wakes());
    if let Err(e) = spawned {
        node().tell(&format!("the box not started: no thread for it: {e}"));
    }
}

/// An activity made: the directory said, the box started.
pub(crate) fn created(env: &mut Env<'_>, activity: &Activity, files: Option<PathBuf>) {
    if let Some(files) = files
        && FILES.set(files.clone()).is_ok()
    {
        let relay = RELAY.filter(|relay| !relay.is_empty()).map(str::to_owned);
        let its = place::place(&files);
        let home = Home::new(Arc::clone(node()), its, files.clone(), model(), relay);
        let _ = HOME.set(home);
        added::begins(&files);
        own::begins(&files);
        keep::begins(files);
    }
    nearby::look(env, activity);
    let runs = node().running();
    if let Ok(home) = home() {
        home.start();
    }
    let started = if runs { "already running" } else { "started" };
    activity::log(
        Priority::Info,
        &format!("activity made: the box {started}, {}", keep::word()),
    );
}

/// The app: the screens, and what they show and wish done with the phone's box.
pub(crate) struct Bramble(Screens);

/// What is shown now.
fn stands() -> Arc<State> {
    let (keeps, kept_off, east) = (keep::on(), nearby::kept_off(), east());
    let mut state = match home() {
        Ok(home) => {
            own::forgets(home.is_out());
            home.state(keeps, kept_off, east)
        }
        Err(_) => node().state(keeps, kept_off, east),
    };
    state.own = own::stands();
    Arc::new(state)
}

impl App for Bramble {
    type Look = <Screens as App>::Look;

    fn begin(kept: &[u8], device: &Device) -> Self {
        own::device(device);
        let mut screens = Screens::begin(kept, device);
        screens.take(stands());
        Self(screens)
    }

    fn view(&mut self) -> impl WidgetView<Self> + use<> {
        map_state(self.0.view(), |app: &mut Self| &mut app.0)
    }

    fn device(&mut self, device: &Device) {
        self.0.device(device);
        own::device(device);
    }

    fn theme(&self, device: &Device) -> <Self::Look as Look>::Theme {
        self.0.theme(device)
    }

    fn window(&mut self, window: Option<Size>) {
        self.0.window(window);
        own::window(window);
    }

    fn touched(&mut self, touch: &Input) -> bool {
        // Only while one of the phone's own draws.
        self.0.spot().is_some() && own::touched(touch)
    }

    fn place(&self) -> &'static str {
        self.0.place()
    }

    fn kept(&self) -> Vec<u8> {
        self.0.kept()
    }

    fn way_back(&self) -> WayBack {
        self.0.way_back()
    }

    fn back(&mut self) {
        self.0.back();
    }

    fn led(&mut self, finger: Option<Led>) {
        self.0.led(finger);
    }

    fn news(&mut self) {
        self.0.take(stands());
    }

    fn front(here: bool) {
        front::is(here);
        if here {
            wakes();
        } else {
            keep::left();
            away::begins(node(), LEFT, front::here, keep::holds);
        }
    }

    fn act(&mut self, phone: &Phone) {
        for wish in self.0.wishes() {
            does(wish, phone);
        }
        own::act(phone, self.0.spot());
    }
}

fn does(wish: Wish, phone: &Phone) {
    match wish {
        Wish::CopyId(id) => phone.on_main("copy", move |env, activity| {
            clipboard::copy(env, activity, &id)
        }),
        Wish::ShareId => {
            if let Some(id) = node().shown().node {
                phone.share("This phone's id", id.to_string());
            }
        }
        Wish::Enter => {
            let turn = node().begins(Standing::Entering(None));
            phone.on_main("enter", move |env, activity| {
                if let Err(e) = pasted(env, activity, turn) {
                    refused(turn, e.describe(env));
                }
                Ok(())
            });
        }
        Wish::Scan => {
            let turn = node().begins(Standing::Scanning(Scan::default()));
            phone.on_main("scan", move |env, activity| {
                let activity = Global::new(env, activity)?;
                works("scan", turn, activity, move |env, activity| {
                    if let Some(code) = scan(env, activity, turn) {
                        entered(env, activity, turn, code);
                    }
                });
                Ok(())
            });
        }
        Wish::Allow => phone.on_main("Android's settings", allow),
        Wish::Leave => node().leaves(),
        Wish::KeepRunning(on) => phone.on_main("keep running", move |env, activity| {
            keep::wished(env, activity, on);
            Ok(())
        }),
        Wish::ShareLines => {
            let shown = node().shown();
            let lines = shown.lines.iter().map(|line| line.text.to_string());
            phone.share(
                "What the box says",
                lines.collect::<Vec<String>>().join("\n"),
            );
        }
        Wish::OpenOwn(id) => own::enter(&id),
        Wish::AddOwn => phone.on_main("a file", added::picks),
        Wish::RemoveOwn(id) => phone.on_main("remove", move |env, activity| match &*id {
            WORKBENCH => added::removes_bench(env, activity),
            _ => added::removes(env, activity, id.clone()),
        }),
        Wish::RemoveDevenv(name) => phone.on_main("remove", move |env, activity| {
            added::removes_devenv(env, activity, name.clone())
        }),
        Wish::LeaveOwn => own::leave(),
        Wish::BackInOwn => own::back(),
        Wish::DeafOwn => own::deaf(),
        Wish::Start => wakes(),
        Wish::Rename => phone.on_main("rename", |env, activity| {
            let name = node().state(false, false, 0).name;
            rename::asks(env, activity, name.as_deref().unwrap_or_default(), None)
        }),
        Wish::Open(name) => phone.on_main("open", move |env, activity| {
            opens(name.clone(), Global::new(env, activity)?);
            Ok(())
        }),
        Wish::Browse(name) => phone.on_main("browse", move |env, activity| {
            pages(name.clone(), Global::new(env, activity)?);
            Ok(())
        }),
        Wish::LeaveMesh => {
            if let Ok(home) = home() {
                home.leaves_mesh();
            }
        }
        // What a phone's screens have no button for: a computer's, or Android's own way is another.
        Wish::AddOffered(_)
        | Wish::Adds(_)
        | Wish::Admit(_)
        | Wish::CopyCode
        | Wish::EndInvite
        | Wish::Invite
        | Wish::Name(_)
        | Wish::NewMesh
        | Wish::OpenKey
        | Wish::PlaceOwn(_)
        | Wish::RemoveApp(_)
        | Wish::RemoveWork
        | Wish::SaveKey
        | Wish::StartWith(_) => {}
    }
}

/// Opens the app of the mesh of this name, as soon as it answers: what draws on the phone itself, by its view (Bramble's
/// decision 0125), and any other by its page.
pub(crate) fn opens(name: Arc<str>, activity: Global<Activity>) {
    let Ok(home) = home() else { return };
    let weighs = |file: &[u8]| stage::about(file).map(drop).map_err(|why| why.to_string());
    home.opens(name, weighs, move |opens| match opens {
        Opens::Page(url) => browses(&activity, &url),
        Opens::View(view) => own::came(&view),
    });
}

/// Opens its page in the browser, whether it draws or not.
pub(crate) fn pages(name: Arc<str>, activity: Global<Activity>) {
    if let Ok(home) = home() {
        home.browses(name, move |url| browses(&activity, &url));
    }
}

/// Opens `url` from another thread than the main one, if the app is in sight: one who has gone elsewhere since is not
/// called away from there, and Android would not let the app.
pub(crate) fn browses(activity: &Global<Activity>, url: &str) {
    if front::here() {
        let _ = jrt::attach("open", |env| opened(env, activity, url));
    }
}

/// Opens `url`, an address of this phone's own, in its browser. The box answers there while the browser is in
/// front of the app: Android would freeze it within seconds, so it is held ([`keep::for_a_page`]).
pub(crate) fn opened(env: &mut Env<'_>, activity: &Activity, url: &str) {
    if let Err(e) = browse(env, activity, url) {
        let why = e.describe(env);
        node().tell(&format!("{url} did not open: {why}"));
        return node().unopened(Some(match why.contains("ActivityNotFound") {
            true => "This phone has no browser to open it in".to_owned(),
            false => "Android did not open the browser".to_owned(),
        }));
    }
    node().tell(&format!("{url} opened in the browser"));
    node().unopened(None);
    keep::holds_for(For::Page, env, activity);
}

/// Opens a link that was touched at the workbench, in the phone's browser: a page of the box's as those are opened, any
/// other of the Internet's as it is.
pub(crate) fn follows(env: &mut Env<'_>, activity: &Activity, url: &str) {
    let its = url.strip_prefix("http://").unwrap_or_default();
    let host = its.split(['/', ':', '?', '#']).next().unwrap_or_default();
    if host == "localhost" || host.ends_with(".localhost") {
        return opened(env, activity, url);
    }
    let of_the_web = ["https://", "http://"].iter().any(|is| url.starts_with(is));
    let why = match of_the_web {
        true => browse(env, activity, url)
            .map_err(|e| e.describe(env))
            .err(),
        false => Some("it is no page's address".to_owned()),
    };
    if let Some(why) = why {
        node().tell(&format!("a link did not open: {why}"));
    }
}

fn browse<'l>(env: &mut Env<'l>, activity: &Activity, url: &str) -> Result<(), Error<'l>> {
    // A page of the workbench's opens with a ticket alone (Bramble's decision 0127), which is in no line.
    let url = home().map_or_else(|_| url.to_owned(), |home| home.for_a_browser(url));
    let url = JString::new(env, &url)?;
    let page = Uri::parse(env, Some(&url))?;
    let view = JString::new(env, Intent::ACTION_VIEW)?;
    let intent = Intent::new_string_uri(env, Some(&view), page.as_deref())?;
    activity.start_activity(env, Some(&intent))
}

/// Android's page of this app's settings, where its permissions are.
fn allow<'l>(env: &mut Env<'l>, activity: &Activity) -> Result<(), Error<'l>> {
    let package = activity.get_package_name(env)?;
    let package = package.ok_or_else(|| Error::Null("getPackageName: no name".into()))?;
    let package = format!("package:{}", package.to_rust(env)?);
    let package = JString::new(env, &package)?;
    let app = Uri::parse(env, Some(&package))?;
    let action = JString::new(env, "android.settings.APPLICATION_DETAILS_SETTINGS")?;
    let intent = Intent::new_string_uri(env, Some(&action), app.as_deref())?;
    activity.start_activity(env, Some(&intent))
}

fn refused(turn: Turn, why: String) {
    node().goes(turn, Some(Standing::Refused(why.into())));
}

/// What the clipboard holds, read now and cleared at once: a code, the owner's block or their key, all of which hold
/// a secret.
fn pasted<'l>(env: &mut Env<'l>, activity: &Activity, turn: Turn) -> Result<(), Error<'l>> {
    let text = clipboard::read(env, activity)?;
    if text.is_some() {
        clipboard::clear(env, activity)?;
    }
    let activity = Global::new(env, activity)?;
    // What holds no text is no code either.
    enter(turn, text.unwrap_or_default(), activity);
    Ok(())
}

/// Takes the box into a mesh by `text`, on a thread of its own.
pub(crate) fn enter(turn: Turn, text: String, activity: Global<Activity>) {
    works("enter", turn, activity, move |env, activity| {
        entered(env, activity, turn, text)
    });
}

/// Does `work` for `turn` on a thread of its own, `name`d so.
fn works(
    name: &'static str,
    turn: Turn,
    activity: Global<Activity>,
    work: impl FnOnce(&mut Env<'_>, &Activity) + Send + 'static,
) {
    let work = move || {
        if let Err(e) = jrt::attach(name, |env| work(env, &activity)) {
            refused(turn, format!("No way into Java: {e:?}"));
        }
    };
    let spawned = std::thread::Builder::new().name(name.into()).spawn(work);
    if spawned.is_err() {
        refused(turn, format!("No thread to {name} on"));
    }
}

fn entered(env: &mut Env<'_>, activity: &Activity, turn: Turn, text: String) {
    match home() {
        Ok(home) => home.entered(turn, &text, &mut This { env, activity }),
        Err(why) => refused(turn, why),
    }
    keys::wipe(text);
}

/// This phone, for the way into a mesh.
struct This<'a, 'l> {
    env: &'a mut Env<'l>,
    activity: &'a Activity,
}

impl Near for This<'_, '_> {
    fn may_reach(&mut self, first: &dyn Fn()) -> bool {
        node().tell(&nearby::ask(self.env, self.activity, first));
        !nearby::kept_off()
    }

    fn unlinked(&mut self, why: String, near: bool) -> String {
        let network = network::now(self.env, self.activity);
        let on = network.map_or_else(|| "no network".to_owned(), |on| on.to_string());
        node().tell(&format!("no link came: this phone is on {on}"));
        network::no_link(why, network, near)
    }
}
