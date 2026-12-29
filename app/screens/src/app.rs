//! The screens as an app: where one is, and what passes between them and whoever has the box.

use std::sync::Arc;

use look::{Drawn, Leaving, Rolled, Side, Theme, bar, dialog, leave, panel, sheet};
use masonry::layout::{Dim, Length};
use masonry::properties::Padding;
use oxidroid_xilem::{App, Device, Insets, Led, Look, Size, WayBack};
use xilem_masonry::WidgetView;
use xilem_masonry::core::map_action;
use xilem_masonry::core::one_of::{Either, OneOf3, OneOf4, OneOf9};
use xilem_masonry::style::Style;
use xilem_masonry::view::{FlexExt, zstack};

use crate::apps::{app, apps};
use crate::boxes::one_whole;
use crate::desk;
use crate::devenvs::bench;
use crate::join::join;
use crate::layout::{Beside, DIALOG, Kind, Room, Spot};
use crate::mesh::mesh;
use crate::nav::{Asks, Nav, Page, Tab};
use crate::own;
use crate::parts::{PLACES, Pressed, col};
use crate::says::says;
use crate::scan::scan;
use crate::settings::{outside, settings};
use crate::state::{Adds, Here, Invites, Leaves, Own, Place, Standing, State, Step, Wish};

/// The app: what it was last told, and where one is in it.
pub struct Screens {
    state: Arc<State>,
    /// What was asked for and not yet handed on.
    wishes: Vec<Wish>,
    nav: Nav,
    /// What leaves the screen.
    goes: Option<Goes>,
    device: Device,
    /// How far the way into a mesh is scrolled.
    join: Rolled,
    /// How large the window is, in logical pixels.
    window: (f64, f64),
    /// One is where an app is that has a window of its own.
    at_own: bool,
    /// What is written where the device is given another name.
    typed: String,
    /// The app of its own that one is asked about, whether to remove it.
    removes: Option<Arc<str>>,
}

/// What leaves the screen: a page, a place in the bar, or the sheet.
enum Goes {
    /// A finger leads it, so much of its way from 0 to 1. One is still where one was, and sees where it leads.
    Led(f64),
    /// It goes: one is no longer there. The number is another each time.
    From(Box<Nav>, u32),
}

impl Screens {
    /// What is shown.
    pub fn state(&self) -> &State {
        &self.state
    }

    /// Takes what the owner has asked for since.
    pub fn wishes(&mut self) -> Vec<Wish> {
        std::mem::take(&mut self.wishes)
    }

    fn within(&self) -> bool {
        matches!(self.state.mesh, Standing::In(_))
    }

    /// What the app of the phone's own says, while it is on the screen.
    fn own(&self) -> Option<(&Own, &Arc<str>)> {
        let all = self.state.own.iter();
        all.filter_map(|own| Some((own, own.shows.as_ref()?)))
            .find(|(own, _)| self.at_own || !own::is_apart(own))
    }

    fn room(&self) -> Room {
        Room::new(self.window, &self.device, self.state.here.can().windows)
    }

    /// Where in the window the app of the device's own draws that is on the screen, in logical pixels, clear of what reaches
    /// in from the window's edges; none where there is no such app, or it has a window of its own.
    pub fn spot(&self) -> Option<Spot> {
        let (own, _) = self.own()?;
        let (width, height) = self.window;
        match own.place {
            Place::Inside => Some(self.room().spot()),
            Place::Whole => Some(Spot {
                x: 0.0,
                y: 0.0,
                width,
                height,
            }),
            Place::Apart => None,
        }
    }

    /// Whether the corners of [`Screens::spot`] are round, as those of what is drawn there are.
    pub fn is_round(&self) -> bool {
        self.room().beside() == Beside::Framed
    }

    /// Where it is said how to leave the whole screen, or that the app hears whoever is there: seen over it, if whoever shows it does that.
    pub fn says_out(&self) -> Option<Spot> {
        let (own, _) = self.own()?;
        let (width, height) = (desk::says_over(own).1, desk::HIGH);
        (own.place == Place::Whole).then(|| Spot {
            x: ((self.window.0 - width) / 2.0).round(),
            y: desk::SAYS_FROM,
            width,
            height,
        })
    }

    /// Whether a name is written: its line is the only one there is.
    pub fn names(&self) -> bool {
        self.nav.asks() == Some(Asks::Name)
    }

    /// Until it is known where the box stands there is nowhere to go back from.
    fn known(&self) -> bool {
        self.state.mesh != Standing::Unknown
    }

