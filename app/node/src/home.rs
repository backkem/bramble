//! What the screens wish, done to the box: each on a thread of its own, and what comes of it in what [`Node`] shows.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use bramble_owner::OwnerSecret;
use screens::{Draws, Invites, Key, Standing, State};

use crate::join::{Device, Free, is_code, join, sentence};
use crate::node::{
    Node, OwnerLines, Phase, Place, Turn, begins_anew, owner_lines, take, wiped, wipes,
};
use crate::views::{Came, Opens, View, Views};
use crate::workbench::{self, Next, Parts, Says, Workbench};
use crate::{adding, invite, keys, naming};

/// How long a box is given to stop when the program ends.
const LAST: Duration = Duration::from_secs(5);

/// The box and all that is the app's own of it.
pub struct Home {
    node: Arc<Node>,
    place: Mutex<Place>,
    /// The app's directory: the owner's keys that were made here, and the name.
    files: PathBuf,
    /// What the system calls this device.
    system: String,
    /// Where a mesh meets that is begun here, or gone into by its key.
    relay: Option<String>,
    /// Held by whoever changes what development environments there are: one after the other.
    pub(crate) devenvs: Mutex<()>,
}

impl Home {
    /// The box of `place`, whose name is the one kept in `files`, or else what the `system` calls this device.
    pub fn new(
        node: Arc<Node>,
        place: Place,
        files: PathBuf,
        system: String,
        relay: Option<String>,
    ) -> Arc<Self> {
        let place = Place {
            name: naming::kept(&files, &system),
            ..place
        };
        // Nobody adds one yet.
        bramble_native_host::devenv::sweep(&place.dir);
        node.finds_devenvs(&place.dir, true);
        node.has_views(&Views::of(&place.dir));
        Arc::new(Self {
            devenvs: Mutex::new(()),
            node,
            place: Mutex::new(place),
            files,
            system,
            relay,
        })
    }

    /// The box.
    pub fn node(&self) -> &Arc<Node> {
        &self.node
    }

    pub(crate) fn place(&self) -> Place {
        let place = self.place.lock();
        place.unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn dir(&self) -> PathBuf {
        self.place().dir
    }

    /// Where its workbench answers, once a browser finds the box, by what name, and the key it is shown ([`crate::entry`]).
    pub fn terminal(&self) -> Option<(u16, String, String)> {
        let port = self.node.shown().browser_at()?.port();
        crate::entry::terminal(&self.dir()).filter(|(its, ..)| *its == port)
    }

    /// This address as a browser is to be given it ([`crate::entry::for_a_browser`]).
    pub fn for_a_browser(&self, address: &str) -> String {
        crate::entry::for_a_browser(&self.dir(), address)
    }

    /// Starts the box, unless it runs.
    pub fn start(&self) {
        self.node.start(self.place());
    }

    /// The same for a box that may just be on its way to its end, which is waited for: not on a thread that draws.
    pub fn wakes(&self) {
        self.node.wakes(&|| self.start());
    }

    /// What the screens show of it ([`Node::state`]), whether its owner's key is here, and whether anything was worked on.
    pub fn state(&self, keeps: bool, kept_off: bool, east: i64) -> State {
        let mut state = self.node.state(keeps, kept_off, east);
        state.worked = self.has_work();
        let bench = self.place().workbench.is_some();
        state.left = state.worked && !bench;
        state.devenvs = bench.then(|| self.node.shown().devenvs);
        // To the nearest 10 MB: less is no news.
        let taken = bramble_native_host::free::taken().filter(|_| bench && self.node.running());
        state.memory = taken.map(|bytes| (bytes + 5_000_000) / 10_000_000 * 10);
        if let Standing::In(mesh) = &state.mesh
            && keys::has(&self.files, mesh)
        {
            state.key = Key::Kept;
        }
        state
    }

    /// Does `work` on a thread of its own.
    pub(crate) fn works(self: &Arc<Self>, name: &str, work: impl FnOnce(&Self) + Send + 'static) {
        let home = Arc::clone(self);
        let spawned = std::thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || work(&home));
        if let Err(e) = spawned {
            self.node.tell(&format!("{name}: no thread for it: {e}"));
        }
    }

    // The way in.

