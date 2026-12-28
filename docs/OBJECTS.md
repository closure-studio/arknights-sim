# 战斗对象调度

Android **2.8.01**（220）实测，主更新和晚更新各按 UID 升序建立一次快照。**快照固定的是实例引用和调用顺序，不是对象状态。** 主更新中出生的对象可以参加同帧晚更新；已在主更新名单里、轮到前被回收的实例，仍会以当前 UID 0 收到调用。

## 构建与方法

Android ARM64，Unity 2021.3.39f1，Frida 17.23.3，ArkHook `921fb54`。安装包中 `libil2cpp.so` 的 SHA-256 为 `5fc9093352c4d1aa83c8183a374360cdad7a38270ec4ab8455e4abbf72789c34`，内存 dump 的 SHA-256 为 `57bac22255056069fb67279d04bc59cd4bce8223f08699f59f8bdf02a238c671`。仅核对了相关代码位置。

静态分析用 `dis.py` 反汇编 ARM64 指令，结合 dummy DLL `Assembly-CSharp.dll` 的 `Slot` 属性核对虚表。运行时在登录前挂钩，同一进程用 FastLoad/manual 连跑 4 局。各局 `StartGame`、首次进入 `OnTick` 和 `FinishGame` 时 `isDeterministic` 均为 `true`。

探针在每轮首次虚调用前比对登记表与快照，空轮在返回时采样。逐次核对接收实例、当前 UID、`borned` 和虚调用目标，并在注册、注销及整轮返回时复查快照。

按 `FRAME_ORDER.md`「Manual 的驱动与时钟」，模拟器仍以 ArkHook Manual（`tickMode = 'manual'`）为回放校准和验收基准。所有 FastLoad/manual 记录（含仓库中的回放样本）均由该驱动采集。`ArkHook/src/features/battle/game.ts:86–91` 在默认游戏模式元数据上启用 `isDeterministic` 和 `allowManualTick`。手动战斗期间，同目录的 `driver.ts:14–47` 将 `BattleController.TrigOrQueueFixedEntityEvent` 改为立即回调，并包装 `Projectile._InitOuterAdjustableSettings`，使 `get_randomImp` 在计算弹道启动延迟时返回 `randomTrivial`。

这些替换不改变对象管理器代码。独立审计中，ArkHook Manual 和 StandardLoad/FixedUpdate 的对象调度均能用 P1 无偏差回放。未经替换的原生确定性路径尚未实测，P2 处理事件入队和协程恢复时须区分这些路径。

## 原生机制与实测

