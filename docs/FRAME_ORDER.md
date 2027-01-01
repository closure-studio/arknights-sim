# 一场战斗的一帧怎样执行

**模拟器以 ArkHook Manual（`tickMode = 'manual'`）为回放校准和验收基准。** Manual 在原生确定性路径上修改了实体固定事件和弹道随机源。跨驱动对照显示，这些运行条件下的战斗结果可能不同。

`../ArkHook/src/features/battle/game.ts:90–91` 同时启用 `isDeterministic` 和 `allowManualTick`。`session.ts:62–77` 中 FastLoad 固定使用 Manual，StandardLoad 可选 Manual 或 FixedUpdate。筛选样本时按驱动方式区分。Go 接口不选择驱动。所查 ArkHook `task-server/index.ts:35` 调用 `tryStartFastLoad`。

**已注册且符合条件的战斗对象按 `instanceUid` 从小到大，各自执行一次主更新。帧末重新筛选，再按同样的顺序执行晚更新。** 阵营用于目标筛选。对象更新顺序、索敌优先级、伤害生效时间是三个独立问题。

例如场上有 UID 41 的敌人、42 的干员、43 的中立生物和 44 的弹道，均符合条件。主更新依次调用 41、42、43、44。42 可以观察到 41 刚更新的位置。若 42 的操作立即改变了 43 的状态，43 轮到时能看到变化。若操作发射弹道或登记了延迟事件，生效时间取决于对应回调。这个例子从 SO 推演，现有回放没有逐对象调用记录。

## Manual 的驱动与时钟

| 运行条件 | 第 7 步协程 | Entity 固定事件 | Ptr 固定事件 |
|---|---|---|---|
| ArkHook Manual | 推进 | 立即回调 | 入队 |
| 原生确定性路径 | 推进 | 入队 | 入队 |
| 原生非确定性路径 | 跳过 | 立即回调 | 立即回调 |

协程和原生事件分支检查 `isDeterministic`（`26D9750–26D9754`、`26D8D48–26D8DEC`、`26D8EA8–26D8F0C`）。确定性初始化会关闭物理自动模拟（`26EE7B4–26EE7D8`），第 6 步实际检查 `Physics2DAutoSimulation`。默认模式允许手动推进时，Unity 的 `DefaultGameMode.Tick` 直接返回（`2D8B270–2D8B284`）。若未获许可，`ManualFrameTick` 静默返回（`26D90EC`），帧泵调用次数可能与逻辑帧计数不同。

PRTS 所述 30 FPS 是名义帧率。默认步长来自 `Time.fixedDeltaTime`，经 float32 转成 `GlobalConsts.FIXED_DELTA_TIME_FP`（`99DD50C–99DD53C`、`99EDD4C`），再由 `ResetAll` 写入战斗时钟（`26D0D58–26D0D64`）。步进模式可改写步长，`RestoreDeltaTimeScale` 可恢复默认值（`26E46A0`、`26E45F4–26E4610`）。12 局样本的步长为 0.03333330154418945 秒，FP 原始值为 143165440。累计 30 帧约为 0.99999905 秒，直接比较整数秒与预先换算等待帧数可能产生一帧差异。

12 局 `StartGame` 均记录初值 0。`OnTick` 先加一（`26D9368–26D9370`），因此首次更新时帧号为 1。

`OnTick` 分别累计定点和浮点时间（`26D93A4–26D93D0`）。回放输入按定点时间比较（`270B904–270B948`），ArkHook 通过 `game.ts:156` 上报逐帧按 float32 累加的 `s_fixedPlayTimeFloat`，Go 端在 `../ArkHost/arkhook/model.go:30` 接收。7447 帧时两者相差约 0.0241 秒，约 0.72 帧。对齐回放优先用 `s_fixedFrameCnt`。

## 一帧的主路径

下表对应 ARM64 `BattleController.OnTick`（RVA `0x26D921C`），列出未被热更新替换时的调用顺序。地址是调用点或指令范围。分支可能跳过某些阶段。

