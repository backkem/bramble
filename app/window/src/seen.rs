//! The window: `winit`'s, and what a person does in it.

use crate::stage::{Around, Event, Held, Stage, Which, setting};
use bramble_screen_host::{Button, Deed, Press, Scroll, Tool, Window};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::Duration;
use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
#[cfg(windows)]
use winit::raw_window_handle::{DisplayHandle, HandleError, Win32WindowHandle, WindowHandle};
use winit::window::{CursorIcon, Fullscreen, Theme, Window as Shown, WindowId};

/// A wheel's notch, in lengths for the eye; browsers have the same.
const NOTCH: f64 = 100.0;
/// The mouse is the pointer of this number; fingers have those after it.
const MOUSE: u32 = 0;

/// Something was put into the channel of events.
pub(crate) struct Woken;

struct System {
    window: Arc<Shown>,
    #[cfg(windows)]
    clipboard: RefCell<Option<copypasta::ClipboardContext>>,
    #[cfg(not(windows))]
    clipboard: RefCell<String>,
}

impl System {
    fn new(window: Arc<Shown>) -> Self {
        Self {
            window,
            #[cfg(windows)]
            clipboard: RefCell::new(copypasta::ClipboardContext::new().ok()),
            #[cfg(not(windows))]
            clipboard: RefCell::default(),
        }
    }
}

/// The window for a view's thread. `winit` gives its handle on the thread of the window alone, since messages are sent
/// from there; pictures may be shown on it from any.
#[cfg(windows)]
struct Handed {
    window: std::num::NonZeroIsize,
    /// It is there while anybody has this.
    _shown: Arc<Shown>,
}

#[cfg(windows)]
impl Handed {
    fn new(shown: Arc<Shown>) -> Option<Self> {
        use winit::raw_window_handle::{HasWindowHandle as _, RawWindowHandle};
        let RawWindowHandle::Win32(handle) = shown.window_handle().ok()?.as_raw() else {
            return None;
        };
        Some(Self {
            window: handle.hwnd,
            _shown: shown,
        })
    }
}

#[cfg(windows)]
impl winit::raw_window_handle::HasWindowHandle for Handed {
    #[allow(unsafe_code)]
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let handle = Win32WindowHandle::new(self.window);
        // SAFETY: the window's own handle, and the window is not destroyed before this is dropped.
        Ok(unsafe { WindowHandle::borrow_raw(handle.into()) })
    }
}

#[cfg(windows)]
impl winit::raw_window_handle::HasDisplayHandle for Handed {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::windows())
    }
}

impl Around for System {
    fn window(&self) -> Option<Arc<dyn Window>> {
        #[cfg(windows)]
        let window = Handed::new(self.window.clone())?;
        #[cfg(not(windows))]
        let window = self.window.clone();
        Some(Arc::new(window))
    }

    fn resize(&self, width: u32, height: u32) -> bool {
        // The window's own event tells of it.
        let _ = self
            .window
            .request_inner_size(PhysicalSize::new(width, height));
        false
    }

    fn whole(&self, on: bool) {
        let whole = on.then_some(Fullscreen::Borderless(None));
        self.window.set_fullscreen(whole);
    }

    fn hide(&self, on: bool) -> bool {
        self.window.set_minimized(on);
        if !on {
            self.window.focus_window();
        }
        false
    }

    fn away(&self, on: bool) {
        self.window.set_visible(!on);
    }

    fn title(&self, title: &str) {
        self.window.set_title(title);
    }

    fn writes(&self, at: Option<[f64; 4]>) {
        self.window.set_ime_allowed(at.is_some());
        if let Some([x, y, width, height]) = at {
            let (at, size) = (
                PhysicalPosition::new(x, y),
                PhysicalSize::new(width, height),
            );
            self.window.set_ime_cursor_area(at, size);
        }
    }

    fn cursor(&self, name: &str) {
        self.window
            .set_cursor(name.parse::<CursorIcon>().unwrap_or_default());
    }

