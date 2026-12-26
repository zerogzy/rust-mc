//! 给模组画图用的接口 [`modapi::client::GuiGraphics`] 的客户端实现（openspec 变更 mod-client-ui，design.md D2）。
//!
//! 名字都是完整 id：贴图 `ns:path` 是 jar 里的 `assets/<ns>/<path>`，精灵 `ns:path` 是 `assets/<ns>/textures/gui/sprites/<path>.png`。
//! `minecraft` 走 [`Gui::tex`] 现在的路径（资源索引、原版 jar）；别的命名空间到那个模组的 jar 里读（[`modjar`]），解码后放进 GUI 图集，按名字缓存。
//! 找不到时不画，同一个名字只警告一次。

use super::Gui;
use super::atlas::Rect;
use super::canvas::Canvas;
use modapi::client::{ClientTooltipComponent, GuiGraphics};

/// 包着这一帧的界面状态和画布。
pub struct ModGfx<'a> {
    pub gui: &'a mut Gui,
    pub cv: &'a mut Canvas,
}

impl<'a> ModGfx<'a> {
    pub fn new(gui: &'a mut Gui, cv: &'a mut Canvas) -> Self {
        Self { gui, cv }
    }
}

impl Gui {
    /// 贴图 `ns:path`（`path` 从 `textures/` 起、带 `.png`，例如 `appleskin:textures/icons.png`）在图集里的位置；
    /// 找不到时 `None`，同一个名字只警告一次。
    pub fn mod_texture(&mut self, id: &str) -> Option<Rect> {
        let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
        let r = if ns == "minecraft" {
            // Gui::tex 的名字是 textures/ 下面、不带 .png 的路径
            path.strip_prefix("textures/").and_then(|p| p.strip_suffix(".png")).and_then(|p| self.tex(p))
        } else if let Some(r) = self.sprites.get(id) {
            *r
        } else {
            let r = self.mod_image(ns, path).map(|img| self.atlas.add_raw(img.width, img.height, img.pixels));
            self.sprites.insert(id.to_owned(), r);
            r
        };
        if r.is_none() && self.mod_missing.insert(id.to_owned()) {
            world::log::warn(format!("找不到模组要画的贴图 {id}，不画"));
        }
        r
    }

    /// 模组 `ns` 的贴图：先问资源包，再读模组 jar。
    pub(super) fn mod_image(&self, ns: &str, path: &str) -> Option<assets::Rgba> {
        let jars = self.mod_jars.unwrap_or_else(modjar::get);
        let bytes = assets::packs::active().read(&format!("assets/{ns}/{path}"), |n| jars.read(ns, n))?;
        assets::decode_png(&bytes).inspect_err(|e| world::log::warn(format!("模组贴图 {ns}:{path} 不是能读的 png：{e}"))).ok()
    }

    /// 精灵 `ns:path`（例如 `minecraft:hud/food_full`）在图集里的位置；找不到时 `None`，同一个名字只警告一次。
    pub fn mod_sprite(&mut self, id: &str) -> Option<Rect> {
        let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
        self.mod_texture(&format!("{ns}:textures/gui/sprites/{path}.png"))
    }

    /// 物品提示框的收集事件（NeoForge `RenderTooltipEvent.GatherComponents`，D6）：带物品和 Shift，返回模组追加的组件。
    pub fn gather_tooltip(&self, stack: &modapi::Stack) -> Vec<Box<dyn ClientTooltipComponent>> {
        let hooks = self.mod_hooks.clone().unwrap_or_else(crate::hooks::shared);
        let content = modapi::client::ClientContent::of(&hooks);
        if !content.has_tooltip_handlers() {
            return Vec::new();
        }
        let mut ev = modapi::client::GatherTooltip::new(*stack, self.shift);
        content.fire_gather_tooltip(&mut ev);
        ev.into_components()
    }
}

