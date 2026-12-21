package modelref;

import dev.engine_room.flywheel.api.visualization.VisualizerRegistry;
import dev.engine_room.flywheel.lib.model.baked.PartialModel;
import java.lang.reflect.Field;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import java.util.TreeSet;
import net.minecraft.client.Minecraft;
import net.minecraft.client.renderer.block.model.BakedQuad;
import net.minecraft.client.renderer.blockentity.BlockEntityRenderDispatcher;
import net.minecraft.client.renderer.entity.EntityRenderDispatcher;
import net.minecraft.client.resources.model.BakedModel;
import net.minecraft.core.Direction;
import net.minecraft.core.Registry;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.util.RandomSource;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.entity.BlockEntityType;
import net.minecraft.world.level.block.state.BlockState;
import net.neoforged.neoforge.client.extensions.common.IClientItemExtensions;
import net.neoforged.neoforge.client.model.data.ModelData;

/**
 * 第 0 步：自动清点。-Dmodelref.ns=create（默认）。写出：
 * - facts.json：方块/状态/形状/物品/创造栏（格式同食物导出的 Dump，A 的导出脚本能直接读）
 * - inventory.json：每个方块用的烘焙模型类、方块实体渲染器 / Flywheel 视觉、实体渲染器、物品自定义渲染、
 *   全部 PartialModel（零件模型）、SpriteShift（贴图位移 / 连接贴图）、声音、粒子、菜单、流体。
 */
final class InventoryDump {
    private InventoryDump() {}

    static final String NS = System.getProperty("modelref.ns", "create");

    static boolean ours(ResourceLocation id) {
        return id.getNamespace().equals(NS);
    }

    static String cls(Object o) {
        return o == null ? null : o.getClass().getName();
    }

    @SuppressWarnings("unchecked")
    static <T> T field(Class<?> c, Object obj, String name) throws Exception {
        Field f = c.getDeclaredField(name);
        f.setAccessible(true);
        return (T) f.get(obj);
    }

