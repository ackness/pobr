//! `pobr plan "<question>"`: zero-latency deterministic intent & CLI command router.
//!
//! Maps natural-language English or Chinese PoE2 player questions to ordered
//! `pobr` CLI invocations plus missing inputs — never executes mutations or network calls.

use std::fmt::Write as _;

use serde::Serialize;

use crate::error::CliFailure;
use crate::io::read_pinned_build;
use crate::output::{CsvBuilder, OutputFormat};

#[derive(Debug, Clone, Serialize)]
pub struct PlannedStep {
    pub step: usize,
    pub command: String,
    pub purpose: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CommandPlan {
    pub intent: &'static str,
    pub question: String,
    pub has_pinned_build: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detected_slot: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detected_budget: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detected_ilvl: Option<u32>,
    pub steps: Vec<PlannedStep>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub missing_inputs: Vec<String>,
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| haystack.contains(n))
}

fn detect_slot(q_lower: &str, q_raw: &str) -> Option<&'static str> {
    let table: &[(&[&str], &'static str)] = &[
        (
            &["weapon 1", "weapon1", "main hand", "主手", "武器"],
            "weapon1",
        ),
        (
            &[
                "weapon 2", "weapon2", "offhand", "shield", "quiver", "focus", "副手", "盾",
                "箭袋", "法器",
            ],
            "weapon2",
        ),
        (&["helmet", "helm", "头盔", "头"], "helmet"),
        (
            &["body armour", "body armor", "chest", "胸甲", "衣服"],
            "bodyarmour",
        ),
        (&["gloves", "glove", "手套"], "gloves"),
        (&["boots", "boot", "鞋子", "靴子"], "boots"),
        (&["amulet", "项链", "护身符"], "amulet"),
        (&["ring 1", "ring1", "ring", "戒指"], "ring1"),
        (&["belt", "腰带"], "belt"),
    ];
    for (keys, slot) in table {
        if keys
            .iter()
            .any(|k| q_lower.contains(k) || q_raw.contains(k))
        {
            return Some(slot);
        }
    }
    None
}

fn detect_budget(q_lower: &str) -> Option<String> {
    // Scan for `<number>[spaces]<unit>` even inside unspaced Chinese text (e.g. `用50ex升级`, `2神圣`).
    let bytes = q_lower.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let start = i;
            let mut seen_dot = false;
            while i < bytes.len() {
                if bytes[i].is_ascii_digit() {
                    i += 1;
                } else if bytes[i] == b'.' && !seen_dot {
                    seen_dot = true;
                    i += 1;
                } else {
                    break;
                }
            }
            let num = &q_lower[start..i];
            if num.ends_with('.') || num.parse::<f64>().is_err() {
                continue;
            }
            let tail = q_lower[i..].trim_start();
            for (prefix, norm) in [
                ("divines", "d"),
                ("divine", "d"),
                ("div", "d"),
                ("神圣", "d"),
                ("exalted", "ex"),
                ("exalt", "ex"),
                ("崇高", "ex"),
                ("ex", "ex"),
                ("d", "d"),
            ] {
                if let Some(after) = tail.strip_prefix(prefix) {
                    // For ASCII units, ensure the unit is not just the prefix of another ASCII word (e.g. `10dps`).
                    let ascii_unit = prefix.is_ascii();
                    let next_is_ascii_alpha = after
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_ascii_alphabetic());
                    if !ascii_unit || !next_is_ascii_alpha {
                        return Some(format!("{num}{norm}"));
                    }
                }
            }
        } else {
            let ch_len = q_lower[i..].chars().next().map_or(1, char::len_utf8);
            i += ch_len;
        }
    }
    None
}

fn detect_ilvl(q_lower: &str) -> Option<u32> {
    for marker in ["ilvl", "item level", "物等", "物品等级"] {
        if let Some(pos) = q_lower.find(marker) {
            let tail = &q_lower[pos + marker.len()..];
            let digits: String = tail
                .chars()
                .skip_while(|c| !c.is_ascii_digit())
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if let Ok(n) = digits.parse::<u32>()
                && (1..=100).contains(&n)
            {
                return Some(n);
            }
        }
    }
    None
}

