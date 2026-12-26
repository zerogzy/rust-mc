# 任务

做法照 `docs/冲刺.md`「2026-12-25 当天的做法」；审查记录写进 `review.md`。

## 1. 提案

- [x] 1.1 写 proposal、design、specs、tasks，`openspec validate vanilla-basics --strict` 通过，提交。

## 2. 鞘翅和创造砍树

- [x] 2.1 `Player::glide` 照原版，去掉 `ease`；`edge_tests` 改成原版行为，加和独立算出的参照数比的 `glides_like_vanilla`。
- [x] 2.2 创造模式挖原木、树叶不掉东西，改 `machines.rs` 的 `trees_grow_and_topple`。验证：`cargo test -p sim`。

## 3. 配方

- [x] 3.1 去掉顶替表和原版没有的配方，重新导出 `rules.json`；烟火之星、铁砧修鞘翅的料照原版。验证：`cargo test -p sim -p game`。

## 4. 按键

- [x] 4.1 F3 + F4 的界面和按键，去掉 P、J；旧设置跳过认不得的键。验证：`cargo test -p client` 里点名 `modes`、`modeswitch`、`options`。

## 5. 收尾

- [x] 5.1 `docs/总纲/计划.md` 里鞘翅、配方、按键的说法跟着改（单独提交）。
- [x] 5.2 自查，写 `review.md`、`debt.md`；截图看一次切模式的界面；合 origin/main，两半全量在同一个提交上通过；归档、合回。
