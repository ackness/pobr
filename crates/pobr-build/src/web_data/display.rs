//! Unified display localization engine: native `display_texts.json` validation,
//! id-scoped name resolution, template rendering, origin attribution, and
//! mentioned-name extraction for script conversion.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use pobr_data::catalog::TextOrigin;
use pobr_gamedata::GameData;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::WebDataError;
use crate::locale::{LocaleSession, SOURCE_LANGUAGE};

const DISPLAY_TEXTS_SCHEMA: &str = "pobr-native-display-texts/v1";
const ITEM_CLASS_META_SCHEMA: &str = "repoe-item-class-names/v1";
const ITEM_CLASSES_SCOPE: &str = "ItemClasses.Name";
const PASSIVE_SCOPE: &str = "PassiveSkills.Name";
const BASE_ITEMS_SCOPE: &str = "BaseItemTypes.Name";
const POBR_BASE_ITEMS_SCOPE: &str = "PoBR.BaseItemTypes.Name";
const MONSTER_SCOPE: &str = "MonsterVarieties.Name";

/// Validated projection of `i18n/<locale>/display_texts.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeDisplayTexts {
    pub game_patch: String,
    pub realm: String,
    pub locale: String,
    pub catalog_sha256: String,
    pub entries: BTreeMap<String, Option<String>>,
    pub scopes: BTreeMap<String, BTreeMap<String, [Option<String>; 2]>>,
    pub entry_origins: BTreeMap<String, Option<TextOrigin>>,
    pub scope_origins: BTreeMap<String, BTreeMap<String, Option<TextOrigin>>>,
}

/// English -> Chinese proper-name entry used for whole-line matching and
/// mentioned-name protection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameDisplayName {
    pub name: String,
    pub name_zh_cn: Option<String>,
    pub name_zh_tw: Option<String>,
}

/// Request for id-scoped game name localization (`localizeNamesDetailedJson`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind")]
pub enum GameNameRequest {
    #[serde(rename = "passive")]
    Passive { id: String, name: String },
    #[serde(rename = "base")]
    Base {
        #[serde(default, deserialize_with = "deserialize_explicit_opt")]
        id: Option<Option<String>>,
        name: String,
    },
    #[serde(rename = "itemClass")]
    ItemClass {
        /// `None`: field omitted (legacy text lookup allowed).
        /// `Some(None)`: explicit `id: null` (strict mode, empty id).
        /// `Some(Some(id))`: explicit `id: "..."` (strict mode).
        #[serde(default, deserialize_with = "deserialize_explicit_opt")]
        id: Option<Option<String>>,
        name: String,
    },
    #[serde(rename = "monster")]
    Monster {
        #[serde(default)]
        id: Option<String>,
        name: String,
    },
}

impl GameNameRequest {
    pub fn name(&self) -> &str {
        match self {
            Self::Passive { name, .. }
            | Self::Base { name, .. }
            | Self::ItemClass { name, .. }
            | Self::Monster { name, .. } => name,
        }
    }
}

fn deserialize_explicit_opt<'de, D>(deserializer: D) -> Result<Option<Option<String>>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Some(Option::<String>::deserialize(deserializer)?))
}

/// One mentioned proper name to restore after whole-sentence script conversion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MentionReplacement {
    pub target: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub target_script_convert: bool,
    pub aliases: Vec<String>,
}

/// One localized output line/name with origin attribution and script-conversion
/// metadata for the thin shared OpenCC adapter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LocalizedText {
    pub text: String,
    pub origin: Option<TextOrigin>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub script_convert: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mentions: Vec<MentionReplacement>,
}

