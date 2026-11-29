//! ceplang_es.dll's `tokentowords` (@0x5580, which hands the token and its
//! name to @0x33e0), rule for rule in the engine's own order.
//!
//! The wording is the DLL's, not conventional Spanish: 25 is `venti cinco`,
//! 200 is `dos cientos`, every million is `millon`, a thousand million is
//! `uno billónes`, `$2.5` is just `pesos`, and the ordinal tables keep their
//! typos (`decimocuaro`, `cuadringéntesimo`). The DLL works on Latin-1 bytes;
//! here each char stands for one byte.

use crate::rx;
use crate::token::{Tok, Word};

// @0xf750, @0xf880, @0xf7f8, @0xf830
const ONES: [&str; 10] = [
    "cero", "uno", "dos", "tres", "cuatro", "cinco", "seis", "siete", "ocho", "nueve",
];
const TENS: [&str; 10] = [
    "cero", "diez", "veinte", "treinta", "cuarenta", "cincuenta", "sesenta", "setenta",
    "ochenta", "noventa",
];
const TEENS: [&str; 6] = ["diez", "once", "doce", "trece", "catorce", "quince"];
const TENS_AND: [&str; 10] = [
    "cero", "dieci", "venti", "trentai", "cuarentai", "cincuentai", "sesentai", "setentai",
    "ochentai", "noventai",
];
// @0xf7a0
const FRACTIONS: [&str; 11] = [
    "cero", "uno", "medio", "tercio", "cuarto", "qinto", "sexto", "septeno", "octavo", "noveno",
    "decimo",
];
// @0x13960, @0x139b0, @0x13a00, @0x13a50: the last letter becomes the gender's
const ORD_ONES: [&str; 10] = [
    "ceroo", "primero", "segundo", "tercero", "cuarto", "quinto", "sexto", "séptimo", "octavo",
    "noveno",
];
const ORD_TEENS: [&str; 10] = [
    "décimo", "undécimo", "duodécimo", "decimotercero", "decimocuaro", "decimoquino",
    "decimosexto", "decimoséptimo", "decimoctavo", "decimonoveno",
];
const ORD_TENS: [&str; 10] = [
    "ceroo", "décimo", "vigésimo", "trigésimo", "cuadragésimo", "quincuagésimo", "sexagésimo",
    "septuagésimo", "octogésimo", "nonagésimo",
];
const ORD_HUNDREDS: [&str; 10] = [
    "ceroo", "centésimo", "ducentésimo", "tricentésimo", "cuadringéntesimo", "quingentésimo",
    "sexcentésimo", "septingentésimo", "octingentésimo", "noningentésimo",
];
// @0x13820: name and the abbreviation `cst_strcaseeq` tests
const MONTHS: [(&str, &str); 12] = [
    ("enero", "en"), ("febrero", "feb"), ("marzo", "mar"), ("abril", "abr"), ("mayo", "mayo"),
    ("junio", "jun"), ("julio", "jul"), ("agosto", "ag"), ("septiembre", "sept"),
    ("octubre", "oct"), ("noviembre", "nov"), ("diciembre", "dic"),
];

/// @0xf8e0: the letters @0x14b0 spells as `letter_x`.
const SPELLED: &str = "abcdefghijklmnopqrstuvwxyzáéíóúàèìòùäëïöüâêîôûçñ";
/// @0x13c40: a token wholly of these is never split (@0x5420).
const WORDLIKE: &str = "abcdefghijklmnopqrstuvwxyz'~ABCDEFGHIJKLMNOPQRSTUVWXYZàáâãäåæçèéêëì\
                        íîïðñòóôõöøùúûüýþÿÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏÑÒÓÔÕÖØÙÚÛÜÝß";
