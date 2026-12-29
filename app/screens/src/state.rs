//! What the screens show, and what they ask for.

use std::fmt;
use std::sync::Arc;

use masonry::core::ArcStr;
use masonry::peniko::{Blob, ImageAlphaType, ImageData, ImageFormat};

/// What runs these screens, for the words that name it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Here {
    /// A phone.
    #[default]
    Phone,
    /// A computer.
    Computer,
}

impl Here {
    /// The words of the two for where one is.
    pub const fn says(self, phone: &'static str, computer: &'static str) -> &'static str {
        match self {
            Here::Phone => phone,
            Here::Computer => computer,
        }
    }

    /// "phone", or "computer".
    pub const fn word(self) -> &'static str {
        self.says("phone", "computer")
    }

    /// What can be done there.
    pub(crate) const fn can(self) -> Can {
        let phone = matches!(self, Here::Phone);
        Can {
            scan: phone,
            share: phone,
            asks: phone,
            windows: !phone,
            admits: !phone,
        }
    }
}

/// What the system under these screens can do, where not every one can: all that differs between a phone's and a computer's
/// but their words. How the screens are laid out is no part of it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Can {
    /// A camera looks for a code; elsewhere a key is had from a file, and a mesh is begun.
    pub(crate) scan: bool,
    /// What is read here goes to another app.
    pub(crate) share: bool,
    /// It asks for what is to be added, for a name, and whether to remove something: else these screens do.
    pub(crate) asks: bool,
    /// An app may have a window of its own, or the whole screen.
    pub(crate) windows: bool,
    /// Another device is let into the mesh.
    pub(crate) admits: bool,
}

/// All that is shown, as whoever has the box last knew it. The default is an app just opened, of whose box
/// nothing is known yet.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// What this is.
    pub here: Here,
    /// Whether the box runs.
    pub runs: Runs,
    /// This phone's id, whole, once its box has said it.
    pub id: Option<Arc<str>>,
    /// What this phone is called, which the other boxes show.
    pub name: Option<Arc<str>>,
    /// Where the box stands towards a mesh.
    pub mesh: Standing,
    /// The boxes of the mesh, in any order and any number, this phone among them once it is a member.
    pub members: Vec<Member>,
    /// What this phone holds of the mesh, once the box has said. What another box holds, and how many copies there
    /// are of a thing, no box knows.
    pub held: Option<Held>,
    /// The apps the mesh is to run, in any order; none until the box has said.
    pub apps: Option<Vec<MeshApp>>,
    /// Whether the phone's browser can open them.
    pub browser: Browser,
    /// The app that is opened as soon as it can be, by its name in the mesh.
    pub opening: Option<Arc<str>>,
    /// What came of the last [`Wish::Open`], if it opened nothing.
    pub unopened: Option<Arc<str>>,
    /// The apps of the phone's own, in the order of their cards. At most one is on the screen.
    pub own: Vec<Own>,
    /// What one is called that is to be added, where another of that name was before: the owner is asked which it is to
    /// be ([`Wish::Adds`]). So they are about a development environment, always. Nothing comes between two of them but a state with none.
    pub comes: Option<Comes>,
    /// The development environments of the workbench, by their names; none where the box here has no workbench, and none
    /// can be put there.
    pub devenvs: Option<Vec<Devenv>>,
    /// The memory that this program takes with its box and the workbench that the box runs, in MB, if it has one and that is
    /// known. What of it is the workbench's, nobody can tell.
    pub memory: Option<u64>,
    /// Whether anything was worked on at a workbench here: it is this computer's, whatever mesh and workbench come.
    pub worked: bool,
    /// Whether that is so and there is no workbench any more: it has a card of its own, and can be deleted there.
    pub left: bool,
    /// How it goes with leaving the mesh.
    pub leaves: Leaves,
    /// How it goes with letting another device into the mesh.
    pub invites: Invites,
    /// Whether the box is to keep running while the app is out of sight.
    pub keeps: bool,
    /// What there is to say of that where the owner chooses it for a window that they close; none where they do not.
    pub stays: Option<&'static str>,
    /// Whether it starts with the computer; none where that is not to be had.
    pub starts: Option<bool>,
    /// Whether the owner's key is kept here.
    pub key: Key,
    /// Where boxes meet that do not reach each other, if this one was told of any.
    pub relay: Option<Relay>,
    /// What the box said, the oldest first.
    pub lines: Vec<Line>,
}

