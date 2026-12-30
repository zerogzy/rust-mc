//! 场景测试：枪由服务端结算（openspec 变更 pointblank-mod，`specs/pointblank/spec.md`；前身是 game-mods 的 `game-authority`）。
//! 客户端一帧里开枪、联机的在 `crates/client/src/scenario_pointblank.rs`。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。

use crate::testkit::{FEET, Rig, own};
use game::access::EditWorld;
use game::{Action, PlayerAct};
use glam::{DVec3, IVec3};
use modapi::{Slot, Stack};
use pointblank::act::{BACK, BELT};
use pointblank::bench;
use pointblank::data::{data, full, named};
use pointblank::net::{Ask, Tell};
use pointblank::stack;
use sim::mob::Kind;
use sim::player::{GameMode, Keys};
use world::{AIR, BlockId, STONE};

fn some(name: &str, n: u8) -> Slot {
    own(name).map(|s| Stack { count: n, ..s })
}

/// 生存玩家站在平地上，手里拿着装了 n 发的枪。
fn armed(name: &str, n: u32) -> Rig {
    let mut r = Rig::new(GameMode::Survival);
    let mut s = own(name).unwrap();
    stack::change(&mut s, |b| b.load(n));
    r.g.inv.items[0] = Some(s);
    r
}

fn loaded(r: &Rig) -> u32 {
    stack::build(&r.g.inv.items[0].clone().expect("手里应有枪")).loaded()
}

fn count(r: &Rig, name: &str) -> u32 {
    let id = own(name).unwrap().id;
    r.g.inv.items.iter().flatten().filter(|s| s.id == id).map(|s| s.count as u32).sum()
}

fn eye(r: &Rig) -> DVec3 {
    r.g.player.pos + DVec3::Y * r.g.player.eye_height_target() as f64
}

fn shot(eye: DVec3, muzzle: DVec3, dirs: Vec<DVec3>, seen: f64) -> Ask {
    Ask::Fire { off: false, aiming: true, eye: eye.into(), muzzle: muzzle.into(), dirs: dirs.into_iter().map(Into::into).collect(), target: None, seen }
}

/// 从眼睛朝 `to` 打一次，一共 `n` 发。
fn fire(r: &mut Rig, to: DVec3, n: usize, muzzle: DVec3) -> Vec<Tell> {
    let eye = eye(r);
    r.send(shot(eye, muzzle, vec![(to - eye).normalize(); n], 0.0))
}

fn bang(t: &Tell) -> bool {
    matches!(t, Tell::Sound { name, .. } if name.starts_with("pointblank:") && !name.contains("hit"))
}

const COW: DVec3 = DVec3::new(0.5, 64.0, 8.5);

fn cow(r: &mut Rig) -> f32 {
    r.g.mobs.spawn(Kind::Cow, COW, false, false);
    r.g.mobs.list[0].health
}

// pointblank / 枪械是可选的模组 / 默认不装（装上的在 `src/client/look.rs` 的 `everything_has_a_model`）
#[test]
fn off_by_default() {
    assert!(modlist::optional("pointblank"));
    assert!(modlist::selected(None).unwrap().iter().all(|m| m.id != "pointblank"));
    // 注册表一个进程只有一份，别的测试要装上它，所以换个进程查
    const CHILD: &str = "RMC_TEST_POINTBLANK_OFF";
    if std::env::var_os(CHILD).is_some() {
        modtest::install_test_mods();
        for n in ["ak47", "pointblank:ak47", "grenade", "pointblank:grenade", "printer", "pointblank:printer"] {
            assert!(world::reg().item(n).is_none(), "不该有 {n}");
        }
        let hooks = sim::hooks::build(&[&curios::MOD], &Default::default()).unwrap();
        assert!(modapi::client::ClientContent::of(&hooks).keys().iter().all(|k| !k.name().contains("pointblank")));
        println!("{CHILD}-DONE");
        return;
    }
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["guns::off_by_default", "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, "1")
        .output()
        .expect("起不了子进程");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && text.contains(&format!("{CHILD}-DONE")), "{text}\n{}", String::from_utf8_lossy(&out.stderr));
}

