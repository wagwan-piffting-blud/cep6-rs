//! Americas Spanish: the front end of voices built on `ceplang_es` and
//! `ceplex_es` (Miguel).
//!
//! Only the front end is language-specific. ceplang_es.dll's phoneset is the
//! same 121-phone table as English's, row for row, and Miguel's target cost is
//! the English 6.2 expression, so from the Segment relation on everything in
//! `target`, `select` and `synth` serves unchanged.
//!
//! Pronunciation is almost all rules. ceplex_es.dll compiles only 98 entries
//! (letter names, month abbreviations, a few symbols and place names); every
//! other word goes through six flite `lts_rewrites` passes, read out of the
//! DLL into `es_tables`. Syllables come from the `-` the `syl` pass inserts,
//! and for lexicon entries from the DLL's own maximal-onset test.
//!
//! The postlex is swift.dll's `lexicon_general_postlex`, which only acts on a
//! voice whose `unit_name_params` hold a `postlex_map`; Miguel's do not.
//!
//! Tokens become words by ceplang_es.dll's own rules, in `es_t2w`.

use crate::carts::Node;
use crate::es_tables::{self as t, Rewrites, Rule};
use crate::lex::Token;
use crate::rules::Phone;
use crate::token::{Tok, Word};
use std::cmp::Ordering;
use std::path::Path;

/// ceplang_es.dll's `text_prepunctuation`, `text_postpunctuation` and
/// `text_whitespace`; `text_singlecharsymbols` is empty.
pub const PREPUNCT: &str = "\"'`({[]¡¿«";
pub const POSTPUNCT: &str = "\"'`.,:;!?()[]¡¿»«";
const WHITESPACE: &str = " \t\n\r\x0c\x0b\u{a0}";

/// Does the voice in `dir` use the Spanish front end? Its `settings.txt`
/// names the language module it was built against.
pub fn voice_is_spanish(dir: &Path) -> bool {
    std::fs::read(dir.join("settings.txt"))
        .map(|b| String::from_utf8_lossy(&b).contains("ceplang_es"))
        .unwrap_or(false)
}

// ------------------------------------------------------ flite lts_rewrites

/// swift.dll @0x6f90: equal, or `patt` names a set holding `thing`.
fn item_match(patt: &str, thing: &str, sets: &[(&str, &[&str])]) -> bool {
    if patt == thing {
        return true;
    }
    match sets.iter().find(|(n, _)| *n == patt) {
        Some((_, members)) => members.contains(&thing),
        None => false,
    }
}

/// swift.dll @0x7070. `*` is its own token and repeats the item after it, so
/// `C*` in a rule is a literal that never matches: the base pass's first six
/// rules are dead in the engine as well.
fn context_match(pat: &[&str], s: &[&str], sets: &[(&str, &[&str])]) -> bool {
    let Some(&p0) = pat.first() else { return true };
    let Some(&s0) = s.first() else { return false };
    if pat.len() > 1 && p0 == "*" {
        return context_match(&pat[2..], s, sets)
            || context_match(&pat[1..], s, sets)
            || (item_match(pat[1], s0, sets) && context_match(pat, &s[1..], sets));
    }
    item_match(p0, s0, sets) && context_match(&pat[1..], &s[1..], sets)
}

/// swift.dll @0x72d0 and @0x71f0. The matched letters are compared with
/// `cst_streq`, not `item_match`: only the contexts may name sets.
fn find_rule<'r>(lc: &[&str], rc: &[&str], r: &'r Rewrites) -> Option<&'r Rule> {
    r.rules.iter().find(|(rlc, ra, rrc, _)| {
        ra.len() <= rc.len()
            && ra.iter().zip(rc).all(|(a, c)| a == c)
            && context_match(rlc, lc, r.sets)
            && context_match(rrc, &rc[ra.len()..], r.sets)
    })
}

