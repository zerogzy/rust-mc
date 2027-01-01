//! 旗帜：方块实体里的图案、图案物品、复制、在炼药锅里洗、不祥旗帜。
//!
//! 照抄原版 26.3 net/minecraft/world/level/block/entity/BannerBlockEntity.java、BannerPatternLayers.java、
//! world/item/crafting/BannerDuplicateRecipe.java、core/cauldron/CauldronInteractions.java（`bannerInteraction`）、
//! world/entity/raid/Raid.java（`getBannerComponentPatch`）
//! 改动：方块和物品是底层注册的，这里只挂方块实体和行为；自定义名字用引擎方块实体的 `title`。

use modapi::components::{self, Compound, Patch, Tag as Nbt};
use modapi::{
    BlockCtx, BlockEntity, BlockEntityData, BlockEntityType, BlockId, Cmd, GRAY, Hit, HoverText, IVec3, InteractionResult, ItemBehaviour, ItemKey, ItemProps, ItemUse, Rarity, Registrar, Slot, Stack, Tag, reg,
};

/// 组件名。
pub const PATTERNS: &str = "minecraft:banner_patterns";
/// 方块实体类型的完整 id。
pub const TYPE: &str = "minecraft:banner";
/// `BannerBlockEntity.MAX_PATTERNS`：织布机最多叠到、复制认的层数。
pub const MAX_PATTERNS: usize = 6;

/// `DyeColor`，按编号。
pub const COLORS: [&str; 16] = [
    "white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black",
];

/// 原版登记的全部图案（`BannerPatterns`，jar 里 `data/minecraft/banner_pattern/`），贴图和翻译键都用同一个名字。
pub const PATTERNS_IN_JAR: [&str; 43] = [
    "base", "border", "bricks", "circle", "creeper", "cross", "curly_border", "diagonal_left", "diagonal_right", "diagonal_up_left", "diagonal_up_right", "flow", "flower", "globe", "gradient",
    "gradient_up", "guster", "half_horizontal", "half_horizontal_bottom", "half_vertical", "half_vertical_right", "mojang", "piglin", "rhombus", "skull", "small_stripes", "square_bottom_left",
    "square_bottom_right", "square_top_left", "square_top_right", "straight_cross", "stripe_bottom", "stripe_center", "stripe_downleft", "stripe_downright", "stripe_left", "stripe_middle",
    "stripe_right", "stripe_top", "triangle_bottom", "triangle_top", "triangles_bottom", "triangles_top",
];

/// 一层用的图案（`Holder<BannerPattern>`）：登记过的写 id，直接写在物品里的写贴图和翻译键。
#[derive(Clone, Debug, PartialEq)]
pub enum Pattern {
    Id(String),
    Direct { asset_id: String, translation_key: String },
}

/// `BannerPatternLayers.Layer`；颜色是 [`COLORS`] 里第几个。
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub pattern: Pattern,
    pub color: u8,
}

impl Layer {
    pub fn new(pattern: &str, color: &str) -> Option<Self> {
        Some(Self { pattern: Pattern::Id(full(pattern)), color: color_named(color)? })
    }

    fn read(t: &Nbt) -> Option<Self> {
        let c = t.as_compound()?;
        let color = color_named(c.get("color")?.as_str()?)?;
        let pattern = match c.get("pattern")? {
            Nbt::String(s) => Pattern::Id(full(s)),
            t => {
                let word = |k: &str| Some(t.as_compound()?.get(k)?.as_str()?.to_string());
                Pattern::Direct { asset_id: full(&word("asset_id")?), translation_key: word("translation_key")? }
            }
        };
        Some(Self { pattern, color })
    }

    fn write(&self) -> Nbt {
        let pattern = match &self.pattern {
            Pattern::Id(s) => Nbt::String(s.clone()),
            Pattern::Direct { asset_id, translation_key } => {
                Nbt::Compound(Compound::from([("asset_id".into(), Nbt::String(asset_id.clone())), ("translation_key".into(), Nbt::String(translation_key.clone()))]))
            }
        };
        Nbt::Compound(Compound::from([("color".into(), Nbt::String(COLORS[self.color as usize].into())), ("pattern".into(), pattern)]))
    }

