//! `--ttsvoice voices|speak|serve`, the contract the system speech front ends
//! (SAPI 5, macOS, speech-dispatcher) drive every engine through; see
//! ttsbuild/ttsvoice/PROTOCOL.md. `cep6` and the GUI both call `dispatch`
//! before anything else, so they answer it alike and find the same voices.
//!
//! A voice's id is its folder's name, which is also the name the CLI and the
//! GUI know it by. Name, language, gender and age come from the voice's own
//! settings.txt where it says, the sample rate from its voice_u.dat.

use std::io::{BufRead, BufWriter, Read, Write};
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};

use crate::ceplex::CepLex;
use crate::postag::PosTag;
use crate::render::{FrontEnd, Options};
use crate::Voice;

pub const ENGINE: &str = "cep6";
pub const PRODUCT: &str = "Ceps";
pub const VENDOR: &str = "wagwan-piffting-blud";

static VERSION: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();

/// The release the executable is (ttsbuild/calver), reported by `voices`;
/// set at start, as a library reading it at compile time would compile again
/// on every release.
pub fn set_version(v: &'static str) {
    let _ = VERSION.set(v);
}

fn version() -> &'static str {
    VERSION.get().copied().unwrap_or("dev")
}

const USAGE: &str = "usage: --ttsvoice voices [--voices DIR]...
       --ttsvoice speak --voice ID [--rate R] [--pitch P] [--volume V] [--wav] [--voices DIR]...
       --ttsvoice serve [--voices DIR]...";

/// A serve reply's audio goes out in frames of at most this many bytes.
const FRAME_MAX: usize = 64 * 1024;

/// What the executable brings: where else it keeps voices, and the lexicon
/// and tagger it carries (the library embeds neither).
pub struct Host {
    pub roots: Vec<PathBuf>,
    pub packs: fn() -> Result<Packs, String>,
}

pub struct Packs {
    pub cep: CepLex,
    pub pos: Option<PosTag>,
}

/// Answer `--ttsvoice` and exit when it is `argv[1]`; otherwise return.
pub fn dispatch(host: &Host) {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new("--ttsvoice")) {
        return;
    }
    let rest: Vec<String> = args.map(|a| a.to_string_lossy().into_owned()).collect();
    std::process::exit(run(&rest, host));
}

#[derive(Clone, Copy, PartialEq)]
struct Params {
    rate: i32,
    pitch: f32,
    volume: u32,
}

impl Params {
    /// Clamped to the protocol's ranges: rate -10..10, pitch -10..10,
    /// volume 0..100.
    fn new(rate: f64, pitch: f64, volume: f64) -> Params {
        Params {
            rate: rate.clamp(-10.0, 10.0).round() as i32,
            pitch: pitch.clamp(-10.0, 10.0) as f32,
            volume: volume.clamp(0.0, 100.0).round() as u32,
        }
    }

    fn options(&self, fe: FrontEnd) -> Options {
        Options {
            rate: self.rate,
            pitch_shift: 2f32.powf(self.pitch / 20.0),
            volume: self.volume,
            ..Options::default()
        }
        .front_end(fe)
    }
}