    /// Takes the box into the mesh this text lets it in: a code, the owner's lines, or their key.
    pub fn enters(self: &Arc<Self>, text: String) {
        let turn = self.node.begins(Standing::Entering(None));
        self.works("enter", move |home| {
            home.entered(turn, &text, &mut Free);
            keys::wipe(text);
        });
    }

    /// The same on the thread this is called on, for the `turn` that was begun for it, on a `device` whose system may have a
    /// word in it.
    pub fn entered(&self, turn: Turn, text: &str, device: &mut dyn Device) {
        if is_code(text) {
            let place = self.place();
            let name = place.name.as_ref().map_or("", |name| name.as_str());
            let start = || self.start();
            return join(&self.node, turn, &place.dir, text, name, device, &start);
        }
        if let Some(secret) = keys::of_text(text) {
            return self.ends(turn, self.goes_in(&secret, device));
        }
        match owner_lines(text) {
            Ok(lines) => self.ends(turn, self.takes(lines, device)),
            // The reason is for who is sent the box's lines.
            Err(why) => {
                self.node.tell(&format!("the clipboard: {why}"));
                let why =
                    "The clipboard holds no Bramble code. Copy the code again, then come back";
                self.ends(turn, Err(why.to_owned()));
            }
        }
    }

    /// The same by the owner's key in this file.
    pub fn enters_by_key(self: &Arc<Self>, file: PathBuf) {
        let turn = self.node.begins(Standing::Entering(None));
        self.works("enter", move |home| {
            let went = keys::read(&file).and_then(|secret| home.goes_in(&secret, &mut Free));
            home.ends(turn, went);
        });
    }

    /// Begins a mesh of its own: its key is made and kept here. There is no app in it yet.
    pub fn begins_mesh(self: &Arc<Self>) {
        let turn = self
            .node
            .begins(Standing::Entering(Some("Making your mesh".into())));
        self.works("a new mesh", move |home| {
            let made = keys::make(&home.files);
            let made = made.and_then(|secret| home.goes_in(&secret, &mut Free));
            let made = made.and_then(|()| home.node.settled());
            home.ends(turn, made);
        });
    }

    /// It is over, well or not.
    fn ends(&self, turn: Turn, went: Result<(), String>) {
        match went {
            Ok(()) => {
                self.node.goes(turn, None);
                self.node.tell("in the mesh");
            }
            Err(why) => {
                let why = sentence(&why);
                self.node
                    .goes(turn, Some(Standing::Refused(why.as_str().into())));
                self.node.tell(&format!("not in the mesh: {why}"));
            }
        }
    }

    fn goes_in(&self, secret: &OwnerSecret, device: &mut dyn Device) -> Result<(), String> {
        let id = self.is_new()?;
        let id = keys::unhex(&id).ok_or("the box did not say its id")?;
        let admission = bramble_owner::admission_text(secret, id).map_err(|e| e.to_string())?;
        let root = || bramble_owner::signaller_root(secret);
        let lines = OwnerLines {
            enter: Some(format!("enter {admission}")),
            meet: self.relay.clone().map(|relay| (root(), relay)),
        };
        self.takes(lines, device)
    }

    /// The box, ready to go into a mesh: as another, if its owner took it out of its last for good. Its id.
    fn is_new(&self) -> Result<Arc<str>, String> {
        if self.node.taken_out() {
            begins_anew(&self.dir())?;
            self.node.start_again(&|| self.start())?;
        }
        self.wakes();
        self.node.booted()
    }

    fn takes(&self, lines: OwnerLines, device: &mut dyn Device) -> Result<(), String> {
        self.wakes();
        self.node.booted()?;
        let _alone = self.node.alone();
        let ask = || {
            device.may_reach(&|| {});
            None
        };
        let said = take(&self.node, &self.dir(), lines, ask, &|| self.start())?;
        self.node.tell(&said);
        Ok(())
    }

    /// The owner leaves the way in.
    pub fn leaves(&self) {
        self.node.leaves();
    }

    // Letting others in, and the way out.

