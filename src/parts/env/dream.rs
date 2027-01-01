#![allow(dead_code)]
//! Act56SideBattleManagerIter2. All links and proxies belong to the environment.
use super::*;
use crate::engine::{
    Attribute, AttributeModifier, Buff, By, CancelReason, Flag, HitRangeProvider, Modifier,
    Operation, Reason,
    projectile::{Launch, Origin},
    scheduler::summon::{RouteSpawn, RuntimeSpawn},
};
use crate::entity::{AbilitySpec, Aim, ProjectileEvent};
use crate::stage::{
    SkillType,
    effects::{Global, Input},
    map::MotionMode,
};

// 318004C, 28DD920, 28DF8C8.
const KEY: &str = "env_056_act56side_dreamkeeper_manager_iter2";
const PROXY: &str = "enemy_10252_dctmcn";
const LIMIT: &str = "ACT56_DCTMCN_PROXY_HIT_RANGE_PROVIDER_ITER2";
const MEMBER: &str = "act56side_dctmcn_member_state_iter2";
struct Rule {
    globals: Vec<Arc<Global>>,
    transfer: Arc<BuffData>,
    ability: AbilitySpec,
    projectile: String,
    offset: f32,
    taunt: Fp,
    compensation: Fp,
    resistance: Fp,
    single: bool,
    reject_stopped: bool,
    gain: Fp,
    bonus: Fp,
    buffered: bool,
    on_creation: bool,
    zero_create: bool,
    zero_transfer: bool,
    divisor: Fp,
    addend: Fp,
    burst: bool,
}
struct Keeper(Arc<Rule>);
impl Manager for Keeper {
    fn fixed_enemy(&self) -> Option<&str> {
        Some(PROXY)
    }
}

