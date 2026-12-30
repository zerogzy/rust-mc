//! 场景测试：专用服务器对玩家的限制（openspec 变更 server-limits，`specs/server-limits/spec.md`）。
//!
//! 是 `dedicated_world` 的子模块，用它的临时目录、客户端和推进的办法：真的服务器、真的 QUIC 客户端。
//! 每个地址的连接数在 `net` 里测，刷屏和发包的计数在 `server::limits` 里还有单元测试。

use super::*;
use protocol::game::chat::ServerboundChat;
use protocol::game::player::*;
use protocol::game::types::{BlockHitResult, Direction, InteractionHand};
use sim::things::Frame;

/// 在 `at` 站好：控制台传送过去，等客户端照做。
#[track_caller]
pub(super) fn go(server: &mut DedicatedServer, clients: &mut [&mut Client], who: usize, at: [f64; 3]) {
    let name = clients[who].name.clone();
    let [x, y, z] = at;
    server.execute_console(&format!("tp {name} {x} {y} {z}"));
    let to = DVec3::from_array(at);
    let end = Instant::now() + LONG;
    while clients[who].pos != Some(to) || on(server, &name, |g| g.player.pos) != to {
        if Instant::now() >= end {
            let c = &clients[who];
            let (at, waiting, column) = (c.pos, c.teleports.len(), c.world.block(to.floor().as_ivec3().to_array()).is_some());
            let there = on(server, &name, |g| (g.player.pos, g.player.mode, g.player.alive(), g.ride, g.walks.as_ref().map(|w| format!("{w:?}"))));
            panic!("{name} 没到 {to}：客户端在 {at:?}，没照做的传送 {waiting} 个，那一列收到没有 {column}；服务端 {there:?}\n服务器日志：{:#?}", server.log_lines());
        }
        play(server, clients, 1);
    }
    // 服务端认了传送以后再多走几刻，前后的包不混
    play(server, clients, 5);
}

/// 推进几刻，客户端每刻报自己的位置。
#[track_caller]
fn play(server: &mut DedicatedServer, clients: &mut [&mut Client], n: usize) {
    for _ in 0..n {
        clients.iter_mut().for_each(|c| c.stand());
        step(server, clients);
        nap();
    }
}

/// 推进到 `who` 被踢，返回走了几刻、原因。`each` 每刻先跑一次。
#[track_caller]
fn until_kicked(server: &mut DedicatedServer, who: &mut Client, others: &mut [&mut Client], mut each: impl FnMut(&mut Client)) -> (usize, Component) {
    let end = Instant::now() + LONG;
    for n in 1.. {
        each(who);
        step(server, others);
        who.step();
        if let Some(reason) = who.reason.clone() {
            return (n, reason);
        }
        assert!(Instant::now() < end, "{} 一直没被踢", who.name);
        nap();
    }
    unreachable!()
}

fn dig(c: &mut Client, pos: [i32; 3], sequence: i32) {
    c.inner.send(ServerboundPlayerAction { action: PlayerActionAction::StartDestroyBlock, pos, direction: Direction::Up, sequence }).unwrap();
}

/// 对着这一格的上面右键。
pub(super) fn place_on(c: &mut Client, pos: [i32; 3], sequence: i32) {
    let location = [pos[0] as f64 + 0.5, pos[1] as f64 + 1.0, pos[2] as f64 + 0.5];
    let hit_result = BlockHitResult { block_pos: pos, direction: Direction::Up, location, inside: false, world_border_hit: false };
    c.inner.send(ServerboundUseItemOn { hand: InteractionHand::MainHand, hit_result, sequence }).unwrap();
}

fn hold(server: &mut DedicatedServer, name: &str, item: &str) {
    let stack = Stack::named(item, 1);
    assert!(stack.is_some(), "前提：有 {item}");
    on(server, name, |g| (g.inv.items[0], g.inv.selected) = (stack, 0));
}

fn told(c: &Client) -> usize {
    c.said.iter().filter(|m| format!("{m:?}").contains("build.spawn_protection")).count()
}

// ---------------------------------------------------------------- 出生点保护

