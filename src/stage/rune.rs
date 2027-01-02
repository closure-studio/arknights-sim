//! Battle-local rune inputs, in execution order. 2E3D84C names the factories and aliases.
use super::{
    BattleInput, GameData, GridPosition as Grid, PrefabData,
    effects::{self, Effects},
    enemy::EnemyEntry,
    map::TileMap,
    parameters::{MemberParameters, SpData, write},
    schedule::Wave,
    squad::CharacterData,
};
use crate::engine::{
    Attribute, BattleController as B, Blackboard as Board, BlackboardValue as Value, Fp,
    InstanceId, Panel, PlayerSide,
};
use crate::entity::ATTRIBUTES;
use crate::parts::target::options::PROFESSIONS;
use crate::read::{
    Field, Log, Object, Result,
    Rule::{Data, Levels},
    every,
};
use std::{collections::BTreeSet, path::Path, sync::Arc};

pub(crate) const MODES: &[(&str, i32)] = &[
    ("DEFAULT", 0),
    ("ROGUELIKE", 1),
    ("MULTIPLAYER", 2),
    ("DANMAKU", 3),
    ("LEGION", 4),
    ("BOSSRUSH", 5),
    ("ACT_20_SIDE", 6),
    ("SANDBOX", 7),
    ("FUNLIVE", 8),
    ("ACT_27_SIDE", 9),
    ("STRIFE", 10),
    ("ACT_5_FUN", 11),
    ("RACING", 12),
    ("COOPERATE", 13),
    ("ROGUELIKE_DUEL", 14),
    ("AUTOCHESS", 15),
    ("GAME_CITY", 16),
    ("ACT_6_FUN", 17),
    ("ENEMY_DUEL", 18),
    ("HALF_IDLE", 19),
    ("ROGUELIKE_DEIFY", 20),
    ("ACT_7_FUN", 21),
    ("SANDBOX_V3", 22),
    ("SANDBOX_V3_BUILD", 23),
    ("FOOTBALL_CUP", 24),
    ("ARK_DEX", 25),
    ("ARK_DEX_CAPTURE", 26),
];

