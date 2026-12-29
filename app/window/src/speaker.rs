//! The speaker of a PC with Windows, by its WASAPI: the sound goes to whatever the person has as their default device,
//! mixed with every other program's. The microphone is not opened here: for a program outside its store Windows has no
//! question to ask, and this one has none of its own yet.
//!
//! The unsafe code here is calls of the system's interfaces.

use bramble_screen_host::{Audio, Ear, Mouth, NoMicrophone, NoSpeaker};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::sync_channel;
use std::thread;
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Media::Audio::{
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, IAudioClient,
    IAudioRenderClient, IMMDeviceEnumerator, MMDeviceEnumerator, WAVEFORMATEX, eConsole, eRender,
};
use windows::Win32::Media::Multimedia::WAVE_FORMAT_IEEE_FLOAT;
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::core::Result;

/// This PC's speaker.
pub(crate) struct Speaker;

/// How much of the sound the system holds at the least, in its hundreds of nanoseconds.
const HELD: i64 = 200_000;
/// How long a device that says nothing is waited for before it is looked at again.
const LATE: u32 = 200;
/// How long after a device was lost another is looked for.
const AGAIN: Duration = Duration::from_millis(500);

/// Open until this is dropped.
struct Opened(Arc<AtomicBool>);

impl Drop for Opened {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl Audio for Speaker {
    fn speaker(
        &self,
        rate: u32,
        channels: u8,
        mut mouth: Mouth,
    ) -> std::result::Result<Box<dyn Send>, NoSpeaker> {
        let on = Arc::new(AtomicBool::new(true));
        let goes = Arc::clone(&on);
        let (tell, told) = sync_channel(1);
        // The system's objects stay on the thread that made them.
        let plays = thread::Builder::new().name("bramble-speaker".into());
        let plays = plays.spawn(move || {
            let Ok(_com) = Com::new() else {
                let _ = tell.send(false);
                return;
            };
            let first = Out::open(rate, channels);
            let _ = tell.send(first.is_ok());
            let mut out = first.ok();
            if out.is_none() {
                return;
            }
            while goes.load(Ordering::Acquire) {
                if out
                    .as_ref()
                    .is_some_and(|out| out.turn(|samples| mouth.fill(samples)).is_err())
                {
                    // Unplugged, or another is the default now.
                    out = None;
                }
                if out.is_none() {
                    thread::sleep(AGAIN);
                    out = Out::open(rate, channels).ok();
                }
            }
        });
        match (plays, told.recv()) {
            (Ok(_), Ok(true)) => Ok(Box::new(Opened(on))),
            _ => Err(NoSpeaker::NotFound),
        }
    }

    fn microphone(
        &self,
        _: u32,
        _: bool,
        _: Ear,
    ) -> std::result::Result<Box<dyn Send>, NoMicrophone> {
        Err(NoMicrophone::NotFound)
    }
}

/// The system's objects may be used on this thread while this lives.
struct Com;

impl Com {
    #[allow(unsafe_code)]
    fn new() -> Result<Self> {
        // SAFETY: a call with no pointer; its other half is in `drop`, on the same thread.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok()?;
        Ok(Self)
    }
}

impl Drop for Com {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        // SAFETY: once for the one that `new` did, after every object of this thread is gone.
        unsafe { CoUninitialize() };
    }
}

/// An event of the system's.
struct Bell(HANDLE);

impl Drop for Bell {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        // SAFETY: made by `Out::open`, and closed here alone.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// A stream to the device that was the default one when it was opened.
struct Out {
    client: IAudioClient,
    render: IAudioRenderClient,
    /// How many frames it holds, and of how many channels each is.
    holds: u32,
    channels: usize,
    /// Rung when it wants more. After the stream, which rings it.
    bell: Bell,
}

impl Out {
    #[allow(unsafe_code)]
    fn open(rate: u32, channels: u8) -> Result<Self> {
        let block = u16::from(channels) * 4;
        let form = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_IEEE_FLOAT as u16,
            nChannels: u16::from(channels),
            nSamplesPerSec: rate,
            nAvgBytesPerSec: rate * u32::from(block),
            nBlockAlign: block,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        // The system changes the rate and the channels to the device's.
        let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK
            | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
            | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        // SAFETY: the calls in the order their documentation gives, on a thread of [`Com`]'s; `form` lives through the
        // one that reads it, and the event as long as the stream.
        unsafe {
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = all.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, HELD, 0, &form, None)?;
            let bell = Bell(CreateEventW(None, false, false, None)?);
            client.SetEventHandle(bell.0)?;
            let out = Self {
                render: client.GetService()?,
                holds: client.GetBufferSize()?,
                channels: usize::from(channels),
                client,
                bell,
            };
            out.client.Start()?;
            Ok(out)
        }
    }

    /// Waits until it wants more, and has `fill` fill that.
    #[allow(unsafe_code)]
    fn turn(&self, fill: impl FnOnce(&mut [f32])) -> Result<()> {
        // SAFETY: the event is this stream's. `GetBuffer` gives room for as many frames as it was asked for, of
        // `channels` samples of four bytes each, aligned to such a frame, for this thread alone until `ReleaseBuffer`.
        unsafe {
            WaitForSingleObject(self.bell.0, LATE);
            let room = self.holds - self.client.GetCurrentPadding()?.min(self.holds);
            if room > 0 {
                let at = self.render.GetBuffer(room)?.cast::<f32>();
                let samples = room as usize * self.channels;
                at.write_bytes(0, samples);
                fill(std::slice::from_raw_parts_mut(at, samples));
                self.render.ReleaseBuffer(room, 0)?;
            }
        }
        Ok(())
    }
}

impl Drop for Out {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        // SAFETY: the stream is there until the end of this.
        let _ = unsafe { self.client.Stop() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// Opens this machine's speaker and gives it silence.
    #[test]
    #[ignore = "needs a machine with a speaker; nothing is to be heard"]
    fn the_device_takes_samples_at_their_pace() {
        let _com = Com::new().unwrap();
        let out = Out::open(48_000, 2).unwrap();
        let (began, mut frames) = (Instant::now(), 0);
        while began.elapsed() < Duration::from_millis(500) {
            out.turn(|samples| frames += samples.len() / 2).unwrap();
        }
        println!("{frames} frames in half a second; it holds {}", out.holds);
        // Half a second of them, and what it holds beside.
        assert!((22_000..32_000).contains(&frames), "{frames} frames");
    }
}
