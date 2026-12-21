# 关卡、干员部署、普攻与回放验收

Android **2.8.01**（220），ArkHook FastLoad + Manual，自动回放。游戏数据（镜像 `eac2158d`）、预制体数据和设备使用同一资源版本 `Res:26-12-16-16-43-14-34448931`。**18 个关卡行能加载并跑到胜负，其中 14 关有 21 局原生记录。逐帧校准只指这些条件下这 21 局的下列记录。**（[资源包清单](evidence/stage/bundles.txt)第 1–3 行；补遗 G5、§3.8–3.9；E4 Runs、Finding 3。）

## 构建与证据

[docs/evidence/stage/bundles.txt](evidence/stage/bundles.txt) 记的是设备文件 `libil2cpp.so`，SHA-256 为 `5fc9093352c4d1aa83c8183a374360cdad7a38270ec4ab8455e4abbf72789c34`。本文 RVA 来自静态分析用的内存映像，SHA-256 为 `57bac22255056069fb67279d04bc59cd4bce8223f08699f59f8bdf02a238c671`。探针在进程中核对代码位置，未逐字节比较两个文件（[docs/COROUTINES.md](COROUTINES.md)「构建与方法」、终稿:1429）。

下列证据留在校准机的 `.agent-tools/`，冒号后为行号。关卡证据中提交预制体数据 `prefab_data/`、资源包清单和由原生日志导出的参考轨迹 [tests/references/](../tests/references)；原生日志不提交。

| 简称 | 本地文件 |
|---|---|
| E4 | `probe/p4-e4/report.md` 的「E4 —」节；原生日志为 `probe/p4-e4/raw/<run>/probe/events.jsonl`，采样点见 `probe/p4-e4/src/p3.ts` |
| E0 | `evidence/stage/report.md`，无干员机制的校准报告 |
| 终稿、补遗、勘误一、勘误二 | `scan/p3-arb-final.md`、`scan/p3-arb-final-addendum.md`、`scan/p3-arb-errata-1.md`、`scan/p3-arb-errata-2.md` |
| 总表、增补、设计、出怪 | `scan/p3-arb-report.md`、`scan/p3-arb-addendum.md`、`scan/p3-arb-ruling-r3-design.md`、`scan/p3-arb-ruling-spawn-counts.md` |
| 移动、调度、地图 | `scan/p3-xrev-report.md`、`scan/p3-xrev2-report.md`、`scan/p3-xrev3-report.md` |
| RX、R1b、R4、R5 复核 | `scan/p3-rx-verdict.md`、`scan/p3-r1b-review.md`、`scan/p3-r4-review.md`、`scan/p3-r5-review2.md` |
| P3.1 裁决、导出说明、验证报告 | `p31/arb-ruling.md`、`p31/export/README.md`、`p31/verify/report.md` |

## 哪些结果经过回放

**整局比对，不设容差。** 按发生顺序比对波次开始和放行、每次动作分派、局内每次分配及 UID、每次出怪的帧、预制体、路线、位置位型、脚点偏移位型和名单计数。从出生到回收或终局帧结束，逐次比较敌人更新的状态、检查点下标、位置和速度位型。漏怪比帧、位置、名单、生命；回收比帧、UID、计数；终局比帧、阶段、结果、生命和计数。另比开局和费用、卡牌、部署与撤退、干员状态以及双方出生面板。普攻比阻挡顺序、目标、冷却、动画事件、效果、投射物生命周期、HP 变化和死亡链。共 348 个敌人、177,216 次敌人更新、361 对初始化与出生面板、456 次施放、257 枚投射物、426 次伤害、50 次击杀和 2 次干员死亡，6 胜 15 负，合计 194,453 条。

参考局取自 E4 的六次无干员运行（agent `1ad371a1`）：`09-r0-rtA`、`10-r0-rtB`、`11-r0-rtC`、`13-r0-rxA`、`14-r0-rxB`、`15-r0-rxC`，共 14 局，每关一局；另有 `17-sA` 第 0–2 局 S1（无交战的部署与撤退）、S2（斑点击杀全部敌人）、S3（斑点撤退后泡泡接替，再撤退），`08-g` 的 G（杜林阻挡后阵亡），`19-sB` 第 0–2 局依次为 S5、S4、S6（巡林者和杜林）。各局战斗种子均为 `78182649`。计数器取 `StartGame` 时的全局 UID 计数器；F 为帧，P 为阶段。末列为参考的记录条数，不含头部（E4 表「Acceptance per battle」）。

| 关卡 | 计数器 | 初始生命 / 波数 | 出怪 / 预览 / 漏怪 / 回收 | 敌人更新 | 胜负、余命、终局 | 条数 |
|---|---:|---|---|---:|---|---:|
| `main_00-01` | 26 | 20 / 1 | 11 / 10 / 11 / 11 | 7106 | 胜 9，F2620 P7 | 7297 |
| `main_00-02` | 26 | 15 / 3 | 14 / 12 / 14 / 14 | 8320 | 胜 1，F3958 P7 | 8540 |
| `main_00-04` | 27 | 15 / 2 | 16 / 14 / 15 / 13 | 11132 | 负 0，F3689 P3 | 11365 |
| `main_00-05` | 85 | 15 / 1 | 23 / 8 / 15 / 14 | 9560 | 负 0，F2839 P3 | 9819 |
| `main_00-09` | 75 | 15 / 1 | 32 / 4 / 15 / 14 | 11213 | 负 0，F1387 P3 | 11460 |
| `main_00-10` | 29 | 10 / 1 | 11 / 8 / 10 / 9 | 5170 | 负 0，F1457 P3 | 5312 |
| `main_01-01` | 146 | 10 / 1 | 15 / 8 / 10 / 9 | 4745 | 负 0，F1940 P3 | 4924 |
| `main_01-09` | 28 | 8 / 1 | 16 / 12 / 8 / 6 | 7805 | 负 0，F2335 P3 | 8004 |
| `main_02-01` | 87 | 8 / 1 | 15 / 4 / 8 / 7 | 8170 | 负 0，F1662 P3 | 8327 |
| `main_04-02` | 29 | 5 / 1 | 8 / 4 / 5 / 4 | 6375 | 负 0，F1804 P3 | 6495 |
| `main_06-01` | 136 | 5 / 1 | 10 / 6 / 5 / 4 | 4361 | 负 0，F1820 P3 | 4495 |
| `wk_armor_1` | 139 | 10 / 1 | 16 / 4 / 10 / 9 | 15302 | 负 0，F2213 P3 | 15486 |
| `wk_armor_2` | 179 | 8 / 1 | 12 / 8 / 8 / 7 | 10044 | 负 0，F2175 P3 | 10211 |
| `wk_melee_1` | 189 | 10 / 1 | 19 / 10 / 10 / 8 | 7325 | 负 0，F2299 P3 | 7486 |
| `main_00-01` S1 | 10 | 20 / 1 | 11 / 10 / 11 / 11 | 7106 | 胜 9，F2620 P7 | 7584 |
| `main_00-01` S2 | 44 | 20 / 1 | 11 / 10 / 0 / 11 | 7341 | 胜 20，F2884 P7 | 9073 |
| `main_00-09` S3 | 77 | 15 / 1 | 32 / 4 / 15 / 18 | 14885 | 负 0，F1528 P3 | 15930 |
| `wk_melee_1` G | 14 | 10 / 1 | 19 / 10 / 10 / 8 | 7662 | 负 0，F2299 P3 | 8177 |
| `main_00-05` S4 | 130 | 15 / 1 | 24 / 8 / 6 / 24 | 10319 | 胜 9，F3426 P7 | 14451 |
| `main_00-02` S5 | 10 | 15 / 3 | 14 / 12 / 1 / 14 | 4768 | 胜 14，F3286 P7 | 8639 |
| `main_01-09` S6 | 274 | 8 / 1 | 19 / 12 / 8 / 8 | 8507 | 负 0，F2415 P3 | 11378 |

**可加载，未回放。** `main_00-08`、`main_01-04`、`main_01-10`、`wk_armor_3`。按静态模型预测，每关在终局前实际生成的预制体都在参考局中出过场。这不是这四关的原生结果（补遗:245–249、409；勘误一:178）。

**只按常量准入。** 129 个准入敌人预制体中，16 个在参考局中生成过，113 个没有。后者用于准入的各项常量与回放见过的预制体相符，所带的类都出现过；没有比这些类的参数和实例数。其中 9 个的某个类比任一回放见过的预制体都多，均不在可加载行中。若 `main_04-02` 不能再加载或回放，按剩余见证重算，准入会降到 127 个预制体、17 关：只有该关见过 `Abilities.NoPreOneshotAnimation`（勘误一:158–169；R5 复核:47–49）。

**不是 Rust 回归测试的实测证据。** 早期校准批和另四批普通运行共 14 局、87,917 次敌人更新，另见 16 个敌人键、`HoleTile`、到达偏移、敌人等级 1 和地图内部出口。逐位复现的是评审和仲裁的 Python 模型。另一组 14 局、114,569 次更新由 Python 模型仅用关卡、P3 预制体表和池规则复现。该表还核对过 13 个预制体的 221 个实测字段值和 97 次脚点偏移。这些数不计入上表，不能据此扩展 Rust 的支持范围（补遗:414；终稿:1235、1401、1418）。

## 如何开局

[src/trace.rs](../src/trace.rs) 的 `trace::replay` 是完整调用路径。运行输入为 `stageId`、战斗种子、`StartGame` 计数器、阵容与原始操作。难度和类型来自关卡行，不由调用方指定。同一关卡文件不唯一确定关卡行。加载阶段消耗 UID 的队员、衍生物和临时敌人不重建（总表:88、137–139；E0:191）。

| 接口 | 约定（终稿 §4.2，补遗 §3.2，设计:26–32、80–81） |
|---|---|
| `arknights_sim::stage` | `GameData::open` 读取数据根，`PrefabData::open` 读取预制体数据目录。`Stage::load(&data, stage_id, &prefabs)` 返回只读关卡或 `LoadError`。`Run::load(&data, stage_id, &prefabs, &input)` 另解析运行条件。`stage_ids`、`enemy_keys`、`admit_enemy` 供普查，`enemy_record`、`tile_record` 和 `asset_record(AssetKind, key)` 返回记录原文。 |
| `arknights_sim::engine` | `BattleController::with_global_counter(seed, counter)` 创建控制器。需要轨迹时先 `record_trace()`。第 0 帧在 `on_tick` 外 `start_game(Arc<Run>)`，然后逐帧 `on_tick`，直至 `game().unwrap().result()` 从 `None` 变为 `Some(GameResult::Win)` 或 `Some(GameResult::Lose)`。 |
| 查询和复制 | `Game` 提供 `stage`、`cost`、`life_point`、`counts` 和 `result`。`enemies()` 按登记表 UID 顺序给出实例和敌人，可查 `prefab_key`、`map_position`、`cursor_index`、`state`（Born、Move，停机后为 `None`）。克隆共享关卡，局内状态、回收计数、敌人和已有轨迹各自复制。 |
| 调用错误 | 重复开局、跑过帧才开局、开局后才请求记录、手动 `recycle(id)` 回收单位槽、终局帧后再 `on_tick` 均 panic。`trace()` 返回已记录的 `arknights_sim::trace::Record` 切片，未请求记录时为 `None`。`trace::replay(&reference, &data, &prefabs)` 按参考头开局并比到首差。 |

