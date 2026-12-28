# mod-screens Specification

## Purpose

模组做自己的界面：控件、自己画、按键、打开和关闭；登记设置界面，玩家从“模组”页打开。命名和语义照原版 26.3 的 `Screen`、`Button`、`CycleButton`、`StringWidget`，和 NeoForge 26.3 的 `IConfigScreenFactory`。最小的一版，够写一个设置界面。试点是 Mouse Tweaks 2.31 的 `ConfigScreen`。

场景里的测试模组是 `rmc_test_ui`，它的界面 `rmc_test_ui:panel` 在初始化时放：(10, 40) 起 100×20 的按钮“按我”、(10, 64) 起 150×20 的循环按钮“颜色”（值依次是红、绿、蓝，开始是红）、(10, 10) 的文字“面板”。

## Requirements

### Requirement: 打开和关闭模组界面

模组 SHALL 能在任何客户端事件的处理器里打开自己的界面（照 `Minecraft.setScreen`）。显示前 SHALL 调它的初始化，给出界面的宽高；窗口大小变了 SHALL 清掉控件重新初始化。按 Esc SHALL 调它的关闭方法，默认是回到打开它之前的那个界面，没有就回到游戏；界面能写明 Esc 不关。界面不再显示时 SHALL 调一次它的移除方法（照 `removed`）。

#### Scenario: 初始化拿到大小

- **WHEN** 界面大小是 427×240，打开 `rmc_test_ui:panel`
- **THEN** 初始化调了一次，拿到的宽高是 427、240，界面上有 3 个控件

#### Scenario: Esc 回到上一个界面

- **WHEN** 从暂停菜单打开 `rmc_test_ui:panel`，按 Esc
- **THEN** 当前界面是 `minecraft:menu/pause`，移除方法调了一次

#### Scenario: Esc 回到游戏

- **WHEN** 在世界里没有界面时打开 `rmc_test_ui:panel`，按 Esc
- **THEN** 没有界面开着

#### Scenario: 不让 Esc 关

- **WHEN** 打开写明 Esc 不关的界面，按 Esc
- **THEN** 它还是当前界面，移除方法没有调

#### Scenario: 大小变了

- **WHEN** `rmc_test_ui:panel` 开着，界面大小变成 320×240
- **THEN** 初始化又调了一次，拿到 320、240，界面上还是 3 个控件

### Requirement: 模组界面暂停游戏

在世界里打开模组界面时，世界 SHALL 照界面自己的说法暂停或不暂停（照 `isPauseScreen`，默认暂停）。

#### Scenario: 默认暂停

- **WHEN** 在世界里打开 `rmc_test_ui:panel`，过 10 刻的时间
- **THEN** 世界没有走刻

#### Scenario: 不暂停

- **WHEN** 在世界里打开写明不暂停的界面，过 10 刻的时间
- **THEN** 世界走了 10 刻

### Requirement: 按钮、循环按钮和文字

界面 SHALL 能放按钮、循环按钮（照 `CycleButton`）和文字。左键点按钮 SHALL 做它的动作并放点击声；不可用的按钮 SHALL NOT 有反应。循环按钮的字 SHALL 是“名字: 值”（照 `options.generic_value` 的译文），左键点换到下一个值，按着 Shift 点换到上一个，滚轮往下换下一个、往上换上一个，头尾相接，每次换值调一次它的回调。Tab SHALL 按先后换选中的控件，回车或空格 SHALL 等于点选中的控件。

#### Scenario: 点按钮

- **WHEN** 在 (20, 50) 按下左键
- **THEN** “按我”的动作做了一次

#### Scenario: 右键不算

- **WHEN** 在 (20, 50) 按下右键
- **THEN** “按我”的动作没有做

#### Scenario: 不可用的按钮

- **WHEN** “按我”标成不可用，在 (20, 50) 按下左键
- **THEN** 动作没有做

#### Scenario: 循环按钮往后

- **WHEN** 左键点“颜色”三次
- **THEN** 回调依次收到绿、蓝、红，英文界面下按钮的字最后是 `颜色: 红`

#### Scenario: 循环按钮往前

- **WHEN** 按着 Shift 左键点“颜色”一次
- **THEN** 回调收到蓝

#### Scenario: 滚轮换值

- **WHEN** 鼠标在“颜色”上，滚轮往下一格，再往上一格
- **THEN** 回调依次收到绿、红

#### Scenario: 键盘操作

- **WHEN** 按 Tab 再按回车
- **THEN** “按我”的动作做了一次

### Requirement: 界面自己画和处理输入

界面 SHALL 能自己画内容，画在背景和控件上面；能处理控件没用掉的按键、打字和鼠标输入，返回用掉没有；每客户端刻 SHALL 调一次它的每刻方法。背景照原版：标题画面上是全景图加模糊，世界里是模糊的世界，再盖一层菜单底纹。

