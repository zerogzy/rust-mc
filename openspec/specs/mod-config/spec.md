# mod-config Specification

## Purpose

模组声明自己的配置项，游戏在配置目录里生成、读取、改正配置文件，格式和规则照 NeoForge 26.3 的 `ModConfigSpec` 和 FML 的 `ConfigTracker`。四个试点模组（AppleSkin、Waddles、Mouse Tweaks、Carry On）的配置项从文件读。

## Requirements

### Requirement: 声明配置项

照 NeoForge `ModConfigSpec.Builder` 和 `ModContainer.registerConfig`。模组 SHALL 能在 `init` 里声明配置项：布尔、整数、长整数、双精度数、字符串、枚举、列表，带默认值，可以带范围、允许的值、注释，可以分成多级分类；声明后拿到能随时读的句柄。加载之前读到的 SHALL 是默认值。声明有错（重名、默认值不在范围里、空白注释、注释没有用在任何配置项上）时 SHALL 启动失败，报错里含有模组 id 和出错的配置项名。

#### Scenario: 没加载时是默认值

- **WHEN** 测试模组声明布尔项 `enabled`（默认 true）和范围 0～10 的整数项 `count`（默认 3），建好以后没有加载配置
- **THEN** 句柄读到 true 和 3，没有写任何文件

#### Scenario: 默认值超出范围

- **WHEN** 测试模组声明范围 0～10、默认值 11 的整数项 `count`
- **THEN** 启动失败，报错里含有 `rmc_test_a` 和 `count`

#### Scenario: 重名的配置项

- **WHEN** 测试模组在同一个分类里声明两次 `enabled`
- **THEN** 启动失败，报错里含有 `rmc_test_a` 和 `enabled`

#### Scenario: 没用上的注释

- **WHEN** 测试模组写了一条注释，后面没有声明配置项就结束
- **THEN** 启动失败，报错里含有 `rmc_test_a`

### Requirement: 配置文件名

照 FML `ModConfig.defaultConfigName` 和 `ConfigTracker.registerConfig`。没有指定名字时，文件名 SHALL 是 `<模组 id>-<类型小写>.toml`，类型有 `client`、`local`、`synced`；模组 SHALL 能自己指定文件名。两份配置用同一个文件名时 SHALL 启动失败，报错里含有这个文件名和登记它的模组 id。

#### Scenario: 默认的文件名

- **WHEN** 测试模组 `rmc_test_a` 各登记一份 client 和 local 类型的配置，不指定名字，然后加载
- **THEN** 配置目录里有 `rmc_test_a-client.toml` 和 `rmc_test_a-local.toml`

#### Scenario: 自己指定的文件名

- **WHEN** 测试模组登记 local 类型的配置，指定文件名 `other-common.toml`，然后加载
- **THEN** 配置目录里有 `other-common.toml`，没有 `rmc_test_a-local.toml`

#### Scenario: 文件名冲突

- **WHEN** 两个测试模组都登记文件名 `same.toml`
- **THEN** 启动失败，报错里含有 `same.toml`、`rmc_test_a` 和 `rmc_test_b`

### Requirement: 生成默认的配置文件

照 `ConfigTracker.setupConfigFile` 和 night-config 的 `TomlWriter`。加载时文件不存在，SHALL 建好目录并按默认值写出文件：按声明的顺序；分类是表，表里缩进一个 tab；注释每行以 `#` 开头接原文；有范围的项在注释后面加 ` Default: ` 和 ` Range: ` 两行，枚举加 `Allowed Values: `；换行用系统的。

#### Scenario: 写出的内容

- **WHEN** 测试模组声明分类 `general`，里面依次是布尔项 `enabled`（默认 true，注释 `Turn it on`）、范围 0.0～1.0 的双精度项 `alpha`（默认 0.65，注释 `How strong`）、字符串列表 `names`（默认 `a`、`b`，没有注释）；在空目录里加载
- **THEN** 文件按行依次是 `[general]`、`<tab>#Turn it on`、`<tab>enabled = true`、`<tab>#How strong`、`<tab># Default: 0.65`、`<tab># Range: 0.0 ~ 1.0`、`<tab>alpha = 0.65`、`<tab>names = ["a", "b"]`

