mod analysis;
mod audio;
mod bass;
mod shell;

use analysis::{note_name, Analysis, MIDI_HI, MIDI_LO, SPEC_FMAX, SPEC_FMIN};
use audio::{Audio, Params, Player, PEAK_BLOCK, SCOPE};
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Key, Modifiers, Rect, Sense, Stroke};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{mpsc, Arc};
use std::time::Instant;

const GUTTER: f32 = 52.0;
// Design tokens: near-black surfaces, off-white type, one quiet accent.
const BG: Color32 = Color32::from_rgb(13, 14, 15); // #0d0e0f
const PANEL: Color32 = Color32::from_rgb(19, 20, 22);
const RAISED: Color32 = Color32::from_rgb(24, 25, 27); // #18191b
const BORDER: Color32 = Color32::from_rgb(44, 44, 48);
const TEXT: Color32 = Color32::from_rgb(241, 231, 209); // warm cream #f1e7d1
const MUTED: Color32 = Color32::from_rgb(138, 138, 146);
const ACCENT: Color32 = Color32::from_rgb(132, 150, 178);
const MARKER: Color32 = Color32::from_rgb(255, 205, 80);

fn style(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = PANEL;
    v.window_fill = PANEL;
    v.extreme_bg_color = BG;
    v.faint_bg_color = RAISED;
    v.window_stroke = Stroke::new(1.0, BORDER);
    v.selection.bg_fill = ACCENT.gamma_multiply(0.35);
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.hyperlink_color = ACCENT;
    let hover = Color32::from_rgb(42, 42, 47);
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.rounding = egui::Rounding::same(8.0);
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.inactive.bg_fill = RAISED;
    v.widgets.inactive.weak_bg_fill = RAISED;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.hovered.bg_fill = hover;
    v.widgets.hovered.weak_bg_fill = hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, MUTED);
    v.widgets.hovered.fg_stroke = Stroke::new(1.5, TEXT);
    v.widgets.active.bg_fill = ACCENT.gamma_multiply(0.3);
    v.widgets.active.weak_bg_fill = ACCENT.gamma_multiply(0.3);
    v.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
    v.widgets.open.weak_bg_fill = hover;
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        use egui::TextStyle::*;
        s.spacing.item_spacing = vec2(8.0, 6.0);
        s.spacing.button_padding = vec2(12.0, 6.0);
        s.spacing.interact_size.y = 28.0;
        s.spacing.slider_width = 130.0;
        for (t, sz) in [(Body, 13.0), (Button, 13.0), (Small, 10.5), (Heading, 13.0), (Monospace, 13.0)] {
            if let Some(f) = s.text_styles.get_mut(&t) { f.size = sz; }
        }
    });
}

/// Small uppercase muted label.
fn caption(ui: &mut egui::Ui, t: &str) {
    ui.label(egui::RichText::new(t.to_uppercase()).size(10.0).color(MUTED));
}

// ---------- keyboard shortcuts: one table drives key handling, help, tooltips ----------
#[derive(PartialEq, Clone, Copy)]
enum Act {
    PlayPause, Stop, PrevMarker, NextMarker, SeekBack, SeekFwd, SeekBackBig, SeekFwdBig, Start, End,
    Loop, SetLoopA, SetLoopB, LoopSel, LoopWhole, LoopSection, AddMarker, DelMarker,
    ZoomIn, ZoomOut, Fit, PanLeft, PanRight,
    SpeedUp, SpeedDown, SpeedReset, PitchUp, PitchDown, CentsUp, CentsDown, PitchReset,
    VolUp, VolDown, VocalCut, Mono, BassFocus, EqFlat,
    Open, Demo, Save, Timestamp, Help,
    ToggleMode, ToggleEq, ToggleFollow, ToggleWave, ToggleSpec, ToggleRoll, TogglePitch, LiveSpec,
    TabMarkers, TabNotes, TabEq, TabChords,
}

struct Entry { act: Act, mods: Modifiers, key: Key, label: &'static str, group: &'static str }

const fn e(act: Act, mods: Modifiers, key: Key, label: &'static str, group: &'static str) -> Entry { Entry { act, mods, key, label, group } }

const N: Modifiers = Modifiers::NONE;
const SH: Modifiers = Modifiers::SHIFT;
const AL: Modifiers = Modifiers::ALT;
const CM: Modifiers = Modifiers::COMMAND;

static KEYS: &[Entry] = &[
    e(Act::PlayPause, N, Key::Space, "Play / pause", "Transport"),
    e(Act::Stop, N, Key::Escape, "Stop (back to selection start)", "Transport"),
    e(Act::PrevMarker, N, Key::OpenBracket, "Previous marker", "Transport"),
    e(Act::NextMarker, N, Key::CloseBracket, "Next marker", "Transport"),
    e(Act::SeekBack, N, Key::ArrowLeft, "Seek back 2 s", "Transport"),
    e(Act::SeekFwd, N, Key::ArrowRight, "Seek forward 2 s", "Transport"),
    e(Act::SeekBackBig, SH, Key::ArrowLeft, "Seek back 10 s", "Transport"),
    e(Act::SeekFwdBig, SH, Key::ArrowRight, "Seek forward 10 s", "Transport"),
    e(Act::Start, N, Key::Home, "Go to start", "Transport"),
    e(Act::End, N, Key::End, "Go to end", "Transport"),
    e(Act::Loop, N, Key::L, "Loop on / off", "Loop & markers"),
    e(Act::SetLoopA, N, Key::I, "Set loop start at playhead", "Loop & markers"),
    e(Act::SetLoopB, N, Key::O, "Set loop end at playhead", "Loop & markers"),
    e(Act::LoopSel, SH, Key::L, "Loop the selection", "Loop & markers"),
    e(Act::LoopWhole, AL, Key::L, "Loop the whole file", "Loop & markers"),
    e(Act::LoopSection, SH, Key::M, "Loop the section between markers (again to end the loop)", "Loop & markers"),
    e(Act::AddMarker, N, Key::M, "Add marker at playhead", "Loop & markers"),
    e(Act::DelMarker, N, Key::Backspace, "Delete nearest marker", "Loop & markers"),
    e(Act::ZoomIn, N, Key::Equals, "Zoom in", "View"),
    e(Act::ZoomOut, N, Key::Minus, "Zoom out", "View"),
    e(Act::Fit, N, Key::Num0, "Fit whole file", "View"),
    e(Act::PanLeft, N, Key::Comma, "Pan left", "View"),
    e(Act::PanRight, N, Key::Period, "Pan right", "View"),
    e(Act::ToggleFollow, N, Key::F, "Follow playhead", "View"),
    e(Act::ToggleMode, N, Key::A, "Switch Minimal / Assisted", "View"),
    e(Act::Help, N, Key::Questionmark, "Show keyboard shortcuts", "View"),
    e(Act::SpeedUp, N, Key::ArrowUp, "Speed +5%", "Speed & pitch"),
    e(Act::SpeedDown, N, Key::ArrowDown, "Speed −5%", "Speed & pitch"),
    e(Act::SpeedReset, N, Key::R, "Reset speed", "Speed & pitch"),
    e(Act::PitchUp, SH, Key::ArrowUp, "Pitch +1 semitone", "Speed & pitch"),
    e(Act::PitchDown, SH, Key::ArrowDown, "Pitch −1 semitone", "Speed & pitch"),
    e(Act::CentsUp, AL, Key::ArrowUp, "Pitch +5 cents", "Speed & pitch"),
    e(Act::CentsDown, AL, Key::ArrowDown, "Pitch −5 cents", "Speed & pitch"),
    e(Act::PitchReset, SH, Key::R, "Reset pitch", "Speed & pitch"),
    e(Act::VolUp, CM, Key::ArrowUp, "Volume up", "Sound"),
    e(Act::VolDown, CM, Key::ArrowDown, "Volume down", "Sound"),
    e(Act::VocalCut, N, Key::C, "Reduce centre (vocals)", "Sound"),
    e(Act::Mono, N, Key::N, "Mono", "Sound"),
    e(Act::BassFocus, N, Key::B, "Bass focus (isolate bass)", "Sound"),
    e(Act::EqFlat, SH, Key::E, "Flatten EQ", "Sound"),
    e(Act::ToggleEq, N, Key::E, "Show / hide EQ panel", "Panels"),
    e(Act::TabMarkers, N, Key::Num1, "Markers tab", "Panels"),
    e(Act::TabNotes, N, Key::Num2, "Notes tab", "Panels"),
    e(Act::TabEq, N, Key::Num3, "EQ tab", "Panels"),
    e(Act::Timestamp, CM, Key::T, "Insert timestamp in notes", "Panels"),
    e(Act::TabChords, N, Key::Num4, "Chords tab", "Assisted mode"),
    e(Act::ToggleWave, N, Key::W, "Waveform", "Assisted mode"),
    e(Act::ToggleSpec, N, Key::G, "Spectrogram", "Assisted mode"),
    e(Act::ToggleRoll, N, Key::P, "Piano roll", "Assisted mode"),
    e(Act::LiveSpec, N, Key::V, "Spectrogram / live spectrum", "Assisted mode"),
    e(Act::TogglePitch, N, Key::T, "Pitch & level row", "Assisted mode"),
    e(Act::Open, CM, Key::O, "Open audio", "File"),
    e(Act::Demo, CM, Key::D, "Load demo tune", "File"),
    e(Act::Save, CM, Key::S, "Save markers & notes", "File"),
];