fn number(s: &str) -> Option<f64> {
    s.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// The command in `args` (everything after `--ttsvoice`); the exit code.
pub fn run(args: &[String], host: &Host) -> i32 {
    let usage = |msg: &str| {
        eprintln!("--ttsvoice: {msg}\n{USAGE}");
        2
    };
    let Some(cmd) = args.first().map(String::as_str) else { return usage("no command") };
    if !matches!(cmd, "voices" | "speak" | "serve") {
        return usage(&format!("unknown command {cmd}"));
    }
    let mut given: Vec<PathBuf> = Vec::new();
    let mut voice: Option<String> = None;
    let (mut rate, mut pitch, mut volume) = (0.0, 0.0, 100.0);
    let mut wav = false;
    let mut it = args[1..].iter();
    while let Some(a) = it.next() {
        let speak = cmd == "speak";
        match a.as_str() {
            "--wav" if speak => wav = true,
            "--voices" | "--voice" | "--rate" | "--pitch" | "--volume" if speak || a == "--voices" => {
                let Some(v) = it.next() else { return usage(&format!("{a} wants a value")) };
                let num = || number(v);
                match a.as_str() {
                    "--voices" => given.push(PathBuf::from(v)),
                    "--voice" => voice = Some(v.clone()),
                    "--rate" => match num() {
                        Some(n) => rate = n,
                        None => return usage(&format!("--rate {v}: not a number")),
                    },
                    "--pitch" => match num() {
                        Some(n) => pitch = n,
                        None => return usage(&format!("--pitch {v}: not a number")),
                    },
                    _ => match num() {
                        Some(n) => volume = n,
                        None => return usage(&format!("--volume {v}: not a number")),
                    },
                }
            }
            _ => return usage(&format!("{cmd} takes no {a}")),
        }
    }
    let mut roots = given;
    roots.extend(crate::install::default_roots(&host.roots));
    match cmd {
        "voices" => voices(&roots),
        "speak" => match voice {
            Some(id) => speak(&roots, &id, Params::new(rate, pitch, volume), wav, host),
            None => usage("speak wants --voice"),
        },
        _ => serve(&roots, host),
    }
}

// ---------------------------------------------------------------- discovery

struct Found {
    id: String,
    dir: PathBuf,
}

/// A voice folder's id: its name, with anything outside `[A-Za-z0-9._-]`
/// made `_`, at most 64 characters.
fn id_of(dir: &Path) -> Option<String> {
    let name = match dir.file_name() {
        Some(n) => n.to_owned(),
        None => dir.canonicalize().ok()?.file_name()?.to_owned(),
    };
    let id: String = name.to_string_lossy().chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '_' })
        .take(64)
        .collect();
    (!id.is_empty()).then_some(id)
}

/// Every voice in `roots`, in order; of two with one id the first wins.
fn discover(roots: &[PathBuf]) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    for root in roots {
        let root = std::path::absolute(root).unwrap_or_else(|_| root.clone());
        for dir in crate::install::scan(&root) {
            let Some(id) = id_of(&dir) else { continue };
            if !out.iter().any(|f| f.id == id) {
                out.push(Found { id, dir });
            }
        }
    }
    out
}

/// What settings.txt does not say, for the voices Cepstral sold.
const KNOWN: &[(&str, &str, &str)] = &[
    ("allison", "female", "en-US"),
    ("callie", "female", "en-US"),
    ("dallas", "male", "en-US"),
    ("david", "male", "en-US"),
    ("diane", "female", "en-US"),
    ("isabelle", "female", "fr-CA"),
    ("jean-pierre", "male", "fr-CA"),
    ("katrin", "female", "de-DE"),
    ("lawrence", "male", "en-GB"),
    ("linda", "female", "en-US"),
    ("marta", "female", "es-419"),
    ("matthias", "male", "de-DE"),
    ("miguel", "male", "es-419"),
    ("william", "male", "en-US"),
];

struct Meta {
    name: String,
    lang: String,
    gender: &'static str,
    age: &'static str,
    sample_rate: u32,
}

/// settings.txt's `#define KEY value` lines (quotes removed), and its
/// `#include "file"` lines as ("include", file).
fn settings(dir: &Path) -> Vec<(String, String)> {
    let Ok(b) = std::fs::read(dir.join("settings.txt")) else { return Vec::new() };
    let unquote = |s: &str| s.trim().trim_matches('"').to_string();
    String::from_utf8_lossy(&b).lines().filter_map(|l| {
        let l = l.trim();
        if let Some(rest) = l.strip_prefix("#define") {
            let rest = rest.trim_start();
            let (k, v) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            Some((k.to_string(), unquote(v)))
        } else {
            l.strip_prefix("#include").map(|f| ("include".to_string(), unquote(f)))
        }
    }).collect()
}