/// @0x13cd0 (in @0x5550): letters that stay together when a token is split.
const SPLIT_LETTERS: &str = "abcdefghijklmnopqrstuvwxyzñáéíóúü'~ABCDEFGHIJKLMNOPQRSTUVWXYZÁÉÍÓÚÜÑ";
/// A token of one of these is spelled; `y` and `ü` are not among them.
const LONE_LETTERS: &str = "abcdefghijklmnopqrstuvwxzñáéíóú";

/// @0x2c90: accented letters Spanish does not use lose their accent. `Ç` is
/// `S` and `ð` is `t`.
pub fn fold(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'À' | 'Â' | 'Ã' | 'Ä' | 'Å' | 'Æ' => 'A',
            'Ç' | 'ß' => 'S',
            'È' | 'Ê' | 'Ë' => 'E',
            'Ì' | 'Î' | 'Ï' | 'Ý' => 'I',
            'Ò' | 'Ô' | 'Õ' | 'Ö' | 'Ø' => 'O',
            'Ù' | 'Û' | 'Ü' => 'U',
            'à' | 'â' | 'ã' | 'ä' | 'æ' => 'a',
            'å' | 'ò' | 'ô' | 'õ' | 'ö' | 'ø' => 'o',
            'ç' => 's',
            'è' | 'ê' | 'ë' => 'e',
            'ì' | 'î' | 'ï' | 'ý' | 'ÿ' => 'i',
            'ð' | 'þ' => 't',
            'ù' | 'û' => 'u',
            _ => c,
        })
        .collect()
}

/// @0x1230: ASCII and the capitals Spanish writes. After `fold` only `Ñ` and
/// the acute vowels are left to it, but its `Ç` test (made five times over) is
/// kept.
pub fn downcase(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'A'..='Z' => c.to_ascii_lowercase(),
            'Ç' => 'ç',
            'Á' => 'á',
            'É' => 'é',
            'Í' => 'í',
            'Ó' => 'ó',
            'Ú' => 'ú',
            'Ü' => 'ü',
            'Ñ' => 'ñ',
            _ => c,
        })
        .collect()
}

fn w(s: &str) -> Word {
    Word::new(s)
}

fn ws(list: &[&str]) -> Vec<Word> {
    list.iter().map(|s| w(s)).collect()
}

fn cat(mut a: Vec<Word>, b: Vec<Word>) -> Vec<Word> {
    a.extend(b);
    a
}

/// @0x5310, flite's `add_break`.
fn add_break(mut l: Vec<Word>) -> Vec<Word> {
    if let Some(x) = l.last_mut() {
        x.brk = true;
    }
    l
}

fn digits(s: &str) -> bool {
    rx!("^[0-9][0-9]*$").is_match(s)
}

/// MSVC's `atoi` over a digit string, saturating as it does.
fn atoi(s: &str) -> i64 {
    let mut n: i64 = 0;
    for c in s.chars().take_while(char::is_ascii_digit) {
        n = (n * 10 + (c as i64 - '0' as i64)).min(i32::MAX as i64);
    }
    n
}

fn digit(c: char) -> usize {
    (c as u8 - b'0') as usize
}

/// @0x15f0: each digit by name; anything else is skipped.
fn digit_names(s: &str) -> Vec<Word> {
    s.chars().filter(char::is_ascii_digit).map(|c| w(ONES[digit(c)])).collect()
}

