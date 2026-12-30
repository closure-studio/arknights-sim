//! Direct slot overrides of the character subclasses. The prefab class, not the profession, selects these.
use super::character::CharacterClass;
use crate::engine::{
    BattleController as B, Fp, HitRangeProvider, HpSwitches, InstanceId as I, Modifier, TargetType,
    UnitClass,
};
use crate::entity::{
    BattleSide,
    card::{Policy, TokenData},
};
use crate::math::{Vec2, norm};
use crate::read::{Fields, Result, Rule::Data, Unused};
use crate::stage::GridPosition;
use std::sync::Arc;

type Class = Arc<dyn UnitClass>;
#[derive(Debug)]
struct Token {
    base: Class,
    data: TokenData,
}
impl UnitClass for Token {
    fn base(&self) -> Option<&dyn UnitClass> {
        Some(self.base.as_ref())
    }
    fn token_data(&self) -> Option<&TokenData> {
        Some(&self.data)
    }
    /// 2BAD6DC.
    fn mode_changed(&self, b: &mut B, id: I, last: Option<usize>) {
        self.base.mode_changed(b, id, last);
        let u = b.unit(id);
        if !u.dummy && last.is_some_and(|last| last != u.mode) {
            b.refresh_token_tiles(id);
        }
    }
    fn bear_unit(&self, b: &mut B, id: I) {
        b.character_mut(id).category = self.data.category;
        self.base.bear_unit(b, id);
    }
}
/// A token whose prefab class is not Token: Character.get_initSideType 2B5A228, Unit.get_category 2BC58F8.
pub(crate) const PLAIN: TokenData = TokenData {
    no_tile_buff: false,
    policy: Policy::Default,
    side: BattleSide::Ally,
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
    filter_tags: vec![],
    offset: GridPosition { row: 0, col: 0 },
};
fn token_fields(d: &mut dyn Fields) -> Result<Token> {
    let side = BattleSide::from_mask(d.whole("_sideType")?)
        .ok_or_else(|| d.reject("_sideType", Data("require an initial side")))?;
    let policy = match d.whole("_cardPolicy")? {
        0 => Policy::Default,
        1 => Policy::Unique,
        2 => Policy::Queued,
        _ => {
            return Err(d.reject(
                "_cardPolicy",
                Data("require DEFAULT (0), UNIQUE (1) or QUEUED (2)"),
            ));
        }
    };
    // Of the panel that tells of a tile (isFunctional 29942C8).
    d.ignore(Unused::Battle, &["_hideTileOptions"]);
    let data = TokenData {
        no_tile_buff: d.truth("_tokenCanBeOverlapDontAddTileBuff")?,
        policy,
        side,
        infinite: d.truth("_isInfinity")?,
        recharge_once: d.truth("_rechargeOnlyOnce")?,
        hidden: d.truth("_notShowInDeck")?,
        ignore_excluded: d.truth("_ignoreExcludeFromBattle")?,
        category: d.whole("_category")?,
        rewrite: d.truth("_rewriteTileOptions")?,
        height_only: d.truth("_rewriteTileHeightTypeOnMode")?,
        height_by_self: d.truth("_rewriteTileHeightTypeOnModeBySelf")?,
        allow_block: d.truth("_ignoreBlockAnyRoutes")?,
        ..PLAIN
    };
    Ok(Token {
        base: CharacterClass::read(d)?,
        data,
    })
}
pub(super) fn token(d: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(token_fields(d)?))
}

