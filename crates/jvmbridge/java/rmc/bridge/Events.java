package rmc.bridge;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeSet;
import java.util.function.BooleanSupplier;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.util.TriState;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.damagesource.DamageSources;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.item.ItemEntity;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.Vec3;
import net.neoforged.bus.api.Event;
import net.neoforged.bus.api.EventPriority;
import net.neoforged.bus.api.ICancellableEvent;
import net.neoforged.fml.event.config.ModConfigEvent;
import net.neoforged.fml.event.lifecycle.FMLClientSetupEvent;
import net.neoforged.fml.event.lifecycle.FMLCommonSetupEvent;
import net.neoforged.fml.event.lifecycle.FMLLoadCompleteEvent;
import net.neoforged.neoforge.capabilities.RegisterCapabilitiesEvent;
import net.neoforged.neoforge.client.event.EntityRenderersEvent;
import net.neoforged.neoforge.client.event.RegisterMenuScreensEvent;
import net.neoforged.neoforge.client.network.event.RegisterClientPayloadHandlersEvent;
import net.neoforged.neoforge.common.NeoForge;
import net.neoforged.neoforge.common.damagesource.DamageContainer;
import net.neoforged.neoforge.event.entity.item.ItemTossEvent;
import net.neoforged.neoforge.event.entity.living.LivingDamageEvent;
import net.neoforged.neoforge.event.entity.living.LivingDeathEvent;
import net.neoforged.neoforge.event.entity.living.LivingIncomingDamageEvent;
import net.neoforged.neoforge.event.entity.player.AttackEntityEvent;
import net.neoforged.neoforge.event.entity.player.ItemEntityPickupEvent;
import net.neoforged.neoforge.event.entity.player.PlayerEvent;
import net.neoforged.neoforge.event.entity.player.PlayerInteractEvent;
import net.neoforged.neoforge.event.level.BlockDropsEvent;
import net.neoforged.neoforge.event.level.BlockEvent;
import net.neoforged.neoforge.event.level.LevelEvent;
import net.neoforged.neoforge.event.level.block.BreakBlockEvent;
import net.neoforged.neoforge.event.server.ServerStartingEvent;
import net.neoforged.neoforge.event.tick.LevelTickEvent;
import net.neoforged.neoforge.event.tick.PlayerTickEvent;
import net.neoforged.neoforge.event.tick.ServerTickEvent;
import net.neoforged.neoforge.network.event.RegisterPayloadHandlersEvent;
import net.rmc.Bus;
import net.rmc.MobShell;
import net.rmc.Todo;

/** 引擎的事件变成 NeoForge 的事件（compat-bridge-2 design.md D2）。 */
public final class Events {
    private Events() {}

    // 和 Rust 的 event.rs 一一对应
    private static final int BREAK = 0;
    private static final int DROPS = 1;
    private static final int PLACE = 2;
    private static final int LEFT_BLOCK = 3;
    private static final int RIGHT_BLOCK = 4;
    private static final int RIGHT_ITEM = 5;
    private static final int INTERACT = 6;
    private static final int ATTACK = 7;
    private static final int SPEED = 8;
    private static final int CLONE = 9;
    private static final int DAMAGE = 10;
    private static final int DEATH = 11;
    private static final int PICK_PRE = 12;
    private static final int PICK_POST = 13;
    private static final int TOSS = 14;
    private static final int LOAD = 15;
    private static final int SAVE = 16;
    private static final int UNLOAD = 17;
    private static final int INCOMING = 18;
    private static final int DAMAGE_PRE = 19;

    // 每刻的，和 Rust 的 ticks.rs 一一对应，一个一位
    private static final int SERVER_PRE = 1;
    private static final int LEVEL_PRE = 1 << 1;
    private static final int LEVEL_POST = 1 << 2;
    private static final int SERVER_POST = 1 << 3;
    private static final int PLAYER_PRE = 1 << 4;
    private static final int PLAYER_POST = 1 << 5;

