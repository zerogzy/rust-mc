//! 游戏界面（照原版 26.3，见 原版交互参考.md 第 6–10 章）：快捷栏、物品栏、创造模式物品栏、文字、物品图标、提示框。
//! 坐标全是 GUI 像素（屏幕像素 / GUI 缩放），颜色是 ARGB（sRGB 数值）。

pub mod atlas;
pub mod bars;
pub mod canvas;
pub mod chat;
pub mod death;
pub mod experience;
pub mod font;
pub mod hudlayers;
pub mod hudwalk;
pub mod icons;
pub mod jei;
pub mod menu;
pub mod modes;
pub mod modgfx;
pub mod modscreen;
pub mod modui;
pub mod preview;
pub mod raster;
pub mod recipe_book;
pub mod screen;
pub mod sidebar;
pub mod sign;
pub mod titles;
pub mod toasts;
pub mod vitals;

use std::collections::HashMap;
use std::sync::Arc;

use atlas::{Atlas, Rect};
use canvas::Canvas;
use world::BlockId;

use crate::inventory::{Inventory, Stack};

const WHITE: u32 = 0xFFFF_FFFF;

/// 多饱：0 空腹（≤ 两成）1 有点饿（≤ 一半）2 正常（≤ 八成）3 饱腹（HungerDisplayBand）。
pub fn hunger_band(food: u32, full: u32) -> usize {
    (food * 5 > full) as usize + (food * 2 > full) as usize + (food * 5 > full * 4) as usize
}

pub fn hunger_color(food: u32, full: u32) -> u32 {
    [0xFFFF_5555, 0xFFFF_FF55, WHITE, 0xFF55_FF55][hunger_band(food, full)]
}

pub use ::game::command::{item_name_in, lang_key};

#[cfg(test)]
mod lang_key_tests {
    #[test]
    fn short_and_namespaced() {
        assert_eq!(super::lang_key("item", "cow_spawn_egg"), "item.minecraft.cow_spawn_egg");
        assert_eq!(super::lang_key("item", "waddles:adelie_penguin_spawn_egg"), "item.waddles.adelie_penguin_spawn_egg");
        assert_eq!(super::lang_key("entity", "waddles:adelie_penguin"), "entity.waddles.adelie_penguin");
    }
}

pub struct Gui {
    pub atlas: Atlas,
    pub font: font::Font,
    pub icons: icons::Icons,
    pub(crate) jar: Option<assets::Jar>,
    index: Option<assets::AssetIndex>,
    sprites: HashMap<String, Option<Rect>>,
    /// 服务器图标，按内容的哈希。不放进 `sprites`：那些换资源包时要重读。
    server_icons: HashMap<u64, Option<Rect>>,
    /// 选择界面里各个资源包的图标。
    pack_icons: HashMap<String, Rect>,
    /// CC 平滑字体画好的字（字、GUI 缩放）。
    pub cc_glyphs: HashMap<(char, u32), Option<crate::home::cc::Glyph>>,
    lang: Arc<HashMap<String, String>>,
    /// Hud.toolHighlightTimer 和上一刻手上的物品。
    tool_timer: i32,
    last_tool: Option<(BlockId, u32)>,
    pub message: (String, i32),
    /// `title` 命令的。
    pub titles: titles::Titles,
    /// 记分板的侧边栏：(哪一刻算的, 内容)。
    pub sidebar: (u64, Option<sim::commands::Sidebar>),
    /// 右上角弹出的提示。
    pub toasts: toasts::Toasts,
    /// 血条和定位栏。
    pub bars: bars::Bars,
    /// 头一次遇到某件事的提示，一条一条来：(折好的行, 还显示几刻)。
    tips: std::collections::VecDeque<(String, i32)>,
    pub meters: vitals::Meters,
    /// 死亡界面。
    pub death: Option<death::Death>,
    /// 切模式的界面（F3 + F4）。
    pub modes: Option<modes::Modes>,
    /// 正在写的告示牌。
    pub sign: Option<sign::SignEdit>,
    pub chat: chat::Chat,
    pub screen: Option<screen::Screen>,
    /// 改枪、打印机的界面。
    pub page: Option<crate::guns::ui::Page>,
    /// Shift 按着（说明文字用）。
    pub shift: bool,
    pub ctrl: bool,
    /// 物品列表和配方查看；画的时候暂时拿出去。
    pub jei: Option<jei::Jei>,
    /// 鼠标位置（GUI 像素）。
    pub mouse: (f32, f32),
    /// 部分刻（模组自己画的界面要）。
    pub partial: f32,
    pub scale: u32,
    /// 界面尺寸选项（0 = 自动）。
    pub max_scale: u32,
    pub size: (f32, f32),
    /// 账号；测试里没有。
    pub login: Option<account::Login>,
    /// 多人游戏；测试里没有，自己要的自己放。
    pub multiplayer: Option<crate::multiplayer::Multiplayer>,
    pub preview: Option<preview::Preview>,
    /// 鸡笼界面里的鸡：(宽, 高, 在图集哪)。
    hen: Option<(u32, u32, Rect)>,
    /// 创造模式物品栏上次停在的页（原版是静态变量，关掉再开保留）。
    pub creative_tab: screen::Tab,
    /// 世界时间（提示框里热菜还能热多久）。
    pub time: u64,
    /// 模组贴图从哪个 jar 表读（`None` 是全局的 `modjar::get()`；测试用自己拼的 jar 时设，mod-client-ui D2）。
    pub mod_jars: Option<&'static modjar::Jars>,
    /// 模组画图时找不到、已经警告过的名字（同一个名字只警告一次）。
    pub mod_missing: std::collections::HashSet<String>,
    /// 发提示框收集事件用的事件总线（`None` 是全局的 `hooks::shared()`；测试用自己建的时设，mod-client-ui D6）。
    pub mod_hooks: Option<std::sync::Arc<sim::hooks::Hooks>>,
    /// 容器界面里最早按下、还没松开的鼠标键（拖动事件用，mod-client-ui D5）。
    pub mod_mouse_held: Option<u8>,
    /// 这次滚轮内置界面用掉没有（滚轮的之后事件用，mod-client-events D4）。
    pub wheel_used: bool,
}

