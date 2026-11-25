//! Bass stem via Demucs: shell out once per song and cache `<file>.bass.wav` next to the audio.
//! Needs `uv` on the PATH (`uvx` fetches Demucs and its model on first use). Python is pinned to 3.11
//! and numpy/soundfile are added because current `uvx demucs` fails on the default Python and misses numpy.
use crate::audio::{self, Audio};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Program and leading arguments; `-o <dir> <file>` are appended.
pub type Cmd<'a> = (&'a str, &'a [&'a str]);
pub const DEMUCS: Cmd = ("uvx", &["--python", "3.11", "--from", "demucs", "--with", "numpy", "--with", "soundfile", "demucs", "-n", "htdemucs", "--two-stems=bass"]);

pub fn cache_path(src: &Path) -> PathBuf {
    let mut s = src.as_os_str().to_owned();
    s.push(".bass.wav");
    PathBuf::from(s)
}

/// Run `cmd` on `src` and copy the `bass.wav` it writes to `dst`.
fn separate(cmd: Cmd, src: &Path, dst: &Path) -> Result<(), String> {
    let (prog, args) = cmd;
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let out = std::env::temp_dir().join(format!("scribe-demucs-{}-{nanos}", std::process::id()));
    let run = Command::new(prog).args(args).arg("-o").arg(&out).arg(src).output().map_err(|e| format!("could not run {prog}: {e}"))?;
    let res = if run.status.success() {
        let wav = out.join("htdemucs").join(src.file_stem().unwrap_or_default()).join("bass.wav");
        std::fs::copy(wav, dst).map(|_| ()).map_err(|e| format!("{prog} wrote no bass.wav: {e}"))
    } else {
        Err(format!("{prog} failed: {}", String::from_utf8_lossy(&run.stderr).lines().last().unwrap_or("")))
    };
    let _ = std::fs::remove_dir_all(&out);
    res
}

/// The bass stem of `src`: from the cache if present, otherwise separated first.
pub fn load(cmd: Cmd, src: &Path) -> Result<Audio, String> {
    let dst = cache_path(src);
    if !dst.exists() {
        separate(cmd, src, &dst)?;
    }
    audio::decode(&dst)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// A fresh scratch directory.
    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("scribe-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    /// 100 samples of 16-bit mono PCM silence.
    fn wav() -> Vec<u8> {
        let (n, mut b) = (200u32, Vec::new());
        b.extend(b"RIFF"); b.extend((36 + n).to_le_bytes()); b.extend(b"WAVEfmt ");
        b.extend(16u32.to_le_bytes()); b.extend(1u16.to_le_bytes()); b.extend(1u16.to_le_bytes());
        b.extend(44100u32.to_le_bytes()); b.extend(88200u32.to_le_bytes()); b.extend(2u16.to_le_bytes()); b.extend(16u16.to_le_bytes());
        b.extend(b"data"); b.extend(n.to_le_bytes()); b.extend(vec![0u8; n as usize]);
        b
    }
    /// A script standing in for Demucs. Args: `-o <out> <file>` (no leading args).
    fn script(d: &Path, body: &str) -> PathBuf {
        let p = d.join("fake.sh");
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    #[test]
    fn cache_sits_next_to_the_audio() {
        assert_eq!(cache_path(Path::new("/m/song.mp3")), PathBuf::from("/m/song.mp3.bass.wav"));
    }

    #[test]
    fn demucs_command_asks_for_the_bass_stem() {
        assert_eq!(DEMUCS.0, "uvx");
        assert!(DEMUCS.1.contains(&"--two-stems=bass"));
    }

    #[test]
    fn separates_caches_and_then_reuses_the_cache() {
        let d = dir("ok");
        let src = d.join("a.b.mp3");
        std::fs::write(&src, b"x").unwrap();
        let wav_src = d.join("template.wav");
        std::fs::write(&wav_src, wav()).unwrap();
        // fake: $2 = out dir, $3 = input file
        let fake = script(&d, &format!("s=$(basename \"$3\"); s=${{s%.*}}; mkdir -p \"$2/htdemucs/$s\" && cp {} \"$2/htdemucs/$s/bass.wav\"", wav_src.display()));
        let cmd: Cmd = (fake.to_str().unwrap(), &[]);
        let au = load(cmd, &src).unwrap();
        assert_eq!((au.sr, au.len()), (44100, 100));
        assert!(cache_path(&src).exists());
        // second call must not run the command: a failing program still succeeds from the cache
        let broken: Cmd = ("/nonexistent/demucs", &[]);
        assert_eq!(load(broken, &src).unwrap().len(), 100);
    }

    #[test]
    fn missing_program_is_reported() {
        let d = dir("missing");
        let src = d.join("a.mp3");
        let err = load(("/nonexistent/demucs", &[]), &src).unwrap_err();
        assert!(err.contains("could not run"), "{err}");
    }

    #[test]
    fn failing_program_reports_its_last_stderr_line() {
        let d = dir("fail");
        let fake = script(&d, "echo first >&2; echo no model >&2; exit 3");
        let err = load((fake.to_str().unwrap(), &[]), &d.join("a.mp3")).unwrap_err();
        assert!(err.ends_with("failed: no model"), "{err}");
    }

    #[test]
    fn success_without_output_is_reported() {
        let d = dir("empty");
        let fake = script(&d, "exit 0");
        let err = load((fake.to_str().unwrap(), &[]), &d.join("a.mp3")).unwrap_err();
        assert!(err.contains("wrote no bass.wav"), "{err}");
        assert!(!cache_path(&d.join("a.mp3")).exists());
    }
}
