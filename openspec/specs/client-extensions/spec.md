# client-extensions Specification

## Purpose

模组的客户端扩展点（`modapi::client`，名字和语义照 MC 26.3 加 NeoForge 26.3）：模组在初始化时注册按键、HUD 层、容器界面的鼠标处理器、物品提示框组件和客户端每刻处理器；按键能在按键设置页改绑并存进设置文件；HUD 层插在原版血条、饥饿条一带的层前后；模组能用画图接口画自己 jar 里的贴图和原版精灵；容器界面的鼠标事件先给模组，模组能通过容器界面接口查格子、点格子。

## Requirements

### Requirement: 模组在初始化时注册客户端内容

模组 SHALL 能在 `init` 里通过 `modapi::client` 注册按键、HUD 层、容器界面鼠标事件的处理器、提示框处理器和客户端每刻处理器。注册的内容 SHALL 随事件总线一起建好，初始化结束后不再变化。同一种处理器 SHALL 按模组列表的顺序调用，同一个模组里按注册先后调用。没有模组注册客户端内容时，HUD 层里 SHALL 只有原版的层，按键设置页 SHALL 只有内置按键。

#### Scenario: 注册的内容查得到

- **WHEN** 模组列表只有测试模组 `rmc_test_a`，它在 `init` 里注册了按键 `key.rmc_test_a.ping` 和 HUD 层 `rmc_test_a:mark`（在 `minecraft:food_level` 上面）
- **THEN** 建好以后，客户端内容里有名字是 `key.rmc_test_a.ping` 的按键和 id 是 `rmc_test_a:mark` 的层

#### Scenario: 处理器的先后

- **WHEN** 模组列表依次是 `rmc_test_a`、`rmc_test_b`；a 依次注册客户端每刻处理器 A1、A2，b 注册 B1；世界推进 1 刻
- **THEN** 调用顺序是 A1、A2、B1

#### Scenario: 没有模组注册时只有原版的

- **WHEN** 模组列表只有 `incontrol`
- **THEN** HUD 层的顺序里只有 `minecraft:player_health` 和 `minecraft:food_level`；按键设置页的条目数等于内置按键表的长度

### Requirement: 模组注册按键

照 26.3 `KeyMapping` 和 NeoForge `RegisterKeyMappingsEvent`。按键有名字（语言键）、分类（一个 id，照 `KeyMapping.Category`，标题的语言键是 `key.category.<命名空间>.<路径>`）、默认键（26.3 `InputConstants` 的键码：W 是 26、E 是 8、K 是 14、左 Shift 是 225；`-1` 是不绑）。注册的按键 SHALL 出现在按键设置页自己的分类下，能改绑；绑定 SHALL 随设置文件保存和读回。设置文件 SHALL 只写已注册的模组按键（照原版 `Options` 只写已注册的）。两个按键同名 SHALL 报错并停止启动；默认键不认识时 SHALL 当成不绑并写一条警告。

#### Scenario: 出现在按键设置里

- **WHEN** 测试模组注册按键 `key.rmc_test_a.ping`，分类 `rmc_test_a:main`，默认键 14（K）
- **THEN** 按键设置页的条目里有它，排在标题语言键是 `key.category.rmc_test_a.main` 的分类下，现在的绑定是 K

#### Scenario: 改绑以后保存读回

- **WHEN** 把 `key.rmc_test_a.ping` 改绑到 J，把设置保存到 `rmc-test-` 开头的临时目录，再从那个文件读回
- **THEN** 它的绑定是 J，内置按键的绑定和保存前一样

#### Scenario: 旧设置文件能读

- **WHEN** 读一个没有模组按键内容的设置文件（本变更之前写的）
- **THEN** 读取成功，`key.rmc_test_a.ping` 的绑定是默认的 K

#### Scenario: 没注册的名字不写回

- **WHEN** 设置文件里有 `key.gone.x` 的绑定，现在没有模组注册这个名字；读入后再保存
- **THEN** 新写的文件里没有 `key.gone.x`

#### Scenario: 默认键不认识

- **WHEN** 测试模组注册一个默认键是 99999 的按键
- **THEN** 启动成功，这个按键没有绑定，日志里有一条含这个按键名字的警告

#### Scenario: 重名

- **WHEN** 两个测试模组都注册名字是 `key.same` 的按键
- **THEN** 启动失败，报错里含有 `key.same`

### Requirement: 查询按键有没有按下

照 26.3 `KeyMapping.consumeClick`、`isDown` 和 `KeyboardHandler.keyPress`。注册按键时模组拿到这个按键的句柄。没有界面开着时，绑定的键每按下一次（长按的重复不算）SHALL 记一次点击。模组在句柄上调用 `consume_click`：有记着的点击就返回真并减一，没有就返回假。`is_down` SHALL 返回这个键现在是不是按着。有界面开着时按下 SHALL 不记点击，`is_down` 为假。

