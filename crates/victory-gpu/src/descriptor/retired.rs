//! Textures picked by index whose looks again ran out (`crate::draw`'s
//! `RECHECK_FRAMES`, the fifth some 576 frames after the upload), watched
//! for writes from then on through the write tracking of title memory
//! (`crate::watch::writes_since`: the kernel's write watch, or the guards
//! of view memory), not by fingerprints.
//!
//! After its last look a slot left the queue for good: a texture the title
//! wrote again later, with no descriptor written, nothing mapped and nothing
//! told, kept the host copy of before for the rest of the run (a parked car
//! all green, patches of the ground in the wrong colour). Looking at such
//! slots again by fingerprint costs 48 KiB a look on the thread that records
//! the frame, which is what the schedule's end saves. Asking the write
//! tracking costs the bits of a guarded block, or one question to the kernel
//! for memory it watches; a slot found written is due again as one whose
//! memory was mapped anew, and its upload compares the bytes first
//! (`crate::texture::unchanged`). Memory neither tracks (none known) is
//! fingerprinted again, a few slots a pass and each every 400 frames.
//! `VICTORY_RETIRED_WATCH=0`: a slot is done after its last look, as before.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

type FastMap<K, V> = std::collections::HashMap<K, V, std::hash::BuildHasherDefault<crate::host::AddressHash>>;

/// Frames between two askings about one slot (more when more slots wait
/// than [`PER_PASS`] a pass reaches).
pub(crate) const EVERY: u64 = 16;
/// Slots asked about in one pass at most.
pub(crate) const PER_PASS: usize = 128;
/// Time one pass spends asking at most; the rest keep their place.
pub(crate) const SPAN: std::time::Duration = std::time::Duration::from_micros(500);
/// Frames between two fingerprints of a slot whose memory nothing tracks
/// (the schedule's last wait).
pub(crate) const UNTRACKED_EVERY: u64 = 400;
/// Such fingerprints in one pass at most (48 KiB each).
pub(crate) const PRINTS_PER_PASS: usize = 4;
/// Frames until the last look is made again when the write tracking was
/// busy with another thread's asking of the same memory.
pub(crate) const RETRY: u64 = 16;

/// Whether slots are watched after their last look (`VICTORY_RETIRED_WATCH=0`:
/// no, done as before).
pub(crate) fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_RETIRED_WATCH").is_none_or(|v| v != "0"))
}

/// Since the start (but the first): slots watched now; askings; slots found
/// written and made due; fingerprints of untracked memory; slots retired;
/// of those, retired with memory nothing tracks.
pub(crate) static RETIRED: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];

/// What is known of a retired slot's texture memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Retired {
    /// Address and bytes, as the looks took them.
    pub(crate) at: u64,
    pub(crate) len: u64,
    /// The fingerprint the last look found (`crate::texture::fingerprint`).
    pub(crate) print: u64,
    /// The write tracking's asking after which a write is news; 0: nothing
    /// tracks the memory, it is fingerprinted.
    pub(crate) asked: u64,
    /// The frame of the last fingerprint.
    pub(crate) printed: u64,
}

/// A retired slot handed out to be asked about ([`RetiredWatch::take_due`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Taken {
    pub(crate) index: u32,
    seq: u64,
    pub(crate) retired: Retired,
}

/// What an asking about a retired slot found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Found {
    /// Nothing new: watched on, as this record says.
    Same(Retired),
    /// Written since (or, untracked, its fingerprint changed): due again.
    Written,
    /// Not asked this time (time up, or the asking would wait for another
    /// thread's): keeps its place.
    Later,
}

/// What the write tracking says of a range ([`ask_with`]'s `watch`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    /// Another thread is asking about some of it: not now.
    Busy,
    /// Neither the kernel's write watch nor the guards track it.
    Untracked,
    /// The asking's number, and whether a write came after the one given.
    Seen(u64, bool),
}

/// The retired slots of a queue, in the order they are asked about.
#[derive(Default)]
pub(crate) struct RetiredWatch {
    /// Each slot's record and the number it was retired with.
    slots: FastMap<u32, (Retired, u64)>,
    /// `(slot, number, frame from which it is asked about)`, by that frame
    /// (each put at the back is due [`EVERY`] frames on). Entries whose
    /// number is not the slot's any more are skipped.
    order: VecDeque<(u32, u64, u64)>,
    seq: u64,
    /// The frame of the last [`RetiredWatch::take_due`] that handed some out.
    swept: u64,
}

