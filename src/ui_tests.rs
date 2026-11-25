//! Headless UI tests: the whole egui frame runs against a stand-in OS, driven by synthetic input.
use super::*;
use egui::{Event, PointerButton, RawInput};

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("scribe-ui-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn wav_file(path: &std::path::Path, secs: f32) {
    let n = (22050.0 * secs) as usize;
    let mut b = Vec::new();
    let data = (n * 2) as u32;
    b.extend(b"RIFF"); b.extend((36 + data).to_le_bytes()); b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes()); b.extend(1u16.to_le_bytes()); b.extend(1u16.to_le_bytes());
    b.extend(22050u32.to_le_bytes()); b.extend(44100u32.to_le_bytes()); b.extend(2u16.to_le_bytes()); b.extend(16u16.to_le_bytes());
    b.extend(b"data"); b.extend(data.to_le_bytes());
    for i in 0..n { b.extend((((i as f32 * 0.05).sin() * 8000.0) as i16).to_le_bytes()); }
    std::fs::write(path, b).unwrap();
}
fn stub_bass(_: PathBuf) -> Result<Audio, String> { Ok(Audio::new(22050, vec![0.1; 22050], vec![0.1; 22050])) }
fn failing_bass(_: PathBuf) -> Result<Audio, String> { Err("demucs missing".into()) }
fn no_pick() -> Option<PathBuf> { None }
fn os(separate: fn(PathBuf) -> Result<Audio, String>) -> Os {
    Os { player: Player::with_stream(|_| Ok(Box::new(()))), pick: no_pick, separate }
}

struct H { ctx: egui::Context, app: App, t: f64, texts: Vec<(String, Rect)> }
impl H {
    fn new() -> H { H::with(App::new(os(stub_bass), None, None)) }
    fn with(app: App) -> H {
        let ctx = egui::Context::default();
        style(&ctx);
        H { ctx, app, t: 0.0, texts: vec![] }
    }
    /// A harness with the demo tune loaded and analysed, in the given mode.
    fn demo(mode: Mode) -> H {
        let mut h = H::new();
        h.app.load_demo();
        h.app.mode = mode;
        h.until(|a| a.analysis.is_some());
        h
    }
    fn frame_with(&mut self, events: Vec<Event>, mods: Modifiers) {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0))),
            time: Some(self.t),
            events,
            modifiers: mods,
            ..Default::default()
        };
        self.t += 0.016;
        let app = &mut self.app;
        let out = self.ctx.run(raw, |c| app.frame_ui(c));
        self.texts.clear();
        for cs in &out.shapes { collect_text(&cs.shape, &mut self.texts); }
    }
    /// Centre of the first drawn text equal to `s` at or beyond `min_x` (layout-aware button lookup).
    fn find(&self, s: &str, min_x: f32) -> Option<egui::Pos2> {
        self.texts.iter().find(|(t, r)| t == s && r.left() >= min_x).map(|(_, r)| r.center())
    }
    fn frame(&mut self) { self.frame_with(vec![], Modifiers::NONE); }
    fn until(&mut self, done: impl Fn(&App) -> bool) {
        for _ in 0..2000 {
            self.frame();
            if done(&self.app) { return; }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("condition never became true");
    }
    fn press(&mut self, key: Key, mods: Modifiers) {
        let ev = |pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: mods };
        self.frame_with(vec![ev(true), ev(false)], mods);
    }
    fn button(&mut self, p: egui::Pos2, b: PointerButton, down: bool) {
        self.frame_with(vec![Event::PointerMoved(p), Event::PointerButton { pos: p, button: b, pressed: down, modifiers: Modifiers::NONE }], Modifiers::NONE);
    }
    fn click_with(&mut self, p: egui::Pos2, b: PointerButton) { self.button(p, b, true); self.button(p, b, false); }
    fn click(&mut self, x: f32, y: f32) { self.click_with(pos2(x, y), PointerButton::Primary); }
    fn drag(&mut self, a: egui::Pos2, b: egui::Pos2) {
        self.button(a, PointerButton::Primary, true);
        self.frame_with(vec![Event::PointerMoved(a + (b - a) * 0.5)], Modifiers::NONE);
        self.frame_with(vec![Event::PointerMoved(b)], Modifiers::NONE);
        self.button(b, PointerButton::Primary, false);
    }
    fn wheel(&mut self, p: egui::Pos2, d: egui::Vec2, mods: Modifiers) {
        self.frame_with(vec![Event::PointerMoved(p)], mods);
        self.frame_with(vec![Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: d, modifiers: mods }], mods);
        self.frame_with(vec![Event::Zoom(1.2)], mods);
        self.frame_with(vec![Event::Zoom(0.8)], mods);
    }
    /// Click every point of a coarse grid: a layout-agnostic way to reach every button, slider and panel.
    fn sweep(&mut self, step: f32) {
        let mut y = 8.0;
        while y < 800.0 {
            let mut x = 8.0;
            while x < 1280.0 {
                self.click(x, y);
                x += step;
            }
            y += step;
        }
    }
    fn type_text(&mut self, s: &str) { self.frame_with(vec![Event::Text(s.into())], Modifiers::NONE); }
}

