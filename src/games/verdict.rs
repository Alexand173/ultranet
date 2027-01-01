//! What the referee said about a transcript, remembered by the exact bytes it said it about.
//!
//! A read of a PvP transcript compiles the shipped `chess-referee` module and runs it over the whole game. Measured
//! on a 200-ply transcript that is ~146 ms (debug profile), and the board polls — so the same unchanged transcript
//! would be replayed every two seconds for as long as a player is looking at the board.
//!
//! The cache exists to stop exactly that, and it is built so that it can never be a source of truth:
//!
//! * the key contains **the bytes**: game, match, ply count and the transcript's digest. A transcript that grew has a
//!   different key, so it is a miss and gets a fresh replay. There is no invalidation because there is nothing to
//!   invalidate — an entry is a pure function of its key.
//! * at capacity the whole map is dropped rather than one entry chosen. Every entry is equally derivable, so a cold
//!   cache costs a replay and never a different answer. Choosing a victim would only hide that.
//! * it lives in this process and nowhere else. A restart means a cold cache, which is a slow read and not a wrong
//!   one; a row in the database would be a claim about a game that outlives the game.
//!
//! Nothing here is authoritative, and nothing outside this process may rely on it. `GamesService::match_moves` still
//! answers `verified: false` with a reason from the referee — a cached answer records what the referee said, it does
//! not say anything on its own behalf.

use std::collections::HashMap;
use std::sync::Mutex;

/// The most transcripts remembered at once: enough for every match being looked at by a plausible number of players,
/// small enough that the memory is never a question. At this many entries the map is cleared.
pub const VERDICT_CACHE_CAPACITY: usize = 1024;

/// The referee's answer about one transcript, as a read reports it.
///
/// The board fields are `Option` because "unverified" is not a state with empty fields - it is the absence of a state,
/// which is the same reason the route omits them from the JSON.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TranscriptVerdict {
    pub verified: bool,
    pub outcome: Option<String>,
    pub turn: Option<String>,
    pub reason: Option<String>,
}

/// What a verdict is about: the match, and the exact transcript.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct VerdictKey {
    pub game: String,
    pub match_id: String,
    pub plies: usize,
    /// `transcript::transcript_digest` over the same plies, so two transcripts of equal length are still distinct.
    ///
    /// It also carries the **mode**, which is why there is no separate field for it: the digest is over the exact
    /// payload the referee is given, and that payload's version and variant bytes are the mode. Two transcripts of the
    /// same plies under different rules therefore have different digests, so a Classic verdict can never be served for
    /// an Anti game — a field beside the digest could only agree with it or contradict it.
    pub digest: [u8; 32],
}

#[derive(Default)]
pub struct VerdictCache {
    entries: Mutex<HashMap<VerdictKey, TranscriptVerdict>>,
}

impl VerdictCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, key: &VerdictKey) -> Option<TranscriptVerdict> {
        // A poisoned lock is a bug in another thread, not a reason to refuse a read: the cache is derived data, so
        // falling back to a miss is always correct.
        self.entries.lock().ok()?.get(key).cloned()
    }

    pub fn put(&self, key: VerdictKey, verdict: TranscriptVerdict) {
        let Ok(mut entries) = self.entries.lock() else {
            return;
        };
        if entries.len() >= VERDICT_CACHE_CAPACITY {
            // Every entry is a pure function of its key: dropping them all costs replays, never answers.
            entries.clear();
        }
        entries.insert(key, verdict);
    }

    /// How many transcripts are remembered. For tests and for an operator who wants to know it is bounded.
    pub fn len(&self) -> usize {
        self.entries.lock().map(|entries| entries.len()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(plies: usize, digest: u8) -> VerdictKey {
        VerdictKey {
            game: "chess".into(),
            match_id: "match-000000000001".into(),
            plies,
            digest: [digest; 32],
        }
    }

    fn verdict(outcome: &str) -> TranscriptVerdict {
        TranscriptVerdict {
            verified: true,
            outcome: Some(outcome.into()),
            turn: Some("white".into()),
            reason: None,
        }
    }

    #[test]
    fn a_transcript_that_was_answered_is_answered_again() {
        let cache = VerdictCache::new();
        assert!(cache.is_empty());
        cache.put(key(2, 0x11), verdict("ongoing"));
        assert_eq!(cache.get(&key(2, 0x11)), Some(verdict("ongoing")));
        assert_eq!(cache.get(&key(2, 0x22)), None, "a different transcript is a different question");
    }

    /// A grown transcript is a miss even at the same match: the plies changed, so the answer changed.
    #[test]
    fn a_grown_transcript_is_not_served_from_the_shorter_one() {
        let cache = VerdictCache::new();
        cache.put(key(2, 0x11), verdict("ongoing"));
        cache.put(key(3, 0x33), verdict("draw"));
        assert_eq!(cache.get(&key(2, 0x11)).unwrap().outcome.as_deref(), Some("ongoing"));
        assert_eq!(cache.get(&key(3, 0x33)).unwrap().outcome.as_deref(), Some("draw"));
        assert_eq!(cache.len(), 2, "both remain: they are different keys, not a replacement");
    }

    /// An unverified verdict is remembered too - it is the referee's answer like any other - and it carries no state.
    #[test]
    fn an_unverified_verdict_is_kept_without_a_state() {
        let cache = VerdictCache::new();
        cache.put(
            key(4, 0x44),
            TranscriptVerdict {
                verified: false,
                outcome: None,
                turn: None,
                reason: Some("wrong_mover_at_ply_3".into()),
            },
        );
        let answer = cache.get(&key(4, 0x44)).expect("remembered");
        assert!(!answer.verified);
        assert_eq!(answer.outcome, None);
        assert_eq!(answer.turn, None);
        assert_eq!(answer.reason.as_deref(), Some("wrong_mover_at_ply_3"));
    }

    #[test]
    fn the_cache_is_bounded_and_a_cleared_cache_answers_nothing() {
        let cache = VerdictCache::new();
        for index in 0..VERDICT_CACHE_CAPACITY {
            cache.put(key(index, 0x55), verdict("ongoing"));
        }
        assert_eq!(cache.len(), VERDICT_CACHE_CAPACITY);
        // The next put clears instead of choosing a victim: every entry is equally derivable.
        cache.put(key(VERDICT_CACHE_CAPACITY, 0x66), verdict("draw"));
        assert_eq!(cache.len(), 1, "cleared, then the new answer");
        assert_eq!(cache.get(&key(0, 0x55)), None);
        assert_eq!(cache.get(&key(VERDICT_CACHE_CAPACITY, 0x66)).unwrap().outcome.as_deref(), Some("draw"));
    }
}