// pointblank / 枪由服务端结算 / 打中动物；pointblank / 联机时开枪 / 帧里开枪（只来一次）
#[test]
fn hits_an_animal() {
    let mut r = armed("ak47", 30);
    let before = cow(&mut r);
    let muzzle = eye(&r) + DVec3::Z;
    let got = fire(&mut r, DVec3::new(0.5, 64.7, 8.5), 1, muzzle);
    assert!(r.g.mobs.list[0].health < before, "牛应掉血");
    assert_eq!(loaded(&r), 29);
    assert_eq!(got.iter().filter(|t| bang(t)).count(), 1, "应有一声枪响：{got:?}");
    let lines: Vec<_> = got.iter().filter_map(|t| if let Tell::Hit { muzzle, at, .. } = t { Some((DVec3::from(*muzzle), DVec3::from(*at))) } else { None }).collect();
    assert!(matches!(lines[..], [(from, at)] if from == muzzle && (at.z - 8.0).abs() < 1.5), "应有一条弹道，从枪口到牛身上为止：{got:?}");
    for _ in 0..3 {
        let later = r.tick();
        assert!(!later.iter().any(|t| bang(t) || matches!(t, Tell::Hit { .. })), "后面的刻里不再来一遍：{later:?}");
    }
}

// pointblank / 枪由服务端结算 / 打跑动的生物
#[test]
fn hits_where_it_was_seen() {
    let mut r = armed("ak47", 30);
    let full = cow(&mut r);
    // 每刻横着跑两格
    let at = |t: u64| DVec3::new(0.5 + 2.0 * t as f64, 64.0, 8.5);
    for t in 1..=4 {
        r.tick();
        assert_eq!(r.g.mobs.tick_count(), t, "前提：生物走了一刻");
        r.g.mobs.list[0].pos = at(t);
        r.g.past.record(&r.g.mobs);
    }
    r.g.past.set_rtt([(r.g.id, std::time::Duration::from_millis(50))].into_iter());
    let eye = eye(&r);
    let mut shoot = |seen: f64| {
        r.send(shot(eye, eye + DVec3::Z, vec![(at(2) + DVec3::Y * 0.7 - eye).normalize()], seen));
        (r.g.mobs.list[0].health, r.g.mobs.list[0].pos)
    };
    assert_eq!(shoot(0.0).0, full, "对照：没说时刻的按现在算，打空");
    let (health, pos) = shoot(2.0);
    assert!(health < full, "应打中画面上的那一只");
    assert_eq!(pos, at(4), "它留在现在的位置上");
}

// pointblank / 枪由服务端结算 / 没有弹药
#[test]
fn no_ammo() {
    let mut r = armed("ak47", 0);
    let before = cow(&mut r);
    let muzzle = eye(&r) + DVec3::Z;
    let got = fire(&mut r, DVec3::new(0.5, 64.7, 8.5), 1, muzzle);
    assert_eq!((r.g.mobs.list[0].health, loaded(&r)), (before, 0));
    assert!(got.is_empty(), "{got:?}");
}

// pointblank / 枪由服务端结算 / 装弹不能凭空来
#[test]
fn loads_only_what_it_has() {
    let mut r = armed("ak47", 5);
    r.g.inv.items[9] = some("ammo762", 3);
    r.send(Ask::Load { off: false, count: 30 });
    assert_eq!((loaded(&r), count(&r, "ammo762")), (8, 0));
    // 也不会超过弹匣
    r.g.inv.items[9] = some("ammo762", 64);
    let full = stack::build(&r.g.inv.items[0].clone().unwrap()).capacity();
    r.send(Ask::Load { off: false, count: 1000 });
    assert_eq!((loaded(&r), count(&r, "ammo762")), (full, 64 - (full - 8)));
}