/// The section to loop: between the two markers around `pos` (clamped to the first/last pair).
/// With fewer than two markers the file start/end stand in for the missing one.
fn marker_section(markers: &[Marker], pos: f64, dur: f64) -> (f64, f64) {
    let i = markers.iter().rposition(|m| m.t <= pos + 0.05);
    if markers.len() >= 2 {
        let i = i.unwrap_or(0).min(markers.len() - 2);
        (markers[i].t, markers[i + 1].t)
    } else {
        (i.map(|i| markers[i].t).unwrap_or(0.0), markers.get(i.map_or(0, |i| i + 1)).map(|m| m.t).unwrap_or(dur))
    }
}

/// Display text for an action's shortcut, e.g. "⌘O".
fn keytext(ctx: &egui::Context, a: Act) -> String {
    KEYS.iter().find(|k| k.act == a).map(|k| shown(ctx, k)).unwrap_or_default()
}
fn shown(_ctx: &egui::Context, k: &Entry) -> String {
    let mac = cfg!(target_os = "macos");
    let mut t = String::new();
    if k.mods.command { t += if mac { "⌘" } else { "Ctrl+" }; }
    if k.mods.alt { t += if mac { "⌥" } else { "Alt+" }; }
    if k.mods.shift { t += if mac { "⇧" } else { "Shift+" }; }
    t += match k.key {
        Key::ArrowLeft => "←", Key::ArrowRight => "→", Key::ArrowUp => "↑", Key::ArrowDown => "↓",
        Key::Escape => "Esc", Key::Backspace => "⌫", Key::OpenBracket => "[", Key::CloseBracket => "]",
        Key::Equals => "=", Key::Minus => "-", Key::Comma => ",", Key::Period => ".", Key::Questionmark => "?",
        Key::Num0 => "0", Key::Num1 => "1", Key::Num2 => "2", Key::Num3 => "3", Key::Num4 => "4",
        other => other.name(),
    };
    t
}
fn tip(ctx: &egui::Context, text: &str, a: Act) -> String { format!("{text}  ({})", keytext(ctx, a)) }

/// Most specific shortcuts first: egui matches Shift/Alt logically, so Shift+L must be tried before L.
fn sorted_keys() -> Vec<&'static Entry> {
    let mut v: Vec<_> = KEYS.iter().collect();
    v.sort_by_key(|k| std::cmp::Reverse(k.mods.alt as u8 + k.mods.shift as u8 + k.mods.command as u8));
    v
}

/// App icon: dark rounded tile with three abstract sound bars.
fn icon() -> egui::IconData {
    const N: usize = 256;
    let bars = [(0.30f32, 0.13f32), (0.50, 0.30), (0.70, 0.20)]; // (x, half-height)
    let mut rgba = vec![0u8; N * N * 4];
    for y in 0..N {
        for x in 0..N {
            let (fx, fy) = ((x as f32 + 0.5) / N as f32, (y as f32 + 0.5) / N as f32);
            let (dx, dy) = ((fx - 0.5).abs() - 0.32, (fy - 0.5).abs() - 0.32);
            let d = (dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - 0.18) * N as f32;
            let a = (0.5 - d).clamp(0.0, 1.0);
            if a == 0.0 { continue; }
            let mut c = [22.0f32, 24.0, 30.0];
            for (bx, h) in bars {
                let r = 0.055;
                let py = fy.clamp(0.5 - (h - r), 0.5 + (h - r));
                let cov = (0.5 - ((fx - bx).hypot(fy - py) - r) * N as f32).clamp(0.0, 1.0);
                for (k, t) in [132.0f32, 150.0, 178.0].iter().enumerate() { c[k] += (t - c[k]) * cov; }
            }
            rgba[(y * N + x) * 4..][..4].copy_from_slice(&[c[0] as u8, c[1] as u8, c[2] as u8, (a * 255.0) as u8]);
        }
    }
    egui::IconData { rgba, width: N as u32, height: N as u32 }
}

#[derive(Clone, Serialize, Deserialize)]
struct Marker { t: f64, name: String }

#[derive(Serialize, Deserialize, Default)]
struct Sidecar {
    markers: Vec<Marker>,
    notes: String,
    loop_a: f64,
    loop_b: f64,
    looping: bool,
    speed: f32,
    pitch: f32,
}

/// Minimal: waveform, markers, loop, speed. Assisted: adds analysis (spectrogram, piano roll, chords), pitch and notes.
#[derive(PartialEq, Clone, Copy)]
enum Mode { Minimal, Assisted }

#[derive(PartialEq, Clone, Copy)]
enum Tab { Markers, Eq, Chords, Notes }

struct App {
    player: Player,
    picker: fn() -> Option<PathBuf>,
    separate: fn(PathBuf) -> Result<Audio, String>,
    audio: Option<Arc<Audio>>,
    path: Option<PathBuf>,
    name: String,
    analysis: Option<Analysis>,
    spec_tex: Option<egui::TextureHandle>,
    rx: Option<mpsc::Receiver<Analysis>>,
    bass_rx: Option<mpsc::Receiver<Result<Audio, String>>>,
    bass_started: bool,
    loader: Option<mpsc::Receiver<Result<Audio, String>>>,
    p: Params,
    pos: f64,
    level: f32,
    vstart: f64,
    vlen: f64,
    sel: Option<(f64, f64)>,
    anchor: f64,
    follow: bool,
    show_wave: bool,
    show_spec: bool,
    show_roll: bool,
    show_tuning: bool,
    mode: Mode,
    show_eq: bool,
    show_help: bool,
    keys: Vec<&'static Entry>,
    live_spec: bool,
    semis: i32,
    cents: f32,
    markers: Vec<Marker>,
    notes_text: String,
    tab: Tab,
    dirty: bool,
    last_save: Instant,
    status: String,
    planner: rustfft::FftPlanner<f32>,
    // screenshot mode
    shot: Option<PathBuf>,
    frame: u32,
    shot_sent: bool,
}

/// Everything the app needs from the operating system, so tests can substitute it.
struct Os {
    player: Player,
    pick: fn() -> Option<PathBuf>,
    separate: fn(PathBuf) -> Result<Audio, String>,
}

fn fmt_time(t: f64) -> String {
    let t = t.max(0.0);
    format!("{}:{:05.2}", (t / 60.0) as u32, t % 60.0)
}

impl App {
    fn new(os: Os, shot: Option<PathBuf>, open: Option<PathBuf>) -> Self {
        let Os { player, pick: picker, separate } = os;
        let status = player.status.clone();
        let mut a = App {
            player, picker, separate, audio: None, path: None, name: String::new(), analysis: None, spec_tex: None, rx: None, bass_rx: None, bass_started: false, loader: None,
            p: Params::default(), pos: 0.0, level: 0.0, vstart: 0.0, vlen: 10.0, sel: None, anchor: 0.0, follow: true,
            show_wave: true, show_spec: true, show_roll: true, show_tuning: true, show_eq: false, show_help: false, keys: sorted_keys(), mode: if shot.is_some() { Mode::Assisted } else { Mode::Minimal }, live_spec: false, semis: 0, cents: 0.0,
            markers: vec![], notes_text: String::new(), tab: Tab::Markers, dirty: false, last_save: Instant::now(),
            status, planner: rustfft::FftPlanner::new(), shot, frame: 0, shot_sent: false,
        };
        match open {
            Some(p) => a.open(p),
            None => {
                if a.shot.is_some() { a.load_demo(); }
            }
        }
        a
    }

