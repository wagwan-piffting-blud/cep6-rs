//! The Spanish front end against the engine, sample for sample.
//!
//! `_ref/es/manifest.tsv` lists Miguel renders from the real Swift 6.2.3
//! engine (`wine swift -n Miguel`, through `_out/oracle.py`): plain sentences,
//! one-syllable falling diphthongs, accents and `¿ ¡`, a 21-second
//! five-sentence paragraph, and (`es_t2w*`, from `_out/es_t2w*.txt`) the
//! number, date, time, money, ordinal, fraction, phone number, spelling and
//! symbol rules of ceplang_es.dll's `tokentowords`. `es_t2w_empty_*` end a
//! phrase on a word with no phones (`º ª °`), which leaves the word before it
//! phrase-medial to the engine; see `Phone::held`.
//!
//! Needs CEPS_VOICE_ROOT with Miguel and `_ref/es`; skips silently otherwise.

use std::path::Path;

fn check(dir: &str) {
    let Ok(root) = std::env::var("CEPS_VOICE_ROOT") else { return };
    let root = Path::new(&root);
    let Ok(v) = ceps::Voice::open(root.join("Miguel")) else { return };
    let dir = root.join("_ref").join(dir);
    let Ok(manifest) = std::fs::read_to_string(dir.join("manifest.tsv")) else { return };

    let mut n = 0;
    let mut failed = Vec::new();
    for line in manifest.lines().filter(|l| !l.trim().is_empty()) {
        let (file, text) = line.split_once('\t').expect("file<TAB>text");
        let (want, _) = ceps::wav::read(dir.join(file)).expect("reference wav");
        let (seq, _, _) = ceps::es::text_to_phones(text);
        let got: Vec<i16> = ceps::say_phones(&v, &seq).into_iter().flat_map(|s| s.pcm).collect();
        n += 1;
        if got != want {
            let at = got.iter().zip(&want).take_while(|(a, b)| a == b).count();
            failed.push(format!("{file}: first difference at {at} ({} vs {} samples): {text}",
                                got.len(), want.len()));
        }
    }
    assert!(n > 0);
    assert!(failed.is_empty(), "{} of {n} differ:\n{}", failed.len(), failed.join("\n"));
}

#[test]
fn miguel_matches_the_engine_bit_for_bit() {
    check("es");
}

#[test]
fn spanish_voices_are_detected() {
    let Ok(root) = std::env::var("CEPS_VOICE_ROOT") else { return };
    let root = Path::new(&root);
    if root.join("Miguel").is_dir() {
        assert!(ceps::es::voice_is_spanish(&root.join("Miguel")));
    }
    if root.join("William").is_dir() {
        assert!(!ceps::es::voice_is_spanish(&root.join("William")));
    }
}
