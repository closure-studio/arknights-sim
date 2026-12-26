# 关卡、干员部署、普攻与回放验收

Android **2.8.01**（220），ArkHook FastLoad + Manual，自动回放。游戏数据（镜像 `eac2158d`）、预制体数据和设备使用同一资源版本 `Res:26-12-16-16-43-14-34448931`。**18 个关卡行能加载并跑到胜负，逐帧校准仅覆盖这些条件下提交的原生参考所记录的事件。**（[资源包清单](evidence/stage/bundles.txt)第 1–2 行为资源版本和 `libil2cpp.so`）

## 构建与证据

[docs/evidence/stage/bundles.txt](evidence/stage/bundles.txt) 记的是设备文件 `libil2cpp.so`，SHA-256 为 `5fc9093352c4d1aa83c8183a374360cdad7a38270ec4ab8455e4abbf72789c34`。本文 RVA 来自静态分析用的内存映像，SHA-256 为 `57bac22255056069fb67279d04bc59cd4bce8223f08699f59f8bdf02a238c671`。探针在进程中核对代码位置，未逐字节比较两个文件（[docs/COROUTINES.md](COROUTINES.md)「构建与方法」）。

关卡证据中提交预制体数据 `prefab_data/`、资源包清单和由原生日志导出的参考轨迹 [tests/references/](../tests/references)。原生日志 `.agent-tools/probe/p57-native/raw/<run>/probe/events.jsonl` 仅保存在本地，不提交。旧运行目录也从这个根目录通过符号链接读取。

## 哪些结果经过回放

**整局比对，不设容差。** 按发生顺序比对波次开始和放行、每次动作分派、局内每次分配及 UID、每次出怪的帧、预制体、路线、位置位型、脚点偏移位型和名单计数。从出生到回收或终局帧结束，逐次比较敌人更新的状态、检查点下标、位置和速度位型。漏怪比帧、位置、名单、生命；回收比帧、UID、计数；终局比帧、阶段、结果、生命和计数。另比开局和费用、卡牌、部署与撤退、干员状态以及双方出生面板。普攻比阻挡顺序、目标、冷却、动画事件、效果、投射物生命周期、HP 变化和死亡链。`70-p54` 和 `71-p54c` 第 0 局另比一次手动技能：付费前的 SP、SKILL 状态、增益的开始和结束，以及其间的治疗。`93-p56b` 第 0 局比治疗附带的闪避、来源离场时在途的治疗和泡泡的同键增益，第 4 局比可颂的光环、模式天赋、撤退和再部署，第 1 局比翎羽击杀得到的费用和她的全额退费，第 2 局比芙蓉的治疗和技能、卡缇治疗自己；第 3 局有一步的接触次序不同，见「光环的进入次序」。`80-p55` 第 2 局比自动技能和替换普攻的技能：斯图尔德、可颂和吽的 16 次付费及其后的施放、投射物和伤害。`94-p56c` 第 0 局比幽灵鲨的二技能和一次两个目标的普攻；第 1、2 局比她的 1、3 级模组；第 3 局比缠丸的模组、流星的一技能和治疗，有四步的接触次序不同；第 4 局比流星的两次二技能（六个敌人中的五个、命中前的减防）和泡普卡的普攻。`92-p56a` 的六局比可颂的二技能：1、7、10 级共八次施放（一次没有目标），依次推动、晕眩和伤害，以及失衡中每一步的位置和速度。`95-p56d` 第 0 局比 10 秒的二技能之后的晕眩，第 1 局比给已死亡的攻击者加的增益，第 2 局比转身中的受击挂点，第 3、4 局比推动，第 5 局比目标已满血时治疗附带的增益和幽灵鲨的 2 级模组。`96-p56e` 的两局比光环的主人阵亡而受益者还在场，见「天赋」中的光环。`100-p57-c` 比洋灰的特性：阻挡时才回复 SP，开关各 24 次；`100-p57-t` 比熔泉一技能的两次施放，两次都没有可标记的敌人；`100-p57-full` 和 `100-p57-dead` 比途雅的治疗弹：前者到达时目标已满血，后者到达前目标已死亡。

`tests/references/` 有 52 份参考，另有三局在 `tests/contact_order/`；全部 55 局见 [examples/extract.rs](../examples/extract.rs) 的 `RUNS`。关卡、种子、计数器和操作见各文件头；`finish_game` 给出胜负和余命，不一定是该帧的最后一条记录。下列命令按文件和总计统计记录与敌人更新，不计文件头和帧标记；把 `tick` 换成其他事件名即可统计该类事件。

```sh
awk '
  FNR == 1 { if (NR > 1) print file, rows, ticks; file = FILENAME; rows = ticks = 0 }
  $1 ~ /^[-1-9]$/ { rows++; total++; if ($2 == "tick") { ticks++; updates++ } }
  END { print file, rows, ticks; print "total", total, updates }
' tests/references/*.trace
```

**可加载不等于已回放。** 将下文 `support_census` 输出的可加载关卡与 `awk '$1 == "stage" {print $2}' tests/references/*.trace | sort -u` 比较，即可找出没有原生参考的关卡。

**只按常量准入。** 用 `awk '$2 == "spawn" {print $4}' tests/references/*.trace | sort -u` 取实际生成的 19 个敌人键。其余 110 个准入预制体只核对常量和已见类，不比类的参数和实例数。`Abilities.NoPreOneshotAnimation` 的见证仅来自 `main_04-02`。

参考轨迹之外的校准数据和 Python 模型的比对不属于 Rust 回归测试，不能据此扩展支持范围。

## 如何开局

[src/trace.rs](../src/trace.rs) 的 `trace::replay` 是完整调用路径。运行输入为 `stageId`、战斗种子、`StartGame` 计数器、阵容与原始操作。难度和类型来自关卡行，不由调用方指定。同一关卡文件不唯一确定关卡行。加载阶段消耗 UID 的队员、衍生物和临时敌人不重建。

| 接口 | 约定 |
|---|---|
| `arknights_sim::stage` | `GameData::open` 读取数据根，`PrefabData::open` 读取预制体数据目录。`Stage::load(&data, stage_id, &prefabs)` 返回只读关卡或 `LoadError`。`Run::load(&data, stage_id, &prefabs, &input)` 另解析运行条件。`GameData::assemble(&prefabs, UnitRef)` 返回一个单位的参数、模式和缺失资源，见「单位装配」；`PrefabData::modes(key)` 只返回模式引用。`stage_ids`、`enemy_keys`、`admit_enemy` 供普查，`enemy_record`、`tile_record` 和 `asset_record(AssetKind, key)` 返回记录原文。 |
| `arknights_sim::engine` | `BattleController::with_global_counter(seed, counter)` 用默认模式创建控制器，`with_game_mode(mode, seed, counter)` 用给定的 `GameMode`。需要轨迹时先 `record_trace()`。第 0 帧在 `on_tick` 外 `start_game(Arc<Run>)`，失败的操作逐帧重试；不要重试用 `start_replay(run, false)`。然后逐帧 `on_tick`，直至 `game().unwrap().result()` 从 `None` 变为 `Some(GameResult::Win)` 或 `Some(GameResult::Lose)`。 |
| 查询和复制 | `Game` 提供 `stage`、`cost`、`life_point`、`counts` 和 `result`。`enemies()` 按登记表 UID 顺序给出实例和敌人，可查 `prefab_key`、`map_position`、`cursor_index`、`state`（见 `src/entity/enemy.rs` 的 `EnemyState`，停机后为 `None`）。克隆共享关卡，局内状态、回收计数、敌人和已有轨迹各自复制。 |
| 调用错误 | 重复开局、跑过帧才开局、开局后才请求记录、手动 `recycle(id)` 回收单位槽、终局帧后再 `on_tick` 均 panic。`trace()` 返回已记录的 `arknights_sim::trace::Record` 切片，未请求记录时为 `None`。`trace::replay(&reference, &data, &prefabs)` 按参考头开局并比到首差。 |

[调度器](../src/engine/battle/scheduler.rs)是 `engine::battle` 的子模块。`math` 不依赖库内模块。[read.rs](../src/read.rs) 是读字段、记失败的公共层，供各模块使用。[parts](../src/parts/mod.rs) 按类名登记战斗零件并读它们的原始字段，依赖 `engine` 和 `entity`，不认识关卡、阵容和预制体；`stage` 用它构造战斗数据。`stage` 使用 `engine` 的定点数与时间步长，并用 `entity` 的战斗模板（`Combat`、`Mode`、`Attack` 等）和经 `engine` 重导出的 `Panel` 构造战斗数据；`entity` 读取 `stage` 的地图与路线，并使用 `engine` 的定点数、随机数和对象标识。两者都不依赖 `trace`。`trace` 的事件只用值类型，`replay` 经 `stage` 开局并驱动 `BattleController`。敌人和干员只改自身，状态变化以 `(from, to)` 值返回；引擎改 `Game`、登记表和轨迹，启动协程，单位状态行只由 `record_state` 写入。阶段 3 先执行敌人更新再回调 `TickEvent::Tick`。

**只实现确定性模式。** Manual 驱动置 `BattleController.isDeterministic = true`。位置存储和回收时的图形挂点按四位小数舍入；没有非确定性选项。阶段 6 的物理回写不是一次位置存储。干员、敌人和预览游标的玩家归属均为 `PlayerSide.DEFAULT`；标为不活跃会把敌人从主、晚两轮更新名单中排除。此过滤分支只有静态依据，参考局不这样运行（RVA `0x2B8667C`、`0x2C04954`、`0x29D63F4`、`0x29D667C`）。

**约定而非录像事实。** 账号已通过所有关卡（PASS 或 COMPLETE）。这不是输入或轨迹头字段。下述合法 STORY 的 `Condition.Check` 因状态超过 1 返回假，不调用 `AVG.StartStory`，动作只占一次恢复。找不到剧情行时，客户端传入 `allowMissing=true`，账号是否通关都要播放，加载时拒绝。两条路径都会让出一次，不能从耗时反推播放与否（RVA `0x46218C8`、`0x2A3F3D0`、`0x414F12C`、`0x2A3F444–0x2A3F4A8`）。

**忽略热更新。** 模拟的是未打热补丁的 2.8.01，绝不打开 `[uc]lua/` 下的文件。若 `[uc]lua/hotfixes/` 的模块改了模拟路径，例如修改 `Enemy.Spawn`，变的是客户端，模拟器不变，也不会报警。

## 支持集和加载失败

**严格加载。** 在上述运行条件下，加载成功就运行到胜或负。不等出怪才决定支持与否，也不接受只跑一段的关卡。即使某个 SPAWN 在预计败北之后，它用的路线、敌人数据和预制体也须通过加载检查（[src/stage/level.rs](../src/stage/level.rs) 的 `Stage::parse`）。

普查使用同级数据仓库 `ArkHost/ArknightsGamedataPure`（由 `data` 链接），不跳过任何条目：每个关卡行、每个敌人预制体，以及 `character_table` 的每名干员（没有预制体的只试一个配置，有的试各阶段、技能等级和模组的组合）都各有一段，写明能加载，或列出全部原因及其类别；随后是各类条目的合计和按原因的汇总（失败数、条目数），最后是能加载的键。同一份数据的输出逐字节相同。键的基线在 `tests/baseline/`，由 [tests/stage_cases/keys.rs](../tests/stage_cases/keys.rs) 逐键核对，只能增加。下列数量只对 `eac2158d` 和本版 `prefab_data/` 成立（[examples/support_census.rs](../examples/support_census.rs)）。

```sh
cargo run --release --locked --offline --example support_census -- data prefab_data
```

| 范围 | 结果与依据 |
|---|---|
| 关卡行 | 3,720 行，3,378 行有关卡文件。除敌人预制体准入外通过所有检查的称为结构通过，共 26 行。最终可加载 18 行（MAIN 14，DAILY 4）。 |
| 支持集外 | 其余 3,702 行均在加载时被拒，普查列出各行的全部原因。其中 273 行有未分类的可选成员（共 12 个成员名），报 `Unread`。 |
| 只差预制体 | 上述拒绝中 8 行的全部原因都在敌人预制体上（规则 18，以及模式 0 的能力）：`main_02-04`、`sub_02-02`、`sub_02-05`、`sub_03-1-1`、`sub_03-1-2`、`sub_03-3-1`、`wk_melee_2`、`wk_melee_3`。涉及 `rogue`、`rogue_2`、`aoemag`、`lurker`、`jshoot`、`jmage` 六个预制体，其类未在参考局中全部出现。 |
| 预制体 | 2,245 个敌人键中准入 129 个。18 行列出 23 个键。准入一个键不等于支持一关，还要过其余 79 项。 |
| 剧情 | 有文件的行合计 613 个 STORY，478 个无对应行，44 个符合下述形式。结构通过行的 11 个均符合。 |

### 数据来源和错误顺序

`GameData::open` 一次读取 `excel/stage_table.json`、`levels/enemydata/enemy_database.json`、`excel/story_table.json`、`battle/battle_misc_table.json`、`battle/level_script_table.json`、`battle/ep_breakbuff_table.json`、`excel/character_table.json`、`excel/skill_table.json`、`excel/uniequip_table.json`、`excel/battle_equip_table.json`。它们提供关卡身份、等级条目、剧情条件、场景重定向和脚本索引。按需读的关卡文件提供选项、地图、路线、波次、动作、敌人引用和 Map 种子。镜像是第三方提取结果，不含预制体的控制器常量、挂点和地块类，也不给出局内分配前的 UID 计数器。

一次加载报出全部失败，`LoadError::failures` 按读取顺序给出（[src/read.rs](../src/read.rs)）：先是关卡行和关卡侧表，再是关卡文件，最后是阵容、敌人和操作。读不出来的一项只跳过依赖它的部分；文字相同的失败只报一次。每条失败属于三类之一（`Failure::kind`）：

| 类别 | 失败 |
|---|---|
| 缺零件 `Kind::MissingPart` | 类没有登记 `Unregistered`，事件还没有触发处 `Unwired`（带上由哪个任务或玩法来触发），字段没有读取者 `Unread`，敌人准入 `Admission`，以及 `Refused` 中以战斗部分命名的各项 `Rule`（`Abilities`、`Skills`、`Levels` 等） |
| 数据错误 `Kind::BadData` | 必需数据根、公共表及其他文件不可读 `Read`，JSON 语法错误 `Syntax`，缺必需成员或类型错 `Shape`，引用不成立 `Reference`，`Refused` 的 `Rule::Data` |
| 不在范围 `Kind::OutOfScope` | `Refused` 的 `Rule::Scope` |

`levelId` 指向不存在的文件时，在关卡表的 `stages[<id>].levelId` 处报 `Refused`。路径的 `[]` 代表任一下标（`src/read.rs` 的 `Object::close`；`src/stage/level.rs` 的 `GameData::read_level`）。

### 成员分类

打开一个对象，就逐名处理其成员。**读取**把有类型的值交给加载器；**限定**要求中性值或指定常量；**按名忽略**不看成员的值，并注明是原版不读、不影响战斗，还是由哪个任务来读（`Unused`）。未选择的字典行、未生效符文的正文不展开。只有 `EnemyData`（数据库 `enemyData`、关卡 `overwrittenData`）及其 `attributes` 放行无值的未知成员：`null` 或含 `m_defined: false` 的对象。已识别的定义包装读 `m_defined`，为真才读 `m_value`，否则忽略后者（`src/read.rs` 的 `Object::close_enemy`；`src/stage/parameters.rs` 的 `defined`）。

下表只列 Stage 加载时按名忽略项。Run 另读部署地块的 buildableType；advancedBuildableMask 由 Stage 读取，部署时判断，见「时序」。分类依据是字段用途和取值调查，不是对所有原生读取者的穷举证明（函数除 `EnemyRow::read` 在 `src/stage/parameters.rs` 外，均见 `src/stage/level.rs`）。

| 对象 | 按名忽略 |
|---|---|
| 关卡表顶层（`GameData::open`） | mapThemes、tileInfo、forceOpenTable、timelyStageDropInfo、overrideDropInfo、overrideUnlockInfo、timelyTable、stageValidInfo、stageFogInfo、diffGroupTable、storyStageShowGroup、specialBattleFinishStageData、recordRewardData、apProtectZoneInfo、antiSpoilerDict、storylines、storylineStorySets、storylineTags、storylineConst、cgGalleryDisplays、cgGalleryGroups、cgGalleryCgs、sixStarRuneData、sixStarMilestoneInfo、sixStarCompatibleInfo、conditionalDropInfo |
| 关卡行（`GameData::read_level`） | unlockCondition、zoneId、code、name、description、hardStagedId、sixStarStageId、dangerLevel、dangerPoint、loadingPicId、canPractice、apCost、apFailReturn、etItemId、etCost、etFailReturn、etButtonStyle、apProtectTimes、diamondOnceDrop、practiceTicketCost、dailyStageDifficulty、expGain、goldGain、loseExpGain、loseGoldGain、passFavor、completeFavor、slProgress、displayMainItem、hilightMark、bossMark、appearanceStyle、stageDropInfo、levelMapId、canMultipleBattle、startButtonOverrideId、mainStageId、sixStarDisplayRewardList |
| `battle_misc_table`（`misc`） | effectBlacklist、particleEffectManagerConfigs；格子的类别 tileTypeDict 等 T7。`miscConfig` 只读 slowDownTemplateKey，忽略 palsyOverflowEffect、defaultDozeAnimPlaybackSpeed、defaultDozeAnim、AUTOCHESS；palsyLimitedStackCnt 等 T12，prdBaseProbs 等 P6 |
| 关卡根、`options`（`level_rules`、`options`） | 根的 levelId、bgmEvent、environmentSe；选项的 characterLimit、initialCost、maxCost、costIncreaseTime |
| 地块、波次和片段（`tile_map`、`waves`） | 地块的 buildableType；波次和片段的 name |
| 动作（`action`） | isValid；非 SPAWN 的 count、interval、routeIndex、autoPreviewRoute、autoDisplayEnemyInfo；类型 5 的 key |
| 剧情行（`GameData::story`） | id、needCommit、videoResource、trigger、setProgress、setFlags、completedRewards |
| `EnemyData`（`EnemyRow::read`） | name、description、numOfExtraDrops；viewRadius 等 T12 |
| `attributes`（`EnemyRow::read`） | spRecoveryPerSec。12 个免疫成员（`IMMUNITIES`，`src/entity/flags.rs`）为真时各记一次永久的免疫计数，见「免疫」 |

**敌人数据的读取。** 每个数据库条目和 `overwrittenData` 只由 `EnemyRow::read` 读一次，`Stage::load`、`Run::load` 和 `GameData::assemble` 共用；`EnemyLayers` 是唯一的叠加规则：每个成员取最后一个已定义它的层，都未定义则保留 AttributesData 构造默认值。读取的成员缺失报 `Shape`，路径为 `<敌人 id>.value[i].enemyData.…` 或 `enemyDbRefs[i].overwrittenData.…`。数据库 2,522 个条目的成员全部齐全，故一律必需。5,725 份 `overwrittenData` 中，下列所读成员有缺省，缺省视为未定义：motion、notCountInTotal（各 103 份）、tauntLevel（8）、epDamageResistance、epResistance（各 103）、damageHitratePhysical、damageHitrateMagical（各 214）、epBreakRecoverSpeed（608）、blockVolume（1,388）；其余必需。

**干员行的读取。** 运行和装配共用 `MemberTables::member`（`src/stage/parameters.rs`）的结果，所读成员缺失报 `Shape`。属性帧中从 epDamageResistance 起的五个成员在 character_table 的 6,013 帧中全部缺省：阶段帧保留构造默认值，信赖帧按增量 0 处理。12 个免疫成员取干员等级所在两帧中较低的一帧（`0x434EB8C`–`EC3C`），与敌人的一样各记一次永久的免疫计数；信赖帧的不起作用（`0x434E8D4`）。随包数据的这些帧中全部为 false。

干员行、它的阶段、关键帧、天赋和特性、技能槽、专精，以及模组的两张表，读完都收尾：没有读过、也没有按名忽略的成员报 `Unread`。国家、组织和小队取 `mainPower` 和 `subPower` 中的，行里的同名三项只供界面（`0x2BD9188`–`B8`，随包数据中两处相同）。`characterPrefabKey` 须为空或干员自己的 ID（`0x2BD9068`）。原版在战斗里读、规则还没有的：`position`、`rarity`（P6，校验器和卡牌筛选），`overrideTokenKey`、`tokenKey`、`tokenAttributeBlackboard`（T11，召唤物）。

**关卡行的可选成员。** 63 个成员名中已分类 51 个，其中 38 个按名忽略（经济 18、解锁与导航 9、展示 11）。`sixStarStageId` 用于导航（RVA `0x4C64E8C`），`sixStarDisplayRewardList` 用于奖励展示（`0x4C650A4`）。加载器按名忽略两者，加入任一成员都照常加载（[tests/stage_cases/stage_load.rs](../tests/stage_cases/stage_load.rs) 的 `ignored_fields_accept_any_value`）。成员齐全但取值不支持的 45 行报 `Refused`：`runes[].difficultyMask` 43 行、`options.maxPlayTime` 和 `optionalRunes` 各 1 行。

其余 12 个可选成员只出现在已因 `stageType`、`difficulty` 或 `levelId` 被拒的 273 行中：sixStarBaseDesc、advancedRuneIdList1、advancedRuneIdList2、canUseCharm、canUseFirework、canUseTech、canUseTrapTool、canUseBattlePerformance、useSpecialSizeMapPreview、battleFinishLoadingPicId、extraCondition、extraInfo。

### 逐项加载条件

以下合并同类字段列出支持条件。除标为可缺省或按名忽略的成员外，必须能按给定类型读取。整数读为 `i32`，浮点从 JSON 数经 `f64` 收窄到有限 `f32`。格坐标为 `row,col`，向量为 `x,y`。表中的“空”不把不同类型的空值混用（`src/read.rs` 的 `Field::int`、`Field::float`；`src/stage/level.rs` 的 `Neutral::check`、`grid`、`vector`）。

| 关卡侧字段 | 通过条件 |
|---|---|
| `stages[<id>]` | 存在，`stageId` 等于键。`levelId` 非空引用，为 `levels` 下的相对路径；小写后对应 `levels/<levelId>.json`，不在忽略大小写的 `levelScenePairs` 中（重定向 RVA `0x2A10AD0` → `0x2BFE1A4`）。 |
| `stageType`、`difficulty`、`diffGroup` | 类型 MAIN、SUB 或 DAILY；难度 NORMAL，组 NONE。 |
| 关卡行限定 | `isStoryOnly`、`isPredefined`、`isHardPredefined`、`isSkillSelectablePredefined`、`isStagePatch` 均为假；`performanceStageFlag=NORMAL_STAGE`，`maxSlot=-1`，`canBattleReplay=true`。 |
| 关卡表其余索引 | `spNormalStageIdFor4StarList`、`actCustomStageDatas`、`stageStartConds` 均不含本 ID；`runeStageGroups` 为空字典。 |
| 脚本表 | `levelScriptDataLevelDict` 不含小写 `levelId` 最后一段；`levelScriptDataEnemyDict` 不含任何敌人引用的 ID 或解析出的预制体键。`levelScriptDataGameModeDict`、`levelScriptDataCharacterDict` 为空字典，`levelScriptDataMiscList` 为空数组。 |

| 关卡文件（`src/stage/level.rs` 的 `options`、`level_rules`、`tile_map`） | 通过条件 |
|---|---|
| `options` | `maxLifePoint` 为整数且 ≥ 1，`moveMultiplier=0.5`，`steeringEnabled=true`。`maxPlayTime` 可缺省或 ≤ 0，`configBlackBoard` 可缺省或为 `null`。 |
| `options` 可缺省的数值和开关 | functionDisableMask、enemyTauntLevelPow、deployCostPostDelta、deployCostPostDeltaMinCost 为 0；isTrainingLevel、isHardTrainingLevel、isPredefinedCardsSelectable、displayRestTime、reachableCheckIgnoreStartTile 为假。 |
| `randomSeed`、`runes` | 种子为非负整数。符文为 `null`、空数组或每项 `difficultyMask` 的第 0 位（NORMAL）均为 0。 |
| 可缺省或为 `null` 的根成员 | 也可为 `[]`：globalBuffs、extraRoutes、enemies、excludeCharIdList、tilesDisallowToLocate。也可为 `{}`：optionalRunes、branches、runtimeData。也可为 `""`：mapId、cameraPlugin。operaConfig 只接受缺省或 `null`。 |
| `predefines`、`hardPredefines` | 可缺省或为 `null`，否则 characterInsts、tokenInsts、characterCards、tokenCards 四个数组均为空。不为空时报数组路径和首个单位的 `inst.characterKey`，如 `predefines.tokenInsts trap_007_ballis`（`main_05-09`）。 |
| `mapData` | `map` 是非空矩形，元素为合法地块下标。width、height 若给出须与矩形相符。blockEdges、tags、effects、layerRects 可缺省、为 `null` 或 `[]`。 |
| `mapData.tiles[]` | `tileKey` 同时通过下述地块表和见证检查；blackboard、effects 为 `null`，playerSideMask 为 0 或缺省，passableMask 为 0 至 3，heightType 为 0（低地）或 1（高地）。 |

| 波次与动作（`src/stage/level.rs` 的 `waves`、`action`、`GameData::story`） | 通过条件 |
|---|---|
| `waves[]` | waves、每波 fragments、每片段 actions 均非空。波的 preDelay、postDelay 均为 0。非末波 `maxTimeWaitingForNextWave < -1e-5`，末波不限值。advancedWaveTag 可缺省或为 `null`。 |
| 片段和动作 | 两级 `preDelay` 均非负。数据中的 `actionType` 只接受 SPAWN（0）、STORY（2）、DISPLAY_ENEMY_INFO（5）；不接受显式 PREVIEW_CURSOR（1）。 |
| 动作可缺省的成员 | hiddenGroup、randomSpawnGroupKey、randomSpawnGroupPackKey、extraMeta、actionId 为 `null`；randomType、refreshType、weight 为 0；managedByScheduler 为真；dontBlockWave、forceBlockWaveInBranch、notCountInTotal、isUnharmfulAndAlwaysCountAsKilled、useExtraRoute、blockFragment 为假。 |
| SPAWN | `count ≥ 1`，`interval ≥ 0`。key 对应 `enemyDbRefs[].id`。routeIndex 指向非空 WALK（0）或 FLY（1）路线，不得是占位（2）。autoDisplayEnemyInfo 为假或缺省；autoPreviewRoute 是布尔量，为真须 `f32(f32(preDelay + fragment.preDelay) - 3) ≥ 0`。 |
| STORY | key 必须命中剧情行，disabled 为假，repeatable 为真。condition 的 minProgress、maxProgress、minPlayerLevel 依次为 0、−1、1；requiredFlags、excludedFlags 为空数组；requiredStages 只有本 stageId 一项，minState 为 0，maxState 为 1。 |

| 路线和敌人（`src/stage/level.rs` 的 `Stage::enemy_refs`、`read_route`、`admit`） | 通过条件 |
|---|---|
| SPAWN 所用 `routes[]` | allowDiagonalMove 为真，visitEveryTileCenter、visitEveryNodeCenter、visitEveryCheckPoint 为假或缺省。spawnOffset 为 (0,0)，spawnRandomRange 两轴均在 [0,0.5]。startPosition、endPosition 和 MOVE 的 position 均在图内。起点在首段表可达，每个 MOVE 目标在下一段表可达。 |
| `checkpoints[]` | 可无检查点。只接受 MOVE（0）和 WAIT_FOR_SECONDS（1）；后者不能是第一项，time 转 `Fp` 后须为正。分别用 position 和 time，另一个只查类型。reachOffset 为 (0,0)，reachDistance 为 0，randomizeReachOffset 为假。 |
| 全部 `enemyDbRefs[]` | 解析出的预制体键两两不同。依次取已定义的 overwrittenData.prefabKey、该 ID 的数据库等级 0 的 prefabKey、ID 自身。未使用的引用仍查键冲突和脚本；其余仅查结构，未用路线也只查结构；占位以外的路线不论是否使用，都留下起点列给干员的初始朝向。 |
| SPAWN 所用引用 | useDb 为真，level 为 0，数据库有该等级。overwrittenData 为 `null` 或 prefabKey、motion、lifePointReduce、notCountInTotal、attributes.moveSpeed 均未定义。覆盖和数据库中的 skills、talentBlackboard、spData 都须为 `null`。 |
| `enemy_database.enemies[]` | key 唯一，读 value 中等级 0 的 enemyData。prefabKey 已定义且等于 ID，lifePointReduce 已定义且为非负整数，levelType 为普通（0）、精英（1）、首领（2）或未定义（算普通；首领的元素上限加 1000，`0x26860A8`），notCountInTotal 为假或未定义，motion 等于该键每次 SPAWN 所用的 motionMode。设 `v=attributes.moveSpeed`，须 `v > 0` 且 `(max(Fp(v), Fp(0.1f)) × Fp(0.5)).as_float() × dt ≤ 0.05`。与覆盖叠加后的两项命中率须为 1，见「命中率」。 |
| 每个 SPAWN 预制体 | `prefab_data/` 中有对应敌人记录，且依次通过下节所有规则。 |

## 预制体数据

**来源与校验。** [prefab_data/](../prefab_data) 由 [tools/prefab-export](../tools/prefab-export/README.md) 从 [docs/evidence/stage/bundles.txt](evidence/stage/bundles.txt) 列出的资源包导出，不是从敌人数据库推算的默认值。清单先列资源版本和安装包中 `libil2cpp.so` 的 SHA-256，再列资源索引和 99 个包的字节数与 SHA-256。需要哪些包由资源索引推出；每个包取自官方安装包 `arknights-hg-2801.apk` 或从测试设备只读拉取的文件，并按设备的 `hot_update_list.json` 核对字节数和 MD5。其中 `anon/*.bin` 标为 `meta:1`（IGNORE_MD5），MD5 只有 4 位占位值，只能核对字节数。不同 `PYTHONHASHSEED` 的两次导出逐字节相同。JSON 只记资源事实，不写准入结论。导出器随仓库提交，安装包和资源包不提交，**只有本仓库不能重新导出**。换资源版本时 `prefab_data/` 和清单同一次提交。清单和 `manifest.json` 的 `resource` 用于追溯，运行时不做版本匹配。

**交叉验证。** 敌人和地块记录自首次导出起逐字节不变，当时由不用导出器代码的两个验证器核对：从 JSON 重建的预制体表（敌人 2,245 行 × 28 列、地块 124 行 × 6 列）SHA-256 为 `980e5576ed07c0871cb6eee1ef10233d777c2b2602d3cf40bf7c49c0c7b0f44d`，与 `ac6ae7b` 提交的表相同；177,202 个对象按包内类型树重新序列化后与原始字节相同，556,709 个引用一致。这两个验证器不提交。全部记录由 `check.py` 检查，它只读 `prefab_data/`，不用导出器代码：核对摘要、文件清单、每个值与类型树和每个引用，并把 92 个动画的烘焙事件与 `.skel` 事件键逐位比较，全部一致。动画器没有任何一行引用的动画不进烘焙（幽灵鲨正面的 `Attack_Down`），不参与比较；4 个敌人没有骨架可比。导出器另解析所读包内未选中的 810 个烘焙和 75 个 `.skel`，`.skel` 须恰好读到末字节。

**文件身份。** `manifest.json` 的 `source` 记录下表其余各文件的 SHA-256；`schema.json`、`unread.json` 和每个记录的 FNV-1a64 也记在 manifest 中。`open` 核对 schema 和记录，不读 `unread.json`。`enemies.txt` 是 18 个可加载关卡的 SPAWN 所用的 23 个敌人预制体键；导出器要求每个键在 `enemy_database.json` 中是敌人 id，且各级已定义的 `prefabKey` 都等于它本身（游戏按 `Enemy/<Entity.id>` 加载烘焙，导出器按预制体键取，23 个键两者一致）。`operators.txt` 是所导出的 20 名干员。

| 文件 | SHA-256 |
|---|---|
| `prefab_data/manifest.json` | `f96835b52c47d7904a10f626dd305c5a260f8fbbaaca667d7c01956ddcd93805` |
| `bundles.txt` | `0d3d96514037ce2cd713e6b3aec970679217beb623127590466a6132a270608e` |
| `enemies.txt` | `e8192e586d6ffb8228e09a9dbdd98ae399d4889c0ec32e91c8c3dc2d32d10b40` |
| `operators.txt` | `ca35b0ca6e90c6a2fd28367fe1ddf3839677f88b0951764ce13bd55271427b66` |
| `requirements.lock.txt` | `15a69f841a4fba21e01a41654dad9beb7d93b6e5a97c6c01419e0269af30bc88` |
| `enemy_database.json`（游戏数据 `levels/enemydata/`） | `bd6f6c1c6dceb4601a3d1e8c4596af4cde4d2f4b46d2c4353e1f7623208e6e50` |
| `character_table.json`（游戏数据 `excel/`） | `b69abc286d207b5c66afbb8f736cd7b90b283efca36fc9f59abcb44560e28773` |
| `skill_table.json`（游戏数据 `excel/`） | `8697371e5a75f3a961b5bc9648a4f27b1eb0381cecbd530aa5a80a5656860169` |
| `uniequip_table.json`（游戏数据 `excel/`） | `64228ec7f0fd0a70bc60e052f2282cd7782ce552d047f6f0ead459bf43289be9` |
| `battle_equip_table.json`（游戏数据 `excel/`） | `8234235bc8d3b603e2b385960fe4f2e134dfb1a74aa8365f6e0d51467a8ed2c9` |

### 数据格式

每次扩充只增加 kind、记录和 manifest 成员，已有记录逐字节不变。Rust 读取方为 [src/stage/prefab.rs](../src/stage/prefab.rs)。各类文件均为 UTF-8、LF、末尾 LF，每行一个元素，紧凑分隔，非 ASCII 不转义。

| 文件 | 内容 |
|---|---|
| `manifest.json` | `format` 为 `arknights-sim-prefab-data 1`；`resource`、`source`；`schema.json` 的 FNV-1a64；各包的 `externals`；`unread.json` 的 FNV-1a64（成员名 `unread`）；`absent`；按 (kind, key) 严格递增的 `prefabs`，每项给 kind、key、bundle 和记录文件的 FNV-1a64。kind 为 enemy、tile、character、skin、skill、module、projectile、bake、spine 之一。`absent` 每行一个被所选记录引用、但所在包不在清单中的资源（cab、pathID、type、bundle、referencedBy）。Rust 只读 format、schema、prefabs，其余按名忽略。 |
| `schema.json` | 375 个类型，每类一行，`tree` 是包内类型树原样。类型键：原生类为类名，脚本为安装包 MonoScript 中的 `命名空间.类名`，其中没有的写 `md4:<32 位十六进制>`。 |
| `enemy/<键>.json`、`tile/<键>.json` | 分别 2,245 个和 124 个，共 177,202 个对象。每行 `[pathID,类型键,值]`：导出器写出的首个是根 GameObject，其后先序列出 GameObject、其 `m_Component` 所指组件、按 `m_Children` 顺序的子树；读取器不依赖行的位置。值按类型树逐位置编码，不带字段名。浮点为 binary32 位型的 8 位小写十六进制，其中 92,794 个为 `80000000`。PPtr 保留为 `[m_FileID,m_PathID]`，`m_FileID` 为 k（≥1）时指该包 `externals` 第 k 项；为 0 时指空引用或包内对象。 |
| `character/<干员>.json`、`skin/<干员>_<皮肤>.json`、`skill/<键>.json`、`module/<键>.json`、`projectile/<键>.json` | 分别 20、20、24、26、18 个，共 2,197 个对象，编码同敌人记录。干员为 `operators.txt` 所列：char_120_hibisc、char_126_shotst、char_143_ghost、char_192_falco、char_201_moeshd、char_209_ardign、char_210_stward、char_211_adnach、char_226_hmau、char_281_popka、char_284_spot、char_289_gyuki、char_363_toddi、char_381_bubble、char_4016_kazema、char_402_tuye、char_464_cement、char_500_noirc、char_501_durin、char_503_rang。技能只导出这些干员在 `character_table` 中的技能，键为 `overridePrefabKey`，空则取 `skill_table` 各级的 `prefabId`（`0x452CCE8`）；模组部件为这些干员的模组在 `battle_equip_table` 中各阶段的非空 `resKey`，涉及 8 名干员。所选的键没有预制体时导出失败。皮肤为 chararts 包中 `dyn/battle/prefabs/skins/character/<干员>/<皮肤>.prefab`，键用 `_` 连接两段，与烘焙资源名一致；同包的立绘、基建预制体不导出。投射物只导出被所选记录中字段名形如 `*ProjectileKey(s)` 的字符串引用的键，并传递到已选投射物自己的引用；导出器另按字符串值与投射物包的键集求交，两种选法结果不同时失败；所选记录为干员、皮肤、技能、模组部件和 `enemies.txt` 的 23 个敌人，共引用 18 个投射物。 |
| `bake/<键>.json` | 43 个：20 名干员默认皮肤和 23 个敌人的 `GameData/BakeMuzzleData` 资源（`BakedSpineData` FlatBuffer，签名 `c02f39`，键为资源名去掉 `character/` 或 `enemy/` 和 `.bytes`，其他目录导出失败）。成员依次为 `asset`（TextAsset 名和 pathID）、`signature`、`faces`（每行 face、md5、skipZeroFrameUpdate）、`events`（每行 `[face,动画名,eventTime[],events[]]`）、`mountPoints`（每行 `[face,动画名,挂点类型,bakedStepInterval,frameCount,trsData[]]`）。字典按键排序，重复键、缺省的字符串、向量或表字段、eventTime 短于 events 时导出失败；缺省的标量取 FlatBuffers 默认值（0 或 false），与游戏自身的解包一致。时间和 trsData 为 binary32 位型。 |
| `spine/<CAB>_<pathID>.json` | 63 个 SkeletonDataAsset：干员正反两面各一个（40 个），敌人 23 个。键为该资源所在序列化文件的 CAB 名和 pathID，记录中 SkeletonAnimation 的 `skeletonDataAsset` 经本包 `externals`（fileID 0 时为本包）即可找到。成员依次为 `skeletonDataAsset`、`skeletonJSON`（`.skel` TextAsset 的名称和 pathID）、`hash`、`version`（均为 3.8.99）、`animations`（按文件顺序每行 `[动画名,时长,[[时间,事件名],…]]`）。时长按 Spine 3.8 `ReadAnimation` 取各时间轴末帧时间的最大值，与文件中的帧时间逐位相同；`skeletonDataModifiers` 非空时导出失败。`AnimationData.speed` 已序列化在皮肤或敌人记录动画器的 `_animations` 中，不重复记录。 |

