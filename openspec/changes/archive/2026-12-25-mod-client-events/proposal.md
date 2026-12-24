# Proposal

## Why

现在模组只在容器界面收得到鼠标事件，HUD 只能插在血条和饥饿条旁边，按键不能带修饰键，也没法做自己的界面。模组的设置界面、快捷键、信息显示都要这几样；兼容桥以后把 NeoForge 的客户端事件转过来，也要有对得上的事件。`docs/冲刺.md`「第三波」把它们点名放进这次冲刺。

## What Changes

- 界面事件（照 NeoForge 26.3 `ScreenEvent`）：打开、关闭、初始化、画之前和之后、按键按下和松开、打字、鼠标按下、松开、拖动、滚轮。所有界面都发，能取消的照原件能取消。
- 客户端事件有优先级。客户端每刻有开头和末尾两个事件，标题画面和暂停时也发。
- HUD：原版每一层都能当锚点（照 `VanillaGuiLayers`），能插在最下面和最上面；每一层画之前、之后有事件，画之前能取消那一层。
- 按键：默认键可以是鼠标键，可以带 Ctrl、Shift、Alt，有冲突上下文（照 `KeyModifier`、`KeyConflictContext`）。
- 世界渲染阶段的事件（照 `RenderLevelStageEvent`），处理器能在世界里画线框。
- 模组自己的界面（照 26.3 `Screen`）：按钮、循环按钮、文字、自己画、按键、打开和关闭。标题画面和暂停菜单加“模组”按钮，进去能打开模组登记的设置界面（照 `IConfigScreenFactory`、`ModListScreen`）。
- 试点 Mouse Tweaks 2.31：照 jar 移植设置界面 `ConfigScreen`。
- 菜单页、暂停菜单、模组界面能用 `--ui-test … --out …` 截图。

## Capabilities

### New Capabilities

- `mod-client-events`：客户端事件（界面、每刻、HUD 层、世界渲染阶段）、优先级、按键的修饰键和冲突上下文、菜单页截图自测。
- `mod-screens`：模组自己的界面、控件、设置界面的登记和“模组”页、Mouse Tweaks 的设置界面。

### Modified Capabilities

（没有，照 `docs/冲刺.md` 例外 6。现行 `client-extensions` 里有三处窄约束和新范围冲突，用新加的入口绕开，旧入口不变，见 design.md D1。）

## Impact

- `crates/modapi`：新文件 `client/event.rs`、`client/screen.rs`、`client/gui_layer.rs`、`client/level_stage.rs`、`client/key.rs`；`client.rs` 的 `KeyMapping` 加字段，层的顺序表多记原版的其余各层。
- `crates/client`：新文件 `screens.rs`（界面事件的接线和模组界面）、`gui/modui.rs`（画控件）、`gui/hudwalk.rs`、`stagelines.rs`、`ui_play.rs`；`main.rs`、`camera.rs`、`modkeys.rs`、`options.rs`、`gui/mod.rs`、`gui/menu/` 各加几行。
- `mods/mousetweaks`：新文件 `screen.rs`；`config.rs` 加 `save` 和 `Debug` 字段。`crates/modtest`：新文件 `ui.rs`。
- 设置文件加一个可省略的字段（模组按键的修饰键），旧文件照常读。存档不变。
- 性能：没有模组订阅时，每帧、每次输入只多几次判空；画面和现在逐个顶点一样。