    #[cfg(windows)]
    fn copy(&self, text: String) {
        use copypasta::ClipboardProvider as _;
        if let Some(clipboard) = &mut *self.clipboard.borrow_mut() {
            let _ = clipboard.set_contents(text);
        }
    }

    #[cfg(windows)]
    fn paste(&self) -> String {
        use copypasta::ClipboardProvider as _;
        let mut clipboard = self.clipboard.borrow_mut();
        let has = clipboard.as_mut().map(|clipboard| clipboard.get_contents());
        has.and_then(Result::ok).unwrap_or_default()
    }

    #[cfg(not(windows))]
    fn copy(&self, text: String) {
        self.clipboard.replace(text);
    }

    #[cfg(not(windows))]
    fn paste(&self) -> String {
        self.clipboard.borrow().clone()
    }

    fn period(&self) -> Duration {
        let monitor = self.window.current_monitor();
        let rate = monitor.and_then(|monitor| monitor.refresh_rate_millihertz());
        // The display holds back what comes too soon. Where nothing is seen of the window it does not, and this does.
        Duration::from_secs_f64(900.0 / f64::from(rate.unwrap_or(60_000).max(1000)))
    }
}

/// What makes the stage, once there is a window: around it, and its size, its scale and whether it is dark.
pub(crate) type Make<'a> =
    Box<dyn FnOnce(Box<dyn Around>, PhysicalSize<u32>, f64, bool) -> Stage + 'a>;

struct Program<'a> {
    make: Option<Make<'a>>,
    size: (f64, f64),
    zoom: f64,
    away: bool,
    events: &'a Receiver<Option<Event>>,
    live: Option<Live>,
    failed: Option<String>,
}

struct Live {
    stage: Stage,
    zoom: f64,
    main: Pane,
    /// The view's own window.
    own: Option<Pane>,
    held: ModifiersState,
}

/// A window, and what a person does in it.
struct Pane {
    which: Which,
    window: Arc<Shown>,
    /// Where the mouse is, and how many of its buttons are down.
    mouse: (f64, f64),
    down: u32,
    /// The fingers that are down.
    fingers: BTreeMap<u64, u32>,
}

/// The loop of the window's events, and who wakes it.
///
/// # Errors
/// The system has no windows.
pub(crate) fn events() -> Result<(EventLoop<Woken>, EventLoopProxy<Woken>), String> {
    let events = EventLoop::with_user_event().build();
    let events = events.map_err(|error| format!("no window: {error}"))?;
    let wakes = events.create_proxy();
    Ok((events, wakes))
}

/// Shows a window of this size, in lengths for the eye, until it is closed or `None` comes. `zoom`: how much larger than
/// the system's all in the view is; `away`: nobody sees it at first. The stage is as it was then.
///
/// # Errors
/// There is no window to be had.
pub(crate) fn live(
    windows: EventLoop<Woken>,
    events: &Receiver<Option<Event>>,
    size: (f64, f64),
    zoom: f64,
    away: bool,
    make: Make<'_>,
) -> Result<Stage, String> {
    let mut program = Program {
        make: Some(make),
        size,
        zoom,
        away,
        events,
        live: None,
        failed: None,
    };
    let ran = windows.run_app(&mut program);
    if let Some(failed) = program.failed {
        return Err(failed);
    }
    ran.map_err(|error| format!("the window: {error}"))?;
    let live = program.live.ok_or("the window did not come")?;
    // Its view may have a second to put away its things; nobody has to see that.
    live.main.window.set_visible(false);
    if let Some(own) = live.own {
        own.window.set_visible(false);
    }
    Ok(live.stage)
}

