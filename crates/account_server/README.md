# account_server

账号服务器：账号、角色、皮肤，网页，Yggdrasil 接口。

```
account_server serve <目录>
```

数据都在这个目录里。第一次启动会打印安装码，用浏览器打开打印出来的地址建管理员。

## 命令行管理

不开网页也能管。服务器开着时照样能用，命令交给它做，马上生效。

```
account_server <命令> <目录> [参数…]
```

| 命令 | 参数 | 做什么 |
|---|---|---|
| `install` | `<邮箱> <昵称> [站名]` | 安装，建超级管理员，不用开安装向导 |
| `register` | `<邮箱> <角色名>` | 建一个账号和角色 |
| `password` | `<用户>` | 改密码，原来的登录都失效 |
| `permission` | `<用户> <banned、normal、admin 或 super-admin>` | 改权限 |
| `ban`、`unban` | `<用户>` | 封号、解封 |
| `verify` | `<用户>` | 把邮箱标成已验证 |
| `delete` | `<用户>` | 删用户，连同角色和衣柜 |
| `list` | `[搜索语句]` | 列用户 |
| `option` | `[名字 [值]]` | 看、改站点设置 |
| `test-mail` | `<邮箱>` | 发一封测试信，发不出去会说原因 |

`<用户>` 写编号、邮箱或角色名。`install`、`register`、`password` 的密码从标准输入读一行。做成了退出码 0，做不成 1，写法不对 2。

别的程序里嵌着它时，用库里的 `command`，命令一样。

## config.json

放在数据目录里，没有就全用默认值。改了要重启。

| 项 | 默认 | 说明 |
|---|---|---|
| `bind` | `127.0.0.1:8180` | 监听地址 |
| `tls` | 不用 | `{"cert": "…", "key": "…"}`，PEM 文件，相对数据目录 |
| `trust_proxy` | `false` | 信不信 `X-Forwarded-*`。只在前面有自己的反向代理时打开；放在代理后面而不打开，所有人会算成同一个地址，限次数的地方很快就满 |
| `utc_offset_minutes` | 跟系统 | 时区，相对 UTC 的分钟数 |
| `mail` | 不发信 | 见下 |

### 发信

找回密码、验证邮箱要用。没有 `mail` 时这两件事只能由管理员做。

```json
{
  "mail": {
    "host": "smtp.example.com",
    "encryption": "tls",
    "username": "skin@example.com",
    "password": "……",
    "from_address": "skin@example.com",
    "from_name": "皮肤站"
  }
}
```

| 项 | 说明 |
|---|---|
| `encryption` | `tls`（默认，465 端口）、`starttls`（587）、`none`（25，只用在本机或内网） |
| `port` | 不写就用上面括号里的 |
| `username`、`password` | 服务器不要登录时两个都不写 |
| `from_name` | 不写就用站名 |

还要在管理后台的站点设置里填**站点地址**，信里的链接用它；没填就不发信。

口令以明文存在 `config.json` 里，别让别人读到这个文件。发不出去时，原因打在服务器的标准错误里。
