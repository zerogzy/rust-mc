//! 场景测试：背包和开着的容器走包，服务端这一半（openspec 变更 net-inventory，`specs/net-inventory/spec.md`）。
//! 每个人一条内存连接，都在同一个 `Game` 里；收到的包照客户端的办法记成 [`View`]，和 `Game` 逐格比。
//! 客户端的副本、图标弹跳、写进影子在 `client` 的场景测试里。

use game::access::{EditWorld, edit};
use game::menu::{Container, HERE, OUTSIDE, SlotRef, UiAct};
use game::{Action, Game, NoHost, Someone};
use glam::{DVec3, IVec3};
use net::{ClientConfig, Listener, ServerConfig};
use protocol::game::inventory::*;
use protocol::game::player::{ClientboundSetHeldSlot, ServerboundPickItemFromBlock};
use protocol::game::types::{ITEM_STACK, ItemStack};
use protocol::{
    ClientConnection, ClientEvent, ClientOptions, Component, ConnectionProtocol, FriendlyByteBuf, GameProfile, HANDSHAKE_VERSION, PacketFlow, Protocols, Received,
    ServerOptions, StreamCodec,
};
use server::sync::inventory::{MAX_EXTRA, read_menu, write_menu};
use server::{EmbeddedHooks, Server, stack};
use sim::Blocks;
use sim::collide::BlockHit;
use sim::commands::Me;
use sim::item::{Name, Slot, Stack};
use sim::level::{BlockEntity, kind};
use sim::menu::MenuKey;
use sim::mob::PLAYER;
use sim::player::{GameMode, Player};
use sim::uses::Menu;
use sim::vitals::Cause;
use std::collections::HashMap;
use std::sync::Arc;
use world::{AIR, BlockId, STONE};

// ---------------- 世界 ----------------

/// y < 64 是石头，改过的格子记在表里。
#[derive(Default)]
struct Flat(HashMap<[i32; 3], BlockId>);

impl Blocks for Flat {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.0.get(&[x, y, z]).copied().unwrap_or(if y < 64 { STONE } else { AIR })
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Flat {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.0.extend(list.iter().copied());
        !list.is_empty()
    }
}

const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);
/// 容器在哪。
const AT: IVec3 = IVec3::new(0, 64, 2);
/// 另一个箱子，不和上面的挨着。
const AT2: IVec3 = IVec3::new(3, 64, 2);
/// 甲、乙是 `people` 里的第几个。
const A: usize = 0;
const B: usize = 1;

fn st(name: &str, n: u8) -> Slot {
    let s = Stack::named(name, n);
    assert!(s.is_some(), "物品表里应有 {name}");
    s
}

/// 不带组件的物品在包里的样子。
fn item(name: &str, n: u8) -> ItemStack {
    ItemStack::new(st(name, n).unwrap().id, n as i32)
}

fn chest(at: IVec3) -> Menu {
    Menu::Chest(at, None)
}

// ---------------- 客户端那边 ----------------

/// 收到的一个背包、容器的包。
#[derive(Clone, Debug, PartialEq)]
enum Got {
    Open { id: i32, title: Component, menu: Menu, state: BlockId },
    Close(i32),
    Content { id: i32, items: Vec<ItemStack>, carried: ItemStack },
    Slot(i16, ItemStack),
    Data(i16, u16),
    Cursor(ItemStack),
    Own(i32, ItemStack),
    Held(i32),
}

/// 照收到的包，背包和容器是什么样。
struct View {
    id: i32,
    state_id: i32,
    layout: Vec<SlotRef>,
    /// 和 `layout` 一一对应；属于背包的看 `own`。
    slots: Vec<ItemStack>,
    carried: ItemStack,
    data: [u16; 4],
    /// 0～35 物品栏，36～39 脚腿胸头，40 副手。
    own: Vec<ItemStack>,
    selected: i32,
}

/// 自己的物品栏有哪些格子。
fn own_layout() -> Vec<SlotRef> {
    Container::own(false, &sim::hooks::SlotTable::empty()).slots
}

/// 这一格是背包自己的第几格。
fn own_of(r: SlotRef) -> Option<usize> {
    match r {
        SlotRef::Inv(i) => Some(i),
        SlotRef::Armor(i) => Some(36 + i),
        SlotRef::Offhand => Some(40),
        _ => None,
    }
}

impl View {
    fn new() -> View {
        let layout = own_layout();
        View { id: 0, state_id: 0, slots: vec![ItemStack::EMPTY; layout.len()], layout, carried: ItemStack::EMPTY, data: [0; 4], own: vec![ItemStack::EMPTY; 41], selected: 0 }
    }

    fn slot(&self, i: usize) -> &ItemStack {
        own_of(self.layout[i]).map_or(&self.slots[i], |k| &self.own[k])
    }

    fn put(&mut self, i: usize, s: ItemStack) {
        match own_of(self.layout[i]) {
            Some(k) => self.own[k] = s,
            None => self.slots[i] = s,
        }
    }

    fn switch(&mut self, id: i32, layout: Vec<SlotRef>) {
        self.id = id;
        self.slots = vec![ItemStack::EMPTY; layout.len()];
        self.layout = layout;
    }

    /// 不是背包、容器的包返回 None。编号和开着的对不上就是服务端发错了。
    fn take(&mut self, p: &Received) -> Option<Got> {
        if let Some(p) = p.get::<ClientboundAdvancedOpenScreen>() {
            let (menu, state, layout) = read_menu(&p.data).unwrap_or_else(|e| panic!("打开时带的数据读不懂：{e:?}"));
            self.switch(p.container_id, layout);
            return Some(Got::Open { id: p.container_id, title: p.title.clone(), menu, state });
        }
        if let Some(p) = p.get::<ClientboundContainerClose>() {
            assert_eq!(p.container_id, self.id, "关的不是开着的容器");
            self.switch(0, own_layout());
            return Some(Got::Close(p.container_id));
        }
        if let Some(p) = p.get::<ClientboundContainerSetContent>() {
            assert_eq!((p.container_id, p.items.len()), (self.id, self.layout.len()), "内容和开着的容器对不上");
            self.state_id = p.state_id;
            p.items.iter().enumerate().for_each(|(i, s)| self.put(i, s.clone()));
            self.carried = p.carried_item.clone();
            return Some(Got::Content { id: p.container_id, items: p.items.clone(), carried: p.carried_item.clone() });
        }
        if let Some(p) = p.get::<ClientboundContainerSetSlot>() {
            assert_eq!(p.container_id, self.id, "这一格不是开着的容器的");
            self.state_id = p.state_id;
            self.put(p.slot as usize, p.item_stack.clone());
            return Some(Got::Slot(p.slot, p.item_stack.clone()));
        }
        if let Some(p) = p.get::<ClientboundContainerSetData>() {
            assert_eq!(p.container_id, self.id, "数值不是开着的容器的");
            self.data[p.id as usize] = p.value as u16;
            return Some(Got::Data(p.id, p.value as u16));
        }
        if let Some(p) = p.get::<ClientboundSetCursorItem>() {
            self.carried = p.contents.clone();
            return Some(Got::Cursor(p.contents.clone()));
        }
        if let Some(p) = p.get::<ClientboundSetPlayerInventory>() {
            // 41 以后是饰品栏，这里不看
            if let Some(s) = self.own.get_mut(p.slot as usize) {
                *s = p.contents.clone();
            }
            return Some(Got::Own(p.slot, p.contents.clone()));
        }
        let p = p.get::<ClientboundSetHeldSlot>()?;
        self.selected = p.slot;
        Some(Got::Held(p.slot))
    }

    /// 和轮到的这个人逐格相同。
    fn check(&self, g: &Game) {
        let wire = |s: Slot| s.map_or(ItemStack::EMPTY, |s| stack::write(&s));
        assert_eq!(self.id, g.menu.id, "容器编号");
        assert_eq!(self.layout, g.menu.slots, "容器有哪些格子");
        for (i, &r) in self.layout.iter().enumerate() {
            assert_eq!(*self.slot(i), wire(g.menu.get(&g.inv, r)), "容器第 {i} 格 {r:?}");
        }
        assert_eq!(self.carried, wire(g.inv.carried.clone()), "鼠标上的");
        if self.id != 0 {
            assert_eq!(self.data, g.menu.data, "数值");
        }
        for (k, s) in g.inv.items.iter().chain(&g.inv.armor).chain([&g.inv.offhand]).enumerate() {
            assert_eq!(self.own[k], wire(s.clone()), "背包第 {k} 格");
        }
        assert_eq!(self.selected, g.inv.selected as i32, "快捷栏第几格");
    }
}

/// 只有整份内容和四个数值，没有别的。
#[track_caller]
fn assert_whole(got: &[Got]) {
    assert!(matches!(got.first(), Some(Got::Content { .. })), "先是整份内容：{got:?}");
    let data: Vec<i16> = got[1..].iter().map(|g| if let Got::Data(id, _) = g { *id } else { panic!("多发了 {g:?}") }).collect();
    assert_eq!(data, [0, 1, 2, 3], "然后是全部数值");
}

// ---------------- 几个人的世界 ----------------

struct Person {
    /// 在 `Game` 里的编号。
    id: u32,
    c: ClientConnection,
    view: View,
    /// 上一次收发收到的背包、容器的包，按次序。
    got: Vec<Got>,
}

struct Room {
    g: Game,
    w: Flat,
    s: Server,
    people: Vec<Person>,
}

impl Room {
    /// 甲一个人，已经同步过一次。
    fn new(mode: GameMode) -> Room {
        let mut g = Game::new(FEET, mode);
        g.player.on_ground = true;
        g.spawned = true;
        let s = Server::new(Listener::memory(ServerConfig::new(HANDSHAKE_VERSION)), ServerOptions::default()).unwrap_or_else(|e| panic!("服务端建不起来：{e}"));
        let mut r = Room { g, w: Flat::default(), s, people: Vec::new() };
        r.enter("Alice", mode);
        r
    }

    /// 甲、乙两个人。
    fn two() -> Room {
        let mut r = Room::new(GameMode::Survival);
        r.enter("Bob", GameMode::Survival);
        r
    }

