//! 账号服务器和游戏客户端（crate `account`）对接：客户端的登录、皮肤、进服验证，走真的服务器。
//! 能力 `account-auth`、`player-skin` 的规格，用假服务器的那些测试在 `account` 里。

use crate::common;

use std::time::{Duration, Instant};

use account::{Api, Login, Problem, Secret, SkinModel, Skins, Status};
use common::*;

const EMAIL: &str = "a@example.com";

fn wait(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(10), "等了 10 秒还没有：{what}");
        std::thread::sleep(Duration::from_millis(3));
    }
}

fn settle(login: &mut Login) {
    wait("请求做完", || {
        login.poll();
        login.status() != Status::Busy
    });
}

/// 从首页网址找到接口、登录、选第二个角色、进服验证、看见自己的皮肤和披风；重开还在，全部退出以后要重新登录。
#[test]
fn game_client_uses_the_real_server() {
    let s = TestServer::new();
    let uid = s.user(EMAIL, Some("Alex"));
    s.add_player(uid, "Blake");
    let (skin, cape) = (Image::pattern(64, 64, 1), Image::pattern(64, 32, 2));
    let (token, blake) = (s.login(EMAIL).access, s.uuid("Blake"));
    s.upload(Some(&token), &blake, "skin", Some("slim"), &skin.png()).expect_empty();
    s.upload(Some(&token), &blake, "cape", None, &cape.png()).expect_empty();

    let dir = TestDir::empty();
    let file = dir.path().join("account.json");
    let mut login = Login::load(file.clone());
    login.sign_in(&s.page(""), EMAIL, Secret::new("wrong"));
    settle(&mut login);
    assert_eq!(login.status(), Status::SignedOut);
    let problem = login.problem.clone().expect("密码不对要有原因").to_string();
    assert!(problem.contains(BAD_CREDENTIALS), "应该带服务器的说明：{problem}");

    login.sign_in(&s.page(""), EMAIL, Secret::new(PASSWORD));
    settle(&mut login);
    let Status::Choosing(list) = login.status() else { panic!("两个角色应该要选，现在 {:?}，{:?}", login.status(), login.problem) };
    let at = list.iter().position(|p| p.name == "Blake").expect("名单里有 Blake");
    assert_eq!(list.len(), 2);
    login.choose(at);
    settle(&mut login);
    assert_eq!(login.status(), Status::SignedIn, "{:?}", login.problem);

    // 重开：令牌还能用
    drop(login);
    let mut login = Login::load(file.clone());
    wait("启动时的检查做完", || {
        login.poll();
        login.server().is_some_and(|s| s.1.register.is_some() || s.1.homepage.is_some())
    });
    let me = login.account().expect("重开还是已登录").profile.clone();
    assert_eq!((me.name.as_str(), format!("{:032x}", me.id.0)), ("Blake", blake));

    // 客户端登记，游戏服务器查：对得上才给档案
    let joiner = login.joiner().expect("已登录");
    joiner.api.join(&joiner.access_token, me.id, "server-id").expect("登记");
    let api = Api::discover(&s.page("")).expect("游戏服务器也从首页找").0;
    assert_eq!(api.has_joined("Blake", "server-id", None).unwrap().map(|p| p.id), Some(me.id));
    assert!(api.has_joined("Blake", "other-id", None).unwrap().is_none(), "没登记过的查不到");

    // 签名有效才给的皮肤也拿得到
    let mut skins = Skins::new(dir.path().join("skins"));
    skins.get(&me, login.server(), true);
    wait("皮肤做完", || {
        skins.poll();
        !skins.busy()
    });
    let got = skins.get(&me, login.server(), true);
    assert!(got.secure, "服务器的签名应该有效");
    assert_eq!(got.model, SkinModel::Slim);
    let got_cape = got.cape.expect("有披风");
    assert_eq!((got_cape.width, got_cape.height), (64, 32));
    assert!(got_cape.pixels == cape.pixels, "披风和上传的不一样");
    // 皮肤内层会被改成不透明，所以只比颜色
    let rgb = |p: &[u8]| p.chunks(4).map(|c| [c[0], c[1], c[2]]).collect::<Vec<_>>();
    assert!(rgb(&got.body.expect("有皮肤").pixels) == rgb(&skin.pixels), "皮肤和上传的不一样");

    // 在别处全部退出，再开就要重新登录
    api.signout(EMAIL, &Secret::new(PASSWORD)).expect("全部退出");
    let mut login = Login::load(file);
    wait("变成没登录", || {
        login.poll();
        login.status() == Status::SignedOut
    });
    assert_eq!(login.problem, Some(Problem::Expired));
}
