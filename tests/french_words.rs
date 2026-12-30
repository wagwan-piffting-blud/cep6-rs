//! libceplang_fr's tokentowords against the engine: every word native swift
//! (Jean-Pierre) passes to `lex_lookup`, in order, as `_out/fr_words.py`
//! captured it. `french_words.tsv` rows are the text, then each word,
//! tab-separated.

#[test]
fn words_match_the_engine() {
    let tsv = include_str!("french_words.tsv");
    let mut bad = Vec::new();
    let mut n = 0;
    for line in tsv.lines() {
        if line.is_empty() {
            continue;
        }
        let mut f = line.split('\t');
        let text = f.next().unwrap();
        let want: Vec<&str> = f.collect();
        let got = ceps::fr::words(text);
        n += 1;
        if got != want {
            bad.push(format!("{text:?}\n  engine: {want:?}\n  ours:   {got:?}"));
        }
    }
    assert!(n > 0);
    assert!(bad.is_empty(), "{} of {n} differ:\n{}", bad.len(), bad.join("\n"));
    eprintln!("{n} texts match");
}
