# Proposal

## Why

动力传播和加工需要真实的方块状态、物品和方块实体类型。旧研究包裁去了流体、合并了铜粒，还改了资源名，无法作为运行时登记表。

## What Changes

- 在 mods/create 移植 Create 6.0.10 的注册、静态外观、放置、扳手转向和结构变换。无原包默认关闭，有原包时启用对应的 Rust 模组。
- 注册代码照 1.21.1 原件，接口映射到 26.3。模型、贴图、语言和声音只读玩家的 jar，不分发导出数据。
- 动力网络和加工另立变更。Flywheel 和 Ponder 各自独立。底层缺口交对应开发线。

## Capabilities

### New Capabilities

- `create-registry`：机械动力内容登记、静态显示和方块方向。

### Modified Capabilities

## Impact

涉及 mods/create 及其 DLL、modlist、modload 的已知模组名、工作区依赖和本机测试清单。不新增协议包。查过 Horizon 833aa39ae 的 horizon-world/src 和 horizon-client/src/game。第 1 组是本项目的模组入口，第 2 至 4 组均为 Create 专有登记及行为，第 5 组是本项目验收，均无可搬的 Horizon 实现。复用现有原版接口，若需新增原版行为先交底层线。