    /// Lets a device in by a code, with the key in this file, or with the one that is here.
    pub fn invites(self: &Arc<Self>, key: Option<PathBuf>) {
        let turn = self.node.invites(Invites::Making);
        self.works("a code", move |home| {
            let failed = |why: &str| {
                let why = Invites::Failed(sentence(why).into());
                home.node.invited(turn, Some(why));
            };
            let Some(mesh) = home.node.shown().mesh_id().map(str::to_owned) else {
                return failed("this box is in no mesh yet");
            };
            let secret = match &key {
                Some(file) => Some(keys::read(file)),
                None => keys::of_mesh(&home.files, &mesh),
            };
            let secret = match secret {
                None => {
                    home.node.invited(turn, Some(Invites::NoKey));
                    return;
                }
                Some(Ok(secret)) if keys::mesh(&secret) == mesh => secret,
                Some(Ok(_)) => return failed("that key is another mesh's"),
                Some(Err(why)) => return failed(&why),
            };
            match Node::relay(&home.dir()) {
                Ok(Some(_)) => {}
                Ok(None) => {
                    return failed("this mesh has no relay, so other devices can't find it");
                }
                Err(why) => return failed(&why),
            }
            let _alone = home.node.alone();
            invite::invite(&home.node, turn, &home.dir(), &secret);
        });
    }

    /// Copies the key of its mesh to this file.
    ///
    /// # Errors
    /// It is not here, or was not written.
    pub fn saves_key(&self, to: &Path) -> Result<(), String> {
        let mesh = self.node.shown().mesh_id().map(str::to_owned);
        keys::copy(&self.files, &mesh.ok_or("There is no mesh")?, to)
    }

    /// Takes the box out of its mesh for good, and forgets what it held.
    pub fn leaves_mesh(self: &Arc<Self>) {
        self.node.ends_invite();
        self.works("leave", |home| {
            home.node.leave_mesh(&home.dir(), &|| home.start());
        });
    }

    // The apps of its mesh.

    /// Has the mesh run the app in this file by this name ([`name_of`](crate::adding::name_of)), in the place of one it
    /// has; what is made of it is told ([`Shown::adding`](crate::node::Shown::adding)).
    ///
    /// # Errors
    /// The owner's key is not here: nobody else may add one.
    pub fn adds_app(self: &Arc<Self>, name: &str, file: Vec<u8>) -> Result<(), String> {
        let key = self.owns("Add the app")?;
        self.node.unopened(None);
        let name: Arc<str> = name.into();
        self.node.adding(&name, true);
        self.works("add an app", move |home| {
            let added = adding::adds(&home.node, &key, &name, file);
            home.node.adding(&name, false);
            match added {
                Ok(()) => home.node.tell(&format!("added {name} to the mesh")),
                Err(why) => home.fails(&format!("{name} was not added: {why}")),
            }
        });
        Ok(())
    }

    /// Takes the app of this name out of the mesh. What it kept stays there, for one of its name.
    ///
    /// # Errors
    /// The owner's key is not here: nobody else may.
    pub fn removes_app(self: &Arc<Self>, name: Arc<str>) -> Result<(), String> {
        let key = self.owns("Remove the app")?;
        self.node.unopened(None);
        self.works("remove an app", move |home| {
            match adding::removes(&home.node, &key, &name) {
                Ok(()) => home.node.tell(&format!("removed {name} from the mesh")),
                Err(why) => home.fails(&format!("{name} was not removed: {why}")),
            }
        });
        Ok(())
    }

    /// The key of its mesh, to do this with.
    fn owns(&self, what: &str) -> Result<OwnerSecret, String> {
        let mesh = self.node.shown().mesh_id().map(str::to_owned);
        let mesh =
            mesh.ok_or("This app runs in a mesh, and there is none here yet. Start one first")?;
        let key = keys::of_mesh(&self.files, &mesh);
        key.unwrap_or_else(|| {
            Err(format!(
                "{what} where your mesh was started: its key is there, and not here"
            ))
        })
    }

    pub(crate) fn fails(&self, why: &str) {
        self.node.tell(why);
        self.node.unopened(Some(why.to_owned()));
    }

    // Its workbench.

