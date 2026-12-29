# account-server Specification

## Purpose

账号服务器给游戏客户端和游戏服务器用的那一面：账号、角色、令牌和材质怎么存，Yggdrasil 接口、签名、材质文件、CustomSkinAPI 回什么，和 blessing-skin 加 yggdrasil-api 插件一样，两端只认一个接口根地址。

## Requirements

### Requirement: 启动和关闭

`account_server` 的库 SHALL 提供 `start(配置)`，返回的句柄给出接口根地址（以 `/api/yggdrasil/` 结尾）和监听地址；句柄丢掉以后端口 SHALL 放开。数据 SHALL 全在配置的数据目录里，重新启动后用户、角色、令牌、材质、签名公钥都还在。`config.json` 里有认不得的键、签名私钥读不出来时 SHALL 启动失败并说明原因。

#### Scenario: 重启以后数据还在

- **WHEN** 建一个用户和角色，登录拿到令牌，记下元数据里的公钥，丢掉句柄，用同一个目录再启动
- **THEN** 原来的令牌 `validate` 返回 204，公钥和原来一样，按名字能查到角色

#### Scenario: 关掉以后端口放开

- **WHEN** 启动在系统分配的端口上，丢掉句柄
- **THEN** 能重新绑定同一个端口

#### Scenario: 私钥坏了不启动

- **WHEN** 把 `signing-key.pem` 改成一行普通文字再启动
- **THEN** 启动返回错误，错误里有 `signing-key.pem`，文件内容没有被改

#### Scenario: 配置里有认不得的键

- **WHEN** `config.json` 是 `{"listen":"127.0.0.1:0"}`
- **THEN** 读配置返回错误，错误里有 `listen`

### Requirement: 接口根元数据

`GET <接口根>` SHALL 返回 200 的 JSON，含 `meta`（`serverName`、`implementationName`、`implementationVersion`、`links.homepage`、`links.register`、`feature.non_email_login` 为 `true`）、`skinDomains`、`signaturePublickey`（PEM，`-----BEGIN PUBLIC KEY-----` 开头）。`skinDomains` SHALL 含请求的主机名、`site_url` 的主机名和设置里额外的域名，不带端口。关掉注册时 SHALL 没有 `links.register`。所有响应 SHALL 带 `X-Authlib-Injector-API-Location` 头。

#### Scenario: 元数据

- **WHEN** `site_url` 设成 `https://skin.example.com`、额外域名设成 `cdn.example.com, .example.org`，从 `127.0.0.1` 请求接口根
- **THEN** 返回 200，`skinDomains` 含 `skin.example.com`、`127.0.0.1`、`cdn.example.com`、`.example.org`，`meta.links.homepage` 是 `https://skin.example.com/`，公钥能解析成 RSA 公钥

#### Scenario: 关掉注册

- **WHEN** 站点设置 `allow_registration` 设成 `false`
- **THEN** `meta.links` 里没有 `register`

#### Scenario: API 地址指示

- **WHEN** 请求站点根 `/`
- **THEN** 响应头 `X-Authlib-Injector-API-Location` 是 `/api/yggdrasil/`

### Requirement: 错误格式

接口根下面的错误 SHALL 是 `{"error","errorMessage"}` 的 JSON，`Content-Type` 是 `application/json; charset=utf-8`。没有的路径 SHALL 回 404、`error` 为 `Not Found`；方法不对 SHALL 回 405、`Method Not Allowed`；`authserver` 下请求体不是 JSON 类型 SHALL 回 415、`Unsupported Media Type`；JSON 解析不了 SHALL 回 400、`IllegalArgumentException`。

#### Scenario: 没有的路径和不对的方法

- **WHEN** 请求 `GET <接口根>nosuch` 和 `GET <接口根>authserver/authenticate`
- **THEN** 分别是 404 `Not Found`、405 `Method Not Allowed`，都有 `errorMessage`

#### Scenario: 请求体不对

- **WHEN** 向 `authserver/authenticate` 发 `text/plain` 的内容，再发 `application/json` 的 `{`
- **THEN** 分别是 415 `Unsupported Media Type`、400 `IllegalArgumentException`

### Requirement: 登录

`POST authserver/authenticate` SHALL 用邮箱或角色名加密码换令牌，响应含 `accessToken`、`clientToken`、`availableProfiles`；`clientToken` 给了就原样返回，没给就生成无符号 UUID；`requestUser` 为真时含 `user`（`id` 是无符号 UUID，改邮箱不变）。只有一个角色、或者用角色名登录时 SHALL 绑定角色并含 `selectedProfile`；用邮箱登录、有多个角色时 SHALL 不含。用户不存在、密码不对 SHALL 都回 403 `ForbiddenOperationException`、`Invalid credentials. Invalid username or password.`。缺用户名或密码 SHALL 回 400 `IllegalArgumentException`。封禁的用户 SHALL 回 403。