    /// 经内存连接进来一个人；头一个就是 `Game` 里已经有的那个。
    fn enter(&mut self, name: &str, mode: GameMode) {
        let connection = self.s.listener().listener().connect_local(ClientConfig::new(HANDSHAKE_VERSION)).unwrap_or_else(|e| panic!("{name} 连不上：{e}"));
        let protocols = Protocols::game(Arc::default()).unwrap_or_else(|e| panic!("包表建不起来：{e}"));
        let mut c = ClientConnection::new(connection, protocols, ClientOptions::new(name));
        let mut joined = false;
        for _ in 0..64 {
            self.s.receive(&mut self.g, &mut EmbeddedHooks);
            c.tick(&mut ());
            c.process(&mut joined, |joined: &mut bool, e| match e {
                ClientEvent::Joined { .. } => *joined = true,
                ClientEvent::Disconnected { reason, .. } => panic!("进不来：{reason}"),
                _ => {}
            });
            if joined && self.s.players.len() > self.people.len() {
                break;
            }
        }
        assert!(joined && self.s.players.len() == self.people.len() + 1, "{name} 没进游戏");

        let me = Me::new(name, GameProfile::offline(name).id.0);
        let id = if self.people.is_empty() {
            self.g.set_me(me);
            PLAYER
        } else {
            let mut s = Someone::new(me, mode);
            s.player = Player::new(FEET + DVec3::X * self.people.len() as f64, mode);
            s.player.on_ground = true;
            s.spawned = true;
            self.g.join(s)
        };
        let p = self.s.players.last_mut().expect("刚进来的");
        assert_eq!(p.profile.name, name);
        p.id = Some(id);
        self.people.push(Person { id, c, view: View::new(), got: Vec::new() });
        self.tick();
    }

    /// 走一刻，照专用服务器的次序：收、办、走、打开右键点的容器、发。
    fn tick(&mut self) {
        self.tick_observing(|_| {});
    }

    fn tick_observing(&mut self, observe: impl FnMut(&Received)) {
        self.s.receive(&mut self.g, &mut EmbeddedHooks);
        self.s.requests(&mut self.g, &mut self.w);
        let round = self.g.tick_all(&mut self.w, &mut [] as &mut [(u32, NoHost)]);
        server::action::opened(&mut self.g, &mut self.w, &round);
        self.s.chat(&mut self.g);
        self.s.send(&mut self.g);
        self.collect(observe);
    }

    /// 两刻之间收发一次，不走刻。
    fn pump(&mut self) {
        let ticks = self.g.ticks;
        self.s.receive(&mut self.g, &mut EmbeddedHooks);
        self.s.requests(&mut self.g, &mut self.w);
        self.s.chat(&mut self.g);
        self.s.send_changes(&mut self.g);
        self.collect(|_| {});
        assert_eq!(self.g.ticks, ticks, "没有走刻");
    }

    fn collect(&mut self, mut observe: impl FnMut(&Received)) {
        for p in &mut self.people {
            p.c.tick(&mut ());
            let mut list = Vec::new();
            p.c.process(&mut list, |list: &mut Vec<Received>, e| match e {
                ClientEvent::Packet(p) => list.push(p),
                ClientEvent::Bundle(all) => list.extend(all),
                ClientEvent::Disconnected { reason, .. } => panic!("断开了：{reason}"),
                _ => {}
            });
            p.got = list.iter().inspect(|r| observe(r)).filter_map(|r| p.view.take(r)).collect();
        }
    }

    /// 每个人那边都和服务端逐格相同。
    #[track_caller]
    fn same(&mut self) {
        for p in &self.people {
            self.g.as_player(p.id, |g| p.view.check(g)).expect("应在场");
        }
    }

    /// 换到这个人身上做点什么。
    fn on<R>(&mut self, who: usize, f: impl FnOnce(&mut Game, &mut Flat) -> R) -> R {
        let (id, w) = (self.people[who].id, &mut self.w);
        self.g.as_player(id, |g| f(g, w)).expect("应在场")
    }

    /// 放下一个有格子的方块，里面先放好 `items`。已经有的整个换掉。
    fn put(&mut self, at: IVec3, name: &str, items: &[(usize, Slot)]) {
        let id = world::id_of(name).unwrap_or_else(|| panic!("应有 {name}"));
        self.w.apply(&[(at.to_array(), id)]);
        let mut all = vec![None; sim::level::slot_count(id)];
        items.iter().for_each(|(i, s)| all[*i] = s.clone());
        self.g.lv.restore(at, kind(id), BlockEntity { items: all, ..Default::default() });
    }

    /// 打开以后走一刻，包已经收到了。
    fn open(&mut self, who: usize, menu: Menu) {
        self.on(who, |g, w| {
            let p = menu.pos();
            let state = w.block(p.x, p.y, p.z);
            g.open_menu(menu, state, w);
        });
        self.tick();
        assert_ne!(self.people[who].view.id, 0, "前提：打开了");
    }

    fn boxed(&self, at: IVec3) -> &[Slot] {
        &self.g.lv.entities[&at].items
    }

    fn send<T: std::any::Any + Send + Sync>(&self, who: usize, packet: T) {
        self.people[who].c.send(packet).unwrap_or_else(|e| panic!("发不出去：{e:?}"));
    }

    /// 左键点一格。
    fn click(&self, who: usize, container_id: i32, state_id: i32, slot_num: i16) {
        let (container_input, carried_item) = (ContainerInput::Pickup, ItemStack::EMPTY);
        self.send(who, ServerboundContainerClick { container_id, state_id, slot_num, button_num: 0, container_input, changed_slots: Vec::new(), carried_item });
    }

    /// 左键点开着的容器的一格，编号都是对的。
    fn left(&self, who: usize, slot: i16) {
        let v = &self.people[who].view;
        self.click(who, v.id, v.state_id, slot);
    }

    /// 再走两刻，谁也没有断开。
    #[track_caller]
    fn stays(&mut self) {
        self.tick();
        self.tick();
        assert_eq!(self.s.players.len(), self.people.len(), "有人断开了");
        assert!(self.people.iter().all(|p| p.c.closed().is_none()), "有人断开了");
    }
}

/// 生存模式，开着一个第 0 格有 64 个石头的箱子。
fn stone_chest() -> Room {
    let mut r = Room::new(GameMode::Survival);
    r.put(AT, "chest", &[(0, st("stone", 64))]);
    r.open(A, chest(AT));
    r.same();
    r
}

// ---------------- 背包经包同步 ----------------

// net-inventory / 背包经包同步 / 捡起东西（发什么；图标的弹跳在 client 测）
#[test]
fn 捡起东西() {
    let mut r = Room::new(GameMode::Survival);
    r.g.drops.spawn_item(FEET, DVec3::ZERO, st("stone", 3).unwrap(), 0);
    let mut all = Vec::new();
    for _ in 0..10 {
        r.tick();
        r.same();
        all.append(&mut r.people[A].got);
    }
    assert_eq!(r.g.inv.items[0], st("stone", 3), "前提：捡起来了");
    // 自己的物品栏里快捷栏从第 36 格起
    assert_eq!(all, [Got::Slot(36, item("stone", 3))], "只发这一格");
}

// net-inventory / 背包经包同步 / 没有变
#[test]
fn 没有变() {
    let mut r = Room::new(GameMode::Survival);
    r.g.inv.items[4] = st("stone", 7);
    r.tick();
    r.put(AT, "chest", &[(0, st("stone", 64))]);
    // 先是没开容器，再是开着箱子
    for open in [false, true] {
        if open {
            r.open(A, chest(AT));
        }
        for i in 0..100 {
            r.tick();
            assert_eq!(r.people[A].got, [], "开着箱子 = {open}，第 {i} 刻");
        }
        r.same();
    }
}

// net-inventory / 背包经包同步 / 开着箱子时护甲变了
#[test]
fn 开着箱子时护甲变了() {
    let mut r = Room::new(GameMode::Survival);
    r.g.inv.armor[2] = st("elytra", 1);
    r.tick();
    r.put(AT, "chest", &[]);
    r.open(A, chest(AT));
    r.same();
    assert_eq!(r.people[A].view.own[38], item("elytra", 1), "前提：他那边穿着");
    r.g.inv.armor[2] = None;
    r.tick();
    assert_eq!(r.people[A].got, [Got::Own(38, ItemStack::EMPTY)]);
    r.same();
}

// net-inventory / 背包经包同步 / 死亡和重生
#[test]
fn 死亡和重生() {
    let mut r = Room::new(GameMode::Survival);
    let inv = &mut r.g.inv;
    (inv.items[0], inv.items[20]) = (st("stone", 5), st("dirt", 6));
    (inv.armor[2], inv.offhand, inv.selected) = (st("elytra", 1), st("torch", 3), 3);
    r.tick();
    r.same();
    assert_eq!(r.people[A].view.own.iter().filter(|s| !s.is_empty()).count(), 4, "前提：他那边四样都有");

    r.g.player.hurt(Cause::Void, 99.0);
    assert!(!r.g.player.alive(), "前提：死了");
    r.tick();
    let empty = |i| Got::Slot(i, ItemStack::EMPTY);
    // 胸甲第 6 格，背包第 20 格就是第 20 格，快捷栏第 0 格是第 36 格，副手第 45 格
    assert_eq!(r.people[A].got, [empty(6), empty(20), empty(36), empty(45)], "死的那一刻都掉出去");
    r.same();

    r.g.respawn();
    r.tick();
    assert!(r.g.player.alive(), "前提：重生了");
    assert_eq!(r.people[A].got, [Got::Held(0)], "格子早就空了，只有选中的变回第 0 格");
    let v = &r.people[A].view;
    assert!(v.own.iter().chain(&v.slots).all(ItemStack::is_empty) && v.carried.is_empty(), "背包、护甲、副手都是空的");
    r.same();
}

// ---------------- 开着的容器经包同步 ----------------

