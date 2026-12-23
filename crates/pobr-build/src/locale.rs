//! Locale loading at the text boundary, through the validated game snapshot.
//!
//! The CLI prepares one checked chain up front. The WASM caller keeps a
//! session for its active snapshot and asks for individual translators or
//! name tables on demand. Neither policy changes the canonical game text.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use pobr_gamedata::{GameData, LoadError};
use pobr_i18n::{LineParser, LineRenderer, LocaleMeta, LocalePack, NameKind, PackError};
use pobr_i18n::{META_FILE, STAT_LINES_FILE};

use crate::BuildData;

/// The canonical language of the engine, which needs no translation.
pub const SOURCE_LANGUAGE: &str = "en-US";

const PARSER_NAMES: &[NameKind] = &[NameKind::BaseItem, NameKind::Word, NameKind::PassiveNode];
const RENDERER_NAMES: &[NameKind] = &[
    NameKind::BaseItem,
    NameKind::Word,
    NameKind::PassiveNode,
    NameKind::Affix,
    NameKind::RareWord,
];

type Names = BTreeMap<String, String>;

/// English, followed by the snapshot's declared locales in declaration order.
pub fn available_languages(game: &GameData) -> Vec<String> {
    with_source_language(game.languages())
}

fn with_source_language(declared: Vec<String>) -> Vec<String> {
    std::iter::once(SOURCE_LANGUAGE.to_string())
        .chain(declared.into_iter().filter(|code| code != SOURCE_LANGUAGE))
        .collect()
}

/// Errors from preparing a strict locale chain.
#[derive(Debug, thiserror::Error)]
pub enum LocaleLoadError {
    /// A snapshot or one of its tables could not be loaded.
    #[error(transparent)]
    Data(#[from] LoadError),
    /// A locale code is declared but is not valid for a locale pack.
    #[error(transparent)]
    Pack(#[from] PackError),
    /// The requested locale is not declared by the snapshot.
    #[error("unknown language {code:?}; available: {}", .available.join(", "))]
    UnknownLanguage {
        /// The requested code.
        code: String,
        /// English and the declared locales.
        available: Vec<String>,
    },
}

/// One prepared chain. The raw locale tables and English base names are
/// shared by its parser and renderer, each compiled on first use.
pub struct PreparedLocale {
    packs: Vec<LocalePack>,
    bases: Vec<(String, String)>,
    parser: OnceCell<Option<LineParser>>,
    renderer: OnceCell<Option<LineRenderer>>,
}

impl PreparedLocale {
    /// Takes an already loaded chain in caller-supplied order.
    pub fn from_packs(packs: Vec<LocalePack>, bases: Vec<(String, String)>) -> Self {
        Self {
            packs,
            bases,
            parser: OnceCell::new(),
            renderer: OnceCell::new(),
        }
    }

    /// The codes of the packs this chain contains, in chain order.
    pub fn codes(&self) -> impl Iterator<Item = &str> {
        self.packs.iter().map(LocalePack::code)
    }

    /// Whether anything in the chain supplies mod-line templates.
    pub fn has_templates(&self) -> bool {
        has_templates(&self.packs)
    }

    /// The lazily compiled input parser, when the chain has templates.
    pub fn line_parser(&self) -> Option<&LineParser> {
        self.parser
            .get_or_init(|| {
                LineParser::new(&self.packs.iter().collect::<Vec<_>>(), self.base_names())
            })
            .as_ref()
    }

    /// The lazily compiled display renderer, when the chain has templates.
    pub fn line_renderer(&self) -> Option<&LineRenderer> {
        self.renderer
            .get_or_init(|| {
                LineRenderer::new(&self.packs.iter().collect::<Vec<_>>(), self.base_names())
            })
            .as_ref()
    }

    fn base_names(&self) -> impl Iterator<Item = (&str, &str)> {
        self.bases
            .iter()
            .map(|(id, name)| (id.as_str(), name.as_str()))
    }
}

fn has_templates<'a>(packs: impl IntoIterator<Item = &'a LocalePack>) -> bool {
    packs.into_iter().any(|pack| !pack.stat_lines().is_empty())
}

fn declared_chain(
    lang: &str,
    declared: &[String],
    mut fallback: impl FnMut(&str) -> Option<Vec<String>>,
) -> Vec<String> {
    pobr_i18n::chain_codes(lang, &[], |code| {
        if declared.iter().any(|c| c == code) {
            fallback(code)
        } else {
            None
        }
    })
}

fn read_meta(game: &GameData, code: &str) -> Result<LocaleMeta, LoadError> {
    Ok(game.locale_file(code, META_FILE)?.unwrap_or_default())
}

fn read_names(game: &GameData, code: &str, kind: NameKind) -> Result<Names, LoadError> {
    Ok(game
        .locale_file(code, kind.file_name())?
        .unwrap_or_default())
}

#[derive(Clone, Copy)]
enum Table {
    Templates,
    Names(NameKind),
}

impl Table {
    fn file(self) -> &'static str {
        match self {
            Self::Templates => STAT_LINES_FILE,
            Self::Names(kind) => kind.file_name(),
        }
    }

