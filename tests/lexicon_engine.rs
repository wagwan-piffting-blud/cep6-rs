//! The English lexicon lookup against swift.dll's own search, entry for entry.
//!
//! `_out/lex_engine_ref.tsv` (from `_out/gen_lex_engine_ref.py`, an emulation of
//! `sub_62b0` / `sub_5e90` over ceplex_us.dll's compressed data) holds the
//! engine's answer for every word under `'0'`, under each part of speech its
//! entries carry, and under one they never carry. Words the addenda answer
//! first are skipped: the engine consults those before the compressed data too.
//!
//! Needs CEPS_VOICE_ROOT (for `_out`); skips silently otherwise.

use std::path::Path;

#[test]
fn every_lookup_matches_the_engines_search() {
    let Ok(root) = std::env::var("CEPS_VOICE_ROOT") else { return };
    let Ok(raw) = std::fs::read(Path::new(&root).join("_out").join("lex_engine_ref.tsv")) else {
        return;
    };
    let path = std::env::var("CEPS_CEPLEX")
        .unwrap_or_else(|_| format!("{}/packs/ceplex.bin", env!("CARGO_MANIFEST_DIR")));
    let cep = ceps::CepLex::open(path).expect("ceplex pack");

    let text: String = raw.iter().map(|&b| b as char).collect();
    let mut n = 0;
    let mut failed = Vec::new();
    for line in text.lines() {
        let mut f = line.split('\t');
        let (Some(word), Some(pos), Some(want)) = (f.next(), f.next(), f.next()) else { continue };
        if ceps::CepLex::addendum(word).is_some() {
            continue;
        }
        let got = if pos == "0" { cep.lookup(word) } else { cep.lookup_tag(word, Some(pos)) };
        let got = got.map_or_else(|| "-".to_string(), |p| p.join(" "));
        n += 1;
        if got != want {
            failed.push(format!("{word}/{pos}: engine {want}, ours {got}"));
        }
    }
    assert!(n > 29000, "only {n} rows");
    assert!(failed.is_empty(), "{} of {n} differ:\n{}", failed.len(),
            failed[..failed.len().min(40)].join("\n"));
}
