package modelref;

import com.simibubi.create.foundation.block.connected.CTModel;
import com.simibubi.create.foundation.block.connected.CTSpriteShiftEntry;
import com.simibubi.create.foundation.block.connected.ConnectedTextureBehaviour;
import java.lang.reflect.Field;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import net.minecraft.client.Minecraft;
import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.client.renderer.block.model.BakedQuad;
import net.minecraft.client.renderer.texture.TextureAtlasSprite;
import net.minecraft.client.resources.model.BakedModel;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.util.RandomSource;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.neoforged.neoforge.client.model.data.ModelData;

/**
 * C2 连接贴图（CTModel）取证。每个用 CTModel 的方块：
 * - 规则表：behaviour 类、每个面每张原贴图对应哪条 CTSpriteShiftEntry（类型、贴图表格数）
 * - 场景实测：单放 / 沿 x、y、z 一排 3 个 / 3×3×3，每个方块每个外露面画出来用的是连接贴图表的第几格（列, 行）
 * 方块状态：默认 + 每个属性换一遍（BerDump.pickStates 同样的挑法，最多 8 个）。
 */
final class CtDump {
    private CtDump() {}

    static final String NS = System.getProperty("modelref.ns", "create");

    static void run(Path out) throws Exception {
        Minecraft mc = Minecraft.getInstance();
        ClientLevel level = mc.level;
        Files.createDirectories(out);
        BlockPos o = mc.player.blockPosition().offset(6, 6, 6);
        RandomSource rnd = RandomSource.create();
        Field bf = CTModel.class.getDeclaredField("behaviour");
        bf.setAccessible(true);
        Map<String, Object> all = new TreeMap<>();
        for (Block b : BuiltInRegistries.BLOCK) {
            ResourceLocation id = BuiltInRegistries.BLOCK.getKey(b);
            if (!id.getNamespace().equals(NS)) continue;
            if (!(mc.getBlockRenderer().getBlockModel(b.defaultBlockState()) instanceof CTModel)) continue;
            Map<String, Object> bo = Json.obj();
            List<BlockState> states = BerDump.pickStates(b);
            if (states.size() > 8) states = states.subList(0, 8);
            List<Object> srows = Json.arr();
            for (BlockState s : states) {
                BakedModel m = mc.getBlockRenderer().getBlockModel(s);
                if (!(m instanceof CTModel)) continue;
                ConnectedTextureBehaviour beh = (ConnectedTextureBehaviour) bf.get(m);
                Map<String, Object> so = Json.obj();
                so.put("state", BerDump.stateKey(s));
                so.put("behaviour", beh.getClass().getName());
                // 规则：每个面、每张原贴图 → 连接贴图条目
                Map<String, Object> rules = new TreeMap<>();
                for (Direction d : SIDES) {
                    List<Object> l = Json.arr();
                    for (BakedQuad q : quads(m, s, d, rnd, net.createmod.ponder.render.VirtualRenderHelper.VIRTUAL_DATA)) {
                        CTSpriteShiftEntry e = beh.getShift(s, rnd, q.getDirection(), q.getSprite());
                        if (e == null) continue;
                        Map<String, Object> r = Json.obj();
                        r.put("quad_dir", q.getDirection().getName());
                        r.put("sprite", q.getSprite().contents().name().toString());
                        r.put("target", e.getTargetResourceLocation().toString());
                        r.put("ct_type", e.getType().getId().toString());
                        r.put("sheet", e.getType().getSheetSize());
                        if (!l.contains(r)) l.add(r);
                    }
                    if (!l.isEmpty()) rules.put(d == null ? "none" : d.getName(), l);
                }
                so.put("rules", rules);
                // 场景
                Map<String, Object> sc = Json.obj();
                sc.put("single", scene(mc, level, s, m, o, new int[][] {{0, 0, 0}}, rnd));
                sc.put("line_x", scene(mc, level, s, m, o, new int[][] {{-1, 0, 0}, {0, 0, 0}, {1, 0, 0}}, rnd));
                sc.put("line_y", scene(mc, level, s, m, o, new int[][] {{0, -1, 0}, {0, 0, 0}, {0, 1, 0}}, rnd));
                sc.put("line_z", scene(mc, level, s, m, o, new int[][] {{0, 0, -1}, {0, 0, 0}, {0, 0, 1}}, rnd));
                List<int[]> cube = new ArrayList<>();
                for (int x = -1; x <= 1; x++) for (int y = -1; y <= 1; y++) for (int z = -1; z <= 1; z++) cube.add(new int[] {x, y, z});
                sc.put("cube3", scene(mc, level, s, m, o, cube.toArray(new int[0][]), rnd));
                so.put("scenes", sc);
                srows.add(so);
            }
            bo.put("states", srows);
            all.put(id.toString(), bo);
        }
        Map<String, Object> top = Json.obj();
        top.put("note", "scenes：每个方块（相对中心的格子）× 外露的面 → 画出来的每个面 [原贴图, 连接贴图, 列, 行]；列/行 = 面的最小像素 ÷ (贴图宽 ÷ 表格数)，没换图的面不记。"
            + " 规则来源：ConnectedTextureBehaviour.getShift / CTType.getTextureIndex（源码 foundation/block/connected/）。");
        top.put("blocks", all);
        Files.writeString(out.resolve("ct.json"), Json.write(top));
    }