**未读内容。** `unread.json` 共 2,460 项：100 个 AssetBundle 索引对象、2,269 个不在任何预制体层级中的包内资源、26 个 `.resS` 文件、6 个 `m_Script` 为空的 MonoBehaviour（仍保留在所在记录中）、59 个非战斗容器预制体（`non-battle-container`，立绘和基建，只列根 GameObject，层级经同样的链接检查）。已解成 bake、spine 记录的烘焙 TextAsset、SkeletonDataAsset 和 `.skel` 不列入；未被选中的预制体（投射物、技能和模组部件）由固定的包和选取规则即可确定，也不列入。同一路径在索引中属于两个包时导出失败。`absent` 现在为空，`enemies.txt` 所选敌人引用的 SkeletonDataAsset 都已导出；其他敌人的骨架不在导出范围内（如 `enemy_1032_katar`），装配时照常列出。骨架按引用查找，不按名字：资源名可以与单位键不同（如 `enemy_1043_zomsbr` 的骨架名为 `enemy_1043_zomsabr`）；读取器现在仍按名字对应，名字不同的敌人带阵容时照旧拒绝，由 T8 改正。敌人和地块记录中 807 个 `SerializedState` 字符串按原文保存，是游戏自身带 `$type` 的 JSON，不展开。

**层级。** 读取器只按链接还原层级：根是唯一没有 `m_Father` 的 Transform 所在的 GameObject，节点和组件的顺序取自 `m_Children` 和 `m_Component`。父子、组件与所属对象须互相指向，每行恰好到达一次；重复、成环和孤立的对象报 `Shape` 并给出其位置。指向不存在的对象一律报 `Failure::Reference`，给出字段、下标和目标 ID。敌人和干员记录中的这种错误（含层级链接）只属于该单位，`open` 不失败，对它的每次查询都报出；皮肤、技能、模组、投射物和地块记录没有所属单位，`open` 直接失败。

**加载。** `PrefabData::open(dir)` 读 manifest，解析前先核对 schema 和每个记录的 FNV-1a64；每个文件只解析一次，解出层级后立即准入，只保留记录原文和判定。`enemy_record`、`tile_record` 返回记录文件原文，准入与否都可查。character、skin、skill、projectile 记录同样解出层级并按类型树核对所读字段；module 记录解出一个特性或一个天赋，用到时才报出其中的错误；character 和 skin 另提取干员出生、撤退参数及皮肤的骨架引用。spine 按 pathID 索引 Start 动画。模式引用、普攻配置、动画时长、烘焙事件和挂点的语义错误保留到使用该单位时报告；除 module 外的六类都由 `asset_record(AssetKind, key)` 返回原文。kind 不在上述九种之内报 `Shape`。文件缺失或不可读报 `Read`，JSON 语法错报 `Syntax`；摘要或 format 不符、层级不成立、所读字段不合类型树（如浮点不是 8 位小写十六进制）报 `Shape`；未读字段在 `open` 时只经 FNV-1a64 核对，不按类型树校验；用到组件的一方读完后收尾，见「组件的未读字段」。文件为所涉 manifest、`schema.json` 或记录的路径，均在 `open` 时报出（`src/stage/prefab.rs`；[tests/stage_cases/prefab_data.rs](../tests/stage_cases/prefab_data.rs)）。

**模式引用。** `PrefabData::modes(key)` 按 `_modes` 顺序返回敌人或干员的各模式，每个模式给出 `_combat`、`_attack`、`_attackTrigger` 及触发器的选择器（[src/stage/prefab/modes.rs](../src/stage/prefab/modes.rs)）。身份只看有符号 64 位 pathID，同一 ID 共用一个能力定义，定义含类名和 `_metadata.blackboardPrefix`。`[0,0]` 是空槽。其余解析失败报 `Failure::Reference`，给出记录文件、字段路径、fileID 和 pathID，并区分本地无此对象、外部引用和类型不符（给出期望和实际类型），不找替代组件。当前 2,245 个敌人和 20 名干员的全部模式中没有这三种情况；错误只影响所属单位，`open` 不因此失败。SelectorTrigger 及其子类取自身节点上的选择器（RVA `0x2B49758`），GroupTrigger 只在 `_isOverrideSelector` 时取 `_overrideSelector`（`0x2B45BA8`），其余触发器没有选择器。

**天赋组件。** 同一次解析按层级顺序读出全部 BasicTalent 子类组件：键（`_overwriteTalentKey`，空则取节点名，`0x2A777EC`）、所在模式（位于某模式节点之下，`0x2BD5C44`；否则为根天赋）和接收其攻击参数的模式。只有 Talent 及其子类提供攻击参数，`_attackBlackboardModeIndex` 为负时不限模式，否则只限该下标和 `_extraAttackBlackboardModeIndices`（`0x2A87044`）。收集顺序按 `GetComponentsInChildren` 推断，被调函数没有符号。

**列名与 JSON 字段。** 下节规则表的「列」沿用 P3 表的列名，也是拒绝路径中的列名。根指记录首个 GameObject 及其 Transform；`MoveController` 指根上的 `Torappu.Battle.` 同名脚本，`Enemy` 指根上的单位类，见「单位类」。

| 列 | JSON 来源（`src/stage/prefab.rs` 的 `PrefabObject::kind`、`Objects::node`；`src/stage/admission.rs` 的 `root`、`mount`、`signature`） |
|---|---|
| rootScripts、rootComponents | 根上组件的类型键。前者取 schema 中 class 为 MonoBehaviour 的组件，排序且保留重复；后者取其余组件，去掉 Transform 后排序。 |
| rootActive | 根 GameObject 的 `m_IsActive`。 |
| rootRotation、rootScale | 根 Transform 的 `m_LocalRotation`、`m_LocalScale`。 |
| delayToBorn 至 useSpineLikeHeightUpdate | `Enemy` 中列名加前缀 `_` 的字段；delayToBorn 是浮点，其余为 UInt8。 |
| animator | `Enemy._animator` 所指的本记录组件。空引用不通过，不另找动画器；指向记录外或不存在的对象报引用错误。 |
| mount | 该动画器 `_skeleton` 所指组件所在节点及其父、祖父，`m_Name` 依次为 Spine、FaceSwitcher、Graphic，Graphic 是根的直接子节点；旋转或缩放非单位的节点下方不得有非零平移。 |
| holder | 动画器组件所在节点须是上述 Graphic。 |
| belowHolder | FaceSwitcher、Spine 的 `m_LocalPosition`、`m_LocalRotation`、`m_LocalScale`。 |
| signature | `MoveController` 的 `_steeringFactor`、`_maxSteeringForce`、`_halfBodyWidth`；Graphic 的 `m_LocalPosition` x、y，即 holderPosition；`Enemy` 的 `_height`、`_blockVolume`；`Rigidbody2D` 的 `m_BodyType`、`m_Mass`；`CircleCollider2D` 的 `m_Radius`、`m_IsTrigger`。 |
| components | 记录中全部组件的类型键，去重排序，含 `md4:` 键。 |

**地块要过两道检查。** `tile/<键>.json` 只有一个节点，除 Transform 外恰有一个 `Torappu.Battle.Tile` 组件，其 `_tileKey` 等于所查的键，`_height`、`_locateHeightOffset` 均为 `00000000`，`_forceBoxCollider` 为 0（124 个记录中 36 个）。键还必须在运行时见过：tile_road、tile_floor、tile_wall、tile_forbidden、tile_start、tile_end、tile_flystart、tile_fence、tile_empty。缺记录报 `require a tile prefab`；两项任一失败均报关卡的 `mapData.tiles[].tileKey`；例如 tile_hole 的类是 HoleTile，tile_telin 则缺见证。参考局未用 tile_fence（`src/stage/admission.rs` 的 `tile`）。

### 敌人的 21 项准入规则

`PrefabData::open` 对每个敌人记录逐项检查下表，`admit_enemy` 和 `Stage::load` 按表中顺序报出全部失败项。末列是首个失败项为该规则的记录数，不是各项违规总数（`src/stage/admission.rs` 的 `enemy`）。

| 规则 | 列 | 通过条件 | 首错 |
|---:|---|---|---:|
| 1 | rootScripts | 恰为一个已登记的敌人类（见「单位类」）和 `Torappu.Battle.MoveController` | 278 |
| 2 | rootComponents | 恰为 `CircleCollider2D,Rigidbody2D` | 7 |
| 3 | rootActive | 1 | 7 |
| 4 | rootRotation | x、y、z 为正零或负零，w 为 `3f800000` | 3 |
| 5 | rootScale | 三轴均为 `3f800000` | 0 |
| 6 | delayToBorn | `00000000` | 148 |
| 7 | onlyDelayToBornOnTileStart | 0 | 0 |
| 8 | idleWhenBorn | 0 | 4 |
| 9 | canNotExit | 0 | 42 |
| 10 | useSpecificReachExitAnim | 0 | 9 |
| 11 | alwaysCheckCurrentPoint | 0 | 3 |
| 12 | useSpineLikeHeightUpdate | 0 | 17 |
| 13 | animator | `SingleSpineAnimator` | 54 |
| 14 | mount | `Graphic/FaceSwitcher/Spine` | 11 |
| 15 | holder | `Graphic` | 0 |
| 16 | belowHolder | FaceSwitcher、Spine 的位置三轴为正零或负零，旋转按值为 (0,0,0,1)，缩放为 `3f800000`。P3 表中脚点就是挂点的 68 行也都不符合规则 14 | 1 |
| 17 | signature | 常量组合是 `REPLAYED_SIGNATURES` 中的一项 | 233 |
| 18 | components | 除单位类外，类集合为 `REPLAYED_CLASSES` 的子集 | 1,293 |
| 19 | _sideTypeIndex | 初始战斗阵营为敌方（索引 1） | 0 |
| 20 | _specialBlockCondition、_ignoreBlockMode、_specificBlockMask | 特殊阻挡配置均为默认值：`[0, [], []]`、0、0；类型 0 带残留列表也不通过 | 0 |
| 21 | m_Simulated、m_UseAutoMass、m_LinearDrag、m_GravityScale、m_Interpolate、m_Constraints、CapsuleCollider2D | 被推动时只按速度移动的刚体，见「推动」。依次为 1、0、`00000000`、`00000000`、0、4（锁定旋转）。动力学刚体恰有一个非触发器碰撞体，即 `CAPSULES` 所列三种尺寸之一的纵向胶囊，所在节点相对根无位移、旋转和缩放；运动学刚体没有 | 6 |

**单位类。** 单位根上的脚本按类名选一个实现，登记在 [src/parts/unit/mod.rs](../src/parts/unit/mod.rs) 的 `UNITS`；没有登记的类按规则 1 和 18 拒绝，规则 18 报出类名。公共流程的每一步在 [class.rs](../src/engine/battle/class.rs) 的 `UnitClass` 中有一行：原版的函数、方法名和公共做法。类可以换掉一步，也可以在公共做法前后加自己的；没有写的步骤用它所继承的类的，最后是公共做法。引擎只从这一个入口调用这些步骤。现在登记了三个类：

| 类 | 内容 |
|---|---|
| `Torappu.Battle.Character` | 干员：状态、更新、离场、护盾上限、图形的正反面 |
| `Torappu.Battle.Enemy` | 敌人：状态、更新、离场、等级带来的元素上限、身体朝向 |
| `Torappu.Battle.PropLikeEnemy` | 继承敌人，只换“写入修正”（2BB6AF8）：受到的伤害不论大小都扣 1 点生命，实际变化记 −1；治疗不起作用。`_acceptSpecificDamageType` 为真时只认 `_acceptDamageType` 和真实伤害，别的修正（治疗也算）写入失败；`_hasSp` 为假时技力修正写入失败；`_onlyAffectSpecificModeIndex` 为真时只在 `_specificModeIndex` 模式下如此，别的模式同普通敌人。`_basicEffects` 只是特效 |

39 个 `PropLikeEnemy` 预制体现在都因别的规则被拒绝，没有一个准入。

按 schema 字段名读取敌人类的 `_sideTypeIndex`，整数索引 0、1、2 分别表示友方、敌方、中立。缺字段、类型错误或索引越界在导入时报 `Shape`；友方和中立可解析，但不准入。规则 20 的三个字段同样按名读取，缺失或类型错误报 `Shape`；不模拟其阻挡条件。

缺记录报 `Refused`，文件为 `<dir>/manifest.json`，路径 `enemy <prefabKey>`，规则为 `SPAWN requires an enemy prefab`。其余拒绝报 `Failure::Admission { file, path, rule, text }`：文件为 `<dir>/enemy/<prefabKey>.json`，`rule` 是上表的规则号，`text` 取自 `stage::ADMISSION_RULES`；规则 1–16 在路径后追加列名，17 追加 `signature`，18 按 ASCII 次序对每个未见的类各报一条，追加 `components <类>`，19 追加 `_sideTypeIndex`，20、21 追加上表所列字段中首个不符的字段名（`src/stage/admission.rs` 的 `ADMISSION_RULES`；`src/stage/prefab.rs` 的 `PrefabData::enemy`）。

**两个常量取自实际出怪，不是预制体键白名单。** `src/stage/admission.rs` 的 `signature`、`enemy` 使用它们；[tests/stage_cases/stage_replay.rs](../tests/stage_cases/stage_replay.rs) 的 `admitted_signatures_and_components_are_witnessed_by_native_spawns` 从提交参考的 `spawn` 取键，核对准入和见证。扩大常量集合要有新参考局，在同次改动更新测试。`REPLAYED_SIGNATURES` 的共同列为 halfBodyWidth `3e4ccccd`、blockVolume 1、mass `3f800000`、collider `CircleCollider2D:3dcccccd:1`。其余列如下。

| steeringFactor | maxSteeringForce | holderPosition | height | bodyType | 准入数 |
|---|---|---|---|---:|---:|
| `41000000` | `41200000` | `00000000,be4ccccd` | `00000000` | 0 | 99 |
| `41000000` | `41200000` | `00000000,be4e6450` | `00000000` | 0 | 22 |
| `41000000` | `41200000` | `3c23d70a,be4ccccd` | `00000000` | 0 | 3 |
| `41a00000` | `42c80000` | `00000000,00000000` | `3f99999a` | 1 | 5 |

`REPLAYED_CLASSES` 按命名空间列出：

| 前缀 | 名称 |
|---|---|
| 无 | CapsuleCollider2D、CircleCollider2D、MeshFilter、MeshRenderer、Rigidbody2D、SpriteRenderer、Transform |
| `Spine.Unity.` | BoneFollower、SkeletonAnimation |
| `Torappu.Battle.Abilities.` | EmptyAnimatedAbility、MeleeAttack、NoPreOneshotAnimation、RangedAttack、UberEffectEmitter |
| `Torappu.Battle.` | AdvancedSelector、CircleRange、Enemy、FaceSwitcher、MoveController、SelectorTrigger、ShadowController、SingleSpineAnimator、UnitMode |

**零的符号。** 实测 4 个键的 13 个根旋转样本、9 个 FaceSwitcher 局部 x 样本与 P3 表只差零的符号。规则 4、16 按值比较，不把这些符号当作运行时输入。通过准入后，移动只使用 steeringFactor、maxSteeringForce、halfBodyWidth 和 holderPosition。

## 从开局到终局

**回放覆盖的机制**是上述条件下的加载、SPFA 路线表、调度队列与原生排序、等待、Map 抖动出怪、BORN → MOVE、WALK 和 FLY 路线上的转向与避障、四位小数舍入和物理回写、新取与复用时的脚点、MOVE 和 WAIT_FOR_SECONDS 检查点、无检查点路线、出口与生命、失败、延迟回收、波次放行、多波衔接、最终轮询与胜利。移动只涉及参考局实际生成的预制体。下文区分记录能比的结果、从指令得出的规则和从样本拟合的计算。

### 地图和路线

| 规则 | 依据与测试 |
|---|---|
| 地图左下为原点，格 `(row,col)` 读 `tiles[map[H-1-row][col]]`。格心为 `(col,row)`，不加半格。`GridPosition::from_vector_position` 先 y 后 x，提升到 `f64` 后就近取整，中点取偶。 | RVA `0x44374E4`、`0x4155BE8`、`0x4155E14`；[tests/numeric.rs](../tests/numeric.rs)。 |
| `passableMask` 的位 0 管 WALK，位 1 管 FLY。按终点和各 MOVE 点反向建表。从可通行的目标出发，FIFO 依次看上、右、下、左，查邻格能否反向走回。未访问或新距离严格更短才改写；同距保留先到者。按行、列递增原地平滑 next，不重算 distance。 | RVA `0x297F748`、`0x297F09C`、`0x297F220`、`0x297F2D0`、`0x297F3A4`。 |
| `Stage::route_node` 查询 `RouteMap::Target` 或 `Checkpoint(i)`。路线下标越界、未被 SPAWN 使用、占位路线、WAIT、检查点下标越界或位置在图外都返回 `None`。已有表内的无效格仍返回节点，distance 为 −1；终点为 0，两者都没有 next。 | [src/stage/route.rs](../src/stage/route.rs) 的 `Stage::route_node`。 |

### 调度和出怪

1. `StartGame` 在 F0 同步启动调度协程，进入第 0 波并让出，首次恢复在 F1 阶段 7。调度等待用 [P2 协程](COROUTINES.md)：`N(t) = max(1, roundTiesEven(f32(t / dt)))`，所以波次前后各等零秒也各用一次恢复（RVA `0x2A31050`、`0x26F9928`）。
2. 每片段单独建队列。令 `b = action.preDelay + fragment.preDelay`，片段延迟不另等。SPAWN 先按 `b + interval × i` 展开，i 从 0 开始；若自动预览，再追加 `b - 3` 和 `(b - 3) + 0.3` 两项类型 1。STORY 和敌情展示各只在 b 加一项。各步用 `f32`。原生快排只比偏移，闭区间取偏左中点作枢轴，等值也交换，不是稳定排序（RVA `0x2A31558`、`0x2A3BF28`、`0x682693C`）。
3. 前一偏移初始为 0，仅正差值等待 `N(差值)`；每个分派项还占一次恢复。**每个实际分派的队列项先记一条 `action`**，下标是排序后的位置。预览分配 UID 并在同一次恢复中回收，`TickEvent` 中没有预览对象；出怪另取 UID 并依次记 `foot`、`spawn`（RVA `0x2A39768`）。
4. Map 独用 `LegacyRandom(level.randomSeed)`，不是战斗种子。按出怪顺序先 x 后 y 在各轴 `[-r,r]` 取偏移，即使范围为零也抽两次。格心加抖动后存为位置 p；游标定位点 `L = pos + (-抖动)`，不是脚点（RVA `0x2965E18`、`0x29829DC`、`0x2B866CC`）。
5. `_DoSpawn` 先加出怪计数，再创建敌人，依次加入波次和最终名单，**两次追加都完成、让出前**才记 `spawn`。原生 `spawnOut` 还没追加；参考取紧随其后的同局同帧同阶段 `_DoSpawn iterOut`（状态 0 → 2，返回 1，WaitForFixedUpdate）。提取器要求九槽差为 `(1,1,0,0,0,0,0,0,0)`，只用来校验，绝不用差值补算（RVA `0x2A3C948–0x2A3CC44`）。

### 回收计数和脚点

| 证据等级 | 规则 |
|---|---|
| 指令证明 | 原生池后进先出（RVA `0x49FD008`、`0x49FC54C`）。回收时先查确定性开关，再舍入图形挂点局部位置（`0x2BD2878–0x2BD28E0`）。回收过的对象在未回收过的对象上方，所以只需计数。 |
| 初值实测 | 加载时每个模板有一个临时实例回池。`Game` 给每个模板的计数置 1。计数不含 UID 或 InstanceId，关卡创建的对象不复用实例槽。 |
| 计数规则 | 出怪前若大于 0 就复用并减 1，否则取未回收过的实例。阶段 7 记 `recycle` 时加 1，不在漏怪时加；参考局区分不了这两个加一时点，只有静态场景 P1 能检出。 |
| 地图往返拟合 | 挂点 d 取预制体中 Graphic 的原始 holderPosition（`m_LocalPosition` x、y），复用时两轴先 `round4`。令地图锚点 `o=((1-W)/2,(1-H)/2)`。从已存出生位置 p 算脚点偏移，每轴严格为 `f32(f32(f32(f32(p+d)+o)-o)-p)`。不能把加减约掉。复用与未复用的脚点样本均符合。 |
| 位型实测 | `main_04-02` 的 demon 可用 `foot` 行比较复用与未复用时的脚点位型。复用分支本身不入轨迹。 |

### 移动和更新时点

- **出生。** 阶段 7 出生，下一帧阶段 3 的 BORN 计时归零，切到 MOVE，但不在这次更新执行 MOVE 移动。无检查点路线使用稳定寻路分支，初始下一格由定位点所在格查表（RVA `0x2B91360`、`0x2975B48`）。
- **转向。** `s = (max(Fp(moveSpeed), Fp(0.1f)) × Fp(0.5)).as_float()`。将期望速度与旧速度之差乘转向系数，加上避障力并限制合力；`v = v旧 + F × dt`，限速后位移为 `v × dt`。避障在第 1、4、7……次调用重算，使用 L 和 `pos + 脚点偏移`。各步按 `f32` 运算，不融合乘加，不是每帧直接走 `s × dt`（RVA `0x29D3C70`、`0x29D4180`、`0x29D4398`）。
- **存储和回写。** `engine::round4` 在 `f64` 中乘 10,000，就近取整、中点取偶，再除 10,000 转回 `f32`；绝对值不小于 `1e16` 或 NaN 时原样返回。阶段 3 位置存储逐轴舍入。阶段 6 物理回调后，对尚未回收的敌人逐轴写回 `f32(f32(pos+o)-o)`，**不再舍入**，下次 MOVE 从这个值开始。被推动的敌人在回写前先按速度移动并再舍入一次，见「推动」。回写是拟合，未直接比阶段 6 的位置（RVA `0x2BFCCD0` → `0x9227424`）。
- **检查点。** 状态更新后再更新游标。MOVE 以 L 到目标格心距离不超过 0.05 为到达；无效格分支见 SB4。WAIT_FOR_SECONDS 在开始时取 `Fp(time)`，逐次减 `delta_play_time_fp()` 并以 0 为下限。等待给零方向，速度仍可衰减，位置不一定不变。它和调度器的固定秒数等待不同（RVA `0x29781CC`、`0x2978EAC`、`0x2978F4C`、`0x297C4A4`）。

### 出口、生命和终局

**出口在本次移动之后。** 阶段 3 的同一次 `Enemy.OnTick` 内先移动、再更新增益和能力，然后仍存活的才更新游标并检查出口（2B8D5D8、2B8D6D0）；在自己的更新中因增益死亡的敌人游标不动。L 必须落在终点格且到格心距离平方 ≤ `0.05f²`。支持集的 visitEveryCheckPoint 为假，指令不要求游标已走完；但参考局的出口样本都已走完。样本中的出口均为 `tile_end`，但这不是扣命条件。默认模式的有害离场路径没有按地块键判断是否扣命（RVA `0x2B8D17C–0x2B8D1B0`、`0x2D93140`），不能从样本推出任意地块的行为。满足退出条件则进入 REACH_EXIT，`FinishMe(1)` 停止状态机（RVA `0x2B8D6D0–0x2B8D790`、`0x2975ACC`、`0x2982CAC–0x2982DBC`、`0x99EBEA4`）。状态和冷却先更新，因此 ATTACK、COMBAT 中离场时，先以原因 1 结束施放，再由 2 或 3 到 7，然后解除阻挡（`0x2B92DB4`、`0x2B95448`、`0x2B93BA8`）；STUN 拒绝状态 7，由 FinishMe 强制停机，直接由 4 到 −1（`0x2B95848–88`、`0x27BE424`、`0x462C6D0`）。未走完的阻挡位移就地终止（`0x2B89CD4–D1C`）。这三种离场只有静态依据和场景测试，采集中只有从 MOVE 离场的样本。

**战斗中漏怪按该敌人的 lifePointReduce 扣生命，最低为 0。** 先移出波次名单、增加完成数，再扣生命。扣量为 0 也照常结算，不改变波次等待和总数统计，也不能据此推断死亡惩罚。非 1 扣量只有静态依据（RVA `0x2D93128–0x2D9316C`、`0x26CDD00–0x26CDD60`）和场景测试，尚无原生参考。加载器保证初始生命至少 1、敌人 lifePointReduce 未覆盖、isUnharmfulAndAlwaysCountAsKilled 为假、没有全局增益或含 NORMAL 位的符文。扣量作为以该敌人为来源的修正，游戏模式和来源的增益可以改它或取消它；先扣临时生命，再扣普通生命（`0x26CEF0C`、`0x26ED41C`–`0x26ED9B8`）。`alwaysWinWhenFinish` 不建模，按假处理；已知置位路径 CAMPAIGN、主线 15 的类型 9 动作和 Act7Fun 活动模式都被加载条件排除。参考局未见败北改判（RVA `0x2A361CC`、`0x2D93140`、`0x26D31C4`；[docs/BATTLE_FINISH.md](BATTLE_FINISH.md)）。

**失败发生在致命敌人自己的阶段 3 更新内。** 生命写为 0，默认模式同步执行 `FinishGame(LOSE) → _DoFinishGame`。记录依次为 `finish_game`、该敌人的 `finish` 和 `tick`。**当帧继续跑完**：后面的敌人照常移动，物理回写、阶段 7 和晚更新照常执行。只停调度器宿主，不停池的回收等待。同帧再漏怪和回收到期的后果只有静态依据，见 SB9、SB12。终局帧后不再推进（RVA `0x26CDD20`、`0x2D93088`、`0x26D345C`、`0x2A42568`）。

**离场不等于回收。** 设漏怪帧为 L₀。延迟 1.0 秒来自代码（带阵容时，`_useSpecificDeadAnim` 为 1 的敌人死亡后改用自己的 `Die` 片段时长，2B930EC–104；没有导出它的骨骼就拒绝加载），L₀ 阶段 7 就能首次恢复。若战斗继续，L₀+1 至 L₀+29 仍更新，先舍入位置，再沿出口方向用原转向控制器和已有速度移动。方向依次判左、右、下、上边界，内部出口见 SB10。L₀+29 阶段 7 回收、注销，才移出最终名单（RVA `0x2B8F42C`、`0x2B87378`、`0x2982B1C`、`0x2B8DB64`、`0x2A36EF0`）。

**波次放行和胜利看不同名单。** 设 T 为本波末项分派帧，B 为最后一个波次成员移除帧。片段首次轮询在 T+2，波次放行为 `W = max(T+3, B)`。放行只清波次名单；零后延迟结束才加波数，有下一波则在 W+1 开始。末波经 `FinalSchedule` 和最终等待，首次最终轮询 `P₀ = W+3`。调度器先于回收协程登记，同在阶段 7 时先轮询后回收。末次回收在 R，则胜利帧为 `max(P₀, R+1)`。可按帧对照 `recycle` 和 `finish_game`（RVA `0x2A3AFCC`、`0x2A35E48`、`0x2A3AA38`）。

## 静态规格与未建模项

**以下分支只按静态规格实现，原生参考都没有走到。** 场景测试固定的是模型预期，不是客户端验证。SB1–SB6 和 SB10 连场景测试也没有（[tests/stage_cases/stage_replay.rs](../tests/stage_cases/stage_replay.rs) 的 `sb9_second_leak_after_defeat_counts_but_cannot_reduce_life`、`defeat_does_not_cancel_an_earlier_recycle_due_that_frame`）。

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
| SB10 | 内部出口方向为零，不再向外移动。参考局内无此例。 | 无 |
| SB11 | 同一预制体同帧出怪与回收，出怪先用回收前的计数。 | P1，F746 |
| SB12 | 致命帧阶段 7 到期的回收仍执行，`recycle` 记在 `finish_game` 后面。 | 致命帧回收，F641 |

**哪些变化靠参考局查不出。** 录到的致命帧没有第二次漏怪、到期的回收或到期的调度步骤。败北帧的 `FinishGame` 之后未见到期输入。`57-refs` 第 1 局此时仍更新干员 316（F3163，seq 691155，状态 2 不变），但轨迹不记这次状态检查。生命转换的 `isPlaying` 检查（X5）只有 SB9 场景能查出被删；终局停止调度器（X6）由 SB9 和 SB12 两个场景检查；保留池宿主（X7）只有 SB12 场景检查。三者都是静态场景固定到模型，没有录像走到这些区分点。把池计数加一提前到漏怪也只有 P1 能检出。跳过致命帧后半段可由 `main_00-05` 和带阵容的 `main_04-02` 的记录检出，不能靠 `main_00-04` 的记录检出，因为该局致命敌人最后更新。

出口、稳定寻路（STABLY）和转向力上限都没有恰好相等的判别样本；本版准入关卡的 WAIT 时间都是整秒，参考局区分不了定点和浮点倒计时。不能把指令中的比较边界或计时表示说成由录像证明。

**不比对、不建模的范围。** 不额外还原逐对象派发顺序和预览游标对象行为；除枪口和受击挂点、左右和正反朝向、转身以及部署高度外，不算图形朝向、高度、当前地块、移动距离记账、`blackboard.isHanging`、`m_lastMoveDirVec`、`pdir`、完整骨骼动画、池内对象身份和预加载量。`nextTurn` 只用于敌人朝向。不算波次和片段起始时刻。技能只限「技能准入」接受的两类，增益只限「增益」所列的属性和标志。天赋只限「天赋」所列的类和模板，`randomImp` 只有闪避一个消费者。不模拟任意触发器碰撞和投射物特效、召唤物、`randomTrivial` 的消费者、战斗事件、终局帧之后、Manual 外的驱动和头部约定之外的开关取值。轨迹也不直接记录预览更新、阶段 6 位置、最终轮询、下一格、避障缓存或等待计时器。

## 运行入口、面板和卡牌

**输入投影。** 提取器取 manifest 中被至少一条日志操作引用的成员，保持原阵容顺序；未操作的卡不写头，也不写卡牌行。若其状态在 StartGame 后改变则提取失败。未操作任何卡的对局因此为空阵容。原始信赖点由 queue 的 troop 取，时间来自 manifest 的 word，不能用记录末尾的已执行列表替代。预加载临时单位不投影，已有的开局计数器包含加载时消耗的 UID。

**运行准入。** [squad.rs](../src/stage/squad.rs) 在关卡准入之外核对最多 12 张不同卡、职业分支（centurion、charger、corecaster、dollkeeper、duelist、fastshot、fearless、guardian、physician、protector、siegesniper）、阶段、等级、潜能（0 至 `maxPotentialLevel`）、模组、已解锁的天赋（见「天赋」；干员和模组的候选合为一份）、默认皮肤和正反两面的本地骨架与 Start 动画。只接受非负的时间戳（同一时刻的几条按 `ReplayController` 的 `LegacySort` 排，270B604）、地图内坐标、方向 0–3、与位置类型相符的可部署地块。操作码为 SPAWN（0）、WITHDRAW（1）和 SKILL（2），见「时序」和「技能」；只有带手动技能的成员接受 SKILL（自动技能在客户端每次都被拒，2A541AC），被动技能的成员本身就不能加载，见「技能准入」。`skill_level` 是主技能等级与专精等级之和（`0x4238150`），须在 1 至该技能的等级数之间；`skill` 为 −1 时须为 0。所选技能须已解锁：等级不超过 7 时看 `unlockCond`，超过时看 `levelUpCostCond` 中对应的一项，该表为空仍看前者（`0x4429974`）；阶段和等级按先后顺序比较（`0x44289D4`）。未解锁时客户端转换阵容即抛出异常（`0x2BD89CC`、`0x2BD9C40`），这里按 `skill` 拒绝。

**参数来源。** [parameters.rs](../src/stage/parameters.rs) 读取技能等级行、天赋和特性候选、敌人天赋与技能参数，每张黑板各带来源。规则均取自指令：

| 对象 | 规则 |
|---|---|
| 技能 | 取 `levels[skill_level - 1]`（`0x452CC1C`）。客户端把过大的等级截到末档，这里拒绝。`rangeId` 为 `null` 或空时沿用干员范围。 |
| 天赋、特性 | 每项按（阶段，等级，潜能）降序取首个已解锁的候选（`0x4428AB4`、`0x4642704`），与表内顺序无关。客户端排序不稳定，条件相同则拒绝。`validModeIndices` 非 `null` 则拒绝。 |
| 潜能 | 前 `potential` 项依次相加（`0x3B35428`）。只接受最大生命、攻击、防御、法抗、费用、阻挡数、攻速和再部署时间的 ADDITION，没有标志，不取黑板值；其他情形按路径拒绝。CUSTOM（1）本身不加属性，只供 `requiredPotentialRank` 比较。 |
| 模组 | 见下文「模组」。 |
| 敌人 | 从等级 0 起依次叠加到所求等级，再叠加关卡 `overwrittenData`（`0x442F718`、`0x442FA2C`）。`talentBlackboard`、`skills` 没有 `m_defined`，空值沿用前一层。黑板按原键删除后追加（`0x4430784`）；同键技能用后者的字段，两张非空黑板合并，移到末尾（`0x4430BD8`）。 |
| 黑板 | [blackboard.rs](../src/engine/blackboard.rs)。`valueStr` 为空即数值。查找和 `assign` 不分大小写，`assign` 就地替换并采用新键（`0x4350C4C`）。取前缀区分大小写，去掉前缀后键转小写（`0x4352CAC`、`0x4350E5C`）。`attack@` 投影是派生视图，原黑板不变。 |

空键和非可打印 ASCII 键均拒绝。仅大小写不同的重复键按原次序保留，查找取第一个（`0x4350038`、`0x4350C48`）。

**模组。** `Member.module` 为 `None` 或 `Module { id, level }`，`id` 是 `uniEquipId`，`level` 从 1 计。

| 输入 | 客户端 | 这里 |
|---|---|---|
| 其他干员的模组、未达 `unlockEvolvePhase` 和 `unlockLevel` | 阵容转换不拒绝：前者照用，后者给属性并记错误日志（`0x2BD83AC`、`0x2BD8920`、`0x2BD8CB0`）。但玩家没有该模组时，自动回放在开局前即被拒（`0x4635A28`），所以这类阵容不会出现 | 按 `module.id` 拒绝 |
| 表中没有的 id 或等级 | 玩家不可能拥有，自动回放同样被拒（`0x4635A28`） | 按 `module.id` 或 `module.level` 拒绝 |
| 证章（`uniequip_001_*`），`battle_equip_table` 中没有等级 | 不给任何东西（`0x2FD8D88`） | 等级须为 1，同样不给任何东西 |
| 衍生物部件，`validInGameTag` 或 `validInMapTag` 非空的部件 | 战斗没有相应模式或标签时跳过（`0x2BD9318`–`0x2BD9420`） | 跳过，准入关卡没有这些模式和标签 |
| `resKey` 非空的部件 | 另行加载预制体 | `target` 为 TRAIT 时见「特性」，为 TALENT 时见「天赋部件」，其他按 `resKey` 的路径拒绝；这两种部件没有 `resKey` 或没有已解锁的候选也拒绝 |

