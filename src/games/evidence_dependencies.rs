//! Every reference the schema holds to an evidence row, and which of them can block a deletion.
//!
//! Stage 6's deletion guard answers "is there a payout dependency?" (check 12) from an explicit list of
//! queries. That answer is only true while the list covers every reference the schema actually carries, so a
//! later migration could add `payouts.evidence_id` and leave the guard answering "no dependency" about a
//! payout that depends on the very row it is about to delete. This module makes that impossible to do
//! silently: the references are **discovered from the migrated schema**, every discovered reference must be
//! **classified**, and the classification is where a reference either names the guard check and query that
//! decides it or states why it is provenance rather than a dependency.
//!
//! What this module is not: it is not the guard. It evaluates nothing, blocks nothing and deletes nothing. It
//! holds the coverage manifest the guard will read and the assertions that keep the manifest honest.
//!
//! Two things are deliberately outside discovery, because they are identities rather than references:
//!
//! * `wins.id` — the evidence id *is* that column. There is no pointer to itself to follow;
//! * the tombstone's and the binding's own keys are discovered, and classified as provenance: they are the
//!   records a deletion must preserve, not consumers of the payload.
//!
//! The approved policy behind check 12 is "no link ⇒ no dependency": a hypothetical payout is not a
//! dependency, and this module never invents one. What it prevents is a *real* link arriving unnoticed.

use rusqlite::Connection;

use super::store::{GamesStore, StoreError};

/// The guard check that decides whether a live payout or other money-side dependency blocks a deletion.
pub const CHECK_PAYOUT_DEPENDENCY: &str = "check 12";
/// The guard check that decides whether an open dispute blocks a deletion.
pub const CHECK_DISPUTE: &str = "check 11";
/// The guard check that decides whether an active retention hold blocks a deletion.
pub const CHECK_HOLD: &str = "check 14";

/// How one reference to an evidence row relates to that row's deletion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReferenceKind {
    /// The evidence's own identity or provenance. It must survive a deletion, and it can never be a reason to
    /// refuse one: the table records what the evidence *is*, not what depends on it.
    Provenance {
        /// Why this is provenance and not a dependency. Read by a human during review, and by the next person
        /// who wonders whether they can add a dependency here and stay silent about it.
        why: &'static str,
    },
    /// A live consumer of the evidence. Deleting the row while this holds a reference must be refused, and
    /// `check` names the guard check that refuses it while `query` is the statement that decides.
    Blocks {
        check: &'static str,
        query: &'static str,
    },
}

/// One table and column that carries a reference to an evidence row, with its classification.
#[derive(Clone, Copy, Debug)]
pub struct ClassifiedReference {
    pub table: &'static str,
    pub column: &'static str,
    pub kind: ReferenceKind,
}

