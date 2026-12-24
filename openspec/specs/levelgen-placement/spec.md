# levelgen-placement Specification

## Purpose

照原版 26.3 决定地物放在哪：装饰用的随机数、整数和高度提供器、放置修饰器、主世界地物的总次序，结果和原版一致；数据从官方 jar 或任意文件读，读不懂的报错并带文件名。只有算法，还没接进世界生成。

## Requirements

### Requirement: 装饰用的随机数和原版一致
crate SHALL 提供原版的 `WorldgenRandom`，含 `setDecorationSeed` 和 `setFeatureSeed`；同样的种子和取数次序得到的每个数 MUST 和原版逐位相同。

#### Scenario: 顺序取数
- **WHEN** 用对照数据里的种子设好装饰种子和地物种子，依次取各种数
- **THEN** 装饰种子和每个数都和原版导出的相同

### Requirement: 提供器和原版一致
crate SHALL 支持官方 jar 的主世界地表地物用到的整数提供器、高度提供器和方块状态提供器；每次取的值和消耗的随机数 MUST 和原版相同。

#### Scenario: 整数和高度提供器
- **WHEN** 对对照数据里的每种提供器用给定种子连续取数
- **THEN** 每个值和原版导出的相同，取完以后随机数也停在同一处

#### Scenario: 不认识的类型
- **WHEN** 数据里有一个 `type` 不认识的提供器、谓词、修饰器或地物
- **THEN** 返回错误，内容含那个文件的名字和那个类型，不崩溃

### Requirement: 地物的总次序和原版一致
crate SHALL 从群系的 `features` 清单（11 个装饰阶段）算出每个阶段里地物的总次序；次序和编号 MUST 和原版相同，不做的地物也占编号。

#### Scenario: 主世界的总次序
- **WHEN** 读官方 jar，对主世界的全部群系算总次序
- **THEN** 每个阶段的地物名和先后都和原版导出的相同

#### Scenario: 次序成环
- **WHEN** 两个群系在同一阶段里把两个地物排成相反的次序
- **THEN** 返回错误，不崩溃也不死循环

### Requirement: 放置修饰器和原版一致
crate SHALL 支持官方 jar 的主世界地表地物用到的全部放置修饰器和方块谓词，按原版的先后逐个位置处理；得到的位置和次序 MUST 和原版相同。

#### Scenario: 每个放置配置给出的位置
- **WHEN** 对官方 jar 里主世界地表的每个 `placed_feature`，在对照数据的地形上用给定种子算放置位置
- **THEN** 位置的个数、次序和坐标都和原版导出的相同

### Requirement: 读取入口能吃任意文件
crate SHALL 能从官方 jar 读地物数据，也能从调用方给的一批文件读，文件不限于 `minecraft` 命名空间。数据缺失 MUST 返回说明是哪个文件的错误。

#### Scenario: 官方 jar 全部读得进来
- **WHEN** 读官方 jar，解析主世界全部群系的地物清单
- **THEN** 都成功，地表的地物没有一个被当成"不做的类型"

#### Scenario: 别的命名空间
- **WHEN** 给一批文件，里面有 `example:my_tree` 的地物和引用它的放置配置
- **THEN** 能按名字取到并放出来

#### Scenario: 引用不存在
- **WHEN** 放置配置引用的地物没有文件
- **THEN** 返回错误，内容含引用它的文件和缺的名字
