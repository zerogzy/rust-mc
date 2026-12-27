# carryon Specification

## Purpose

试点模组 Carry On 2.12.4（模组 id `carryon`，26.3 NeoForge 版）移植成 Rust 模组以后的客户端行为：搬着方块、动物时第一人称和第三人称的画法、玩家模型的手臂姿势、Carry On 的按键和搬起看按键。画法照这个版本 jar 里的字节码，配置项取默认值；搬运的逻辑还在引擎里，经标明"遗留"的衔接读搬着什么、判断能不能搬。

## Requirements

### Requirement: Carry On 在模组列表里

游戏的模组列表 SHALL 有 `carryon`（Carry On 2.12.4，26.3 版的手工移植，搬运的逻辑和画法都在模组里），默认不装，写进 `--mods` 才装。它的语言文件从 `run/mods/` 里的 jar 读；jar 不在时 SHALL 照常启动。

#### Scenario: 列表里有 Carry On

- **WHEN** 查游戏的模组列表
- **THEN** 里面有 id 是 `carryon` 的模组

#### Scenario: 不放 jar 也能启动

- **WHEN** 模组目录是空的，带 `--mods carryon` 启动
- **THEN** 启动成功，日志里有一条同时含 `carryon` 和 `2.12.4` 的警告

### Requirement: Carry On 的按键

照 `CarryOnKeybinds#registerKeybinds`。模组 SHALL 注册按键 `key.carry.desc`，分类 `carryon:key.carry.category`，默认键 225（左 Shift，和原版潜行键的默认值相同）。

#### Scenario: 出现在按键设置里

- **WHEN** 模组列表里有 `carryon`，打开按键设置页
- **THEN** 条目里有 `key.carry.desc`，排在标题语言键是 `key.category.carryon.key.carry.category` 的分类下，绑定是左 Shift

### Requirement: 搬起的条件看按键

照 `CarryOnCommonClient#checkForKeybinds` 和 `PickupHandler#canCarryGeneral` 里的 `keyPressed`：Carry On 的按键绑着时，SHALL 按着这个键才能搬起；按键解绑时，SHALL 改看玩家是不是在潜行。搬起的其余条件、放下、搬着时的限制 SHALL 和本变更之前一样。

#### Scenario: 默认设置下潜行右键搬起

- **WHEN** 生存模式，两手空着，按住左 Shift（玩家在潜行），右键一个箱子
- **THEN** 箱子那一格空了，玩家搬着一个箱子

#### Scenario: 不按键搬不起来

- **WHEN** 两手空着，不按任何键，右键一个箱子
- **THEN** 箱子还在原处，玩家没有搬着东西

#### Scenario: 改绑以后只潜行搬不起来

- **WHEN** 把 `key.carry.desc` 改绑到 R；两手空着，潜行着右键一个箱子
- **THEN** 箱子还在原处，玩家没有搬着东西

#### Scenario: 改绑以后按新键搬起

- **WHEN** 把 `key.carry.desc` 改绑到 R；两手空着，不潜行，按住 R 右键一个箱子
- **THEN** 箱子那一格空了，玩家搬着一个箱子

#### Scenario: 解绑以后看潜行

- **WHEN** 把 `key.carry.desc` 解绑；两手空着，潜行着右键一个箱子
- **THEN** 箱子那一格空了，玩家搬着一个箱子

### Requirement: 第一人称的画法

照 `ClientEvents#renderHand`、`CarriedObjectRender#drawBlock` 和 `CarryRenderHelper#setupBlockTransformations`。搬着方块、第一人称时，主手和副手的画手事件 SHALL 都取消，并各画一遍抱着的方块：画的是这个方块对应物品的模型，显示场合 `NONE`。变换是事件给的变换依次乘：缩放 2.5；平移 (0, -0.5, -1.0)；箱子类（jar 的 `isChest`）绕 Y 转 180° 再绕 X 转 -8°，别的方块绕 X 转 8°。搬着动物时两只手的事件 SHALL 也取消，动物画在胸前。没搬东西时 SHALL 不取消、不画。

#### Scenario: 搬着熔炉