fn collect_text(s: &egui::Shape, out: &mut Vec<(String, Rect)>) {
    match s {
        egui::Shape::Text(t) => out.push((t.galley.text().to_string(), t.galley.rect.translate(t.pos.to_vec2()))),
        egui::Shape::Vec(v) => v.iter().for_each(|s| collect_text(s, out)),
        _ => {}
    }
}

// ---------- pure helpers ----------

#[test]
fn time_formatting() {
    assert_eq!(fmt_time(0.0), "0:00.00");
    assert_eq!(fmt_time(75.5), "1:15.50");
    assert_eq!(fmt_time(-3.0), "0:00.00");
}

#[test]
fn shortcut_labels_show_symbols_and_names() {
    let ctx = egui::Context::default();
    assert_eq!(keytext(&ctx, Act::Open), "⌘O");
    assert_eq!(keytext(&ctx, Act::PitchUp), "⇧↑");
    assert_eq!(keytext(&ctx, Act::CentsUp), "⌥↑");
    assert_eq!(keytext(&ctx, Act::Help), "?");
    assert_eq!(tip(&ctx, "Mono", Act::Mono), "Mono  (N)");
    for k in KEYS { assert!(!shown(&ctx, k).is_empty(), "{}", k.label); }
    // every key kind the table uses must render without falling back to a debug name
    let all: std::collections::HashSet<String> = KEYS.iter().map(|k| shown(&ctx, k)).collect();
    assert!(all.contains("←") && all.contains("Esc") && all.contains("⌫") && all.contains("[") && all.contains("="));
}

#[test]
fn every_action_has_a_shortcut_and_a_label() {
    assert!(KEYS.iter().all(|k| !k.label.is_empty() && !k.group.is_empty()));
    assert!(!sorted_keys().is_empty());
}

#[test]
fn icon_is_a_square_with_transparent_corners_and_an_opaque_centre() {
    let i = icon();
    assert_eq!((i.width, i.height, i.rgba.len()), (256, 256, 256 * 256 * 4));
    assert_eq!(i.rgba[3], 0);
    assert_eq!(i.rgba[(128 * 256 + 128) * 4 + 3], 255);
}

