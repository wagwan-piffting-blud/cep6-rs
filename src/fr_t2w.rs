//! libceplang_fr's `fr_tokentowords` (@0x107b00, which hands the token and
//! its name to `fr_tokentowords_one` @0x105e10), rule for rule in the
//! engine's own order. Addresses are Ghidra's (file vaddr + 0x100000).
//!
//! The wording is the library's, not conventional French: 71 is `soixante
//! onze`, 81 `quatre vingt et un`, 200 `deux cent`, two million `deux
//! million`, a minus sign `minus`, 5e `cinqième`, 1h30 `un heures trente`,
//! 14h05 `quatorze heures zéro cinq`, cents `_cents`. A number token followed
//! by a token starting with three digits yields no words at all: the last
//! group of `1 000 000` reads the whole number (`multinum`), and `2 1234`
//! loses its `2`.
//!
//! Text is carried one char per iso8859-15 byte (see `fr::to_bytes`); the
//! rules work on those bytes.

use crate::fr_t2w_tables as fsm;
use crate::rx;
use crate::token::{Tok, Word};

// fr_digits @0x20d480, fr_teens @0x20d4e0, fr_tens @0x20d540
const DIGITS: [&str; 10] = [
    "zéro", "un", "deux", "trois", "quatre", "cinq", "six", "sept", "huit", "neuf",
];
const TEENS: [&str; 10] = [
    "dix", "onze", "douze", "treize", "quatorze", "quinze", "seize", "dix-sept", "dix-huit",
    "dix-neuf",
];
// the first two slots are NULL and never read
const TENS: [&str; 10] = [
    "", "", "vingt", "trente", "quarante", "cinquante", "soixante", "septante", "huitante",
    "nonnante",
];

/// unit_abbrevs @0x20d2e0: abbreviation, singular, `aswd` (said as a word
/// when no number precedes), `apos` (said as a word before an apostrophe).
const UNITS: [(&str, &str, bool, bool); 16] = [
    ("g", "gramme", false, false),
    ("kg", "kilogramme", false, false),
    ("mg", "milligramme", false, false),
    ("km", "kilomètre", false, false),
    ("cm", "centimètre", false, false),
    ("l", "litre", false, true),
    ("L", "litre", false, true),
    ("ml", "millilitre", false, false),
    ("mL", "millilitre", false, false),
    ("kPa", "kilopascal", false, false),
    ("s", "seconde", false, true),
    ("min", "minute", true, false),
    ("po", "pouce", true, false),
    ("pi", "pied", true, false),
    ("lb", "livre", false, false),
    ("mi", "mille", true, false),
];

/// fr_confusable_singlechar's `confusables` @0x20ed20.
const CONFUSABLES: [&str; 4] = ["à", "y", "ô", "a"];

/// fr_extendedalphabet_char @0x105ab0: the set @0x109820. It has no `û`/`Û`.
const EXTENDED: &str = "abcdefghijklmnopqrstuvwxyz'~ABCDEFGHIJKLMNOPQRSTUVWXYZàáâãäåæçèéêëìíîïðñòóôõöøùúüýþÿ\
                        ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏÑÒÓÔÕÖØÙÚÜÝß";
/// fr_isalpha @0x105ae0: the set @0x109898.
const ALPHA: &str = "abcdefghijklmnopqrstuvwxyzàâçéèêëîïôùûABCDEFGHIJKLMNOPQRSTUVWXYZËÉÈÊÂÎÀÔÛÇÏÙÛ";
/// fr_exp_symbols @0x107b20: the letters said as `letter_x` (@0x109c40).
const SPELLED: &str = "abcdefghijklmnopqrstuvwxyzàâçéèêëîïôùû";
/// fr_aswd @0x1084b0: the bytes that are the machines' `V` (@0x109d41).
const ASWD_VOWELS: &str = "aàâäeéèêëiîïoôuûùüy";
/// The `strcspn` set @0x109b88: a name with none of these is spelled.
const VOWELS: &str = "aeiouyáàâéèêîïôùûy";

// @0x105e10's roman-numeral context lists (@0x10999b.., @0x109a52..,
// @0x109b9b..), in the order the code tests them
const FIRST_NAMES: [&str; 26] = [
    "louis", "henri", "charles", "georges", "édouard", "pie", "richard", "jean", "paul",
    "jean-paul", "pierre", "nicholas", "frederick", "alfonso", "ivan", "napoléon", "léo",
    "grégoire", "mohammed", "rama", "ptolémée", "catherine", "alexandria", "shah", "os",
    "elizabeth",
];
const TITLES: [&str; 11] = [
    "impérateur", "roi", "reine", "pape", "comte", "comtesse", "tsar", "tsarina", "shah", "césar",
    "impératrice",
];
const SECTIONS: [&str; 12] = [
    "section", "chapitre", "partie", "phrase", "verse", "scène", "acte", "livre", "volume",
    "apollo", "trek", "fortran",
];

