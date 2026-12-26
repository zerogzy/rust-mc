//! 能力 player-skin「取得皮肤」的场景测试（openspec 变更 account-client）：贴图从进程里的假账号服务器走真的 HTTP 下载。
//! 只用回环地址，端口由系统分配；贴图是现画的。

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use account::fake::{Answer, FakeProfile, FakeServer};
use account::{Api, Image, PlayerSkin, Server, SkinModel, Skins};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use protocol::{GameProfile, Property, Uuid};
use serde_json::{Value, json};

/// 默认皮肤是细手臂的 efe，算式在 [`default_skin_matches_vanilla`]。
const ALEX: Uuid = Uuid(0x1111_2222_3333_4444_8555_6666_7777_8888);
const ALEX_DEFAULT: &str = "entity/player/slim/efe";
const BLAKE: Uuid = Uuid(0x9999_aaaa_bbbb_4ccc_8ddd_eeee_ffff_0001);

// ---------------------------------------------------------------- 辅助

/// 测试自己的临时目录，丢掉就删。
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> TempDir {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("rmc-test-player-skin-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }

    fn skins(&self) -> Skins {
        Skins::new(self.0.clone())
    }

    /// 缓存里的全部文件，子目录里的也算。
    fn files(&self) -> Vec<PathBuf> {
        fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
            for e in std::fs::read_dir(dir).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() { walk(&p, out) } else { out.push(p) }
            }
        }
        let mut out = Vec::new();
        walk(&self.0, &mut out);
        out
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 要一次外观，等后台做完（10 秒还没完就失败），返回最后的样子。
fn finish(skins: &mut Skins, profile: &GameProfile, server: &Server, require_secure: bool) -> PlayerSkin {
    skins.get(profile, Some(server), require_secure);
    let start = Instant::now();
    while skins.busy() {
        assert!(start.elapsed() < Duration::from_secs(10), "等了 10 秒贴图还没好");
        skins.poll();
        std::thread::sleep(Duration::from_millis(3));
    }
    skins.get(profile, Some(server), require_secure)
}

fn meet(server: &FakeServer) -> Server {
    Arc::new(Api::discover(&server.root()).expect("假服务器开着"))
}

fn profile(server: &Server, id: Uuid) -> GameProfile {
    server.0.profile(id).expect("查得到").expect("有这个角色")
}

/// 一个账号一个角色 Alex 的服务器，角色带这两张贴图（手臂粗细是宽的，和 Alex 的默认皮肤相反）。
fn alex_with(skin: Option<Vec<u8>>, cape: Option<Vec<u8>>) -> (FakeServer, Server, GameProfile) {
    let fake = FakeServer::start();
    fake.add_user("alex@example.test", "any", vec![FakeProfile { skin, cape, ..FakeProfile::new(ALEX, "Alex") }]);
    let server = meet(&fake);
    let alex = profile(&server, ALEX);
    (fake, server, alex)
}

/// 每个像素颜色不同、都不透明的图。
fn plain(x: u32, y: u32) -> [u8; 4] {
    [x as u8, y as u8, 7, 255]
}

fn image(width: u32, height: u32, color: impl Fn(u32, u32) -> [u8; 4]) -> Image {
    let pixels = (0..height).flat_map(|y| (0..width).map(move |x| (x, y))).flat_map(|(x, y)| color(x, y)).collect();
    Image { width, height, pixels }
}

fn encode(i: &Image) -> Vec<u8> {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, i.width, i.height);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    let mut w = e.write_header().unwrap();
    w.write_image_data(&i.pixels).unwrap();
    w.finish().unwrap();
    out
}

fn pixel(i: &Image, x: u32, y: u32) -> [u8; 4] {
    let at = ((y * i.width + x) * 4) as usize;
    i.pixels[at..at + 4].try_into().unwrap()
}

/// 逐个像素比，不一样时说出是哪一个。
fn assert_same(got: &Option<Arc<Image>>, want: &Image, what: &str) {
    let got = got.as_ref().unwrap_or_else(|| panic!("{what}：没有贴图"));
    assert_eq!((got.width, got.height), (want.width, want.height), "{what}的尺寸");
    for y in 0..want.height {
        for x in 0..want.width {
            assert_eq!(pixel(got, x, y), pixel(want, x, y), "{what}的 ({x}, {y})");
        }
    }
}

