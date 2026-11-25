//! Spectrogram image, note detection and chord detection (simple, heuristic).
use crate::audio::Audio;
use eframe::egui::{Color32, ColorImage};
use rustfft::{num_complex::Complex, FftPlanner};
use std::f32::consts::PI;

pub const SPEC_ROWS: usize = 256;
pub const SPEC_FMIN: f32 = 40.0;
pub const SPEC_FMAX: f32 = 10000.0;
pub const MIDI_LO: usize = 40;
pub const MIDI_HI: usize = 100;
pub const NOTE_NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

pub fn note_name(m: u8) -> String {
    format!("{}{}", NOTE_NAMES[(m % 12) as usize], (m as i32 / 12) - 1)
}

pub struct Note { pub midi: u8, pub start: f64, pub end: f64, pub vel: f32 }
pub struct Chord { pub start: f64, pub end: f64, pub name: String }
pub struct Analysis {
    pub spec: ColorImage,
    pub notes: Vec<Note>,
    pub chords: Vec<Chord>,
}

fn hann(n: usize) -> Vec<f32> {
    (0..n).map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / n as f32).cos()).collect()
}

fn colormap(v: f32) -> Color32 {
    const S: [(f32, [f32; 3]); 5] = [(0.0, [0., 0., 8.]), (0.25, [60., 10., 110.]), (0.5, [180., 40., 90.]), (0.75, [250., 140., 20.]), (1.0, [252., 250., 160.])];
    let v = v.clamp(0.0, 1.0);
    for w in S.windows(2) {
        if v <= w[1].0 {
            let t = (v - w[0].0) / (w[1].0 - w[0].0);
            let c = |i: usize| (w[0].1[i] + (w[1].1[i] - w[0].1[i]) * t) as u8;
            return Color32::from_rgb(c(0), c(1), c(2));
        }
    }
    Color32::WHITE
}

/// FFT magnitudes of `x[start..start+n]` (zero padded past the end).
fn mags(fft: &std::sync::Arc<dyn rustfft::Fft<f32>>, x: &[f32], start: usize, win: &[f32], buf: &mut Vec<Complex<f32>>) -> Vec<f32> {
    let n = win.len();
    buf.clear();
    buf.extend((0..n).map(|i| Complex::new(x.get(start + i).copied().unwrap_or(0.0) * win[i], 0.0)));
    fft.process(buf);
    buf[..n / 2].iter().map(|c| c.norm()).collect()
}

