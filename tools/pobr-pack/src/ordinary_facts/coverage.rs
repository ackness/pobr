//! Strict/forward decisions for per-entity content gaps, and the coverage report.
//!
//! `--mode strict` (the default) keeps today's behaviour: a converter fails at its
//! first content gap with its existing error string. `--mode forward` records the
//! same gap as an [`Issue`] and lets the converter carry on with the forward action
//! the issue names, so one run reports every gap (`docs/ordinary-coverage.md`).
//!
//! A converter routes only enumerated per-entity content decisions through
//! [`Coverage::decide`], at the exact program point that returns the error today:
//!
//! ```text
//! // before: return Err(message);
//! coverage.decide(Issue::new(KIND, entity, Action::Quarantined, message))?;
//! // forward only from here: omit the entity, keep the legacy entry, ...
//! ```
//!
//! Integrity errors (pins, envelopes, column contracts, duplicate keys, dangling
//! foreign keys) never go through `Coverage`; they fail in both modes. Forward mode
//! is never implemented by catching a converter's `Err(String)`.
//!
//! Frozen interface (domain PRs build on it; change it only together with the
//! release aggregator and `docs/ordinary-coverage.md`):
//! - [`Issue`]: `domain` (the domain label, stamped by `Coverage`; it equals the
//!   `--ordinary-domain` value for every converter that takes `Coverage`),
//!   `kind` (stable kebab-case name of the decision site), `entity` (the stable
//!   business identity a policy entry would key on, never a bare physical row),
//!   `action` ([`Action`]), `message` (exactly the strict error string) and
//!   optional `observed` (a free-form JSON object with sorted keys holding the
//!   values needed to write the policy entry, for example `definition_sha256` or
//!   `candidate_lines`; omitted when empty).
//! - [`Coverage::summary`]: sorted JSON coverage summary (`format`, `counts`, `issues`).

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::{Value, json};

/// Format tag of the forward coverage summary.
pub const FORMAT: &str = "pobr-adapter-coverage/v1";

/// How a converter treats a per-entity content gap (`--mode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AdapterMode {
    /// Fail at the first gap with today's error string.
    Strict,
    /// Record every gap as an issue and continue.
    Forward,
}

/// What forward mode did with the entity an issue names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Action {
    /// The entity is omitted from the output.
    Quarantined,
    /// The entity is emitted, but some of its fields are not owned.
    EmittedWithGap,
    /// Informational only; the output is unaffected.
    Listed,
}

impl Action {
    pub const ALL: [Self; 3] = [Self::Quarantined, Self::EmittedWithGap, Self::Listed];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Quarantined => "quarantined",
            Self::EmittedWithGap => "emitted-with-gap",
            Self::Listed => "listed",
        }
    }
}

/// One per-entity content gap. `domain` is stamped by [`Coverage`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Issue {
    domain: &'static str,
    kind: &'static str,
    entity: String,
    action: Action,
    message: String,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    observed: BTreeMap<String, Value>,
}

impl Issue {
    /// `message` must be exactly the error string strict mode returns at this site.
    pub(crate) fn new(
        kind: &'static str,
        entity: impl Into<String>,
        action: Action,
        message: impl Into<String>,
    ) -> Self {
        Self {
            domain: "",
            kind,
            entity: entity.into(),
            action,
            message: message.into(),
            observed: BTreeMap::new(),
        }
    }

    /// Adds one observed value needed to write the policy entry that closes the issue
    /// (a hash, a list of candidate lines, a field list, ...). Free-form JSON.
    pub(crate) fn observed(mut self, field: impl Into<String>, value: impl Into<Value>) -> Self {
        self.observed.insert(field.into(), value.into());
        self
    }

    pub fn domain(&self) -> &'static str {
        self.domain
    }

    pub fn kind(&self) -> &'static str {
        self.kind
    }

    pub fn entity(&self) -> &str {
        &self.entity
    }

    pub fn action(&self) -> Action {
        self.action
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    pub fn observed_fields(&self) -> &BTreeMap<String, Value> {
        &self.observed
    }

    /// Sort key: plain string order, so another tool can reproduce it.
    fn key(&self) -> [&str; 5] {
        [
            self.domain,
            self.kind,
            &self.entity,
            self.action.name(),
            &self.message,
        ]
    }
}

/// Per-run decision point and issue collector for one domain.
pub(crate) struct Coverage {
    mode: AdapterMode,
    domain: &'static str,
    issues: Vec<Issue>,
}

impl Coverage {
    /// `domain` is the domain label, stamped on every issue.
    pub(crate) fn new(mode: AdapterMode, domain: &'static str) -> Self {
        Self {
            mode,
            domain,
            issues: Vec::new(),
        }
    }

