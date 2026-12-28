# 提案：net-player-attachments

## Why

模组挂在玩家身上的数据附件现在不发给客户端，只有生物身上的发。连着服务器、或者单人的服务端在自己的线程上时，客户端的模组读不到：装着 Carry On，自己和别人都看不见手上搬着的方块。这是模组接口照 NeoForge 26.3 缺的一块，不是 Carry On 自己的问题。

## What Changes

- 玩家身上登记了发给客户端的附件，发给他自己和看得见他的人，照 NeoForge `AttachmentSync`：进来、重生、刚看得见时给全部，之后设了、去掉了、取默认值时建了、模组说要发时只发那一种。
- 登记时能给一个完整的处理器（`AttachmentSyncHandler`）：发不发给某个人、是不是头一次、读的时候上一次的值。原来的两个函数的写法不变。
- 生物身上的附件也照处理器里"发不发给某个人"办。
- 事件上下文能问是不是在客户端这边（`Level.isClientSide`），只该在服务端做的事不在客户端的影子里做。
- Carry On 搬着什么发给客户端，条件照 2.12.4 的 jar。
- 协议加一个包，版本 41。

## Capabilities

### Modified Capabilities

- `mod-attachments`：「附件发给客户端」改成包括玩家；加「玩家的附件什么时候发」「发不发给某个人」。
- `carryon`：加「别人看得见搬着的东西」。

## Impact

`crates/sim/src/{attach,hooks/mod,level}.rs`、`crates/sim/src/mob/ext.rs`、`crates/protocol/src/game/entity.rs`、`crates/server/src/{level_server,sync/*}.rs`、`crates/client/src/replica/{own,player,entity,mod}.rs`、`crates/game/src/someone.rs`、`mods/carryon/src/{data,handler,client}.rs`。

不做：方块实体、区块、世界上的附件照旧不发（没有要用的模组）；读的时候不给持有者。本项目只有主世界，NeoForge 换维度以后重发的那一处没有对应，传送到远处再回来由"刚看得见"管。存档不变。
