//! pobr-gamedata: runtime loader for the stored, adapted JSON
//! (`data/<poe_version>/`).
//!
//! This is the data system's **sole layer that holds file I/O** —
//! `pobr-data` (pure definitions) and `pobr-core` (pure calc) both stay
//! zero-I/O. This crate uses serde to deserialize `data/<version>/`'s
//! minimal JSON into [`pobr_data::catalog`] types, for the layers above to
//! consume as needed.
//!
//! Module breakdown:
//! - [`manifest`]: manifest loading and sealed snapshot validation;
//! - [`paths`]: locates a domain's file across the three directory layers
//!   (`base/` first, falling back to the version root for compatibility
//!   with the old layout);
//! - [`overlay`]: the deterministic base→overlay merge engine;
//! - [`ruleset`]: the `RuleSet` aggregation entry-point skeleton (for
//!   pobr-build to inject into pobr-core);
//! - [`domains`]: per-domain loaders for the nine tables (currently empty
//!   shells).

pub mod domains;
mod identity;
#[cfg(not(target_arch = "wasm32"))]
pub mod lock_receipt;
pub mod manifest;
pub mod overlay;
pub mod pack;
pub mod paths;
pub mod resolve;
pub mod ruleset;
#[cfg(any(test, feature = "test-pins"))]
pub mod test_pins;
mod tree_version;
pub use resolve::{
    DataSourceKind, ResolveEnv, ResolveOptions, ResolvedDataLocation, resolve_data_location,
    resolve_data_location_with_env,
};
pub use tree_version::{CURRENT_TREE_VERSION, supported_build_tree};

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use pobr_data::catalog::{
    BaseItemDef, CostTypeDef, DataManifest, GrantedEffectDef, ModDef, PassiveNodeDef,
    PassiveTreeMeta, SkillGemDef, SkillLevelDef, SkillStatSetDef, StatDef,
};

pub use identity::DataIdentity;
pub use manifest::sha256_hex;
pub use overlay::{MergeError, merge};
pub use ruleset::RuleSet;

/// Deserialize a JSON value via `SliceRead` so `serde_json::Value`'s `Deserializer`
/// is not monomorphized alongside `from_slice` in WASM builds.
pub(crate) fn from_json_value<T: serde::de::DeserializeOwned>(
    value: &serde_json::Value,
) -> Result<T, serde_json::Error> {
    let bytes = serde_json::to_vec(value)?;
    serde_json::from_slice(&bytes)
}

/// The refusal for a pack without `base/active_skill_types.json`.
pub const MISSING_SKILL_TYPES: &str =
    "data contract 1.1 package required: base/active_skill_types.json";

/// A load error.
#[derive(Debug)]
pub enum LoadError {
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    Parse {
        path: PathBuf,
        source: serde_json::Error,
    },
    /// An overlay merge failed (e.g. `skill_overrides.json` names a stat
    /// the consumer hasn't wired up).
    Overlay {
        path: PathBuf,
        message: String,
    },
    /// A snapshot contradicts its declared schema, inventory or file digests.
    Integrity {
        path: PathBuf,
        message: String,
    },
    UnknownTreeVersion {
        data_version: String,
    },
    TreeVersionMismatch {
        data_version: String,
        expected: &'static str,
        actual: String,
    },
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "failed to read {}: {source}", path.display()),
            Self::Parse { path, source } => {
                write!(f, "failed to parse {}: {source}", path.display())
            }
            Self::Overlay { path, message } => {
                write!(f, "failed to apply overlay {}: {message}", path.display())
            }
            Self::Integrity { path, message } => {
                write!(f, "invalid data snapshot {}: {message}", path.display())
            }
            Self::UnknownTreeVersion { data_version } => write!(
                f,
                "unknown_tree_version: no passive-tree label is registered for game version {data_version}"
            ),
            Self::TreeVersionMismatch {
                data_version,
                expected,
                actual,
            } => write!(
                f,
                "tree_version_mismatch: game version {data_version} maps to {expected}, but passive_jewels.json declares {actual}"
            ),
        }
    }
}

impl std::error::Error for LoadError {}

/// The in-memory backend's file table.
///
/// A browser holds the whole pack as bytes beside everything parsed from it, and a
/// WebAssembly memory never shrinks, so what is resident at the peak stays committed for the
/// life of the page. A loader that has parsed a file and will not read it again can
/// [`GameData::release_domain`] it: the entry keeps its place (the keys are the inventory
/// identity and enumeration read) and loses its bytes. Reading a released file is a bug in
/// whoever released it, so it never reads as a missing file that a consumer may degrade on:
/// it panics in a debug build and is an error otherwise.
#[derive(Debug)]
struct MemoryFiles {
    entries: std::sync::Mutex<std::collections::BTreeMap<String, MemoryEntry>>,
    /// Whether [`GameData::release_domain`] releases anything; a table staged without
    /// asking for it keeps every file, as every other loader of it expects.
    release_consumed: bool,
}

