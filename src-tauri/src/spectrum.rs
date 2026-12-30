//! The musical desktop: what the computer plays, as 64 bands from bass to treble, about 30 times a second
//! (`audio:bands`, to the desktop cards' window only). It listens to the speakers' own output, never a microphone. The
//! sound stays in this process's memory for less than a tenth of a second: nothing is kept, written or sent anywhere.
//! Runs only while the page asks for it. Windows (WASAPI loopback) and Linux (`parec`, PulseAudio or PipeWire).

use std::sync::atomic::{AtomicU32, Ordering};
use tauri::{AppHandle, Emitter};

pub const BANDS: usize = 64;
const SIZE: usize = 4096;
const LOW: f32 = 45.0;
const HIGH: f32 = 14_000.0;

/// Which run is the current one: a thread ends as soon as it isn't its own any more.
static RUN: AtomicU32 = AtomicU32::new(0);

/// Starts or stops listening. False when this system can't (no `parec` on Linux, macOS).
#[tauri::command]
pub fn music_spectrum(app: AppHandle, on: bool) -> bool {
    let run = RUN.fetch_add(1, Ordering::SeqCst) + 1;
    on && start(app, run)
}

fn current(run: u32) -> bool {
    RUN.load(Ordering::SeqCst) == run
}

/// Turns samples into bands.
struct Bands {
    rate: f32,
    past: Vec<f32>,
    /// The loudest band lately, in dB: quiet music moves the bars as much as loud music does.
    peak: f32,
    silent: bool,
}

impl Bands {
    fn new(rate: f32) -> Self {
        Bands { rate, past: vec![0.0; SIZE], peak: -30.0, silent: false }
    }

    fn hear(&mut self, samples: impl Iterator<Item = f32>) {
        self.past.extend(samples);
        let extra = self.past.len() - SIZE;
        self.past.drain(..extra);
    }

    /// 0 to 255 for each band. None: still silent, which is said only once.
    fn read(&mut self) -> Option<Vec<u8>> {
        let loud = self.past[SIZE * 3 / 4..].iter().fold(0.0f32, |a, s| a.max(s.abs()));
        if loud < 0.0006 {
            return (!std::mem::replace(&mut self.silent, true)).then(|| vec![0; BANDS]);
        }
        self.silent = false;
        let turn = std::f32::consts::TAU / SIZE as f32;
        let mut re: Vec<f32> = self.past.iter().enumerate().map(|(i, s)| s * (0.5 - 0.5 * (i as f32 * turn).cos())).collect();
        let mut im = vec![0.0; SIZE];
        fft(&mut re, &mut im);
        let edge = |i: usize| LOW * (HIGH / LOW).powf(i as f32 / BANDS as f32) * SIZE as f32 / self.rate;
        let db: Vec<f32> = (0..BANDS)
            .map(|i| {
                let from = (edge(i) as usize).min(SIZE / 2 - 1);
                let to = (edge(i + 1).ceil() as usize).clamp(from + 1, SIZE / 2);
                let top = (from..to).map(|k| re[k].hypot(im[k])).fold(0.0, f32::max) * 4.0 / SIZE as f32;
                // Music has less and less strength towards the treble: evened out, so the whole row moves.
                20.0 * top.max(1e-7).log10() + i as f32 * 0.32
            })
            .collect();
        let top = db.iter().copied().fold(f32::MIN, f32::max);
        self.peak = if top > self.peak { top } else { (self.peak - 0.12).max(-48.0).max(top) };
        Some(db.iter().map(|v| ((1.0 + (v - self.peak) / 40.0).clamp(0.0, 1.0).powf(1.5) * 255.0) as u8).collect())
    }
}

/// In place, length a power of two.
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let half = len / 2;
        let turns: Vec<(f32, f32)> = (0..half).map(|k| (-std::f32::consts::TAU * k as f32 / len as f32).sin_cos()).collect();
        for start in (0..n).step_by(len) {
            for (k, &(s, c)) in turns.iter().enumerate() {
                let (a, b) = (start + k, start + k + half);
                let (r, i) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                (re[b], im[b]) = (re[a] - r, im[a] - i);
                (re[a], im[a]) = (re[a] + r, im[a] + i);
            }
        }
        len *= 2;
    }
}

#[cfg(any(windows, target_os = "linux"))]
fn send(app: &AppHandle, bands: &mut Bands) {
    if let Some(b) = bands.read() {
        let _ = app.emit_to(crate::desktop_widgets::LABEL, "audio:bands", b);
    }
}

#[cfg(target_os = "linux")]
fn start(app: AppHandle, run: u32) -> bool {
    use std::io::Read;
    use std::process::{Command, Stdio};
    const RATE: usize = 48_000;
    let listen = || {
        Command::new("parec")
            .args(["--device=@DEFAULT_MONITOR@", "--format=float32le", "--rate=48000", "--channels=1", "--latency-msec=30", "--client-name=Zima", "--stream-name=Musical desktop"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
    };
    let Ok(mut child) = listen() else { return false };
    let spawned = std::thread::Builder::new().name("zima-spectrum".into()).spawn(move || {
        let mut bands = Bands::new(RATE as f32);
        let mut block = [0u8; RATE / 30 * 4];
        while current(run) {
            if child.stdout.as_mut().is_some_and(|o| o.read_exact(&mut block).is_ok()) {
                bands.hear(block.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])));
                send(&app, &mut bands);
                continue;
            }
            // The sound server went away or restarted.
            let _ = child.kill();
            let _ = child.wait();
            std::thread::sleep(std::time::Duration::from_secs(2));
            match listen() {
                Ok(c) => child = c,
                Err(_) => return,
            }
        }
        let _ = child.kill();
        let _ = child.wait();
    });
    spawned.is_ok()
}