`attributeBlackboard` 的键与潜能的八项属性对应，其他键拒绝。TALENT_DATA_ONLY 部件选出的候选替换 `prefabKey` 相同的自身天赋，没有相同的则只追加，都排在自身天赋之后（`0x2BD96D8`–`0x2BD9720`、`0x2FDAB48`）。TRAIT 和 TRAIT_DATA_ONLY 部件选出的候选替换特性，后一个部件优先（`0x2BD95B0`、`0x2FDA514`）。启用的候选合为一张表，只有来源区分出自干员（`Source::Talent`、`Source::Trait`）还是模组（`Source::Module`）。以上规则来自指令和构造数据的测试；带模组的干员有四局设备记录，都整局比对：94-p56c 第 1、2 局和 95-p56d 第 5 局的幽灵鲨，模组依次为 1、3、2 级；94-p56c 第 3 局的缠丸，模组 1 级。

**天赋部件。** TALENT 部件按 `resKey` 从 `module/<键>.json` 取一个天赋，加在干员自己的天赋之前（`0x2FDBF7C`、`0x2BD0520`；94-p56c 第 1 局 seq 1050651–1050658）。检查与干员自己的天赋相同，另要求：至多一个；`_defaultModeIndex` 为负；有数据的候选，且其 `prefabKey` 与组件的键相同；键与干员已有的天赋都不同，否则原生以它代替那个天赋（`0x2FDBE6C`）；黑板没有 `attack@` 条目。不符合的按 `<模组>.phases[i].parts[j].resKey <键> <字段>` 拒绝。

导出的 26 个部件中，幽灵鲨的 5 个、缠丸的 3 个、`shotst_equip_1_*_p1` 和 `cement_equip_1_*_p1` 可以执行，其余 12 个由 [traits.rs](../tests/stage_cases/traits.rs) 固定首个原因：

| 部件 | 原因 |
|---|---|
| `bubble_equip_1_1_p1`、`bubble_equip_1_2_p1`、`bubble_equip_1_3_p1` | 能力类 ToggleablePassiveBuffAbility |
| `hmau_equip_1_1_p1`、`hmau_equip_1_2_p1`、`hmau_equip_1_3_p1` | 模板 `damage_resistance[IncludePure]` 的 `ON_TAKE_DAMAGE[0].$type`（受击时的 DamageScale） |
| `toddi_equip_1_1_p1`、`toddi_equip_1_2_p1`、`toddi_equip_1_3_p1` | 模板 `toddi_e_002[atk]` 的 `ON_CALCULATE_DAMAGE[0].$type` |
| `tuye_equip_1_1_p1`、`tuye_equip_1_2_p1`、`tuye_equip_1_3_p1` | 模板 `heal_scale_up[hpratio][LE]` 的 `ON_OUTPUT_MODIFIER[0].$type`（IsHeal） |

**单位装配。** `GameData::assemble`（[assembly.rs](../src/stage/assembly.rs)）是唯一入口，接受阵容成员、敌人键加等级，或关卡中的敌人引用，返回参数、按序的模式、启用的天赋组件和 `unresolved`。每个参数带来源；`unresolved` 列出缺失的资源、不支持的设置和没有接收者的参数，各带位置，非空即装配不完整。单位或其默认皮肤引用的 SkeletonDataAsset 没有记录时，按引用它的 SkeletonAnimation 组件逐个列出；单位没有烘焙记录时列出 `BakeMuzzleData`。各模式的 `unsupported` 给出全部不能执行的组件和缺少的资源，只看组件和资源时，它为空与否同带阵容的运行是否准入该模式一致；无阵容的运行要求较少，可以加载其中一部分。`unsupported` 只涉及组件和资源，成员的潜能、已解锁天赋和槽位黑板，以及敌人的攻击时间和 `rangeRadius` 由 `Run::load` 判断，因此它为空时仍可能被拒绝。敌人的预制体键取最后定义的 `prefabKey`，未定义时为敌人 id。敌人技能的黑板交给同键 EnemySkill 组件的能力（`0x27AB648`），该组件不解析，逐个列入 `unresolved`。敌人 `talentBlackboard` 的条目若没有以任何天赋组件的键加点开头（不分大小写），也列入 `unresolved`。没有 `prefabKey` 的特性，其黑板经根天赋的 `ProcessTraitBlackboard` 改写后只交给 `_traitAbility`（`0x2B6D520`）；该引用为空则无接收者，不为空则列在 `abilities` 中。

| 步骤 | 规则 |
|---|---|
| 启用天赋 | 每个组件的能力按自身 `blackboardPrefix` 收到该键黑板的子集（`0x2689814`）。干员：键等于已选候选的 `prefabKey`，且 `_checkValidBySkillIndex` 为空或含技能下标（`0x2B6D19C`、`0x2A78734`）；有 `prefabKey` 的特性按天赋处理（`0x2B6C2C8`）。敌人：每个组件取 `<键>.` 前缀的条目，前缀不分大小写（`0x2B8BB24`、`0x43530B8`、`0x4353410`），没有条目也启用；`enemy_talent_disabled` 为真则停用。 |
| 模式黑板 | 依次合并根天赋和本模式天赋的 `attack@` 条目，后者覆盖同名键（`0x2B676E0`、`0x2B8C164`、`0x2A78964`）；干员最后合并技能的 `attack@` 条目：技能预制体的 `_attackBlackboardModeIndex` 为负时不限模式，否则只限该下标和 `_extraAttackBlackboardModeIndices`（`0x2A57D78`）。`_writeDurationToAttackBlackboard` 为真时，技能黑板的 `duration` 先写成 `attack@duration`：条件是转为 FP 后大于 0，且没有不分大小写的同名键（`0x2A51934`–`0x2A51A30`）。 |
| 技能黑板 | 等级行的 `duration` 不小于 −1e-5 时写入同名键，覆盖原值；否则保留表中条目（`0x452C530`、`0x99EA770`）。 |
| 槽位黑板 | `_combat`、`_attack` 收到同一张模式黑板（`0x2BCA558`），各按能力的 `blackboardPrefix` 取子集，前缀为空则全取，没有黑板等于空黑板（`0x2689814`）。`_generalAbilities` 也收到这张模式黑板（`0x2BCAADC`）。 |
| 模式范围 | 技能预制体的 `_rangeIdModeIndex` 或 `_extraRangeIdModeIndices` 列出的模式改用技能等级的 `rangeId`，不论技能是否开启；负下标不指任何模式。前提是 `rangeId` 不为空，且 `_rangeIdUsageType` 含 ATTACK_OR_COMBAT（2）（`0x2B61D00`、`0x2A53FA4`、`0x2BCA6F4`）。技能没有给出范围时，用第一个直属该模式、`talent_override_rangeid_flag` 大于 0 的天赋的 `rangeId`（`0x2A7888C`、`0x2A78B54`）；模式之外的天赋不改任何模式的范围。各模式的结果在 `range_id`，空即沿用干员范围。 |
| 技能 | `skill` 是所选技能的 `SkillConfig`，不能执行时为空，`unresolved` 给出原因，见「技能准入」。 |

运行入口对干员使用同一装配：`unresolved` 非空或模式 0 的槽位有任何参数都拒绝，槽位的参数报出单位、模式、槽位、键和来源。其他模式的槽位只可以有 `_attack` 的 `atk_scale`：能力的类名以 Attack 结尾、不为其他模式共用，值不为负；它乘该攻击的倍率（`_atkScaleKey`，没有该键为 1，`0x3018DAC`–`F0C`、`0x2BF7F8C`）。有别的参数时，只有该模式不能执行，见「模式切换」。每个模式的触发器用自己的范围搜索；几个模式共用一个触发器时，都用最后初始化的那个模式的范围（2BCA558）。敌人由关卡准入要求 `talentBlackboard` 和 `skills` 为 `null`，槽位必为空黑板。

**天赋。** [talent.rs](../src/stage/talent.rs) 在加载时把每个启用的天赋变成不可变的内容：默认模式、所在的模式、一列自身增益、一个光环，以及治疗附带的增益；[prefab/talent.rs](../src/stage/prefab/talent.rs) 检查组件。运行时只有单位的增益，加上模式天赋已给出的增益的 ID（`Character::granted`）。未达到解锁条件的天赋不在原生的天赋表中（`0x2B6C2C8`），因此不挂增益，也不改默认模式；它的组件不受检查。

- *准入。* 天赋须为 Talent，同一对象（及其下级）上除特效外只有一个能力及其部件：PassiveBuffAbility；PassiveAttachmentAbility 及其 TargetValidator，须在模式之外；AuraAbility 及其范围、刚体和 TargetValidator，须在模式之下；GlobalAuraAbility 及其 FilterGroupTagTargetValidator，须在模式之外；或 ActiveBuffAbility，须在模式之外，等节点来施放，见「共用能力的施放」。除 AuraAbility 外，候选的 `rangeId` 须为空，或带有给模式用的 `talent_override_rangeid_flag`（见「模式范围」）。增益逐项检查：`lifeTimeType` 为 2（无限；模式之下的天赋见下），一层，`priority` 不小于 −1，没有触发次数、间隔和数据库引用，`durationKey` 为空或 `duration`（两者相同，`0x2743928`）。`stripBlackboardParamsWithBuffKey` 为真时只收到以其键为前缀的条目；只有时长例外，这些条目中没有 `duration` 时取整个黑板的（`0x273FC58`–`0x273FE7C`）。增益自带的黑板最后并入，覆盖来源的同名条目（`0x273F7D0`–`0x273F7D8`）；与 `stripBlackboardParamsWithBuffKey` 同用时也一样（`0x273FC54`）；键须互不相同。增益的标志须已有读取者，见「标志的准入」；模式之下的天赋在切换当中增减，不能修改攻速和基础攻击时间（等 T8）；它的增益也可以有时限（`lifeTimeType` 为 1，时长取黑板的 `duration`，没有就拒绝），从加上之后的第一次更新起倒数，20 秒即 601 次（100-p57-k，seq 93763 至 166494），先到期或先离开模式都会收回修改。PassiveAttachmentAbility 的 `_additiveActiveBuffs` 另须有时限（`lifeTimeType` 为 1，时长取黑板的 `duration`，没有就拒绝：原生先放入治疗能力自己的黑板，技能的黑板有自己的 `duration`，普通治疗的没有，两者时长因此不同，`0x268CBD8`、`0x273F790`、`0x273FCAC`）、`disableOverride` 为 0、不修改攻速和基础攻击时间（等 T8）。两种校验器都须接受地面和空中的友方：附带增益的取全部类别、不开高级选项；光环的只取干员，开高级选项（`enableAdvancedOptions` 1，否则不看任何标志，`0x2B255AC`）而各项过滤都关闭，`ignoreAllyTargetFree` 为 0（为 1 时不看 `AllyTargetFree`，`0x2B25728`）。不支持的类、字段、模板或节点按 `<干员>.talents[i].candidates[j] <字段>` 拒绝，报出第一个；例如 `char_226_hmau` 的模板 `hmau_t_1`。
- *模板。* 行为来自 `battle/buff_template_data.json` 中 `templateKey` 对应的一项。该文件有 31 MB，只在阵容中有启用的天赋、特性能力、共用能力，或给自己加增益、命中附带增益的技能时读，每个 `GameData` 只读一次；阵容提到的模板和它们再创建的模板（`gyuki_e_muso[heal]`）各解析一次（[collect.rs](../src/stage/collect.rs)）。技能不切换模式的增益和后续增益、命中附带的增益和共用的 PassiveBuffAbility 的增益都用 `empty`，它们各自执行这一项所列的节点；缺少这些模板时按路径拒绝。`CreateBuff` 的增益查它的 `templateKey` 所指的一项，其中的错误报出被创建的模板；没有这一项，或模板直接或经由别的模板创建自己时，在引用它的 `_buff.templateKey` 处拒绝。`_buff.attributes` 须为对象（`0x274DCD8`），其中各列表可以为 `null`。`onEventPriority` 都须为 DEFAULT。模板中事件的次序无关，各在自己的时机执行；引擎还没有做到的事件报 `nothing brings the event`（[buff_event.rs](../src/engine/buff_event.rs) 的表写明由哪个任务接上）。天赋和特性的增益另外不能有 `ON_BUFF_START`：天赋的增益加上时单位尚未初始化，原生把它的开始推迟到第一次更新（`0x274D6F8`、`0x27446E0`），特性的当场开始（94-p56c 第 3 局 `gyuki_t_1` 在 F831、`gyuki_e_muso` 在 F830，seq 1531685、1531575），这里两者的开始都不执行。每个列表由任意次序和数量的节点组成，`null` 列表等于空列表（`0x33772D4`），`null` 节点拒绝。节点的类由登记表 `NODES` 对到读取函数（[parts/registry.rs](../src/parts/registry.rs)），它读完节点的全部字段，造出执行的零件（[parts/node](../src/parts/node/mod.rs)），任何节点可以在任何事件里：上下文中没有它要的东西时，它照原生返回假。没有登记的类报缺零件。零件只有原字段，黑板的条目每次执行时现读。`_targetType` 一类的字段除 MODIFIER_ORIGINAL_SOURCE 外都支持，执行时按上下文解析（`0x315CB7C`）。拒绝时报出模板、事件、节点下标和字段，例如 `template bubble_t_1.eventToActions.ON_TAKE_DAMAGE[1]._buffOwner`：
  `loadFromDB` 为真的请求只读 `buffKey` 和 `blackboard`（`0x2BFC1EC`），其余取自 `buff_table.json` 中同键的表项：复制表项，漏掉 `isGroundBoundable` 和 `remainingTimeKey`（`0x4354A7C`），再合入请求的黑板，同名键以请求为准（`0x4351760`）。没有表项时原版抛异常（`0x27B7400`、`0x27B7C4C`），这里拒绝加载。两张表都只解析用到的项。

  | 节点 | 作用 | 仍拒绝的取值 |
  |---|---|---|
  | `AlwaysNext`、`IfNot` | 见「节点的执行」 | |
  | `IfElse` | 按 `_conditionNode` 的结果执行 `_succeedNodes` 或 `_failNodes`，结果取所选列表的；没有条件节点时两边都不执行，返回假（`0x32E3520`）。条件节点直接执行，不查来源和执行条件 | |
  | `CheckUnitCurrentMode` | 当前模式的下标等于 `_checkCurModeIndex`，或黑板中 `_loadCurModeBbKey` 所指的值（`0x32F3D04`）。`_modes` 中重复的模式取第一个下标（`0x2BC38C0`） | |
  | `IfTarget` | 目标的移动方式、阵营、存活和是否可选（`0x32E4734`） | `_checkApplyWay` |
  | `CheckBlocked` | 目标被阻挡，或正阻挡着敌人（`isInCombat`，`0x2B7BBE8`、`0x2B5AB7C`），再按字段查是谁和 `min_cnt`、`max_cnt`（`0x32EFBF8`）。在命中生效时判断。采集中的目标都由攻击者自己阻挡，由别人阻挡只有静态依据 | `_checkBlockedBySourceToken` |
  | `VertifyTarget` | 目标合乎 `_targetOptions`，全部选项都读，见「目标资格」 | — |
  | `Evade` | 按 `prob` 取消命中；已被取消的、类型不符的命中和不是命中的修改不抽随机数（`0x31D8CDC`、`0x31D8CFC`） | `_applyWayFilter` 不为 ALL |
  | `AtkScaleUp` | 攻击倍率乘 `_atkScaleKey` 所指的值或 `_defaultValue`，`_overwriteAtkScale` 时换成它，先于防御（`0x32285D8`） | `_filterApplyWay`、`_filterProjectileKey` |
  | `DamageScale` | 见「输出伤害倍率」（`0x322C0B4`） | `_filterApplyWay`、`_filterModifierKey` |
  | `BlockDamage` | 挡下伤害（`0x322A580`）。能挡的量：`_useDynamicVar` 时是黑板的 `dynamic`，`_useFixedValue` 时是 `value`，都没有就全挡。前两种都把剩下的写回 `dynamic`；`_allowNegativeDynamicVar` 时扣掉的是整个伤害，可以写成负数，下一次伤害就更大。挡完不剩（容差）才取消修正，原因按 `_showDamageNumber` 是 4 或 3，并发 T 54，只有目标的 Buff 听（`0x27C206C`） | `_filterApplyWay` |
  | `ConsumeTrySetHpZeroModifier`、`IsConsumerOfTrySetHpZeroModifier` | 见「抵消致命」 | |
  | `HealViaMaxHpRatio` | 按目标或来源当时最大生命的 `hp_ratio` 治疗目标（`0x3260210`），治疗为 0 时返回假，见「抵消致命」 | |
  | `UpdateAttributeRawData` | 目标的一项原始属性值换成黑板中 `_valueKey` 所指的值，没有则为 1，当场标脏、回调并重新读一次；换成同一个值也照做（`0x321B050`、`0x26FCA94`） | 和增益修正同样的属性；改变攻击间隔的两项 |
  | `ModifyCost` | 费用加上 `_blackboardKey` 所指的整数（`0x31D48D8`），见「击杀费用」 | |
  | `ModifyMaxCost` | 费用上限加上黑板的 `max_cost`，`_isMinus` 时减去，不超过关卡的费用上限（`0x31D5890`、`0x2732DE8`）。减去且 `_ensureCurCostNotExceedMax` 时，修正整个完成后再把当前费用写一次，使它不超过新上限（`0x26D4F74`–`A0`） | |
  | `ModifyCharacterLimit` | 部署人数上限加上 `_blackboardKey` 所指的整数，`_isMins` 时减去，结果夹到 0 至 99（`0x31D5D70`、`0x26CC1F8`）。没有给键时返回假 | |
  | `ModifyLifePoint` | 普通生命加上 `_blackboardKey` 所指的整数，`_isSub` 时减去；减少时先用临时生命抵扣，增加没有上限（`0x31D615C`） | |
  | `AddTempLifePoint` | 临时生命加上黑板的 `life_point`；小于 1 时什么也不做，返回假（`0x31D6478`、`0x26D5710`） | |
  | `SetCharacterMaxEs` | 干员的元素护盾上限改成最大生命的一份：黑板中 `_blackboardKey`（为空则 `max_es_ratio`）所指的值，没有则为 `_maxEsRatio`（`0x3216CD4`）。负数按 0 算（`0x2B5AC84`）；已有的护盾到下次写入才夹取。目标不是干员时返回假 | |
  | `SetMaxMinusHpRatio` | 目标最多能欠的生命改成最大生命的一份：黑板的 `max_minus_hp_ratio`，没有则为 `_value`（`0x3332824`） | |
  | `ApplyElementHeal` | 回复目标的五种元素，每种的量是增益来源的攻击力乘 `ep_heal_ratio`，`_maxEpHeal` 时为元素上限（`0x326152C`）。没有来源时返回假 | 没有 `_maxEpHeal` 又没有 `ep_heal_ratio`：原生会沿用上一个执行它的增益的比例（`0x32616FC`） |
  | `ReduceEpBreakCooldownDuration` | 元素爆发的恢复期缩短 `_durationSecondsKey` 所指的秒数，不在恢复期时返回假（`0x3301098`、`0x27C7054`） | |
  | `ApplyFixedElementDamage` | 一种元素减去 `_damageValueKey` 乘 `_damageScaleKey` 所指的值，`_calculateDamage` 时先算抗性（`0x32357C0`） | 它所伤元素的爆发增益读不了：键取自 `battle/ep_breakbuff_table.json`，内容取自 `buff_table.json`。随包的五行现在都因模板用到没有登记的节点而拒绝 |
  | `CreateBuff` | 给 `_buffOwner` 加增益，每次用执行它的增益此刻的黑板的副本算出数值和时长（`0x31B15B4`）。来源是父增益的来源（`0x2749B78`），或 `_specialBuffSource`。随包模板 `bubble_t_1` 只在它前面放 `VertifyTarget`，所以被闪避或因无敌取消的命中也算（`0x27C46FC`），触发它的这次命中不受影响；攻击者已回收则不加，已死亡而未回收仍加（95-p56d 第 1 局：F1677 死亡，F1680 加上，seq 412389、412740）。`_isDerivedBuff` 为真时是派生的，见「开始和收尾」 | 不在 BUFF_OWNER 上的派生增益；`_inherateSourceProjectileFromParentBuff`；叠加、触发和按键取时长的增益；没有读取者的标志；入组的增益在自己的 `ON_BUFF_START` 中创建增益：它随后才入组（`0x274D708`、`0x274D7A4`） |
  | `FinishBuff`、`FinishDerivedBuff` | 结束本增益（`0x31AF574`）；结束由它派生的增益（`0x31B0C64`）。`_updateOverrideMap` 为真时同组的下一个当场接上 | |
  | `ClearAllBuffs` | 按加上的次序逐个结束并收尾键不在 `_retainedBuffsWhenClear` 中的增益，前一个收尾之后才轮到下一个（`0x275AB90`）。其间各组不更新，等待中的增益不会接上（`0x275B1DC`）；最后，收尾带来的增益若键不在名单中也离开，没有 `buff_off`，也不收尾（`0x275B480`–`574`、`0x275B6E0`–`F8`） | |
  | `SwitchMode` | 切换到黑板的 `mode`，没有则为 `_modeIndex`；`_restoreDefault` 时回到默认模式（`0x31D7184`）。`_restartFSM` 见「模式切换」 | 不在干员自己给自己的增益上；技能进入 SKILL 时的 `_restartFSM` |
  | `TriggerAbility` | 施放自己的一个共用能力或天赋的 ActiveBuffAbility，不论它是否就绪（`0x268DC1C`）。`_castDirectly` 为假时以自己为目标，须已就绪，即没有施放也没有效果（`0x268D9C0`、`0x303B484`），否则正在进行的施放不变；接受时多写一行 `cast`（100-p57-k，seq 91365）。名称取黑板的 `ability_name`，没有则取 `_abilityName`（`0x3302554`），与能力的 `namedAsAlias` 比较，该项为空则比较对象名（`0x2688A3C`）；空名什么都不施放（`0x33027C4`）。施放被拒绝时节点仍为真，除非 `_useCastResult` | 不在干员自己给自己的增益上；`_ownerType`、`_targetType` 不为 BUFF_OWNER；`_useFirstActiveAbility`、`_triggerHostAbility`；没有这样的能力或有两个；`_castDirectly` 为假而不是 ActiveBuffAbility |
  | `InterruptCharacterSkill` | 技能正在生效时停止其能力：施放以原因 1 结束，给出的增益失效，计时归零（`0x31D7F24`、`0x303B6A8`） | 四个选项；进入 SKILL 的技能 |
  | `OnRallyPointLikeReborn` | 重新进入光环：范围光环收回增益，下一次阶段 6 再进入；全场光环收回后当场重新给出（`0x2B6E798`、`0x307FCF0`）。阻挡不变（100-p57-k，seq 87661–87678） | |
  | `ClearCharacterSp` | 对自己施加一个减去全部 SP 的修正，回复计时重新开始（`0x3330C8C`）。本来就没有 SP 或没有技能时，这次修改不生效，写一条原因为 0 的 `cancel`（100-p57-k，seq 87667） | |
  | `ModifySp` | 改变目标的 SP（`0x31D6738`）：依次看 `_modifyByRatio`（上限的一份）、`_modifyByRatioBasedOnCurSP`（现有的一份）、`_modifyBySpCost`（技能的花费）和 `_modifyValue`，除花费外黑板中 `_spString` 所指的值优先。目标回复 SP 的方式不在 `_spMask` 中时返回假，敌人和没有技能的干员没有任何方式。`_dontShowSpUI` 只给修正打上标志（`0x31D69EC`） | |
  | `CheckModifierContainsKey` | 正在处理的修正有 `_customKey` 这个键（`0x3279518`） | |
  | `SpShowBuff` | 只影响界面，有目标就为真（`0x31C03B4`；没有别的读者是推断） | |
  | `AOEDamage` | 以本增益的来源为攻击者，对**所在格**在自己周围 `_rangeId` 范围内、合乎 `_targetOptions` 的每个单位造成一次法术伤害；黑板有 `range_id` 时用它代替；身体伸进范围而中心在格外的不算，不查存活，按单位表的次序，不截断（`0x322ED98`、`0x322EE34`、`0x2AAB6E4`），倍率取黑板中 `_damageScale` 所指的项，没有则为 1（`0x322E594`、`0x322F464`） | 不在干员自己给自己的增益上；其他选项。`_modifierKey` 和黑板的 `modifier_custom_key` 是这次修正的键，供 `CheckModifierContainsKey` 询问（`0x322F34C`、`0x322F360`） |
  | `Knockback` | 见「推动」。推力为 0 时返回假（`0x327A750`） | `_useSourceDirection` |
  | `InstantKill` | 结束目标，`_killSource` 时结束来源，并返回它是否仍存活（`0x322B0C8`）。依次看：`_noReason` 以原因 7 离场；`_markReachExit` 以原因 1 离场，`_switchState` 时先进入 REACH_EXIT，只有这样才继续往前走（`0x2B93DD0`）；否则自杀（`0x27B9380`），增益和 Undeadable 都救不了（`0x27BD5E4`、`0x27BD8C0`），`_noSource` 时原因是 8 | `_skipReborn`（等 T10）；`_withdrawIfRallyPoint`（等 T11） |
  | `SetDisappear` | 只对敌人（`0x334D858`）：先发 28 或 43，再改标志；消失时进入 DISAPPEAR，出现时强制转向路线（`0x273BBA8`、`0x2B87EFC`）。消失的单位不能被另一方选中、受伤或阻挡，走不动，游标的等待照常计时 | |
  | `SwitchSide` | 注销，改阵营，再登记到各表末尾（`0x2BCF81C`）。阵营取黑板的 `value`，没有则为 `_sideType`（`0x334B27C`） | 不是单一阵营的值；`_alwaysShowEnemyHp`、`_markEnemyKilled`（等 T13） |

- *节点的执行。* `run_actions`（[action.rs](../src/engine/action.rs)）与 `ActionUtil.RunActions`（`0x3377290`）相同：上一个结果从真开始；节点不允许本次来源（`allowedSource`，`0x33774C0`）或执行条件不满足（`0x33774D4`）时，列表到此为止并返回假；否则执行它，用它的结果取代上一个。所以节点返回假并不结束列表：其后 `AlwaysNext` 总是执行，`IfNot` 只在上一个为假时执行，两者都返回真，其余节点要求上一个为真（`0x33771BC`）。空列表返回真。例如 `Evade`、`IfNot`、`CreateBuff` 只反击没有被闪避的命中。
- *事件的遍历。* 除 `ON_BUFF_START` 和 `ON_BUFF_FINISH` 外，事件都由 `raise` 发起（`0x27614C8`、`0x2762CA0`、`0x2764230`、`0x2763964`、`0x276B8F8`、`0x276BDF4`）：取增益列表的副本，按 UID 次序，轮到时再查该增益是否生效（`0x27616EC`、`0x2762EC4`、`0x276446C`、`0x2763BAC`、`0x276BB40`、`0x276C038`），所以在遍历中失效的不再收到；倍率、伤害和取消原因依次传给下一个节点和下一个增益，下一次命中重新开始。已失效的增益在遍历之后收尾，没有任何节点时也一样，只有 `ON_POST_TRY_SET_HP_ZERO` 在没有生效的增益有非空列表时不收尾（`0x276BEC4`、`0x273F13C`）。每个增益对每个事件各记一个深度：在自己的节点中再次收到同一事件最多到两层，`ON_TARGET_KILLED` 为十层，再深就跳过它的节点（`0x2741C84`、`0x274B2E8`）；别的增益和别的事件不受影响。
- *开始和收尾。* 这两个事件只属于增益自己，由 `run_buff` 执行，不问它是否生效。NewBuff（`0x274D45C`）依次为：已失效的增益收尾，分配 UID，列入，执行开始（`0x274D708`），然后才生效或入组（`0x274D7A4`）。所以开始所带来的增益编号在后而 `buff_on` 在前。时长为零的增益在开始之后立即离开，只占用 UID，没有 `buff_on`（`0x274D730`）。目标已死亡而未回收时照样执行开始：`0x274D6F8` 只问单位是否已初始化（95-p56d 第 1 局 UID 50 死亡于 seq 412389，增益的开始和生效在 412737、412738）。收尾的节点在增益离开列表之后、第二次更新属性之前执行（`0x2744500`）；由它派生的增益在它失效时就一起失效，早于同组的下一个生效（`0x2741ABC`、`0x2741E60`），也可以先自己结束，不影响它。单位离场时逐个失效并收尾（`0x275A30C`；100-p57-death 第 0 局 F1445，seq 142274–142276），所以前一个的收尾仍读到后面的增益给出的攻击；收尾带来的增益随单位离开，没有自己的结束。
- *附带的增益。* PassiveAttachmentAbility 把增益附在干员的治疗上（`0x3094A78`）。弹道命中时先给目标加增益，再治疗，与治疗量无关，治疗被取消时也加（目标已满血见 95-p56d 第 5 局 F1623，seq 1289863–1289876；被取消只有静态依据）。目标按 UID 核对，已离场就什么都不发生。来源已离场时治疗照常，但不再带增益（93-p56b 第 0 局 F1696–F1699）；已经加上的增益不受影响。
- *同键增益。* 每次添加都是单独的一个，按 `overrideKey` 成组，它为空则按 `buffKey`（`0x4354718`；`disableOverride` 为 1 时不入组）：只有组内优先级最高、相同时最早的那个未结束的增益生效（`0x273ED1C`、`0x274C914`），其余照常倒计时，它结束或被移除后由下一个接上，用剩下的时间（`0x274CB74`、`0x274E910`、`0x2742010`）。依据是 93-p56b 第 0 局 F494–F598。后来的增益优先级更高时，先使它生效，再使原来的失效（`0x274CC30`–`48`）；后者不结束，之后还能接上（100-p57-c 第 0 局 seq 24098–24104、27675–27681）。以上是 `overrideType` DEFAULT。UNIQUE 的组同时只收一个增益（`0x274C900`–`10`）：已有一个时，新的那个占用一个 UID，照常执行开始，但不生效也没有 `buff_on`，随即收尾（`0x274D7B4`）；已结束的那个在自己的收尾之后才离开组（`0x274DA1C`–`70`）。天赋、附带的增益、光环和模式切换时挂上的增益都走这一条，不论来自哪个干员。优先级是 `priority`；它为 −1 时由 ADDITION、MULTIPLIER 和 FINAL_ADDITION 的值之和乘 1000 取整得到，FINAL_SCALER 和概率不计（`0x2742CE0`）；增益有 `priorityBBKeys` 时改为黑板中这些条目的绝对值之和（`0x2742DEC`），例如 `ghost_t_2[e_002]` 的 `damage_scale`。`overrideKey` 只在 PassiveBuffAbility 和 ToggleablePassiveBuffAbility 的增益上可以非空，此时 `disableOverride` 和 `independentCharacterSource` 须为 0。加载时检查整个阵容（[grant.rs](../src/stage/grant.rs)）：能落到同一单位的同组增益，只有都用 `overrideKey` 指明这一组时优先级才可以不同，否则拒绝并报出两个来源。技能的命中附带的增益（落到敌人）和共用能力的增益（落到自己）也在检查之内。`independentCharacterSource` 为 1 的增益，原生的键后面还有来源的卡号（`0x273FB18`、`0x273FDD8`），不同干员的不成组；这里只认 `buffKey`，所以这样的增益与别的来源或该字段为 0 的同键增益能相遇时也拒绝。原生的键写作 `<buffKey>^<卡号>`（94-p56c 第 4 局 seq 2585192），所以该字段为 0 的增益，`buffKey` 或 `overrideKey` 含 `^` 时一律拒绝，按来源和键报出；`add_buff` 也拒绝含 `^` 的键。推动的增益也占用它的 `buffKey`，见「推动的增益」。单位离场时，原生逐个标记结束而不更新各组（`0x275A53C`、`0x2741AC0`），所以等待中的增益按次序结束，从不生效。技能自己的增益（含后续增益）不得与能落到该干员的任何天赋增益同键，也不论来自哪个干员：它开始时切换模式，会带来别的增益，而它自己随后才入组（`0x274D708`、`0x274D7A4`）。公开的 `add_buff` 拒绝目标已有的键，也拒绝阵容还能给这样的单位的键和组名（`Run::gives`，用同一张表）：否则先加上的公开增益占住这一组，而原生按优先级决定谁生效。
- *剩余时间。* 黑板的 `buff_remaining_time` 在原生中直接代替新增益的剩余时间，不改名义时长（`0x273F6FC`、`0x273F898`）。天赋的增益收到它就按该键拒绝，技能黑板含有它也拒绝，见「技能准入」。
- *挂载。* 干员每次部署时，在切换到默认模式之后、写 HP 之前，按天赋和 `_buffs` 的顺序各加一个新增益，来源是自己（`0x2B6926C`、`0x27BD0E8`）。这时读到的 HP 是这张卡上一个对象留下的：写 HP 的请求在单位出生前一律被拒（`0x27BD378`），第一次部署读到加载时临时对象的 HP，那个对象只挂 `_attachInDummy` 为 1 的天赋（`0x2B694A0`–`C4`），天赋的能力还须 `_attachPassiveBuffsOnDummy` 为 1 才加增益（`0x268A21C`）。增益的开始等到单位的第一次更新，启用、反制当场生效（`0x274D6FC`、`0x274D720`）。因此出生时的 HP 已是修改后的最大值，而 `init` 和 `panel` 行仍是未修改的属性，与 70-p54 第 1 局 F600 相同。根天赋的增益随干员离场。
- *模式天赋。* 位于某模式节点之下的天赋与该模式同时存在：部署时只挂默认模式的（`0x2A78964`），切换时先卸旧模式的、再挂新模式的，见「模式切换」。
- *光环。* AuraAbility 须位于模式之下，每个模式至多一个，有 `rangeId`，字段须为不含自身（`_selfOption` 2）、目标离开和光环卸下时都收回增益（`_removeBuffWhenTargetLeave`、`_removeBuffWhenAbilityDetached` 为 1，`0x3071060`），目标为全部友方单位。自身增益（`_passiveBuffs`）随天赋挂上和卸下。其他在场干员在阶段 6 位置回写之后进入（`0x3071648`、`0x3070E9C`）：双方存活、在范围内、尚未进入，各得一份 `_buffs`，来源是光环的主人。是否进入过由这个能力自己记住（+188，`0x30715B4`–`162C`）：按目标的分配（ObjectPtr），不按槽位，也与主人的全场光环无关。因此部署当帧即得到，阶段 7 切换后要到下一帧才重新得到，阶段 3 切换的当帧就得到。干员不移动，所以没有离开接触的情形。光环卸下时先去掉自身增益，再按进入次序去掉给出的增益（`0x3070838`）；已离场的目标不再处理。主人阵亡也一样，受益者当帧失去增益，由 96-p56e 证实：第 0 局 F2219 阶段 7 可颂（14）阵亡，她自己的增益 1 先失效，UID 17 身上的增益 2 随光环卸下失效（seq 237246、237260、237265–237268），F2220 阶段 3 收尾（seq 237317）；第 1 局 F4469 阶段 7 可颂（56）阵亡，她的增益 3 和 UID 60 身上的增益 4 同样依次失效（seq 733290、733304、733309–733312），F4470 收尾（seq 733357）。两局最后一次闪避抽数都是那次致命的命中，由可颂抽（seq 237236、733280）；此后 UID 17 又被命中 11 次、UID 60 被命中 20 次，都不再抽数，而之前光环使他们抽过 7 次和 35 次。同一步内几个目标的次序见「光环的进入次序」。
- *全场光环。* GlobalAuraAbility 给场上每个带有指定标签的干员各加一份 `_buffs`，来源是光环的主人，自己也算，与距离无关。标签与干员表的 `nationId`、`groupId`、`teamId` 以及 `subPower` 中的这三项比较（`0x2B4E5F0`、`0x2BEC93C`）。
  - 主人部署时，先按单位次序给已在场的干员（`0x307D898`–`8F8`），此时主人自己还不在场；主人出生后与其他后来的干员一样，由 ON_UNIT_BORN 得到（`0x307F804`），晚于共用能力的增益（`0x2BCFA84`、`0x2BCFAA4`），早于特性（`0x2B69A3C`）。94-p56c 第 1 局 seq 1050670–1050679 只录到它晚于单位登记，那名干员没有共用能力的增益。
  - 只在部署和出生时给，以后不再补：`_forceTick` 须为 0，另一个计时器只在联机时运行（`0x3080350`）。主人死亡后、回收前仍是对象，但能力已卸下并注销监听（`0x307DE98`–`EA8`），不再给后来的干员。
  - 除 `AllyTargetFree` 外，标志不影响结果，AuraAbility 的校验器也一样。目标与主人同阵营，`_VerifyAdvanced` 跳过 `isTargetFree`（`0x2B25650`），所以无敌的友方照样得到。对友方剩下的检查是：`isAllyTargetFree` 读标志 15（`0x2B2573C`、`0x27B5B6C`），有它的干员得不到光环（见「强制缴械和友方不可选中」）；`excludeSomeAbnormalFlags`、`containSomeAbnormalFlags` 和 `professionMask` 加载时须为 0；`HealFree` 只在 `purposeMask` 不为 0 时读（`0x2B257AC`），它也须为 0。
  - 目标离场时失去它的一份，再次部署重新得到；主人离场时按给出的次序全部收回（`0x307E690`–`758`），早于其模式天赋的收回（seq 1442027–1442038）。切换模式不影响它。
  - `_buffs` 不得有属性修改，等 T8：它在一帧当中落到别的干员身上。

  导出的干员中只有幽灵鲨有标签 `abyssal`，所以采集只见证了她自己的一份；对其他干员的作用只有静态依据和构造数据的测试（[global_aura.rs](../tests/stage_cases/global_aura.rs)）。
