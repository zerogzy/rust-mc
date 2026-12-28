# Tasks

照冲刺的做法：不用审查子代理，自己对照一遍写进 `review.md`。

## 1. 按目录挑模组

- [x] 1.1 `modjar` 认出一个 jar 里的几个模组，`modlist` 加 modId 对照，`modload::pick`、开关文件、少了依赖的报错，兼容桥跟着改。
- [x] 1.2 场景测试：`modload` 的 `mods_folder`（mod-loading 新增和修改的场景、compat-bridge「不带参数时用移植版」），`server` 的 `dedicated_server`「按目录装」。验证：`cargo test -p modjar -p modlist -p modload -p jvmbridge`，`cargo test -p server --test scenario -- dedicated_server::`。
- [x] 1.3 README、`docs/总纲/计划.md` 和代码注释里写"`--mods` 才装"的地方跟着改。

## 2. 收尾

- [x] 2.1 变异检查：`--mods` 时也看目录、不认 modId 对照，各去掉一处，守着的测试要败。
- [x] 2.2 全量测试：CI 那一半和本机那一半，在同一个提交上。
- [x] 2.3 端到端：release 客户端，测试游戏目录里放 `farmersdelight` 的 jar 截图、拿走再截；`trees.rmcmod` 放和不放各截一张。自己看图。
- [x] 2.4 `review.md`；等用户确认后归档、合回 main。