#### Scenario: 一个角色

- **WHEN** 用户只有角色 `Steve`，用邮箱登录，带 `clientToken` 为 `abc`、`requestUser` 为真
- **THEN** 200；`clientToken` 是 `abc`；`selectedProfile` 是 `Steve`，`id` 是 32 位小写十六进制；`user.id` 是 32 位十六进制

#### Scenario: 几个角色

- **WHEN** 用户有 `Steve`、`Alex`，先用邮箱登录，再用 `alex` 登录
- **THEN** 第一次 `availableProfiles` 有两个、没有 `selectedProfile`；第二次 `selectedProfile` 是 `Alex`

#### Scenario: 没有这个用户和密码不对

- **WHEN** 用不存在的邮箱登录，再用对的邮箱和错的密码登录
- **THEN** 两次的状态码和响应体完全一样：403、`ForbiddenOperationException`、`Invalid credentials. Invalid username or password.`

#### Scenario: 封禁

- **WHEN** 用户被封禁后用对的密码登录
- **THEN** 403 `ForbiddenOperationException`，`errorMessage` 说明被封禁

### Requirement: 登录限速

同一个用户 5 分钟内连续失败 5 次后，从最后一次失败起 60 秒内 SHALL 拒绝登录和登出，密码对也不行，错误和密码不对时一样；60 秒后 SHALL 恢复。用邮箱和用角色名 SHALL 算同一个用户。登录成功 SHALL 清掉失败次数。

#### Scenario: 连续失败

- **WHEN** 用邮箱错 3 次、用角色名错 2 次，马上用对的密码登录；时钟拨快 61 秒再登录
- **THEN** 前一次 403 `Invalid credentials. Invalid username or password.`，后一次 200

#### Scenario: 正常的连续操作不受影响

- **WHEN** 登录、登出、登录紧接着做
- **THEN** 依次是 200、204、200

### Requirement: 刷新

`POST authserver/refresh` SHALL 吊销原令牌、颁发 `clientToken` 相同的新令牌，响应和登录一样。给了 `clientToken` 而对不上、或令牌无效时 SHALL 回 403 `Invalid token.`。带 `selectedProfile` 时：原令牌没绑角色 SHALL 绑上；已经绑了 SHALL 回 400 `IllegalArgumentException`、`Access token already has a profile assigned.`；角色不属于这个用户 SHALL 回 403。请求失败时原令牌 SHALL 照旧能用。

#### Scenario: 换新的

- **WHEN** 登录后刷新
- **THEN** 200，`accessToken` 变了，`clientToken` 没变，`selectedProfile` 没变；旧的 `validate` 是 403，新的是 204

#### Scenario: 选角色

- **WHEN** 两个角色的用户用邮箱登录，刷新时带 `selectedProfile` 选 `Alex`，再拿新令牌选 `Steve`
- **THEN** 第一次 200、`selectedProfile` 是 `Alex`；第二次 400 `Access token already has a profile assigned.`，第一次拿到的令牌仍然 `validate` 204

#### Scenario: 选别人的角色

- **WHEN** 没绑角色的令牌刷新时选别的用户的角色
- **THEN** 403 `ForbiddenOperationException`，原令牌仍然能用

### Requirement: 令牌的状态

新令牌 SHALL 在 3 天内有效；3 天到 7 天 SHALL 只能刷新；7 天后 SHALL 无效。角色改名后，绑着它的令牌 SHALL 只能刷新，刷新后 `selectedProfile` 是新名字。一个用户的令牌超过 10 个时 SHALL 吊销最旧的。改密码后 SHALL 全部吊销。

#### Scenario: 过期

- **WHEN** 登录后时钟拨快 3 天零 1 秒，`validate`，再刷新；另一个令牌拨快 7 天零 1 秒后刷新
- **THEN** `validate` 是 403 `Invalid token.`，第一次刷新 200；后一个刷新 403 `Invalid token.`

#### Scenario: 改名

- **WHEN** 登录绑定 `Steve`，把角色改名成 `Steve2`
- **THEN** `validate` 是 403；刷新是 200，`selectedProfile.name` 是 `Steve2`

#### Scenario: 数量上限

- **WHEN** 连续登录 11 次
- **THEN** 第 1 个令牌 `validate` 是 403，第 2 个和第 11 个是 204

#### Scenario: 改密码

- **WHEN** 登录后改密码
- **THEN** 令牌 `validate` 是 403，旧密码登录 403，新密码登录 200

### Requirement: 验证、吊销、登出

