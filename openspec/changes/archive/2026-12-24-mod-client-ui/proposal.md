# Proposal

## Why

模组接口现在只有 sim 这一侧（事件、注册表、方块行为、附件、从 jar 读资源），模组在客户端什么都加不了：按键表是写死的枚举，HUD 是一个函数画到底，界面的鼠标操作直接进容器界面，提示框只有文字行。Mouse Tweaks 这样的老模块因此还写在 `crates/client/src/gui/screen.rs` 里。

这是三天冲刺（`docs/冲刺.md`，截止 2026-12-26 06:36）客户端线的第 1 段：做出按键、HUD、界面鼠标、提示框、客户端每刻这几个扩展点，用两个试点模组跑通，能当面展示。

## What Changes

- 模组在 `init` 里能注册客户端的东西：`crates/modapi` 加 `client` 模块（只有类型和 trait，不依赖 `gfx`、`client`），`Registrar` 加一个通用的扩展槽存放它。模组仍然只依赖 `modapi`。
- 按键：模组注册按键（名字、分类、默认键），出现在按键设置里、能改、随 `options.json` 保存，模组在客户端每刻里查"按下没有"。照 26.3 `KeyMapping` 和 NeoForge `RegisterKeyMappingsEvent`。
- HUD 层：模组把自己的层注册在原版层的上面或下面，照 NeoForge `RegisterGuiLayersEvent`。这次能当锚点的原版层只有 `minecraft:player_health` 和 `minecraft:food_level`。
- 界面鼠标事件：容器界面上的按下、松开、拖动（处理前，能取消）和滚轮（处理后），照 NeoForge `ScreenEvent` 的四个子类；事件带一个容器界面的接口（格子、手上拿的、点一格），照 26.3 `AbstractContainerScreen`。
- 提示框组件：物品提示框收集内容时，模组能在文字行后面加一块自己画的内容，照 NeoForge `RenderTooltipEvent.GatherComponents`。
- 客户端每刻事件：照 NeoForge `ClientTickEvent.Post`。
- 给客户端模组画图的接口（贴图、原版 GUI 精灵、文字、色块），以及只读的玩家数据（饥饿、饱和度、消耗度、血量、手上的物品）。GUI 贴图能按命名空间从模组 jar 里读。
- 试点 `mods/appleskin`（AppleSkin 3.0.10+mc26.3，没有 Mixin）：饥饿条上的饱和度外框、饥饿条下面的消耗度进度条、手上食物能恢复的饥饿和血量的闪烁预览、食物提示框里的饥饿和饱和度图标。
- 试点 `mods/mousetweaks`（Mouse Tweaks 26.3-2.31）：把 `gui/screen.rs` 里现有的鼠标手势搬成模组，走界面鼠标事件；`gui/screen.rs` 里的老写法删掉。不装这个模组时手势不生效。
- `docs/总纲/计划.md`「架构」第 10 节的路线改成现在定的顺序。

不做（见 design.md 的 Non-Goals，实施时逐条记进 `debt.md`）：世界里的渲染扩展点；其余 22 个原版 HUD 层当锚点；容器界面以外的界面事件、键盘事件、界面的初始化和绘制事件；模组自己的界面和控件；模组配置；F3 调试信息；`client` 拆成库和可执行程序；性能验收。

## Capabilities

### New Capabilities

- `client-extensions`：模组的客户端扩展点。怎么注册；按键的注册、设置、保存和查询；HUD 层的顺序和调用时机；容器界面鼠标事件的触发、取消和容器界面接口；提示框组件；客户端每刻事件。
- `appleskin`：试点模组 AppleSkin 的行为：四种 HUD 叠加、闪烁、食物提示框、在模组列表里。
- `mousetweaks`：试点模组 Mouse Tweaks 的行为：右键拖、左键拖、滚轮、不装时不生效、在模组列表里。

### Modified Capabilities

没有。冲刺里新接口只放进新的能力目录（`docs/冲刺.md` 临时例外第 6 条）。游戏的模组列表多了两个模组，这件事写在两个试点自己的能力里，不改 `mod-loading`。

## Impact

- 代码：`crates/sim/src/hooks/mod.rs`（扩展槽）、`crates/modapi`（`client` 模块）、`crates/modlist`（加两个模组）、`crates/client`（`options.rs` 按键、`gui/mod.rs` 和 `gui/vitals.rs` 的 HUD、`gui/screen.rs` 的鼠标和提示框、`gui/menu/pages.rs` 的按键设置页、`main.rs` 的分发）、新 crate `mods/appleskin`、`mods/mousetweaks`、`crates/modtest`（测试模组加客户端注册）。
- 存档：不动。`options.json` 多一个字段放模组按键，旧文件照常能读。
- 运行文件：`run/mods/` 要放 AppleSkin 的 jar（贴图和语言从里面读），jar 不进仓库。
- 和 sim 线（`mod-item-blockentity`）同时改的文件：`crates/sim/src/hooks/mod.rs`、`crates/modapi/src/lib.rs`、`crates/modlist/src/lib.rs`、`crates/client/src/main.rs`、`crates/client/src/gui/screen.rs`。新代码尽量放新文件，后合回的一方 merge main 时解决冲突。
- 运行文件：`run/mods/` 里也放 Mouse Tweaks 的 jar（不读它的资源，移植时对照用）。
- 性能：HUD 每帧多调用模组的层。冲刺里不按规格的线验收，只在收尾和 main 对照跑一次（`docs/冲刺.md` 临时例外第 3 条），验收欠着。
- 流程：照 `docs/冲刺.md` 的临时例外（审查一轮、全量测试过了不等确认直接合回 main）。
