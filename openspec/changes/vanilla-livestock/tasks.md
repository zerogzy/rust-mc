# 任务

做法照 `docs/冲刺.md`「2026-12-25 当天的做法」；审查记录写进 `review.md`。

## 1. 提案

- [x] 1.1 写 proposal、design、specs、tasks，`openspec validate vanilla-livestock --strict` 通过。

## 2. 照原版

- [x] 2.1 两个模组进 `world::old` 和 `modlist::old`；动物、庄稼、桶、蛋没装时照原版。测试：`sim/tests/vanilla_livestock.rs`，`modlist` 的 `scenario -- mod_loading::`，`world`、`sim`、`game`、`client` 全跑。

## 3. 收尾

- [ ] 3.1 自查，写 `review.md`、`debt.md`；截图：默认启动时牛旁边；合 origin/main，两半全量在同一个提交上通过；归档、合回。