/// Byte-chars to bytes.
fn bytes(s: &str) -> Vec<u8> {
    s.chars().map(|c| c as u32 as u8).collect()
}

/// Bytes to byte-chars.
fn chars(b: &[u8]) -> String {
    b.iter().map(|&c| char::from(c)).collect()
}

/// `cst_streq` of bytes and a constant.
fn eq(b: &[u8], s: &str) -> bool {
    b.len() == s.chars().count() && b.iter().zip(s.chars()).all(|(&x, c)| x as u32 == c as u32)
}

/// `strchr(set, c) != NULL`, for a byte that is not the terminator.
fn in_set(set: &str, c: u8) -> bool {
    set.chars().any(|x| x as u32 == c as u32)
}

fn is_match(r: &rx::Rx, b: &[u8]) -> bool {
    r.is_match(&chars(b))
}

fn w(s: &str) -> Word {
    Word::new(s)
}

fn wb(b: &[u8]) -> Word {
    Word::new(&chars(b))
}

fn ws(list: &[&str]) -> Vec<Word> {
    list.iter().map(|s| w(s)).collect()
}

fn cat(mut a: Vec<Word>, b: Vec<Word>) -> Vec<Word> {
    a.extend(b);
    a
}

/// fr_add_break @0x105d40: feature "break" "1" on the last word.
fn add_break(mut l: Vec<Word>) -> Vec<Word> {
    if let Some(x) = l.last_mut() {
        x.brk = true;
    }
    l
}

/// libswift's `cst_rx_int`.
fn int(b: &[u8]) -> bool {
    is_match(rx!("^-?[0-9]+$"), b)
}

/// libswift's `cst_rx_digits`.
fn digits(b: &[u8]) -> bool {
    is_match(rx!("^[0-9][0-9]*$"), b)
}

fn decimal(b: &[u8]) -> bool {
    is_match(rx!("^-?([0-9]+)?,[0-9]+$"), b)
}

fn three(b: &[u8]) -> bool {
    is_match(rx!("^[0-9][0-9][0-9]$"), b)
}

/// fr_three_any_rx: its optional non-digit lets `.*` take anything, so this
/// is any name that starts with three digits.
fn three_any(b: &[u8]) -> bool {
    is_match(rx!("^[0-9][0-9][0-9]([^0-9])?.*$"), b)
}

fn sevenphone(b: &[u8]) -> bool {
    is_match(rx!("^[0-9][0-9][0-9]-[0-9][0-9][0-9][0-9]$"), b)
}

fn upcase(b: &[u8]) -> bool {
    is_match(rx!("^[A-ZÀÂÇ-ËÎÏÔÙÛ]+$"), b)
}

/// glibc `strtol` base 10 on a `cst_rx_int` string, saturating, then
/// narrowed to the `int` the code stores it in.
fn strtol(b: &[u8]) -> i32 {
    let (neg, d) = match b.first() {
        Some(b'-') => (true, &b[1..]),
        Some(b'+') => (false, &b[1..]),
        _ => (false, b),
    };
    let mut n: i128 = 0;
    for &c in d.iter().take_while(|c| c.is_ascii_digit()) {
        n = (n * 10 + (c - b'0') as i128).min(i64::MAX as i128 + 1);
    }
    let v = if neg { (-n).max(i64::MIN as i128) } else { n.min(i64::MAX as i128) };
    v as i64 as i32
}

/// fr_map_accents @0x105830: the accents French does not write lose them
/// (`ñ` is `gn`, `ö` is `oe`, `ß` is `SS`); À Â È-Ë Î Ï Ô Ù Û Ç stay.
fn map_accents(name: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(name.len() * 2);
    for &c in name {
        match c {
            0xc1 | 0xc3 | 0xc4 | 0xc5 | 0xc6 => out.push(b'A'),
            0xcc | 0xcd | 0xdd => out.push(b'I'),
            0xd1 => out.extend(b"GN"),
            0xd2 | 0xd3 | 0xd5 => out.push(b'O'),
            0xd6 | 0xd8 => out.extend(b"OE"),
            0xda | 0xdc => out.push(b'U'),
            0xdf => out.extend(b"SS"),
            0xe1 | 0xe3 | 0xe4 | 0xe5 | 0xe6 => out.push(b'a'),
            0xec | 0xed | 0xfd => out.push(b'i'),
            0xf0 | 0xfe => out.push(b't'),
            0xf1 => out.extend(b"gn"),
            0xf2 | 0xf3 | 0xf5 => out.push(b'o'),
            0xf6 | 0xf8 => out.extend(b"oe"),
            0xfa | 0xfc => out.push(b'u'),
            0xff => out.push(b'y'),
            _ => out.push(c),
        }
    }
    out
}

