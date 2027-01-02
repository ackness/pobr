//! Decode gear and tree jewels while keeping radius grants scoped to their tree socket.
use std::collections::{BTreeMap, btree_map::Entry};

use super::{
    BaseItemRecord, BuildSpec, ModContext, RadiusGrants, SlotKind, SourcePacket, UnsupLog, Value,
    WeGameImport, array_field, clean_wegame_text, item_mods, item_name, item_unique, str_field,
};
use crate::resolve::jewels::{Colour, attach_identity};

fn jewel_base_name(jewel: &Value) -> String {
    let base = item_name(jewel);
    if base.is_empty() {
        clean_wegame_text(str_field(jewel, "name"))
    } else {
        base
    }
}

impl<'a> WeGameImport<'a> {
    fn unique_jewel_name(&self, item: &Value, unique: Option<bool>) -> Option<&'a str> {
        if unique != Some(true) {
            return None;
        }
        let pack = self.pack;
        let display = clean_wegame_text(str_field(item, "display_name"));
        let name = clean_wegame_text(str_field(item, "name"));
        [display, name].into_iter().find_map(|cand| {
            let cand = cand.trim();
            if cand.is_empty() {
                return None;
            }
            if let Some(key) = self.decoder.canonical_unique_jewel_name(pack, cand) {
                return Some(key);
            }
            self.zh_cn.and_then(|lp| {
                let mut matches = lp
                    .unique_jewel_names
                    .iter()
                    .filter(|(k, v)| {
                        v.as_str() == cand && pack.jewel_limits.contains_key(k.as_str())
                    })
                    .map(|(k, _)| k.as_str());
                let first = matches.next()?;
                matches.next().is_none().then_some(first)
            })
        })
    }

    fn decode_jewel(
        &mut self,
        jewel: &Value,
        prefix: &str,
        mut context: ModContext<'_>,
        packets: &mut Vec<SourcePacket>,
        anoints: &mut Vec<u32>,
    ) -> Result<(), String> {
        let [mods, enchants, runes] = item_mods(jewel);
        // All sections of one jewel share the two historic override slots.
        let mut historic = 0;
        if matches!(context, ModContext::Tree(_))
            && let Some(descriptions) = jewel["mod_descriptions"].as_array()
        {
            let lines = descriptions
                .iter()
                .flat_map(|md| array_field(md, "values"))
                .filter_map(Value::as_str);
            self.decode_mod_lines(
                lines,
                (SlotKind::Jewel, prefix),
                &mut context,
                &mut historic,
                packets,
                anoints,
            )?;
        } else {
            for (suffix, lines) in [("", mods), (":enchant", enchants)] {
                self.decode_mod_lines(
                    lines,
                    (SlotKind::Jewel, &format!("{prefix}{suffix}")),
                    &mut context,
                    &mut historic,
                    packets,
                    anoints,
                )?;
            }
        }
        let start = packets.len();
        self.decode_mod_lines(
            runes,
            (SlotKind::Jewel, &format!("{prefix}:rune")),
            &mut ModContext::Plain,
            &mut historic,
            packets,
            anoints,
        )?;
        for p in &mut packets[start..] {
            p.provenance.mod_tags = Some("".into());
        }
        Ok(())
    }

    pub(super) fn gear_jewel(
        &mut self,
        jewel: &Value,
        base: Option<&BaseItemRecord>,
        prefix: &str,
        build: &mut BuildSpec,
    ) -> Result<(), String> {
        let start = build.packets.len();
        self.decode_jewel(
            jewel,
            prefix,
            ModContext::Plain,
            &mut build.packets,
            &mut build.allocated_passives,
        )?;
        let unique = item_unique(jewel);
        let name = self.unique_jewel_name(jewel, unique);
        attach_identity(
            &mut build.packets,
            start,
            Some(self.pack),
            base,
            unique,
            name,
            || format!("{prefix}:meta"),
        );
        Ok(())
    }

    fn tree_base(
        &self,
        jewel: &Value,
        tt_entry: Option<&Value>,
        jewel_unique: Option<bool>,
    ) -> (Option<&'a BaseItemRecord>, Option<u16>) {
        let pack = self.pack;
        let base_name = jewel_base_name(jewel);
        let named_base = (!base_name.is_empty())
            .then(|| {
                self.base_candidates(&base_name, "/Jewels/")
                    .first()
                    .copied()
            })
            .flatten();
        let is_ring = tt_entry.is_some_and(|e| e.get("radiusMin").is_some());
        // An explicit radius wins. Only a verified implicit can supply an omitted Small radius.
        let base_radius = match tt_entry.and_then(|e| e.get("radius")) {
            Some(r) => r
                .as_u64()
                .and_then(|n| u16::try_from(n).ok())
                .filter(|&n| n > 0),
            None => named_base
                .filter(|base| {
                    base.id.contains("/Jewels/")
                        && base
                            .implicit_mods
                            .iter()
                            .any(|id| id == "JewelRadiusImplicit")
                })
                .and_then(|_| pack.jewel_radii.get("Small").map(|r| r[0])),
        }
        .filter(|_| !is_ring && jewel_unique.is_some());
        // A tree type establishes colour even when the item has no display name.
        // It cannot supply an implicit radius for an unidentified item.
        let jewel_base = tt_entry
            .and_then(|e| e.get("type")?.as_str())
            .and_then(|kind| pack.base_item(&format!("Metadata/Items/Jewels/{kind}")))
            .filter(|b| Colour::from_base(&b.id).is_some())
            .or(named_base)
            .or_else(|| {
                let kind = match base_name.rsplit(' ').next()? {
                    "Ruby" | "红玉" | "紅寶石" => "JewelStr",
                    "Emerald" | "绿宝石" | "翡翠" | "綠寶石" => "JewelDex",
                    "Sapphire" | "蓝宝石" | "蓝玉" | "藍寶石" => "JewelInt",
                    _ => return None,
                };
                pack.base_item(&format!("Metadata/Items/Jewels/{kind}"))
            });
        (jewel_base, base_radius)
    }

    pub(super) fn tree_jewels(
        &mut self,
        data: Value,
        tree: &Value,
        build: &mut BuildSpec,
    ) -> Result<(), String> {
        let pack = self.pack;
        // GetJewels encodes the array either directly or as a JSON string.
        let jewel_arr: Vec<Value> = match data {
            Value::String(s) if !s.trim().is_empty() => {
                serde_json::from_str(&s).map_err(|e| format!("invalid wegame jewel_data: {e}"))?
            }
            Value::Array(a) => a,
            _ => Vec::new(),
        };
        let mut jewels = BTreeMap::new();
        for (ji, entry) in jewel_arr.iter().enumerate() {
            let sock_id = str_field(entry, "socket_id");
            let slot_idx = sock_id
                .strip_prefix("PassiveJewel_")
                .and_then(|n| n.parse::<u32>().ok());
            let Some((idx, &gid)) =
                slot_idx.and_then(|n| self.jewel_slot_gid.get(&n).map(|gid| (n, gid)))
            else {
                self.unsupported.log0(
                    format!("wg_jewel_slot:{ji}"),
                    sock_id,
                    "unknown_jewel_socket",
                );
                continue;
            };
            let Some(jewel) = entry.get("jewel").filter(|j| j.is_object()) else {
                continue;
            };
            let Entry::Vacant(socket) = jewels.entry(gid) else {
                self.unsupported.log0(
                    format!("wg_jewel_slot:{ji}"),
                    sock_id,
                    "duplicate_jewel_socket",
                );
                continue;
            };
            let tt_entry = tree.as_object().and_then(|m| m.get(&idx.to_string()));
            let jewel_unique = item_unique(jewel);
            let (jewel_base, base_radius) = self.tree_base(jewel, tt_entry, jewel_unique);
            let grant_start = build.radius_jewel_grants.len();

            let (packets, anoints) = socket.insert((Vec::new(), Vec::new()));
            let mut grants = RadiusGrants::default();
            let prefix = format!("wg_tree_jewel:{gid}");
            self.decode_jewel(
                jewel,
                &prefix,
                ModContext::Tree(base_radius.map(|_| &mut grants)),
                packets,
                anoints,
            )?;
            if base_radius.is_some() {
                grants.finish(
                    pack,
                    gid,
                    base_radius,
                    packets,
                    &mut build.radius_jewel_grants,
                );
                if jewel_unique == Some(true) && build.radius_jewel_grants.len() > grant_start {
                    build.unique_radius_jewel_sockets.insert(gid);
                }
                let before = packets.len();
                packets.retain(|p| !p.slots.is_empty());
                self.decoded -= before - packets.len();
            }
            let name = self.unique_jewel_name(jewel, jewel_unique);
            attach_identity(
                packets,
                0,
                Some(pack),
                jewel_base,
                jewel_unique,
                name,
                || format!("{prefix}:meta"),
            );
        }
        for (gid, (packets, anoints)) in jewels {
            if !packets.is_empty() {
                build.socketed_jewels.push((gid, packets));
            }
            if !anoints.is_empty() {
                build.socketed_jewel_anoints.push((gid, anoints));
            }
        }
        build.refresh_jewel_colours();

        Ok(())
    }
}