[调度器](../src/engine/battle/scheduler.rs)是 `engine::battle` 的子模块。`math` 不依赖库内模块。`stage`、`entity` 从 `engine` 只取值类型和常量，都不依赖 `trace`；`stage` 从 `entity` 只取 `Attack`、`Combat`、`Shot` 值类型，`entity` 读 `stage`。`trace` 的事件只用值类型，`replay` 经 `stage` 开局并驱动 `BattleController`。敌人和干员只改自身，状态变化以 `(from, to)` 值返回；引擎改 `Game`、登记表和轨迹，启动协程，单位状态行只由 `record_state` 写入。阶段 3 先执行敌人更新再回调 `TickEvent::Tick`（设计 §2.1、§2.7）。

**只实现确定性模式。** Manual 驱动置 `BattleController.isDeterministic = true`。位置存储和回收时的图形挂点按四位小数舍入；没有非确定性选项。阶段 6 的物理回写不是一次位置存储。干员、敌人和预览游标的原生阵营均为 `PlayerSide.DEFAULT`；标为不活跃会把敌人从主、晚两轮更新名单中排除。此过滤分支只有静态依据，参考局不这样运行（终稿:790；总表:171；设计:53–60；RVA `0x2B8667C`、`0x2C04954`、`0x29D63F4`、`0x29D667C`）。

**约定而非录像事实。** 账号已通过所有关卡（PASS 或 COMPLETE）。这不是输入或轨迹头字段。下述合法 STORY 的 `Condition.Check` 因状态超过 1 返回假，不调用 `AVG.StartStory`，动作只占一次恢复。找不到剧情行时，客户端传入 `allowMissing=true`，账号是否通关都要播放，加载时拒绝。两条路径都会让出一次，不能从耗时反推播放与否（补遗 G2；RVA `0x46218C8`、`0x2A3F3D0`、`0x414F12C`、`0x2A3F444–0x2A3F4A8`）。

**按项目决定忽略热更新。** 模拟的是未打热补丁的 2.8.01，绝不打开 `[uc]lua/` 下的文件。若 `[uc]lua/hotfixes/` 的模块改了模拟路径，例如 `Hotfixes/EnemyHotfixer` 曾在 2026-11-08 至 2026-12-03 修改 `Enemy.Spawn`，变的是客户端，模拟器不变，也不会报警（补遗 G1、§3.9 第 8 项）。

## 支持集和加载失败

**严格加载。** 在上述运行条件下，加载成功就运行到胜或负。不等出怪才决定支持与否，也不接受只跑一段的关卡。即使某个 SPAWN 在预计败北之后，它用的路线、敌人数据和预制体也须通过加载检查（总表:157；补遗:472；[src/stage/level.rs](../src/stage/level.rs):434–476）。

普查使用同级数据仓库 `ArkHost/ArknightsGamedataPure`（由 `data` 链接），逐行输出可加载关卡和准入的敌人预制体键，以及每项准入规则的首错数。下列数量只对 `eac2158d` 和本版 `prefab_data/` 成立（[examples/support_census.rs](../examples/support_census.rs)；终稿 §4.9；补遗 §3.8；勘误一第 5、7、11 项）。

```sh
cargo run --release --locked --offline --example support_census -- data prefab_data
```

| 范围 | 结果与依据 |
|---|---|
| 关卡行 | 3,720 行，3,378 行有关卡文件。除敌人预制体准入外通过所有检查的称为结构通过，共 26 行。最终可加载 18 行（MAIN 14，DAILY 4），即上表和未回放的四关（勘误一:74–83）。 |
| 支持集外 | 其余 3,702 行均在加载时报 `Unsupported`，给出读取顺序中首个不支持的机制所在的字段路径（普查 `shape rejections 0`）。另有 12 个可选成员未分类，只出现在更早被拒的行中；若走到成员检查会报 `Shape`（勘误一:120、179；R1b 复核:20–46、63）。 |
| 只差预制体 | 上述拒绝中 8 行只败在规则 19：`main_02-04`、`sub_02-02`、`sub_02-05`、`sub_03-1-1`、`sub_03-1-2`、`sub_03-3-1`、`wk_melee_2`、`wk_melee_3`。涉及 `rogue`、`rogue_2`、`aoemag`、`lurker`、`jshoot`、`jmage` 六个预制体，其类未在参考局中全部出现（终稿:1158–1176）。 |
| 预制体 | 2,245 个敌人键中准入 129 个。18 行列出 23 个键，16 个出过场，另 7 个是 `gopro_3`、`ncbow_2`、`wteeth`、`haxe`、`zomsbr`、`zomstr`、`zomshd`。准入一个键不等于支持一关，还要过其余 79 项（终稿:1134–1139；补遗:246、396–402；勘误一:158）。 |
| 剧情 | 有文件的行合计 613 个 STORY，478 个无对应行，44 个符合下述形式。结构通过行的 11 个均符合（补遗:82–84、400）。 |

### 数据来源和错误顺序

`GameData::open` 一次读取 `excel/stage_table.json`、`levels/enemydata/enemy_database.json`、`excel/story_table.json`、`battle/battle_misc_table.json`、`battle/level_script_table.json`。它们提供关卡身份、等级条目、剧情条件、场景重定向和脚本索引。按需读的关卡文件提供选项、地图、路线、波次、动作、敌人引用和 Map 种子。镜像是第三方提取结果，不含预制体的控制器常量、挂点和地块类，也不给出局内分配前的 UID 计数器。早期提取曾错置动作槽和 `options`；`013b5ee1`（2024-05-01）以前的数据描述的是不同的战斗（补遗 G1；增补:342；总表:139；终稿 §4.4）。

按读取顺序报首错：先查关卡行和关卡侧表，不读关卡文件；再读文件；最后处理文件内容和引用。各步内部不约定检查先后。必需数据根或公共表缺失、不可读以及其他 I/O 失败为 `LoadError::Read`，JSON 语法错误为 `Syntax`，均保留原因，不跳过也不回退。例外是关卡行的 `levelId` 指向不存在的文件：报关卡表 `stages[<id>].levelId` 的 `Unsupported`。违反支持条件报 `Unsupported { file, path, rule }`；缺必需成员、类型错或关闭对象时仍有未分类成员，报 `Shape { file, path, expected }`。路径的 `[]` 代表任一下标（勘误一:85–92；终稿:732–738；`src/stage/read.rs:196–201`；`src/stage/level.rs:349–355`）。

### 成员分类

打开一个对象，就逐名处理其成员。**读取**把有类型的值交给加载器；**限定**要求中性值或指定常量；**按名忽略**不看成员的值。未选择的字典行、未生效符文的正文不展开。只有 `EnemyData`（数据库 `enemyData`、关卡 `overwrittenData`）及其 `attributes` 放行无值的未知成员：`null` 或含 `m_defined: false` 的对象。已识别的定义包装读 `m_defined`，为真才读 `m_value`，否则忽略后者（增补 A6；`src/stage/read.rs:166–201`；`src/stage/level.rs:63–72、1042–1069`）。

下表只列 Stage 加载时按名忽略项。Run 另读面板、blockVolume、rangeRadius、部署地块的 heightType 与 buildableType。分类依据是字段用途和取值调查，不是对所有原生读取者的穷举证明（增补:225–233；终稿:1435；行号均指 `src/stage/level.rs`）。

| 对象 | 按名忽略 |
|---|---|
| 关卡表顶层（114–141） | mapThemes、tileInfo、forceOpenTable、timelyStageDropInfo、overrideDropInfo、overrideUnlockInfo、timelyTable、stageValidInfo、stageFogInfo、diffGroupTable、storyStageShowGroup、specialBattleFinishStageData、recordRewardData、apProtectZoneInfo、antiSpoilerDict、storylines、storylineStorySets、storylineTags、storylineConst、cgGalleryDisplays、cgGalleryGroups、cgGalleryCgs、sixStarRuneData、sixStarMilestoneInfo、sixStarCompatibleInfo、conditionalDropInfo |
| 关卡行（297–337） | unlockCondition、zoneId、code、name、description、hardStagedId、sixStarStageId、dangerLevel、dangerPoint、loadingPicId、canPractice、apCost、apFailReturn、etItemId、etCost、etFailReturn、etButtonStyle、apProtectTimes、diamondOnceDrop、practiceTicketCost、dailyStageDifficulty、expGain、goldGain、loseExpGain、loseGoldGain、passFavor、completeFavor、slProgress、displayMainItem、hilightMark、bossMark、appearanceStyle、stageDropInfo、levelMapId、canMultipleBattle、startButtonOverrideId、mainStageId、sixStarDisplayRewardList |
| `battle_misc_table`（190–196） | effectBlacklist、miscConfig、particleEffectManagerConfigs、tileTypeDict |
| 关卡根、`options`（581–587、636–637） | 根的 levelId、bgmEvent、environmentSe；选项的 characterLimit、initialCost、maxCost、costIncreaseTime |
| 地块、波次和片段（659–660、714、727） | 地块的 heightType、buildableType、advancedBuildableMask；波次和片段的 name |
| 动作（764–766、799–808、832） | isValid；非 SPAWN 的 count、interval、routeIndex、autoPreviewRoute、autoDisplayEnemyInfo；类型 5 的 key |
| 剧情行（884–893） | id、needCommit、videoResource、trigger、setProgress、setFlags、completedRewards |
| `EnemyData`（1159–1168） | name、description、applyWay、enemyTags、levelType、rangeRadius、numOfExtraDrops、viewRadius |
| `attributes`（1123–1157） | maxHp、atk、def、magicResistance、cost、blockCnt、attackSpeed、baseAttackTime、respawnTime、hpRecoveryPerSec、spRecoveryPerSec、maxDeployCount、massLevel、baseForceLevel、tauntLevel、epDamageResistance、epResistance、damageHitratePhysical、damageHitrateMagical、epBreakRecoverSpeed、blockVolume、stunImmune、silenceImmune、sleepImmune、frozenImmune、levitateImmune、disarmedCombatImmune、fearedImmune、palsyImmune、attractImmune、teleportImmune、groundBoundImmune、isolateImmune |
| enemy_database 非 0 级条目（1195） | enemyData |

