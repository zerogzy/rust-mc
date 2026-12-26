//! 能力 `account-web` 的场景测试：头像图和预览图。
//! 皮肤用 Yggdrasil 的材质上传接口传上去，图从真的服务器取回来解码了看像素。

mod common;
#[path = "common/web.rs"]
mod web;

use std::path::Path;

use common::*;
use serde_json::json;
use web::*;

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const CLEAR: [u8; 4] = [0; 4];

// ---------------------------------------------------------------- 造材质

/// 把 `x`、`y` 起、宽 `w` 高 `h` 的一块涂成一种颜色。
fn paint(image: &mut Image, [x, y, w, h]: [u32; 4], color: [u8; 4]) {
    for py in y..y + h {
        for px in x..x + w {
            let at = ((py * image.width + px) * 4) as usize;
            image.pixels[at..at + 4].copy_from_slice(&color);
        }
    }
}

/// 整张一种颜色。
fn filled(width: u32, height: u32, color: [u8; 4]) -> Image {
    Image { width, height, pixels: color.repeat((width * height) as usize) }
}

/// 皮肤：正脸是 `face`，后脑勺是绿的，别的地方是蓝的，外层全透明。
/// `scale` 是 64 宽的几倍；`tall` 为假时是没有外层手脚的 64x32。
fn skin(scale: u32, tall: bool, face: [u8; 4]) -> Image {
    let height = if tall { 64 } else { 32 };
    let mut image = filled(64 * scale, height * scale, BLUE);
    let mut block = |area: [u32; 4], color| paint(&mut image, area.map(|n| n * scale), color);
    block([8, 8, 8, 8], face);
    block([24, 8, 8, 8], GREEN);
    block([32, 0, 32, 16], CLEAR);
    if tall {
        block([0, 32, 56, 16], CLEAR);
        block([0, 48, 16, 16], CLEAR);
        block([48, 48, 16, 16], CLEAR);
    }
    image
}

/// 披风：朝外的正面是红的，朝里的背面是绿的，别的地方是蓝的。
fn cape() -> Image {
    let mut image = filled(64, 32, BLUE);
    paint(&mut image, [1, 1, 10, 16], RED);
    paint(&mut image, [12, 1, 10, 16], GREEN);
    image
}

// ---------------------------------------------------------------- 上传和取图

/// 传上去的一份材质。
struct Texture {
    tid: u64,
    hash: String,
}

/// 用游戏的接口给 `email` 唯一的角色传材质，查出它的哈希和编号。`kind` 是 `skin` 或 `cape`。
#[track_caller]
fn upload(s: &TestServer, email: &str, kind: &str, model: Option<&str>, image: &Image) -> Texture {
    let session = s.login(email);
    s.upload(Some(&session.access), session.uuid(), kind, model, &image.png()).expect_empty();
    let url = string(&s.textures(session.uuid())[kind.to_uppercase().as_str()]["url"]);
    let hash = url.rsplit_once("/textures/").unwrap_or_else(|| panic!("网址不对：{url}")).1.to_owned();
    // 上传接口不回编号，拿 `/raw/<编号>` 的内容和材质文件对。
    let file = s.get(&url).expect(200).body;
    s.set_option("allow_downloading_texture", "true");
    let tid = (0..20)
        .find(|tid| {
            let reply = s.get_page(&format!("raw/{tid}"));
            reply.status == 200 && reply.body == file
        })
        .expect("找不到刚传的材质的编号");
    Texture { tid, hash }
}

/// 建用户 `<player>@example.com` 和角色，传一张皮肤。
#[track_caller]
fn player_with_skin(s: &TestServer, player: &str, image: &Image) -> Texture {
    let email = format!("{player}@example.com");
    s.user(&email, Some(player));
    upload(s, &email, "skin", None, image)
}

/// 取一张图，断言是 200 的 PNG。`path` 不带开头的斜杠。
#[track_caller]
fn picture(s: &TestServer, path: &str) -> Image {
    let reply = s.get_page(path);
    assert_eq!(reply.status, 200, "{path}：{}", reply.text());
    assert_eq!(reply.header("content-type"), Some("image/png"), "{path}");
    Image::decode(&reply.body)
}

fn size(image: &Image) -> (u32, u32) {
    (image.width, image.height)
}

/// 中心的像素。
fn center(image: &Image) -> [u8; 4] {
    image.pixel(image.width / 2, image.height / 2)
}

/// 图里有没有这个颜色的像素。
fn has(image: &Image, color: [u8; 4]) -> bool {
    image.pixels.chunks(4).any(|p| p == color)
}

// ---------------------------------------------------------------- 头像

/// account-web / 头像图和预览图 / 头像
#[test]
fn avatar_of_red_face() {
    let s = installed();
    player_with_skin(&s, "Steve", &skin(1, true, RED));
    let avatar = picture(&s, "avatar/player/Steve?size=64");
    assert_eq!(size(&avatar), (64, 64));
    assert_eq!(center(&avatar), RED);
}