impl ApplicationHandler<Woken> for Program<'_> {
    fn resumed(&mut self, windows: &ActiveEventLoop) {
        let Some(make) = self.make.take() else { return };
        let (width, height) = self.size;
        let about = Shown::default_attributes()
            .with_title("Bramble")
            .with_visible(!self.away)
            .with_inner_size(winit::dpi::LogicalSize::new(width, height))
            .with_min_inner_size(winit::dpi::LogicalSize::new(200.0, 150.0));
        let window = match windows.create_window(about) {
            Ok(window) => Arc::new(window),
            Err(error) => {
                self.failed = Some(format!("no window: {error}"));
                return windows.exit();
            }
        };
        let around = Box::new(System::new(Arc::clone(&window)));
        let dark = window.theme() == Some(Theme::Dark);
        let scale = window.scale_factor() * self.zoom;
        let mut stage = make(around, window.inner_size(), scale, dark);
        if self.away {
            stage.goes_away();
        }
        self.live = Some(Live {
            stage,
            zoom: self.zoom,
            main: Pane::new(Which::Main, window),
            own: None,
            held: ModifiersState::empty(),
        });
    }

    fn user_event(&mut self, windows: &ActiveEventLoop, _: Woken) {
        let Some(live) = &mut self.live else { return };
        // One wakes for all that have come.
        while let Ok(event) = self.events.try_recv() {
            match event {
                Some(event) => live.stage.hear(event),
                None => return windows.exit(),
            }
        }
    }

    fn window_event(&mut self, windows: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(live) = &mut self.live else { return };
        let own = live.own.as_mut().filter(|own| own.window.id() == id);
        let own = match own {
            Some(own) => Some(own),
            None if live.main.window.id() == id => None,
            // Of one that is gone.
            None => return,
        };
        let is_own = own.is_some();
        match event {
            // The view's window goes with the view.
            WindowEvent::CloseRequested if is_own => live.stage.close(),
            WindowEvent::CloseRequested => {
                if live.stage.crossed() {
                    windows.exit();
                }
            }
            WindowEvent::ModifiersChanged(held) => live.held = held.state(),
            event => {
                own.unwrap_or(&mut live.main)
                    .takes(&mut live.stage, live.zoom, live.held, event)
            }
        }
    }

    fn about_to_wait(&mut self, windows: &ActiveEventLoop) {
        let Some(live) = &mut self.live else { return };
        live.stage.turn();
        live.owns(windows);
        if live.stage.is_ended() {
            return windows.exit();
        }
        windows.set_control_flow(match live.stage.due() {
            Some(due) => ControlFlow::WaitUntil(due),
            None => ControlFlow::Wait,
        });
    }
}

impl Live {
    /// Has a window for the view where the stage wants one, and none where not.
    fn owns(&mut self, windows: &ActiveEventLoop) {
        if self.stage.wants_own() == self.stage.has_own()
            && self.own.is_some() == self.stage.has_own()
        {
            return;
        }
        if let Some(own) = self.own.take() {
            own.window.set_visible(false);
        }
        if !self.stage.wants_own() {
            return self.stage.owns(None);
        }
        let about = Shown::default_attributes()
            .with_title("Bramble")
            .with_inner_size(winit::dpi::LogicalSize::new(900.0, 600.0))
            .with_min_inner_size(winit::dpi::LogicalSize::new(200.0, 150.0));
        // Where there is none to be had, the view stays unseen and its place in the first says how to bring it back.
        let Ok(window) = windows.create_window(about) else {
            return;
        };
        let window = Arc::new(window);
        let (size, scale) = (window.inner_size(), window.scale_factor() * self.zoom);
        let dark = window.theme() == Some(Theme::Dark);
        let is = setting(size.width.max(1), size.height.max(1), scale, dark);
        let around = Box::new(System::new(Arc::clone(&window)));
        self.own = Some(Pane::new(Which::Own, window));
        self.stage.owns(Some((around, is)));
    }
}

impl Pane {
    fn new(which: Which, window: Arc<Shown>) -> Self {
        Self {
            which,
            window,
            mouse: (0.0, 0.0),
            down: 0,
            fingers: BTreeMap::new(),
        }
    }

