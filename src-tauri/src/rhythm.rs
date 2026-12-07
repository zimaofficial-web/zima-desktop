//! « Rythme de la musique »: the dock moves with what plays. A thread reads the loudness of the default speakers
//! (Windows' own volume meter, `IAudioMeterInformation` on the render endpoint, the number its volume flyout shows)
//! about 30 times a second and sends it to the docks as `audio:level` (0..1). It never opens an audio stream:
//! nothing is recorded, kept or sent anywhere. Runs only while the dock asks for it (music playing and the effect
//! on). Windows only for now: elsewhere `music_rhythm` answers false and nothing runs.

use tauri::AppHandle;
#[cfg(windows)]
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(windows)]
static RUNNING: AtomicBool = AtomicBool::new(false);

/// Starts or stops the level stream; returns whether it runs. `fps` (10..40) is how often the level is sent.
#[tauri::command]
pub fn music_rhythm(app: AppHandle, on: bool, fps: Option<u32>) -> bool {
    #[cfg(windows)]
    {
        if !on {
            RUNNING.store(false, Ordering::SeqCst);
            return false;
        }
        if RUNNING.swap(true, Ordering::SeqCst) {
            return true;
        }
        let period = std::time::Duration::from_millis(1000 / u64::from(fps.unwrap_or(30).clamp(10, 40)));
        std::thread::Builder::new().name("zima-rhythm".into()).spawn(move || meter::run(app, period, &RUNNING)).is_ok()
    }
    #[cfg(not(windows))]
    {
        let _ = (app, on, fps);
        false
    }
}

#[cfg(windows)]
mod meter {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};
    use tauri::{AppHandle, Emitter};
    use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
    use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender};
    use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};

    /// The speakers can change (headphones plugged in): the meter is looked up again this often.
    const REFRESH: Duration = Duration::from_secs(2);

    fn meter() -> Option<IAudioMeterInformation> {
        unsafe {
            let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?.Activate(CLSCTX_ALL, None).ok()
        }
    }

    pub fn run(app: AppHandle, period: Duration, running: &AtomicBool) {
        // COM on this thread only; the meter never leaves it.
        let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        let mut current = meter();
        let mut looked = Instant::now();
        let mut quiet = 0u32;
        while running.load(Ordering::SeqCst) {
            if looked.elapsed() >= REFRESH {
                current = meter();
                looked = Instant::now();
            }
            let level = current.as_ref().and_then(|m| unsafe { m.GetPeakValue() }.ok()).unwrap_or(0.0).clamp(0.0, 1.0);
            // Silence is sent once, not 30 times a second.
            quiet = if level < 0.001 { quiet.saturating_add(1) } else { 0 };
            if quiet <= 1 {
                let _ = app.emit("audio:level", level);
            }
            std::thread::sleep(period);
        }
        drop(current);
        if com {
            unsafe { CoUninitialize() };
        }
    }
}