pub(crate) fn belongs(side: PlayerSide, bits: i32) -> bool {
    side == PlayerSide::Default
        || bits == 0
        || side != PlayerSide::Invalid && bits != 255 && bits & (1 << side as i32) != 0
}
fn words<'a>(b: &'a Board, k: &str) -> impl Iterator<Item = &'a str> {
    b.text(k)
        .into_iter()
        .flat_map(|s| s.split('|'))
        .filter(|s| !s.is_empty())
}
fn matches(b: &Board, k: &str, what: &str) -> bool {
    b.text(k).is_none() || words(b, k).any(|s| s == what)
}
fn mask(b: &Board, key: &str, names: &[(&str, i32)]) -> Option<i32> {
    let mut bits = 0;
    for name in b.text(key)?.split(['|', ',']) {
        bits |= names
            .iter()
            .find(|(k, _)| name.trim().eq_ignore_ascii_case(k))?
            .1;
    }
    Some(bits)
}
fn positions(b: &Board) -> Vec<Grid> {
    words(b, "location")
        .filter_map(|s| {
            let (row, col) = s.trim_matches(['(', ')']).split_once(',')?;
            Some(Grid {
                row: row.trim().parse().ok()?,
                col: col.trim().parse().ok()?,
            })
        })
        .collect()
}
#[derive(Clone)]
pub(crate) struct Selector {
    prof: i32,
    build: i32,
    players: i32,
    side: i32,
    height: i32,
    filters: Board,
    board: Board,
}
impl Selector {
    fn new(board: Board, prof: i32, build: i32) -> Self {
        let prof = prof & mask(&board, "profession", PROFESSIONS).unwrap_or(1023);
        let build = build
            & mask(
                &board,
                "buildable",
                &[("MELEE", 1), ("RANGED", 2), ("ALL", 3)],
            )
            .unwrap_or(3);
        let players = mask(
            &board,
            "player_side",
            &[
                ("DEFAULT", 1),
                ("SIDE_A", 2),
                ("SIDE_B", 4),
                ("SIDE_C", 8),
                ("SIDE_D", 16),
            ],
        )
        .unwrap_or(0);
        let side = mask(
            &board,
            "side",
            &[("ALLY", 1), ("ENEMY", 2), ("NEUTRAL", 4), ("ALL", 7)],
        )
        .unwrap_or(7);
        Self {
            prof,
            build,
            players,
            side,
            height: 3,
            filters: Board::default(),
            board,
        }
    }
    fn read(o: &mut Object<'_>) -> Result<Self> {
        let board = effects::board(o.get("blackboard")?)?;
        let mut nested = o
            .optional("selector")
            .filter(|f| !f.value.is_null())
            .map(|f| f.object())
            .transpose()?;
        let masks = nested.as_mut().unwrap_or(o);
        let mut number = |key, default| {
            masks
                .optional(key)
                .map(|f| f.int())
                .transpose()
                .map(|n| n.unwrap_or(default))
        };
        let mut out = Self::new(
            board,
            number("professionMask", 1023)?,
            number("buildableMask", 3)?,
        );
        if let Some(s) = nested.as_mut() {
            // 4524D6C: external selectors already have masks; legacy rows have only the two above.
            let bits = s
                .optional("playerSideMask")
                .map(|v| v.int())
                .transpose()?
                .unwrap_or(0);
            if out.board.text("player_side").is_none() {
                out.players = bits;
            }
            if let Some(side) = s.optional("sideType") {
                out.side &= side.int()?;
            }
            if let Some(h) = s.optional("heightTypeMask") {
                out.height = h.int()?;
            }
            if let Some(layers) = s.optional("mapLayerMask") {
                layers.require(layers.int()? == 0, Levels("require a single map layer"))?;
            }
        }
        // 4525894 appends to existing lists only with a string on the board, otherwise clears them.
        for (field, key) in [
            ("charIdFilter", "char"),
            ("charIdExcludeFilter", "char_exclude"),
            ("enemyIdFilter", "enemy"),
            ("enemyIdExcludeFilter", "enemy_exclude"),
            ("enemyLevelTypeFilter", "enemy_level_type"),
            ("enemyActionHiddenGroupFilter", "action_hidden_group"),
            ("skillIdFilter", "skill"),
            ("tileKeyFilter", "tile"),
            ("groupTagFilter", "tag"),
            ("filterTagFilter", "filter_tag"),
            ("filterTagExcludeFilter", "filter_tag_exclude"),
            ("subProfessionExcludeFilter", "sub_profession_exclude"),
            ("mapTagFilter", "filter_map_tag"),
        ] {
            let f = nested
                .as_mut()
                .and_then(|s| s.optional(field))
                .filter(|v| !v.value.is_null());
            let mut list = match f {
                Some(f) => every(f.items()?.map(|x| x.string()))?,
                None => vec![],
            };
            if let Some(text) = out.board.text(key) {
                list.push(text);
                out.filters.put(key, Value::String(list.join("|")));
            }
        }
        if let Some(s) = nested {
            s.close();
        }
        Ok(out)
    }
    fn tags(&self, tags: &[String]) -> bool {
        let b = &self.filters;
        (b.text("filter_tag").is_none()
            || words(b, "filter_tag").any(|s| tags.iter().any(|t| t == s)))
            && !words(b, "filter_tag_exclude").any(|s| tags.iter().any(|t| t == s))
    }
    fn card(&self, d: &CharacterData) -> bool {
        self.admits(&CharacterFilter::from(d))
    }
    fn admits(&self, d: &CharacterFilter<'_>) -> bool {
        let b = &self.filters;
        self.prof != 0
            && self.prof & d.prof == d.prof
            && self.build & d.build == d.build
            && matches(b, "char", d.name)
            && !words(b, "char_exclude").any(|s| s == d.name)
            && (b.text("tag").is_none() || words(b, "tag").any(|s| d.tags.iter().any(|t| t == s)))
            && belongs(d.side, self.players)
    }
    fn character(&self, d: &CharacterData) -> bool {
        self.verify(&CharacterFilter::from(d))
    }
    fn verify(&self, d: &CharacterFilter<'_>) -> bool {
        self.admits(d)
            && !words(&self.filters, "sub_profession_exclude").any(|s| s == d.sub)
            && self.tags(d.tags)
            && self
                .board
                .int("card_uid")
                .is_none_or(|n| n as u32 == d.card)
    }
    fn enemy(&self, key: &str, level: i32, tags: &[String], group: Option<&str>) -> bool {
        let b = &self.filters;
        matches(b, "enemy", key)
            && !words(b, "enemy_exclude").any(|s| s == key)
            && self.tags(tags)
            && matches(
                b,
                "enemy_level_type",
                match level {
                    1 => "ELITE",
                    2 => "BOSS",
                    _ => "NORMAL",
                },
            )
            && (b.text("action_hidden_group").is_none()
                || group.is_some_and(|s| !s.is_empty() && matches(b, "action_hidden_group", s)))
    }
    pub fn unit(&self, b: &B, id: InstanceId) -> bool {
        if self.side & i32::from(b.unit(id).side.bit()) == 0 {
            return false;
        }
        if b.is_enemy(id) {
            let e = b.enemy(id);
            self.enemy(
                &e.level_key,
                e.level_type,
                &e.tags,
                e.options.hidden_group.as_deref(),
            )
        } else {
            self.character(b.character_data(id))
                && (self.height == 0
                    || b.unit(id).dummy
                    || b.root_tile(id)
                        .is_none_or(|g| self.height & (1 << u8::from(b.map().highland(g))) != 0))
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Change {
    Add,
    Mul,
    Max,
    Assign,
}
fn apply(target: &mut Board, op: Change, by: &Board) {
    if op == Change::Assign {
        target.assign(by);
        return;
    }
    for (key, value) in by.entries() {
        if let (Value::Number(x), Some(n)) = (value, target.number(key)) {
            target.put(
                key,
                Value::Number(match op {
                    Change::Add => n + x,
                    Change::Mul => n * x,
                    Change::Max => n.max(*x),
                    Change::Assign => unreachable!(),
                }),
            );
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    OtherAdd,
    OtherSet,
    Exclude,
    Cost,
    Period,
    Cap,
    Life,
    AddLife,
    Limit,
    DeckLimit,
    Deploy,
    Taunt,
    Forbid,
    Hidden(bool),
    Replace,
    Env,
    Global(bool),
    Grant(Change),
    Script,
    Config,
    Level,
    Channel,
    Tile(Change),
    PlayerCards,
    PresetCards,
    Delete,
    Preset,
    Swap,
    Token,
    Attr(bool, Change),
    Grouped(bool),
    CostAdd,
    CostMul,
    RespawnAdd,
    RespawnMul,
    Block,
    BlockMax,
    ExcludeChar,
    Group,
    SkillCost(bool),
    SkillBoard(Change),
    SkillRange,
    AttackRange,
    Talent,
    Shared,
    TokenCount,
    Weight,
    Range,
    Immunity,
    LifeReduce,
    EnemySkill(Change),
    Cooldown,
    Init(bool),
    SpCost,
    SpAdd,
    SkillRadius,
    EnemyTalent(Change),
    Card(bool),
    SelectorOnly,
    Missing,
    Dynamic(bool),
    Shuffle,
    Random,
}
use Kind::*;
// Aliases share a factory. Priorities are slots 7 of the actual classes, not inferred from spelling.
#[test]
fn wiring_external_filters_are_not_written_into_the_effect_board() {
    let v = serde_json::json!({"selector":{"enemyIdFilter":["Q"],"enemyIdExcludeFilter":["Q"]},"blackboard":[{"key":"enemy","valueStr":"P"}]});
    let s = Log::load(|log| {
        Selector::read(&mut Field::root(log, Path::new("input.runes"), &v).object()?)
    })
    .unwrap();
    assert!(s.enemy("P", 0, &[], None));
    assert!(s.enemy("Q", 0, &[], None));
    assert!(!s.enemy("R", 0, &[], None));
    assert_eq!(s.board.text("enemy"), Some("P"));
}
#[test]
fn wiring_card_operator_and_level_enemy_use_distinct_filters() {
    use crate::stage::{Input, Member, Run, StoryState, prefab::shipped::LEVEL_INPUTS};
    let data = GameData::open(Path::new("data/gamedata")).unwrap();
    use serde_json::json;
    let input = Input {
        squad: vec![Member {
            character: "char_284_spot".into(),
            card: 1,
            phase: 0,
            level: 1,
            skill: -1,
            skill_level: 0,
            favor: 0,
            potential: 0,
            skin: None,
            module: None,
        }],
        operations: vec![],
    };
    let make = |prof, filter: serde_json::Value| {
        let rules =
            [json!({"key":"card_buff_with_verify","professionMask":prof,"blackboard":[filter]})];
        Run::load_with(
            &data,
            "main_00-01",
            &LEVEL_INPUTS,
            BattleInput {
                runes: &rules,
                ..BattleInput::replay(&input, &StoryState::cleared("main_00-01"))
            },
        )
        .unwrap()
    };
    for (prof, key, card, operator) in [
        (0, "card_uid", false, false),
        (1023, "card_uid", true, false),
        (1023, "value", true, true),
    ] {
        let run = make(prof, json!({"key":key,"value":999}));
        let row = run
            .stage
            .rules
            .list
            .iter()
            .find(|r| r.kind == Card(true))
            .unwrap();
        let d = &run.squad[0];
        assert_eq!(
            (row.selector.card(d), row.selector.character(d)),
            (card, operator)
        );
    }
    let run = make(1023, json!({"key":"enemy","valueStr":"Q"}));
    let s = &run
        .stage
        .rules
        .list
        .iter()
        .find(|r| r.kind == Card(true))
        .unwrap()
        .selector;
    assert!(s.enemy("Q", 2, &[], None));
    assert!(!s.enemy("enemy_1007_slime", 2, &[], None));
    assert!(belongs(PlayerSide::Default, 255));
    assert!(!belongs(PlayerSide::SideA, 255));
}
/// Rune.Verify 2E399B4 and 2E3A43C compare the ID of the operator, whatever the form.
#[test]
fn a_rune_of_an_operator_holds_for_each_form() {
    use crate::stage::{Input, Member, Run, StoryState, prefab::shipped::LEVEL_INPUTS};
    use serde_json::json;
    let data = GameData::open(Path::new("data/gamedata")).unwrap();
    let input = Input {
        squad: vec![Member {
            character: "char_1001_amiya2".into(),
            card: 1,
            phase: 0,
            level: 1,
            skill: -1,
            skill_level: 0,
            favor: 0,
            potential: 0,
            skin: None,
            module: None,
        }],
        operations: vec![],
    };
    let range = |id| {
        let runes = [json!({
            "key": "char_attack_range_assign", "professionMask": 1023,
            "blackboard": [{"key": "char", "valueStr": id}, {"key": "range_id", "valueStr": "3-1"}],
        })];
        let story = StoryState::cleared("main_00-01");
        let input = BattleInput {
            runes: &runes,
            ..BattleInput::replay(&input, &story)
        };
        let run = Run::load_with(&data, "main_00-01", &LEVEL_INPUTS, input).unwrap();
        run.squad[0].base_range.clone()
    };
    assert_eq!(range("char_002_amiya").as_deref(), Some("3-1"));
    assert_eq!(range("char_1001_amiya2").as_deref(), Some("1-1"));
}
#[test]
fn rune_inputs_preserve_priority_keys_and_round_after_each_group() {
    let keys = RUNES.iter().map(|r| r.0).collect::<BTreeSet<_>>();
    assert_eq!(keys.len(), 102);
    assert_eq!(keys.len(), RUNES.len());
    assert_eq!(
        [1, 2, 3, 4].map(|group| final_difficulty(8, group)),
        [4, 1, 8, 2]
    );
    assert!(belongs(PlayerSide::Default, 4));
    assert!(!belongs(PlayerSide::SideA, 4));
    let mut before = Board::default();
    let mut change = Board::default();
    before.put("max_hp", Value::Number(1.2));
    change.put("max_hp", Value::Number(0.2));
    apply(&mut before, Change::Add, &change);
    assert_eq!(before.number("max_hp").unwrap().to_bits(), 0x3fb33334);
    // Two 50% groups: 3 -> 4 (ties even) -> 6. One final write would give 7.
    let mut panel = super::squad::panel(super::parameters::constructed());
    panel.set(Attribute::MaxHp, Fp::from(3));
    let mut groups = Vec::new();
    for key in ["a", "b"] {
        change.put("max_hp", Value::Number(0.5));
        change.put("group", Value::String(key.into()));
        accumulate(&mut groups, &change);
    }
    finish_groups(&mut panel, groups);
    assert_eq!(panel.int(Attribute::MaxHp), 6);
}
const RUNES: &[(&str, Kind, i32)] = &[
    ("add_other_rune_blackb", OtherAdd, 499),
    ("assign_other_rune_blackb", OtherSet, 502),
    ("exclude_other_rune", Exclude, 500),
    ("cbuff_initial_cost", Cost, 500),
    ("global_initial_cost_add", Cost, 500),
    ("cbuff_cost_recovery", Period, 500),
    ("global_cost_recovery_mul", Period, 500),
    ("cbuff_max_cost", Cap, 500),
    ("gbuff_lifepoint", Life, 500),
    ("global_lifepoint", Life, 500),
    ("global_lifepoint_add", AddLife, 500),
    ("gbuff_placable_char_num", Limit, 500),
    ("global_placable_char_num_add", Limit, 500),
    ("global_deck_placeable_char_num_add", DeckLimit, 500),
    ("global_deploy_cost_post_delta", Deploy, 500),
    ("global_enemy_taunt_level_pow", Taunt, 500),
    ("global_forbid_location", Forbid, 500),
    ("level_hidden_group_enable", Hidden(true), 500),
    ("level_hidden_group_disable", Hidden(false), 500),
    ("level_enemy_replace", Replace, 500),
    ("env_system_new", Env, 500),
    ("env_gbuff_new", Global(false), 500),
    ("env_gbuff_new_with_verify", Global(true), 500),
    ("env_gbuff_add", Grant(Change::Add), 500),
    (
        "env_gbuff_add_with_higher_priority",
        Grant(Change::Add),
        501,
    ),
    ("env_gbuff_mul", Grant(Change::Mul), 501),
    ("env_level_script_new", Script, 500),
    ("level_config_balckboard_add", Config, 500),
    ("level_global_blackboard_assign", Level, 500),
    ("assign_global_blackboard", Channel, 500),
    ("map_tile_blackb_add", Tile(Change::Add), 500),
    ("map_tile_blackb_mul", Tile(Change::Mul), 501),
    ("map_tile_blackb_assign", Tile(Change::Assign), 500),
    ("level_deck_cards_enable", PlayerCards, 500),
    ("level_predefines_cards_enable", PresetCards, 500),
    ("level_input_card_delete", Delete, 500),
    ("level_predefines_enable", Preset, 500),
    ("level_predefines_skill_replace", Swap, 500),
    ("insert_token_card", Token, 500),
    ("cbuff_attribute", Attr(false, Change::Mul), 501),
    ("char_attribute_mul", Attr(false, Change::Mul), 501),
    ("char_attribute_add", Attr(false, Change::Add), 500),
    ("char_attribute_additive_mul", Grouped(false), 500),
    ("ebuff_attribute", Attr(true, Change::Mul), 501),
    ("enemy_attribute_mul", Attr(true, Change::Mul), 501),
    ("enemy_attribute_add", Attr(true, Change::Add), 500),
    ("enemy_attribute_additive_mul", Grouped(true), 500),
    ("cbuff_char_cost", CostMul, 501),
    ("char_cost_mul", CostMul, 501),
    ("char_cost_add", CostAdd, 500),
    ("char_respawntime_add", RespawnAdd, 500),
    ("char_respawntime_mul", RespawnMul, 501),
    ("cbuff_respawn_time", RespawnMul, 501),
    ("char_blockcnt_add", Block, 500),
    ("char_blockcnt_max", BlockMax, 500),
    ("cbuff_excluded", ExcludeChar, 500),
    ("char_exclude", ExcludeChar, 500),
    ("char_group_tag_add", Group, 500),
    ("cbuff_skill_cd", SkillCost(true), 501),
    ("char_skill_cd_mul", SkillCost(true), 501),
    ("char_skill_cd_add", SkillCost(false), 500),
    ("char_skill_blackb_add", SkillBoard(Change::Add), 500),
    ("char_skill_blackb_mul", SkillBoard(Change::Mul), 500),
    ("char_skill_range_assign", SkillRange, 500),
    ("char_attack_range_assign", AttackRange, 500),
    ("char_talent_blackb_assign", Talent, 500),
    ("char_shared_blackboard_assign", Shared, 500),
    ("cbuff_token_initial_cnt", TokenCount, 500),
    ("global_token_cnt_add", TokenCount, 500),
    ("ebuff_weight", Weight, 500),
    ("enemy_weight_add", Weight, 500),
    ("ebuff_attack_radius", Range, 501),
    ("enemy_attackradius_mul", Range, 501),
    ("enemy_abnormal_immune", Immunity, 500),
    ("enemy_life_reduce_add", LifeReduce, 502),
    ("ebuff_skill_blackb_add", EnemySkill(Change::Add), 500),
    ("enemy_skill_blackb_add", EnemySkill(Change::Add), 500),
    ("ebuff_skill_blackb_mul", EnemySkill(Change::Mul), 501),
    ("enemy_skill_blackb_mul", EnemySkill(Change::Mul), 501),
    ("ebuff_skill_cd", Cooldown, 501),
    ("enemy_skill_cd_mul", Cooldown, 501),
    ("enemy_skill_init_cd_add", Init(false), 500),
    ("enemy_skill_init_cd_mul", Init(true), 501),
    ("enemy_skill_sp_cost_add", SpCost, 501),
    ("enemy_skill_sp_max_init_add", SpAdd, 501),
    ("ebuff_skill_radius", SkillRadius, 501),
    ("enemy_skill_radius_mul", SkillRadius, 501),
    ("ebuff_talent_blackb_add", EnemyTalent(Change::Add), 500),
    ("enemy_talent_blackb_add", EnemyTalent(Change::Add), 500),
    ("ebuff_talent_blackb_mul", EnemyTalent(Change::Mul), 501),
    ("enemy_talent_blackb_mul", EnemyTalent(Change::Mul), 501),
    ("enemy_talent_blackb_max", EnemyTalent(Change::Max), 502),
    ("global_squad_num_limit", SelectorOnly, 500),
    ("global_squad_num_modify", SelectorOnly, 500),
    ("global_log_info", SelectorOnly, 500),
    ("char_dynamic_ability_new", Dynamic(false), 500),
    ("enemy_dynamic_ability_new", Dynamic(true), 500),
    ("card_buff_by_profession", Card(false), 500),
    ("card_buff_with_verify", Card(true), 500),
    ("enemy_skin_add", Missing, 500),
    ("level_predefine_tokens_random_spawn_on_tile", Random, 500),
    ("level_shuffle_deck_cost", Shuffle, 500),
];
#[derive(Clone)]
struct Rune {
    kind: Kind,
    priority: i32,
    selector: Selector,
    valid: bool,
}
#[derive(Clone, Default)]
pub(crate) struct Rules {
    list: Vec<Rune>,
    pub tags: Vec<String>,
    pub game_tag: Option<String>,
    pub config: Board,
    pub max_play_time: f32,
    pub initial: i32,
    pub cap: i32,
    pub ceiling: i32,
    pub limit: i32,
    pub period: f32,
    pub deploy_delta: i32,
    pub deploy_min: i32,
    pub taunt: i32,
    pub training: bool,
    pub hard: bool,
    pub selectable: bool,
    pub skills: bool,
    pub difficulty: u8,
    pub replay: bool,
    pub boards: [Board; 7],
    pub forbidden: Vec<Grid>,
    pub enabled: BTreeSet<Arc<str>>,
    pub disabled: BTreeSet<Arc<str>>,
    pub extra_scripts: Vec<String>,
}
fn store(p: &mut Panel, a: Attribute, n: Fp) {
    p.set(a, Fp::from_float(write(a as usize, a.clamp(n).as_float())))
}
fn attributes(p: &mut Panel, op: Change, b: &Board) {
    for row in ATTRIBUTES {
        if let Some(n) = b.number(row.name) {
            let a = row.attribute;
            let n = Fp::from_float(n);
            store(
                p,
                a,
                if op == Change::Add {
                    p.get(a) + n
                } else {
                    p.get(a) * n
                },
            );
        }
    }
}
type Groups = Vec<(String, Vec<(Attribute, Fp)>)>;
fn accumulate(groups: &mut Groups, b: &Board) {
    let key = b.text("group").unwrap_or("@DEFAULT_GROUP");
    let pos = groups
        .iter()
        .position(|(k, _)| k == key)
        .unwrap_or_else(|| {
            groups.push((key.into(), vec![]));
            groups.len() - 1
        });
    let group = &mut groups[pos].1;
    for row in ATTRIBUTES {
        if let Some(n) = b.number(row.name) {
            let by = Fp::from_float(n);
            if let Some((_, v)) = group.iter_mut().find(|(a, _)| *a == row.attribute) {
                *v = *v + by;
            } else {
                group.push((row.attribute, Fp::from(1) + by));
            }
        }
    }
}
fn finish_groups(panel: &mut Panel, groups: Groups) {
    for (_, fields) in groups {
        for (a, mul) in fields {
            store(panel, a, panel.get(a) * mul);
        }
    }
}
fn final_difficulty(d: u8, group: i32) -> u8 {
    if d == 2 {
        return 2;
    }
    match group {
        1 => 4,
        2 => 1,
        4 => 2,
        _ => d,
    }
}
pub(super) struct CharacterFilter<'a> {
    pub name: &'a str,
    pub card: u32,
    pub prof: i32,
    pub build: i32,
    pub tags: &'a [String],
    pub sub: &'a str,
    pub side: PlayerSide,
}
impl<'a> From<&'a CharacterData> for CharacterFilter<'a> {
    fn from(d: &'a CharacterData) -> Self {
        Self {
            name: &d.member.character,
            card: d.member.card,
            prof: d.profession,
            build: d.deployment.buildable,
            tags: &d.tags,
            sub: &d.sub_profession,
            side: d.side,
        }
    }
}
impl Rules {
    pub(crate) fn preprocess_placed(&self) -> bool {
        self.list.iter().any(|r| {
            matches!(
                r.kind,
                Attr(false, _)
                    | Grouped(false)
                    | CostAdd
                    | CostMul
                    | RespawnAdd
                    | RespawnMul
                    | Block
                    | BlockMax
                    | ExcludeChar
                    | Group
                    | SkillCost(_)
                    | SkillBoard(_)
                    | SkillRange
                    | AttackRange
                    | Talent
                    | Shared
                    | TokenCount
                    | Dynamic(false)
            )
        })
    }
    pub(crate) fn randomize_tokens(&self, b: &mut B) {
        for r in self.list.iter().filter(|r| r.kind == Random) {
            let bb = &r.selector.board;
            if bb.text("tile").is_none() || bb.text("token_key").is_none() {
                continue;
            }
            let tiles: Vec<_> = b
                .all_tiles()
                .filter(|&g| matches(bb, "tile", &b.tile(g).key))
                .collect();
            let weights: Vec<_> = tiles
                .iter()
                .map(|&g| b.tile(g).board.int("value").unwrap_or(1) as f32)
                .collect();
            let order = b.random_imp().sort_by_weight(&weights);
            let squad = &mut std::sync::Arc::make_mut(&mut b.running_game().run).squad;
            for i in 0..squad.len() {
                if !squad[i].is_token()
                    || squad[i].placed.is_none()
                    || !matches(bb, "token_key", &squad[i].member.character)
                {
                    continue;
                }
                if let Some(tile) = order.iter().map(|&j| tiles[j]).find(|g| {
                    !squad.iter().enumerate().any(|(j, d)| {
                        i != j && d.is_token() && d.placed.as_ref().is_some_and(|p| p.tile == *g)
                    })
                }) {
                    squad[i].placed.as_mut().unwrap().tile = tile;
                }
            }
        }
    }
    pub(super) fn load(
        &mut self,
        level: &mut Object<'_>,
        input: &BattleInput<'_>,
        mode: &dyn crate::engine::GameMode,
    ) -> Result<()> {
        self.game_tag = input.game_tag.map(str::to_owned);
        self.difficulty = final_difficulty(input.difficulty, input.diff_group);
        self.replay = input.auto_replay;
        if !matches!(input.difficulty, 0 | 1 | 2 | 4 | 8) {
            return Err(level.reject("difficulty", Data("require difficulty 0,1,2,4 or 8")));
        }
        if let Some(tags) = level.field.value["mapData"]["tags"].as_array() {
            self.tags = tags
                .iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect();
        }
        let f = level.get("runes");
        if let Some(optional) = level
            .optional("optionalRunes")
            .filter(|f| !f.value.is_null())
        {
            for (_, series) in optional.members()? {
                for item in series.items()? {
                    item.dict()?;
                }
            }
        }
        let mut external = input.runes.to_vec();
        mode.preprocess_rune_input(&mut external);
        let f = f?;
        let mut items = Vec::new();
        for (name, values) in [
            ("runes", external.as_slice()),
            ("crisis_v2", input.crisis_v2),
        ] {
            for (i, v) in values.iter().enumerate() {
                items.push((
                    Field {
                        path: format!("input.{name}[{i}]"),
                        ..Field::root(f.log, f.file, v)
                    },
                    false,
                ));
            }
        }
        if !f.value.is_null() {
            items.extend(f.indexed()?.map(|v| (v, true)));
        }
        let rows = every(items.into_iter().map(|(f, legacy)| {
            let mut o = f.object()?;
            let bits = o
                .optional("difficultyMask")
                .map(|v| v.int())
                .transpose()?
                .unwrap_or(15);
            if legacy && i32::from(self.difficulty) & !bits != 0 {
                return Ok(None);
            }
            let key = o.get("key")?;
            let k = key.string()?.to_lowercase();
            let Some(&(_, kind, priority)) = RUNES.iter().find(|v| v.0 == k) else {
                return Ok(None);
            };
            let selector = Selector::read(&mut o)?;
            let board = &selector.board;
            o.close();
            if selector.filters.text("filter_map_tag").is_some()
                && !words(&selector.filters, "filter_map_tag")
                    .any(|tag| self.tags.iter().any(|v| v == tag))
            {
                return Ok(None);
            }
            if kind == Shuffle {
                return Err(key.reject(Levels(
                    "level_shuffle_deck_cost requires UnityEngine.Random",
                )));
            }
            if kind == Missing {
                return Err(
                    key.unregistered(&format!("{k}:{}", board.text("key").unwrap_or_default()))
                );
            }
            Ok(Some(Rune {
                kind,
                priority,
                selector,
                valid: true,
            }))
        }))?;
        for r in rows.into_iter().flatten() {
            let i = self.list.partition_point(|s| s.priority < r.priority);
            self.list.insert(i, r);
        }
        for i in (0..self.list.len()).rev() {
            let r = self.list[i].clone();
            if !r.valid || !matches!(r.kind, OtherAdd | OtherSet | Exclude) {
                continue;
            }
            let b = &r.selector.board;
            for (j, target) in self.list.iter_mut().enumerate() {
                if i == j {
                    continue;
                }
                let other = &mut target.selector.board;
                let Some(alias) = other.text("rune_alias") else {
                    continue;
                };
                if r.kind == Exclude {
                    if words(b, "key").any(|k| k == alias) {
                        target.valid = false;
                    }
                    continue;
                }
                if b.text("rune_alias") != Some(alias) {
                    continue;
                }
                if r.kind == OtherAdd {
                    apply(other, Change::Add, b)
                } else {
                    other.assign(b);
                    if b.truth("write_rune_profession") == Some(true) {
                        other.put("rune_profession", Value::Number(r.selector.prof as f32));
                    }
                }
            }
        }
        self.list.retain(|r| r.valid);
        mode.preprocess_rune_data(self);
        Ok(())
    }
    pub(super) fn apply(
        &mut self,
        log: &Log,
        file: &Path,
        data: &GameData,
        p: &PrefabData,
        level: &mut Object<'_>,
        life: &mut i32,
    ) -> Result<Effects> {
        let mut effects = Effects::default();
        let mut globals = vec![];
        if let Some(g) = level.optional("globalBuffs").filter(|f| !f.value.is_null()) {
            globals = every(g.indexed()?.map(effects::Input::read))?;
        }
        let mut env = BTreeSet::new();
        self.ceiling = self.cap;
        for r in &self.list {
            let b = &r.selector.board;
            let supplied = b.int("value");
            let value = supplied.unwrap_or(0);
            let key = b.text("key").unwrap_or("");
            match r.kind {
                Dynamic(_) if !key.is_empty() => {
                    p.dynamic_record(log, key)?;
                }
                Cost => self.initial = self.initial.wrapping_add(b.int("cost").unwrap_or(value)),
                Period => self.period *= b.number("scale").unwrap_or(1.),
                Cap => {
                    if let (Some(cap), Some(ceil)) = (b.int("max_cost"), b.int("max_cost_ceil")) {
                        self.cap = cap;
                        self.ceiling = ceil;
                    }
                }
                Life => {
                    if let Some(n) = b.int("value") {
                        *life = n
                    }
                }
                AddLife => *life = life.wrapping_add(value),
                Limit => self.limit = self.limit.wrapping_add(value),
                Deploy => {
                    self.deploy_delta = supplied.unwrap_or(self.deploy_delta);
                    self.deploy_min = b.int("min_cost").unwrap_or(self.deploy_min);
                }
                Taunt => self.taunt = value,
                Forbid => self.forbidden.extend(positions(b)),
                Hidden(on) => {
                    for tag in key.split('|').filter(|k| !k.is_empty()) {
                        if on {
                            self.enabled.insert(tag.into());
                        } else {
                            self.disabled.insert(tag.into());
                        }
                    }
                }
                Env if !key.is_empty() => {
                    if !env.insert(key) {
                        log.refuse(
                            file,
                            format!("env_system_new.{key}"),
                            Data("require distinct environment ids before starting"),
                        );
                    } else {
                        effects
                            .switches
                            .push(effects::Switch::Environment(effects.env.len()));
                        let _ = effects.environment(log, data, p, key, b.clone());
                    }
                }
                Global(check) if !key.is_empty() => {
                    effects
                        .switches
                        .push(effects::Switch::Global(globals.len()));
                    globals.push(effects::Input {
                        key: key.into(),
                        board: Some(b.clone()),
                        profession: b
                            .truth("pass_profession_mask_flag")
                            .unwrap_or(false)
                            .then_some(r.selector.prof),
                        players: if check { 0 } else { r.selector.players },
                        selector: check.then(|| r.selector.clone()),
                    });
                }
                Grant(op) => {
                    for g in globals.iter_mut().filter(|g| g.key == key) {
                        if let Some(board) = &mut g.board {
                            apply(board, op, b)
                        }
                    }
                }
                Script => {
                    if let Some(k) = b.text("level_script_id") {
                        self.extra_scripts.push(k.into())
                    }
                }
                Config => {
                    for (k, v) in b.entries() {
                        let v = match v {
                            Value::Number(n) => {
                                Value::Number(n + self.config.number(k).unwrap_or_default())
                            }
                            v => v.clone(),
                        };
                        self.config.put(k, v);
                    }
                }
                Level => self.boards[2].assign(b),
                Channel => {
                    if let Some(value) = b.text("value") {
                        let channel = b
                            .text("channel_blackboard")
                            .and_then(|k| {
                                crate::parts::node::level::CHANNELS
                                    .iter()
                                    .find(|(n, _)| n.eq_ignore_ascii_case(k))
                            })
                            .map_or(2, |x| x.1);
                        if channel < 7 {
                            self.boards[channel].put(key, Value::String(value.into()))
                        }
                    }
                }
                _ => {}
            }
        }
        for g in globals {
            let _ = effects.load(log, data, p, g);
        }
        if self.cap < 0 || self.ceiling < 0 || !crate::parts::buff::in_range(self.period) {
            return Err(level.reject(
                "options",
                Data("require nonnegative cost limits and a finite FP period"),
            ));
        }
        Ok(effects)
    }
    /// 2E41144 / 2E413BC: the profession-only variant never verifies identity or buildability.
    pub(crate) fn card_boards(&self, d: &CharacterData) -> Vec<Board> {
        self.list
            .iter()
            .filter(|r| match r.kind {
                Card(true) => r.selector.card(d),
                Card(false) => r.selector.prof & d.profession == d.profession,
                _ => false,
            })
            .map(|r| r.selector.board.clone())
            .collect()
    }
    pub(super) fn player_cards(&self, side: PlayerSide) -> bool {
        !self
            .list
            .iter()
            .any(|r| r.kind == Delete && belongs(side, r.selector.players))
    }
    /// DeckData.initCharacterLimitUp (2E5235C) is a per-deck offset, not a level option.
    pub(crate) fn deck_limit(&self, side: PlayerSide) -> i32 {
        self.list
            .iter()
            .filter(|r| r.kind == DeckLimit && belongs(side, r.selector.players))
            .filter_map(|r| r.selector.board.int("value"))
            .fold(0, i32::wrapping_add)
    }
    pub(super) fn extra_tokens(&self) -> impl Iterator<Item = (&str, &Board)> {
        self.list
            .iter()
            .filter(|r| r.kind == Token)
            .filter_map(|r| Some((r.selector.board.text("token_key")?, &r.selector.board)))
    }
    pub(super) fn preset(
        &self,
        alias: &str,
        name: &str,
        instance: bool,
        token_skills: Option<usize>,
        hidden: &mut bool,
        skill: &mut i32,
    ) {
        for r in &self.list {
            let b = &r.selector.board;
            match r.kind {
                Preset if instance => {
                    if let Some(on) = b.truth(alias) {
                        *hidden = !on
                    }
                }
                PresetCards if !instance => {
                    if let Some(on) = b.truth(alias) {
                        *hidden = !on
                    }
                }
                Swap if token_skills.is_some() => {
                    let key = b.text("key").filter(|s| !s.is_empty());
                    let id = b.text("char").filter(|s| !s.is_empty());
                    let hit = if instance {
                        key == Some(alias) || id == Some(name)
                    } else {
                        key.is_none_or(|v| v == alias) && id.is_none_or(|v| v == name)
                    };
                    if let Some(n) = b
                        .int("skill")
                        .filter(|&n| hit && token_skills.is_some_and(|cnt| (n as usize) < cnt))
                    {
                        *skill = n;
                    }
                }
                _ => {}
            }
        }
    }
    pub(super) fn params(&self, d: &CharacterFilter<'_>, params: &mut MemberParameters) {
        for r in &self.list {
            let b = &r.selector.board;
            if r.selector.side & 1 == 0 || !r.selector.verify(d) {
                continue;
            }
            if let Some(s) = &mut params.skill {
                match r.kind {
                    SkillBoard(op) => apply(&mut s.board.blackboard, op, b),
                    SkillRange if b.text("char").is_some_and(|s| !s.is_empty()) => {
                        if let Some(id) = b.text("range_id") {
                            s.range_id = Some(id.into());
                        }
                    }
                    SkillCost(mul) => {
                        let n = s.sp.cost as f32;
                        s.sp.cost = if mul {
                            n * b.number("scale").unwrap_or(1.)
                        } else {
                            n + b.number("value").unwrap_or(0.)
                        }
                        .round_ties_even() as i32;
                    }
                    _ => {}
                }
            }
            if r.kind == Talent {
                for t in &mut params.talents {
                    if b.text("talent_key").is_some()
                        && t.prefab_key.as_deref() == b.text("talent_key")
                    {
                        apply(&mut t.board.blackboard, Change::Assign, b)
                    }
                }
            }
        }
    }
    pub(super) fn attack_range(&self, d: &CharacterFilter<'_>) -> Option<&str> {
        self.list
            .iter()
            .filter(|r| {
                r.kind == AttackRange
                    && r.selector.side & 1 != 0
                    && r.selector.verify(d)
                    && r.selector.board.text("char").is_some_and(|s| !s.is_empty())
            })
            .filter_map(|r| r.selector.board.text("range_id"))
            .next_back()
    }
    pub(super) fn character(&self, d: &mut CharacterData) {
        let mut groups = Vec::new();
        for r in &self.list {
            let b = &r.selector.board;
            if r.kind == PlayerCards && !d.preset && belongs(d.side, r.selector.players) {
                d.hidden = !b.truth(&d.alias).unwrap_or(false);
            }
            if !r.selector.character(d) || r.selector.side & 1 == 0 {
                continue;
            }
            let n = b.number("value").unwrap_or_default();
            let scale = b.number("scale").unwrap_or(1.);
            let p = &mut d.panel;
            match r.kind {
                Attr(false, op) => attributes(p, op, b),
                Grouped(false) => accumulate(&mut groups, b),
                CostAdd | CostMul | RespawnAdd | RespawnMul | Block | BlockMax => {
                    let a = match r.kind {
                        CostAdd | CostMul => Attribute::Cost,
                        RespawnAdd | RespawnMul => Attribute::RespawnTime,
                        _ => Attribute::BlockCnt,
                    };
                    let old = p.get(a).as_float();
                    let result = match r.kind {
                        CostMul | RespawnMul => old * scale,
                        BlockMax => old.min(n),
                        _ => old + n,
                    };
                    let rounded = result.round_ties_even();
                    p.set(
                        a,
                        Fp::from_float(match a {
                            Attribute::Cost => rounded.clamp(0., self.ceiling as f32),
                            Attribute::BlockCnt => rounded.max(0.),
                            _ => rounded,
                        }),
                    );
                }
                TokenCount => {
                    if let Some(t) = &mut d.token {
                        t.initial = t.initial.wrapping_add(b.int("value").unwrap_or(0))
                    }
                }
                ExcludeChar if !d.preset || b.truth("include_predefined") == Some(true) => {
                    d.excluded = true
                }
                Group => {
                    if let Some(tag) = b
                        .text("extra_tag")
                        .filter(|tag| !d.tags.iter().any(|t| t == *tag))
                    {
                        d.tags.push(tag.into());
                    }
                }
                Shared => d.shared.assign(b),
                _ => {}
            }
        }
        finish_groups(&mut d.panel, groups);
    }
    pub(super) fn dynamic_inputs(&self) -> impl Iterator<Item = (&str, &Board)> {
        self.list
            .iter()
            .filter(|r| matches!(r.kind, Dynamic(_)))
            .filter_map(|r| {
                let board = &r.selector.board;
                Some((board.text("key").filter(|k| !k.is_empty())?, board))
            })
    }

    pub(super) fn dynamic_boards<'a>(
        &'a self,
        unit: std::result::Result<&CharacterData, &EnemyEntry>,
    ) -> Vec<&'a Board> {
        self.list
            .iter()
            .filter(|r| {
                r.kind == Dynamic(unit.is_err())
                    && r.selector.board.text("key").is_some_and(|k| !k.is_empty())
                    && match unit {
                        Ok(d) => r.selector.side & 1 != 0 && r.selector.character(d),
                        Err(e) => {
                            r.selector.side & 2 != 0
                                && r.selector.enemy(
                                    &e.level_key,
                                    e.data.level_type,
                                    &e.data.tags,
                                    None,
                                )
                        }
                    }
            })
            .map(|r| &r.selector.board)
            .collect()
    }
    pub(super) fn enemy(&self, entry: &mut EnemyEntry) {
        if self.list.is_empty() {
            return;
        }
        let data = Arc::make_mut(&mut entry.data);
        let mut panel = super::squad::panel(data.attributes);
        let mut groups = vec![];
        for r in &self.list {
            if !r
                .selector
                .enemy(&entry.level_key, data.level_type, &data.tags, None)
                || r.selector.side & 2 == 0
            {
                continue;
            }
            let b = &r.selector.board;
            let scale = b.number("scale").unwrap_or(1.);
            let range = b.number("range_scale").unwrap_or(scale);
            match r.kind {
                Attr(true, op) => attributes(&mut panel, op, b),
                Grouped(true) => accumulate(&mut groups, b),
                Weight => panel.set(
                    Attribute::MassLevel,
                    panel.get(Attribute::MassLevel) + Fp::from(b.int("value").unwrap_or(0)),
                ),
                Range => data.range_radius *= range,
                LifeReduce => {
                    data.life_reduction = data
                        .life_reduction
                        .wrapping_add(b.int("life_point").unwrap_or(0))
                }
                EnemyTalent(op) => apply(&mut data.parameters.talent.blackboard, op, b),
                Immunity => {
                    for row in crate::entity::FLAGS.iter() {
                        if let Some(on) = b.truth(row.name) {
                            let bit = row.flag.bit();
                            if on {
                                data.immunities.immunes |= bit
                            } else {
                                data.immunities.immunes &= !bit
                            }
                        }
                    }
                    for (idx, (key, _)) in crate::entity::COMBOS.iter().enumerate() {
                        if let Some(on) = b.truth(key) {
                            if on {
                                data.immunities.combo_immunes |= 1 << idx
                            } else {
                                data.immunities.combo_immunes &= !(1 << idx)
                            }
                        }
                    }
                }
                SpAdd => {
                    let cost = b.int("max_sp").unwrap_or(0);
                    let init = b.int("init_sp").unwrap_or(0);
                    if cost != 0 || init != 0 {
                        // ESpData defaults to increment 1 (4435780); CreateFrom gives one charge (452BF58).
                        let sp = data.sp.get_or_insert(SpData {
                            sp_type: 0,
                            max_charge_time: 1,
                            cost: 0,
                            initial: 0,
                            increment: 1.,
                        });
                        sp.cost = sp.cost.wrapping_add(cost);
                        sp.initial = sp.initial.wrapping_add(init);
                    }
                }
                EnemySkill(_) | Cooldown | Init(_) | SpCost | SkillRadius => {
                    for s in &mut data.parameters.skills {
                        if !matches(&r.selector.filters, "skill", &s.prefab_key) {
                            continue;
                        }
                        match r.kind {
                            Cooldown => s.cooldown *= scale,
                            Init(true) => s.init_cooldown *= scale,
                            Init(false) => s.init_cooldown += b.number("value").unwrap_or(0.),
                            SpCost => {
                                s.sp_cost = s.sp_cost.wrapping_add(b.int("value").unwrap_or(0))
                            }
                            EnemySkill(op) => {
                                if let Some(board) = &mut s.board {
                                    apply(&mut board.blackboard, op, b)
                                }
                            }
                            SkillRadius => {
                                if let Some(board) = &mut s.board {
                                    let n = board.blackboard.number("range_radius").unwrap_or(1.);
                                    board
                                        .blackboard
                                        .put("range_radius", Value::Number(n * range));
                                }
                            }
                            _ => unreachable!(),
                        }
                    }
                }
                _ => {}
            }
        }
        finish_groups(&mut panel, groups);
        for row in ATTRIBUTES {
            let slot = row.attribute as usize;
            data.attributes[slot] = panel.get(row.attribute).as_float();
        }
    }
    pub(super) fn map(&self, map: &mut TileMap, waves: &mut [Wave]) {
        for r in &self.list {
            let b = &r.selector.board;
            match r.kind {
                Replace => {
                    if let (Some(old), Some(new)) = (b.text("key"), b.text("value")) {
                        for a in waves
                            .iter_mut()
                            .flat_map(|w| &mut w.fragments)
                            .flat_map(|f| &mut f.actions)
                        {
                            if matches!(a.action_type, 0 | 5) && a.key.as_deref() == Some(old) {
                                a.key = Some(new.into())
                            }
                        }
                    }
                }
                Tile(op) => {
                    let selected = positions(b);
                    for row in 0..map.height as i32 {
                        for col in 0..map.width as i32 {
                            let g = Grid { row, col };
                            let t = map.tile_mut(g);
                            if (selected.is_empty() || selected.contains(&g))
                                && matches(&r.selector.filters, "tile", &t.key)
                            {
                                apply(&mut t.board, op, b);
                                t.blockable = t.board.truth("tile_blockable");
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
}
