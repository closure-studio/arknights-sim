//! The kinds of sort (FilterType, cs 511395) that the data ask for.
use crate::engine::{BattleController, Fp, InstanceId, Reference, Weights};
use crate::entity::Attribute;

type Own = Option<Weights>;

fn plain(weight: Fp) -> Own {
    let prior = Fp::from(0);
    Some(Weights { prior, weight })
}

/// 2B084A8; WEIGHT_FOR_COL initialized at 2B0C5B8.
pub(in crate::parts) fn grid_order(b: &mut BattleController, id: InstanceId, _: &Reference) -> Own {
    let grid = b.grid(id);
    plain(Fp::from(1000 * grid.col - grid.row))
}

/// ALL 2B03E54 and CREATED_TIME_ASC 2B08484 use creation time; rank breaks ties by UID.
pub(in crate::parts) fn oldest(b: &mut BattleController, id: InstanceId, _: &Reference) -> Own {
    plain(b.unit(id).created)
}

/// CREATED_TIME_DES 2B082D0, including entities born on the same tick.
pub(in crate::parts) fn newest(b: &mut BattleController, id: InstanceId, _: &Reference) -> Own {
    plain(Fp::default() - b.unit(id).created)
}
pub(in crate::parts) fn hp_then_newest(
    b: &mut BattleController,
    id: InstanceId,
    source: &Reference,
) -> Own {
    Some(Weights {
        prior: hp_ratio(b, id),
        ..newest(b, id, source)?
    })
}