    /// Works at the workbench in this one file from now on, or at none. A box that runs makes it ready beside what it
    /// does ([`Shown::next`](crate::node::Shown::next)), goes on with the one it has meanwhile, and then stops for it and starts
    /// again ([`Workbench::Changes`]). One that takes its workbench away, or has not got it ready yet, does so at once; one
    /// that is stopped has it at its next start. If it cannot be made ready ([`Next::Fails`]), the box stays with the one it has.
    /// Given that one's file again, it gives the next one up.
    ///
    /// What was worked on stays, whichever file comes next, and in whatever mesh. Of a workbench given up, or of a box that
    /// ends meanwhile, what was made is kept too, and is gone on with.
    ///
    /// # Errors
    /// The file is no workbench's: nothing changed.
    pub fn works_at(self: &Arc<Self>, file: Option<PathBuf>) -> Result<(), String> {
        let says = file.as_deref().map(workbench::read).transpose()?;
        self.changes_workbench(file, says);
        Ok(())
    }

    /// Whether anything was worked on at a workbench here, which stays when the workbench is taken away and when the box
    /// leaves its mesh.
    pub fn has_work(&self) -> bool {
        self.dir().join(bramble_native_host::WORK).exists()
    }

    /// Takes the workbench away and deletes for good what was worked on at it: projects, files, whoever is signed in
    /// there, and its development environments. Its owner is asked before. It is gone at once where no workbench has it open; else once the box has stopped for
    /// it, and at the latest at its next start.
    ///
    /// # Errors
    /// It could not be deleted, or not be marked to be.
    pub fn deletes_work(self: &Arc<Self>) -> Result<(), String> {
        let dir = self.dir();
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        wipes(&dir)?;
        let shown = self.node.shown();
        let none = (&shown.workbench, &shown.next) == (&Workbench::No, &None);
        let none = none && self.place().workbench.is_none() && self.node.runs_with().is_none();
        if none && !matches!(shown.phase, Phase::Starting) {
            return self.wipes_now(&dir);
        }
        let stopped = !self.node.running();
        self.changes_workbench(None, None);
        if stopped {
            self.wipes_now(&dir)
        } else {
            Ok(())
        }
    }

    fn wipes_now(&self, dir: &Path) -> Result<(), String> {
        let gone = wiped(dir);
        self.node.finds_devenvs(dir, true);
        gone
    }

    fn changes_workbench(self: &Arc<Self>, file: Option<PathBuf>, says: Option<Arc<Says>>) {
        self.place_has(file.clone());
        let node = &self.node;
        let is = node.shown().workbench;
        let (file, says) = match (node.running(), file, says) {
            (false, _, says) => {
                let comes = |says| Workbench::Comes(says, Parts::default());
                return node.shows_workbench(says.map_or(Workbench::No, comes));
            }
            (true, Some(file), Some(_))
                if node.runs_with().as_ref() == Some(&file)
                    && matches!(is, Workbench::Comes(..) | Workbench::Here(_)) =>
            {
                return node.makes_next(None);
            }
            (true, Some(file), Some(says))
                if !matches!(is, Workbench::Comes(..) | Workbench::Changes) =>
            {
                (file, says)
            }
            // Nothing would work any longer for waiting.
            _ => {
                node.shows_workbench(Workbench::Changes);
                return self.works("the workbench", Self::starts_with_workbench);
            }
        };
        node.makes_next(Some((file.clone(), says)));
        self.works("the workbench", move |home| {
            match home.next_is_made(&file) {
                true => home.starts_with_workbench(),
                // The one there is stays; what came for it meanwhile is there.
                false => home.starts_with_devenvs(),
            }
        });
    }

    fn place_has(&self, workbench: Option<PathBuf>) {
        let mut place = self.place.lock().unwrap_or_else(PoisonError::into_inner);
        place.workbench = workbench;
    }

    /// Waits until the box has made this workbench ready, which is to take the place of the one it has. False if it is not
    /// to any more: another is, it cannot be had, or the box was stopped or started again for something else.
    fn next_is_made(&self, file: &PathBuf) -> bool {
        loop {
            let shown = self.node.shown();
            let wanted = self.place().workbench.as_ref() == Some(file);
            if !wanted || matches!(shown.phase, Phase::Stopped(_)) {
                return false;
            }
            match shown.next {
                None => return false,
                Some(Next::Fails(why)) => {
                    self.place_has(self.node.runs_with());
                    self.node.tell(&format!("the workbench not changed: {why}"));
                    return false;
                }
                Some(Next::Comes(_, parts)) if parts.ready() => return true,
                Some(Next::Comes(..)) => std::thread::sleep(Duration::from_millis(100)),
            }
        }
    }

