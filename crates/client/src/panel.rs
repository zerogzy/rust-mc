//! 光影调参面板（egui，F7 打开）。所有模块、所有参数都从模块文件的声明自动生成。

use gfx::post::PostSystem;
use gfx::post::params::{ParamKind, ParamValue};
use std::path::Path;

/// 世界时间（原版：一天 24000 刻，20 分钟；0 = 日出 6:00）。
pub struct TimeState {
    pub ticks: f64,
    /// 倍速（1 = 原版速度）。
    pub speed: f64,
    pub paused: bool,
}

impl TimeState {
    pub fn advance(&mut self, dt: f64) {
        if !self.paused {
            self.ticks += dt * 20.0 * self.speed;
        }
    }

    /// 0..1，0 = 日出。
    pub fn day_fraction(&self) -> f32 {
        (self.ticks / 24000.0).rem_euclid(1.0) as f32
    }

    /// 原版 DimensionType.timeOfDay：天体角（0 = 正午）。
    pub fn celestial_angle(&self) -> f64 {
        let d = (self.ticks / 24000.0 - 0.25).rem_euclid(1.0);
        let e = 0.5 - (d * std::f64::consts::PI).cos() / 2.0;
        (d * 2.0 + e) / 3.0
    }

    /// 太阳方向：正午在头顶，日出在东（+X），绕 X=0 平面转（原版没有倾角）。
    pub fn sun_dir(&self) -> [f32; 3] {
        let a = self.celestial_angle() * std::f64::consts::TAU;
        [(-a.sin()) as f32, a.cos() as f32, 0.0]
    }

    pub fn clock(&self) -> String {
        let t = (self.ticks + 6000.0).rem_euclid(24000.0);
        let h = (t / 1000.0) as u32;
        let m = ((t % 1000.0) / 1000.0 * 60.0) as u32;
        format!("{h:02}:{m:02}")
    }
}

pub struct PanelState {
    pub preset_name: String,
    pub message: String,
}

pub struct Stats {
    pub fps: f32,
    pub gpu_ms: f32,
}

fn widget(ui: &mut egui::Ui, kind: &ParamKind, label: &str, v: &mut ParamValue) {
    match (kind, v) {
        (ParamKind::Float { min, max }, ParamValue::Float(f)) => {
            let mut s = egui::Slider::new(f, *min..=*max).text(label);
            if *min > 0.0 && *max / *min > 200.0 {
                s = s.logarithmic(true);
            }
            ui.add(s);
        }
        (ParamKind::Int { min, max }, ParamValue::Int(i)) => {
            ui.add(egui::Slider::new(i, *min..=*max).text(label));
        }
        (ParamKind::Enum { options }, ParamValue::Int(i)) => {
            let cur = options.get(*i as usize).cloned().unwrap_or_default();
            egui::ComboBox::from_label(label).selected_text(cur).show_ui(ui, |ui| {
                for (k, o) in options.iter().enumerate() {
                    ui.selectable_value(i, k as i32, o);
                }
            });
        }
        (ParamKind::Bool, ParamValue::Bool(b)) => {
            ui.checkbox(b, label);
        }
        (ParamKind::Color, ParamValue::Color(c)) => {
            ui.horizontal(|ui| {
                ui.color_edit_button_rgb(c);
                ui.label(label);
            });
        }
        _ => {
            ui.label(format!("{label}：类型不匹配"));
        }
    }
}

