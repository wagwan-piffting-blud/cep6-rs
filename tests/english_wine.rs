//! English text against the engine, sample for sample.
//!
//! `_ref/en/manifest.tsv` lists William renders from the real Swift 6.2.3
//! engine under Wine (`_out/oracle.py`). They pin the target features ported
//! from swift.dll -- `lisp_finalityp` (@0x10c40) and the phoneset tests that
//! used to be learned from the unit database -- across phrase-final obstruent
//! codas ("She helped.", "He asked."), "Brown fox jumps." (`lisp_fric_affric`
//! on `s` before `jh`), and sentences built around `er`, nasals, approximants,
//! `l j` and fricative-affricate pairs.
//!
//! Needs CEPS_VOICE_ROOT with William and `_ref/en`; skips silently otherwise.

use std::path::Path;

fn pack(var: &str, name: &str) -> String {
    std::env::var(var)
        .unwrap_or_else(|_| format!("{}/packs/{name}", env!("CARGO_MANIFEST_DIR")))
}

#[test]
fn william_matches_the_engine_bit_for_bit() {
    let Ok(root) = std::env::var("CEPS_VOICE_ROOT") else { return };
    let root = Path::new(&root);
    let Ok(v) = ceps::Voice::open(root.join("William")) else { return };
    let dir = root.join("_ref").join("en");
    let Ok(manifest) = std::fs::read_to_string(dir.join("manifest.tsv")) else { return };
    let cep = ceps::CepLex::open(pack("CEPS_CEPLEX", "ceplex.bin")).expect("ceplex pack");
    let pos = std::fs::read(pack("CEPS_POS", "pos.bin"))
        .ok()
        .and_then(ceps::PosTag::from_bytes);

    let mut n = 0;
    let mut failed = Vec::new();
    for line in manifest.lines().filter(|l| !l.trim().is_empty()) {
        let (file, text) = line.split_once('\t').expect("file<TAB>text");
        let (want, _) = ceps::wav::read(dir.join(file)).expect("reference wav");
        let (seq, _, _) = ceps::lex::text_to_phones_tagged(&cep, pos.as_ref(), text,
                                                           ceps::DigitStyle::Cardinal);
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
