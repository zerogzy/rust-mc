//! 场景测试：邮件、门垫、电脑，别人看得到什么（openspec 变更 refurbished-furniture-mod，`specs/refurbished-furniture/spec.md`）。

use crate::net::{Ask, Page, Tell};
use crate::testkit::{FEET, Rig, TOP, short, st};
use game::Someone;
use glam::{DVec3, IVec3};
use refurbished_furniture::home::{Home, House};
use refurbished_furniture::{bench, power};
use sim::commands::Me;
use sim::hooks::PayloadTarget;
use sim::player::{GameMode, Player};

/// 再来一个人，站在甲旁边。
fn join(r: &mut Rig, name: &str) -> u32 {
    let mut s = Someone::new(Me::new(name, 2), GameMode::Survival);
    s.player = Player::new(FEET + DVec3::X, GameMode::Survival);
    (s.player.on_ground, s.spawned) = (true, true);
    r.g.join(s)
}

// refurbished-furniture / 邮件：寄出去、竖小旗、拆开
#[test]
fn mail() {
    let mut r = Rig::new();
    let (from, to) = (r.put("post_box", [0, 64, 0]), r.put("oak_mail_box", [9, 64, 0]));
    r.fill(from, 2, "diamond", 3);
    r.edit(|e| bench::send(e, from, to, "甲", " 收好 ")).unwrap();
    r.run(2);
    let s = r.entity(to).items[0].clone().unwrap();
    assert!(r.is(to, "enabled", "true"));
    let p = bench::unwrap(&s).expect("是包裹");
    assert_eq!((p.from.as_str(), p.note.as_str()), ("甲", "收好"));
    r.sweep();
    r.edit(|e| bench::open_package(e, DVec3::new(0.5, 64.0, -5.0), &s));
    r.tick();
    assert_eq!(r.loose("diamond"), 3);
}

/// 重制版家具 / 邮件 / 包裹里的套箱和寄件信息随包到达。
#[test]
fn 包裹的内容走网络组件() {
    use modapi::{NetworkStack, SavedStacks};
    use refurbished_furniture::home::Parcel;
    use serde_json::{Value, json};
    use sim::{components, item::Name};

    server::world::save::install_codecs(crate::testkit::install());
    let 盒子 = st("shulker_box", 1).unwrap().with_contents(vec![st("diamond", 3)]);
    let 箱子 = st("crate", 1).unwrap().with_contents(vec![None, Some(盒子)]).with_title(Name::new("礼物箱"));
    let 包裹 = bench::wrap(&Parcel { from: "甲".into(), note: "请收好".into(), items: SavedStacks(vec![箱子.clone()]) }).expect("包裹打包成功");

    let 包 = server::stack::write(&包裹);
    assert!(包.components.iter().any(|(名, _)| 名.as_str() == "rust_mc:inside"), "包裹内容须进入网络组件");
    let 字节 = serde_json::to_vec(&NetworkStack(包裹)).unwrap();
    let NetworkStack(收到) = serde_json::from_slice(&字节).unwrap();
    assert_eq!(收到.contents(), &[Some(箱子.clone())], "套箱、空格和箱名应随包到达");
    let 拆开 = bench::unwrap(&收到).expect("收到的包裹能拆开");
    assert_eq!(拆开.items.0, [箱子]);

    let 自定义数据 = components::patch(收到.comps())["minecraft:custom_data"].as_ref().unwrap().as_compound().unwrap();
    assert_eq!(自定义数据.len(), 1, "自定义数据只应有寄件信息");
    let mut 寄件信息: Value = serde_json::from_str(自定义数据["refurbished_furniture:package"].as_str().unwrap()).unwrap();
    let 旧内容 = 寄件信息.as_object_mut().unwrap().remove("items");
    assert!(旧内容.is_none_or(|内容| 内容.as_array().is_some_and(Vec::is_empty)), "自定义数据不应嵌入存档物品");
    assert_eq!(寄件信息, json!({"from": "甲", "note": "请收好"}), "寄件人与附言保留，且无存档内容表或引用");
}