**关卡行的可选成员。** 63 个成员名中已分类 51 个，其中 38 个按名忽略（经济 18、解锁与导航 9、展示 11）。`sixStarStageId` 用于导航（RVA `0x4C64E8C`），`sixStarDisplayRewardList` 用于奖励展示（`0x4C650A4`）。加载器按名忽略两者，加入任一成员都照常加载（勘误一:108–121；[tests/stage_load.rs](../tests/stage_load.rs):914–933）。成员齐全但取值不支持的 45 行报 `Unsupported`：`runes[].difficultyMask` 43 行、`options.maxPlayTime` 和 `optionalRunes` 各 1 行（R1b 复核:36–46）。

其余 12 个可选成员只出现在已因 `stageType`、`difficulty` 或 `levelId` 被拒的 273 行中：sixStarBaseDesc、advancedRuneIdList1、advancedRuneIdList2、canUseCharm、canUseFirework、canUseTech、canUseTrapTool、canUseBattlePerformance、useSpecialSizeMapPreview、battleFinishLoadingPicId、extraCondition、extraInfo（勘误一:110–120；R1b 复核:63）。

### 逐项加载条件

以下合并同类字段列出支持条件（终稿:597–681，删去热更新行，按补遗 §3.1、勘误一:150–152、设计:99 修订）。除标为可缺省或按名忽略的成员外，必须能按给定类型读取。整数读为 `i32`，浮点从 JSON 数经 `f64` 收窄到有限 `f32`。格坐标为 `row,col`，向量为 `x,y`。表中的“空”不把不同类型的空值混用（`src/stage/read.rs:89–98、115–125`；`src/stage/level.rs:30–61、898–913`）。

| 关卡侧字段（终稿:597–612；增补:184–195） | 通过条件 |
|---|---|
| `stages[<id>]` | 存在，`stageId` 等于键。`levelId` 非空引用，为 `levels` 下的相对路径；小写后对应 `levels/<levelId>.json`，不在忽略大小写的 `levelScenePairs` 中（重定向 RVA `0x2A10AD0` → `0x2BFE1A4`）。 |
| `stageType`、`difficulty`、`diffGroup` | 类型 MAIN、SUB 或 DAILY；难度 NORMAL，组 NONE。 |
| 关卡行限定 | `isStoryOnly`、`isPredefined`、`isHardPredefined`、`isSkillSelectablePredefined`、`isStagePatch` 均为假；`performanceStageFlag=NORMAL_STAGE`，`maxSlot=-1`，`canBattleReplay=true`。 |
| 关卡表其余索引 | `spNormalStageIdFor4StarList`、`actCustomStageDatas`、`stageStartConds` 均不含本 ID；`runeStageGroups` 为空字典。 |
| 脚本表 | `levelScriptDataLevelDict` 不含小写 `levelId` 最后一段；`levelScriptDataEnemyDict` 不含任何敌人引用的 ID 或解析出的预制体键。`levelScriptDataGameModeDict`、`levelScriptDataCharacterDict` 为空字典，`levelScriptDataMiscList` 为空数组。 |

| 关卡文件（终稿:614–635；勘误一:151；`src/stage/level.rs:551–697`） | 通过条件 |
|---|---|
| `options` | `maxLifePoint` 为整数且 ≥ 1，`moveMultiplier=0.5`，`steeringEnabled=true`。`maxPlayTime` 可缺省或 ≤ 0，`configBlackBoard` 可缺省或为 `null`。 |
| `options` 可缺省的数值和开关 | functionDisableMask、enemyTauntLevelPow、deployCostPostDelta、deployCostPostDeltaMinCost 为 0；isTrainingLevel、isHardTrainingLevel、isPredefinedCardsSelectable、displayRestTime、reachableCheckIgnoreStartTile 为假。 |
| `randomSeed`、`runes` | 种子为非负整数。符文为 `null`、空数组或每项 `difficultyMask` 的第 0 位（NORMAL）均为 0。 |
| 可缺省或为 `null` 的根成员 | 也可为 `[]`：globalBuffs、extraRoutes、enemies、excludeCharIdList、tilesDisallowToLocate。也可为 `{}`：optionalRunes、branches、runtimeData。也可为 `""`：mapId、cameraPlugin。operaConfig 只接受缺省或 `null`。 |
| `predefines`、`hardPredefines` | 可缺省或为 `null`，否则 characterInsts、tokenInsts、characterCards、tokenCards 四个数组均为空。 |
| `mapData` | `map` 是非空矩形，元素为合法地块下标。width、height 若给出须与矩形相符。blockEdges、tags、effects、layerRects 可缺省、为 `null` 或 `[]`。 |
| `mapData.tiles[]` | `tileKey` 同时通过下述地块表和见证检查；blackboard、effects 为 `null`，playerSideMask 为 0 或缺省，passableMask 为 0 至 3。 |

| 波次与动作（终稿:636–658、681；补遗 G2；`src/stage/level.rs:699–895`） | 通过条件 |
|---|---|
| `waves[]` | waves、每波 fragments、每片段 actions 均非空。波的 preDelay、postDelay 均为 0。非末波 `maxTimeWaitingForNextWave < -1e-5`，末波不限值。advancedWaveTag 可缺省或为 `null`。 |
| 片段和动作 | 两级 `preDelay` 均非负。数据中的 `actionType` 只接受 SPAWN（0）、STORY（2）、DISPLAY_ENEMY_INFO（5）；不接受显式 PREVIEW_CURSOR（1）。 |
| 动作可缺省的成员 | hiddenGroup、randomSpawnGroupKey、randomSpawnGroupPackKey、extraMeta、actionId 为 `null`；randomType、refreshType、weight 为 0；managedByScheduler 为真；dontBlockWave、forceBlockWaveInBranch、notCountInTotal、isUnharmfulAndAlwaysCountAsKilled、useExtraRoute、blockFragment 为假。 |
| SPAWN | `count ≥ 1`，`interval ≥ 0`。key 对应 `enemyDbRefs[].id`。routeIndex 指向非空 WALK（0）或 FLY（1）路线，不得是占位（2）。autoDisplayEnemyInfo 为假或缺省；autoPreviewRoute 是布尔量，为真须 `f32(f32(preDelay + fragment.preDelay) - 3) ≥ 0`。 |
| STORY | key 必须命中剧情行，disabled 为假，repeatable 为真。condition 的 minProgress、maxProgress、minPlayerLevel 依次为 0、−1、1；requiredFlags、excludedFlags 为空数组；requiredStages 只有本 stageId 一项，minState 为 0，maxState 为 1。 |

| 路线和敌人（终稿:659–679；设计 §2.5；`src/stage/level.rs:480–549、915–1215`） | 通过条件 |
|---|---|
| SPAWN 所用 `routes[]` | allowDiagonalMove 为真，visitEveryTileCenter、visitEveryNodeCenter、visitEveryCheckPoint 为假或缺省。spawnOffset 为 (0,0)，spawnRandomRange 两轴均在 [0,0.5]。startPosition、endPosition 和 MOVE 的 position 均在图内。起点在首段表可达，每个 MOVE 目标在下一段表可达。 |
| `checkpoints[]` | 可无检查点。只接受 MOVE（0）和 WAIT_FOR_SECONDS（1）；后者不能是第一项，time 转 `Fp` 后须为正。分别用 position 和 time，另一个只查类型。reachOffset 为 (0,0)，reachDistance 为 0，randomizeReachOffset 为假。 |
| 全部 `enemyDbRefs[]` | 解析出的预制体键两两不同。依次取已定义的 overwrittenData.prefabKey、该 ID 的数据库等级 0 的 prefabKey、ID 自身。未使用的引用仍查键冲突和脚本；其余仅查结构，未用路线也只查结构。 |
| SPAWN 所用引用 | useDb 为真，level 为 0，数据库有该等级。overwrittenData 为 `null` 或 prefabKey、motion、lifePointReduce、notCountInTotal、attributes.moveSpeed 均未定义。覆盖和数据库中的 skills、talentBlackboard、spData 都须为 `null`。 |
| `enemy_database.enemies[]` | key 唯一，读 value 中等级 0 的 enemyData。prefabKey 已定义且等于 ID，lifePointReduce 为 1，notCountInTotal 为假或未定义，motion 等于该键每次 SPAWN 所用的 motionMode。设 `v=attributes.moveSpeed`，须 `0 < (Fp(v) × Fp(0.5)).as_float() × dt ≤ 0.05`。 |
| 每个 SPAWN 预制体 | `prefab_data/` 中有对应敌人记录，且依次通过下节所有规则。 |

## 预制体数据

**来源与复核。** [prefab_data/](../prefab_data) 由离线导出器从 [docs/evidence/stage/bundles.txt](evidence/stage/bundles.txt) 列出的资源包导出，不是从敌人数据库推算的默认值。清单先列资源版本、客户端和设备库 SHA-256，再列 58 个包的名称、字节数和摘要：P3 的 40 个敌人和地块包，以及 P4 的 18 个干员、投射物、敌人 Spine 和烘焙包。`anon/*.bin` 在 `hot_update_list.json` 中标为 `meta:1`（IGNORE_MD5），其 md5 字段只有 4 位，故记 SHA-256；其余记 MD5。P4 包中 12 个从测试设备只读拉取，6 个（4 个 charpack、`chararts/char_503_rang.ab`、`refs/arts/enm_art_base_0.d1bf1d.ab`）设备上没有散文件，取自所有者提供的官方安装包 `arknights-hg-2801.apk`；与设备的 `hot_update_list.json` 比较：10 个 P4 包字节数和 MD5 均相同；8 个 `anon` 包只能比字节数（md5 字段是 4 位占位值），相同，并以拉取字节的 SHA-256 固定。导出器按清单验包，并核对已安装依赖与锁定文件的版本；两次导出逐字节相同。JSON 只记资源事实，不写准入结论。按项目决定，资源包、导出器、读取工具、类名字典、依赖锁定文件和验证器均不提交，**不能只用本仓库重新导出**。换资源版本时由持有工具的人重新导出，`prefab_data/` 和清单同一次提交。清单和 `manifest.json` 的 `resource` 用于追溯，运行时不做版本匹配（补遗 G3；终稿:857–860；P3.1 裁决 D11、§4）。

