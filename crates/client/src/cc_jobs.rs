//! CC 电脑要主线程做的事（mainThread = true 的那些）：radar（RadarApi + RadarService + LegacyRadarValues）、
//! pocketloc（PocketLocationApi）。sim 那边只知道方块，玩家、动物在客户端，所以在这里做完交回去。
//! 结构（Sable 的物理块）还没有，structures 一直是空表。

use glam::DVec3;
use sim::level::Level;
use sim::mob::Mobs;
use sim::player::Player;
use sim::tech::cc::Job;
use computer::Val;

fn vec3(v: DVec3) -> Val {
    Val::vec3(v.x, v.y, v.z)
}

fn uuid(id: u64) -> String {
    format!("00000000-0000-4000-8000-{id:012x}")
}

const PLAYER_UUID: u64 = 0xFFFF_FFFF_FFFF;
const PLAYER_NAME: &str = "Player";

/// 英文显示名（Entity.getDisplayName：没起名就是种类名）。
fn display(name: &str) -> String {
    name.split('_').map(|w| {
        let mut c = w.chars();
        c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
    }).collect::<Vec<_>>().join(" ")
}

/// 原版有的动物用 minecraft:，别的是 Better Animals / 农夫琐事的。
fn type_id(name: &str) -> String {
    const VANILLA: &[&str] = &["cow", "pig", "sheep", "chicken", "wolf", "cat", "horse", "rabbit", "fox", "bee", "goat", "llama", "donkey", "mule", "panda", "polar_bear", "parrot", "turtle", "frog", "camel", "armadillo", "ocelot"];
    if VANILLA.contains(&name) { format!("minecraft:{name}") } else { format!("betteranimals:{name}") }
}

