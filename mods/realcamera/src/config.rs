//! 配置文件 `realcamera.json`，项目照以前设置页里的（原件 `ModConfig`、`BindTarget`、`ClassicConfig`）。

use serde::{Deserialize, Serialize};
use std::path::Path;

const FILE: &str = "realcamera.json";

/// 镜头跟着头的哪些部分走，再偏多少（BindTarget + OffsetConfig）。
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Target {
    pub bind_x: bool,
    pub bind_y: bool,
    pub bind_z: bool,
    pub bind_rotation: bool,
    pub scale: f32,
    /// 前、上、左。
    pub offset: [f32; 3],
    /// 俯仰、偏航、翻滚（度）。
    pub angle: [f32; 3],
    /// 离镜头平面比这还近的面不画。
    pub depth: f32,
}

impl Default for Target {
    fn default() -> Self {
        Self { bind_x: false, bind_y: true, bind_z: false, bind_rotation: false, scale: 1.0, offset: [-0.1, 0.0, 0.0], angle: [0.0; 3], depth: 0.2 }
    }
}

/// 什么时候先不用。
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Off {
    pub sneaking: bool,
    pub crawling: bool,
    pub gliding: bool,
    /// 爬完以后再等几刻。
    pub exit_tick: u32,
}

impl Default for Off {
    fn default() -> Self {
        Self { sneaking: false, crawling: false, gliding: false, exit_tick: 13 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Classic {
    pub off: Off,
    pub scale: f32,
    pub camera: [f32; 3],
    pub center: [f32; 3],
    pub angle: [f32; 3],
    /// 调整键调哪个：0 镜头 1 旋转中心 2 角度。
    pub adjust: u8,
}

impl Default for Classic {
    fn default() -> Self {
        Self { off: Off::default(), scale: 8.0, camera: [-0.5, 0.04, -0.15], center: [0.0; 3], angle: [0.0, 18.0, 0.0], adjust: 0 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Config {
    pub enabled: bool,
    pub is_classic: bool,
    pub dynamic_crosshair: bool,
    pub render_model: bool,
    pub adjust_step: f32,
    pub off: Off,
    /// 调整键调偏移（否则调角度）。
    pub adjust_offset: bool,
    /// 0 = 自动（优先级最高的，也就是第一个）。
    pub index: usize,
    pub move_smooth: f32,
    pub turn_smooth: f32,
    pub targets: [Target; 2],
    pub classic: Classic,
    /// 拿着这些东西时整个不用 / 不画身体（支持 * 通配和 #标签）。
    pub off_items: Vec<String>,
    pub hand_items: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: false,
            is_classic: false,
            dynamic_crosshair: false,
            render_model: true,
            adjust_step: 0.01,
            off: Off::default(),
            adjust_offset: true,
            index: 0,
            move_smooth: 0.4,
            turn_smooth: 0.4,
            targets: [Target::default(), Target { bind_x: true, bind_z: true, bind_rotation: true, ..Target::default() }],
            classic: Classic::default(),
            off_items: Vec::new(),
            hand_items: vec!["minecraft:filled_map".into()],
        }
    }
}

fn degrees(a: f32) -> f32 {
    (a + 180.0).rem_euclid(360.0) - 180.0
}

impl Config {
    pub fn target(&self) -> &Target {
        &self.targets[self.index.saturating_sub(1).min(1)]
    }

    fn target_mut(&mut self) -> &mut Target {
        &mut self.targets[self.index.saturating_sub(1).min(1)]
    }

    pub fn off(&self) -> &Off {
        if self.is_classic { &self.classic.off } else { &self.off }
    }


    /// 读进来的、调过的数都收回到范围里。
    pub fn clamp(&mut self) {
        self.adjust_step = self.adjust_step.clamp(0.0, 1.0);
        self.index = self.index.min(2);
        self.move_smooth = self.move_smooth.clamp(0.0, 0.9);
        self.turn_smooth = self.turn_smooth.clamp(0.0, 0.9);
        for o in [&mut self.off, &mut self.classic.off] {
            o.exit_tick = o.exit_tick.min(40);
        }
        for t in &mut self.targets {
            t.offset = t.offset.map(|v| v.clamp(-1.0, 1.0));
            t.angle = t.angle.map(degrees);
            t.scale = t.scale.clamp(0.0, 64.0);
            t.depth = t.depth.clamp(0.0, 1.0);
        }
        let c = &mut self.classic;
        c.scale = c.scale.clamp(0.0, 64.0);
        c.camera = c.camera.map(|v| v.clamp(-1.0, 1.0));
        c.center = c.center.map(|v| v.clamp(-1.0, 1.0));
        c.angle = c.angle.map(degrees);
        c.adjust = c.adjust.min(2);
    }

    /// 调整键：axis 0 前后 1 上下 2 左右，dir = ±1。
    pub fn adjust(&mut self, axis: usize, dir: f32) {
        let step = self.adjust_step * dir;
        // 调角度时：前后 = 翻滚，上下 = 偏航，左右 = 俯仰（和原模组一样）
        let turn = [2, 1, 0][axis];
        if self.is_classic {
            let c = &mut self.classic;
            match c.adjust {
                1 => c.center[axis] += step,
                2 => c.angle[turn] += step * 100.0,
                _ => c.camera[axis] += step,
            }
        } else if self.adjust_offset {
            self.target_mut().offset[axis] += step;
        } else {
            self.target_mut().angle[turn] += step * 100.0;
        }
        self.clamp();
    }

    pub fn cycle_adjust(&mut self) {
        if self.is_classic {
            self.classic.adjust = (self.classic.adjust + 1) % 3;
        } else {
            self.adjust_offset = !self.adjust_offset;
        }
    }
}


impl Config {
    /// 没有文件就写一份默认的；读不懂的写警告、用默认值，不改写原来的文件。
    pub fn load(dir: &Path) -> Self {
        let path = dir.join(FILE);
        let mut c = match std::fs::read(&path) {
            Ok(b) => serde_json::from_slice(&b).unwrap_or_else(|e| {
                modapi::warn(format!("配置 {FILE} 读不懂，用默认值：{e}"));
                Self::default()
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let c = Self::default();
                c.save(dir);
                c
            }
            Err(e) => {
                modapi::warn(format!("配置 {FILE} 读不了，用默认值：{e}"));
                Self::default()
            }
        };
        c.clamp();
        c
    }

    pub fn save(&self, dir: &Path) {
        let text = serde_json::to_string_pretty(self).expect("配置都是普通的数");
        if let Err(e) = std::fs::create_dir_all(dir).and_then(|()| std::fs::write(dir.join(FILE), text)) {
            modapi::warn(format!("配置 {FILE} 写不了：{e}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adjust_keys() {
        let mut c = Config::default();
        c.targets[0].offset = [-0.1, 0.0, 0.0];
        c.adjust(0, 1.0);
        assert!((c.targets[0].offset[0] + 0.09).abs() < 1e-6);
        c.is_classic = true;
        (0..2).for_each(|_| c.cycle_adjust());
        c.adjust(1, -1.0);
        assert!((c.classic.angle[1] - 17.0).abs() < 1e-4);
    }
}
