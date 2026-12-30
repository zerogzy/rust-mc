# mod-particles Specification

## Purpose

模组注册粒子类型和它的样子，按 id 放模组的和原版的粒子；定义文件和贴图从 jar 读。命名和语义照原版 26.3 的 `ParticleType`、`ParticleProvider`、`SingleQuadParticle`、`ServerLevel.sendParticles`。

## Requirements

### Requirement: 注册粒子类型

模组 SHALL 能在初始化时注册粒子类型（照 `ParticleType`、`SimpleParticleType`），给出路径和“远处也显示”的标记，id 是 `<模组 id>:<路径>`；SHALL 能给自己的粒子类型注册客户端的样子（照 `RegisterParticleProvidersEvent.registerSpriteSet`）。同一个 id 的类型注册两次、同一个类型的样子注册两次、给没注册过的类型注册样子、路径不合法时，启动 SHALL 失败，报错里有模组 id 和粒子 id（或那段路径）。

#### Scenario: 注册后查得到

- **WHEN** 测试模组 `rmc_test_a` 注册了粒子 `ember` 和它的样子
- **THEN** 粒子类型表里有 `rmc_test_a:ember`，也有它的样子

#### Scenario: 类型注册两次启动失败

- **WHEN** 一个测试模组把粒子 `twice` 注册了两次
- **THEN** 建事件总线返回错误，错误里有 `twice` 和模组 id

#### Scenario: 样子没有对应的类型启动失败

- **WHEN** 一个测试模组给没注册过的 `<模组 id>:nothing` 注册样子
- **THEN** 建事件总线返回错误，错误里有 `nothing`

### Requirement: 粒子的定义和贴图从 jar 读

粒子用的贴图 SHALL 照 `assets/<命名空间>/particles/<路径>.json` 的 `textures` 按顺序读，每个 id 对应 `assets/<命名空间>/textures/particle/<路径>.png`（没写命名空间的是 `minecraft`）。模组粒子的定义文件没有、读不了、`textures` 是空的，或者某张贴图找不到时，SHALL 写一条带粒子 id 的警告，用缺失贴图，启动照常。

#### Scenario: 按定义读贴图

- **WHEN** 临时模组 jar 的 `particles/ember.json` 写着 `rmc_test_a:ember_0`、`rmc_test_a:ember_1`、`minecraft:flame`，两张自己的贴图也在 jar 里
- **THEN** `rmc_test_a:ember` 有 3 张图，顺序和定义一样，第三张是原版的火焰

#### Scenario: 没有定义文件用缺失贴图

- **WHEN** 注册了 `rmc_test_a:ghost`，jar 里没有它的定义文件
- **THEN** 有一条含 `rmc_test_a:ghost` 的警告，它有 1 张图，是缺失贴图

#### Scenario: 少一张贴图

- **WHEN** 定义里写了两张贴图，jar 里只有第一张
- **THEN** 有一条含第二张贴图名字的警告；第一张正常，第二张是缺失贴图

### Requirement: 放粒子的命令

处理器 SHALL 能交出放粒子的命令，原版的和模组的粒子都用 id 写，能带颜色。命令照 `ServerLevel.sendParticles`：数量大于 0 时放这么多个，每个的位置是中心加正态随机数 × 散布，速度参数是正态随机数 × 速度；数量是 0 时只放一个，位置就是中心，速度参数是散布 × 速度。没有“远处也显示”标记的粒子，离镜头超过 32 格的 SHALL NOT 放。id 不认识、或者没有样子的，每种只警告一次，什么都不放。

#### Scenario: 放模组的粒子

- **WHEN** 处理器交出在 (0, 65, 0) 放 5 个 `rmc_test_a:ember`、散布 0、速度 0 的命令
- **THEN** 世界里多出 5 个 `rmc_test_a:ember`，都在 (0, 65, 0)

#### Scenario: 数量是 0 时速度是给定的

- **WHEN** 交出数量 0、散布 (0, 2, 0)、速度 1 的 `rmc_test_a:ember`，它的样子把速度参数原样当速度
- **THEN** 只多出 1 个，速度是 (0, 2, 0)

#### Scenario: 放原版的粒子

- **WHEN** 交出放 3 个 `minecraft:heart` 的命令
- **THEN** 多出 3 个爱心粒子，寿命 16 刻

#### Scenario: 太远的不放

- **WHEN** 镜头在 (0, 65, 0)，交出在 (40, 65, 0) 放没有“远处也显示”标记的 `rmc_test_a:ember`，和有这个标记的 `minecraft:poof`，各 1 个
- **THEN** 只多出 `minecraft:poof`

#### Scenario: 不认识的粒子

- **WHEN** 交出放 `nomod:nothing` 的命令两次
- **THEN** 没有多出粒子，只有一条含 `nomod:nothing` 的警告，游戏照常

### Requirement: 粒子每刻的变化

样子没有自己写每刻逻辑的粒子 SHALL 照 `Particle.tick`：年龄到寿命就消失；否则竖直速度减去 0.04 × 重力，按速度移动（开了碰撞的撞到方块停下），三个方向的速度乘摩擦，落地时水平速度再乘 0.7。模组 SHALL 能换掉每刻的逻辑和大小随年龄的变化。选了按年龄换图的，第 a 刻用第 `a × (张数 − 1) / 寿命` 张（整数除法）。粒子总数最多 16384，超过时丢最早的。

