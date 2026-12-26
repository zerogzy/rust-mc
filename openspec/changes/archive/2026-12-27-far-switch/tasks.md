## 1. 提速

- [x] 1.1 `world`：`bench_worldgen … far`，量改前的数字，记进 `bench.md`
- [x] 1.2 `levelgen`：`surface_points` 只算地面附近一段（D3），分块大小由基准定
- [x] 1.3 测试「只算一段不改结果」（读 jar，登记进本机清单），`cargo test -p levelgen -p world`
- [x] 1.4 变异检查：上界调小（1.6 → 0.3）、去掉往下再算；量改后的数字，提交

## 2. 开关

- [x] 2.1 `client`：`far_view`、`levels()`、渲染距离默认 12、设置页（D1）
- [x] 2.2 雾（D2）：`env[10].z` 和两个着色器
- [x] 2.3 要远景的视图和 `bench.ps1` 显式打开（D4）
- [x] 2.4 场景测试：「远景默认关」三条（client），「关掉再打开」（world）；「雾的距离」两条靠截图对照（见 `review.md`）
- [x] 2.5 变异检查：`levels()` 不看开关、雾不看有没有远景；`cargo test -p client -p world`，提交

## 3. 收尾

- [x] 3.1 release 截图：默认设置（没有远景，远处是原版的雾）、开着远景、`terrain:forest`、一个光影包开关远景各一张，自己看图
- [x] 3.2 原版世界量填满的时间（真实地球不走这段代码，这个 worktree 也没装它的模组，没量）；自查写 `review.md`、`bench.md`、`summary.md`；`计划.md` 里远景默认值、雾那两句跟着改
- [ ] 3.3 全量测试：成批合回（`docs/冲刺.md` 续期第 11 条），net-commands → open-to-lan → far-roofs → far-switch 叠成一串，两半在这一层跑一次。测过以后分支不再加提交，所以这里不打勾，结果写在合回 main 的合并说明里
- [x] 3.4 归档；两半过了按次序各合回 main，推送，删分支，留言板写一行
