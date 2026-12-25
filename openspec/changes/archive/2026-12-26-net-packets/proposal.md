# net-packets：游戏阶段的包

## Why

`net-protocol` 只做了框架和登录、配置阶段的包，游戏阶段的包表是空的，由调用方自己加。联机的三条线（游戏主干、区块和实体、专用服务器）都要往里加包，没有一份共同的结构体就会各写各的。这个变更把游戏阶段的包立起来：结构体、真编码、登记进包表。只做包，不做收到以后干什么。

## What Changes

- `crates/protocol/src/game/`：一类包一个文件（`login`、`chunk`、`block`、`entity`、`player`、`inventory`、`chat`、`level`、`hud`、`misc`），两个方向放一起；`types.rs` 放包里用的值（方块坐标、物品堆、枚举）。
- `Protocols::game`：带上全部游戏包的包表，两端都用它。
- 包的范围：`联机拆分清单.md` 第 4 节 214 个里"第一步必须"的 86 个（其中 6 个框架里已经有：保活、断开、自定义负载、客户端设置各方向）。其余"有""部分"的放下一个变更 `net-packets-2`；引擎没有对应功能的不做，记 `debt.md`。
- 名字和字段照原版 26.3 `net/minecraft/network/protocol/game`；线上编码是自己的（坐标 `f64`、角度 `f32` 度、注册表编号 VarInt），不和原版客户端互通。
- 每种包一个例子（`game::samples`），测试拿它做往返和坏数据检查；没有例子的包测试不放过。

不做：收到包以后的处理（联机甲、乙的事）；聊天签名、资源包、cookie、转服；兼容桥里模组自己的包。

## Capabilities

### Modified Capabilities

- `net-protocol`：加三条需求（游戏阶段的包表、游戏包的编码、游戏包的通道），现有需求不改。

## Impact

- 只动 `crates/protocol`（新目录 `src/game/`、`lib.rs` 一行、`packets.rs` 一个函数、一个新测试文件）。不加依赖。
- 客户端和单人不受影响：包表只在 `Protocols::game` 被调用时才建，现在还没人调用。
