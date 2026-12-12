//! A tiny, synthesized "plop" for successful uninstalls.
//!
//! The sound is generated in memory and written as a temporary WAV file, then
//! handed to the first available system player. No audio assets are bundled,
//! so the sound is original and license-free.

use std::fs;
use std::process::{Command, Stdio};

use crate::util::{cache_home, which};

const SAMPLE_RATE: u32 = 44_100;

/// Render the delete sound as a mono 16-bit PCM WAV file.
fn render_wav() -> Vec<u8> {
    let duration = 0.34f32;
    let sample_count = (SAMPLE_RATE as f32 * duration) as usize;
    let mut samples: Vec<i16> = Vec::with_capacity(sample_count);
    let mut phase = 0.0f32;
    let mut hum_phase = 0.0f32;

    for index in 0..sample_count {
        let time = index as f32 / SAMPLE_RATE as f32;
        let progress = time / duration;

        // A cartoonish descending whistle with a little wobble.
        let wobble = (time * 38.0).sin() * 14.0 * (1.0 - progress);
        let frequency = 180.0 + 430.0 * (-3.4 * progress).exp() + wobble;
        phase += std::f32::consts::TAU * frequency / SAMPLE_RATE as f32;
        hum_phase += std::f32::consts::TAU * (frequency * 0.5) / SAMPLE_RATE as f32;

        let attack = (time / 0.008).min(1.0);
        let envelope = attack * (-4.6 * time).exp() * (1.0 - progress).powf(0.35);
        let body = phase.sin() * 0.72 + hum_phase.sin() * 0.20;
        let pop = if time < 0.03 {
            (std::f32::consts::TAU * 980.0 * time).sin() * (-time * 95.0).exp() * 0.18
        } else {
            0.0
        };
        let fade = if progress > 0.94 {
            (1.0 - progress) / 0.06
        } else {
            1.0
        };
        let value = ((body + pop) * envelope * fade * 0.42).clamp(-1.0, 1.0);
        samples.push((value * i16::MAX as f32) as i16);
    }

    let data_len = (samples.len() * 2) as u32;
    let mut wav = Vec::with_capacity(44 + samples.len() * 2);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    wav.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    for sample in samples {
        wav.extend_from_slice(&sample.to_le_bytes());
    }
    wav
}

fn write_sound_file() -> Option<std::path::PathBuf> {
    let directory = cache_home().join("tuxuninstaller");
    fs::create_dir_all(&directory).ok()?;
    let path = directory.join("delete-sound.wav");
    fs::write(&path, render_wav()).ok()?;
    Some(path)
}

/// Play the delete sound without blocking the caller. If no audio player is
/// installed, the silence is intentional: uninstalling must still succeed.
pub fn play_delete_sound() {
    let Some(path) = write_sound_file() else {
        return;
    };
    let path = path.to_string_lossy().to_string();
    let players: [(&str, &[&str]); 5] = [
        ("pw-play", &[]),
        ("paplay", &[]),
        ("aplay", &["-q"]),
        ("ffplay", &["-nodisp", "-autoexit", "-loglevel", "quiet"]),
        ("mpv", &["--no-video", "--really-quiet"]),
    ];
    for (program, args) in players {
        if which(program).is_none() {
            continue;
        }
        let mut command = Command::new(program);
        command
            .args(args)
            .arg(&path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Ok(mut child) = command.spawn() {
            // Reap the player in the background so repeated deletions do not
            // leave zombie processes behind.
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_a_playable_wav() {
        let wav = render_wav();
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[36..40], b"data");
        let declared = u32::from_le_bytes([wav[40], wav[41], wav[42], wav[43]]) as usize;
        assert_eq!(declared, wav.len() - 44);
        assert!(wav.len() > 20_000);
    }
}
