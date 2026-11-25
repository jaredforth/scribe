//! Decoding, synthetic demo, and the real-time engine:
//! WSOLA time-stretch + resampling (speed and pitch independent), EQ.
use std::collections::VecDeque;
use std::f32::consts::PI;
use std::path::Path;
use std::sync::{Arc, Mutex};

#[derive(Debug)]
pub struct Audio {
    pub sr: u32,
    pub ch: [Vec<f32>; 2],
    pub mono: Vec<f32>,
    /// min/max per PEAK_BLOCK mono samples
    pub peaks: Vec<(f32, f32)>,
}
pub const PEAK_BLOCK: usize = 256;

/// Linear below 0.8, then smoothly saturates towards ±1 instead of hard clipping.
fn soft_limit(v: f32) -> f32 {
    const K: f32 = 0.8;
    let a = v.abs();
    if a <= K { v } else { v.signum() * (K + (1.0 - K) * ((a - K) / (1.0 - K)).tanh()) }
}

impl Audio {
    pub fn new(sr: u32, l: Vec<f32>, r: Vec<f32>) -> Self {
        let mono: Vec<f32> = l.iter().zip(&r).map(|(a, b)| 0.5 * (a + b)).collect();
        let peaks = mono
            .chunks(PEAK_BLOCK)
            .map(|c| c.iter().fold((0f32, 0f32), |(lo, hi), &v| (lo.min(v), hi.max(v))))
            .collect();
        Audio { sr, ch: [l, r], mono, peaks }
    }
    pub fn len(&self) -> usize {
        self.mono.len()
    }
    pub fn dur(&self) -> f64 {
        self.len() as f64 / self.sr as f64
    }
}

pub fn decode(path: &Path) -> Result<Audio, String> { decode_inner(path).map_err(|e| e.to_string()) }

fn decode_inner(path: &Path) -> Result<Audio, Box<dyn std::error::Error>> {
    use symphonia::core::{audio::SampleBuffer, codecs::DecoderOptions, formats::FormatOptions, io::MediaSourceStream, meta::MetadataOptions, probe::Hint};
    let file = std::fs::File::open(path)?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(e) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(e);
    }
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|e| format!("Unsupported file: {e}"))?;
    let mut format = probed.format;
    let track = format.default_track().ok_or("No audio track")?;
    let id = track.id;
    let mut sr = track.codec_params.sample_rate.unwrap_or(44100);
    let mut dec = symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default())?;
    let (mut l, mut r) = (Vec::new(), Vec::new());
    loop {
        let pkt = match format.next_packet() {
            Ok(p) => p,
            Err(_) => break,
        };
        if pkt.track_id() != id {
            continue;
        }
        match dec.decode(&pkt) {
            Ok(buf) => {
                let spec = *buf.spec();
                sr = spec.rate;
                let n = spec.channels.count().max(1);
                let mut sb = SampleBuffer::<f32>::new(buf.capacity() as u64, spec);
                sb.copy_interleaved_ref(buf);
                for f in sb.samples().chunks(n) {
                    l.push(f[0]);
                    r.push(if n > 1 { f[1] } else { f[0] });
                }
            }
            Err(_) => continue, // a bad packet is skipped; the loop ends when the packets run out
        }
    }
    if l.is_empty() {
        return Err("No audio could be decoded".into());
    }
    Ok(Audio::new(sr, l, r))
}