**交叉验证。** 验证器不用导出器代码。它只读 JSON 重建 P3 预制体表（敌人 2,245 行 × 28 列、地块 124 行 × 6 列），SHA-256 为 `980e5576ed07c0871cb6eee1ef10233d777c2b2602d3cf40bf7c49c0c7b0f44d`，与 `ac6ae7b` 提交的表相同；该表已从工作树移除，留在 git 历史中。它还按包内类型树把 177,202 个对象逐个重新序列化，与原始字节相同；556,709 个引用一致；按种子抽查的 300 个表外字段值一致（验证报告）。这两个验证器只覆盖敌人和地块记录；P4 新增的记录由导出目录中的 `selfcheck.py`（只读 JSON，敌人和地块仍须得出上述 P3.1 数值）、`crosscheck.py`（烘焙事件与 `.skel` 事件键逐位比较）和 `parsecheck.py`（两种读取器解析固定包中全部 649 个烘焙和 55 个 `.skel` 资源，`.skel` 须恰好读到末字节）检查。

**文件身份。** `manifest.json` 的 `source` 记录 `bundles.txt`、`enemies.txt`、`enemy_database.json` 和导出所用七个文件的 SHA-256，与下表相同；`schema.json` 和每个记录的 FNV-1a64 也记在 manifest 中，`open` 时逐个核对；`unread.json` 的 FNV-1a64 也记在 manifest 中，`open` 不读它。P4 导出器及其输入都在校准机的 `p4/export/`：`export.py`、`bake.py`、`skel.py` 是新写的，`census.py`、`unpack.py` 复制自 P3.1 后只改了包目录和包名规则，`classes.txt` 由同一 `make_classes` 在 58 个包上重新生成（原 345 行全部保留，新增 140 行，原有类型键不变），`requirements.lock.txt` 与 P3 相同；`enemies.txt` 是 18 个可加载关卡的 SPAWN 所用的 23 个敌人预制体键；导出器要求每个键在 `enemy_database.json` 中是敌人 id，且各级已定义的 `prefabKey` 都等于它本身（游戏按 `Enemy/<Entity.id>` 加载烘焙，导出器按预制体键取，23 个键两者一致）。P3.1 的工具留在 `p31/` 和 `probe/p3-ab/final/` 原处不动，两个验证器在 `p31/verify/`。

| 文件 | SHA-256 |
|---|---|
| `prefab_data/manifest.json` | `3d262fa7b5855b9e1fd2effbda600d11147f8e79fe56946f15be6a14063f2136` |
| `bundles.txt` | `868c225a311f8c5c09876f19abbf8c6eb00c11ad45f7b1c7312761534c953d1b` |
| `enemies.txt` | `e8192e586d6ffb8228e09a9dbdd98ae399d4889c0ec32e91c8c3dc2d32d10b40` |
| `enemy_database.json`（游戏数据 `levels/enemydata/`） | `bd6f6c1c6dceb4601a3d1e8c4596af4cde4d2f4b46d2c4353e1f7623208e6e50` |
| `export.py` | `bbe0a2fb91a3e3308e729a75a63067afff224ef5e8cc93ff32ff0a428346759c` |
| `bake.py` | `025fdf3a07f19ed04e5ea8910cb4bbeee8576c08e68a2253fb30aad1afecea9a` |
| `skel.py` | `4e7c5336330608886130b2893ec269f40fdafebe6abeec2be834b78ac97ef89c` |
| `census.py`（由导出器导入） | `642301c159029fd024840ccde19382861655ee8bd332a66ddca54247150b1826` |
| `unpack.py` | `fa57650301a2c9772dafdfb91280a3787b0e49053df062513465d9100556d5c6` |
| `classes.txt` | `bd3f7c18b3287daace4c2d7b80e40b255197d86d797cda581d62b3d076326744` |
| `requirements.lock.txt` | `15a69f841a4fba21e01a41654dad9beb7d93b6e5a97c6c01419e0269af30bc88` |
| `verify_table.py` | `67f084df69e332d8ea25b5624b536aefea16d499ed3b68dae7ac39a4f87aa13b` |
| `verify_bundles.py` | `205433b0bb751752b2b433623d620b98b27cba940965415297b52b657d38cdfd` |

### 数据格式

格式见 P3.1 裁决 §4 和导出说明，P4 只增加 kind 和 manifest 成员，已有文件的排布和敌人、地块记录逐字节不变。Rust 读取方为 [src/stage/prefab.rs](../src/stage/prefab.rs)。各类文件均为 UTF-8、LF、末尾 LF，每行一个元素，紧凑分隔，非 ASCII 不转义。

| 文件 | 内容 |
|---|---|
| `manifest.json` | `format` 为 `arknights-sim-prefab-data 1`；`resource`、`source`；`schema.json` 的 FNV-1a64；各包的 `externals`；`unread.json` 的 FNV-1a64（成员名 `unread`）；`absent`；按 (kind, key) 严格递增的 `prefabs`，每项给 kind、key、bundle 和记录文件的 FNV-1a64。kind 为 enemy、tile、character、skin、projectile、bake、spine 之一。`absent` 每行一个被所选记录引用、但所在包不在清单中的资源（cab、pathID、type、referencedBy）。Rust 只读 format、schema、prefabs，其余按名忽略。 |
| `schema.json` | 361 个类型（P3 的 355 个不变，另加 6 个），每类一行，`tree` 是包内类型树原样。类型键：原生类为类名，脚本为类名字典中的 `命名空间.类名`，未收录的写 `md4:<32 位十六进制>`。 |
| `enemy/<键>.json`、`tile/<键>.json` | 分别 2,245 个和 124 个，共 177,202 个对象。每行 `[pathID,类型键,值]`：首个是根 GameObject，其后先序列出 GameObject、其 `m_Component` 所指组件、按 `m_Children` 顺序的子树。值按类型树逐位置编码，不带字段名。浮点为 binary32 位型的 8 位小写十六进制，其中 92,794 个为 `80000000`。PPtr 保留为 `[m_FileID,m_PathID]`，`m_FileID` 为 k（≥1）时指该包 `externals` 第 k 项；为 0 时指空引用或包内对象。 |
| `character/<干员>.json`、`skin/<干员>_<皮肤>.json`、`projectile/<键>.json` | 分别 4、4、7 个，共 382 个对象，编码同敌人记录。干员为 charpack 包 `dyn/battle/prefabs/characters/` 的全部预制体（char_284_spot、char_381_bubble、char_501_durin、char_503_rang）。皮肤为 chararts 包中 `dyn/battle/prefabs/skins/character/<干员>/<皮肤>.prefab`，键用 `_` 连接两段，与烘焙资源名一致；同包的立绘、基建预制体不导出。投射物只导出被所选记录中字段名形如 `*ProjectileKey(s)` 的字符串引用的键，并传递到已选投射物自己的引用；导出器另按字符串值与投射物包的键集求交，两种选法结果不同时失败；所选记录为干员、皮肤和 `enemies.txt` 的 23 个敌人，共引用 7 个投射物。 |
| `bake/<键>.json` | 27 个：4 名干员默认皮肤和 23 个敌人的 `GameData/BakeMuzzleData` 资源（`BakedSpineData` FlatBuffer，签名 `c02f39`，键为资源名去掉 `character/` 或 `enemy/` 和 `.bytes`，其他目录导出失败）。成员依次为 `asset`（TextAsset 名和 pathID）、`signature`、`faces`（每行 face、md5、skipZeroFrameUpdate）、`events`（每行 `[face,动画名,eventTime[],events[]]`）、`mountPoints`（每行 `[face,动画名,挂点类型,bakedStepInterval,frameCount,trsData[]]`）。字典按键排序，重复键、缺省的字符串、向量或表字段、eventTime 短于 events 时导出失败；缺省的标量取 FlatBuffers 默认值（0 或 false），与游戏自身的解包一致（实际数据中 163 个挂点键和 8 个 `skipZeroFrameUpdate` 为缺省）。时间和 trsData 为 binary32 位型。 |
| `spine/<CAB>_<pathID>.json` | 21 个 SkeletonDataAsset：干员正反两面各一个（8 个），敌人 13 个。键为该资源所在序列化文件的 CAB 名和 pathID，记录中 SkeletonAnimation 的 `skeletonDataAsset` 经本包 `externals`（fileID 0 时为本包）即可找到。成员依次为 `skeletonDataAsset`、`skeletonJSON`（`.skel` TextAsset 的名称和 pathID）、`hash`、`version`（均为 3.8.99）、`animations`（按文件顺序每行 `[动画名,时长,[[时间,事件名],…]]`）。时长按 Spine 3.8 `ReadAnimation` 取各时间轴末帧时间的最大值，与文件中的帧时间逐位相同；`skeletonDataModifiers` 非空时导出失败。`AnimationData.speed` 已序列化在皮肤或敌人记录动画器的 `_animations` 中，不重复记录。 |

**未读内容。** `unread.json` 共 1,070 项，超过 P3.1 裁决 D12 的约 1k 项，故单独成文件，格式同原 manifest 成员：58 个 AssetBundle 索引对象、988 个不在任何预制体层级中的包内资源（其中 P3 包 9 个）、8 个 `.resS` 文件、6 个 `m_Script` 为空的 MonoBehaviour（仍保留在所在记录中）、10 个非战斗容器预制体（`non-battle-container`，立绘和基建，只列根 GameObject，层级经同样的链接检查）。已解成 bake、spine 记录的烘焙 TextAsset、SkeletonDataAsset 和 `.skel` 不列入；未被选中的预制体（3,230 个投射物）由固定的包和选取规则即可确定，也不列入。同一 (kind, key) 出现在两个包中时导出失败。`absent` 共 10 项：enemy_1010_demon、enemy_1011_wizard_2、enemy_1029_shdsbr_2、enemy_1035_haxe、enemy_1037_lunsbr、enemy_1038_lunmag 的 SkeletonDataAsset 在 `refs/arts/enm_art_3.ef56cc.ab`，enemy_1043_zomsbr、enemy_1043_zomsbr_2、enemy_1044_zomstr、enemy_1061_zomshd 的在 `refs/arts/enm_art_4.06afa1.ab`（按 P3 包的 externals 与设备索引 `allDependencies` 求交得出，唯一解；已得的 `enm_art_base_0` 用同法求出并经包内 CAB 名证实）。这两个包设备上没有散文件，安装包中也没有，故这 10 个敌人只有烘焙记录、没有 Spine 时长。敌人和地块记录中 807 个 `SerializedState` 字符串按原文保存，是游戏自身带 `$type` 的 JSON，不展开。