| 顺序 | 处理 | 证据 RVA |
|---|---|---|
| 1 | `s_fixedFrameCnt` 加一，取定点和浮点步长，清零本帧部署计数，累计两种战斗时间。模式可把本帧时间另记入 `s_fixedPlayTimeIgnored`。推进战斗补间。 | `26D9368–26D9468` |
| 2 | 按 `m_sortedActivePlayers` 逐玩家 `UpdateCost`，统一 `_UpdateGameInfo`，再逐玩家更新 `Deck`。 | `26D946C–26D9570` |
| 3 | `ObjectManager.OnFixedUpdate` 建主更新名单，逐个调用 `OnTick`。 | `26D9588` |
| 4 | 存在 UI 控制器时更新 UI，随后更新地图、动作执行器、关卡脚本事件管理器和客户端检查器。 | `26D9598–26D9610` |
| 5 | `_UpdatePlayerOrReplayInput` 检查 `isAutoReplayOn`。开启时执行回放 `Tick(fixedPlayTime)`，否则执行操作队列 `Drain`。随后处理延迟回收的 Buff 容器。 | `26D9618–26D9620`，`26EADA8–26EADF8` |
| 6 | 关闭物理自动模拟时执行 `Physics2D.Simulate`，随后遍历 `m_physicObjects`，调用 `IPhysicObject.OnAfterPhysicSimulate`（包括 `UnbalanceState`）。两条分支都会更新对话控制器。 | `26D9628–26D973C` |
| 7 | Manual 启用 `isDeterministic`，因此进入 `CoroutineSimulator.SimulateTick`，复制待运行协程名单，再逐个恢复。波次、出怪、固定事件回调、回收、胜负轮询都可能在这里推进，具体顺序取决于本次快照。 | `26D9750–26D9764`，`26FA9E0–26FAA6C` |
| 8 | 遍历 `m_globalBuffs` 调用全局 Buff，再执行 `GlobalEnvSystemController.Tick`。 | `26D9768–26D97D8` |
| 9 | `ObjectManager.OnLateFixedUpdate` 重建名单，逐个调用 `OnLateTick`，最后 `FlushPose`。 | `26D97F0–26D9810` |

第 6 步的 `m_physicObjects` 和第 8 步的 `m_globalBuffs` 在循环中重新读取长度（`26D9668`、`26D9774`），追加项可能在本轮被访问。删除当前项并使后续元素前移时，可能跳过移入当前下标的对象。

第 3、7、9 步各自使用快照。第 7 步的单个协程可在同一帧推进多层。遇到子迭代器后可当次压栈并推进。子协程结束后能否当次继续父协程受 `firstTouch` 分支影响（`26FAC28–26FAD0C`，SO 静态分析）。

**入口与输入要分开看。** `ManualFrameTick` 检查模式许可，记录 `additionalFrame`。若提供 `FrameData`，先写入操作队列，之后进入 `OnTick`（`26D90E8–26D9120`）。ArkHook `driver.ts:94–105` 使用空帧数据和 false，循环推进到结束。

第 5 步处理输入。`ReplayController.Tick` 先处理 `m_readyLogs`，`retryFailedLogs` 开启时失败操作可重新排队（`270B7F4–270B898`、`270B990–270BA7C`）。自动回放分支本次不调用 `Drain`。`ReplayController.Tick` 把日志时间转为 FP，与 `fixedPlayTime + m_playTimeCheckCorrection` 比较（`270B8D4–270B94C`）。修正量的来源待核实。预置单位、脚本或其他回调可以在别的时点创建对象。Unity 的 `FixedUpdate` 还经过播放、暂停和模式分派（`26EE268`），不能把一次渲染、一次帧泵批次和一次战斗逻辑帧等同。

## 谁进名单，谁先行动

