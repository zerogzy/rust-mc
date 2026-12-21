package modelref;

import com.mojang.blaze3d.vertex.PoseStack;
import com.simibubi.create.content.kinetics.base.KineticBlockEntity;
import dev.engine_room.flywheel.api.backend.BackendManager;
import dev.engine_room.flywheel.lib.model.baked.PartialModel;
import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.IdentityHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import java.util.TreeSet;
import net.createmod.catnip.animation.AnimationTickHolder;
import net.createmod.catnip.render.SuperByteBuffer;
import net.createmod.catnip.render.SuperByteBufferCache;
import net.minecraft.client.DeltaTracker;
import net.minecraft.client.Minecraft;
import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.client.renderer.RenderType;
import net.minecraft.client.renderer.blockentity.BlockEntityRenderer;
import net.minecraft.client.renderer.texture.OverlayTexture;
import net.minecraft.client.renderer.texture.TextureAtlasSprite;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.EntityBlock;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.entity.BlockEntityType;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.Property;
import org.apache.commons.lang3.tuple.Pair;

/**
 * C3：方块实体渲染器通用取证。-Dmodelref.ns=create，-Dmodelref.only=类型1,类型2（不给就全部）。
 * 每个有渲染器的方块实体类型 × 挑出来的方块状态 × 转速 × 时刻：
 *   清空 SuperByteBufferCache → 让原版渲染器画（截顶点）→ 读缓存，知道这一帧用了哪些零件（键就是名字：PartialModel / 方块状态 / 方向+零件）
 *   → 每个零件不加变换画一遍当模板 → 在截下的顶点里逐段匹配模板、拟合 3×4 矩阵、算贴图换图和 UV 偏移。
 * 匹配不上的顶点（物品、流体、文字等不走零件缓存的东西）记成 other 段，带贴图名和层，不算错。
 * 只覆盖“默认方块实体数据 + 转速 + 时间”能驱动的动画；机器的状态机（压机行程、机械臂角度……）在 C7 逐台写。
 * 前提：flywheel-client.toml 的 backend = "flywheel:off"（不然动力方块的渲染器直接不画，交给 Flywheel）。
 */
final class BerDump {
    private BerDump() {}

    static final String NS = System.getProperty("modelref.ns", "create");
    static final Set<String> ONLY = System.getProperty("modelref.only", "").isEmpty() ? Set.of() : Set.of(System.getProperty("modelref.only").split(","));
    static final float[] RPMS = {0, 32, -96};
    static final float[][] TIMES = {{0, 0}, {13, 0.5f}};
    static final int MAX_STATES = 24;
    static final int FULL_LIGHT = 0xF000F0;

    static Minecraft mc;
    static ClientLevel level;
    static List<String> spriteTable;
    static Map<Object, String> compartmentNames;

