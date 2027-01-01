//! 移动由客户端算的玩家：收他报来的位置，检查，不对就拉回（openspec 变更 prediction-move）。
//! 照 `ServerGamePacketListenerImpl.handleMovePlayer`。单人不走这里（[`Game::walks`] 是 None）。
//!
//! 和原版不同：
//! - 移动的包走不可靠通道，会丢会乱，所以每刻都发，每个带递增的序号，旧的扔掉；还带客户端照做过的最后一次传送的编号，
//!   传送之前发的就认得出来。原版靠 TCP 的先后。
//! - 传送走可靠通道，一定会到，所以不像原版那样 20 刻没回就重发。
//! - 一刻里收到几个位置都照走；原版第二个就断开，那是因为它的客户端一刻只发一个，我们这里网络一抖就会挤在一起。

use crate::Game;
use glam::DVec3;
use sim::collide::Blocks;
use sim::commands::Turn;
use sim::mob::Mobs;
use sim::level::View;
use sim::player::remote::{REST, most_floating};
use sim::player::{Keys, Player};

/// 一刻里最多留多少步，多的扔掉旧的。
const MOST: usize = 40;
/// 一刻走多远算太快（距离的平方），张着鞘翅的另算。
const FAST: f64 = 100.0;
const FAST_GLIDING: f64 = 300.0;

/// 客户端报来的一步。数都是有限的，收包的地方查过。
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    /// 他照做过的最后一次传送；None = 原版的移动包，没有写，按收到过的回执算。
    pub teleport: Option<i32>,
    /// 传送的回执和原版的移动包没有序号。
    pub seq: Option<i32>,
    /// None = 没动。
    pub pos: Option<DVec3>,
    /// (yRot, xRot)，None = 没转。
    pub turn: Option<[f32; 2]>,
    pub on_ground: bool,
    pub horizontal_collision: bool,
}

/// 要告诉客户端的：到这里来，速度清零。
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub id: i32,
    pub pos: DVec3,
    pub turn: Turn,
}

/// 骑手报来的坐骑的一步（openspec 变更 net-mounts）。数都是有限的，收包的地方查过。
#[derive(Clone, Debug, PartialEq)]
pub struct Rein {
    pub vehicle: u32,
    /// 他一共收到过几次拉回。
    pub pulls: i32,
    pub seq: i32,
    pub pos: DVec3,
    pub yaw: f32,
    pub on_ground: bool,
}

#[derive(Debug, Default)]
pub struct Walk {
    /// (他照做过的最后一次传送, 这一步)
    queue: Vec<(i32, Report)>,
    /// 最后一次传送的编号。
    id: i32,
    seq: i32,
    /// 收到过的最后一次回执。
    accepted: i32,
    /// 上一刻走完他在哪、朝哪；对不上就是服务端自己挪了他。None = 刚进来。
    at: Option<(DVec3, [f32; 2])>,
    pub out: Vec<Place>,
    /// 每次转头之前有几次待发的传送。两种包共用可靠有序的动作通道。
    pub rotations: Vec<(usize, sim::commands::Rotation)>,
    reins: Vec<Rein>,
    rein_seq: i32,
    /// 坐骑一共拉回过几次。
    pulls: i32,
    /// 要告诉他的拉回：坐骑在哪，(yRot, xRot)。
    pub pulled: Vec<(DVec3, [f32; 2])>,
    /// 按过潜行，坐骑还没看。按一下就松开的，两个包会挤在一刻里。
    pub off: bool,
    /// 附在别的实体上看（openspec 变更 net-dialogs-camera design.md D3）。
    watching: bool,
    /// 不许没有许可地浮在空中（`allow-flight=false`），专用服务器设。
    pub no_flight: bool,
    /// 自己走的、骑着的，各浮了多久。
    afloat: Afloat,
    led: Afloat,
    /// 这一刻是自己走的。
    stepped: bool,
    /// 连着几刻没有报来的步子。
    quiet: u8,
}

/// 浮在空中多久了（`clientIsFloating`、`aboveGroundTickCount`）。没有报新位置的，照上一次的算。
#[derive(Debug, Default)]
struct Afloat {
    now: bool,
    ticks: u32,
    /// 太久了，要踢。
    over: bool,
}

impl Afloat {
    fn tick(&mut self, most: u32) {
        if !self.now {
            self.ticks = 0;
            return;
        }
        self.ticks += 1;
        self.over |= self.ticks > most;
    }

    fn reset(&mut self) {
        (self.now, self.ticks) = (false, 0);
    }
}

impl Walk {
    /// 浮得太久，该踢了。
    pub fn floated_too_long(&self) -> bool {
        self.afloat.over || self.led.over
    }

    /// 最后一次传送的回执收到了：从这以后，没写传送编号的原版移动包才算数。
    pub fn receipted(&self) -> bool {
        self.accepted == self.id
    }

