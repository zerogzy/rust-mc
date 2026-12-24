"""生成结构测试数据包（openspec 变更 structure-jigsaw，design.md D9）：自己写的小模板，不含原版内容。

用法：python make_pack.py <输出目录>（crates/structure/tests/data/pack）。输出逐字节固定，可以重跑。
"""
import gzip
import json
import os
import shutil
import struct
import sys

DATA_VERSION = 5023
NS = "t"


class B(int):
    pass


class L(int):
    pass


class S(int):
    pass


class F(float):
    pass


def tag_type(v):
    if isinstance(v, bool):
        return 1
    for cls, t in ((B, 1), (S, 2), (L, 4), (F, 5)):
        if isinstance(v, cls):
            return t
    if isinstance(v, int):
        return 3
    if isinstance(v, float):
        return 6
    if isinstance(v, str):
        return 8
    if isinstance(v, list):
        return 9
    if isinstance(v, dict):
        return 10
    raise TypeError(type(v))


def payload(v):
    t = tag_type(v)
    if t in (1, 2, 3, 4):
        return struct.pack({1: ">b", 2: ">h", 3: ">i", 4: ">q"}[t], int(v))
    if t == 5:
        return struct.pack(">f", v)
    if t == 6:
        return struct.pack(">d", v)
    if t == 8:
        b = v.encode("utf-8")
        return struct.pack(">H", len(b)) + b
    if t == 9:
        et = tag_type(v[0]) if v else 0
        assert all(tag_type(x) == et for x in v), v
        return struct.pack(">bi", et, len(v)) + b"".join(payload(x) for x in v)
    out = b""
    for k, x in v.items():
        kb = k.encode("utf-8")
        out += struct.pack(">bH", tag_type(x), len(kb)) + kb + payload(x)
    return out + b"\0"


class Template:
    def __init__(self, x, y, z):
        self.size = [x, y, z]
        self.blocks = {}
        self.entities = []
        self.palettes = 1
        self.swap = {}

    def set(self, x, y, z, state, nbt=None):
        assert 0 <= x < self.size[0] and 0 <= y < self.size[1] and 0 <= z < self.size[2], (x, y, z)
        self.blocks[(x, y, z)] = (state, nbt)

    def box(self, x0, y0, z0, x1, y1, z1, state):
        for y in range(y0, y1 + 1):
            for x in range(x0, x1 + 1):
                for z in range(z0, z1 + 1):
                    self.set(x, y, z, state)

    def jigsaw(self, x, y, z, orientation, pool, name="t:door", target="t:door", final="minecraft:air", joint=None, place=0, select=0):
        nbt = {"id": "minecraft:jigsaw", "name": name, "target": target, "pool": pool, "final_state": final}
        if joint:
            nbt["joint"] = joint
        if place:
            nbt["placement_priority"] = place
        if select:
            nbt["selection_priority"] = select
        self.set(x, y, z, f"minecraft:jigsaw[orientation={orientation}]", nbt)

    def write(self, path):
        states, blocks = [], []
        for (x, y, z), (state, nbt) in self.blocks.items():
            if state not in states:
                states.append(state)
            b = {"pos": [x, y, z], "state": states.index(state)}
            if nbt is not None:
                b["nbt"] = nbt
            blocks.append(b)

        def entry(s):
            name, _, props = s.partition("[")
            e = {"id": name}
            if props:
                e["properties"] = dict(p.split("=") for p in props[:-1].split(","))
            return e

        root = {"DataVersion": DATA_VERSION, "size": self.size, "blocks": blocks, "entities": self.entities}
        if self.palettes == 1:
            root["palette"] = [entry(s) for s in states]
        else:
            root["palettes"] = [[entry(self.swap.get((i, s), s)) for s in states] for i in range(self.palettes)]
        raw = b"\x0a\0\0" + payload(root)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "wb") as f:
            f.write(gzip.compress(raw, 9, mtime=0))


