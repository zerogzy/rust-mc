## Why

联机的「加速」（`计划.md`「6. 联机」）要客户端用同一个种子自己生成区块，服务器只发改动和每段的哈希。前提是两台机器算出来的逐位一样。加减乘除和开方由 IEEE 754 定死，但标准库的 `ln`、`powf`、`sin`、`cos` 不是：Rust 直接调系统的数学库，Windows 的那份还会按 CPU 有没有 FMA 走不同的算法，末位可能不同。末位一差，地形就可能差一格，这一段就得整段重发。

地物和结构的代码一开始就用了纯 Rust 的 `libm`；地形噪声、出生点和放矿还在用标准库。

## What Changes

- `levelgen` 里决定生成结果的 `ln`、`powf`、`sin`、`cos` 换成 `libm`：密度函数的 `log`、`pow` 和它们的区间，高斯随机数，找出生点的角度，MD5 的常数表。高斯随机数的对数用新写的 `structure::ln`：`libm::log` 和原版会差一个末位（design.md D1）。
- `world::ore` 放矿的 `sin`、`cos` 换成 `libm`。
- 加两类测试：一组不读本机文件的固定结果，CI 的机器和本机都要算出同一个数；扫生成代码，再有人用标准库的这几个函数就失败。

玩家看不到变化。

## Capabilities

### New Capabilities

- `gen-determinism`：同一个种子在任何机器上生成的方块逐位相同。

### Modified Capabilities

（无）

## Impact

- `crates/levelgen`、`crates/world`（`ore.rs`，加依赖 `libm`，工作区里已经有这一版）。
- 和原版的对照数据不变，仍要逐位一致。
- 真实地球模组不在内：它读本机的地图数据，本来就不能只凭种子生成。
