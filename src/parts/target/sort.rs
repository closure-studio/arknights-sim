//! The kinds of sort (FilterType, cs 511395) that the data ask for.
use crate::engine::{BattleController, Fp, InstanceId, Reference, Weights};
use crate::entity::Attribute;

type Own = Option<Weights>;

fn plain(weight: Fp) -> Own {
    let prior = Fp::from(0);
    Some(Weights { prior, weight })
}

/// ALL 2B03DA8: by the time of creation, which the UIDs follow (2B03E54).
pub(in crate::parts) fn all(_: &mut BattleController, _: InstanceId, _: &Reference) -> Own {
    plain(Fp::from(0))
}

/// CREATED_TIME_DES 2B082D0, including entities born on the same tick.
pub(in crate::parts) fn newest(b: &mut BattleController, id: InstanceId, _: &Reference) -> Own {
    plain(Fp::default() - b.unit(id).created)
}
/// KALSIT_M3_SELECTOR 2B0AA6C: linked, same uid and the id on the trait board all get priority zero.
pub(in crate::parts) fn linked_hp(
    b: &mut BattleController,
    id: InstanceId,
    source: &Reference,
) -> Own {
    let mut weights = hp_ratio_not_full_asc(b, id, source)?;
    let preferred = source
        .id
        .filter(|&own| b.is_character(own) && b.is_character(id))
        .is_some_and(|own| {
            let uid = b.character(own).card_uid;
            b.character_data(id).linked == uid
                || b.character(id).card_uid == uid
                || b.character_data(own).overlap_board.text("char_id")
                    == Some(b.character_data(id).member.character.as_str())
        });
    weights.prior = Fp::from(i32::from(!preferred));
    Some(weights)
}

/// Entity.hpRatio 27B2FE4.
pub(in crate::parts) fn hp_ratio(battle: &BattleController, id: InstanceId) -> Fp {
    let unit = battle.unit(id);
    (unit.hp / unit.max_hp()).clamp(Fp::from(0), Fp::from(1))
}

/// HP_RATIO_ASC 2B04164.
pub(in crate::parts) fn hp_ratio_asc(
    battle: &mut BattleController,
    id: InstanceId,
    _: &Reference,
) -> Own {
    plain(hp_ratio(battle, id))
}

/// HP_RATIO_NOT_FULL_ASC 2B03E78: no one at full HP.
pub(in crate::parts) fn hp_ratio_not_full_asc(
    battle: &mut BattleController,
    id: InstanceId,
    _: &Reference,
) -> Own {
    let ratio = hp_ratio(battle, id);
    ratio.below(Fp::from(1)).then(|| plain(ratio)).flatten()
}

fn by_hatred(battle: &BattleController, id: InstanceId, prior: Fp) -> Own {
    let weight = -battle.hatred(id);
    Some(Weights { prior, weight })
}

pub(in crate::parts) fn hp_des(b: &mut BattleController, id: InstanceId, _: &Reference) -> Own {
    by_hatred(b, id, -b.unit(id).hp)
}
pub(in crate::parts) fn hp_asc(b: &mut BattleController, id: InstanceId, _: &Reference) -> Own {
    by_hatred(b, id, b.unit(id).hp)
}
pub(in crate::parts) fn max_hp_des(b: &mut BattleController, id: InstanceId, _: &Reference) -> Own {
    by_hatred(b, id, -b.unit(id).max_hp())
}
pub(in crate::parts) fn hp_ratio_des(
    b: &mut BattleController,
    id: InstanceId,
    _: &Reference,
) -> Own {
    by_hatred(b, id, -hp_ratio(b, id))
}

/// 2B058D8: the cross product also vanishes behind the owner.
pub(in crate::parts) fn on_axis(
    b: &mut BattleController,
    id: InstanceId,
    source: &Reference,
) -> Own {
    let owner = source.id?;
    let (a, c) = (b.grid(owner), b.grid(id));
    let (x, y) = (a.col - c.col, a.row - c.row);
    let mut distance = x.abs() + y.abs();
    let (dy, dx) = crate::stage::map::FOUR[b.unit(owner).direction as usize];
    if dx * y == dy * x {
        distance -= (10 + b.unit(id).taunt()) * 1000;
    }
    by_hatred(b, id, Fp::from(distance))
}

/// HATRED_DES 2B04A04.
pub(in crate::parts) fn hatred_des(
    battle: &mut BattleController,
    id: InstanceId,
    _: &Reference,
) -> Own {
    by_hatred(battle, id, Fp::from(0))
}

/// NOT_STUNNED_HATRED_DES 2B04BDC. Entity.isStunned includes both stun flags.
pub(in crate::parts) fn not_stunned(
    b: &mut BattleController,
    id: InstanceId,
    _: &Reference,
) -> Own {
    if b.unit(id).stunned() {
        return None;
    }
    by_hatred(b, id, Fp::default())
}

/// BLOCK_COUNT_DES 2B06990: capacity, not the number currently blocked.
pub(in crate::parts) fn block_count(
    b: &mut BattleController,
    id: InstanceId,
    _: &Reference,
) -> Own {
    by_hatred(b, id, -Fp::from(b.block_cnt(id)))
}

/// HATRED_DES_FLY_FIRST 2B05058.
pub(in crate::parts) fn hatred_des_fly_first(
    battle: &mut BattleController,
    id: InstanceId,
    _: &Reference,
) -> Own {
    by_hatred(battle, id, Fp::from(i32::from(battle.on_ground(id))))
}

/// DEF_DES 2B04DF8, then the hatred.
pub(in crate::parts) fn def_des(
    battle: &mut BattleController,
    id: InstanceId,
    _: &Reference,
) -> Own {
    by_hatred(battle, id, -battle.unit(id).get(Attribute::Def))
}

/// DEF_ASC 2B04F2C: only the defence reverses relative to DEF_DES.
pub(in crate::parts) fn def_asc(
    battle: &mut BattleController,
    id: InstanceId,
    _: &Reference,
) -> Own {
    by_hatred(battle, id, battle.unit(id).get(Attribute::Def))
}

/// BLOCK_CNT_NO_ZERO_DIST_TO_SOURCE_ASC 2B09E40 checks capacity, not current occupancy.
pub(in crate::parts) fn nearest_blocker(
    battle: &mut BattleController,
    id: InstanceId,
    source: &Reference,
) -> Own {
    if !battle.is_character(id) || battle.block_cnt(id) <= 0 {
        return None;
    }
    dist_to_source_asc(battle, id, source)
}

/// DIST_TO_SOURCE_ASC 2B056A8: by the square, which is one of binary32.
pub(in crate::parts) fn dist_to_source_asc(
    battle: &mut BattleController,
    id: InstanceId,
    source: &Reference,
) -> Own {
    let (x, y) = source.at;
    let [a, b, _] = battle.root_position(id);
    plain(Fp::from_float((x - a) * (x - a) + (y - b) * (y - b)))
}

/// RANDOM 2B05E18: one draw of `randomImp` for each candidate, be it the only one.
pub(in crate::parts) fn random(battle: &mut BattleController, _: InstanceId, _: &Reference) -> Own {
    plain(Fp::from_float(battle.random_imp().value()))
}

/// MASS_DES 2B08048, then the hatred.
pub(in crate::parts) fn mass_des(
    battle: &mut BattleController,
    id: InstanceId,
    _: &Reference,
) -> Own {
    by_hatred(battle, id, -Fp::from(battle.unit(id).mass_level()))
}