- **WHEN** 玩家搬着一个熔炉，主手的画手事件给的变换是 P
- **THEN** 事件被取消；记录到 1 次物品模型的绘制：熔炉、显示场合 `NONE`、矩阵等于 P × 缩放(2.5) × 平移(0, -0.5, -1.0) × 绕 X 转(8°)

#### Scenario: 搬着箱子

- **WHEN** 玩家搬着一个箱子，主手的画手事件给的变换是 P
- **THEN** 记录到的矩阵等于 P × 缩放(2.5) × 平移(0, -0.5, -1.0) × 绕 Y 转(180°) × 绕 X 转(-8°)

#### Scenario: 两只手各画一遍

- **WHEN** 玩家搬着一个熔炉，第一人称画一帧
- **THEN** 主手和副手的事件都被取消，物品模型的绘制一共 2 次，两次的矩阵一样

#### Scenario: 搬着动物

- **WHEN** 玩家搬着一只羊，第一人称画一帧
- **THEN** 两只手的事件都被取消，这一帧有这只羊的实体绘制

#### Scenario: 没搬东西

- **WHEN** 玩家没有搬着东西，第一人称画一帧
- **THEN** 两只手的事件都没有被取消，没有记录到 Carry On 的绘制

### Requirement: 第三人称的层

照 `CarryingItemRenderLayer`。模组 SHALL 给玩家模型注册层 `carryon:carrying_item`。搬着方块时，层画这个方块对应物品的模型，显示场合 `NONE`；变换是层进入时的变换依次乘：绕 Z 转 180°；缩放 0.6；平移 (0, 0, -1.35)；潜行时再平移 (0, -0.4, 0)；游泳或滑翔姿势时再平移 (0, 0, 2.5)、绕 X 转 90°；平移 (0, -0.5, 0.65)；箱子类绕 Y 转 180°；最后平移 (0, -(形状高 - 1) / 1.2, 0)。搬着动物时层画这只动物。没搬东西时 SHALL 不画。

#### Scenario: 站着搬熔炉

- **WHEN** 玩家站着搬一个熔炉（形状高 1），层进入时的变换是 L
- **THEN** 记录到 1 次物品模型的绘制，矩阵等于 L × 绕 Z 转(180°) × 缩放(0.6) × 平移(0, 0, -1.35) × 平移(0, -0.5, 0.65)

#### Scenario: 潜行搬熔炉

- **WHEN** 玩家潜行着搬一个熔炉
- **THEN** 矩阵等于 L × 绕 Z 转(180°) × 缩放(0.6) × 平移(0, 0, -1.35) × 平移(0, -0.4, 0) × 平移(0, -0.5, 0.65)

#### Scenario: 游泳姿势搬熔炉

- **WHEN** 玩家在游泳姿势里搬着一个熔炉
- **THEN** 矩阵等于 L × 绕 Z 转(180°) × 缩放(0.6) × 平移(0, 0, -1.35) × 平移(0, 0, 2.5) × 绕 X 转(90°) × 平移(0, -0.5, 0.65)

#### Scenario: 站着搬箱子

- **WHEN** 玩家站着搬一个箱子（形状高 0.875）
- **THEN** 矩阵等于"站着搬熔炉"的矩阵 × 绕 Y 转(180°) × 平移(0, 0.125 / 1.2, 0)

#### Scenario: 搬着动物

- **WHEN** 玩家搬着一只羊，第三人称画一帧
- **THEN** 这一帧有这只羊的实体绘制，没有物品模型的绘制

#### Scenario: 没搬东西

- **WHEN** 玩家没有搬着东西，第三人称画一帧
- **THEN** 这个层没有记录到绘制

### Requirement: 手臂姿势

照 `HumanoidModelMixin#onSetupAnimations`。搬着东西、不在游泳或滑翔姿势时，模组 SHALL 把两条手臂摆成往前端着：`x` 取 1.0，潜行加 0.2，搬的不是方块再加 0.3；`offset` 取 (渲染宽 - 1) / 1.5 和 0.2 里小的那个（渲染宽照 `CarryRenderHelper#getRenderWidth`：方块是形状的宽，动物是实体宽 × 0.9）；右臂 `x_rot` 是 -x、`y_rot` 是 offset、`z_rot` 是 -0.05；左臂 `x_rot` 是 -x、`y_rot` 是 -offset、`z_rot` 是 0.05。别的情况 SHALL 不改手臂。