/// The explicit classification of every reference the schema has, or will have. Adding a table with an
/// `evidence_id` column without adding it here fails
/// `every_evidence_reference_in_the_migrated_schema_is_classified`.
///
/// The Stage 6 entries were classified before those tables existed, on purpose: the moment they arrived the
/// discovery would find them, and an unclassified reference is a failure rather than a warning. They arrived
/// in migrations 18 (`evidence`) and 19 (`verified_state`), and the manifest needed no change to absorb them
/// beyond the names — which is the property it was written for.
///
/// A reference this manifest does not know is **not** treated as "no dependency" by the guard: the guard asks
/// the unclassified table itself whether it holds a row for the evidence being deleted, and blocks if it does.
/// This list is therefore the fast, reviewed path; the probe is the fail-closed one.
pub const CLASSIFIED_REFERENCES: &[ClassifiedReference] = &[
    ClassifiedReference {
        table: "checkpoint_membership",
        column: "evidence_id",
        kind: ReferenceKind::Provenance {
            why: "Stage 4's exact membership key: where this evidence sits in a sealed checkpoint. It is the \
                  evidence's own identity record and must survive a deletion; nothing here consumes a payload.",
        },
    },
    ClassifiedReference {
        table: "checkpoints",
        column: "first_evidence_id",
        kind: ReferenceKind::Provenance {
            why: "Lower bound of a sealed range, kept for humans. Membership, not a bound, decides what a \
                  checkpoint covers (Stage 4 finding A2-2), so a bound can neither authorise nor block a \
                  deletion.",
        },
    },
    ClassifiedReference {
        table: "checkpoints",
        column: "last_evidence_id",
        kind: ReferenceKind::Provenance {
            why: "Upper bound of a sealed range, for the same reason as the lower bound: informational, and \
                  never a title to delete by.",
        },
    },
    ClassifiedReference {
        table: "game_pool_credits",
        column: "evidence_id",
        kind: ReferenceKind::Blocks {
            check: CHECK_PAYOUT_DEPENDENCY,
            query: "SELECT 1 FROM game_pool_credits c WHERE c.evidence_id = ?1 \
                    AND (c.state = 'reserved' \
                         OR EXISTS (SELECT 1 FROM game_pool_payouts p WHERE p.kind = 'reward' \
                                    AND p.ref_id = c.credit_id \
                                    AND p.state IN ('queued','signed','submitted')))",
        },
    },
    ClassifiedReference {
        table: "game_pool_payouts",
        column: "evidence_id",
        kind: ReferenceKind::Provenance {
            why: "The payout's own copy of the link, written by copying its credit's and never by a caller. It is \
                  provenance rather than a second dependency on purpose: the credit is the obligation, and check \
                  12 evaluates it there. Classifying the payout as blocking too would report one dependency \
                  twice and make the operator's list read like two.",
        },
    },
    ClassifiedReference {
        table: "evidence",
        column: "evidence_id",
        kind: ReferenceKind::Provenance {
            why: "The per-row verification binding itself (Stage 6, migration 18): the audit record that says \
                  which module judged this row, on which transcript, and when. It is what makes a re-supplied \
                  transcript answerable after the payload is gone, so a deletion must preserve it and it can \
                  never be a reason to refuse one.",
        },
    },
    ClassifiedReference {
        table: "verified_state",
        column: "evidence_id",
        kind: ReferenceKind::Provenance {
            why: "The lifecycle record and, once the payload is deleted, its tombstone (Stage 6, migration 19) \
                  — including the permanent replay key that stops a deleted result being re-ingested. It is \
                  the evidence's own state, written by the same lifecycle that deletes, and it must outlive \
                  the payload. The checks it decides are still evaluated by the guard, just not as a \
                  reference: an open dispute is its `open_dispute` column (check 11) and an active hold is its \
                  `hold` column (check 14), so they are facts about this row rather than tables pointing at \
                  it.",
        },
    },
];

/// The reference map entry for `table`.`column`, if the manifest knows it.
pub fn classification(table: &str, column: &str) -> Option<ReferenceKind> {
    CLASSIFIED_REFERENCES
        .iter()
        .find(|reference| reference.table == table && reference.column == column)
        .map(|reference| reference.kind)
}

/// Every reference that depends on money, and therefore on check 12. Empty today, by the approved policy:
/// the schema holds no link from a payout to an evidence row, and none is invented here.
pub fn payout_dependency_queries() -> impl Iterator<Item = &'static ClassifiedReference> {
    CLASSIFIED_REFERENCES.iter().filter(|reference| {
        matches!(reference.kind, ReferenceKind::Blocks { check, .. } if check == CHECK_PAYOUT_DEPENDENCY)
    })
}

/// Every `(table, column)` in the live database that references an evidence row, read from the schema itself.
///
/// The migrated schema is the input, including every additive step: a table added by a later migration is
/// discovered exactly like a first-day table, which is the property this whole module rests on.
pub fn discover(conn: &Connection) -> Result<Vec<(String, String)>, StoreError> {
    let mut tables = conn.prepare(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
    )?;
    let names: Vec<String> = tables
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<String>, _>>()?;

    let mut found = Vec::new();
    for table in names {
        // Identifiers are ours, but quoting stays conservative so a table name can never bend the statement.
        let quoted = table.replace('"', "\"\"");
        let mut columns = conn.prepare(&format!("PRAGMA table_info(\"{quoted}\")"))?;
        let fields: Vec<String> = columns
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<Result<Vec<String>, _>>()?;
        for column in fields {
            if references_evidence(&column) {
                found.push((table.clone(), column));
            }
        }
    }
    Ok(found)
}

/// Every discovered reference that the manifest does not classify, as `table.column`.
///
/// A non-empty answer is a defect in the manifest, not in the database: a new reference arrived without a
/// decision about whether it can block a deletion.
pub fn uncovered(conn: &Connection) -> Result<Vec<String>, StoreError> {
    let mut missing: Vec<String> = discover(conn)?
        .into_iter()
        .filter(|(table, column)| classification(table, column).is_none())
        .map(|(table, column)| format!("{table}.{column}"))
        .collect();
    missing.sort();
    Ok(missing)
}

/// `evidence_id` and `win_id`, bare or as a suffix. Both names have been used for this foreign key, so both
/// are discovered; a new one is a decision to make here rather than a column to slip past the guard.
fn references_evidence(column: &str) -> bool {
    column == "evidence_id"
        || column.ends_with("_evidence_id")
        || column == "win_id"
        || column.ends_with("_win_id")
}