// net-inventory / 开着的容器经包同步 / 打开箱子（两件大容器随全量同步送到）
#[test]
fn 全量同步送到两个大容器和鼠标上的物品() {
    const MIB: usize = 1 << 20;
    let mut r = Room::new(GameMode::Survival);
    let boxes = ["rmc-review1-full-left-", "rmc-review1-full-right-"].map(|prefix| {
        let title = format!("{prefix}{}", "名".repeat(8 << 10));
        let inside = st("stick", 1).unwrap().with_title(Name::new(&title));
        let boxed = st("shulker_box", 1).unwrap().with_contents(vec![Some(inside); 192]);
        let mut out = FriendlyByteBuf::new();
        ITEM_STACK.encode(&mut out, &stack::write(&boxed)).expect("单件容器应当能编码");
        let len = out.into_vec().len();
        assert!(10 * len > 42 * MIB && len < 8 * MIB, "前提：单件大于 4.2 MiB 且放得进一条消息，实际 {len} 字节");
        boxed
    });
    let carried = st("torch", 3);
    r.g.inv.items[9] = Some(boxes[0].clone());
    r.g.inv.items[10] = Some(boxes[1].clone());
    r.g.inv.carried = carried.clone();
    r.put(AT, "chest", &[]);
    r.on(A, |g, w| g.open_menu(chest(AT), w.block(AT.x, AT.y, AT.z), w));

    let protocols = Protocols::game(Arc::default()).expect("包表建得起来");
    let play = protocols.get(ConnectionProtocol::Play, PacketFlow::Clientbound).bind(None);
    let mut view = View::new();
    let mut opened_chest = false;
    let mut full = false;
    let mut observe = |p: &Received| {
        if p.is::<ClientboundAdvancedOpenScreen>()
            || p.is::<ClientboundContainerSetContent>()
            || p.is::<ClientboundContainerSetSlot>()
            || p.is::<ClientboundSetPlayerInventory>()
            || p.is::<ClientboundSetCursorItem>()
        {
            let bytes = play.encode(&*p.packet).expect("收到的物品栏包应当能编码");
            assert!(bytes.len() <= 8 * MIB, "物品栏包有 {} 字节，超过 8 MiB", bytes.len());
            let packet = play.decode(&bytes).expect("物品栏包应当能解码");
            match view.take(&packet) {
                Some(Got::Open { menu, .. }) => opened_chest = menu == chest(AT),
                Some(Got::Content { .. }) => full |= opened_chest,
                _ => {}
            }
        }
    };

    let to = r.s.players[A].connection.clone();
    assert_eq!(to.queued_bytes(), 0, "前提：打开箱子前发送队列为空");
    let ticks = r.g.ticks;
    // 只走一刻来生成这批包。打开包先占住接收队列，两条大包各要等队列空了才能进入。
    r.tick_observing(&mut observe);
    assert!(matches!(r.people[A].got.as_slice(), [Got::Open { menu, .. }] if *menu == chest(AT)), "第一次只收到打开箱子的包");
    assert_eq!(to.transport().stats().queued_bytes, 0, "打开包读完后接收队列为空");
    assert!(to.queued_bytes() > 8 * MIB, "两条大包都应已在发送队列里");

    // 只推进连接，把已排队的包交给内存传输层。
    r.s.listener_mut().tick(&mut EmbeddedHooks);
    assert!(to.transport().stats().queued_bytes > 4 * MIB, "全量包应独占接收队列");
    r.collect(&mut observe);
    assert!(matches!(r.people[A].got.as_slice(), [Got::Content { .. }]), "第一次冲刷只送到全量包");
    let snapshot = &r.people[A].view;
    assert!(!snapshot.own[9].is_empty() && snapshot.own[10].is_empty(), "全量包只带第一件大容器");
    assert_eq!(snapshot.carried, item("torch", 3), "全量包已经带上鼠标物品");
    assert_eq!(to.transport().stats().queued_bytes, 0, "全量包读完后接收队列为空");
    assert!(to.queued_bytes() > 4 * MIB, "第二件大容器仍在发送队列里");

    r.s.listener_mut().tick(&mut EmbeddedHooks);
    assert!(to.transport().stats().queued_bytes > 4 * MIB, "单格补发包应独占接收队列");
    r.collect(&mut observe);
    let person = &r.people[A];
    assert!(matches!(person.got.as_slice(), [Got::Slot(i, _)] if person.view.layout[*i as usize] == SlotRef::Inv(10)), "第二次冲刷只补发背包第 10 格");
    let queued = to.queued_bytes();
    assert!(queued > 0 && queued <= 4 * MIB, "单格补发后只剩小包排队，实际 {queued} 字节");

    r.s.listener_mut().tick(&mut EmbeddedHooks);
    r.collect(&mut observe);
    assert!(matches!(r.people[A].got.as_slice(), [Got::Data(0, _), Got::Data(1, _), Got::Data(2, _), Got::Data(3, _)]), "第三次冲刷按序送到四个容器数值");
    assert_eq!(to.queued_bytes(), 0, "这批包已全部送到，队列为空");
    assert_eq!(r.g.ticks, ticks + 1, "整批同步只走了一刻");
    assert!(full && view.id != 0, "打开箱子时应收到全量物品栏同步");
    for (slot, want) in [9, 10].into_iter().zip(boxes) {
        assert_eq!(stack::read(&view.own[slot]).expect("背包里的容器应当能还原"), Some(want), "背包第 {slot} 格");
    }
    assert_eq!(stack::read(&view.carried).expect("鼠标上的物品应当能还原"), carried);
    r.stays();
}

/// 用同一份名字造出需要在线上展开的容器。
fn box_with_titles(slots: usize, title_chars: usize) -> Stack {
    let title = "名".repeat(title_chars);
    let inside = st("stick", 1).expect("应有木棍").with_title(Name::new(&title));
    st("shulker_box", 1).expect("应有潜影盒").with_contents(vec![Some(inside); slots])
}

// net-inventory / 背包经包同步 / 饰品页的全量包放不下时补回已同步的饰品
#[test]
fn 全量包放不下时补回已同步的饰品() {
    use sim::hooks::{Env, ModDef, SlotTable, SlotType, build};

    const EXTRA_SLOT: i32 = 64;
    const MIB: usize = 1 << 20;
    let mut r = Room::new(GameMode::Survival);
    let rings = ModDef { id: "rmc_test_overflow_rings", deps: &[], init: |r| r.player_slots(SlotType::new("ring").fits(|id| id == STONE)) };
    r.g.lv.set_hooks(Arc::new(build(&[&rings], &Env::default()).expect("应当能登记饰品格")));
    r.g.inv.extra.install(&SlotTable::of(&r.g.lv.hooks));
    r.g.open_own();
    r.g.inv.extra.slots[0] = st("stone", 1);
    let accessory = item("stone", 1);
    r.tick();
    assert!(r.people[A].got.iter().any(|p| matches!(p, Got::Own(EXTRA_SLOT, s) if *s == accessory)), "前提：翻页前已同步饰品");

    let boxed = box_with_titles(192, 8 << 10);
    let size = stack::encode(&stack::write(&boxed)).len();
    assert!((4 * MIB..5 * MIB).contains(&size), "前提：全量包只能放下一件大容器，单件有 {size} 字节");
    r.g.inv.items[9] = Some(boxed.clone());
    r.g.inv.items[10] = Some(boxed);
    r.on(A, |g, w| {
        g.act(Action::Ui(UiAct::View { creative: false, worn: true }), w);
    });
    let index = |slot| r.g.menu.slots.iter().position(|&s| s == slot).expect("饰品页应有这一格");
    let (first, second, extra) = (index(SlotRef::Inv(9)), index(SlotRef::Inv(10)), index(SlotRef::Extra(0)));
    assert!(first < second && second < extra, "前提：饰品格排在第二件大容器之后");
    r.people[A].view.switch(0, r.g.menu.slots.clone());

    let mut received = accessory.clone();
    let mut saw_full = false;
    for _ in 0..8 {
        r.tick();
        for p in &r.people[A].got {
            match p {
                Got::Content { id: 0, items, .. } => {
                    assert!(!items[first].is_empty() && items[second].is_empty(), "前提：全量包在第二件大容器处截断");
                    received = items[extra].clone();
                    saw_full = true;
                }
                Got::Slot(i, s) if *i as usize == extra => received = s.clone(),
                Got::Own(EXTRA_SLOT, s) => received = s.clone(),
                _ => {}
            }
        }
        if saw_full && received == accessory {
            break;
        }
    }
    assert!(saw_full, "翻到饰品页应收到全量包");
    assert_eq!(received, accessory, "截断后的饰品格应恢复到已同步的内容");
}

// net-inventory / 背包经包同步 / 全量包越过积压线后饰品改回原值
#[test]
fn 全量包越过积压线后饰品改回原值() {
    use sim::hooks::{Env, ModDef, SlotTable, SlotType, build};

    const EXTRA_SLOT: i32 = 64;
    const BUSY: usize = 16 << 20;
    let mut r = Room::new(GameMode::Survival);
    let rings = ModDef { id: "rmc_test_busy_rings", deps: &[], init: |r| r.player_slots(SlotType::new("ring").fits(|id| id == STONE)) };
    r.g.lv.set_hooks(Arc::new(build(&[&rings], &Env::default()).expect("应当能登记饰品格")));
    r.g.inv.extra.install(&SlotTable::of(&r.g.lv.hooks));
    r.g.open_own();
    let original = st("stone", 1);
    let changed = st("stone", 2);
    r.g.inv.extra.slots[0] = original.clone();
    r.tick();
    let original_wire = item("stone", 1);
    let changed_wire = item("stone", 2);
    assert!(r.people[A].got.iter().any(|p| matches!(p, Got::Own(EXTRA_SLOT, s) if *s == original_wire)), "前提：客户端已经收到原饰品");

    let to = r.s.players[A].connection.clone();
    let boxed = box_with_titles(192, 8 << 10);
    let filler = stack::write(&boxed);
    let size = stack::encode(&filler).len();
    for _ in 0..3 {
        to.send(ClientboundSetCursorItem { contents: filler.clone() }).expect("应当能预填发送队列");
    }
    let preload = to.queued_bytes();
    assert!((BUSY.saturating_sub(size)..BUSY).contains(&preload), "前提：只差一件大物品就到积压线，已排 {preload} 字节");

    r.g.inv.extra.slots[0] = changed;
    r.g.inv.items[9] = Some(boxed);
    r.on(A, |g, w| {
        g.act(Action::Ui(UiAct::View { creative: false, worn: true }), w);
    });
    let layout = r.g.menu.slots.clone();
    let extra = layout.iter().position(|&s| s == SlotRef::Extra(0)).expect("饰品页应有这一格");
    r.people[A].view.switch(0, layout);
    r.s.send(&mut r.g);
    let queued = to.queued_bytes();
    assert!((BUSY..=BUSY + size + (64 << 10)).contains(&queued), "前提：全量包越过积压线，实际排队 {queued} 字节");
    r.g.inv.extra.slots[0] = original;

    let observe = |got: &[Got], received: &mut ItemStack| {
        let mut full = false;
        for p in got {
            match p {
                Got::Content { items, .. } => {
                    *received = items[extra].clone();
                    full |= *received == changed_wire;
                }
                Got::Slot(i, s) if *i as usize == extra => *received = s.clone(),
                Got::Own(EXTRA_SLOT, s) => *received = s.clone(),
                _ => {}
            }
        }
        full
    };
    let mut received = original_wire.clone();
    let mut saw_full = false;
    // 只冲刷已排队的包，确认全量包确实把客户端改成了第二个值。
    for _ in 0..8 {
        r.s.listener_mut().tick(&mut EmbeddedHooks);
        r.collect(|_| {});
        saw_full |= observe(&r.people[A].got, &mut received);
        if to.queued_bytes() == 0 {
            break;
        }
    }
    assert_eq!(to.queued_bytes(), 0, "应当排空这批包");
    assert!(saw_full && received == changed_wire, "前提：全量包已经把客户端改成第二个饰品");
    for _ in 0..4 {
        r.s.receive(&mut r.g, &mut EmbeddedHooks);
        r.s.send(&mut r.g);
        r.collect(|_| {});
        observe(&r.people[A].got, &mut received);
        if received == original_wire {
            break;
        }
    }
    assert_eq!(received, original_wire, "排空后应当把客户端的饰品改回原值");
}

