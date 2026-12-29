//! What Windows alone has, by its own calls: the console, the clock on the wall, the browser, the picking of a file, the icon
//! by the clock and the start with the computer.
#![allow(unsafe_code)]

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::mpsc::sync_channel;

use windows::Win32::Foundation::{
    ERROR_CANCELLED, ERROR_FILE_NOT_FOUND, HWND, LPARAM, LRESULT, POINT, WIN32_ERROR, WPARAM,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize,
};
use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
use windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOS_DONTADDTORECENT, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FileOpenDialog, FileSaveDialog,
    IFileDialog, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
    SIGDN_FILESYSPATH, Shell_NotifyIconW, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIcon, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon,
    DestroyMenu, DispatchMessageW, GetCursorPos, GetMessageW, HICON, HMENU, MF_STRING,
    PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SW_SHOWNORMAL,
    SetForegroundWindow, TPM_NONOTIFY, TPM_RETURNCMD, TrackPopupMenu, WINDOW_EX_STYLE, WM_APP,
    WM_CLOSE, WM_DESTROY, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WNDCLASSW, WS_POPUP,
};
use windows::core::{HSTRING, PCWSTR, w};

use crate::hands::{Choice, Pick};

/// A program with windows is given no console. Where it was started from one, it writes there all the same.
pub(crate) fn console() {
    // SAFETY: it takes a number and nothing of ours. Where there is none to be had it does nothing.
    let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}

/// How many seconds the clock on the wall is ahead of UTC, now.
pub(crate) fn east() -> i64 {
    let mut zone = TIME_ZONE_INFORMATION::default();
    // SAFETY: it writes the one value it is given, which is ours, of its own type and outlives the call.
    let now = unsafe { GetTimeZoneInformation(&raw mut zone) };
    let more = match now {
        1 => zone.StandardBias,
        2 => zone.DaylightBias,
        _ => 0,
    };
    -60 * i64::from(zone.Bias.saturating_add(more))
}

/// Has the owner's browser show this page, whose address the caller has looked at (`hands::is_page`).
pub(crate) fn browse(page: &str) -> Result<(), String> {
    let page = HSTRING::from(page);
    // SAFETY: the two texts end with a zero and outlive the call; the other three may be none, as they are.
    let did = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &page,
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    // What it gives is no handle but a number, of which those above 32 are well.
    match did.0 as usize {
        0..=32 => Err("No browser was opened".to_owned()),
        _ => Ok(()),
    }
}

/// Asks the owner for a file, over the window they are at, and has `then` hear of it on another thread: nothing where
/// they picked none. It is called on the thread of that window, which goes on meanwhile.
pub(crate) fn pick(
    what: Pick,
    then: impl FnOnce(Result<Option<PathBuf>, String>) + Send + 'static,
) {
    // SAFETY: it takes nothing. What it gives is a number that stands for the window; one that is gone by the time it is
    // used is refused by the dialog.
    let over = unsafe { GetActiveWindow() }.0 as usize;
    std::thread::spawn(move || {
        // SAFETY: it is this thread's first call of COM, and its end is below, after all that was made in between is gone.
        let began = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let picked = began.ok().and_then(|()| asks(what, HWND(over as _)));
        if began.is_ok() {
            // SAFETY: the one end of the one beginning above that was well.
            unsafe { CoUninitialize() };
        }
        then(picked.map_err(|error| format!("No file could be picked: {}", error.message())));
    });
}

fn asks(what: Pick, over: HWND) -> windows::core::Result<Option<PathBuf>> {
    let (name, files) = match what {
        Pick::Key | Pick::KeyCopy => (w!("A Bramble key"), w!("*.key;*.txt")),
        Pick::App => (w!("An app"), w!("*.wasm")),
    };
    let kinds = [(name, files), (w!("All files"), w!("*.*"))];
    let kinds = kinds.map(|(name, files)| COMDLG_FILTERSPEC {
        pszName: name,
        pszSpec: files,
    });
    let class = match what {
        Pick::Key | Pick::App => &FileOpenDialog,
        Pick::KeyCopy => &FileSaveDialog,
    };
    // SAFETY: COM was begun on this thread. Every text is a constant that ends with a zero; the kinds outlive the dialog,
    // which is gone at the end of this function; `over` is a window's number or none. The path the last call gives is
    // COM's own text, read while it stands and given back once, by the call that is for it.
    unsafe {
        let dialog: IFileDialog = CoCreateInstance(class, None, CLSCTX_INPROC_SERVER)?;
        let options = dialog.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_DONTADDTORECENT;
        dialog.SetFileTypes(&kinds)?;
        match what {
            Pick::Key | Pick::App => {
                dialog.SetOptions(options | FOS_FILEMUSTEXIST)?;
                dialog.SetTitle(match what {
                    Pick::App => w!("Add an app"),
                    _ => w!("Your Bramble key"),
                })?;
            }
            Pick::KeyCopy => {
                dialog.SetOptions(options)?;
                dialog.SetTitle(w!("Save a copy of your key"))?;
                dialog.SetDefaultExtension(w!("key"))?;
                dialog.SetFileName(w!("bramble.key"))?;
            }
        }
        match dialog.Show((!over.is_invalid()).then_some(over)) {
            Err(error) if error.code() == ERROR_CANCELLED.to_hresult() => return Ok(None),
            shown => shown?,
        }
        let path = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let text = path.to_string();
        CoTaskMemFree(Some(path.0 as _));
        Ok(Some(PathBuf::from(text?)))
    }
}