    /// 提示框里那一行的翻译键（`Layer.description`）。登记过的图案的键都是 `block.minecraft.banner.<名字>`。
    fn description(&self) -> String {
        let prefix = match &self.pattern {
            Pattern::Id(id) => format!("block.{}", id.replacen(':', ".banner.", 1)),
            Pattern::Direct { translation_key, .. } => translation_key.clone(),
        };
        format!("{prefix}.{}", COLORS[self.color as usize])
    }
}

fn full(id: &str) -> String {
    if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") }
}

pub fn color_named(name: &str) -> Option<u8> {
    COLORS.iter().position(|c| *c == name).map(|i| i as u8)
}

/// 一叠物品上的图案；有一层读不懂的整个当没有（`Codec.listOf`）。
pub fn layers(s: &Stack) -> Vec<Layer> {
    match components::get(s, PATTERNS) {
        Some(Nbt::List(l)) => l.iter().map(Layer::read).collect::<Option<_>>().unwrap_or_default(),
        _ => Vec::new(),
    }
}

pub fn set_layers(s: &mut Stack, layers: &[Layer]) {
    components::apply(s, &Patch::from([(PATTERNS.to_string(), Some(Nbt::List(layers.iter().map(Layer::write).collect())))]));
}

/// 旗帜物品的底色（`BannerItem.getColor`）；不是旗帜是 None。
pub fn base_color(s: &Stack) -> Option<u8> {
    color_named(s.name().strip_suffix("_banner")?)
}

/// 方块实体自己的数据。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Banner {
    pub layers: Vec<Layer>,
    /// 物品上其余改过的组件，写成 SNBT（`BlockEntity.components`）。
    rest: String,
}

impl BlockEntityData for Banner {
    fn load_additional(&mut self, input: &Tag) {
        if let Some(s) = input.get("patterns").and_then(|v| v.as_str()) {
            let mut probe = Stack::new(modapi::AIR, 1);
            probe.set_comps(components::load(s));
            self.layers = layers(&probe);
        }
        if let Some(s) = input.get("components").and_then(|v| v.as_str()) {
            self.rest = s.to_string();
        }
    }

    fn save_additional(&self, output: &mut Tag) {
        if !self.layers.is_empty() {
            let mut probe = Stack::new(modapi::AIR, 1);
            set_layers(&mut probe, &self.layers);
            output.insert("patterns".into(), components::save(probe.comps()).into());
        }
        if !self.rest.is_empty() {
            output.insert("components".into(), self.rest.clone().into());
        }
    }
}

/// `BannerBlockEntity.saveAdditional` 和 `BlockEntity.saveWithFullMetadata` 的 `components`。
fn save_nbt(e: &BlockEntity, out: &mut Compound) {
    let Some(b) = e.extra.get::<Banner>() else { return };
    if !b.layers.is_empty() {
        out.insert("patterns".into(), Nbt::List(b.layers.iter().map(Layer::write).collect()));
    }
    let rest = components::to_nbt(&components::load(&b.rest));
    if !rest.is_empty() {
        out.insert("components".into(), Nbt::Compound(rest));
    }
}

/// `BannerBlockEntity.loadAdditional`：有一层读不懂的整个当没有。
fn load_nbt(e: &mut BlockEntity, c: &Compound) {
    let Some(b) = e.extra.get_mut::<Banner>() else { return };
    b.layers = match c.get("patterns") {
        Some(Nbt::List(l)) => l.iter().map(Layer::read).collect::<Option<_>>().unwrap_or_default(),
        _ => Vec::new(),
    };
    b.rest = c.get("components").and_then(Nbt::as_compound).map_or(String::new(), |c| components::save(&components::from_nbt(c)));
}

/// 旗帜的战利品表里 `copy_components` 抄哪几种（`data/minecraft/loot_table/blocks/white_banner.json`）。
const DROPPED: [&str; 5] = ["minecraft:custom_name", "minecraft:item_name", "minecraft:tooltip_display", PATTERNS, "minecraft:rarity"];

/// 旗帜物品（`BannerItem`）。
struct BannerItem;