// net-inventory / 背包经包同步 / 接收停住时全量和增量包都按物品字节计账
#[test]
fn 接收停住时物品组件计入排队字节() {
    let mut r = Room::new(GameMode::Survival);
    let boxed = box_with_titles(8, 4 << 10);
    let payload: usize = stack::write(&boxed).components.iter().map(|(_, bytes)| bytes.len()).sum();
    assert!(payload > 64 << 10, "前提：组件远大于包头和格子号");
    r.put(AT, "chest", &[(0, Some(boxed.clone()))]);
    r.g.inv.carried = Some(boxed.clone());
    r.on(A, |g, w| g.open_menu(chest(AT), w.block(AT.x, AT.y, AT.z), w));
    let to = r.s.players[A].connection.clone();

    // 先只推进发送方，计量之后再让对端读取。
    let check = |r: &mut Room, what: &str, copies: usize| {
        let before = to.queued_bytes();
        r.s.send(&mut r.g);
        let added = to.queued_bytes().saturating_sub(before);
        assert!(added >= copies * payload, "{what}排队只记了 {added} 字节，应至少计入 {} 字节组件", copies * payload);
        r.collect(|_| {});
        r.same();
    };
    check(&mut r, "全量的格子和鼠标", 2);
    r.g.inv.items[9] = Some(boxed.clone());
    check(&mut r, "单格增量", 1);
    r.g.inv.offhand = Some(boxed.clone());
    check(&mut r, "界面外的背包格增量", 1);
    r.g.inv.carried = Some(boxed.with_title(Name::new("换名后")));
    check(&mut r, "鼠标增量", 1);
}

// net-inventory / 开着的容器经包同步 / 接收停住时分批补发全量包放不下的物品
#[test]
fn 接收停住时大容器按队列余量补发() {
    const MIB: usize = 1 << 20;
    const BOXES: usize = 5;
    let mut r = Room::new(GameMode::Survival);
    let boxed = box_with_titles(192, 8 << 10);
    let mut out = FriendlyByteBuf::new();
    ITEM_STACK.encode(&mut out, &stack::write(&boxed)).expect("前提：单件大容器能编码");
    let size = out.len();
    drop(out);
    assert!((4 * MIB + 1..5 * MIB).contains(&size), "前提：一条消息只装得下一件，4 MiB 接收队列也只能单独收一件，实际 {size} 字节");
    let slots: Vec<_> = (0..BOXES).map(|i| (i, Some(boxed.clone()))).collect();
    r.put(AT, "chest", &slots);
    r.on(A, |g, w| g.open_menu(chest(AT), w.block(AT.x, AT.y, AT.z), w));
    let to = r.s.players[A].connection.clone();

    // 两层队列合计达到 16 MiB 时应暂停补发。给越线的一件及包头留出余量。
    let bound = 16 * MIB + size + (64 << 10);
    assert!(BOXES * size > bound, "前提：一次展开所有格子会超过排队上界");
    for _ in 0..BOXES {
        r.s.receive(&mut r.g, &mut EmbeddedHooks);
        r.s.send(&mut r.g);
        let queued = to.queued_bytes();
        assert!(queued <= bound, "接收方停住时排了 {queued} 字节，上界是 {bound} 字节");
    }
    r.collect(|_| {});
    let received = |r: &Room| (0..BOXES).filter(|&i| !r.people[A].view.slot(i).is_empty()).count();
    assert!(received(&r) <= 1, "发送端未再推进就读到了多件大容器，接收队列容量被绕过");
    for _ in 0..=2 * BOXES {
        if received(&r) == BOXES {
            break;
        }
        r.tick();
    }
    assert_eq!(received(&r), BOXES, "恢复接收后，所有延期的格子都应到齐");
    r.same();
    r.stays();
}

// item-data / 没有物品拿着就释放 / 客户端看过又没了（全量同步后增量清空）
#[test]
fn 全量同步后增量清空释放名字() {
    let chest_title = "rmc-review1-full-then-clear-chest";
    let player_title = "rmc-review1-full-then-clear-player";
    for title in [chest_title, player_title] {
        assert!(!sim::item::is_title_registered(title), "前提：名字 {title} 还没用过");
    }
    let mut r = Room::new(GameMode::Survival);
    let named_stick = |title| Some(st("stick", 1).unwrap().with_title(Name::new(title)));
    r.put(AT, "chest", &[(0, named_stick(chest_title))]);
    r.g.inv.items[9] = named_stick(player_title);
    r.open(A, chest(AT));

    let person = &r.people[A];
    assert_whole(&person.got[1..]);
    let Got::Content { items, .. } = &person.got[1] else { unreachable!("上面查过全量内容") };
    let player_menu_slot = person.view.layout.iter().position(|slot| *slot == SlotRef::Inv(9)).expect("箱子界面应包含背包第 9 格");
    let open_id = person.view.id;
    for (slot, title) in [(0, chest_title), (player_menu_slot, player_title)] {
        assert_eq!(person.view.slot(slot), &items[slot], "全量内容应写入客户端第 {slot} 格");
        let shown = stack::read(&items[slot]).expect("应当能还原全量同步里的物品").expect("全量同步的格子里应有物品");
        assert_eq!(shown.title().as_str(), title, "全量同步的第 {slot} 格");
        assert!(sim::item::is_title_registered(title), "物品还活着时应查得到名字 {title}");
    }

    r.g.lv.entities.get_mut(&AT).expect("箱子还在").items[0] = None;
    r.g.inv.items[9] = None;
    r.tick();

    let person = &r.people[A];
    assert_eq!(person.view.id, open_id, "增量更新后箱子还开着");
    assert_eq!(
        person.got,
        [Got::Slot(0, ItemStack::EMPTY), Got::Slot(player_menu_slot as i16, ItemStack::EMPTY)],
        "只增量清掉箱子第 0 格和背包第 9 格"
    );
    for (slot, title) in [(&person.view.slots[0], chest_title), (&person.view.own[9], player_title)] {
        assert!(stack::read(slot).expect("应当能读到清空后的格子").is_none(), "客户端原来放着 {title} 的格子已空");
        assert!(!sim::item::is_title_registered(title), "箱子还开着时，清空的物品名 {title} 应当释放");
    }
}

// net-inventory / 开着的容器经包同步 / 打开箱子（没起名的标题是空的，客户端照方块的名字写）
#[test]
fn 打开箱子() {
    for name in ["", "宝箱"] {
        let mut r = Room::new(GameMode::Survival);
        (r.g.inv.items[0], r.g.inv.items[9]) = (st("torch", 2), st("dirt", 6));
        r.tick();
        r.put(AT, "chest", &[(0, st("stone", 64)), (26, st("diamond", 3))]);
        r.g.lv.entities.get_mut(&AT).expect("刚放的").title = Name::new(name);
        r.open(A, chest(AT));

        let got = &r.people[A].got;
        let state = world::id_of("chest").unwrap();
        assert_eq!(got[0], Got::Open { id: r.g.menu.id, title: Component::literal(name), menu: chest(AT), state });
        assert_whole(&got[1..]);
        let Got::Content { items, .. } = &got[1] else { unreachable!("上面查过") };
        assert_eq!(items.len(), 63);
        // 箱子 27 格，背包 27 格，快捷栏 9 格
        let filled: Vec<_> = items.iter().enumerate().filter(|(_, s)| !s.is_empty()).map(|(i, s)| (i, s.clone())).collect();
        assert_eq!(filled, [(0, item("stone", 64)), (26, item("diamond", 3)), (27, item("dirt", 6)), (54, item("torch", 2))]);
        r.same();
    }
}

// net-inventory / 开着的容器经包同步 / 别人往里放
#[test]
fn 别人往里放() {
    let mut r = Room::two();
    r.put(AT, "chest", &[]);
    r.open(A, chest(AT));
    r.open(B, chest(AT));
    r.g.inv.carried = st("stone", 1);
    r.tick();
    r.same();
    assert_eq!(r.people[A].view.carried, item("stone", 1), "前提：甲手上有 1 个石头");

    r.left(A, 5);
    r.tick();
    assert_eq!(r.people[B].got, [Got::Slot(5, item("stone", 1))], "乙这一刻只收到这一格");
    assert_eq!(r.people[A].got, [Got::Slot(5, item("stone", 1)), Got::Cursor(ItemStack::EMPTY)]);
    assert_eq!(r.people[A].view.slot(5), r.people[B].view.slot(5));
    assert_eq!(r.boxed(AT)[5], st("stone", 1));
    r.same();
}

