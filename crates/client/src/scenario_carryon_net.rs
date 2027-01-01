//! 场景测试：联机时看得见搬着的东西（openspec 变更 net-player-attachments，`specs/carryon/spec.md`「别人看得见搬着的东西」）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。测试台是 [`crate::scenario_player_attachments::Party`]：真的专用服务器，
//! 两个客户端，三份各自装着 Carry On 的事件总线。搬起、放下走客户端真实的按键和右键。

use glam::{DVec3, IVec3};
use modapi::client::ClientContent;
use sim::level::{BlockEntity, Kind};
use world::blocks::reg;

use crate::options::Act;
use crate::scenario_chunk_sync::id;
use crate::scenario_player_attachments::Party;
use crate::testkit::carried;

/// Alice 站在 (0.5, -60, 0.5)，箱子在她前面。
const CHEST: IVec3 = IVec3::new(0, -60, 2);

impl Party {
    /// 按住、松开搬运键和潜行，等服务器知道。
    #[track_caller]
    fn carry_key(&mut self, down: bool) {
        let c = &mut self.client("Alice").c;
        let content = ClientContent::of(&c.game.lv.hooks);
        let key = content.keys().iter().find(|k| k.name() == carryon::client::CARRY_KEY).expect("应登记了搬运键");
        if down { key.press() } else { key.release() }
        c.act(Act::Sneak, down);
        self.wait("服务器知道搬运键按没按着", |p| {
            p.there("Alice", |g| {
                let k = g.lv.hooks.attachment::<carryon::State>("carryon:state").expect("应登记过");
                g.player.attachments.get(k).is_some_and(|s| s.key_pressed) == down && g.player.keys.shift == down
            })
        });
        // 潜下去、站起来，眼睛的高度走完
        self.run(10);
    }

    /// Alice 对着 `at` 点一下右键。
    fn click(&mut self, at: DVec3) {
        let c = &mut self.client("Alice").c;
        let p = &mut c.game.player;
        let d = at - (p.pos + DVec3::Y * p.eye_height_target() as f64);
        (p.y_rot, p.x_rot) = ((-d.x).atan2(d.z).to_degrees() as f32, (-d.y).atan2(d.with_y(0.0).length()).to_degrees() as f32);
        self.run(2);
        self.client("Alice").c.act(Act::Use, true);
        self.run(1);
        self.client("Alice").c.act(Act::Use, false);
    }

    /// 服务器上 Alice 搬着什么：方块的名字，或者哪种生物。
    fn load(&mut self) -> Option<String> {
        self.there("Alice", |g| {
            let k = g.lv.hooks.attachment::<carryon::Carry>("carryon:carry").expect("应登记过");
            match g.player.attachments.get(k)? {
                carryon::Carry::None => None,
                carryon::Carry::Block(b) => Some(reg().block(b.state).name.to_string()),
                carryon::Carry::Entity(m) => Some(format!("生物 {:?}", m.0.kind)),
            }
        })
    }

    /// `viewer` 看见 Alice 搬着什么方块。
    fn shown(&mut self, viewer: &str) -> Option<&'static str> {
        self.seen(viewer, "Alice", |a, h| {
            let k = h.attachment::<carryon::Carry>("carryon:carry").expect("应登记过");
            match a.get(k)? {
                carryon::Carry::Block(b) => Some(reg().block(b.state).name),
                _ => None,
            }
        })?
    }

    #[track_caller]
    fn both_show(&mut self, what: &str, block: Option<&str>) {
        self.wait(what, |p| p.shown("Alice") == block && p.shown("Bob") == block);
    }

    fn carrying(&mut self) -> bool {
        self.there("Alice", |g| carried(&g.player, &g.lv.hooks).is_some())
    }

    /// 服务器上原点附近的箱子。
    fn chests(&mut self) -> Vec<IVec3> {
        around().filter(|p| self.server.block(p.x, p.y, p.z).is_some_and(|b| reg().block(b).name == "chest")).collect()
    }
}

fn around() -> impl Iterator<Item = IVec3> {
    (-5..=5).flat_map(|x| (-61..=-55).flat_map(move |y| (-5..=5).map(move |z| IVec3::new(x, y, z))))
}