- `BObject.OnAllocate` 递增静态计数器 `BObject.s_globalCounter`，把值写入 `instanceUid`，重置后请求注册（`273C220–273C254`）。控制器在 `state != 0` 时转给 `ObjectManager.Register`（`26D9F1C–26D9F40`）。`state == 0` 时未通过该入口注册，预置对象后续如何加入队列仍待确认。`BObject.Born` 先调用 `OnBorn`（槽位 32），返回后才写入 `borned`（`273BB8C–273BB9C`）。首次出生回调执行期间，出生标志尚未置位。回收时先请求注销，再清 UID（`273C2A4–273C2A8`）。因此应按本次分配的 UID 排序，不能从部署时刻、怪物编号或内存地址直接推算。
- `ObjectManager.m_objects` 是 `PriorityQueue<BObject>`。注册调用 `800DCF0`（`29D5FCC`）。新对象与已有对象从索引 0 起比较，结果大于 0 才继续扫描，否则在当前位置插入（`800DD20–800DF08`）。比较通过接口分派（`800DD9C–800DE1C`）。`BObject.CompareTo(BObject)` 在对方按 Unity 语义为空时返回 −1，否则比较偏移 `+0x18` 的 UID（`273B9FC–273BA24`）。这条比较路径没有读取 `priority`、阵营或仇恨。
- 干员 `Character` 和敌人 `Enemy` 经 `Unit → Entity → BObject` 进入同一队列。`Token` 继承 `Character`，`Trap` 继承 `Token`。`EnemyLikeNeutral` 继承 `Enemy`，此类只覆盖中立标识。`Projectile`、`PreviewCursor` 直接继承 `BObject`。弹道另有索引。是否参加本轮仍看注册与筛选。全局 Buff、玩家卡组、地图和协程有独立调用点。
- 两轮均先读取数量、清空缓存、正序扫描。`validAndBorned` 检查 `borned` 且 UID 非零（`273B964`），再排除 `playerSide` 属于 `inactivePlayers` 的对象。`PlayerSide` 和索敌阵营 `SideType` 是两个字段。随后正序遍历缓存引用，主更新虚调用位于 `29D6500`，晚更新位于 `29D6788`。两轮入口分别为 `29D62B0`、`29D6538`。按 `0x140 + 槽位 × 0x10` 推算，`OnTick`、`OnLateTick`、`OnBorn` 的虚表偏移 `0x2F0`、`0x300`、`0x340` 对应槽位 27、28、32。独立审查未重新解析元数据验证槽位，`Born` 自身的槽位 24 仍待核实。

| 帧内变化 | 该帧可见性 |
|---|---|
| 主名单建好后生成对象，且未复用名单里的实例 | 不会插入本轮。晚名单建立前已注册、已出生且通过筛选，才有机会参加本帧晚更新。首次常规主更新最早在下一帧。出生回调仍可能即时生效。 |
| 前面的对象使后面的对象死亡 | 主名单保存引用，分派前没有再次统一检查 HP、UID 或 `validAndBorned`。后续逻辑取决于对象自身状态，例如敌人可进入 `OnTickAfterDead`。从 `OnFinish` 到 `OnRecycle`，仍注册且通过筛选的对象可继续参加两轮更新。现有日志没有逐帧记录这些调用。 |
| 晚名单建立前注销 | 晚更新从当前队列重新取名单。若已注销且未重新注册，本轮不再包含该对象。 |
| 名单中的实例在轮到前被回收并复用 | 缓存引用仍可能指向同一实例，调用时 UID 已变。`Reset` 清除出生标志（`273BDE0–273BDE4`），届时是否已再次出生取决于 `Born` 时点。此路径待实测。 |

`rest-fast` 连续五局的首末敌人 UID 为 301–719、760–946、1016–1367、1454–1858、1907–2172。样本支持跨局接续，尚未穷尽计数器重置路径。校准以局内相对顺序为准。对照样本见 `rest-fast` 和 `r3a2-waves`。

## 单个对象轮到时做什么

下面只列普通实现中能定位的相对次序。状态检查、虚调用、技能和关卡脚本都会造成分支。

| 层级 | 主更新中可辨认的调用 |
|---|---|
| `Entity.OnTick` `27C3530` | 基类 → `StateMachine.Tick`（`27C35FC`）→ `BuffContainer.Tick` → 检查 `alive`（`27C3644`）。存活时才恢复 HP/EP、推进 SP/EP 控制器，并在有能力时更新缓存、遍历能力。首施放帧有跳过分支，遍历中检查宿主 UID 是否变化（`27C36F4–27C3738`）。 |
| `Unit.OnTick` `2BD0000` | 调用 `Entity.OnTick`，随后有显示相关处理。另有 `Unit.OnLateTick` `2BD0104`。 |
| `Character.OnTick` `2B68BAC` | `Unit.OnTick` 返回后检查 `alive`，不存活就返回（`2B68C74–2B68C80`）。随后按条件处理阻挡模式变化、清除阻挡或 `BlockManager.Tick`。技能对象有效时（`2B68EA4`），末尾可调用 `BasicSkill.Tick`（`2B68EC8`）。 |
| `Enemy.OnTick` `2B8D4C0` | 先调用 `Unit.OnTick`，再处理高度、阻挡、路线游标、出口判断和状态机相关逻辑。有死亡后分支。继续行动时可推进恐惧、吸引、移动、当前格更新及敌人技能。出口分支先检查 `CheckReached` 和 `_CheckEnemyCanExit`，满足条件时先向状态机传入 7（`2B8D734–2B8D74C`），再调用 `FinishMe(1)` 并返回（`2B8D718–2B8D790`），跳过后面的移动调用 `2B8D834`。 |
| `Projectile.OnTick` `29E6F8C` | 读取弹道时间倍率，累计自身时间，检查时间及关联对象，随后按弹道实现继续或停止。不能把发射帧直接当成命中帧。 |

