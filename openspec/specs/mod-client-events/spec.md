# mod-client-events Specification

## Purpose

模组订阅客户端事件：界面、每刻、HUD 层、世界渲染阶段，带优先级；注册带修饰键、冲突上下文、默认是鼠标键的按键。命名和语义照 NeoForge 26.3 的 `ScreenEvent`、`ClientTickEvent`、`RenderGuiLayerEvent`、`RegisterGuiLayersEvent`、`VanillaGuiLayers`、`RenderLevelStageEvent`、`KeyModifier`、`KeyConflictContext`。

“界面”指打开以后截住输入的东西：标题画面和暂停菜单的每一页、容器界面、告示牌、聊天框、死亡画面、地图、老模块的各种界面、模组自己的界面。同一时刻只有最上面的一个是当前界面。事件里的界面有名字：菜单页是 `minecraft:menu/<页名>`（例如 `minecraft:menu/pause`），容器界面是 `minecraft:container`，模组界面是它自己的 id。坐标都是界面缩放以后的像素。

## Requirements

### Requirement: 客户端事件的先后和取消

模组 SHALL 能在初始化时带优先级订阅客户端事件。同一个事件的处理器 SHALL 先按优先级，同一优先级按模组在列表里的位置，同一个模组按注册先后调用。能取消的事件被取消以后，后面的处理器 SHALL NOT 再调用。

#### Scenario: 按优先级

- **WHEN** 模组 a 用 `Normal`、`Last` 各注册一个客户端每刻处理器，排在后面的模组 b 用 `First`、`Normal` 各注册一个，发一次事件
- **THEN** 调用先后是 b 的 `First`、a 的 `Normal`、b 的 `Normal`、a 的 `Last`

#### Scenario: 取消以后不再调

- **WHEN** 两个处理器订阅按键按下（之前），`Early` 的那个取消事件，`Normal` 的那个记次数，发一次事件
- **THEN** 事件是取消的，`Normal` 的那个调了 0 次

### Requirement: 打开和关闭界面的事件

当前界面要换成另一个时 SHALL 先发“打开”（带旧界面和新界面的名字，照 `ScreenEvent.Opening`），没被取消再对旧界面发“关闭”（照 `ScreenEvent.Closing`）。界面关掉、没有新界面时 SHALL 只发“关闭”。打开事件被取消时新界面 SHALL NOT 显示。处理器 SHALL 能把要打开的换成一个模组界面。菜单里换一页也算换界面。

#### Scenario: 打开暂停菜单

- **WHEN** 世界里没有界面，打开暂停菜单
- **THEN** 收到一次“打开”，旧界面是空的，新界面是 `minecraft:menu/pause`；没有“关闭”

#### Scenario: 换一页

- **WHEN** 从暂停菜单点进设置页
- **THEN** 依次收到“打开”（旧 `minecraft:menu/pause`、新 `minecraft:menu/options`）和“关闭”（`minecraft:menu/pause`）

#### Scenario: 关掉

- **WHEN** 在暂停菜单按 Esc 回到游戏
- **THEN** 收到一次“关闭”（`minecraft:menu/pause`），没有“打开”

#### Scenario: 取消打开

- **WHEN** 处理器取消新界面是 `minecraft:menu/options` 的“打开”，玩家从暂停菜单点进设置页
- **THEN** 当前界面还是 `minecraft:menu/pause`，没有收到“关闭”

#### Scenario: 换成模组界面

- **WHEN** 处理器把 `minecraft:menu/options` 换成模组界面 `rmc_test_ui:panel`，玩家从暂停菜单点进设置页
- **THEN** 当前界面是 `rmc_test_ui:panel`

### Requirement: 界面初始化的事件

界面打开后第一次显示前，和窗口大小或界面缩放变了以后，SHALL 发初始化之前、之后两个事件（照 `ScreenEvent.Init`）。之后的事件里 SHALL 能往任何界面上加按钮、循环按钮和文字，它们画在界面上面，点击先给它们；重新初始化时 SHALL 先清掉上次加的。模组界面的初始化之前事件被取消时，SHALL NOT 调它的初始化，之后的事件照常发。

#### Scenario: 往暂停菜单上加按钮

- **WHEN** 处理器在 `minecraft:menu/pause` 初始化之后加一个 (4, 4)、60×20 的按钮，打开暂停菜单，在 (10, 10) 按下左键
- **THEN** 按钮的动作做了一次，暂停菜单还开着

#### Scenario: 大小变了重来