#### Scenario: 按一次消费一次

- **WHEN** 没有界面开着，按下再松开 K 一次；之后世界推进 2 刻，处理器每刻调用一次 `consume_click`
- **THEN** 第 1 刻返回真，第 2 刻返回假

#### Scenario: 一刻之内按了两次

- **WHEN** 两刻之间按下再松开 K 两次；处理器在下一刻里连续调用 `consume_click` 直到返回假
- **THEN** 返回真 2 次

#### Scenario: 界面开着不记

- **WHEN** 物品栏开着时按下再松开 K，然后关掉物品栏，世界推进 1 刻
- **THEN** `consume_click` 返回假

#### Scenario: 按着

- **WHEN** 没有界面开着，按住 K 不放
- **THEN** `is_down` 为真；松开以后为假

### Requirement: 模组注册 HUD 层

照 NeoForge `RegisterGuiLayersEvent` 的 `register`。模组 SHALL 能把一个层注册在另一个层的下面（`register_below`，插在它前面一位）或上面（`register_above`，插在它后面一位），先画的在下。能当参照的 SHALL 只有 `minecraft:player_health`、`minecraft:food_level` 和已经注册的模组层（原版先画血条再画饥饿条）。参照的名字不在其中，或者层的 id 已经注册过，SHALL 报错并停止启动，报错含那个名字。

#### Scenario: 插入位置

- **WHEN** 模组依次注册：`m:a` 在 `minecraft:food_level` 下面，`m:b` 在它上面，`m:c` 在它上面，`m:d` 在它下面
- **THEN** 层的顺序里这一段是 `m:a`、`m:d`、`minecraft:food_level`、`m:c`、`m:b`

#### Scenario: 参照模组自己的层

- **WHEN** 模组先把 `m:a` 注册在 `minecraft:food_level` 上面，再把 `m:e` 注册在 `m:a` 下面
- **THEN** 顺序是 `minecraft:food_level`、`m:e`、`m:a`

#### Scenario: 不能当参照的原版层

- **WHEN** 模组把一个层注册在 `minecraft:hotbar` 上面
- **THEN** 启动失败，报错里含有 `minecraft:hotbar`

#### Scenario: 层的 id 重复

- **WHEN** 模组两次注册 id 是 `m:a` 的层
- **THEN** 启动失败，报错里含有 `m:a`

### Requirement: HUD 层的调用

每画一帧 HUD，各层 SHALL 按顺序各调用一次：原版的血条在 `minecraft:player_health` 的位置画，饥饿条在 `minecraft:food_level` 的位置画。层拿到画图接口、这一帧的部分刻、界面的刻数、只读的玩家数据，以及左右两摞状态条现在的高度（照 NeoForge `Hud.leftHeight`、`rightHeight`）：每帧都从 39 开始，原版血条画完以后左边加上血条占的高度（只有一行心时是 10），原版饥饿条画完以后右边加 10；层拿到的是轮到它时的值。隐藏界面（F1）时模组的层 SHALL 不调用。玩家不会受伤（创造、旁观）时原版的血条和饥饿条不画、高度不加，模组的层 SHALL 照样调用。

#### Scenario: 画在饥饿条上面

- **WHEN** 测试模组在 `minecraft:food_level` 上面注册一个层，层里画一个色块；生存模式画一帧 HUD，绘制调用记下来
- **THEN** 这个色块排在饥饿条的 10 个底图之后

#### Scenario: 画在血条下面

- **WHEN** 测试模组在 `minecraft:player_health` 下面注册一个层，层里画一个色块；生存模式画一帧
- **THEN** 这个色块排在第一个心形底图之前

#### Scenario: 隐藏界面时不调用

- **WHEN** 隐藏界面以后画一帧
- **THEN** 这个层被调用 0 次

#### Scenario: 创造模式照样调用

- **WHEN** 创造模式画一帧 HUD
- **THEN** 这个层被调用 1 次，绘制调用里没有饥饿条的图

#### Scenario: 层拿到的高度

- **WHEN** 生存模式，血量上限 20、没有伤害吸收；三个层分别在 `minecraft:player_health` 下面、`minecraft:food_level` 下面、`minecraft:food_level` 上面，各记下拿到的左右高度；画一帧
- **THEN** 第一个拿到左 39、右 39；第二个拿到左 49、右 39；第三个拿到左 49、右 49

#### Scenario: 创造模式高度不加

- **WHEN** 创造模式画一帧，`minecraft:food_level` 上面的层记下拿到的高度
- **THEN** 左右都是 39

### Requirement: 护甲条