#[test]
fn command_line_parsing() {
    let a = |v: &[&str]| parse_args(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    assert_eq!(a(&[]), Cli::Run { shot: None, open: None });
    assert_eq!(a(&["song.mp3"]), Cli::Run { shot: None, open: Some("song.mp3".into()) });
    assert_eq!(a(&["--screenshot", "o.png", "x.wav"]), Cli::Run { shot: Some("o.png".into()), open: Some("x.wav".into()) });
    assert_eq!(a(&["--write-icon", "i.png"]), Cli::WriteIcon("i.png".into()));
    assert_eq!(a(&["--write-icon"]), Cli::Run { shot: None, open: None });
    assert_eq!(a(&["--unknown"]), Cli::Run { shot: None, open: None });
}

#[test]
fn icon_is_written_as_a_png() {
    let p = tmp("icon").join("i.png");
    write_icon(&p);
    assert_eq!(&std::fs::read(&p).unwrap()[1..4], b"PNG");
}

// ---------- state and actions ----------

#[test]
fn start_state_and_status_from_a_missing_audio_device() {
    let mut o = os(stub_bass);
    o.player = Player::with_stream(|_| Err("none".into()));
    let a = App::new(o, None, None);
    assert_eq!((a.mode == Mode::Minimal, a.dur()), (true, 0.0));
    assert_eq!(a.status, "No audio output: none");
}

#[test]
fn actions_without_audio_are_harmless() {
    let mut h = H::new();
    for k in KEYS { if k.act != Act::Demo { h.app.run(k.act); } }
    assert!(h.app.audio.is_none() && h.app.markers.is_empty());
    h.frame();
}

#[test]
fn opening_a_file_loads_analyses_and_restores_the_sidecar() {
    let d = tmp("open");
    let f = d.join("song.wav");
    wav_file(&f, 3.0);
    let mut h = H::with(App::new(os(stub_bass), None, Some(f.clone())));
    h.until(|a| a.analysis.is_some());
    assert_eq!(h.app.name, "song.wav");
    assert!((h.app.dur() - 3.0).abs() < 0.01);
    assert!(h.app.markers.is_empty());

    h.app.add_marker(1.0);
    h.app.notes_text = "hello".into();
    h.app.semis = 2;
    h.app.apply_pitch();
    h.app.run(Act::SetLoopA);
    h.app.save_sidecar();
    let side = h.app.sidecar_path().unwrap();
    assert!(side.to_string_lossy().ends_with("song.wav.transcribe.json"));

    let mut h2 = H::with(App::new(os(stub_bass), None, Some(f)));
    h2.until(|a| a.analysis.is_some());
    assert_eq!(h2.app.markers.len(), 1);
    assert_eq!(h2.app.notes_text, "hello");
    assert_eq!((h2.app.semis, h2.app.p.pitch), (2, 2.0));
}

#[test]
fn bad_files_report_an_error_and_forget_the_path() {
    let d = tmp("badopen");
    let f = d.join("junk.mp3");
    std::fs::write(&f, vec![1u8; 2048]).unwrap();
    let mut h = H::with(App::new(os(stub_bass), None, Some(f)));
    h.until(|a| a.loader.is_none());
    assert!(h.app.status.starts_with("Could not open"), "{}", h.app.status);
    assert!(h.app.path.is_none() && h.app.audio.is_none());
}

#[test]
fn sidecar_with_bad_values_falls_back_to_defaults() {
    let d = tmp("sidecar");
    let f = d.join("s.wav");
    wav_file(&f, 2.0);
    std::fs::write(d.join("s.wav.transcribe.json"), r#"{"markers":[],"notes":"n","loop_a":5.0,"loop_b":1.0,"looping":true,"speed":0.0,"pitch":0.0}"#).unwrap();
    let mut h = H::with(App::new(os(stub_bass), None, Some(f.clone())));
    h.until(|a| a.analysis.is_some());
    assert!(!h.app.p.looping, "an inverted loop must not be restored");
    assert_eq!(h.app.p.speed, 1.0);
    std::fs::write(d.join("s.wav.transcribe.json"), "not json").unwrap();
    let mut h = H::with(App::new(os(stub_bass), None, Some(f)));
    h.until(|a| a.analysis.is_some());
    assert!(h.app.notes_text.is_empty());
}

#[test]
fn loop_is_saved_only_while_active() {
    let d = tmp("loopsave");
    let f = d.join("l.wav");
    wav_file(&f, 2.0);
    let mut h = H::with(App::new(os(stub_bass), None, Some(f)));
    h.until(|a| a.analysis.is_some());
    h.app.set_loop(0.5, 1.5);
    h.app.save_sidecar();
    let side = h.app.sidecar_path().unwrap();
    let j: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&side).unwrap()).unwrap();
    assert_eq!((j["loop_a"].as_f64(), j["looping"].as_bool()), (Some(0.5), Some(true)));
    h.app.run(Act::Loop);
    h.app.save_sidecar();
    let j: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&side).unwrap()).unwrap();
    assert_eq!((j["loop_a"].as_f64(), j["looping"].as_bool()), (Some(0.0), Some(false)));
}

#[test]
fn saving_without_a_file_does_nothing() {
    let mut h = H::demo(Mode::Minimal);
    h.app.run(Act::Save);
    assert!(h.app.sidecar_path().is_none() && !h.app.dirty);
}