    static void run(Path out) throws Exception {
        Minecraft mc = Minecraft.getInstance();
        Files.createDirectories(out);
        Facts.NS = java.util.Set.of(NS);
        Facts.dump(mc.getSingleplayerServer(), out.resolve("facts.json"));

        Map<String, Object> top = Json.obj();
        top.put("namespace", NS);

        // ---- 方块实体：渲染器、视觉 ----
        BlockEntityRenderDispatcher bed = mc.getBlockEntityRenderDispatcher();
        Map<BlockEntityType<?>, Object> bers = field(BlockEntityRenderDispatcher.class, bed, "renderers");
        Map<String, Object> bes = new TreeMap<>();
        for (BlockEntityType<?> t : BuiltInRegistries.BLOCK_ENTITY_TYPE) {
            ResourceLocation id = BuiltInRegistries.BLOCK_ENTITY_TYPE.getKey(t);
            if (!ours(id)) continue;
            Map<String, Object> o = Json.obj();
            o.put("renderer", cls(bers.get(t)));
            Object vis = null;
            try { vis = VisualizerRegistry.getVisualizer(t); } catch (Throwable ignored) {}
            o.put("visualizer", cls(vis));
            List<Object> blocks = Json.arr();
            for (Block b : BuiltInRegistries.BLOCK) if (t.isValid(b.defaultBlockState())) blocks.add(BuiltInRegistries.BLOCK.getKey(b).toString());
            o.put("blocks", blocks);
            bes.put(id.toString(), o);
        }
        top.put("block_entities", bes);

        // ---- 方块：烘焙模型类（区分普通 JSON 模型和 Create 自己包的：连接贴图、铜壳、齿轮箱……） ----
        Map<String, Object> blocks = new TreeMap<>();
        for (Block b : BuiltInRegistries.BLOCK) {
            ResourceLocation id = BuiltInRegistries.BLOCK.getKey(b);
            if (!ours(id)) continue;
            TreeMap<String, Integer> models = new TreeMap<>();
            for (BlockState s : b.getStateDefinition().getPossibleStates())
                models.merge(cls(mc.getBlockRenderer().getBlockModel(s)), 1, Integer::sum);
            Map<String, Object> o = Json.obj();
            o.put("states", b.getStateDefinition().getPossibleStates().size());
            o.put("render_shape", b.defaultBlockState().getRenderShape().name());
            o.put("model_classes", models);
            blocks.put(id.toString(), o);
        }
        top.put("blocks", blocks);
        top.put("chunk_vs_json", chunkVsJson(mc));

        // ---- 物品：模型类、自定义渲染（BEWLR） ----
        Map<String, Object> items = new TreeMap<>();
        for (Item it : BuiltInRegistries.ITEM) {
            ResourceLocation id = BuiltInRegistries.ITEM.getKey(it);
            if (!ours(id)) continue;
            ItemStack st = new ItemStack(it);
            Map<String, Object> o = Json.obj();
            o.put("model_class", cls(mc.getItemRenderer().getModel(st, null, null, 0)));
            Object r = null;
            try { r = IClientItemExtensions.of(st).getCustomRenderer(); } catch (Throwable ignored) {}
            String rc = cls(r);
            o.put("custom_renderer", rc != null && rc.startsWith("net.minecraft.") ? null : rc);
            o.put("class", cls(it));
            items.put(id.toString(), o);
        }
        top.put("items", items);

        // ---- 实体 ----
        EntityRenderDispatcher erd = mc.getEntityRenderDispatcher();
        Map<Object, Object> ers = field(EntityRenderDispatcher.class, erd, "renderers");
        Map<String, Object> ents = new TreeMap<>();
        for (var t : BuiltInRegistries.ENTITY_TYPE) {
            ResourceLocation id = BuiltInRegistries.ENTITY_TYPE.getKey(t);
            if (!ours(id)) continue;
            Map<String, Object> o = Json.obj();
            o.put("renderer", cls(ers.get(t)));
            Object vis = null;
            try { vis = VisualizerRegistry.getVisualizer(t); } catch (Throwable ignored) {}
            o.put("visualizer", cls(vis));
            o.put("size", List.of(t.getWidth(), t.getHeight()));
            ents.put(id.toString(), o);
        }
        top.put("entities", ents);

        // ---- 零件模型（PartialModel.ALL） ----
        Map<ResourceLocation, PartialModel> all = field(PartialModel.class, null, "ALL");
        Map<String, Object> partials = new TreeMap<>();
        RandomSource rnd = RandomSource.create(42);
        for (var e : all.entrySet()) {
            BakedModel m = e.getValue().get();
            Map<String, Object> o = Json.obj();
            int quads = 0;
            TreeSet<String> sprites = new TreeSet<>();
            if (m != null) {
                List<Direction> sides = new ArrayList<>(List.of(Direction.values()));
                sides.add(null);
                for (Direction d : sides) {
                    for (BakedQuad q : m.getQuads(null, d, rnd, ModelData.EMPTY, null)) {
                        quads++;
                        sprites.add(q.getSprite().contents().name().toString());
                    }
                }
            }
            o.put("quads", quads);
            o.put("sprites", new ArrayList<>(sprites));
            o.put("model_class", cls(m));
            partials.put(e.getKey().toString(), o);
        }
        top.put("partials", partials);

        // ---- 贴图位移：SpriteShifter（滚动/换图）和 CTSpriteShifter（连接贴图） ----
        Map<String, Object> shifts = new TreeMap<>();
        Map<String, Object> plain = field(net.createmod.catnip.render.SpriteShifter.class, null, "ENTRY_CACHE");
        for (var e : plain.entrySet()) shifts.put(e.getKey(), shift(e.getValue(), null));
        Map<String, Object> ct = field(com.simibubi.create.foundation.block.connected.CTSpriteShifter.class, null, "ENTRY_CACHE");
        for (var e : ct.entrySet()) {
            var c = (com.simibubi.create.foundation.block.connected.CTSpriteShiftEntry) e.getValue();
            shifts.put(e.getKey(), shift(c, c.getType()));
        }
        top.put("sprite_shifts", shifts);

        top.put("sounds", ids(BuiltInRegistries.SOUND_EVENT));
        top.put("particles", ids(BuiltInRegistries.PARTICLE_TYPE));
        top.put("menus", ids(BuiltInRegistries.MENU));
        top.put("fluids", ids(BuiltInRegistries.FLUID));
        top.put("recipe_types", ids(BuiltInRegistries.RECIPE_TYPE));
        Files.writeString(out.resolve("inventory.json"), Json.write(top));
    }