#[derive(Debug)]
struct Trap {
    base: Token,
    withdraw: bool,
    ignore_parent: bool,
    hp: Option<f32>,
    delay: Option<f32>,
    range: Option<Arc<str>>,
    radius: f32,
    free: bool,
}
fn trap_fields(d: &mut dyn Fields) -> Result<Trap> {
    let mut base = token_fields(d)?;
    base.data.trap = true;
    base.data.filter_tags = d.words("_filterTag")?;
    base.data.sync_sp = d.truth("_syncSpViaTiles")?;
    let custom = d.truth("_customInitHpRatio")?;
    let delay = d.truth("_customRecycleDelay")?;
    Ok(Trap {
        base,
        withdraw: d.truth("_withdrawable")?,
        ignore_parent: d.truth("_ignoreParentWithdrawable")?,
        hp: custom.then_some(d.real("_initHpRatio")?),
        delay: delay.then_some(d.real("_overrideRecycleDelay")?),
        range: d.word("_hitRangeId")?.map(Arc::from),
        radius: d.real("_blockRadiusSquare")?,
        free: d.truth("_alwaysBlockFreeOptimize")?,
    })
}
impl UnitClass for Trap {
    fn base(&self) -> Option<&dyn UnitClass> {
        Some(&self.base)
    }
    fn withdrawable(&self, b: &B, id: I) -> bool {
        self.withdraw && (self.ignore_parent || self.base.withdrawable(b, id))
    }
    fn init_hp(&self, b: &B, id: I) -> Fp {
        let max = b.unit(id).max_hp();
        self.hp
            .map_or(max, |v| (max * Fp::from_float(v)).clamp(Fp::from(1), max))
    }
    fn recycle_delay(&self, b: &B, id: I) -> f32 {
        self.delay.unwrap_or_else(|| self.base.recycle_delay(b, id))
    }
    fn always_block_free(&self, _: &B, _: I) -> bool {
        self.free
    }
    fn block_radius_square(&self, _: &B, _: I) -> f32 {
        self.radius
    }
    fn hit_range_id(&self, _: &B, _: I) -> Option<Arc<str>> {
        self.range.clone()
    }
    fn init_unit(&self, b: &mut B, id: I, dummy: bool) {
        self.base.init_unit(b, id, dummy);
        if self.free {
            // alwaysBlockFree 2BC2018.
            b.unit_mut(id).block.sides = 0;
        }
        if !dummy {
            b.cache_hit_tiles(id);
            if self.base.data.sync_sp {
                b.bind_sp(id);
            }
        }
    }
    fn direction_changed(&self, b: &mut B, id: I) {
        self.base.direction_changed(b, id);
        b.cache_hit_tiles(id);
    }
    fn set_sp(&self, b: &mut B, id: I, value: Fp) {
        if let Some(group) = b.character(id).sp_group.filter(|_| self.base.data.sync_sp) {
            for other in b.bound_characters(group) {
                self.base.set_sp(b, other, value);
            }
        } else {
            self.base.set_sp(b, id, value);
        }
    }
}
pub(super) fn trap(d: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(trap_fields(d)?))
}
// MapDependentTrap 187 and BossHudTrap 32/131 replace presentation, not the damage rule.
pub(super) fn map_trap(d: &mut dyn Fields) -> Result<Class> {
    d.ignore(Unused::Battle, &["_defaultSkin", "_skins"]);
    trap(d)
}

#[derive(Debug)]
struct Giant {
    base: Trap,
    /// `_minBlockDistToTarget`.
    least: f32,
}
impl UnitClass for Giant {
    fn base(&self) -> Option<&dyn UnitClass> {
        Some(&self.base)
    }
    fn locate_on_tile(&self, b: &mut B, id: I, manual: bool, free: bool) -> bool {
        b.locate_footprint(id, manual, free)
    }
    fn block_radius_square(&self, _: &B, _: I) -> f32 {
        0.499_990_37
    }
    fn block_least(&self, _: &B, _: I) -> f32 {
        self.least
    }
    /// 2BAE558: from any of its tiles.
    fn within_block_range(&self, b: &B, id: I, target: I, shrink: f32) -> bool {
        let [x, y, _] = b.root_position(target);
        let most = b.block_radius_square(id) - shrink;
        b.character(id).occupied.iter().any(|at| {
            let (col, row) = at.center();
            (x - col) * (x - col) + (y - row) * (y - row) <= most
        })
    }
}
pub(super) fn giant(d: &mut dyn Fields) -> Result<Class> {
    let mut trap = trap_fields(d)?;
    trap.base.data.rewrite_all = d.truth("_rewriteTileOptionsOnAllLocateTiles")?;
    d.below("_locateRangeOffset", &mut |v| {
        trap.base.data.offset =
            crate::stage::GridPosition::from_vector_position(v.real("x")?, v.real("y")?);
        Ok(())
    })?;
    let least = d.real("_minBlockDistToTarget")?;
    Ok(Arc::new(Giant { base: trap, least }))
}

