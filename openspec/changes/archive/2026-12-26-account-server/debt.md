# 欠下的

- 站点设置（`site_url` 等）这一步只有库里的 `Site::set_option` 能改，网页的设置页在 `account-web`，命令行在 `account-admin`。
- 服务器开着时不能用 `account_server register`（数据文件被占着，会报出来）；`account-admin` 让命令行转给正在跑的服务器做。
- 邮箱没验证的限制（`require_verification`）在 `account-web`、`account-mail` 做。
- 没有拿真的 authlib-injector 加原版客户端连过，只照规范测；联机丙的客户端接上以后再连一遍。
- 没跑端到端和跑分：这个变更不动客户端和模拟。