impl LocalizedText {
    fn plain(text: impl Into<String>, origin: Option<TextOrigin>) -> Self {
        Self {
            text: text.into(),
            origin,
            script_convert: false,
            mentions: Vec::new(),
        }
    }
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn is_sha256_hex(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn parse_origin_value(value: &Value) -> Option<TextOrigin> {
    match value {
        Value::Null => None,
        Value::String(s) if s == "official" => None,
        Value::String(s) if s == "human" => Some(TextOrigin::Human),
        _ => Some(TextOrigin::Agent),
    }
}

fn parse_origin_map(value: &Value) -> Result<BTreeMap<String, Option<TextOrigin>>, WebDataError> {
    let obj = value.as_object().ok_or_else(|| {
        WebDataError::InvalidSidecar("Invalid native display text identity or shape".to_string())
    })?;
    let mut out = BTreeMap::new();
    for (key, val) in obj {
        out.insert(key.clone(), parse_origin_value(val));
    }
    Ok(out)
}

/// Validates a raw `i18n/<locale>/display_texts.json` value against the pack's
/// `version` and `locale`.
pub fn validate_native_display_texts(
    value: &Value,
    expected_version: &str,
    expected_locale: &str,
) -> Result<NativeDisplayTexts, WebDataError> {
    let invalid = || {
        WebDataError::InvalidSidecar("Invalid native display text identity or shape".to_string())
    };
    let obj = value.as_object().ok_or_else(invalid)?;
    if obj.get("schema").and_then(Value::as_str) != Some(DISPLAY_TEXTS_SCHEMA) {
        return Err(invalid());
    }
    if obj.get("game_patch").and_then(Value::as_str) != Some(expected_version) {
        return Err(invalid());
    }
    if !matches!(expected_locale, "zh-CN" | "zh-TW")
        || obj.get("locale").and_then(Value::as_str) != Some(expected_locale)
    {
        return Err(invalid());
    }
    let realm = obj
        .get("realm")
        .and_then(Value::as_str)
        .ok_or_else(invalid)?;
    if !matches!(realm, "international" | "china") {
        return Err(invalid());
    }
    let sha = obj
        .get("catalog_sha256")
        .and_then(Value::as_str)
        .filter(|s| is_sha256_hex(s))
        .ok_or_else(invalid)?;

    let raw_entries = obj
        .get("entries")
        .and_then(Value::as_object)
        .ok_or_else(invalid)?;
    let mut entries = BTreeMap::new();
    for (k, v) in raw_entries {
        let parsed = match v {
            Value::Null => None,
            Value::String(s) => Some(s.clone()),
            _ => return Err(invalid()),
        };
        entries.insert(k.clone(), parsed);
    }

    let raw_scopes = obj
        .get("scopes")
        .and_then(Value::as_object)
        .ok_or_else(invalid)?;
    let mut scopes = BTreeMap::new();
    for (scope_name, scope_val) in raw_scopes {
        let scope_obj = scope_val.as_object().ok_or_else(invalid)?;
        let mut parsed_scope = BTreeMap::new();
        for (id, pair_val) in scope_obj {
            let pair = pair_val.as_array().ok_or_else(invalid)?;
            if pair.len() != 2 {
                return Err(invalid());
            }
            let mut arr = [None, None];
            for (slot, item) in arr.iter_mut().zip(pair.iter()) {
                *slot = match item {
                    Value::Null => None,
                    Value::String(s) => Some(s.clone()),
                    _ => return Err(invalid()),
                };
            }
            parsed_scope.insert(id.clone(), arr);
        }
        scopes.insert(scope_name.clone(), parsed_scope);
    }

    let mut entry_origins = BTreeMap::new();
    let mut scope_origins = BTreeMap::new();
    if let Some(origins_val) = obj.get("origins") {
        let origins_obj = origins_val.as_object().ok_or_else(invalid)?;
        if let Some(entries_orig) = origins_obj.get("entries") {
            entry_origins = parse_origin_map(entries_orig)?;
        }
        if let Some(scopes_orig) = origins_obj.get("scopes") {
            let scopes_orig_obj = scopes_orig.as_object().ok_or_else(invalid)?;
            for (scope_name, map_val) in scopes_orig_obj {
                scope_origins.insert(scope_name.clone(), parse_origin_map(map_val)?);
            }
        }
    }

    Ok(NativeDisplayTexts {
        game_patch: expected_version.to_string(),
        realm: realm.to_string(),
        locale: expected_locale.to_string(),
        catalog_sha256: sha.to_string(),
        entries,
        scopes,
        entry_origins,
        scope_origins,
    })
}

/// Validates a raw `overlay/item_class_names.json` value against the pack's
/// `version`.
pub fn validate_item_class_names(
    value: &Value,
    expected_version: &str,
) -> Result<BTreeMap<String, String>, WebDataError> {
    let invalid_shape =
        || WebDataError::InvalidSidecar("Invalid item class name shape".to_string());
    let invalid_target =
        || WebDataError::InvalidSidecar("Invalid item class name target".to_string());
    let obj = value.as_object().ok_or_else(invalid_shape)?;
    let scopes = obj
        .get("scopes")
        .and_then(Value::as_object)
        .ok_or_else(invalid_shape)?;
    if scopes.len() != 1 {
        return Err(invalid_shape());
    }
    let names_obj = scopes
        .get(ITEM_CLASSES_SCOPE)
        .and_then(Value::as_object)
        .ok_or_else(invalid_shape)?;
    let mut names = BTreeMap::new();
    for (id, english) in names_obj {
        let english = english.as_str().ok_or_else(invalid_shape)?;
        if id.trim().is_empty() || english.trim().is_empty() {
            return Err(invalid_shape());
        }
        names.insert(id.clone(), english.to_string());
    }
    if let Some(meta_val) = obj.get("_meta") {
        let meta = meta_val.as_object().ok_or_else(invalid_target)?;
        let realm = meta
            .get("realm")
            .and_then(Value::as_str)
            .ok_or_else(invalid_target)?;
        if meta.get("schema").and_then(Value::as_str) != Some(ITEM_CLASS_META_SCHEMA)
            || meta.get("game").and_then(Value::as_str) != Some("poe2")
            || meta.get("game_patch").and_then(Value::as_str) != Some(expected_version)
            || !matches!(realm, "international" | "china")
        {
            return Err(invalid_target());
        }
    }
    Ok(names)
}

/// Loads and validates all present `i18n/<locale>/display_texts.json` catalogs
/// for supported display locales (`zh-CN`, `zh-TW`).
pub fn load_native_display_catalogs(
    game: &GameData,
) -> Result<Vec<NativeDisplayTexts>, WebDataError> {
    let mut version: Option<String> = None;
    let mut catalogs = Vec::new();
    for locale in ["zh-CN", "zh-TW"] {
        if let Some(raw) = game.locale_file::<Value>(locale, "display_texts.json")? {
            let expected = match &version {
                Some(v) => v.as_str(),
                None => {
                    version = Some(game.manifest()?.poe_version);
                    version.as_deref().expect("set above")
                }
            };
            catalogs.push(validate_native_display_texts(&raw, expected, locale)?);
        }
    }
    Ok(catalogs)
}

pub(crate) enum LinkedName<'a> {
    Unowned,
    Unresolved,
    Resolved(&'a str),
}

/// Resolves a set of linked base IDs against a `BaseItemTypes.Name` scope:
/// all linked IDs matching the current English must agree on a single non-empty
/// translation; never picks by order.
pub(crate) fn linked_name<'a>(
    scope: &'a BTreeMap<String, [Option<String>; 2]>,
    ids: &[&str],
    english: &str,
) -> LinkedName<'a> {
    if !ids.iter().any(|id| scope.contains_key(*id)) {
        return LinkedName::Unowned;
    }
    let possible: Vec<&str> = ids
        .iter()
        .copied()
        .filter(|id| {
            scope
                .get(*id)
                .is_none_or(|pair| pair[0].is_none() || pair[0].as_deref() == Some(english))
        })
        .collect();
    if possible.is_empty() {
        return LinkedName::Unresolved;
    }
    let mut translation: Option<&'a str> = None;
    for id in possible {
        let Some(pair) = scope.get(id) else {
            return LinkedName::Unresolved;
        };
        if pair[0].as_deref() != Some(english) {
            return LinkedName::Unresolved;
        }
        let Some(text) = pair[1].as_deref().filter(|t| !t.trim().is_empty()) else {
            return LinkedName::Unresolved;
        };
        match translation {
            None => translation = Some(text),
            Some(prev) if prev != text => return LinkedName::Unresolved,
            _ => {}
        }
    }
    match translation {
        Some(text) => LinkedName::Resolved(text),
        None => LinkedName::Unresolved,
    }
}