- *输出伤害倍率。* `DamageScale`（`0x322C0B4`）乘在防御、法抗和最低伤害之后，写 HP 之前：来源的增益先收尾，再由其生效的增益按次序各乘一次 `damage_scale`，每次向下取整（`0x27C1C94`、`0x2762CA0`）。它对普攻、弹道和技能的命中都有效，不作用于治疗。例如 3737051125248 乘 4423816192 得 3849162552087（95-p56d 第 5 局 seq 1389453）。`damage` 行的 amount 是乘之前的量，delta 是之后的（94-p56c 第 2 局 F1076）。倍率使伤害小到视为零时，命中从此算作取消（`0x29CEE7C`）：`ON_TAKE_DAMAGE` 照常发起，HP 不变，也没有生效后的事件。
- *`talent_scale`。* 组件设有 `_applyTalentScale` 时，黑板的每个数乘以所选技能黑板的 `talent_scale`，按 `f32` 相乘；没有该键则为 1（`0x2A78C5C`、`0x43503F8`）。原生优先读取 `scale_delta_to_one`，算法不同，有该键则拒绝。E1 技能 1 级和三级模组潜能 6 技能 10 级的结果与采集逐位相同。
- *默认模式。* 取最后一个 `_defaultModeIndex` 不小于 0 且小于模式数的已解锁根天赋的值，没有则为 0（`_GetDefaultModeIndex`，`0x2B6C990`）。它只看解锁的键（`0x2B5FCFC`）；`_checkValidBySkillIndex` 在此之后才决定天赋是否挂上（`0x2B5FD8C`），因此不影响默认模式。技能的 `_defaultModeIndex` 须为 −1。单位以它开始（`0x2BCA4F4`），技能的模式增益结束时也回到它（`0x2BC7A80`）；它不能执行就拒绝该干员。`char_210_stward` 和 `char_211_adnach` 从 E1 起默认为模式 1。未解锁的天赋不起作用由静态规格推断，未采集。

**特性。** 干员的 `_traitAbility` 支持两种：PassiveBuffAbility，以及依次含一个 PassiveBuffAbility 和一个 ToggleablePassiveBuffAbility 的 AbilityParallelGroup（[prefab/talent.rs](../src/stage/prefab/talent.rs) 的 `TraitPrefab`）。增益逐项检查与天赋相同；其他类和字段按路径拒绝。

- *来源。* 模组的 TRAIT 部件按 `resKey` 从 `module/<键>.json` 取能力，代替干员自己的（`0x2B6DD38`、`0x2FDA6B4`、`0x2FDA9AC`），后一个部件优先。这条路径不看干员，不支持的部件在用到时按 `resKey` 的路径、键和部件内的第一个字段拒绝，见「天赋部件」中的表。
- *标志。* 特性的增益可以带的标志和免疫与天赋的相同，见「天赋」中的「准入」；`lifeTimeType` 须为 2。SP_RECOVER_STOPPED（1）见「技能」中的「停止回复 SP」。
- *数据。* 能力收到特性候选的黑板；表中 `trait` 为 `null` 时黑板为空，增益照常加上，数值取预制体的（`0x2B6D664`–`A4`）。候选有 `prefabKey` 时它是天赋，能力得不到数据（`0x2B6D620`–`58`），有 `rangeId` 时能力另需范围，两者都拒绝。
- *挂载。* 每次部署在干员出生之后加上，晚于天赋的增益和写 HP（94-p56c seq 1531574–1531578），来源是自己。
- *平行组。* 组是被动的：子能力依次挂上、依次卸下（3063FC0、3064134），没有施放，也不计数。组的 `_timeMode` 须为 1，其余选项为 0，`_mainAbility` 须为空，子能力不与组在同一对象上。
- *阻挡时的增益。* ToggleablePassiveBuffAbility 由同一对象上的 BlockedToggleChecker 决定开关：阻挡至少一个敌人时为开（309C72C，数的是敌人，不是体积）。挂上时为关（309D074）。它只在干员自己的更新中判断，在这次更新的 SP 之后（309C694；100-p57-c 第 0 局 seq 30513、30514），阻挡事件本身不改变它，所以增益晚于阻挡一次更新：F811 阻挡，F812 加上（seq 24054、24098）；F895 解除，F896 去掉（seq 27672–27681）。只有开关改变时才做事（30A6100）：开则加上 `_buffs`，关则按 UID 结束它们。洋灰的 `sp_recovery` 优先级为 1，压过同组的 `sp_recovery_stopped`（−1），它离开后后者重新生效；SP 的计时器两次都不重置，见「停止回复 SP」。字段须为 `_blockMinCnt` 1、`_blockMaxCnt` −1，`_buffsToBlockee`、`_unmanagedBuffsWhenToggleOn`、`_buffsWhenToggleOff` 为空，`_isInverseToggle` 和 `_setToggleFalseOnDetached` 为 0；特性的黑板不得有 `cnt`，它会替换其中一个界限（309C5C4）。撤退时开着的增益随干员离场，只有静态依据和测试。

**光环的进入次序。** 光环在同一步内进入几个干员时，原生按 Box2D 报告新接触的次序，这里按 UID，只影响这一步内增益的编号和记录次序。93-p56b 第 3、4 局有四次两个干员同时进入：三次与 UID 次序相同，第 3 局 F4834 相反（Rangers 603 先于 Spot 504，seq 1624023–1624033），而同样两个干员在 F4234 为 504 先。接触按双方碰撞体代理的编号排序可以解释记录的次序（推断）：光环的范围是两个盒，中心的干员因此报告两次。编号来自全场共用、后放先用的空闲表：F3439 出生的敌人（583）在 F4234 排在 F330 部署的可颂自己之前；第 4 局 F3740 至 F3981 没有部署，可颂自己的两次接触却由相邻变为分开。所以只凭部署次序得不出规则，还需要敌人、弹道、地图碰撞体和查询树内部节点的编号，模拟器没有这些。94-p56c 第 3 局有四次相反：可颂切换模式后芙蓉（186）和黑角（223）同时进入，F3814、F5315、F6816、F8317（切入技能的模式）都是 223 先，F3093、F4594、F6095、F7596（切回）都是 186 先。100-p57-k 是同一关的另一局，同样这四帧相反（芙蓉 58、黑角 109，seq 455129、687574、894031、1016596）。因此这三局不作参考，另放在 [tests/contact_order/](../tests/contact_order)：测试整局比对，只对换这几步两个增益的编号，以及它们一同离开时的次序（按进入次序）；93-p56b 第 4 局是参考。

**技能准入。** `SkillConfig`（[skill.rs](../src/stage/skill.rs)）由技能等级行和技能预制体（[prefab/skill.rs](../src/stage/prefab/skill.rs)）合成，加载后不变，施放见「技能」。时间类型的 `increment` 写入面板的 `SP_RECOVERY_PER_SEC`，技能的范围写入各模式。它由两部分组成：`sp` 说明 SP 从哪里来、一次付多少，`cast` 说明施放什么。`cast` 只有两种：

- `SkillCast::Buff`：CastSkill，手动或自动，给自己加一个限时增益。
- `SkillCast::Attack`：用自己的能力攻击或治疗。ReplacementSkill 只有自动，替换一次普攻；CastSkill 只有手动，由操作施放。

| 成员 | 来源 |
|---|---|
| `sp.cost`、`sp.initial` | `spCost` 和 `initSp`，后者不超过前者；上限是 `spCost × maxChargeTime`（`0x452BC28`、`0x27BCE90`）。 |
| `sp.source` | `spData.spType`：时间（1）、攻击（2）、受击（4）。 |
| `sp.increment` | `spData.increment`：每秒、每次攻击或每次受击的 SP。面板的每秒 SP 只在类型为时间时取它，否则为 1，都覆盖干员自己的值（`0x452BB78`–`D4`、`0x27BCC24`–`84`）；已有的技能都是 1，因此后一种情形只有静态依据和测试。 |
| `sp.recovers_during_effect` | `_allowSpRecoveryWhenAffecting`。 |
| `Buff.automatic`、`enters_state` | `skillType` 是否为 2；`_switchToState`。 |
| `Buff.buff` | 键为 `buffKey`。时长为技能黑板中 `durationKey` 所指的项，该字段为空则为 `duration`；没有这一项则为 `lifeTime`（`0x2743834`、`0x273F7F0`）。标志见「标志的准入」。属性改变逐项取 `attributeType`、`formulaItem` 和数值；`loadFromBlackboard` 为真时数值取黑板中与 AttributeType 枚举名同名的键，不分大小写，没有该键则为预制体的 `value`（`0x27403D4`–`0x274046C`）。 |
| `Buff.mode` | 增益模板为 `switch_mode` 时，取增益自己的黑板项 `mode`：增益开始时切换，收尾时回到默认模式。模板为 `empty` 时为空。 |
| （不公开）标记 | AbilityParallelGroup 中 AnimatedActionToTargetAbility 的选择器和 `_activeBuffs`，后者的规则同「命中附带的增益」。见「技能」中的「平行组」。 |
| （不公开）效果之后的晕眩 | BuffAfterAffecting 的 `_buffs`，按 `Buff.buff` 的规则取键和时长，见「技能」。`SkillCast` 不列出它，由装配直接交给战斗。 |
| `Attack.prefab` | 能力所在的技能预制体。动画、枪口取自干员。 |
| `Attack.scale` | 黑板的 `atk_scale`（RangedAttack，`0x3018F08`–`50`）或 `heal_scale`（RangedHeal 和 Heal，`0x303D798`–`C0`），没有则为 1。 |
| `Attack.range_id` | ReplacementSkill 有自己的触发器时为等级行的 `rangeId`，否则为空。CastSkill 也取 `rangeId`，为空则用干员的范围。 |
| （不公开）命中附带的增益 | RangedAttack 或 MeleeAttack 的 `_activeBuffs`，按预制体的顺序，键、时长和数值的规则同 `Buff.buff`。见「一次施放的目标」。 |

其他形式按字段拒绝，路径为 `<干员>.<技能> level <级> <字段>`，预制体的字段前另有 `prefab <键>`。一次报首个：

| 来源 | 须为 |
|---|---|
| 等级行 | `skillType` 1 或 2，`durationType` 0，`spData.spType` 1、2 或 4，`maxChargeTime` 1，`spCost` 大于 0，`initSp` 和 `increment` 不小于 0。黑板中没有 `skill_max_trigger_time` 和 `skill_cost_min_sp`，它们会替换预制体的次数上限和最低 SP（`0x2A51D2C`、`0x2A51D58`）；没有以 SpTypeIndex 的成员命名的键，它们会添加一种回复方式（`0x452BA34`，随包数据没有）；也没有 `buff_remaining_time`，它会让增益先于技能结束（`0x273F6FC`）。 |
| 给自己加增益的 CastSkill | 时长不小于 42950 raw。除技能外只有一个 ActiveBuffAbility、至多一个 BuffAfterAffecting 和只管特效的 UberEffectEmitter，没有触发器。BuffAfterAffecting 的 `_onlyCheckOnStopAffect` 为 0，只有一个增益，模板为 `empty`，属性、标志和键不限；已有的例子都是晕眩。ActiveBuffAbility 的 `_waitForAttackEvent` 为 1、`_waitForCasting` 为 0，或反过来；后者的施放持续到增益的时长走完，此时 `_switchToState` 须为 0，见「技能」中的「等到增益结束的施放」。根上也可以是 AbilityParallelGroup，恰好依次含一个 `_waitForCasting` 为 1 的 ActiveBuffAbility 和一个 AnimatedActionToTargetAbility，没有 BuffAfterAffecting：`_timeMode` 和 `_alsoCheckChildrenAffecting` 为 1，其余选项为 0，`_mainAbility` 为空；技能只取根上的一个能力（2A52F10），所以子能力不能在根上，也不能有组没有列出的能力；后一个能力没有动画键和 `_actions`，施放时用自己的 SecondaryFilterAdvancedSelector 选目标（`_selectTargetTiming` 0），可以没有目标（`_allowNoTarget` 1），不等动画事件，`_cooldown` 为 0。此时等级行不得有 `rangeId`，黑板不得有 `max_target`，两者会改变标记的目标。增益只改变「增益」一节 `Attribute` 所列的九项，`mode` 是该干员的一个能执行的模式，此时用模板 `switch_mode`：开始时从黑板取模式，收尾时恢复默认（31D7184）。模式只随这些节点改变。 |
| 攻击的 CastSkill | `skillType` 1，`_switchToState` 为 1。除技能外只有一个 RangedAttack 或 MeleeAttack、UberEffectEmitter 和能力的选择器及其范围。能力自己选目标（`_selectTargetSource` 1），在事件到来时选（`_selectTargetTiming` 1），可以没有目标（`_allowNoTarget` 1）；`_timeMode` 为 0 或 1，后者以片长为周期（306B210–58）。投射物须为 `projectile_shotst_s2`。技能有 `_trigger` 时须先有目标，见下文「先找目标的攻击」：它是 SelectorTrigger，用能力自己的选择器，`_recoverSpIfNoTarget` 为 1，`_useTriggerInManualMode` 为 0 时施放前不搜索（2A62A7C），技能和能力的 `_allowNoTarget` 都为 0，能力转向目标；没有触发器时这几项相反。 |
| 治疗自己的 CastSkill（`skcom_heal_self`） | `skillType` 1，`_switchToState` 为 0。除技能外只有一个 Heal、UberEffectEmitter 和能力的 SelfSelector。Heal 没有动画键，不等动画事件（`_waitForAttackEvent` 0），`_preDelay` 为 0，施放时就选目标（`_selectTargetTiming` 0），不转向，按最大 HP 的比例回复（`_isHpRatio` 1）。见下文「治疗自己」。 |
| 攻击和治疗技能的黑板 | 倍率不为负；有 `max_target` 时，选择器用它替换目标上限（2AB6D48）。攻击、命中附带的增益及其节点都不读的项不起作用，照原版忽略。例如 `times` 只有 MultiRangedAttack（302FDB4）等连击类读，`cnt` 不由已登记的攻击读；`duration` 也不当作冷却：只有 `_timeMode` 3 才读 `_cooldownKey`（306B260–84）。 |
| 命中附带的增益 | 模板 `empty`，不改变攻速和基础攻击时间（等 T8），标志见「标志的准入」。增益先加上，再读目标算伤害（`0x29EC340`）。MeleeAttack 还可以有模板 `knockback[relative]` 的增益，见下文「推动的增益」；RangedAttack 有它则按 `templateKey` 拒绝。`independentCharacterSource` 可以为 1，见「天赋」中的同键增益。 |
| ReplacementSkill | `skillType` 2。除技能外只有一个 RangedAttack 或 RangedHeal、UberEffectEmitter 和触发器的三个组件。能力按普攻或治疗的同一套规则检查，投射物须为 `projectile_stward_s1`、`projectile_shotst_s1` 或 `projectile_hmau_s1`。触发器按模式的触发器的同一套规则检查（[prefab/search.rs](../src/stage/prefab/search.rs)），须有 `rangeId`；RangedHeal 必须有触发器。 |
| 组件的字段 | [prefab/skill.rs](../src/stage/prefab/skill.rs) 的 `BASIC_SKILL`、`CAST_SKILL`、`REPLACEMENT_SKILL`、`ABILITY`、`BUFF` 各表及其 `_UNSET` 各表，包括次数上限、隐藏、起手动画、附加能力、校验器、默认模式、被动增益、其余异常标志和免疫、叠加和增益模板。不影响战斗的字段见「组件的未读字段」。 |

**推动的增益。** `knockback[relative]` 的增益立即结束（`lifeTimeType` 0），没有属性改变和标志，黑板为空。它占用一个增益 UID，但不留在目标上，也没有 `buff_on`（273E858–8A4、274D730）。推动在它开始时已经发生（274D708），它也不入组（274D72C–AC），所以同键的增益挡不住推动，之后的同键增益照常生效。技能黑板的 `force` 是推力等级，没有则为 0，小数向下取整（327A5B4）。加载时查模板：只有 `ON_BUFF_START`，其中的 `Knockback` 来源 SOURCE，目标 TARGET，不用来源的朝向。同时核对 `excel/gamedata_const.json` 的 `pushForces` 和 `pushForceZeroIndex` 与 [push.rs](../src/engine/battle/push.rs) 的常量相同。以上不符都按路径拒绝。效果见「推动」。

20 名已导出干员的 24 个技能预制体中，`skchr_bubble_2`、`skchr_hmau_2`、`skchr_toddi_2`、`skchr_cement_2` 和 `char_4016_kazema`、`char_402_tuye` 的 4 个按组件或字段拒绝，其余 16 个的每一级都符合，只有 `skchr_cement_1` 从 7 级起有多次充能，按 `spData.maxChargeTime` 拒绝；其他 ReplacementSkill 子类按类名拒绝。依据：`skchr_spot_1` 见 71-p54c 第 0 局 F965（seq 46343–46370），另四个的消耗、增益、倍率和周期见 80-p55 第 2 局（seq 942383–942403、1009487–1009542、902319–902342、985592–985605），`skchr_shotst_1` 见 94-p56c 第 3 局（seq 1599960–1602001），`skchr_shotst_2` 见第 4 局（seq 2581034–2587059），`skchr_moeshd_2` 见 92-p56a 第 0 局（seq 121291–128121），`skchr_ghost_2`、`skcom_heal_self` 和 `skchr_toddi_1` 见「技能」，其余为静态依据。

**组件的未读字段。** 地块、单位、技能、天赋、模组部件和投射物的每个组件，由取用它的一方读完后调用 `Slot::close`（[prefab/unread.rs](../src/stage/prefab/unread.rs)）：没有人读过的字段报 `Unread`，路径与同一组件的其他拒绝相同，例如 `enemy_1007_slime._modes[0]._future`；`m_Enabled` 须为 1。读一个对象下面的任一字段，就要读完它的全部字段。原版不看的、只供界面的、导出器已写进烘焙记录的，以及留给后面任务的，列在同一文件的 `UNREAD` 中，每项写明理由；只在别的字段取某些值时才不读的，由读的一方用 `ignore` 说明。已经拒绝的能力不再收尾。没有字段指向的组件、贴图和网格、影子、特效（SpriteRenderer、MeshRenderer、ShadowController、UberEffectEmitter 等）没有人取用，敌人的组件类另由准入规则 19 限定。

**槽位以外的能力。** 运行不执行 `_generalAbilities`，也不执行根单位的四个 `_search*`、`_closeToBall*` 能力；干员的 `_traitAbility` 见「特性」。装配在 `general` 和 `abilities` 中列出它们，并把所在模式（根单位的则为全部模式）标为 `unsupported`，报出字段、类和组件；运行入口因此拒绝。空引用按客户端跳过（`0x2BCAA20`、`0x2BCADEC`）。根单位的 `_commonAbilities` 对干员执行两种：供节点施放的能力，见「共用能力的施放」；以及 PassiveBuffAbility，增益的模板为 `empty` 且没有属性改变（等 T8）。后者的增益和特性的增益是同一列（`Operator::passives`），每次部署依次加上，在天赋的增益和出生面板之后、部署之前（94-p56c 第 4 局 seq 2528627–2528653）；其余照样拒绝。目前准入的敌人没有这类能力；已导出的干员中，`char_281_popka` 有一个符合上述条件的 `_commonAbilities`，`char_4016_kazema` 有两个 AbilitySequenceGroup，其余没有。

**尚不能完整运行的干员。** 拒绝不使 `open` 失败。20 名已导出干员中，14 名以每个阶段、技能、技能等级和模组等级都能加载；`char_381_bubble` 和 `char_226_hmau` 在下列情形拒绝，其余情形也能加载（潜能 0 和 5 各逐一加载过一次）；`char_402_tuye` 只在精英零、不带技能时能加载，`char_363_toddi` 在精英零、不带技能或带一技能时能加载，`char_464_cement` 在精英零、不带技能或带一技能 1 至 6 级时能加载；`char_4016_kazema` 不带技能时都能加载，带技能时都拒绝。常驻测试只固定其中一部分：满级的各技能见 [operators.rs](../tests/stage_cases/operators.rs)，各模组见 [traits.rs](../tests/stage_cases/traits.rs)，技能的字段见 [skills.rs](../tests/stage_cases/skills.rs)。

| 干员 | 情形 | 字段 |
|---|---|---|
| `char_381_bubble` | 二技能，每一级 | `prefab skchr_bubble_2` 的 `Torappu.Battle.Abilities.ThreePartChannelingAnimation` |
| | 模组 `uniequip_002_bubble`，1 至 3 级 | `phases[i].parts[0].resKey bubble_equip_1_<级>_p1` 的 ToggleablePassiveBuffAbility |
| `char_226_hmau` | 精英一起，不论技能 | `talents[0].candidates[j]` 的模板 `hmau_t_1` 的 `ON_OUTPUT_MODIFIER[0].$type`（CheckTargetInRange） |
| | 二技能，每一级 | `prefab skchr_hmau_2` 的 `ActiveBuffAbility._waitForAttackEvent` |
| | 模组 `uniequip_002_hmau`，2、3 级 | `phases[i].parts[1].addOrOverrideTalentDataBundle.candidates[j]` 的模板 `hmau_t_1` 的 `ON_OUTPUT_MODIFIER[0].$type`（CheckTargetInRange） |
| | 同一模组，1 至 3 级 | `hmau_equip_1_<级>_p1` 的 `ON_TAKE_DAMAGE[0].$type`，见「天赋部件」；天赋的拒绝在前，所以只有构造数据走到这里 |
| `char_402_tuye` | 精英一起，不带技能 | `talents[0].candidates[j]` 的 ToggleablePassiveBuffAbility |
| | 一技能，每一级 | `prefab skchr_tuye_1` 的 RangedHeal，放在 CastSkill 中 |
| | 二技能，每一级 | `prefab skchr_tuye_2` 的 `Torappu.Battle.CastSkillWithLimitTimes` |
| `char_363_toddi` | 精一起 | 精一解锁的天赋：模板 `filtertag_enhance` 的 CheckFilterTag |
| | 二技能，每一级 | `skchr_toddi_2` 的 `Torappu.Battle.CastSkillWithLimitTimes` |
| `char_4016_kazema` | 一技能，每一级 | `prefab skchr_kazema_1` 的 `Torappu.Battle.ReplacementSkillFixed` |
| | 二技能，每一级 | `prefab skchr_kazema_2` 的 AbilitySequenceGroup |
| `char_464_cement` | 精一起 | 精一解锁的天赋：`talents[0].candidates[j]` 的 `PassiveBuffAbility._buffs[0].triggerLifeType` |
| | 一技能，7 级起 | `spData.maxChargeTime` |
| | 二技能，每一级 | `skchr_cement_2` 的 `Torappu.Battle.CastSkillWithSuspendable` |

**无法读取的键。** 数据库中四条敌人记录带有不可用的黑板键，装配按位置报错：

| 敌人 | 键 | 客户端 |
|---|---|---|
| `enemy_10101_crgun`、`enemy_10101_crgun_2` | 技能 `biu` 的键为 `null` | 原样保留，按键查找不会命中（`0x4351508`）；一旦按前缀投影就会空引用（`0x4352DB4`、`0x435339C`），其能力没有前缀 |
| `enemy_2130_dyswrd` | `"\nBoom.attack@atk_scale"` | 前缀按 OrdinalIgnoreCase 比较（`0x43533B0`），不匹配天赋 `Boom`，条目无效 |
| `enemy_2123_dyjsww` | `"ActiveRgcssm.bgm\n"` | 前缀匹配，得到键 `"bgm\n"`；之后按区域性比较能否查到 `bgm` 尚未确定 |

天赋组件若设有 `_applyBlackboardBySkill`、`_applyStrBlackboardBySkill`（`0x2A77F20`），或根天赋设有 `_influenceSkillBlackboard`（`0x2B6C2C8`），其黑板与技能黑板互相影响；带技能时列入 `unresolved`，不计算。`_applyTalentScale` 已支持，见「天赋」；它的限制 `_scaleCertainKeyFlag`、`_scaleCertainMode` 同样列入 `unresolved`。

运行时采集（2.8.01，8 场固定对局）已证实：`attack@`、`.`、`duration` 三个字面量，槽位黑板的内容，SetData 的顺序（模式升序，先 `_combat` 后 `_attack`），技能模式门槛，以及同键敌人不共享能力对象。只有静态依据的是：前缀不分大小写、`enemy_talent_disabled` 为真的效果（只见到查询该键）、`_extraAttackBlackboardModeIndices`、非空的 `blackboardPrefix`，以及技能与天赋黑板的互相影响。

**面板。** 数值取 AttributesData 构造默认值（0x434EC74），敌人逐字段应用数据库等级 0 和关卡中 m_defined 的覆盖；面板移速不乘移动控制器倍率。干员从 character_table 取阶段等级帧，按 favor_table 的最大不超过信赖点的阈值取 battlePhase，再查信赖属性帧。两次线性插值分别用 binary32 减、乘、加，整数属性分别中点取偶再相加（0x44287CC、0x434E990、0x434E7C4）。随后一次加上潜能和模组的增量：客户端先加潜能、再乘倍率、最后加模组（3B34D30、3B35F10），而准入的潜能没有倍率，所以两者是同一个和；和以 Q32.32 累加，每个改变的属性只取整一次。槽位见 [src/entity/attributes.rs](../src/entity/attributes.rs) 的 `Attribute`。`SP_RECOVERY_PER_SEC` 取技能的 `spData.increment`，没有技能时为 1；客户端中 `spType` 不含时间位的技能也为 1（`0x452BB78`–`D4`）。`SP_RECOVER_RATIO` 为 1。各槽转 Q32.32 时截断，再按字段的 AttributeMeta 限制在原生范围内（26FC2E8，`Attribute::clamp`），范围见 `P5_BATTLE_FRAMEWORK.md` 附录 C.1。敌人的移动用限制后的移速（27B4430）；不大于 0 的原始移速仍在加载时拒绝。初始 HP 取 `HP`，实付费用写 `COST`。

潜能增量与设备记录一致。回放用的等级、潜能和信赖来自任务阵容，不是关卡日志中的阵容，下表的等级、潜能和信赖是由面板反推的；生命、攻击、防御、费用、阻挡数和再部署时间依次列出（`.agent-tools/probe/p55-native/raw/30-p50`）：

| `init` 的 seq | 干员 | 阶段、等级、潜能 | 面板 |
|---|---|---|---|
| 1050490 | 阿米娅 | 2、80、3 | 1880、712、121、19、1、70 |
| 1050520 | 安赛尔 | 1、55、5 | 1135、427、109、15、1、66 |
| 1050533 | 芙蓉 | 1、55、5 | 1220、408、110、15、1、60 |
| 1050605 | 古米 | 2、1、5 | 2236、369、460、18、3、66 |
| 1050618 | 芬 | 1、55、5 | 1325、325、330、9、2、60 |
| 1050647 | 米格鲁 | 1、30、5 | 1799、268、519、16、3、60 |

**伤害类型。** 普攻的 `_damageType` 须为 1（物理），发射法术弹时须为 2，`_elementDamageType` 须为 0，否则该模式按字段名拒绝。PURE（3）和 ELEMENT（5）因此没有结算公式（[slots.rs](../tests/stage_cases/slots.rs) 的 `a_kind_of_damage_that_no_formula_covers_is_refused_by_name`）。

**命中率。** `damageHitratePhysical` 和 `damageHitrateMagical` 小于 1 时原生在施放开始时用 `randomImp` 判定（3019600–30196CC），本版不建模，因此最终值不是 1 就在加载时按字段名拒绝。

**生命恢复。** 每秒恢复量为槽 13 加最大生命乘槽 19（27B0EA0），大于 42950 raw 才恢复。计时器与自然回费同为 PrecisePeriodicTimer（[timer.rs](../src/engine/timer.rs)），周期为 1 除以恢复量，出生时先等满一个周期（27BCFC0–27BD028）。单位存活时，每次更新在状态之后、能力冷却之前推进它（27C3530、27BF374），每次到期加 1 点 HP 并结转余量，一帧可以多次。满血时照样到期，不积攒。入场中和晕眩的单位照常恢复；敌人在离场当帧先恢复再离场；已死亡或离场的单位不恢复。恢复直接写 HP，不经过伤害结算，只在 HP 改变时记一条 `recover`。干员的最大生命（属性、信赖、潜能和模组之和）超出 FP 范围时按 `maxHp` 拒绝，否则满血时再加 1 点会溢出；增益把它提到 2147483647 时不检查，溢出后 HP 为 0 而没有 `hp_zero`，随包数据到不了。增益改变恢复量或最大生命时见「增益」。例如每秒 1 点时第 30 次更新首次恢复，每秒 80 点时各帧依次恢复 2、3、3、2 点。

抓取 70-p54 第 1 局的敌人证实了周期、每帧点数、结转的余量和满血不积攒，raw 完全一致：每秒 150 点的 UID 95、115、124 每帧 5 点，余量每帧多 135；每秒 200 点的 UID 121 周期 21474836，余量由 7165212 依次变为 14323624、21482036、7165612，恢复 7、7、6 点（自 seq 343702）；UID 95 从 F1819 起满血，F1847 受伤（seq 233702），下一帧恰好恢复 5 点（seq 233813）。只有静态依据和测试的是：每秒 80 点及更低的恢复量、最大生命的比例部分、恢复量不大于 0、入场中、晕眩和离场当帧的恢复。

**时序。** [player.rs](../src/engine/battle/player.rs) 在阶段 2 先自然回费再更新卡牌。回费用 PrecisePeriodicTimer，周期须大于 42950 raw；减步长后剩余严格小于 42950 才加费并结转余量（0x27343A8、0x3E6F3CC）。到上限重置整周期，满费时不计时。再部署等待精确比较 ≤ 0。玩家被标为不活跃（`mark_player_active`，26CCB9C）的帧中，费用和卡牌都停住，他的单位也不更新（26D946C–9564、29D63F4）；阶段 5 的操作和重试、阶段 7 的出怪和施放协程不看这个标记，照常进行（26D9618、26D9764），只有静态依据和测试。阶段 5 先重试再处理新到期操作，时间门为 FP(stamp) ≤ fixedPlayTime + D/2 + 42950 raw（0x270B904–94C）。失败不阻塞后续操作，SKILL 也一样；成功部署清理此前同签名的失败撤退。部署先撤退目标格上的干员，再检查名额、地块、卡状态和费用（270BC8C–BE40、2787990–7A50）。地块的 `advancedBuildableMask` 是干员须满足的条件，准入的干员只满足位 1，掩码含其他位即不满足（2BEF1B0–1D8）；含这种地块的关卡照常加载。检查没有副作用，任何一项不满足都只留待重试，但已撤退的干员不恢复。全部通过后分配新 UID、初始化、出生、扣费、转 USING。准入预制体以动画长度为速度，出生时间归一到 1 秒，次帧起阶段 3 更新，第 31 帧进 IDLE。

**名额。** 已占名额是登记表中占名额的干员数，不另设计数器：原生在出生登记时加、回收注销时减（2BD442C–4668、2BD467C–48BC），剩余数为 max(0, `characterLimit` − 已占)（26CC324）。敌人、投射物等其他对象不计。预制体的 `_occupiedRemainingCharacterCnt` 为 0 的干员不计入，部署时也不要求空位（279C27C–2B0、2D8D90C–54）；475 个干员预制体中有 12 个为 0，已导出的 20 名都为 1，因此为 0 的情形只有静态依据和构造记录的测试。各项资源的释放时刻不同：

| 资源 | 归属 | 阵亡 | 撤退 |
|---|---|---|---|
| 地块、卡牌 | 卡牌状态 `State::Using` | 阵亡当帧阶段 3 | 当时 |
| 阻挡 | `Character.blocked` | 阵亡当帧阶段 3 | 当时 |
| 名额、UID | 登记表 | 约 1 秒后阶段 7 回收 | 当时 |

因此满员时阵亡，名额到回收才空出，其间的 SPAWN 逐帧被拒，回收的下一帧阶段 5 由重试部署；撤退则同一输入阶段即可补位。未满员时，阵亡干员的地块在回收前就能再部署。原生 80-p55（`.agent-tools/probe/p55-native/raw/80-p55`）与此一致，测试见 [capacity.rs](../tests/stage_cases/capacity.rs)：

| 情形 | 原生记录 |
|---|---|
| 满员时阵亡 | 第 0 局的 SPAWN 从 F3800 到 F3895 共 96 次被拒，剩余名额都是 0，不部署也不扣费（seq 316913–328572）；F3895 阶段 7 回收并注销（seq 328580），F3896 阶段 5 部署并扣费（seq 328713–328758）。 |
| 撤退 | 第 1 局的三次撤退都在同一输入阶段内注销并退还名额（seq 561846、687522、728390）。没有录到同一阶段内随后成功的部署：满员的那次对照中，SPAWN 先于撤退处理，被拒后在下一帧成功（seq 687500–687742）。 |
| 阵亡后的地块 | 第 1 局的 (3,5) 于 F3865 阵亡（seq 749103），F3866 阶段 5 在同一格部署成功（seq 749219–749265），早于原单位 F3895 的注销（seq 752566）。 |

**干员预制体字段。** 引擎固定按以下取值执行，其他取值在带阵容的运行加载时按字段名拒绝：`_motionMode`、`_blockMode` 为地面（0），`_ignoreBlockMode`、`_useSpecificDeadAnim`、`_preprocessData` 为 0；`_buildCondition` 除 `buildableType` 外为默认值，即不叠放、不依赖宿主范围、没有额外条件。可部署的地块取 `buildableType`（1 近战位，2 远程位，3 两者），与职业无关。`_preprocessData` 为 1 时，单位若有 UnitDataFlowConfig，会由它改写技能行的黑板和范围（2B5FD20–6C、2A56E88）；未导出的干员中有 56 个为 1，已导出的 20 名都为 0。

**结束。** 撤退退还实付费用乘预制体的 `_withdrawCostRecoverRatio`（0 至 1，先锋为 1，其余已导出的为 0.5），向下取整，至多为首次部署的费用（`0x2B60750`–`A8C`，93-p56b seq 611760–611830），原因 4，当帧停机、卡进冷却、回收。再部署价为基础费 × min(2, 1 + 0.5 × 已结束次数)，截断。敌人漏怪原因 1，回收延迟由 OnReset 写 1 秒（0x2B87378），非预制体字段。_OnUnitDestroyed 在 0x2A36148–1B0 先转 Enemy 再验证，干员不改敌人计数。满费后消耗再恢复、同格自动替换、三次及以后定价仅有静态依据和场景测试，不算原生校准。

## 阻挡与普攻

**输入。** [combat.rs](../src/stage/prefab/combat.rs) 在关卡准入时检查出怪模板的模式 0，在带阵容的运行入口检查敌人和干员的全部模式。单位从模式 0 开始，天赋可以改变干员的这一模式，见「天赋」；开始的模式或模式 0 不能执行就拒绝该单位；其他模式不能执行时照常加载，只保留原因。模式的 `_animatorHooker` 会替换动画键（`0x2BC4B08`），见「动画键」。已用槽位接纳 MeleeAttack 和 RangedAttack：一个或多个目标的普攻、事件驱动前摇、默认搜索与半帧冷却重置、无主动增益、零随机出生延迟；敌人的 `_combat` 还接纳 EmptyAnimatedAbility，见「空能力」；干员的 `_attack` 还接纳 RangedHeal 和 Heal，见「治疗」。其他类按类名拒绝。激活状态分两项检查，都按 `m_IsActive` 拒绝：