// pointblank / 枪由服务端结算 / 不合理的开火被拒绝
#[test]
fn refuses_impossible_shots() {
    let mut r = armed("ak47", 30);
    let (at, near) = (DVec3::new(0.5, 65.0, 20.5), eye(&r) + DVec3::Z);
    let far = eye(&r) + DVec3::Z * 4.5;
    for (n, muzzle, why) in [(2, near, "一次只能打一发"), (0, near, "一发也没有"), (1, far, "枪口太远")] {
        let got = fire(&mut r, at, n, muzzle);
        assert!(loaded(&r) == 30 && got.is_empty(), "{why}：{got:?}");
    }
    let away = eye(&r) + DVec3::X * 6.0;
    let got = r.send(shot(away, away, vec![DVec3::Z], 0.0));
    assert!(loaded(&r) == 30 && got.is_empty(), "眼睛不在玩家身上：{got:?}");
    let here = eye(&r);
    let got = r.send(shot(here, near, vec![DVec3::Z * 3.0], 0.0));
    assert!(loaded(&r) == 30 && got.is_empty(), "方向不是单位长度：{got:?}");
    fire(&mut r, at, 1, near);
    assert_eq!(loaded(&r), 29, "对照：合理的打得出去");
}

// pointblank / 枪由服务端结算 / 火箭自己飞
#[test]
fn rockets_fly_by_themselves() {
    let mut r = armed("smaw", 1);
    let wall = world::id_of("oak_planks").expect("应有木板");
    let cells: Vec<_> = (-3..=3).flat_map(|x| (64..69).map(move |y| ([x, y, 24], wall))).collect();
    r.w.apply(&cells);
    let muzzle = eye(&r) + DVec3::Z;
    let got = fire(&mut r, DVec3::new(0.5, 66.0, 24.0), 1, muzzle);
    assert_eq!(loaded(&r), 0);
    assert!(got.iter().any(|t| matches!(t, Tell::Launch(_))), "{got:?}");
    let (mut z, mut flew, mut boom, mut gone) = (muzzle.z, 0, false, false);
    for _ in 0..60 {
        let t = r.tick();
        boom |= t.iter().any(|t| matches!(t, Tell::Rumble { .. }));
        let list = t.iter().find_map(|t| if let Tell::Flying(l) = t { Some(l) } else { None }).expect("每刻说一遍飞着哪些");
        let Some(m) = list.first() else {
            gone = true;
            break;
        };
        assert!(m.pos[1][2] > z, "应一直往前飞");
        (z, flew) = (m.pos[1][2], flew + 1);
    }
    assert!(flew > 1 && boom && gone, "飞了 {flew} 刻，炸了 {boom}，没了 {gone}");
    assert!(r.tick().iter().all(|t| !matches!(t, Tell::Flying(_))), "没有了就不再说");
    assert!(cells.iter().any(|(p, _)| r.w.0[p] == AIR), "墙应炸掉一块");
}

// pointblank / 枪由服务端结算：扔手雷扣一个，长枪不进副手（瞄着不能疾跑在客户端那边测）
#[test]
fn grenades_and_the_off_hand() {
    let mut r = armed("ak47", 30);
    r.g.inv.items[1] = some("grenade", 2);
    let throw = Ask::Throw { eye: eye(&r).into(), dir: DVec3::Z.into() };
    assert!(r.send(throw.clone()).is_empty(), "手里不是手雷");
    r.g.inv.selected = 1;
    let got = r.send(throw);
    assert_eq!((got.iter().filter(|t| matches!(t, Tell::Launch(_))).count(), count(&r, "grenade")), (1, 1));

    r.g.inv.selected = 0;
    r.act(Action::PlayerAction { action: PlayerAct::SwapItemWithOffhand, pos: IVec3::ZERO, direction: IVec3::ZERO });
    r.tick();
    assert!(r.g.inv.offhand.is_none() && count(&r, "ak47") == 1, "长枪退回背包");
    // 对照：手枪可以
    r.g.inv.items[r.g.inv.selected] = own("glock17");
    r.act(Action::PlayerAction { action: PlayerAct::SwapItemWithOffhand, pos: IVec3::ZERO, direction: IVec3::ZERO });
    r.tick();
    assert_eq!(r.g.inv.offhand.map(|s| s.id), own("glock17").map(|s| s.id));
}

