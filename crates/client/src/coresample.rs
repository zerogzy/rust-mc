//! 岩芯样本的样子（ModelCoresample）：一根 0.25 粗、1 高的柱子，按样本里各矿种的产物分段贴那些方块的粒子贴图，
//! 上下两头贴最后一个矿种的底岩；没有矿就整根石头。原版物品没有摆法（NO_TRANSFORMS），导出时 display 全是不变。

use sim::tech::ItemData;
use world::visual::{Quad, qflag, visuals};

fn layer_of(block: &str) -> u32 {
    world::blocks::reg().default_of(block).map_or(0, |b| visuals().particle[b as usize].0)
}

/// putVertexData + ModelUtils.createBakedQuad：四个顶点依次配 (u0,v0) (u0,v1) (u1,v1) (u1,v0)，uv 是像素。
fn quad(dir: usize, v: [[f32; 3]; 4], uv: [f32; 4], layer: u32) -> Quad {
    let [u0, v0, u1, v1] = uv.map(|x| x / 16.0);
    Quad { pos: v, uv: [[u0, v0], [u0, v1], [u1, v1], [u1, v0]], layer, flags: dir as u32 | (dir as u32) << qflag::SHADE, tint: 0xFF_FFFF, pad: 0 }
}

pub fn quads(tag: u32) -> Vec<Quad> {
    let veins: Vec<&str> = match sim::tech::item_data(tag) {
        Some(ItemData::Coresample { veins, .. }) => veins.iter().map(|v| v.0.as_str()).collect(),
        _ => Vec::new(),
    };
    let minerals: Vec<&sim::tech::mineral::Mineral> = veins.iter().filter_map(|m| sim::tech::mineral::mineral(m)).collect();
    let (w, d) = (0.25f32, 0.25f32);
    let (wo, dof) = ((1.0 - w) / 2.0, (1.0 - d) / 2.0);
    let mut ore: Vec<(u32, i32)> = Vec::new();
    let mut px = 0;
    let mut stone = layer_of("stone");
    if !minerals.is_empty() {
        let alloc = 16 / minerals.len() as i32;
        for m in &minerals {
            for (s, c) in &m.ores {
                let weight = (alloc as f32 * c).round() as i32;
                let b = if s.id < world::blocks::ITEM_BASE { visuals().particle[s.id as usize].0 } else { layer_of(&m.background) };
                ore.push((b, weight));
                px += weight;
            }
            stone = layer_of(&m.background);
        }
    } else {
        px = 16;
    }
    let s_uv = [16.0 * wo, 16.0 * dof, 16.0 * (wo + w), 16.0 * (dof + d)];
    let (e, wst, up, down, s, n) = (0, 1, 2, 3, 4, 5);
    let mut out = vec![
        quad(down, [[wo, 0.0, dof], [wo + w, 0.0, dof], [wo + w, 0.0, dof + d], [wo, 0.0, dof + d]], s_uv, stone),
        quad(up, [[wo, 1.0, dof], [wo, 1.0, dof + d], [wo + w, 1.0, dof + d], [wo + w, 1.0, dof]], s_uv, stone),
    ];
    let sides = |out: &mut Vec<Quad>, h: f32, h1: f32, uvs: [[f32; 4]; 4], t: u32| {
        out.push(quad(n, [[wo, h, dof], [wo, h + h1, dof], [wo + w, h + h1, dof], [wo + w, h, dof]], uvs[0], t));
        out.push(quad(s, [[wo + w, h, dof + d], [wo + w, h + h1, dof + d], [wo, h + h1, dof + d], [wo, h, dof + d]], uvs[2], t));
        out.push(quad(wst, [[wo, h, dof + d], [wo, h + h1, dof + d], [wo, h + h1, dof], [wo, h, dof]], uvs[3], t));
        out.push(quad(e, [[wo + w, h, dof], [wo + w, h + h1, dof], [wo + w, h + h1, dof + d], [wo + w, h, dof + d]], uvs[1], t));
    };
    if ore.is_empty() {
        let uvs = std::array::from_fn(|j| [j as f32 * 4.0, 0.0, (j + 1) as f32 * 4.0, 16.0]);
        sides(&mut out, 0.0, 1.0, uvs, stone);
    } else {
        let mut h = 0.0;
        for (t, weight) in ore {
            let v = if weight > 8 { 16 - weight } else { 8 } as f32;
            let uvs = std::array::from_fn(|j| [j as f32 * 4.0, v, (j + 1) as f32 * 4.0, v + weight as f32]);
            let h1 = weight as f32 / px as f32;
            sides(&mut out, h, h1, uvs, t);
            h += h1;
        }
    }
    out
}

/// getCoresampleInfo 的文字（base = 主色；产量、饱和度那两行深灰）。
pub fn lines(gui: &crate::gui::Gui, d: &ItemData, now: u64, base: u32) -> Vec<(String, u32)> {
    use sim::tech::excavator::Line;
    const DARK: u32 = 0xFF55_5555;
    fn args(a: &[String]) -> Vec<&str> {
        a.iter().map(String::as_str).collect()
    }
    sim::tech::excavator::coresample_lines(d, now)
        .into_iter()
        .map(|l| match l {
            Line::Key { key, args: a, dark } => (if dark { format!("  {}", gui.fill(key, &args(&a))) } else { gui.fill(key, &args(&a)) }, if dark { DARK } else { base }),
            Line::Mineral { pct, key } => (format!("{pct}{}", gui.tr(&key)), base),
            Line::Text(t) => {
                let c = if t.starts_with("Somehow") { 0xFFFF_5555 } else { base };
                (t, c)
            }
            Line::Time(parts) => {
                let t: String = parts.iter().map(|(k, n)| gui.fill(&format!("desc.immersiveengineering.info.{k}"), &[&n.to_string()])).collect();
                (gui.fill("desc.immersiveengineering.info.coresample.timestamp", &[&t]), base)
            }
        })
        .collect()
}
