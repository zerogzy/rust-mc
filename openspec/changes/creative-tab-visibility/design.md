# Design

## Context

已有 CreativeTab 提供标题、图标和编号。物品行为生成变体。当前 Tab::Search 在展开变体前按编号去重，提示也只查编号。附魔书在分类只给最高级，搜索给所有等级，需要保留。

## Goals / Non-Goals

目标是每个分类独立构建两份内容和最终搜索并集，支持客户端模组按栈编辑。保留静态注册接口、原版物品顺序和现有容器交互。模组自己的分类规则、权限选项、动态注册页签和其他物品浏览器的展示规则不在本次范围。

## Decisions

1. 移植 Horizon 833aa39ae crates/horizon-client/src/creative/catalog.rs 的有序并集和候选索引。以 Stack::same 检查物品及组件，不计数量。索引仅加速候选查找，顺序取首次出现。对照 26.3 CreativeModeTab.ItemDisplayBuilder 与 CreativeModeTabs.SEARCH。旧 CreativeTab 静态物品默认两处都展示，书和蓝图沿用已有展开。
2. 移植同版 game/native_hooks/build_creative_mode_tab_contents.rs 的逐页调用和 game/interface/creative_screen.rs 的构建缓存。复用 ClientBus，按 NeoForge 26.3 BuildCreativeModeTabContentsEvent 提供只读列表、分类键、末尾添加、首部与前后插入、删除和条件删除。按原件先处理分类再处理搜索，错误返回 Result。按注册表顺序遍历，原版页用原版键，模组页用登记键。旧技术页没有登记键，保留既有内容。
3. 仅在创造界面需要时构建，切页、改查询、悬停不重发。附魔集合更换时刷新。分类页只显示分类集合非空的页，搜索并集包括只有搜索内容的分类。提示按分类的搜索集合判断。对照 26.3 CreativeModeInventoryScreen。客户端测试用独立中性模组，不要求第三方包。

## Risks / Trade-offs

重复、数量错误与锚点缺失均需明确报错。检查附魔书、同编号不同组件、空分类与翻页行为，避免把物品悬停和每帧绘制变成全目录重建。测试真实点击复制的组件。
