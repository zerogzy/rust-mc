//! 一刻的入口（openspec 变更 game-tick D1）：权威一侧一刻里的步骤照固定的先后走完。
//! 本地一侧的声音、粒子、动画从返回的 [`Ticked`] 里取，不在中间插步骤。

use crate::access::{EditWorld, Sight};
use crate::interact::Event;
use crate::vehicle::Vehicles;
use crate::{Game, Show};
use glam::DVec3;
use sim::player::GameMode;
use std::time::Instant;

/// 这一刻的动作从哪来，和权威一侧要问宿主的事。现在是本地的按键，以后是连接上收到的包。
pub trait Host<W>: Vehicles {
    /// 一刻开头：交输入（`PlayerInput`、松开右键）。`awake` = 玩家活着、没睡着，能动手。
    fn input(&mut self, _g: &mut Game, _w: &mut W, _awake: bool) {}
    /// 手上的事开了头（吃、搬）以后：交点击。`busy` = 手上正忙，这一刻的点击不算数。
    fn clicks(&mut self, _g: &mut Game, _w: &mut W, _busy: bool) {}
    /// 过渡：枪的这一刻还在宿主那边，身体走完以后调（`jumped` = 这一刻起跳了）。搬进来以后去掉。
    fn guns(&mut self, _g: &mut Game, _w: &mut W, _jumped: bool) {}
}

/// 客户端报上来的设置。
#[derive(Clone, Debug)]
pub struct Client {
    pub language: String,
    /// 看多远（区块）。
    pub view_distance: i32,
    /// 自动跳、双击疾跑的窗口。
    pub opts: sim::player::Options,
}

impl Default for Client {
    fn default() -> Self {
        Self { language: "zh_cn".into(), view_distance: 12, opts: Default::default() }
    }
}

/// 没有宿主：没有输入，没有模组载具。
#[derive(Default)]
pub struct NoHost(Option<i32>);

impl Vehicles for NoHost {
    fn set_riding(&mut self, entity: Option<i32>) {
        self.0 = entity;
    }
    fn riding(&self) -> Option<i32> {
        self.0
    }
}

impl<W> Host<W> for NoHost {}

/// 一刻走完，本地一侧要用的。
#[derive(Default)]
pub struct Ticked {
    /// 交互的事件（挥手、打开界面、吃完……）。
    pub events: Vec<Event>,
    /// 世界里发生的事要怎么表现（声音、粒子）。
    pub shows: Vec<Show>,
    /// 这一刻世界动了没有（`tick freeze` 冻结着时不动，玩家照常）；没动时 `shows`、`swing`、`looks`、`picked` 都是空的。
    pub ran: bool,
    /// 处理器交出了挥手的命令。
    pub swing: bool,
    /// 身上的口袋电脑的样子（见 [`Game::world_tick`]）。
    pub looks: Option<Vec<(u32, u8)>>,
    /// 身体那一步之前在哪。
    pub before: DVec3,
    /// 这一刻捡起来的掉落物在哪。
    pub picked: Vec<DVec3>,
}

