package rmc.bridge;

import java.util.ArrayList;
import java.util.IdentityHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeSet;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.locks.ReentrantLock;
import java.util.function.Predicate;
import java.util.function.Supplier;
import net.minecraft.core.BlockPos;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.world.Difficulty;
import net.minecraft.world.DifficultyInstance;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntityDimensions;
import net.minecraft.world.entity.EntitySpawnReason;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.Mob;
import net.minecraft.world.entity.PathfinderMob;
import net.minecraft.world.entity.SpawnPlacements;
import net.minecraft.world.entity.ai.attributes.AttributeSupplier;
import net.minecraft.world.entity.ai.goal.Goal;
import net.minecraft.world.entity.ai.goal.GoalSelector;
import net.minecraft.world.entity.animal.Animal;
import net.minecraft.world.entity.animal.polarbear.PolarBear;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.entity.SpawnPlacementTypes;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.phys.Vec3;
import net.neoforged.neoforge.event.entity.RegisterSpawnPlacementsEvent;
import net.rmc.EngineGoal;
import net.rmc.Json;

/**
 * 走桥的生物（compat-bridge-4 design.md D2～D5）：注册时每个类型造一个原型，读出它的 Goal 清单和只问一遍的东西交给引擎；
 * 世界里每只生物有一个副本，引擎用编号指着它，每次进来前把那只现在的样子填进去。
 */
public final class Mobs {
    private Mobs() {}

    /** Goal 的方法，位置就是 Rust 那边的编号和重写位。 */
    private static final List<String> GOAL_METHODS =
            List.of("canUse", "canContinueToUse", "start", "stop", "tick", "isInterruptable", "requiresUpdateEveryTick");
    /** 引擎会回调的方法，位置就是重写位。 */
    private static final List<String> CALLED =
            List.of("aiStep", "getWalkTargetValue", "shouldDropLoot", "addAdditionalSaveData", "readAdditionalSaveData", "tick", "customServerAiStep",
                    "travel", "finalizeSpawn", "mobInteract", "getSoundVolume");
    /** 引擎不会调的方法，模组重写了就在日志里说一声。 */
    private static final List<String> IGNORED = List.of(
            "getBreedOffspring", "getBaseExperienceReward", "checkDespawn",
            "removeWhenFarAway", "canMate", "getAmbientSoundInterval", "hurtServer",
            "die", "dropCustomDeathLoot");

    /** 一个走桥的生物类型。 */
    private static final class Def {
        final String id;
        final EntityType<?> type;
        final Mob prototype;
        /** 行为选择器的在前，目标选择器的在后；下标就是 Rust 那边说的"第几条"。 */
        final List<Goal> goals;
        SpawnPlacements.SpawnPredicate<?> spawn;

        Def(String id, EntityType<?> type, Mob prototype, List<Goal> goals) {
            this.id = id;
            this.type = type;
            this.prototype = prototype;
            this.goals = goals;
        }
    }

    /**
     * 一只生物的副本。两边共用这一个对象（openspec 变更 bridge-threading，design.md D9）：服务端碰它时拿着锁，客户端画的时候
     * 只试一下，拿不到就用上一次的样子。
     */
    static final class Copy {
        final Def def;
        final Mob mob;
        final List<Goal> goals;
        final ReentrantLock lock = new ReentrantLock();
        /** 上一次画的一帧，见 {@link Renders#frame}；还没画过是 null。只有客户端碰。 */
        float[] last;

        private Copy(Def def, Mob mob, List<Goal> goals) {
            this.def = def;
            this.mob = mob;
            this.goals = goals;
        }

        private <T> T locked(Supplier<T> body) {
            this.lock.lock();
            try {
                return body.get();
            } finally {
                this.lock.unlock();
            }
        }
    }

    /** 下标是注册的先后，Rust 那边同一个下标。 */
    private static final List<Def> DEFS = new ArrayList<>();
    private static final Map<EntityType<?>, Def> BY_TYPE = new IdentityHashMap<>();
    private static final Map<Integer, Copy> COPIES = new ConcurrentHashMap<>();
    private static final AtomicInteger NEXT = new AtomicInteger(1);
    /** 正在注册的模组还没进引擎的物品：路径 → 物品（问食物时要算上）。 */
    private static Map<String, Item> pending = Map.of();
    private static String pendingMod = "";

    // ---- 注册 ----

