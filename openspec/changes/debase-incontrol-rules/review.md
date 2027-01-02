# 审查记录

## 规格与自查

incontrol-rule-templates / 模板位置与取包 三个场景对应 mods/incontrol/tests/test_templates.ps1 的同名注释。当前模板核对跟踪路径、空数组字节和未提交内容隔离。旧提交核对每个旧文件。已有规则核对异常及用户文件、目录内容不变。

先因旧布局失败，纯移动后到达接口占位。实现后发现 Windows 下从子树打包没有根 .gitattributes，自动转换使字节不同，已限定 archive 命令关闭 core.autocrlf。全部场景通过。从其他目录对 928e6c063 与 7b9707002 各实际取一次，均为七份 5B 5D 0A。git check-ignore 识别根 rules/spawn.json。未改已有测试和客户端、专服逻辑，game-directory 和 incontrol-rules 原场景保留。

## 第一轮 928e6c063..9958e50f7

统一功能与稳定性能审查确认三场景、原样移动、取包、CI 和测试强度。无移植、存档和热路径变化。测试在 Windows 执行，Linux 只做静态核对。

- 采纳回退旧版可能覆盖已忽略规则的提醒，README 补双向备份、回退保护命令。临时仓库实测 git checkout --no-overwrite-ignore HEAD~1 退出 1，报出 rules/spawn.json，用户内容逐字节未变。仅补说明，没有实现修改。
- 已有取包缓存只核对二进制，资源目录损坏未报错。与模板移动无关，保留原缓存行为，不自动覆盖用户目录。
