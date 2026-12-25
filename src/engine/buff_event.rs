use super::context::Layer;

/// What the method of the container does that brings an event (BuffContainer.On…, the common body at
/// 27614C8), beside the walk itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    /// _CheckBuffsActionValid 275C270 comes first: without a buff that acts and has nodes there is no
    /// walk.
    pub asks: bool,
    /// The walk passes over a buff that has ended or does not act.
    pub filters: bool,
    pub sweeps: Sweeps,
}

/// Whether _CheckFinishedBuffs 274D7E4 comes after the walk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sweeps {
    Always,
    /// Only after a walk.
    Heard,
    Never,
}

/// The buff itself runs its nodes, whatever its state. No container walks or asks.
const OWN: Entry = Entry {
    asks: false,
    filters: false,
    sweeps: Sweeps::Never,
};
const ALWAYS: Entry = Entry {
    asks: true,
    filters: true,
    sweeps: Sweeps::Always,
};
const HEARD: Entry = Entry {
    sweeps: Sweeps::Heard,
    ..ALWAYS
};
const NEVER: Entry = Entry {
    sweeps: Sweeps::Never,
    ..ALWAYS
};
/// OnOwnerPostBorn, OnOwnerFinish, OnOwnerReborn, OnOwnerDying and OnGameOver.
const UNASKED: Entry = Entry {
    asks: false,
    filters: false,
    sweeps: Sweeps::Always,
};
/// OnOwnerBeforeDead.
const UNFILTERED: Entry = Entry {
    asks: true,
    filters: false,
    sweeps: Sweeps::Never,
};

/// The target while a list runs (`setMeAsTarget` of 2749A8C).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Aims {
    Owner,
    /// Whoever is the target already.
    Pushed,
}

/// A field of the context that an event brings with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    Target,
    Ability,
    Modifier,
    Projectile,
    Tile,
    MainTarget,
    AtkInfo,
    MainBuff,
}

impl Field {
    /// Sets it as the raiser has `given` it.
    pub fn push(self, top: &mut Layer, given: &Layer) {
        match self {
            Self::Target => top.target = given.target,
            Self::Ability => top.ability = given.ability,
            Self::Modifier => top.modifier = given.modifier,
            Self::Projectile => top.projectile = given.projectile,
            Self::Tile => top.tile = given.tile,
            Self::MainTarget => top.main_target = given.main_target,
            Self::AtkInfo => top.atk_info = given.atk_info,
            Self::MainBuff => top.main_buff = given.main_buff,
        }
    }
}

/// What the raiser takes back from the snapshot after each buff.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Returns {
    Nothing,
    Modifier,
    AtkInfo,
}

/// One event of Buff.Event (cs 289309).
#[derive(Debug)]
pub(crate) struct EventRow {
    pub event: BuffEvent,
    /// Its name in the data.
    pub name: &'static str,
    pub entry: Entry,
    pub aims: Aims,
    pub pushes: &'static [Field],
    /// How deep a buff runs its nodes for this event within themselves (274B2E8), or 0 without a limit.
    pub limit: usize,
    pub returns: Returns,
    /// Who still has to bring the step that raises it as native does: a task of
    /// P5_BATTLE_FRAMEWORK.md, a node or a game mode. Until then loading refuses nodes for it.
    pub missing: Option<&'static str>,
}

macro_rules! events {
    ($($number:literal $event:ident $name:literal $entry:ident $aims:ident [$($field:ident),*]
       $limit:literal $returns:ident $missing:expr;)+) => {
        /// Buff.Event (cs 289309).
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
        pub(crate) enum BuffEvent {
            $($event = $number,)+
        }

        /// Every event by its number: the entry, then what belongs to the event itself.
        static EVENTS: &[EventRow] = &[$(EventRow {
            event: BuffEvent::$event,
            name: $name,
            entry: $entry,
            aims: Aims::$aims,
            pushes: &[$(Field::$field),*],
            limit: $limit,
            returns: Returns::$returns,
            missing: $missing,
        },)+];
    };
}

