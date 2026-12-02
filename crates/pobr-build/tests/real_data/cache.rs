use super::*;
use crate::build::CharacterIdentity;

fn build(level: u32) -> Build {
    Build::new().with_character(CharacterIdentity {
        level,
        class_name: "Ranger".into(),
        ascendancy_name: String::new(),
    })
}

pub fn trigger_memo_reuses_exact_source_selection_only() {
    use crate::build::SocketGroup;
    let data = BuildData::load(&pobr_gamedata::GameData::new(
        pobr_gamedata::current_data_dir(),
    ))
    .expect("data");
    let options = DataOrchestratorOptions::default();
    let first = build(80)
        .add_socket_group(
            SocketGroup::new()
                .with_gem_skill("ArmourBreakerPlayer", 10)
                .with_gem_skill("MetaCastOnCritPlayer", 10)
                .with_gem_skill("FireballPlayer", 10)
                .with_gem_skill("FireballPlayer", 10)
                .with_main_active_skill(3),
        )
        .with_main_socket_group(1);
    let mut second = first.clone();
    second.socket_groups[0].main_active_skill = Some(4);
    let mut cache = DataCalcCache::new(&data, &options, 4);
    for candidate in [&first, &second] {
        let expected = calculate_with_data(candidate, &data, &options).unwrap();
        assert_eq!(cache.get_or_compute(candidate).unwrap(), expected);
    }
    assert_eq!(cache.misses(), 2);
    assert!(
        cache.trigger_memo.borrow().hits > 0,
        "second selected skill should reuse identical source subcalc"
    );
    let previous_hits = cache.trigger_memo.borrow().hits;
    let mut altered = second.clone();
    altered.socket_groups[0].gem_skills[0].gem_level += 1;
    let expected = calculate_with_data(&altered, &data, &options).unwrap();
    assert_eq!(cache.get_or_compute(&altered).unwrap(), expected);
    assert_eq!(
        cache.trigger_memo.borrow().hits,
        previous_hits,
        "source gem level invalidates subcalc"
    );
}