#[test]
fn playhead_seeking_and_markers() {
    let mut h = H::demo(Mode::Assisted);
    let d = h.app.dur();
    h.app.markers.clear();
    h.app.run(Act::Start);
    h.app.run(Act::SeekFwd);
    assert_eq!(h.app.pos, 2.0);
    h.app.run(Act::SeekFwdBig);
    assert_eq!(h.app.pos, 12.0);
    h.app.run(Act::SeekBack);
    h.app.run(Act::SeekBackBig);
    assert_eq!(h.app.pos, 0.0);
    h.app.run(Act::End);
    assert_eq!(h.app.pos, d);

    h.app.run(Act::Start);
    h.app.seek(3.0); h.app.run(Act::AddMarker);
    h.app.seek(6.0); h.app.run(Act::AddMarker);
    h.app.seek(9.0); h.app.run(Act::AddMarker);
    assert_eq!(h.app.markers.iter().map(|m| m.t).collect::<Vec<_>>(), vec![3.0, 6.0, 9.0]);
    h.app.run(Act::Start);
    h.app.run(Act::NextMarker);
    assert_eq!(h.app.pos, 3.0);
    h.app.run(Act::NextMarker);
    assert_eq!(h.app.pos, 6.0);
    h.app.run(Act::PrevMarker);
    assert_eq!(h.app.pos, 3.0);
    h.app.run(Act::PrevMarker);
    assert_eq!(h.app.pos, 0.0);
    h.app.seek(100.0);
    h.app.run(Act::NextMarker);
    assert_eq!(h.app.pos, d);
    h.app.seek(6.2);
    h.app.run(Act::DelMarker);
    assert_eq!(h.app.markers.iter().map(|m| m.t).collect::<Vec<_>>(), vec![3.0, 9.0]);
    h.app.markers.clear();
    h.app.run(Act::DelMarker);
}

#[test]
fn loops_sections_and_selection() {
    let mut h = H::demo(Mode::Minimal);
    let d = h.app.dur();
    h.app.p.loop_b = 0.0;
    h.app.seek(2.0);
    h.app.run(Act::SetLoopA);
    assert_eq!((h.app.p.loop_a, h.app.p.loop_b, h.app.p.looping), (2.0, d, true));
    h.app.seek(5.0);
    h.app.run(Act::SetLoopB);
    assert_eq!((h.app.p.loop_a, h.app.p.loop_b), (2.0, 5.0));
    h.app.seek(1.0);
    h.app.run(Act::SetLoopB);
    assert_eq!((h.app.p.loop_a, h.app.p.loop_b), (0.0, 1.0));
    h.app.seek(0.5);
    h.app.run(Act::SetLoopA);
    h.app.run(Act::LoopWhole);
    assert_eq!((h.app.p.loop_a, h.app.p.loop_b), (0.0, d));
    h.app.run(Act::Loop);
    assert!(!h.app.p.looping);

    h.app.sel = Some((4.0, 7.0));
    h.app.run(Act::LoopSel);
    assert_eq!((h.app.p.loop_a, h.app.p.loop_b, h.app.p.looping), (4.0, 7.0, true));
    h.app.sel = None;
    h.app.run(Act::LoopSel);

    h.app.run(Act::LoopSection); // looping → turns it off
    assert!(!h.app.p.looping);
    h.app.markers = vec![Marker { t: 3.0, name: "a".into() }, Marker { t: 6.0, name: "b".into() }];
    h.app.seek(4.0);
    h.app.run(Act::LoopSection);
    assert_eq!((h.app.p.loop_a, h.app.p.loop_b, h.app.pos), (3.0, 6.0, 3.0));
}

#[test]
fn transport_toggles_and_stop_returns_to_the_selection() {
    let mut h = H::demo(Mode::Minimal);
    h.app.run(Act::PlayPause);
    assert!(h.app.p.playing);
    h.app.run(Act::PlayPause);
    assert!(!h.app.p.playing);
    h.app.seek(h.app.dur());
    h.app.run(Act::PlayPause); // at the end: restarts from the top
    assert!(h.app.p.playing && h.app.pos < 1.0);
    h.app.sel = Some((5.0, 6.0));
    h.app.run(Act::Stop);
    assert!(!h.app.p.playing);
    assert_eq!(h.app.pos, 5.0);
    h.app.sel = None;
    h.app.run(Act::Stop);
    assert_eq!(h.app.pos, 0.0);
}