/// account-web / 头像图和预览图 / 头像
/// 四种地址都取得到，而且是对的那张：另有一个角色的脸是绿的。
#[test]
fn four_avatar_addresses() {
    let s = installed();
    let (steve, steve_web) = s.normal_user("steve@example.com", Some("Steve"));
    let (alex, alex_web) = s.normal_user("alex@example.com", Some("Alex"));
    let red = upload(&s, "steve@example.com", "skin", None, &skin(1, true, RED));
    let green = upload(&s, "alex@example.com", "skin", None, &skin(1, true, GREEN));
    assert_ne!(red.tid, green.tid);
    steve_web.post("/user/profile/avatar", json!({"tid": red.tid})).ok();
    alex_web.post("/user/profile/avatar", json!({"tid": green.tid})).ok();

    for (player, uid, texture, face) in [("Steve", steve, &red, RED), ("Alex", alex, &green, GREEN)] {
        for path in [
            format!("avatar/player/{player}"),
            format!("avatar/user/{uid}"),
            format!("avatar/hash/{}", texture.hash),
            format!("avatar/{}", texture.tid),
        ] {
            let avatar = picture(&s, &format!("{path}?size=64"));
            assert_eq!(size(&avatar), (64, 64), "{path}");
            assert_eq!(center(&avatar), face, "{path}");
        }
    }
}

/// account-web / 头像图和预览图 / `size` 的默认值和上限（需求正文和 design D7，没有单独的场景）
#[test]
fn avatar_size() {
    let s = installed();
    player_with_skin(&s, "Steve", &skin(1, true, RED));
    for (query, side) in [
        ("", 100),
        ("?size=16", 16),
        ("?size=512", 512),
        ("?size=513", 512),
        ("?size=100000", 512),
    ] {
        let avatar = picture(&s, &format!("avatar/player/Steve{query}"));
        assert_eq!(size(&avatar), (side, side), "{query}");
        assert_eq!(center(&avatar), RED, "{query}");
    }
}

/// account-web / 头像图和预览图 / 正脸加外层（design D7，没有单独的场景）
#[test]
fn avatar_has_the_outer_layer() {
    let s = installed();
    let mut image = skin(1, true, RED);
    paint(&mut image, [40, 8, 8, 8], GREEN);
    player_with_skin(&s, "Steve", &image);
    assert_eq!(center(&picture(&s, "avatar/player/Steve?size=64")), GREEN, "外层没有盖在脸上");
}

/// account-web / 头像图和预览图 / 别的尺寸的皮肤（没有单独的场景）
/// 上传接口收 64x32 和 128x128 的皮肤，头像和预览图也要认。
#[test]
fn old_and_large_skins() {
    let s = installed();
    for (player, scale, tall) in [("Old", 1, false), ("Large", 2, true)] {
        let texture = player_with_skin(&s, player, &skin(scale, tall, RED));
        assert_eq!(center(&picture(&s, &format!("avatar/player/{player}?size=64"))), RED, "{player}");
        let preview = picture(&s, &format!("preview/{}", texture.tid));
        assert!(has(&preview, RED) && has(&preview, GREEN), "{player} 的预览图没有正面和背面");
    }
}

/// account-web / 头像图和预览图 / `3d`（design D7，没有单独的场景）
/// 长什么样没写，只断言是指定大小的 PNG，而且和平面的不是同一张。
#[test]
fn avatar_in_3d() {
    let s = installed();
    player_with_skin(&s, "Steve", &skin(1, true, RED));
    let flat = picture(&s, "avatar/player/Steve?size=64");
    for query in ["size=64&3d", "size=64&3d=1"] {
        let avatar = picture(&s, &format!("avatar/player/Steve?{query}"));
        assert_eq!(size(&avatar), (64, 64), "{query}");
        assert!(avatar != flat, "{query} 没有起作用");
    }
    // 没有的角色也一样出 PNG。
    assert_eq!(size(&picture(&s, "avatar/player/Nobody?size=64&3d")), (64, 64));
}

/// account-web / 头像图和预览图 / 没有这个角色
/// 用户、哈希、编号不存在，角色没有皮肤、用户没设头像，也是同一张默认头像。
#[test]
fn default_avatar() {
    let s = installed();
    player_with_skin(&s, "Steve", &skin(1, true, RED));
    let bare = s.user("bare@example.com", Some("Bare"));

    let default = picture(&s, "avatar/player/Nobody?size=64");
    assert_eq!(size(&default), (64, 64));
    // 不用 assert_eq!，不然不对时会打出上万个像素。
    assert!(default != picture(&s, "avatar/player/Steve?size=64"), "默认头像和有皮肤的一样");
    for path in [
        "avatar/user/999999".to_owned(),
        format!("avatar/hash/{}", "0".repeat(64)),
        "avatar/999999".to_owned(),
        "avatar/player/Bare".to_owned(),
        format!("avatar/user/{bare}"),
    ] {
        assert!(picture(&s, &format!("{path}?size=64")) == default, "{path} 不是默认头像");
    }
}