- 初始化。能力和触发器的对象及其上级（模式对象在内，根对象除外）在预制体中须全部激活。单位先初始化全部模式，再切换到默认模式（2BCA488、2BCA4F4），初始化用到 `Awake` 绑定的引用：触发器的选择器（2B497CC）、选择器的范围（2B18FF4）、能力的行为列表（2695598，2687674 读取）。从未激活的对象没有执行 `Awake`（Unity 的规则，未采集），不能正常搜索或施放。根对象由对象池激活。
- 施放。客户端施放前查能力对象的 `activeInHierarchy`（268D9CC、268D708），而其他模式的对象是关闭的（2BCF608、2BCBB70），因此能力不能位于 `_modes` 中另一个模式的对象之下。触发器没有这项检查，初始化后位于别的模式之下也照常搜索。

干员普攻的 `_selector` 可以为空，也可以就是其触发器的选择器：后者在施放时再搜索一次（2694514），规则相同，结果也相同（94-p56c 第 1 局 seq 529374–529387）；是别的选择器则拒绝。其余能力须为空，只有攻击的 CastSkill 必须有。空阵容不执行攻击，可缺少 Spine 动画或使用未支持的动画设置。非空阵容中，敌人的两个槽都可以为空，也可引用不同能力，例如 `enemy_1003_ncbow_2` 移动时射击、被阻挡时近战。`_combat` 为空的敌人不能被阻挡，见「阻挡资格」。准入的预制体中 `enemy_1008_ghost`、`enemy_1026_aghost`、`enemy_1053_norgst`、`enemy_1053_norgst_2` 两个槽都为空，但仍缺烘焙记录，不能带阵容运行。干员的每个模式都须 `_combat` 为空，与 `_attack` 相同也不行：不为空时，原生中阻挡着敌人的干员由 ATTACK 进入 COMBAT（状态 3，2B7390C–1C），直接取被阻挡的敌人为目标而不搜索（2B71710、2B678A4），本版没有这个状态。现有七名干员的全部十二个模式都为空。敌人的两个槽可以相同。

**动画键。** 片长、OnAttack 时刻和枪口按动画键取，只检查能力实际播放的键，报错写明该键（如 `Combat.events`）。每个键须在 `_animations` 中恰有一行，不循环，速度为 1；`animName` 为空时取键名。片段须同长，每面一次 OnAttack 且不晚于片尾，发射投射物的还要枪口；OnStart 等其他事件不算，能力不听它们。只有共用的 AnimatedActionToOwnerAbility 可以没有 OnAttack，见「共用能力的施放」。状态改变时替换攻击动画的键另须无事件，见「动画事件」。能力播放自己的 `_animKey`，上下方向键须为空。模式的 `_animatorHooker` 在该模式期间替换单位所播的键（`0x26F2320`–`98`）：为空，或是 SimpleUnitAnimatorHooker 且 `_excludeAnimKeys`、`_disableSwitchSettings` 都为空，此时取第一个 `fromAnimKey` 相同的一对，只替换一次（`0x26B297C`）；「动画事件」对状态各键的要求落在替换后的键上，例如风丸模式 1 的 Idle 和 Die 须看 `Idle_B` 和 `Die_B`。替换能力所播的键的钩子不准入，路径为 `_modes[i]._animatorHooker`。干员的皮肤须恰有一行 Born，播 Start，不循环，速度为 1：没有这一行的干员进入 BORN 时当场落位（`0x2B70D78`–`EC4`、`0x2B5E158`），本版没有这一支；20 个皮肤都有。空 `_animKey` 不播放动画（`0x306C66C`、`0x306B3BC`），除 EmptyAnimatedAbility 和治疗自己的技能外，只在同一对象挂有 NoPreOneshotAnimation 的敌人上准入，它播放 `_animWithPre` 或 `_animNoPre`（`0x31121F8`–`0x31129A4`）；`enemy_1010_demon` 属于这种。损坏的 `_animations` 行只在单位播放该键时拒绝。事件和枪口的面须为敌人的 Default，或干员的 Front 与 Back，其他面不算。受击挂点在同一面的所有动画中须是同一个点，两面可以不同：流星正面的高度为 `3fd82d86`，反面为 `3fd82d88`；芙蓉为 `3fe66669` 和 `3fe66668`。命中取当时显示的那一面，不舍入。只有正面才有的片段（如 Die 和可颂的 Skill）只要求正面。装配在一个单位的全部模式内按路径 ID 去重：两个槽或两个模式引用同一组件时只有一个能力或触发器，槽位只存下标（[ability.rs](../src/entity/ability.rs) 的 `AbilityId`、`TriggerId`、`Mode`）。部署高台另读 map_camera_views/summary.json 中小写 levelId 对应的 _debug.highlandHeight。

**选敌。** 搜索只有一条路径：[target](../src/engine/battle/target/mod.rs) 中的触发器、选择器和范围，干员和敌人共用。类、字段和顺序都读预制体，按类名查 [registry.rs](../src/parts/registry.rs)，与投射物、伤害类型和施放者是不是干员无关。单位初始化时，先按模式的次序重置各模式的触发器，再重置能力自己的选择器，最后是光环；两处共用一个组件时以最后一次为准（2BCA558）。没有登记的类按类名拒绝：

| 规则 | 来源 |
|---|---|
| 什么时候搜 | SelectorTrigger 默认每 3 帧一次，`_overrideSearchTargetTick` 不小于 0 时用它，0 就是每次都搜（2B48130）；TileTrigger 每 5 帧（2B4AF84）。少于 `_minTargetNum` 个就算没有；`_keepTarget` 为 1 时，原来的目标还在名单里就不换（2B47030）。GroupTrigger 问它的子触发器，全部或任一（2B461CC）。NeverTrigger 从不。AlwaysTrigger 没有目标，攻击用它时拒绝（等 T8）。 |
| 先取阻挡列表 | 类为 BlockedOrAdvancedSelector（2AC5EC0）。没有阻挡任何单位的直接搜索。 |
| 找自己、按生命比例、找格子 | SelfSelector 只给出自己；AdvancedSelectorWithinHpRatio 和 …InBb 另按生命比例筛（2ABE3B4、2ABE970）；TileSelector 按地块的类别、高低、可部署和可通行选格子（2B2D1E4），给 TileTrigger 用。 |
| 目标条件 | 选择器的十八个字段与节点的 `_targetOptions` 读成同一组条件（[options.rs](../src/engine/battle/target/options.rs)）：阵营、行动方式、类别、单位类型、不可选中及其例外、对友方不可选中、免治疗、排除的标志和职业。见「目标资格」和「阵营资格」。 |
| 优先 | 类为 SecondaryFilterAdvancedSelector 时，`_secondaryFilter` 为 0 则飞行目标优先（2B19C08），为 1 则攻击方式 `applyWay` 含远程（位 1）的敌人优先，为 5 则不含的优先（2B19B58），这两种只准入选敌方的干员，其余等 T8。为 2 则带 `_filterTag` 标签的优先（2B7F9D0），全文相同才算；为 3 则带 `_buffKey` 增益的优先；为 4（`_buffKeyPairs`）拒绝。标签取敌人数据的 `enemyTags`，未定义或为 `null` 则没有标签（2B7FA5C）。先按「顺序」排好，再从头逐个把符合的目标与前面第一个不符合的对调（2B1956C–F0），所以取多个目标时，其余目标的先后会被打乱。 |
| 顺序 | `_postFilter` 按编号查表，登记了九种：0 先登记的在前（2B03E4C、2B7CBE4），2、3 按生命比例（3 不要满的，见「治疗」），4 仇恨从高到低，6 先飞行再按仇恨（2B05058），8 先按当前防御从高到低再按仇恨（2B04DF8），11 离参照近的在前，14 随机，27 先按舍入为整数的重量等级从高到低再按仇恨（2B08048）。其余编号拒绝。带第一项的精确比较第一项；第二项的步长按编号查固定名单，4、6、11 为 0.1，其余为 0.001（85EDA84、2B02084）。`_sortByTauntAtLast` 为 1 时先按 128 个取，再按嘲讽从高到低稳定排序，最后截断（2B021AC）。`_excludeOwner` 为 1 时去掉自己。 |
| 数量 | `_limitTargetNum` 为 0 时是 128 个，不读黑板（2AB6D2C）。为 1 时是黑板的 `_maxTargetKey`（没有就取 `_maxNum`）加上 `_maxTargetExtraKey`，各自向下取整，夹在 0 到 128（2AB6C78）。`_limitedMaxTargetNumToBlockedCnt` 为 1 时再与当前的可阻挡数取小，至少 1 个，与正在阻挡几个无关（2AC5EC0、2BF911C）；`_allowZeroBlockCntLimit` 为 1 时可以是 0。没有自己 `_selector` 的能力只打触发器的那一个目标。 |
| 黑板改的条件 | `_targetOptionHookedKeys` 列出的 `ignore_target_free`、`only_ignore_some_of_target_free_case`、`abnormal_flag`，黑板有就换掉选择器的（2AB6E38）。 |
| 范围 | 选择器同一对象上的第一个范围组件（2B18FF4）。AutoLoadBoxRange 用范围编号的格子，没有编号或编号未知时用自己的碰撞体（2A942E8）；ConstBoxRange 和 PhysicsRange 用自己的碰撞体；CircleRange 用同一对象上的圆，半径见下；LiteCircleRange 按单位表比距离，不经过碰撞体（2AAAA44）；GlobalRange 是全部单位；GridPositionRange 是写明的格子（2AA25B4）；EmptyRange 没有单位。物理的几种与目标的圆形碰撞体测试重叠，收满 128 个就停，再按 UID 排序（2A99E38）；重叠超过 128 个时留下哪些没有录像，这里留 UID 最小的。范围在 `_bodyTransform` 或 `_directionTransform` 之下才随朝向转（27B6B48、27B6C30）。 |
| 受击范围和迷彩 | 目标自己登记了限制者时，要它放行，`_ignoreHitRange` 为 1 则不问（2B2608C）。敌方的迷彩单位不选，`_forceIgnoreCamouflage` 为 1 则可以，但触发器的附加校验仍拦下它（2B49858）。 |

近战或远程本身不决定任何一条规则。目标条件和顺序与能力的类无关；是否排除免治疗的单位看能力的用途（2B25814–2C），不看阵营。较早导出的七名干员中，斑点、泡泡、`char_201_moeshd` 和 `char_226_hmau` 的模式 0 是 BlockedOrAdvancedSelector 且只选地面，巡林者是 SecondaryFilterAdvancedSelector，杜林和 `char_210_stward` 是 AdvancedSelector，后两者可选飞行目标。敌人只在 MOVE 且未被阻挡时搜索（2B9DF58）。

仇恨取原生公式，`weight` 为其相反数，小者优先：

| 目标 | 仇恨 |
|---|---|
| 敌人（2B7A124） | clamp(−距出口估值, ±1e8) + 嘲讽 × 1e8 |
| 干员（2B65E74） | clamp(建造序号 + 建造时刻的秒数 × 1000, 0, 3e8) + 嘲讽 × 3e8 |

嘲讽取最接近的整数，恰在中间时取偶（27B49F0、99E9BB8）。建造序号是该干员在当帧的第几个（`s_buildCountInOneFrame`，26D938C 每帧清零，2B5F124 加一），因此嘲讽相同时后部署者优先。嘲讽为 0 的干员先于同嘲讽的中立敌人；嘲讽 1 的中立敌人先于嘲讽 0 的干员；嘲讽 1 的干员只让位于嘲讽 4 以上的中立敌人。距出口估值沿游标找下一移动检查点，按格子路径距离加后续路段和格内方向投影（2975568、2981F34）。

比较（85EDA84）按两个 `weight` 的绝对值分三种：都小于 1,000,000 时，各除以 FP(0.1f) 向下取整再比较，整数距离在桶边界处不能改成乘 10；都大于时先比整数部分，相同再比余数的桶，嘲讽不为 0 的目标属于这种；其余（一大一小，或恰为 1,000,000）直接比较。所得两数之差的绝对值小于 42950 raw 即为相等（99EA090），相等时 UID 小者优先（27C49B0）。

准入的单位中建造序号没有近似。增益改变干员的嘲讽时，无论数值是否变化，都用当时的序号和原来的建造时刻重算（2B6A628、2B6A6BC），所以建造之后的帧里序号从 0 数起。活动专用的仇恨偏移（27C5004）没有来源，不建模。以上公式中，嘲讽不为 0、干员与中立敌人同时在范围内两种情形只有静态依据和测试；嘲讽为 0 的情形由参考记录覆盖。

规则还没有接上的选择器和触发器字段取非中性值时按字段名拒绝，写明等哪个任务：`_abilityInputTargetAsSortSource`（T8）、`_useTTree`（T12）、TileSelector 的特殊地块、地块黑板和排序（P6）。技能增益的 `durationKey` 只能为空、`duration` 或 `stun`，否则按该字段拒绝。

圆的半径（2A9BA08）：给出的值为负时用碰撞体自己的半径；否则 `_scaleble` 为 1 的是碰撞体半径乘它，为 0 的就是它。给出的值依次来自：敌人的 `rangeRadius`，没有定义为 −1，定义为 0 就是 0（2B7F2F4）；其他单位为 −1（2BCA1DC）。模式的攻击黑板有 `range_scale` 就乘上去（原值为负时直接用它），有 `ability_range_radius` 就换成它（2BCA688–748）。干员技能只用自己黑板的 `ability_range_radius`，没有为 −1（2A518FC）；天赋用自己黑板的 `range_radius`，没有用单位的（2A7819C）。`_extendable` 为 1 的范围随 `ability_range_forward_extend` 前伸：方框只动前端，取整格（2AB0130），圆直接加在半径上（2A9B880）。

碰撞体的要求：

| 名称 | 要求 | 原生行为 |
|---|---|---|
| `CircleRange` | 范围对象及其下级的第一个碰撞体须为圆，否则谁也选不到 | 收集该对象及其下级的碰撞体（2AB1124、2A9B784–85C）。 |
| `m_LocalScale` | 圆就在范围对象上时可以缩放，其他碰撞体不可以；AutoLoadBoxRange 和 ConstBoxRange 总是不可以 | 半径和方框按世界尺度取（2A99C1C–CAC、2A9AB60–ABB0）。 |
| `m_LocalRotation` | 圆就在范围对象上时不检查，其他碰撞体不可以旋转 | 方框取世界坐标的边界。 |
| `m_Offset` | 圆的不起作用，除非同一对象上有 CircleColliderOverlapFixed；LiteCircleRange 总是计入 | 2A99E38、2A9AAAC、2AAAD14 |

范围对象的位置不影响范围，因此不检查：每次搜索先把范围移到施放者的地图位置，之后还原（2AB0530–548、2AB05B8），技能的根对象在挂到干员时已重置（2B6C90C）。`_useBlackboardRangeId` 为 1 时，黑板的 `range_id` 换掉范围编号（2AB32FC）。这些条件只有静态依据，没有采集过改动后的预制体；准入的单位全部满足。

**目标资格。** 分两层。范围搜索、阻挡、施放效果和伤害都要求目标存活，即状态机在运行且 HP 大于 0（`alive`；27AEE6C、2A9A53C、2B802A4、2694700、27AA010）。范围搜索另对异阵营目标查 `isTargetFree`（`located`；2B212A8、2B25648–5C、27B5118），同阵营不查：未落位、已消失，或带 TARGET_FREE、INVINCIBLE、INVISIBLE、TOWER_TARGET_FREE 之一的单位不能选；其中本版只有未落位、已消失和 INVINCIBLE 会出现，后两者另由触发器对同阵营隐藏，见「免治疗、免阻挡和无敌」。干员在 BORN 状态结束时才落位（2B70F14、2B711B0），敌人出生即落位（2B87538），因此射手看不到入场中的干员，而阻挡和近战不受此限：入场中的干员照样阻挡敌人、被它攻击和受伤。STUNNED 不在上述标志中，眩晕单位仍可被选中和命中。采集的 2,178 个范围候选中，状态有记录的 1,598 个全部符合：13 个处于状态 7 的干员均被拒，其余 1,585 个均通过，其中一个是眩晕的敌人。另 580 个是未记录状态的召唤物和装置，10 次被拒都在同一召唤物出生后的 30 帧内。

**阵营资格。** 实际阵营与对象类型、`PlayerSide` 相互独立。搜索只看阵营，不看目标的实现类型（ConvertSideType 2BF7634，表 9ED6DB0）：`_targetSide` 为 2 时，友方选敌方，敌方选友方或中立，中立选敌方；为 1 时只选与施放者相同的阵营，包括施放者自己；近战取阻挡列表时原生不复查此项（2AC5EC0、2B2608C）。阻挡不用选择器的阵营，见「阻挡资格」。中立单位尚不准入。客户端 2.8.01 的 R8-2 原生录制确认了换算表、运行时阵营，以及平民在阻挡范围内被掩码拒绝、不进入干员的索敌候选；近战取阻挡列表不复查阵营只有静态依据。录制中远程敌人会攻击平民；这里的搜索同样会选中中立阵营的敌人对象。它在 30-p50 中优先平民是因为选择器带增益键，不是普通仇恨顺序。

**阻挡资格。** 谁能阻挡谁与攻击目标无关。阻挡者给出 `blockSideMask`：干员恒为敌方（2B5C934），不随自己的阵营或选择器改变；在不能阻挡的地块上谁也不挡（`Character::blocks` 为 `None`），搜索周期照走。敌人作为阻挡者由规则 21 拒绝。候选依次检查（2BB2744、2BB29B8、2B80034、2B80204）：

| 次序 | 条件 |
|---|---|
| 1 | 是敌人对象，且阵营在掩码内 |
| 2 | 没有阻挡者 |
| 3 | 在阻挡距离内 |
| 4 | 存活 |
| 5 | `hasCombat`：当前模式的 `_combat` 非空（2B7BA98、2BC3FF8），且没有异常标志 20 |
| 6 | 不免阻挡（`Enemy::block_free`，2B802DC）：没有 `Flag::BlockFree`，也不在失衡中 |
| 7 | 移动方式等于阻挡者的 `blockMode`，干员为地面（2B80320） |

异常标志 20、同样免阻挡的标志 33 和 41（27B56C0）、特殊阻挡条件（2B8055C）没有来源，不建模。不合格的候选不占阻挡数，仍可被攻击。

`hasCombat` 只在建立阻挡时和 `CombatWrapper` 选能力时查询（2B802C4、2B9EE2C），切换模式不解除阻挡（2B882B0、2BCEE24）。被阻挡的敌人切换到 `_combat` 为空的模式后留在 COMBAT，不施放；阻挡解除后的下一次状态检查回到 MOVE（2B95298–32C），再下一次更新才移动或选敌。已被阻挡但尚未离开 MOVE 时切换也一样：仍进入 COMBAT 等待（2B91D90–DBC、2B94CE4–D14）。切回有 `_combat` 的模式就在下一次更新施放，不算首次攻击（2B95380）。

阵营掩码有 30-p50 的采集佐证，距离、次序和容量由参考回放覆盖。`hasCombat` 一项见 60-p53 第 1 局（`sub_05-1-1`）：三个 `enemy_1008_ghost`（UID 156、184、192，`_combat` 为空）走进容量为 2、当时没有阻挡敌人的 UID 88 的阻挡距离，存活时共检查 25 次，`hasCombat`（2B7BA98）都为假，都不能阻挡，也始终没有被阻挡（首次为 seq 522790、543684、556303）。它们都在阻挡距离内死亡（seq 525886、545571、557426），没有录到走过阻挡者。上述切换只有静态依据和测试。

**阻挡数改变。** 增益可以修改 BLOCK_CNT，取值按中点取偶取整（27B43A4、2700408）。数值一变就核对已阻挡的体积（2BB24D0）：超出时从最后阻挡的敌人开始逐个释放，直到装得下（2BB10CC）；乘以 0 即全部释放。风丸的 `kazema_stand[block_zero]` 在启用的当下释放所有敌人（100-p57-k，seq 87678、615834）。数值恢复时不立即搜索，等下一次搜索周期（seq 166664、755123）。敌人的体积是另一个数，不受影响（2B7B4FC）。

**时序。** [block.rs](../src/engine/battle/block.rs) 在干员自己的 P3 状态和冷却更新后搜索，部署次帧起每三次更新一次，含 BORN。地面距离平方 ≤ f32 位型 3efffebd，按 floor(FP(d²)/FP.EN3) 再按 UID 升序，跳过装不下的候选。体积来自非负 blockVolume，否则用预制体值。等桶及混合体积只有静态依据和测试（2B010A8、2B8690C）。注册后按最小间距 0.5 和碰撞偏移确定落点，P1 在 FP(0.2f) 内插值。敌人 MOVE 在自己的 P3 进入 COMBAT，保留速度、继续更新游标。撤退在 P5 清列表；已施放的敌人等结束才恢复移动。

**普攻。** 播放参数、冷却、当前施放和施放帧都归能力（`Ability`），单位不另存。[attack.rs](../src/engine/battle/attack.rs) 由状态选槽位：敌人在 COMBAT 用 `_combat`，在 MOVE 搜索和 ATTACK 用 `_attack`，干员用 `_attack`，或替换它的技能能力（见「技能」）。施放和结束只处理给定的能力，协程和动画事件也带着该能力。先看所选能力的冷却余量是否严格小于 42950 raw，再给已装上的每个能力，即当前模式的能力和正在替换普攻的能力，各扣一次步长，只跳过施放帧为当前帧的能力（27C36B0、268AD10、3E6E984），其他能力不计时；清理时施放帧随施放一起清除（268AEE8）。周期为基础时间除以 clamp(攻速,10,600)/100。动画时长倍率为周期秒数除以片长，下限 0.1、非负上限由预制体给出；时长为片长乘倍率，播放速度为倍率的倒数（306C4B4–5D8）。NoPreOneshotAnimation 的能力没有自己的片段，施放时长等于周期（306C37C）；所播片段另按该组件的 `_maxAnimScale` 缩放，没有 0.1 下限（31126A8–3112738），速度再限制在 [0.01, 100]（2692C24–44，经 26958E0 读取）；播放自己 `_animKey` 的能力在 306B3D8–3F0 直接用倍率的倒数，不受此限。进入 COMBAT 当帧的施放和从 MOVE 进入 ATTACK 的施放是首次攻击，播放 `_animWithPre`；在 COMBAT 中等冷却后的施放和连发播放 `_animNoPre`（2B94CF8、2B95380、2B9F600）。

**一次施放的目标。** 一次施放持有一列目标；单目标的普攻就是只有一项的情形，没有另外的路径。

| 环节 | 规则 |
|---|---|
| 选择 | 普攻在施放开始时选定。攻击的 CastSkill 在事件到来时才选（2696368–9C）：开始后进入范围的会被攻击，离开的不会。干员的普攻有自己的选择器时，`_selectTargetTiming` 可以为 1：施放仍由触发器找到的目标发起，事件到来时再选一次；发起时的目标只要还活着，就留在名单里，不在其中时顶替最后一个，无论它是否还在范围内（`_alwaysIncludeTarget`，2694688–4824）。因此单目标的这种普攻只在目标死亡后才换人。 |
| 阻挡者 | BlockedOrAdvancedSelector 先按阻挡列表的次序取被阻挡的敌人，不再查范围和阵营，但跳过无敌的（2ABDF1C、2B2608C）；不足数量时再从范围内按「选敌」的顺序补足，不重复（2AC66A4–6794）。 |
| 逐个生效 | 按列表次序，每个目标轮到时只查是否仍存活（2693824）。前一个目标死亡不影响后面的；施放中途结束则停止。每个目标记一行 `effect`。 |
| 每次施放一次的 | 攻击回复的 SP（2692534–90）、冷却、收尾动画和结束回调，与目标数无关。 |
| 没有目标 | 普攻以原因 3 结束，冷却清零（2696404、269675C），事件到来时才选的也一样。`_allowNoTarget` 为 1 的照常放完，SP 不退；先找目标的技能退还 SP，见「技能」。 |
| 附带的增益 | 逐个目标先加增益再结算伤害（29EC388、29EC2C8），因此同一击就按降低后的防御计算。投射物在命中时加上，与发射者是否离场无关（29EEDE8）；天赋附加的则随来源离场而失去。 |

依据：94-p56c 第 4 局 F1440 的施放在 F1457 才选目标（seq 2584312–2584350），六个中取五个；第 3 局 F1525 的命中先加 `shotst_s_1`，防御 50 的敌人因此损失 1563368098304 raw（seq 1601986–1602001）；阻挡者取两个目标见 94-p56c 第 1 局 F1800（seq 536954–536979）。无敌的跳过、目标中途死亡、发射者离场后的增益只有静态依据和测试（[target_tests.rs](../src/engine/battle/target_tests.rs)、[targets.rs](../tests/stage_cases/targets.rs)）。

**空能力。** 客户端在 COMBAT 中施放 `_combat` 所引用的能力，不看类名（2B94E20、268D79C）。EmptyAnimatedAbility 与普攻同属 AbstractAnimatedAbility，朝向、冷却、半帧重置、晕眩、卸下和 `_endAnimKey` 的规则相同，共用字段的要求也相同，不同之处如下：

| 项目 | 规则 |
|---|---|
| 位置 | 只准入敌人的 `_combat`。`_attack` 可以为空，也可以是另一个普攻，两者各有冷却。飞行的敌人到不了 COMBAT，从不施放。 |
| 目标 | `_selector` 须为空。这时 `_selectTargetSource` 为 1 或 2 都只留下输入目标，且须存活（2694688）；生效时目标已失效则以原因 3 结束（2692750）。 |
| 效果 | 没有事件动作和投射物动作（3015D18、3015C98），不伤害、不发射，但仍是一次生效，轨迹记 `effect`。 |
| 空 `_animKey` | 不播放动画，正在播放的片段继续（306B2E4、306B3C0）；施放时长为攻击周期，不受 `_maxAnimScale` 影响（306C37C）。 |
| 非空 `_animKey` | 与普攻一样播放片段，时长为缩放后的片长。 |

它同样最多等 OnAttack 一个施放时长，再生效，再等余下的时长（306EE90–EEA0、306EB98、306E1AC）。设周期为 n 帧：P3 于第 C 帧施放，C+n−1 的 P7 生效，C+n 的 P7 结束并在结束回调中重施；P7 于第 C′ 帧施放，C′+n 生效，C′+n+1 结束。模式切换后，若旧模式的片段仍在播放且事件未到，该事件会提前结束等待，生效随之提前，结束帧不变；已经过去的事件不再触发。中途失去阻挡时，敌人留在 COMBAT 直到施放结束（2B95274–98）。

不播放片段的能力不需要任何动画行或烘焙事件。只有一项限制：若有可读的 Idle 行，其片段须无事件，因为施放期间播放的是 Idle。Move 和 Stun 的片段若有事件，晕眩打断后留下的监听会多收到一条 `anim_event`，模型不检查也不记录。

没有抓取录到敌人施放 `_waitForAttackEvent` 为 1 的这个类，以上帧数由指令推出。旁证来自 30-p50 第 1 局的 UID 50：等待事件的 SpawnToken 于 F875 的 P7 施放，周期 3 帧，F879 结束；`_waitForAttackEvent` 为 0 的 EmptyAnimatedAbility（能力 62，干员）于 F876 施放并在当帧 P7 记 `effect`，F1026 结束并重施，F1176 结束。

**动画事件。** 动画归单位（`Unit::playing`），监听归能力（`Ability::listening`），两者都不随施放协程结束。

- 动画：施放从头播放所播片段，累计时间越过事件时间时通知一次（27044B8–2704524）。施放结束播放能力的 `_endAnimKey` 时（见「收尾动画」），或状态一改变，就换成下表的动画，同时换掉烘焙事件表（270267C、2704DB8），旧片段的事件不再到来。新片段若有事件，留下的监听会收到它，因此带阵容的运行要求有能力播放片段的模式：表中的键各恰有一行，片段存在且无事件（缺少的 Move 和 Stun 除外），否则按键名拒绝。`_mixSettings` 的一项在两个片段之间插播另一个，或者对 `illegal` 的一对不播后一个（26BB868）；两者按片段名而不是键比较，`acceptAllSource` 不看前一个。只有这个单位在运行中两个片段都会播放时才拒绝，路径为 `_mixSettings`：算上状态的六个键（Born、Default、Die、Idle、Move、Stun，各取该模式的钩子替换后的键）、这个模式和序号更小的模式的能力所播的键，以及技能攻击所播的键。现有可带阵容运行的单位全部满足。

  | 时机 | 播放的键 |
  |---|---|
  | 施放结束 | `_endAnimKey`，条件见「收尾动画」。 |
  | 进入 IDLE（干员）、COMBAT（敌人） | Idle（2B713A8、2B94CA8）。 |
  | 进入 MOVE，离场 | Move，没有时 Idle（2B82258、2B93F64–70）；离场时速度为零也播 Idle（2B93F04–64）。`_useSpecificReachExitAnim` 已由准入规则 10 排除。 |
  | 进入晕眩 | Stun；没有时敌人停止动画（2B955AC–650、26B8368），干员播 Die（2B74B28–54）。 |
  | 死亡 | Die（2B930C4、2B7209C）。 |
  | 进入 ATTACK | 不播放，由随后的施放播放。 |
  | 进入 SKILL（干员） | 不播放（2B74160，起手动画已拒绝）；离开时进入 IDLE。没有收尾动画的能力被技能打断后，旧片段因此继续。 |

  干员露出反面、而反面没有要播的片段时，播放它会立即强制转到正面（26A62DC–63F4、27B64AC），受击挂点随之改变。加载时要求 Die 和 Stun 都只有正面；可颂的 Skill 也是（92-p56a 第 0 局 seq 121295–121304）。

- 监听：施放把能力唯一的 `_OnReceiveEvent` 委托登记到单位的 `onceEventsMap`（306ED34）。收到事件，或等待到时协程恢复（306ECD8），才会注销；停协程不注销（306EB94 为空）。因此晕眩或模式切换在事件前打断施放后，监听仍在，由该单位下一次 OnAttack 触发，不论哪个能力在播放。它只多一条 `anim_event`，不发射、不结算、不结束施放。
- 次数：每个事件码的监听是 HashSet（9A2D5BC），触发时逐个调用一次，随后清空（6DDCE94、9A2D70C）。同一能力再次施放仍是一条；两个能力都在等就是两条。单位重置时清空（27BF9A4），不带给复用同一对象的下一个单位。

原生采集的 2,049 次施放（10 份抓取，有同局重复）中，62 次在事件前结束：51 次因单位死亡或撤退，该单位之后没有任何 `anim_event`；10 次的能力不等事件；1 次是 30-p50 第 1 局 UID 50 的 SpawnToken，F875 施放，F879 等待到时，F892 的事件只有正在施放的另一能力收到，与到时注销一致。1,984 条 `anim_event` 都在自己的施放内，每次至多一条。另一次抓取 55-a 第 3 局（干员 UID 123，`char_284_spot`）录到了留下的监听：F907 的近战（能力 12）在 F912 被技能打断，自己的事件没有到来；切换模式后 F914 施放治疗（能力 13），F931 的事件由 12 和 13 各收到一次（seq 699082、699083），F932 只有 13 生效。F1664 的近战在 F1665 被晕眩打断，F1701 由同一能力重施，F1717 只收到一次（seq 783441）。

**收尾动画。** 有两种，互不相关：能力自己的 `_endAnimKey` 在施放结束时播放，NoPreOneshotAnimation 的 `_endAnim` 在片段播完后播放。

`_endAnimKey` 由 AbstractAnimatedAbility.OnCastEnd 播放（306B73C，306BB34 从头播放），所有原因的结束都经过它，先于结束回调的重施和状态改变。能力播放它要同时满足：

- 键不为空（306B900）。
- 单位可以使用能力，本版即没有晕眩标志（306B924、27B12D8）。
- 冷却没有走完，或施放时长小于周期（306B934–B9F4）。时长等于周期且余量小于半帧减容差（71,582,720 − 42,950 raw，99EA408）时，冷却在此之前已经清零（306BBB0–BBDC），所以不播放；原因 3 的清零在此之后（268B8D0–E4），所以照常播放。

播放它就换掉了攻击片段，尚未到来的事件也随之消失。`_interruptAbilityOnDetach` 为 0 的卸下不经过 OnCastEnd，片段继续。带阵容的运行要求它为空，或在 `_animations` 中恰有一行，片段存在且无事件：缺行时客户端什么也不播，旧片段继续（26B89E0），有事件时留下的监听会收到。`_downEndAnimKey`、`_upEndAnimKey` 须为空，`_onlyPlayEndAnimWhenIsLastAbility` 须为 0。50-refs、55-a、56-b、57-refs 中能判定的 1,347 次施放结束全部符合这些条件，例如 55-a 第 3 局 F912 先播 Idle 再记原因 1 的结束（seq 697451、697452）。晕眩、死亡、撤退和离场时随后的状态改变本来就会换掉片段，重施也会；只有切换模式，以及正常结束或丢失目标时恰有另一能力的监听在等迟到的事件，才看得出差别。

`_endAnim` 不影响时长、状态和伤害。原生播放片段后等待其缩放后的时长（31128CC–D4），到期的 P7 若 `_endAnim` 非空就以同一速度播放它（31128F8–2980）；施放结束或能力卸下时取消该协程（311258C–A0、3112270–8C）。能力只等一次 OnAttack，收到后即注销监听（306EB98），施放时长在开始时已定，因此模型不播放它。不满足以下条件的输入按 `_endAnim` 拒绝。预制体上，它须为空，或在 `_animations` 中恰有一行，片段存在且无事件，能力也不发射投射物（换动画会重置枪口，270267C）。带阵容的运行还按该敌人的攻击时间检查 OnAttack 先于收尾动画：等待 n = max(1, 就近取整(缩放时长 ÷ 帧长)) 次 P7（26F9884），施放帧的 P7 计入，此前动画只走了 n−1 步，事件须已触发。该协程先于施放协程注册（OnCastStart 在 26961C4 首段内，26FAECC 执行首段后才注册），即使与生效同在一个 P7 且先执行，事件也已收到，伤害帧不变。例如 demon 基础攻击时间 0.6 秒、攻速 600 时周期为三帧，F29 施放，F30 事件，F31 生效，F32 结束；0.4 秒时拒绝。P9 从施放帧开始推进动画，累计时间严格大于事件时间才触发（27044B8），P7 协程等待事件或超时，效果后按剩余时长就近取整等待。结束先停该能力的施放协程（268B8A0、268AF70），再由单位当时的状态执行回调；P7 新注册的协程不在当次快照内。结束时若冷却余量已低于阈值，回调可直接重施，先记新 `cast` 再记旧 `cast_end`。

**结算。** P7 近战物理伤害为 Q32.32 的 max(攻击−防御, 攻击×FP(0.05f))，不取整。剩余 HP 小于 42950 raw 则置零，有 `Flag::Undeadable` 的单位则至少留 1（见「不死」），真实变化按写回后减写回前。近战、投射物和治疗共用一条结算（`BattleController::settle`），结果是公式值、真实变化和取消原因；被取消的命中见「免治疗、免阻挡和无敌」。HP 写入内同步进入死亡、打断自身施放、释放阻挡、停机、移出波次名单，不扣生命。DestroyEntity（2D8DFFC–2D8E034）对死亡和漏怪延迟 1 秒回收，撤退立即回收。回收前仍有状态 −1 的更新。

**取消与重施。** 前摇结束时目标已失效，不发射也不伤害。原因 3 在首发前清零冷却（269290C、268AC50、268E3C4），干员结束回调随即搜索；有目标就在同一 P7 重施，否则退出攻击。敌人的 ATTACK 不在结束回调中连发，只有 COMBAT 连发；冷却先检查后扣。ATTACK 施放期间被阻挡不改变任何事，施放照常完成：第 F 帧结束，F+1 回 MOVE，最早 F+2 进入 COMBAT 并施放，只看 `_combat` 自己的冷却。

**双槽实测。** `57-refs` 第 1 局（`main_04-02`）带阵容。轨迹记录状态、施放和效果；同局原生日志的 `choice`、`castSlot` 和 `playKey` 分别给出所选槽位、施放的能力和播放键。`10-r0-rtB` 第 0 局虽是同一关，但没有部署干员，不能验证双槽攻击。

