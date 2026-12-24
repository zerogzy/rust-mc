# levelgen-noise Specification

## Purpose


照原版 26.3 从官方 jar 读噪声设置和密度函数，算出随机数、噪声、噪声路由的每一项，填出主世界区块的石头、水和空气；有带洞穴的完整取法和地下实心的底层取法，底层取法能只算地表上下一段。结果和原版逐位一致，和线程数、先后次序无关。只有算法，还没接进世界生成。

## Requirements

### Requirement: 随机数和原版一致
crate SHALL 提供原版 26.3 的 `XoroshiroRandomSource` 和 `LegacyRandomSource`，以及按位置（`at`）、按名字（`fromHashOf`）派生的工厂；同一种子、同一调用次序得到的每个数 MUST 和原版逐位相同。

#### Scenario: 顺序取数
- **WHEN** 用对照数据里的种子依次取 int、有上限的 int、long、float、double、boolean、高斯数
- **THEN** 每个值和原版导出的逐位相同，两种随机源都是

#### Scenario: 按位置和按名字派生
- **WHEN** 从同一个种子的工厂按若干坐标（含负坐标）和若干名字派生，再取数
- **THEN** 每个值和原版导出的逐位相同

### Requirement: 噪声和原版一致
crate SHALL 按官方 jar 的 `noise/*.json` 造出普通噪声，并提供 `BlendedNoise` 和 `SimplexNoise`；采样值 MUST 和原版逐位相同。

#### Scenario: 每个登记的噪声
- **WHEN** 对官方 jar 里的每个噪声，用对照数据的种子在若干坐标（含负的、小数的、百万格以外的）采样
- **THEN** 每个值和原版导出的逐位相同

### Requirement: 读官方 jar 的世界生成数据
crate SHALL 从给定路径的官方 jar 读 `data/minecraft/worldgen/` 下的密度函数、噪声、噪声设置、地表规则和群系，不打包任何官方数据。数据缺失或不认识时 MUST 返回说明是哪个文件的错误，不崩溃。

#### Scenario: 全部噪声设置都读得进来
- **WHEN** 读官方 jar，再取 overworld、large_biomes、amplified、nether、end、caves、floating_islands 七套噪声设置
- **THEN** 都成功，且路由的八项都能建成采样器

#### Scenario: 不认识的密度函数类型
- **WHEN** 数据里有一个 `type` 不认识的密度函数
- **THEN** 返回错误，内容含那个文件的名字和那个类型

#### Scenario: 没有这个 jar
- **WHEN** 给的路径不存在，或者不是 zip
- **THEN** 返回错误，不崩溃

#### Scenario: 引用成环
- **WHEN** 两个密度函数互相引用
- **THEN** 返回错误，不会无限递归

### Requirement: 密度函数和原版一致
主世界噪声路由的每一项，按单点采样和按体积采样 MUST 都和原版逐位相同，包括缓存、切片、插值带来的末位差别。

#### Scenario: 路由各项按单点
- **WHEN** 用对照数据的种子和位置，对路由八项逐点采样
- **THEN** 每个值和原版导出的逐位相同

#### Scenario: 路由各项按体积
- **WHEN** 对对照数据里的区块，用整块体积采样路由各项
- **THEN** 每个值和原版导出的逐位相同

#### Scenario: 和采样的先后、线程无关
- **WHEN** 同一批区块按不同的次序、在不同的线程上生成
- **THEN** 每个区块的方块相同

### Requirement: 完整取法
完整取法 SHALL 照噪声设置原样（含洞穴密度）填默认方块、默认流体、岩浆和空气。含水层不做，流体按原版没有含水层时的规则填。

#### Scenario: 每个方块和原版一致
- **WHEN** 用对照数据的种子生成那一批区块，不铺地表
- **THEN** 每个方块和原版（去掉含水层）导出的相同

### Requirement: 底层取法
底层取法 SHALL 从路由里去掉洞穴、洞口和面条洞的密度，其余不变，使地下是实心的。噪声设置里找不到该去掉的部分时 MUST 返回错误。

#### Scenario: 和原版去掉那几项后一致
- **WHEN** 用底层取法生成对照数据里的那一批区块，不铺地表
- **THEN** 每个方块和原版代码用去掉那几项的路由导出的相同

#### Scenario: 地下没有洞
- **WHEN** 用底层取法生成区块，看初步地表高度（路由的 `chunk_surface_level`，向下取整再减 8，原版地表规则用的也是这条线）以下的方块
- **THEN** 全是默认方块

#### Scenario: 地表不低于完整取法
- **WHEN** 同一区块用两种取法各生成一次，比每一列最高的默认方块
- **THEN** 底层的不低于完整的，且多数列相等

### Requirement: 只生成地表上下一段
crate SHALL 能只算地表附近一段的方块，段以下一律当默认方块，用于省时间。

#### Scenario: 和整列生成的一致
- **WHEN** 用底层取法对同一区块分别整列生成和只生成一段（都铺地表）
- **THEN** 段内的方块逐格相同，段以上整列生成的结果里没有默认方块
