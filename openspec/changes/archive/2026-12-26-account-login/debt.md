# 没做的

- `enforce-secure-profile` 读了但不起作用：引擎不做聊天签名（`net-packets` 定的）。
- 控制台的 `whitelist`、`ban`、`op` 等按名字查 UUID：接口 `Api::profiles_by_name` 有了，命令归 `commands-admin`。
- 客户端登录、存令牌、下载皮肤归 `account-client`；`Joiner` 现在只有测试在用。
- 客户端去登记（`join`）没有自己的时限场景：靠请求的 15 秒时限和登录时限兜底。
- 需求正文里"调换过次序的帧要断开"没有单独的场景，由计数器保证，单元测试 `replayed_changed_or_short_frames_fail` 守着重放和改动。
- 账号服务器卡住时，每个在登录的连接占一个线程，最多占 15 秒；数目受连接数上限限制。
