# 多 AI 协作规则（2026-12-21 起）

这个项目同时有三个 AI 在干活，彼此看不到对方的对话。用户在中间传话，另有一个"总管"会话负责协调和写提示词。
**每个 AI 开工前先读这份文件；要动别人那一块的东西，先在下面"接口变更登记"里写一行。**

## 一、三条线和各自的地盘

| 线 | 负责 | 自己的地盘（可以随便改） | 自己的文档 / 记忆 |
|---|---|---|---|
| **A 底层 + 模组** | 引擎底层、所有模组搬运（现在：通用机械 M-E → M-F → CC） | `crates\` 下除 `phys` 以外的全部 crate、`shaders`、`rules`、`run\presets`（内置的几个预设）、`tools\*导出\` | `docs\总纲\计划.md`、`docs\交接单\*.md`；记忆 `project-mc-from-scratch` |
| **B 物理** | 物理内核 `phys`（替代 Sable），之后搬机械动力本体 + 航空学 | `crates\phys\`（新建）、它自己的基准/测试程序 | `docs\物理\物理引擎设计.md`、`docs\物理\P5接入方案.md`；记忆 `project-mc-scratch-physics` |
| **C 模型研究** | 研究要搬的模组的模型/动画/贴图怎么搬才不出错，出规范、清单、参考数据和比对工具 | `research\`、`tools\模型比对\` | `research\` 里的文档；记忆 `project-mc-scratch-models` |

- C **不改 `crates\`、`shaders\`、`rules\` 里的任何代码**，只读、只跑（跑客户端要带 `--offscreen` 和自己的测试世界名）。
- B 在 P1–P4 阶段**只动 `crates\phys`**（依赖 `world`、`glam` 只读用它们的公开接口）。P5 起要接渲染、实体、射线（会改 `client`、`world`、`sim`），**开始前先写"接入方案"给用户**，列出要改哪些文件、哪些函数，用户转给 A 确认后再动。
- A 改 `world::Section`、`world::blocks`、`world::mesh`、`sim::collide`、`sim::level::View` 这些 B 依赖的公开接口时，在下面登记一行。

## 二、共用的东西（三方都要守）

- **编译**：三方共用根目录的 `target\`。cargo 会自己排队（看到 `Blocking waiting for file lock` 就等，别另开 `CARGO_TARGET_DIR`，别 `cargo clean`）。
- **不能把别人弄坏**：所有 crate 在同一个 workspace 里，任何一个 crate 编不过，所有人都编不过。改完共用 crate 立刻 `cargo check`，不能留半截。
- **`cargo fmt` 只对自己改过的文件跑**，别 `--all`。
- **游戏在跑时链接会失败**：编译后看 exe 时间戳确认真的更新了。别关用户开着的游戏。
- **存档**：用户的存档（`run\saves\` 里不是自己建的）绝不碰。测试世界名带前缀：A 用 `t_`，B 用 `phys_`，C 用 `model_`；测完删自己的。
- **截图自测**：一律 `--offscreen`；`run\options.json` 别改（改了要还原）。
- **目录**（2026-12-22 整理，见根目录 `README.md`）：仓库根目录就是 Cargo 工作区（`Cargo.toml`、`crates\`），`shaders\`、`rules\` 是源码带的数据；游戏写的东西（存档、设置、预设、截图、跑分）都在 `run\`，由 `client\src\paths.rs` 统一给路径，**新代码要读写运行时文件，一律从 `paths.rs` 取，不要写相对路径**。文档在 `docs\`，原版源码和参考光影在 `reference\`。文档放进对应的 `docs\` 子目录，不要再丢到根目录。
- **git**：根目录是 git 仓库（只在本机，主分支 `main`）。做完一段就提交，**只 `git add` 自己改的文件**（别 `git add -A`，会把别人的半截改动一起提交），提交信息开头写线名，比如 `A: …`、`B: …`、`C: …`。
- **记忆**：每条线只写自己那个记忆文件；`MEMORY.md` 只改自己那一行。
- **C 盘紧**：自己产生的临时文件、改名的 exe、测试目录用完就删。

## 三、交接点

- **C → A / B**：C 写的"渲染清单"和"引擎坑清单"放在 `research\`。A 和 B 搬任何**带动画 / 特殊渲染**的方块或物品之前，先看 `research\` 里有没有对应清单，有就照着逐条勾。
- **B ← C**：机械动力、航空学（含绳索绞盘）的模型动画研究成果，是 B 将来搬这两个模组的输入。
- **A ↔ B**：P5 接入方案（见上）。

## 四、接口变更登记（谁改了别人依赖的东西，写一行）

| 日期 | 谁 | 改了什么 | 影响谁 |
|---|---|---|---|
| 2026-12-22 | 总管 | 目录整理：文档挪进 `文档\`、参考挪进 `参考\`、运行时数据挪进 `运行\`；`client` 新增 `paths.rs`，删了 `gui::menu::SAVES`、`options::FILE`、`PRESET_DIR` 三个常量 | A、B、C（旧路径都失效了；client.exe 已重编） |
| 2026-12-22 | 总管 | 改成标准工作区：`engine\` 拆掉，`Cargo.toml`、`Cargo.lock`、`rust-toolchain.toml`、`crates\`、`shaders\` 提到根目录，`engine\规则` → `rules\`，编译产物在根目录 `target\`；顶层目录改英文：`文档`→`docs`、`工具`→`tools`、`参考`→`reference`、`运行`→`run`、`模型研究`→`research`（子目录名不变）；git 主分支 `master` 改名 `main` | A、B、C（在根目录跑 cargo；旧路径全部失效，代码、脚本、文档里的引用已经跟着改；各自记忆里的路径自己更新） |