impl ItemBehaviour for BannerItem {
    /// `BlockItem.updateCustomBlockEntityTag` 之后的 `BlockEntity.applyComponentsFromItemStack`。
    fn update_custom_block_entity_tag(&self, c: &mut BlockCtx, pos: IVec3, stack: &Stack) {
        let mut rest = stack.clone();
        // 名字由引擎记在方块实体的 `title` 里
        components::apply(&mut rest, &Patch::from([(PATTERNS.to_string(), Some(Nbt::List(Vec::new()))), ("minecraft:custom_name".to_string(), None)]));
        c.edits().entity(pos);
        if let Some(b) = c.data::<Banner>(pos) {
            *b = Banner { layers: layers(stack), rest: components::save(rest.comps()) };
        }
    }

    fn use_on(&self, c: &mut BlockCtx, u: &mut ItemUse, hit: Hit) -> InteractionResult {
        wash(c, u, hit.pos)
    }

    fn append_hover_text(&self, stack: &Stack, t: &mut HoverText) {
        hover_text(stack, t);
    }

    fn craft_special(&self, grid: &[Slot], _: usize) -> Slot {
        let source = duplicate(grid)?;
        grid[source].clone()?.with(1)
    }

    fn remaining_items(&self, grid: &[Slot]) -> Option<Vec<Slot>> {
        let source = duplicate(grid)?;
        let mut left = vec![None; grid.len()];
        left[source] = grid[source].clone().and_then(|s| s.with(1));
        Some(left)
    }
}

/// 画好的地图右键旗帜（`MapItem.useOn`）。
struct MapItem;

impl ItemBehaviour for MapItem {
    fn use_on(&self, c: &mut BlockCtx, u: &mut ItemUse, hit: Hit) -> InteractionResult {
        let state = c.get(hit.pos);
        if !reg().block(state).name.ends_with("_banner") {
            return InteractionResult::Pass;
        }
        let tag = u.stack().map_or(0, |s| s.tag);
        if c.edits().lv.toggle_map_banner(tag, hit.pos, state) { InteractionResult::Success } else { InteractionResult::Fail }
    }
}

/// 提示框里列图案（`BannerPatternLayers.addToTooltip`），旗帜和盾牌一样。
pub fn hover_text(stack: &Stack, t: &mut HoverText) {
    if hidden(stack) {
        return;
    }
    for l in layers(stack).iter().take(6) {
        t.translatable(&l.description(), GRAY);
    }
}

/// `tooltip_display` 里说了不列图案。
fn hidden(s: &Stack) -> bool {
    let Some(Nbt::Compound(c)) = components::get(s, "minecraft:tooltip_display") else { return false };
    let listed = matches!(c.get("hidden_components"), Some(Nbt::List(l)) if l.iter().any(|t| t.as_str() == Some(PATTERNS)));
    listed || matches!(c.get("hide_tooltip"), Some(Nbt::Byte(1)))
}

/// `BannerDuplicateRecipe.matches`：配得上时是有图案的那面在第几格。
fn duplicate(grid: &[Slot]) -> Option<usize> {
    let (mut color, mut source, mut target, mut n) = (None, None, false, 0);
    for (i, s) in grid.iter().enumerate() {
        let Some(s) = s else { continue };
        let own = base_color(s)?;
        n += 1;
        if *color.get_or_insert(own) != own {
            return None;
        }
        match layers(s).len() {
            0 if target => return None,
            0 => target = true,
            1..=MAX_PATTERNS if source.is_none() => source = Some(i),
            _ => return None,
        }
    }
    source.filter(|_| target && n == 2)
}

/// `CauldronInteractions.bannerInteraction`。没有图案的照常放下去（`TRY_WITH_EMPTY_HAND` 以后轮到方块物品自己）。
fn wash(c: &mut BlockCtx, u: &mut ItemUse, pos: IVec3) -> InteractionResult {
    let state = c.get(pos);
    if u.sneaking() || reg().block(state).name != "water_cauldron" {
        return InteractionResult::Pass;
    }
    let Some(held) = u.stack() else { return InteractionResult::Pass };
    let mut left = layers(&held);
    if left.pop().is_none() {
        return InteractionResult::Pass;
    }
    let mut clean = Stack { count: 1, ..held };
    set_layers(&mut clean, &left);
    u.consume(1);
    if u.stack().is_none() {
        u.set_stack(Some(clean));
    } else {
        u.cmd(Cmd::Give(clean));
    }
    lower_fill_level(c, pos, state);
    InteractionResult::Success
}

