// 从 26.3 客户端 jar 里导出方块的“事实数据”（碰撞箱、选中框、遮挡、发光、硬度、音效、创造栏顺序、特殊模型几何），
// 写成引擎内嵌的 blocks.bin。不含任何贴图、模型文件内容；贴图和普通模型由引擎运行时从用户自己的 jar 读。
// 用法见同目录 导出.sh
import com.mojang.blaze3d.vertex.*;
import com.mojang.math.Transformation;
import java.io.*;
import java.nio.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import java.util.regex.*;
import java.util.zip.*;
import net.minecraft.SharedConstants;
import net.minecraft.client.model.*;
import net.minecraft.client.model.geom.*;
import net.minecraft.client.renderer.blockentity.*;
import net.minecraft.core.*;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.item.*;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.*;
import net.minecraft.world.level.block.state.properties.*;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.Vec3;
import net.minecraft.world.phys.shapes.*;

public class Dump {
    static final Pattern REMOVED = Pattern.compile(
        // 下界
        "crimson|warped|nether(?!ite)|netherite|ancient_debris|blackstone|^basalt$|^polished_basalt$|quartz|soul_|glowstone|magma_block|shroomlight|weeping_vines|twisting_vines"
        + "|crying_obsidian|respawn_anchor|lodestone|wither|piglin|dried_ghast|^beacon$|froglight"
        // 药水 / 附魔 / 装备
        + "|^brewing_stand$|^enchanting_table$|^smithing_table$|^grindstone$"
        // 早先定的
        + "|^(blast_furnace|smoker|loom|cartography_table|lectern|fletching_table|jukebox|suspicious_.*|decorated_pot)$"
        + "|^(end_portal.*|end_gateway|dragon_.*)$|command_block|structure_|jigsaw|^barrier$|^light$|test_|^infested_|^petrified"
        // 不是能放的东西
        + "|^(void_air|cave_air|bubble_column|frosted_ice)$");
    // 留下的非方块物品（有用处的：工具、原料、食物）
    static final Pattern EXTRA = Pattern.compile(
        "^((wooden|stone|copper|iron|golden|diamond)_(sword|pickaxe|axe|shovel|hoe)|shears|flint_and_steel|(water_|lava_|powder_snow_|milk_)?bucket"
        + "|[a-z_]+_dye|amethyst_shard|bone|bone_meal|book|bowl|bread|brick|charcoal|clay_ball|coal|(raw_)?(copper|iron|gold)(_ingot|_nugget)?|diamond|emerald|egg|feather|flint|glass_bottle"
        + "|honey_bottle|honeycomb|glow_ink_sac|ink_sac|gunpowder|lapis_lazuli|leather|paper|resin_brick|stick|sugar|snowball|wheat|prismarine_shard|prismarine_crystals|popped_chorus_fruit|chorus_fruit"
        + "|shulker_shell|echo_shard|nautilus_shell|heart_of_the_sea|slime_ball|spider_eye|rotten_flesh|apple|baked_potato|poisonous_potato|beetroot|beetroot_soup|cookie|melon_slice|mushroom_stew|pumpkin_pie|dried_kelp"
        + "|golden_apple|golden_carrot|(cooked_)?(beef|porkchop|mutton|chicken|cod|salmon)|(cow|pig|sheep|chicken|wolf|fox|cat)_spawn_egg)$");

    static class Out {
        ByteArrayOutputStream b = new ByteArrayOutputStream();
        void u8(int v) { if (v < 0 || v > 255) throw new RuntimeException("u8 " + v); b.write(v); }
        void u16(int v) { if (v < 0 || v > 65535) throw new RuntimeException("u16 " + v); b.write(v); b.write(v >> 8); }
        void u32(int v) { b.write(v); b.write(v >> 8); b.write(v >> 16); b.write(v >> 24); }
        void f32(double v) { u32(Float.floatToIntBits((float) v)); }
        void str(String s) { byte[] a = s.getBytes(StandardCharsets.UTF_8); u16(a.length); b.writeBytes(a); }
    }

    static <T> int intern(Map<T, Integer> m, T k) { Integer i = m.get(k); if (i == null) { i = m.size(); m.put(k, i); } return i; }

