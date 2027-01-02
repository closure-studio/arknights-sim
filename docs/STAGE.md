# 关卡、干员部署、普攻与回放验收

Android **2.8.01**（220），ArkHook FastLoad + Manual，自动回放。游戏数据（镜像 `e21283f9`）、预制体数据和设备使用同一资源版本 `Res:26-12-23-16-37-55-81331393`。**18 个关卡行能加载并跑到胜负，逐帧校准仅覆盖这些条件下的录像所记录的事件。**（[资源包清单](evidence/stage/bundles.txt)第 1–2 行为资源版本和 `libil2cpp.so`）

## 构建与证据

[docs/evidence/stage/bundles.txt](evidence/stage/bundles.txt) 记的是设备文件 `libil2cpp.so`，SHA-256 为 `5fc9093352c4d1aa83c8183a374360cdad7a38270ec4ab8455e4abbf72789c34`。本文 RVA 来自静态分析用的内存映像，SHA-256 为 `57bac22255056069fb67279d04bc59cd4bce8223f08699f59f8bdf02a238c671`。探针在进程中核对代码位置，未逐字节比较两个文件（[docs/COROUTINES.md](COROUTINES.md)「构建与方法」）。

关卡证据中提交预制体数据 `prefab_data/`、资源包清单和 ArkHook 写出的参考 `tests/references/`（格式见「轨迹、参考和验收」）。本文按 seq 引用的原生日志 `.agent-tools/probe/p57-native/raw/<run>/probe/events.jsonl` 仅保存在本地，不提交。旧运行目录也从这个根目录通过符号链接读取。

## 哪些结果经过回放

**整局比对，不设容差。** 一份参考是一局从 LoadAutoReplayGame 到终局帧末的全部行，模拟器的行须按同一次序逐行、逐字段相同，只有 `snap` 的散列和不判定的 `log` 类型不比（见「轨迹、参考和验收」）。每帧末还比全部单位的数值、状态、位置和速度，光环内的目标，阻挡名单，费用、生命和波次计数，所以没有自己的行的变化也在当帧末显出差异。

**各局含有的机制。** 以下各局和本文按 `120-r2a` 等名称引用的录像已于 2027-01-01 删除，只作出处。现有参考见 [P7](../P7_FRAME_MATCH.md)。`70-p54` 和 `71-p54c` 第 0 局有一次手动技能：付费前的 SP、SKILL 状态、增益的开始和结束，以及其间的治疗。`93-p56b` 第 0 局有治疗附带的闪避、来源离场时在途的治疗和泡泡的同键增益，第 4 局有可颂的光环、模式天赋、撤退和再部署，第 1 局有翎羽击杀得到的费用和她的全额退费，第 2 局有芙蓉的治疗和技能、卡缇治疗自己；第 3 局有两个干员同一步进入光环，见「接触的派发次序」。`80-p55` 第 2 局有自动技能和替换普攻的技能：斯图尔德、可颂和吽的 16 次付费及其后的施放、投射物和伤害。`94-p56c` 第 0 局有幽灵鲨的二技能和一次两个目标的普攻；第 1、2 局有她的 1、3 级模组；第 3 局有缠丸的模组、流星的一技能和治疗，可对照切换模式前后的光环进入次序；第 4 局有流星的两次二技能（六个敌人中的五个、命中前的减防）和泡普卡的普攻。`92-p56a` 的六局有可颂的二技能：1、7、10 级共八次施放（一次没有目标），依次推动、晕眩和伤害，以及失衡中每一步的位置和速度。`95-p56d` 第 0 局有 10 秒的二技能之后的晕眩，第 1 局有给已死亡的攻击者加的增益，第 2 局有转身中的受击挂点，第 3、4 局有推动，第 5 局有目标已满血时治疗附带的增益和幽灵鲨的 2 级模组。`96-p56e` 的两局有光环的主人阵亡而受益者还在场，见「天赋」中的光环。`100-p57-c` 有洋灰的特性：阻挡时才回复 SP，开关各 24 次；`100-p57-t` 有熔泉一技能的两次施放，两次都没有可标记的敌人；`100-p57-full` 和 `100-p57-dead` 有途雅的治疗弹：前者到达时目标已满血，后者到达前目标已死亡。

日常参考在 `tests/references/`，全部录像在仓库外，见「参考和回归」。关卡、种子和操作见各文件头；`log 1` 的 extra 是胜负（1 胜，2 负），同帧的 `snap` 有余命。下列命令按文件统计记录和单位帧末，不计文件头和帧标记；把 `unit_end` 换成其他类型即可统计该类行。

```sh
for f in tests/references/*.trace.zst; do
  zstdcat "$f" | awk -v f="$f" '
    $1 ~ /^[-1-9]$/ { rows++; if ($2 == "unit_end") ends++ }
    END { print f, rows, ends }'
done
```

**可加载不等于已回放。** 将下文 `support_census` 输出的可加载关卡与 `zstdcat tests/references/*.trace.zst | awk '$1 == "stage" {print $2}' | sort -u` 比较，即可找出日常参考没有的关卡。这条命令和下一条都只看日常参考；全部录像是 `../battle-recordings/batch-*/*.trace.zst`，其中有的加载失败或与模拟器不同。

**回放见过的只是一部分。** 用 `zstdcat tests/references/*.trace.zst | awk '$2 == "create" {print $4}' | sort -u` 取日常参考实际生成的敌人键，`stage_replay.rs` 的 `every_enemy_of_the_matched_references_is_admitted` 核对其中逐帧一致的各局生成的个数。其余准入的预制体每个字段都有读取者，但日常参考中没有。`Abilities.NoPreOneshotAnimation` 的见证仅来自 `main_04-02`。

参考轨迹之外的校准数据和 Python 模型的比对不属于 Rust 回归测试，不能据此扩展支持范围。

## 如何开局

[src/trace.rs](../src/trace.rs) 的 `trace::simulate` 是独立模拟入口。参考头提供资源版本、`stageId`、战斗种子、阵容与原始操作，**不提供本局难度、模式或账号剧情状态**。`Run::load` 和 `Stage::load` 从关卡行取 `difficulty`、`diffGroup`；`trace::simulate` 按录像格式 4 的约定使用最终难度 `NORMAL`（1），难度组为 `NONE`（0）。`Run::load_with` 的显式 `BattleInput` 优先；它与 `StoryState` 都是内部接口。参考头没有外来符文包，走自动回放。预览、临时敌人、预置临时体和落位都在开始前分配。对象和增益的编号以 `state 0 1` 行的计数为零点，所以参考头不带计数器。

**播放输入。** `BattleInput.story` 指向 `StoryState`。`playback` 按剧情键或对话信号给出 `Vec<(u32, String, Blackboard)>`，依次是从本次开播起算的固定帧偏移、命令名和参数板。第 0 帧可立即执行，同一帧保持输入顺序。最后必须有 `end`，例如 `[(2, "end", 空板)]` 表示播放到第 2 帧。缺结束、倒序、结束后还有命令或命令未登记都会拒绝。动作 2、3 的条件通过、非回放动作 11 和非回放波前后信号缺少所需记录时，加载报 `playback.<键>`；条件不通过不要求记录。动作 7 的演出另读 `opera/<key>.json`，`duration` 解锁不取消未到时的节点。

| 接口 | 约定 |
|---|---|
| `arknights_sim::stage` | `GameData::open` 读取数据根，`GameData::over(&base)` 让它缺的干员、技能、模组、敌人、buff 模板和 buff 行取自另一份已打开的数据，`PrefabData::open` 读取预制体数据目录，`PrefabData::open_over(dir, &base)` 只需目录里有与 `base` 不同的记录。`Stage::load(&data, stage_id, &prefabs)` 返回只读关卡或 `LoadError`。`Run::load(&data, stage_id, &prefabs, &input)` 另解析运行条件。`GameData::assemble(&prefabs, UnitRef)` 返回一个单位的参数、模式和缺失资源，见「单位装配」；`PrefabData::modes(key)` 只返回模式引用。`stage_ids`、`enemy_keys`、`admit_enemy` 供普查，`enemy_record`、`tile_record` 和 `asset_record(AssetKind, key)` 返回记录原文。 |
| `arknights_sim::engine` | `BattleController::with_global_counter(seed, counter)` 用默认模式创建控制器。需要轨迹时先 `record_trace()`。第 0 帧在 `on_tick` 外 `start_game(Arc<Run>)`，失败的操作逐帧重试；不要重试用 `start_replay(run, false)`。然后逐帧 `on_tick`，开局和每帧结束后查询 `game().unwrap().checked_result()`：`Ok(None)` 继续，`Ok(Some(result))` 为胜负，`Err(BattleError)` 表示本局不支持，应停止并报告原因。旧 `result()` 只读原始结算，不校验本局是否受支持。 |
| 查询和复制 | `Game` 提供 `stage`、`cost`、`life_point`、`counts` 和 `result`。`enemies()` 按登记表 UID 顺序给出实例和敌人，可查 `prefab_key`、`map_position`、`cursor_index`、`state`（见 `src/entity/enemy.rs` 的 `EnemyState`，停机后为 `None`）。克隆各有自己的关卡副本（地块会被改写），局内状态、回收计数、敌人和已有轨迹各自复制。 |
| 调用错误 | 重复开局、跑过帧才开局、开局后才请求记录、手动 `recycle(id)` 回收单位槽均 panic。终局帧后再 `on_tick` 不 panic，照样多跑一帧（26D90E8），调用方要在 `checked_result` 给出结果或错误时停止。`trace()` 返回已记录的 `arknights_sim::trace::Record` 切片，未请求记录时为 `None`。`trace::simulate` 按头开局。操作被拒绝时 `Simulation.result` 为错误，达到帧上限仍未结算时为 `Ok(None)`，两者都可保留部分录像。 |

[调度器](../src/engine/battle/scheduler.rs)是 `engine::battle` 的子模块。`math` 不依赖库内模块。[read.rs](../src/read.rs) 是读字段、记失败的公共层，供各模块使用。[parts](../src/parts/mod.rs) 按类名登记战斗零件并读它们的原始字段，依赖 `engine` 和 `entity`，不认识关卡、阵容和预制体；`stage` 用它构造战斗数据。`stage` 使用 `engine` 的定点数与时间步长，并用 `entity` 的战斗模板（`Combat`、`Mode`、`Attack` 等）和经 `engine` 重导出的 `Panel` 构造战斗数据；`entity` 读取 `stage` 的地图与路线，并使用 `engine` 的定点数、随机数和对象标识。两者都不依赖 `trace`。`trace` 的事件只用值类型，`replay` 经 `stage` 开局并驱动 `BattleController`。敌人和干员只改自身，状态变化以 `(from, to)` 值返回；引擎改 `Game`、登记表和轨迹，启动协程，单位状态行只由 [state.rs](../src/engine/battle/state.rs) 的 `change_state` 写入。阶段 3 先执行敌人更新再回调 `TickEvent::Tick`。

**只实现确定性模式。** Manual 驱动置 `BattleController.isDeterministic = true`。位置存储和回收时的图形挂点按四位小数舍入；没有非确定性选项。阶段 6 的物理回写不是一次位置存储。干员、敌人和预览游标的玩家归属均为 `PlayerSide.DEFAULT`；标为不活跃会把敌人从主、晚两轮更新名单中排除。此过滤分支只有静态依据，参考局不这样运行（RVA `0x2B8667C`、`0x2C04954`、`0x29D63F4`、`0x29D667C`）。

**约定而非录像事实。** 旧入口的进度为 0、玩家等级为 1、本关状态为 3，没有旗标；并不假定所有关卡都已通过。`Story::allows` 根据剧情行判断是否播放。没有剧情行时 `allowMissing=true`，仍须播放。真正播放时要有按固定帧排序的命令和明确的 `end`，缺少时按 `playback.<key>` 报错。播放和跳过都可能让出一次，不能从耗时推断播放与否（`0x46218C8`、`0x2A3F3D0`、`0x414F12C`）。

**忽略热更新。** 模拟的是未打热补丁的 2.8.01，绝不打开 `[uc]lua/` 下的文件。若 `[uc]lua/hotfixes/` 的模块改了模拟路径，例如修改 `Enemy.Spawn`，变的是客户端，模拟器不变，也不会报警。

## 支持集和加载失败

**自动切换。** 默认模式和单位切换自己的 `SwitchMode` 字面目标在加载时检查。切换别的单位、黑板选出的模式、开关技能和复活指定的模式在切换时检查；技能和节点按模式号取范围时，在读取时检查。`SwitchMode` 指定的模式不存在或已是当前模式时不切换、不报错。已有但不能执行时保留原模式，按局记录并打印第一次拒绝的帧、单位键、UID、模式号和 `ModeError::reason()` 返回的原始 `LoadError`。手动 `switch_mode` 的错误仍直接返回调用者，不计为自动切换失败。

