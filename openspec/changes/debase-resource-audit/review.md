# 审查记录

## 场景与自查

mod-resource-audit / 审查叠加资源 对应 tools/模型比对/test_resource_audit.py。

- 只装内置包 → test_builtin_only，核对解析失败的来源和明细。
- 依次追加同名包 → test_same_named_extra_bins_in_order，核对两次覆盖与最终来源。
- 缺少显式输入 → test_missing_explicit_input，核对非零退出和错误文件名。

三个测试先在旧脚本因缺 food.bin 失败，修改后全部通过。真实 26.3 jar 和 tech.bin 的方块与物品定义加 stone、stick 共检查 403 方块、581 物品、668 贴图。许可移动 R100，SHA256 39b36416c604c3b852d4110237f665490483819cc0df6f60bd5d84354419397a。未删除测试行，不涉及运行时或性能路径。