// net-inventory / 开着的容器经包同步 / 熔炉在烧
#[test]
fn 熔炉在烧() {
    let mut r = Room::new(GameMode::Survival);
    r.put(AT, "furnace", &[]);
    r.open(A, Menu::Furnace(AT));
    r.same();
    // 打开以后才放进去，头一刻就是第 1 刻。放进原来那个炉子里：换一个炉子界面就关了
    let items = &mut r.g.lv.entities.get_mut(&AT).unwrap().items;
    (items[0], items[1]) = (st("iron_ore", 1), st("coal", 1));
    for i in 1..=200 {
        r.tick();
        r.same();
        let (got, data) = (&r.people[A].got, r.g.menu.data);
        assert!(data[0] > 0, "第 {i} 刻：前提：烧着");
        if i < 200 {
            assert_eq!(data[2], i, "前提：箭头每刻走一格");
            assert!(r.people[A].view.slot(2).is_empty(), "第 {i} 刻：还没烧好");
        }
        if (2..200).contains(&i) {
            assert_eq!(*got, [Got::Data(0, data[0]), Got::Data(2, data[2])], "第 {i} 刻：只发火焰和箭头");
        }
    }
    assert!(r.people[A].got.contains(&Got::Slot(2, item("iron_ingot", 1))), "第 200 刻烧好：{:?}", r.people[A].got);
    assert_eq!(*r.people[A].view.slot(2), item("iron_ingot", 1));
}

// net-inventory / 开着的容器经包同步 / 容器没了
#[test]
fn 容器没了() {
    let mut r = stone_chest();
    let id = r.people[A].view.id;
    let block = r.w.block(AT.x, AT.y, AT.z);
    edit(&mut r.w, &mut r.g.lv, |e| e.destroy(AT, block, None, false));
    assert_eq!(r.w.block(AT.x, AT.y, AT.z), AIR, "前提：挖掉了");
    r.tick();
    let got = &r.people[A].got;
    assert_eq!(got[0], Got::Close(id));
    assert_eq!(got.iter().filter(|g| matches!(g, Got::Close(_))).count(), 1, "只关一次：{got:?}");
    assert!(!got.iter().any(|g| matches!(g, Got::Open { .. })), "没有打开别的：{got:?}");
    assert_eq!(r.g.menu.menu, None);
    r.same();
}

// net-inventory / 开着的容器经包同步 / 需求正文：打开时带的数据两边读写一样，不对的是错误，不能崩
#[test]
fn 打开时带的数据读写一样() {
    let q = AT + IVec3::X;
    let state = world::id_of("chest").unwrap();
    let menus = [
        Menu::Chest(AT, None),
        Menu::Chest(AT, Some(q)),
        Menu::Chest(HERE, None),
        Menu::Ender(AT),
        Menu::Furnace(AT),
        Menu::Craft(HERE),
        Menu::Cutter(AT),
        Menu::Hopper(AT),
        Menu::Dispenser(AT),
        Menu::Crafter(AT),
        Menu::Anvil(AT),
        Menu::Device(IVec3::new(-30_000_000, -64, 29_999_999)),
        Menu::Mod(AT, MenuKey::from_index(300)),
        Menu::Entity(70_000, MenuKey::from_index(300)),
        // 点到的方块就是包里的那个
        Menu::Block(AT, MenuKey::from_index(300), state),
    ];
    use SlotRef::*;
    let slots = [Inv(0), Inv(35), Armor(3), Offhand, Craft(8), Result, Box(0), Box(500), Show, Extra(MAX_EXTRA - 1)];
    for menu in menus {
        for slots in [&slots[..], &[]] {
            let data = write_menu(&menu, state, slots).unwrap_or_else(|| panic!("{menu:?} 应是容器"));
            assert_eq!(read_menu(&data).unwrap_or_else(|e| panic!("{menu:?}：{e:?}")), (menu, state, slots.to_vec()));
            for n in 0..data.len() {
                assert!(read_menu(&data[..n]).is_err(), "{menu:?} 只有前 {n} 个字节");
            }
        }
    }
    assert!(write_menu(&Menu::Sign(AT, false), state, &[]).is_none(), "告示牌不是容器");
    for r in [Grid(0), Bin] {
        assert!(write_menu(&chest(AT), state, &[r]).is_none(), "{r:?} 只有界面用");
    }

    // 编号超出范围的格子
    for r in [Inv(36), Armor(4), Craft(9), Box(MAX_CONTAINER_SLOTS), Extra(MAX_EXTRA)] {
        assert!(read_menu(&write_menu(&chest(AT), state, &[r]).unwrap()).is_err(), "{r:?}");
    }
    let good = write_menu(&chest(AT), state, &[Inv(0)]).unwrap();
    let n = good.len();
    assert_eq!(good[n - 2..], [0, 0], "前提：最后两个字节是哪一种格子、第几格");
    let changed = |f: &dyn Fn(&mut Vec<u8>)| {
        let mut data = good.clone();
        f(&mut data);
        read_menu(&data)
    };
    assert!(changed(&|_| ()).is_ok(), "前提：不改就读得懂");
    assert!(changed(&|d| d[0] = 12).is_ok(), "前提：12 是最后一种");
    assert!(changed(&|d| d[0] = 13).is_err(), "没有这种容器");
    assert!(changed(&|d| d[n - 2] = 8).is_err(), "没有这种格子");
    assert!(changed(&|d| d.splice(n - 1.., [0xFF, 0xFF, 0xFF, 0xFF, 0x0F]).for_each(drop)).is_err(), "第 -1 格");
    let many = vec![Inv(0); MAX_CONTAINER_SLOTS + 1];
    assert!(read_menu(&write_menu(&chest(AT), state, &many).unwrap()).is_err(), "格子太多");
    let unknown = world::blocks::reg().states.len() as BlockId;
    assert!(read_menu(&write_menu(&chest(AT), unknown, &[]).unwrap()).is_err(), "没有这个方块");
}

// net-inventory / 开着的容器经包同步 / 需求正文：打开容器（专用服务器上没有界面，右键点开的由服务端打开，design.md D2）
#[test]
fn 专用服务器上右键打开箱子() {
    let mut r = Room::two();
    r.put(AT, "chest", &[(0, st("stone", 64))]);
    let hit = BlockHit { pos: AT, normal: -IVec3::Z, point: AT.as_dvec3() + DVec3::new(0.5, 0.5, 0.0625), inside: false };
    r.on(B, |g, w| {
        g.act(Action::UseItemOn { hit }, w);
        assert_eq!(g.menu.menu, None, "前提：点的时候还没有打开");
    });
    r.tick();
    assert!(matches!(r.people[B].got.first(), Some(Got::Open { menu, .. }) if *menu == chest(AT)), "{:?}", r.people[B].got);
    assert_eq!(r.on(B, |g, _| g.menu.menu), Some(chest(AT)));
    assert_eq!(*r.people[B].view.slot(0), item("stone", 64));
    assert_eq!(r.people[A].got, [], "没点的人不打开");
    assert_eq!(r.g.menu.menu, None);
    r.same();
}

// ---------------- 点击由服务端结算 ----------------

// net-inventory / 点击由服务端结算 / 当场看得到（服务端这一半：不走刻就结算、发回来）
#[test]
fn 当场看得到() {
    let mut r = stone_chest();
    r.left(A, 0);
    r.pump();
    assert_eq!(r.people[A].got, [Got::Slot(0, ItemStack::EMPTY), Got::Cursor(item("stone", 64))]);
    assert_eq!((r.boxed(AT)[0].clone(), r.g.inv.carried.clone()), (None, st("stone", 64)));
    r.same();
    r.pump();
    assert_eq!(r.people[A].got, [], "没有再点就不再发");
}

// net-inventory / 点击由服务端结算 / 拒绝写坏的预测物品
#[test]
fn 写坏的预测物品不触发点击() {
    let mut r = stone_chest();
    let mut malformed = item("shulker_box", 1);
    let inside = world::Identifier::of("rust_mc", "inside").expect("组件名合法");
    // 写了有一格，但没有写这一格的物品。
    malformed.components.push((inside, net::Bytes::from_static(&[1])));
    assert!(stack::check(&malformed).is_err(), "前提：预测中的容器内容截断了");

    let v = &r.people[A].view;
    let click = ServerboundContainerClick {
        container_id: v.id,
        state_id: v.state_id,
        slot_num: 0,
        button_num: 0,
        container_input: ContainerInput::Pickup,
        changed_slots: vec![(0, ItemStack::EMPTY)],
        carried_item: item("stone", 64),
    };
    for carried in [false, true] {
        let mut bad = click.clone();
        if carried {
            bad.carried_item = malformed.clone();
        } else {
            bad.changed_slots[0].1 = malformed.clone();
        }
        r.send(A, bad);
        r.pump();
        assert!(r.people[A].got.is_empty(), "坏预测不应触发物品同步，坏的是鼠标上的物品：{carried}");
        assert_eq!((r.boxed(AT)[0].clone(), r.g.inv.carried.clone()), (st("stone", 64), None), "坏预测不应移动石头");
    }
    r.send(A, click);
    r.pump();
    assert_eq!((r.boxed(AT)[0].clone(), r.g.inv.carried.clone()), (None, st("stone", 64)), "同一个点击带合法预测时应当拿起石头");
    r.same();
    r.stays();
}

// net-inventory / 点击由服务端结算 / 编号对不上
#[test]
fn 编号对不上() {
    let mut r = stone_chest();
    let (id, state_id) = (r.people[A].view.id, r.people[A].view.state_id);
    // 0 是自己的物品栏
    for wrong in [0, id + 1, -1] {
        r.click(A, wrong, state_id, 0);
        r.pump();
        assert_eq!(r.people[A].got, [], "{wrong} 号");
        assert_eq!((r.boxed(AT)[0].clone(), r.g.inv.carried.clone()), (st("stone", 64), None), "{wrong} 号");
    }
    r.same();
    r.stays();
}

