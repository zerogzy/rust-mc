// 照抄原版 26.3 net/minecraft/world/level/block 下各方块类的 canSurvive、mayPlaceOn、updateShape
// （VegetationBlock 和它的子类、DoublePlantBlock、SugarCaneBlock、CactusBlock、BambooStalkBlock、GrowingPlant*Block、VineBlock、
// MultifaceBlock、MossyCarpetBlock、CarpetBlock、SnowLayerBlock、SnowyBlock、HugeMushroomBlock、CocoaBlock、ShelfMushroomBlock、
// HangingMossBlock、Coral*Block、MangrovePropaguleBlock、*DripleafBlock、SporeBlossomBlock、*FireBlock、下界的几种植物）
// 改动：按方块名分成几类规则；不排刻（scheduleTick）；没列出的方块总能放、不随邻居变（design.md D2，缺的记在 debt.md）。

use structure::{BlockPos, Direction, Rotation};

use super::blocks::{B, State};
use super::world::World;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Rule {
    None,
    Vegetation,
    DryVegetation,
    Azalea,
    CactusFlower,
    LeafLitter,
    LilyPad,
    Mushroom,
    Seagrass,
    SeaPickle,
    Propagule,
    DoublePlant,
    TallSeagrass,
    SugarCane,
    Cactus,
    Bamboo,
    /// 海带、洞穴藤蔓的尖和身子。
    GrowingHead { up: bool },
    GrowingBody { up: bool },
    Vine,
    Multiface,
    MossyCarpet,
    Carpet,
    SnowLayer,
    Snowy,
    HugeMushroom,
    Cocoa,
    ShelfMushroom,
    HangingMoss,
    CoralBlock,
    /// 珊瑚和珊瑚扇；`alive` 的离了水会排刻，要取一个随机数。
    Coral { alive: bool },
    CoralWallFan { alive: bool },
    WitherRose,
    CrimsonRoots,
    WarpedRoots,
    CrimsonFungus,
    WarpedFungus,
    NetherSprouts,
    SmallDripleaf,
    BigDripleaf,
    BigDripleafStem,
    SporeBlossom,
    Fire,
    SoulFire,
    Stairs,
    Fence,
    Door,
}

impl Rule {
    pub fn of(name: &str) -> Self {
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        match name {
            "short_grass" | "fern" | "bush" | "red_shrub" | "dandelion" | "golden_dandelion" | "poppy" | "blue_orchid" | "allium" | "azure_bluet"
            | "red_tulip" | "orange_tulip" | "white_tulip" | "pink_tulip" | "oxeye_daisy" | "cornflower" | "lily_of_the_valley" | "torchflower"
            | "closed_eyeblossom" | "open_eyeblossom" | "pink_petals" | "wildflowers" | "sweet_berry_bush" | "firefly_bush" => {
                Rule::Vegetation
            }
            "dead_bush" | "short_dry_grass" | "tall_dry_grass" => Rule::DryVegetation,
            "azalea" | "flowering_azalea" => Rule::Azalea,
            "cactus_flower" => Rule::CactusFlower,
            "leaf_litter" => Rule::LeafLitter,
            "lily_pad" => Rule::LilyPad,
            "brown_mushroom" | "red_mushroom" => Rule::Mushroom,
            "seagrass" => Rule::Seagrass,
            "sea_pickle" => Rule::SeaPickle,
            "mangrove_propagule" => Rule::Propagule,
            "sunflower" | "lilac" | "rose_bush" | "peony" | "tall_grass" | "large_fern" => Rule::DoublePlant,
            "tall_seagrass" => Rule::TallSeagrass,
            "sugar_cane" => Rule::SugarCane,
            "cactus" => Rule::Cactus,
            "bamboo" => Rule::Bamboo,
            "kelp" => Rule::GrowingHead { up: true },
            "kelp_plant" => Rule::GrowingBody { up: true },
            "cave_vines" => Rule::GrowingHead { up: false },
            "cave_vines_plant" => Rule::GrowingBody { up: false },
            "vine" => Rule::Vine,
            "glow_lichen" | "sculk_vein" | "resin_clump" => Rule::Multiface,
            "pale_moss_carpet" => Rule::MossyCarpet,
            "moss_carpet" => Rule::Carpet,
            "snow" => Rule::SnowLayer,
            "grass_block" | "podzol" | "mycelium" => Rule::Snowy,
            "red_mushroom_block" | "brown_mushroom_block" | "mushroom_stem" => Rule::HugeMushroom,
            "cocoa" => Rule::Cocoa,
            "shelf_mushroom" => Rule::ShelfMushroom,
            "pale_hanging_moss" => Rule::HangingMoss,
            "wither_rose" => Rule::WitherRose,
            "crimson_roots" => Rule::CrimsonRoots,
            "warped_roots" => Rule::WarpedRoots,
            "crimson_fungus" => Rule::CrimsonFungus,
            "warped_fungus" => Rule::WarpedFungus,
            "nether_sprouts" => Rule::NetherSprouts,
            "small_dripleaf" => Rule::SmallDripleaf,
            "big_dripleaf" => Rule::BigDripleaf,
            "big_dripleaf_stem" => Rule::BigDripleafStem,
            "spore_blossom" => Rule::SporeBlossom,
            "fire" => Rule::Fire,
            "soul_fire" => Rule::SoulFire,
            _ if name.ends_with("_stairs") => Rule::Stairs,
            _ if name.ends_with("_fence") => Rule::Fence,
            _ if name.ends_with("_door") => Rule::Door,
            _ if name.ends_with("_sapling") && name != "bamboo_sapling" => Rule::Vegetation,
            _ => Self::coral(name),
        }
    }