/// Alex 用的是默认皮肤，什么贴图也没有。
fn assert_alex_default(s: &PlayerSkin, case: &str) {
    assert!(s.body.is_none() && s.cape.is_none() && s.elytra.is_none(), "{case}：应该没有自己的贴图");
    assert_eq!((s.fallback.as_str(), s.model), (ALEX_DEFAULT, SkinModel::Slim), "{case}");
}

/// 档案里 `textures` 的内容。
fn textures(p: &GameProfile) -> Value {
    let property = p.properties.iter().find(|p| p.name == "textures").expect("有 textures 属性");
    let v: Value = serde_json::from_slice(&STANDARD.decode(&property.value).unwrap()).unwrap();
    v["textures"].clone()
}

/// 签好名的 Alex 的档案，`textures` 自己写。
fn alex(textures: Value) -> GameProfile {
    let value = json!({ "timestamp": 0, "profileName": "Alex", "textures": textures });
    let property = FakeServer::sign("textures", &STANDARD.encode(value.to_string()));
    GameProfile { id: ALEX, name: "Alex".into(), properties: vec![property] }
}

/// 下载贴图的请求有几次。
fn downloads(fake: &FakeServer) -> usize {
    fake.requests().iter().filter(|r| r.starts_with("/textures/")).count()
}

// ---------------------------------------------------------------- 取得皮肤

/// player-skin / 取得皮肤 / 下载并缓存
#[test]
fn downloaded_then_read_from_cache() {
    let body = image(64, 64, plain);
    // 披风和鞘翅贴图不处理，透明的像素要原样留着
    let cape = image(64, 32, |x, y| [y as u8, x as u8, 90, (x * 4) as u8]);
    let elytra = image(64, 32, |x, y| [200, y as u8, x as u8, (y * 8) as u8]);

    let (fake, server, only_two) = alex_with(Some(encode(&body)), Some(encode(&cape)));
    // 假服务器的档案里没有鞘翅：借另一个角色的披风放上去，再自己拼档案
    let other = FakeProfile { cape: Some(encode(&elytra)), ..FakeProfile::new(BLAKE, "Blake") };
    fake.add_user("blake@example.test", "any", vec![other]);
    let mut t = textures(&only_two);
    t["ELYTRA"] = textures(&profile(&server, BLAKE))["CAPE"].clone();
    let alex = alex(t);

    let check = |s: &PlayerSkin| {
        assert_same(&s.body, &body, "皮肤");
        assert_same(&s.cape, &cape, "披风");
        assert_same(&s.elytra, &elytra, "鞘翅");
        assert_eq!(s.model, SkinModel::Wide, "手臂粗细照皮肤的，不照默认皮肤的");
    };
    let dir = TempDir::new();
    let mut skins = dir.skins();
    assert_alex_default(&skins.get(&alex, Some(&server), false), "还没下载");
    check(&finish(&mut skins, &alex, &server, false));
    assert_eq!(downloads(&fake), 3, "三张各下一次");

    // 关掉账号服务器，换一个新的 Skins 等于重开：只能来自缓存目录
    drop((skins, fake));
    check(&finish(&mut dir.skins(), &alex, &server, false));
}

