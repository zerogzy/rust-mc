## Why

联机的客户端收得到区块，收不到方块实体：告示牌没有字，架子、锅、家具、机器上什么也没有。画面现在直接读服务端的 `lv.entities`，换成远处的服务器就没得读。

## What Changes

- 服务端每刻把世界里的方块实体和上次给出去的比一遍：列刚到的玩家给这一列全部的，之后只给变了的、没了的。网络上编一次给所有人用，单人经内存连接递同一个 `Arc`。
- 外面看不出来的不发：箱子、木桶、炉子、漏斗这类整个不发，抽屉、橱柜、邮箱、板条箱这类只发有几格。战利品表、模组附件、没塞进邮箱的包裹也不发。
- 客户端的副本多一类 `block_entities`。方块和方块实体走两条通道，先后不定：那一格还不是（或者已经不是）对应的方块时，先不给画面看。
- 画世界、循环声音、粒子、准星下的说明、电线、写字的界面、电脑和两种沉浸工程的设置界面改读副本。
- 协议版本加一。

## 不做的

- 开着的机器面板（格子、进度）：跟着 `net-inventory` 以后的面板同步做。
- 不是方块实体、画面也还直接读 `Level` 的：沉浸工程的电线网、展示框、盔甲架、下落的方块、点着的 TNT、活塞推着的方块。写在 `debt.md`。

## Capabilities

### New Capabilities

- `block-entity-sync`：方块实体里看得见的那些怎样到客户端，哪些不发，画面只读副本。

### Modified Capabilities

（无）

## Impact

- `crates/server`：`sync/block_entity.rs`，`Server::send_block_entities`（紧跟在 `send_chunks` 后面调）。
- `crates/client`：`replica/block_entity.rs`；`live`、`ambient`、`ieanim`、`iedyn`、`ieoverlay`、`modblockentity`、`mobs`、`home/`、`guns/printer` 的参数。
- `crates/protocol`：加一个包 `rust_mc:block_entities`，协议版本 6。
- `crates/sim`：家具电路的查询做成 `Homes`，世界和副本共用。