    fn coral(name: &str) -> Self {
        let (alive, kind) = name.strip_prefix("dead_").map_or((true, name), |n| (false, n));
        let Some((color, part)) = kind.split_once('_') else { return Rule::None };
        match (["tube", "brain", "bubble", "fire", "horn"].contains(&color), part) {
            (true, "coral" | "coral_fan") => Rule::Coral { alive },
            (true, "coral_wall_fan") => Rule::CoralWallFan { alive },
            (true, "coral_block") if alive => Rule::CoralBlock,
            _ => Rule::None,
        }
    }
}

const FACES: [Direction; 6] = [Direction::Down, Direction::Up, Direction::North, Direction::South, Direction::West, Direction::East];

fn growth(up: bool) -> Direction {
    if up { Direction::Up } else { Direction::Down }
}

fn plant_parts(state: State) -> [super::blocks::BlockId; 2] {
    if state.is(B.kelp) || state.is(B.kelp_plant) { [B.kelp, B.kelp_plant] } else { [B.cave_vines, B.cave_vines_plant] }
}

fn is_part(state: State, parts: [super::blocks::BlockId; 2]) -> bool {
    parts.iter().any(|b| state.is(*b))
}

fn lower_half_below(world: &World, state: State, pos: BlockPos) -> bool {
    let below = world.get(pos.relative(Direction::Down));
    below.is(state.block()) && below.get("half") == Some("lower")
}

fn hanging_moss_stays(world: &World, pos: BlockPos) -> bool {
    let above = world.get(pos.relative(Direction::Up));
    above.can_attach(Direction::Up) || above.is(B.pale_hanging_moss)
}