**加载。** `PrefabData::open(dir)` 读 manifest，解析前先核对 schema 和每个记录的 FNV-1a64；每个文件只解析一次，解出层级后立即准入，只保留记录原文和判定。`enemy_record`、`tile_record` 返回记录文件原文，准入与否都可查。character、skin、projectile 记录同样解出层级并按类型树核对所读字段，另提取干员出生、撤退参数及皮肤的骨架引用。spine 按 pathID 索引 Start 动画。普攻配置、动画时长、烘焙事件和挂点的语义错误保留到使用该单位时报告；五类都由 `asset_record(AssetKind, key)` 返回原文。kind 不在上述七种之内报 `Shape`。文件缺失或不可读报 `Read`，JSON 语法错报 `Syntax`；摘要或 format 不符、层级链接不成立、所读字段不合类型树（如浮点不是 8 位小写十六进制）报 `Shape`；未读字段只经 FNV-1a64 核对，不按类型树校验。文件为所涉 manifest、`schema.json` 或记录的路径，均在 `open` 时报出（`src/stage/prefab.rs`；[tests/prefab_data.rs](../tests/prefab_data.rs)）。

**列名与 JSON 字段。** 下节规则表的「列」沿用 P3 表的列名，也是拒绝路径中的列名。根指记录首个 GameObject 及其 Transform；`Enemy`、`MoveController` 指根上的 `Torappu.Battle.` 同名脚本。

| 列 | JSON 来源（`src/stage/prefab.rs:414–453、531–553`；`src/stage/admission.rs:111–275`） |
|---|---|
| rootScripts、rootComponents | 根上组件的类型键。前者取 schema 中 class 为 MonoBehaviour 的组件，排序且保留重复；后者取其余组件，去掉 Transform 后排序。 |
| rootActive | 根 GameObject 的 `m_IsActive`。 |
| rootRotation、rootScale | 根 Transform 的 `m_LocalRotation`、`m_LocalScale`。 |
| delayToBorn 至 useSpineLikeHeightUpdate | `Enemy` 中列名加前缀 `_` 的字段；delayToBorn 是浮点，其余为 UInt8。 |
| animator | `Enemy._animator` 所指的本记录组件。空引用或指向记录外都不通过，不另找动画器。 |
| mount | 该动画器 `_skeleton` 所指组件所在节点及其父、祖父，`m_Name` 依次为 Spine、FaceSwitcher、Graphic，Graphic 是根的直接子节点；旋转或缩放非单位的节点下方不得有非零平移。 |
| holder | 动画器组件所在节点须是上述 Graphic。 |
| belowHolder | FaceSwitcher、Spine 的 `m_LocalPosition`、`m_LocalRotation`、`m_LocalScale`。 |
| signature | `MoveController` 的 `_steeringFactor`、`_maxSteeringForce`、`_halfBodyWidth`；Graphic 的 `m_LocalPosition` x、y，即 holderPosition；`Enemy` 的 `_height`、`_blockVolume`；`Rigidbody2D` 的 `m_BodyType`、`m_Mass`；`CircleCollider2D` 的 `m_Radius`、`m_IsTrigger`。 |
| components | 记录中全部组件的类型键，去重排序，含 `md4:` 键。 |

**地块要过两道检查。** `tile/<键>.json` 只有一个节点，除 Transform 外恰有一个 `Torappu.Battle.Tile` 组件，其 `_tileKey` 等于所查的键，`_height`、`_locateHeightOffset` 均为 `00000000`（124 个记录中 38 个）。键还必须在运行时见过：tile_road、tile_floor、tile_wall、tile_forbidden、tile_start、tile_end、tile_flystart、tile_fence、tile_empty。缺记录报 `require a tile prefab`；两项任一失败均报关卡的 `mapData.tiles[].tileKey`；例如 tile_hole 的类是 HoleTile，tile_telin 则缺见证。参考局覆盖这九个键中的八个，未用 tile_fence（`src/stage/admission.rs:85–98`；终稿:629、938–948；补遗:368；E0:237–240）。

### 敌人的 19 项准入规则

`PrefabData::open` 对每个敌人记录按下表顺序取首个失败项，`admit_enemy` 和 `Stage::load` 报出该项。末列是普查的**首错**行数，不是各项违规总数（`src/stage/admission.rs:111–275`；终稿:898–914、1181–1204；勘误一:72、142、153）。

| 规则 | 列 | 通过条件 | 首错 |
|---:|---|---|---:|
| 1 | rootScripts | 恰为 `Torappu.Battle.Enemy,Torappu.Battle.MoveController` | 317 |
| 2 | rootComponents | 恰为 `CircleCollider2D,Rigidbody2D` | 7 |
| 3 | rootActive | 1 | 7 |
| 4 | rootRotation | x、y、z 为正零或负零，w 为 `3f800000` | 3 |
| 5 | rootScale | 三轴均为 `3f800000` | 0 |
| 6 | delayToBorn | `00000000` | 145 |
| 7 | onlyDelayToBornOnTileStart | 0 | 0 |
| 8 | idleWhenBorn | 0 | 4 |
| 9 | canNotExit | 0 | 40 |
| 10 | useSpecificReachExitAnim | 0 | 9 |
| 11 | useSpecificDeadAnim | 0 | 135 |
| 12 | alwaysCheckCurrentPoint | 0 | 3 |
| 13 | useSpineLikeHeightUpdate | 0 | 17 |
| 14 | animator | `SingleSpineAnimator` | 41 |
| 15 | mount | `Graphic/FaceSwitcher/Spine` | 11 |
| 16 | holder | `Graphic` | 0 |
| 17 | belowHolder | FaceSwitcher、Spine 的位置三轴为正零或负零，旋转按值为 (0,0,0,1)，缩放为 `3f800000`。P3 表中脚点就是挂点的 68 行也都不符合规则 15 | 1 |
| 18 | signature | 常量组合是 `REPLAYED_SIGNATURES` 中的一项 | 189 |
| 19 | components | 类集合为 `REPLAYED_CLASSES` 的子集 | 1,187 |

缺记录报 `Unsupported`，文件为 `<dir>/manifest.json`，路径 `enemy <prefabKey>`，规则为 `SPAWN requires an enemy prefab`。其余拒绝报 `LoadError::Admission { file, path, rule }`：文件为 `<dir>/enemy/<prefabKey>.json`，`rule` 是上表的规则号，文字取自 `stage::ADMISSION_RULES`；规则 1–17 在路径后追加列名，18 追加 `signature`，19 追加 `components <按 ASCII 排序首个未见的类>`（终稿:789；`src/stage/admission.rs:50–71`；`src/stage/prefab.rs:192–208`）。

**两个常量取自实际出怪，不是预制体键白名单。** `src/stage/admission.rs:6–36、246–275` 定义并使用它们；[tests/stage_replay.rs](../tests/stage_replay.rs) 的 `admitted_signatures_and_components_are_witnessed_by_native_spawns` 从提交参考的 `spawn` 取键，核对准入和见证。扩大常量集合要有新参考局，在同次改动更新测试。`REPLAYED_SIGNATURES` 的共同列为 halfBodyWidth `3e4ccccd`、blockVolume 1、mass `3f800000`、collider `CircleCollider2D:3dcccccd:1`。其余列如下（终稿:916–936；补遗:239–246、373；R5 复核:47–49）。

| steeringFactor | maxSteeringForce | holderPosition | height | bodyType | 准入数 |
|---|---|---|---|---:|---:|
| `41000000` | `41200000` | `00000000,be4ccccd` | `00000000` | 0 | 99 |
| `41000000` | `41200000` | `00000000,be4e6450` | `00000000` | 0 | 22 |
| `41000000` | `41200000` | `3c23d70a,be4ccccd` | `00000000` | 0 | 3 |
| `41a00000` | `42c80000` | `00000000,00000000` | `3f99999a` | 1 | 5 |

`REPLAYED_CLASSES` 共 23 个类（E0:237；终稿:927），按命名空间列出：

| 前缀 | 名称 |
|---|---|
| 无 | CapsuleCollider2D、CircleCollider2D、MeshFilter、MeshRenderer、Rigidbody2D、SpriteRenderer、Transform |
| `Spine.Unity.` | BoneFollower、SkeletonAnimation |
| `Torappu.Battle.Abilities.` | EmptyAnimatedAbility、MeleeAttack、NoPreOneshotAnimation、RangedAttack、UberEffectEmitter |
| `Torappu.Battle.` | AdvancedSelector、CircleRange、Enemy、FaceSwitcher、MoveController、SelectorTrigger、ShadowController、SingleSpineAnimator、UnitMode |

**零的符号。** RX 实测 4 个键的 13 个根旋转样本、9 个 FaceSwitcher 局部 x 样本与 P3 表只差零的符号。规则 4、17 按值比较，不把这些符号当作运行时输入。通过准入后，移动只使用 steeringFactor、maxSteeringForce、halfBodyWidth 和 holderPosition（RX:103–109；勘误一:135–144；终稿:936）。

## 从开局到终局

**回放覆盖的机制**是上述条件下的加载、SPFA 路线表、调度队列与原生排序、等待、Map 抖动出怪、BORN → MOVE、WALK 和 FLY 路线上的转向与避障、四位小数舍入和物理回写、新取与复用时的脚点、MOVE 和 WAIT_FOR_SECONDS 检查点、无检查点路线、出口与生命、失败、延迟回收、波次放行、三波衔接、最终轮询与胜利。移动只涉及上表实际生成的 16 个预制体。下文区分记录能比的结果、从指令得出的规则和从样本拟合的计算（补遗:408–412；E0:233–275；R5 复核:110–137）。

### 地图和路线

| 规则 | 原生依据与复核 |
|---|---|
| 地图左下为原点，格 `(row,col)` 读 `tiles[map[H-1-row][col]]`。格心为 `(col,row)`，不加半格。`GridPosition::from_vector_position` 先 y 后 x，提升到 `f64` 后就近取整，中点取偶。 | RVA `0x44374E4`、`0x4155BE8`、`0x4155E14`；地图:21–24；[tests/numeric.rs](../tests/numeric.rs)。 |
| `passableMask` 的位 0 管 WALK，位 1 管 FLY。按终点和各 MOVE 点反向建表。从可通行的目标出发，FIFO 依次看上、右、下、左，查邻格能否反向走回。未访问或新距离严格更短才改写；同距保留先到者。按行、列递增原地平滑 next，不重算 distance。 | RVA `0x297F748`、`0x297F09C`、`0x297F220`、`0x297F2D0`、`0x297F3A4`；地图:153、196–204、225–249；R5 复核:136。 |
| `Stage::route_node` 查询 `RouteMap::Target` 或 `Checkpoint(i)`。路线下标越界、未被 SPAWN 使用、占位路线、WAIT、检查点下标越界或位置在图外都返回 `None`。已有表内的无效格仍返回节点，distance 为 −1；终点为 0，两者都没有 next。 | [src/stage/route.rs](../src/stage/route.rs):23–41；勘误一:152；E0:156–159。 |

### 调度和出怪

