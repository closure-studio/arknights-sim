//! Buff grants with either a snapshot of recipients or a live side table.
use super::buff::{derived, new_buff};
use super::flow::options;
use super::modifier::Area;
use super::{Site, one_of, optional_key, require, target, wants};
use crate::engine::ability::Channel;
use crate::engine::action::{ALL, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType as Target, Snapshot};
use crate::engine::{
    BattleController, Blackboard, BlackboardValue, BuffId, InstanceId, ObjectPtr, OptionsData,
    Sort, TargetOptions,
};
use crate::entity::{AbilityPtr, BattleSide, BuffData};
use crate::read::Rule::Abilities;
use crate::read::{Fields, Object, Result, Unused, every};
use std::sync::Arc;

type Node = Result<Box<dyn ActionNode>>;

#[derive(Debug)]
pub(super) struct Grant {
    pub(super) data: Arc<BuffData>,
    pub(super) ends: Option<bool>,
}
impl Grant {
    fn read(n: &mut Object<'_>, site: &mut Site<'_, '_>) -> Result<Self> {
        let buff = n.get("_buff")?.object()?;
        Ok(Self {
            data: new_buff(n, buff, None, site)?,
            ends: derived(n)?,
        })
    }
    pub(super) fn give(
        &self,
        b: &mut BattleController,
        to: InstanceId,
        source: impl Into<Option<InstanceId>>,
        board: Blackboard,
        ability: Option<&AbilityPtr>,
        parent: Option<BuffId>,
    ) {
        let child = b.create_buff((to, source.into()), &self.data, board, ability, None);
        self.link(b, child, parent);
    }
    fn link(&self, b: &mut BattleController, child: Option<BuffId>, parent: Option<BuffId>) {
        if let (Some(child), Some(parent), Some(ends)) = (child, parent, self.ends) {
            b.derive(child, parent, ends);
        }
    }
}

#[derive(Debug)]
struct Override {
    owner: Target,
    grant: Grant,
    key: Option<String>,
    /// `_skinIdBlackboardKey` with `_hookEffectBySkinId`.
    skin: Option<String>,
    fallback: String,
    index: Arc<crate::parts::effect::Index>,
}
impl Override {
    fn named<'a>(key: Option<&'a str>, bb: &'a Blackboard) -> Option<&'a str> {
        key.or_else(|| bb.text("effect")).filter(|k| !k.is_empty())
    }
    fn effect<'a>(key: Option<&'a str>, bb: &'a Blackboard, fallback: &'a str) -> &'a str {
        Self::named(key, bb).unwrap_or(fallback)
    }
}

pub(in crate::parts) fn override_effect(n: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    let skin = if n.bool("_hookEffectBySkinId")? {
        Some(optional_key(n, "_skinIdBlackboardKey")?.unwrap_or_default())
    } else {
        n.ignore(Unused::Native, &["_skinIdBlackboardKey"]);
        None
    };
    let owner = target(n, "_buffOwner")?;
    let buff = n.get("_buff")?.object()?;
    let grant = Grant {
        data: new_buff(n, buff, owner, site)?,
        ends: derived(n)?,
    };
    let key = optional_key(n, "_effectKey")?;
    let template = grant.data.template.as_deref().unwrap();
    let fallback = site.t.raw[template]["effectKey"]
        .as_str()
        .unwrap_or_default();
    let request = Override::effect(key.as_deref(), site.board, fallback);
    let index = super::damage::effect_index(
        n,
        site,
        request,
        if key.is_some() {
            "_effectKey"
        } else {
            "blackboard[effect]"
        },
    )?;
    Ok(Box::new(Override {
        owner,
        grant,
        key,
        skin,
        fallback: fallback.into(),
        index,
    }))
}
impl ActionNode for Override {
    fn allowed_source(&self) -> SourceType {
        crate::engine::action::BUFF
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some((owner, parent)) = b.action_target(s, self.owner).zip(s.buff) else {
            return false;
        };
        let bb = b.board(board);
        // 31B224C / 2BEE450: resolve the override before joining the child's board.
        let mut key = Self::effect(self.key.as_deref(), bb, &self.fallback);
        // 31B2184, 31B21F8: only a key of its own, not the effect of the template.
        let named = Self::named(self.key.as_deref(), bb);
        if let (Some(field), Some(named)) = (&self.skin, named) {
            let skin = bb.text(field).unwrap_or_default();
            // 279F5DC, 27A8720: a skin without registered pairs keeps the key.
            let Some(hooked) = self.index.hooked(skin, named) else {
                let key = named.to_owned();
                b.refuse_effect(key);
                return false;
            };
            key = hooked;
        }
        let effect = (!key.is_empty()).then(|| (Arc::from(key), self.index.clone()));
        let copy = self.grant.data.join(bb);
        let source = b.action_target(s, Target::BuffSource);
        let ability = b.buff_ability(parent);
        let child = b.create_buff_with_effect(
            (owner, source),
            &self.grant.data,
            copy,
            ability.as_ref(),
            None,
            effect,
        );
        self.grant.link(b, child, s.buff);
        true
    }
}

