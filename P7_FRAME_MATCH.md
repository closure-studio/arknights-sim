# P7：逐帧匹配 99 份实机录像

前提：[P6](P6_BATTLE_PARTS.md) 按零件数排期。P7 换一个口径：**只看真实玩家录像能不能逐帧重放**。清单来自 99 局实测，不在这里的零件本轮不做。

现状是 **99 局中 13 局逐帧一致**，5 局有差异，3 局中途被拒，78 局加载失败。跑到结算的 18 局胜负全对，17 局结算帧也相同。主要缺口是加载，不是战斗规则。

**先做三件事：合入 `p6/int` 中已有的两处修复，重导特效索引，再补皮肤替换的核验。** 后两件做完，加载失败的 78 局中有 28 局不再有已知的加载原因。这是上限，不是预计一致数：新加载的局可能露出新的差异。

[输入和口径](#输入和口径) · [先做哪三件](#先做哪三件) · [规则差异](#规则差异) · [加载缺口](#加载缺口) · [中途被拒](#中途被拒) · [验收](#验收) · [未核实项](#未核实项) · [逐局清单](#逐局清单)

## 输入和口径

| 项 | 值 |
|---|---|
| 实机录像 | `tests/references/` 99 份，批次 `sql500-AJlSp4Gp`，编号 0001–0100，缺 0094。同一份在 `../battle-recordings/batch-0010/` |
| 资源版本 | `26-12-23-16-37-55-81331393`，录像与 `data/prefabs/` 相同 |
| 模拟输入 | 由 `coverage/battle_records.sql.gz` 的原始回放和编队经 `scripts/raw_replay_input.py` 生成，不取自录像头部 |
| 输入核对 | 99 局各对上唯一一条原始记录；关卡、种子、编队和操作与录像头部 99/99 一致 |
| 基线代码 | `main` `12951dcd`；`data/gamedata/buff_table.json` 有未提交的改动，只清除枚举字段的高位脏字节 |
| 产物 | `coverage/runs/sql500-AJlSp4Gp-sim/`：`inputs/`、`manifest.jsonl`、`actual/`、`sim.log`、`diff.log` |

- **一致**指 `trace_diff` 无差异。它不比 `snap` 的散列、`node` 的类名和部分 `log` 类型，见 [STAGE](docs/STAGE.md#比较和首差)。
- **加载原因**取自一次加载报出的全部原因。一局常有几个，各行局数不能相加。
- **不能去掉皮肤来绕过加载。** 试过：弹体出生点改变，原本一致的局也出现差异。

## 先做哪三件

| 次序 | 做什么 | 依据 |
|---:|---|---|
| 1 | 合入 `p6/int`（`9e7634c7`）中的光环刷新 `eed09d12` 和弹体朝向 `c7c2506a` + `9fd84eca` | 用该分支重跑 99 局：D1、D2 消失，已一致的 13 局不变。**整个分支不能直接合**：R9 记录它在旧录像上使 R5.37、R6.30、R6.88 退化，疑似来自弹体朝向这一对。`eed09d12` 可先单独合 |
| 2 | 用当前的 `actions.py` 重导 E1 的 39 个键 | 这些键被旧版导出器拒收，拒收它们的组件现在都已支持 |
| 3 | 支持 E2 的组件，并核验 S 的替换目标 | S 涉及 58 局，是最大的一项 |

`c7c2506a` 不能离开 `9fd84eca` 单独合（R9 审查结论）。那三局的旧录像已经删除，要重新隔离只能重录，或按静态证据审查。

## 规则差异

| 号 | 局 | 首差 | 实机与模拟器 | 状态 |
|---|---|---|---|---|
| D1 | 0097 | F4993，弹体 205 | 陈（`chen2`）三技能的弹体：实机不命中 uid 150，模拟器反复命中；结算 F6916，模拟器 F6914 | `p6/int` 已修，真因是弹体朝向 |
| D2 | 0039 | F548，uid 16 | 部署维什戴尔时少 `svash2_t_1[sp]`，SP 少 4。99 份录像中 24 份有这个 Buff | `p6/int` 已修：牌组费用改变后没有刷新光环 |
| D3 | 0080、0098 | F942、F224 | 同一步内再部署到沟渠：实机保留两个 `under_trench[tile]`，当帧加 `ally_under_trench[tile]`；模拟器先移除第一个，后者晚一帧。血量和位置不变。17 份录像有后一个 Buff | 待查 |
| D4 | 0039 | F245，uid 4 | `enemy_10262_dsjred` 的转向速度末位不同。位置最多差 0.0002，血量不变 | 待查，先比 `common_steer` 的运算次序和精度 |
| D5 | 0097 | F5479，uid 76 | 修好 D1 后露出：uid 223 同一步进入两个光环，实机先 index 0，模拟器先 1。结算帧已相同 | 待查，见 STAGE「接触的派发次序」 |
| D6 | 0100 | F3713，uid 61 | 已死亡、等待回收的敌人被实机挪了约 0.34 格，持续 12 帧到回收 | 待查，不影响战斗 |

D3 影响的录像最多，先做。D4 和 D6 放在最后，但严格一致仍要求解决。

## 加载缺口

“累计”是从上往下依次补完后，不再有已知加载原因的局数。

| 号 | 缺什么 | 涉及 | 只缺它 | 累计 |
|---|---|---:|---:|---:|
| E1 | 特效索引缺键，导出器已支持 | 32 | 1 | 1 |
| E2 | 特效索引缺键，导出器还不支持或要另查 | 37 | 2 | 5 |
| S | 皮肤的 `_replaceEffectPairs` 没有通过纯视觉核验，30 个皮肤 | 58 | 10 | 28 |
| T1 | 天赋 `BuffBlackboardStateHudPluginTalent`（`char_4217_makoto`） | 19 | 0 | 34 |
| T2 | act56side：`Act56SideBattleManagerIter2`、`Act56SideAssignSpRecoveryCompensation`、`Act56SideIter2SetDreamkeeperState` | 18 | 2 | 41 |
| T3 | `char_1015_aglna2` 三技能：`CastSkillWithLimitTimes` 引用的 `AnimatedActionToOwnerAbility` 不在技能或其组内 | 14 | 0 | 54 |
| T4 | act47side：`Act47SideAddForceToBalloon`、`MoveEnemyToTargetDirPos`、`AdjustVisualObjectHeight`、`FilterRootTileMotionModePassable`、`MarkEnemyHeightChanged` | 12 | 1 | 60 |
| T5 | act56side 其余：`Act56SideHandleProxyDamageTransfer`、`FilterByModifierDeltaType`、`CheckCanUseAbility`†、`CreateBuffToUid`†、`AssignAllBlackboardFromAnotherBuff`†、`FaceToLOrRViaMoreTargets`†，以及 `trap_340_dctnode` 的 `FoamSpreadAuraAbility._excludeUnbuildableTilesExceptOwner` | 6 | 0 | 65 |
| T6 | act47side 敌人：`CheckEnemySkillReady`；`enemy_10148_nsmos` 的 `_createBuffToTraceTarget`；`enemy_1579_nstmom` 的全零 `md4` 组件 | 4 | 0 | 68 |
| T7 | `char_4145_ulpia` 的动画混合，召唤物皮肤 `epoque#48` 缺烘焙 | 3 | 0 | 71 |
| T8 | 召唤物 `token_10055_phatm2_mndclv` 皮肤 `sightseer#4` 缺烘焙 | 2 | 0 | 72 |
| T9 | `IfContainsTargetsInAttackRange`、`PalsyBuffMaxCntUpdate` | 1 | 0 | 73 |
| T10 | `stage_table` 中 `sub_09-1-3` 的 `diffGroup` 取值不在枚举内 | 1 | 1 | 74 |
| T11 | `char_1051_headb2` 的 `_intervalTime` 需要 FixedUpdate 协程时钟。AGENTS.md 已建议暂缓 | 1 | 0 | 75 |
| T12 | `char_4146_nymph` 找不到模板 `nymph_s_2[trace_taregt]`（原文拼写） | 1 | 0 | 76 |
| T13 | `RangedAttackWithExtraActions` 中不带弹体预处理的 `ApplyElementDamage` | 1 | 0 | 77 |
| T14 | 0003 的操作引用了编队和关卡装置之外的卡片 | 1 | 0 | 78 |

† 未合并的 `p6/r9-w4` 有实现，但该分支的 R9 审查意见（第 8–12 条）尚未解决，只能参考。

### 特效索引

74 个键因 `_randomDelayToBorn` 要求证明没有随机抽取而被拒。旧导出的 `refused.tsv` 记有逐键原因：

| 归属 | 组件（键数） |
|---|---|
| E1，已支持，39 键 | `SwitchableRightEffect` 23、`FollowTileHeight` 6、`SwitchableEffectByFaceDirection` 5、`SwitchableEffectByBuffStackCnt` 2、`SwitchableThreeFaceEffect` 1、`SwitchableMultiEffectByBuffStackCnt` 1、`EmitterRandomGroup` 1 |
| E2，未支持，31 键 | `FollowOwner` 4、`TriggerAnimatorWhenFinish` 4、`OnFinishAnime` 4、`FlipViaProjectileDirection` 3、`PauseEffectIfDisappeared` 3、`PauseEffectWithAnimation` 2、`ColorModifier` 2；各 1 键：`SpecifyUnitModeEffect`、`OnPlayEmitterIf`、`SetAnimatorTriggerOnEvent`、`FollowOwnerRootTileHeight`、`PauseEffectIfSpineEvent`、`PauseEffectIfCharMenuNotOpen`、`SwitchAnimatorStateWhenFinish`、`FunnelHitEffect`、`FXInitBaseline` |
| E2，另查，4 键 | `common_ignite_attack` 要求皮肤替换；`effect`、`map_067_zudang_01` 没有拒收记录，前者疑似把黑板键当成了特效键；`zuole_skill_01_hit_01` 已收录但有随机步骤，不能略过 |

每支持一个组件，先在 `libil2cpp.so` 中确认它不读战斗随机流，并收齐子特效。不能为了放行把未知组件列入白名单。用法见[导出说明](tools/prefab-export/README.md#单位动作特效)。

### 皮肤替换

读取端（`src/stage/prefab/combat.rs`）要求替换的目标和已收录的原键都没有随机步骤。分两种情况处理：

- **目标未收录**，占大多数。先用当前导出器跑 `--skins`，按打印的拒收组件补支持。
- **两端都已收录但有随机步骤**：`char_4132_ascln@iteration#4`、`char_4121_zuole@nian#11`。重导无用，要让引擎按替换后的键执行随机步骤。

涉及局数最多的皮肤：`svash2@sale#20` 16、`wisdel@game#9` 11、`phatm2@sightseer#4` 10、`wisdel@sale#14` 9、`ines@ambienceSynesthesia#5` 9、`yu@nian#12` 9、`hsgma2@whirlwind#11` 8、`makoto@p3r#1` 7、`glady@boc#5` 6、`ascln@iteration#4` 4。

T7、T8 的两个召唤物皮肤在资源索引中本来没有烘焙，用的是 `EmptyAnimator`。应让读取端接受这种情况，不是补导。

## 中途被拒

| 号 | 局 | 原因 |
|---|---|---|
| X1 | 0023（F5209）、0050（F4304） | 澄闪（`char_377_gdglow`）的浮游炮弹体缺 `GdglowHitBehaviour`，即 P6 的 A2-152 |
| X2 | 0034（F385） | `char_497_ctable` 模式 1 的动画混合不满足现有的放行条件 |

## 验收

1. **只增不减。** [tests/baseline/references.txt](tests/baseline/references.txt) 列出已一致的局。回归测试模拟全部 99 局，要求一致的集合与名单完全相同；新一致的局在同一提交中加入名单，不删已有的行。
2. **按原版修规则。** 先在 `libil2cpp.so` 中找到依据，再改代码并补小测试。不能改录像、按关卡或干员特判，或放宽比较。
3. **每步报告四个数**：加载成功、跑到结算、逐帧一致、首差类别。胜负相同不算一致。
4. **合并前**执行 [README 离线验证](README.md#离线验证)。迭代时只跑：

```sh
cargo test --locked --offline --test stage_cases stage_replay::
# 看全部加载原因和每个单位的首差；输出目录须是新的
cargo run --release --locked --offline --example stage_sim -- data/gamedata data/prefabs tests/references --output <新目录>
cargo run --release --locked --offline --example trace_diff -- tests/references <新目录>
```

本轮目标是 99 局全部一致。T11 若继续暂缓，0095 单独列为例外。

## 未核实项

- E1 的键只确认了拒收它们的组件现已支持，还没有重导。同一个键可能还有别的未支持组件或子特效。
- `p6/int` 的三局退化没有隔离到具体提交。
- D3–D6 只有录像证据，原因未定位到代码。
- 99 局只覆盖 51 个关卡，没有集成战略等特殊玩法。全部一致也不能推出其他关卡正确。

## 逐局清单

代码见上文各表。空白表示已一致。

| 局 | 关卡 | 现状 | 缺口 |
|---|---|---|---|
| 0001 | `pro_b_2` | 加载失败 | E1 E2 |
| 0002 | `act55side_09` | 加载失败 | E1 E2 S T3 |
| 0003 | `pro_d_2` | 加载失败 | E1 E2 S T14 |
| 0004 | `act56side_07` | 加载失败 | T2 T5 |
| 0005 | `main_01-07` | 加载失败 | E1 E2 S |
| 0006 | `act55side_04` | 加载失败 | E1 E2 S |
| 0007 | `act47side_07` | 加载失败 | E1 S T4 |
| 0008 | `pro_b_1` | 一致 |  |
| 0009 | `wk_toxic_5` | 加载失败 | S |
| 0010 | `act56side_08` | 加载失败 | T2 |
| 0011 | `act55side_07` | 加载失败 | S T3 |
| 0012 | `act47side_05` | 加载失败 | E2 S T1 T4 |
| 0013 | `wk_melee_6` | 加载失败 | E1 E2 S |
| 0014 | `act56side_06` | 加载失败 | T2 |
| 0015 | `act55side_02` | 加载失败 | E1 E2 S T8 T9 |
| 0016 | `act47side_08` | 加载失败 | S T4 T6 |
| 0017 | `wk_kc_6` | 加载失败 | S |
| 0018 | `act47side_06` | 加载失败 | E1 E2 S T4 T7 |
| 0019 | `act56side_04` | 加载失败 | S T1 T2 T3 |
| 0020 | `act55side_01` | 加载失败 | E1 |
| 0021 | `act55side_08` | 加载失败 | S T1 T3 |
| 0022 | `pro_d_1` | 一致 |  |
| 0023 | `wk_fly_5` | 被拒 | X1 |
| 0024 | `act56side_05` | 加载失败 | S T1 T2 |
| 0025 | `act56side_01` | 加载失败 | T2 T3 |
| 0026 | `pro_c_2` | 一致 |  |
| 0027 | `pro_a_2` | 加载失败 | S |
| 0028 | `sub_02-12` | 一致 |  |
| 0029 | `main_07-06` | 加载失败 | E1 E2 S |
| 0030 | `act55side_05` | 加载失败 | E1 E2 S T3 |
| 0031 | `wk_melee_5` | 加载失败 | S |
| 0032 | `act55side_06` | 加载失败 | E1 E2 T1 |
| 0033 | `act47side_04` | 加载失败 | E1 E2 S T4 T6 T8 |
| 0034 | `wk_kc_5` | 被拒 | X2 |
| 0035 | `pro_c_1` | 加载失败 | S |
| 0036 | `act56side_03` | 加载失败 | S T1 T2 |
| 0037 | `wk_kc_4` | 加载失败 | E2 S T1 T3 |
| 0038 | `main_05-05` | 加载失败 | S |
| 0039 | `act55side_03` | 有差异 | D2 D4 |
| 0040 | `sub_03-3-1` | 加载失败 | E2 T1 |
| 0041 | `main_08-13` | 加载失败 | E1 S |
| 0042 | `pro_a_1` | 一致 |  |
| 0043 | `act56side_02` | 加载失败 | S T2 T5 T12 |
| 0044 | `sub_04-2-3` | 一致 |  |
| 0045 | `sub_03-2-2` | 加载失败 | E1 S |
| 0046 | `wk_armor_4` | 一致 |  |
| 0047 | `act46side_01` | 一致 |  |
| 0048 | `act47side_01` | 加载失败 | T4 |
| 0049 | `main_14-10` | 加载失败 | E1 E2 S |
| 0050 | `main_07-05` | 被拒 | X1 |
| 0051 | `sub_09-1-3` | 加载失败 | T10 |
| 0052 | `act55side_09` | 加载失败 | E1 E2 S T3 |
| 0053 | `main_01-07` | 加载失败 | E1 E2 |
| 0054 | `act56side_07` | 加载失败 | E1 E2 T2 T5 |
| 0055 | `act47side_07` | 加载失败 | S T4 T7 |
| 0056 | `pro_d_2` | 加载失败 | S |
| 0057 | `act55side_04` | 加载失败 | E1 E2 S T1 |
| 0058 | `act55side_07` | 加载失败 | S T1 |
| 0059 | `act47side_05` | 加载失败 | E2 S T4 |
| 0060 | `act56side_08` | 加载失败 | S T1 T2 |
| 0061 | `wk_melee_6` | 加载失败 | T1 T3 |
| 0062 | `pro_b_2` | 加载失败 | E1 E2 S |
| 0063 | `wk_toxic_5` | 加载失败 | E2 |
| 0064 | `act56side_06` | 加载失败 | T2 T5 |
| 0065 | `wk_kc_6` | 加载失败 | E1 E2 S T7 |
| 0066 | `act47side_08` | 加载失败 | S T4 T6 |
| 0067 | `act47side_06` | 加载失败 | E1 E2 T4 |
| 0068 | `wk_fly_5` | 加载失败 | E1 E2 S |
| 0069 | `act55side_08` | 加载失败 | E1 E2 S |
| 0070 | `pro_c_2` | 加载失败 | S T3 |
| 0071 | `act56side_05` | 加载失败 | S T2 |
| 0072 | `act56side_01` | 加载失败 | T2 T3 |
| 0073 | `pro_a_2` | 加载失败 | S |
| 0074 | `act56side_04` | 加载失败 | S T1 T2 T3 |
| 0075 | `pro_c_1` | 一致 |  |
| 0076 | `act55side_05` | 加载失败 | E2 |
| 0077 | `act55side_06` | 加载失败 | E1 E2 S T1 |
| 0078 | `pro_d_1` | 一致 |  |
| 0079 | `act55side_01` | 加载失败 | E1 S |
| 0080 | `act55side_02` | 有差异 | D3 |
| 0081 | `act47side_04` | 加载失败 | E1 E2 S T4 T6 |
| 0082 | `wk_melee_5` | 加载失败 | S |
| 0083 | `act56side_02` | 加载失败 | E1 E2 S T1 T2 T5 |
| 0084 | `pro_a_1` | 加载失败 | S |
| 0085 | `act46side_01` | 加载失败 | E1 E2 S T1 T3 |
| 0086 | `act56side_03` | 加载失败 | S T1 T2 |
| 0087 | `wk_kc_5` | 一致 |  |
| 0088 | `pro_b_1` | 加载失败 | E2 T13 |
| 0089 | `sub_04-2-3` | 一致 |  |
| 0090 | `main_01-07` | 一致 |  |
| 0091 | `act56side_07` | 加载失败 | E2 T2 T5 |
| 0092 | `act47side_07` | 加载失败 | E1 E2 S T4 |
| 0093 | `act55side_09` | 加载失败 | S T1 |
| 0095 | `act56side_08` | 加载失败 | S T1 T2 T3 T11 |
| 0096 | `wk_melee_6` | 加载失败 | E2 S |
| 0097 | `pro_b_2` | 有差异 | D1 D5 |
| 0098 | `act55side_07` | 有差异 | D3 |
| 0099 | `wk_toxic_5` | 加载失败 | E2 S |
| 0100 | `pro_d_2` | 有差异 | D6 |
