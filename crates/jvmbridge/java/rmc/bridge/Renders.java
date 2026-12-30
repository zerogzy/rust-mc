package rmc.bridge;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Map.Entry;
import java.util.function.Supplier;
import net.minecraft.client.model.EntityModel;
import net.minecraft.client.model.Model;
import net.minecraft.client.model.geom.ModelLayerLocation;
import net.minecraft.client.model.geom.ModelPart;
import net.minecraft.client.model.geom.PartPose;
import net.minecraft.client.model.geom.builders.CubeDefinition;
import net.minecraft.client.model.geom.builders.LayerDefinition;
import net.minecraft.client.model.geom.builders.PartDefinition;
import net.minecraft.client.renderer.entity.AgeableMobRenderer;
import net.minecraft.client.renderer.entity.EntityRenderer;
import net.minecraft.client.renderer.entity.EntityRendererProvider;
import net.minecraft.client.renderer.entity.LivingEntityRenderer;
import net.minecraft.client.renderer.entity.state.LivingEntityRenderState;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.Mob;

/**
 * 走桥生物的模型层和渲染器（compat-bridge-4 design.md D6）。层的定义在 Java 里算好，摊成数组交给引擎烘焙和画；
 * 每帧每只进来一次，跑模组的 extractRenderState、getTextureLocation、setupAnim，把贴图和零件姿势一次拿回去。
 */
public final class Renders {
    private Renders() {}

    /** 登记的层：`命名空间:路径#层` → 供应函数。同名的后一次盖掉前一次。 */
    private static final Map<String, Supplier<LayerDefinition>> LAYERS = new LinkedHashMap<>();
    private static final Map<String, LayerDefinition> BUILT = new HashMap<>();
    private static final Map<String, EntityRendererProvider<?>> PROVIDERS = new HashMap<>();
    /** 这次注册新登记的，等 {@link #commit} 交给引擎。 */
    private static final List<ModelLayerLocation> NEW_LAYERS = new ArrayList<>();
    private static final List<String> NEW_RENDERERS = new ArrayList<>();

    /** 一个造好的渲染器。models 是 [成年的] 或 [成年的, 幼年的]。 */
    private record Slot(String type, LivingEntityRenderer<?, ?, ?> renderer, LivingEntityRenderState state, List<EntityModel<?>> models,
            List<String> textures) {}

    private static final List<Slot> SLOTS = new ArrayList<>();

    // ---- 模组登记 ----

    /** RegisterLayerDefinitions.registerLayerDefinition。 */
    public static void layer(ModelLayerLocation at, Supplier<LayerDefinition> supplier) {
        synchronized (LAYERS) {
            LAYERS.put(at.toString(), supplier);
            BUILT.remove(at.toString());
        }
        NEW_LAYERS.add(at);
    }

    /** RegisterRenderers.registerEntityRenderer、EntityRenderers.register；不是走桥的生物类型的收下不用。 */
    public static void renderer(EntityType<?> type, EntityRendererProvider<?> provider) {
        String id = Mobs.idOf(type);
        if (id == null) {
            return;
        }
        synchronized (LAYERS) {
            PROVIDERS.put(id, provider);
        }
        NEW_RENDERERS.add(id);
    }

    /** 把这次登记的层和渲染器告诉引擎（只是名字，内容等引擎来要）。 */
    static void commit() {
        for (ModelLayerLocation at : NEW_LAYERS) {
            Native.registerLayer(at.model().toString(), at.layer());
        }
        NEW_LAYERS.clear();
        NEW_RENDERERS.forEach(Native::registerRenderer);
        NEW_RENDERERS.clear();
    }

    private static LayerDefinition definition(String name) {
        synchronized (LAYERS) {
            LayerDefinition d = BUILT.get(name);
            if (d == null) {
                Supplier<LayerDefinition> s = LAYERS.get(name);
                if (s == null) {
                    throw new IllegalArgumentException("No model for layer " + name);
                }
                d = s.get();
                BUILT.put(name, d);
            }
            return d;
        }
    }