pub fn analyze(au: &Audio) -> Analysis {
    let x = &au.mono;
    let sr = au.sr as f32;
    let mut planner = FftPlanner::<f32>::new();
    let mut buf = Vec::new();

    // ---- spectrogram ----
    let nfft = 4096;
    let fft = planner.plan_fft_forward(nfft);
    let win = hann(nfft);
    let hop = (x.len() / 2400).max(256);
    let cols = (x.len().saturating_sub(nfft) / hop + 1).max(1);
    let binhz = sr / nfft as f32;
    let fmax = SPEC_FMAX.min(sr / 2.0 - 1.0);
    let mut db = vec![0f32; cols * SPEC_ROWS];
    let mut gmax = -200f32;
    for c in 0..cols {
        let m = mags(&fft, x, c * hop, &win, &mut buf);
        for y in 0..SPEC_ROWS {
            let fr = (SPEC_ROWS - 1 - y) as f32 / (SPEC_ROWS - 1) as f32;
            let f = SPEC_FMIN * (fmax / SPEC_FMIN).powf(fr);
            let b = f / binhz;
            let i = (b as usize).min(m.len() - 2);
            let v = m[i] + (m[i + 1] - m[i]) * (b - i as f32).clamp(0.0, 1.0);
            let d = 20.0 * (v + 1e-6).log10();
            db[y * cols + c] = d;
            gmax = gmax.max(d);
        }
    }
    let pixels = db.iter().map(|&d| colormap((d - (gmax - 70.0)) / 70.0)).collect();
    let spec = ColorImage { size: [cols, SPEC_ROWS], pixels };

    // ---- per-note energy frames ----
    let nfft2 = 8192;
    let fft2 = planner.plan_fft_forward(nfft2);
    let win2 = hann(nfft2);
    let hop2 = 2048;
    let nf = (x.len().saturating_sub(nfft2) / hop2 + 1).max(1);
    let binhz2 = sr / nfft2 as f32;
    let nm = MIDI_HI - MIDI_LO + 1;
    let mut frames: Vec<Vec<f32>> = Vec::with_capacity(nf);
    for f in 0..nf {
        let m = mags(&fft2, x, f * hop2, &win2, &mut buf);
        let e = (0..nm)
            .map(|k| {
                let fq = 440.0 * 2f32.powf((k + MIDI_LO) as f32 / 12.0 - 69.0 / 12.0);
                if fq > sr / 2.0 - 100.0 { return 0.0; }
                let lo = (fq * 2f32.powf(-1.0 / 24.0) / binhz2).round() as usize;
                let hi = ((fq * 2f32.powf(1.0 / 24.0) / binhz2).round() as usize).max(lo);
                m[lo.min(m.len() - 1)..=hi.min(m.len() - 1)].iter().fold(0f32, |a, &b| a.max(b))
            })
            .collect();
        frames.push(e);
    }
    let ft = |f: usize| (f * hop2 + nfft2 / 2) as f64 / au.sr as f64;
    let gmax_e = frames.iter().flatten().fold(0f32, |a, &b| a.max(b)).max(1e-9);

    // ---- notes ----
    let mut active = vec![vec![0f32; nm]; nf];
    for (f, e) in frames.iter().enumerate() {
        let fm = e.iter().fold(0f32, |a, &b| a.max(b));
        for k in 1..nm - 1 {
            let v = e[k];
            if v < 0.2 * fm || v < 0.04 * gmax_e || v < e[k - 1] || v < e[k + 1] { continue; }
            if k >= 12 && v < 0.7 * e[k - 12] { continue; }
            if k >= 19 && v < 0.5 * e[k - 19] { continue; }
            active[f][k] = v / fm;
        }
    }
    let mut notes = Vec::new();
    for k in 0..nm {
        let mut f = 0;
        while f < nf {
            if active[f][k] <= 0.0 { f += 1; continue; }
            let s = f;
            let (mut end, mut sum, mut cnt) = (f, 0.0, 0);
            let mut g = f;
            while g < nf && (active[g][k] > 0.0 || (g + 1 < nf && active[g + 1][k] > 0.0)) {
                if active[g][k] > 0.0 { end = g; sum += active[g][k]; cnt += 1; }
                g += 1;
            }
            if cnt >= 2 {
                let half = hop2 as f64 / au.sr as f64;
                notes.push(Note { midi: (k + MIDI_LO) as u8, start: ft(s) - half, end: ft(end) + half, vel: sum / cnt as f32 });
            }
            f = g.max(f + 1);
        }
    }
    notes.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap());

    // ---- chords ----
    const T: [(&str, &[usize]); 7] = [("", &[0, 4, 7]), ("m", &[0, 3, 7]), ("7", &[0, 4, 7, 10]), ("maj7", &[0, 4, 7, 11]), ("m7", &[0, 3, 7, 10]), ("dim", &[0, 3, 6]), ("sus4", &[0, 5, 7])];
    let chroma: Vec<[f32; 12]> = frames
        .iter()
        .map(|e| {
            let mut c = [0f32; 12];
            for k in 0..nm { c[(k + MIDI_LO) % 12] += e[k] / gmax_e; }
            c
        })
        .collect();
    let mut labels: Vec<Option<(usize, usize)>> = Vec::with_capacity(nf);
    for f in 0..nf {
        let mut c = [0f32; 12];
        for g in f.saturating_sub(6)..(f + 7).min(nf) { for i in 0..12 { c[i] += chroma[g][i]; } }
        let norm = c.iter().map(|v| v * v).sum::<f32>().sqrt();
        let total: f32 = c.iter().sum();
        if total < 0.15 * 9.0 * 0.3 || norm <= 0.0 { labels.push(None); continue; }
        let (mut best, mut bl) = (0.0, None);
        for root in 0..12 {
            for (ti, (_, iv)) in T.iter().enumerate() {
                let dot: f32 = iv.iter().map(|i| c[(root + i) % 12]).sum();
                let sc = dot / (norm * (iv.len() as f32).sqrt()) - if ti > 0 && iv.len() == 4 || ti >= 5 { 0.04 } else { 0.0 };
                if sc > best { best = sc; bl = Some((root, ti)); }
            }
        }
        labels.push(if best > 0.75 { bl } else { None });
    }
    let mut chords: Vec<Chord> = Vec::new();
    let mut f = 0;
    while f < nf {
        let mut g = f;
        while g < nf && labels[g] == labels[f] { g += 1; }
        let half = hop2 as f64 / au.sr as f64 / 2.0;
        let name = labels[f].map(|(r, t)| format!("{}{}", NOTE_NAMES[r], T[t].0)).unwrap_or_else(|| "N".into());
        let (s, e) = (if f == 0 { 0.0 } else { ft(f) - half }, if g >= nf { au.dur() } else { ft(g) - half });
        if g - f < 6 && !chords.is_empty() { chords.last_mut().unwrap().end = e; } else { chords.push(Chord { start: s, end: e, name }); }
        f = g;
    }
    // merge neighbours made equal by dropping short blips
    let mut merged: Vec<Chord> = Vec::new();
    for c in chords {
        match merged.last_mut() { Some(l) if l.name == c.name => l.end = c.end, _ => merged.push(c) }
    }
    Analysis { spec, notes, chords: merged }
}
