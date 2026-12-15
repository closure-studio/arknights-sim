# 多波结算与剿灭胜负

依据本地 dump/libil2cpp.so 的 ARM64 指令及 dump.cs 类型布局。文件 SHA-256 为 3df85c36080ba2456bdfb68cd9d1c8dcb998cbcf7f96618d5e925bde1fa92337。下列地址均为该版本 RVA。模拟器覆盖默认模式、单个主调度器的普通波次，固定等待采用 R3A 客户端实测步长，累计帧差仍待校准。

## 主波次与片段

| 阶段 | 规则与依据 |
|---|---|
| 进入波次 | _DoSchedule 顺序传入当前波和下一波，末波的下一波为空（0x28CBB3C、0x28CBF90）。_DealWave 先等 preDelay，再逐个让出给片段迭代器（0x28CB354、0x28CCF68、0x28CD094）。无片段时直接进入波次等待。 |
| 片段队列 | 每个片段单独起算（0x28CD9E0）。模拟器近似出怪偏移为 (fragment.preDelay + action.preDelay) + i × interval，i 从 0 开始，各步按 float32 运算（0x2899928–3C、0x28999B0–DC）。原生查到敌人时，先从括号内的和减去 delayToBorn 并将负值截为零，再加间隔项（0x2899984–9AC）。按偏移排序，首项与零比较，仅在偏移增大时等待 float32 差值，再让出给执行器（0x28CDB98、0x28CB5A4–AC、0x28CB64C、0x28CB700）。 |
| 动作执行 | 类型 0 重复 count 次，零次不排队。类型 2、5 走单项路径（0x2899948、0x2899C30），模拟器仅保留一次计时。blockFragment 对重复动作按次数计入，对单项加一，在动作执行回调中扣回（0x2899A84、0x2899C30、0x289DDA8）。出怪在回调后让出一次（0x28CE858、0x28CE87C），无需等待敌人死亡。 |
| 片段完成 | 队列耗尽和空队列均进入完成轮询（0x28CDB08、0x28CDBA8、0x28CDC2C、0x289F600）。受支持的动作在执行时已释放阻塞，首次轮询即可进入下一片段。空队列没有独立的片段延迟。 |
| 波次等待 | 默认检查波次名单 +0xC0，模式可通过 TryHookCheckWaveNotFinish 改写，默认不接管（0x289DDD0、0x2BBEA84）。仅当有下一波且 float32 的 maxTimeWaitingForNextWave ≥ −0.00001 时限时（0x28CCF88–0x28CD040、0x950DAF8）。非末波要求显式提供该字段，末波可省略且始终不限时。 |
| 放行 | 从进入波次等待开始计时。首次轮询前先让出一次，名单清空即提前放行，否则限时到期也放行，零秒仍等一帧（0x25BB17C、0x25BB280–0x25BB338）。放行清空波次名单，保留最终名单，然后等 postDelay（0x28CCC48、0x28CCCC4、0x28CB410）。末波后还要经过默认 FinalSchedule 和最终轮询（0x28CBE68、0x2BBFB90、0x28CBAE0）。 |

模拟器拒绝空 waves、负的波次前后延迟、片段或动作延迟和负间隔。全关合计最多 100,000 次出怪，计划时长最多 1,000,000 帧。时长计入固定等待、限时上界、执行器让出和首次轮询，另行检查路线可能带来的帧号上界。回费和路线检查点继续使用原有换算。

## 敌人名单与胜负

主调度器在出怪时检查 managedByScheduler（缺省为真，0x42E1898）、动作和继承覆盖后的敌人 notCountInTotal、敌人存活状态（0x28965DC、0x28CE6E8–0x28CE7FC）。

| 条件 | 波次名单 +0xC0 | 最终名单 +0xC8 |
|---|---|---|
| 不受管理或任一 notCountInTotal 为真 | 否 | 否 |
| 通过检查且 dontBlockWave 为真 | 否 | 是 |
| 通过检查的其他普通出怪 | 是 | 是 |

名单按出生编号维护。超时存活的敌人继续移动、受击和扣生命，之后离场只移除自己的编号。未入名单的敌人也照常参与战斗。普通死亡和到达路线终点均通知调度器，非蓝门终点不扣生命。原生事件 6 移除波次成员（0x289E440），最终成员的移除时点见下文。

## 终局请求与剿灭强制胜利

生命归零时默认模式立即请求失败（2，0x25989F8、0x2BBF13C–150）。模拟器保留 0 生命和致命漏怪计数，停止当帧剩余移动、攻击和调度轮询。生命仍为正时，在攻击后轮询，主调度器完成才请求胜利（1，原生驱动联合条件见 0x28CC718–728）。

FinishGame（0x259D970）仅在战斗进行中处理请求（0x259DA1C–20）。get_alwaysWinWhenFinish（0x2598644）检查控制器本地位 +0x22D 或 InParams.IsCampaign()（0x254BA60），后者判断输入 +0x60 的 stageType 是否为 CAMPAIGN（6，0x254BAF4–FC）。任一成立即把请求改为胜利，否则保留原结果（0x259DA30–40）。

模拟器只实现剿灭这一项。客户端按 stageId 读取关卡表并复制 stageType（0x46B654C–658C、0x254AC80–84）。模拟器从表中按完整 levelId 反查，要求匹配行非空且类型一致。剿灭在致命漏怪当帧判胜，不提前放行调度器，也不以击杀 400 个敌人为终局条件。

## 仅记录的原生机制

### 本地强制胜利位

