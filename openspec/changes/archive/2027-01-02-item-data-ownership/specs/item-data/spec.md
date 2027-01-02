# item-data Specification

## MODIFIED Requirements

### Requirement: 读写物品的数据走方法
物品的名字、组件补丁、烟花和科技数据 SHALL 用 `sim` 给的类型和方法读写。这些数据 SHALL NOT 有编号，也就没有登记和解释编号的函数。

#### Scenario: 搜代码
- **WHEN** 搜 `crates/`、`mods/` 下全部 `.rs` 文件里的 `title_id(`、`title_text(`、`patch_id(`、`firework_id(`、`data_tag(`、`item_data(`
- **THEN** 一处都没有

#### Scenario: 写进去读出来一样
- **WHEN** 给一根木棍起名「甲」、加上堆叠数 7 的补丁，给一枚烟花装两颗星，给能量板存 1234 焦耳
- **THEN** 从方法读出来的名字、补丁、烟花和科技数据都和写进去的相同，去掉名字以后 `Name` 是空的

## ADDED Requirements

### Requirement: 物品的数据跟着物品
物品的名字、组件补丁、烟花、科技数据和容器里的东西 SHALL 由物品自己带着（对照 26.3 `ItemStack` 的 `PatchedDataComponentMap`）。内容相同的 SHALL 只存一份；没有这些数据的物品 SHALL NOT 分配内存。

#### Scenario: 一样的内容叠得到一起
- **WHEN** 分两次造出名字、补丁都相同的两叠木棍，各 3 个
- **THEN** 两叠相等，`put` 到同一格以后是 6 个，活着的数据只多一条

#### Scenario: 不一样的叠不到一起
- **WHEN** 两叠木棍只有名字不同
- **THEN** 两叠不相等，`put` 返回放不下的数量是整叠

#### Scenario: 普通物品
- **WHEN** 造一叠没有数据的石头，复制 100 次
- **THEN** 活着的数据条数不变

### Requirement: 没有物品拿着就释放
最后一叠带着某份数据的物品没了以后，这份数据和去重表里的那一条 SHALL 一起释放，服务端和客户端都一样。

#### Scenario: 造了又丢
- **WHEN** 各造 1000 件名字、补丁、烟花、容器内容都互不相同的物品，放进箱子、扔成掉落物再清掉
- **THEN** 活着的数据条数回到造之前

#### Scenario: 客户端看过又没了
- **WHEN** 客户端收到 1000 件数据互不相同的物品，服务端再把它们清掉，客户端收到更新
- **THEN** 客户端活着的数据条数回到收到之前

#### Scenario: 几个线程同时造和丢
- **WHEN** 8 个线程同时反复造、丢同样的 16 份数据
- **THEN** 不卡死；任何时刻内容相同的两叠都相等；全部丢掉以后活着的条数回到开始之前

#### Scenario: 改名只留新的
- **WHEN** 在铁砧里对同一件物品连打 1000 个不同的名字，不取出来，再关掉铁砧
- **THEN** 活着的数据条数回到打开铁砧之前

### Requirement: 容器里的东西存在物品上
装着东西的容器物品写进存档时 SHALL 带着里面的东西（对照 26.3 `ItemContainerContents`）。

#### Scenario: 存了再读
- **WHEN** 一个装着 3 种东西的潜影盒放在箱子里，存档再读
- **THEN** 潜影盒里还是那 3 种东西和数量

#### Scenario: 套得很深的存了再读
- **WHEN** 一个套了 512 层的盒子放在箱子里，存档再读
- **THEN** 这个区域读得出来，最里面的东西还在


### Requirement: 兼容桥不留数据
交给 Java 的物品 SHALL 带着数据，在 Java 里复制、放回引擎以后 SHALL 和原来相同。Java 的对象被回收以后 SHALL NOT 再占着数据。

#### Scenario: 从 Java 走一圈
- **WHEN** 模组的方块实体把一件起了名字、带补丁的剑从一格挪到另一格
- **THEN** 剑的名字、补丁和磨损不变

#### Scenario: Java 不用了就释放
- **WHEN** 模组每刻读 1000 件数据互不相同的物品，物品清掉以后请求 Java 回收
- **THEN** 5 秒以内活着的数据条数回到开始之前