/// A short synthesized tune (chords + melody + bass) so the app has something to show.
pub fn demo() -> Audio {
    let sr = 44100u32;
    let chords: [(i32, [i32; 3]); 8] = [
        (48, [0, 4, 7]), (45, [0, 3, 7]), (53, [0, 4, 7]), (55, [0, 4, 7]),
        (48, [0, 4, 7]), (45, [0, 3, 7]), (53, [0, 4, 7]), (43, [0, 4, 7]),
    ];
    let beat = 0.5f32;
    let total = (chords.len() as f32 * 4.0 * beat * sr as f32) as usize;
    let (mut l, mut r) = (vec![0f32; total], vec![0f32; total]);
    let mut add = |start: f32, len: f32, midi: i32, amp: f32, pan: f32| {
        let f = 440.0 * 2f32.powf((midi - 69) as f32 / 12.0);
        let s0 = (start * sr as f32) as usize;
        let n = (len * sr as f32) as usize;
        for i in 0..n.min(total.saturating_sub(s0)) {
            let k = s0 + i;
            let t = i as f32 / sr as f32;
            let env = (1.0 - (-t * 200.0).exp()) * (-t * 2.5).exp();
            let ph = 2.0 * PI * f * t;
            let v = (ph.sin() + 0.5 * (2.0 * ph).sin() + 0.25 * (3.0 * ph).sin() + 0.12 * (4.0 * ph).sin()) * env * amp;
            l[k] += v * (1.0 - pan) * 0.5 + v * 0.5;
            r[k] += v * (1.0 + pan) * 0.5 + v * 0.5;
        }
    };
    let melody = [0usize, 1, 2, 1, 2, 1, 0, 2];
    for (ci, (root, iv)) in chords.iter().enumerate() {
        let t0 = ci as f32 * 4.0 * beat;
        for (k, i) in iv.iter().enumerate() {
            add(t0, 4.0 * beat, root + 12 + i, 0.12, (k as f32 - 1.0) * 0.4);
        }
        add(t0, 2.0 * beat, root - 12, 0.3, 0.0);
        add(t0 + 2.0 * beat, 2.0 * beat, root - 12 + iv[2], 0.25, 0.0);
        for b in 0..8 {
            let m = root + 24 + iv[melody[b] % 3] + if b == 7 { 2 } else { 0 };
            add(t0 + b as f32 * beat * 0.5, beat * 0.5, m, 0.18, 0.2);
        }
    }
    let peak = l.iter().chain(&r).fold(0f32, |a, &b| a.max(b.abs())).max(1e-6);
    l.iter_mut().chain(r.iter_mut()).for_each(|v| *v *= 0.8 / peak);
    Audio::new(sr, l, r)
}

#[derive(Clone)]
pub struct Params {
    pub playing: bool,
    pub speed: f32,
    /// semitones, fractional
    pub pitch: f32,
    pub looping: bool,
    pub loop_a: f64,
    pub loop_b: f64,
    pub volume: f32,
    pub eq: [f32; 5],
    pub vocal_cut: bool,
    pub mono: bool,
    /// play the bass-focused copy (see `bass.rs`) when it is ready
    pub bass_focus: bool,
}
impl Default for Params {
    fn default() -> Self {
        Params { playing: false, speed: 1.0, pitch: 0.0, looping: false, loop_a: 0.0, loop_b: 0.0, volume: 0.8, eq: [0.0; 5], vocal_cut: false, mono: false, bass_focus: false }
    }
}

pub const SCOPE: usize = 4096;
pub struct Shared {
    pub audio: Option<Arc<Audio>>,
    pub bass: Option<Arc<Audio>>,
    pub gen: u64,
    pub p: Params,
    pub pos: f64,
    pub seek: Option<f64>,
    pub level: f32,
    pub scope: Vec<f32>,
    pub scope_i: usize,
    pub tone: (f32, f32),
}

pub struct Player {
    pub shared: Arc<Mutex<Shared>>,
    _stream: Option<Box<dyn std::any::Any>>,
    pub status: String,
}

