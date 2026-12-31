//! One pinned load per registered reader.
use super::super::{Seen, hierarchy};
use super::*;
use crate::read::Log;
use crate::stage::{GameData, PrefabData};
use serde_json::json;
use std::path::Path;

#[test]
fn b6_necras_cast_keys_require_draw_free_effects() {
    use crate::stage::prefab::shipped::Shipped;
    let keys = [
        "token_necras_skeltn2_skill_start_01_up",
        "token_necras_skeltn2_skill_start_01",
        "token_necras_skeltn2_skill_start_01_down",
    ];
    let mut shipped = Shipped::open();
    Shipped::sample("token/token_10043_necras_skeltn", &[], |_, _, h| {
        let check = |own: &Shipped| {
            own.reads(&[], &Blackboard::default(), |_, user, t| {
                for c in h
                    .components
                    .values()
                    .filter(|c| c.name == "Torappu.Battle.Abilities.UberEffectEmitter")
                {
                    c.data.effect_options(user, t);
                }
                Ok(keys.map(|key| {
                    t.delays
                        .unverified
                        .iter()
                        .filter(|(_, path)| path.ends_with(key))
                        .count()
                }))
            })
            .unwrap()
        };
        assert_eq!(check(&shipped), [0, 0, 0]);
        shipped.effects(&keys);
        assert_eq!(check(&shipped), [1, 2, 1]);
    });
}

/// 2696D54: a zero scale unlocks the Unity coroutine just as a positive one does.
#[test]
fn a_locked_highland_attack_needs_no_unity_clock() {
    use crate::engine::BlackboardValue;
    use crate::stage::AssetKind::Character;
    let shipped = crate::stage::prefab::shipped::Shipped::open();
    let read = |board: &Blackboard| {
        shipped.ability_on(
            Character,
            "char_1051_headb2",
            "MeleeAttackWithSplashDmg",
            board,
        )
    };
    read(&Blackboard::default()).unwrap();
    let mut board = Blackboard::default();
    board.put("splash_atk_scale", BlackboardValue::Number(0.));
    let refusal = read(&board).err().unwrap().to_string();
    assert!(
        refusal.contains("Headb2AttackHighlandAOE")
            && refusal.contains("_intervalTime")
            && refusal.contains("Unity FixedUpdate"),
        "{refusal}"
    );
}