/// Whether the box runs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Runs {
    /// It is being made.
    #[default]
    Starting,
    /// It does.
    Running,
    /// It does not, and why; nothing where it was to stop.
    Stopped(Option<Arc<str>>),
}

/// Where the box stands towards a mesh.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Standing {
    /// The box has not said yet.
    #[default]
    Unknown,
    /// In none.
    Out,
    /// It was given what lets it in, and is on its way; with what there is to say of that.
    Entering(Option<Arc<str>>),
    /// The camera looks for a code that would let it into one.
    Scanning(Scan),
    /// It is let into one by a code that another screen shows, and so far on that way.
    Joining(Step),
    /// In none, and what it was given last does not let it in, for this reason.
    Refused(Arc<str>),
    /// In none, and the owner has not let the app use the camera to look for a code.
    NoCamera,
    /// In this one, by its id.
    In(Arc<str>),
}

/// What the camera sees while it looks for a code.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scan {
    /// Its newest picture, once there is one.
    pub seen: Option<Seen>,
    /// It has just read a code that is another's: no way into a mesh.
    pub other: bool,
}

/// A picture of the camera's, upright. One is only the same as its clones.
#[derive(Clone, PartialEq)]
pub struct Seen(pub(crate) ImageData);

impl Seen {
    /// The picture of rows of `width` pixels from the top, 0 black and 255 white; none where `grey` is no
    /// such rows.
    pub fn new(width: u32, grey: &[u8]) -> Option<Seen> {
        let height = u32::try_from(grey.len()).ok()?.checked_div(width)?;
        if height == 0 || !grey.len().is_multiple_of(width as usize) {
            return None;
        }
        let rgba: Vec<u8> = grey.iter().flat_map(|&g| [g, g, g, 255]).collect();
        Some(Seen(ImageData {
            data: Blob::new(Arc::new(rgba)),
            format: ImageFormat::Rgba8,
            alpha_type: ImageAlphaType::Alpha,
            width,
            height,
        }))
    }
}

impl Eq for Seen {}

impl fmt::Debug for Seen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Seen({} by {})", self.0.width, self.0.height)
    }
}

/// How far the way by a code is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// The code is one. The system asks whether the app may reach the devices on this Wi-Fi.
    Asks,
    /// The box is made ready to call.
    Ready,
    /// It calls who shows the code.
    Calls,
    /// Both screens show these characters, if nobody is between them.
    Check(Arc<str>),
    /// The other side has said yes, and the box goes in.
    Enters,
}

impl Step {
    /// It, where nothing is asked by a system that asks nothing.
    pub(crate) fn seen(&self, here: Here) -> &Step {
        match self {
            Step::Asks if !here.can().asks => &Step::Ready,
            step => step,
        }
    }
}

/// How it goes with leaving the mesh, once the owner has said so twice ([`Wish::LeaveMesh`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Leaves {
    /// It is not left.
    #[default]
    No,
    /// It is being left.
    Now,
    /// It was to be left and is not, and why.
    Failed(Arc<str>),
}

/// How it goes with letting another device in ([`Wish::Invite`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Invites {
    /// None is.
    #[default]
    No,
    /// A code is being made.
    Making,
    /// This code lets one in.
    Code(Arc<str>),
    /// One has come by it, and is let in if its screen shows these characters.
    Asks(Arc<str>),
    /// It came to nothing, and why.
    Failed(Arc<str>),
    /// The owner's key is not here, and is to be picked for it ([`Wish::OpenKey`]).
    NoKey,
}

