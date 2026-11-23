//! Frozen `NodeId` fixtures: changing the derivation is a hydration-contract
//! change, so these values are part of the wire between SSR and client.

use std::collections::BTreeMap;

use view_id::NodeId;

#[test]
fn golden_domain_key_fixtures() {
    assert_eq!(
        NodeId::from_domain_key("message", "conversation-uuid-1", 0).get(),
        15_220_015_118_236_098_676
    );
    assert_eq!(
        NodeId::from_domain_key("message", "conversation-uuid-1", 1).get(),
        15_220_016_217_747_726_887
    );
    assert_eq!(
        NodeId::from_domain_key("profile", "account-uuid-42", 0).get(),
        2_266_692_352_596_193_599
    );
    assert_eq!(
        NodeId::from_domain_key("timeline", "post-uuid-7", 3).get(),
        6_871_799_809_687_531_890
    );
}

#[test]
fn reorder_does_not_change_ids() {
    let keys = ["message-a", "message-b", "message-c"];
    let forward: BTreeMap<&str, NodeId> = keys
        .iter()
        .map(|key| (*key, NodeId::from_domain_key("message", key, 0)))
        .collect();
    let backward: BTreeMap<&str, NodeId> = keys
        .iter()
        .rev()
        .map(|key| (*key, NodeId::from_domain_key("message", key, 0)))
        .collect();
    assert_eq!(forward, backward);
    assert_eq!(
        forward
            .values()
            .copied()
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        keys.len(),
        "distinct domain keys keep distinct ids"
    );
}
