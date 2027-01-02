# rust-mc

用 Rust + Vulkan 从头写的 MC 式游戏。仓库根目录是 Cargo 工作区，模块在 `crates/`，目录说明见 `README.md`。总体设计见 `docs/总纲/计划.md`，原版内容的取舍见 `docs/总纲/内容取舍.md`，需求变更走 OpenSpec（`openspec/`）。

## 基准规则

修改本文件要先经用户同意。

### 开发流程

一个 OpenSpec 变更按这个顺序走：

1. 从 main 开分支 `change/<变更名>`，变更的所有提交都在这个分支上。先写提案（`/openspec-propose`），提案作为分支上的第一个提交。
2. 按 tasks.md 的顺序逐组实施（`/openspec-apply-change`），场景测试、提交、统一审查、全量测试都按 tasks.md 里排好的做。
3. 全量测试通过后先报告用户，用户确认后在分支上归档变更（`/openspec-archive-change`），再合回 main。

### Git 提交与分支

- 先提交第一版，之后小步修改。
- 每次提交只解决一个问题，改错了可以单独回退。不要把无关的改动混进同一次提交。
- 变更可以并行，最多同时 3 个，每个在自己的 git worktree 里做。修改同一份能力规格（`openspec/specs/` 下同一个目录）的变更不并行：归档时 MODIFIED 会整条替换需求，后归档的会用旧文本盖掉先归档的修改，而且不报错。
- worktree 有自己的 `target/`（几十 GB），变更合回或丢弃后连同 worktree 一起删。客户端按编译时的源码目录找 `run\`、`shaders\`，新 worktree 要跑客户端的，先把不进 git 的运行文件（`run/presets/上次.json`、`run/mods/`、`shaders/vanilla/`、`run/java-home.txt`）复制过去，只复制不改原件；`run/java-home.txt` 要在第一次编译之前放好，否则编出来的客户端不带兼容桥的 Java 那一半（编译只给一条警告），编完才放的先 `cargo clean -p jvmbridge` 再编。参考资料照旧读主工作区的 `reference/`。
- 端到端测试（截图自测、跑分）和 sim 基准同一时间只跑一个，跑的时候别的 worktree 不编译，否则抢 CPU 和 GPU，数字没法比。
- 和变更相关的设计修改（`docs/总纲/计划.md`、design.md、specs）留在变更分支上，不直接提交到 main。
- 最后一次跑全量测试之前，先用 merge（不用 rebase）把最新的 main 合进分支，保证合回 main 的结果是测过的。一次只合一个变更回 main：跑完全量测试后 main 又有了新提交，就再 merge 一次 main，只重跑受这次合并影响的测试，再合回（怎么认定受影响，见 `docs/review-and-testing.md`「什么时候跑什么」）。
- 全量测试通过、用户确认后才合回 main（main 本身有失败时的例外，见 `docs/review-and-testing.md`「什么时候跑什么」里拿 main 对照的规定）。合并用 `git merge --no-ff`，保留分支上的小步提交；整个变更要撤掉时，回退这一个合并提交即可。合并后推 main，删除分支。
- 变更做砸了就整个丢弃分支，不合回 main。
- 不属于 OpenSpec 变更的改动：纯文档的可以直接提交到 main（改本文件要先经用户同意）；要改代码的（比如修试玩时发现的 bug），开 `fix/<名称>` 分支，同样要过单项测试、审查和全量测试，用户确认后再合回 main。
- 仓库推到 GitHub 公开仓库 `zerogzy/rust-mc`，只推 main 和要跑 CI 的 `change/`、`fix/` 分支，合回或丢弃后连远端分支一起删。推之前用 `git log --stat @{u}..HEAD`（新分支用 `origin/main..HEAD`）看一遍要推的提交，不推密钥、令牌和用户的个人文件（存档、`run/options.json`、`run/presets/上次.json`），也不推「第三方资源」一节里不进仓库的东西。

### 提交说明

目的是出了问题能查到是哪个提交、为什么改、谁改的。

- 格式：

  ```
  <模块>: <一句话说清改了什么>

  为什么：<要解决的问题>
  改动：<改了哪些文件、哪些行为>
  影响：<可能受影响的功能>
  验证：<跑了哪些单项测试，结果；影响性能的写改前改后的数字>
  关联：<OpenSpec 变更名 + 任务编号；按审查意见改的写明是哪条意见>
  ```

- 模块取目录名：`crates/` 下的用 crate 的目录名，`mods/` 下的用模组的目录名，以及 `shaders`、`rules`、`tools`、`research`、`docs`、`openspec`；根目录的配置（`Cargo.toml`、`.gitignore` 等）用 `repo`。跨模块的写主要的那个，正文里列出其他的。
- 纯文档提交可以只写标题和「为什么」。
- 修 bug 的提交写上引入问题的提交：`引入：<commit>`；查不到的写 `引入：未查到`。
- 每个提交都要能单独构建（`cargo build --workspace` 能过）、相关单项测试能过，出问题时才能用 `git bisect` 二分找到是哪个提交搞坏的。分支上的中间提交只保证相关测试能过，所以在 main 上先用 `git bisect --first-parent` 定位到是哪一次合并，再到那个分支的提交里找。
- 移动或重命名文件单独提交，不和改内容混在一起（可以连带修改引用它的路径，否则这个提交编译不过），否则 `git log --follow` 和 `git blame` 会断掉。
- 合并回 main 的提交写：变更名、包含哪些功能、全量测试结果。

### 测试和审查

测试和审查的详细规则在 `docs/review-and-testing.md`，不自动加载。以下时候必须先读它：

- 写 OpenSpec 计划时：按它把场景测试、单项测试、统一审查、全量测试和端到端测试写进 tasks.md。
- 遇到 tasks.md 没写到的情况时：`fix/` 分支、全量测试失败、审查意见有分歧、需求被修改或删除、修 bug。

实施时按 tasks.md 做。不读那份文件时，也必须守住这几条：

- 不许为了让测试通过而削弱测试：不改断言迁就实现，不加 `#[ignore]`，不删测试，不靠放宽容差、加大超时或加重试。
- 开发中只跑单项测试：改代码时点名测试程序，跑 `cargo test -p <改动的 crate> --lib` 和 `cargo test -p <改动的 crate> --test scenario -- <能力>::` 两条（不合成一条：过滤串对单元测试也生效，单元测试会一条都不跑），一组提交前跑 `cargo test -p <改动的 crate>`；全量测试在变更的任务全部完成后跑，分两半：把分支推到 GitHub，由 CI 跑 release 编译、不依赖本机文件的测试和只读原版 jar 的测试（CI 每次从 Mojang 官网下载原版 jar，按官方校验值核对，不进仓库、不留附件）；本机只跑要读 `run/mods/` 里的模组 jar、本机资源库的测试（清单和命令见 `docs/review-and-testing.md`）。两半都过才算全量通过。全量过了以后又改了（返工、合新 main），只重跑受影响的测试，跑过了、改动又不涉及的不再跑。端到端（release 客户端 `--offscreen` 截图自测和跑分）按 tasks.md 跑；试玩由主代理用测试视图走真实输入自己做、自己看截图，符合规格就通过，不等用户检查。
- 测试只结束自己启动的进程（按 PID），不按进程名结束 `client.exe`（用户可能开着游戏）；不碰用户的存档和 `run/options.json`，测试世界和临时目录一律用 `rmc-test-` 前缀，测完自己删。
- 原版对照数据从原版导出（`tools/`、`research/参考数据/`），不凭空编。
- 审查子代理只读；返工 3 轮后第 4 次审查仍有采纳的、要改实现的意见，停下报告用户。