#[test]
fn shipped_component_readers() {
    let p = &PrefabData::open(Path::new("prefab_data")).unwrap();
    let data = GameData::open(Path::new("data")).unwrap();
    let raw =
        serde_json::from_slice(&std::fs::read("data/battle/buff_template_data.json").unwrap())
            .unwrap();
    let mut names: BTreeSet<_> = ABILITIES
        .iter()
        .map(|x| x.0)
        .chain(BEHAVIOURS.iter().map(|x| x.0))
        .chain(CHECKERS.iter().map(|x| x.0))
        // `shipped.rs` loads those of projectiles.
        .filter(|name| !name.contains("Proj") || name.starts_with("ProjectileToTile"))
        .collect();
    let mut failures = Vec::new();
    for (name, key, id) in [
        (
            "ExCludeCastTargetsWhenSucceeded",
            "enemy_10123_uareap",
            -2397411212858688835,
        ),
        (
            "AbilityChargeableGroup",
            "char_297_hamoni",
            -622562832898567667,
        ),
        (
            "AbilityExChargeGroup",
            "char_4110_delphn",
            2416990502198958835,
        ),
        (
            "ExChargeRangedAttack",
            "char_4110_delphn",
            6247754941558610675,
        ),
        (
            "ChargeRangedAttack",
            "char_297_hamoni",
            -7033500973103558131,
        ),
        (
            "MergeableChargeRangeAttack",
            "char_4226_veen",
            -1877766588247063716,
        ),
        ("ChargeTimeListener", "char_4226_veen", -7815962122768891044),
        (
            "MultiChargeAbilityEventCounter",
            "char_4226_veen",
            -1505110877672062116,
        ),
        (
            "MultiChargeRangedAttack",
            "char_469_indigo",
            -2528835743334388222,
        ),
        ("CammouTrait", "char_328_cammou", 3344138887319431462),
        (
            "ReloadAnimatedAbility",
            "char_4104_coldst",
            2711397879937533657,
        ),
        (
            "UpdateAtkScaleFromSourceData",
            "char_4104_coldst",
            2072608166835881689,
        ),
        (
            "FuzeSkill2RangedAttack",
            "skchr_fuze_2",
            1058628261399541707,
        ),
        (
            "FunnelNormalAttack",
            "char_328_cammou",
            -8074322430056552154,
        ),
        ("FunnelRemoteAttack", "char_328_cammou", 8288788782615603494),
        (
            "ChannelingMeleeAttack",
            "skchr_hsguma_3",
            2692682237758107493,
        ),
        (
            "ChannelingEffectEmitter",
            "skchr_hsguma_3",
            -8004202954085994651,
        ),
        (
            "MeleeAttackWithSplashDmg",
            "enemy_19036_wlmage",
            -8696129585607749754,
        ),
        (
            "ToggleablePassiveWrapperAbility",
            "char_340_shwaz",
            338931503518903152,
        ),
        (
            "ExistCertainCharacterToggleChecker",
            "otter_equip_1_1_p1",
            -3177735667122169993,
        ),
        (
            "ProfessionCntToggleChecker",
            "char_340_shwaz",
            5660739853082749808,
        ),
        ("BldskTalent_1", "char_171_bldsk", 246679686478353249),
        ("Act27SideChecker", "enemy_1351_yhhshp", 1409148941848479615),
        (
            "StealAttributeAbility",
            "skchr_surfer_2",
            -1989736900672082439,
        ),
        (
            "MultiHitUberEffectEmitter",
            "skchr_yato2_2",
            3865985236962821823,
        ),
        (
            "PauseEffectDuringCasting",
            "enemy_10020_sgcat",
            1200521248398109125,
        ),
        (
            "GameTagToggleChecker",
            "aglina_equip_3_1_p1",
            8133734303724385429,
        ),
        (
            "MapTagToggleChecker",
            "chen2_equip_2_2_p1",
            7184687133709424611,
        ),
        (
            "RoguelikeModeLifePointToggleChecker",
            "rogue_2_attack_speed_up[life_point]",
            164623443379256591,
        ),
        ("MultiMeleeHeal", "char_1016_agoat2", 298229981973768067),
        ("BehaviourLink", "char_4213_skybx", 3994000615512210703),
        (
            "AbilityBehaviourEventLink",
            "char_1052_kalts2",
            5536853904920632927,
        ),
        (
            "TriggerExtraBehaviours",
            "char_1032_excu2",
            -5812202420949599098,
        ),
        ("BurstAttackGroup", "char_1041_angel2", 5887116163245073647),
        (
            "DuoRangedAttack",
            "enemy_10018_sgrobh",
            -8952282891369329267,
        ),
        (
            "AroundTargetRangedAttack",
            "char_4134_cetsyr",
            -1198787529979756326,
        ),
        (
            "ChannelingEffectGroupEmitter",
            "skchr_huang_3",
            3345276011230418464,
        ),
        ("RangeEffectEmitter", "skchr_ifrit_3", -218362972265742975),
        (
            "RangedAttackWithConditionalActions",
            "enemy_10248_dctapm",
            -7338656869972638535,
        ),
        (
            "UberEffectEmitterInCertainMode",
            "skchr_judge_1",
            3211561986382298761,
        ),
        (
            "AttachListenerToTileAbility",
            "char_2025_shu",
            -3350176013360532189,
        ),
        (
            "KingdomZoneAbility",
            "enemy_1603_hlystp",
            -1313471228769139135,
        ),
        ("TimedTileLeaseAbility", "char_4247_oxi", 376015325854065303),
        (
            "Sbell2AttachListenerToTileAbility",
            "char_1046_sbell2",
            -1608487455922877623,
        ),
        (
            "AuraWithHostAsSourceAbility",
            "sktok_skadi2_1",
            3328386347553164904,
        ),
        (
            "ColliderControllerAbility",
            "enemy_1236_bouncy_3",
            5611112594886837140,
        ),
        ("CreepTileLogAbility", "trap_061_creep", 21479647573742155),
        ("TriggerTileAbility", "sktok_creep", 7259081508745631842),
        (
            "AnimatedActionCastOnTileAbility",
            "enemy_1573_pyczog",
            -8224115691563363686,
        ),
        (
            "ProjectileToTileOnceAbility",
            "enemy_1527_martyr",
            6108632807524445719,
        ),
        (
            "ProjectileToTileAbility",
            "enemy_1537_mhrors",
            -935584263901804391,
        ),
        (
            "ProjectileToTileWithExtraActionsAbility",
            "enemy_10257_dsjtsz",
            -6246642720565642605,
        ),
        (
            "WangVisualStoneCtrlAbility",
            "char_2027_wang",
            6576521731785301832,
        ),
        (
            "WangVisualStoneMarkAbility",
            "char_2027_wang",
            -6028288888388968632,
        ),
        (
            "SpawnTokenOnTileAbility",
            "enemy_1505_frstar",
            -1292838784057510164,
        ),
        (
            "SpawnTokenOnTileByIDAbility",
            "skchr_kazema_2",
            -5500881763622040931,
        ),
        (
            "EbnhlzS2SpawnTokenAbility",
            "skchr_ebnhlz_2",
            -6577994955451532342,
        ),
        ("Heal", "char_120_hibisc", -8250146253422869826),
        (
            "PassiveBuffAbility",
            "char_120_hibisc",
            -5678682346714250562,
        ),
        ("RangedAttack", "char_126_shotst", 2408647912278258540),
        ("PullCastTargets", "skchr_acspec_3", -3639162395655999683),
        ("MeleeAttack", "char_143_ghost", -4191513391056215697),
        (
            "TargetCenteredAreaMeleeAttack",
            "skchr_oxi_2",
            -4408033345690884307,
        ),
        (
            "LinearDecayBuffToOwnerDuringAbility",
            "skchr_oxi_2",
            7047882334104299309,
        ),
        ("AuraAbility", "char_201_moeshd", -6038215527418810552),
        ("RangedHeal", "char_226_hmau", 4315002402244877747),
        (
            "ContinuouslyRangedHeal",
            "char_4041_chnut",
            1740831891809314917,
        ),
        (
            "PassiveAttachmentAbility",
            "char_284_spot",
            -6735377907623944374,
        ),
        ("AbilityEventCounter", "char_363_toddi", 356072060765503566),
        (
            "BuffTriggerEventCounter",
            "char_1032_excu2",
            162568686271741062,
        ),
        (
            "EmptyActiveAbility",
            "token_10055_phatm2_mndclv",
            -1790119094193458857,
        ),
        (
            "AutoTriggerSkillAbility",
            "trap_184_vtarsn",
            -185230067370842495,
        ),
        (
            "ProhibitBuildInRangeAbility",
            "enemy_8017_vcblva",
            3318856605109144038,
        ),
        (
            "Svash2DeckAuraBehaviour",
            "svash2_equip_1_2_p2",
            -8898539420386388375,
        ),
        (
            "EnergyBuffAbility",
            "enemy_1353_esabr",
            -7305844398714164039,
        ),
        ("DummyRangeAbility", "char_4240_roland", 5193316555528338844),
        ("EmptyAbility", "char_4016_kazema", 2737766979915450470),
        (
            "TriggerWhenTakenDamageAbility",
            "liskam_equip_1_2_p2",
            1620906848124363946,
        ),
        (
            "AbilitySequenceGroup",
            "char_4016_kazema",
            -5388212664126502810,
        ),
        ("ActiveBuffAbility", "char_4016_kazema", 459317470513039462),
        (
            "ActiveOneOfBuffAbility",
            "skchr_buildr_2",
            8683009067381623145,
        ),
        (
            "AnimatedActionToOwnerAbility",
            "char_4016_kazema",
            -2305547045859915674,
        ),
        (
            "BuffAfterAffecting",
            "char_4016_kazema",
            -5354781700799494042,
        ),
        (
            "SetAtkScaleAsHostBased",
            "sktok_motter_2",
            -7183103180124967959,
        ),
        (
            "SetAtkScaleAsHostBasedFixed",
            "sktok_beewax",
            6927881506065636496,
        ),
        ("ActionToOwner", "enemy_10075_mpwrj", -2470850090434906687),
        (
            "AnimationEmitBehaviour",
            "skchr_texas2_3",
            8182571744640294431,
        ),
        ("BrownbTalent_1", "char_137_brownb", -8991322498556606152),
        (
            "GlazeTalentAbilityTrigger",
            "char_302_glaze",
            -450731498933231037,
        ),
        (
            "DsdevrMarkTileAuraAbility",
            "enemy_1529_dsdevr",
            6864276286994159140,
        ),
        ("DurbusAbility", "enemy_1346_ynshp", 4308144818083633095),
        (
            "EnemyTraceTargetByPriorityAbility",
            "enemy_10253_dsjxb",
            -9008956974803024886,
        ),
        (
            "SimpleTraceTargetAbility",
            "enemy_9017_achunt",
            7340292368333402276,
        ),
        (
            "UpdateAtkScaleByTalentData",
            "enemy_1235_dsbskr",
            -6140512899857811094,
        ),
        ("ExtraPassiveBuff", "skchr_tiger_1", -3801413969036653256),
        (
            "DefaultBlackboardBehaviour",
            "skchr_renatu_1",
            7984242793452342454,
        ),
        ("BuffDuringCasting", "skchr_pinecn_1", 5273609396462033418),
        (
            "BuffDuringCastingFixed",
            "enemy_2090_skzjbc",
            1714448674687758424,
        ),
        (
            "SharedBlackboardGridRangeBehaviour",
            "char_1015_aglna2",
            -7166977784919950501,
        ),
        (
            "FilterBuffCountFitToggleChecker",
            "shu_equip_2_2_p2",
            -5595931477404371834,
        ),
        (
            "SharedCharacterRangeBehaviour",
            "char_4228_closur",
            -7728196263897149934,
        ),
        (
            "UpdateAtkScaleByTraitData",
            "skchr_thorns_2",
            -5750127901344956280,
        ),
        (
            "UpdateHealScaleByTraitData",
            "char_1031_slent2",
            -3239012351186993272,
        ),
        (
            "AbilityParallelGroup",
            "char_464_cement",
            -1816065454453034000,
        ),
        (
            "ToggleablePassiveBuffAbility",
            "char_464_cement",
            2329956100050646000,
        ),
        (
            "BlockedToggleChecker",
            "char_464_cement",
            9037433966920397808,
        ),
        (
            "ActiveAbilityWrapper",
            "char_4000_jnight",
            -4874057349638984718,
        ),
        (
            "ToggleableOnlyOncePassiveBuffAbility",
            "enemy_1503_talula",
            -6202890692967067911,
        ),
        (
            "AdjacentAllyToggleChecker",
            "char_478_kirara",
            -4570588822173718340,
        ),
        (
            "AdvancedCompoundToggleChecker",
            "enemy_1009_lurker",
            1915533585889569724,
        ),
        ("AttributeChecker", "skchr_cement_2", -2512444064722010212),
        (
            "HpRatioToggleChecker",
            "enemy_1025_reveng",
            3385435100866962057,
        ),
        (
            "ThreePartChannelingAnimation",
            "enemy_10002_trtrsl",
            -4303995148391469397,
        ),
        (
            "UberAnimationEffectEmitter",
            "enemy_2046_smwar",
            1651533073231111145,
        ),
        (
            "ThreePartOneshotAnimation",
            "char_208_melan",
            8163500864054691301,
        ),
        (
            "AnimatedActionToTargetAbility",
            "enemy_10016_sggint",
            -8665823452478364904,
        ),
        ("BuffToOwner", "enemy_10023_vtsnky", -5242150380850898231),
        (
            "EmptyAnimatedAbility",
            "enemy_10025_vtmstr",
            -3714856342256237814,
        ),
        ("MultiMeleeAttack", "enemy_10027_vtsk", 8561928419525538706),
        (
            "MultiMeleeAttackWithSplashDmg",
            "skchr_headb2_3",
            -1263665048268030402,
        ),
        (
            "MultiFunnelExtraActiveCntAbility",
            "char_1038_whitw2",
            -4441046347458117315,
        ),
        (
            "MultiFunnelNormalAttack",
            "char_4054_malist",
            4490310067924651580,
        ),
        (
            "MultiFunnelsNormalAttack",
            "char_1038_whitw2",
            1782122181183635773,
        ),
        (
            "Whitw2Skill3FunnelRangedAttack",
            "char_1038_whitw2",
            -661545081116982979,
        ),
        (
            "MultiFunnelRemoteAttack",
            "char_4236_tmslot",
            3907710977921072333,
        ),
        (
            "AudioOnEventBehaviour",
            "char_4236_tmslot",
            6678993594089356493,
        ),
        (
            "FunnelEffectEmitter",
            "char_4236_tmslot",
            3716932862936759501,
        ),
        ("BoomberangTrait", "char_4100_caper", -6432310474686629787),
        ("BoomberangBehaviour", "char_4100_caper", 754406294164895845),
        (
            "DivideValueByCastTargetCount",
            "enemy_1531_bbrain",
            -3184710845622327716,
        ),
        ("MultiFunnelTrait", "char_4236_tmslot", -1812702384901243699),
        (
            "MuzzleGroupEffectEmitter",
            "enemy_10026_vtzepl",
            -2830364345930879800,
        ),
        (
            "FoamSpreadAuraAbility",
            "char_4235_thumpy",
            2178085198454802049,
        ),
        (
            "CharacterSharedTileAuraAbility",
            "char_1039_thorn2",
            -8972178697481518183,
        ),
        (
            "AphrisMeleeAttack",
            "char_4229_aphris",
            -4640825836822405026,
        ),
        (
            "AphrisAudioBehaviour",
            "char_4229_aphris",
            8827411950672732254,
        ),
        (
            "AphrisEffectEmitter",
            "char_4229_aphris",
            -299953386691895202,
        ),
        (
            "CharacterNonPhysicsAuraAbility",
            "char_4229_aphris",
            3491600395291648094,
        ),
        (
            "RangeLineEffectEmitter",
            "char_1043_leizi2",
            -488822022301362162,
        ),
        (
            "TileEffectFollowRangeBehaviour",
            "char_4246_dminon",
            3964539958469740090,
        ),
        (
            "AirSupportLockEffectBehaviour",
            "enemy_1145_atkspd",
            6387098968381394391,
        ),
        (
            "AirSupportReachExitChecker",
            "enemy_1145_atkspd",
            -8920277957281313321,
        ),
        (
            "SummonEnemyToTargetAbility",
            "enemy_1574_xdagt",
            2962151062295676483,
        ),
        (
            "ScreenEffectEmitter",
            "enemy_1575_xdmon",
            -8124825205455715790,
        ),
        (
            "WdslmsStandAbility",
            "enemy_1542_wdslm",
            -3648310526488036544,
        ),
        (
            "SummonEnemyToTileAbility",
            "enemy_1141_merbow",
            -974275331335665197,
        ),
        (
            "LrwzrdRangedAttack",
            "enemy_1429_lrwzrd",
            -534714623900450752,
        ),
        (
            "CrossRangedAttack",
            "enemy_1331_cbsisy",
            -8915949423972979539,
        ),
        ("MultiRangedAttack", "enemy_1586_suiy", -1739935168942716278),
        (
            "MultiRangedAttackWithSalvo",
            "char_1048_orchd2",
            1437592870916631876,
        ),
        (
            "Leizi2Talent1Ability",
            "char_1043_leizi2",
            -2886547592984864754,
        ),
        (
            "CycleThreePartAnimation",
            "char_1048_orchd2",
            -3624085658370134716,
        ),
        (
            "NoTargetRangedAttack",
            "enemy_10211_murad",
            -3297816983592835983,
        ),
        (
            "NoPreOneshotAnimation",
            "enemy_1010_demon",
            413111401963979532,
        ),
        (
            "BuffToOwnerDuringAbility",
            "enemy_10160_mnlaur",
            -1591560472890437991,
        ),
        (
            "AbilityRandomGroup",
            "enemy_1254_lypa",
            -4727514759071582951,
        ),
        (
            "GlobalAuraAbility",
            "enemy_1547_blord_2",
            -2688937077829896513,
        ),
        (
            "AbilityFirstSucceedGroup",
            "enemy_1361_dthrow",
            -776690748140041368,
        ),
        (
            "TraceTargetAbility",
            "enemy_1571_mirbst",
            -5552341675606385867,
        ),
        (
            "AbilitySelectableGroup",
            "enemy_1589_pppdth",
            -315499206445237134,
        ),
        (
            "AuraAbilityRealCheck",
            "enemy_10196_ubba",
            8672848280956713094,
        ),
        ("RandomAuraAbility", "char_103_angel", -442373514342659821),
        ("BslimeTalent_1", "enemy_2131_dyfire", 2563095530150503421),
        (
            "PassiveOneOfBuffAbility",
            "char_109_fmout",
            -496086268710172218,
        ),
        (
            "InstantActionToOwnerAbility",
            "skchr_silent_2",
            -7266502531577307392,
        ),
        (
            "SetAttributeAsDynamicVar",
            "skchr_shining_2",
            -4832209042401409877,
        ),
        (
            "UpdateAtkScaleByLastCastTime",
            "char_204_platnm",
            -253827016050156990,
        ),
        ("BuffToCastTargets", "skchr_heyak_1", 4415111132108643985),
        (
            "CachedBuffToCastTargetsBehaviour",
            "char_4228_closur",
            -2557554485638541806,
        ),
        (
            "CastFinishReasonActionBehaviour",
            "skchr_monstr_3",
            -2856885312962925572,
        ),
        ("UlpiaS3Ability", "char_4145_ulpia", 2516051002928001502),
        (
            "BuffWhenCastOnSameTarget",
            "enemy_8011_mcndog",
            6504716919371107986,
        ),
        (
            "RootTileBuildableMaskToggleChecker",
            "enemy_1181_napkgt_2",
            2394816669697380884,
        ),
        (
            "AdjacentTileToggleChecker",
            "char_230_savage",
            5368702854818462108,
        ),
        (
            "FilterBuffToggleChecker",
            "enemy_10106_mjcgst",
            5892870981107375641,
        ),
        (
            "GlobalUniqueBuffToTargetsBySelectorAbility",
            "skchr_bryota_2",
            -6953814720423788158,
        ),
        ("LockTargetAbility", "char_1047_halo2", 95532209140534968),
        (
            "GloballUniqueBuffAbility",
            "enemy_5054_dqxi",
            8031359943629071614,
        ),
        (
            "RangedAttackWithDoubleConfirm",
            "skchr_glady_3",
            -5091373855863291267,
        ),
        (
            "RangedAttackWithExtraActions",
            "enemy_1128_spmage",
            -2922029948206872328,
        ),
        ("ExtraAbilities", "enemy_10228_agball", -4772527237711232051),
        (
            "AbnormalFlagsToggleChecker",
            "char_4015_spuria",
            -2670114289111399242,
        ),
        (
            "RangeTileToggleChecker",
            "enemy_1288_duskls",
            3491081106900890868,
        ),
        (
            "SpSkillAvailableCntChecker",
            "skchr_pepe_1",
            6437157089011865696,
        ),
        (
            "SpRatioToggleChecker",
            "char_422_aurora",
            -7649740056849518887,
        ),
        (
            "ToggleablePassiveAbilityGroup",
            "char_4195_radian",
            -7494231062172046021,
        ),
        (
            "ListenAmmoConsumeAbility",
            "char_1041_angel2",
            4674012643549766895,
        ),
        (
            "Angel2CharacterMenuRelativeAbility",
            "char_1041_angel2",
            -473707941537520401,
        ),
        (
            "MultiRangedAttackWithResetSpellCnt",
            "char_1035_wisdel",
            2275143083200507359,
        ),
    ] {
        assert!(names.remove(name), "{name}");
        let skill = key.starts_with("skchr_") || key.starts_with("sktok_");
        let character = key.starts_with("char_") || skill;
        let dir = if key.starts_with("token_") || key.starts_with("trap_") {
            "token"
        } else if key.contains("_equip_") {
            "module"
        } else if skill {
            "skill"
        } else if character {
            "character"
        } else if key.starts_with("rogue_") {
            "dynamicability"
        } else {
            "enemy"
        };
        let file = Path::new("prefab_data")
            .join(dir)
            .join(format!("{key}.json"));
        let mut record: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        match name {
            "AbilityFirstSucceedGroup" => {
                for child in [51, 60] {
                    record[child][2][4] = json!([0, 0]);
                    record[child][2][47] = json!("projectile_arrow");
                    record[child][2][57] = json!(0);
                }
            }
            "AbilitySelectableGroup" => {
                for slot in record[36][2][16].as_array_mut().unwrap() {
                    slot[0] = json!([0, 7409896551109491826_i64]);
                    slot[1] = json!([0, 0]);
                }
            }
            "AuraAbilityRealCheck" => {
                record[73][2][11] = json!([]);
                record[73][2][12] = json!([]);
                record[76][1] = json!("Torappu.Battle.TargetValidator");
                record[76][2].as_array_mut().unwrap().truncate(5);
            }
            // The export does not have the lease effect yet.
            "TimedTileLeaseAbility" => record[72][2][68] = json!(""),
            // The effect of its template is no matter of the component.
            "CachedBuffToCastTargetsBehaviour" => record[62][2][5][0][11] = json!("empty"),
            // One of its buffs replaces animations, which only the loader of a unit prepares.
            "UlpiaS3Ability" => record[134][2][11] = json!([]),
            // Every shipped one has a selector of P6: the order by damage and the kind of tiles here.
            "TraceTargetAbility" => {
                record[160][2][7] = json!(4);
                record[164][2][5] = json!(0);
            }
            _ => {}
        }
        let seen = Seen::default();
        let h = hierarchy(&file, &record, &p.schema, &seen).unwrap();
        let index = h.ids[&id];
        let c = &h.components[&index];
        assert_eq!(class(c), Some(name));
        let result = Log::load(|log| {
            let mut templates = Templates::new(
                crate::parts::NODES,
                &raw,
                (&data.buffs, &data.breaks),
                (&data.root, p),
            );
            let mut src = Sources {
                hierarchy: &h,
                searches: &mut Searches::default(),
                prefabs: p,
                board: &Blackboard::default(),
                user: User {
                    log,
                    file: &file,
                    path: name,
                },
                templates: Some(&mut templates),
                clips: None,
                hooks: &[],
                skill: None,
            };
            let mut graph = Components::default();
            Faults::read(|f| {
                if find(ABILITIES, name).is_some() {
                    let key = graph.read(f, &mut src, index)?;
                    if matches!(
                        name,
                        "AttachListenerToTileAbility"
                            | "KingdomZoneAbility"
                            | "TimedTileLeaseAbility"
                            | "Sbell2AttachListenerToTileAbility"
                            | "TriggerTileAbility"
                            | "AnimatedActionCastOnTileAbility"
                            | "ProjectileToTileOnceAbility"
                            | "ProjectileToTileAbility"
                            | "ProjectileToTileWithExtraActionsAbility"
                            | "WangVisualStoneMarkAbility"
                            | "SpawnTokenOnTileAbility"
                            | "SpawnTokenOnTileByIDAbility"
                            | "EbnhlzS2SpawnTokenAbility"
                    ) {
                        assert!(graph.specs[key.0].class.targets_tiles(), "{name}");
                    }
                } else {
                    let mut row = Row {
                        c,
                        ability: c.id,
                        f,
                        sources: &mut src,
                        graph: &mut graph,
                        children: Vec::new(),
                        passive: Arc::default(),
                        group_slots: None,
                        touches: false,
                    };
                    if let Some(read) = find(BEHAVIOURS, name) {
                        let behaviour = read(&mut row)?;
                        if name == "SharedCharacterRangeBehaviour" {
                            assert!(format!("{behaviour:?}").starts_with("Shared {"));
                        }
                        if name == "SetAtkScaleAsHostBasedFixed" {
                            assert_eq!(format!("{behaviour:?}"), "HostAttack");
                        }
                    } else {
                        find(CHECKERS, name).unwrap()(&mut row)?;
                    }
                    c.data.close(f);
                }
                Ok(())
            })
            .map_err(|why| log.broken(&file, name, &why))
        });
        if name == "MultiMeleeAttackWithSplashDmg" {
            let refusal = result.unwrap_err().to_string();
            assert!(
                refusal
                    .lines()
                    .all(|line| line.contains("Headb2S3HighlandAOE")
                        && line.contains("_firstIntervalTime")
                        && line.contains("Unity FixedUpdate")),
                "{refusal}"
            );
        } else if name == "ProhibitBuildInRangeAbility" {
            let refusal = result.unwrap_err().to_string();
            assert!(
                refusal.lines().all(|line| line
                    .ends_with("no part is registered for SetBuildableHighLightUpdaterDirty")),
                "{refusal}"
            );
        } else if let Err(e) = result {
            failures.push(format!("{name}: {e}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(names.is_empty(), "missing fixtures: {names:?}");
}

// The sole exported component is enemy-to-enemy. The two side fields are toggled in memory to load the version
// for operators through the same reader.
#[test]
fn link_validator_distinguishes_enemy_and_operator_links() {
    let p = PrefabData::open(Path::new("prefab_data")).unwrap();
    let file = Path::new("prefab_data/enemy/enemy_1369_bmbcar1.json");
    let mut record: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    let id = 913067385264314644_i64;
    for enemy in [true, false] {
        if !enemy {
            let row = record
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|r| r[0] == id)
                .unwrap();
            row[2][5] = json!(0);
            row[2][6] = json!(0);
        }
        let seen = Seen::default();
        let h = hierarchy(file, &record, &p.schema, &seen).unwrap();
        let v = &h.components[&h.ids[&id]];
        let path = "TokenOrHostTargetValidator";
        assert_eq!(super::super::common::short(v.name), path);
        let loaded = Log::load(|log| {
            Faults::read(|f| read_validator(f, &h, v, Some(User { log, file, path }), &mut vec![]))
                .map_err(|why| log.broken(file, path, &why))
        });
        let expected = if enemy {
            "Enemy"
        } else {
            "Cards { same: false }"
        };
        assert_eq!(format!("{:?}", loaded.unwrap().class), expected);
    }
}

fn read_enemy(p: &PrefabData, record: &[Value]) -> std::result::Result<String, String> {
    let (file, record, seen) = (Path::new("test"), Value::from(record), Seen::default());
    let h = hierarchy(file, &record, &p.schema, &seen).unwrap();
    let own = Log::load(|log| {
        let own = Faults::read(|f| super::super::enemy::read(f, &h));
        own.map_err(|why| log.broken(file, "test", &why))
    });
    own.map(|own| own.name.to_owned())
        .map_err(|why| why.to_string())
}

#[test]
fn r4_b4_extra_spine_layers_do_not_add_battle_components() {
    let p = &*super::super::shipped::LEVEL_INPUTS;
    let mut record: Vec<Value> =
        serde_json::from_str(p.enemy_record("enemy_10066_ftxjl").unwrap()).unwrap();
    let with = read_enemy(p, &record).unwrap();
    for class in ["SpineMixExtraLayer", "BuffBlackboardExtraLayer"] {
        let at = record
            .iter()
            .position(|r| r[1].as_str().unwrap().ends_with(class))
            .unwrap();
        let id = record.remove(at)[0].clone();
        for root in record.iter_mut().filter(|r| r[1] == "GameObject") {
            root[2][0].as_array_mut().unwrap().retain(|c| c[0][1] != id);
        }
        assert_eq!(read_enemy(p, &record).unwrap(), with);
    }
}

/// 2706B3C asks for the parent of a mount point. That of a prefab's root is not in its record.
#[test]
fn a_mount_point_on_the_root_is_refused() {
    let p = PrefabData::open(Path::new("prefab_data")).unwrap();
    let record = p.enemy_record("enemy_1007_slime").unwrap();
    let mut record: Vec<Value> = serde_json::from_str(record).unwrap();
    assert!(read_enemy(&p, &record).is_ok());
    let of = |own: &&mut Value| own[1] == "Torappu.Battle.SingleSpineAnimator";
    let animator = record.iter_mut().find(of).unwrap();
    let hit = &mut animator[2][15];
    assert_eq!(*hit, json!([0, 2830017907866269814_i64]));
    *hit = json!([0, 2285795184637376630_i64]);
    let why = read_enemy(&p, &record).unwrap_err();
    assert!(why.contains("_hitTransform"), "{why}");
}

/// SpineSkinAudioHooker 2A762D8, which only SpineAnimator.TryHookAudio 26BAFF0 calls, changes signals for the ear.
/// Without it the enemy is the same. An unknown component is refused (`what_no_table_has_is_refused_at_the_root_too`).
#[test]
fn an_audio_hooker_is_known_and_left_alone() {
    let p = PrefabData::open(Path::new("prefab_data")).unwrap();
    let read = |record: &[Value]| read_enemy(&p, record);
    for key in [
        "enemy_10022_vtskny",
        "enemy_10024_vtstrn",
        "enemy_10025_vtmstr",
    ] {
        let mut record: Vec<Value> = serde_json::from_str(p.enemy_record(key).unwrap()).unwrap();
        let hooker = |own: &Value| own[1].as_str().unwrap().ends_with("SpineSkinAudioHooker");
        let at = record.iter().position(hooker).unwrap();
        let with = read(&record);
        assert!(with.is_ok(), "{with:?}");
        let id = record.remove(at)[0].clone();
        for own in record.iter_mut().filter(|own| own[1] == "GameObject") {
            let parts = own[2][0].as_array_mut().unwrap();
            parts.retain(|part| part[0][1] != id);
        }
        assert_eq!(read(&record), with);
    }
}
