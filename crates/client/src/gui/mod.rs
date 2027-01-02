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
pub mod look;
pub mod menu;
pub mod modes;
pub mod modgfx;
pub mod modscreen;
pub mod modui;
pub mod overlay;
pub mod preview;
mod item_preview;
pub mod raster;
pub mod recipe_book;
pub mod screen;
pub mod sidebar;
pub mod sign;
pub mod titles;
pub mod effects;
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

/// 耐久条（`GuiGraphics.itemBar`、`Item.isBarVisible`）：有耐久、掉过耐久的才画。
fn item_bar(cv: &mut Canvas, s: &Stack, x: f32, y: f32) {
    if !s.damaged() {
        return;
    }
    let left = 1.0 - s.damage as f32 / s.durability() as f32;
    let w = (left * 13.0).round();
    // hsv(left / 3, 1, 1)：绿 → 黄 → 红
    let (r, g) = ((2.0 - left * 2.0).min(1.0), (left * 2.0).min(1.0));
    cv.fill(x + 2.0, y + 13.0, x + 15.0, y + 15.0, 0xFF00_0000);
    cv.fill(x + 2.0, y + 13.0, x + 2.0 + w, y + 14.0, 0xFF00_0000 | ((r * 255.0) as u32) << 16 | ((g * 255.0) as u32) << 8);
}

#[cfg(test)]
mod item_bar_tests {
    use super::*;

    fn worn(name: &str, damage: u16) -> Stack {
        Stack { damage, ..Stack::named(name, 1).unwrap_or_else(|| panic!("没有物品 {name}")) }
    }

    fn drawn(s: &Stack) -> usize {
        let mut cv = Canvas::new(1.0, Rect::default());
        item_bar(&mut cv, s, 0.0, 0.0);
        cv.verts.len()
    }

    /// 没有耐久的物品带着 `damage`（酒的等级就记在那里）：不画条，提示里也没有耐久那一行。
    #[test]
    fn only_items_with_durability() {
        assert_eq!((worn("stone", 6).durability(), worn("iron_pickaxe", 0).durability()), (0, 250), "前提：一个没有耐久，一个有");
        assert_eq!(drawn(&worn("stone", 6)), 0);
        assert_eq!(drawn(&worn("iron_pickaxe", 0)), 0, "没掉过耐久");
        assert!(drawn(&worn("iron_pickaxe", 6)) > 0);
        let gui = Gui::new(None, None, "zh_cn");
        let lines = |s: Stack| screen::stack_lines(&gui, &s).len();
        assert_eq!(lines(worn("stone", 6)), lines(worn("stone", 0)));
        assert_eq!(lines(worn("iron_pickaxe", 6)), lines(worn("iron_pickaxe", 0)) + 1);
    }
}

/// NeoForge 自己的那几句话里引擎会说的：进不去服务器的原因（`crates/protocol` 用它的键）。
/// 摘自 NeoForge 26.3（commit 4dfee609）src/main/resources/assets/neoforge/lang/，由 `tools/模组接口/neoforge_lang.py` 导出。
fn neoforge_words(code: &str) -> HashMap<String, String> {
    type All = HashMap<String, HashMap<String, String>>;
    let mut all: All = serde_json::from_str(include_str!("../../data/neoforge_lang.json")).expect("neoforge_lang.json 坏了");
    all.remove(code).unwrap_or_default()
}

#[cfg(test)]
mod neoforge_words_tests {
    use super::*;

    /// `crates/protocol` 里用到的键每一个都有话说：选的语言有就用它，没有这种语言的用英文。`KEYS` 是照那边抄的，那边加了新的
    /// 这里和 `neoforge_lang.py` 都要加。
    #[test]
    fn every_refusal_has_words() {
        const KEYS: [&str; 12] = [
            "feature_flags.entry_mismatch",
            "registries.sync.missing",
            "registries.sync.server-with-unknown-keys",
            "registries.sync.failed",
            "negotiation.failure.mod",
            "negotiation.failure.missing.client.server",
            "negotiation.failure.missing.server.client",
            "negotiation.failure.flow.client.missing",
            "negotiation.failure.flow.server.missing",
            "negotiation.failure.flow.client.mismatch",
            "negotiation.failure.flow.server.mismatch",
            "negotiation.failure.version.mismatch",
        ];
        for code in ["en_us", "zh_cn", "lol_us"] {
            let g = Gui::new(None, None, code);
            for k in KEYS {
                let key = format!("neoforge.network.{k}");
                assert_ne!(g.tr(&key), key, "{code}");
            }
        }
        let say = |code: &str| {
            use protocol::Component;
            let g = Gui::new(None, None, code);
            let inner = Component::translatable("neoforge.network.negotiation.failure.missing.client.server");
            let of = |c: Component| crate::multiplayer::text(&c, &|k| g.tr(k));
            [
                of(Component::translatable_with("neoforge.network.registries.sync.server-with-unknown-keys", [Component::literal("a:b, a:c")])),
                of(Component::translatable_with("neoforge.network.negotiation.failure.mod", [Component::literal("Waddles"), inner])),
            ]
        };
        let en = ["The server sent registries with unknown keys: a:b, a:c", "Channel of mod \"Waddles\" failed to connect: This channel is missing on the server side, but required on the client!"];
        assert_eq!(say("en_us"), en);
        assert_eq!(say("lol_us"), en);
        assert_eq!(say("zh_cn"), ["服务器发送含有未知键的注册表：a:b, a:c", "模组的网络通道 \"Waddles\" 连接失败：服务端缺少此客户端需要的网络通道！"]);
    }
}

