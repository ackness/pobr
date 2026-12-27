use std::collections::BTreeMap;
use std::path::Path;

use pobr_core::{LOCALE_SCHEMA_VERSION, LocaleMeta, LocalePack};
use serde::Deserialize;

use crate::{CSD, CsdDoc, DEFAULT_DISPLAY, Facts, TableDoc, collect_csd_records};

/// Maps a BCP-47 locale tag to `(optional_display_table_path, csd_declared_language)`.
fn resolve_locale_source(
    lang: &str,
) -> Result<(Option<&'static str>, Option<&'static str>), String> {
    match lang {
        "en" => Ok((Some(DEFAULT_DISPLAY), None)),
        "zh-TW" => Ok((
            Some("display-tables/traditional-chinese/tables.json"),
            Some("Traditional Chinese"),
        )),
        "zh-CN" => Ok((None, Some("Simplified Chinese"))),
        "ja" => Ok((None, Some("Japanese"))),
        "ko" => Ok((None, Some("Korean"))),
        "de" => Ok((None, Some("German"))),
        "fr" => Ok((None, Some("French"))),
        "es" => Ok((None, Some("Spanish"))),
        "pt-BR" => Ok((None, Some("Portuguese"))),
        "ru" => Ok((None, Some("Russian"))),
        "th" => Ok((None, Some("Thai"))),
        "tr" => Ok((None, Some("Turkish"))),
        other => Err(format!(
            "unsupported locale '{other}' (supported: en, zh-TW, zh-CN, ja, ko, de, fr, es, pt-BR, ru, th, tr)"
        )),
    }
}

/// Compiles a standalone, decoupled `LocalePack` from a locked `facts.zip` archive.
pub fn compile_locale_pack(
    facts_zip_path: &Path,
    expected_sha256: Option<&str>,
    lang: &str,
) -> Result<LocalePack, String> {
    let facts = Facts::open(facts_zip_path, expected_sha256)?;
    compile(&facts, &facts.json(CSD)?, lang)
}

pub(super) fn compile(facts: &Facts, csd_doc: &CsdDoc, lang: &str) -> Result<LocalePack, String> {
    let (display_path, csd_lang_filter) = resolve_locale_source(lang)?;
    let mut pack = LocalePack {
        meta: LocaleMeta {
            schema_version: LOCALE_SCHEMA_VERSION,
            lang: lang.to_owned(),
            realm: facts.manifest.target.realm.clone(),
            game_patch: facts.manifest.target.game_patch.clone(),
            facts_sha256: facts.sha256.clone(),
        },
        csd: collect_csd_records(csd_doc, csd_lang_filter),
        ..Default::default()
    };
    if let Some(path) = display_path {
        let doc: DisplayTablesDoc = facts.json(path)?;
        pack.base_items = extract_id_name(doc.base_item_types);
        pack.passives = extract_id_name(doc.passive_skills);
        pack.active_skills = extract_id_name(doc.active_skills);
        pack.ascendancies = extract_id_name(doc.ascendancy);
    }
    Ok(pack)
}

fn extract_id_name(doc: TableDoc<IdNameRow>) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for row in doc.rows {
        let IdNameRow {
            id,
            name,
            displayed_name,
        } = row.values;
        let name = if displayed_name.is_empty() {
            name
        } else {
            displayed_name
        };
        if !id.is_empty() && !name.is_empty() {
            map.insert(id, name);
        }
    }
    map
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct DisplayTablesDoc {
    base_item_types: TableDoc<IdNameRow>,
    passive_skills: TableDoc<IdNameRow>,
    active_skills: TableDoc<IdNameRow>,
    ascendancy: TableDoc<IdNameRow>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
struct IdNameRow {
    id: String,
    name: String,
    displayed_name: String,
}