fn downcase_b(b: &[u8]) -> Vec<u8> {
    b.iter().map(|&c| c | 0x20).collect()
}

/// `fr_downcase` @0x105b00: every byte OR 0x20, on byte-chars.
#[allow(dead_code)]
pub fn downcase(s: &str) -> String {
    chars(&downcase_b(&bytes(s)))
}

/// libswift's `cst_downcase`: ASCII capitals only.
fn ascii_downcase(b: &[u8]) -> Vec<u8> {
    b.to_ascii_lowercase()
}

/// fsm_transition @0x108450.
fn transition(table: &[u32], state: usize, symbol: u8) -> Option<usize> {
    let mut k = state;
    while k < table.len() && table[k] != 0 {
        if table[k] % fsm::VOCAB == symbol as u32 {
            return Some((table[k] / fsm::VOCAB) as usize);
        }
        k += 1;
    }
    None
}

/// fr_aswd @0x1084b0: an onset up to the first vowel the onset machine
/// takes, and a coda back to the last one the coda machine takes.
fn aswd(word: &[u8]) -> bool {
    let dc = downcase_b(word);
    let sym = |c: u8| if in_set(ASWD_VOWELS, c) { b'V' } else { c };
    let Some(mut state) = transition(&fsm::ONSET, 0, b'#') else { return false };
    for &c in &dc {
        let s = sym(c);
        match transition(&fsm::ONSET, state, s) {
            Some(n) => state = n,
            None => return false,
        }
        if s == b'V' {
            let Some(mut state) = transition(&fsm::CODA, 0, b'#') else { return false };
            for &c in dc.iter().rev() {
                let s = sym(c);
                match transition(&fsm::CODA, state, s) {
                    Some(n) => state = n,
                    None => return false,
                }
                if s == b'V' {
                    return true;
                }
            }
            return false;
        }
    }
    false
}

/// fr_exp_roman @0x1057c0: I before V or X subtracts; any other byte is
/// skipped.
fn roman(b: &[u8]) -> i32 {
    let mut v = 0;
    let mut k = 0;
    while k < b.len() {
        match b[k] {
            b'X' => v += 10,
            b'V' => v += 5,
            b'I' => match b.get(k + 1) {
                Some(b'V') => {
                    v += 4;
                    k += 1;
                }
                Some(b'X') => {
                    v += 9;
                    k += 1;
                }
                _ => v += 1,
            },
            _ => {}
        }
        k += 1;
    }
    v
}

/// fr_exp_symbols @0x107b20: digits by name, French letters as `letter_x`,
/// anything else as itself.
fn exp_symbols(name: &[u8]) -> Vec<Word> {
    name.iter()
        .map(|&c| {
            if c.is_ascii_digit() {
                w(DIGITS[(c - b'0') as usize])
            } else if in_set(SPELLED, c) {
                w(&format!("letter_{}", char::from(c)))
            } else {
                wb(&[c])
            }
        })
        .collect()
}

/// fr_exp_number_one @0x107d00. Nothing from a billion up.
fn exp_number_one(n: i32) -> Vec<Word> {
    if n < 0 {
        // only i32::MIN gets here, which the engine indexes out of fr_digits
        return Vec::new();
    }
    if n == 1 {
        return ws(&["un"]);
    }
    if n < 10 {
        return ws(&[DIGITS[n as usize]]);
    }
    if n < 20 {
        return ws(&[TEENS[n as usize - 10]]);
    }
    if n < 60 {
        let (q, r) = ((n / 10) as usize, (n % 10) as usize);
        return match r {
            0 => ws(&[TENS[q]]),
            1 => ws(&[TENS[q], "et", "un"]),
            _ => ws(&[TENS[q], DIGITS[r]]),
        };
    }
    if n < 80 {
        return match n - 60 {
            0 => ws(&["soixante"]),
            1 => ws(&["soixante", "et", "un"]),
            d => cat(ws(&["soixante"]), exp_number_one(d)),
        };
    }
    if n < 100 {
        return match n - 80 {
            0 => ws(&["quatre", "vingt"]),
            1 => ws(&["quatre", "vingt", "et", "un"]),
            d => cat(ws(&["quatre", "vingt"]), exp_number_one(d)),
        };
    }
    let (out, r) = if n < 1000 {
        let q = (n / 100) as usize;
        (if q == 1 { ws(&["cent"]) } else { ws(&[DIGITS[q], "cent"]) }, n % 100)
    } else if n < 1_000_000 {
        let q = n / 1000;
        (if q == 1 { ws(&["mille"]) } else { cat(exp_number_one(q), ws(&["mille"])) }, n % 1000)
    } else if n < 1_000_000_000 {
        (cat(exp_number_one(n / 1_000_000), ws(&["million"])), n % 1_000_000)
    } else {
        return Vec::new();
    };
    if r == 0 { out } else { cat(out, exp_number_one(r)) }
}