/// `BlockState.canSurvive`。
pub(crate) fn can_survive(world: &World, state: State, pos: BlockPos) -> bool {
    let tags = &world.data.tags;
    let below = || world.get(pos.relative(Direction::Down));
    match state.block().rule() {
        Rule::None | Rule::Snowy | Rule::HugeMushroom | Rule::CoralBlock | Rule::Stairs | Rule::Fence => true,
        Rule::Door => if state.get("half") == Some("lower") { below().is_face_sturdy(Direction::Up) } else { below().is(state.block()) },
        Rule::Vegetation => tags.supports_vegetation.has(below()),
        Rule::DryVegetation => tags.supports_dry_vegetation.has(below()),
        Rule::Azalea => tags.supports_azalea.has(below()),
        Rule::CactusFlower => tags.support_override_cactus_flower.has(below()) || below().supports_center_up(),
        Rule::LeafLitter => below().is_face_sturdy(Direction::Up),
        Rule::LilyPad => {
            let below = below();
            // `#supports_lily_pad` 的流体标签只含水源
            (below.fluid().water && below.fluid().source || tags.supports_lily_pad.has(below)) && !world.get(pos).has_fluid()
        }
        Rule::Mushroom => {
            let below = below();
            tags.overrides_mushroom_light_requirement.has(below) || world.level.raw_brightness(pos) < 13 && below.is_solid_render()
        }
        Rule::Seagrass => seagrass_ground(world, below()),
        Rule::SeaPickle => below().has_collision_up() || below().is_face_sturdy(Direction::Up),
        Rule::Propagule if state.flag("hanging") => tags.supports_hanging_mangrove_propagule.has(world.get(pos.relative(Direction::Up))),
        Rule::Propagule => tags.supports_mangrove_propagule.has(below()),
        Rule::DoublePlant | Rule::TallSeagrass | Rule::SmallDripleaf if state.get("half") == Some("upper") => lower_half_below(world, state, pos),
        Rule::DoublePlant => tags.supports_vegetation.has(below()),
        Rule::TallSeagrass => {
            let fluid = world.get(pos).fluid();
            seagrass_ground(world, below()) && fluid.water && fluid.amount == 8
        }
        Rule::SugarCane => {
            let ground = below();
            ground.is(state.block())
                || tags.supports_sugar_cane.has(ground)
                    && Direction::HORIZONTAL.iter().any(|d| {
                        let side = world.get(pos.offset(0, -1, 0).relative(*d));
                        side.has_water() || tags.supports_sugar_cane_adjacently.has(side)
                    })
        }
        Rule::Cactus => {
            let blocked = |d: &Direction| {
                let side = world.get(pos.relative(*d));
                side.is_solid() || side.fluid().lava
            };
            !Direction::HORIZONTAL.iter().any(blocked)
                && (below().is(state.block()) || tags.supports_cactus.has(below()))
                && !world.get(pos.relative(Direction::Up)).is_liquid()
        }
        Rule::Bamboo => tags.supports_bamboo.has(below()),
        Rule::GrowingHead { up } | Rule::GrowingBody { up } => {
            let to = world.get(pos.relative(growth(!up)));
            let parts = plant_parts(state);
            !(parts[0] == B.kelp && tags.cannot_support_kelp.has(to)) && (is_part(to, parts) || to.is_face_sturdy(growth(up)))
        }
        Rule::Vine => vine_faces(vine_updated(world, state, pos)),
        Rule::Multiface => {
            let faces = || FACES.iter().filter(|d| state.flag(d.name()));
            faces().count() > 0 && faces().all(|d| world.get(pos.relative(*d)).can_attach(*d))
        }
        Rule::MossyCarpet if state.flag("bottom") => !below().is_air(),
        Rule::MossyCarpet => below().is(state.block()) && below().flag("bottom"),
        Rule::Carpet => !below().is_air(),
        Rule::SnowLayer => {
            let below = below();
            !tags.cannot_support_snow_layer.has(below)
                && (tags.support_override_snow_layer.has(below)
                    || below.is_collision_full(Direction::Up)
                    || below.is(state.block()) && below.get("layers") == Some("8"))
        }
        Rule::Cocoa => state.direction("facing").is_some_and(|d| tags.supports_cocoa.has(world.get(pos.relative(d)))),
        Rule::ShelfMushroom | Rule::CoralWallFan { .. } => {
            state.direction("facing").is_some_and(|d| world.get(pos.relative(d.opposite())).is_face_sturdy(d))
        }
        Rule::HangingMoss => hanging_moss_stays(world, pos),
        Rule::WitherRose => tags.supports_wither_rose.has(below()),
        Rule::CrimsonRoots => tags.supports_crimson_roots.has(below()),
        Rule::WarpedRoots => tags.supports_warped_roots.has(below()),
        Rule::CrimsonFungus => tags.supports_crimson_fungus.has(below()),
        Rule::WarpedFungus => tags.supports_warped_fungus.has(below()),
        Rule::NetherSprouts => tags.supports_nether_sprouts.has(below()),
        Rule::SmallDripleaf => {
            let fluid = world.get(pos).fluid();
            tags.supports_small_dripleaf.has(below()) || fluid.water && fluid.source && tags.supports_vegetation.has(below())
        }
        Rule::BigDripleaf => {
            let below = below();
            below.is(B.big_dripleaf) || below.is(B.big_dripleaf_stem) || tags.supports_big_dripleaf.has(below)
        }
        Rule::BigDripleafStem => {
            let above = world.get(pos.relative(Direction::Up));
            (below().is(state.block()) || tags.supports_big_dripleaf.has(below())) && (above.is(state.block()) || above.is(B.big_dripleaf))
        }
        Rule::SporeBlossom => world.get(pos.relative(Direction::Up)).supports_center_down() && !world.is_water_at(pos),
        Rule::Fire => below().is_face_sturdy(Direction::Up) || FACES.iter().any(|d| world.get(pos.relative(*d)).is_flammable()),
        Rule::SoulFire => tags.soul_fire_base_blocks.has(below()),
        Rule::Coral { .. } => below().is_face_sturdy(Direction::Up),
    }
}