    /// Whether a code is looked for, or on its way.
    fn joins(&self) -> bool {
        matches!(
            self.state.mesh,
            Standing::Scanning(_) | Standing::Joining(_)
        )
    }

    /// There is another state.
    pub fn take(&mut self, state: Arc<State>) {
        // Something is said there that was not before.
        let tells = |state: &State| {
            use Standing::{Entering, NoCamera, Refused};
            matches!(state.mesh, Refused(_) | Entering(Some(_)) | NoCamera)
        };
        let other = self.state.mesh != state.mesh;
        let apart = |state: &State| {
            let mut own = state.own.iter();
            own.any(|own| own.shows.is_some() && own::is_apart(own))
        };
        // One stays where it was when it goes to a window of its own.
        self.at_own = apart(&state) && (self.at_own || !apart(&self.state));
        let came = self.state.invites != Invites::No && state.invites == Invites::No;
        // It was added, or there is something to say of that on the cards.
        let said = state.unopened.is_some() && self.state.unopened != state.unopened;
        let added = said || self.state.own.len() < state.own.len();
        let asked = self.state.comes != state.comes;
        self.state = state;
        if (came && self.nav.asks() == Some(Asks::Device))
            || (added && self.nav.asks() == Some(Asks::Add))
            || (asked && self.nav.asks() == Some(Asks::Replace))
        {
            self.nav.ask(None);
        }
        if asked && self.state.comes.is_some() {
            self.nav.ask(Some(Asks::Replace));
        }
        if other && tells(&self.state) {
            self.join.to_end();
        }
        self.settle();
    }

    /// Where one is, made to follow what there is.
    fn settle(&mut self) {
        if !self.known() {
            return;
        }
        let was = self.nav.clone();
        self.nav.within(self.within());
        let joins = self.joins();
        let state = &self.state;
        self.nav.only(|page| match page {
            Page::Settings => !joins,
            Page::Says => true,
            Page::Bench => state.devenvs.is_some(),
            // One that the box has not told of yet may be there.
            Page::App(name) => state
                .apps
                .as_ref()
                .is_none_or(|apps| apps.iter().any(|app| app.name == *name)),
            Page::Box(id) => {
                state.members.is_empty() || state.members.iter().any(|member| member.id == *id)
            }
        });
        if state.leaves == Leaves::Now {
            self.nav.ask(None);
        }
        // A workbench has come meanwhile, or it is gone.
        if self.nav.asks() == Some(Asks::Work) && !state.left {
            self.nav.ask(None);
        }
        if !self.nav.is(&was) {
            self.goes = None;
        }
    }

    fn pressed(&mut self, pressed: Pressed) {
        let pressed = match self.state.here.can().asks {
            true => pressed.asked_there(),
            false => pressed,
        };
        match &pressed {
            // From beside an app, one goes on without it.
            Pressed::Tab(_) if self.own().is_some() => {
                if !self.at_own {
                    self.wishes.push(Wish::LeaveOwn);
                }
                self.at_own = false;
            }
            Pressed::Stay if self.at_own => {
                self.at_own = false;
                return;
            }
            Pressed::Wish(
                Wish::AddOwn
                | Wish::Name(_)
                | Wish::Adds(_)
                | Wish::RemoveOwn(_)
                | Wish::RemoveWork
                | Wish::RemoveDevenv(_)
                | Wish::RemoveApp(_),
            ) => self.nav.ask(None),
            Pressed::Wish(Wish::OpenOwn(id)) => {
                let mut own = self.state.own.iter();
                self.at_own = own.any(|own| own.id == *id && own.shows.is_some());
            }
            _ => {}
        }
        match pressed {
            Pressed::Wish(wish) => {
                if let Wish::KeepRunning(on) = wish {
                    // Shown at once; the next state says what came of it.
                    Arc::make_mut(&mut self.state).keeps = on;
                }
                self.wishes.push(wish);
            }
            Pressed::Back => return App::back(self),
            Pressed::Stay => return self.goes_to_back(),
            Pressed::Settings => self.nav.enter(Page::Settings),
            Pressed::Says => self.nav.enter(Page::Says),
            Pressed::App(name) => self.nav.enter(Page::App(name)),
            // In the place of the one that is beside the list.
            Pressed::Box(id) if self.room().kind() == Kind::Wide && self.nav.lists() => {
                self.nav.pick(Page::Box(id));
            }
            Pressed::Box(id) => self.nav.enter(Page::Box(id)),
            Pressed::Add => self.nav.ask(Some(Asks::Add)),
            Pressed::Remove(id) => {
                self.removes = Some(id);
                self.nav.ask(Some(Asks::Remove));
            }
            Pressed::RemoveApp(name) => {
                self.removes = Some(name);
                self.nav.ask(Some(Asks::RemoveApp));
            }
            Pressed::Bench => self.nav.enter(Page::Bench),
            Pressed::RemoveDevenv(name) => {
                self.removes = Some(name);
                self.nav.ask(Some(Asks::RemoveDevenv));
            }
            Pressed::Work => self.nav.ask(Some(Asks::Work)),
            Pressed::Device => {
                self.nav.ask(Some(Asks::Device));
                self.wishes.push(Wish::Invite);
            }
            Pressed::Rename => {
                self.typed = self.state.name.as_deref().unwrap_or_default().to_owned();
                self.nav.ask(Some(Asks::Name));
            }
            // As far as a name may be so.
            Pressed::Typed(typed) => {
                let may = |c: &char| !c.is_control() && !matches!(c, '"' | '\\');
                self.typed = typed.chars().filter(may).take(32).collect();
            }
            Pressed::Tab(tab) => self.nav.go(tab),
            Pressed::Leave => self.nav.ask(Some(Asks::Leave)),
            Pressed::Delete => self.nav.ask(Some(Asks::Delete)),
            Pressed::Gone => {
                Arc::make_mut(&mut self.state).leaves = Leaves::Now;
                self.wishes.push(Wish::LeaveMesh);
                return self.goes_to_back();
            }
        }
        self.goes = None;
    }