#[derive(Debug)]
struct Rally {
    base: Trap,
    kept: Vec<String>,
}
pub(super) fn rally(d: &mut dyn Fields) -> Result<Class> {
    let mut base = trap_fields(d)?;
    base.base.data.rally = true;
    d.ignore(Unused::Battle, &["_showFullHpOnBorn"]);
    Ok(Arc::new(Rally {
        base,
        kept: d.words("_retainedBuffsWhenDead")?,
    }))
}
impl UnitClass for Rally {
    fn base(&self) -> Option<&dyn UnitClass> {
        Some(&self.base)
    }
    fn withdrawable(&self, b: &B, id: I) -> bool {
        self.base.withdrawable(b, id) && b.character(id).category != 2
    }
    fn withdraw(&self, b: &mut B, id: I, dead: bool, force: bool, manual: bool) -> bool {
        if !b.unfinished(id) || !force && !self.withdrawable(b, id) {
            return false;
        }
        if b.character(id).category == 1 {
            b.set_hp(id, Fp::default(), HpSwitches::default());
            true
        } else {
            self.base.withdraw(b, id, dead, force, manual)
        }
    }
    /// SwitchCategory 2BB9218: both directions clear, only TRAP_OR_ITEM signals fake death.
    fn switch_category(&self, b: &mut B, id: I, category: i32) {
        self.base.switch_category(b, id, category);
        if !self.kept.is_empty() {
            b.clear_buffs_but(id, &self.kept, true);
        }
        if b.character(id).category == 2 {
            b.rally_dead(id);
        }
    }
}

