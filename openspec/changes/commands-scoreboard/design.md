## Context

记分板在 `sim::commands::scoreboard`，只有命令引擎用。原版的对应：`Scoreboard`、`PlayerTeam`、`Hud.displayScoreboardSidebar`、`ServerClockManager`、`RandomSequence`、`ServerLevel.tickTime`。

## Goals / Non-Goals

**Goals:** 上面各条命令的语法树、反馈、报错、返回值照 26.3；侧边栏看得见。

**Non-Goals:** `list`、`below_name` 两个位置的画面；统计类准则；`friendlyFire`、`seeFriendlyInvisibles`、`nametagVisibility`、`deathMessageVisibility` 只存值（只对别的玩家有意义）。

## Decisions

**D1 带颜色的文字。** 新类型 `Line(Vec<(文字, 颜色)>)`（`Text` 已经是反馈用的那个）。`component::resolve_line` 给出每段自己的颜色（子组件没写颜色时用外层的），原来的 `resolve` 改成拼起来取第一个颜色，聊天栏不变。记分项的显示名、分数的显示名、队伍的显示名和前后缀都存 `Line`。旧存档里显示名是一个字符串，读得回来。

**D2 队伍。** `teams: BTreeMap<名字, Team>` 放在 `Scoreboard` 里，成员按记分板里的名字记（玩家名或 UUID），一个名字只在一个队。`entity::display_name` 返回前缀 + 名字 + 后缀，`name=` 和 `scoreboard_name` 用不带队伍的。颜色只有画侧边栏和聊天栏时用。

**D3 队伍对生物的作用。** `Mobs` 加一张表 `teams: HashMap<编号, (队伍编号, 碰撞规则)>`（玩家用 `PLAYER`），命令引擎在队伍或成员变了以后和每刻清扫时重算；没有队伍时是空表，不查。碰撞照 `EntitySelector.pushableBy`，找目标照 `TargetingConditions.test` 里的 `isAlliedTo`。

**D4 自己会变的准则。** 引擎每刻在 `tick` 里比较玩家的血、饥饿、氧气、护甲、经验、等级和上一次的值，变了才写（`ServerPlayer.doTick`）；新建记分项时没有值，要等下一次变化，同原版。血按 `ceil(血+伤害吸收)`。计数的准则（`deathCount`、`totalKillCount`、`playerKillCount`、`teamkill.*`、`killedByTeam.*`）：`Mobs`、玩家死亡时记进队列，引擎每刻取走。只读准则（`health`、`food`、`air`、`armor`、`xp`、`level`）改分数报 `arguments.objective.readonly`。经验现在恒为 0，`experience` 命令做了以后接上。

**D5 侧边栏。** `client/src/gui/sidebar.rs` 照 `Hud.displayScoreboardSidebar`：显示位置先看玩家所在队伍颜色的 `sidebar.team.<颜色>`，没有再看 `sidebar`；分数从大到小、同分按名字不分大小写，最多 15 行，`#` 开头的不显示；默认数字是红色。引擎给出一份 `Sidebar{title, lines}`，界面只管画。

**D6 数字格式。** `blank`、`fixed <文字>`、`styled <样式>`；分数自己的盖过记分项的。`styled` 只认颜色，别的样式忽略。

**D7 时钟。** 主世界的钟是引擎的时刻，命令引擎记它的 `rate`、`paused` 和不满一刻的部分，末地的钟整个在命令引擎里。`Level` 加 `clock_rate`（停着是 0），引擎每刻写，`Game::pass_time` 照它推进一天里的时刻，不用给 `Host` 加方法。规则 `advance_time` 关着时两个钟都不走。

**D8 随机序列。** `levelgen::RandomSource` 加 `sequence(种子, 名字)`（`RandomSupport.upgradeSeedTo128bitUnmixed`、名字的 MD5 异或、`mixed`）和状态的读写。`random` 用它，存档存两个 64 位数。对照数据用官方 jar 的 `RandomSequences` 导出（`tools/命令导出/RandomDump.java`）。

**D9 排期的位置。** 引擎的 `tick` 拆成 `tick`（`load`、`tick` 标签）和 `tick_schedule`。后者由 `Game::tick` 的世界那一步在时间加一、天气推进之后、生物和方块走之前调用；`Level::tick` 拆开成 `begin_tick`（时间、天气）和 `tick_world`（余下的），原来的 `tick` 是两个连着调，别的调用方不变。冻结着时世界那一步不走，排期也不跑（原版同）。

## Risks / Trade-offs

- [联机甲的 `game-tick` 正在把每刻的次序搬进 `crates/game`] → D9 等它合回以后再接，放在最后一组。
- [`display_name` 带前后缀以后影响所有反馈] → 没有队伍时原样返回。

## Migration Plan

`commands` 里多 `teams`、`clocks`，没有时用默认。`random.states` 的值从一个数改成两个数，旧的丢掉，写一条日志。
