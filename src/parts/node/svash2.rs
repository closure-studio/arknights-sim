//! The nodes of char_1045_svash2 and her eagles, which find each other by the uid of their card.
use super::{
    Site, buff::new_buff, damage::effect_index, flow::options, grants::Grant, list, one_of, target,
};
use crate::engine::{
    BattleController as Battle, BlackboardValue as Value, InstanceId as Id, ObjectPtr, OptionsData,
    Sort, TargetOptions,
    action::{ALL, ActionList, ActionNode, BUFF, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
    projectile::{Launch, Origin},
};
use crate::entity::{Aim, BuffData, MountKind, ProjectileEvent};
use crate::parts::effect::Index;
use crate::read::{Field, Object, Result, Rule::Data, Unused, every};
use std::sync::Arc;

type Node = Result<Box<dyn ActionNode>>;

/// UnitManager.GetCharactersByCardUid_DISPOSE 2BD51E0.
fn characters(b: &Battle, uid: u32) -> Vec<Id> {
    let all = b.tables().of_type(false).iter().copied();
    all.filter(|&id| b.character(id).card_uid == uid).collect()
}

/// FilterByCardUidInBlackboard (Execute 32D4D04).
#[derive(Debug)]
struct Present(String);
pub(in crate::parts) fn present(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Present(o.string("_blackboardKey")?.into())))
}
impl ActionNode for Present {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut Battle,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        _: &mut Snapshot,
    ) -> bool {
        // 32D4DC8: the last argument only asks for a warning, so a uid kept as text reads as 0.
        let uid = b.board(board).int(&self.0).unwrap_or(0);
        !characters(b, uid as u32).is_empty()
    }
}

/// CreateBuffUseCardUidAsSource (Execute 31BEDEC, allowedSource 31BED84).
#[derive(Debug)]
struct FromCard {
    owner: Target,
    text: bool,
    grant: Grant,
}
pub(in crate::parts) fn from_card(o: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    let owner = target(o, "_buffOwner")?;
    let buff = o.get("_buff")?.object()?;
    Ok(Box::new(FromCard {
        owner,
        text: o.bool("_useStringUid")?,
        grant: Grant {
            data: new_buff(o, buff, owner, site)?,
            // 31BEFD4 always ends the child with its parent.
            ends: o.bool("_isDerivedBuff")?.then_some(true),
        },
    }))
}
impl ActionNode for FromCard {
    fn allowed_source(&self) -> SourceType {
        BUFF
    }
    fn execute(
        &self,
        b: &mut Battle,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(owner) = b.action_target(s, self.owner) else {
            return false;
        };
        // _GetSourceByCardUidInBlackboard 31BEFE8.
        let board = b.board(board);
        let number = board.int("card_uid").unwrap_or(0) as u32;
        let text = board.text("card_uid").filter(|_| self.text);
        let uid = text.and_then(|text| text.trim().parse().ok());
        let uid = uid.unwrap_or(number);
        // 31BF174: more than one character of the card is no source either.
        let &[source] = characters(b, uid).as_slice() else {
            return false;
        };
        // 31BF120.
        if uid == 0 {
            return false;
        }
        let ability = s.buff.and_then(|id| b.buff_ability(id));
        let copy = self.grant.data.join(board);
        self.grant
            .give(b, owner, source, copy, ability.as_ref(), s.buff);
        true
    }
}