def templates():
    t = {}

    def room(x, y, z, floor="minecraft:stone_bricks", wall="minecraft:cobblestone"):
        r = Template(x, y, z)
        r.box(0, 0, 0, x - 1, 0, z - 1, floor)
        for cx in (0, x - 1):
            for cz in (0, z - 1):
                r.box(cx, 0, cz, cx, y - 1, cz, wall)
        return r

    r = t["cross"] = room(5, 3, 5)
    r.jigsaw(2, 1, 0, "north_up", "t:halls", joint="aligned")
    r.jigsaw(2, 1, 4, "south_up", "t:halls", joint="aligned")
    r.jigsaw(0, 1, 2, "west_up", "t:halls")
    r.jigsaw(4, 1, 2, "east_up", "t:halls")
    r.jigsaw(2, 2, 2, "up_north", "t:towers", name="t:top", target="t:bottom", joint="rollable")

    r = t["hall"] = room(3, 3, 7, floor="minecraft:oak_planks")
    r.jigsaw(1, 1, 0, "north_up", "t:rooms", joint="aligned", final="minecraft:oak_door[half=lower,facing=south]")
    r.jigsaw(1, 1, 6, "south_up", "t:rooms", joint="aligned")

    r = t["stair"] = room(3, 6, 5, floor="minecraft:stone")
    for i in range(5):
        r.set(1, i, i, "minecraft:stone_brick_stairs[facing=south]")
    r.jigsaw(0, 1, 0, "north_up", "t:rooms", joint="aligned")
    r.jigsaw(0, 4, 4, "south_up", "t:rooms", joint="aligned")

    r = t["room_a"] = room(7, 4, 7)
    r.jigsaw(3, 1, 0, "north_up", "t:halls", select=2)
    r.jigsaw(6, 1, 1, "east_up", "t:halls", select=-1)
    r.jigsaw(6, 1, 5, "east_up", "t:halls", place=3)
    r.jigsaw(0, 2, 3, "west_up", "t:halls", place=-2, select=2)
    r.jigsaw(3, 1, 3, "up_east", "t:deco", name="t:spot", target="t:deco", joint="rollable")

    r = t["room_b"] = room(4, 3, 9, wall="minecraft:mossy_cobblestone")
    r.jigsaw(0, 1, 2, "west_up", "t:halls", place=1)
    r.jigsaw(3, 1, 7, "east_up", "t:halls", place=1)
    r.jigsaw(1, 1, 8, "south_up", "t:halls")

    r = t["cap"] = Template(3, 3, 1)
    r.box(0, 0, 0, 2, 2, 0, "minecraft:cobblestone_wall")
    r.jigsaw(1, 1, 0, "south_up", "minecraft:empty")

    r = t["tower"] = Template(3, 8, 3)
    r.box(0, 0, 0, 2, 7, 2, "minecraft:glass")
    r.jigsaw(1, 0, 1, "down_south", "minecraft:empty", name="t:bottom", target="t:top", joint="rollable")
    r.jigsaw(1, 7, 1, "up_west", "t:towers", name="t:top", target="t:bottom")
    r = t["tower_east"] = Template(2, 4, 5)
    r.box(0, 0, 0, 1, 3, 4, "minecraft:sandstone")
    r.jigsaw(0, 0, 1, "down_east", "minecraft:empty", name="t:bottom", target="t:top", joint="aligned")
    r.jigsaw(1, 3, 3, "up_north", "t:towers", name="t:top", target="t:bottom", joint="aligned")

    r = t["deco"] = Template(1, 1, 1)
    r.jigsaw(0, 0, 0, "down_south", "minecraft:empty", name="t:deco", target="t:spot", final="minecraft:torch")
    r = t["deco_tall"] = Template(1, 2, 1)
    r.jigsaw(0, 0, 0, "down_south", "minecraft:empty", name="t:deco", target="t:spot", final="minecraft:oak_fence")
    r.set(0, 1, 0, "minecraft:lantern")

    r = t["street"] = Template(5, 1, 9)
    r.box(0, 0, 0, 4, 0, 8, "minecraft:dirt_path")
    r.jigsaw(2, 0, 0, "north_up", "t:streets", name="t:street", target="t:street", final="minecraft:dirt_path")
    r.jigsaw(2, 0, 8, "south_up", "t:streets", name="t:street", target="t:street", final="minecraft:dirt_path")
    r.jigsaw(0, 0, 4, "west_up", "t:houses", name="t:side", target="t:house", final="minecraft:grass_block")
    r.jigsaw(4, 0, 4, "east_up", "t:houses", name="t:side", target="t:house", final="minecraft:grass_block")

    r = t["house"] = room(6, 5, 6, floor="minecraft:oak_log[axis=x]")
    r.jigsaw(0, 1, 3, "west_up", "minecraft:empty", name="t:house", target="t:side", final="minecraft:oak_stairs[facing=east]")
    r.set(3, 1, 3, "minecraft:chest[facing=west]", {"id": "minecraft:chest", "LootTable": "t:chests/house"})
    r.entities.append({"pos": [2.5, 1.0, 3.25], "blockPos": [2, 1, 3], "nbt": {"id": "minecraft:cow", "Health": F(5.0)}})
    r = t["house_tall"] = room(4, 14, 5, floor="minecraft:spruce_planks")
    r.jigsaw(1, 1, 0, "north_up", "minecraft:empty", name="t:house", target="t:side")
    r = t["shed"] = room(5, 4, 4, floor="minecraft:gravel")
    r.jigsaw(4, 0, 1, "east_up", "minecraft:empty", name="t:house", target="t:side")
    r.jigsaw(2, 1, 2, "up_north", "t:tall_inside", name="t:spot", target="t:bottom")

    r = t["two_palettes"] = room(4, 3, 4, floor="minecraft:oak_planks", wall="minecraft:oak_log[axis=y]")
    r.jigsaw(1, 1, 0, "north_up", "t:halls")
    r.jigsaw(3, 1, 2, "east_up", "t:halls")
    r.palettes = 3
    for i, wood in ((1, "birch"), (2, "spruce")):
        r.swap[(i, "minecraft:oak_planks")] = f"minecraft:{wood}_planks"
        r.swap[(i, "minecraft:oak_log[axis=y]")] = f"minecraft:{wood}_log[axis=x]"

    # 处理器用：每种会被认到的方块都有几个
    r = t["proc"] = Template(9, 8, 9)
    row = [
        "stone_bricks", "stone", "chiseled_stone_bricks", "cobblestone", "mossy_cobblestone", "mossy_stone_bricks", "cracked_stone_bricks", "obsidian",
        "iron_bars", "oak_stairs[facing=east,half=top,shape=outer_left]", "stone_brick_stairs[facing=west]", "cobblestone_stairs[half=top]", "stone_slab[type=double]",
        "stone_brick_slab[type=top]", "smooth_stone_slab", "oak_slab[type=top,waterlogged=true]", "cobblestone_wall[east=tall,up=false]", "stone_brick_wall[north=low]",
        "mossy_cobblestone_wall", "air", "water", "lava", "glass", "torch", "oak_log[axis=z]", "sand", "gravel", "oak_planks", "structure_void", "grass_block", "dirt_path",
    ]
    i = 0
    for y in range(8):
        for x in range(9):
            for z in range(9):
                r.set(x, y, z, "minecraft:" + row[(i * 7 + y) % len(row)])
                i += 1
    r.set(1, 1, 1, "minecraft:structure_block[mode=data]", {"id": "minecraft:structure_block", "mode": "DATA", "metadata": "m"})
    r.set(2, 1, 1, "minecraft:chest[facing=south]", {"id": "minecraft:chest", "Items": [], "Custom": L(7), "List": [1, 2]})
    r.set(3, 1, 1, "minecraft:barrel", {"id": "minecraft:barrel", "Lock": "k"})
    r.set(4, 1, 1, "minecraft:chest[facing=north]", {"id": "minecraft:chest", "nested": {"a": B(1), "b": S(2), "c": 0.5}})
    r.jigsaw(5, 1, 1, "east_up", "minecraft:empty", final="minecraft:oak_stairs[facing=west,half=top]")
    r.jigsaw(6, 1, 1, "up_east", "minecraft:empty", final="minecraft:structure_void")
    r.jigsaw(7, 1, 1, "up_east", "minecraft:empty", final="minecraft:no_such_block")
    r.jigsaw(5, 1, 3, "up_east", "minecraft:empty", final="stone[ foo=1]")
    r.jigsaw(6, 1, 3, "up_east", "minecraft:empty", final="oak_log[ axis = x ]")
    r.jigsaw(7, 1, 3, "up_east", "minecraft:empty", final="minecraft:chest[facing=west]{Items:[]}")
    r.set(5, 1, 5, "minecraft:jigsaw[orientation=north_up]")
    return t