    private static final Map<Class<?>, Integer> TICKS = Map.of(
            ServerTickEvent.Pre.class, SERVER_PRE,
            LevelTickEvent.Pre.class, LEVEL_PRE,
            LevelTickEvent.Post.class, LEVEL_POST,
            ServerTickEvent.Post.class, SERVER_POST,
            PlayerTickEvent.Pre.class, PLAYER_PRE,
            PlayerTickEvent.Post.class, PLAYER_POST);

    private static final Map<Class<?>, Integer> KINDS = Map.ofEntries(
            Map.entry(BreakBlockEvent.class, BREAK),
            Map.entry(BlockDropsEvent.class, DROPS),
            Map.entry(BlockEvent.EntityPlaceEvent.class, PLACE),
            Map.entry(PlayerInteractEvent.LeftClickBlock.class, LEFT_BLOCK),
            Map.entry(PlayerInteractEvent.RightClickBlock.class, RIGHT_BLOCK),
            Map.entry(PlayerInteractEvent.RightClickItem.class, RIGHT_ITEM),
            Map.entry(PlayerInteractEvent.EntityInteract.class, INTERACT),
            Map.entry(AttackEntityEvent.class, ATTACK),
            Map.entry(PlayerEvent.BreakSpeed.class, SPEED),
            Map.entry(PlayerEvent.Clone.class, CLONE),
            Map.entry(LivingDamageEvent.Post.class, DAMAGE),
            Map.entry(LivingDeathEvent.class, DEATH),
            Map.entry(LivingIncomingDamageEvent.class, INCOMING),
            Map.entry(LivingDamageEvent.Pre.class, DAMAGE_PRE),
            Map.entry(ItemEntityPickupEvent.Pre.class, PICK_PRE),
            Map.entry(ItemEntityPickupEvent.Post.class, PICK_POST),
            Map.entry(ItemTossEvent.class, TOSS),
            Map.entry(LevelEvent.Load.class, LOAD),
            // 单机里打开世界就是开服务端
            Map.entry(ServerStartingEvent.class, LOAD),
            Map.entry(LevelEvent.Save.class, SAVE),
            Map.entry(LevelEvent.Unload.class, UNLOAD));

    /** 启动阶段触发的，都在模组总线上。 */
    private static final Set<Class<?>> STARTUP = new HashSet<>(Set.of(
            RegisterCapabilitiesEvent.class, RegisterPayloadHandlersEvent.class, RegisterClientPayloadHandlersEvent.class,
            ModConfigEvent.Loading.class, RegisterMenuScreensEvent.class,
            EntityRenderersEvent.RegisterRenderers.class, FMLCommonSetupEvent.class, FMLClientSetupEvent.class, FMLLoadCompleteEvent.class,
            // 走桥的生物（compat-bridge-4）：模组提交内容时对它发，见 ModLoading.commit
            EntityRenderersEvent.RegisterLayerDefinitions.class, net.neoforged.neoforge.event.entity.EntityAttributeCreationEvent.class,
            net.neoforged.neoforge.event.entity.RegisterSpawnPlacementsEvent.class,
            net.neoforged.neoforge.event.BuildCreativeModeTabContentsEvent.class));

    /** 模组 → 它在哪些（事件，优先级）上有监听，数字见 {@link #key}。 */
    private static final Map<String, Set<Integer>> WANTED = new HashMap<>();
    /** 已经告诉引擎的模组：之后才登记的监听，引擎那边没订阅过的收不到。 */
    private static final Set<String> SEALED = new HashSet<>();
    private static final Set<String> WARNED = new HashSet<>();

    private static int key(int kind, EventPriority p) {
        return kind * 8 + p.ordinal();
    }

