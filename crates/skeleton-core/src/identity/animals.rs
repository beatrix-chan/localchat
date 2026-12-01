//! Curated animals for generated display names.
//!
//! Every entry is a common animal name made of lowercase ASCII letters. The
//! list stays sorted and free of duplicates so membership checks can use
//! binary search; compile-time assertions in `name.rs` enforce both rules.
//! Animal names that are commonly used as insults or slurs are excluded.

/// Animals used as the second segment of a generated display name.
pub const ANIMALS: &[&str] = &[
    "alpaca", "badger", "bison", "capybara", "cheetah", "chipmunk", "crane", "dolphin", "eagle",
    "egret", "falcon", "finch", "fox", "gazelle", "gecko", "hedgehog", "heron", "ibis", "iguana",
    "jaguar", "kestrel", "koala", "lemur", "leopard", "llama", "lynx", "magpie", "manatee",
    "marmot", "meerkat", "moose", "narwhal", "ocelot", "octopus", "orca", "osprey", "otter", "owl",
    "panda", "pangolin", "parrot", "pelican", "penguin", "puffin", "quail", "quokka", "rabbit",
    "raccoon", "raven", "robin", "seal", "sparrow", "starling", "stork", "swan", "tapir", "tiger",
    "toucan", "turtle", "walrus", "wombat", "wren", "yak", "zebra",
];