/// AMMO_NOT_FULL_ASC_CREATED_TIME_DES_FIRST 2B0B274: only an affecting magazine that can take a round back
/// comes first; everybody stays a candidate.
pub(in crate::parts) fn ammo_not_full(
    b: &mut BattleController,
    id: InstanceId,
    source: &Reference,
) -> Own {
    Some(Weights {
        prior: Fp::from(i32::from(!crate::parts::skill::Ammunition::recoverable(
            b, id,
        ))),
        ..newest(b, id, source)?
    })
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

/// 2B0B140: absolute missing SP first, even at full HP.
pub(in crate::parts) fn sp_loss_hp(b: &mut BattleController, id: InstanceId, _: &Reference) -> Own {
    let sp = &b.unit(id).sp;
    Some(Weights {
        prior: sp.value() - Fp::from(sp.max),
        weight: hp_ratio(b, id),
    })
}

/// Entity.hpRatio 27B2FE4.
pub(in crate::parts) fn hp_ratio(battle: &BattleController, id: InstanceId) -> Fp {
    let unit = battle.unit(id);
    (unit.hp / unit.max_hp()).clamp(Fp::from(0), Fp::from(1))
}

/// HP_RATIO_ASC_DIST_TO_SOURCE_ASC 2B04340: full HP remains eligible.
pub(in crate::parts) fn hp_then_distance(
    b: &mut BattleController,
    id: InstanceId,
    source: &Reference,
) -> Own {
    Some(Weights {
        prior: hp_ratio(b, id),
        ..dist_to_source_asc(b, id, source)?
    })
}

/// HP_RATIO_ASC_HATRED_DES 2B04214: full HP remains eligible.
pub(in crate::parts) fn hp_then_hatred(
    b: &mut BattleController,
    id: InstanceId,
    _: &Reference,
) -> Own {
    by_hatred(b, id, hp_ratio(b, id))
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

/// 2B03F8C: flight here is the character's block mode, not its movement.
pub(in crate::parts) fn hp_fly_first(
    b: &mut BattleController,
    id: InstanceId,
    source: &Reference,
) -> Own {
    let mut weights = hp_ratio_not_full_asc(b, id, source)?;
    let fly = b.is_character(id) && b.unit(id).block.mode == crate::stage::map::MotionMode::Fly;
    weights.prior = Fp::from(i32::from(!fly));
    Some(weights)
}

/// 2B08888: HP is the prior weight, and a recovering gauge counts as full.
pub(in crate::parts) fn hp_then_ep(b: &mut BattleController, id: InstanceId, _: &Reference) -> Own {
    let prior = hp_ratio(b, id);
    let max = b.max_ep(id);
    let ep = &b.unit(id).ep;
    let weight = if ep.recovering { max } else { ep.minimum(max) };
    (prior.below(Fp::from(1)) || weight.below(max)).then_some(Weights { prior, weight })
}

/// 2B08A98: same full-gauge exclusion as 2B08888, but EP takes precedence.
pub(in crate::parts) fn ep_then_hp(
    b: &mut BattleController,
    id: InstanceId,
    source: &Reference,
) -> Own {
    let Weights { prior, weight } = hp_then_ep(b, id, source)?;
    Some(Weights {
        prior: weight,
        weight: prior,
    })
}

/// LOWLAND_FIRST_CREATED_TIME_DES 2B05318.
pub(in crate::parts) fn lowland_newest(
    b: &mut BattleController,
    id: InstanceId,
    source: &Reference,
) -> Own {
    Some(Weights {
        prior: Fp::from(i32::from(b.tile(b.root_tile(id)?).highland)),
        ..newest(b, id, source)?
    })
}

/// HATRED_DES_HIGH_LAND_FIRST 2B09560: not the dynamic height.
pub(in crate::parts) fn highland_first(
    b: &mut BattleController,
    id: InstanceId,
    _: &Reference,
) -> Own {
    by_hatred(
        b,
        id,
        Fp::from(i32::from(!b.tile(b.root_tile(id)?).highland)),
    )
}

/// HATRED_DES_LOW_LAND_FIRST 2B093E8.
pub(in crate::parts) fn lowland_hatred(
    b: &mut BattleController,
    id: InstanceId,
    _: &Reference,
) -> Own {
    by_hatred(
        b,
        id,
        Fp::from(i32::from(b.tile(b.root_tile(id)?).highland)),
    )
}

/// 2B05490: deployment type, not the height of the occupied tile.
pub(in crate::parts) fn melee_hatred(
    b: &mut BattleController,
    id: InstanceId,
    _: &Reference,
) -> Own {
    let melee = b.is_character(id) && b.character(id).build_condition.buildable & 1 != 0;
    by_hatred(b, id, Fp::from(i32::from(!melee)))
}

/// TILE_HEIGHT_DES 2B09144 / 2993734 includes dynamic and overlap heights.
pub(in crate::parts) fn height_des(b: &mut BattleController, id: InstanceId, _: &Reference) -> Own {
    by_hatred(
        b,
        id,
        Fp::from_float(-b.tile(b.root_tile(id)?).locate_height()),
    )
}

/// 2B0A048: recovery lowers priority without excluding the candidate.
pub(in crate::parts) fn not_recovering(
    b: &mut BattleController,
    id: InstanceId,
    _: &Reference,
) -> Own {
    by_hatred(b, id, Fp::from(i32::from(b.unit(id).ep.recovering)))
}

/// HATRED_DES_COLD_FIRST_THEN_NOT_FROZEN 2B08DD4: a frozen one comes last even while it is also cold.
pub(in crate::parts) fn frozen_last(
    b: &mut BattleController,
    id: InstanceId,
    _: &Reference,
) -> Own {
    use crate::entity::Flag;
    let unit = b.unit(id);
    let prior = if unit.has(Flag::Frozen) {
        2
    } else {
        i32::from(!unit.has(Flag::Cold))
    };
    by_hatred(b, id, Fp::from(prior))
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
/// 2B06864: current HP doesn't affect the priority.
pub(in crate::parts) fn max_hp_asc(b: &mut BattleController, id: InstanceId, _: &Reference) -> Own {
    by_hatred(b, id, b.unit(id).max_hp())
}
/// 2B06114, 2B061D8: epArray[1], even during recovery.
pub(in crate::parts) fn sanity_des(b: &mut BattleController, id: InstanceId, _: &Reference) -> Own {
    by_hatred(b, id, -b.unit(id).ep.left(crate::entity::Element::Sanity))
}
/// 2B0625C: epArray[2].
pub(in crate::parts) fn water_des(b: &mut BattleController, id: InstanceId, _: &Reference) -> Own {
    by_hatred(b, id, -b.unit(id).ep.left(crate::entity::Element::Water))
}
/// 2B04B0C: the one that enemies want least.
pub(in crate::parts) fn hatred_asc(b: &mut BattleController, id: InstanceId, _: &Reference) -> Own {
    plain(b.hatred(id))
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

/// CROSS_ONLY_WITH_HATRED_DES 2B09AF0; 2B0219C uses the default gap.
pub(in crate::parts) fn cross_hatred(
    b: &mut BattleController,
    id: InstanceId,
    source: &Reference,
) -> Own {
    let (a, c) = (b.grid(source.id?), b.grid(id));
    if a.row != c.row && a.col != c.col {
        return None;
    }
    hatred_des(b, id, source)
}

/// DIST_TO_EXIT_DES 2B0B508: only enemies, the farthest from the exit first (distToExit 2B794D8).
pub(in crate::parts) fn exit_farthest(
    b: &mut BattleController,
    id: InstanceId,
    _: &Reference,
) -> Own {
    if !b.is_enemy(id) {
        return None;
    }
    let at = b.move_cursor(id);
    let distance = match b.has_cursor(at) {
        true => b.cursor(at).estimate(b.stage(), b.enemy(id).map_position()),
        false => 0.,
    };
    plain(Fp::from_float(-distance))
}

/// HATRED_DES 2B04A04.
pub(in crate::parts) fn hatred_des(
    battle: &mut BattleController,
    id: InstanceId,
    _: &Reference,
) -> Own {
    by_hatred(battle, id, Fp::from(0))
}

/// 2B0717C / 27B5530: spare Invisible alone when testing target freedom.
pub(in crate::parts) fn invisible_first(
    b: &mut BattleController,
    id: InstanceId,
    _: &Reference,
) -> Own {
    use crate::entity::{Flag, Spared};
    let unit = b.unit(id);
    if unit.is_target_free(Spared {
        flag: Some(Flag::Invisible),
        combos: 0,
    }) {
        return None;
    }
    by_hatred(b, id, Fp::from(i32::from(!unit.has(Flag::Invisible))))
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

/// ONLY_LEVITATED_HATRED_DES 2B04CF0
pub(in crate::parts) fn levitated(
    b: &mut BattleController,
    id: InstanceId,
    source: &Reference,
) -> Own {
    if !b.unit(id).has(crate::entity::Flag::Levitate) {
        return None;
    }
    hatred_des(b, id, source)
}

/// BLOCK_COUNT_DES 2B06990: capacity, not the number currently blocked.
pub(in crate::parts) fn block_count(
    b: &mut BattleController,
    id: InstanceId,
    _: &Reference,
) -> Own {
    by_hatred(b, id, -Fp::from(b.block_cnt(id)))
}

/// BLOCK_COUNT_ASC_CREATED_TIME_DES_FIRST 2B0A744.
pub(in crate::parts) fn block_count_then_newest(
    b: &mut BattleController,
    id: InstanceId,
    source: &Reference,
) -> Own {
    Some(Weights {
        prior: Fp::from(b.block_cnt(id)),
        ..newest(b, id, source)?
    })
}

/// 2B0A890: class before hatred. 2B02188: DEFAULT gap.
pub(in crate::parts) fn character_first(
    b: &mut BattleController,
    id: InstanceId,
    _: &Reference,
) -> Own {
    by_hatred(b, id, Fp::from(i32::from(!b.is_character(id))))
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

/// MAGIC_RESIST_DES 2B0AEF4, then the hatred.
pub(in crate::parts) fn res_des(b: &mut BattleController, id: InstanceId, _: &Reference) -> Own {
    by_hatred(b, id, -b.unit(id).get(Attribute::Res))
}

/// DEF_ASC 2B04F2C: only the defence reverses relative to DEF_DES.
pub(in crate::parts) fn def_asc(
    battle: &mut BattleController,
    id: InstanceId,
    _: &Reference,
) -> Own {
    by_hatred(battle, id, battle.unit(id).get(Attribute::Def))
}

pub(in crate::parts) fn atk_des(b: &mut BattleController, id: InstanceId, _: &Reference) -> Own {
    by_hatred(b, id, -b.unit(id).atk())
}

pub(in crate::parts) fn unblocked(b: &mut BattleController, id: InstanceId, _: &Reference) -> Own {
    by_hatred(b, id, Fp::from(i32::from(b.in_combat(id))))
}

/// HATRED_DES_BLOCKED_FIRST 2B06D18: the opposite of 22.
pub(in crate::parts) fn blocked_first(
    b: &mut BattleController,
    id: InstanceId,
    _: &Reference,
) -> Own {
    by_hatred(b, id, Fp::from(i32::from(!b.in_combat(id))))
}

pub(in crate::parts) fn elite(b: &mut BattleController, id: InstanceId, _: &Reference) -> Own {
    let preferred = b.is_enemy(id) && matches!(b.enemy(id).level_type, 1 | 2);
    by_hatred(b, id, Fp::from(i32::from(!preferred)))
}

/// ATK_DES_ELITE_BOSS_FIRST 2B098F0: elite/boss enemies first, then ATK descending.
pub(in crate::parts) fn atk_des_elite_boss_first(
    b: &mut BattleController,
    id: InstanceId,
    _: &Reference,
) -> Own {
    let preferred = b.is_enemy(id) && matches!(b.enemy(id).level_type, 1 | 2);
    Some(Weights {
        prior: Fp::from(i32::from(!preferred)),
        weight: -b.unit(id).atk(),
    })
}

/// 2B0A4E4: a live blocker implies combat (2B7BBE8).
pub(in crate::parts) fn blocked_by_owner(
    b: &mut BattleController,
    id: InstanceId,
    source: &Reference,
) -> Own {
    let own = b.is_enemy(id) && b.in_combat(id) && b.blocker(id) == source.id;
    by_hatred(b, id, Fp::from(i32::from(!own)))
}

/// 2B0794C: exclude combo immunity, not the current sleep state.
pub(in crate::parts) fn exclude_sleep_immune(
    b: &mut BattleController,
    id: InstanceId,
    source: &Reference,
) -> Own {
    if b.unit(id)
        .attributes
        .flags
        .combo_immune(crate::entity::Spared::SLEEP.combos)
    {
        return None;
    }
    hatred_des(b, id, source)
}

/// HATRED_DES_SLEEPING_LAST_EXCLUDE_SLEEP_IMMUNE 2B07794.
pub(in crate::parts) fn sleeping_last(
    b: &mut BattleController,
    id: InstanceId,
    source: &Reference,
) -> Own {
    Some(Weights {
        prior: Fp::from(i32::from(sleeping(b, id))),
        ..exclude_sleep_immune(b, id, source)?
    })
}

pub(super) fn sleeping(b: &BattleController, id: InstanceId) -> bool {
    // 270063C: SLEEPING (combo 0) includes nightmares, unlike a single flag.
    b.unit(id).attributes.flags.combo(1, false)
}

pub(in crate::parts) fn sleeping_first(
    b: &mut BattleController,
    id: InstanceId,
    _: &Reference,
) -> Own {
    by_hatred(b, id, Fp::from(i32::from(!sleeping(b, id))))
}

pub(in crate::parts) fn sleeping_mass(
    b: &mut BattleController,
    id: InstanceId,
    source: &Reference,
) -> Own {
    let mut weights = mass_des(b, id, source)?;
    if sleeping(b, id) {
        // 2B08F70, 2B0C5B8: an offset, not a separate sort key.
        weights.prior = weights.prior - Fp::from(1000);
    }
    Some(weights)
}

// 27557AC locks listed entries, not just enabled ones.
pub(in crate::parts) fn has_resistable(b: &BattleController, id: InstanceId) -> bool {
    let buffs = &b.unit(id).buffs;
    buffs.listed().any(|uid| buffs.resistable(uid))
}

/// 2B0B028: keep even a full-health candidate with no resistable buff.
pub(in crate::parts) fn resistable_even_full(
    b: &mut BattleController,
    id: InstanceId,
    _: &Reference,
) -> Own {
    Some(Weights {
        prior: Fp::from(i32::from(!has_resistable(b, id))),
        weight: hp_ratio(b, id),
    })
}

/// 2B07A9C: only a listed resistable buff admits a full-health candidate.
pub(in crate::parts) fn resistable_first(
    b: &mut BattleController,
    id: InstanceId,
    _: &Reference,
) -> Own {
    let weight = hp_ratio(b, id);
    if has_resistable(b, id) {
        return plain(weight);
    }
    weight.below(Fp::from(1)).then_some(Weights {
        prior: Fp::from(1),
        weight,
    })
}

pub(in crate::parts) fn resistable(
    b: &mut BattleController,
    id: InstanceId,
    source: &Reference,
) -> Own {
    if !has_resistable(b, id) {
        return None;
    }
    hp_ratio_not_full_asc(b, id, source)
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

pub(in crate::parts) fn farthest(
    b: &mut BattleController,
    id: InstanceId,
    source: &Reference,
) -> Own {
    plain(-dist_to_source_asc(b, id, source)?.weight)
}

/// HATRED_DES_DIST_FARTHER_FIRST 2B07D80.
pub(in crate::parts) fn farther_first(
    b: &mut BattleController,
    id: InstanceId,
    source: &Reference,
) -> Own {
    let prior = farthest(b, id, source)?.weight;
    by_hatred(b, id, prior)
}

pub(in crate::parts) fn forward(
    b: &mut BattleController,
    id: InstanceId,
    source: &Reference,
) -> Own {
    let (dx, dy) = crate::math::DIRECTIONS[b.unit(source.id?).direction as usize];
    let [x, y, _] = b.root_position(id);
    let dot = dx * (x - source.at.0) + dy * (y - source.at.1);
    if dot < -crate::math::EPS {
        return None;
    }
    plain(Fp::from_float(dot))
}

pub(in crate::parts) fn wounded_random(
    b: &mut BattleController,
    id: InstanceId,
    source: &Reference,
) -> Own {
    // 2B06F58 draws even for a full-health candidate.
    let weights = random(b, id, source);
    hp_ratio_not_full_asc(b, id, source)?;
    weights
}

/// RANDOM 2B05E18: one draw of `randomImp` for each candidate, be it the only one.
pub(in crate::parts) fn random(battle: &mut BattleController, _: InstanceId, _: &Reference) -> Own {
    plain(Fp::from_float(battle.random_imp().value()))
}

/// STAY_STILL_RANDOM 2B0A2F4: whoever moves takes a random number too.
pub(in crate::parts) fn still_random(
    battle: &mut BattleController,
    id: InstanceId,
    source: &Reference,
) -> Own {
    let weights = random(battle, id, source);
    weights.filter(|_| crate::parts::node::condition::stays_still(battle, id))
}

/// MASS_DES 2B08048, then the hatred.
pub(in crate::parts) fn mass_des(
    battle: &mut BattleController,
    id: InstanceId,
    _: &Reference,
) -> Own {
    by_hatred(battle, id, -Fp::from(battle.unit(id).mass_level()))
}

/// 2B0B9D0: a unit without a skill comes after everyone with SP.
pub(in crate::parts) fn sp_ratio_then_newest(
    b: &mut BattleController,
    id: InstanceId,
    source: &Reference,
) -> Own {
    let prior = if b.unit(id).sp.max < 1 {
        Fp::from(1)
    } else {
        -b.sp_ratio(id)
    };
    Some(Weights {
        prior,
        ..newest(b, id, source)?
    })
}

/// 2B07494.
pub(in crate::parts) fn nightmare_then_sleeping(
    b: &mut BattleController,
    id: InstanceId,
    _: &Reference,
) -> Own {
    const NIGHTMARE: u64 = 1 << 3;
    let prior = if b.unit(id).attributes.flags.combo(NIGHTMARE, false) {
        0
    } else if sleeping(b, id) {
        1
    } else {
        2
    };
    by_hatred(b, id, Fp::from(prior))
}