#### Scenario: 站着搬熔炉

- **WHEN** 玩家站着搬一个熔炉（形状宽 1），算一次姿势
- **THEN** 右臂是 (-1.0, 0, -0.05)，左臂是 (-1.0, 0, 0.05)

#### Scenario: 潜行搬熔炉

- **WHEN** 玩家潜行着搬一个熔炉
- **THEN** 两臂的 `x_rot` 都是 -1.2

#### Scenario: 搬着羊

- **WHEN** 玩家站着搬一只羊（宽 0.9，渲染宽 0.81）
- **THEN** 两臂的 `x_rot` 都是 -1.3；右臂的 `y_rot` 是 -0.19 / 1.5，左臂的是 0.19 / 1.5

#### Scenario: 游泳姿势不改

- **WHEN** 玩家在游泳姿势里搬着一个熔炉
- **THEN** 两臂的姿势和没搬东西时一样

#### Scenario: 没搬东西不改

- **WHEN** 玩家没有搬着东西
- **THEN** 两臂的姿势和模组列表里没有 `carryon` 时一样

### Requirement: 不装时没有搬运

模组列表里没有 `carryon` 时，玩家 SHALL 搬不起方块和动物，引擎里没有搬运的规则和数据。

#### Scenario: 不装时右键照常

- **WHEN** 模组列表只有 `incontrol`；两手空着，潜行着右键一个箱子
- **THEN** 箱子还在原处

### Requirement: 搬起和放下

照 `PickupHandler`、`PlacementHandler`。两手空着、按着搬运键右键存着东西的方块或不太大的动物时，SHALL 连里面的东西一起搬到手上，不掉东西、不触发破坏和掉落事件。搬着时右键方块 SHALL 放下，方块的朝向这类照新位置，里面的东西和其余状态照旧；放置事件被取消、或者那里放不下时，东西 SHALL 还在手上，放一声"噗"。搬着动物右键另一只动物 SHALL 摞上去。

#### Scenario: 搬箱子

- **WHEN** 生存模式玩家潜行、两手空着右键一个装着 3 个圆石的箱子，转身，右键地面
- **THEN** 原来那一格空了，新的那一格是箱子，里面是 3 个圆石，手上没有搬着东西，没有掉落物

#### Scenario: 放置被取消

- **WHEN** 另一个模组取消了放置事件，玩家搬着箱子右键地面
- **THEN** 那里没有箱子，手上还搬着箱子

#### Scenario: 搬蜂箱

- **WHEN** 玩家搬起住着 2 只蜜蜂的蜂箱，走一刻，再放下，走一刻
- **THEN** 没有蜜蜂飞出来，新位置的蜂箱里还是 2 只

### Requirement: 搬着东西时的限制

搬着东西时，玩家 SHALL 走得慢（方块看里面有多少东西，动物看大小），不能挖、不能打（`hitWhileCarrying` 开着就能）、不能换快捷栏、丢东西、换手，捡来的东西不放进空着的主手格。死了 SHALL 把搬着的放在旁边，没有空地就掉成物品。

#### Scenario: 搬着时不能打

- **WHEN** 配置是默认值，玩家搬着一个箱子左键一只羊
- **THEN** 羊没有掉血

#### Scenario: 死了放在旁边

- **WHEN** 玩家搬着装着 3 个圆石的箱子死了，游戏走 1 刻
- **THEN** 3 格以内有一个箱子，里面是 3 个圆石

### Requirement: 搬着的东西存进存档

手上搬着的方块（连里面的）和动物 SHALL 随玩家存档，读档后还搬着。

#### Scenario: 搬着箱子存档再读

- **WHEN** 玩家搬着装着 3 个圆石的箱子，存档，再读
- **THEN** 手上还是那个箱子，里面是 3 个圆石