/// @0x1ae0. Nothing for anything but digits, for "00" and for a run of zeros.
fn cardinal(s: &str) -> Vec<Word> {
    if !s.chars().all(|c| c.is_ascii_digit()) {
        return Vec::new();
    }
    let b: Vec<char> = s.chars().collect();
    match b.len() {
        0 => Vec::new(),
        1 => digit_names(s),
        2 => {
            if b[0] == '0' {
                if b[1] == '0' { Vec::new() } else { ws(&[ONES[digit(b[1])]]) }
            } else if b[1] == '0' {
                if b[0] == '1' { ws(&["diez"]) } else { ws(&[TENS[digit(b[0])]]) }
            } else if b[0] == '1' && b[1] < '6' {
                ws(&[TEENS[digit(b[1])]])
            } else {
                cat(ws(&[TENS_AND[digit(b[0])]]), digit_names(&s[1..]))
            }
        }
        3 => {
            if s == "100" {
                return ws(&["cien"]);
            }
            let rest = cardinal(&s[1..]);
            match b[0] {
                '0' => rest,
                '1' => cat(ws(&["ciento"]), rest),
                '5' => cat(ws(&["quinientos"]), rest),
                '7' => cat(ws(&["setecientos"]), rest),
                '9' => cat(ws(&["novecientos"]), rest),
                c => cat(ws(&[ONES[digit(c)], "cientos"]), rest),
            }
        }
        4..=6 => {
            let (head, tail) = s.split_at(b.len() - 3);
            let h = cardinal(head);
            if h.is_empty() {
                cardinal(tail)
            } else if h[0].text == "uno" {
                cat(ws(&["mil"]), cardinal(tail))
            } else {
                cat(cat(h, ws(&["mil"])), cardinal(tail))
            }
        }
        7..=9 => {
            let (head, tail) = s.split_at(b.len() - 6);
            let h = cardinal(head);
            if h.is_empty() {
                cardinal(tail)
            } else if h[0].text == "un" || h[0].text == "uno" {
                cat(ws(&["un", "millon"]), cardinal(tail))
            } else {
                cat(cat(h, ws(&["millon"])), cardinal(tail))
            }
        }
        10..=12 => {
            // only "un" takes the singular, and `cardinal` never says "un"
            let (head, tail) = s.split_at(b.len() - 9);
            let h = cardinal(head);
            if h.is_empty() {
                cardinal(tail)
            } else if h[0].text == "un" {
                cat(ws(&["un", "billón"]), cardinal(tail))
            } else {
                cat(cat(h, ws(&["billónes"])), cardinal(tail))
            }
        }
        _ => digit_names(s),
    }
}

/// @0x1820: a phone number's digit group, read in pairs.
fn digit_groups(s: &str) -> Vec<Word> {
    let b: Vec<char> = s.chars().collect();
    let n = b.len();
    if n == 4 && b[2] == '0' && b[3] == '0' {
        return cardinal(s);
    }
    if n == 2 && b[0] == '0' {
        return digit_names(s);
    }
    if (n == 4 && b[1] == '0') || n < 3 {
        return cardinal(s);
    }
    if n % 2 == 1 {
        cat(ws(&[ONES[digit(b[0])]]), digit_groups(&s[1..]))
    } else {
        cat(cardinal(&s[..2]), digit_groups(&s[2..]))
    }
}

/// @0x19b0: everything but digits and `.` dropped -- a minus sign and an
/// exponent's `e` included -- and the fraction read digit by digit.
fn real(s: &str) -> Vec<Word> {
    let kept: String = s.chars().filter(|c| "0123456789.".contains(*c)).collect();
    match kept.split_once('.') {
        Some((a, b)) => cat(cardinal(a), cat(ws(&["punto"]), digit_names(b))),
        None => cardinal(&kept),
    }
}

/// @0x14b0.
fn spell(s: &str) -> Vec<Word> {
    s.chars()
        .map(|c| {
            if c.is_ascii_digit() {
                w(ONES[digit(c)])
            } else if SPELLED.contains(c) {
                w(&format!("letter_{c}"))
            } else {
                w(&c.to_string())
            }
        })
        .collect()
}