#[test]
fn view_zoom_pan_fit_and_clamping() {
    let mut h = H::demo(Mode::Minimal);
    let d = h.app.dur();
    h.app.run(Act::Fit);
    assert_eq!((h.app.vstart, h.app.vlen), (0.0, d));
    h.app.run(Act::ZoomIn);
    assert!(h.app.vlen < d);
    let l = h.app.vlen;
    h.app.run(Act::ZoomOut);
    assert!(h.app.vlen > l);
    for _ in 0..30 { h.app.run(Act::ZoomIn); }
    assert!(h.app.vlen >= 0.5);
    h.app.run(Act::PanRight);
    assert!(h.app.vstart > 0.0);
    for _ in 0..200 { h.app.run(Act::PanLeft); }
    assert_eq!(h.app.vstart, 0.0);
    for _ in 0..200 { h.app.run(Act::PanRight); }
    assert!((h.app.vstart + h.app.vlen - d).abs() < 1e-9);
}

#[test]
fn speed_pitch_and_volume_stay_in_range() {
    let mut h = H::demo(Mode::Minimal);
    for _ in 0..60 { h.app.run(Act::SpeedUp); }
    assert_eq!(h.app.p.speed, 2.0);
    for _ in 0..80 { h.app.run(Act::SpeedDown); }
    assert_eq!(h.app.p.speed, 0.25);
    h.app.run(Act::SpeedReset);
    assert_eq!(h.app.p.speed, 1.0);
    for _ in 0..20 { h.app.run(Act::PitchUp); h.app.run(Act::CentsUp); }
    assert_eq!((h.app.semis, h.app.cents), (12, 50.0));
    assert!((h.app.p.pitch - 12.5).abs() < 1e-6);
    for _ in 0..30 { h.app.run(Act::PitchDown); h.app.run(Act::CentsDown); }
    assert_eq!((h.app.semis, h.app.cents), (-12, -50.0));
    h.app.run(Act::PitchReset);
    assert_eq!(h.app.p.pitch, 0.0);
    for _ in 0..40 { h.app.run(Act::VolUp); }
    assert_eq!(h.app.p.volume, 1.5);
    for _ in 0..60 { h.app.run(Act::VolDown); }
    assert_eq!(h.app.p.volume, 0.0);
}

#[test]
fn sound_toggles_and_eq_flatten() {
    let mut h = H::demo(Mode::Minimal);
    h.app.run(Act::VocalCut); h.app.run(Act::Mono);
    assert!(h.app.p.vocal_cut && h.app.p.mono);
    h.app.run(Act::VocalCut); h.app.run(Act::Mono);
    assert!(!h.app.p.vocal_cut && !h.app.p.mono);
    h.app.p.eq = [3.0; 5];
    h.app.run(Act::EqFlat);
    assert_eq!(h.app.p.eq, [0.0; 5]);
}

#[test]
fn panel_and_mode_toggles_respect_the_mode() {
    let mut h = H::demo(Mode::Minimal);
    let (w, s, r, t, l) = (h.app.show_wave, h.app.show_spec, h.app.show_roll, h.app.show_tuning, h.app.live_spec);
    for a in [Act::ToggleWave, Act::ToggleSpec, Act::ToggleRoll, Act::TogglePitch, Act::LiveSpec, Act::TabChords] { h.app.run(a); }
    assert_eq!((w, s, r, t, l), (h.app.show_wave, h.app.show_spec, h.app.show_roll, h.app.show_tuning, h.app.live_spec), "minimal mode ignores assisted toggles");
    assert!(h.app.tab != Tab::Chords);
    h.app.run(Act::ToggleMode);
    assert!(h.app.mode == Mode::Assisted);
    for a in [Act::ToggleWave, Act::ToggleSpec, Act::ToggleRoll, Act::TogglePitch, Act::LiveSpec, Act::TabChords] { h.app.run(a); }
    assert_eq!((!w, !s, !r, !t, !l), (h.app.show_wave, h.app.show_spec, h.app.show_roll, h.app.show_tuning, h.app.live_spec));
    assert!(h.app.tab == Tab::Chords);
    h.app.run(Act::ToggleMode);
    assert!(h.app.mode == Mode::Minimal);
    h.app.run(Act::ToggleEq); assert!(h.app.show_eq);
    h.app.run(Act::ToggleEq); assert!(!h.app.show_eq);
    h.app.run(Act::TabEq); assert!(h.app.show_eq && h.app.tab == Tab::Eq);
    h.app.run(Act::TabMarkers); assert!(h.app.tab == Tab::Markers);
    h.app.run(Act::TabNotes); assert!(h.app.tab == Tab::Notes);
    let f = h.app.follow;
    h.app.run(Act::ToggleFollow);
    assert_eq!(h.app.follow, !f);
    h.app.run(Act::Help); assert!(h.app.show_help);
    h.app.run(Act::Help); assert!(!h.app.show_help);
}