    /**
     * 区块网格里实际画什么 vs JSON 模型：Create 好些方块套了一层包装模型（BracketedKineticBlockModel 在世界里只画支架，
     * 转动的部分全交给方块实体渲染器；CTModel 换连接贴图；管道/桌布/储罐/铁轨按方块实体数据拼……），光看 JSON 会多画或少画。
     * 做法：把每个状态单独放进客户端世界（建方块实体），照 SectionCompiler 取 getModelData → getRenderTypes → getQuads，
     * 和“虚拟”数据（VirtualRenderHelper.VIRTUAL_DATA，包装模型会退回 JSON 那份）比面数。只列不一样的状态。
     */
    static Map<String, Object> chunkVsJson(Minecraft mc) {
        var level = mc.level;
        net.minecraft.core.BlockPos pos = mc.player.blockPosition().offset(3, 4, 3);
        RandomSource rnd = RandomSource.create();
        Map<String, Object> out = new TreeMap<>();
        for (Block b : BuiltInRegistries.BLOCK) {
            ResourceLocation id = BuiltInRegistries.BLOCK.getKey(b);
            if (!ours(id)) continue;
            List<Object> rows = Json.arr();
            for (BlockState s : b.getStateDefinition().getPossibleStates()) {
                if (s.getRenderShape() != net.minecraft.world.level.block.RenderShape.MODEL) continue;
                BakedModel m = mc.getBlockRenderer().getBlockModel(s);
                int json = count(m, s, rnd, net.createmod.ponder.render.VirtualRenderHelper.VIRTUAL_DATA);
                int chunk;
                String err = null;
                try {
                    level.setBlock(pos, s, 0);
                    var be = level.getBlockEntity(pos);
                    ModelData d = be != null ? be.getModelData() : ModelData.EMPTY;
                    d = m.getModelData(level, pos, s, d);
                    chunk = 0;
                    for (var rt : m.getRenderTypes(s, rnd, d)) chunk += countRt(m, s, rnd, d, rt);
                } catch (Throwable t) {
                    chunk = -1;
                    err = t.toString();
                }
                if (chunk == json) continue;
                Map<String, Object> r = Json.obj();
                r.put("state", stateKey(s));
                r.put("json", json);
                r.put("chunk", chunk);
                if (err != null) r.put("error", err);
                rows.add(r);
            }
            level.setBlock(pos, net.minecraft.world.level.block.Blocks.AIR.defaultBlockState(), 0);
            if (!rows.isEmpty()) {
                Map<String, Object> o = Json.obj();
                o.put("model_class", cls(mc.getBlockRenderer().getBlockModel(b.defaultBlockState())));
                o.put("differs", rows.size());
                o.put("of", b.getStateDefinition().getPossibleStates().size());
                o.put("rows", rows.size() > 8 ? rows.subList(0, 8) : rows);
                out.put(id.toString(), o);
            }
        }
        return out;
    }

    static int count(BakedModel m, BlockState s, RandomSource rnd, ModelData d) {
        int n = 0;
        for (Direction dir : Direction.values()) { rnd.setSeed(42); n += m.getQuads(s, dir, rnd, d, null).size(); }
        rnd.setSeed(42);
        return n + m.getQuads(s, null, rnd, d, null).size();
    }

    static int countRt(BakedModel m, BlockState s, RandomSource rnd, ModelData d, net.minecraft.client.renderer.RenderType rt) {
        int n = 0;
        for (Direction dir : Direction.values()) { rnd.setSeed(42); n += m.getQuads(s, dir, rnd, d, rt).size(); }
        rnd.setSeed(42);
        return n + m.getQuads(s, null, rnd, d, rt).size();
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    static String stateKey(BlockState s) {
        StringBuilder sb = new StringBuilder();
        for (net.minecraft.world.level.block.state.properties.Property p : s.getProperties()) {
            if (sb.length() > 0) sb.append(',');
            sb.append(p.getName()).append('=').append(p.getName(s.getValue(p)));
        }
        return sb.toString();
    }

    static Map<String, Object> shift(Object entry, com.simibubi.create.foundation.block.connected.CTType type) {
        var s = (net.createmod.catnip.render.SpriteShiftEntry) entry;
        Map<String, Object> o = Json.obj();
        o.put("from", String.valueOf(s.getOriginalResourceLocation()));
        o.put("to", String.valueOf(s.getTargetResourceLocation()));
        if (type != null) {
            o.put("ct_type", String.valueOf(type.getId()));
            o.put("sheet", type.getSheetSize());
        }
        return o;
    }

    static <T> List<Object> ids(Registry<T> reg) {
        List<Object> l = Json.arr();
        for (T t : reg) {
            ResourceLocation id = reg.getKey(t);
            if (id != null && ours(id)) l.add(id.toString());
        }
        l.sort(null);
        return l;
    }
}