#### Scenario: 重力和摩擦

- **WHEN** 一个不碰撞、重力 1、摩擦 0.5、寿命 10、速度 (1, 0, 0) 的粒子走 1 刻
- **THEN** 它移动了 (1, −0.04, 0)，速度变成 (0.5, −0.02, 0)

#### Scenario: 到寿命消失

- **WHEN** 寿命 5 的粒子走 5 刻，再走 1 刻
- **THEN** 走 5 刻时还在，第 6 刻没了

#### Scenario: 按年龄换图

- **WHEN** 有 3 张图、寿命 10、按年龄换图的粒子走到第 0、5、10 刻
- **THEN** 用的分别是第 0、1、2 张

#### Scenario: 落在地上

- **WHEN** 开了碰撞、重力 1 的粒子从石头上方 0.5 格往下掉 40 刻，寿命 100
- **THEN** 它停在石头顶面上，没有穿过去

#### Scenario: 数量有上限

- **WHEN** 放 20000 个 `rmc_test_a:ember`
- **THEN** 世界里这套粒子不超过 16384 个，留下的是后放的

### Requirement: 原版粒子的样子

下列原版粒子 SHALL 照原版的粒子类写，数值（寿命、大小、颜色、速度的换算）一样，随机的部分落在原版的范围里：`sonic_boom`、`entity_effect`、`heart`、`smoke`、`large_smoke`、`flame`、`poof`、`cloud`、`crit`、`soul`、`explosion`、`explosion_emitter`，以及 design.md D9 列出的其余的。命令里写了引擎没有做的原版粒子时按不认识处理。

#### Scenario: 音爆

- **WHEN** 在 (0, 65, 0) 放一个数量 0、散布 (0, 2, 0)、速度 1 的 `minecraft:sonic_boom`
- **THEN** 有 1 个粒子，寿命 16 刻，大小 1.5，全亮，不移动，按年龄换 16 张图

#### Scenario: 带颜色的效果粒子

- **WHEN** 放一个颜色 `0xAA0000` 的 `minecraft:entity_effect`
- **THEN** 粒子的颜色是 (170/255, 0, 0)，寿命在 8 到 40 刻之间

#### Scenario: 大爆炸冒出一串爆炸

- **WHEN** 放一个 `minecraft:explosion_emitter`，走 8 刻
- **THEN** 一共冒出 48 个 `minecraft:explosion`，都在中心 4 格以内（每个方向）

#### Scenario: 列出的都能放

- **WHEN** 对 design.md D9 列出的每个原版粒子各放 1 个，走 1 刻
- **THEN** 每个都放得出来，没有“不认识”的警告，每个都有至少一张图（`explosion_emitter` 自己不画，除外）

### Requirement: 身上的效果冒粒子

照 `LivingEntity.tickEffects`：活着的玩家和生物身上有开着粒子的效果时，每刻 SHALL 有 1/4 的概率（隐身的 1/15）冒一个粒子，身上的效果全是信标这类（`ambient`）给的时概率再乘 1/5。从这些效果里随机挑一种，位置在身体的范围里随机。粒子默认是 `minecraft:entity_effect` 加效果的颜色；注册时写了粒子的用那种。关掉粒子的效果 SHALL NOT 冒。自己和看得见的别人 SHALL 都看到。

#### Scenario: 模组效果冒自己颜色的粒子

- **WHEN** 玩家有 `bleeding`（颜色 `0xAA0000`）4000 刻，走 400 刻
- **THEN** 冒出的粒子都是颜色 `0xAA0000` 的 `minecraft:entity_effect`，数量在 60 到 140 之间，位置都在玩家身体的范围里

#### Scenario: 关掉粒子就不冒

- **WHEN** 玩家有关掉粒子的 `bleeding`，走 400 刻
- **THEN** 没有冒出粒子

#### Scenario: 用注册时写的粒子

- **WHEN** 效果 `rmc_test_a:marked` 注册时写了粒子 `rmc_test_a:ember`，玩家有它，走 100 刻
- **THEN** 冒出的都是 `rmc_test_a:ember`

#### Scenario: 生物身上的原版效果

- **WHEN** 一头牛有中毒 1000 刻，走 200 刻
- **THEN** 冒出的粒子都是 `minecraft:entity_effect`，颜色是 `0x87A363`

#### Scenario: 玩家身上的原版效果也冒

- **WHEN** 玩家有速度，走 400 刻
- **THEN** 冒出的粒子都是颜色 `0x33EBFF` 的 `minecraft:entity_effect`，数量在 60 到 140 之间

#### Scenario: 隐身和信标给的少冒

- **WHEN** 一个玩家有隐身，另一个只有 `ambient` 的速度，各走 3000 刻
- **THEN** 隐身的冒 140 到 260 个，另一个冒 100 到 200 个

#### Scenario: 别的客户端看得到

- **WHEN** 专用服务器上一个玩家有速度，另一个在旁边看 200 刻
- **THEN** 两个客户端都收到这种颜色的粒子