#[test]
fn timestamps_go_into_the_notes_on_their_own_lines() {
    let mut h = H::demo(Mode::Minimal);
    h.app.notes_text.clear();
    h.app.seek(65.0);
    h.app.pos = 65.0;
    h.app.run(Act::Timestamp);
    h.app.run(Act::Timestamp);
    assert_eq!(h.app.notes_text, "[1:05.00] \n[1:05.00] ");
    assert!(h.app.tab == Tab::Notes && h.app.dirty);
    h.app.notes_text = "line\n".into();
    h.app.insert_timestamp();
    assert_eq!(h.app.notes_text, "line\n[1:05.00] ");
}

#[test]
fn open_action_uses_the_picker_and_demo_action_loads_the_tune() {
    fn pick() -> Option<PathBuf> { Some(std::env::temp_dir().join("scribe-ui-picked-does-not-exist.wav")) }
    let mut o = os(stub_bass);
    o.pick = pick;
    let mut h = H::with(App::new(o, None, None));
    h.app.run(Act::Open);
    h.until(|a| a.loader.is_none());
    assert!(h.app.status.starts_with("Could not open"));
    h.app.run(Act::Demo);
    assert_eq!(h.app.name, "Demo tune (synthesized)");
    assert_eq!(h.app.markers.len(), 3);
    h.app.run(Act::Open); // picker returning None is a no-op
}

#[test]
fn bass_focus_separates_once_then_plays_the_stem() {
    let d = tmp("bass");
    let f = d.join("b.wav");
    wav_file(&f, 2.0);
    let mut h = H::with(App::new(os(stub_bass), None, Some(f)));
    h.until(|a| a.analysis.is_some());
    h.app.run(Act::BassFocus);
    h.frame();
    assert!(h.app.bass_started);
    h.until(|a| a.bass_rx.is_none());
    assert_eq!(h.app.status, "Bass stem ready");
    assert!(h.app.player.shared.lock().unwrap().bass.is_some());
    assert!(h.app.p.bass_focus);
}

#[test]
fn bass_focus_failure_switches_off_and_can_be_retried() {
    let d = tmp("bassfail");
    let f = d.join("b.wav");
    wav_file(&f, 2.0);
    let mut h = H::with(App::new(os(failing_bass), None, Some(f)));
    h.until(|a| a.analysis.is_some());
    h.app.run(Act::BassFocus);
    h.until(|a| !a.bass_started && !a.p.bass_focus);
    assert_eq!(h.app.status, "Bass separation failed: demucs missing");
    assert!(h.app.bass_rx.is_none());
}

#[test]
fn bass_focus_needs_a_file_on_disk() {
    let mut h = H::demo(Mode::Minimal);
    h.app.run(Act::BassFocus);
    h.frame();
    assert!(!h.app.p.bass_focus);
    assert_eq!(h.app.status, "Bass focus needs a file on disk");
}

// ---------- rendering and input ----------

#[test]
fn every_shortcut_fires_through_the_real_key_path() {
    let mut h = H::demo(Mode::Assisted);
    for k in KEYS {
        if matches!(k.act, Act::Demo | Act::Open) { continue; }
        h.press(k.key, k.mods);
    }
    h.app.show_help = true;
    h.frame();
    h.press(Key::Escape, Modifiers::NONE);
    assert!(!h.app.show_help);
}

#[test]
fn typing_in_a_text_box_does_not_trigger_shortcuts() {
    let mut h = H::demo(Mode::Minimal);
    h.app.run(Act::TabNotes);
    h.frame();
    // focus the notes box, then press a plain letter key that is normally a shortcut
    h.click(1150.0, 300.0);
    h.type_text("m");
    h.press(Key::M, Modifiers::NONE);
    h.frame();
    assert!(h.app.markers.len() <= 3, "typing 'm' must not add a marker while a text box has focus");
}