def single(loc, processors="minecraft:empty", projection="rigid", kind="single", **kw):
    return {"element_type": f"minecraft:{kind}_pool_element", "location": f"{NS}:{loc}", "processors": processors, "projection": projection, **kw}


EMPTY = {"element_type": "minecraft:empty_pool_element"}


def feature(projection="rigid"):
    return {"element_type": "minecraft:feature_pool_element", "feature": "minecraft:oak", "projection": projection}


def pool(*elements, fallback="minecraft:empty"):
    return {"fallback": fallback, "elements": [{"element": e, "weight": w} for e, w in elements]}


def always():
    return {"predicate_type": "minecraft:always_true"}


def rule(inp, out, loc=None, **kw):
    return {"input_predicate": inp, "location_predicate": loc or always(), "output_state": out, **kw}


def block(b):
    return {"predicate_type": "minecraft:block_match", "block": f"minecraft:{b}"}


def random_block(b, p):
    return {"predicate_type": "minecraft:random_block_match", "block": f"minecraft:{b}", "probability": p}


def state(b, **props):
    return {"id": f"minecraft:{b}", "properties": props} if props else f"minecraft:{b}"


def proc(kind, **kw):
    return {"processor_type": f"minecraft:{kind}", **kw}


def processor_lists():
    stone_rules = [
        rule(random_block("stone_bricks", 0.4), state("cracked_stone_bricks")),
        rule(random_block("stone_bricks", 0.5), state("mossy_stone_bricks")),
        rule({"predicate_type": "minecraft:blockstate_match", "block_state": state("oak_log", axis="z")}, state("birch_log", axis="x")),
        rule({"predicate_type": "minecraft:random_blockstate_match", "block_state": state("stone_brick_slab", type="top"), "probability": 0.5}, state("sandstone_slab", type="top")),
        rule({"predicate_type": "minecraft:tag_match", "tag": "t:walls"}, state("sandstone_wall"), loc=block("stone")),
        rule({"predicate_type": "minecraft:all_of", "rules": [block("sand"), {"predicate_type": "minecraft:height_match", "min_inclusive": 60, "max_inclusive": 64}]}, state("red_sand")),
        rule({"predicate_type": "minecraft:any_of", "rules": [random_block("gravel", 0.3), block("glass")]}, state("white_stained_glass")),
        rule({"predicate_type": "minecraft:all_of", "rules": [{"predicate_type": "minecraft:not", "rule": block("air")}, random_block("water", 0.6)]}, state("ice")),
    ]
    return {
        "block_ignore": [proc("block_ignore", blocks=["minecraft:cobblestone", {"id": "minecraft:oak_log", "properties": {"axis": "x"}}])],
        "block_rot": {"processors": [proc("block_rot", integrity=0.7)]},
        "block_rot_tag": {"processors": [proc("block_rot", integrity=0.5, rottable_blocks="#t:stairs"), proc("block_rot", integrity=0.2, rottable_blocks=["minecraft:stone", "minecraft:sand"])]},
        "rule": {"processors": [proc("rule", rules=stone_rules)]},
        "rule_pos": {
            "processors": [
                proc(
                    "rule",
                    rules=[
                        rule(block("stone"), state("andesite"), position_predicate={"predicate_type": "minecraft:linear_pos", "min_chance": 0.1, "max_chance": 0.9, "min_dist": 2, "max_dist": 20}),
                        rule(block("cobblestone"), state("diorite"), position_predicate={"predicate_type": "minecraft:axis_aligned_linear_pos", "axis": "x", "min_chance": 0.9, "max_chance": 0.0, "min_dist": 0, "max_dist": 8}),
                        rule(block("sand"), state("clay"), position_predicate={"predicate_type": "minecraft:axis_aligned_linear_pos", "max_chance": 0.5, "max_dist": 100}),
                        rule(block("gravel"), state("tuff"), position_predicate={"predicate_type": "minecraft:always_true"}),
                    ],
                )
            ]
        },
        "rule_nbt": {
            "processors": [
                proc(
                    "rule",
                    rules=[
                        rule({"predicate_type": "minecraft:blockstate_match", "block_state": state("chest", facing="south")}, state("barrel"), block_entity_modifier={"type": "minecraft:append_static", "data": {"Custom": 9, "x": {"y": "z"}}}),
                        rule(block("barrel"), state("chest", facing="east"), block_entity_modifier={"type": "minecraft:clear"}),
                        rule(block("chest"), state("trapped_chest"), block_entity_modifier={"type": "minecraft:passthrough"}),
                        rule(random_block("sand", 0.5), state("suspicious_sand"), block_entity_modifier={"type": "minecraft:append_loot", "loot_table": "t:archaeology/x"}),
                    ],
                )
            ]
        },
        "capped": {
            "processors": [
                proc("capped", limit=5, delegate=proc("rule", rules=[rule(random_block("gravel", 0.8), state("suspicious_gravel"), block_entity_modifier={"type": "minecraft:append_loot", "loot_table": "t:archaeology/y"})])),
                proc("capped", limit={"type": "minecraft:uniform", "min_inclusive": 2, "max_inclusive": 6}, delegate=proc("rule", rules=[rule(block("stone"), state("infested_stone"))])),
            ]
        },
        "capped_after_rot": {"processors": [proc("block_rot", integrity=0.6), proc("capped", limit=400, delegate=proc("block_rot", integrity=0.5)), proc("capped", limit=9, delegate=proc("blackstone_replace"))]},
        "gravity": {"processors": [proc("gravity", heightmap="OCEAN_FLOOR_WG", offset=-2)]},
        "gravity_default": {"processors": [proc("gravity")]},
        "protected": {"processors": [proc("protected_blocks", value="#t:soil"), proc("protected_blocks", value="minecraft:water")]},
        "lava": {"processors": [proc("lava_submerged_block")]},
        "blackstone": {"processors": [proc("blackstone_replace")]},
        "block_age": {"processors": [proc("block_age", mossiness=0.3)]},
        "jigsaw_replacement": {"processors": [proc("jigsaw_replacement")]},
        "nop": {"processors": [proc("nop")]},
    }