| 敌人 | 原生记录 |
|---|---|
| `enemy_1003_ncbow_2`（UID 318） | F2685 进入 ATTACK，用 `_attack`（能力 110）射击。F2696 被 UID 321 阻挡，F2701 收到动画事件，F2702 仍向原目标 316 发射弩箭。F2715 正常结束，冷却还剩 6012958720 raw；F2716 回 MOVE，F2717 进入 COMBAT，用 `_combat`（能力 109）近战攻击 321，F2733 生效。 |
| `enemy_1010_demon`（UID 278） | F2143 进入 COMBAT 时播放 `Attack`，随后 F2203、F2263 连发都播放 `Attack_NoPre`（seq 539872、544637、550588）。 |
| `enemy_1011_wizard_2`（UID 279） | F1366、F1487、F1608 从 ATTACK 施放，F1729、F1850、F1971 从 COMBAT 施放。两个槽引用同一能力 38，均发射法术弹。 |

`57-refs` 第 0 局（`main_01-01`）的 `enemy_1028_mocock`（UID 113）也共用能力 173：F2662 从 ATTACK 施放，F2744 从 COMBAT 施放。

**增益。** `BattleController::add_buff(目标, 来源, Buff)` 给在场干员或存活敌人加一个增益，返回 `BuffId`；`remove_buff` 按 ID 移除一个，`remove_buff_by_key` 按添加顺序移除目标上有这个键的全部增益（RemoveBuffs 274EAF8，274ED24–28），都返回当时是否存在。同键的一个失效后下一个就生效（2742010），轮到它时才失效，所以其间属性、HP 和冷却随它改变一次，HP 的改变写 `recover`；93-p56b 第 0 局 F4499 的斑点（128）有两个 `spot_t_1`，一次都移除。遍历开始后才加上的同键增益留下；单位死在其中时，其余的由 Clear 失效。`BattleController::operators` 列出在场干员的 ID 和所属成员。实现见 [buff.rs](../src/entity/buff.rs)（类型和公式）、[battle/buff.rs](../src/engine/battle/buff.rs)（增减和计时）。技能自己的增益也走这里，见「技能」；天赋的增益见「天赋」。

*有效值。* 单位的 `Attributes`（[attributes.rs](../src/entity/attributes.rs)）保存出生面板 `raw`、修正者和缓存；战斗经 `Unit::get` 读有效值，它变脏后第一次有人读才重算（26F537C）。某项的有效值为 clamp(((出生值 + ΣADDITION) × max(0, 1 + ΣMULTIPLIER) + ΣFINAL_ADDITION) × ΠFINAL_SCALER)（26FFE48），全程 Q32.32，限制与加载时相同；`ModifyAttributeDataRangeOverride` 可以换掉一项的上下限，没有给出的一端取回 C.1 的值（26FCC70），清除后恢复（26FCE20）。FINAL_SCALER 的值不小于 0 时就是因子，小于 0 时因子为 1 加该值（41559CC）；同一增益的因子先相乘，再乘进总积（274015C）。乘法每步截断，所以各增益的次序有影响：原生为每个属性保存一个增益的 HashSet，按位置从小到大枚举（26FFFB4、8DB4E54–EB8）。移除空出的位置由后加的增益占用，最后空出的先用（6EE2C7C–CB0、6EE5338–5364）；集合清空后从头开始；扩容不改变位置（6EE50AC–C4）。`Modifying` 重现这一次序，时长仍按添加顺序递减。倍率来自 binary32，因此攻击 1000 加 0.5 和 0.3 得 1800.0000119。

*更新范围。* 增减一个增益只处理它涉及的项：先登记或注销全部项，再按槽号从小到大逐项标脏并立即执行该项的依赖更新，然后才轮到下一项（26FD710–7A0、26FF0C8–158、26FCB8C、27C383C）。因此依赖更新读后面各项时，干净的得到旧值，早先已脏又没人读过的得到新值。层数改变时先全部标脏，再逐项执行依赖更新（2700FB0）。例如同时改变攻速和基础攻击时间时，剩余冷却先换算到新攻速的周期，再换算到最后的周期。数值没变也执行。没有增减时不重算。

| 属性 | 依赖更新 |
|---|---|
| 最大生命 | HP 改为 HP ÷ 旧最大值 × 新最大值（27C3B24–78），归零则当场死亡，有 `Flag::Undeadable` 则至少为 1；再按恢复量处理。HP 不大于 42950 raw 的单位不算存活，既不按比例改变，也不恢复（27BD47C–48C）；恰好 42950 raw 不算死亡（27BDA70），单位仍在场，可以加减增益和切换模式。 |
| 攻击、防御、法抗 | 无，用到时读取。 |
| 嘲讽 | 敌人无，用到时读取；干员重算仇恨，见「选敌」（2B6A6BC）。 |
| 阻挡数 | 干员当场放开超出的敌人；增益收到 `ON_BLOCK_CNT_CHANGE`（2B6A6F4、2B88770）；敌人自己的阻挡数为 0 时脱离阻挡（2B887A0–C4）。 |
| 攻速、基础攻击时间 | 已装上的能力更新周期和播放速度，剩余冷却按进度换算：进度 p = clamp(1 − 剩余 ÷ 旧周期, 0, 1)，新剩余 = 新周期 − p × 新周期（306ADD0、3E6EDCC）。不论是否正在施放；已就绪的仍就绪。没有装上的能力不变，装上时才用新周期（268AEE0、306B2DC）。 |
| 每秒恢复、按最大生命的恢复 | 先结算已到期的恢复，再保留已过时间换成新周期：新剩余 = max(0, 新周期 − 已过时间)（27C3B7C–C38、3E6ED00）。恢复量不大于 0 时计时器失效，再次为正时等满一个周期。 |
| 技力恢复、技力恢复倍率 | 保留已过时间换成新周期（27C3ADC–B10、27C6624）。 |
| 元素上限 | 每种元素改为 现值 ÷ 旧值 × 新上限，旧值不含敌人级别的附加值，新上限含（`0x27C3978`）；再按恢复量处理。 |
| 每秒元素恢复 | 与每秒恢复相同，每到一期五种元素各加 1（`0x27BF4FC`）。 |
| 穿透、重量、推力、费用、状态抗性、元素抗性、爆发恢复速度 | 无，用到时读取。 |

还没有读取处的属性不能由增益修改，`ATTRIBUTES` 的 `missing` 写明等哪个任务。

*施放中改变攻击时间。* 本次施放的时长在开始时存下（+140，306B4C8）：正在播放的片段、待到的事件和结束帧都不变，下一次施放才用新值。结束时的半帧清零比较的是存下的时长和当前周期（306E368–B8）。

*时长。* 从目标的下一次更新起，在状态检查之后、恢复和冷却之前逐帧减步长，减后不大于 0 即结束，没有容差（27C3614、2744640–2860）。因此 1 秒的增益经过 31 次状态检查：30 步后还剩 4096 raw。可被抵抗的增益每次减去步长 ÷ max(0.001, 面板的槽 26 × (1 − 异常抗性))，单位被减速时再乘减速系数，但减速模板自己不乘（27448A0、2740A64）。`statusResistable` 为 YES，或为 AUTOMATIC 且直接带有标志 0、16、41、43 之一的，可被抵抗（274A910）。异常抗性是它直接带的各标志中最大的一个，由节点 `UpdateAbnormalResistanceModifier` 给启用中的增益写入（31C11EC、274AA64）。这几条只有静态依据和测试。同一次更新中按添加顺序逐个计时，到期的立即失效，不影响后面的增益计时。`lifetime` 为空则一直持续。目标死亡、撤退或漏怪时，停机之后、解除阻挡之前清除全部增益（27C03AC–C0），旧 ID 此后不移除任何东西；来源离场不影响增益，来源只写入轨迹。增益的 UID 由控制器按添加顺序从 1 计数。

*结束。* 增益结束时属性更新两次。第一次在失效时（MarkFinish 274199C 经 OnDisable 27443B0）：移出各属性的集合并更新，键、标志和属性值从此不算。第二次在收尾时（OnFinish 27445D8）：再次调用 RemoveModifier，集合中已没有它，但它涉及的各项仍从小到大各更新一次（26FF118–158）。两次之间、收尾的先后如下：

| 结束方式 | 失效 | 收尾 |
|---|---|---|
| 到期 | 计时减到 0 时（2744640–285C） | 同一次更新，单位的全部增益计时之后、恢复和冷却之前（2759FF0、274DA1C、274E85C、275AAE4） |
| 按 ID 或键移除 | 调用时（274E910、274ED24） | 该单位的下一个收尾时机，见下表 |
| 单位死亡、撤退或漏怪 | 停机之后（275AAD4），按添加顺序逐个 | 紧接各自的失效（275AAE4） |

收尾是 `BattleController::finish_buffs`（`_CheckFinishedBuffs` 274D7E4）。除前两行由引擎直接调用外，它由事件带来：`BattleController::raise` 按事件表（[buff_event.rs](../src/engine/buff_event.rs)）决定遍历之后总是做、有监听者才做还是不做，没有监听者也走这一步。下表是会影响结果的时机；其余见表后。

| 时机 | 单位 | 原生调用 |
|---|---|---|
| 一次更新中全部增益计时之后 | 自己 | 2759FF0 |
| 新增益分配和编号（274D5F4–608）之前，含技能的增益和模式天赋的增益；被拒绝的增益不触发。收尾使单位回到默认模式时，默认模式天赋的增益因此编号在前 | 目标 | 274D540 |
| 结束带标志的增益时，在它的属性更新之后 | 自己，不含这个增益本身 | 276CFB8（26FF17C） |
| 带标志的增益开始生效时，在它的属性更新之后；接替同键的增益时，前一个因此当即收尾 | 自己 | 276CFB8（26FD7C4） |
| 干员的 BORN 结束 | 自己 | 275D01C、275D3D0 |
| 干员 HP 归零，在状态机离开当前状态之前；敌人和撤退没有这一次 | 自己 | 275DE8C（2B64B54–C8） |
| 施放开始；技能给自己加增益的施放在付 SP 之前，替换的普攻在付 SP 之后 | 施放者 | 276B3CC、27652D0 |
| 施放生效，目标仍存活时，在 `effect` 之前 | 施放者 | 2769688 |
| 普攻或技能的施放结束，在半帧清零之前，不论原因 | 施放者 | 2768A28（2693114） |
| 计算伤害，公式值为 0 也一样；治疗不经过 | 来源；缓存攻击力的投射物为发射者，即使命中不记来源 | 2764548（2BF87C8、2734B8C）；27640A4（2BF8B68） |
| 受到不为 0 的伤害或治疗，在检查标志和写 HP 之前；「抵消致命」的治疗除外 | 先目标，后来源 | 275E61C（27AA09C）、275F82C（27AA114） |
| 部署、击杀和撤退改变费用之前 | 费用的来源干员 | 275F82C（2B608AC、26D47F4、26ED2F4） |
| 被推动而进入失衡，在解除阻挡之后；由失衡的免阻挡标志引起，OnEnterUnbalancedState 只在有动作时收尾（276E044） | 自己 | 276CFB8（26FE1F0、26FD7C4） |
| 离开失衡，在写状态之前 | 自己 | 276CFB8、276DBE0（2B97BEC） |
| 失衡中贴着高地地块，这次更新没有离开失衡 | 自己 | 276D82C（2B98348） |
| 开始或解除阻挡 | 双方 | 276D36C（2B8084C、2B80EAC、2B67FBC） |
| 对局结束 | 每个存活的单位 | 275E214（26D36F4） |

近战和投射物共用结算的两行：来源是施放者或仍存在的发射者，已回收的发射者为空，没有来源的收尾；攻击力在这些收尾之前读取（2BF8748、2735BB4），收尾不改变它。治疗在计算时关闭事件（2735BE8–F0），所以为 0 的治疗不触发任何一方，为 0 的伤害只触发来源。返还费用时收尾先于对金额的检查（26ED2F4、26ED310），返还 0 也一样。

因此两次更新之间不会有伤害、治疗或施放。以下调用不影响结果：

- 同一步中已有上表的收尾先执行：OnApplyingModifier、OnTakeDamage、OnAppliedModifier、OnBeforeTrySetHpZero（目标）；OnAfterCalculateDamage、OnOutputDamage、OnAfterOutputDamage、OnTargetKilled、OnOutputAtkOrHeal（及 EachSpell）、OnAbilityCastOnTarget、OnAfterAttack（来源）；技能开始、付 SP 和施放结束时的其他事件（施放者）；OnOwnerBlockModeChanged（干员更新中，在 2759FF0 之后）。
- 只在有增益为该事件配置了动作时才收尾，而本版支持的模板（见「天赋」）在下列事件上都没有动作：如 OnUnitSwitchMode、OnOwnerHpFull、OnBeingCalculateDamage、OnApplyingSkippedModifier（275F168）、OnBeforeTargetApplyModifier、OnAfterOutputHeal、OnBeforeAbilitySpellOn、OnAbilityInterrupted、OnProjectileBorn、OnProjectileHitTarget、OnOwnerRootTileChanged、OnDirectionChanged、OnOtherBuffStart。
- 单位的状态机已停止（OnOwnerFinish）或还没有增益：OnOwnerBorn、OnOwnerPostBorn，以及部署扣费，其来源是刚出生的干员（2787BCC）。自然回费直接改余额，没有来源（2734274）。
- 事件不会发生：OnProjectileSelectTargets 只由 HitBehaviour 触发（2EAB66C、2EABB38），导出的投射物中只有 `projectile_chr_toddi_s2_splash` 有这个组件，没有运行发射它；浮空、束缚、法术回路、重生、隐匿和各特殊模式。

*失效当中。* MarkFinish 先停用增益（2741AA4），再标记它已结束（2741AAC），使由它派生的增益失效（2741ABC），最后让同组的下一个生效（2742010）。停用使属性从小到大逐项更新，一项引起的事做完才标记下一项（26FD770–A0、26FF128–58），最大生命在最前。所以最大生命的改变使 HP 归零时，由此发生的死亡或抵消（见「抵消致命」）全部在这个增益标记结束之前，并且看到它后面各项的旧值：

- 其中的收尾不处理这个增益，它等到之后的下一个收尾时机；它持有的模式也到那时才切回，默认模式天赋的增益因此编号在抵消的新增益之后。
- 写入归零的 HP 之前，其他已失效的增益先收尾（276BC5C，在 27BD9DC 之前），它们的第二次更新不影响写入的 1 点 HP。
- 增益开始时引起的抵消，其各行都在这个增益的 `buff_on` 之前，因为 NewBuff 最后才返回；若因此死亡，`buff_on` 写在 `hp_zero` 之前，好让它的 `buff_off` 有对应的行；这是模拟器自定的次序。
- 嵌套在计时或按键移除的遍历中时，内层遍历用外层的同一份名单（8C9C594、8C9C9D4）。因此单位若死在这样的遍历中，遍历开始后才加上的增益没有 `buff_off`。

以上各条除同一份名单（93-p56b 第 4 局 seq 1718166）外，只有静态依据和测试；到期和移除走同一条路（274485C、274E910、274ED24）。

一次收尾处理全部已失效的增益，从最后添加的到最先添加的（`GetInversedEnumerator` 8C9C8FC、86C471C）。第二次更新不总是没有效果：按进度换算在周期小于 2 秒时可使剩余冷却差 1 raw，HP 比例在最大生命小于 2 时可少 1 raw，不会因此死亡；第一次更新使恢复点到期时，第二次发放它。单位离场时逐个增益照样更新两次，只是 HP 因停机不变（27BD47C）。

*拒绝。* 以下输入返回 `BuffError`（键、字段、规则），不改变任何状态；目标不在场则 panic。

| 字段 | 规则 |
|---|---|
| `key` | 须为一个不含空白、控制字符和 `^` 的词。目标已有同键增益，或阵容（技能、天赋、特性、共用能力、光环、治疗和命中附带的增益）能给这样的单位同键增益时拒绝，不论现在是否已给：原生的叠加方式取决于增益的类型和优先级，这里只实现天赋用到的一种，见「天赋」中的同键增益。 |
| `lifetime` | 须不小于 42950 raw，或为空。原生以 `IsZero` 判断初始时长，更短的在启用之前就结束（273E870–8A4、274D72C）；计时中的余量没有这一容差。 |
| `modifiers` | 单位有可执行的模式，其中的攻击带 `_endAnim` 时，不得改变攻速或基础攻击时间，其他属性不限。这样的单位始终使用加载时检查过的攻击时间（见「收尾动画」）。这样的单位只能是敌人：干员带 NoPreOneshotAnimation 的模式不能执行，技能用到这样的模式或自己的能力带它时，加载即按名拒绝，所以技能自己的增益不必再查。 |

*依据。* 进度换算有三处抓取，raw 完全一致：周期由 10737418240 变为 5153960960 时，60-p53 第 0 局的剩余冷却由 6442455040 变为 3092378543（seq 81683、81701），55-a 第 3 局由施放后第 64 帧的余量变为 755918469（seq 775207），70-p54 第 0 局在施放仍在进行时由 8303605760 变为 3985730924（seq 81438）。两次更新见 70-p54 第 0 局 F1414 的到期（第一次 seq 81434–81438，第二次 81451–81453，其间技能切换了模式，因此第二次作用于新装上的能力，冷却仍为 0）和第 2 局 F950 的撤退（seq 448768–448774）。70-p54 第 2 局另证实：

- 施放中途攻速加 100，前摇中（UID 149，F551 施放，F552 改变）和命中后（UID 154，F822 施放，F839 改变）都不改变本次的生效帧和结束帧，下一次施放的周期和时长才是 2576980480（seq 423891、423989、426101，441962、442988）。
- 1 秒的晕眩在 F940 至 F970 的 31 次更新中由 4294967296 减到 0，其来源 F950 撤退，不影响它；F971 回到 IDLE（seq 448010–450031）。来源自己身上的无限增益随它在 F950 结束（seq 448768）。

其余只有静态依据和测试（[buff_tests.rs](../src/engine/battle/buff_tests.rs)、[tests/stage_cases/buffs.rs](../tests/stage_cases/buffs.rs)）：公式中除单个 MULTIPLIER 或 ADDITION 以外的部分、有效值的限制、FINAL_SCALER 的次序、多项同时改变时的次序、最大生命改变时的 HP、恢复量的改变、卸下的能力、重叠的增益、到期以外的收尾时机和多个增益收尾的次序，以及半帧清零比较的时长。

**晕眩。** 单位的任一增益带 `Flag::Stunned` 时，单位处于晕眩（`get_isStunned`，27B1394）；几个这样的增益重叠时，到最后一个结束为止。敌人数据的 `stunImmune` 为真时标志不起作用，见「免疫」。两帧之间加上的从下一帧起可见；同一间隔内加上又移除则不影响战局。标志有三处读取，互不替代：

| 读取处 | 规则 |
|---|---|
| 状态检查（P3） | 敌人在 MOVE、ATTACK、COMBAT 中先于阻挡、选敌和移动检查，进入状态 4（2B91CE8、2B92C54、2B9518C、2B954E4）；BORN 不检查，出生中的敌人先到 MOVE，下一帧才晕眩（2B912B8）。干员在 IDLE、ATTACK 中检查，进入状态 5（2B70AF4、2B74A40）；BORN 结束时直接由 7 到 5（2B71154）。清除后的第一次检查只回到 MOVE 或 IDLE（2B957A8、2B74CC4），下一次更新才移动、进入 COMBAT 或选敌施放。 |
| 阻挡资格（P3，状态和冷却之后） | 标志为真的干员解除全部阻挡（2B68DB4–CC），搜索周期照走但不阻挡（2BB14B0、2BB1654），BORN 期间也一样。它看标志，不看状态，因此干员回到 IDLE 的同一次更新就能重新阻挡。被解除的敌人按失去阻挡者处理：施放结束才移动。 |
| 结束回调（多在 P7） | 标志在状态检查之后才设置时，当帧的效果照常，但施放正常结束或丢失目标时不连发（27B167C）。干员若冷却已好则当帧回到 IDLE，不消耗搜索期限（2B67A04、2B73B94–C20）；敌人留在 COMBAT。下一次状态检查才进入晕眩。 |

进入时先以原因 1 结束施放，再写状态（2B73D54、2B92DB4、2B95448）：前摇中没有效果（监听留下，见「动画事件」），后摇中不再结算，已发射的投射物照常命中；冷却保留余量，从打断当帧起继续扣。晕眩的敌人不移动，速度和避障计数不变；游标和检查点等待继续（2B8D6D0），P1 的阻挡位移走完。已有的阻挡保持，未被阻挡的可以被阻挡（2BB2744）。

原生 30-p50 第 1 局有两次敌人晕眩：UID 49 在 F773 由 1 到 4，位置和速度不变，F804 由 4 到 1，F805 才搜索并迈步；UID 119 在 F2829 先记原因 1 的施放结束（冷却 4151803904 不变），再由 3 到 4，F2860 由 4 到 1。该局不能由模拟器回放，比较的是同一顺序的场景（[tests/stage_cases/stun.rs](../tests/stage_cases/stun.rs)）。干员晕眩见 55-a 第 3 局的 UID 123：F1665 先记原因 1 的施放结束（冷却 5153960960 不变），再由 2 到 5、播放 Die、解除全部阻挡（seq 775508–775513）；F1695 的状态检查之后标志才清除（seq 780454、780455），即 1 秒的时长；F1696 由 5 到 1，同一次更新重新阻挡三个敌人（seq 780613–780634）；F1701 冷却就绪，搜索期限仍是晕眩前的 1667，当帧施放（seq 781315–781321）。场景测试逐帧重现这一顺序。BORN 中的晕眩和标志晚于状态检查的情形只有静态依据。

**免治疗、免阻挡和无敌。** 三个标志同样由增益给出，免疫见「免疫」。原生逐处直接读取标志，下表是模型内的全部读取处；其余调用者是未准入的能力、选择器、装置或动作。

| 标志 | 选目标 | 阻挡 | 结算 |
|---|---|---|---|
| `HealFree`（7，27B5A68） | 用途含 HEAL 的选择器不选它（2B25814–2C），普攻照选 | 不读 | 治疗取消，原因 0（27C1908–34），「抵消致命」的治疗除外 |
| `BlockFree`（3，27B56C0） | 不读 | 敌人不能被阻挡（2B802DC），已被阻挡的在自己的更新中释放（2B8D5E4）；干员解除全部阻挡（2B68DA4）且不阻挡（2BB1640），与晕眩相同 | 不读 |
| `Invincible`（5，27B5934） | 异阵营由 `isTargetFree` 排除（27B5278），同阵营由触发器的 `_IsHiddenToOwner` 排除（2B495CC、27B592C），因此也不被选为治疗目标；阻挡者跳过它，取下一个阻挡中的敌人（2AC7710、2ABDF1C），一个都没有才搜索范围 | 不读 | 伤害取消，原因 1（27C4670–94）；治疗照常。带此标志的攻击者通不过受击者的 `VertifyTarget`，不会被其后的 `CreateBuff` 加增益（2B2565C，见「天赋」） |

- *取消。* 公式值照算，HP 不变，没有 `hp_zero`，`damage` 行的 `delta` 为 0，其后是 `cancel` 行（29D0300，27AA140–144）。投射物的停止、回收和 `impact`（结果仍为 1，29E2490–2504），以及施放的后摇、结束和重施都不变。原因 0（NONE）也是取消，不表示成功：免治疗用它，公式值的绝对值小于 42950 raw 的命中也用它。后者在入口就被拒绝（27AA040、29CEF28–78），先于全部标志和目标的事件，因此对无敌的单位也是 0，也不触发收尾；法抗、防御和 5% 下限照常计算，例如攻击力 858993 raw 的下限为 42949 raw。
- *闪避。* 目标的增益可带 `Evade` 节点（31D8BF4）：不是治疗、类型在 `_damageMask` 内且未被取消的伤害，按 `prob` 用 `randomImp` 判定一次，成功则以原因 2（MISS）取消。它在受击回复 SP 之后（27C46DC、27C46FC），所以闪避的一击仍给 SP；无敌先取消，不给 SP 也不抽数。判定（Dice，3B38E30）在概率不大于 1e-5 时不抽数，否则抽数不大于概率 + 1e-5 即成功，都是 f32。多个增益按 UID 依次判定，成功后的不再抽。没有 `prob` 时概率为 0。55-a 第 3 局的 38 次抽数和 8 次闪避与模拟器的值、顺序逐位相同（[talent_tests.rs](../src/engine/battle/talent_tests.rs)）。
- *进行中的施放。* 生效时只查目标存活（26946F8–2704），不再查这些标志：前摇或飞行中出现的标志只在结算时起作用，下一次搜索才换目标。敌人在 COMBAT 直接取阻挡者（2B94D1C），因此继续攻击无敌的阻挡者，每次都取消。
- *释放。* 敌人的释放在状态、增益计时和能力之后，游标之前；增益恰在这次更新结束就不释放。`ReleaseFromBlocker` 同时终止阻挡位移，停在当前位置（2B89CD4–D1C）；施放照常完成，然后回到 MOVE。
- *生命恢复。* 直接写 HP（27BF4D8），不受 `HealFree` 影响。

*强制缴械和友方不可选中。* 这两个标志也由增益给出，风丸的 `kazema_switchbegin` 同时带有它们。
- `ForceDisarmed`（18）使 `isDisarmed` 为真（27B1714），`canUseAtkOrCbt` 因此为假（27B167C）：不搜索攻击目标（2B67A04），触发器的计时也不动；处于 ATTACK 的干员在下一次更新中断施放并回到 IDLE（2B738C8；100-p57-k，seq 87732–87740，施放结束的原因为 1）。敌人的 COMBAT 和普攻不再选能力（2B9EE50、2B9DFD8），进行中的施放照常完成。技能只看 `canUseAbility`，不受影响；阻挡也照旧。
- `AllyTargetFree`（15）只在 `_VerifyAdvanced` 中读取，且只对同阵营有效（2B25728–50）：治疗不选它，全体光环不到达它，范围光环不进入它。范围光环只在接触开始时校验一次（3071648），所以被拒绝之后标志消失也不再进入；已经进入的不离开。

*免疫。* 一个标志有效 =（免疫计数不大于 0 且标志计数大于 0），或有效的组合推出它；组合有效 = 自己的计数大于 0 且免疫计数不大于 0（2700480、2700694）。所以标志的免疫挡不住组合带来的标志。计数来自启用中的增益和敌人数据的 12 个 `*Immune`；后者按层叠加，由最后一个定义它的层决定，各记一次永久计数（26FC7C8–84C）。被免疫的增益照常加上、计时、结束。

*标志的准入。* `FLAGS`（[flags.rs](../src/entity/flags.rs)）逐个列出 46 种标志，还没有读取者的写明等哪个任务，增益带它时按 `attributes.abnormalFlags` 拒绝；免疫、反制和组合都没有这个限制。新建增益时的反制、浮空、缚地和标志 30、37、38 的检查见 [P5_BATTLE_FRAMEWORK.md](../P5_BATTLE_FRAMEWORK.md) 第 11 章「建立」。

*回调。* 修正者登记或移除时，它的标志、组合、免疫、组合免疫逐位各通知一次，不看有效值有没有变（26FE084）。推动进入和离开失衡时，失衡状态作为修正者登记和移除 `BlockFree`（2B97550、2B97918、2B97CEC），也各通知一次。

*依据。* `HealFree`、`BlockFree`、`Invincible`、`stunImmune` 和取消都只有静态依据和测试（[tests/stage_cases/flags.rs](../tests/stage_cases/flags.rs)、[heal_tests.rs](../src/engine/battle/heal_tests.rs)、[side_tests.rs](../src/engine/battle/side_tests.rs)）：客户端没有只带其中一个标志的增益，没有抓取可以核对。为 0 的命中有旁证：56-b 第 2 局的 BossHudTrap（seq 470939）受到 0 点伤害，返回假，原因 0，HP 不变。取消的行形状另有旁证：55-a 第 3 局的八次未命中（原因 2，如 seq 709692）保留公式值 27917287840，变化为 0，HP 不变。

**抵消致命。** 请求会使存活单位的 HP 归零时，`BattleController::write_hp` 在写入之前发起 `ON_BEFORE_TRY_SET_HP_ZERO`（27BD59C–5E0、276B8F8），首个执行 `ConsumeTrySetHpZeroModifier` 的增益接下这次请求；遍历继续，但后面的增益不能再接。接下请求的增益是这次写入的返回值，按 UID 交给 `settle_zero`，不存在单位上。写入取决于请求是否已被取消，与由谁接下是两回事：

| 情形 | 是否取消 | 写入 | 接下者 |
|---|---|---|---|
| 没有增益接下 | 否 | 请求的 HP，归零 | 无 |
| 有增益接下 | 由它的节点取消（3279A20） | 此刻的 HP 加请求的变化（32799F0、27BD5E8–60C），至少为 1 | 该增益 |
| `Flag::Undeadable` | 否，节点返回假（327999C） | 请求的 HP，因标志至少为 1（27BD970） | 无 |
| 变化不超过容差（绝对值小于 42950 raw） | 从一开始就是（29CEF64–78） | 此刻的 HP，至少为 1 | 遍历中首个生效的增益，不论它有没有这个事件的节点（276BB88–A0）；没有任何增益有这种节点时不遍历，没有接下者 |

目前只有缠丸的模组有这种增益。`Unit::set_hp` 是唯一决定写入 1 或 0 的地方；有接下者时 `settle_zero` 随后发起 `ON_POST_TRY_SET_HP_ZERO`（27BDB0C–3C），没有 `hp_zero`、死亡、解除阻挡和卡牌改变。生命恢复只给存活的单位加 1 点（27BD514），出生时写入的是至少为 1 的最大值，两者都不是请求。治疗量溢出为负时按 0 计（29D0010），节点仍返回真。`gyuki_e_muso` 的节点依次为：

1. 已失效的增益此前已经收尾：命中时在 27AA09C，最大生命改变时在写入 HP 之前（276BC5C）。按此时的最大生命乘 `hp_ratio` 治疗自己（3260210），记一行 `damage`。节点的 `_skipModifierEvent` 在这个模板里为真：它设置共享标志 0x80（326040C–30），ApplyModifier 于是由 27AA080 经 OnApplyingSkippedModifer（27C12F8）直接到 27AA128，跳过 _OnBeforeApplyingModifier、OnOutputModifier 和 _OnApplyingModifier。因此 `HealFree` 不取消它，它也不使任何增益收尾。94-p56c 第 3 局没有带 `HealFree` 的情形，这一条只有静态依据和测试。
2. 新增益的最大生命和攻速生效，HP 按比例改变（`recover` 行），攻击周期和冷却余量随攻速换算。
3. 原增益结束并收尾。所以每次部署只有一次，再部署时重新加上。

之后才写这次命中的 `damage` 行，其 `after` 和 `delta` 含以上改变。请求来自最大生命的改变时次序相同，而正在失效的增益在这一切之后才算结束，见「失效当中」。

*依据。* 94-p56c 第 3 局的 UID 161（F1480，seq 1597946–1597980）和再部署后的 UID 321（F5428，seq 2112596–2112629）数值相同：HP 1398441381504 的单位受 2078764173120 的伤害，写入 4294967296，治疗到 18028554766464，最大生命变为 7211422014044，攻击周期 6442450944 变为 4955731495；此后第四次命中使它死亡一次（F1796、F5744）。[trait_tests.rs](../src/engine/battle/trait_tests.rs) 逐次比对两次部署的 13 次命中。100-p57-old 第 0 局的同两帧再次得到这些数值，并记下了节点的次序（seq 138902–138967、667881–667946）。94-p56c 这一局除光环的接触次序外整局相同，见「光环的进入次序」。增益收尾中的请求只有静态依据和测试。

**击杀费用。** 干员的一次结算使敌人 HP 归零时，敌人死亡并离开状态机之后、它的增益清除之前，来源身上每个 `ModifyCost` 节点各改变一次费用（27C0380、2763964），`cost`、`cost_mod` 两行早于这次命中的 `damage` 行（93-p56b 第 1 局 F1638，seq 516529–516561）。“来源”是上下文的来源栈顶，不是伤害的来源（27C0220）。栈顶为空或已回收、非致命的命中和别人的击杀都不给。

**不改变余额的费用变化。** 部署、撤退和击杀都经 ModifyCost。战斗已结束时它立即返回（`0x26D46AC`），所以终局帧里随后的击杀、撤退和部署不改变费用，它也不使来源的增益收尾（击杀事件自己的遍历仍会，`0x2763C80`），也没有 `cost`、`cost_mod` 行；这一帧的其他结算照常。变化为 0 时来源照常收到事件 8 并收尾，但不调用 SetCost，也没有事件 7（`0x26ED310`–`0x26ED31C`），只有 `cost_mod` 行；游戏模式或来源取消的也一样。自然回费直接调用 SetCost（`0x27343F0`），它在每帧中早于任何能结束战斗的步骤。以上只有静态依据和测试，没有录像。

**不死。** 单位的任一增益带 `Flag::Undeadable`（6，27B59DC）时，写入的 HP 至少为 1。原生的 `set_hp` 一律进入 SetHpInternal（27BD378），它把请求限制在 [有标志则为 1，否则为 0；最大生命] 内（27BD968–D8），模型中只有 `Unit::set_hp` 做这件事：

- *范围。* 伤害、最大生命改变和生命恢复都经过它，所以小于 1 的请求，包括 0 与 1 之间的，都得 1。结果不为 0，因此没有 `hp_zero`，不死亡，不解除阻挡，卡也不进入冷却。标志本身不写 HP：已经小于 1 的 HP 保持到下一次写入。
- *结算。* 命中照常：公式值不变，不取消，受击照样给 SP，`damage` 行的 `delta` 是写回后减写回前，HP 为 1 时是 0。
- *次序。* 增减一个增益时，标志先于属性改变（26FD3E0–434 和 26FD794，26FED98–DEC 和 26FF14C）。所以一个增益既有标志又改变最大生命时，开始时受保护，结束时不受保护。
- *绕过。* `force` 为真的写入不看标志（27BD628），例如原生的 `Entity.Suicide`（27B948C），模型中没有。撤退和漏怪不写 HP，照常离场。没有标志时才轮到抵消致命的增益，见下文。

94-p56c 第 0 局的 UID 12（幽灵鲨，二技能 7 级）有五次致命的请求，F2171、F2219、F2279、F2295、F2339：标志为真，下限和写入的值都是 4294967296，第一次的变化为 −46385789120，其余为 0，没有死亡，阻挡保持（seq 204953–221547）。标志结束后，F2413 的一次命中写入 0，死亡一次（seq 229620–229675）。0 与 1 之间的请求、最大生命改变和多个标志只有静态依据和测试（[buff_tests.rs](../src/engine/battle/buff_tests.rs)、[tests/stage_cases/undeadable.rs](../tests/stage_cases/undeadable.rs)）。

**推动。** `BattleController::push(来源, 目标, 力度)`（[push.rs](../src/engine/battle/push.rs)）对应动作 Knockback（327A3D8）的 `knockback[relative]`。由可颂的二技能调用，加载要求见「推动的增益」。

- *推力。* 等级为力度加来源的 `baseForceLevel` 减目标的 `massLevel`（27B4A7C、2B7A954），以 `pushForceZeroIndex`（3）加等级为下标查 `pushForces`：0、100、200、400、450、530、580，下标截到两端（2735E20）。推力为 0 时什么都不改变，调用者的晕眩和伤害照常（327A750）。
- *方向。* 从来源所在格心指向目标，归一化，与来源的朝向无关；目标转向来源（2B80F48）。
- *进入。* 速度加上 `方向 × 推力 × 0.5 × 0.02`，质量为 1；0.5 是 moveMultiplier。然后以原因 1 结束施放，写状态 9，解除阻挡。失衡中再次被推动，速度相加，0.1 秒的保护重新计时，不重新进入状态（462C414）。运动学刚体不受冲量（libunity 57EA30），仍进入状态。
- *减速。* 每次状态更新先令速率减去 `f32(9.81 × 0.5 × dt)`，下限为 0，方向不变（2B98500）。速率不大于 0.1 且保护已过，就在这次更新离开：晕眩中进入 STUN，否则进入 MOVE，下一次更新才迈步。
- *位移。* 物理阶段在世界坐标中以 binary32 计算：根位置加胶囊质心，加 `速度 × dt`，再减质心；减去地图锚点后舍入到四位小数，再作一次往返（2B98950；libunity 58E0A0–BC、58E1F0–228）。质心只影响 y 的末位，三种胶囊各有常量（`admission.rs` 的 `CAPSULES`）。
- *失衡中。* 不能被阻挡，不寻路，不搜索。增益照常计时，所以先被推动再晕眩，离开失衡时只剩余下的时间。游标照常更新：滑过检查点但没有到达，就走回去；某次更新时到达终点就离场，只是越过则不算（2B8D4C0）。敌人之间没有接触（ENEMY_COLLIDER 层不与自身碰撞）。死亡后不再滑动。
- *高地。* 高地地块有 1×1 的 BoxCollider2D（29993A4），与失衡中的胶囊碰撞。[contact.rs](../src/entity/contact.rs) 按原生的运算顺序移植 `b2World::Step`（libunity 58FCFC）中不旋转的胶囊对固定方框的部分：摩擦 0.4，无弹性，速度迭代 8 次，位置迭代 3 次，然后按撞击时刻分步。相邻地块各算各的接触，所以沿地块接缝滑动时会被下一块的角推开。接触只改变位置和速度，何时离开失衡仍由减速一条决定。
- *高地事件。* 在地面的敌人滑动中，胶囊外框与周围八格的高地地块相距不到 0.005 时，这次更新触发 OnCollideWithHighLand，除非它正要离开失衡（2B98348、2B97D2C）。它只收尾已结束的增益，不移动敌人。