fn side(n: &mut Object<'_>, field: &str) -> Result<BattleSide> {
    one_of(
        n,
        field,
        &[
            ("ALLY", BattleSide::Ally),
            ("ENEMY", BattleSide::Enemy),
            ("NEUTRAL", BattleSide::Neutral),
        ],
        Abilities("require a single side"),
    )
}

#[derive(Debug)]
enum Give {
    FromHost {
        from: Target,
        to: Target,
        target_host: bool,
        grant: Grant,
    },
    FromTarget {
        /// None selects the source's host (31BA3C8).
        to: Option<Target>,
        from: Target,
        grant: Grant,
    },
    Side {
        side: BattleSide,
        professions: Option<i32>,
        anonymous: bool,
        grant: Grant,
    },
}

/// CreateBuffUseHostAsSource 31BCB0C. AddBuff dereferences snapshot.buff at 31BCDF0.
pub(in crate::parts) fn from_host(n: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    if site.names.is_empty() {
        return Err(n.reject("$type", Abilities("require a parent buff")));
    }
    let to = target(n, "_targetType")?;
    let target_host = n.bool("_createOnTargetHost")?;
    let buff = n.get("_buffData")?.object()?;
    Ok(Box::new(Give::FromHost {
        from: target(n, "_sourceType")?,
        to,
        target_host,
        grant: Grant {
            data: new_buff(n, buff, (!target_host).then_some(to), site)?,
            ends: derived(n)?,
        },
    }))
}