enum ScopedLookup<'a> {
    Unowned,
    Unresolved,
    Resolved(&'a str),
}

fn scoped_name<'a>(
    scope: Option<&'a BTreeMap<String, [Option<String>; 2]>>,
    id: &str,
    english: &str,
) -> ScopedLookup<'a> {
    let Some(pair) = scope.and_then(|s| s.get(id)) else {
        return ScopedLookup::Unowned;
    };
    if let Some(source) = pair[0].as_deref()
        && source != english
    {
        return ScopedLookup::Unowned;
    }
    if pair[0].as_deref() == Some(english)
        && let Some(text) = pair[1].as_deref().filter(|t| !t.trim().is_empty())
    {
        ScopedLookup::Resolved(text)
    } else {
        ScopedLookup::Unresolved
    }
}

fn scope_origin(catalog: &NativeDisplayTexts, scope: &str, ids: &[&str]) -> Option<TextOrigin> {
    let origins = catalog.scope_origins.get(scope)?;
    let mut has_human = false;
    for id in ids {
        match origins.get(*id).copied().flatten() {
            Some(TextOrigin::Agent) => return Some(TextOrigin::Agent),
            Some(TextOrigin::Human) => has_human = true,
            None => {}
        }
    }
    has_human.then_some(TextOrigin::Human)
}

fn normalize_item_class_key(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

fn is_positive_level_roll(roll: &str) -> bool {
    let Some(rest) = roll.strip_prefix('+') else {
        return false;
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    digits(rest)
        || rest
            .strip_prefix('(')
            .and_then(|s| s.strip_suffix(')'))
            .and_then(|s| s.split_once('-'))
            .is_some_and(|(low, high)| digits(low) && digits(high))
}

fn ends_with_roll(text: &str, roll: &str) -> bool {
    text.strip_suffix(roll)
        .is_some_and(|prefix| !prefix.ends_with(['+', '-']))
}

fn non_empty(value: Option<String>) -> Option<String> {
    value.filter(|s| !s.is_empty())
}

fn default_extra_fallbacks(lang: &str) -> &'static [&'static str] {
    match lang {
        "zh-CN" => &["zh-TW"],
        "zh-TW" => &["zh-CN"],
        _ => &[],
    }
}

/// First-byte bucketed longest-match index over ASCII-alphanumeric word
/// boundaries, matching `(?<![A-Za-z0-9])(?:longest|...)(?![A-Za-z0-9])`.
struct MentionIndex {
    buckets: Vec<Vec<String>>,
}

impl MentionIndex {
    fn new<'a>(keys: impl IntoIterator<Item = &'a str>) -> Self {
        let mut buckets: Vec<Vec<String>> = vec![Vec::new(); 256];
        for key in keys {
            if let Some(&first) = key.as_bytes().first() {
                buckets[usize::from(first)].push(key.to_string());
            }
        }
        for bucket in &mut buckets {
            bucket.sort_unstable_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
            bucket.dedup();
        }
        Self { buckets }
    }

    fn find_matches<'a>(&'a self, line: &str) -> Vec<&'a str> {
        let bytes = line.as_bytes();
        let mut found = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            let prev_is_alnum = i > 0 && bytes[i - 1].is_ascii_alphanumeric();
            if !prev_is_alnum {
                let bucket = &self.buckets[usize::from(bytes[i])];
                if let Some(matched) = bucket.iter().find(|key| {
                    let end = i + key.len();
                    end <= bytes.len()
                        && &bytes[i..end] == key.as_bytes()
                        && (end == bytes.len() || !bytes[end].is_ascii_alphanumeric())
                }) {
                    found.push(matched.as_str());
                    i += matched.len();
                    continue;
                }
            }
            let step = line[i..].chars().next().map_or(1, char::len_utf8);
            i += step;
        }
        found
    }
}

enum ScopedNameResult {
    Unowned,
    Unresolved,
    Resolved(LocalizedText),
}

/// Authoritative display localizer holding validated native display catalogs,
/// item-class table, base/word/gem name indexes, and mention matcher.
pub struct DisplayLocalizer {
    catalogs: BTreeMap<String, NativeDisplayTexts>,
    cn_passives: BTreeMap<String, String>,
    base_ids: HashMap<String, Vec<String>>,
    item_classes: Option<BTreeMap<String, String>>,
    by_english: HashMap<String, GameDisplayName>,
    by_name: HashMap<String, String>,
    mentions: MentionIndex,
}