    /** 把这个模组的 `Mob` 类型注册到引擎；别的实体类型（座位那种）不动。在方块之后、物品之前调。 */
    static void commit(String modId, Map<String, EntityType<?>> types, Map<String, Item> items,
            Map<EntityType<? extends LivingEntity>, AttributeSupplier> attributes) {
        pending = items;
        pendingMod = modId;
        try {
            types.forEach((path, type) -> {
                String id = modId + ":" + path;
                Entity made;
                try {
                    made = type.create(ServerLevel.INSTANCE, EntitySpawnReason.LOAD);
                } catch (Throwable t) {
                    Native.log(2, "实体类型 " + id + " 的原型造不出来，不注册：" + Errors.text(t));
                    return;
                }
                if (!(made instanceof Mob mob)) {
                    return;
                }
                try {
                    // 没给属性的照样注册、不带属性：引擎建注册表时照它现有的规矩报错（原版也是启动就崩）
                    register(id, path, type, mob, attributes.get(type));
                } catch (Throwable t) {
                    Native.log(2, "实体类型 " + id + " 注册不上：" + Errors.text(t));
                }
            });
        } finally {
            pending = Map.of();
        }
    }

    private static void register(String id, String path, EntityType<?> type, Mob proto, AttributeSupplier attrs) {
        Class<?> c = proto.getClass();
        List<Goal> goals = new ArrayList<>();
        List<Integer> ints = new ArrayList<>();
        List<String> texts = new ArrayList<>();
        List<Double> nums = new ArrayList<>();
        for (int selector = 0; selector < 2; selector++) {
            for (GoalSelector.Entry e : proto.rmcGoals(selector == 1).rmcEntries()) {
                Goal g = e.goal();
                int over = 0;
                for (int i = 0; i < GOAL_METHODS.size(); i++) {
                    if (Commit.overridden(g.getClass(), GOAL_METHODS.get(i))) {
                        over |= 1 << i;
                    }
                }
                int flags = 0;
                for (Goal.Flag f : g.getFlags()) {
                    flags |= 1 << f.ordinal();
                }
                double[] n = new double[0];
                String kind = "";
                String text = "";
                int mode;
                if (g instanceof EngineGoal eg) {
                    kind = eg.rmcKind();
                    n = eg.rmcNums();
                    text = eg.rmcText();
                    mode = over == 0 ? 0 : 1;
                } else {
                    mode = 2;
                }
                // 这两个引擎问的时候不带是哪一只，在原型上问一遍（design.md D4）；没重写的包壳 Goal 用引擎那条的
                if ((mode == 2 || (over & 1 << 5) != 0) && g.isInterruptable()) {
                    flags |= 16;
                }
                if ((mode == 2 || (over & 1 << 6) != 0) && g.requiresUpdateEveryTick()) {
                    flags |= 32;
                }
                goals.add(g);
                ints.addAll(List.of(selector, e.priority(), mode, over, flags));
                texts.addAll(List.of(kind, g.getClass().getSimpleName(), text));
                for (int i = 0; i < 4; i++) {
                    nums.add(i < n.length ? n[i] : 0.0);
                }
            }
        }
        int overrides = 0;
        for (int i = 0; i < CALLED.size(); i++) {
            if (Commit.overridden(c, CALLED.get(i))) {
                overrides |= 1 << i;
            }
        }
        Set<String> ignored = new TreeSet<>();
        for (String m : IGNORED) {
            if (Commit.overridden(c, m)) {
                ignored.add(m);
            }
        }
        if (!ignored.isEmpty()) {
            Native.log(1, "生物 " + id + " 的类 " + c.getName() + " 重写了引擎还不会调的方法：" + String.join("、", ignored));
        }
        // 只和"是不是幼年"有关的东西问一遍（design.md D5）
        proto.rmcFill(Entity.NO_TARGET, false, 1.0F);
        String ambient = sound(proto.rmcAmbientSound());
        String hurt = sound(proto.rmcHurtSound());
        String death = sound(proto.rmcDeathSound());
        proto.rmcFill(Entity.NO_TARGET, true, 1.0F);
        String babyAmbient = sound(proto.rmcAmbientSound());
        float babyScale = 0.0F;
        float babyEye = 0.0F;
        if (Commit.overridden(c, "getDefaultDimensions")) {
            EntityDimensions d = proto.rmcDimensions();
            babyScale = d.width() / type.getWidth();
            babyEye = d.eyeHeight();
            if (Math.abs(d.height() / type.getHeight() - babyScale) > 1.0e-4F) {
                Native.log(1, "生物 " + id + " 幼年的宽和高不是同一个倍数，引擎只有一个倍数，用宽的");
            }
        }
        proto.rmcFill(Entity.NO_TARGET, false, 1.0F);
        String step = "";
        if (Commit.overridden(c, "playStepSound")) {
            // 引擎只有一个固定的脚步声：在石头上问一次，取头一个（bridge-hooks design.md D7）
            try {
                List<SoundEvent> heard = proto.rmcStepSounds(Blocks.STONE.defaultBlockState());
                step = heard.isEmpty() ? "" : sound(heard.get(0));
            } catch (Throwable t) {
                asked(id, "playStepSound", t);
            }
        }
        float pitch = 1.0F;
        try {
            pitch = proto.getVoicePitch();
        } catch (Throwable t) {
            asked(id, "getVoicePitch", t);
        }
        String[] food = proto instanceof Animal a ? itemNames(a::rmcIsFood) : new String[0];
        EntityDimensions dims = type.getDimensions();
        float[] typeNums = {dims.width(), dims.height(), dims.eyeHeight(), type.rmcTrackingRange(), type.rmcUpdateInterval(),
                type.rmcFarFromPlayer() ? 1.0F : 0.0F, babyScale, babyEye, pitch};
        Map<String, Double> values = attrs == null ? null : attrs.rmcValues();
        int at = Native.registerMob(path, type.rmcCategory().getName(), typeNums, values == null ? null : values.keySet().toArray(String[]::new),
                values == null ? new double[0] : values.values().stream().mapToDouble(Double::doubleValue).toArray(),
                ints.stream().mapToInt(Integer::intValue).toArray(),
                texts.toArray(String[]::new), nums.stream().mapToDouble(Double::doubleValue).toArray(), food,
                new String[] {ambient, babyAmbient, hurt, death, step}, overrides);
        if (at < 0) {
            return;
        }
        if (at != DEFS.size()) {
            throw new IllegalStateException("走桥生物的编号对不上：引擎给 " + at + "，这边是 " + DEFS.size());
        }
        Def def = new Def(id, type, proto, goals);
        DEFS.add(def);
        BY_TYPE.put(type, def);
    }