// ---------------------------------------------------------------- 预览图

/// account-web / 头像图和预览图 / 皮肤的预览图（需求正文和 design D7，没有单独的场景）
/// 两种地址都有正面（红脸）和背面（绿后脑勺），粗细手臂都行。
#[test]
fn skin_preview_shows_front_and_back() {
    let s = installed();
    for (player, model) in [("Steve", None), ("Alex", Some("slim"))] {
        let email = format!("{player}@example.com");
        s.user(&email, Some(player));
        // 两个人的图要不一样，不然是同一个哈希。
        let mut image = skin(1, true, RED);
        if model.is_some() {
            paint(&mut image, [0, 0, 1, 1], RED);
        }
        let texture = upload(&s, &email, "skin", model, &image);
        for path in [format!("preview/{}", texture.tid), format!("preview/hash/{}", texture.hash)] {
            let preview = picture(&s, &path);
            assert!(has(&preview, RED), "{player}：{path} 没有正面");
            assert!(has(&preview, GREEN), "{player}：{path} 没有背面");
        }
    }
}

/// account-web / 头像图和预览图 / 披风的预览图（design D7，没有单独的场景）
/// 只画正面。
#[test]
fn cape_preview_shows_the_front() {
    let s = installed();
    s.user("a@example.com", Some("Steve"));
    let texture = upload(&s, "a@example.com", "cape", None, &cape());
    for path in [format!("preview/{}", texture.tid), format!("preview/hash/{}", texture.hash)] {
        let preview = picture(&s, &path);
        assert!(has(&preview, RED), "{path} 没有正面");
        assert!(!has(&preview, GREEN), "{path} 画了背面");
    }
}

/// account-web / 头像图和预览图 / 没有的材质的预览图（没有单独的场景）
/// 规格的字面是给默认头像，blessing-skin 是 404；没写死，两种都放过，别的结果算错。
#[test]
fn preview_of_missing_texture() {
    let s = installed();
    for path in ["preview/999999".to_owned(), format!("preview/hash/{}", "0".repeat(64))] {
        if s.get_page(&path).status != 404 {
            picture(&s, &path);
        }
    }
}

// ---------------------------------------------------------------- 缓存

/// 目录里一共有几个文件，目录不存在算 0。
fn count_files(dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    entries
        .map(|entry| {
            let path = entry.expect("列目录").path();
            if path.is_dir() { count_files(&path) } else { 1 }
        })
        .sum()
}

/// account-web / 头像图和预览图 / 开关缓存（design D7，没有单独的场景）
/// 关着时每次现画、不留文件；开着时存在 `cache/`；两种出的图一样，不同参数的不会串。
#[test]
fn cache_does_not_change_pictures() {
    let s = installed();
    let texture = player_with_skin(&s, "Steve", &skin(1, true, RED));
    let avatars = [
        "avatar/player/Steve?size=64".to_owned(),
        "avatar/player/Steve".to_owned(),
        "avatar/player/Steve?size=64&3d".to_owned(),
        format!("avatar/{}?size=128", texture.tid),
    ];
    let previews = [format!("preview/{}", texture.tid), format!("preview/hash/{}", texture.hash)];
    let take = |paths: &[String]| paths.iter().map(|path| picture(&s, path)).collect::<Vec<_>>();
    let cached = || count_files(&s.dir.path().join("cache"));

    s.set_option("enable_avatar_cache", "false");
    s.set_option("enable_preview_cache", "false");
    let (plain_avatars, plain_previews) = (take(&avatars), take(&previews));
    assert_eq!(cached(), 0, "关着缓存还是存了");

    // 两个开关各管各的。每种取两遍：第一遍现画再存，第二遍读存下的。
    s.set_option("enable_avatar_cache", "true");
    for _ in 0..2 {
        assert!(take(&avatars) == plain_avatars, "开了缓存头像不一样");
    }
    let after_avatars = cached();
    assert!(after_avatars > 0, "开了缓存却没存头像");
    take(&previews);
    assert_eq!(cached(), after_avatars, "预览图的缓存关着，还是存了");

    s.set_option("enable_preview_cache", "true");
    for _ in 0..2 {
        assert!(take(&previews) == plain_previews, "开了缓存预览图不一样");
    }
    assert!(cached() > after_avatars, "开了缓存却没存预览图");
}

/// account-web / 头像图和预览图 / 换了皮肤（缓存按材质哈希存，design D7，没有单独的场景）
#[test]
fn cached_avatar_follows_the_skin() {
    let s = installed();
    s.set_option("enable_avatar_cache", "true");
    player_with_skin(&s, "Steve", &skin(1, true, RED));
    assert_eq!(center(&picture(&s, "avatar/player/Steve?size=64")), RED);
    upload(&s, "Steve@example.com", "skin", None, &skin(1, true, GREEN));
    assert_eq!(center(&picture(&s, "avatar/player/Steve?size=64")), GREEN, "还是旧皮肤的头像");
}