impl RetiredWatch {
    pub(crate) fn len(&self) -> usize {
        self.slots.len()
    }

    #[cfg(test)]
    pub(crate) fn contains(&self, index: u32) -> bool {
        self.slots.contains_key(&index)
    }

    /// Slot `index` had its last look: watched from frame `due` on.
    pub(crate) fn retire(&mut self, index: u32, retired: Retired, due: u64) {
        self.seq += 1;
        self.slots.insert(index, (retired, self.seq));
        self.order.push_back((index, self.seq, due));
        self.compact();
    }

    /// Slot `index` is in the queue again (written, or made due): its looks
    /// start over, and it is retired anew after them.
    #[inline]
    pub(crate) fn forget(&mut self, index: u32) {
        if !self.slots.is_empty() {
            self.slots.remove(&index);
        }
    }

    /// Up to `most` slots due to be asked about at `frame`, oldest first;
    /// none if a pass of this frame took some already. Each is handed back
    /// with [`RetiredWatch::settle`].
    pub(crate) fn take_due(&mut self, frame: u64, most: usize) -> Vec<Taken> {
        if self.slots.is_empty() || self.swept == frame {
            return Vec::new();
        }
        let mut out = Vec::new();
        while out.len() < most {
            let Some((index, seq, due)) = self.order.pop_front() else {
                break;
            };
            let Some(&(retired, now)) = self.slots.get(&index) else {
                continue;
            };
            if now != seq {
                continue;
            }
            if due > frame {
                self.order.push_front((index, seq, due));
                break;
            }
            out.push(Taken { index, seq, retired });
        }
        if !out.is_empty() {
            self.swept = frame;
        }
        out
    }

    /// What the askings found of slots [`RetiredWatch::take_due`] handed out
    /// at `frame`: the slots found written leave (returned, to be made due);
    /// the others are asked about again [`EVERY`] frames on, or keep their
    /// place if not asked. A slot retired again or forgotten meanwhile is
    /// left as it is now.
    pub(crate) fn settle(&mut self, found: Vec<(Taken, Found)>, frame: u64) -> Vec<u32> {
        let mut written = Vec::new();
        let mut later = Vec::new();
        for (taken, what) in found {
            let Some(slot) = self.slots.get_mut(&taken.index).filter(|slot| slot.1 == taken.seq) else {
                continue;
            };
            match what {
                Found::Same(retired) => {
                    slot.0 = retired;
                    self.order.push_back((taken.index, taken.seq, frame + EVERY));
                }
                Found::Written => {
                    self.slots.remove(&taken.index);
                    written.push(taken.index);
                }
                Found::Later => later.push((taken.index, taken.seq, frame)),
            }
        }
        for entry in later.into_iter().rev() {
            self.order.push_front(entry);
        }
        self.compact();
        written
    }

    /// Drops the entries of `order` no slot holds any more once they are
    /// most of it.
    fn compact(&mut self) {
        if self.order.len() > 2 * self.slots.len() + 1024 {
            let slots = &self.slots;
            self.order.retain(|&(index, seq, _)| slots.get(&index).is_some_and(|slot| slot.1 == seq));
        }
    }
}

/// The asking a slot's last look takes before its fingerprint, so that a
/// write after the fingerprint is news to the write tracking: the record to
/// retire it with (its `print` is the look's to fill in), or `None` if
/// another thread is asking about the memory (the last look is made again
/// [`RETRY`] frames on).
pub(crate) fn retire_with(at: u64, len: u64, frame: u64, watch: impl FnOnce(u64, u64, u64) -> Asked) -> Option<Retired> {
    let asked = match watch(at, len, u64::MAX) {
        Asked::Busy => return None,
        Asked::Untracked => 0,
        Asked::Seen(now, _) => now.max(1),
    };
    Some(Retired { at, len, print: 0, asked, printed: frame })
}

/// [`retire_with`] with the write tracking of title memory.
pub(crate) fn retire(at: u64, len: u64, frame: u64) -> Option<Retired> {
    retire_with(at, len, frame, watch)
}