/// CreateBuffToHost 31BA24C / GatherBuffs 31BA4C8.
pub(in crate::parts) fn host(n: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    let buff = n.get("_buffData")?.object()?;
    Ok(Box::new(Give::FromTarget {
        to: None,
        from: target(n, "_sourceType")?,
        grant: Grant {
            data: new_buff(n, buff, None, site)?,
            ends: derived(n)?,
        },
    }))
}
pub(in crate::parts) fn from_target(n: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    let to = target(n, "_buffOwner")?;
    let from = target(n, "_target")?;
    let buff = n.get("_buff")?.object()?;
    let grant = Grant {
        data: new_buff(n, buff, to, site)?,
        ends: derived(n)?,
    };
    Ok(Box::new(Give::FromTarget {
        to: Some(to),
        from,
        grant,
    }))
}
pub(in crate::parts) fn to_side(n: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Give::Side {
        side: side(n, "_sideMask")?,
        professions: None,
        anonymous: n.bool("_noSource")?,
        grant: Grant::read(n, site)?,
    }))
}
pub(in crate::parts) fn to_profession(n: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    let buff = n.get("_buffData")?.object()?;
    Ok(Box::new(Give::Side {
        side: BattleSide::Ally,
        professions: Some(n.mask(
            "_professionMask",
            crate::parts::target::options::PROFESSIONS,
        )?),
        anonymous: false,
        grant: Grant {
            data: new_buff(n, buff, None, site)?,
            ends: derived(n)?,
        },
    }))
}
impl ActionNode for Give {
    fn allowed_source(&self) -> SourceType {
        match self {
            Self::FromTarget { to: Some(_), .. }
            | Self::Side {
                professions: Some(_),
                ..
            } => crate::engine::action::BUFF,
            _ => ALL,
        }
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        match self {
            Self::FromHost {
                from,
                to,
                target_host,
                grant,
            } => {
                let Some(host) = b.action_target(s, *from).and_then(|id| b.host_of(id)) else {
                    return false;
                };
                let Some(mut owner) = b.action_target(s, *to) else {
                    return false;
                };
                if *target_host {
                    let Some(id) = b.host_of(owner) else {
                        return false;
                    };
                    owner = id;
                }
                let ability = s.buff.and_then(|id| b.buff_ability(id));
                grant.give(
                    b,
                    owner,
                    host,
                    grant.data.join(b.board(board)),
                    ability.as_ref(),
                    s.buff,
                );
            }
            Self::FromTarget { from, to, grant } => {
                let Some(from) = b.action_target(s, *from) else {
                    return false;
                };
                let to = match to {
                    Some(to) => b.action_target(s, *to),
                    None => b.any_unit(from).and_then(|_| b.host_of(from)),
                };
                let Some(to) = to else { return false };
                let ability = s.buff.and_then(|id| b.buff_ability(id));
                grant.give(
                    b,
                    to,
                    from,
                    grant.data.join(b.board(board)),
                    ability.as_ref(),
                    s.buff,
                );
            }
            Self::Side {
                side,
                professions,
                anonymous,
                grant,
            } => {
                if !anonymous && s.buff.is_none() {
                    return false;
                }
                let parent = s.buff.filter(|_| !*anonymous);
                let mut i = 0;
                // 31BC2F4 re-reads the live list after nested OnBuffStart callbacks.
                while let Some(&to) = b.tables().of_side(*side).get(i) {
                    i += 1;
                    if b.any_unit(to).is_none() {
                        continue;
                    }
                    // 31B48C0 / 2BF7BE0: even a wildcard profession mask requires a Character.
                    if professions.is_some_and(|mask| {
                        !b.is_character(to) || mask != 0 && b.profession(to) & !mask != 0
                    }) {
                        continue;
                    }
                    let source = parent.and_then(|_| b.action_target(s, Target::BuffSource));
                    let ability = parent.and_then(|id| b.buff_ability(id));
                    grant.give(
                        b,
                        to,
                        source,
                        grant.data.join(b.board(board)),
                        ability.as_ref(),
                        parent,
                    );
                }
            }
        }
        true
    }
}

/// CreateBuffToBlockee.Execute 31BA6D0.
#[derive(Debug)]
struct Blockees {
    owner: Target,
    both: bool,
    grant: Grant,
}
pub(in crate::parts) fn blockees(n: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Blockees {
        owner: target(n, "_buffOwner")?,
        both: n.bool("_considerEnemyAsBlocker")?,
        grant: Grant::read(n, site)?,
    }))
}
impl ActionNode for Blockees {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(owner) = b.action_target(s, self.owner) else {
            return false;
        };
        let mut targets = Vec::new();
        if b.is_enemy(owner) {
            targets.extend(b.blocker(owner));
        }
        if self.both || b.is_character(owner) {
            targets.extend(b.blocked_by(owner));
        }
        if targets.is_empty() {
            return false;
        }
        let copy = self.grant.data.join(b.board(board));
        for id in targets {
            let ability = s.ability.as_ref().map(|a| AbilityPtr::new(b, a));
            self.grant
                .give(b, id, owner, copy.clone(), ability.as_ref(), s.buff);
        }
        true
    }
}

/// CreateBuffToCurTarget 31BB8CC, GatherBuffs 31BBE2C.
#[derive(Debug)]
struct Current(Target, Grant);

