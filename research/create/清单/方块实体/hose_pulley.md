# create:hose_pulley

- 方块：create:hose_pulley
- 渲染器：`com.simibubi.create.content.fluids.hosePulley.HosePulleyRenderer`（源码 `com/simibubi/create/content/fluids/hosePulley/HosePulleyRenderer.java`）
- Flywheel 视觉：`dev.engine_room.flywheel.lib.visualization.SimpleBlockEntityVisualizer`（只当参考；照渲染器做，结果应该一样）
- 状态：**默认数据就画**

## 标准答案
- `参考数据\ber\hose_pulley.json`：24 帧（状态 × 转速 {0, 32, -96} × 时刻 {(0,0), (13,0.5)}），零件 72 个全部拟合通过，other 顶点 0，没方块实体的状态 / 出错 0

## 用到的零件（名字 = 缓存键；`create:block/...` 是零件模型，已烘进 create.bin，模型名 create/block/...）
| 零件 | 出现帧数 | UV 滚动 | 换贴图 |
|---|---|---|---|
| `create:block/hose_pulley/hose_coil@east` | 12 | 是 | 是 |
| `create:block/hose_pulley/hose_coil@south` | 12 | 是 | 是 |
| `create:block/hose_pulley/rope_half_magnet` | 24 |  |  |
| `create:shaft[axis=x,waterlogged=false]` | 12 |  |  |
| `create:shaft[axis=z,waterlogged=false]` | 12 |  |  |

## 接入时要勾的
- [ ] 零件、顺序、矩阵和参考帧一致（比对工具按零件比，容差 1e-4 格）
- [ ] 贴图滚动 / 换图一致
- [ ] 转速、时间、partialTick 的来源照 AnimationTickHolder
- [ ] 引擎坑清单（research\引擎坑清单.md）第 9–16 条