impl DisplayLocalizer {
    /// Builds a localizer from the staged [`GameData`] snapshot and raw gem
    /// catalog display names.
    pub fn load(game: &GameData, gem_names: Vec<GameDisplayName>) -> Result<Self, WebDataError> {
        let catalogs = load_native_display_catalogs(game)?;
        Self::load_with_catalogs(game, catalogs, gem_names)
    }

    /// Builds a localizer reusing already-validated native display catalogs.
    pub fn load_with_catalogs(
        game: &GameData,
        catalogs: Vec<NativeDisplayTexts>,
        gem_names: Vec<GameDisplayName>,
    ) -> Result<Self, WebDataError> {
        let item_classes = match game.item_class_names_raw()? {
            Some(raw) => {
                let version = game.manifest()?.poe_version;
                Some(validate_item_class_names(&raw, &version)?)
            }
            None => None,
        };
        let bases = match game.base_items() {
            Ok(bases) => bases,
            Err(pobr_gamedata::LoadError::Io { ref source, .. })
                if source.kind() == std::io::ErrorKind::NotFound =>
            {
                Vec::new()
            }
            Err(err) => return Err(err.into()),
        };
        let cn_bases = game
            .locale_file::<BTreeMap<String, String>>("zh-CN", "base_items.json")?
            .unwrap_or_default();
        let tw_bases = game
            .locale_file::<BTreeMap<String, String>>("zh-TW", "base_items.json")?
            .unwrap_or_default();
        let cn_words = game
            .locale_file::<BTreeMap<String, String>>("zh-CN", "words.json")?
            .unwrap_or_default();

        let mut names = Vec::with_capacity(cn_words.len() + bases.len() + gem_names.len());
        for (name, name_zh_cn) in cn_words {
            names.push(GameDisplayName {
                name,
                name_zh_cn: Some(name_zh_cn),
                name_zh_tw: None,
            });
        }
        let mut base_pairs = Vec::with_capacity(bases.len());
        for base in bases {
            names.push(GameDisplayName {
                name: base.name.clone(),
                name_zh_cn: cn_bases.get(&base.id).cloned(),
                name_zh_tw: tw_bases.get(&base.id).cloned(),
            });
            base_pairs.push((base.id, base.name));
        }
        names.extend(gem_names);

        let mut localizer = Self::from_parts(catalogs, base_pairs, item_classes, names)?;
        if localizer
            .catalogs
            .get("zh-TW")
            .is_some_and(|tw| tw.scopes.contains_key(PASSIVE_SCOPE))
        {
            localizer.cn_passives = game.passive_node_names("zh-CN")?;
        }
        Ok(localizer)
    }

    /// Constructs a localizer directly from pre-loaded components (useful for
    /// unit tests without filesystem or full game-data fixtures).
    pub fn from_parts(
        catalog_list: Vec<NativeDisplayTexts>,
        bases: Vec<(String, String)>,
        item_classes: Option<BTreeMap<String, String>>,
        names: Vec<GameDisplayName>,
    ) -> Result<Self, WebDataError> {
        let mut catalogs = BTreeMap::new();
        for catalog in catalog_list {
            if catalogs.contains_key(&catalog.locale) {
                return Err(WebDataError::InvalidSidecar(
                    "Duplicate native display locale".to_string(),
                ));
            }
            catalogs.insert(catalog.locale.clone(), catalog);
        }

        let mut base_ids: HashMap<String, Vec<String>> = HashMap::new();
        for (id, name) in bases {
            base_ids.entry(name).or_default().push(id);
        }

        let mut by_english: HashMap<String, GameDisplayName> = HashMap::new();
        for entry in names {
            let prev = by_english.remove(&entry.name);
            let merged = match prev {
                Some(prev) => GameDisplayName {
                    name: entry.name,
                    name_zh_cn: non_empty(entry.name_zh_cn).or(prev.name_zh_cn),
                    name_zh_tw: non_empty(entry.name_zh_tw).or(prev.name_zh_tw),
                },
                None => GameDisplayName {
                    name: entry.name,
                    name_zh_cn: non_empty(entry.name_zh_cn),
                    name_zh_tw: non_empty(entry.name_zh_tw),
                },
            };
            by_english.insert(merged.name.clone(), merged);
        }

        let mut by_name: HashMap<String, String> = HashMap::new();
        let mut ambiguous: HashSet<String> = HashSet::new();
        for entry in by_english.values() {
            for alias in [
                Some(entry.name.as_str()),
                entry.name_zh_cn.as_deref(),
                entry.name_zh_tw.as_deref(),
            ]
            .into_iter()
            .flatten()
            {
                let trimmed = alias.trim();
                if trimmed.is_empty() {
                    continue;
                }
                if let Some(existing) = by_name.get(trimmed)
                    && existing != &entry.name
                {
                    ambiguous.insert(trimmed.to_string());
                }
                by_name.insert(trimmed.to_string(), entry.name.clone());
            }
        }
        for alias in ambiguous {
            by_name.remove(&alias);
        }

        let mentions = MentionIndex::new(
            by_english
                .keys()
                .map(String::as_str)
                .filter(|k| !k.is_empty()),
        );

        Ok(Self {
            catalogs,
            cn_passives: BTreeMap::new(),
            base_ids,
            item_classes,
            by_english,
            by_name,
            mentions,
        })
    }

