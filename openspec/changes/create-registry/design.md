# Design

## Context

原件为 Create 6.0.10（1.21.1）。引擎和 NeoForge 接口以 26.3 为准。研究资料位于主工作区 research/参考数据，仅用于本机核对。

## Goals / Non-Goals

完成可选加载、登记、静态资源、放置和方向变换。动力网络、加工逻辑、动画、Flywheel、Ponder 分开实施。不引入 Java 兼容桥依赖，不移植旧存档。

## Decisions

1. 入口照 com/simibubi/create/Create.java 构造函数的登记次序，以 Registrar 代替 Registrate，仿 Waddles 用 resources_from_jar 声明版本。modlist::ALL、OPTIONAL 和 modload::KNOWN 同步。按规划会话 16:13 决定，启动器按验证过的 jar 放同版本发布的 create.dll，本机测试复制同次构建的 DLL。空目录不放 DLL。加载器选择策略不改。
2. 对照 AllBlocks、AllItems、AllFluids、AllBlockEntityTypes 静态注册及方块构造器、createBlockStateDefinition、getShape 和 getCollisionShape，将同构系列写成 Rust 注册函数，保留完整键。状态按属性对应，不依赖内部编号相等。AllCreativeModeTabs 的 accept、applyOrderings 和 outputAll 分开处理页内和搜索，依赖 A3。原始状态和物品清单只作测试输入，产品不读研究目录。
3. 资源由现有包系统在加载时读取。对照原 jar 的 blockstates、models、lang、sounds.json 和 AllSoundEvents，区分区块几何与方块实体绘制的零件。按 inventory 的 chunk_vs_json 与 ct/ct.json 核对，连纹和换图规则留在模组。A1、A4、R1 由资源线提供，缺接口时登记并先做独立任务。
4. 逐类移植 getStateForPlacement、IWrenchable.getRotatedBlockState、onWrenched 及覆写、rotate、mirror。保留原分支次序、邻居、潜行和空结果。测试按 place 文件 note 展开，状态索引通过 facts 的属性解码，绝不把答案表作为产品分支。
5. 本机文件测试登记在 tools/ci/test.ps1。增加 release 测试视图走真实按键，在默认单人独立线程及专服查看手中物、物品栏、放置和转向。截图前按原模型列出逐面预期。用原版目录与加装原包目录分别验证，另测所有本机包共存。

## Risks / Trade-offs

本机 facts.json 的 699 条物品 components 全是 DataResult 接口不匹配的报错，部分创造栏 patch 也报同样的错。只取可验证的标识、关联和页内次序作对照。堆叠、耐久、稀有度、食物等按 AllItems、AllBlocks 的 properties 和各物品构造器逐项验，特殊展示栈另对 AllCreativeModeTabs。方块 sound 字段是同声音的代表方块，experience_block 还只有问号，须回查原件的声音定义。

注册表在第一次访问时冻结，空目录和带包测试隔离进程。显卡上传容量只在实机验证。资源缺失、版本不合、重复包沿用现有诊断，不能按匹配通过。遇到 26.3 表达不了的属性先报对应开发线。禁用时不分配专用表，不在走刻或绘制时打开压缩包。