*依据。* 规则读自指令，胶囊、刚体、图层和物理设置读自导出数据。抓取 92-p56a 的 34 次推动逐位相同：冲量、635 次减速、601 次物理更新的位置和速度，其中 102 次有接触。95-p56d 第 3、4 局的 9 次推动也逐位相同，139 次物理更新中 54 次有接触；第 4 局的 UID 199 沿 X 轴正对地块（F1875）。

| 接触 | 更新次数 | 测试（[push_tests.rs](../src/engine/battle/push_tests.rs)） |
|---|---:|---|
| 正对地块 | 2 | `a_push_straight_into_a_tile_ends_there` |
| 斜着撞上一条边 | 10 | `a_skewed_push_slides_along_an_edge_to_the_next_tile` |
| 沿边滑动 | 80 | 同上 |
| 碰到一个角 | 5 | `a_push_onto_a_corner_is_turned_back` |
| 同时碰到两块 | 5 | `a_push_between_two_tiles_touches_both` |

抓取没有覆盖的组合（从地块内部开始、三块以上）只与模拟器中运行的同一份 libunity 比较过：1,452 次推动、14,983 次更新，位置、速度和接触顺序全部相同。失衡免疫（UNBALANCE_IMMUNE，2B81064）没有来源，不建模。

**模式切换。** `BattleController::switch_mode(id, mode)` 把单位的当前模式改为 `_modes` 中下标为 `mode` 的一个，返回 `Ok(是否改变)`，模式不能执行时返回 `Err(原因)`（2BC7690）。技能的增益也切换模式，见「技能」；默认模式由天赋决定，见「天赋」。这两处的 `restartFSM` 为假，状态机不重启。调用返回时切换已完成：

| 对象 | 规则 |
|---|---|
| 旧模式的能力 | 逐个卸下（2BCB9F4）。施放中的能力先停协程、清施放：`_interruptAbilityOnDetach` 为 1 时以原因 1 结束并记 `cast_end`，为 0 时不记录（268A328–50、268A40C、268AEE8）。之后不再有效果和结束回调；已发射的投射物照常命中。尚未触发的监听留下，见「动画事件」。标志为 0 时旧片段也继续，状态检查（P3）之后切换且它的事件当帧到期时，当帧仍有一条 `anim_event`；标志为 1 时结束施放会播放 `_endAnimKey`，旧片段的事件不再到来（见「收尾动画」）。没有等到的监听由下一次 OnAttack 触发。 |
| 新模式的能力 | 逐个装上（2BCBB8C），周期取当前攻击时间，冷却归零即就绪（268A108、268AEE0），随后同一周期的 `ResetButKeepPastTime` 仍得零（3E6ED6C–DB4）。两个模式共有的能力也先卸后装，施放同样中断，同样就绪。没有装上的能力冷却停住。 |
| 触发器 | 选择器随模式更换。搜索期限归触发器，切换不重置（`Reset` 只在初始化时调用，2BCABF0）；两个模式引用同一触发器时共用期限，如 `enemy_1511_mdrock`。 |
| 天赋 | 旧模式的能力卸下之后，旧模式的天赋去掉自身增益，再去掉光环给出的增益；新模式的能力装上之后，新模式的天赋挂上自身增益（2BCBDC4、2A7838C）。技能增益在切换之后才记 `buff_on`，所以它的 ID 较小而记录在后。光环在下一次阶段 6 进入其他干员。 |
| 朝向 | 按最后一次朝向强制再转一次（2BC78BC），进行中的转身因此立即结束，例外见「转身」。敌人的左右不变。干员若露出背面而最后一次施放朝向侧面，则转为正面（26A6188–98）；普通转向时侧面保持原来的正反面（26A84B4）。 |
| 其他 | 生命、阻挡、阻挡位移、状态、游标、位置、速度和其他增益都不变。 |

`SwitchMode` 节点的 `_restartFSM` 为真时，切换之后状态机停下，再以同一状态重新开始（2BCEE24，100-p57-k F1069，`char_state` 为 1 → −1 → 1）：BORN 重新计时（2B5E044）；晕眩重播片段（2B74A40）；ATTACK 先结束替换普攻的施放（2B73C34），再搜索一次，有目标就施放，没有就回 IDLE（2B733B8）。目标已是当前模式时什么都不做。技能进入 SKILL 的干员不准入这个节点。

没有重启时，状态在下一次状态检查（P3）才反应。敌人在 ATTACK 中先回 MOVE，再下一次更新才搜索（2B92CD8–CF4）；在 COMBAT 中仍有阻挡者就当次用新模式的 `_combat` 施放，不算首次攻击，`_combat` 为空则留在原地不施放（见「阻挡资格」），没有阻挡者就回 MOVE（2B95298–388）。干员在 ATTACK 中当次用新触发器搜索，有目标就留在 ATTACK 施放，没有目标或搜索期限未到就按退出时间回 IDLE（2B73988–C20、2B47110–18，见「治疗」）。晕眩中可以切换，清除后按新模式重新选择。在一次更新中间调用时规则相同：阶段 7 之前切换，当帧到期的效果不再发生；之后切换，效果已经发生。

| 输入 | 结果 |
|---|---|
| 当前模式 | 返回 `Ok(false)`，不改变施放。原生比较的是模式对象（2BC7750–70），因此 `_modes` 中指向同一 UnitMode 的另一个下标也算当前模式。 |
| 不存在的下标 | 返回 `Ok(false)`，与客户端一样不做任何事（2BC7A1C–30）。 |
| 存在但不能执行的模式 | 返回 `Err`，内容是加载时保留的 `LoadError`，单位不变。客户端会照常切换。例如 `char_381_bubble` 的模式 1 的 `_animKey` 为空。 |
| 不在场的单位 | panic，与 `add_buff` 相同。 |

无阵容的运行中敌人只有模式 0。已导出的干员中只有 `char_284_spot`、`char_201_moeshd`、`char_210_stward` 和 `char_211_adnach` 有两个可执行的模式，第二个的两个模式都是同样的近战普攻，后两个的只有选敌规则不同，其他测试用真实记录改出第二个模式（[tests/stage_cases/modes.rs](../tests/stage_cases/modes.rs)）。

原生 55-a 第 3 局录到 UID 123 的两次切换，F912 由 0 到 1，F1663 由 1 到 0，`force`、`isInit`、`restartFSM` 都为假。它证实：

- 先卸下旧模式的能力再装上新的，切换内没有状态变化（seq 697464–697473、775205–775213）。
- 不在当前模式的能力冷却停住：能力 12 从 F912 到 F1663 一直是 4438133760，装上时归零（seq 697467、775210–775212）。
- 触发器期限不重置：触发器 6 到 F1664 仍是 910（seq 775357）。
- 阻挡不变（seq 775214）。F1663 切换后仍在 ATTACK，F1664 不经状态变化就用新模式施放（seq 775357–775364）。

两次卸下时能力都不在施放中，`_interruptAbilityOnDetach` 也都为 0，因此施放中卸下、该标志为 1、共用能力、强制转向、敌人的切换和目标模式不变时的返回仍只有静态依据。

**技能。** 手动技能由 SKILL 操作施放，自动技能自己施放，替换普攻的技能让自己的能力代替一次普攻。配置见「技能准入」。实现见 [entity/skill.rs](../src/entity/skill.rs)（SP 和效果的计时）和 [battle/skill.rs](../src/engine/battle/skill.rs)（请求、施放和替换）。每次部署都新建一个 `Skill`，SP 从 min(`initSp`, `spCost`) 开始，因此撤退和死亡之后什么也不留下。

| 状态 | 归属 | 写入 |
|---|---|---|
| SP 和它的计时器 | `Skill` | 出生、单位更新、攻击、受击、付费、退还 |
| 停止回复的标志 | `Skill.stopped`，即 `m_registeredAsModifier`（+C8） | 施放成功的最后一步设上，在付费之后，替换普攻的还在登记之后（2A4EECC–F4、2A527CC）；每次更新末尾和被替换的普攻归还时按是否生效重设 |
| 请求 | `Player.retry`，与部署、撤退共用 | 回放阶段 |
| 施放（协程） | 技能的能力（`Unit.strike`）的 `Ability.cast`，与普攻相同 | 付费时开始；给自己加增益的次帧阶段 7 结束或被打断 |
| 增益的效果时长 | 该能力的 `Ability.cooldown`，即它自己的计时器 | 付费时设为增益的时长，每次更新减步长 |
| 属性和模式 | 该干员的增益（`Buffs`） | 增益的开始、失效和收尾 |
| 当前的替换 | `Unit.replacement`（Character +3E0）；能力和触发器在单位自己的列表末尾 | 付费时登记，该次施放结束时归还 |

*SP。* 类型为时间时，单位存活时每次更新推进一次，在状态、增益和生命恢复之后、能力冷却之前，BORN 中也一样（27C3530、27C67AC；80-p55 第 2 局 seq 912851、912975）。计时器与自然回费同为 PrecisePeriodicTimer，周期为 1 除以（槽 14 乘槽 30），先等满一个周期。一次更新到期 n 个周期就一次加 n 点并结转余量，超出上限的不保留；n = 1 + max(0, ⌊−余量 ÷ 周期⌋)，42950 raw 的容差只用于第一个（3E6F40C、3E6F520）。生命恢复和自然回费则逐点循环，每点都有容差（27BF434–E0、27343A8–73441C）。满 SP、`increment` 为 0（27B0FA0）或停止回复期间，计时器既不推进也不重置。标志在更新末尾才重设（2A52CC4、2A58F3C），因此效果结束后的下一次更新才恢复回复；三场抓取中第一点都在效果结束后第 30 次更新到来。

*停止回复 SP。* 单位带 `Flag::SpRecoverStopped`（1，27B4ED0）时，时间、攻击和受击都不给 SP（27C6848、27C6484）。它来自任一增益，或生效中的技能本身（2A56300、2A53A68；`_allowSpRecoveryWhenAffecting` 除外），所以对它的免疫也让生效中的技能回复 SP。带 `Flag::SpModifyStopped`（29）时，未强制的 SP 修正一律无效，包括技能的扣费（27C27A8）：CastSkill 照样施放，替换普攻的技能则不替换（2A62D64、2A6F070）。计时器停在原处，标志消失后从那里继续：100-p57-c 第 0 局的 UID 15 在 F872 得到一点，F896 至 F926 停止，下一点在 F932，中间恰好 29 次更新（seq 26585、29131）。施放没有目标而退还的 SP 不受它影响（27C270C）。同一局 F813 的 `sp52` 是标志消失后的首次读取，不是回复：该级 `initSp` 为 1。

另两种类型每个事件加 `increment`，不超过上限，停止回复期间不加（27C63F8、27C6484）：

| 类型 | 事件 |
|---|---|
| 攻击 | 一次施放生效时，在发射之后，不在起手、也不在命中时；每次施放一次，不论目标数（2692590、27C6500）。前摇中被打断或目标已失效则没有，发射之后的事都不收回。 |
| 受击 | 一次伤害结算时，在写 HP 之前，所以致命的一击也算（27C46DC、27C2754）。被取消的命中（无敌，或公式值为 0）和治疗不算（27C6354、29CEE7C）。 |

*请求。* 与其他操作一起在阶段 5 处理，不满足条件就留待下一帧重试，没有任何效果和费用（270BF3C、26DD0A0、2B5FE18）。条件是：干员在场且存活，没有晕眩标志（27B5DB0），SP 不少于 `spCost`，技能不在施放或生效（2A53820、2688E94）。看的是标志而不是状态，所以晕眩在 F 帧的更新中到期时，F 帧就能从 STUN 进入 SKILL（2B74DE8）。

*施放。* 同一帧内的次序（71-p54c 第 0 局 F965–F967，seq 46343–46484）：

| 帧、阶段 | 动作 |
|---|---|
| F，阶段 5；自动技能为阶段 3 | `_switchToState` 为 1 时先以原因 1 结束正在进行的普攻，再进入 SKILL（4）；从 BORN 进入时干员随即落位（2B71248）。为 0 时直接施放，不改变状态，也不影响普攻（2A630A0–3104）。随后付出 SP。 |
| F，阶段 7 | 加上技能的增益：先切换模式，再更新属性。 |
| F+1，阶段 7 | 施放结束，SKILL 回到 IDLE（2B74914）。 |
| F+2，阶段 3 | 以新模式的触发器和范围搜索。 |

*等到增益结束的施放。* `_waitForCasting` 为 1 时，加上增益的帧不变，但施放不在 F+1 结束，而是再等增益的整个时长（303C8C8、306EF44、303CB90、306E1AC），结束时余下的时长不到半帧就清零（`_resetCdStrategy` 1，306E2D8）。例如 F100 施放的 20 秒增益，施放在 F700 结束，增益在 F701 结束；为 0 时施放在 F101 结束。撤退仍以原因 1 立即结束它。导出的技能中 `skchr_toddi_1`、`skchr_bubble_2` 和 `skchr_tuye_2` 如此，准入的只有第一个，见 100-p57-t 第 0 局 F1650–F2251（seq 87712–175039）。

*平行组。* AbilityParallelGroup 作为技能的能力，一次施放全部子能力，等它们都结束。它与 AbilitySequenceGroup 是同一个类型（`AbilityGroup`），施放、回调和协程共用一条路径（[attack.rs](../src/engine/battle/attack.rs) 的 `cast_group` 和 `advance`）：

| 时刻 | 动作 |
|---|---|
| 施放 | 先数就绪的子能力，再依次施放它们；被拒绝的减一（3063E38–3F48）。就绪指冷却完毕且没有生效（2688E94、`Unit::ready`），对组自己也一样。一个也没有接受则组也被拒绝，不付 SP，操作留待下一帧重试（2A63104）。然后组自己开始，计时器取子能力冷却中最长的，在部署时与 AbilitySequenceGroup 的和按同一规则算出（30639AC，见「共用能力的施放」）；子能力的计时器不动（100-p57-t，seq 87713–87736）。 |
| 子能力结束 | 不论原因，计数减一；归零时组在这个子能力的结束之内以同一原因结束，所以组的 `cast_end` 在前（3064448；seq 175027–175039）。两个子能力同帧结束时组也只结束一次。 |
| 组结束 | 每个子能力的计时器归零（30641EC），随后与其他技能的结束相同。 |
| 是否生效 | 组自己或任一子能力生效（`_alsoCheckChildrenAffecting`，306303C），期间不回复 SP，也不能再施放。组被 `InterruptCharacterSkill` 提前结束时子能力继续，要等它们也结束，技能才就绪（静态依据和测试）。 |

晕眩不结束组。撤退或阵亡时技能以原因 1 结束组，子能力随能力卸下而丢弃，没有 `cast_end`（`_alsoInterruptSubAbilities` 0），与 AbilitySequenceGroup 离场时相同。这一段、被拒绝的子能力和同帧结束只有静态依据和测试（[parallel_tests.rs](../src/engine/battle/parallel_tests.rs)）。随机组、逐个尝试的组和 `_mainAbility` 不建模，按类名或字段拒绝。

*标记。* 组中的 AnimatedActionToTargetAbility 在施放时选目标，选择器的规则见「选敌」。它没有动画，只让干员转向部署方向（`_faceToDefault`，306B374–7C、306B614）；同帧阶段 7 给目标加上增益，下一帧结束。没有目标时照常施放和结束，什么也不加（100-p57-t，seq 87722–87731、87921–87925）。增益的时长取技能的 `duration`，由目标自己计时，与技能和干员是否还在场无关。100-p57-m 第 0 局有真实的标记：F1759 在两个同重的源石虫中选了 UID 32（seq 100617–100686），F3780 在四个敌人中选了最重的 UID 76（seq 354989–354991）。这一局在 F3990 部署了一名没有预制体数据的干员，不能作参考；去掉他之后，截到 F3988 的记录都相同，两次目标由 [whole.rs](../tests/stage_cases/ungrouped/whole.rs) 固定。标签 `sarkaz` 的优先和嘲讽等级引来攻击没有采集，只有静态依据和测试；洋灰一技能的施放和没有目标时的操作也是如此。

攻击的 CastSkill 前两步相同（进入 SKILL、施放并付 SP），之后按普攻的施放进行：等待动画事件、选定目标、逐个生效、等到结束，SKILL 随后回到 IDLE（94-p56c 第 4 局 seq 2581034–2587059）。它没有 `cast` 行，也不改变普攻的冷却和退出时间。事件前被晕眩、撤退或死亡打断，则没有命中也没有增益，SP 不退（2A6105C）。

*先找目标的攻击。* 有触发器的 CastSkill 进入 SKILL 后，`_useTriggerInManualMode` 为 1 时立即搜索一次，不论触发器是否到期（2A62A7C、2B47114）；为 0 时用触发器现有的目标。没有目标则施放失败，SKILL 在同一帧回到 IDLE（2A62CD4–D44、2B747C8–F4、2B7490C）：SP 不扣，正在进行的普攻已经结束，操作也已用掉。有目标则转向它，付 SP 并施放；事件到来时再选一次，发起时的目标只要活着就留在名单里，与普攻相同。那时一个目标也没有，施放以原因 3 结束并退还全部 SP（2A61100–60）。只有静态依据和测试。

*自动施放。* `automatic` 为真的 CastSkill 在干员每次更新的末尾检查同样的条件，晚于这次更新的 SP 和阻挡搜索，因此 SP 充满的那一帧就施放，不需要请求（2A53534、2B68EC8）。BORN 中也可以，并打断正在进行的普攻；晕眩时不行，之后每次更新再试，标志结束的那次更新就施放。

*替换普攻。* 替换有两个入口，都要求 SP 足够且没有晕眩（2A50878）：

| 入口 | 条件 | 随后 |
|---|---|---|
| 普攻即将开始（2A6FBF0、2B736C0） | 没有触发器，或立即搜索一次能找到目标。这次搜索不看期限，到期了才重设期限（2B47134）。找不到则普攻照常。 | 当次就施放技能的能力，状态不变。没有触发器时沿用普攻的目标，否则用自己找到的。 |
| 每次更新的末尾（2A6F26C） | 有触发器，且它到期并找到目标。技能的能力不在施放时，这个触发器每次更新都检查，与 SP、状态和冷却无关，BORN 和晕眩中也一样。 | 只登记。此后攻击和搜索都用技能的能力和触发器（2B5B4F4、2A70788），由状态在下一次机会施放；旧的普攻照常打完。 |

登记的次序是：付费（`skill` 行）、装上能力、接过普攻冷却的余量，最后停止回复（2A70078、2A70188、268AA1C、2A527CC）。已登记时不再付费（2A7014C）。技能的能力就绪后按普通施放进行：同样的动画事件、投射物、冷却和收尾动画，只是能力、倍率和投射物不同。干员的任何一次攻击结束，都使技能能力的冷却归零（2A70370），因此等着旧普攻的替换随即可以施放，不等余量走完。

技能的施放结束时，不论原因，冷却余量交还给普攻，替换解除，停止回复的标志重设（2A6F0C0、2B671B0）。原因 3 时先退还技能的花费（2A704C4–5EC），所以紧接着的重施仍会被替换；其他原因都不退：

| 情形 | 结果 |
|---|---|
| 发射前目标失效 | 退还 SP，没有发射（94-p56c 第 3 局 F5419，seq 2110572–2110609）。 |
| 发射前晕眩、撤退或死亡 | 没有发射，SP 不退。 |
| 发射后 | 投射物照常命中，SP 不退。 |
| 登记之后、施放之前晕眩 | 替换保留，晕眩后施放。 |

*效果。* 增益持有模式（模板 `switch_mode`）：开始时切换，收尾时回到默认模式，然后第二次更新属性（31D7184、2BC7A80）。增益到期、被移除或随干员离场，都走「增益」一节的结束方式。能力的计时器与增益同长但独立（268DEDC、303B484；`_checkBuffEarlyFinish` 须为 0）：增益被提前移除时，属性在移除时还原，模式在收尾时还原，技能仍算生效到原定时刻：这期间不能再施放，也不回复 SP，除非 `_allowSpRecoveryWhenAffecting` 为 1。时长不超过 10 秒时，计时器因 42950 raw 的容差比增益早一帧到期；准入的技能中只有 `skchr_ghost_2` 的 1 至 3 级是 10 秒。

*效果之后的晕眩。* 技能预制体的 BuffAfterAffecting（3118B08）由每次施放的开始登记（31189C4–D0），在能力的计时之后检查（26936AC–2693778）：第一次更新中技能不再生效时，给干员加上它的增益，每次施放一次。这次更新里增益的计时在前，HP 和 SP 的恢复其次，能力在后（27C3614、27C36AC、27C36F4），所以：

| 时刻 | 动作 |
|---|---|
| F，阶段 3 | 技能的增益到期，保护和攻击加成随之消失；然后加上晕眩；然后解除全部阻挡，因为它看标志。更晚的命中，包括同一帧的，照常致死。 |
| F+1，阶段 3 | 状态检查打断普攻，进入 STUN。 |

看的是能力的计时器，不是增益：增益被提前移除，晕眩仍在原定时刻到来；时长为 10 秒时，晕眩比增益的结束早一帧，这一帧里保护还在。干员撤退或死亡后不再更新，没有晕眩。SP 从 F+1 起恢复，不受晕眩影响。

*共用能力的施放。* 根单位 `_commonAbilities` 中的 ActiveBuffAbility、AnimatedActionToOwnerAbility 和 AbilitySequenceGroup 以及天赋的 ActiveBuffAbility，只由 `TriggerAbility` 施放（[prefab/common.rs](../src/stage/prefab/common.rs)、[attack.rs](../src/engine/battle/attack.rs) 的 `cast_directly`），与普攻和技能共用一条施放路径，在每个模式下都计时，与普攻互不影响，晕眩也不打断：

| 能力 | 施放 |
|---|---|
| ActiveBuffAbility | 下一帧给自己加上 `_buffs`，再下一帧结束。计时器从加上时算起，等于其中最长的时长，无限则为 180000 秒（303C3D0）。 |
| AnimatedActionToOwnerAbility | 播放 `_animKey`，OnAttack 时对自己生效一次并加上 `_activeBuffs`，`_actions` 须为空。`_waitForAttackEvent` 为 0 时下一帧就生效；片段没有 OnAttack 时等满片长才生效（100-p57-k，seq 169902–172978）。时长为片长，不随攻击速度改变（306AE3C）。自己已死亡时拒绝（306A92C）。 |
| AbilitySequenceGroup | 依次施放 `_abilities`。作为技能的能力、同时施放子能力的组见「平行组」。下一个在前一个的结束回调中施放，所以它的行在前（30697BC）；最后一个结束时组也结束，`cast_end` 早于这个子能力的（seq 93613–93624）。 |

前两者之后可以有 BuffAfterAffecting，规则同上。组的旁边不能有，按组件拒绝：它等的是施放开始的事件，`_fireCastStartEventWhenCast` 为 0 的组不发出（3069078–84、31189C4），而导出的组都为 0。组的规则：

- 第一个子能力被拒绝，组也被拒绝，什么都不开始（306903C）；后面的被拒绝，组以原因 1 结束（3069AFC）。
- 子能力不是正常结束时，`_alwaysNext` 为 1 则照常施放下一个，为 0 则组以同一原因结束（30698A4）。
- 施放时组和全部子能力的计时重置，组结束时子能力的归零（`_alsoResetSubAbilityCooldown` 1，3069DE4、30694C0）。组的周期是子能力冷却的和（`_timeMode` 1），在子能力挂上之前算出（3068804）：ActiveBuffAbility 的已知，动作的要挂上时才从片段得到。所以首次部署时只计前者，再次部署时才计全部（100-p57-k，seq 93622、626930；对象池给回同一对象是推断）。`_alsoStopSubAbilityAffect` 只在组被停止生效时读（3069CF4），没有节点这样做。
- 施放中再次施放组，从第一个子能力重新开始，正在施放的子能力继续（3068F84）。
- 干员离场时，先逐个收尾增益，其中的 `TriggerAbility` 仍被接受；随后全部能力卸下，施放直接丢弃，没有 `cast_end`、效果和下一个子能力（100-p57-death，seq 142211–142276）。

其他字段须为 [prefab/common.rs](../src/stage/prefab/common.rs) 各表所列的值，按 `<干员>._commonAbilities[i].<类>.…` 拒绝；组内的写成 `AbilitySequenceGroup._abilities[j].…`。依据是 100-p57-k 第 0 局风丸的 `kazema[switch2stand]`（F1006–F1069）和 `kazema[switch2normal]`（F1670–F1733）。该局整局比对，含她的两次部署。她在模式 1 中受到致命伤害只见于 100-p57-death；该局的 `char_225_haak` 没有预制体数据，不能整局比对，由 [sequences.rs](../tests/stage_cases/sequences.rs) 用她未经删改的记录固定。

*治疗自己。* 卡缇和缠丸的一技能。施放与普攻走同一条路径（`start_cast`、`end_cast`），只是没有动画、不等事件，目标是自己：

| 时刻 | 动作 |
|---|---|
| F，阶段 5 | 施放和付费。不打断正在进行的普攻，状态不变，正在播放的动画照常。 |
| F，阶段 7 | 等待 0 秒之后生效：回复最大 HP × `heal_scale`，写回时以最大 HP 为限，满血也施放。 |
| F + 攻击间隔，阶段 7 | 施放结束。能力的冷却和施放时长都是干员的攻击间隔，因为 `_timeMode` 为 0 时不读 `_cooldownKey`（306AB98–AC14）。 |

93-p56b 第 2 局的卡缇（UID 337，F2150，seq 896379–896418）：付 85899345920，回复 4098429643791 = FP(0.4f) × 10246073956800，实得 1288490160000，F2186 结束。晕眩只经由 ATTACK 和 SKILL 的退出打断普攻和 SKILL 中的施放，所以这里的施放不受影响；干员离场时它与其他技能一样以原因 1 结束。后两点来自指令和测试，没有录到。缠丸的同一预制体也没有录到。

*中断。*

| 情形 | 结果 |
|---|---|
| 在 SKILL 中晕眩 | 以原因 1 结束施放，先回 IDLE，再下一次更新才进入 STUN（2B743B0、2B74538）；已加上的增益照常持续（`_stopAffectOnInterrupt` 须为 0）。 |
| 撤退或死亡 | 施放以原因 1 结束：在 SKILL 中时早于状态改变（2B74540），否则在停机之后（2A511D4）；增益尚未加上就不再出现，已有的随单位清除。已付的 SP 不退。阵亡时先收尾已失效的增益，它若还原了模式，正在进行的普攻随之丢弃，没有 `cast_end`。 |
| 增益的收尾恰在普攻开始时切换了模式 | 这次普攻不开始，干员留在 ATTACK，下一次更新再搜索（2B736E8）。 |
| 增益的收尾恰在普攻生效时切换了模式 | 能力已卸下，目标列表已清空，没有效果也没有 `cast_end`（2692484、268E4A4）。 |

后两种，以及阵亡时才还原模式，只在调用方于两次更新之间移除技能的增益时出现。

*依据。* SP：60-p53、70-p54、71-p54c 三场第 0 局中斑点和泡泡的全部 318 次变化，帧和数值都相同，包括满 SP 后停住和效果结束后第 30 帧的第一点。施放、模式、治疗和到期由两局参考逐条比对；打断普攻见 55-a 第 3 局 F912–F931（seq 697451–697582、699082–699083）。另有 80-p55 的四处：

| 规则 | 原生记录 |
|---|---|
| SP 恰好够时施放，之前逐帧拒绝 | 第 1 局 UID 340：39 点时 F2007–F2010 四次被拒，不付费（seq 541287–541748）；F2011 阶段 3 得到第 40 点（seq 541790），同帧阶段 5 用同一请求施放（seq 541880–541897）。 |
| 技能期间撤退 | 同一单位 F2161 撤退：停机、卸下技能的能力、增益失效和收尾、模式回到 0、回收，都在阶段 5（seq 561808–561848）。 |
| 再部署从头开始 | F4400 的 UID 547 模式为 0、SP 为 64424509440（seq 807927–807936），与 F1260 相同；F4430 得到第一点（seq 810344）。 |
| `_switchToState` 为 0 | 第 2 局 UID 595（泡泡）在 F1870 的普攻中施放：没有状态变化，付出 193273528320，阶段 7 加上 `multi_def`，F1871 结束，余量 150180689920（seq 942383–942513）；普攻照常于 F1865 生效、F1887 以原因 0 结束（seq 941814、944327）。 |

94-p56c 第 0 局的 UID 12 见证了效果之后的晕眩，`skchr_ghost_2` 7 级，12 秒：F2010 阶段 5 施放并登记（seq 191664–191678），阶段 7 加上 `ghost_s_2`；F2371 阶段 3 依次为 `ghost_s_2` 失效和收尾、加上 `stun`（42949672960 raw）、撤销登记、解除阻挡（seq 224929–224944）；F2372 打断普攻，由 2 到 5（seq 225050–225052）；F2401 得到第一点 SP（seq 228219）。10 秒时早一帧由 95-p56d 第 0 局证实（1 级）：F1600 加上晕眩，F1601 增益才失效并进入 STUN（seq 155637、155736）。同一帧内的致命命中和技能期间的撤退只有静态依据和测试。

80-p55 第 2 局另有自动施放和替换的记录，整局为参考，三名干员的全部 SP 变化逐帧比对：

| 规则 | 原生记录 |
|---|---|
| 自动施放 | 可颂（UID 633）两次都在第 30 点到来的同一次更新中由 IDLE 进入 SKILL 并付费（F2471，seq 1009487–1009504；F3972，seq 1172651–1172664）。 |
| 攻击回复 | 斯图尔德（UID 607）23 次发射中 20 次加 1 点，次序为发射、检查标志、加点（F1274，seq 881293–881297），命中在 F1280；另三次是技能自己的发射，标志为 1，不加（F1519，seq 904188–904191）。F1032 的普攻在发射前失去目标，没有 SP（seq 871820）。 |
| 普攻开始时替换 | 满 5 点后的下一次普攻被替换：F1503 找到目标、付费、登记、施放（seq 902318–902342），倍率 6442450944；F1529 归还并交回余量 3149646336（seq 905293–905299）。F1833 命中的公式值为 1604170249200（seq 938250）。 |
| 受击回复 | 吽（UID 667）受击 74 次，62 次加点，在写 HP 之前（F2085，seq 969262–969270），致命的一击也加（F4155，seq 1186781–1186808）。其余 12 次标志为 1，其中 F3119 的一次与登记同帧（seq 1056145–1056219）。 |
| 提前登记 | 十次付费中八次在更新末尾，等待 3 至 30 帧。F2236 付费时旧普攻未完，余量 1861155840（seq 985591–985606）；F2243 旧普攻结束，F2245 触发器到期即施放（seq 986386–986583）。F3366 登记时余量 4 帧，没有施放在进行，F3371 才就绪（seq 1087682–1088405）。 |
| 即将开始时的搜索 | F3701 和 F4066 当帧付费并治疗自己，没有普攻（seq 1140082–1140109、1180015–1180042）。 |

只有静态依据和测试的是：晕眩时的请求、SKILL 中的晕眩、技能期间的死亡、BORN 中的施放、技能生效时的再次请求、其他速率、提前移除增益；自动技能在普攻、晕眩和 BORN 中的施放；被取消的命中、满 SP 而没有受伤的友方、触发器未到期时的立即搜索；替换的攻击在发射前被打断，以及等待中的晕眩（[skill_tests.rs](../src/engine/battle/skill_tests.rs)、[tests/stage_cases/skills.rs](../tests/stage_cases/skills.rs)）。

不建模：被动技能、多次充能、次数、弹药、手动的或带其他能力的替换技能和敌人技能，加载时按名拒绝。

**敌人技能的入口。** 敌人技能不走干员技能的入口，运行按名拒绝 `skills` 和 `spData`。两者付费的先后不同：`CastSkill` 在能力接受施放后才扣 SP（2A628D8–2DA8），替换普攻的技能先扣 SP 再登记（2A6EFD8）；`EnemySkill.CastToTarget` 先由 `TryReduceSp` 扣 SP，扣成才施放能力，能力拒绝时这里不退还（27AC04C–164、27AC230–2F0）。扣费前的条件不满足则不扣。56-b 第 2 局 seq 468879–887 只见到施放成功，施放失败仍扣 SP 只有静态依据。

**预置装置。** 关卡的预置单位没有卡牌，也没有卡组下标，运行按数组和首个单位的键拒绝。以下是两种装置在客户端中的权限，依据为 82-p55s 的两局回放和静态代码：

| 项目 | `trap_025_prison`（`act15d0_02`，第 0 局） | `trap_013_blower`（`act13d5_01`，第 1 局） |
|---|---|---|
| 类型 | Trap，类别 1（seq 23894、23939） | MapDependentTrap，类别 2（seq 148368–148540） |
| 归属和占位 | 我方，占位 0 | 我方，占位 0 |
| 可发动 | 可以，手动。SP 24 时三帧均被拒且不扣，满 25 的 F751 由重试施放，扣 25 SP 和 5 费用（seq 54441–54658） | 不可以。技能为被动，817 次请求全部被拒（自 seq 149683） |
| 可撤退 | 不可以，1555 次请求全部被拒（自 seq 56115） | 不可以，807 次请求全部被拒（自 seq 150054） |
| 可选中 | 两个禁止点选的字段都为 0（+394、+38D，2B5A620、34431AC）。回放没有点击，实际点选未观察到 | 同左 |

预置单位不能撤退由 `builtPredefined` 决定：没有 `_ignoreParentWithdrawable` 时，`_withdrawable` 为 1 也无效（2B5C310、2BB94EC）。

**敌人朝向。** 朝向决定枪口在哪一侧。出生时按游标的下一方向（InitFaceTo 2B87800），之后每次移动按移动方向（2B897E4），进入目标前最后 0.25 格不转（2B897BC–D8）；近乎竖直的移动（|y| > 0.992）改看路线的下一个转向（2B88094、297AF50）。不能动的单位（眩晕、冻结、不可移动、浮空，27B17F4）只有强制才转（27B634C），被眩晕的敌人强制也不转（2B87E8C）。身体的方向随朝向改变，改变之前发事件 67，之后发 66（27B0660）；`_bodyDirectionPolicy` 为 1 的只分左右（2B87B48）。施放时面向目标，距离不超过 0.2 不转（27B67C4）；阻挡本身不转向。SingleSpineAnimator 直接比较传入的向量，不归一化，|x| ≤ 0.05 保持原侧（26B4C28、26F2E00）。在此之前朝向是 FaceSwitcher 的 `_defaultLOrR`：1 为右，其余为左（26A5B90、26A4BFC）。`_isFixedRotation` 非零的敌人只有强制才转（27B6414）。`_dontSetEnemyFaceByCursorWhenBorn`、`_useMoveDirAsFaceDir` 非零的敌人不能带阵容运行。`57-refs` 第 1 局录到四次向左射击：两名弩手施放时 `face52` 的新方向 X 均为负，分别在 F2702、F2770、F2843、F2916 发射。

**干员初始朝向。** 部署方向为右或左时朝该侧。为上或下时，部署方向先加上 0.5 倍的一侧单位向量，归一化后强制转向（`Character.OnBorn` 2B698D0–2B699F0）；这一侧由全部路线的起点列与干员所在列比较得出（`Map.TryGetInitialLOrR` 2969F14–296A064）：

| 与干员不同列的起点 | 朝向 |
|---|---|
| 都在左侧 | 左 |
| 都在右侧 | 右 |
| 两侧都有，或一个也没有 | 不加侧向，保持皮肤中 FaceSwitcher 的 `_defaultLOrR`（26A5B90）；已导出的 20 名干员都是 3，即左 |

