//! Buff grants whose recipient list is fixed before the first nested OnBuffStart.
use super::buff::{derived, new_buff};
use super::flow::options;
use super::modifier::Area;
use super::{Site, optional_key, require, target, wants};
use crate::engine::ability::Channel;
use crate::engine::action::{ALL, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType as Target, Snapshot};
use crate::engine::{
    BattleController, Blackboard, BlackboardValue, BuffId, InstanceId, ObjectPtr, OptionsData,
    Sort, TargetOptions,
};
use crate::entity::{AbilityPtr, BuffData};
use crate::read::Rule::Abilities;
use crate::read::{Object, Result, Unused, every};
use std::sync::Arc;

type Node = Result<Box<dyn ActionNode>>;

#[derive(Debug)]
struct Grant {
    data: Arc<BuffData>,
    ends: Option<bool>,
}
impl Grant {
    fn read(n: &mut Object<'_>, site: &mut Site<'_, '_>) -> Result<Self> {
        let buff = n.get("_buff")?.object()?;
        Ok(Self {
            data: new_buff(n, buff, None, site)?,
            ends: derived(n)?,
        })
    }
    fn give(
        &self,
        b: &mut BattleController,
        to: InstanceId,
        source: InstanceId,
        board: Blackboard,
        ability: Option<&AbilityPtr>,
        parent: Option<BuffId>,
    ) {
        let child = b.create_buff((to, Some(source)), &self.data, board, ability, None);
        if let (Some(child), Some(parent), Some(ends)) = (child, parent, self.ends) {
            b.derive(child, parent, ends);
        }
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
    grants: Vec<Grant>,
}

#[derive(Debug)]
enum Search {
    Area(Area),
    Attack,
}

pub(in crate::parts) fn in_range(n: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    if site.names.is_empty() {
        return Err(n.reject("$type", Abilities("require a parent buff")));
    }
    let source = target(n, "_sourceType")?;
    require(
        n,
        Abilities,
        wants! {
            "_useHostAsSource": "false", "_useCentainSide": "false",
            "_randomTarget": "false", "_excludeCurAtkTarget": "false",
            "_alwaysIncudeCurAtkTarget": "false", "_alwaysIncludeSourceBlocker": "false",
            "_filterByBuildableType": "false", "_filterTargets": "false", "_limitMaxTarget": "false",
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
            "_removeExcludeTargetBeforeShrink",
            "_rangeModeIndex",
            "_rangeTargetSideType",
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
        require(n, Abilities, wants! { "_useRangeToShow": "false" });
        if n.bool("_useGlobalRange")? {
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
                // The target variant has a separate Character check (31B66F8).
                require(
                    n,
                    Abilities,
                    wants! { "_useTargetRangeInsteadOfSource": "false" },
                );
                Search::Attack
            } else {
                require(n, Abilities, wants! { "_useCurrentModeRange": "false" });
                Search::Area(Area::Range(optional_key(n, "_rangeId")?))
            }
        }
    };
    if matches!(area, Search::Area(_)) {
        n.ignore(Unused::Native, &["_useTargetRangeInsteadOfSource"]);
    }
    // Only a source-owned attack range fails before searching if the giver has expired (31B7700).
    if !matches!(
        (source, &area),
        (Target::BuffOwner, _) | (Target::BuffSource, Search::Attack)
    ) {
        return Err(n.reject(
            "_sourceType",
            Abilities("require BUFF_OWNER or BUFF_SOURCE with its own attack range; cannot bind a missing source side"),
        ));
    }
    let grants = grants(n, site)?;
    Ok(Box::new(InRange {
        source,
        anchor: target(n, "_targetType")?,
        options: options(n)?,
        exclude: n.bool("_excludeTarget")?,
        area,
        grants,
    }))
}

fn grants(n: &mut Object<'_>, site: &mut Site<'_, '_>) -> Result<Vec<Grant>> {
    let ends = derived(n)?;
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
        ];
        let sort = super::one_of(
            n,
            "_postFilter",
            sorts,
            Abilities("require HATRED_DES, DIST_TO_SOURCE_ASC or RANDOM"),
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
        let options = match source {
            Some(by) => TargetOptions::bind(self.options.clone(), b, by),
            None => TargetOptions::bind_from(self.options.clone(), b, None, ObjectPtr::NULL),
        };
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
        let (Some(parent), Some(anchor)) = (s.buff, b.action_target(s, self.anchor)) else {
            return false;
        };
        let Some(source) = b.action_target(s, self.source) else {
            return false;
        };
        let options = TargetOptions::bind(self.options.clone(), b, source);
        let mut found = match &self.area {
            Search::Area(area) => {
                let Some(found) = area.find(b, board, anchor, &options) else {
                    return false;
                };
                found
            }
            Search::Attack => {
                // 31B7600–7818: only the range ID comes from the attack, not the origin or facing.
                let Some(attack) = b.channel(source, Channel::Attack) else {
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
        if !matches!(self.area, Search::Area(Area::Global)) {
            found.retain(|&id| b.unit(id).map_layer == b.unit(source).map_layer);
        }
        for id in found {
            if self.exclude && id == anchor {
                continue;
            }
            for grant in &self.grants {
                let copy = grant.data.join(b.board(board));
                let ability = b.buff_ability(parent);
                grant.give(b, id, source, copy, ability.as_ref(), s.buff);
            }
        }
        true
    }
}
