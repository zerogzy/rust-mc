# 模型比对工具（C 的地盘）

## 跑
```
python -I tools\模型比对\导出原版.py winch            # 编译 + 导出，约 30 秒
python -I tools\模型比对\导出原版.py winch --no-build # 跳过编译
```
- 会弹出一个游戏窗口，随后自己最小化，导完自动退出。
- 输出到 `research\参考数据\<任务>\`，`_status.txt` 为 `ok` 才算成功。
- 日志在 `原版客户端\last-run.log`。
- 测试世界 `model_ref` 每次跑完自动删除。

需要：
- 桌面上的 1.21.1 改写客户端（脚本会自动找含 `mc-rewrite\projects\neoforge\build\classes\java\main` 的目录）；
- JDK 21；
- pwsh 7：`build.ps1` 要用它跑，PowerShell 5 写出的参数文件带 BOM，javac 会报错。

## 目录
| 路径 | 是什么 |
|---|---|
| `src\modelref\ModelRef.java` | 入口：只在有 `-Dmodelref.run` 时工作。标题画面出来后建超平坦世界，等 40 刻后调用任务，然后退出 |
| `src\modelref\Capture.java` | 录顶点的 VertexConsumer；把图集 UV 反查成“贴图名 + 像素” |
| `src\modelref\Affine.java` | 最小二乘拟合 3×4 矩阵 |
| `src\modelref\WinchDump.java` | 绞盘任务（照这个写新任务） |
| `src\modelref\Json.java` | JSON 写出 |
| `build.ps1` | 编译出 `build\modelref.jar` |
| `libs\` | 从 Create / 航空学 / Sable 的 jar 里拆出的内嵌库，只用来编译 |
| `原版客户端\游戏目录\` | 独立的游戏目录：mods 里只放 Create 6.0.10、航空学 1.3.2、Sable 2.0.6 和 modelref，不碰原客户端的存档 |

## 加新任务
1. 照 `WinchDump.java` 新写一个 `XxxDump.run(Path out)`：
   - 直接 new 方块实体，设数据和时间；
   - 调用注册的渲染器；
   - 拿 `CachedBuffers.partial(...)` 当零件模板来切分顶点；
   - 写出 JSON。
2. 在 `ModelRef.java` 里按 `-Dmodelref.run` 的值分派到新任务。
3. `导出原版.py` 不用改；如果要新的 mod，把 jar 放进 `原版客户端\游戏目录\mods\`，内嵌库拆进 `libs\`。
4. 跑一次。每帧都要满足 `fit_ok` 全部为真，并且没有 `UNEXPLAINED` 零件。

## 审查现有游戏（只跑 engine 的 client.exe，不改代码）
- `审查资源.py <names.txt> <输出目录>`：照 assets crate 的规则，静态检查全部方块和物品的模型、贴图。
  - names.txt 由 `cargo test --release -p world --test integration -- dump_names:: --ignored` 生成，要先设 `DUMP_NAMES=<路径>`。
  - 默认读原版 jar 和 crates/assets/data/tech.bin。AUDIT_DATA 指定内置包目录，AUDIT_TECH 指定替代 tech.bin 的文件。AUDIT_EXTRA 用分号分隔额外的扁平叠加包路径，按填写顺序追加，后者优先。同名来源按顺序标为 demo、demo#2 等。缺少指定的文件会报错。不扫描地图数据或模组资源目录。
- `方块网格截图.py <names.txt> <输出目录> [起] [止]`：拍 `--ui-test blocks` 的网格，并在图上标方块名。
- `方块近拍.py <names.txt> <输出目录> 名字… | @名单文件`：逐个近拍指定方块，目标在准星那格。

## 机械动力任务（2026-12-21）
`python -I 导出原版.py <任务>`，任务：`inventory`、`ber`、`entity`、`item`、`ct`、`place`、`scenario`。输出格式见 `research\参考数据\README.md`。
- `原版客户端\游戏目录\config\flywheel-client.toml` 的 `backend` 必须是 `flywheel:off`，否则动力方块的渲染器不画。
- `MODELREF_ONLY=a,b`：**按方块实体类型（ber）或场景名（scenario）过滤**，不是任务名；设了以后不清空输出目录（只覆盖跑到的那些文件）。注意 ber 的 `_index.json` 也会被覆盖成只含这几种。
- `MODELREF_SCENARIOS=<名字>`：场景文件 `场景\<名字>.json`，默认 `create`。场景格式：`name`、`setup`（命令，`~` 相对场景原点 = 玩家位置 +8x）、`watch`（盯的方块）、`ticks`、可选 `entities`。每个场景开始前会清 ±12 格、杀掉非玩家实体。
- `审查资源.py` 可设 `AUDIT_EXTRA=路径;路径`，把额外的 bin 叠在最后检查（如 `research\create\产出\assets\data\create.bin`）。

| 文件 | 任务 |
|---|---|
| `InventoryDump.java` + `Facts.java` | inventory |
| `BerDump.java` | ber（零件切分、后备零件库 `PartialModel.ALL`，其他任务复用它的静态方法） |
| `EntityItemDump.java` | entity、item |
| `CtDump.java` | ct |
| `PlaceDump.java` | place |
| `ScenarioDump.java` | scenario（多刻任务） |