## 固定事件何时派发

ArkHook 的帧泵位于 `../ArkHook/src/features/battle/driver.ts`，`../ArkHost/arkhook` 提供 Go 接口。Manual 在 `driver.ts:15–46` 将 `TrigOrQueueFixedEntityEvent` 替换为立即回调，并将弹道启动延迟的随机源切换到 `get_randomTrivial`。SO 中弹道初始化的原生随机源分支见 `29E4910–29E4954`。`TrigOrQueueFixedPtrEvent` 保留确定性入队路径（`26D8EE4`）。下文的批次和排序规则只适用于实际入队的事件。[PRTS 弹道](https://prts.wiki/w/弹道) 说明碰撞、时间或距离可以触发效果，未给出队列派发时点。

### 第 6 步的碰撞与第 7 步的派发

SO 扫描发现 `TrigOrQueueFixedPtrEvent` 有 10 个直接调用点，`TrigOrQueueFixedEntityEvent` 有 8 个。各含一个 xLua 包装入口（`0x2851E34`、`0x2851B10`），所以不能断言所有固定事件都来自物理回调。其余已定位的调用链涉及以下入口。

| 入口 | 代表调用点 RVA | Manual 处理方式 |
|---|---|---|
| Ptr | `HitBehaviour` `2EAC850`、`2EACA70`，激光 `2EAE034`、`2EAE22C`，多段命中 `2EAF770` | 进入确定性队列 |
| Entity | 光环目标进入和离开 `30724BC`、`3072560`，碰撞 `2BA716C`、`2BB4AB4`、`2BB4B34` | ArkHook 立即调用回调 |

**条件推断。** 如果 Unity 在第 6 步 `Physics2D.Simulate` 内同步派发碰撞消息，Manual 的 Entity 回调就可在第 6 步生效。此时创建的 Ptr 批次若进入第 7 步协程快照，可在同帧全局 Buff 和晚更新前派发。`InvokeNextFixedFrameGlobal` 的名字不足以判定一定等到下一帧。需同时记录 `Simulate` 进入和退出、碰撞回调、`SimulateTick` 以及 `_DealPendingActions`，才能验证实际相位。

### 批次与排序

**协程快照决定哪些批次有机会运行，批次开始派发时再确定处理多少条事件。** 以下时序来自 SO 静态分析。

1. 首条待处理事件通过 `InvokeNextFixedFrameGlobal` 安排协程，同批后续事件共用这次调度（`6E35BC8–6E35C0C`）。启动时同步执行第一次 `MoveNext`，先让出，恢复后才调用回调（`26FAF7C`、`784FB18–784FB88`）。
2. 第 7 步先复制协程名单。第 1–6 步新建的批次可在同帧第 7 步恢复。快照后新建的批次要等后续快照。若已有批次在快照内且尚未派发，第 7 步中新追加的事件仍可能在本帧执行。
3. `_DealPendingActions` 固定遍历数量，检查目标及回调后派发，结束时清空列表（`6E35D6C–6E35E8C`）。若回调向同一非空列表追加事件，新数量大于 1，不会重新调度（`6E35BC8–6E35BD0`）。本轮只处理原先计数内的事件。若列表未被替换且按常规路径清空，追加的事件也会被丢弃（`6E35E4C–6E35E8C`）。这是静态推断，仍需动态验证。

同批有至少两条事件时才排序（`6E35CB4–6E35D34`）。`ObjectPtr` 取当前 UID，失效时返回 0，派发时若 `Lock` 失败则跳过（`7F99594–7F99608`、`6E35DE4–6E35DE8`）。排序按以下键依次比较，前一项相等时才看下一项（`6E35EAC–6E35F28`、`7F99A08–7F99A7C`）。

| 顺序 | 排序键 | 方向 |
|---|---|---|
| 1 | 目标 `ObjectPtr` 的 UID | 升序 |
| 2 | `secondaryCompUid` | 升序 |
| 3 | `thirdCompareWeight` | 降序（`6E35F04` 对比较结果取负） |
| 4 | `seqNum` | 升序 |

## 三方证据和适用范围

SO 为 `../dump/libil2cpp.so`，SHA-256 `57bac22255056069fb67279d04bc59cd4bce8223f08699f59f8bdf02a238c671`。`../dump/cs/il2cpp.cs` 中的方法地址减 `0xE29E40E15000` 得本表 RVA。通过 `ManualFrameTick → OnTick → ObjectManager` 等多处直接分支核对映射。根据 `../dump/dump-session.jsonl` 和 `../.agent-tools/sim/probe/r3a-report.md`，进程内存映像与动态样本的安装版均标为 2.8.01（220）。`StartGame.offsets` 中的 UID、波次名单、最终名单、回收延迟字段偏移与静态布局一致。仅凭 JSONL 和 summary 无法独立确认动态样本版本。两者文件哈希不同，未逐字节比对代码段。旧版 2.7.81 的 RVA 需单独核对。

独立审查（`claude-opus-5-5`，`high`）仅采用 SO 和 ArkHook 证据，用 Capstone 复核了 ARM64 主路径、对象队列和事件排序，并重新统计了下列 12 局回放。泛型共享函数的身份由调用方及指令行为推断，未覆盖 xLua 热更新。PRTS 的部署费用和弹道页注明参考客户端 2.7.91，作战机制的部分章节按 2.8.01 维护。

| 问题 | SO | ArkHook | PRTS |
|---|---|---|---|
| 一帧多久 | 定点步长及其浮点转换 `26CF6E4`、`26CF7F0–26CF814` | 1-7 记录 `0.03333330154418945` 秒 | [作战机制](https://prts.wiki/w/作战机制) 说明时钟按 30 FPS 计算，操作按帧记录 |
| 谁先行动 | 分配 UID、升序插入、两轮筛选 | 12 局的敌人创建 UID 均严格递增，581 对相邻创建中 335 对有间隔。未记录跨类型调用次序 | [作战机制](https://prts.wiki/w/作战机制) 在索敌平局规则中说明同帧出现仍分先后，未给出更新排序键。[选择器](https://prts.wiki/w/选择器) 解释我方、敌方、中立及仇恨过滤，仅用于目标选择 |
| 费用与部署 | 回费在对象主更新及输入处理前 | 帧泵调用客户端逻辑，未记录回费和部署的帧内先后 | [部署费用](https://prts.wiki/w/部署费用) 说明初始费用、自然回复间隔和修正，未规定回调位置 |
| 事件与结算 | 物理后推进确定性协程，随后处理全局 Buff | 见下方原始日志统计。manual 对部分事件作了替换 | [事件](https://prts.wiki/w/事件) 的全局事件顺序仍待补充，已有伤害时点只覆盖单次伤害内部 |

**证据边界。** 现有回放区分了协程入口前后的结束时点，未直接记录固定事件入队、派发和命中之间的对应关系。仅凭回收间隔无法判断是哪种事件导致了结束。

### 重新统计已有 Android 2.8.01 回放

取 `../.agent-tools/sim/probe/raw/` 下 `first-fast`、`rest-fast`、`r3a2-initial`、`r3a2-waves`、`r3a2-exit` 的 12 个 JSONL，排除重复运行和 `first-standard` 中由 `FixedUpdate` 驱动的样本。`../.agent-tools/sim/probe/src/finish-probe.ts:148–152` 在进入 `SimulateTick` 时记录 `snapshot`。同帧的 `frame == snapshot` 表示已进入过协程阶段，不能仅凭相等就断定事件发生在协程函数内部。探针在 `CreateEnemy` 返回时、`OnFinish` 和 `OnRecycle` 进入时记录事件（第 294–320 行）。按每局内的 `id` 配对。

| 观测 | 数量 | 含义 |
|---|---:|---|
| `CreateEnemy` 时 `frame == snapshot` | 593/593 | 记录创建结果时当帧已进入协程阶段，主更新已结束。其中 242 条有 `source` 关联到 `_DoSpawn.MoveNext` |
| `OnFinish` 时 `frame - snapshot == 1` | 410 | 全部在 T+29 回收 |
| `OnFinish` 时 `frame == snapshot` | 183 | 全部在 T+30 回收 |
| `FinishGame` 比最后一次敌人回收晚一帧 | 12/12 | 1-7 第 3991 帧先轮询再回收，第 3992 帧再次轮询并结束 |
| 最后一次回收位于 T+29 / T+30 | 8 局 / 4 局 | T 为对应敌人的 `OnFinish` 帧 |

### 同一回放在两种驱动下的差异

同一任务 `main_01-07` 的 `first-fast` 与 `first-standard` 各有 41 条 `CreateEnemy`。所有创建帧和敌人类型一一对应。两局的 UID 从第 585 帧开始分叉，跨局按 UID 配对会错位。 `first-standard` 的 `isDeterministic=false`，`snapshot` 始终为 −1。该记录仅用于对照。

| 指标 | FastLoad / Manual | StandardLoad / FixedUpdate |
|---|---:|---:|
| 最后一次 OnFinish | 3962 | 3911 |
| 最后一次 OnRecycle | 3991 | 3941 |
| FinishGame | 3992 | 4012 |

**按敌人配对时，34/41 个敌人的结束帧不同。** 每局内先按 `id` 把 `OnFinish` 关联到 `CreateEnemy`，跨局再用本例中唯一的 `(创建帧, key)` 配对。FixedUpdate 减 Manual 为 −74 至 +207 帧。第 1624 帧创建的 `enemy_1002_nsabr` 分别在第 1815、2022 帧结束。若按第几个结束事件直接比较，36/41 个位置不同，范围为 −74 至 +112 帧。两局的结束次序发生了变化。其他关卡需先验证配对键是否唯一。

这一对样本同时改变了加载与驱动条件，不能把差异归因于单项设置，也无法据此确定哪种更接近未修改的客户端。

### 结束、离场与回收

12 局均为 FastLoad/manual，`StartGame` 记录的 `isDeterministic` 均为 true。593 次 `OnFinish` 中有 588 次记录到 `OnHpZero`，另 5 次为无害离场。表中 T 是 `OnFinish` 所在帧。回收偏移只覆盖这批默认模式、开启对象池和回收门控的样本。详细等待条件见[多波结算与剿灭胜负](BATTLE_FINISH.md)。

593 条对应的敌人移除记录中，`_OnUnitDestroyed` 只减少波次名单，`_OnEnemyRecycled` 只减少最终名单。另有 56 条 `_OnUnitDestroyed` 未改变这两份名单。

`act55side_05` 第 242 帧 `snapshot=241`，依次记录 `ExitAnimation → FinishMe(1) → OnFinish(1) → _OnUnitDestroyed`。5 次离场均无 `SetLifePoint`，不能据此推断有害漏怪的扣生命帧。

## 当前模拟器的差异与待验证项

1. `src/simulation/battle.rs:64–162` 先回费、部署、出怪，再统一移动和判漏，最后统一攻击。新干员 `ready = frame`，新敌人也立即可选。这允许刚部署的干员在同帧攻击刚刷出的怪。主更新、输入处理和协程推进应独立建模，保留即时出生效果。
2. `src/combat/attack.rs:10–31` 按塔列表遍历并选取范围内首个敌人，致死即删除。需要分别验证对象 UID、选择器排序和命中事件。最小回归场景是交换一敌一干员的分配顺序，让敌人在该帧跨过攻击范围边界，再观察索敌位置。
3. `src/simulation/scheduler.rs:148–175` 在结束时移除波次成员，用 T+30 的统一可见时间近似最终名单清空。波次放行取决于 `_OnUnitDestroyed` 和波次轮询的先后。回收延迟只影响最终名单，`_OnEnemyRecycled` 后还要等最终轮询。若最后一个阻塞成员在 T+30 回收且当帧轮询已经结束，最早 T+31 才能观察到名单清空。`act46side_06`、`act55side_06`、`pro_b_1`、`pro_a_1` 的最后一次 `OnFinish` 到 `FinishGame` 都间隔 31 帧，其余八局为 30 帧。若结束帧和其他门控与客户端相同，统一加 30 帧会让前四局早一帧判胜。该推算尚未经 Rust 端到端复跑。
4. `src/simulation/battle.rs:130–137` 在 `age >= track.len() - 1` 时处理离场。原生出口检查早于本次移动调用，需对齐轨迹末点、`ReachExit` 和扣生命帧。已有无害离场样本不足以证明模拟器提前一帧扣生命。

逐对象验证还缺同一帧同时记录主更新、晚更新、UID、出生、注销和回调类型的轨迹。优先覆盖混合阵营、当帧部署与出怪、弹道命中、对象池复用。当前资料不足以确定所有特殊模式、热更新或动画事件的完整顺序。
