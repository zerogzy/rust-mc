## Why

`compat-bridge-mob-spawn` 的「群系修改器」写的是：读不出来时日志里写一条错误。实现用的是引擎现成的警告，移植版模组的修改器也走这条路。`compat-bridge-4` 把这处不一致留给用户定，用户 2026-12-26 09:30 定："群系修改器写坏时的规格改成"警告"，改吧"。

## What Changes

- 「群系修改器」里读不出来或 `modify` 抛异常时，日志的级别从错误改成警告；场景「json 缺字段」跟着改。这一份不生效、日志带文件名或类型名都不变。
- 不动代码。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `compat-bridge-mob-spawn`：「群系修改器」的日志级别。

## Impact

只有规格。实现在 `crates/sim/src/hooks/entity.rs`（`world::log::warn`），现有测试不变。
