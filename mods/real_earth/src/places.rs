//! 新建世界的选项：选地点，或者自己填经纬度。

use earth::PLACES;
use modapi::client::preset_editor::{EditScreen, EditWidget, PresetEditor};
use modapi::serde_json::{Value, json};

/// 新世界一格几米。
pub const SCALE: f64 = 5.0;

const LAT: u8 = 0;
const LON: u8 = 1;

pub struct Editor;

impl PresetEditor for Editor {
    fn create_edit_screen(&self, settings: &Value) -> Box<dyn EditScreen> {
        let f = |k: &str, or: f64| settings[k].as_f64().unwrap_or(or).to_string();
        Box::new(Places { lat: f("lat", PLACES[0].1), lon: f("lon", PLACES[0].2) })
    }
}

/// 填着的经纬度。
struct Places {
    lat: String,
    lon: String,
}

impl Places {
    /// 不是数字或者出了范围就是 None。
    fn place(&self) -> Option<(f64, f64)> {
        let (a, o) = (self.lat.trim().parse::<f64>().ok()?, self.lon.trim().parse::<f64>().ok()?);
        ((-80.0..=80.0).contains(&a) && (-180.0..=180.0).contains(&o)).then_some((a, o))
    }

    /// 现在填的是地点表里的第几个。
    fn known(&self) -> Option<usize> {
        let p = self.place()?;
        PLACES.iter().position(|q| (q.1, q.2) == p)
    }
}

impl EditScreen for Places {
    fn widgets(&self) -> Vec<EditWidget> {
        let text = |t: &str, x, y| EditWidget::Text { text: t.into(), error: false, x, y };
        let edit = |id, hint: &str, x| EditWidget::EditBox { id, hint: hint.into(), max: 12, x, y: 41.0, width: 148.0 };
        let name = self.known().map_or("自己填的地点", |i| PLACES[i].0);
        let ok = self.place().is_some();
        let note = if ok { "1 格 = 5 米。地形边走边下载，需要联网；下过的地方断网也能玩。" } else { "纬度填 -80 到 80，经度填 -180 到 180。" };
        vec![
            EditWidget::Button { id: 0, text: format!("出生点：{name}"), x: 5.0, y: 0.0, width: 150.0 },
            text("纬度（北纬为正）", -155.0, 28.0),
            edit(LAT, "30.9", -154.0),
            text("经度（东经为正）", 5.0, 28.0),
            edit(LON, "103.6", 6.0),
            EditWidget::Text { text: note.into(), error: !ok, x: -155.0, y: 70.0 },
        ]
    }

    fn pressed(&mut self, _id: u8) {
        let i = self.known().map_or(0, |i| (i + 1) % PLACES.len());
        (self.lat, self.lon) = (PLACES[i].1.to_string(), PLACES[i].2.to_string());
    }

    fn text(&self, id: u8) -> String {
        if id == LAT { self.lat.clone() } else { self.lon.clone() }
    }

    fn changed(&mut self, id: u8, text: &str) {
        *if id == LAT { &mut self.lat } else { &mut self.lon } = text.into();
    }

    fn settings(&self) -> Option<Value> {
        let (lat, lon) = self.place()?;
        Some(json!({ "lat": lat, "lon": lon, "scale": SCALE }))
    }
}