#### Scenario: 只有一头的范围

- **WHEN** 测试模组声明最小 1、没有上限的整数项 `limit`（默认 10）；在空目录里加载
- **THEN** 文件里有一行 `# Range: > 1`

#### Scenario: 写出来的文件再读不改动

- **WHEN** 加载一次生成默认文件，再用同样的模组重新建一次并加载
- **THEN** 文件内容和第一次的一样，目录里没有备份文件

### Requirement: 读配置文件

照 `ConfigTracker.loadConfig`。配置 SHALL 在启动时读一次，句柄读到文件里的值；正确的文件 SHALL NOT 被改写。

#### Scenario: 读到改过的值

- **WHEN** 生成默认文件后，把 `count = 3` 改成 `count = 7`，重新建一次并加载
- **THEN** 句柄读到 7；文件内容不变，没有备份

#### Scenario: 值的先后不影响

- **WHEN** 文件里两个配置项的先后和声明的相反，各自的注释都在，然后加载
- **THEN** 两个句柄读到文件里的值，文件内容不变

### Requirement: 改正不合法的值

照 `ModConfigSpec.correct`。文件能解析但有不合法的地方时，SHALL 先备份、再改正、写回，并写一条含文件名的警告：有范围的数字超出时改成最近的边界；其他不合法的值改成默认值；列表去掉不合格的元素；缺的项加上默认值；不认识的项删掉；注释被改过的恢复。合法的值 SHALL 保留。

#### Scenario: 超出范围的数字

- **WHEN** 文件里范围 0～10 的 `count` 写成 99，同一个文件里的 `enabled` 写成 false，然后加载
- **THEN** 句柄读到 10 和 false；文件里是 `count = 10` 和 `enabled = false`

#### Scenario: 类型不对

- **WHEN** 文件里 `count` 写成 `"many"`，然后加载
- **THEN** 句柄读到默认值 3，文件里是 `count = 3`

#### Scenario: 列表里有坏元素

- **WHEN** 文件里字符串列表 `names` 写成 `["a", 5, "c"]`，然后加载
- **THEN** 句柄读到 `a`、`c`，文件里是 `names = ["a", "c"]`

#### Scenario: 缺项和多余的项

- **WHEN** 文件里没有 `count`，多了一项 `unknown = 1`，然后加载
- **THEN** 句柄读到 3；文件里有 `count = 3`，没有 `unknown`

#### Scenario: 改之前有备份

- **WHEN** 文件里 `count` 写成 99，然后加载
- **THEN** 目录里有 `rmc_test_a-client-1.toml.bak`，内容和加载之前的文件一样

#### Scenario: 备份最多五份

- **WHEN** 连续 6 次把 `count` 依次写成 91、92、93、94、95、96 并各加载一次
- **THEN** 备份有 `-1` 到 `-5` 五个，`-1` 里是 96，`-5` 里是 92

### Requirement: 读不懂的配置文件

照 `ConfigTracker.loadConfig` 的 `ParsingException` 分支。文件不是合法的 toml 时，SHALL 写一条含文件名的警告，备份原文件，按默认值重新生成。配置目录或文件写不了时 SHALL 启动失败，报错里含有文件名。

#### Scenario: 坏文件重建

- **WHEN** 配置文件的内容是 `[general`，然后加载
- **THEN** 句柄读到默认值；文件是默认内容；`-1` 备份的内容是 `[general`

#### Scenario: 写不了

- **WHEN** 配置目录的路径上已经有一个同名的普通文件，然后加载
- **THEN** 加载返回错误，里面含有配置文件名

### Requirement: 自己格式的配置文件

模组 SHALL 能登记一个回调，在加载配置时拿到配置目录的路径，自己读写别的格式的文件。回调 SHALL 在 toml 配置都读完以后按注册顺序各调一次。

#### Scenario: 回调拿到目录

- **WHEN** 测试模组声明布尔项 `enabled`，再登记回调，回调里记下目录和 `enabled` 的值；文件里 `enabled` 是 false，然后加载
- **THEN** 回调调了 1 次，记下的是这个配置目录和 false