    /// To where the way back leads, what one saw leaving the screen.
    fn goes_to_back(&mut self) {
        let Some(to) = self.nav.back() else {
            return;
        };
        let ends = match self.nav.asks() {
            Some(Asks::Device) => Some(Wish::EndInvite),
            Some(Asks::Replace) => Some(Wish::Adds(Adds::Not)),
            _ => None,
        };
        // What is ended has nothing more to show while it leaves, and only what fills the window is seen to leave it.
        let still = self.device.still || ends.is_some() || self.room().kind() != Kind::Slim;
        self.wishes.extend(ends);
        let count = match self.goes {
            Some(Goes::From(_, count)) => count.wrapping_add(1),
            _ => 0,
        };
        let from = std::mem::replace(&mut self.nav, to);
        self.goes = (!still).then(|| Goes::From(Box::new(from), count));
    }

    /// What left is out of sight.
    fn gone(&mut self) {
        self.goes = None;
    }

    /// The room about what is on a screen; it ends at the system's bar above.
    fn free(&self, sides: f64) -> Padding {
        let insets = self.device.insets;
        let (above, below) = if self.room().low() {
            (12.0, 16.0)
        } else {
            (44.0, 40.0)
        };
        let at_least = |inset: f64, room: f64, least: f64| (inset + room).max(least);
        Padding {
            left: Length::px(insets.left + sides),
            right: Length::px(insets.right + sides),
            top: Length::px(at_least(insets.top, 4.0, above) - insets.top),
            bottom: Length::px(at_least(insets.bottom, 16.0, below)),
        }
    }

    /// The screen of `nav` over the whole window, without its sheet: one of the places there are always has the
    /// bar under it.
    fn screen(&self, nav: &Nav, t: &Theme) -> impl WidgetView<Self> + use<> {
        let state = &*self.state;
        let mut lists = self.free(t.space.side.get());
        if nav.tab().is_some() {
            lists.bottom = Length::px(20.0);
        }
        let screen = match (nav.page(), nav.tab()) {
            _ if !self.known() => OneOf9::I(join(state, self.free(20.0), &self.join, t)),
            (Some(at), _) => match &at.page {
                Page::Settings => OneOf9::A(outside(state, lists, &at.rolled, t)),
                Page::Says => OneOf9::B(says(state, lists, &at.rolled, t)),
                Page::Bench => OneOf9::C(Either::B(bench(state, lists, &at.rolled, t))),
                Page::App(name) => OneOf9::C(Either::A(app(name, state, lists, &at.rolled, t))),
                Page::Box(id) => OneOf9::D(one_whole(id, state, lists, &at.rolled, t)),
            },
            (None, Some(tab)) => {
                let rolled = &nav.tops[tab as usize];
                match tab {
                    Tab::Apps => OneOf9::E(apps(state, lists, rolled, t)),
                    Tab::Mesh => OneOf9::F(mesh(state, lists, rolled, t)),
                    Tab::Settings => OneOf9::G(settings(state, lists, rolled, t)),
                }
            }
            (None, None) => match &state.mesh {
                Standing::Scanning(sees) => OneOf9::H(scan(sees, false, self.free(20.0), t)),
                _ => OneOf9::I(join(state, self.free(20.0), &self.join, t)),
            },
        };
        let insets = self.device.insets;
        let ways = nav.tab().filter(|_| self.known()).map(|here| {
            let free = Padding {
                left: Length::px(insets.left),
                right: Length::px(insets.right),
                bottom: Length::px((insets.bottom + 6.0).max(28.0)),
                ..Padding::ZERO
            };
            let go = |_: &mut Self, i: usize| Pressed::Tab(Tab::ALL[i]);
            bar(&PLACES, here as usize, go, free, t)
        });
        let screen = match ways {
            None => Either::A(screen),
            Some(ways) => Either::B(col(0.0, (screen.flex(1.0), ways))),
        };
        let screen = map_action(screen, |app: &mut Self, pressed| app.pressed(pressed));
        panel(screen)
            .pad(Padding::top(Length::px(insets.top)))
            .ground(t.ground)
            .moves(t.motion.fade)
            .dims(Dim::Stretch)
    }