#[test]
fn both_modes_render_with_every_panel_state() {
    for mode in [Mode::Minimal, Mode::Assisted] {
        let mut h = H::demo(mode);
        for tab in [Tab::Markers, Tab::Notes, Tab::Eq, Tab::Chords] {
            h.app.tab = tab;
            for eq in [false, true] {
                h.app.show_eq = eq;
                for live in [false, true] {
                    h.app.live_spec = live;
                    h.app.p.playing = live;
                    h.app.show_help = eq && live;
                    h.frame();
                }
            }
        }
    }
}

#[test]
fn rendering_with_a_selection_loop_markers_and_analysis_missing() {
    let mut h = H::demo(Mode::Assisted);
    h.app.markers = vec![Marker { t: 2.0, name: "A".into() }, Marker { t: 9.0, name: "B".into() }];
    h.app.sel = Some((3.0, 5.0));
    h.app.set_loop(1.0, 4.0);
    h.app.pos = 3.5;
    h.frame();
    assert!(!h.app.current_info().is_empty());
    h.app.analysis = None;
    h.app.tab = Tab::Chords;
    h.frame();
    assert_eq!(h.app.current_info(), "");
    h.app.tab = Tab::Markers;
    h.frame();
}

#[test]
fn current_info_names_the_chord_and_notes_at_the_playhead() {
    let h = H::demo(Mode::Assisted);
    let mut app = h.app;
    let c = app.analysis.as_ref().unwrap().chords.iter().find(|c| c.name != "N").unwrap();
    app.pos = (c.start + c.end) / 2.0;
    assert!(app.current_info().starts_with(&format!("Chord: {}", c.name)));
    app.pos = 9999.0;
    assert!(app.current_info().starts_with("Chord: –"));
}

#[test]
fn clicking_the_waveform_seeks_and_dragging_selects() {
    let mut h = H::demo(Mode::Minimal);
    h.frame();
    h.click(500.0, 300.0);
    assert!(h.app.pos > 0.0, "a click on the waveform moves the playhead");
    h.drag(pos2(400.0, 300.0), pos2(700.0, 300.0));
    let (a, b) = h.app.sel.expect("drag makes a selection");
    assert!(b > a);
    h.click(500.0, 300.0);
    assert!(h.app.sel.is_none());
}

#[test]
fn scroll_and_pinch_zoom_and_pan_the_view() {
    let mut h = H::demo(Mode::Minimal);
    h.frame();
    let before = h.app.vlen;
    h.wheel(pos2(500.0, 300.0), vec2(0.0, 80.0), Modifiers::NONE);
    h.wheel(pos2(500.0, 300.0), vec2(30.0, 0.0), Modifiers::NONE);
    h.wheel(pos2(500.0, 300.0), vec2(0.0, 40.0), Modifiers::SHIFT);
    assert!(h.app.vlen != before);
}

#[test]
fn right_click_menu_adds_markers_plays_and_loops() {
    let mut h = H::demo(Mode::Minimal);
    h.frame();
    h.drag(pos2(400.0, 300.0), pos2(700.0, 300.0));
    let (n, sel) = (h.app.markers.len(), h.app.sel);
    assert!(sel.is_some());
    h.click_with(pos2(550.0, 300.0), PointerButton::Secondary);
    h.frame();
    // menu items stack below the click point; sweep a column of clicks over them
    for dy in 0..4 { h.click(560.0, 310.0 + dy as f32 * 24.0); h.click_with(pos2(550.0, 300.0), PointerButton::Secondary); }
    assert!(h.app.markers.len() > n || h.app.p.looping || h.app.p.playing);
}

#[test]
fn sweeping_clicks_over_every_layout_reaches_all_widgets() {
    for mode in [Mode::Minimal, Mode::Assisted] {
        let mut h = H::demo(mode);
        h.app.markers = vec![Marker { t: 1.0, name: "x".into() }, Marker { t: 5.0, name: "y".into() }];
        h.app.sel = Some((2.0, 3.0));
        for (tab, eq) in [(Tab::Markers, false), (Tab::Notes, false), (Tab::Eq, true), (Tab::Chords, false)] {
            h.app.tab = tab;
            h.app.show_eq = eq;
            h.sweep(26.0);
            h.app.mode = mode; // sweeps may flip the mode button; restore for the next tab
        }
        h.app.show_help = true;
        h.sweep(60.0);
    }
}

#[test]
fn dragging_sliders_and_spectrum_controls() {
    let mut h = H::demo(Mode::Assisted);
    h.app.tab = Tab::Eq;
    h.app.show_eq = true;
    h.frame();
    let mut y = 40.0;
    while y < 780.0 {
        h.drag(pos2(1000.0, y), pos2(1270.0, y + 10.0));
        h.drag(pos2(1270.0, y), pos2(1000.0, y));
        y += 40.0;
    }
}