    /// Computes the ordered game-text fallback chain for `lang` (excluding
    /// English, which is the implicit end), combining the pack's declared
    /// fallbacks with the UI script fallback chain (`zh-TW <-> zh-CN`).
    pub fn game_text_chain(session: &mut LocaleSession, lang: &str) -> Vec<String> {
        if lang == SOURCE_LANGUAGE {
            return Vec::new();
        }
        let declared: BTreeMap<String, Vec<String>> = session
            .available_locales()
            .into_iter()
            .map(|info| (info.code, info.fallback))
            .collect();
        let extra = default_extra_fallbacks(lang);
        let mut seen = BTreeSet::new();
        let mut chain = Vec::new();
        let mut pending: Vec<String> = extra
            .iter()
            .rev()
            .filter(|&&code| code != lang && code != SOURCE_LANGUAGE)
            .map(|&code| code.to_string())
            .collect();
        pending.push(lang.to_string());
        while let Some(code) = pending.pop() {
            if code == SOURCE_LANGUAGE || !seen.insert(code.clone()) {
                continue;
            }
            if let Some(fallbacks) = declared.get(&code) {
                for fb in fallbacks.iter().rev() {
                    pending.push(fb.clone());
                }
            }
            chain.push(code);
        }
        chain
    }

    fn line_template_locale(session: &mut LocaleSession, chain: &[String]) -> Option<String> {
        let declared: BTreeMap<String, bool> = session
            .available_locales()
            .into_iter()
            .map(|info| (info.code, info.templates))
            .collect();
        chain
            .iter()
            .find(|code| declared.get(code.as_str()).copied().unwrap_or(false))
            .cloned()
    }

    fn pick_localized_name(
        &self,
        entry: &GameDisplayName,
        chain: &[String],
        lang: &str,
    ) -> (String, bool) {
        for code in chain {
            let candidate = match code.as_str() {
                "zh-CN" => entry.name_zh_cn.as_deref(),
                "zh-TW" => entry.name_zh_tw.as_deref(),
                _ => None,
            };
            if let Some(name) = candidate.map(str::trim).filter(|s| !s.is_empty()) {
                return (name.to_string(), code != lang);
            }
        }
        (entry.name.clone(), false)
    }

    fn gem_base_ids(&self, title: &str) -> Option<Vec<&str>> {
        Some(
            self.base_ids
                .get(title)?
                .iter()
                .map(String::as_str)
                .filter(|id| {
                    id.starts_with("Metadata/Items/Gem/") || id.starts_with("Metadata/Items/Gems/")
                })
                .collect(),
        )
    }

    // The generic level template can resolve a skill through a stale word
    // (e.g. Perforate, Viper Strike, Eclipse). An exact jewel line may
    // disambiguate it only when the current gem scope agrees and the signed
    // roll is unchanged.
    fn corrects_gem_level(
        &self,
        line: &str,
        text: &str,
        rendered: &str,
        catalog: &NativeDisplayTexts,
    ) -> bool {
        let Some((roll, title)) = line
            .strip_suffix(" Skills")
            .and_then(|line| line.split_once(" to Level of all "))
        else {
            return false;
        };
        if !is_positive_level_roll(roll)
            || !ends_with_roll(text, roll)
            || !ends_with_roll(rendered, roll)
        {
            return false;
        }
        let Some(ids) = self.gem_base_ids(title).filter(|ids| !ids.is_empty()) else {
            return false;
        };
        let resolved = match catalog
            .scopes
            .get(BASE_ITEMS_SCOPE)
            .map_or(LinkedName::Unowned, |scope| linked_name(scope, &ids, title))
        {
            LinkedName::Unowned => catalog
                .scopes
                .get(POBR_BASE_ITEMS_SCOPE)
                .map_or(LinkedName::Unowned, |scope| linked_name(scope, &ids, title)),
            other => other,
        };
        matches!(resolved, LinkedName::Resolved(name)
            if name != title && text.contains(name) && !rendered.contains(name))
    }

    // Item grants can include a level. Passive grants can carry an underlined
    // name. Resolve the complete title before formatting a translated grant.
    fn skill_grant(&self, line: &str, lang: &str, chain: &[String]) -> Option<LocalizedText> {
        let grant = line.strip_prefix("Grants Skill: ")?;
        let (key, level, title) = if let Some(value) = grant.strip_prefix("Level ") {
            let (level, title) = value.split_once(' ')?;
            if level.is_empty() || !level.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            ("Grants Skill: Level", Some(level), title)
        } else {
            ("Grants Skill:", None, grant)
        };
        let title = title
            .strip_prefix("<underline>{")
            .and_then(|s| s.strip_suffix('}'))
            .unwrap_or(title);
        let catalog = self.catalogs.get(lang)?;
        let prefix = catalog.entries.get(key)?.as_deref()?;
        let format = |name: &str| match level {
            Some(n) => format!("{prefix} {n} {name}"),
            None => format!("{prefix}{name}"),
        };
        // Retired developer placeholders have no live gem. Require an exact
        // annotated literal and preserve the original marker in the label.
        if title.starts_with("DNT ") && !self.base_ids.contains_key(title) {
            let note = catalog.entries.get(title)?.as_deref()?.trim();
            if !note.contains(title) {
                return None;
            }
            return Some(LocalizedText::plain(
                format(note),
                catalog.entry_origins.get(title).copied().flatten(),
            ));
        }
        let ids = self.gem_base_ids(title)?;
        // A grant can have a gem base but no scoped translation (Blood Nova).
        // Use an attributed, exact display label only for a single known gem.
        // An existing scoped translation or explicit block always takes priority.
        if let [id] = ids.as_slice()
            && self.base_ids.get(title)?.len() == 1
            && let Some(origin) = catalog.entry_origins.get(title).copied().flatten()
            && let Some(name) = catalog.entries.get(title).and_then(Option::as_deref)
            && !name.trim().is_empty()
            && name != title
            && !chain.iter().any(|locale| {
                self.catalogs
                    .get(locale)
                    .and_then(|texts| texts.scopes.get(BASE_ITEMS_SCOPE))
                    .is_some_and(|scope| scope.contains_key(*id))
            })
        {
            return Some(LocalizedText::plain(format(name), Some(origin)));
        }
        for language in chain {
            let Some(source) = self.catalogs.get(language) else {
                continue;
            };
            let Some(scope) = source.scopes.get(BASE_ITEMS_SCOPE) else {
                continue;
            };
            let LinkedName::Resolved(name) = linked_name(scope, &ids, title) else {
                continue;
            };
            if name == title {
                continue;
            }
            let origin = catalog
                .entry_origins
                .get(key)
                .copied()
                .flatten()
                .or_else(|| scope_origin(source, BASE_ITEMS_SCOPE, &ids));
            let mut shown = LocalizedText::plain(format(name), origin);
            shown.script_convert = language != lang;
            return Some(shown);
        }
        None
    }

