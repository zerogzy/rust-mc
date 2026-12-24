# appleskin Specification

## Purpose

试点模组 AppleSkin 3.0.10（模组 id `appleskin`，26.3 NeoForge 版）移植成 Rust 模组以后的行为：饥饿条上的饱和度外框和消耗度进度条、手上食物能恢复的饥饿和血量预览（闪烁）、食物的提示框。数值照这个版本 jar 里的字节码，配置项都取默认值；贴图从 `run/mods/` 里它的 jar 读。

## Requirements

### Requirement: AppleSkin 在模组列表里

游戏的模组列表 SHALL 含有 id 为 `appleskin` 的模组（照 AppleSkin 3.0.10+mc26.3 移植，配置项都取默认值），整份列表能通过启动检查。贴图和语言 SHALL 从 `run/mods/` 里它的 jar 读。本能力里"图标图"指 `appleskin:textures/icons.png`，按 256×256 取样。

#### Scenario: 列表里有 AppleSkin

- **WHEN** 读取游戏的模组列表并用它建事件总线
- **THEN** 其中有且只有一个 id 为 `appleskin` 的模组，启动检查通过

#### Scenario: 图标图从 jar 读到

- **WHEN** `run/mods/` 里有 AppleSkin 的 jar，取贴图 `appleskin:textures/icons.png`
- **THEN** 取到了，没有"找不到贴图"的警告

### Requirement: AppleSkin 的 HUD 层

AppleSkin SHALL 照 `HUDOverlayHandler.register` 的先后注册 6 个 HUD 层，命名空间都是 `appleskin`：`health_offset` 在 `minecraft:player_health` 下面，`food_offset` 在 `minecraft:food_level` 下面，`health_restored` 在 `minecraft:player_health` 上面，`hunger_restored` 在 `minecraft:food_level` 上面，`saturation_level` 在 `minecraft:food_level` 上面，`exhaustion_level` 在 `minecraft:food_level` 下面。

#### Scenario: 层的顺序

- **WHEN** 只装 `appleskin`，读 HUD 层的顺序
- **THEN** 依次是 `appleskin:health_offset`、`minecraft:player_health`、`appleskin:health_restored`、`appleskin:food_offset`、`appleskin:exhaustion_level`、`minecraft:food_level`、`appleskin:saturation_level`、`appleskin:hunger_restored`

### Requirement: HUD 叠加的显示条件

照 `HUDOverlayHandler$Overlay.shouldRenderOverlay` 和各子类。四种叠加（饱和度、消耗度、饥饿预览、血量预览）SHALL 只在玩家会受伤时画；创造、旁观模式 SHALL 都不画。

#### Scenario: 创造模式不画

- **WHEN** 创造模式，饥饿值 20、饱和度 5.0、消耗度 2.0，画一帧 HUD
- **THEN** 绘制调用里没有用到图标图的

#### Scenario: 生存模式画

- **WHEN** 生存模式，同样的数值，画一帧 HUD
- **THEN** 绘制调用里有用到图标图的

### Requirement: 饱和度外框

照 `HUDOverlayHandler.drawSaturationOverlay`（增量为 0、不透明度 1）。饱和度 SHALL 画成饥饿图标上的外框：把饱和度夹在 0 到 20 之间记为 s，从右数前 ⌈s÷2⌉ 个图标各画一块 9×9 的图标图，v 为 0；第 i 个的 u 看 e = s÷2 − i：e ≥ 1 取 27，e > 0.5 取 18，e > 0.25 取 9，否则取 0。从右数第 i 个饥饿图标（i 从 0 起）的位置是 x = 界面宽÷2 + 91 − 9 − 8i，y = 界面高 − 39。

#### Scenario: 饱和度 5.0

- **WHEN** 界面大小 320×240，生存模式，饥饿值 20、饱和度 5.0，手上是空的，画一帧
- **THEN** `appleskin:saturation_level` 层画了 3 块图标图：(242, 201) u 为 27，(234, 201) u 为 27，(226, 201) u 为 9；v 都是 0，大小都是 9×9

#### Scenario: 饱和度 0

- **WHEN** 饥饿值 10、饱和度 0，手上是空的，画一帧
- **THEN** `appleskin:saturation_level` 层没有画

#### Scenario: 饱和度 1.0

- **WHEN** 界面大小 320×240，生存模式，饥饿值 20、饱和度 1.0，手上是空的，画一帧
- **THEN** 画了 1 块：(242, 201)，u 为 9

### Requirement: 消耗度进度条