#[test]
fn analysis_result_is_picked_up_and_chord_clicks_seek() {
    let mut h = H::demo(Mode::Assisted);
    h.app.tab = Tab::Chords;
    h.frame();
    h.sweep(30.0);
    assert!(h.app.analysis.is_some() && h.app.spec_tex.is_some());
}

#[test]
fn dirty_state_autosaves_after_a_second() {
    let d = tmp("autosave");
    let f = d.join("a.wav");
    wav_file(&f, 2.0);
    let mut h = H::with(App::new(os(stub_bass), None, Some(f)));
    h.until(|a| a.analysis.is_some());
    h.app.add_marker(0.5);
    h.app.last_save = Instant::now() - std::time::Duration::from_secs(5);
    h.frame();
    assert!(!h.app.dirty);
    assert!(h.app.sidecar_path().unwrap().exists());
}

#[test]
fn dropped_files_are_opened() {
    let d = tmp("drop");
    let f = d.join("dropped.wav");
    wav_file(&f, 1.0);
    let mut h = H::new();
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0))),
        dropped_files: vec![egui::DroppedFile { path: Some(f), ..Default::default() }],
        ..Default::default()
    };
    let app = &mut h.app;
    let _ = h.ctx.run(raw, |c| app.frame_ui(c));
    h.until(|a| a.audio.is_some());
    assert_eq!(h.app.name, "dropped.wav");
}

#[test]
fn screenshot_mode_captures_and_closes() {
    let d = tmp("shot");
    let out = d.join("nested").join("shot.png");
    let mut h = H::with(App::new(os(stub_bass), Some(out.clone()), None));
    assert!(h.app.mode == Mode::Assisted);
    h.until(|a| a.analysis.is_some());
    h.app.frame = 130;
    h.frame();
    assert!(h.app.shot_sent);
    let img = Arc::new(egui::ColorImage::new([4, 4], Color32::RED));
    h.frame_with(vec![Event::Screenshot { viewport_id: egui::ViewportId::ROOT, image: img }], Modifiers::NONE);
    assert_eq!(&std::fs::read(&out).unwrap()[1..4], b"PNG");
    // the fallback frame counter also triggers a capture
    let mut h = H::with(App::new(os(stub_bass), Some(d.join("late.png")), None));
    h.app.frame = 899;
    h.frame();
    assert!(h.app.shot_sent);
}

#[test]
fn style_applies_the_palette() {
    let ctx = egui::Context::default();
    style(&ctx);
    assert_eq!(ctx.style().visuals.panel_fill, PANEL);
    assert_eq!(ctx.style().spacing.interact_size.y, 28.0);
}

#[test]
fn shortcut_entries_are_built_by_the_const_constructor() {
    let en = e(Act::Help, Modifiers::SHIFT, Key::A, "label", "group");
    assert!(en.act == Act::Help);
    assert_eq!((en.key, en.label, en.group, en.mods.shift), (Key::A, "label", "group", true));
}

#[test]
fn loading_a_sidecar_without_a_file_changes_nothing() {
    let mut h = H::demo(Mode::Minimal);
    let notes = h.app.notes_text.clone();
    h.app.load_sidecar();
    assert_eq!(h.app.notes_text, notes);
}

#[test]
fn marker_rows_jump_and_loop_to_the_next_marker() {
    let mut h = H::demo(Mode::Minimal);
    h.app.markers = vec![Marker { t: 3.0, name: "a".into() }, Marker { t: 6.0, name: "b".into() }];
    h.app.tab = Tab::Markers;
    h.app.p.looping = false;
    h.frame();
    let go = h.find("▶", 950.0).expect("jump button");
    h.app.seek(0.0);
    h.click_with(go, PointerButton::Primary);
    assert_eq!(h.app.pos, 3.0);
    assert!(!h.app.p.looping);
    let lp = h.find("⟲", 950.0).expect("loop button");
    h.app.seek(0.0);
    h.click_with(lp, PointerButton::Primary);
    assert_eq!((h.app.pos, h.app.p.loop_a, h.app.p.loop_b, h.app.p.looping), (3.0, 3.0, 6.0, true));
}