- **WHEN** 上面的暂停菜单开着，界面从 427×240 变成 320×240
- **THEN** 又发一次初始化之前、之后，事件里的大小是 320×240，加上去的按钮只有一个

#### Scenario: 取消初始化

- **WHEN** 处理器取消模组界面 `rmc_test_ui:panel` 的初始化之前事件，打开它
- **THEN** 界面的初始化没有调，界面上没有控件，之后的事件收到一次

### Requirement: 画界面的事件

每帧画当前界面时 SHALL 先发画之前、再画、再发画之后的事件（照 `ScreenEvent.Render`），带画图接口、鼠标位置和一刻里的进度。画之前被取消时这个界面这一帧 SHALL NOT 画，画之后的事件照常发。

#### Scenario: 先后

- **WHEN** 处理器在画之前画一个红色块，在画之后画一个绿色块，画一帧模组界面 `rmc_test_ui:panel`
- **THEN** 画的先后是红色块、界面的内容、绿色块

#### Scenario: 取消以后不画

- **WHEN** 处理器取消 `minecraft:menu/pause` 的画之前事件，画一帧
- **THEN** 菜单的控件一个都没画，画之后的事件收到一次

### Requirement: 界面里的按键和打字事件

有界面开着时，键盘按下、松开、打出字 SHALL 先发之前的事件（带 26.3 键码、是不是按着 Shift、Ctrl、Alt；打字的带字符），被取消时界面 SHALL NOT 处理。界面没用掉时 SHALL 再发之后的事件。内置界面的输入框正在打字，或者这个键让界面换了，算用掉了；内置界面的其余情况算没用掉。

#### Scenario: 取消按键

- **WHEN** 处理器取消键码 41（Esc）的按下，在暂停菜单按 Esc
- **THEN** 暂停菜单还开着

#### Scenario: 模组界面用掉的键

- **WHEN** 模组界面对 K 返回“用掉了”，对 J 返回“没用掉”，依次按 K、J
- **THEN** 之前的事件收到 K 和 J，之后的事件只收到 J

#### Scenario: 正在打字

- **WHEN** 新建世界页的名字框正在打字，按 R
- **THEN** 之前的事件收到一次按键和一次字符 `r`，之后的事件都没有收到

#### Scenario: 松开

- **WHEN** 在暂停菜单按下再松开 K，K 没有让界面换
- **THEN** 松开之前、之后的事件各收到一次，键码是 14

### Requirement: 所有界面的鼠标事件

有界面开着时，鼠标按下、松开、拖动、滚轮 SHALL 先发之前的事件，被取消时界面 SHALL NOT 处理。按下、松开、拖动处理完 SHALL 再发之后的事件，按下和松开的带“界面用掉没有”；滚轮的之后事件 SHALL 只在界面没用掉时发。拖动带上次以来的位移。按键编号照 26.3：1 左、2 中、3 右。容器界面上，这些事件 SHALL 先于原有的容器界面鼠标事件。

#### Scenario: 暂停菜单也收到

- **WHEN** 暂停菜单开着，在 (5, 6) 按下左键
- **THEN** 之前、之后的事件各收到一次，界面是 `minecraft:menu/pause`，按键是 1，位置是 (5, 6)

#### Scenario: 取消按下

- **WHEN** 处理器取消按下，玩家点暂停菜单的“选项”按钮
- **THEN** 当前界面还是 `minecraft:menu/pause`，之后的事件没有收到

#### Scenario: 用掉没有

- **WHEN** 模组界面 `rmc_test_ui:panel` 开着，先点它的按钮，再点空白处
- **THEN** 两次之后的事件里，“用掉了”依次是真、假

#### Scenario: 拖动的位移

- **WHEN** 在模组界面上 (10, 10) 按下左键，移到 (14, 11)，再移到 (15, 15)
- **THEN** 收到两次拖动，位移依次是 (4, 1)、(1, 4)，按键是 1

#### Scenario: 没按着不算拖动

- **WHEN** 界面开着，没有按着鼠标键，移动鼠标
- **THEN** 没有收到拖动

#### Scenario: 容器界面里先后

- **WHEN** 同一个模组订阅了新的按下事件和原有的容器界面按下事件，在打开的箱子界面里按下左键
- **THEN** 两个都收到一次，新的在前；新的被取消时，原有的收不到

### Requirement: 客户端每刻的两个事件

