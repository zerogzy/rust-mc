//! 世界预设自己的新建世界选项（openspec 变更 earth-mod，design.md D4）。
//!
//! | 这里 | 照的原件 |
//! |---|---|
//! | [`super::ClientRegistrar::register_preset_editor`] | NeoForge `RegisterPresetEditorsEvent.register` |
//! | [`PresetEditor`] | 26.3 `net.minecraft.client.gui.screens.worldselection.PresetEditor` |
//!
//! 原版按"自定义"另开一个界面；这里的选项就排在新建世界界面的"世界"页里，所以给的是一组控件（[`EditWidget`]），
//! 由那个界面摆放、画、收输入。

use serde_json::Value;
use world::Identifier;

/// 某个预设的选项。
pub trait PresetEditor: Send + Sync {
    /// 开始编辑（照 `PresetEditor.createEditScreen`）。`settings` 是生成器的设置：新建世界时是预设里的，重新创建时是那个世界的。
    fn create_edit_screen(&self, settings: &Value) -> Box<dyn EditScreen>;
}

/// 正在编辑的选项。
pub trait EditScreen {
    /// 现在有哪些控件，每帧问一次。输入框要一直是同样几个。
    fn widgets(&self) -> Vec<EditWidget>;
    /// 按了按钮。
    fn pressed(&mut self, _id: u8) {}
    /// 输入框里现在应有的字；编辑刚开始和按了按钮以后问。
    fn text(&self, _id: u8) -> String {
        String::new()
    }
    /// 玩家改了输入框里的字。
    fn changed(&mut self, _id: u8, _text: &str) {}
    /// 生成器的设置。None = 没填对，不能创建。
    fn settings(&self) -> Option<Value>;
}

/// 一个控件。`x` 从页面中线算起，`y` 从选项区的顶边算起，单位是界面像素；按钮和输入框高 20。
#[derive(Clone, Debug, PartialEq)]
pub enum EditWidget {
    Button { id: u8, text: String, x: f32, y: f32, width: f32 },
    /// `hint` 是空着时显示的灰字，`max` 是最多几个字。
    EditBox { id: u8, hint: String, max: usize, x: f32, y: f32, width: f32 },
    /// 一行字，左对齐；`error` 用红色写。
    Text { text: String, error: bool, x: f32, y: f32 },
}

/// 登记的编辑器。同一个预设登记两次，后一个顶掉前一个（NeoForge 是 `Map.put`）。
#[derive(Default)]
pub struct PresetEditors(Vec<(Identifier, Box<dyn PresetEditor>)>);

impl PresetEditors {
    pub fn register(&mut self, preset: Identifier, editor: Box<dyn PresetEditor>) {
        self.0.retain(|e| e.0 != preset);
        self.0.push((preset, editor));
    }

    pub fn get(&self, preset: Identifier) -> Option<&dyn PresetEditor> {
        self.0.iter().find(|e| e.0 == preset).map(|e| &*e.1)
    }
}
