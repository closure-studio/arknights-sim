use super::*;
use crate::engine::{Buff, Flag, PlayerSide};
use crate::entity::BattleSide;
use std::sync::Arc;

#[test]
fn battle_side_is_absolute_and_default_player_still_needs_a_target() {
    let (mut b, id, mut s) = owner();
    let side = gate(
        "rogue_1_trigger_ability[on_born]",
        "IfTargetSide",
        "_sideMask",
    );
    let player = gate(
        "log_killed[filter_map_layer]",
        "FilterTargetWithPlayerSide",
        "_target",
    );
    passes(&mut b, &mut s, &side, true);
    b.unit_mut(id).side = BattleSide::Enemy;
    passes(&mut b, &mut s, &side, false);
    passes(&mut b, &mut s, &player, true);
    let old = s.buff.take();
    passes(&mut b, &mut s, &player, false);
    s.buff = old;
    Arc::make_mut(&mut b.running_game().run).current = PlayerSide::SideA;
    let mine = gate(
        "log_born[filter_player_side]",
        "FilterTargetWithPlayerSide",
        "_source",
    );
    b.unit_mut(id).player_side = PlayerSide::SideB;
    passes(&mut b, &mut s, &mine, false);
    b.unit_mut(id).player_side = PlayerSide::Default;
    passes(&mut b, &mut s, &mine, true);
}

#[test]
fn disappearance_does_not_mean_death_or_a_different_profession() {
    let (mut b, id, mut s) = owner();
    let alive = gate("enemy_dqwlpl_on_eat", "CheckUnitAlive", "_ownerType");
    let entity = gate(
        "trigger_ability[trigger]",
        "CheckEntityDisappeared",
        "_targetType",
    );
    let unit = gate("cripple", "CheckUnitInDisappearState", "_ownerType");
    let operator = gate("enemy_empgrd_blackring", "IsCharacter", "_targetType");
    for on in [false, true, false] {
        b.set_disappeared(id, on);
        passes(&mut b, &mut s, &entity, on);
        passes(&mut b, &mut s, &unit, on);
        passes(&mut b, &mut s, &alive, true);
    }
    b.unit_mut(id).hp = Fp::from(0);
    passes(&mut b, &mut s, &alive, false);
    passes(&mut b, &mut s, &operator, true);
    let index = b.character(id).data;
    Arc::make_mut(&mut b.running_game().run).squad[index].profession = 128;
    passes(&mut b, &mut s, &operator, false);
}

#[test]
fn disarm_blocks_the_ability_gate_without_stunning() {
    let (mut b, id, mut s) = owner();
    let gate = gate(
        "enemy_ftkbtt[switch_mode]",
        "CheckCanUseAtkOrCbt",
        "_targetType",
    );
    passes(&mut b, &mut s, &gate, true);
    b.add_buff(
        id,
        Some(id),
        Buff {
            key: "disarm".into(),
            lifetime: None,
            modifiers: vec![],
            flags: vec![Flag::ForceDisarmed],
        },
    )
    .unwrap()
    .unwrap();
    assert!(b.unit(id).can_use_ability());
    passes(&mut b, &mut s, &gate, false);
}

#[test]
fn enemy_hud_checks_type_and_hanging_stops_self_movement() {
    let (mut b, _, mut s) = owner();
    let hud = gate(
        "enemy_dhnzzh_passive_mark",
        "ModifyEnemySpUIFlag",
        "_isShow",
    );
    let moves = gate("enemy_hvymot_crash", "IfEnemyIsMovingBySelf", "_targetType");
    passes(&mut b, &mut s, &hud, false);
    let id = moving_enemy(&mut b);
    let sp = b.unit(id).sp.value();
    s.buff = b
        .add_buff(
            id,
            Some(id),
            Buff {
                key: "hud".into(),
                lifetime: None,
                modifiers: vec![],
                flags: vec![],
            },
        )
        .unwrap();
    s.source = Some(id);
    passes(&mut b, &mut s, &hud, true);
    assert_eq!(b.unit(id).sp.value(), sp);
    passes(&mut b, &mut s, &moves, true);
    b.enemy_mut(id).hanging = true;
    passes(&mut b, &mut s, &moves, false);
}