/// fr_exp_number @0x108160. A leading zero, or a value the reader has no
/// words for, is said digit by digit.
fn exp_number(name: &[u8]) -> Vec<Word> {
    if !int(name) {
        return Vec::new();
    }
    if name[0] != b'0' {
        let mut n = strtol(name);
        let mut sign = Vec::new();
        if n < 0 {
            n = n.wrapping_neg();
            sign = ws(&["minus"]);
        }
        let r = exp_number_one(n);
        if !r.is_empty() {
            return cat(sign, r);
        }
    }
    exp_symbols(name)
}

/// fr_exp_ordinal @0x108250: the number without its final `e`, its last
/// word losing a final `e` and taking `ième`.
fn exp_ordinal(name: &[u8]) -> Vec<Word> {
    let mut r = exp_number(&name[..name.len() - 1]);
    if let Some(last) = r.last_mut() {
        let mut t = bytes(&last.text);
        if t.last() == Some(&b'e') {
            t.pop();
        }
        last.text = format!("{}ième", chars(&t));
    }
    r
}

/// One token's features as the rules see and change them.
#[derive(Clone)]
pub(crate) struct TokState {
    pub name: String,
    pub punc: String,
    /// The token's own `pos` feature, which `fr_pos_tagger` copies to its
    /// words in place of a guess. No rule of this library sets one.
    pub pos: Option<String>,
    /// Unlinked from the Token relation by a rule on its neighbour.
    pub deleted: bool,
    /// Deleted after its words were made: they stay in the Word relation but
    /// no longer have a token above them.
    pub orphaned: bool,
    pre: String,
    ws: String,
    nsw: Option<String>,
    /// `multinum` "not": the token read its own number.
    multinum: bool,
    done: bool,
}

struct Utt {
    t: Vec<TokState>,
}

/// The words for one utterance's tokens, each with its token's index, and the
/// tokens as the rules left them.
pub(crate) fn utterance(toks: &[Tok]) -> (Vec<Word>, Vec<TokState>) {
    let mut u = Utt {
        t: toks
            .iter()
            .map(|t| TokState {
                name: t.name.clone(),
                punc: t.punc.clone(),
                pos: None,
                deleted: false,
                orphaned: false,
                pre: t.pre.clone(),
                ws: t.ws.clone(),
                nsw: t.nsw.clone(),
                multinum: false,
                done: false,
            })
            .collect(),
    };
    let mut out = Vec::new();
    for i in 0..toks.len() {
        if u.t[i].deleted {
            continue;
        }
        let name = bytes(&u.t[i].name);
        for mut x in u.t2w(i, &name) {
            x.tok = i;
            out.push(x);
        }
        u.t[i].done = true;
    }
    (out, u.t)
}

impl Utt {
    fn next(&self, i: usize) -> Option<usize> {
        (i + 1..self.t.len()).find(|&j| !self.t[j].deleted)
    }

    fn prev(&self, i: usize) -> Option<usize> {
        (0..i).rev().find(|&j| !self.t[j].deleted)
    }

    fn name(&self, j: usize) -> Vec<u8> {
        bytes(&self.t[j].name)
    }

    /// `ffeature_string(t, "p.name")` and the like: "0" past either end.
    fn name_at(&self, i: usize, steps: i32) -> Vec<u8> {
        let mut j = Some(i);
        for _ in 0..steps.abs() {
            j = j.and_then(|k| if steps > 0 { self.next(k) } else { self.prev(k) });
        }
        j.map_or_else(|| b"0".to_vec(), |k| self.name(k))
    }

    fn punc(&self, i: usize) -> Vec<u8> {
        bytes(&self.t[i].punc)
    }

    fn delete(&mut self, j: usize) {
        self.t[j].deleted = true;
        self.t[j].orphaned = self.t[j].done;
    }

    /// The token's name has an apostrophe right after the first `k` bytes:
    /// `strchr(tname, '\'') == tname + k`.
    fn apostrophe_at(&self, i: usize, k: usize) -> bool {
        self.name(i).iter().position(|&c| c == b'\'') == Some(k)
    }

    /// fr_left_numeric @0x105bb0: the number before a unit, written onto the
    /// token's name (`5km`) or as the token before (`5 km`, with nothing
    /// between them). A decimal counts as 42.
    fn left_numeric(&self, i: usize, abbrev: &[u8]) -> Option<i32> {
        let tname = self.name(i);
        let num = if abbrev.len() < tname.len() && tname.ends_with(abbrev) {
            tname[..tname.len() - abbrev.len()].to_vec()
        } else {
            let p = self.prev(i);
            let ppunc = p.map_or_else(|| b"0".to_vec(), |j| self.punc(j));
            if abbrev != tname.as_slice() || !ppunc.is_empty() || !self.t[i].pre.is_empty() {
                return None;
            }
            self.name_at(i, -1)
        };
        if int(&num) {
            Some(strtol(&num))
        } else if decimal(&num) {
            Some(42)
        } else {
            None
        }
    }