| 机制 | 静态依据（RVA） | 本批实测 |
|---|---|---|
| 开局前注册 | `0x26D1C48` 先切到状态 1，`0x26D1C54` 再加载预置对象。`RegisterBObject`（`0x26D9EA0`）仅在状态非零时转发。 | 状态 1 的 15 个预置对象均为 `Trap` 或 `MapDependentTrap`，开局前已注册并出生，第 1 帧两轮都在。状态 0 的 120 次预加载消耗 UID，均未注册、未出生，开局前已回收。 |
| UID 分配 | `OnAllocate`（`0x273C1C8`）先递增 32 位静态计数器并写入 UID，再 `Reset`、请求注册。回绕不跳过 0。 | 同一进程连续分配 1–257、258–633、634–965、966–1255，跨局未见重置。 |
| 跨类型顺序 | `PriorityQueue.Add`（`0x800DCF0`）按 `BObject.CompareTo`（`0x273B9A0`）比较无符号 UID，所有类型共用一张登记表，同值插在已有项之前。 | 39,896 轮快照均严格升序，未见同值。1,048 轮同时包含 `Character`、`Token`、`Enemy` 和 `SimpleProjectile`。 |
| 虚表与出生 | `Born` 为槽 24，基类实现（`0x273BB64`）调用槽 32 `OnBorn`，返回后才置 `borned`。槽 27 `OnTick`、槽 28 `OnLateTick` 的调用点分别为 `0x29D6500`、`0x29D6788`。 | 1,134 次基类 `Born` 调用中，`borned` 在 `OnBorn` 入口均为假，在 `Born` 返回时均为真。主、晚更新目标偏差 0 次。槽 24 由运行时虚表核对，未追踪全部调用方。 |
| 快照筛选 | 两轮均检查 `borned` 且 UID 非零（`0x273B964`），再排除 `playerSide` 属于 `inactivePlayers` 的对象（`0x29D63F4`、`0x29D667C`）。不检查 HP 或 `alive`。 | 39,896 轮名单均吻合，但建表时被筛掉的条目为 0，未逐项实测排除分支。 |
| 不活跃玩家 | 集合归控制器所有。直接调用中仅发现 AutoChess 在 `0x2CBAE98` 调用 `MarkPlayerActive(side, false)`。 | 主、晚更新共 39,896 轮，非空 0 次；日志不区分空集合与空引用。 |
| 本轮名单 | 建表时只读一次登记数（`0x29D6350`、`0x29D65D8`），派发前只读一次快照长度（`0x29D64A8`、`0x29D6730`）。逐项调用前不重查资格或 UID。 | 718 轮主更新中发生 53 次注册、837 次注销，均未改变本轮缓存的引用序列。 |
| 帧中创建 | `BattleController.OnTick` 在 `0x26D9588` 和 `0x26D97F0` 分别调用主、晚更新。主名单建好后新增的对象不插入本轮，此后每轮建表时仍须满足筛选条件。 | ArkHook Manual 的确定性路径上，在 `OnTick` 内（阶段 3、5、7）完成出生的 1,119 个对象均在同帧首次晚更新、下一帧首次主更新。UID 321 注册后未出生就回收，未入快照。 |
| 轮到前回收 | `0x29D6450` 缓存实例引用，`0x29D64D0` 按位置取回；回收清零 UID 不改缓存。 | `act46side_06` 第 3123 帧，8 枚 `SimpleProjectile` 在主更新轮到前被回收，仍在原位置收到调用，UID 均为 0、`borned` 均为真。晚更新已无这 8 个实例。 |
| 结束、注销与回收 | 默认模式按结束原因选择立即或延迟回收（`0x2D8DF58`）。`OnRecycle` 先请求注销（`0x273C2A4`），再清零 UID（`0x273C2A8`），不清 `borned`。 | `Entity.OnFinish` 到注销相隔 29 或 30 帧（`Enemy`）、35 帧（`Trap`）、0 帧（`Token`），期间新建的轮次仍调用了这些对象 8,352 次。1,097 次注销均在 `OnRecycle` 内，注销返回时 UID 仍在，回收返回时才为 0。 |
| `ObjectPtr` 有效性 | 构造（`0x7F99164`）遇到空对象或 UID 0 时，在 `0x7F99278–0x7F99280` 写入 `{null, 0}` 后返回，不抛异常。`isValid`（`0x7F98F4C`）要求 Unity 对象非空、未销毁且当前 UID 与缓存一致。结束或单独注销不使引用失效。 | 观察到 1,053 次同地址分配新 UID；这是地址复用证据，未直接测量 `ObjectPtr.Lock`。独立审计的 21 局中有 41 次派发时接收实例的 UID 为 0，未直接测到用这些实例构造 `ObjectPtr`。 |

在原生默认路径（StandardLoad/FixedUpdate，`isDeterministic == false`）上，战斗协程作为 Unity 协程运行，在 `OnTick` 返回后恢复。独立审计的 5 局中，有 1,307 次对象分配发生在两帧之间且完成了注册。帧间出生的对象中，有 1,363 个在下一帧先收到首次主更新，再收到首次晚更新。同一回放在两条路径上的帧数也不同，例如 `main_14-10` 在 ArkHook Manual 下为 6,358 帧，在 StandardLoad/FixedUpdate 下为 6,893 帧。

## Rust 接口与 P1 取舍

- `src/engine/object.rs` 中，`InstanceId` 标识可复用的实例。`allocate(player_side, reuse, class)` 对应 `OnAllocate`，`class` 是登记的类名（如 `"BObject"`），写进 `allocate` 行：分配新 UID，重置出生标志并自动调用 `register_b_object` 按 UID 插入。`unregister_b_object` 只移除首个匹配项，不清 UID。`born(id, on_born)` 对应基类 `Born`，在回调返回后置位；`recycle` 对应 `OnRecycle`，先注销再清 UID。
- `ObjectPtr::new` 在实例当前 UID 为 0（已回收或分配时计数器回绕到 0）时返回空指针，否则保存实例和当前 UID。对空指针，以及实例回收或复用为不同 UID 后的旧引用，`lock` 返回 `None`，`instance_uid` 返回 0。调度快照直接保存 `InstanceId`，不通过 `ObjectPtr` 取对象。
- `src/engine/frame.rs` 中，`BattleController::on_tick` 先推进时钟，再同步发出 `TickEvent`。`TickEvent::Phase` 的 `ObjectFixedUpdate` 和 `ObjectLateFixedUpdate` 回调均在对应轮建表**之前**执行。建表后依次发出 `TickEvent::Tick(id)` 或 `TickEvent::LateTick(id)`。两轮共用缓存，回调不得重入 `on_tick`。要模拟帧间创建，在两次 `on_tick` 调用之间依次调用 `allocate` 和 `born` 即可。
- `src/engine/battle.rs` 中，`mark_player_active` 修改两轮建表时读取的集合。`BattleController::new` 从计数器 0 开始；跨局可将 `global_counter()` 返回的最后一个 UID 传给 `BattleController::with_global_counter`。

