## Context

账号服务器给游戏客户端、游戏服务器和网页用。游戏两端只认一个接口根地址（authlib-injector 的做法），所以换成 blessing-skin 加 `yggdrasil-api`、LittleSkin 也能用。

对照的资料：

- 《Yggdrasil 服务端技术规范》《签名密钥对》：`reference/authlib-injector.wiki` 只剩跳转，正文在 https://yushijinhun.github.io/authlib-injector/zh/ （2026-12-26 取的）。下文叫"规范"。
- `reference/blessing-skin-server`（`52f6fef`）、`reference/blessing-skin-plugins/plugins/yggdrasil-api`。下文叫"插件"。
- 原版 26.3：`ProfilePublicKey`、`AccountProfileKeyPairManager`、`Crypt`（玩家证书的格式）。
- 联机丙在留言板 2026-12-26 09:32 写的接口。

## 变更的分法

一个接一个做，做完一个合回一个：

1. `account-server`（本变更）：存储、业务规则、Yggdrasil 接口、材质文件。能力 `account-server`。
2. `account-web`：网页和网页接口（注册登录、用户中心、角色、衣柜、皮肤库、举报、通知、积分、管理后台、预览图、多语言、OAuth2 和 `/api`）。能力 `account-web`。太大就把 OAuth2 拆出去。
3. `account-mail`：SMTP 发信、邮箱验证、找回密码。能力 `account-mail`。
4. `account-admin`：命令行管理、嵌进专用服务器。能力 `account-admin`。

## blessing-skin 功能清单

"做"后面是放在第几个变更。

### 站点本体（`routes/web.php`、`routes/api.php`、`routes/static.php`）

| 功能 | 出处 | 做不做 |
|---|---|---|
| 首页（站名、说明、背景图） | `HomeController@index` | 做，2 |
| 注册：邮箱、密码、昵称或角色名、每个 IP 限几个 | `AuthController@handleRegister` | 做，规则 1、网页 2 |
| 登录：邮箱或角色名、"记住我"、失败 3 次以后要验证码 | `AuthController@handleLogin` | 做，2 |
| 图片验证码、reCAPTCHA | `captcha`、`Rules\Captcha` | 做，2 |
| 登出 | `AuthController@logout` | 做，2 |
| 没有邮箱的账号补邮箱 | `AuthController@fillEmail` | 做，2 |
| 找回密码：发信、一小时有效的链接、重设 | `handleForgot`、`handleReset` | 做，3 |
| 邮箱验证：注册后发信、重发、验证前限制用角色和皮肤库 | `sendVerificationEmail`、`handleVerify`、`CheckUserVerified` | 做，限制 2、发信 3 |
| 用户中心首页：用量、公告、签到得积分 | `UserController@index/scoreInfo/sign` | 做，2 |
| 改昵称、改密码、改邮箱、设头像、删账号、深色模式 | `UserController@handleProfile/setAvatar/toggleDarkMode` | 做，2 |
| 角色：列出、添加、改名、删除、设材质、清材质 | `PlayerController` | 做，规则 1、网页 2 |
| 衣柜：列出、搜索、收藏、改名、移除 | `ClosetController` | 做，2 |
| 皮肤库：列出、筛选、搜索、排序、分页、详情、上传、改名、改类型、公开或私有、删除、下载 | `SkinlibController` | 做，上传规则 1、其余 2 |
| 举报材质、我的举报 | `ReportController@submit/track` | 做，2 |
| 站内通知 | `NotificationsController` | 做，2 |
| 积分：注册送、存储和角色和收藏扣、删除退、签到、被收藏奖励、举报奖惩 | 各控制器、`Listeners` | 做，1 和 2 |
| 管理后台：概况和 31 天曲线、用户、角色、衣柜、举报、发通知 | `AdminController`、`*ManagementController` | 做，2 |
| 管理后台：站点、积分、外观、资源和缓存、关键字、reCAPTCHA 设置 | `OptionsController` | 做，2 |
| 管理后台：改界面文字 | `TranslationsController` | 做，2 |
| 管理后台：运行状态 | `AdminController@status` | 做，2（列本程序的版本、系统、数据目录，不列 PHP 和插件） |
| 权限：封禁、普通、管理员、超级管理员 | `User`、`CheckRole` | 做，1 和 2 |
| 安装向导（建超级管理员、起站名） | `SetupController` | 做，2；数据库那一步没有（数据库是内嵌的） |
| 多语言：简中、繁中、英、西、俄 | `config/locales.php` | 做，2 |
| OAuth2：应用管理、授权页、令牌、权限范围，`/api` 下的接口 | `routes/api.php`、`AuthServiceProvider` | 做，2 |
| 材质文件、`raw`、CustomSkinAPI JSON | `TextureController` | 做，1 |
| 头像图、预览图 | `TextureController@avatar*/preview*` | 做，2；只出 PNG，不出 WebP |
| `/.well-known/change-password` | `routes/web.php` | 做，2 |
| 命令行安装 | `BsInstallCommand` | 做，4 |
| 插件管理、插件市场、插件配置 | `PluginController`、`MarketController` | 不做：跑的是 PHP 插件，本项目没有 PHP；用得上的插件功能直接写进来（见下表） |
| 在线更新 | `UpdateController` | 不做：下载 PHP 包覆盖自己；本项目重新编译就是更新 |
| `salt:random`、`options:cache`、可换的密码算法 | `Console\Commands`、`Services\Cipher` | 不做：为 PHP 部署和旧库准备的；这里固定用 argon2id，盐在哈希里，设置常驻内存 |
| 选 MySQL、PostgreSQL | `config/database.php` | 不做：内嵌数据库，不用另装；MySQL 的驱动和部署对游戏服务器没有好处 |
| 旧浏览器拦截（IE、旧 Chrome） | `EnforceEverGreen` | 不做：页面只用现在的浏览器都有的功能 |
| 首页的"由 Blessing Skin 驱动"字样 | `copyright_prefer` | 不做：这不是 Blessing Skin；页脚文字 `copyright_text` 照做 |