    /// fr_confusable_singlechar @0x105b30. Its test of the token's place and
    /// prepunctuation is made and thrown away: membership decides.
    fn confusable(abbrev: &[u8]) -> bool {
        CONFUSABLES.iter().any(|c| eq(abbrev, c))
    }

    /// libswift's `in_lexicons(utt lexicon, abbrev, "0")`: in the addenda or
    /// the compiled entries, whatever the part of speech.
    fn in_lexicon(abbrev: &[u8]) -> bool {
        crate::fr::in_lexicon(&chars(abbrev))
    }

    /// fr_exp_nsw @0x107bd0. Nothing for any other `nsw` ("nide" included),
    /// and the token then goes through the rules after all.
    fn exp_nsw(&self, i: usize, name: &[u8], nsw: &str) -> Vec<Word> {
        match nsw {
            "phones" => vec![wb(name)],
            "letters" => exp_symbols(name),
            "literal" => {
                let t = &self.t[i];
                let all = [bytes(&t.ws), bytes(&t.pre), name.to_vec(), bytes(&t.punc)].concat();
                exp_symbols(&all)
            }
            _ => Vec::new(),
        }
    }

    /// fr_exp_multinum @0x108380: the number with the digit groups of the
    /// tokens before it, as long as nothing separates them.
    fn exp_multinum(&self, i: usize, name: &[u8]) -> Vec<Word> {
        let mut all = name.to_vec();
        let mut j = self.prev(i);
        while let Some(k) = j {
            let n = self.name(k);
            if !self.t[k].punc.is_empty() || !int(&n) {
                break;
            }
            all = [n, all].concat();
            j = self.prev(k);
        }
        exp_number(&all)
    }