pub(in crate::parts) fn current(n: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    // 31BBBD8 dereferences snapshot.buff for the ability.
    if site.names.is_empty() {
        return Err(n.reject("$type", Abilities("require a parent buff")));
    }
    Ok(Box::new(Current(
        target(n, "_buffSource")?,
        Grant::read(n, site)?,
    )))
}

impl ActionNode for Current {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(source) = b.action_target(s, self.0) else {
            return false;
        };
        let selector =
            super::damage::current_attack(b, source).and_then(|a| b.ability_selector(&a));
        let Some(selector) = selector else {
            return true;
        };
        let found = b.find_targets(&selector).unwrap_or_default();
        let copy = b.board(board).clone();
        for id in found {
            let ability = s.buff.and_then(|parent| b.buff_ability(parent));
            self.1.give(
                b,
                id,
                source,
                self.1.data.join(&copy),
                ability.as_ref(),
                s.buff,
            );
        }
        true
    }
}

/// CreateBuffUseAbilitySelector.Execute 31C142C.
#[derive(Debug)]
struct Selected {
    source: Target,
    anchor: Target,
    from: Option<Target>,
    name: String,
    exclude: Option<Target>,
    giver: Option<Target>,
    fail_empty: bool,
    count: bool,
    grant: Grant,
}

pub(in crate::parts) fn selected(n: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    // Both AddBuff calls dereference snapshot.buff (31C1A0C, 31C1B70).
    if site.names.is_empty() {
        return Err(n.reject("$type", Abilities("require a parent buff")));
    }
    let mut switched = |on, name| {
        if n.bool(on)? {
            target(n, name).map(Some)
        } else {
            n.ignore(Unused::Native, &[name]);
            Ok(None)
        }
    };
    Ok(Box::new(Selected {
        from: switched("_useAbilityFromTarget", "_abilityFromTargetType")?,
        exclude: switched("_excludeTarget", "_excludeTargetType")?,
        giver: switched("_overrideBuffSourceType", "_buffSourceType")?,
        source: target(n, "_sourceType")?,
        anchor: target(n, "_targetType")?,
        name: optional_key(n, "_abilityName")?.unwrap_or_default(),
        fail_empty: n.bool("_actionFailedIfNoTarget")?,
        count: n.bool("_assignTargetCntToBB")?,
        grant: Grant::read(n, site)?,
    }))
}

impl ActionNode for Selected {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let get = |t| b.action_target(s, t);
        let (Some(source), Some(anchor), Some(parent)) =
            (get(self.source), get(self.anchor), s.buff)
        else {
            return false;
        };
        let Some(from) = get(self.from.unwrap_or(self.source)) else {
            return false;
        };
        let giver = self.giver.and_then(get).unwrap_or(source);
        let name = b.board(board).text("ability_name").unwrap_or(&self.name);
        if name.is_empty() {
            return false;
        }
        let Some(ability) = b.named_ability(from, name) else {
            return false;
        };
        let Some(selector) = b.ability_selector(&ability) else {
            return true;
        };
        if let Some(exclude) = self.exclude {
            if !b.selector(&selector).class.can_exclude() {
                return false;
            }
            if let Some(id) = get(exclude) {
                b.exclude_target(&selector, id);
            }
        }
        let [x, y, _] = b.root_position(anchor);
        let input = b
            .selector(&selector)
            .ability
            .as_ref()
            .and_then(|a| b.input_target(a));
        let found = b
            .find_targets_at(&selector, (x, y), input)
            .unwrap_or_default();
        // 31C1D54: the failure exit bypasses ClearExcludeTarget.
        if self.fail_empty && found.is_empty() {
            return false;
        }
        let mut copy = b.board(board).clone();
        if self.count {
            copy.put("cnt", BlackboardValue::Number(found.len() as f32));
        }
        for id in found {
            let ability = b.buff_ability(parent);
            self.grant.give(
                b,
                id,
                giver,
                self.grant.data.join(&copy),
                ability.as_ref(),
                s.buff,
            );
        }
        if self.exclude.is_some() {
            b.clear_excluded(&selector);
        }
        true
    }
}