玩家会受伤、护甲值（`LivingEntity.getArmorValue`：身上穿的加上改过的属性，往下取整）大于 0 时，客户端 SHALL 照 `Hud.extractArmor` 在最上面一行心的上面 10 像素画 10 格 `hud/armor_full`、`armor_half`、`armor_empty`，画完以后左边一摞加 10（照 NeoForge 的 `minecraft:armor_level` 层，在血条之后、饥饿条之前）。护甲值是 0 时 SHALL 不画、不加。

#### Scenario: 四件盔甲

- **WHEN** 生存模式，穿着铁头盔、铁胸甲、钻石护腿、金靴子（护甲值 15），画一帧
- **THEN** 从左到右是 7 个满的、1 个半的、2 个空的；`minecraft:food_level` 上面的层拿到左 59、右 49

#### Scenario: 没有护甲

- **WHEN** 生存模式什么都不穿，或者创造模式穿着这四件，画一帧
- **THEN** 一格都不画

#### Scenario: 两行心

- **WHEN** 有 4 点伤害吸收、心排成两行，穿着这四件，画一帧
- **THEN** 护甲条在第二行心的上面

### Requirement: 画图接口

层和提示框组件 SHALL 通过同一个画图接口画：贴图文件的一块（照 26.3 `GuiGraphicsExtractor.blit`：贴图名、屏幕位置、贴图里的 u 和 v、宽高、贴图总宽高、颜色）、GUI 精灵、文字、色块；能查文字宽度和界面的宽高。坐标是界面缩放以后的像素。贴图 SHALL 按命名空间找：`minecraft` 从原版 jar，别的从对应模组 jar 的 `assets/<命名空间>/`。找不到的贴图 SHALL 不画，写一条警告（同一个名字只写一次），不崩。

#### Scenario: 模组贴图的一块

- **WHEN** 测试 jar 里有 256×256 的 `assets/rmc_test_a/textures/gui/icons.png`；层画它的一块：屏幕位置 (10, 20)，u 为 9、v 为 0，宽高 9×9，贴图总宽高 256×256
- **THEN** 画布上多一个从 (10, 20) 到 (19, 29) 的四边形，取的是这张图 x 在 9 到 18、y 在 0 到 9 的那一块

#### Scenario: 原版精灵

- **WHEN** 层画精灵 `minecraft:hud/food_full`，位置 (5, 5)，宽高 9×9
- **THEN** 画布上多一个从 (5, 5) 到 (14, 14) 的四边形，用的是原版 `hud/food_full` 精灵在图集里的那一块

#### Scenario: 找不到的贴图

- **WHEN** 层画两次 `rmc_test_a:textures/gui/none.png`（jar 里没有）
- **THEN** 画布上没有多出四边形，日志里含这个名字的警告只有 1 条

#### Scenario: 文字宽度

- **WHEN** 层查 `x10` 的文字宽度，再在 (0, 0) 画这段文字
- **THEN** 查到的宽度等于画出来的字形四边形的总宽

### Requirement: 容器界面的鼠标事件

照 NeoForge `ScreenEvent` 的 `MouseButtonPressed.Pre`、`MouseButtonReleased.Pre`、`MouseDragged.Pre`、`MouseScrolled.Post`。容器界面（物品栏、箱子、工作台这类带格子的界面）开着时：按下、松开、按着键移动 SHALL 在界面自己处理之前触发，处理器取消以后界面 SHALL 不再处理这一下；滚轮 SHALL 在界面自己没有用掉这次滚动时触发，不能取消。事件带鼠标位置、键（照 26.3 `MouseButtonInfo`：1 左、2 中、3 右）、Shift 是否按着，滚轮事件带滚动量。别的界面 SHALL 不触发。

#### Scenario: 按下先到模组

- **WHEN** 物品栏开着，第 3 格有 5 个圆石，手上是空的；测试模组订阅按下事件并记下来；在第 3 格上按下左键
- **THEN** 处理器收到 1 次，键是 1，位置在第 3 格里；之后手上有 5 个圆石

#### Scenario: 取消以后界面不处理

- **WHEN** 同上，但处理器取消了按下事件
- **THEN** 手上还是空的，第 3 格还是 5 个圆石

#### Scenario: 拖动

- **WHEN** 物品栏开着，按住右键把鼠标从第 3 格移到第 4 格
- **THEN** 拖动事件至少触发 1 次，键是 3

#### Scenario: 界面用掉的滚轮不触发

- **WHEN** 创造模式物品栏停在一个物品多于一屏的物品页，鼠标在物品网格上滚动一格
- **THEN** 滚轮事件触发 0 次，物品网格滚动了

#### Scenario: 界面没用掉的滚轮触发

- **WHEN** 物品栏开着，鼠标在第 3 格上滚动一格
- **THEN** 滚轮事件触发 1 次，带的滚动量和滚轮方向一致

