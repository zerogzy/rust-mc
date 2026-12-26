//! 配方、配方书、进度、统计和重载以后的标签。

use net::Bytes;
use world::id::Identifier;

use super::AddGamePacket;
use super::GamePacket;
use super::testing::{Sample, c2s, s2c};
use super::types::*;
use crate::codec::{StreamCodec, of};
use crate::component::Component;
use crate::info::{PacketChannel, PacketSpec, ProtocolInfoBuilder};
use crate::packets::{UpdateTags, update_tags};

const WORLD: PacketSpec = PacketSpec::on(PacketChannel::World);
const ACTION: PacketSpec = PacketSpec::on(PacketChannel::PlayerAction);

/// 一个包最多带多少个配方、进度、统计。
const MAX_ENTRIES: usize = 65536;

/// 照 `SelectableRecipe.SingleInputEntry`：切石机的一个配方。
#[derive(Clone, Debug, PartialEq)]
pub struct StonecutterRecipe {
    /// 能放进去的物品的编号。
    pub input: Vec<u32>,
    /// 选项上画什么（`SlotDisplay`），协议层不看内容。
    pub option_display: Bytes,
}

fn stonecutter_recipe() -> impl StreamCodec<Value = StonecutterRecipe> {
    let input = || list_max(VAR_U32, MAX_ENTRIES);
    of(
        move |o, v: &StonecutterRecipe| {
            input().encode(o, &v.input)?;
            DATA.encode(o, &v.option_display)
        },
        move |i| Ok(StonecutterRecipe { input: input().decode(i)?, option_display: DATA.decode(i)? }),
    )
}

/// 一对，挨着编码。
fn pair<A: StreamCodec, B: StreamCodec>(a: A, b: B) -> impl StreamCodec<Value = (A::Value, B::Value)>
where
    A::Value: 'static,
    B::Value: 'static,
{
    let c = std::sync::Arc::new((a, b));
    let d = c.clone();
    of(
        move |o, v: &(A::Value, B::Value)| {
            c.0.encode(o, &v.0)?;
            c.1.encode(o, &v.1)
        },
        move |i| Ok((d.0.decode(i)?, d.1.decode(i)?)),
    )
}

game_packet! {
    /// 客户端判断"这一格能不能放"和切石机要用的配方。
    "minecraft:update_recipes" ClientboundUpdateRecipes {
        /// `RecipePropertySet`：名字和里面的物品编号，比如 `minecraft:furnace_input`。
        item_sets: Vec<(Identifier, Vec<u32>)> = list_max(pair(IDENTIFIER, list_max(VAR_U32, MAX_ENTRIES)), MAX_ENTRIES),
        stonecutter_recipes: Vec<StonecutterRecipe> = list_max(stonecutter_recipe(), MAX_ENTRIES),
    }
    size(p) {
        let sets: usize = p.item_sets.iter().map(|s| 32 + s.1.len() * 3).sum();
        let recipes: usize = p.stonecutter_recipes.iter().map(|r| 8 + r.input.len() * 3 + r.option_display.len()).sum();
        64 + sets + recipes
    }
}

wire_struct! {
    /// 照 `RecipeDisplayEntry` 加 `ClientboundRecipeBookAddPacket.Entry` 的标志。
    RecipeBookEntry / recipe_book_entry {
        /// `RecipeDisplayId`，之后都用这个编号说是哪个配方。
        id: i32 = VAR_INT,
        /// `RecipeDisplay`，协议层不看内容。
        display: Bytes = DATA,
        /// 同一组的在配方书里叠成一格。
        group: Option<i32> = optional(VAR_INT),
        /// `recipe_book_category` 注册表里的编号。
        category: u32 = VAR_U32,
        /// 要哪些材料（`List<Ingredient>`），协议层不看内容；空着是不能自动摆。
        crafting_requirements: Option<Bytes> = optional(DATA),
        /// [`RecipeBookEntry::NOTIFICATION`]、[`RecipeBookEntry::HIGHLIGHT`]。
        flags: u8 = flags(3),
    }
}

