//! Group → region (spec 16 test 13): stored assignments are stable; the automatic layout never moves a
//! group the human pinned.
#![allow(clippy::unwrap_used, reason = "tests")]

use cortex_core::anatomy;
use cortex_core::db::Db;

#[test]
fn assignment_is_stable_and_pins_win() {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("cortex.db"), &[5u8; 32]).unwrap();
    let w = db.writer();
    let auto = |items: &[(&str, &str, &str)]| {
        let v: Vec<(String, String, String)> = items
            .iter()
            .map(|(a, b, c)| ((*a).into(), (*b).into(), (*c).into()))
            .collect();
        anatomy::save_auto(&w, &v, 1).unwrap()
    };
    assert_eq!(
        auto(&[
            ("space", "spc_A", "Frontal lobe · left"),
            ("source", "src_B", "Temporal lobe · right")
        ]),
        2
    );
    // the same assignment again changes nothing
    assert_eq!(auto(&[("space", "spc_A", "Frontal lobe · left")]), 0);
    anatomy::pin(&w, "space", "spc_A", "Occipital lobe · left", true, 2).unwrap();
    // a later automatic run cannot move the pinned space
    assert_eq!(auto(&[("space", "spc_A", "Parietal lobe · left")]), 0);
    let list = anatomy::list(&w).unwrap();
    let a = list.iter().find(|x| x["group_id"] == "spc_A").unwrap();
    assert_eq!(a["region_id"], "occipital_lobe_left");
    assert_eq!(a["pinned"], true);
    assert!(anatomy::pin(&w, "nonsense", "x", "Insula · left", true, 3).is_err());
}