/// CreateBuffInRange.Execute 31B5A94, _DoAddBuffToTargets 31B80F4.
#[derive(Debug)]
struct InRange {
    source: Target,
    anchor: Target,
    area: Search,
    options: Arc<OptionsData>,
    exclude: bool,
    /// `_removeExcludeTargetBeforeShrink`
    exclude_first: bool,
    exclude_attack: bool,
    /// `_limitMaxTarget`
    limited: bool,
    grants: Vec<Grant>,
}

#[derive(Debug)]
enum Search {
    Area(Area),
    /// As `Mode`: whose attack names the range.
    Attack {
        target: bool,
    },
    /// The unit whose current mode names the range: the target if set, else the source.
    Mode {
        target: bool,
    },
    Display {
        target: bool,
        mode: i32,
        side: BattleSide,
    },
}

pub(in crate::parts) fn in_range(n: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    let source = target(n, "_sourceType")?;
    require(
        n,
        Abilities,
        wants! {
            "_useHostAsSource": "false", "_useCentainSide": "false",
            "_randomTarget": "false",
            "_alwaysIncudeCurAtkTarget": "false", "_alwaysIncludeSourceBlocker": "false",
            "_filterByBuildableType": "false", "_filterTargets": "false",
        },
    );
    n.ignore(
        Unused::Native,
        &[
            "_side",
            "_allowedBuildableType",
            "_filterByTags",
            "_allowFilterTags",
            "_filterType",
            "_maxTargetKey",
        ],
    );
    let area = if n.bool("_useRadius")? {
        n.ignore(
            Unused::Native,
            &[
                "_useRangeToShow",
                "_useGlobalRange",
                "_useAttackRange",
                "_useCurrentModeRange",
                "_checkGiantTrapAllLocateTiles",
                "_rangeId",
            ],
        );
        Search::Area(Area::Radius(n.float("_radius")?, false))
    } else {
        n.ignore(Unused::Native, &["_radius"]);
        if n.bool("_useRangeToShow")? {
            n.ignore(
                Unused::Native,
                &[
                    "_useGlobalRange",
                    "_useAttackRange",
                    "_useCurrentModeRange",
                    "_checkGiantTrapAllLocateTiles",
                    "_rangeId",
                ],
            );
            Search::Display {
                target: n.bool("_useTargetRangeInsteadOfSource")?,
                mode: n.int("_rangeModeIndex")?,
                side: side(n, "_rangeTargetSideType")?,
            }
        } else if n.bool("_useGlobalRange")? {
            n.ignore(
                Unused::Native,
                &[
                    "_useAttackRange",
                    "_useCurrentModeRange",
                    "_checkGiantTrapAllLocateTiles",
                    "_rangeId",
                ],
            );
            Search::Area(Area::Global)
        } else {
            require(
                n,
                Abilities,
                wants! { "_checkGiantTrapAllLocateTiles": "false" },
            );
            if n.bool("_useAttackRange")? {
                n.ignore(Unused::Native, &["_useCurrentModeRange", "_rangeId"]);
                Search::Attack {
                    target: n.bool("_useTargetRangeInsteadOfSource")?,
                }
            } else if n.bool("_useCurrentModeRange")? {
                n.ignore(Unused::Native, &["_rangeId"]);
                Search::Mode {
                    target: n.bool("_useTargetRangeInsteadOfSource")?,
                }
            } else {
                Search::Area(Area::Range(optional_key(n, "_rangeId")?))
            }
        }
    };
    if matches!(area, Search::Area(_)) {
        n.ignore(Unused::Native, &["_useTargetRangeInsteadOfSource"]);
    }
    if !matches!(area, Search::Display { .. }) {
        n.ignore(Unused::Native, &["_rangeModeIndex", "_rangeTargetSideType"]);
    }
    let ends = derived(n)?;
    // 31B8E38 adds the buff without a parent, but 31B8EC0 derives it from one.
    if site.names.is_empty() && ends.is_some() {
        return Err(n.reject("_isDerivedBuff", Abilities("require a parent buff")));
    }
    let grants = read_grants(n, site, ends)?;
    Ok(Box::new(InRange {
        source,
        anchor: target(n, "_targetType")?,
        options: options(n)?,
        exclude: n.bool("_excludeTarget")?,
        exclude_first: n.bool("_removeExcludeTargetBeforeShrink")?,
        exclude_attack: n.bool("_excludeCurAtkTarget")?,
        limited: n.bool("_limitMaxTarget")?,
        area,
        grants,
    }))
}