impl RecipeBookEntry {
    /// 弹出"解锁了新配方"。
    pub const NOTIFICATION: u8 = 1;
    /// 在配方书里跳一下。
    pub const HIGHLIGHT: u8 = 2;
}

game_packet! {
    "minecraft:recipe_book_add" ClientboundRecipeBookAdd {
        entries: Vec<RecipeBookEntry> = list_max(recipe_book_entry(), MAX_ENTRIES),
        /// 先清空再加。
        replace: bool = BOOL,
    }
    size(p) {
        64 + p.entries.iter().map(|e| 24 + e.display.len() + e.crafting_requirements.as_ref().map_or(0, |r| r.len())).sum::<usize>()
    }
}

game_packet! {
    "minecraft:recipe_book_remove" ClientboundRecipeBookRemove {
        recipes: Vec<i32> = list_max(VAR_INT, MAX_ENTRIES),
    }
    size(p) { 64 + p.recipes.len() * 3 }
}

wire_struct! {
    /// 照 `RecipeBookSettings.TypeSettings`。
    RecipeBookTypeSettings / type_settings {
        open: bool = BOOL,
        filtering: bool = BOOL,
    }
}

game_packet! {
    /// 四种配方书各自开没开、是不是只看能做的。
    "minecraft:recipe_book_settings" ClientboundRecipeBookSettings {
        crafting: RecipeBookTypeSettings = type_settings(),
        furnace: RecipeBookTypeSettings = type_settings(),
        blast_furnace: RecipeBookTypeSettings = type_settings(),
        smoker: RecipeBookTypeSettings = type_settings(),
    }
}

game_packet! {
    /// 材料不够时在格子里画个虚影。
    "minecraft:place_ghost_recipe" ClientboundPlaceGhostRecipe {
        container_id: i32 = VAR_INT,
        /// `RecipeDisplay`，协议层不看内容。
        recipe_display: Bytes = DATA,
    }
}

wire_enum! {
    /// 照 `RecipeBookType`。
    RecipeBookType / RecipeBookTypeCodec { Crafting, Furnace, BlastFurnace, Smoker }
}

game_packet! {
    "minecraft:recipe_book_change_settings" ServerboundRecipeBookChangeSettings {
        book_type: RecipeBookType = RecipeBookTypeCodec,
        is_open: bool = BOOL,
        is_filtering: bool = BOOL,
    }
}

game_packet! {
    /// 看过这个新配方了，不用再跳。
    "minecraft:recipe_book_seen_recipe" ServerboundRecipeBookSeenRecipe {
        recipe: i32 = VAR_INT,
    }
}

wire_enum! {
    /// 照 `AdvancementType`。
    AdvancementType / AdvancementTypeCodec { Task, Challenge, Goal }
}

wire_struct! {
    /// 照 `DisplayInfo`。原版把三个布尔合成一个 `int`，背景在有那一位时才写。
    AdvancementDisplay / advancement_display {
        title: Component = COMPONENT,
        description: Component = COMPONENT,
        icon: ItemStack = ITEM_STACK,
        ty: AdvancementType = AdvancementTypeCodec,
        /// 一页的背景贴图，只有根进度有。
        background: Option<Identifier> = optional(IDENTIFIER),
        show_toast: bool = BOOL,
        hidden: bool = BOOL,
    }
}

wire_struct! {
    /// 照 `ClientboundUpdateAdvancementsPacket.PositionedAdvancement` 加 `Advancement` 里发给客户端的几项。
    PositionedAdvancement / positioned_advancement {
        id: Identifier = IDENTIFIER,
        parent: Option<Identifier> = optional(IDENTIFIER),
        display: Option<AdvancementDisplay> = optional(advancement_display()),
        /// 每一组里做到一个就算这组完成，全部组完成才算达成。
        requirements: Vec<Vec<String>> = list_max(list_max(STRING_UTF8, MAX_ENTRIES), MAX_ENTRIES),
        x: f32 = FLOAT,
        y: f32 = FLOAT,
    }
}