    fn load(self, game: &GameData, pack: &mut LocalePack) -> Result<(), LoadError> {
        match self {
            Self::Templates => {
                pack.set_stat_lines(game.stat_line_templates(pack.code())?.unwrap_or_default());
            }
            Self::Names(kind) => pack.set_names(kind, read_names(game, pack.code(), kind)?),
        }
        Ok(())
    }
}

/// What input preprocessing needs before deciding to load any pack.
#[derive(Debug, Clone, Default)]
pub struct InputLocales {
    /// The declared locales with valid codes, in declaration order.
    pub codes: Rc<[String]>,
    /// Whether a declared locale shares English's script.
    pub shares_english_script: bool,
}

/// Available locale and its fallback information, without a translator.
pub struct LocaleDescriptor {
    /// The locale code.
    pub code: String,
    /// The fallbacks as declared in the locale's metadata.
    pub fallback: Vec<String>,
    /// The resolved chain, in lookup order.
    pub chain: Vec<String>,
    /// Whether this locale itself publishes mod-line templates.
    pub templates: bool,
}

/// Lazy locale queries for one immutable game snapshot. Dropping the session
/// releases its cached tables, translations and errors.
pub struct LocaleSession {
    game: Rc<GameData>,
    build: Rc<BuildData>,
    input: Option<InputLocales>,
    input_names: OnceCell<crate::item_input::InputNameIndex>,
    metas: BTreeMap<String, LocaleMeta>,
    packs: BTreeMap<String, LocalePack>,
    loaded: BTreeSet<(String, &'static str)>,
    parsers: BTreeMap<String, Option<Rc<LineParser>>>,
    renderers: BTreeMap<String, Option<Rc<LineRenderer>>>,
    input_parsers: Option<Rc<[Rc<LineParser>]>>,
    // These name lookups can outlive the translators' raw locale packs.
    name_tables: BTreeMap<(String, NameKind), Names>,
    errors: Vec<String>,
}

impl LocaleSession {
    /// Binds to a snapshot and its existing build data without loading any
    /// locale data or copying the English base-name index.
    pub fn new(game: Rc<GameData>, build: Rc<BuildData>) -> Self {
        Self {
            game,
            build,
            input: None,
            input_names: OnceCell::new(),
            metas: BTreeMap::new(),
            packs: BTreeMap::new(),
            loaded: BTreeSet::new(),
            parsers: BTreeMap::new(),
            renderers: BTreeMap::new(),
            input_parsers: None,
            name_tables: BTreeMap::new(),
            errors: Vec::new(),
        }
    }