/// swift.dll's `lts_rewrites` @0x73b0. The tape's first item is left context
/// and its last is never rewritten; a position no rule matches ends the pass
/// and drops the rest of the word.
pub fn rewrite(tape: &[&str], r: &Rewrites) -> Vec<&'static str> {
    let mut out = Vec::new();
    let Some((&first, mut rc)) = tape.split_first() else { return out };
    let mut lc: Vec<&str> = vec![first];
    while rc.len() > 1 {
        let Some((_, ra, _, rb)) = find_rule(&lc, rc, r) else { break };
        for _ in 0..ra.len() {
            lc.insert(0, rc[0]);
            rc = &rc[1..];
        }
        out.extend_from_slice(rb);
    }
    out
}

/// ceplex_es.dll's letter to sound @0x1000: `downcase`, `base`, `syl`,
/// `stress`, `weakv`, `postlts`, each pass on the last one's output between
/// `#`s, and the `syl` pass's `-` handed on as a `.` syllable mark.
pub fn lts(word: &str) -> Vec<&'static str> {
    lts_passes(word).pop().unwrap_or_default()
}

/// Every pass's output, `downcase` first, for diagnosis. The last is `lts`.
pub fn lts_passes(word: &str) -> Vec<Vec<&'static str>> {
    let mut all = Vec::with_capacity(6);
    let letters: Vec<String> = word.chars().map(String::from).collect();
    let mut tape: Vec<&str> = Vec::with_capacity(letters.len() + 2);
    tape.push("#");
    tape.extend(letters.iter().map(String::as_str));
    tape.push("#");
    let mut cur = rewrite(&tape, &t::DOWNCASE);
    for r in [&t::BASE, &t::SYL, &t::STRESS, &t::WEAKV, &t::POSTLTS] {
        let mut tape: Vec<&str> = Vec::with_capacity(cur.len() + 2);
        tape.push("#");
        tape.extend_from_slice(&cur);
        tape.push("#");
        all.push(std::mem::replace(&mut cur, rewrite(&tape, r)));
    }
    all.push(cur.into_iter().map(|p| if p == "-" { "." } else { p }).collect());
    all
}

// --------------------------------------------------------------- lexicon

fn key_word(k: &str) -> &str {
    &k[1..]
}

fn key_pos(k: &str) -> u8 {
    k.as_bytes()[0]
}

/// swift.dll's `lex_lookup` over ceplex_es.dll's entries: the binary search
/// @0x6390 compares the word alone (`strcmp(a + 1, b + 1)`), and
/// `find_full_match` @0x5fc0 then takes an exact part-of-speech match, or
/// else the block's last `'0'` entry, or else its first. So `letter_a`
/// looked up with no part of speech finds `nletter_a`. Matching is
/// byte-exact: `México` is not `méxico`.
pub fn lookup(word: &str, pos: Option<&str>) -> Option<&'static [&'static str]> {
    let lx = &t::LEXICON;
    let want = pos.and_then(|p| p.bytes().next()).unwrap_or(b'0');
    let (mut start, mut end) = (0usize, lx.len());
    let mut hit = None;
    while start < end {
        let mid = (start + end) / 2;
        match key_word(lx[mid].0).cmp(word) {
            Ordering::Equal => {
                hit = Some(mid);
                break;
            }
            Ordering::Greater => end = mid,
            Ordering::Less => start = mid + 1,
        }
    }
    let i = hit?;
    let same = |j: usize| key_word(lx[j].0) == word;
    let mut best = None;
    let mut j = i as isize;
    while j >= 0 && same(j as usize) {
        let p = key_pos(lx[j as usize].0);
        if p == want {
            return Some(lx[j as usize].1);
        }
        if p == b'0' {
            best = Some(j as usize);
        }
        j -= 1;
    }
    let first = (j + 1) as usize;
    let mut best = best.unwrap_or(first);
    let mut k = first;
    while k < lx.len() && same(k) {
        let p = key_pos(lx[k].0);
        if p == b'0' {
            best = k;
        } else if p == want {
            return Some(lx[k].1);
        }
        k += 1;
    }
    Some(lx[best].1)
}

