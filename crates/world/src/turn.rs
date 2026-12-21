//! 方块状态跟着转、翻（原版 BlockState.rotate / mirror 各方块的规则）。Effortless 的图案和沉浸工程的多方块都用。

use crate::BlockId;
use crate::blocks::reg;

const HORIZ: [&str; 4] = ["north", "east", "south", "west"];

fn turn_dir(d: &str, quarter: i32) -> Option<&'static str> {
    let i = HORIZ.iter().position(|&h| h == d)?;
    Some(HORIZ[(i as i32 + quarter).rem_euclid(4) as usize])
}

/// 铁轨形状（north_south、ascending_east、south_west……）里每个方向词换掉，再按原版的写法排好。
fn rail_shape(id: BlockId, prop: &str, v: &str, map: &dyn Fn(&str) -> String) -> Option<BlockId> {
    let r = reg();
    let p = r.block(id).props.iter().find(|p| p.name == prop)?;
    let parts: Vec<String> = v.split('_').map(|s| map(s)).collect();
    let n = parts.join("_");
    if p.values.iter().any(|x| *x == n) {
        return Some(r.with(id, prop, &n));
    }
    if parts.len() == 2 {
        let swapped = format!("{}_{}", parts[1], parts[0]);
        if p.values.iter().any(|x| *x == swapped) {
            return Some(r.with(id, prop, &swapped));
        }
    }
    None
}

fn is_rail_shape(v: &str) -> bool {
    v.starts_with("ascending_") || v.split('_').count() == 2 && v.split('_').all(|s| HORIZ.contains(&s))
}

/// BlockState.rotate(Revolve)：从上往下看顺时针转 quarter 个 90°。
pub fn rotate_state(id: BlockId, quarter: i32) -> BlockId {
    let q = quarter.rem_euclid(4);
    if q == 0 {
        return id;
    }
    let r = reg();
    let b = r.block(id);
    let mut out = id;
    for p in &b.props {
        let Some(v) = r.get(id, p.name) else { continue };
        out = match p.name {
            "facing" | "horizontal_facing" => turn_dir(v, q).map_or(out, |n| r.with(out, p.name, n)),
            "axis" if q % 2 == 1 => r.with(
                out,
                p.name,
                match v {
                    "x" => "z",
                    "z" => "x",
                    o => o,
                },
            ),
            "rotation" => v.parse::<i32>().map_or(out, |n| r.with(out, p.name, &((n + q * 4).rem_euclid(16)).to_string())),
            "shape" if is_rail_shape(v) => {
                rail_shape(out, p.name, v, &|s| turn_dir(s, q).map_or(s.to_string(), |n| n.to_string())).unwrap_or(out)
            }
            _ => out,
        };
    }
    // 连接属性（栅栏、玻璃板、墙、红石线）：north=… 整体挪
    let sides: Vec<(&str, &'static str)> = HORIZ.iter().filter_map(|&h| Some((h, r.get(id, h)?))).collect();
    for (h, v) in sides {
        if let Some(n) = turn_dir(h, q) {
            out = r.with(out, n, v);
        }
    }
    out
}

/// MinecraftBlockState.mirror(axis)：axis 0..3 = X、Y、Z。X = Mirror.FRONT_BACK（东西翻）、Z = Mirror.LEFT_RIGHT（南北翻）、
/// Y = 只翻楼梯 half、台阶 type、朝上下的 facing。
pub fn mirror_state(id: BlockId, axis: usize) -> BlockId {
    let r = reg();
    let b = r.block(id);
    if axis == 1 {
        let mut out = id;
        if b.is("StairBlock") {
            out = match r.get(id, "half") {
                Some("top") => r.with(out, "half", "bottom"),
                Some("bottom") => r.with(out, "half", "top"),
                _ => out,
            };
        } else if b.is("SlabBlock") {
            out = match r.get(id, "type") {
                Some("top") => r.with(out, "type", "bottom"),
                Some("bottom") => r.with(out, "type", "top"),
                _ => out,
            };
        } else if b.is("DirectionalBlock") || b.is("DispenserBlock") {
            out = match r.get(id, "facing") {
                Some("up") => r.with(out, "facing", "down"),
                Some("down") => r.with(out, "facing", "up"),
                _ => out,
            };
        }
        return out;
    }
    let flip = |v: &str| -> Option<&'static str> {
        Some(match (axis, v) {
            (0, "east") => "west",
            (0, "west") => "east",
            (2, "north") => "south",
            (2, "south") => "north",
            _ => return None,
        })
    };
    let along = |d: &str| flip(d).is_some();
    // 楼梯：朝向和镜像轴同向才翻，并且左右形状互换；横着的原版什么都不变
    if b.is("StairBlock") {
        let f = r.get(id, "facing").unwrap_or("north");
        if !along(f) {
            return id;
        }
        let mut out = r.with(id, "facing", flip(f).unwrap());
        if let Some(s) = r.get(id, "shape") {
            let n = if let Some(x) = s.strip_suffix("_left") {
                format!("{x}_right")
            } else if let Some(x) = s.strip_suffix("_right") {
                format!("{x}_left")
            } else {
                s.to_string()
            };
            out = r.with(out, "shape", &n);
        }
        return out;
    }
    let mut out = id;
    for p in &b.props {
        let Some(v) = r.get(id, p.name) else { continue };
        out = match (p.name, axis) {
            ("facing" | "horizontal_facing", _) => flip(v).map_or(out, |n| r.with(out, p.name, n)),
            ("rotation", 0) => v.parse::<i32>().map_or(out, |n| r.with(out, p.name, &((16 - n).rem_euclid(16)).to_string())),
            ("rotation", 2) => v.parse::<i32>().map_or(out, |n| r.with(out, p.name, &((8 - n).rem_euclid(16)).to_string())),
            // 门：镜像就换合页边
            ("hinge", _) => r.with(out, p.name, if v == "left" { "right" } else { "left" }),
            ("shape", _) if is_rail_shape(v) => rail_shape(out, p.name, v, &|s| flip(s).map_or(s.to_string(), |n| n.to_string())).unwrap_or(out),
            _ => out,
        };
    }
    let sides: Vec<(&str, &'static str)> = HORIZ.iter().filter_map(|&h| Some((h, r.get(id, h)?))).collect();
    for (h, v) in sides {
        if let Some(n) = flip(h) {
            out = r.with(out, n, v);
        }
    }
    out
}
