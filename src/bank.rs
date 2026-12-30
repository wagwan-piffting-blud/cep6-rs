//! The whole voice database as audio: every recording the units were cut from,
//! decoded by the engine's own period synthesis (`synth::LpcState`).
//!
//! A recording is a chain of units joined by their `prev`/`next` links, from a
//! unit with no `prev` to one with no `next`. Its audio is every frame from the
//! first unit's start to the last unit's end, each at its recorded pitch period
//! and unity gain, which is what the engine plays for a unit (PROSODY "none").
//! Each recording starts cold, as an utterance does, so the decode does not
//! depend on the order or the number of threads.

use crate::db::{Voice, UNIT_NONE};
use crate::synth::{LpcState, GAIN_UNITY};

pub struct Recording {
    pub units: Vec<usize>,
    pub frames: std::ops::Range<usize>,
    /// First sample in the whole-voice decode.
    pub sample: u64,
    pub samples: u64,
}

pub struct UnitSpan {
    pub recording: u32,
    pub sample: u64,
    pub samples: u32,
}

pub struct Bank {
    pub recordings: Vec<Recording>,
    /// Indexed by unit; `None` for a unit no chain reaches.
    pub units: Vec<Option<UnitSpan>>,
    /// Joins where a unit's end is not its successor's start.
    pub broken_joins: usize,
    /// Frames that no recording covers, and frames that two recordings share.
    pub uncovered: usize,
    pub shared: usize,
}

fn period_sum(v: &Voice, frames: std::ops::Range<usize>) -> u64 {
    frames.map(|i| v.frame_size(i) as u64).sum()
}

impl Bank {
    pub fn layout(v: &Voice) -> Bank {
        let n = v.num_units;
        let mut chains: Vec<Vec<usize>> = Vec::new();
        let mut reached = vec![false; n];
        for u in 0..n {
            if v.unit(u).prev != UNIT_NONE {
                continue;
            }
            let ch = v.chain(u, n);
            for &x in &ch {
                reached[x] = true;
            }
            chains.push(ch);
        }
        // A loop, or a chain whose head's prev points elsewhere, is still a
        // recording: start it at its lowest frame.
        for u in 0..n {
            if reached[u] {
                continue;
            }
            let mut ch = Vec::new();
            let mut x = u as i32;
            while x != UNIT_NONE && (x as usize) < n && !reached[x as usize] {
                reached[x as usize] = true;
                ch.push(x as usize);
                x = v.unit(x as usize).next;
            }
            chains.push(ch);
        }
        chains.sort_by_key(|c| v.unit(c[0]).start);

        let mut broken_joins = 0;
        let mut recordings = Vec::with_capacity(chains.len());
        let mut units: Vec<Option<UnitSpan>> = (0..n).map(|_| None).collect();
        let mut sample = 0u64;
        for (r, ch) in chains.into_iter().enumerate() {
            let first = v.unit(ch[0]).start as usize;
            let last = v.unit(*ch.last().unwrap()).end as usize;
            for w in ch.windows(2) {
                if v.unit(w[0]).end != v.unit(w[1]).start {
                    broken_joins += 1;
                }
            }
            for &u in &ch {
                let x = v.unit(u);
                let (s, e) = (x.start as usize, x.end as usize);
                units[u] = Some(UnitSpan {
                    recording: r as u32,
                    sample: sample + period_sum(v, first..s.max(first)),
                    samples: period_sum(v, s..e) as u32,
                });
            }
            let samples = period_sum(v, first..last.max(first));
            recordings.push(Recording { units: ch, frames: first..last.max(first), sample, samples });
            sample += samples;
        }

        let mut cover = vec![0u8; v.num_sts];
        for r in &recordings {
            for i in r.frames.clone() {
                cover[i] = cover[i].saturating_add(1);
            }
        }
        let uncovered = cover.iter().filter(|&&c| c == 0).count();
        let shared = cover.iter().filter(|&&c| c > 1).count();
        Bank { recordings, units, broken_joins, uncovered, shared }
    }

    pub fn samples(&self) -> u64 {
        self.recordings.iter().map(|r| r.samples).sum()
    }

    pub fn decode(&self, v: &Voice, r: usize) -> Vec<i16> {
        let rec = &self.recordings[r];
        let mut st = LpcState::new(v);
        st.out.reserve(rec.samples as usize);
        for i in rec.frames.clone() {
            st.emit_period(v, i, v.frame_size(i), GAIN_UNITY);
        }
        st.out
    }

    /// Decode recordings `range` on `jobs` threads, in order.
    pub fn decode_many(&self, v: &Voice, range: std::ops::Range<usize>, jobs: usize) -> Vec<Vec<i16>> {
        let ids: Vec<usize> = range.collect();
        let jobs = jobs.clamp(1, ids.len().max(1));
        let per = ids.len().div_ceil(jobs);
        let mut out: Vec<Vec<i16>> = Vec::with_capacity(ids.len());
        std::thread::scope(|s| {
            let handles: Vec<_> = ids
                .chunks(per.max(1))
                .map(|part| s.spawn(move || part.iter().map(|&r| self.decode(v, r)).collect::<Vec<_>>()))
                .collect();
            for h in handles {
                out.extend(h.join().unwrap());
            }
        });
        out
    }
}