客户端每刻 SHALL 在这一刻的开头发一次之前事件、末尾发一次之后事件（照 `ClientTickEvent.Pre`、`Post`），每秒 20 次。标题画面和暂停时 SHALL 照发。事件 SHALL 说明在不在世界里、是不是暂停；在世界里时能读玩家数据。原有的 `on_client_tick` 不变，只在世界走刻时发。

#### Scenario: 标题画面

- **WHEN** 不在世界里，过了 5 刻的时间
- **THEN** 之前、之后各收到 5 次，“在世界里”是假，没有玩家数据；`on_client_tick` 收到 0 次

#### Scenario: 暂停

- **WHEN** 世界暂停着，过了 3 刻的时间
- **THEN** 之前、之后各收到 3 次，“暂停”是真；`on_client_tick` 收到 0 次

#### Scenario: 世界里的先后

- **WHEN** 世界走一刻，同一个模组订阅了之前、玩家每刻、`on_client_tick`、之后四种事件
- **THEN** 依次收到之前、玩家每刻、`on_client_tick`、之后，各一次

### Requirement: 原版的每一层都能当锚点

模组 SHALL 能把 HUD 层插在任何一个原版层的上面或下面，和插在所有层的最上面、最下面（照 `RegisterGuiLayersEvent` 的 `registerAbove`、`registerBelow`、`registerAboveAll`、`registerBelowAll`）。原版层的 id 和先后 SHALL 和 26.3 的 `VanillaGuiLayers` 一样，共 24 个。锚点不存在或 id 重复时 SHALL 启动失败，报错里含有那个 id。原有的两个注册方法和它们看到的顺序表不变。

#### Scenario: 顺序表

- **WHEN** 没有模组注册，查完整的层顺序
- **THEN** 有 24 个，第一个是 `minecraft:camera_overlays`，第二个是 `minecraft:crosshair`，最后一个是 `minecraft:subtitle_overlay`，`minecraft:hotbar` 紧挨在 `minecraft:player_health` 前面

#### Scenario: 插在快捷栏上面

- **WHEN** 模组把层 `rmc_test_ui:bar` 插在 `minecraft:hotbar` 上面，画一帧 HUD
- **THEN** 完整顺序里它紧跟在 `minecraft:hotbar` 后面，它画在快捷栏之后、血条之前

#### Scenario: 最上面和最下面

- **WHEN** 模组把 `rmc_test_ui:top` 插在最上面、`rmc_test_ui:bottom` 插在最下面
- **THEN** 完整顺序的最后一个是 `rmc_test_ui:top`，第一个是 `rmc_test_ui:bottom`

#### Scenario: 锚点不存在

- **WHEN** 模组用新方法把层插在 `minecraft:no_such_layer` 上面
- **THEN** 启动失败，报错里含有 `minecraft:no_such_layer`

### Requirement: HUD 层画之前和之后的事件

每一帧 SHALL 对每个 HUD 层先发画之前、画完发画之后的事件（照 `RenderGuiLayerEvent`），带层的 id 和画图接口，原版层和模组层都发。画之前被取消时这一层 SHALL NOT 画，也不发画之后。隐藏界面（F1）时 SHALL 照样对每一层发（照 `GuiLayerManager.renderInner`）；这时原版的层 SHALL 只画 `minecraft:sleep_overlay`，用新方法插的模组层照样调用，用旧方法插的仍不调用。没有隐藏界面、也没有新的层和处理器时，画面 SHALL 和以前逐个顶点一样。

#### Scenario: 取消快捷栏

- **WHEN** 处理器取消 `minecraft:hotbar` 的画之前事件，画一帧生存模式的 HUD
- **THEN** 快捷栏没有画，`minecraft:hotbar` 的画之后没有收到，血条照常画

#### Scenario: 取消准星

- **WHEN** 处理器取消 `minecraft:crosshair` 的画之前事件，画一帧
- **THEN** 这一帧的准星标记是关的

#### Scenario: 每一层都发

- **WHEN** 处理器订阅画之前和画之后，画一帧生存模式的 HUD
- **THEN** 两种事件各收到 24 次，层的先后和完整顺序一样

#### Scenario: 隐藏界面

- **WHEN** 按 F1 隐藏界面，画一帧
- **THEN** 画之前和画之后各收到 24 次，层的先后和完整顺序一样；快捷栏、血条没有画，准星标记是关的

#### Scenario: 隐藏界面时的模组层

- **WHEN** 模组用新方法在快捷栏上面插一层，用旧方法在饥饿条上面插一层，按 F1 隐藏界面，画一帧
- **THEN** 新方法插的那层调用了一次，旧方法插的那层没有调用，两层的画之前、画之后都收到