pub(in crate::parts) fn read(o: &mut Object<'_>, l: &mut Load<'_>) -> Result<Arc<dyn Manager>> {
    let user = User {
        log: o.field.log,
        file: o.field.file,
        path: l.key,
    };
    let (index, ability) =
        l.p.environment_ability(l.key, user, l.bb, o, "_chainLinkProjectileAbility")?;
    l.ability = Some(index);
    let projectile = o.string("_chainLinkProjectileKey")?.to_owned();
    l.effects
        .projectiles(l.data, l.p, user, l.bb, &[&projectile])?;
    o.ignore(
        Unused::Battle,
        &["_chainLinkEndEffectKey", "_chainLinkEndAnimatorState"],
    );
    // 28DE958 constructs an infinite runtime buff with a different template key.
    let mut transfer = BuffData::from(Buff {
        key: "dctmcn_transfer_sp_iter2_runtime".into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![],
    });
    transfer.template = Some("dctmcn_transfer_sp_iter2".into());
    let transfer = l
        .compile(o, &[buff::Request::Own(Arc::new(transfer))])?
        .remove(0);
    // 28DCDA8, 28DD0D4: defaults are applied only for missing env entries.
    let bb = l.bb;
    let value = |key, default| bb.number(key).unwrap_or(default);
    let fp = |key, default| Fp::from_float(value(key, default));
    let depletion = value("disable_sp_depletion", 0.) <= 0.;
    let burst = value("disable_sp_burst", 0.) <= 0.;
    let rate = value("sp_depletion_per_sec", -0.75);
    let divisor = value("sp_skill_burst_divisor", 5.);
    let addend = value("sp_skill_burst_addend", 1.);
    let mut globals = vec![];
    for field in o.get("_globalBuffs")?.indexed()? {
        let mut row = field.object()?;
        row.serialized();
        let key = row.string("prefabKey")?.to_owned();
        let board_field = row.optional("blackboard");
        let mut board = board_field.map_or_else(
            || Ok(Blackboard::default()),
            |field| {
                if field
                    .value
                    .as_object()
                    .is_some_and(|object| object.is_empty())
                {
                    Ok(Blackboard::default())
                } else {
                    board(field)
                }
            },
        )?;
        row.optional("overrideCameraEffect");
        let pass = row.truth("passProfessionMaskFlag")?;
        let mask = row.int("professionMask")?;
        let players = row.int("playerSideMask")?;
        row.close();
        let mut input = Input {
            key: key.clone(),
            board: Some(Blackboard::default()),
            profession: pass.then_some(mask),
            players,
            selector: None,
        };
        match key.as_str() {
            "" => continue,
            "act56side_sp_depletion_global" => {
                if !depletion {
                    continue;
                }
                board.put("sp_recovery_per_sec", BlackboardValue::Number(rate));
            }
            "act56side_dctmcn_skill_listener_global_iter2" => {
                if !burst {
                    continue;
                }
                board.put("sp_skill_burst_divisor", BlackboardValue::Number(divisor));
                board.put("sp_skill_burst_addend", BlackboardValue::Number(addend));
            }
            _ => {}
        }
        input.board = Some(board);
        l.effects.load(o.field.log, l.data, l.p, input)?;
        globals.push(l.effects.globals.pop().expect("one loaded global"));
    }
    let compensation = if depletion {
        (fp("dreamer_sp_target", 1.) - (fp("base_sp_recovery_per_sec", 1.) + Fp::from_float(rate)))
            .max(Fp::default())
    } else {
        Fp::default()
    };
    Ok(Arc::new(Keeper(Arc::new(Rule {
        globals,
        transfer,
        projectile,
        ability,
        offset: o.real("_proxySpawnOffset")?,
        taunt: fp("dctmcn_taunt_level", -1.),
        compensation,
        resistance: Fp::from(1)
            - fp("doze_duration_scale", 0.5).clamp(Fp::from_float(0.001), Fp::from(1)),
        single: value("enable_single_dream_keeper_sp_rec_speed", 1.) > 0.,
        reject_stopped: value("allow_attack_sp_rec_stopped", 0.) <= 0.,
        gain: fp("transfer_sp_gain", 1.).max(Fp::default()),
        bonus: fp("transfer_sp_hitrecover_bonus", 1.),
        buffered: value("enable_buffered_sp_chain", 1.) > 0.,
        on_creation: value("enable_sp_transfer_on_chain_create", 1.) > 0.,
        zero_create: value("allow_zero_heal_chain_creation", 1.) > 0.,
        zero_transfer: value("allow_zero_heal_sp_transfer", 1.) > 0.,
        divisor: Fp::from_float(divisor).max(Fp::from(1)),
        addend: Fp::from_float(addend),
        burst,
    }))))
}

#[derive(Clone, Copy)]
struct Member {
    owner: Id,
    proxy: Option<Id>,
    keeper: bool,
}
#[derive(Clone, Copy)]
struct Pair {
    from: Id,
    to: Id,
    damage: bool,
}
#[derive(Clone)]
struct State {
    rule: Arc<Rule>,
    globals: Vec<u32>,
    members: Vec<Member>,
    edges: Vec<(Pair, ObjectPtr)>,
    pending: Vec<Pair>,
    ability: Option<AbilityRef>,
}
fn state(b: &B) -> Option<&State> {
    b.env(KEY)?.find()
}
fn edit(b: &mut B) -> &mut State {
    b.manager_state(KEY).expect("active dream environment")
}