    fn open(&mut self, path: PathBuf) {
        let (tx, rx) = mpsc::channel();
        let p = path.clone();
        std::thread::spawn(move || { let _ = tx.send(audio::decode(&p)); });
        self.loader = Some(rx);
        self.status = format!("Loading {}…", path.display());
        self.path = Some(path);
    }

    fn load_demo(&mut self) {
        self.save_sidecar();
        self.path = None;
        self.install(audio::demo(), "Demo tune (synthesized)".into());
        self.markers = vec![
            Marker { t: 0.0, name: "Intro".into() }, Marker { t: 8.0, name: "Verse".into() }, Marker { t: 16.0, name: "Chorus".into() },
        ];
        self.p.loop_a = 4.0; self.p.loop_b = 8.0;
        self.notes_text = "Demo notes: chords go C – Am – F – G.\nUse M to drop a marker, L to toggle the loop.".into();
    }

    fn install(&mut self, au: Audio, name: String) {
        let au = Arc::new(au);
        self.player.set_audio(au.clone());
        self.vstart = 0.0;
        self.vlen = au.dur().min(30.0);
        self.sel = None;
        self.pos = 0.0;
        self.markers.clear();
        self.notes_text.clear();
        self.analysis = None;
        self.spec_tex = None;
        self.p.loop_a = 0.0; self.p.loop_b = au.dur(); self.p.looping = false;
        self.name = name;
        let (tx, rx) = mpsc::channel();
        let a2 = au.clone();
        std::thread::spawn(move || { let _ = tx.send(analysis::analyze(&a2)); });
        self.rx = Some(rx);
        self.bass_rx = None;
        self.bass_started = false;
        self.audio = Some(au);
        self.status = "Analysing notes and chords…".into();
    }

    fn sidecar_path(&self) -> Option<PathBuf> {
        self.path.as_ref().map(|p| { let mut s = p.clone().into_os_string(); s.push(".transcribe.json"); PathBuf::from(s) })
    }
    /// A loop is saved only while it is active; once cleared it is not persisted (or restored).
    fn save_sidecar(&mut self) {
        self.dirty = false;
        self.last_save = Instant::now();
        if let (Some(sp), Some(_)) = (self.sidecar_path(), &self.audio) {
            let sc = Sidecar { markers: self.markers.clone(), notes: self.notes_text.clone(), loop_a: if self.p.looping { self.p.loop_a } else { 0.0 }, loop_b: if self.p.looping { self.p.loop_b } else { 0.0 }, looping: self.p.looping, speed: self.p.speed, pitch: self.p.pitch };
            if let Ok(j) = serde_json::to_string_pretty(&sc) { let _ = std::fs::write(sp, j); }
        }
    }
    fn load_sidecar(&mut self) {
        if let Some(sp) = self.sidecar_path() {
            if let Some(sc) = std::fs::read_to_string(sp).ok().and_then(|s| serde_json::from_str::<Sidecar>(&s).ok()) {
                self.markers = sc.markers; self.notes_text = sc.notes;
                if sc.looping && sc.loop_b > sc.loop_a { self.p.loop_a = sc.loop_a; self.p.loop_b = sc.loop_b; self.p.looping = sc.looping; }
                self.p.speed = if sc.speed > 0.0 { sc.speed } else { 1.0 };
                self.p.pitch = sc.pitch;
                self.semis = sc.pitch.round() as i32;
                self.cents = (sc.pitch - self.semis as f32) * 100.0;
            }
        }
    }

    fn dur(&self) -> f64 { self.audio.as_ref().map(|a| a.dur()).unwrap_or(0.0) }

