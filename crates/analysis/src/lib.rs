//! Incremental model-level findings; `api` adds diagnostic locations and messages.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

// Rebuilds this crate when another checkout built into the same `target/` (`.cargo/config.toml`).
const _: &str = env!("NOESIS_CHECKOUT");

pub mod context;
pub mod engine;
mod example;
pub mod finding;
pub mod index;
pub mod names;
pub mod rule;
mod rules;

pub use context::{Context, Import};
pub use engine::{Analysis, Changes, Delta, Hooks, Phase, Wanted};
pub use example::{Example, example};
pub use finding::{Finding, FindingId, FindingKind, HeaderPart, Target};
pub use rule::{Group, RULES, RuleInfo, Severity, ids, rule_info};

/// What [`Analysis::parts`] calls for each part: its name and a function that copies it.
#[doc(hidden)]
pub type PartProbe<'p> = dyn FnMut(&'static str, &dyn Fn() -> Box<dyn std::any::Any>) + 'p;