/// Where the owner's key is, which lets devices in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Key {
    /// Not said, or not here: nothing is shown of it.
    #[default]
    Unknown,
    /// It was made here, and is kept here.
    Kept,
    /// A copy of it was kept in a file of the owner's, or was not, for this reason.
    Copied(Result<Arc<str>, Arc<str>>),
}

impl Key {
    /// Whether it is here, to sign with.
    pub fn is_here(&self) -> bool {
        *self != Key::Unknown
    }
}

/// Whether the phone's browser can open the mesh's apps.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Browser {
    /// Not yet.
    #[default]
    Opening,
    /// It can.
    Open,
    /// It cannot, and why.
    Shut(Arc<str>),
}

/// An app the mesh is to run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeshApp {
    /// Its name in the mesh, no two alike.
    pub name: Arc<str>,
    /// Where a browser on this phone finds it, as it is to be read (`noticeboard.localhost`): what it is called to
    /// people comes from there. None for one that shows no page.
    pub opens: Option<Arc<str>>,
    /// On how many boxes it is to run.
    pub wanted: usize,
    /// Where it runs, or is to.
    pub replicas: Vec<Replica>,
    /// Why this phone does not run it though it is to. Of another box nobody knows that.
    pub why: Option<Arc<str>>,
    /// Whether it draws on this phone itself.
    pub draws: Draws,
}

impl MeshApp {
    /// What people call it.
    pub fn called(&self) -> String {
        crate::apps::titled(self)
    }
}

/// Whether an app of the mesh is opened on the device itself (decision 0125).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Draws {
    /// It is pages, and opens in the browser.
    #[default]
    No,
    /// It draws, and is fetched when it is opened.
    There,
    /// It draws, and a version of it is here: it can be opened though none of the mesh's boxes answers.
    Here,
}

/// One that is to be added, where there is one that it may take the place of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comes {
    /// What it is called.
    pub name: Arc<str>,
    /// What it would take the place of.
    pub instead: Instead,
}

/// What there is already where an app is to be added.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Instead {
    /// An app of this computer's own that is called the same: it may come beside that one, too.
    #[default]
    Own,
    /// An app of the mesh, where no two have one name.
    OfMesh,
    /// The workbench, of which there is one.
    Workbench,
    /// It is no app, but a development environment for the workbench.
    Devenv(Arrives),
}

/// How it would be if a development environment came to the workbench now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Arrives {
    /// It takes the place of another version of it.
    pub again: bool,
    /// The workbench starts anew for it.
    pub anew: bool,
    /// Something goes on there now that would end.
    pub works: bool,
    /// Why there may be no room for it on this device.
    pub tight: Option<Arc<str>>,
}

/// What becomes of the workbench when that is given an environment or loses one.
const ANEW: &str = "and comes back by itself: your files are there, and a conversation goes on where it was. Any other program that runs there ends.";

impl Comes {
    /// The question its owner is asked.
    pub fn asks(&self) -> String {
        match &self.instead {
            Instead::Workbench => "Replace the workbench?".to_owned(),
            Instead::OfMesh => format!("Replace {}?", crate::apps::called(&self.name)),
            Instead::Own => format!("Replace {}?", self.name),
            Instead::Devenv(arrives) => {
                let name = crate::apps::called(&self.name);
                match arrives.again {
                    true => format!("Replace {name}?"),
                    false => format!("Add {name} to the workbench?"),
                }
            }
        }
    }