impl Player {
    /// `start` opens the output device (see `shell.rs`); tests pass a stub.
    pub fn with_stream(start: fn(Arc<Mutex<Shared>>) -> Result<Box<dyn std::any::Any>, String>) -> Self {
        let shared = Arc::new(Mutex::new(Shared {
            audio: None, bass: None, gen: 0, p: Params::default(), pos: 0.0, seek: None, level: 0.0,
            scope: vec![0.0; SCOPE], scope_i: 0, tone: (0.0, 0.0),
        }));
        match start(shared.clone()) {
            Ok(s) => Player { shared, _stream: Some(s), status: String::new() },
            Err(e) => Player { shared, _stream: None, status: format!("No audio output: {e}") },
        }
    }
    pub fn set_bass(&self, a: Arc<Audio>) {
        self.shared.lock().unwrap().bass = Some(a);
    }
    pub fn set_audio(&self, a: Arc<Audio>) {
        let mut s = self.shared.lock().unwrap();
        s.audio = Some(a);
        s.bass = None;
        s.gen += 1;
        s.pos = 0.0;
        s.p.playing = false;
    }
}

const HOP: usize = 1024;
const N: usize = HOP * 2;
const TOL: isize = 384;
const EQ_F: [f32; 5] = [80.0, 250.0, 1000.0, 4000.0, 10000.0];

#[derive(Clone, Copy, Default)]
struct Biquad { b0: f32, b1: f32, b2: f32, a1: f32, a2: f32, x1: f32, x2: f32, y1: f32, y2: f32 }
impl Biquad {
    fn peaking(f: f32, db: f32, sr: f32) -> Self {
        let a = 10f32.powf(db / 40.0);
        let w = 2.0 * PI * (f / sr).min(0.45);
        let alpha = w.sin() / (2.0 * 1.0);
        let a0 = 1.0 + alpha / a;
        Biquad { b0: (1.0 + alpha * a) / a0, b1: -2.0 * w.cos() / a0, b2: (1.0 - alpha * a) / a0, a1: -2.0 * w.cos() / a0, a2: (1.0 - alpha / a) / a0, ..Default::default() }
    }
    fn run(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2 - self.a1 * self.y1 - self.a2 * self.y2;
        self.x2 = self.x1; self.x1 = x; self.y2 = self.y1; self.y1 = y;
        y
    }
}

pub(crate) struct Engine {
    sr_out: f32,
    gen: u64,
    a: f64,
    last: Option<isize>,
    ola: Vec<[f32; 2]>,
    q: VecDeque<[f32; 2]>,
    frac: f64,
    win: Vec<f32>,
    eqg: [f32; 5],
    eq: [[Biquad; 5]; 2],
    tone_ph: f32,
    wrapped: bool,
}

fn at(au: &Audio, i: isize) -> [f32; 2] {
    if i < 0 || i as usize >= au.len() { [0.0; 2] } else { [au.ch[0][i as usize], au.ch[1][i as usize]] }
}

