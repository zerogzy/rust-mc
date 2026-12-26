# 留下的问题

## 归后面的变更

- `/auth/forgot`、`/auth/reset/{uid}`、`/auth/verify/{user}`、`/user/email-verification`：归 `account-mail`。在那之前开着 `require_verification` 时，只能由管理员在后台把用户标成已验证。
- 登录页的"忘记密码"链接也等 `account-mail` 再放，现在放了是死链。
- `/user/oauth/manage` 和 `/api` 下的接口：归 `account-oauth`。

## 和 blessing-skin 有意不同

- 安装向导只有一页，没有 `/setup/database`、`/setup/info`：数据库是内嵌的，没有要选的。多一个安装码（留言板已写"要定："）。
- 私有上传不给上传奖励。原版公开、私有都算，再在改成私有时收回。
- 移除自己收藏的自己的材质，不扣被收藏的奖励；把材质改成私有，也不收回已经给的被收藏奖励。
- 搜索语句写错时回空页，多带一个 `wrong_query: true`，页面据此提示。
- `max_upload_file_size`、`favicon_url`、`cdn_address` 三项不显示原版的说明，那几句讲的是 PHP 的配置和目录。

## 照原版留着的

- Yggdrasil 那几页的文字，原版插件只有简体中文和英文；繁体、西班牙文、俄文下显示英文。3D 预览的三个按钮在这三种语言里同样是英文。

## 规格没写清、照实现定的

- 没有的材质要预览图，回 404；拿披风当头像回 422。
- 验证码填错后，原来的答案作废，要换一张。
- 管理员不能删自己；管理员改别人的密码也要 8～32 个字符；管理员动别人的衣柜同样查权限高低。

## 测试没盖到

- `/admin/chart` 的数字、`/admin/status` 的内容没有场景测试。
- 脚本画出来的列表怎么转义，只靠浏览器里看，没有自动测试。