    /// What it means, and why it may not fit.
    pub fn says(&self) -> (String, Option<Arc<str>>) {
        let name = &self.name;
        let says = match &self.instead {
            Instead::Workbench => {
                format!("{name} takes its place. What you worked on stays; what runs there ends.")
            }
            Instead::OfMesh => "Your mesh has an app of that name. The new one takes its place on every box, and finds what it has kept.".to_owned(),
            Instead::Own => "An app of that name is there already. Replacing it keeps its card, and what it remembers.".to_owned(),
            Instead::Devenv(Arrives { anew: false, .. }) => {
                "It is there when the workbench starts.".to_owned()
            }
            Instead::Devenv(arrives) => {
                let now = if arrives.works { "Something is running there now. " } else { "" };
                format!("{now}The workbench starts anew with it {ANEW}")
            }
        };
        let tight = match &self.instead {
            Instead::Devenv(arrives) => arrives.tight.clone(),
            _ => None,
        };
        (says, tight)
    }

    /// The word for yes.
    pub fn yes(&self) -> &'static str {
        match &self.instead {
            Instead::Devenv(Arrives { again: false, .. }) => "Add",
            _ => "Replace",
        }
    }
}

/// A development environment: what an app is made with at the workbench.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Devenv {
    /// Its name, no two alike.
    pub name: Arc<str>,
    /// As it says itself.
    pub version: Arc<str>,
    /// How far it is.
    pub made: Made,
}

/// How far a development environment is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Made {
    /// It is being made ready: so many parts are, of all; none of none before that is known.
    Comes(usize, usize),
    /// It is made ready once the box runs.
    Waits,
    /// It can be used.
    Here,
    /// It cannot be, and why.
    Failed(Arc<str>),
}

impl Devenv {
    /// How far it is, in words.
    pub(crate) fn says(&self) -> String {
        match &self.made {
            Made::Comes(_, 0) => "Being made ready".to_owned(),
            Made::Comes(done, all) => format!("Being made ready, {done} of {all}"),
            Made::Waits => format!("Version {}, ready once the box runs", self.version),
            Made::Here => format!("Version {}", self.version),
            Made::Failed(why) => why.to_string(),
        }
    }

    /// The question before it is removed, and what that means.
    pub fn leaves(name: &str) -> (String, String) {
        let name = crate::apps::called(name);
        let says = format!("The workbench starts anew without it {ANEW}");
        (format!("Remove {name}?"), says)
    }
}

impl State {
    /// What there is to say of keeping it running, if its owner chooses that.
    pub(crate) fn stays(&self) -> Option<&'static str> {
        match (self.here, self.keeps) {
            (Here::Computer, _) => self.stays,
            (Here::Phone, true) => Some("Stay up in the background"),
            (Here::Phone, false) => Some("Off: Bramble stops when you leave the app"),
        }
    }

    /// What there is to say of the owner's key, if it is here, and whether that is as it should be.
    pub(crate) fn key_says(&self) -> Option<(ArcStr, bool)> {
        Some(match &self.key {
            Key::Unknown => return None,
            Key::Kept => ("Lets devices in. Save a copy somewhere safe".into(), true),
            Key::Copied(Ok(file)) => (format!("Copied to {file}").into(), true),
            Key::Copied(Err(why)) => (crate::parts::plain(why), false),
        })
    }

    /// Where there is no app in the mesh: how one is added, or for whoever may not, where.
    pub(crate) fn none_says(&self) -> &'static str {
        match self.key.is_here() {
            true => "Add one from its file, or drop the file here",
            false => "Add them where your mesh was started",
        }
    }

    /// The line of [`State::memory`], for the workbench's page.
    pub(crate) fn takes(&self) -> Option<String> {
        let memory = self.memory?;
        Some(format!(
            "Memory: {memory} MB, Bramble and all that runs in it"
        ))
    }

    /// The first of the workbench's environments that is being made ready, in words.
    pub(crate) fn devenv_comes(&self) -> Option<String> {
        let mut all = self.devenvs.iter().flatten();
        let comes = all.find(|devenv| matches!(devenv.made, Made::Comes(..)))?;
        let says = comes.says().to_lowercase();
        Some(format!("{}: {says}", crate::apps::called(&comes.name)))
    }
}

