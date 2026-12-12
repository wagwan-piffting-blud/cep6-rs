//! Where voices are kept, so a voice can be named rather than given by path.
//! The CLI, the GUI and `--ttsvoice` all look in the same places.
//!
//! On Windows the `ProgramFiles` variables already say which Windows this is
//! and how this process sees it: 32-bit Windows has only `ProgramFiles`
//! (`C:\Program Files`); on 64-bit Windows a 32-bit process gets
//! `ProgramFiles` = `C:\Program Files (x86)` and `ProgramW6432` =
//! `C:\Program Files`, and a 64-bit one sees both folders. Checking all three
//! covers a 64-bit Swift, an older 32-bit Swift, and either build of us.

use std::path::{Path, PathBuf};

/// Folders that hold voice folders, most specific first: `$CEPS_VOICE_ROOT`,
/// then Cepstral Swift's install locations. Only folders that exist.
pub fn voice_roots() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(r) = std::env::var_os("CEPS_VOICE_ROOT") {
        roots.push(r.into());
    }
    if cfg!(windows) {
        for var in ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"] {
            if let Some(p) = std::env::var_os(var) {
                roots.push(Path::new(&p).join("Cepstral").join("voices"));
            }
        }
    } else {
        roots.push("/opt/swift/voices".into());
    }
    existing(roots)
}

/// Every folder voices are looked for in when none is given, most specific
/// first: `$CEPS_VOICE_ROOT`, the `voices` folder beside the executable
/// (where an installed Windows GUI keeps the voices it bundles), the app's
/// bundled voices when this is the macOS speech extension's copy of it,
/// `extra` (the GUI passes its bundle's resource folder, which on Linux and
/// macOS is elsewhere), Cepstral Swift's install locations, and in a debug
/// build the folder this repo sits in. Only folders that exist, each once.
pub fn default_roots(extra: &[PathBuf]) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(r) = std::env::var_os("CEPS_VOICE_ROOT") {
        roots.push(r.into());
    }
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        roots.push(dir.join("voices"));
        if let Some(contents) = extension_app_contents(&dir) {
            roots.push(contents.join("Resources").join("voices"));
        }
    }
    roots.extend(extra.iter().cloned());
    roots.extend(voice_roots());
    if cfg!(debug_assertions) {
        roots.push(Path::new(env!("CARGO_MANIFEST_DIR")).join(".."));
    }
    existing(roots)
}

/// `Ceps.app/Contents` when `exe_dir` is
/// `Ceps.app/Contents/PlugIns/<name>.appex/Contents/MacOS`, where the macOS
/// speech extension runs its copy of the app's binary.
fn extension_app_contents(exe_dir: &Path) -> Option<PathBuf> {
    let contents = exe_dir.parent()?;
    let appex = contents.parent()?;
    let plugins = appex.parent()?;
    let is = |p: &Path, name: &str| p.file_name().is_some_and(|n| n == name);
    (is(exe_dir, "MacOS") && is(contents, "Contents") && appex.extension().is_some_and(|e| e == "appex")
        && is(plugins, "PlugIns"))
        .then(|| plugins.parent().map(Path::to_path_buf))
        .flatten()
}

fn existing(roots: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut seen: Vec<PathBuf> = Vec::new();
    for r in roots {
        if r.is_dir() && !seen.iter().any(|s| same_dir(s, &r)) {
            seen.push(r);
        }
    }
    seen
}

fn same_dir(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

/// The voices in `root`: `root` itself if it is a voice folder, else each
/// folder in it that holds a voice.idx, sorted.
pub fn scan(root: &Path) -> Vec<PathBuf> {
    if root.join("voice.idx").is_file() {
        return vec![root.to_path_buf()];
    }
    let Ok(rd) = std::fs::read_dir(root) else { return Vec::new() };
    let mut found: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.join("voice.idx").is_file())
        .collect();
    found.sort();
    found
}

/// `name` as a voice folder: itself if it is one, else, when it is a bare
/// name such as `David`, the folder of that name in the first default root
/// that has one. `None` when neither holds a voice.idx.
pub fn find_voice(name: &str) -> Option<PathBuf> {
    let p = Path::new(name);
    if p.join("voice.idx").is_file() {
        return Some(p.to_path_buf());
    }
    if p.components().count() != 1 {
        return None;
    }
    default_roots(&[]).into_iter().map(|r| r.join(name)).find(|d| d.join("voice.idx").is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_speech_extension_finds_its_app() {
        let x = Path::new("/Applications/Ceps.app/Contents/PlugIns/TTSVoice.appex/Contents/MacOS");
        assert_eq!(extension_app_contents(x), Some(PathBuf::from("/Applications/Ceps.app/Contents")));
        assert_eq!(extension_app_contents(Path::new("/Applications/Ceps.app/Contents/MacOS")), None);
        assert_eq!(extension_app_contents(Path::new("/usr/bin")), None);
    }
}
