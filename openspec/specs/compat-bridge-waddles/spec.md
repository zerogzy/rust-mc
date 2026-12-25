# compat-bridge-waddles Specification

## Purpose

试点：Waddles（企鹅）的原 jar 不用 Rust 移植版，走兼容桥装上；和移植版 `mods/waddles` 逐项一致，并能在游戏里用真实输入放出来、引诱、打、繁殖。

## Requirements

### Requirement: Waddles 的原 jar 能装上

`run/mods/` 里有 `Waddles-neoforge-26.3-0.15.0.jar`、`--mods` 里没有 `waddles` 时，这个 jar SHALL 走兼容桥装上，启动不报错。对这个 jar 的链接检查 SHALL 没有缺的；确实不补的 SHALL 逐条写在 `debt.md` 里并说明为什么不影响。

#### Scenario: 链接检查

- **WHEN** 对 Waddles jar 跑链接检查
- **THEN** 缺的条数是 0，或者剩下的每一条都在 `debt.md` 里

#### Scenario: 装上

- **WHEN** 只装这个 jar 启动
- **THEN** 类型表里有 `waddles:adelie_penguin`，物品里有 `waddles:adelie_penguin_spawn_egg`，日志里没有这个模组的错误

### Requirement: 和移植版一致

走桥装上的企鹅 SHALL 和移植版 `mods/waddles` 注册出来的逐项相同：类型的尺寸、眼高、跟踪范围、更新间隔；属性；Goal 清单（优先级、种类、参数；第 1 条是带条件的逃跑）；食物；四个叫声；幼年尺寸；刷怪蛋和它在的物品页；生成规则对同一组位置的回答；群系修改器读 jar 里那份 json 的结果；两个模型层烘焙出来的零件和面；同一个渲染状态下选的贴图和每个零件的姿势。

#### Scenario: 类型和属性

- **WHEN** 分别用走桥和移植版装上，各导出 `waddles:adelie_penguin` 的类型各项和属性
- **THEN** 两份相同：0.4×0.95、眼高 0.9、跟踪 64、间隔 1，最大生命 8、移动速度 0.16

#### Scenario: Goal 清单

- **WHEN** 各导出 Goal 清单（优先级、名字、参数）
- **THEN** 两份相同，共 10 条

#### Scenario: 带条件的逃跑

- **WHEN** 走桥的一只成年企鹅和一只幼年企鹅各被玩家打一下
- **THEN** 幼年的以 2.0 的速度逃（第 1 条），成年的以 1.5 的速度逃（第 2 条），和移植版一样

#### Scenario: 模型层

- **WHEN** 各烘焙 `waddles:penguin#penguin` 和 `waddles:penguin_baby#penguin_baby`
- **THEN** 零件名、初始姿势、方块和面数逐项相同

#### Scenario: 动画和贴图

- **WHEN** 对同一组渲染状态（成年和幼年；走路位置 0、1.3、7；速度 0、0.6；俯仰 -20、35；头左右 -50、10）各算一帧
- **THEN** 每个零件的姿势逐项相同（差不超过 1e-6），选的贴图相同

#### Scenario: 生成

- **WHEN** 各读 jar 里的 `add_penguin_spawn.json`，对引擎的每个气候带导出追加的生成项；各对"脚下在 `waddles:penguin_spawnable_blocks` 里、亮度 9""在里面、亮度 8""不在里面、亮度 15"问生成规则
- **THEN** 两份生成项相同；生成规则的回答都是真、假、假

### Requirement: 试玩

试玩视图 SHALL 用真实输入在只装 jar 的游戏里走通：拿刷怪蛋放出企鹅；拿鱼它跟过来；打它它逃；两只都喂鱼后多出一只幼年的。现有四个企鹅视图（`entities:show`、`entities-play:egg`、`entities-play:tempt`、`entities-play:hit`）换成只装 jar SHALL 照样通过。

#### Scenario: 放出来并画对

- **WHEN** 跑 `bridge-play:penguin-egg`
- **THEN** 退出码 0；截图里有企鹅，贴图是 jar 里的，不是紫黑格子

#### Scenario: 跟、逃、繁殖

- **WHEN** 依次跑 `bridge-play:penguin-tempt`、`penguin-hit`、`penguin-breed`
- **THEN** 退出码都是 0：拿鱼时企鹅离玩家近了；被打后离玩家远了；喂过两只以后多了一只幼年的，截图里它比成年的小
