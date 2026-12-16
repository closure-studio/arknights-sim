# 明日方舟离线战斗引擎

P0 在 `arknights_sim::engine` 中提供 Q32.32 定点数 `Fp`、随机数生成器 `LegacyRandom`、战斗控制器 `BattleController` 和帧阶段 `Phase`。每个控制器持有两条同种子、状态独立的随机流。

`on_tick` 先推进时钟，再依次回调九个阶段。首次回调看到的是第 1 帧。步长采用[实测的 `deltaPlayTime`](docs/BATTLE_FINISH.md#L81)，每帧 0.03333330154418945 秒（FP 原始值 143165440）。原生端用 `Time.fixedDeltaTime` 初始化 `GlobalConsts.FIXED_DELTA_TIME_FP`（RVA 0x99DD50C–0x99DD53C）。定点时间和浮点时间分别累加。

当前只追踪阶段边界，尚未实现对象、协程、事件、等待和数据加载。

原生结算时序的实测记录见 [docs/BATTLE_FINISH.md](docs/BATTLE_FINISH.md)，SO 静态分析资料位于 `/root/closure-hook/dump`。

## 离线验证

```sh
cargo fmt --check && cargo clippy --locked --offline --all-targets -- -D warnings && cargo test --locked --offline
```
