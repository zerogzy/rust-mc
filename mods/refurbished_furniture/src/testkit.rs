//! 测试台：装了家具的一整局。`src/` 里的单元测试和 `tests/scenario/` 用同一份
//! （后者把模组的几个模块引进自己的根，`crate::` 就都对得上）。
#![allow(dead_code)]

use crate::client::Shared;
use crate::home::{Home, NS};
use crate::net::{Ask, Tell};
use crate::{RESOURCES, setup};
use game::access::{EditWorld, edit};
use game::{Action, Game, NoHost};
use glam::{DVec3, IVec3};
use modapi::{ModDef, Payload, Slot, Stack};
use modtest::{RulesDir, modjar};
use sim::Blocks;
use sim::collide::BlockHit;
use sim::hooks::{Hooks, PayloadTarget, PayloadValue};
use sim::level::BlockEntity;
use sim::place::Edits;
use sim::player::GameMode;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use world::{AIR, BlockId, STONE, reg};

static MADE: OnceLock<Shared> = OnceLock::new();

/// 和 [`crate::MOD`] 一样，只是把句柄留下来。
static WHOLE: ModDef = ModDef {
    id: "refurbished_furniture",
    deps: &[],
    init: |r| {
        let _ = MADE.set(setup(r));
    },
};

/// 装上模组的方块、物品和配方，一个进程一次。返回的钩子和物品、方块的行为是同一次登记出来的。
pub fn install() -> &'static Arc<Hooks> {
    static HOOKS: OnceLock<Arc<Hooks>> = OnceLock::new();
    HOOKS.get_or_init(|| {
        let mut jars = modjar::Jars::empty();
        jars.add_bundled("refurbished_furniture", RESOURCES);
        modjar::install(jars).expect("装得上自带的数据");
        let rules = RulesDir::new();
        let env = sim::hooks::Env { rules_dir: rules.path().to_path_buf() };
        let built = sim::hooks::build_all(&[&WHOLE], &env).unwrap_or_else(|e| panic!("应通过启动检查：{e}"));
        Arc::new(built.install().expect("一个进程只装这一次"))
    })
}

/// 全进程只有一份钩子，它的消息队列也只有一份：同一时间只开一局。
static ONE: Mutex<()> = Mutex::new(());

/// 物品：有这个家具就是它，没有就是原版的。
pub fn st(name: &str, n: u8) -> Slot {
    install();
    let s = Stack::named(&format!("{NS}{name}"), n).or_else(|| Stack::named(name, n));
    assert!(s.is_some(), "没有物品 {name}");
    s
}

/// 不带命名空间的名字。
pub fn short(s: &Slot) -> Option<(&'static str, u8)> {
    s.clone().map(|s| (s.name().strip_prefix(NS).unwrap_or(s.name()), s.count))
}

