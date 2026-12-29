#[path = "../platforms/horizon/overlay/crate/pat.rs"]
mod pat;

#[test]
fn a_published_pat_reaches_its_player_until_it_is_cleared() {
    let arm = pat::Arm {
        model: pat::Model {
            entity: 9,
            join: 73,
        },
        left: Some(false),
        weight: 1.0,
        rotation: [-2.0, 0.0, 0.0],
    };
    pat::publish(&[arm]);
    assert_eq!(pat::arm_of(false, 9), Some(arm));
    assert_eq!(pat::arm_of(true, 9), None);
    assert_eq!(pat::pose_for(9, 73), Some(arm));
    assert_eq!(pat::blend([0.0; 3], arm), [-2.0, 0.0, 0.0]);
    pat::publish(&[]);
    assert_eq!(pat::arm_of(false, 9), None);
}