/// Asks about one retired slot at `frame`: the write tracking, or for
/// memory it does not track a fingerprint (`print`), at most every
/// [`UNTRACKED_EVERY`] frames and while `prints` is under
/// [`PRINTS_PER_PASS`].
pub(crate) fn ask_with(
    retired: Retired,
    frame: u64,
    prints: &mut usize,
    watch: impl FnOnce(u64, u64, u64) -> Asked,
    print: impl FnOnce(u64, u64) -> u64,
) -> Found {
    let Retired { at, len, asked, .. } = retired;
    if asked == 0 {
        if frame.saturating_sub(retired.printed) < UNTRACKED_EVERY {
            return Found::Same(retired);
        }
    } else {
        RETIRED[1].fetch_add(1, Relaxed);
        match watch(at, len, asked) {
            Asked::Busy => return Found::Later,
            Asked::Seen(_, true) => return Found::Written,
            Asked::Seen(now, false) => return Found::Same(Retired { asked: now.max(asked), ..retired }),
            // Tracked when retired, not now (unmapped since? that makes the
            // slot due by itself): what came between is found by a
            // fingerprint at once, and the slot is fingerprinted from now on.
            Asked::Untracked => {}
        }
    }
    if *prints >= PRINTS_PER_PASS {
        return Found::Later;
    }
    *prints += 1;
    RETIRED[3].fetch_add(1, Relaxed);
    if print(at, len) == retired.print {
        Found::Same(Retired { asked: 0, printed: frame, ..retired })
    } else {
        Found::Written
    }
}

/// [`ask_with`] with the write tracking of title memory and its fingerprint.
pub(crate) fn ask(retired: Retired, frame: u64, prints: &mut usize) -> Found {
    ask_with(retired, frame, prints, watch, crate::texture::fingerprint)
}