#[derive(Debug)]
enum MemoryEntry {
    Present(std::sync::Arc<Vec<u8>>),
    Released,
}

impl MemoryFiles {
    fn new(files: std::collections::BTreeMap<String, Vec<u8>>, release_consumed: bool) -> Self {
        let entries = files
            .into_iter()
            .map(|(key, bytes)| (key, MemoryEntry::Present(std::sync::Arc::new(bytes))))
            .collect();
        Self {
            entries: std::sync::Mutex::new(entries),
            release_consumed,
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, std::collections::BTreeMap<String, MemoryEntry>> {
        // A panic while the table was locked leaves it intact: entries are only replaced.
        self.entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn keys(&self) -> Vec<String> {
        self.lock().keys().cloned().collect()
    }

    fn contains_key(&self, key: &str) -> bool {
        self.lock().contains_key(key)
    }

    fn release(&self, key: &str) {
        if !self.release_consumed {
            return;
        }
        if let Some(entry) = self.lock().get_mut(key) {
            *entry = MemoryEntry::Released;
        }
    }
}

/// The bytes of a data file: owned when read from disk, shared when lent by the in-memory
/// table, which may release its own copy while a loader is still parsing this one.
pub(crate) enum FileBytes {
    Owned(Vec<u8>),
    Shared(std::sync::Arc<Vec<u8>>),
}

impl std::ops::Deref for FileBytes {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        match self {
            Self::Owned(bytes) => bytes,
            Self::Shared(bytes) => bytes,
        }
    }
}

/// A loader pointed at a PoE2 version's data directory
/// (`data/<poe_version>/`).
///
/// Two backends:
/// - **filesystem** ([`GameData::new`]): `root` points at an on-disk
///   version directory, the default;
/// - **in-memory** ([`GameData::from_memory`]): every file is injected up
///   front by the caller as `relative path -> bytes`, with zero file I/O
///   after that — for filesystem-less environments like wasm (the JS side
///   fetches the data files and passes them in).
///
/// The backing snapshot must remain unchanged for the loader's lifetime.
/// Manifest validation (including absence or failure) is cached on first
/// domain access and shared by clones. After replacing or repairing files,
/// construct a new loader. Schema 3 exposes only inventoried snapshot files;
/// shared `overlay-common` remains a separate layer.
#[derive(Debug, Clone)]
pub struct GameData {
    root: PathBuf,
    /// The in-memory file table (`Some` = the in-memory backend). Keys are
    /// paths relative to the version directory, always using forward
    /// slashes (e.g. `base/stats.json`, `overlay/uniques.json`).
    files: Option<std::sync::Arc<MemoryFiles>>,
    /// Validation and inventory are fixed on first access, shared by clones.
    /// Create a new loader after replacing a snapshot on disk.
    snapshot: std::sync::Arc<std::sync::OnceLock<Result<Option<DataManifest>, String>>>,
    /// Effective input-pack fingerprint, fixed on first request and shared by clones.
    identity: std::sync::Arc<std::sync::OnceLock<Result<DataIdentity, String>>>,
    skill_type_table: std::sync::Arc<std::sync::OnceLock<pobr_data::skill::SkillTypeTable>>,
    tree_version: std::sync::Arc<std::sync::OnceLock<&'static str>>,
    /// The caller has already compared every inventoried file with its manifest
    /// digest ([`Self::from_memory_prechecked`]), so validation skips that
    /// comparison.
    prechecked: bool,
}

impl GameData {
    /// Points at a version directory, e.g. `data/<version>`.
    pub fn new(version_dir: impl Into<PathBuf>) -> Self {
        Self {
            root: version_dir.into(),
            files: None,
            snapshot: Default::default(),
            identity: Default::default(),
            skill_type_table: Default::default(),
            tree_version: Default::default(),
            prechecked: false,
        }
    }

    /// The in-memory backend: `files` maps a path relative to the version
    /// directory (forward slashes) to its file contents.
    ///
    /// Every domain load afterward queries this table instead of touching
    /// the filesystem; a file missing from the table has the same
    /// semantics as a file missing from disk ([`LoadError::Io`]'s
    /// NotFound — the consumer's missing-table degradation still applies).
    pub fn from_memory(files: std::collections::BTreeMap<String, Vec<u8>>) -> Self {
        Self::memory(files, false, false)
    }

    fn memory(
        files: std::collections::BTreeMap<String, Vec<u8>>,
        prechecked: bool,
        release_consumed: bool,
    ) -> Self {
        Self {
            root: PathBuf::from("<memory>"),
            files: Some(std::sync::Arc::new(MemoryFiles::new(
                files,
                release_consumed,
            ))),
            snapshot: Default::default(),
            identity: Default::default(),
            skill_type_table: Default::default(),
            tree_version: Default::default(),
            prechecked,
        }
    }

    /// [`Self::from_memory`] (or [`Self::from_memory_prechecked`], by `prechecked`) for a
    /// table whose loaders may let go of a file once they have parsed it
    /// ([`Self::release_domain`]), so the bytes of a pack are not resident beside everything
    /// parsed from them. Reading a released file is a bug, and says so.
    pub fn from_memory_releasing(
        files: std::collections::BTreeMap<String, Vec<u8>>,
        prechecked: bool,
    ) -> Self {
        Self::memory(files, prechecked, true)
    }

    /// [`Self::from_memory`] for files whose digests the caller has already compared
    /// with the snapshot manifest's.
    ///
    /// Hashing a data pack takes about 180 ms in WASM, which has no SHA instructions,
    /// and the browser's own SHA-256 does the same work several times faster. Everything
    /// else of manifest validation still runs here (schema, inventory, safe paths,
    /// digest format, every listed file present); only the byte comparison is left to
    /// the caller, who must have made it against this manifest's digests. The pack's
    /// identity is unchanged: it is built from the manifest's digests, not from hashing.
    pub fn from_memory_prechecked(files: std::collections::BTreeMap<String, Vec<u8>>) -> Self {
        Self::memory(files, true, false)
    }

    /// Reduces a path (possibly carrying the `root` prefix) to an
    /// in-memory table key.
    fn memory_key(&self, path: &Path) -> String {
        let rel = path.trim_prefix(&self.root);
        rel.to_string_lossy().replace('\\', "/")
    }

    /// Reads a data file's bytes (dispatched by backend). Memory data is lent, not
    /// copied: a data pack is tens of megabytes and every domain, the manifest check
    /// and the identity digest each read their files.
    pub(crate) fn read_bytes(&self, path: &Path) -> Result<FileBytes, std::io::Error> {
        match &self.files {
            Some(table) => {
                let key = self.memory_key(path);
                match table.lock().get(&key) {
                    Some(MemoryEntry::Present(bytes)) => Ok(FileBytes::Shared(bytes.clone())),
                    Some(MemoryEntry::Released) => {
                        let message = format!("data file {key} was read after it was released");
                        debug_assert!(false, "{message}");
                        Err(std::io::Error::other(message))
                    }
                    None => Err(std::io::Error::new(
                        std::io::ErrorKind::NotFound,
                        "file not in memory data",
                    )),
                }
            }
            None => fs::read(path).map(FileBytes::Owned),
        }
    }

    /// Lets go of a domain's file once its loader has parsed it and nothing reads it again
    /// (`rel` as for a domain load: under `base/`, else at the version root). A table not
    /// staged with [`Self::from_memory_releasing`], and the filesystem backend, keep it.
    pub fn release_domain(&self, rel: &str) {
        let Some(table) = &self.files else { return };
        let path = self.domain_path(rel);
        if table.release_consumed {
            // What reads a pack's bytes more than once (the manifest check and the identity
            // digest) is settled and cached first, so it never needs a released file.
            let _ = self.validate_manifest();
            let _ = self.identity();
        }
        table.release(&self.memory_key(&path));
    }

    /// Checks whether a data file exists (dispatched by backend; used by
    /// `domain_path` / the patch layer's probing).
    pub(crate) fn file_exists(&self, path: &Path) -> bool {
        match self.snapshot_allows(path) {
            Ok(false) => return false,
            // Let the following load report an invalid snapshot instead of
            // silently taking an optional-domain fallback.
            Err(_) => return true,
            Ok(true) => {}
        }
        match &self.files {
            // A released file still exists: it must not read as missing.
            Some(table) => table.contains_key(&self.memory_key(path)),
            None => path.is_file(),
        }
    }

    /// The version directory root (where `manifest.json` / `i18n/` live).
    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    /// Loads JSON from an absolute/already-resolved path, and layers the
    /// **user patch layer** on top of it (if present).
    ///
    /// A user patch: put custom JSON under
    /// `data/<version>/patch/<path relative to the version root, mirroring its structure>`
    /// (e.g. `patch/base/mods.json`, `patch/overlay/uniques.json`); at load
    /// time it's layered on top of the official data per [`merge`]'s rules
    /// (object keys override / arrays merge by `id` / scalars override).
    /// This is a **user-facing extension layer** on top of base→overlay —
    /// adding a JSON file is enough to add/change a mod, exclusivity, or
    /// config, without touching code or official data; a missing patch
    /// directory means pure official data (backward compatible).
    pub(crate) fn load_json_at<T: for<'de> serde::Deserialize<'de>>(
        &self,
        path: PathBuf,
    ) -> Result<T, LoadError> {
        if !self.snapshot_allows(&path)? {
            return Err(LoadError::Io {
                path,
                source: std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "file not in snapshot inventory",
                ),
            });
        }
        let bytes = self.read_bytes(&path).map_err(|source| LoadError::Io {
            path: path.clone(),
            source,
        })?;
        // User patch: patch/<path relative to the version root>; mirrored by
        // relative structure to avoid filename collisions (both base/ and
        // i18n/ have a base_items.json).
        if let Ok(rel) = path.strip_prefix(&self.root) {
            let patch_path = self.root.join("patch").join(rel);
            if self.file_exists(&patch_path) {
                let base_val: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|source| LoadError::Parse {
                        path: path.clone(),
                        source,
                    })?;
                let patch_bytes = self
                    .read_bytes(&patch_path)
                    .map_err(|source| LoadError::Io {
                        path: patch_path.clone(),
                        source,
                    })?;
                let patch_val: serde_json::Value =
                    serde_json::from_slice(&patch_bytes).map_err(|source| LoadError::Parse {
                        path: patch_path.clone(),
                        source,
                    })?;
                let merged = merge(base_val, patch_val).map_err(|e| LoadError::Overlay {
                    path: patch_path,
                    message: e.to_string(),
                })?;
                return from_json_value(&merged)
                    .map_err(|source| LoadError::Parse { path, source });
            }
        }
        serde_json::from_slice(&bytes).map_err(|source| LoadError::Parse { path, source })
    }

