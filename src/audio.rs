//! Decoding, synthetic demo, and the real-time engine:
//! WSOLA time-stretch + resampling (speed and pitch independent), EQ, reverb, echo.
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::f32::consts::PI;
use std::path::Path;
use std::sync::{Arc, Mutex};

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

pub fn decode(path: &Path) -> Result<Audio, String> {
    use symphonia::core::{audio::SampleBuffer, codecs::DecoderOptions, errors::Error, formats::FormatOptions, io::MediaSourceStream, meta::MetadataOptions, probe::Hint};
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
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
    let mut dec = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| e.to_string())?;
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
            Err(Error::DecodeError(_)) => continue,
            Err(_) => break,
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
        for i in 0..n {
            let k = s0 + i;
            if k >= total {
                break;
            }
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
    pub reverb: f32,
    pub echo: f32,
    pub echo_time: f32,
    pub vocal_cut: bool,
    pub mono: bool,
}
impl Default for Params {
    fn default() -> Self {
        Params { playing: false, speed: 1.0, pitch: 0.0, looping: false, loop_a: 0.0, loop_b: 0.0, volume: 0.8, eq: [0.0; 5], reverb: 0.0, echo: 0.0, echo_time: 0.35, vocal_cut: false, mono: false }
    }
}

pub const SCOPE: usize = 4096;
pub struct Shared {
    pub audio: Option<Arc<Audio>>,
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
    _stream: Option<cpal::Stream>,
    pub status: String,
}

impl Player {
    pub fn new() -> Self {
        let shared = Arc::new(Mutex::new(Shared {
            audio: None, gen: 0, p: Params::default(), pos: 0.0, seek: None, level: 0.0,
            scope: vec![0.0; SCOPE], scope_i: 0, tone: (0.0, 0.0),
        }));
        match start_stream(shared.clone()) {
            Ok(s) => Player { shared, _stream: Some(s), status: String::new() },
            Err(e) => Player { shared, _stream: None, status: format!("No audio output: {e}") },
        }
    }
    pub fn set_audio(&self, a: Arc<Audio>) {
        let mut s = self.shared.lock().unwrap();
        s.audio = Some(a);
        s.gen += 1;
        s.pos = 0.0;
        s.p.playing = false;
    }
}

fn start_stream(shared: Arc<Mutex<Shared>>) -> Result<cpal::Stream, String> {
    let host = cpal::default_host();
    let dev = host.default_output_device().ok_or("no output device")?;
    let cfg = dev.default_output_config().map_err(|e| e.to_string())?;
    let sr = cfg.sample_rate().0 as f32;
    let nch = cfg.channels() as usize;
    let fmt = cfg.sample_format();
    let cfg: cpal::StreamConfig = cfg.into();
    let stream = match fmt {
        cpal::SampleFormat::F32 => build::<f32>(&dev, &cfg, shared, sr, nch),
        cpal::SampleFormat::I16 => build::<i16>(&dev, &cfg, shared, sr, nch),
        cpal::SampleFormat::U16 => build::<u16>(&dev, &cfg, shared, sr, nch),
        _ => Err("unsupported sample format".to_string()),
    }?;
    stream.play().map_err(|e| e.to_string())?;
    Ok(stream)
}

