use std::io::Write;
use std::sync::Arc;

use flate2::Compression;
use flate2::write::ZlibEncoder;
use pobr_core::{ClipboardDecoder, GamePack, MetricId, Session, import_build_code};

fn encode_base64_urlsafe(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 {
            u32::from(chunk[1])
        } else {
            0
        };
        let b2 = if chunk.len() > 2 {
            u32::from(chunk[2])
        } else {
            0
        };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn encode_pob_xml(xml: &str) -> String {
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    enc.write_all(xml.as_bytes()).unwrap();
    let compressed = enc.finish().unwrap();
    encode_base64_urlsafe(&compressed)
}

#[test]
fn imports_pob2_code_and_evaluates_defence_and_dps_metrics() {
    let synthetic_xml = r#"<PathOfBuilding>
  <Build level="89" className="Warrior" ascendClassName="Smith of Kitava" mainSocketGroup="1"/>
  <Tree activeSpec="1">
    <Spec nodes="101,102,103"/>
  </Tree>
  <Skills>
    <Skill enabled="true">
      <Gem nameSpec="Infernal Step" enabled="true"/>
    </Skill>
  </Skills>
  <Items>
    <Item id="1">
Rarity: RARE
Doom Cleaver
Iron Greatsword
--------
+50 to maximum Life
+25% to Fire Resistance
    </Item>
    <ItemSet id="1">
      <Slot name="Weapon 1" itemId="1"/>
      <Slot name="Weapon 1 Swap" itemId="1"/>
    </ItemSet>
  </Items>
</PathOfBuilding>"#;

    let code = match std::env::var("POBR_POB2_SAMPLE_CODE") {
        Ok(val) if std::path::Path::new(&val).is_file() => {
            std::fs::read_to_string(&val).expect("read POBR_POB2_SAMPLE_CODE file")
        }
        Ok(val) => val,
        Err(_) => encode_pob_xml(synthetic_xml),
    };
    let pack = std::env::var("POBR_NEXT_PACK").ok().and_then(|path| {
        std::fs::read(path)
            .ok()
            .and_then(|bytes| GamePack::from_json_slice(&bytes).ok())
            .map(Arc::new)
    });
    let decoder = pack.as_ref().map(|p| ClipboardDecoder::from_pack(p));

    let imported =
        import_build_code(&code, pack.as_deref(), decoder.as_ref()).expect("import succeeds");
    assert!((1..=100).contains(&imported.summary.level));
    assert!(!imported.summary.class_name.is_empty());
    assert_eq!(imported.build.level, imported.summary.level);
    assert_eq!(
        imported.build.allocated_passives.len(),
        imported.summary.passive_count
    );
    assert_eq!(imported.build.scenario.base_resistance_penalty, -60.0);
    assert!(imported.build.scenario.apply_crit_average);
    if std::env::var("POBR_POB2_SAMPLE_CODE").is_ok() && pack.is_some() {
        let (eff_id, lvl) = imported
            .build
            .skill_level
            .as_ref()
            .expect("real PoB2 build must resolve Gem@skillId into build.skill_level");
        assert!(!eff_id.is_empty() && *lvl >= 1);
    }

    if std::env::var("POBR_POB2_SAMPLE_CODE").is_err() {
        assert_eq!(imported.summary.level, 89);
        assert_eq!(imported.summary.class_name, "Warrior");
        assert_eq!(imported.summary.ascendancy_name, "Smith of Kitava");
        assert_eq!(imported.summary.main_skill, "Infernal Step");
        assert_eq!(imported.summary.passive_count, 3);
    }

    let session = match pack {
        Some(p) => Session::open_with_pack(imported.build, p).expect("open session with pack"),
        None => Session::open(imported.build).expect("open session"),
    };
    let report = session.eval(&[
        MetricId::CombinedDps,
        MetricId::MaxLife,
        MetricId::Armour,
        MetricId::FireRes,
        MetricId::PhysMaxHit,
    ]);
    assert!(report.metrics.contains_key(&MetricId::CombinedDps));
    assert!(report.metrics.contains_key(&MetricId::MaxLife));
    assert!(report.metrics.contains_key(&MetricId::Armour));
    assert!(report.metrics.contains_key(&MetricId::FireRes));
    assert!(report.metrics.contains_key(&MetricId::PhysMaxHit));
}