    /// The same where there is room at the side.
    fn wide(&self, room: Room, t: &Theme) -> impl WidgetView<Self> + use<> {
        let (state, nav) = (&*self.state, &self.nav);
        let at = nav.page().filter(|_| self.known());
        let screen = match (at, nav.tab()) {
            (_, Some(tab)) if self.known() => OneOf4::A(desk::within(state, nav, tab, room, t)),
            // What one goes into from the way into a mesh is one column.
            (Some(at), _) => {
                let free = self.free(room.alone());
                let page = match at.page {
                    Page::Says => Either::A(says(state, free, &at.rolled, t)),
                    _ => Either::B(outside(state, free, &at.rolled, t)),
                };
                OneOf4::B(panel(page).pad(Padding::top(Length::px(room.free.top))))
            }
            _ => match &state.mesh {
                Standing::Scanning(sees) => {
                    let scan = scan(sees, room.width > room.height, self.free(20.0), t);
                    OneOf4::C(panel(scan).pad(Padding::top(Length::px(room.free.top))))
                }
                _ => OneOf4::D(desk::join(state, room, &self.join, t)),
            },
        };
        let screen = map_action(screen, |app: &mut Self, pressed| app.pressed(pressed));
        let screen = panel(screen).ground(t.ground).dims(Dim::Stretch);
        let over = nav.asks().map(|asks| self.over(asks, Leaving::Stays, t));
        zstack((screen, over))
    }

    /// What is asked over the screen: on a sheet, or where the window is wider on a dialog.
    fn over(&self, asks: Asks, leaving: Leaving, t: &Theme) -> impl WidgetView<Self> + use<> {
        let removes = self.removes.as_deref();
        let content = desk::sheet(asks, &self.state, &self.typed, removes, &t.raised());
        let content = map_action(content, |app: &mut Self, pressed| app.pressed(pressed));
        let (room, back) = (self.room(), Self::goes_to_back);
        if room.kind() != Kind::Slim {
            let free = room.edges(if room.low() { 12.0 } else { 24.0 });
            return Either::A(dialog(content, Length::px(DIALOG), free, back, t));
        }
        let Insets { top, bottom, .. } = room.free;
        let free = Padding {
            top: Length::px((top + 24.0).max(64.0)),
            bottom: Length::px((bottom + 20.0).max(44.0)),
            ..room.edges(20.0)
        };
        Either::B(sheet(content, free, leaving, back, Self::gone, t))
    }
}

impl App for Screens {
    type Look = Drawn;

    fn begin(kept: &[u8], device: &Device) -> Self {
        let mut app = Screens {
            state: Arc::default(),
            wishes: Vec::new(),
            nav: Nav::kept(kept),
            goes: None,
            device: *device,
            join: Rolled::new(),
            window: (1.0, 1.0),
            at_own: false,
            typed: String::new(),
            removes: None,
        };
        app.settle();
        app
    }

    fn device(&mut self, device: &Device) {
        self.device = *device;
    }

    fn window(&mut self, window: Option<Size>) {
        if let Some(window) = window {
            let logical = |pixels| f64::from(pixels) / window.scale;
            self.window = (logical(window.width), logical(window.height));
            // One is where one was in the other form at once.
            self.goes = None;
        }
    }