// refurbished-furniture / 邮件 / 寄到；地址不对；邮箱满了告诉寄的人为什么
#[test]
fn mail_from_the_screen() {
    let mut r = Rig::new();
    let (from, to) = (r.put("post_box", [0, 64, 0]), r.put("oak_mail_box", [9, 64, 0]));
    let yi = join(&mut r, "乙");
    r.g.set_me(Me::new("甲", 1));
    r.go(to);
    r.send(Ask::Name { pos: to.to_array(), name: " 乙的家 ".into() });
    r.go(from);
    assert_eq!(r.send(Ask::Boxes(from.to_array())), [Tell::Boxes(vec![(to.to_array(), "乙的家".into())])]);
    r.fill(from, 0, "apple", 3);
    let mail = |to: IVec3| Ask::Mail { pos: from.to_array(), to: to.to_array(), note: "给你".into() };
    assert_eq!(r.send(mail(IVec3::new(9, 64, 9))), [], "没有这个邮箱");
    assert_eq!(r.slot(from, 0), Some(("apple", 3)), "东西还在");

    r.entity(to).items = vec![st("stone", 1); 9];
    r.edit(|e| e.home(to).queue = vec![Default::default(); 32]);
    assert_eq!(r.send(mail(to)), [Tell::Mailed(Err("mail_box_limit".into()))]);
    assert_eq!(r.slot(from, 0), Some(("apple", 3)), "东西还在");
    // 乙寄的结果只给乙
    let pos = r.g.player.pos;
    r.g.as_player(yi, |g| g.player.pos = pos).unwrap();
    r.remote(yi, "乙", mail(to));
    r.g.as_player(yi, |_| ()).unwrap();
    let got = r.tells();
    assert!(got.iter().all(|t| matches!(&t.0, PayloadTarget::Sender) || t.0 == PayloadTarget::Player("乙".into())), "{got:?}");

    r.entity(to).items = vec![None; 9];
    r.edit(|e| e.home(to).queue.clear());
    assert_eq!(r.send(mail(to)), [Tell::Mailed(Ok(()))]);
    r.run(2);
    assert_eq!(r.slot(from, 0), None);
    let p = bench::unwrap(&r.entity(to).items[0].clone().unwrap()).expect("是包裹");
    assert_eq!(p.items.0, [st("apple", 3).unwrap()]);
}

// refurbished-furniture / 画门垫 / 画完再搬；画小了、没有的颜色不收
#[test]
fn drawing_a_mat() {
    let mut r = Rig::new();
    let p = IVec3::new(0, 64, 0);
    let place = |r: &mut Rig, p: IVec3, s| {
        r.click(p - IVec3::Y, TOP, s, false);
        r.tick()
    };
    let opened = |t: &[Tell]| t.contains(&Tell::Open { page: Page::Mat, pos: p.to_array() });
    assert!(opened(&place(&mut r, p, st("door_mat", 1))), "新门垫打开画板");
    r.go(p);
    let mut image = vec![0; 140];
    (image[3], image[77]) = (5, 15);
    for bad in [vec![1; 139], vec![16; 140]] {
        r.send(Ask::Paint { pos: p.to_array(), image: bad });
        assert!(r.home(p).image.is_empty());
    }
    r.send(Ask::Paint { pos: p.to_array(), image: image.clone() });
    assert_eq!(r.home(p).image, image);
    r.send(Ask::Paint { pos: p.to_array(), image: vec![1; 140] });
    assert_eq!(r.home(p).image, image, "画好的不能再改");
    r.sweep();
    r.edit(|e| e.dig_quiet(p, None, false));
    r.tick();
    let mat = r.g.drops.list.iter().map(|d| d.stack.clone()).chain(r.g.inv.items.iter().flatten().cloned()).next().expect("掉出来了");
    assert_eq!((short(&Some(mat.clone())), bench::image_of(&mat)), (Some(("door_mat", 1)), Some(image.clone())));
    assert!(!opened(&place(&mut r, p, Some(mat))), "有画的不打开画板");
    assert_eq!(r.home(p).image, image, "还是那幅");
    r.click(p, [0.5, 0.05, 0.5], None, false);
    assert!(!opened(&r.tick()));
    // 别人拿到的那一份里也有画
    let mut seen = r.entity(p).extra.clone();
    seen.prepare_update();
    assert_eq!(seen.get::<Home>().unwrap().image, image);
}