/// @0x23d0: day, then month, then year, whatever order `fmt` reads them in.
/// Nothing when the part count is not `fmt`'s length.
fn date(parts: &[&str], fmt: &str) -> Vec<Word> {
    if parts.len() != fmt.len() {
        return Vec::new();
    }
    let (mut day, mut month, mut year) = (Vec::new(), Vec::new(), Vec::new());
    for (f, p) in fmt.chars().zip(parts) {
        match f {
            'd' => day = if digits(p) { cardinal(p) } else { ws(&[p]) },
            'm' => {
                month = if digits(p) {
                    let m = atoi(p);
                    if (1..=12).contains(&m) {
                        ws(&["de", MONTHS[m as usize - 1].0])
                    } else {
                        cardinal(p)
                    }
                } else {
                    match MONTHS.iter().find(|(_, ab)| ab.eq_ignore_ascii_case(p)) {
                        Some((full, _)) => ws(&["de", full]),
                        None => ws(&[p]),
                    }
                }
            }
            'y' => {
                let y = if *p == "00" {
                    ws(&["dos", "mil"])
                } else if p.starts_with('0') || p.is_empty() {
                    spell(p)
                } else {
                    cardinal(p)
                };
                year = cat(ws(&["del"]), y);
            }
            _ => {}
        }
    }
    cat(day, cat(month, year))
}

/// @0x54b0: does the token split after char `k`? Letters stay with letters
/// and digits with digits; the terminator counts as both.
fn splits_after(b: &[char], k: usize) -> bool {
    let letter = |c: Option<&char>| c.map_or(true, |c| SPLIT_LETTERS.contains(*c));
    let num = |c: Option<&char>| c.map_or(true, |c| c.is_ascii_digit());
    let (x, y) = (b.get(k), b.get(k + 1));
    !(letter(x) && letter(y)) && !(num(x) && num(y))
}

/// One token's features as the rules see and change them.
#[derive(Clone)]
pub(crate) struct TokState {
    pub name: String,
    pub punc: String,
    pub pre: String,
    ws: String,
    nsw: Option<String>,
    gender: &'static str,
    /// Unlinked from the Token relation by a rule on its neighbour.
    pub deleted: bool,
    /// Deleted after its words were made: they stay in the Word relation but
    /// no longer have a token above them.
    pub orphaned: bool,
    done: bool,
}