    static void run(Path out) throws Exception {
        mc = Minecraft.getInstance();
        level = mc.level;
        Files.createDirectories(out);
        com.mojang.blaze3d.platform.Lighting.setupLevel();
        compartmentNames = compartmentNames();
        Map<String, Object> index = Json.obj();
        index.put("flywheel_backend_on", BackendManager.isBackendOn());
        if (BackendManager.isBackendOn()) throw new IllegalStateException("Flywheel 后端开着：动力方块渲染器不会画。把 flywheel-client.toml 的 backend 改成 flywheel:off");
        BlockPos pos = mc.player.blockPosition().offset(2, 3, 2);
        Map<String, Object> summary = new TreeMap<>();
        for (BlockEntityType<?> t : BuiltInRegistries.BLOCK_ENTITY_TYPE) {
            ResourceLocation id = BuiltInRegistries.BLOCK_ENTITY_TYPE.getKey(t);
            if (!id.getNamespace().equals(NS)) continue;
            if (!ONLY.isEmpty() && !ONLY.contains(id.getPath())) continue;
            spriteTable = new ArrayList<>();
            Map<String, Object> file = Json.obj();
            file.put("type", id.toString());
            List<Object> frames = Json.arr();
            Map<String, Object> templates = new TreeMap<>();
            int ok = 0, bad = 0, otherVerts = 0, errors = 0;
            String renderer = null;
            for (Block b : BuiltInRegistries.BLOCK) {
                if (!t.isValid(b.defaultBlockState()) || !(b instanceof EntityBlock eb)) continue;
                for (BlockState s : pickStates(b)) {
                    BlockEntity probe = eb.newBlockEntity(pos, s);
                    boolean kinetic = probe instanceof KineticBlockEntity;
                    for (float rpm : kinetic ? RPMS : new float[] {0}) {
                        for (float[] tm : kinetic ? TIMES : new float[][] {TIMES[1]}) {
                            Map<String, Object> f = Json.obj();
                            f.put("block", BuiltInRegistries.BLOCK.getKey(b).toString());
                            f.put("state", stateKey(s));
                            if (kinetic) f.put("rpm", rpm);
                            f.put("ticks", (int) tm[0]);
                            f.put("partial", tm[1]);
                            try {
                                BlockEntity be = eb.newBlockEntity(pos, s);
                                if (be == null) { f.put("no_block_entity", true); frames.add(f); continue; }
                                be.setLevel(level);
                                if (be instanceof KineticBlockEntity k) k.setSpeed(rpm);
                                setTime((int) tm[0], tm[1]);
                                BlockEntityRenderer<BlockEntity> r = mc.getBlockEntityRenderDispatcher().getRenderer(be);
                                if (r == null) { f.put("renderer", null); frames.add(f); continue; }
                                renderer = r.getClass().getName();
                                SuperByteBufferCache.getInstance().invalidate();
                                Capture cap = new Capture();
                                r.render(be, tm[1], new PoseStack(), cap, FULL_LIGHT, OverlayTexture.NO_OVERLAY);
                                Map<String, List<Capture.V>> tpl = templatesNow(templates);
                                f.put("vertex_count", cap.verts.size());
                                List<Object> parts = split(cap.verts, tpl);
                                for (Object o : parts) {
                                    Map<?, ?> p = (Map<?, ?>) o;
                                    if ("other".equals(p.get("kind"))) otherVerts += (Integer) p.get("count");
                                    else if (Boolean.TRUE.equals(p.get("fit_ok"))) ok++;
                                    else bad++;
                                }
                                f.put("parts", parts);
                            } catch (Throwable e) {
                                f.put("error", e.toString());
                                errors++;
                            }
                            frames.add(f);
                        }
                    }
                }
            }
            file.put("renderer", renderer);
            file.put("rpms", RPMS);
            file.put("times", List.of(List.of(0, 0), List.of(13, 0.5)));
            file.put("light_passed_to_renderer", FULL_LIGHT);
            file.put("templates", templates);
            file.put("sprites", spriteTable);
            file.put("frames", frames);
            Files.writeString(out.resolve(id.getPath() + ".json"), Json.write(file));
            Map<String, Object> sm = Json.obj();
            sm.put("renderer", renderer);
            sm.put("frames", frames.size());
            sm.put("parts_ok", ok);
            sm.put("parts_bad_fit", bad);
            sm.put("other_vertices", otherVerts);
            sm.put("errors", errors);
            sm.put("templates", new ArrayList<>(templates.keySet()));
            summary.put(id.toString(), sm);
        }
        index.put("summary", summary);
        Files.writeString(out.resolve("_index.json"), Json.write(index));
    }