fn grants(n: &mut Object<'_>, site: &mut Site<'_, '_>) -> Result<Vec<Grant>> {
    let ends = derived(n)?;
    read_grants(n, site, ends)
}

fn read_grants(
    n: &mut Object<'_>,
    site: &mut Site<'_, '_>,
    ends: Option<bool>,
) -> Result<Vec<Grant>> {
    let buffs = n.get("_buffs")?;
    if buffs.value.is_null() {
        return Ok(Vec::new());
    }
    every(buffs.indexed()?.map(|buff| {
        Ok(Grant {
            data: new_buff(n, buff.object()?, None, site)?,
            ends,
        })
    }))
}

#[derive(Debug)]
struct OnTile {
    side: BattleSide,
    options: Arc<OptionsData>,
    range: Option<String>,
    source: Target,
    grants: Vec<Grant>,
}

pub(in crate::parts) fn on_tile(n: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    n.ignore(Unused::Native, &["_hasSource"]);
    Ok(Box::new(OnTile {
        side: side(n, "_side")?,
        options: options(n)?,
        range: optional_key(n, "_rangeId")?,
        source: target(n, "_buffSourceType")?,
        grants: read_grants(n, site, None)?,
    }))
}

impl ActionNode for OnTile {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    // 31C5784 / 31C615C: facing UP, explicit side, no source-layer predicate.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(tile) = s.tile else { return false };
        let options = TargetOptions::bind_from(self.options.clone(), b, self.side, ObjectPtr::NULL);
        let range = b
            .board(board)
            .text("range_id")
            .or(self.range.as_deref())
            .unwrap_or_default();
        for id in b.find_on_tiles(range, tile, 0, &options) {
            for grant in &self.grants {
                let copy = grant.data.join(b.board(board));
                let source = b.action_target(s, self.source);
                grant.give(b, id, source, copy, None, None);
            }
        }
        true
    }
}

#[derive(Debug)]
struct OnRoot {
    source: Target,
    anchor: Target,
    all: bool,
    grants: Vec<Grant>,
}

pub(in crate::parts) fn on_root(n: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(OnRoot {
        source: target(n, "_source")?,
        anchor: target(n, "_target")?,
        all: n.bool("_applyToAllCharactersOnRootTile")?,
        grants: grants(n, site)?,
    }))
}

impl ActionNode for OnRoot {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    // 31C6B84, 31C7120: success depends on finding a character, not on AddBuff.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let source = b.action_target(s, self.source);
        let Some(at) = b
            .action_target(s, self.anchor)
            .and_then(|id| b.root_tile(id))
        else {
            return false;
        };
        let targets: Vec<_> = if self.all {
            b.occupants(at).collect()
        } else {
            b.bottom(at).into_iter().collect()
        };
        for &id in &targets {
            for grant in &self.grants {
                let copy = grant.data.join(b.board(board));
                let ability = s.buff.and_then(|parent| b.buff_ability(parent));
                grant.give(b, id, source, copy, ability.as_ref(), s.buff);
            }
        }
        !targets.is_empty()
    }
}