    /** 登记了一个监听。 */
    public static synchronized void added(boolean modBus, String mod, Class<?> type, EventPriority priority) {
        Integer tick = TICKS.get(type);
        if (tick != null) {
            Native.tickWanted(tick);
            return;
        }
        Integer kind = KINDS.get(type);
        if (kind == null) {
            // 模组自己的事件由模组自己触发，不用管
            if (!(modBus && STARTUP.contains(type)) && type.getName().startsWith("net.neoforged.") && WARNED.add(mod + " " + type.getName())) {
                Native.log(1, "模组 " + mod + " 监听 " + type.getName() + "，这个事件还没有对到引擎，不会触发");
            }
            return;
        }
        boolean isNew = WANTED.computeIfAbsent(mod, m -> new TreeSet<>()).add(key(kind, priority));
        if (isNew && SEALED.contains(mod)) {
            Native.log(1, "模组 " + mod + " 在启动以后才监听 " + type.getName() + "（" + priority + "），引擎来不及订阅，不会触发");
        }
    }

    static synchronized void forget(String mod) {
        WANTED.remove(mod);
    }

    /** 这个模组要引擎订阅的（事件 × 8 + 优先级）。 */
    static synchronized int[] wanted(String mod) {
        SEALED.add(mod);
        return WANTED.getOrDefault(mod, Set.of()).stream().mapToInt(Integer::intValue).toArray();
    }

    // ---- 触发 ----

    private static final BooleanSupplier HAS_TIME = () -> true;
    private static final int[] GO = {0};
    private static final int[] CANCEL = {1};

    private static Bus game() {
        return (Bus) NeoForge.EVENT_BUS;
    }

    /** 一刻里服务端和世界的四个点，which 是 TICKS 里的编号。 */
    static void moment(int which) {
        MinecraftServer server = MinecraftServer.INSTANCE;
        ServerLevel level = ServerLevel.INSTANCE;
        game().fireAll(switch (which) {
            case SERVER_PRE -> new ServerTickEvent.Pre(HAS_TIME, server);
            case LEVEL_PRE -> new LevelTickEvent.Pre(HAS_TIME, level);
            case LEVEL_POST -> new LevelTickEvent.Post(HAS_TIME, level);
            case SERVER_POST -> new ServerTickEvent.Post(HAS_TIME, server);
            default -> throw new IllegalArgumentException("没有编号是 " + which + " 的每刻事件");
        });
    }

    /** 每刻每个玩家一次。 */
    static void playerTick(float yaw, float pitch) {
        Player p = Callbacks.player(yaw, pitch);
        game().fireAll(new PlayerTickEvent.Pre(p));
        game().fireAll(new PlayerTickEvent.Post(p));
    }

    /**
     * 别的事件。
     *
     * @param i 整数，各事件的内容见下面
     * @param d 朝向，后面是各事件自己的
     * @param text 伤害来源或者生物的种类
     * @return 第一个数是取消没取消，后面是改过的值
     */
    static int[] event(String mod, int kind, int priority, int[] i, double[] d, String text) {
        String before = ModLoading.enter(mod);
        try {
            return fire(mod, kind, EventPriority.values()[priority], i, d, text);
        } finally {
            ModLoading.enter(before);
        }
    }