/// player-skin / 取得皮肤 / 默认皮肤
///
/// `UUID.hashCode()` 是 `hilo = 高 64 位 ^ 低 64 位`，再 `(int)(hilo >> 32) ^ (int)hilo`，也就是四段 32 位异或，
/// 结果是有符号的。选第 `Math.floorMod(hash, 18)` 个，次序照 `DEFAULT_SKINS`：
/// 0～8 是细手臂的 alex ari efe kai makena noor steve sunny zuri，9～17 是宽手臂的同样九个。
#[test]
fn default_skin_matches_vanilla() {
    let slim = SkinModel::Slim;
    let wide = SkinModel::Wide;
    let cases = [
        // 0
        (Uuid(0), "entity/player/slim/alex", slim),
        // 6
        (Uuid(6), "entity/player/slim/steve", slim),
        // 12 - 9 = 3
        (Uuid(12), "entity/player/wide/kai", wide),
        // 1 ^ 2 ^ 4 ^ 8 = 15，15 - 9 = 6：四段都要算进去
        (Uuid(0x0000_0001_0000_0002_0000_0004_0000_0008), "entity/player/wide/steve", wide),
        // 0xffffffff = -1，floorMod(-1, 18) = 17；当成无符号是 4294967295 % 18 = 3
        (Uuid(0xffff_ffff_0000_0000_0000_0000_0000_0000), "entity/player/wide/zuri", wide),
        // 12345678 ^ 9abc4def = 88881b97；^ 81234567 = 09ab5ef0；^ 89abcdef = 8000931f
        // = -2147483648 + 37663；-2147483648 = -119304647 * 18 - 2，37663 = 2092 * 18 + 7；-2 + 7 = 5
        (Uuid(0x1234_5678_9abc_4def_8123_4567_89ab_cdef), "entity/player/slim/noor", slim),
        // 11112222 ^ 33334444 = 22226666；^ 85556666 = a7770000；^ 77778888 = d0008888
        // = 3489695880 - 4294967296 = -805271416 = -44737301 * 18 + 2
        (ALEX, ALEX_DEFAULT, slim),
    ];
    let dir = TempDir::new();
    let mut skins = dir.skins();
    for (id, name, model) in cases {
        let nobody = GameProfile { id, name: "Nobody".into(), properties: Vec::new() };
        for require_secure in [false, true] {
            let s = skins.get(&nobody, None, require_secure);
            assert!(s.body.is_none() && s.cape.is_none() && s.elytra.is_none(), "{id}：应该没有自己的贴图");
            assert_eq!((s.fallback.as_str(), s.model), (name, model), "{id}");
        }
    }
}

/// 64×32 的皮肤处理完应该是什么样，照 `SkinTextureDownloader.processLegacySkin`。
fn upgraded(old: &Image, hat_is_solid: bool) -> Image {
    // 下半张先是全透明，上半张照抄
    let mut colors = vec![[0u8; 4]; 64 * 64];
    let at = |x: u32, y: u32| (y * 64 + x) as usize;
    for y in 0..32 {
        for x in 0..64 {
            colors[at(x, y)] = pixel(old, x, y);
        }
    }
    // copyRect(x, y, dx, dy, w, h, true, false) 抄到 (x + dx, y + dy)，左右翻转。这里写的是加好以后的位置
    for ([x, y], [to_x, to_y], h) in [
        // 右腿 → 左腿：顶、底、外侧、正面、内侧、背面
        ([4, 16], [20, 48], 4),
        ([8, 16], [24, 48], 4),
        ([0, 20], [24, 52], 12),
        ([4, 20], [20, 52], 12),
        ([8, 20], [16, 52], 12),
        ([12, 20], [28, 52], 12),
        // 右臂 → 左臂
        ([44, 16], [36, 48], 4),
        ([48, 16], [40, 48], 4),
        ([40, 20], [40, 52], 12),
        ([44, 20], [36, 52], 12),
        ([48, 20], [32, 52], 12),
        ([52, 20], [44, 52], 12),
    ] {
        for j in 0..h {
            for i in 0..4 {
                colors[at(to_x + 3 - i, to_y + j)] = pixel(old, x + i, y + j);
            }
        }
    }
    for y in 0..64 {
        for x in 0..64 {
            let head = x < 32 && y < 16;
            let body_and_right = (16..32).contains(&y);
            let left = (16..48).contains(&x) && y >= 48;
            if head || body_and_right || left {
                colors[at(x, y)][3] = 255;
            } else if hat_is_solid && x >= 32 && y < 16 {
                // doNotchTransparencyHack：帽子那块（32..64, 0..32）全不透明就是没画帽子，去掉；下半块随后又变回不透明
                colors[at(x, y)][3] = 0;
            }
        }
    }
    Image { width: 64, height: 64, pixels: colors.concat() }
}