    /// 收下一步。晚到的旧包不要，返回 false。
    pub fn report(&mut self, r: Report) -> bool {
        if let Some(seq) = r.seq {
            if seq.wrapping_sub(self.seq) <= 0 {
                return false;
            }
            self.seq = seq;
        }
        if self.queue.len() >= MOST {
            self.queue.remove(0);
        }
        let teleport = r.teleport.unwrap_or(self.accepted);
        self.accepted = teleport;
        self.queue.push((teleport, r));
        true
    }

    /// 收坐骑的下一步。晚到的旧包不要，返回 false。
    pub fn rein(&mut self, r: Rein) -> bool {
        if r.seq.wrapping_sub(self.rein_seq) <= 0 {
            return false;
        }
        self.rein_seq = r.seq;
        if self.reins.len() >= MOST {
            self.reins.remove(0);
        }
        self.reins.push(r);
        true
    }

    /// 没骑着的一刻：晚到的坐骑位置、按过的潜行不留给下一次骑。
    pub(crate) fn afoot(&mut self) {
        self.reins.clear();
        self.off = false;
        self.led.reset();
    }

    /// 坐骑的一刻：照他报的走，不对就拉回。`check` = 查不查走得太快。
    fn lead(&mut self, mobs: &mut Mobs, v: &impl View, id: u32, check: bool) {
        let Some(first) = mobs.get(id).map(|m| m.pos) else { return };
        mobs.hold(id);
        let mut n = 0;
        for r in std::mem::take(&mut self.reins) {
            // 换坐骑之前、拉回之前发的
            if r.vehicle != id || r.pulls != self.pulls {
                continue;
            }
            n += 1;
            let steps = if n > 5 { 1 } else { n };
            let to = r.pos.clamp(DVec3::new(-3.0e7, -2.0e7, -3.0e7), DVec3::new(3.0e7, 2.0e7, 3.0e7));
            let fast = check && (to - first).length_squared() > FAST * steps as f64;
            if (fast || !mobs.led_to(v, id, to, r.yaw, r.on_ground))
                && let Some(m) = mobs.get(id)
            {
                self.pulls = self.pulls.wrapping_add(1);
                self.pulled.push((m.pos, [m.yaw, m.pitch]));
            } else {
                self.led.now = self.no_flight && mobs.floats(v, id);
            }
        }
        let gravity = mobs.get(id).map_or(0.0, |m| m.attribute_value(sim::attribute::GRAVITY));
        self.led.tick(most_floating(gravity));
    }

    fn place(&mut self, pos: DVec3, turn: Turn) {
        self.id = self.id.wrapping_add(1);
        self.out.push(Place { id: self.id, pos, turn });
    }

    /// 被传送到 `p` 现在的地方了。当场就告诉他，不等那里的区块：区块没到的人不走刻，等到 [`Self::begin`] 才说的话，他一直
    /// 留在原处。传到原地的也算，浮空的刻数清零（`ServerPlayer.teleportTo`、`ServerGamePacketListenerImpl.teleport`）。
    ///
    /// `turn` = 朝向怎么说；没写朝向的保持客户端自己的。
    pub(crate) fn moved(&mut self, p: &Player, turn: Turn) {
        // 附着时被传送的不附着了，朝向是对象的（`ServerPlayer.teleportTo` 先 `setCamera(this)`，那里说的是绝对的）
        if std::mem::take(&mut self.watching) {
            self.at = None;
        }
        self.sent(p, turn);
        self.at = Some((p.pos, [p.y_rot, p.x_rot]));
    }

    /// 下次告诉他在哪时朝向说绝对的。
    pub(crate) fn face(&mut self) {
        self.at = None;
    }

    /// 告诉他 `p` 现在在哪。相对的朝向只有上次说过以后服务端没有另外转过他才行，转过就说绝对的。
    fn sent(&mut self, p: &Player, mut turn: Turn) {
        let now = [p.y_rot, p.x_rot];
        for (axis, (relative, by)) in turn.0.iter_mut().enumerate() {
            // 他照上次说的加上 `by` 会朝哪，和服务端现在的差多少。偏航客户端不收回 ±180 以内，服务端收，差整圈不算；俯仰两边都截住
            let off = self.at.map_or(f32::MAX, |(_, was)| match axis {
                0 => (now[0] - *by - was[0].rem_euclid(360.0) + 180.0).rem_euclid(360.0) - 180.0,
                _ => now[1] - (was[1] + *by).clamp(-90.0, 90.0),
            });
            if *relative && off.abs() > 1e-3 {
                (*relative, *by) = (false, now[axis]);
            }
        }
        self.place(p.pos, turn);
        // `resetFlyingTicks`
        (self.afloat.ticks, self.led.ticks) = (0, 0);
    }

    pub(crate) fn rotated(&mut self, p: &Player, rotation: sim::commands::Rotation) {
        self.rotations.push((self.out.len(), rotation));
        self.looked([p.y_rot, p.x_rot]);
    }

    /// 他自己说朝着哪（`ServerboundLook`），不是服务端转了他。
    pub fn looked(&mut self, turn: [f32; 2]) {
        if let Some((_, was)) = &mut self.at {
            *was = turn;
        }
    }

