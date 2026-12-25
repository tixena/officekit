use core::time::Duration;
use std::time::UNIX_EPOCH;

use os_shim::System as _;
use os_shim::mock::MemorySystem;

use super::{guid, instant};

#[test]
fn an_instant_has_three_decimals() {
    let system = MemorySystem::new()
        .with_now(UNIX_EPOCH + Duration::from_millis(1_798_045_843_408))
        .unwrap();
    assert_eq!(instant(system.now()), "2026-12-23T17:10:43.408");
}

#[test]
fn an_instant_at_the_epoch_is_padded() {
    let system = MemorySystem::new().with_now(UNIX_EPOCH).unwrap();
    assert_eq!(instant(system.now()), "1970-01-01T00:00:00.000");
}

#[test]
fn a_guid_changes_with_its_count() {
    let time = "1970-01-01T00:00:00.000";
    let purpose = "comment Data!A1 officekit First thread";
    assert_eq!(
        guid(time, purpose, 0),
        "{8E7D22C7-6299-5286-B249-6E222418E541}"
    );
    assert_eq!(
        guid(time, purpose, 1),
        "{E8788E86-7006-50FF-97B1-C5A881F051B8}"
    );
}