/// The id of the card of the workbench (decision 0096): an app like the others here, but that its box runs it.
pub const WORKBENCH: &str = "workbench";

/// An app of the phone's own: the mesh knows nothing of it. It draws on the screen itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Own {
    /// By what it is known to whoever opens it.
    pub id: Arc<str>,
    /// What it is called.
    pub name: Arc<str>,
    /// What there is to say of it below its name, if anything.
    pub about: Arc<str>,
    /// How it came here.
    pub from: From,
    /// The SHA-256 of which its mark is made, for one that did not come with this app.
    pub mark: Arc<str>,
    /// Whether it is on the screen, and its own line for whoever looks at it, empty before it has one.
    pub shows: Option<Arc<str>>,
    /// Why it is not, where that was not the owner's doing.
    pub unopened: Option<Arc<str>>,
    /// While its code is made ready here, or that of another that is to take its place: how many parts of it are, of all; none
    /// of none before that is known.
    pub parts: Option<(usize, usize)>,
    /// The microphone is open for it: the bar beside it says so.
    pub hears: bool,
    /// Where what is said to it goes, in its own words, if it has said so: read on its page, and by its person before the
    /// microphone is opened for it the first time.
    pub goes: Arc<str>,
    /// Where it draws, while it is on the screen.
    pub place: Place,
}

impl Own {
    /// How round its place within the window is, in lengths for the eye. A terminal has letters to its very corners.
    pub fn round(&self) -> f64 {
        if *self.id == *WORKBENCH { 8.0 } else { 24.0 }
    }

    /// What is said while something is made ready.
    pub(crate) fn coming(&self) -> Option<String> {
        let far = self.parts.filter(|(_, all)| *all > 0);
        match (self.from, far) {
            (From::Coming, None) => Some("Being made ready".to_owned()),
            (From::Coming, Some((done, all))) => Some(format!("Being made ready, {done} of {all}")),
            (_, Some((done, all))) => Some(format!("The next one, {done} of {all} ready")),
            (_, None) => self.parts.map(|_| "The next one comes".to_owned()),
        }
    }

    /// Whether it can be taken away: it was added, and what is made of it can be given up.
    pub(crate) fn goes(&self) -> bool {
        self.from == From::File || (self.from == From::Coming && self.parts.is_some())
    }
}

/// Where an app that is on the screen draws.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    /// Within the window, beside its bar.
    #[default]
    Inside,
    /// In a window of its own.
    Apart,
    /// On the whole screen.
    Whole,
}

/// How an app of the phone's own came to be there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum From {
    /// It came with this app.
    #[default]
    Build,
    /// It was added from a file, and can be removed.
    File,
    /// Its file lies beside this app, or was named at its start: it is neither added nor removed here.
    Beside,
    /// Its file lies beside this app, and it runs on the mesh's boxes: it can be put there.
    Offered,
    /// It is being added, and cannot be opened yet.
    Coming,
    /// It is an app of the mesh that draws ([`Draws`]), there as long as it is on the screen: its card is the mesh's.
    Mesh,
}

/// An app on one box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replica {
    /// That box's id, whole.
    pub on: Arc<str>,
    /// Whether it answers there.
    pub ready: bool,
}

/// A box of the mesh.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    /// Its id, whole.
    pub id: Arc<str>,
    /// What it calls itself. Nobody checked that, and two may be called the same: its id is shown with it.
    pub name: Option<Arc<str>>,
    /// How it does, as far as this phone knows.
    pub health: Health,
    /// Since when it does so, as short as can be ("14:02"); none for what was so before this phone knew.
    pub since: Option<Arc<str>>,
    /// How this phone reaches it, if that is known.
    pub way: Option<Way>,
    /// Whether it is this phone.
    pub this: bool,
}

/// How this phone reaches a box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// It has a link to it, and nothing says that another box carries it.
    Direct,
    /// It has a link to it which another box carries (the node's `path` line, `via=relay`).
    Through,
    /// It has none: what it knows of that box it has from others.
    Not,
}