    /// Checks the manifest and eagerly validates all line-translation tables
    /// along one chain, even for locales without templates. This does not
    /// compile a translator. English needs no data access.
    pub fn load_strict(game: &GameData, lang: &str) -> Result<PreparedLocale, LocaleLoadError> {
        if lang == SOURCE_LANGUAGE {
            return Ok(PreparedLocale::from_packs(Vec::new(), Vec::new()));
        }
        game.validate_manifest()?;
        let declared = game.languages();
        if !declared.iter().any(|code| code == lang) {
            return Err(LocaleLoadError::UnknownLanguage {
                code: lang.to_string(),
                available: with_source_language(declared),
            });
        }
        let mut packs = Vec::new();
        let mut error = None;
        declared_chain(lang, &declared, |code| {
            if error.is_some() {
                return None;
            }
            match load_strict_pack(game, code) {
                Ok(pack) => {
                    let fallback = pack.fallback().to_vec();
                    packs.push(pack);
                    Some(fallback)
                }
                Err(err) => {
                    error = Some(err);
                    None
                }
            }
        });
        if let Some(error) = error {
            return Err(error);
        }
        let bases = if has_templates(&packs) {
            game.base_items()?
                .into_iter()
                .map(|base| (base.id, base.name))
                .collect()
        } else {
            Vec::new()
        };
        Ok(PreparedLocale::from_packs(packs, bases))
    }

    /// Locales and their script hint for deciding whether to preprocess input.
    pub fn input_locales(&mut self) -> InputLocales {
        if self.input.is_none() {
            let codes: Rc<[String]> = self
                .game
                .languages()
                .into_iter()
                .filter(|code| LocalePack::new(code).is_ok())
                .collect();
            let shares_english_script = codes
                .iter()
                .any(|code| self.meta(code).shares_english_script);
            self.input = Some(InputLocales {
                codes,
                shares_english_script,
            });
        }
        self.input.as_ref().expect("set above").clone()
    }

    /// Converts mixed-language input for calculation and maps the result back to its source.
    pub fn normalize_input(&mut self, text: &str) -> crate::item_input::NormalizedText {
        let locales = self.input_locales();
        if crate::item_input::is_canonical_input(text, locales.shares_english_script) {
            let empty = Default::default();
            return crate::item_input::normalize_input_text(text, &[], &|| &empty, false);
        }
        // English clipboard text (an `Item Class:` preamble, fullwidth digits)
        // still needs base names to fold a magic item's second base line, but
        // no mod-line translator.
        let parsers: Rc<[Rc<LineParser>]> =
            if pobr_i18n::lines::may_contain_localized_text(text, locales.shares_english_script) {
                self.input_parsers()
            } else {
                Rc::default()
            };
        let names = || {
            self.input_names.get_or_init(|| {
                crate::item_input::InputNameIndex::build(&self.game, &self.build, &locales.codes)
            })
        };
        crate::item_input::normalize_input_text(
            text,
            &parsers,
            &names,
            locales.shares_english_script,
        )
    }

    /// Discovers the declared locales without compiling a translator. An
    /// inventoried pack needs only its descriptors and manifest for this.
    pub fn available_locales(&mut self) -> Vec<LocaleDescriptor> {
        let listed = self
            .game
            .validate_manifest()
            .ok()
            .filter(|manifest| !manifest.files.is_empty())
            .map(|manifest| manifest.files);
        let codes = self.input_locales().codes;
        codes
            .iter()
            .map(|code| {
                let templates = match &listed {
                    Some(files) => files.contains_key(&format!("i18n/{code}/{STAT_LINES_FILE}")),
                    None => self
                        .game
                        .stat_line_templates(code)
                        .ok()
                        .flatten()
                        .is_some_and(|templates| !templates.is_empty()),
                };
                LocaleDescriptor {
                    code: code.clone(),
                    fallback: self.meta(code).fallback.clone(),
                    chain: self.chain(code),
                    templates,
                }
            })
            .collect()
    }

    /// The cached input translator, built on first use for a declared locale.
    pub fn line_parser(&mut self, lang: &str) -> Option<Rc<LineParser>> {
        if let Some(cached) = self.parsers.get(lang) {
            return cached.clone();
        }
        let chain = self.prepare_chain(lang, PARSER_NAMES)?;
        let parser = LineParser::new(&self.packs_for(&chain), self.base_names()).map(Rc::new);
        self.parsers.insert(lang.to_string(), parser.clone());
        self.release_finished();
        parser
    }