### Requirement: 客户端的配置目录

客户端 SHALL 在模组初始化以后、进世界之前从 `run/config/` 加载配置；命令行参数 `--config <目录>` SHALL 换成别的目录，后面没有给目录时启动失败。

#### Scenario: 换配置目录

- **WHEN** 命令行是 `--config <临时目录>`
- **THEN** 解析出的配置目录是这个临时目录；没有这个参数时是 `run/config`

#### Scenario: 没给目录

- **WHEN** 命令行最后一个参数是 `--config`
- **THEN** 解析返回错误，里面含有 `--config`

### Requirement: AppleSkin 的配置

照 AppleSkin 3.0.10 的 `ModConfig`。`appleskin-client.toml` SHALL 有分类 `client` 和其中的 9 项：`showFoodValuesInTooltip`、`showFoodValuesInTooltipAlways`、`showSaturationHudOverlay`、`showFoodValuesHudOverlay`、`showFoodValuesHudOverlayWhenOffhand`、`showFoodExhaustionHudUnderlay`、`showFoodHealthHudOverlay`、`showVanillaAnimationsOverlay`（默认都是 true）、`maxHudOverlayFlashAlpha`（默认 0.65，范围 0.0～1.0）。每项 SHALL 控制对应的画法。

#### Scenario: 默认文件

- **WHEN** 只装 AppleSkin，在空目录里加载
- **THEN** `appleskin-client.toml` 里 `client` 表按上面的顺序有这 9 项和默认值，每项上面有 jar 里的注释

#### Scenario: 关掉饱和度外框

- **WHEN** `showSaturationHudOverlay` 是 false，玩家饱和度 10、饥饿 20
- **THEN** 不画饱和度外框，消耗度进度条照画

#### Scenario: 关掉消耗度进度条

- **WHEN** `showFoodExhaustionHudUnderlay` 是 false，玩家消耗度 2.0
- **THEN** 不画消耗度进度条，饱和度外框照画

#### Scenario: 提示框只在按着 Shift 时有

- **WHEN** `showFoodValuesInTooltipAlways` 是 false，给苹果收集提示框内容
- **THEN** 没按 Shift 时没有食物组件，按着 Shift 时有

#### Scenario: 闪烁的最大不透明度

- **WHEN** `maxHudOverlayFlashAlpha` 是 0.2，玩家饥饿 10、主手拿面包，推进足够的刻数让闪烁走完一个来回
- **THEN** 食物预览画出来的不透明度最大是 0.2

### Requirement: Waddles 的配置

照 Waddles 0.15.0 的 `ConfigurationHandler`。`waddles-local.toml` SHALL 有分类 `general` 和其中的 `dropFish`（默认 false）、`dropExp`（默认 true）、`darkostoDefault`（默认 false）。`darkostoDefault` 打开时，没有特殊名字的企鹅 SHALL 用 `darkosto` 贴图。

#### Scenario: 默认文件

- **WHEN** 只装 Waddles，在空目录里加载
- **THEN** `waddles-local.toml` 里 `general` 表按上面的顺序有这 3 项和默认值，每项上面有 jar 里的注释

#### Scenario: 打开 darkostoDefault

- **WHEN** `darkostoDefault` 是 true
- **THEN** 没有名字的成年和幼年企鹅都用 `waddles:textures/entity/penguin/darkosto.png`；名字是 `waddles` 的成年企鹅用 `adelie.png`

### Requirement: Mouse Tweaks 的配置

照 Mouse Tweaks 2.31 的 `Config`。配置文件 SHALL 是配置目录里的 `MouseTweaks.cfg`，每行 `键=值`，值是整数。文件不存在时 SHALL 按固定顺序写出 8 项默认值；已有的文件 SHALL NOT 被改写；缺的键和不是整数的值当默认值。每项 SHALL 控制对应的操作。

#### Scenario: 默认文件

- **WHEN** 只装 Mouse Tweaks，在空目录里加载
- **THEN** `MouseTweaks.cfg` 依次是 `RMBTweak=1`、`LMBTweakWithItem=1`、`LMBTweakWithoutItem=1`、`WheelTweak=1`、`WheelSearchOrder=1`、`WheelScrollDirection=0`、`ScrollItemScaling=0`、`Debug=0` 八行，换行是 LF