// server-limits / 出生点保护 / 普通玩家挖出生点、管理员不受限、没有管理员
#[test]
fn 出生点保护挖() {
    let dir = TempDir::new("spawn-protection=16");
    let mut server = dir.start();
    let mut bob = join(&mut server, &mut [], "Bob", 2);
    let mut ann = join(&mut server, &mut [&mut bob], "Ann", 2);
    server.execute_console("setworldspawn 0 64 0");
    let (inside, outside) = ([16, 80, 1], [17, 80, 1]);
    let mut all = [&mut bob, &mut ann];
    loaded(&mut server, &mut all, outside);
    let reset = |server: &mut DedicatedServer| [inside, outside].iter().for_each(|p| set_block(server, *p, "gold_block"));
    reset(&mut server);
    go(&mut server, &mut all, 0, [15.5, 82.0, 1.5]);
    go(&mut server, &mut all, 1, [15.5, 82.0, 3.5]);
    let at = |s: &DedicatedServer, p: [i32; 3]| s.block(p[0], p[1], p[2]);
    let gold = Some(block("gold_block"));

    dig(all[0], inside, 1);
    play(&mut server, &mut all, 10);
    assert_eq!(at(&server, inside), Some(AIR), "没有管理员时谁都能挖");

    reset(&mut server);
    server.execute_console("op Ann");
    play(&mut server, &mut all, 5);
    dig(all[0], inside, 2);
    dig(all[0], outside, 3);
    play(&mut server, &mut all, 10);
    assert_eq!(at(&server, inside), gold, "16 格处受保护");
    assert_eq!(at(&server, outside), Some(AIR), "17 格处能挖");

    dig(all[1], inside, 1);
    play(&mut server, &mut all, 10);
    assert_eq!(at(&server, inside), Some(AIR), "管理员挖得掉");
}

// server-limits / 出生点保护 / 普通玩家在出生点放方块
#[test]
fn 出生点保护放() {
    let dir = TempDir::new("spawn-protection=16");
    let mut server = dir.start();
    let mut bob = join(&mut server, &mut [], "Bob", 2);
    server.execute_console("setworldspawn 0 64 0");
    server.execute_console("op Boss");
    let mut all = [&mut bob];
    let (inside, outside) = ([16, 80, 1], [19, 80, 1]);
    loaded(&mut server, &mut all, outside);
    for p in [inside, outside, [16, 80, 3]] {
        set_block(&mut server, p, "gold_block");
    }
    go(&mut server, &mut all, 0, [17.5, 82.0, 1.5]);
    let at = |s: &DedicatedServer, p: [i32; 3]| s.block(p[0], p[1] + 1, p[2]);

    hold(&mut server, "Bob", "stone");
    place_on(all[0], inside, 1);
    play(&mut server, &mut all, 10);
    assert_eq!(at(&server, inside), Some(AIR), "保护区里放不下");
    assert_eq!(told(all[0]), 1, "告诉他一次：{:?}", all[0].said);
    place_on(all[0], outside, 2);
    play(&mut server, &mut all, 10);
    assert_eq!(at(&server, outside), Some(STONE), "外面放得下");
    assert_eq!(told(all[0]), 1, "外面不说");

    // 倒水是对着方块右键
    let water = Some(block("water"));
    hold(&mut server, "Bob", "water_bucket");
    set_block(&mut server, [19, 81, 1], "air");
    place_on(all[0], inside, 3);
    play(&mut server, &mut all, 10);
    assert_eq!(at(&server, inside), Some(AIR), "保护区里倒不下水");
    place_on(all[0], outside, 4);
    play(&mut server, &mut all, 10);
    assert_eq!(at(&server, outside), water, "外面倒得下");

    // 舀水是对空右键，服务端自己找指着哪一格：从正上方往下看
    let scoop = |c: &mut Client, sequence| c.inner.send(ServerboundUseItem { hand: InteractionHand::MainHand, sequence, y_rot: 0.0, x_rot: 90.0 }).unwrap();
    set_block(&mut server, [16, 81, 1], "water");
    hold(&mut server, "Bob", "bucket");
    go(&mut server, &mut all, 0, [16.5, 83.0, 1.5]);
    scoop(all[0], 5);
    play(&mut server, &mut all, 10);
    assert_eq!(at(&server, inside), water, "保护区里舀不走水");
    go(&mut server, &mut all, 0, [19.5, 83.0, 1.5]);
    scoop(all[0], 6);
    play(&mut server, &mut all, 10);
    assert_ne!(at(&server, outside), water, "外面舀得走");
}

