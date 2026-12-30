//! Cepstral's part-of-speech tagger, lifted from `ceplang_en.dll`.
//!
//! The tag decides a homograph's pronunciation: `record/vbp` is
//! `r ih0 k ao1 r d` and `record/nn` is `r eh1 k er0 d`. `CepLex::lookup_tag`
//! is the half that consumes a tag; this is the half that produces one.
//!
//! Two pieces, both extracted by `_out/pack_pos.py`:
//!
//! **The model** is Tsuruoka's lapos, a history-based tagger decoded with
//! lookahead: 750,488 weighted (feature, tag) pairs over 492,535 features and
//! the 45 Penn tags, plus 21,394 label-transition weights (features named
//! `->\t<tag>` and `->\t<tag>\t->\t<tag>`, `_out/pos_edges_dump.py`). Each
//! token's tag is chosen left to right from its own score and the best next
//! tag's; see `lookahead`. It agrees with every one of 1414 captured tags.
//!
//! **The gate** is a list of 237 homographs and a length. The engine decides
//! per utterance, and one holding none of them, or fewer than four words, is
//! never tagged -- every `lex_lookup` in it gets the lexicon's `'0'` default.
//! That is not an optimisation to skip: it is why a 47-second passage of
//! ordinary prose is bit-exact without a tagger, and tagging those sentences
//! anyway would change output the engine never touched.
//!
//! Tokens reach the tagger lowercased, which is why `CTN_UPP` and `ALL_UPP` are
//! in the model but can never fire here -- they were trained on cased WSJ text
//! and the runtime never shows them a capital.

use std::io;
use std::path::Path;

const MAGIC: &[u8; 8] = b"CEPSPOS1";
/// The shortest utterance the engine tags.
const MIN_WORDS: usize = 4;
/// The model's boundary label, which the decoder never puts in the history.
const BOS: &str = "!BOS!";

/// The order ceplang_en.dll's label bag holds the tags in, so the order the
/// lookahead tries them and the first of a tie wins: read off the engine's
/// own scores for every label (`_out/gdb_lookahead.py`). `WP$` and `SYM`
/// scored the same there, so their order between themselves is a guess.
const ENGINE_ORDER: [&str; 45] = [
    "RBR", "NN", "JJS", "VBD", "JJ", "IN", "POS", "NNS", "VBP", "VB", "CD", "RB", "NNP", "NNPS",
    "VBG", "VBN", "RBS", "VBZ", "JJR", "MD", "DT", "PRP$", "WDT", "RP", "EX", ":", "PDT", "FW",
    "PRP", "CC", "-LRB-", "TO", "WP", "$", "#", ",", "WRB", "``", "''", "WP$", ".", "UH", "SYM",
    "LS", "-RRB-",
];

/// The tagger's transition weights over the `n` labels, `!BOS!` among them.
struct Edges {
    n: usize,
    /// What the history holds before the first token.
    pad: usize,
    /// The labels to try, in `ENGINE_ORDER`.
    order: Vec<usize>,
    /// `[p1 * n + y]`: from the label before to this one.
    e1: Vec<f64>,
    /// `[(p2 * n + p1) * n + y]`: from the two before.
    e2: Vec<f64>,
}
/// One `(u8 outcome, f32 weight)` pair.
const REC: usize = 5;

pub struct PosTag {
    buf: Vec<u8>,
    outcomes: Vec<String>,
    n_feats: usize,
    hashes_off: usize,
    index_off: usize,
    recdata_off: usize,
    homographs: Vec<String>,
    edges: std::sync::OnceLock<Edges>,
}

fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

fn u64le(b: &[u8], o: usize) -> u64 {
    let mut v = [0u8; 8];
    v.copy_from_slice(&b[o..o + 8]);
    u64::from_le_bytes(v)
}

fn f32le(b: &[u8], o: usize) -> f32 {
    f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

fn strtab(b: &[u8], o: &mut usize, n: usize) -> Option<Vec<String>> {
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        let len = *b.get(*o)? as usize;
        *o += 1;
        out.push(String::from_utf8_lossy(b.get(*o..*o + len)?).into_owned());
        *o += len;
    }
    Some(out)
}

fn fnv1a(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h
}

/// Lowercase, with every digit replaced by `#`. The model's `NW0` template.
fn normalise(w: &str) -> String {
    w.chars()
        .map(|c| if c.is_ascii_digit() { '#' } else { c })
        .flat_map(|c| c.to_lowercase())
        .collect()
}