/// `LayeredCauldronBlock.lowerFillLevel`
fn lower_fill_level(c: &mut BlockCtx, pos: IVec3, state: BlockId) {
    let level: u8 = reg().get(state, "level").and_then(|v| v.parse().ok()).unwrap_or(1);
    let next = if level > 1 { reg().with(state, "level", &(level - 1).to_string()) } else { reg().default_of("cauldron").unwrap_or(state) };
    c.set(pos, next);
}

/// `AbstractBannerBlock.getCloneItemStack`（`BannerBlockEntity.getItem`）。
fn clone_item(state: BlockId, entity: Option<&BlockEntity>) -> Slot {
    let mut s = Stack::new(reg().item_id(state)?, 1);
    let Some(e) = entity else { return Some(s) };
    if let Some(b) = e.extra.get::<Banner>() {
        s.set_comps(components::load(&b.rest));
        set_layers(&mut s, &b.layers);
    }
    s.set_title(e.title.clone());
    Some(s)
}

/// 袭击队长头上的旗（`Raid.getOminousBannerInstance`）。
pub fn ominous_banner() -> Slot {
    const LAYERS: [(&str, &str); 8] = [
        ("rhombus", "cyan"),
        ("stripe_bottom", "light_gray"),
        ("stripe_center", "gray"),
        ("border", "light_gray"),
        ("stripe_middle", "black"),
        ("half_horizontal", "light_gray"),
        ("circle", "light_gray"),
        ("border", "black"),
    ];
    let mut s = Stack::named("white_banner", 1)?;
    set_layers(&mut s, &LAYERS.iter().filter_map(|(p, c)| Layer::new(p, c)).collect::<Vec<_>>());
    let text = |k: &str, v: &str| Nbt::Compound(Compound::from([(k.to_string(), Nbt::String(v.to_string()))]));
    let more = [
        ("minecraft:tooltip_display", Nbt::Compound(Compound::from([("hidden_components".to_string(), Nbt::List(vec![Nbt::String(PATTERNS.into())]))]))),
        ("minecraft:item_name", text("translate", "block.minecraft.ominous_banner")),
        ("minecraft:rarity", Nbt::String("uncommon".into())),
    ];
    components::apply(&mut s, &more.map(|(k, v)| (k.to_string(), Some(v))).into());
    Some(s)
}

/// 图案物品（`Items.java`）：名字前半、稀有度。次序照 `CreativeModeTabs` 的原材料页。
pub const PATTERN_ITEMS: [(&str, Rarity); 10] = [
    ("field_masoned", Rarity::Common),
    ("bordure_indented", Rarity::Common),
    ("flower", Rarity::Common),
    ("creeper", Rarity::Uncommon),
    ("skull", Rarity::Rare),
    ("mojang", Rarity::Rare),
    ("globe", Rarity::Common),
    ("piglin", Rarity::Uncommon),
    ("flow", Rarity::Rare),
    ("guster", Rarity::Rare),
];

/// 返回 16 种旗帜物品，按 [`COLORS`] 的次序。`maps` 是已填地图以外的地图，也能右键旗帜。
pub fn register(r: &mut Registrar, maps: &[ItemKey]) -> Vec<ItemKey> {
    let mut blocks = Vec::new();
    let mut items = Vec::new();
    for c in COLORS {
        blocks.push(r.existing_block(&format!("minecraft:{c}_banner")));
        blocks.push(r.existing_block(&format!("minecraft:{c}_wall_banner")));
        let item = r.existing_item(&format!("minecraft:{c}_banner"));
        r.behave(item, BannerItem);
        items.push(item);
    }
    // 原版没有格子；引擎最少 9 格，不当容器就谁也碰不到（design.md D1）
    r.block_entity("banner", BlockEntityType::new(blocks, 9, "block.minecraft.banner").not_container().data::<Banner>().synced_data().copies_name().clone_item(clone_item).drops_components(&DROPPED).nbt(save_nbt, load_nbt).renders_block());
    let map = r.existing_item("minecraft:filled_map");
    for &map in [map].iter().chain(maps) {
        r.behave(map, MapItem);
    }
    for (name, rarity) in PATTERN_ITEMS {
        let item = r.item(&format!("{name}_banner_pattern"), ItemProps::of().stacks_to(1).rarity(rarity));
        r.vanilla_tab_accept("ingredients", item);
    }
    items
}