比较的是 `routes` 中每条 WALK 或 FLY 路线，不论是否有敌人使用；`extraRoutes` 不参与（29667D4）。占位路线不计：客户端读取关卡数组时，把 motionMode 为 2 的元素转成空值，不看位置和用途（5C7F748，由 67EF688 调用），比较时跳过空值（2969FD0）。回到 IDLE 时按部署方向再转，上下方向不改变左右（2B71340、2B67C84、26A6008）。因此这一侧保持到第一次与目标横向相距超过 0.2 或方向偏向左右的施放。`_isFixedRotation` 非零的干员在原生中跳过这一步，不能运行。例：`main_00-04` 的路线都从第 0 列开始，在 (5,4) 向下、时间戳 14 部署的 `char_503_rang` 朝左，首箭在 F469 位于 x = 3.8518，F475 造成伤害；若朝右则为 4.2795 和 F474。

原生 60-p53 录到两种结果。第 0 局 `main_00-01` 的敌人都从第 8 列出发，占位路线 0、1、8 在第 0 列，在 (1,3) 向上部署的 `char_501_durin` 得到右，转向向量为 (0.5, 1) 归一化（seq 68281、68283）。第 2 局即上例：得到左（seq 893054、893056），首箭位置和伤害帧都相同（seq 896952、897558）。没有答案时保持默认侧、未使用的非占位路线计入，只有静态依据和测试。

**转身。** 改变左右或正反不是瞬间完成的，正在转身的单位以转动中的挂点发射和受击。规则属于 FaceSwitcher（26A6150），对干员和敌人相同，实现在 [unit.rs](../src/entity/unit.rs) 的 `switch` 和 [muzzle.rs](../src/entity/muzzle.rs) 的 `Turn`。

- *时钟。* 确定性模式下它是一个 BattleTween（26A85BC、26A8B04），由 `BattleTweenMgr.Tick` 在每帧时钟之后以 `deltaPlayTimeFP` 推进（26D9468），与渲染时间无关。
- *两段。* 每段为 `_switchTime` 的一半，线性。先绕自身 Y 轴从静止转到侧立（90°），再从对侧的侧立转回静止。左右和正反在第二段开始时才改变露出的面（26A92AC）。第二段在第一段结束的那次推进中开始，下一帧才走动，所以这一帧的角度与前后不成等差。`_switchTime` 为 0.15 时，第 1、2 帧在第一段，第 3 至 5 帧在第二段，第 6 帧静止；13 个准入敌人为 0.1，共 4 帧。
- *方向。* 由原来的正反和新方向决定（2BFF368）：从正面向左、从背面向右为顺时针，向右、向左相反，上下总是顺时针。敌人按正面计算。
- *中途再转。* 先完成前一次：第一段中立即露出最新的一面，第二段中保持已经露出的一面。然后从静止重新开始（26A87A4、26A8E30）。方向不变则不重来。
- *不转身。* 第一次得到方向、强制转向立即完成并结束进行中的转身：出生、切换模式（2BC78BC）、DEAD（2B72194，`_disableRotateWhenDead` 为 1 的不转），以及播放只有正面才有的片段。施放、回到 IDLE、移动和被推动都不强制。切换模式时按最后一次的方向强制转向；敌人的动画只认左右，最后一次若近乎竖直就不经过 FaceSwitcher（26B4D0C），进行中的转身继续。
- *终点。* 与静止时的姿态逐位相同。

加载要求 FaceSwitcher 的 `_switchTime` 为正，皮肤中它的旋转为零或已知的一种绕 Z 微转（`b3053eb1`），敌人的 `_neverImmediatelyFaceSwitcher` 为 0。准入敌人的受击挂点都在转轴上，所以转身不改变它们的受击位置，只改变枪口。

*依据。* 95-p56d 第 2 局的流星（UID 84）在 F1312 施放时从右转向左，火球 91 每帧的瞄准点都录到了（`aim56`，seq 559351–559980），F1313 至 F1317 逐位相同；第 0 局的幽灵鲨（UID 12）在 F1391、F1392 受击时正在转身，只差 z 的末位（seq 133712）。前五局的 507 行瞄准点全部相同。46 份参考中没有在转身时发射的投射物。中途再转、强制转向（包括切换模式）和 DEAD 只读自指令，没有抓取。

**投射物的增益。** 记录的 `_actionController` 决定命中时给谁加哪些增益、何时收回、结束时另加哪些（29EC29C、29EC344、29EB8A8、29EF344）。十个开关都须为 0，`_extraBuffsInTheEnd` 须为空，否则按 `_actionController.<字段>` 拒绝；已导出的 18 个投射物都符合。

**投射物。** [projectile.rs](../src/engine/object/projectile.rs) 按当时露出的面和转身的角度，在 P7 效果内取烘焙枪口偏移，分配全局 UID。枪口属于所播片段，按动画已播放的时间取样，时间在 P9 按播放速度累加（2704848–50），P7 发射用上一次 P9 的值。取样间隔为 `FIXED_DELTA_TIME_FP` 除以 `bakedStepInterval`，序号为 FP(时间) 除以间隔后向下取整（2706944–9C0），再在相邻两点间按 f32 余量插值，到最后一点为止（2706D8C–2F0C）。限制：Spine 混合期内原生另作混合（27062AC），混合时长未导出，模型不处理。枪口和受击挂点经世界坐标转回地图坐标（29D32A8、296F394），不能消去锚点往返。复用敌人用回收时舍入的 Graphic 偏移（2BCFD68、2BD2890）。朝左时骨骼绕 Y 轴转 180°（26B0CA4），单精度下正弦不为零；FaceSwitcher 节点自己的 x 也取反（26B0A34）。流星的 x 为 −0.03：朝左的枪口由 94-p56c 第 4 局 F574 的发射（seq 2475249）证实，朝右的受击挂点由第 3 局的 16 次命中证实；朝左的受击挂点由 95-p56d 第 2 局的火球 96 证实（seq 573551）。枪口和受击挂点的 x、y、z 都来自烘焙记录，不读皮肤中的节点：`trsData` 的第 0 个元素是位置的末下标，第 1 至 3 个是 x、y、z 各自的标志，非零为一个常数，为零则每个采样点一个值（2706CD0，z 见 2706E34–6C）。已导出的枪口和受击挂点 z 都不变，只有流星和 `char_363_toddi` 正反两面的受击挂点不为 0（都是 0.0963），前者由 94-p56c 第 3 局 `projectile_mocock` 的飞行（F2797 起，seq 1720661）和上述瞄准点证实。干员皮肤先按相对旋转、再按父节点旋转计算，不能合并（2B683CC、libunity.so 2D392C–2D3944）。原生把相机 X 角转为正角后设置世界旋转（26AF768、2779150）。

**实测范围。** 采集的 18 关中，敌人重置后 `transform` 行的 Graphic 世界旋转均为 `3e8483f1 80000000 80000000 bf7746ea`（X 轴 330°）。其中 14 关准入；其余准入关 `main_00-08`、`main_01-04`、`main_01-10`、`wk_armor_3` 未覆盖。干员旋转只由挂点位置间接验证。`projectile_arrow`、`projectile_magic_ball` 和 `projectile_mocock` 的枪口和飞行步 XYZ 舍入前位型均与原先的采集一致。`57-refs` 第 1 局另有 `projectile_crossbow` 和 `projectile_enemy_magic_ball`。`57-refs` 两局共 233 次发射，对应的 `playKey` 播放速度都是 1，不能用来验证其他速度下的枪口取样。

抛物线用未舍入的两挂点初始化重力和竖直速度（2EEDDB0、2EEDFA4），发射位置另按四位小数写回。下一 P3 起追踪受击挂点，抛物线按 XY、直线按 XYZ 归一化，逐轴先乘帧时长再乘速度（2EEF070、2ED0768）。抛物线另算 Z，下降时按本步未舍入的剩余水平距离重算重力，再更新竖直速度（2EEF3A4、2EEF54C）。每步 XYZ 写回四位小数后判到达，轨迹只比较地图 XY。到达时目标仍存活才结算。法术减伤按 Q32.32 顺序先乘 (100−法抗)，再乘 FP(0.01f)，与物理共用下限（2735404）。

**投射物的时限。** `_lifeTime` 秒是飞行的上限。OnTick 先把步长加到已飞时间上，已飞时间不小于时限就到期，然后才轮到移动（29E6F8C、29E7094）。所以到期的那一步不移动，即使这一步本可到达；它在原地结束，目标仍有效就照常命中（`_alwaysHitTraceTargetInTheEnd`，29EB4B4、29EC6F4），已死亡或离场则没有命中。之后移动组件按 `_forceReachedWhenTimeup` 报告到达（29DD6BC–EC）。各行的次序因此与到达时不同：

| 情形 | 次序 |
|---|---|
| 到达 | `proj_reached`、`damage`、`proj_stop`、`proj_recycle`、`impact`、`fly_end` |
| 到期，目标有效 | `proj_stop`、`damage`、`proj_stop`、`impact`、`proj_reached`、`proj_recycle`、`fly_end` |
| 到期，没有有效目标 | `proj_stop`、`proj_reached`、`proj_recycle`、`fly_end` |

准入的投射物 `_lifeTimeType` 须为 1，`_getLifeTimeFromBB` 须为 0（为 1 时时限取自黑板，29F0250），`_forceReachedWhenTimeup` 须为 1，否则按字段名拒绝。*依据。* `projectile_svrash` 的时限为 0.22 秒，没有移动组件：40-p51-a 第 4 局 UID 152 在 F450 发射（#782746），第 7 步 F457 以 1002158080 到期并命中（#782992–783009），55-a 第 4 局 UID 162 相同（#847622–847894）。会移动的见 100-p57-m 第 0 局的 `projectile_chr_lolxh`（0.22 秒，速度 10）：UID 99 从 F4042 起移动六步，第 7 步 F4048 以 1002158080 到期，没有再按速度移动，各行次序同上表第二行（seq 396973–397025），另七次相同。到达之前，它的 x、y 直接写成目标的位置（seq 397018–397020）；轨迹不含这个位置，此后也没有读者，所以不建模。到期时目标已失效的情形只有静态依据和测试（[projectiles.rs](../tests/stage_cases/projectiles.rs)）。参考局中没有投射物到期。

**投射物的攻击力。** 投射物保存发射者的 ObjectPtr 和发射时的攻击力（32229FC、325DF44）。命中时有四件事各自判断：发射者是谁（ObjectPtr 的槽位和 UID）；它是否仍是同一对象；它是否在场，只决定天赋附加的增益还给不给（见「天赋」）；攻击力取自哪里，由能力的 `_useCachedAtkOnly` 决定，加载时写进命中的内容（`Content::base`）。

| 能力 | 发射者 | 攻击力 | `damage` 的来源 |
|---|---|---|---|
| `_useCachedAtkOnly` 为 0 | 仍是同一对象（29E22E0–F0、7F98F4C） | 当前有效值（32226BC–27B8、325DC2C）。途中增减的增益都算数；死亡或漏怪而未回收的也算，增益这时已清除，即出生值 | 它的 UID |
| | 已回收，不论槽位是否已给别的单位 | 发射时的值（32227C0–284C、325DB50–78） | 0 |
| 为 1 | 不论 | 发射时的值（治疗 325DB48，伤害 3222CF0） | 治疗：同上两行。伤害：`_transferSource` 为 1 时同上两行，为 0 时总是 0（2BF8B78） |

结算用的是攻击力乘以能力的倍率（27354B4、2735C0C），倍率在发射时定下，普攻为 1。防御、法抗和 5% 的下限都按乘后的值计算。

*缓存攻击力的伤害。* RangedAttack 的 `_useCachedAtkOnly` 为 1 时换用 ApplyCacheAtkDamageFromProjectile（30355EC–738）。次序是（2BF8A2C）：命中附带的增益照常先加，来源是发射者；发射者仍是同一对象时，它收到 ON_CALCULATE_CACHED_PROJECTILE_DAMAGE（40）而不是 ON_CALCULATE_DAMAGE（2BF8B68，27C09DC、2763D90）；然后才按 `_transferSource` 去掉来源。没有来源的伤害因此不触发发射者的 ON_OUTPUT_DAMAGE；击杀仍算给发射者，因为凶手取上下文的来源栈顶（27C0220），投射物执行动作时把它设为自己的来源（29EF514）。动作取自该事件的模板都按事件名拒绝，所以这里只剩它末尾的收尾。`_useCachedAtkOnly` 为 0 时原生不读 `_transferSource`（3035674），它须为 0。已导出的干员和技能中没有这样的 RangedAttack；`prefab_data/` 中有 13 个敌人有，它们的投射物都未准入。所以模拟器中这样的伤害只由测试执行（[projectiles.rs](../tests/stage_cases/projectiles.rs)），规则由下面的采集证实。

*缓存攻击力的依据。* 三局的干员或技能没有全部导出，不能整局比对：

- 伤害，100-p57-w 第 0 局 W 的 `projectile_chr_cqbw_s3`：F1556 以 3053721747456 发射（seq 89872），F1585 她得到攻击力增益，F1646 命中两个敌人时当前值是 4492535791616，仍按 3053721747456 结算，来源列为 0，她没有收到任何事件（seq 101620–101790）。ON_CALCULATE_CACHED_PROJECTILE_DAMAGE 没有单独采集，只有静态依据。
- 治疗，100-p57-u 第 0 局图耶：F1496 以 1181116006400 发射（seq 81236），F1499 她得到攻击力增益，F1501 仍按 1181116006400 回复（seq 82266–82278）。100-p57-full 第 0 局 F1623：目标在途中已被治满，治疗照常结算，变化为 0（seq 83401–83424）。
- 对照，`_useCachedAtkOnly` 为 0 的箭，100-p57-u 第 0 局 Rangers：以 1155346202624 发射、途中得到增益的按 2594160246784 结算（seq 81422–82504），以 2594160246784 发射、途中失去增益的按 1155346202624 结算（seq 96570–97467）。

普通撤退当场回收，死亡和漏怪在 1 秒后回收（见「结算」）。同一帧内，发射者的 UID 小于投射物，它的增益先计时。发射者仍在时取当前攻击力已由 71-p54c 证实：治疗在 F1413 以 824848473472 发射（seq 81415），增益在 F1416 的更新中先到期（seq 81607–81624），同一帧稍后命中，缓存仍是 824848473472，读到并结算的是 717259538432（seq 81688–81696）。发射者先离场的情况由 93-p56b 第 0 局证实：Spot 在 F1697 撤退，他的治疗在 F1699 以缓存的攻击力结算，来源列为 0（#93981–93994）。来源写 0 与指令一致：来源为空时 Modifier 得到空的 ObjectPtr（2BF89E0、325DB88–BC、7F997A4），其 UID 为 0，而探针的来源列读的就是这个 UID。槽位已给别的单位的情形仍只有静态依据和测试。

**治疗。** 干员的 `_attack` 为 RangedHeal 时，施放、动画事件、投射物、冷却和收尾动画都与 RangedAttack 相同；为 Heal 时没有投射物，动画事件到来后的阶段 7 直接结算，如同近战攻击。不同之处如下：

| 项目 | 规则 |
|---|---|
| 目标 | 与施放者同阵营，存活，在范围内，且 HP 比例小于 1（2B03E78）。比例为 clamp(HP ÷ 最大 HP, 0, 1)（27B2FE4），与 1 相差不超过 42950 raw 算满血，不选。施放者自己也可以选。全员满血时不施放。 |
| 顺序 | 比例低者优先，按 FP.EN3 分桶比较（2B0C504、85EDA84），相等时 UID 小者优先。损失的 HP 数值和嘲讽都不参与。 |
| 结算 | 回复量等于攻击力乘以能力的倍率（2735C0C、27350CC，见「投射物的攻击力」），不受目标的防御和法抗影响。HP 不超过最大值（27BD9D8）。目标已死亡或离场则没有任何效果。 |
| 退出 | `_escapeTime` 可为非负秒数，见下文。普攻和空能力的须为 0。 |
| 字段 | Heal 只查前六个。`_isCont`、`_isHpRatio`、`_hasNoActionNode`、`_ignoreHealFree`、`_applyEPHeal`、`_applyHealScaleToEPHealScale` 须为 0；`_useCachedAtkOnly` 可以为 1，见「投射物的攻击力」；`_projectileKey` 须为 `projectile_spot` 或 `projectile_chr_tuye`，技能的治疗须为 `projectile_hmau_s1`。`_preDelay` 不限：等待动画事件的能力不读它（306EE8C–EEA0）。 |

现有干员可执行的模式中，RangedHeal 只有 `char_284_spot` 的模式 1，由技能或 `switch_mode` 进入；Heal 只有 `char_120_hibisc`（93-p56b 第 2 局：F1702 施放，F1717 以 345 ×（1 + 0.08）的攻击力回复，seq 851551–852777；F2152 目标已满仍照常结算，seq 896613–896626）；`char_226_hmau` 的一技能以同类能力替换普攻，见「技能」。除技能黑板的 `heal_scale` 外，治疗倍率和元素回复不建模。轨迹沿用 `damage` 行，`amount` 为回复量，`delta` 为非负的真实变化；普攻的 `delta` 为负。

*退出时间。* 干员每次施放结束时，不论原因，都记下当时加上该能力 `_escapeTime` 的时刻（2B74010–80）。在 ATTACK 中搜索没有找到目标，只有到了这个时刻才回 IDLE（2B73AF0）。等待期间：

- 每次更新都照常尝试，搜索仍受触发器期限限制；找到目标就施放，状态不变。
- 晕眩先于这项检查，立即进入 STUN（2B73870）。
- 模式切换不改变已记下的时刻，新模式同样等到那时才退出。切换直接丢弃的施放没有结束回调，不更新时刻；此前没有施放结束过则不等待。

普攻的退出时间为 0，因此当次就退出。斑点的 1.1 秒从结束帧算起为第 34 帧。

*技能范围。* 斑点的技能每一级都有 `x-4`，技能预制体把它给模式 1（见「单位装配」的「模式范围」）：带技能时模式 1 覆盖以自己为中心的九格，模式 0 仍是自己所在的一格；不带技能时两个模式都是一格，只能治疗自己。

*依据。* 55-a 第 3 局 UID 123 有十次治疗，施放帧为 F914 + 76i（seq 697583–765732）。以施放帧为 0，十次都相同：动画事件 +17，生效和发射 +18，命中 +21，结束 +30。回复量 1992864808960 raw（464），真实变化为所缺的 HP，结束后 HP 等于最大值；`projectile_spot` 两次飞行的坐标位型也相同。场景测试按该局技能给出的攻击时间、攻击力和 HP 逐行重现（[heal_tests.rs](../src/engine/battle/heal_tests.rs)）。

这十次的目标都是施放者自己，且都已受伤。选择目标见 60-p53 第 0 局的 UID 14（斑点），范围内另有 UID 19 和 24：

| 帧 | HP 比例（14、19、24） | 结果 |
|---|---|---|
| F977（seq 47004–47018） | 0.9816、0.9807、1 | 两者都受伤，选比例低的 19，跳过满血的 24 |
| F1053（seq 52842–52855） | 0.9816、1、1 | 选唯一受伤的自己 |
| F1129（seq 59286–59297） | 1、1、1 | 没有目标，不施放，由 2 回到 1 |

下列各项只有静态依据和测试，没有采集过：

- 比例落在同一桶时按 UID 选择。
- 治疗 BORN 中的友方。
- 目标在途中离场。途中死亡的已由 100-p57-dead 第 0 局证实：F1002 发射，目标 F1006 死亡，F1010 到达后只有 `proj_reached`、`proj_stop` 和 `proj_recycle`，没有命中（seq 104121–105447）。
- 因退出时间未到而留在 ATTACK。

已采集到的相关部分，同在 60-p53 第 0 局：

- 施放结束时记下的退出时刻。F1007 结束的施放（seq 49261）记下 148892062208 raw，即 1007 × 143165440 + FP(1.1f)（seq 52856）；F1083、F1252、F1328 结束的三次也符合（seq 59297、72826、77896）。每次读取时都已过期。
- 技能替换模式 1 的范围。UID 14 在 (2,2)，自己的范围 `0-1` 只有一格，带技能时候选却包含 (2,3) 的 UID 19、(1,2) 的 UID 24（seq 47010）和 (1,3) 的 UID 28（seq 72818），符合技能的 `x-4`（seq 6532）。

**干员死亡。** HP 归零同步进入原因 2，打断自身施放，进入状态 6，解除全部阻挡，播放 Die，停机，卡进入冷却，不退费。死亡与漏怪共用一秒回收协程。P7 已取快照后注册的等待从下一帧算，P3 注册则可参加当帧 P7。

## 轨迹、参考和验收

### 文本与首差

[src/trace.rs](../src/trace.rs) 是轨迹语法的唯一定义，模拟器输出和参考文件共用。查看参考头和开局记录可运行 `head tests/references/*.trace`。

头为 `stage <stageId>`、`run seed=<i32> counter=<u32>`，随后是零或多行 `member card character phase level favor potential skill skill_level [module module_level]`（没有模组时省略末两项），再是零或多行 `op stamp_word op card row col direction`。`skill` 为 −1 时 `skill_level` 须为 0，否则须为正，读写都核对。stamp_word 为原始 f32 位型（8 位小写十六进制）；操作码 0 部署、1 撤退、2 技能，方向依次为上右下左，行从下向上计。战斗种子不是 Map 种子。其余运行条件（默认模式、难度 1、确定性、自动回放、延迟更新地块、以回收为最终移除时点、无战前对话波）由提取器逐局核对，不写进头。

有记录的帧才写 `F <frame>`，帧号严格递增。逐行写 `阶段 类型 字段…`，单空格分隔、LF 结尾；帧内按执行顺序，不重排。阶段记号是控制器正在执行的 `Phase` 的序号加一（1–9），`on_tick` 外写 `-`。向量逐轴写 8 位小写十六进制位型。`Trace::parse` 失败给行号和期望格式，`Display` 按同一语法还原（`src/trace.rs` 的 `events!`、`Trace::parse`、`Display for Trace`）。

| 类型 | 字段顺序 | 采样点 |
|---|---|---|
| `start` | cost cap limit | StartGame 入口的关卡选项。 |
| `cost` | cost | SetCost 返回后的余额。 |
| `cost_mod` | uid delta | ModifyCost 返回，来源和增量取入口参数。战斗结束后的调用不改变任何东西，提取时略去。 |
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
| `enemy_state` | uid from to | 敌人状态写入，只保留涉及 ATTACK 2、COMBAT 3、STUN 4 或 DEAD 5 的变化（`Event::enemy_state`，模拟器和提取器共用）；其余变化见 `tick` 的 state。 |
| `cast` | uid target cooldown | CastToTarget 成功返回；施放者和目标取入口，冷却取返回 raw。 |
| `anim_event` | uid | _OnReceiveEvent 入口，UID 为施放者。 |
| `effect` | uid target | OnCastOnTarget 入口。 |
| `launch` | uid source key | CreateProjectile 返回；目标取对应 effect，调用参数是挂点。 |
| `fly` | uid position.x position.y time | OnTick 返回，未停止、未到达，时间为 raw。 |
| `fly_end` | uid time | OnTick 返回，已停止、已到达；取入口 UID，不投影回收后的变换。 |
| `proj_reached`、`proj_stop`、`proj_recycle` | uid | 到达、停止、回收入口；回收后 UID 为零的再次停止不投影。 |
| `impact` | uid target force result | DealHitTarget 返回，晚于嵌套伤害；到达时也晚于回收，到期时早于回收，见「投射物的时限」。 |
| `die` | uid | Die 动画。 |
| `cast_end` | uid reason before after | FinishIfNot 返回，冷却取入口和回调后 raw；0 正常，1 自身结束，3 丢失目标。技能的施放也写这一类，冷却是其能力计时器的余量；它没有 `cast` 行，由 `skill` 行开始。共用能力和节点施放的天赋能力也写这一类；其中只有 `_castDirectly` 为假的 `TriggerAbility` 所施放的有 `cast` 行，目标是自己。 |
| `hp_zero` | uid | OnHpZero 入口。 |
| `death` | uid position.x position.y counts | 敌人 FinishMe(2) 入口，计数尚未更新。 |
| `damage` | uid source before amount delta after | ApplyModifier 返回；受击者、来源、原 HP 和请求的伤害或回复量取入口，后者不含输出伤害倍率，来源是 Modifier 中 ObjectPtr 保存的 UID，来源为空则为 0，真实变化与新 HP 取返回，均为 raw。命中先使目标的增益收尾，其 HP 变化另有一条 `recover` 在前，原 HP 仍是收尾之前的值。 |
| `cancel` | uid source reason | 模拟器自定：紧跟被取消的 `damage` 行，uid 和 source 与该行相同，reason 为原生 CancelReason：0 为免治疗、为 0 的命中或没有改变 SP 的 `ClearCharacterSp`，1 为无敌，2 为闪避。提取器对 ApplyModifier 返回 0 的 `damage` 行写出这一类，原因照录，包括模拟器不产生的其他值。 |
| `draw` | index value consumer | `randomImp` 的一次抽数。index 为本局该随机流已抽的个数，从 0 起；value 为 f32 位模式；consumer 为用途，目前只有 `evade`。写在它决定的 `damage` 行之前。 |
| `recover` | uid before after | 模拟器自定：单位一次更新的生命恢复，或一个增益开始、失效、收尾时改变的 HP；前后均为 raw，不变则不写。增益开始的在 `buff_on` 之前，失效的在 `buff_off` 之后。提取器从 `recover54` 行写出单位更新中的生命恢复，从 `hpIn56`、`hpOut56` 行写出最大 HP 降低时的改变。 |
| `skill` | uid sp | 技能施放成功并付出 SP 时，sp 为付出前的 raw。只有这一处记 SP，回复不写。 |
| `buff_on` | uid buff source key | 增益加上，NewBuff 返回。buff 为本局第几个增益，从 1 起；原生的 UID 跨局累计（27440F4），提取器减去开局前最后一个。source 为来源的 UID，没有则为 0。 |
| `buff_off` | uid buff | 增益失效，不论是到期、被移除还是随单位离场，取第一次 MarkFinish；收尾不另写。 |
| `wave` | index start（布尔） | 首次进入波次写 `start`，放行清名单写 `release`。 |
| `action` | wave fragment queue_index action_type | 分派时，执行器之前。 |
| `allocate` | uid | 预览游标、干员或投射物分配；敌人的 UID 随出怪记录。 |
| `foot` | uid offset.x offset.y | Born 内的 MoveController.OnStart，先于同 UID 的 spawn。 |
| `spawn` | uid prefab_key route_index position.x position.y counts | CreateEnemy 的键、路线和位置，配两次追加后的 iterOut 计数。 |
| `tick` | uid state cursor_index position.x position.y velocity.x velocity.y | Enemy.OnTick 返回，含离场后。state 为原生状态机的 `i32` 状态，MOVE 为 `1`；FinishMe 停机后读为 `-1`。 |
| `finish` | uid position.x position.y counts life | FinishMe 的位置，生命更新后的名单和生命。 |
| `recycle` | uid counts | 回收回调移除最终成员后。 |
| `finish_game` | result life counts | 终局链只记一次；`engine::GameResult` 写 `win` 或 `lose`。 |

`counts` 为 `SchedulerCounts` 的五项，依次是 `wave_enemies,final_enemies,spawned_enemies_cnt,spawned_waves_cnt,finished_enemies_cnt`，取原生下标 0、1、3、4、5。脚点偏移和模板的回收计数没有独立查询接口；击杀、有效完成、有效击杀、有效漏怪、阻塞计数和后延迟标志不对外提供。

`trace::compare(expected, actual)` 按序逐条比较两侧全部记录，返回首个 `Difference`：从 1 起的序号、帧、阶段、类型、uid（该类型有 uid 时）、字段、expected 和 actual。同一位置先比帧，再比阶段，再比类型和各字段。只有一侧有记录时，`field=record`，有的一侧给记录文本，另一侧给 `absent`。模拟器尚未产生的类型也只是普通首差，没有豁免。面板首差显示槽下标。字段名：

```text
frame phase kind record index start wave fragment queue_index action_type uid
offset.x offset.y prefab_key route_index position.x position.y
counts.wave_enemies counts.final_enemies counts.spawned_enemies_cnt
counts.spawned_waves_cnt counts.finished_enemies_cnt
state cursor_index velocity.x velocity.y life result
cost cap limit delta card from to period finishes slots character hp row col direction reason
volume count enemy enemies target cooldown before after source amount sp buff key
```

`trace::replay` 按参考头加载关卡、开局，逐帧推进到终局或参考末帧，再比较全部记录；记录一致而仍未终局时报 `Unfinished`。

### 参考的生成

参考是派生文件。[examples/extract.rs](../examples/extract.rs) 只用 `serde_json`，从原生日志重新生成 [tests/references/](../tests/references) 和旁边的 [tests/contact_order/](../tests/contact_order) 的全部文件，后者只有 `REORDERED` 三局：

```sh
cargo run --release --locked --offline --example extract -- .agent-tools/probe/p57-native/raw tests/references
```

接受的对局只在 `RUNS` 一处列出：运行目录、接受的第一局的局序及其后各局关卡。80-p55 从第 2 局开始，前两局的干员没有预制体数据；94-p56c 第 1、2 局末尾失败的部署和技能请求也是输入。92-p56a 第 5 局和 93-p56b 第 2 局的最后一次操作在失败之后，两边都没有执行。文件名为 `<运行>.<局序>.<stageId>.trace`，因为同一关可能在多次运行中出现。投影直接构造 `trace::Record`，写出后用 `Trace::parse` 读回核对，不另有语法。每条记录取其采样行的帧和阶段，按原生行序排列；一行只产生一条记录，唯有被取消的 `damage` 行随后多一条 `cancel`，其余行号重复即报错。提取器先核对全部输入，任一局不合即报错退出、不写文件；全部通过后删除目录中的 `.trace` 再写入，目录中有其他文件则报错。同一输入两次运行逐字节相同。

**终局帧。** `FinishGame` 入口只决定 `finish_game` 的记录位置，不截断该帧。单位事件和局内分配取 `StartGame` 之后、终局帧的 `tickEnd` 之前的行。该帧必须依次出现 `FinishGame`、`tickEnd` 和 `end`，缺失或重复就拒绝。例：`57-refs` 第 1 局 F3163 在阶段 3 记败北（seq 691109），阶段 9 仍有 `anim_event 318`（seq 691375），随后才是 `tickEnd`（seq 691396）。

核对内容：行号连续、每局一个 Manual 结果且帧数等于 tick 行数，`StartGame` 的确定性和三个开关、`DefaultGameMode` 与难度 1、无战前对话波；`spawnOut` 紧跟同局同帧同阶段的 `_DoSpawn` 恢复且九槽差为 `(1,1,0,0,0,0,0,0,0)`；CreateEnemy 两个重载一致；`FinishMe(1) → OnFinish → SetLifePoint → lifeOut`、`FinishMe(2) → OnFinish` 与 `OnRecycle → _OnEnemyRecycled` 逐对成链；调度阻塞计数为零，击杀加有效漏怪等于完成数。`recover54` 行的 HP 改变时 dt 不为 0，因为 dt 为 0 的恢复来自增益改变属性，投影不描述。

技能和增益的投影不猜，读不懂就按名报错：

| 原生行 | 规则 |
|---|---|
| `damage` | 目标类型（字段 10）为 0（HP）才写 `damage`。为 1（SP）时只能是技能的付费或替换的退还：来源是自己，施加成功，`sp52` 前后两值之差等于变化量。付费使 SP 减少，属于一次施放或一次替换：前者同帧同阶段在它之前有该单位的技能能力的 `castSlot`，后者见下；一次只付一次，写 `skill`。退还等于这次替换的付费，且替换的攻击随后以原因 3 结束，两者缺一就报错，不写记录（94-p56c 第 3 局 seq 2110574）。`ClearCharacterSp` 之内的只接受没有 SP 可清的，写 `cancel`（100-p57-k seq 87667）。其余（如类型 5 的 EP、敌人技能的付费）报出类型。 |
| `cast`、`effect`、`castEnd` | 写出的记录不带能力，因此一个单位同时只能有一个能力在施放；上一次的结束晚于下一次的开始时，两者须为同一能力，或上一次就在同帧同阶段结束（替换的攻击接在普攻的结束之内，反之亦然）。`effect` 的能力须是该单位正在施放的那个，或技能的平行组正在施放的另一个子能力（100-p57-m，seq 100620、100679），`castEnd` 的能力须有对应的 `cast`，或就是已付费的那个技能。卸下时直接丢弃的施放（`abilityIn` 的 `DoDetach`，仍在施放且不设打断）不再等待效果和结束。节点或组施放的能力可以与上述的同时进行，见下一行。 |
| `node57`、`return57`，`child57`、`childOut57` | 只用来界定 `TriggerAbility`、`ClearCharacterSp` 和组的结束回调，不写记录。`castSlot` 没有槽位且落在其中时，是节点或组施放的，不算技能；它须属于增益或组所在的单位，否则报错。 |
| `add54`、`mark54` | 写 `buff_on`；同一增益的第一条 `mark54` 写 `buff_off`，第二条来自收尾。`mark54` 没有对应的 `add54`，或增益的 UID 不连续，都报错。一个增益的开始可以带来别的增益，它们的行在前，所以编号可以在同一阶段内补齐。 |
| `node56`、`buff56` | 只读 `Knockback` 和时长为零的 `OnStart`：推动的和没有时长的增益占用一个 UID，没有 `add54`，不写记录。 |
| `state` | 干员进入第一个状态不写；状态机重新开始时先离开到 −1，两行都写 `char_state`（100-p57-k seq 93769、93770）。 |
| `rng` | 只取流 0（`randomImp`）的 `Sample` 行，写 `draw`；`NextDouble` 行是同一次抽数，流 1 和流 2 不写。用途由调用栈的返回地址得出，认不出的报错。行内是 `randomImp` 的槽位，先 0，再 1 至 55 循环；index 由提取器累计，槽位只用来核对连续。 |
| 给自己加增益的技能的一次施放 | 依次要有 `castSlot`、付费、增益和 `castEnd`，缺一项或多一项都报错。增益须在付费之后的同一帧，来源和目标都是该单位，有期限（没有期限的是它的模式带来的天赋增益），`castEnd` 的余量等于时长减去施放以来的步数或多一步，且只有一个。60-p53 没有采集增益，因此不能成为参考。 |
| 平行组的一次施放 | 加增益的子能力之后、付费之前，另一个子能力和组的 `castSlot` 须依次在同帧同阶段，缺一个就报错，组的 `child57` 也须有这次施放；它们的 `castEnd` 都要早于加增益的那个子能力的，后者按上一行核对（100-p57-t，seq 87715–87736、175037–175039）。 |
| 一次替换 | 付费之后同帧同阶段须有该单位的 `replace55`，其 SP 等于付费后的值，没有付费的 `replace55` 也报错。从登记到该能力卸下（`abilityIn` 的 `DoDetach`），该单位只能施放登记的能力，也不能再付费；登记过的能力没有付费就不能再施放。 |
| `hpIn56`、`hpOut56` | 只读由 OnAttributeDirty（27C3B7C）发起的一对：最大 HP 降低使 HP 改变时写 `recover`。没有这些行的旧采集无从得知。 |
| `inject54`、`spotStun` | 探针改变过的对局一律拒绝，头里没有这样的输入。 |

对象回收后才采到的行 uid 为 0，不投影。P3 `template` 行不读取，其 moveSpeed 是误读。

### 每次回归

`cargo test --locked --offline` 用实际 `data` 和提交的 `prefab_data/` 回放 `tests/references/` 下每份参考，任何差异都失败并报首差（[tests/stage_cases/stage_replay.rs](../tests/stage_cases/stage_replay.rs) `every_reference_replays_to_its_last_record_without_difference`）。验收只指模拟器与当前参考一致。

[tests/stage_cases/stage_route.rs](../tests/stage_cases/stage_route.rs) 另核对参考关卡的路线表数，每张表在地图每格都有节点。

逐份查看首差：

```sh
cargo run --release --locked --offline --example stage_replay -- data prefab_data tests/references/*.trace
```

[examples/stage_replay.rs](../examples/stage_replay.rs) 对每份参考打印 `no difference` 或首个差异；任一份有差异、加载失败或到参考末帧仍未终局时，退出码非零。

**数据更新可能使回归失败。** `data` 是外部仓库，链接不锁定提交。遇到以下情况先核对 `eac2158d`，新增成员要明确分类，不能用模拟结果重写期望。

| 变化 | 报告位置 |
|---|---|
| 参考关卡读取的内容改变了战局 | 该局回放测试报首个差异。 |
| 打开的对象增加未分类成员 | `Shape` 指出成员路径；无值的 EnemyData 扩展按前述例外处理。 |
| 重新导出的 `prefab_data/` 改变回放所用预制体的有效值并影响记录 | 该局回放测试报首个差异。若 SPAWN 缺记录或不再准入，该局先报加载失败；准入数和各规则首错数的变化由 [tests/stage_cases/prefab_data.rs](../tests/stage_cases/prefab_data.rs) 报出。 |
