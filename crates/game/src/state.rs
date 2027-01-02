//! 权威状态：以后归服务端的那一半（openspec 变更 authority-split）。
//!
//! 本地的那一半（相机、按键、手的动画、待打开的界面）在 `camera::Controller`，它拿着一个 `Game`。

use glam::{DVec3, IVec3};
use sim::hooks::TimeCtx;
use sim::player::{GameMode, Player};
use crate::drops::Drops;
use crate::time::Time;

/// 一刻多少秒。
pub const TICK: f64 = 0.05;

/// 要本地一侧显示的提示。
#[derive(Clone, Debug)]
pub enum Out {
    /// 快捷栏上方的一行字（语言文件里的键、依次填的东西）。
    Say(&'static str, Vec<sim::uses::Arg>),
    /// 带参数的提示。
    Note(&'static str, Vec<String>),
    /// 指令开了一个随身的界面（容器已经开好）：哪种菜单、当它是哪种方块、标题换成什么（ClientboundOpenScreenPacket）。
    Open { menu: sim::uses::Menu, state: world::BlockId, label: Option<sim::hooks::command::Text> },
    /// 开着的界面该关了：方块不在了、走远了（ClientboundContainerClosePacket）。
    Close,
}

/// 每人一份的字段（`player`、`inv`、`sleep`、`menu`……）装的是正轮到的那个人，别人的在 `others`，见 [`crate::someone`]。
/// 加每人一份的字段时 [`crate::Someone`] 里也要加。
pub struct Game {
    /// 正轮到的是谁（实体编号）。单人一直是 `mob::PLAYER`。
    pub id: u32,
    /// 0 号位上有没有人；专用服务器没人的时候是 false。
    pub present: bool,
    /// 别的玩家。
    pub others: Vec<crate::Someone>,
    /// 上一次数的：(不旁观的人数, 睡着几个)，变了才提示（`SleepStatus`）。
    pub slept: (usize, usize),
    pub player: Player,
    pub inv: crate::inventory::Inventory,
    /// 世界里自己会动的东西：红石、水、庄稼、箱子里的东西……
    pub lv: sim::level::Level,
    pub mobs: sim::mob::Mobs,
    /// 掉落物。
    pub drops: Drops,
    /// 没轮到的世界，见 [`crate::levels`]。加每个世界一份的字段时 [`crate::levels::Parked`] 里也要加。
    pub(crate) elsewhere: Vec<crate::levels::Parked>,
    /// 多世界时的打开顺序。临时换上任何一个世界都不影响选择器遍历的次序。
    pub(crate) level_order: Vec<world::Identifier>,
    /// 这个世界连续几刻没有玩家、也没有强制加载的区块（`ServerLevel.emptyTime`）。
    pub(crate) empty: u32,
    pub time: Time,
    /// 一共跑了多少物理 tick（测试用）。
    pub ticks: u64,
    /// 模拟多远（区块）。
    pub sim_radius: i32,
    /// 走一刻时跳过还没落脚的人（[`Self::ready`]），别人和世界照走。单人由客户端等，等到了才走刻。
    pub waits: bool,
    pub spawned: bool,
    /// 刚从存档放下来：要是埋在地里（地形变过），挪到地面上。
    pub settle: bool,
    /// 从什么时候开始找能落脚的陆地。
    pub search: Option<std::time::Instant>,
    /// 世界出生点（26.3 `LevelData.getRespawnData`）。None = 这种世界没有，用原点。
    pub world_spawn: Option<IVec3>,
    /// 世界出生点的朝向：偏航、俯仰（`RespawnData.yaw`、`pitch`；`setworldspawn` 定）。
    pub world_spawn_angle: [f32; 2],
    /// 正在世界出生点周围找落脚的地方。
    pub seek: Option<crate::spawn::Search>,
    /// 点了重生，等重生点那一列加载好。
    pub respawning: bool,
    /// 重生点：床头、朝向。
    pub spawn: Option<(IVec3, f32)>,
    /// 重生点是 `spawnpoint` 定的（`RespawnConfig.forced`）：不用是床，值是俯仰角。None = 睡床定的。
    pub spawn_forced: Option<f32>,
    /// 床上躺着：(床头, 躺了几刻)。
    pub sleep: Option<(IVec3, u32)>,
    /// 有人躺下、起来了，还没写进世界的床：(床头, 有没有人)，由 [`Self::settle_beds`] 写（openspec 变更 village-blocks D1）。
    pub beds: Vec<(IVec3, bool)>,
    /// 画面黑到哪了（Player.sleepCounter：醒来后 100..110 淡出）。
    pub sleep_timer: u32,
    /// 睡够了，该跳到早上。
    pub morning: bool,
    /// 骑着谁。
    pub ride: Option<u32>,
    /// 手：挖到哪了、吃着什么。
    pub hands_on: crate::interact::Interact,
    /// 坐在哪件家具上。
    pub seat: Option<crate::body::Seat>,
    /// 分流带给玩家定的方向（persistentData conveyorDir）。
    pub belt_split: Vec<(IVec3, u8)>,
    pub belt_chute: (Option<IVec3>, u64, u64),
    /// 精妙背包升级的冷却。
    /// 结构模板里带的、引擎没有的实体种类，各跳过了几只（openspec 变更 terrain-structures，design.md D7；不存档）。
    pub absent_mobs: std::collections::BTreeMap<String, u32>,
    /// 受伤、死亡、重生事件的每刻分发用：上一刻活没活着、刚重生留下的旧玩家（mod-interaction-events design.md D6；不存档）。
    pub life: sim::hooks::Life,
    /// 原版命令和函数文件（openspec 变更 vanilla-commands）。
    pub cmd: crate::cmd::State,
    /// 这个世界允不允许作弊（`LevelSettings.allowCommands`）：玩家有没有命令权限看它。
    pub allow_commands: bool,
    /// 对局域网开放（openspec 变更 open-to-lan）。不存档。
    pub lan: crate::lan::Lan,
    /// 等本地一侧取走的提示。
    pub out: Vec<Out>,
    /// 开着的容器；没开方块时是自己的物品栏（openspec 变更 menu-actions D1）。
    pub menu: crate::menu::Container,
    /// 上一个容器的编号（ServerPlayer.nextContainerCounter：1..=100 循环）。
    pub menu_id: i32,
    /// 开着的背包界面。
    /// 等界面取走的声音、虚影、提示。
    pub ui_out: Vec<crate::menu::UiOut>,
    /// 动作当场给出的表现，等本地一侧取走；没取的和这一刻的一起发。
    pub shows: Vec<crate::Show>,
    /// 身上的护甲（openspec 变更 game-tick D5）。
    pub gear: crate::gear::Gear,
    /// 骑着的时候空格按了几刻。
    pub charge: u32,
    /// 单独给了他哪一级命令权限（`ops.json`）；None = 看 `allow_commands`。
    pub op: Option<sim::hooks::command::PermissionLevel>,
    /// 客户端报上来的设置（`ServerboundClientInformationPacket`）。
    pub client: crate::step::Client,
    /// 他在自己的客户端里走路，这里只照他报的放；None = 由这里按输入走（单人）。
    pub walks: Option<crate::walk::Walk>,
    /// 生物前几刻在哪，联机时打它们用。`server::Server` 每刻记。
    pub past: crate::past::Past,
    /// 上一刻各段花了多久，按做的先后（openspec 变更 parallel-tick 1.1）；世界里面的另记在 `lv.laps`、`mobs.laps`。
    pub laps: profile::Laps,
}

impl Game {
    pub fn new(pos: DVec3, mode: GameMode) -> Self {
        Self {
            id: sim::mob::PLAYER,
            present: true,
            others: Vec::new(),
            slept: (0, 0),
            player: Player::new(pos, mode),
            inv: Default::default(),
            lv: sim::level::Level::new(1),
            mobs: sim::mob::Mobs::new(1),
            drops: Drops::new(),
            elsewhere: Vec::new(),
            level_order: Vec::new(),
            empty: 0,
            time: Time::new(0.0),
            ticks: 0,
            sim_radius: 8,
            waits: false,
            spawned: false,
            settle: false,
            search: None,
            world_spawn: None,
            world_spawn_angle: [0.0; 2],
            seek: None,
            respawning: false,
            spawn: None,
            spawn_forced: None,
            sleep: None,
            beds: Vec::new(),
            sleep_timer: 0,
            morning: false,
            ride: None,
            hands_on: Default::default(),
            seat: None,
            belt_split: Vec::new(),
            belt_chute: (None, 0, 0),
            absent_mobs: Default::default(),
            life: Default::default(),
            cmd: Default::default(),
            allow_commands: mode == GameMode::Creative,
            lan: Default::default(),
            out: Vec::new(),
            menu: crate::menu::Container::own(false, &sim::hooks::SlotTable::empty()),
            menu_id: 0,
            ui_out: Vec::new(),
            shows: Vec::new(),
            past: Default::default(),
            laps: Default::default(),
            gear: Default::default(),
            charge: 0,
            op: None,
            client: Default::default(),
            walks: None,
        }
    }

    /// 玩家的命令权限：允许作弊时单人房主是最高一级，不允许时是 0 级（`PlayerList.isOp`、`MinecraftServer.getProfilePermissions`）。
    pub fn command_level(&self) -> sim::hooks::command::PermissionLevel {
        use sim::hooks::command::PermissionLevel as L;
        self.op.unwrap_or(if self.allow_commands { L::Owners } else { L::All })
    }

    /// 给时间服务看的这一刻。
    pub(crate) fn time_ctx(&self) -> TimeCtx {
        TimeCtx { now: self.time.now(), sleeping: self.enough_sleeping() }
    }

    /// 不旁观的人各睡了几刻（没躺着是 None）。
    fn sleepers(&self) -> impl Iterator<Item = Option<u32>> + '_ {
        let me = (self.present, self.player.mode, self.sleep, self.sleep_timer);
        std::iter::once(me)
            .chain(self.others.iter().map(|o| (o.present, o.player.mode, o.sleep, o.sleep_timer)))
            .filter(|p| p.0 && p.1 != GameMode::Spectator)
            .map(|p| p.2.map(|_| p.3))
    }

    /// 要几个人睡着才跳过夜晚（`SleepStatus.sleepersNeeded`）：max(1, ⌈人数 × 规则 `players_sleeping_percentage` ÷ 100⌉)。
    fn sleepers_needed(&self, active: usize) -> usize {
        let percent = self.lv.game_rules.get(sim::gamerules::Rule::PLAYERS_SLEEPING_PERCENTAGE);
        ((active as f32 * percent as f32 / 100.0).ceil() as usize).max(1)
    }

    /// 睡着的玩家够不够跳过夜晚（`SleepStatus.areEnoughSleeping`）。
    pub fn enough_sleeping(&self) -> bool {
        self.deep_sleep().is_some()
    }

    /// 睡着的人够数时，够数的那么多人都至少睡了几刻；不够是 None。
    fn deep_sleep(&self) -> Option<u32> {
        let all: Vec<Option<u32>> = self.sleepers().collect();
        let mut ticks: Vec<u32> = all.iter().flatten().copied().collect();
        ticks.sort_unstable_by(|a, b| b.cmp(a));
        ticks.get(self.sleepers_needed(all.len()) - 1).copied()
    }

    /// 有几个玩家时，睡着的人数变了就告诉每个人（`ServerLevel.updateSleepingPlayerList`、`announceSleepStatus`）。
    /// 单人不提示（原版单人没开放局域网时也不提示）。
    pub(crate) fn announce_sleep(&mut self) {
        let (mut active, mut sleeping) = (0, 0);
        for s in self.sleepers() {
            active += 1;
            sleeping += s.is_some() as usize;
        }
        let old = std::mem::replace(&mut self.slept, (active, sleeping));
        // `ServerLevel.canSleepThroughNights`
        let can = self.lv.game_rules.get(sim::gamerules::Rule::PLAYERS_SLEEPING_PERCENTAGE) <= 100;
        if self.crowd() < 2 || old == self.slept || old.1 == 0 && sleeping == 0 || !can {
            return;
        }
        let needed = self.sleepers_needed(active);
        let say = if sleeping >= needed {
            Out::Say("sleep.skipping_night", Vec::new())
        } else {
            Out::Say("sleep.players_sleeping", vec![sim::uses::Arg::Num(sleeping as i32), sim::uses::Arg::Num(needed as i32)])
        };
        for o in self.others.iter_mut().filter(|o| o.present) {
            o.out.push(say.clone());
        }
        if self.present {
            self.out.push(say);
        }
    }

    /// 到早上了：躺着的各记一笔，轮到他的时候醒。
    fn call_morning(&mut self) {
        self.morning |= self.sleep.is_some();
        for o in &mut self.others {
            o.morning |= o.sleep.is_some();
        }
        // 一起醒的不提示（`wakeUpAllPlayers` 先把睡着的人数清零）
        self.slept.1 = 0;
    }

    /// 世界时间走一刻（一刻的最后）。规则 `advance_time` 关着时不走（`ServerLevel.tickTime`）。
    pub fn pass_time(&mut self) {
        // 冻结着（`tick freeze`）：时间不走
        if !self.lv.tick.runs() {
            return self.time.hold();
        }
        if !self.lv.game_rules.on(sim::gamerules::Rule::ADVANCE_TIME) {
            self.time.hold();
            // 睡够 100 刻照样醒，时间不动（`ServerLevel.tick` 里只有拨钟看这条规则）
            if self.deep_sleep().is_some_and(|n| n >= 100) {
                self.call_morning();
            }
            return;
        }
        let sleeping = self.deep_sleep();
        let service = self.lv.hooks.time_service();
        let (mut rate, through) = (service.rate(&self.time_ctx()), service.sleeps_through());
        // 睡着时走到早上的快慢不受 `time rate` 影响
        if sleeping.is_none() || !through {
            rate *= self.lv.clock_rate;
        }
        // `time pause` 停着时和面板上的暂停一样：睡够 100 刻照样到早上
        let paused = self.time.paused;
        self.time.paused |= self.lv.clock_rate == 0.0;
        let dawn = self.time.step(rate, sleeping, through);
        self.time.paused = paused;
        if dawn {
            self.call_morning();
        }
    }

    /// 刚生成的列里结构带的生物（`ChunkStore::spawned`）：引擎有的放一只，不会走远就消失；没有的跳过、计数
    /// （规格 vanilla-structures「结构里的生物」）。
    pub fn settle_structure_mobs(&mut self, w: &mut impl crate::access::EditWorld, mobs: Vec<world::generator::Mob>) {
        if mobs.is_empty() {
            return;
        }
        let absent = self.with_engine(w, |engine, host| mobs.into_iter().filter(|m| !engine.load_structure_mob(host, m)).collect::<Vec<_>>());
        for m in absent {
            *self.absent_mobs.entry(m.id).or_default() += 1;
        }
    }

    /// 刚生成的列里结构带的方块实体数据（`ChunkStore::block_data`）载入世界：箱子的战利品表、告示牌的字这些
    /// （openspec 变更 vanilla-extra-villages，design.md D3）。
    pub fn settle_structure_data(&mut self, w: &mut impl crate::access::EditWorld, list: impl IntoIterator<Item = world::generator::BlockData>) {
        let mut list = list.into_iter().peekable();
        if list.peek().is_none() {
            return;
        }
        crate::access::edit(w, &mut self.lv, |e| list.for_each(|d| sim::commands::load_structure_data(e, &d)));
    }

    /// 等地形加载，这一帧不跑刻：世界时间照走。
    pub fn wait(&mut self, dt: f64) {
        for _ in 0..self.time.wait(dt, TICK) {
            self.pass_time();
        }
    }
}