#### Scenario: 自己画的在控件上面

- **WHEN** 界面在自己的画法里画一个色块，画一帧
- **THEN** 色块在三个控件之后画

#### Scenario: 收到按键

- **WHEN** 界面开着，按 K
- **THEN** 界面的按键方法收到键码 14，一次

#### Scenario: 每刻

- **WHEN** 界面开着，过了 5 刻的时间
- **THEN** 它的每刻方法调了 5 次

### Requirement: 设置界面的登记和模组页

模组 SHALL 能登记一个设置界面（照 `IConfigScreenFactory`）；一个模组登记两次时 SHALL 启动失败，报错里含有模组 id。标题画面和暂停菜单 SHALL 有“模组”按钮，打开的页按模组列表的先后列出装着的模组；登记了设置界面的那一行点了打开它的设置界面，没登记的那一行不可用。从设置界面关掉 SHALL 回到这一页。

#### Scenario: 列出模组

- **WHEN** 装着两个模组，只有第二个登记了设置界面，打开“模组”页
- **THEN** 有两行，先后和模组列表一样，第一行不可用，第二行可用

#### Scenario: 打开再关掉

- **WHEN** 从标题画面进“模组”页，点第二行，再按 Esc
- **THEN** 点了以后当前界面是它的设置界面，按 Esc 后当前界面是 `minecraft:menu/mods`

#### Scenario: 登记两次

- **WHEN** 测试模组 `rmc_test_ui` 登记两次设置界面
- **THEN** 启动失败，报错里含有 `rmc_test_ui`

### Requirement: Mouse Tweaks 的设置界面

Mouse Tweaks SHALL 登记设置界面，内容、位置、文字照 2.31 的 `yalter.mousetweaks.ConfigScreen`。打开时 SHALL 重读一次配置文件；改一项 SHALL 马上影响手势；关掉时 SHALL 把八项写进 `MouseTweaks.cfg`。

#### Scenario: 控件的位置和文字

- **WHEN** 界面大小是 427×240，语言是英文，配置是默认值，打开设置界面
- **THEN** 标题是 `Mouse Tweaks Options`；八个循环按钮的字依次是 `RMB Tweak: ON`、`Wheel Tweak: ON`、`LMB Tweak With Item: ON`、`LMB Tweak Without Item: ON`、`Wheel Tweak Search Order: Last to First`、`Scroll Direction: Down to Push, Up to Pull`、`Scroll Scaling: Multiple Wheel Clicks Move Multiple Items`、`Debug Mode: OFF`；`RMB Tweak` 在 (58, 40)、150×20，`Scroll Direction` 在 (58, 112)、310×20；`Done` 在 (113, 213)、200×20

#### Scenario: 改了马上生效

- **WHEN** 把 `Wheel Tweak` 点成 `OFF`，不关界面，直接问手势用的配置
- **THEN** 滚轮手势是关的

#### Scenario: 关掉时写文件

- **WHEN** 配置文件是默认值，打开设置界面，把 `RMB Tweak` 点成 `OFF`、`Scroll Direction` 点一次，点 `Done`
- **THEN** 回到上一个界面；文件里 `RMBTweak=0`、`WheelScrollDirection=1`，其余六项是默认值

#### Scenario: 打开时重读文件

- **WHEN** 游戏启动以后把文件里的 `WheelTweak` 改成 0，再打开设置界面
- **THEN** `Wheel Tweak` 的字是 `Wheel Tweak: OFF`

### Requirement: 自己画格子的界面

自己画物品格子的模组界面 SHALL 能：知道按下的键绑着物品栏的哪个动作（关物品栏、丢出、换副手、快捷栏第几格）；拿到一叠物品提示框里的几行字；画一件能转的立体物品；说自己画底纹，这时客户端 MUST NOT 再铺菜单的底纹。

#### Scenario: 改过的键也认得

- **WHEN** 玩家把快捷栏第 3 格改绑到 R，在模组界面里按 R
- **THEN** 界面收到的动作是快捷栏第 3 格

#### Scenario: 自己画底纹

- **WHEN** 打开一个说自己画底纹的界面
- **THEN** 画面上没有客户端铺的那层底纹

### Requirement: 菜单界面里打字

模组的菜单界面 SHALL 能说自己的输入框正在哪里打字；打字时按下的字母 SHALL NOT 当成快捷键（关界面、换格子），按 Ctrl+V 时 SHALL 拿得到剪贴板里的字，输入法正在拼的字 SHALL 交给它。

#### Scenario: 名字里有 E

- **WHEN** 在邮筒的附言里打一个 e
- **THEN** 界面还开着，附言里多了一个 e
