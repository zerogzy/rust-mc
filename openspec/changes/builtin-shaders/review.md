# 自查

照冲刺「临时例外」第 2 条：自查一次，不开审查子代理。

## 场景对照

| 需求 | 场景 | 测试 |
|---|---|---|
| 内置光影的开关 | 默认关 | `client/src/builtin_shaders.rs` `off_by_default` |
| | 关着退出不丢设置 | `client` `save_on_exit_only_when_playing_without_preset`（加了关着时不写的断言，原来的不动） |
| | 关着时的画面 | 截图 |

## 单项测试

`cargo test -p client -p gfx`：gfx 8 条全过；client 756 过、1 条失败，是 `every_recipe_is_listed`，vanilla-basics 已经修掉（本分支叠着的那几层开出时还没有它），合 main 以后再确认。

## 截图

调试版客户端，2026-12-26，看过两张：

- 不带 `--preset` 的 `--ui-test creative`：背景是原版光照，没有体积云、景深、黑边。
- 视频设置页：第一行「内置光影：关」，「光影设置…」是灰的。

跑完核对过，`run/presets/上次.json` 和 `run/options.json` 没被改。
