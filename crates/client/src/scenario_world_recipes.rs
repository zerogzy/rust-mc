//! 场景测试：world-recipes / 玩家看到的配方。
//! 副本新增的 `recipes` 在收到服务端配方前用 `WorldRules::default()`。

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use ::game::menu::{ContainerInput, Port, SlotRef};
use ::game::{Action, Game};
use glam::{DVec3, IVec3};
use protocol::game::player::{ServerboundSetCarriedItem, ServerboundUseItemOn};
use protocol::game::types::{BlockHitResult, Direction, InteractionHand};
use protocol::{ClientConnection, ClientOptions, GameProfile};
use serde_json::json;
use server::integrated::{Opening, Started};
use server::world::session::{Create, Place};
use server::{DedicatedServer, IntegratedServer, WorldSetup};
use sim::hooks::command::PermissionLevel;
use sim::item::{Slot, Stack};
use sim::player::GameMode;
use sim::rules::WorldRules;
use sim::uses::Menu;
use world::lod::LodStreamer;
use world::stream::Streamer;
use world::terrain_gen::Terrain;

use crate::WorldEdit;
use crate::beside::{Beside, wait_login};
use crate::camera::Controller;
use crate::gui::Gui;
use crate::gui::menu::edit::Edit;
use crate::gui::recipe_book::{Book, Reply};
use crate::gui::screen::{Screen, Tab};
use crate::multiplayer::{Link, Multiplayer};
use crate::replica::{Replica, chunk};
use crate::scenario_chunk_sync::POOLS;
use crate::scenario_remote_world::{LONG, TempDir, nap, person};

const VIEW: i32 = 4;
const AT: IVec3 = IVec3::new(0, 64, 3);
const GUI: (f32, f32) = (427.0, 240.0);

fn pack(dir: &TempDir, world: &str, name: &str) -> PathBuf {
    dir.0.join(world).join("datapacks").join(name)
}

