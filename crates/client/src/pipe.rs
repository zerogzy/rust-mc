//! 液体管道（PipeCallbacks）：按六面的样子挑 OBJ 组、转到对的方向；染了色整根换成染料色；盖着脚手架再画一整块脚手架。
//! 六面的样子在方块属性里（sim 算好），颜色、盖板在方块实体里。

use glam::{DMat4, DVec3};
use sim::place::{DOWN, E, N, S, UP, W};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use world::BlockId;
use world::blocks::{DIR_NAMES, reg};
use world::swap::PerLook;
use world::visual::{Quad, qflag, visuals};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
struct Key {
    /// 咱们的方向编号 → 0 没连、1 直通、2 法兰。
    styles: [u8; 6],
    cover: Option<BlockId>,
    dye: Option<u8>,
}

impl Key {
    fn has(&self, d: usize) -> bool {
        self.styles[d] != 0
    }
    fn coupling(&self, d: usize) -> bool {
        self.styles[d] == 2
    }
    fn all(&self, ds: &[usize]) -> bool {
        ds.iter().all(|&d| self.has(d))
    }
    fn any(&self, ds: &[usize]) -> bool {
        ds.iter().any(|&d| self.has(d))
    }
}

use std::f64::consts::{FRAC_PI_2 as H, PI};

/// getIEOBJState：要画的组和矩阵（Matrix4 右乘，跟原版一样的顺序）。
fn state(k: &Key) -> (Vec<&'static str>, DMat4) {
    let mut parts: Vec<&'static str> = Vec::new();
    let mut m = DMat4::from_translation(DVec3::splat(0.5));
    let mut rot = |a: f64, x: f64, y: f64, z: f64| m *= DMat4::from_axis_angle(DVec3::new(x, y, z), a);
    let total = k.styles.iter().filter(|&&s| s != 0).count();
    let sy = k.all(&[UP, DOWN]);
    let sz = k.all(&[N, S]);
    let sx = k.all(&[E, W]);
    match total {
        0 => parts.push("center"),
        1 => {
            parts.push("stopper");
            if k.has(UP) {
                rot(PI, 0.0, 0.0, 1.0);
            } else if k.has(N) {
                rot(H, 1.0, 0.0, 0.0);
            } else if k.has(S) {
                rot(-H, 1.0, 0.0, 0.0);
            } else if k.has(W) {
                rot(-H, 0.0, 0.0, 1.0);
            } else if k.has(E) {
                rot(H, 0.0, 0.0, 1.0);
            }
            parts.push("con_yMin");
        }
        2 => {
            if sy {
                parts.push("pipe_y");
                if k.coupling(DOWN) {
                    parts.push("con_yMin");
                }
                if k.coupling(UP) {
                    parts.push("con_yMax");
                }
            } else if sz {
                parts.push("pipe_z");
                if k.coupling(N) {
                    parts.push("con_zMin");
                }
                if k.coupling(S) {
                    parts.push("con_zMax");
                }
            } else if sx {
                parts.push("pipe_x");
                if k.coupling(W) {
                    parts.push("con_xMin");
                }
                if k.coupling(E) {
                    parts.push("con_xMax");
                }
            } else {
                parts.extend(["curve", "con_yMin", "con_zMin"]);
                if k.any(&[UP, DOWN]) {
                    if k.has(W) {
                        rot(H, 0.0, 1.0, 0.0);
                    } else if k.has(E) {
                        rot(-H, 0.0, 1.0, 0.0);
                    } else if k.has(S) {
                        rot(PI, 0.0, 1.0, 0.0);
                    }
                    if k.has(UP) {
                        rot(PI, 0.0, 0.0, 1.0);
                    }
                } else {
                    rot(-H, 0.0, 0.0, 1.0);
                    if k.all(&[S, E]) {
                        rot(PI, 1.0, 0.0, 0.0);
                    } else if k.all(&[S, W]) {
                        rot(-H, 1.0, 0.0, 0.0);
                    } else if k.all(&[N, E]) {
                        rot(H, 1.0, 0.0, 0.0);
                    }
                }
            }
        }
        3 => {
            if !sx && !sz && !sy {
                parts.extend(["tcurve", "con_yMin", "con_zMin", "con_xMax"]);
                if k.has(S) {
                    if k.has(W) {
                        rot(PI, 0.0, 1.0, 0.0);
                    } else {
                        rot(-H, 0.0, 1.0, 0.0);
                    }
                } else if k.has(W) {
                    rot(H, 0.0, 1.0, 0.0);
                }
                if k.has(UP) {
                    rot(H, 0.0, 0.0, 1.0);
                }
            } else {
                parts.extend(["tcross", "con_yMin", "con_zMin", "con_zMax"]);
                if sx {
                    rot(H, 0.0, 1.0, 0.0);
                    if k.has(N) {
                        rot(H, 0.0, 0.0, 1.0);
                    } else if k.has(S) {
                        rot(-H, 0.0, 0.0, 1.0);
                    } else if k.has(UP) {
                        rot(PI, 0.0, 0.0, 1.0);
                    }
                } else if sy {
                    rot(H, 1.0, 0.0, 0.0);
                    if k.has(W) {
                        rot(-H, 0.0, 0.0, 1.0);
                    } else if k.has(E) {
                        rot(H, 0.0, 0.0, 1.0);
                    } else if k.has(S) {
                        rot(PI, 0.0, 0.0, 1.0);
                    }
                } else if k.has(W) {
                    rot(-H, 0.0, 0.0, 1.0);
                } else if k.has(E) {
                    rot(H, 0.0, 0.0, 1.0);
                } else if k.has(UP) {
                    rot(PI, 0.0, 0.0, 1.0);
                }
            }
        }
        4 => {
            let cross = sx && sz || sx && sy || sz && sy;
            if cross {
                parts.extend(["cross", "con_yMin", "con_yMax", "con_zMin", "con_zMax"]);
                if !sy {
                    rot(H, 0.0, 0.0, 1.0);
                } else if sx {
                    rot(H, 0.0, 1.0, 0.0);
                }
            } else {
                parts.extend(["tcross2", "con_yMin", "con_zMin", "con_zMax", "con_xMax"]);
                if sz {
                    if k.has(W) {
                        rot(PI, 0.0, 1.0, 0.0);
                    }
                    if k.has(UP) {
                        rot(H, 0.0, 0.0, 1.0);
                    }
                } else if sy {
                    rot(H, 1.0, 0.0, 0.0);
                    if k.has(S) {
                        rot(H, 0.0, 0.0, 1.0);
                        if k.has(W) {
                            rot(H, 0.0, 0.0, 1.0);
                        }
                    } else if k.has(W) {
                        rot(-H, 0.0, 0.0, 1.0);
                    }
                } else {
                    rot(H, 0.0, 1.0, 0.0);
                    if k.has(S) {
                        rot(PI, 0.0, 1.0, 0.0);
                    }
                    if k.has(UP) {
                        rot(H, 0.0, 0.0, 1.0);
                    }
                }
            }
        }
        5 => {
            parts.extend(["tcross3", "con_yMin", "con_yMax", "con_zMin", "con_zMax", "con_xMax"]);
            if sz {
                if sy {
                    if k.has(W) {
                        rot(PI, 0.0, 1.0, 0.0);
                    }
                } else if sx {
                    rot(if k.has(UP) { H } else { -H }, 0.0, 0.0, 1.0);
                }
            } else if sx {
                rot(H, 0.0, 1.0, 0.0);
                if k.has(S) {
                    rot(PI, 0.0, 1.0, 0.0);
                }
            }
        }
        _ => parts.extend(["con_yMin", "con_yMax", "con_zMin", "con_zMax", "con_xMin", "con_xMax"]),
    }
    m *= DMat4::from_translation(DVec3::splat(-0.5));
    (parts, m)
}