    static String shapeKey(VoxelShape s) {
        StringBuilder b = new StringBuilder();
        for (AABB a : s.toAabbs()) b.append((float) a.minX).append(' ').append((float) a.minY).append(' ').append((float) a.minZ).append(' ')
            .append((float) a.maxX).append(' ').append((float) a.maxY).append(' ').append((float) a.maxZ).append(';');
        return b.toString();
    }

    static Map<String, Integer> shapes = new LinkedHashMap<>();
    static Map<String, Integer> faceIds = new LinkedHashMap<>();
    static List<VoxelShape> faceShapes = new ArrayList<>();

    static int face(VoxelShape s) {
        String k = shapeKey(s);
        Integer i = faceIds.get(k);
        if (i == null) { i = faceIds.size(); faceIds.put(k, i); faceShapes.add(s); }
        return i;
    }

    static String chain(Class<?> c) {
        StringBuilder b = new StringBuilder();
        for (; c != null && c != Object.class; c = c.getSuperclass()) { if (b.length() > 0) b.append('>'); b.append(c.getSimpleName()); }
        return b.toString();
    }

    // ---- 特殊模型 ----
    record Q(String tex, int tint, float[] v) {}
    static class Cap implements VertexConsumer {
        List<float[]> verts = new ArrayList<>();
        float[] cur;
        public VertexConsumer addVertex(float x, float y, float z) { cur = new float[8]; cur[0] = x; cur[1] = y; cur[2] = z; verts.add(cur); return this; }
        public VertexConsumer setColor(int r, int g, int b, int a) { return this; }
        public VertexConsumer setColor(int c) { return this; }
        public VertexConsumer setUv(float u, float v) { cur[3] = u; cur[4] = v; return this; }
        public VertexConsumer setUv1(int u, int v) { return this; }
        public VertexConsumer setUv2(int u, int v) { return this; }
        public VertexConsumer setUv3(float u, float v) { return this; }
        public VertexConsumer setNormal(float x, float y, float z) { cur[5] = x; cur[6] = y; cur[7] = z; return this; }
        public VertexConsumer setLineWidth(float w) { return this; }
    }
    static void part(List<Q> out, ModelPart p, Transformation t, String tex, int tint) {
        PoseStack ps = new PoseStack();
        if (t != null) ps.mulPose(t);
        Cap c = new Cap();
        p.render(ps, c, 0, 0);
        for (int i = 0; i + 3 < c.verts.size(); i += 4) {
            float[] v = new float[23];
            for (int k = 0; k < 4; k++) System.arraycopy(c.verts.get(i + k), 0, v, k * 5, 5);
            System.arraycopy(c.verts.get(i), 5, v, 20, 3);
            out.add(new Q(tex, tint, v));
        }
    }
    static EntityModelSet MODELS;