#[cfg(windows)]
fn start(app: AppHandle, run: u32) -> bool {
    std::thread::Builder::new().name("zima-spectrum".into()).spawn(move || loopback::run(app, run)).is_ok()
}

#[cfg(target_os = "macos")]
fn start(_: AppHandle, _: u32) -> bool {
    false
}

#[cfg(windows)]
mod loopback {
    use super::{Bands, current, send};
    use std::time::{Duration, Instant};
    use tauri::AppHandle;
    use windows::Win32::Media::Audio::{AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, IAudioCaptureClient, IAudioClient, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender};
    use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize};
    use windows::core::Result;

    struct Ear {
        id: String,
        client: IAudioClient,
        capture: IAudioCaptureClient,
        channels: usize,
        float: bool,
        rate: f32,
    }

    fn speakers() -> Result<(IMMDevice, String)> {
        unsafe {
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = all.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let id = device.GetId()?;
            let name = id.to_string().unwrap_or_default();
            CoTaskMemFree(Some(id.0 as _));
            Ok((device, name))
        }
    }

    impl Ear {
        fn open() -> Result<Ear> {
            unsafe {
                let (device, id) = speakers()?;
                let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
                let format = client.GetMixFormat()?;
                let (channels, bits, rate) = ((*format).nChannels as usize, (*format).wBitsPerSample, (*format).nSamplesPerSec as f32);
                let opened = client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 2_000_000, 0, format, None);
                CoTaskMemFree(Some(format as _));
                opened?;
                let capture = client.GetService()?;
                client.Start()?;
                // What Windows mixes is 32-bit float; 16-bit only from very old drivers.
                Ok(Ear { id, client, capture, channels: channels.max(1), float: bits == 32, rate })
            }
        }

        /// All that was played since the last time, both sides together.
        fn hear(&self, bands: &mut Bands) -> Result<bool> {
            let mut any = false;
            unsafe {
                while self.capture.GetNextPacketSize()? > 0 {
                    let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
                    self.capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                    let n = frames as usize;
                    if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                        bands.hear(std::iter::repeat_n(0.0, n));
                    } else if self.float {
                        let all = std::slice::from_raw_parts(data as *const f32, n * self.channels);
                        bands.hear(all.chunks_exact(self.channels).map(|c| c.iter().sum::<f32>() / self.channels as f32));
                    } else {
                        let all = std::slice::from_raw_parts(data as *const i16, n * self.channels);
                        bands.hear(all.chunks_exact(self.channels).map(|c| c.iter().map(|s| *s as f32 / 32768.0).sum::<f32>() / self.channels as f32));
                    }
                    self.capture.ReleaseBuffer(frames)?;
                    any |= n > 0;
                }
            }
            Ok(any)
        }
    }

    impl Drop for Ear {
        fn drop(&mut self) {
            unsafe {
                let _ = self.client.Stop();
            }
        }
    }

    pub fn run(app: AppHandle, run: u32) {
        let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        while current(run) {
            if let Ok(ear) = Ear::open() {
                let mut bands = Bands::new(ear.rate);
                let (mut looked, mut heard) = (Instant::now(), Instant::now());
                while current(run) {
                    std::thread::sleep(Duration::from_millis(33));
                    match ear.hear(&mut bands) {
                        Ok(true) => heard = Instant::now(),
                        // Nothing plays: Windows then sends nothing at all.
                        Ok(false) if heard.elapsed() > Duration::from_millis(150) => bands.hear(std::iter::repeat_n(0.0, 1600)),
                        Ok(false) => {}
                        Err(_) => break,
                    }
                    send(&app, &mut bands);
                    if looked.elapsed() > Duration::from_secs(2) {
                        looked = Instant::now();
                        // Headphones plugged in: listen there.
                        if speakers().map(|s| s.1 != ear.id).unwrap_or(true) {
                            break;
                        }
                    }
                }
                drop(ear);
            } else {
                std::thread::sleep(Duration::from_secs(2));
            }
        }
        if com {
            unsafe { CoUninitialize() };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, loud: f32) -> Vec<u8> {
        let mut b = Bands::new(48_000.0);
        b.hear((0..SIZE * 2).map(|i| (i as f32 * hz * std::f32::consts::TAU / 48_000.0).sin() * loud));
        b.read().unwrap()
    }

    #[test]
    fn a_tone_moves_its_own_band() {
        for hz in [60.0f32, 220.0, 1000.0, 8000.0] {
            let want = ((hz / LOW).ln() / (HIGH / LOW).ln() * BANDS as f32) as i32;
            for loud in [0.02, 0.8] {
                let bands = tone(hz, loud);
                let top = (0..BANDS).max_by_key(|i| bands[*i]).unwrap() as i32;
                assert!((top - want).abs() <= 2, "{hz} Hz: band {top}, expected about {want}");
                assert!(bands[top as usize] > 120, "quiet and loud alike move it: {}", bands[top as usize]);
                assert!(bands[((top + 32) % 64) as usize] < 30, "far bands stay down");
            }
        }
    }

    #[test]
    fn silence_is_said_once() {
        let mut b = Bands::new(48_000.0);
        assert_eq!(b.read(), Some(vec![0; BANDS]));
        assert_eq!(b.read(), None);
        b.hear((0..SIZE).map(|i| (i as f32 * 0.1).sin()));
        assert!(b.read().is_some());
    }
}