1. `StartGame` 在 F0 同步启动调度协程，进入第 0 波并让出，首次恢复在 F1 阶段 7。调度等待用 [P2 协程](COROUTINES.md)：`N(t) = max(1, roundTiesEven(f32(t / dt)))`，所以波次前后各等零秒也各用一次恢复（调度:26–30、45、193–202；RVA `0x2A31050`、`0x26F9928`）。
2. 每片段单独建队列。令 `b = action.preDelay + fragment.preDelay`，片段延迟不另等。SPAWN 先按 `b + interval × i` 展开，i 从 0 开始；若自动预览，再追加 `b - 3` 和 `(b - 3) + 0.3` 两项类型 1。STORY 和敌情展示各只在 b 加一项。各步用 `f32`。原生快排只比偏移，闭区间取偏左中点作枢轴，等值也交换，不是稳定排序（调度:271–315；RVA `0x2A31558`、`0x2A3BF28`、`0x682693C`）。
3. 前一偏移初始为 0，仅正差值等待 `N(差值)`；每个分派项还占一次恢复。**每个实际分派的队列项先记一条 `action`**，下标是排序后的位置。`main_00-01` 的片段 2 同一动作出两只，F490、F551 分别记队列下标 2、3。预览分配 UID 并在同一次恢复中回收，`TickEvent` 中没有预览对象；出怪另取 UID 并依次记 `foot`、`spawn`（总表:143；调度:318–332，RVA `0x2A39768`；勘误二:23–26；E0:179–184）。
4. Map 独用 `LegacyRandom(level.randomSeed)`，不是战斗种子。按出怪顺序先 x 后 y 在各轴 `[-r,r]` 取偏移，即使范围为零也抽两次。格心加抖动后存为位置 p；游标定位点 `L = pos + (-抖动)`，不是脚点（地图:315–328；移动:164–166；RVA `0x2965E18`、`0x29829DC`、`0x2B866CC`；E0:30、191）。
5. `_DoSpawn` 先加出怪计数，再创建敌人，依次加入波次和最终名单，**两次追加都完成、让出前**才记 `spawn`。原生 `spawnOut` 还没追加；参考取紧随其后的同局同帧同阶段 `_DoSpawn iterOut`（状态 0 → 2，返回 1，WaitForFixedUpdate）。218 次的九槽差均为 `(1,1,0,0,0,0,0,0,0)`，只用来校验，绝不用差值补算（RVA `0x2A3C948–0x2A3CC44`；出怪:9–13、29；E0:36–55）。

### 回收计数和脚点

| 证据等级 | 规则 |
|---|---|
| 指令证明 | 原生池后进先出（RVA `0x49FD008`、`0x49FC54C`）。回收时先查确定性开关，再舍入图形挂点局部位置（`0x2BD2878–0x2BD28E0`）。回收过的对象在未回收过的对象上方，所以只需计数（终稿 B1:67–69）。 |
| 初值实测 | 加载时每个模板有一个临时实例回池，25 个临时实例、16 次首次生成均符合。`Game` 给每个模板的计数置 1。计数不含 UID 或 InstanceId，关卡创建的对象不复用实例槽（终稿:51–70；设计:38–40、98）。 |
| 裁决规则 | 出怪前若大于 0 就复用并减 1，否则取未回收过的实例；218 次脚点与此相符。阶段 7 记 `recycle` 时加 1，不在漏怪时加；参考局区分不了这两个加一时点，只有静态场景 P1 能检出（终稿 B1 第 3、4 项；勘误二 §3 第 20 项 (f)）。 |
| 地图往返拟合 | 挂点 d 取预制体中 Graphic 的原始 holderPosition（`m_LocalPosition` x、y），复用时两轴先 `round4`。令地图锚点 `o=((1-W)/2,(1-H)/2)`。从已存出生位置 p 算脚点偏移，每轴严格为 `f32(f32(f32(f32(p+d)+o)-o)-p)`。不能把加减约掉。218 次脚点中 117 次复用、101 次未复用，拟合无例外（终稿:55、81、1418；E0:28、231）。 |
| 位型实测 | 复用会改变挂点值的有 2 个出过场的预制体、3 次出怪。`main_04-02` 的 demon，UID 39 复用，脚点 y 为 `be4e7040`；41 未复用，为 `be4e6450`。`main_02-01` 的 shield，UID 90 复用，**挂点** y 由 `be4e6450` 舍入到 `be4e703b`。分支本身不入轨迹（终稿:72；E0:217、227、231；RX:184）。 |

### 移动和更新时点

- **出生。** 阶段 7 出生，下一帧阶段 3 的 BORN 计时归零，切到 MOVE，但不在这次更新执行 MOVE 移动。无检查点路线使用稳定寻路分支，初始下一格由定位点所在格查表（移动:197–205、283–300；RVA `0x2B91360`、`0x2975B48`；总表:172–175）。
- **转向。** `s = (Fp(moveSpeed) × Fp(0.5)).as_float()`。将期望速度与旧速度之差乘转向系数，加上避障力并限制合力；`v = v旧 + F × dt`，限速后位移为 `v × dt`。避障在第 1、4、7……次调用重算，使用 L 和 `pos + 脚点偏移`。各步按 `f32` 运算，不融合乘加，不是每帧直接走 `s × dt`（移动:312–340；RVA `0x29D3C70`、`0x29D4180`、`0x29D4398`；R4:169–179）。
- **存储和回写。** `engine::round4` 在 `f64` 中乘 10,000，就近取整、中点取偶，再除 10,000 转回 `f32`；绝对值不小于 `1e16` 或 NaN 时原样返回。阶段 3 位置存储逐轴舍入。阶段 6 物理回调后，对尚未回收的敌人逐轴写回 `f32(f32(pos+o)-o)`，**不再舍入**，下次 MOVE 从这个值开始。回写是拟合，未直接比阶段 6 的位置（地图:329–350；RVA `0x2BFCCD0` → `0x9227424`；总表:171、174；终稿:814、1418；R4:172、179–180）。
- **检查点。** 状态更新后再更新游标。MOVE 以 L 到目标格心距离不超过 0.05 为到达；无效格分支见 SB4。WAIT_FOR_SECONDS 在开始时取 `Fp(time)`，逐次减 `delta_play_time_fp()` 并以 0 为下限。等待给零方向，速度仍可衰减，位置不一定不变。它和调度器的固定秒数等待不同（移动:55–70、239–256；RVA `0x29781CC`、`0x2978EAC`、`0x2978F4C`、`0x297C4A4`）。

### 出口、生命和终局

**出口在本次移动之后。** 阶段 3 的同一次 `Enemy.OnTick` 内先移动、再更新游标、再检查出口。L 必须落在终点格且到格心距离平方 ≤ `0.05f²`。支持集的 visitEveryCheckPoint 为假，指令不要求游标已走完；但参考局的出口样本都已走完。总表 C6 中「均为 tile_end」只指该批样本，不是扣命条件。默认模式的有害离场路径没有按地块键判断是否扣命（调度:106–109；RVA `0x2B8D17C–0x2B8D1B0`、`0x2D93140`），不能从样本推出任意地块的行为。满足退出条件则进入 REACH_EXIT，`FinishMe(1)` 停止状态机（RVA `0x2B8D6D0–0x2B8D790`、`0x2975ACC`、`0x2982CAC–0x2982DBC`、`0x99EBEA4`；总表 C1、C6；移动:58–60）。

**战斗进行中每漏一只扣一点生命。** 先移出波次名单、增加完成数，再扣生命。加载器保证初始生命至少 1、敌人 lifePointReduce 为 1 且未覆盖、isUnharmfulAndAlwaysCountAsKilled 为假、没有全局增益或含 NORMAL 位的符文。不模拟生命修正和临时生命。`alwaysWinWhenFinish` 不建模，按假处理；已知置位路径 CAMPAIGN、主线 15 的类型 9 动作和 Act7Fun 活动模式都被加载条件排除。12 局败北均未改判（勘误二:90–91；调度:95–112；RVA `0x2A361CC`、`0x2D93140`、`0x26D31C4`；[docs/BATTLE_FINISH.md](BATTLE_FINISH.md)）。

**失败发生在致命敌人自己的阶段 3 更新内。** 生命写为 0，默认模式同步执行 `FinishGame(LOSE) → _DoFinishGame`。记录依次为 `finish_game`、该敌人的 `finish` 和 `tick`。**当帧继续跑完**：后面的敌人照常移动，物理回写、阶段 7 和晚更新照常执行。只停调度器宿主，不停池的回收等待。12 局均到阶段 9 和帧尾；同帧再漏怪和回收到期的后果只有静态依据，见 SB9、SB12。终局帧后不再推进（调度:109–114；RVA `0x26CDD20`、`0x2D93088`、`0x26D345C`、`0x2A42568`；E0:189；勘误二:38–45、86）。

**离场不等于回收。** 设漏怪帧为 L₀。延迟 1.0 秒来自代码，L₀ 阶段 7 就能首次恢复。若战斗继续，L₀+1 至 L₀+29 仍更新，先舍入位置，再沿出口方向用原转向控制器和已有速度移动。方向依次判左、右、下、上边界，内部出口见 SB10。L₀+29 阶段 7 回收、注销，才移出最终名单（调度:129–135、440–443；RVA `0x2B8F42C`、`0x2B87378`、`0x2982B1C`、`0x2B8DB64`、`0x2A36EF0`；总表 C8；R5 复核:110、118）。

**波次放行和胜利看不同名单。** 设 T 为本波末项分派帧，B 为最后一个波次成员移除帧。片段首次轮询在 T+2，波次放行为 `W = max(T+3, B)`。放行只清波次名单；零后延迟结束才加波数，有下一波则在 W+1 开始。末波经 `FinalSchedule` 和最终等待，首次最终轮询 `P₀ = W+3`。调度器先于回收协程登记，同在阶段 7 时先轮询后回收。末次回收在 R，则胜利帧为 `max(P₀, R+1)`。实测两胜分别为 F2619 → F2620、F3957 → F3958，均在最后一次回收的下一帧阶段 7 判胜（调度:48–49、120–122、456–460；RVA `0x2A3AFCC`、`0x2A35E48`、`0x2A3AA38`；总表 C18；E0:285、323–327）。

## 静态规格与未建模项

**以下分支只按静态规格实现，21 局原生参考都没有走到。** 场景测试固定的是模型预期，不是客户端验证。SB1–SB6 和 SB10 连场景测试也没有（终稿:685–699；勘误二:45、61–63；[tests/stage_replay.rs](../tests/stage_replay.rs):443–592；R5 复核:61–76）。