照 `HUDOverlayHandler.drawExhaustionOverlay`。消耗度 SHALL 画成饥饿条后面的一条：比例 = 消耗度 ÷ 4.0，夹在 0 到 1；宽 = 比例 × 81 取整；在 x = 界面宽÷2 + 91 − 宽、y = 界面高 − 39 画图标图的一块，u 为 81 − 宽，v 为 18，大小是 宽×9，不透明度 0.75。它在 `minecraft:food_level` 下面，SHALL 先于饥饿图标画。

#### Scenario: 消耗度 2.0

- **WHEN** 界面大小 320×240，生存模式，消耗度 2.0，画一帧
- **THEN** `appleskin:exhaustion_level` 层画了 1 块图标图：位置 (211, 201)，u 为 41，v 为 18，大小 40×9，不透明度 0.75；它排在饥饿条的底图之前

#### Scenario: 消耗度超过上限

- **WHEN** 界面大小 320×240，生存模式，消耗度 6.0，画一帧
- **THEN** 画的那一块宽 81，位置 (170, 201)，u 为 0

### Requirement: 闪烁

照 `HUDOverlayHandler.onClientTick`、`resetFlash`。每个客户端刻：闪烁值加上 方向 × 0.125；到 1.5 及以上方向变成向下，到 −0.5 及以下方向变成向上；预览用的不透明度 = 闪烁值夹在 0 到 1 之间 × 0.65。手上没有能吃的食物时，画 HUD SHALL 把闪烁值清成 0、方向设成向上。

#### Scenario: 一个周期里的几个点

- **WHEN** 生存模式、饥饿值 14，主手拿着面包；先画一帧，再推进客户端刻，分别在推进了 4、8、12、20、24 刻以后读预览的不透明度
- **THEN** 依次是 0.325、0.65、0.65、0.325、0

#### Scenario: 没拿食物时清零

- **WHEN** 推进 8 刻以后把主手换成圆石，画一帧，再换回面包，画一帧
- **THEN** 这一帧里预览的不透明度是 0

### Requirement: 手上食物的饥饿和饱和度预览

照 `HeldFoodCache.query`、`HungerOverlay.render`、`drawHungerOverlay`、`SaturationOverlay.render`。主手的物品是食物而且玩家现在能吃（饥饿值不到 20，或者这种食物随时能吃）时 SHALL 画预览；主手不行时看副手。饥饿预览：吃完以后的饥饿值 m = 现在的加上食物的，夹在 0 到 20；从第 ⌊现在÷2⌋ 个到第 ⌈m÷2⌉ − 1 个图标，各先画空图标（不透明度是闪烁的 0.25 倍），再画满的或半个的（2i + 1 等于 m 时是半个），不透明度是闪烁的。食物带有害效果时 SHALL 用带 `_hunger` 的那套精灵。饱和度预览：增量 = 食物的饱和度，但饱和度加增量超过 m 时取 m − 现在的饱和度；按增量再画一遍饱和度外框，从第 ⌊现在的饱和度÷2⌋ 个开始，不透明度是闪烁的。

#### Scenario: 饥饿值 14 拿着面包

- **WHEN** 界面大小 320×240，生存模式，饥饿值 14、饱和度 2.0，主手拿着面包（饥饿 5、饱和度 6.0），闪烁的不透明度是 0.325，画一帧
- **THEN** `appleskin:hunger_restored` 层在 x = 186、178、170（y 都是 201）各画一个 `minecraft:hud/food_empty`（不透明度 0.08125），再依次画 `minecraft:hud/food_full`、`minecraft:hud/food_full`、`minecraft:hud/food_half`（不透明度 0.325）
- **AND** `appleskin:saturation_level` 层先画现在的饱和度（(242, 201)，u 为 27，不透明度 1），再画增量：x = 234、226、218 各一块，u 都是 27，不透明度 0.325

#### Scenario: 吃饱了不预览

- **WHEN** 饥饿值 20，主手拿着面包，画一帧
- **THEN** `appleskin:hunger_restored` 层没有画

#### Scenario: 随时能吃的食物

- **WHEN** 饥饿值 20、饱和度 0，主手拿着金苹果（饥饿 4、饱和度 9.6，随时能吃），画一帧
- **THEN** `appleskin:saturation_level` 层画了增量的外框（至少 1 块，不透明度是闪烁的）

#### Scenario: 主手不是食物时看副手

- **WHEN** 饥饿值 14，主手拿着圆石，副手拿着面包，画一帧
- **THEN** `appleskin:hunger_restored` 层画了 3 组图标，和主手拿面包时一样

#### Scenario: 带有害效果的食物

- **WHEN** 饥饿值 14，主手拿着腐肉，画一帧
- **THEN** 饥饿预览用的精灵是 `minecraft:hud/food_empty_hunger`、`minecraft:hud/food_full_hunger`、`minecraft:hud/food_half_hunger` 里的