/// The rate the voice renders at: `sts_sample_rate`, which is `Voice::sps`,
/// read without loading the rest of the voice.
fn sample_rate(dir: &Path) -> Option<u32> {
    let image = std::fs::read(dir.join("voice_u.dat")).ok()?;
    let sps = std::panic::catch_unwind(|| {
        crate::val::Params::parse(&image, 0).int("sts_sample_rate")
    }).ok()??;
    u32::try_from(sps).ok().filter(|r| (8000..=96000).contains(r))
}

/// A BCP 47 tag from Cepstral's `en-us`, `fr-ca`, `es-am` (Americas Spanish).
fn bcp47(tag: &str) -> Option<String> {
    let mut parts = tag.split(['-', '_']).filter(|s| !s.is_empty());
    let lang = parts.next()?.to_ascii_lowercase();
    if !(2..=3).contains(&lang.len()) || !lang.bytes().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let mut out = lang.clone();
    for p in parts {
        if p.len() > 8 || !p.bytes().all(|c| c.is_ascii_alphanumeric()) {
            return None;
        }
        let p = p.to_ascii_lowercase();
        let sub = if lang == "es" && p == "am" {
            "419".to_string()
        } else if p.len() == 2 && p.bytes().all(|c| c.is_ascii_alphabetic()) {
            p.to_ascii_uppercase()
        } else {
            p
        };
        out.push('-');
        out.push_str(&sub);
    }
    Some(out)
}

fn meta(id: &str, dir: &Path) -> Option<Meta> {
    let sample_rate = sample_rate(dir)?;
    let s = settings(dir);
    let get = |k: &str| s.iter().find(|(n, v)| n == k && !v.is_empty()).map(|(_, v)| v.as_str());
    let human = get("VOXHUMAN");
    let known = KNOWN.iter().find(|(n, _, _)| {
        n.eq_ignore_ascii_case(human.unwrap_or(id)) || n.eq_ignore_ascii_case(id)
    });
    let lang = get("VOXLANG").and_then(bcp47)
        .or_else(|| known.map(|k| k.2.to_string()))
        .or_else(|| s.iter().find_map(|(n, v)| {
            let l = v.strip_prefix("ceplang_")?.strip_suffix(".h")?;
            (n == "include").then(|| bcp47(l)).flatten()
        }))
        .unwrap_or_else(|| "en-US".to_string());
    let gender = match get("VOXGENDER").map(str::to_ascii_lowercase).as_deref() {
        Some("male") => "male",
        Some("female") => "female",
        _ => match known {
            Some((_, "male", _)) => "male",
            Some((_, "female", _)) => "female",
            _ => "neutral",
        },
    };
    let age = match get("VOXAGE").and_then(|a| a.parse::<u32>().ok()) {
        Some(0..=12) => "child",
        Some(13..=19) => "teen",
        Some(60..) => "senior",
        _ => "adult",
    };
    let name = match human {
        Some(h) if !h.eq_ignore_ascii_case(id) => format!("{h} ({id})"),
        _ => id.to_string(),
    };
    Some(Meta { name, lang, gender, age, sample_rate })
}

fn json_str(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn voices(roots: &[PathBuf]) -> i32 {
    let mut names: Vec<String> = Vec::new();
    let mut items: Vec<String> = Vec::new();
    for f in discover(roots) {
        let Some(m) = meta(&f.id, &f.dir) else {
            eprintln!("skipping {}: no readable voice_u.dat with a sample rate", f.dir.display());
            continue;
        };
        let name = if names.contains(&m.name) { format!("{} ({})", m.name, f.id) } else { m.name };
        names.push(name.clone());
        items.push(format!(
            "{{\"id\":{},\"name\":{},\"lang\":{},\"gender\":\"{}\",\"age\":\"{}\",\"sample_rate\":{},\"source\":{}}}",
            json_str(&f.id), json_str(&name), json_str(&m.lang), m.gender, m.age, m.sample_rate,
            json_str(&f.dir.to_string_lossy())));
    }
    let doc = format!(
        "{{\"protocol\":1,\"engine\":{},\"product\":{},\"version\":{},\"vendor\":{},\"voices\":[{}]}}\n",
        json_str(ENGINE), json_str(PRODUCT), json_str(version()), json_str(VENDOR), items.join(","));
    let mut out = std::io::stdout().lock();
    match out.write_all(doc.as_bytes()).and_then(|_| out.flush()) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("--ttsvoice voices: cannot write: {e}");
            1
        }
    }
}

