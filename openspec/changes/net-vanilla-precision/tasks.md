先于 `net-entity-pace` 归档，那一个再叠上来（两个都改 `interest-management`）；cargo 命令都经排队脚本，推 `change/net-vanilla-precision-ci`，过了再推正式分支。

- [ ] 1.1 用 `traffic_bench` 量改前。
- [ ] 1.2 `protocol/src/game/motion.rs`：`near`、头、转角挑最近的一圈（D1、D2、D3）。验证：`cargo test -p protocol --lib`，规格「一位不差」「走一步有多长」「走很久也不偏」。
- [ ] 1.3 `Track::follow` 和副本接上，协议版本加一。验证：`scenario_interest_management` 的「走着的牛」「转过一圈」「一步太远」「二十头牛省了多少」，`entity_sync`、`player_sync`。
- [ ] 1.4 再量一次，数字写进 design.md D4。
- [ ] 1.5 变异检查三处：基准用取整以后的差累加、转角不挑最近的一圈、头不并进包也不另发。
- [ ] 1.6 推 `-ci`，那次 CI 当全部测试；本机跑读本机文件的。
- [ ] 1.7 归档，报头。