def pools():
    h = [(single("hall"), 3), (single("stair"), 2)]
    r = [(single("room_a"), 2), (single("room_b", processors=[proc("block_rot", integrity=0.9)]), 2), (single("cross", processors={"processors": [proc("blackstone_replace")]}), 1), (single("two_palettes"), 1)]
    return {
        "start": pool((single("cross"), 1)),
        "start_mixed": pool((single("room_a"), 1), (single("two_palettes"), 2), (single("stair"), 1)),
        "halls": pool(*h, fallback="t:caps"),
        "rooms": pool(*r, fallback="t:caps"),
        "caps": pool((single("cap", kind="legacy_single"), 1)),
        "towers": pool((single("tower"), 2), (single("tower_east"), 2), (EMPTY, 1)),
        "deco": pool((single("deco"), 1), (single("deco_tall"), 1), (EMPTY, 1)),
        "streets": pool((single("street", projection="terrain_matching", kind="legacy_single", processors="t:rule"), 4), (EMPTY, 1)),
        "houses": pool(
            (single("house"), 2),
            (single("house_tall"), 1),
            (single("shed", projection="terrain_matching"), 1),
            ({"element_type": "minecraft:list_pool_element", "projection": "rigid", "elements": [single("shed", projection="terrain_matching", override_liquid_settings="ignore_waterlogging"), single("house"), EMPTY]}, 2),
            (feature(), 1),
        ),
        "tall_inside": pool((single("tower"), 1), (EMPTY, 1)),
        "village_start": pool((single("street", projection="terrain_matching", kind="legacy_single"), 1)),
        "empty_start": pool((EMPTY, 1)),
        "maybe_empty": pool((EMPTY, 1), (single("cross"), 1)),
        "features": pool((feature(), 3), (feature("terrain_matching"), 1)),
        "alias_start": pool((single("alias_cross"), 1)),
        "none": pool(),
    }