    /// Translates one localized modifier line using `lang`'s line parser, falling
    /// back to the active snapshot's localized Affinity names (e.g. `获得 高阶熔火亲和`).
    pub fn translate_line(&mut self, lang: &str, line: &str) -> Option<String> {
        if let Some(translated) = self.line_parser(lang).and_then(|p| p.translate_line(line)) {
            return Some(translated);
        }
        if self.build.affinities.is_empty() {
            return None;
        }
        let locales = self.input_locales();
        if !pobr_i18n::lines::may_contain_localized_text(line, locales.shares_english_script) {
            return None;
        }
        self.input_names
            .get_or_init(|| {
                crate::item_input::InputNameIndex::build(&self.game, &self.build, &locales.codes)
            })
            .resolve_affinity(line)
    }

    /// The cached display translator, built on first use for a declared locale.
    pub fn line_renderer(&mut self, lang: &str) -> Option<Rc<LineRenderer>> {
        if let Some(cached) = self.renderers.get(lang) {
            return cached.clone();
        }
        let chain = self.prepare_chain(lang, RENDERER_NAMES)?;
        let renderer = LineRenderer::new(&self.packs_for(&chain), self.base_names()).map(Rc::new);
        self.renderers.insert(lang.to_string(), renderer.clone());
        self.release_finished();
        renderer
    }

    /// The parsers of every declared locale with templates, in declaration order.
    pub fn input_parsers(&mut self) -> Rc<[Rc<LineParser>]> {
        if let Some(cached) = &self.input_parsers {
            return cached.clone();
        }
        let codes = self.input_locales().codes;
        let parsers: Rc<[_]> = codes
            .iter()
            .filter_map(|code| self.line_parser(code))
            .collect();
        self.input_parsers = Some(parsers.clone());
        parsers
    }

    /// The first nonempty translation for `key` in the locale's chain.
    pub fn game_name(&mut self, lang: &str, kind: NameKind, key: &str) -> Option<String> {
        self.chain(lang).into_iter().find_map(|code| {
            let table = self
                .name_tables
                .entry((code.clone(), kind))
                .or_insert_with(|| {
                    read_or_default(
                        read_names(&self.game, &code, kind),
                        &mut self.errors,
                        &code,
                        kind.file_name(),
                    )
                });
            table.get(key).filter(|name| !name.is_empty()).cloned()
        })
    }

    /// Locale files that exist but could not be read, treated as missing.
    pub fn load_errors(&self) -> &[String] {
        &self.errors
    }

    #[cfg(any(test, feature = "locale-diagnostics"))]
    #[doc(hidden)]
    pub fn loaded_tables(&self) -> Vec<(String, &'static str)> {
        self.loaded.iter().cloned().collect()
    }

    #[cfg(any(test, feature = "locale-diagnostics"))]
    #[doc(hidden)]
    pub fn cached(&self) -> (Vec<String>, Vec<String>) {
        (
            self.parsers.keys().cloned().collect(),
            self.renderers.keys().cloned().collect(),
        )
    }

    fn meta(&mut self, code: &str) -> &LocaleMeta {
        self.metas.entry(code.to_string()).or_insert_with(|| {
            read_or_default(
                read_meta(&self.game, code),
                &mut self.errors,
                code,
                META_FILE,
            )
        })
    }

    fn chain(&mut self, lang: &str) -> Vec<String> {
        let declared = self.input_locales().codes;
        declared_chain(lang, &declared, |code| {
            Some(self.meta(code).fallback.clone())
        })
    }