/// 开着的发电机、电脑、接进来的开关、没接进来的开关。
fn smart_home(r: &mut Rig) -> [IVec3; 3] {
    let source = r.put("light_electricity_generator", [-2, 64, 3]);
    let pc = r.put("computer", [0, 64, 3]);
    let next = r.put("light_lightswitch", [2, 64, 3]);
    let alone = r.put("light_lightswitch", [3, 64, 2]);
    for (a, b) in [(source, pc), (pc, next)] {
        assert!(r.edit(|e| power::wire_up(e, a, b, false)));
    }
    r.fill(source, 0, "coal", 4);
    r.edit(|e| power::toggle(e, source));
    r.run(3);
    assert!(r.lit(pc), "前提：电脑通了电");
    r.go(pc);
    [pc, next, alone]
}

// refurbished-furniture / 电脑 / 开一台电器
#[test]
fn toggling_a_device() {
    let mut r = Rig::new();
    let [pc, next, _] = smart_home(&mut r);
    assert!(!r.home(next).enabled);
    r.click(pc, TOP, None, false);
    assert!(r.tick().is_empty(), "只有点屏幕那一面才开");
    let front = sim::place::vec(refurbished_furniture::home::front(r.at(pc)));
    r.click_face(pc, front, [0.5, 0.5, 0.5], None, false);
    let got = r.tick();
    assert!(got.contains(&Tell::Open { page: Page::Computer, pos: pc.to_array() }), "{got:?}");
    r.send(Ask::Toggle { pos: next.to_array(), by: Some(pc.to_array()) });
    assert!(r.home(next).enabled && r.is(next, "enabled", "true"), "方块的样子也变了");
    let mut seen = r.entity(next).extra.clone();
    seen.prepare_update();
    assert!(seen.get::<Home>().unwrap().enabled, "别人看得到");
}

// refurbished-furniture / 电脑 / 不在网里的
#[test]
fn not_in_the_net() {
    let mut r = Rig::new();
    let [pc, next, alone] = smart_home(&mut r);
    // 不经过电脑、说的不是电脑的，网里的也不办
    r.send(Ask::Toggle { pos: next.to_array(), by: None });
    r.send(Ask::Toggle { pos: next.to_array(), by: Some(next.to_array()) });
    assert!(!r.home(next).enabled);
    r.send(Ask::Toggle { pos: alone.to_array(), by: Some(pc.to_array()) });
    assert!(!r.home(alone).enabled && r.is(alone, "enabled", "false"), "没接进来的不办");
    r.send(Ask::Toggle { pos: next.to_array(), by: Some(pc.to_array()) });
    assert!(r.home(next).enabled, "对照：接在网里的照办");
}

// refurbished-furniture / 联机时看得见 / 别人的烤架；抽屉
#[test]
fn what_others_see() {
    let _r = Rig::new();
    let ty = |n: &str| sim::block_entity::of_state(crate::testkit::block(n)).expect("有方块实体").ty.clone();
    let (grill, drawer, stove) = (ty("white_grill"), ty("oak_drawer"), ty("light_stove"));
    assert!(grill.synced && !grill.hide_items, "烤架上的看得到");
    assert!(!drawer.synced, "抽屉里的不发");
    assert!(stove.synced && stove.hide_items, "炉灶只发自己的数据");
}

// net-screens / 机器面板的数跟着走 / 发电机的电量。开着面板时发全部（server 的 `sync/block_entity.rs`），这里查真的算开着、数每刻在变
#[test]
fn generator_panel_follows() {
    let mut r = Rig::new();
    let p = r.put("light_electricity_generator", [0, 64, 3]);
    r.fill(p, 0, "coal", 4);
    r.edit(|e| power::toggle(e, p));
    r.run(2);
    assert_eq!(r.entity(p).viewers, 0);
    r.click(p, TOP, None, false);
    let menu = r.g.hands_on.events.iter().find_map(|e| if let game::interact::Event::Open(m) = e { Some(*m) } else { None }).expect("打开面板");
    let state = r.edit(|e| e.get(p));
    r.g.open_menu(menu, state, &mut r.w);
    assert_eq!(r.entity(p).viewers, 1);
    let look = |r: &Rig| {
        let h = r.home(p);
        (h.energy, h.total, h.enabled, h.powered)
    };
    let mut last = look(&r);
    for i in 0..40 {
        r.tick();
        let now = look(&r);
        assert!(now != last && now.1 > 0 && now.3, "第 {i} 刻：{now:?}");
        // 网络上走一趟还是这些数
        let mut far = sim::block_entity::fresh_extra(state);
        far.load(&r.entity(p).extra.save().expect("写得出来"));
        let h = far.get::<Home>().unwrap();
        assert_eq!((h.energy, h.total, h.enabled, h.powered), now);
        last = now;
    }
}
