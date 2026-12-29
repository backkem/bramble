//! One window for a program and a view: the surface goes from the one's device to the other's and back.

#![allow(clippy::unwrap_used)]

#[allow(dead_code)]
mod rounds;

use bramble_screen_host::{
    Edges, Glass, Host, Pixels, Setting, Spot, Trial, View, Window, Word, config,
};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

const SIZE: (u32, u32) = (640, 400);
const SPOT: Spot = Spot {
    x: 120,
    y: 60,
    width: 400,
    height: 300,
};
/// Of the program, over the picture.
const OVER: Spot = Spot {
    x: 300,
    y: 70,
    width: 40,
    height: 20,
};
const RED: [u8; 4] = [200, 10, 20, 255];

fn setting() -> Setting {
    let covered = Edges {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    Setting {
        width: SPOT.width,
        height: SPOT.height,
        scale: 1.0,
        covered,
        shown: true,
        focused: true,
        dark: false,
        calm: false,
    }
}

fn opens(host: &Host, glass: &Glass) -> (View, Receiver<Word>) {
    let probe = rounds::staged("test/bramble-screen-probe.wasm");
    let probe = host.compile(&probe).unwrap();
    let (say, said) = channel();
    let hear = move |word| drop(say.send(word));
    let glass = Some(glass.clone());
    let view = host.try_out_on(&probe, setting(), Trial::default(), glass, None, hear);
    (view.unwrap(), said)
}

/// Gives frames until one is drawn.
fn draws(view: &View, said: &Receiver<Word>) {
    loop {
        match said.recv_timeout(Duration::from_secs(10)).unwrap() {
            Word::Frame => view.frame(0),
            Word::Drawn(_) => return,
            Word::Ended(end) => panic!("{end:?}"),
            _ => {}
        }
    }
}

fn at(pixels: &Pixels, x: u32, y: u32) -> [u8; 4] {
    let at = ((y * pixels.width + x) * 4) as usize;
    pixels.bytes[at..at + 4].try_into().unwrap()
}

/// The program's part is drawn, the view's comes into its place and goes again, and what is shown is both.
fn both(window: Option<Arc<dyn Window>>, own: Option<Arc<dyn Window>>) {
    let host = Host::new(&config()).unwrap();
    let glass = host.glass(window);
    glass.warm();
    glass.sized(SIZE.0, SIZE.1);
    let red = RED.repeat(SIZE.0 as usize);
    glass.draw(0..SIZE.1, |_| &red);
    glass.show().unwrap();
    let alone = glass.read().unwrap();
    assert!(alone.bytes.as_chunks::<4>().0.iter().all(|one| *one == RED));

    for _ in 0..3 {
        let (view, said) = opens(&host, &glass);
        // It goes on being drawn on while the view is on its way.
        glass.show().unwrap();
        glass.place(Some(SPOT), &[OVER]);
        let began = Instant::now();
        draws(&view, &said);
        println!("with the first picture after {:?}", began.elapsed());
        let picture = view.read().unwrap();
        let all = glass.read().unwrap();
        for (x, y) in [(0, 0), (399, 299), (200, 150), (3, 250)] {
            assert_eq!(at(&all, SPOT.x + x, SPOT.y + y), at(&picture, x, y));
        }
        assert_ne!(at(&picture, 200, 150), RED);
        assert_eq!(at(&all, OVER.x, OVER.y), RED);
        assert_eq!(at(&all, OVER.x + 39, OVER.y + 19), RED);
        for (x, y) in [(0, 0), (119, 60), (120, 59), (520, 360), (639, 399)] {
            assert_eq!(at(&all, x, y), RED);
        }
        // The program draws while the view does not.
        let blue = [0, 0, 250, 255].repeat(SIZE.0 as usize);
        glass.draw(10..20, |_| &blue);
        let began = Instant::now();
        glass.show().unwrap();
        println!("shown on the view's device in {:?}", began.elapsed());
        assert_eq!(at(&glass.read().unwrap(), 5, 15), [0, 0, 250, 255]);
        glass.draw(10..20, |_| &red);

        // Its pictures go elsewhere, and what the program draws stays; then they are back.
        let other = host.glass(own.clone());
        other.sized(SPOT.width, SPOT.height);
        let all_of_it = Spot { x: 0, y: 0, ..SPOT };
        other.place(Some(all_of_it), &[]);
        glass.place(None, &[]);
        view.show_at(other.clone());
        view.look(Duration::from_secs(5)).unwrap();
        glass.show().unwrap();
        assert_eq!(glass.read().unwrap(), alone);
        assert_eq!(other.read().unwrap(), picture);
        drop(other);
        glass.place(Some(SPOT), &[OVER]);
        view.show_at(glass.clone());
        view.look(Duration::from_secs(5)).unwrap();
        assert_eq!(glass.read().unwrap(), all);

        let began = Instant::now();
        view.close();
        while !view.is_gone() {
            std::thread::sleep(Duration::from_millis(1));
        }
        println!("back after {:?}", began.elapsed());
        glass.place(None, &[]);
        glass.show().unwrap();
        assert_eq!(glass.read().unwrap(), alone);
    }
}

#[test]
fn a_view_is_laid_into_what_the_program_draws() {
    both(None, None);
}

#[test]
#[cfg(windows)]
fn a_windows_surface_goes_to_the_view_and_back() {
    use winit::platform::windows::EventLoopBuilderExtWindows as _;
    use winit::raw_window_handle::{
        DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawWindowHandle,
        Win32WindowHandle, WindowHandle,
    };
    struct Handed(Win32WindowHandle);
    // SAFETY: a number, and the window outlives all that has it.
    #[allow(unsafe_code)]
    unsafe impl Send for Handed {}
    // SAFETY: as above.
    #[allow(unsafe_code)]
    unsafe impl Sync for Handed {}
    impl HasWindowHandle for Handed {
        #[allow(unsafe_code)]
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            // SAFETY: as above.
            Ok(unsafe { WindowHandle::borrow_raw(self.0.into()) })
        }
    }
    impl HasDisplayHandle for Handed {
        fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
            Ok(DisplayHandle::windows())
        }
    }
    let events = winit::event_loop::EventLoop::builder()
        .with_any_thread(true)
        .build()
        .unwrap();
    // One that is never on the screen.
    let about = winit::window::Window::default_attributes()
        .with_visible(false)
        .with_inner_size(winit::dpi::PhysicalSize::new(SIZE.0, SIZE.1));
    #[allow(deprecated)]
    let windows = [(); 2].map(|()| events.create_window(about.clone()).unwrap());
    let [main, own] = windows.each_ref().map(|window| {
        let RawWindowHandle::Win32(handle) = window.window_handle().unwrap().as_raw() else {
            panic!("a window of Windows");
        };
        Some(Arc::new(Handed(handle)) as Arc<dyn Window>)
    });
    both(main, own);
}