fn seagrass_ground(world: &World, ground: State) -> bool {
    ground.is_face_sturdy(Direction::Up) && !world.data.tags.cannot_support_seagrass.has(ground)
}

/// `StairBlock.getStairsShape`：先查外角，再查内角。同方向同半边的楼梯挡住拐角。
fn stair_shape(world: &World, state: State, pos: BlockPos) -> &'static str {
    let Some(facing) = state.direction("facing") else { return "straight" };
    let stairs = |d| {
        let s = world.get(pos.relative(d));
        if s.block().rule() == Rule::Stairs && s.get("half") == state.get("half") { s.direction("facing") } else { None }
    };
    for (d, outer) in [(facing, true), (facing.opposite(), false)] {
        let Some(turn) = stairs(d) else { continue };
        if turn == facing || turn == facing.opposite() || stairs(if outer { turn.opposite() } else { turn }) == Some(facing) {
            continue;
        }
        return match (outer, turn == facing.rotate(Rotation::Counterclockwise90)) {
            (true, true) => "outer_left",
            (true, false) => "outer_right",
            (false, true) => "inner_left",
            (false, false) => "inner_right",
        };
    }
    "straight"
}

/// `FenceBlock.connectsTo`：同类栅栏、横向的栅栏门，或没有被排除的坚固面。
fn fence_connects(world: &World, state: State, other: State, d: Direction) -> bool {
    let tags = &world.data.tags;
    let name = other.block().name();
    let same = tags.fences.has(other) && tags.wooden_fences.has(state) == tags.wooden_fences.has(other);
    let gate = name.ends_with("_fence_gate") && other.direction("facing").is_some_and(|f| f != d && f != d.opposite());
    let excluded = name.ends_with("_leaves") || tags.shulker_boxes.has(other)
        || matches!(name, "minecraft:barrier" | "minecraft:carved_pumpkin" | "minecraft:jack_o_lantern" | "minecraft:melon" | "minecraft:pumpkin");
    same || gate || !excluded && other.is_face_sturdy(d.opposite())
}