pub fn draw(root: &mut egui::Ui, post: &mut PostSystem, time: &mut TimeState, weather: &mut sim::weather::Weather, bob_view: &mut bool, stats: &Stats, st: &mut PanelState, preset_dir: &Path) {
    egui::Panel::right("光影面板").default_size(380.0).resizable(true).show(root, |ui| {
        ui.heading("光影");
        ui.label(format!("{:.0} fps　GPU {:.2} ms　（F7 关闭面板）", stats.fps, stats.gpu_ms));
        ui.separator();

        // ---- 时间 ----
        ui.horizontal(|ui| {
            ui.strong("时间");
            ui.label(time.clock());
            ui.checkbox(&mut time.paused, "暂停（P）");
        });
        let mut t = time.ticks.rem_euclid(24000.0);
        if ui.add(egui::Slider::new(&mut t, 0.0..=24000.0).text("一天中的时间（刻，0 = 日出）")).changed() {
            time.ticks = (time.ticks / 24000.0).floor() * 24000.0 + t;
        }
        ui.add(egui::Slider::new(&mut time.speed, 0.0..=2000.0).logarithmic(true).text("时间倍速"));
        ui.horizontal(|ui| {
            ui.strong("天气");
            let now = if weather.thundering && weather.raining { 2 } else { weather.raining as u8 };
            for (k, name, lasts) in [(0, "晴", 96_000), (1, "雨", 18_000), (2, "雷雨", 18_000)] {
                if ui.selectable_label(now == k, name).clicked() {
                    weather.set(k, lasts);
                }
            }
        });
        ui.checkbox(bob_view, "走路镜头晃动（原版默认开；开着时天空和云会跟着每一步摇摆）");
        ui.separator();

        // ---- 预设 ----
        ui.horizontal(|ui| {
            ui.strong("预设");
            ui.text_edit_singleline(&mut st.preset_name);
            if ui.button("保存").clicked() {
                let _ = std::fs::create_dir_all(preset_dir);
                let path = preset_dir.join(format!("{}.json", st.preset_name));
                st.message = match serde_json::to_string_pretty(&post.to_json()).map(|s| std::fs::write(&path, s)) {
                    Ok(Ok(())) => format!("已保存 {}", path.display()),
                    Ok(Err(e)) => format!("保存失败：{e}"),
                    Err(e) => format!("保存失败：{e}"),
                };
            }
        });
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("presets").selected_text("加载预设…").show_ui(ui, |ui| {
                for name in gfx::post::list_presets(preset_dir) {
                    if ui.selectable_label(false, &name).clicked() {
                        let path = preset_dir.join(format!("{name}.json"));
                        match std::fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str(&s).ok()) {
                            Some(v) => {
                                post.load_json(&v);
                                st.preset_name = name.clone();
                                st.message = format!("已加载 {name}");
                            }
                            None => st.message = format!("读不了 {}", path.display()),
                        }
                    }
                }
            });
            if ui.button("全部重新编译").clicked() {
                post.reload_all();
            }
        });
        if !st.message.is_empty() {
            ui.small(&st.message);
        }
        ui.small(format!("模块文件在 {}，改了存盘自动生效", post.shader_dir.display()));
        ui.separator();

        // ---- 模块 ----
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let mut action: Option<(usize, i32)> = None; // (下标, -1 上移 / 1 下移 / 0 删除)
            let n = post.modules.len();
            for i in 0..n {
                let m = &mut post.modules[i];
                ui.horizontal(|ui| {
                    ui.checkbox(&mut m.enabled, "");
                    ui.strong(&m.header.name);
                    ui.weak(format!("{:.2} ms", m.gpu_ms));
                    if ui.small_button("↑").clicked() {
                        action = Some((i, -1));
                    }
                    if ui.small_button("↓").clicked() {
                        action = Some((i, 1));
                    }
                    if ui.small_button("✕").clicked() {
                        action = Some((i, 0));
                    }
                });
                if let Some(e) = &m.error {
                    ui.colored_label(egui::Color32::from_rgb(255, 110, 110), format!("编译错误（仍在用上一个能用的版本）：\n{e}"));
                }
                egui::CollapsingHeader::new(format!("参数（{}）", m.file)).id_salt(("module", i)).show(ui, |ui| {
                    if ui.small_button("恢复默认").clicked() {
                        m.reset_defaults();
                    }
                    let mut section = String::new();
                    let defs = m.header.params.clone();
                    for (d, v) in defs.iter().zip(m.values.iter_mut()) {
                        if d.section != section {
                            section = d.section.clone();
                            ui.add_space(4.0);
                            ui.label(egui::RichText::new(&section).strong());
                        }
                        ui.push_id((i, &d.id), |ui| widget(ui, &d.kind, &d.label, v));
                    }
                });
                ui.separator();
            }
            if let Some((i, a)) = action {
                match a {
                    -1 => post.move_module(i, true),
                    1 => post.move_module(i, false),
                    _ => post.remove_module(i),
                }
            }
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("add").selected_text("添加模块…").show_ui(ui, |ui| {
                    for f in post.available() {
                        if ui.selectable_label(false, &f).clicked() {
                            post.add_module(&f);
                        }
                    }
                });
            });
            ui.small("同一个模块可以加多次；顺序就是执行顺序（前一个的输出是后一个的输入）。");
        });
    });
}

/// 加载中文字体（系统自带的微软雅黑等），否则中文显示成方块。
pub fn install_cjk_font(ctx: &egui::Context) {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    for f in ["msyh.ttc", "msyhl.ttc", "simhei.ttf", "simsun.ttc", "Deng.ttf"] {
        let p = Path::new(&windir).join("Fonts").join(f);
        if let Ok(bytes) = std::fs::read(&p) {
            let mut fonts = egui::FontDefinitions::default();
            fonts.font_data.insert("cjk".into(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
            for fam in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                fonts.families.entry(fam).or_default().push("cjk".into());
            }
            ctx.set_fonts(fonts);
            return;
        }
    }
}
