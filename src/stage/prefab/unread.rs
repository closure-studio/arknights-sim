//! Which fields of the components that a run takes nobody has read.
use super::*;
use Unused::{Baked, Battle, Native};
use std::cell::RefCell;
use std::collections::HashSet;

/// What no reader asks for, by a field that marks the class or the object which has it: only that one and
/// those derived from it declare the mark. A reader names what only some values of other fields let native
/// read.
const UNREAD: &[(&str, Unused, &[&str])] = &[
    // The record names its class.
    ("m_Script", Native, &["m_Name", "m_Script"]),
    (
        "_triggerDelta",
        Battle,
        &[
            "_addSpellCntToAllHitSignalId",
            "_addSpellCntToAllSignalId",
            "_addSpellCntToLastSignalId",
            "_addSpellCntToSignalId",
            "_onlyTrigAudioSignalForFirstHit",
            "_onlyTrigAudioSignalForFirstSpell",
            "_onlyTrigAudioSignalForFirstOne",
        ],
    ),
    ("SerializedState", Native, &["SerializedObjectReferences"]), // An empty state refers to none.
    (
        "_createEffectOnDummy",
        Battle,
        &["_createEffectOnDummy", "_effects"],
    ),
    ("_forceTick", Battle, &["_effects"]),
    // The selectors: only under a flag that must be zero (2B256B8, 2B25754, 2B25610).
    (
        "_targetSide",
        Native,
        &[
            "_abnormalCombo",
            "_abnormalFlag",
            "_excludeAbnormalFlag",
            "_professionMask",
            "_unitTypeMask",
        ],
    ),
    // The options of a validator (2B25538): the first two are only for targets of another side and for a
    // `purposeMask`, the others only under flags that must be zero.
    (
        "enableAdvancedOptions",
        Native,
        &[
            "ignoreMotionMode",
            "ignoreHealFree",
            "abnormalCombo",
            "abnormalFlag",
            "containAbnormalFlag",
            "excludeAbnormalFlag",
            "onlyIgnoreSomeOfTargetFreeCase",
            "unitTypeMask",
        ],
    ),
    // For values of `_secondaryFilter` that the reader does not accept (2B19BE4).
    ("_secondaryFilter", Native, &["_buffKey", "_buffKeyPairs"]),
    (
        "_overwriteTalentKey",
        Native,
        &[
            "_scaleCertainKeyList", // `_scaleCertainKeyFlag`
            "_scaleModeIndices",    // `_scaleCertainMode`
        ],
    ),
    // Every skill.
    (
        "_maxTriggerTime",
        Battle,
        &[
            "_beginEffect",
            "_earlyVoice",
            "_forceToShowRange",
            "_forceUseBaseShowRange",
            "_hasUniStackColor",
            "_hideHudSkillStackCount",
            "_hideRangeToShow",
            "_hideSkillStackCount",
            "_playCharWordVoice",
            "_playCharWordWithPassiveType",
            "_rangeToShow",
            "_showProgressToNext",
            "_showSpAsBulletMode",
            "_showSpBarEvenHidden",
            "_showSpRatioAsProgress",
            "_useFaceVector", // Of the effect and the sound at the begin (2A5803C).
        ],
    ),
    // `_playSkillBeginAnim` (2A56948).
    (
        "_maxTriggerTime",
        Native,
        &[
            "_beginAnim",
            "_beginAnimDown",
            "_beginAnimValidator",
            "_forceAnimFaceToDefault",
        ],
    ),
    // Every unit.
    (
        "_modes",
        Battle,
        &[
            "_deadEffect",
            "_defaultBodyColor",
            "_effectTransform",
            "_hideShadowOnRecycle",
            "_hudPluginReplacePairs",
            "_overrideGraphicBound", // Nothing but the interface asks for it (2BC4980).
            "_shadow",
            "_showDebugName",
            "_startEffect",
            "_uiMountPoint",
            "_unitHudOffset",
        ],
    ),
    (
        "_withdrawCostRecoverRatio",
        Battle,
        &[
            "_directionIndicator",
            "_disableCharInfoPanel",
            "_disableClickCharacterInfo",
            "_disableSetDirectionWhenDummy", // 2B5FA30, of an operator that a player drags.
            "_dontMoveCameraWhenFocus",
            "_onlyPlayStartEffectOnce",
            "_playStartVocal",
            "_showDeadTweenColor",
            "_skillUiFollowHeadPint",
            "_skipBornAudioOnMoveLikeRespawnSelf",
            "_useIdForAudioSignalMask",
        ],
    ),
    (
        "_canNotExit",
        Battle,
        &[
            "_alwaysHideHp",
            "_alwaysShowHp",
            "_audioSignalUseId",
            "_disableBornTweenColor",
            "_disableRenderLocateRange",
            "_hideBulletSpModes",
            "_hideShadowOnReset",
            "_showSpAsBulletMode",
        ],
    ),
    (
        "_generalAbilities",
        Battle,
        &[
            "_alwaysHideHp",
            "_alwaysHideSp",
            "_hideUIAttackRange",
            "_overrideDeadEffect",
            "_overrideStartEffect",
        ],
    ),
    (
        "_cardPolicy",
        Battle,
        &[
            "_alwaysHideHp",
            "_alwaysShowHp",
            "_alwaysHideSp",
            "_asRewardCardInLegionMode",
            "_forceUseAllyHud",
            "_setTileGraphicDirtyWhenSwitchMode",
        ],
    ),
    (
        "_syncSpViaTiles",
        Battle,
        &[
            "_disableUIHub",
            "_disableUIHubExceptCustom",
            "_hideSpBarWhenEmpty",
            "_hideSpBarWhenFull",
            "_hideSpBarWhenSkill",
            "_hideSpBarWhenNotHaveSkill",
        ],
    ),
    (
        "_giantBossInfoType",
        Battle,
        &[
            "_useNormalHud",
            "_hudOffset",
            "_hudScale",
            "_avatarOffset",
            "_avatarSize",
            "_hideAvatarBackground",
            "_enableSpSliderWarning",
            "_hudDelayToAppear",
            "_hideHpSlider",
            "_hideSpSlider",
            "_giantBossInfoType",
        ],
    ),
    (
        "_minBlockDistToTarget",
        Battle,
        &["m_defaultColliderDatas", "m_directionColliderDatas"],
    ),
    ("_dropEffect", Battle, &["_dropEffect"]),
    // The animators. The bake record has the mount points of each clip.
    (
        "_spineScale",
        Battle,
        &[
            "_cacheBoundsCenter",
            "_enableShowDamageFlash",
            "_resetSkinToInitial",
            "_shadowTransform",
            "_spineScale", // Of the pages that show the spine: 36B0F30, 36DC494, 36DE850.
            "_spineSkins",
        ],
    ),
    (
        "_spineScale",
        Baked,
        &[
            "_back",
            "_down",
            "_front",
            "_headTransform",
            "_hitTransform",
            "_muzzleTransform",
            "_specialPoint0",
            "_specialPoint1",
            "_specialPoint2",
            "_specialPoint3",
            "_specialPoint4",
            "_specialPoint5",
            "_specialPoint6",
            "_specialPoint7",
            "_specialPoint8",
            "_specialPoint9",
            "_specialPoint10",
            "_specialPoint11",
            "_specialPoint12",
            "_specialPoint13",
            "_specialPoint14",
            "_specialPoint15",
            "_useNewSpineFormat",
        ],
    ),
    (
        "muzzlaTransform",
        Baked,
        &[
            "headTransform",
            "hitTransform",
            "muzzlaTransform",
            "shadowTransform",
            "specialPoint0",
            "specialPoint1",
            "specialPoint2",
            "specialPoint3",
            "specialPoint4",
            "specialPoint5",
            "specialPoint6",
            "specialPoint7",
            "specialPoint8",
            "specialPoint9",
            "specialPoint10",
            "specialPoint11",
            "specialPoint12",
            "specialPoint13",
            "specialPoint14",
            "specialPoint15",
            "specialPoint16",
            "specialPoint17",
            "specialPoint18",
            "specialPoint19",
            "specialPoint20",
            "specialPoint21",
            "specialPoint22",
            "specialPoint23",
        ],
    ),
    ("_spineScale", Native, &["_flyHitOffset"]), // Only an operator in the air has it, and none is (26A6F60).
    ("animKey", Native, &["ignoreMissing"]),
    (
        "skeletonDataAsset",
        Battle,
        &[
            // What it plays until its unit is born.
            "_animationName",
            "initialSkinName",
            "loop",
            "addNormals",
            "calculateTangents",
            "clearStateOnDisable",
            "disableRenderingOnOverride",
            "fixDrawOrder",
            "immutableTriangles",
            "maskInteraction",
            "maskMaterials",
            "pmaVertexColors",
            "separatorSlotNames",
            "singleSubmesh",
            "tintBlack",
            "useClipping",
            "zSpacing",
        ],
    ),
    ("m_IsTrigger", Native, &["m_Density"]), // `m_UseAutoMass` (libunity 56EB10)
    ("m_BodyType", Native, &["m_AngularDrag"]), // `m_Constraints` 4 stops every rotation.
    // No body rests as long as a force acts, and a pushed one leaves UNBALANCE before it could.
    ("m_BodyType", Native, &["m_SleepingMode"]),
    // A tile.
    (
        "_injectEnvDmgFlagToBlackboard",
        Battle,
        &[
            "_allGraphicList",
            "_effect",
            "_graphic",
            "_setHoldEffectToEffectHolder",
        ],
    ),
    // The level replaces the first (2986B04). The other adds to the board of a tile, and none has one yet
    // (2986E2C-4C).
    (
        "_injectEnvDmgFlagToBlackboard",
        Native,
        &["_data", "_injectEnvDmgFlagToBlackboard"],
    ),
    // The projectiles.
    (
        "_actionController",
        Battle,
        &[
            "_clearMainEffectWhenReached",
            "_overrideAudioSignal",
            "_stopGraphicProjectileWhenClearMainEffect",
        ],
    ),
    (
        "_forceReachedWhenTimeup",
        Battle,
        // The second takes the z of its place and not that of its transform (29DDA84), which are the same.
        &["_exactMatchCameraForward", "_fixProjectileZWhenReached"],
    ),
    (
        "_forceReachedWhenTimeup",
        Native,
        &["_predefinedLocation"], // `_flyToPredefinedLocation`
    ),
    ("_moveType", Battle, &["_drawFuncTurnAndWaveDebugLine"]),
    ("_moveType", Native, &["_moveTypeData"]), // The movements by a function (2ED1E10).
];