    fn localize_one_line(
        &self,
        line: &str,
        rendered_text: String,
        rendered_origin: Option<TextOrigin>,
        lang: &str,
        chain: &[String],
        template_locale: &str,
    ) -> LocalizedText {
        if lang == SOURCE_LANGUAGE {
            return LocalizedText::plain(line, None);
        }
        let catalog = self.catalogs.get(lang);
        let entry = catalog.and_then(|catalog| catalog.entries.get(line));
        if let Some(Some(text)) = entry {
            let origin = catalog
                .and_then(|catalog| catalog.entry_origins.get(line))
                .copied()
                .flatten();
            // A whole name for the requested region also beats fragments
            // composed by the other region's fallback dictionary.
            if origin.is_none()
                || rendered_origin.is_some()
                || rendered_text == line
                || catalog.is_some_and(|c| self.corrects_gem_level(line, text, &rendered_text, c))
                || rendered_text.split_whitespace().any(|word| {
                    word.len() > 2
                        && word.bytes().all(|b| b.is_ascii_alphabetic())
                        && line.split_whitespace().any(|source| source == word)
                })
                || (template_locale != lang && !rendered_text.is_empty())
            {
                return LocalizedText::plain(text.clone(), origin);
            }
        }
        let blocked = matches!(entry, Some(None));
        if lang == "zh-CN"
            && (blocked || rendered_text == line)
            && chain.iter().any(|code| code == "zh-TW")
            && let Some(tw) = self.catalogs.get("zh-TW")
            && let Some(Some(text)) = tw.entries.get(line)
            && !text.trim().is_empty()
            && text != line
        {
            return LocalizedText {
                text: text.clone(),
                origin: tw.entry_origins.get(line).copied().flatten(),
                script_convert: true,
                mentions: Vec::new(),
            };
        }
        if blocked {
            return LocalizedText::plain(line, None);
        }
        if rendered_text == line
            && let Some(grant) = self.skill_grant(line, lang, chain)
        {
            return grant;
        }
        if let Some(english_key) = self.by_name.get(line.trim())
            && let Some(entry) = self.by_english.get(english_key)
        {
            let (text, convert) = self.pick_localized_name(entry, chain, lang);
            return LocalizedText {
                text,
                origin: None,
                script_convert: convert,
                mentions: Vec::new(),
            };
        }
        let mut mentions = Vec::new();
        let mut seen_mentions = BTreeSet::new();
        for name in self.mentions.find_matches(line) {
            if !seen_mentions.insert(name) {
                continue;
            }
            if let Some(entry) = self.by_english.get(name) {
                let (target, target_script_convert) = self.pick_localized_name(entry, chain, lang);
                let mut aliases = Vec::with_capacity(3);
                for alias in [
                    Some(entry.name.as_str()),
                    entry.name_zh_cn.as_deref(),
                    entry.name_zh_tw.as_deref(),
                ]
                .into_iter()
                .flatten()
                {
                    let trimmed = alias.trim();
                    if !trimmed.is_empty() && !aliases.iter().any(|a| a == trimmed) {
                        aliases.push(trimmed.to_string());
                    }
                }
                if !aliases.is_empty() {
                    mentions.push(MentionReplacement {
                        target,
                        target_script_convert,
                        aliases,
                    });
                }
            }
        }
        let script_convert = matches!(lang, "zh-CN" | "zh-TW")
            && (!rendered_text.is_ascii() || !mentions.is_empty());
        LocalizedText {
            text: rendered_text,
            origin: rendered_origin,
            script_convert,
            mentions,
        }
    }

    /// Localizes a batch of English lines using the locale chain's template
    /// renderer, native `display_texts.json` literals, proper-name index, and
    /// mention extraction.
    pub fn localize_lines_detailed(
        &self,
        session: &mut LocaleSession,
        lines: &[String],
        lang: &str,
    ) -> Vec<LocalizedText> {
        if lang == SOURCE_LANGUAGE || lines.is_empty() {
            return lines
                .iter()
                .map(|line| LocalizedText::plain(line.clone(), None))
                .collect();
        }
        let chain = Self::game_text_chain(session, lang);
        let template_locale = Self::line_template_locale(session, &chain);
        let rendered: Vec<(String, Option<TextOrigin>)> = match template_locale
            .as_deref()
            .and_then(|code| session.line_renderer(code))
        {
            Some(renderer) => renderer.render_lines_with_origins(lines.iter().cloned()),
            None => lines.iter().cloned().map(|line| (line, None)).collect(),
        };
        lines
            .iter()
            .zip(rendered)
            .map(|(line, (text, origin))| {
                self.localize_one_line(
                    line,
                    text,
                    origin,
                    lang,
                    &chain,
                    template_locale.as_deref().unwrap_or(lang),
                )
            })
            .collect()
    }

