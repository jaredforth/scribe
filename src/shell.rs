//! The OS-facing glue: window, audio device, file dialog. Excluded from coverage because it needs a
//! display, a sound card and a person; everything it calls is tested through injected stand-ins.
#![cfg_attr(test, allow(dead_code))]
use crate::audio::{Engine, Player, Shared};
use crate::audio::Audio;
use crate::{bass, icon, parse_args, style, write_icon, App, Cli, Os};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use eframe::egui;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub fn run() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (shot, open) = match parse_args(&args) {
        Cli::WriteIcon(p) => { write_icon(&p); return Ok(()); }
        Cli::Run { shot, open } => (shot, open),
    };
    let mut vb = egui::ViewportBuilder::default().with_icon(icon()).with_inner_size([1280.0, 800.0]).with_min_inner_size([1280.0, 560.0]).with_title("Scribe");
    let mut opts = eframe::NativeOptions::default();
    if shot.is_some() {
        vb = vb.with_active(false);
        #[cfg(target_os = "windows")]
        { vb = vb.with_window_level(egui::WindowLevel::AlwaysOnBottom); }
        #[cfg(target_os = "macos")]
        {
            opts.event_loop_builder = Some(Box::new(|b| {
                use winit::platform::macos::EventLoopBuilderExtMacOS;
                b.with_activate_ignoring_other_apps(false);
            }));
        }
    }
    opts.viewport = vb;
    let _ = &mut opts;
    eframe::run_native("Scribe", opts, Box::new(move |cc| {
        style(&cc.egui_ctx);
        Ok(Box::new(App::new(Os { player: Player::with_stream(start_stream), pick: pick_file, separate: separate_bass }, shot, open)))
    }))
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) { self.frame_ui(ctx); }
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) { self.save_sidecar(); }
}

pub fn separate_bass(src: PathBuf) -> Result<Audio, String> { bass::load(bass::DEMUCS, &src) }

pub fn pick_file() -> Option<PathBuf> {
    rfd::FileDialog::new().add_filter("Audio", &["mp3", "wav", "flac", "ogg", "m4a", "aac", "aif", "aiff", "mp4"]).pick_file()
}

pub fn start_stream(shared: Arc<Mutex<Shared>>) -> Result<Box<dyn std::any::Any>, String> {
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
    Ok(Box::new(stream))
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