    /// fr_tokentowords_one @0x105e10 on token `i`, for `name` (the token's
    /// name, or a piece of it on a recursive call).
    fn t2w(&mut self, i: usize, name: &[u8]) -> Vec<Word> {
        let abbrev = downcase_b(&map_accents(name));
        let tname = self.name(i);
        let nsw = self.t[i].nsw.clone();
        if let Some(n) = &nsw {
            let r = self.exp_nsw(i, name, n);
            if !r.is_empty() {
                return r;
            }
        }
        // a `wrule_val` feature would be read here; nothing sets one on text
        if name.is_empty() {
            return Vec::new();
        }
        let punc = self.punc(i);
        if eq(&abbrev, "est") {
            // @0x105f22
            return ws(&["est"]);
        }
        if eq(&abbrev, "m") {
            // @0x106043
            if let Some(m) = self.left_numeric(i, &abbrev) {
                return ws(&[if m == 1 { "mètre" } else { "mètres" }]);
            }
            if eq(&tname, "M") && eq(&punc, ".") && self.next_ws_space(i) {
                return ws(&["monsieur"]);
            }
            return ws(&[if self.apostrophe_at(i, 1) { "m" } else { "letter_m" }]);
        }
        if eq(&abbrev, "mm") {
            // @0x10614e
            if eq(name, "mm") {
                if let Some(m) = self.left_numeric(i, name) {
                    return ws(&[if m == 1 { "millimètre" } else { "millimètres" }]);
                }
            }
            if eq(&tname, "MM") && eq(&punc, ".") && self.next_ws_space(i) {
                return ws(&["messieurs"]);
            }
            return ws(&["letter_m", "letter_m"]);
        }
        if let Some(&(_, singular, as_word, apos)) = UNITS.iter().find(|u| eq(name, u.0)) {
            // @0x105fbd
            let r = match self.left_numeric(i, name) {
                Some(1) => ws(&[singular]),
                Some(_) => vec![w(&format!("{singular}s"))],
                None => {
                    if as_word || (apos && self.apostrophe_at(i, name.len())) {
                        vec![wb(&abbrev)]
                    } else {
                        exp_symbols(&abbrev)
                    }
                }
            };
            if !r.is_empty() {
                return r;
            }
        }
        if eq(name, "km/h") {
            // @0x1060fd
            let km = if self.left_numeric(i, &bytes("km/h")) == Some(1) {
                "kilomètre"
            } else {
                "kilomètres"
            };
            return ws(&[km, "à", "l", "heure"]);
        }
        if eq(&abbrev, "p") {
            // @0x1060a7
            let page = eq(&tname, "p")
                && eq(&punc, ".")
                && self.next(i).is_some_and(|j| digits(&self.name(j)));
            return ws(&[if page { "page" } else { "letter_p" }]);
        }
        if eq(&abbrev, "h") {
            // @0x10631b
            if eq(&tname, "h") {
                if let Some(j) = self.prev(i) {
                    let p = self.name(j);
                    if digits(&p) {
                        return ws(&[if strtol(&p) == 1 { "heure" } else { "heures" }]);
                    }
                }
            }
            return ws(&["letter_h"]);
        }
        if is_match(rx!("^(I{1,3}|IV|VI{0,3}|IX|X[IVX]*)e?$"), name) && !Self::same_run(name) {
            return self.roman_rule(i, name, &tname, &abbrev);
        }
        if eq(name, "OS") && (eq(&self.name_at(i, -1), "Mac") || eq(&self.name_at(i, 1), "X")) {
            // @0x106444
            return ws(&["letter_o", "letter_s"]);
        }
        if name.len() == 1 && in_set(EXTENDED, name[0]) {
            // @0x1067dc
            if self.apostrophe_at(i, 1) || Self::confusable(&abbrev) {
                return vec![wb(&abbrev)];
            }
            return exp_symbols(&abbrev);
        }
        if Self::in_lexicon(&abbrev) {
            return vec![wb(&abbrev)];
        }
        if is_match(rx!(r"^[A-Za-z](\.[A-Za-z])+\.?$"), name) {
            // @0x1066e2
            let letters: Vec<u8> = abbrev.iter().copied().filter(|&c| c != b'.').collect();
            return exp_symbols(&letters);
        }
        if sevenphone(name) {
            // @0x106bbb
            let dash = name.iter().position(|&c| c == b'-').unwrap();
            let after = exp_symbols(&name[dash + 1..]);
            return cat(add_break(exp_symbols(&name[..dash])), after);
        }
        if three(name) && !self.prev(i).is_some_and(|j| self.t[j].multinum) {
            return self.three_rule(i, name, &tname, &punc);
        }
        if int(name) {
            // @0x106c89
            if self.next(i).is_some() && punc.is_empty() {
                let prev_int = self.prev(i).is_some_and(|j| int(&self.name(j)));
                if !prev_int && three_any(&self.name_at(i, 1)) {
                    return Vec::new();
                }
            }
            self.t[i].multinum = true;
            return exp_number(name);
        }
        if decimal(name) {
            return self.decimal_rule(i, name);
        }
        if is_match(rx!("^[0-2]?[0-9][Hh]([0-5][0-9])?$"), name) {
            // @0x106dca
            let at = if in_set("hH", name[1]) { 1 } else { 2 };
            let hours = cat(exp_number(&name[..at]), ws(&["heures"]));
            if at + 1 < name.len() {
                return cat(hours, exp_number(&name[at + 1..]));
            }
            return hours;
        }
        if is_match(rx!("^[1-9][0-9]*[Ee]$"), name) {
            return exp_ordinal(name);
        }
        if upcase(name)
            && !Self::in_lexicon(&abbrev)
            && !upcase(&self.name_at(i, -1))
            && !upcase(&self.name_at(i, 1))
            && !Self::confusable(&abbrev)
        {
            // @0x1070a6
            return exp_symbols(&abbrev);
        }
        if is_match(rx!(r"^\*+(1/2)?$"), name) {
            // @0x107001
            let one = abbrev.iter().position(|&c| c == b'1');
            let n = one.unwrap_or(name.len());
            let mut r = if n == 1 {
                ws(&["une", "étoile"])
            } else {
                cat(exp_number(n.to_string().as_bytes()), ws(&["étoiles"]))
            };
            if one.is_some() {
                r.extend(ws(&["et", "demi"]));
            }
            return r;
        }
        if let Some(k) = name.iter().position(|&c| c == b'\'') {
            return self.split(i, name, k);
        }
        if let Some(k) = name.iter().position(|&c| c == b'-') {
            return self.hyphen(i, name, k);
        }
        if let Some(k) = name.iter().position(|&c| c == b'_') {
            return self.split(i, name, k);
        }
        if let Some(k) = name.iter().position(|&c| c == b'/') {
            return self.slash(i, name, k);
        }
        if eq(name, ".") {
            // @0x107652
            if eq(&punc, "..") {
                return add_break(ws(&[""]));
            }
            return if nsw.as_deref() == Some("nide") { ws(&["point"]) } else { Vec::new() };
        }
        if name.len() <= 1 {
            return vec![wb(&abbrev)];
        }
        if !is_match(rx!("^[A-Za-zÀÂÇ-ËÎÏÔÙÛàâç-ëîïôùû]+$"), name)
            && !name.iter().all(|&c| in_set(EXTENDED, c))
        {
            return self.split_classes(i, name, &abbrev);
        }
        if !is_match(rx!("^[A-ZÀÂÇ-ËÎÏÔÙÛ][a-zàâç-ëîïôùû]+$"), name) && !aswd(&abbrev) {
            return exp_symbols(&abbrev);
        }
        if !abbrev.iter().any(|&c| in_set(VOWELS, c)) {
            return exp_symbols(&abbrev);
        }
        vec![wb(&abbrev)]
    }

