//! 场景测试：旗帜联机和网格里画不画（openspec 变更 vanilla-extra-banners，specs/vanilla-extra-banners/spec.md）。
//!
//! 联机的测试台是 [`Party`]：真的专用服务器，两个客户端走 QUIC，放和挖走客户端真实的按键。装模组的、换外观的都在子进程里跑。
//! 名字以 `jar_` 开头的要读本机的原版 jar，找不到就失败。

use glam::{DVec3, IVec3};
use modapi::EquipmentSlot;
use sim::item::{Slot, Stack};
use sim::level::BlockEntity;
use sim::mob::Kind;
use vanilla_extra::banner::{Banner, COLORS, Layer, layers, ominous_banner, set_layers};
use world::blocks::reg;
use world::visual::{Choice, Entry, Look, NONE, Quad, Visuals, visuals};
use world::{AIR, BlockId};

use crate::options::Act;
use crate::packswap::Looks;
use crate::scenario_player_attachments::Party;
use crate::testkit::{in_child, with_mods};

/// Alice 站在 (0.5, -60, 0.5)，旗放在她前面；Bob 在 x = 16，离旗和她都是 16 格。
const SPOT: IVec3 = IVec3::new(0, -60, 2);
const FAR: i32 = 16;

macro_rules! here {
    ($n:literal) => {
        concat!(module_path!(), "::", $n)
    };
}

fn installed(test: &str, body: impl FnOnce()) {
    with_mods(test, &[&vanilla_extra::MOD], body);
}

fn some(list: &[(&str, &str)]) -> Vec<Layer> {
    list.iter().map(|(p, c)| Layer::new(&format!("minecraft:{p}"), c).unwrap_or_else(|| panic!("造不出 {c} 的 {p}"))).collect()
}

/// 红色苦力怕，上面是黑色边框。
fn two_layers() -> Vec<Layer> {
    some(&[("creeper", "red"), ("border", "black")])
}

fn banner(list: &[Layer]) -> Stack {
    let mut s = Stack::named("white_banner", 1).expect("有白旗");
    if !list.is_empty() {
        set_layers(&mut s, list);
    }
    assert_eq!(layers(&s), list, "前提：带着这几层");
    s
}

// ---------------------------------------------------------------- 联机

/// 服务器和站好的 Alice，周围没有生物。
fn alone(mods: &[&'static sim::hooks::ModDef]) -> Party {
    let mut p = Party::new(mods);
    p.server.execute_console("gamerule spawn_mobs false");
    p.server.game_mut().mobs.list.clear();
    p.enter("Alice", 0);
    p
}

/// 再加上 16 格外的 Bob。
fn both() -> Party {
    let mut p = alone(&[&vanilla_extra::MOD]);
    p.enter("Bob", FAR);
    p.wait("Bob 看得见 Alice", |p| p.seen("Bob", "Alice", |_, _| ()).is_some());
    p
}

fn name(b: Option<BlockId>) -> &'static str {
    b.map_or("没加载", |b| reg().block(b).name)
}

fn on_server(p: &Party) -> &'static str {
    name(p.server.block(SPOT.x, SPOT.y, SPOT.z))
}

fn on_client(p: &mut Party, who: &str) -> &'static str {
    name(p.client(who).block(SPOT.to_array()))
}

fn entity(p: &mut Party, who: &str) -> Option<BlockEntity> {
    p.client(who).c.replica.block_entities.get(SPOT).cloned()
}

/// `who` 的客户端里这一格的图案；没有方块实体是 None。
fn shown(p: &mut Party, who: &str) -> Option<Vec<Layer>> {
    entity(p, who).map(|b| b.extra.get::<Banner>().expect("应存着旗帜的数据").layers.clone())
}