pub(in crate::parts) fn create_proxy_for_character(b: &mut B, id: Id) -> bool {
    state(b).is_some_and(|st| valid(b, id) && st.member(id).is_some()) && create(b, id)
}
pub(in crate::parts) fn finish_proxy_for_character(b: &mut B, id: Id) -> bool {
    remove(b, id)
}
pub(in crate::parts) fn refresh_character_state(b: &mut B, id: Id) -> bool {
    if !valid(b, id) {
        return false;
    }
    register(b, id, None);
    refresh(b, id);
    true
}
pub(in crate::parts) fn set_dreamkeeper_state(b: &mut B, id: Id, keeper: bool) -> bool {
    if !valid(b, id) {
        return false;
    }
    register(b, id, Some(keeper));
    refresh(b, id);
    true
}
pub(in crate::parts) fn handle_proxy_damage(b: &mut B, proxy: Id, modifier: &mut Modifier) -> bool {
    if modifier.is_cancelled() || (!modifier.is_damage() && !modifier.is_element_damage()) {
        return false;
    }
    modifier.cancel(CancelReason::None);
    let Some(to) = state(b).and_then(|st| st.owner(proxy)) else {
        return true;
    };
    let Some(from) = modifier.source(b).and_then(|id| source(b, id)) else {
        return true;
    };
    if !valid(b, to) {
        return true;
    }
    register(b, from, None);
    register(b, to, None);
    let successor = state(b).is_some_and(|st| {
        st.edges.iter().any(|(p, _)| p.from == from && p.to == to) && st.accepts(b, to)
    });
    if successor {
        transfer(b, from, to, true);
        return true;
    }
    if state(b).is_some_and(|st| {
        st.selectable(
            b,
            Pair {
                from,
                to,
                damage: true,
            },
        )
    }) {
        record(
            b,
            Pair {
                from,
                to,
                damage: true,
            },
        );
    }
    true
}
pub(in crate::parts) fn handle_healing(b: &mut B, target: Id, modifier: &Modifier) -> bool {
    if modifier.is_cancelled() || !modifier.is_heal() || modifier.real_delta < Fp::default() {
        return false;
    }
    let Some(source_id) = modifier.source(b) else {
        return false;
    };
    if b.is_character(source_id) && b.character_data(source_id).is_token() {
        return false;
    }
    let Some(from) = source(b, source_id) else {
        return false;
    };
    if !valid(b, target) || from == target {
        return false;
    }
    register(b, from, None);
    register(b, target, None);
    let successor = state(b).is_some_and(|st| {
        st.edges
            .iter()
            .any(|(p, _)| p.from == from && p.to == target)
    });
    if successor {
        if modifier.real_delta > Fp::default() || state(b).is_some_and(|st| st.rule.zero_transfer) {
            transfer(b, from, target, false);
        }
    } else if (modifier.real_delta > Fp::default()
        || state(b).is_some_and(|st| st.rule.zero_create))
        && state(b).is_some_and(|st| {
            st.selectable(
                b,
                Pair {
                    from,
                    to: target,
                    damage: false,
                },
            )
        })
    {
        record(
            b,
            Pair {
                from,
                to: target,
                damage: false,
            },
        );
    }
    true
}
pub(in crate::parts) fn apply_skill_start_burst(b: &mut B, source: Id) -> bool {
    let Some(st) = state(b) else { return false };
    if !st.rule.burst || !valid(b, source) {
        return false;
    }
    let burst = Fp::from(b.skill(source).config.cost) / st.rule.divisor + st.rule.addend;
    if burst <= Fp::default() {
        return true;
    }
    let recipients: Vec<_> = b
        .units()
        .map(|(id, _)| id)
        .filter(|&id| {
            id != source
                && valid(b, id)
                && state(b).is_some_and(|st| st.accepts(b, id))
                && in_range(
                    b,
                    Pair {
                        from: source,
                        to: id,
                        damage: false,
                    },
                    true,
                )
        })
        .collect();
    for id in recipients {
        let mut modifier = Modifier::sp(
            burst,
            Some(ObjectPtr::new(b, source)),
            ObjectPtr::new(b, id),
        );
        b.apply_modifier(id, &mut modifier, false);
    }
    true
}
impl Component for Keeper {
    fn init(&self, b: &mut B, me: Part) {
        b.env_state(me).add(State {
            rule: self.0.clone(),
            globals: vec![],
            members: vec![],
            edges: vec![],
            pending: vec![],
            ability: None,
        });
        for g in &self.0.globals {
            let uid = b.add_global(g.clone(), false);
            edit(b).globals.push(uid);
        }
    }
    fn tick(&self, b: &mut B, _: Part, _: Fp) {
        let mut candidates = std::mem::take(&mut edit(b).pending);
        // 28E3A94: select newest target per source, arbitrate conflicts by arrival.
        for _ in 0..candidates.len() {
            let Some(i) = candidates.iter().position(|p| {
                let st = state(b).unwrap();
                st.can_link(b, *p)
                    && !candidates.iter().any(|q| {
                        q.from == p.from && st.can_link(b, *q) && order(b, q.to) > order(b, p.to)
                    })
            }) else {
                break;
            };
            let p = candidates.remove(i);
            if commit(b, p) {
                candidates.retain(|q| q.from != p.from && q.to != p.to);
            }
        }
    }
    fn destroy(&self, b: &mut B, _: Part) {
        for uid in std::mem::take(&mut edit(b).globals) {
            b.remove_global(uid);
        }
        for m in edit(b).members.clone() {
            remove(b, m.owner);
        }
    }
}
fn order(b: &B, id: Id) -> (Fp, u32) {
    (b.character(id).built_at, b.instance_uid(id))
}
fn valid(b: &B, id: Id) -> bool {
    if !b.is_character(id) || !b.alive(id) || b.character_data(id).is_token() {
        return false;
    }
    let c = b.character(id);
    c.manual
        || c.predefined
        || (c.free
            && c.card_uid != 0
            && matches!(
                b.shared(id).last_reason,
                Some(Reason::MoveLikeRespawnSelf | Reason::MoveLikeRespawnExternal)
            ))
}
fn source(b: &B, id: Id) -> Option<Id> {
    if valid(b, id) {
        return Some(id);
    }
    if !b.is_character(id) || !b.character_data(id).is_token() {
        return None;
    }
    b.fetch_host(id).filter(|&host| valid(b, host))
}
impl State {
    fn member(&self, id: Id) -> Option<&Member> {
        self.members.iter().find(|m| m.owner == id)
    }
    fn owner(&self, proxy: Id) -> Option<Id> {
        self.members
            .iter()
            .find(|m| m.proxy == Some(proxy))
            .map(|m| m.owner)
    }
    fn linked(&self, id: Id) -> bool {
        self.edges.iter().any(|(p, _)| p.from == id || p.to == id)
    }
    fn can_link(&self, b: &B, p: Pair) -> bool {
        p.from != p.to
            && valid(b, p.from)
            && valid(b, p.to)
            && self
                .member(p.from)
                .is_some_and(|m| m.keeper || self.linked(p.from))
            && !self.edges.iter().any(|(e, _)| e.from == p.from)
            && self.member(p.to).is_some()
            && !self.linked(p.to)
    }
    fn accepts(&self, b: &B, id: Id) -> bool {
        let u = b.unit(id);
        b.alive(id)
            && !(self.rule.reject_stopped && u.has(Flag::SpRecoverStopped))
            && (!b.has_skill(id)
                || (b.skill(id).kind != SkillType::Passive && !b.skill_affecting(id)))
            && (u.sp.max < 1 || u.sp.value().below(Fp::from(u.sp.max)))
    }
    fn selectable(&self, b: &B, p: Pair) -> bool {
        if let Some((e, _)) = self.edges.iter().find(|(e, _)| e.to == p.to) {
            return e.from == p.from && valid(b, p.to) && self.accepts(b, p.to);
        }
        self.can_link(b, p) && in_range(b, p, false)
    }
}
#[derive(Debug)]
struct Proxy;
impl HitRangeProvider for Proxy {
    fn reaches(&self, b: &B, id: Id, attacker: Option<Id>, _: Grid) -> bool {
        let Some(attacker) = attacker else {
            return true;
        };
        let Some(st) = state(b) else { return false };
        let (Some(from), Some(to)) = (source(b, attacker), st.owner(id)) else {
            return false;
        };
        st.selectable(
            b,
            Pair {
                from,
                to,
                damage: true,
            },
        )
    }
}
fn transfer(b: &mut B, from: Id, to: Id, damage: bool) {
    let rule = state(b).expect("active dream environment").rule.clone();
    let bonus = damage && b.unit(to).sp.kinds & 4 != 0;
    let gain = rule.gain + bonus.then_some(rule.bonus).unwrap_or_default();
    if gain > Fp::default() {
        let mut modifier = Modifier::sp(gain, Some(ObjectPtr::new(b, from)), ObjectPtr::new(b, to));
        b.apply_modifier(to, &mut modifier, false);
    }
}

