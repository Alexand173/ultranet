//! The games service: checks answers, records receipts, pays rewards, and anchors each game's day.
//!
//! Two games share it — UltraGrid (answers are replayed and verified) and Ultra Chess (results are
//! reported by the phone and cannot be verified; the receipts say so). See
//! `docs/GAMES_RULES_AND_PAYOUTS.md` for the rules and why each exists.

pub mod adapter;
pub mod adapters;
pub mod anchor;
pub mod api;
pub mod auth;
pub mod catalog;
pub mod checkpoint;
pub mod chain;
pub mod cors;
pub mod evidence_dependencies;
pub mod fence;
pub mod hosting;
pub mod config;
pub mod identity;
pub mod ownership;
pub mod peer;
pub mod peer_usage;
pub mod pool_payouts;
pub mod pools;
pub mod records;
pub mod records_api;
pub mod records_config;
pub mod records_v1;
pub mod registry;
pub mod registry_anchor;
pub mod roots;
pub mod rules;
pub mod runner;
pub mod service;
pub mod shadow;
pub mod store;
pub mod usage;
pub mod verifier;

#[cfg(test)]
mod testkit;
#[cfg(test)]
mod tests;
