//! 沉浸工程机器在客户端走的东西：各 Logic.tickClient / BlockEntity.tickClient 里的动画角度、
//! 循环声音（MultiblockSound、ClientProxy.handleTileSound）和粒子。服务端（sim）只给“在不在干活”。

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use glam::{DVec3, IVec3};
use sim::level::{Kind, Level, kind};
use sim::tech::machine::{Mb, mb_of};
use sim::tech::multiblock::mb_point;
use world::BlockId;
use world::blocks::reg;

use crate::entities::World;
use crate::options::SND_BLOCK;
use crate::sound::Sounds;

/// 一台机器的客户端状态（只在客户端，不存档）。
#[derive(Default, Clone, Copy)]
pub struct Anim {
    /// 粉碎机 barrelAngle、柴油机 animation_fanRotation、搅拌机 animation_agitator、锯木机 animation_bladeRotation（度）；
    /// 鼓风炉预热器 angle（弧度）。
    pub angle: f32,
    /// 柴油机 animation_fanRotationStep。
    pub step: f32,
    fade_in: i32,
    fade_out: i32,
    /// 上一刻同步来的 active（柴油机 readSyncNBT 看变化）；锯木机 lastSoundState。
    last: i32,
    /// 挤压机 animation_piston / animation_down。
    pub piston: f32,
    down: bool,
    /// 锯木机：空转的声音在响（从有声的状态切过来才响）；count。
    idle_snd: bool,
    count: i32,
    /// IEBlockEntitySound 的音量（每 40 刻按距离重算）。
    vol: f32,
    seen: bool,
    /// 蒸馏塔、加氢处理器 cooldownTicks（防亮层闪）。
    pub cool: i32,
    /// 自动润滑器 countClient（滴油的间隔）。
    lube_count: i32,
}

static ANIM: LazyLock<Mutex<HashMap<IVec3, Anim>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// 渲染用：这台机器的客户端状态。
pub fn get(p: IVec3) -> Anim {
    ANIM.lock().unwrap().get(&p).copied().unwrap_or(Anim { piston: 0.0, ..Default::default() })
}

fn key(p: IVec3, k: u64) -> u64 {
    0x4945_0000_0000_0000 ^ k << 52 ^ ((p.x as u64 & 0xFFFFF) << 28 | (p.z as u64 & 0xFFFFF) << 8 | (p.y as u64 & 0xFF))
}