/// `BlockState.updateShape`：`toward` 方向上的邻居现在是 `neighbor`，这一格该变成什么。
pub(crate) fn update_shape(world: &mut World, state: State, pos: BlockPos, toward: Direction, neighbor: State) -> State {
    let rule = state.block().rule();
    let or_air = |ok: bool| if ok { state } else { State::AIR };
    match rule {
        Rule::None | Rule::SugarCane | Rule::Cactus => state,
        Rule::Stairs if Direction::HORIZONTAL.contains(&toward) => state.with("shape", stair_shape(world, state, pos)),
        Rule::Fence if Direction::HORIZONTAL.contains(&toward) => state.with_flag(toward.name(), fence_connects(world, state, neighbor, toward)),
        Rule::Stairs | Rule::Fence => state,
        // DoorBlock.updateShape：先更新的半扇门从另一半取得朝向、铰链和开关状态。
        Rule::Door => {
            let lower = state.get("half") == Some("lower");
            if toward == growth(lower) {
                if neighbor.block().rule() == Rule::Door && neighbor.get("half") != state.get("half") {
                    neighbor.with("half", if lower { "lower" } else { "upper" })
                } else {
                    State::AIR
                }
            } else {
                or_air(!lower || toward != Direction::Down || can_survive(world, state, pos))
            }
        }
        Rule::Vegetation
        | Rule::DryVegetation
        | Rule::Azalea
        | Rule::CactusFlower
        | Rule::LeafLitter
        | Rule::LilyPad
        | Rule::Mushroom
        | Rule::WitherRose
        | Rule::CrimsonRoots
        | Rule::WarpedRoots
        | Rule::CrimsonFungus
        | Rule::WarpedFungus
        | Rule::NetherSprouts
        | Rule::Fire
        | Rule::SoulFire
        | Rule::Seagrass
        | Rule::SeaPickle
        | Rule::Propagule
        | Rule::Carpet
        | Rule::SnowLayer => or_air(can_survive(world, state, pos)),
        Rule::DoublePlant | Rule::TallSeagrass | Rule::SmallDripleaf => {
            let lower = state.get("half") == Some("lower");
            let other_half = if lower { Direction::Up } else { Direction::Down };
            if toward == other_half && !(neighbor.is(state.block()) && neighbor.get("half") != state.get("half")) {
                return State::AIR;
            }
            or_air(can_survive(world, state, pos))
        }
        Rule::Bamboo if toward == Direction::Up && neighbor.is(state.block()) && neighbor.int("age") > state.int("age") => state.cycle("age"),
        Rule::Bamboo => state,
        Rule::GrowingHead { up } => {
            let parts = plant_parts(state);
            let turns = toward == growth(up) && is_part(neighbor, parts)
                || toward == growth(!up) && can_survive(world, state, pos) && is_part(world.get(pos.relative(growth(up))), parts);
            if turns { parts[1].default_state().with("berries", state.get("berries").unwrap_or("")) } else { state }
        }
        Rule::GrowingBody { up } => {
            let parts = plant_parts(state);
            if toward != growth(up) || is_part(neighbor, parts) {
                return state;
            }
            let age = world.level.random().next_int_bounded(25);
            parts[0].default_state().with_int("age", age).with("berries", state.get("berries").unwrap_or(""))
        }
        Rule::Vine if toward == Direction::Down => state,
        Rule::Vine => {
            let updated = vine_updated(world, state, pos);
            if vine_faces(updated) { updated } else { State::AIR }
        }
        Rule::Multiface => {
            if !FACES.iter().any(|d| state.flag(d.name())) {
                State::AIR
            } else if state.flag(toward.name()) && !neighbor.can_attach(toward) {
                let left = state.with_flag(toward.name(), false);
                if FACES.iter().any(|d| left.flag(d.name())) { left } else { State::AIR }
            } else {
                state
            }
        }
        Rule::MossyCarpet => {
            if !can_survive(world, state, pos) {
                return State::AIR;
            }
            let updated = mossy_carpet_updated(world, state, pos, false);
            if mossy_carpet_faces(updated) { updated } else { State::AIR }
        }
        Rule::Snowy if toward == Direction::Up => state.with_flag("snowy", world.data.tags.snow.has(neighbor)),
        Rule::Snowy => state,
        Rule::HugeMushroom if neighbor.is(state.block()) => state.with_flag(toward.name(), false),
        Rule::HugeMushroom => state,
        Rule::BigDripleaf if toward == Direction::Down => or_air(can_survive(world, state, pos)),
        Rule::BigDripleaf if toward == Direction::Up && neighbor.is(state.block()) => B.big_dripleaf_stem.default_state().with_properties_of(state),
        Rule::BigDripleaf | Rule::BigDripleafStem => state,
        Rule::SporeBlossom => or_air(toward != Direction::Up || can_survive(world, state, pos)),
        Rule::Cocoa => or_air(state.direction("facing") != Some(toward) || can_survive(world, state, pos)),
        Rule::ShelfMushroom => or_air(state.direction("facing") != Some(toward.opposite()) || can_survive(world, state, pos)),
        Rule::HangingMoss => {
            let tip = !world.get(pos.relative(Direction::Down)).is(state.block());
            state.with_flag("tip", tip)
        }
        Rule::CoralBlock => {
            schedule_death(world, state, pos);
            state
        }
        Rule::Coral { alive } | Rule::CoralWallFan { alive } => {
            let support = if let Rule::Coral { .. } = rule { Some(Direction::Down) } else { state.direction("facing").map(Direction::opposite) };
            if support == Some(toward) && !can_survive(world, state, pos) {
                return State::AIR;
            }
            if alive {
                schedule_death(world, state, pos);
            }
            state
        }
    }
}

