//! 测试台：装了背包模组的一整局。`src/` 里的单元测试和 `tests/scenario/` 用同一份
//! （后者把模组的几个模块引进自己的根，`crate::` 就都对得上）。
#![allow(dead_code)]

use crate::defs::NS;
use crate::net::{Ask, Tell};
use crate::packs::Store;
use crate::server::Host;
use crate::work::Where;
use crate::{RESOURCES, items, server};
use game::access::EditWorld;
use game::{Action, Game, NoHost};
use glam::{DVec3, IVec3};
use modapi::{ModDef, Payload, Slot, Stack};
use modtest::{RulesDir, modjar};
use sim::Blocks;
use sim::collide::BlockHit;
use sim::hooks::{Hooks, PayloadTarget, PayloadValue};
use sim::player::GameMode;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use world::{AIR, BlockId, STONE};

static MADE: OnceLock<(Host, Payload<Ask>)> = OnceLock::new();

/// 只有权威一侧：客户端收的由测试自己取。
static SERVER: ModDef = ModDef {
    id: "sophisticatedbackpacks",
    deps: &[],
    init: |r| {
        let (host, ask) = server::register(r, |_| {});
        items::register(r, &host);
        let _ = MADE.set((host, ask));
    },
};

/// 装上模组的方块、物品和配方，一个进程一次。返回的钩子和物品、方块的行为是同一次登记出来的。
pub fn install() -> &'static Arc<Hooks> {
    static HOOKS: OnceLock<Arc<Hooks>> = OnceLock::new();
    HOOKS.get_or_init(|| {
        let mut jars = modjar::Jars::empty();
        jars.add_bundled("sophisticatedbackpacks", RESOURCES);
        modjar::install(jars).expect("装得上自带的数据");
        let rules = RulesDir::new();
        let env = sim::hooks::Env { rules_dir: rules.path().to_path_buf() };
        let built = sim::hooks::build_all(&[&SERVER], &env).unwrap_or_else(|e| panic!("应通过启动检查：{e}"));
        Arc::new(built.install().expect("一个进程只装这一次"))
    })
}

/// 全进程只有一份钩子，它的消息队列也只有一份：同一时间只开一局。
static ONE: Mutex<()> = Mutex::new(());

/// 模组自己的物品。
pub fn own(name: &str) -> Slot {
    st(&format!("{NS}{name}"), 1)
}

pub fn st(name: &str, n: u8) -> Slot {
    install();
    let s = Stack::named(name, n);
    assert!(s.is_some(), "没有物品 {name}");
    s
}

/// y < 64 是石头，改过的格子记在表里。
#[derive(Default)]
pub struct Flat(pub HashMap<[i32; 3], BlockId>);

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
    fn roof(&self, _: i32, _: i32) -> i32 {
        64
    }
}

pub const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);

pub struct Rig {
    pub g: Game,
    pub w: Flat,
    pub hooks: Arc<Hooks>,
    pub ask: Payload<Ask>,
    pub host: Host,
    _one: MutexGuard<'static, ()>,
}

/// 装着这个模组的新世界。
pub fn game(mode: GameMode) -> Game {
    let hooks = install();
    let mut g = Game::new(FEET, mode);
    g.lv.set_hooks(hooks.clone());
    g.mobs.set_hooks(hooks.clone());
    g.player.on_ground = true;
    g.player.flying = false;
    g.spawned = true;
    g.inv = Default::default();
    g.world_spawn = Some(IVec3::new(0, 64, 0));
    g.time.set(6000.0);
    g
}

impl Rig {
    pub fn new(mode: GameMode) -> Self {
        ::server::stack::init();
        let one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
        let hooks = install().clone();
        // 上一局没取走的
        hooks.take_payloads_to_client();
        hooks.take_payloads_to_server();
        let (host, ask) = MADE.get().cloned().expect("模组应初始化过");
        Self { g: game(mode), w: Flat::default(), hooks, ask, host, _one: one }
    }

    /// 快捷栏第一格是背包 `name`，装着这些卡，开着界面。返回第几个背包。
    pub fn pack(&mut self, name: &str, cards: &[&str]) -> usize {
        let i = self.put(name, cards);
        self.send(Ask::Open);
        i
    }

    /// 同 [`pack`](Self::pack)，不开界面。
    pub fn put(&mut self, name: &str, cards: &[&str]) -> usize {
        let mut s = own(name).unwrap();
        let store = self.store();
        let mut lv = store.lock();
        let i = lv.pack_of(&mut s).expect("是背包");
        for (k, c) in cards.iter().enumerate() {
            let mut u = own(c).unwrap();
            lv.upgrade_of(&mut u);
            lv.backpacks[i].upgrades[k] = Some(u);
        }
        self.g.inv.items[0] = Some(s);
        i
    }

    pub fn store(&mut self) -> Store {
        self.g.lv.shared.attachments.get_data(self.host.store).clone()
    }

    /// 客户端发一件事，走一刻。返回这一刻服务端说的。
    pub fn send(&mut self, a: Ask) -> Vec<Tell> {
        self.ask.send_to_server(a);
        self.tick()
    }

    pub fn tick(&mut self) -> Vec<Tell> {
        self.g.player.vitals.food = 20;
        self.g.tick(&mut self.w, &mut NoHost::default());
        self.tells().into_iter().map(|t| t.1).collect()
    }

    /// 服务端发出来还没取的，是给谁的；都编码再解码一遍。
    pub fn tells(&mut self) -> Vec<(PayloadTarget, Tell)> {
        let list = self.hooks.take_payloads_to_client();
        list.into_iter().map(|(kind, to, v)| (to, self.wire(kind, &v).downcast_ref::<Tell>().expect("是 Tell").clone())).collect()
    }

    /// 写成字节再读出来。
    fn wire(&self, kind: usize, v: &PayloadValue) -> PayloadValue {
        let t = &self.hooks.payload_types()[kind];
        let bytes = (t.encode)(&**v).unwrap_or_else(|e| panic!("写不成包：{e}"));
        (t.decode)(&bytes).unwrap_or_else(|e| panic!("读不出来：{e}"))
    }

    /// `id` 号玩家（叫 `name`）从网上发来一件事。
    pub fn remote(&mut self, id: u32, name: &str, a: Ask) {
        self.ask.send_to_server(a);
        for (kind, v) in self.hooks.take_payloads_to_server() {
            let v = self.wire(kind, &v);
            let w = &mut self.w;
            self.g.as_player(id, |g| g.payload(kind, &v, name, w)).expect("人在");
        }
    }

    /// 手里拿着 `held`，右键这格的顶面。
    pub fn use_on(&mut self, p: IVec3, held: Slot, sneak: bool) {
        let k = self.g.inv.selected;
        self.g.inv.items[k] = held;
        self.g.player.crouching = sneak;
        self.g.hands_on.shift = sneak;
        let hit = BlockHit { pos: p, normal: IVec3::Y, point: p.as_dvec3() + DVec3::new(0.5, 1.0, 0.5), inside: false };
        self.g.act(Action::UseItemOn { hit }, &mut self.w);
    }

    pub fn block(&self, p: IVec3) -> BlockId {
        self.w.block(p.x, p.y, p.z)
    }

    /// 开着的背包这样放着时的位置。
    pub const HELD: Where = Where::Main(0);
}
