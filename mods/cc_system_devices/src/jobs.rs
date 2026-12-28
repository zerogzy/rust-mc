//! 电脑要世界那边做的事（`mainThread = true` 的那些）：radar（RadarApi + RadarService + LegacyRadarValues）、pocketloc（PocketLocationApi）。
//! 结构（Sable 的物理块）还没有接，structures 一直是空表。

use computer::{Kind, Task, Val};
use modapi::combat::{Mobs, Players};
use modapi::{DVec3, GameMode, Kind as MobKind, Level, player::Player};

use crate::host::Alive;

fn vec3(v: DVec3) -> Val {
    Val::vec3(v.x, v.y, v.z)
}

/// 实体编号写成的假 uuid。
fn uuid(id: u64) -> String {
    format!("00000000-0000-4000-8000-{id:012x}")
}

/// 玩家的从最大的往下数，不和生物撞。
fn player_uuid(id: u32) -> String {
    uuid(0xFFFF_FFFF_FFFF - id as u64)
}

/// 英文显示名（Entity.getDisplayName：没起名就是种类名）。
fn display(name: &str) -> String {
    name.split('_').map(|w| {
        let mut c = w.chars();
        c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
    }).collect::<Vec<_>>().join(" ")
}

/// 模组类型的名字就是全名；短名都是原版的。
fn type_id(name: &str) -> String {
    if name.contains(':') {
        name.into()
    } else {
        format!("minecraft:{name}")
    }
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

fn living(players: &dyn Players, mobs: &Mobs) -> Vec<Seen> {
    let mut v = Vec::new();
    players.each(&mut |id, p: &Player| {
        v.push(Seen {
            pos: p.pos,
            fields: vec![
                ("uuid", Val::s(&player_uuid(id))),
                ("entityId", Val::n(id)),
                ("type", Val::s("minecraft:player")),
                ("name", Val::s(&p.name)),
                ("velocity", vec3(p.delta)),
                ("yaw", Val::n(p.y_rot)),
                ("pitch", Val::n(p.x_rot)),
                ("category", Val::s("player")),
                ("health", Val::n(p.vitals.health)),
                ("maxHealth", Val::n(p.vitals.max_health())),
                ("armor", Val::n(p.vitals.guard_now().armor.floor())),
                ("playerName", Val::s(&p.name)),
                ("creative", Val::Bool(p.mode == GameMode::Creative)),
                ("spectator", Val::Bool(p.mode == GameMode::Spectator)),
            ],
        });
    });
    for m in mobs.list.iter().filter(|m| m.alive()) {
        let name = m.kind.spec().name;
        let category = match m.kind {
            MobKind::Bee | MobKind::Wolf => "neutral",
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

fn projectiles(lv: &Level, players: &dyn Players) -> Vec<Seen> {
    let mut v = Vec::new();
    let mut n = 1u64 << 40;
    let mut push = |pos: DVec3, vel: DVec3, ty: &str, by: u32| {
        n += 1;
        let mut owner = None;
        players.each(&mut |id, p: &Player| {
            if by != 0 && id == by {
                owner = Some((player_uuid(id), p.name.clone()));
            }
        });
        let (owner, name) = owner.unwrap_or_default();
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
                ("ownerUuid", Val::s(&owner)),
                ("ownerName", Val::s(&name)),
            ],
        });
    };
    for t in &lv.thrown {
        push(t.pos, t.vel, t.item.name(), t.by);
    }
    for r in &lv.rockets {
        push(r.pos, r.vel, "minecraft:firework_rocket", r.rider);
    }
    v
}

/// 做一件，返回交给 Lua 的值。`a` 是要它的那台电脑。
pub fn run(t: &Task, a: &Alive, lv: &Level, players: &dyn Players, mobs: &Mobs) -> Result<Vec<Val>, String> {
    // RadarService.worldPosition：方块中心
    let origin = a.at.floor() + 0.5;
    let int = |i: usize| match t.args.get(i) {
        Some(Val::Num(x)) => *x as i32,
        _ => -1,
    };
    let flag = |i: usize| !matches!(t.args.get(i), Some(Val::Bool(false)));
    let time = Val::n(lv.time as f64);
    match t.what {
        "radar.position" => Ok(vec![vec3(origin)]),
        "radar.living" => Ok(vec![entities(living(players, mobs), origin, int(0))]),
        "radar.projectiles" => Ok(vec![entities(projectiles(lv, players), origin, int(0))]),
        "radar.structures" => Ok(vec![Val::list(vec![])]),
        "radar.scan" => {
            let range = int(0);
            Ok(vec![Val::map(vec![
                ("origin", vec3(origin)),
                ("range", Val::n(range)),
                ("living", if flag(1) { entities(living(players, mobs), origin, range) } else { Val::list(vec![]) }),
                ("projectiles", if flag(2) { entities(projectiles(lv, players), origin, range) } else { Val::list(vec![]) }),
                ("structures", Val::list(vec![])),
            ])])
        }
        // PocketLocationApi.state：拿在玩家身上
        "pocketloc.state" if a.kind == Kind::Pocket => {
            let mut held = None;
            players.each(&mut |id, p: &Player| {
                if a.holder.as_ref() == Some(&p.name) {
                    held = Some(vec![
                        ("valid", Val::Bool(true)),
                        ("held", Val::Bool(true)),
                        ("holderType", Val::s("player")),
                        ("reason", Val::s("")),
                        ("dimension", Val::s("minecraft:overworld")),
                        ("serverTick", Val::n(lv.time as f64)),
                        ("playerUuid", Val::s(&player_uuid(id))),
                        ("playerName", Val::s(&p.name)),
                        ("x", Val::n(p.pos.x)),
                        ("y", Val::n(p.pos.y)),
                        ("z", Val::n(p.pos.z)),
                        ("velocity", vec3(p.delta)),
                        ("yaw", Val::n(p.y_rot)),
                        ("pitch", Val::n(p.x_rot)),
                    ]);
                }
            });
            held.map(|h| vec![Val::map(h)]).ok_or_else(|| "pocket computer is not held by a player".into())
        }
        "pocketloc.state" => Ok(vec![Val::map(vec![
            ("valid", Val::Bool(false)),
            ("held", Val::Bool(false)),
            ("holderType", Val::s("")),
            ("reason", Val::s("pocket computer is not held by a player")),
            ("dimension", Val::s("minecraft:overworld")),
            ("serverTick", time),
        ])]),
        w => Err(format!("unknown task {w}")),
    }
}
