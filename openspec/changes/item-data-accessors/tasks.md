# 任务

只换写法、不改行为，靠现有测试守着；新增的两个场景由主代理写在 `crates/sim/tests/scenario/item_data.rs`（测的是接口形状，不派子代理）。审查记录写进 `review.md`，跑分写进 `bench.md`。没有标"需用户"的任务。

- [ ] 1 写「写进去读出来一样」和「搜代码」两个场景测试。验证：因为没有实现而失败。
- [ ] 2 `sim` 加类型和方法，改掉自己的用法；断言了编号的测试换成新写法，不改断言的意思。验证：`cargo test -p sim` 通过。
- [ ] 3 其余 crate 和模组换成新写法。验证：`cargo check --workspace --all-targets` 通过，「搜代码」通过。
- [ ] 4 临时去掉 `Copy`，逐个 crate 把隐式复制写出来，放回 `Copy` 再提交，一个 crate 一个提交（模组合成一个）。验证：去掉 `Copy` 时 `cargo check --workspace --all-targets` 没有错误；放回以后同一条命令也通过。
- [ ] 5 自查。验证：`git diff` 里测试文件删掉的断言逐条有对应的新写法，记进 `review.md`。
- [ ] 6 统一审查：功能、稳定性能各一个只读子代理。验证：本轮没有采纳的意见，或采纳的都不改实现。
- [ ] 7 合最新的 main，全量测试（CI 两个 job、本机那一半）。验证：全部通过。
- [ ] 8 跑分和 main 对照。验证：`bench.md` 有两边的提交号和数字，在线内。
- [ ] 9 留言板先通知，归档，合回 main，报提交号。验证：`openspec validate --strict` 通过，main 上有合并提交。
