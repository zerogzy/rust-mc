# 真实 jar 测试归属

## Context

audio 的 integration 只有 jar_waddles_sounds。waddles 自己已有 integration，modtest 重导出 modjar。调用只用传入的 Jars，不安装全局表。

## Goals / Non-Goals

保留完整的事件、文件内容、解码采样数和采样率断言，以及找不到指定 jar 时的失败。保持本机半套分工，不改生产依赖和通用声音实现。

## Decisions

- 用 Waddles 的开发依赖接入 audio 和 modjar。移文件时只连带替换编译入口和 CI 所有者，原测试字节不变，注释更新另交。
- 用 Git blob 和去掉注释的对照核对场景强度，单跑新位置的 integration，检查四个事件都有声音。原测试已存在，不写重复场景，不更改规格。
- Horizon 不含本项目 CI 的真实 jar 注册机制，不移植游戏行为。

## Risks / Trade-offs

声音测试现在和会装全局表的其他 jar 测试同进程。声音查询传入局部 Jars，合跑 integration 验证无干扰。
