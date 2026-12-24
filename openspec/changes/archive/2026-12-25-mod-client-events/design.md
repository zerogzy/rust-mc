# Design

## Context

第一波的 `client-extensions` 给了按键、血条和饥饿条旁边的 HUD 层、容器界面的鼠标事件、每刻事件，注册的内容在 `modapi::client::ClientContent`。`docs/冲刺.md`「第三波」给了本变更的范围和临时例外。

现有代码的几个事实，决定了做法：

- 没有统一的“当前界面”。菜单是 `App.menu`（页栈），容器界面、告示牌、聊天框、死亡画面、老模块界面是 `Gui` 的几个字段，地图是 `App.map.screen`。输入按菜单、死亡、聊天、告示牌、老模块界面、容器、地图的先后问过去。
- 打开界面的地方有几十处，有的在输入里，有的在走刻里。
- 准星是显卡叠加层画的，开关是 `Environment.attrs[11][3]` 里的一位；HUD 其余的都画进同一张 `Canvas`。
- `sim` 的事件总线的处理器都带世界上下文 `Ctx`，标题画面没有世界。
- `menu.is_some()` 时世界的 `dt` 是 0。
- 菜单页开着时 `--ui-test` 到不了截图的条件（要世界走到第 60 刻）。

NeoForge 26.3 和 jar 的事实（查过源码、`javap`）：`Opening` 在 `Closing` 前面；`Init.Pre` 取消以后照发 `Post`；`Render.Pre` 取消以后照发 `Post`；`KeyPressed.Post`、`KeyReleased.Post`、`CharacterTyped.Post`、`MouseScrolled.Post` 只在没用掉时发；`GuiLayerManager` 取消以后不发 `Post`；按键查找先找修饰键按着的绑定，没有才找不带修饰键的；`ConfigScreen` 的 `init` 重读文件、`removed` 写文件、改值直接写 `Main.config`。

## Goals / Non-Goals

**Goals:** 规格里的两个能力；新代码放新文件，共用文件只加几行；没有模组订阅时画面和行为不变。

**Non-Goals**（都记进 `debt.md`）：

1. `ScreenEvent` 的 `Init.Post` 里删控件、列出界面已有的控件；`Preedit`、`BackgroundRendered`、`RenderInventoryMobEffects`；`MouseDragged.Post` 以外的手势。
2. 内置界面逐个报告“用掉没有”（现在按 D4 的规则算）。
3. 界面的控件只有按钮、循环按钮、文字：没有输入框、滑块、勾选框、列表、提示框、布局容器，没有方向键换焦点。
4. 界面叠界面（`pushGuiLayer`）。
5. `replaceLayer`、`wrapLayer`；`leftHeight`、`rightHeight` 对血条饥饿条以外的原版层。
6. 原版有、本项目没画的层（经验条、计分板、标题、字幕等 11 个）只当锚点、发事件，不画东西。
7. 世界渲染阶段只能画线段和方框，八个阶段画出来的一样（都在同一遍里画）；没有 `PoseStack`、`Frustum`、自己的顶点缓冲。
8. 内置动作（前进、背包键等）带修饰键；`CONTROL_OR_COMMAND`（只有苹果系统不同）。
9. `ModListScreen` 的模组信息、图标、搜索、排序；从 `neoforge.mods.toml` 读显示名。
10. 物品自定义渲染、给玩家以外的实体加渲染层、着色器扩展（范围里写明不做）。

## Decisions

### D1 新入口和旧入口并存

现行 `client-extensions` 有三处写死的窄约束：HUD 层只能插在血条和饥饿条旁边（拿 `minecraft:hotbar` 当参照要启动失败）、容器以外的界面收不到鼠标事件、每刻事件只在世界里发。冲刺例外 6 不许改它。所以旧方法的行为一个字不变，新能力全部走新的 trait：`modapi::client::event::ClientEvents`（`on_client`）和 `gui_layer::GuiLayers`。

放弃的做法：放宽旧方法。那三个场景的测试会失败，要改规格。收尾说明里建议用户以后同意把旧约束去掉、并成一套。

