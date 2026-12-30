//! 存着的数据（design.md D1）。照 util/FTBEPlayerData.java、FTBEWorldData.java、SavedTeleportManager.java、TeleportPos.java。

use modapi::{Actor, AttachKey, AttachmentType, Cmd, Ctx, DVec3, Holder, IVec3, Registrar, SavedStacks};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// `TeleportPos`：一格，和朝向 [偏航, 俯仰]（没有时用传送那一刻的）。
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "Saved", into = "Saved")]
pub struct TeleportPos {
    pub pos: IVec3,
    pub rot: Option<[f32; 2]>,
}

/// 存档里的 [`TeleportPos`]。
type Saved = ([i32; 3], Option<[f32; 2]>);

impl From<Saved> for TeleportPos {
    fn from((pos, rot): Saved) -> Self {
        Self { pos: pos.into(), rot }
    }
}
impl From<TeleportPos> for Saved {
    fn from(p: TeleportPos) -> Self {
        (p.pos.to_array(), p.rot)
    }
}

impl TeleportPos {
    /// `new TeleportPos(player)`
    pub fn of(a: &Actor) -> Self {
        let p = a.player;
        Self { pos: block_pos(p.pos), rot: Some([p.y_rot, p.x_rot]) }
    }

    /// `distanceString`（只有一个维度）
    pub fn distance(&self, origin: IVec3) -> String {
        let d = (self.pos - origin).as_dvec3();
        format!("{}m", (d.x * d.x + d.z * d.z).sqrt() as i32)
    }
}

/// `BlockPos.containing`
pub fn block_pos(p: DVec3) -> IVec3 {
    p.floor().as_ivec3()
}

/// `SavedTeleportManager`：名字（小写）→ 地方。
pub type Places = BTreeMap<String, TeleportPos>;

/// `FTBEPlayerData`
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PlayerData {
    pub fly: bool,
    pub god: bool,
    pub homes: Places,
    /// 最近的在最后。
    pub teleport_history: Vec<TeleportPos>,
    /// 套件 → 上次领的时间（毫秒）。
    pub kit_use_times: BTreeMap<String, i64>,
}

impl PlayerData {
    /// `addTeleportHistory`
    pub fn add_history(&mut self, p: TeleportPos) {
        // FTBEConfig.MAX_BACK
        const MAX: usize = 10;
        self.teleport_history.push(p);
        let over = self.teleport_history.len().saturating_sub(MAX);
        self.teleport_history.drain(..over);
    }
}

/// `Kit`
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Kit {
    pub items: SavedStacks,
    /// 秒；0 是没有冷却，负数是只能领一次。
    pub cooldown: i64,
    pub auto_grant: bool,
}

pub type Kits = BTreeMap<String, Kit>;

/// 各种传送上次用的时间（毫秒，`WarmupCooldownTeleporter.lastRun`），不存档。下标是 [`Teleporter`]。
pub type LastRun = [i64; 5];

/// `FTBEPlayerData` 里的各个 `WarmupCooldownTeleporter`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Teleporter {
    Back,
    Spawn,
    Warp,
    Home,
    Rtp,
}

impl Teleporter {
    /// `FTBEConfig` 里的冷却（秒）。
    pub fn cooldown(self) -> i64 {
        match self {
            Self::Back => 30,
            Self::Spawn | Self::Warp | Self::Home => 10,
            Self::Rtp => 600,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Keys {
    player: AttachKey<PlayerData>,
    pub last_run: AttachKey<LastRun>,
    /// 速度属性上的修饰符（倍数），死后没有。
    speed: AttachKey<Option<f32>>,
    pub warps: AttachKey<Places>,
    pub kits: AttachKey<Kits>,
}

impl Keys {
    pub fn register(r: &mut Registrar) -> Self {
        Self {
            player: r.attachment("player_data", AttachmentType::builder(PlayerData::default).serialize().copy_on_death().build()),
            last_run: r.attachment("last_run", AttachmentType::builder(LastRun::default).build()),
            speed: r.attachment("speed_boost", AttachmentType::builder(|| None).serialize().build()),
            warps: r.attachment("warps", AttachmentType::builder(Places::new).serialize().build()),
            kits: r.attachment("kits", AttachmentType::builder(Kits::new).serialize().build()),
        }
    }

    pub fn player(&self, ctx: &Ctx) -> PlayerData {
        ctx.data(Holder::Player, self.player)
    }
    pub fn player_of(&self, s: &modapi::CommandSource) -> PlayerData {
        s.player_data(self.player)
    }
    pub fn speed(&self, ctx: &Ctx) -> Option<f32> {
        ctx.data(Holder::Player, self.speed)
    }

    pub fn save_player(&self, d: PlayerData) -> Cmd {
        Cmd::set_data(Holder::Player, self.player, d)
    }
    pub fn save_last_run(&self, d: LastRun) -> Cmd {
        Cmd::set_data(Holder::Player, self.last_run, d)
    }
    pub fn save_speed(&self, d: Option<f32>) -> Cmd {
        Cmd::set_data(Holder::Player, self.speed, d)
    }
    pub fn save_warps(&self, d: Places) -> Cmd {
        Cmd::set_data(Holder::Server, self.warps, d)
    }
    pub fn save_kits(&self, d: Kits) -> Cmd {
        Cmd::set_data(Holder::Server, self.kits, d)
    }
}

/// `System.currentTimeMillis()`
pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}