/// Alice、Bob 都在，Alice 搬着一个装着 3 个圆石的箱子。
fn lifted() -> Party {
    // 快照发出去要存档的写法，和 `modconfig` 启动时一样
    server::world::save::install_codecs(&crate::hooks::shared());
    let mut p = Party::new(&[&carryon::MOD]);
    // 种子是随机的，超平坦也会放动物：正好有一只站在箱子前面，搬起来的就是它
    p.server.execute_console("gamerule spawn_mobs false");
    p.server.game_mut().mobs.list.clear();
    p.enter("Alice", 0);
    p.enter("Bob", 4);
    p.wait("Bob 看得见她", |p| p.seen("Bob", "Alice", |_, _| ()).is_some());
    p.server.execute_console(&format!("setblock {} {} {} chest", CHEST.x, CHEST.y, CHEST.z));
    let mut items = vec![None; 27];
    items[0] = sim::item::Stack::named("cobblestone", 3);
    p.server.game_mut().lv.restore(CHEST, Kind::Chest, BlockEntity { items, ..Default::default() });
    p.wait("客户端有了箱子", |p| p.client("Alice").block(CHEST.to_array()) == Some(id("chest")));
    p.carry_key(true);
    p.click(CHEST.as_dvec3() + 0.5);
    p.wait("服务器上搬起来了", |p| p.carrying());
    assert_eq!(p.load().as_deref(), Some("chest"), "搬起来的应是箱子");
    p.carry_key(false);
    p
}

// carryon / 别人看得见搬着的东西 / 两个人都看见
#[test]
fn 两个人都看见() {
    let mut p = lifted();
    p.both_show("两边都看见搬着箱子", Some("chest"));
    p.run(2);
    assert!(p.client("Alice").c.game.inv.hands.busy, "自己的客户端上手也占着");
    assert_eq!(p.chests(), [], "前提：箱子离开了地面");
    // 点原来那一格下面的地面
    p.click(CHEST.as_dvec3() + DVec3::new(0.5, 0.0, 0.5));
    p.wait("服务器上放下了", |p| !p.carrying());
    p.both_show("两边都没有了", None);
    p.run(2);
    assert!(!p.client("Alice").c.game.inv.hands.busy, "手空出来了");
    assert_eq!(p.chests(), [CHEST]);
    let inside = p.server.game().lv.entities.get(&CHEST).and_then(|b| b.items[0].clone());
    assert_eq!(inside, sim::item::Stack::named("cobblestone", 3), "里面的东西还在");
}

// carryon / 别人看得见搬着的东西 / 搬着东西重新进来
#[test]
fn 搬着东西重新进来() {
    let mut p = lifted();
    p.both_show("两边都看见搬着箱子", Some("chest"));
    p.leave("Alice");
    p.enter("Alice", 0);
    p.wait("Bob 看得见她", |p| p.seen("Bob", "Alice", |_, _| ()).is_some());
    p.run(20);
    assert!(p.carrying(), "前提：服务器上还搬着");
    assert_eq!((p.shown("Alice"), p.shown("Bob")), (None, None), "照原模组，进来那一次不发");
    p.carry_key(true);
    p.both_show("按了搬运键以后看见", Some("chest"));
}

// carryon / 别人看得见搬着的东西 / 搬着东西死了
#[test]
fn 搬着东西死了() {
    let mut p = lifted();
    p.both_show("两边都看见搬着箱子", Some("chest"));
    p.server.execute_console("kill Alice");
    p.wait("死了", |p| !p.client("Alice").c.game.player.alive());
    p.run(20);
    assert!(!p.carrying(), "服务器放下了");
    let there = p.chests();
    assert_eq!(there.len(), 1, "箱子放在旁边：{there:?}");
    for name in ["Alice", "Bob"] {
        // 死着的不发，照原模组；影子自己也没放
        assert_eq!(p.shown(name), Some("chest"), "{name}：死着时还是原来的样子");
        let c = p.client(name);
        let here: Vec<IVec3> = around().filter(|q| c.block(q.to_array()) == Some(id("chest"))).collect();
        assert_eq!(here, there, "{name} 看见的箱子");
    }
    p.client("Alice").c.local.ask_respawn();
    p.wait("重生了", |p| p.client("Alice").c.game.player.alive());
    p.both_show("重生以后都没有", None);
}

