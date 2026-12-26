# account-web Specification

## Purpose

账号服务器给浏览器用的那一面：安装、注册登录、用户中心、皮肤库、管理后台，以及它们调的网页接口。路径、字段和 `{code, message, data}` 照 blessing-skin，页面由程序自己出，不依赖外部的构建工具。

## Requirements

### Requirement: 网页接口的格式
网页接口的路径、请求字段 SHALL 照 blessing-skin-server 的 `routes/web.php` 和控制器。业务结果回 `{"code", "message", "data"}`，成功 `code` 为 0；字段不对回 422 和 `{"message", "errors"}`；没登录回 401，要页面的转到 `/auth/login`；权限不够回 403。会改东西的请求 MUST 带会话里的防跨站令牌，不对回 419。

#### Scenario: 没带防跨站令牌
- **WHEN** 登录后 `POST /user/sign` 不带令牌
- **THEN** 回 419，积分不变

#### Scenario: 没登录
- **WHEN** 没登录就取 `/user/player/list`，`Accept` 是 JSON
- **THEN** 回 401

#### Scenario: 登录后回到原来的页
- **WHEN** 没登录打开 `/user/closet`，转到登录页后登录成功
- **THEN** 响应的 `data.redirectTo` 是 `/user/closet`

### Requirement: 网页登录
`POST /auth/login` SHALL 接受 `identification`（邮箱或角色名）、`password`、`keep`，成功后换新的会话号。同一个地址错过 3 次以后 MUST 要求验证码，计数留一小时。`keep` 为真时会话在浏览器关掉以后仍有效。登出、改密码、改邮箱、封禁、删号后，原来的会话 MUST 失效。

#### Scenario: 用角色名登录
- **WHEN** 用角色名和正确的密码登录
- **THEN** `code` 为 0，带着新会话能打开 `/user`

#### Scenario: 错多了要验证码
- **WHEN** 同一个地址连错 4 次后，用正确的密码、不带 `captcha` 登录
- **THEN** 回 422，`errors` 里有 `captcha`

#### Scenario: 改密码后旧会话失效
- **WHEN** 用户有两个会话，在其中一个里改了密码
- **THEN** 两个会话再打开 `/user` 都转到登录页

### Requirement: 验证码
`/auth/captcha` SHALL 回一张不缓存的图片，答案只存在服务器这一侧，用过一次 MUST 作废，不分大小写。填了 reCAPTCHA 私钥时 SHALL 改为向核对服务器核对，连不上算没通过。

#### Scenario: 答案只能用一次
- **WHEN** 用同一个答案注册两次，第二次换了邮箱
- **THEN** 第二次回 422，`errors` 里有 `captcha`

#### Scenario: reCAPTCHA 核对不通过
- **WHEN** 设了 `recaptcha_secretkey`，核对服务器回 `success` 为假
- **THEN** 注册回 422，没有建账号

### Requirement: 网页注册
`POST /auth/register` SHALL 照站点设置要求昵称或角色名，按 `regs_per_ip` 限制每个地址的注册数，成功后直接登录。关掉注册时页面和接口都 MUST 拒绝。

#### Scenario: 用角色名注册
- **WHEN** `register_with_player_name` 开着，注册时填了 `player_name`
- **THEN** 建好账号和角色，已经登录

#### Scenario: 每个地址的上限
- **WHEN** `regs_per_ip` 为 1，同一个地址注册第二个
- **THEN** `code` 非 0，没有建账号

### Requirement: 安装向导
没有超级管理员时网页 SHALL 转到 `/setup`；完成向导 MUST 填启动时打印的安装码。装过以后 `/setup` 回 403。

#### Scenario: 安装
- **WHEN** 新的数据目录启动，用正确的安装码完成向导
- **THEN** 能用填的邮箱登录并打开 `/admin`，再打开 `/setup` 回 403

#### Scenario: 安装码不对
- **WHEN** 安装码填错
- **THEN** 没有建账号

### Requirement: 签到
`POST /user/sign` SHALL 按 `sign_score` 的范围加随机积分，间隔照 `sign_gap_time`；开着 `sign_after_zero` 时改为每天零点后一次，零点按配置的时区算。