/// CreateBuffToCardUidCharacter (Execute 31B365C, allowedSource 31B35F4).
#[derive(Debug)]
struct ToCard {
    source: Target,
    key: String,
    grant: Grant,
}
pub(in crate::parts) fn to_card(o: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    let buff = o.get("_buff")?.object()?;
    Ok(Box::new(ToCard {
        source: target(o, "_buffSource")?,
        key: o.string("_cardUidKey")?.into(),
        grant: Grant {
            // The buff goes to units that the snapshot does not name.
            data: new_buff(o, buff, Target::Target, site)?,
            ends: None,
        },
    }))
}
impl ActionNode for ToCard {
    fn allowed_source(&self) -> SourceType {
        BUFF
    }
    fn execute(
        &self,
        b: &mut Battle,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(source) = b.action_target(s, self.source) else {
            return false;
        };
        let board = b.board(board);
        let uid = board.text(&self.key).unwrap_or("0").trim().parse();
        let Ok(uid) = uid else {
            return false;
        };
        let copy = self.grant.data.join(board);
        let ability = s.buff.and_then(|id| b.buff_ability(id));
        for id in characters(b, uid) {
            // 31B3870 leaves out tokens.
            if !b.character_data(id).is_token() {
                self.grant
                    .give(b, id, source, copy.clone(), ability.as_ref(), s.buff);
            }
        }
        true
    }
}

/// AssignEffectKeyBySkinId (Execute 32191B0, allowedSource 3219148).
#[derive(Debug)]
struct EffectKey {
    skin: String,
    /// Both the entry read and the one written.
    effect: String,
    index: Arc<Index>,
}
pub(in crate::parts) fn effect_key(o: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    let effect = o.string("_toWriteKey")?.to_owned();
    if o.string("_originEffect")? != effect {
        return Err(o.reject("_originEffect", Data("require the entry of _toWriteKey")));
    }
    let request = site.board.text(&effect).unwrap_or_default().to_owned();
    Ok(Box::new(EffectKey {
        skin: o.string("_skinIdKey")?.into(),
        index: effect_index(o, site, &request, "_originEffect")?,
        effect,
    }))
}
impl ActionNode for EffectKey {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut Battle,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        _: &mut Snapshot,
    ) -> bool {
        let bb = b.board(board);
        // 321923C, 3219264: a missing entry leaves its own name.
        let skin = bb.text(&self.skin).unwrap_or(&self.skin);
        let origin = bb.text(&self.effect).unwrap_or(&self.effect);
        if skin.is_empty() || self.effect.is_empty() {
            return true;
        }
        match self.index.hooked(skin, origin) {
            // 279F5DC: without a pair nothing is written.
            Some(key) if key == origin => {}
            Some(key) => {
                let key = key.to_owned();
                b.write(board, &self.effect, Value::String(key));
            }
            None => {
                let key = origin.to_owned();
                b.refuse_effect(key);
            }
        }
        true
    }
}

/// CheckCanTriggerLikeAttack (Execute 332C5E4, allowedSource 332C57C).
#[derive(Debug)]
struct LikeAttack {
    target: Target,
    cache: String,
    time: String,
    nodes: ActionList,
}
pub(in crate::parts) fn like_attack(o: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(LikeAttack {
        target: target(o, "_targetType")?,
        cache: o.string("_intervalCacheKey")?.into(),
        time: o.string("_attackTimeBlackboardKey")?.into(),
        nodes: list(o.get("_attackTriggerNodes")?, &mut site.nested(false))?,
    }))
}
impl ActionNode for LikeAttack {
    fn bind_hit(
        &self,
        b: &mut Battle,
        _: &mut Option<crate::entity::HitRef>,
    ) -> Option<Arc<dyn ActionNode>> {
        Some(Arc::new(Self {
            target: self.target,
            cache: self.cache.clone(),
            time: self.time.clone(),
            nodes: self.nodes.bind_hits(b),
        }))
    }
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut Battle,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        by: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b.action_target(s, self.target).filter(|&id| b.alive(id)) else {
            return false;
        };
        let attack_time = |b: &Battle| Value::Number(b.unit(id).attack_time().as_float());
        // 332C754: this run still compares with the 0 that it read before the entry was made.
        let attack = b.fp(board, &self.time, 0.);
        if !b.board(board).has(&self.time) {
            let time = attack_time(b);
            b.write(board, &self.time, time);
        }
        let Some(own) = s.buff else { return false };
        let Some(buff) = b.unit(own.target).buffs.state(own.uid) else {
            return false;
        };
        let past = b.fp(board, &self.cache, 0.) + buff.trigger_interval();
        // 332C81C MathUtil.GE.
        if past.below(attack) {
            b.write(board, &self.cache, Value::Number(past.as_float()));
            return false;
        }
        if !self.nodes.is_empty() && !b.run_actions(&self.nodes, board, by, s) {
            return false;
        }
        b.write(board, &self.cache, Value::Number(0.));
        let time = attack_time(b);
        b.write(board, &self.time, time);
        true
    }
}