impl Engine {
    pub(crate) fn new(sr: f32) -> Self {
        Engine {
            sr_out: sr, gen: 0, a: 0.0, last: None, ola: vec![[0.0; 2]; HOP], q: VecDeque::new(), frac: 0.0,
            win: (0..N).map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / N as f32).cos()).collect(),
            eqg: [0.0; 5], eq: [[Biquad::default(); 5]; 2],
            tone_ph: 0.0, wrapped: false,
        }
    }
    fn reset(&mut self, a: f64) {
        self.a = a; self.last = None; self.q.clear(); self.frac = 0.0; self.wrapped = false;
        self.ola.iter_mut().for_each(|v| *v = [0.0; 2]);
    }

    /// Produce HOP stretched samples. Returns false at the end of the audio.
    fn gen_frame(&mut self, au: &Audio, p: &Params, r: f64) -> bool {
        let sr = au.sr as f64;
        let (la, lb) = (p.loop_a * sr, p.loop_b * sr);
        if p.looping && lb > la + 64.0 && self.a >= lb {
            self.a = la; self.last = None; self.wrapped = true;
        }
        if self.a >= au.len() as f64 { return false; }
        let nominal = self.a.round() as isize;
        if (r - 1.0).abs() < 0.002 {
            for i in 0..HOP { self.q.push_back(at(au, nominal + i as isize)); }
            self.a += HOP as f64;
            self.last = None;
            return true;
        }
        let start = match self.last {
            None => nominal,
            Some(l) => {
                let target = l + HOP as isize;
                let m = |i: isize| if i < 0 || i as usize >= au.len() { 0.0 } else { au.mono[i as usize] };
                let (mut best, mut bd) = (f32::MIN, 0isize);
                let mut d = -TOL;
                while d <= TOL {
                    if nominal + d >= 0 {
                        let mut c = 0.0;
                        let mut j = 0;
                        while j < HOP { c += m(nominal + d + j as isize) * m(target + j as isize); j += 4; }
                        if c > best { best = c; bd = d; }
                    }
                    d += 2;
                }
                nominal + bd
            }
        };
        for i in 0..HOP {
            let s0 = at(au, start + i as isize);
            let s1 = at(au, start + (HOP + i) as isize);
            let (w0, w1) = (self.win[i], self.win[i + HOP]);
            self.q.push_back([self.ola[i][0] + s0[0] * w0, self.ola[i][1] + s0[1] * w0]);
            self.ola[i] = [s1[0] * w1, s1[1] * w1];
        }
        self.last = Some(start);
        self.a += HOP as f64 * r;
        true
    }

    pub(crate) fn render(&mut self, s: &mut Shared, out: &mut [[f32; 2]]) {
        if s.gen != self.gen { self.gen = s.gen; self.reset(0.0); }
        if let Some(t) = s.seek.take() {
            let sr = s.audio.as_ref().map(|a| a.sr as f64).unwrap_or(44100.0);
            self.reset(t * sr);
            s.pos = t;
        }
        if s.p.eq != self.eqg {
            self.eqg = s.p.eq;
            for c in 0..2 {
                for b in 0..5 {
                    let st = self.eq[c][b];
                    self.eq[c][b] = Biquad::peaking(EQ_F[b], self.eqg[b], self.sr_out);
                    self.eq[c][b].x1 = st.x1; self.eq[c][b].x2 = st.x2; self.eq[c][b].y1 = st.y1; self.eq[c][b].y2 = st.y2;
                }
            }
        }
        let audio = if s.p.bass_focus { s.bass.clone().or_else(|| s.audio.clone()) } else { s.audio.clone() };
        let p = s.p.clone();
        let pitch_ratio = 2f64.powf(p.pitch as f64 / 12.0);
        let rate = (p.speed as f64 / pitch_ratio).clamp(0.1, 4.0);
        let eq_on = p.eq.iter().any(|g| g.abs() > 0.05);
        let mut peak = 0f32;
        for o in out.iter_mut() {
            let mut x = [0.0f32; 2];
            if p.playing {
                if let Some(au) = &audio {
                    let step = pitch_ratio * au.sr as f64 / self.sr_out as f64;
                    while self.q.len() < 2 {
                        if !self.gen_frame(au, &p, rate) { break; }
                    }
                    if self.q.len() >= 2 {
                        let (u, v, f) = (self.q[0], self.q[1], self.frac as f32);
                        x = [u[0] + (v[0] - u[0]) * f, u[1] + (v[1] - u[1]) * f];
                        self.frac += step;
                        while self.frac >= 1.0 { self.frac -= 1.0; self.q.pop_front(); }
                    } else {
                        s.p.playing = false;
                        s.pos = au.dur();
                    }
                }
            }
            if p.vocal_cut { let m = 0.5 * (x[0] - x[1]); x = [m, m]; }
            if p.mono { let m = 0.5 * (x[0] + x[1]); x = [m, m]; }
            for c in 0..2 {
                let mut v = x[c];
                if eq_on { for b in 0..5 { v = self.eq[c][b].run(v); } }
                x[c] = v * p.volume;
            }
            if s.tone.1 > 0.0 {
                let env = (s.tone.1 * 20.0).min(1.0);
                self.tone_ph = (self.tone_ph + 2.0 * PI * s.tone.0 / self.sr_out) % (2.0 * PI);
                let t = self.tone_ph.sin() * 0.2 * env;
                x[0] += t; x[1] += t;
                s.tone.1 -= 1.0 / self.sr_out;
            }
            peak = peak.max(x[0].abs()).max(x[1].abs()); // pre-limiter, so the meter shows overs
            x = [soft_limit(x[0]), soft_limit(x[1])];
            let i = s.scope_i % SCOPE;
            s.scope[i] = 0.5 * (x[0] + x[1]);
            s.scope_i += 1;
            *o = x;
        }
        s.level = peak.max(s.level * 0.9);
        if p.playing && s.p.playing {
            if let Some(au) = &audio {
                let sr = au.sr as f64;
                let mut pos = self.a - (self.q.len() as f64 - self.frac) * rate;
                if p.looping && p.loop_b > p.loop_a {
                    if self.wrapped && pos < p.loop_a * sr { pos += (p.loop_b - p.loop_a) * sr; } else if pos >= p.loop_a * sr { self.wrapped = false; }
                }
                s.pos = (pos / sr).max(0.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: u32 = 44100;

    fn ramp(n: usize, f: f32) -> Vec<f32> { (0..n).map(|i| (2.0 * PI * f * i as f32 / SR as f32).sin() * 0.5).collect() }
    fn dir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("scribe-audio-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    /// 16-bit PCM WAV bytes; `ch` interleaved channels from `frames`.
    fn wav(ch: u16, frames: &[i16]) -> Vec<u8> {
        let n = (frames.len() * 2) as u32;
        let mut b = Vec::new();
        b.extend(b"RIFF"); b.extend((36 + n).to_le_bytes()); b.extend(b"WAVEfmt ");
        b.extend(16u32.to_le_bytes()); b.extend(1u16.to_le_bytes()); b.extend(ch.to_le_bytes());
        b.extend(22050u32.to_le_bytes()); b.extend((22050 * 2 * ch as u32).to_le_bytes()); b.extend((2 * ch).to_le_bytes()); b.extend(16u16.to_le_bytes());
        b.extend(b"data"); b.extend(n.to_le_bytes());
        for s in frames { b.extend(s.to_le_bytes()); }
        b
    }
    fn player() -> Player { Player::with_stream(|_| Ok(Box::new(()))) }
    fn load(p: &Player, a: Audio) {
        p.set_audio(Arc::new(a));
        p.shared.lock().unwrap().p.playing = true;
    }
    fn render(e: &mut Engine, p: &Player, n: usize) -> Vec<[f32; 2]> {
        let mut out = vec![[0.0; 2]; n];
        e.render(&mut p.shared.lock().unwrap(), &mut out);
        out
    }
    fn tune(n: usize) -> Audio { Audio::new(SR, ramp(n, 220.0), ramp(n, 330.0)) }

    #[test]
    fn audio_new_derives_mono_and_peaks() {
        let a = Audio::new(SR, vec![1.0, 1.0, -1.0, 0.0], vec![0.0, 1.0, -1.0, 0.0]);
        assert_eq!(a.mono, vec![0.5, 1.0, -1.0, 0.0]);
        assert_eq!(a.len(), 4);
        assert_eq!(a.peaks, vec![(-1.0, 1.0)]);
        assert!((a.dur() - 4.0 / SR as f64).abs() < 1e-12);
    }

    #[test]
    fn soft_limit_is_linear_then_saturates_below_one() {
        assert_eq!(soft_limit(0.5), 0.5);
        assert_eq!(soft_limit(-0.8), -0.8);
        let (a, b) = (soft_limit(1.5), soft_limit(100.0));
        assert!(a > 0.8 && a < b && b <= 1.0);
        assert_eq!(soft_limit(-100.0), -b);
    }

    #[test]
    fn biquad_flat_is_transparent_and_boost_boosts() {
        let rms = |g: f32| {
            let mut q = Biquad::peaking(1000.0, g, 44100.0);
            let y: Vec<f32> = (0..4410).map(|i| q.run((2.0 * PI * 1000.0 * i as f32 / 44100.0).sin())).collect();
            (y[2000..].iter().map(|v| v * v).sum::<f32>() / 2410.0).sqrt()
        };
        assert!((rms(0.0) - 0.7071).abs() < 0.01);
        assert!(rms(12.0) > 1.8 * rms(0.0));
        assert!(rms(-12.0) < 0.6 * rms(0.0));
    }

    #[test]
    fn decodes_mono_and_stereo_wav() {
        let d = dir("dec");
        std::fs::write(d.join("m.wav"), wav(1, &[0, 16384, -16384, 0])).unwrap();
        let m = decode(&d.join("m.wav")).unwrap();
        assert_eq!((m.sr, m.len()), (22050, 4));
        assert_eq!(m.ch[0], m.ch[1]);
        assert!((m.ch[0][1] - 0.5).abs() < 1e-3);
        std::fs::write(d.join("noext"), wav(2, &[16384, -16384, 0, 0])).unwrap();
        let s = decode(&d.join("noext")).unwrap();
        assert_eq!(s.len(), 2);
        assert!(s.ch[0][0] > 0.4 && s.ch[1][0] < -0.4);
    }

    #[test]
    fn decode_reports_bad_input() {
        let d = dir("bad");
        assert!(decode(&d.join("missing.wav")).is_err());
        std::fs::write(d.join("junk.mp3"), vec![7u8; 4096]).unwrap();
        assert!(decode(&d.join("junk.mp3")).unwrap_err().starts_with("Unsupported file"));
        std::fs::write(d.join("empty.wav"), wav(1, &[])).unwrap();
        assert_eq!(decode(&d.join("empty.wav")).unwrap_err(), "No audio could be decoded");
    }

    #[test]
    fn demo_is_a_normalised_stereo_tune() {
        let a = demo();
        assert!(a.dur() > 15.0);
        let peak = a.ch[0].iter().chain(&a.ch[1]).fold(0f32, |m, v| m.max(v.abs()));
        assert!((peak - 0.8).abs() < 1e-3);
        assert_ne!(a.ch[0], a.ch[1]);
    }

    #[test]
    fn player_reports_a_missing_output_device() {
        let p = Player::with_stream(|_| Err("no device".into()));
        assert_eq!(p.status, "No audio output: no device");
        assert!(player().status.is_empty());
    }

    #[test]
    fn set_audio_resets_playback_and_drops_the_old_bass() {
        let p = player();
        load(&p, tune(1000));
        p.set_bass(Arc::new(tune(1000)));
        p.shared.lock().unwrap().pos = 5.0;
        p.set_audio(Arc::new(tune(10)));
        let s = p.shared.lock().unwrap();
        assert!(s.bass.is_none() && !s.p.playing && s.pos == 0.0 && s.gen == 2);
    }

    #[test]
    fn paused_engine_is_silent() {
        let p = player();
        p.set_audio(Arc::new(tune(5000)));
        let mut e = Engine::new(44100.0);
        assert!(render(&mut e, &p, 256).iter().all(|f| *f == [0.0; 2]));
        let none = Player::with_stream(|_| Ok(Box::new(())));
        none.shared.lock().unwrap().p.playing = true;
        assert!(render(&mut Engine::new(44100.0), &none, 64).iter().all(|f| *f == [0.0; 2]));
    }

    #[test]
    fn normal_speed_plays_the_source() {
        let p = player();
        let a = tune(8192);
        let want: Vec<f32> = a.ch[0][..512].to_vec();
        load(&p, a);
        p.shared.lock().unwrap().p.volume = 1.0;
        let out = render(&mut Engine::new(44100.0), &p, 512);
        for (o, w) in out.iter().zip(&want).skip(2) { assert!((o[0] - w).abs() < 1e-3, "{} vs {}", o[0], w); }
        assert!(p.shared.lock().unwrap().pos > 0.0);
        assert!(p.shared.lock().unwrap().level > 0.0);
    }

    #[test]
    fn slow_speed_stretches_and_fast_speed_shortens() {
        let pos_after = |speed: f32| {
            let p = player();
            load(&p, tune(SR as usize * 3));
            p.shared.lock().unwrap().p.speed = speed;
            let mut e = Engine::new(44100.0);
            let mut peak = 0f32;
            for _ in 0..40 { for f in render(&mut e, &p, 512) { peak = peak.max(f[0].abs()); } }
            assert!(peak > 0.05, "no sound at speed {speed}");
            let pos = p.shared.lock().unwrap().pos;
            pos
        };
        assert!(pos_after(0.25) > 0.0); // seam search near the start of the file
        let (slow, fast) = (pos_after(0.5), pos_after(2.0));
        assert!(slow < 0.8 * fast, "slow {slow} fast {fast}");
        assert!(slow > 0.0);
    }

    #[test]
    fn pitch_shift_changes_the_read_rate_not_the_tempo() {
        let p = player();
        load(&p, tune(SR as usize * 2));
        p.shared.lock().unwrap().p.pitch = 12.0;
        let mut e = Engine::new(44100.0);
        for _ in 0..40 { render(&mut e, &p, 512); }
        let pos = p.shared.lock().unwrap().pos;
        assert!((pos - 20480.0 / 44100.0).abs() < 0.1, "{pos}");
    }

    #[test]
    fn engine_stops_at_the_end() {
        let p = player();
        load(&p, tune(3000));
        let mut e = Engine::new(44100.0);
        for _ in 0..8 { render(&mut e, &p, 1024); }
        let s = p.shared.lock().unwrap();
        assert!(!s.p.playing);
        assert!((s.pos - 3000.0 / 44100.0).abs() < 1e-9);
    }

    #[test]
    fn loop_wraps_back_to_the_start_marker() {
        for speed in [1.0, 0.7] {
            let p = player();
            load(&p, tune(SR as usize * 4));
            {
                let mut s = p.shared.lock().unwrap();
                s.p.looping = true; s.p.loop_a = 0.5; s.p.loop_b = 0.6; s.p.speed = speed;
            }
            let mut e = Engine::new(44100.0);
            for _ in 0..200 { render(&mut e, &p, 512); }
            let s = p.shared.lock().unwrap();
            assert!(s.p.playing && s.pos < 0.7, "speed {speed}: pos {}", s.pos);
        }
    }

    #[test]
    fn seek_and_generation_change_reposition_and_reset() {
        let p = player();
        load(&p, tune(SR as usize * 2));
        let mut e = Engine::new(44100.0);
        render(&mut e, &p, 512);
        p.shared.lock().unwrap().seek = Some(1.0);
        render(&mut e, &p, 512);
        let pos = p.shared.lock().unwrap().pos;
        assert!(pos >= 1.0 && pos < 1.1, "{pos}");
        p.shared.lock().unwrap().gen += 1; // new file
        render(&mut e, &p, 512);
        assert!(p.shared.lock().unwrap().pos < 0.1);
        // seek with no audio loaded falls back to 44.1 kHz
        let empty = player();
        empty.shared.lock().unwrap().seek = Some(1.0);
        render(&mut Engine::new(44100.0), &empty, 8);
        assert_eq!(empty.shared.lock().unwrap().pos, 1.0);
    }

    #[test]
    fn vocal_cut_removes_the_centre_and_mono_sums_the_sides() {
        let centre = Audio::new(SR, ramp(4096, 220.0), ramp(4096, 220.0));
        let p = player();
        load(&p, centre);
        p.shared.lock().unwrap().p.vocal_cut = true;
        assert!(render(&mut Engine::new(44100.0), &p, 512).iter().all(|f| f[0].abs() < 1e-6));
        let side = Audio::new(SR, ramp(4096, 220.0), vec![0.0; 4096]);
        let p = player();
        load(&p, side);
        p.shared.lock().unwrap().p.mono = true;
        let out = render(&mut Engine::new(44100.0), &p, 512);
        assert!(out.iter().all(|f| f[0] == f[1]) && out.iter().any(|f| f[0].abs() > 0.05));
    }

    #[test]
    fn eq_gain_changes_the_level_and_keeps_filter_state_when_retuned() {
        let level = |db: f32| {
            let p = player();
            load(&p, Audio::new(SR, ramp(SR as usize, 1000.0), ramp(SR as usize, 1000.0)));
            p.shared.lock().unwrap().p.volume = 0.3;
            p.shared.lock().unwrap().p.eq = [0.0, 0.0, db, 0.0, 0.0];
            let mut e = Engine::new(44100.0);
            render(&mut e, &p, 2048);
            p.shared.lock().unwrap().p.eq = [0.0, 0.0, db + 1.0, 0.0, 0.0]; // retune mid-stream
            render(&mut e, &p, 2048).iter().fold(0f32, |m, f| m.max(f[0].abs()))
        };
        assert!(level(10.0) > 2.0 * level(-10.0));
    }

    #[test]
    fn click_tone_sounds_and_decays() {
        let p = player();
        p.set_audio(Arc::new(tune(100)));
        p.shared.lock().unwrap().tone = (440.0, 0.05);
        let mut e = Engine::new(44100.0);
        let out = render(&mut e, &p, 4096);
        assert!(out.iter().any(|f| f[0].abs() > 0.05));
        assert!(p.shared.lock().unwrap().tone.1 < 0.0);
        assert!(render(&mut e, &p, 64).iter().all(|f| f[0].abs() < 1e-6));
    }

    #[test]
    fn bass_focus_plays_the_bass_copy_once_it_exists() {
        let p = player();
        load(&p, Audio::new(SR, vec![0.5; 8192], vec![0.5; 8192]));
        {
            let mut s = p.shared.lock().unwrap();
            s.p.volume = 1.0;
            s.p.bass_focus = true;
        }
        let before = render(&mut Engine::new(44100.0), &p, 64);
        assert!((before[10][0] - 0.5).abs() < 1e-3, "falls back to the mix while the stem is missing");
        p.set_bass(Arc::new(Audio::new(SR, vec![0.1; 8192], vec![0.1; 8192])));
        p.shared.lock().unwrap().gen += 1;
        let after = render(&mut Engine::new(44100.0), &p, 64);
        assert!((after[10][0] - 0.1).abs() < 1e-3);
    }

    fn fixture(name: &str) -> std::path::PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name) }

    #[test]
    fn decodes_mp3_and_skips_other_tracks_in_multitrack_files() {
        let m = decode(&fixture("tone.mp3")).unwrap();
        assert!(m.dur() > 0.3 && m.sr == 44100);
        let t = decode(&fixture("two_tracks.m4a")).unwrap();
        assert!(t.dur() > 0.2 && t.dur() < 0.45, "second track must not be appended: {}", t.dur());
    }

    #[test]
    fn corrupt_frames_are_skipped_and_a_dead_stream_stops_cleanly() {
        let d = dir("corrupt");
        let mut b = std::fs::read(fixture("tone.mp3")).unwrap();
        for i in (400..b.len() - 200).step_by(7) { b[i] ^= 0xA5; }
        std::fs::write(d.join("c.mp3"), &b).unwrap();
        // whatever survives decodes or the whole file is rejected; it must not panic or hang
        let _ = decode(&d.join("c.mp3"));
        let mut t = std::fs::read(fixture("tone.mp3")).unwrap();
        t.truncate(1500);
        std::fs::write(d.join("t.mp3"), &t).unwrap();
        assert!(decode(&d.join("t.mp3")).unwrap().len() > 0);
    }

    #[test]
    fn a_codec_that_cannot_be_decoded_is_an_error() {
        let d = dir("codec");
        let mut b = wav(1, &[1, 2, 3, 4]);
        b[20] = 0x77; b[21] = 0x77; // unknown format tag
        std::fs::write(d.join("x.wav"), b).unwrap();
        assert!(decode(&d.join("x.wav")).is_err());
    }
}
