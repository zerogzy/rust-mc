# Waddles 真实声音测试归模组

## Why

四个企鹅声音的事件名、路径和 jar 版本都属于 Waddles，现有场景仍在 audio 的独立集成测试里。

## What Changes

- 迁入 mods/waddles/tests/audio 下的独立测试目标，原场景和断言原样保留，更新本地半套登记。
- Horizon 833aa39ae 无本项目 Waddles 的测试和 CI 接口可移植，不修改原版行为。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

无。只变更测试归属，沿用 waddles / 叫声 / 四个声音都解得出来。

## Impact

仅测试依赖、测试位置和 CI 清单。无产品、协议、存档或默认模组变化。共享客户端测试视图与其他模组另行整理。
