# Proposal

## Why

创造栏现在从同一份物品编号列表生成分类和搜索。模组不能只把一种组件变体放进搜索，也不能把分类中的物品从搜索排除。

## What Changes

- 对照 reference/原版源码-26.3/net/minecraft/world/item/CreativeModeTab.java 的 TabVisibility、ItemDisplayBuilder 和 CreativeModeTabs.java 的 SEARCH，按物品与组件分别保留两个有序集合。
- 对照 reference/NeoForge-26.3/src/main/java/net/neoforged/neoforge/event/BuildCreativeModeTabContentsEvent.java，在已有客户端事件总线上开放分类页内容构建事件，支持按可见性增删和定位插入。
- 对照 reference/原版源码-26.3/net/minecraft/client/gui/screens/inventory/CreativeModeInventoryScreen.java，使用构建后的分类、搜索和提示归属。以中性测试模组验证，不加任何特定模组的分类、零件或规则。
- 移植 Horizon 833aa39ae 的 crates/horizon-client/src/creative/catalog.rs、game/interface/creative_screen.rs 和 game/native_hooks/build_creative_mode_tab_contents.rs，复用现有物品、注册表和界面。

## Capabilities

### New Capabilities
- `mod-creative-tabs`：创造物品分类与搜索可见性。

### Modified Capabilities

无。

## Impact

涉及 modapi 和客户端创造物品栏。保留已有 CreativeTab 注册方式和物品变体来源，不改网络、存档或模组加载。
