//! Abilities of package b1.
use super::*;

/// 30740E8 and 3073F88: the token of char_1012_skadi2 gives the buffs of its aura in the name of its host, and none
/// without one.
#[test]
fn an_aura_of_a_token_gives_buffs_in_the_name_of_its_host() {
    const GIVEN: &str = "skadi2_s_1[protect]";
    let from = (Skill, "sktok_skadi2_1", "AuraWithHostAsSourceAbility");
    for linked in [true, false] {
        let (mut b, token, host) = edited_neighbours(|run| {
            run.templates.extend(KNOWN.clone());
            for name in [GIVEN, "switch_mode"] {
                run.templates.insert(name.into(), KNOWN["empty"].clone());
            }
        });
        let (own, uid) = (b.character(token).data, b.character(host).card_uid);
        let run = Arc::make_mut(&mut b.running_game().run);
        run.squad[own].linked = if linked { uid } else { uid + 100 };
        run.squad[own].token = Some(crate::entity::card::TokenData {
            no_tile_buff: false,
            policy: crate::entity::card::Policy::Default,
            side: crate::entity::BattleSide::Ally,
            infinite: false,
            recharge_once: false,
            hidden: false,
            ignore_excluded: false,
            initial: 1,
            rally: false,
            category: 1,
            rewrite: false,
            rewrite_all: false,
            height_only: false,
            height_by_self: false,
            allow_block: false,
            sync_sp: false,
            resource: false,
            trap: false,
            offset: crate::stage::GridPosition { row: 0, col: 0 },
            filter_tags: vec![],
        });
        let found = SHIPPED.ability(from.0, from.1, from.2).unwrap();
        b.unit_mut(token).searches = Arc::new(found.searches);
        b.set_up_searches(token);
        let mut specs = found.specs;
        specs.iter_mut().for_each(|spec| spec.active = true);
        let a = b.make_abilities(token, &specs).pop().unwrap();
        let mut with = data(&[]);
        with.range.id = Some("x-2".into());
        b.give_ability(&a, token, &with);
        b.attach_ability(&a, token, false);
        frames(&mut b, 3);
        let by = |b: &BattleController, id| b.enabled_buffs(host, GIVEN, By::Only(id)).count();
        assert_eq!(by(&b, Some(host)), usize::from(linked));
        assert_eq!(buffs(&b, host, GIVEN), usize::from(linked));
        b.detach_ability(&a);
        frames(&mut b, 1);
        assert_eq!(buffs(&b, host, GIVEN), 0);
    }
}
