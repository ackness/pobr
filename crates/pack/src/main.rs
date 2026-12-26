use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::from(2)
        }
    }
}

fn normalize_path(p: &Path) -> PathBuf {
    if let Ok(canon) = fs::canonicalize(p) {
        return canon;
    }
    let abs = if p.is_absolute() {
        p.to_path_buf()
    } else {
        env::current_dir()
            .map(|cwd| cwd.join(p))
            .unwrap_or_else(|_| p.to_path_buf())
    };
    let mut out = PathBuf::new();
    for comp in abs.components() {
        match comp {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    if let (Some(parent), Some(file)) = (out.parent(), out.file_name())
        && let Ok(canon_parent) = fs::canonicalize(parent)
    {
        return canon_parent.join(file);
    }
    out
}

fn run() -> Result<(), String> {
    let mut args = env::args().skip(1);
    let mut facts: Option<PathBuf> = None;
    let mut out: Option<PathBuf> = None;
    let mut ui_catalog_out: Option<PathBuf> = None;
    let mut sha256: Option<String> = None;
    let mut locales: Vec<(String, PathBuf)> = Vec::new();

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--facts" => facts = args.next().map(PathBuf::from),
            "--out" => out = args.next().map(PathBuf::from),
            "--ui-catalog" => ui_catalog_out = args.next().map(PathBuf::from),
            "--sha256" => {
                let v = args.next().ok_or("missing value for --sha256")?;
                (!v.is_empty()).ok_or("empty value for --sha256")?;
                sha256 = Some(v);
            }
            "--locale" => {
                let spec = args
                    .next()
                    .ok_or("missing value for --locale <lang>:<out>")?;
                let (lang, path) = spec
                    .split_once(':')
                    .ok_or("invalid --locale format (expected <lang>:<out.json>)")?;
                (!lang.is_empty() && !path.is_empty()).ok_or("empty lang or path in --locale")?;
                locales.push((lang.to_string(), PathBuf::from(path)));
            }
            "--help" | "-h" => {
                println!(
                    "usage: pobr-pack --facts <facts.zip> --sha256 <hex> --out <game-pack.json> [--ui-catalog <ui-catalog.json>] [--locale <lang>:<out.json>]..."
                );
                return Ok(());
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }

    let facts = facts.ok_or("missing --facts <facts.zip>")?;
    let sha256 = sha256.ok_or("missing required --sha256 <hex> lock digest")?;
    let out = out.ok_or("missing --out <game-pack.json>")?;

    // Validate all output paths and locales before compiling or writing anything.
    let norm_facts = normalize_path(&facts);
    let mut used_paths = BTreeSet::new();
    let mut used_langs = BTreeSet::new();
    let norm_out = normalize_path(&out);
    (!norm_out.is_dir()).ok_or("--out points to an existing directory")?;
    (norm_out != norm_facts).ok_or("--out must not overwrite --facts input")?;
    used_paths.insert(norm_out);
    for (lang, path) in &locales {
        used_langs
            .insert(lang.clone())
            .ok_or_else(|| format!("duplicate --locale language '{lang}'"))?;
        let np = normalize_path(path);
        (!np.is_dir()).ok_or_else(|| format!("--locale output for '{lang}' is a directory"))?;
        (np != norm_facts).ok_or("--locale output must not overwrite --facts input")?;
        used_paths
            .insert(np)
            .ok_or_else(|| format!("conflicting output path for locale '{lang}'"))?;
    }

    if let Some(uc) = &ui_catalog_out {
        let np = normalize_path(uc);
        (!np.is_dir()).ok_or("--ui-catalog points to an existing directory")?;
        (np != norm_facts).ok_or("--ui-catalog must not overwrite --facts input")?;
        used_paths
            .insert(np)
            .ok_or("conflicting output path for --ui-catalog")?;
    }

    let langs: Vec<String> = locales.iter().map(|(l, _)| l.clone()).collect();
    let (pack, locale_packs, ui_cat) =
        pobr_pack::compile_facts_bundle(&facts, Some(&sha256), &langs, ui_catalog_out.is_some())?;

    // Serialize all outputs in memory before touching disk so partial failures never corrupt files.
    let game_json = serde_json::to_vec(&pack).map_err(|e| format!("serialize game-pack: {e}"))?;
    let ui_cat_json = ui_cat
        .as_ref()
        .map(|c| serde_json::to_vec(c).map_err(|e| format!("serialize ui-catalog: {e}")))
        .transpose()?;
    let mut locale_jsons = Vec::with_capacity(locale_packs.len());
    for lp in &locale_packs {
        locale_jsons
            .push(serde_json::to_vec(lp).map_err(|e| format!("serialize locale-pack: {e}"))?);
    }

    if let Some(parent) = out.parent().filter(|p| !p.is_empty()) {
        fs::create_dir_all(parent).map_err(|e| format!("create output dir: {e}"))?;
    }
    fs::write(&out, &game_json).map_err(|e| format!("write game-pack: {e}"))?;
    println!(
        "patch={} realm={} stats={} mods={} csd={} skill_sets={} passives={} base_items={} skill_levels={} monster_levels={} bytes={}",
        pack.meta.game_patch,
        pack.meta.realm,
        pack.stats.len(),
        pack.mods.len(),
        pack.csd.len(),
        pack.skill_sets.len(),
        pack.passives.len(),
        pack.base_items.len(),
        pack.skill_levels.len(),
        pack.monster_levels.len(),
        game_json.len()
    );

    for ((_, locale_out), (lp, ljson)) in locales
        .into_iter()
        .zip(locale_packs.into_iter().zip(locale_jsons))
    {
        if let Some(parent) = locale_out.parent().filter(|p| !p.is_empty()) {
            fs::create_dir_all(parent).map_err(|e| format!("create locale dir: {e}"))?;
        }
        fs::write(&locale_out, &ljson).map_err(|e| format!("write locale-pack: {e}"))?;
        println!(
            "locale={} realm={} base_items={} passives={} active_skills={} csd={} bytes={}",
            lp.meta.lang,
            lp.meta.realm,
            lp.base_items.len(),
            lp.passives.len(),
            lp.active_skills.len(),
            lp.csd.len(),
            ljson.len()
        );
    }
    if let (Some(uc_path), Some(uc), Some(uc_json)) = (ui_catalog_out, ui_cat, ui_cat_json) {
        if let Some(parent) = uc_path.parent().filter(|p| !p.is_empty()) {
            fs::create_dir_all(parent).map_err(|e| format!("create ui-catalog dir: {e}"))?;
        }
        fs::write(&uc_path, &uc_json).map_err(|e| format!("write ui-catalog: {e}"))?;
        println!(
            "ui_catalog patch={} classes={} passives={} skills={} bases={} minions={} bytes={}",
            uc.meta.game_patch,
            uc.classes.len(),
            uc.passives.len(),
            uc.skills.len(),
            uc.bases.len(),
            uc.minions.len(),
            uc_json.len()
        );
    }
    Ok(())
}