/// 每刻：走动画、报还在响的循环声音、冒粒子。
pub fn tick(lv: &Level, get: impl Fn(IVec3) -> BlockId, out: &mut World, snd: &mut Sounds, ear: DVec3) {
    let mut all = ANIM.lock().unwrap();
    all.values_mut().for_each(|a| a.seen = false);
    for (&p, be) in &lv.entities {
        if (p.as_dvec3() - ear).abs().max_element() > 128.0 {
            continue;
        }
        let id = get(p);
        let k = kind(id);
        if !matches!(k, Kind::IeMultiblock | Kind::Tech) {
            continue;
        }
        let Some(t) = be.tech.as_deref() else { continue };
        let at = |v: DVec3| mb_point(p, id, v);
        let a = all.entry(p).or_insert_with(|| Anim { piston: 0.6875, down: true, ..Default::default() });
        a.seen = true;
        let on = t.v[0] != 0;
        // MultiblockSound：声源在模板里那一点，在干活就是 maxVolume，不干活静音（不停）
        let hold = |snd: &mut Sounds, n: u64, ev: &str, v: DVec3, vol: f32| {
            if let Some(at) = at(v) {
                snd.hold(key(p, n), SND_BLOCK, ev, Some(at.as_vec3()), vol, 1.0);
            }
        };
        // WellTileEntity.tickClient：在喷就冒液体
        if k == Kind::Tech && sim::tech::tk(id) == sim::tech::Tk::Well {
            if t.v[3] & 8 != 0
                && let Some(f) = t.names.first().map(|n| sim::tech::fluid::fluid(n)).filter(|&f| f != 0)
            {
                let at = if t.v[3] & 16 != 0 { IVec3::new(p.x, t.v[5], p.z) } else { p + IVec3::Y };
                out.spill(at, f, 10, -0.25, t.v[6]);
            }
            continue;
        }
        if k == Kind::Tech {
            use sim::tech::Tk;
            let rf = |r: &mut crate::entities::Rng| r.f() as f64;
            match sim::tech::tk(id) {
                // GasGeneratorTileEntity.tickClient：在发电每 4 刻从侧面排气口冒烟（十分之一是大烟）
                Tk::GasGen if t.v[2] != 0 && lv.time % 4 == 0 => {
                    let fl = sim::place::vec(sim::place::facing_of(id)).as_dvec3();
                    let fw = sim::place::vec(sim::place::ccw(sim::place::facing_of(id))).as_dvec3();
                    let at = p.as_dvec3() + DVec3::new(0.5 + fl.x * -2.0 / 6.0 + -fw.x * 0.6125, 0.4, 0.5 + fl.z * -2.0 / 6.0 + -fw.z * 0.6125);
                    let large = (out.rng.f() * 10.0) as i32 == 0;
                    out.smoke_at(large, at, -fw * 0.025);
                }
                // FlarestackTileEntity.tickClient：烧着每 2 刻冒一团火（烧得越多往上越快）；没烧每 5 刻一点小火苗
                Tk::Flare if !reg().is(id, "slave", "true") => {
                    if t.v[1] != 0 {
                        if lv.time % 2 == 0 {
                            let x = p.x as f64 + 0.5 + (rf(&mut out.rng) - 0.5) * 0.4375;
                            let z = p.z as f64 + 0.5 + (rf(&mut out.rng) - 0.5) * 0.4375;
                            let y = p.y as f64 + 1.875 + 0.2 * rf(&mut out.rng);
                            let vy = 0.0625 + t.v[2] as f64 / sim::tech::ipsmall::FLARE_CAP as f64 * 0.125;
                            out.flare_fire(DVec3::new(x, y, z), vy);
                        }
                    } else if lv.time % 5 == 0 {
                        let x = p.x as f64 + 0.5 + (rf(&mut out.rng) - 0.5) * 0.4375;
                        let z = p.z as f64 + 0.5 + (rf(&mut out.rng) - 0.5) * 0.4375;
                        let xa = (rf(&mut out.rng) - 0.5) * 0.00625;
                        let za = (rf(&mut out.rng) - 0.5) * 0.00625;
                        out.spark(crate::entities::Kind::Flame, DVec3::new(x, p.y as f64 + 1.6, z), DVec3::new(xa, 0.025, za), [1.0; 3]);
                    }
                }
                _ => {}
            }
            // IEBlockEntitySound：声源在方块角上，音量 × (r² - d²)/r²（r² = 256，每 40 刻重算），超出 16 格就停
            let (ev, on, vol, pitch) = match sim::tech::tk(id) {
                // 便携式发电机：柴油机的声音（0.3，1.25）；焚油烟囱：ip.flarestack_fire（1.0，0.75）
                Tk::GasGen => ("ie.diesel_generator", t.v[2] != 0, 0.3, 1.25),
                Tk::Flare if !reg().is(id, "slave", "true") => ("ip.flarestack_fire", t.v[1] != 0, 1.0, 0.75),
                sim::tech::Tk::Preheater if reg().get(id, "part") == Some("0") => {
                    if on {
                        a.angle = (a.angle + 20f32.to_radians()) % std::f32::consts::PI;
                    }
                    ("ie.preheater", on, 0.5, 1.0)
                }
                sim::tech::Tk::Windmill => ("ie.mill_creaking", f32::from_bits(t.v[3] as u32) > 0.0, 0.5, 1.0),
                sim::tech::Tk::Watermill if !reg().is(id, "multiblockslave", "true") => ("ie.mill_creaking", f32::from_bits(t.v[3] as u32) != 0.0, 0.5, 1.0),
                _ => continue,
            };
            let d2 = (p.as_dvec3() + 0.5 - ear).length_squared() as f32;
            if !on || d2 > 256.0 {
                a.vol = 0.0;
                continue;
            }
            if a.vol == 0.0 || lv.time % 40 == 0 {
                a.vol = (256.0 - d2) / 256.0;
            }
            snd.hold(key(p, 0), SND_BLOCK, ev, Some(p.as_vec3()), vol * a.vol, pitch);
            continue;
        }
        if reg().is(id, "multiblockslave", "true") {
            continue;
        }
        let Some(m) = mb_of(id) else { continue };
        match m {
            // CrusherLogic.tickClient
            Mb::Crusher => {
                if on {
                    a.angle = (a.angle + 18.0) % 360.0;
                }
                if on {
                    hold(snd, 0, "ie.crusher", DVec3::new(2.5, 1.5, 1.5), 0.5);
                }
            }
            // DieselGeneratorLogic.tickClient + readSyncNBT（开关时 80 刻淡入淡出）
            Mb::DieselGenerator => {
                if on != (a.last != 0) {
                    if on { a.fade_in = 80 } else { a.fade_out = 80 }
                    a.last = on as i32;
                }
                if on || a.fade_in > 0 || a.fade_out > 0 {
                    let base = 18.0;
                    let mut step = if on { base } else { 0.0 };
                    if a.fade_in > 0 {
                        step -= a.fade_in as f32 / 80.0 * base;
                        a.fade_in -= 1;
                    }
                    if a.fade_out > 0 {
                        step += a.fade_out as f32 / 80.0 * base;
                        a.fade_out -= 1;
                    }
                    a.step = step;
                    a.angle = (a.angle + step) % 360.0;
                }
                if on {
                    hold(snd, 0, "ie.diesel_generator", DVec3::new(2.5, 1.5, 1.5), 0.5);
                    // 每 2 刻从排气管冒一缕营火烟
                    if lv.time % 2 == 0
                        && let Some(s) = at(DVec3::new(2.1875, 3.25, 2.1875))
                    {
                        let mut g = || (out.rng.d() * 2.0 - 1.0) * 0.015625;
                        let v = DVec3::new(g(), 0.0625, g());
                        out.cosy_smoke(s, v);
                    }
                }
            }
            // SqueezerLogic.tickClient
            Mb::Squeezer => {
                if !on && a.piston < 0.6875 {
                    a.piston = (a.piston + 0.03125).min(0.6875);
                } else if on {
                    a.piston = if a.down { (a.piston - 0.03125).max(0.0) } else { (a.piston + 0.03125).min(0.6875) };
                    if a.piston <= 0.0 && a.down {
                        a.down = false;
                    } else if a.piston >= 0.6875 && !a.down {
                        a.down = true;
                    }
                }
            }
            // MixerLogic.tickClient：转、响、液面上冒泡
            Mb::Mixer => {
                if on {
                    a.angle = (a.angle + 9.0) % 360.0;
                    hold(snd, 0, "ie.mixer", DVec3::new(1.5, 1.5, 1.5), 0.075);
                    if let Some(f) = t.tanks.first().filter(|f| f.amount > 0) {
                        let amount = f.amount as f64 / sim::tech::mixer::CAP as f64 * 1.125;
                        if let Some(c) = at(DVec3::new(2.0, 0.9375 + amount, 1.0)) {
                            let r = out.rng.f() as f64 * 0.8125;
                            let ang = (a.angle as f64).to_radians();
                            let s = c + DVec3::new(r * ang.cos(), 0.0, r * ang.sin());
                            for _ in 0..2 {
                                out.puff("bubble", s, DVec3::ZERO, 1);
                            }
                        }
                    }
                }
            }
            // SawmillLogic.tickClient：每种状态各一个声音，从有声的状态切过来才响
            Mb::Sawmill => {
                let st = t.v[0];
                let loud = |s: i32| s == 1 || s == 3;
                if st != a.last {
                    if st == 0 && loud(a.last) {
                        if let Some(s) = at(DVec3::new(2.5, 1.0, 1.5)) {
                            snd.play(SND_BLOCK, "ie.saw_shutdown", Some(s.as_vec3()), 0.4, 1.0);
                        }
                    }
                    a.idle_snd = st == 2 && loud(a.last);
                }
                a.last = st;
                if st == 2 && a.idle_snd {
                    hold(snd, 0, "ie.saw_empty", DVec3::new(2.5, 1.0, 1.5), 0.4);
                }
                if st == 3 {
                    hold(snd, 1, "ie.saw_full", DVec3::new(2.5, 1.0, 1.5), 0.4);
                }
                if st != 0 {
                    a.angle = (a.angle + 36.0) % 360.0;
                    let blade = be.items.first().copied().flatten().is_some();
                    if let Some(pr) = t.procs.iter().find(|pr| sim::tech::sawmill::sawing(pr)) {
                        let b = sim::tech::sawmill::BLADE_AABB;
                        let (lo, hi) = (at(DVec3::new(b[0], b[1], b[2])), at(DVec3::new(b[3], b[4], b[5])));
                        if let (Some(lo), Some(hi)) = (lo, hi) {
                            let (lo, hi) = (lo.min(hi), lo.max(hi));
                            let f = sim::place::dir_named(reg().get(id, "facing").unwrap_or("north"));
                            let right = if reg().is(id, "mirrored", "true") { sim::place::cw(f) } else { world::blocks::opposite(sim::place::cw(f)) };
                            let dv = sim::place::vec(right).as_dvec3();
                            let r = &mut out.rng;
                            let pos = lo + DVec3::new(r.d(), r.d(), r.d()) * (hi - lo);
                            let v = DVec3::new(r.d() * dv.x * 0.3, r.d() * 0.3, r.d() * dv.z * 0.3);
                            out.item_crack(pos, v, sim::tech::sawmill::current(pr, blade).id);
                        }
                        a.count += 1;
                        if a.count % 21 == 0
                            && let Some(s) = at(DVec3::new(2.5, 1.5, 1.5))
                        {
                            snd.play(SND_BLOCK, "ie.saw_full", Some(s.as_vec3()), 0.4, 1.0);
                        }
                    } else if a.count != -1 {
                        a.count = -1;
                    }
                }
            }
            // ArcFurnaceLogic.tickClient：响、电极上冒火花、出烟口冒烟
            Mb::ArcFurnace => {
                if on {
                    hold(snd, 0, "ie.arc_furnace", DVec3::new(2.5, 3.0, 2.5), 0.375);
                    const ELECTRODES: [DVec3; 3] = [DVec3::new(2.5, 3.9, 2.75), DVec3::new(2.125, 3.9, 2.25), DVec3::new(2.875, 3.9, 2.25)];
                    let n = (t.procs.len() as f64 * 0.51).max(1.0);
                    let mut i = 0.0;
                    while i < n {
                        if out.rng.f() * 6.0 < 1.0 {
                            for e in ELECTRODES {
                                if let Some(s) = at(e) {
                                    for vy in [0.025, 0.05] {
                                        let mut g = || (out.rng.d() * 2.0 - 1.0) * 0.025;
                                        let v = DVec3::new(g(), vy, g());
                                        out.ie_spark(s, v);
                                    }
                                }
                            }
                        }
                        if let Some(s) = at(DVec3::new(2.5, 3.9, 2.5)) {
                            let mut g = || (out.rng.d() * 2.0 - 1.0) * 0.009375;
                            let v = DVec3::new(g(), 0.0625, g());
                            out.cosy_smoke(s, v);
                        }
                        i += 1.0;
                    }
                }
            }
            // DerrickLogic.tickClient：钻的时候转、往上崩石头渣；在喷就冒液体
            Mb::Derrick => {
                if t.v[1] & 1 != 0 {
                    a.angle = (a.angle + 10.0) % 2160.0;
                    const STATES: [&str; 7] = ["stone", "granite", "gravel", "deepslate", "diorite", "sand", "andesite"];
                    let r = ((out.rng.f() * 7.0) as usize).min(6);
                    let b = reg().default_of(STATES[r]).unwrap_or(world::STONE);
                    let c = p.as_dvec3() + DVec3::new(0.5, 1.0, 0.5);
                    for _ in 0..5 {
                        let xa = (out.rng.f() as f64 - 0.5) * 10.0;
                        let za = (out.rng.f() as f64 - 0.5) * 10.0;
                        out.dust(c, DVec3::new(xa, 5.0, za), b);
                    }
                }
                if t.v[1] & 2 != 0
                    && let Some(f) = t.names.first().map(|n| sim::tech::fluid::fluid(n)).filter(|&f| f != 0)
                {
                    out.spill(p, f, 5, 1.25, t.v[2]);
                }
            }
            // PumpjackLogic.tickClient：activeTicks
            // 润滑着（PumpjackLubricationHandler.lubricateClient）每处每刻多走 1/4
            Mb::Pumpjack if on => a.step += 1.0 + 0.25 * t.lubed as f32,
            // DistillationTowerLogic / HydroTreaterLogic.tickClient：干过活亮 20 刻
            Mb::DistillationTower | Mb::Hydrotreater => {
                if a.cool > 0 {
                    a.cool -= 1;
                }
                if on {
                    a.cool = 20;
                }
            }
            // CokerUnitLogic.tickClient：在倒料的焦化室下面往下喷烟
            Mb::Coker => {
                use sim::tech::refining::{CK_CHAMBER_OUT, Chamber, Stage};
                for (i, c) in CK_CHAMBER_OUT.iter().enumerate() {
                    if Chamber::load(&t.ext, i).stage != Stage::Dumping {
                        continue;
                    }
                    let Some(o) = at(c.as_dvec3() + DVec3::new(0.5, 2.125, 0.5)) else { continue };
                    for _ in 0..10 {
                        let rx = (out.rng.d() - 0.5) * 0.4;
                        let rz = (out.rng.d() - 0.5) * 0.5;
                        let vx = (out.rng.d() - 0.5) * 0.10;
                        let vz = (out.rng.d() - 0.5) * 0.10;
                        let vy = -(out.rng.d() * 0.06 + 0.11);
                        out.smoke_at(false, o + DVec3::new(rx, 0.0, rz), DVec3::new(vx, vy, vz));
                    }
                }
            }
            Mb::Assembler if on => hold(snd, 0, "ie.assembler", DVec3::new(1.5, 1.5, 1.5), 0.625),
            Mb::Fermenter if on => hold(snd, 0, "ie.fermenter", DVec3::new(1.5, 1.5, 1.5), 0.25),
            Mb::Refinery if on => hold(snd, 0, "ie.refinery", DVec3::new(1.5, 1.5, 1.5), 0.25),
            Mb::Excavator if on => hold(snd, 0, "ie.ore_conveyor", DVec3::new(0.5, 1.5, 1.5), 0.125),
            _ => {}
        }
        if matches!(m, Mb::Pumpjack | Mb::Crusher | Mb::Excavator) {
            lube_client(lv, &get, out, a, p, id, m, t);
        }
    }
    all.retain(|_, a| a.seen);
}

