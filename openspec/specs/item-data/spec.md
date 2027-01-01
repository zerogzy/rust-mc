# item-data Specification

## Purpose

物品带的数据（名字、组件补丁、烟花、科技数据）怎么读写：只经过 `sim` 的类型和方法，别处不碰编号。

## Requirements

### Requirement: 读写物品的数据走方法
物品的名字、组件补丁、烟花和科技数据 SHALL 用 `sim` 给的类型和方法读写，别处的代码 SHALL NOT 自己登记或解释编号。

#### Scenario: 搜代码
- **WHEN** 搜 `crates/`、`mods/` 下全部 `.rs` 文件里的 `title_id(`、`title_text(`、`patch_id(`、`firework_id(`、`data_tag(`、`item_data(`
- **THEN** 只有定义它们的 `sim/src/item.rs`、`sim/src/components.rs`、`sim/src/tech/mod.rs` 里有

#### Scenario: 写进去读出来一样
- **WHEN** 给一根木棍起名「甲」、加上堆叠数 7 的补丁，给一枚烟花装两颗星，给能量板存 1234 焦耳
- **THEN** 从方法读出来的名字、补丁、烟花和科技数据都和写进去的相同，去掉名字以后 `Name` 是空的