impl GuiGraphics for ModGfx<'_> {
    fn gui_width(&self) -> i32 {
        self.gui.size.0 as i32
    }
    fn gui_height(&self) -> i32 {
        self.gui.size.1 as i32
    }
    fn blit(&mut self, texture: &str, x: i32, y: i32, u: f32, v: f32, width: i32, height: i32, texture_width: i32, texture_height: i32, color: u32) {
        let Some(r) = self.gui.mod_texture(texture) else { return };
        if texture_width <= 0 || texture_height <= 0 {
            return;
        }
        // 贴图实际大小和模组说的总宽高不一样（高清资源包）时按比例取同一块
        let (kx, ky) = (r.w as f32 / texture_width as f32, r.h as f32 / texture_height as f32);
        self.cv.blit_sub(r, x as f32, y as f32, width as f32, height as f32, u * kx, v * ky, width as f32 * kx, height as f32 * ky, color);
    }
    fn blit_sprite(&mut self, sprite: &str, x: i32, y: i32, width: i32, height: i32, color: u32) {
        if let Some(r) = self.gui.mod_sprite(sprite) {
            self.cv.blit_c(r, x as f32, y as f32, width as f32, height as f32, color);
        }
    }
    fn text(&mut self, s: &str, x: i32, y: i32, color: u32, shadow: bool) {
        self.gui.text(self.cv, s, x as f32, y as f32, color, shadow);
    }
    fn text_width(&mut self, s: &str) -> i32 {
        self.gui.text_width(s) as i32
    }
    fn fill(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, color: u32) {
        self.cv.fill(x0 as f32, y0 as f32, x1 as f32, y1 as f32, color);
    }
    fn item(&mut self, stack: &modapi::Stack, x: i32, y: i32) {
        self.gui.item(self.cv, *stack, x as f32, y as f32, 0.0);
    }
    fn item_tooltip(&mut self, stack: &modapi::Stack, x: i32, y: i32) {
        let lines = super::screen::stack_lines(self.gui, stack);
        super::screen::item_tooltip(self.gui, self.cv, stack, &lines, x as f32, y as f32);
    }
    fn translate(&mut self, key: &str, args: &[&str]) -> String {
        self.gui.fill(key, args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 找不到的贴图只警告一次（同一个名字画多少次都一样），也不进图集。
    #[test]
    fn missing_warns_once() {
        let mut g = Gui::new(None, None, "en_us");
        g.mod_jars = Some(Box::leak(Box::new(modjar::Jars::empty())));
        let log = world::log::Capture::start();
        let id = "rmc_modgfx_unit:textures/x.png";
        for _ in 0..3 {
            assert!(g.mod_texture(id).is_none());
        }
        assert_eq!(log.lines().iter().filter(|l| l.contains(id)).count(), 1);
        assert!(g.mod_sprite("minecraft:hud/rmc_none").is_none(), "没有原版 jar 时原版精灵也找不到，不崩");
    }

    /// 没有模组组件时，物品提示框（一行、多行）和只画文字行的提示框逐顶点一样，内容区高照旧（D6）。
    #[test]
    fn item_tooltip_without_components_unchanged() {
        use super::super::screen::{item_tooltip, tooltip};
        let mut g = Gui::new(None, None, "en_us");
        g.size = (320.0, 240.0);
        g.mod_hooks = Some(sim::hooks::Hooks::shared_empty());
        let stack = sim::item::Stack::named("bread", 1).unwrap();
        for (n, want_h) in [(1, 8.0), (3, 30.0)] {
            let lines: Vec<(String, u32)> = (0..n).map(|k| (format!("line {k}"), 0xFFFF_FFFF)).collect();
            let mut old = Canvas::new(1.0, g.atlas.white);
            tooltip(&mut g, &mut old, &lines, 100.0, 100.0, true);
            let mut new = Canvas::new(1.0, g.atlas.white);
            let r = item_tooltip(&mut g, &mut new, &stack, &lines, 100.0, 100.0).unwrap();
            assert_eq!(r[3], want_h, "{n} 行的内容区高");
            let key = |v: &gfx::GuiVertex| (v.pos, v.uv, v.color, v.layer);
            assert_eq!(old.verts.iter().map(key).collect::<Vec<_>>(), new.verts.iter().map(key).collect::<Vec<_>>(), "{n} 行");
        }
    }
}
