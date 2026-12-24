# 改动前的渲染对照数据（mod-client-render 1.5）

在 mod-client-render 改 `Hands::build`、`player_model::pose`、`player_model::build` 之前，用当时的代码生成的。
场景「不取消时和原来一样」「没有处理器时不变」「画出来的手臂跟着改」等拿改动后的输出和这里逐字节比。

## 生成时的条件

都在子进程里（`testkit::in_child`），进程里最先调 `testkit::install_item_visuals()`（后备样子加上石头、熔炉、箱子的整格物品模型）。
没有装任何模组，没有处理器。

- 玩家：`Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival)`，其余是默认值（朝向 0、俯仰 0）。
- `hand_empty.bin`：`Hands::default()`，`hands.build(&mut verts, &p, 1.0, Mat4::IDENTITY, [1.0, 0.0], None, None)`（部分刻 1、视角晃动单位矩阵、光照 (1, 0)、没有地图、没有搬东西）。
- `hand_stone.bin`：同上，先设 `hands.shown = Some(Stack::named("stone", 1).unwrap().id)`、`hands.height = hands.height_o = 1.0`（手已经举起来）。
- `pose_*.bin`：`pose(&p, 1.0, 0.0, false, false)`（部分刻 1、没在挥手、右手没拿东西、不画跑酷动作）：
  - `pose_stand.bin`：上面的玩家。
  - `pose_walk5.bin`：另一个同样的玩家，`walk = WalkAnimation { speed_old: 0.8704, speed: 0.92224, position: 3.61664 }`（目标速度 1、系数 0.4 走了 5 刻），`tick_count = 5`。
  - `pose_crouch.bin`：`pose = Pose::Crouching`。
  - `pose_swim.bin`：`pose = Pose::Crawling`，`swim_amount = swim_amount_o = 1.0`，`swimming = true`。
- `third_person.bin`：`build(&mut verts, &p, 1.0, DVec3::new(0.5, 65.62, 4.5), Show::All, 0.0, None, None, Default::default(), [1.0, 0.0], p.y_rot, true)`（相机在玩家背后 4 格、眼睛高度，不拿东西，不带枪，身上没东西，画跑酷动作）。

## 格式

都是小端。

- 顶点文件（`hand_*.bin`、`third_person.bin`）：先 `Verts.solid`，再 `Verts.glass`。每一段是一个 `u32` 顶点数，接着每个顶点 72 字节：
  `pos` 3 个 `f32`、`uv` 2 个 `f32`、`normal` 3 个 `f32`、`color` 4 个 `f32`、`light` 2 个 `f32`、`info` 4 个 `u32`（`gfx::EntityVertex` 的字段顺序）。
  生成时 `Verts.solids`、`Verts.geos` 都是空的。
- 姿势文件（`pose_*.bin`）：6 个部位依次是头、身体、右臂、左臂、右腿、左腿，每个部位 6 个 `f32`：`x`、`y`、`z`、`x_rot`、`y_rot`、`z_rot`，一共 144 字节。