def structure(start, size, **kw):
    out = {
        "type": "minecraft:jigsaw",
        "biomes": "#t:anywhere",
        "spawn_overrides": {},
        "step": "surface_structures",
        "start_pool": f"t:{start}",
        "size": size,
        "start_height": {"absolute": 0},
        "use_expansion_hack": False,
        "max_distance_from_center": 80,
        "project_start_to_heightmap": "WORLD_SURFACE_WG",
    }
    out.update(kw)
    return {k: v for k, v in out.items() if v is not None}


def structures():
    uniform = {"type": "minecraft:uniform", "min_inclusive": {"above_bottom": 0}, "max_inclusive": {"absolute": 60}}
    return {
        "depth": structure("start", 3, terrain_adaptation="beard_box"),
        "deep": structure("start_mixed", 6, terrain_adaptation="beard_thin"),
        "flat_zero": structure("start", 0),
        "start_jigsaw": structure("start_mixed", 4, start_jigsaw_name="t:door", project_start_to_heightmap="OCEAN_FLOOR_WG", start_height={"absolute": 5}),
        "bad_jigsaw": structure("start", 4, start_jigsaw_name="t:nope"),
        "expansion": structure("village_start", 5, use_expansion_hack=True),
        "village": structure("village_start", 6, liquid_settings="ignore_waterlogging"),
        "village_empty": structure("maybe_empty", 2),
        "empty_start": structure("empty_start", 2),
        "padding": structure("start", 6, project_start_to_heightmap=None, start_height=uniform, dimension_padding={"bottom": 20, "top": 30}, terrain_adaptation="encapsulate"),
        "padding_one": structure("start", 6, project_start_to_heightmap=None, start_height={"below_top": 40}, dimension_padding=36),
        "bad_padding": structure("start", 6, project_start_to_heightmap=None, start_height={"below_top": 3}, dimension_padding=20),
        "distance": structure("start", 7, max_distance_from_center={"horizontal": 24, "vertical": 5}, terrain_adaptation="bury"),
        "distance_h": structure("start", 5, max_distance_from_center={"horizontal": 40}),
        "features": structure("features", 2),
        "alias": structure(
            "alias/start",
            5,
            pool_aliases=[
                {"type": "minecraft:direct", "alias": "t:alias/start", "target": "t:start_mixed"},
                {"type": "minecraft:random", "alias": "t:halls", "targets": [{"data": "t:halls", "weight": 1}, {"data": "t:rooms", "weight": 1}, {"data": "t:caps", "weight": 1}]},
                {
                    "type": "minecraft:random_group",
                    "groups": [
                        {"data": [{"type": "minecraft:direct", "alias": "t:deco", "target": "t:tall_inside"}], "weight": 1},
                        {
                            "data": [
                                {"type": "minecraft:random", "alias": "t:deco", "targets": [{"data": "t:features", "weight": 60}, {"data": "minecraft:empty", "weight": 10}]},
                                {"type": "minecraft:direct", "alias": "t:towers", "target": "t:deco"},
                            ],
                            "weight": 2,
                        },
                    ],
                },
            ],
        ),
        "desert_only": structure("start", 2, biomes=["minecraft:desert"]),
    }


