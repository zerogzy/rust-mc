//! 一个玩家一份的存档（openspec 变更 player-data）：`players/data/<uuid>.json`，照 26.3 的 `PlayerDataStorage`。
//!
//! 里面是 [`PlayerData`] 的字段平铺，加上跟着人走的重生点、末影箱、说过的提示。`world.json` 只记房主是谁。

use super::*;
use game::Game;
use protocol::Uuid;
use std::cell::Cell;
use std::collections::BTreeSet;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct PlayerFile {
    version: u32,
    #[serde(flatten)]
    pub data: PlayerData,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    respawn: Option<Respawn>,
    #[serde(default)]
    ender: Vec<Option<Item>>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    told: BTreeSet<String>,
    /// 还在等落脚点就走了：位置只是个占位，可能在半空，下次进来重新找。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    landing: bool,
    /// 命令引擎里跟着他走的：标签、学会的配方、进度（openspec 变更 commands-online design.md D6）。房主的还在 `world.json` 里。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    commands: Option<serde_json::Value>,
}

/// 重生点（`ServerPlayer.RespawnConfig`）。
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Respawn {
    pos: [i32; 3],
    yaw: f32,
    /// `spawnpoint` 定的才有；睡床定的没有。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pitch: Option<f32>,
}

impl PlayerFile {
    /// 正换在 `Game` 上面的那个人（[`Game::as_player`]）。
    pub fn of(g: &Game) -> Self {
        Self {
            version: VERSION,
            data: PlayerData::of(g),
            respawn: g.spawn.map(|(p, yaw)| Respawn { pos: p.to_array(), yaw, pitch: g.spawn_forced }),
            ender: g.lv.ender.iter().map(|&s| pack(s)).collect(),
            told: g.told.clone(),
            landing: !g.spawned,
            commands: g.cmd.engine.save_own(),
        }
    }

    /// 放回正换在上面的那个人身上。
    pub fn place(&self, g: &mut Game) {
        self.data.stand(g);
        self.data.hand_back(g);
        self.data.remount(g);
        g.spawn = self.respawn.as_ref().map(|r| (r.pos.into(), r.yaw));
        g.spawn_forced = self.respawn.as_ref().and_then(|r| r.pitch);
        for (to, s) in g.lv.ender.iter_mut().zip(&self.ender) {
            *to = unpack(s);
        }
        g.told = self.told.clone();
        if let Some(v) = &self.commands {
            g.cmd.engine.restore_own(v);
        }
        if self.landing {
            (g.spawned, g.respawning) = (false, g.spawn.is_some());
            if !g.respawning {
                g.go_to_spawn();
            }
        }
    }
}

impl PlayerData {
    /// 正换在 `Game` 上面的那个人，连他骑着的坐骑。
    pub fn of(g: &Game) -> Self {
        let vehicle = g.ride.and_then(|id| g.mobs.get(id)).filter(|m| m.alive());
        Self { root_vehicle: vehicle.map(|m| Box::new(MobData::of(m))), ..Self::capture(&g.player, &g.inv) }
    }

    /// 把跟着他走的坐骑放回世界，让他骑上（`ServerPlayer.loadAndSpawnParentVehicle`）。在 [`Self::stand`] 之后调。
    pub fn remount(&self, g: &mut Game) {
        let Some(d) = &self.root_vehicle else { return };
        let Some(m) = MobData::back(d, g.mobs.hooks()) else {
            world::log::warn(format!("玩家骑着的 {} 没有注册（模组卸掉了？），丢掉", d.kind));
            return;
        };
        g.mobs.restore(vec![m]);
        g.ride = g.mobs.list.last().map(|m| m.id);
    }

    /// 站回存档时的地方，血和饥饿照旧。
    pub fn stand(&self, g: &mut Game) {
        g.place(self.pos.into(), self.yaw, self.pitch);
        g.player.flying = self.flying;
        self.restore_vitals(&mut g.player);
    }

    /// 模组的附件和物品栏；放不下的扔在脚边。
    pub fn hand_back(&self, g: &mut Game) {
        let hooks = g.lv.hooks.clone();
        self.restore_attachments(&mut g.player, &hooks);
        for s in self.restore(&mut g.inv, &hooks) {
            g.drops.spawn_item(self.pos.into(), glam::DVec3::ZERO, s, 10);
        }
    }
}

