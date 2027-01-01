//! 给模组画图用的接口 [`modapi::client::GuiGraphics`] 的客户端实现（openspec 变更 mod-client-ui，design.md D2）。
//!
//! 名字都是完整 id：贴图 `ns:path` 是 jar 里的 `assets/<ns>/<path>`，精灵 `ns:path` 是 `assets/<ns>/textures/gui/sprites/<path>.png`。
//! `minecraft` 走 [`Gui::tex`] 现在的路径（资源索引、原版 jar）；别的命名空间到那个模组的 jar 里读（[`modjar`]），解码后放进 GUI 图集，按名字缓存。
//! 找不到时不画，同一个名字只警告一次。

use super::Gui;
use super::atlas::Rect;
use super::canvas::Canvas;
use glam::{Affine2, Vec2};
use modapi::client::texture::{DynamicTextures, NativeImage};
use modapi::client::{ClientTooltipComponent, GuiGraphics};

/// 包着这一帧的界面状态和画布。
pub struct ModGfx<'a> {
    pub gui: &'a mut Gui,
    pub cv: &'a mut Canvas,
    /// 记下的变换；第一个是开始时的。
    poses: Vec<Option<Affine2>>,
    /// 外面几层的裁剪框。
    clips: Vec<Option<[f32; 4]>>,
}

impl<'a> ModGfx<'a> {
    pub fn new(gui: &'a mut Gui, cv: &'a mut Canvas) -> Self {
        let poses = vec![cv.xf];
        Self { gui, cv, poses, clips: Vec::new() }
    }

    /// 在现在的变换里面再套一个；`m` 是界面像素的，画布上的是屏幕像素的。
    fn transform(&mut self, m: Affine2) {
        let s = Affine2::from_scale(Vec2::splat(self.cv.scale));
        self.cv.xf = Some(self.cv.xf.unwrap_or(Affine2::IDENTITY) * s * m * s.inverse());
    }
}

/// 模组没收尾的变换和裁剪框不留给后面画的。
impl Drop for ModGfx<'_> {
    fn drop(&mut self) {
        self.cv.xf = self.poses[0];
        if let Some(&c) = self.clips.first() {
            self.cv.unclip(c);
        }
    }
}

/// 原版精灵的九宫格边框（原版 `gui.mcmeta` 的 `nine_slice.border`）；这里只有模组用得着的两种，别的整张拉伸。
fn border(sprite: &str) -> Option<f32> {
    let name = sprite.strip_prefix("minecraft:").unwrap_or(sprite);
    match name {
        "widget/button" | "widget/button_highlighted" | "widget/button_disabled" => Some(3.0),
        "widget/text_field" | "widget/text_field_highlighted" => Some(1.0),
        _ => None,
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
            let read = |id: &str| self.read_image(id);
            // 模组自己算的先问（照 TextureManager：登记过的先用），没有再读文件
            let hooks = self.mod_hooks.clone().unwrap_or_else(crate::hooks::shared);
            let made = hooks.ext::<DynamicTextures>().and_then(|t| t.get(ns)).and_then(|f| f(path, &read)).or_else(|| read(id));
            let r = made.map(|img| self.atlas.add_raw(img.width, img.height, img.pixels));
            self.sprites.insert(id.to_owned(), r);
            r
        };
        if r.is_none() && self.mod_missing.insert(id.to_owned()) {
            world::log::warn(format!("找不到模组要画的贴图 {id}，不画"));
        }
        r
    }

    /// 按完整 id（`<命名空间>:textures/….png`）读模组的贴图，给模组自己拼图用。
    pub(crate) fn read_image(&self, id: &str) -> Option<NativeImage> {
        let (ns, path) = id.split_once(':')?;
        self.mod_image(ns, path).map(|img| NativeImage { width: img.width, height: img.height, pixels: img.pixels })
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
        let mut ev = modapi::client::GatherTooltip::new(stack.clone(), self.shift);
        content.fire_gather_tooltip(&mut ev);
        ev.into_components()
    }
}