pub struct Gui {
    pub atlas: Atlas,
    /// 物品和盔甲的光效图，物品栏里的人物预览也用同一份。
    glint: [Vec<u8>; 2],
    pub font: font::Font,
    pub icons: icons::Icons,
    pub(crate) jar: Option<assets::Jar>,
    index: Option<assets::AssetIndex>,
    sprites: HashMap<String, Option<Rect>>,
    /// 服务器图标，按内容的哈希。不放进 `sprites`：那些换资源包时要重读。
    server_icons: HashMap<u64, Option<Rect>>,
    /// 选择界面里各个资源包的图标。
    pack_icons: HashMap<String, Rect>,
    lang: Arc<HashMap<String, String>>,
    /// Hud.toolHighlightTimer 和上一刻手上的物品。
    tool_timer: i32,
    last_tool: Option<(BlockId, sim::item::Name)>,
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
    /// F3 里各项开没开。
    pub f3: crate::f3::Entries,
    /// 正在写的告示牌。
    pub sign: Option<sign::SignEdit>,
    pub chat: chat::Chat,
    pub screen: Option<screen::Screen>,
    /// 家具、手册这些老模组的界面。
    pub page: Option<crate::page::Page>,
    /// 服务端登记了的附魔，每帧从副本拿（提示框、创造模式的附魔书用）。
    pub enchantments: Arc<sim::enchantment::Enchantments>,
    /// 玩家的物品冷却，和这一刻走了多少，每帧抄一份。
    pub cooldowns: (sim::cooldown::ItemCooldowns, f32),
    /// Shift 按着（说明文字用）。
    pub shift: bool,
    pub ctrl: bool,
    /// 玩家的基础攻击速度（武器的提示框用）。
    pub attack_speed: f64,
    /// 鼠标位置（GUI 像素）。
    pub mouse: (f32, f32),
    /// 部分刻（模组自己画的界面要）。
    pub partial: f32,
    pub scale: u32,
    /// 界面尺寸选项（0 = 自动）。
    pub max_scale: u32,
    /// 设置里管字和抬头显示的几项。
    pub look: look::HudLook,
    /// 反胃有多强，0–1，每帧填。
    pub nausea: f32,
    pub size: (f32, f32),
    /// 玩的是谁，启动器传来的；没传是离线身份。
    pub user: account::User,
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
    /// 模组画的地图物品放在图集哪。
    pub maps: crate::things::Maps,
    /// 收到过的地图里锁住的，开着界面时每帧更新（提示框用）。
    pub locked_maps: std::collections::HashSet<u32>,
    /// 模组画的立体预览（[`item_preview`]）：控件的名字 → 边长、在图集里的位置。
    pub previews: std::collections::HashMap<String, (u32, atlas::Rect)>,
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
            glint: Default::default(),
            font,
            icons: icons::Icons::default(),
            jar,
            index: index.cloned(),
            sprites: HashMap::new(),
            server_icons: HashMap::new(),
            pack_icons: HashMap::new(),
            lang: Default::default(),
            max_scale: 0,
            look: Default::default(),
            nausea: 0.0,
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
            f3: crate::f3::Entries::load(None),
            sign: None,
            chat: Default::default(),
            page: None,
            enchantments: Default::default(),
            cooldowns: Default::default(),
            shift: false,
            ctrl: false,
            attack_speed: 4.0,
            screen: None,
            mouse: (0.0, 0.0),
            partial: 0.0,
            scale: 1,
            size: (0.0, 0.0),
            user: crate::user::LaunchUser::default().start(),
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
            maps: Default::default(),
            locked_maps: Default::default(),
            previews: Default::default(),
        };
        for (i, name) in ["misc/enchanted_glint_item", "misc/enchanted_glint_armor"].into_iter().enumerate() {
            let mut pixels = vec![0; 128 * 128 * 4];
            if let Some(t) = g.texture_pixels(name).filter(|t| t.width > 0 && t.height > 0) {
                for (n, dst) in pixels.chunks_exact_mut(4).enumerate() {
                    let x = n % 128 * t.width as usize / 128;
                    let y = n / 128 * t.height as usize / 128;
                    let p = (y * t.width as usize + x) * 4;
                    dst.copy_from_slice(&t.pixels[p..p + 4]);
                }
            } else if g.jar.is_some() {
                world::log::warn(format!("读不到附魔光效贴图 {name}，只画底图"));
            }
            let r = g.atlas.add_raw(128, 128, pixels.clone());
            debug_assert_eq!((r.x, r.y), (2 + 129 * i as u32, 0));
            g.glint[i] = pixels;
        }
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
            lang.extend(neoforge_words(c));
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
        for &(name, zh, en) in world::tech::names() {
            let kind = if world::reg().find(name).is_some() || world::reg().item(name).is_some_and(|i| i < world::blocks::ITEM_BASE) { "block" } else { "item" };
            lang.insert(format!("{kind}.minecraft.{name}"), if code.starts_with("zh") { zh } else { en }.into());
        }
        for &(key, zh, en, _) in world::tech::tabs() {
            lang.insert(key.into(), if code.starts_with("zh") { zh } else { en }.into());
        }
        for (file, what) in [("tech_lang.json", "科技模组")] {
            let own: HashMap<String, [String; 2]> = serde_json::from_slice(assets::extra(file).unwrap_or(b"{}")).unwrap_or_else(|_| panic!("{what}的文字坏了"));
            lang.extend(own.into_iter().map(|(k, [zh, en])| (k, if code.starts_with("zh") { zh } else { en })));
        }
        self.lang = Arc::new(lang);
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

    /// 名字的颜色（ARGB）：名字自己写了的照它，没写的看稀有度（`ItemStack.getStyledHoverName`）。
    pub fn name_color(&self, s: &Stack) -> u32 {
        let own = sim::components::name(s, &|k, a| self.words_of(k, a)).and_then(|n| n.1);
        own.map_or_else(|| sim::components::rarity(s).color(), |c| 0xFF00_0000 | c)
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

    /// 测试里没有原版 jar 时，给一张纯白的贴图。
    #[cfg(test)]
    pub(crate) fn stub_tex(&mut self, name: &str, w: u32, h: u32) {
        let r = self.atlas.add_raw(w, h, vec![255; (w * h * 4) as usize]);
        self.sprites.insert(name.into(), Some(r));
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
        let img = self.index.as_ref().and_then(|i| i.texture(name));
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
            Some(_) if id != self.last_tool => self.tool_timer = (40.0 * self.look.display_time) as i32,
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
        self.item_icon(cv, &s, x, y, pop);
        let hooks = self.mod_hooks.clone().unwrap_or_else(crate::hooks::shared);
        for f in modapi::client::item_decoration::ItemDecorations::of(&hooks, s.id) {
            f(&mut modgfx::ModGfx::new(self, cv), &s, x as i32, y as i32);
        }
        item_bar(cv, &s, x, y);
        self.item_cooldown(cv, &s, x, y);
        self.count(cv, s.count, x, y, 0xFFFF_FFFF);
    }

    /// 只画图标，跨格拖动时余量另画。
    fn item_icon(&mut self, cv: &mut Canvas, s: &Stack, x: f32, y: f32, pop: f32) {
        // 界面里画的东西，主人是自己
        let r = held_by(own_using(&s), || if s.broken() {
            self.icons.item_as(s.id, 1 + world::visual::BROKEN_ELYTRA as u32, self.scale, &mut self.atlas)
        } else if s.name() == "coresample" {
            self.icons.tagged(s.id, s.tag, self.scale, &mut self.atlas)
        } else if let Some(a) = oily(s.clone()) {
            self.icons.item_as(s.id, 1 + a as u32, self.scale, &mut self.atlas)
        } else if let Some(m) = crate::blockitem::special_of(&s) {
            self.icons.special(&s, &m, self.scale, &mut self.atlas)
        } else if let Some(look) = crate::blockitem::look_of(&s, false) {
            self.icons.modded(&s, &look, self.scale, &mut self.atlas)
        } else {
            self.icons.item(s.id, self.scale, &mut self.atlas)
        });
        let first = cv.verts.len();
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
        // 裁剪以后再算局部坐标，只标记图标，不动装饰、耐久条和数量。
        if r.w > 0 && r.h > 0 && s.has_foil() {
            // 指南针和钟按模型正面投影，GUI 的姿势缩放 0.5，乘 8/128 后正好也是 1/8。
            let shift = if crate::blockitem::decal(&s) { 1.0 } else { 0.0 };
            for v in &mut cv.verts[first..] {
                v.layer = -2.0;
                v.color[0] = (v.uv[0] - r.x as f32) / r.w as f32;
                v.color[1] = (v.uv[1] - r.y as f32) / r.h as f32 - shift;
            }
        }
    }

    /// 还在冷却的盖一层白，剩多少盖多高，从下往上（`GuiGraphicsExtractor.itemCooldown`）。
    fn item_cooldown(&self, cv: &mut Canvas, s: &Stack, x: f32, y: f32) {
        let left = self.cooldowns.0.percent(s, self.cooldowns.1);
        if left > 0.0 {
            let top = y + (16.0 * (1.0 - left)).floor();
            cv.fill(x, top, x + 16.0, top + (16.0 * left).ceil(), 0x7FFF_FFFF);
        }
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

    /// 语言文件里的一句，填上参数（[`sim::text::fill`]）。
    pub fn fill(&self, key: &str, args: &[&str]) -> String {
        sim::text::fill(self.tr(key), args)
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
    #[allow(dead_code)] // 眼下只有场景测试用：头一次遇到的事的提示随农夫琐事搬走了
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
                let (x, y) = (((self.size.0 - w) / 2.0).floor(), self.size.1 - 72.0);
                self.backdrop(cv, x, y, w, a);
                self.text(cv, &s, x, y, a << 24 | 0xFF_FFFF, true);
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
        if let Some(off) = inv.offhand.clone() {
            // 副手格在主手的另一边
            let (name, x, item) = if self.look.left_handed { ("hud/hotbar_offhand_right", cx + 91.0, cx + 101.0) } else { ("hud/hotbar_offhand_left", cx - 120.0, cx - 117.0) };
            if let Some(r) = self.sprite(name) {
                cv.blit(r, x, h - 23.0, 29.0, 24.0);
            }
            self.item(cv, off, item, h - 19.0, 0.0);
        }
        for i in 0..9 {
            if let Some(s) = inv.items[i].clone() {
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
                let color = (alpha << 24) | (self.name_color(&s) & 0xFF_FFFF);
                self.backdrop(cv, x, y, w, alpha);
                self.font.draw_as(cv, &mut self.atlas, &name, x, y, color, true, !s.title.is_empty());
            }
        }
    }

    /// 屏幕大小变了。
    pub fn resize(&mut self, w: u32, h: u32) {
        self.scale = canvas::gui_scale(self.max_scale, w, h);
        self.size = ((w as f32 / self.scale as f32).ceil(), (h as f32 / self.scale as f32).ceil());
    }
}

/// 自己正按住用的物品：物品编号 << 32 | 用了几刻 + 1（0 = 没在用）。
pub static USING: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

thread_local! {
    /// 正在画的这一叠正被拿着它的用着的话，用了几刻。
    static HOLDER: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

/// 画活物手里、界面格子里的东西：`f` 里面 [`using`] 答它用了几刻（None = 没在用）。
pub fn held_by<T>(ticks: Option<u32>, f: impl FnOnce() -> T) -> T {
    let old = HOLDER.replace(ticks);
    let t = f();
    HOLDER.set(old);
    t
}

/// 正在画的这一叠用了几刻（`IsUsingItem`：得有活物拿着它、用着的就是它）。掉在地上、挂在展示框里的没有主人，
/// 不在 [`held_by`] 里面，都算没在用。
pub fn using() -> Option<u32> {
    HOLDER.get()
}

/// 玩家这只手上的 `s` 用了几刻；`other` 是别的玩家。
pub fn in_hand(p: &sim::player::Player, other: bool, off: bool, s: &Stack) -> Option<u32> {
    // 吃东西不算 holding，只知道是哪种
    if other || p.holding != 0 { (p.holding == off as u8 + 1).then_some(p.held_for) } else { own_using(s) }
}

/// 自己正在用这种物品的话，用了几刻。
fn own_using(s: &Stack) -> Option<u32> {
    let v = USING.load(std::sync::atomic::Ordering::Relaxed);
    (v >> 32 == s.id as u64).then(|| (v as u32).checked_sub(1)).flatten()
}

/// Level.packs 的镜像（只增不改）：提示框看袋子里装了啥用。
pub static PACKS: std::sync::RwLock<Vec<Vec<crate::inventory::Slot>>> = std::sync::RwLock::new(Vec::new());

/// 看 tag 换模型的物品。
pub fn oily(s: Stack) -> Option<usize> {
    match s.name() {
        // 通用机械：编过的合成公式
        "crafting_formula" if s.tag != 0 => world::tech::model_alt("mek/item/crafting_formula_encoded"),
        _ => None,
    }
}