// server-limits / 出生点保护：挂着的东西打不掉，生物照样能打
#[test]
fn 出生点保护打() {
    let dir = TempDir::new("spawn-protection=16");
    let mut server = dir.start();
    let mut bob = join(&mut server, &mut [], "Bob", 2);
    let mut ann = join(&mut server, &mut [&mut bob], "Ann", 2);
    server.execute_console("setworldspawn 0 64 0");
    server.execute_console("op Ann");
    let mut all = [&mut bob, &mut ann];
    loaded(&mut server, &mut all, [5, 80, 5]);
    for (x, z) in (4..=8).flat_map(|x| (4..=8).map(move |z| (x, z))) {
        set_block(&mut server, [x, 80, z], "gold_block");
    }
    go(&mut server, &mut all, 0, [6.5, 81.0, 6.5]);
    go(&mut server, &mut all, 1, [6.5, 81.0, 7.5]);
    let dir = 1;
    let pos = glam::IVec3::new(5, 80, 5) + sim::place::vec(dir);
    let g = server.game_mut();
    g.lv.frames.push(Frame { pos, dir, glow: false, item: None, rot: 0 });
    let cow = g.mobs.spawn(Kind::Cow, DVec3::new(5.5, 81.0, 7.5), false, false);
    play(&mut server, &mut all, 5);
    let frame = {
        let lv = &server.game().lv;
        assert_eq!(lv.frames.len(), 1, "前提：框挂得住");
        wire(Class::Object, lv.frame_key(&lv.frames[0]))
    };
    let health = |s: &DedicatedServer| s.game().mobs.get(cow).map_or(0.0, |m| m.health);
    let full = health(&server);

    all[0].inner.send(ServerboundAttack { entity_id: frame }).unwrap();
    play(&mut server, &mut all, 10);
    assert_eq!(server.game().lv.frames.len(), 1, "展示框打不掉");
    all[0].inner.send(ServerboundAttack { entity_id: wire(Class::Mob, cow) }).unwrap();
    play(&mut server, &mut all, 10);
    assert!(health(&server) < full, "牛打得到：{} / {full}", health(&server));
    all[1].inner.send(ServerboundAttack { entity_id: frame }).unwrap();
    play(&mut server, &mut all, 10);
    assert!(server.game().lv.frames.is_empty(), "管理员打得掉");
}

// ---------------------------------------------------------------- 浮空

// server-limits / 浮空太久踢出 / 浮在空中
#[test]
fn 浮空踢出() {
    let dir = TempDir::new("gamemode=survival");
    let mut server = dir.start();
    let mut bob = join(&mut server, &mut [], "Bob", 2);
    loaded(&mut server, &mut [&mut bob], [5, 100, 5]);
    // 创造的不算
    on(&mut server, "Bob", |g| g.player.set_mode(GameMode::Creative));
    go(&mut server, &mut [&mut bob], 0, [5.5, 100.0, 5.5]);
    play(&mut server, &mut [&mut bob], 150);
    on(&mut server, "Bob", |g| g.player.set_mode(GameMode::Survival));
    play(&mut server, &mut [&mut bob], 60);
    let (n, reason) = until_kicked(&mut server, &mut bob, &mut [], |c| c.stand());
    assert_eq!(reason, Component::translatable("multiplayer.disconnect.flying"));
    assert!(n >= 20, "不到 80 刻就踢了：60 + {n}");
}

// server-limits / 浮空太久踢出 / 准许飞行
#[test]
fn 准许飞行() {
    let dir = TempDir::new("gamemode=survival\nallow-flight=true");
    let mut server = dir.start();
    let mut bob = join(&mut server, &mut [], "Bob", 2);
    loaded(&mut server, &mut [&mut bob], [5, 100, 5]);
    go(&mut server, &mut [&mut bob], 0, [5.5, 100.0, 5.5]);
    play(&mut server, &mut [&mut bob], 200);
    assert!(is_online(&server, "Bob"));
}

