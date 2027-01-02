# 真实 jar 测试归属

## Context

audio 的 integration 只有 jar_waddles_sounds。waddles 自己已有 integration，modtest 重导出 modjar。调用只用传入的 Jars，不安装全局表。

## Goals / Non-Goals

保留完整的事件、文件内容、解码采样数和采样率断言，以及找不到指定 jar 时的失败。保持本机半套分工，不改生产依赖和通用声音实现。

## Decisions

- 在 mods/waddles/tests 定义只有一个测试目标的 waddles_audio_tests。该包单独依赖 audio 和 modjar，游戏和模组不依赖它。CI 通过单独程序清单登记到本机半套。
- 原样移动后仅调整注释和从测试包到仓库根的层数。对照原测试断言，合跑 game 的 no_graphics、Waddles 的 integration 和单独声音目标。原测试已存在，不写重复场景，不更改规格。
- Horizon 不含本项目 CI 的真实 jar 注册机制，不移植游戏行为。

## Risks / Trade-offs

直接给 Waddles 加音频开发依赖会让 game 通过锁文件间接依赖 audio 和 cpal。既有 no_graphics 已实际拦下这个方案。拆出测试包多一个本机测试程序，但不改依赖边界。
