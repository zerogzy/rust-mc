每组是一个功能，组内先由子代理照规格写场景测试、再写实现和单元测试，单项测试通过后一起提交，接着做下一组。审查按 `docs/冲刺.md`「临时例外」第 2 条，做完自查一次，记进 `review.md`。没有标"需用户"的任务。所有 cargo 命令前面加排队脚本。场景测试都起真的服务器、只连本机回环，不读本机文件，CI 上能跑。

## 1. 提案

- [x] 1.1 写 proposal、design、specs、tasks。验证：`openspec validate account-web --strict` 通过，提交。

## 2. 会话、登录、安装

- [x] 2.1 场景测试 `tests/scenario_account_web_auth.rs`：网页接口的格式、网页登录、验证码、网页注册、安装向导、语言（换语言）。
- [x] 2.2 数据库新表（会话、通知、举报、界面文字、接口日志），旧数据目录能打开；会话、防跨站令牌、响应格式、字段检查、语言选择；验证码和 reCAPTCHA；登录、注册、登出、补邮箱、安装的接口。单元测试：旧数据目录打开、会话过期、验证码图片。验证：2.1 通过，`cargo test -p account_server`。

## 3. 用户和材质的业务

- [x] 3.1 场景测试 `tests/scenario_account_web_user.rs`：签到、个人资料、角色管理、衣柜、皮肤库、举报、没验证邮箱的限制。
- [x] 3.2 对应的业务（`site/`）和接口，积分和材质的联动照 design D6。单元测试：D6 每一条。验证：3.1 通过，`cargo test -p account_server`。

## 4. 管理后台的接口

- [x] 4.1 场景测试 `tests/scenario_account_web_admin.rs`：站内通知、管理用户和角色、搜索用户、站点设置、语言（改界面文字）、接口日志。
- [x] 4.2 对应的业务和接口。单元测试：搜索语句的解析。验证：4.1 通过，`cargo test -p account_server`。

## 5. 图片

- [x] 5.1 场景测试 `tests/scenario_account_web_images.rs`：头像图和预览图。
- [x] 5.2 头像、预览图的绘制和缓存。验证：5.1 通过，`cargo test -p account_server`。

## 6. 页面

- [x] 6.1 场景测试 `tests/scenario_account_web_pages.rs`：页面里的文字不会变成代码；每个页面都能打开、引用的静态文件都在。
- [x] 6.2 布局、样式、脚本、3D 预览；首页、登录注册、用户中心、皮肤库、管理后台、安装向导、出错页。验证：6.1 通过；用浏览器逐页打开，五种语言、深色模式、窄屏各看一遍截图，控制台没有报错。

## 7. 收尾

- [x] 7.1 自查一次，写 `review.md`、`debt.md`；和 blessing-skin 的路由表逐条对，漏的补上。
- [ ] 7.2 合 origin/main，推分支跑 CI，本机跑 `pwsh tools/ci/test.ps1 -Local`，两半在同一个提交上通过。
- [ ] 7.3 拿 `merge.lock`，归档，合回 main，推送，删分支；留言板和收尾说明。不跑客户端的端到端和跑分：这个变更不动客户端和模拟。