fn write_pack(root: &Path, namespace: &str, craft: &str, cut: &str, count: u8) {
    let recipes = root.join("data").join(namespace).join("recipe");
    std::fs::create_dir_all(&recipes).unwrap();
    std::fs::write(root.join("pack.mcmeta"), r#"{"pack":{"description":"场景配方","min_format":107,"max_format":107}}"#).unwrap();
    for (name, data) in [
        ("pair", json!({"type":"minecraft:crafting_shaped", "pattern":["DD"], "key":{"D":"minecraft:dirt"}, "result":{"id":craft}})),
        ("cut", json!({"type":"minecraft:stonecutting", "ingredient":"minecraft:dirt", "result":{"id":cut,"count":count}})),
    ] {
        std::fs::write(recipes.join(format!("{name}.json")), data.to_string()).unwrap();
    }
}

fn stack(name: &str, count: u8) -> Stack {
    Stack::named(name, count).unwrap_or_else(|| panic!("应有物品 {name}"))
}

fn pair(rules: &WorldRules, output: &str) -> Option<usize> {
    let dirt = stack("dirt", 1).id;
    rules.book.iter().position(|r| {
        r.out == stack(output, 1) && (r.w, r.h, r.cook) == (2, 1, 0)
            && r.key.len() == 2 && r.key.iter().all(|cell| cell.as_ref() == [dirt])
    })
}

fn cuts(rules: &WorldRules) -> &[Stack] {
    rules.cut(stack("dirt", 1).id)
}

fn stock(g: &Game) -> ([Slot; 36], [Slot; 9], Slot) {
    (g.inv.items, g.inv.craft, g.inv.carried)
}

// 服务端、连接和网络线程先于调用方的临时目录丢掉。
struct Client {
    c: Controller,
    server: Option<DedicatedServer>,
    online: Multiplayer,
    view: Option<(Streamer, LodStreamer)>,
    fx: crate::fx::Fx,
    gui: Gui,
}

impl Client {
    fn new(home: &TempDir) -> Self {
        let mut gui = Gui::new(None, None, "zh_cn");
        gui.size = GUI;
        Self {
            c: Controller::new(DVec3::new(0.5, 150.0, 0.5), GameMode::Survival),
            server: None,
            online: Multiplayer::new(home.0.clone()),
            view: None,
            fx: crate::fx::Fx::new(crate::sound::Sounds::without_device(None)),
            gui,
        }
    }

    fn attach(&mut self, connection: ClientConnection, replica: Replica, st: Streamer, terrain: Arc<Terrain>) {
        self.c.join(connection, replica);
        self.view = Some((st, LodStreamer::new(terrain, ((VIEW - 1) * 16) as f32, 0, POOLS.clone())));
    }

    fn single(&mut self, saves: &TempDir) {
        assert!(crate::Args::default().beside(&[]), "前提：单人默认分线程");
        let Started { server, mut connection, extras, terrain, .. } = IntegratedServer::start(Opening {
            setup: WorldSetup::plain(), saves: Some(saves.0.clone()), dir_name: "rmc-test-world".into(),
            new: Create { name: "rmc-test-world".into(), seed: 42, mode: GameMode::Survival, allow_commands: true,
                difficulty: sim::gamerules::Difficulty::Peaceful, preset: "rmc:thick_flat".into(), settings: None },
            extra_packs: Vec::new(), debug: None, place: Place::Last, time: Some(6000.0),
            view: VIEW, sim_radius: VIEW, far: 0, me: GameProfile::offline("Alice"), client: Arc::default(), lan: None,
        }).expect("启动分线程单人世界");
        let mut replica = Replica { chunk: chunk::Chunks::beside(terrain.height()), ..Default::default() };
        wait_login(&server, &mut connection, &mut replica).unwrap();
        let st = Streamer::beside(terrain.clone(), VIEW, POOLS.clone());
        self.attach(connection, replica, st, terrain);
        self.c.local.beside = Some(Beside::new(server, extras));
        self.ready();
    }

    fn join(&mut self, mut server: DedicatedServer) {
        if let Some(mut old) = self.server.take() {
            self.c.leave_server();
            let end = Instant::now() + LONG;
            while !old.online().is_empty() {
                assert!(Instant::now() < end, "旧服务器仍有玩家在线");
                old.tick();
                nap();
            }
        }
        let mut options = ClientOptions::new("Alice");
        options.information.view_distance = VIEW as _;
        self.online.join(&format!("quic://{}", server.quic_addr().unwrap()), options);
        let end = Instant::now() + LONG;
        let session = loop {
            server.tick();
            self.online.poll();
            if let Some(s) = self.online.take_ready() { break s; }
            assert!(!matches!(self.online.link, Link::Failed(_)), "连接失败：{:#?}", server.log_lines());
            assert!(Instant::now() < end, "等不到登录：{:#?}", server.log_lines());
            nap();
        };
        let terrain = Arc::new(Terrain::elsewhere(session.replica.chunk.height().unwrap()).unwrap());
        let st = Streamer::receiver(terrain, VIEW, POOLS.clone());
        self.attach(session.connection, session.replica, st, Arc::new(Terrain::flat()));
        self.server = Some(server);
        self.ready();
    }

    fn ready(&mut self) {
        self.wait("登录并站在地上", |a| {
            let (st, _) = a.view.as_ref().unwrap();
            let pos = a.c.game.player.pos.floor();
            a.c.replica.position.placed && a.c.game.player.on_ground && st.column_loaded(pos.x as i32, pos.z as i32)
        });
    }

    fn chunks(&mut self) {
        let (st, _) = self.view.as_mut().unwrap();
        let c = &mut self.c;
        let changes = c.local.chunks(&mut st.store, &mut c.replica);
        st.receive(changes);
        if let Some(b) = &c.local.beside {
            for extra in b.take() { st.give(extra.lights, extra.tops, extra.edits); }
            b.wake();
        }
    }

    #[track_caller]
    fn wait(&mut self, what: &str, mut done: impl FnMut(&mut Self) -> bool) {
        let end = Instant::now() + LONG;
        loop {
            if let Some(s) = &mut self.server { s.tick(); }
            self.view.as_mut().unwrap().0.update_data(self.c.column(), (0.0, 0.0));
            self.chunks();
            let (st, lod) = self.view.as_mut().unwrap();
            self.c.frame(0.05, &mut WorldEdit(st, lod), &mut self.fx);
            self.chunks();
            self.c.remote_menus();
            assert_eq!(self.c.replica.lost, None, "掉线了");
            if done(self) { return; }
            assert!(Instant::now() < end, "等不到：{what}");
            nap();
        }
    }

    fn host<R: Send + 'static>(&mut self, f: impl FnOnce(&mut Game) -> R + Send + 'static) -> R {
        match &mut self.server {
            Some(s) => person(s, f).expect("Alice 在线"),
            None => crate::scenario_beside::inspect(self.c.local.beside.as_ref().unwrap(), move |g, _| f(g)),
        }
    }

    fn command(&mut self, line: &'static str) {
        match &mut self.server {
            Some(s) => { s.execute_console(line); }
            None => {
                let out = crate::scenario_beside::inspect(self.c.local.beside.as_ref().unwrap(), move |g, w| {
                    g.execute(line, PermissionLevel::Gamemasters, w)
                });
                assert!(out.error.is_none() && out.results.iter().any(|&(ok, _)| ok), "{line}：{:?}", out.feedback);
            }
        }
    }

    fn port(&mut self, f: impl FnOnce(&mut Gui, &mut Port)) {
        let (st, lod) = self.view.as_mut().unwrap();
        let mut w = WorldEdit(st, lod);
        f(&mut self.gui, &mut Port::new(&mut self.c.game, &mut w));
    }

    fn slot(&mut self, r: SlotRef) {
        self.port(|_, p| {
            let menu = &p.game().menu;
            let slot_num = menu.slots.iter().position(|&s| s == r).expect("菜单应有这个格子") as i16;
            p.send(Action::ContainerClick { container_id: menu.id, slot_num, button_num: 0, input: ContainerInput::Pickup });
        });
    }

    // 同一连接上换快捷栏，确认之前发的过期操作已经处理。
    fn fence(&mut self) {
        self.c.remote_menus();
        let slot = if self.host(|g| g.inv.selected) == 8 { 7 } else { 8 };
        self.c.local.connection.send(ServerboundSetCarriedItem { slot }).unwrap();
        self.wait("服务端已处理换栏", |a| a.host(|g| g.inv.selected) == slot as usize);
    }

    fn rules(&mut self, craft: &'static str, cut: &[Stack]) -> usize {
        let at = self.host(move |g| pair(&g.lv.recipes, craft)).expect("前提：服务端已加载合成配方");
        assert_eq!(self.host(|g| cuts(&g.lv.recipes).to_vec()), cut, "前提：服务端切石顺序");
        self.wait("副本和菜单都收到世界配方", |a| {
            [&a.c.replica.recipes, &a.c.game.menu.recipes].into_iter()
                .all(|r| pair(r, craft) == Some(at) && cuts(r) == cut)
        });
        at
    }
}