/// Alice 看着这一点，等服务器也知道。
fn aim(p: &mut Party, at: DVec3) {
    let me = &mut p.client("Alice").c.game.player;
    let d = at - (me.pos + DVec3::Y * me.eye_height_target() as f64);
    (me.y_rot, me.x_rot) = ((-d.x).atan2(d.z).to_degrees() as f32, (-d.y).atan2(d.with_y(0.0).length()).to_degrees() as f32);
    p.run(2);
}

/// 把 `held` 给 Alice，她右键 [`SPOT`] 下面的地面放下去。
#[track_caller]
fn place(p: &mut Party, held: Stack) {
    p.there("Alice", |g| (g.inv.items[0], g.inv.selected) = (Some(held.clone()), 0));
    p.wait("Alice 手里有旗", |p| {
        let inv = &p.client("Alice").c.game.inv;
        inv.selected == 0 && inv.items[0] == Some(held.clone())
    });
    aim(p, SPOT.as_dvec3() + DVec3::new(0.5, 0.0, 0.5));
    p.client("Alice").c.act(Act::Use, true);
    p.run(1);
    p.client("Alice").c.act(Act::Use, false);
    p.wait("服务器上放下了", |p| on_server(p) == "white_banner");
    assert_eq!(p.there("Alice", |g| g.inv.items[0].clone()), None, "手里的放下去了");
}

// vanilla-extra-banners / 旗帜存着图案 / 联机
#[test]
fn others_see_the_placed_patterns() {
    installed(here!("others_see_the_placed_patterns"), || {
        let mut p = both();
        assert!(entity(&mut p, "Bob").is_none(), "前提：原来没有");
        place(&mut p, banner(&two_layers()));
        for who in ["Bob", "Alice"] {
            p.wait(&format!("{who} 看见旗和它的方块实体"), |p| on_client(p, who) == "white_banner" && entity(p, who).is_some());
        }
        // 自己先预测的那份也要被服务端的对上
        p.run(5);
        for who in ["Bob", "Alice"] {
            assert_eq!(shown(&mut p, who), Some(two_layers()), "{who} 看见的图案，次序也要一样");
        }

        // 挖掉
        aim(&mut p, SPOT.as_dvec3() + 0.5);
        p.client("Alice").c.act(Act::Attack, true);
        p.wait("服务器上挖掉了", |p| on_server(p) == "air");
        p.client("Alice").c.act(Act::Attack, false);
        p.wait("Bob 看见挖掉了", |p| on_client(p, "Bob") == "air");
        p.run(2);
        assert!(entity(&mut p, "Bob").is_none(), "方块实体跟着没了");
        assert_eq!(p.client("Bob").c.replica.block_entities.iter().count(), 0, "一个个列出来的也没有");

        // 同一格再放一面空白的：原来的两层不能又冒出来
        p.server.execute_console(&format!("setblock {} {} {} white_banner", SPOT.x, SPOT.y, SPOT.z));
        p.wait("Bob 看见新的旗", |p| on_client(p, "Bob") == "white_banner");
        for _ in 0..5 {
            assert_eq!(shown(&mut p, "Bob").unwrap_or_default(), [], "新的旗是空白的");
            p.run(1);
        }
    });
}

// vanilla-extra-banners / 旗帜存着图案 / 没装模组（没有方块实体）
#[test]
fn plain_banner_has_no_block_entity() {
    in_child(here!("plain_banner_has_no_block_entity"), || {
        let mut p = alone(&[]);
        place(&mut p, Stack::named("white_banner", 1).expect("有白旗"));
        p.wait("客户端看见旗", |p| on_client(p, "Alice") == "white_banner");
        p.run(5);
        assert!(!p.server.game().lv.entities.contains_key(&SPOT), "服务器上不该有方块实体");
        assert!(entity(&mut p, "Alice").is_none(), "客户端也不该有");
    });
}

// ---------------------------------------------------------------- 头上的旗帜

/// Bob 的客户端里那只僵尸头上的东西；看不见僵尸是 None。
fn head(p: &mut Party) -> Option<Slot> {
    let zombie = Kind::named("minecraft:zombie").expect("有僵尸");
    p.client("Bob").c.replica.entities.mobs().iter().find(|m| m.kind == zombie).map(|m| m.item_by_slot(EquipmentSlot::Head))
}