| 分支 | 行为 | 模型场景 |
|---|---|---|
| SB1 | 步长 ≤ 0.05 时 `PredictReached` 已为真，直接吸附到目标。 | 无 |
| SB2 | 一步进入不可通行格时反射位移。 | 无 |
| SB3 | 越界格求返回方向。 | 无 |
| SB4 | 移动阶段的 `GetNextDirection` 循环已到达 MOVE 点，包括该段表中格子无效即算到达。 | 无 |
| SB5 | 末检查点之前出口检查已通过。 | 无 |
| SB6 | 站在不可通行格中计算避障力。 | 无 |
| SB7 | 波次名单早已空，等到 T+3 才放行。 | S4 |
| SB8 | 首次最终轮询时名单已空，在 P₀ 判胜。 | S4 |
| SB9 | 致命帧再漏一只，仍改名单、增加完成数，不再改生命。 | 同帧两次漏怪，F717 |
| SB10 | 内部出口方向为零，不再向外移动。早期校准批有例，不在参考局内（总表 C8）。 | 无 |
| SB11 | 同一预制体同帧出怪与回收，出怪先用回收前的计数。 | P1，F746 |
| SB12 | 致命帧阶段 7 到期的回收仍执行，`recycle` 记在 `finish_game` 后面。 | 致命帧回收，F641 |

**哪些变化靠参考局查不出。** 录到的致命帧没有第二次漏怪、到期的回收或到期的调度步骤。生命转换的 `isPlaying` 检查（X5）只有 SB9 场景能查出被删；终局停止调度器（X6）由 SB9 和 SB12 两个场景检查；保留池宿主（X7）只有 SB12 场景检查。三者都是静态场景固定到模型，没有录像走到这些区分点。把池计数加一提前到漏怪也只有 P1 能检出。跳过致命帧后半段可由 `main_00-05` 的记录检出，不能靠 `main_00-04` 的记录检出，因为该局致命敌人最后更新（勘误二:49–53、80；R5 复核:112–123）。

出口、稳定寻路（STABLY）和转向力上限都没有恰好相等的判别样本；本版准入关卡的 WAIT 时间都是整秒，参考局区分不了定点和浮点倒计时。不能把指令中的比较边界或计时表示说成由录像证明（R4:183–188；勘误二:94）。

**不比对、不建模的范围。** 不额外还原逐对象派发顺序和预览游标对象行为；除攻击挂点和部署高度外，不算图形朝向、高度、当前地块、移动距离记账、`blackboard.isHanging`、`m_lastMoveDirVec`、`pdir`、完整骨骼动画、池内对象身份和预加载量。不算 `nextTurn`、波次和片段起始时刻。不模拟任意触发器碰撞和投射物特效、技能效果、天赋、模组、增益、召唤物、`randomImp` / `randomTrivial` 的消费者、战斗事件、终局帧之后、Manual 外的驱动和头部约定之外的开关取值。轨迹也不直接记录预览更新、阶段 6 位置、最终轮询、下一格、避障缓存或等待计时器（补遗:412；总表:163；R4:18、83；终稿:814；勘误二:93）。

## 运行入口、面板和卡牌

**输入投影。** 提取器取 manifest 中被至少一条日志操作引用的成员，保持原阵容顺序；未操作的卡不写头，也不写卡牌行。若其状态在 StartGame 后改变则提取失败。R0 因此为空阵容，S1 只有巡林者和杜林。原始信赖点由 queue 的 troop 取，时间来自 manifest 的 word，不能用记录末尾的已执行列表替代。预加载临时单位不投影，已有的开局计数器包含加载时消耗的 UID。

**运行准入。** [squad.rs](../src/stage/squad.rs) 在关卡准入之外核对最多 12 张不同卡、职业分支（corecaster、fastshot、guardian、protector）、阶段、等级、零潜能、无已解锁天赋（逐项检查 `talents[].candidates[]`，阶段和等级按先后顺序比较，达到 `unlockCondition` 且潜能达到 `requiredPotentialRank` 即拒绝）、默认皮肤和正反两面的本地骨架与 Start 动画。只接受严格递增的正时间戳、地图内坐标、方向 0–3、与位置类型相符的可部署地块。只执行 SPAWN 与 WITHDRAW，不触发技能。技能下标是阵容信息，不表示支持技能效果。

**面板。** 数值取 AttributesData 构造默认值（0x434EC74），敌人逐字段应用数据库等级 0 和关卡中 m_defined 的覆盖；面板移速不乘移动控制器倍率。干员从 character_table 取阶段等级帧，按 favor_table 的最大不超过信赖点的阈值取 battlePhase，再查信赖属性帧。两次线性插值分别用 binary32 减、乘、加，整数属性分别中点取偶再相加（0x44287CC、0x434E990、0x434E7C4）。无技能效果时 14 取默认 SpData 增量，30 为 SP_RECOVER_RATIO，均为 1。各槽转 Q32.32 时截断。初始 HP 取槽 0，实付费用写槽 4。

**时序。** [player.rs](../src/engine/battle/player.rs) 在阶段 2 先自然回费再更新卡牌。PrecisePeriodicTimer 周期须大于 42950 raw；减步长后剩余严格小于 42950 才加费并结转余量（0x27343A8、0x3E6F3CC）。到上限重置整周期，满费时不计时。再部署等待精确比较 ≤ 0。阶段 5 先重试再处理新到期操作，时间门为 FP(stamp) ≤ fixedPlayTime + D/2 + 42950 raw（0x270B904–94C）。失败不阻塞后续操作；同格替换先撤退，成功部署清理此前同签名的失败撤退。部署检查费用、卡状态和人数上限，分配新 UID、初始化、出生、扣费、转 USING。准入预制体以动画长度为速度，出生时间归一到 1 秒，次帧起阶段 3 更新，第 31 帧进 IDLE。

**结束。** 撤退退还实付费用的一半向下取整，原因 4，当帧停机、卡进冷却、回收。再部署价为基础费 × min(2, 1 + 0.5 × 已结束次数)，截断。敌人漏怪原因 1，回收延迟由 OnReset 写 1 秒（0x2B87378），非预制体字段。_OnUnitDestroyed 在 0x2A36148–1B0 先转 Enemy 再验证，干员不改敌人计数。S1 的 F90、F120 部署分别到 F2161、F180 成功；F2161 阶段 2 卡就绪，阶段 5 扣 10 费。满费后消耗再恢复、同格自动替换、三次及以后定价仅有静态依据和场景测试，不算原生校准。

## 阻挡与普攻

**输入。** [combat.rs](../src/stage/prefab/combat.rs) 在关卡准入时检查出怪模板，在运行入口检查干员。只接纳默认模式的单目标普攻、事件驱动前摇、默认搜索与半帧冷却重置、无主动增益、零随机出生延迟。空阵容不执行攻击，可缺少 Spine 动画或使用动态动画键；非空阵容须有固定 Attack、同长片段、每面一次 OnAttack 和所需挂点。部署高台另读 map_camera_views/summary.json 中小写 levelId 对应的 _debug.highlandHeight。

**选敌。** 阶段范围格按部署方向旋转，与预制体圆形碰撞体测试重叠。近战先看阻挡列表，范围搜索只选地面目标。远程不强取阻挡者；巡林者的 SecondaryFilterAdvancedSelector 优先飞行目标，杜林的 AdvancedSelector 无此优先级。再按嘲讽、距出口估值桶、UID 比较。沿游标找下一移动检查点，按格子路径距离加后续路段和格内方向投影（2975568、2981F34）。先除以 FP(0.1f) 再向下取整；整数距离在桶边界处不能改成乘 10。未被阻挡的远程敌人按圆形范围选干员，同嘲讽优先后部署者。

**时序。** [block.rs](../src/engine/battle/block.rs) 在干员自己的 P3 状态和冷却更新后搜索，部署次帧起每三次更新一次，含 BORN。地面距离平方 ≤ f32 位型 3efffebd，按 floor(FP(d²)/FP.EN3) 再按 UID 升序，跳过装不下的候选。体积来自非负 blockVolume，否则用预制体值。等桶及混合体积只有静态依据和测试（2B010A8、2B8690C）。注册后按最小间距 0.5 和碰撞偏移确定落点，P1 在 FP(0.2f) 内插值；S3 F902 先后阻挡 88、87、85，F903–908 可见位移。敌人 MOVE 在自己的 P3 进入 COMBAT，保留速度、继续更新游标。撤退在 P5 清列表；已施放的敌人等结束才恢复移动。

**普攻。** [attack.rs](../src/engine/battle/attack.rs) 先看冷却余量是否严格小于 42950 raw，再扣步长，施放帧不扣（27C36B0、3E6E984）。周期为基础时间除以 clamp(攻速,10,600)/100。动画时长倍率为周期秒数除以片长，下限 0.1、非负上限由预制体给出；时长为片长乘倍率，播放速度为倍率的倒数（306C4B4–5D8）。P9 从施放帧开始推进动画，累计时间严格大于事件时间才触发（27044B8），P7 协程等待事件或超时，效果后按剩余时长就近取整等待。结束先停该单位的施放协程（268B8A0、268AF70），再执行回调；P7 新注册的协程不在当次快照内。S2 源石虫和斑点分别在第 23、33 帧结束，早于 51、36 次扣减，故下一次 P3 施放相隔 52、37 帧。S3 泡泡第 36 帧结束时余量 5120 raw，回调直接重施，先记新 cast 再记旧 cast_end（431023–431024）。

**结算。** P7 近战物理伤害为 Q32.32 的 max(攻击−防御, 攻击×FP(0.05f))，不取整。剩余 HP 小于 42950 raw 则置零，真实变化按写回后减写回前。HP 写入内同步进入死亡、打断自身施放、释放阻挡、停机、移出波次名单，不扣生命。DestroyEntity（2D8DFFC–2D8E034）对死亡和漏怪延迟 1 秒回收，撤退立即回收。S2 F677 P7 开始的死亡等待到 F707 P7 回收；回收前仍有状态 −1 的更新。

**取消与重施。** 前摇结束时目标已失效，不发射也不伤害。原因 3 在首发前清零冷却（269290C、268AC50、268E3C4），干员结束回调随即搜索；有目标就在同一 P7 重施，否则退出攻击。19-sB 两种各 8 次。S6 的 mocock 周期 2.7 秒，P9 动画第 23 次更新触发，下一 P7 发射。其 ATTACK 不在结束回调中连发，冷却先检查后扣，81 次扣减后第 82 帧再次施放。

**投射物。** [projectile.rs](../src/engine/object/projectile.rs) 在施放时定朝向，P7 效果内取烘焙枪口偏移，分配全局 UID。下一 P3 开始追踪受击挂点，每步写回四位小数。抛物线按 XY、直线追踪按 XYZ 计算距离和到达（2EEF070、2ED0768），只比较地图 XY。到达时仍存活才结算；S5 箭 66 的最后一次在途更新是 F1751，F1752 到达并回收，不命中。法术减伤按 Q32.32 顺序先乘 (100−法抗)，再乘 FP(0.01f)，与物理共用下限（2735404）。