    fn view(&mut self) -> impl WidgetView<Self> + use<> {
        let (t, room) = (&self.theme(&self.device), self.room());
        if let Some((own, says)) = self.own() {
            let shown = own::shown(own, says, room, t);
            return OneOf3::A(map_action(shown, |app: &mut Self, pressed| {
                app.pressed(pressed)
            }));
        }
        if room.kind() != Kind::Slim {
            return OneOf3::B(self.wide(room, t));
        }
        // What leaves, and what is seen behind it.
        let back = self.nav.back().filter(|_| self.known());
        let (from, to, how) = match &self.goes {
            Some(Goes::Led(by)) => (&self.nav, back, Leaving::Led(*by)),
            Some(Goes::From(from, count)) => {
                (&**from, Some(self.nav.clone()), Leaving::Goes(*count))
            }
            None => (&self.nav, None, Leaving::Stays),
        };
        let (behind, on, over) = match (from.asks(), to) {
            // The sheet leaves, and nothing under it.
            (Some(asks), _) => (None, (from, Leaving::Stays), Some((asks, how))),
            (None, to) => (to, (from, how), None),
        };
        let behind = behind.map(|nav| self.screen(&nav, t));
        let (on, stays) = on;
        let on = leave(self.screen(on, t), Side::Right, stays, Self::gone, t);
        let over = over.map(|(asks, how)| self.over(asks, how, t));
        OneOf3::C(zstack((behind, on, over)))
    }

    fn theme(&self, device: &Device) -> Theme {
        let theme = Drawn::theme(device).brisk();
        let theme = theme.fingers(self.state.here == Here::Phone);
        match device.still {
            true => theme.still(),
            false => theme,
        }
    }

    fn place(&self) -> &'static str {
        if self.own().is_some() {
            return "an app of its own";
        }
        if self.known() {
            match (
                self.nav.asks(),
                self.nav.page().map(|at| &at.page),
                self.nav.tab(),
            ) {
                (Some(Asks::Add), ..) => return "asked for an app to add",
                (Some(Asks::Replace), ..) => return "asked whether to replace an app",
                (Some(Asks::Remove | Asks::RemoveApp), ..) => {
                    return "asked whether to remove an app";
                }
                (Some(Asks::Work), ..) => return "asked whether to delete what was worked on",
                (Some(Asks::Device), ..) => return "letting a device in",
                (Some(Asks::Leave), ..) => return "asked whether to leave the mesh",
                (Some(Asks::Delete), ..) => return "asked whether to delete what is held",
                (_, Some(Page::Settings), _) => return "settings, in no mesh",
                (_, Some(Page::Says), _) => return "what the box says",
                (Some(Asks::RemoveDevenv), ..) => {
                    return "asked whether to remove a development environment";
                }
                (_, Some(Page::App(_)), _) => return "an app",
                (_, Some(Page::Bench), _) => return "the workbench",
                (_, Some(Page::Box(_)), _) => return "a box",
                (_, None, Some(Tab::Apps)) => return "the apps",
                (_, None, Some(Tab::Mesh)) => return "the mesh",
                (_, None, Some(Tab::Settings)) => return "settings",
                (_, None, None) => {}
            }
        }
        match &self.state.mesh {
            Standing::Unknown => "before the box has said where it is",
            Standing::Out => "joining",
            Standing::Entering(_) => "joining, waiting",
            Standing::Scanning(_) => "looking for a code",
            Standing::Joining(step) => match step {
                Step::Asks => "joining by a code, asked for nearby devices",
                Step::Ready => "joining by a code, getting ready",
                Step::Calls => "joining by a code, calling",
                Step::Check(_) => "joining by a code, comparing",
                Step::Enters => "joining by a code, going in",
            },
            Standing::Refused(_) => "joining, refused",
            Standing::NoCamera => "joining, the camera not allowed",
            Standing::In(_) => "in a mesh",
        }
    }

    fn kept(&self) -> Vec<u8> {
        self.nav.to_bytes()
    }

    fn way_back(&self) -> WayBack {
        match () {
            () if self.own().is_some() => WayBack::Step,
            () if self.known() && self.nav.back().is_some() => WayBack::Step,
            () if self.joins() => WayBack::Step,
            () if self.state.keeps => WayBack::OutOfSight,
            () => WayBack::default(),
        }
    }

    fn back(&mut self) {
        if self.own().is_some() {
            self.wishes.push(Wish::BackInOwn);
            return;
        }
        if self.joins() {
            // Shown at once; what goes on for it is ended where the box is.
            Arc::make_mut(&mut self.state).mesh = Standing::Out;
            self.wishes.push(Wish::Leave);
            return;
        }
        if self.known() {
            self.goes_to_back();
        }
    }

    fn led(&mut self, finger: Option<Led>) {
        if !self.device.still {
            // Only what fills the window follows it.
            let fills = self.own().is_none() && self.room().kind() == Kind::Slim;
            let leads = fills && self.known() && self.nav.back().is_some();
            self.goes = finger.filter(|_| leads).map(|finger| Goes::Led(finger.by));
        }
    }
}