def spread(spacing, separation, salt, **kw):
    return {"type": "minecraft:random_spread", "spacing": spacing, "separation": separation, "salt": salt, **kw}


def structure_sets():
    def one(name, placement):
        return {"structures": [{"structure": f"t:{name}", "weight": 1}], "placement": placement}

    out = {
        "linear": one("depth", spread(8, 3, 1234)),
        "triangular": one("depth", spread(9, 2, 77, spread_type="triangular", locate_offset=[8, 0, 8])),
        "big_salt": one("depth", spread(10, 8, 289841984189, spread_type="triangular")),
        "exclusion": one("depth", spread(5, 1, 99, exclusion_zone={"other_set": "t:linear", "chunk_count": 3})),
        "origin": one("depth", {"type": "minecraft:dimension_origin"}),
        "rings": one("depth", {"type": "minecraft:concentric_rings", "salt": 0, "distance": 12, "spread": 4, "count": 40, "preferred_biomes": ["minecraft:desert"], "frequency": 0.8}),
        "weighted": {
            "structures": [{"structure": "t:depth", "weight": 1}, {"structure": "t:desert_only", "weight": 2}, {"structure": "t:village_empty", "weight": 3}],
            "placement": spread(4, 1, 5),
        },
    }
    for i, m in enumerate(("default", "legacy_type_1", "legacy_type_2", "legacy_type_3")):
        out[f"freq_{m}"] = one("depth", spread(3, 1, 500 + i, frequency=0.35, frequency_reduction_method=m))
    return out


