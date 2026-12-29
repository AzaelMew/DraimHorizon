use claim_borders::{claim_observations, party, patting, schematic_share, seed_poi, typing};

const CLAIM_MEMORY: &str = "[DHC1] ";

#[test]
fn every_relay_feature_has_its_own_prefix() {
    let prefixes = [
        ("claim memory", CLAIM_MEMORY),
        ("claim observations", claim_observations::PREFIX),
        ("found points", seed_poi::PREFIX),
        ("party", party::PREFIX),
        ("pats", patting::PREFIX),
        ("schematic previews", schematic_share::PREFIX),
        ("typing bubbles", typing::PREFIX),
    ];
    for (i, (name, prefix)) in prefixes.iter().enumerate() {
        for (other, taken) in &prefixes[i + 1..] {
            assert!(
                !prefix.starts_with(taken) && !taken.starts_with(prefix),
                "{name} and {other} share {prefix:?}"
            );
        }
    }
}

#[test]
fn a_pat_is_not_taken_for_a_typing_message() {
    let event = patting::Event {
        target: 7,
        id: 42,
        sent_at: 1,
        dimension: "minecraft:overworld".into(),
    };
    let pat = patting::encode(&event).unwrap();
    assert!(pat.starts_with("[DHT1] "));
    assert!(!pat.starts_with(typing::PREFIX));
    assert_eq!(patting::decode(&pat).unwrap(), event);
    for message in [
        typing::Typing::Text("hello".into()),
        typing::Typing::Stopped,
    ] {
        let body = typing::encode(&message);
        assert!(!body.starts_with(patting::PREFIX));
        assert_eq!(typing::decode(&body), Some(message));
    }
}
