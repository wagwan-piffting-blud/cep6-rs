//! Ceps: text box, voice controls and a markup menu over the `ceps` library.
//! Synthesis runs in-process on a blocking thread; the webview only edits
//! text and plays the WAV bytes it gets back.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// the release version, and updates through Tauri's updater with the button
// and dialog gui_update adds to the page
#[path = "../../ttsbuild/calver/calver.rs"]
mod calver;
#[path = "../../ttsbuild/calver/gui_update.rs"]
mod gui_update;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use ceps::render::{Options, Report};
use ceps::{CepLex, PosTag, Voice};
use serde::{Deserialize, Serialize};
use tauri::ipc::Response;
use tauri::{Manager, State};

const CEPLEX: &[u8] = include_bytes!("../../packs/ceplex.bin");
const POS: &[u8] = include_bytes!("../../packs/pos.bin");

struct Engine {
    cep: CepLex,
    pos: Option<PosTag>,
    /// Where the search may look besides a folder the user picked.
    roots: Vec<PathBuf>,
    voices: Mutex<Vec<PathBuf>>,
    /// Only the voice in use stays loaded: together they are ~440 MB.
    loaded: Mutex<Option<(PathBuf, Arc<Voice>)>>,
    last: Mutex<Notes>,
}

#[derive(Deserialize)]
struct Request {
    text: String,
    voice: String,
    markup: bool,
    rate: i32,
    pitch: u32,
    volume: u32,
}

#[derive(Serialize, Clone, Default)]
struct Notes {
    seconds: f32,
    ignored: Vec<String>,
    missing: Vec<String>,
}

#[derive(Serialize)]
struct Check {
    error: Option<String>,
    ignored: Vec<String>,
}

#[derive(Serialize)]
struct VoiceList {
    names: Vec<String>,
    /// The folder they were found in.
    root: Option<String>,
}

fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The lexicon and the tagger, built in; `--ttsvoice` loads them the same way.
fn packs() -> Result<ceps::ttsvoice::Packs, String> {
    Ok(ceps::ttsvoice::Packs {
        cep: CepLex::from_bytes(CEPLEX.to_vec()).ok_or("the built-in lexicon is damaged")?,
        pos: PosTag::from_bytes(POS.to_vec()),
    })
}

impl Engine {
    fn dir(&self, name: &str) -> Result<PathBuf, String> {
        self.voices.lock().unwrap().iter().find(|p| name_of(p) == name).cloned()
            .ok_or_else(|| format!("no voice named {name}"))
    }

    fn voice(&self, name: &str) -> Result<Arc<Voice>, String> {
        let dir = &self.dir(name)?;
        let mut loaded = self.loaded.lock().unwrap();
        if let Some((d, v)) = loaded.as_ref() {
            if d == dir {
                return Ok(v.clone());
            }
        }
        // drop the old one before reading the new
        *loaded = None;
        let v = Arc::new(Voice::open(dir).map_err(|e| format!("cannot open {}: {e}", dir.display()))?);
        *loaded = Some((dir.clone(), v.clone()));
        Ok(v)
    }

    fn render_each<F: FnMut(&[i16])>(&self, r: &Request, each: F) -> Result<(u32, Report), String> {
        let v = self.voice(&r.voice)?;
        let o = Options {
            markup: r.markup,
            rate: r.rate.clamp(-10, 10),
            pitch_shift: r.pitch.clamp(50, 200) as f32 / 100.0,
            volume: r.volume.min(100),
            spanish: ceps::es::voice_is_spanish(&self.dir(&r.voice)?),
            ..Options::default()
        };
        let report = ceps::render::render_each(&v, &self.cep, self.pos.as_ref(), &r.text, &o, each)
            .map_err(|e| format!("markup: {e}"))?;
        Ok((v.sps, report))
    }

    fn remember(&self, sps: u32, r: Report) -> Notes {
        let n = Notes { seconds: r.samples as f32 / sps as f32, ignored: r.ignored, missing: r.missing };
        *self.last.lock().unwrap() = n.clone();
        n
    }
}