MarkAlwaysWinWhenFinish（0x2599168）写入本地位。Mainline15 需要对应管理器已激活，并在执行类型 9、键为 `battle_event_prts_error` 的动作前置位（0x27CC414–42C、0x27CC498–4A4）。不能因后续队列含该动作就提前置位。Act7Fun 在模式初始化时置位（0x2B6B0C0、0x2B6B1E4–204）。两条运行时路径均暂未实现。

### 多调度器与分支

SchedulerDriver 要求主调度器已完成，并且每个 necessary 子调度器均已完成。状态 2 表示完成，必要但未启动的子调度器也会阻止结算（0x28D29A8、0x28CC61C、0x28D42C4）。默认模式不提供子关卡（0x2BBF510）。已知额外输入来自运行时，SandboxV3 提供组合场景数据（0x2BEF388），AutoChess 另有驱动初始化入口（0x2B7CF30）。不从普通关卡 JSON 推断子调度器。

分支是所属调度器内的阶段队列（0x2895D28、0x28976F8、0x28CDF54）。符合条件的分支敌人进入最终名单，仅当 forceBlockWaveInBranch 为真且 dontBlockWave 为假时进入波次名单（0x28CE50C）。模拟器接受含 branches 的关卡，但不执行分支，结果不覆盖分支引起的出怪和阻塞。

### 最终阻塞键

_CheckFinalNotFinish（0x289E034）按顺序短路检查最终名单非空、模式 GameNotFinishCondition() 为真、m_dictGameFinishBlocker 非空。任一成立即继续等待。每个调度器独立按字符串键计数，同键每加一次须对应移除一次，减至零删除。空键和移除不存在的键无效，Reset 清空（0x2897460、0x28975AC、0x2896BD0）。已知三类直接调用方如下。

- 分支阶段启用 blockGameFinish 时以分支 ID 加键，队列结束就移除，敌人可继续存活（0x28CDE7C、0x28CE108）。
- AddGameFinishBlockerByKey 和 RemoveGameFinishBlockerByKey 节点操作主调度器上的指定键，例如 trap_bldore_block_game 的 Buff 开始和结束（0x3132594、0x31399E4）。
- Act1VaseManager 开局添加 vase_win_condition_blocker，在无存活花瓶且无待召唤项时移除（0x26CDBD4、0x26D2A40）。

### 模式最终条件

模式来自运行时 GameModeMeta（0x259C110、0x2B63D88）。默认模式返回假（0x2BBDE64）。下表列出十个覆盖实现，条件成立时继续等待。恒真的模式需要其他结束入口。

| ID | 模式 | 继续等待的条件 | RVA |
|---:|---|---|---|
| 7 | Sandbox | 计时模式且 maxPlayTime 大于零，或关卡无限时 | 0x2BEBA98 |
| 12 | Racing | 处于结束倒计时界面或 PLAYING 状态 | 0x2BDDD7C |
| 15 | AutoChess | 处于步进模式 | 0x2B77EB4 |
| 17 | Act6Fun | 主敌人尚未完成 | 0x2B691CC |
| 19 | HalfIdle | 尚未到达时间上限 | 0x2BC46F0 |
| 21 | Act7Fun | 陷阱数未达上限，且场上仍有敌人或预设卡剩余次数大于零 | 0x2B6BBD8 |
| 22 | SandboxV3 | 游戏未结束，且不计时或仍有剩余时间 | 0x2BF0010、0x2D96D68 |
| 23 | SandboxV3Build | 恒真 | 0x2BED598 |
| 25 | ArkDex | 恒真 | 0x2B70DBC |
| 26 | ArkDexCapture | 未回退至普通模式，回退后沿用默认条件 | 0x2B6D8D4 |

## 待校准（calibration pending）

- **时钟与启动**。R3A 六次 StartGame 均测得 deltaPlayTime 为 0.03333330154418945 秒（float32 的 0.0333333）。波次前后等待、队列正间隔和限时等待逐次按 `N = max(1, roundTiesEven(float32(seconds / deltaPlayTime)))` 换算，取最近整数，恰好居中时取偶数，零秒也等一帧（0x25BAF74、0x25BB1D8–240、0x25BB2A4–300）。暂按确定性执行器、第 0 帧进入首波等待、每帧推进一次，其他步长和后端待测。
- **协程交接**。子迭代器恢复后结束，父迭代器可同帧继续。仅对已确认首次调用立即结束的 Default.FinalSchedule 计一帧（0x25BC384、0x2BBFB90）。WaitWhileFixed 首次检查前让出一次（0x25BB800）。除已知让出外不补帧，嵌套队列和空片段的累计帧差待测。各阶段成本集中在 src/simulation/scheduler.rs。
- **动作与预处理**。相同偏移按输入顺序执行。类型 2、5 在分派时完成，不等待剧情或展示。原生的 delayToBorn 修正和自动生成的路线预览、敌情展示动作（0x2899B04–88、0x2899BE0）尚未计入，时序待校准。隐藏组、随机组和导出 isValid 的运行时预处理也未还原。
- **移除与帧内顺序**。以正 maxHp 近似出生存活，未模拟特殊存活判定、复活和动画。暂按 useRecycleToFinishScheduler 为假，在死亡或离场当帧同时移除两份名单，随后轮询。若为真则最终名单等事件 8 回收（0x289E518、0x289EF74），具体延迟取决于动画。当前模型在末波等待期间清空两份名单后还需 N(postDelay) + 2 帧，已在最终轮询时可当帧结束。实际移除与轮询先后、回收配置和插件工作待测。