#[derive(Debug)]
struct Circle {
    source: Target,
    anchor: Target,
    giver: Option<Target>,
    area: Area,
    options: Arc<OptionsData>,
    exclude: bool,
    limit: Option<(usize, &'static Sort)>,
    grants: Vec<Grant>,
}

pub(in crate::parts) fn circle(n: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    if n.bool("_checkInArcCircle")? {
        return Err(n.reject(
            "_checkInArcCircle",
            Abilities("require a full circle without sectors"),
        ));
    }
    n.ignore(Unused::Native, &["_degreeRanges"]);
    let limit = if n.bool("_limitCount")? {
        let count = n.int("_count")?;
        if count <= 0 {
            return Err(n.reject("_count", Abilities("require a positive target limit")));
        }
        let sorts = &[
            ("HATRED_DES", 4),
            ("DIST_TO_SOURCE_ASC", 11),
            ("RANDOM", 14),
            ("HATRED_DES_SLEEPING_LAST_EXCLUDE_SLEEP_IMMUNE", 73),
        ];
        let sort = super::one_of(
            n,
            "_postFilter",
            sorts,
            Abilities("require HATRED_DES, DIST_TO_SOURCE_ASC, RANDOM or sleeping last"),
        )?;
        Some((
            count as usize,
            crate::parts::sorts(sort).expect("registered filter"),
        ))
    } else {
        n.ignore(Unused::Native, &["_count", "_postFilter"]);
        None
    };
    let giver = if n.bool("_useSpecifyBuffSource")? {
        Some(target(n, "_specifyBuffSource")?)
    } else {
        n.ignore(Unused::Native, &["_specifyBuffSource"]);
        None
    };
    Ok(Box::new(Circle {
        source: target(n, "_sourceType")?,
        anchor: target(n, "_targetType")?,
        giver,
        area: Area::Radius(n.float("_rangeRadius")?, false),
        options: options(n)?,
        exclude: n.bool("_excludeTarget")?,
        limit,
        grants: grants(n, site)?,
    }))
}

impl ActionNode for Circle {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    // 31C82E0 and 31C9074: limit the live, same-layer list before resolving the giver.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(anchor) = b.action_target(s, self.anchor) else {
            return false;
        };
        let source = b.action_target(s, self.source);
        let options = bind(b, &self.options, source);
        let mut found = self
            .area
            .find(b, board, anchor, &options)
            .unwrap_or_default();
        found.retain(|&id| {
            b.alive(id)
                && !(self.exclude && id == anchor)
                && source.is_none_or(|by| b.unit(by).map_layer == b.unit(id).map_layer)
        });
        if let Some((count, sort)) = self.limit {
            b.rank(&mut found, sort, &b.reference(anchor), count);
        }
        let Some(giver) = b.action_target(s, self.giver.unwrap_or(self.source)) else {
            return false;
        };
        for id in found {
            for grant in &self.grants {
                if !b.alive(id) {
                    break;
                }
                let copy = grant.data.join(b.board(board));
                let ability = s.buff.and_then(|parent| b.buff_ability(parent));
                grant.give(b, id, giver, copy, ability.as_ref(), s.buff);
            }
        }
        true
    }
}

fn bind(
    b: &BattleController,
    options: &Arc<OptionsData>,
    source: Option<InstanceId>,
) -> TargetOptions {
    match source {
        Some(by) => TargetOptions::bind(options.clone(), b, by),
        None => TargetOptions::bind_from(options.clone(), b, None, ObjectPtr::NULL),
    }
}

