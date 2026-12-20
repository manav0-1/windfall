// Push-to-talk recorder: captures 16 kHz mono PCM from the default microphone
// with winmm, then transcribes on-device through the Windows speech recognizer
// (System.Speech). Nothing is uploaded.

use windfall_core::voice::Transcript;

#[cfg(windows)]
mod imp {
    #![allow(clippy::upper_case_acronyms)]
    use super::Transcript;
    use std::os::windows::process::CommandExt;
    use std::ptr;
    use std::sync::Mutex;
    use std::time::Instant;
    use windfall_core::voice::{accept_transcript, has_speech, wav_bytes, SAMPLE_RATE};

    #[allow(non_snake_case)]
    #[repr(C)]
    struct WAVEFORMATEX {
        wFormatTag: u16,
        nChannels: u16,
        nSamplesPerSec: u32,
        nAvgBytesPerSec: u32,
        nBlockAlign: u16,
        wBitsPerSample: u16,
        cbSize: u16,
    }

    #[allow(non_snake_case)]
    #[repr(C)]
    struct WAVEHDR {
        lpData: *mut i8,
        dwBufferLength: u32,
        dwBytesRecorded: u32,
        dwUser: usize,
        dwFlags: u32,
        dwLoops: u32,
        lpNext: *mut WAVEHDR,
        reserved: usize,
    }

    #[link(name = "winmm")]
    extern "system" {
        fn waveInOpen(
            handle: *mut usize,
            device: u32,
            format: *const WAVEFORMATEX,
            callback: usize,
            instance: usize,
            flags: u32,
        ) -> u32;
        fn waveInPrepareHeader(handle: usize, header: *mut WAVEHDR, size: u32) -> u32;
        fn waveInUnprepareHeader(handle: usize, header: *mut WAVEHDR, size: u32) -> u32;
        fn waveInAddBuffer(handle: usize, header: *mut WAVEHDR, size: u32) -> u32;
        fn waveInStart(handle: usize) -> u32;
        fn waveInStop(handle: usize) -> u32;
        fn waveInReset(handle: usize) -> u32;
        fn waveInClose(handle: usize) -> u32;
    }

    // 60 seconds of 16 kHz mono 16-bit audio.
    const MAX_SAMPLES: usize = 60 * SAMPLE_RATE as usize;

    struct Active {
        handle: usize,
        _format: Box<WAVEFORMATEX>,
        header: Box<WAVEHDR>,
        buffer: Box<[i16]>,
        started: Instant,
    }

    unsafe impl Send for Active {}

    static ACTIVE: Mutex<Option<Active>> = Mutex::new(None);

    pub fn start() -> Result<(), String> {
        let mut slot = ACTIVE.lock().map_err(|_| "recorder lock poisoned")?;
        if slot.is_some() {
            return Err("recording is already running".into());
        }
        let format = Box::new(WAVEFORMATEX {
            wFormatTag: 1, // PCM
            nChannels: 1,
            nSamplesPerSec: SAMPLE_RATE,
            nAvgBytesPerSec: SAMPLE_RATE * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        });
        let mut handle: usize = 0;
        let status = unsafe { waveInOpen(&mut handle, 0xFFFF_FFFF, &*format, 0, 0, 0) };
        if status != 0 {
            return Err(format!(
                "microphone unavailable or access denied (waveInOpen error {status})"
            ));
        }
        let mut buffer = vec![0i16; MAX_SAMPLES].into_boxed_slice();
        let mut header = Box::new(WAVEHDR {
            lpData: buffer.as_mut_ptr() as *mut i8,
            dwBufferLength: (MAX_SAMPLES * 2) as u32,
            dwBytesRecorded: 0,
            dwUser: 0,
            dwFlags: 0,
            dwLoops: 0,
            lpNext: ptr::null_mut(),
            reserved: 0,
        });
        let header_size = std::mem::size_of::<WAVEHDR>() as u32;
        let mut ok = false;
        unsafe {
            if waveInPrepareHeader(handle, &mut *header, header_size) == 0
                && waveInAddBuffer(handle, &mut *header, header_size) == 0
                && waveInStart(handle) == 0
            {
                ok = true;
            }
        }
        if !ok {
            unsafe {
                waveInClose(handle);
            }
            return Err("could not start microphone capture".into());
        }
        *slot = Some(Active {
            handle,
            _format: format,
            header,
            buffer,
            started: Instant::now(),
        });
        Ok(())
    }

    fn capture() -> Result<(Vec<i16>, u64), String> {
        let active = ACTIVE
            .lock()
            .map_err(|_| "recorder lock poisoned")?
            .take()
            .ok_or_else(|| "no recording is running".to_string())?;
        let header_size = std::mem::size_of::<WAVEHDR>() as u32;
        let recorded = unsafe {
            waveInStop(active.handle);
            waveInReset(active.handle);
            active.header.dwBytesRecorded as usize / 2
        };
        let samples = active.buffer[..recorded.min(MAX_SAMPLES)].to_vec();
        let duration_ms = active.started.elapsed().as_millis() as u64;
        unsafe {
            waveInUnprepareHeader(
                active.handle,
                &*active.header as *const WAVEHDR as *mut WAVEHDR,
                header_size,
            );
            waveInClose(active.handle);
        }
        Ok((samples, duration_ms))
    }

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    fn transcribe_wav(path: &std::path::Path) -> Result<String, String> {
        let escaped = path.to_string_lossy().replace('\'', "''");
        let script = format!(
            "Add-Type -AssemblyName System.Speech; $r = New-Object System.Speech.Recognition.SpeechRecognitionEngine; \
             $r.LoadGrammar((New-Object System.Speech.Recognition.DictationGrammar)); \
             $r.SetInputToWaveFile('{escaped}'); $parts = @(); \
             while ($true) {{ $t = $r.Recognize(); if ($null -eq $t) {{ break }}; $parts += $t.Text }}; \
             $r.Dispose(); [Console]::OutputEncoding = [System.Text.Encoding]::UTF8; \
             [Console]::OutputEncoding.GetString([Console]::OutputEncoding.GetBytes(($parts -join ' ')))"
        );
        let output = std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("could not run the on-device recognizer: {e}"))?;
        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            return Err(format!(
                "on-device recognizer failed: {}",
                err.chars().take(200).collect::<String>()
            ));
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }

    pub fn stop() -> Result<Transcript, String> {
        let (samples, duration_ms) = capture()?;
        if samples.is_empty() || !has_speech(&samples) {
            return Err("no speech detected".into());
        }
        let wav = wav_bytes(&samples, SAMPLE_RATE);
        let path = std::env::temp_dir().join(format!(
            "windfall-ptt-{}-{}.wav",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0)
        ));
        std::fs::write(&path, wav).map_err(|e| format!("could not save the recording: {e}"))?;
        let text = transcribe_wav(&path);
        let _ = std::fs::remove_file(&path);
        let text = text?;
        accept_transcript(&text, duration_ms, true)
    }
}

#[cfg(not(windows))]
mod imp {
    use super::Transcript;

    pub fn start() -> Result<(), String> {
        Err("microphone capture is only available on Windows".into())
    }

    pub fn stop() -> Result<Transcript, String> {
        Err("microphone capture is only available on Windows".into())
    }
}

pub use imp::{start, stop};