    /** EntityRendererProvider.Context.bakeLayer：一棵只有姿势的零件，根上记着是哪个层。 */
    public static ModelPart bake(ModelLayerLocation at) {
        ModelPart root = definition(at.toString()).bakeRoot();
        root.rmcLayer = at;
        return root;
    }

    // ---- 引擎来要 ----

    /**
     * 一个层摊平的定义：零件按"自己在前、子零件按登记顺序跟在后面"排，第 0 个是根。
     *
     * @return [零件名 String[]、父零件的下标 int[]（根是 -1）、数 float[]、贴图宽高 int[2]]；
     *         数里每个零件依次是 9 个姿势、方块个数、每个方块 10 个数（见 CubeDefinition.rmcNums）
     */
    static Object[] layerData(String name) {
        LayerDefinition d = definition(name);
        List<String> names = new ArrayList<>();
        List<Integer> parents = new ArrayList<>();
        List<Float> nums = new ArrayList<>();
        boolean[] odd = {false};
        flatten("", d.rmcMesh().getRoot(), -1, names, parents, nums, odd);
        if (odd[0]) {
            Native.log(1, "模型层 " + name + " 里有引擎表示不了的方块（三个方向长得不一样，或贴图另有缩放），照普通方块画");
        }
        int[] p = parents.stream().mapToInt(Integer::intValue).toArray();
        float[] n = new float[nums.size()];
        for (int i = 0; i < n.length; i++) {
            n[i] = nums.get(i);
        }
        return new Object[] {names.toArray(String[]::new), p, n, new int[] {d.rmcTexWidth(), d.rmcTexHeight()}};
    }

    private static void flatten(String name, PartDefinition part, int parent, List<String> names, List<Integer> parents, List<Float> nums,
            boolean[] odd) {
        int me = names.size();
        names.add(name);
        parents.add(parent);
        PartPose p = part.rmcPose();
        for (float f : new float[] {p.x(), p.y(), p.z(), p.xRot(), p.yRot(), p.zRot(), p.xScale(), p.yScale(), p.zScale()}) {
            nums.add(f);
        }
        nums.add((float) part.rmcCubes().size());
        for (CubeDefinition c : part.rmcCubes()) {
            odd[0] |= c.rmcUnsupported();
            for (float f : c.rmcNums()) {
                nums.add(f);
            }
        }
        for (Entry<String, PartDefinition> child : part.getChildren()) {
            flatten(child.getKey(), child.getValue(), me, names, parents, nums, odd);
        }
    }

    /**
     * 造这个类型的渲染器（引擎加载模型时调一次）。
     *
     * @return 渲染器的编号
     */
    static int create(String type) {
        EntityRendererProvider<?> provider;
        synchronized (LAYERS) {
            provider = PROVIDERS.get(type);
        }
        if (provider == null) {
            throw new IllegalStateException("类型 " + type + " 没有登记渲染器");
        }
        EntityRenderer<?, ?> made = provider.create(new EntityRendererProvider.Context());
        if (!(made instanceof LivingEntityRenderer<?, ?, ?> r)) {
            throw new IllegalStateException("类型 " + type + " 的渲染器 " + made.getClass().getName() + " 不是 LivingEntityRenderer，引擎画不了");
        }
        if (!(r.createRenderState() instanceof LivingEntityRenderState state)) {
            throw new IllegalStateException("类型 " + type + " 的渲染状态不是 LivingEntityRenderState");
        }
        List<EntityModel<?>> models = new ArrayList<>();
        models.add(r.getModel());
        if (r instanceof AgeableMobRenderer<?, ?, ?> a) {
            models.add(a.rmcBabyModel());
        }
        for (EntityModel<?> m : models) {
            if (m.root().rmcLayer == null) {
                throw new IllegalStateException("类型 " + type + " 的模型的根零件不是 bakeLayer 给的，引擎不知道它是哪个层");
            }
        }
        synchronized (SLOTS) {
            SLOTS.add(new Slot(type, r, state, models, new ArrayList<>()));
            return SLOTS.size() - 1;
        }
    }