/// TargetSelector.ValidateTarget 2B2608C for `by`, then BlockedBaseSelector.ValidateTargetFree 2ABDE5C.
fn selectable(b: &Battle, id: Id, by: Id, options: &TargetOptions, camouflaged: bool) -> bool {
    b.unit(id).map_layer == b.unit(by).map_layer
        && b.in_hit_range(id, Some(by), b.grid(by))
        && (camouflaged || !b.is_camouflaged_to(b.unit(by).side, id))
        && (!options.data.advanced || options.still_free(b, id))
}

/// CheckContainsTargetsInRangeId (Execute 32E6104, allowedSource 32E609C).
#[derive(Debug)]
struct InRange {
    source: Target,
    range: String,
    options: Arc<OptionsData>,
    /// `_selectSource` with `_useSelectorValidation`.
    by: Option<Target>,
    blocked: bool,
}
pub(in crate::parts) fn in_range(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let by = if o.bool("_useSelectorValidation")? {
        Some(target(o, "_selectSource")?)
    } else {
        o.ignore(Unused::Native, &["_selectSource"]);
        None
    };
    Ok(Box::new(InRange {
        source: target(o, "_sourceType")?,
        range: o.string("_rangeIdKey")?.into(),
        options: options(o)?,
        by,
        blocked: o.bool("_includeBlocked")?,
    }))
}
impl ActionNode for InRange {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut Battle,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let source = b.action_target(s, self.source);
        let Some(source) = source.filter(|&id| b.any_unit(id).is_some()) else {
            return false;
        };
        let Some(by) = self.by.map_or(Some(source), |who| b.action_target(s, who)) else {
            return false;
        };
        let range = b.board(board).text(&self.range).unwrap_or("0-1");
        if range.is_empty() {
            return false;
        }
        let options = TargetOptions::bind(self.options.clone(), b, source);
        // _ValidateTarget 32E6864.
        let valid = |id: Id| match self.by {
            Some(_) => selectable(b, id, by, &options, false),
            None => b.unit(id).map_layer == b.unit(by).map_layer,
        };
        // 32E6448: those that it blocks may stand outside the range.
        if self.blocked && b.alive(source) {
            let mut blocked = b.blocked_by(source).into_iter();
            if blocked.any(|id| options.verify(b, id) && valid(id)) {
                return true;
            }
        }
        let found = b.find_on_tiles(range, b.grid(source), b.unit(source).direction, &options);
        found.into_iter().any(valid)
    }
}