    static final Direction[] SIDES = {Direction.DOWN, Direction.UP, Direction.NORTH, Direction.SOUTH, Direction.WEST, Direction.EAST, null};

    static List<BakedQuad> quads(BakedModel m, BlockState s, Direction d, RandomSource rnd, ModelData data) {
        rnd.setSeed(42);
        return m.getQuads(s, d, rnd, data, null);
    }

    @SuppressWarnings("unchecked")
    static Map<String, Object> scene(Minecraft mc, ClientLevel level, BlockState s, BakedModel m, BlockPos o, int[][] cells, RandomSource rnd) {
        for (int x = -2; x <= 2; x++) for (int y = -2; y <= 2; y++) for (int z = -2; z <= 2; z++) level.setBlock(o.offset(x, y, z), Blocks.AIR.defaultBlockState(), 0);
        for (int[] c : cells) level.setBlock(o.offset(c[0], c[1], c[2]), s, 0);
        Map<String, Object> out = new TreeMap<>();
        for (int[] c : cells) {
            BlockPos p = o.offset(c[0], c[1], c[2]);
            ModelData data = m.getModelData(level, p, s, ModelData.EMPTY);
            for (Direction d : SIDES) {
                // 有 cullface 的面：那边是同种方块就会被剔掉，不记；没 cullface 的（null 组）都记，键里写面朝向
                if (d != null && level.getBlockState(p.relative(d)).is(s.getBlock())) continue;
                List<BakedQuad> orig = quads(m, s, d, rnd, net.createmod.ponder.render.VirtualRenderHelper.VIRTUAL_DATA);
                List<BakedQuad> drawn = quads(m, s, d, rnd, data);
                for (int i = 0; i < Math.min(orig.size(), drawn.size()); i++) {
                    List<Object> faces = Json.arr();
                    TextureAtlasSprite os = orig.get(i).getSprite();
                    float[] uv = minUv(drawn.get(i));
                    TextureAtlasSprite ds = Capture.spriteAt(uv[0] + 1e-5f, uv[1] + 1e-5f);
                    if (ds == null || ds == os) continue;
                    float[] px = Capture.pixel(ds, uv[0], uv[1]);
                    int sheet = sheetOf(os, ds);
                    float tile = ds.contents().width() / (float) sheet;
                    faces.add(List.of(os.contents().name().toString(), ds.contents().name().toString(), (int) Math.floor(px[0] / tile + 1e-3), (int) Math.floor(px[1] / tile + 1e-3)));
                    String key = c[0] + "," + c[1] + "," + c[2] + " " + (d == null ? "none:" + drawn.get(i).getDirection().getName() : drawn.get(i).getDirection().getName());
                    ((List<Object>) out.computeIfAbsent(key, k -> Json.arr())).addAll(faces);
                }
            }
        }
        for (int[] c : cells) level.setBlock(o.offset(c[0], c[1], c[2]), Blocks.AIR.defaultBlockState(), 0);
        return out;
    }

    static float[] minUv(BakedQuad q) {
        int[] v = q.getVertices();
        int stride = v.length / 4;
        float u = Float.MAX_VALUE, w = Float.MAX_VALUE;
        for (int i = 0; i < 4; i++) {
            u = Math.min(u, Float.intBitsToFloat(v[i * stride + 4]));
            w = Math.min(w, Float.intBitsToFloat(v[i * stride + 5]));
        }
        return new float[] {u, w};
    }

    /** 连接贴图表的格数：从缓存的条目里找 原贴图→这张表 的那条。 */
    @SuppressWarnings("unchecked")
    static int sheetOf(TextureAtlasSprite from, TextureAtlasSprite to) {
        try {
            Field f = com.simibubi.create.foundation.block.connected.CTSpriteShifter.class.getDeclaredField("ENTRY_CACHE");
            f.setAccessible(true);
            for (Object o : ((Map<String, Object>) f.get(null)).values()) {
                CTSpriteShiftEntry e = (CTSpriteShiftEntry) o;
                if (e.getTarget() == to) return e.getType().getSheetSize();
            }
        } catch (Exception ignored) {}
        return 1;
    }
}