/// 语言文件里旧名字的键换成新名字、不用的去掉（`DeprecatedTranslationsInfo.applyToMap`）；`info` 是 jar 里的 `deprecated.json`。
/// 游戏规则的译名、重写过的几句命令反馈都靠它。
fn rename_keys(lang: &mut HashMap<String, String>, info: &[u8]) {
    #[derive(serde::Deserialize)]
    struct Info {
        removed: Vec<String>,
        renamed: HashMap<String, String>,
    }
    let Ok(info) = serde_json::from_slice::<Info>(info) else { return };
    for k in &info.removed {
        lang.remove(k);
    }
    for (from, to) in info.renamed {
        match lang.remove(&from) {
            Some(v) => lang.insert(to, v),
            None => lang.remove(&to),
        };
    }
}

impl Gui {
    pub fn new(mut jar: Option<assets::Jar>, index: Option<&assets::AssetIndex>, lang: &str) -> Self {
        let atlas = Atlas::new();
        let font = match jar.as_mut() {
            Some(j) => font::Font::load(j, index),
            None => font::Font::load_empty(),
        };
        let mut g = Self {
            atlas,
            font,
            icons: icons::Icons::default(),
            jar,
            index: index.cloned(),
            sprites: HashMap::new(),
            server_icons: HashMap::new(),
            pack_icons: HashMap::new(),
            cc_glyphs: HashMap::new(),
            lang: Default::default(),
            max_scale: 0,
            tool_timer: 0,
            last_tool: None,
            message: (String::new(), 0),
            titles: Default::default(),
            sidebar: Default::default(),
            toasts: Default::default(),
            bars: Default::default(),
            tips: Default::default(),
            meters: Default::default(),
            death: None,
            modes: None,
            sign: None,
            chat: Default::default(),
            page: None,
            shift: false,
            ctrl: false,
            screen: None,
            jei: None,
            mouse: (0.0, 0.0),
            partial: 0.0,
            scale: 1,
            size: (0.0, 0.0),
            login: None,
            multiplayer: None,
            preview: Some(preview::Preview::new()),
            hen: None,
            creative_tab: screen::Tab::Items(0),
            time: 0,
            mod_jars: None,
            mod_missing: Default::default(),
            mod_hooks: None,
            mod_mouse_held: None,
            wheel_used: false,
        };
        g.load_lang(lang);
        g
    }