#### Scenario: 隐藏界面时的相机叠加

- **WHEN** 玩家身上着火、又冻出了冰霜，第一人称，按 F1 隐藏界面，画一帧
- **THEN** 眼前的火画了，冰霜没有画；不隐藏时两样都画

#### Scenario: 没有人订阅

- **WHEN** 没有模组用新的方法注册层或订阅层事件，同一个玩家状态画一帧 HUD
- **THEN** 画出来的顶点和加这个功能之前一样

### Requirement: 带修饰键的按键

模组按键 SHALL 能带一个修饰键 Ctrl、Shift 或 Alt（照 `KeyModifier`），默认值由模组写明，玩家能在按键设置页改：先按住修饰键再按别的键，绑成组合；只按一下修饰键再松开，绑成那个修饰键本身。带修饰键的按键 SHALL 只在修饰键按着时记点击；同一个键上有修饰键按着的绑定时，SHALL 只有它们算，不带修饰键的和内置的动作不做。松开修饰键时，用着它的按键 SHALL 标成没按着。绑定 SHALL 存进设置文件，旧设置文件照常读。

#### Scenario: Ctrl 加 K

- **WHEN** 按键默认是 Ctrl+K，按住左 Ctrl 再按 K
- **THEN** 记一次点击，标成按着

#### Scenario: 没按修饰键

- **WHEN** 按键默认是 Ctrl+K，只按 K
- **THEN** 没有点击

#### Scenario: 带修饰键的优先

- **WHEN** 两个按键分别绑 K 和 Ctrl+K，按住 Ctrl 按 K
- **THEN** 只有 Ctrl+K 的那个记了点击

#### Scenario: 松开修饰键

- **WHEN** 按住 Ctrl 和 K，再松开 Ctrl，K 还按着
- **THEN** 绑 Ctrl+K 的按键不是按着的

#### Scenario: 改绑成组合

- **WHEN** 在按键设置页点一个模组按键，按住左 Shift 再按 G
- **THEN** 它绑成 Shift+G，按钮上的字是 `SHIFT + G`

#### Scenario: 改绑成修饰键本身

- **WHEN** 在按键设置页点一个模组按键，按下左 Shift 再松开
- **THEN** 它绑成左 Shift，不带修饰键

#### Scenario: 保存读回

- **WHEN** 把默认是 K 的按键改成 Alt+J，保存设置再读回
- **THEN** 它还是 Alt+J，别的模组按键是默认值

#### Scenario: 旧设置文件

- **WHEN** 读一份没有修饰键记录、模组按键绑着 J 的旧设置文件，这个按键默认是 Ctrl+K
- **THEN** 能读，它绑着 J，不带修饰键

### Requirement: 默认是鼠标键的按键

模组按键的默认值 SHALL 可以是鼠标键（照 `KeyMapping` 的 `InputConstants.Type.MOUSE`），编号照 26.3：1 左、2 中、3 右、4 和 5 是侧键。

#### Scenario: 默认中键

- **WHEN** 按键默认是鼠标键 2，世界里按下鼠标中键
- **THEN** 记一次点击，按键设置页上它的字是“中键”的译文

### Requirement: 世界渲染阶段的事件

在世界里的每一帧 SHALL 按 26.3 的先后各发一次八个阶段的事件（照 `RenderLevelStageEvent` 的子类：`AfterSky`、`AfterOpaqueBlocks`、`AfterOpaqueFeatures`、`AfterTranslucentFeatures`、`AfterTranslucentBlocks`、`AfterTranslucentParticles`、`AfterWeather`、`AfterLevel`），带相机位置和一刻里的进度。处理器 SHALL 能用世界坐标画线段和方框，颜色带透明度；被方块挡住的部分看不见。没有处理器时 SHALL NOT 多画任何东西。

#### Scenario: 阶段的先后

- **WHEN** 处理器订阅阶段事件，画一帧
- **THEN** 依次收到八个阶段，各一次，相机位置都一样

#### Scenario: 画一个方框

- **WHEN** 处理器在 `AfterTranslucentBlocks` 画从 (1, 64, 1) 到 (2, 65, 2) 的红色方框
- **THEN** 这一帧多了 12 条棱的面片，端点减去相机位置后落在方框的 8 个角上，颜色是红色

#### Scenario: 没有人订阅

- **WHEN** 没有模组订阅阶段事件，画一帧
- **THEN** 线框的面片是 0 个