/// The phone items for a word, and whether the LTS made them.
pub fn pronounce(word: &str, pos: Option<&str>) -> (Vec<&'static str>, bool) {
    match lookup(word, pos) {
        Some(p) => (p.to_vec(), false),
        None => (lts(word), true),
    }
}

/// ceplex_es.dll's vowel test @0x1790: the first byte is in "aeiou". `xi`
/// and `xu` are vowels to the phoneset but not to this; `strchr` finds the
/// terminator, so an empty name passes.
fn es_vowel(p: &str) -> bool {
    p.bytes().next().map_or(true, |c| b"aeiou".contains(&c))
}

/// ceplex_es.dll's syllable boundary @0x1420, asked after each segment of a
/// lexicon entry: `syl` holds the current syllable's segments so far, `rest`
/// the items still to come. Maximal onset over `ONSET_BIGRAMS`; its trigram
/// list is empty.
fn syl_boundary(syl: &[&str], rest: &[&str]) -> bool {
    let Some(&first) = rest.first() else { return true };
    if first == "pau" {
        return true;
    }
    if !rest.iter().any(|p| es_vowel(p)) {
        return false;
    }
    if !syl.iter().any(|p| es_vowel(p)) {
        return false;
    }
    if es_vowel(first) {
        return true;
    }
    if rest.len() < 2 {
        return false;
    }
    if es_vowel(rest[1]) {
        return true;
    }
    if rest.len() >= 3 && es_vowel(rest[2]) {
        let bi = format!("{}{}", rest[0], rest[1]);
        return t::ONSET_BIGRAMS.contains(&bi.as_str());
    }
    false
}

/// swift.dll's `default_lexical_insertion` @0x14380 for one word. With any
/// `.` or `SB` among the items they alone close syllables; otherwise
/// `syl_boundary` does. A trailing digit becomes the syllable's stress unless
/// the phoneset knows the whole name, and the last one in a syllable wins.
pub fn insert_word(items: &[&str], word: &str) -> Vec<Phone> {
    let marks = items.iter().any(|x| *x == "." || *x == "SB");
    let mut segs: Vec<(String, usize)> = Vec::new();
    let mut stress: Vec<u8> = Vec::new();
    let mut open = false;
    for (k, it) in items.iter().enumerate() {
        if !open {
            stress.push(0);
            open = true;
        }
        let syl = stress.len() - 1;
        if marks && (*it == "." || *it == "SB") {
            open = false;
            continue;
        }
        let (name, digit) = match it.char_indices().last() {
            Some((i, c)) if c.is_ascii_digit() && !crate::phoneset::known(it) => (&it[..i], Some(c)),
            _ => (*it, None),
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
            if syl_boundary(&cur, &items[k + 1..]) {
                open = false;
            }
        }
    }
    let mut out = Vec::with_capacity(segs.len());
    for (i, (p, syl)) in segs.iter().enumerate() {
        let last = segs.get(i + 1).map_or(true, |(_, s)| s != syl);
        let vowelless = !segs.iter().any(|(q, s)| s == syl && crate::phoneset::is_vowel(q));
        let first = i == 0 || segs[i - 1].1 != *syl;
        let carries = crate::phoneset::is_vowel(p) || (vowelless && first);
        out.push(Phone {
            phone: p.clone(),
            stress: if carries { stress[*syl] } else { 0 },
            word: Some(word.to_string()),
            word_id: 0,
            syl_end: Some(last),
            dur: None,
            held: false,
        });
    }
    out
}

// ------------------------------------------------------- text processing

pub fn tokenize(text: &str) -> Vec<Tok> {
    crate::token::tokenize_split_with(text, &[], PREPUNCT, POSTPUNCT,
                                      &|c: char| WHITESPACE.contains(c)).0
}