// ---------------------------------------------------------------- rendering

fn wav_header(sps: u32, data_bytes: u32) -> Vec<u8> {
    let mut b = Vec::with_capacity(44);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&sps.to_le_bytes());
    b.extend_from_slice(&(sps * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_bytes.to_le_bytes());
    b
}

fn le_bytes(pcm: &[i16]) -> Vec<u8> {
    pcm.iter().flat_map(|s| s.to_le_bytes()).collect()
}

/// Render `text`, plain or (with `ssml`) as `swift` reads its input, handing
/// over the audio an utterance at a time. A panic in the engine comes back as
/// an error.
fn render(v: &Voice, fe: FrontEnd, ssml: bool, packs: &Packs, text: &str, p: Params,
          each: &mut dyn FnMut(&[i16]))
    -> Result<crate::render::Report, String>
{
    let o = Options { ssml, ..p.options(fe) };
    match std::panic::catch_unwind(AssertUnwindSafe(|| {
        crate::render::render_each(v, &packs.cep, packs.pos.as_ref(), text, &o, |pcm| each(pcm))
    })) {
        Ok(Ok(r)) => Ok(r),
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => Err("the engine failed on this text".to_string()),
    }
}

fn open(dir: &Path) -> Result<Voice, String> {
    Voice::open(dir).map_err(|e| format!("cannot open the voice in {}: {e}", dir.display()))
}

fn speak(roots: &[PathBuf], id: &str, p: Params, wav: bool, host: &Host) -> i32 {
    let found = discover(roots);
    let Some(f) = found.iter().find(|f| f.id == id) else {
        eprintln!("--ttsvoice speak: no voice {id}");
        return 1;
    };
    let mut input = Vec::new();
    if let Err(e) = std::io::stdin().lock().read_to_end(&mut input) {
        eprintln!("--ttsvoice speak: cannot read the text: {e}");
        return 1;
    }
    let text = String::from_utf8_lossy(&input);
    let mut out = BufWriter::new(std::io::stdout().lock());
    let fail = |e: String| {
        eprintln!("--ttsvoice speak: {e}");
        1
    };

    if text.trim().is_empty() {
        if wav {
            let Some(sps) = sample_rate(&f.dir) else {
                return fail(format!("no sample rate in {}", f.dir.join("voice_u.dat").display()));
            };
            if let Err(e) = out.write_all(&wav_header(sps, 0)).and_then(|_| out.flush()) {
                return fail(format!("cannot write: {e}"));
            }
        }
        return 0;
    }

    let packs = match (host.packs)() {
        Ok(p) => p,
        Err(e) => return fail(e),
    };
    let v = match open(&f.dir) {
        Ok(v) => v,
        Err(e) => return fail(e),
    };
    let fe = FrontEnd::of(&f.dir);
    let mut pcm: Vec<i16> = Vec::new();
    let mut failed: Option<std::io::Error> = None;
    let rendered = render(&v, fe, false, &packs, &text, p, &mut |chunk| {
        if wav {
            pcm.extend_from_slice(chunk);
        } else if failed.is_none() {
            failed = out.write_all(&le_bytes(chunk)).err();
        }
    });
    if let Err(e) = rendered {
        return fail(e);
    }
    let written = match failed {
        Some(e) => Err(e),
        None if wav => out.write_all(&wav_header(v.sps, (pcm.len() * 2) as u32))
            .and_then(|_| out.write_all(&le_bytes(&pcm))),
        None => Ok(()),
    };
    match written.and_then(|_| out.flush()) {
        Ok(()) => 0,
        Err(e) => fail(format!("cannot write: {e}")),
    }
}