events! {
    0 BuffStart "ON_BUFF_START" OWN Owner [] 0 Nothing None;
    1 BuffFinish "ON_BUFF_FINISH" OWN Owner [] 0 Nothing None;
    2 BuffTrigger "ON_BUFF_TRIGGER" OWN Owner [] 0 Nothing Some("T4");
    3 OwnerKilled "ON_OWNER_KILLED" UNASKED Owner [MainTarget] 0 Nothing None;
    4 OwnerFinish "ON_OWNER_FINISH" UNASKED Owner [MainTarget] 0 Nothing None;
    5 BeforeApplyingModifier "ON_BEFORE_APPLYING_MODIFIER" ALWAYS Owner [Modifier] 2 Modifier Some("T5");
    6 ApplyingModifier "ON_APPLYING_MODIFIER" ALWAYS Owner [Modifier] 2 Modifier Some("T5");
    7 AppliedModifier "ON_APPLIED_MODIFIER" ALWAYS Owner [Modifier] 2 Modifier Some("T5");
    8 OutputModifier "ON_OUTPUT_MODIFIER" ALWAYS Owner [Modifier] 2 Modifier Some("T5");
    9 TargetKilled "ON_TARGET_KILLED" ALWAYS Pushed [Target] 10 Nothing None;
    10 TakeDamage "ON_TAKE_DAMAGE" ALWAYS Owner [Modifier] 2 Modifier None;
    11 OutputDamage "ON_OUTPUT_DAMAGE" ALWAYS Owner [Modifier] 2 Modifier None;
    12 OwnerBorn "ON_OWNER_BORN" ALWAYS Owner [] 0 Nothing None;
    13 OwnerLocate "ON_OWNER_LOCATE" ALWAYS Owner [] 0 Nothing None;
    14 CalculateDamage "ON_CALCULATE_DAMAGE" ALWAYS Pushed [Target, AtkInfo] 2 AtkInfo None;
    15 EvadeDamage "ON_EVADE_DAMAGE" ALWAYS Owner [Modifier] 2 Modifier None;
    16 AbilityStart "ON_ABILITY_START" ALWAYS Owner [Ability] 0 Nothing None;
    17 AbilityFinish "ON_ABILITY_FINISH" ALWAYS Owner [Ability] 0 Nothing None;
    18 AbilitySpellOn "ON_ABILITY_SPELL_ON" ALWAYS Owner [Ability] 0 Nothing None;
    19 AbilityCastOnTarget "ON_ABILITY_CAST_ON_TARGET" ALWAYS Pushed [Ability, Target] 0 Nothing None;
    20 SkillFinish "ON_SKILL_FINISH" ALWAYS Owner [Ability] 0 Nothing Some("T10");
    21 AfterOutputDamage "ON_AFTER_OUTPUT_DAMAGE" ALWAYS Owner [Modifier] 2 Nothing None;
    22 OutputAtkOrHeal "ON_OUTPUT_ATK_OR_HEAL" ALWAYS Owner [Ability] 2 Nothing None;
    23 AfterAttack "ON_AFTER_ATTACK" ALWAYS Owner [Ability] 0 Nothing None;
    24 BuffEnable "ON_BUFF_ENABLE" OWN Owner [] 0 Nothing Some("T4");
    25 BuffDisable "ON_BUFF_DISABLE" OWN Owner [] 0 Nothing Some("T4");
    26 BeforeAttack "ON_BEFORE_ATTACK" ALWAYS Owner [] 0 Nothing None;
    27 BeforeTrySetHpZero "ON_BEFORE_TRY_SET_HP_ZERO" ALWAYS Owner [Modifier] 2 Modifier None;
    28 BeforeDisappear "ON_BEFORE_DISAPPEAR" ALWAYS Owner [] 0 Nothing Some("T6");
    29 OwnerKilledByMainTarget "ON_OWNER_KILLED_BY_MAIN_TARGET" UNASKED Owner [MainTarget] 0 Nothing None;
    30 AbnormalFlagDirty "ON_ABNORMAL_FLAG_DIRTY" ALWAYS Owner [] 0 Nothing Some("T5");
    31 AfterCalculateDamage "ON_AFTER_CALCULATE_DAMAGE" ALWAYS Pushed [Target] 2 Nothing None;
    32 BuffLateEnable "ON_BUFF_LATE_ENABLE" OWN Owner [] 0 Nothing Some("T4");
    33 SkillStart "ON_SKILL_START" ALWAYS Owner [Ability] 0 Nothing Some("T10");
    34 OwnerReachExit "ON_OWNER_REACH_EXIT" UNASKED Owner [MainTarget] 0 Nothing None;
    35 OwnerPostBorn "ON_OWNER_POST_BORN" UNASKED Owner [] 0 Nothing None;
    36 OtherBuffStart "ON_OTHER_BUFF_START" HEARD Owner [MainBuff] 0 Nothing None;
    37 OwnerBlockeeChanged "ON_OWNER_BLOCKEE_CHANGED" ALWAYS Owner [] 0 Nothing Some("T12");
    38 CollideWithHighland "ON_COLLIDE_WITH_HIGHLAND" ALWAYS Owner [] 0 Nothing Some("T12");
    39 BeforeExitUnbalancedState "ON_BEFORE_EXIT_UNBALANCED_STATE" ALWAYS Owner [] 0 Nothing Some("T6");
    40 CalculateCachedProjectileDamage "ON_CALCULATE_CACHED_PROJECTILE_DAMAGE" ALWAYS Pushed [Target, AtkInfo] 2 AtkInfo None;
    41 ApplyingSkippedModifier "ON_APPLYING_SKIPPED_MODIFIER" HEARD Owner [Modifier] 2 Modifier Some("T5");
    42 AbilityInterrupted "ON_ABILITY_INTERRUPTED" HEARD Owner [Ability] 0 Nothing None;
    43 BeforeAppear "ON_BEFORE_APPEAR" HEARD Owner [] 0 Nothing Some("T6");
    44 OwnerRootTileChanged "ON_OWNER_ROOT_TILE_CHANGED" HEARD Owner [Tile] 0 Nothing Some("T12");
    45 OtherResistableBuffStart "ON_OTHER_RESISTABLE_BUFF_START" HEARD Owner [MainBuff] 0 Nothing None;
    46 BeforeTrySetEpZero "ON_BEFORE_TRY_SET_EP_ZERO" NEVER Owner [] 2 Nothing Some("T5");
    47 EsOverZero "ON_ES_OVER_ZERO" NEVER Owner [] 0 Nothing Some("T5");
    48 EnterMagiccircuit "ON_ENTER_MAGICCIRCUIT" ALWAYS Owner [] 0 Nothing Some("T14");
    49 LeaveMagiccircuit "ON_LEAVE_MAGICCIRCUIT" ALWAYS Owner [] 0 Nothing Some("T14");
    50 OwnerDying "ON_OWNER_DYING" UNASKED Owner [] 0 Nothing None;
    51 GameOver "ON_GAME_OVER" UNASKED Owner [] 0 Nothing None;
    52 MakeEnemyUnbalanced "ON_MAKE_ENEMY_UNBALANCED" HEARD Pushed [Target] 0 Nothing Some("T12");
    53 EndPulling "ON_END_PULLING" HEARD Pushed [Target] 0 Nothing Some("T12");
    54 BlockDamage "ON_BLOCK_DAMAGE" HEARD Owner [Modifier] 2 Modifier Some("P6");
    55 OwnerOverlapped "ON_OWNER_OVERLAPPED" HEARD Pushed [Target] 0 Nothing Some("T11");
    56 BossWaveWillStart "ON_BOSS_WAVE_WILL_START" HEARD Pushed [] 0 Nothing Some("boss rush");
    57 LegionModeDrawCard "ON_LEGION_MODE_DRAW_CARD" HEARD Pushed [] 0 Nothing Some("legion mode");
    58 LegionModeRefreshCard "ON_LEGION_MODE_REFRESH_CARD" HEARD Pushed [] 0 Nothing Some("legion mode");
    59 MotionModeChanged "ON_MOTION_MODE_CHANGED" HEARD Owner [] 0 Nothing Some("T12");
    60 SandboxOwnerResChanged "ON_SANDBOX_OWNER_RES_CHANGED" NEVER Owner [] 0 Nothing Some("sandbox");
    61 BeforeTargetApplyModifier "ON_BEFORE_TARGET_APPLY_MODIFIER" HEARD Owner [Modifier] 2 Modifier Some("T5");
    62 EnterLevitateState "ON_ENTER_LEVITATE_STATE" HEARD Owner [] 0 Nothing Some("T12");
    63 BeforeExitLevitateState "ON_BEFORE_EXIT_LEVITATE_STATE" HEARD Owner [] 0 Nothing Some("T12");
    64 EntityWillOverlap "ON_ENTITY_WILL_OVERLAP" HEARD Pushed [Target] 0 Nothing Some("T11");
    65 SkillCastSucceed "ON_SKILL_CAST_SUCCEED" HEARD Owner [Ability] 0 Nothing Some("T10");
    66 DirectionChanged "ON_DIRECTION_CHANGED" HEARD Owner [] 0 Nothing Some("T6");
    67 BeforeDirectionChange "ON_BEFORE_DIRECTION_CHANGE" HEARD Owner [] 0 Nothing Some("T6");
    68 TakeEpDamage "ON_TAKE_EP_DAMAGE" HEARD Owner [Modifier] 2 Modifier Some("T5");
    69 EpBreakStart "ON_EP_BREAK_START" HEARD Owner [] 2 Nothing Some("T5");
    70 EpBreakFinish "ON_EP_BREAK_FINISH" HEARD Owner [] 2 Nothing Some("T5");
    71 BeforeFalldown "ON_BEFORE_FALLDOWN" HEARD Pushed [] 0 Nothing Some("T12");
    72 OwnerBeforeDead "ON_OWNER_BEFORE_DEAD" UNFILTERED Owner [] 0 Nothing None;
    73 BeingCalculateDamage "ON_BEING_CALCULATE_DAMAGE" HEARD Owner [AtkInfo] 2 AtkInfo None;
    74 StageEnd "ON_STAGE_END" HEARD Pushed [] 0 Nothing Some("cooperate mode");
    75 UnitSwitchMode "ON_UNIT_SWITCH_MODE" HEARD Pushed [] 0 Nothing Some("T8");
    76 CooperatePlayerDying "COOPERATE_PLAYER_DYING" HEARD Pushed [] 0 Nothing Some("cooperate mode");
    77 CooperatePlayerRevive "COOPERATE_PLAYER_REVIVE" HEARD Pushed [] 0 Nothing Some("cooperate mode");
    78 EnterUnbalancedState "ON_ENTER_UNBALANCED_STATE" HEARD Owner [] 0 Nothing Some("T12");
    79 BeforeEpBreakFinish "ON_BEFORE_EP_BREAK_FINISH" HEARD Owner [] 2 Nothing Some("T5");
    80 ToggleSkillStart "ON_TOGGLE_SKILL_START" ALWAYS Owner [Ability] 0 Nothing Some("T10");
    81 BeforeEpBreakStart "ON_BEFORE_EP_BREAK_START" HEARD Owner [] 2 Nothing Some("T5");
    82 PostTrySetHpZero "ON_POST_TRY_SET_HP_ZERO" HEARD Owner [MainBuff] 2 Nothing None;
    83 AfterOutputElementDamage "ON_AFTER_OUTPUT_ELEMENT_DAMAGE" HEARD Owner [Modifier] 2 Nothing Some("T5");
    84 BeforeAbilitySpellOn "ON_BEFORE_ABILITY_SPELL_ON" HEARD Owner [Ability] 0 Nothing None;
    85 AfterOutputHeal "ON_AFTER_OUTPUT_HEAL" HEARD Owner [Modifier] 2 Nothing None;
    86 LegionModeDangerLevelRefresh "ON_LEGION_MODE_DANGER_LEVEL_REFRESH" HEARD Pushed [] 0 Nothing Some("legion mode");
    87 HalfIdleTrapCheckUpgrade "ON_HALF_IDLE_TRAP_CHECK_UPGRADE" HEARD Pushed [] 0 Nothing Some("half idle mode");
    88 HalfIdleKawaCleaned "ON_HALF_IDLE_KAWA_CLEANED" HEARD Pushed [] 0 Nothing Some("half idle mode");
    89 HalfIdleKawaPolluted "ON_HALF_IDLE_KAWA_POLLUTED" HEARD Pushed [] 0 Nothing Some("half idle mode");
    90 HalfIdleGainEquip "HALF_IDLE_GAIN_EQUIP" HEARD Owner [MainTarget] 0 Nothing Some("half idle mode");
    91 HalfIdleGainTrap "HALF_IDLE_GAIN_TRAP" HEARD Owner [MainTarget] 0 Nothing Some("half idle mode");
    92 OutputAtkOrHealEachSpell "ON_OUTPUT_ATK_OR_HEAL_EACH_SPELL" ALWAYS Owner [Ability] 2 Nothing None;
    93 PalsyOverflow "ON_PALSY_OVERFLOW" HEARD Pushed [] 0 Nothing Some("T5");
    94 TriggerPalsy "ON_TRIGGER_PALSY" HEARD Pushed [] 0 Nothing Some("T5");
    95 SkillRetriggered "ON_SKILL_RETRIGGERED" ALWAYS Owner [Ability] 0 Nothing Some("T10");
    96 AutoChessModeChanged "ON_AUTO_CHESS_MODE_CHANGED" NEVER Owner [] 0 Nothing Some("auto chess mode");
    97 OwnerBlockModeChanged "ON_OWNER_BLOCK_MODE_CHANGED" ALWAYS Owner [] 0 Nothing Some("T12");
    98 OwnerHpFull "ON_OWNER_HP_FULL" HEARD Owner [] 2 Nothing Some("T5");
    99 ProjectileSelectTargets "ON_PROJECTILE_SELECT_TARGETS" ALWAYS Owner [Projectile] 0 Nothing Some("T9");
    100 OwnerReborn "ON_OWNER_REBORN" UNASKED Owner [] 0 Nothing Some("T14");
    101 SandboxV3ResourceCntChange "ON_SANDBOX_V3_RESOURCE_CNT_CHANGE" HEARD Owner [] 0 Nothing Some("sandbox V3");
    102 BlockCntChange "ON_BLOCK_CNT_CHANGE" HEARD Owner [] 0 Nothing None;
    103 SandboxV3RecipeChange "ON_SANDBOX_V3_RECIPE_CHANGE" HEARD Owner [] 0 Nothing Some("sandbox V3");
    104 EnterGroundBoundState "ON_ENTER_GROUND_BOUND_STATE" HEARD Owner [] 0 Nothing Some("T12");
    105 BeforeExitGroundBoundState "ON_BEFORE_EXIT_GROUND_BOUND_STATE" HEARD Owner [] 0 Nothing Some("T12");
    106 OtherBuffLateEnable "ON_OTHER_BUFF_LATE_ENABLE" HEARD Owner [MainBuff] 0 Nothing Some("T4");
    107 ProjectileBorn "ON_PROJECTILE_BORN" HEARD Pushed [Projectile] 0 Nothing None;
    108 ProjectileHitTarget "ON_PROJECTILE_HIT_TARGET" HEARD Pushed [Projectile, Target] 0 Nothing None;
    109 OwnerBornExit "ON_OWNER_BORN_EXIT" ALWAYS Owner [] 0 Nothing None;
    110 NightmareWake "ON_NIGHTMARE_WAKE" HEARD Owner [] 0 Nothing Some("P6");
    111 BuffBeforeFinish "ON_BUFF_BEFORE_FINISH" OWN Owner [] 0 Nothing Some("T4");
}

