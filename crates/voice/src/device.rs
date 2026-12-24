// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The microphone and the speaker themselves, with WASAPI. All unsafe code for sound is here, and only what needs a device.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};
use std::{ptr, slice, thread};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Threading::{AvSetMmThreadCharacteristicsW, CreateEventW, WaitForSingleObject};
use windows::core::{Owned, Result, w};

use crate::sound::{Blocks, Ear, HEARS_HZ, Hears, Mixer, SPEAKS_HZ, SPOKEN, Sound};

const ROOM: i64 = 1_000_000; // 100 ms, in steps of 100 ns
/// Turned down further than this, speech gets lost in what a microphone adds by itself. And how far it goes up then.
const TOO_LOW: f32 = 0.4;
const WELL: f32 = 0.9;
const AGAIN: Duration = Duration::from_millis(500); // until another device may have taken the place of one that went away

/// Both of them, until this is dropped.
struct Devices {
    mixer: Arc<Mixer>,
    since: Instant,
    over: Arc<AtomicBool>,
}

/// An error says why there is no microphone or no speaker.
pub fn open(keeps_echo_out: bool, hears: Hears) -> std::result::Result<Box<dyn Sound>, String> {
    let (mixer, since) = (Arc::new(Mixer::new(keeps_echo_out)), Instant::now());
    let devices = Devices { mixer: mixer.clone(), since, over: Arc::default() };
    let theirs = mixer.clone();
    devices.start(eCapture, HEARS_HZ, move |stream, told| stream.listen(&theirs, since, &hears, told))?;
    devices.start(eRender, SPEAKS_HZ, move |stream, told| stream.speak(&mixer, since, told))?;
    Ok(Box::new(devices))
}

impl Sound for Devices {
    fn mute(&self, muted: bool) {
        self.mixer.mute(muted);
    }
    fn play(&self, sound: Vec<u8>) {
        self.mixer.play(sound);
    }
    fn clear(&self) {
        self.mixer.clear();
    }
    fn is_playing(&self) -> bool {
        self.mixer.is_playing(self.since.elapsed().as_secs_f64())
    }
    fn loudness(&self) -> f64 {
        self.mixer.loudness()
    }
}

impl Drop for Devices {
    fn drop(&mut self) {
        self.over.store(true, Ordering::Release);
    }
}

/// Hears once whether the device runs.
type Told<'a> = &'a mut Option<Sender<std::result::Result<(), String>>>;

impl Devices {
    /// Works with a device on a thread of its own, and again when another one takes its place. Comes back as soon as the
    /// first one runs.
    fn start(
        &self,
        flow: EDataFlow,
        hertz: u32,
        work: impl Fn(&Stream, Told) -> Result<()> + Send + 'static,
    ) -> std::result::Result<(), String> {
        let (over, (tell, told)) = (self.over.clone(), channel());
        thread::spawn(move || {
            let mut tell = Some(tell);
            while !over.load(Ordering::Acquire) {
                let ended = Stream::open(flow, hertz, over.clone()).and_then(|stream| work(&stream, &mut tell));
                if let (Err(why), Some(tell)) = (ended, tell.take()) {
                    return drop(tell.send(Err(why.message())));
                }
                thread::sleep(AGAIN);
            }
        });
        told.recv().unwrap_or_else(|_| Err("it ended".to_owned()))
    }
}

/// COM for as long as a thread works with a device.
struct Com;

impl Com {
    fn new() -> Com {
        // SAFETY: once for this thread, and drop() is its counterpart.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Com
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: see new().
        unsafe { CoUninitialize() };
    }
}

/// The device that Windows uses for this right now, as one channel of 16 bits. Windows converts what the device has.
struct Stream {
    device: IMMDevice,
    client: IAudioClient,
    ready: Owned<HANDLE>,
    over: Arc<AtomicBool>,
    _com: Com, // the last one to go
}