#### Scenario: 签到间隔
- **WHEN** 签到成功后马上再签一次，过 24 小时又签一次
- **THEN** 第二次 `code` 为 1、积分不变，第三次成功

#### Scenario: 零点后可签
- **WHEN** `sign_after_zero` 开着，23:59 签到，两分钟后再签
- **THEN** 两次都成功

### Requirement: 个人资料
`POST /user/profile` SHALL 按 `action` 改昵称、密码、邮箱或删除账号，后三样 MUST 核对当前密码；改邮箱后变成没验证；管理员不能删自己的账号。`POST /user/profile/avatar` 设头像，披风和别人的私有材质不行。

#### Scenario: 删除账号
- **WHEN** 普通用户用正确的密码删号
- **THEN** 账号、角色、会话、令牌都没了，角色名能重新注册

#### Scenario: 管理员不能删自己
- **WHEN** 管理员删自己的账号
- **THEN** `code` 非 0，账号还在

### Requirement: 角色管理
`/user/player` 下 SHALL 能列出、添加、改名、删除角色，设置和清除材质。只能动自己的角色；设的材质 MUST 在自己衣柜里。添加扣积分，删除照 `return_score` 退。

#### Scenario: 动别人的角色
- **WHEN** 对别人的角色发改名请求
- **THEN** 回 403，名字不变

#### Scenario: 设材质后游戏里看得到
- **WHEN** 把衣柜里的皮肤设给角色，再用 Yggdrasil 查这个角色的档案
- **THEN** `textures` 里是这张皮肤

### Requirement: 衣柜
`/user/closet` 下 SHALL 能分页列出、按名字搜、收藏、改名、移除。收藏扣积分、材质的收藏数加一；移除时退积分、收藏数减一、自己角色身上用着的清掉。

#### Scenario: 收藏再移除
- **WHEN** 收藏别人的公开皮肤、设给自己的角色，再从衣柜移除
- **THEN** 收藏数回到原来，角色的皮肤清空，积分照设置退回

#### Scenario: 别人的私有材质
- **WHEN** 收藏别人的私有材质
- **THEN** `code` 非 0，衣柜不变

### Requirement: 皮肤库
`/skinlib/list` SHALL 按类型、关键词、上传者筛选，按时间或收藏数排序，每页 20 个；私有材质只有上传者和管理员看得到。上传、改名、改类型、改公开状态、删除 MUST 由上传者或管理员做，积分照 design D6。

#### Scenario: 私有材质不外露
- **WHEN** 没登录的人列皮肤库、直接打开私有材质的详情
- **THEN** 列表里没有它，详情回 `status_code_for_private` 设的状态码

#### Scenario: 改成私有
- **WHEN** 上传者把别人收藏并穿着的公开材质改成私有
- **THEN** 别人衣柜里没了，别人角色身上的清掉，上传者按差价扣积分

#### Scenario: 同图材质删一个
- **WHEN** 两条材质记录是同一个文件，删掉其中一条
- **THEN** 另一条的文件还能下载

#### Scenario: 重复上传
- **WHEN** 上传一张皮肤库里已有的公开皮肤
- **THEN** `code` 为 2，`data.tid` 是已有的那条，积分不变

### Requirement: 举报
登录的用户 SHALL 能举报材质，同一材质每人一次；管理员能删除材质、封禁上传者或拒绝。举报人的积分照 `reporter_score_modification`、`reporter_reward_score` 加减，每条举报只结算一次。

#### Scenario: 举报通过
- **WHEN** 提交举报扣 5 分、通过奖励 10 分，管理员选删除
- **THEN** 材质没了，举报人比举报前多 10 分，状态是处理完成

#### Scenario: 不能封禁同级
- **WHEN** 管理员处理对另一个管理员的举报，选封禁
- **THEN** `code` 非 0，对方没被封禁

### Requirement: 站内通知
管理员 SHALL 能按全部、普通用户、指定编号、指定邮箱发通知，正文是 Markdown，里面的 HTML MUST 不执行。用户能看没读的，打开后算读过。