    fn takes(&mut self, stage: &mut Stage, zoom: f64, held: ModifiersState, event: WindowEvent) {
        let which = self.which;
        match event {
            // Of no size it is minimised: the picture keeps the one it had.
            WindowEvent::Resized(PhysicalSize {
                width: 0,
                height: _,
            })
            | WindowEvent::Resized(PhysicalSize {
                width: _,
                height: 0,
            }) => stage.shown(which, false),
            WindowEvent::Resized(size) => {
                self.sized(stage, zoom, size);
                stage.shown(which, true);
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                self.sized(stage, zoom, self.window.inner_size());
            }
            WindowEvent::ThemeChanged(theme) => stage.dark(theme == Theme::Dark),
            WindowEvent::Focused(on) => stage.focused(which, on),
            WindowEvent::DroppedFile(path) => {
                if let Err(error) = stage.dropped(&path) {
                    self.window.set_title(&error);
                }
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } => {
                let PhysicalKey::Code(code) = event.physical_key else {
                    return;
                };
                let press = match (event.state, event.repeat) {
                    (ElementState::Released, _) => Press::Up,
                    (_, true) => Press::Again,
                    (_, false) => Press::Down,
                };
                let held = Held {
                    shift: held.shift_key(),
                    control: held.control_key(),
                    alt: held.alt_key(),
                    command: held.super_key(),
                };
                stage.key(which, press, &place(code), event.text.as_deref(), held);
            }
            WindowEvent::Ime(Ime::Preedit(text, _)) => stage.compose(which, &text),
            WindowEvent::Ime(Ime::Commit(text)) => {
                stage.write(which, &text);
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.mouse = position.into();
                self.moves(stage, Deed::Move);
            }
            WindowEvent::CursorLeft { .. } if self.down == 0 => self.moves(stage, Deed::Gone),
            WindowEvent::MouseInput { state, button, .. } => {
                let button = match button {
                    MouseButton::Left => Button::Main,
                    MouseButton::Right => Button::Second,
                    MouseButton::Middle => Button::Middle,
                    _ => return,
                };
                let pressed = state == ElementState::Pressed;
                self.down = match pressed {
                    true => self.down + 1,
                    false => self.down.saturating_sub(1),
                };
                let deed = match pressed {
                    true => Deed::Down(button),
                    false => Deed::Up(button),
                };
                self.moves(stage, deed);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (right, down) = match delta {
                    MouseScrollDelta::LineDelta(right, down) => {
                        let notch = NOTCH * stage.setting(which).scale;
                        (f64::from(right) * notch, f64::from(down) * notch)
                    }
                    MouseScrollDelta::PixelDelta(by) => (by.x, by.y),
                };
                let (x, y) = self.mouse;
                // The system says how what is under it moves, the view what is seen of it.
                let (right, down) = (-right, -down);
                stage.scroll(which, Scroll { x, y, right, down });
            }
            WindowEvent::Touch(touch) => {
                let free = (MOUSE + 1..).find(|id| !self.fingers.values().any(|has| has == id));
                let id = *self.fingers.entry(touch.id).or_insert(free.unwrap_or(1));
                let deed = match touch.phase {
                    TouchPhase::Started => Deed::Down(Button::Main),
                    TouchPhase::Moved => Deed::Move,
                    TouchPhase::Ended => Deed::Up(Button::Main),
                    TouchPhase::Cancelled => Deed::Gone,
                };
                if matches!(deed, Deed::Up(_) | Deed::Gone) {
                    self.fingers.remove(&touch.id);
                }
                let at = touch.location.into();
                stage.point(which, id, Tool::Finger, deed, at);
            }
            _ => {}
        }
    }

    fn sized(&self, stage: &mut Stage, zoom: f64, size: PhysicalSize<u32>) {
        let scale = self.window.scale_factor() * zoom;
        stage.sized(self.which, size.width, size.height, scale);
    }

    fn moves(&self, stage: &mut Stage, deed: Deed) {
        stage.point(self.which, MOUSE, Tool::Mouse, deed, self.mouse);
    }
}

/// A key's name in the W3C's table. `winit` has the same names, but for the keys with the system's mark.
fn place(code: KeyCode) -> String {
    match code {
        KeyCode::SuperLeft => "MetaLeft".to_owned(),
        KeyCode::SuperRight => "MetaRight".to_owned(),
        code => format!("{code:?}"),
    }
}