### Requirement: 血量预览

照 `HealthOverlay`、`shouldShowEstimatedHealth`、`FoodHelper.getEstimatedHealthIncrement`、`drawHealthOverlay`。饥饿值不到 18、身上没有中毒、凋零、生命恢复，而且手上的食物吃了以后估算能回血时，SHALL 在血条上画预览：从第 ⌊⌈现在的血量⌉÷2⌋ 颗到第 ⌈吃完的血量÷2⌉ − 1 颗心，各先画心形底图（不透明度是闪烁的 0.25 倍），再画满的或半颗的（2i + 1 等于 ⌈吃完的血量⌉ 时是半颗），不透明度是闪烁的。估算的回血量照 `getEstimatedHealthIncrement(int, float, float)` 一步步算（每 4.0 消耗度扣 1 饱和度，饱和度没了扣 1 饥饿值；饥饿值 18、19 时每回 1 点加 6.0 消耗度），吃完的血量不超过上限。

#### Scenario: 饥饿值 13 拿着面包

- **WHEN** 界面大小 320×240，生存模式，血量 10（上限 20），饥饿值 13、饱和度 0、消耗度 0，主手拿着面包，闪烁的不透明度是 0.325，画一帧（从左数第 i 颗心在 x = 界面宽÷2 − 91 + 8i，y = 界面高 − 39）
- **THEN** 估算回血 5，`appleskin:health_restored` 层在 x = 109、117、125（y 都是 201）各画一个 `minecraft:hud/heart/container`（不透明度 0.08125），再依次画 `minecraft:hud/heart/full`、`minecraft:hud/heart/full`、`minecraft:hud/heart/half`（不透明度 0.325）

#### Scenario: 吃完到不了 18 不预览

- **WHEN** 血量 10，饥饿值 10，主手拿着面包，画一帧
- **THEN** `appleskin:health_restored` 层没有画

#### Scenario: 饥饿值已经 18 不预览

- **WHEN** 血量 10，饥饿值 18，主手拿着面包，画一帧
- **THEN** `appleskin:health_restored` 层没有画

#### Scenario: 没受伤不预览

- **WHEN** 血量 20（满），饥饿值 13，主手拿着面包，画一帧
- **THEN** `appleskin:health_restored` 层没有画

### Requirement: 食物提示框

照 `TooltipOverlayHandler.gatherTooltips`、`FoodTooltip`、`FoodTooltipRenderer`。鼠标指着食物时，提示框文字行下面 SHALL 多一个组件：高 20；宽 = max(饥饿图标数 × 9, 饱和度图标数 × 7) + 2，饥饿图标数 = ⌈饥饿÷2⌉，饱和度图标数 = ⌈饱和度÷2⌉。第一行从右往左画饥饿图标（最右一个在 x +（图标数 − 1）× 9），第 k 个（从右数，k 从 0 起）在饥饿 > 2k + 1 时是满的、等于 2k + 1 时是半个；第二行在 y + 10，从右往左画 7×7 的饱和度图标，取图标图 v 为 27 的一行，u 看 e =（饱和度 − 2k）÷2：e ≥ 1 取 21，e > 0.5 取 14，e > 0.25 取 7，e > 0 取 0。不是食物的物品 SHALL 不加组件。

#### Scenario: 面包

- **WHEN** 鼠标指着面包（饥饿 5、饱和度 6.0），提示框组件的左上角是 (x, y)
- **THEN** 组件宽 29、高 20；第一行在 (x + 18, y)、(x + 9, y) 各有一个不透明的 `minecraft:hud/food_full`，在 (x, y) 有一个不透明的 `minecraft:hud/food_half`；第二行在 (x + 14, y + 10)、(x + 7, y + 10)、(x, y + 10) 各画一块 7×7 的图标图，u 都是 21，v 是 27

#### Scenario: 苹果

- **WHEN** 鼠标指着苹果（饥饿 4、饱和度 2.4）
- **THEN** 组件宽 20、高 20；第一行在 (x + 9, y)、(x, y) 各有一个不透明的 `minecraft:hud/food_full`；第二行在 (x + 7, y + 10) 画 u 为 21 的一块，在 (x, y + 10) 画 u 为 0 的一块

#### Scenario: 不是食物

- **WHEN** 鼠标指着圆石
- **THEN** 提示框里没有多出组件，大小和只有文字行时一样

#### Scenario: 不用按 Shift

- **WHEN** 不按 Shift，鼠标指着面包
- **THEN** 组件照样有（默认配置 `showFoodValuesInTooltipAlways` 为真）
