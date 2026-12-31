use super::*;
use crate::stage::GridPosition;

fn held(b: &BattleController, id: InstanceId, a: &AbilityRef) -> Vec<GridPosition> {
    let range = &b.unit(id).ranges[b.unit(id).ranges.len() - 1];
    assert!(b.ability(a).attached);
    let [x, y, _] = b.root_position(id);
    let mut tiles = b.find_tiles_in_range(range, (x, y));
    tiles.sort_by_key(|t| (t.row, t.col));
    tiles
}

/// 314B2E8, 314C8A0: the aura of char_1015_aglna2 lies over the attack range of its owner and follows it.
#[test]
fn an_aura_follows_the_attack_range_of_its_owner() {
    let aglna2 = (Character, "char_1015_aglna2", "AuraAbility");
    let mut plain = Shipped::open();
    plain.change(aglna2.0, aglna2.1, |_, record| {
        let own = record
            .iter_mut()
            .find(|part| part[0] == -6249966961198302373i64);
        // _useAttackRangeInsteadOfRangeId.
        own.unwrap()[2][11] = json!(0);
    });
    for (shipped, follows) in [(&*SHIPPED, true), (&plain, false)] {
        let (mut b, id, _) = two();
        let a = attach_of(shipped, &mut b, id, aglna2, &[]);
        let row = |b: &BattleController| {
            let rows = b.attack_ranges();
            let row = rows.iter().find(|row| row.id == id).unwrap();
            let mut tiles = row.current.to_vec();
            tiles.push(b.grid(id));
            tiles.sort_by_key(|t| (t.row, t.col));
            tiles.dedup();
            tiles
        };
        let own = vec![b.grid(id)];
        let before = row(&b);
        assert_eq!(
            held(&b, id, &a),
            if follows { before.clone() } else { own.clone() }
        );
        // The operator attacks further now.
        let selector = b.mode_selector(id).unwrap();
        let range = b.selector(&selector).range.clone().unwrap();
        let options = RangeOptions {
            id: Some("3-1".into()),
            radius: 0.,
        };
        b.update_range_options(&range, &options);
        b.range_changed(id);
        let after = row(&b);
        assert!(after.len() > before.len());
        assert_eq!(held(&b, id, &a), if follows { after } else { own.clone() });
        // 314B450: nothing is left of it but the range of the component.
        b.detach_ability(&a);
        let range = b.unit(id).ranges.last().unwrap().clone();
        let at = b.root_position(id);
        assert_eq!(b.find_tiles_in_range(&range, (at[0], at[1])), own);
    }
}
