# Spec Delta

## Purpose

让玩家用原始机械动力资源包在单人和专用服务器中查找、拿取、放置和调整机械动力方块，并为后续动力及加工提供一致的状态和类型标识。

## ADDED Requirements

### Requirement: 可选加载
系统 SHALL 默认关闭 create。已安装配套 Rust 模组时按原 jar 的模组标识启用，资源版本声明为 6.0.10。

#### Scenario: 空目录
- **WHEN** 不指定模组且模组目录为空
- **THEN** 选择结果没有 create，原版注册表没有 create:shaft

#### Scenario: 原包
- **WHEN** 在安装了配套 Rust 模组的环境放入 1.21.1 的 6.0.10 原包并启动
- **THEN** 客户端和服务器各加载一次 create，资源来自该包，兼容桥不重复装载

### Requirement: 登记原件内容
模组 SHALL 保留原命名空间、状态属性、默认值、外形、方块实体关联和物品属性。

#### Scenario: 登记表对照
- **WHEN** 冻结注册表并按完整标识枚举
- **THEN** 对照 inventory/facts.json 和 inventory/inventory.json 逐项匹配 643 种方块、31389 个状态、699 种物品及 115 种方块实体，蜂蜜和巧克力流体方块均存在，两种命名空间的铜粒编号不同

#### Scenario: 创造栏
- **WHEN** 打开 create:base、create:palettes 和搜索
- **THEN** 页内和搜索各自的条目、顺序及可见性分别等于 AllCreativeModeTabs 的生成结果

### Requirement: 原包外观和声音
模组 SHALL 从原包取得静态模型、贴图、声音和翻译，保留原件的分层渲染。

#### Scenario: 资源键
- **WHEN** 装入原包并烘焙
- **THEN** 两页标题与原包对应语言键一致，声音事件和引用与 sounds.json 一致，静态模型的父模型、贴图和变体均可解析，动态部分不重复烘进区块

#### Scenario: 实机静态外观
- **WHEN** 手持并放置安山机壳，近看和正常距离观察
- **THEN** 物品与世界中各面匹配原包 andesite_casing 模型和纹理，没有缺图色块或透明空洞

### Requirement: 放置和转向
模组 SHALL 依照原件计算放置、扳手旋转、结构旋转和镜像，保留不变及拒绝结果。

#### Scenario: 放置矩阵
- **WHEN** 重放 place/placement.json 中 591 种方块各环境、面、命中点、朝向及潜行组合
- **THEN** 每格状态或拒绝结果与导出一致，导出异常单独列出

#### Scenario: 扳手与结构
- **WHEN** 按 facts.json 的状态顺序测试六面扳手、顺时针九十度及两种镜像
- **THEN** 237 种扳手结果与 place/wrench.json 一致，378 种变换与 place/transform.json 一致，其余未列变换的状态保持不变