    /// `*ffeature_string(t, "n.whitespace") == ' '`.
    fn next_ws_space(&self, i: usize) -> bool {
        self.next(i).is_some_and(|j| self.t[j].ws.starts_with(' '))
    }

    /// @0x1063f1: a name that is one letter four or more times over (XXXX)
    /// is not a numeral.
    fn same_run(name: &[u8]) -> bool {
        name.len() > 3 && name.iter().all(|&c| c == name[0])
    }

    /// @0x106506: a roman numeral is an ordinal with `e`, a number after a
    /// name or title or section word, and spelled otherwise.
    fn roman_rule(&self, i: usize, name: &[u8], tname: &[u8], abbrev: &[u8]) -> Vec<Word> {
        if name.last() == Some(&b'e') {
            return exp_ordinal(format!("{}e", roman(name)).as_bytes());
        }
        let n = roman(name).to_string();
        let (first, title) = match tname.iter().rposition(|&c| c == b'-') {
            Some(d) => (downcase_b(&tname[..d]), downcase_b(&self.name_at(i, -1))),
            None => (downcase_b(&self.name_at(i, -1)), downcase_b(&self.name_at(i, -2))),
        };
        if FIRST_NAMES.iter().any(|x| eq(&first, x)) || TITLES.iter().any(|x| eq(&title, x)) {
            return exp_number(n.as_bytes());
        }
        let pn = ascii_downcase(&self.name_at(i, -1));
        if SECTIONS.iter().any(|x| eq(&pn, x)) || eq(&pn, "secondaire") || eq(&pn, "primaire") {
            return exp_number(n.as_bytes());
        }
        exp_symbols(abbrev)
    }

    /// @0x106c4c: three digits whose token before has not read its own
    /// number: a phone number's area code, or a digit group of a larger
    /// number.
    fn three_rule(&mut self, i: usize, name: &[u8], tname: &[u8], punc: &[u8]) -> Vec<Word> {
        if sevenphone(&self.name_at(i, 1)) {
            // @0x1073d9: the token before is read again here
            let mut r = Vec::new();
            if let Some(j) = self.prev(i) {
                let p = self.name(j);
                if int(&p) {
                    r = if three(&p) { self.exp_multinum(j, &p) } else { exp_number(&p) };
                }
            }
            return cat(r, add_break(exp_symbols(name)));
        }
        if let Some(d) = tname.iter().position(|&c| c == b'-') {
            if sevenphone(&tname[d + 1..]) {
                return add_break(exp_symbols(name));
            }
        }
        if self.next(i).is_some() && punc.is_empty() && three_any(&self.name_at(i, 1)) {
            return Vec::new();
        }
        self.t[i].multinum = true;
        self.exp_multinum(i, name)
    }

    /// @0x106cf1: `entier,fraction`, or dollars and cents before a `$`.
    fn decimal_rule(&mut self, i: usize, name: &[u8]) -> Vec<Word> {
        let comma = name.iter().position(|&c| c == b',').unwrap();
        let (whole, frac) = (&name[..comma], &name[comma + 1..]);
        let grouped = self.prev(i).is_some_and(|j| three(whole) && int(&self.name(j)));
        let r = if grouped { self.exp_multinum(i, whole) } else { exp_number(whole) };
        if frac.len() == 2 {
            if let Some(j) = self.next(i).filter(|&j| eq(&self.name(j), "$")) {
                self.delete(j);
                let mut r = cat(r, ws(&[if eq(whole, "1") { "dollar" } else { "dollars" }]));
                if !eq(frac, "00") {
                    let c = if frac[0] == b'0' { &frac[1..] } else { frac };
                    r = cat(r, cat(exp_number(c), ws(&[if eq(c, "1") { "_cent" } else { "_cents" }])));
                }
                return r;
            }
        }
        cat(r, cat(ws(&["virgule"]), exp_number(frac)))
    }

    /// @0x10714b: around the first `'` (or `_`), the second half first.
    fn split(&mut self, i: usize, name: &[u8], k: usize) -> Vec<Word> {
        let after = self.t2w(i, &name[k + 1..]);
        let before = self.t2w(i, &name[..k]);
        cat(before, after)
    }

    /// @0x1074db: `a-b`; between two digit strings it is a range, `à`, and
    /// `2005-06` is read as 2005 to 2006.
    fn hyphen(&mut self, i: usize, name: &[u8], k: usize) -> Vec<Word> {
        let (a, b) = (&name[..k], &name[k + 1..]);
        if digits(a) && digits(b) {
            let n = strtol(a);
            let b = if (2000..=2009).contains(&n) && b.len() == 2 && b[0] == b'0' {
                [b"20".as_slice(), b].concat()
            } else {
                b.to_vec()
            };
            let after = cat(ws(&["à"]), self.t2w(i, &b));
            let before = self.t2w(i, a);
            return cat(before, after);
        }
        let after = self.t2w(i, b);
        let before = self.t2w(i, a);
        cat(before, after)
    }