    fn ensure(&mut self, code: &str, table: Table) {
        if !self.loaded.insert((code.to_string(), table.file())) {
            return;
        }
        // Metadata drives fallback and the input probe. Lazy translators use
        // their existing script detection rather than opting into ASCII matching.
        let pack = self
            .packs
            .entry(code.to_string())
            .or_insert_with(|| LocalePack::new(code).expect("declared codes are checked"));
        read_or_default(
            table.load(&self.game, pack),
            &mut self.errors,
            code,
            table.file(),
        );
    }

    fn base_names(&self) -> impl Iterator<Item = (&str, &str)> {
        self.build
            .base_item_names
            .iter()
            .map(|(id, name)| (id.as_str(), name.as_str()))
    }

    fn packs_for(&self, chain: &[String]) -> Vec<&LocalePack> {
        chain
            .iter()
            .filter_map(|code| self.packs.get(code))
            .collect()
    }

    fn prepare_chain(&mut self, lang: &str, names: &[NameKind]) -> Option<Vec<String>> {
        let chain = self.chain(lang);
        if chain.is_empty() {
            return None;
        }
        for code in &chain {
            self.ensure(code, Table::Templates);
        }
        if has_templates(chain.iter().filter_map(|code| self.packs.get(code))) {
            for code in &chain {
                for &kind in names {
                    self.ensure(code, Table::Names(kind));
                }
            }
        }
        Some(chain)
    }

