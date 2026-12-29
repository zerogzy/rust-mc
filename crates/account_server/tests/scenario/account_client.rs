//! 账号服务器和游戏客户端（crate `account`）对接：启动器登录，客户端拿传来的账号看皮肤、进服验证，走真的服务器。
//! 能力 `account-auth`、`player-skin` 的规格，用假服务器的那些测试在 `account` 里。

use crate::common;

use std::time::{Duration, Instant};

use account::{Api, Error, Secret, SkinModel, Skins, User};
use common::*;
use protocol::Component;

const EMAIL: &str = "a@example.com";

fn wait(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(10), "等了 10 秒还没有：{what}");
        std::thread::sleep(Duration::from_millis(3));
    }
}

/// 启动器从首页网址找到接口、登录、选第二个角色；客户端用传来的账号进服验证、看见自己的皮肤和披风；全部退出以后登记不了。
#[test]
fn game_client_uses_the_real_server() {
    let s = TestServer::new();
    let uid = s.user(EMAIL, Some("Alex"));
    s.add_player(uid, "Blake");
    let (skin, cape) = (Image::pattern(64, 64, 1), Image::pattern(64, 32, 2));
    let (token, blake) = (s.login(EMAIL).access, s.uuid("Blake"));
    s.upload(Some(&token), &blake, "skin", Some("slim"), &skin.png()).expect_empty();
    s.upload(Some(&token), &blake, "cape", None, &cape.png()).expect_empty();

    // 启动器做的
    let api = Api::discover(&s.page("")).expect("从首页找到接口").0;
    let e = api.authenticate(EMAIL, &Secret::new("wrong"), None).expect_err("密码不对");
    assert!(matches!(&e, Error::Rejected { message, .. } if message.contains(BAD_CREDENTIALS)), "应该带服务器的说明：{e}");
    let session = api.authenticate(EMAIL, &Secret::new(PASSWORD), None).expect("登录");
    assert_eq!((session.selected, session.available.len()), (None, 2), "两个角色应该要选");
    let role = session.available.iter().find(|p| p.name == "Blake").expect("名单里有 Blake");
    let session = api.refresh(&session.access_token, &session.client_token, Some(role)).expect("选角色");
    assert_eq!(session.selected.as_ref(), Some(role));

    // 客户端拿到的只有这几样；地址写首页也行
    let mut user = User::online(role.id, &role.name, &s.page(""), session.access_token);
    let me = user.game_profile();
    assert_eq!((me.name.as_str(), format!("{:032x}", me.id.0)), ("Blake", blake));

    // 客户端登记，游戏服务器查：对得上才给档案
    let joiner = user.joiner().expect("有账号");
    joiner.join("server-id").expect("登记");
    assert_eq!(api.has_joined("Blake", "server-id", None).unwrap().map(|p| p.id), Some(me.id));
    assert!(api.has_joined("Blake", "other-id", None).unwrap().is_none(), "没登记过的查不到");

    // 签名有效才给的皮肤也拿得到
    let dir = TestDir::empty();
    let mut skins = Skins::new(dir.path().join("skins"));
    skins.get(&me, user.server(), true);
    wait("皮肤做完", || {
        skins.poll();
        !skins.busy()
    });
    let got = skins.get(&me, user.server(), true);
    assert!(got.secure, "服务器的签名应该有效");
    assert_eq!(got.model, SkinModel::Slim);
    let got_cape = got.cape.expect("有披风");
    assert_eq!((got_cape.width, got_cape.height), (64, 32));
    assert!(got_cape.pixels == cape.pixels, "披风和上传的不一样");
    // 皮肤内层会被改成不透明，所以只比颜色
    let rgb = |p: &[u8]| p.chunks(4).map(|c| [c[0], c[1], c[2]]).collect::<Vec<_>>();
    assert!(rgb(&got.body.expect("有皮肤").pixels) == rgb(&skin.pixels), "皮肤和上传的不一样");

    // 在别处全部退出，这个令牌就登记不了了
    api.signout(EMAIL, &Secret::new(PASSWORD)).expect("全部退出");
    let e = joiner.join("server-id-2").expect_err("令牌吊销了");
    let why = Component::translatable("disconnect.loginFailedInfo.invalidSession");
    assert_eq!(e, Component::translatable_with("disconnect.loginFailedInfo", [why]));
}

/// 能力 net-protocol / 需求「登录」 / 场景「中文名字」：中文和原版许的 ASCII 符号，登录、登记、查档案、按名字取的网址都认。
#[test]
fn names_with_any_symbol_work_everywhere() {
    let s = TestServer::new();
    for (i, name) in ["小明", "@\"'\\/:*?<>|", "../小明", "%2F&a=#+"].into_iter().enumerate() {
        let email = format!("p{i}@example.com");
        s.user(&email, Some(name));
        let api = Api::discover(&s.page("")).expect("找到接口").0;
        let session = api.authenticate(&email, &Secret::new(PASSWORD), None).expect("登录");
        let role = session.selected.expect("只有一个角色");
        assert_eq!(role.name, name);
        let mut user = User::online(role.id, name, &s.page(""), session.access_token);
        assert_eq!(user.game_profile().name, name);
        user.joiner().expect("有账号").join("server-id").expect("登记");
        let found = api.has_joined(name, "server-id", None).unwrap().map(|p| (p.id, p.name));
        assert_eq!(found, Some((role.id, name.to_owned())));
        let path: String = name.bytes().map(|b| format!("%{b:02X}")).collect();
        assert_eq!(s.get_page(&format!("csl/{path}.json")).expect(200).json()["username"], name);
        s.get_page(&format!("avatar/player/{path}")).expect(200);
    }
}