#### Scenario: 关掉滚轮

- **WHEN** 文件里 `WheelTweak=0`，在箱子界面里对着一格有物品的格子滚一下滚轮
- **THEN** 没有点任何格子；同样的操作在默认配置下会挪动物品

#### Scenario: 滚轮方向反过来

- **WHEN** 文件里 `WheelScrollDirection=1`，对着箱子里的一格往下滚一下
- **THEN** 做的事和默认配置下往上滚一下一样

#### Scenario: 坏值用默认值，文件不动

- **WHEN** 文件内容只有一行 `RMBTweak=abc`，然后加载
- **THEN** 右键拖着放照常有效；文件内容还是那一行

### Requirement: Carry On 的配置文件

照 Carry On 2.12.4 的 `CarryConfig`。SHALL 有两个文件：`carryon-client.toml`（`facePlayer`、`rotateEntitiesSideways`、`renderArms`、`modelOverrides`）和 `carryon-common.toml`（分类 `settings`、`whitelist`、`blacklist`、`customPickupConditions`），配置项、顺序、默认值、范围、注释照 jar。引擎没有对应逻辑的配置项照样写进文件、照样校验，改了没有效果。

#### Scenario: 默认的客户端文件

- **WHEN** 只装 Carry On，在空目录里加载
- **THEN** `carryon-client.toml` 没有表，4 项依次是 false、false、true 和 3 个元素的 `modelOverrides`

#### Scenario: 默认的通用文件

- **WHEN** 只装 Carry On，在空目录里加载
- **THEN** `carryon-common.toml` 依次有 `settings`（25 项）、`whitelist`（3 项）、`blacklist`（3 项）、`customPickupConditions`（2 项）；`maxDistance` 上面的注释依次是 `#General Settings`、`#Maximum distance from where Blocks and Entities can be picked up`、`# Default: 2.5`、`# Range: 0.0 ~ 1.7976931348623157E308`

### Requirement: Carry On 配置的效果

搬运的数值 SHALL 从 `carryon-common.toml` 的 `settings` 取，默认值下搬运的行为和加配置之前一样；`carryon-client.toml` 的前三项 SHALL 控制画法。没有装 Carry On 或没有加载配置时按默认值。

#### Scenario: 搬得多远

- **WHEN** `maxDistance` 是 1.0，玩家潜行空手右键 2 格外的箱子
- **THEN** 没有搬起来；默认配置下同样的操作能搬起来

#### Scenario: 多大的动物

- **WHEN** `maxEntityWidth` 是 0.5，生存模式玩家潜行空手右键一只成年羊
- **THEN** 没有搬起来；默认配置下能搬起来

#### Scenario: 不许摞

- **WHEN** `stackableEntities` 是 false，玩家搬着一只鸡右键一只羊
- **THEN** 鸡还在手上

#### Scenario: 摞几只

- **WHEN** `maxEntityStackLimit` 是 2，一只羊上面已经摞着一只鸡，玩家搬着另一只鸡右键这只羊
- **THEN** 第二只鸡还在手上

#### Scenario: 方块的重量倍数

- **WHEN** `blockSlownessMultiplier` 是 0.0，玩家搬着一个装满的箱子
- **THEN** 移动速度的倍数是 0.85，和搬着空箱子一样

#### Scenario: 创造模式不减速

- **WHEN** `slownessInCreative` 是 false，创造模式玩家搬着一个装满的箱子
- **THEN** 移动速度的倍数是 1.0

#### Scenario: 搬着东西也能打

- **WHEN** `hitWhileCarrying` 是 true，玩家搬着一个箱子打一只羊
- **THEN** 羊掉血；默认配置下羊不掉血

#### Scenario: 不画手臂姿势

- **WHEN** `renderArms` 是 false，玩家搬着一个箱子
- **THEN** 第三人称模型的手臂姿势和没搬东西时一样

#### Scenario: 正面朝着玩家

- **WHEN** `facePlayer` 是 true，玩家搬着一个熔炉
- **THEN** 熔炉的画法比默认配置多绕竖轴转 180 度