    static List<Q> special(BlockState s) {
        Block b = s.getBlock();
        String n = BuiltInRegistries.BLOCK.getKey(b).getPath();
        List<Q> out = new ArrayList<>();
        if (b instanceof AbstractChestBlock<?>) {
            ChestType ty = s.hasProperty(ChestBlock.TYPE) ? s.getValue(ChestBlock.TYPE) : ChestType.SINGLE;
            String tex = n.equals("ender_chest") ? "ender" : n.equals("chest") ? "normal" : n.equals("trapped_chest") ? "trapped"
                : n.contains("exposed") ? "copper_exposed" : n.contains("weathered") ? "copper_weathered" : n.contains("oxidized") ? "copper_oxidized" : "copper";
            if (ty == ChestType.LEFT) tex += "_left";
            if (ty == ChestType.RIGHT) tex += "_right";
            var m = new net.minecraft.client.model.object.chest.ChestModel(MODELS.bakeLayer(ChestRenderer.LAYERS.select(ty)));
            m.setupAnim(0.0f);
            part(out, m.root(), ChestRenderer.modelTransformation(s.getValue(ChestBlock.FACING)), "entity/chest/" + tex, -1);
        } else if (b instanceof ShulkerBoxBlock sb) {
            DyeColor c = sb.getColor();
            part(out, MODELS.bakeLayer(ModelLayers.SHULKER_BOX), ShulkerBoxRenderer.modelTransform(s.getValue(ShulkerBoxBlock.FACING)),
                "entity/shulker/shulker" + (c == null ? "" : "_" + c.getName()), -1);
        } else if (b instanceof AbstractBannerBlock ab) {
            boolean wall = b instanceof WallBannerBlock;
            Transformation t = wall ? BannerRenderer.TRANSFORMATIONS.wallTransformation(s.getValue(WallBannerBlock.FACING))
                : BannerRenderer.TRANSFORMATIONS.freeTransformations(s.getValue(BannerBlock.ROTATION));
            part(out, MODELS.bakeLayer(wall ? ModelLayers.WALL_BANNER : ModelLayers.STANDING_BANNER), t, "entity/banner/banner_base", -1);
            var f = new net.minecraft.client.model.object.banner.BannerFlagModel(MODELS.bakeLayer(wall ? ModelLayers.WALL_BANNER_FLAG : ModelLayers.STANDING_BANNER_FLAG));
            f.setupAnim(0.0f);
            part(out, f.root(), t, "entity/banner/base", ab.getColor().getTextureDiffuseColor());
        } else if (b instanceof AbstractSkullBlock sk) {
            Transformation t = s.hasProperty(SkullBlock.ROTATION) ? SkullBlockRenderer.TRANSFORMATIONS.freeTransformations(s.getValue(SkullBlock.ROTATION))
                : SkullBlockRenderer.TRANSFORMATIONS.wallTransformation(s.getValue(WallSkullBlock.FACING));
            var m = SkullBlockRenderer.createModel(MODELS, sk.getType());
            String tex = switch ((SkullBlock.Types) sk.getType()) {
                case SKELETON -> "entity/skeleton/skeleton";
                case ZOMBIE -> "entity/zombie/zombie";
                case CREEPER -> "entity/creeper/creeper";
                default -> "entity/player/wide/steve";
            };
            part(out, m.root(), t, tex, -1);
        } else if (n.equals("bell")) {
            part(out, MODELS.bakeLayer(ModelLayers.BELL), null, "entity/bell/bell_body", -1);
        } else if (n.equals("conduit")) {
            part(out, MODELS.bakeLayer(ModelLayers.CONDUIT_SHELL), ConduitRenderer.DEFAULT_TRANSFORMATION, "entity/conduit/base", -1);
        } else if (b instanceof CopperGolemStatueBlock) {
            var pose = s.getValue(CopperGolemStatueBlock.POSE);
            var layer = switch (pose) {
                case STANDING -> ModelLayers.COPPER_GOLEM;
                case SITTING -> ModelLayers.COPPER_GOLEM_SITTING;
                case STAR -> ModelLayers.COPPER_GOLEM_STAR;
                case RUNNING -> ModelLayers.COPPER_GOLEM_RUNNING;
            };
            var m = new net.minecraft.client.model.object.statue.CopperGolemStatueModel(MODELS.bakeLayer(layer));
            m.setupAnim(net.minecraft.util.Unit.INSTANCE);
            String tex = "entity/copper_golem/copper_golem" + (n.contains("exposed") ? "_exposed" : n.contains("weathered") ? "_weathered" : n.contains("oxidized") ? "_oxidized" : "");
            part(out, m.root(), CopperGolemStatueBlockRenderer.modelTransformation(s.getValue(CopperGolemStatueBlock.FACING)), tex, -1);
        }
        return out;
    }

    // ---- 标签（直接读 jar 里的 json，自己展开）----
    static Map<String, Set<String>> tagCache = new HashMap<>();
    static ZipFile jar;
    /** 默认的判断要查标签，而这里没有加载标签（state.is 永远是 false），所以自己照原式算；方块另外指定过的照旧问它。 */
    static boolean suffocating(BlockState s, String name, net.minecraft.world.level.BlockGetter G, net.minecraft.core.BlockPos Z) throws Exception {
        var f = net.minecraft.world.level.block.state.BlockBehaviour.BlockStateBase.class.getDeclaredField("isSuffocating");
        f.setAccessible(true);
        if (!f.get(s).getClass().getName().contains("BlockBehaviour$Properties")) return s.isSuffocating(G, Z);
        return tag("causes_suffocation").contains(name) && s.isCollisionShapeFullBlock(G, Z);
    }