struct Utt {
    t: Vec<TokState>,
    dialect: &'static str,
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
                pre: t.pre.clone(),
                ws: t.ws.clone(),
                nsw: t.nsw.clone(),
                gender: "",
                deleted: false,
                orphaned: false,
                done: false,
            })
            .collect(),
        // no voice sets DIALECT, so `get_param_string` gives its default
        dialect: "es",
    };
    let mut out = Vec::new();
    for i in 0..toks.len() {
        if u.t[i].deleted {
            continue;
        }
        let name = u.t[i].name.clone();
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

    /// `path_to_item(t, "n.n")` and the like.
    fn at(&self, i: usize, steps: i32) -> Option<usize> {
        let mut j = Some(i);
        for _ in 0..steps.abs() {
            j = j.and_then(|k| if steps > 0 { self.next(k) } else { self.prev(k) });
        }
        j
    }

    /// `ffeature_string(t, "n.n.name")` and the like: "0" past either end.
    fn name_at(&self, i: usize, steps: i32) -> String {
        self.at(i, steps).map_or_else(|| "0".into(), |k| self.t[k].name.clone())
    }

    fn delete(&mut self, j: usize) {
        self.t[j].deleted = true;
        self.t[j].orphaned = self.t[j].done;
    }

    /// @0x3625..@0x3862: a three or four digit group with the rest of a phone
    /// number in the tokens around it.
    fn phone_piece(&self, i: usize, name: &str) -> bool {
        let d3 = |s: &str| rx!("^[0-9][0-9][0-9]$").is_match(s);
        let d4 = |s: &str| rx!("^[0-9][0-9][0-9][0-9]$").is_match(s);
        let num = |steps: i32| digits(&self.name_at(i, steps)) && self.at(i, steps).is_some();
        if d3(name) {
            if !num(-1) && d3(&self.name_at(i, 1)) && d4(&self.name_at(i, 2)) {
                return true;
            }
            if rx!("^[0-9][0-9][0-9]-[0-9][0-9][0-9][0-9]$").is_match(&self.name_at(i, 1)) {
                return true;
            }
            if !num(-2) && d3(&self.name_at(i, -1)) && d4(&self.name_at(i, 1)) {
                return true;
            }
        }
        d4(name) && !num(1) && d3(&self.name_at(i, -1)) && d3(&self.name_at(i, -2))
    }

    fn t2w(&mut self, i: usize, name: &str) -> Vec<Word> {
        let lower = downcase(&fold(name));
        let nsw = self.t[i].nsw.clone();
        if let Some(n) = &nsw {
            let r = self.say_as(i, name, n);
            if !r.is_empty() {
                return r;
            }
        }
        let nide = nsw.as_deref() == Some("nide");
        let b: Vec<char> = name.chars().collect();
        let n = b.len();
        if n == 0 {
            return Vec::new();
        }
        if self.phone_piece(i, name) {
            if self.t[i].punc.is_empty() {
                self.t[i].punc = ",".into();
            }
            if self.t[i].pre == "(" {
                self.t[i].pre.clear();
            }
            return add_break(digit_groups(name));
        }
        if rx!(r"^[0-2]?[0-9]\.[0-5][0-9]$").is_match(name)
            && self.next(i).is_some_and(|j| self.t[j].name == "horas" || self.t[j].name == "h")
        {
            return self.clock(i, name, '.');
        }
        // swift's cst_rx_double, which takes plain integers too
        if rx!(r"^-?(([1-9][0-9]*\.[0-9]*)|(0\.[0-9]*)|([0-9]+)|(\.[0-9]+))([Ee][+-]?[0-9]+)?$")
            .is_match(name)
            && !nide
        {
            return real(name);
        }
        // cst_rx_commaint
        if rx!(r"^[0-9][0-9]?[0-9]?,([0-9][0-9][0-9],)*[0-9][0-9][0-9](\.[0-9]+)?$").is_match(name) {
            return real(name);
        }
        if rx!("^[0-9][0-9][0-9]-[0-9][0-9][0-9][0-9]$").is_match(name) {
            let (a, c) = name.split_once('-').unwrap();
            return cat(add_break(digit_groups(a)), digit_groups(c));
        }
        if digits(name) {
            return cardinal(name);
        }
        if rx!("^[0-2]?[0-9]:[0-5][0-9]$").is_match(name) {
            return self.clock(i, name, ':');
        }
        if rx!(r"^[0-3]?[0-9][./]([0-3])?[0-9][./]([12][0-9])?[0-9][0-9]$").is_match(name) {
            let sep = if name.contains('/') { '/' } else { '.' };
            let parts: Vec<&str> = name.split(sep).collect();
            let fmt = if self.dialect == "es_us" { "mdy" } else { "dmy" };
            let r = date(&parts, fmt);
            return if r.is_empty() { date(&parts, "ddy") } else { r };
        }
        if rx!("^[A-Z]-[0-9][0-9][0-9][0-9][0-9]$").is_match(name) {
            let (a, c) = name.split_once('-').unwrap();
            return cat(ws(&[a]), spell(c));
        }
        if name.contains('@') {
            let parts: Vec<&str> = name.split('@').collect();
            let after = self.t2w(i, parts[1]);
            let before = self.t2w(i, parts[0]);
            return cat(before, cat(ws(&["arroba"]), after));
        }
        if rx!(r"^[0-9A-Za-z]+\.[0-9A-Za-z]+(\.[0-9A-Za-z]+)*$").is_match(name) {
            // @0x2770, on the lowercased name
            let (a, c) = lower.split_once('.').unwrap();
            let after = self.t2w(i, c);
            let before = self.t2w(i, a);
            return cat(before, cat(ws(&["punto"]), after));
        }
        if let Some(slash) = name.find('/') {
            return self.slash(i, name, slash);
        }
        if rx!(r"^[$£¤][,0-9]+(\.[0-9]+)?$").is_match(name) && !nide {
            return self.money(i, name);
        }
        if b[n - 1] == '%' {
            let s: String = b[..n - 1].iter().collect();
            return cat(self.t2w(i, &s), ws(&["por", "ciento"]));
        }
        if rx!("^[0-9]+[ao]$").is_match(name) && self.t[i].punc == "." {
            // the DLL also tests the digits for letters, which they cannot be
            self.t[i].gender = if b[n - 1] == 'a' { "f" } else { "m" };
            let s: String = b[..n - 1].iter().collect();
            return self.ordinal(i, &s);
        }
        if rx!(r"^[A-Za-z](\.[A-Za-z])+\.?$").is_match(name) {
            return spell(&lower.replace('.', ""));
        }
        if n > 1
            && crate::es::lookup(&lower, None).is_none()
            && !b.iter().all(|c| WORDLIKE.contains(*c))
        {
            if let Some(k) = (0..n).find(|&k| splits_after(&b, k)) {
                let a: String = b[..=k].iter().collect();
                let c: String = b[k + 1..].iter().collect();
                let after = self.t2w(i, &c);
                let before = self.t2w(i, &a);
                return cat(before, after);
            }
        }
        if n > 1 && !rx!("^.*[aeiouàáâäèéêëìíîïòóôöùúûü].*$").is_match(&lower) {
            return spell(&lower);
        }
        if n == 1 && lower.chars().next().is_some_and(|c| LONE_LETTERS.contains(c)) {
            return spell(&lower);
        }
        ws(&[&lower])
    }

    /// @0x2290: an SSML `say-as`. Nothing for any other `nsw`, and the token
    /// then goes through the rules after all.
    fn say_as(&self, i: usize, name: &str, nsw: &str) -> Vec<Word> {
        match nsw {
            "phones" => ws(&[name]),
            "letters" => spell(name),
            "literal" => {
                let t = &self.t[i];
                spell(&format!("{}{}{}{}", t.ws, t.pre, name, t.punc))
            }
            _ => Vec::new(),
        }
    }

    /// @0x3911 and @0x3e6f: `h.mm` before "horas" or "h", and `h:mm`. A
    /// following "h" is read as "hora(s)" and deleted.
    fn clock(&mut self, i: usize, name: &str, sep: char) -> Vec<Word> {
        let (hh, mm) = name.split_once(sep).unwrap();
        let one = hh == "1";
        let mut r = if one { ws(&["una"]) } else { cardinal(hh) };
        let article = self.prev(i).is_some_and(|j| self.t[j].name == "la" || self.t[j].name == "las");
        if !article {
            r.insert(0, w(if one { "la" } else { "las" }));
        }
        if mm != "00" {
            r.push(w("y"));
            if mm == "30" {
                r.push(w("media"));
            } else {
                r.extend(cardinal(mm));
            }
        }
        if let Some(j) = self.next(i).filter(|&j| self.t[j].name == "h") {
            r.push(w(if one { "hora" } else { "horas" }));
            self.delete(j);
        }
        r
    }

    /// @0x44a4: tokens with a `/` that are not dates.
    fn slash(&mut self, i: usize, name: &str, slash: usize) -> Vec<Word> {
        if name == "1/2" {
            return ws(&["un", "medio"]);
        }
        if name == "1/3" {
            return ws(&["un", "tercio"]);
        }
        if name.starts_with("c/") {
            // from the slash itself, which splits off an empty first half
            return cat(ws(&["calle"]), self.t2w(i, &name[slash..]));
        }
        let (a, c) = (&name[..slash], &name[slash + 1..]);
        if !rx!("^[0-9]+/[1-9]+$").is_match(name)
            || rx!("^[0-9]+/[0-9]+/[0-9]+$").is_match(&self.t[i].name)
        {
            let after = self.t2w(i, c);
            let before = self.t2w(i, a);
            return cat(before, after);
        }
        // @0x1690. The DLL's other two fraction branches ("OS/..." and a
        // numerator that is not a number) cannot be reached past that test.
        let d = atoi(c);
        let mut den = cardinal(c);
        let last = den.pop().map(|x| x.text).unwrap_or_default();
        let mut part = if d > 10 { format!("{last}avo") } else { FRACTIONS[d as usize].to_string() };
        if a != "1" {
            part.push('s');
        }
        den.push(w(&part));
        if a == "1" { cat(ws(&["uno"]), den) } else { cat(cardinal(a), den) }
    }

    /// @0x483d.
    fn money(&mut self, i: usize, name: &str) -> Vec<Word> {
        let (one, many, cent, cents) = match name.chars().next() {
            Some('£') => ("pound", "pounds", "penny", "pence"),
            Some('¤') => ("euro", "euros", "centavo", "centavos"),
            _ if self.dialect == "es_us" => ("dólar", "dólares", "centavo", "centavos"),
            _ => ("peso", "pesos", "centavo", "centavos"),
        };
        let sym = name.chars().next().map_or(0, char::len_utf8);
        let Some(dot) = name.find('.') else {
            // "$1,000" is just "pesos": the cardinal reader takes no commas
            let amount = &name[sym..];
            return cat(cardinal(amount), ws(&[if amount == "1" { one } else { many }]));
        };
        let frac = &name[dot..];
        if frac.len() == 2 || frac.len() > 3 {
            return cat(cardinal(&name[sym..]), ws(&[many]));
        }
        let whole: String = name[sym..dot].chars().filter(|&c| c != ',').collect();
        let c = &frac[1..];
        let mut r = if c == "00" {
            Vec::new()
        } else if c == "01" {
            cat(cardinal(c), ws(&[cent]))
        } else {
            cat(cardinal(c), ws(&[cents]))
        };
        r.insert(0, w(if whole == "1" { one } else { many }));
        r = cat(cardinal(&whole), r);
        if let Some(j) = self.prev(i).filter(|&j| self.t[j].name == "us") {
            r.extend(ws(&["de", "dólar"]));
            self.delete(j);
        }
        r
    }

    /// @0x2840, for the digits of `1o.` or `3a.`.
    fn ordinal(&self, i: usize, s: &str) -> Vec<Word> {
        let n = atoi(s);
        let masc = self.t[i].gender == "m";
        let gendered = |x: &str| {
            let mut x = x.to_string();
            x.pop();
            x.push(if masc { 'o' } else { 'a' });
            w(&x)
        };
        let b: Vec<char> = s.chars().collect();
        if n < 10 {
            return vec![gendered(ORD_ONES[n as usize])];
        }
        if n < 20 {
            return vec![gendered(ORD_TEENS[n as usize - 10])];
        }
        if n < 100 {
            let mut r = vec![gendered(ORD_TENS[digit(b[0])])];
            if b[1] != '0' {
                r.push(gendered(ORD_ONES[digit(b[1])]));
            }
            return r;
        }
        if n < 1000 {
            let mut r = vec![gendered(ORD_HUNDREDS[digit(b[0])])];
            if n % 100 != 0 {
                r.extend(self.ordinal(i, &s[1..]));
            }
            return r;
        }
        let k = b.len();
        let thousands: String = b[..k - 3].iter().chain(['0', '0', '0'].iter()).collect();
        let mut r = cat(cardinal(&thousands), ws(&[if masc { "ésimo" } else { "ésima" }]));
        if n % 1000 != 0 {
            let rest = atoi(&s[k - 3..]);
            r.extend(self.ordinal(i, &rest.to_string()));
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn say(s: &str) -> String {
        cardinal(s).iter().map(|x| x.text.as_str()).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn cardinals_are_the_dlls() {
        assert_eq!(say("25"), "venti cinco");
        assert_eq!(say("200"), "dos cientos");
        assert_eq!(say("21000000"), "venti uno millon");
        assert_eq!(say("1500000"), "un millon quinientos mil");
        assert_eq!(say("1000000000"), "uno billónes");
        assert_eq!(say("00"), "");
    }
}
