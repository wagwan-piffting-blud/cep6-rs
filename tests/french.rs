//! The French front end against the engine, sample for sample.
//!
//! `_ref/fr/manifest.tsv` lists Jean-Pierre renders from the real Swift 6.2.3
//! engine (native Linux swift, `/opt/swift/bin/swift -n Jean-Pierre`, through
//! `_out/oracle.py`). `fr_plain_*` (`_out/fr_plain.txt`) are sentences with
//! no numbers or abbreviations: lexicon and LTS, the tagger, phrasing,
//! liaison (`les enfants`, `dix enfants`, `huit ans`, `vingt amis`) and the
//! final-schwa postlex. `fr_front_*` add utterance breaks, `; : ( ) « »`,
//! capitals, rare words through the LTS and a four-sentence paragraph;
//! `fr_pos_*` homographs whose entry the tagger's tag picks (`le couvent`
//! against `les poules couvent`). `fr_t2w_cases*` (`_out/fr_t2w_cases*.txt`)
//! are libceplang_fr's tokentowords: elision, hyphens, abbreviations, units,
//! roman numerals, cardinals, decimals, ordinals, times, money, phone
//! numbers, symbols, spelling; text of nothing but symbols (`,` `...` `@`)
//! is the engine's lone pause.
//!
//! Needs CEPS_VOICE_ROOT with Jean-Pierre and `_ref/fr`; skips silently
//! otherwise.

use std::path::Path;

#[test]
fn jean_pierre_matches_the_engine_bit_for_bit() {
    let Ok(root) = std::env::var("CEPS_VOICE_ROOT") else { return };
    let root = Path::new(&root);
    let Ok(v) = ceps::Voice::open(root.join("Jean-Pierre")) else { return };
    let dir = root.join("_ref").join("fr");
    let Ok(manifest) = std::fs::read_to_string(dir.join("manifest.tsv")) else { return };

    let mut n = 0;
    let mut failed = Vec::new();
    for line in manifest.lines().filter(|l| !l.trim().is_empty()) {
        let (file, text) = line.split_once('\t').expect("file<TAB>text");
        let (want, _) = ceps::wav::read(dir.join(file)).expect("reference wav");
        let (seq, _, _) = ceps::fr::text_to_phones(text);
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

/// `fr_pos_tagger` against the engine: every `(word, pos)` the engine passed
/// to `lex_lookup` in `_out/fr_t2w_engine*.txt` (`_out/fr_words.py`
/// captures: `## text`, then `word<TAB>pos` lines).
#[test]
fn tags_match_the_engine() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../_out");
    let mut n = 0;
    let mut bad = Vec::new();
    for k in ["", "2", "3", "4", "5"] {
        let Ok(raw) = std::fs::read_to_string(dir.join(format!("fr_t2w_engine{k}.txt"))) else {
            continue;
        };
        let mut text: Option<&str> = None;
        let mut want: Vec<(String, String)> = Vec::new();
        let mut flush = |text: Option<&str>, want: &mut Vec<(String, String)>| {
            if let Some(t) = text {
                let got = ceps::fr::tagged(t);
                n += 1;
                if got != *want {
                    bad.push(format!("{t:?}\n  engine: {want:?}\n  ours:   {got:?}"));
                }
            }
            want.clear();
        };
        for line in raw.lines() {
            if let Some(t) = line.strip_prefix("## ") {
                flush(text, &mut want);
                text = Some(t);
            } else if let Some((w, p)) = line.split_once('\t') {
                want.push((w.to_string(), p.to_string()));
            }
        }
        flush(text, &mut want);
    }
    if n == 0 {
        return;
    }
    assert!(bad.is_empty(), "{} of {n} differ:\n{}", bad.len(), bad.join("\n"));
    eprintln!("{n} texts tagged as the engine tags them");
}

#[test]
fn french_voices_are_detected() {
    let Ok(root) = std::env::var("CEPS_VOICE_ROOT") else { return };
    let root = Path::new(&root);
    if root.join("Jean-Pierre").is_dir() {
        assert!(ceps::fr::voice_is_french(&root.join("Jean-Pierre")));
        assert!(!ceps::es::voice_is_spanish(&root.join("Jean-Pierre")));
    }
    for other in ["William", "Miguel"] {
        if root.join(other).is_dir() {
            assert!(!ceps::fr::voice_is_french(&root.join(other)));
        }
    }
}
