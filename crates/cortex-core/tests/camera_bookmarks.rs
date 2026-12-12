//! Camera bookmarks (spec 16 test 22): saved and restored exactly; same name overwrites; bad input refused.
#![allow(
    clippy::unwrap_used,
    clippy::float_cmp,
    reason = "tests compare exact round trips"
)]

use cortex_core::camera;
use cortex_core::db::Db;
use serde_json::json;

#[test]
fn bookmarks_round_trip_exactly() {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("cortex.db"), &[4u8; 32]).unwrap();
    let w = db.writer();
    let cam = json!({"target": [0.3, -2.4, 0.012_345_678_9], "distance": 13.637_857_650_161_815,
        "yaw": -1.234_567_890_123_456_7, "pitch": -0.069_813_170_079_773_18, "fovY": 0.610_865_238_198_015_3,
        "panX": 88.0, "panY": 0.0, "roll": 0.25});
    let id = camera::save(&w, "anatomy", "Frontal", &cam, 1).unwrap();
    let list = camera::list(&w, "anatomy").unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["camera"], cam, "restored exactly");
    // same name overwrites, another view is separate
    let id2 = camera::save(
        &w,
        "anatomy",
        "Frontal",
        &json!({"target": [0, 0, 0], "distance": 5, "yaw": 0, "pitch": 0, "fovY": 0.6}),
        2,
    )
    .unwrap();
    assert_eq!(id, id2);
    assert_eq!(camera::list(&w, "clusters").unwrap().len(), 0);
    // incomplete camera and empty name are refused
    assert!(camera::save(&w, "anatomy", "x", &json!({"yaw": 1}), 3).is_err());
    assert!(camera::save(&w, "anatomy", " ", &cam, 3).is_err());
    assert!(camera::delete(&w, &id).unwrap());
    assert_eq!(camera::list(&w, "anatomy").unwrap().len(), 0);
}
