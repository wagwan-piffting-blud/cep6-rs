//! Canadian French: the front end of voices built on `ceplang_fr` and
//! `ceplex_fr` (Jean-Pierre).
//!
//! Read from the Linux engine's own libraries, which carry their symbols and
//! DWARF: libceplang_fr.so.6.2 (tokenizer sets, utterance breaker,
//! tokentowords, part-of-speech rules, phrasing tree) and libceplex_fr.so.6.2
//! (lexicon, letter to sound, syllable boundary, liaison and schwa postlex).
//! `_out/gen_fr.py` extracts the data into `fr_tables` and
//! `packs/ceplex_fr.bin`.
//!
//! As for Spanish, the phoneset is the shared 121-phone table and the target
//! cost is the English 6.2 expression, so from the Segment relation on
//! `target`, `select` and `synth` serve unchanged. The voice's own
//! `unit_name_params` (no stress vowels; `blist` fusing `ao`/`oe`/`eh` with a
//! following `r`; S-stops; `jh`/`zh` onsets) give `fr_unit_name`'s names
//! through the shared naming rules.
//!
//! The engine works on iso8859-15 bytes. Here text is carried one char per
//! byte (U+0000..U+00FF standing for byte 0x00..0xFF): `to_bytes` maps the
//! caller's text in, `from_bytes` maps it back out for display.

use crate::ceplex::CepLex;
use crate::fr_t2w::TokState;
use crate::fr_tables as t;
use crate::rules::Phone;
use crate::token::{Tok, Word};
use std::path::Path;
use std::sync::OnceLock;

static PACK: &[u8] = include_bytes!("../packs/ceplex_fr.bin");

fn lexicon() -> &'static CepLex {
    static LEX: OnceLock<CepLex> = OnceLock::new();
    LEX.get_or_init(|| CepLex::from_bytes(PACK.to_vec()).expect("packs/ceplex_fr.bin"))
}

fn bytes_of(s: &str) -> Vec<u8> {
    s.chars().map(|c| c as u32 as u8).collect()
}

/// Does the voice in `dir` use the French front end? Its `settings.txt`
/// names the language module it was built against.
pub fn voice_is_french(dir: &Path) -> bool {
    std::fs::read(dir.join("settings.txt"))
        .map(|b| String::from_utf8_lossy(&b).contains("ceplang_fr"))
        .unwrap_or(false)
}

/// The caller's text as iso8859-15 bytes, one char per byte. A char the
/// encoding lacks becomes `?`.
pub fn to_bytes(text: &str) -> String {
    text.chars()
        .map(|c| {
            let b = match c {
                '€' => 0xa4,
                'Š' => 0xa6,
                'š' => 0xa8,
                'Ž' => 0xb4,
                'ž' => 0xb8,
                'Œ' => 0xbc,
                'œ' => 0xbd,
                'Ÿ' => 0xbe,
                '\u{a4}' | '\u{a6}' | '\u{a8}' | '\u{b4}' | '\u{b8}' | '\u{bc}' | '\u{bd}'
                | '\u{be}' => b'?',
                c if (c as u32) < 0x100 => c as u32 as u8,
                _ => b'?',
            };
            char::from(b)
        })
        .collect()
}

/// Byte-chars back to readable text.
pub fn from_bytes(s: &str) -> String {
    s.chars()
        .map(|c| match c as u32 {
            0xa4 => '€',
            0xa6 => 'Š',
            0xa8 => 'š',
            0xb4 => 'Ž',
            0xb8 => 'ž',
            0xbc => 'Œ',
            0xbd => 'œ',
            0xbe => 'Ÿ',
            _ => c,
        })
        .collect()
}

// ------------------------------------------------------- text processing

/// Tokens of byte-char text (`to_bytes` first).
pub fn tokenize(text: &str) -> Vec<Tok> {
    crate::token::tokenize_split_with(text, &[], t::PREPUNCT, t::POSTPUNCT,
                                      &|c: char| t::WHITESPACE.contains(c)).0
}

fn upper(c: Option<char>) -> bool {
    // strchr into "A..Z" also finds the terminator
    c.map_or(true, |c| c.is_ascii_uppercase())
}