    /// 换语言：英文（jar 里）垫底，再盖上选的语言。
    pub fn load_lang(&mut self, code: &str) {
        let mut lang = HashMap::new();
        let en = self.jar.as_mut().and_then(|j| j.read("assets/minecraft/lang/en_us.json").ok());
        let own = (code != "en_us").then(|| self.index.as_ref().and_then(|i| i.read(&format!("minecraft/lang/{code}.json")))).flatten();
        // 26.3 ClientLanguage：先 en_us（原版、各模组 jar），再选的语言（原版、各模组 jar）盖上
        let codes = if code == "en_us" { vec![(en, "en_us")] } else { vec![(en, "en_us"), (own, code)] };
        // 移植的模组自带的文字（ftb-essentials-mod D2），排在同一种语言的 jar 前面，jar 能盖过它
        let hooks = self.mod_hooks.clone().unwrap_or_else(crate::hooks::shared);
        for (b, c) in codes {
            if let Some(b) = b
                && let Ok(m) = serde_json::from_slice::<HashMap<String, String>>(&b)
            {
                lang.extend(m);
            }
            lang.extend(hooks.language(c).map(|(k, v)| (k.to_string(), v.to_string())));
            lang.extend(assets::resource::mod_lang(modjar::get(), c));
            assets::packs::active().lang(c, modjar::get(), &mut lang);
        }
        if let Some(b) = self.jar.as_mut().and_then(|j| j.read("assets/minecraft/lang/deprecated.json").ok()) {
            rename_keys(&mut lang, &b);
        }
        for &(name, _, _, zh, en) in world::extra::ITEMS.iter().filter(|i| !i.3.is_empty()) {
            lang.insert(format!("item.minecraft.{name}"), if code.starts_with("zh") { zh } else { en }.into());
        }
        for &(name, _, zh, en) in world::guns::ITEMS {
            lang.insert(format!("item.minecraft.{name}"), if code.starts_with("zh") { zh } else { en }.into());
        }
        for (name, zh, en) in world::farm::NAMES {
            lang.insert(format!("block.minecraft.{name}"), if code.starts_with("zh") { zh } else { en }.into());
        }
        for &(name, zh, en) in world::furniture::names() {
            let kind = if world::reg().find(name).is_some() || world::reg().item(name).is_some_and(|i| i < world::blocks::ITEM_BASE) { "block" } else { "item" };
            lang.insert(format!("{kind}.minecraft.{name}"), if code.starts_with("zh") { zh } else { en }.into());
        }
        for &(name, zh, en) in world::food::names().iter().chain(world::tech::names()) {
            let kind = if world::reg().find(name).is_some() || world::reg().item(name).is_some_and(|i| i < world::blocks::ITEM_BASE) { "block" } else { "item" };
            lang.insert(format!("{kind}.minecraft.{name}"), if code.starts_with("zh") { zh } else { en }.into());
        }
        for &(key, zh, en, _) in world::food::tabs().iter().chain(world::tech::tabs()) {
            lang.insert(key.into(), if code.starts_with("zh") { zh } else { en }.into());
        }
        for (file, what) in [("food_lang.json", "食物模组"), ("furniture_lang.json", "家具"), ("backpack_lang.json", "精妙背包"), ("warborn_lang.json", "WarBorn"), ("tech_lang.json", "科技模组")] {
            let own: HashMap<String, [String; 2]> = serde_json::from_slice(assets::extra(file).unwrap_or(b"{}")).unwrap_or_else(|_| panic!("{what}的文字坏了"));
            lang.extend(own.into_iter().map(|(k, [zh, en])| (k, if code.starts_with("zh") { zh } else { en })));
        }
        let farm = if code.starts_with("zh") { include_str!("../../data/farm/zh.json") } else { include_str!("../../data/farm/en.json") };
        let guns = if code.starts_with("zh") { include_str!("../../data/guns/zh.json") } else { include_str!("../../data/guns/en.json") };
        let eff = if code.starts_with("zh") { include_str!("../../data/effortless/zh.json") } else { include_str!("../../data/effortless/en.json") };
        for t in [jei::lang(code.starts_with("zh")), crate::curio::lang(code.starts_with("zh")), farm, guns, eff] {
            let own: HashMap<String, String> = serde_json::from_str(t).expect("自带的文字坏了");
            lang.extend(own);
        }
        // ParCool 的死亡消息（摩擦烧伤）
        let wall = if code.starts_with("zh") { "%1$s 无法承受因摩擦产生热量所带来的烧伤" } else { "%1$s couldn't bear the burns caused by the frictional heat." };
        lang.insert("death.attack.parcool.wall_slide".into(), wall.into());
        self.lang = Arc::new(lang);
        if let Some(j) = &mut self.jei {
            j.forget_names();
        }
    }