### D2 客户端事件总线

`modapi::client::event`：

```rust
pub trait ClientEvent: 'static { type Of<'a>; fn cancelled(ev: &Self::Of<'_>) -> bool { false } }
r.on_client::<KeyPressedPre>(Prio::Normal, |ev| …);
ClientBus::of(&hooks).fire::<KeyPressedPre>(&mut ev) -> bool   // 被取消了
ClientBus::of(&hooks).has::<KeyPressedPre>() -> bool
```

`ClientBus` 存在事件总线的扩展槽里，按类型存处理器表，插入时按 `Prio` 排好（稳定插入，同级按注册先后，注册先后就是模组列表的先后）。优先级沿用 `Prio`，不另造。处理器 panic 照 `mod-events` 的规矩：写一条含模组 id 和事件名的错误日志，panic 照常往外传。

放弃的做法：接进 `sim` 的 `Hooks::on`。那里的处理器都要 `Ctx`，标题画面给不出来，而且要在 `Hooks` 里给每种事件加字段。

处理器改界面用 `Screens`（`r.screens()` 拿到的句柄）：`open(Box<dyn Screen>)`、`close()` 进队列，客户端在每次输入之后、每帧开头执行。这样在哪个处理器里都能调，不会在借着 `App` 的时候重入。

### D3 当前界面靠比较得出

`crates/client/src/screens.rs` 的 `current(...)` 按输入的先后算出最上面的界面是谁（名字加一个区分用的数：页栈深度、容器的位置）。每次输入之后和每帧开头拿它和上次的比，不一样就发打开、关闭、初始化。取消打开时把新的关掉：菜单页退一页，别的走各自的关闭函数。

这样不用动几十个打开界面的地方。代价：容器被取消打开时，方块的“打开、关上”回调已经各走了一次（原版也是服务端先开了菜单）；旧界面已经关了的，取消后回不去。两条都记进 `debt.md`。

模组界面在 `App.ui: screens::Ui` 里，是一个栈，盖在所有内置界面上面，先拿输入。暂停用 `menu.is_some() || ui.pauses()`。

### D4 内置界面“用掉没有”

内置界面的输入函数只返回“截住了”，不说有没有真的处理。规则：输入框正在打字、或者这次输入让当前界面换了，算用掉；别的算没用掉。鼠标按下还看有没有点到控件（菜单页的 `hit`）。容器界面的滚轮用它原来就有的结果。这样 `Post` 在打字时不会误触发快捷键，又不用改七个输入函数。

### D5 控件

`modapi::client::screen`：

```rust
pub trait Screen: Send {
    fn id(&self) -> &str;
    fn init(&mut self, cx: &mut ScreenCtx);
    fn render(&mut self, g: &mut dyn GuiGraphics, mouse_x: i32, mouse_y: i32, partial: f32) {}
    fn tick / key_pressed / key_released / char_typed / mouse_* / removed / on_close / is_pause_screen / should_close_on_esc
}
Widget::button(text, x, y, w, h, on_press)  Widget::cycle(name, values, index, x, y, w, h, on_change)  Widget::label(text, x, y)
```

`ScreenCtx` 给宽高、字宽、`add(Widget)`、`screens()`。控件是数据加回调，画和命中都在客户端的 `gui/modui.rs`；初始化之后事件加到内置界面上的控件用同一套代码。循环按钮的规则照 `CycleButton`：标签 `options.generic_value`，左键 +1、Shift −1，滚轮上 −1、下 +1。没有语言文件时译文退回英文写法（`%s: %s`、`ON`、`OFF`）。

### D6 HUD 的完整顺序

`gui_layer::VANILLA_LAYERS` 是 24 个 id 的常量表，照 `VanillaGuiLayers`。`ClientContent` 里存一张完整的顺序表，旧的 `layers()`、`layer_ids()` 从它过滤（原版只留血条、饥饿条），所以旧场景的断言不变。旧方法插进来的层也在完整表里。

