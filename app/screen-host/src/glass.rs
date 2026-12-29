//! One window for a program and the view in it: what the program draws around the view, its pixels made by the
//! processor, and the view's pictures in the place the program gives them.
//!
//! A window's surface is of one device at a time, and a view brings its own. So the surface goes from the program's device
//! to the view's with the view's first picture, and back at its end; before and after that the window goes on.

use crate::end::End;
use crate::gpu::{FORMAT, Gpu, Own};
use crate::lay::{Pixels, copy, pixels, queue_of};
use crate::picture::{Form, Next, Surface, Window};
use std::ops::Range;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use wasi_webgpu_wasmtime::reexports::wgpu_core::id::{DeviceId, QueueId, TextureId};
use wasi_webgpu_wasmtime::reexports::wgpu_types as wgt;

/// A part of a window, in its pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Spot {
    /// How far its left edge is from the window's.
    pub x: u32,
    /// How far its top is from the window's.
    pub y: u32,
    /// Its size.
    pub width: u32,
    /// Its size.
    pub height: u32,
}

/// What a window shows, for the program and for the view, each on its own thread. A clone is the same.
#[derive(Clone)]
pub struct Glass {
    pane: Arc<Mutex<Pane>>,
    own: Own,
}

struct Pane {
    gpu: Gpu,
    own: Own,
    window: Option<Arc<dyn Window>>,
    width: u32,
    height: u32,
    /// What the program drew, row on row, as the GPU has it; and whether it drew anything.
    drawn: Vec<u8>,
    draws: bool,
    /// Where the view's pictures are to be.
    spot: Option<Spot>,
    /// Where the program's own pixels are over those pictures all the same.
    over: Vec<Spot>,
    /// There is a view, whose pictures are like this, and its last one. That is there until the view says so.
    picture: Option<(Option<TextureId>, Form)>,
    on: Option<On>,
}

/// What there is of it on a device.
struct On {
    gpu: Gpu,
    device: DeviceId,
    queue: QueueId,
    /// The program's pixels, and the rows that are not right there.
    paper: TextureId,
    size: (u32, u32),
    stale: Range<u32>,
    surface: Option<Surface>,
    /// The next picture of the surface, where its turn was waited for.
    next: Option<TextureId>,
}

impl Glass {
    pub(crate) fn new(gpu: &Gpu, window: Option<Arc<dyn Window>>) -> Self {
        let own = Own::new(gpu);
        let pane = Pane {
            gpu: gpu.clone(),
            own: own.clone(),
            window,
            width: 0,
            height: 0,
            drawn: Vec::new(),
            draws: false,
            spot: None,
            over: Vec::new(),
            picture: None,
            on: None,
        };
        Self {
            pane: Arc::new(Mutex::new(pane)),
            own,
        }
    }

    fn pane(&self) -> MutexGuard<'_, Pane> {
        self.pane.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The program is going to draw on it, and has what that needs made meanwhile, on a thread of its own: it takes some
    /// tenths of a second.
    pub fn warm(&self) {
        let own = self.own.clone();
        std::thread::spawn(move || own.get());
    }

    /// The window is of this size now, and black until it is drawn on.
    pub fn sized(&self, width: u32, height: u32) {
        let mut pane = self.pane();
        if (pane.width, pane.height) != (width, height) {
            (pane.width, pane.height) = (width, height);
            pane.drawn = [0, 0, 0, 255].repeat(width as usize * height as usize);
            pane.stale(0..height);
        }
    }