    /// 所有语言：(代码, "名字 (地区)")，按代码排（资源索引的 pack.mcmeta）。
    pub fn languages(&self) -> Vec<(String, String)> {
        let v = self.index.as_ref().and_then(|i| i.read("pack.mcmeta")).and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok());
        let mut out: Vec<(String, String)> = Vec::new();
        for (k, l) in v.as_ref().and_then(|v| v.get("language")).and_then(|l| l.as_object()).into_iter().flatten() {
            let s = |n: &str| l.get(n).and_then(|x| x.as_str()).unwrap_or("?");
            out.push((k.clone(), format!("{} ({})", s("name"), s("region"))));
        }
        if !out.iter().any(|l| l.0 == "en_us") {
            out.push(("en_us".into(), "English (US)".into()));
        }
        out.sort();
        out
    }

    /// 标题画面的标语（splashes.txt）。
    pub fn splashes(&mut self) -> Vec<String> {
        let b = self.jar.as_mut().and_then(|j| j.read("assets/minecraft/texts/splashes.txt").ok());
        let b = b.or_else(|| self.index.as_ref()?.read("minecraft/texts/splashes.txt"));
        let s = b.map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        s.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()
    }

    /// 折行（GUI 像素宽）：\n 处必断，空格处优先断，没有空格（中文）就按字断。
    pub fn wrap(&mut self, s: &str, width: f32) -> Vec<String> {
        let mut out = Vec::new();
        for para in s.split('\n') {
            let mut line = String::new();
            for c in para.chars() {
                line.push(c);
                if self.text_width(&line) > width && line.chars().count() > 1 {
                    let cut = match line.rfind(' ') {
                        Some(i) if i > 0 && c != ' ' && c.is_ascii() => i,
                        _ => line.len() - c.len_utf8(),
                    };
                    let rest = line[cut..].trim_start().to_string();
                    line.truncate(cut);
                    out.push(std::mem::replace(&mut line, rest));
                }
            }
            out.push(line);
        }
        out
    }

    /// 同 [`Self::wrap`]，字里有 § 码：码不占宽，断开以后接着的一行开头写上还没完的码。
    pub fn wrap_coded(&mut self, s: &str, width: f32) -> Vec<String> {
        let mut out = Vec::new();
        for para in font::carry(s.split('\n')) {
            let (mut line, mut codes) = (String::new(), String::new());
            // 最后一个空格在哪，和到那里为止的码
            let mut space: Option<(usize, String)> = None;
            let mut it = para.chars();
            while let Some(c) = it.next() {
                if c == '§' {
                    line.extend(font::take_code(&mut it, &mut codes));
                    continue;
                }
                line.push(c);
                if self.coded_width(&line) > width && font::styled(&line, 0).len() > 1 {
                    let at_space = space.take().filter(|_| c != ' ' && c.is_ascii());
                    let (cut, still) = at_space.unwrap_or_else(|| (line.len() - c.len_utf8(), codes.clone()));
                    let rest = still + line[cut..].trim_start();
                    line.truncate(cut);
                    out.push(std::mem::replace(&mut line, rest));
                } else if c == ' ' && font::styled(&line, 0).len() > 1 {
                    space = Some((line.len() - 1, codes.clone()));
                }
            }
            out.push(line);
        }
        out
    }

    pub fn tr(&self, key: &str) -> String {
        self.lang.get(key).cloned().unwrap_or_else(|| key.to_string())
    }

    /// 动物叫什么。
    pub fn mob_name(&self, name: &str) -> String {
        if let Some(n) = self.lang.get(&lang_key("entity", name)) {
            return n.clone();
        }
        let egg = self.tr(&lang_key("item", &format!("{name}_spawn_egg")));
        egg.trim_end_matches("刷怪蛋").trim_end_matches(" Spawn Egg").into()
    }

    pub fn item_name(&self, id: BlockId) -> String {
        item_name_in(&self.lang, id)
    }

    /// 当前语言的全部文字。
    pub fn words(&self) -> Arc<HashMap<String, String>> {
        self.lang.clone()
    }

    /// 组件里 `translate` 的字。
    pub(super) fn words_of(&self, key: &str, args: &[String]) -> String {
        game::command::fill(self.tr(key), args)
    }

    /// 一叠东西显示的名字：起过名的用那个名字（斜体）。
    pub fn stack_name(&self, s: &Stack) -> String {
        let own = if s.name() == "package" { None } else { sim::components::name(s, &|k, a| self.words_of(k, a)) };
        let n = own.map_or_else(|| self.item_name(s.id), |n| n.0);
        // BlockItemBalloon.getName：带高度的后面写 (+n)
        match sim::tech::balloon::offset(s) {
            0 => n,
            k => format!("{n} (+{k})"),
        }
    }

    /// 读一张界面贴图（textures/<name>.png），第一次用时放进图集。
    pub fn tex(&mut self, name: &str) -> Option<Rect> {
        if let Some(r) = self.sprites.get(name) {
            return *r;
        }
        let r = self.image(name).map(|img| self.atlas.add_raw(img.width, img.height, img.pixels));
        self.sprites.insert(name.to_string(), r);
        r
    }

    /// 资源包换了：读过的界面贴图、位图字、语言都重读。大小没变的贴图留在图集原来的地方——好些界面自己记着位置。
    pub fn reload(&mut self, lang: &str) {
        for (name, old) in std::mem::take(&mut self.sprites) {
            let img = match name.split_once(':') {
                Some((ns, path)) => self.mod_image(ns, path),
                None => self.image(&name),
            };
            let r = match (img, old) {
                (Some(img), Some(r)) if (img.width, img.height) == (r.w, r.h) => {
                    self.atlas.update(r, img.pixels);
                    Some(r)
                }
                (img, _) => img.map(|img| self.atlas.add_raw(img.width, img.height, img.pixels)),
            };
            self.sprites.insert(name, r);
        }
        self.mod_missing.clear();
        self.forget_waypoint_styles();
        if let Some(j) = self.jar.as_mut() {
            self.font.reload(j);
        }
        self.load_lang(lang);
    }

    /// 读一张界面贴图。
    fn image(&mut self, name: &str) -> Option<assets::Rgba> {
        // 资源索引里有的优先：同名的在 jar 里只是占位小图
        let img = name.strip_prefix("jei/").and_then(jei::png);
        let img = img.or_else(|| name.strip_prefix("curios/").and_then(crate::curio::png));
        let img = img.or_else(|| name.strip_prefix("map/").and_then(crate::map::picture));
        let img = img.or_else(|| name.strip_prefix("effortless/").and_then(crate::effortless::draw::png));
        let img = img.or_else(|| (name == "parcool/stamina_bar").then(|| assets::decode_png(include_bytes!("../../data/parcool/stamina_bar.png")).ok()).flatten());
        let img = img.or_else(|| name.strip_prefix("guns/").and_then(|_| assets::decode_png(assets::extra(&format!("{name}.png"))?).ok()));
        let img = img.or_else(|| self.index.as_ref().and_then(|i| i.texture(name)));
        let mut img = img.or_else(|| self.jar.as_mut().and_then(|j| j.texture(name).ok()));
        // 暗角贴图的深浅写在颜色里（原版用乘的混合），界面只会按透明度盖：挪到透明度上
        if name == "misc/vignette"
            && let Some(img) = &mut img
        {
            img.pixels.chunks_exact_mut(4).for_each(|p| p.copy_from_slice(&[255, 255, 255, p[0]]));
        }
        img
    }

    /// 官方 jar 根目录里的图（`pack.png`）。
    pub fn root_png(&mut self, name: &str) -> Option<assets::Rgba> {
        assets::decode_png(&self.jar.as_mut()?.read(name).ok()?).ok()
    }

    /// 资源包 `id` 的图标（64×64 的像素）放进图集；放过的改写原来的格子。
    pub fn pack_icon(&mut self, id: &str, px: Vec<u8>) -> Rect {
        if let Some(&r) = self.pack_icons.get(id) {
            self.atlas.update(r, px);
            return r;
        }
        let r = self.atlas.add_raw(menu::packs::ICON, menu::packs::ICON, px);
        self.pack_icons.insert(id.into(), r);
        r
    }

    /// 服务器图标，最大画 64×64；解不出来的没有。
    pub fn server_icon(&mut self, png: &[u8]) -> Option<Rect> {
        let mut hash = std::hash::DefaultHasher::new();
        std::hash::Hash::hash(png, &mut hash);
        let key = std::hash::Hasher::finish(&hash);
        if let Some(r) = self.server_icons.get(&key) {
            return *r;
        }
        let r = assets::decode_png(png).ok().filter(|i| i.width > 0 && i.height > 0).map(|i| {
            let (w, h) = (i.width.min(64), i.height.min(64));
            // 大的隔点取，不占图集
            let at = |x: u32, y: u32| ((y * i.height / h * i.width + x * i.width / w) * 4) as usize;
            let pixels = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).flat_map(|(x, y)| i.pixels[at(x, y)..at(x, y) + 4].to_vec()).collect();
            self.atlas.add_raw(w, h, pixels)
        });
        self.server_icons.insert(key, r);
        r
    }

    /// 界面贴图的像素（不进图集；CC 口袋电脑在手上的屏幕自己拼图用）。
    pub fn texture_pixels(&mut self, name: &str) -> Option<assets::Rgba> {
        self.index.as_ref().and_then(|i| i.texture(name)).or_else(|| self.jar.as_mut().and_then(|j| j.texture(name).ok()))
    }

    pub fn sprite(&mut self, name: &str) -> Option<Rect> {
        self.tex(&format!("gui/sprites/{name}"))
    }

    /// 每游戏刻（Hud.tick 的物品名计时）。
    pub fn tick(&mut self, held: Option<Stack>) {
        let id = held.map(|s| (s.id, s.title));
        match id {
            None => self.tool_timer = 0,
            Some(_) if id != self.last_tool => self.tool_timer = 40,
            Some(_) => {
                if self.tool_timer > 0 {
                    self.tool_timer -= 1;
                }
            }
        }
        self.last_tool = id;
        self.message.1 = (self.message.1 - 1).max(0);
        self.titles.tick();
        if let Some(t) = self.tips.front_mut() {
            t.1 -= 1;
            if t.1 <= 0 {
                self.tips.pop_front();
            }
        }
        if let Some(d) = &mut self.death {
            d.ticks += 1;
        }
    }

    /// 画一格物品（16×16）和数量。pop = 拾取弹跳（popTime − partialTick）。
    pub fn item(&mut self, cv: &mut Canvas, s: Stack, x: f32, y: f32, pop: f32) {
        let r = if s.broken() {
            self.icons.item_as(s.id, 1 + world::visual::BROKEN_ELYTRA as u32, self.scale, &mut self.atlas)
        } else if s.tag != 0 && (s.name() == "skewer_plate" || !crate::grilling::spice(s.id, s.tag).is_empty()) || s.name() == "signature_cocktail" || s.name() == "coresample" {
            self.icons.tagged(s.id, s.tag, self.scale, &mut self.atlas)
        } else if let Some(a) = oily(s) {
            self.icons.item_as(s.id, 1 + a as u32, self.scale, &mut self.atlas)
        } else if sim::backpack::is_backpack(s.id) {
            self.icons.backpack(s.id, s.tag, self.scale, &mut self.atlas)
        } else {
            self.icons.item(s.id, self.scale, &mut self.atlas)
        };
        if pop > 0.0 {
            // 以 (x+8, y+12) 为中心缩放：sx = 1/(1+pop/5)，sy = ((1+pop/5)+1)/2
            let k = 1.0 + pop / 5.0;
            let (sx, sy) = (1.0 / k, (k + 1.0) / 2.0);
            let (cx, cy) = (x + 8.0, y + 12.0);
            let (x0, y0) = (cx + (x - cx) * sx, cy + (y - cy) * sy);
            let (x1, y1) = (cx + (x + 16.0 - cx) * sx, cy + (y + 16.0 - cy) * sy);
            cv.blit(r, x0, y0, x1 - x0, y1 - y0);
        } else {
            cv.blit(r, x, y, 16.0, 16.0);
        }
        crate::guns::ui::badge(self, cv, s.id, x, y);
        if s.tag != 0 && s.name() == "door_mat" {
            crate::home::mat(cv, s.tag, x, y);
        }
        // 耐久条（GuiGraphics.itemBar）；森罗烧烤特制调料按用了几次（SeasoningItem.isBarVisible：没用过、用完都不画）
        let spice = (s.name() == "special_seasoning").then(|| kg_rec(s.tag).uses.min(16) as f32).filter(|&u| u > 0.0);
        if s.damage > 0 || spice.is_some() {
            let left = spice.map_or(1.0 - s.damage as f32 / s.durability().max(1) as f32, |u| 1.0 - u / 16.0);
            let w = (left * 13.0).round();
            // hsv(left / 3, 1, 1)：绿 → 黄 → 红
            let (r, g) = ((2.0 - left * 2.0).min(1.0), (left * 2.0).min(1.0));
            cv.fill(x + 2.0, y + 13.0, x + 15.0, y + 15.0, 0xFF00_0000);
            cv.fill(x + 2.0, y + 13.0, x + 2.0 + w, y + 14.0, 0xFF00_0000 | ((r * 255.0) as u32) << 16 | ((g * 255.0) as u32) << 8);
        }
        self.count(cv, s.count, x, y, 0xFFFF_FFFF);
    }

    /// 数量文字：右边缘在 x+17，顶边 y+9，白色带阴影（数量为 1 不画）。
    pub fn count(&mut self, cv: &mut Canvas, n: u8, x: f32, y: f32, color: u32) {
        if n == 1 {
            return;
        }
        let t = n.to_string();
        let w = self.font.width(&t, &mut self.atlas);
        self.font.draw(cv, &mut self.atlas, &t, x + 17.0 - w, y + 9.0, color, true);
    }

    /// 换一张鸡的图。
    pub fn hen(&mut self, w: u32, h: u32, px: Vec<u8>) {
        match self.hen {
            Some((a, b, r)) if (a, b) == (w, h) => self.atlas.update(r, px),
            _ => self.hen = Some((w, h, self.atlas.add_raw(w, h, px))),
        }
    }

    /// 指着蜂箱时准星下面的三行（BeeHiveTargetHudMixin）。
    pub fn hive_care(&mut self, cv: &mut Canvas, [bees, honey, ration]: [u32; 3]) {
        let y = (self.size.1 / 2.0).floor() + 14.0;
        let rows = [("bee_count", bees, WHITE), ("bee_honey", honey, WHITE), ("bee_colony_hunger", ration, hunger_color(ration, 5))];
        for (k, (key, n, c)) in rows.into_iter().enumerate() {
            let s = self.fill(&format!("farm.gui.{key}"), &[&n.to_string()]);
            let w = self.text_width(&s);
            self.text(cv, &s, (self.size.0 / 2.0).floor() - (w / 2.0).floor(), y + k as f32 * 12.0, c, true);
        }
    }

    /// 语言文件里的一句，按顺序填上参数（%s、%1$s）。
    pub fn fill(&self, key: &str, args: &[&str]) -> String {
        let mut s = self.tr(key);
        for (i, a) in args.iter().enumerate() {
            s = s.replace(&format!("%{}$s", i + 1), a);
            s = s.replacen("%s", a, 1);
        }
        s
    }

    /// 带参数的一行提示；@ 开头的参数也是语言文件里的键。
    pub fn note(&mut self, key: &str, args: &[String]) {
        let args: Vec<String> = args.iter().map(|a| a.strip_prefix('@').map_or_else(|| a.clone(), |k| self.tr(k))).collect();
        let args: Vec<&str> = args.iter().map(|a| a.as_str()).collect();
        let s = self.fill(key, &args);
        let ticks = 60 + s.chars().count() as i32 * 2;
        self.message = (s, ticks);
    }

    /// 排一条头一次的提示。字多的多留一会。
    pub fn tip(&mut self, key: &str) {
        let s = self.tr(key);
        let ticks = 80 + s.chars().count() as i32 * 3;
        self.tips.push_back((s, ticks));
    }

    pub fn forget_tips(&mut self) {
        self.tips.clear();
    }

    /// 原版按钮，文字居中。返回鼠标在不在上面。
    pub fn button(&mut self, cv: &mut Canvas, label: &str, [x, y, w, h]: [f32; 4]) -> bool {
        let over = self.mouse.0 >= x && self.mouse.1 >= y && self.mouse.0 < x + w && self.mouse.1 < y + h;
        if let Some(r) = self.sprite(if over { "widget/button_highlighted" } else { "widget/button" }) {
            cv.nine_slice(r, x, y, w, h, [3.0; 4], 0xFFFF_FFFF, false);
        }
        let tw = self.text_width(label);
        self.text(cv, label, x + ((w - tw) / 2.0).floor(), y + ((h - 8.0) / 2.0).floor(), 0xFFFF_FFFF, true);
        over
    }

    pub fn text(&mut self, cv: &mut Canvas, s: &str, x: f32, y: f32, color: u32, shadow: bool) {
        self.font.draw(cv, &mut self.atlas, s, x, y, color, shadow);
    }

    pub fn text_width(&mut self, s: &str) -> f32 {
        self.font.width(s, &mut self.atlas)
    }

    /// 快捷栏 HUD（Hud.extractHotbarAndDecorations + 物品名）。
    pub fn hud(&mut self, cv: &mut Canvas, inv: &Inventory, creative: bool, spectator: bool, pt: f32) {
        self.hud_message(cv, pt);
        if spectator {
            return;
        }
        self.hud_hotbar(cv, inv, pt);
        self.hud_item_name(cv, inv, creative);
    }

    /// 快捷栏上方的提示和消息。
    pub(super) fn hud_message(&mut self, cv: &mut Canvas, pt: f32) {
        if let Some((s, left)) = self.tips.front().cloned() {
            let a = ((left as f32 - pt) * 255.0 / 20.0).clamp(0.0, 255.0) as u32;
            let lines = self.wrap(&s, (self.size.0 - 40.0).min(320.0));
            let y0 = self.size.1 - 86.0 - lines.len() as f32 * 10.0;
            for (k, l) in lines.iter().enumerate().filter(|_| a > 8) {
                let w = self.text_width(l);
                self.text(cv, l, ((self.size.0 - w) / 2.0).floor(), y0 + k as f32 * 10.0, a << 24 | 0xFF_AA00, true);
            }
        }
        if self.message.1 > 0 {
            let a = ((self.message.1 as f32 - pt) * 255.0 / 20.0).clamp(0.0, 255.0) as u32;
            let s = self.message.0.clone();
            let w = self.text_width(&s);
            if a > 8 {
                self.text(cv, &s, ((self.size.0 - w) / 2.0).floor(), self.size.1 - 72.0, a << 24 | 0xFF_FFFF, true);
            }
        }
    }

    /// 快捷栏和副手格。
    pub(super) fn hud_hotbar(&mut self, cv: &mut Canvas, inv: &Inventory, pt: f32) {
        let cx = (self.size.0 / 2.0).floor();
        let h = self.size.1;
        if let Some(r) = self.sprite("hud/hotbar") {
            cv.blit(r, cx - 91.0, h - 22.0, 182.0, 22.0);
        }
        if let Some(r) = self.sprite("hud/hotbar_selection") {
            cv.blit(r, cx - 92.0 + inv.selected as f32 * 20.0, h - 23.0, 24.0, 23.0);
        }
        if let Some(off) = inv.offhand {
            if let Some(r) = self.sprite("hud/hotbar_offhand_left") {
                cv.blit(r, cx - 120.0, h - 23.0, 29.0, 24.0);
            }
            self.item(cv, off, cx - 117.0, h - 19.0, 0.0);
        }
        for i in 0..9 {
            if let Some(s) = inv.items[i] {
                let pop = inv.pop[i] as f32 - pt;
                self.item(cv, s, cx - 88.0 + 20.0 * i as f32, h - 19.0, pop);
            }
        }
    }

    /// 选中物品名：40 刻，最后 10 刻淡出；生存在 h−59，创造下移 14。
    pub(super) fn hud_item_name(&mut self, cv: &mut Canvas, inv: &Inventory, creative: bool) {
        let h = self.size.1;
        if self.tool_timer > 0
            && let Some(s) = inv.selected_stack()
        {
            let name = self.stack_name(&s);
            let alpha = ((self.tool_timer * 256 / 10) as u32).min(255);
            if alpha > 0 {
                let w = self.text_width(&name);
                let x = ((self.size.0 - w) / 2.0).floor();
                let y = h - 59.0 + if creative { 14.0 } else { 0.0 };
                self.font.draw_as(cv, &mut self.atlas, &name, x, y, (alpha << 24) | 0xFF_FFFF, true, s.title != 0);
            }
        }
    }

    /// 屏幕大小变了。
    pub fn resize(&mut self, w: u32, h: u32) {
        self.scale = canvas::gui_scale(self.max_scale, w, h);
        self.size = ((w as f32 / self.scale as f32).ceil(), (h as f32 / self.scale as f32).ceil());
    }
}