// vanilla-extra-banners / 头上的旗帜 / 生物戴着（发到客户端的这一半，画面归端到端）
#[test]
fn others_see_the_banner_on_a_head() {
    installed(here!("others_see_the_banner_on_a_head"), || {
        let mut p = both();
        // 和平里怪物会消失；按住不动，免得追着人打
        p.server.execute_console("difficulty easy");
        let ominous = ominous_banner().expect("取得到不祥旗帜");
        let mobs = &mut p.server.game_mut().mobs;
        mobs.freeze = true;
        let id = mobs.spawn(Kind::named("minecraft:zombie").expect("有僵尸"), DVec3::new(0.5, -60.0, 4.5), false, false);
        let wear =|p: &mut Party, s: Slot| p.server.game_mut().mobs.get_mut(id).expect("僵尸还在").set_item_slot(EquipmentSlot::Head, s);

        wear(&mut p, Some(ominous.clone()));
        p.wait("Bob 看见僵尸头上有东西", |p| head(p).flatten().is_some());
        let got = head(&mut p).flatten().unwrap();
        assert_eq!((got.name(), got.count), ("white_banner", 1));
        let want = some(&[
            ("rhombus", "cyan"),
            ("stripe_bottom", "light_gray"),
            ("stripe_center", "gray"),
            ("border", "light_gray"),
            ("stripe_middle", "black"),
            ("half_horizontal", "light_gray"),
            ("circle", "light_gray"),
            ("border", "black"),
        ]);
        assert_eq!(layers(&got), want, "8 层，次序也要一样");
        assert_eq!(got, ominous, "别的组件（稀有度、名字）也带着");

        // 还是白旗，只换组件
        let other = banner(&two_layers());
        assert!(other.id == ominous.id && other != ominous, "前提：只有组件不一样");
        wear(&mut p, Some(other.clone()));
        p.wait("Bob 看见换了图案", |p| head(p) != Some(Some(ominous.clone())));
        assert_eq!(head(&mut p), Some(Some(other.clone())));

        wear(&mut p, None);
        p.wait("Bob 看见变了", |p| head(p) != Some(Some(other.clone())));
        assert_eq!(head(&mut p), Some(None), "僵尸还在，头上空了");
    });
}

// ---------------------------------------------------------------- 网格里画不画

/// 16 种颜色、立着的和贴墙的，全部状态。
fn banner_states() -> Vec<BlockId> {
    let blocks = COLORS.iter().flat_map(|c| [format!("{c}_banner"), format!("{c}_wall_banner")]);
    let out: Vec<BlockId> = blocks
        .flat_map(|n| {
            let b = reg().block(reg().default_of(&n).unwrap_or_else(|| panic!("没有方块 {n}")));
            b.base..b.base + b.count
        })
        .collect();
    // 立着的 16 个朝向，贴墙的 4 个
    assert_eq!(out.len(), 16 * (16 + 4));
    out
}

/// 这些状态里有模型的有几个。
fn drawn(v: &Visuals, states: &[BlockId]) -> usize {
    states.iter().filter(|&&s| !matches!(v.look(s), Look::None)).count()
}

