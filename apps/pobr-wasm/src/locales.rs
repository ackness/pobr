//! WASM adapter for the active snapshot's lazy locale session.

use std::cell::RefCell;
use std::rc::Rc;

pub use pobr_build::locale::InputLocales;
use pobr_build::locale::LocaleSession;
use pobr_i18n::{LineParser, LineRenderer, NameKind};

use crate::state::{build_data, game_data};

thread_local! {
    static LOCALES: RefCell<Option<LocaleSession>> = const { RefCell::new(None) };
}

/// Drops every cached locale table and translator (data was re-initialized).
pub(crate) fn clear() {
    LOCALES.with_borrow_mut(|slot| *slot = None);
}

pub(crate) fn with_session<T>(query: impl FnOnce(&mut LocaleSession) -> T) -> Option<T> {
    LOCALES.with_borrow_mut(|slot| {
        if slot.is_none() {
            *slot = Some(LocaleSession::new(game_data().ok()?, build_data().ok()?));
        }
        slot.as_mut().map(query)
    })
}

/// The declared locales and whether any shares English's script (reads only
/// the small `_meta.json` descriptors). Empty before initialization.
pub fn input_locales() -> InputLocales {
    with_session(LocaleSession::input_locales).unwrap_or_default()
}

/// The locales the data pack declares, in declaration order.
pub fn locale_codes() -> Rc<[String]> {
    input_locales().codes
}

/// The mod-line parser for `lang`, cached on first use. `None` when the pack
/// does not declare the locale or the locale's chain has no templates.
pub fn line_parser(lang: &str) -> Option<Rc<LineParser>> {
    with_session(|session| session.line_parser(lang)).flatten()
}

/// The English -> `lang` display renderer (same caching as [`line_parser`]).
pub fn line_renderer(lang: &str) -> Option<Rc<LineRenderer>> {
    with_session(|session| session.line_renderer(lang)).flatten()
}

/// The parsers of every declared locale with templates, in declaration order.
pub fn input_parsers() -> Rc<[Rc<LineParser>]> {
    with_session(LocaleSession::input_parsers).unwrap_or_default()
}

/// One locale the data pack declares, as [`available_locales`] reports it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct LocaleInfo {
    /// The locale code (`zh-CN`, ...).
    pub code: String,
    /// The fallbacks its `_meta.json` declares, in order.
    pub fallback: Vec<String>,
    /// The locales that answer for it: itself, then its declared fallbacks
    /// followed through the other declared locales (English ends every chain
    /// implicitly and is not listed).
    pub chain: Vec<String>,
    /// Whether its own pack publishes mod-line templates (`stat_lines.json`).
    pub templates: bool,
}

/// The locales the data pack declares, in declaration order, with their
/// fallback chains. Empty before initialization.
pub fn available_locales() -> Vec<LocaleInfo> {
    with_session(|session| {
        session
            .available_locales()
            .into_iter()
            .map(|info| LocaleInfo {
                code: info.code,
                fallback: info.fallback,
                chain: info.chain,
                templates: info.templates,
            })
            .collect()
    })
    .unwrap_or_default()
}

/// The first name `lang`'s chain has for `key` in the `kind` table (a stable
/// id for base items and skills, the English text otherwise).
pub fn game_name(lang: &str, kind: NameKind, key: &str) -> Option<String> {
    with_session(|session| session.game_name(lang, kind, key)).flatten()
}

/// Locale files that exist but could not be read (`i18n/<lang>/<file>: error`);
/// those tables are treated as missing.
pub fn load_errors() -> Vec<String> {
    LOCALES.with_borrow(|slot| {
        slot.as_ref()
            .map(|session| session.load_errors().to_vec())
            .unwrap_or_default()
    })
}

/// The `(locale, file)` tables read so far (for tests).
#[cfg(test)]
pub(crate) fn loaded_tables() -> Vec<(String, &'static str)> {
    LOCALES.with_borrow(|slot| {
        slot.as_ref()
            .map(LocaleSession::loaded_tables)
            .unwrap_or_default()
    })
}

/// Which translators are cached, as `(parsers, renderers)` (for tests).
#[cfg(any(test, feature = "test-real-data"))]
pub(crate) fn cached() -> (Vec<String>, Vec<String>) {
    LOCALES.with_borrow(|slot| slot.as_ref().map(LocaleSession::cached).unwrap_or_default())
}