/// How a box does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Health {
    /// It answers.
    Up,
    /// It has not answered for a moment.
    Suspect,
    /// It does not answer.
    Down,
    /// It does not answer, and that is no fault: it has said that it comes and goes, as a phone does.
    Away,
}

/// What this phone holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Held {
    /// So many objects.
    pub objects: u64,
    /// Of so many bytes together.
    pub bytes: u64,
    /// So many that were written here and that no other box has confirmed yet.
    pub only_here: u64,
}

/// Where boxes meet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Relay {
    /// The host's name.
    pub host: Arc<str>,
    /// How it stands there, in words: waiting for others, linked to so many, or why not.
    pub says: Arc<str>,
    /// Whether that is as it should be.
    pub well: bool,
}

/// A line of what the box says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// It.
    pub text: Arc<str>,
    /// It is the app's own word to the owner, and stands out among the box's.
    pub told: bool,
}

/// What becomes of an app that is to be added, where another of its name was before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Adds {
    /// It is a later version, and has the other's place.
    Instead,
    /// It is another.
    Another,
    /// It is not added.
    Not,
}

/// What the owner asked for, to be done where the box is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wish {
    /// The app of this name opened: on the phone itself if it draws there, or else in its browser. The box is started for
    /// one that is not here.
    Open(Arc<str>),
    /// The same in the browser, though it draws.
    Browse(Arc<str>),
    /// The app of the phone's own with this id on the screen.
    OpenOwn(Arc<str>),
    /// An app added, to the phone's own or to the mesh, from a file that the owner is to pick.
    AddOwn,
    /// The one with this id, which lies beside this app, put into the mesh.
    AddOffered(Arc<str>),
    /// The app of this name taken out of the mesh: the owner has been asked.
    RemoveApp(Arc<str>),
    /// What becomes of the one that comes ([`State::comes`]).
    Adds(Adds),
    /// The workbench's development environment of this name removed: a computer's owner has been asked, a phone's is to be
    /// ([`Devenv::leaves`]).
    RemoveDevenv(Arc<str>),
    /// The one with this id removed: a computer's owner has been asked, a phone's is to be.
    RemoveOwn(Arc<str>),
    /// The workbench removed, and all that was worked on there with it, for good: the owner has been asked.
    RemoveWork,
    /// The one there off the screen, whatever it does.
    LeaveOwn,
    /// The one there a step back, or off the screen if it has none.
    BackInOwn,
    /// The microphone that is open for the one there closed.
    DeafOwn,
    /// The one there drawn somewhere else.
    PlaceOwn(Place),
    /// The box started.
    Start,
    /// The id of a box copied, this phone's or another's.
    CopyId(Arc<str>),
    /// The owner asked for another name for this phone.
    Rename,
    /// It is to be called so.
    Name(Arc<str>),
    /// This phone's id shared.
    ShareId,
    /// What the clipboard holds taken as what lets the box into a mesh: the owner's lines, or a code.
    Enter,
    /// The owner's key taken from a file that they are to pick: to go into its mesh, or to let a device in.
    OpenKey,
    /// The key that is kept here copied to a file that they are to name.
    SaveKey,
    /// A mesh begun with this box.
    NewMesh,
    /// A code made that lets another device in.
    Invite,
    /// That ended: no code lets anybody in.
    EndInvite,
    /// The device that has come by the code let in, or not.
    Admit(bool),
    /// The code put on the clipboard.
    CopyCode,
    /// The camera to look for a code.
    Scan,
    /// The system's settings of this app, where the camera is allowed.
    Allow,
    /// The way by a code left, from the camera on.
    Leave,
    /// The box to keep running, or not, while the app is out of sight.
    KeepRunning(bool),
    /// To start with the computer, or not.
    StartWith(bool),
    /// What the box said shared.
    ShareLines,
    /// The mesh left, and what this phone holds of it deleted.
    LeaveMesh,
}
