//! Shared state for persistent CLI and WASM clients. Open sessions pin their original pack.
use std::collections::BTreeMap;
use std::sync::Arc;

use crate::{
    BuildPatch, BuildSpec, ClipboardDecoder, GamePack, LocaleMeta, LocalePack, PackMeta, Session,
};

#[derive(Default)]
pub struct SessionStore {
    pack: Option<Arc<GamePack>>,
    decoder: Option<ClipboardDecoder>,
    locales: BTreeMap<String, LocalePack>,
    sessions: BTreeMap<u32, Session>,
    next_id: u32,
}

impl SessionStore {
    pub fn load_pack(&mut self, bytes: &[u8]) -> Result<PackMeta, String> {
        let pack = GamePack::from_json_slice(bytes)?;
        let meta = pack.meta.clone();
        self.decoder = Some(ClipboardDecoder::from_pack(&pack));
        self.locales.clear();
        self.pack = Some(Arc::new(pack));
        Ok(meta)
    }

    pub fn load_locale(&mut self, bytes: &[u8]) -> Result<LocaleMeta, String> {
        let pack = self.pack.as_deref().ok_or("pack not loaded")?;
        let locale = LocalePack::from_json_slice(bytes)?;
        let meta = locale.meta.clone();
        if self.locales.contains_key(&meta.lang) {
            // Replacing a language must retire all of its previous templates.
            let mut refs: Vec<_> = self
                .locales
                .values()
                .filter(|l| l.meta.lang != meta.lang)
                .collect();
            refs.push(&locale);
            self.decoder = Some(ClipboardDecoder::from_pack_with_locales(pack, &refs)?);
        } else {
            self.decoder
                .as_mut()
                .ok_or("pack not loaded")?
                .add_locale(pack, &locale)?;
        }
        self.locales.insert(meta.lang.clone(), locale);
        Ok(meta)
    }

    pub fn pack(&self) -> Result<&GamePack, String> {
        self.pack.as_deref().ok_or_else(|| "pack not loaded".into())
    }

    pub fn decoder(&self) -> Result<&ClipboardDecoder, String> {
        self.decoder
            .as_ref()
            .ok_or_else(|| "pack not loaded".into())
    }

    pub fn locale(&self, lang: &str) -> Option<&LocalePack> {
        self.locales.get(lang)
    }

    pub fn import_code(&self, code: &str) -> Result<crate::ImportedBuild, String> {
        crate::import_build_code(code, self.pack.as_deref(), self.decoder.as_ref())
    }

    pub fn open(&mut self, build: BuildSpec) -> Result<u32, String> {
        let session = match &self.pack {
            Some(pack) => Session::open_with_pack(build, Arc::clone(pack))?,
            None => Session::open(build)?,
        };
        self.next_id = self.next_id.checked_add(1).ok_or("session ids exhausted")?;
        self.sessions.insert(self.next_id, session);
        Ok(self.next_id)
    }

    pub fn get(&self, id: u32) -> Result<&Session, String> {
        self.sessions
            .get(&id)
            .ok_or_else(|| format!("unknown session {id}"))
    }

    pub fn apply(&mut self, id: u32, patch: &BuildPatch) -> Result<(), String> {
        self.sessions
            .get_mut(&id)
            .ok_or_else(|| format!("unknown session {id}"))?
            .apply_patch(patch);
        Ok(())
    }

    pub fn close(&mut self, id: u32) -> bool {
        self.sessions.remove(&id).is_some()
    }
}