impl GuiGraphics for ModGfx<'_> {
    fn key_name(&mut self, key: &modapi::client::KeyMapping) -> String {
        use crate::options::{Bind, bind_name};
        bind_name(crate::modkeys::hid_key(key.bound_key()).map_or(Bind::None, Bind::Key), &|k| self.gui.tr(k))
    }
    fn world_recipes(&self) -> sim::rules::WorldRules {
        self.gui.recipes.clone()
    }
    fn enchantments(&self) -> std::sync::Arc<sim::enchantment::Enchantments> {
        self.gui.enchantments.clone()
    }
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
            let [x, y, w, h] = [x, y, width, height].map(|v| v as f32);
            match border(sprite) {
                Some(b) => self.cv.nine_slice(r, x, y, w, h, [b; 4], color, false),
                None => self.cv.blit_c(r, x, y, w, h, color),
            }
        }
    }
    fn tooltip(&mut self, lines: &[(String, u32)], x: i32, y: i32) {
        super::screen::tooltip(self.gui, self.cv, lines, x as f32, y as f32, true);
    }
    fn tooltip_lines(&mut self, stack: &modapi::Stack) -> Vec<(String, u32)> {
        super::screen::stack_lines(self.gui, stack)
    }
    fn item_preview(&mut self, id: &str, stack: &modapi::Stack, [x, y, side]: [i32; 3], size: f32, rot: [f32; 2]) {
        if let Some(r) = super::item_preview::image(self.gui, id, stack, side as f32 * self.cv.scale, size * self.cv.scale, rot) {
            self.cv.blit(r, x as f32, y as f32, side as f32, side as f32);
        }
    }
    fn blit_nine_sliced(&mut self, sprite: &str, x: i32, y: i32, width: i32, height: i32, border: f32, color: u32) {
        if let Some(r) = self.gui.mod_sprite(sprite) {
            let [x, y, w, h] = [x, y, width, height].map(|v| v as f32);
            self.cv.nine_slice(r, x, y, w, h, [border.min(w / 2.0).min(h / 2.0); 4], color, false);
        }
    }
    fn item_name(&mut self, stack: &modapi::Stack) -> String {
        self.gui.item_name(stack.id)
    }
    fn gui_scale(&self) -> f32 {
        self.cv.scale
    }
    fn push_pose(&mut self) {
        self.poses.push(self.cv.xf);
    }
    fn pop_pose(&mut self) {
        // 多退的不算，开始时的那个留着
        if self.poses.len() > 1 {
            self.cv.xf = self.poses.pop().flatten();
        }
    }
    fn pose_translate(&mut self, x: f32, y: f32) {
        self.transform(Affine2::from_translation(Vec2::new(x, y)));
    }
    fn pose_scale(&mut self, x: f32, y: f32) {
        self.transform(Affine2::from_scale(Vec2::new(x, y)));
    }
    fn pose_rotate(&mut self, angle: f32) {
        self.transform(Affine2::from_angle(angle));
    }
    fn enable_scissor(&mut self, x0: i32, y0: i32, x1: i32, y1: i32) {
        // 框也带着变换（ScreenRectangle.transformAxisAligned）
        let s = self.cv.scale;
        let at = |x: i32, y: i32| {
            let p = Vec2::new(x as f32, y as f32) * s;
            self.cv.xf.map_or(p, |m| m.transform_point2(p)) / s
        };
        let (a, b) = (at(x0, y0), at(x1, y1));
        let old = self.cv.clip(a.x, a.y, b.x, b.y);
        self.clips.push(old);
    }
    fn disable_scissor(&mut self) {
        if let Some(c) = self.clips.pop() {
            self.cv.unclip(c);
        }
    }
    fn blit_map_tile(&mut self, layer: u32, r: [f32; 4], uv: [f32; 4], color: u32) {
        let [x0, y0, x1, y1] = r.map(|v| v * self.cv.scale);
        let old = std::mem::replace(&mut self.cv.layer, layer as f32 + 1.0);
        self.cv.quad_px(x0, y0, x1, y1, uv[0], uv[1], uv[2], uv[3], super::canvas::argb(color));
        self.cv.layer = old;
    }
    fn map(&mut self, id: u32, map: &dyn modapi::client::MapData, x: i32, y: i32, size: i32) {
        let mut maps = std::mem::take(&mut self.gui.maps);
        let r = maps.rect(self.gui, id, map);
        self.gui.maps = maps;
        let Some(r) = r else { return };
        let (x, y, size) = (x as f32, y as f32, size as f32);
        self.cv.blit(r, x, y, size, size);
        let Some(arrow) = self.gui.tex("map/decorations/player") else { return };
        for d in map.decorations().into_iter().filter(|d| matches!(d.ty, crate::things::PLAYER | crate::things::OFF_MAP)) {
            // 出了图的标在边上，小一点
            let k = if d.ty == crate::things::OFF_MAP { 2.0 } else { 3.0 };
            let [mx, my] = [d.x, d.y].map(|v| (v as f32 / 2.0 + 64.0) * size / 128.0);
            let old = self.cv.xf;
            self.transform(Affine2::from_angle_translation((d.rot as f32 * 22.5).to_radians(), Vec2::new(x + mx, y + my)));
            self.cv.blit(arrow, -k, -k, 2.0 * k, 2.0 * k);
            self.cv.xf = old;
        }
    }
    fn framed_map(&mut self, id: u32, map: &dyn modapi::client::MapData) {
        let mut maps = std::mem::take(&mut self.gui.maps);
        let r = maps.rect(self.gui, id, map);
        self.gui.maps = maps;
        let Some(r) = r else { return };
        self.cv.blit(r, 0.0, 0.0, 128.0, 128.0);
        for (i, d) in map.decorations().into_iter().enumerate() {
            let Some(r) = crate::things::mark_sprite(d.ty, true).and_then(|s| self.gui.tex(s)) else { continue };
            let at = Vec2::new(d.x as f32, d.y as f32) / 2.0 + 64.0;
            let old = self.cv.xf;
            // 边长 8，挪开半个像素；贴图上下是反的（`innerBlit` 的 V1、V0 对调）
            self.transform(Affine2::from_angle_translation((d.rot as f32 * 22.5).to_radians(), at));
            self.transform(Affine2::from_scale_angle_translation(Vec2::new(4.0, -4.0), 0.0, Vec2::new(-0.5, 0.5)));
            self.cv.blit(r, -1.0, -1.0, 2.0, 2.0);
            self.cv.xf = old;
            let Some(name) = map.decoration_name(i) else { continue };
            let w = self.gui.text_width(&name);
            if w > 0.0 {
                let k = (25.0 / w).clamp(0.0, 6.0 / 9.0);
                self.transform(Affine2::from_scale_angle_translation(Vec2::splat(k), 0.0, at + Vec2::new(-w * k / 2.0, 4.0)));
                self.cv.fill(-1.0, -1.0, w, 9.0, 0x8000_0000);
                self.gui.text(self.cv, &name, 0.0, 0.0, 0xFFFF_FFFF, false);
                self.cv.xf = old;
            }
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
        self.gui.item(self.cv, stack.clone(), x as f32, y as f32, 0.0);
    }
    fn item_tooltip(&mut self, stack: &modapi::Stack, x: i32, y: i32) {
        let lines = super::screen::stack_lines(self.gui, stack);
        super::screen::item_tooltip(self.gui, self.cv, stack, &lines, x as f32, y as f32);
    }
    fn translate(&mut self, key: &str, args: &[&str]) -> String {
        self.gui.fill(key, args)
    }
    fn set_alpha(&mut self, alpha: f32) -> f32 {
        std::mem::replace(&mut self.cv.alpha, alpha)
    }
    fn fill_quad(&mut self, corners: [(f32, f32); 4], color: u32) {
        self.cv.poly(corners, color);
    }
    fn fill_gradient(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, top: u32, bottom: u32) {
        self.cv.gradient(x0 as f32, y0 as f32, x1 as f32, y1 as f32, top, bottom);
    }
    fn split(&mut self, s: &str, width: i32) -> Vec<String> {
        self.gui.wrap(s, width as f32)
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

    /// mod-client-frame / 画图的变换和裁剪 / 套着用：变换套着变换；裁剪按变换以后的位置算；没收尾的不留给后面。
    #[test]
    fn pose_and_scissor() {
        let mut g = Gui::new(None, None, "en_us");
        g.size = (320.0, 240.0);
        let mut cv = Canvas::new(2.0, g.atlas.white);
        {
            let mut m = ModGfx::new(&mut g, &mut cv);
            m.push_pose();
            m.pose_translate(10.0, 5.0);
            m.pose_scale(3.0, 3.0);
            m.fill(1, 1, 3, 3, 0xFFFF_FFFF);
            m.enable_scissor(0, 0, 2, 80);
            m.fill(1, 1, 3, 3, 0xFFFF_FFFF);
            m.pop_pose();
            m.fill(0, 10, 100, 11, 0xFFFF_FFFF);
            m.disable_scissor();
            m.fill(0, 0, 100, 1, 0xFFFF_FFFF);
            // 收尾时忘了退的
            m.pose_translate(50.0, 50.0);
            m.enable_scissor(0, 0, 1, 1);
        }
        cv.fill(0.0, 0.0, 100.0, 1.0, 0xFFFF_FFFF);
        let corners: Vec<[f32; 4]> = cv.verts.chunks(6).map(|q| [q[0].pos[0], q[0].pos[1], q[2].pos[0], q[2].pos[1]]).collect();
        let full = [0.0, 0.0, 200.0, 2.0];
        assert_eq!(corners, [[26.0, 16.0, 38.0, 28.0], [26.0, 16.0, 32.0, 28.0], [20.0, 20.0, 32.0, 22.0], full, full]);
    }

    /// 整个藏起来的物品，模组画的提示框也没有（`ItemStack.getTooltipLines` 给空的）。
    #[test]
    fn hidden_item_has_no_tooltip() {
        let mut g = Gui::new(None, None, "en_us");
        g.size = (320.0, 240.0);
        g.mod_hooks = Some(sim::hooks::Hooks::shared_empty());
        for (hide, drawn) in [(true, false), (false, true)] {
            let comps = sim::components::load(&format!("{{\"minecraft:tooltip_display\":{{hide_tooltip:{hide}}}}}"));
            let stack = sim::item::Stack { comps, ..sim::item::Stack::named("bread", 1).unwrap() };
            let mut cv = Canvas::new(1.0, g.atlas.white);
            let r = super::super::screen::item_tooltip(&mut g, &mut cv, &stack, &[("Bread".to_string(), 0xFFFF_FFFF)], 100.0, 100.0);
            assert_eq!((r.is_some(), !cv.verts.is_empty()), (drawn, drawn), "hide_tooltip:{hide}");
        }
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