// carryon / 别人看得见搬着的东西 / 大箱子只同步外观，放下后内容完整
#[test]
fn 搬着大箱子只同步外观() {
    use protocol::game::types::MAX_DATA;
    use sim::item::{Name, Stack};

    server::world::save::install_codecs(&crate::hooks::shared());
    let mut p = Party::new(&[&carryon::MOD]);
    p.server.game_mut().mobs.list.clear();
    p.enter("Alice", 0);
    p.enter("Bob", 4);
    p.wait("Bob 看得见 Alice", |p| p.seen("Bob", "Alice", |_, _| ()).is_some());

    let stick = Stack::named("stick", 1).expect("应有木棍");
    let long_name = "名".repeat(32_768);
    let contents = (0..27).map(|slot| Some(stick.clone().with_title(Name::new(&format!("第 {slot} 格{long_name}"))))).collect();
    let shulker = Stack::named("shulker_box", 1).expect("应有潜影盒").with_contents(contents);
    let mut items = vec![None; 27];
    items[0] = Some(shulker.clone());
    p.server.execute_console(&format!("setblock {} {} {} chest", CHEST.x, CHEST.y, CHEST.z));
    let state = p.server.block(CHEST.x, CHEST.y, CHEST.z).expect("服务器上已有箱子");
    p.server.game_mut().lv.restore(CHEST, Kind::Chest, BlockEntity { items, ..Default::default() });
    p.wait("Alice 看见地上的箱子", |p| p.client("Alice").block(CHEST.to_array()) == Some(state));

    p.carry_key(true);
    p.click(CHEST.as_dvec3() + 0.5);
    p.wait("服务器上搬起来了", |p| p.carrying());
    assert!(p.chests().is_empty(), "搬起来后地上应没有箱子");
    let size = p.there("Alice", |g| {
        let key = g.lv.hooks.attachment::<carryon::Carry>("carryon:carry").expect("应登记过");
        let carry = g.player.attachments.get(key).expect("应有搬运附件");
        assert!(matches!(carry, carryon::Carry::Block(b) if b.state == state && b.entity.is_some()), "服务端应搬着有方块实体的箱子");
        serde_json::to_vec(carry).expect("应能按存档格式写出搬运附件").len()
    });
    assert!((MAX_DATA + 1..3 * 1024 * 1024).contains(&size), "前提：完整附件约 3 MiB，超过同步上限，实际为 {size} 字节");

    p.carry_key(false);
    p.both_show("两边都看见搬着大箱子", Some("chest"));
    for viewer in ["Alice", "Bob"] {
        let shown = p.seen(viewer, "Alice", |attachments, hooks| {
            let key = hooks.attachment::<carryon::Carry>("carryon:carry").expect("应登记过");
            match attachments.get(key)? {
                carryon::Carry::Block(b) => Some((b.state, b.entity.is_none())),
                _ => None,
            }
        });
        assert_eq!(shown.flatten(), Some((state, true)), "{viewer} 应收到箱子的方块状态，且没有方块实体");
    }

    p.click(CHEST.as_dvec3() + DVec3::new(0.5, 0.0, 0.5));
    p.wait("服务器上放下了", |p| !p.carrying());
    p.both_show("两边都不再看见搬着的箱子", None);
    assert_eq!(p.chests(), [CHEST]);
    let chest = p.server.game().lv.entities.get(&CHEST).expect("放下的箱子应有方块实体");
    assert_eq!(chest.items.len(), 27);
    assert!(chest.items[1..].iter().all(Option::is_none), "箱子里应只有第一格装着东西");
    let restored = chest.items[0].as_ref().expect("第一格应有潜影盒");
    assert_eq!((restored.name(), restored.count), ("shulker_box", 1));
    assert_eq!(restored.contents().len(), 27);
    for (slot, (got, want)) in restored.contents().iter().zip(shulker.contents()).enumerate() {
        assert!(got == want, "潜影盒第 {slot} 格的物品应完整保留");
    }
}