    /// The program drew these rows: `row` gives one, red, green, blue and alpha for each pixel. Seen with the next
    /// [`Glass::show`], or the view's next picture.
    pub fn draw<'a>(&self, rows: Range<u32>, row: impl Fn(u32) -> &'a [u8]) {
        let mut pane = self.pane();
        pane.draws = true;
        let rows = rows.start..rows.end.min(pane.height);
        let line = pane.width as usize * 4;
        for y in rows.clone() {
            let at = y as usize * line;
            let from = row(y).as_chunks::<4>().0;
            let to = pane.drawn[at..at + line].as_chunks_mut::<4>().0;
            for (to, &[red, green, blue, alpha]) in to.iter_mut().zip(from) {
                *to = match FORMAT {
                    wgt::TextureFormat::Bgra8Unorm => [blue, green, red, alpha],
                    _ => [red, green, blue, alpha],
                };
            }
        }
        pane.stale(rows);
    }

    /// The view's pictures are here from now on, or nowhere; and what the program draws in the parts `over` lies over
    /// them.
    pub fn place(&self, spot: Option<Spot>, over: &[Spot]) {
        let mut pane = self.pane();
        pane.spot = spot;
        pane.over = over.to_vec();
    }

    /// Shows all of it as it is now. Waits for the display's turn, where the window has its turns.
    ///
    /// # Errors
    /// The window takes no pictures.
    pub fn show(&self) -> Result<(), End> {
        self.pane().show()
    }

    /// All of it as it is now; none if there is no GPU, or nothing to see.
    pub fn read(&self) -> Option<Pixels> {
        self.pane().read()
    }

    pub(crate) fn is(&self, other: &Glass) -> bool {
        Arc::ptr_eq(&self.pane, &other.pane)
    }

    /// Nobody else has it.
    pub(crate) fn is_alone(&self) -> bool {
        Arc::strong_count(&self.pane) == 1
    }

    pub(crate) fn has_window(&self) -> bool {
        self.pane().window.is_some()
    }

    // The view's part, on its thread.

    /// Waits for the display's turn, if the window is with this device already.
    pub(crate) fn turn(&self, device: DeviceId) -> Result<bool, End> {
        let mut pane = self.pane();
        if pane.on.as_ref().is_some_and(|on| on.device == device) {
            return Ok(matches!(pane.next()?, Turn::Here(_) | Turn::None));
        }
        Ok(true)
    }

    /// The view drew this, and it stays until another is brought.
    pub(crate) fn brought(&self, texture: TextureId, form: Form) -> Result<(), End> {
        let mut pane = self.pane();
        pane.picture = Some((Some(texture), form));
        pane.show()
    }

    /// The view is there still and its pictures go elsewhere. What the program draws stays on the view's device: a
    /// driver was seen to let no other have the window while that one is there.
    pub(crate) fn away(&self) {
        if let Some((picture, _)) = &mut self.pane().picture {
            *picture = None;
        }
    }

    /// The view, or its device, is about to go.
    pub(crate) fn left(&self) {
        // What takes a while is done before anybody has to wait.
        let draws = self.pane().draws;
        let _own = draws.then(|| self.own.get());
        let mut pane = self.pane();
        if pane.picture.take().is_some() {
            pane.on = None;
            // One that shows nothing now shows it when it is drawn on again.
            let _ = pane.show();
        }
    }
}

enum Turn {
    Here(TextureId),
    /// Nobody sees it.
    None,
    Later,
}

impl Pane {
    fn stale(&mut self, rows: Range<u32>) {
        if let Some(on) = &mut self.on {
            on.stale = match on.stale.is_empty() {
                true => rows,
                false => on.stale.start.min(rows.start)..on.stale.end.max(rows.end),
            };
        }
    }

    /// The device it is to be on, and what pictures are like there.
    fn form(&self) -> Option<(Form, QueueId)> {
        if self.width == 0 || self.height == 0 {
            return None;
        }
        let (device, queue, format) = match &self.picture {
            Some((_, form)) => (form.device, queue_of(form.device), form.format),
            None if !self.draws => return None,
            None => {
                let (device, queue) = self.own.get()?;
                (device, queue, FORMAT)
            }
        };
        let (width, height) = (self.width, self.height);
        let form = Form {
            device,
            width,
            height,
            format,
        };
        Some((form, queue))
    }