    /// Localizes lines given caller-supplied pre-rendered `(text, origin)` pairs
    /// (for direct unit testing without compiling a `LineRenderer`).
    pub fn localize_prerendered_lines(
        &self,
        lines: &[String],
        rendered: Vec<(String, Option<TextOrigin>)>,
        lang: &str,
        chain: &[String],
    ) -> Vec<LocalizedText> {
        lines
            .iter()
            .zip(rendered)
            .map(|(line, (text, origin))| {
                self.localize_one_line(line, text, origin, lang, chain, lang)
            })
            .collect()
    }

    fn resolve_scoped_name(
        &self,
        request: &GameNameRequest,
        lang: &str,
        chain: &[String],
    ) -> ScopedNameResult {
        let primary = self.resolve_in_locale(request, lang, chain);
        if lang == "zh-CN"
            && !matches!(request, GameNameRequest::Monster { .. })
            && !matches!(primary, ScopedNameResult::Resolved(_))
            && chain.iter().any(|code| code == "zh-TW")
        {
            // Complete Simplified labels win. Prefer an independently verified
            // international ID over guessing a name from translated fragments.
            if matches!(primary, ScopedNameResult::Unowned) {
                // A null literal blocks a dictionary guess, but an independent
                // international ID can still identify the requested name.
                let simplified = match self
                    .catalogs
                    .get(lang)
                    .and_then(|c| c.entries.get(request.name()))
                {
                    Some(literal) => literal.as_deref(),
                    None => match request {
                        GameNameRequest::Passive { name, .. } => {
                            self.cn_passives.get(name).map(String::as_str)
                        }
                        GameNameRequest::Base { name, .. } => self
                            .by_english
                            .get(name)
                            .and_then(|entry| entry.name_zh_cn.as_deref()),
                        _ => None,
                    },
                };
                if simplified.is_some_and(|text| !text.trim().is_empty() && text != request.name())
                {
                    return primary;
                }
            }
            if let ScopedNameResult::Resolved(mut tw) =
                self.resolve_in_locale(request, "zh-TW", chain)
            {
                tw.script_convert = true;
                return ScopedNameResult::Resolved(tw);
            }
        }
        primary
    }

    fn resolve_in_locale(
        &self,
        request: &GameNameRequest,
        lang: &str,
        chain: &[String],
    ) -> ScopedNameResult {
        if let GameNameRequest::ItemClass {
            id: Some(id_opt), ..
        } = request
            && let Some(item_classes) = &self.item_classes
        {
            if lang == SOURCE_LANGUAGE {
                return ScopedNameResult::Unowned;
            }
            let Some(id) = id_opt.as_deref().filter(|s| !s.is_empty()) else {
                return ScopedNameResult::Unresolved;
            };
            let Some(expected_english) = item_classes.get(id) else {
                return ScopedNameResult::Unresolved;
            };
            let catalog = self.catalogs.get(lang);
            let scope = catalog.and_then(|c| c.scopes.get(ITEM_CLASSES_SCOPE));
            return match scoped_name(scope, id, expected_english) {
                ScopedLookup::Resolved(text) => ScopedNameResult::Resolved(LocalizedText::plain(
                    text,
                    scope_origin(catalog.expect("scope exists"), ITEM_CLASSES_SCOPE, &[id]),
                )),
                ScopedLookup::Unowned | ScopedLookup::Unresolved => ScopedNameResult::Unresolved,
            };
        }

        if let GameNameRequest::Monster { id, name } = request {
            if lang == SOURCE_LANGUAGE || name.is_empty() {
                return ScopedNameResult::Unowned;
            }
            let Some(id) = id.as_deref().filter(|s| !s.is_empty()) else {
                return ScopedNameResult::Unresolved;
            };
            for code in chain {
                let Some(source) = self.catalogs.get(code) else {
                    continue;
                };
                match scoped_name(source.scopes.get(MONSTER_SCOPE), id, name) {
                    ScopedLookup::Unresolved if lang == "zh-CN" && code == lang => continue,
                    ScopedLookup::Unresolved => return ScopedNameResult::Unresolved,
                    ScopedLookup::Resolved(text) => {
                        return ScopedNameResult::Resolved(LocalizedText {
                            text: text.to_string(),
                            origin: scope_origin(source, MONSTER_SCOPE, &[id]),
                            script_convert: code != lang,
                            mentions: Vec::new(),
                        });
                    }
                    ScopedLookup::Unowned => {}
                }
            }
            return ScopedNameResult::Unresolved;
        }

        let name = request.name();
        let Some(catalog) = self.catalogs.get(lang) else {
            return ScopedNameResult::Unowned;
        };
        if name.is_empty() {
            return ScopedNameResult::Unowned;
        }
        match request {
            GameNameRequest::Passive { id, name } => {
                match scoped_name(catalog.scopes.get(PASSIVE_SCOPE), id, name) {
                    ScopedLookup::Unowned => ScopedNameResult::Unowned,
                    ScopedLookup::Unresolved => ScopedNameResult::Unresolved,
                    ScopedLookup::Resolved(text) => {
                        ScopedNameResult::Resolved(LocalizedText::plain(
                            text,
                            scope_origin(catalog, PASSIVE_SCOPE, &[id.as_str()]),
                        ))
                    }
                }
            }
            GameNameRequest::ItemClass { name, .. } => {
                let key = normalize_item_class_key(name);
                let Some(scope) = catalog.scopes.get(ITEM_CLASSES_SCOPE) else {
                    return ScopedNameResult::Unowned;
                };
                let matches: Vec<(&str, &Option<String>)> = scope
                    .iter()
                    .filter(|(_, pair)| {
                        pair[0]
                            .as_deref()
                            .is_some_and(|en| normalize_item_class_key(en) == key)
                    })
                    .map(|(id, pair)| (id.as_str(), &pair[1]))
                    .collect();
                if matches.is_empty() {
                    return ScopedNameResult::Unowned;
                }
                let unique: BTreeSet<Option<&str>> =
                    matches.iter().map(|(_, tr)| tr.as_deref()).collect();
                if unique.len() == 1
                    && let Some(text) = matches[0].1.as_deref().filter(|t| !t.is_empty())
                {
                    let ids: Vec<&str> = matches.iter().map(|(id, _)| *id).collect();
                    ScopedNameResult::Resolved(LocalizedText::plain(
                        text,
                        scope_origin(catalog, ITEM_CLASSES_SCOPE, &ids),
                    ))
                } else {
                    ScopedNameResult::Unresolved
                }
            }
            GameNameRequest::Base { name, id: Some(id) } => {
                let Some(id) = id.as_deref().filter(|id| {
                    self.base_ids
                        .get(name)
                        .is_some_and(|ids| ids.iter().any(|base| base == id))
                }) else {
                    return ScopedNameResult::Unresolved;
                };
                match scoped_name(catalog.scopes.get(BASE_ITEMS_SCOPE), id, name) {
                    ScopedLookup::Resolved(text) => ScopedNameResult::Resolved(
                        LocalizedText::plain(text, scope_origin(catalog, BASE_ITEMS_SCOPE, &[id])),
                    ),
                    _ => ScopedNameResult::Unresolved,
                }
            }
            GameNameRequest::Base { name, id: None } => {
                let Some(scope) = catalog.scopes.get(BASE_ITEMS_SCOPE) else {
                    return ScopedNameResult::Unowned;
                };
                let ids: Vec<&str> = self
                    .base_ids
                    .get(name)
                    .map(|list| list.iter().map(String::as_str).collect())
                    .unwrap_or_default();
                match linked_name(scope, &ids, name) {
                    LinkedName::Unowned => ScopedNameResult::Unowned,
                    LinkedName::Unresolved => ScopedNameResult::Unresolved,
                    LinkedName::Resolved(text) => {
                        let owned_ids: Vec<&str> = ids
                            .into_iter()
                            .filter(|id| scope.contains_key(*id))
                            .collect();
                        ScopedNameResult::Resolved(LocalizedText::plain(
                            text,
                            scope_origin(catalog, BASE_ITEMS_SCOPE, &owned_ids),
                        ))
                    }
                }
            }
            GameNameRequest::Monster { .. } => unreachable!("handled above"),
        }
    }