// pointblank / 背上和腰上的枪：长枪放背上，手枪放腰上，对调；长枪放不进腰带
#[test]
fn holsters_on_back_and_belt() {
    let mut r = armed("ak47", 7);
    let gun = r.g.inv.items[0].clone();
    let at = |r: &Rig, k: &str| r.g.inv.extra.slots[r.g.inv.extra.table().index(k).expect("应有这一格")].clone();
    r.send(Ask::Holster { back: false });
    assert_eq!((r.g.inv.items[0].clone(), at(&r, BELT)), (gun.clone(), None), "长枪放不进腰带");
    r.send(Ask::Holster { back: true });
    assert_eq!((r.g.inv.items[0].clone(), at(&r, BACK)), (None, gun.clone()));
    r.g.inv.items[0] = own("glock17");
    r.send(Ask::Holster { back: false });
    assert_eq!((r.g.inv.items[0].clone(), at(&r, BELT)), (None, own("glock17")));
    r.send(Ask::Holster { back: true });
    assert_eq!((r.g.inv.items[0].clone(), at(&r, BACK)), (gun, None), "拔出来，子弹还在");
}

fn parts(r: &Rig) -> Vec<BlockId> {
    stack::build(&r.g.inv.selected_stack().unwrap()).parts.iter().map(|p| p.id).collect()
}

// pointblank / 改枪和武器打印机 / 装一个配不上的配件
#[test]
fn parts_that_do_not_fit() {
    let mut r = armed("ak47", 0);
    let host = stack::build(&r.g.inv.selected_stack().unwrap());
    let all: Vec<BlockId> = data().defs.iter().filter(|d| d.part.is_some()).map(|d| d.id).collect();
    let good = *all.iter().find(|&&id| bench::takes(&host, id)).expect("前提：有装得上的");
    let bad = *all.iter().find(|&&id| !bench::takes(&host, id)).expect("前提：有装不上的");
    let was = parts(&r);
    let put = || Ask::Part { path: "/".into(), at: None, shift: false };
    let quick = || Ask::PartQuick { from: 20, path: "/".into() };
    for id in [bad, STONE] {
        r.g.inv.carried = Some(Stack::new(id, 1));
        r.send(put());
        assert_eq!((parts(&r), r.g.inv.carried.clone()), (was.clone(), Some(Stack::new(id, 1))), "枪和手上都不变");
        r.g.inv.items[20] = r.g.inv.carried.take();
        r.send(quick());
        assert_eq!((parts(&r), r.g.inv.items[20].clone()), (was.clone(), Some(Stack::new(id, 1))));
    }
    // 装得上的：手上少一个，再点一下拆回手上；Shift 直接进出背包
    r.g.inv.items[20] = None;
    r.g.inv.carried = Some(Stack::new(good, 1));
    r.send(put());
    assert_eq!((parts(&r).contains(&good), r.g.inv.carried.clone()), (true, None));
    let at = bench::category(good).map(String::from);
    r.send(Ask::Part { path: "/".into(), at: at.clone(), shift: false });
    assert_eq!((parts(&r), r.g.inv.carried.clone().map(|s| (s.id, s.count))), (was.clone(), Some((good, 1))));
    r.g.inv.items[20] = r.g.inv.carried.take();
    r.send(quick());
    assert_eq!((parts(&r).contains(&good), r.g.inv.items[20].clone()), (true, None));
    r.send(Ask::Part { path: "/".into(), at, shift: true });
    let bag = r.g.inv.items.iter().flatten().filter(|s| s.id == good).count();
    assert_eq!((parts(&r), r.g.inv.carried, bag), (was, None, 1));
}

/// 右键打印机。
fn open(r: &mut Rig, at: IVec3) {
    let hit = sim::collide::BlockHit { pos: at, normal: -IVec3::Z, point: at.as_dvec3() + DVec3::new(0.5, 0.5, 0.0), inside: false };
    r.act(Action::UseItemOn { hit });
    let got = r.tick();
    assert!(got.contains(&Tell::Open(at.to_array())), "{got:?}");
}