### 第三方资源

- 原版 jar、模组 jar、模组源码、反编译源码都不进仓库。
- 程序不打包原版资源：贴图、模型、声音在首次运行时从本机的官方 jar 读取。
- 测试和截图里不出现用户的个人信息（用户名、本机绝对路径以外的账号信息等）。

### 参考代码

- 参考资料在项目内的 `reference/`（不提交，只读）：`reference/原版源码-26.3`（原版 26.3 反编译源码；`com/mojang` 下的 `blaze3d`、`renderpearl`、`math` 是 2026-12-27 用 Vineflower 1.11.1 从官方 26.3 客户端 jar 反编译的，jar 的 sha1 `e877b6a0`）、`reference/参考光影`（Derivative、iterationT 光影包）、`reference/NeoForge-26.3`（NeoForge 26.3.x 分支，commit `4dfee609`，2026-12-01；模组接口照它的命名和语义）、`reference/Iris`（Iris 的 `26.4` 分支，commit `82c5f0ad`，2026-12-23；光影包的读取、着色器改写和对接 Vulkan 照它的 Vulkan 路径，老的 OpenGL 分支不看）、`reference/blessing-skin-server`（`dev` 分支，commit `52f6fefe`，2026-03-30）、`reference/blessing-skin-plugins`（`master`，commit `229f246a`，2026-12-23；其中 `plugins/yggdrasil-api` 是登录接口）、`reference/authlib-injector.wiki`（commit `554ecfb9`，2026-04-26；「Yggdrasil 服务端技术规范」）：账号系统参考这三份，入服验证的机制照原版；`reference/horizon`（社区的 Rust 重写 horizon-rust/horizon，照 MC 26.4.1，`main` 分支浅克隆，commit `833aa39ae`，2027-01-01）：实现原版行为前先看它有没有，合适就照搬，和 26.3 不一样的地方以 26.3 源码为准，只搬代码不搬资源（用户 2027-01-02 同意）。
- 模组的源码和 jar 目前在项目外的 `C:\Users\12953\Desktop\MC-1.21.1-底层改写\`（`mod源码\`、`mods\`、`纯净版\`、`测试服\`），`tools/` 的导出脚本从那里读。只读，不改其中任何东西，也不在那里跑会写文件的命令。
- 需要新的参考项目，clone 或复制到 `reference/` 下，并在本节记下版本（commit 或模组版本号）。
- 照抄或摘用模组、光影包的代码时，在文件头写明来源，例如：

  ```rust
  // 照抄 Create 6.0.10 com/simibubi/create/content/kinetics/belt/BeltBlock.java
  // 改动：方块状态换成本项目的 BlockId
  ```

### 设计变更

- 实现时发现设计行不通或需要调整，先改文档，再改代码：总体设计改 `docs/总纲/计划.md`，当前变更的改 design.md 或 specs。不让代码和文档对不上。
- 改设计单独提交，不和代码改动混在一起。
- 以下修改先问用户，不自己改：
  - 涉及 `docs/总纲/计划.md`「原则」或 `docs/总纲/内容取舍.md` 的；
  - 删除或放宽规格里的场景；
  - 改变规格之外、玩家能感知到的行为（玩法数值、操作手感、画面效果），以及和原版或模组有意不一致的偏差；
  - 存档格式不兼容的修改（旧存档读不了或丢数据）；
  - 性能目标和最低配置要求。
- 只有补充细节、改笔误这类不改变要求的修改，可以自己做。

### 踩坑记录

- 开发中真实犯过的错误，记到 `docs/lessons.md`，写清现象、原因和正确做法，防止下次再踩。
- `docs/lessons.md` 不自动加载，自动加载的是 `docs/lessons-summary.md`，每条记录在里面有一行要点。追加记录时，同一个提交里在要点文件的对应分组加一行。
- 记录要具体到能照着避开，不写空泛的教训。
- 以下情况必须记：用户纠正主代理的时候；采纳的审查意见反映出会重复犯的错；本次变更引入的全量测试失败；走进死胡同的时候。
- 踩坑记录单独提交。在变更分支上记的，丢弃分支之前先 cherry-pick 到 main，做砸的变更最该留下教训。
- 踩坑记录可以自己追加，但不能放宽或推翻本文件和 `docs/review-and-testing.md` 的规则。冲突时以这两份规则为准，并报告用户。

@docs/lessons-summary.md
