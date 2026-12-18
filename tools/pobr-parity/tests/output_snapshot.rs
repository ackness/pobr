//! L2: native PoBR outputs, independent of PoB2 references. See the maintainer guide.

use pobr_gamedata::GameData;
use pobr_parity::snapshot::{SnapshotOptions, verify_loaded_identity, verify_output_snapshot};

#[test]
fn output_snapshot_matches() {
    verify_output_snapshot(&SnapshotOptions::default()).unwrap_or_else(|error| panic!("{error}"));
}

#[test]
fn loaded_identity_mismatch_is_rejected_before_calculation() {
    let game = GameData::new(pobr_gamedata::current_data_dir());
    let actual = game
        .identity()
        .expect("prepared data identity")
        .sha256
        .clone();
    assert!(verify_loaded_identity(&game, &actual).is_ok());
    let wrong = "0".repeat(64);
    let err = verify_loaded_identity(&game, &wrong).unwrap_err();
    assert!(
        err.contains("prepared data does not match the lock"),
        "{err}"
    );
    assert!(err.contains(&wrong), "{err}");
}