/// 正在吃的串咬到第几口：物品编号 << 4 | 咬了几口（0 = 没在吃）。
pub static BITE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// 正在拉的面团画哪一张（0 = 没在拉）。
pub static PULL: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// 看 tag 换模型的物品：蘸了油的厨房铲（KitchenShovelItem has_oil）、记了菜的菜谱（RecipeItem has_recipe）。
/// Level.packs 的镜像（只增不改）：提示框看袋子里装了啥、调料瓶按装的调料换模型和颜色用。
/// 游戏时间（刻），给没有 Gui 的地方看热食凉没凉。
pub static NOW: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub static PACKS: std::sync::RwLock<Vec<Vec<crate::inventory::Slot>>> = std::sync::RwLock::new(Vec::new());

/// 精妙背包的外观，和 [`PACKS`] 一起更新。只有画面一侧用，世界里的是 `Level::pack_looks`。
static PACK_LOOKS: std::sync::RwLock<Vec<sim::backpack::Look>> = std::sync::RwLock::new(Vec::new());

pub fn show_looks(looks: &[sim::backpack::Look]) {
    if *PACK_LOOKS.read().unwrap() != looks {
        *PACK_LOOKS.write().unwrap() = looks.to_vec();
    }
}

/// 背包物品画成什么样。
pub fn pack_look(tag: u32) -> sim::backpack::Look {
    sim::backpack::look(&PACK_LOOKS.read().unwrap(), tag)
}

