# 模板取包

## Context

game-directory 要求 shaders、rules 同时存在才选 exe 旁的资源。mods/incontrol/src/rules.rs 的 load 在目录不存在时创建七份空数组。保留这两条既有路径。

## Goals / Non-Goals

移出跟踪的模板，让旧提交和新提交的 exe 都能从原位置读规则。不改运行时代码、模组开关、玩家文件、已有规格和测试。

## Decisions

- 工具接口 tools/ci/export-rules.ps1 -Root <仓库> -Commit <提交> -Destination <新包目录>。只在临时包中提取指定提交的 mods/incontrol/rules 子树，旧布局回退 rules。已有目标目录则拒绝，避免覆盖本地配置。
- 取包脚本继续导出着色器和测试数据，规则独立导出。脚本测试放 mods/incontrol/tests/test_templates.ps1，使用 target/rmc-test-* 隔离 Git 仓库构造两个提交和未提交改动，验证包中精确字节和路径。可从任意工作目录执行，不用真实下载和 GPU。
- Horizon 不是本项目的打包工具，没有可移植的原版行为。

## Risks / Trade-offs

未提交的规则不随取包分发。根目录文件由 Git 跟踪变为本机文件，在 README 写明备份和恢复方法。保留本地规则与模板隔离。