    /// Loads a data domain's JSON (`base/` first, falling back to the
    /// version root, see [`paths`]).
    fn load_domain<T: for<'de> serde::Deserialize<'de>>(&self, rel: &str) -> Result<T, LoadError> {
        self.load_json_at(self.domain_path(rel))
    }

    /// Loads base item definitions (English canonical names), and merges
    /// `overlay/base_item_overrides.json`'s base overrides (a shield's
    /// `block_chance` / a sceptre's `spirit` — the `.dat` table's bundle
    /// was pruned by the CDN, so this falls back to vendor
    /// `Data/Bases`-extracted data) onto the plain base data (absent
    /// overlay = plain base, see [`domains::base_item_overrides`]).
    pub fn base_items(&self) -> Result<Vec<BaseItemDef>, LoadError> {
        let mut bases: Vec<BaseItemDef> = self.load_domain("base_items.json")?;
        if let Some(overrides) = self.base_item_overrides()? {
            domains::base_item_overrides::apply_base_item_overrides(&mut bases, &overrides);
        }
        Ok(bases)
    }

    /// Validates `lang` and `file` as safe single path segments and returns `i18n/<lang>/<file>`.
    fn locale_path(&self, lang: &str, file: &str) -> Result<PathBuf, LoadError> {
        if !is_safe_path_segment(lang) || !is_safe_path_segment(file) {
            return Err(LoadError::Io {
                path: self.root.join("i18n"),
                source: std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    format!("unsafe locale path segment: lang={lang:?}, file={file:?}"),
                ),
            });
        }
        Ok(self.root.join("i18n").join(lang).join(file))
    }

    /// Loads the item base-name sidecar for a language (`id -> localized name`).
    pub fn base_item_names(
        &self,
        lang: &str,
    ) -> Result<std::collections::BTreeMap<String, String>, LoadError> {
        self.load_json_at(self.locale_path(lang, "base_items.json")?)
    }

    /// Loads a word-for-word translation sidecar for a language
    /// (`i18n/<lang>/<file>`, English name → localized name). Returns an
    /// empty map when the file is missing (an old data pack) — the
    /// consumer degrades to "no word translation".
    fn name_sidecar(
        &self,
        lang: &str,
        file: &str,
    ) -> Result<std::collections::BTreeMap<String, String>, LoadError> {
        Ok(self.locale_file(lang, file)?.unwrap_or_default())
    }

    /// The languages the data pack provides, in a fixed order: the
    /// manifest's `languages`, or, for a pack without a manifest, the
    /// `i18n/<lang>/` directories present (sorted). Empty when the snapshot
    /// is invalid.
    pub fn languages(&self) -> Vec<String> {
        match self.snapshot_manifest() {
            Ok(Some(manifest)) => return manifest.languages.clone(),
            Ok(None) => {}
            Err(_) => return Vec::new(),
        }
        let mut found: Vec<String> = match &self.files {
            Some(table) => table
                .keys()
                .iter()
                .filter_map(|key| {
                    let (lang, file) = key.strip_prefix("i18n/")?.split_once('/')?;
                    (!file.is_empty()).then(|| lang.to_string())
                })
                .collect(),
            None => fs::read_dir(self.root.join("i18n"))
                .into_iter()
                .flatten()
                .filter_map(|entry| {
                    let entry = entry.ok()?;
                    entry.file_type().ok()?.is_dir().then_some(())?;
                    entry.file_name().into_string().ok()
                })
                .collect(),
        };
        found.sort_unstable();
        found.dedup();
        found
    }

    /// Loads one file of a language's package (`i18n/<lang>/<file>`, with
    /// the user patch layer). Returns `Ok(None)` when the package has no such
    /// file; other I/O / parse errors propagate.
    pub fn locale_file<T: for<'de> serde::Deserialize<'de>>(
        &self,
        lang: &str,
        file: &str,
    ) -> Result<Option<T>, LoadError> {
        let path = self.locale_path(lang, file)?;
        match self.load_json_at(path) {
            Ok(value) => Ok(Some(value)),
            Err(LoadError::Io { ref source, .. })
                if source.kind() == std::io::ErrorKind::NotFound =>
            {
                Ok(None)
            }
            Err(e) => Err(e),
        }
    }

    /// Word-for-word translation table (transcribed from GGG's Words
    /// table: unique item names and other proper nouns).
    pub fn word_names(
        &self,
        lang: &str,
    ) -> Result<std::collections::BTreeMap<String, String>, LoadError> {
        self.name_sidecar(lang, "words.json")
    }

    /// Passive-node-name translation table (transcribed from GGG's
    /// PassiveSkills table's Name column).
    pub fn passive_node_names(
        &self,
        lang: &str,
    ) -> Result<std::collections::BTreeMap<String, String>, LoadError> {
        self.name_sidecar(lang, "passive_names.json")
    }

    /// Affix-name translation table (transcribed from GGG's Mods table's
    /// Name column; used to compose translated magic-item names from
    /// prefix + suffix).
    pub fn affix_names(
        &self,
        lang: &str,
    ) -> Result<std::collections::BTreeMap<String, String>, LoadError> {
        self.name_sidecar(lang, "mods.json")
    }

    /// Word list for composing RARE random names (prefix word/suffix word
    /// → a short localized noun; used for two-word name translation).
    pub fn rare_name_words(
        &self,
        lang: &str,
    ) -> Result<std::collections::BTreeMap<String, String>, LoadError> {
        self.name_sidecar(lang, "rare_words.json")
    }

    /// Loads the stat registry (id / is_local / semantic / category).
    pub fn stats(&self) -> Result<Vec<StatDef>, LoadError> {
        self.load_domain("stats.json")
    }

    /// Loads mod pool definitions (Stat foreign keys already resolved to
    /// stable stat ids, roll ranges already merged in).
    pub fn mods(&self) -> Result<Vec<ModDef>, LoadError> {
        self.load_domain("mods.json")
    }

    /// Loads the StatDescriptions overlay (stat_id → canonical English
    /// template lines, `overlay/stat_descriptions.json`). Returns `Ok(None)`
    /// when the overlay is missing (an old data pack) — consumers (mod
    /// tier inference, etc.) degrade to "no template index".
    pub fn stat_descriptions(
        &self,
    ) -> Result<Option<pobr_data::catalog::stat_descriptions::StatDescriptionsDef>, LoadError> {
        let path = self.overlay_path("stat_descriptions.json");
        if !self.file_exists(&path) {
            return Ok(None);
        }
        self.load_json_at(path).map(Some)
    }

    /// Loads the affix-name table for a language (`English affix name ->
    /// localized name`, the same file as [`Self::affix_names`]).
    pub fn mod_names(
        &self,
        lang: &str,
    ) -> Result<std::collections::BTreeMap<String, String>, LoadError> {
        self.load_json_at(self.locale_path(lang, "mods.json")?)
    }

    /// Loads skill gem definitions (identity taken from the base id). A
    /// gem comes with the game's gem → granted-effect edge
    /// (`granted_effect_id` / `additional_granted_effect_ids`) and tags. A
    /// snapshot adapted before the adapter joined the game's `GemEffects`
    /// table has neither: its edges are merged in by `gem_id` from
    /// `overlay/gem_effects.json` (projected by `tools/pobr-pack` from target
    /// `SkillGems`/`GemEffects`/`GrantedEffects` + `rules/policies/gem-effects.json`),
    /// which says the same as the game's table for the gems both list.
    pub fn skill_gems(&self) -> Result<Vec<SkillGemDef>, LoadError> {
        let mut gems: Vec<SkillGemDef> = self.load_domain("skill_gems.json")?;
        if let Some(effects) = self.gem_effects()? {
            let by_gem: std::collections::BTreeMap<&str, &pobr_data::catalog::GemEffectDef> =
                effects
                    .gems
                    .iter()
                    .map(|g| (g.gem_id.as_str(), g))
                    .collect();
            for gem in &mut gems {
                if let Some(link) = by_gem.get(gem.id.as_str()) {
                    gem.granted_effect_id = Some(link.granted_effect_id.clone());
                    gem.additional_granted_effect_ids = link.additional_granted_effect_ids.clone();
                }
                // The gem isn't in the overlay → it keeps what the base
                // data says of it, no error.
            }
        }
        Ok(gems)
    }

    /// Loads granted-effect definitions (including the resolved
    /// active-skill link plus the StatSet/CostTypes indices).
    ///
    /// At load time, merges `overlay/granted_effect_minions.json` (the
    /// gem → minion foreign-key sidecar) onto the base data: matched by
    /// `effect_id`, folding in `minion_list` / `add_minion_list` /
    /// `minion_uses` / `minion_has_item_set` / `ignore_minion_types` (the base
    /// `granted_effects.json` doesn't have these fields; a missing overlay
    /// file leaves them empty/false, backward compatible).
    pub fn granted_effects(&self) -> Result<Vec<GrantedEffectDef>, LoadError> {
        let mut effects: Vec<GrantedEffectDef> = self.load_domain("granted_effects.json")?;
        if let Some(minions) = self.granted_effect_minions()? {
            let mut by_id: std::collections::HashMap<&str, &_> = std::collections::HashMap::new();
            for entry in &minions.entries {
                by_id.insert(entry.effect_id.as_str(), entry);
            }
            for effect in &mut effects {
                if let Some(entry) = by_id.get(effect.id.as_str()) {
                    effect.minion_list = entry.minion_list.clone();
                    effect.add_minion_list = entry.add_minion_list.clone();
                    effect.minion_uses = entry.minion_uses.clone();
                    effect.minion_has_item_set = entry.minion_has_item_set;
                    effect.ignore_minion_types = entry.ignore_minion_types;
                }
            }
        }
        Ok(effects)
    }

    /// Loads granted effects' per-level parameters
    /// (`granted_effect_id -> ascending level array`, cost/cooldown/attack
    /// time), and merges `overlay/skill_overrides.json`'s per-level
    /// override values (crit_chance / attack_speed_multiplier /
    /// base_multiplier — PoB2-derived compatibility data, columns missing
    /// from the base game facts) onto the plain base data (absent overlay = plain
    /// base, see [`domains::skill_overrides`]).
    pub fn granted_effect_levels(
        &self,
    ) -> Result<std::collections::BTreeMap<String, Vec<SkillLevelDef>>, LoadError> {
        let mut levels = self.load_domain("granted_effect_levels.json")?;
        if let Some(overrides) = self.skill_overrides()? {
            domains::skill_overrides::apply_level_overrides(&mut levels, &overrides).map_err(
                |message| LoadError::Overlay {
                    path: self.overlay_path("skill_overrides.json"),
                    message,
                },
            )?;
        }
        Ok(levels)
    }

    /// Loads granted effects' **multi-statSet per-level stat sets** (an
    /// array sorted by effect id, each item = the primary set plus
    /// additional sets). Returns an empty Vec when absent (an old data
    /// pack without this domain), backward compatible. Two overlays are
    /// merged onto the plain base data here:
    /// - `skill_overrides.json`'s statSet-level override values
    ///   (skill_attack_speed_more, a constant baseMod built into PoB2, not
    ///   in the GGG `.dat`);
    /// - `stat_set_labels.json`'s compatibility export index and fallback
    ///   form labels for snapshots without native labels;
    /// - `skill_overrides.json`'s dotIs* booleans (merged after labels,
    ///   since locating the set depends on the vendor index).
    pub fn skill_stat_sets(&self) -> Result<Vec<SkillStatSetDef>, LoadError> {
        let mut sets = match self
            .load_domain::<Vec<SkillStatSetDef>>("granted_effect_stat_sets.json")
        {
            Ok(v) => v,
            Err(LoadError::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => {
                Vec::new()
            }
            Err(e) => return Err(e),
        };
        let overrides = self.skill_overrides()?;
        if let Some(overrides) = &overrides {
            domains::skill_overrides::apply_stat_set_overrides(&mut sets, overrides).map_err(
                |message| LoadError::Overlay {
                    path: self.overlay_path("skill_overrides.json"),
                    message,
                },
            )?;
        }
        if let Some(labels) = self.stat_set_labels()? {
            // (skill, set_id) → (vendor export index, label).
            let by_key: std::collections::BTreeMap<(&str, &str), (u32, &str)> = labels
                .labels
                .iter()
                .map(|l| {
                    (
                        (l.skill.as_str(), l.set_id.as_str()),
                        (l.set_index, l.label.as_str()),
                    )
                })
                .collect();
            for def in &mut sets {
                let mut matched_any = false;
                for set in &mut def.sets {
                    if let Some(&(idx, label)) =
                        by_key.get(&(def.effect_id.as_str(), set.set_id.as_str()))
                    {
                        set.vendor_set_index = Some(idx);
                        if set.label.is_none() {
                            set.label = Some(label.to_string());
                        }
                        matched_any = true;
                    }
                }
                // Effects absent from the label sidecar carry native GGG labels;
                // assign 1-based ordinals to their primary and non-Hidden labeled
                // sets so multi-form skills remain selectable while Hidden sets
                // stay unindexed.
                if !matched_any {
                    let mut next = 1u32;
                    for (pos, set) in def.sets.iter_mut().enumerate() {
                        if pos == 0 || set.label.as_deref().is_some_and(|label| label != "Hidden") {
                            set.vendor_set_index = Some(next);
                            next += 1;
                        }
                    }
                }
            }
        }
        // The dotIs* booleans must be merged after the labels merge — set
        // lookup depends on the `vendor_set_index` just backfilled above
        // (an overlay entry's `stat_set` is vendor's statSets index).
        if let Some(overrides) = &overrides {
            domains::skill_overrides::apply_dot_flag_overrides(&mut sets, overrides).map_err(
                |message| LoadError::Overlay {
                    path: self.overlay_path("skill_overrides.json"),
                    message,
                },
            )?;
            // Implicit stats: same set-lookup semantics as dotIs* (depends
            // on the vendor index backfilled by the labels merge), so also
            // merged after labels.
            domains::skill_overrides::apply_implicit_stat_overrides(&mut sets, overrides).map_err(
                |message| LoadError::Overlay {
                    path: self.overlay_path("skill_overrides.json"),
                    message,
                },
            )?;
        }
        Ok(sets)
    }

    /// Loads the skill cost-resource-type table (ascending by index, the
    /// FK target of [`GrantedEffectDef::cost_types`]). Returns an empty Vec
    /// when absent (an old data pack without this domain), backward compatible.
    pub fn cost_types(&self) -> Result<Vec<CostTypeDef>, LoadError> {
        match self.load_domain::<Vec<CostTypeDef>>("cost_types.json") {
            Ok(v) => Ok(v),
            Err(LoadError::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => {
                Ok(Vec::new())
            }
            Err(e) => Err(e),
        }
    }

    /// Loads the game's `ActiveSkillType` table (`base/active_skill_types.json`,
    /// the skill type names rules and build codes use). Data contract 1.1
    /// packages carry it; a pack without it is refused, because the engine
    /// has no copy of the table to fall back on.
    pub fn active_skill_types(
        &self,
    ) -> Result<pobr_data::catalog::skill_types::ActiveSkillTypesDef, LoadError> {
        match self.load_domain("active_skill_types.json") {
            Err(LoadError::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => {
                Err(LoadError::Integrity {
                    path: self.root().join("base/active_skill_types.json"),
                    message: format!(
                        "{MISSING_SKILL_TYPES}: pin a data package built for this PoBR \
                         build in pipeline/data.lock.json"
                    ),
                })
            }
            other => other,
        }
    }

    /// The validated skill type mapping for this snapshot, shared by its clones.
    pub fn skill_type_table(&self) -> Result<&pobr_data::skill::SkillTypeTable, LoadError> {
        if let Some(table) = self.skill_type_table.get() {
            return Ok(table);
        }
        let rows = self.active_skill_types()?;
        let table = pobr_data::skill::SkillTypeTable::new(&rows).map_err(|message| {
            LoadError::Integrity {
                path: self.domain_path("active_skill_types.json"),
                message,
            }
        })?;
        Ok(self.skill_type_table.get_or_init(|| table))
    }

    /// Named engine types absent from this snapshot.
    pub fn skill_type_diagnostics(&self) -> Result<Vec<String>, LoadError> {
        Ok(self.skill_type_table()?.diagnostics().to_vec())
    }

    /// Loads the active-skill display-name sidecar for a language
    /// (`active_skill_id -> localized name`).
    pub fn skill_names(
        &self,
        lang: &str,
    ) -> Result<std::collections::BTreeMap<String, String>, LoadError> {
        self.load_json_at(self.locale_path(lang, "skills.json")?)
    }

    /// Loads the **mod-line input translation templates** for a language
    /// (`i18n/<lang>/stat_lines.json`, Phase 7.1: template pairs mapping a
    /// localized mod line to its English canonical form). Returns
    /// `Ok(None)` when the file is missing (that language isn't stored) —
    /// consumers degrade to "no input translation for this language";
    /// other I/O / parse errors still propagate as usual.
    pub fn stat_line_templates(
        &self,
        lang: &str,
    ) -> Result<Option<Vec<pobr_data::catalog::StatLineTemplate>>, LoadError> {
        self.locale_file(lang, "stat_lines.json")
    }

    /// Loads passive tree nodes (from the adapted GGG official tree
    /// export, sorted by `skill` id).
    pub fn passive_nodes(&self) -> Result<Vec<PassiveNodeDef>, LoadError> {
        self.load_domain("passive_tree.json")
    }

    /// Loads passive tree metadata (class / ascendancy summaries).
    pub fn passive_tree_meta(&self) -> Result<PassiveTreeMeta, LoadError> {
        self.load_domain("passive_tree_meta.json")
    }

    /// Optional in historical snapshots; malformed present data is an error.
    pub fn passive_jewels(
        &self,
    ) -> Result<Option<pobr_data::catalog::passive_jewels::PassiveJewelData>, LoadError> {
        match self.load_json_at(self.overlay_path("passive_jewels.json")) {
            Ok(data) => Ok(Some(data)),
            Err(LoadError::Io { ref source, .. })
                if source.kind() == std::io::ErrorKind::NotFound =>
            {
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    /// Loads `base/jewel_tables.json` (raw physical jewel tables plus pre-resolved
    /// affinity definitions). Returns `Ok(None)` when absent on older snapshots.
    pub fn jewel_tables(&self) -> Result<Option<pobr_data::catalog::JewelTablesDef>, LoadError> {
        let path = self.domain_path("jewel_tables.json");
        if !self.file_exists(&path) {
            return Ok(None);
        }
        self.load_json_at(path).map(Some)
    }
}

/// The root of the repo's built-in data directory (`<workspace>/data`).
/// Used for tests and the default load path.
pub fn repo_data_root() -> PathBuf {
    if let Some(root) = std::env::var_os("POBR_DATA_ROOT").filter(|v| !v.is_empty()) {
        return PathBuf::from(root);
    }
    // crates/pobr-gamedata/ → two levels up is the workspace root.
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../data")
        .canonicalize()
        .unwrap_or_else(|_| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data"))
}

fn is_safe_path_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment != "."
        && segment != ".."
        && !segment.contains(['/', '\\', ':', '\0'])
}

/// Fallible counterpart to [`data_version`]: resolves the active data version
/// from `POBR_DATA_VERSION` or `<repo_data_root>/CURRENT` without panicking.
pub fn try_data_version() -> Result<String, LoadError> {
    if let Ok(v) = std::env::var("POBR_DATA_VERSION")
        && !v.trim().is_empty()
    {
        return Ok(v.trim().to_string());
    }
    let current_path = repo_data_root().join("CURRENT");
    let content = fs::read_to_string(&current_path).map_err(|source| LoadError::Io {
        path: current_path.clone(),
        source,
    })?;
    if let Some(line) = content.lines().next()
        && !line.trim().is_empty()
    {
        return Ok(line.trim().to_string());
    }
    Err(LoadError::Io {
        path: current_path,
        source: std::io::Error::new(std::io::ErrorKind::InvalidData, "CURRENT file is empty"),
    })
}

/// Runtime data version (fully discovered at the I/O layer):
/// 1. the `POBR_DATA_VERSION` environment variable;
/// 2. the `data/CURRENT` marker file (first line, trimmed, written by the
///    update script);
///
/// No version is compiled in. Without either source this panics, because any
/// built-in default would go stale with the next data update.
///
/// This is what makes "switch versions after updating data with zero code
/// changes" work: the update script just writes `data/CURRENT`, and every
/// path that reads this function follows automatically.
pub fn data_version() -> String {
    try_data_version().unwrap_or_else(|_| {
        panic!(
            "no data version: set POBR_DATA_VERSION or write {}",
            repo_data_root().join("CURRENT").display()
        )
    })
}

/// Fallible counterpart to [`current_data_dir`].
pub fn try_current_data_dir() -> Result<PathBuf, LoadError> {
    Ok(repo_data_root().join(try_data_version()?))
}

/// The currently active version's data directory
/// (`<workspace>/data/<data_version()>`).
///
/// The single runtime entry point for "which version to load" — replaces
/// the scattered `crate::current_data_dir()` calls. The version is
/// discovered by [`data_version`] (env → `data/CURRENT`).
pub fn current_data_dir() -> PathBuf {
    repo_data_root().join(data_version())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_loaders_reject_unsafe_path_segments() {
        let data = GameData::from_memory(std::collections::BTreeMap::from([(
            "i18n/zh-CN/words.json".into(),
            br#"{"a":"b"}"#.to_vec(),
        )]));

        for bad in ["", ".", "..", "../base", "zh/CN", r"zh\CN", "C:foo", "a\0b"] {
            assert!(
                matches!(
                    data.locale_file::<serde_json::Value>(bad, "words.json"),
                    Err(LoadError::Io { ref source, .. })
                        if source.kind() == std::io::ErrorKind::InvalidInput
                ),
                "bad lang {bad:?} must fail with InvalidInput"
            );
            assert!(
                matches!(
                    data.locale_file::<serde_json::Value>("zh-CN", bad),
                    Err(LoadError::Io { ref source, .. })
                        if source.kind() == std::io::ErrorKind::InvalidInput
                ),
                "bad file {bad:?} must fail with InvalidInput"
            );
            assert!(
                matches!(
                    data.base_item_names(bad),
                    Err(LoadError::Io { ref source, .. })
                        if source.kind() == std::io::ErrorKind::InvalidInput
                ),
                "base_item_names({bad:?}) must fail with InvalidInput"
            );
            assert!(
                matches!(
                    data.mod_names(bad),
                    Err(LoadError::Io { ref source, .. })
                        if source.kind() == std::io::ErrorKind::InvalidInput
                ),
                "mod_names({bad:?}) must fail with InvalidInput"
            );
            assert!(
                matches!(
                    data.skill_names(bad),
                    Err(LoadError::Io { ref source, .. })
                        if source.kind() == std::io::ErrorKind::InvalidInput
                ),
                "skill_names({bad:?}) must fail with InvalidInput"
            );
        }

        assert_eq!(
            data.word_names("zh-CN")
                .unwrap()
                .get("a")
                .map(String::as_str),
            Some("b")
        );
    }

    #[test]
    fn try_data_version_and_dir_match_infallible_wrappers() {
        let ver = try_data_version().expect("repo data/CURRENT or POBR_DATA_VERSION resolves");
        assert_eq!(ver, data_version());
        let dir = try_current_data_dir().expect("current data dir resolves");
        assert_eq!(dir, current_data_dir());
        assert!(dir.ends_with(&ver));
    }
}