/// What `cep6 [--voice V] "text"` speaks: `voice` by id, name or folder (any
/// case), else the first voice found, in `extra` and the default places; the
/// samples, their rate, and what the reader has to say about the markup. The
/// text is read as `swift` reads it by default, as SSML.
pub fn speak_text(extra: &[PathBuf], voice: Option<&str>, rate: f64, pitch: f64, volume: f64, text: &str, host: &Host)
    -> Result<(Vec<i16>, u32, Vec<String>), String>
{
    let mut roots = extra.to_vec();
    roots.extend(crate::install::default_roots(&host.roots));
    let found = discover(&roots);
    let named = |q: &str| -> Option<Found> {
        if Path::new(q).join("voice.idx").is_file() {
            return Some(Found { id: id_of(Path::new(q))?, dir: PathBuf::from(q) });
        }
        found.iter()
            .find(|f| f.id.eq_ignore_ascii_case(q) || meta(&f.id, &f.dir).is_some_and(|m| m.name.eq_ignore_ascii_case(q)))
            .map(|f| Found { id: f.id.clone(), dir: f.dir.clone() })
    };
    let f = match voice {
        Some(q) => named(q).ok_or_else(|| {
            let ids: Vec<&str> = found.iter().map(|f| f.id.as_str()).collect();
            if ids.is_empty() {
                format!("no voice {q}, and no voices found (give a voice's folder, or set CEPS_VOICE_ROOT)")
            } else {
                format!("no voice {q}; the voices are {}", ids.join(", "))
            }
        })?,
        None => found.first().map(|f| Found { id: f.id.clone(), dir: f.dir.clone() })
            .ok_or("no voices found: give --voice with a voice's folder, or set CEPS_VOICE_ROOT")?,
    };
    let packs = (host.packs)()?;
    let v = open(&f.dir)?;
    let fe = FrontEnd::of(&f.dir);
    let mut pcm = Vec::new();
    let r = render(&v, fe, true, &packs, text, Params::new(rate, pitch, volume),
                   &mut |c| pcm.extend_from_slice(c))?;
    let mut notes: Vec<String> = Vec::new();
    if !r.unknown.is_empty() {
        notes.push(format!("skipped unknown tags (their text is read): {}", r.unknown.join(", ")));
    }
    if !r.ignored.is_empty() {
        notes.push(format!("not done: {}", r.ignored.join(", ")));
    }
    if let Some(a) = r.aborted {
        notes.push(format!("{a}: the engine stops here, and so does this"));
    }
    Ok((pcm, v.sps, notes))
}

// -------------------------------------------------------------------- serve

struct Request {
    id: String,
    params: Params,
    nbytes: u64,
}

/// `speak <id> <rate> <pitch> <volume> <nbytes>`
fn parse_header(line: &[u8]) -> Option<Request> {
    let line = std::str::from_utf8(line).ok()?;
    let f: Vec<&str> = line.split(' ').filter(|s| !s.is_empty()).collect();
    if f.len() != 6 || f[0] != "speak" {
        return None;
    }
    Some(Request {
        id: f[1].to_string(),
        params: Params::new(number(f[2])?, number(f[3])?, number(f[4])?),
        nbytes: f[5].parse().ok()?,
    })
}

fn frame(out: &mut impl Write, kind: u8, body: &[u8]) -> std::io::Result<()> {
    out.write_all(&[kind])?;
    out.write_all(&(body.len() as u32).to_le_bytes())?;
    out.write_all(body)
}