fn record(b: &mut B, pair: Pair) {
    if state(b).is_some_and(|st| st.rule.buffered) {
        edit(b).pending.push(pair);
    } else {
        commit(b, pair);
    }
}

fn finish_edge(b: &mut B, shot: ObjectPtr) {
    let Some(i) = state(b).and_then(|st| st.edges.iter().position(|(_, own)| *own == shot)) else {
        return;
    };
    let (pair, _) = edit(b).edges.remove(i);
    refresh(b, pair.from);
    refresh(b, pair.to);
}

fn commit(b: &mut B, p: Pair) -> bool {
    let rule = state(b).expect("active dream environment").rule.clone();
    if !state(b).is_some_and(|st| st.can_link(b, p)) {
        return false;
    }
    let ability = state(b)
        .and_then(|st| st.ability.clone())
        .unwrap_or_else(|| {
            let ability = b
                .make_abilities(p.from, std::slice::from_ref(&rule.ability))
                .into_iter()
                .next()
                .expect("chain projectile ability");
            edit(b).ability = Some(ability.clone());
            ability
        });
    let Some(data) = b.projectile_data(&rule.projectile) else {
        return false;
    };
    let Some(shot) = b.launch(Launch {
        data: &data,
        from: Origin::Unit(p.from, ability),
        start: Aim::Unit(ObjectPtr::new(b, p.from)),
        target: Aim::Unit(ObjectPtr::new(b, p.to)),
    }) else {
        return false;
    };
    let shot_ptr = ObjectPtr::new(b, shot);
    edit(b).edges.push((p, shot_ptr));
    for event in [ProjectileEvent::Stop, ProjectileEvent::Eliminate] {
        b.register_shot_callback(shot, event, Arc::new(move |b, _| finish_edge(b, shot_ptr)));
    }
    refresh(b, p.from);
    refresh(b, p.to);
    transfer(b, p.from, p.to, p.damage);
    true
}
fn in_range(b: &B, p: Pair, burst: bool) -> bool {
    let u = b.unit(p.from);
    let skill = if b.has_skill(p.from) && (burst || b.skill_affecting(p.from)) {
        b.ability_selector(&b.main_skill(p.from))
    } else {
        None
    };
    let range = skill
        .or_else(|| {
            u.combat
                .modes
                .get(u.mode)?
                .display
                .map(|key| u.selectors[key.0].clone())
        })
        .or_else(|| b.mode_selector(p.from));
    range.is_some_and(|r| b.selector_holds(&r, p.to))
}
fn refresh(b: &mut B, id: Id) {
    let Some(st) = state(b) else { return };
    let linked = st.linked(id);
    let bonus = linked || st.rule.single && st.member(id).is_some_and(|m| m.keeper);
    let value = if bonus {
        st.rule.compensation
    } else {
        Fp::default()
    };
    let resist = if linked {
        st.rule.resistance
    } else {
        Fp::default()
    };
    let buff = b.unfinished_buffs(id, MEMBER, By::Anyone).next();
    if let Some(own) = buff {
        b.set_modifier(
            own,
            AttributeModifier {
                attribute: Attribute::SpRecovery,
                operation: Operation::Addition,
                value,
            },
        );
        b.set_resistance(own, Flag::Doze, resist);
    }
}
fn register(b: &mut B, id: Id, keeper: Option<bool>) {
    let on = keeper.unwrap_or_else(|| {
        b.enabled_buffs(id, "dreamkeeper_mark", By::Anyone)
            .next()
            .is_some()
    });
    if let Some(m) = edit(b).members.iter_mut().find(|m| m.owner == id) {
        m.keeper = on;
    } else {
        edit(b).members.push(Member {
            owner: id,
            proxy: None,
            keeper: on,
        });
    }
    if !on {
        prune(b, id);
    }
}
fn prune(b: &mut B, mut id: Id) {
    for _ in 0..edit(b).edges.len() {
        let st = state(b).unwrap();
        if st.member(id).is_some_and(|m| m.keeper) || st.edges.iter().any(|(p, _)| p.to == id) {
            break;
        }
        let Some(i) = st.edges.iter().position(|(p, _)| p.from == id) else {
            break;
        };
        let (edge, shot) = edit(b).edges.remove(i);
        b.stop_shots(&[shot]);
        refresh(b, id);
        id = edge.to;
        refresh(b, id);
    }
}
fn remove(b: &mut B, id: Id) -> bool {
    let Some(i) = edit(b).members.iter().position(|m| m.owner == id) else {
        return false;
    };
    let m = edit(b).members.remove(i);
    edit(b).pending.retain(|p| p.from != id && p.to != id);
    if let Some(i) = edit(b).edges.iter().position(|(p, _)| p.to == id) {
        let (p, shot) = edit(b).edges.remove(i);
        b.stop_shots(&[shot]);
        refresh(b, p.from);
    }
    prune(b, id);
    if let Some(proxy) = m.proxy {
        b.unit_mut(proxy)
            .hit_ranges
            .retain(|(name, _)| name.as_ref() != LIMIT);
        b.set_hatred_offset(proxy, Fp::default());
        if b.alive(proxy) {
            b.suicide(proxy, true, true);
        }
        rank(b);
    }
    true
}
fn rank(b: &mut B) {
    let mut list = edit(b).members.clone();
    list.retain(|m| m.proxy.is_some() && valid(b, m.owner));
    list.sort_by_key(|m| order(b, m.owner));
    // 28EC75C, 28ECA5C.
    let max = Fp::from(100_000_000) * Fp::from_float(0.9);
    for (i, m) in list.iter().rev().enumerate() {
        b.set_hatred_offset(
            m.proxy.unwrap(),
            (Fp::from(i as i32) * Fp::from(1_000_000)).min(max),
        );
    }
}
fn create(b: &mut B, id: Id) -> bool {
    if edit(b)
        .member(id)
        .and_then(|m| m.proxy)
        .is_some_and(|p| b.alive(p))
    {
        return true;
    }
    let rule = edit(b).rule.clone();
    let at = b.grid(id);
    let Some(proxy) = b.spawn_runtime(
        MAIN,
        PROXY,
        RuntimeSpawn {
            host: Some(id),
            start: at,
            end: at,
            mode: MotionMode::Walk,
            wait: 99999.,
            offset: rule.offset,
            avoid_highland: false,
            custom: None,
            grant: None,
            spawn: RouteSpawn {
                harmless: true,
                always_killed: true,
                summon: true,
                ..RouteSpawn::default()
            },
        },
    ) else {
        return false;
    };
    edit(b)
        .members
        .iter_mut()
        .find(|m| m.owner == id)
        .unwrap()
        .proxy = Some(proxy);
    b.create_buff(
        (proxy, Some(proxy)),
        &rule.transfer,
        Blackboard::default(),
        None,
        None,
    );
    if let Ok(Some(own)) = b.add_buff(
        proxy,
        Some(proxy),
        Buff {
            key: "dctmcn_proxy_taunt_iter2_runtime".into(),
            lifetime: None,
            modifiers: vec![],
            flags: vec![],
        },
    ) {
        b.set_modifier(
            own,
            AttributeModifier {
                attribute: Attribute::TauntLevel,
                operation: Operation::FinalAddition,
                value: rule.taunt,
            },
        );
    }
    b.limit_hits(proxy, LIMIT.into(), Arc::new(Proxy));
    rank(b);
    true
}