    /** 注册时问的方法抛了异常：按没重写处理，照样注册。只问一次，日志也就一条。 */
    private static void asked(String id, String method, Throwable t) {
        Native.log(2, "生物 " + id + " 的 " + method + " 出错，按没重写处理：" + Errors.text(t));
    }

    private static String sound(SoundEvent s) {
        return s == null ? "" : s.location().toString();
    }

    /** 这个类型是不是走桥的生物。 */
    public static boolean known(EntityType<?> type) {
        return BY_TYPE.containsKey(type);
    }

    /** 走桥的生物类型的全名；不是的返回 null。 */
    static String idOf(EntityType<?> type) {
        Def d = BY_TYPE.get(type);
        return d == null ? null : d.id;
    }

    /** RegisterSpawnPlacementsEvent 里登记的规则交给引擎；谓词留在这边，引擎按类型回调 {@link #spawnRule}。 */
    static void spawnPlacements(List<RegisterSpawnPlacementsEvent.Entry> entries) {
        for (RegisterSpawnPlacementsEvent.Entry e : entries) {
            Def d = BY_TYPE.get(e.type());
            if (d == null) {
                Native.log(1, "给不是走桥生物的类型 " + e.type() + " 登记生成位置规则，兼容桥还不支持，不登记");
                continue;
            }
            if (d.spawn != null) {
                Native.log(1, "生物 " + d.id + " 的生成位置规则登记了不止一次，合并还不支持，只用第一条");
                continue;
            }
            if (e.placement() == null || e.heightmap() == null) {
                // NeoForge 这里抛 NullPointerException
                Native.log(2, "生物 " + d.id + " 头一次登记生成位置规则没给位置类型或高度图，不登记");
                continue;
            }
            String placement = "OnGround";
            if (e.placement() instanceof SpawnPlacementTypes.Named n) {
                placement = n.name();
            } else {
                Native.log(1, "生物 " + d.id + " 的生成位置类型是模组自己写的，引擎不会调，按 ON_GROUND 算");
            }
            d.spawn = e.predicate();
            Native.registerSpawnPlacement(DEFS.indexOf(d), placement, e.heightmap().name(), e.operation().ordinal());
        }
    }

    /** Goal 的参数里写的实体类 → 实体类型全名；认不出来的带个问号（引擎会警告没有这个种类）。 */
    public static String typeName(Class<?> c) {
        if (c == Player.class) {
            return "minecraft:player";
        }
        if (c == PolarBear.class) {
            return "minecraft:polar_bear";
        }
        for (Def d : DEFS) {
            if (c.isInstance(d.prototype)) {
                return d.id;
            }
        }
        return "?" + c.getSimpleName();
    }