impl WorldData {
    /// 把房主的东西拆出去，剩下的才是 `world.json`。没写房主是谁的算离线的那个名字。
    pub fn split(&mut self) -> Option<(Uuid, PlayerFile)> {
        let data = self.player.take()?;
        let id = *self.singleplayer_uuid.get_or_insert_with(|| UuidText(Uuid::offline_player(sim::hooks::command::PLAYER_NAME)));
        let pitch = self.spawn_forced.take();
        let respawn = self.level.spawn.take().map(|(pos, yaw)| Respawn { pos, yaw, pitch });
        let (ender, told) = (std::mem::take(&mut self.level.ender), std::mem::take(&mut self.ranch.told));
        Some((id.0, PlayerFile { version: VERSION, data, respawn, ender, told, landing: false, commands: None }))
    }

    /// 拼回来，成了旧存档读出来的样子。
    pub(super) fn adopt(&mut self, f: PlayerFile) {
        self.spawn_forced = f.respawn.as_ref().and_then(|r| r.pitch);
        self.level.spawn = f.respawn.map(|r| (r.pos, r.yaw));
        (self.level.ender, self.ranch.told, self.player) = (f.ender, f.told, Some(f.data));
    }
}

/// 写成 8-4-4-4-12 的 UUID。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UuidText(pub Uuid);

/// 从高到低四段的写法（`Mob::owner`）。
impl From<[i32; 4]> for UuidText {
    fn from(u: [i32; 4]) -> Self {
        Self(Uuid(u.iter().fold(0, |v, p| v << 32 | *p as u32 as u128)))
    }
}

impl From<UuidText> for [i32; 4] {
    fn from(u: UuidText) -> Self {
        [96, 64, 32, 0].map(|n| (u.0.0 >> n) as i32)
    }
}

impl Serialize for UuidText {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for UuidText {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        String::deserialize(d)?.parse().map(UuidText).map_err(serde::de::Error::custom)
    }
}

/// `world` = 世界目录。
pub fn path(world: &Path, id: Uuid) -> PathBuf {
    world.join("players").join("data").join(format!("{id}.json"))
}

pub(super) fn write_one(world: &Path, id: Uuid, f: &PlayerFile) -> Result<(), String> {
    let p = path(world, id);
    fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
    let b = serde_json::to_vec_pretty(f).map_err(|e| e.to_string())?;
    write(&p, &b).map_err(|e| e.to_string())
}

/// 读一个人的。没有、或者连备份都坏了是 None（坏的留着，写一条警告）；更新版本的游戏写的、读不了盘的报错。
pub fn read_one(world: &Path, id: Uuid) -> Result<Option<PlayerFile>, String> {
    let p = path(world, id);
    let damaged = Cell::new(false);
    let got = read(&p, |b| {
        let r = parse(b);
        damaged.set(matches!(r, Err(Fail::Damaged(_))));
        r
    });
    match got {
        Err(e) if damaged.get() => {
            world::log::warn(format!("{e}；当作没来过的玩家"));
            if p.exists() {
                let _ = fs::rename(&p, suffix(&p, ".damaged"));
            }
            Ok(None)
        }
        r => r,
    }
}

/// 世界列表用：只看一眼，坏了不改名、不写警告。
pub(super) fn peek(world: &Path, id: Uuid) -> Option<PlayerData> {
    let p = path(world, id);
    [suffix(&p, ".bak"), p].into_iter().rev().find_map(|f| Some(parse(&fs::read(f).ok()?).ok()?.data))
}

fn parse(b: &[u8]) -> Result<PlayerFile, Fail> {
    #[derive(Deserialize)]
    struct V {
        version: u32,
    }
    // 先只看版本号，理由同 `parse_world`
    if let Ok(v) = serde_json::from_slice::<V>(b)
        && v.version > VERSION
    {
        return Err(newer(v.version));
    }
    Ok(serde_json::from_slice::<PlayerFile>(b).map_err(|e| e.to_string())?)
}

impl Save {
    /// 这个人上次的样子。先看这次开局写过的：后台可能还没写到盘上。
    pub fn player(&self, id: Uuid) -> Result<Option<PlayerFile>, String> {
        match self.known.get(&id) {
            Some(f) => Ok(Some(f.clone())),
            None => read_one(&self.dir, id),
        }
    }

    /// 马上写这一个人（离开时，`PlayerList.remove`）。
    pub fn put_player(&mut self, id: Uuid, f: PlayerFile) {
        self.known.insert(id, f.clone());
        if let Some(tx) = &self.tx {
            let _ = tx.send(Job { world: None, players: vec![(id, f)] });
        }
    }
}