    fn seek(&mut self, t: f64) {
        let t = t.clamp(0.0, self.dur());
        let mut s = self.player.shared.lock().unwrap();
        s.seek = Some(t);
        s.pos = t;
        self.pos = t;
    }
    fn toggle_play(&mut self) {
        if self.audio.is_none() { return; }
        let at_end = self.pos >= self.dur() - 0.05;
        if at_end { self.seek(0.0); }
        let mut s = self.player.shared.lock().unwrap();
        s.p.playing = !s.p.playing;
        self.p.playing = s.p.playing;
    }
    fn stop(&mut self) {
        self.player.shared.lock().unwrap().p.playing = false;
        self.p.playing = false;
        self.seek(self.sel.map(|s| s.0).unwrap_or(0.0));
    }
    fn add_marker(&mut self, t: f64) {
        let n = self.markers.len() + 1;
        self.markers.push(Marker { t, name: format!("Marker {n}") });
        self.markers.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap());
        self.dirty = true;
    }
    fn set_loop(&mut self, a: f64, b: f64) {
        self.p.loop_a = a.min(b); self.p.loop_b = a.max(b); self.p.looping = true; self.dirty = true;
    }
    fn jump_marker(&mut self, dir: i32) {
        let t = self.pos;
        let m = if dir > 0 { self.markers.iter().find(|m| m.t > t + 0.05).map(|m| m.t) } else { self.markers.iter().rev().find(|m| m.t < t - 0.5).map(|m| m.t) };
        self.seek(m.unwrap_or(if dir > 0 { self.dur() } else { 0.0 }));
    }

    fn clamp_view(&mut self) {
        let d = self.dur().max(0.01);
        self.vlen = self.vlen.clamp(0.5f64.min(d), d);
        self.vstart = self.vstart.clamp(0.0, d - self.vlen);
    }
    fn zoom(&mut self, factor: f64, focus: f64) {
        let rel = (focus - self.vstart) / self.vlen;
        self.vlen *= factor;
        self.clamp_view();
        self.vstart = focus - rel * self.vlen;
        self.clamp_view();
    }
    fn x_of(&self, t: f64, r: Rect) -> f32 { r.left() + ((t - self.vstart) / self.vlen) as f32 * r.width() }
    fn t_of(&self, x: f32, r: Rect) -> f64 { self.vstart + ((x - r.left()) / r.width()) as f64 * self.vlen }

    // ---------- timeline panels ----------
    /// Handles mouse input shared by all time panels. `r` is the time area.
    fn time_input(&mut self, ui: &mut egui::Ui, r: Rect, id: &str) -> egui::Response {
        let resp = ui.interact(r, ui.id().with(id), Sense::click_and_drag());
        if let Some(pp) = resp.interact_pointer_pos() {
            let t = self.t_of(pp.x, r).clamp(0.0, self.dur());
            if resp.drag_started() { self.anchor = t; }
            if resp.dragged() && (t - self.anchor).abs() > 0.02 { self.sel = Some((self.anchor.min(t), self.anchor.max(t))); }
            if resp.clicked() { self.sel = None; self.seek(t); }
        }
        if let Some(h) = resp.hover_pos().filter(|_| resp.hovered()) {
            let (sc, zoomd, shift) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta(), i.modifiers.shift));
            let tf = self.t_of(h.x, r);
            if zoomd != 1.0 { self.zoom(1.0 / zoomd as f64, tf); }
            else if sc.y != 0.0 && !shift { self.zoom((-sc.y as f64 * 0.005).exp(), tf); }
            let pan = if shift { sc.y } else { sc.x };
            if pan != 0.0 { self.vstart -= pan as f64 / r.width() as f64 * self.vlen; self.clamp_view(); }
        }
        let tclick = resp.hover_pos().map(|h| self.t_of(h.x, r));
        resp.clone().context_menu(|ui| {
            if let Some(t) = tclick {
                if ui.button("Add marker here").clicked() { self.add_marker(t.clamp(0.0, self.dur())); ui.close_menu(); }
                if ui.button("Play from here").clicked() { self.seek(t); self.player.shared.lock().unwrap().p.playing = true; ui.close_menu(); }
            }
            if let Some((a, b)) = self.sel {
                if ui.button("Loop selection").clicked() { self.set_loop(a, b); ui.close_menu(); }
            }
        });
        resp
    }

    fn overlays(&self, ui: &egui::Ui, r: Rect, clip: Rect) {
        let p = ui.painter_at(clip);
        if self.p.looping {
            let (xa, xb) = (self.x_of(self.p.loop_a, r), self.x_of(self.p.loop_b, r));
            let c = if self.p.looping { ACCENT.gamma_multiply(0.16) } else { Color32::from_rgba_unmultiplied(160, 160, 160, 18) };
            p.rect_filled(Rect::from_x_y_ranges(xa..=xb, r.y_range()), 0.0, c);
            let lc = if self.p.looping { ACCENT } else { MUTED };
            p.line_segment([pos2(xa, r.top()), pos2(xa, r.bottom())], Stroke::new(1.0, lc));
            p.line_segment([pos2(xb, r.top()), pos2(xb, r.bottom())], Stroke::new(1.0, lc));
        }
        if let Some((a, b)) = self.sel {
            p.rect_filled(Rect::from_x_y_ranges(self.x_of(a, r)..=self.x_of(b, r), r.y_range()), 0.0, Color32::from_white_alpha(26));
        }
        for m in &self.markers {
            let x = self.x_of(m.t, r);
            if x < r.left() - 1.0 || x > r.right() + 1.0 { continue; }
            p.line_segment([pos2(x, r.top()), pos2(x, r.bottom())], Stroke::new(1.0, MARKER));
        }
        let x = self.x_of(self.pos, r);
        if x >= r.left() && x <= r.right() {
            p.line_segment([pos2(x, r.top()), pos2(x, r.bottom())], Stroke::new(1.5, TEXT));
        }
    }

    fn ruler(&self, ui: &mut egui::Ui, r: Rect) {
        let p = ui.painter_at(r);
        p.rect_filled(r, 0.0, PANEL);
        let steps = [0.05, 0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0];
        let step = steps.iter().copied().find(|s| (*s / self.vlen) as f32 * r.width() > 70.0).unwrap_or(600.0);
        let mut t = (self.vstart / step).ceil() * step;
        while t < self.vstart + self.vlen {
            let x = self.x_of(t, r);
            p.line_segment([pos2(x, r.bottom() - 6.0), pos2(x, r.bottom())], Stroke::new(1.0, MUTED));
            p.text(pos2(x + 3.0, r.top() + 1.0), Align2::LEFT_TOP, fmt_time(t), FontId::proportional(10.0), MUTED);
            t += step;
        }
        for m in &self.markers {
            let x = self.x_of(m.t, r);
            if x < r.left() || x > r.right() { continue; }
            let tri = vec![pos2(x - 4.0, r.bottom() - 8.0), pos2(x + 4.0, r.bottom() - 8.0), pos2(x, r.bottom())];
            p.add(egui::Shape::convex_polygon(tri, MARKER, Stroke::NONE));
            p.text(pos2(x + 5.0, r.bottom() - 10.0), Align2::LEFT_BOTTOM, &m.name, FontId::proportional(10.0), MARKER);
        }
    }

    fn waveform(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let tr = Rect::from_min_max(pos2(rect.left() + GUTTER, rect.top()), rect.max);
        let rr = Rect::from_min_size(tr.min, vec2(tr.width(), 18.0));
        self.ruler(ui, rr);
        let wr = Rect::from_min_max(pos2(tr.left(), rr.bottom()), tr.max);
        let p = ui.painter_at(rect);
        p.rect_filled(Rect::from_min_max(rect.min, pos2(rect.right(), rr.bottom())), 0.0, PANEL);
        p.rect_filled(wr, 0.0, BG);
        p.rect_filled(Rect::from_min_max(pos2(rect.left(), rr.bottom()), pos2(wr.left(), rect.bottom())), 0.0, PANEL);
        p.text(pos2(rect.left() + 6.0, rr.bottom() + 4.0), Align2::LEFT_TOP, "WAVE", FontId::proportional(9.5), MUTED);
        let mid = wr.center().y;
        p.line_segment([pos2(wr.left(), mid), pos2(wr.right(), mid)], Stroke::new(1.0, Color32::from_gray(50)));
        if let Some(au) = self.audio.clone() {
            let sr = au.sr as f64;
            let h = wr.height() * 0.46;
            let mut shapes = Vec::with_capacity(wr.width() as usize);
            let w = wr.width() as usize;
            for px in 0..w {
                let i0 = ((self.vstart + px as f64 / w as f64 * self.vlen) * sr) as usize;
                let i1 = (((self.vstart + (px + 1) as f64 / w as f64 * self.vlen) * sr) as usize).max(i0 + 1);
                if i0 >= au.len() { break; }
                let (mut lo, mut hi) = (0f32, 0f32);
                if i1 - i0 > PEAK_BLOCK * 2 {
                    for b in au.peaks[(i0 / PEAK_BLOCK).min(au.peaks.len() - 1)..=(i1 / PEAK_BLOCK).min(au.peaks.len() - 1)].iter() { lo = lo.min(b.0); hi = hi.max(b.1); }
                } else {
                    for &v in &au.mono[i0..i1.min(au.len())] { lo = lo.min(v); hi = hi.max(v); }
                }
                let x = wr.left() + px as f32 + 0.5;
                shapes.push(egui::Shape::line_segment([pos2(x, mid - hi * h * 1.0), pos2(x, (mid - lo * h * 1.0).max(mid - hi * h * 1.0 + 1.0))], Stroke::new(1.0, ACCENT)));
            }
            ui.painter_at(wr).extend(shapes);
        }
        self.time_input(ui, wr, "wave");
        self.overlays(ui, wr, Rect::from_min_max(pos2(wr.left(), rr.top()), wr.max));
    }

    fn spectrum(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let tr = Rect::from_min_max(pos2(rect.left() + GUTTER, rect.top()), rect.max);
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 0.0, BG);
        p.rect_filled(Rect::from_min_max(rect.min, pos2(tr.left(), rect.bottom())), 0.0, PANEL);
        let fy = |f: f32| tr.bottom() - ((f / SPEC_FMIN).ln() / (SPEC_FMAX / SPEC_FMIN).ln()) * tr.height();
        if !self.live_spec {
            if let (Some(tex), Some(au)) = (&self.spec_tex, &self.audio) {
                let d = au.dur();
                let uv = Rect::from_min_max(pos2((self.vstart / d) as f32, 0.0), pos2(((self.vstart + self.vlen) / d) as f32, 1.0));
                p.image(tex.id(), tr, uv, Color32::WHITE);
            } else {
                p.text(tr.center(), Align2::CENTER_CENTER, "Analysing…", FontId::proportional(13.0), MUTED);
            }
            for f in [100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0] {
                let y = fy(f);
                p.line_segment([pos2(tr.left(), y), pos2(tr.left() + 6.0, y)], Stroke::new(1.0, MUTED));
                p.text(pos2(rect.left() + 6.0, y), Align2::LEFT_CENTER, if f >= 1000.0 { format!("{}k", f / 1000.0) } else { format!("{f}") }, FontId::proportional(10.0), MUTED);
            }
            self.time_input(ui, tr, "spec");
            self.overlays(ui, tr, rect);
        } else {
            // live analyser from what is currently being played
            let sr = self.audio.as_ref().map(|a| a.sr as f32).unwrap_or(44100.0);
            let samples: Vec<f32> = {
                let s = self.player.shared.lock().unwrap();
                (0..SCOPE).map(|k| s.scope[(s.scope_i + k) % SCOPE]).collect()
            };
            let fft = self.planner.plan_fft_forward(SCOPE);
            let mut buf: Vec<_> = samples.iter().enumerate().map(|(i, &v)| rustfft::num_complex::Complex::new(v * (0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / SCOPE as f32).cos()), 0.0)).collect();
            fft.process(&mut buf);
            let bars = (tr.width() / 5.0) as usize;
            let fmax = SPEC_FMAX.min(sr / 2.0 - 1.0);
            for b in 0..bars {
                let f0 = SPEC_FMIN * (fmax / SPEC_FMIN).powf(b as f32 / bars as f32);
                let f1 = SPEC_FMIN * (fmax / SPEC_FMIN).powf((b + 1) as f32 / bars as f32);
                let (i0, i1) = ((f0 * SCOPE as f32 / sr) as usize, ((f1 * SCOPE as f32 / sr) as usize).max((f0 * SCOPE as f32 / sr) as usize + 1));
                let m = buf[i0.min(SCOPE / 2 - 1)..i1.min(SCOPE / 2)].iter().fold(0f32, |a, c| a.max(c.norm()));
                let v = ((20.0 * (m / 50.0 + 1e-6).log10() + 60.0) / 60.0).clamp(0.0, 1.0);
                let x = tr.left() + b as f32 * 5.0;
                p.rect_filled(Rect::from_min_max(pos2(x, tr.bottom() - v * tr.height()), pos2(x + 4.0, tr.bottom())), 1.0, Color32::from_rgb(90, (150.0 + 100.0 * v) as u8, 240 - (120.0 * v) as u8));
            }
            for f in [100.0, 1000.0, 10000.0f32] {
                let x = tr.left() + ((f / SPEC_FMIN).ln() / (fmax / SPEC_FMIN).ln()) * tr.width();
                p.line_segment([pos2(x, tr.top()), pos2(x, tr.bottom())], Stroke::new(1.0, Color32::from_gray(50)));
                p.text(pos2(x + 2.0, tr.bottom() - 2.0), Align2::LEFT_BOTTOM, format!("{f} Hz"), FontId::proportional(10.0), MUTED);
            }
        }
        p.text(pos2(rect.left() + 6.0, rect.top() + 4.0), Align2::LEFT_TOP, if self.live_spec { "LIVE" } else { "SPECTRUM" }, FontId::proportional(11.0), MUTED);
    }

    fn piano_roll(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let tr = Rect::from_min_max(pos2(rect.left() + GUTTER, rect.top()), rect.max);
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 0.0, BG);
        let chord_h = 18.0;
        let cr = Rect::from_min_size(tr.min, vec2(tr.width(), chord_h));
        let gr = Rect::from_min_max(pos2(tr.left(), cr.bottom()), tr.max);
        // pitch range
        let (mut lo, mut hi) = (53i32, 77i32);
        if let Some(a) = &self.analysis {
            let ns = a.notes.iter().filter(|n| n.end >= self.vstart && n.start <= self.vstart + self.vlen);
            let (mn, mx) = ns.fold((i32::MAX, i32::MIN), |(a, b), n| (a.min(n.midi as i32), b.max(n.midi as i32)));
            if mn <= mx { lo = (mn - 2).min(mx - 14); hi = mx + 2; }
        }
        lo = lo.max(MIDI_LO as i32 - 2); hi = hi.min(MIDI_HI as i32 + 1).max(lo + 12);
        let rows = (hi - lo + 1) as f32;
        let rh = gr.height() / rows;
        let ry = |m: i32| gr.bottom() - (m - lo + 1) as f32 * rh;
        let black = |m: i32| matches!(m.rem_euclid(12), 1 | 3 | 6 | 8 | 10);
        for m in lo..=hi {
            let y = ry(m);
            let c = if black(m) { Color32::from_gray(24) } else { Color32::from_gray(34) };
            p.rect_filled(Rect::from_min_size(pos2(gr.left(), y), vec2(gr.width(), rh)), 0.0, c);
            if m % 12 == 0 { p.line_segment([pos2(gr.left(), y + rh), pos2(gr.right(), y + rh)], Stroke::new(1.0, Color32::from_gray(70))); }
        }
        // beat grid from ruler steps
        let kr = Rect::from_min_max(pos2(rect.left(), cr.bottom()), pos2(gr.left(), rect.bottom()));
        p.rect_filled(kr, 0.0, PANEL);
        let mut tone: Option<i32> = None;
        let kresp = ui.interact(kr, ui.id().with("keys"), Sense::click());
        for m in lo..=hi {
            let y = ry(m);
            let kk = Rect::from_min_size(pos2(kr.left(), y), vec2(if black(m) { GUTTER * 0.6 } else { GUTTER }, rh));
            p.rect_filled(kk.shrink2(vec2(0.0, 0.3)), 0.0, if black(m) { Color32::from_gray(15) } else { Color32::from_gray(225) });
            if m % 12 == 0 { p.text(pos2(kr.right() - 3.0, y + rh * 0.5), Align2::RIGHT_CENTER, note_name(m as u8), FontId::proportional(9.0).clone(), Color32::from_gray(60)); }
            if kresp.clicked() { if let Some(pp) = kresp.interact_pointer_pos() { if pp.y >= y && pp.y < y + rh { tone = Some(m); } } }
        }
        if let Some(m) = tone {
            let f = 440.0 * 2f32.powf((m - 69) as f32 / 12.0);
            self.player.shared.lock().unwrap().tone = (f, 0.5);
        }
        p.text(pos2(rect.left() + 6.0, rect.top() + 4.0), Align2::LEFT_TOP, "PIANO", FontId::proportional(9.5), MUTED);
        // chords strip
        p.rect_filled(cr, 0.0, PANEL);
        if let Some(a) = &self.analysis {
            for c in &a.chords {
                if c.end < self.vstart || c.start > self.vstart + self.vlen || c.name == "N" { continue; }
                let (x0, x1) = (self.x_of(c.start, tr).max(tr.left()), self.x_of(c.end, tr).min(tr.right()));
                let cell = Rect::from_x_y_ranges(x0..=x1, cr.y_range()).shrink2(vec2(0.5, 1.0));
                p.rect_filled(cell, 3.0, RAISED);
                p.with_clip_rect(cell).text(pos2(cell.left() + 4.0, cell.center().y), Align2::LEFT_CENTER, &c.name, FontId::proportional(12.0), Color32::WHITE);
            }
            let pp = ui.painter_at(gr);
            for n in a.notes.iter().filter(|n| n.end >= self.vstart && n.start <= self.vstart + self.vlen) {
                let m = n.midi as i32;
                if m < lo || m > hi { continue; }
                let nr = Rect::from_x_y_ranges(self.x_of(n.start, tr)..=self.x_of(n.end, tr).max(self.x_of(n.start, tr) + 2.0), ry(m)..=ry(m) + rh).shrink2(vec2(0.0, 0.6));
                let hue = (m % 12) as f32 / 12.0;
                let col: Color32 = egui::ecolor::Hsva::new(hue, 0.6, 0.55 + 0.4 * n.vel.clamp(0.0, 1.0), 1.0).into();
                pp.rect_filled(nr, 2.0, col);
                if n.start <= self.pos && self.pos <= n.end { pp.rect_stroke(nr, 2.0, Stroke::new(1.5, Color32::WHITE)); }
                if nr.width() > 24.0 && rh > 9.0 { pp.text(pos2(nr.left() + 3.0, nr.center().y), Align2::LEFT_CENTER, note_name(n.midi), FontId::proportional(9.0), Color32::BLACK); }
            }
        } else {
            p.text(gr.center(), Align2::CENTER_CENTER, "Detecting notes…", FontId::proportional(13.0), MUTED);
        }
        self.time_input(ui, gr, "roll");
        self.overlays(ui, gr, Rect::from_min_max(cr.min, gr.max));
    }

    // ---------- actions (shared by buttons and keyboard shortcuts) ----------
    fn open_dialog(&mut self) {
        if let Some(f) = (self.picker)() {
            self.save_sidecar();
            self.open(f);
        }
    }
    fn apply_pitch(&mut self) { self.p.pitch = self.semis as f32 + self.cents / 100.0; self.dirty = true; }
    fn insert_timestamp(&mut self) {
        self.notes_text.push_str(&format!("{}[{}] ", if self.notes_text.is_empty() || self.notes_text.ends_with('\n') { "" } else { "\n" }, fmt_time(self.pos)));
        self.dirty = true;
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if self.show_help && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) { self.show_help = false; return; }
        let typing = ctx.wants_keyboard_input();
        let mut fired = vec![];
        ctx.input_mut(|i| {
            for k in &self.keys {
                if typing && !k.mods.command { continue; }
                if i.consume_key(k.mods, k.key) { fired.push(k.act); }
            }
        });
        for a in fired { self.run(a); }
    }

    fn run(&mut self, a: Act) {
        use Act::*;
        let asst = self.mode == Mode::Assisted;
        let d = self.dur();
        let centre = self.vstart + self.vlen / 2.0;
        let pos = self.pos;
        match a {
            PlayPause => self.toggle_play(),
            Stop => self.stop(),
            PrevMarker => self.jump_marker(-1),
            NextMarker => self.jump_marker(1),
            SeekBack => self.seek(pos - 2.0),
            SeekFwd => self.seek(pos + 2.0),
            SeekBackBig => self.seek(pos - 10.0),
            SeekFwdBig => self.seek(pos + 10.0),
            Start => self.seek(0.0),
            End => self.seek(d),
            Loop => { self.p.looping = !self.p.looping; self.dirty = true; }
            SetLoopA if d > 0.0 => { self.p.loop_a = pos; if self.p.loop_b <= pos { self.p.loop_b = d; } self.p.looping = true; self.dirty = true; }
            SetLoopB if d > 0.0 => { self.p.loop_b = pos; if self.p.loop_a >= pos { self.p.loop_a = 0.0; } self.p.looping = true; self.dirty = true; }
            LoopSel => if let Some((x, y)) = self.sel { self.set_loop(x, y) },
            LoopWhole => { self.p.loop_a = 0.0; self.p.loop_b = d; self.dirty = true; }
            LoopSection if self.p.looping => { self.p.looping = false; self.dirty = true; }
            LoopSection if d > 0.0 => {
                let (start, end) = marker_section(&self.markers, pos, d);
                self.set_loop(start, end);
                self.seek(start);
            }
            AddMarker if d > 0.0 => self.add_marker(pos),
            DelMarker => {
                let near = self.markers.iter().enumerate().min_by(|x, y| (x.1.t - pos).abs().total_cmp(&(y.1.t - pos).abs())).map(|x| x.0);
                if let Some(i) = near { self.markers.remove(i); self.dirty = true; }
            }
            ZoomIn => self.zoom(0.6, centre),
            ZoomOut => self.zoom(1.6, centre),
            Fit => { self.vstart = 0.0; self.vlen = d; }
            PanLeft => { self.vstart -= self.vlen * 0.2; self.clamp_view(); }
            PanRight => { self.vstart += self.vlen * 0.2; self.clamp_view(); }
            SpeedUp => { self.p.speed = (self.p.speed + 0.05).min(2.0); self.dirty = true; }
            SpeedDown => { self.p.speed = (self.p.speed - 0.05).max(0.25); self.dirty = true; }
            SpeedReset => { self.p.speed = 1.0; self.dirty = true; }
            PitchUp => { self.semis = (self.semis + 1).min(12); self.apply_pitch(); }
            PitchDown => { self.semis = (self.semis - 1).max(-12); self.apply_pitch(); }
            CentsUp => { self.cents = (self.cents + 5.0).min(50.0); self.apply_pitch(); }
            CentsDown => { self.cents = (self.cents - 5.0).max(-50.0); self.apply_pitch(); }
            PitchReset => { self.semis = 0; self.cents = 0.0; self.apply_pitch(); }
            VolUp => self.p.volume = (self.p.volume + 0.05).min(1.5),
            VolDown => self.p.volume = (self.p.volume - 0.05).max(0.0),
            VocalCut => self.p.vocal_cut = !self.p.vocal_cut,
            Mono => self.p.mono = !self.p.mono,
            BassFocus => self.p.bass_focus = !self.p.bass_focus,
            EqFlat => self.p.eq = [0.0; 5],
            Open => self.open_dialog(),
            Demo => self.load_demo(),
            Save => self.save_sidecar(),
            Timestamp => { self.tab = Tab::Notes; self.insert_timestamp(); }
            Help => self.show_help = !self.show_help,
            ToggleMode => self.mode = if asst { Mode::Minimal } else { Mode::Assisted },
            ToggleEq => self.show_eq = !self.show_eq,
            ToggleFollow => self.follow = !self.follow,
            ToggleWave if asst => self.show_wave = !self.show_wave,
            ToggleSpec if asst => self.show_spec = !self.show_spec,
            ToggleRoll if asst => self.show_roll = !self.show_roll,
            TogglePitch if asst => self.show_tuning = !self.show_tuning,
            LiveSpec if asst => self.live_spec = !self.live_spec,
            TabMarkers => self.tab = Tab::Markers,
            TabNotes => self.tab = Tab::Notes,
            TabEq => { self.show_eq = true; self.tab = Tab::Eq; }
            TabChords if asst => self.tab = Tab::Chords,
            _ => {}
        }
    }

    // ---------- side panels ----------
    fn markers_tab(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let k = keytext(ui.ctx(), Act::AddMarker);
            if ui.button(format!("+ Add at playhead   {k}")).clicked() { let t = self.pos; self.add_marker(t); }
        });
        if self.markers.is_empty() { ui.label(egui::RichText::new("No markers yet.").color(MUTED)); }
        else { ui.label(egui::RichText::new("▶ jump · ⟲ loop to next marker").size(11.0).color(MUTED)); }
        ui.separator();
        let mut del = None;
        let mut act: Option<(usize, u8)> = None;
        let dur = self.dur();
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (i, m) in self.markers.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    if ui.small_button("▶").on_hover_text(format!("Go to marker  ({} / {})", keytext(ui.ctx(), Act::PrevMarker), keytext(ui.ctx(), Act::NextMarker))).clicked() { act = Some((i, 0)); }
                    if ui.small_button("⟲").on_hover_text(format!("Loop this section  ({})", keytext(ui.ctx(), Act::LoopSection))).clicked() { act = Some((i, 1)); }
                    ui.label(egui::RichText::new(fmt_time(m.t)).monospace());
                    if ui.add(egui::TextEdit::singleline(&mut m.name).desired_width(90.0)).changed() { self.dirty = true; }
                    if ui.small_button("✖").on_hover_text(format!("Delete marker  ({} deletes the nearest)", keytext(ui.ctx(), Act::DelMarker))).clicked() { del = Some(i); }
                });
            }
        });
        if let Some(i) = del { self.markers.remove(i); self.dirty = true; }
        if let Some((i, k)) = act {
            let t = self.markers[i].t;
            if k == 0 { self.seek(t); } else {
                let end = self.markers.get(i + 1).map(|m| m.t).unwrap_or(dur);
                self.set_loop(t, end);
                self.seek(t);
            }
        }
    }

    fn eq_tab(&mut self, ui: &mut egui::Ui) {
        caption(ui, "Equaliser");
        ui.horizontal(|ui| {
            for (i, f) in ["80", "250", "1k", "4k", "10k"].iter().enumerate() {
                ui.vertical(|ui| {
                    ui.add(egui::Slider::new(&mut self.p.eq[i], -12.0..=12.0).vertical().show_value(false));
                    ui.label(format!("{}\n{:+.0}dB", f, self.p.eq[i]));
                });
            }
        });
        if ui.button("Flat").on_hover_text(tip(ui.ctx(), "Flatten EQ", Act::EqFlat)).clicked() { self.p.eq = [0.0; 5]; }
        ui.separator();
        caption(ui, "Output");
        ui.add(egui::Slider::new(&mut self.p.volume, 0.0..=1.5).text(format!("Volume ({}/{})", keytext(ui.ctx(), Act::VolDown), keytext(ui.ctx(), Act::VolUp))));
        ui.checkbox(&mut self.p.vocal_cut, format!("Reduce centre (vocals)   {}", keytext(ui.ctx(), Act::VocalCut)));
        let wait = if self.bass_rx.is_some() { " (separating…)" } else { "" };
        ui.checkbox(&mut self.p.bass_focus, format!("Bass focus{wait}   {}", keytext(ui.ctx(), Act::BassFocus)));
        ui.checkbox(&mut self.p.mono, format!("Mono   {}", keytext(ui.ctx(), Act::Mono)));
    }

    fn chords_tab(&mut self, ui: &mut egui::Ui) {
        let mut go = None;
        let Some(a) = &self.analysis else { ui.label("Analysing…"); return; };
        let list: Vec<_> = a.chords.iter().filter(|c| c.name != "N").collect();
        ui.label(format!("{} chord changes detected (estimates)", list.len()));
        egui::ScrollArea::vertical().show_rows(ui, 20.0, list.len(), |ui, range| {
            for c in &list[range] {
                let on = self.pos >= c.start && self.pos < c.end;
                if ui.selectable_label(on, format!("{}   {}", fmt_time(c.start), c.name)).clicked() { go = Some(c.start); }
            }
        });
        if let Some(t) = go { self.seek(t); }
    }

    fn notes_tab(&mut self, ui: &mut egui::Ui) {
        if ui.button(format!("Insert timestamp   {}", keytext(ui.ctx(), Act::Timestamp))).clicked() { self.insert_timestamp(); }
        let h = ui.available_height();
        egui::ScrollArea::vertical().max_height(h).show(ui, |ui| {
            if ui.add_sized(ui.available_size(), egui::TextEdit::multiline(&mut self.notes_text).hint_text("Write your transcription notes here…")).changed() { self.dirty = true; }
        });
    }

    fn current_info(&self) -> String {
        let Some(a) = &self.analysis else { return String::new() };
        let chord = a.chords.iter().find(|c| self.pos >= c.start && self.pos < c.end).map(|c| c.name.clone()).unwrap_or_default();
        let mut notes: Vec<u8> = a.notes.iter().filter(|n| self.pos >= n.start && self.pos <= n.end).map(|n| n.midi).collect();
        notes.sort();
        format!("Chord: {}   Notes: {}", if chord.is_empty() || chord == "N" { "–".into() } else { chord }, notes.iter().map(|&m| note_name(m)).collect::<Vec<_>>().join(" "))
    }
}

