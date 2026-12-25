# 在 client 里把权威状态和本地状态分开

## Why

联机要把游戏拆成内嵌服务端加客户端。现在玩家、背包、生物、`Level` 和相机、按键、手的动画混在 `Controller` 一个结构里，世界时间按帧推进，掉落物和粒子放在一起，`Fx::level` 一边扣玩家的血一边放声音，没有地方下手。这是七步里的第一步（`联机拆分清单.md` 0.4 节 ①），玩家看不到任何变化。

## What Changes

- `Controller` 里以后归服务端的状态搬进新结构 `Game`，`Controller` 只剩本地状态，外加拿着一个 `Game`。
- 世界时间搬进 `Game`，按刻推进；画面在两刻之间插值。
- 掉落物搬进 `Game`，和粒子分开。
- `Fx::level` 拆成两步：`Game` 先结算（扣血、击退、生成掉落物），给出一份只有表现的事件表；`Fx` 照表放声音和粒子。表的内容照 26.3 对应的包起名。
- `Game` 的代码不碰图形、声音和界面；要让本地做的事用事件交出去。`interact.rs` 写手部动画的 4 处全局量改成事件。

不变的：玩法、画面、一刻里各步的先后、存档格式。枪的命中仍在帧里算，这一步不动。

## Capabilities

### New Capabilities
- `game-authority`：权威状态和本地状态的分界：时间按刻推进、掉落物和结算归权威一侧、表现只看事件表。

### Modified Capabilities

无。

## Impact

- `crates/client`：`camera.rs`、`fx.rs`、`entities.rs`、`main.rs`、`panel.rs`、`session.rs`、`save.rs` 和用到这些字段的文件、测试。测试只改取字段的路径和构造参数，断言不改。
- 别的 crate 不动，不加依赖。
- 同时有别的会话在改 `crates/client`，搬代码和改内容分开提交，每组开始前合 main。