**单位动作特效。** 有全局 `effect_index.json` 时只用它；否则单位动作、命中特效和部分投射物动作可用 [actions/effect_index.json](../prefab_data/actions/effect_index.json)。覆盖目录中的同类索引整份替换，不合并。`CreateEffect` 的 `_effectKey` 为空时，每个模板使用者都按合并了预制体字段的黑板检查 `effect`，执行时再读实际板。仍为空则节点返回 false；非空但未收录则拒载，执行时才出现的未知键由 `checked_result()` 返回 `BattleError::Effect { frame, key }`，与 `BattleError::Mode` 共用首错记录。来源及闭包验证见[导出说明](../tools/prefab-export/README.md#单位动作特效)。

**元素损伤。** 普攻或弹道可直接耗尽元素值，不一定经过会加载爆发 Buff 的 `ApplyFixedElementDamage`。实际爆发时若表中指定的 Buff 未装载，`checked_result()` 返回 `BattleError::ElementBreak { frame, key }`，本局不可作为有效结果。表中没有该元素行则仍不触发爆发。

**加载和执行的边界。** 主波次中有键的 SPAWN 即使排在预计败北之后，也要检查敌人引用和路线。分支可能只供取路，不能据此要求它的敌人也在表中。实际生成时才发现缺键或缺路的，由 `spawn_error` 报告，普通固定步暂停；这不是当场判负。缺路的预览当场完成，不阻塞片段。见 [Stage::parse](../src/stage/level.rs) 和 [spawn_enemy](../src/engine/battle/scheduler/spawn.rs)。

普查使用同级数据仓库 `ArkHost/ArknightsGamedataPure`（由 `data` 链接），不跳过任何条目：每个关卡行（只有剧情、没有战斗的单列为 `story`）、每个敌人预制体、敌人库的每个等级，以及 `character_table` 的每名干员和 `char_patch_table` 的其他形态（没有预制体的只试一个配置，有的按表中的解锁条件，试玩家在各阶段能带的技能等级和模组；有技能可用就必须带一个）都各有一段，写明能加载，或列出全部原因及其类别；随后是各类条目的合计和按原因的汇总（失败数、条目数），最后是能加载的键。同一份数据的输出逐字节相同。键的基线在 `tests/baseline/`，由 [tests/stage_cases/keys.rs](../tests/stage_cases/keys.rs) 逐键核对，只能增加。下列数量为 `eac2158d` 所用数据和旧预制体子集的基线，不能推算全量导出后的支持数（[examples/support_census.rs](../examples/support_census.rs)）。

```sh
cargo run --release --locked --offline --example support_census -- data prefab_data
cargo run --release --locked --offline --example support_census -- data prefab_data tests/references
```

第二条只普查一个目录的录像：每局的全部原因，然后按原因列出影响的局数和只差这一项的局数。加载失败时，除了读取器遇到的错误，还会单独试读收集到的每个 Buff 模板和弹道，报出没有登记的节点、组件和没有接通的事件（[Collected::inventory](../src/stage/collect.rs)）。这样补报的项（位置以 `template`、`projectile`、`record` 或 `inventory` 开头）是可能用到的，不一定都挡住加载；未登记部件里面的参数问题仍要等部件实现后才看得到。

| 范围 | 结果与依据 |
|---|---|
| 关卡行 | 3,720 行，3,378 行有关卡文件。基线的 18 行（MAIN 14，DAILY 4，`tests/baseline/stages.txt`）都能加载；敌人和路线接通之后能加载的更多，数量以合并提交上的普查为准。 |
| 支持集外 | 按本局可达的文件、组件、字段和外部输入报错。关卡元数据的旧分类数量不代表当前拒绝数。 |
| 预制体 | 2,245 个敌人键中，基线的 129 个（`tests/baseline/enemies.txt`）都准入。准入只说本体能读，不等于支持一关。 |
| 剧情 | 有文件的行合计 613 个 STORY，478 个无对应行，44 个符合下述形式。 |

### 数据来源和错误顺序

`GameData::open` 一次读取 `excel/stage_table.json`、`levels/enemydata/enemy_database.json`、`excel/story_table.json`、`battle/battle_misc_table.json`、`battle/level_script_table.json`、`battle/ep_breakbuff_table.json`、`excel/character_table.json`、`excel/token_table.json`、`excel/char_patch_table.json`、`excel/skill_table.json`、`excel/uniequip_table.json`、`excel/battle_equip_table.json`。它们提供关卡身份、等级条目、剧情条件、场景重定向和脚本索引。按需读的关卡文件提供选项、地图、路线、波次、动作、敌人引用和 Map 种子。镜像是第三方提取结果，不含预制体的控制器常量、挂点和地块类，也不给出局内分配前的 UID 计数器。

一次加载报出全部失败，`LoadError::failures` 按读取顺序给出（[src/read.rs](../src/read.rs)）：先是关卡行和关卡侧表，再是关卡文件，最后是阵容、敌人和操作。读不出来的一项只跳过依赖它的部分；文字相同的失败只报一次。每条失败属于三类之一（`Failure::kind`）：

| 类别 | 失败 |
|---|---|
| 缺零件 `Kind::MissingPart` | 类没有登记 `Unregistered`，事件还没有触发处 `Unwired`（带上由哪个任务或玩法来触发），字段没有读取者 `Unread`，以及 `Refused` 中以战斗部分命名的各项 `Rule`（`Abilities`、`Skills`、`Levels` 等） |
| 数据错误 `Kind::BadData` | 必需数据根、公共表及其他文件不可读 `Read`，JSON 语法错误 `Syntax`，缺必需成员或类型错 `Shape`，引用不成立 `Reference`，`Refused` 的 `Rule::Data` |
| 不在范围 `Kind::OutOfScope` | `Refused` 的 `Rule::Scope` |

`levelId` 指向不存在的文件时，在关卡表的 `stages[<id>].levelId` 处报 `Refused`。路径的 `[]` 代表任一下标（`src/read.rs` 的 `Object::close`；`src/stage/level.rs` 的 `GameData::read_level`）。

### 成员分类

打开一个对象，就逐名处理其成员。**读取**把有类型的值交给加载器；**限定**要求中性值或指定常量；**按名忽略**不看成员的值，并注明是原版不读、不影响战斗，还是由哪个任务来读（`Unused`）。未选择的字典行、未生效符文的正文不展开。只有 `EnemyData`（数据库 `enemyData`、关卡 `overwrittenData`）及其 `attributes` 放行无值的未知成员：`null` 或含 `m_defined: false` 的对象。已识别的定义包装读 `m_defined`，为真才读 `m_value`，否则忽略后者（`src/read.rs` 的 `Object::close_enemy`；`src/stage/parameters.rs` 的 `defined`）。

下表列出 Stage 按名忽略的主要字段。`buildableType`、`advancedBuildableMask` 和格板由 Stage 读取，部署时判断。分类依据是字段用途和取值调查，不是对所有原生读取者的穷举证明（函数除 `EnemyRow::read` 在 `src/stage/parameters.rs` 外，均见 `src/stage/level.rs`）。

| 对象 | 按名忽略 |
|---|---|
| 关卡表顶层（`GameData::open`） | mapThemes、tileInfo、forceOpenTable、timelyStageDropInfo、overrideDropInfo、overrideUnlockInfo、timelyTable、stageValidInfo、stageFogInfo、diffGroupTable、storyStageShowGroup、specialBattleFinishStageData、recordRewardData、apProtectZoneInfo、antiSpoilerDict、storylines、storylineStorySets、storylineTags、storylineConst、cgGalleryDisplays、cgGalleryGroups、cgGalleryCgs、sixStarRuneData、sixStarMilestoneInfo、sixStarCompatibleInfo、conditionalDropInfo |
| 关卡行（`GameData::read_level`） | unlockCondition、zoneId、code、name、description、hardStagedId、sixStarStageId、dangerLevel、dangerPoint、loadingPicId、canPractice、apCost、apFailReturn、etItemId、etCost、etFailReturn、etButtonStyle、apProtectTimes、diamondOnceDrop、practiceTicketCost、dailyStageDifficulty、expGain、goldGain、loseExpGain、loseGoldGain、passFavor、completeFavor、slProgress、displayMainItem、hilightMark、bossMark、appearanceStyle、stageDropInfo、levelMapId、canMultipleBattle、startButtonOverrideId、mainStageId、sixStarDisplayRewardList |
| `battle_misc_table`（`misc`） | effectBlacklist、particleEffectManagerConfigs；`miscConfig` 忽略 palsyOverflowEffect、AUTOCHESS；prdBaseProbs 等 P6 |
| 关卡根、`options` | 根的 levelId、environmentSe；选项的 displayRestTime 只供显示，enemyTauntLevelPow、deployCostPostDelta、deployCostPostDeltaMinCost 不从文件取值 |
| 波次和片段 | name |
| 动作（`action`） | isValid、actionId、randomType、refreshType；非 SPAWN 的 count、interval、autoPreviewRoute、autoDisplayEnemyInfo；除 SPAWN 和预览外的 routeIndex |
| 剧情行（`GameData::story`） | needCommit、videoResource、trigger、setProgress、setFlags、completedRewards |
| `EnemyData`（`EnemyRow::read`） | name、description、numOfExtraDrops |
| `attributes`（`EnemyRow::read`） | spRecoveryPerSec。12 个免疫成员（`IMMUNITIES`，`src/entity/flags.rs`）为真时各记一次永久的免疫计数，见「免疫」 |

**敌人数据的读取。** 每个数据库条目和 `overwrittenData` 只由 `EnemyRow::read` 读一次，`Stage::load`、`Run::load` 和 `GameData::assemble` 共用；`EnemyLayers` 是唯一的叠加规则：每个成员取最后一个已定义它的层，都未定义则保留 AttributesData 构造默认值。读取的成员缺失报 `Shape`，路径为 `<敌人 id>.value[i].enemyData.…` 或 `enemyDbRefs[i].overwrittenData.…`。数据库 2,522 个条目的成员全部齐全，故一律必需。5,725 份 `overwrittenData` 中，下列所读成员有缺省，缺省视为未定义：motion、notCountInTotal（各 103 份）、tauntLevel（8）、epDamageResistance、epResistance（各 103）、damageHitratePhysical、damageHitrateMagical（各 214）、epBreakRecoverSpeed（608）、blockVolume（1,388）；其余必需。

**地块实例。** `SpawnTokenOnTileAbility` 的 `_tokenToSpawn` 是独立实例，不是 `SpawnTokenOnTileByIDAbility` 的宿主关联卡。仅转换召唤物时，角色表与形态表未命中再查 `token_table`（4633488–4633510）。实例的等级 0 保持原值，属性取第一个关键帧（2BD90D0、7104124）。逐格先向已有角色施放动作，再检查黑名单和生成条件；`_spawnLikePredefine` 只对本次赋值后的首次生成尝试生效（3040680、30549E0、3054CD0）。未支持 `_spawnSelf`。

**干员行的读取。** 运行和装配共用 `MemberTables::member`（`src/stage/parameters.rs`）的结果，所读成员缺失报 `Shape`。属性帧中从 epDamageResistance 起的五个成员在 character_table 的 6,013 帧中全部缺省：阶段帧保留构造默认值，信赖帧按增量 0 处理。12 个免疫成员取干员等级所在两帧中较低的一帧（`0x434EB8C`–`EC3C`），与敌人的一样各记一次永久的免疫计数；信赖帧的不起作用（`0x434E8D4`）。随包数据的这些帧中全部为 false。

干员行、它的阶段、关键帧、天赋和特性、技能槽、专精，以及模组的两张表，读完都收尾：没有读过、也没有按名忽略的成员报 `Unread`。国家、组织和小队取 `mainPower` 和 `subPower` 中的，行里的同名三项只供界面（`0x2BD9188`–`B8`，随包数据中两处相同）。`characterPrefabKey` 须是成员所用形态的 ID，为空时算干员的 ID（`0x2BD9064`）。原版在战斗里读、规则还没有的：`position`、`rarity`（P6，校验器和卡牌筛选），`overrideTokenKey`、`tokenKey`、`tokenAttributeBlackboard`（T11，召唤物）。

**关卡行的可选成员。** `sixStarStageId` 用于导航（`0x4C64E8C`），`sixStarDisplayRewardList` 用于奖励展示（`0x4C650A4`）。加载器按名忽略两者，也不根据下列选关、功能入口和展示字段自动选择符文包或玩法：sixStarBaseDesc、advancedRuneIdList1、advancedRuneIdList2、canUseCharm、canUseFirework、canUseTech、canUseTrapTool、canUseBattlePerformance、useSpecialSizeMapPreview、battleFinishLoadingPicId、extraCondition、extraInfo。未分类的字段仍报 `Unread`。

### 逐项加载条件

以下合并同类字段列出支持条件。除标为可缺省或按名忽略的成员外，必须能按给定类型读取。整数读为 `i32`，浮点从 JSON 数经 `f64` 收窄到有限 `f32`。格坐标为 `row,col`，向量为 `x,y`。表中的“空”不把不同类型的空值混用（`src/read.rs` 的 `Field::int`、`Field::float`；`src/stage/level.rs` 的 `Neutral::check`、`grid`、`vector`）。

| 关卡侧字段 | 通过条件 |
|---|---|
| `stages[<id>]` | 存在，`stageId` 等于键。`levelId` 非空引用，为 `levels` 下的相对路径；用原始 `levelId` 区分大小写查 `levelScenePairs`，命中时按其中的 `levelId` 重定向一次。数据路径取小写的 `levels/<levelId>.json`；场景另取 `sceneId`，为空或未命中时用原始 `levelId`（`0x2A10AD0`、`0x2BFE19C`）。 |
| 关卡行与选关索引 | 难度 `NORMAL/FOUR_STAR/SIX_STAR` 对应 1/2/8，组 `NONE/EASY/NORMAL/TOUGH` 对应 0/1/2/4；先合成难度，再选符文。`isSkillSelectablePredefined` 参与注入。不用 `stageType` 或导航名单筛关。默认 0，BossRush 5 需 `bosswave`；`act1vhalfidle_zone1` 需要 `HALF_IDLE`（19），不按默认模式开局。 |
| 脚本索引 | 按阵容角色、敌人关内键、运行 `levelId` 末段、模式、符文指定的 misc 条目收集。按键只加载一次 `levelscripts/formal/<key>.json`，检查节点类型、编号和引用。每次加入运行实例重新登记当时全部头，不能把重复的登记合并。 |

| 关卡文件（`src/stage/level.rs`、`rune.rs`、`preset.rs`） | 通过条件 |
|---|---|
| `options` | 初始生命至少 1。读人数、费用、回费、移动、转向、训练、可选卡与配置板。触控禁用位不影响战斗；默认模式没有通用 `maxPlayTime` 倒计时。 |
| `randomSeed`、`runes` | 负种子缺原始 `Environment.TickCount`。外来包、CrisisV2、关卡依次读，只有关卡按难度掩码过滤。`optionalRunes` 不自动选择。`level_predefine_tokens_random_spawn_on_tile` 按行列取格子权重，在重要随机流上排序一次，按预置顺序排除其他装置所在格。`level_shuffle_deck_cost` 仍缺 `UnityEngine.Random`。动态能力按 `dynamicability/<key>` 查清单；用到时按组件和模板校验。 |
| 根成员 | `globalBuffs` 和符文追加的环境分别查 `globalbuff/<key>`、`envsystem/<key>` 清单记录。`operaConfig` 独立读 `opera/<key>.json`，缺件报文件。`tilesDisallowToLocate` 交给部署。`excludeCharIdList`、`runtimeData`、`mapId` 仍须空；`cameraPlugin` 仅影响画面。 |
| `predefines`、`hardPredefines` | 预置卡与地上实例分开。四星难度且 `isHardTrainingLevel` 时才用 hard 表的角色卡；其余三组从普通表取。按所选行读别名、隐藏、位置、朝向、技能、模组和覆盖板，缺失预制体报实际键。技能和天赋覆盖只给落位实例；配对装置卡继承宿主卡的别名和隐藏位。先给卡编号，落位时再给宿主编号。没有显式槽位时，仅从带玩家或助战标志的卡号恢复低 20 位槽号。 |
| `mapData` | `map` 是非空矩形，元素为合法地块下标。width、height 若给出须与矩形相符。tags 是静态地图标签。effects、layerRects 须空。`blockEdges` 写明格子、方向和挡住的移动方式，见 [P5_BATTLE_FRAMEWORK.md](../P5_BATTLE_FRAMEWORK.md) 第 18 章。 |
| `mapData.tiles[]` | `tileKey` 解析为已登记的地块。每格保留自己的黑板，`tile_blockable` 控制近战阻挡，`tile_bind` 连接同名格组。格上 effects 只影响画面，playerSideMask 为 0–255，passableMask 为 0–3，heightType 为 0 或 1。 |

| 波次、分支与动作（[src/stage/schedule.rs](../src/stage/schedule.rs)、`GameData::story`） | 通过条件 |
|---|---|
| `waves[]`、`branches{}.phases[]` | 可以有空波、空片段。两级延迟、`maxTimeWaitingForNextWave`、advancedWaveTag 照读。分支动作不能带 randomSpawnGroupKey：原版在那里用 `UnityEngine.Random`，抽值无法确定。 |
| 动作 | `actionType` 在 `src/parts/schedule.rs` 中有执行器，或是空槽 EMPTY（13）。剧情、对话、教程、预置和模式事件分别交给播放输入、部署或模式的执行器。`managedByScheduler` 缺省为假。 |
| SPAWN | 主波次有键时，须是关卡里的敌人，routeIndex 须指向 `routes[]` 中的步行或飞行路线。空键占位、预览、分支的键和 `extraRoutes[]` 下标不做这项检查。随机组预处理由模式选用，先抽完所有组，再逐片段删落选项、同包项和所有空键项。 |
| STORY、教程 | `disabled` 或非重复且已有记录时跳过；其余按进度、玩家等级、旗标和逐关闭区间判断。没有状态时再查 ActFun。需要播放但缺观察输入时拒绝。跳过剧情时在分派当帧扣回片段阻塞数（`main_00-06`，`0x2A3F3D8`）。 |

| 路线和敌人（`src/stage/level.rs` 的 `route`、`checkpoint`；`src/stage/enemy/`） | 通过条件 |
|---|---|
| SPAWN 所用 `routes[]` | startPosition、endPosition 和有位置的检查点（0、6、8、10）在图内。allowDiagonalMove、三个 visitEvery 开关、spawnOffset、spawnRandomRange 照读，走不通不是加载错误。 |
| `checkpoints[]` | 可无检查点，也可以等待开头。种类登记在 [src/parts/checkpoint.rs](../src/parts/checkpoint.rs) 的 `CHECKPOINTS`：0 至 10。3、4 在玩家固定时间首次达到出生快照中的片段、波次起点加等待时长时放行（`main_00-03` 的 15、25 秒和 `main_00-11` 第三波的两个 30 秒）；9 在 BossRush 中从 `advancedWaveTag == "bosswave"` 的原下标表取目标；进入时释放当前波，目标波开始时只把分配号未变、仍运行的敌人重新加入该波名单。time、reachOffset、reachDistance、randomizeReachOffset 照读。 |
| 全部 `enemyDbRefs[]` 和 `enemies[]` | ID 两两不同，预制体键可以相同。`useDb` 为真时数据库须有这个 ID 和等级（负数取第 0 行）；为假时 `overwrittenData` 不能为 `null`。`enemies[]` 的键取非空的 `alias`，没有则取 `key`，已有同名引用的略过；它自带整行数据，后来版本才有的成员可以不写。引用和自带的由同一个函数 `enemy_rows` 列出，装配和参数查询共用。分支和召唤可以用其中任何一个，所以没有动作提到的也要能加载。等级取所求等级以内的各行依次叠加，遇到第一个更高的就停（`0x442F898`）。 |
| 每个敌人的数据 | 先叠数据库中从 0 到所求等级的各行，再叠 overwrittenData（`GetComputedEnemyData` `0x442F718`、`0x442FA2C`）。预制体键取叠出来的，都没有定义则拒绝（`0x442F7D4`）。`notCountInTotal` 排除总数和受管名单，`_delayToBorn` 和 `_onlyDelayToBornOnTileStart` 决定建队时的出生补偿。 |
| `enemy_database.enemies[]` | key 唯一。lifePointReduce 为非负整数，levelType 为普通（0）、精英（1）、首领（2）或未定义（算普通；首领的元素上限加 1000，`0x26860A8`）。motion、moveSpeed、skills、talentBlackboard、spData、viewRadius 照读。 |
| 每个 SPAWN 预制体 | `prefab_data/` 中有对应敌人记录，且依次通过下节所有规则。 |

## 预制体数据

**来源与校验。** [prefab_data/](../prefab_data) 是 [tools/prefab-export](../tools/prefab-export/README.md) 的 `--all` 导出，资源版本 `26-12-23-16-37-55-81331393`。 [bundles.txt](evidence/stage/bundles.txt) 记录 `libil2cpp.so`、资源索引和 1,091 个包的身份。包取自安装包或设备拉取目录，按 `hot_update_list.json` 核对长度和 MD5；`anon/*.bin` 的 MD5 是占位值，只核对长度。仓库不含安装包和资源包。换版本时同时提交 `prefab_data/` 和清单。JSON 只记资源事实，不记准入结论。

**交叉验证。** 敌人和地块记录自首次导出起逐字节不变，当时由不用导出器代码的两个验证器核对：从 JSON 重建的预制体表（敌人 2,245 行 × 28 列、地块 124 行 × 6 列）SHA-256 为 `980e5576ed07c0871cb6eee1ef10233d777c2b2602d3cf40bf7c49c0c7b0f44d`，与 `ac6ae7b` 提交的表相同；177,202 个对象按包内类型树重新序列化后与原始字节相同，556,709 个引用一致。这两个验证器不提交。本次 `python3 tools/prefab-export/check.py prefab_data` 核对 19,176 条记录、349,814 个对象、883,930 个引用、8,940,357 个浮点值，比较了 7,818 组动画事件。旧清单中的 2,583 条记录与新文件逐字节相同。

**文件身份。** `manifest.json` 的 `source` 记录下表其余各文件的 SHA-256；`schema.json`、`unread.json` 和每个记录的 FNV-1a64 也记在 manifest 中。`operators.txt` 和 `enemies.txt` 只供选取部分记录时使用，不限制 `--all`。

| 文件 | SHA-256 |
|---|---|
| `prefab_data/manifest.json` | `4b0cf83ae1a93e926270f80ff419a3ed3f6b08d97f53680926c3e69f0c631520` |
| `bundles.txt` | `9323cb2a790290d460e2666f33e4fbffd749e04b3b665e110394db2874636df3` |
| `enemies.txt` | `e8192e586d6ffb8228e09a9dbdd98ae399d4889c0ec32e91c8c3dc2d32d10b40` |
| `operators.txt` | `0540453f45ed28f6b4127bdeac61406ca8400ef050402af21c6e90f311e3ea73` |
| `requirements.lock.txt` | `15a69f841a4fba21e01a41654dad9beb7d93b6e5a97c6c01419e0269af30bc88` |
| `enemy_database.json`（游戏数据 `levels/enemydata/`） | `bd6f6c1c6dceb4601a3d1e8c4596af4cde4d2f4b46d2c4353e1f7623208e6e50` |
| `character_table.json`（游戏数据 `excel/`） | `b69abc286d207b5c66afbb8f736cd7b90b283efca36fc9f59abcb44560e28773` |
| `token_table.json`（游戏数据 `excel/`） | `9e20f88ce631e15113f385d29a539a9ff6455c50f693ab6541e73745c922146b` |
| `skill_table.json`（游戏数据 `excel/`） | `8697371e5a75f3a961b5bc9648a4f27b1eb0381cecbd530aa5a80a5656860169` |
| `uniequip_table.json`（游戏数据 `excel/`） | `64228ec7f0fd0a70bc60e052f2282cd7782ce552d047f6f0ead459bf43289be9` |
| `battle_equip_table.json`（游戏数据 `excel/`） | `8234235bc8d3b603e2b385960fe4f2e134dfb1a74aa8365f6e0d51467a8ed2c9` |

### 数据格式

每次扩充只增加 kind、记录和 manifest 成员，已有记录逐字节不变。Rust 读取方为 [src/stage/prefab.rs](../src/stage/prefab.rs)。各类文件均为 UTF-8、LF、末尾 LF，每行一个元素，紧凑分隔，非 ASCII 不转义。

| 文件 | 内容 |
|---|---|
| `manifest.json` | `format` 为 `arknights-sim-prefab-data 1`；`resource`、`source`；`schema.json` 的 FNV-1a64；各包的 `externals`；`unread.json` 的 FNV-1a64（成员名 `unread`）；`absent`；按 (kind, key) 严格递增的 `prefabs`，每项给 kind、key、bundle 和记录文件的 FNV-1a64。下表列全 13 种目录；键中可有空格，包含尾空格（如 `module/uniequip_002_vendla .json`），不能修剪。`absent` 每行一个被所选记录引用、但所在包不在清单中的资源（cab、pathID、type、bundle、referencedBy）。Rust 还读取可选的 `zeroMixBundles`：含干员自定义过渡，且所导出骨架的 `defaultMix` 和逐对 `duration` 均为零的包名。旧清单无此字段时不启用下述过渡队列。 |
| `schema.json` | 939 个类型，每类一行，`tree` 是包内类型树原样。类型键：原生类为类名，脚本为安装包 MonoScript 中的 `命名空间.类名`，其中没有的写 `md4:<32 位十六进制>`。 |
| `enemy/<键>.json`、`tile/<键>.json` | 分别 2,245 个和 124 个，共 177,202 个对象。每行 `[pathID,类型键,值]`：导出器写出的首个是根 GameObject，其后先序列出 GameObject、其 `m_Component` 所指组件、按 `m_Children` 顺序的子树；读取器不依赖行的位置。值按类型树逐位置编码，不带字段名。浮点为 binary32 位型的 8 位小写十六进制，其中 92,794 个为 `80000000`。PPtr 保留为 `[m_FileID,m_PathID]`，`m_FileID` 为 k（≥1）时指该包 `externals` 第 k 项；为 0 时指空引用或包内对象。 |
| `character/`、`token/`、`skin/` | 干员 475、召唤物和装置 987、皮肤 1,174。编码同敌人记录，目录和键共同决定身份。非默认皮肤的键为 `<单位>_<skinOrPrefabId 小写>`，烘焙同键。 |
| `skill/`、`module/`、`projectile/` | 技能 1,574、模组部件 2,289、弹道 3,236。技能取 `overridePrefabKey` 或各级 `prefabId`，模组部件取 `resKey`。 |
| `dynamicability/`、`envsystem/`、`globalbuff/` | 动态能力 208、环境系统 91、全局 Buff 990。三类都从清单定位，通过同一套类型树、层级和引用检查。动态能力按自身的 pathID 空间绑定；环境按组件顺序读系统、管理器和执行器；全局 Buff 按脚本类读目标、增益、牌增益和来源。没有另一个关卡组件文件格式。 |
| `bake/<键>.json` | 3,174 个 `GameData/BakeMuzzleData` 资源（`BakedSpineData` FlatBuffer，签名 `c02f39`）。干员用 `<键>_defaultskin`，召唤物和装置用 `<键>_default`，敌人按预制体键取。成员依次为 `asset`（TextAsset 名和 pathID）、`signature`、`faces`（每行 face、md5、skipZeroFrameUpdate）、`events`（每行 `[face,动画名,eventTime[],events[]]`）、`mountPoints`（每行 `[face,动画名,挂点类型,bakedStepInterval,frameCount,trsData[]]`）。字典按键排序，重复键、缺省的字符串、向量或表字段、eventTime 短于 events 时导出失败；缺省的标量取 FlatBuffers 默认值（0 或 false），与游戏自身的解包一致。时间和 trsData 为 binary32 位型。 |
| `spine/<CAB>_<pathID>.json` | 3,239 个 SkeletonDataAsset。键为该资源所在序列化文件的 CAB 名和 pathID，记录中 SkeletonAnimation 的 `skeletonDataAsset` 经本包 `externals`（fileID 0 时为本包）即可找到。成员依次为 `skeletonDataAsset`、`skeletonJSON`（`.skel` TextAsset 的名称和 pathID）、`hash`、`version`（均为 3.8.99）、`animations`（按文件顺序每行 `[动画名,时长,[[时间,事件名],…]]`）。时长按 Spine 3.8 `ReadAnimation` 取各时间轴末帧时间的最大值，与文件中的帧时间逐位相同；`skeletonDataModifiers` 非空时导出失败。`AnimationData.speed` 已序列化在动画器的 `_animations` 或各面的 `animations` 中，不重复记录。 |
| `spine_mix.json` | `mixes.py` 从同版原包增量导出的骨架混合表。用 spine 键和摘要绑定；`defaultMix` 和 `mixes` 中的 `duration` 是 binary32 位串。`from`、`to` 为该骨架的原动画名，区分方向，显式零优先于默认值。`unavailable` 按包列出缺少原始输入的骨架，保留原取样方式，不作为零混合证明。 |

**MeshAnimator 补充索引。** [legacy/clips.json](../prefab_data/legacy/clips.json) 与[来源包清单](../prefab_data/legacy/sources.json)由 [legacy.py](../tools/prefab-export/README.md#meshanimator-的-legacy-片段) 单独生成，不改 `manifest.json`、`unread.json` 和基础包清单。此版 124 个唯一引用，20 条 `clips`，104 条 `missing`；两表按 `(source,pathID)` 排序。`source` 为本包名或 `externals[fileID-1]` 原文。`name,wrapMode,sampleRate,first,last` 取片名、循环方式、采样率和全曲线首末键时间；`paths` 为相对 Animation 的所有 Transform 曲线路径（`Renderer.m_Enabled` 只参与计时）；`curves` 仅保留挂点及祖先的通道（`path,kind,pre,post,order,keys`）。键依次为时间、值、入/出斜率、加权模式、入/出权重，浮点均为 binary32 位型。`PrefabData::open` 校验补充索引的资源版本、摘要和曲线结构。`legacy_clip(bundle,fileID,pathID)` 不按名称补缺。`open_over` 可复用同版基础索引，提供新索引时整份替换。缺包不代表挂点静止。

**未读内容。** `unread.json` 共 25,393 项：1,091 个包索引、21,924 个层级外资源、518 个资源文件、9 个脚本为空的组件和 1,851 个非战斗容器。`absent` 为空只说明清单所查外部资源没有缺项，不保证模板表、运行输入或所有战斗资源齐备。未导出项见[框架第 38 章](../P5_BATTLE_FRAMEWORK.md#38-验收)。读取器沿 `SkeletonAnimation.skeletonDataAsset` 查找，不按资源名反推单位键：例如 `enemy_1043_zomsbr` 的骨骼名为 `enemy_1043_zomsabr`。敌人和地块记录中 807 个 `SerializedState` 字符串按原文保存，是游戏自身带 `$type` 的 JSON，不展开。

**层级。** 读取器只按链接还原层级：根是唯一没有 `m_Father` 的 Transform 所在的 GameObject，节点和组件的顺序取自 `m_Children` 和 `m_Component`。父子、组件与所属对象须互相指向，每行恰好到达一次；重复、成环和孤立的对象报 `Shape` 并给出其位置。指向不存在的对象一律报 `Failure::Reference`，给出字段、下标和目标 ID。错误只影响首次请求该记录或其依赖的调用者；单位模式的引用错误由 `modes`、准入或装配报告。

**加载。** `PrefabData::open(dir)` 读取 manifest 和 schema，核对格式、种类、键的顺序、包索引和 schema 摘要；不打开任何记录，不读 `unread.json`。`enemy_keys()` 只查索引。首次请求某个 `(kind, key)` 时，按原文字节核对 FNV-1a64 再解析 JSON。单位还按需取烘焙、皮肤和骨架，外部骨架按 `externals[fileID - 1]` 的 CAB 与有符号 pathID 解析。每条记录独立缓存原文、解析值和判定，或缓存加载失败；换文件后须重新打开目录。依赖本局黑板和模板的装配仍在使用处进行。

`record(kind, key)` 区分未列入清单的 `Ok(None)` 与 `Read`、`Syntax`、`Shape` 等错误。摘要不符指向清单中的 `prefabs[i].fnv1a64`；层级或字段不符指向记录。`asset_record`、`enemy_record`、`tile_record` 只取可读原文，不代表组件已准入。全量文件检查用导出器目录的 `check.py`，不能以打开目录代替。见 [prefab_data.rs](../tests/stage_cases/prefab_data.rs)。

**模式引用。** `PrefabData::modes(key)` 按 `_modes` 顺序返回敌人或干员的各模式，每个模式给出 `_combat`、`_attack`、`_attackTrigger` 及触发器的选择器（[src/stage/prefab/modes.rs](../src/stage/prefab/modes.rs)）。身份只看有符号 64 位 pathID，同一 ID 共用一个能力定义，定义含类名和 `_metadata.blackboardPrefix`。`[0,0]` 是空槽。其余解析失败报 `Failure::Reference`，给出记录文件、字段路径、fileID 和 pathID，并区分本地无此对象、外部引用和类型不符（给出期望和实际类型），不找替代组件。错误只影响所属单位，`open` 不因此失败。SelectorTrigger 及其子类取自身节点上的选择器（RVA `0x2B49758`），GroupTrigger 只在 `_isOverrideSelector` 时取 `_overrideSelector`（`0x2B45BA8`），其余触发器没有选择器。

**天赋组件。** 同一次解析按层级顺序读出全部 BasicTalent 子类组件：键（`_overwriteTalentKey`，空则取节点名，`0x2A777EC`）、所在模式（位于某模式节点之下，`0x2BD5C44`；否则为根天赋）和接收其攻击参数的模式。只有 Talent 及其子类提供攻击参数，`_attackBlackboardModeIndex` 为负时不限模式，否则只限该下标和 `_extraAttackBlackboardModeIndices`（`0x2A87044`）。收集顺序按 `GetComponentsInChildren` 推断，被调函数没有符号。

**地块。** `tile/<键>.json` 要有唯一登记的地块主组件，见 [src/parts/tile/live.rs](../src/parts/tile/live.rs)。非空 `_tileKey` 优先于文件键；`_forceBoxCollider` 也能产生墙。允许纯显示的 `EffectHolder`。`TileBlackboard` 在关卡板及格符文之后覆盖同名键；授予地块 Buff 时受者也是来源。芦苇按下、左、右、上检查相邻格，格上有人也会着火。地块选择器可按当前模式和格板键的有无筛选。

**下文样本口径。** 下文的 20 名干员、24 个技能、26 个模组部件、18 个弹道及相应通过数，指扩充前的实测样本，不是 13 类全量导出的支持率。

### 敌人预制体

[src/stage/prefab/enemy.rs](../src/stage/prefab/enemy.rs) 的 `read` 按字段名读根、单位类、移动控制器、刚体、碰撞体和动画器，数值照用。`admit_enemy` 只问敌人本体能不能读；模式、技能和天赋由 `GameData::load_enemy` 一并判断。失败报 `manifest.json: <预制体键>.<字段>` 和原因，一次报出全部。以下情况拒绝：

| 位置 | 要求 |
|---|---|
| 根 | 初始化物理前重置根的旋转和缩放，子节点保留原变换；单位类登记在 `UNITS`；移动控制器登记在 `parts/registry.rs` 的 `MOVE_CONTROLLERS`。根上的脚本也要有读取者，没有的按类名拒绝 |
| `_animator` | 动画器、FaceSwitcher 和骨架按组件里的引用找，不看节点名；各层的位移、旋转和每个轴的缩放都算进挂点和脚点（`0x26B45C0`、`0x26B0A34`、`0x2B7BED0`）。或是 `STILL_ANIMATORS` 中没有骨架的一种（如 `EmptyAnimator`、`MeshAnimator`） |
| `Rigidbody2D` | 必须有，质量为正。连续或离散照读：离散的不算撞击时刻（libunity 58F4B8）。动态且参与模拟的还须：不自动算质量、不受重力、不插值、只锁定旋转 |
| 碰撞体 | 取刚体的第一个非触发器（`0x2B8CA10`），在第 9、19 或 28 层；圆或任意尺寸、方向的胶囊，形状和质心按客户端的算法由尺寸和所在节点的变换算出（libunity 56E330、57A598、58AF98）。材质引用没有导出的按名拒绝。身体半径只取根上第一个碰撞体，它不是圆就是 0（`0x2B8C910`–`9D8`） |
| `_ignoreBlockMode` | 0，导出中没有别的 |
| 其他脚本 | 有人引用的由引用者判断；只供显示和声音的列在 `SHOWN`；其余按类名拒绝 |

**单位类。** 单位根上的脚本按类名选一个实现，登记在 [src/parts/unit/mod.rs](../src/parts/unit/mod.rs) 的 `UNITS`；没有登记的类按类名拒绝。公共流程的每一步在 [class.rs](../src/engine/battle/class.rs) 的 `UnitClass` 中有一行：原版的函数、方法名和公共做法。类可以换掉一步，也可以在公共做法前后加自己的；没有写的步骤用它所继承的类的，最后是公共做法。引擎只从这一个入口调用这些步骤。敌人的类：

| 类 | 内容 |
|---|---|
| `Torappu.Battle.Enemy` | 敌人：状态、更新、离场、等级带来的元素上限、身体朝向 |
| `Torappu.Battle.PropLikeEnemy` | 继承敌人，只换“写入修正”（2BB6AF8）：受到的伤害不论大小都扣 1 点生命，实际变化记 −1；治疗不起作用。`_acceptSpecificDamageType` 为真时只认 `_acceptDamageType` 和真实伤害，别的修正（治疗也算）写入失败；`_hasSp` 为假时技力修正写入失败；`_onlyAffectSpecificModeIndex` 为真时只在 `_specificModeIndex` 模式下如此，别的模式同普通敌人。`_basicEffects` 只是特效 |

| `Torappu.Battle.EnemyGiantBoss` | 延迟登场，等待期间算活着，SP 不动（`0x2BA3364`、`0x2BA3AD0`、`0x2BA3C18`）；配了 `_locateTileEffectKey` 和有效召唤物的，登场时在身下各格放上它，先清走格上的干员（`0x2BA34B4`、`0x2997B1C`）；阻挡和按格查询逐个比登记的子格 |
| `Torappu.Battle.FootballEnemy` | 任何伤害和推动都改写力；碰到的对象执行 `_actionsWhenCollide`（`0x2BA5AF4`、`0x2BA6478`、`0x2BA6F1C`） |
| `Torappu.Battle.EnemyRistar` | 推动写下受击上限，不产生冲量；不能被拉（`0x2BA4918`、`0x2BA4A38`）；受击计数的模式里，受伤后从计数增益的黑板重读 `hit_count`（`0x2BA4828`、`0x2BA4730`） |
| `Torappu.Battle.BounceEnemy` | 被拉时清掉碰撞体的共用材质，结束后还回（`0x2B59FE8`、`0x2B5A0C8`） |
| `Torappu.Battle.TakeDamageMoveBackEnemy` | 受到的伤害按比例化成倒退的路程（`0x2BBD2B0`） |
| `Torappu.Battle.FollowerEnemy`、`BObjectFollowerEnemy` | 站在宿主处，宿主没了就死（`0x2BA5128`、`0x2B58FA0`） |
| `Torappu.Battle.TraceTargetEnemy` | 追击时换用追踪目标的游标（`0x2BC0E0C`、`0x2BC14C4`） |
| `Torappu.Battle.EnemyLikeNeutral` | 同 `Enemy` |

`_sideTypeIndex` 的 0、1、2 依次为友方、敌方、中立，三种都准入。

**零的符号。** 实测 4 个键的 13 个根旋转样本、9 个 FaceSwitcher 局部 x 样本与 P3 表只差零的符号。旋转和位置按值比较，不把这些符号当作运行时输入。

## 从开局到终局

**回放覆盖的机制**是上述条件下的加载、SPFA 路线表、调度队列与原生排序、等待、Map 抖动出怪、BORN → MOVE、WALK 和 FLY 路线上的转向与避障、四位小数舍入和物理回写、新取与复用时的脚点、MOVE 和 WAIT_FOR_SECONDS 检查点、无检查点路线、出口与生命、失败、延迟回收、波次放行、多波衔接、最终轮询与胜利。移动只涉及参考局实际生成的预制体。下文区分记录能比的结果、从指令得出的规则和从样本拟合的计算。

### 装配和帧内服务

`BattleController::assemble` 让实际模式初始化并重置随机流，建格子、环境、关卡图、全局 Buff、牌组和调度器，再落位预置单位。预置落位期间立即改写格子，批末统一重算路线。第 7 步更新地图；第 8 步保留并行脚本位置，本版没有对应的头。第 9 步恢复超出指令预算的主脚本。第 14 步更新对话，同帧结束的对话在第 15 步协程轮询后关闭。`executeactionarray` 使用提供的指令表、对话板和来源 8，不按文本猜时长。第 16、17 步更新全局 Buff 和环境，环境动作来源为 16。

本局七个全局黑板通道独立，地图的运行标签在 LEVEL 通道计数。地块、角色共享数据和环境各有自己的板。全局 Buff 先按目标判定再按键计次，按实例撤销；复活和类别变化先撤再试授。魔法回路按对象累计进入和离开，固定恢复时净值为正发 48、为负发 49，零不发。

### 地图和路线

| 规则 | 依据与测试 |
|---|---|
| 地图左下为原点，格 `(row,col)` 读 `tiles[map[H-1-row][col]]`。格心为 `(col,row)`，不加半格。`GridPosition::from_vector_position` 先 y 后 x，提升到 `f64` 后就近取整，中点取偶。 | RVA `0x44374E4`、`0x4155BE8`、`0x4155E14`；[tests/numeric.rs](../tests/numeric.rs)。 |
| `passableMask` 的位 0 管 WALK，位 1 管 FLY。按终点和各 MOVE 点反向建表。从可通行的目标出发，FIFO 依次看上、右、下、左，查邻格能否反向走回。未访问或新距离严格更短才改写；同距保留先到者。按行、列递增原地平滑 next，不重算 distance。 | RVA `0x297F748`、`0x297F09C`、`0x297F220`、`0x297F2D0`、`0x297F3A4`。 |
| `Stage::route_node` 查询 `RouteMap::Target` 或 `Checkpoint(i)`。路线下标越界、未被 SPAWN 使用、占位路线、WAIT、检查点下标越界或位置在图外都返回 `None`。已有表内的无效格仍返回节点，distance 为 −1；终点为 0，两者都没有 next。 | [src/stage/route.rs](../src/stage/route.rs) 的 `Stage::route_node`。 |

### 调度和出怪

1. `StartGame` 在 F0 同步启动调度协程，进入第 0 波并让出，首次恢复在 F1 阶段 7。调度等待用 [P2 协程](COROUTINES.md)：`N(t) = max(1, roundTiesEven(f32(t / dt)))`，所以波次前后各等零秒也各用一次恢复（RVA `0x2A31050`、`0x26F9928`）。
2. 每片段单独建队列。令 `b = action.preDelay + fragment.preDelay`，片段延迟不另等。查到 SPAWN 的敌人时先做一次 `b = max(0, b - delayToBorn)`。按 `b + interval × i` 展开，i 从 0 开始；若自动预览，再追加 `b - 3` 和 `(b - 3) + 0.3` 两项类型 1。显式预览用 `b` 和 `b + 0.3`。STORY 和敌情展示各只在 b 加一项。各步用 `f32`。原生快排只比偏移，闭区间取偏左中点作枢轴，等值也交换，不是稳定排序（RVA `0x2A31558`、`0x2A3BF28`、`0x682693C`）。
3. 前一偏移初始为 0，仅正差值等待 `N(差值)`；每个分派项还占一次恢复。**每个实际分派的队列项先记一条 `action`**，下标是排序后的位置。预览有自己的 UID 和路线游标，回收前调用完成回调；出怪另取 UID 并依次记 `foot`、`create`、`spawn`（RVA `0x2A39768`）。
4. Map 独用 `LegacyRandom(level.randomSeed)`，不是战斗种子。按出怪顺序先 x 后 y 在各轴 `[-r,r]` 取偏移，即使范围为零也抽两次。格心加抖动后存为位置 p；游标定位点 `L = pos + (-抖动)`，不是脚点（RVA `0x2965E18`、`0x29829DC`、`0x2B866CC`）。
5. `_DoSpawn` 先取序号，再创建敌人。受管、计入总数且出生后仍存活的进入最终名单；没设 `dontBlockWave` 且不是分支或分支指定了 `forceBlockWaveInBranch` 时才同时阻塞波次。`create` 在两次追加之前，`spawn` 在追加完成、让出之前，所以计数只写在 `spawn` 中（RVA `0x2A3C948–0x2A3CC44`）。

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
- **存储和回写。** `VisualObject.mapPosition` 读 `transform.localPosition`。`SetPosition` 以及阶段 3 敌人状态机每次更新末的 `TruncateCurrentPos` 均逐轴写入四位小数：`round4` 在 `f64` 中乘 10,000，就近取整、中点取偶，再除 10,000 转回 `f32`；绝对值不小于 `1e16` 或 NaN 时原样返回（`2BD7E7C`、`2BD805C`、`2B908E8`、`2BD8210`、`2BD8288`、`2BFCD78`、`9227424`）。
  - 阶段 6 先同步 Transform，再走物理。场景列表中参与模拟且醒着的敌人根刚体（动态或运动学）把世界姿态写回 Transform，不要求有速度或本步移动。若没有物理位移，逐轴得到 `f32(f32(pos+o)-o)`，不舍入。位置变化可唤醒刚体；睡着的根体不写，重复往返已回写的位置不改变值。关闭对象、回收或 `m_Simulated=false` 不回写；阶段 7 才放下的单位要等下次模拟（libunity `561B14`、`56111C`、`57DFE4`、`561C7C`、`561CF0`–`561E38`、`57EFD0`）。
  - 随后才轮到已登记的 UNBALANCE 调用 `SetPosition(mapPosition)`，帧末保留四位小数。若阶段 7 才进入失衡，当帧还保留阶段 6 的值（`26D9650`、`26D9718`、`2B98950`、`26D9764`）。DISAPPEAR 等 0.3 秒后在阶段 7 关闭对象，下一次状态机更新的舍入才不再被覆盖；阶段 3 进入时，相隔九帧（`2B9A998`、`2B9A9F4`）。
- **检查点。** 状态更新后再更新游标。MOVE 以 L 到目标格心距离不超过 0.05 为到达；无效格分支见 SB4。WAIT_FOR_SECONDS 在开始时取 `Fp(time)`，逐次减 `delta_play_time_fp()` 并以 0 为下限。等待给零方向，速度仍可衰减，位置不一定不变。它和调度器的固定秒数等待不同（RVA `0x29781CC`、`0x2978EAC`、`0x2978F4C`、`0x297C4A4`）。

### 出口、生命和终局

**出口在本次移动之后。** 阶段 3 的同一次 `Enemy.OnTick` 内先移动、再更新增益和能力，然后仍存活的才更新游标并检查出口（2B8D5D8、2B8D6D0）；在自己的更新中因增益死亡的敌人游标不动。L 必须落在终点格且到格心距离平方 ≤ `0.05f²`。支持集的 visitEveryCheckPoint 为假，指令不要求游标已走完；但参考局的出口样本都已走完。样本中的出口均为 `tile_end`，但这不是扣命条件。默认模式的有害离场路径没有按地块键判断是否扣命（RVA `0x2B8D17C–0x2B8D1B0`、`0x2D93140`），不能从样本推出任意地块的行为。满足退出条件则进入 REACH_EXIT，`FinishMe(1)` 停止状态机（RVA `0x2B8D6D0–0x2B8D790`、`0x2975ACC`、`0x2982CAC–0x2982DBC`、`0x99EBEA4`）。状态和冷却先更新，因此 ATTACK、COMBAT 中离场时，先以原因 1 结束施放，再由 2 或 3 到 7，然后解除阻挡（`0x2B92DB4`、`0x2B95448`、`0x2B93BA8`）；STUN 拒绝状态 7，由 FinishMe 强制停机，直接由 4 到 −1（`0x2B95848–88`、`0x27BE424`、`0x462C6D0`）。未走完的阻挡位移就地终止（`0x2B89CD4–D1C`）。这三种离场只有静态依据和场景测试，采集中只有从 MOVE 离场的样本。

**战斗中漏怪按该敌人的 lifePointReduce 扣生命，最低为 0。** 先移出波次名单、增加完成数，再扣生命。扣量为 0 也照常结算，不改变波次等待和总数统计，也不能据此推断死亡惩罚。非 1 扣量只有静态依据（RVA `0x2D93128–0x2D9316C`、`0x26CDD00–0x26CDD60`）和场景测试，尚无原生参考。加载器保证初始生命至少 1、敌人 lifePointReduce 未覆盖、isUnharmfulAndAlwaysCountAsKilled 为假、没有全局增益或含 NORMAL 位的符文。扣量作为以该敌人为来源的修正，游戏模式和来源的增益可以改它或取消它；先扣临时生命，再扣普通生命（`0x26CEF0C`、`0x26ED41C`–`0x26ED9B8`）。`alwaysWinWhenFinish` 不建模，按假处理；已知置位路径 CAMPAIGN、主线 15 的类型 9 动作和 Act7Fun 活动模式都被加载条件排除。参考局未见败北改判（RVA `0x2A361CC`、`0x2D93140`、`0x26D31C4`；[docs/BATTLE_FINISH.md](BATTLE_FINISH.md)）。

**失败发生在致命敌人自己的阶段 3 更新内。** 生命写为 0，默认模式同步执行 `FinishGame(LOSE) → _DoFinishGame`。记录依次为该敌人的两行 `unit_state`（进入 REACH_EXIT，再停机）和 `log 3`，终局的 `log 1` 和 `state 2 3`，最后是扣生命的 `log 10`。**当帧继续跑完**：后面的敌人照常移动，物理回写、阶段 7 和晚更新照常执行。只停调度器宿主，不停池的回收等待。同帧再漏怪和回收到期的后果只有静态依据，见 SB9、SB12。终局帧后不再推进（RVA `0x26CDD20`、`0x2D93088`、`0x26D345C`、`0x2A42568`）。

**离场不等于回收。** 设漏怪帧为 L₀。延迟 1.0 秒来自代码（`_useSpecificDeadAnim` 为 1 的敌人死亡后改用自己的 `Die` 片段时长，2B930EC–104；没有导出它的骨骼就拒绝加载），L₀ 阶段 7 就能首次恢复。若战斗继续，L₀+1 至 L₀+29 仍更新，先舍入位置，再沿出口方向用原转向控制器和已有速度移动。方向依次判左、右、下、上边界，内部出口见 SB10。L₀+29 阶段 7 回收、注销，才移出最终名单（RVA `0x2B8F42C`、`0x2B87378`、`0x2982B1C`、`0x2B8DB64`、`0x2A36EF0`）。

**波次放行和胜利看不同名单。** 设 T 为本波末项分派帧，B 为最后一个波次成员移除帧。片段首次轮询在 T+2，波次放行为 `W = max(T+3, B)`。放行只清波次名单；零后延迟结束才加波数，有下一波则在 W+1 开始。末波经 `FinalSchedule` 和最终等待，首次最终轮询 `P₀ = W+3`。调度器先于回收协程登记，同在阶段 7 时先轮询后回收。末次回收在 R，则胜利帧为 `max(P₀, R+1)`。可按帧对照 `recycle` 和 `log 1`（RVA `0x2A3AFCC`、`0x2A35E48`、`0x2A3AA38`）。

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
| SB12 | 致命帧阶段 7 到期的回收仍执行，`recycle` 记在 `log 1` 后面。 | 致命帧回收，F641 |

**哪些变化靠参考局查不出。** 录到的致命帧没有第二次漏怪、到期的回收或到期的调度步骤。败北帧的 `FinishGame` 之后未见到期输入。`57-refs` 第 1 局此时仍更新干员 316（F3163，seq 691155，状态 2 不变），但轨迹不记这次状态检查。生命转换的 `isPlaying` 检查（X5）只有 SB9 场景能查出被删；终局停止调度器（X6）由 SB9 和 SB12 两个场景检查；保留池宿主（X7）只有 SB12 场景检查。三者都是静态场景固定到模型，没有录像走到这些区分点。把池计数加一提前到漏怪也只有 P1 能检出。跳过致命帧后半段可由 `main_00-05` 和带阵容的 `main_04-02` 的记录检出。

出口、稳定寻路（STABLY）和转向力上限都没有恰好相等的判别样本；本版准入关卡的 WAIT 时间都是整秒，参考局区分不了定点和浮点倒计时。不能把指令中的比较边界或计时表示说成由录像证明。

**不比对、不建模的范围。** 不额外还原逐对象派发顺序和预览游标对象行为；除枪口和受击挂点、左右和正反朝向、转身以及部署和在场时的地块高度外，不算图形朝向、高度、当前地块、移动距离记账、`blackboard.isHanging`、`m_lastMoveDirVec`、`pdir`、完整骨骼动画、池内对象身份和预加载量。`nextTurn` 只用于敌人朝向。不算波次和片段起始时刻。技能、增益和天赋的准入按各自的读取器和登记表判断。`randomImp` 除闪避外也用于随机分支等判定。不完整模拟触发器碰撞、投射物特效和召唤物。`randomTrivial` 只在投射物的随机延迟、仅图形投射物的起始相位和已收录特效的随机步骤处抽取，其余消费者不模拟。不模拟终局帧之后、Manual 外的驱动和头部约定之外的开关取值。轨迹也不直接记录预览更新、最终轮询、下一格、避障缓存或等待计时器。

## 运行入口、面板和卡牌

**头中的输入。** `member` 按编队次序列出全部成员，包括未操作的干员；`op` 的时间是原始位型。开局的 `card` 行先按编队次序，再列配对卡。配对卡不写成成员。加载时的分配没有行，已计入编号的零点。

**运行准入。** [squad.rs](../src/stage/squad.rs) 在关卡准入之外核对最多 12 张不同卡、职业分支（centurion、charger、corecaster、dollkeeper、duelist、fastshot、fearless、guardian、physician、protector、siegesniper）、阶段、等级、潜能（0 至 `maxPotentialLevel`）、模组、已解锁的天赋（见「天赋」；干员和模组的候选合为一份）、皮肤和正反两面的本地骨架与 Start 动画。只接受非负的时间戳（同一时刻的几条按 `ReplayController` 的 `LegacySort` 排，270B604）、地图内坐标、方向 0–3、与位置类型相符的可部署地块。操作码为 SPAWN（0）、WITHDRAW（1）和 SKILL（2），见「时序」和「技能」；只有带手动技能的成员接受 SKILL（自动技能在客户端每次都被拒，2A541AC），被动技能的成员本身就不能加载，见「技能准入」。`skill_level` 是主技能等级与专精等级之和（`0x4238150`），须在 1 至该技能的等级数之间；`skill` 为 −1 时须为 0。所选技能须已解锁：等级不超过 7 时看 `unlockCond`，超过时看 `levelUpCostCond` 中对应的一项，该表为空仍看前者（`0x4429974`）；阶段和等级按先后顺序比较（`0x44289D4`）。未解锁时客户端转换阵容即抛出异常（`0x2BD89CC`、`0x2BD9C40`），这里按 `skill` 拒绝。

**参数来源。** [parameters.rs](../src/stage/parameters.rs) 读取技能等级行、天赋和特性候选、敌人天赋与技能参数，每张黑板各带来源。规则均取自指令：

| 对象 | 规则 |
|---|---|
| 技能 | 取 `levels[skill_level - 1]`（`0x452CC1C`）。客户端把过大的等级截到末档，这里拒绝。`rangeId` 为 `null` 或空时沿用干员范围。 |
| 天赋、特性 | 每项按（阶段，等级，潜能）降序取首个已解锁的候选（`0x4428AB4`、`0x4642704`），与表内顺序无关。模组天赋按原生顺序对全部候选排序后取首个已解锁项（`0x4428C48`）；其他来源的首选解锁条件并列时拒绝。`validModeIndices` 非 `null` 时须为整数数组。 |
| 潜能 | 前 `potential` 项依次相加（`0x3B35428`）。只接受最大生命、攻击、防御、法抗、费用、阻挡数、攻速和再部署时间的 ADDITION，没有标志，不取黑板值；其他情形按路径拒绝。CUSTOM（1）本身不加属性，只供 `requiredPotentialRank` 比较。 |
| 模组 | 见下文「模组」。 |
| 敌人 | 从等级 0 起依次叠加到所求等级，再叠加关卡 `overwrittenData`（`0x442F718`、`0x442FA2C`）。`talentBlackboard`、`skills` 没有 `m_defined`，空值沿用前一层。黑板按原键删除后追加（`0x4430784`）；同键技能用后者的字段，两张非空黑板合并，移到末尾（`0x4430BD8`）。 |
| 黑板 | [blackboard.rs](../src/engine/blackboard.rs)。`valueStr` 为空即数值。查找和 `assign` 不分大小写，`assign` 就地替换并采用新键（`0x4350C4C`）。取前缀区分大小写，去掉前缀后键转小写（`0x4352CAC`、`0x4350E5C`）。`attack@` 投影是派生视图，原黑板不变。 |

键为 `null` 的行跳过（`0x4351BA0`，如 `enemy_10101_crgun` 的 `biu`）；空键拒绝，非空键保留原字符（包括换行）。空 `valueStr` 且省略 `value` 时数值为 0。仅大小写不同的重复键按原次序保留，查找取第一个（`0x4350038`、`0x4350C48`）。

**皮肤。** `Member.skin` 为 `None`（默认皮肤）或 `skin_table.json` 中 `charSkins` 的键。录像的 `skin=` 在成员行末，独立于模组；旧录像不带此字段，仍用默认皮肤。所选皮肤须属于该干员及其形态，预制体、烘焙和各面骨架齐全；特效替换的目标须在动作索引中且只有画面，否则在加载时拒绝。`_battleLogicConfig` 启用时，事件和枪口取自 `sourceBakePath`（27A7E3C）。

**模组。** `Member.module` 为 `None` 或 `Module { id, level }`，`id` 是 `uniEquipId`，`level` 从 1 计。

| 输入 | 客户端 | 这里 |
|---|---|---|
| 其他干员的模组、未达 `unlockEvolvePhase` 和 `unlockLevel` | 阵容转换不拒绝：前者照用，后者给属性并记错误日志（`0x2BD83AC`、`0x2BD8920`、`0x2BD8CB0`）。但玩家没有该模组时，自动回放在开局前即被拒（`0x4635A28`），所以这类阵容不会出现 | 按 `module.id` 拒绝 |
| 表中没有的 id 或等级 | 玩家不可能拥有，自动回放同样被拒（`0x4635A28`） | 按 `module.id` 或 `module.level` 拒绝 |
| 证章（`uniequip_001_*`），`battle_equip_table` 中没有等级 | 不给任何东西（`0x2FD8D88`） | 等级须为 1，同样不给任何东西 |
| 衍生物部件，`validInGameTag` 或 `validInMapTag` 非空的部件 | 战斗没有相应模式或标签时跳过（`0x2BD9318`–`0x2BD9420`） | 按是否为衍生物、游戏和地图标签过滤，不匹配时跳过 |
| 部件的 `resKey` | DISPLAY 不装配预制体；TRAIT 和 TALENT 分别查找能力和天赋 | TRAIT 和 TALENT 须有非空键，选到已解锁的候选才装配。DISPLAY 可以带键，但不能替其他部件提供键；其余部件的键须为空 |

`attributeBlackboard` 的键与潜能的八项属性对应，其他键拒绝。TALENT 和 TALENT_DATA_ONLY 部件选出的候选替换 `prefabKey` 相同的自身天赋，没有相同的则只追加，都排在自身天赋之后（`0x2BD96D8`–`0x2BD9720`、`0x2FDAB48`）。TRAIT 和 TRAIT_DATA_ONLY 部件选出的候选替换特性，后一个部件优先（`0x2BD95B0`、`0x2FDA514`）。启用的候选合为一张表，只有来源区分出自干员（`Source::Talent`、`Source::Trait`）还是模组（`Source::Module`）。以上规则来自指令和构造数据的测试；带模组的干员有四局设备记录，都整局比对：94-p56c 第 1、2 局和 95-p56d 第 5 局的幽灵鲨，模组依次为 1、3、2 级；94-p56c 第 3 局的缠丸，模组 1 级。

**天赋部件。** TALENT 部件按 `resKey` 从 `module/<键>.json` 取天赋。按名称替换或追加到根或模式，挂载顺序取决于所在节点（`0x2FDBE6C`、`0x2FDBF7C`）。同一预制体可分别按 TALENT 和 TRAIT 装配，先挂天赋，再挂独立特性（见 [global_aura.rs](../tests/stage_cases/global_aura.rs)）。只有根能力而没有天赋时，TALENT 仍按该部件的 `resKey` 拒绝。

原样本的 26 个部件中，幽灵鲨的 5 个、缠丸的 3 个、`shotst_equip_1_*_p1` 和 `cement_equip_1_*_p1` 当时可以执行。下表是其余 12 个当时的首个拒绝原因，不代表现在的准入结果（见 [traits.rs](../tests/stage_cases/traits.rs)）：

| 部件 | 原因 |
|---|---|
| `bubble_equip_1_1_p1`、`bubble_equip_1_2_p1`、`bubble_equip_1_3_p1` | 能力类 ToggleablePassiveBuffAbility |
| `hmau_equip_1_1_p1`、`hmau_equip_1_2_p1`、`hmau_equip_1_3_p1` | 模板 `damage_resistance[IncludePure]` 的 `ON_TAKE_DAMAGE[0].$type`（受击时的 DamageScale） |
| `toddi_equip_1_1_p1`、`toddi_equip_1_2_p1`、`toddi_equip_1_3_p1` | 模板 `toddi_e_002[atk]` 的 `ON_CALCULATE_DAMAGE[0].$type` |
| `tuye_equip_1_1_p1`、`tuye_equip_1_2_p1`、`tuye_equip_1_3_p1` | 模板 `heal_scale_up[hpratio][LE]` 的 `ON_OUTPUT_MODIFIER[1].$type`（FilterByTargetHpRatio） |

**单位装配。** `GameData::assemble`（[assembly.rs](../src/stage/assembly.rs)）是唯一入口，接受阵容成员、敌人键加等级，或关卡中的敌人引用，返回参数、按序的模式、启用的天赋组件和 `unresolved`。每个参数带来源；`unresolved` 列出缺失的资源、不支持的设置和没有接收者的参数，各带位置，非空即装配不完整。单位或其默认皮肤引用的 SkeletonDataAsset 没有记录时，按引用它的 SkeletonAnimation 组件逐个列出；单位没有烘焙记录时列出 `BakeMuzzleData`。各模式的 `unsupported` 给出全部不能执行的组件和缺少的资源，只看组件和资源时，它为空与否同运行是否准入该模式一致，与有无干员无关。`unsupported` 只涉及组件和资源，成员的潜能、已解锁天赋和槽位黑板，以及敌人的攻击时间和 `rangeRadius` 由 `Run::load` 判断，因此它为空时仍可能被拒绝。敌人的预制体键取最后定义的 `prefabKey`，未定义时为敌人 id。敌人技能的黑板交给同键 EnemySkill 组件的能力（`0x27AB648`），该组件不解析，逐个列入 `unresolved`。敌人 `talentBlackboard` 的条目若没有以任何天赋组件的键加点开头（不分大小写），也列入 `unresolved`。没有 `prefabKey` 的特性，其黑板经根天赋的 `ProcessTraitBlackboard` 改写后只交给 `_traitAbility`（`0x2B6D520`）；该引用为空则无接收者，不为空则列在 `abilities` 中。

| 步骤 | 规则 |
|---|---|
| 启用天赋 | 每个组件的能力按自身 `blackboardPrefix` 收到该键黑板的子集（`0x2689814`）。干员：键等于已选候选的 `prefabKey`，且 `_checkValidBySkillIndex` 为空或含技能下标（`0x2B6D19C`、`0x2A78734`）；有 `prefabKey` 的特性按天赋处理（`0x2B6C2C8`）。敌人：每个组件取 `<键>.` 前缀的条目，前缀不分大小写（`0x2B8BB24`、`0x43530B8`、`0x4353410`），没有条目也启用；`enemy_talent_disabled` 为真则停用。 |
| 模式黑板 | 依次合并根天赋和本模式天赋的 `attack@` 条目，后者覆盖同名键（`0x2B676E0`、`0x2B8C164`、`0x2A78964`）；干员最后合并技能的 `attack@` 条目：技能预制体的 `_attackBlackboardModeIndex` 为负时不限模式，否则只限该下标和 `_extraAttackBlackboardModeIndices`（`0x2A57D78`）。`_writeDurationToAttackBlackboard` 为真时，技能黑板的 `duration` 先写成 `attack@duration`：条件是转为 FP 后大于 0，且没有不分大小写的同名键（`0x2A51934`–`0x2A51A30`）。 |
| 技能黑板 | 等级行的 `duration` 不小于 −1e-5 时写入同名键，覆盖原值；否则保留表中条目（`0x452C530`、`0x99EA770`）。 |
| 槽位黑板 | `_combat`、`_attack` 收到同一张模式黑板（`0x2BCA558`），各按能力的 `blackboardPrefix` 取子集，前缀为空则全取，没有黑板等于空黑板（`0x2689814`）。`_generalAbilities` 也收到这张模式黑板（`0x2BCAADC`）。 |
| 模式范围 | 技能预制体的 `_rangeIdModeIndex` 或 `_extraRangeIdModeIndices` 列出的模式改用技能等级的 `rangeId`，不论技能是否开启；负下标不指任何模式。前提是 `rangeId` 不为空，且 `_rangeIdUsageType` 含 ATTACK_OR_COMBAT（2）（`0x2B61D00`、`0x2A53FA4`、`0x2BCA6F4`）。技能没有给出范围时，用第一个直属该模式、`talent_override_rangeid_flag` 大于 0 的天赋的 `rangeId`（`0x2A7888C`、`0x2A78B54`）；模式之外的天赋不改任何模式的范围。各模式的结果在 `range_id`，空即沿用干员范围。 |
| 技能 | `skill` 是所选技能的 `SkillConfig`，不能执行时为空，`unresolved` 给出原因，见「技能准入」。 |

运行入口对干员使用同一装配。`unresolved` 非空时拒绝；能力按自己的前缀和字段读黑板，未读取的键不决定槽位能否执行。攻击倍率取 `_atkScale` 与 `_atkScaleKey` 指向的数值合并，缺键时乘 1（`0x3018DAC`、`0x2BF7F8C`）。几个模式共用一个触发器时，用最后初始化的模式交给它的范围（`0x2BCA558`）。敌人的能力和范围不依赖阵容是否为空。

**天赋。** [talent.rs](../src/stage/talent.rs) 将启用的天赋绑定到根或模式，记录能力引用和默认模式。增益、附加物、光环接触和重试由对应的能力实例管理。未达到解锁条件的天赋不在原生的天赋表中（`0x2B6C2C8`），因此不挂增益，也不改默认模式；它的组件不受检查。

- *准入。* [天赋读取器](../src/stage/prefab/talent.rs) 检查天赋和关联部件，能力的挂载位置决定随哪个模式装卸。候选的 `rangeId` 可直接提供天赋范围；用它覆盖模式范围还要看 `talent_override_rangeid_flag`（见「模式范围」）。增益沿用统一的时限、叠层和模板读取路径。`stripBlackboardParamsWithBuffKey` 为真时只收到以其键为前缀的条目；只有时长例外，这些条目中没有 `duration` 时取整个黑板的（`0x273FC58`–`0x273FE7C`）。增益自带的黑板最后并入，覆盖来源的同名条目（`0x273F7D0`–`0x273F7D8`）。附加物先取施放能力的板，再叠加附加物的板。切换模式可以改变攻速和基础攻击时间，当前施放仍用开始时的时长。两种校验器都须接受地面和空中的友方：附带增益的取全部类别、不开高级选项；光环的只取干员，开高级选项（`enableAdvancedOptions` 1，否则不看任何标志，`0x2B255AC`）而各项过滤都关闭，`ignoreAllyTargetFree` 为 0（为 1 时不看 `AllyTargetFree`，`0x2B25728`）。不支持的类、字段、模板或节点按 `<干员>.talents[i].candidates[j] <字段>` 拒绝，报出第一个。
- *模板。* 行为来自 `battle/buff_template_data.json` 中 `templateKey` 对应的一项。该文件有 31 MB，只在阵容中有启用的天赋、特性能力、共用能力，或给自己加增益、命中附带增益的技能时读，每个 `GameData` 只读一次；阵容提到的模板、它们再创建的模板（`gyuki_e_muso[heal]`），以及节点、能力和黑板所指的弹道带出的模板，各解析一次（[collect.rs](../src/stage/collect.rs)）。技能不切换模式的增益和后续增益、命中附带的增益和共用的 PassiveBuffAbility 的增益都用 `empty`，它们各自执行这一项所列的节点；缺少这些模板时按路径拒绝。`CreateBuff` 的增益查它的 `templateKey` 所指的一项，其中的错误报出被创建的模板；没有这一项，或模板直接或经由别的模板创建自己时，在引用它的 `_buff.templateKey` 处拒绝。`_buff.attributes` 须为对象（`0x274DCD8`），其中各列表可以为 `null`。`onEventPriority` 都须为 DEFAULT。模板中事件的次序无关，各在自己的时机执行；引擎还没有做到的事件报 `nothing brings the event`（[buff_event.rs](../src/engine/buff_event.rs) 的表写明由哪个任务接上）。天赋和特性的增益另外不能有 `ON_BUFF_START`：天赋的增益加上时单位尚未初始化，原生把它的开始推迟到第一次更新（`0x274D6F8`、`0x27446E0`），特性的当场开始（94-p56c 第 3 局 `gyuki_t_1` 在 F831、`gyuki_e_muso` 在 F830，seq 1531685、1531575），这里两者的开始都不执行。每个列表由任意次序和数量的节点组成，`null` 列表等于空列表（`0x33772D4`），`null` 节点拒绝。节点的类由登记表 `NODES` 对到读取函数（[parts/registry.rs](../src/parts/registry.rs)），它读完节点的全部字段，造出执行的零件（[parts/node](../src/parts/node/mod.rs)），任何节点可以在任何事件里：上下文中没有它要的东西时，它照原生返回假。没有登记的类报缺零件。零件只有原字段，黑板的条目每次执行时现读。`_targetType` 一类的字段除 MODIFIER_ORIGINAL_SOURCE 外都支持，执行时按上下文解析（`0x315CB7C`）。拒绝时报出模板、事件、节点下标和字段，例如 `template bubble_t_1.eventToActions.ON_TAKE_DAMAGE[1]._buffOwner`：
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
  | `TriggerAbility` | 按 `_ownerType` 取单位，在其已挂载能力中按名施放。`_castDirectly` 为真时不查就绪（`0x268DC1C`），否则按 `_targetType` 独立取目标交给 `CastToTarget`。支持 BUFF_OWNER 对自身，以及 MODIFIER_SOURCE 对 MODIFIER_TARGET 的非直接、非宿主施放（`0x3302620`、`0x3302790`，120-r2a 第 8 局 seq 1099507）。有目标时须已就绪，即没有施放也没有效果（`0x268D9C0`、`0x303B484`），否则正在进行的施放不变；接受时多写一行 `cast`（100-p57-k，seq 91365）。名称取黑板的 `ability_name`，没有则取 `_abilityName`（`0x3302554`），与能力的 `namedAsAlias` 比较，该项为空则比较对象名（`0x2688A3C`）；空名什么都不施放（`0x33027C4`）。运行时按挂载顺序取实际受领者或宿主的首个同名能力，召唤物也一样（`0x33027EC`）；找不到返回假。已尝试施放后，除非 `_useCastResult`，否则节点为真 | 其他施放者和目标组合；修正来源的直接或宿主施放；`_useFirstActiveAbility` |
  | `InterruptCharacterSkill` | 技能正在生效时停止其能力：施放以原因 1 结束，给出的增益失效，计时归零（`0x31D7F24`、`0x303B6A8`） | 四个选项；进入 SKILL 的技能 |
  | `OnRallyPointLikeReborn` | 重新进入光环：范围光环收回增益，下一次阶段 6 再进入；全场光环收回后当场重新给出（`0x2B6E798`、`0x307FCF0`）。阻挡不变（100-p57-k，seq 87661–87678） | |
  | `ClearCharacterSp` | 对自己施加一个减去全部 SP 的修正，回复计时重新开始（`0x3330C8C`）。本来就没有 SP 或没有技能时，这次修改不生效，`modify` 行的 applied 和 reason 都为 0（100-p57-k，seq 87667） | |
  | `ModifySp` | 改变目标的 SP（`0x31D6738`）：依次看 `_modifyByRatio`（上限的一份）、`_modifyByRatioBasedOnCurSP`（现有的一份）、`_modifyBySpCost`（技能的花费）和 `_modifyValue`，除花费外黑板中 `_spString` 所指的值优先。目标回复 SP 的方式不在 `_spMask` 中时返回假，敌人和没有技能的干员没有任何方式。`_dontShowSpUI` 只给修正打上标志（`0x31D69EC`） | |
  | `CheckModifierContainsKey` | 正在处理的修正有 `_customKey` 这个键（`0x3279518`） | |
  | `SpShowBuff` | 只影响界面，有目标就为真（`0x31C03B4`；没有别的读者是推断） | |
  | `AOEDamage` | 以本增益的来源为攻击者，对**所在格**在自己周围 `_rangeId` 范围内、合乎 `_targetOptions` 的每个单位造成一次法术伤害；黑板有 `range_id` 时用它代替；身体伸进范围而中心在格外的不算，不查存活，按单位表的次序，不截断（`0x322ED98`、`0x322EE34`、`0x2AAB6E4`），倍率取黑板中 `_damageScale` 所指的项，没有则为 1（`0x322E594`、`0x322F464`） | 不在干员自己给自己的增益上；其他选项。`_modifierKey` 和黑板的 `modifier_custom_key` 是这次修正的键，供 `CheckModifierContainsKey` 询问（`0x322F34C`、`0x322F360`） |
  | `Knockback` | 见「推动」。推力为 0 时返回假（`0x327A750`） | |
  | `InstantKill` | 结束目标，`_killSource` 时结束来源，并返回它是否仍存活（`0x322B0C8`）。依次看：`_noReason` 以原因 7 离场；`_markReachExit` 以原因 1 离场，`_switchState` 时先进入 REACH_EXIT，只有这样才继续往前走（`0x2B93DD0`）；否则自杀（`0x27B9380`），增益和 Undeadable 都救不了（`0x27BD5E4`、`0x27BD8C0`），`_noSource` 时原因是 8 | `_skipReborn`（等 T10）；`_withdrawIfRallyPoint`（等 T11） |
  | `SetDisappear` | 只对敌人（`0x334D858`）：先发 28 或 43，再改标志；消失时进入 DISAPPEAR，出现时强制转向路线（`0x273BBA8`、`0x2B87EFC`）。消失的单位不能被另一方选中、受伤或阻挡，走不动，游标的等待照常计时 | |
  | `SwitchSide` | 注销，改阵营，再登记到各表末尾（`0x2BCF81C`）。阵营取黑板的 `value`，没有则为 `_sideType`。换边后 `_markEnemyKilled` 对敌人记一次击杀并设无害，是否保留在最终名单按回收策略；独立的 `_alwaysShowEnemyHp` 只影响显示（`0x334B27C`、`0x334B334`、`0x334B350`） | 不是单一阵营的值 |

- *节点的执行。* `run_actions`（[action.rs](../src/engine/action.rs)）与 `ActionUtil.RunActions`（`0x3377290`）相同：上一个结果从真开始；节点不允许本次来源（`allowedSource`，`0x33774C0`）或执行条件不满足（`0x33774D4`）时，列表到此为止并返回假；否则执行它，用它的结果取代上一个。所以节点返回假并不结束列表：其后 `AlwaysNext` 总是执行，`IfNot` 只在上一个为假时执行，两者都返回真，其余节点要求上一个为真（`0x33771BC`）。空列表返回真。例如 `Evade`、`IfNot`、`CreateBuff` 只反击没有被闪避的命中。
- *事件的遍历。* 除 `ON_BUFF_START` 和 `ON_BUFF_FINISH` 外，事件都由 `raise` 发起（`0x27614C8`、`0x2762CA0`、`0x2764230`、`0x2763964`、`0x276B8F8`、`0x276BDF4`）：取增益列表的副本，按 UID 次序，轮到时再查该增益是否生效（`0x27616EC`、`0x2762EC4`、`0x276446C`、`0x2763BAC`、`0x276BB40`、`0x276C038`），所以在遍历中失效的不再收到；倍率、伤害和取消原因依次传给下一个节点和下一个增益，下一次命中重新开始。已失效的增益在遍历之后收尾，没有任何节点时也一样，只有 `ON_POST_TRY_SET_HP_ZERO` 在没有生效的增益有非空列表时不收尾（`0x276BEC4`、`0x273F13C`）。每个增益对每个事件各记一个深度：在自己的节点中再次收到同一事件最多到两层，`ON_TARGET_KILLED` 为十层，再深就跳过它的节点（`0x2741C84`、`0x274B2E8`）；别的增益和别的事件不受影响。
- *开始和收尾。* 这两个事件只属于增益自己，由 `run_buff` 执行，不问它是否生效。NewBuff（`0x274D45C`）依次为：已失效的增益收尾，分配 UID，列入，执行开始（`0x274D708`），然后才生效或入组（`0x274D7A4`）。所以开始所带来的增益编号在后而 `buff_on` 在前，`buff_new` 则按编号次序。时长为零的增益在开始之后立即离开，有 `buff_new` 和 `buff_off`，`buff_on` 的编号为 0（`0x274D730`）。目标已死亡而未回收时照样执行开始：`0x274D6F8` 只问单位是否已初始化（95-p56d 第 1 局 UID 50 死亡于 seq 412389，增益的开始和生效在 412737、412738）。收尾的节点在增益离开列表之后、第二次更新属性之前执行（`0x2744500`）；由它派生的增益在它失效时就一起失效，早于同组的下一个生效（`0x2741ABC`、`0x2741E60`），也可以先自己结束，不影响它。单位离场时逐个失效并收尾（`0x275A30C`；100-p57-death 第 0 局 F1445，seq 142274–142276），所以前一个的收尾仍读到后面的增益给出的攻击；收尾带来的增益随单位离开，没有自己的结束。单位离场之后才得到的增益，回收时也不结束（`0x275A1D4`），等派生它的增益失效时才有 `buff_off`，写原来的单位（120-r2b.6.main_09-11 F3936）。原版到那时才对其容器所属的单位撤去它的属性并执行失效动作（`0x2744318`），这个容器可能已归另一单位；模拟器不做这一步。
- *附带的增益。* PassiveAttachmentAbility 把增益附在干员的治疗上（`0x3094A78`）。弹道命中时先给目标加增益，再治疗，与治疗量无关，治疗被取消时也加（目标已满血见 95-p56d 第 5 局 F1623，seq 1289863–1289876；被取消只有静态依据）。目标按 UID 核对，已离场就什么都不发生。来源已离场时治疗照常，但不再带增益（93-p56b 第 0 局 F1696–F1699）；已经加上的增益不受影响。
- *同键增益。* 每次添加都是单独的一个，按 `overrideKey` 成组，它为空则按 `buffKey`（`0x4354718`；`disableOverride` 为 1 时不入组）：只有组内优先级最高、相同时最早的那个未结束的增益生效（`0x273ED1C`、`0x274C914`），其余照常倒计时，它结束或被移除后由下一个接上，用剩下的时间（`0x274CB74`、`0x274E910`、`0x2742010`）。依据是 93-p56b 第 0 局 F494–F598。后来的增益优先级更高时，先使它生效，再使原来的失效（`0x274CC30`–`48`）；后者不结束，之后还能接上（100-p57-c 第 0 局 seq 24098–24104、27675–27681）。以上是 `overrideType` DEFAULT。UNIQUE 的组同时只收一个增益（`0x274C900`–`10`）：已有一个时，新的那个占用一个 UID，照常执行开始，但不生效，随即收尾，`buff_on` 的编号为 0（`0x274D7B4`）；已结束的那个在自己的收尾之后才离开组（`0x274DA1C`–`70`）。天赋、附带的增益、光环和模式切换时挂上的增益都走这一条，不论来自哪个干员。优先级是 `priority`；它为 −1 时由 ADDITION、MULTIPLIER 和 FINAL_ADDITION 的值之和乘 1000 取整得到，FINAL_SCALER 和概率不计（`0x2742CE0`）；增益有 `priorityBBKeys` 时改为黑板中这些条目的绝对值之和（`0x2742DEC`），例如 `ghost_t_2[e_002]` 的 `damage_scale`。分组见 [entity/buff.rs](../src/entity/buff.rs) 的 `Buffs::join`：类型和上限取自组中的第一个增益，组空了才换（`0x274C574`、`0x274C82C`），STACK、EXTEND 和 EXTEND_TIME 也执行，加载不因同组增益的类型或优先级不同而拒绝。`independentCharacterSource` 为 1 的增益，组名后面还有来源的卡号（`0x273FB18`、`0x273FDD8`），写作 `<组名>^<卡号>`（94-p56c 第 4 局 seq 2585192），所以不同干员的不成组；来源不是干员的进入第一个这样的组（`0x27543E0`）。增益先开始再入组（`0x274D708`、`0x274D7A4`），所以它的开始带来的同组增益先入组。单位离场时，原生逐个标记结束而不更新各组（`0x275A53C`、`0x2741AC0`），所以等待中的增益按次序结束，从不生效。
- *剩余时间。* 黑板的 `buff_remaining_time` 在原生中直接代替新增益的剩余时间，不改名义时长（`0x273F6FC`、`0x273F898`）。天赋的增益收到它就按该键拒绝，技能黑板含有它也拒绝，见「技能准入」。
- *挂载。* 干员每次部署时，在切换到默认模式之后、写 HP 之前，按天赋和 `_buffs` 的顺序各加一个新增益，来源是自己（`0x2B6926C`、`0x27BD0E8`）。这时读到的 HP 是这张卡上一个对象留下的：写 HP 的请求在单位出生前一律被拒（`0x27BD378`），第一次部署读到加载时临时对象的 HP，那个对象只挂 `_attachInDummy` 为 1 的天赋（`0x2B694A0`–`C4`），天赋的能力还须 `_attachPassiveBuffsOnDummy` 为 1 才加增益（`0x268A21C`）。增益的开始等到单位的第一次更新，启用、反制当场生效（`0x274D6FC`、`0x274D720`）。因此出生时的 HP 已是修改后的最大值，而 `init` 和 `panel` 行仍是未修改的属性，与 70-p54 第 1 局 F600 相同。根天赋的增益随干员离场。
- *模式天赋。* 位于某模式节点之下的天赋与该模式同时存在：部署时只挂默认模式的（`0x2A78964`），切换时先卸旧模式的、再挂新模式的，见「模式切换」。同一模组部件每替换或追加一次天赋就生成一个对象（`0x2FDBE6C`、`0x2FDBF7C`）。组件路径只在各自实例内共用。例如莫斯提马的三级模组配三技能，两模式保留不同的范围盒，切换时只有当前一组占用叶号。
- *光环。* 每个 AuraAbility 单独登记范围和接触。阶段 6 在物理移动后、推动位置回写前当场通知进入或离开（`0x3071648`、`0x3071944`）。通过进入门槛却被校验器拒绝的目标，仍重叠时每十个能力更新重试；`AuraAbilityRealCheck` 还复查已通过的目标。是否进入过由这个能力自己记住（+188，`0x30715B4`–`162C`）：按目标的分配（ObjectPtr），不按槽位，也与主人的全场光环无关。因此部署当帧即得到，阶段 7 切换后要到下一帧才重新得到，阶段 3 切换的当帧就得到。可颂的光环卸下时先去掉自身增益，再按 `m_targetMap` 的字典槽号去掉给出的增益（`0x307097C`、`0x3070998`）；删除空出的槽后进先用，覆盖不换槽，清空后从零开始。全场光环清除时按同序复制键（`0x307E360`、`0x307E568`），定时复查则逆扫独立的 `m_targetList`（`0x307F094`）；已离场的目标不再处理。主人阵亡也一样，受益者当帧失去增益，由 96-p56e 证实：第 0 局 F2219 阶段 7 可颂（14）阵亡，她自己的增益 1 先失效，UID 17 身上的增益 2 随光环卸下失效（seq 237246、237260、237265–237268），F2220 阶段 3 收尾（seq 237317）；第 1 局 F4469 阶段 7 可颂（56）阵亡，她的增益 3 和 UID 60 身上的增益 4 同样依次失效（seq 733290、733304、733309–733312），F4470 收尾（seq 733357）。两局最后一次闪避抽数都是那次致命的命中，由可颂抽（seq 237236、733280）；此后 UID 17 又被命中 11 次、UID 60 被命中 20 次，都不再抽数，而之前光环使他们抽过 7 次和 35 次。同一步内几个目标的次序见「接触的派发次序」。
- *光环覆盖自身。* 普通光环配置为包含主人时，挂上时通过阵营、移动方式和类别检查就先给一份（`0x307035C`）。第一次接触自身若通过校验，再给一份并覆盖目标表中记录的增益编号（`0x30710A8`、`0x30712FC`），不先撤掉旧的。离开时按编号只收回后一份。`120-clb.2` F780、`.3` F1020、`.7` F2850 均有这第二次授予。`RandomAuraAbility` 另走抽选和查重（`0x30834D8`）。
- *直接枚举增益目标。* 接触光环卸载、全局增益移除、停弹收回两种增益和地块监听器复查时，回调若改写正在枚举的字典，原生在下次 `MoveNext` 先检查版本再判断末尾（`0x8E2C950`），不继续枚举。模拟器用 `BattleError::Enumeration` 报告帧号、方法和所属 UID，拒绝本局。全场光环先复制键，不走此路径。
- *全场光环。* `GlobalAuraAbility` 按校验器选目标，不检查距离。以幽灵鲨的天赋为例：给每个带指定标签的干员各加一份 `_buffs`，来源是主人，自己也算。标签与干员表的 `nationId`、`groupId`、`teamId` 以及 `subPower` 中的这三项比较（`0x2B4E5F0`、`0x2BEC93C`）。
  - 主人部署时，先按单位次序给已在场的干员（`0x307D898`–`8F8`），此时主人自己还不在场；主人出生后与其他后来的干员一样，由 ON_UNIT_BORN 得到（`0x307F804`），晚于共用能力的增益（`0x2BCFA84`、`0x2BCFAA4`），早于特性（`0x2B69A3C`）。94-p56c 第 1 局 seq 1050670–1050679 只录到它晚于单位登记，那名干员没有共用能力的增益。
  - 这个天赋的 `_forceTick` 为 0，不按时间复查。主人死亡后、回收前仍是对象，但能力已卸下并注销监听（`0x307DE98`–`EA8`），不再给后来的干员。
  - 这个天赋的友方检查见「强制缴械和友方不可选中」。同阵营跳过 `isTargetFree`（`0x2B25650`），仍查 `isAllyTargetFree`（标志 15，`0x2B2573C`、`0x27B5B6C`）。其他光环还要按各自的目标条件检查异常状态、职业和用途。
  - 目标离场时失去它的一份，再次部署重新得到；主人离场时按给出的次序全部收回（`0x307E690`–`758`），早于其模式天赋的收回（seq 1442027–1442038）。切换模式不影响它。
  - `_buffs` 可以带属性修正；攻击间隔改变时通知受益者已装上的能力。

  这份录像只见证了幽灵鲨自己的一份；其他带 `abyssal` 标签的目标见 [global_aura.rs](../tests/stage_cases/global_aura.rs)。
- *全场光环的定时复查。* `_forceTick` 开启时要求 `_interval` 为正。赋值时计时器就绪，重新挂载保留余量（`0x307D57C`）。`0x30803D4` 看 `PeriodicTimer.Update` 的返回值：减到 ≤ 0 才重启并复查，不用 `isReady` 的近零判断。`120-clb.1` 中行箸的周期为 0.5 秒，15 步后还剩 2048 raw，所以每 16 步复查一次。F2130 上场的 UID 57 得到标记，F2133 阶段 3 才得到第 43 号治疗增益。
- *输出伤害倍率。* `DamageScale`（`0x322C0B4`）乘在防御、法抗和最低伤害之后，写 HP 之前：来源的增益先收尾，再由其生效的增益按次序各乘一次 `damage_scale`，每次向下取整（`0x27C1C94`、`0x2762CA0`）。它对普攻、弹道和技能的命中都有效，不作用于治疗。例如 3737051125248 乘 4423816192 得 3849162552087（95-p56d 第 5 局 seq 1389453）。`modify` 行的 amount 是乘之前的量，real 是之后的（94-p56c 第 2 局 F1076）。倍率使伤害小到视为零时，命中从此算作取消（`0x29CEE7C`）：`ON_TAKE_DAMAGE` 照常发起，HP 不变，也没有生效后的事件。
- *`talent_scale`。* 组件设有 `_applyTalentScale` 时，黑板的每个数乘以所选技能黑板的 `talent_scale`，按 `f32` 相乘；没有该键则为 1（`0x2A78C5C`、`0x43503F8`）。原生优先读取 `scale_delta_to_one`，算法不同，有该键则拒绝。E1 技能 1 级和三级模组潜能 6 技能 10 级的结果与采集逐位相同。
- *默认模式。* 取最后一个 `_defaultModeIndex` 不小于 0 且小于模式数的已解锁根天赋的值，没有则为 0（`_GetDefaultModeIndex`，`0x2B6C990`）。它只看解锁的键（`0x2B5FCFC`）；`_checkValidBySkillIndex` 在此之后才决定天赋是否挂上（`0x2B5FD8C`），因此不影响默认模式。技能的 `_defaultModeIndex` 须为 −1。单位以它开始（`0x2BCA4F4`），技能的模式增益结束时也回到它（`0x2BC7A80`）；它不能执行就拒绝该干员。`char_210_stward` 和 `char_211_adnach` 从 E1 起默认为模式 1。未解锁的天赋不起作用由静态规格推断，未采集。

**特性。** 干员的 `_traitAbility` 按能力登记表读取，例如 PassiveBuffAbility 和下述 AbilityParallelGroup。独立特性使用攻击分组（`0x2B6D820`）。增益逐项检查与天赋相同；未登记的类和不支持的字段按路径拒绝。

- *来源。* 模组的 TRAIT 部件按 `resKey` 从 `module/<键>.json` 取根上的能力，代替干员自己的（`0x2B6DD38`、`0x2FDA6B4`、`0x2FDA9AC`），后一个有已解锁候选的 TRAIT 部件的数据优先（0x2FDA514）；预制体只能装配一次，原生遇到第二个 TRAIT 部件会报错并保留干员自己的能力（0x2FDA950），现有数据没有这种情况。预制体有天赋但没有根能力时，仍按该部件的 `resKey` 拒绝。攻击依赖原特性的蓄力计数器时，换掉该计数器会按 `_traitAbility` 拒绝。
- *标志。* 特性的增益可以带的标志和免疫与天赋的相同，见「天赋」中的「准入」；`lifeTimeType` 须为 2。SP_RECOVER_STOPPED（1）见「技能」中的「停止回复 SP」。
- *数据。* 候选的 `prefabKey` 非空时按天赋查找，不另装独立特性（`0x2B6D620`–`58`）。否则从候选黑板开始，没有候选时从空板开始，依次应用根天赋和数据流的改写。没有候选时增益照常加上，数值取预制体的（0x2B6D690）。独立特性只用数据流写回的非空范围编号，不直接取候选的 `rangeId`，也不继承默认模式的范围。
- *挂载。* 每次部署在干员出生之后加上，晚于天赋的增益和写 HP（94-p56c seq 1531574–1531578），来源是自己。
- *平行组。* 以下例子中的组是被动的：子能力依次挂上、依次卸下（3063FC0、3064134），没有施放，也不计数。组的 `_timeMode` 须为 1，其余选项为 0，`_mainAbility` 须为空，子能力不与组在同一对象上。
- *阻挡时的增益。* 洋灰的 ToggleablePassiveBuffAbility 由同一对象上的 BlockedToggleChecker 决定开关：阻挡至少一个敌人时为开（309C72C，数的是敌人，不是体积）。挂上时为关（309D074）。它只在干员自己的更新中判断，在这次更新的 SP 之后（309C694；100-p57-c 第 0 局 seq 30513、30514），阻挡事件本身不改变它，所以增益晚于阻挡一次更新：F811 阻挡，F812 加上（seq 24054、24098）；F895 解除，F896 去掉（seq 27672–27681）。只有开关改变时才做事（30A6100）：开则加上 `_buffs`，关则按 UID 结束它们。洋灰的 `sp_recovery` 优先级为 1，压过同组的 `sp_recovery_stopped`（−1），它离开后后者重新生效；SP 的计时器两次都不重置，见「停止回复 SP」。该例中 `_blockMinCnt` 为 1、`_blockMaxCnt` 为 −1，`_buffsToBlockee`、`_unmanagedBuffsWhenToggleOn`、`_buffsWhenToggleOff` 为空，`_isInverseToggle` 和 `_setToggleFalseOnDetached` 为 0；特性的黑板若有 `cnt`，它会替换其中一个界限（309C5C4）。撤退时开着的增益随干员离场，只有静态依据和测试。

**接触的派发次序。** 阶段 6 的光环和弹道接触不按 UID 排序。[places.rs](../src/engine/battle/places.rs) 和 [order.rs](../src/engine/battle/places/order.rs) 根据预制体和战斗过程计算次序，不读录像。以下物理地址为 `libunity.so` 的 RVA。

1. **叶号。** 启用的碰撞体占用查询树的叶号，关闭后归还，后还的先取。对象池复用、装卸模组和技能、模式切换、开关光环、进入失衡都会改变占号。没有登记在单位范围列表里的碰撞体也占号。
2. **接触数组。** 新候选按叶号对 `(min, max)` 排序、去重，过滤后追加（`0x58D708`、`0x58D87C`）。每步先按数组次序用求解前的位姿检查，删除时用末项补位并重查该位置（`0x58D570`、`0x58CAF0`）。求解后找新接触，再按创建次序从新到旧复查所有符合条件的传感器接触，不限于新增项（`0x58FEB0–0x58FF34`）。
3. **睡眠。** 两方都没有醒着的非静态刚体时，跳过上述检查、分离删除和 `Stay`。能否睡眠和初态取自刚体配置；可睡眠的静止刚体在通常步长下第 16 步睡着（`0x58E24C`）。传送、重建和与静态传感器新建接触可唤醒刚体。传送不把位移计入扫掠盒。
4. **派发。** 触碰开始时登记到碰撞体对表，按表序通知。离开时用末项补位并立即处理（`0x571648`、`0x571BD4`、`0x56F020`）。弹道碰边也走这张表，不保证先于命中单位。失衡敌人碰墙的实心接触也占位；停止位置仍由推动求解器计算。原生先发触发器消息，再发碰撞消息（`0x5722A8`）。
5. **重建。** 读取活动盒边界和物理步开始都可能同步变换（`0x560E5C`、`0x561B14`）。范围查询移位后还原，只有相对位姿等发生变化才重建。重建会改变接触数组，即使没有新的进入消息。`120-r1a.1` F5415 的目标 112 先于 110，关键是此前另一范围重建时的补位。

**验证和边界。** `120-r2b.8`、`120-r2a.6`、`120-r1a.1` 的真机物理旁录共 23,965 步。扣除初始场景占号后，逐步核对的相对叶号、接触数组中的碰撞体对及次序、触碰状态和 `Stay` 集合均一致。普通录像没有这些内部状态。地图静态碰撞体按 `Map.ImportData` 的地块、阻挡边和边框次序建模；预烘焙场景的组件创建次序没有导出，多面墙同时接触时的相对叶号仍待验证。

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
| 命中附带的增益 | 可以改变攻速和基础攻击时间，标志见「标志的准入」。增益先加上，再读目标算伤害（`0x29EC340`）。MeleeAttack 还可以有模板 `knockback[relative]` 的增益，见下文「推动的增益」；RangedAttack 有它则按 `templateKey` 拒绝。`independentCharacterSource` 可以为 1，见「天赋」中的同键增益。 |
| ReplacementSkill | `skillType` 2。除技能外只有一个 RangedAttack 或 RangedHeal、UberEffectEmitter 和触发器的三个组件。能力按普攻或治疗的同一套规则检查，投射物按 `_projectileKey` 查找并校验，发射能力决定命中动作。触发器按模式的触发器的同一套规则检查（[prefab/search.rs](../src/stage/prefab/search.rs)），须有 `rangeId`；RangedHeal 必须有触发器。 |
| 组件的字段 | [prefab/skill.rs](../src/stage/prefab/skill.rs) 的 `BASIC_SKILL`、`CAST_SKILL`、`REPLACEMENT_SKILL`、`ABILITY`、`BUFF` 各表及其 `_UNSET` 各表，包括次数上限、隐藏、起手动画、附加能力、校验器、默认模式、被动增益、其余异常标志和免疫、叠加和增益模板。不影响战斗的字段见「组件的未读字段」。 |

**推动的增益。** `knockback[relative]` 的增益立即结束（`lifeTimeType` 0），没有属性改变和标志，黑板为空。它占用一个增益 UID，但不留在目标上，`buff_on` 的编号为 0（273E858–8A4、274D730）。推动在它开始时已经发生（274D708），它也不入组（274D72C–AC），所以同键的增益挡不住推动，之后的同键增益照常生效。技能黑板的 `force` 是推力等级，没有则为 0，小数向下取整（327A5B4）。加载时查模板：只有 `ON_BUFF_START`，其中的 `Knockback` 来源 SOURCE，目标 TARGET，不用来源的朝向。同时核对 `excel/gamedata_const.json` 的 `pushForces` 和 `pushForceZeroIndex` 与 [push.rs](../src/engine/battle/push.rs) 的常量相同。以上不符都按路径拒绝。效果见「推动」。

这 20 名干员的 24 个技能预制体中，`skchr_bubble_2`、`skchr_hmau_2`、`skchr_toddi_2`、`skchr_cement_2` 和 `char_4016_kazema`、`char_402_tuye` 的 4 个按组件或字段拒绝，其余 16 个的每一级都符合，只有 `skchr_cement_1` 从 7 级起有多次充能，按 `spData.maxChargeTime` 拒绝；其他 ReplacementSkill 子类按类名拒绝。依据：`skchr_spot_1` 见 71-p54c 第 0 局 F965（seq 46343–46370），另四个的消耗、增益、倍率和周期见 80-p55 第 2 局（seq 942383–942403、1009487–1009542、902319–902342、985592–985605），`skchr_shotst_1` 见 94-p56c 第 3 局（seq 1599960–1602001），`skchr_shotst_2` 见第 4 局（seq 2581034–2587059），`skchr_moeshd_2` 见 92-p56a 第 0 局（seq 121291–128121），`skchr_ghost_2`、`skcom_heal_self` 和 `skchr_toddi_1` 见「技能」，其余为静态依据。

**组件的未读字段。** 地块、单位、技能、天赋、模组部件和投射物的每个组件，由取用它的一方读完后调用 `Slot::close`（[prefab/unread.rs](../src/stage/prefab/unread.rs)）：没有人读过的字段报 `Unread`，路径与同一组件的其他拒绝相同，例如 `enemy_1007_slime._modes[0]._future`；`m_Enabled` 须为 1。读一个对象下面的任一字段，就要读完它的全部字段。原版不看的、只供界面的、导出器已写进烘焙记录的，以及留给后面任务的，列在同一文件的 `UNREAD` 中，每项写明理由；只在别的字段取某些值时才不读的，由读的一方用 `ignore` 说明。已经拒绝的能力不再收尾。没有字段指向的组件、贴图和网格、纯表现特效（SpriteRenderer、MeshRenderer、UberEffectEmitter 等）没有人取用；影子按单位的 `_shadow` 引用判断。敌人的组件类另由准入规则 19 限定。

**槽位以外的能力。** 模式的 `_generalAbilities` 随模式装卸，根单位的 `_commonAbilities` 在模式、技能和天赋之后装上。空引用跳过（`0x2BCAA20`、`0x2BCADEC`）。共用能力可以施放，也可以在装上时给被动增益。例：`char_281_popka` 有一个共用被动，`char_4016_kazema` 有两个 AbilitySequenceGroup。干员的 `_traitAbility` 见「特性」。根单位的 `_search*`、`_closeToBall*` 等未接入入口仍报字段、类和组件。

**原样本的加载限制。** 拒绝不使 `open` 失败。以下是扩充前的结果。原样本 20 名干员中，14 名以每个阶段、技能、技能等级和模组等级都能加载；`char_381_bubble` 和 `char_226_hmau` 在下列情形拒绝，其余情形也能加载（潜能 0 和 5 各逐一加载过一次）；`char_402_tuye` 只在精英零、不带技能时能加载，`char_363_toddi` 在精英零、不带技能或带一技能时能加载，`char_464_cement` 在精英零、不带技能或带一技能 1 至 6 级时能加载；`char_4016_kazema` 不带技能时都能加载，带技能时都拒绝。当前测试中，满级的各技能见 [operators.rs](../tests/stage_cases/operators.rs)，各模组见 [traits.rs](../tests/stage_cases/traits.rs)，技能的字段见 [skills.rs](../tests/stage_cases/skills.rs)。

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

**特殊键。** 以下四条敌人记录均可装配；跳过 `null`，换行不裁剪。

| 敌人 | 键 | 客户端 |
|---|---|---|
| `enemy_10101_crgun`、`enemy_10101_crgun_2` | 技能 `biu` 的键为 `null` | 原样保留，按键查找不会命中（`0x4351508`）；一旦按前缀投影就会空引用（`0x4352DB4`、`0x435339C`），其能力没有前缀 |
| `enemy_2130_dyswrd` | `"\nBoom.attack@atk_scale"` | 前缀按 OrdinalIgnoreCase 比较（`0x43533B0`），不匹配天赋 `Boom`，条目无效 |
| `enemy_2123_dyjsww` | `"ActiveRgcssm.bgm\n"` | 前缀匹配，得到键 `"bgm\n"`；之后按区域性比较能否查到 `bgm` 尚未确定 |

天赋组件若设有 `_applyBlackboardBySkill`、`_applyStrBlackboardBySkill`（`0x2A77F20`），或根天赋设有 `_influenceSkillBlackboard`（`0x2B6C2C8`），其黑板与技能黑板互相影响；带技能时列入 `unresolved`，不计算。`_applyTalentScale` 已支持，见「天赋」；它的限制 `_scaleCertainKeyFlag`、`_scaleCertainMode` 同样列入 `unresolved`。

运行时采集（2.8.01，8 场固定对局）已证实：`attack@`、`.`、`duration` 三个字面量，槽位黑板的内容，SetData 的顺序（模式升序，先 `_combat` 后 `_attack`），技能模式门槛，以及同键敌人不共享能力对象。只有静态依据的是：前缀不分大小写、`enemy_talent_disabled` 为真的效果（只见到查询该键）、`_extraAttackBlackboardModeIndices`、非空的 `blackboardPrefix`，以及技能与天赋黑板的互相影响。

**面板。** 数值取 AttributesData 构造默认值（0x434EC74），敌人逐字段应用数据库等级 0 和关卡中 m_defined 的覆盖；面板移速不乘移动控制器倍率。干员从 character_table 取阶段等级帧，按阵容中的 favorBattlePhase（3B34B50）查信赖属性帧，不经过 favor_table。两次线性插值分别用 binary32 减、乘、加，整数属性分别中点取偶再相加（0x44287CC、0x434E990、0x434E7C4）。随后一次加上潜能和模组的增量：客户端先加潜能、再乘倍率、最后加模组（3B34D30、3B35F10），而准入的潜能没有倍率，所以两者是同一个和；和以 Q32.32 累加，每个改变的属性只取整一次。槽位见 [src/entity/attributes.rs](../src/entity/attributes.rs) 的 `Attribute`。`SP_RECOVERY_PER_SEC` 取技能的 `spData.increment`，没有技能时为 1；敌人取合并后的技力数据的时间回复槽（`0x2B86B80`、`0x27BCC84`）。客户端中 `spType` 不含时间位的技能也为 1（`0x452BB78`–`D4`）。`SP_RECOVER_RATIO` 为 1。各槽转 Q32.32 时截断，再按字段的 AttributeMeta 限制在原生范围内（26FC2E8，`Attribute::clamp`），范围见 `P5_BATTLE_FRAMEWORK.md` 附录 C.1。敌人的移动用限制后的移速（27B4430）；不大于 0 的原始移速仍在加载时拒绝。初始 HP 取 `HP`，实付费用写 `COST`。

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

**生命恢复。** 每秒恢复量为槽 13 加最大生命乘槽 19（27B0EA0），大于 42950 raw 才恢复。计时器与自然回费同为 PrecisePeriodicTimer（[timer.rs](../src/engine/timer.rs)），周期为 1 除以恢复量，出生时先等满一个周期（27BCFC0–27BD028）。单位存活时，每次更新在状态之后、能力冷却之前推进它（27C3530、27BF374），每次到期加 1 点 HP 并结转余量，一帧可以多次。满血时照样到期，不积攒。入场中和晕眩的单位照常恢复；敌人在离场当帧先恢复再离场；已死亡或离场的单位不恢复。恢复直接写 HP，不经过伤害结算，只在 HP 改变时记一条 `hp`。干员的最大生命（属性、信赖、潜能和模组之和）超出 FP 范围时按 `maxHp` 拒绝，否则满血时再加 1 点会溢出；增益把它提到 2147483647 时不检查，溢出后 HP 为 0 而没有 `hp_zero`，随包数据到不了。增益改变恢复量或最大生命时见「增益」。例如每秒 1 点时第 30 次更新首次恢复，每秒 80 点时各帧依次恢复 2、3、3、2 点。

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

**干员预制体字段。** `_motionMode` 须为地面（0）。`_blockMode` 可为地面或空中，`_ignoreBlockMode` 为 1 时阻挡不要求移动方式相同。`_useSpecificDeadAnim` 和 `_preprocessData` 按配置读取。部署时按 `_buildCondition` 检查当前地块，`buildableType` 为 0 不可部署、1 近战位、2 远程位、3 两者，与职业无关。`_preprocessData` 为 1 时，单位若有 UnitDataFlowConfig，会由它改写技能行的黑板和范围（2B5FD20–6C、2A56E88）；未导出的干员中有 56 个为 1，已导出的 20 名都为 0。

**结束。** 撤退退还实付费用乘预制体的 `_withdrawCostRecoverRatio`（0 至 1，先锋为 1，其余已导出的为 0.5），向下取整，至多为首次部署的费用（`0x2B60750`–`A8C`，93-p56b seq 611760–611830），原因 4，当帧停机、卡进冷却、回收。再部署价为基础费 × min(2, 1 + 0.5 × 已结束次数)，截断。敌人漏怪原因 1，回收延迟由 OnReset 写 1 秒（0x2B87378），非预制体字段。_OnUnitDestroyed 在 0x2A36148–1B0 先转 Enemy 再验证，干员不改敌人计数。满费后消耗再恢复、同格自动替换、三次及以后定价仅有静态依据和场景测试，不算原生校准。

## 阻挡与普攻

**输入。** [combat.rs](../src/stage/prefab/combat.rs) 在关卡准入时检查出怪模板的模式 0，在运行入口按各自的组件检查敌人和干员的全部模式。单位从模式 0 开始，天赋可以改变干员的这一模式，见「天赋」；开始的模式或模式 0 不能执行就拒绝该单位；其他模式不能执行时照常加载，只保留原因。模式的 `_animatorHooker` 会替换动画键（`0x2BC4B08`），见「动画键」。[能力读取器](../src/stage/prefab/ability.rs) 按组件类选实现，沿引用装入子能力和选择器，按预制体顺序装入附加行为。未登记的部件按类名拒绝。

- 初始化。能力和触发器的对象及其上级（模式对象在内，根对象除外）在预制体中须全部激活。单位先初始化全部模式，再切换到默认模式（2BCA488、2BCA4F4），初始化用到 `Awake` 绑定的引用：触发器的选择器（2B497CC）、选择器的范围（2B18FF4）、能力的行为列表（2695598，2687674 读取）。从未激活的对象没有执行 `Awake`（Unity 的规则，未采集），不能正常搜索或施放。根对象由对象池激活。
- 施放。施放前查能力宿主是否激活（268D9CC、268D708），恢复协程前再查。切换模式时停用旧模式的能力，激活新模式的能力；相同引用仍指向同一个组件。

触发器只给一个输入目标。能力可另有自己的 `_selector`，即使它与触发器共用同一个组件也要重新搜索（2694514），再按 `_alwaysIncludeTarget` 补输入目标。无论有没有干员，敌人的两个槽都可以为空，也可引用不同能力，例如 `enemy_1003_ncbow_2` 移动时射击、被阻挡时近战。`_combat` 为空的敌人不能被阻挡，见「阻挡资格」。准入的预制体中 `enemy_1008_ghost`、`enemy_1026_aghost`、`enemy_1053_norgst`、`enemy_1053_norgst_2` 两个槽都为空，但仍缺烘焙记录，不能运行。两槽可以指向同一组件。干员只在当前模式有 `_combat`、未禁用战斗且有阻挡目标时从 IDLE 或 ATTACK 转入 COMBAT（2B714C0、2B7390C、2B678A4、2B5B3C4）。ATTACK 中若替换能力正在施放，先等它结束（2B73A34、2B73A84）。替换和覆盖能力不能补空槽。进入时无目标或不能攻击就立即回 IDLE；仅能力未就绪则留下。重启也如此：`120-r2a.1` F2707 的 UID 53 在同一次切换中由 3 → −1 → 3 → 1。每帧先查异常状态，再查能否攻击；丢失目标但还在施放时等它结束，否则立即回 IDLE（2B71528、2B718D4）。出手失败才看本状态的退出时间，ATTACK 与 COMBAT 各自计时，打断也写入（2B7189C、2B71FB8、2B73C00）。

**动画键。** 片长、OnAttack 时刻和枪口按动画键取，计时检查覆盖钩子可能选中的各个键，报错写明该键（如 `Combat.events`）。`animName` 为空时取键名。按朝向分别保存片长和事件时间表，记录行内的速度和循环开关。依赖事件或片长计时的非空键缺片段时报错；但 MeshAnimator 按键取时长时，字典里没有该键按零计，已有片段缺计时数据仍拒绝。发射用的片段还要检查枪口。状态替换片段不能误触发仍在等待的攻击监听。能力可以按上下方向选择起始键和结束键。模式的 `_animatorHooker` 取第一个条件满足的钩子，即使它不改键也不再往后找（`0x26F0A58`）。排除的键不播放，其余取第一对匹配的 `fromAnimKey`，只替换一次（`0x26B297C`）。普通钩子在播放时另查 `_disableSwitchSettings`。「动画事件」对状态各键的要求落在替换后的键上，例如风丸模式 1 的 Idle 和 Die 须看 `Idle_B` 和 `Die_B`。原样本的 20 个皮肤都有一行 Born，播 Start，不循环，速度为 1；没有 Born 片段时干员进入 BORN 当场落位（`0x2B70D78`–`EC4`、`0x2B5E158`）。空 `_animKey` 不播放动画（`0x306C66C`、`0x306B3BC`），此时沿用周期。若有 NoPreOneshotAnimation，则由它播放 `_animWithPre` 或 `_animNoPre`（`0x31121F8`–`0x31129A4`）；`enemy_1010_demon` 属于这种。损坏的 `_animations` 行只在单位播放该键时拒绝。事件和枪口按动画器的面取：单面 `Default`，双面 `Front`、`Back`，三面另有 `Down`；多骨架取当前面的十进制下标。场景动画的受击挂点到实际取用时才检查。受击挂点可以随面变化：流星正面的高度为 `3fd82d86`，反面为 `3fd82d88`；芙蓉为 `3fe66669` 和 `3fe66668`。命中取当时显示的那一面，不舍入。只有正面才有的片段（如 Die 和可颂的 Skill）只要求正面。装配在一个单位的全部模式内按路径 ID 去重：两个槽或两个模式引用同一组件时只有一个能力或触发器，运行中的模式存组件句柄（[ability.rs](../src/entity/ability.rs) 的 `Mode`）。高台高度读 map_camera_views/summary.json 中小写场景键对应的 _debug.highlandHeight；没有这一条的关卡，队里有人能上高台时拒绝，否则按 0 计。

**选敌。** 搜索只有一条路径：[target](../src/engine/battle/target/mod.rs) 中的触发器、选择器和范围，干员和敌人共用。类、字段和顺序都读预制体，按类名查 [registry.rs](../src/parts/registry.rs)，与投射物、伤害类型和施放者是不是干员无关。单位初始化时，先按模式的次序重置各模式的触发器，再重置能力自己的选择器，最后是光环；两处共用一个组件时以最后一次为准（2BCA558）。没有登记的类按类名拒绝：

| 规则 | 来源 |
|---|---|
| 什么时候搜 | SelectorTrigger 默认每 3 帧一次，`_overrideSearchTargetTick` 不小于 0 时用它，0 就是每次都搜（2B48130）；TileTrigger 每 5 帧（2B4AF84）。少于 `_minTargetNum` 个就算没有；`_keepTarget` 为 1 时，原来的目标还在名单里就不换（2B47030）。GroupTrigger 问它的子触发器，全部或任一（2B461CC）。NeverTrigger 从不。AlwaysTrigger 无目标也能触发；是否能施放另由能力决定。 |
| 先取阻挡列表 | 类为 BlockedOrAdvancedSelector（2AC5EC0）。没有阻挡任何单位的直接搜索。 |
| 找自己、按生命比例、找格子 | SelfSelector 只给出自己；AdvancedSelectorWithinHpRatio 和 …InBb 另按生命比例筛（2ABE3B4、2ABE970）；TileSelector 给 TileTrigger 按地块的类别、高低、可部署和可通行等条件选格子（2B2D1E4）；给 SelectorTrigger 选单位时按仇恨排序，不套用选格的过滤和数量限制（2B3B3A0）。 |
| 目标条件 | 选择器的十八个字段与节点的 `_targetOptions` 读成同一组条件（[options.rs](../src/engine/battle/target/options.rs)）：阵营、行动方式、类别、单位类型、不可选中及其例外、对友方不可选中、免治疗、排除的标志和职业。见「目标资格」和「阵营资格」。 |
| 优先 | 类为 SecondaryFilterAdvancedSelector 时，`_secondaryFilter` 为 0 则飞行目标优先（2B19C08），为 1 则攻击方式 `applyWay` 含远程（位 1）的目标优先，为 5 则不含的优先（2B19B58），取目标当前攻击的出手方式。为 2 则带 `_filterTag` 标签的优先（2B7F9D0），全文相同才算；为 3 则带 `_buffKey` 增益的优先；为 4（`_buffKeyPairs`）拒绝。标签取敌人数据的 `enemyTags`，未定义或为 `null` 则没有标签（2B7FA5C）。先按「顺序」排好，再从头逐个把符合的目标与前面第一个不符合的对调（2B1956C–F0），所以取多个目标时，其余目标的先后会被打乱。 |
| 顺序 | `_postFilter` 按编号查 [registry.rs](../src/parts/registry.rs) 的 `SORTS`，例如 0 先登记的在前（2B03E4C、2B7CBE4），2、3 按生命比例（3 不要满的，见「治疗」），4 仇恨从高到低，6 先飞行再按仇恨（2B05058），8 先按当前防御从高到低再按仇恨（2B04DF8），11 离参照近的在前，14 随机，27 先按舍入为整数的重量等级从高到低再按仇恨（2B08048）。未登记的编号拒绝。带第一项的精确比较第一项；第二项的步长按编号查固定名单，上述例子中 4、6、11 为 0.1，其余为 0.001（85EDA84、2B02084）。`_sortByTauntAtLast` 为 1 时先按 128 个取，再按嘲讽从高到低稳定排序，最后截断（2B021AC）。`_excludeOwner` 为 1 时去掉自己。施放者回收后，还在飞的投射物仍以他离场时的阵营和位置作参照（2B186E8）。 |
| 数量 | `_limitTargetNum` 为 0 时是 128 个，不读黑板（2AB6D2C）。为 1 时是黑板的 `_maxTargetKey`（没有就取 `_maxNum`）加上 `_maxTargetExtraKey`，各自向下取整，夹在 0 到 128（2AB6C78）。`_limitedMaxTargetNumToBlockedCnt` 为 1 时再与当前的可阻挡数取小，至少 1 个，与正在阻挡几个无关（2AC5EC0、2BF911C）；`_allowZeroBlockCntLimit` 为 1 时可以是 0。没有自己 `_selector` 的能力只打触发器的那一个目标。 |
| 黑板改的条件 | `_targetOptionHookedKeys` 列出的 `ignore_target_free`、`only_ignore_some_of_target_free_case`、`abnormal_flag`，黑板有就换掉选择器的（2AB6E38）。 |
| 范围 | 选择器同一对象上的第一个范围组件（2B18FF4）。AutoLoadBoxRange 用范围编号的格子，没有编号或编号未知时用自己的碰撞体（2A942E8）；它第一次读入时关掉自己和下级对象上已有的碰撞体（2A9448C），查询不看开关，只读 `Collider2D.bounds`（2A9AB60），关着的盒子只剩对象所在的点（Unity 56FBC8、56FCC8），通常只找到自己；ConstBoxRange 和 PhysicsRange 用自己的碰撞体；CircleRange 用同一对象上的圆，半径见下；LiteCircleRange 按单位表比距离，不经过碰撞体（2AAAA44）；GlobalRange 是全部单位；GridPositionRange 是写明的格子（2AA25B4）；EmptyRange 没有单位。物理的几种与目标的圆形碰撞体测试重叠，收满 128 个就停，再按 UID 排序（2A99E38）；重叠超过 128 个时留下哪些没有录像，这里留 UID 最小的。范围在 `_bodyTransform` 或 `_directionTransform` 之下才随朝向转（27B6B48、27B6C30）。 |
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

`_abilityInputTargetAsSortSource` 为 1 且有能力输入目标时，用它作排序参照，否则用选择器的主人。TileSelector 的排序限制随过滤类型而异，`_extraFilterTypeList` 仍须为空。技能增益的 `durationKey` 只能为空、`duration` 或 `stun`，否则按该字段拒绝。

圆的半径（2A9BA08）：给出的值为负时用碰撞体自己的半径；否则 `_scaleble` 为 1 的是碰撞体半径乘它，为 0 的就是它。给出的值依次来自：敌人的 `rangeRadius`，没有定义为 −1，定义为 0 就是 0（2B7F2F4）；其他单位为 −1（2BCA1DC）。模式的攻击黑板有 `range_scale` 就乘上去（原值为负时直接用它），有 `ability_range_radius` 就换成它（2BCA688–748）。干员技能只用自己黑板的 `ability_range_radius`，没有为 −1（2A518FC）；天赋用自己黑板的 `range_radius`，没有用单位的（2A7819C）。`_extendable` 为 1 的范围随 `ability_range_forward_extend` 前伸：方框只动前端，取整格（2AB0130），圆直接加在半径上（2A9B880）。

碰撞体的要求：

| 名称 | 要求 | 原生行为 |
|---|---|---|
| `CircleRange` | 范围对象及其下级的第一个碰撞体须为圆，否则谁也选不到 | 收集该对象及其下级的碰撞体（2AB1124、2A9B784–85C）。 |
| `m_LocalScale` | 沿层级逐层应用缩放，包括自动生成和常量范围盒 | 方框按两轴投影取宽高，圆半径取变换后局部 X 向量的长度（2A99C00、2A9AB60–ABB0）。 |
| `m_LocalRotation` | 范围和子碰撞体投影后两轴须与地图轴平行，允许交换；弹道子盒相对弹道轴也这样检查 | 例如旋转 90° 的 1×3 子盒变成 3×1；斜盒不按外接矩形放行（570310、579F70）。 |
| `m_Offset` | 普通圆查询用物体中心；同物体有 CircleColliderOverlapFixed、LiteCircleRange 或实际接触判定时计入偏移 | 2A99E38、2A9AAAC、2AAAD14 |

范围静置时保留从预制体根以下各层合成的位移、旋转和缩放；朝向节点用当前朝向替代局部旋转。技能根挂载时重置（2B6C90C）。物理查询取单位或按碰撞体取格时，把范围物体移到查询点，查完还原（2AB0548、2AB05B8、2AB0628）；单点判断用当前位置（2AB07B4）。因此静置位置影响接触和重建，见「接触的派发次序」。`_useBlackboardRangeId` 为 1 时，黑板的 `range_id` 换掉范围编号（2AB32FC）。

**目标资格。** 分两层。范围搜索、阻挡、施放效果和伤害都要求目标存活，即状态机在运行且 HP 大于 0（`alive`；27AEE6C、2A9A53C、2B802A4、2694700、27AA010）。范围搜索另对异阵营目标查 `isTargetFree`（`located`；2B212A8、2B25648–5C、27B5118），同阵营不查：未落位、已消失，或带 TARGET_FREE、INVINCIBLE、INVISIBLE、TOWER_TARGET_FREE 之一的单位不能选；其中本版只有未落位、已消失和 INVINCIBLE 会出现，后两者另由触发器对同阵营隐藏，见「免治疗、免阻挡和无敌」。干员在 BORN 状态结束时才落位（2B70F14、2B711B0），敌人出生即落位（2B87538），因此射手看不到入场中的干员，而阻挡和近战不受此限：入场中的干员照样阻挡敌人、被它攻击和受伤。STUNNED 不在上述标志中，眩晕单位仍可被选中和命中。采集的 2,178 个范围候选中，状态有记录的 1,598 个全部符合：13 个处于状态 7 的干员均被拒，其余 1,585 个均通过，其中一个是眩晕的敌人。另 580 个是未记录状态的召唤物和装置，10 次被拒都在同一召唤物出生后的 30 帧内。

**阵营资格。** 实际阵营与对象类型、`PlayerSide` 相互独立。搜索只看阵营，不看目标的实现类型（ConvertSideType 2BF7634，表 9ED6DB0）：`_targetSide` 为 2 时，友方选敌方，敌方选友方或中立，中立选敌方；为 1 时只选与施放者相同的阵营，包括施放者自己；近战取阻挡列表时原生不复查此项（2AC5EC0、2B2608C）。阻挡不用选择器的阵营，见「阻挡资格」。中立单位尚不准入。客户端 2.8.01 的 R8-2 原生录制确认了换算表、运行时阵营，以及平民在阻挡范围内被掩码拒绝、不进入干员的索敌候选；近战取阻挡列表不复查阵营只有静态依据。录制中远程敌人会攻击平民；这里的搜索同样会选中中立阵营的敌人对象。它在 30-p50 中优先平民是因为选择器带增益键，不是普通仇恨顺序。

**阻挡资格。** 谁能阻挡谁与攻击目标无关。阻挡者给出 `blockSideMask`：干员恒为敌方（2B5C934），不随自己的阵营或选择器改变；在不能阻挡的地块上谁也不挡（`Character::blocks` 为 `None`），搜索周期照走。敌人作阻挡者时取 `_specificBlockMask`。候选依次检查（2BB2744、2BB29B8、2B80034、2B80204）：

| 次序 | 条件 |
|---|---|
| 1 | 是敌人对象，且阵营在掩码内 |
| 2 | 没有阻挡者 |
| 3 | 在阻挡距离内 |
| 4 | 存活 |
| 5 | `hasCombat`：当前模式的 `_combat` 非空（2B7BA98、2BC3FF8），且没有异常标志 20 |
| 6 | 不免阻挡（`Enemy::block_free`，2B802DC）：没有 `Flag::BlockFree`，也不在失衡中 |
| 7 | 阻挡者忽略移动方式，或候选的移动方式等于阻挡者的 `blockMode`（2B80320） |

最后检查敌人当前的特殊阻挡条件（2B8055C），按配置匹配双方的生效增益或阻挡者的标签。不合格的候选不占阻挡数，仍可被攻击。

`hasCombat` 只在建立阻挡时和 `CombatWrapper` 选能力时查询（2B802C4、2B9EE2C），切换模式不解除阻挡（2B882B0、2BCEE24）。被阻挡的敌人切换到 `_combat` 为空的模式后留在 COMBAT，不施放；阻挡解除后的下一次状态检查回到 MOVE（2B95298–32C），再下一次更新才移动或选敌。已被阻挡但尚未离开 MOVE 时切换也一样：仍进入 COMBAT 等待（2B91D90–DBC、2B94CE4–D14）。切回有 `_combat` 的模式就在下一次更新施放，不算首次攻击（2B95380）。

阵营掩码有 30-p50 的采集佐证，距离、次序和容量由参考回放覆盖。`hasCombat` 一项见 60-p53 第 1 局（`sub_05-1-1`）：三个 `enemy_1008_ghost`（UID 156、184、192，`_combat` 为空）走进容量为 2、当时没有阻挡敌人的 UID 88 的阻挡距离，存活时共检查 25 次，`hasCombat`（2B7BA98）都为假，都不能阻挡，也始终没有被阻挡（首次为 seq 522790、543684、556303）。它们都在阻挡距离内死亡（seq 525886、545571、557426），没有录到走过阻挡者。上述切换只有静态依据和测试。

**阻挡数改变。** 增益可以修改 BLOCK_CNT，取值按中点取偶取整（27B43A4、2700408）。数值一变就核对已阻挡的体积（2BB24D0）：超出时从最后阻挡的敌人开始逐个释放，直到装得下（2BB10CC）；乘以 0 即全部释放。风丸的 `kazema_stand[block_zero]` 在启用的当下释放所有敌人（100-p57-k，seq 87678、615834）。数值恢复时不立即搜索，等下一次搜索周期（seq 166664、755123）。敌人的体积是另一个数，不受影响（2B7B4FC）。

**时序。** [block.rs](../src/engine/battle/block.rs) 在干员自己的 P3 状态和冷却更新后搜索，部署次帧起每三次更新一次，含 BORN；常驻免阻挡的装置跳过常规阻挡更新。地面距离平方 ≤ f32 位型 3efffebd，按 floor(FP(d²)/FP.EN3) 再按 UID 升序，跳过装不下的候选。体积来自非负 blockVolume，否则用预制体值。等桶及混合体积只有静态依据和测试（2B010A8、2B8690C）。注册后按最小间距 0.5 和碰撞偏移确定落点，P1 在 FP(0.2f) 内插值。敌人 MOVE 在自己的 P3 进入 COMBAT，保留速度、继续更新游标。撤退在 P5 清列表；已施放的敌人等结束才恢复移动。

**普攻。** 播放参数、冷却、当前施放和施放帧都归能力（`Ability`），单位不另存。[host.rs](../src/engine/battle/ability/host.rs) 由状态选槽位：敌人在 COMBAT 用 `_combat`，在 MOVE 搜索和 ATTACK 用 `_attack`，干员用 `_attack`，或替换它的技能能力（见「技能」）。施放和结束只处理给定的能力，协程和动画事件也带着该能力。元素控制器更新后取已装能力的快照，按装上次序更新。施放首帧跳过整个能力更新，包括行为和冷却（27C36B0、268AD10）；清理时施放帧随施放一起清除（268AEE8）。周期为基础时间除以 clamp(攻速,10,600)/100。动画时长倍率为周期秒数除以默认键的片长（已除以该片段的速度），下限 0.1、非负上限由预制体给出；时长为该片长乘倍率（306C4B4–5D8）。NoPreOneshotAnimation 的能力没有自己的片段，施放时长等于周期（306C37C）；所播片段另按该组件的 `_maxAnimScale` 缩放，没有 0.1 下限（31126A8–3112738），速度再限制在 [0.01, 100]（2692C24–44，经 26958E0 读取）；播放自己 `_animKey` 的能力不受此限，以倍率的倒数乘默认键的速度作为播放请求，骨架播放时再乘实际片段的速度（306B3DC–3F0、26B89FC–8A50）。进入 COMBAT 当帧的施放和从 MOVE 进入 ATTACK 的施放是首次攻击，播放 `_animWithPre`；在 COMBAT 中等冷却后的施放和连发播放 `_animNoPre`（2B94CF8、2B95380、2B9F600）。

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

**动画事件。** 动画归单位（`Unit::playback`），一次性监听归能力（`Cast::attack_listener`），两者都不随施放协程结束。

- 动画：施放从头播放所播片段，累计时间越过事件时间时通知一次（27044B8–2704524）。施放结束播放能力的 `_endAnimKey` 时（见「收尾动画」），或状态一改变，就换成下表的动画，同时换掉烘焙事件表（270267C、2704DB8），旧片段的事件不再到来。新片段若有事件，留下的监听会收到它。`_mixSettings` 的一项在两个片段之间插播另一个，或者对 `illegal` 的一对不播后一个（26BB868）；两者按片段名而不是键比较，`acceptAllSource` 不看前一个。支持按原始片段名指定来源、插播一次再接循环或一次性片段的过渡，键名不必等于片段名（26B8BAC、26BBA48）；播放返回的时长仍只算目标（26B8C78）。单面或双面骨架须有可核对的混合表或已证实不淡化。若中间片段只在正面，来源或目标也须只在正面；若只有攻击目标缺背面，仍限已核对的近战向下攻击或按当前面向选择的组内远程向下攻击（306C7D8、306C800）。缺背面期间转背或在受限交接帧再混合仍拒绝，转入双面目标即解除转身限制。烘焙的中间片段和一次性目标只允许片内的 `OnAttack`，循环目标不得带战斗事件；烘焙的 `OnStart` 不参与检查和派发。单面、无事件的一次性目标可为零时长。重启状态机保留退出回调结束时正在播放的混合来源。交接延迟为中间片长减去它到目标的交叉淡化时长，按片段对优先于默认值（93FB388、2705774–84）；拒绝非正延迟及与进场淡化重叠。达到延迟时先派发中间片段本次更新的事件；回调后若目标仍在排队，再带余量转入目标。交接当帧仍用中间片段刚刷新的挂点，不检查目标标记，也不另起挂点混合（27039E8、2703A04–0C、2704554、2704728）；转面时则跳过剩余过渡，从头播放目标片段，并立即按新朝向取该片段零时刻的挂点（26B177C、26B4448、26B1A48、2704910），另播则取消排队。其余未支持的组合仍在两端都可能播放时拒绝，路径为 `_mixSettings`：算上状态的六个键（Born、Default、Die、Idle、Move、Stun，各取该模式的钩子替换后的键）、这个模式和序号更小的模式的能力所播的键，以及技能攻击所播的键。现有可运行的单位全部满足。

  | 时机 | 播放的键 |
  |---|---|
  | 施放结束 | `_endAnimKey`，条件见「收尾动画」。 |
  | 进入 IDLE（干员）、COMBAT（敌人） | Idle（2B713A8、2B94CA8）。 |
  | 进入 MOVE，离场 | Move，没有时 Idle（2B82258、2B93F64–70）；离场时速度为零也播 Idle（2B93F04–64）。`_useSpecificReachExitAnim` 为真且有片段 `ReachExit` 时改播它，回收延迟是片段时长的 1.8 倍（2B93EBC）。 |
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

播放它就换掉了攻击片段，尚未到来的事件也随之消失。`_interruptAbilityOnDetach` 为 0 的卸下不经过 OnCastEnd，片段继续。运行时要求它为空，或在 `_animations` 中恰有一行，片段存在且无事件：缺行时客户端什么也不播，旧片段继续（26B89E0），有事件时留下的监听会收到。`_downEndAnimKey`、`_upEndAnimKey` 须为空，`_onlyPlayEndAnimWhenIsLastAbility` 须为 0。50-refs、55-a、56-b、57-refs 中能判定的 1,347 次施放结束全部符合这些条件，例如 55-a 第 3 局 F912 先播 Idle 再记原因 1 的结束（seq 697451、697452）。晕眩、死亡、撤退和离场时随后的状态改变本来就会换掉片段，重施也会；只有切换模式，以及正常结束或丢失目标时恰有另一能力的监听在等迟到的事件，才看得出差别。

`_endAnim` 不影响时长、状态和伤害。原生播放片段后等待其缩放后的时长（31128CC–D4），到期的 P7 若 `_endAnim` 非空就以同一速度播放它（31128F8–2980）；施放结束或能力卸下时取消该协程（311258C–A0、3112270–8C）。能力只等一次 OnAttack，收到后即注销监听（306EB98），施放时长在开始时已定。等待到期也会推进施放，不再按攻速和收尾动画的组合拒绝。例如 demon 基础攻击时间 0.6 秒、攻速 600 时周期为三帧，F29 施放，F30 事件，F31 生效，F32 结束；0.4 秒时 F30 超时生效，F31 连发并结束前一击。P9 从施放帧开始推进动画，累计时间严格大于事件时间才触发（27044B8），P7 协程等待事件或超时，效果后按剩余时长就近取整等待。结束先停该能力的施放协程（268B8A0、268AF70），再由单位当时的状态执行回调；P7 新注册的协程不在当次快照内。结束时若冷却余量已低于阈值，回调可直接重施，先记新 `cast` 再记旧 `cast_end`。

**结算。** P7 近战物理伤害为 Q32.32 的 max(攻击−防御, 攻击×FP(0.05f))，不取整。剩余 HP 小于 42950 raw 则置零，有 `Flag::Undeadable` 的单位则至少留 1（见「不死」），真实变化按写回后减写回前。近战、投射物和治疗共用一条结算（`BattleController::settle`），结果是公式值、真实变化和取消原因；被取消的命中见「免治疗、免阻挡和无敌」。HP 写入内同步进入死亡、打断自身施放、释放阻挡、停机、移出波次名单，不扣生命。DestroyEntity（2D8DFFC–2D8E034）对死亡和漏怪延迟 1 秒回收，撤退立即回收。回收前仍有状态 −1 的更新。

**取消与重施。** 前摇结束时目标已失效，不发射也不伤害。原因 3 在首发前清零冷却（269290C、268AC50、268E3C4），干员结束回调随即搜索；有目标就在同一 P7 重施，否则退出攻击。敌人的 ATTACK 不在结束回调中连发，只有 COMBAT 连发；冷却先检查后扣。ATTACK 施放期间被阻挡不改变任何事，施放照常完成：第 F 帧结束，F+1 回 MOVE，最早 F+2 进入 COMBAT 并施放，只看 `_combat` 自己的冷却。

**双槽实测。** `57-refs` 第 1 局（`main_04-02`）带阵容。轨迹记录状态、施放和效果；同局原生日志的 `choice`、`castSlot` 和 `playKey` 分别给出所选槽位、施放的能力和播放键。`10-r0-rtB` 第 0 局虽是同一关，但没有部署干员，不能验证双槽攻击。

| 敌人 | 原生记录 |
|---|---|
| `enemy_1003_ncbow_2`（UID 318） | F2685 进入 ATTACK，用 `_attack`（能力 110）射击。F2696 被 UID 321 阻挡，F2701 收到动画事件，F2702 仍向原目标 316 发射弩箭。F2715 正常结束，冷却还剩 6012958720 raw；F2716 回 MOVE，F2717 进入 COMBAT，用 `_combat`（能力 109）近战攻击 321，F2733 生效。 |
| `enemy_1010_demon`（UID 278） | F2143 进入 COMBAT 时播放 `Attack`，随后 F2203、F2263 连发都播放 `Attack_NoPre`（seq 539872、544637、550588）。 |
| `enemy_1011_wizard_2`（UID 279） | F1366、F1487、F1608 从 ATTACK 施放，F1729、F1850、F1971 从 COMBAT 施放。两个槽引用同一能力 38，均发射法术弹。 |

`57-refs` 第 0 局（`main_01-01`）的 `enemy_1028_mocock`（UID 113）也共用能力 173：F2662 从 ATTACK 施放，F2744 从 COMBAT 施放。

**增益。** `BattleController::add_buff(目标, 来源, Buff)` 给在场干员或存活敌人加一个增益，返回 `BuffId`；`remove_buff` 按 ID 移除一个，`remove_buff_by_key` 按添加顺序移除目标上有这个键的全部增益（RemoveBuffs 274EAF8，274ED24–28），都返回当时是否存在。同键的一个失效后下一个就生效（2742010），轮到它时才失效，所以其间属性、HP 和冷却随它改变一次，HP 的改变写 `hp`；93-p56b 第 0 局 F4499 的斑点（128）有两个 `spot_t_1`，一次都移除。遍历开始后才加上的同键增益留下；单位死在其中时，其余的由 Clear 失效。`BattleController::operators` 列出在场干员的 ID 和所属成员。实现见 [buff.rs](../src/entity/buff.rs)（类型和公式）、[battle/buff.rs](../src/engine/battle/buff.rs)（增减和计时）。技能自己的增益也走这里，见「技能」；天赋的增益见「天赋」。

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
- 增益开始时引起的抵消，其各行都在这个增益的 `buff_new` 之后、`buff_on` 之前，因为 NewBuff 最后才返回；因此死亡时也一样。
- 嵌套在计时或按键移除的遍历中时，内层遍历用外层的同一份名单（8C9C594、8C9C9D4）。因此单位若死在这样的遍历中，遍历开始后才加上的增益没有 `buff_off`。

以上各条除同一份名单（93-p56b 第 4 局 seq 1718166）外，只有静态依据和测试；到期和移除走同一条路（274485C、274E910、274ED24）。

一次收尾处理全部已失效的增益，从最后添加的到最先添加的（`GetInversedEnumerator` 8C9C8FC、86C471C）。第二次更新不总是没有效果：按进度换算在周期小于 2 秒时可使剩余冷却差 1 raw，HP 比例在最大生命小于 2 时可少 1 raw，不会因此死亡；第一次更新使恢复点到期时，第二次发放它。单位离场时逐个增益照样更新两次，只是 HP 因停机不变（27BD47C）。

*拒绝。* `key` 须为一个词（不空，只含 21–7E 的 ASCII），否则返回 `BuffError`（键、字段、规则），不改变任何状态；目标不在场则 panic。目标或它的组不收这个增益时返回 `None`，时长与零相差不到 42950 raw 的也一样：原生以 `IsZero` 判断初始时长，它开始后就已结束（273E870–8A4、274D72C）。负的时长没有终点，计时中的余量没有这一容差。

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

- *取消。* 公式值照算，HP 不变，没有 `hp_zero` 和 `hp`，`modify` 行的 real 和 applied 为 0，reason 是原因（29D0300，27AA140–144）。投射物的停止、回收和 `impact`（结果仍为 1，29E2490–2504），以及施放的后摇、结束和重施都不变。原因 0（NONE）也是取消，不表示成功：免治疗用它，公式值的绝对值小于 42950 raw 的命中也用它。后者在入口就被拒绝（27AA040、29CEF28–78），先于全部标志和目标的事件，因此对无敌的单位也是 0，也不触发收尾；法抗、防御和 5% 下限照常计算，例如攻击力 858993 raw 的下限为 42949 raw。
- *闪避。* 目标的增益可带 `Evade` 节点（31D8BF4）：不是治疗、类型在 `_damageMask` 内且未被取消的伤害，按 `prob` 用 `randomImp` 判定一次，成功则以原因 2（MISS）取消。它在受击回复 SP 之后（27C46DC、27C46FC），所以闪避的一击仍给 SP；无敌先取消，不给 SP 也不抽数。判定（Dice，3B38E30）在概率不大于 1e-5 时不抽数，否则抽数不大于概率 + 1e-5 即成功，都是 f32。多个增益按 UID 依次判定，成功后的不再抽。没有 `prob` 时概率为 0。55-a 第 3 局的 38 次抽数和 8 次闪避与模拟器的值、顺序逐位相同（[talent_tests.rs](../src/engine/battle/talent_tests.rs)）。
- *进行中的施放。* 生效时只查目标存活（26946F8–2704），不再查这些标志：前摇或飞行中出现的标志只在结算时起作用，下一次搜索才换目标。敌人在 COMBAT 直接取阻挡者（2B94D1C），因此继续攻击无敌的阻挡者，每次都取消。
- *释放。* 敌人的释放在状态、增益计时和能力之后，游标之前；增益恰在这次更新结束就不释放。`ReleaseFromBlocker` 同时终止阻挡位移，停在当前位置（2B89CD4–D1C）；施放照常完成，然后回到 MOVE。
- *生命恢复。* 直接写 HP（27BF4D8），不受 `HealFree` 影响。

*强制缴械和友方不可选中。* 这两个标志也由增益给出，风丸的 `kazema_switchbegin` 同时带有它们。
- `ForceDisarmed`（18）使 `isDisarmed` 为真（27B1714），`canUseAtkOrCbt` 因此为假（27B167C）：不搜索攻击目标（2B67A04），触发器的计时也不动；处于 ATTACK 或 COMBAT 的干员在下一次更新中断施放并回到 IDLE（2B738C8、2B719A8；100-p57-k，seq 87732–87740，施放结束的原因为 1）。仍有战斗目标的干员在缴械期间每帧由 IDLE 进入 COMBAT 又立即返回（2B714C0、2B71654）。敌人的 COMBAT 和普攻不再选能力（2B9EE50、2B9DFD8），进行中的施放照常完成。技能只看 `canUseAbility`，不受影响；阻挡也照旧。
- `AllyTargetFree`（15）只在 `_VerifyAdvanced` 中读取，且只对同阵营有效（2B25728–50）：治疗不选它，全体光环不到达它，范围光环不进入它。范围光环在接触开始时校验（3071648）；标志消失后可以在重试时通过。普通范围光环不会因此撤回已给出的增益。

*免疫。* 一个标志有效 =（免疫计数不大于 0 且标志计数大于 0），或有效的组合推出它；组合有效 = 自己的计数大于 0 且免疫计数不大于 0（2700480、2700694）。所以标志的免疫挡不住组合带来的标志。计数来自启用中的增益和敌人数据的 12 个 `*Immune`；后者按层叠加，由最后一个定义它的层决定，各记一次永久计数（26FC7C8–84C）。被免疫的增益照常加上、计时、结束。

*标志的准入。* `FLAGS`（[flags.rs](../src/entity/flags.rs)）逐个列出 46 种标志，每一种都有读取者。新建增益时的反制、浮空、缚地和标志 30、37、38 的检查见 [P5_BATTLE_FRAMEWORK.md](../P5_BATTLE_FRAMEWORK.md) 第 11 章「建立」。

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

1. 已失效的增益此前已经收尾：命中时在 27AA09C，最大生命改变时在写入 HP 之前（276BC5C）。按此时的最大生命乘 `hp_ratio` 治疗自己（3260210），记一行 `modify`。节点的 `_skipModifierEvent` 在这个模板里为真：它设置共享标志 0x80（326040C–30），ApplyModifier 于是由 27AA080 经 OnApplyingSkippedModifer（27C12F8）直接到 27AA128，跳过 _OnBeforeApplyingModifier、OnOutputModifier 和 _OnApplyingModifier。因此 `HealFree` 不取消它，它也不使任何增益收尾。94-p56c 第 3 局没有带 `HealFree` 的情形，这一条只有静态依据和测试。
2. 新增益的最大生命和攻速生效，HP 按比例改变（`hp` 行），攻击周期和冷却余量随攻速换算。
3. 原增益结束并收尾。所以每次部署只有一次，再部署时重新加上。

之后才写这次命中的 `hp` 和 `modify` 行，`hp` 的 after 含以上改变，`modify` 的 real 也含。请求来自最大生命的改变时次序相同，而正在失效的增益在这一切之后才算结束，见「失效当中」。

*依据。* 94-p56c 第 3 局的 UID 161（F1480，seq 1597946–1597980）和再部署后的 UID 321（F5428，seq 2112596–2112629）数值相同：HP 1398441381504 的单位受 2078764173120 的伤害，写入 4294967296，治疗到 18028554766464，最大生命变为 7211422014044，攻击周期 6442450944 变为 4955731495；此后第四次命中使它死亡一次（F1796、F5744）。[trait_tests.rs](../src/engine/battle/trait_tests.rs) 逐次比对两次部署的 13 次命中。100-p57-old 第 0 局的同两帧再次得到这些数值，并记下了节点的次序（seq 138902–138967、667881–667946）。94-p56c 第 3 局整局逐行一致，含光环的接触次序。增益收尾中的请求只有静态依据和测试。

**击杀费用。** 干员的一次结算使敌人 HP 归零时，敌人死亡并离开状态机之后、它的增益清除之前，来源身上每个 `ModifyCost` 节点各改变一次费用（27C0380、2763964），`cost_mod` 行早于这次命中的 `modify` 行（93-p56b 第 1 局 F1638，seq 516529–516561）。“来源”是上下文的来源栈顶，不是伤害的来源（27C0220）。栈顶为空或已回收、非致命的命中和别人的击杀都不给。

**不改变余额的费用变化。** 部署、撤退和击杀都经 ModifyCost。战斗已结束时它立即返回（`0x26D46AC`），所以终局帧里随后的击杀、撤退和部署不改变费用，它也不使来源的增益收尾（击杀事件自己的遍历仍会，`0x2763C80`）；`cost_mod` 在入口写，所以仍有这一行。这一帧的其他结算照常。变化为 0 时来源照常收到事件 8 并收尾，但不调用 SetCost，也没有事件 7（`0x26ED310`–`0x26ED31C`），`cost_mod` 行照写；游戏模式或来源取消的也一样。自然回费直接调用 SetCost（`0x27343F0`），它在每帧中早于任何能结束战斗的步骤。以上只有静态依据和测试，没有录像。

**不死。** 单位的任一增益带 `Flag::Undeadable`（6，27B59DC）时，写入的 HP 至少为 1。原生的 `set_hp` 一律进入 SetHpInternal（27BD378），它把请求限制在 [有标志则为 1，否则为 0；最大生命] 内（27BD968–D8），模型中只有 `Unit::set_hp` 做这件事：

- *范围。* 伤害、最大生命改变和生命恢复都经过它，所以小于 1 的请求，包括 0 与 1 之间的，都得 1。结果不为 0，因此没有 `hp_zero`，不死亡，不解除阻挡，卡也不进入冷却。标志本身不写 HP：已经小于 1 的 HP 保持到下一次写入。
- *结算。* 命中照常：公式值不变，不取消，受击照样给 SP，`modify` 行的 real 是写回后减写回前，HP 为 1 时是 0。
- *次序。* 增减一个增益时，标志先于属性改变（26FD3E0–434 和 26FD794，26FED98–DEC 和 26FF14C）。所以一个增益既有标志又改变最大生命时，开始时受保护，结束时不受保护。
- *绕过。* `force` 为真的写入不看标志（27BD628），例如原生的 `Entity.Suicide`（27B948C），模型中没有。撤退和漏怪不写 HP，照常离场。没有标志时才轮到抵消致命的增益，见下文。

94-p56c 第 0 局的 UID 12（幽灵鲨，二技能 7 级）有五次致命的请求，F2171、F2219、F2279、F2295、F2339：标志为真，下限和写入的值都是 4294967296，第一次的变化为 −46385789120，其余为 0，没有死亡，阻挡保持（seq 204953–221547）。标志结束后，F2413 的一次命中写入 0，死亡一次（seq 229620–229675）。0 与 1 之间的请求、最大生命改变和多个标志只有静态依据和测试（[buff_tests.rs](../src/engine/battle/buff_tests.rs)、[tests/stage_cases/undeadable.rs](../tests/stage_cases/undeadable.rs)）。

**推动。** `BattleController::push(来源, 目标, 力度)`（[push.rs](../src/engine/battle/push.rs)）对应动作 Knockback（327A3D8）的 `knockback[relative]`。由可颂的二技能调用，加载要求见「推动的增益」。

- *推力。* 等级为力度加来源的 `baseForceLevel` 减目标的 `massLevel`（27B4A7C、2B7A954），以 `pushForceZeroIndex`（3）加等级为下标查 `pushForces`：0、100、200、400、450、530、580，下标截到两端（2735E20）。推力为 0 时什么都不改变，调用者的晕眩和伤害照常（327A750）。
- *方向。* 默认从来源（干员取所在格心，敌人取当前位置）指向目标，归一化。`_useSourceDirection` 为真时，目标在来源的朝向上且距离平方大于 0.0625 才沿该朝向推，否则仍沿原方向，力度等级减去 `_decreaseForceLevelWhenNotInDirection`。目标转向推动方向的反方向（2B80F48）。
- *进入。* 速度加上 `方向 × 推力 × 0.5 × 0.02`，质量为 1；0.5 是 moveMultiplier。然后以原因 1 结束施放，写状态 9，解除阻挡。失衡中再次被推动，速度相加，0.1 秒的保护重新计时，不重新进入状态（462C414）。运动学刚体不受冲量（libunity 57EA30），仍进入状态。
- *减速。* 每次状态更新先令速率减去 `质量 × 9.81 × 0.5 × 摩擦系数 × dt`，摩擦系数取单位与地块两项之和，最低为 0；速率下限为 0，方向不变（2B98500）。速率不大于 0.1 且保护已过，就在这次更新离开：晕眩中进入 STUN，否则进入 MOVE，下一次更新才迈步。
- *位移。* 物理阶段在世界坐标中以 binary32 计算：根位置加胶囊质心，加 `速度 × dt`，再减质心；减去地图锚点后舍入到四位小数，再作一次往返（2B98950；libunity 58E0A0–BC、58E1F0–228）。质心由形状算出（libunity 58A340），只影响 y 的末位。每步位移的长度不超过 100 × dt（58E04C、58E684）。
- *失衡中。* 不能被阻挡，不寻路，不搜索。增益照常计时，所以先被推动再晕眩，离开失衡时只剩余下的时间。游标照常更新：滑过检查点但没有到达，就走回去；某次更新时到达终点就离场，只是越过则不算（2B8D4C0）。两个动态刚体之间没有接触（第 9、19、28 层互不碰撞）。死亡后不再滑动。
- *高地。* 高地地块有 1×1 的 BoxCollider2D（29993A4），与失衡中的胶囊碰撞。[contact.rs](../src/entity/contact.rs) 按原生的运算顺序移植 `b2World::Step`（libunity 58FCFC）中一个不旋转的动态形状对静止形状的部分，静止的有地图四边厚 1 的 `DeathArea` 框（第 13 层，`0x27ECA30`）、高地、被挡的边、失衡中的运动学单位和不是触发器的光环，按图层表 `MEETS` 过滤：默认材质摩擦 0.4，无弹性，速度迭代 8 次，位置迭代 3 次，然后按撞击时刻分步。相邻地块各算各的接触，所以沿地块接缝滑动时会被下一块的角推开。接触只改变位置和速度，何时离开失衡仍由减速一条决定。
- *高地事件。* 在地面的敌人滑动中，胶囊外框与周围八格的高地地块相距不到 0.005 时，这次更新触发 OnCollideWithHighLand，除非它正要离开失衡（2B98348、2B97D2C）。它只收尾已结束的增益，不移动敌人。

*依据。* 规则读自指令，胶囊、刚体、图层和物理设置读自导出数据。抓取 92-p56a 的 34 次推动逐位相同：冲量、635 次减速、601 次物理更新的位置和速度，其中 102 次有接触。95-p56d 第 3、4 局的 9 次推动也逐位相同，139 次物理更新中 54 次有接触；第 4 局的 UID 199 沿 X 轴正对地块（F1875）。

| 接触 | 更新次数 | 测试（[push_tests.rs](../src/engine/battle/push_tests.rs)） |
|---|---:|---|
| 正对地块 | 2 | `a_push_straight_into_a_tile_ends_there` |
| 斜着撞上一条边 | 10 | `a_skewed_push_slides_along_an_edge_to_the_next_tile` |
| 沿边滑动 | 80 | 同上 |
| 碰到一个角 | 5 | `a_push_onto_a_corner_is_turned_back` |
| 同时碰到两块 | 5 | `a_push_between_two_tiles_touches_both` |

120-r2a 第 8 局 F838，UID 1484 撞左框后由失衡转为移动，阶段 3 的 x 为 `beca3d71`（seq 1015847–8）。其他三边的几何来自同一函数，未用录像验证多边同时接触。

抓取没有覆盖的组合（从地块内部开始、三块以上）只与模拟器中运行的同一份 libunity 比较过：1,452 次推动、14,983 次更新，位置、速度和接触顺序全部相同。失衡免疫（UNBALANCE_IMMUNE，2B81064）没有来源，不建模。

**模式切换。** `BattleController::switch_mode(id, mode)` 把单位的当前模式改为 `_modes` 中下标为 `mode` 的一个，返回 `Ok(是否改变)`，模式不能执行时返回 `Err(原因)`（2BC7690）。技能的增益也切换模式，见「技能」；默认模式由天赋决定，见「天赋」。这两处的 `restartFSM` 为假，状态机不重启。调用返回时切换已完成：

| 对象 | 规则 |
|---|---|
| 旧模式的能力 | 逐个卸下（2BCB9F4）。施放中的能力先停协程、清施放：`_interruptAbilityOnDetach` 为 1 时以原因 1 结束并记 `cast_end`，为 0 时不记录（268A328–50、268A40C、268AEE8）。之后不再有效果和结束回调；已发射的投射物照常命中。尚未触发的监听留下，见「动画事件」。标志为 0 时旧片段也继续，状态检查（P3）之后切换且它的事件当帧到期时，当帧仍有一条 `anim_event`；标志为 1 时结束施放会播放 `_endAnimKey`，旧片段的事件不再到来（见「收尾动画」）。没有等到的监听由下一次 OnAttack 触发。 |
| 新模式的能力 | 逐个装上（2BCBB8C），周期取当前攻击时间，冷却归零即就绪（268A108、268AEE0），随后同一周期的 `ResetButKeepPastTime` 仍得零（3E6ED6C–DB4）。两个模式共有的能力也先卸后装，施放同样中断，同样就绪。没有装上的能力冷却停住。 |
| 触发器 | 选择器随模式更换。搜索期限归触发器，切换不重置（`Reset` 只在初始化时调用，2BCABF0）；两个模式引用同一触发器时共用期限，如 `enemy_1511_mdrock`。 |
| 天赋 | 旧模式的能力卸下之后，旧模式的天赋去掉自身增益，再去掉光环给出的增益；新模式的能力装上之后，新模式的天赋挂上自身增益（2BCBDC4、2A7838C）。技能增益的 `buff_new` 在切换之前，`buff_on` 在切换之后。光环在下一次阶段 6 进入其他干员。 |
| 朝向 | 按最后一次朝向强制再转一次（2BC78BC），进行中的转身因此立即结束，例外见「转身」。敌人的左右不变。干员若露出背面而最后一次施放朝向侧面，则转为正面（26A6188–98）；普通转向时侧面保持原来的正反面（26A84B4）。 |
| 其他 | 生命、阻挡、阻挡位移、状态、游标、位置、速度和其他增益都不变。 |

`SwitchMode` 节点的 `_restartFSM` 为真时，切换之后状态机停下，再以同一状态重新开始（2BCEE24，100-p57-k F1069，`unit_state` 为 1 → −1 → 1）：BORN 重新计时（2B5E044）；晕眩重播片段（2B74A40）；ATTACK 先结束替换普攻的施放（2B73C34）。重新进入时先查新模式有普攻且当前触发器可触发，再重新搜索、施放；任一步失败都回 IDLE（2B733B8）。普通选择触发器须能锁定上次目标，组触发器只要求有子项。前者若没有旧目标，本次不搜索，不消耗搜索期限。目标已是当前模式时什么都不做。技能进入 SKILL 的干员不准入这个节点。

没有重启时，状态在下一次状态检查（P3）才反应。敌人在 ATTACK 中先回 MOVE，再下一次更新才搜索（2B92CD8–CF4）；在 COMBAT 中仍有阻挡者就当次用新模式的 `_combat` 施放，不算首次攻击，`_combat` 为空则留在原地不施放（见「阻挡资格」），没有阻挡者就回 MOVE（2B95298–388）。干员在 ATTACK 中当次用新触发器搜索，有目标就留在 ATTACK 施放，没有目标或搜索期限未到就按 ATTACK 的退出时间回 IDLE（2B73988–C20、2B47110–18，见「治疗」）。干员在 COMBAT 中，若新模式有 `_combat` 且仍有阻挡目标，能力就绪后就施放；否则当次检查就回 IDLE（2B718D4）。晕眩中可以切换，清除后按新模式重新选择。在一次更新中间调用时规则相同：阶段 7 之前切换，当帧到期的效果不再发生；之后切换，效果已经发生。

| 输入 | 结果 |
|---|---|
| 当前模式 | 返回 `Ok(false)`，不改变施放。原生比较的是模式对象（2BC7750–70），因此 `_modes` 中指向同一 UnitMode 的另一个下标也算当前模式。 |
| 不存在的下标 | 返回 `Ok(false)`，与客户端一样不做任何事（2BC7A1C–30）。 |
| 存在但不能执行的模式 | 返回 `Err`，内容是加载时保留的 `LoadError`，单位不变。客户端会照常切换。例如 `char_381_bubble` 的模式 1 的 `_animKey` 为空。 |
| 不在场的单位 | panic，与 `add_buff` 相同。 |

原样本中只有 `char_284_spot`、`char_201_moeshd`、`char_210_stward` 和 `char_211_adnach` 有两个可执行的模式，第二个的两个模式都是同样的近战普攻，后两个的只有选敌规则不同，其他测试用真实记录改出第二个模式（[tests/stage_cases/modes.rs](../tests/stage_cases/modes.rs)）。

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

*平行组。* AbilityParallelGroup 作为技能的能力，一次施放全部子能力，等它们都结束。它与 AbilitySequenceGroup 共用 [Group](../src/parts/ability/group.rs)，由各自的 `Plan` 处理启动、回调和结束：

| 时刻 | 动作 |
|---|---|
| 施放 | 先数就绪的子能力，再依次施放它们；被拒绝的减一（3063E38–3F48）。就绪指冷却完毕且没有生效（2688E94、`Unit::ready`），对组自己也一样。一个也没有接受则组也被拒绝，不付 SP，操作留待下一帧重试（2A63104）。然后组自己开始，计时器取子能力冷却中最长的，在部署时与 AbilitySequenceGroup 的和按同一规则算出（30639AC，见「共用能力的施放」）；子能力的计时器不动（100-p57-t，seq 87713–87736）。 |
| 子能力结束 | 不论原因，计数减一；归零时组在这个子能力的结束之内以同一原因结束，所以组的 `cast_end` 在前（3064448；seq 175027–175039）。两个子能力同帧结束时组也只结束一次。 |
| 组结束 | 每个子能力的计时器归零（30641EC），随后与其他技能的结束相同。 |
| 是否生效 | 组自己或任一子能力生效（`_alsoCheckChildrenAffecting`，306303C），期间不回复 SP，也不能再施放。组被 `InterruptCharacterSkill` 提前结束时子能力继续，要等它们也结束，技能才就绪（静态依据和测试）。 |

晕眩不结束组。撤退或阵亡时技能以原因 1 结束组，子能力随能力卸下而丢弃，没有 `cast_end`（`_alsoInterruptSubAbilities` 0），与 AbilitySequenceGroup 离场时相同。这一段、被拒绝的子能力和同帧结束只有静态依据和测试（[parallel_tests.rs](../src/engine/battle/parallel_tests.rs)）。随机组、逐个尝试的组和 `_mainAbility` 不建模，按类名或字段拒绝。

*标记。* 组中的 AnimatedActionToTargetAbility 在施放时选目标，选择器的规则见「选敌」。它没有动画，只让干员转向部署方向（`_faceToDefault`，306B374–7C、306B614）；同帧阶段 7 给目标加上增益，下一帧结束。没有目标时照常施放和结束，什么也不加（100-p57-t，seq 87722–87731、87921–87925）。增益的时长取技能的 `duration`，由目标自己计时，与技能和干员是否还在场无关。100-p57-m 第 0 局有真实的标记：F1759 在两个同重的源石虫中选了 UID 32（seq 100617–100686），F3780 在四个敌人中选了最重的 UID 76（seq 354989–354991）。这一局在 F3990 部署了一名没有预制体数据的干员，不能作参考；去掉他之后，截到 F3988 的记录都相同，两次目标由 [whole.rs](../tests/stage_cases/ungrouped/whole.rs) 固定。标签 `sarkaz` 的优先和嘲讽等级引来攻击没有采集，只有静态依据和测试；洋灰一技能的施放和没有目标时的操作也是如此。

攻击的 CastSkill 前两步相同（进入 SKILL、施放并付 SP），之后按普攻的施放进行：等待动画事件、选定目标、逐个生效、等到结束，SKILL 随后回到 IDLE（94-p56c 第 4 局 seq 2581034–2587059）。它的 `cast` 行没有目标，也不改变普攻的冷却和退出时间。事件前被晕眩、撤退或死亡打断，则没有命中也没有增益，SP 不退（2A6105C）。

*先找目标的攻击。* 有触发器的 CastSkill 进入 SKILL 后，`_useTriggerInManualMode` 为 1 时立即搜索一次，不论触发器是否到期（2A62A7C、2B47114）；为 0 时用触发器现有的目标。没有目标则施放失败，SKILL 在同一帧回到 IDLE（2A62CD4–D44、2B747C8–F4、2B7490C）：SP 不扣，正在进行的普攻已经结束，操作也已用掉。有目标则转向它，付 SP 并施放；事件到来时再选一次，发起时的目标只要活着就留在名单里，与普攻相同。那时一个目标也没有，施放以原因 3 结束并退还全部 SP（2A61100–60）。只有静态依据和测试。

*自动施放。* `automatic` 为真的 CastSkill 在干员每次更新的末尾检查同样的条件，晚于这次更新的 SP 和阻挡搜索，因此 SP 充满的那一帧就施放，不需要请求（2A53534、2B68EC8）。BORN 中也可以，并打断正在进行的普攻；晕眩时不行，之后每次更新再试，标志结束的那次更新就施放。

*替换普攻。* 替换有两个入口，都要求 SP 足够且没有晕眩（2A50878）：

| 入口 | 条件 | 随后 |
|---|---|---|
| 普攻即将开始（2A6FBF0、2B736C0） | 没有触发器，或立即搜索一次能找到目标。这次搜索不看期限，到期了才重设期限（2B47134）。找不到则普攻照常。 | 当次就施放技能的能力，状态不变。没有触发器时沿用普攻的目标，否则用自己找到的。 |
| 每次更新的末尾（2A6F26C） | 有触发器，且它到期并找到目标。技能的能力不在施放时，这个触发器每次更新都检查，与 SP、状态和冷却无关，BORN 和晕眩中也一样。 | 只登记。此后攻击和搜索都用技能的能力和触发器（2B5B4F4、2A70788），由状态在下一次机会施放；旧的普攻照常打完。 |

登记的次序是：付费（`sp`、`modify` 行）、装上能力、接过普攻冷却的周期和余量，最后停止回复（2A70078、2A70188、268AA1C、2A527CC）。施放开始时，能力组的 `ResetCooldown(true)` 只按当前周期重置余量，不从子能力重算周期（3063D58、268A75C）。装上时的 `Reset` 以及增益与包装能力在生效时的 `UpdateCooldown` 才重读各自的周期（268AEE0、268A81C）。已登记时不再付费（2A7014C）。技能的能力就绪后按普通施放进行：同样的动画事件、投射物、冷却和收尾动画，只是能力、倍率和投射物不同。干员的任何一次攻击结束，都使技能能力的冷却归零（2A70370），因此等着旧普攻的替换随即可以施放，不等余量走完。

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

*共用能力的施放。* 根单位 `_commonAbilities` 中的 ActiveBuffAbility、AnimatedActionToOwnerAbility 和 AbilitySequenceGroup 以及天赋的 ActiveBuffAbility，只由 `TriggerAbility` 施放（[node/unit.rs](../src/parts/node/unit.rs)，直接施放见 [ability/cast.rs](../src/engine/battle/ability/cast.rs) 的 `cast_at`），与普攻和技能共用一条施放路径，在每个模式下都计时，与普攻互不影响，晕眩也不打断：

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

其他字段须为 [ability/read.rs](../src/parts/ability/read.rs) 中该类的读取函数接受的值，按 `<干员>._commonAbilities[i].<类>.…` 拒绝；组内的写成 `AbilitySequenceGroup._abilities[j].…`。依据是 100-p57-k 第 0 局风丸的 `kazema[switch2stand]`（F1006–F1069）和 `kazema[switch2normal]`（F1670–F1733）。这一局是历史样本，不在日常参考中；格式二、格式三都整局一致，含她的两次部署。她在模式 1 中受到致命伤害只见于 100-p57-death；该局的 `skchr_haak_3` 不能加载，不能整局比对，由 [sequences.rs](../tests/stage_cases/sequences.rs) 用她未经删改的记录固定。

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

*依据。* SP：60-p53、70-p54、71-p54c 三场第 0 局中斑点和泡泡的全部 318 次变化，帧和数值都相同，包括满 SP 后停住和效果结束后第 30 帧的第一点。施放、模式、治疗和到期由 70-p54 和 71-p54c 第 0 局的录像逐行比对，两局是历史样本，不在日常参考中；打断普攻见 55-a 第 3 局 F912–F931（seq 697451–697582、699082–699083）。另有 80-p55 的四处：

| 规则 | 原生记录 |
|---|---|
| SP 恰好够时施放，之前逐帧拒绝 | 第 1 局 UID 340：39 点时 F2007–F2010 四次被拒，不付费（seq 541287–541748）；F2011 阶段 3 得到第 40 点（seq 541790），同帧阶段 5 用同一请求施放（seq 541880–541897）。 |
| 技能期间撤退 | 同一单位 F2161 撤退：停机、卸下技能的能力、增益失效和收尾、模式回到 0、回收，都在阶段 5（seq 561808–561848）。 |
| 再部署从头开始 | F4400 的 UID 547 模式为 0、SP 为 64424509440（seq 807927–807936），与 F1260 相同；F4430 得到第一点（seq 810344）。 |
| `_switchToState` 为 0 | 第 2 局 UID 595（泡泡）在 F1870 的普攻中施放：没有状态变化，付出 193273528320，阶段 7 加上 `multi_def`，F1871 结束，余量 150180689920（seq 942383–942513）；普攻照常于 F1865 生效、F1887 以原因 0 结束（seq 941814、944327）。 |

94-p56c 第 0 局的 UID 12 见证了效果之后的晕眩，`skchr_ghost_2` 7 级，12 秒：F2010 阶段 5 施放并登记（seq 191664–191678），阶段 7 加上 `ghost_s_2`；F2371 阶段 3 依次为 `ghost_s_2` 失效和收尾、加上 `stun`（42949672960 raw）、撤销登记、解除阻挡（seq 224929–224944）；F2372 打断普攻，由 2 到 5（seq 225050–225052）；F2401 得到第一点 SP（seq 228219）。10 秒时早一帧由 95-p56d 第 0 局证实（1 级）：F1600 加上晕眩，F1601 增益才失效并进入 STUN（seq 155637、155736）。同一帧内的致命命中和技能期间的撤退只有静态依据和测试。

80-p55 第 2 局另有自动施放和替换的记录，它是日常参考，整局逐行比对，含三名干员的全部 SP 变化：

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

**预置装置。** 地上实例本身不是手牌；角色卡与装置卡另行注入。启动跳过隐藏实例，脚本按别名激活或撤下。以下是两种装置在客户端中的权限，依据为 82-p55s 的两局回放和静态代码：

| 项目 | `trap_025_prison`（`act15d0_02`，第 0 局） | `trap_013_blower`（`act13d5_01`，第 1 局） |
|---|---|---|
| 类型 | Trap，类别 1（seq 23894、23939） | MapDependentTrap，类别 2（seq 148368–148540） |
| 归属和占位 | 我方，占位 0 | 我方，占位 0 |
| 可发动 | 可以，手动。SP 24 时三帧均被拒且不扣，满 25 的 F751 由重试施放，扣 25 SP 和 5 费用（seq 54441–54658） | 不可以。技能为被动，817 次请求全部被拒（自 seq 149683） |
| 可撤退 | 不可以，1555 次请求全部被拒（自 seq 56115） | 不可以，807 次请求全部被拒（自 seq 150054） |
| 可选中 | 两个禁止点选的字段都为 0（+394、+38D，2B5A620、34431AC）。回放没有点击，实际点选未观察到 | 同左 |

预置单位不能撤退由 `builtPredefined` 决定：没有 `_ignoreParentWithdrawable` 时，`_withdrawable` 为 1 也无效（2B5C310、2BB94EC）。

**敌人朝向。** 朝向决定枪口在哪一侧。出生时按游标的下一方向（InitFaceTo 2B87800），之后每次移动按移动方向（2B897E4），进入目标前最后 0.25 格不转（2B897BC–D8）；近乎竖直的移动（|y| > 0.992）改看路线的下一个转向（2B88094、297AF50）。不能动的单位（眩晕、冻结、不可移动、浮空，27B17F4）只有强制才转（27B634C），被眩晕的敌人强制也不转（2B87E8C）。身体的方向随朝向改变，改变之前发事件 67，之后发 66（27B0660）；`_bodyDirectionPolicy` 为 1 的只分左右（2B87B48）。施放时面向目标，距离不超过 0.2 不转（27B67C4）；阻挡本身不转向。SingleSpineAnimator 直接比较传入的向量，不归一化，近乎竖直（|x| ≤ 0.05）时两侧都不变，也不消耗首次转向（26B4C28、26F2E00）。

FaceSwitcher 每次重置逻辑侧为 `_defaultLOrR`（1 右，其余左，26A5B90）。图形另有显示侧，决定枪口和脚点；出生时先取脚点，再按路线转向（2B87550、2B87558）。新对象显示右侧（26F4704），从池中取回的沿用上次显示侧；转身中回收会先完成转身（26A8398、26A8E30）。首次左右转向立即同步两侧，之后普通转向在半程才改变显示侧。没有 FaceSwitcher 的单骨架只有显示侧，逻辑也读它（26B3850）。`_isFixedRotation` 非零的敌人只有强制才转（27B6414）。`_dontSetEnemyFaceByCursorWhenBorn`、`_useMoveDirAsFaceDir` 非零的敌人不能运行。`57-refs` 第 1 局录到四次向左射击：两名弩手施放时 `face52` 的新方向 X 均为负，分别在 F2702、F2770、F2843、F2916 发射。

**干员初始朝向。** 部署方向为右或左时朝该侧。为上或下时，部署方向先加上 0.5 倍的一侧单位向量，归一化后强制转向（`Character.OnBorn` 2B698D0–2B699F0）；这一侧由全部路线的起点列与干员所在列比较得出（`Map.TryGetInitialLOrR` 2969F14–296A064）：

| 与干员不同列的起点 | 朝向 |
|---|---|
| 都在左侧 | 左 |
| 都在右侧 | 右 |
| 两侧都有，或一个也没有 | 不加侧向，保持皮肤中 FaceSwitcher 的 `_defaultLOrR`（26A5B90）；已导出的 20 名干员都是 3，即左 |

比较的是 `routes` 中每条 WALK 或 FLY 路线，不论是否有敌人使用；`extraRoutes` 不参与（29667D4）。占位路线不计：客户端读取关卡数组时，把 motionMode 为 2 的元素转成空值，不看位置和用途（5C7F748，由 67EF688 调用），比较时跳过空值（2969FD0）。回到 IDLE 时按部署方向再转，上下方向不改变左右（2B71340、2B67C84、26A6008）。因此这一侧保持到第一次与目标横向相距超过 0.2 或方向偏向左右的施放。`_isFixedRotation` 非零时仍可强制转向，跳过的是回到 IDLE 等非强制转向。例：`main_00-04` 的路线都从第 0 列开始，在 (5,4) 向下、时间戳 14 部署的 `char_503_rang` 朝左，首箭在 F469 位于 x = 3.8518，F475 造成伤害；若朝右则为 4.2795 和 F474。

原生 60-p53 录到两种结果。第 0 局 `main_00-01` 的敌人都从第 8 列出发，占位路线 0、1、8 在第 0 列，在 (1,3) 向上部署的 `char_501_durin` 得到右，转向向量为 (0.5, 1) 归一化（seq 68281、68283）。第 2 局即上例：得到左（seq 893054、893056），首箭位置和伤害帧都相同（seq 896952、897558）。没有答案时保持默认侧、未使用的非占位路线计入，只有静态依据和测试。

**转身。** 改变左右或正反不是瞬间完成的，正在转身的单位以转动中的挂点发射和受击。规则属于 FaceSwitcher（26A6150），对干员和敌人相同，实现在 [unit.rs](../src/entity/unit.rs) 的 `switch` 和 [muzzle.rs](../src/entity/muzzle.rs) 的 `Turn`。

- *时钟。* 确定性模式下它是一个 BattleTween（26A85BC、26A8B04），由 `BattleTweenMgr.Tick` 在每帧时钟之后以 `deltaPlayTimeFP` 推进（26D9468），与渲染时间无关。
- *两段。* 每段为 `_switchTime` 的一半，线性。先绕自身 Y 轴从静止转到侧立（90°），再从对侧的侧立转回静止。左右和正反在第二段开始时才改变露出的面（26A92AC）。第二段在第一段结束的那次推进中开始，下一帧才走动，所以这一帧的角度与前后不成等差。`_switchTime` 为 0.15 时，第 1、2 帧在第一段，第 3 至 5 帧在第二段，第 6 帧静止；13 个准入敌人为 0.1，共 4 帧。
- *方向。* 由原来的正反和新方向决定（2BFF368）：从正面向左、从背面向右为顺时针，向右、向左相反，上下总是顺时针。敌人按正面计算。
- *中途再转。* 先完成前一次：第一段中立即露出最新的一面，第二段中保持已经露出的一面。然后从静止重新开始（26A87A4、26A8E30）。方向不变则不重来。
- *不转身。* 第一次得到方向、强制转向立即完成并结束进行中的转身：出生、切换模式（2BC78BC）、DEAD（2B72194，`_disableRotateWhenDead` 为 1 的不转），以及播放只有正面才有的片段。施放、回到 IDLE、移动和被推动都不强制。切换模式时按最后一次的方向强制转向；敌人、单骨架召唤物和单骨架陷阱的动画只认左右，最后一次若近乎竖直就不经过 FaceSwitcher（26B4D10），进行中的转身继续。
- *终点。* 与静止时的姿态逐位相同。

加载要求 FaceSwitcher 的 `_switchTime` 为正；静止旋转的四元数须满足 `w = 1`，`x`、`y`、`z` 的绝对值均小于 `1e-7`。单骨架动画器的 `_neverImmediatelyFaceSwitcher` 须为 0。敌人的挂点随它所在的节点转：FaceSwitcher 的 x 取反，骨架绕 y 转 180°。

*依据。* 95-p56d 第 2 局的流星（UID 84）在 F1312 施放时从右转向左，火球 91 每帧的瞄准点都录到了（`aim56`，seq 559351–559980），F1313 至 F1317 逐位相同；第 0 局的幽灵鲨（UID 12）在 F1391、F1392 受击时正在转身，只差 z 的末位（seq 133712）。前五局的 507 行瞄准点全部相同。当时的 46 份格式二参考（历史样本）中没有在转身时发射的投射物。中途再转、强制转向（包括切换模式）和 DEAD 只读自指令，没有抓取。

**投射物的增益。** 记录的 `_actionController` 决定命中时给谁加哪些增益、何时收回、结束时另加哪些（29EC29C、29EC344、29EB8A8、29EF344）。十个开关和 `_extraBuffsInTheEnd` 都照读，规则见 [P5_BATTLE_FRAMEWORK.md](../P5_BATTLE_FRAMEWORK.md) 第 27 章；已导出的 18 个投射物的开关都为 0，`_extraBuffsInTheEnd` 都为空，所以只有测试（[projectile_rule_tests.rs](../src/engine/battle/projectile_rule_tests.rs)）。

**投射物。** 投射物由弹道类和一列行为部件组成，流程在 [projectile/](../src/engine/battle/projectile/mod.rs)，部件在 [parts/projectile/](../src/parts/projectile/mod.rs)，预制体由 [stage/prefab/projectile.rs](../src/stage/prefab/projectile.rs) 读取，没有登记的部件按类名拒绝。发射时按当前姿态把枪口局部点转到地图上，分配全局 UID。枪口和其他挂点取单位上次刷新的片段和时间，没有烘焙点才用身体上的固定点（2BC8BC4、2705D84，[mount.rs](../src/engine/battle/mount.rs)）。P9 先按播放速度推进，循环片段按累计时间对片长取余，恰到片长时取零；再刷新挂点、发事件、交接排队片段（2703928–395C、2704128、27039E8–2703A0C）。换面同步时按同步后的轨道刷新（2705D64）。停播不清挂点（2705910）；设片段时，仅当实际片段名是烘焙面键且该面的 `skipZeroFrameUpdate` 为假才立即刷新（2702970–27029A0、270501C），包括零时长的 `Default`。骨架中有记录的零时长片段不等于缺片（26B24FC–2510）；用作攻击计时的骨架片段仍须为正时长。例如 `120-r2a.6` F2453 的 P7 刚换到循环片段就发射，弹 29 仍用 UID 21 的起手片段在上一次 P9 的采样。本次生命首次刷新前仍按所播片段取点，不模拟池中旧点或新点的世界原点（2708024）。

取样间隔为 `FIXED_DELTA_TIME_FP` 除以 `bakedStepInterval`，序号为 FP(时间) 除以间隔后向下取整（2706944–9C0），再在相邻两点间按 f32 余量插值，到最后一点为止（2706D8C–2F0C）。骨架直接换片（与 `_mixSettings` 插播不同）：取上一次已应用的轨道，未应用就再次换片时越过中间请求（93FAEB4）。目标按 f32、来源按 FP 以新速度推进（2703928、27039A8）；在时长内，取两轨各自局部坐标，以目标时间除混合时长插值，再做一次当前姿态变换（27062AC、2706714）。挂点先刷新，再只检查目标片段的事件（27039E8、2703A04）。枪口和受击挂点经世界坐标转回地图坐标（29D32A8、296F394），不能消去锚点往返。复用敌人在 Graphic 下的挂点用回收时舍入的偏移（2BCFD68、2BD2890）。朝左时骨骼绕 Y 轴转 180°（26B0CA4），单精度下正弦不为零；FaceSwitcher 节点自己的 x 也取反（26B0A34）。流星的 x 为 −0.03：朝左的枪口由 94-p56c 第 4 局 F574 的发射（seq 2475249）证实，朝右的受击挂点由第 3 局的 16 次命中证实；朝左的受击挂点由 95-p56d 第 2 局的火球 96 证实（seq 573551）。烘焙的枪口和受击挂点坐标相对于原挂点的父节点；直接挂在单位根下的点不再叠加动画器偏移。`trsData` 的第 0 个元素是位置的末下标，第 1 至 3 个是 x、y、z 各自的标志，非零为一个常数，为零则每个采样点一个值（2706CD0，z 见 2706E34–6C）。已导出的枪口和受击挂点 z 都不变，只有流星和 `char_363_toddi` 正反两面的受击挂点不为 0（都是 0.0963），前者由 94-p56c 第 3 局 `projectile_mocock` 的飞行（F2797 起，seq 1720661）和上述瞄准点证实。干员皮肤先按相对旋转、再按父节点旋转计算，不能合并（2B683CC、libunity.so 2D392C–2D3944）。原生把相机 X 角转为正角后设置世界旋转（26AF768、2779150）。

**实测范围。** 采集的 18 关中，敌人重置后 `transform` 行的 Graphic 世界旋转均为 `3e8483f1 80000000 80000000 bf7746ea`（X 轴 330°）。其中 14 关准入；其余准入关 `main_00-08`、`main_01-04`、`main_01-10`、`wk_armor_3` 未覆盖。干员旋转只由挂点位置间接验证。`projectile_arrow`、`projectile_magic_ball` 和 `projectile_mocock` 的枪口和飞行步 XYZ 舍入前位型均与原先的采集一致。`57-refs` 第 1 局另有 `projectile_crossbow` 和 `projectile_enemy_magic_ball`。`57-refs` 两局共 233 次发射，对应的 `playKey` 播放速度都是 1，不能用来验证其他速度下的枪口取样。

抛物线用未舍入的两挂点初始化重力和竖直速度（2EEDDB0、2EEDFA4），发射位置另按四位小数写回。下一 P3 起追踪受击挂点，抛物线按 XY、直线按 XYZ 归一化，逐轴先乘帧时长再乘速度（2EEF070、2ED0768）。抛物线另算 Z，下降时按本步未舍入的剩余水平距离重算重力，再更新竖直速度（2EEF3A4、2EEF54C）。每步 XYZ 写回四位小数后判到达，轨迹只比较地图 XY。到达时目标仍存活才结算。法术减伤按 Q32.32 顺序先乘 (100−法抗)，再乘 FP(0.01f)，与物理共用下限（2735404）。

**投射物的时限。** `_lifeTime` 秒是飞行的上限。OnTick 先把步长加到已飞时间上，已飞时间不小于时限就到期，然后才轮到移动（29E6F8C、29E7094）。所以到期的那一步不移动，即使这一步本可到达；它在原地结束，目标仍有效就照常命中（`_alwaysHitTraceTargetInTheEnd`，29EB4B4、29EC6F4），已死亡或离场则没有命中。之后移动组件按 `_forceReachedWhenTimeup` 报告到达（29DD6BC–EC）。各行的次序因此与到达时不同：

| 情形 | 次序 |
|---|---|
| 到达 | `proj_reached`、`hp`、`modify`、`proj_stop`、`proj_recycle`、`impact` |
| 到期，目标有效 | `proj_stop`、`hp`、`modify`、`impact`、`proj_reached`、`proj_recycle` |
| 到期，没有有效目标 | `proj_stop`、`proj_reached`、`proj_recycle` |

时限按 `_lifeTimeType` 取：0 为 0，1 为 `_lifeTime`，2 为 3600 秒；`_getLifeTimeFromBB` 为 1 时取黑板的 `projectile_life_time`（29F0250）；3（CUSTOM）由子类自己定，按字段名拒绝。上表是 `_alwaysHitTraceTargetInTheEnd` 和 `_forceReachedWhenTimeup` 都为 1 的；前一个为 0 时没有强制命中，后一个为 0 时不补到达，`_alwaysReachInTheEnd` 为 1 时到达排在 `proj_stop` 之后、停止的动作之前。*依据。* `projectile_svrash` 的时限为 0.22 秒，没有移动组件：40-p51-a 第 4 局 UID 152 在 F450 发射（#782746），第 7 步 F457 以 1002158080 到期并命中（#782992–783009），55-a 第 4 局 UID 162 相同（#847622–847894）。会移动的见 100-p57-m 第 0 局的 `projectile_chr_lolxh`（0.22 秒，速度 10）：UID 99 从 F4042 起移动六步，第 7 步 F4048 以 1002158080 到期，没有再按速度移动，各行次序同上表第二行（seq 396973–397025），另七次相同。到达之前，它的 x、y 直接写成目标的位置（seq 397018–397020），此后在停止时搜索的部件从那里找目标。到期时目标已失效的情形只有静态依据和测试（[projectiles.rs](../tests/stage_cases/projectiles.rs)）。参考局中没有投射物到期。

**投射物的攻击力。** 投射物保存发射者的 ObjectPtr 和共享的命中节点，不逐发保存攻击力。取动作时预处理节点（268BC30、3030194）；同一节点再发射会覆盖缓存。换节点后，已飞出的仍读旧节点的缓存。命中时有四件事各自判断：发射者是谁（ObjectPtr 的槽位和 UID）；它是否仍是同一对象；它是否在场，只决定天赋附加的增益还给不给（见「天赋」）；攻击力取自哪里，由能力的 `_useCachedAtkOnly` 决定，加载时写进命中节点。

| 能力 | 发射者 | 攻击力 | `modify` 的来源 |
|---|---|---|---|
| `_useCachedAtkOnly` 为 0 | 仍是同一对象（29E22E0–F0、7F98F4C） | 当前有效值（32226BC–27B8、325DC2C）。途中增减的增益都算数；死亡或漏怪而未回收的也算，增益这时已清除，即出生值 | 它的 UID |
| | 已回收，不论槽位是否已给别的单位 | 节点的最后一次缓存（32227C0–284C、325DB50–78） | 0 |
| 为 1 | 不论 | 节点的最后一次缓存（治疗 325DB48，伤害 3222CF0） | 治疗：同上两行。伤害：`_transferSource` 为 1 时同上两行，为 0 时总是 0（2BF8B78） |

结算用的是攻击力乘以命中节点的倍率（27354B4、2735C0C）。防御、法抗和 5% 的下限都按乘后的值计算。

*缓存攻击力的伤害。* RangedAttack 的 `_useCachedAtkOnly` 为 1 时换用 ApplyCacheAtkDamageFromProjectile（30355EC–738）。次序是（2BF8A2C）：命中附带的增益照常先加，来源是发射者；发射者仍是同一对象时，它收到 ON_CALCULATE_CACHED_PROJECTILE_DAMAGE（40）而不是 ON_CALCULATE_DAMAGE（2BF8B68，27C09DC、2763D90）；然后才按 `_transferSource` 去掉来源。没有来源的伤害因此不触发发射者的 ON_OUTPUT_DAMAGE；击杀仍算给发射者，因为凶手取上下文的来源栈顶（27C0220），投射物执行动作时把它设为自己的来源（29EF514）。动作取自该事件的模板都按事件名拒绝，所以这里只剩它末尾的收尾。`_useCachedAtkOnly` 为 0 时原生不读 `_transferSource`（3035674），它须为 0。已导出的干员和技能中没有这样的 RangedAttack；`prefab_data/` 中有 13 个敌人有，它们的投射物都未准入。所以模拟器中这样的伤害只由测试执行（[projectiles.rs](../tests/stage_cases/projectiles.rs)），规则由下面的采集证实。

*缓存攻击力的依据。* 三局采集时的导出未覆盖全部干员或技能，下列证据不是整局比对：

- 伤害，100-p57-w 第 0 局 W 的 `projectile_chr_cqbw_s3`：F1556 以 3053721747456 发射（seq 89872），F1585 她得到攻击力增益，F1646 命中两个敌人时当前值是 4492535791616，仍按 3053721747456 结算，来源列为 0，她没有收到任何事件（seq 101620–101790）。ON_CALCULATE_CACHED_PROJECTILE_DAMAGE 没有单独采集，只有静态依据。
- 治疗，100-p57-u 第 0 局图耶：F1496 以 1181116006400 发射（seq 81236），F1499 她得到攻击力增益，F1501 仍按 1181116006400 回复（seq 82266–82278）。100-p57-full 第 0 局 F1623：目标在途中已被治满，治疗照常结算，变化为 0（seq 83401–83424）。
- 对照，`_useCachedAtkOnly` 为 0 的箭，100-p57-u 第 0 局 Rangers：以 1155346202624 发射、途中得到增益的按 2594160246784 结算（seq 81422–82504），以 2594160246784 发射、途中失去增益的按 1155346202624 结算（seq 96570–97467）。

普通撤退当场回收，死亡和漏怪在 1 秒后回收（见「结算」）。同一帧内，发射者的 UID 小于投射物，它的增益先计时。发射者仍在时取当前攻击力已由 71-p54c 证实：治疗在 F1413 以 824848473472 发射（seq 81415），增益在 F1416 的更新中先到期（seq 81607–81624），同一帧稍后命中，缓存仍是 824848473472，读到并结算的是 717259538432（seq 81688–81696）。发射者先离场的情况由 93-p56b 第 0 局证实：Spot 在 F1697 撤退，他的治疗在 F1699 以缓存的攻击力结算，来源列为 0（#93981–93994）。来源写 0 与指令一致：来源为空时 Modifier 得到空的 ObjectPtr（2BF89E0、325DB88–BC、7F997A4），其 UID 为 0，而探针的来源列读的就是这个 UID。槽位已给别的单位的情形仍只有静态依据和测试。

**治疗。** 干员的 `_attack` 为 RangedHeal 时，施放、动画事件、投射物、冷却和收尾动画都与 RangedAttack 相同；为 Heal 时没有投射物，动画事件到来后的阶段 7 直接结算，如同近战攻击。不同之处如下：

| 项目 | 规则 |
|---|---|
| 目标 | 与施放者同阵营，存活，在范围内。排序 3 要求 HP 比例小于 1（2B03E78）。比例为 clamp(HP ÷ 最大 HP, 0, 1)（27B2FE4），与 1 相差不超过 42950 raw 算满血。排序 30 则优先选增益列表中有可抵抗增益的目标，即使已满血；其余目标仍排除满血的（2B07A9C）。施放者自己也可以选。没有符合条件的目标时不施放。 |
| 顺序 | 上述排序在同一优先级内按生命比例从低到高，按 FP.EN3 分桶比较（2B0C504、85EDA84），相等时 UID 小者优先。损失的 HP 数值和嘲讽都不参与。 |
| 结算 | 回复量等于攻击力（`_isHpRatio` 为 1 时改用目标最大 HP）乘以能力的倍率（2735C0C、27350CC，见「投射物的攻击力」），不受目标的防御和法抗影响。HP 不超过最大值（27BD9D8）。目标已死亡或离场则没有任何效果。 |
| 退出 | `_escapeTime` 可为非负秒数，见下文。普攻和空能力的须为 0。 |
| 字段 | Heal 和 RangedHeal 都读取 `_isCont`、`_isHpRatio`、`_hasNoActionNode`、`_ignoreHealFree`、`_applyEPHeal`、`_applyHealScaleToEPHealScale`，不要求全为 0。RangedHeal 的 `_useCachedAtkOnly` 可以为 1，见「投射物的攻击力」；`_projectileKey` 可以是任何部件齐全的投射物。`_preDelay` 不限：等待动画事件的能力不读它（306EE8C–EEA0）。 |

原样本中，`char_284_spot` 的模式 1 使用 RangedHeal，由技能或 `switch_mode` 进入；`char_120_hibisc` 使用 Heal（93-p56b 第 2 局：F1702 施放，F1717 以 345 ×（1 + 0.08）的攻击力回复，seq 851551–852777；F2152 目标已满仍照常结算，seq 896613–896626）；`char_226_hmau` 的一技能以同类能力替换普攻，见「技能」。治疗和元素回复的倍率可来自能力黑板，也可按配置从最终特性黑板取 `heal_scale` 和 `ep_heal_ratio`；取自特性的数值须在 FP 范围内。轨迹也写 `modify` 行，damage_type 为 4，amount 为回复量，real 为非负的真实变化；伤害的 real 为负。

*退出时间。* 干员的 ATTACK 和 COMBAT 各自记录退出时间。每次施放结束时，不论原因，都把本状态的退出时间设为当时加上该能力 `_escapeTime` 的时刻（分别为 2B74010–80、2B71FB8）。在 ATTACK 中搜索没有找到目标，只有到了 ATTACK 的退出时间才回 IDLE（2B73AF0）。等待期间：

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

一局一个文件 `<id>.trace.zst`，由 ArkHook 在设备上写成，模拟器直接读取，中间没有转换，也不手工修改。本节是格式四的说明；[src/trace.rs](../src/trace.rs) 的 `events!` 是它在模拟器中的唯一实现，读、写和比较都由这张表生成。改格式要同时改 ArkHook 和这里，并重录参考。

### 文件和头

zstd 压缩的文本，帧尾带校验和。行以 LF 结尾，字段之间一个空格，只用可打印的 ASCII（20–7E）；行尾没有空格，只有末尾的 `key` 为空时例外。键（`key`、关卡、干员、模组、皮肤）中的空格写成 `%0020`，`%` 写成 `%0025`，读入时还原；模拟器内部始终用原键比较。损坏或截断的文件是错误，不当作较短的录像。

头取自 LoadAutoReplayGame（26D2B4C）的入口：

```text
trace 4 <资源版本>
stage <stageId>
run seed=<i32>
member <card> <character> <phase> <level> <favor> <potential> <skill> <skill_level> [<module> <level>] [skin=<skinId>]
op <stamp> <op> <card> <row> <col> <direction>
```

`skill` 为 −1 时 `skill_level` 须为 0，否则须为正。没有模组时省略末两项。`character` 是使用中的形态：BattleCharacterData 的 tmplId（+20），为空时取 id（+10）；医疗形态的阿米娅是 `char_1037_amiya3`，不是 `char_002_amiya`。她的行（`char_patch_table`）、技能和模组都按形态查，战斗中各形态共用 id，`deploy` 和 `log` 写的是 id。`favor` 是信赖的战斗阶段 favorBattlePhase（BattleCharacterData +4C），不是信赖点数。`stamp` 是 f32 的位型；`op` 为 0 部署、1 撤退、2 技能；方向依次为上右下左；行从下向上计。战斗种子不是 Map 种子。

### 行和采样点

每帧先写 `F <帧号>`，帧号严格递增；其后每行为 `<阶段> <类型> <字段…>`，按执行次序，不重排。阶段是正在执行的 `Phase` 的序号加一（1–9），`on_tick` 外写 `-`。除 `state` 和 `card` 外，控制器的状态不是 NONE 时才写。

- *值。* 整数为十进制，定点数写 raw。`f` 是 f32 的位型（8 位小写十六进制），`d` 是 f64 的位型（16 位），`b` 为 0 或 1，`slots` 是 38 个属性的 raw。`C` 是以逗号分隔的八项计数：波次名单、最终名单、阻塞、已出怪、已放波次、已完成、击杀、有效漏怪。状态、原因和类型写原生枚举的值，例如 [EnemyState](../src/entity/enemy.rs)、`unit.rs` 的干员状态、[TargetType 和 CancelReason](../src/engine/modifier.rs)。
- *编号。* 第一条 `state 0 1` 时的两个计数器是零点，对象和增益的编号都减去各自的零点，0 表示没有。卡片编号不换算。模拟器在战斗结束后由 `trace::relative` 做同样的换算；不为 0 又不大于零点的编号，两边都当场停止。
- *入口和返回。* “入口”的行在这次调用所做的一切之前，“返回”的行在之后。所以返回处的行排在内层调用的行后面，内层的 `hp` 可以从没有行写过的值开始（94-p56c 第 3 局 F1480）。本帧结束的单位，手上的增益可以比它的行所说的少。

| 类型和字段 | 采样点 |
|---|---|
| `state` from to objects buffs | set_state 26CCE4C 入口，from ≠ to。两个计数已减零点，所以第一行是 `state 0 1 0 0` |
| `start` cost cost_max cost_min limit life | StartGame 26D2CF8 入口的实际值 |
| `card` card from to period finishes | Card.set_state 278C338 入口，from ≠ to |
| `cost_mod` uid delta | ModifyCost 26D45A8 入口，不论随后是否改变费用 |
| `cost_max` side value、`cost_min` side value | SetMaxCost 2732DE8、SetMinCost 27331A4 返回，只在存的值改变时 |
| `life_temp` side value | SetTempLifePoint 26CDFF4 返回，只在改变时；side 为 0 时写本方 |
| `allocate` uid class | RegisterBObject 26D9EA0 入口 |
| `deploy` uid card character x:f y:f direction | _BuildAtInternal 2B5ED40 入口。character 是 BattleCharacterData.id，不分形态 |
| `init` uid slots | Entity.Init 27BCA6C 返回 |
| `panel` uid hp slots | Entity.OnBorn 27BFD78 入口 |
| `unit_state` uid from to | OnStateChanged 462C8E0 入口。停机为 OnTerminate 462CA58 入口，曾有状态时才写，to 为 −1 |
| `char_recycle` uid、`recycle` uid | Character.OnRecycle 2B686B0、Enemy.OnRecycle 2B8D364 入口 |
| `wave` completed state | _DealWave 的 MoveNext 2A3AEA8 入口。state 为 0 是一波开始；放行清名单时为 3（刚才的等待有 `maxTimeWaitingForNextWave` 时限）或 4（没有时限） |
| `fragment` completed index | 同一函数返回 true、下一状态为 2 |
| `action` completed index action_type | ExecuteActionQueue 的 MoveNext 2A39768 返回 true、下一状态为 2 |
| `foot` uid x:f y:f | MoveController.OnStart 29D3A34 返回，只限敌人 |
| `create` uid key extra:b route x:f y:f | CreateEnemy 26DDA00 返回 |
| `spawn` C | _DoSpawn 的 MoveNext 2A3C808 返回 true |
| `ledger` C | _OnEnemyRecycled 2A36DDC 返回 |
| `modify` uid source target_type damage_type amount real applied:b reason | ApplyModifier 27A9F3C 返回，每次调用都写。uid 是目标 |
| `hp`、`sp`、`es` uid before after | SetHpInternal 27BD378、DoSetSpInternal 27BDD18、SetEsInternal 27B2E28 返回，只在改变时 |
| `ep` uid element before after | SetEpInternal 27BDFF4 返回，只在改变时 |
| `hp_zero` uid no_source:b skip_reborn:b | Unit.OnHpZero 2BD05B0 入口 |
| `cast` uid class target cooldown | StartCastingInternal 268C370 入口。target 是这次施放的输入目标，没有则为 0；能力组总是没有 |
| `effect` uid class target | AbilityStandard.OnCastOnTarget 2691904 入口 |
| `cast_end` uid class reason before after | FinishIfNot 268B800 返回 true |
| `anim_event` uid class | _OnReceiveEvent 306E964 入口 |
| `buff_new` uid buff source key | Buff.Reset 273F160 返回 |
| `buff_on` uid buff | NewBuff 274D45C 返回。没有留下增益时 buff 为 0 |
| `buff_off` uid buff | MarkFinish 274199C 入口，尚未结束，也不在结束前的动作中。uid 是 `buff_new` 写的单位，它离场之后也一样。失效的动作又结束自己的增益有两行（2741AA4 早于 2741AAC，如 `enemy_duspfr_flame[cd]`） |
| `node` depth index source class result:b changes | ActionUtil.RunActions 3377290 中每个节点的 Execute（3377500）返回，见下 |
| `draw` index value:d、`dice` prob:f hit:b、`range` lo hi result | Sample 9816734、Dice 3B38E30、Next 98168D4 返回，只限 `randomImp`。index 是抽取之后的 `inext`，1–55 循环 |
| `launch` uid source launch_type key | Projectile._InitInline 29E4678 入口 |
| `fly` uid x:f y:f reached:b time | Projectile.OnTick 29E6F8C 返回，未停止、编号未变 |
| `proj_stop` uid reached:b time | StopMe 29E22F4 入口，尚未停止 |
| `proj_reached` uid、`proj_recycle` uid | DealProjectileReached 29EC590、OnRecycle 29E3AB8 入口 |
| `impact` uid target force:b result:b | DealHitTarget 29E23A8 返回，uid 取入口的，已回收为 0 |
| `search` uid force:b | SearchBlockee 2BB13B8 返回，强制或到期 |
| `block`、`unblock` uid enemy volume count | AddBlockee 2BB1FD4、RemoveBlockee 2BB2630 每次返回。count 没有增加就是没有加上 |
| `unblock_all` uid enemies | ClearAllBlockees 2BB2ACC 入口，名单非空 |
| `touch`、`untouch` uid class index target | 见下 |
| `touch_clear` uid class index | 两个处理器的 Clear 30723AC、3073264 入口，表中还有目标 |

**动作节点。** `depth` 是外面还有几层正在执行的节点，`index` 是在自己列表中的位置，`source` 是 SourceType。`changes` 是执行前后黑板的差别：先是去掉的 `-键=值`，再是放上的 `+键=值`，用逗号隔开，没有差别或没有黑板时为 `-`；数值是 `f`，字符串带双引号，编码同官方日志，逗号写成 `%002C`。内层节点的行在外层之前。`class` 不比较：模拟器写自己的类型名，一个类型可以对应多个原版类。节点不同时，`expected` 和 `actual` 是整行。没有经过 RunActions 的不在其中：被条件挡下的节点、由另一个节点直接求值的条件，以及能力、索敌和地块。节点执行过，不等于它的每个分支都执行过。

**接触。** 每个被接受的碰撞体对一行，uid 是所有者。光环在 OnTargetEnter（3072430、307330C）和 OnTargetExit（30724D4、30733B0）的入口写，离开只在目标仍在表中时写，目标取表中缓存的 uid。投射物在排队时写（26D8DF4），进入的回调是 2EAC150、2EADA88、2EA3AD8，离开的是 2EAC3CC、2EADC7C、2EA3CF4；所有者的 uid 已为 0 时不写。光环的 `index` 是这个单位此前装上过几个光环（DoAttach 3070028，从 0 起，再次装上得到新的号），投射物的是监听器在 `m_behaviours`（+150）中的位置。投射物碰到边界而停止时，`proj_stop` 之前有一行 target 为 0 的 `touch`。`touch_clear` 可以在所有者的 `recycle` 之后。

**跟随单位的投射物。** `fly` 的 x、y 是客户端中该单位挂点的位置。敌人处于状态 14（LEVITATE）时，客户端按 Unity 的帧和随机数抖动这个挂点，x、y 各至多 0.02（2B97044），所以同一局的两次录像中这两个字段可以不同，`reached` 和 `time` 不会。比较没有为此豁免。

**官方日志。** `log` type、来源、目标、delta:f after:f extra extra2，在 _AppendLog（27DBCEC）入口写。来源和目标各五个字段：kind key uid side layer。kind 为 0 空、1 干员、2 敌人、3 地块、4 增益；1、2 的 uid 是单位的编号（原值是卡片号和出怪序号），3 的是 行×100＋列，4 的总是 0。`key` 和 `extra` 中 `-` 是空值，`%` 是空字符串，`%002D` 是内容为 `-` 的字符串，21–7E 之外的 UTF-16 单元和 `%` 写成 `%XXXX`。

| 类型 | 内容 | 比较 |
|---|---|---|
| 1、3 | 胜负（extra 为 GameResult），单位离场（extra 为 FinishReason） | 是 |
| 9、17、18 | 费用：默认、甲、乙方。来源总是空的 | 是 |
| 10–12，13、20、21 | 生命，部署上限，各按默认、甲、乙方 | 是 |
| 0、2、4–8、14、16、19 | 开局、出场、增益、技能、HP、SP、复活点、操作、元素 | 否。`parse_record` 核对语法后丢弃，模拟器不写 |

类型 15 只写成 `snap`；它或未知的类型出现在 `log` 中是语法错误。

**帧末。** 每次 `on_tick` 之后，阶段 `-`。先按 `UnitManager.allUnits` 的次序逐个单位写前三类，最后一行是 `snap`；移除一个单位时最后一个补到它的位置，改变阵营是移除后加到末尾。尚未出场的单位也有 `unit_end`，可以早于它的 `panel`。

| 类型和字段 | 内容 |
|---|---|
| `unit_end` uid hp max_hp atk def res aspd sp es ep buffs state x:f y:f cursor vx:f vy:f | Unit.PopulateSnapshotToHashBuilder 2BD09C4 返回。`ep` 是五种元素的值，没有则为 `-`；没有状态机时 state 为 −1；不是敌人时 cursor 为 −1、速度为 0 |
| `aura_end` uid class index uid:count,… | 每个有目标的光环，按 index；目标按编号，包括已死亡的 |
| `block_end` uid volume enemies | 阻挡名单非空时，按名单次序 |
| `snap` hash life cost limit finished killed rest | TakeSnapshotAsHashCode 26E4958 的官方快照。rest 为六项：波次名单、最终名单、阻塞、已出怪、已放波次、有效漏怪。hash 不比较，模拟器写 `-` |

**只写完整的一局。** 只在帧末写文件，条件是：状态为 FINISHED，本局唯一的 `log 1` 就在这一帧，`state 0 1` 和 `start` 各一条，没有未返回的调用，每帧恰有一个 `snap`，`unit_end` 与 `allUnits` 一样多，帧号连续，没有钩子出错。所以终局帧总是全帧，包括阶段 9 和帧末。PLAYING 时 `on_tick` 之外只有帧末的行和 StartGame 之内的行：关卡在 `ON_GAME_START` 产生的对象（如 2836DD4）在 `F 0`，阶段 `-`，排在 `state 1 2` 之后。异常、超时或取消的局没有文件。

### 比较和首差

`stage_sim` 通过 `Header::open` 只读作战输入，独立推进到结算、拒绝操作或安全帧上限。`trace_diff` 比较已保存的两份完整录像，不运行模拟器。`Trace::open` 要求文件是上述完整的一局，`Trace::parse` 也接受片段。`trace::compare` 按次序逐行比较，返回首个 `Difference`：从 1 起的序号、帧、阶段、类型、uid（该类型有时）、字段、expected 和 actual。同一位置先比帧，再比阶段、类型和各字段。字段名就是 `events!` 中的名称，向量加 `.x`、`.y`（如 `position.x`，`foot` 为 `offset.x`），计数加 `counts.`，`slots` 给出槽的下标。只有一侧有行时 `field=record`，另一侧为 `absent`。其后列出每个单位自己的首差，因为少一行会使后面全部错位。

除 `snap` 的 hash、`node` 的 class 和上表丢弃的 `log` 类型外，没有不比较的行，也没有豁免。模拟器不写的 `cost_min`（没有途径改变最低费用）是普通的差异。同一步内的接触也逐行比较，见「接触的派发次序」。

### 参考和回归

日常回归用 `cargo test --locked --offline --test stage_cases stage_replay::` 检查 `tests/references/`。更换参考时同步更新份数、敌人键计数和 `tests/baseline/references.txt`。仓库外的 `../battle-recordings/batch-NNNN/` 用 [README 的两条命令](../README.md#离线验证)分别模拟和比较。两步均并行处理各局，逐局报告错误。详见[独立模拟与录像比较](STANDALONE_TRACE.md)。

[tests/stage_cases/stage_route.rs](../tests/stage_cases/stage_route.rs) 另核对 14 个关卡的路线表数，每张表在地图每格都有节点。

**数据更新可能使回归失败。** `data` 是外部仓库，链接不锁定提交。遇到以下情况先核对 `e21283f9`，新增成员要明确分类，不能用模拟结果重写期望。

| 变化 | 报告位置 |
|---|---|
| 参考关卡读取的内容改变了战局 | 该局回放测试报首个差异。 |
| 打开的对象增加未分类成员 | `Shape` 指出成员路径；无值的 EnemyData 扩展按前述例外处理。 |
| 重新导出的 `prefab_data/` 改变回放所用预制体的有效值并影响记录 | 该局回放测试报首个差异。若 SPAWN 缺记录或不再准入，该局先报加载失败；基线中不再准入的键由 [tests/stage_cases/keys.rs](../tests/stage_cases/keys.rs) 逐个报出。 |
