# 审查记录

## 规格与自查

incontrol-rule-templates / 模板位置与取包 三个场景对应 mods/incontrol/tests/test_templates.ps1 的同名注释。当前模板核对跟踪路径、空数组字节和未提交内容隔离。旧提交核对每个旧文件。已有规则核对异常及用户文件、目录内容不变。

先因旧布局失败，纯移动后到达接口占位。实现后发现 Windows 下从子树打包没有根 .gitattributes，自动转换使字节不同，已限定 archive 命令关闭 core.autocrlf。全部场景通过。从其他目录对 928e6c063 与 7b9707002 各实际取一次，均为七份 5B 5D 0A。git check-ignore 识别根 rules/spawn.json。未改已有测试和客户端、专服逻辑，game-directory 和 incontrol-rules 原场景保留。