impl Game {
    /// 走一刻。
    pub fn tick<W: EditWorld>(&mut self, w: &mut W, host: &mut impl Host<W>) -> Ticked {
        // 刻速走一步（commands-rules D5）。冲刺当中这一刻也是冲刺的一刻，要算进去（`MinecraftServer.runServer`：每个服务端刻之前问一次）
        let began = Instant::now();
        let rate = &mut self.lv.tick;
        let counted = rate.is_sprinting() && rate.sprint_this_tick();
        rate.tick();
        let ran = rate.runs();
        // Minecraft.tick：先处理按键（交互），再跑世界（玩家、掉落物）
        let alive = self.player.alive();
        self.player.vitals.asleep = self.sleep.is_some();
        // 模组事件的世界信息：这一刻开始时的时刻和每种生物的数量
        self.lv.clock = self.time.now().floor() as i64;
        self.mobs.take_census(&mut self.lv);
        let awake = alive && self.sleep.is_none();
        host.input(self, w, awake);
        if !alive {
            self.hands_on.stop_eating(&mut self.player);
        } else if awake {
            let busy = self.hands_begin(w);
            host.clicks(self, w, busy);
            if !busy {
                self.hands_end(w);
            }
        }
        let events = std::mem::take(&mut self.hands_on.events);
        for e in &events {
            self.hands_event(e, w);
        }
        // 受伤、死亡、重生事件（mod-interaction-events D6），排在玩家每刻事件之前
        crate::bus::life_tick(&mut self.life, &mut self.player, &mut self.inv, w, &mut self.lv, &mut self.hands_on.note);
        // 客户端发给服务端的消息（mod-interaction-events D12），也在玩家每刻事件之前
        crate::bus::payload_tick(&mut self.player, &mut self.inv, w, &mut self.lv, &mut self.hands_on.note);
        self.vehicle_before(host);
        crate::bus::player_tick(self.ticks, &mut self.player, &mut self.inv, w, &mut self.lv, &mut self.hands_on.note);
        self.vehicle_after(host);
        // 上面几步交出的传送、开菜单（ftb-essentials-mod D2）
        self.answer(w);
        // 函数文件在世界更新之前（vanilla-commands D7）；命令改了时刻，这一刻余下的就按新的算
        self.command_tick(w);
        crate::pack_work::tick(&mut self.pack_work, self.ticks, &mut self.player, &mut self.inv, &mut self.lv, &mut self.drops.list);
        self.gear.tick(&mut self.player, &self.inv);
        self.carry_tick(w);
        // Carry On：抱着东西慢（创造也慢，slownessInCreative 能关）
        self.player.wings |= self.ess.fly;
        self.player.god |= self.ess.god;
        if self.ess.speed != 0 {
            self.player.set_speed_modifier(world::Identifier::AIR, Some(self.ess.speed as f32 / 100.0));
        }
        self.player.burden = self.inv.carry.as_ref().map_or(1.0, |l| l.burden_by(&sim::haul::rules(&self.lv.hooks), self.player.mode == GameMode::Creative));
        let (keys, aim) = (self.hands_on.keys, self.hands_on.aim);
        self.steer_tick();
        self.sit_tick(&*w, keys.shift);
        let mut t = Ticked { events, ran, ..Default::default() };
        if ran {
            self.world_part(w, &mut t);
        }
        let opts = self.client.opts;
        let ground;
        (t.before, ground) = self.body_tick(w, keys, &opts, alive, aim);
        let jumped = ground && !self.player.on_ground && self.player.delta.y > 0.0;
        host.guns(self, w, jumped);
        self.tick_maps(&*w);
        self.butcher_tick();
        if ran {
            t.picked = self.drops_part(w);
        }
        self.inv.tick();
        // 这一刻里不管怎么死的，物品栏都在这一刻掉出去（26.3 `ServerPlayer.die` 当场掉，vanilla-parity design.md D3）
        crate::bus::settle_death(&self.player, &mut self.inv, &mut self.lv);
        self.check_menu(w);
        self.ticks += 1;
        self.pass_time();
        let spent = began.elapsed().as_nanos() as u64;
        self.lv.tick.record(spent);
        if counted {
            self.lv.tick.end_sprint_tick(spent);
        }
        t
    }

    /// 只有世界的一刻（刻速超过 20 或冲刺时多出来的）：函数、生物和方块、掉落物、机器吐的东西、死亡结算、时间。
    /// 玩家的移动和手上的事不在这里；刻速走一步、记耗时由调用方做。
    pub fn world_only_tick<W: EditWorld>(&mut self, w: &mut W) -> Ticked {
        self.lv.clock = self.time.now().floor() as i64;
        self.command_tick(w);
        let mut t = Ticked { ran: true, before: self.player.pos, ..Default::default() };
        self.world_part(w, &mut t);
        t.picked = self.drops_part(w);
        crate::bus::settle_death(&self.player, &mut self.inv, &mut self.lv);
        self.pass_time();
        t
    }

    /// 世界这一步：生物、方块走一刻，再结算。
    fn world_part<W: EditWorld>(&mut self, w: &mut W, t: &mut Ticked) {
        let (shift, aim) = (self.hands_on.keys.shift, self.hands_on.aim);
        t.looks = self.world_tick(w, shift, aim);
        // 处理器交出的挥手命令（mod-interaction-events D10）：结算取走世界事件之前看一眼
        t.swing = crate::bus::has_swing(&self.lv);
        // 先结算（扣血、击退、掉落物），再由本地一侧照事件表放声音和粒子
        t.shows = self.settle(&Sight(&*w));
        self.rain_on(&*w);
    }

    /// 掉落物走一刻，机器吃吐物品。返回捡起来的在哪。
    fn drops_part<W: EditWorld>(&mut self, w: &mut W) -> Vec<DVec3> {
        let grab = self.player.mode != GameMode::Spectator && self.player.alive();
        let picked = self.drops.tick(&*w, &self.player, grab, &mut self.inv, &mut self.lv, self.player.mode == GameMode::Creative);
        self.machine_items(w);
        picked
    }

    /// 骑着：按住空格蓄力、松开起跳。
    fn steer_tick(&mut self) {
        if self.ride.is_none() {
            return;
        }
        let k = self.hands_on.keys;
        let jump = if k.jump {
            self.charge += 1;
            0.0
        } else {
            // LocalPlayer.aiStep：0.1 一刻涨到 1，按太久又回落到 0.8；AbstractHorse.onPlayerJump：至少 0.4
            let n = std::mem::take(&mut self.charge) as f32;
            let p = if n < 10.0 { n * 0.1 } else { 0.8 + 2.0 / (n - 9.0) * 0.1 };
            if n == 0.0 { 0.0 } else if p >= 0.9 { 1.0 } else { 0.4 + 0.4 * p / 0.9 }
        };
        self.steer(k, jump);
    }
}