fn serve(roots: &[PathBuf], host: &Host) -> i32 {
    let mut inp = std::io::stdin().lock();
    let mut out = BufWriter::new(std::io::stdout().lock());
    let mut found = discover(roots);
    let mut packs: Option<Packs> = None;
    // the voice in use, with its id and the front end it was built for
    let mut open_voice: Option<(String, Voice, FrontEnd)> = None;

    loop {
        let mut line = Vec::new();
        match inp.read_until(b'\n', &mut line) {
            Ok(0) => return 0,
            Ok(_) => {}
            Err(e) => {
                eprintln!("--ttsvoice serve: cannot read: {e}");
                return 1;
            }
        }
        while matches!(line.last(), Some(b'\n' | b'\r')) {
            line.pop();
        }
        if line == b"quit" {
            return 0;
        }
        let Some(req) = parse_header(&line) else {
            let msg = format!("bad request: {}", String::from_utf8_lossy(&line));
            eprintln!("--ttsvoice serve: {msg}");
            let _ = frame(&mut out, b'X', msg.as_bytes()).and_then(|_| out.flush());
            return 1;
        };
        let mut text = Vec::new();
        match inp.by_ref().take(req.nbytes).read_to_end(&mut text) {
            Ok(n) if n as u64 == req.nbytes => {}
            _ => {
                let _ = frame(&mut out, b'X', b"the text ended early").and_then(|_| out.flush());
                return 1;
            }
        }
        let text = String::from_utf8_lossy(&text);

        let reply = reply(&req, &text, &mut found, roots, &mut packs, &mut open_voice, host, &mut out);
        let sent = match reply {
            Ok(()) => frame(&mut out, b'E', b""),
            Err(Error::Request(msg)) => frame(&mut out, b'X', msg.as_bytes()),
            Err(Error::Io(e)) => Err(e),
        };
        if let Err(e) = sent.and_then(|_| out.flush()) {
            eprintln!("--ttsvoice serve: cannot write: {e}");
            return 1;
        }
    }
}

enum Error {
    /// The request failed: an `X` with this message.
    Request(String),
    /// stdout failed: the client is gone.
    Io(std::io::Error),
}

#[allow(clippy::too_many_arguments)]
fn reply(
    req: &Request,
    text: &str,
    found: &mut Vec<Found>,
    roots: &[PathBuf],
    packs: &mut Option<Packs>,
    open_voice: &mut Option<(String, Voice, FrontEnd)>,
    host: &Host,
    out: &mut impl Write,
) -> Result<(), Error> {
    if !found.iter().any(|f| f.id == req.id) {
        *found = discover(roots);
    }
    let Some(f) = found.iter().find(|f| f.id == req.id) else {
        return Err(Error::Request(format!("no voice {}", req.id)));
    };
    if open_voice.as_ref().is_none_or(|(id, _, _)| *id != req.id) {
        // drop the old voice before reading the new one
        *open_voice = None;
        let v = open(&f.dir).map_err(Error::Request)?;
        *open_voice = Some((req.id.clone(), v, FrontEnd::of(&f.dir)));
    }
    let Some((_, v, fe)) = open_voice.as_ref() else { unreachable!() };
    if text.trim().is_empty() {
        return frame(out, b'F', &v.sps.to_le_bytes()).map_err(Error::Io);
    }
    if packs.is_none() {
        *packs = Some((host.packs)().map_err(Error::Request)?);
    }
    let Some(packs) = packs.as_ref() else { unreachable!() };

    frame(out, b'F', &v.sps.to_le_bytes()).map_err(Error::Io)?;
    let mut failed: Option<std::io::Error> = None;
    let rendered = render(v, *fe, false, packs, text, req.params, &mut |chunk| {
        if failed.is_some() {
            return;
        }
        for part in le_bytes(chunk).chunks(FRAME_MAX) {
            if let Err(e) = frame(out, b'A', part) {
                failed = Some(e);
                return;
            }
        }
        failed = out.flush().err();
    });
    if let Some(e) = failed {
        return Err(Error::Io(e));
    }
    rendered.map(|_| ()).map_err(Error::Request)
}