// net-inventory / 点击由服务端结算 / 格子越界
#[test]
fn 格子越界() {
    let mut r = stone_chest();
    assert_eq!(r.g.menu.slots.len(), 63, "前提：63 个格子");
    // 手上拿着东西：要是当成点在界面外面，会丢出去
    r.g.inv.carried = st("dirt", 5);
    r.tick();
    for slot in [63, i16::MAX, -2, i16::MIN] {
        assert_ne!(slot, OUTSIDE);
        r.left(A, slot);
        r.pump();
        assert_eq!(r.people[A].got, [], "第 {slot} 格");
        assert_eq!((r.boxed(AT)[0].clone(), r.g.inv.carried.clone()), (st("stone", 64), st("dirt", 5)), "第 {slot} 格");
    }
    r.same();
    r.stays();
}

// net-inventory / 点击由服务端结算 / 状态编号旧了
#[test]
fn 状态编号旧了() {
    let mut r = stone_chest();
    let (id, state_id) = (r.people[A].view.id, r.people[A].view.state_id);
    r.click(A, id, state_id - 1, 0);
    r.pump();
    assert_eq!((r.boxed(AT)[0].clone(), r.g.inv.carried.clone()), (None, st("stone", 64)), "照样结算");
    assert_whole(&r.people[A].got);
    r.same();
    // 只重发一次：接着用新的编号点，只发变了的
    r.left(A, 1);
    r.pump();
    assert_eq!(r.people[A].got, [Got::Slot(1, item("stone", 64)), Got::Cursor(ItemStack::EMPTY)]);
    r.same();
    r.stays();
}

// net-inventory / 点击由服务端结算 / 旁观和死了
#[test]
fn 旁观和死了() {
    for dead in [false, true] {
        let mut r = stone_chest();
        if dead {
            r.g.player.hurt(Cause::Void, 99.0);
            assert!(!r.g.player.alive(), "前提：死了");
        } else {
            r.g.player.set_mode(GameMode::Spectator);
        }
        r.left(A, 0);
        r.pump();
        assert_eq!((r.boxed(AT)[0].clone(), r.g.inv.carried.clone()), (st("stone", 64), None), "死了 = {dead}：格子不变");
        assert_whole(&r.people[A].got);
        r.same();
        r.pump();
        assert_eq!(r.people[A].got, [], "死了 = {dead}：只重发一次");
        r.stays();
    }
}

// net-inventory / 点击由服务端结算 / 不是创造模式
#[test]
fn 不是创造模式() {
    let mut r = Room::new(GameMode::Survival);
    r.send(A, ServerboundSetCreativeModeSlot { slot_num: 36, item_stack: item("diamond", 1) });
    r.pump();
    assert!(r.g.inv.items.iter().all(Option::is_none), "背包不变");
    assert_eq!(r.people[A].got, []);
    r.stays();
}

/// 从创造换成 `mode`，服务端还当他开着创造的物品栏：改过的客户端可以一直不说自己关了。
fn left_creative(mode: GameMode) -> Room {
    let mut r = Room::new(GameMode::Creative);
    r.g.menu.turn(true, false);
    r.g.player.set_mode(mode);
    assert!(r.g.menu.creative, "前提：服务端还当他开着创造的物品栏");
    r
}

/// 在开着的容器里点一下，编号都是对的。
fn press(r: &Room, slot_num: i16, button_num: u8, container_input: ContainerInput) {
    let (container_id, state_id) = (r.people[A].view.id, r.people[A].view.state_id);
    r.send(A, ServerboundContainerClick { container_id, state_id, slot_num, button_num: button_num as _, container_input, changed_slots: Vec::new(), carried_item: ItemStack::EMPTY });
}

/// 中键复制看玩家现在的模式（`AbstractContainerMenu.clicked` 的 `hasInfiniteMaterials`）。
#[test]
fn 不是创造模式的中键点不出东西() {
    for (mode, copied) in [(GameMode::Survival, None), (GameMode::Creative, st("stone", 64))] {
        let mut r = left_creative(mode);
        r.g.inv.items[0] = st("stone", 5);
        press(&r, 36, 2, ContainerInput::Clone);
        r.pump();
        assert_eq!((r.g.inv.items[0].clone(), r.g.inv.carried), (st("stone", 5), copied.clone()), "{mode:?}");
        // 箱子里也一样
        r.g.inv.carried = None;
        r.put(AT, "chest", &[(0, st("stone", 5))]);
        r.open(A, chest(AT));
        press(&r, 0, 2, ContainerInput::Clone);
        r.pump();
        assert_eq!((r.boxed(AT)[0].clone(), r.g.inv.carried.clone()), (st("stone", 5), copied), "{mode:?}：箱子里");
        r.stays();
    }
}

/// 中键拖着铺也看玩家现在的模式（`AbstractContainerMenu.isValidQuickcraftType`）。
#[test]
fn 不是创造模式的中键拖不出东西() {
    for (mode, laid) in [(GameMode::Survival, None), (GameMode::Creative, st("stone", 64))] {
        let mut r = left_creative(mode);
        r.g.inv.carried = st("stone", 5);
        // 开头、经过两格、结尾
        for (slot, phase) in [(-999, 0), (37, 1), (38, 1), (-999, 2)] {
            press(&r, slot, phase | 2 << 2, ContainerInput::QuickCraft);
        }
        r.pump();
        assert_eq!([r.g.inv.items[1].clone(), r.g.inv.items[2].clone()], std::array::from_fn::<_, 2, _>(|_| laid.clone()), "{mode:?}");
        r.stays();
    }
}

// net-inventory / 点击由服务端结算 / 不是创造模式（物品的组件只检查、不登记：登记了的不释放，能一直发新的把内存占满）
#[test]
fn 不是创造模式时不登记组件() {
    for mode in [GameMode::Survival, GameMode::Spectator, GameMode::Creative] {
        let creative = mode == GameMode::Creative;
        let mut r = Room::new(mode);
        let text = format!("{{\"minecraft:custom_data\":{{rmc_slot_{mode:?}:1}}}}");
        let mut o = protocol::FriendlyByteBuf::new();
        o.write_utf_max(&text, 1000).unwrap();
        let name = world::Identifier::parse("rust_mc:patch").unwrap();
        let sent = ItemStack { components: vec![(name, o.into_vec().into())], ..item("stone", 1) };
        r.send(A, ServerboundSetCreativeModeSlot { slot_num: 36, item_stack: sent });
        r.pump();
        assert_eq!(r.g.inv.items[0].is_some(), creative, "{mode:?}：创造模式的照样放得进");
        assert_eq!(sim::components::is_registered(&text), creative, "{mode:?}");
        r.stays();
    }
}

// net-id-tables / 装着东西的物品把里面的写在自己身上 / 创造模式放进来的
#[test]
fn 创造模式放进来的潜影盒() {
    let mut r = Room::new(GameMode::Creative);
    let mut slots = vec![None; 27];
    (slots[0], slots[13], slots[26]) = (st("stone", 64), st("diamond", 3), st("egg", 16));
    let packet = stack::write(&st("shulker_box", 1).unwrap().with_contents(slots.clone()));
    r.send(A, ServerboundSetCreativeModeSlot { slot_num: 36, item_stack: packet });
    r.pump();
    let got = r.g.inv.items[0].as_ref().expect("放进来了");
    assert_eq!((got.name(), got.contents()), ("shulker_box", &slots[..]));
    r.stays();
}

/// 写坏的物品：每一种内容、什么模式都断开（原版在解包时断开，不看模式），同一批里后面的不办；没写坏的不断开。
#[test]
fn 创造模式放写坏的物品() {
    for mode in [GameMode::Survival, GameMode::Spectator, GameMode::Creative] {
        for good in crate::net_id_tables::every_component() {
            for k in 0..good.components.len() {
                let mut bad = good.clone();
                let data = &bad.components[k].1;
                bad.components[k].1 = data.slice(..data.len() - 1);
                for (stack, broken) in [(&good, false), (&bad, true)] {
                    let what = format!("{mode:?}，{}，写坏了：{broken}", good.components[k].0);
                    let mut r = Room::new(mode);
                    r.send(A, ServerboundSetCreativeModeSlot { slot_num: 36, item_stack: stack.clone() });
                    r.send(A, ServerboundSetCreativeModeSlot { slot_num: 37, item_stack: item("stone", 1) });
                    // 不用 `pump`：它看见断开就算失败
                    r.s.receive(&mut r.g, &mut EmbeddedHooks);
                    r.s.requests(&mut r.g, &mut r.w);
                    r.people[A].c.tick(&mut ());
                    assert_eq!(r.people[A].c.closed().is_some(), broken, "{what}");
                    let placed = mode == GameMode::Creative && !broken;
                    assert_eq!([0, 1].map(|i| r.g.inv.items[i].is_some()), [placed; 2], "{what}");
                }
            }
        }
    }
}