    /// Localizes a batch of id-scoped game name requests (`passive`, `base`,
    /// `itemClass`, `monster`), falling back to the line-localization path only
    /// where the catalog does not own the name (or only holds a supplement that
    /// yields to an official text-path translation).
    pub fn localize_names_detailed(
        &self,
        session: &mut LocaleSession,
        requests: &[GameNameRequest],
        lang: &str,
    ) -> Vec<LocalizedText> {
        if lang == SOURCE_LANGUAGE || requests.is_empty() {
            return requests
                .iter()
                .map(|req| LocalizedText::plain(req.name(), None))
                .collect();
        }
        let chain = Self::game_text_chain(session, lang);
        self.localize_names_with(requests, lang, &chain, |pending| {
            self.localize_lines_detailed(session, pending, lang)
        })
    }

    pub(crate) fn localize_names_with(
        &self,
        requests: &[GameNameRequest],
        lang: &str,
        chain: &[String],
        translate_pending: impl FnOnce(&[String]) -> Vec<LocalizedText>,
    ) -> Vec<LocalizedText> {
        let scoped: Vec<ScopedNameResult> = requests
            .iter()
            .map(|req| self.resolve_scoped_name(req, lang, chain))
            .collect();
        let mut needs_text_path = Vec::with_capacity(requests.len());
        let mut pending = Vec::new();
        let mut pending_seen = HashSet::new();
        for (req, result) in requests.iter().zip(&scoped) {
            let strict_item = matches!(req, GameNameRequest::Base { id: Some(_), .. })
                || (self.item_classes.is_some()
                    && matches!(req, GameNameRequest::ItemClass { id: Some(_), .. }));
            let is_monster = matches!(req, GameNameRequest::Monster { .. });
            let takes_text = !strict_item
                && match result {
                    ScopedNameResult::Unowned => true,
                    ScopedNameResult::Resolved(item) => !is_monster && item.origin.is_some(),
                    ScopedNameResult::Unresolved => false,
                };
            needs_text_path.push(takes_text);
            if takes_text && pending_seen.insert(req.name().to_string()) {
                pending.push(req.name().to_string());
            }
        }
        let rendered_by_name: HashMap<String, LocalizedText> = if pending.is_empty() {
            HashMap::new()
        } else {
            let translated = translate_pending(&pending);
            pending.into_iter().zip(translated).collect()
        };

        requests
            .iter()
            .zip(scoped)
            .zip(needs_text_path)
            .map(|((req, record), takes_text)| {
                let english = || LocalizedText::plain(req.name(), None);
                let rendered = if takes_text {
                    Some(
                        rendered_by_name
                            .get(req.name())
                            .cloned()
                            .unwrap_or_else(english),
                    )
                } else {
                    None
                };
                match record {
                    ScopedNameResult::Unowned => rendered.unwrap_or_else(english),
                    ScopedNameResult::Unresolved => english(),
                    ScopedNameResult::Resolved(item) => match rendered {
                        Some(r) if r.origin.is_none() && r.text != req.name() => r,
                        _ => item,
                    },
                }
            })
            .collect()
    }
}
