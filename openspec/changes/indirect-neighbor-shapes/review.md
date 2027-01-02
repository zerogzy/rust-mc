# 场景对照

规格 block-behavior / 换态触发间接形状更新。集成场景均在 crates/sim/tests/scenario/block_behavior.rs。

| 场景 | 测试 | 实施前结果 |
| --- | --- | --- |
| 同种方块换态 | 同种方块换态 | 只有直接更新 |
| 深度和已知形状 | 深度和已知形状 | 深度 1 时侧方仍收到更新 |
| 阶梯红石线 | 阶梯红石线 | 标志 2 移除上层后下层仍为 up |

原有 23 个场景通过。新场景最初将完整标识符和注册表短名比较，独立核实后改为比较原线与剩余方块的注册表名称，再复现阶梯连接问题。另在 crates/sim/src/place.rs 用 shape_destruction_keeps_remaining_limit 检查形状引起的破坏不重置深度。