**干员死亡。** HP 归零同步进入原因 2，打断自身施放，进入状态 6，解除全部阻挡，播放 Die，停机，卡进入冷却，不退费。死亡与漏怪共用一秒回收协程；G 的 F824 P7 已取快照，等待从下一帧算，到 F854 P7；S6 的 F1568 P3 注册可参加当帧 P7，到 F1597 P7。

## 轨迹、参考和验收

### 文本与首差

[src/trace.rs](../src/trace.rs) 是轨迹语法的唯一定义，模拟器输出和参考文件共用。例为 `main_00-01` 参考的头和前两帧：

```text
stage main_00-01
run seed=78182649 counter=26
F 0
- start 10 99 8
- wave 0 start
F 1
7 action 0 0 0 2
```

头为 `stage <stageId>`、`run seed=<i32> counter=<u32>`，随后是零或多行 `member card character phase level favor potential skill`，再是零或多行 `op stamp_word op card row col direction`。stamp_word 为原始 f32 位型（8 位小写十六进制）；操作码 0 部署、1 撤退，方向依次为上右下左，行从下向上计。战斗种子不是 Map 种子。其余运行条件（默认模式、难度 1、确定性、自动回放、延迟更新地块、以回收为最终移除时点、无战前对话波）由提取器逐局核对，不写进头。

有记录的帧才写 `F <frame>`，帧号严格递增。逐行写 `阶段 类型 字段…`，单空格分隔、LF 结尾；帧内按执行顺序，不重排。阶段记号是控制器正在执行的 `Phase` 的序号加一（1–9），`on_tick` 外写 `-`；参考局只出现 `-`、`2`、`3`、`5`、`7`、`9`。向量逐轴写 8 位小写十六进制位型。`Trace::parse` 失败给行号和期望格式，`Display` 按同一语法还原（`src/trace.rs:325–335、378–488`）。

| 类型 | 字段顺序 | 采样点（E4 `src/p3.ts`；E0:175–189；出怪:24） |
|---|---|---|
| `start` | cost cap limit | StartGame 入口的关卡选项。 |
| `cost` | cost | SetCost 返回后的余额。 |
| `cost_mod` | uid delta | ModifyCost 返回，来源和增量取入口参数。 |
| `card` | card from to period finishes | set_state 返回，旧新状态取入口，周期为 raw，离场计数尚未自增。 |
| `init` | uid slots | Entity.Init 返回，按序写 38 个有符号十进制 raw。 |
| `preset` | uid character | 干员 BObject.Born 入口。 |
| `panel` | uid hp slots | Entity.OnBorn 入口，HP 和 38 槽均为 raw。 |
| `deploy` | uid card row col direction | 创建干员返回，早于 ModifyCost。 |
| `char_state` | uid from to | 已部署状态机写入点；探针在创建返回时登记，不采登记前的 BORN 初始写入。 |
| `char_finish` | uid reason hp | Character.FinishMe 入口。 |
| `char_recycle` | uid | Character.OnRecycle 入口。 |
| `search` | uid volume count | SearchBlockee 到期返回，读占用体积和人数。 |
| `block` | uid enemy volume count | AddBlockee 返回，双方 UID 取入口，计数取返回。 |
| `unblock` | uid enemy volume | RemoveBlockee 返回，记录剩余体积。 |
| `unblock_all` | uid enemies | ClearAllBlockees 入口，非空列表按原顺序用逗号分隔。 |
| `enemy_state` | uid from to | 敌人状态写入，涉及 ATTACK 2、COMBAT 3 或 DEAD 5。 |
| `cast` | uid target cooldown | CastToTarget 成功返回；施放者和目标取入口，冷却取返回 raw。 |
| `anim_event` | uid | _OnReceiveEvent 入口，UID 为施放者。 |
| `effect` | uid target | OnCastOnTarget 入口。 |
| `launch` | uid source key | CreateProjectile 返回；目标取对应 effect，调用参数是挂点。 |
| `fly` | uid position.x position.y time | OnTick 返回，未停止、未到达，时间为 raw。 |
| `fly_end` | uid time | OnTick 返回，已停止、已到达；取入口 UID，不投影回收后的变换。 |
| `proj_reached`、`proj_stop`、`proj_recycle` | uid | 到达、停止、回收入口；回收后 UID 为零的再次停止不投影。 |
| `impact` | uid target force result | DealHitTarget 返回，晚于嵌套伤害和回收。 |
| `die` | uid | Die 动画。 |
| `cast_end` | uid reason before after | FinishIfNot 返回，冷却取入口和回调后 raw；0 正常，1 自身结束，3 丢失目标。 |
| `hp_zero` | uid | OnHpZero 入口。 |
| `death` | uid position.x position.y counts | 敌人 FinishMe(2) 入口，计数尚未更新。 |
| `damage` | uid source before amount delta after | ApplyModifier 返回；受击者、来源、原 HP 和请求伤害取入口，真实变化与新 HP 取返回，均为 raw。 |
| `wave` | index start（布尔） | 首次进入波次写 `start`，放行清名单写 `release`。 |
| `action` | wave fragment queue_index action_type | 分派时，执行器之前。 |
| `allocate` | uid | 预览游标、干员或投射物分配；敌人的 UID 随出怪记录。 |
| `foot` | uid offset.x offset.y | Born 内的 MoveController.OnStart，先于同 UID 的 spawn。 |
| `spawn` | uid prefab_key route_index position.x position.y counts | CreateEnemy 的键、路线和位置，配两次追加后的 iterOut 计数。 |
| `tick` | uid state cursor_index position.x position.y velocity.x velocity.y | Enemy.OnTick 返回，含离场后。state 为原生状态机的 `i32` 状态，MOVE 为 `1`；FinishMe 停机后读为 `-1`。 |
| `finish` | uid position.x position.y counts life | FinishMe 的位置，生命更新后的名单和生命。 |
| `recycle` | uid counts | 回收回调移除最终成员后。 |
| `finish_game` | result life counts | 终局链只记一次；`engine::GameResult` 写 `win` 或 `lose`。 |

`counts` 为 `SchedulerCounts` 的五项，依次是 `wave_enemies,final_enemies,spawned_enemies_cnt,spawned_waves_cnt,finished_enemies_cnt`，取原生下标 0、1、3、4、5。脚点偏移和模板的回收计数没有独立查询接口；击杀、有效完成、有效击杀、有效漏怪、阻塞计数和后延迟标志不对外提供（终稿:794、814；E0:175）。

`trace::compare(expected, actual)` 按序逐条比较两侧全部记录，返回首个 `Difference`：从 1 起的序号、帧、阶段、类型、uid（该类型有 uid 时）、字段、expected 和 actual。同一位置先比帧，再比阶段，再比类型和各字段。只有一侧有记录时，`field=record`，有的一侧给记录文本，另一侧给 `absent`。模拟器尚未产生的类型也只是普通首差，没有豁免。面板首差显示槽下标。字段名：

```text
frame phase kind record index start wave fragment queue_index action_type uid
offset.x offset.y prefab_key route_index position.x position.y
counts.wave_enemies counts.final_enemies counts.spawned_enemies_cnt
counts.spawned_waves_cnt counts.finished_enemies_cnt
state cursor_index velocity.x velocity.y life result
cost cap limit delta card from to period finishes slots character hp row col direction reason
volume count enemy enemies target cooldown before after source amount
```

`trace::replay` 按参考头加载关卡、开局，逐帧推进到终局或参考末帧，再比较全部记录；记录一致而仍未终局时报 `Unfinished`。

### 参考的生成

参考是派生文件。[examples/extract.rs](../examples/extract.rs) 只用 `serde_json`，从 E4 原生日志重新生成 [tests/references/](../tests/references) 的全部文件：

```sh
cargo run --release --locked --offline --example extract -- .agent-tools/probe/p4-e4/raw tests/references
```

接受的对局只在 `RUNS` 一处列出：运行目录及其各局关卡。文件名为 `<运行>.<局序>.<stageId>.trace`，因为同一关可能在多次运行中出现。投影直接构造 `trace::Record`，写出后用 `Trace::parse` 读回核对，不另有语法。每条记录取其采样行的帧和阶段，按原生行序排列。提取器先核对全部输入，任一局不合即报错退出、不写文件；全部通过后删除目录中的 `.trace` 再写入，目录中有其他文件则报错。同一输入两次运行逐字节相同。

核对内容：行号连续、每局一个 Manual 结果且帧数等于 tick 行数，`StartGame` 的确定性和三个开关、`DefaultGameMode` 与难度 1、无战前对话波；`spawnOut` 紧跟同局同帧同阶段的 `_DoSpawn` 恢复且九槽差为 `(1,1,0,0,0,0,0,0,0)`；CreateEnemy 两个重载一致；`FinishMe(1) → OnFinish → SetLifePoint → lifeOut`、`FinishMe(2) → OnFinish` 与 `OnRecycle → _OnEnemyRecycled` 逐对成链；调度阻塞计数为零，击杀加有效漏怪等于完成数。对象回收后才采到的行 uid 为 0，不投影。P3 `template` 行不读取，其 moveSpeed 是误读（E4 RULING 3）。

### 每次回归

`cargo test --locked --offline` 用实际 `data` 和提交的 `prefab_data/` 回放 `tests/references/` 下每份参考，任何差异都失败并报首差（[tests/stage_replay.rs](../tests/stage_replay.rs) `every_reference_replays_to_its_last_record_without_difference`）。共 21 份参考、194,453 条记录、177,216 次敌人更新，无差异。验收只指模拟器与当前参考一致。

[tests/stage_route.rs](../tests/stage_route.rs) 另核对 14 关的路线表数（共 850 张），每张表在地图每格都有节点。

逐份查看首差：

```sh
cargo run --release --locked --offline --example stage_replay -- data prefab_data tests/references/*.trace
```

[examples/stage_replay.rs](../examples/stage_replay.rs) 对每份参考打印 `no difference` 或首个差异；任一份有差异、加载失败或到参考末帧仍未终局时，退出码非零。

**数据更新可能使回归失败。** `data` 是外部仓库，链接不锁定提交。遇到以下情况先核对 `eac2158d`，新增成员要明确分类，不能用模拟结果重写期望（补遗:180、504）。

| 变化 | 报告位置 |
|---|---|
| 参考关卡读取的内容改变了战局 | 该局回放测试报首个差异。 |
| 打开的对象增加未分类成员 | `Shape` 指出成员路径；无值的 EnemyData 扩展按前述例外处理。 |
| 重新导出的 `prefab_data/` 改变回放所用预制体的有效值并影响记录 | 该局回放测试报首个差异。若 SPAWN 缺记录或不再准入，该局先报加载失败；准入数和各规则首错数的变化由 [tests/prefab_data.rs](../tests/prefab_data.rs) 报出。 |