    /// 身体的一刻之前：上一刻以后服务端挪过他没有。`carried` = 骑着、坐着，跟着坐骑走的不算。
    pub(crate) fn begin(&mut self, p: &Player, carried: bool) {
        let now = (p.pos, [p.y_rot, p.x_rot]);
        if self.at.is_none() || !carried && self.at != Some(now) {
            self.sent(p, Turn::KEEP);
        }
    }

    /// 身体的一刻里，看过还附不附着以后调。附着时位置和朝向都照对象，他报的不要；看回自己的那一刻告诉他人在哪，
    /// 不然他接着报附身之前的地方（`ServerPlayer.setCamera` 也传送一次）。
    pub(crate) fn watch(&mut self, p: &Player, now: bool) {
        if std::mem::replace(&mut self.watching, now) && !now {
            self.place(p.pos, Turn::to([p.y_rot, p.x_rot]));
        }
        if now {
            self.queue.clear();
        }
    }

    /// 自己走的一刻。`check` = (查不查走得太快, 张着鞘翅时查不查)。
    pub(crate) fn step(&mut self, p: &mut Player, w: &impl Blocks, keys: Keys, check: (bool, bool)) {
        p.remote_tick(w, keys, |p| {
            let first = p.pos;
            let mut n = 0;
            for (teleport, r) in std::mem::take(&mut self.queue) {
                if !self.turn(p, teleport, &r) {
                    continue;
                }
                let to = r.pos.unwrap_or(p.pos).clamp(DVec3::new(-3.0e7, -2.0e7, -3.0e7), DVec3::new(3.0e7, 2.0e7, 3.0e7));
                n += 1;
                let (checked, most) = if p.gliding > 0 { (check.0 && check.1, FAST_GLIDING) } else { (check.0, FAST) };
                let steps = if n > 5 { 1 } else { n };
                let from = p.pos;
                let fast = checked && (to - first).length_squared() - p.delta.length_squared() > most * steps as f64;
                if fast || !p.moved_to(w, to, r.on_ground, r.horizontal_collision) {
                    self.place(p.pos, Turn::KEEP);
                } else {
                    p.reported = Some(p.pos - from);
                    self.afloat.now = self.no_flight && p.floats(w);
                }
            }
            // 停下来就不报了。隔一刻没有可能只是晚到，两刻没有才当他停了
            self.quiet = if n > 0 { 0 } else { self.quiet.saturating_add(1) };
            if self.quiet >= 2 || p.reported.is_none() {
                p.reported = Some(DVec3::ZERO);
            }
        });
        if !p.alive() {
            self.afloat.reset();
        }
        self.afloat.tick(p.most_floating());
        self.stepped = true;
    }

    /// 身体的一刻之后。骑着、坐着、睡着、死了的位置不归他，报来的只取朝向。
    pub(crate) fn end(&mut self, p: &mut Player) {
        if !std::mem::take(&mut self.stepped) {
            self.afloat.reset();
            // 骑着、坐着的跟着坐骑走
            p.reported = None;
        }
        for (teleport, r) in std::mem::take(&mut self.queue) {
            self.turn(p, teleport, &r);
        }
        p.delta = REST;
        self.at = Some((p.pos, [p.y_rot, p.x_rot]));
    }

    /// 照着转头。返回这一步算不算数：传送之前发的不算，朝向也不要，传送可能换了朝向。
    fn turn(&self, p: &mut Player, teleport: i32, r: &Report) -> bool {
        if teleport != self.id {
            return false;
        }
        if let Some([y, x]) = r.turn {
            (p.y_rot, p.x_rot) = (y, x.clamp(-90.0, 90.0));
        }
        true
    }
}

impl Game {
    /// 手里有胡萝卜钓竿。
    pub(crate) fn holds_rod(&self) -> bool {
        [self.inv.selected_stack(), self.inv.offhand.clone()].iter().flatten().any(|s| s.name() == "carrot_on_a_stick")
    }

    /// 自己正驾驶着的坐骑：往哪走听自己的。
    pub fn driving(&self) -> Option<u32> {
        self.ride.filter(|&id| self.mobs.driven(id, self.holds_rod()))
    }

    /// 坐骑由他的客户端走的人，骑着的一刻。
    pub(crate) fn lead_tick(&mut self, id: u32, v: &impl View) {
        let check = self.walk_check().0;
        let (shift, alive, driven) = (self.hands_on.keys.shift, self.player.alive(), self.driving().is_some());
        let Some(walk) = &mut self.walks else { return };
        if std::mem::take(&mut walk.off) || shift || !alive || !self.mobs.seats(id) {
            walk.reins.clear();
            self.get_off(id);
        } else if driven {
            walk.lead(&mut self.mobs, v, id, check);
        } else {
            walk.reins.clear();
        }
    }

    /// 走得太快查不查：规则，加上世界停着的时候不查。
    pub(crate) fn walk_check(&self) -> (bool, bool) {
        use sim::gamerules::Rule;
        let rules = &self.lv.game_rules;
        (rules.on(Rule::PLAYER_MOVEMENT_CHECK) && self.lv.tick.runs(), rules.on(Rule::ELYTRA_MOVEMENT_CHECK))
    }
}