impl BuffEvent {
    pub fn row(self) -> &'static EventRow {
        &EVENTS[self as usize]
    }

    /// The row of the event that the data calls `name`.
    pub fn named(name: &str) -> Option<&'static EventRow> {
        EVENTS.iter().find(|row| row.name == name)
    }
}

/// Appendix A of P5_BATTLE_FRAMEWORK.md is the source of every column.
#[test]
fn the_table_is_that_of_the_document() {
    let document = include_str!("../../P5_BATTLE_FRAMEWORK.md");
    let (_, table) = document.split_once("# 附录 A：Buff 事件表").unwrap();
    let (table, _) = table.split_once("# 附录 B").unwrap();
    let mut rows = 0;
    for line in table.lines().filter(|line| line.starts_with("| ")) {
        let cells: Vec<_> = line.split('|').map(str::trim).collect();
        let Ok(number) = cells[1].parse::<usize>() else {
            continue;
        };
        let row = &EVENTS[rows];
        assert_eq!((number, row.event as usize), (rows, rows), "{line}");
        rows += 1;
        assert_eq!(row.name, cells[2]);
        assert_eq!(BuffEvent::named(cells[2]).unwrap().event, row.event);
        let aims = match cells[4] {
            "宿主" => Aims::Owner,
            "沿用" => Aims::Pushed,
            other => panic!("{other}"),
        };
        // What follows a name says what the value is.
        let field = |cell: &str| {
            let name = cell.split([' ', '（']).next().unwrap();
            match name {
                "target" => Field::Target,
                "ability" => Field::Ability,
                "modifier" => Field::Modifier,
                "projectile" => Field::Projectile,
                "tile" => Field::Tile,
                "mainTarget" => Field::MainTarget,
                "atkInfo" => Field::AtkInfo,
                "mainBuff" => Field::MainBuff,
                other => panic!("{other}"),
            }
        };
        let pushes: Vec<_> = match cells[5] {
            "—" => Vec::new(),
            cell => cell.split('、').map(field).collect(),
        };
        let own = cells[6] == "不经容器";
        let sweeps = match cells[6] {
            "总是" => Sweeps::Always,
            "有监听者" => Sweeps::Heard,
            "不做" | "不经容器" => Sweeps::Never,
            other => panic!("{other}"),
        };
        let limit = match cells[7] {
            "不限" => 0,
            limit => limit.parse().unwrap(),
        };
        let returns = match cells[8] {
            "—" => Returns::Nothing,
            "modifier" => Returns::Modifier,
            "atkInfo" => Returns::AtkInfo,
            other => panic!("{other}"),
        };
        // Chapter 10, the lines 预检 and 是否跳过.
        let asks = !own && ![3, 4, 29, 34, 35, 50, 51, 100].contains(&number);
        let entry = Entry {
            asks,
            filters: asks && number != 72,
            sweeps,
        };
        let expected = (entry, aims, &*pushes, limit, returns);
        let found = (row.entry, row.aims, row.pushes, row.limit, row.returns);
        assert_eq!(found, expected, "{line}");
    }
    assert_eq!((rows, EVENTS.len()), (112, 112));
}