/// player-skin / 取得皮肤 / 旧格式
#[test]
fn legacy_skin_is_upgraded() {
    // 头、躯干、右臂、右腿的内层各挖一个洞，腿和臂的洞会跟着镜像过去
    let holes = [[3, 3], [21, 21], [45, 22], [5, 23]];
    let solid_hat = image(64, 32, |x, y| {
        let [r, g, b, _] = plain(x, y);
        // 躯干以右的内层在帽子判断的范围里（x ≥ 32），那里的洞放到另一张
        [r, g, b, if holes.contains(&[x, y]) && x < 32 { 0 } else { 255 }]
    });
    let real_hat = image(64, 32, |x, y| {
        let [r, g, b, _] = plain(x, y);
        [r, g, b, if holes.contains(&[x, y]) || [x, y] == [40, 9] { 0 } else { 255 }]
    });
    for (old, hat_is_solid, case) in [(solid_hat, true, "帽子整块不透明"), (real_hat, false, "帽子有透明的")] {
        let (_fake, server, alex) = alex_with(Some(encode(&old)), None);
        let dir = TempDir::new();
        let s = finish(&mut dir.skins(), &alex, &server, false);
        assert_same(&s.body, &upgraded(&old, hat_is_solid), case);

        // 单独再看规格里的两句：左边是右边的镜像，内层没有透明的
        let body = s.body.unwrap();
        for y in 0..12 {
            for x in 0..4 {
                let rgb = |x, y| pixel(&body, x, y)[..3].to_vec();
                assert_eq!(rgb(20 + x, 52 + y), rgb(7 - x, 20 + y), "{case}：左腿正面 ({x}, {y})");
                assert_eq!(rgb(36 + x, 52 + y), rgb(47 - x, 20 + y), "{case}：左臂正面 ({x}, {y})");
            }
        }
        for ([x0, y0], [x1, y1]) in [([0, 0], [32, 16]), ([0, 16], [64, 32]), ([16, 48], [48, 64])] {
            for y in y0..y1 {
                for x in x0..x1 {
                    assert_eq!(pixel(&body, x, y)[3], 255, "{case}：内层 ({x}, {y}) 是透明的");
                }
            }
        }
    }
}

/// player-skin / 取得皮肤 / 坏贴图
#[test]
fn bad_textures_fall_back_to_default() {
    /// design.md D2：最多 2 MB。
    const LIMIT: usize = 2 << 20;
    let good = encode(&image(64, 64, plain));
    // PNG 后面垫些字节，图本身还是好的
    let padded = |size: usize| {
        let mut v = good.clone();
        v.resize(size, 0);
        v
    };
    let sized = |w, h| encode(&image(w, h, plain));

    let (_fake, server, alex_good) = alex_with(Some(padded(good.len() + 1000)), None);
    let dir = TempDir::new();
    let s = finish(&mut dir.skins(), &alex_good, &server, false);
    assert!(s.body.is_some(), "对照：垫了字节、没超过上限的能用");

    let mut broken = good.clone();
    broken.truncate(good.len() / 2);
    let skins = [
        ("空文件", Vec::new()),
        ("不是 PNG", b"<html>not a png</html>".to_vec()),
        ("PNG 断了一半", broken),
        ("32×32", sized(32, 32)),
        ("64×48", sized(64, 48)),
        ("128×128", sized(128, 128)),
        ("超过大小上限", padded(LIMIT + 1)),
    ];
    let capes = [("披风不是 PNG", b"not a png".to_vec()), ("披风 64×64", sized(64, 64))];
    let skins = skins.into_iter().map(|(case, b)| (case, Some(b), None));
    let capes = capes.into_iter().map(|(case, b)| (case, None, Some(b)));
    for (case, skin, cape) in skins.chain(capes) {
        let (fake, server, alex) = alex_with(skin, cape);
        let dir = TempDir::new();
        let s = finish(&mut dir.skins(), &alex, &server, false);
        assert_eq!(downloads(&fake), 1, "对照，{case}：真的下载过");
        assert_alex_default(&s, case);
        assert_eq!(dir.files(), Vec::<PathBuf>::new(), "{case}：坏的留在缓存里了");
    }

    // 照 registerTextures 的 allOf：有一张坏的，整套都用默认的，好的皮肤也不用
    let (_fake, server, alex) = alex_with(Some(good.clone()), Some(b"not a png".to_vec()));
    let s = finish(&mut TempDir::new().skins(), &alex, &server, false);
    assert_alex_default(&s, "皮肤好、披风坏");
}

