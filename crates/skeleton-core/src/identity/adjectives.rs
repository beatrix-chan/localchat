//! Curated adjectives for generated display names.
//!
//! Every entry is a friendly, inclusive word made of lowercase ASCII letters.
//! The list stays sorted and free of duplicates so membership checks can use
//! binary search; compile-time assertions in `name.rs` enforce both rules.
//! Words that describe appearance, ability, health, or identity are excluded.

/// Adjectives used as the first segment of a generated display name.
pub const ADJECTIVES: &[&str] = &[
    "bold", "brave", "breezy", "bright", "bubbly", "calm", "candid", "cheerful", "clever",
    "cosmic", "cozy", "curious", "daring", "eager", "fearless", "friendly", "frosty", "gentle",
    "gleeful", "golden", "graceful", "happy", "hardy", "honest", "hopeful", "humble", "jolly",
    "keen", "kind", "lively", "loyal", "lucky", "lunar", "mellow", "merry", "misty", "nimble",
    "noble", "patient", "peppy", "playful", "plucky", "polite", "quick", "quiet", "radiant",
    "serene", "sincere", "sparkly", "spry", "steady", "stellar", "sunny", "swift", "tidy",
    "trusty", "upbeat", "valiant", "vivid", "warm", "wise", "witty", "zesty", "zippy",
];
