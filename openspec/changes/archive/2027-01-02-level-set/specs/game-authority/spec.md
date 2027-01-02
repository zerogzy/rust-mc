# Spec Delta

## REMOVED Requirements

### Requirement: 存档不变

**Reason**: 存档换成 26.3 的目录，生物、掉落物这些从 `world.json` 挪到各个维度的 `level.json`，以前的世界不再打开（`level-storage`）。用户 2026-12-25 定：开发阶段旧存档可以不能用。
**Migration**: 没有转换，要新建世界。