#### Scenario: 别的界面不触发

- **WHEN** 暂停菜单开着时按下左键
- **THEN** 处理器收到 0 次

### Requirement: 容器界面接口

鼠标事件 SHALL 带一个容器界面接口，照 26.3 `AbstractContainerScreen`、`AbstractContainerMenu`、`Slot`。能查：格子总数；一个位置下面是哪一格；一格里的物品；手上拿的物品；一格最多能放几个这种物品；这种物品能不能放进这一格；这一格是不是玩家物品栏的；是不是只出不进的结果格；是不是模组不该碰的格子（创造模式的物品网格、摧毁格）。能做：点一格（点击键的编号照 `AbstractContainerMenu.clicked` 的 `buttonNum`，0 是左键、1 是右键；Shift 是否按着），结果 SHALL 和玩家用鼠标点这一格一样；取消这一次右键拖的"松手才平分"。

#### Scenario: 点一格等于鼠标点

- **WHEN** 物品栏界面，第 3 格有 5 个圆石，手上是空的；模组调用"左键点第 3 格"
- **THEN** 手上有 5 个圆石，第 3 格空了

#### Scenario: 按着 Shift 点一格

- **WHEN** 箱子界面，物品栏第 3 格有 5 个圆石，箱子是空的；模组调用"按着 Shift 左键点第 3 格"
- **THEN** 箱子的第一格有 5 个圆石，物品栏第 3 格空了

#### Scenario: 查格子的种类

- **WHEN** 工作台界面
- **THEN** 结果格"只出不进"为真、"玩家物品栏的"为假；物品栏的格子"只出不进"为假、"玩家物品栏的"为真

#### Scenario: 位置下面是哪一格

- **WHEN** 物品栏界面，查第 3 格中心的位置，再查界面外面的一个位置
- **THEN** 第一次返回 3，第二次返回空

#### Scenario: 创造模式的物品网格不该碰

- **WHEN** 创造模式物品栏停在物品页，查物品网格里的一格
- **THEN** "不该碰"为真

### Requirement: 提示框组件

照 NeoForge `RenderTooltipEvent.GatherComponents` 和 26.3 `ClientTooltipComponent`。容器界面里鼠标指着物品、要画提示框时 SHALL 触发收集事件，带这个物品和 Shift 是否按着；处理器 SHALL 能在文字行后面追加组件。组件报自己的宽和高，画的时候拿到左上角的位置。提示框内容区的宽 SHALL 取文字行和各组件里最宽的，高 SHALL 加上各组件的高；组件 SHALL 按追加的先后从上到下排在文字行下面。

#### Scenario: 追加一个组件

- **WHEN** 测试模组给每个物品追加一个宽 40、高 9 的组件；鼠标指着一个只有一行名字、名字宽度小于 40 的物品
- **THEN** 提示框内容区宽 40、高 19（名字一行高 10，加组件的 9）；组件的左上角在内容区顶部往下 12（名字行下面留 2）

#### Scenario: 组件的先后

- **WHEN** 两个处理器先后各追加一个组件：A 高 9，B 高 7；指着只有一行名字的物品
- **THEN** A 的顶在内容区顶部往下 12，B 的顶在往下 21，内容区高 26

#### Scenario: 没有追加时不变

- **WHEN** 没有处理器追加组件
- **THEN** 提示框的位置和大小与只画文字行时一样

#### Scenario: 处理器看得到物品和 Shift

- **WHEN** 按着 Shift 指着一个面包
- **THEN** 处理器收到的物品是面包，Shift 为真

### Requirement: 客户端每刻事件

照 NeoForge `ClientTickEvent.Post`。进了世界以后，世界每走一刻 SHALL 触发一次，在这一刻的世界更新和玩家每刻事件之后。处理器拿到只读的玩家数据：饥饿值、饱和度、消耗度、血量、血量上限、主手和副手的物品、会不会受伤、身上有没有某个效果。按键用注册时拿到的句柄查。

#### Scenario: 每刻一次

- **WHEN** 测试模组订阅并计数，世界推进 5 刻
- **THEN** 计数是 5

#### Scenario: 读到玩家数据

- **WHEN** 玩家饥饿值 17、饱和度 5.0、消耗度 1.5、血量 12，主手拿着面包；世界推进 1 刻
- **THEN** 处理器读到饥饿值 17、饱和度 5.0、消耗度 1.5、血量 12，主手物品是面包

#### Scenario: 在玩家每刻事件之后

- **WHEN** 测试模组同时订阅玩家每刻事件和客户端每刻事件，各记下调用；世界推进 1 刻
- **THEN** 记录里玩家每刻事件在前，客户端每刻事件在后