/// Where Windows keeps, for this person alone, what starts when they come.
const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
/// What is this program's there.
const OURS: PCWSTR = w!("Bramble");

/// What starts with the computer in this program's name; none where nothing does.
pub(crate) fn starts() -> Option<String> {
    // Longer than any path that Windows starts something by.
    let mut text = [0_u16; 2048];
    let mut bytes = size_of_val(&text) as u32;
    // SAFETY: the names are constants that end with a zero. It writes at most `bytes` bytes into `text`, which has as many,
    // and how many they were into `bytes`; both are ours and outlive the call.
    let read = unsafe {
        let (to, long) = (text.as_mut_ptr().cast(), &raw mut bytes);
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN,
            OURS,
            RRF_RT_REG_SZ,
            None,
            Some(to),
            Some(long),
        )
    };
    let text = text.split(|one| *one == 0).next()?;
    read.is_ok().then(|| String::from_utf16_lossy(text))
}

/// Has this start with the computer, or nothing in this program's name.
pub(crate) fn starts_with(what: Option<&str>) -> Result<(), String> {
    let did = match what {
        Some(what) => {
            let text: Vec<u16> = what.encode_utf16().chain([0]).collect();
            let (from, long) = (text.as_ptr().cast(), size_of_val(&*text) as u32);
            // SAFETY: the names are constants that end with a zero; it reads `long` bytes of `text`, which has as many and
            // outlives the call.
            unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, RUN, OURS, REG_SZ.0, Some(from), long) }
        }
        // SAFETY: the names are constants that end with a zero.
        None => match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, OURS) } {
            ERROR_FILE_NOT_FOUND => WIN32_ERROR(0),
            did => did,
        },
    };
    let why = |error: windows::core::Error| format!("Windows did not take it: {}", error.message());
    did.ok().map_err(why)
}

/// What the icon tells its window by, and its number there.
const TOLD: u32 = WM_APP + 1;
const ICON: u32 = 1;

/// The program's icon by the clock, there until this is dropped.
pub(crate) struct Tray {
    /// The number that stands for the window that hears of it.
    window: usize,
}

/// What the icon's thread has.
struct Told {
    chosen: Box<dyn Fn(Choice)>,
    icon: HICON,
    /// What Windows sends to all when its bar came anew: every icon is gone from it then.
    anew: u32,
}

thread_local! {
    static HAS: RefCell<Option<Told>> = const { RefCell::new(None) };
}

impl Tray {
    /// Shows it, `side` pixels wide and high, as red, green, blue and how much there is of it; `chosen` is called on a thread
    /// of its own. None where Windows has no more windows.
    pub(crate) fn show(
        pixels: Vec<u8>,
        side: i32,
        chosen: impl Fn(Choice) + Send + 'static,
    ) -> Option<Self> {
        let (tell, told) = sync_channel(1);
        std::thread::spawn(move || {
            let window = hears(&pixels, side, Box::new(chosen));
            let _ = tell.send(window.map(|window| window.0 as usize));
            let mut message = Default::default();
            // SAFETY: it writes the one message, which is ours; it is given on as it came. It ends when the window is gone.
            while window.is_some() && unsafe { GetMessageW(&raw mut message, None, 0, 0) }.0 > 0 {
                // SAFETY: as above.
                unsafe { DispatchMessageW(&raw const message) };
            }
        });
        let window = told.recv().ok().flatten()?;
        Some(Self { window })
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        // SAFETY: it is sent to the window by its number and waits for nothing; the window is the icon's thread's, which ends it
        // for this alone.
        let _ =
            unsafe { PostMessageW(Some(HWND(self.window as _)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }
}

/// Makes the window that hears of the icon, which nobody sees, and the icon. On the thread that will take its messages.
fn hears(pixels: &[u8], side: i32, chosen: Box<dyn Fn(Choice)>) -> Option<HWND> {
    // Windows has blue first, and beside the colours a bit for each pixel, whose rows are of whole pairs of bytes: where
    // there is a fourth byte it is not looked at.
    let colours: Vec<u8> = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[2], p[1], p[0], p[3]])
        .collect();
    let bits = vec![0_u8; (side as usize).div_ceil(16) * 2 * side as usize];
    assert_eq!(colours.len(), side as usize * side as usize * 4);
    let class = w!("Bramble by the clock");
    // SAFETY: the texts are constants that end with a zero. The class is copied by the call, and its function is there for as
    // long as the program; a second time it is refused, and the first is as good. The icon is made of as many bytes as it has
    // pixels, by the lines above. The window is this thread's, which takes its messages.
    unsafe {
        let program = GetModuleHandleW(None).ok()?.into();
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(told),
            hInstance: program,
            lpszClassName: class,
            ..Default::default()
        });
        let icon = CreateIcon(
            Some(program),
            side,
            side,
            1,
            32,
            bits.as_ptr(),
            colours.as_ptr(),
        );
        let (icon, anew) = (icon.ok()?, RegisterWindowMessageW(w!("TaskbarCreated")));
        HAS.set(Some(Told { chosen, icon, anew }));
        // Not one for messages alone: that does not hear what is sent to all.
        let ex = WINDOW_EX_STYLE(0);
        let window = CreateWindowExW(
            ex,
            class,
            class,
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(program),
            None,
        );
        let window = window.ok()?;
        // When the computer starts there may be no bar as yet: it is shown there when that comes.
        shows(window, icon);
        Some(window)
    }
}