    static Set<String> tag(String name) throws Exception {
        Set<String> r = tagCache.get(name);
        if (r != null) return r;
        r = new LinkedHashSet<>();
        tagCache.put(name, r);
        ZipEntry e = jar.getEntry("data/minecraft/tags/block/" + name + ".json");
        if (e == null) throw new RuntimeException("没有标签 " + name);
        String t = new String(jar.getInputStream(e).readAllBytes(), StandardCharsets.UTF_8);
        Matcher m = Pattern.compile("\"(#?)minecraft:([a-z0-9_/]+)\"").matcher(t);
        while (m.find()) { if (m.group(1).isEmpty()) r.add(m.group(2)); else r.addAll(tag(m.group(2))); }
        return r;
    }

    public static void main(String[] args) throws Exception {
        jar = new ZipFile(args[0]);
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        MODELS = EntityModelSet.vanilla();
        EmptyBlockGetter G = EmptyBlockGetter.INSTANCE;
        BlockPos Z = BlockPos.ZERO;
        Direction[] dirs = { Direction.EAST, Direction.WEST, Direction.UP, Direction.DOWN, Direction.SOUTH, Direction.NORTH }; // 引擎的朝向顺序
        face(Shapes.empty());
        face(Shapes.block());
        intern(shapes, shapeKey(Shapes.empty()));
        intern(shapes, shapeKey(Shapes.block()));

        List<Block> blocks = new ArrayList<>();
        // 前 6 个固定，代码里有常量
        for (String n : "air stone dirt grass_block sand bedrock".split(" ")) blocks.add(BuiltInRegistries.BLOCK.getValue(net.minecraft.resources.Identifier.withDefaultNamespace(n)));
        for (Block b : BuiltInRegistries.BLOCK) {
            if (blocks.contains(b) || REMOVED.matcher(BuiltInRegistries.BLOCK.getKey(b).getPath()).find()) continue;
            blocks.add(b);
        }
        List<String> tagNames = new ArrayList<>();
        jar.stream().map(ZipEntry::getName).filter(n -> n.startsWith("data/minecraft/tags/block/") && n.endsWith(".json"))
            .forEach(n -> tagNames.add(n.substring("data/minecraft/tags/block/".length(), n.length() - 5)));
        Collections.sort(tagNames);

        Map<List<String>, Integer> specials = new LinkedHashMap<>();
        List<List<Q>> specialQuads = new ArrayList<>();
        specials.put(List.of(), 0);
        specialQuads.add(List.of());

        Out head = new Out(), st = new Out();
        head.u16(blocks.size());
        int total = 0;
        for (Block b : blocks) {
            String n = BuiltInRegistries.BLOCK.getKey(b).getPath();
            BlockState d = b.defaultBlockState();
            List<Property<?>> props = new ArrayList<>(b.getStateDefinition().getProperties());
            head.str(n);
            head.str(chain(b.getClass()));
            head.u8(props.size());
            List<List<Comparable<?>>> vals = new ArrayList<>();
            int count = 1;
            for (Property<?> p : props) {
                List<Comparable<?>> v = new ArrayList<>(p.getPossibleValues());
                Comparable<?> def = d.getValue(p);
                // 含水的先一律按没水算（流体还没做），默认值排第一个
                if (p.getName().equals("waterlogged")) def = Boolean.FALSE;
                v.remove(def);
                v.add(0, def);
                vals.add(v);
                head.str(p.getName());
                head.u8(v.size());
                for (Comparable<?> c : v) head.str(name(p, c));
                count *= v.size();
            }
            head.u16(total);
            head.u16(count);
            head.f32(d.getDestroySpeed(G, Z));
            head.u8(d.requiresCorrectToolForDrops() ? 1 : 0);
            head.f32(b.getFriction());
            head.f32(b.getSpeedFactor());
            head.f32(b.getJumpFactor());
            SoundType snd = d.getSoundType();
            head.f32(snd.getVolume());
            head.f32(snd.getPitch());
            for (var ev : new net.minecraft.sounds.SoundEvent[] { snd.getBreakSound(), snd.getStepSound(), snd.getPlaceSound(), snd.getHitSound() }) head.str(ev.location().getPath());
            // 随机偏移：0 没有 1 XZ 2 XYZ
            int off = 0;
            float mh = 0, mv = 0;
            if (d.hasOffsetFunction()) {
                off = 1;
                for (int i = 0; i < 64; i++) if (d.getOffset(new BlockPos(i * 37, 0, i * 91)).y != 0) off = 2;
                var m1 = BlockBehaviour.class.getDeclaredMethod("getMaxHorizontalOffset");
                var m2 = BlockBehaviour.class.getDeclaredMethod("getMaxVerticalOffset");
                m1.setAccessible(true);
                m2.setAccessible(true);
                mh = (Float) m1.invoke(b);
                mv = (Float) m2.invoke(b);
            }
            head.u8(off);
            head.f32(mh);
            head.f32(mv);
            List<Integer> tags = new ArrayList<>();
            for (int i = 0; i < tagNames.size(); i++) if (tag(tagNames.get(i)).contains(n)) tags.add(i);
            head.u16(tags.size());
            for (int i : tags) head.u16(i);
            // 活塞推得动吗、音符盒音色、着火 / 烧掉的几率、抗爆
            head.u8(d.getPistonPushReaction().ordinal());
            head.str(d.instrument().getSerializedName());
            head.u8(odds(b, "igniteOdds"));
            head.u8(odds(b, "burnOdds"));
            head.f32(b.getExplosionResistance());

            for (int i = 0; i < count; i++) {
                BlockState s = d;
                int r = i;
                for (int p = props.size() - 1; p >= 0; p--) {
                    int k = vals.get(p).size();
                    s = with(s, props.get(p), vals.get(p).get(r % k));
                    r /= k;
                }
                VoxelShape col = s.getCollisionShape(G, Z), out = s.getShape(G, Z);
                // 有随机偏移的方块：导出的形状去掉 (0,0,0) 处的偏移，运行时再按位置加
                Vec3 o = s.getOffset(Z);
                if (!o.equals(Vec3.ZERO)) { out = out.move(o.scale(-1)); col = col.isEmpty() ? col : col.move(o.scale(-1)); }
                st.u16(intern(shapes, shapeKey(col)));
                st.u16(intern(shapes, shapeKey(out)));
                st.u8(s.getLightEmission());
                st.u8(s.getLightDampening());
                int f = 0;
                if (s.canOcclude()) f |= 1;
                if (s.isSolidRender()) f |= 2;
                if (s.isCollisionShapeFullBlock(G, Z)) f |= 4;
                if (s.useShapeForLightOcclusion()) f |= 8;
                if (s.canBeReplaced()) f |= 16;
                if (s.getShadeBrightness(G, Z) < 0.5f) f |= 32;
                if (s.isLightPermeable()) f |= 64;
                if (s.propagatesSkylightDown()) f |= 128;
                if (s.getRenderShape() == RenderShape.INVISIBLE) f |= 256;
                if (suffocating(s, n, G, Z)) f |= 512;
                if (s.emissiveRendering()) f |= 1024;
                if (s.isRandomlyTicking()) f |= 2048;
                if (s.isRedstoneConductor(G, Z)) f |= 4096;
                if (tag("blocks_motion").contains(n)) f |= 8192;
                if (s.ignitedByLava()) f |= 16384;
                if (s.isSignalSource()) f |= 32768;
                if (s.hasAnalogOutputSignal()) f |= 65536;
                st.u32(f);
                // 流体：低 4 位量，16 下落，32 源头，64 水，128 岩浆
                var fl = s.getFluidState();
                int fb = 0;
                if (!fl.isEmpty()) {
                    fb = fl.getAmount() | (fl.isSource() ? 32 : 0);
                    if (fl.hasProperty(net.minecraft.world.level.material.FlowingFluid.FALLING) && fl.getValue(net.minecraft.world.level.material.FlowingFluid.FALLING)) fb |= 16;
                    fb |= BuiltInRegistries.FLUID.getKey(fl.getType()).getPath().contains("lava") ? 128 : 64;
                }
                st.u8(fb);
                int sturdy = 0;
                for (int k = 0; k < 6; k++) {
                    st.u8(face(s.getFaceOcclusionShape(dirs[k])));
                    for (int t = 0; t < 3; t++) if (s.isFaceSturdy(G, Z, dirs[k], SupportType.values()[t])) sturdy |= 1 << (k * 3 + t);
                }
                st.u32(sturdy);
                List<Q> q = special(s);
                List<String> key = new ArrayList<>();
                for (Q x : q) key.add(x.tex + x.tint + Arrays.toString(x.v));
                Integer id = specials.get(key);
                if (id == null) { id = specials.size(); specials.put(key, id); specialQuads.add(q); }
                st.u16(id);
            }
            total += count;
        }
        if (total > 65535) throw new RuntimeException("状态太多 " + total);

        Out out = new Out();
        out.u32(0x4B4C4232); // "2BLK"
        out.u16(tagNames.size());
        for (String t : tagNames) out.str(t);
        out.u16(shapes.size());
        for (String k : shapes.keySet()) {
            String[] boxes = k.isEmpty() ? new String[0] : k.split(";");
            out.u8(boxes.length);
            for (String x : boxes) for (String v : x.split(" ")) out.f32(Float.parseFloat(v));
        }
        int fn = faceShapes.size();
        out.u16(fn);
        for (int a = 0; a < fn; a++) for (int c = 0; c < fn; c++) out.u8(Shapes.joinIsNotEmpty(faceShapes.get(a), faceShapes.get(c), BooleanOp.ONLY_FIRST) ? 1 : 0);
        // 光照用：两个面合起来是否盖满整格（Shapes.faceShapeOccludes 的条件）
        for (int a = 0; a < fn; a++) for (int c = 0; c < fn; c++) out.u8(Shapes.faceShapeOccludes(faceShapes.get(a), faceShapes.get(c)) ? 1 : 0);
        out.u16(specialQuads.size());
        Map<String, Integer> texs = new LinkedHashMap<>();
        Out sq = new Out();
        for (List<Q> l : specialQuads) {
            sq.u16(l.size());
            for (Q q : l) { sq.u16(intern(texs, q.tex)); sq.u32(q.tint); for (float v : q.v) sq.f32(v); }
        }
        out.u16(texs.size());
        for (String t : texs.keySet()) out.str(t);
        out.b.writeBytes(sq.b.toByteArray());
        out.b.writeBytes(head.b.toByteArray());
        out.u32(total);
        out.b.writeBytes(st.b.toByteArray());

        // ---- 物品和创造栏 ----
        var lookup = net.minecraft.data.registries.VanillaRegistries.createWorldLookup();
        BuiltInRegistries.DATA_COMPONENT_INITIALIZERS.build(lookup).forEach(p -> p.apply());
        // 画要读标签，这里没加载；画不是方块，直接当没有
        HolderLookup.Provider noPaint = (HolderLookup.Provider) java.lang.reflect.Proxy.newProxyInstance(Dump.class.getClassLoader(), new Class<?>[] { HolderLookup.Provider.class }, (px, m, a) -> {
            if (m.getName().equals("lookup") && a.length == 1 && a[0] == net.minecraft.core.registries.Registries.PAINTING_VARIANT) return Optional.empty();
            return m.invoke(lookup, a);
        });
        var params = new CreativeModeTab.ItemDisplayParameters(net.minecraft.world.flag.FeatureFlags.DEFAULT_FLAGS, false, noPaint);
        Map<Block, Integer> bi = new HashMap<>();
        for (int i = 0; i < blocks.size(); i++) bi.put(blocks.get(i), i);
        List<Item> items = new ArrayList<>();
        Set<Block> used = new HashSet<>();
        for (Item it : BuiltInRegistries.ITEM) if (it instanceof BlockItem x && bi.containsKey(x.getBlock()) && used.add(x.getBlock())) items.add(x);
        for (Item it : BuiltInRegistries.ITEM) if (!items.contains(it) && EXTRA.matcher(BuiltInRegistries.ITEM.getKey(it).getPath()).find()) items.add(it);
        StringBuilder side = new StringBuilder();
        out.u16(items.size());
        Map<Item, Integer> ii = new HashMap<>();
        for (Item x : items) {
            ii.put(x, ii.size());
            out.str(BuiltInRegistries.ITEM.getKey(x).getPath());
            out.u16(x instanceof BlockItem q && bi.containsKey(q.getBlock()) ? bi.get(q.getBlock()) : 65535);
            int wall = 65535, att = 0;
            if (x instanceof StandingAndWallBlockItem) {
                var f = StandingAndWallBlockItem.class.getDeclaredField("wallBlock");
                f.setAccessible(true);
                wall = bi.get((Block) f.get(x));
                var g = StandingAndWallBlockItem.class.getDeclaredField("attachmentDirection");
                g.setAccessible(true);
                att = ((Direction) g.get(x)) == Direction.UP ? 1 : 0;
            }
            out.u16(wall);
            out.u8(att);
            out.str(chain(x.getClass()));
            int max = 64;
            try { max = new ItemStack(x).getMaxStackSize(); } catch (Throwable t) { }
            out.u8(max);
            int dmg = 0;
            try { dmg = new ItemStack(x).getMaxDamage(); } catch (Throwable t) { }
            out.u16(dmg);
            var rem = x.getCraftingRemainder();
            side.append(BuiltInRegistries.ITEM.getKey(x).getPath()).append('\t').append(rem == null ? "-" : BuiltInRegistries.ITEM.getKey(rem.item().value()).getPath())
                .append('\t').append(x.components().get(net.minecraft.core.component.DataComponents.COOKING_FUEL))
                .append('\t').append(x.components().get(net.minecraft.core.component.DataComponents.COMPOSTABLE)).append('\n');
        }
        Files.writeString(Path.of(args[2]), side.toString());
        List<Integer> allTabs = new ArrayList<>();
        for (String t : "building_blocks colored_blocks natural_blocks functional_blocks redstone_blocks tools_and_utilities combat food_and_drinks ingredients".split(" ")) {
            CreativeModeTab tab = BuiltInRegistries.CREATIVE_MODE_TAB.getValue(net.minecraft.resources.Identifier.withDefaultNamespace(t));
            List<Integer> l = new ArrayList<>();
            var gf = CreativeModeTab.class.getDeclaredField("displayItemsGenerator");
            gf.setAccessible(true);
            Object gen = gf.get(tab);
            Class<?> outCls = Class.forName("net.minecraft.world.item.CreativeModeTab$Output");
            Object sink = java.lang.reflect.Proxy.newProxyInstance(Dump.class.getClassLoader(), new Class<?>[] { outCls }, (px, m, a) -> {
                if (m.isDefault()) { m.setAccessible(true); return java.lang.reflect.InvocationHandler.invokeDefault(px, m, a); }
                Integer i = ii.get(((ItemStack) a[0]).getItem());
                if (i != null && !l.contains(i)) l.add(i);
                return null;
            });
            try {
                for (var m : Class.forName("net.minecraft.world.item.CreativeModeTab$DisplayItemsGenerator").getMethods()) if (m.getName().equals("accept")) { m.setAccessible(true); m.invoke(gen, params, sink); }
            } catch (java.lang.reflect.InvocationTargetException e) {
                System.out.println(t + " 中途停在 " + e.getCause()); // 功能方块页最后的画要标签，画不是方块，不影响
            }
            allTabs.addAll(l);
            out.u16(l.size());
            for (int i : l) out.u16(i);
            System.out.println(t + " " + l.size());
        }
        Set<Integer> seen = new HashSet<>(allTabs);
        for (Item x : items) if (!seen.contains(ii.get(x))) System.out.println("不在创造栏: " + BuiltInRegistries.ITEM.getKey(x).getPath());
        Files.write(Path.of(args[1]), out.b.toByteArray());
        System.out.println("方块 " + blocks.size() + " 状态 " + total + " 形状 " + shapes.size() + " 面形状 " + fn + " 特殊模型 " + specialQuads.size() + " 物品 " + items.size() + " 字节 " + out.b.size());
    }

    static int odds(Block b, String field) throws Exception {
        var f = FireBlock.class.getDeclaredField(field);
        f.setAccessible(true);
        return ((it.unimi.dsi.fastutil.objects.Object2IntMap<?>) f.get(Blocks.FIRE)).getInt(b);
    }

    @SuppressWarnings({ "unchecked", "rawtypes" })
    static BlockState with(BlockState s, Property p, Comparable v) { return (BlockState) s.setValue(p, v); }
    @SuppressWarnings({ "unchecked", "rawtypes" })
    static String name(Property p, Comparable v) { return p.getName(v); }
}