/// The write tracking of title memory `[at, at + len)`: guarded if it is
/// view memory, so the title's next write there is noted.
fn watch(at: u64, len: u64, since: u64) -> Asked {
    let (start, end) = (at as usize, at.saturating_add(len) as usize);
    if crate::watch::would_wait(start, end, true) {
        return Asked::Busy;
    }
    match crate::watch::writes_since(start, end, true, since) {
        Some((now, written)) => Asked::Seen(now, written),
        None => Asked::Untracked,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(at: u64, asked: u64) -> Retired {
        Retired { at, len: 4096, print: 7, asked, printed: 0 }
    }

    #[test]
    fn slots_are_asked_about_oldest_first_within_the_pass_budget() {
        let mut w = RetiredWatch::default();
        for i in 0..5u32 {
            w.retire(i, record(u64::from(i) << 16, 1), 10 + u64::from(i));
        }
        assert!(w.take_due(9, 8).is_empty(), "none due before its frame");
        let taken = w.take_due(12, 8);
        assert_eq!(taken.iter().map(|t| t.index).collect::<Vec<_>>(), [0, 1, 2]);
        assert!(w.take_due(12, 8).is_empty(), "one pass a frame takes them");
        // Asked about: due again `EVERY` frames on, behind the others.
        let found: Vec<_> = taken.into_iter().map(|t| (t, Found::Same(t.retired))).collect();
        assert!(w.settle(found, 12).is_empty());
        let taken = w.take_due(14, 2);
        assert_eq!(taken.iter().map(|t| t.index).collect::<Vec<_>>(), [3, 4], "`most` bounds a pass");
        let found: Vec<_> = taken.into_iter().map(|t| (t, Found::Same(t.retired))).collect();
        assert!(w.settle(found, 14).is_empty());
        assert!(w.take_due(12 + EVERY - 1, 8).is_empty());
        let again: Vec<u32> = w.take_due(14 + EVERY, 8).iter().map(|t| t.index).collect();
        assert_eq!(again, [0, 1, 2, 3, 4]);
        assert_eq!(w.len(), 5);
    }

    #[test]
    fn a_written_slot_leaves_and_one_not_asked_keeps_its_place() {
        let mut w = RetiredWatch::default();
        w.retire(1, record(0x10000, 3), 5);
        w.retire(2, record(0x20000, 3), 5);
        let taken = w.take_due(5, 8);
        let found = vec![(taken[0], Found::Written), (taken[1], Found::Later)];
        assert_eq!(w.settle(found, 5), [1]);
        assert!(!w.contains(1));
        assert!(w.contains(2));
        // Not asked: first in the next frame's pass.
        assert_eq!(w.take_due(6, 8)[0].index, 2);
    }

    #[test]
    fn a_slot_retired_again_or_forgotten_meanwhile_is_left_as_it_is() {
        let mut w = RetiredWatch::default();
        w.retire(1, record(0x10000, 3), 5);
        w.retire(2, record(0x20000, 3), 5);
        let taken = w.take_due(5, 8);
        // Written meanwhile (back in the queue), and retired anew.
        w.forget(1);
        w.retire(2, record(0x30000, 9), 40);
        let found = taken.into_iter().map(|t| (t, Found::Written)).collect();
        assert!(w.settle(found, 5).is_empty());
        assert!(!w.contains(1));
        assert_eq!(w.slots[&2].0.at, 0x30000, "the newer record stands");
        let again = w.take_due(40, 8);
        assert_eq!(again.len(), 1, "the stale entry is skipped");
        assert_eq!(again[0].retired.asked, 9);
    }

    #[test]
    fn stale_entries_are_dropped_when_they_are_most_of_the_order() {
        let mut w = RetiredWatch::default();
        for round in 0..3000u64 {
            w.retire(1, record(round << 16, 1), round);
        }
        assert_eq!(w.len(), 1);
        assert!(w.order.len() <= 2 * w.len() + 1024 + 1);
    }

    #[test]
    fn the_last_look_takes_the_asking_and_waits_if_busy() {
        assert_eq!(retire_with(0x1000, 64, 576, |_, _, _| Asked::Busy), None);
        let tracked = retire_with(0x1000, 64, 576, |_, _, since| {
            assert_eq!(since, u64::MAX, "only the number is wanted");
            Asked::Seen(41, false)
        });
        assert_eq!(tracked.map(|r| (r.asked, r.printed)), Some((41, 576)));
        let untracked = retire_with(0x1000, 64, 576, |_, _, _| Asked::Untracked);
        assert_eq!(untracked.map(|r| r.asked), Some(0));
    }

    #[test]
    fn tracked_memory_is_asked_and_never_read() {
        let r = record(0x1000, 41);
        let mut prints = 0;
        let unread = |_: u64, _: u64| -> u64 { panic!("tracked memory is not fingerprinted") };
        assert_eq!(
            ask_with(r, 900, &mut prints, |_, _, since| Asked::Seen(since + 5, false), unread),
            Found::Same(Retired { asked: 46, ..r })
        );
        assert_eq!(ask_with(r, 900, &mut prints, |_, _, _| Asked::Seen(50, true), unread), Found::Written);
        assert_eq!(ask_with(r, 900, &mut prints, |_, _, _| Asked::Busy, unread), Found::Later);
        assert_eq!(prints, 0);
    }

    #[test]
    fn untracked_memory_is_fingerprinted_rarely_and_a_few_a_pass() {
        let r = Retired { asked: 0, printed: 576, ..record(0x1000, 0) };
        let mut prints = 0;
        let no_watch = |_: u64, _: u64, _: u64| -> Asked { panic!("untracked memory is not asked") };
        // Within `UNTRACKED_EVERY` of its last fingerprint: nothing read.
        let quiet = ask_with(r, 576 + UNTRACKED_EVERY - 1, &mut prints, no_watch, |_, _| panic!("read early"));
        assert_eq!(quiet, Found::Same(r));
        let at = 576 + UNTRACKED_EVERY;
        assert_eq!(ask_with(r, at, &mut prints, no_watch, |_, _| 7), Found::Same(Retired { printed: at, ..r }));
        assert_eq!(ask_with(r, at, &mut prints, no_watch, |_, _| 8), Found::Written);
        for _ in 2..PRINTS_PER_PASS {
            let _ = ask_with(r, at, &mut prints, no_watch, |_, _| 7);
        }
        assert_eq!(prints, PRINTS_PER_PASS);
        assert_eq!(ask_with(r, at, &mut prints, no_watch, |_, _| panic!("over the pass's prints")), Found::Later);
    }

    #[test]
    fn memory_tracked_no_more_is_fingerprinted_at_once() {
        let r = Retired { printed: 900, ..record(0x1000, 41) };
        let mut prints = 0;
        assert_eq!(ask_with(r, 901, &mut prints, |_, _, _| Asked::Untracked, |_, _| 9), Found::Written);
        assert_eq!(
            ask_with(r, 901, &mut prints, |_, _, _| Asked::Untracked, |_, _| 7),
            Found::Same(Retired { asked: 0, printed: 901, ..r })
        );
        assert_eq!(prints, 2);
    }
}