/// Puts the icon there.
fn shows(window: HWND, icon: HICON) {
    let mut data = icon_of(window);
    data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    data.uCallbackMessage = TOLD;
    data.hIcon = icon;
    for (to, from) in data.szTip.iter_mut().zip("Bramble".encode_utf16()) {
        *to = from;
    }
    if cfg!(test) {
        // A check shows nothing.
        return;
    }
    // SAFETY: it reads the one value, which says its own size and outlives the call.
    let _ = unsafe { Shell_NotifyIconW(NIM_ADD, &raw const data) };
}

fn icon_of(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: ICON,
        ..Default::default()
    }
}

/// What the icon's window is told, on its thread.
extern "system" fn told(window: HWND, what: u32, one: WPARAM, other: LPARAM) -> LRESULT {
    let icon = HAS.with_borrow(|has| has.as_ref().map(|told| (told.icon, told.anew)));
    let choice = match (what, other.0 as u32) {
        (TOLD, WM_LBUTTONUP) => Some(Choice::Open),
        (TOLD, WM_RBUTTONUP) => asks_there(window),
        (WM_DESTROY, _) => {
            // SAFETY: it reads the one value, as above; the icon was made by `hears`, and nobody has it after this.
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &icon_of(window));
                let _ = icon.map(|(icon, _)| DestroyIcon(icon));
                PostQuitMessage(0);
            }
            HAS.set(None);
            None
        }
        _ if icon.is_some_and(|(_, anew)| anew == what) => {
            if let Some((icon, _)) = icon {
                shows(window, icon);
            }
            None
        }
        // SAFETY: what came is given on as it came. Of `WM_CLOSE` it ends the window.
        _ => return unsafe { DefWindowProcW(window, what, one, other) },
    };
    if let Some(choice) = choice {
        HAS.with_borrow(|has| has.iter().for_each(|told| (told.chosen)(choice)));
    }
    LRESULT(0)
}

/// Asks at the icon what is to be done, by a menu, and waits for the answer.
fn asks_there(window: HWND) -> Option<Choice> {
    // SAFETY: the texts are constants that end with a zero; `at` is ours and outlives the call; the menu is made here and is
    // gone at the end. The window is made the first one so that the menu goes when somebody presses beside it, and is sent
    // nothing at all afterwards, both as Windows' own words on `TrackPopupMenu` have it.
    unsafe {
        let menu: HMENU = CreatePopupMenu().ok()?;
        for (n, choice) in Choice::ALL.iter().enumerate() {
            let _ = AppendMenuW(menu, MF_STRING, n + 1, &HSTRING::from(choice.word()));
        }
        let mut at = POINT::default();
        let _ = GetCursorPos(&raw mut at);
        let _ = SetForegroundWindow(window);
        let how = TPM_RETURNCMD | TPM_NONOTIFY;
        let picked = TrackPopupMenu(menu, how, at.x, at.y, None, window, None).0 as usize;
        let _ = PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        Choice::ALL.get(picked.wrapping_sub(1)).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// All but the icon itself, and the menu, which waits for a person.
    #[test]
    fn what_is_chosen_at_the_icon_is_heard_until_it_is_gone() {
        let (tell, told) = std::sync::mpsc::channel();
        let pixels = screens::icon(32);
        let tray = Tray::show(pixels, 32, move |choice| tell.send(choice).unwrap());
        let tray = tray.unwrap();
        let window = tray.window;
        // SAFETY: as in `Tray::drop`: a message to a window by its number, or to none.
        let press = || unsafe {
            let press = LPARAM(WM_LBUTTONUP as isize);
            PostMessageW(Some(HWND(window as _)), TOLD, WPARAM(0), press)
        };
        press().unwrap();
        let soon = Duration::from_secs(5);
        assert_eq!(told.recv_timeout(soon), Ok(Choice::Open));
        drop(tray);
        let until = Instant::now() + soon;
        while press().is_ok() {
            assert!(Instant::now() < until, "its window stays");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