/// 物品里写着没有的流体：断开（NeoForge 的 `FluidStack.STREAM_CODEC` 按编号找流体，找不到就解不开包）。
#[test]
fn 创造模式放装着没有的流体的物品() {
    for (fluid, broken) in [("minecraft:water", false), ("rmc_test:no_such_fluid", true)] {
        let mut o = protocol::FriendlyByteBuf::new();
        o.write_utf_max(&format!(r#"{{"Fluid":["{fluid}",1000]}}"#), 1000).unwrap();
        let name = world::Identifier::parse("rust_mc:tech").unwrap();
        let stack = ItemStack { components: vec![(name, o.into_vec().into())], ..item("metal_barrel", 1) };
        let mut r = Room::new(GameMode::Creative);
        r.send(A, ServerboundSetCreativeModeSlot { slot_num: 36, item_stack: stack });
        // 不用 `pump`：它看见断开就算失败
        r.s.receive(&mut r.g, &mut EmbeddedHooks);
        r.s.requests(&mut r.g, &mut r.w);
        r.people[A].c.tick(&mut ());
        assert_eq!(r.people[A].c.closed().is_some(), broken, "{fluid}");
        assert_eq!(r.g.inv.items[0].is_some(), !broken, "{fluid}");
    }
}

/// 铁砧改名（`AnvilMenu.setItemName`、`validateName`）：去掉不许有的字符，还超过 50 个的不理，名字还是上一次的。
#[test]
fn 铁砧里太长的名字不理() {
    let mut r = Room::new(GameMode::Survival);
    r.put(AT, "anvil", &[]);
    r.open(A, Menu::Anvil(AT));
    let mut name = |s: String| {
        r.send(A, ServerboundRenameItem { name: s });
        r.pump();
        r.g.menu.name.clone()
    };
    let full = "a".repeat(50);
    assert_eq!(name(full.clone()), full);
    assert_eq!(name("b".repeat(51)), full, "51 个的不理");
    // 一个占两个 UTF-16 单位
    assert_eq!(name("😀".repeat(26)), full, "26 个表情是 52 个");
    assert_eq!(name("😀".repeat(25)), "😀".repeat(25));
    assert_eq!(name(format!("§{}\n", "c".repeat(50))), "c".repeat(50), "先去掉再数");
    r.stays();
}

/// 铁砧里的东西拿出来又放回去，起的名字还在（`AnvilMenu.itemName` 只有改名包能改）：客户端没看见空过，不会再发一次。
#[test]
fn 铁砧里换了东西名字还在() {
    let mut r = Room::new(GameMode::Survival);
    r.put(AT, "anvil", &[]);
    r.g.inv.items[0] = st("iron_pickaxe", 1);
    r.open(A, Menu::Anvil(AT));
    let num = |r: &Room, s: SlotRef| r.g.menu.slots.iter().position(|&t| t == s).expect("铁砧有这一格") as i16;
    let (bag, cell) = (num(&r, SlotRef::Inv(0)), num(&r, SlotRef::Craft(0)));
    [bag, cell].map(|slot| press(&r, slot, 0, ContainerInput::Pickup));
    r.send(A, ServerboundRenameItem { name: "老伙计".into() });
    [cell, cell].map(|slot| press(&r, slot, 0, ContainerInput::Pickup));
    r.pump();
    assert_eq!(r.g.inv.craft[0], st("iron_pickaxe", 1), "前提：又放回去了");
    assert_eq!(r.g.menu.name, "老伙计");
    assert_eq!(r.g.menu.result.as_ref().map(|s| s.title().as_str()), Some("老伙计"));
    r.stays();
}

/// 只能看的格子（`Slot.mayPickup` 是假）：数字键、副手键、丢弃键也拿不出来（`AbstractContainerMenu.doClick` 的 SWAP、THROW）。
/// 分拣器的过滤格只记样子，点一下记 64 个不扣手上的，拿得出来就是凭空多了 64 个。
#[test]
fn 只能看的格子用按键也拿不出来() {
    let gem = st("diamond", 64);
    for (name, locked) in [("sorter", true), ("chest", false)] {
        let menu = if locked { Menu::Device(AT) } else { chest(AT) };
        for (what, button, input) in [
            ("数字键，快捷栏那格空着", 0, ContainerInput::Swap),
            ("数字键，快捷栏那格有东西", 1, ContainerInput::Swap),
            ("副手键", 40, ContainerInput::Swap),
            ("丢一个", 0, ContainerInput::Throw),
            ("丢一组", 1, ContainerInput::Throw),
        ] {
            let mut r = Room::new(GameMode::Survival);
            r.put(AT, name, &[(0, gem.clone())]);
            r.g.inv.items[1] = st("dirt", 3);
            r.open(A, menu);
            assert_eq!((r.g.menu.slots[0], r.g.menu.locked(SlotRef::Box(0))), (SlotRef::Box(0), locked), "前提");
            press(&r, 0, button, input);
            r.pump();
            let out = r.g.drops.list.len() + r.g.inv.items.iter().chain([&r.g.inv.offhand]).flatten().filter(|s| s.name() == "diamond").count();
            assert_eq!(out, !locked as usize, "{name}：{what}");
            // 过滤格只看键号（`IEContainerMenu.clicked`）：0、1 空着手是清掉记的样子，40 什么也不做
            assert_eq!(r.boxed(AT)[0] == gem, locked && button == 40, "{name}：{what}");
            assert_eq!(r.g.inv.items[1].clone().is_some_and(|s| s.name() == "dirt"), locked || button != 1 || input != ContainerInput::Swap, "{name}：{what}");
            r.stays();
        }
    }
}

/// 空着的过滤格：数字键、拖着经过都不收真的东西（收进去就拿不回来了），拖着经过记下样子（`IEContainerMenu.clicked`）。
#[test]
fn 过滤格不收真的东西() {
    let mut r = Room::new(GameMode::Survival);
    r.put(AT, "sorter", &[]);
    r.g.inv.items[0] = st("diamond", 64);
    r.open(A, Menu::Device(AT));
    for button in [0, 1, 40] {
        press(&r, 0, button, ContainerInput::Swap);
        r.pump();
        assert_eq!((r.boxed(AT)[0].clone(), r.g.inv.items[0].clone()), (None, st("diamond", 64)), "数字键 {button}");
    }
    // 左键、右键拖着经过第 0、1 格
    for kind in [0, 1] {
        r.g.inv.carried = st("dirt", 5);
        for (slot, phase) in [(OUTSIDE, 0), (0, 1), (1, 1), (OUTSIDE, 2)] {
            press(&r, slot, phase | kind << 2, ContainerInput::QuickCraft);
        }
        r.pump();
        assert_eq!(r.g.inv.carried, st("dirt", 5), "拖，键 {kind}：手上的不少");
        assert!(r.boxed(AT)[..2].iter().all(|s| s.clone().is_some_and(|s| s.name() == "dirt")), "拖，键 {kind}：记下了样子");
        // 空手点一下清掉
        r.g.inv.carried = None;
        (0..2).for_each(|slot| press(&r, slot, 0, ContainerInput::Pickup));
        r.pump();
        assert_eq!((r.boxed(AT)[0].clone(), r.boxed(AT)[1].clone(), r.g.inv.carried.clone()), (None, None, None), "键 {kind}");
    }
    r.stays();
}

/// 数字键拿合成结果：退回来的空瓶不能被结果盖掉。蜂蜜瓶叠着放，用掉一个还剩一个，空瓶回不了原来的格子，要往背包里放。
#[test]
fn 数字键拿结果时退回来的瓶子还在() {
    for button in [0, 3, 40] {
        let mut r = Room::new(GameMode::Survival);
        r.g.inv.craft[..4].fill(st("honey_bottle", 2));
        r.pump();
        press(&r, 0, button, ContainerInput::Swap);
        r.pump();
        let own = if button == 40 { r.g.inv.offhand.clone() } else { r.g.inv.items[button as usize].clone() };
        assert_eq!(own, st("honey_block", 1), "按键 {button}");
        assert_eq!(r.g.inv.craft[..4], std::array::from_fn::<_, 4, _>(|_| st("honey_bottle", 1)), "按键 {button}");
        let bottles: u32 = r.g.inv.items.iter().flatten().filter(|s| s.name() == "glass_bottle").map(|s| s.count as u32).sum();
        assert_eq!(bottles, 4, "按键 {button}");
        r.stays();
    }
}

/// 拖着经过这几格，还没松手。
fn drag(r: &Room, slots: &[i16]) {
    press(r, OUTSIDE, 0, ContainerInput::QuickCraft);
    slots.iter().for_each(|&s| press(r, s, 1, ContainerInput::QuickCraft));
}

/// 松手时每一格再查一遍（`AbstractContainerMenu.doClick` 的 QUICK_CRAFT 收尾）：拖的时候里面换了东西的跳过，不变成手上的。
#[test]
fn 拖完时格子里换了东西的跳过() {
    let mut r = Room::new(GameMode::Survival);
    r.g.inv.carried = st("diamond", 4);
    drag(&r, &[37, 38]);
    r.pump();
    r.g.inv.items[1] = st("dirt", 63);
    press(&r, OUTSIDE, 2, ContainerInput::QuickCraft);
    r.pump();
    assert_eq!([r.g.inv.items[1].clone(), r.g.inv.items[2].clone(), r.g.inv.carried.clone()], [st("dirt", 63), st("diamond", 2), st("diamond", 2)]);
    r.stays();
}

/// 同一刻里先拆掉再点：界面还开着，点了不算（`handleContainerClick` 的 `stillValid`），东西一个不少。
#[test]
fn 刚拆掉的容器点不进去() {
    let menus = [("furnace", Menu::Furnace(AT)), ("hopper", Menu::Hopper(AT)), ("dispenser", Menu::Dispenser(AT)), ("chest", chest(AT))];
    for (name, menu) in menus {
        for (what, button, input) in [("左键", 0, ContainerInput::Pickup), ("数字键", 0, ContainerInput::Swap), ("拖", 0, ContainerInput::QuickCraft)] {
            for gone in [false, true] {
                let mut r = Room::new(GameMode::Survival);
                r.put(AT, name, &[]);
                r.open(A, menu);
                let swap = input == ContainerInput::Swap;
                *(if swap { &mut r.g.inv.items[0] } else { &mut r.g.inv.carried }) = st("diamond", 5);
                if gone {
                    let block = r.w.block(AT.x, AT.y, AT.z);
                    edit(&mut r.w, &mut r.g.lv, |e| e.destroy(AT, block, None, false));
                }
                if input == ContainerInput::QuickCraft {
                    drag(&r, &[0]);
                    press(&r, OUTSIDE, 2, input);
                } else {
                    press(&r, 0, button, input);
                }
                r.pump();
                let kept = if swap { r.g.inv.items[0].clone() } else { r.g.inv.carried.clone() };
                assert_eq!(kept, if gone { st("diamond", 5) } else { None }, "{name}：{what}，拆掉了 {gone}");
                if !gone {
                    assert_eq!(r.boxed(AT)[0], st("diamond", 5), "前提：没拆掉时放得进去，{name}：{what}");
                }
                r.stays();
                let have: u32 = r.g.inv.items.iter().flatten().filter(|s| s.name() == "diamond").map(|s| s.count as u32).sum();
                assert_eq!(have, if gone { 5 } else { 0 }, "关掉以后回到背包，{name}：{what}");
            }
        }
    }
}

/// 按钮、改名、照配方书摆、JEI 添燃料也一样先看 `stillValid`；后两样是从背包往里放，不看的话东西就没了。
#[test]
fn 刚拆掉的容器按钮和摆放都不算() {
    let smelt = sim::rules::rules().book.iter().find(|r| r.cook > 0 && r.station.is_none() && r.out.name() == "stone").expect("应有烧石头的配方");
    let recipe = game::menu::recipe::id_of(smelt).unwrap() as i32;
    for gone in [false, true] {
        let room = |name: &str, menu| {
            let mut r = Room::new(GameMode::Survival);
            r.put(AT, name, &[]);
            r.open(A, menu);
            r
        };
        let wreck = |r: &mut Room| {
            if gone {
                let block = r.w.block(AT.x, AT.y, AT.z);
                edit(&mut r.w, &mut r.g.lv, |e| e.destroy(AT, block, None, false));
            }
        };
        let mut r = room("stonecutter", Menu::Cutter(AT));
        r.g.inv.craft[0] = st("stone", 1);
        // 先按一下，让它记住现在切的是石头
        r.send(A, ServerboundContainerButtonClick { container_id: r.people[A].view.id, button_id: 1 });
        r.pump();
        assert_eq!(r.g.menu.pick, Some(1), "前提：按钮管用");
        wreck(&mut r);
        r.send(A, ServerboundContainerButtonClick { container_id: r.people[A].view.id, button_id: 0 });
        r.pump();
        assert_eq!(r.g.menu.pick, Some(gone as usize), "按钮，拆掉了 {gone}");
        r.stays();

        let mut r = room("anvil", Menu::Anvil(AT));
        wreck(&mut r);
        r.send(A, ServerboundRenameItem { name: "x".into() });
        r.pump();
        assert_eq!(r.g.menu.name == "x", !gone, "改名，拆掉了 {gone}");
        r.stays();

        let mut r = room("furnace", Menu::Furnace(AT));
        r.g.inv.items[0] = st("cobblestone", 8);
        wreck(&mut r);
        r.send(A, ServerboundPlaceRecipe { container_id: r.people[A].view.id, recipe, use_max_items: true });
        r.pump();
        assert_eq!(r.g.inv.items[0], if gone { st("cobblestone", 8) } else { None }, "配方书，拆掉了 {gone}");
        r.stays();

        let mut r = room("furnace", Menu::Furnace(AT));
        r.g.inv.items[0] = st("coal", 8);
        wreck(&mut r);
        let act = UiAct::Fuel { item: st("coal", 1).unwrap().id, max: true };
        server::action::ui(act, &mut r.g, &mut r.w, &mut None, &mut r.s.players[A].seen.inventory);
        assert_eq!(r.g.inv.items[0], if gone { st("coal", 8) } else { None }, "燃料，拆掉了 {gone}");
        r.stays();
    }
}

/// 开着的时候那一格换成了另一种容器：不算原来那个了，点了不算，这一刻末尾关掉（`Container.stillValidBlockEntity`）。
#[test]
fn 开着时换成别的容器() {
    let half = AT + IVec3::X;
    // 开着哪种、换掉哪一格、换成什么、点原来的第几格
    for (name, menu, at, to, slot) in [
        ("hopper", Menu::Hopper(AT), AT, "furnace", 4),
        ("dispenser", Menu::Dispenser(AT), AT, "hopper", 8),
        ("chest", Menu::Chest(AT, Some(half)), half, "hopper", 53),
        ("furnace", Menu::Furnace(AT), AT, "hopper", 0),
    ] {
        let mut r = Room::new(GameMode::Survival);
        r.put(AT, name, &[]);
        r.put(half, name, &[]);
        r.open(A, menu);
        r.tick();
        assert_eq!(r.g.menu.menu, Some(menu), "前提：没换时一直开着，{name}");
        r.g.inv.carried = st("diamond", 5);
        r.put(at, to, &[]);
        r.left(A, slot);
        r.pump();
        assert_eq!(r.g.inv.carried, st("diamond", 5), "{name} 换成 {to}");
        r.tick();
        assert_eq!((r.g.menu.menu, r.g.inv.carried.clone(), r.g.inv.items[0].clone()), (None, None, st("diamond", 5)), "{name} 换成 {to}：关掉，东西回到背包");
        r.stays();
    }
}

/// 开着时拆掉又放一个同一种的：不是原来那个了，点了不算，界面关掉（`Container.stillValidBlockEntity` 比的是方块实体）。
/// 只换方块状态的（炉子点着）还是原来那个。
#[test]
fn 开着时拆了又放同一种() {
    let half = AT + IVec3::X;
    for (name, menu, at) in [
        ("furnace", Menu::Furnace(AT), AT),
        ("hopper", Menu::Hopper(AT), AT),
        ("chest", chest(AT), AT),
        ("ender_chest", Menu::Ender(AT), AT),
        ("chest", Menu::Chest(AT, Some(half)), half),
        ("chest", Menu::Chest(AT, Some(half)), AT),
    ] {
        let mut r = Room::new(GameMode::Survival);
        r.put(AT, name, &[]);
        r.put(half, name, &[]);
        r.open(A, menu);
        r.tick();
        assert_eq!(r.g.menu.menu, Some(menu), "前提：没换时一直开着，{name}");
        r.g.inv.carried = st("diamond", 5);
        let block = r.w.block(at.x, at.y, at.z);
        edit(&mut r.w, &mut r.g.lv, |e| {
            e.destroy(at, block, None, false);
            e.set(at, block);
        });
        assert_eq!(r.w.block(at.x, at.y, at.z), block, "前提：又放上了一样的，{name}");
        // 别人正好打开了新的（箱子的方块实体到打开时才建）
        r.g.lv.entities.entry(at).or_default().viewers = 1;
        press(&r, 0, 0, ContainerInput::Pickup);
        r.pump();
        assert_eq!(r.g.inv.carried, st("diamond", 5), "{name}：点了不算");
        r.tick();
        assert_eq!((r.g.menu.menu, r.g.inv.carried.clone(), r.g.inv.items[0].clone()), (None, None, st("diamond", 5)), "{name}：关掉，东西回到背包");
        assert_eq!(r.g.lv.entities[&at].viewers, 1, "{name}：关的不是新的那个");
        r.stays();
    }

    let mut r = Room::new(GameMode::Survival);
    r.put(AT, "furnace", &[]);
    r.open(A, Menu::Furnace(AT));
    let lit = world::blocks::reg().with(r.w.block(AT.x, AT.y, AT.z), "lit", "true");
    edit(&mut r.w, &mut r.g.lv, |e| e.set(AT, lit));
    r.tick();
    assert_eq!(r.g.menu.menu, Some(Menu::Furnace(AT)), "点着了还开着");
}

/// 拖到一半箱子没了，格子少了 27 个：松手不算，东西还在手上。
#[test]
fn 拖到一半格子变少() {
    // 松手后快捷栏第 8、9 格和手上各有什么；不越界由 game 的同名单元测试管，这里到不了那一步
    let want = [None, None, st("diamond", 2)];
    for slots in [&[61, 62][..], &[62], &[0, 1], &[0]] {
        let mut r = Room::new(GameMode::Survival);
        r.put(AT, "chest", &[]);
        r.open(A, chest(AT));
        r.g.inv.carried = st("diamond", 2);
        drag(&r, slots);
        r.pump();
        let block = r.w.block(AT.x, AT.y, AT.z);
        edit(&mut r.w, &mut r.g.lv, |e| e.destroy(AT, block, None, false));
        // 这一刻还没走，界面还开着
        press(&r, OUTSIDE, 2, ContainerInput::QuickCraft);
        r.pump();
        assert_eq!(r.w.block(AT.x, AT.y, AT.z), AIR, "前提：拆掉了");
        assert_eq!([r.g.inv.items[7].clone(), r.g.inv.items[8].clone(), r.g.inv.carried.clone()], want, "{slots:?}");
        r.stays();
    }
}

// net-inventory / 点击由服务端结算 / 放得太多
#[test]
fn 放得太多() {
    let mut r = Room::new(GameMode::Creative);
    r.send(A, ServerboundSetCreativeModeSlot { slot_num: 36, item_stack: item("stone", 65) });
    r.pump();
    assert!(r.g.inv.items.iter().all(Option::is_none), "背包不变");
    assert_eq!(r.people[A].got, []);
    // 64 个就放得进，说明上面是个数的缘故
    r.send(A, ServerboundSetCreativeModeSlot { slot_num: 36, item_stack: item("stone", 64) });
    r.pump();
    assert_eq!(r.g.inv.items[0], st("stone", 64));
    assert_eq!(r.people[A].got, [Got::Slot(36, item("stone", 64))]);
    r.same();
    r.stays();
}

// net-inventory / 点击由服务端结算 / 够不着
#[test]
fn 够不着() {
    // 创造模式：够得着的话背包里没有也会拿到
    let mut r = Room::new(GameMode::Creative);
    let far = IVec3::new(0, 64, 20);
    let dirt = world::id_of("dirt").expect("应有泥土");
    r.w.apply(&[(far.to_array(), dirt), (AT.to_array(), dirt)]);
    r.send(A, ServerboundPickItemFromBlock { pos: far.to_array(), include_data: false });
    r.pump();
    assert!(r.g.inv.items.iter().all(Option::is_none), "背包不变");
    assert_eq!(r.people[A].got, []);
    // 跟前的就拿得到，说明上面是远的缘故
    r.send(A, ServerboundPickItemFromBlock { pos: AT.to_array(), include_data: false });
    r.pump();
    assert_eq!(r.people[A].got, [Got::Slot(36, item("dirt", 1))]);
    r.same();
    r.stays();
}

// net-inventory / 点击由服务端结算 / 几个人各点各的
#[test]
fn 几个人各点各的() {
    let mut r = Room::two();
    r.put(AT, "chest", &[(0, st("stone", 64))]);
    r.put(AT2, "chest", &[(0, st("dirt", 10))]);
    r.open(A, chest(AT));
    r.open(B, chest(AT2));
    r.same();
    assert_eq!(r.people[A].view.id, r.people[B].view.id, "前提：编号一样，只能靠是谁发的来分");
    r.left(A, 0);
    r.left(B, 0);
    r.tick();
    for (who, name, n) in [(A, "stone", 64), (B, "dirt", 10)] {
        assert_eq!(r.people[who].got, [Got::Slot(0, ItemStack::EMPTY), Got::Cursor(item(name, n))], "{name}");
        assert_eq!(r.on(who, |g, _| g.inv.carried.clone()), st(name, n));
    }
    assert!(r.boxed(AT).iter().chain(r.boxed(AT2)).all(Option::is_none), "两个箱子都空了");
    r.same();
    r.stays();
}