pub fn build_command_plan(question: &str) -> Result<CommandPlan, CliFailure> {
    let trimmed = question.trim();
    if trimmed.is_empty() {
        return Err(CliFailure::bad_request(
            "provide a non-empty PoE2 question for `pobr plan`",
        ));
    }
    let lower = trimmed.to_ascii_lowercase();
    let pinned = read_pinned_build().is_some_and(|p| p.is_file());
    let slot = detect_slot(&lower, trimmed);
    let budget = detect_budget(&lower);
    let ilvl = detect_ilvl(&lower);

    let mut steps: Vec<PlannedStep> = Vec::new();
    let mut missing: Vec<String> = Vec::new();

    let mut add = |command: String, purpose: &str| {
        let step = steps.len() + 1;
        steps.push(PlannedStep {
            step,
            command,
            purpose: purpose.to_string(),
        });
    };

    let intent = if contains_any(
        &lower,
        &[
            "regex",
            "waystone",
            "vendor",
            "正则",
            "引路石",
            "换界石",
            "防翻车",
            "商人",
        ],
    ) {
        if contains_any(&lower, &["vendor", "商人", "开荒"]) {
            add(
                "pobr regex vendor --include ms,life".to_string(),
                "Compile <=50-char PoE2 vendor search regex",
            );
        } else if pinned {
            add(
                "pobr regex waystone --from-build".to_string(),
                "Compile <=50-char build-aware PoE2 waystone hazard regex",
            );
        } else {
            add(
                "pobr regex waystone --avoid ele_pen,minus_max_res,less_recovery".to_string(),
                "Compile <=50-char negated PoE2 waystone hazard regex",
            );
            missing.push("pinned build or explicit --avoid hazard list".to_string());
        }
        "regex"
    } else if contains_any(
        &lower,
        &[
            "craft",
            "odds",
            "sweetspot",
            "exalt",
            "chaos orb",
            "做装",
            "概率",
            "洗词缀",
            "物等",
        ],
    ) {
        let ilvl_val = ilvl.unwrap_or(82);
        add(
            format!("pobr craft odds --base \"<Base Name>\" --ilvl {ilvl_val} --want \"<affix>\""),
            "Compute exact PoE2 mod-pool hit odds from official game weights",
        );
        add(
            "pobr craft sweetspot --base \"<Base Name>\" --want \"<affix>\"".to_string(),
            "Find optimal base item level before high-ilvl dilution",
        );
        missing.push("target base item name and desired affix text".to_string());
        "crafting"
    } else if contains_any(
        &lower,
        &[
            "resist",
            "res gap",
            "attribute",
            "attr",
            "补抗",
            "缺抗",
            "缺属性",
            "精魂",
            "spirit",
        ],
    ) {
        if !pinned {
            missing
                .push("build file (`pobr build import <src> -o hero.pobr.json --use`)".to_string());
        }
        add(
            "pobr audit".to_string(),
            "Audit resistances, Spirit pools, attributes, and coverage gate",
        );
        if contains_any(&lower, &["spirit", "精魂"]) {
            add(
                "pobr solve spirit".to_string(),
                "Audit weapon-set Spirit pools and rank reservation plans",
            );
        } else {
            add(
                "pobr solve fix-gaps --overcap 15".to_string(),
                "Solve resistance & attribute gaps without equalizing elemental resists",
            );
        }
        "solve_gaps"
    } else if contains_any(
        &lower,
        &[
            "anoint",
            "instill",
            "涂油",
            "涂灌",
            "情感",
            "rune",
            "soul core",
            "符文",
            "魂核",
        ],
    ) {
        if !pinned {
            missing.push("build file (`pobr build use <path>`)".to_string());
        }
        if contains_any(&lower, &["anoint", "instill", "涂油", "涂灌", "情感"]) {
            add(
                "pobr solve instill --objective balanced --limit 15".to_string(),
                "Rank every notable anoint by real engine DPS/EHP gain",
            );
        } else {
            let slot_arg = slot.unwrap_or("bodyarmour");
            add(
                format!("pobr solve runes --slot {slot_arg} --objective balanced --limit 15"),
                "Rank legal runes, soul cores, and idols with Legacy/Bonded guardrails",
            );
        }
        "socket_or_anoint"
    } else if contains_any(
        &lower,
        &[
            "tree",
            "passive",
            "prune",
            "steiner",
            "jewel",
            "radius",
            "metamorphosis",
            "天赋",
            "洗点",
            "剪枝",
            "珠宝",
            "蜕变",
        ],
    ) {
        if !pinned {
            missing.push("build file (`pobr build use <path>`)".to_string());
        }
        if contains_any(
            &lower,
            &["jewel", "radius", "metamorphosis", "珠宝", "蜕变"],
        ) {
            add(
                "pobr tree radius-jewels --radius large --limit 10".to_string(),
                "Rank jewel sockets by radius coverage and real stat gain",
            );
        } else if contains_any(&lower, &["prune", "refund", "剪枝", "退点"]) {
            add(
                "pobr tree prune --metric dps --limit 10".to_string(),
                "Find safe prunable branches while protecting defense/Spirit/attributes",
            );
        } else {
            add(
                "pobr tree plan --metric balanced --points 5".to_string(),
                "Run one-stop passive plan (safe prune + wheel ROI + jewel socket audit)",
            );
        }
        "passive_tree"
    } else if contains_any(
        &lower,
        &[
            "support", "gem", "skill", "rank", "辅助", "技能", "连线", "倍率",
        ],
    ) {
        if contains_any(&lower, &["rank", "level", "40", "倍率", "排行", "等级表"]) {
            add(
                "pobr lookup rank-skills --level 20 --limit 20".to_string(),
                "Rank all PoE2 active skills from official 1-40 level tables",
            );
            add(
                "pobr lookup skill-detail \"<Skill Name>\"".to_string(),
                "Inspect full level scaling and compatible supports",
            );
        } else {
            if !pinned {
                missing.push("build file (`pobr build use <path>`)".to_string());
            }
            add(
                "pobr optimize supports --objective dps --limit 10".to_string(),
                "Evaluate legal support gem combinations in the Rust engine",
            );
            add(
                "pobr optimize gems --objective dps --limit 15".to_string(),
                "Rank gem level and quality upgrades",
            );
        }
        "skills"
    } else if contains_any(
        &lower,
        &[
            "ninja",
            "ladder",
            "sleeper",
            "meta",
            "天梯",
            "抄作业",
            "榜",
            "开荒",
        ],
    ) {
        add(
            "pobr ninja snapshots".to_string(),
            "Inspect live poe.ninja PoE2 leagues and snapshot freshness",
        );
        add(
            "pobr ninja search --limit 15".to_string(),
            "Search public poe.ninja PoE2 builds without cookies",
        );
        "ninja_meta"
    } else if contains_any(
        &lower,
        &[
            "price",
            "econ",
            "divine",
            "exalt",
            "arbitrage",
            "市集",
            "价格",
            "物价",
            "估价",
            "汇率",
        ],
    ) {
        add(
            "pobr econ rates".to_string(),
            "Fetch live public Divine/Chaos/Exalted exchange rates (Exalted=1.0)",
        );
        add(
            "pobr econ price \"<item or currency>\"".to_string(),
            "Look up normalized live currency/unique quote from poe2scout/poe.ninja",
        );
        "economy"
    } else if contains_any(
        &lower,
        &[
            "upgrade",
            "buy",
            "gear",
            "equip",
            "换装",
            "提升",
            "买装备",
            "配装",
        ],
    ) {
        if !pinned {
            missing.push("build file (`pobr build use <path>`)".to_string());
        }
        add(
            "pobr audit".to_string(),
            "Audit baseline, bottlenecks, and coverage gate first",
        );
        if let Some(s) = slot {
            let mut live_cmd = format!("pobr trade live-upgrades --slot {s}");
            if let Some(b) = &budget {
                if let Some(n) = b.strip_suffix("ex") {
                    live_cmd.push_str(&format!(" --max-price {n} --currency exalted"));
                } else if let Some(n) = b.strip_suffix('d') {
                    live_cmd.push_str(&format!(" --max-price {n} --currency divine"));
                }
            }
            add(
                format!("pobr trade weights --slot {s} --objective balanced --limit 15"),
                "Compute marginal engine stat weights for the target slot",
            );
            add(
                live_cmd,
                "Query zero-cookie securable Trade2 listings and rank by real engine gain",
            );
        } else {
            add(
                "pobr optimize priority --objective balanced --limit 10".to_string(),
                "Rank all equipment slots by upgrade gain potential",
            );
        }
        "gear_upgrade"
    } else if contains_any(
        &lower,
        &[
            "audit", "diagnose", "hc", "hardcore", "dying", "surviv", "ehp", "dps", "dewater",
            "体检", "去水", "猝死", "诊断", "生存", "面板",
        ],
    ) {
        if !pinned {
            missing.push(
                "build file (`pobr build import <src> -o hero.pobr.json --use --intake`)"
                    .to_string(),
            );
        }
        let hc_flag = if contains_any(&lower, &["hc", "hardcore", "猝死", "硬核"]) {
            " --hc"
        } else {
            ""
        };
        add(
            format!("pobr audit{hc_flag}"),
            "Run Pinnacle dewatered audit, native LineUsage coverage gate, and bottleneck ranking",
        );
        add(
            "pobr ablate --kind all --top 10".to_string(),
            "Measure true marginal contribution of each node, gem, and item",
        );
        "build_audit"
    } else {
        add(
            format!("pobr ground -q {:?}", trimmed),
            "Check verified PoE2 mechanics cards and PoE1 anti-hallucination traps",
        );
        add(
            format!("pobr lookup mechanism {:?}", trimmed),
            "Search across affixes, uniques, skills, passives, ascendancies, runes, and catalysts",
        );
        "knowledge"
    };

    Ok(CommandPlan {
        intent,
        question: trimmed.to_string(),
        has_pinned_build: pinned,
        detected_slot: slot.map(str::to_string),
        detected_budget: budget,
        detected_ilvl: ilvl,
        steps,
        missing_inputs: missing,
    })
}