    /** 引擎那边只按"返回对象"调这个类的方法，所以数也包成对象。 */
    static Integer createBoxed(String type) {
        return create(type);
    }

    static Float shadowBoxed(int slot) {
        return shadow(slot);
    }

    private static Slot slot(int i) {
        synchronized (SLOTS) {
            return SLOTS.get(i);
        }
    }

    /** 这个渲染器的模型各自是哪个层：[成年的] 或 [成年的, 幼年的]。 */
    static String[] models(int slot) {
        return slot(slot).models.stream().map(m -> m.root().rmcLayer.toString()).toArray(String[]::new);
    }

    static float shadow(int slot) {
        return slot(slot).renderer.rmcShadow();
    }

    /**
     * 画一只之前算一帧。
     *
     * @param st 引擎填好的渲染状态：存在几刻、身体朝向、头的左右角、俯仰、走路动画的位置和速度、整只的缩放、幼体的缩放、
     *           死亡进度、是不是幼年、变不变红、partialTick、在不在水里
     * @return [第几张贴图、第几个模型、每个零件 10 个数（9 个姿势、看不看得见）]；这只的副本还没建时是 null。服务端正在碰它时
     *         不等，用上一次的（还没画过也是 null）
     */
    static float[] frame(int slot, int handle, float[] st) {
        Mobs.Copy c = Mobs.copy(handle);
        if (c == null) {
            return null;
        }
        if (c.lock.tryLock()) {
            Side side = Side.now();
            boolean before = side.sharing;
            side.sharing = true;
            try {
                c.last = frame(slot(slot), c.mob, st);
            } finally {
                side.sharing = before;
                c.lock.unlock();
            }
        }
        return c.last;
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    private static float[] frame(Slot s, Mob mob, float[] st) {
        LivingEntityRenderState state = s.state;
        state.entityType = mob.getType();
        state.ageInTicks = st[0];
        state.bodyRot = st[1];
        state.yRot = st[2];
        state.xRot = st[3];
        state.walkAnimationPos = st[4];
        state.walkAnimationSpeed = st[5];
        state.scale = st[6];
        state.ageScale = st[7];
        state.deathTime = st[8];
        state.isBaby = st[9] != 0.0F;
        state.hasRedOverlay = st[10] != 0.0F;
        state.isInWater = st[12] != 0.0F;
        LivingEntityRenderer renderer = s.renderer;
        renderer.extractRenderState(mob, state, st[11]);
        String texture = renderer.getTextureLocation(state).toString();
        int t = s.textures.indexOf(texture);
        if (t < 0) {
            t = s.textures.size();
            s.textures.add(texture);
        }
        EntityModel model = renderer.rmcModel(state);
        int m = Math.max(s.models.indexOf(model), 0);
        ((Model) model).setupAnim(state);
        List<ModelPart> parts = model.allParts();
        float[] out = new float[2 + parts.size() * 10];
        out[0] = t;
        out[1] = m;
        int at = 2;
        for (ModelPart p : parts) {
            out[at++] = p.x;
            out[at++] = p.y;
            out[at++] = p.z;
            out[at++] = p.xRot;
            out[at++] = p.yRot;
            out[at++] = p.zRot;
            out[at++] = p.xScale;
            out[at++] = p.yScale;
            out[at++] = p.zScale;
            out[at++] = p.visible && !p.skipDraw ? 1.0F : 0.0F;
        }
        return out;
    }

    /** {@link #frame} 说的第几张贴图的名字。 */
    static String texture(int slot, int index) {
        return slot(slot).textures.get(index);
    }
}