/// 方块，默认状态。
pub fn block(name: &str) -> BlockId {
    install();
    reg().default_of(&format!("{NS}{name}")).or_else(|| reg().default_of(name)).unwrap_or_else(|| panic!("没有方块 {name}"))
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

pub const FEET: DVec3 = DVec3::new(0.5, 64.0, -2.5);
/// 右键点的哪儿：顶面正中。
pub const TOP: [f64; 3] = [0.5, 1.0, 0.5];

pub struct Rig {
    pub g: Game,
    pub w: Flat,
    pub hooks: Arc<Hooks>,
    pub ask: Payload<Ask>,
    _one: MutexGuard<'static, ()>,
}

impl Rig {
    pub fn new() -> Self {
        let one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
        let hooks = install().clone();
        // 上一局没取走的
        hooks.take_payloads_to_client();
        hooks.take_payloads_to_server();
        let ask = MADE.get().and_then(|s| s.lock().ask.clone()).expect("模组应初始化过");
        let mut g = Game::new(FEET, GameMode::Survival);
        g.lv.set_hooks(hooks.clone());
        g.mobs.set_hooks(hooks.clone());
        g.player.on_ground = true;
        g.player.flying = false;
        g.spawned = true;
        g.inv = Default::default();
        g.world_spawn = Some(IVec3::new(0, 64, 0));
        g.time.set(6000.0);
        Self { g, w: Flat::default(), hooks, ask, _one: one }
    }

    pub fn edit<T>(&mut self, f: impl FnOnce(&mut Edits) -> T) -> T {
        edit(&mut self.w, &mut self.g.lv, f)
    }

    /// 直接放一格，不照周围改形状。
    pub fn put(&mut self, name: &str, at: [i32; 3]) -> IVec3 {
        let (p, id) = (IVec3::from(at), block(name));
        self.edit(|e| e.set(p, id));
        assert_eq!(self.at(p), id, "{name} 应放上了");
        p
    }

    pub fn at(&self, p: IVec3) -> BlockId {
        self.w.block(p.x, p.y, p.z)
    }

    pub fn is(&self, p: IVec3, prop: &str, v: &str) -> bool {
        reg().is(self.at(p), prop, v)
    }

    pub fn lit(&self, p: IVec3) -> bool {
        self.is(p, "powered", "true")
    }

    pub fn entity(&mut self, p: IVec3) -> &mut BlockEntity {
        self.g.lv.entities.get_mut(&p).unwrap_or_else(|| panic!("{p} 应有方块实体"))
    }

    pub fn home(&self, p: IVec3) -> &Home {
        self.g.lv.entities.get(&p).and_then(|b| b.extra.get()).unwrap_or_else(|| panic!("{p} 应存着家具的数据"))
    }

    pub fn fill(&mut self, p: IVec3, i: usize, name: &str, n: u8) {
        self.entity(p).items[i] = st(name, n);
    }

    /// 第 `i` 格里是什么、几个。
    pub fn slot(&self, p: IVec3, i: usize) -> Option<(&'static str, u8)> {
        self.g.lv.entities.get(&p).and_then(|b| short(&b.items[i]))
    }

    /// 站到 `p` 跟前（北边两格）。
    pub fn go(&mut self, p: IVec3) {
        self.g.player.pos = p.as_dvec3() + DVec3::new(0.5, 0.0, -1.5);
        self.g.player.pos.y = 64.0;
        self.g.player.delta = DVec3::ZERO;
        self.g.player.on_ground = true;
    }

    /// 走到跟前，手里拿着 `held`，右键这一格里的 `point`（顶面）。返回手里剩的。
    pub fn click(&mut self, p: IVec3, point: [f64; 3], held: Slot, sneak: bool) -> Slot {
        self.click_face(p, IVec3::Y, point, held, sneak)
    }

    /// 同 `click`，点的是朝 `normal` 的那一面。
    pub fn click_face(&mut self, p: IVec3, normal: IVec3, point: [f64; 3], held: Slot, sneak: bool) -> Slot {
        self.go(p);
        let k = self.g.inv.selected;
        self.g.inv.items[k] = held;
        self.g.player.crouching = sneak;
        self.g.hands_on.shift = sneak;
        let hit = BlockHit { pos: p, normal, point: p.as_dvec3() + DVec3::from(point), inside: false };
        self.g.act(Action::UseItemOn { hit }, &mut self.w);
        (self.g.player.crouching, self.g.hands_on.shift) = (false, false);
        self.g.inv.items[k].take()
    }

    pub fn tick(&mut self) -> Vec<Tell> {
        self.g.player.vitals.food = 20;
        self.g.tick(&mut self.w, &mut NoHost::default());
        self.tells().into_iter().map(|t| t.1).collect()
    }

    pub fn run(&mut self, n: usize) {
        for _ in 0..n {
            self.tick();
        }
    }

    /// 客户端发一件事，走一刻。返回这一刻服务端说的。
    pub fn send(&mut self, a: Ask) -> Vec<Tell> {
        self.ask.send_to_server(a);
        self.tick()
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

    /// 掉在地上和捡到身上的 `name` 一共几个。
    pub fn loose(&self, name: &str) -> u32 {
        let all = self.g.drops.list.iter().map(|d| d.stack.clone()).chain(self.g.inv.items.iter().flatten().cloned());
        all.filter_map(|s| short(&Some(s))).filter(|s| s.0 == name).map(|s| s.1 as u32).sum()
    }

    /// 地上、身上都清掉。
    pub fn sweep(&mut self) {
        self.g.drops.list.clear();
        self.g.inv = Default::default();
    }
}
