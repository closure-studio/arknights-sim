# 明日方舟离线战斗引擎

P0 在 `arknights_sim::engine` 中提供 Q32.32 定点数 `Fp`、随机数生成器 `LegacyRandom`、战斗控制器 `BattleController` 和帧阶段 `Phase`。每个控制器持有两条同种子、状态独立的随机流。

`on_tick` 先推进时钟，再依次回调九个阶段。首次回调看到的是第 1 帧。[客户端 2.8.01 运行时实测](docs/CLOCK.md)的固定步长为 0.03333330154418945 秒（FP 原始值 143165440）。定点时间和浮点时间分别累加。

P1 在 `BattleController` 中提供对象分配、注册、出生、注销和回收接口。`InstanceId` 标识可复用的实例，`ObjectPtr` 用 UID 核对身份。`on_tick` 通过 `TickEvent` 回调报告阶段和对象更新。主更新和晚更新分别在阶段回调后建立快照，按快照顺序调用 `Tick` 或 `LateTick`。本轮名单不再变化，回调读取的是实例的当前状态。P1 以 ArkHook Manual 为校准基准；符合条件的对象在两轮建表之间出生时先收到 `LateTick`，在两次 `on_tick` 之间出生时则先收到 `Tick`。

P2 在 `BattleController` 中提供协程调度、浮点与定点等待、延迟调用和固定事件派发。协程创建时同步推进，阶段 7 按登记顺序恢复。ArkHook Manual 下，Entity 事件立即回调，Ptr 事件按批排序派发。原生证据与回放验收见 [docs/COROUTINES.md](docs/COROUTINES.md)。

P3 在 `arknights_sim::stage` 中读取关卡和预制体数据（`prefab_data/` JSON）、构建地图与路线，`arknights_sim::engine` 按波次出怪，推进敌人移动、漏怪、回收和胜负结算，`arknights_sim::trace` 记录轨迹并报告首个差异。离线测试需要 `data` 指向同级游戏数据仓库。`tests/references/` 是 `examples/extract.rs` 从 Android 2.8.01 同一资源版本下 ArkHook FastLoad + Manual 自动回放、不部署干员的 14 局原生日志生成的参考轨迹，测试逐条回放比较并报告首个差异。支持范围与验收方法见 [docs/STAGE.md](docs/STAGE.md)。

原生结算时序的实测记录见 [docs/BATTLE_FINISH.md](docs/BATTLE_FINISH.md)，SO 静态分析资料位于 `/root/closure-hook/dump`。

## 离线验证

```sh
cargo fmt --check && cargo clippy --locked --offline --all-targets -- -D warnings && cargo test --locked --offline
```