def tags():
    stairs = ["minecraft:oak_stairs", "minecraft:stone_brick_stairs", "minecraft:cobblestone_stairs"]
    slabs = ["minecraft:stone_slab", "minecraft:stone_brick_slab", "minecraft:smooth_stone_slab", "minecraft:oak_slab"]
    walls = ["minecraft:cobblestone_wall", "minecraft:stone_brick_wall", "minecraft:mossy_cobblestone_wall"]
    return {
        # block_age 认的是原版标签；只写模板里用到的方块，它们在原版标签里本来就有
        "minecraft:block/stairs": stairs,
        "minecraft:block/slabs": slabs,
        "minecraft:block/walls": walls,
        "t:block/stairs": stairs,
        "t:block/walls": ["#t:cobble_walls", "minecraft:stone_brick_wall", {"id": "nobody:missing", "required": False}],
        "t:block/cobble_walls": ["minecraft:cobblestone_wall", "minecraft:mossy_cobblestone_wall"],
        "t:block/soil": ["minecraft:dirt", "minecraft:grass_block"],
        "t:worldgen/biome/anywhere": ["minecraft:plains", "minecraft:forest", "minecraft:ocean"],
    }


def main(out):
    if os.path.isdir(out):
        shutil.rmtree(os.path.join(out, "data"), ignore_errors=True)
    data = os.path.join(out, "data", NS)
    for name, tpl in templates().items():
        tpl.write(os.path.join(data, "structure", name + ".nbt"))

    def dump(path, value):
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w", encoding="utf-8", newline="\n") as f:
            json.dump(value, f, ensure_ascii=False, indent=1)
            f.write("\n")

    dump(os.path.join(out, "pack.mcmeta"), {"pack": {"description": "rmc structure tests", "min_format": 121, "max_format": 121}})
    p = pools()
    # 别名的起始池：名字本身也要登记（start_pool 引用的必须存在）
    del p["alias_start"]
    p["alias/start"] = pool((single("cap"), 1))
    for kind, items in (("template_pool", p), ("processor_list", processor_lists()), ("structure", structures()), ("structure_set", structure_sets())):
        for name, value in items.items():
            dump(os.path.join(data, "worldgen", kind, name + ".json"), value)
    for path, values in tags().items():
        ns, _, rest = path.partition(":")
        dump(os.path.join(out, "data", ns, "tags", rest + ".json"), {"values": values})
    # 原版里也有、内容一样的两个空文件：不带官方 jar 单独加载这个包时要用
    dump(os.path.join(out, "data", "minecraft", "worldgen", "template_pool", "empty.json"), {"elements": [], "fallback": "minecraft:empty"})
    dump(os.path.join(out, "data", "minecraft", "worldgen", "processor_list", "empty.json"), {"processors": []})


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("用法：python make_pack.py <输出目录>")
    main(sys.argv[1])