impl ActionNode for InRange {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(anchor) = b.action_target(s, self.anchor) else {
            return false;
        };
        let source = b.action_target(s, self.source);
        let options = bind(b, &self.options, source);
        let mut found = match &self.area {
            Search::Area(area) => {
                let Some(found) = area.find(b, board, anchor, &options) else {
                    return false;
                };
                found
            }
            Search::Display { target, mode, side } => 'display: {
                let Some(id) =
                    (if *target { Some(anchor) } else { source }).filter(|&id| b.is_character(id))
                else {
                    // 31B6784–31B67B0 keeps the empty list when the cast fails.
                    break 'display Vec::new();
                };
                let index = usize::try_from(*mode).unwrap_or(b.unit(id).mode);
                if !b.usable_mode(id, index) {
                    return false;
                }
                let u = b.unit(id);
                let main = u.combat.modes.get(index).and_then(|spec| {
                    spec.display.map(|k| &u.selectors[k.0]).or_else(|| {
                        b.trigger(u.modes.get(index)?.trigger.as_ref()?)
                            .selector
                            .as_ref()
                    })
                });
                // 31B6E68: extra selectors always belong to the current mode, even when the main one does not.
                let extras = u
                    .combat
                    .modes
                    .get(u.mode)
                    .into_iter()
                    .flat_map(|m| &m.extra_display)
                    .map(|k| &u.selectors[k.0]);
                let mut targets = Vec::new();
                for selector in main.into_iter().chain(extras) {
                    for &to in b.tables().of_side(*side) {
                        if b.selector_holds(selector, to)
                            && !targets.contains(&to)
                            && options.verify(b, to)
                        {
                            targets.push(to);
                        }
                    }
                }
                targets
            }
            // 31B7460–7818: a target must be a character, a source any unit; the box stays at the target.
            Search::Mode { target } => {
                let owner = if *target {
                    Some(anchor).filter(|&id| b.is_character(id))
                } else {
                    source
                };
                let Some(owner) = owner else {
                    return false;
                };
                let mode = b.unit(owner).mode_index();
                if !b.usable_mode(owner, mode) {
                    return false;
                }
                let id = b.mode_range_id(owner, mode).filter(|id| !id.is_empty());
                let Some(id) = id.cloned() else {
                    return false;
                };
                b.find_on_tiles(&id, b.grid(anchor), b.unit(anchor).direction, &options)
            }
            // 31B66E0-31B7520: a target must be a character here too.
            Search::Attack { target } => {
                let owner = if *target {
                    Some(anchor).filter(|&id| b.is_character(id))
                } else {
                    source
                };
                let Some(owner) = owner else {
                    return false;
                };
                // 31B7600–7818: only the range ID comes from the attack, not the origin or facing.
                let Some(attack) = b.channel(owner, Channel::Attack) else {
                    return false;
                };
                let Some(id) = b
                    .ability(&attack)
                    .range
                    .id
                    .as_deref()
                    .filter(|id| !id.is_empty())
                else {
                    return false;
                };
                b.find_on_tiles(id, b.grid(anchor), b.unit(anchor).direction, &options)
            }
        };
        // 31B9698, 31B9744: circle and box alone check the source layer during the search.
        if !matches!(
            self.area,
            Search::Area(Area::Global) | Search::Display { .. }
        ) {
            found
                .retain(|&id| source.is_none_or(|by| b.unit(id).map_layer == b.unit(by).map_layer));
        }
        // 31B8D08: whoever is excluded still counts, except the target that goes before (31B8588).
        if self.limited {
            found.retain(|&id| !(self.exclude && self.exclude_first && id == anchor));
            let most = b.board(board).int("max_target").unwrap_or(0);
            found.truncate(usize::try_from(most).unwrap_or(0));
        }
        // 31B8410–8454, 31B8D78: exclude the cast list after selection, before any grant can change it.
        if self.exclude_attack {
            if let Some(attack) = source.and_then(|id| super::damage::current_unit_attack(b, id)) {
                let targets = &b.ability(&attack).cast.targets;
                found.retain(|id| !targets.iter().any(|ptr| ptr.lock(b) == Some(*id)));
            }
        }
        for id in found {
            if self.exclude && id == anchor {
                continue;
            }
            for grant in &self.grants {
                let copy = grant.data.join(b.board(board));
                // 31B8E48: without a parent not even the ability that acts.
                let ability = s.buff.and_then(|parent| b.buff_ability(parent));
                grant.give(b, id, source, copy, ability.as_ref(), s.buff);
            }
        }
        true
    }
}