// server-limits / 浮空太久踢出 / 正常玩
#[test]
fn 正常玩不踢() {
    let dir = TempDir::new("gamemode=survival");
    let mut server = dir.start();
    let mut bob = join(&mut server, &mut [], "Bob", 2);
    let mut all = [&mut bob];
    loaded(&mut server, &mut all, [5, 100, 5]);
    // 脚在水、蜘蛛网、梯子里，底下几格都是空的
    set_block(&mut server, [5, 100, 4], "gold_block");
    for name in ["cobweb", "ladder", "water"] {
        set_block(&mut server, [5, 100, 5], name);
        go(&mut server, &mut all, 0, [5.5, 100.2, 5.5]);
        // 水会往下流，别的不会；都不该累计
        play(&mut server, &mut all, 120);
        assert!(is_online(&server, "Bob"), "{name}");
        set_block(&mut server, [5, 100, 5], "air");
    }
    // 滑翔。这里的服务端不按 50 毫秒等，机器慢时一来一回能走掉 80 刻，所以张开以后才换回生存
    on(&mut server, "Bob", |g| g.player.set_mode(GameMode::Creative));
    go(&mut server, &mut all, 0, [10.5, 110.0, 5.5]);
    on(&mut server, "Bob", |g| g.inv.armor[2] = Stack::named("elytra", 1));
    play(&mut server, &mut all, 2);
    all[0].inner.send(ServerboundPlayerCommand { id: 0, action: PlayerCommandAction::StartFallFlying, data: 0 }).unwrap();
    let end = Instant::now() + LONG;
    while on(&mut server, "Bob", |g| g.player.gliding) == 0 {
        assert!(Instant::now() < end, "鞘翅没有张开");
        play(&mut server, &mut all, 1);
    }
    on(&mut server, "Bob", |g| g.player.set_mode(GameMode::Survival));
    play(&mut server, &mut all, 120);
    assert!(on(&mut server, "Bob", |g| g.player.gliding) > 100, "前提：一直张着");
    assert!(is_online(&server, "Bob"));
}

// ---------------------------------------------------------------- 收包处

// server-limits / 刷屏限制 / 刷屏、管理员连发
#[test]
fn 刷屏() {
    let dir = TempDir::new("");
    let mut server = dir.start();
    let mut bob = join(&mut server, &mut [], "Bob", 2);
    let mut ann = join(&mut server, &mut [&mut bob], "Ann", 2);
    server.execute_console("op Ann");
    steps(&mut server, &mut [&mut bob, &mut ann], 5);
    ann.said.clear();
    for _ in 0..20 {
        ann.command("list");
    }
    wait(&mut server, &mut [&mut bob, &mut ann], "管理员的 20 条命令都有回话", |_, c| c[1].said.len() >= 20);
    steps(&mut server, &mut [&mut bob, &mut ann], 5);

    ann.said.clear();
    for i in 0..20 {
        bob.inner.send(ServerboundChat { message: format!("第 {i} 句"), time_stamp: 0 }).unwrap();
    }
    let (_, reason) = until_kicked(&mut server, &mut bob, &mut [&mut ann], |_| ());
    assert_eq!(reason, Component::translatable("disconnect.spam"));
    steps(&mut server, &mut [&mut ann], 5);
    let heard = ann.said.iter().filter(|m| m.to_string().contains("句")).count();
    // 第 10 句到阈值；发到一半时服务端走过几刻，会多放过一两句
    assert!((10..20).contains(&heard), "踢了以后的不再转发：{heard}");
}

// server-limits / 发包太快踢出 / 超过上限
#[test]
fn 发包太快() {
    let dir = TempDir::new("rate-limit=100");
    let mut server = dir.start();
    let mut bob = join(&mut server, &mut [], "Bob", 2);
    let mut ann = join(&mut server, &mut [&mut bob], "Ann", 2);
    let (_, reason) = until_kicked(&mut server, &mut bob, &mut [&mut ann], |c| {
        for i in 0..50 {
            let _ = c.inner.send(ServerboundLook { y_rot: i as f32, x_rot: 0.0 });
        }
    });
    assert_eq!(reason, Component::translatable("disconnect.exceeded_packet_rate"));
    steps(&mut server, &mut [&mut ann], 60);
    assert!(is_online(&server, "Ann"), "别人照常玩");
}