fn search(screen: &mut Screen, name: &str) -> (f32, f32) {
    screen.book.as_mut().unwrap().search = Edit::new(name, 50);
    let (x, y) = Book::origin(GUI);
    (x + 12.0, y + 32.0)
}

// world-recipes / 玩家看到的配方 / 进服和换服
#[test]
fn 进服摆料后换服不留旧配方() {
    let (first, second, home) = (TempDir::thick("gamemode=survival"), TempDir::thick("gamemode=survival"), TempDir::new());
    write_pack(&pack(&first, "world", "rmc-test-first"), "first", "minecraft:bedrock", "minecraft:stone", 3);
    write_pack(&pack(&second, "world", "rmc-test-second"), "second", "minecraft:netherrack", "minecraft:glass", 2);
    let mut a = Client::new(&home);
    assert!(a.c.replica.recipes.same(&WorldRules::default()));
    a.join(first.start());
    let at = a.rules("bedrock", &[stack("stone", 3)]);
    a.command("give Alice minecraft:dirt 2");
    a.wait("收到摆料所需的两块泥土", |a| a.c.game.inv.items.contains(&Some(stack("dirt", 2))));
    let mut screen = Screen::open(false, Tab::Inventory, GUI, &[[true, false]; 4]);
    let (x, y) = search(&mut screen, "bedrock");
    a.port(|gui, p| {
        screen.update(gui, p);
        screen.mouse_down(gui, p, x, y, 0, false);
    });
    a.wait("配方书把泥土横摆进背包合成格", |a| a.c.game.menu.result == Some(stack("bedrock", 1)));
    assert_eq!(a.c.game.inv.craft[..4], [Some(stack("dirt", 1)), Some(stack("dirt", 1)), None, None]);
    assert!(a.c.game.inv.items.iter().all(Option::is_none));
    drop(screen);

    a.join(second.start());
    assert_eq!(a.rules("netherrack", &[stack("glass", 2)]), at, "两服同一下标是不同配方");
    for r in [&a.c.replica.recipes, &a.c.game.menu.recipes] {
        assert_eq!(pair(r, "bedrock"), None);
    }
    let mut screen = Screen::open(false, Tab::Inventory, GUI, &[[true, false]; 4]);
    a.port(|gui, p| {
        let xy = search(&mut screen, "bedrock");
        screen.update(gui, p);
        assert!(matches!(screen.book.as_mut().unwrap().click(gui, xy, 0, false), Reply::Ignored));
        let xy = search(&mut screen, "netherrack");
        screen.update(gui, p);
        assert!(matches!(screen.book.as_mut().unwrap().click(gui, xy, 0, false), Reply::Place(i, false) if i == at));
    });
}