impl GamesStore {
    /// Every evidence reference in this store's migrated schema.
    pub fn evidence_references(&self) -> Result<Vec<(String, String)>, StoreError> {
        let guard = self.lock()?;
        discover(&guard)
    }

    /// Every evidence reference this store's schema carries that the coverage manifest does not classify.
    pub fn uncovered_evidence_references(&self) -> Result<Vec<String>, StoreError> {
        let guard = self.lock()?;
        uncovered(&guard)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn store() -> GamesStore {
        GamesStore::open(Path::new(":memory:")).unwrap()
    }

    #[test]
    fn every_evidence_reference_in_the_migrated_schema_is_classified() {
        let store = store();
        let references = store.evidence_references().unwrap();

        // The step-12 tables must be visible, or the discovery silently reads a schema that predates them and
        // passes for the wrong reason.
        assert!(
            references
                .iter()
                .any(|(table, column)| table == "checkpoint_membership" && column == "evidence_id"),
            "the discovery did not see checkpoint_membership.evidence_id: {references:?}"
        );
        assert!(
            references
                .iter()
                .any(|(table, column)| table == "checkpoints" && column == "first_evidence_id"),
            "the discovery did not see checkpoints.first_evidence_id: {references:?}"
        );
        assert_eq!(
            store.uncovered_evidence_references().unwrap(),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_new_evidence_id_column_is_reported_by_name() {
        let store = store();
        store
            .lock()
            .unwrap()
            .execute(
                "CREATE TABLE synthetic_payouts (payout_id INTEGER PRIMARY KEY, evidence_id INTEGER NOT NULL)",
                [],
            )
            .unwrap();
        assert_eq!(
            store.uncovered_evidence_references().unwrap(),
            vec!["synthetic_payouts.evidence_id".to_string()]
        );
    }

    #[test]
    fn the_win_id_spelling_is_discovered_too() {
        let store = store();
        store
            .lock()
            .unwrap()
            .execute(
                "CREATE TABLE synthetic_outcomes (win_id INTEGER NOT NULL)",
                [],
            )
            .unwrap();
        assert_eq!(
            store.uncovered_evidence_references().unwrap(),
            vec!["synthetic_outcomes.win_id".to_string()]
        );
    }

    #[test]
    fn the_money_side_reference_is_the_one_check_12_covers() {
        // Stage 3 added the link, so the approved policy is no longer "no link ⇒ no dependency": it is now
        // "every link that exists is covered". The count is asserted rather than assumed, so a second money-side
        // reference cannot arrive unnoticed.
        let store = store();
        let blocking: Vec<String> = store
            .evidence_references()
            .unwrap()
            .into_iter()
            .filter(|(table, column)| {
                matches!(
                    classification(table, column),
                    Some(ReferenceKind::Blocks { check, .. }) if check == CHECK_PAYOUT_DEPENDENCY
                )
            })
            .map(|(table, column)| format!("{table}.{column}"))
            .collect();
        assert_eq!(blocking, vec!["game_pool_credits.evidence_id".to_string()]);
        assert_eq!(payout_dependency_queries().count(), 1);
        let query = payout_dependency_queries().next().unwrap();
        assert!(matches!(query.kind, ReferenceKind::Blocks { query, .. } if query.contains("game_pool_payouts")));
    }

    #[test]
    fn every_blocking_reference_names_a_guard_check_and_a_parameterised_query() {
        for reference in CLASSIFIED_REFERENCES {
            if let ReferenceKind::Blocks { check, query } = reference.kind {
                assert!(
                    !check.is_empty(),
                    "{}.{} names no guard check",
                    reference.table,
                    reference.column
                );
                assert!(
                    !query.is_empty(),
                    "{}.{} names no query",
                    reference.table,
                    reference.column
                );
                assert!(
                    query.contains("?1"),
                    "{}.{} must be parameterised by the evidence id, not by a literal",
                    reference.table,
                    reference.column
                );
            }
        }
    }

    #[test]
    fn every_classification_names_a_table_a_column_and_a_reason() {
        for reference in CLASSIFIED_REFERENCES {
            assert!(!reference.table.is_empty());
            assert!(!reference.column.is_empty());
            if let ReferenceKind::Provenance { why } = reference.kind {
                assert!(
                    !why.trim().is_empty(),
                    "{}.{} is excluded from the dependency checks without a reason",
                    reference.table,
                    reference.column
                );
            }
        }
    }
}