    /// A content gap that fails today. Strict: `Err(issue.message)`, the unchanged
    /// error at the unchanged program point. Forward: records the issue, `Ok(())`.
    pub(crate) fn decide(&mut self, issue: Issue) -> Result<(), String> {
        match self.mode {
            AdapterMode::Strict => Err(issue.message),
            AdapterMode::Forward => {
                self.record(issue);
                Ok(())
            }
        }
    }

    /// A gap that does not fail today (for example a new entity that is only
    /// counted). Strict: ignored. Forward: recorded.
    pub(crate) fn note(&mut self, issue: Issue) {
        if self.mode == AdapterMode::Forward {
            self.record(issue);
        }
    }

    /// Number of recorded forward-mode issues (`0` in strict mode).
    #[cfg(test)]
    pub(crate) fn issue_count(&self) -> usize {
        self.issues.len()
    }

    /// Consume the collector and return its recorded forward-mode issues.
    pub(crate) fn into_issues(self) -> Vec<Issue> {
        self.issues
    }

    /// Append already-stamped issues from another domain's collector.
    pub(crate) fn extend_issues(&mut self, issues: Vec<Issue>) {
        self.issues.extend(issues);
    }

    /// Per-domain counts of recorded issues (only domains with >0 issues).
    pub(crate) fn counts_by_domain(&self) -> BTreeMap<String, usize> {
        let mut by_domain = BTreeMap::new();
        for issue in &self.issues {
            *by_domain.entry(issue.domain.to_owned()).or_insert(0) += 1;
        }
        by_domain
    }

    fn record(&mut self, mut issue: Issue) {
        issue.domain = self.domain;
        self.issues.push(issue);
    }

    /// Sort recorded issues canonically and serialize the structured coverage summary
    /// (`format`, `mode`, `total_issues`, `by_domain`, `counts`, `issues`).
    pub(crate) fn summary(&mut self) -> Value {
        self.issues.sort_by(|a, b| a.key().cmp(&b.key()));
        let mode_name = match self.mode {
            AdapterMode::Strict => "strict",
            AdapterMode::Forward => "forward",
        };
        let counts: BTreeMap<_, _> = Action::ALL
            .into_iter()
            .map(|action| {
                let n = self.issues.iter().filter(|i| i.action == action).count();
                (action.name(), n)
            })
            .collect();
        json!({
            "format": FORMAT,
            "mode": mode_name,
            "total_issues": self.issues.len(),
            "by_domain": self.counts_by_domain(),
            "counts": counts,
            "issues": self.issues,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forward_summary_sorts_and_preserves_per_domain_and_issue_details() {
        let mut cov = Coverage::new(AdapterMode::Forward, "socketables");
        cov.decide(
            Issue::new(
                "z-kind",
                "EntityB",
                Action::Quarantined,
                "quarantined entity B",
            )
            .observed("hash", "deadbeef"),
        )
        .unwrap();
        cov.note(Issue::new("a-kind", "EntityA", Action::Listed, "listed A"));
        cov.decide(Issue::new(
            "m-kind",
            "EntityC",
            Action::EmittedWithGap,
            "gap C",
        ))
        .unwrap();

        assert_eq!(cov.issue_count(), 3);
        let report = cov.summary();
        assert_eq!(report["format"], FORMAT);
        assert_eq!(report["mode"], "forward");
        assert_eq!(report["total_issues"], 3);
        assert_eq!(report["by_domain"]["socketables"], 3);
        assert_eq!(report["counts"]["listed"], 1);
        assert_eq!(report["counts"]["emitted-with-gap"], 1);
        assert_eq!(report["counts"]["quarantined"], 1);
        let issues = report["issues"].as_array().unwrap();
        assert_eq!(issues.len(), 3);
        assert_eq!(issues[0]["kind"], "a-kind");
        assert_eq!(issues[1]["kind"], "m-kind");
        assert_eq!(issues[2]["kind"], "z-kind");
        assert!(issues[0].get("observed").is_none());
        assert_eq!(issues[2]["observed"]["hash"], "deadbeef");
    }

    #[test]
    fn strict_mode_fails_on_decide_and_ignores_note() {
        let mut cov = Coverage::new(AdapterMode::Strict, "skills");
        cov.note(Issue::new("info", "E", Action::Listed, "ignored"));
        let err = cov
            .decide(Issue::new(
                "gap",
                "E",
                Action::Quarantined,
                "strict failure",
            ))
            .unwrap_err();
        assert_eq!(err, "strict failure");
        assert_eq!(cov.issue_count(), 0);
        assert_eq!(cov.summary()["total_issues"], 0);
    }
}