fn build(k: &Key) -> Vec<Quad> {
    let (parts, m) = state(k);
    let tint = k.dye.map(crate::conveyor::dye_tint);
    let mut out = Vec::new();
    for g in parts {
        let Some(look) = world::tech::model_alt(&format!("ie/dyn/pipe_{g}")).and_then(|a| visuals().alts.get(a)) else { continue };
        for q in crate::blockitem::quads(look) {
            let mut q = *q;
            q.pos = q.pos.map(|p| m.transform_point3(DVec3::from(p.map(|x| x as f64))).as_vec3().to_array());
            q.flags = q.flags & !(7 << qflag::SHADE) | 7 << qflag::SHADE;
            if let Some(t) = tint {
                q.tint = t;
            }
            out.push(q);
        }
    }
    // modifyQuads：盖板方块的整个模型
    if let Some(look) = k.cover.and_then(|c| visuals().item(c)) {
        out.extend(crate::blockitem::quads(look).copied());
    }
    out
}

fn cached(k: Key) -> Arc<Vec<Quad>> {
    static CACHE: PerLook<Mutex<HashMap<Key, Arc<Vec<Quad>>>>> = PerLook::new(Default::default);
    let mut c = CACHE.get().lock().unwrap();
    if c.len() > 4096 {
        c.clear();
    }
    c.entry(k).or_insert_with(|| Arc::new(build(&k))).clone()
}

pub fn block_quads(id: BlockId, be: &sim::level::BlockEntity) -> Arc<Vec<Quad>> {
    let v = be.tech.as_deref().map_or([0; 8], |t| t.v);
    let styles = std::array::from_fn(|d| match reg().get(id, DIR_NAMES[d]) {
        Some("plain") => 1,
        Some("flange") => 2,
        _ => 0,
    });
    let k = Key { styles, cover: (v[3] > 0).then_some(v[3] as BlockId), dye: (v[1] > 0).then(|| (v[1] - 1) as u8) };
    cached(k)
}
