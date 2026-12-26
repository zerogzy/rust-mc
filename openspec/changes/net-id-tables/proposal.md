# net-id-tables 提案

## Why

物品堆里有几个字段是进程内只增表的编号：名字、烟花配方、门垫的画、背包颜色、科技数据、枪的样子、组件补丁。单人时两端在同一个进程，共用一张表；专用服务器和远端客户端各有各的表，同一个编号指的是不同的东西，枪会变成别的枪，名字会对不上。方块和物品本身的编号也有同样的问题：两端模组不一样时数字会错位，现在没有人比对。

## What Changes

- 物品堆发到网上时写内容，不写编号；收到的一端按内容登记进自己的表，换成自己的编号。实体的物品、声音和粒子里的物品、背包和容器用同一个编码。
- 物品的内容存在世界里的（潜影盒、饭盒、菜谱这类），内容跟着物品一起发；精妙背包发外观。
- 进游戏之前比对两端的方块状态表和物品表，不一样就断开，并写明是哪个命名空间不一样。
- 协议版本加一。

- 已填地图的画面发给身上带着它的人（原版的 `ClientboundMapItemData`）。

不做：背包和容器什么时候发（`net-inventory`）；方块实体的数据（`block-entity-sync`）。

## Capabilities

### New Capabilities

- `net-id-tables`：物品堆在网上的写法，两端内容表的比对。

### Modified Capabilities

无。

## Impact

- `crates/server/src/stack.rs`（新，两端共用），`server` 的 `sync/item.rs`（`entity-sync`）、`effects.rs`（`net-effects`）改用它。
- `crates/protocol`：配置阶段加一个比对内容表的包，版本加一。
- `crates/client`：副本里多一份物品带来的内容。
- 单人的行为不变。