    // Release a pack only when every chain that reads it is done in both
    // directions. The read markers remain so missing tables are not retried.
    fn release_finished(&mut self) {
        let declared = self.input_locales().codes;
        let chains: Vec<_> = declared
            .iter()
            .map(|code| (code, self.chain(code)))
            .collect();
        self.packs.retain(|code, _| {
            chains.iter().any(|(owner, chain)| {
                chain.contains(code)
                    && !(self.parsers.contains_key(*owner) && self.renderers.contains_key(*owner))
            })
        });
    }
}

fn load_strict_pack(game: &GameData, code: &str) -> Result<LocalePack, LocaleLoadError> {
    let mut pack = LocalePack::new(code)?;
    pack.set_meta(read_meta(game, code)?);
    Table::Templates.load(game, &mut pack)?;
    for &kind in RENDERER_NAMES {
        Table::Names(kind).load(game, &mut pack)?;
    }
    Ok(pack)
}

fn read_or_default<T: Default>(
    result: Result<T, LoadError>,
    errors: &mut Vec<String>,
    code: &str,
    file: &str,
) -> T {
    result.unwrap_or_else(|error| {
        errors.push(format!("i18n/{code}/{file}: {error}"));
        T::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIFE: &str = "+50 to maximum Life";
    const LOCAL_LIFE: &str = "+50 生命上限";

    fn game(languages: &[&str], files: &[(&str, &str)]) -> Rc<GameData> {
        let manifest = serde_json::json!({
            "schema_version": 2, "poe_version": "test", "domains": [], "languages": languages
        });
        let mut files: BTreeMap<String, Vec<u8>> = files
            .iter()
            .map(|&(path, json)| (path.to_string(), json.as_bytes().to_vec()))
            .collect();
        files.insert(
            "manifest.json".into(),
            serde_json::to_vec(&manifest).unwrap(),
        );
        Rc::new(GameData::from_memory(files))
    }

    #[test]
    fn strict_validates_present_tables_that_the_lazy_translator_does_not_need() {
        let game = game(&["aa", "bad/code"], &[("i18n/aa/mods.json", "[]")]);
        assert!(
            matches!(LocaleSession::load_strict(&game, "aa"), Err(LocaleLoadError::Data(LoadError::Parse { path, .. })) if path.ends_with("i18n/aa/mods.json"))
        );
        assert!(matches!(
            LocaleSession::load_strict(&game, "bad/code"),
            Err(LocaleLoadError::Pack(PackError::InvalidCode(_)))
        ));
        assert!(
            matches!(LocaleSession::load_strict(&game, "missing"), Err(LocaleLoadError::UnknownLanguage { available, .. }) if available == ["en-US", "aa", "bad/code"])
        );
        let mut session = LocaleSession::new(game, Rc::new(BuildData::empty()));
        assert_eq!(&*session.input_locales().codes, ["aa"]);
        assert!(session.line_renderer("aa").is_none());
        assert!(session.load_errors().is_empty());
        assert_eq!(session.loaded_tables(), [("aa".into(), STAT_LINES_FILE)]);
        for _ in 0..2 {
            assert!(session.game_name("aa", NameKind::Affix, "name").is_none());
        }
        assert_eq!(session.load_errors().len(), 1);
        assert!(session.load_errors()[0].starts_with("i18n/aa/mods.json: "));
    }

    #[test]
    fn shares_a_fallback_pack_until_every_dependent_translator_is_built() {
        let game = game(
            &["bb", "aa"],
            &[
                ("i18n/aa/_meta.json", r#"{"fallback":["missing","bb"]}"#),
                ("i18n/bb/_meta.json", r#"{"fallback":["aa"]}"#),
                (
                    "i18n/aa/stat_lines.json",
                    r#"[{"src":"{0:+d} 生命上限", "en":"{0:+d} to maximum Life", "origin":"human"}]"#,
                ),
                ("i18n/bb/stat_lines.json", "{}"),
                ("i18n/aa/words.json", r#"{"Doom":"厄运"}"#),
                ("i18n/bb/words.json", r#"{"Doom":""}"#),
            ],
        );
        let mut session = LocaleSession::new(game, Rc::new(BuildData::empty()));
        assert_eq!(session.available_locales()[0].chain, ["bb", "aa"]);
        assert!(session.loaded_tables().is_empty());
        let parser = session.line_parser("aa").unwrap();
        assert_eq!(parser.parse_line(LOCAL_LIFE).as_deref(), Some(LIFE));
        assert!(
            session
                .loaded_tables()
                .iter()
                .all(|(_, file)| *file != NameKind::Affix.file_name())
        );
        assert_eq!(
            session
                .line_renderer("aa")
                .unwrap()
                .render_line_with_origin(LIFE),
            Some((LOCAL_LIFE.into(), Some(pobr_i18n::TextOrigin::Human)))
        );
        assert!(session.packs.contains_key("aa"));
        assert_eq!(
            session
                .line_parser("bb")
                .unwrap()
                .parse_line(LOCAL_LIFE)
                .as_deref(),
            Some(LIFE)
        );
        assert_eq!(
            session
                .line_renderer("bb")
                .unwrap()
                .render_line(LIFE)
                .as_deref(),
            Some(LOCAL_LIFE)
        );
        assert!(session.packs.is_empty());
        assert!(Rc::ptr_eq(&parser, &session.line_parser("aa").unwrap()));
        assert_eq!(
            session.game_name("bb", NameKind::Word, "Doom").as_deref(),
            Some("厄运")
        );
        assert_eq!(session.load_errors().len(), 1);
        assert!(session.load_errors()[0].starts_with("i18n/bb/stat_lines.json: "));
    }

    #[test]
    fn preserves_strict_and_lazy_ascii_detection() {
        let game = game(
            &["aa"],
            &[
                ("base/base_items.json", "[]"),
                ("i18n/aa/_meta.json", r#"{"shares_english_script":true}"#),
                (
                    "i18n/aa/stat_lines.json",
                    // Every letter in the localized line also occurs in the
                    // English template, so only template matching can tell them apart.
                    r#"[{"src":"maximum Life {0:+d}", "en":"{0:+d} to maximum Life"}]"#,
                ),
            ],
        );
        let ascii = "maximum Life +50";
        let locale = LocaleSession::load_strict(&game, "aa").unwrap();
        assert_eq!(
            locale.line_parser().unwrap().parse_line(ascii).as_deref(),
            Some(LIFE)
        );
        let mut session = LocaleSession::new(game, Rc::new(BuildData::empty()));
        assert!(session.input_locales().shares_english_script);
        assert!(
            session
                .line_parser("aa")
                .unwrap()
                .parse_line(ascii)
                .is_none()
        );
    }
}
