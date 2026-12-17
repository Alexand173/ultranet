//! How the catalog's audit history is shown to an operator.
//!
//! The store returns [`AuditEntry`] values; this module turns them into the lines `ultranet-games
//! catalog-history` prints, and into the one comparison that matters for Grid: the identity this binary
//! carries against the identity the row holds.
//!
//! Nothing here opens a database, decides a reward or holds a key. Keeping the rendering out of the binary is
//! what makes it testable without spawning a process, which is the only reason this module exists.

use super::catalog::{AuditEntry, ACTION_NATIVE_ENGINE_REFRESH};

/// One entry as one line: sequence, UTC time, action, who wrote it, and the detail as the store recorded it.
///
/// The detail is printed as it is held. For most actions that is prose; for `native-engine-refreshed` it is the
/// two-hash JSON that [`refresh_detail`] also decodes, and both are shown so nothing is hidden by the decoding.
pub fn audit_line(entry: &AuditEntry) -> String {
    format!(
        "{:>5}  {}  {:<26}  {}  {}",
        entry.seq,
        iso8601(entry.at),
        entry.action,
        entry.actor,
        entry.detail
    )
}

/// The two identities a refresh moved between, when the row is one this service wrote.
///
/// Anything else answers `None`, and the caller prints the detail as recorded: an audit reader must not fail
/// because a row came from an older build with a different shape.
pub fn refresh_detail(entry: &AuditEntry) -> Option<(String, String)> {
    if entry.action != ACTION_NATIVE_ENGINE_REFRESH {
        return None;
    }
    let detail: serde_json::Value = serde_json::from_str(&entry.detail).ok()?;
    let from = detail.get("from")?.as_str()?.to_string();
    let to = detail.get("to")?.as_str()?.to_string();
    Some((from, to))
}

/// What this binary would write for Grid, and whether the stored row already says it.
///
/// The stored identity is the one `reserve_in` compares against, so a difference means the running service has
/// not started this binary yet — or started a different one. Saying which is the operator's job; saying
/// `MATCH` or `DIFFERS` is this module's.
pub fn identity_block(revision: u32, binary_ref: &str, stored: Option<&str>) -> Vec<String> {
    let mut lines = vec![format!(
        "this binary: GRID_ENGINE_REVISION={revision} ref={binary_ref}"
    )];
    match stored {
        Some(stored) if stored == binary_ref => {
            lines.push(format!("stored row:  ref={stored} (MATCH)"));
        }
        Some(stored) => lines.push(format!(
            "stored row:  ref={stored} (DIFFERS: reservations compare against the stored identity until this \
             binary starts and records the move)"
        )),
        None => lines.push(
            "stored row:  none (the service has not written Grid's catalog row yet)".to_string(),
        ),
    }
    lines
}

/// A Unix timestamp as UTC ISO-8601, because an audit is read across machines and none of them agree on local
/// time. Whole seconds; no fractional part, since the store has none.
pub fn iso8601(unix: u64) -> String {
    let days = (unix / 86_400) as i64;
    let seconds = (unix % 86_400) as u32;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        seconds / 3_600,
        (seconds % 3_600) / 60,
        seconds % 60
    )
}

/// Days since 1970-01-01 to a civil date, by Howard Hinnant's `civil_from_days`.
///
/// Written out rather than pulled in: the crate already depends on enough, and this is nine lines of integer
/// arithmetic with a test on both sides of the epoch.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let shifted = days + 719_468;
    let era = if shifted >= 0 { shifted } else { shifted - 146_096 } / 146_097;
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_prime + 2) / 5 + 1) as u32;
    let month = if month_prime < 10 { month_prime + 3 } else { month_prime - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(seq: u64, action: &str, detail: &str) -> AuditEntry {
        AuditEntry {
            seq,
            game_id: "7a358592d71c98b2d4682f4fda79ebbe".to_string(),
            at: 1_794_800_000,
            actor: "a".repeat(64),
            action: action.to_string(),
            chain_owner: "0".repeat(64),
            detail: detail.to_string(),
        }
    }

    #[test]
    fn a_line_carries_the_sequence_the_time_and_the_action() {
        let line = audit_line(&entry(
            7,
            ACTION_NATIVE_ENGINE_REFRESH,
            r#"{"from":"c1","to":"c2"}"#,
        ));
        assert!(line.trim_start().starts_with('7'), "{line}");
        assert!(line.contains("2026-11-16T03:33:20Z"), "{line}");
        assert!(line.contains(ACTION_NATIVE_ENGINE_REFRESH), "{line}");
        assert!(line.contains(&"a".repeat(64)), "the actor is printed whole: it is how a writer is identified");
        assert!(line.contains(r#""from":"c1""#), "the recorded detail is not replaced by the decoding");
    }

    #[test]
    fn a_refresh_entry_decodes_from_and_to() {
        let (from, to) = refresh_detail(&entry(
            1,
            ACTION_NATIVE_ENGINE_REFRESH,
            r#"{"from":"c1","to":"c2"}"#,
        ))
        .expect("a refresh row decodes");
        assert_eq!((from.as_str(), to.as_str()), ("c1", "c2"));
    }

    #[test]
    fn a_detail_that_is_not_a_refresh_is_left_as_it_was_recorded() {
        // Neither of these may panic, and neither is silently read as a refresh.
        assert_eq!(refresh_detail(&entry(1, "registered", r#"{"from":"c1","to":"c2"}"#)), None);
        assert_eq!(refresh_detail(&entry(2, ACTION_NATIVE_ENGINE_REFRESH, "")), None);
        assert_eq!(
            refresh_detail(&entry(3, ACTION_NATIVE_ENGINE_REFRESH, r#"{"from":"c1"}"#)),
            None
        );
        assert_eq!(
            refresh_detail(&entry(4, ACTION_NATIVE_ENGINE_REFRESH, "not json at all")),
            None
        );
    }

    #[test]
    fn timestamps_are_utc_and_iso_8601() {
        assert_eq!(iso8601(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso8601(1), "1970-01-01T00:00:01Z");
        // A leap day, so the arithmetic is exercised where a naive month table would be wrong.
        assert_eq!(iso8601(1_709_164_800), "2024-02-29T00:00:00Z");
        // The constant the store's own tests use, so the two agree about what day it is.
        assert_eq!(iso8601(1_794_800_000), "2026-11-16T03:33:20Z");
    }

    #[test]
    fn the_identity_block_says_match_differs_or_absent() {
        let matches = identity_block(1, "ref", Some("ref"));
        assert!(matches[0].contains("GRID_ENGINE_REVISION=1"));
        assert!(matches[1].contains("MATCH"));

        let differs = identity_block(2, "new", Some("old"));
        assert!(differs[0].contains("GRID_ENGINE_REVISION=2"));
        assert!(differs[1].contains("DIFFERS") && differs[1].contains("old"));

        let absent = identity_block(1, "ref", None);
        assert!(absent[1].contains("none"));
    }
}