    /// @0x10758f: `a/b`, `sur` between numbers, `OS/x`, else `slash`.
    fn slash(&mut self, i: usize, name: &[u8], k: usize) -> Vec<Word> {
        let (a, b) = (&name[..k], &name[k + 1..]);
        if (digits(a) || decimal(a)) && digits(b) {
            let after = cat(ws(&["sur"]), self.t2w(i, b));
            let before = self.t2w(i, a);
            return cat(before, after);
        }
        if eq(a, "OS") {
            let after = self.t2w(i, b);
            return cat(ws(&["letter_o", "letter_s"]), after);
        }
        let after = cat(ws(&["slash"]), self.t2w(i, b));
        let before = self.t2w(i, a);
        cat(before, after)
    }

    /// @0x107803: split after the first byte where letters stop meeting
    /// letters and digits digits (`fr_isalpha` also takes the terminator),
    /// and mark the token `nsw` "nide".
    fn split_classes(&mut self, i: usize, name: &[u8], abbrev: &[u8]) -> Vec<Word> {
        let alpha = |c: Option<&u8>| c.is_none_or(|&c| in_set(ALPHA, c));
        let digit = |c: Option<&u8>| c.is_some_and(|c| c.is_ascii_digit());
        let Some(k) = (0..name.len()).find(|&k| {
            let (c, n) = (name.get(k), name.get(k + 1));
            !(alpha(c) && alpha(n)) && !(digit(c) && digit(n))
        }) else {
            // a name of letters alone matched fr_alpha_rx, and digits alone
            // cst_rx_int, so the engine never runs off the end here
            return vec![wb(abbrev)];
        };
        self.t[i].nsw = Some("nide".into());
        let after = self.t2w(i, &name[k + 1..]);
        let before = self.t2w(i, &name[..=k]);
        cat(before, after)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn say(n: i32) -> String {
        exp_number_one(n).iter().map(|x| x.text.as_str()).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn cardinals_are_the_librarys() {
        assert_eq!(say(21), "vingt et un");
        assert_eq!(say(71), "soixante onze");
        assert_eq!(say(81), "quatre vingt et un");
        assert_eq!(say(99), "quatre vingt dix-neuf");
        assert_eq!(say(200), "deux cent");
        assert_eq!(say(2_000_000), "deux million");
        assert_eq!(say(1_000_000_000), "");
    }

    #[test]
    fn strtol_narrows_to_int() {
        assert_eq!(strtol(b"4294967297"), 1);
        assert_eq!(strtol(b"-12"), -12);
        assert_eq!(strtol(b"99999999999999999999"), -1);
    }

    fn toks(text: &str) -> Vec<Tok> {
        crate::fr::tokenize(&crate::fr::to_bytes(text))
    }

    fn texts(words: &[Word]) -> Vec<String> {
        words.iter().map(|x| crate::fr::from_bytes(&x.text)).collect()
    }

    #[test]
    fn say_as_letters_and_literal() {
        // the engine on <say-as interpret-as="letters">ABC</say-as> and on
        // interpret-as="literal" around Hé!
        let mut t = toks("Le code ABC fin.");
        t[2].nsw = Some("letters".into());
        assert_eq!(texts(&utterance(&t).0), ["le", "code", "A", "B", "C", "fin"]);
        let mut t = toks("Hé!");
        t[0].nsw = Some("literal".into());
        assert_eq!(texts(&utterance(&t).0), ["H", "letter_é", "!"]);
    }

    #[test]
    fn breaks_and_deletions() {
        let (w, _) = utterance(&toks("555-1234"));
        let brk: Vec<bool> = w.iter().map(|x| x.brk).collect();
        assert_eq!(brk, [false, false, true, false, false, false, false]);
        let (w, _) = utterance(&toks("..."));
        assert!(w.len() == 1 && w[0].text.is_empty() && w[0].brk);
        let (w, s) = utterance(&toks("12,50 $"));
        assert_eq!(texts(&w), ["douze", "dollars", "cinquante", "_cents"]);
        assert!(s[1].deleted && !s[1].orphaned);
        let (_, s) = utterance(&toks("2 1234"));
        assert!(!s[0].multinum && s[1].multinum);
    }

    #[test]
    fn roman_values() {
        assert_eq!(roman(b"XIV"), 14);
        assert_eq!(roman(b"XIX"), 19);
        assert_eq!(roman(b"VIII"), 8);
        assert_eq!(roman(b"XIVe"), 14);
    }
}