#### Scenario: 发和读
- **WHEN** 管理员给所有用户发一条正文带 `<script>` 的通知，用户打开它
- **THEN** 正文里没有 `<script>` 标签，再列通知时没有这条

### Requirement: 管理用户和角色
`/admin` 下只有管理员 SHALL 能进。管理员 MUST 只能动权限比自己低的用户和他们的角色；只有超级管理员能任命管理员；没有人能改自己的权限。

#### Scenario: 普通用户进后台
- **WHEN** 普通用户打开 `/admin/users/list`
- **THEN** 回 403

#### Scenario: 越级
- **WHEN** 管理员改另一个管理员的密码，或把普通用户升成管理员
- **THEN** 都回 403，什么都没变

#### Scenario: 封禁
- **WHEN** 管理员封禁一个登录着的用户
- **THEN** 他的网页会话和 Yggdrasil 令牌都不能用了

### Requirement: 搜索用户
`/admin/users/list` 的 `q` SHALL 支持 `字段:值`、比较、`and`、`or`、`not`、括号和 `sort:`。写错的 MUST 不报 5xx。

#### Scenario: 按条件搜
- **WHEN** 搜 `score>500 and not permission:1 sort:-score`
- **THEN** 只有符合的用户，按积分从高到低

### Requirement: 站点设置
管理后台的各设置页 SHALL 能改全部站点设置，马上生效、重启后还在；数值和正则不合法时 MUST 拒绝，原来的值不变。站名、简介、公告、上传须知、页脚文字按语言各存一份。

#### Scenario: 改了马上生效
- **WHEN** 把 `score_per_player` 改成 50 再添加角色
- **THEN** 扣 50 分

#### Scenario: 分语言的站名
- **WHEN** 在英文界面改站名
- **THEN** 英文页面是新站名，中文页面不变

### Requirement: 语言
网页 SHALL 有简体中文、繁体中文、英文、西班牙文、俄文，按 `lang` 参数、用户设置、cookie、`Accept-Language` 的顺序选。管理员改过的界面文字 MUST 盖住内置的，删掉后恢复。

#### Scenario: 换语言
- **WHEN** 打开 `/auth/login?lang=en`，再打开 `/auth/register`
- **THEN** 两页都是英文

#### Scenario: 改界面文字
- **WHEN** 管理员改了 `auth.login.success` 的中文，再删掉这条改动
- **THEN** 改动后登录回新文字，删掉后回原来的

### Requirement: 没验证邮箱的限制
`require_verification` 开着时，没验证的用户 MUST 不能管理角色、上传、改材质、举报；其他页面照常。

#### Scenario: 没验证
- **WHEN** 没验证的用户上传皮肤，再打开 `/user`
- **THEN** 上传回 403，`/user` 能打开并提示去验证

### Requirement: 头像图和预览图
`/avatar/player/<名>`、`/avatar/user/<编号>`、`/avatar/hash/<哈希>`、`/avatar/<编号>` 和 `/preview/<编号>`、`/preview/hash/<哈希>` SHALL 回 PNG。头像大小由 `size` 定，超过 512 的按 512。没有的给默认头像。

#### Scenario: 头像
- **WHEN** 取一个脸部是纯红的皮肤的头像，`size=64`
- **THEN** 是 64x64 的 PNG，中心是红色

#### Scenario: 没有这个角色
- **WHEN** 取不存在的角色的头像
- **THEN** 回 200 和默认头像

### Requirement: 接口日志
Yggdrasil 的登录、刷新、验证、吊销、登出、进服 SHALL 记下用户、角色、动作、地址、时间。用户只看得到自己的，管理员看全部；日志里 MUST 没有密码和令牌。

#### Scenario: 看自己的
- **WHEN** 两个用户各登录一次游戏，其中一个打开日志页
- **THEN** 只有自己的那条

### Requirement: 页面里的文字不会变成代码
用户填的昵称、角色名、材质名、举报原因显示在页面上时 MUST 转义。

#### Scenario: 带标签的昵称
- **WHEN** 昵称是 `<img src=x onerror=alert(1)>`，打开 `/user`
- **THEN** 页面源码里是转义后的文字
