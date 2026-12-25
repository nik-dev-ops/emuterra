//! Freshness of a signed manifest: expiry, future dating and replay.

use emuterra_update::{CheckLog, Manifest, UpdateError, Version};

fn manifest(extra: serde_json::Value) -> Manifest {
    let mut value = serde_json::json!({
        "version": "1.5.0", "channel": "stable", "artefacts": []
    });
    for (k, v) in extra.as_object().unwrap() {
        value[k] = v.clone();
    }
    Manifest::from_json(&serde_json::to_vec(&value).unwrap()).unwrap()
}

fn v(text: &str) -> Version {
    Version::parse(text).unwrap()
}

#[test]
fn a_manifest_without_the_fields_is_fresh() {
    assert!(manifest(serde_json::json!({}))
        .check_fresh(1_000, None)
        .is_ok());
}

#[test]
fn an_expired_manifest_is_stale() {
    let m = manifest(serde_json::json!({"expires_at": 500}));
    assert!(matches!(
        m.check_fresh(1_000, None),
        Err(UpdateError::Stale { .. })
    ));
    assert!(m.check_fresh(100, None).is_ok());
}

#[test]
fn a_manifest_from_the_far_future_is_stale() {
    let m = manifest(serde_json::json!({"issued_at": 10_000_000}));
    assert!(matches!(
        m.check_fresh(1_000, None),
        Err(UpdateError::Stale { .. })
    ));
}

#[test]
fn a_manifest_below_the_highest_seen_is_a_replay() {
    let m = manifest(serde_json::json!({}));
    assert!(m.check_fresh(1, Some(&v("1.6.0"))).is_err());
    assert!(m.check_fresh(1, Some(&v("1.5.0"))).is_ok());
}

#[test]
fn the_record_keeps_the_highest_seen_and_the_epoch_together() {
    let dir = tempfile::tempdir().unwrap();
    let log = CheckLog::new(dir.path().join("check"));
    log.record(42).unwrap();
    log.record_seen(&v("1.5.0")).unwrap();
    log.record_seen(&v("1.4.0")).unwrap();
    assert_eq!(log.highest_seen(), Some(v("1.5.0")));
    assert_eq!(log.last_check(), Some(42));
    log.record(43).unwrap();
    assert_eq!(log.highest_seen(), Some(v("1.5.0")));
}
