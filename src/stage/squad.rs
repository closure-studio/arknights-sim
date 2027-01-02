use super::assembly::{Assembly, Parameters};
use super::collect;
use super::enemy::EnemyEntry;
use super::map::MotionMode;
use super::parameters::{Attributes, CharacterRow, Frame, KeyFrames, add, write};
use super::talent::Talents;
use super::{BattleInput, StoryState, preset::Preset, rune::Rules};
use super::{GameData, GridPosition, PrefabData, Stage};
use crate::engine::PlayerSide;
use crate::engine::{Attribute, Blackboard, Fp, Panel, RangeOptions, RangeTable, UnitClass};
use crate::entity::card::{Deployment, TokenData};
use crate::entity::{
    ATTRIBUTES, AttributeRow, BuffData, BuffTemplate, Combat, ComponentKey, Masks, ProjectileData,
    Recovery, Skill, TalentSpec,
};
use crate::parts::NODES;
use crate::parts::node::Templates;
use crate::parts::target::options::PROFESSIONS;
use crate::parts::target::ranges;
use crate::read::Rule::{self, Abilities, Data};
use crate::read::{Field, LoadError, Log, Reported, Result, every};
use crate::sort::legacy_sort;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Input {
    pub squad: Vec<Member>,
    pub operations: Vec<Operation>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    pub card: u32,
    /// The form of the operator (tmplId), if it has more than one, else its ID.
    pub character: String,
    pub phase: usize,
    pub level: i32,
    /// favorBattlePhase, by which 3B34B50 looks up the frames of trust: not the points of trust.
    pub favor: i32,
    /// The potential ranks that count, from 0 through maxPotentialLevel.
    pub potential: u32,
    /// Index into the character's skills, or -1 for none.
    pub skill: i32,
    /// mainSkillLvl + specializeLevel, counted from 1; 0 when `skill` is -1.
    pub skill_level: i32,
    /// Exact skin_table.charSkins key, or the built-in skin when absent.
    pub skin: Option<String>,
    pub module: Option<Module>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Module {
    /// uniEquipId.
    pub id: String,
    /// Counted from 1.
    pub level: i32,
}

impl Member {
    /// Whether `skill_level` is 0 without a skill and positive with one.
    pub(crate) fn pairs_skill_level(&self) -> bool {
        match self.skill {
            -1 => self.skill_level == 0,
            skill => skill >= 0 && self.skill_level > 0,
        }
    }

    /// What an unlock condition compares with.
    pub(super) fn position(&self) -> (i64, i64) {
        (self.phase as i64, i64::from(self.level))
    }

    pub(super) fn reject(&self, log: &Log, file: &Path, field: &str, rule: Rule) -> Reported {
        log.refuse(file, format!("squad[{}].{field}", self.card), rule)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Operation {
    pub stamp: u32,
    pub op: u8,
    pub card: u32,
    pub tile: GridPosition,
    pub direction: u8,
}

#[derive(Clone)]
pub(crate) struct CharacterData {
    pub name: &'static str,
    pub class: Arc<dyn UnitClass>,
    /// Its `character` is BattleCharacterData.id here, which all forms share (2B5FC98).
    pub member: Member,
    pub alias: String,
    pub panel: Panel,
    /// What it is immune to by its data.
    pub immunities: Masks,
    pub side: PlayerSide,
    pub preset: bool,
    pub npc: bool,
    pub hidden: bool,
    pub excluded: bool,
    pub shared: Blackboard,
    pub placed: Option<Placed>,
    pub token: Option<TokenData>,
    pub linked: u32,
    pub assignment: Option<Arc<crate::entity::card::CardAssignment>>,
    pub sub_profession: String,
    pub replacements: BTreeMap<String, crate::entity::card::ShotPair>,
    pub deployment: Deployment,
    pub overlap_buffs: crate::engine::ability::BuffList,
    pub overlap_board: Blackboard,
    pub combat: Combat,
    /// As each deployment starts with it. An attack that it casts is among the abilities of `combat`.
    pub skill: Option<Skill>,
    /// What its talents do from each deployment on, in this order.
    pub talents: Vec<TalentSpec>,
    pub own_trait: Vec<ComponentKey>,
    /// 2B47E30–2B47F08: the first talent with the trait's nonempty prefab key.
    pub trait_as_talent: Option<usize>,
    /// What share of the price it paid a withdrawal gives back.
    pub refund: f32,
    /// What a global aura asks for.
    pub tags: Vec<String>,
    /// CharacterData.profession, a ProfessionCategory.
    pub profession: i32,
    pub position: i32,
    pub base_range: Option<Arc<str>>,
    pub rarity: u8,
    /// `_blockMode` and `_ignoreBlockMode`.
    pub block: (MotionMode, bool),
}
impl CharacterData {
    pub fn is_token(&self) -> bool {
        self.token.is_some()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Command {
    Spawn,
    Withdraw,
    Skill,
}

#[derive(Clone, Debug)]
pub(crate) struct OpLog {
    pub stamp: f32,
    pub uid: u32,
    pub character: Arc<str>,
    pub tile: GridPosition,
    pub direction: u8,
    pub command: Command,
    pub extra: Option<Blackboard>,
}

#[derive(Clone)]
pub struct Run {
    pub(crate) effects: Option<Arc<crate::parts::effect::Index>>,
    pub(crate) buff_effects: Option<Arc<crate::parts::effect::Index>>,
    pub(crate) inputs: Arc<crate::parts::mode::Inputs>,
    pub(crate) prd: Arc<[f32]>,
    pub(crate) stage: Stage,
    pub(crate) highland: f32,
    baked_tiles: BTreeMap<(i32, i32), f32>,
    pub(crate) graphic_highland: f32,
    pub(crate) initial: i32,
    pub(crate) cap: i32,
    pub(crate) cost_ceil: i32,
    pub(crate) deploy_delta: i32,
    pub(crate) deploy_min: i32,
    pub(crate) current: PlayerSide,
    pub(crate) disable_auto_replay_cleanup: bool,
    pub(crate) period: Fp,
    pub(crate) limit: usize,
    pub(crate) enemies: Vec<EnemySpec>,
    pub(crate) npcs: BTreeMap<String, (EnemyEntry, EnemySpec)>,
    pub(crate) squad: Vec<CharacterData>,
    card_counter: u32,
    /// The nodes of every buff template that a buff of the battle can name, by `templateKey`.
    pub(crate) templates: BTreeMap<String, BuffTemplate>,
    /// The entries of buff_table.json that the breaks of the elements bring, by key: those of every element that
    /// a node of the battle can hurt.
    pub(crate) breaks: BTreeMap<String, Arc<BuffData>>,
    /// The projectiles that a node can launch, by key.
    pub(crate) shots: BTreeMap<String, Arc<ProjectileData>>,
    /// Empty without anybody who fights.
    pub(crate) ranges: RangeTable,
    pub(crate) operations: Vec<OpLog>,
}

/// Attributes.Reset 26FC2E8.
pub(super) fn panel(a: Attributes) -> Panel {
    let mut panel = Panel([0; Panel::LEN]);
    for &AttributeRow { attribute, .. } in ATTRIBUTES {
        let value = Fp::from_float(a[attribute as usize]);
        panel.set(attribute, attribute.clamp(value));
    }
    panel
}

#[derive(Clone)]
pub(crate) struct EnemySpec {
    pub name: &'static str,
    pub dynamics: Vec<crate::entity::card::DynamicAbility>,
    pub class: Arc<dyn UnitClass>,
    pub side: crate::entity::BattleSide,
    pub panel: Panel,
    pub combat: Combat,
    pub volume: i32,
    pub sp: Option<Recovery>,
    pub talents: Vec<TalentSpec>,
}

fn bracket<T>(frames: &KeyFrames<T>, level: i32) -> (&T, &T, f32) {
    let i = frames
        .partition_point(|&(n, _)| n <= level)
        .saturating_sub(1);
    let (l, lo) = &frames[i];
    let (h, hi) = &frames[(i + 1).min(frames.len() - 1)];
    let t = if l == h {
        0.
    } else {
        let [level, l, h] = [level, *l, *h].map(i64::from);
        ((level - l) as f32 / (h - l) as f32).clamp(0., 1.)
    };
    (lo, hi, t)
}

fn interpolate(frames: &KeyFrames<Frame>, level: i32) -> Attributes {
    let ((lo, _), (hi, _), t) = bracket(frames, level);
    std::array::from_fn(|slot| write(slot, lo[slot] + (hi[slot] - lo[slot]) * t))
}

/// UnitMode.OnInit 2BCA688-748: the radius that a mode asks its ranges for, from that of its unit and the board of
/// its attack.
pub(super) fn mode_radius(own: f32, board: &Blackboard) -> f32 {
    let scaled = board
        .number("range_scale")
        .map_or(own, |scale| if own < 0. { scale } else { own * scale });
    board.number("ability_range_radius").unwrap_or(scaled)
}

fn attributes_at(m: &Member, row: &CharacterRow<'_>) -> Attributes {
    let a = interpolate(&row.frames, m.level);
    let a = row.favor.as_ref().map_or(a, |favor| {
        let delta = interpolate(favor, m.favor);
        std::array::from_fn(|slot| write(slot, a[slot] + delta[slot]))
    });
    add(a, &row.additions)
}

/// Whether a run executes `mode`, which what is at `path` puts its member in.
pub(super) fn executes(
    log: &Log,
    combat: &Combat,
    mode: usize,
    path: &str,
    file: &Path,
) -> Result<()> {
    // Unit.SwitchMode ignores an index without a mode (2BC7A1C-30).
    let Some(refusal) = combat.modes.get(mode).and_then(|m| m.refusal.as_ref()) else {
        return Ok(());
    };
    let rule = Abilities("require a mode that a run executes");
    log.refuse(file, format!("{path} mode {mode}"), rule);
    Err(log.report_all(refusal.0.failures().iter().cloned()))
}

/// What every member of a squad is made with.
pub(super) struct Loader<'a> {
    pub log: &'a Log,
    /// Its place in a failure of the squad itself.
    pub file: &'a Path,
    pub prefabs: &'a PrefabData,
    pub templates: Templates<'a>,
    pub ranges: &'a RangeTable,
    pub theme: Option<&'a str>,
}

impl Loader<'_> {
    /// `m` in a battle, with every buff that it can give there.
    fn character(&mut self, m: &Member, row: CharacterRow<'_>) -> Result<CharacterData> {
        let Self {
            log,
            file,
            prefabs: p,
            ..
        } = *self;
        let fail = |field: &str, rule| m.reject(log, file, field, rule);
        let profession = PROFESSIONS.iter().find(|(name, _)| *name == row.profession);
        let profession = profession
            .map(|&(_, bit)| bit)
            .ok_or_else(|| fail("profession", Data("require a ProfessionCategory")));
        if m.favor < 0 {
            fail("favor", Data("require a nonnegative battle phase"));
        }
        let a = attributes_at(m, &row);
        // Only a sum of additions gets here. A point of recovery still fits above any other number.
        if a[Attribute::MaxHp as usize] >= 2147483648. {
            fail("maxHp", Data("require binary32 within FP range"));
        }
        let own = row.range_id;
        let token = matches!(row.profession, "TRAP" | "TOKEN");
        let ranges = self.ranges;
        let reach = |range: Option<&str>, radius| -> Result<RangeOptions> {
            let Some(id) = range.or(own) else {
                // A passive device may have no attack range. Never substitute a range table row.
                return if token {
                    Ok(RangeOptions { id: None, radius })
                } else {
                    Err(fail("rangeId", Data("require a range key")))
                };
            };
            let known = ranges.get(id).is_some();
            known
                .then(|| RangeOptions {
                    id: Some(id.into()),
                    radius,
                })
                .ok_or_else(|| fail("rangeId", Data("require nonempty grids")))
        };
        let parts = row.prefabs;
        let themed = || p.themed_skin(&m.character, self.theme);
        let skin = row.skin.as_deref().or_else(themed);
        let (mut unit, plan) = Assembly::member(
            p,
            self.templates.buffs,
            m,
            row.parameters,
            &parts.talents,
            skin,
        );
        let unresolved = std::mem::take(&mut unit.unresolved);
        let resolved = match unresolved.is_empty() {
            true => Ok(()),
            false => Err(log.report_all(unresolved.into_iter())),
        };
        // Nothing more can be said of one without a prefab.
        p.graph(log, &m.character)?;
        // An operator has no radius of its own (2BCA1DC).
        let reaches = every(unit.modes.iter().zip(&plan.mode_boards).map(|(m, board)| {
            let options = reach(m.range_id.as_deref(), mode_radius(-1., board))?;
            Ok((board.clone(), options))
        }));
        let reaches = reaches?;
        self.templates.modes.clear();
        // The token follows its host.
        let changes = std::mem::take(&mut self.templates.token_changes);
        let animation = self.templates.animation.insert(Default::default());
        animation.changes = changes;
        let Parameters::Member(parameters) = &unit.parameters else {
            unreachable!()
        };
        let model = plan
            .skin
            .as_deref()
            .unwrap_or_else(|| p.fighter(&m.character));
        self.templates.no_effect_pairs = model.no_effect_pairs;
        self.templates.instance_owner = token.then(|| m.clone());
        let (talents, combat) = Talents::read(self, m, parameters, &plan, &parts, &reaches, reach)?;
        let place = format!("squad[{}].default", m.card);
        executes(log, &combat, plan.default_mode, &place, file)?;
        // Lerp 434E990 takes them from the lower frame, and ApplyDelta 434E7C4 none from the trust.
        let ((_, immunities), ..) = bracket(&row.frames, m.level);
        let mut panel = panel(a);
        let skill = talents.skill;
        if let Some(s) = &skill {
            let rate = Attribute::SpRecovery;
            panel.set(rate, rate.clamp(s.config.increments[0]));
        }
        self.templates.animation.take().unwrap().check(
            log,
            p,
            &m.character,
            plan.skin.as_deref(),
            &combat,
        )?;
        let modes = std::mem::take(&mut self.templates.modes);
        for (place, mode) in modes {
            executes(log, &combat, mode, &place, file)?;
        }
        resolved?;
        if !self.templates.token_changes.is_empty() && row.token_key.is_none() {
            return Err(fail(
                "_replaceAnimPairs",
                Data("require animation changes on the token of the member"),
            ));
        }
        let deployment = p.deployment(&m.character);
        let token = p.token(&m.character);
        if let Some(t) = &token {
            if t.resource {
                return Err(fail(
                    "resource_stock",
                    Rule::Cards("require Sandbox resource stock and drop data"),
                ));
            }
        }
        if deployment
            .extra_range
            .as_ref()
            .is_some_and(|key| !ranges.contains_key(key.as_str()))
        {
            return Err(fail(
                "extraLocateRange",
                Data("require an existing range key"),
            ));
        }
        let replacements = model.replacements.clone();
        let user = crate::parts::node::User {
            log,
            file,
            path: &m.character,
        };
        let overlap_board = parameters
            .trait_candidate
            .as_ref()
            .map(|t| t.board.blackboard.clone())
            .unwrap_or_default();
        let overlap_buffs =
            p.overlap_buffs(&m.character, &overlap_board, user, &mut self.templates)?;
        for pair in replacements.values() {
            for key in [&pair.logic, &pair.graphic] {
                self.templates
                    .projectile(key, &Blackboard::default(), user)?;
            }
        }
        let (name, class) = p.class(&m.character);
        Ok(CharacterData {
            name,
            class,
            overlap_buffs,
            overlap_board,
            replacements,
            alias: row.id.clone(),
            member: Member {
                character: row.id,
                ..m.clone()
            },
            panel,
            immunities: *immunities,
            combat,
            side: PlayerSide::Default,
            linked: 0,
            assignment: None,
            sub_profession: row.sub_profession.into(),
            preset: false,
            npc: false,
            hidden: false,
            excluded: false,
            shared: Blackboard::default(),
            placed: None,
            token,
            deployment,
            skill,
            trait_as_talent: parameters
                .trait_candidate
                .as_ref()
                .and_then(|c| c.prefab_key.as_deref())
                .filter(|key| !key.is_empty())
                .and_then(|key| talents.active.iter().position(|t| t.key.as_ref() == key)),
            talents: talents.active,
            own_trait: talents.own_trait,
            refund: p.refund(&m.character),
            tags: row.tags,
            profession: profession?,
            position: row.position,
            base_range: own.map(Arc::from),
            rarity: row.rarity,
            block: p.block(&m.character),
        })
    }
}

/// Who fights: what each slot of a deck and its token become and one enemy for each that the level has, the
/// templates of every buff that they can give, the buffs of the breaks that they can bring about, and the ranges.
#[derive(Default)]
pub(super) struct Fighters {
    delays: crate::parts::node::DelayChecks,
    card_counter: u32,
    environments: std::collections::BTreeSet<String>,
    pub squad: Vec<Result<CharacterData>>,
    pub enemies: Vec<Result<EnemySpec>>,
    templates: BTreeMap<String, BuffTemplate>,
    breaks: BTreeMap<String, Arc<BuffData>>,
    shots: BTreeMap<String, Arc<ProjectileData>>,
    ranges: RangeTable,
}

#[derive(Clone, Debug)]
pub(crate) struct Placed {
    pub alias: String,
    pub tile: GridPosition,
    pub direction: u8,
    pub hidden: bool,
}
/// Full battle slot, before an optional host and its token are split. Member.card is already final on replay input.
#[derive(Clone)]
pub(super) struct Slot<'a> {
    pub member: &'a Member,
    pub predefined: Option<&'a Preset>,
    pub npc: bool,
    pub player_inst: Option<i32>,
    pub assist: bool,
    pub side: PlayerSide,
    pub conversion: super::parameters::Conversion<'a>,
    pub assignment: Option<Arc<crate::entity::card::CardAssignment>>,
    pub placed: Option<Placed>,
    pub initial: Option<i32>,
}
/// The opening selects the difficulty's table and training flag. An instance slot is never itself a card.
#[derive(Default)]
pub(super) struct DeckInput<'a> {
    pub members: Vec<Slot<'a>>,
    pub character_cards: Vec<Slot<'a>>,
    pub token_cards: Vec<Slot<'a>>,
    pub instances: Vec<Slot<'a>>,
    pub training: bool,
    pub rules: Option<&'a Rules>,
    pub memory: bool,
    pub selectable_skills: bool,
    pub selectable_cards: bool,
    /// Map.mapTheme 2965C2C.
    pub theme: Option<&'a str>,
}
impl<'a> DeckInput<'a> {
    /// GenPredefinedCardsToInject 47339B8, 2BDB214/594/630. Preserve the original index across gaps.
    fn slots(mut self) -> Vec<(Slot<'a>, bool)> {
        let recorded = self.memory || self.selectable_skills;
        let mut slots = Vec::new();
        if self.training && !recorded {
            self.members.retain(|s| s.assist);
        }
        if !self.selectable_cards {
            for (i, mut card) in self.character_cards.into_iter().enumerate() {
                if recorded
                    && self
                        .members
                        .iter()
                        .any(|s| !s.assist && s.member.character == card.member.character)
                {
                    continue;
                }
                card.player_inst = Some(0x820000 + i as i32);
                slots.push((card, true));
            }
        }
        let mut out: Vec<_> = self.members.into_iter().map(|s| (s, false)).collect();
        out.append(&mut slots);
        out.extend(
            self.token_cards
                .into_iter()
                .chain(self.instances)
                .map(|s| (s, true)),
        );
        out
    }
}
/// BattleDataConverter._GetUniqueIdByPlayerId 2BDC26C. Only generated ids advance the conversion counter.
fn unique_id(counter: &mut u32, inst: i32, side: PlayerSide, token: bool, assist: bool) -> u32 {
    let shift = (side as u32) << 20;
    if inst <= 0 {
        *counter = counter.wrapping_add(1);
        return counter.wrapping_add(shift);
    }
    (inst as u32).wrapping_add(shift)
        | if token {
            0x4000_0000
        } else if assist {
            0x2000_0000
        } else {
            0x8000_0000
        }
}

/// Reads the slots, adds the `enemies` that they bring, collects the closure of all halves and enemies, and only then links their combat graphs.
pub(super) fn fighters(
    log: &Log,
    data: &GameData,
    prefabs: &PrefabData,
    input: DeckInput<'_>,
    enemies: &mut Vec<EnemyEntry>,
    file: &Path,
) -> Result<Fighters> {
    let empty = Rules::default();
    let rules = input.rules.unwrap_or(&empty);
    let theme = input.theme;
    let slots = input.slots();
    if slots.is_empty() && enemies.is_empty() {
        return Ok(Default::default());
    }
    let mut counter = 0;
    let mut rows = Vec::new();
    let mut ids = std::collections::BTreeSet::new();
    for (i, (slot, preset)) in slots.iter().enumerate() {
        let mut m = slot.member.clone();
        let side = slot.side;
        let masters: Vec<_> = slot
            .predefined
            .into_iter()
            .flat_map(|p| &p.masters)
            .map(|(k, n)| (k.as_str(), *n))
            .collect();
        let talents: Vec<_> = slot
            .predefined
            .into_iter()
            .filter(|_| slot.placed.is_some())
            .flat_map(|p| &p.talents)
            .map(|(k, b)| (k.as_str(), b.clone()))
            .collect();
        let conversion = super::parameters::Conversion {
            masters: &masters,
            talents: &talents,
            ..slot.conversion
        };
        let mut row = data.members.convert(log, &m, file, conversion);
        if let Some(inst) = slot
            .player_inst
            .filter(|_| !slot.npc && slot.placed.is_none())
        {
            let token = row
                .as_ref()
                .is_ok_and(|r| matches!(r.profession, "TRAP" | "TOKEN"));
            m.card = unique_id(&mut counter, inst, side, token, slot.assist);
        }
        if !slot.npc
            && slot.placed.is_none()
            && (m.card == 0
                || !ids.insert((side, m.card))
                || slot.player_inst.is_none()
                    && (i >= 12
                        || slots[..i]
                            .iter()
                            .any(|(s, _)| s.member.character == m.character)))
        {
            row = Err(log.refuse(
                file,
                "squad",
                Data("require at most 12 distinct operators with unique nonzero cards"),
            ));
        }
        let key = row
            .as_ref()
            .ok()
            .filter(|_| !slot.npc)
            .and_then(|r| r.token_key.clone());
        let paired = if let Some(key) = key {
            let mut token = m.clone();
            // 2BDBDD4: the token of an operator that the level has placed never has one.
            token.skin = match slot.placed {
                None => data.members.token_skin(log, &m, &key)?,
                Some(_) => None,
            };
            token.character = key;
            let inst = slot
                .player_inst
                .or_else(|| (m.card & 0xa000_0000 != 0).then_some((m.card & 0x000f_ffff) as i32));
            if let Some(inst) = inst {
                token.card = unique_id(&mut counter, inst, side, true, false);
                if !ids.insert((side, token.card)) {
                    m.reject(
                        log,
                        file,
                        "playerInstId",
                        Data("require a unique paired token card"),
                    );
                }
            } else {
                m.reject(
                    log,
                    file,
                    "playerInstId",
                    Data("require the original player slot for a linked token uid"),
                );
                token.card = 0;
            }
            let row = data.members.convert(
                log,
                &token,
                file,
                super::parameters::Conversion {
                    token: true,
                    skill: None,
                    talents: &[],
                    ..conversion
                },
            );
            Some((token, row))
        } else {
            None
        };
        let uid = m.card;
        let linked = paired.as_ref().map_or(0, |(m, _)| m.card);
        rows.push((
            m,
            row,
            side,
            linked,
            slot.placed.clone(),
            slot.initial,
            *preset,
            slot.assignment.clone(),
            slot.predefined,
            slot.npc,
        ));
        if let Some((token, row)) = paired {
            rows.push((
                token,
                row,
                side,
                uid,
                None,
                Some(0), // 2BD8F40: the host's talents or skill supply the stock.
                *preset,
                None,
                slot.predefined.filter(|_| slot.placed.is_none()),
                false,
            ));
        }
    }
    for (m, row, side, ..) in &mut rows {
        let Ok(row) = row else { continue };
        if let Some(&(_, prof)) = PROFESSIONS.iter().find(|(k, _)| *k == row.profession) {
            let Some(build) = prefabs.build_mask(log, &m.character) else {
                continue;
            };
            let filter = super::rune::CharacterFilter {
                name: &row.id,
                card: m.card,
                prof,
                build,
                tags: &row.tags,
                sub: row.sub_profession,
                side: *side,
            };
            rules.params(&filter, &mut row.parameters);
            if let Some(id) = rules.attack_range(&filter) {
                row.range_id = Some(id);
            }
        }
    }
    // Scheduler._LoadEnemies 2A2D8C4-2A2D910: after those of the level, unless the key is taken.
    let extra = rows.iter().filter_map(|(m, row, ..)| {
        let row = row.as_ref().ok()?;
        Some(prefabs.extra_enemies(&m.character, &row.parameters))
    });
    for id in extra.flatten() {
        if enemies.iter().all(|own| *own.level_key != *id) {
            enemies.push(data.database_enemy(log, prefabs, id, 0)?);
        }
    }
    let tokens = enemies.iter().filter_map(|own| own.prefab.class.token());
    for token in tokens {
        if rows.iter().all(|(m, ..)| m != token) {
            let conversion = super::parameters::Conversion {
                token: true,
                ..Default::default()
            };
            let row = data.members.convert(log, token, file, conversion);
            let m = token.clone();
            rows.push((
                m,
                row,
                PlayerSide::Default,
                0,
                None,
                None,
                false,
                None,
                None,
                false,
            ));
        }
    }
    let known = rows
        .iter()
        .filter_map(|(m, row, ..)| Some((m, row.as_ref().ok()?)));
    let requests = std::iter::empty();
    let launchers = known
        .flat_map(|(m, row)| prefabs.launchers(log, &m.character, &row.parameters, &row.prefabs));
    let foes = enemies.iter().filter_map(|own| {
        prefabs
            .value(log, super::AssetKind::Enemy, &own.prefab_key)
            .ok()
            .flatten()
    });
    let dynamics = rules
        .dynamic_inputs()
        .filter_map(|(key, _)| prefabs.dynamic_record(log, key).ok());
    let launchers = launchers
        .chain(foes)
        .chain(dynamics)
        .map(|row| prefabs.named(row));
    let own = rows.iter().filter_map(|(_, row, ..)| row.as_ref().ok());
    let assigned = rows
        .iter()
        .filter_map(|row| row.7.as_ref())
        .flat_map(|data| {
            let talents = data
                .talents
                .iter()
                .flatten()
                .flatten()
                .map(|t| t.data.board.as_ref());
            talents.chain(data.dynamics.iter().map(|a| a.data.board.as_ref()))
        });
    let boards = own.flat_map(|row| row.parameters.boards()).chain(assigned);
    let boards = boards.chain(enemies.iter().flat_map(|own| own.data.parameters.boards()));
    let boards = boards.chain(rules.dynamic_inputs().map(|(_, board)| board));
    let raw = collect::templates(log, data, requests, prefabs, launchers, boards);
    let table = data.ranges.get(log);
    let (raw, ranges) = (raw?, ranges(table?));
    let mut loader = Loader {
        log,
        file,
        prefabs,
        templates: Templates::new(
            NODES,
            &raw.templates,
            (&data.buffs, &data.breaks),
            (&data.root, prefabs),
        ),
        ranges: &ranges,
        theme,
    };
    for entry in enemies.iter_mut() {
        rules.enemy(entry);
    }
    let squad = rows.into_iter();
    let squad = squad.map(
        |(m, row, side, linked, placed, initial, preset, assignment, definition, npc)| {
            let mut data = loader.character(&m, row?)?;
            if let Some(rows) = &assignment {
                if rows
                    .talents
                    .as_ref()
                    .is_some_and(|t| t.len() != data.talents.len())
                    || rows.dynamics.iter().any(|d| d.root.0 >= d.graph.len())
                {
                    return Err(log.refuse(
                        file,
                        "assignment",
                        Data("require one slot per talent and a local dynamic ability root"),
                    ));
                }
            }
            data.assignment = assignment;
            data.side = side;
            data.linked = linked;
            data.preset = preset;
            data.npc = npc;
            data.placed = placed;
            if let (Some(n), Some(t)) = (initial, &mut data.token) {
                t.initial = n;
            }
            if let Some(p) = definition {
                data.alias = p.alias.clone();
                data.hidden = p.hidden;
            }
            rules.character(&mut data);
            for board in rules.dynamic_boards(Ok(&data)) {
                let user = crate::parts::node::User {
                    log,
                    file,
                    path: &m.character,
                };
                let row = prefabs.dynamic(
                    user,
                    board,
                    board.truth("at_root").unwrap_or(false),
                    &mut data.combat,
                    &mut loader.templates,
                )?;
                Arc::make_mut(data.assignment.get_or_insert_with(Default::default))
                    .dynamics
                    .push(row);
            }
            Ok(data)
        },
    );
    let mut squad: Vec<_> = squad.collect();
    loader.templates.no_effect_pairs = false;
    loader.templates.instance_owner = None;
    let enemies: Vec<_> = enemies
        .iter()
        .map(|entry| {
            let mut spec = loader.enemy(entry)?;
            for board in rules.dynamic_boards(Err(entry)) {
                let user = crate::parts::node::User {
                    log,
                    file,
                    path: &entry.level_key,
                };
                spec.dynamics.push(prefabs.dynamic(
                    user,
                    board,
                    false,
                    &mut spec.combat,
                    &mut loader.templates,
                )?);
            }
            Ok(spec)
        })
        .collect();
    // 3054CA8: a runtime instance has its own skill, talents and templates, never a deck slot.
    let first_instance = squad.len();
    while let Some((m, origin)) = loader.templates.instances.pop() {
        if squad[first_instance..]
            .iter()
            .flatten()
            .any(|d| d.member == m)
        {
            continue;
        }
        let mut read = || {
            let conversion = super::parameters::Conversion {
                token: true,
                ..Default::default()
            };
            let row = data.members.convert(log, &m, &origin, conversion)?;
            if row.id != m.character || !matches!(row.profession, "TRAP" | "TOKEN") {
                return Err(log.refuse(&origin, "_tokenToSpawn", Data("require a token or trap")));
            }
            let raw = collect::templates(
                log,
                data,
                std::iter::empty(),
                prefabs,
                prefabs
                    .launchers(log, &m.character, &row.parameters, &row.prefabs)
                    .map(|record| prefabs.named(record)),
                row.parameters.boards(),
            )?;
            let mut nested = Loader {
                templates: Templates::new(
                    NODES,
                    &raw.templates,
                    (&data.buffs, &data.breaks),
                    (&data.root, prefabs),
                ),
                file: &origin,
                ..loader
            };
            let token = nested.character(&m, row).inspect_err(|_| {
                raw.inventory(log, (data, prefabs), &origin, std::iter::empty())
            })?;
            if !token.is_token() {
                return Err(log.refuse(&origin, "_tokenToSpawn", Data("require a token prefab")));
            }
            loader.templates.merge(nested.templates);
            Ok(token)
        };
        squad.push(read());
    }
    if log.failed() {
        let combats = squad.iter().flatten().map(|own| &own.combat);
        let combats = combats.chain(enemies.iter().flatten().map(|own| &own.combat));
        let modes = combats.flat_map(|own| &own.modes);
        let allowed = modes.filter_map(|mode| mode.refusal.as_ref());
        let allowed = allowed.flat_map(|refusal| refusal.0.failures());
        raw.inventory(log, (data, prefabs), file, allowed);
    }
    let Templates {
        delays,
        environments,
        read,
        breaks,
        shots,
        ..
    } = loader.templates;
    Ok(Fighters {
        delays,
        card_counter: counter,
        environments,
        squad,
        enemies,
        templates: read,
        breaks,
        shots,
        ranges,
    })
}

/// The replay retains the requested position even for a withdrawal or a skill (26DCE34).
fn request(log: &Log, op: &Operation, stage: Result<&Stage>, file: &Path) -> Result<Command> {
    let reject = |field: &str, rule| log.refuse(file, format!("operation.{field}"), rule);
    if !stage?.map.contains(op.tile) || op.direction > 3 {
        return Err(reject(
            "tile/direction",
            Data("require a map tile and direction 0..3"),
        ));
    }
    match op.op {
        0 => Ok(Command::Spawn),
        1 => Ok(Command::Withdraw),
        2 => Ok(Command::Skill),
        _ => Err(reject(
            "op",
            Data("require SPAWN (0), WITHDRAW (1) or SKILL (2)"),
        )),
    }
}

/// Tile.Init 2986ED4 uses the baked height; MapGraphic.GetTileHeight 296C1CC uses the map setting.
fn highland(
    log: &Log,
    data: &GameData,
    prefabs: &PrefabData,
    level_id: &str,
    needed: bool,
) -> Result<(f32, f32)> {
    let baked = prefabs.scene_heights.get(level_id).map(|row| row.highland);
    let summary = data.cameras.get(log)?;
    let entries = summary.as_object();
    if !needed && entries.is_some_and(|entries| !entries.contains_key(level_id)) {
        // shortcut: 403 levels have no entry and count as flat for such a squad, until their scenes are exported.
        return Ok((baked.unwrap_or(0.), 0.));
    }
    let value = &summary[level_id]["_debug"]["highlandHeight"];
    let highland = Field {
        path: format!("{level_id}._debug.highlandHeight"),
        ..Field::root(log, &data.cameras.file, value)
    };
    let height = highland.float()?;
    highland.check(height >= 0., Data("require nonnegative highland height"));
    Ok((baked.unwrap_or(height), height))
}

impl Run {
    pub(crate) fn tile_height(&self, at: GridPosition, highland: bool) -> f32 {
        self.baked_tiles
            .get(&(at.row, at.col))
            .copied()
            .unwrap_or(if highland { self.highland } else { 0. })
    }

    pub(crate) fn number_preset(&mut self, index: usize) {
        let d = &mut self.squad[index];
        let linked = d.linked;
        let card = unique_id(&mut self.card_counter, 0, d.side, d.is_token(), false);
        d.member.card = card;
        if linked != 0 {
            if let Some(token) = self
                .squad
                .iter_mut()
                .find(|t| t.placed.is_none() && t.member.card == linked)
            {
                token.linked = card;
            }
        }
    }
    pub fn load(
        data: &GameData,
        id: &str,
        prefabs: &PrefabData,
        input: &Input,
    ) -> std::result::Result<Self, LoadError> {
        let story = StoryState::cleared(id);
        let opening = Log::load(|log| data.opening(log, id, input, &story))?;
        Self::load_with(data, id, prefabs, opening)
    }
    pub(crate) fn load_with(
        data: &GameData,
        id: &str,
        prefabs: &PrefabData,
        opening: BattleInput<'_>,
    ) -> std::result::Result<Self, LoadError> {
        Log::load(|log| Self::read(log, data, id, prefabs, opening))
    }

    fn read(
        log: &Log,
        data: &GameData,
        id: &str,
        prefabs: &PrefabData,
        opening: BattleInput<'_>,
    ) -> Result<Self> {
        let input = opening.player;
        let (file, value, scene) = data.read_level(log, id)?;
        let mut stage = Stage::parse(log, data, id, prefabs, &file, &value, &opening);
        let inputs = opening
            .inputs
            .bind(log, &data.root, opening.mode, opening.runes)?;
        // 283C534–614 resolves the first trap skill at type + 1 before making the runtime instance.
        let firework = stage.as_mut().ok().and_then(|s| {
            let f = s.effects.firework.as_ref()?;
            s.effects.env.iter().find(|e| e.key == f.env)?;
            let p = s
                .presets
                .tokens
                .iter_mut()
                .find(|p| p.member.character == f.trap)?;
            let side = f.side(&inputs);
            p.member.skill = 0;
            p.member.skill_level = side.saturating_add(1);
            Some((f.trap.clone(), side))
        });
        let mut npc_keys = std::collections::BTreeSet::new();
        let mut actors = BTreeMap::new();
        if let Ok(s) = &stage {
            for (name, events) in &s.presentation {
                for (_, cmd) in events {
                    use super::story::Command;
                    match cmd {
                        Command::Enemy(key, alias, start, end) => {
                            if !s.map.contains(*start) || !s.map.contains(*end) {
                                log.refuse(
                                    &file,
                                    format!("playback.{name}.summonenemy"),
                                    Data("require start and end on the map"),
                                );
                            }
                            if s.enemies
                                .position(alias.as_deref().filter(|v| !v.is_empty()).unwrap_or(key))
                                .is_none()
                            {
                                npc_keys.insert(key.clone());
                            }
                        }
                        Command::Move(_, g)
                        | Command::Position(_, g)
                        | Command::Trap(_, g, _, _, _)
                            if !s.map.contains(*g) =>
                        {
                            log.refuse(
                                &file,
                                format!("playback.{name}.position"),
                                Data("require a position on the map"),
                            );
                        }
                        Command::Trap(key, _, _, token, skill) => {
                            // CreateNpc 26DE560: level one, no promotion or player slot.
                            actors
                                .entry((key.clone(), *token, *skill))
                                .or_insert_with(|| Member {
                                    card: 0,
                                    character: key.clone(),
                                    phase: 0,
                                    level: 1,
                                    favor: 0,
                                    potential: 0,
                                    skill: *skill,
                                    skill_level: i32::from(*skill >= 0),
                                    skin: None,
                                    module: None,
                                });
                        }
                        _ => {}
                    }
                }
            }
        }
        let mut nobody = Vec::new();
        let empty = Rules::default();
        let no_presets = super::preset::Presets::default();
        let (rules, presets, foes) = match &mut stage {
            Ok(s) => (&s.rules, &s.presets, &mut s.enemies.0),
            Err(_) => (&empty, &no_presets, &mut nobody),
        };
        let tags = rules.tags.iter().map(String::as_str).collect::<Vec<_>>();
        let conversion = super::parameters::Conversion {
            map_tags: &tags,
            game_tag: rules.game_tag.as_deref(),
            ..Default::default()
        };
        let slots = input
            .squad
            .iter()
            .filter_map(|member| {
                let full = opening.slots.get(&member.card);
                let side = full.map_or(PlayerSide::Default, |v| v.1);
                rules.player_cards(side).then(|| Slot {
                    member,
                    npc: false,
                    predefined: None,
                    player_inst: full.map(|v| v.0),
                    assist: full.map_or(member.card & 0x2000_0000 != 0, |v| v.2),
                    side,
                    conversion,
                    assignment: opening.assignments.get(&member.card).cloned(),
                    placed: None,
                    initial: None,
                })
            })
            .collect();
        let preset = |p| {
            let p: &Preset = p;
            Slot {
                member: &p.member,
                npc: false,
                predefined: Some(p),
                player_inst: Some(0),
                assist: false,
                side: PlayerSide::Default,
                conversion: super::parameters::Conversion {
                    token: p.token,
                    skill: p.skill.as_ref().filter(|_| p.placed.is_some()),
                    ..conversion
                },
                assignment: None,
                placed: p.placed.clone(),
                initial: p.initial,
            }
        };
        let npcs = actors.iter().map(|((_, token, _), member)| Slot {
            member,
            npc: true,
            predefined: None,
            player_inst: Some(-1),
            assist: false,
            side: PlayerSide::Default,
            conversion: super::parameters::Conversion {
                token: *token,
                ..conversion
            },
            assignment: None,
            placed: None,
            initial: None,
        });
        // shortcut: a level without a camera entry has the default skins, until its scene is exported.
        let theme = data.cameras.get(log)?[&*scene]["_debug"]["theme"].as_str();
        let deck = DeckInput {
            members: slots,
            character_cards: presets.characters.iter().map(preset).collect(),
            token_cards: presets.tokens.iter().map(preset).collect(),
            instances: presets.placed.iter().map(preset).chain(npcs).collect(),
            training: if rules.difficulty == 2 {
                rules.hard
            } else {
                rules.training
            },
            memory: opening.memory,
            selectable_skills: rules.skills,
            selectable_cards: rules.selectable,
            rules: Some(rules),
            theme,
        };
        let npc_at = foes.len();
        for key in npc_keys {
            foes.push(data.database_enemy(log, prefabs, &key, 0)?);
        }
        let npc_end = foes.len();
        let fighters = fighters(log, data, prefabs, deck, foes, &file);
        let level = stage.as_ref().map_err(|&e| e);
        let mut timed = Ok(());
        let operations = input.operations.iter().map(|op| {
            let refuse = |field, rule| log.refuse(&file, field, Data(rule));
            let command = request(log, op, level, &file);
            let character = input
                .squad
                .iter()
                .find(|m| m.card == op.card)
                .map(|m| m.character.as_str())
                .or_else(|| {
                    let deck = fighters.as_ref().ok()?;
                    let mut own = deck.squad.iter().flatten();
                    let card = own
                        .clone()
                        .find(|d| d.placed.is_none() && !d.npc && d.member.card == op.card);
                    // 26DB694 numbers a device of the level when it places it, and that has no card to deploy.
                    let numbered = (deck.card_counter + 1..1 << 28).contains(&op.card);
                    let device = !matches!(command, Ok(Command::Spawn))
                        && numbered
                        && own.any(|d| d.placed.is_some());
                    card.map(|d| d.member.character.as_str())
                        .or(device.then_some(""))
                })
                .ok_or_else(|| {
                    let rule =
                        "require a squad card, or for a withdrawal or skill a device of the level";
                    refuse("operation.card", rule)
                });
            let stamp = f32::from_bits(op.stamp);
            if !(0.0..2147483648.).contains(&stamp) {
                let rule = "require nonnegative FP-representable f32 times";
                timed = Err(refuse("operation.stamp", rule));
            }
            Ok(OpLog {
                stamp,
                uid: op.card,
                character: character?.into(),
                tile: op.tile,
                direction: op.direction,
                command: command?,
                extra: None,
            })
        });
        let operations: Vec<Result<OpLog>> = operations.collect();
        let mut fighters = fighters?;
        let mut stage = stage?;
        if let Some((key, side)) = firework {
            let trap = fighters
                .squad
                .iter_mut()
                .flatten()
                .find(|d| d.preset && d.member.character == key);
            if let Some(d) = trap {
                prefabs.select_spine(log, &key, side, &mut d.combat)?;
            }
        }
        let rules = &stage.rules;
        // 2A341C8: keep database rows out of scheduler startup; only a new alias allocates its item.
        let mut npcs = BTreeMap::new();
        for (row, spec) in stage
            .enemies
            .0
            .drain(npc_at..npc_end)
            .zip(fighters.enemies.drain(npc_at..npc_end))
        {
            npcs.insert(row.level_key.to_string(), (row, spec?));
        }
        for (part, _) in fighters
            .squad
            .iter()
            .flatten()
            .filter_map(|d| d.skill.as_ref())
            .flat_map(|s| &s.behaviours)
        {
            if let Some(key) = part.environment() {
                fighters.environments.insert(key.into());
            }
        }
        let effects = Arc::make_mut(&mut stage.effects);
        for key in fighters
            .environments
            .into_iter()
            .chain(std::mem::take(&mut effects.required))
        {
            effects.require_environment(log, data, prefabs, &key)?;
        }
        fighters.delays.merge(std::mem::take(&mut effects.delays));
        if fighters.delays.delayed {
            for (file, field) in fighters.delays.unverified {
                log.refuse(
                    &file,
                    field,
                    crate::read::Rule::Projectiles(
                        "_randomDelayToBorn requires a draw-free effect in effects/index.json",
                    ),
                );
            }
        }
        stage.check_manager_enemies(log, &file)?;
        fighters.templates.extend(stage.effects.templates.clone());
        fighters.shots.extend(stage.effects.shots.clone());
        fighters.breaks.extend(stage.effects.breaks.clone());
        let needed = fighters.squad.iter().flatten().any(|d| {
            d.deployment.buildable & 2 != 0 || d.deployment.manual_type.is_some_and(|t| t & 2 != 0)
        });
        let (highland, graphic_highland) = highland(log, data, prefabs, &scene, needed)?;
        let baked_tiles = prefabs
            .scene_heights
            .get(&scene)
            .map(|row| row.baked.clone())
            .unwrap_or_default();
        for &(row, col) in baked_tiles.keys() {
            if !stage.map.contains(GridPosition { row, col }) {
                return Err(log.refuse(&file, "mapData", Data("baked tile outside level grid")));
            }
        }
        let enemies: Result<_> = fighters.enemies.into_iter().collect();
        let mut operations = operations.into_iter().collect::<Result<Vec<_>>>()?;
        timed?;
        // ReplayController..ctor 270B604, by the time alone (27D723C).
        legacy_sort(&mut operations, |a, b| {
            let order = a.stamp.partial_cmp(&b.stamp);
            order.expect("a request has a finite time")
        });
        Ok(Self {
            effects: prefabs.effects.clone(),
            buff_effects: prefabs.unit_effects().cloned(),
            inputs: Arc::new(inputs),
            prd: data.prd.clone(),
            highland,
            baked_tiles,
            graphic_highland,
            initial: rules.initial,
            cap: rules.cap,
            cost_ceil: rules.ceiling,
            deploy_delta: rules.deploy_delta,
            deploy_min: rules.deploy_min,
            current: PlayerSide::Default,
            disable_auto_replay_cleanup: false,
            limit: rules.limit.clamp(0, 99) as usize,
            period: Fp::from_float(rules.period),
            stage,
            enemies: enemies?,
            npcs,
            card_counter: fighters.card_counter,
            squad: fighters.squad.into_iter().collect::<Result<_>>()?,
            templates: fighters.templates,
            breaks: fighters.breaks,
            shots: fighters.shots,
            ranges: fighters.ranges,
            operations,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn baked_scene_height_precedes_the_graphic_setting() {
        let data = GameData::open(Path::new("data/gamedata")).unwrap();
        let prefabs = &crate::stage::prefab::shipped::LEVEL_INPUTS;
        let load = |id| Run::load(&data, id, prefabs, &Input::default()).unwrap();
        assert_eq!(load("main_00-01").highland, 0.2);
        let wall = load("act34side_04");
        assert_eq!(wall.graphic_highland, 0.35);
        assert_eq!(wall.highland, 0.25);
        let mut wall = wall;
        let at = GridPosition { row: 1, col: 2 };
        assert_eq!(wall.tile_height(at, true), 0.25);
        wall.baked_tiles.insert((1, 2), 0.);
        assert_eq!(wall.tile_height(at, true), 0.);
        wall.baked_tiles.insert((1, 2), 0.25);
        assert_eq!(wall.tile_height(at, false), 0.25);
    }

    // A row must survive the production hierarchy, close, conversion and combat graph, not just its class reader.
    #[test]
    fn complete_deployment_records() {
        let data = GameData::open(Path::new("data/gamedata")).unwrap();
        let dir = Path::new("data/prefabs");
        let prefabs = PrefabData::open(dir).unwrap();
        let mut errors = Vec::new();
        for (key, skill, pair, refusal) in [
            ("token_10002_kalts_mon3tr", 0, None, None),
            ("token_10014_bstalk_crab", 0, None, None),
            ("trap_001_crate", -1, None, None),
            ("trap_001_crate", 0, None, None),
            ("trap_207_mufrwl", -1, None, Some("ON_STAGE_END")),
            ("token_10000_silent_healrb", 1, None, None),
            ("trap_058_gunctrl", -1, None, None),
            (
                "trap_444_xbexbi",
                -1,
                None,
                Some("SandboxRefreshPlacedItemState"),
            ),
            ("trap_494_xbasky", -1, None, None),
            ("trap_409_xbwood", -1, None, Some("SandboxTransferRes")),
            ("token_10055_phatm2_mndclv", -1, None, None),
            ("char_003_kalts", 0, Some("token_10002_kalts_mon3tr"), None),
            (
                "char_108_silent",
                1,
                Some("token_10000_silent_healrb"),
                None,
            ),
            ("char_249_mlyss", 0, Some("token_10030_mlyss_wtrman"), None),
        ] {
            let operator = pair.is_some();
            let member = Member {
                character: key.into(),
                card: 1,
                phase: if operator { 2 } else { 0 },
                level: 1,
                favor: 0,
                potential: if operator { 5 } else { 0 },
                skill,
                skill_level: if skill < 0 {
                    0
                } else if operator {
                    7
                } else {
                    1
                },
                skin: None,
                module: None,
            };
            let slot = Slot {
                predefined: None,
                npc: false,
                member: &member,
                player_inst: Some(3),
                side: PlayerSide::Default,
                assignment: None,
                conversion: super::super::parameters::Conversion {
                    token: !operator,
                    ..Default::default()
                },
                assist: false,
                placed: None,
                initial: None,
            };
            if let Some(expected) = pair {
                Log::load(|log| {
                    let host = data
                        .members
                        .convert(log, &member, dir, Default::default())?;
                    assert_eq!(host.token_key.as_deref(), Some(expected));
                    let token = Member {
                        character: expected.into(),
                        ..member.clone()
                    };
                    let row = data.members.convert(
                        log,
                        &token,
                        dir,
                        super::super::parameters::Conversion {
                            token: true,
                            ..Default::default()
                        },
                    )?;
                    assert!(matches!(row.profession, "TRAP" | "TOKEN"));
                    let expected_skill = match key {
                        "char_108_silent" => Some("skcom_withdraw"),
                        "char_249_mlyss" => Some("sktok_mlyss_wtrman_1"),
                        _ => None,
                    };
                    assert_eq!(
                        row.parameters
                            .skill
                            .as_ref()
                            .and_then(|s| s.prefab_key.as_deref()),
                        expected_skill
                    );
                    Ok(())
                })
                .unwrap();
            }
            let input = DeckInput {
                members: vec![slot],
                ..Default::default()
            };
            let assembled = Log::load(|log| {
                let batch = fighters(log, &data, &prefabs, input, &mut vec![], dir)?;
                every(batch.squad.into_iter())
            });
            match (assembled, refusal) {
                (Ok(rows), None) => {
                    assert_eq!(rows.len(), 1 + usize::from(operator));
                    let token = rows.last().unwrap();
                    assert_eq!(token.member.character, pair.unwrap_or(key));
                    assert_eq!(token.member.card, 0x40000003);
                    assert!(token.is_token() && token.panel.int(Attribute::MaxHp) > 0);
                    if key == "trap_001_crate" {
                        assert!(token.skill.is_none());
                        assert_eq!(token.member.skill, skill);
                    }
                    if operator {
                        assert_eq!(
                            (token.linked, rows[0].linked),
                            (0x80000003, token.member.card)
                        );
                    } else {
                        assert_eq!(token.token.as_ref().unwrap().initial, 1, "{key}");
                    }
                }
                (Err(why), Some(expected)) => {
                    let message = why.to_string();
                    let accepted = message.lines().next().unwrap().contains(expected)
                        && !message.contains("expected known field");
                    if !accepted {
                        errors.push(format!("{key}: {message}"));
                    }
                }
                (Err(why), _) => errors.push(format!("{key}: {why}")),
                (Ok(_), Some(expected)) => panic!("{key}: missing refusal {expected}"),
            }
        }
        assert!(errors.is_empty(), "{}", errors.join("\n"));
    }

    #[test]
    fn stock_from_a_predefined_token_card() {
        let data = GameData::open(Path::new("data/gamedata")).unwrap();
        let prefabs = &*super::super::prefab::shipped::LEVEL_INPUTS;
        // Assemble just the card: the pillars and an enemy's death effects block the full run.
        let level = Stage::load(&data, "main_09-16", prefabs).unwrap();
        let p = &level.presets.tokens[0];
        let slot = Slot {
            member: &p.member,
            predefined: Some(p),
            player_inst: Some(0),
            conversion: super::super::parameters::Conversion {
                token: p.token,
                ..Default::default()
            },
            side: PlayerSide::Default,
            npc: false,
            assist: false,
            assignment: None,
            placed: None,
            initial: p.initial,
        };
        let input = DeckInput {
            token_cards: vec![slot],
            ..Default::default()
        };
        let rows = Log::load(|log| {
            let batch = fighters(
                log,
                &data,
                prefabs,
                input,
                &mut vec![],
                Path::new("main_09-16"),
            )?;
            every(batch.squad.into_iter())
        })
        .unwrap();
        assert_eq!(rows[0].member.character, "trap_045_dublst");
        assert_eq!(rows[0].token.as_ref().unwrap().initial, 2);
    }

    /// 2BDA630–72C: the skin of the operator names that of its token, with its own prefab and bake.
    #[test]
    fn a_token_wears_the_skin_that_its_operator_names() {
        let data = GameData::open(Path::new("data/gamedata")).unwrap();
        let prefabs = &*super::super::prefab::shipped::LEVEL_INPUTS;
        let load = |skin: Option<&str>| {
            let member = Member {
                character: "char_484_robrta".into(),
                card: 1,
                phase: 2,
                level: 1,
                favor: 0,
                potential: 0,
                skill: 0,
                skill_level: 7,
                skin: skin.map(Into::into),
                module: None,
            };
            let slot = Slot {
                predefined: None,
                npc: false,
                member: &member,
                player_inst: Some(3),
                side: PlayerSide::Default,
                assignment: None,
                conversion: Default::default(),
                assist: false,
                placed: None,
                initial: None,
            };
            let input = DeckInput {
                members: vec![slot],
                ..Default::default()
            };
            let rows = Log::load(|log| {
                let file = Path::new("member");
                every(
                    fighters(log, &data, prefabs, input, &mut vec![], file)?
                        .squad
                        .into_iter(),
                )
            });
            let token = rows.unwrap().pop().unwrap();
            assert_eq!(token.member.character, "token_10018_robrta_mach");
            token.member.skin
        };
        assert_eq!(load(None), None);
        let worn = "token_10018_robrta_mach_summer#10".to_owned();
        assert_eq!(load(Some("char_484_robrta@summer#10")), Some(worn));
    }
    #[test]
    fn player_uid_flags_and_preset_indices() {
        use PlayerSide::{Default as D, SideA as A};
        let mut counter = 0;
        assert_eq!(unique_id(&mut counter, 3, A, false, false), 0x8010_0003);
        assert_eq!(unique_id(&mut counter, 3, D, true, true), 0x4000_0003);
        assert_eq!(unique_id(&mut counter, 3, D, false, true), 0x2000_0003);
        assert_eq!(unique_id(&mut counter, 0, A, false, false), 0x0010_0001);
        assert_eq!(unique_id(&mut counter, -1, D, true, true), 2);
        let member = |key: &str| Member {
            character: key.into(),
            card: 1,
            phase: 0,
            level: 1,
            favor: 0,
            potential: 0,
            skill: -1,
            skill_level: 0,
            skin: None,
            module: None,
        };
        let own = member("char_500_noirc");
        let preset = member("char_284_spot");
        let slot = |member| Slot {
            predefined: None,
            npc: false,
            member,
            player_inst: Some(3),
            side: D,
            assignment: None,
            conversion: Default::default(),
            assist: false,
            placed: None,
            initial: None,
        };
        let picked = |memory, selectable_cards| {
            DeckInput {
                training: true,
                memory,
                selectable_cards,
                members: vec![slot(&own)],
                character_cards: vec![slot(&own), slot(&preset)],
                ..Default::default()
            }
            .slots()
            .into_iter()
            .map(|(s, _)| s.player_inst.unwrap())
            .collect::<Vec<_>>()
        };
        assert_eq!(picked(false, false), [0x820000, 0x820001]);
        assert_eq!(picked(true, false), [3, 0x820001]);
        assert_eq!(picked(true, true), [3]);
    }
    /// 2BCA688-748, for the radius 1.8 of enemy_1011_wizard and for a unit without one.
    #[test]
    fn the_board_of_an_attack_changes_the_radius_of_its_mode() {
        let radius = |own, entries: &[(&str, f32)]| {
            let entries = entries.iter();
            let entries = entries
                .map(|&(key, v)| (key.to_owned(), crate::engine::BlackboardValue::Number(v)));
            mode_radius(own, &entries.collect())
        };
        let (scale, whole) = (("range_scale", 2.), ("ability_range_radius", 4.));
        assert_eq!([1.8, 0., -1.].map(|own| radius(own, &[])), [1.8, 0., -1.]);
        assert_eq!(
            [1.8, 0., -1.].map(|own| radius(own, &[scale])),
            [3.6, 0., 2.]
        );
        assert_eq!(
            [1.8, 0., -1.].map(|own| radius(own, &[scale, whole])),
            [4.; 3]
        );
    }
}
