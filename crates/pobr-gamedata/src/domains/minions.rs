//! `overlay/minions.json` loader — minion entries projected by
//! `tools/pobr-pack` from target client facts plus PoBR-owned curated
//! membership in `rules/policies/actors-minions.json` (schema in
//! [`pobr_data::catalog::actors`]).
//!
//! Consumer (zero wiring): once the orchestrator recognizes a summon gem,
//! it looks up the `MinionEntryDef` by id and builds the input for
//! `env.add_minion_from_def`; the hand-transcribed constants
//! (`pobr_data::minion::minion_def_*`) are locked value-equal by a load
//! unit test and will be deleted at A6.

use pobr_data::catalog::actors::MinionsDef;

use crate::{GameData, LoadError};

impl GameData {
    /// Loads the minion entry table (always resolved under `overlay/`).
    /// Returns `Ok(None)` when the file is missing (an old data pack
    /// without this overlay domain) — missing-table tolerance; other
    /// I/O / parse errors still propagate, not silenced.
    pub fn minions(&self) -> Result<Option<MinionsDef>, LoadError> {
        match self.load_json_at::<MinionsDef>(self.overlay_path("minions.json")) {
            Ok(def) => Ok(Some(def)),
            Err(LoadError::Io { ref source, .. })
                if source.kind() == std::io::ErrorKind::NotFound =>
            {
                Ok(None)
            }
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::GameData;

    #[test]
    fn synthetic_minions_and_spectres_preserve_exact_numeric_fields() {
        let dir = std::env::temp_dir().join(format!(
            "pobr-gamedata-minions-synth-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("overlay")).unwrap();

        let minions_json = serde_json::json!({
            "minions": [{
                "id": "SyntheticZombie",
                "name": "Synthetic Zombie",
                "life": 0.7,
                "damage": 0.75,
                "damage_spread": 0.2,
                "attack_time": 1.17,
                "attack_range": 11.0,
                "accuracy": 1.0,
                "crit_chance": 5.0,
                "base_movement_speed": 30.0,
                "fire_resist": 0.0,
                "cold_resist": 0.0,
                "lightning_resist": 0.0,
                "chaos_resist": 0.0,
                "base_damage_ignores_attack_speed": true,
                "spectre_reservation": 0.0,
                "companion_reservation": 0.0
            }]
        });
        let spectres_json = serde_json::json!({
            "minions": [{
                "id": "Metadata/Monsters/Synthetic/CocoonSpectre",
                "name": "Synthetic Spectre",
                "life": 2.2,
                "damage": 1.1,
                "damage_spread": 0.2,
                "attack_time": 1.0,
                "attack_range": 12.0,
                "accuracy": 1.0,
                "crit_chance": 5.0,
                "base_movement_speed": 35.0,
                "fire_resist": 20.0,
                "cold_resist": 20.0,
                "lightning_resist": 20.0,
                "chaos_resist": 0.0,
                "armour": 0.4,
                "evasion": 0.8,
                "energy_shield": 0.25,
                "spectre_reservation": 50.0,
                "companion_reservation": 0.0
            }]
        });
        std::fs::write(
            dir.join("overlay/minions.json"),
            serde_json::to_vec(&minions_json).unwrap(),
        )
        .unwrap();
        std::fs::write(
            dir.join("overlay/spectres.json"),
            serde_json::to_vec(&spectres_json).unwrap(),
        )
        .unwrap();

        let data = GameData::new(&dir);
        let minions = data.minions().unwrap().unwrap();
        assert_eq!(minions.minions.len(), 1);
        let zombie = &minions.minions[0];
        assert_eq!(zombie.id, "SyntheticZombie");
        assert_eq!(zombie.life, 0.7);
        assert_eq!(zombie.damage, 0.75);
        assert!(zombie.base_damage_ignores_attack_speed);
        assert_eq!(zombie.armour, None);

        let spectres = data.spectres().unwrap().unwrap();
        assert_eq!(spectres.minions.len(), 1);
        let spectre = &spectres.minions[0];
        assert_eq!(spectre.id, "Metadata/Monsters/Synthetic/CocoonSpectre");
        assert_eq!(spectre.life, 2.2);
        assert_eq!(spectre.armour, Some(0.4));
        assert_eq!(spectre.evasion, Some(0.8));
        assert_eq!(spectre.energy_shield, Some(0.25));
        assert!(!spectre.base_damage_ignores_attack_speed);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
