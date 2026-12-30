//! 测试台：测试世界、一个玩家和他的物品栏，照引擎的次序走一刻（收结果 → 每刻开头 → 权威一侧收消息、执行命令 → 每刻末尾）。

use effortless::client::app::{self, Shared};
use effortless::net::{BuildAct, Order};
use effortless::server;
use effortless::work::{Built, History, Reverted};
use modapi::building::sim::place::Edits;
use modapi::building::sim::player::{GameMode, Player};
use modapi::client::event::{ClientBus, ClientEvent, ClientTickPost, ClientTickPre, LevelAccess, TickInfo};
use modapi::client::input::{InteractionKey, InteractionKeyMappingTriggered};
use modapi::{Actor, AttachKey, BlockId, Cmd, EditCx, IVec3, ModDef, Payload, PlayerItems, Stack};
use modtest::client::FakePlayer;
use modtest::sim::hooks::deliver_payloads;
use modtest::sim::level::View;
use modtest::{Game, RulesDir};
use std::cell::RefCell;
use std::sync::{Arc, Mutex};

thread_local! {
    static APP: RefCell<Option<Shared>> = const { RefCell::new(None) };
    static ORDER: RefCell<Option<(Payload<Order>, AttachKey<History>)>> = const { RefCell::new(None) };
    static REVERTED: RefCell<Vec<Reverted>> = const { RefCell::new(Vec::new()) };
}

/// 整个模组，留下客户端的句柄。
static WHOLE: ModDef = ModDef { id: "effortless", deps: &[], init: |r| APP.set(Some(app::register(r))) };
/// 只有权威一侧，消息由测试直接发、直接收。
static SERVER: ModDef = ModDef {
    id: "effortless",
    deps: &[],
    init: |r| ORDER.set(Some(server::register(r, |v| REVERTED.with_borrow_mut(|l| l.push(v))))),
};

pub struct Rig {
    pub g: Game,
    pub items: PlayerItems,
    /// 攻击键、使用键按着没有。
    pub down: [bool; 2],
    _rules: RulesDir,
}

struct Level<'a> {
    g: &'a mut Game,
    items: &'a PlayerItems,
}

impl LevelAccess for Level<'_> {
    fn rehearse(&mut self, f: &mut dyn FnMut(&mut Edits, &Player, &PlayerItems)) {
        f(&mut Edits::new(&self.g.world, &mut self.g.lv), &self.g.player, self.items);
    }
}

impl Rig {
    fn new(m: &ModDef, mode: GameMode) -> Self {
        let rules = RulesDir::new();
        let mut g = Game::new(&[m], rules.path()).unwrap_or_else(|e| panic!("{e}"));
        g.player.set_mode(mode);
        g.player.flying = false;
        Self { g, items: PlayerItems::new(&[const { None }; 36], None, 0), down: [false; 2], _rules: rules }
    }

    pub fn client(mode: GameMode) -> (Self, Shared) {
        let r = Self::new(&WHOLE, mode);
        (r, APP.take().expect("模组应初始化过"))
    }

    pub fn server(mode: GameMode) -> Self {
        Self::new(&SERVER, mode)
    }

    pub fn give(&mut self, slot: usize, name: &str, n: u8) {
        self.items.slots[slot] = Some(modtest::stack(name, n));
    }

    pub fn count(&self, name: &str) -> u32 {
        self.items.slots.iter().flatten().filter(|s: &&Stack| s.name() == name).map(|s| s.count as u32).sum()
    }

    pub fn at(&self, p: IVec3) -> BlockId {
        View::block(&self.g.world, p)
    }

    /// 按一下键，返回是不是被模组接管了。
    pub fn press(&mut self, attack: bool) -> bool {
        let p = FakePlayer::default();
        ClientBus::of(&self.g.hooks).fire::<InteractionKeyMappingTriggered>(&mut InteractionKey { attack, player: &p, cancel: false })
    }

    pub fn fire<E: for<'a> ClientEvent<Of<'a> = TickInfo<'a>>>(&mut self) {
        let hooks = self.g.hooks.clone();
        let mut level = Level { g: &mut self.g, items: &self.items };
        ClientBus::of(&hooks).fire::<E>(&mut TickInfo { in_world: true, paused: false, player: None, level: Some(&mut level), keys_down: self.down });
    }

    pub fn tick(&mut self) {
        self.to_client();
        self.fire::<ClientTickPre>();
        self.deliver();
        self.fire::<ClientTickPost>();
    }

    /// 权威一侧收消息，交出的命令当场执行。
    fn deliver(&mut self) {
        let who = Actor { player: &self.g.player, held: self.items.selected_stack(), offhand: None, armor: [const { None }; 4] };
        let cmds = deliver_payloads(&mut self.g.lv, &self.g.world, &who);
        self.run(cmds);
    }

    fn run(&mut self, cmds: Vec<Cmd>) {
        for c in cmds {
            let Cmd::Edit(step) = c else {
                self.g.apply(vec![c]);
                continue;
            };
            let mut e = Edits::new(&self.g.world, &mut self.g.lv);
            let mut cx = EditCx { edits: &mut e, player: &self.g.player, items: &mut self.items, cmds: Vec::new() };
            step.run(&mut cx);
            let next = cx.cmds;
            e.flush();
            let changed = e.finish();
            drop(e);
            for (p, b) in changed {
                self.g.world.set(p.into(), b);
            }
            self.run(next);
        }
    }

    /// 权威一侧发的交给客户端的处理器。
    fn to_client(&self) {
        for (kind, _, value) in self.g.hooks.take_payloads_to_client() {
            self.g.hooks.handle_client_payload(kind, &value);
        }
    }

    /// 权威一侧做一批或者撤销一批，看每一格的结果（消息里不带）。
    pub fn order(&mut self, act: BuildAct) -> Option<Built> {
        let key = ORDER.with_borrow(|o| o.as_ref().expect("只有权威一侧的测试台才能直接做").1);
        let o = Order { y_rot: self.g.player.y_rot, x_rot: self.g.player.x_rot, act };
        let out = Arc::new(Mutex::new(None));
        let to = out.clone();
        self.run(vec![Cmd::edit(move |cx| *to.lock().unwrap() = Some(server::run(&o, key, cx)))]);
        out.lock().unwrap().take().expect("应当场执行")
    }

    /// 发一条消息，当场办完，返回发回来的。
    pub fn send(&mut self, o: Order) -> Vec<Reverted> {
        ORDER.with_borrow(|p| p.as_ref().expect("只有权威一侧的测试台才能直接发").0.send_to_server(o));
        self.deliver();
        self.to_client();
        REVERTED.take()
    }
}
