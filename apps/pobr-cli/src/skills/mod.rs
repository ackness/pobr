//! Built-in agent skill manual (`pobr --skill [topic]`).
//!
//! Static Markdown embedded via `include_str!` with zero game-data dependency,
//! so `pobr --skill` always succeeds (exit 0) even before game data is installed.

use std::fmt::Write as _;

use crate::error::CliFailure;

const OVERVIEW: &str = include_str!("overview.md");

/// One drill-down topic exposed by `pobr --skill <topic>`.
pub struct SkillTopic {
    pub name: &'static str,
    pub summary: &'static str,
    pub content: &'static str,
}

/// Ordered topic registry. Keep in sync with `overview.md` drill-down pointers.
pub const TOPICS: &[SkillTopic] = &[
    SkillTopic {
        name: "audit",
        summary: "Pinnacle dewatering, LineUsage coverage gate, 3-layer defense, and HC audit",
        content: include_str!("audit.md"),
    },
    SkillTopic {
        name: "whatif",
        summary: "Zero-residue CoW what-if, hypothesis verify, ablation + pairs, checkpoints, undo/redo",
        content: include_str!("whatif.md"),
    },
    SkillTopic {
        name: "solve",
        summary: "Zero-buy fix-gaps, Spirit budgets, legal rune & instill solvers, tree plan/prune/steiner/radius",
        content: include_str!("solve.md"),
    },
    SkillTopic {
        name: "lookup",
        summary: "Bilingual cross-catalog mechanism search, 1-40 skill tables, rank-skills, and pobr ground",
        content: include_str!("lookup.md"),
    },
    SkillTopic {
        name: "craft",
        summary: "Pure-Rust craft inspect/odds/sweetspot and verified <=50-char PoE2 regex compiler",
        content: include_str!("craft.md"),
    },
    SkillTopic {
        name: "live",
        summary: "Zero-cookie live trade2/econ/ninja, public share URLs, setup, doctor, and plan router",
        content: include_str!("live.md"),
    },
    SkillTopic {
        name: "data",
        summary: "Standalone data discovery priority, --data-pack, and pobr data commands",
        content: include_str!("data.md"),
    },
    SkillTopic {
        name: "build",
        summary: "Stateful .pobr.json sessions, import/export, notes, loadouts, and workspaces",
        content: include_str!("build.md"),
    },
    SkillTopic {
        name: "calc",
        summary: "Build calc, compare, breakdowns, descriptors, attribution, usage, skills, minimal",
        content: include_str!("calc.md"),
    },
    SkillTopic {
        name: "optimize",
        summary: "Supports, passives, jewel-passives, equipment, gems, affixes, priority, variants",
        content: include_str!("optimize.md"),
    },
    SkillTopic {
        name: "trade",
        summary: "100% offline trade weights, candidate item scoring, and intl/cn search URLs",
        content: include_str!("trade.md"),
    },
    SkillTopic {
        name: "edit",
        summary: "Atomic build patch, set-character, config (--relevant), custom mods, party, mod, i18n",
        content: include_str!("edit.md"),
    },
    SkillTopic {
        name: "items",
        summary: "Gear, fit, craft-base, edit-lines, flasks, parse/classify/normalize, runes, uniques",
        content: include_str!("items.md"),
    },
    SkillTopic {
        name: "tree",
        summary: "Passive search, preview, allocate/deallocate, attributes, connectivity, jewels, power",
        content: include_str!("tree.md"),
    },
    SkillTopic {
        name: "skills",
        summary: "Skill socket groups, gem add/edit/remove, main skill selection, support compatibility",
        content: include_str!("skills.md"),
    },
    SkillTopic {
        name: "catalog",
        summary: "All 11 read-only CSV game data catalogs with --search and --limit",
        content: include_str!("catalog.md"),
    },
    SkillTopic {
        name: "debug",
        summary: "pobr debug wegame leagues, ladder list, share fetch, privacy rules, and --offline",
        content: include_str!("debug.md"),
    },
    SkillTopic {
        name: "schemas",
        summary: "CSV columns, .pobr.json/BuildWorkspace JSON shapes, errors, and exit codes",
        content: include_str!("schemas.md"),
    },
];

/// Renders `pobr --skill` (when `topic` is `None` or empty), `pobr --skill list`,
/// or a named topic manual.
pub fn render_skill(topic: Option<&str>) -> Result<String, CliFailure> {
    let raw = topic.map(str::trim).unwrap_or("");
    if raw.is_empty() {
        return Ok(OVERVIEW.to_string());
    }
    if raw.eq_ignore_ascii_case("list") {
        return Ok(render_topic_list());
    }
    if let Some(found) = TOPICS.iter().find(|t| t.name.eq_ignore_ascii_case(raw)) {
        return Ok(found.content.to_string());
    }
    let available: Vec<&str> = std::iter::once("list")
        .chain(TOPICS.iter().map(|t| t.name))
        .collect();
    Err(CliFailure::bad_request(format!(
        "unknown skill topic {raw:?}; available: {}",
        available.join(", ")
    )))
}

/// Renders the `pobr --skill list` index.
pub fn render_topic_list() -> String {
    let mut s = String::from("# pobr --skill topics\n\n");
    let _ = writeln!(s, "- `pobr --skill` — Concise agent overview and workflow");
    for topic in TOPICS {
        let _ = writeln!(s, "- `{}` — {}", topic.name, topic.summary);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_skill_stays_concise() {
        let overview = render_skill(None).unwrap();
        let lines = overview.lines().count();
        assert!(
            lines <= 160,
            "default `pobr --skill` overview is {lines} lines (budget <= 160)"
        );
        assert!(
            lines >= 80,
            "default `pobr --skill` overview is unexpectedly short ({lines} lines)"
        );
        assert_eq!(render_skill(Some("")).unwrap(), overview);
    }

    #[test]
    fn every_topic_in_list_resolves_cleanly_and_obeys_rules() {
        let list = render_skill(Some("list")).unwrap();
        let listed: Vec<&str> = list
            .lines()
            .filter_map(|line| {
                let rest = line.strip_prefix("- `")?;
                let name = rest.split('`').next()?;
                (!name.contains(' ')).then_some(name)
            })
            .collect();
        assert!(!listed.is_empty(), "topic list must expose topics:\n{list}");
        for topic in &listed {
            let content = render_skill(Some(topic))
                .unwrap_or_else(|e| panic!("topic {topic:?} listed by `--skill list` failed: {e}"));
            assert!(!content.trim().is_empty(), "topic {topic:?} is empty");
            assert!(
                !content.contains("pobr-cli"),
                "topic {topic:?} must say `pobr`, never `pobr-cli`"
            );
            assert!(
                !content.to_ascii_lowercase().contains("mcp"),
                "topic {topic:?} must never mention MCP"
            );
        }
        assert_eq!(listed.len(), TOPICS.len());
    }

    #[test]
    fn unknown_topic_returns_bad_request() {
        let err = render_skill(Some("nonexistent-topic")).unwrap_err();
        assert_eq!(err.code, "bad_request");
        assert_eq!(err.exit_code, crate::error::EXIT_BAD_REQUEST);
    }
}