/// 沉浸原油的润滑（客户端那半）：AutoLubricatorTileEntity.tickClient 每 ~50 刻在管子口滴三滴蜂蜜状的油；
/// CommonEventHandler.handleLubricatingMachines：润滑剂罐抹过的机器每格每刻 1/10 往一个空着的侧面滴一滴。
#[allow(clippy::too_many_arguments)]
fn lube_client(lv: &Level, get: &impl Fn(IVec3) -> BlockId, out: &mut World, a: &mut Anim, p: IVec3, id: BlockId, m: Mb, t: &sim::tech::Tech) {
    use sim::place::{E, N, S, W};
    use sim::tech::ipsmall::{lube_amount, lube_ghost};
    let honey = |out: &mut World, at: DVec3| out.spark(crate::entities::Kind::HoneyFall, at, DVec3::ZERO, crate::entities::HONEY_FALL);
    if t.lubed > 0
        && let Some((lp, facing)) = lube_ghost(p, id, m)
        && sim::tech::tk(get(lp)) == sim::tech::Tk::AutoLube
        && !reg().is(get(lp), "slave", "true")
        && sim::place::facing_of(get(lp)) == facing
        && lv.entities.get(&lp).and_then(|b| b.tech.as_deref()).and_then(|x| x.tanks.first()).is_some_and(|k| lube_amount(k.fluid) > 0 && k.amount >= lube_amount(k.fluid))
    {
        let c = a.lube_count;
        a.lube_count += 1;
        if c % 50 == 0 {
            a.lube_count = (out.rng.f() * 40.0) as i32;
            // spawnLubricantParticles
            let mirrored = reg().is(id, "mirrored", "true");
            let f = if mirrored { facing } else { world::blocks::opposite(facing) };
            let positive = |d: usize| d == E || d == S;
            let z_axis = |d: usize| d == N || d == S;
            let loc = out.rng.f();
            let (mut xo, yo, mut zo, flip) = match m {
                Mb::Pumpjack => {
                    let (a, b, c) = if loc > 0.5 { (1.7, 2.9, -1.5) } else { (2.5, 2.25, -0.15) };
                    (a, b, c, z_axis(f) ^ positive(facing) ^ !mirrored)
                }
                Mb::Crusher => {
                    let (a, b, c) = if loc > 0.5 { (1.0, 3.0, 1.65) } else { (2.5, 1.3, -0.1) };
                    (a, b, c, z_axis(f) ^ !positive(facing) ^ !mirrored)
                }
                _ => {
                    let (a, b, c) = if loc > 0.5 { (0.9, 0.8, 1.75) } else { (1.2, 0.5, -0.5) };
                    (a, b, c, z_axis(f) ^ positive(facing) ^ !mirrored)
                }
            };
            if !positive(facing) {
                xo = -xo + 1.0;
            }
            if !flip {
                zo = -zo + 1.0;
            }
            let x_axis = !z_axis(f);
            let at = lp.as_dvec3() + if x_axis { DVec3::new(xo, yo, zo) } else { DVec3::new(zo, yo, xo) };
            for _ in 0..3 {
                honey(out, at);
            }
        }
    }
    if t.lube > 0 {
        for c in sim::tech::multiblock::mb_cells_at(p, id) {
            if !reg().same_block(get(c), id) || out.rng.f() >= 0.1 {
                continue;
            }
            let d = [N, E, S, W][((out.rng.f() * 4.0) as usize).min(3)];
            if get(c + sim::place::vec(d)) != world::AIR {
                continue;
            }
            let (r1, r2) = (out.rng.f() as f64, out.rng.f() as f64);
            let q = c.as_dvec3();
            let at = match d {
                N => q + DVec3::new(r1, r2, -0.0625),
                E => q + DVec3::new(1.0625, r1, r2),
                S => q + DVec3::new(r1, r2, 1.0625),
                _ => q + DVec3::new(-0.0625, r1, r2),
            };
            honey(out, at);
        }
    }
}