没有新的层、没有层事件的处理器时，走原来的画法，一行不改。有的时候走 `gui/hudwalk.rs`：按完整顺序一层层画，每层前后发事件。为此把 `Gui::hud` 拆成提示、快捷栏、物品名三段（拆开后默认路径的调用先后不变，用逐顶点比对的测试守着）。老模块的 HUD（枪、地图、说明文字）不是原版的层，位置不变。

准星在画完界面以后、提交渲染之前改 `attrs[11][3]` 的那一位。

### D7 按键

`KeyMapping` 加默认修饰键、上下文、默认是不是鼠标键（构造以后链式写：`.modifier(…)`、`.context(…)`，`KeyMapping::mouse(…)`）。`default_key()` 对鼠标键返回 `-1`，旧代码不会把它当键盘键。现在的绑定同步进按键自己，`matches(&KeyInput)` 才能在界面事件里问。

设置文件：`mod_keys` 不变，另加 `mod_key_modifiers`（名字到修饰键，空的不写）。有 `mod_keys` 记录、没有修饰键记录的读成不带修饰键，这就是旧文件的样子。只改了修饰键的，两个都写。

`modkeys::on_input` 的签名不变（旧测试在用），新加 `on_input_with`，多收按着的修饰键，返回“这个键有没有被带修饰键的绑定拿走”；拿走了就不做内置动作。

重复的标记：NeoForge 26.3 的 `KeyMapping.same` 在上下文不重叠时落到最后一行 `key.equals`，仍然标成重复。规格的场景写的是不标（上下文的本意），这里照规格做，记进 `debt.md`，收尾说明里请用户定。

改绑：NeoForge 在全部松开时才定下来。这里按下普通键就定（连同按着的修饰键），只有单独按修饰键时等松开。和原来“按下就绑上”的手感一致，结果一样，记进 `debt.md`。

### D8 世界里的线框

`LevelStage` 事件带 `&mut LevelLines`，处理器调 `line(a, b, argb)`、`line_box(min, max, argb)`。客户端把每条棱变成一个始终朝着相机、宽约 2.5 像素的面片，走现有的实体顶点（自发光类别）：不透明的进 `entities`，带透明的进 `glass_entities`。这样有深度遮挡，也不受选中框 96 条的上限。一帧最多 20000 条，超出的不画、写一条警告。

放弃的做法：加新的线段管线。要改 `gfx` 和着色器，这次没有必要。

### D9 截图和试玩

菜单页的截图条件：`--ui-test` 指定的页已经显示、渲染器画了 30 帧（`in:` 的还要世界加载完）。条件写成一个纯函数，单独测。

`ui_play.rs` 是试玩视图，走真实输入（和 `window_event` 同一条路）：`ui-play:config`（标题画面、“模组”页、Mouse Tweaks 设置界面、改一项、截图）、`ui-play:world`（世界里开暂停菜单进设置界面）。配置目录用 `rmc-test-` 临时目录，不碰 `run/config`。测试用的模组直接写在各个场景测试文件里，没有放进 `crates/modtest`；线框、层事件的画面用 `--ui-test ui-demo` 看：这个视图自己往事件总线上装一个演示模组。

### D10 Mouse Tweaks

`mods/mousetweaks/src/screen.rs` 照 `ConfigScreen` 的字节码逐个数字搬。`Config` 加 `debug` 和 `save`（照 `Config.save`：八行、LF）。设置界面和手势用同一个 `Arc<Mutex<State>>`，改了马上生效。`Debug` 只存不用，原件拿它开调试日志。

`mod-config` 规格写“已有的文件不被改写”，说的是启动时读配置；关掉设置界面会写文件，这是玩家的操作。两处不矛盾，收尾说明里提一句。

## Risks / Trade-offs

- 拆 `Gui::hud` 可能改了画面 → 默认路径有逐顶点比对，展示清单 16 个视图逐张看。
- 每次输入都算当前界面 → 只是看几个字段在不在，没有订阅者时连事件都不建。
- 处理器一直取消打开，界面永远打不开 → 照原件，就是这样；游戏不卡死，玩家能去掉模组。
- 和别的会话同时改 `main.rs` → 新代码在新文件，`main.rs` 只加调用。