impl App {
    /// One frame of the whole UI (called from `shell.rs`; tests call it with a headless context).
    fn frame_ui(&mut self, ctx: &egui::Context) {
        self.frame += 1;
        if self.shot.is_some() { ctx.request_repaint(); } else if self.p.playing || self.loader.is_some() || self.rx.is_some() || self.bass_rx.is_some() { ctx.request_repaint(); } else { ctx.request_repaint_after(std::time::Duration::from_millis(100)); }

        // pull state from the audio thread
        {
            let s = self.player.shared.lock().unwrap();
            self.p.playing = s.p.playing;
            self.pos = s.pos;
            self.level = s.level;
        }
        // finished loading / analysis
        if let Some(rx) = &self.loader {
            if let Ok(res) = rx.try_recv() {
                self.loader = None;
                match res {
                    Ok(au) => {
                        let name = self.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                        self.install(au, name);
                        self.load_sidecar();
                    }
                    Err(e) => { self.status = format!("Could not open: {e}"); self.path = None; }
                }
            }
        }
        if let Some(rx) = &self.rx {
            if let Ok(a) = rx.try_recv() {
                self.spec_tex = Some(ctx.load_texture("spec", a.spec.clone(), egui::TextureOptions::LINEAR));
                self.analysis = Some(a);
                self.rx = None;
                self.status = "Ready".into();
            }
        }
        if self.p.bass_focus && !self.bass_started {
            match self.path.clone() {
                Some(path) => {
                    self.bass_started = true;
                    let (tx, rx) = mpsc::channel();
                    let separate = self.separate;
                    std::thread::spawn(move || { let _ = tx.send(separate(path)); });
                    self.bass_rx = Some(rx);
                    self.status = "Separating bass with Demucs (first run downloads the model; can take minutes)…".into();
                }
                None => { self.p.bass_focus = false; self.status = "Bass focus needs a file on disk".into(); }
            }
        }
        if let Some(rx) = &self.bass_rx {
            if let Ok(r) = rx.try_recv() {
                self.bass_rx = None;
                match r {
                    Ok(b) => { self.player.set_bass(Arc::new(b)); self.status = "Bass stem ready".into(); }
                    Err(e) => { self.status = format!("Bass separation failed: {e}"); self.p.bass_focus = false; self.bass_started = false; }
                }
            }
        }
        if let Some(f) = ctx.input(|i| i.raw.dropped_files.first().and_then(|f| f.path.clone())) { self.open(f); }

        self.shortcuts(ctx);

        // follow playhead
        if self.follow && self.p.playing && self.pos > self.vstart + self.vlen * 0.95 { self.vstart = self.pos - self.vlen * 0.05; self.clamp_view(); }
        if self.follow && self.p.playing && self.pos < self.vstart { self.vstart = self.pos; self.clamp_view(); }
        self.clamp_view();

        // ---- UI ----
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(if self.name.is_empty() { "Scribe – drop an audio file to start".into() } else { format!("{} – Scribe", self.name) }));
        let assisted = self.mode == Mode::Assisted;
        let bar = egui::Frame::none().fill(PANEL).inner_margin(egui::Margin::symmetric(16.0, 12.0));
        egui::TopBottomPanel::top("transport").frame(bar).show(ctx, |ui| {
            ui.horizontal(|ui| {
                if ui.button("Open").on_hover_text(tip(ctx, "Open audio", Act::Open)).clicked() { self.open_dialog(); }
                ui.menu_button("More", |ui| {
                    if ui.add(egui::Button::new("Load demo tune").shortcut_text(keytext(ctx, Act::Demo))).clicked() { ui.close_menu(); self.load_demo(); }
                    if ui.add(egui::Button::new("Save markers & notes").shortcut_text(keytext(ctx, Act::Save))).clicked() { ui.close_menu(); self.save_sidecar(); }
                    if ui.add(egui::Button::new("Keyboard shortcuts").shortcut_text(keytext(ctx, Act::Help))).clicked() { ui.close_menu(); self.show_help = true; }
                    ui.separator();
                    let lbl = |t: &str, a: Act| format!("{t}   {}", keytext(ctx, a));
                    ui.checkbox(&mut self.follow, lbl("Follow playhead", Act::ToggleFollow));
                    ui.checkbox(&mut self.show_eq, lbl("EQ panel", Act::ToggleEq));
                    if assisted {
                        ui.checkbox(&mut self.show_tuning, lbl("Pitch & level", Act::TogglePitch));
                        ui.checkbox(&mut self.show_wave, lbl("Waveform", Act::ToggleWave));
                        ui.checkbox(&mut self.show_spec, lbl("Spectrogram", Act::ToggleSpec));
                        ui.checkbox(&mut self.show_roll, lbl("Piano roll", Act::ToggleRoll));
                    }
                });
                ui.add_space(12.0);
                if ui.button("⏮").on_hover_text(tip(ctx, "Previous marker", Act::PrevMarker)).clicked() { self.jump_marker(-1); }
                let play = egui::Button::new(egui::RichText::new(if self.p.playing { "⏸" } else { "▶" }).size(16.0).color(Color32::BLACK)).fill(ACCENT).rounding(20.0).min_size(vec2(40.0, 40.0));
                if ui.add(play).on_hover_text(tip(ctx, "Play / pause", Act::PlayPause)).clicked() { self.toggle_play(); }
                if ui.button("⏹").on_hover_text(tip(ctx, "Stop", Act::Stop)).clicked() { self.stop(); }
                if ui.button("⏭").on_hover_text(tip(ctx, "Next marker", Act::NextMarker)).clicked() { self.jump_marker(1); }
                ui.add_space(8.0);
                ui.label(egui::RichText::new(fmt_time(self.pos)).monospace().size(24.0));
                ui.label(egui::RichText::new(format!("/ {}", fmt_time(self.dur()))).monospace().size(14.0).color(MUTED));
                ui.add_space(8.0);
                if ui.selectable_label(self.p.looping, "Loop").on_hover_text(tip(ctx, "Loop on / off", Act::Loop)).clicked() { self.run(Act::Loop); }
                if ui.add_enabled(self.sel.is_some(), egui::Button::new("Loop selection")).on_hover_text(tip(ctx, "Loop the selection", Act::LoopSel)).clicked() { self.run(Act::LoopSel); }
                if ui.button("Whole file").on_hover_text(tip(ctx, "Loop the whole file", Act::LoopWhole)).clicked() { self.run(Act::LoopWhole); }
                if self.p.looping { ui.label(egui::RichText::new(format!("{} – {}", fmt_time(self.p.loop_a), fmt_time(self.p.loop_b))).monospace().color(MUTED)); }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("?").on_hover_text(tip(ctx, "Keyboard shortcuts", Act::Help)).clicked() { self.show_help = !self.show_help; }
                    ui.selectable_value(&mut self.mode, Mode::Assisted, "Assisted").on_hover_text(tip(ctx, "Switch mode", Act::ToggleMode));
                    ui.selectable_value(&mut self.mode, Mode::Minimal, "Minimal").on_hover_text(tip(ctx, "Switch mode", Act::ToggleMode));
                    ui.add_space(8.0);
                    if ui.button("Fit").on_hover_text(tip(ctx, "Fit whole file", Act::Fit)).clicked() { self.run(Act::Fit); }
                    if ui.button("−").on_hover_text(tip(ctx, "Zoom out", Act::ZoomOut)).clicked() { self.run(Act::ZoomOut); }
                    if ui.button("+").on_hover_text(tip(ctx, "Zoom in", Act::ZoomIn)).clicked() { self.run(Act::ZoomIn); }
                });
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let mut sp = self.p.speed * 100.0;
                caption(ui, "Speed");
                if ui.add(egui::Slider::new(&mut sp, 25.0..=200.0).suffix("%").integer()).changed() { self.p.speed = sp / 100.0; self.dirty = true; }
                if ui.small_button("Reset").on_hover_text(tip(ctx, "Reset speed", Act::SpeedReset)).clicked() { self.run(Act::SpeedReset); }
                if assisted && self.show_tuning {
                    ui.add_space(12.0);
                    caption(ui, "Pitch");
                    let mut ch = ui.add(egui::Slider::new(&mut self.semis, -12..=12).suffix(" st")).changed();
                    ch |= ui.add(egui::Slider::new(&mut self.cents, -50.0..=50.0).suffix(" ¢").integer()).changed();
                    if ui.small_button("Reset").on_hover_text(tip(ctx, "Reset pitch", Act::PitchReset)).clicked() { self.semis = 0; self.cents = 0.0; ch = true; }
                    if ch { self.apply_pitch(); }
                    ui.add_space(12.0);
                    caption(ui, "Level");
                    let (r, _) = ui.allocate_exact_size(vec2(60.0, 6.0), Sense::hover());
                    ui.painter().rect_filled(r, 3.0, BORDER);
                    ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(r.width() * self.level.min(1.0), r.height())), 3.0, if self.level > 1.0 { Color32::RED } else { ACCENT });
                }
            });
        });

        egui::TopBottomPanel::bottom("status").frame(egui::Frame::none().fill(PANEL).inner_margin(egui::Margin::symmetric(12.0, 5.0))).show(ctx, |ui| {
            ui.horizontal(|ui| {
                if assisted { ui.label(self.current_info()); }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new(&self.status).weak());
                    if let Some(a) = &self.audio { ui.label(egui::RichText::new(format!("{} Hz", a.sr)).weak()); }
                    ui.label(egui::RichText::new(format!("{} shortcuts", keytext(ctx, Act::Help))).small().color(MUTED));
                });
            });
        });

        egui::SidePanel::right("side").default_width(300.0).frame(egui::Frame::none().fill(PANEL).inner_margin(12.0)).show(ctx, |ui| {
            if (!assisted && self.tab == Tab::Chords) || (!self.show_eq && self.tab == Tab::Eq) { self.tab = Tab::Markers; }
            ui.horizontal(|ui| {
                for (t, n) in [(Tab::Markers, "Markers"), (Tab::Eq, "EQ"), (Tab::Chords, "Chords"), (Tab::Notes, "Notes")] {
                    if (!assisted && t == Tab::Chords) || (!self.show_eq && t == Tab::Eq) { continue; }
                    let a = match t { Tab::Markers => Act::TabMarkers, Tab::Eq => Act::TabEq, Tab::Chords => Act::TabChords, Tab::Notes => Act::TabNotes };
                    if ui.selectable_label(self.tab == t, n).on_hover_text(tip(ctx, n, a)).clicked() { self.tab = t; }
                }
            });
            ui.separator();
            match self.tab {
                Tab::Markers => self.markers_tab(ui),
                Tab::Eq => self.eq_tab(ui),
                Tab::Chords => self.chords_tab(ui),
                Tab::Notes => self.notes_tab(ui),
            }
        });

        egui::CentralPanel::default().frame(egui::Frame::none().fill(BG)).show(ctx, |ui| {
            let full = ui.available_rect_before_wrap();
            let weights = [(self.show_wave || !assisted, 1.0f32), (assisted && self.show_spec, 1.3), (assisted && self.show_roll, 1.7)];
            let total: f32 = weights.iter().filter(|w| w.0).map(|w| w.1).sum();
            let mut y = full.top();
            for (i, (on, w)) in weights.iter().enumerate() {
                if !on { continue; }
                let h = full.height() * w / total;
                let r = Rect::from_min_size(pos2(full.left(), y), vec2(full.width(), h - 3.0));
                y += h;
                match i {
                    0 => self.waveform(ui, r),
                    1 => {
                        self.spectrum(ui, r);
                        let tg = Rect::from_min_size(pos2(r.right() - 150.0, r.top() + 2.0), vec2(146.0, 18.0));
                        ui.allocate_ui_at_rect(tg, |ui| {
                            ui.horizontal(|ui| {
                                ui.selectable_value(&mut self.live_spec, false, "Spectrogram");
                                ui.selectable_value(&mut self.live_spec, true, "Live");
                            });
                        });
                    }
                    _ => self.piano_roll(ui, r),
                }
            }
        });

        if self.show_help {
            let mut open = true;
            egui::Window::new("Keyboard shortcuts").open(&mut open).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(ctx, |ui| {
                egui::ScrollArea::vertical().max_height((ctx.screen_rect().height() - 140.0).max(200.0)).show(ui, |ui| {
                    ui.spacing_mut().interact_size.y = 18.0;
                    let mut groups: Vec<&str> = vec![];
                    for k in KEYS { if !groups.contains(&k.group) { groups.push(k.group); } }
                    egui::Grid::new("keys").num_columns(2).spacing([28.0, 5.0]).show(ui, |ui| {
                        for (gi, g) in groups.into_iter().enumerate() {
                            if gi > 0 { ui.label(egui::RichText::new(" ").size(4.0)); ui.end_row(); }
                            caption(ui, g);
                            ui.end_row();
                            for k in KEYS.iter().filter(|k| k.group == g) {
                                ui.label(egui::RichText::new(shown(ctx, k)).monospace().color(ACCENT));
                                ui.label(k.label);
                                ui.end_row();
                            }
                        }
                    });
                    ui.add_space(8.0);
                    caption(ui, "Mouse");
                    ui.label(egui::RichText::new("Click: seek · Drag: select · Scroll / pinch: zoom · Shift+scroll: pan · Right-click: marker, play from here, loop selection").size(11.0).color(MUTED));
                });
            });
            self.show_help = open;
        }

        // write edits back to the audio thread (playing is owned by the audio thread)
        {
            let mut s = self.player.shared.lock().unwrap();
            let pl = s.p.playing;
            s.p = self.p.clone();
            s.p.playing = pl;
        }
        if self.dirty && self.last_save.elapsed().as_secs_f32() > 1.0 { self.save_sidecar(); }

        // screenshot mode
        if let Some(path) = self.shot.clone() {
            if (self.frame >= 120 && self.analysis.is_some() && !self.shot_sent) || self.frame == 900 {
                self.shot_sent = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
            }
            let img = ctx.input(|i| i.raw.events.iter().find_map(|e| if let egui::Event::Screenshot { image, .. } = e { Some(image.clone()) } else { None }));
            if let Some(img) = img {
                let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
                if let Some(parent) = path.parent() { let _ = std::fs::create_dir_all(parent); }
                if let Some(im) = image::RgbaImage::from_raw(img.size[0] as u32, img.size[1] as u32, bytes) { let _ = im.save(&path); }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }
}

