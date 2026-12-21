# 参考数据（原版标准答案）

由 `tools\模型比对\导出原版.py <任务>` 在原版 1.21.1 客户端里生成，**不要手改**；要改就重新导出。

## winch\（航空学·绳索绞盘）
| 文件 | 内容 |
|---|---|
| `winch.json` | 总表：转速和时刻取样、位置、光照方向（diffuse）、配置值、SpriteShift、零件模板、12 个方块状态（形状/碰撞/渲染层/静态面）、各帧文件名 |
| `frames\<朝向>_<along\|across>.json` | 每个状态 23 帧：5 转速 × 4 时刻（系着绳）+ 1 帧不系绳 + 2 帧换位置（测齿轮错位） |
| `rope.json` | 5 种绳形（直、斜、下垂……）的绳段、绳结矩阵 |
| `placement.json` | 放置结果 1584 行：邻居 × 点的面 × 水平朝向 × 俯仰 × 潜行 → 方块状态 |
| `item.json` | 物品 9 种摆放场合的顶点 |
| `speed.json` | rpm → getMovementSpeed |
| `_status.txt` | `ok` 才算这次导出完整 |

### 一帧的格式（`frames[i]`）
- 输入：`pos`、`rpm`、`ticks`、`partial`，以及 `rope_attached`。
- 中间值，方便单独测公式：`render_time`、`rotation_offset_deg`、`angle_rad`、`movement_speed`、`client_angle`。
- `parts[]`：按画的顺序列出零件。每个零件有：
  - `name`；
  - `matrix_3x4_row_major`：模板位置到实际位置的变换，单位是方块，以方块角为原点；
  - `fit_ok`；
  - `sprite_from` / `sprite_to`：滚动前后的贴图；
  - `uv_shift_px_u` / `uv_shift_px_v`：贴图内的像素偏移；
  - `light`、`color`（原版已把明暗乘进颜色）、`layer`。
- `vertices`：原始顶点，每行 18 列，列的含义见同一帧的 `vertex_format`。
- **法线不可信**，比对时不比法线（见 `引擎坑清单.md`）。

## 机械动力（Create 6.0.10）
全部由 `tools\模型比对\导出原版.py <任务>` 生成（每个约 40 秒）。零件名规则：`<来源> <缓存键>`，缓存键是 PartialModel 名（如 `create:block/mechanical_press/head@north`，@ 后是 partialFacing 的朝向）或方块状态（如 `create:shaft[axis=z,waterlogged=false]`）。`create.bin` 里的模型名 = `create/` + 去掉 `create:` 的部分，对照见 `create\产出\create_parts.json`。

| 目录 | 任务 | 内容 |
|---|---|---|
| `inventory\` | inventory | `facts.json`（方块、状态、外形、硬度、标签、物品）；`inventory.json`（每个方块的模型类和渲染形状、方块实体的渲染器和 Flywheel 视觉、物品渲染器、实体、零件模型、贴图位移、声音、粒子、界面、流体、配方类型；`chunk_vs_json` = 区块网格实际画的面和 JSON 不一样的方块） |
| `ber\<方块实体>.json` | ber | 每个方块实体：状态 × 转速 {0, 32, -96} × 时刻 {(0,0), (13,0.5)}（状态多于 24 个的只取默认 + 逐个属性换值）。`frames[i]`：`block/state/rpm/ticks/partial/vertex_count/parts[]`；零件字段同绞盘（`name`、`matrix_3x4_row_major`、`fit_ok`、`sprite_from/to`、`uv_shift_px_u/v`、`light`、`color0`、`layer`）；`kind: other` = 不是零件（物品、流体、文字），只给贴图和顶点段。`templates` = 零件不加变换时的顶点。`_index.json` 是每种的汇总 |
| `entity\entities.json` | entity | 9 种实体默认数据下的画面（只有蓝图有东西；包裹、结构看 scenario） |
| `item\items.json` | item | 9 个自定义物品渲染器 × 6 种摆放场合 × 2 个时刻，按零件切分 |
| `ct\ct.json` | ct | 136 种连接贴图方块：每个状态每个面的规则（原贴图、连接贴图、CT 类型、表格边长），以及单放 / 沿 x、y、z 一排 3 个 / 3×3×3 时每个面用的格子 `[原贴图, 连接贴图, 列, 行]` |
| `place\placement.json` | place | 591 种方块的放置结果：邻居情形（没邻居；动力方块加 6 个方向的轴；有连接属性的加 6 个方向的同种方块）× 点的面 × 视线朝向 × 潜行 → 状态 |
| `place\wrench.json` | place | 237 种方块：扳手点每个面后的状态 |
| `place\transform.json` | place | 378 种方块：旋转 90°、左右镜像、前后镜像后的状态（结构、蓝图要用） |
| `scenario\<场景>.json` | scenario | 真实世界里逐刻录制：`setup` 是执行的命令（场景文件 `tools\模型比对\场景\create.json`），`frames[i]` = `t`、`anim_ticks`、`watch`（每个盯着的方块：状态、客户端/服务端 NBT（和上一帧一样就不写）、渲染器零件，格式同 ber）、可选 `entities` |

比对时：零件顺序、名字、矩阵（容差 1e-4 格）、贴图滚动一致就算对；法线不比。
