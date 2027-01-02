# 战斗机制目录与实现边界

[战斗逻辑帧顺序](FRAME_ORDER.md) 列出对象更新、输入、协程与晚更新的调用顺序，并对照 SO、ArkHook 记录和 PRTS。

按 [分类:游戏机制](https://prts.wiki/w/分类:游戏机制) 和 [模板:机制与数据导航](https://prts.wiki/w/模板:机制与数据导航) 整理。主分类 26 页，五个子分类补出“失衡位移机制”，去重共 27 页。链接指向可更新的社区资料。下文另外收录枚举、复合机制和本地术语。范围限于这些索引，未穷尽个别关卡脚本、敌人阶段和每个单位的专属行为。页面标题用于定位资料。

代码路径相对 `src/`，省略扩展名。部分表示已有简化行为。字段表示数据结构通过本地表测试。待建表示规划归属，对应文件可能尚未创建。范围外表示展示效果。没有条目通过客户端逐帧对照。

## 游戏机制分类

| 分类 | PRTS | 代码归属 | 范围 | 进度 |
|---|---|---|---|---|
| 通用机制 | [单位碰撞面积](https://prts.wiki/w/单位碰撞面积) | `stage/map` | 碰撞体积和坐标 | 待建 |
| 通用机制 | [攻击范围](https://prts.wiki/w/攻击范围) | `combat/targeting` | 圆形距离 | 部分 |
| 通用机制 | [可选性](https://prts.wiki/w/可选性) | `combat/targeting` | 目标合法性 | 待建 |
| 通用机制 | [命中率](https://prts.wiki/w/命中率) | `combat/attack` | 命中与闪避 | 待建 |
| 通用机制 | [生命回复](https://prts.wiki/w/生命回复) | `combat/damage` | 治疗与再生 | 待建 |
| 通用机制 | [生命值](https://prts.wiki/w/生命值) | `simulation/state` | 敌方生命值 | 部分 |
| 通用机制 | [阻挡](https://prts.wiki/w/阻挡) | `combat/blocking` | 初始阻挡数 | 字段 |
| 角色机制 | [部署费用](https://prts.wiki/w/部署费用) | `simulation/battle` | 回费与扣费 | 部分 |
| 角色机制 | [待部署区](https://prts.wiki/w/待部署区) | `engine/battle/player` | 部署指令、部署名额与再部署 | 部分 |
| 角色机制 | [分支特性信息/data](https://prts.wiki/w/分支特性信息/data) | `content/operators` | 职业特性 | 待建 |
| 角色机制 | [技能](https://prts.wiki/w/技能) | `engine/battle/skill` | 技力回复与消耗、两类干员技能 | 部分 |
| 角色机制 | [视野范围](https://prts.wiki/w/视野范围) | `stage/vision` | 盲区与视野 | 待建 |
| 敌人机制 | [传送免疫](https://prts.wiki/w/传送免疫) | `combat/buff` | 传送抗性 | 待建 |
| 敌人机制 | [敌人移动](https://prts.wiki/w/敌人移动) | `stage/route` | 四向路径与等待 | 部分 |
| 敌人机制 | [失衡位移机制](https://prts.wiki/w/失衡位移机制) | `stage/displacement` | 失衡状态 | 待建 |
| 敌人机制 | [推与拉](https://prts.wiki/w/推与拉) | `stage/displacement` | 重量与强制位移 | 待建 |
| 敌人机制 | [诱发移动](https://prts.wiki/w/诱发移动) | `stage/movement` | 恐惧与诱导 | 待建 |
| 敌人机制 | [追踪移动](https://prts.wiki/w/追踪移动) | `stage/movement` | 动态目标 | 待建 |
| 弹道机制 | [弹道](https://prts.wiki/w/弹道) | `combat/projectile` | 飞行与命中 | 待建 |
| 杂项机制 | [代理运行与判定机制](https://prts.wiki/w/代理运行与判定机制) | `simulation/battle` | 确定性回放 | 部分 |
| 杂项机制 | [红字概论](https://prts.wiki/w/红字概论) | `combat/damage` | 仅留数值事件 | 范围外 |
| 杂项机制 | [受击闪红](https://prts.wiki/w/受击闪红) | `simulation/event` | 视觉反馈 | 范围外 |
| 杂项机制 | [随机数](https://prts.wiki/w/随机数) | `simulation/rng` | 测试暴击随机流 | 部分 |
| 杂项机制 | [致命伤害](https://prts.wiki/w/致命伤害) | `combat/damage` | 致死结算优先级 | 待建 |
| 主分类 | [常见同名状态](https://prts.wiki/w/常见同名状态) | `combat/buff` | 同名效果辨识 | 待建 |
| 主分类 | [可抵抗状态](https://prts.wiki/w/可抵抗状态) | `combat/buff` | 持续时间和解除 | 待建 |
| 主分类 | [特殊机制](https://prts.wiki/w/特殊机制) | `content/` | 复合机制见下表 | 待建 |

## 跨模块规则

[作战机制](https://prts.wiki/w/作战机制) 提供总览。[游戏数据基础](https://prts.wiki/w/游戏数据基础) 中的属性与成长数据由 data 层读取。局外养成、基建和展示不会驱动逻辑帧。

| 资料 | 归属 | 扩展边界和当前缺口 |
|---|---|---|
| [选择器](https://prts.wiki/w/选择器) | `combat/targeting` | 阵营、行动方式、实体类别、目标上限、阻挡优先级、仇恨、可选性、索敌冷却、隐匿与迷彩。已支持相对阵营、地面或全部行动方式、阻挡优先和对空优先，按仇恨或最低生命比例选一个目标，每 3 帧搜索一次。实体类别、多目标、隐匿与迷彩等其余配置在加载时按字段名拒绝。 |
| [视野范围](https://prts.wiki/w/视野范围) | `stage/vision` | 地形遮挡、有效视野、盲区。与攻击范围分别判定。 |
| [地块](https://prts.wiki/w/地块) | `stage/map` | 高度、部署类型、通行掩码、地形标签。已支持高度查询、步行和飞行通行、近远程部署权限、红门和空中红门识别、普通蓝门终点结算。 |
| [特殊地形](https://prts.wiki/w/特殊地形) | `stage/terrain` | 地穴、传送、地块效果、地形变更。 |
| [分类:装置](https://prts.wiki/w/分类:装置) | `content/devices` | 按 trap_ ID 区分装置。预置、激活、持续效果与撤回待建。 |
| [行动方式](https://prts.wiki/w/行动方式) | `stage/movement` | 地面、飞行、近地悬浮、浮空、缚地与重量。 |
| [伤害分类](https://prts.wiki/w/伤害分类) | `combat/damage` | 物理、法术、真实、治疗、元素。另分攻击类型、施加途径、标签。处理攻击力缓存、范围伤害、护盾、取消、减免、生命流失与恢复。现有物理测试公式。 |
| [元素](https://prts.wiki/w/元素) | `combat/element` | 元素值、攻击附带损伤、爆发、恢复、双方差异。 |
| [Buff](https://prts.wiki/w/Buff) | `engine/battle/buff` | 来源、持续期、触发、抵抗、叠加、驱散、光环、属性修饰与行为序列。已支持键、来源、持续期、属性修饰、四种异常标志，以及技能给自己加的增益和它保持的模式。同键增益的叠加会被拒绝，其余待建。 |
| [技能](https://prts.wiki/w/技能) | `engine/battle/skill` | 技力来源、费用、手动与自动触发、充能、持续、弹药、沉默、打断、敌方技能。已支持两类干员技能：给自己加一个增益的 `CastSkill`（手动或自动）和替换一次普攻的 `ReplacementSkill`（自动），技力来自时间、攻击或受击，只有一次充能。被动技能、多次充能、弹药和敌方技能在加载时按名拒绝，沉默待建。依据见 [STAGE.md](STAGE.md)。 |
| [弹道](https://prts.wiki/w/弹道) | `combat/projectile` | 目标、碰撞、直线、抛物线、环绕、变速、转向、消除、寿命、缓存攻击力。 |
| [符文](https://prts.wiki/w/符文) | `stage/rune` | 角色、敌人、玩家、手卡、预处理、地图、关卡与藏品修正。 |
| [事件](https://prts.wiki/w/事件) | `simulation/event` | 伤害、能力、Buff、行为和弹道事件。当前只有按帧调度的出生事件。PRTS 事件顺序栏待补充。 |
| [定点数与浮点数](https://prts.wiki/w/定点数与浮点数) | `simulation/clock` | 帧换算与数值精度需要独立验证。 |
| [就近取整](https://prts.wiki/w/就近取整) | `simulation/clock` | 当前秒转帧用 ties-to-even，移动时长另行向上取整。 |
| [SPFA](https://prts.wiki/w/SPFA) | `stage/route` | 参考算法。现有实现是四向无权 BFS。 |

## 调度与状态条目

以下三页标注 2.7.91。检查点页导言写 9 种，表内还列出休整，保留页面表格编号。状态枚举按实体类型分别编号，含终端占位。

### [检查点](https://prts.wiki/w/检查点)

| ID | 标识 | 条目 | 当前处理 |
|---|---|---|---|
| 0 | `MOVE` | 移动 | stage/route 部分 |
| 1 | `WAIT_FOR_SECONDS` | 停驻(到位置后计时) | stage/route 部分 |
| 2 | `WAIT_FOR_PLAY_TIME` | 停驻(全局计时) | 拒绝 |
| 3 | `WAIT_CURRENT_FRAGMENT_TIME` | 停驻(兵团行动开始后计时) | 拒绝 |
| 4 | `WAIT_CURRENT_WAVE_TIME` | 停驻(波次行动开始后计时) | 拒绝 |
| 5 | `DISAPPEAR` | 进入传送 | 拒绝 |
| 6 | `APPEAR_AT_POS` | 离开传送 | 拒绝 |
| 7 | `ALERT` | 警报 | 拒绝 |
| 8 | `PATROL_MOVE` | 巡逻 | 拒绝 |
| 9 | `WAIT_BOSSRUSH_WAVE` | 引航者试炼-休整 | 拒绝 |

### [波次](https://prts.wiki/w/波次)

| ID | 标识 | 条目 | 当前处理 |
|---|---|---|---|
| 0 | `SPAWN` | 召唤 | stage/wave 部分 |
| 1 | `PREVIEW_CURSOR` | 显示路径 | 拒绝 |
| 2 | `STORY` | 播放浮窗剧情 | 跳过 |
| 3 | `TUTORIAL` | ？ | 拒绝 |
| 4 | `PLAY_BGM` | 播放BGM | 拒绝 |
| 5 | `DISPLAY_ENEMY_INFO` | 显示敌人信息 | 跳过 |
| 6 | `ACTIVATE_PREDEFINED` | 预部署单位生效(干员) | 拒绝 |
| 7 | `PLAY_OPERA` | 播放画面特效 | 拒绝 |
| 8 | `TRIGGER_PREDEFINED` | 预部署单位生效(装置) | 拒绝 |
| 9 | `BATTLE_EVENTS` | 战斗事件 | 拒绝 |
| 10 | `WITHDRAW_PREDEFINED` | 预部署单位撤回 | 拒绝 |
| 11 | `DIALOG` | 播放局内演出剧情 | 拒绝 |
| 12 | `SHOW_ALL_HIDDEN_CARDS` | ？ | 拒绝 |
| 13 | `EMPTY` | 不执行动作 | 拒绝 |
| 14 | `E_NUM` | ？ | 拒绝 |

### [状态机](https://prts.wiki/w/状态机)

| ID | 标识 | 条目 | 当前处理 |
|---|---|---|---|
| 0 | `DEFAULT` | 默认 | 角色类，待建 |
| 1 | `IDLE` | 待机 | 角色类，entity/unit 部分 |
| 2 | `ATTACK` | 攻击 | 角色类，entity/unit 部分 |
| 3 | `COMBAT` | 阻挡攻击 | 角色类，待建 |
| 4 | `SKILL` | 技能 | 角色类，entity/unit 部分 |
| 5 | `STUN` | 晕眩 | 角色类，entity/unit 部分 |
| 6 | `DEAD` | 死亡 | 角色类，entity/unit 部分 |
| 7 | `BORN` | 部署 | 角色类，entity/unit 部分 |
| 8 | `DISAPPEAR` | 消失 | 角色类，待建 |
| 9 | `FROZEN` | 冻结 | 角色类，待建 |
| 10 | `REBORN` | 重生 | 角色类，待建 |
| 11 | `DYING` | 濒死 | 角色类，待建 |
| 12 | `DIALOG` | 对话 | 角色类，待建 |
| 13 | `DOZE` | 小睡 | 角色类，待建 |
| -1 | `TERMINAL` | 终端 | 角色类，entity/unit 部分 |
| 0 | `DEFAULT` | 默认 | 敌人类，待建 |
| 1 | `MOVE` | 移动 | 敌人类，待建 |
| 2 | `ATTACK` | 攻击 | 敌人类，待建 |
| 3 | `COMBAT` | 阻挡攻击 | 敌人类，待建 |
| 4 | `STUN` | 眩晕 | 敌人类，待建 |
| 5 | `DEAD` | 死亡 | 敌人类，待建 |
| 6 | `BORN` | 出生 | 敌人类，待建 |
| 7 | `REACH_EXIT` | 抵达路径终点 | 敌人类，待建 |
| 8 | `REBORN` | 重生 | 敌人类，待建 |
| 9 | `UNBALANCE` | 失衡 | 敌人类，待建 |
| 10 | `FALLDOWN` | 坠落 | 敌人类，待建 |
| 11 | `DISAPPEAR` | 消失 | 敌人类，待建 |
| 12 | `BLINK` | 闪现 | 敌人类，待建 |
| 13 | `FROZEN` | 冻结 | 敌人类，待建 |
| 14 | `LEVITATE` | 浮空 | 敌人类，待建 |
| 15 | `DIALOG` | 对话 | 敌人类，待建 |
| 16 | `PALSY` | 麻痹震颤 | 敌人类，待建 |
| -1 | `TERMINAL` | 终端 | 敌人类，待建 |

## [异常效果](https://prts.wiki/w/异常效果)与[可抵抗状态](https://prts.wiki/w/可抵抗状态)

按 2.8.01 页面可见枚举整理。导言写 43 个异常，表中提取到 45 个编号，缺 10，另有 4 个组合。保留这个差异。combat/buff 负责效果、组合、免疫、组合免疫、反制与状态抵抗。动作、选择器、移动与阻挡系统按需查询。运行时已支持 `STUNNED`、`BLOCK_FREE`、`INVINCIBLE` 和 `HEAL_FREE` 四种由增益给出的标志，`SP_RECOVER_STOPPED` 只由技能在生效期间对自己设置；其余判定待建。

| 类别 | ID | 标识 | 名称 |
|---|---|---|---|
| 异常 | 0 | `STUNNED` | 晕眩 |
| 异常 | 1 | `SP_RECOVER_STOPPED` | 阻回 |
| 异常 | 2 | `TARGET_FREE` | 不可选中 |
| 异常 | 3 | `BLOCK_FREE` | 不可阻挡 |
| 异常 | 4 | `HIDDEN` | 隐藏 |
| 异常 | 5 | `INVINCIBLE` | 无敌 |
| 异常 | 6 | `UNDEADABLE` | 不死 |
| 异常 | 7 | `HEAL_FREE` | 禁疗 |
| 异常 | 8 | `UNBALANCE_IMMUNE` | 失衡免疫 |
| 异常 | 9 | `INVISIBLE` | 隐匿 |
| 异常 | 11 | `DISARMED` | 缴械 |
| 异常 | 12 | `SILENCED` | 沉默 |
| 异常 | 13 | `UNMOVABLE` | 束缚 |
| 异常 | 14 | `UNUSED_PLACEHOLDER_2` | 14号异常 |
| 异常 | 15 | `ALLY_TARGET_FREE` | 孤立 |
| 异常 | 16 | `FROZEN` | 冻结 |
| 异常 | 17 | `CAMOUFLAGE` | 迷彩 |
| 异常 | 18 | `FORCE_DISARMED` | 强制缴械 |
| 异常 | 19 | `STUNNED_NO_AMPLIFY_DAMAGE` | 无法行动 |
| 异常 | 20 | `DISABLE_COMBAT` | 阻挡失能 |
| 异常 | 21 | `ELEMENT_FREE_ALL` | 元素免疫 |
| 异常 | 22 | `UNMOVABLE_PRIVATE` | 自缚 |
| 异常 | 23 | `COLD` | 寒冷 |
| 异常 | 24 | `SKILL_NOT_ACTIVATABLE` | 静默 |
| 异常 | 25 | `LEVITATE` | 浮空 |
| 异常 | 26 | `DURANCE` | 禁锢 |
| 异常 | 27 | `NOT_WITHDRAWABLE` | 无法撤退 |
| 异常 | 28 | `OUT_OF_GROUND` | 离地 |
| 异常 | 29 | `SP_MODIFY_STOPPED` | 技力封闭 |
| 异常 | 30 | `ANTI_STATUS_RESISTABLE` | 强制状态抵抗 |
| 异常 | 31 | `DISARMED_COMBAT` | 战栗 |
| 异常 | 32 | `TOWER_TARGET_FREE` | 塔不可选中 |
| 异常 | 33 | `FEARED` | 恐惧 |
| 异常 | 34 | `SKILL_ACTIVABLE_IN_ABNORMAL` | 技能强启 |
| 异常 | 35 | `MOTION_TARGET_FREE` | 对地规避 |
| 异常 | 36 | `FORCE_LEVITATE` | 浮空强化 |
| 异常 | 37 | `BUFF_ADD_CAN_BE_CANCELED_IF_DEFENSE` | BUFF可抵挡 |
| 异常 | 38 | `DEFENSE_BUFF_ADD_IF_CANCELABLE_BUFF` | BUFF抵挡 |
| 异常 | 39 | `PALSY` | 麻痹 |
| 异常 | 40 | `PALSYING` | 麻痹震颤 |
| 异常 | 41 | `ATTRACTED` | 诱导 |
| 异常 | 42 | `FEARED_PRIVATE` | 自惧 |
| 异常 | 43 | `DOZE` | 小睡 |
| 异常 | 44 | `TELEPORTED` | 被传送 |
| 异常 | 45 | `GROUND_BOUND` | 缚地 |
| 组合 | 0 | `SLEEPING` | 沉睡 |
| 组合 | 1 | `SHELTERING` | 闭锁 |
| 组合 | 2 | `ISOLATE` | 放逐 |
| 组合 | 3 | `NIGHTMARE` | 噩梦 |

## [特殊机制](https://prts.wiki/w/特殊机制)的复合规则

按页面表格分组摘录 116 个短名称。专属行为放入 content，公共规则由下表模块负责。这里仅登记分类，覆盖情况以运行测试为准。

| 分组 | 归属 | 条目 |
|---|---|---|
| 单位类型 | content/registry | 角色类单位、敌人类单位 |
| 阵营 | combat/targeting | 我方单位、敌方单位、中立单位 |
| 职业 | content/operators | 无职业、干员 |
| 阻挡 | combat/blocking | 阻挡者、被阻挡者、不参与阻挡判定者、无法被阻挡、占用阻挡数、阻挡模式、阻挡无视阻挡模式 |
| 敌人的普通攻击 | combat/attack | 被阻挡时使用相同攻击、被阻挡时使用不同攻击、空攻击 |
| 伤害机制 | combat/damage | 缓存攻击力、生命流失、生命复原、无视闪避、无视物理闪避、无视法术闪避、不可改变、取消伤害、无法因闪避取消、无法因格挡取消、无法因未命中取消 |
| 光环能力/全场光环能力 | combat/buff | 光环、随机光环、实时光环、全场光环 |
| 特殊Buff/Tag机制 | combat/buff | 移动创伤、停顿免疫、免疫传送、吞噬免疫、不可重伤、加强版浮空、非首次标记、固定弱点 |
| 集成战略通用Buff | combat/buff | 藏品物理易伤、藏品法术易伤、藏品真实易伤 |
| 卫戍协议通用Buff | content/activities | 源向诱导、可抵抗缚地、影子装备 |
| 引擎机制 | stage/movement | 静态刚体、失衡移动阻尼 |
| 特殊计算方式/遍历方式 | stage/map | 曼哈顿距离、切比雪夫距离、点积、四向化、行列顺序 |
| 活动机制 | content/activities | 明晦属性、鉴定、能量、暴露、直击、泄压准备、交战、搜捕、御龙、伤害相性（P3R）、基质容器 |
| 地块/环境机制 | stage/terrain | 洋红蒸汽、纯白水汽、田地、病害值、稳固锁链、盲区、兔子洞 |
| 其他复用机制 | content | 可空降、无害目标、非首要目标、攻击阻挡的所有敌人、切换模式、重生、主动重生、闪现、闪现前进、直接选中、实际攻击间隔、动态持续时间、死亡爆炸、强制部署、部署保护、部署保护失效、拆分伤害、已损失生命值判定、强制触发技能、强制触发技能(受制约)、强制触发技能(不打断)、尝试触发技能、释放当前波次、锁血、免死、冲撞光环、载客、“叠叠乐”、特殊生命值机制、吞噬、锁定在待部署区中、封印在待部署区中、左右面向机制、来自左侧、来自右侧、弹药倾泻、覆写、自动路径、附着、自主移动、非移动、转向速度、借用持有者的攻击力、扩张正弦方向、传送带速度 |

## 本地战斗术语对照

取自 `data/gamedata/excel/gamedata_const.json` 的 termDescriptionDict，共 67 个 ba.* 键。cc.* 为另一命名空间，未纳入此表。术语与异常标志有重叠，不能相加得到机制数。下表给出实现位置建议，尚未逐个实现。

| 键 | 名称 | 建议归属 |
|---|---|---|
| `ba.sluggish` | 停顿 | combat/buff |
| `ba.root` | 束缚 | combat/buff |
| `ba.stun` | 晕眩 | combat/buff |
| `ba.buffres` | 抵抗 | combat/buff |
| `ba.invisible` | 隐匿 | combat/buff |
| `ba.camou` | 迷彩 | combat/buff |
| `ba.fragile` | 脆弱 | combat/damage |
| `ba.shield` | 护盾 | combat/damage |
| `ba.protect` | 庇护 | combat/damage |
| `ba.cold` | 寒冷 | combat/buff |
| `ba.frozen` | 冻结 | combat/buff |
| `ba.sleep` | 沉睡 | combat/buff |
| `ba.inspire` | 鼓舞 | combat/buff |
| `ba.binding` | 绑定 | combat/buff |
| `ba.dt.neural` | 神经损伤 | combat/element |
| `ba.charged` | 蓄力 | combat/skill |
| `ba.strong` | 精力充沛 | combat/buff |
| `ba.dt.erosion` | 侵蚀损伤 | combat/element |
| `ba.dt.burning` | 灼燃损伤 | combat/element |
| `ba.float` | 近地悬浮 | stage/movement |
| `ba.refraction` | 折射 | combat/buff |
| `ba.dt.element` | 元素损伤 | combat/element |
| `ba.overdrive` | 过载 | combat/skill |
| `ba.dt.apoptosis` | 凋亡损伤 | combat/element |
| `ba.debuff` | 异常状态 | combat/buff |
| `ba.levitate` | 浮空 | stage/movement |
| `ba.physhield` | 物理护盾 | combat/damage |
| `ba.magicfragile` | 法术脆弱 | combat/damage |
| `ba.elementfragile` | 元素脆弱 | combat/damage |
| `ba.dying` | 重伤 | combat/buff |
| `ba.barrier` | 屏障 | combat/damage |
| `ba.weightless` | 失重 | stage/movement |
| `ba.berserk` | 坚忍 | combat/buff |
| `ba.steal` | 偷取 | combat/buff |
| `ba.weaken` | 虚弱 | combat/buff |
| `ba.dt.apoptosis2` | 凋亡损伤·我方 | combat/element |
| `ba.epbarrier` | 损伤屏障 | combat/element |
| `ba.tremble` | 战栗 | combat/buff |
| `ba.fear` | 恐惧 | stage/movement |
| `ba.dt.burning2` | 灼燃损伤·我方 | combat/element |
| `ba.addash` | 移动 | stage/movement |
| `ba.magicpoint` | 魔力 | combat/skill |
| `ba.chant` | 吟唱 | combat/skill |
| `ba.laiosteam` | 莱欧斯小队 | content/operators |
| `ba.liftoff` | 起飞 | stage/movement |
| `ba.physicfragile` | 物理脆弱 | combat/damage |
| `ba.dt.neural2` | 神经损伤·我方 | combat/element |
| `ba.palsy` | 麻痹 | combat/buff |
| `ba.addbullet` | 补弹 | combat/skill |
| `ba.attract` | 诱导 | stage/movement |
| `ba.permanentatk` | 持续攻击 | combat/skill |
| `ba.fever` | Fever | content/operators |
| `ba.mujica` | Ave Mujica | content/operators |
| `ba.alter` | 装备应变 | content/operators |
| `ba.weaknessatk` | 弱点伤害 | combat/damage |
| `ba.dmgresistance` | 伤害减免 | combat/damage |
| `ba.dt.erosion2` | 侵蚀损伤·我方 | combat/element |
| `ba.slowdown` | 迟钝 | combat/buff |
| `ba.costlowerbound` | 部署费用下限 | simulation/action |
| `ba.magicarcane` | 术法充盈 | combat/skill |
| `ba.triggereffect` | 触发型效果 | combat/skill |
| `ba.dt.rampage` | 狂躁损伤 | combat/element |
| `ba.groundbind` | 缚地 | stage/movement |
| `ba.airprotect` | 对空庇护 | combat/damage |
| `ba.sees` | S.E.E.S. | content/operators |
| `ba.dt.rampage2` | 狂躁损伤·我方 | combat/element |
| `ba.nightmare` | 噩梦 | combat/buff |