/// The values of a record that someone has read, or named as unused.
#[derive(Default)]
pub(super) struct Seen(RefCell<HashSet<*const Value>>);

impl Seen {
    pub fn add(&self, value: &Value) {
        self.0.borrow_mut().insert(value);
    }

    fn has(&self, value: &Value) -> bool {
        self.0.borrow().contains(&std::ptr::from_ref(value))
    }
}

impl<'a> Slot<'a, '_> {
    /// Its fields by name, each with its value and its node of the schema.
    fn fields(&self) -> impl Iterator<Item = (&'a str, &'a Value, &'a Value)> + use<'a> {
        let nodes = self.node[3].as_array().into_iter().flatten();
        let value = self.field.value;
        let fields = nodes.enumerate();
        fields.filter_map(move |(i, node)| Some((node[1].as_str()?, value.get(i)?, node)))
    }

    /// Names fields that nobody reads.
    pub(super) fn ignore(&self, _: Unused, names: &[&str]) {
        let unused = self.fields().filter(|(name, ..)| names.contains(name));
        unused.for_each(|(_, value, _)| self.seen.add(value));
    }

    /// Reports every field that nobody has read. Whoever takes a component closes it once it has read it, as
    /// `f` names it. Of an object below it whose own fields nobody has asked for, whoever has read it has
    /// taken the whole.
    pub(super) fn close(&self, f: &Faults<'_>) {
        if self.declares("m_Enabled") {
            let enabled = self.value("m_Enabled");
            let enabled = enabled.is_some_and(|on| *on == 1 || *on == true);
            let rule = Rule::Abilities("require an enabled component");
            f.check(enabled, "m_Enabled", rule);
        }
        for (mark, why, names) in UNREAD {
            if self.declares(mark) {
                self.ignore(*why, names);
            }
        }
        for (name, value, node) in self.fields() {
            if !self.seen.has(value) {
                f.unread(name);
                continue;
            }
            let array = &node[3][0];
            let list = array[0] == "Array";
            let (items, node) = match value.as_array() {
                Some(items) if list => (&**items, &array[3][1]),
                _ => (std::slice::from_ref(value), node),
            };
            for (i, value) in items.iter().enumerate() {
                let field = Field {
                    value,
                    ..self.field.clone()
                };
                let below = Slot {
                    field,
                    node,
                    seen: self.seen,
                };
                if below.fields().any(|(_, value, _)| self.seen.has(value)) {
                    let place = if list {
                        format!("{name}[{i}].")
                    } else {
                        format!("{name}.")
                    };
                    below.close(&f.below(&place));
                }
            }
        }
    }
}

#[test]
fn every_unread_field_is_one_of_an_object_with_its_mark() {
    let mut objects = Vec::new();
    fn collect(node: &Value, objects: &mut Vec<BTreeSet<String>>) {
        let below = node[3].as_array().into_iter().flatten();
        objects.push(
            below
                .clone()
                .filter_map(|f| Some(f[1].as_str()?.into()))
                .collect(),
        );
        below.for_each(|node| collect(node, objects));
    }
    let types = Log::default()
        .json(Path::new("prefab_data/schema.json"))
        .unwrap();
    for ty in types.as_array().unwrap() {
        collect(&ty["tree"], &mut objects);
    }
    for (mark, _, names) in UNREAD {
        for name in *names {
            let known =
                |fields: &&BTreeSet<String>| fields.contains(*mark) && fields.contains(*name);
            assert!(
                objects.iter().any(|fields| known(&fields)),
                "{mark}: {name}"
            );
        }
    }
}