### Requirement: 菜单页的截图自测

`--ui-test <页名> --out <文件>` 和 `--ui-test in:<页名> --out <文件>` SHALL 在那一页显示以后截一张图、存到文件、退出，退出码是 0。模组界面 SHALL 也能这样截图。

#### Scenario: 标题画面的按键页

- **WHEN** 运行 `client.exe --offscreen --ui-test keys --out a.png`
- **THEN** 程序自己退出，退出码 0，`a.png` 是按键设置页

#### Scenario: 暂停时的页

- **WHEN** 运行 `client.exe --offscreen --ui-test in:pause --out b.png`
- **THEN** 程序自己退出，退出码 0，`b.png` 是世界上面的暂停菜单

### Requirement: 按键的上下文和重复标记

模组按键 SHALL 能写明用在哪里：到处、只在界面里、只在游戏里（照 `KeyConflictContext`），默认是到处。按键设置页里，两个按键 SHALL 照 `KeyMapping.same` 和 `hasKeyModifierConflict` 标成重复：上下文有重叠时，键一样，而且修饰键一样，或者用得上游戏里、其中一个不带修饰键；一个的修饰键就是另一个绑的键时也算。上下文不重叠时，键一样就算，不看修饰键。内置动作算“只在游戏里”、不带修饰键。界面里的按键事件 SHALL 能问一个模组按键是不是对上了这次按键：键和修饰键都对，而且上下文不是“只在游戏里”。

#### Scenario: 上下文不重叠也算重复

- **WHEN** K 上没有绑内置动作，两个模组按键都绑 K，一个“只在界面里”，一个“只在游戏里”，打开按键设置页
- **THEN** 两行都标成重复

#### Scenario: 上下文不重叠时不看修饰键

- **WHEN** 两个模组按键一个绑 K、“只在界面里”，一个绑 Ctrl+K、“只在游戏里”，打开按键设置页
- **THEN** 两行都标成重复

#### Scenario: 不重叠时修饰键和键撞上不算

- **WHEN** 两个模组按键一个绑左 Ctrl、“只在界面里”，一个绑 Ctrl+K、“只在游戏里”，这两个键都没有绑内置动作，打开按键设置页
- **THEN** 两行都没有标成重复

#### Scenario: 到处的和别的都重叠

- **WHEN** 两个模组按键都绑 K，一个“到处”，一个“只在界面里”，打开按键设置页
- **THEN** 两行都标成重复

#### Scenario: 界面里对上按键

- **WHEN** 三个按键都绑 K，上下文分别是到处、只在界面里、只在游戏里，在暂停菜单按 K，处理器逐个问对上没有
- **THEN** 依次是真、真、假

### Requirement: 按下攻击键和使用键的事件

在世界里没有开界面时按下攻击键或使用键，SHALL 在引擎处理之前触发 `InteractionKeyMappingTriggered`（照 NeoForge `InputEvent.InteractionKeyMappingTriggered`），带着是哪个键。取消了的这一下，引擎 SHALL NOT 挖、打或使用，直到松开都不算按着。旁观时和手被模组占着时 SHALL NOT 触发。

#### Scenario: 取消攻击

- **WHEN** 处理器取消攻击键的事件，玩家对着石头按住攻击键 20 刻
- **THEN** 石头没有开始挖

#### Scenario: 不取消照常

- **WHEN** 处理器只记下事件、不取消，创造玩家对着石头点一下攻击键
- **THEN** 事件恰好一次，石头挖掉了

### Requirement: 提交自己的几何

每帧画世界时 SHALL 触发 `SubmitCustomGeometry`（照 NeoForge `SubmitCustomGeometryEvent`），处理器能提交方块模型（可以乘上一个颜色）、带颜色的四边形和世界里的字。没有处理器时 SHALL NOT 多做事。

#### Scenario: 半透明的四边形

- **WHEN** 处理器提交一个不透明度一半的四边形和一个不透明的
- **THEN** 前者进半透明那一遍，后者进不透明那一遍，颜色和位置照给的

### Requirement: 每刻事件里读世界

在世界里时，`ClientTickPre`、`ClientTickPost` SHALL 能让处理器读方块、预演放置，并拿到物品栏的一份拷贝；预演 SHALL NOT 改变世界和物品栏。

#### Scenario: 预演不改世界

- **WHEN** 处理器在 `ClientTickPost` 里把一格改成石头
- **THEN** 世界里那一格不变