fn build<T: cpal::SizedSample + cpal::FromSample<f32>>(dev: &cpal::Device, cfg: &cpal::StreamConfig, shared: Arc<Mutex<Shared>>, sr: f32, nch: usize) -> Result<cpal::Stream, String> {
    let mut eng = Engine::new(sr);
    let mut buf: Vec<[f32; 2]> = Vec::new();
    dev.build_output_stream(
        cfg,
        move |data: &mut [T], _| {
            let frames = data.len() / nch;
            buf.clear();
            buf.resize(frames, [0.0; 2]);
            if let Ok(mut s) = shared.lock() {
                eng.render(&mut s, &mut buf);
            }
            for (i, f) in data.chunks_mut(nch).enumerate() {
                for (c, o) in f.iter_mut().enumerate() {
                    *o = T::from_sample(buf[i][c.min(1)]);
                }
            }
        },
        |e| eprintln!("audio error: {e}"),
        None,
    )
    .map_err(|e| e.to_string())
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

struct Delay { buf: Vec<f32>, i: usize }
impl Delay {
    fn new(n: usize) -> Self { Delay { buf: vec![0.0; n.max(1)], i: 0 } }
}
struct Comb { d: Delay, lp: f32 }
impl Comb {
    fn run(&mut self, x: f32) -> f32 {
        let y = self.d.buf[self.d.i];
        self.lp = y * 0.8 + self.lp * 0.2;
        self.d.buf[self.d.i] = x + self.lp * 0.82;
        self.d.i = (self.d.i + 1) % self.d.buf.len();
        y
    }
}
fn allpass(d: &mut Delay, x: f32) -> f32 {
    let b = d.buf[d.i];
    let y = -x + b;
    d.buf[d.i] = x + b * 0.5;
    d.i = (d.i + 1) % d.buf.len();
    y
}
struct Reverb { combs: Vec<Comb>, aps: Vec<Delay> }
impl Reverb {
    fn new(sr: f32, off: usize) -> Self {
        let k = sr / 44100.0;
        Reverb {
            combs: [1116, 1188, 1277, 1356].iter().map(|&n| Comb { d: Delay::new((n as f32 * k) as usize + off), lp: 0.0 }).collect(),
            aps: [556, 441].iter().map(|&n| Delay::new((n as f32 * k) as usize + off)).collect(),
        }
    }
    fn run(&mut self, x: f32) -> f32 {
        let mut y: f32 = self.combs.iter_mut().map(|c| c.run(x * 0.25)).sum();
        for a in &mut self.aps { y = allpass(a, y); }
        y
    }
}

struct Engine {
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
    rev: [Reverb; 2],
    echo: [Delay; 2],
    tone_ph: f32,
    wrapped: bool,
}

fn at(au: &Audio, i: isize) -> [f32; 2] {
    if i < 0 || i as usize >= au.len() { [0.0; 2] } else { [au.ch[0][i as usize], au.ch[1][i as usize]] }
}

impl Engine {
    fn new(sr: f32) -> Self {
        Engine {
            sr_out: sr, gen: 0, a: 0.0, last: None, ola: vec![[0.0; 2]; HOP], q: VecDeque::new(), frac: 0.0,
            win: (0..N).map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / N as f32).cos()).collect(),
            eqg: [0.0; 5], eq: [[Biquad::default(); 5]; 2],
            rev: [Reverb::new(sr, 0), Reverb::new(sr, 23)],
            echo: [Delay::new((sr * 2.0) as usize), Delay::new((sr * 2.0) as usize)],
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

    fn render(&mut self, s: &mut Shared, out: &mut [[f32; 2]]) {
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
        let audio = s.audio.clone();
        let p = s.p.clone();
        let pitch_ratio = 2f64.powf(p.pitch as f64 / 12.0);
        let rate = (p.speed as f64 / pitch_ratio).clamp(0.1, 4.0);
        let eq_on = p.eq.iter().any(|g| g.abs() > 0.05);
        let edl = ((p.echo_time * self.sr_out) as usize).clamp(1, self.echo[0].buf.len() - 1);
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
                if p.echo > 0.001 {
                    let d = &mut self.echo[c];
                    let ri = (d.i + d.buf.len() - edl) % d.buf.len();
                    let e = d.buf[ri];
                    d.buf[d.i] = v + e * 0.4;
                    d.i = (d.i + 1) % d.buf.len();
                    v += e * p.echo;
                }
                if p.reverb > 0.001 { v += self.rev[c].run(v) * p.reverb * 0.8; }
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