    /// Has it on the device it is to be on, with all that was drawn. Whether it is.
    fn settle(&mut self, form: Form, queue: QueueId) -> Result<bool, End> {
        let global = Arc::clone(&self.gpu.global);
        if self.on.as_ref().is_none_or(|on| on.device != form.device) {
            // The surface of the one before goes first: a window has one at a time. The program's device goes with it: a
            // driver was seen to let no other have the window while the one is there.
            self.on = None;
            if self.picture.is_some() {
                self.own.drop();
            }
            let surface = self
                .window
                .clone()
                .map(|window| Surface::for_use(&self.gpu, window, wgt::TextureUsages::COPY_DST));
            self.on = Some(On {
                gpu: self.gpu.clone(),
                device: form.device,
                queue,
                paper: form.make(&global, PAPER)?,
                size: (form.width, form.height),
                stale: 0..form.height,
                surface: surface.transpose()?,
                next: None,
            });
        }
        let on = self.on.as_mut().expect("it was just made");
        if on.size != (form.width, form.height) {
            global.texture_drop(on.paper);
            on.paper = form.make(&global, PAPER)?;
            on.size = (form.width, form.height);
            on.stale = 0..form.height;
        }
        let rows = std::mem::take(&mut on.stale);
        if rows.is_empty() {
            return Ok(true);
        }
        let line = form.width * 4;
        let from = rows.start as usize * line as usize;
        let to = wgt::TexelCopyTextureInfo {
            texture: on.paper,
            mip_level: 0,
            origin: wgt::Origin3d {
                x: 0,
                y: rows.start,
                z: 0,
            },
            aspect: wgt::TextureAspect::All,
        };
        let layout = wgt::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(line),
            rows_per_image: None,
        };
        let size = wgt::Extent3d {
            width: form.width,
            height: rows.end - rows.start,
            depth_or_array_layers: 1,
        };
        let sent = global.queue_write_texture(on.queue, &to, &self.drawn[from..], &layout, &size);
        if sent.is_err() {
            // Its device is lost.
            self.lose();
        }
        Ok(sent.is_ok())
    }

    /// Nothing more of a device that is lost; the program's own is made anew.
    fn lose(&mut self) {
        self.on = None;
        if self.picture.is_none() {
            self.own.drop();
        }
    }

    fn next(&mut self) -> Result<Turn, End> {
        let Some((form, _)) = self.form() else {
            return Ok(Turn::None);
        };
        let Some(on) = &mut self.on else {
            return Ok(Turn::Later);
        };
        let Some(surface) = &mut on.surface else {
            return Ok(Turn::None);
        };
        // One that was waited for before the window had another size is of no use.
        if let Some(next) = on.next.take_if(|_| surface.form() == Some(form)) {
            on.next = Some(next);
            return Ok(Turn::Here(next));
        }
        if let Some(old) = on.next.take() {
            surface.discard(old);
        }
        Ok(match surface.next(form)? {
            Next::Here(next) => {
                on.next = Some(next);
                Turn::Here(next)
            }
            Next::Later => Turn::Later,
            Next::Lost => {
                self.lose();
                Turn::Later
            }
        })
    }

    fn show(&mut self) -> Result<(), End> {
        if self.window.is_none() {
            return Ok(());
        }
        let Some((form, queue)) = self.form() else {
            return Ok(());
        };
        if !self.settle(form, queue)? {
            return Ok(());
        }
        let Turn::Here(to) = self.next()? else {
            return Ok(());
        };
        self.lay(form, to);
        let on = self.on.as_mut().expect("it is settled");
        on.next = None;
        let surface = on.surface.as_mut().expect("there is a window");
        let shown = surface.show();
        self.gpu.global.texture_drop(to);
        shown
    }

    /// Puts the two together.
    fn lay(&self, form: Form, to: TextureId) -> bool {
        let on = self.on.as_ref().expect("it is settled");
        let all = Spot {
            x: 0,
            y: 0,
            width: form.width,
            height: form.height,
        };
        let mut parts = vec![(on.paper, (0, 0), all)];
        if let (Some((Some(picture), of)), Some(spot)) = (self.picture, self.spot) {
            let within = Spot {
                width: spot
                    .width
                    .min(of.width)
                    .min(form.width.saturating_sub(spot.x)),
                height: spot
                    .height
                    .min(of.height)
                    .min(form.height.saturating_sub(spot.y)),
                ..spot
            };
            if within.width > 0 && within.height > 0 {
                parts.push((picture, (0, 0), within));
            }
            let inside = |over: &&Spot| {
                over.x + over.width <= form.width && over.y + over.height <= form.height
            };
            let over = self.over.iter().filter(inside);
            parts.extend(over.map(|over| (on.paper, (over.x, over.y), *over)));
        }
        copy(&self.gpu.global, (on.device, on.queue), &parts, to)
    }

    fn read(&mut self) -> Option<Pixels> {
        let (form, queue) = self.form()?;
        if !self.settle(form, queue).ok()? {
            return None;
        }
        let global = &self.gpu.global;
        let usage = wgt::TextureUsages::COPY_DST | wgt::TextureUsages::COPY_SRC;
        let texture = form.make(global, usage).ok()?;
        let laid = self.lay(form, texture);
        let pixels = pixels(global, form, queue, texture).filter(|_| laid);
        global.texture_drop(texture);
        pixels
    }
}

/// What the program's pixels are used for on a device.
const PAPER: wgt::TextureUsages = wgt::TextureUsages::COPY_DST.union(wgt::TextureUsages::COPY_SRC);

impl Drop for Pane {
    fn drop(&mut self) {
        self.on = None;
        self.own.drop();
    }
}

impl Drop for On {
    fn drop(&mut self) {
        if let (Some(next), Some(surface)) = (self.next.take(), &mut self.surface) {
            surface.discard(next);
        }
        self.gpu.global.texture_drop(self.paper);
    }
}