/// 不读 jar 的外观：给旗帜配一个只有一个四边形的假模型，再照启动时的次序换上。返回旗帜的状态。
fn install_fake_looks() -> Vec<BlockId> {
    let mut v = world::visual::fallback();
    let states = banner_states();
    let pos = [[0.0, 0.0, 0.5], [1.0, 0.0, 0.5], [1.0, 1.0, 0.5], [0.0, 1.0, 0.5]];
    v.quads.push(Quad { pos, uv: [[0.0; 2]; 4], layer: 0, flags: 0, tint: 0xFFFFFF, pad: 0 });
    v.models.push(vec![Entry { quad: v.quads.len() as u32 - 1, bucket: NONE, cull: NONE, translucent: false }]);
    v.looks.push(Look::Parts { multi: false, parts: vec![Choice { total: 1, list: vec![(1, v.models.len() as u32 - 1)] }] });
    for &s in &states {
        v.of_state[s as usize] = v.looks.len() as u32 - 1;
    }
    let baked = assets::bake::Baked { visuals: v, layers: Vec::new(), big: Vec::new(), animations: Vec::new(), extra: Default::default() };
    install(Looks { baked, kinds: crate::particles::Kinds::new(&crate::hooks::shared(), Default::default()), crosshair: None, mobs: None, forcefield: None }, &states);
    states
}

fn install(looks: Looks, states: &[BlockId]) {
    assert_eq!(drawn(&looks.baked.visuals, states), states.len(), "前提：烘好的都有模型");
    looks.install(true);
    let stone = reg().default_of("stone").expect("有石头");
    assert_eq!(drawn(visuals(), &[stone, AIR]), 1, "前提：换上了，石头照样画");
}

/// 用本机的原版 jar 烘好，换上。返回旗帜的状态。
fn install_real_looks() -> Vec<BlockId> {
    let path = crate::paths::jar().expect("要本机的原版 jar");
    let mut jar = assets::Jar::open(&path).unwrap_or_else(|e| panic!("打不开原版 jar：{e}"));
    let looks = Looks::bake(&mut jar).unwrap_or_else(|e| panic!("烘焙失败：{e}"));
    let states = banner_states();
    install(looks, &states);
    states
}

// vanilla-extra-banners / 旗帜存着图案 / 没装模组（照旧画烘好的模型）
#[test]
fn plain_banner_keeps_its_model() {
    in_child(here!("plain_banner_keeps_its_model"), || {
        let states = install_fake_looks();
        assert_eq!(drawn(visuals(), &states), states.len(), "没装模组，每个状态都还画模型");
    });
}

// vanilla-extra-banners / 旗面飘动（装了模组，区块网格里不画，只由渲染器画）
#[test]
fn modded_banner_is_not_in_the_chunk_mesh() {
    installed(here!("modded_banner_is_not_in_the_chunk_mesh"), || {
        let states = install_fake_looks();
        assert_eq!(drawn(visuals(), &states), 0, "装了模组，一个状态都不画模型");
    });
}

// 装了模组，单独画一个旗帜方块（展示实体 `block_display`）时还画烘好的模型
#[test]
fn modded_banner_drawn_on_its_own_keeps_its_model() {
    installed(here!("modded_banner_drawn_on_its_own_keeps_its_model"), || {
        for id in install_fake_looks() {
            let mut out = crate::blockitem::Verts::default();
            crate::live::block_with(&mut out, id, IVec3::ZERO, glam::Mat4::IDENTITY, [1.0; 2], 0.0, |_| None);
            assert_eq!(out.solid.len(), 6, "{}：一个四边形是两个三角形", reg().block(id).name);
        }
    });
}

// vanilla-extra-banners / 旗帜存着图案 / 没装模组（照旧画烘好的模型，真的 jar）
// 要把整个 jar 烘焙一遍，比别的测试慢
#[test]
fn jar_plain_banner_keeps_its_model() {
    in_child(here!("jar_plain_banner_keeps_its_model"), || {
        let states = install_real_looks();
        assert_eq!(drawn(visuals(), &states), states.len(), "没装模组，每个状态都还画模型");
    });
}

// vanilla-extra-banners / 旗面飘动（装了模组，区块网格里不画，真的 jar）
// 要把整个 jar 烘焙一遍，比别的测试慢
#[test]
fn jar_modded_banner_is_not_in_the_chunk_mesh() {
    installed(here!("jar_modded_banner_is_not_in_the_chunk_mesh"), || {
        let states = install_real_looks();
        assert_eq!(drawn(visuals(), &states), 0, "装了模组，一个状态都不画模型");
    });
}