// pointblank / 改枪和武器打印机 / 材料不够不能打印；没打开就打印的不办
#[test]
fn prints_only_with_materials() {
    let mut r = Rig::new(GameMode::Survival);
    let at = IVec3::new(2, 64, 0);
    let recipe = data().prints.iter().position(|p| p.need.iter().all(|n| !n.0.starts_with('#') && n.1 <= 64)).expect("前提：有直接写材料名的配方");
    let p = &data().prints[recipe];
    for (i, (name, n)) in p.need.iter().enumerate() {
        let s = Stack::named(name, *n as u8).or_else(|| Stack::named(&full(name), *n as u8));
        r.g.inv.items[i] = Some(s.unwrap_or_else(|| panic!("应有材料 {name}")));
    }
    let bag = r.g.inv.items.clone();
    let made = |r: &Rig| r.g.inv.items.iter().flatten().filter(|s| s.id == p.id).map(|s| s.count as u32).sum::<u32>();
    let ask = || Ask::Print { pos: at.to_array(), recipe: recipe as u32 };
    // 那里没有打印机
    r.send(ask());
    assert_eq!(r.g.inv.items, bag);
    r.w.apply(&[(at.to_array(), world::reg().default_of("pointblank:printer").expect("应有打印机"))]);
    assert_ne!(r.block(at), AIR);
    // 没打开
    r.send(ask());
    assert_eq!(r.g.inv.items, bag, "没打开打印机");
    open(&mut r, at);
    // 少一个
    sim::item::take(&mut r.g.inv.items[0], 1);
    let short = r.g.inv.items.clone();
    r.send(ask());
    assert_eq!(r.g.inv.items, short, "材料不够：什么都不变");
    r.g.inv.items = bag.clone();
    // 够不着
    r.g.player.pos.x += 100.0;
    r.send(ask());
    assert_eq!(r.g.inv.items, bag);
    r.g.player.pos = FEET;
    // 打开过又关了
    r.send(Ask::Closed);
    r.send(ask());
    assert_eq!(r.g.inv.items, bag, "界面关了");
    open(&mut r, at);
    r.send(ask());
    assert_eq!((made(&r), r.g.inv.items.iter().flatten().count()), (p.count, 1), "材料用光，只剩成品");
}

// pointblank / 改枪和武器打印机：右键打印机打开它的界面，手里拿着东西也一样
#[test]
fn printer_opens() {
    let mut r = Rig::new(GameMode::Survival);
    let at = IVec3::new(0, 64, 2);
    r.w.apply(&[(at.to_array(), world::reg().default_of("pointblank:printer").expect("应有打印机"))]);
    open(&mut r, at);
}

