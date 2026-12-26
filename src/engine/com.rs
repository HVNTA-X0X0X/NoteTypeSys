//! Keeps the shared part of Windows' COM alive for as long as the app runs.
//!
//! Libraries keep objects of Windows in statics: `cpal` the list of sound devices, `windows` its
//! factories. If they were made on a thread that ends, and no other uses COM, Windows unloads
//! the code behind them, and the next use reads memory that is gone.

use std::sync::Once;
use windows::Win32::System::Com::CoIncrementMTAUsage;

/// Call this before anything that uses COM through a library.
pub fn keep() {
    static KEPT: Once = Once::new();
    KEPT.call_once(|| {
        // SAFETY: It takes no arguments and may be called on any thread. The cookie is never given
        // back, because the objects in the statics are never released either.
        let _ = unsafe { CoIncrementMTAUsage() };
    });
}

/// The sound devices of this computer.
pub fn audio_host() -> cpal::Host {
    keep();
    cpal::default_host()
}

#[cfg(test)]
mod tests {
    #[test]
    fn sound_devices_outlive_the_thread_that_first_asked_for_them() {
        for _ in 0..3 {
            let names = std::thread::spawn(crate::engine::stt::capture::microphones);
            assert!(names.join().is_ok());
        }
    }
}