/// 一个进度的每个条件是什么时候达成的（毫秒，1970 年起），没达成是 `None`。照 `AdvancementProgress`。
pub type AdvancementProgress = Vec<(String, Option<i64>)>;

game_packet! {
    "minecraft:update_advancements" ClientboundUpdateAdvancements {
        /// 先清空再加。
        should_reset: bool = BOOL,
        added: Vec<PositionedAdvancement> = list_max(positioned_advancement(), MAX_ENTRIES),
        removed: Vec<Identifier> = list_max(IDENTIFIER, MAX_ENTRIES),
        progress: Vec<(Identifier, AdvancementProgress)> =
            list_max(pair(IDENTIFIER, list_max(pair(STRING_UTF8, optional(LONG)), MAX_ENTRIES)), MAX_ENTRIES),
        /// 达成时要不要弹提示。
        show_advancements: bool = BOOL,
    }
    size(p) { 64 + p.added.len() * 192 + p.removed.len() * 32 + p.progress.iter().map(|x| 32 + x.1.len() * 32).sum::<usize>() }
}

game_packet! {
    "minecraft:select_advancements_tab" ClientboundSelectAdvancementsTab {
        tab: Option<Identifier> = optional(IDENTIFIER),
    }
}

/// 照 `ServerboundSeenAdvancementsPacket`：打开了哪一页，或者关掉了界面。
#[derive(Clone, Debug, PartialEq)]
pub enum ServerboundSeenAdvancements {
    OpenedTab(Identifier),
    ClosedScreen,
}

impl GamePacket for ServerboundSeenAdvancements {
    const ID: &'static str = "minecraft:seen_advancements";

    fn codec() -> impl StreamCodec<Value = Self> {
        of(
            |o, v: &Self| match v {
                Self::OpenedTab(tab) => {
                    o.write_var_int(0);
                    o.write_identifier(*tab)
                }
                Self::ClosedScreen => {
                    o.write_var_int(1);
                    Ok(())
                }
            },
            |i| match i.read_var_int()? {
                0 => Ok(Self::OpenedTab(i.read_identifier()?)),
                1 => Ok(Self::ClosedScreen),
                n => no_variant("ServerboundSeenAdvancements", n),
            },
        )
    }
}

wire_struct! {
    /// 照 `Stat` 和它的数。
    StatValue / stat_value {
        /// `stat_type` 注册表里的编号。
        stat_type: u32 = VAR_U32,
        /// 那一类里的编号：方块、物品、实体类型或者自定义统计。
        value: u32 = VAR_U32,
        amount: i32 = VAR_INT,
    }
}

game_packet! {
    /// 打开统计界面时要的数。
    "minecraft:award_stats" ClientboundAwardStats {
        stats: Vec<StatValue> = list_max(stat_value(), MAX_ENTRIES),
    }
    size(p) { 64 + p.stats.len() * 6 }
}

/// 服务器重载数据包以后，全部标签重发一次。和配置阶段的是同一种包。
impl GamePacket for UpdateTags {
    const ID: &'static str = "minecraft:update_tags";

    fn codec() -> impl StreamCodec<Value = Self> {
        update_tags()
    }

    fn size_hint(&self) -> usize {
        self.size()
    }
}

pub(super) fn clientbound(b: ProtocolInfoBuilder) -> ProtocolInfoBuilder {
    b.add::<UpdateTags>(WORLD.compress())
        .add::<ClientboundUpdateRecipes>(WORLD.compress())
        .add::<ClientboundRecipeBookAdd>(WORLD.compress())
        .add::<ClientboundRecipeBookRemove>(WORLD)
        .add::<ClientboundRecipeBookSettings>(WORLD)
        .add::<ClientboundPlaceGhostRecipe>(ACTION)
        .add::<ClientboundUpdateAdvancements>(WORLD.compress())
        .add::<ClientboundSelectAdvancementsTab>(WORLD)
        .add::<ClientboundAwardStats>(WORLD)
}

