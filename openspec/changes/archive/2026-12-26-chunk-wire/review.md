# chunk-wire 自查

照 `docs/冲刺.md`「临时例外」第 2 条：不派审查子代理，任务做完后主代理自查一次。

## 场景测试

规格 24 个场景，各一个测试：

- `crates/world/tests/scenario_chunk_wire.rs` 18 个，子代理照规格写，不读本机文件。
- `crates/world/tests/scenario_chunk_wire_vanilla.rs` 3 个，要官方 jar，加进了 `tools/ci/test.ps1` 的本机清单。「命令改过的群系」是合进 `commands-terrain` 以后我补的。
- `crates/protocol/tests/scenario_chunk_wire.rs` 3 个，用真的 QUIC、WebSocket 和内存连接。

「随机的先后」跑 40 个种子、每个 2000 步，每个种子都先断言碰到了"改动先到""改动先到但手里还是旧的那份""旧改动后到""撤了又重发"。

## 变异检查

临时加环境变量开关，编一遍，一次只开一处，跑完还原。不开时全过：

| 改坏的 | 失败的测试 |
|---|---|
| 编码前不放矿 | `hidden_ores_are_placed_before_sending` |
| 换算表不看属性 | `different_properties_are_named` |
| 限速不看确认 | `first_batch_is_the_nearest_nine`、`ten_batches_after_the_first_ack` |
| 客户端不看改动的编号 | `old_change_arrives_after_the_new_column`、`random_order_ends_up_the_same` |
| 不换上命令改过的群系 | `edited_biomes_go_over_the_wire` |

## 测试子代理读出来的疑点

| 疑点 | 处理 |
|---|---|
| 气候的 `from` 没查范围，`i32::MIN` 会在和高度相减时溢出 | 改了：绝对值超过 2²⁰ 报错 |
| 名字表几个字节就能声明很大的编号，客户端照着申请 64 MB；编号重叠也不查 | 改了：先对名字，再要求编号从 0 起连着排、不重叠，然后才申请；加了单元测试 |
| 声明的解压长度比实际大时照样接受 | 改了：不相等就报错 |
| 对方给的群系名永久登记，编号是 u16 | 记 `debt.md` |
| 报错最多列 10 种方块，设计写的是"写明是哪些方块" | 不改：几百种全列出来没法读，报错里有总数 |

第一、三条的修正没有单独的测试。

## 通读 `git diff` 时改的

- 设计原来只存"还没到的列"的改动。列撤掉又重发时，新的改动可能先到、改在旧的那份上，新的列到了就丢了。改成一本账：上一批以后的改动都记着，不管列在不在手里。
- 原来要改 `level_chunk_with_light` 的字段。那是联机丙照原版列的，测试和量数都在用，改成另加 `rust_mc:level_chunk`。
- `open_sign_editor` 一起挪到 `World` 通道：它要在告示牌的方块实体之后到。