/// 物品的烧烤数据（串、调料瓶、热菜）。
pub fn kg_rec(tag: u32) -> sim::food::kg::Rec {
    if tag == 0 {
        return Default::default();
    }
    sim::food::kg::rec_of(&PACKS.read().unwrap(), tag)
}

pub fn oily(s: Stack) -> Option<usize> {
    match s.name() {
        "kitchen_shovel" if s.tag & 1 != 0 => world::food::model_alt("kitchen_shovel_has_oil"),
        "recipe_item" if s.tag != 0 => world::food::model_alt("recipe_item_has_recipe"),
        // 通用机械：编过的合成公式
        "crafting_formula" if s.tag != 0 => world::tech::model_alt("mek/item/crafting_formula_encoded"),
        // 森罗烧烤调料瓶：装了几样（seasoning_fill）、还剩几次 × 哪种瓶子（seasoning_remaining、seasoning_variant）
        "empty_seasoning_bottle" | "pending_seasoning" => match kg_rec(s.tag).season.len().min(8) {
            0 => None,
            k => world::food::model_alt(&format!("seasoning_states/pending_{k}")),
        },
        "special_seasoning" => {
            let r = kg_rec(s.tag);
            match ((16 - r.uses.min(16) as usize + 1) / 2).min(8) {
                0 => world::food::model_alt("seasoning_special_states/remaining_0"),
                k => world::food::model_alt(&format!("seasoning_special_states/remaining_{k}_variant_{}", r.look.min(7))),
            }
        }
        // CC 口袋电脑：开着 / 光标在闪（computercraft:state）
        "system_pocket_computer" => match crate::home::cc::pocket_look(&s) {
            1 => world::tech::model_alt("cc/item/pocket_computer_advanced_on"),
            2 => world::tech::model_alt("cc/item/pocket_computer_advanced_blinking"),
            _ => None,
        },
        "transmutation_lunch_bag" if s.tag != 0 => world::food::model_alt("transmutation_lunch_bag_has_items"),
        // 森罗烧烤：正在吃的串换成咬过的样子
        _ if BITE.load(std::sync::atomic::Ordering::Relaxed) >> 4 == s.id as u32 && BITE.load(std::sync::atomic::Ordering::Relaxed) & 15 > 0 => {
            crate::grilling::bite_model(s.name(), (BITE.load(std::sync::atomic::Ordering::Relaxed) & 15) as usize)
        }
        // 正在拉的面团（RawDoughItem pull：0.1 / 1 / 2 / 3 → 1..4）
        "raw_dough" => match PULL.load(std::sync::atomic::Ordering::Relaxed) {
            0 => None,
            k => world::food::model_alt(&format!("raw_dough_{k}")),
        },
        _ => None,
    }
}