`validate` SHALL 对有效的令牌回 204，否则 403 `Invalid token.`；给了 `clientToken` 而对不上也 SHALL 是 403。`invalidate` SHALL 不管令牌有没有、`clientToken` 对不对都回 204，令牌有就吊销。`signout` SHALL 用户名密码对时吊销这个用户的全部令牌、回 204，不对时照登录的错误。

#### Scenario: 吊销

- **WHEN** 对有效令牌带错的 `clientToken` 调 `invalidate`，再对乱写的令牌调一次
- **THEN** 都是 204，原来的令牌 `validate` 是 403

#### Scenario: 登出

- **WHEN** 登录两次后 `signout`
- **THEN** 204，两个令牌 `validate` 都是 403

### Requirement: 进服验证

`join` SHALL 在令牌有效、`selectedProfile` 等于令牌绑定的角色时记下 `serverId` 和请求的 IP，回 204；否则 SHALL 回 403 `ForbiddenOperationException`、`Invalid token.`。`hasJoined` SHALL 在 30 秒内、`username` 和角色名完全一样、给了 `ip` 时和记下的一样，返回带签名属性的完整档案；否则 SHALL 回 204。

#### Scenario: 进服

- **WHEN** 登录、`join` 一个 `serverId`（`-7c9d5b0044c130109a5d7b5fb5c317c02b4e28c1`），再 `hasJoined` 带同样的 `serverId`、角色名、`ip=127.0.0.1`
- **THEN** 204、200；返回的 `id`、`name` 是这个角色，`textures` 属性有 `signature`，用元数据里的公钥按 SHA1withRSA 验得过

#### Scenario: 对不上

- **WHEN** `join` 之后分别用别的 `serverId`、别的名字、`ip=10.0.0.1` 调 `hasJoined`；时钟拨快 31 秒后用对的再调一次
- **THEN** 四次都是 204

#### Scenario: 用别的角色进服

- **WHEN** 令牌绑定 `Alex`，`join` 时 `selectedProfile` 写 `Steve` 的 UUID
- **THEN** 403 `Invalid token.`

### Requirement: 查档案

`GET sessionserver/session/minecraft/profile/<uuid>` SHALL 返回 `id`、`name`、`properties`；`properties` 含 `textures`（Base64 的 JSON：`timestamp`、`profileId`、`profileName`、`textures`）和 `uploadableTextures`（`skin,cape`）；默认不带签名，`unsigned=false` 时每条属性 SHALL 带签名。没有这个角色 SHALL 回 204。`POST api/profiles/minecraft` SHALL 按名字批量查，不分大小写，返回里只有 `id` 和角色真正的名字，没有的不出现，超过上限（默认 5 个）SHALL 回 403。`GET api/users/profiles/minecraft/<名字>` SHALL 查一个，没有回 204。

#### Scenario: 带不带签名

- **WHEN** 查一个设了细手臂皮肤的角色，不带参数查一次、`unsigned=false` 查一次
- **THEN** 第一次没有 `signature`；第二次有，验得过；`textures.SKIN.metadata.model` 是 `slim`，`textures.SKIN.url` 以 `/textures/<64 位十六进制>` 结尾，没有 `CAPE`

#### Scenario: 批量查

- **WHEN** 有 `Steve`、`Alex`，查 `["steve","Nobody","Alex","Alex"]`，再查 6 个名字
- **THEN** 第一次返回 `Steve`、`Alex` 两个，没有 `properties`；第二次 403

#### Scenario: 没有这个角色

- **WHEN** 查一个随机的 UUID，查名字 `Nobody`
- **THEN** 都是 204

### Requirement: 角色 UUID

默认 SHALL 照原版离线模式从名字算（`OfflinePlayer:<名字>` 的 MD5，版本 3）；`ygg_uuid_algorithm` 为 `v4` 时 SHALL 随机生成。改名时，`v3` SHALL 按新名字重算，`v4` SHALL 不变。

#### Scenario: 离线算法

- **WHEN** 建角色 `Notch`
- **THEN** UUID 是 `b50ad385829d3141a2167e7d7539ba7f`

#### Scenario: 随机算法改名不变

- **WHEN** 算法设成 `v4`，建角色 `Steve` 后改名 `Steve2`
- **THEN** UUID 第 13 位是 `4`，改名前后一样

### Requirement: 材质上传

`PUT api/user/profile/<uuid>/skin|cape` SHALL 用 `Authorization: Bearer` 认证，收 `multipart/form-data` 的 `file` 和 `model`，成功回 204 并设给角色；`DELETE` SHALL 清掉，回 204。没有令牌或令牌无效 SHALL 回 401 `UnauthorizedException`；角色不存在 404 `NotFoundException`；角色不是令牌主人的 403；不是 PNG、尺寸不对 400 `IllegalArgumentException`；积分不够 403。图片 SHALL 重新编码，不留原文件里和像素无关的数据。

#### Scenario: 上传再清掉