/// 活珊瑚旁边没有水时排一个 60 + nextInt(40) 刻以后的刻：这里只取掉那个随机数。
fn schedule_death(world: &mut World, state: State, pos: BlockPos) {
    if !state.flag("waterlogged") && !FACES.iter().any(|d| world.get(pos.relative(*d)).has_water()) {
        world.level.random().next_int_bounded(40);
    }
}

fn vine_faces(state: State) -> bool {
    FACES.iter().any(|d| *d != Direction::Down && state.flag(d.name()))
}

fn vine_updated(world: &World, mut state: State, pos: BlockPos) -> State {
    let above = world.get(pos.relative(Direction::Up));
    if state.flag("up") {
        // 方向是反的，照原版
        state = state.with_flag("up", above.can_attach(Direction::Down));
    }
    for d in Direction::HORIZONTAL {
        if state.flag(d.name()) {
            let supported = world.get(pos.relative(d)).can_attach(d) || above.is(state.block()) && above.flag(d.name());
            state = state.with_flag(d.name(), supported);
        }
    }
    state
}

fn mossy_carpet_faces(state: State) -> bool {
    state.flag("bottom") || Direction::HORIZONTAL.iter().any(|d| state.get(d.name()) != Some("none"))
}

fn mossy_carpet_updated(world: &World, mut state: State, pos: BlockPos, create_sides: bool) -> State {
    let (above, below) = (world.get(pos.relative(Direction::Up)), world.get(pos.relative(Direction::Down)));
    let create_sides = create_sides || state.flag("bottom");
    for d in Direction::HORIZONTAL {
        let mut side = match world.get(pos.relative(d)).can_attach(d) {
            true if create_sides => "low",
            true => state.get(d.name()).unwrap_or("none"),
            false => "none",
        };
        if side == "low" {
            let carpet = B.pale_moss_carpet;
            if above.is(carpet) && above.get(d.name()) != Some("none") && !above.flag("bottom") {
                side = "tall";
            }
            if !state.flag("bottom") && below.is(carpet) && below.get(d.name()) == Some("none") {
                side = "none";
            }
        }
        state = state.with(d.name(), side);
    }
    state
}

/// `MossyCarpetBlock.placeAt`，随机数用世界的。
pub(crate) fn place_mossy_carpet(world: &mut World, pos: BlockPos) {
    let bottom = mossy_carpet_updated(world, B.pale_moss_carpet.default_state(), pos, true);
    world.set(pos, bottom);
    let topper = mossy_carpet_topper(world, pos);
    if !topper.is_air() {
        world.set(pos.relative(Direction::Up), topper);
        let bottom = mossy_carpet_updated(world, bottom, pos, true);
        world.set(pos, bottom);
    }
}

fn mossy_carpet_topper(world: &mut World, pos: BlockPos) -> State {
    let above = pos.relative(Direction::Up);
    let previous = world.get(above);
    let carpet = previous.is(B.pale_moss_carpet);
    if if carpet { previous.flag("bottom") } else { !previous.can_be_replaced() } {
        return State::AIR;
    }
    let mut state = mossy_carpet_updated(world, B.pale_moss_carpet.default_state().with_flag("bottom", false), above, true);
    for d in Direction::HORIZONTAL {
        if state.get(d.name()) != Some("none") && !world.level.random().next_boolean() {
            state = state.with(d.name(), "none");
        }
    }
    if mossy_carpet_faces(state) && state != previous { state } else { State::AIR }
}

/// `DoublePlantBlock.placeAt`：上下两半都放，水里的带上水。
pub(crate) fn place_double_plant(world: &mut World, state: State, pos: BlockPos) {
    for (half, pos) in [("lower", pos), ("upper", pos.relative(Direction::Up))] {
        let water = world.is_water_at(pos);
        world.set(pos, state.with("half", half).with_flag("waterlogged", water));
    }
}

/// `Block.updateFromNeighbourShapes`。
pub(crate) fn update_from_neighbors(world: &mut World, mut state: State, pos: BlockPos) -> State {
    // 次序是 BlockBehaviour.UPDATE_SHAPE_ORDER
    for d in [Direction::West, Direction::East, Direction::North, Direction::South, Direction::Down, Direction::Up] {
        let neighbor = world.get(pos.relative(d));
        state = update_shape(world, state, pos, d, neighbor);
    }
    state
}
