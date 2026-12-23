//! Host-only generation and drift checking for the WASM JSON contract.

use std::any::TypeId;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use pobr_build::api::{
    self, analysis, calculate, catalog, decode, edit_session, item_ops, request, tree, usage,
};
use ts_rs::{Config, TS, TypeVisitor};

const HEADER: &str = "// Generated from Rust WASM JSON DTOs by ts-rs. Do not edit.\n\
    // Regenerate: mise run schema:generate\n\n";

struct Declaration {
    id: TypeId,
    source: String,
    dependencies: Vec<(TypeId, String)>,
}

#[derive(Default)]
struct Module(BTreeMap<String, Declaration>);

impl TypeVisitor for Module {
    fn visit<T: TS + 'static + ?Sized>(&mut self) {
        if T::output_path().is_none() {
            return;
        }
        let config = Config::default();
        let name = T::ident(&config);
        let id = TypeId::of::<T>();
        if let Some(existing) = self.0.get(&name) {
            assert_eq!(existing.id, id, "duplicate TypeScript name: {name}");
            return;
        }
        let dependencies = T::dependencies(&config)
            .into_iter()
            .map(|dep| (dep.type_id, dep.ts_name))
            .collect();
        self.0.insert(
            name,
            Declaration {
                id,
                source: T::decl(&config),
                dependencies,
            },
        );
        T::visit_dependencies(self);
    }
}

fn declarations() -> BTreeMap<&'static str, String> {
    use pobr_build::{
        breakdown::detail::StatDetail, build_file::DecodedBuild, party::PartyMember, planner_file,
        wegame::TradeItemImportResult,
    };
    use pobr_item::{
        augments::{ItemAugmentInfo, RuneCatalogEntry},
        crafting::CraftCatalog,
        uniques::UniqueCatalogEntry,
    };

    let mut files = BTreeMap::new();
    let mut owners = BTreeMap::new();
    let mut ids = BTreeMap::new();
    // The first group that reaches a type owns it. Later groups import it
    // by name; dependency traversal handles nested, flattened and recursive DTOs.
    macro_rules! module {
        ($file:literal, $($ty:ty),+ $(,)?) => {{
            let mut module = Module::default();
            $(module.visit::<$ty>();)+
            module.0.retain(|name, decl| {
                if let Some(previous) = ids.insert(name.clone(), decl.id) {
                    assert_eq!(previous, decl.id, "duplicate TypeScript name: {name}");
                    false
                } else {
                    owners.insert(decl.id, $file);
                    true
                }
            });
            files.insert($file, module.0);
        }};
    }
    module!(
        "request",
        request::CalculateBuildRequest,
        request::SlotIssue
    );
    module!("dataInfo", api::DataInfo);
    module!(
        "build",
        DecodedBuild,
        decode::LoadoutRequest,
        decode::SelectedLoadoutJson,
        decode::ManageRequest,
        planner_file::ExportRequest,
        planner_file::BuildPlannerExport,
        PartyMember
    );
    module!(
        "calculation",
        StatDetail,
        calculate::CalculateBuildResponse<'static>,
        calculate::SkillMetricsResponse
    );
    module!(
        "analysis",
        analysis::NodePowerRequest,
        analysis::NodePowerResponse,
        analysis::OptimizeVariantsRequest,
        analysis::OptimizeVariantsResponse,
        analysis::AttributionRequest,
        analysis::AttributionResponse,
        analysis::BuildAffinityTagsResponse,
        usage::LineUsageResponse
    );
    module!(
        "catalog",
        catalog::DisplayCatalogEntry<'static>,
        catalog::ItemLineJson,
        catalog::GemCatalogEntry,
        catalog::DetailedLine,
        catalog::MinionCatalog,
        pobr_data::catalog::jewel_tables::AffinityTablesDef,
        CraftCatalog,
        ItemAugmentInfo,
        RuneCatalogEntry,
        UniqueCatalogEntry,
        item_ops::UniqueRequest,
        item_ops::UniqueDraft,
        item_ops::ReforgeRequest,
        item_ops::ItemTextResponse,
        TradeItemImportResult,
        item_ops::SupportGroupsRequest
    );
    module!(
        "tree",
        tree::EditRequest,
        tree::EditResponse,
        pobr_build::web_data::TreeConnectivityRequest,
        pobr_build::web_data::TreeConnectivityResult
    );
    module!(
        "session",
        edit_session::BuildPatchInput,
        edit_session::BuildSessionResponse,
        api::ApiError
    );

    files
        .into_iter()
        .map(|(file, declarations)| {
            let mut output = String::from(HEADER);
            let mut imports = BTreeMap::<&str, BTreeSet<&str>>::new();
            for declaration in declarations.values() {
                for (id, name) in &declaration.dependencies {
                    let from = owners[id];
                    if from != file {
                        imports.entry(from).or_default().insert(name);
                    }
                }
            }
            for (from, names) in &imports {
                let names = names.iter().copied().collect::<Vec<_>>().join(", ");
                output.push_str(&format!("import type {{ {names} }} from './{from}.js';\n"));
            }
            if !imports.is_empty() {
                output.push('\n');
            }
            for declaration in declarations.values() {
                output.push_str("export ");
                output.push_str(&declaration.source);
                output.push_str("\n\n");
            }
            let output = output
                .trim_end()
                .lines()
                .map(str::trim_end)
                .collect::<Vec<_>>()
                .join("\n")
                + "\n";
            (file, output)
        })
        .collect()
}

fn destination() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web/src/api/generated")
}

