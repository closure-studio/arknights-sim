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

/// 31204D0, 31206BC: the count that is left goes to the shared board with each shot, and the next attack of the same
/// character takes it from there.
#[test]
fn the_count_that_is_left_lives_on_the_shared_board() {
    use crate::parts::behaviour::counter::Count;
    const KEY: &str = "aglna2_trigger_time";
    let aglna2 = (Character, "char_1015_aglna2", "RangedAttack");
    let shipped = |persists: i32| {
        let mut own = Shipped::open();
        own.change(aglna2.0, aglna2.1, |_, record| {
            let at = |record: &[serde_json::Value], id: i64| {
                record.iter().position(|part| part[0] == id).unwrap()
            };
            // Only the attack of her third skill is left of its class.
            for part in record.iter_mut() {
                let class = part[1].as_str().unwrap_or_default();
                if class.ends_with(".RangedAttack") && part[0] != 7336733111760583515i64 {
                    part[1] = json!(class.replace("RangedAttack", "MeleeAttack"));
                }
            }
            let counter = at(record, 1561303943368866651);
            let fields = record[counter][2].as_array_mut().unwrap();
            // _persistRemainingCountToSharedBlackboard, before its key.
            let last = fields.len() - 2;
            assert_eq!((&fields[last], &fields[last + 1]), (&json!(1), &json!(KEY)));
            fields[last] = json!(persists);
        });
        own
    };
    let left = |b: &BattleController, id| b.shared(id).board.int(KEY);
    let (own, plain) = (shipped(1), shipped(0));
    let (b, id, _) = two();
    let give = |shipped: &Shipped, b: &mut BattleController, most: f32| {
        let a = attach_of(shipped, b, id, aglna2, &[("trigger_time", most)]);
        let i = b.behaviour_index::<Count>(&a).unwrap();
        (a, i)
    };
    for (shipped, counts) in [(&own, [Some(5), Some(4), Some(3)]), (&plain, [None; 3])] {
        let mut b = b.clone();
        let (a, i) = give(shipped, &mut b, 5.);
        assert_eq!(left(&b, id), counts[0]);
        let class = b.ability(&a).behaviours[i].class.clone();
        let event = b.behaviour::<Count>(&a, i).event.unwrap();
        for (shot, count) in counts.iter().enumerate().skip(1) {
            class.event(&mut b, &a, i, event);
            class.event(&mut b, &a, i, AbilityEvent::CastEnd);
            assert_eq!(b.behaviour::<Count>(&a, i).used, shot as i32);
            assert_eq!(left(&b, id), *count);
        }
        let (a, i) = give(shipped, &mut b, 5.);
        let used = b.behaviour::<Count>(&a, i).used;
        assert_eq!(used, if counts[0].is_some() { 2 } else { 0 });
    }
    // 312075C, 31207E8: -1 is none, and more than the magazine holds is a full one.
    for (stored, used) in [(-1., 0), (0., 5), (9., 0), (-2., 5)] {
        let mut b = b.clone();
        b.shared_data(id).put(KEY, BlackboardValue::Number(stored));
        let (a, i) = give(&own, &mut b, 5.);
        assert_eq!(b.behaviour::<Count>(&a, i).used, used, "{stored}");
        assert_eq!(left(&b, id), Some(5 - used));
    }
}
