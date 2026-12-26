# 自查

照 `docs/冲刺.md`，主代理自己查了一遍。

## 查了什么

- 生成代码里还有没有别的不确定来源：按 CPU 分支、`mul_add`、哈希表的遍历次序，都没有（design.md Context）。
- `libm` 0.2.16 里按 CPU 分支的只有 `fma`、`cbrt` 等，用到的 `log`、`pow`、`sin`、`cos`、`sinf` 不在内。
- 和原版导出的对照数据逐位比，全过。第一次换成 `libm::log` 时 `random_sequence` 有 4 处不一致，没有动测试，另写了 `structure::ln`（design.md D1）。
- 放矿有写定的值（`ore::tests::unchanged_without_mods`），换之前定的，换之后没变。

## 场景对应的测试

- 固定的输入得到固定的结果：`gaussian_is_fixed`、`log_and_pow_are_fixed`、`ore::tests::unchanged_without_mods`。
- 有人写回去：`no_system_math_in_generation`。

固定值是在本机算出来的。CI 的机器算出同样的数，才算在两种 CPU 上验过；CI 随成批合回那一次跑。

## 变异检查

只挑两处，守的是规格的两条要求：

| 改坏的地方 | 失败的测试 |
|---|---|
| `random.rs` 写回标准库的 `ln` | `no_system_math_in_generation`，报出文件和第 150 行；固定值在本机仍然相同，说明只靠固定值发现不了 |
| `ln` 的级数从 17 项减到 8 项 | `gaussian_is_fixed`、`levelgen_noise::random_sequence`、`levelgen_placement::random_sequence` |