    /** 谓词说是的物品的名字：引擎里已有的全部物品，加上正在注册的模组的。某个物品上抛异常的算不是。 */
    public static String[] itemNames(Predicate<ItemStack> test) {
        List<String> out = new ArrayList<>();
        for (int i : Native.itemIds()) {
            if (accepts(test, Ids.item(i))) {
                out.add(Native.itemName(i));
            }
        }
        pending.forEach((path, item) -> {
            if (accepts(test, item)) {
                out.add(pendingMod + ":" + path);
            }
        });
        return out.toArray(String[]::new);
    }

    private static boolean accepts(Predicate<ItemStack> test, Item item) {
        try {
            return test.test(new ItemStack(item));
        } catch (Throwable t) {
            return false;
        }
    }

    // ---- 副本 ----

    /**
     * 给引擎里的一只生物建副本。
     *
     * @param saved 存档里它的数据（json），没有是空串
     * @return 副本的编号
     */
    static int create(int type, String saved) {
        Side side = Side.now();
        boolean before = side.sharing;
        side.sharing = true;
        try {
            return make(type, saved);
        } finally {
            side.sharing = before;
        }
    }

    private static int make(int type, String saved) {
        Def def = DEFS.get(type);
        Entity made = def.type.create(ServerLevel.INSTANCE, EntitySpawnReason.LOAD);
        if (!(made instanceof Mob mob)) {
            throw new IllegalStateException(def.id + " 的工厂这次给的不是 Mob");
        }
        List<Goal> goals = new ArrayList<>();
        for (int selector = 0; selector < 2; selector++) {
            for (GoalSelector.Entry e : mob.rmcGoals(selector == 1).rmcEntries()) {
                goals.add(e.goal());
            }
        }
        boolean same = goals.size() == def.goals.size();
        for (int i = 0; same && i < goals.size(); i++) {
            same = goals.get(i).getClass() == def.goals.get(i).getClass();
        }
        if (!same) {
            Native.log(2, "生物 " + def.id + " 这一只的 Goal 清单和注册时的不一样，它自己写的 Goal 不跑");
            goals = List.of();
        }
        if (!saved.isEmpty()) {
            mob.rmcLoad(new Json.Input(Json.read(saved)));
        }
        int handle = NEXT.getAndIncrement();
        COPIES.put(handle, new Copy(def, mob, goals));
        return handle;
    }

    /** 这些编号的生物没了。 */
    static void drop(int[] handles) {
        for (int h : handles) {
            COPIES.remove(h);
        }
    }

    /** 活着的副本数（测试用）。 */
    public static int copies() {
        return COPIES.size();
    }

    /** 副本（渲染要把它交给渲染器）；没有是 null。 */
    static Copy copy(int handle) {
        return COPIES.get(handle);
    }

    /** state：{@link Entity#rmcFill} 的 11 个数，后面是引擎里的编号、是不是幼年、生命。 */
    private static Mob fill(Mob mob, double[] state) {
        mob.rmcFill(state);
        mob.rmcFill((int) state[11], state[12] != 0.0, (float) state[13]);
        return mob;
    }

    private static Copy at(int handle) {
        Copy c = COPIES.get(handle);
        if (c == null) {
            throw new IllegalStateException("没有编号 " + handle + " 的副本");
        }
        return c;
    }

    // ---- 引擎的回调 ----

    static void aiStep(int handle, double[] state) {
        Copy c = at(handle);
        c.locked(() -> {
            fill(c.mob, state).aiStep();
            return null;
        });
    }

    /** 在 {@link #aiStep} 之后：模组的 tick 几乎都是 super 之后才做事，那时原版已经走完（bridge-hooks design.md D5）。 */
    static void tick(int handle, double[] state) {
        Copy c = at(handle);
        c.locked(() -> {
            fill(c.mob, state).tick();
            return null;
        });
    }

    static void customServerAiStep(int handle, double[] state) {
        Copy c = at(handle);
        c.locked(() -> {
            fill(c.mob, state).rmcCustomServerAiStep();
            return null;
        });
    }

    /**
     * @param forward 往前走多快（原版的 zza）
     * @return 模组自己挪了、引擎这一刻不用挪
     */
    static boolean travel(int handle, double[] state, float forward) {
        Copy c = at(handle);
        return c.locked(() -> !fill(c.mob, state).rmcTravel(new Vec3(0.0, 0.0, forward)));
    }