- **WHEN** 上传 64x64 的皮肤、`model=slim`，查档案；再 `DELETE`，查档案
- **THEN** 204；档案里有 `SKIN`，`model` 是 `slim`，下载它的网址得到的图每个像素和上传的一样；清掉以后没有 `SKIN`

#### Scenario: 去掉夹带的数据

- **WHEN** 上传一张 PNG，里面加了 `tEXt` 块、文件末尾接了一段文字
- **THEN** 204，下载到的文件里找不到那两段文字，网址最后一段是这个文件的 SHA-256

#### Scenario: 尺寸不对

- **WHEN** 分别上传 63x64 的皮肤、`model=slim` 的 64x32 皮肤、64x64 的披风、头里写着 60000x60000 的 PNG、一段文字
- **THEN** 都是 400 `IllegalArgumentException`

#### Scenario: 22x17 的披风

- **WHEN** 上传 22x17 的披风
- **THEN** 204，下载到的图是 64x32，左上 22x17 和上传的一样，其余全透明

#### Scenario: 没有权限

- **WHEN** 不带令牌上传；拿自己的令牌给别人的角色上传
- **THEN** 分别是 401 `UnauthorizedException`、403 `ForbiddenOperationException`，别人的角色没有变

### Requirement: 签名公钥和玩家证书

`GET minecraftservices/publickeys` SHALL 返回 `profilePropertyKeys` 和 `playerCertificateKeys`，里面的 `publicKey` 是元数据里那把公钥的 DER 的 Base64。`POST minecraftservices/player/certificates` SHALL 给绑了角色的有效令牌返回 `keyPair`、`publicKeySignatureV2`、`expiresAt`、`refreshedAfter`；签名的内容 SHALL 照原版 26.3 `ProfilePublicKey.Data.signedPayload`。令牌无效 SHALL 回 401。

#### Scenario: 公钥一致

- **WHEN** 取元数据和 `minecraftservices/publickeys`
- **THEN** 去掉头尾和换行后的 PEM 等于两处 `publicKey`

#### Scenario: 玩家证书

- **WHEN** 登录后取证书两次
- **THEN** 两次的公钥一样；私钥和公钥是一对；`publicKeySignatureV2` 对"UUID 16 字节、过期毫秒 8 字节、公钥 DER"按 SHA1withRSA 验得过

### Requirement: 材质文件和 CustomSkinAPI

`GET /textures/<哈希>` 和 `/csl/textures/<哈希>` SHALL 返回 `image/png`，带 `ETag` 和长期缓存；没有的 SHALL 回 404。`GET /<角色名>.json` 和 `/csl/<角色名>.json` SHALL 返回 `username`、`skins`（键是 `default` 或 `slim`）、`cape`；没有这个角色 404，主人被封禁 403。`GET /raw/<编号>` SHALL 在允许下载时返回文件，不允许时 403。

#### Scenario: 材质文件

- **WHEN** 上传皮肤后取它的网址，再带上返回的 `ETag` 取一次；取 `/textures/` 加 64 个 `0`；取 `/textures/..%2Fdata.redb`
- **THEN** 200 `image/png`、304、404、404

#### Scenario: CustomSkinAPI

- **WHEN** 角色设了普通皮肤，取 `/csl/<角色名>.json`；封禁主人后再取；取没有的角色
- **THEN** 200，`skins.default` 是皮肤的哈希，`cape` 是 `null`；403；404

### Requirement: 命令行建账号

`account_server register <目录> <邮箱> <角色名>` SHALL 从标准输入读密码，建用户和角色，打印用户编号，退出码 0；邮箱或角色名已被占用、密码不到 8 个字符、角色名不合规则时 SHALL 打印原因、退出码 1，什么都不建。

#### Scenario: 建账号再登录

- **WHEN** 用程序建 `a@example.com`、`Steve`，再在同一个目录启动服务器用这个邮箱登录
- **THEN** 退出码 0，登录 200，角色是 `Steve`

#### Scenario: 名字被占用

- **WHEN** 再建 `b@example.com`、`steve`
- **THEN** 退出码 1，用 `b@example.com` 登录是 403

### Requirement: 角色名的规则

`player_name_rule` 默认 SHALL 是 `game`：放行的名字和 `net-protocol`「登录」的规则一样，可以是中文。`player_name_length_min` 默认 SHALL 是 1。站长仍能选 `official`、`cjk`、`utf8`、`custom`，已经存着的设置不变。

#### Scenario: 默认能建中文名

- **WHEN** 新装的站点上建角色 `小明`，再建 `小 明`、`§c小明`
- **THEN** 第一个建成，后两个被拒绝

#### Scenario: 站长只许英文

- **WHEN** `player_name_rule` 设成 `official`，建角色 `小明`
- **THEN** 被拒绝