    /// The box stops and starts again with the workbench it is to have, unless it was meanwhile.
    pub(crate) fn starts_with_workbench(&self) {
        // Not in the middle of a way into a mesh, which waits for this very run.
        let _alone = self.node.alone();
        // Whoever took it into one may have started it again, and it is never stopped twice for one change.
        if self.node.started_with(&self.place().workbench) {
            return;
        }
        self.node.shows_workbench(Workbench::Changes);
        if let Err(why) = self.node.start_again(&|| self.start()) {
            self.node.tell(&format!("the workbench not changed: {why}"));
        }
    }

    // The rest.

    /// It is called so from now on; by nothing, as its system calls it.
    ///
    /// # Errors
    /// That is no name.
    pub fn renames(&self, typed: &str) -> Result<(), String> {
        let name = naming::keep(&self.files, typed, &self.system)?;
        if let Some(name) = &name {
            self.node.rename(name);
        }
        let mut place = self.place.lock().unwrap_or_else(PoisonError::into_inner);
        place.name = name;
        Ok(())
    }

    /// Opens the app of this name, on a thread of its own: what draws on this device itself by its view, in the version the
    /// mesh has now, and any other by its page. A new view is weighed by `weighs`, which has a sentence against one that is
    /// none for this device; what keeps it from opening, the screens say. **What is here opens without the box**: nothing is
    /// waited for if the app does not answer now.
    pub fn opens(
        self: &Arc<Self>,
        name: Arc<str>,
        weighs: impl Fn(&[u8]) -> Result<(), String> + Send + 'static,
        open: impl FnOnce(Opens) + Send + 'static,
    ) {
        self.works("open", move |home| {
            let (node, views) = (&home.node, Views::of(&home.dir()));
            let held = views.held(&name);
            if let (Some(view), None) = (&held, node.asked_at(&name)) {
                node.unopened(None);
                return open(Opens::View(view.clone()));
            }
            home.wakes();
            let Some(page) = node.comes(&name) else {
                return;
            };
            // Only one that is known to draw is worth waiting for: another has its page.
            let waits = held.is_none() && node.shown().draws.get(&name) == Some(&Draws::There);
            let came = match node.asked_at(&name) {
                Some(at) => views.comes(&name, &at, waits, &weighs),
                None => held.map_or(Came::Nothing, Came::View),
            };
            match &came {
                Came::View(view) => node.draws(&view.name, true, &views),
                Came::No => node.draws(&name, false, &views),
                _ => {}
            }
            let opens = match came {
                Came::View(view) => Ok(Opens::View(view)),
                Came::Not(why) => Err(why),
                Came::Nothing if waits => Err("It did not answer. Open it once more.".to_owned()),
                Came::No | Came::Nothing => Ok(Opens::Page(page)),
            };
            let (opens, why) = match opens {
                Ok(opens) => (Some(opens), None),
                Err(why) => (None, Some(why)),
            };
            if let (true, Some(opens)) = (node.came(&name, why), opens) {
                open(opens);
            }
        });
    }

    /// Opens the page of the app of this name in a browser, as soon as it answers, whether it holds a view or not.
    pub fn browses(self: &Arc<Self>, name: Arc<str>, browse: impl FnOnce(String) + Send + 'static) {
        self.works("browse", move |home| {
            home.wakes();
            if let Some(page) = home.node.comes(&name)
                && home.node.came(&name, None)
            {
                browse(page);
            }
        });
    }

    /// The views of the mesh's apps that lie here: whoever keeps more of one, such as its compiled code, keeps it for these
    /// alone.
    pub fn views(&self) -> Vec<View> {
        Views::of(&self.dir()).all()
    }

    /// Whether the box is in no mesh, or out of its own for good: what the views of a mesh's apps kept is nobody's then.
    /// Not known as long as the box has not said it.
    pub fn is_out(&self) -> bool {
        use crate::node::Mesh;
        matches!(
            self.node.shown().mesh,
            Mesh::Out | Mesh::Removed { for_good: true }
        )
    }

    /// Stops the box, and waits a little until it has told the others; and until what was worked on is saved.
    pub fn stops(&self) {
        self.node.leaves();
        self.node.ends_invite();
        self.node.stop();
        while !self.node.ends_within(LAST) && self.node.shown().saving().is_some() {}
    }
}

impl std::fmt::Debug for Home {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Home").field("files", &self.files).finish()
    }
}