    /** 返回的 SpawnGroupData 引擎不用。reason 是 EntitySpawnReason 的名字。 */
    static void finalizeSpawn(int handle, double[] state, String reason, int difficulty, float effective) {
        Copy c = at(handle);
        DifficultyInstance d = new DifficultyInstance(Difficulty.values()[difficulty], effective);
        c.locked(() -> fill(c.mob, state).finalizeSpawn(ServerLevel.INSTANCE, d, EntitySpawnReason.valueOf(reason), null));
    }

    /** 引擎不说是哪只手，都算主手。返回 consumesAction。 */
    static boolean mobInteract(int handle, double[] state, float yaw, float pitch) {
        Copy c = at(handle);
        Player player = Callbacks.player(yaw, pitch);
        return c.locked(() -> fill(c.mob, state).rmcInteract(player, InteractionHand.MAIN_HAND).consumesAction());
    }

    static float soundVolume(int handle, double[] state) {
        Copy c = at(handle);
        return c.locked(() -> fill(c.mob, state).rmcSoundVolume());
    }

    /**
     * 模组自己的 Goal 的一个方法。
     *
     * @param method {@link #GOAL_METHODS} 里的位置
     * @return 没有返回值的方法返回 false
     */
    static boolean goal(int handle, double[] state, int index, int method) {
        Copy c = at(handle);
        if (index >= c.goals.size()) {
            return false;
        }
        return c.locked(() -> {
            fill(c.mob, state);
            return goal(c.goals.get(index), method);
        });
    }

    private static boolean goal(Goal g, int method) {
        switch (method) {
            case 0:
                return g.canUse();
            case 1:
                return g.canContinueToUse();
            case 2:
                g.start();
                return false;
            case 3:
                g.stop();
                return false;
            case 4:
                g.tick();
                return false;
            case 5:
                return g.isInterruptable();
            default:
                return g.requiresUpdateEveryTick();
        }
    }

    /** 落脚点打分。handle 是 0 时（引擎没说是哪一只）在原型上问。 */
    static float walkTarget(int type, int handle, double[] state, int x, int y, int z) {
        if (handle == 0) {
            return walkTarget(DEFS.get(type).prototype, x, y, z);
        }
        Copy c = at(handle);
        return c.locked(() -> walkTarget(fill(c.mob, state), x, y, z));
    }

    private static float walkTarget(Mob mob, int x, int y, int z) {
        return mob instanceof PathfinderMob p ? p.getWalkTargetValue(new BlockPos(x, y, z), ServerLevel.INSTANCE) : 0.0F;
    }

    /** 引擎的这个回调不带是哪一只，在原型上问（design.md D5）。 */
    static boolean shouldDropLoot(int type) {
        return DEFS.get(type).prototype.rmcShouldDropLoot();
    }

    /** addAdditionalSaveData 写出来的 json。 */
    static String save(int handle) {
        Copy c = at(handle);
        return c.locked(() -> {
            Json.Output out = new Json.Output();
            c.mob.rmcSave(out);
            return Json.write(out.map);
        });
    }

    /** 生成位置规则；没登记谓词的类型是真。 */
    @SuppressWarnings({"unchecked", "rawtypes"})
    static boolean spawnRule(int type, int x, int y, int z) {
        Def d = DEFS.get(type);
        if (d.spawn == null) {
            return true;
        }
        return ((SpawnPlacements.SpawnPredicate) d.spawn).test(d.type, ServerLevel.INSTANCE, EntitySpawnReason.NATURAL, new BlockPos(x, y, z),
                ServerLevel.INSTANCE.getRandom());
    }

    /** 引擎读到走桥模组登记的群系修改器类型：每个生成项 4 个字符串（类型全名、权重、最少、最多）。 */
    static String[] biomeModifier(String type, String json) {
        return BiomeModifiers.apply(type, json, Native::biomeIsIn);
    }

    // ---- Java 这边调回引擎 ----

    /** 原版 Goal 类的方法：回到引擎那条的实现。不在"包着引擎那条的 Goal"的回调里时是 false。 */
    public static boolean superGoal(int method) {
        return Native.mobSuperGoal(method);
    }

    /** `Animal`（0）、`Monster`（1）的 getWalkTargetValue：引擎的实现。 */
    public static float superWalkTarget(int kind) {
        return Native.mobSuperWalk(kind);
    }

    public static boolean hasTarget() {
        return Native.mobHasTarget();
    }

    /** 给 {@link LivingEntity} 的子类用的类型判断（{@link Entities#add} 用）。 */
    static boolean isBridged(Entity e) {
        return e instanceof Mob && BY_TYPE.containsKey(e.getType());
    }
}
