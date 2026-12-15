# Rust 无渲染战斗模拟器

本项目提供离线 Rust 库 `arknights_sim` 和命令行程序 `arknights-sim`。当前为框架版，已验证自身的确定性与旧原型兼容性。已用客户端回放校准部分调度时序，尚未验证整场战斗的一致性。[机制清单](docs/MECHANICS.md) 按 PRTS 分类标注实现进度、代码归属与本地术语。后续工作见 [ROADMAP.md](ROADMAP.md)。

## 数据与运行

项目根目录的相对符号链接 `data -> ../ArkHost/ArknightsGamedataPure` 指向共享游戏数据。程序和测试在运行时读取原文件。通过链接写入也会修改源文件。移动项目后请保留相对目录结构，或将链接指向新的数据目录。

默认关卡是 `data/levels/obt/main/level_main_00-01.json`，敌人数据库是 `data/levels/enemydata/enemy_database.json`。CLI 从构建时的项目根目录定位链接，可用 `--level` 和 `--enemies` 覆盖。支持普通单波和多波关卡的主调度流程。

CLI 从关卡文件向上查找最近的 `levels` 目录，用相对该目录的路径作为 `levelId`（去掉 `.json`，分隔符统一为 `/`），读取与该目录同级的 `excel/stage_table.json`。路径不在 `levels` 下或表文件缺失时，沿用 `Scenario::from_json` 的普通结算。表文件存在但无法读取或解析时会报错。

使用 Rust 1.85+。离线构建需要 Cargo 缓存中已有锁定依赖。

```sh
cargo test --locked --offline
cargo run --locked --offline -- orders.json
cargo run --locked --offline -- orders.json --trace > trace.jsonl
```

`--batch` 输入为同一关卡上的 Replay 数组，每局输出一行 `{index,state}` 或 `{index,error}`。文件解析失败会终止整批，单局部署失败只影响该局。批量模式不能与 `--trace` 合用。

## 运行契约

- 回放 JSON 对象包含 `seed`、`squad` 和 `timeline`。`seed` 为 u64。`squad` 配置唯一 `id`、费用 `cost`、攻击 `attack`、半径 `range`、攻击间隔帧数 `interval`，可选 `crit_bps` 范围 0 到 10000。单位配置使用最终数值。原型未计算干员等级和潜能。
- `timeline` 元素为 `{"frame":0,"deploy":{"slot":0,"row":1,"col":0}}`。槽位和帧从 0 开始，坐标原点为左下角。按帧稳定排序，同帧先执行文件顺序的指令，再执行交互动作。每个槽位只可部署一次。终局后剩余指令不再执行。
- 保留旧格式 `[[帧,行,列], ...]`。每条指令使用独立测试塔，费用 10，攻击 400，半径 2.5，间隔 30 帧。
- 默认输出终局 JSON。`--trace` 输出每帧结束后的状态，含终局帧。`towers` 每项为 `[行,列,下次可攻击帧]`，按部署顺序排列。`enemies` 按出生编号排序。`result` 为 `running`、`win` 或 `loss`。
- `Scenario::from_json(level, enemies)` 按普通关卡结算。`Scenario::from_stage_json(level, enemies, stage_table, level_id)` 从关卡表 `stages` 按完整 `levelId` 匹配，忽略大小写。至少匹配一行且所有行的 `stageType` 均为 `CAMPAIGN` 时按剿灭结算。无匹配时按普通关卡结算，匹配行类型冲突时报错。

## 嵌入 Rust

```rust
use arknights_sim::{Battle, Replay, Scenario};
let stage = Scenario::from_json(
    &std::fs::read("data/levels/obt/main/level_main_00-01.json")?,
    &std::fs::read("data/levels/enemydata/enemy_database.json")?,
)?;
let job = Replay { seed: 42, squad: vec![], timeline: vec![] };
let mut battle = Battle::new(&stage, job)?;
battle.step(&[])?; // 完成第 0 帧
let saved = battle.snapshot();
let result = saved.clone().run()?;
battle.restore(&saved);
assert_eq!(battle.next_frame(), 1);
assert_eq!(battle.run()?, result);
```

`Battle::observe` 只读访问当前状态。第 0 帧执行前以 `next_frame()` 判定进度。`step(&[Deploy])` 验证整帧部署后才提交，失败可重试。`State::deployed_slots` 返回塔对应的阵容槽位。分支可直接在 `snapshot()` 返回的独立实例上继续运行，共享不可变关卡和时间轴。交互控制可使用空时间轴，自行保存每步动作。内存快照包含随机状态、指令游标、调度阶段、等待进度和敌人名单，JSON 观察输出不包含这些信息。`batch(&stage, jobs)` 返回按输入顺序产生结果的迭代器。

## 地形与红蓝门

使用 `Scenario::tile(row, col)` 查询地块，越界返回 None。`Scenario::gates()` 按从下到上、从左到右的顺序返回 (行, 列, Gate)，识别普通红门、空中红门和普通蓝门。0-1 的红门在 (2, 8)，蓝门在 (3, 0)。

`high_ground` 表示物理高度。部署请调用地块的 `can_deploy_ranged()` 或 `can_deploy_melee()`。当前测试塔使用远程部署权限，支持两用格，门上不可部署。步行和飞行分别检查通行掩码的第 0 位和第 1 位，均沿四方向网格移动。

## 多波结算与剿灭胜负

每波先等待 `preDelay`，再依次执行片段。前一片段的动作执行完并通过完成轮询，下一片段才开始计时。波次名单清空或等待超时后，经过 `postDelay` 进入下一波。非末波须指定 `maxTimeWaitingForNextWave`，常用值 `-1` 表示不限时，`0` 表示首次轮询即到期。末波始终不限时。

生命降到 0 时立即停止当帧剩余战斗，普通关卡判负，剿灭关卡判胜。终局帧保留 0 生命和本次漏怪。生命仍为正时，两类关卡都要等末波结束且最终名单清空才能获胜。超时后存活的受管理敌人和仅设置 `dontBlockWave` 的敌人仍能阻止胜利。最终名单成员在第 T 帧死亡或离场，默认从 T + 30 帧起解除阻塞。回收与波次推进并行。关卡可含分支，模拟器只执行主波次。实测范围和近似规则见[结算时序](docs/BATTLE_FINISH.md)。

## 当前规则

每秒约 30 帧。顺序为回费、部署、出怪、移动与扣生命、攻击、结算。片段内先展开出怪和自动生成的动作，再按偏移做原生非稳定快排，逐次等待正间隔。每次出怪、路线预览、剧情或敌情展示各占一帧，后三类只模拟耗时。四方向最短路逐格移动，支持定时等待。高台单位优先攻击最早出生的范围内敌人。非零暴击配置每次命中消耗一次 SplitMix64，暴击使攻击翻倍。伤害取攻击减防御、攻击的 5% 向下取整和 1 中的最大值。敌人按路线起点出生，只有路线终点为普通蓝门时才计漏怪，按敌人 lifePointReduce 扣生命，缺省为 1。非蓝门终点暂按离场处理，途经蓝门不提前结算。以上均为当前测试规则。未覆盖的原始数据字段可能被忽略，暂请使用可信本地数据。