pub(super) fn serverbound(b: ProtocolInfoBuilder) -> ProtocolInfoBuilder {
    b.add::<ServerboundRecipeBookChangeSettings>(ACTION)
        .add::<ServerboundRecipeBookSeenRecipe>(ACTION)
        .add::<ServerboundSeenAdvancements>(ACTION)
}

pub(super) fn samples() -> Vec<Sample> {
    let id = |s: &str| Identifier::parse(s).expect("写死的名字");
    let on = RecipeBookTypeSettings { open: true, filtering: false };
    let off = RecipeBookTypeSettings { open: false, filtering: true };
    let entry = |group, crafting_requirements, flags| RecipeBookEntry {
        id: 7,
        display: Bytes::from_static(&[1, 2, 3]),
        group,
        category: 3,
        crafting_requirements,
        flags,
    };
    let display = |background| AdvancementDisplay {
        title: Component::translatable("advancements.story.root.title"),
        description: Component::literal("说明"),
        icon: ItemStack::new(5, 1),
        ty: AdvancementType::Goal,
        background,
        show_toast: true,
        hidden: false,
    };
    let root = id("minecraft:story/root");
    let advancement = |parent, display| PositionedAdvancement {
        id: root,
        parent,
        display,
        requirements: vec![vec!["crafting_table".into(), "其他".into()], vec![]],
        x: -1.0,
        y: 0.5,
    };
    let tags = std::sync::Arc::new([(id("minecraft:logs"), vec![1, 300]), (id("minecraft:planks"), vec![])].into());
    vec![
        s2c(UpdateTags(vec![(id("minecraft:block"), tags)])),
        s2c(ClientboundUpdateRecipes {
            item_sets: vec![(id("minecraft:furnace_input"), vec![0, 1, 1500])],
            stonecutter_recipes: vec![StonecutterRecipe { input: vec![1], option_display: Bytes::from_static(&[0xff]) }],
        }),
        s2c(ClientboundUpdateRecipes { item_sets: vec![], stonecutter_recipes: vec![] }),
        s2c(ClientboundRecipeBookAdd {
            entries: vec![
                entry(Some(2), Some(Bytes::from_static(&[9])), RecipeBookEntry::NOTIFICATION | RecipeBookEntry::HIGHLIGHT),
                entry(None, None, 0),
            ],
            replace: true,
        }),
        s2c(ClientboundRecipeBookRemove { recipes: vec![0, i32::MAX] }),
        s2c(ClientboundRecipeBookSettings { crafting: on.clone(), furnace: off.clone(), blast_furnace: on, smoker: off }),
        s2c(ClientboundPlaceGhostRecipe { container_id: 3, recipe_display: Bytes::from_static(&[1]) }),
        s2c(ClientboundUpdateAdvancements {
            should_reset: true,
            added: vec![
                advancement(None, Some(display(Some(id("minecraft:gui/advancements/backgrounds/stone"))))),
                advancement(Some(root), Some(display(None))),
                advancement(Some(root), None),
            ],
            removed: vec![id("minecraft:end/root")],
            progress: vec![(root, vec![("crafting_table".into(), Some(1_798_000_000_000)), ("其他".into(), None)])],
            show_advancements: false,
        }),
        s2c(ClientboundSelectAdvancementsTab { tab: Some(root) }),
        s2c(ClientboundSelectAdvancementsTab { tab: None }),
        s2c(ClientboundAwardStats { stats: vec![StatValue { stat_type: 8, value: 1, amount: i32::MAX }] }),
        c2s(ServerboundRecipeBookChangeSettings { book_type: RecipeBookType::Smoker, is_open: true, is_filtering: true }),
        c2s(ServerboundRecipeBookSeenRecipe { recipe: 12 }),
        c2s(ServerboundSeenAdvancements::OpenedTab(root)),
        c2s(ServerboundSeenAdvancements::ClosedScreen),
    ]
}