/// What the command line asks for.
#[derive(Debug, PartialEq)]
enum Cli { WriteIcon(PathBuf), Run { shot: Option<PathBuf>, open: Option<PathBuf> } }

fn parse_args(args: &[String]) -> Cli {
    let (mut shot, mut open) = (None, None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--write-icon" {
            if let Some(p) = it.next() { return Cli::WriteIcon(PathBuf::from(p)); }
        } else if a == "--screenshot" { shot = it.next().map(PathBuf::from); } else if !a.starts_with("--") { open = Some(PathBuf::from(a)); }
    }
    Cli::Run { shot, open }
}

fn write_icon(path: &std::path::Path) {
    let i = icon();
    image::RgbaImage::from_raw(i.width, i.height, i.rgba).unwrap().save(path).unwrap();
}

#[cfg(not(test))]
fn main() -> eframe::Result<()> { shell::run() }

#[cfg(test)]
mod ui_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marker_section_between_two_markers() {
        let m = |t: f64| Marker { t, name: String::new() };
        let two = [m(10.0), m(20.0)];
        for pos in [0.0, 10.0, 15.0, 20.0, 99.0] { assert_eq!(marker_section(&two, pos, 100.0), (10.0, 20.0)); }
        let three = [m(10.0), m(20.0), m(30.0)];
        assert_eq!(marker_section(&three, 25.0, 100.0), (20.0, 30.0));
        assert_eq!(marker_section(&three, 30.0, 100.0), (20.0, 30.0));
        assert_eq!(marker_section(&[m(10.0)], 12.0, 100.0), (10.0, 100.0));
        assert_eq!(marker_section(&[m(10.0)], 5.0, 100.0), (0.0, 10.0));
        assert_eq!(marker_section(&[], 5.0, 100.0), (0.0, 100.0));
    }

    #[test]
    fn shortcuts_are_unique_and_specific_first() {
        for (i, a) in KEYS.iter().enumerate() {
            for b in &KEYS[i + 1..] {
                assert!(!(a.key == b.key && a.mods == b.mods), "duplicate binding: {} / {}", a.label, b.label);
            }
        }
        // a shortcut with fewer modifiers must come after any more specific one on the same key
        let order = sorted_keys();
        for (i, a) in order.iter().enumerate() {
            for b in &order[..i] {
                let n = |m: Modifiers| m.alt as u8 + m.shift as u8 + m.command as u8;
                assert!(!(a.key == b.key && n(a.mods) > n(b.mods)), "{} shadowed by {}", a.label, b.label);
            }
        }
    }
}
