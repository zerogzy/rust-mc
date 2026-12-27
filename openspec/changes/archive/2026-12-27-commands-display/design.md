# 设计

## Context

参考源码（26.3）：`server/commands/{BossBarCommands,StopwatchCommand,WaypointCommand,DialogCommand,PostEffectCommand}`、`server/bossevents`、`world/{BossEvent,Stopwatch,Stopwatches}`、`world/waypoints`、`server/dialog`、`client/gui/components/BossHealthOverlay`、`client/gui/contextualbar/LocatorBar`、`client/gui/screens/dialog`、`client/renderer/{PostChain,PostChainConfig,PostPass}`。

现在只有一个维度、一个玩家。文字组件在引擎里是一行带颜色的字（`Line`），没有点击和悬停。

## Goals / Non-Goals

- 做：五条命令的全部子命令、报错和返回值；状态随存档；画面看得见。
- 不做：多人时每个玩家各看各的（归联机的变更）；数据包自带 GLSL 的后处理着色器。

## Decisions

### D1 状态放哪

血条、秒表、路标的图标、玩家的后处理效果列表都放在 `sim::commands::Commands`，跟着它的 `save`、`restore` 走，空的不写。客户端每帧读，不另发事件。

### D2 血条

- 一条：名字（`Line`）、颜色、分段、值、上限、可见、看得见的人（名字的集合）。次序照原版 `CustomBossEvents` 的表。
- `set` 改成一样的值报原版的 `unchanged`。命令里显示的名字带方括号、按血条颜色。
- 画法照 `BossHealthOverlay`：宽 182 高 5，第一条 y 是 12，往下每条 19，超过屏高三分之一停；贴图 `boss_bar/<颜色>_background|progress`、`boss_bar/notched_*`；进度 100 毫秒内滑过去。贴图从本机 jar 读。

### D3 秒表

记"累计了多少毫秒"和"这次从什么时候开始"，用真实时间，不看游戏刻，暂停时照走，同原版。存档只存累计毫秒，读档后接着走。测试要"已经走了几秒"时从存档读进来，不等真实时间。

### D4 路标和定位栏

- 会发信号的是属性 `waypoint_transmit_range` 大于 0 的活物，玩家默认 6000 万、别的默认 0；`attribute` 命令归命令乙，这里从实体 NBT 的 `attributes` 和生物的修饰符里读这个值，写法和原版一样，等 `attribute` 做完不用改。
- 图标（颜色、样式）就是实体 NBT 的 `locator_bar_icon`，放在 `Commands::extra` 里：`/data get entity` 看得到，跟着它存读，不另加状态。
- 定位栏照 `LocatorBar`：玩家自己不显示；规则 `locator_bar` 关了、超出范围、隐身的、自己骑着的不显示；玩家蹲着、隐身时自己不发信号（`/waypoint list` 里没有）；在 332 格外按方向画，近的按位置画。左右各 60 度内画点，样式的贴图按距离选，不在视野高度里的画上下箭头。没写颜色时按队伍色，再没有按 UUID 的散列。
- 有定位栏时它占经验条的位置。引擎现在没画经验条，定位栏直接画在那。

### D5 对话框

- `sim::commands::dialog` 把 JSON 或内联 SNBT 解析成 `Dialog`：五种类型、正文（文字、物品）、输入（文字、开关、单选、数值）、动作。文字组件在给人看时变成 `Line`。写错了照原版报解析错误。
- 来源：原版 jar 的 `data/minecraft/dialog/`、数据包的 `dialog/`、标签 `tags/dialog/`；`/reload` 重读。
- 界面是菜单的一页 `Page::Dialog`，用现有的控件（按钮、输入框、滑条、滚动区）摆成原版的布局。关掉以后做什么照 `after_action`。
- 动作：`run_command` 以玩家自己的权限走 `Game::command`；写错的、要权限的命令先弹确认，照 `sendUnattendedCommand`；`open_url` 先问一句再开浏览器；`copy_to_clipboard`、`show_dialog`、`suggest_command` 照做；`custom` 和 `dynamic/custom` 只发给服务器，单人时原版也没有人收，不做事。`change_page` 在对话框里没有意义，同原版不做事。
- 标签 `pause_screen_additions` 不空时，暂停界面多一个按钮；`quick_actions` 不空时按 G 打开，和原版一样。

### D6 后处理效果

- 命令改的是玩家身上的一串 id，次序就是叠加次序，重复加报错；重生保留。
- `gfx` 加 `PostChain`：读 `post_effect/<id>.json` 的 `targets` 和 `passes`，每一步是一次计算着色器。原版的 `invert`、`color_convolve`、`bits`、`blit`、`spiderclip`、`box_blur`、`rotscale` 用 WGSL 照抄，统一放在一份着色器里按编号选。
- 原版在 8 位的显示数值上算，所以这一段放在色调映射以后、界面和准星以前，中间图用 `rgba8`。没有效果时不建图、不录命令。
- 装着光影包时同样在它的最后一步之后跑。
- 认不出的着色器：那个效果整个跳过，日志写一次。id 查不到定义时命令照样成功，同原版（服务器不知道客户端有哪些）。

## Risks / Trade-offs

- [后处理插在两条路上，容易漏一条] → 视图各拍一张。
- [对话框要的控件和现有菜单不完全一样] → 先用现有的画法，布局的数字照原版，差别写进 `debt.md`。
- [属性还没有正式的命令] → 只读一处 `transmit_range(entity)`，以后换来源只改这里。