    private static int[] fire(String mod, int kind, EventPriority prio, int[] i, double[] d, String text) {
        ServerLevel level = ServerLevel.INSTANCE;
        Player player = Callbacks.player((float) d[0], (float) d[1]);
        BlockPos pos = switch (kind) {
            case BREAK, DROPS, PLACE, LEFT_BLOCK, RIGHT_BLOCK, SPEED -> new BlockPos(i[0], i[1], i[2]);
            default -> null;
        };
        switch (kind) {
            case BREAK:
                return post(mod, prio, new BreakBlockEvent(level, pos, Ids.state(i[3]), player));
            case DROPS:
                return drops(mod, prio, i, pos, player);
            case PLACE:
                return post(mod, prio, new BlockEvent.EntityPlaceEvent(level, pos, Ids.state(i[3]), player));
            case LEFT_BLOCK: {
                var e = new PlayerInteractEvent.LeftClickBlock(player, pos, null, PlayerInteractEvent.LeftClickBlock.Action.START);
                game().fire(e, mod, prio);
                // 原版 useItem 不许就不开始挖；只不许 useBlock 时照样挖
                return e.isCanceled() || e.getUseItem() == TriState.FALSE ? CANCEL : GO;
            }
            case RIGHT_BLOCK: {
                BlockHitResult hit = new BlockHitResult(new Vec3(d[2], d[3], d[4]), Direction.from3DDataValue(i[3]), pos, i[4] != 0);
                var e = new PlayerInteractEvent.RightClickBlock(player, InteractionHand.MAIN_HAND, pos, hit);
                game().fire(e, mod, prio);
                boolean block = e.getUseBlock() == TriState.FALSE;
                boolean item = e.getUseItem() == TriState.FALSE;
                if (!e.isCanceled() && block != item) {
                    Todo.once("RightClickBlock 只不许方块或只不许物品");
                }
                return e.isCanceled() || block && item ? CANCEL : GO;
            }
            case RIGHT_ITEM:
                return post(mod, prio, new PlayerInteractEvent.RightClickItem(player, i[0] == 0 ? InteractionHand.MAIN_HAND : InteractionHand.OFF_HAND));
            case INTERACT:
                return post(mod, prio, new PlayerInteractEvent.EntityInteract(player, InteractionHand.MAIN_HAND, mob(i[0], d, text), Vec3.ZERO));
            case ATTACK:
                return post(mod, prio, new AttackEntityEvent(player, mob(i[0], d, text)));
            case SPEED: {
                var e = new PlayerEvent.BreakSpeed(player, Ids.state(i[3]), Float.intBitsToFloat(i[4]), pos);
                e.setNewSpeed(Float.intBitsToFloat(i[5]));
                game().fire(e, mod, prio);
                return new int[] {e.isCanceled() ? 1 : 0, Float.floatToRawIntBits(e.getNewSpeed())};
            }
            case CLONE:
                return post(mod, prio, new PlayerEvent.Clone(player, People.previous(), i[0] != 0));
            case DAMAGE: {
                return post(mod, prio, new LivingDamageEvent.Post(
                        hurt(i[0], d, text, player), DamageSources.rmcOf(text.split(" ", 2)[0]), (float) d[6], (float) d[7]));
            }
            case DEATH: {
                LivingEntity who = i[0] < 0 ? player : mob(i[0], d, text);
                var e = new LivingDeathEvent(who, DamageSources.rmcOf(i[0] < 0 ? text : i[1] != 0 ? "player" : "generic"));
                // 取消了又给了血量的活下来：引擎要这个血量
                float health = who.rmcWhileDying(() -> game().fire(e, mod, prio));
                return new int[] {e.isCanceled() ? 1 : 0, Float.floatToRawIntBits(health)};
            }
            case INCOMING: {
                DamageContainer c = container(d, text);
                c.setPostAttackInvulnerabilityTicks(i[1]);
                var e = new LivingIncomingDamageEvent(hurt(i[0], d, text, player), c);
                game().fire(e, mod, prio);
                return new int[] {e.isCanceled() ? 1 : 0, Float.floatToRawIntBits(c.getNewDamage()), c.getPostAttackInvulnerabilityTicks()};
            }
            case DAMAGE_PRE: {
                DamageContainer c = container(d, text);
                game().fire(new LivingDamageEvent.Pre(hurt(i[0], d, text, player), c), mod, prio);
                return new int[] {0, Float.floatToRawIntBits(c.getNewDamage())};
            }
            case PICK_PRE: {
                var e = new ItemEntityPickupEvent.Pre(player, onGround(player.position(), stack(i, 0)));
                e.setCanPickup(TriState.values()[i[3]]);
                game().fire(e, mod, prio);
                return new int[] {0, e.canPickup().ordinal()};
            }
            case PICK_POST:
                return post(mod, prio, new ItemEntityPickupEvent.Post(player, onGround(player.position(), stack(i, 3)), stack(i, 0)));
            case TOSS:
                return post(mod, prio, new ItemTossEvent(onGround(player.position(), stack(i, 0)), player));
            case LOAD:
                game().fire(new LevelEvent.Load(level), mod, prio);
                return post(mod, prio, new ServerStartingEvent(MinecraftServer.INSTANCE));
            case SAVE:
                return post(mod, prio, new LevelEvent.Save(level));
            case UNLOAD:
                return post(mod, prio, new LevelEvent.Unload(level));
            default:
                throw new IllegalArgumentException("没有编号是 " + kind + " 的事件");
        }
    }

