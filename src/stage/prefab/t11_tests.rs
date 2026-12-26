//! Keep the exported and constructed witnesses separate. A missing script in schema.json
//! means that not even the serialized component is available in this checkout.
use super::*;
use crate::parts::{SELECTORS, SKILLS, TALENTS, VALIDATORS, find};
use serde_json::json;
use std::sync::LazyLock;
static PREFABS: LazyLock<PrefabData> =
    LazyLock::new(|| PrefabData::open(Path::new("prefab_data")).unwrap());

#[test]
fn t11_exported_card_triggers_and_tagged_selector() {
    for (name, key, id, kind) in [
        (
            "CardWithProperCountTrigger",
            "enemy_1570_ymgscm",
            6601271485310202923_i64,
            "Count(\"trap_255_pckzhn\", 0, 1)",
        ),
        (
            "GainCardTrigger",
            "enemy_6004_pleslm",
            -1162923217682253764,
            "Gain(\"trap_073_btauntcard\", true)",
        ),
        (
            "DeckCardAddBuffTrigger",
            "enemy_6005_llstone",
            -8787736926507324693,
            "Buff(\"llstone_card_durance\", true, true, true)",
        ),
        (
            "AdvancedSelectorWithTagAndBuffKey",
            "enemy_10003_trwlpl",
            4952523694611373630,
            "Tagged {",
        ),
    ] {
        let file = Path::new("prefab_data/enemy").join(format!("{key}.json"));
        let raw = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        let seen = Seen::default();
        let h = hierarchy(&file, &raw, &PREFABS.schema, &seen).unwrap();
        assert_eq!(common::short(h.components[&h.ids[&id]].name), name);
        Log::load(|log| {
            Faults::read(|f| {
                let class = if name.ends_with("Trigger") {
                    let mut searches = crate::entity::Searches::default();
                    search::any_trigger(f, &h, id, false)?.set_up(&mut searches);
                    format!("{:?}", searches.triggers[0].class)
                } else {
                    let data = search::selector(f, &h, Some(id), false, false)?.search();
                    assert!(data.range.is_some());
                    format!("{:?}", data.class)
                };
                assert!(class.starts_with(kind), "{class}");
                Ok(())
            })
            .map_err(|why| log.broken(&file, name, &why))
        })
        .unwrap();
    }
}
fn absent(name: &str) {
    assert!(
        !PREFABS.schema.keys().any(|key| common::short(key) == name),
        "load the now-exported {name} via its component"
    );
}
#[test]
fn t11_device_scripts_absent_from_local_export() {
    for name in [
        "Token",
        "Trap",
        "MapDependentTrap",
        "BossHudTrap",
        "GiantTrap",
        "RallyPoint",
        "PropLikeTrap",
        "PropLikeStaticBlockToken",
        "SandboxResTrap",
        "SandboxV3ResTrap",
    ] {
        absent(name);
        let (_, _, read) = UNITS
            .iter()
            .find(|row| common::short(row.0) == name)
            .unwrap();
        let trap = !matches!(name, "Token" | "PropLikeStaticBlockToken");
        let mut fields = json!({"_sideType":1,"_cardPolicy":1,"_isInfinity":false,"_rechargeOnlyOnce":false,"_notShowInDeck":false,"_ignoreExcludeFromBattle":false,"_category":2,"_hideTileOptions":false,"_rewriteTileOptions":false,"_disableRotateWhenDead":false});
        if trap {
            let extra = json!({"_syncSpViaTiles":false,"_customInitHpRatio":false,"_customRecycleDelay":false,"_withdrawable":true,"_ignoreParentWithdrawable":false,"_initHpRatio":1.0,"_overrideRecycleDelay":0.0,"_hitRangeId":null,"_blockRadiusSquare":0.25,"_alwaysBlockFreeOptimize":false});
            fields
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
        }
        if name == "RallyPoint" {
            fields["_retainedBuffsWhenDead"] = json!([]);
        }
        let class = Log::load(|log| {
            let mut o = Field::root(log, Path::new(name), &fields).object()?;
            let class = read(&mut o)?;
            o.close();
            Ok(class)
        })
        .unwrap();
        let t = class.token_data().unwrap();
        assert_eq!(
            (t.trap, t.rally, t.static_block, t.resource),
            (
                trap,
                name == "RallyPoint",
                name == "PropLikeStaticBlockToken",
                name.starts_with("Sandbox")
            ),
            "{name}"
        );
    }
}
#[test]
fn t11_talent_scripts_absent_from_local_export() {
    let selector = json!({"categoryMask":1,"onlySelectMe":false,"excludeMe":false,"filterTag":"","subprofessionTag":"","excludeNotShowInCardList":false,"excludeHiddenByCardState":false,"excludeNotInHand":false,"enableOverride":false,"mapTags":[]});
    let grants = json!({"selector":selector,"minCntToTrig":1,"useOtherSelectorWhenGetBuff":false});
    let runtime = json!({"selector":selector,"minCntToTrig":1,"trackSourceCardInCardBuff":false});
    for (name, fields) in [
        ("DeckTalentToAddMaxCost", json!({})),
        ("DeckTalentToModifyRespawnMaxMultiplier", json!({})),
        ("DeckTalentToAddCardCost", json!({"_selector":selector})),
        (
            "DeckTalentToAddMinCostWithBuff",
            json!({"_deckBuffs":[],"_options":grants,"_minCostDelta":1,"_minCostExtremeSetting":{"key":"test","takeMax":true}}),
        ),
        ("DeckBuffTalent", json!({"_deckBuffs":[],"_options":grants})),
        (
            "DeckTalentToModifyHealScaleByCost",
            json!({"_deckBuffs":[],"_options":grants,"_maxCost":10}),
        ),
        (
            "DecklikeRuntimeCostTalent",
            json!({"_options":runtime,"_runtimeCost":-1,"_costScale":{"_serializedValue":4294967296_i64},"_multiplierOffset":{"_serializedValue":0},"_advancedCardBuildState":0}),
        ),
        (
            "DeckMiscTalent",
            json!({"_options":runtime,"_dontOccupyDeployCnt":false,"_additionBuildableType":1,"_additionMask":2,"_ignoreBuildableTypeTileTypes":0}),
        ),
    ] {
        absent(name);
        let read = find(TALENTS, name).unwrap();
        Log::load(|log| {
            let mut o = Field::root(log, Path::new(name), &fields).object()?;
            let class = read(&mut o)?;
            assert!(class.deck_modifier().is_some(), "{name}");
            o.close();
            Ok(())
        })
        .unwrap();
    }
}
#[test]
fn t11_remaining_script_dependencies_not_in_local_schema() {
    absent("CastTokenSkill");
    assert!(find(SKILLS, "CastTokenSkill").is_some());
    for name in ["TokenOrHostSelector", "AdvancedSelectorTokenOrHost"] {
        absent(name);
        assert!(find(SELECTORS, name).is_some());
    }
    for name in ["OriginCostTargetValidator", "InTokenAttackRangeValidator"] {
        absent(name);
        assert!(find(VALIDATORS, name).is_some());
    }
    // FilterByTileOption is an inline JSON condition on trap_494_xbasky; no trap records here.
    let gate = crate::parts::tile::BUILD_CONDITIONS
        .iter()
        .find(|r| r.0 == "FilterByTileOption")
        .unwrap()
        .1;
    let value = json!({"_checkBuildableType":false,"_checkPassableMask":true,"_passableMask":"WALK_ONLY","_checkBuildableMask":false,"_excludeTileTypes":false});
    assert_eq!(gate(&value).unwrap().passable, Some(1));
}