/// Svash2EmitProjectileFixedDirection (Execute 334A0C8, allowedSource 334A060): it flies `size` tiles towards
/// a target of the eagle, or ahead.
#[derive(Debug)]
struct Bird {
    source: Target,
    start: Target,
    by: Target,
    size: String,
    options: Arc<OptionsData>,
    camouflaged: bool,
    sort: &'static Sort,
    event: ProjectileEvent,
    actions: ActionList,
    more_actions: bool,
    buffs: Option<Vec<Arc<BuffData>>>,
}
pub(in crate::parts) fn bird(o: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    super::projectile::on_board(o, site)?;
    let events = ProjectileEvent::ALL.map(|event| (event.name(), event));
    let rule = Data("require an event of a projectile");
    let event = one_of(o, "_ev", &events, rule)?;
    let given = o.get("_buffData")?;
    let buffs = if given.value.is_null() {
        None
    } else {
        // On whomever it hits.
        let buff =
            |field: Field<'_>| new_buff(o, field.object()?, Target::ProjectileTraceTarget, site);
        Some(every(given.indexed()?.map(buff))?)
    };
    let rule = Data("require HATRED_DES");
    let sort = one_of(o, "_filterType", &[("HATRED_DES", 4)], rule)?;
    Ok(Box::new(Bird {
        source: target(o, "_sourceType")?,
        start: target(o, "_startPositionType")?,
        by: target(o, "_selectSource")?,
        size: o.string("_rangeIdProjectileSize")?.into(),
        options: options(o)?,
        camouflaged: o.bool("_canSelectCamouflageTarget")?,
        sort: crate::parts::sorts(sort).expect("it is in the table"),
        event,
        actions: list(o.get("_actions")?, &mut site.nested(false))?,
        more_actions: !o.bool("_overwriteActions")?,
        buffs,
    }))
}
impl Bird {
    /// _GetTargetMountPoint 334A5D0.
    fn target(
        &self,
        b: &mut Battle,
        board: Option<&BoardRef>,
        (source, start, by): (Id, Id, Id),
    ) -> Option<Id> {
        let options = TargetOptions::bind(self.options.clone(), b, source);
        // _ValidateProjectileTarget 334AD68.
        let valid = |b: &Battle, id| selectable(b, id, by, &options, self.camouflaged);
        if b.alive(start) {
            // 334A994: unlike those in the range they are not asked for the options.
            let blocked = b.blocked_by(start).into_iter().find(|&id| valid(b, id));
            if blocked.is_some() {
                return blocked;
            }
        }
        let range = b.board(board).text("range_id").unwrap_or_default();
        let mut found = b.find_on_tiles(range, b.grid(start), b.unit(start).direction, &options);
        found.retain(|&id| valid(b, id));
        let reference = b.reference(source);
        b.rank(&mut found, self.sort, &reference, 1);
        found.first().copied()
    }
}
impl ActionNode for Bird {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut Battle,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        by: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(source) = b.action_target(s, self.source) else {
            return false;
        };
        let Some(data) = super::projectile::data(b, board, None) else {
            return false;
        };
        let Some(ability) = super::projectile::ability(b, by, s, false) else {
            return false;
        };
        let ends = b.action_target(s, self.start);
        let Some((start, select)) = ends.zip(b.action_target(s, self.by)) else {
            return false;
        };
        let [x, y, _] = b.root_position(start);
        let mut ahead = b.unit(start).face_to;
        if let Some(id) = self.target(b, board, (source, start, select)) {
            let foot = b.aim_point(&b.aim_at(id, MountKind(0)));
            let [to_x, to_y, _] = foot.ok().flatten().unwrap_or_else(|| b.root_position(id));
            let (dx, dy) = (to_x - x, to_y - y);
            let far = (dx * dx + dy * dy).sqrt();
            // 334A45C: Vector2.Normalize.
            ahead = if far > 1e-5 {
                (dx / far, dy / far)
            } else {
                (0., 0.)
            };
        }
        let size = b.fp(board, &self.size, 3.).as_float();
        // FixedPosition 27CC1A4.
        let to = [ahead.0 * size + x, ahead.1 * size + y, -0.];
        let Some(id) = b.launch(Launch {
            data: &data,
            from: Origin::Unit(source, ability),
            start: Aim::Unit(ObjectPtr::new(b, start)),
            target: Aim::Directed(to, ahead),
        }) else {
            return false;
        };
        b.register_actions(id, self.event, &self.actions, self.more_actions, false);
        if let Some(buffs) = &self.buffs {
            b.register_buffs(id, buffs, false);
        }
        true
    }
}
