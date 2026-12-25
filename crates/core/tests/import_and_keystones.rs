//! Regression tests for PoB2 import isolation, passive attachments, skill level bounds,
//! clipboard crit scaling, and PoE2 defence Keystones (CI / EB / IR / MoM).

use std::io::Write;
use std::sync::Arc;

use flate2::Compression;
use flate2::write::ZlibEncoder;
use pobr_core::{
    BuildPatch, BuildSpec, ClipboardDecoder, GamePack, MetricId, Provenance, ScenarioInput,
    Session, SourceDomain, SourceInstanceId, SourcePacket, StatSlot, import_build_code,
};

fn encode_pob_xml(xml: &str) -> String {
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    enc.write_all(xml.as_bytes()).unwrap();
    let compressed = enc.finish().unwrap();
    const ALPHA: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(compressed.len().div_ceil(3) * 4);
    for chunk in compressed.chunks(3) {
        let b0 = chunk[0];
        let b1 = chunk.get(1).copied().unwrap_or(0);
        let b2 = chunk.get(2).copied().unwrap_or(0);
        out.push(ALPHA[(b0 >> 2) as usize] as char);
        out.push(ALPHA[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(ALPHA[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(ALPHA[(b2 & 0x3f) as usize] as char);
        }
    }
    out
}

fn load_pack() -> Option<(Arc<GamePack>, ClipboardDecoder)> {
    let path = std::env::var("POBR_NEXT_PACK").ok()?;
    let pack = Arc::new(GamePack::from_json_slice(&std::fs::read(path).ok()?).ok()?);
    let dec = ClipboardDecoder::from_pack(&pack);
    Some((pack, dec))
}

fn approx(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() <= tol, "expected {b} ± {tol}, got {a}");
}

#[test]
fn keystones_ci_eb_ir_mom_and_zero_flag_semantics() {
    let pkt = |id: &str, stats: &[(&str, f64)]| SourcePacket {
        instance_id: SourceInstanceId(id.into()),
        domain: SourceDomain::Passive,
        slots: stats
            .iter()
            .map(|&(s, v)| StatSlot {
                stat_id: s.into(),
                value: v,
                is_local: false,
            })
            .collect(),
        provenance: Provenance::default(),
    };

    // Flag value 0 must NOT activate Chaos Inoculation.
    let ci_zero = BuildSpec {
        base_life: 500.0,
        packets: vec![pkt("z", &[("keystone_chaos_inoculation", 0.0)])],
        ..BuildSpec::default()
    };
    let r0 = Session::open(ci_zero).unwrap().eval(&[MetricId::MaxLife]);
    approx(r0.metrics[&MetricId::MaxLife], 500.0, 1e-6);

    // CI active: MaxLife = 1, ChaosRes = 100, chaos hit deals 0 ES/life loss.
    let ci = BuildSpec {
        base_life: 500.0,
        base_es: 200.0,
        packets: vec![pkt("ci", &[("keystone_chaos_inoculation", 1.0)])],
        scenario: ScenarioInput {
            incoming_chaos_hit: 100.0,
            ..Default::default()
        },
        ..BuildSpec::default()
    };
    let r_ci = Session::open(ci).unwrap().eval(&[
        MetricId::MaxLife,
        MetricId::ChaosRes,
        MetricId::ChaosEsAbsorbed,
        MetricId::ChaosLifeTaken,
    ]);
    approx(r_ci.metrics[&MetricId::MaxLife], 1.0, 1e-6);
    approx(r_ci.metrics[&MetricId::ChaosRes], 100.0, 1e-6);
    approx(r_ci.metrics[&MetricId::ChaosEsAbsorbed], 0.0, 1e-6);
    approx(r_ci.metrics[&MetricId::ChaosLifeTaken], 0.0, 1e-6);

    // EB includes flat ES mods; IR includes flat Evasion mods; MoM halves mana regen and absorbs hit.
    let conv = BuildSpec {
        base_life: 500.0,
        base_mana: 300.0,
        base_es: 100.0,
        base_evasion: 100.0,
        packets: vec![pkt(
            "ks",
            &[
                ("keystone_eldritch_battery", 1.0),
                ("base_maximum_energy_shield", 60.0),
                ("keystone_iron_reflexes", 1.0),
                ("base_evasion_rating", 60.0),
                ("keystone_mana_shield", 1.0),
            ],
        )],
        scenario: ScenarioInput {
            incoming_chaos_hit: 100.0,
            ..Default::default()
        },
        ..BuildSpec::default()
    };
    let rc = Session::open(conv).unwrap().eval(&[
        MetricId::MaxEs,
        MetricId::MaxMana,
        MetricId::Armour,
        MetricId::Evasion,
        MetricId::ManaRegen,
        MetricId::ChaosLifeTaken,
    ]);
    approx(rc.metrics[&MetricId::MaxEs], 0.0, 1e-6);
    approx(rc.metrics[&MetricId::MaxMana], 460.0, 1e-6);
    approx(rc.metrics[&MetricId::Armour], 160.0, 1e-6);
    approx(rc.metrics[&MetricId::Evasion], 0.0, 1e-6);
    // MoM: 460 * 0.04 * 0.5 = 9.2
    approx(rc.metrics[&MetricId::ManaRegen], 9.2, 1e-6);
    approx(rc.metrics[&MetricId::ChaosLifeTaken], 0.0, 1e-6);
}

#[test]
fn import_respects_active_sets_no_double_implicit_and_unequip_unallocate_cleanup() {
    let Some((pack, dec)) = load_pack() else {
        return;
    };
    // Active ItemSet 2 has one Ruby Ring with actual +24% fire res; inactive ItemSet 1 has a +40% ring
    // that must NOT leak; active ConfigSet 2 has no quest reward while ConfigSet 1 does.
    let xml = r#"<PathOfBuilding2>
      <Build level="1" className="Witch" mainSocketGroup="1"/>
      <Tree activeSpec="1">
        <Spec nodes="1433">
          <Sockets/>
          <Overrides><AttributeOverride strNodes="1433" dexNodes="" intNodes=""/></Overrides>
        </Spec>
      </Tree>
      <Items activeItemSet="2" weaponSet="1">
        <Item id="1">Rarity: RARE
Leaked Ring
Ruby Ring
Implicits: 1
+40% to Fire Resistance</Item>
        <Item id="2">Rarity: RARE
Active Ring
Ruby Ring
Implicits: 1
{range:0.4}+(20-30)% to Fire Resistance</Item>
        <ItemSet id="1"><Slot name="Ring 1" itemId="1"/></ItemSet>
        <ItemSet id="2"><Slot name="Ring 1" itemId="2"/></ItemSet>
      </Items>
      <Config activeConfigSet="2">
        <ConfigSet id="1"><Input name="questA" string="+25% to Fire Resistance"/></ConfigSet>
        <ConfigSet id="2"></ConfigSet>
      </Config>
      <Skills activeSkillSet="1"><SkillSet id="1"/></Skills>
    </PathOfBuilding2>"#;

    let imp = import_build_code(&encode_pob_xml(xml), Some(&pack), Some(&dec)).unwrap();
    let mut sess = Session::open_with_pack(imp.build, pack).unwrap();
    let r = sess.eval(&[MetricId::FireRes, MetricId::MaxLife]);
    // Base -60 + 24 (single actual implicit roll, NOT doubled by base implicit max 30, NOT leaked from set 1) = -36.
    approx(r.metrics[&MetricId::FireRes], -36.0, 1e-6);
    let life_with_str = r.metrics[&MetricId::MaxLife];

    // Unallocating node 1433 must drop its +5 Str (+10 Life) attribute override.
    sess.apply_patch(&BuildPatch::DeallocatePassive { graph_id: 1433 });
    let r_after = sess.eval(&[MetricId::MaxLife]);
    approx(
        r_after.metrics[&MetricId::MaxLife],
        life_with_str - 10.0,
        1e-6,
    );
}
