# Tasks

每组一个功能，组内先写场景测试再实现和单元测试，单项通过一起提交后做下一组，纯移动独立提交。审查写入本目录 review.md。标需用户的任务先经用户同意或由用户完成。

## 1. 模板与取包

Horizon 无本项目 CI 取包工具及 InControl 规则约定可移植。

- [x] 1.1 定义 export-rules.ps1 三参数接口，派只读子代理按规格写 mods/incontrol/tests/test_templates.ps1，三个场景都用 PowerShell 临时 Git 仓库在脚本层验证。验证：pwsh -NoProfile -File mods/incontrol/tests/test_templates.ps1 可执行，未实现时失败。
- [x] 1.2 单独移动七个模板。验证：Git 显示七处 R100，内容均为 5B 5D 0A。
- [x] 1.3 接入新旧提交规则提取、CI、说明和本地忽略。验证：1.1 命令退出码 0，本能力全部场景通过，新旧提交各实际提取一次，目标布局和字节相同。
- [x] 1.4 主代理核对场景注释和测试删除行、自查取包与运行时路径。验证：三场景均有断言，无测试弱化，已有 game-directory 与 incontrol-rules 测试不改，发现问题已改完。

## 2. 收尾

本组验证打包工具，无 Horizon 原版行为可移植，无渲染、性能、游戏交互场景。

- [x] 2.1 对提案提交至 HEAD 做只读统一功能与稳定性能审查。验证：review.md 有逐条处理，末轮无采纳的实现修改。
- [ ] 2.2 合入最新 main 后运行 CI 和经 cargo-slot.ps1 的 test.ps1 -Local。验证：同一头两个 CI 作业和本机半套全过，已知偶发单列。
- [ ] 2.3 报告规划并交接合车归档。验证：严格校验通过，交接文件含头提交、CI 编号、两半结果、冲突、协议和存档说明，已发 merge_ready。