fn select(a: &mut Client, screen: &mut Screen) {
    a.port(|gui, p| {
        let (x, y) = (screen.left + 53.0, screen.top + 15.0);
        screen.mouse_down(gui, p, x, y, 0, false);
    });
}

fn live_packs(dir: &TempDir, world: &str) -> PathBuf {
    // 同名资源由后加载的包覆盖。停用后，第 0 项回到前包的沙子。
    write_pack(&pack(dir, world, "rmc-test-base"), "world_test", "minecraft:obsidian", "minecraft:sand", 1);
    let root = pack(dir, world, "rmc-test-live");
    write_pack(&root, "world_test", "minecraft:bedrock", "minecraft:stone", 3);
    root
}

fn live(a: &mut Client, root: &Path) {
    let at = a.rules("bedrock", &[stack("stone", 3)]);
    a.command("gamerule spawn_mobs false");
    a.wait("服务端已完成出生", |a| a.host(|g| g.spawned));
    let was = a.c.replica.position.last_teleport();
    a.command("tp Alice 0.5 64 0.5");
    a.wait("传送到了切石机旁的地面", |a| {
        a.c.replica.position.last_teleport() != was && a.c.game.player.on_ground
    });
    a.command("setblock 0 64 3 minecraft:stonecutter");
    let cutter = world::id_of("stonecutter").unwrap();
    a.wait("切石机到了", |a| a.c.replica.chunk.block(AT.to_array()) == cutter);
    a.c.local.connection.send(ServerboundUseItemOn {
        hand: InteractionHand::MainHand,
        hit_result: BlockHitResult { block_pos: AT.to_array(), direction: Direction::North, location: [0.5, 64.5, 3.0], inside: false, world_border_hit: false },
        sequence: 1,
    }).unwrap();
    let menu = Menu::Cutter(AT);
    a.wait("切石界面已打开", |a| a.c.game.menu.menu == Some(menu));
    let id = a.c.game.menu.id;
    a.command("give Alice minecraft:dirt 3");
    let dirt = Some(stack("dirt", 3));
    a.wait("切石原料到了", |a| a.c.game.inv.items.contains(&dirt));
    let slot = a.c.game.inv.items.iter().position(|s| *s == dirt).unwrap();
    a.slot(SlotRef::Inv(slot));
    a.wait("鼠标拿到原料", |a| a.c.game.inv.carried == dirt);
    a.slot(SlotRef::Craft(0));
    a.wait("原料放进切石格", |a| a.c.game.inv.craft[0] == dirt && a.c.game.inv.carried.is_none());
    let before = stock(&a.c.game);
    let mut screen = Screen::block(menu, cutter, &a.c.game.lv, GUI, &[[false; 2]; 4]);
    a.port(|gui, p| screen.update(gui, p));
    select(a, &mut screen);
    a.wait("旧的第 0 项预览三块石头", |a| a.c.game.menu.result == Some(stack("stone", 3)));

    // 旧界面已经点了第 0 项，上行在重载之后才交给服务端。
    select(a, &mut screen);
    write_pack(root, "world_test", "minecraft:netherrack", "minecraft:glass", 2);
    a.command("reload");
    assert_eq!(a.host(|g| cuts(&g.lv.recipes).to_vec()), [stack("glass", 2)]);
    a.fence();
    assert_eq!(a.rules("netherrack", &[stack("glass", 2)]), at);
    assert_eq!(pair(&a.c.replica.recipes, "bedrock"), None);
    assert_eq!((a.c.game.menu.id, a.c.game.menu.result), (id, None));
    assert_eq!(a.host(|g| (g.menu.id, g.menu.result, stock(g))), (id, None, before));
    assert_eq!(stock(&a.c.game), before);

    // 刷新原来的界面后再点同一格，这次是新配方。
    a.port(|gui, p| screen.update(gui, p));
    select(a, &mut screen);
    a.wait("同一格现在预览两块玻璃", |a| a.c.game.menu.result == Some(stack("glass", 2)));
    a.slot(SlotRef::Result);
    a.wait("取出两块玻璃并扣一块泥土", |a| {
        a.c.game.inv.carried == Some(stack("glass", 2)) && a.c.game.inv.craft[0] == Some(stack("dirt", 2))
    });
    // 玻璃还在鼠标上；选中旧项并取下一份，两次点击都在停包后送达。
    a.wait("还能预览下一份玻璃", |a| a.c.game.menu.result == Some(stack("glass", 2)));
    let before = stock(&a.c.game);
    select(a, &mut screen);
    a.slot(SlotRef::Result);
    a.command(r#"datapack disable "file/rmc-test-live""#);
    assert!(a.host(|g| !g.cmd.engine.packs().is_enabled("file/rmc-test-live")));
    a.fence();
    assert_eq!(a.rules("obsidian", &[stack("sand", 1)]), at);
    for r in [&a.c.replica.recipes, &a.c.game.menu.recipes] {
        assert_eq!(pair(r, "netherrack"), None);
    }
    assert_eq!((a.c.game.menu.menu, a.c.game.menu.id, a.c.game.menu.result), (Some(menu), id, None));
    assert_eq!(a.host(|g| (g.menu.id, g.menu.result, stock(g))), (id, None, before));
    assert_eq!(stock(&a.c.game), before, "停包后旧结果既不给产物也不扣原料");
}

// world-recipes / 玩家看到的配方 / 在线更新（回环专服）
#[test]
fn 专服开着切石界面时重载和停包() {
    let (dir, home) = (TempDir::thick("gamemode=survival"), TempDir::new());
    let root = live_packs(&dir, "world");
    let mut a = Client::new(&home);
    a.join(dir.start());
    live(&mut a, &root);
}

// world-recipes / 玩家看到的配方 / 在线更新（默认分线程单人）
#[test]
fn 单人开着切石界面时重载和停包() {
    let (dir, home) = (TempDir::new(), TempDir::new());
    let root = live_packs(&dir, "rmc-test-world");
    let mut a = Client::new(&home);
    a.single(&dir);
    live(&mut a, &root);
}
