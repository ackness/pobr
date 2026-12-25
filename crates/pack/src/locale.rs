use std::collections::BTreeMap;
use std::path::Path;

use pobr_core::{CsdRecord, LOCALE_SCHEMA_VERSION, LocaleMeta, LocalePack};
use serde::Deserialize;

use crate::zip_read::SafeZip;
use crate::{
    CsdDoc, RootManifest, TableDoc, convert_csd_branches, read_verified_zip, verify_member,
};

/// Maps a BCP-47 locale tag to `(optional_display_table_path, csd_declared_language)`.
fn resolve_locale_source(
    lang: &str,
) -> Result<(Option<&'static str>, Option<&'static str>), String> {
    match lang {
        "en" => Ok((Some("display-tables/default/tables.json"), None)),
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
    let (zip, manifest, actual_sha) = read_verified_zip(facts_zip_path, expected_sha256)?;
    let csd_path = "stat-descriptions/item-descriptions/descriptions.json";
    let csd_raw = verify_member(&zip, &manifest, csd_path)?;
    let csd_doc: CsdDoc =
        serde_json::from_slice(&csd_raw).map_err(|e| format!("parse {csd_path}: {e}"))?;
    compile_locale_pack_from_zip(&zip, &manifest, &actual_sha, &csd_doc, lang)
}

/// Compiles a standalone `LocalePack` reusing an already-verified zip, manifest, and parsed `CsdDoc`.
pub fn compile_locale_pack_from_zip(
    zip: &SafeZip,
    manifest: &RootManifest,
    actual_sha: &str,
    csd_doc: &CsdDoc,
    lang: &str,
) -> Result<LocalePack, String> {
    let (display_path, csd_lang_filter) = resolve_locale_source(lang)?;

    let (base_items, passives, active_skills, ascendancies) = if let Some(path) = display_path {
        let raw = verify_member(zip, manifest, path)?;
        let display_doc: DisplayTablesDoc =
            serde_json::from_slice(&raw).map_err(|e| format!("parse {path}: {e}"))?;
        (
            extract_id_name(&display_doc.base_item_types),
            extract_id_name(&display_doc.passive_skills),
            extract_id_name(&display_doc.active_skills),
            extract_id_name(&display_doc.ascendancy),
        )
    } else {
        (
            BTreeMap::new(),
            BTreeMap::new(),
            BTreeMap::new(),
            BTreeMap::new(),
        )
    };

    let mut csd = Vec::new();
    for file_obj in csd_doc.files.values() {
        for rec in &file_obj.records {
            if rec.kind != "description" || rec.ids.is_empty() {
                continue;
            }
            for group in &rec.groups {
                if group.lang.as_deref() != csd_lang_filter {
                    continue;
                }
                csd.push(CsdRecord {
                    ids: rec.ids.clone(),
                    lang: group.lang.clone(),
                    branches: convert_csd_branches(group.branches.clone()),
                });
            }
        }
    }

    Ok(LocalePack {
        meta: LocaleMeta {
            schema_version: LOCALE_SCHEMA_VERSION,
            lang: lang.to_string(),
            // Always reflect the actual source facts realm (never mislabel international facts as china).
            realm: manifest.target.realm.clone(),
            game_patch: manifest.target.game_patch.clone(),
            facts_sha256: actual_sha.to_string(),
        },
        base_items,
        passives,
        active_skills,
        ascendancies,
        csd,
    })
}

fn extract_id_name(doc: &TableDoc<IdNameRow>) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for r in &doc.rows {
        let id = &r.values.id;
        let name = r.values.display_name();
        if !id.is_empty() && !name.is_empty() {
            map.insert(id.clone(), name.to_string());
        }
    }
    map
}

#[derive(Deserialize)]
struct DisplayTablesDoc {
    #[serde(rename = "BaseItemTypes")]
    base_item_types: TableDoc<IdNameRow>,
    #[serde(rename = "PassiveSkills")]
    passive_skills: TableDoc<IdNameRow>,
    #[serde(rename = "ActiveSkills")]
    active_skills: TableDoc<IdNameRow>,
    #[serde(rename = "Ascendancy")]
    ascendancy: TableDoc<IdNameRow>,
}

#[derive(Deserialize)]
struct IdNameRow {
    #[serde(rename = "Id", default)]
    id: String,
    #[serde(rename = "Name", default)]
    name: String,
    #[serde(rename = "DisplayedName", default)]
    displayed_name: String,
}

impl IdNameRow {
    fn display_name(&self) -> &str {
        if !self.displayed_name.is_empty() {
            &self.displayed_name
        } else {
            &self.name
        }
    }
}