fn lose_one(b: &mut B, id: I, m: &mut Modifier) {
    b.set_hp(id, b.unit(id).hp - Fp::from(1), HpSwitches::default());
    m.real_delta = Fp::from(-1);
}
#[derive(Debug)]
struct Prop(Trap);
pub(super) fn prop(d: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(Prop(trap_fields(d)?)))
}
impl UnitClass for Prop {
    fn base(&self) -> Option<&dyn UnitClass> {
        Some(&self.0)
    }
    fn write_modifier(&self, b: &mut B, id: I, m: &mut Modifier, force: bool) -> bool {
        if m.target_type() == TargetType::Hp && m.final_delta() < Fp::default() {
            lose_one(b, id, m);
            true
        } else {
            self.0.write_modifier(b, id, m, force)
        }
    }
}
/// Only whom it blocks can hit it (Phatm2TokenHitRangeProvider.IsInHitRange 2BB8834).
#[derive(Debug)]
struct Caged;
impl HitRangeProvider for Caged {
    fn reaches(&self, b: &B, id: I, source: Option<I>, _: GridPosition) -> bool {
        source.is_some_and(|source| b.blocked_by(id).contains(&source))
    }
}
/// m_checkedBlock and m_blockCnt.
#[derive(Clone, Default)]
struct Caught {
    checked: bool,
    volume: i32,
}
#[derive(Debug)]
struct Cage(Token);
pub(super) fn cage(d: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(Cage(token_fields(d)?)))
}
impl UnitClass for Cage {
    fn base(&self) -> Option<&dyn UnitClass> {
        Some(&self.0)
    }
    fn tick_unit(&self, b: &mut B, id: I, dt: Fp) {
        self.0.tick_unit(b, id, dt);
        if b.alive(id) && b.unit(id).block.list.is_empty() {
            b.suicide(id, true, true);
        }
    }
    /// 2BB734C.
    fn init_unit(&self, b: &mut B, id: I, dummy: bool) {
        self.0.init_unit(b, id, dummy);
        b.unit_mut(id).own.add(Caught::default());
        b.limit_hits(
            id,
            "PHATM2_TOKEN_HIT_RANGE_CHECKER_PROVIDER".into(),
            Arc::new(Caged),
        );
    }
    /// 2BB72B8.
    fn block_cnt(&self, b: &B, id: I) -> i32 {
        match b.unit(id).own.find::<Caught>() {
            Some(own) if !own.checked => own.volume,
            _ => b.unit(id).block.total,
        }
    }
    /// 2BB79FC: once for all, everybody who can be blocked, by their UID.
    fn search_blockee(&self, b: &mut B, id: I, force: bool) {
        if b.unit(id).own.get::<Caught>().checked && !force {
            return;
        }
        *b.unit_mut(id).own.get_mut::<Caught>() = Caught::default();
        b.clear_blockees(id);
        if b.unit(id).block_free() {
            return;
        }
        let hp = b.unit(id).hp + b.unit(id).max_hp();
        b.set_hp(id, hp, HpSwitches::default());
        // 2BB7C54 and 2BB8408: those of the side of the enemies, without a weight and without a volume.
        let found = b.tables().of_side(BattleSide::Enemy).iter().copied();
        let found = found.filter(|&enemy| b.is_enemy(enemy) && b.takes_blocker(id, enemy));
        let found = b.filter_by_volume(found, 128, |_| (0., 0));
        for enemy in found {
            let volume = b.enemy(enemy).block_volume();
            b.unit_mut(id).own.get_mut::<Caught>().volume += volume;
            b.add_blockee(id, enemy);
        }
        b.unit_mut(id).own.get_mut::<Caught>().checked = true;
    }
    /// 2BB7EE4: it stays where it is, unless it is farther than that.
    fn block_offset(&self, b: &mut B, id: I, _: Vec2, enemy: I) -> Vec2 {
        let [[x, y, _], [col, row, _]] = [enemy, id].map(|id| b.root_position(id));
        let (x, y) = (x - col, y - row);
        let most = Fp::from_float(0.2); // DIST_MAX 2BB8700
        if !Fp::from_float((x * x + y * y).sqrt()).above(most) {
            return (x, y);
        }
        let (x, y) = norm((x, y));
        let far = b.random_imp().range_fp(Fp::from(0), most).as_float();
        (x * far, y * far)
    }
    fn write_modifier(&self, b: &mut B, id: I, m: &mut Modifier, force: bool) -> bool {
        match m.target_type() {
            TargetType::Ep => self.0.write_modifier(b, id, m, force),
            TargetType::Hp
                if m.source(b)
                    .is_some_and(|s| b.is_enemy(s) && b.blocked_by(id).contains(&s)) =>
            {
                if m.final_delta() < Fp::default() {
                    lose_one(b, id, m);
                }
                true
            }
            _ => false,
        }
    }
}
#[derive(Debug)]
struct Resource {
    base: Trap,
    per_hit: bool,
}
fn resource(d: &mut dyn Fields, per_hit: bool) -> Result<Class> {
    let mut base = trap_fields(d)?;
    base.base.data.resource = true;
    Ok(Arc::new(Resource { base, per_hit }))
}
pub(super) fn sandbox(d: &mut dyn Fields) -> Result<Class> {
    resource(d, false)
}
pub(super) fn sandbox_v3(d: &mut dyn Fields) -> Result<Class> {
    resource(d, true)
}
impl UnitClass for Resource {
    fn base(&self) -> Option<&dyn UnitClass> {
        Some(&self.base)
    }
    fn init_unit(&self, b: &mut B, id: I, dummy: bool) {
        self.base.init_unit(b, id, dummy);
        if !self.per_hit {
            b.initialize_stock(id);
        }
    }
    fn bear_unit(&self, b: &mut B, id: I) {
        self.base.bear_unit(b, id);
        if !self.per_hit && b.character(id).stock <= 0 {
            b.set_hp(id, Fp::from(-1), HpSwitches::default());
        }
    }
    fn set_hp(&self, b: &mut B, id: I, mut hp: Fp, switches: HpSwitches) {
        if hp.at_most(Fp::default()) && b.character(id).stock > 0 {
            b.drop_stock(id);
            if b.character(id).stock > 0 {
                hp = b.unit(id).max_hp();
            }
        }
        self.base.set_hp(b, id, hp, switches);
    }
    fn write_modifier(&self, b: &mut B, id: I, m: &mut Modifier, force: bool) -> bool {
        if self.per_hit && m.target_type() == TargetType::Hp && m.final_delta() < Fp::default() {
            lose_one(b, id, m);
            true
        } else {
            self.base.write_modifier(b, id, m, force)
        }
    }
}