    private static int[] post(String mod, EventPriority prio, Event e) {
        game().fire(e, mod, prio);
        return e instanceof ICancellableEvent c && c.isCanceled() ? CANCEL : GO;
    }

    /** 受伤的是谁。text 是来源，生物的后面接种类。 */
    private static LivingEntity hurt(int id, double[] d, String text, Player player) {
        return id < 0 ? player : mob(id, d, text.split(" ", 2)[1]);
    }

    /** d：第 6 个是现在的伤害，第 7 个是一开始的。 */
    private static DamageContainer container(double[] d, String text) {
        DamageContainer c = new DamageContainer(DamageSources.rmcOf(text.split(" ", 2)[0]), (float) d[7]);
        c.setNewDamage(Math.max((float) d[6], 0.0F));
        return c;
    }

    private static MobShell mob(int id, double[] d, String type) {
        return new MobShell(EntityType.rmcOf(type), id, new Vec3(d[2], d[3], d[4]), (float) d[5]);
    }

    /** 从第 at 个数开始的 [物品, 数量, 磨损]。 */
    private static ItemStack stack(int[] i, int at) {
        return i[at + 1] <= 0 ? ItemStack.EMPTY : new ItemStack(Ids.item(i[at]), i[at + 1], i[at + 2], -1);
    }

    private static ItemEntity onGround(Vec3 p, ItemStack s) {
        return new ItemEntity(ServerLevel.INSTANCE, p.x, p.y, p.z, s);
    }

    /**
     * i：x、y、z、方块、是不是玩家挖的，后面每三个数一叠。返回取消没取消，后面每四个数一叠：原来是第几叠（新加的 -1）、物品、数量、磨损。
     */
    private static int[] drops(String mod, EventPriority prio, int[] i, BlockPos pos, Player player) {
        List<ItemEntity> list = new ArrayList<>();
        List<ItemStack> old = new ArrayList<>();
        Vec3 center = new Vec3(pos.getX() + 0.5, pos.getY() + 0.5, pos.getZ() + 0.5);
        for (int at = 5; at < i.length; at += 3) {
            ItemStack s = stack(i, at);
            old.add(s);
            list.add(onGround(center, s));
        }
        boolean byPlayer = i[4] != 0;
        Entity breaker = byPlayer ? player : null;
        var e = new BlockDropsEvent(ServerLevel.INSTANCE, pos, Ids.state(i[3]), list, breaker, byPlayer ? player.getMainHandItem() : ItemStack.EMPTY);
        game().fire(e, mod, prio);
        List<ItemStack> now = list.stream().map(ItemEntity::getItem).filter(s -> !s.isEmpty()).toList();
        int[] out = new int[1 + now.size() * 4];
        out[0] = e.isCanceled() ? 1 : 0;
        for (int k = 0; k < now.size(); k++) {
            ItemStack s = now.get(k);
            int from = -1;
            for (int o = 0; o < old.size(); o++) {
                from = old.get(o) == s ? o : from;
            }
            out[k * 4 + 1] = from;
            out[k * 4 + 2] = Ids.id(s.getItem());
            out[k * 4 + 3] = s.getCount();
            out[k * 4 + 4] = s.getDamageValue();
        }
        return out;
    }
}