/// player-skin / 取得皮肤 / 坏贴图（缓存里的文件坏了）
#[test]
fn broken_cache_file_is_removed() {
    let (fake, server, alex) = alex_with(Some(encode(&image(64, 64, plain))), None);
    let dir = TempDir::new();
    assert!(finish(&mut dir.skins(), &alex, &server, false).body.is_some(), "对照：先下载好");
    let files = dir.files();
    assert_eq!(files.len(), 1, "缓存里就这一张：{files:?}");

    std::fs::write(&files[0], b"broken").unwrap();
    // 重新下载也不行，这样坏文件不会被好的盖掉
    fake.set_answer(Answer::Raw(b"HTTP/1.1 404 X\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()));
    assert_alex_default(&finish(&mut dir.skins(), &alex, &server, false), "缓存坏了又下不到");
    assert_eq!(dir.files(), Vec::<PathBuf>::new(), "坏的留在缓存里了");
}

/// player-skin / 取得皮肤 / 坏贴图（域名不在白名单里）
#[test]
fn forbidden_domain_is_never_requested() {
    let (fake, server, allowed) = alex_with(Some(encode(&image(64, 64, plain))), None);
    let url = textures(&allowed)["SKIN"]["url"].as_str().unwrap().to_owned();
    // 白名单里只有 127.0.0.1。localhost 连得到同一个服务器，真发了请求就会被记下
    let forbidden = url.replace("127.0.0.1", "localhost");
    assert_ne!(forbidden, url, "对照：域名换掉了");

    let dir = TempDir::new();
    let s = finish(&mut dir.skins(), &alex(json!({ "SKIN": { "url": forbidden } })), &server, false);
    assert_alex_default(&s, "域名不在白名单里");
    assert_eq!(downloads(&fake), 0, "域名不对的不该发请求：{:?}", fake.requests());
    assert_eq!(dir.files(), Vec::<PathBuf>::new());

    let s = finish(&mut dir.skins(), &alex(json!({ "SKIN": { "url": url } })), &server, false);
    assert!(s.body.is_some(), "对照：同一张图，域名对的能用");
    assert_eq!(downloads(&fake), 1, "对照：发了请求会被记下");
}

/// player-skin / 取得皮肤 / 签名
#[test]
fn others_need_a_valid_signature() {
    let body = image(64, 64, plain);
    let (_fake, server, signed) = alex_with(Some(encode(&body)), None);
    let property = signed.properties[0].clone();
    let with_signature =
        |signature| GameProfile { properties: vec![Property { signature, ..property.clone() }], ..signed.clone() };
    // 改一位再编回 Base64，长度和格式都还对
    let mut bytes = STANDARD.decode(property.signature.as_ref().expect("查角色时带签名")).unwrap();
    bytes[100] ^= 1;
    let invalid = with_signature(Some(STANDARD.encode(bytes)));
    let unsigned = with_signature(None);

    // 每次用新的 Skins 和缓存目录，互不影响
    let get = |p: &GameProfile, require_secure| finish(&mut TempDir::new().skins(), p, &server, require_secure);

    assert_same(&get(&signed, true).body, &body, "对照：别人的，签名有效");
    assert_alex_default(&get(&invalid, true), "别人的，签名无效");
    assert_alex_default(&get(&unsigned, true), "别人的，没有签名");
    assert_same(&get(&unsigned, false).body, &body, "自己的，没有签名");

    // 同一个 Skins 里，同一份属性先来无效签名、再来有效签名：前一份的结果不能挡住后一份
    let dir = TempDir::new();
    let mut skins = dir.skins();
    assert_alex_default(&finish(&mut skins, &invalid, &server, true), "先来的，签名无效");
    assert_same(&finish(&mut skins, &signed, &server, true).body, &body, "后来的，签名有效");
}