impl Stream {
    fn open(flow: EDataFlow, hertz: u32, over: Arc<AtomicBool>) -> Result<Stream> {
        let com = Com::new();
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 1,
            nSamplesPerSec: hertz,
            nAvgBytesPerSec: hertz * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let how = AUDCLNT_STREAMFLAGS_EVENTCALLBACK
            | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
            | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        // SAFETY: COM is there for this thread, and everything that is pointed to lives until its call is over.
        unsafe {
            // Sound must not stop because the computer is busy. Without this it works as well.
            let _ = AvSetMmThreadCharacteristicsW(w!("Audio"), &mut 0);
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = devices.GetDefaultAudioEndpoint(flow, eConsole)?;
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, how, ROOM, 0, &format, None)?;
            let ready = Owned::new(CreateEventW(None, false, false, None)?);
            client.SetEventHandle(*ready)?;
            Ok(Stream { device, client, ready, over, _com: com })
        }
    }

    /// Some computers have the microphone turned down so far that nothing arrives, or off, and nobody remembers why. The
    /// person allows this together with the microphone, and it happens only when they begin to talk, never in the middle.
    fn turn_up(&self) -> Result<Option<Ear>> {
        // SAFETY: the device is open.
        unsafe {
            let volume: IAudioEndpointVolume = self.device.Activate(CLSCTX_ALL, None)?;
            let (before, was_off) = (volume.GetMasterVolumeLevelScalar()?, volume.GetMute()?.as_bool());
            if before >= TOO_LOW && !was_off {
                return Ok(None);
            }
            volume.SetMute(false, ptr::null())?;
            volume.SetMasterVolumeLevelScalar(if before < TOO_LOW { WELL } else { before }, ptr::null())?;
            let percent = |level: f32| (level * 100.0).round() as u32;
            Ok(Some(Ear::TurnedUp {
                was_off,
                before: percent(before),
                now: percent(volume.GetMasterVolumeLevelScalar()?),
            }))
        }
    }

    fn start(&self, told: Told) -> Result<()> {
        // SAFETY: the client is ready to start.
        unsafe { self.client.Start() }?;
        if let Some(told) = told.take() {
            let _ = told.send(Ok(()));
        }
        Ok(())
    }

    /// Waits until there is something to do. False when it is over.
    fn wait(&self) -> bool {
        // SAFETY: the event is ours.
        unsafe { WaitForSingleObject(*self.ready, 200) };
        !self.over.load(Ordering::Acquire)
    }

    fn listen(&self, mixer: &Mixer, since: Instant, hears: &Hears, told: Told) -> Result<()> {
        // SAFETY: the client was opened for a microphone.
        let source: IAudioCaptureClient = unsafe { self.client.GetService() }?;
        let mut blocks = Blocks::default();
        // Without this it works as well, if only as loud as before.
        let turn_up = || self.turn_up().ok().flatten().into_iter().for_each(hears);
        turn_up();
        self.start(told)?;
        while self.wait() {
            if mixer.is_muted() {
                // Really off, so that Windows no longer shows that somebody is listening.
                // SAFETY: a client that runs may be stopped, and one that was stopped may be emptied.
                unsafe { self.client.Stop().and_then(|()| self.client.Reset()) }?;
                while mixer.is_muted() && !self.over.load(Ordering::Acquire) {
                    thread::sleep(Duration::from_millis(20));
                }
                blocks = Blocks::default();
                turn_up();
                self.start(&mut None)?;
            }
            // SAFETY: as in every call here, the source is open.
            while unsafe { source.GetNextPacketSize() }? > 0 {
                let (mut data, mut count, mut flags) = (ptr::null_mut(), 0, 0);
                // SAFETY: Windows says where the numbers lie and how many there are, and they stay until ReleaseBuffer().
                let sound = unsafe {
                    source.GetBuffer(&mut data, &mut count, &mut flags, None, None)?;
                    let is_silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null();
                    let sound = if is_silent {
                        vec![0; count as usize]
                    } else {
                        slice::from_raw_parts(data.cast::<i16>(), count as usize).to_vec()
                    };
                    source.ReleaseBuffer(count)?;
                    sound
                };
                blocks.add(&sound, |block| {
                    if let Some((sound, level)) = mixer.hear(block, since.elapsed().as_secs_f64()) {
                        hears(Ear::Sound(sound, level));
                    }
                });
            }
        }
        Ok(())
    }

    fn speak(&self, mixer: &Mixer, since: Instant, told: Told) -> Result<()> {
        // SAFETY: the client was opened for a speaker.
        let (sink, size): (IAudioRenderClient, u32) =
            unsafe { (self.client.GetService()?, self.client.GetBufferSize()?) };
        self.start(told)?;
        while self.wait() {
            // SAFETY: the client runs.
            while size - unsafe { self.client.GetCurrentPadding() }? >= SPOKEN as u32 {
                // SAFETY: there is room for so many numbers, and it is ours until ReleaseBuffer().
                unsafe {
                    let room = sink.GetBuffer(SPOKEN as u32)?;
                    mixer.speak(slice::from_raw_parts_mut(room.cast(), SPOKEN), since.elapsed().as_secs_f64());
                    sink.ReleaseBuffer(SPOKEN as u32, 0)?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GitHub's machine has no sound device, and then there has to be an error that says so. With one, a quiet tone comes
    /// from the speaker, and something has to come from the microphone, even if it is silence. Nobody else wants a test to
    /// open their microphone, so it runs only when CI is set.
    #[test]
    fn it_works_or_says_why_not() {
        if std::env::var_os("CI").is_none_or(|ci| ci.is_empty()) {
            return;
        }
        let (tell, told) = channel();
        let hears = move |ear| {
            if let Ear::Sound(sound, _) = ear {
                let _ = tell.send(sound.len());
            }
        };
        match open(true, Box::new(hears)) {
            Err(why) => assert!(!why.is_empty()),
            Ok(sound) => {
                assert_eq!(told.recv_timeout(Duration::from_secs(20)), Ok(1280));
                let wave = (0..SPEAKS_HZ / 10).map(|i| ((i as f64 / 8.0).sin() * 300.0) as i16);
                sound.play(wave.flat_map(i16::to_le_bytes).collect());
                let is_waited_for = Instant::now();
                while !sound.is_playing() || is_waited_for.elapsed() < Duration::from_millis(50) {
                    assert!(is_waited_for.elapsed() < Duration::from_secs(20));
                    thread::sleep(Duration::from_millis(5));
                }
                while sound.is_playing() {
                    assert!(is_waited_for.elapsed() < Duration::from_secs(20), "it never falls silent");
                    thread::sleep(Duration::from_millis(5));
                }
                sound.mute(true);
                thread::sleep(Duration::from_millis(500));
                while told.try_recv().is_ok() {}
                assert!(told.recv_timeout(Duration::from_millis(300)).is_err(), "it hears nothing while it is muted");
                sound.mute(false);
                assert_eq!(told.recv_timeout(Duration::from_secs(20)), Ok(1280));
            }
        }
    }
}
