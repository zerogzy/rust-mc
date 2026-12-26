# 设计

## Context

业务照 blessing-skin-server 的控制器和 `Listeners`，功能清单在 `account-server` 的 design.md。它的页面是 Twig 加 React，要 Node 构建；这里不引入 Node，页面由 Rust 拼出来，交互用一份手写的 JS。

## Goals / Non-Goals

**Goals:** 清单里标"网页 2"的全部做完，OAuth2 除外；关掉 JS 也能登录、注册。
**Non-Goals:** 长得和 blessing-skin 一模一样；插件的钩子（`Filter`、`Dispatcher`）。

## Decisions

### D1 页面怎么出

`web/` 下每个页面一个 Rust 函数，返回拼好的 HTML。拼的时候文字一律经过 `esc()` 转义，只有 Markdown 转出来的和管理员写的 `custom_css`、`custom_js`、`meta_extras` 原样放进去。样式和脚本各一个文件，放 `crates/account_server/static/`，用 `include_bytes!` 编进程序，网址带内容哈希，长期缓存。

列表（角色、衣柜、皮肤库、用户……）由 JS 向网页接口取数据再画；`textContent` 赋值，不拼 `innerHTML`。

3D 预览用 WebGL 手写：皮肤六个部位加外层、披风、鞘翅，走路动画，能暂停、能转。WebGL 不可用时显示服务器出的平面预览图。

### D2 会话

登录后发 `rmc_session`：32 字节随机数，库里只存它的 SHA-256、用户编号、过期时间。没勾"记住我"的浏览器关掉就没，库里 2 小时没用过期（照 `SESSION_LIFETIME=120`）；勾了的 400 天。没登录的访客要存东西时（验证码、登录后回到哪）也发一个，只放内存，最多一万个，满了丢最旧的。Cookie 带 `HttpOnly`、`SameSite=Lax`，https 时带 `Secure`。登录成功换新的会话号，旧的作废。改密码、改邮箱、封禁、删号，这个用户的全部会话作废。

### D3 防跨站请求

所有会改东西的网页请求（POST、PUT、DELETE）要带 `X-CSRF-TOKEN` 头或 `_token` 字段，和会话里的对上，不对回 419 和 `errors.http.csrf-token-mismatch`。登录、注册也要带。Yggdrasil 接口用令牌，不走这条。

### D4 响应格式

照 blessing-skin 的 `json()`：`{"code", "message", "data"}`，业务上的不行也是 200，`code` 非 0。字段没过检查回 422 和 `{"message", "errors": {字段: [文字]}}`，文字用 `validation.yml`。没登录：要 JSON 的回 401，要页面的转到登录页，登录后回到原来的页。分页照 Laravel：`current_page`、`data`、`from`、`to`、`last_page`、`per_page`、`total`。

### D5 验证码

图片自己画：4 个字符（去掉长得像的），内置点阵字形放大、扭曲、加干扰线，出 PNG 100x34。答案放会话里，用一次就作废，不分大小写。填了 `recaptcha_secretkey` 改用 reCAPTCHA：向 `www.recaptcha.net` 核对。核对地址放在 `Config` 里能换，测试指向本机的假服务器。连不上核对服务器算没通过。

同一个地址登录错超过 3 次要验证码，计数留一小时。

### D6 积分和材质的联动

都在 `Site` 的一个事务里做，照 `Listeners`：

- 从衣柜移除：退收藏积分，用着它的本人角色清掉，`likes` 减一，上传者扣回被收藏的奖励。
- 改成私有或删除：别人衣柜里的移除、退积分，别人角色身上的清掉；删除时连上传者的角色也清。上传者按 `return_score` 退存储积分，公开的收回上传奖励。
- 改公开状态：按两种单价的差价补扣或退；不够不让改；已有一样的公开材质不让改。
- 文件被最后一条材质记录用完才删。原版举报删除时不看别的记录直接删文件，会让别人的同图材质丢文件，这里和普通删除一样看引用。
- 上传者已经删号的，跳过对他的加减。原版移除收藏时这里会报错。

### D7 头像图和预览图

头像照 `TextureController`：正脸加外层，可以给 `size`（默认 100，最大 512）、`3d`。预览图画正面和背面，披风画正面。只出 PNG。画过的存在数据目录 `cache/`，名字是材质哈希加参数；`enable_avatar_cache`、`enable_preview_cache` 关掉时每次现画。没有的角色、材质给默认的灰色头像。

### D8 语言

顺序：网址里的 `lang`、用户存的 `locale`、`locale` cookie、`Accept-Language`、简体中文。改过的界面文字存库里，盖在内置文字上。给 JS 的是 `front-end` 一组，按当前语言放进页面。

站名、简介、公告、上传须知、页脚文字按语言各存一份（键后面加 `_语言`），没有就用不带后缀的。

### D9 安装

库里没有超级管理员时，除了静态文件和游戏接口，网页一律转到 `/setup`。`/setup/finish` 建超级管理员、存站名，做完 `/setup` 回 403 和"已安装过"。启动时没装过会打印一个一次性的安装码，向导里要填它：服务器一开就在网上，不能让第一个碰到的人当管理员。

### D10 接口日志

照插件的 `ygg_log`：登录、刷新、验证、吊销、登出、进服，记用户、角色、动作、地址、时间。留 90 天，最多十万条。用户看自己的，管理员看全部。

### D11 搜索

管理后台的 `q` 照 `lorisleiva/laravel-search-string` 常用的那部分：`字段:值`、`字段>值`、`字段<值`、`not`、`and`、`or`、括号、`sort:字段`（前面加 `-` 倒序），没写字段的词在邮箱、昵称、角色名里找。写错的回空列表和提示，不报 500。

### D12 测试怎么进来

- `AccountServer::setup_code() -> Option<String>`：没装过时的安装码，`serve` 打印的就是它；装过是 `None`。
- `Config::recaptcha_url`：核对地址，默认是官方的，测试指向自己起的假服务器。不进 `config.json`。
- 验证码：测试不认图，用 `Site::captcha_answer(会话 cookie 的值) -> Option<String>` 取答案。它只在进程里能调，不接到任何网络接口上。
- 防跨站令牌：每个页面的 `<meta name="csrf-token">`。没登录的先打开 `/auth/login` 拿令牌和 cookie。
- 建管理员：`Site::register` 加 `Site::set_permission`，有超级管理员就算装过。

## Risks / Trade-offs

- 自己画的验证码挡不住专门写的识别程序 → 配合每地址注册数和登录限速，要更强的填 reCAPTCHA。
- `custom_js` 是管理员写的脚本，在所有页面里跑 → 和 blessing-skin 一样，只有管理员能改。
- 管理员能改界面文字，文字里的 HTML 会被转义，和原版允许 HTML 的几条不一样 → 需要链接的那几条由页面自己拼。