### `yggdrasil-api` 插件

| 功能 | 做不做 |
|---|---|
| 接口根元数据、`authserver` 五个、`sessionserver` 三个、按名字查一个和批量查、材质上传和清除、签名公钥、ALI 头 | 做，1 |
| UUID 两种算法、令牌两段过期时间、令牌数上限、批量查上限、额外材质域名、换私钥 | 做，规则 1、设置页 2 |
| 用户中心"快速配置启动器"（复制、拖动地址） | 做，2 |
| 接口日志页 | 做，2 |
| 正版令牌进服、从 Mojang 取皮肤（配 `mojang-verification`） | 不做：用户定了不支持微软正版账号 |

### 别的插件

仓库里另外 40 多个插件不属于 blessing-skin 本体，不逐个做。只补一样：关掉注册（`disable-registration`），做成站点设置，1；插件的元数据里本来就按它决定给不给注册地址。

## Goals / Non-Goals

**Goals:**

- 规范写明的路径、字段、状态码、错误文字逐字照做；规范没写的照插件。
- 只用纯 Rust 依赖，一个程序加一个数据目录就能跑。

**Non-Goals:**

- 多台机器共用一份数据；从已有的 blessing-skin 数据库导入。

## Decisions

### D1 程序和库

crate 名 `account_server`（`account` 是联机丙的客户端库）。`start(Config) -> Result<AccountServer, StartError>`：自己起 tokio 运行时，端口给 0 时由系统分配，`AccountServer` 有 `api_root()`、`local_addr()`、`site()`，丢掉就关。业务都在 `Site` 的同步方法里，HTTP 处理函数把它放进 `spawn_blocking` 跑，命令行直接调。

配置是数据目录里的 `config.json`：监听地址、对外地址、TLS 证书和私钥的路径、信不信反向代理的 `X-Forwarded-*`、时区。认不得的键报错，不静默忽略。没有这个文件就用默认值（监听 `127.0.0.1:8180`）。

### D2 HTTP

`axum` 做路由，自己写接受连接的循环（`hyper-util`）：能接 TLS（`tokio-rustls` 加 `ring`），请求头 10 秒读不完就断，同时最多 1024 个连接。JSON 请求体最多 64 KB，材质上传按站点设置的上限。

### D3 存储

`redb`（纯 Rust、单文件、写事务断电安全）。每张表是"编号 → JSON"，启动时全部读进内存，查询在内存里做；改动在一把锁里进行，写事务落盘成功以后才算数，失败就把内存退回去。皮肤站的数据量（几万用户，每行几百字节）放内存没有问题，换来的是搜索、排序、分页都是普通 Rust 代码。

唯一性（邮箱、角色名、角色 UUID）在同一把锁里查和写。邮箱、角色名比较时不分大小写：原版的角色名不分大小写唯一，blessing-skin 在 MySQL 上也是。

文件：`data.redb`、`textures/<哈希>`、`signing-key.pem`。材质文件先写临时文件再改名。

### D4 密码和令牌

