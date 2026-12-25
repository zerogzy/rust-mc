# Design

## D1 文件布局

`crates/protocol/src/game/` 下一类包一个文件，两个方向放同一个文件，`mod.rs` 的 `clientbound`、`serverbound` 按固定次序调各文件的同名函数。包号就是登记的次序；两端跑同一份代码，所以不用把包号写死，也不怕别的线往中间插包。

每个文件三个函数：`clientbound(b)`、`serverbound(b)`、`samples()`。布局和加包的步骤已经写在留言板（2026-12-26 03:10 的「接口：」），联机甲、乙照着加。

## D2 包怎么写

`GamePacket` trait：`ID`（原版 `GamePacketTypes` 里的名字）、`codec()`、`size_hint()`。字段挨着字段编码的包用宏 `game_packet!` 写（`字段: 类型 = codec`）；要看前面字段才知道后面怎么读的（实体同步数据、玩家列表更新、命令树）自己实现 trait。

结构体名＝原版类名去掉 `Packet`，保留 `Clientbound`、`Serverbound`；字段名照原版改蛇形，全 `pub`，`derive(Clone, Debug, PartialEq)`。原版同一个类的几个内部子类（`ClientboundMoveEntityPacket.Pos/Rot/PosRot`、`ServerboundMovePlayerPacket.*`）各是一个结构体，名字接在后面（`ClientboundMoveEntityPos`）。

## D3 值的类型

`protocol` 只依赖 `net`、`world`，不依赖 `sim`、`game`（它们以后要反过来依赖它）。所以包里不放引擎的类型：

| 原版 | 这里 | 编码 |
| --- | --- | --- |
| `BlockPos` | `[i32; 3]` | 照原版压成一个 `long` |
| `Vec3`、位置、速度 | `[f64; 3]` | 三个 `double`。原版的速度压缩（`LpVec3`）、移动差值（`short`/4096）不照做 |
| 角度 | `f32`，度 | 原版压成一个字节，这里不压：线上格式本来就是自己的，少一处精度问题 |
| `BlockState` | `u32`（`world::BlockId`） | VarInt |
| 实体编号 | `i32` | VarInt |
| 实体类型、物品、声音、粒子、菜单、效果 | `u32`，各自注册表里的编号 | VarInt。两个进程编号怎么对上是配置阶段 `FrozenRegistry` 的事 |
| `ItemStack` | `types::ItemStack { item, count, components }` | 数量 0 就是空，只有这一种写法；组件是（名字，字节）的表，字节怎么编由 `game` 定 |
| `Component` | `protocol::Component` | 现有的 |
| NBT、实体同步数据项的值 | `net::Bytes` | 带长度，上限 2 MiB |
| 枚举 | `wire_enum!` 写的枚举 | VarInt，越界是错误（原版 `readEnum` 越界抛异常，一样） |

移动差值不压缩意味着 `MOVE_ENTITY_POS` 比原版大（24 字节对 6 字节）。先这样，等联机乙的 `interest-management` 量出流量再决定压不压，记 `debt.md`。

## D4 通道

文件对通道：`chunk`、`block` → `Chunk`；`entity` → `Entity`；`player`、`inventory` → `PlayerAction`；`chat` → `Chat`；`level`、`hud` → `World`；`login`、`misc` → `Control`。例外：

- `LOGIN`、`RESPAWN` 是栅栏包（换世界，前后的包都不能越过它）。
- `MOVE_ENTITY_*`、`ROTATE_HEAD`、`SET_ENTITY_MOTION`、上行 `MOVE_PLAYER_*`、`MOVE_VEHICLE`、`PLAYER_INPUT` 走 `Unreliable`（丢了下一个会盖掉它）。`ENTITY_POSITION_SYNC`、`TELEPORT_ENTITY`、`PLAYER_POSITION` 是纠正位置的，走可靠通道。
- 同一条通道内有序、通道之间无序。会出问题的组合（先 `ADD_ENTITY` 再 `SET_ENTITY_DATA`，都在 `Entity`；先 `OPEN_SCREEN` 再 `CONTAINER_SET_CONTENT`，都在 `PlayerAction`）都在同一个文件、同一条通道里。跨通道要一起到的用成包。

## D5 坏数据

- 数量先和上限比，再分配（`read_count_max`）；每个表都有上限，取原版的（有的话）或者够用的整数。
- 枚举、标志位越界是错误。
- 包后面多出字节是错误（包表已经管）。
- 解码不 panic：测试把例子的每个字节改成几个值，只要求不 panic。

## D6 测试

`game::samples()` 给出每种包至少一个例子。场景测试（子代理写）对每个例子做往返、逐字节截短、多一字节、改字节；另查"登记了的包都有例子"和"清单里必须的包都登记了"。这样加包的人只要补一个例子。

## 新依赖

没有。
