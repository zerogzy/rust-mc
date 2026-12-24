//! 路标：存在 saves/<世界>/waypoints.json，不联网、不进世界数据。

use super::pins;
use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// 可选的颜色（Diorama 的 16 种）。
pub const COLORS: [u32; 16] = [
    0xE5484D, 0xF76B15, 0xFFC53D, 0x46A758, 0x12A594, 0x0090FF, 0x3E63DD, 0x8E4EC6, 0xD6409F, 0xFFFFFF, 0xB0B4BA, 0x60646C, 0x8D6B4B, 0x99D52A, 0x7CE2FE, 0xF0C0D8,
];
/// 死亡点最多留几个，再多就丢最老的。
const DEATHS: usize = 5;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Point {
    pub name: String,
    pub pos: [i32; 3],
    #[serde(default)]
    pub icon: String,
    pub color: u32,
    #[serde(default)]
    pub hidden: bool,
}

impl Point {
    pub fn death(&self) -> bool {
        self.icon == pins::DEATH
    }

    pub fn center(&self) -> glam::DVec3 {
        glam::DVec3::new(self.pos[0] as f64 + 0.5, self.pos[1] as f64, self.pos[2] as f64 + 0.5)
    }

    /// 在 (x, y)（GUI 坐标）画图钉：standing = 尖指着这一点，否则圆牌以它为中心。返回占的范围。
    pub fn draw(&self, g: &mut Gui, cv: &mut Canvas, x: f32, y: f32, standing: bool, k: f32, alpha: f32) -> [f32; 4] {
        let d = pins::head(&self.icon) as f32;
        let kind = if standing { "pin" } else { "badge" };
        let (w, h) = if standing { (d + 4.0, d + pins::TIP as f32 + 3.0) } else { (d, d) };
        let (x0, y0) = if standing { (x - w * k / 2.0, y - (d + pins::TIP as f32) * k) } else { (x - w * k / 2.0, y - h * k / 2.0) };
        let a = (alpha * 255.0) as u32;
        if let Some(r) = g.tex(&format!("map/{kind}/{}/{:06x}", self.icon, self.color)) {
            cv.blit_c(r, x0, y0, w * k, h * k, a << 24 | 0xFF_FFFF);
        }
        if self.icon.is_empty()
            && k == 1.0
            && let Some(c) = self.name.chars().next()
        {
            let t = c.to_uppercase().next().unwrap_or(c).to_string();
            let tw = g.text_width(&t);
            g.text(cv, &t, x0 + ((w - tw + 1.0) / 2.0).floor(), y0 + 3.5 + if standing { 0.0 } else { 0.5 }, pins::ink(self.color) & 0xFF_FFFF | a << 24, false);
        }
        [x0, y0, w * k, d * k]
    }
}

#[derive(Default)]
pub struct Points {
    pub list: Vec<Point>,
    file: Option<PathBuf>,
}

impl Points {
    /// dir = None：不存盘（自动测试）。
    pub fn load(dir: Option<&Path>) -> Self {
        let file = dir.map(|d| d.join("waypoints.json"));
        let list = file.as_ref().and_then(|f| std::fs::read(f).ok()).map(|b| {
            serde_json::from_slice(&b).unwrap_or_else(|e| {
                let f = file.as_ref().unwrap();
                eprintln!("路标读不了（{e}），原文件改名为 waypoints.json.damaged");
                let _ = std::fs::rename(f, f.with_extension("json.damaged"));
                Vec::new()
            })
        });
        Self { list: list.unwrap_or_default(), file }
    }

    pub fn save(&self) {
        let Some(f) = &self.file else { return };
        let tmp = f.with_extension("json.tmp");
        let r = serde_json::to_vec_pretty(&self.list).map_err(std::io::Error::other).and_then(|b| std::fs::write(&tmp, b)).and_then(|()| std::fs::rename(&tmp, f));
        if let Err(e) = r {
            eprintln!("路标没存上：{e}");
        }
    }

    /// `floor`：世界最低一层，掉进虚空死的记在这一层。
    pub fn died(&mut self, p: glam::DVec3, floor: i32) {
        let p = p.floor().as_ivec3();
        self.list.push(Point { name: "死亡点".into(), pos: [p.x, p.y.max(floor), p.z], icon: pins::DEATH.into(), color: 0x2B2D31, hidden: false });
        while self.list.iter().filter(|p| p.death()).count() > DEATHS {
            let i = self.list.iter().position(|p| p.death()).unwrap();
            self.list.remove(i);
        }
        self.save();
    }

    /// 没用过的颜色，轮着来。
    pub fn next_color(&self) -> u32 {
        COLORS[self.list.iter().filter(|p| !p.death()).count() % 9]
    }
}