/// swift.dll's `default_utt_break` @0x14ce0, which ceplang_es leaves in place
/// (it registers no break function of its own). Does the utterance end after
/// `toks[i]`? Its letter tests are `strchr` into ASCII sets, which find the
/// terminator, so an empty name counts as both cases.
pub fn utt_break(toks: &[Tok], i: usize) -> bool {
    let last = &toks[i];
    let Some(next) = toks.get(i + 1) else { return true };
    let ws = &next.ws;
    let upper = |c: Option<char>| c.map_or(true, |c| c.is_ascii_uppercase());
    let lower = |c: Option<char>| c.map_or(true, |c| c.is_ascii_lowercase());
    if ws.find('\n') != ws.rfind('\n') {
        return true;
    }
    if last.punc.contains([':', '?', '!']) {
        return true;
    }
    if !last.punc.contains('.') {
        return false;
    }
    if (ws.chars().count() > 1 || ws == "\n") && !lower(next.name.chars().next()) {
        return true;
    }
    upper(next.name.chars().next())
        && !upper(last.name.chars().next_back())
        && (last.name.chars().count() >= 4 || !upper(last.name.chars().next()))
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

fn cart(nodes: &[Node], feats: &[&str], get: &dyn Fn(&str) -> String) -> String {
    crate::token::cart_interpret(nodes, feats, get)
}

/// ceplang_es.dll's phrasing tree for one word: `true` is `BB`. `tok` is
/// `None` for a word whose token a later rule deleted ("us" before a dollar
/// amount): it stays in the Word relation with no token above it, and every
/// `R:Token` feature reads "0".
fn phrase_break(tok: Option<(bool, &str, &str)>, brk: bool, last: bool, final_word: bool) -> bool {
    let get = |f: &str| -> String {
        match (f, tok) {
            ("break", _) => if brk { "1" } else { "0" }.into(),
            ("n.name", _) => if final_word { "0" } else { "x" }.into(),
            (_, None) => "0".into(),
            ("R:Token.n.name", _) => if last { "0" } else { "x" }.into(),
            ("R:Token.parent.break", Some((b, _, _))) => if b { "1" } else { "0" }.into(),
            ("R:Token.parent.n.name", Some((_, next, _))) => next.into(),
            ("R:Token.parent.punc", Some((_, _, punc))) => punc.into(),
            _ => "0".into(),
        }
    };
    cart(&t::PHRASING_NODES, &t::PHRASING_FEATS, &get) == "BB"
}

/// What ceplang_es.dll does to a word's spelling on its way to the lexicon:
/// accents Spanish does not write are dropped, then ASCII and the Spanish
/// capitals are lowercased. `MÉXICO` is the `méxico` entry and `PINGÜINO` is
/// `pinguino`.
pub fn downcase(s: &str) -> String {
    crate::es_t2w::downcase(&crate::es_t2w::fold(s))
}

/// One utterance's tokens to words, with the phrase breaks marked.
pub fn utterance_words(toks: &[Tok]) -> Vec<Word> {
    let (flat, state) = crate::es_t2w::utterance(toks);
    // the tree reads the tokens as the rules left them, deleted ones unlinked
    let next_name = |i: usize| {
        (i + 1..state.len())
            .find(|&j| !state[j].deleted)
            .map_or_else(|| "0".to_string(), |j| state[j].name.clone())
    };
    let total = flat.len();
    let mut out = Vec::with_capacity(total);
    for (k, w) in flat.iter().enumerate() {
        let i = w.tok;
        let last = flat.get(k + 1).map_or(true, |x| x.tok != i);
        let next = next_name(i);
        let tok = (!state[i].orphaned).then(|| (toks[i].brk, next.as_str(), state[i].punc.as_str()));
        let brk = phrase_break(tok, w.brk, last, k + 1 == total);
        let punc = if last { state[i].punc.clone() } else { String::new() };
        out.push(Word { text: w.text.clone(), brk, punc, pre: String::new(), tok: i });
    }
    out
}

/// Text to the word and break stream, one hard break between utterances.
pub fn normalize(text: &str) -> Vec<Token> {
    let utts = utterances(tokenize(text));
    let n = utts.len();
    let mut out = Vec::new();
    for (u, toks) in utts.iter().enumerate() {
        let from = out.len();
        for w in utterance_words(toks) {
            out.push(Token::Word(w.text.clone()));
            if w.brk {
                out.push(Token::Break(false, w.punc.clone()));
            }
        }
        while out.len() > from && matches!(out.last(), Some(Token::Break(..))) {
            out.pop();
        }
        if u + 1 < n {
            out.push(Token::Break(true, String::new()));
        }
    }
    out
}

/// Text to the phone stream `speak::say_phones` takes: a pause opening each
/// utterance and closing each phrase, two at a sentence boundary. Also the
/// words the LTS spoke, and the words nothing could pronounce.
pub fn text_to_phones(text: &str) -> (Vec<Phone>, Vec<String>, Vec<String>) {
    let mut out = vec![Phone::pause()];
    let mut guessed = Vec::new();
    let mut missing = Vec::new();
    let mut word_id = 0u32;
    let mut fresh = true;
    let ends_in_pause = |o: &Vec<Phone>| o.last().is_some_and(|p| p.is_pause());
    for tk in normalize(text) {
        match tk {
            Token::Word(w) => {
                let (items, from_lts) = pronounce(&w, None);
                let p = insert_word(&items, &w);
                if p.is_empty() {
                    // still a word of the phrase: the one before is not its last
                    if let Some(q) = out.last_mut().filter(|q| !q.is_pause()) {
                        q.held = true;
                    }
                    missing.push(w);
                    continue;
                }
                if from_lts {
                    guessed.push(w.clone());
                }
                word_id += 1;
                out.extend(p.into_iter().map(|mut q| {
                    q.word_id = word_id;
                    q
                }));
                fresh = false;
            }
            Token::Break(hard, _) => {
                if !ends_in_pause(&out) {
                    out.push(Phone::pause());
                    if hard {
                        out.push(Phone::pause());
                        fresh = true;
                    }
                } else if hard && fresh {
                    out.push(Phone::pause());
                }
            }
            Token::Mark(_) => {}
        }
    }
    if !ends_in_pause(&out) {
        out.push(Phone::pause());
    }
    while !fresh
        && out.len() >= 2
        && out[out.len() - 1].is_pause()
        && out[out.len() - 2].is_pause()
    {
        out.pop();
    }
    (out, guessed, missing)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lts_str(w: &str) -> String {
        lts(w).join(" ")
    }

    #[test]
    fn dead_star_rules_stay_dead() {
        // `[ u C* V* ' ] i [ DNSR # ]` can never match, so "construir" takes the
        // live `[ u ] i [ DNSR # ] -> i1` that follows it
        assert!(lts("construir").contains(&"i1"));
    }

    #[test]
    fn lexicon_ignores_part_of_speech_without_one() {
        assert_eq!(lookup("letter_a", None), Some(&["a1"][..]));
        assert_eq!(lookup("%", None).map(|p| p.len()), Some(9));
        assert_eq!(lookup("nada", None), None);
    }

    #[test]
    fn lexicon_entries_syllabify_by_onset() {
        let p = insert_word(&lookup("cepstral", None).unwrap().to_vec(), "cepstral");
        let syl: Vec<String> = {
            let mut s = Vec::new();
            let mut cur = String::new();
            for q in &p {
                cur.push_str(&q.phone);
                if q.syl_end == Some(true) {
                    s.push(std::mem::take(&mut cur));
                } else {
                    cur.push(' ');
                }
            }
            s
        };
        // `st` is a licensed onset but the trigram list is empty, so the /s/
        // stays in the first syllable and `tr` opens the second
        assert_eq!(syl, ["k e p s", "t r a l"]);
        assert_eq!(lts_str("hola"), "o1 . l a");
    }
}