- 密码用 argon2id（19 MiB、2 轮，OWASP 的建议值）；同时最多算 4 个，多的排队，免得被大量登录请求吃光内存。用户不存在时也算一次，时间上分不出有没有这个用户。
- 令牌是 32 字节随机数的十六进制，库里只存 SHA-256。插件用 JWT；规范说任意字符串都行，查表的不需要把信息放进令牌。
- 令牌两段时间：3 天内有效，7 天内能刷新（插件的默认值）。一个用户最多 10 个，超了吊销最旧的。令牌存库，重启不掉登录。
- 角色改名后，绑着它的令牌变成暂时失效（规范的写法，插件没做）：刷新一次拿到新名字。
- 改密码、改邮箱、删用户、登出：吊销全部令牌。封禁的用户登录、刷新、验证、进服都不行。

### D5 登录限速

规范要求按用户限速。插件是两次请求至少隔 1 秒，连着登录再登出的正常操作也会被拒；这里改成只数失败：同一个用户 5 分钟内连续失败 5 次，从最后一次起 60 秒内一律回"密码错误"的那条错误（规范的错误表把两种情况写成同一条）。次数和秒数是站点设置。计数在内存里，条目有上限。

### D6 角色 UUID

站点设置 `ygg_uuid_algorithm`，默认 `v3`：照原版离线模式从名字算，离线服务器换成账号登录不丢数据。照插件：`v3` 下改名后 UUID 跟着新名字变（否则别人注册旧名字会撞上同一个 UUID），`v4` 下不变。算出来的 UUID 已经被占用时改用随机的。

### D7 签名

RSA 4096、SHA1withRSA，私钥第一次启动时生成，存成 PKCS#8 PEM。用 `rsa`（RustCrypto，纯 Rust）；`ring` 不能做 SHA-1 签名，也不能生成 RSA 密钥。生成要几秒，测试用 2048 位（配置里的 `rsa_bits`）。启动时私钥读不出来就报错退出，不悄悄换一把：换了以后所有客户端缓存的公钥都失效。

玩家证书（规范的 `feature.enable_profile_key`，插件没做）：给每个角色生成 RSA 2048，照 `ProfilePublicKey.Data.signedPayload` 签 `publicKeySignatureV2`；48 小时过期、36 小时后可以换，期间给同一份，放内存。元数据里的开关默认关（规范的默认值），是站点设置。

### D8 材质 URL 和对外地址

`hasJoined` 是游戏服务器调的，从请求的 `Host` 猜出来的地址玩家不一定连得上。所以站点设置 `site_url` 填了就用它；没填才用请求的 `Host`。`skinDomains` 是两者的主机名加上站点设置里额外的。

### D9 上传的材质

先只读 PNG 头看尺寸，超过 `max_texture_width`（默认 8192）或尺寸不对就拒绝，之后才解码。皮肤照规范是 64x32 或 64x64 的整数倍（细手臂不能是 64x32），披风是 64x32 或 22x17 的整数倍，后者用透明像素补到 64x32 的整数倍。重新编码成 RGBA8 的 PNG，只留必要的块；哈希是重新编码后文件的 SHA-256，也是文件名。

材质上传接口照插件：存成上传者的私有材质、放进衣柜、扣积分、设给角色；自己传过同样的就直接用。插件不检查角色是不是令牌主人的，这里检查，不是就 403。

### D10 和插件不一样的地方

- 错误文字：规范写明的用规范的英文原文；其余用中文（下一个变更接上多语言）。
- 用角色名登录时直接绑定那个角色（规范要求，插件没做）。
- `Content-Type` 不是 JSON 时回 415（插件回 200）。
- `join` 的记录留 30 秒（规范的建议值，插件 120 秒）。

### D11 时间

库里存 Unix 秒。`Config` 里能换时钟，测试拨快它来测过期，不真的等。

### D12 新依赖（都是纯 Rust）

`axum`、`hyper`、`hyper-util`、`tower-service`、`multer`（随 axum 的 multipart）、`redb`、`argon2`、`rsa`、`sha1`、`sha2`、`regex`（自定义角色名规则）。已经在工作区的：`tokio`、`tokio-rustls`、`rustls`、`serde`、`serde_json`、`png`、`base64`、`getrandom`、`time`。

### D13 测试

场景测试 `crates/account_server/tests/scenario_account_server.rs`：每条测试在 `rmc-test-` 前缀的临时目录里起一个真的服务器，端口系统分配，用 `ureq` 发请求。密钥 2048 位，整个测试程序共用一把（写进各自的目录），省掉重复生成。

## Risks / Trade-offs

- 全部数据在内存里 → 百万用户级会吃到几 GB；远超游戏服务器自带账号站的规模，到那时换成按需读。
- `rsa` 的 RUSTSEC-2023-0071 是解密时的计时问题；这里只签名，不解密，签名时开盲化。
- `site_url` 没填、又放在反向代理后面时材质地址会错 → 启动时打印正在用的地址，网页的设置页写说明。