impl PosTag {
    pub fn open<P: AsRef<Path>>(path: P) -> io::Result<PosTag> {
        let buf = std::fs::read(path)?;
        PosTag::from_bytes(buf)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "bad pos pack"))
    }

    pub fn from_bytes(buf: Vec<u8>) -> Option<PosTag> {
        if buf.len() < 8 + 9 * 4 || &buf[..8] != MAGIC {
            return None;
        }
        let g = |i: usize| u32le(&buf, 8 + i * 4) as usize;
        let (n_out, n_feats, n_hom) = (g(0), g(1), g(3));
        let (outcomes_off, hashes_off, index_off, recdata_off, hom_off) =
            (g(4), g(5), g(6), g(7), g(8));
        let mut o = outcomes_off;
        let outcomes = strtab(&buf, &mut o, n_out)?;
        let mut o = hom_off;
        let homographs = strtab(&buf, &mut o, n_hom)?;
        if hashes_off + 8 * n_feats > buf.len() || o > buf.len() {
            return None;
        }
        Some(PosTag { buf, outcomes, n_feats, hashes_off, index_off, recdata_off, homographs,
                      edges: std::sync::OnceLock::new() })
    }

    /// The tags it can give: the Penn tagset, without the CRF's `!BOS!`.
    pub fn outcomes(&self) -> &[String] {
        let n = self.outcomes.iter().position(|o| o == BOS).unwrap_or(self.outcomes.len());
        &self.outcomes[..n]
    }

    pub fn feature_count(&self) -> usize {
        self.n_feats
    }

    pub fn homographs(&self) -> &[String] {
        &self.homographs
    }

    /// Does this utterance reach the tagger at all? It must hold one of the
    /// homographs and be at least `MIN_WORDS` words long, counted after the
    /// text rules: "Use 25 now." ("use twenty five now") is tagged, "Use 5
    /// now." and "Use it, now." are not (34 Wine captures, `_out/en_gate_*.txt`
    /// through `_out/lex_pos.py`).
    pub fn triggers<S: AsRef<str>>(&self, words: &[S]) -> bool {
        words.len() >= MIN_WORDS && words.iter().any(|w| self.is_homograph(w.as_ref()))
    }

    pub fn is_homograph(&self, word: &str) -> bool {
        let lower = word.to_lowercase();
        self.homographs.binary_search_by(|p| p.as_str().cmp(lower.as_str())).is_ok()
    }

    /// The `(outcome, weight)` pairs the model carries for one feature.
    fn weights(&self, feat: &str) -> &[u8] {
        let want = fnv1a(feat);
        let (mut lo, mut hi) = (0usize, self.n_feats);
        while lo < hi {
            let mid = (lo + hi) / 2;
            let h = u64le(&self.buf, self.hashes_off + mid * 8);
            if h == want {
                let a = u32le(&self.buf, self.index_off + mid * 4) as usize;
                let b = u32le(&self.buf, self.index_off + (mid + 1) * 4) as usize;
                return &self.buf[self.recdata_off + a..self.recdata_off + b];
            }
            if h < want {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        &[]
    }

    /// What the model carries for one feature, for tooling and tests.
    pub fn feature_weights(&self, feat: &str) -> Vec<(&str, f32)> {
        self.weights(feat)
            .chunks_exact(REC)
            .map(|r| (self.outcomes[r[0] as usize].as_str(), f32le(r, 1)))
            .collect()
    }

    /// Every feature ceplang_en.dll @0x3d708 builds for `toks[i]`, in its
    /// order, all tokens already lowercased. Out of range positions are `BOS`
    /// and `EOS`; prefixes and suffixes run to 10 or the word's length.
    /// Captured whole under gdb by `_out/gdb_posfeat.py`.
    fn features(&self, toks: &[String], i: usize, out: &mut Vec<String>) {
        out.clear();
        let w = &toks[i];
        let at = |k: isize| -> &str {
            if k < 0 {
                "BOS"
            } else if k as usize >= toks.len() {
                "EOS"
            } else {
                &toks[k as usize]
            }
        };
        let (p1, p2) = (at(i as isize - 1), at(i as isize - 2));
        let (n1, n2) = (at(i as isize + 1), at(i as isize + 2));
        out.push(format!("W0_{w}"));
        out.push(format!("NW0_{}", normalise(w)));
        out.push(format!("W-1_{p1}"));
        out.push(format!("W+1_{n1}"));
        out.push(format!("W-2_{p2}"));
        out.push(format!("W+2_{n2}"));
        out.push(format!("W-10_{p1}_{w}"));
        out.push(format!("W0+1_{w}_{n1}"));
        out.push(format!("W-1+1_{p1}_{n1}"));
        let ch: Vec<char> = w.chars().collect();
        for n in 1..=10.min(ch.len()) {
            let suf: String = ch[ch.len() - n..].iter().collect();
            let pre: String = ch[..n].iter().collect();
            out.push(format!("SUF{n}_{suf}"));
            out.push(format!("PRE{n}_{pre}"));
        }
        if ch.iter().any(|c| c.is_ascii_digit()) {
            out.push("CTN_NUM".to_string());
        }
        if ch.iter().any(|c| c.is_ascii_uppercase()) {
            out.push("CTN_UPP".to_string());
        }
        if ch.contains(&'-') {
            out.push("CTN_HPN".to_string());
        }
        if ch.iter().all(|c| c.is_ascii_uppercase()) {
            out.push("ALL_UPP".to_string());
        }
    }

    /// The CRF's transition weights. A record's tag is the first label of
    /// the chain its feature continues: tag C with `->\tA` is C then A, and
    /// with `->\tA\t->\tB` it is C, A, B. A chain from `!BOS!` starts the
    /// sentence; none runs into it.
    fn edges(&self) -> &Edges {
        self.edges.get_or_init(|| {
            let n = self.outcomes.len();
            let mut e1 = vec![0f64; n * n];
            let mut e2 = vec![0f64; n * n * n];
            for a in 0..n {
                for r in self.weights(&format!("->\t{}", self.outcomes[a])).chunks_exact(REC) {
                    e1[r[0] as usize * n + a] = f32le(r, 1) as f64;
                }
                for b in 0..n {
                    let f = format!("->\t{}\t->\t{}", self.outcomes[a], self.outcomes[b]);
                    for r in self.weights(&f).chunks_exact(REC) {
                        e2[(r[0] as usize * n + a) * n + b] = f32le(r, 1) as f64;
                    }
                }
            }
            let pos = |s: &str| self.outcomes.iter().position(|o| o == s);
            let order: Vec<usize> = ENGINE_ORDER.iter().filter_map(|s| pos(s)).collect();
            Edges { n, pad: pos("SYM").unwrap_or(0), order, e1, e2 }
        })
    }

    /// Tag every token, lowercasing as the engine does. Callers should only
    /// reach this for an utterance `triggers` accepted.
    pub fn tag_tokens<S: AsRef<str>>(&self, toks: &[S]) -> Vec<String> {
        let lower: Vec<String> = toks.iter().map(|t| t.as_ref().to_lowercase()).collect();
        let n_out = self.outcomes.len();
        let mut feats: Vec<String> = Vec::with_capacity(40);
        let mut state: Vec<Vec<f64>> = Vec::with_capacity(lower.len());
        for i in 0..lower.len() {
            let mut score = vec![0f64; n_out];
            self.features(&lower, i, &mut feats);
            for f in &feats {
                for r in self.weights(f).chunks_exact(REC) {
                    score[r[0] as usize] += f32le(r, 1) as f64;
                }
            }
            state.push(score);
        }
        // a pack from before the edges were extracted: the bare argmax
        let labels = self.outcomes().len();
        if labels == n_out {
            return state.iter().map(|s| {
                let best = (0..labels).fold(0, |b, k| if s[k] > s[b] { k } else { b });
                self.outcomes[best].clone()
            }).collect();
        }
        self.lookahead(&state).into_iter().map(|k| self.outcomes[k].clone()).collect()
    }

    /// lapos's `decode_lookahead` (ceplang_en.dll @0x51990, search @0x4f750 at
    /// depth 2): left to right, each token takes the label whose own score plus
    /// the best next label's is highest, and is fixed before the next is
    /// decided. A label's score is its state features, the transition from the
    /// label before and, after the first token, the one from the two before.
    /// Before the first token the history holds `SYM`, where the model's
    /// boundary label should be.
    fn lookahead(&self, state: &[Vec<f64>]) -> Vec<usize> {
        let e = self.edges();
        let n = e.n;
        let labels = &e.order;
        let t_n = state.len();
        let mut h: Vec<usize> = vec![e.pad, e.pad];
        for t in 0..t_n {
            let (p2, p1) = (h[t], h[t + 1]);
            let mut best = (f64::MIN, labels[0]);
            for &y in labels {
                let mut sc = e.e1[p1 * n + y];
                if t > 0 {
                    sc += e.e2[(p2 * n + p1) * n + y];
                }
                sc += state[t][y];
                if t + 1 < t_n {
                    let mut m = f64::MIN;
                    for &y2 in labels {
                        let s2 = sc + e.e1[y * n + y2] + e.e2[(p1 * n + y) * n + y2] + state[t + 1][y2];
                        if s2 > m {
                            m = s2;
                        }
                    }
                    sc = m;
                }
                if sc > best.0 {
                    best = (sc, y);
                }
            }
            h.push(best.1);
        }
        h.split_off(2)
    }

    /// Tags for every token of one utterance, or `None` when its words hold no
    /// listed homograph and the engine would not have tagged it.
    ///
    /// `toks` is the utterance as the tagger sees it, punctuation included --
    /// the model is full of features like `W0+1_County_,`, and a capture with
    /// commas beside the homograph agrees 96.6% with punctuation in and 82.4%
    /// with it out. `words` is the subset the gate applies to.
    pub fn tag_tokens_if_triggered<S: AsRef<str>, T: AsRef<str>>(
        &self,
        toks: &[S],
        words: &[T],
    ) -> Option<Vec<String>> {
        if !self.triggers(words) {
            return None;
        }
        Some(self.tag_tokens(toks))
    }

    /// Tags for one utterance given only its words, assuming a closing full
    /// stop. `tag_tokens_if_triggered` is the better entry point where the
    /// utterance's real punctuation is still to hand.
    pub fn tag_utterance<S: AsRef<str>>(&self, words: &[S]) -> Option<Vec<String>> {
        if !self.triggers(words) {
            return None;
        }
        let mut toks: Vec<String> = words.iter().map(|w| w.as_ref().to_string()).collect();
        toks.push(".".to_string());
        let mut tags = self.tag_tokens(&toks);
        tags.pop();
        Some(tags)
    }
}