#[test]
fn typescript_contract_is_current() {
    let expected = declarations();
    let path = destination();
    let actual_files = std::fs::read_dir(&path)
        .expect("list generated types")
        .map(|entry| {
            entry
                .expect("read generated directory entry")
                .file_name()
                .into_string()
                .expect("UTF-8 generated filename")
        })
        .filter(|name| name.ends_with(".ts"))
        .collect::<BTreeSet<_>>();
    let expected_files = expected
        .keys()
        .map(|file| format!("{file}.ts"))
        .collect::<BTreeSet<_>>();
    assert_eq!(
        actual_files, expected_files,
        "generated file set changed; run mise run schema:generate and remove obsolete files"
    );
    for (file, source) in expected {
        let file = path.join(format!("{file}.ts"));
        assert_eq!(
            std::fs::read_to_string(&file).expect("read generated type file"),
            source,
            "{} changed; run mise run schema:generate",
            file.display()
        );
    }
    let web = include_str!("../../../../web/src/api/types.ts");
    let expected_version = format!(
        "export const EXPECTED_SCHEMA_VERSION = {};",
        crate::SCHEMA_VERSION
    );
    assert!(
        web.lines().any(|line| line == expected_version),
        "WASM schema version differs from web/types.ts"
    );
}

#[test]
fn string_unions_match_runtime_serialization() {
    fn union_literals<T: TS>() -> BTreeSet<String> {
        let decl = T::decl(&Config::default());
        let rhs = decl.split_once('=').expect("type alias declaration").1;
        rhs.split('|')
            .map(|item| {
                item.trim()
                    .trim_end_matches(';')
                    .trim_matches('"')
                    .to_owned()
            })
            .collect()
    }

    let mod_types: BTreeSet<String> = [
        pobr_data::modifier::ModType::Base,
        pobr_data::modifier::ModType::Inc,
        pobr_data::modifier::ModType::More,
        pobr_data::modifier::ModType::Flag,
        pobr_data::modifier::ModType::Override,
        pobr_data::modifier::ModType::List,
    ]
    .into_iter()
    .map(|variant| variant.as_trace_label().to_owned())
    .collect();
    assert_eq!(union_literals::<pobr_data::modifier::ModType>(), mod_types);

    let attributes: BTreeSet<String> = [
        pobr_data::passive_tree::AttributeChoice::Strength,
        pobr_data::passive_tree::AttributeChoice::Dexterity,
        pobr_data::passive_tree::AttributeChoice::Intelligence,
    ]
    .into_iter()
    .map(|variant| variant.as_str().to_owned())
    .collect();
    assert_eq!(
        union_literals::<pobr_data::passive_tree::AttributeChoice>(),
        attributes
    );

    let tiers: BTreeSet<String> = [
        pobr_data::monster::EnemyTier::None,
        pobr_data::monster::EnemyTier::Boss,
        pobr_data::monster::EnemyTier::Pinnacle,
        pobr_data::monster::EnemyTier::Uber,
    ]
    .into_iter()
    .map(|tier| {
        match tier {
            pobr_data::monster::EnemyTier::None => "none",
            pobr_data::monster::EnemyTier::Boss => "boss",
            pobr_data::monster::EnemyTier::Pinnacle => "pinnacle",
            pobr_data::monster::EnemyTier::Uber => "uber",
        }
        .to_owned()
    })
    .collect();
    assert_eq!(union_literals::<pobr_data::monster::EnemyTier>(), tiers);

    let origins: BTreeSet<String> = [
        pobr_data::catalog::TextOrigin::Agent,
        pobr_data::catalog::TextOrigin::Human,
    ]
    .into_iter()
    .map(|origin| {
        serde_json::to_value(origin)
            .unwrap()
            .as_str()
            .unwrap()
            .to_owned()
    })
    .collect();
    assert_eq!(union_literals::<pobr_data::catalog::TextOrigin>(), origins);

    let formula_source = include_str!("../../../../crates/pobr-calc/src/calc/formula.rs");
    let as_str_body = formula_source
        .split("pub fn as_str(self) -> &'static str")
        .nth(1)
        .expect("FormulaOp::as_str body")
        .split("\n    }\n}")
        .next()
        .expect("end of FormulaOp::as_str");
    let runtime_ops: BTreeSet<String> = as_str_body
        .lines()
        .filter_map(|line| {
            let rhs = line.split_once("=>")?.1.trim().trim_end_matches(',');
            rhs.strip_prefix('"')?.strip_suffix('"').map(str::to_owned)
        })
        .collect();
    assert_eq!(
        union_literals::<pobr_calc::calc::FormulaOp>(),
        runtime_ops,
        "FormulaOp TS union diverged from FormulaOp::as_str()"
    );
}

#[test]
#[ignore = "explicitly regenerate the committed TypeScript contract"]
fn export_typescript_contract() {
    let path = destination();
    std::fs::create_dir_all(&path).expect("create generated directory");
    let expected = declarations();
    let expected_files: BTreeSet<String> =
        expected.keys().map(|file| format!("{file}.ts")).collect();
    for entry in std::fs::read_dir(&path).expect("list generated directory") {
        let entry = entry.expect("read generated directory entry");
        let name = entry
            .file_name()
            .into_string()
            .expect("UTF-8 generated filename");
        if name.ends_with(".ts") && !expected_files.contains(&name) {
            std::fs::remove_file(entry.path()).expect("remove obsolete generated type file");
        }
    }
    for (file, source) in expected {
        std::fs::write(path.join(format!("{file}.ts")), source).expect("write generated type file");
    }
}
