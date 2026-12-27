# 任务

做法照 `docs/冲刺.md` 和 2026-12-27 18:00 的规矩：开发时本机增量编译、点名测试；一组好了推 `change/pointblank-mod-ci`，那次 CI 当这一组的全部单项测试。

## 1. 接口

- [x] 1.1 界面框架改名：`guns::ui::{Page, In, Out}` 里不是枪的挪到 `client/src/page.rs`；`guns/look.rs` 里通用的一半挪到 `client/src/bones.rs`（只挪，单独提交）
- [x] 1.2 `mod-models`：每帧画模型的事件和画板、物品的立体画法（`crates/client/src/scenario_mod_models.rs`）
- [x] 1.3 `mod-client-frame`：镜头角度、鼠标快慢、换格子（`crates/client/src/scenario_mod_models.rs`）
- [x] 1.4 `mod-payloads`：收到就处理的消息；倒回的生物位置、别的玩家给模组用（`crates/client/src/scenario_mod_models.rs`、`mods/pointblank/tests/scenario/players.rs`）

## 2. 模组

- [x] 2.1 `guns.bin` 拆成文件挪进 `mods/pointblank/assets`（单独提交）
- [x] 2.2 物品、方块、配方、弹药、组装数据、命中和飞行物、消息
- [x] 2.3 状态机、动作、第一和第三人称、特效、镜子、弹药数、声音、按键
- [x] 2.4 改枪和打印机的界面
- [x] 2.5 引擎去掉枪，协议版本加一；`modlist`（默认不装）、README 模块表、导出脚本的输出位置

## 3. 测试和收尾

- [x] 3.1 原来枪的测试搬到 `mods/pointblank/tests/`，不删断言；规格的场景各有测试
- [x] 3.2 推 `-ci`，过了再推正式分支；读本机文件的那几条由合车在整趟上跑
- [x] 3.3 变异检查 1 处；视图交给合车在整趟上看（腰射、瞄准、镜子、两把手枪、换弹、火箭、改枪、打印机）
- [x] 3.4 自查写 `review.md`、`debt.md`，归档
