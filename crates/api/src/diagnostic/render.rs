//! Diagnostics from findings: places, message and detail.

use std::sync::Arc;

use analysis::Finding;

use crate::diagnostic::fixes::FixContext;
use crate::diagnostic::locate::Locator;
use crate::diagnostic::{Diagnostic, Origin, Severity, telling};

/// The diagnostic of `finding` with severity `severity`.
pub(crate) fn diagnostic(
    finding: &Arc<Finding>,
    severity: Severity,
    locator: &Locator<'_>,
    cx: &FixContext<'_>,
) -> Diagnostic {
    let (message, detail) = telling::words(finding, cx);
    let locations: Vec<_> = finding
        .targets
        .iter()
        .flat_map(|t| locator.all(t))
        .collect();
    Diagnostic {
        id: format!("{:016x}", finding.id().0),
        rule: finding.rule,
        severity,
        locations,
        message,
        detail,
        related: finding.related.iter().map(|t| locator.locate(t)).collect(),
        fixes: Vec::new(),
        suppressible: false,
        origin: Origin::Finding(Arc::clone(finding)),
    }
}

/// `true` for a finding that has a place: a finding without targets is not shown.
pub(crate) fn shown(finding: &Finding) -> bool {
    !finding.targets.is_empty()
}