P1 由调用方指定复用哪个已回收实例，不模拟预制体对象池。注册和注销直接转发，不模拟控制器状态门控。`PlayerSide` 在分配时传入，不等到原生 `PreInit` 或 `Init`。

## 逐局回放验收

回放只重现对象调度。提取时先核对每局开头状态 0 的预加载各消耗一个连续 UID，均未注册、未出生且在开局前已回收，再跳过这些分配。P1 初值为重置时计数器加预加载数，**不跳过状态 1 的预置对象**。

| 关卡 | 帧数 | 重置时计数器 | 预加载数 | P1 初值 | 终值 |
|---|---:|---:|---:|---:|---:|
| `main_01-07` | 3,978 | 0 | 32 | 32 | 257 |
| `act46side_06` | 4,613 | 257 | 36 | 293 | 633 |
| `act55side_01` | 5,047 | 633 | 32 | 665 | 965 |
| `wk_fly_5` | 6,310 | 965 | 20 | 985 | 1,255 |

重建时，用 Python 运行 `docs/evidence/objects/extract.py`，以探针的 `.agent-tools/probe/objects/raw/fast/events.jsonl` 为唯一输入，生成 `docs/evidence/objects/fast.txt`，与仓库版本逐字节比对。分配、出生和回收来自生命周期记录；预期顺序和调用时 UID 独立取自原生快照与调用记录。主更新内的 `BornOut` 不带调用序号，本批按连续的注册至出生记录归入同一回调。

原始探针日志仅保存在本地，不纳入版本控制。在仓库根目录运行：

```sh
python3 docs/evidence/objects/extract.py .agent-tools/probe/objects/raw/fast/events.jsonl /tmp/objects-fast.txt
cmp docs/evidence/objects/fast.txt /tmp/objects-fast.txt
cargo test --locked --offline --test object_replay
```

验收测试 `tests/object_replay.rs` 只读提取后的数据，离线运行 `cargo test --locked --offline --test object_replay`。每帧调用一次 `BattleController::on_tick`，逐次核对帧号、更新阶段、位置、实例、当前 UID 和出生标志，逐轮核对调用数（含空轮），逐局确认记录全部用完、计数器终值相符。验收范围为 4 局、19,948 帧、39,896 轮、519,695 次调用。

## 观测边界

- 上述 4 局回放验收只覆盖该构建的 FastLoad/manual 路径，不覆盖热更新或 Lua 替换逻辑。未观察到非空 `inactivePlayers`，也未观察到阶段 6、8、9 创建对象。
- 未观察到实例在轮到前被回收、又以新非零 UID 复用。若发生，按静态调用路径推断，原位置仍调用该实例，读取的是新身份。
- 回收间隔是样本值，不是固定延迟。P1 不处理 HP、存活与结束原因、死亡流程或销毁时机。延迟出生与回收调度留给后续协程及具体对象逻辑，隐藏地块、出怪、部署、移动和攻击也不在本次验收内。
- 后续再处理加载与整局清理（`ObjectManager.Clear`）、对象池策略、弹道辅助索引、活跃玩家排序与完整 AutoChess 管理，以及 `ObjectPtr` 的相等、排序和哈希规则。

以下三项不影响对象的 `OnTick` 调用顺序：

- P3/P4（索敌）：`Unit.OnBorn` 在 `borned` 置位前调用 `RegisterUnit`（`0x26DA010`）。`UnitManager` 的 6 张 `UnorderedArray<Unit>` 表按插入顺序登记，删除时用末项补位。
- P4（物理回调）：阶段 6 的循环（`0x26D9658–0x26D9724`）按插入顺序遍历 `m_physicObjects`，不按 UID 排序。
- P2（跨类型事件排序）：`BObject`、`Buff`、`Effect`、`GlobalBuff` 等 17 个类各有自己的 `s_globalCounter`。`GenNextUniqueId`（`0x26C8ACC`）使用的 `BattleController.s_battleUidCounter` 每局清零。
