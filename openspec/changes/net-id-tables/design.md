# net-id-tables 设计

## Context

`sim::item::Stack` 是 `Copy` 的六个数字：`id`、`count`、`damage`、`tag`、`title`、`comps`。后三个是编号：

| 字段 | 指向 | 现在存档怎么写 |
|---|---|---|
| `title` | `sim/item.rs` `TITLES` | 文字 |
| `comps` | `sim/components.rs` `TABLE`（清单漏了） | SNBT |
| `tag`，烟花、火药星 | `sim/item.rs` `FIREWORKS` | 配方 |
| `tag`，枪和配件 | `game/guns/stack.rs` `TABLE` | 一行字 |
| `tag`，门垫 | `sim/furniture` `MATS` | 十六进制 |
| `tag` 高 12 位，精妙背包 | `sim/backpack.rs` `COLORS`（清单归在 6.1） | 两个颜色 |
| `tag`，科技物品 | `sim/tech` `DATA`，里面的流体是 `tech/fluid.rs` `NAMES`，序列化时已经写名字 | JSON |
| `tag`，其余 | 数值本身，或者世界里第几份（`packs`、`maps`、`backpacks`、`upgrades`） | 数字，内容另存 |

`world/id.rs` 的 `TABLE` 只是把字符串存一份，编号不外露，网上写的本来就是名字，不用管。

存档早就要把编号换成内容（`client/src/save.rs` 的 `pack`、`tag_of`），哪种物品的 `tag` 是什么意思照它。协议里已有 `ItemStack { item, count, components: Vec<(Identifier, Bytes)> }`，现在没有人往里填组件。

原版的做法：物品堆写数量、物品编号、组件补丁，内容都在组件里（`ItemStack.createOptionalStreamCodec`、`DataComponentPatch.createStreamCodec`）。照这个来。

## Goals / Non-Goals

目标：同一个物品堆在两个进程里是同一件东西；单人走同一条路，结果和直接拷贝一样。

不做：不和原版客户端互通（用户已定），所以组件名用自己的命名空间；什么时候发由用它的一方定。

## Decisions

### D1 一个编码，两端共用

新文件 `server/src/stack.rs`（`client` 已经依赖 `server`，枪的表在 `game`，`protocol` 看不到）：

```rust
pub fn write(s: &Stack, lv: &Level) -> ItemStack;
pub fn read(i: &ItemStack) -> Result<Read, CodecError>;
pub struct Read { pub stack: Slot, pub inside: Vec<(u32, Vec<Slot>)> }
```

组件，只写不是默认的：

| 组件 | 内容 |
|---|---|
| `rust_mc:damage` | VarInt |
| `rust_mc:title` | 文字 |
| `rust_mc:patch` | `components::save` 的 SNBT |
| `rust_mc:firework`、`gun`、`door_mat`、`tech` | 和存档一样的内容 |
| `rust_mc:pack_colors`、`rust_mc:pack_look` | 两个颜色；背包的外观 |
| `rust_mc:tag` | 上面几种以外的 `tag`，原样的数字 |
| `rust_mc:inside` | 世界里第几份、里面的物品（D2） |

不用 `minecraft:custom_name` 写 `title`：带样式的名字已经在组件补丁里占着这个名字，两个都要还原。

每次开游戏编号重排，所以存档和网络要写的是同一批内容；存档写的是给人看的 JSON，网络要小，分开写，哪种物品走哪一种的判断抽成一个函数 `stored::kind(&Stack) -> TagKind`，放在 `game`，两边都用它，免得以后加一种只改了一边。

### D2 内容在世界里的物品

潜影盒这类，`tag` 是服务端 `Level::packs` 的下标加一，远端没有这份内容，提示框、调料瓶的颜色要用。`Level::pack` 只增不改，内容相同的共用一份，所以编号和内容是绑死的，客户端照服务端的编号存进副本 `replica.packs` 就行，不和别的表混。照原版 `minecraft:container`，内容跟着物品发。

用包号的物品有十几种（潜影盒、板条箱、工具箱、蓝图架、饭盒、雪克杯、菜谱、果篮、蒸笼、包裹……），而且任何热食的 `tag` 也是包号，逐个列名单会漏。反过来做：`tag` 不属于上面几种、也不是地图和升级卡，又在 `packs` 范围里，就把那一份带上。别的用法（油锅里几份油）碰巧落在范围里，只是多发几个字节。通用机械的方块物品把包号放在科技数据里（`Carried.pack`），同样带上。

不嵌套：`inside` 是一张平铺的清单 `(编号, 物品)`，里面的物品用到的包也排进同一张清单，每份只写一次，最多 64 份，超过的不写；收到超过的当坏包。

精妙背包的格子太多，只发外观（`backpack::Look`），开着时的内容归 `net-inventory`。升级卡、地图只发编号。

背包的外观会变而物品堆不变，所以发的一方记住上次写出来的 `ItemStack`，拿这个比，不拿 `Stack` 比。

地图的画面不跟着物品，照原版 `MapItemSavedData.HoldingPlayer` 单独发 `ClientboundMapItemData`：身上（任何一格、副手、鼠标上）带着这张图的人，头一次发整张，以后只发改过的那一块；玩家标记由服务端按 `Map::marker` 算好放进 `decorations`，每 5 刻最多一次。每个人记住每张图发过的像素，拿来比出改过的矩形，不在 `Map` 里加脏标记。客户端存进副本 `replica.maps`，手上的地图照它画。

### D3 比对内容表

方块状态、物品的编号是启动时按模组列表排的。配置阶段服务端发 `rust_mc:content`：每个命名空间一项，写方块状态数、物品数和名字连编号的 SHA-256。客户端和自己的比，不一样就断开，理由里写出命名空间。照 NeoForge 登录时比注册表的意思，但不改排号：两端装同一套模组才能玩。

单人是同一张表，也照发，路只有一条。

### D4 收到的东西不可信

客户端也会发物品（创造模式的格子）。每个组件只能出现一次，不认识的 `rust_mc:` 组件、读不懂的内容、不存在的物品编号都是错误，按坏包处理。文字限长照原版 32767，`tag` 指到不存在的那一份由服务端拒绝。

登记进只增表的东西不会释放，恶意客户端可以一直发新名字把内存撑大。这一条先记 `debt.md`，等有不认识的人能进的服务器时再加上限。

## Risks / Trade-offs

- 每次发都要把内容写一遍，比拷编号慢。只有变了才发，枪开火时每发一次；先量一次再决定要不要缓存。
- 枪每打一发登记一个新样子，表会一直长。早就如此，不在这里改。
- `entity-sync`、`net-effects` 还没进 main，改用新编码的那一组要等它们。

## Migration

存档格式不变。协议版本加一，新旧两端连不上，会说明版本不一样。