    /** 状态少就全要；多就要默认状态 + 每个属性单独换一遍值。 */
    static List<BlockState> pickStates(Block b) {
        List<BlockState> all = b.getStateDefinition().getPossibleStates();
        if (all.size() <= MAX_STATES) return all;
        LinkedHashSet<BlockState> out = new LinkedHashSet<>();
        BlockState d = b.defaultBlockState();
        out.add(d);
        for (Property<?> p : b.getStateDefinition().getProperties()) for (Object v : p.getPossibleValues()) out.add(with(d, p, v));
        return new ArrayList<>(out);
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    static BlockState with(BlockState s, Property p, Object v) {
        return s.setValue(p, (Comparable) v);
    }

    // ------------------------------------------------------------------ 零件模板

    /** 读缓存：这一帧用到的零件 → 不加变换画一遍。 */
    @SuppressWarnings("unchecked")
    static Map<String, List<Capture.V>> templatesNow(Map<String, Object> templatesOut) throws Exception {
        Field f = SuperByteBufferCache.class.getDeclaredField("caches");
        f.setAccessible(true);
        Map<Object, com.google.common.cache.Cache<Object, SuperByteBuffer>> caches = (Map<Object, com.google.common.cache.Cache<Object, SuperByteBuffer>>) f.get(SuperByteBufferCache.getInstance());
        Map<String, List<Capture.V>> out = new HashMap<>();
        for (var c : caches.entrySet()) {
            String comp = compartmentNames.getOrDefault(c.getKey(), "compartment@" + Integer.toHexString(System.identityHashCode(c.getKey())));
            for (var e : c.getValue().asMap().entrySet()) {
                String name = comp + " " + keyName(e.getKey());
                Capture cap = new Capture();
                e.getValue().renderInto(new PoseStack(), cap.getBuffer(RenderType.solid()));
                out.put(name, new ArrayList<>(cap.verts));
                if (!templatesOut.containsKey(name)) {
                    Map<String, Object> m = Json.obj();
                    m.put("vertex_count", cap.verts.size());
                    TreeSet<String> sp = new TreeSet<>();
                    for (Capture.V v : cap.verts) sp.add(String.valueOf(Capture.spriteName(Capture.spriteAt(v.u, v.v))));
                    m.put("sprites", new ArrayList<>(sp));
                    List<Object> bb = Json.arr();
                    float[] lo = {1e9f, 1e9f, 1e9f}, hi = {-1e9f, -1e9f, -1e9f};
                    for (Capture.V v : cap.verts) {
                        lo[0] = Math.min(lo[0], v.x); lo[1] = Math.min(lo[1], v.y); lo[2] = Math.min(lo[2], v.z);
                        hi[0] = Math.max(hi[0], v.x); hi[1] = Math.max(hi[1], v.y); hi[2] = Math.max(hi[2], v.z);
                    }
                    if (!cap.verts.isEmpty()) { bb.add(lo); bb.add(hi); }
                    m.put("bounds", bb);
                    templatesOut.put(name, m);
                }
            }
        }
        return out;
    }

    static String keyName(Object k) {
        if (k instanceof PartialModel pm) return pm.modelLocation().toString();
        if (k instanceof BlockState s) return BuiltInRegistries.BLOCK.getKey(s.getBlock()) + "[" + stateKey(s) + "]";
        if (k instanceof Pair<?, ?> p) return keyName(p.getRight()) + "@" + keyName(p.getLeft());
        if (k instanceof Direction d) return d.getName();
        return String.valueOf(k);
    }

    /** 各个类里的 static Compartment 字段 → 名字（CachedBuffers.PARTIAL、KineticBlockEntityRenderer.KINETIC_BLOCK……）。 */
    static Map<Object, String> compartmentNames() {
        Map<Object, String> m = new IdentityHashMap<>();
        List<String> classes = new ArrayList<>(List.of("net.createmod.catnip.render.CachedBuffers"));
        try (var z = new java.util.zip.ZipFile(Path.of("mods", "create-1.21.1-6.0.10.jar").toFile())) {
            z.stream().map(e -> e.getName()).filter(n -> n.endsWith(".class") && n.startsWith("com/simibubi/create/") && !n.contains("$"))
                .forEach(n -> classes.add(n.substring(0, n.length() - 6).replace('/', '.')));
        } catch (Exception ignored) {}
        for (String cn : classes) {
            try {
                Class<?> c = Class.forName(cn, false, BerDump.class.getClassLoader());
                if (!(cn.contains("Render") || cn.contains("Buffers") || cn.contains("Visual"))) continue;
                Class.forName(cn, true, BerDump.class.getClassLoader());
                for (Field f : c.getDeclaredFields()) {
                    if (!Modifier.isStatic(f.getModifiers()) || f.getType() != SuperByteBufferCache.Compartment.class) continue;
                    f.setAccessible(true);
                    m.put(f.get(null), c.getSimpleName() + "." + f.getName());
                }
            } catch (Throwable ignored) {}
        }
        return m;
    }

    // ------------------------------------------------------------------ 按零件切开

    /**
     * 后备模板：每个 PartialModel 的烘焙面，按原版 ItemRenderer.renderModelLists / PartialItemModelRenderer 的顺序
     * （6 个方向各 setSeed(42) 取一遍，最后 null）。物品渲染器、实体渲染器直接画烘焙模型、不走 SuperByteBufferCache 时靠它认零件。
     */
    static Map<String, List<Capture.V>> partialLib;

    @SuppressWarnings("unchecked")
    static Map<String, List<Capture.V>> partialLib() throws Exception {
        if (partialLib != null) return partialLib;
        partialLib = new HashMap<>();
        Field f = PartialModel.class.getDeclaredField("ALL");
        f.setAccessible(true);
        Map<ResourceLocation, PartialModel> all = (Map<ResourceLocation, PartialModel>) f.get(null);
        net.minecraft.util.RandomSource rnd = net.minecraft.util.RandomSource.create();
        PoseStack ps = new PoseStack();
        for (var e : all.entrySet()) {
            var m = e.getValue().get();
            if (m == null) continue;
            Capture cap = new Capture();
            var vc = cap.getBuffer(RenderType.solid());
            List<Direction> sides = new ArrayList<>(List.of(Direction.values()));
            sides.add(null);
            for (Direction d : sides) {
                rnd.setSeed(42L);
                for (var q : m.getQuads(null, d, rnd, net.neoforged.neoforge.client.model.data.ModelData.EMPTY, null))
                    vc.putBulkData(ps.last(), q, 1, 1, 1, 1, FULL_LIGHT, OverlayTexture.NO_OVERLAY);
            }
            if (!cap.verts.isEmpty()) partialLib.put("baked " + e.getKey(), cap.verts);
        }
        return partialLib;
    }

    static List<Object> split(List<Capture.V> verts, Map<String, List<Capture.V>> tpl) throws Exception {
        List<Object> out = Json.arr();
        // 先试这一帧缓存里的零件，再试零件模型库；长的模板先试（免得短模板吃掉长零件的开头）
        List<Map.Entry<String, List<Capture.V>>> cands = new ArrayList<>(tpl.entrySet());
        cands.removeIf(e -> e.getValue().isEmpty());
        cands.sort((a, b) -> b.getValue().size() - a.getValue().size());
        List<Map.Entry<String, List<Capture.V>>> lib = new ArrayList<>(partialLib().entrySet());
        lib.sort((a, b) -> b.getValue().size() - a.getValue().size());
        cands.addAll(lib);
        int at = 0, otherStart = -1;
        while (at < verts.size()) {
            Map<String, Object> best = null;
            int bestN = 0;
            for (var c : cands) {
                List<Capture.V> t = c.getValue();
                int n = t.size();
                if (at + n > verts.size()) continue;
                List<Capture.V> d = verts.subList(at, at + n);
                if (c.getKey().startsWith("baked ") && Capture.spriteAt(t.get(0).u, t.get(0).v) != Capture.spriteAt(d.get(0).u, d.get(0).v)) continue;
                if (!sameLayer(d)) continue;
                Affine a = Affine.fit(t, d);
                if (!a.ok) continue;
                best = part(c.getKey(), t, d, a, at);
                bestN = n;
                break;
            }
            if (best == null) {
                if (otherStart < 0) otherStart = at;
                at += 4;
                continue;
            }
            if (otherStart >= 0) { out.add(other(verts, otherStart, at)); otherStart = -1; }
            out.add(best);
            at += bestN;
        }
        if (otherStart >= 0) out.add(other(verts, otherStart, Math.min(at, verts.size())));
        return out;
    }

    static boolean sameLayer(List<Capture.V> d) {
        String l = d.get(0).layer;
        for (Capture.V v : d) if (!v.layer.equals(l)) return false;
        return true;
    }

    static Map<String, Object> part(String name, List<Capture.V> t, List<Capture.V> d, Affine a, int at) {
        Map<String, Object> p = Json.obj();
        p.put("name", name);
        p.put("start", at);
        p.put("count", d.size());
        p.put("matrix_3x4_row_major", round(a.m));
        p.put("fit_max_error", a.maxError);
        p.put("fit_ok", a.ok);
        if (a.planar) p.put("planar", true);
        TreeSet<String> from = new TreeSet<>(), to = new TreeSet<>();
        TreeSet<Double> du = new TreeSet<>(), dv = new TreeSet<>();
        for (int i = 0; i < d.size(); i++) {
            TextureAtlasSprite st = Capture.spriteAt(t.get(i).u, t.get(i).v), sd = Capture.spriteAt(d.get(i).u, d.get(i).v);
            from.add(String.valueOf(Capture.spriteName(st)));
            to.add(String.valueOf(Capture.spriteName(sd)));
            if (st != null && sd != null) {
                float[] pt = Capture.pixel(st, t.get(i).u, t.get(i).v), pd = Capture.pixel(sd, d.get(i).u, d.get(i).v);
                du.add(Math.round((pd[0] - pt[0]) * 1e3) / 1e3);
                dv.add(Math.round((pd[1] - pt[1]) * 1e3) / 1e3);
            }
        }
        if (!from.equals(to)) { p.put("sprite_from", new ArrayList<>(from)); p.put("sprite_to", new ArrayList<>(to)); }
        if (!(du.size() == 1 && du.first() == 0 && dv.size() == 1 && dv.first() == 0)) {
            p.put("uv_shift_px_u", new ArrayList<>(du));
            p.put("uv_shift_px_v", new ArrayList<>(dv));
        }
        Capture.V v0 = d.get(0);
        p.put("light", List.of(v0.lu, v0.lv));
        p.put("color0", List.of(v0.r, v0.g, v0.b, v0.a));
        p.put("layer", v0.layer);
        return p;
    }

    static Map<String, Object> other(List<Capture.V> verts, int from, int to) {
        Map<String, Object> p = Json.obj();
        p.put("kind", "other");
        p.put("start", from);
        p.put("count", to - from);
        TreeSet<String> sp = new TreeSet<>(), layers = new TreeSet<>();
        for (int i = from; i < to; i++) {
            Capture.V v = verts.get(i);
            sp.add(String.valueOf(Capture.spriteName(Capture.spriteAt(v.u, v.v))));
            layers.add(v.layer);
        }
        p.put("sprites", new ArrayList<>(sp));
        p.put("layers", new ArrayList<>(layers));
        return p;
    }

    static double[] round(double[] m) {
        double[] r = new double[m.length];
        for (int i = 0; i < m.length; i++) r[i] = Math.round(m[i] * 1e6) / 1e6;
        return r;
    }

    // ------------------------------------------------------------------ 小工具

    static void setTime(int ticks, float partial) throws Exception {
        Field f = AnimationTickHolder.class.getDeclaredField("ticks");
        f.setAccessible(true);
        f.setInt(null, ticks);
        DeltaTracker dt = mc.getTimer();
        for (String name : new String[] {"deltaTickResidual", "pausedDeltaTickResidual"}) {
            Field g = DeltaTracker.Timer.class.getDeclaredField(name);
            g.setAccessible(true);
            g.setFloat(dt, partial);
        }
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    static String stateKey(BlockState s) {
        StringBuilder sb = new StringBuilder();
        for (Property p : s.getProperties()) {
            if (sb.length() > 0) sb.append(',');
            sb.append(p.getName()).append('=').append(p.getName(s.getValue(p)));
        }
        return sb.toString();
    }
}
