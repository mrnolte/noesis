//! What the rules say about themselves: messages by rule id, as [`analysis::RULES`] lists the rules without words.

use std::collections::HashMap;
use std::sync::LazyLock;

use analysis::{RULES, RuleInfo};

use crate::message::{Message, msg};

/// The id of the title of `rule`; the description and the reason follow it.
fn id(rule: &str) -> String {
    format!("rule-{}", rule.replace('.', "-"))
}

/// A short title.
pub(crate) fn title(rule: &str) -> Message {
    Message::new(id(rule), [])
}

/// What the rule finds.
pub(crate) fn description(rule: &str) -> Message {
    Message::new(format!("{}-description", id(rule)), [])
}

/// Why a finding of the rule is a problem, or what it finds where its words give no reason; with its pitfall.
pub(crate) fn reason(rule: &str) -> Option<Message> {
    // Kept: a project may have thousands of findings of one rule.
    static REASONS: LazyLock<HashMap<&'static str, Message>> =
        LazyLock::new(|| RULES.iter().map(|rule| (rule.id, make(rule))).collect());
    REASONS.get(rule).cloned()
}

fn make(rule: &RuleInfo) -> Message {
    let why = if rule.reason {
        Message::new(format!("{}-why", id(rule.id)), [])
    } else {
        description(rule.id)
    };
    match rule.pitfall {
        Some(pitfall) => msg!(
            "detail-pitfall",
            why = message(why),
            pitfall = text(pitfall)
        ),
        None => why,
    }
}
