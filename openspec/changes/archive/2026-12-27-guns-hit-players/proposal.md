# 枪和飞行物打得到玩家

## Why

联机时拿枪互相打，子弹从人身上穿过去：命中判定只找生物。`demo\联机剩下的.md` 第 12 条。

## What Changes

- 子弹、榴弹、火箭、手雷碰得到别的玩家：在场、活着、不旁观的都算。规则照模组 `HitScan`、`HurtingItem`、`SlowProjectile`。
- 子弹算玩家打的，爆头、按远近减伤和打生物一样，不看刚才有没有挨过打。规则 `pvp` 关着、对方创造时不掉血，子弹照样停在他身上。
- 要锁定的发射器锁得住玩家。
- 枪弄炸的记着是谁：`pvp` 关着时伤不到玩家，炸死人的死亡消息带上名字。
- 打玩家不倒回，照 `lag-compensation` 的规格。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `multi-player`：加一条需求「枪和飞行物打得到玩家」。

## Impact

- `crates/game`：新文件 `rivals.rs`（近战和枪共用的"玩家伤到玩家"）、`guns/{act,shoot}.rs`、`interact.rs`、`show.rs`。
- `crates/sim`：`Event::Explode` 多一个 `by`，`explode_loud` 换成 `explode_by`。
- `crates/client`：`guns/mod.rs` 的锁定。
- 协议、存档不变。