// pointblank / 联机时开枪：每一种动作写成包再读出来都一样；读不懂的读不出来
#[test]
fn asks_survive_the_wire() {
    let r = Rig::new(GameMode::Survival);
    let v = [0.1, -2.5, 3e9];
    let all = [
        Ask::Fire { off: true, aiming: false, eye: v, muzzle: [1.0, 2.0, 3.0], dirs: vec![v, [0.0, 1.0, 0.0]], target: Some(7), seen: 12.375 },
        Ask::Load { off: true, count: 30 },
        Ask::NextMode,
        Ask::NextScope,
        Ask::Throw { eye: v, dir: v },
        Ask::Holster { back: true },
        Ask::Part { path: "//m16a3kit".into(), at: Some("scope".into()), shift: true },
        Ask::PartQuick { from: 35, path: "/".into() },
        Ask::Click { slot: 4, right: true, swap: Some(2) },
        Ask::Print { pos: [1, -60, 3], recipe: 9 },
        Ask::Closed,
    ];
    let kinds = r.hooks.payload_types();
    let t = kinds.iter().find(|t| t.name.as_str() == "pointblank:ask").expect("登记过");
    for a in all {
        let bytes = (t.encode)(&a).unwrap_or_else(|e| panic!("{a:?} 写不成包：{e}"));
        let back = (t.decode)(&bytes).unwrap_or_else(|e| panic!("{a:?} 读不出来：{e}"));
        assert_eq!(back.downcast_ref::<Ask>(), Some(&a));
        for n in 0..bytes.len() {
            assert!((t.decode)(&bytes[..n]).is_err(), "{a:?} 只有前 {n} 个字节，不该读得出来");
        }
    }
    let raw = |s: &str| [&[s.len() as u8][..], s.as_bytes()].concat();
    assert!((t.decode)(&raw(r#""NextMode""#)).is_ok(), "前提：写对的读得出来");
    // 不是有限数的 JSON 里写不出来
    for s in ["", "7", r#""Shoot""#, r#"{"Load":{"off":false,"count":-1}}"#, r#"{"Throw":{"eye":[NaN,0,0],"dir":[0,0,1]}}"#, r#"{"Throw":{"eye":[0,0],"dir":[0,0,1]}}"#] {
        assert!((t.decode)(&raw(s)).is_err(), "{s}");
    }
    assert!((t.encode)(&Ask::Test("ak47".into())).is_err(), "截图自测的编不进网络包");
}

/// 起了名字的 M16A1：握把下面套着提把，提把上一只瞄具，装了 17 发。
fn rifle() -> Stack {
    let mut s = own("m16a1").unwrap();
    let part = |n: &str| (*stack::fresh(named(n).unwrap_or_else(|| panic!("前提：应有配件 {n}")).id)).clone();
    stack::change(&mut s, |b| {
        let mut kit = part("m16a3kit");
        kit.parts.push(part("acog"));
        b.parts.push(kit);
        b.load(17);
        b.settle();
    });
    Stack { title: sim::item::Name::new("老伙计"), ..s }
}

// pointblank / 枪的样子跟着物品走 / 存下再读
#[test]
fn builds_survive_text_and_the_wire() {
    let _r = Rig::new(GameMode::Survival);
    let s = rifle();
    let b = stack::build(&s);
    let paths: Vec<String> = b.walk().into_iter().map(|(path, _)| path).collect();
    for want in ["//m16a3kit", "//m16a3kit/acog"] {
        assert!(paths.iter().any(|p| p == want), "没有配件 {want}：{paths:?}");
    }
    assert_eq!((b.loaded(), b.scope.as_str()), (17, "//m16a3kit/acog"));
    let text = stack::write(&b);
    assert_eq!(stack::read(&text).as_ref(), Some(&*b), "{text}");

    let lv = sim::level::Level::new(1);
    let i = server::stack::write(&s, &lv);
    assert_eq!(server::stack::read(&i).expect("读得出来").stack, Some(s));
    // 每一把枪装上子弹
    let mut guns = 0;
    for d in data().defs.iter().filter(|d| d.gun.is_some()) {
        let mut s = Stack::new(d.id, 1);
        stack::change(&mut s, |b| b.load(1));
        guns += !s.comps.is_empty() as u32;
        assert_eq!(server::stack::read(&server::stack::write(&s, &lv)).expect("读得出来").stack, Some(s), "{}", d.name);
    }
    assert!(guns > 10, "前提：有枪装上了子弹");

    // 写坏的读不出来；最后一个套得很深：不能把栈用完
    assert!(stack::read("m16a1{m16a3kit{|||}|||}").is_some(), "前提：写对的读得出来");
    for t in ["", "m16a1", "m16a1{", "m16a1{|:x||}", "no_such_gun{|||}", "m16a1{".repeat(20_000).as_str()] {
        assert!(stack::read(t).is_none(), "{t:.30}");
    }
    // 不认识的配件扔掉，枪还在；写着别的枪的当刚做出来的
    assert_eq!(stack::read("m16a1{no_such_part{|||}|||}"), stack::read("m16a1{|||}"));
    let wrong = sim::components::load(r#"{"minecraft:custom_data":{"pointblank_build":"ak47{||:9||}"}}"#);
    assert!(!wrong.is_empty(), "前提：登记得上");
    let s = Stack { comps: wrong, ..own("m16a1").unwrap() };
    assert_eq!(stack::build(&s), stack::fresh(s.id));
}