pub fn run_plan_cmd(question: &str, format: OutputFormat) -> Result<String, CliFailure> {
    let plan = build_command_plan(question)?;
    if format.is_json() {
        return format.format_json(&plan);
    }
    match format {
        OutputFormat::Auto | OutputFormat::Csv => {
            let mut csv = CsvBuilder::new(&["step", "intent", "command", "purpose"]);
            for st in &plan.steps {
                let idx = st.step.to_string();
                csv.row([
                    idx.as_str(),
                    plan.intent,
                    st.command.as_str(),
                    st.purpose.as_str(),
                ]);
            }
            for miss in &plan.missing_inputs {
                csv.row(["missing", plan.intent, "", miss.as_str()]);
            }
            Ok(csv.finish())
        }
        OutputFormat::Text => {
            let mut s = String::new();
            let _ = writeln!(
                s,
                "intent: {} (pinned_build={})",
                plan.intent, plan.has_pinned_build
            );
            if let Some(slot) = &plan.detected_slot {
                let _ = writeln!(s, "slot: {slot}");
            }
            if let Some(budget) = &plan.detected_budget {
                let _ = writeln!(s, "budget: {budget}");
            }
            for st in &plan.steps {
                let _ = writeln!(s, "  {}. {}  # {}", st.step, st.command, st.purpose);
            }
            if !plan.missing_inputs.is_empty() {
                let _ = writeln!(s, "missing_inputs:");
                for m in &plan.missing_inputs {
                    let _ = writeln!(s, "  - {m}");
                }
            }
            Ok(s)
        }
        OutputFormat::JsonPretty | OutputFormat::JsonCompact => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_routes_chinese_and_english_queries_deterministically() {
        let p1 = build_command_plan("帮我用50ex升级靴子装备提升").unwrap();
        assert_eq!(p1.intent, "gear_upgrade");
        assert_eq!(p1.detected_slot.as_deref(), Some("boots"));
        assert_eq!(p1.detected_budget.as_deref(), Some("50ex"));
        assert!(p1.steps.iter().any(|s| s.command.contains("live-upgrades")));

        let p2 = build_command_plan("Check HC audit and survival bottlenecks").unwrap();
        assert_eq!(p2.intent, "build_audit");
        assert!(p2.steps[0].command.contains("pobr audit --hc"));

        let p3 = build_command_plan("ilvl 82 craft odds for life").unwrap();
        assert_eq!(p3.intent, "crafting");
        assert_eq!(p3.detected_ilvl, Some(82));
    }
}