/// libceplang_fr's `fr_utt_break`: does the utterance end after `toks[i]`?
/// `fr_common_abbrevs` is a lone NULL, so its abbreviation test never holds.
pub fn utt_break(toks: &[Tok], i: usize) -> bool {
    // the tail skips tokens a <say-as> marked `nsw` "ignore"
    let Some(tail) = toks[..=i].iter().rev().find(|t| t.nsw.as_deref() != Some("ignore")) else {
        return false;
    };
    let Some(next) = toks.get(i + 1) else { return true };
    let (name, punc, ws, token) = (&tail.name, &tail.punc, &next.ws, &next.name);
    let len = |s: &str| s.chars().count();
    if ws.find('\n') != ws.rfind('\n') {
        return true;
    }
    if punc.contains([':', ';', '?', '!']) {
        return true;
    }
    if punc.contains('.') {
        let last_digit = name.chars().next_back().map_or(true, |c| c.is_ascii_digit());
        if last_digit && upper(token.chars().next()) {
            return false;
        }
        if len(ws) > 1 || ws == "\n" {
            return true;
        }
        let first = name.chars().next();
        if upper(token.chars().next()) && !upper(name.chars().next_back()) {
            if len(name) > 3 || !upper(first) {
                return true;
            }
        }
        if first.map_or(true, |c| c.is_ascii_lowercase()) && len(name) > 3 {
            return true;
        }
    }
    len(token) > 42 || len(name) > 42
}

/// The words the engine looks up for `text` (UTF-8), in order, as readable
/// text: what `_out/fr_words.py` prints from the engine itself.
pub fn words(text: &str) -> Vec<String> {
    utterances(tokenize(&to_bytes(text)))
        .iter()
        .flat_map(|toks| crate::fr_t2w::utterance(toks).0)
        .map(|w| from_bytes(&w.text))
        .collect()
}

/// `words`, each with the tag `fr_pos_tagger` gives it: the `(word, pos)`
/// pairs `_out/fr_words.py` prints from the engine.
pub fn tagged(text: &str) -> Vec<(String, String)> {
    utterances(tokenize(&to_bytes(text)))
        .iter()
        .flat_map(|toks| utterance_words(toks))
        .map(|w| (from_bytes(&w.text), w.pos))
        .collect()
}