struct Seen {
    pos: DVec3,
    fields: Vec<(&'static str, Val)>,
}

/// LegacyRadarValues.entity：按离原点远近排好。
fn entities(mut list: Vec<Seen>, origin: DVec3, range: i32) -> Val {
    let r = if range == -1 { i32::MAX as f64 } else { range as f64 };
    list.retain(|e| e.pos.distance_squared(origin) <= r * r);
    list.sort_by(|a, b| a.pos.distance_squared(origin).total_cmp(&b.pos.distance_squared(origin)));
    Val::list(
        list.into_iter()
            .map(|e| {
                let mut kv = e.fields;
                let rel = e.pos - origin;
                kv.insert(4, ("position", vec3(e.pos)));
                kv.insert(5, ("relative", vec3(rel)));
                kv.insert(7, ("distance", Val::n(rel.length())));
                Val::map(kv)
            })
            .collect(),
    )
}

fn living(p: &Player, mobs: &Mobs) -> Vec<Seen> {
    let mut v = Vec::new();
    {
        let creative = p.mode == sim::player::GameMode::Creative;
        v.push(Seen {
            pos: p.pos,
            fields: vec![
                ("uuid", Val::s(&uuid(PLAYER_UUID))),
                ("entityId", Val::n(0)),
                ("type", Val::s("minecraft:player")),
                ("name", Val::s(PLAYER_NAME)),
                ("velocity", vec3(p.delta)),
                ("yaw", Val::n(p.y_rot)),
                ("pitch", Val::n(p.x_rot)),
                ("category", Val::s("player")),
                ("health", Val::n(p.vitals.health)),
                ("maxHealth", Val::n(p.vitals.max_health())),
                ("armor", Val::n(p.vitals.guard.armor.floor())),
                ("playerName", Val::s(PLAYER_NAME)),
                ("creative", Val::Bool(creative)),
                ("spectator", Val::Bool(p.mode == sim::player::GameMode::Spectator)),
            ],
        });
    }
    for m in mobs.list.iter().filter(|m| m.alive()) {
        let name = m.kind.spec().name;
        let category = match m.kind {
            sim::mob::Kind::Bee | sim::mob::Kind::Wolf => "neutral",
            _ => "friendly",
        };
        v.push(Seen {
            pos: m.pos,
            fields: vec![
                ("uuid", Val::s(&uuid(m.id as u64))),
                ("entityId", Val::n(m.id)),
                ("type", Val::s(&type_id(name))),
                ("name", Val::s(&display(name))),
                ("velocity", vec3(m.vel)),
                ("yaw", Val::n(m.yaw)),
                ("pitch", Val::n(m.pitch)),
                ("category", Val::s(category)),
                ("health", Val::n(m.health)),
                ("maxHealth", Val::n(m.kind.spec().hp)),
                ("armor", Val::n(0)),
            ],
        });
    }
    v
}

fn projectiles(lv: &Level) -> Vec<Seen> {
    let mut v = Vec::new();
    let mut n = 1u64 << 40;
    let mut push = |pos: DVec3, vel: DVec3, ty: &str, mine: bool| {
        n += 1;
        let yaw = (vel.x.atan2(vel.z).to_degrees()) as f32;
        let pitch = (vel.y.atan2(vel.x.hypot(vel.z)).to_degrees()) as f32;
        v.push(Seen {
            pos,
            fields: vec![
                ("uuid", Val::s(&uuid(n))),
                ("entityId", Val::n(n as f64)),
                ("type", Val::s(ty)),
                ("name", Val::s(&display(ty.split(':').nth(1).unwrap_or(ty)))),
                ("velocity", vec3(vel)),
                ("yaw", Val::n(yaw)),
                ("pitch", Val::n(pitch)),
                ("ownerUuid", Val::s(&if mine { uuid(PLAYER_UUID) } else { String::new() })),
                ("ownerName", Val::s(if mine { PLAYER_NAME } else { "" })),
            ],
        });
    };
    for t in &lv.thrown {
        push(t.pos, t.vel, "kitchenkarrot:thrown_bottle", t.mine);
    }
    for r in &lv.rockets {
        push(r.pos, r.vel, "minecraft:firework_rocket", r.attached);
    }
    v
}

/// 做完 sim 交过来的任务。
pub fn run(lv: &mut Level, p: &Player, mobs: &Mobs) {
    let Some(cc) = lv.cc.as_mut() else { return };
    let jobs: Vec<Job> = std::mem::take(&mut cc.jobs);
    if jobs.is_empty() {
        return;
    }
    let time = lv.time;
    for j in jobs {
        let t = &j.task;
        // RadarService.worldPosition：方块中心
        let origin = j.at.floor() + 0.5;
        let int = |i: usize| match t.args.get(i) {
            Some(Val::Num(x)) => *x as i32,
            _ => -1,
        };
        let flag = |i: usize| !matches!(t.args.get(i), Some(Val::Bool(false)));
        let result: Result<Vec<Val>, String> = match t.what {
            "radar.position" => Ok(vec![vec3(origin)]),
            "radar.living" => Ok(vec![entities(living(p, mobs), origin, int(0))]),
            "radar.projectiles" => Ok(vec![entities(projectiles(lv), origin, int(0))]),
            "radar.structures" => Ok(vec![Val::list(vec![])]),
            "radar.scan" => {
                let range = int(0);
                Ok(vec![Val::map(vec![
                    ("origin", vec3(origin)),
                    ("range", Val::n(range)),
                    ("living", if flag(1) { entities(living(p, mobs), origin, range) } else { Val::list(vec![]) }),
                    ("projectiles", if flag(2) { entities(projectiles(lv), origin, range) } else { Val::list(vec![]) }),
                    ("structures", Val::list(vec![])),
                ])])
            }
            // PocketLocationApi.state：拿在玩家身上
            "pocketloc.state" if j.pocket => Ok(vec![Val::map(vec![
                ("valid", Val::Bool(true)),
                ("held", Val::Bool(true)),
                ("holderType", Val::s("player")),
                ("reason", Val::s("")),
                ("dimension", Val::s("minecraft:overworld")),
                ("serverTick", Val::n(time as f64)),
                ("playerUuid", Val::s(&uuid(PLAYER_UUID))),
                ("playerName", Val::s(PLAYER_NAME)),
                ("x", Val::n(p.pos.x)),
                ("y", Val::n(p.pos.y)),
                ("z", Val::n(p.pos.z)),
                ("velocity", vec3(p.delta)),
                ("yaw", Val::n(p.y_rot)),
                ("pitch", Val::n(p.x_rot)),
            ])]),
            "pocketloc.state" => Ok(vec![Val::map(vec![
                ("valid", Val::Bool(false)),
                ("held", Val::Bool(false)),
                ("holderType", Val::s("")),
                ("reason", Val::s("pocket computer is not held by a player")),
                ("dimension", Val::s("minecraft:overworld")),
                ("serverTick", Val::n(time as f64)),
            ])]),
            w => Err(format!("unknown task {w}")),
        };
        if let Some(cc) = lv.cc.as_ref() {
            cc.host.finish(t.computer, t.id, result);
        }
    }
}