fn wav_bytes(pcm: &[i16], sps: u32) -> Vec<u8> {
    let data = (pcm.len() * 2) as u32;
    let mut b = Vec::with_capacity(44 + data as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&sps.to_le_bytes());
    b.extend_from_slice(&(sps * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data.to_le_bytes());
    for s in pcm {
        b.extend_from_slice(&s.to_le_bytes());
    }
    b
}

/// Find the voices: in `root` if the user picked one (and it holds any),
/// else in the first default place that does.
#[tauri::command]
fn voices(engine: State<'_, Arc<Engine>>, root: Option<String>) -> VoiceList {
    let picked = root.map(PathBuf::from);
    let (found, from) = picked.iter().chain(engine.roots.iter())
        .map(|r| (ceps::install::scan(r), r))
        .find(|(v, _)| !v.is_empty())
        .map_or((Vec::new(), None), |(v, r)| (v, Some(r.display().to_string())));
    let names = found.iter().map(|p| name_of(p)).collect();
    *engine.voices.lock().unwrap() = found;
    VoiceList { names, root: from }
}

/// The WAV for `req`, as raw bytes. `notes` has what it left out.
#[tauri::command]
async fn speak(engine: State<'_, Arc<Engine>>, req: Request) -> Result<Response, String> {
    let engine = engine.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut pcm = Vec::new();
        let (sps, report) = engine.render_each(&req, |p| pcm.extend_from_slice(p))?;
        engine.remember(sps, report);
        Ok(Response::new(wav_bytes(&pcm, sps)))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Render straight to a file an utterance at a time, so length is no limit.
#[tauri::command]
async fn save(engine: State<'_, Arc<Engine>>, req: Request, path: String) -> Result<Notes, String> {
    let engine = engine.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let sps = engine.voice(&req.voice)?.sps;
        let mut w = ceps::wav::Writer::create(&path, sps).map_err(|e| format!("cannot write {path}: {e}"))?;
        let mut failed = None;
        let (sps, report) = engine.render_each(&req, |p| {
            if failed.is_none() {
                failed = w.push(p).err();
            }
        })?;
        if let Some(e) = failed {
            return Err(format!("writing {path} failed: {e}"));
        }
        w.finish().map_err(|e| format!("cannot finish {path}: {e}"))?;
        Ok(engine.remember(sps, report))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn notes(engine: State<'_, Arc<Engine>>) -> Notes {
    engine.last.lock().unwrap().clone()
}

/// Parse errors and ignored tags, before anything is rendered.
#[tauri::command]
fn check(text: String) -> Check {
    match ceps::markup::parse(&text) {
        Ok(m) => Check { error: None, ignored: m.ignored },
        Err(e) => Check { error: Some(e.to_string()), ignored: Vec::new() },
    }
}

fn main() {
    let context = tauri::generate_context!();
    // The bundle's voices (none in a voiceless build): what
    // app.path().resource_dir() gives, worked out before any App exists so
    // --ttsvoice can be answered without one.
    let bundled: Vec<PathBuf> =
        tauri::utils::platform::resource_dir(context.package_info(), &tauri::Env::default())
            .map(|r| vec![r.join("voices")])
            .unwrap_or_default();
    ceps::ttsvoice::set_version(calver::VERSION);
    ceps::ttsvoice::dispatch(&ceps::ttsvoice::Host { roots: bundled.clone(), packs });

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(move |app| {
            let p = packs()?;
            let engine = Engine {
                cep: p.cep,
                pos: p.pos,
                roots: ceps::install::default_roots(&bundled),
                voices: Mutex::new(Vec::new()),
                loaded: Mutex::new(None),
                last: Mutex::new(Notes::default()),
            };
            app.manage(Arc::new(engine));

            #[allow(unused_mut)]
            let mut window = tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::default())
                .initialization_script(gui_update::SCRIPT)
                .title("Ceps")
                .inner_size(760.0, 620.0)
                .min_inner_size(560.0, 460.0);
            // Tauri's own WebView2 arguments replace
            // WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS, so a DevTools port for
            // tools/cdp.py has to come through here. The first three are
            // Tauri's defaults.
            #[cfg(windows)]
            if let Ok(port) = std::env::var("CEPS_DEVTOOLS_PORT") {
                window = window.additional_browser_args(&format!(
                    "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection \
                     --remote-debugging-port={port}"));
            }
            window.build()?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            voices,
            speak,
            save,
            notes,
            check,
            gui_update::update_info,
            gui_update::update_check
        ])
        .run(context)
        .expect("error while running Ceps");
}