/// The same loop as `token::utterances`, with this breaker.
pub fn utterances(toks: Vec<Tok>) -> Vec<Vec<Tok>> {
    let mut out: Vec<Vec<Tok>> = Vec::new();
    let mut cur: Vec<Tok> = Vec::new();
    let mut read = 0usize;
    for j in 0..toks.len() {
        let marked = j > 0 && toks[j - 1].utt_end;
        let mut brk = marked;
        let n = read;
        read += 1;
        if n > crate::token::MAX_SENTENCE || (j > 0 && !marked && utt_break(&toks, j - 1)) {
            brk = true;
            read = 0;
        }
        if brk && !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
        cur.push(toks[j].clone());
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// libceplang_fr's phrasing tree for one word: `true` is `BB`. The same six
/// features as Spanish's, read the same way; `tok` is `None` for a word whose
/// token a later rule deleted.
fn phrase_break(tok: Option<(bool, &str, &str)>, brk: bool, last: bool, final_word: bool) -> bool {
    let get = |f: &str| -> String {
        match (f, tok) {
            ("break", _) => if brk { "1" } else { "0" }.into(),
            ("n.name", _) => if final_word { "0" } else { "x" }.into(),
            (_, None) => "0".into(),
            ("R:Token.n.name", _) => if last { "0" } else { "x" }.into(),
            ("R:Token.parent.break", Some((b, _, _))) => if b { "1" } else { "0" }.into(),
            ("R:Token.parent.n.name", Some((_, next, _))) => next.into(),
            ("R:Token.parent.punc", Some((_, _, punc))) => if punc.is_empty() { "0" } else { punc }.into(),
            _ => "0".into(),
        }
    };
    crate::token::cart_interpret(&t::PHRASING_NODES, &t::PHRASING_FEATS, &get) == "BB"
}

/// A word of the Word relation: its text (byte-chars), the phrase break after
/// it, and the part of speech `fr_pos_tagger` gives it.
#[derive(Debug, Clone)]
pub struct FrWord {
    pub text: String,
    pub brk: bool,
    pub pos: String,
}

fn has_suffix(name: &str, suf: &str) -> bool {
    name.len() > suf.len() && name.ends_with(suf)
}

/// libceplang_fr's `fr_pos_tagger`: a token's own `pos` feature, else closed
/// word lists, then suffixes. Its "content" value is the string `"0"`.
fn tag(words: &[Word], state: &[TokState]) -> Vec<String> {
    let mut pos: Vec<String> = Vec::with_capacity(words.len());
    for (k, w) in words.iter().enumerate() {
        let st = &state[w.tok];
        if let Some(p) = st.pos.as_ref().filter(|_| !st.orphaned) {
            pos.push(p.clone());
            continue;
        }
        let name = w.text.as_str();
        let ppos = if k > 0 { pos[k - 1].as_str() } else { "0" };
        let nname = words.get(k + 1).map_or("0", |x| x.text.as_str());
        let p = if t::DETERMINERS.contains(&name) {
            if ppos == "P" && t::DET_AMBIG_PRONOUNS.contains(&name) {
                "P"
            } else if ppos != "V" && t::DET_AMBIG_PREP.contains(&name) {
                "p"
            } else {
                "d"
            }
        } else if t::PRONOUNS.contains(&name) {
            "P"
        } else if t::PREPOSITIONS.contains(&name) {
            "p"
        } else if has_suffix(name, "ent") {
            if k > 0 && ppos != "d" {
                // `n.name` against "d", as the code has it
                if nname == "d" { "N" } else { "V" }
            } else {
                "N"
            }
        } else if has_suffix(name, "er") {
            "V"
        } else if name == "forte" {
            "J"
        } else {
            "0"
        };
        pos.push(p.to_string());
    }
    pos
}

/// One utterance's tokens to words, with the phrase breaks and tags.
pub fn utterance_words(toks: &[Tok]) -> Vec<FrWord> {
    let (flat, state) = crate::fr_t2w::utterance(toks);
    let next_name = |i: usize| {
        (i + 1..state.len())
            .find(|&j| !state[j].deleted)
            .map_or_else(|| "0".to_string(), |j| state[j].name.clone())
    };
    let pos = tag(&flat, &state);
    let total = flat.len();
    let mut out = Vec::with_capacity(total);
    for (k, w) in flat.iter().enumerate() {
        let i = w.tok;
        let last = flat.get(k + 1).map_or(true, |x| x.tok != i);
        let next = next_name(i);
        let tok = (!state[i].orphaned).then(|| (toks[i].brk, next.as_str(), state[i].punc.as_str()));
        let brk = phrase_break(tok, w.brk, last, k + 1 == total);
        out.push(FrWord { text: w.text.clone(), brk, pos: pos[k].clone() });
    }
    out
}

// --------------------------------------------------------------- lexicon

/// libswift's `lex_lookup` for ceplex_fr: the key is the tag's first byte
/// and the word. The addenda come first, matching when the words are equal
/// and the two tag bytes are, or either is `'0'`; then the entries; then
/// letter to sound. The phones keep their syllable digits (`aan9`).
pub fn lookup(word: &str, pos: &str) -> (Vec<String>, bool) {
    let want = pos.bytes().next().unwrap_or(b'0');
    for (key, phones) in t::ADDENDA.iter() {
        let kp = key.as_bytes()[0];
        if &key[1..] == word && (want == b'0' || kp == want || kp == b'0') {
            return (phones.iter().map(|p| p.to_string()).collect(), false);
        }
    }
    let lx = lexicon();
    match lx.lookup_flat(&bytes_of(word), want) {
        Some(p) => (p, false),
        None => (lx.lts(word), true),
    }
}

/// libswift's `in_lex` with tag `"0"`: an addenda entry under any tag, or a
/// compiled entry. `lookup` without its letter-to-sound fallback.
pub(crate) fn in_lexicon(word: &str) -> bool {
    t::ADDENDA.iter().any(|(key, _)| &key[1..] == word)
        || lexicon().lookup_flat(&bytes_of(word), b'0').is_some()
}

/// ceplex_fr's vowel test: the name's first byte is in "aeiou" (`strchr`
/// also finds the terminator, so an empty name passes).
fn fr_vowel(p: &str) -> bool {
    p.bytes().next().map_or(true, |c| b"aeiou".contains(&c))
}

/// `ceplex_fr_syl_boundary`, asked after each segment: `syl` holds the
/// current syllable's segments so far, `rest` the items still to come.
/// Maximal onset over the pair and triple lists, never before `ng`.
fn syl_boundary(syl: &[&str], rest: &[&str]) -> bool {
    let Some(&first) = rest.first() else { return true };
    if first == "pau" {
        return true;
    }
    if !rest.iter().any(|p| fr_vowel(p)) || !syl.iter().any(|p| fr_vowel(p)) {
        return false;
    }
    if fr_vowel(first) {
        return true;
    }
    if rest.len() < 2 || first == "ng" {
        return false;
    }
    if fr_vowel(rest[1]) {
        return true;
    }
    if rest.len() >= 3 && fr_vowel(rest[2]) {
        return t::ONSET_PAIRS.contains(&format!("{}{}", rest[0], rest[1]).as_str());
    }
    if rest.len() >= 4 && fr_vowel(rest[3]) {
        return t::ONSET_TRIPLES.contains(&format!("{}{}{}", rest[0], rest[1], rest[2]).as_str());
    }
    false
}

/// libswift's `default_lexical_insertion` for one word, as `es::insert_word`
/// with French's boundary test. Every phone of a syllable carries the
/// syllable's digit (`target` takes a syllable's stress as its phones' max).
pub fn insert_word(items: &[String], word: &str) -> Vec<Phone> {
    let marks = items.iter().any(|x| x == "." || x == "SB");
    let mut segs: Vec<(String, usize)> = Vec::new();
    let mut stress: Vec<u8> = Vec::new();
    let mut open = false;
    for (k, it) in items.iter().enumerate() {
        if !open {
            stress.push(0);
            open = true;
        }
        let syl = stress.len() - 1;
        if marks && (it == "." || it == "SB") {
            open = false;
            continue;
        }
        let (name, digit) = match it.char_indices().last() {
            Some((i, c)) if c.is_ascii_digit() && !crate::phoneset::known(it) => (&it[..i], Some(c)),
            _ => (it.as_str(), None),
        };
        if let Some(d) = digit {
            stress[syl] = d as u8 - b'0';
        }
        if name.is_empty() {
            continue;
        }
        segs.push((name.to_string(), syl));
        if !marks {
            let cur: Vec<&str> = segs.iter()
                .filter(|(_, s)| *s == syl)
                .map(|(p, _)| p.as_str())
                .collect();
            let rest: Vec<&str> = items[k + 1..].iter().map(|s| s.as_str()).collect();
            if syl_boundary(&cur, &rest) {
                open = false;
            }
        }
    }
    segs.iter()
        .enumerate()
        .map(|(i, (p, syl))| Phone {
            phone: p.clone(),
            stress: stress[*syl],
            word: Some(word.to_string()),
            word_id: 0,
            syl_end: Some(segs.get(i + 1).map_or(true, |(_, s)| s != syl)),
            dur: None,
            held: false,
        })
        .collect()
}

// --------------------------------------------------------------- postlex

/// A segment of one utterance for the postlex: the phone, its word (an index
/// into the utterance's words, `None` for a pause) and syllable.
struct Seg {
    p: Phone,
    word: Option<usize>,
    syl: usize,
}

/// `ceplex_fr_postlex` on one utterance, then the stress it leaves: every
/// word's last syllable is `1`, the rest keep their lexicon digit.
///
/// Liaison: a word's last segment, closing a last syllable marked `9`, is a
/// latent consonant; it goes before a consonant or a pause, or before a word
/// in the no-liaison list. `dix`, `six`, `huit`, `vingt` and `cinq` keep it
/// before a pause, and `dix`/`six` voice it to `z` (unless the next segment
/// is `s`); `plus`, `un` and `une` keep it before a no-liaison word.
///
/// Schwa: a word-final `ax` closing a last syllable marked `9` or `6` goes,
/// with its syllable when it is alone in it, except after a consonant plus
/// `r` or `l` in its own syllable with a pause (or nothing) next.
fn postlex(segs: &mut Vec<Seg>, words: &[FrWord]) {
    fn syl_last(s: &[Seg], i: usize) -> bool {
        s.get(i + 1).map_or(true, |n| n.syl != s[i].syl)
    }
    fn word_last_syl(s: &[Seg], i: usize) -> bool {
        let w = s[i].word;
        !s[i + 1..].iter().take_while(|n| n.word == w).any(|n| n.syl != s[i].syl)
    }
    fn syl_pos(s: &[Seg], i: usize) -> usize {
        s[..i].iter().rev().take_while(|n| n.syl == s[i].syl && n.word.is_some()).count()
    }
    let name_of = |w: Option<usize>| w.map_or("0", |k| words[k].text.as_str());
    let next_word = |w: Option<usize>| w.and_then(|k| words.get(k + 1)).map_or("0", |x| x.text.as_str());
    let in_list = |w: &str| t::NO_LIAISON.contains(&w);

    let mut i = 0;
    while i < segs.len() {
        let s = &segs[i];
        let candidate = s.word.is_some()
            && syl_last(segs, i)
            && word_last_syl(segs, i)
            && s.p.stress == 9;
        if !candidate {
            i += 1;
            continue;
        }
        let word = name_of(s.word);
        let nword = next_word(s.word);
        let next = segs.get(i + 1);
        let Some(nx) = next else { break };
        let next_in_syl = nx.word.is_some();
        let next_is_s = nx.p.phone == "s";
        let next_cons = crate::phoneset::vc(&nx.p.phone) == "-";
        let mut voice = false;
        let check = match word {
            "dix" | "six" => {
                if !next_in_syl || in_list(nword) {
                    false
                } else {
                    voice = !next_is_s;
                    true
                }
            }
            "huit" | "vingt" | "cinq" => next_in_syl && !in_list(nword),
            "plus" | "un" | "une" => !in_list(nword),
            _ => true,
        };
        if !check {
            i += 1;
            continue;
        }
        if voice {
            segs[i].p.phone = "z".into();
        }
        if next_cons || in_list(nword) {
            segs.remove(i);
            continue;
        }
        i += 1;
    }

    let mut i = 0;
    while i < segs.len() {
        let s = &segs[i];
        let candidate = s.word.is_some()
            && s.p.phone == "ax"
            && syl_last(segs, i)
            && word_last_syl(segs, i)
            && (s.p.stress == 9 || s.p.stress == 6);
        if !candidate {
            i += 1;
            continue;
        }
        let keep = i > 0
            && matches!(segs[i - 1].p.phone.as_str(), "r" | "l")
            && syl_pos(segs, i) >= 2
            && segs.get(i + 1).map_or(true, |n| n.p.phone == "pau");
        if keep {
            i += 1;
        } else {
            segs.remove(i);
        }
    }

    let n = segs.len();
    for i in 0..n {
        if segs[i].word.is_some() && word_last_syl(segs, i) {
            segs[i].p.stress = 1;
        }
        segs[i].p.syl_end = Some(syl_last(segs, i));
    }
}

/// Text to the phone stream `speak::say_phones` takes: a pause opening each
/// utterance and closing each phrase, two at a sentence boundary. Also the
/// words the LTS spoke, and the words nothing could pronounce (readable).
pub fn text_to_phones(text: &str) -> (Vec<Phone>, Vec<String>, Vec<String>) {
    let mut out: Vec<Phone> = Vec::new();
    let mut guessed = Vec::new();
    let mut missing = Vec::new();
    let mut word_id = 0u32;
    let mut syl = 0usize;
    let utts = utterances(tokenize(&to_bytes(text)));
    for toks in &utts {
        let words = utterance_words(toks);
        let mut segs: Vec<Seg> = vec![Seg { p: Phone::pause(), word: None, syl: 0 }];
        for (k, w) in words.iter().enumerate() {
            let (items, from_lts) = lookup(&w.text, &w.pos);
            let p = insert_word(&items, &w.text);
            if p.is_empty() {
                if let Some(q) = segs.last_mut().filter(|q| q.word.is_some()) {
                    q.p.held = true;
                }
                missing.push(from_bytes(&w.text));
            } else {
                if from_lts {
                    guessed.push(from_bytes(&w.text));
                }
                word_id += 1;
                let mut prev_end = true;
                for mut q in p {
                    if prev_end {
                        syl += 1;
                    }
                    prev_end = q.syl_end == Some(true);
                    q.word_id = word_id;
                    segs.push(Seg { p: q, word: Some(k), syl });
                }
            }
            if w.brk && k + 1 < words.len() && segs.last().is_some_and(|s| s.word.is_some()) {
                syl += 1;
                segs.push(Seg { p: Phone::pause(), word: None, syl });
            }
        }
        if segs.last().is_some_and(|s| s.word.is_some()) {
            syl += 1;
            segs.push(Seg { p: Phone::pause(), word: None, syl });
        }
        if segs.len() == 2 {
            // nothing spoken: the utterance is its two pauses' worth of nothing
            continue;
        }
        postlex(&mut segs, &words);
        out.extend(segs.into_iter().map(|s| s.p));
    }
    if out.is_empty() {
        out.push(Phone::pause());
    }
    (out, guessed, missing)
}
