package rmctest.players;

import java.util.ArrayList;
import java.util.IdentityHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import java.util.function.Function;
import net.minecraft.client.gui.screens.inventory.AbstractContainerScreen;
import net.minecraft.core.BlockPos;
import net.minecraft.core.NonNullList;
import net.minecraft.core.registries.Registries;
import net.minecraft.network.RegistryFriendlyByteBuf;
import net.minecraft.network.chat.Component;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.util.RandomSource;
import net.minecraft.world.Container;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.InteractionResult;
import net.minecraft.world.MenuProvider;
import net.minecraft.world.SimpleContainer;
import net.minecraft.world.effect.MobEffectInstance;
import net.minecraft.world.effect.MobEffects;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.MobCategory;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.flag.FeatureFlags;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.inventory.MenuType;
import net.minecraft.world.inventory.Slot;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.item.context.BlockPlaceContext;
import net.minecraft.world.item.context.UseOnContext;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.EntityBlock;
import net.minecraft.world.level.block.entity.BaseContainerBlockEntity;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.entity.BlockEntityType;
import net.minecraft.world.level.block.state.BlockBehaviour;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.redstone.Orientation;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.BlockHitResult;
import net.neoforged.bus.api.IEventBus;
import net.neoforged.fml.common.Mod;
import net.neoforged.neoforge.client.event.RegisterMenuScreensEvent;
import net.neoforged.neoforge.client.network.event.RegisterClientPayloadHandlersEvent;
import net.neoforged.neoforge.common.NeoForge;
import net.neoforged.neoforge.event.entity.player.PlayerEvent;
import net.neoforged.neoforge.event.entity.player.PlayerInteractEvent;
import net.neoforged.neoforge.event.level.BlockDropsEvent;
import net.neoforged.neoforge.event.level.BlockEvent;
import net.neoforged.neoforge.event.level.block.BreakBlockEvent;
import net.neoforged.neoforge.event.tick.LevelTickEvent;
import net.neoforged.neoforge.event.tick.PlayerTickEvent;
import net.neoforged.neoforge.event.tick.ServerTickEvent;
import net.neoforged.neoforge.network.PacketDistributor;
import net.neoforged.neoforge.network.event.RegisterPayloadHandlersEvent;
import net.neoforged.neoforge.registries.DeferredBlock;
import net.neoforged.neoforge.registries.DeferredHolder;
import net.neoforged.neoforge.registries.DeferredRegister;
import org.apache.logging.log4j.LogManager;
import org.apache.logging.log4j.Logger;

/**
 * 兼容桥几个玩家在场时的测试模组（规格 compat-bridge-players）。说的话都是日志里 "@@ " 后面的一行。
 * 玩家对象写成 "p3"，菜单写成 "m2"：每个新对象按见到的先后编一个号，同一个对象总是同一个号，整个进程不重复。
 */
@Mod("rmc_test_players")
public class PlayersMod {
    static final String ID = "rmc_test_players";
    static final Logger LOG = LogManager.getLogger(ID);
    static final DeferredRegister.Blocks BLOCKS = DeferredRegister.createBlocks(ID);
    static final DeferredRegister.Items ITEMS = DeferredRegister.createItems(ID);
    static final DeferredRegister<BlockEntityType<?>> BLOCK_ENTITIES = DeferredRegister.create(Registries.BLOCK_ENTITY_TYPE, ID);
    static final DeferredRegister<MenuType<?>> MENUS = DeferredRegister.create(Registries.MENU, ID);
    static final DeferredRegister<EntityType<?>> ENTITIES = DeferredRegister.create(Registries.ENTITY_TYPE, ID);

    static void say(String text) {
        LOG.warn("@@ " + text);
    }

    private static final Map<Player, Integer> SEEN = new IdentityHashMap<>();

    /** 这个玩家对象的号。 */
    static int number(Player p) {
        return SEEN.computeIfAbsent(p, k -> SEEN.size() + 1);
    }

    static String who(Player p) {
        return "p" + number(p);
    }

    static <B extends Block> DeferredBlock<B> block(String name, Function<BlockBehaviour.Properties, B> make) {
        return BLOCKS.registerBlock(name, make);
    }

    static <T extends Entity> DeferredHolder<EntityType<?>, EntityType<T>> entity(String name, EntityType.EntityFactory<T> make) {
        ResourceKey<EntityType<?>> key = ResourceKey.create(Registries.ENTITY_TYPE, Identifier.fromNamespaceAndPath(ID, name));
        return ENTITIES.register(name, () -> EntityType.Builder.of(make, MobCategory.MISC).sized(0.0F, 0.0F).build(key));
    }

    static final DeferredBlock<MarkerBlock> MARKER = block("marker", MarkerBlock::new);
    static final DeferredBlock<Block> BELL = block("bell", Block::new);
    static final DeferredBlock<LensBlock> LENS = block("lens", LensBlock::new);
    static final DeferredBlock<EchoBlock> ECHO = block("echo", EchoBlock::new);
    static final DeferredBlock<MeterBlock> METER =block("meter", MeterBlock::new);
    static final DeferredBlock<StoolBlock> STOOL = block("stool", StoolBlock::new);
    static final DeferredBlock<CabinetBlock> CABINET = block("cabinet", CabinetBlock::new);
    static final DeferredBlock<CabinetBlock> PANTRY = block("pantry", CabinetBlock::new);
    static final DeferredBlock<SideBlock> SIDE = block("side", SideBlock::new);
    static final DeferredBlock<HushBlock> HUSH = block("hush", p -> new HushBlock(p.randomTicks()));

    static {
        ITEMS.registerSimpleBlockItem("side", SIDE);
        ITEMS.registerItem("wand", Wand::new);
    }

    static final DeferredHolder<BlockEntityType<?>, BlockEntityType<Cabinet>> CABINET_BE =
            BLOCK_ENTITIES.register("cabinet", () -> new BlockEntityType<>(Cabinet::new, Set.of(CABINET.get(), PANTRY.get())));
    static final DeferredHolder<MenuType<?>, MenuType<CabinetMenu>> CABINET_MENU =
            MENUS.register("cabinet", () -> new MenuType<>((id, inventory) -> new CabinetMenu(id, inventory, new SimpleContainer(9), false), FeatureFlags.VANILLA_SET));
    static final DeferredHolder<EntityType<?>, EntityType<Seat>> SEAT = entity("seat", Seat::new);
    static final DeferredHolder<EntityType<?>, EntityType<Probe>> PROBE = entity("probe", Probe::new);

    public PlayersMod(IEventBus modBus) {
        BLOCKS.register(modBus);
        ITEMS.register(modBus);
        BLOCK_ENTITIES.register(modBus);
        MENUS.register(modBus);
        ENTITIES.register(modBus);
        modBus.addListener((RegisterMenuScreensEvent e) -> e.register(CABINET_MENU.get(), CabinetScreen::new));
        modBus.addListener(PlayersMod::registerPayloads);
        modBus.addListener((RegisterClientPayloadHandlersEvent e) -> e.register(Note.TYPE, (p, context) -> say("note " + p.n())));

        IEventBus bus = NeoForge.EVENT_BUS;
        bus.addListener(PlayersMod::clicked);
        // 只听 side：放下说 "event place"，挖掉说 "event break"，对空右键说 "event use …"
        bus.addListener((BlockEvent.EntityPlaceEvent e) -> {
            if (e.getPlacedBlock().is(SIDE.get())) {
                say("event place");
            }
        });
        bus.addListener((BreakBlockEvent e) -> {
            if (e.getState().is(SIDE.get())) {
                say("event break");
            }
        });
        bus.addListener((PlayerInteractEvent.RightClickItem e) -> {
            if (e.getEntity().getMainHandItem().getItem() instanceof Wand) {
                side("event use", e.getLevel(), e.getEntity());
            }
        });
        // 重生时说 "clone p1"
        bus.addListener((PlayerEvent.Clone e) -> say("clone " + who(e.getEntity())));
        bus.addListener((ServerTickEvent.Pre e) -> Ticks.serverPre++);
        bus.addListener((ServerTickEvent.Post e) -> Ticks.serverPost++);
        bus.addListener((ServerTickEvent.Post e) -> Later.tick());
        // 只听 hush，见 HushBlock
        bus.addListener((BreakBlockEvent e) -> {
            if (e.getState().is(HUSH.get())) {
                say("event break");
            }
        });
        bus.addListener((BlockDropsEvent e) -> {
            if (e.getState().is(HUSH.get())) {
                say("event drops");
            }
        });
        bus.addListener((LevelTickEvent.Pre e) -> Ticks.levelPre++);
        bus.addListener((LevelTickEvent.Post e) -> Ticks.levelPost++);
        bus.addListener((PlayerTickEvent.Pre e) -> Ticks.of(e.getEntity())[0]++);
        bus.addListener((PlayerTickEvent.Post e) -> Ticks.of(e.getEntity())[1]++);
    }

    // ---- 是谁点的 ----

    /**
     * 右键 marker 的监听，说 "click p1 0.5 64.0 0.5 minecraft:stick riding=false menu=false"：谁、在哪、主手拿着什么、坐没坐着、开没开着菜单。
     * bell 见 {@link #ring}。
     */
    private static void clicked(PlayerInteractEvent.RightClickBlock e) {
        BlockState state = e.getLevel().getBlockState(e.getPos());
        Player p = e.getEntity();
        if (state.is(MARKER.get())) {
            say("click " + who(p) + " " + p.getX() + " " + p.getY() + " " + p.getZ() + " " + p.getMainHandItem().getItem()
                    + " riding=" + p.isPassenger() + " menu=" + p.hasContainerOpen());
        } else if (state.is(BELL.get()) && p instanceof ServerPlayer player && e.getLevel() instanceof ServerLevel level) {
            ring(player, level, e.getPos());
        } else if (state.is(SIDE.get())) {
            side("click", e.getLevel(), p);
        } else if (state.is(LENS.get())) {
            String first = look(p);
            linger();
            say("peek " + e.getPos().getX() + " " + first + " " + look(p));
        }
    }

    /** "p1 m2 minecraft:stick"：谁、开着哪个菜单（没开是 m0）、主手拿着什么。桥换成了别人的话，他的手上读出来是空的。 */
    private static String look(Player p) {
        int menu = p.containerMenu instanceof CabinetMenu m ? m.number : 0;
        return who(p) + " m" + menu + " " + p.getMainHandItem().getItem();
    }

    /** 磨蹭 50 微秒，让别的线程有机会插进来。 */
    private static void linger() {
        long end = System.nanoTime() + 50_000L;
        while (System.nanoTime() < end) {
            Thread.yield();
        }
    }

    /**
     * 右键：监听说 "peek 4 p1 m2 minecraft:stick p1 m2 minecraft:stick"（方块的 x，开头看到的，磨蹭以后看到的），
     * 方块回调说一样的 "lens …"，中间还把上面一格换成新的 echo。
     */
    static class LensBlock extends Block {
        LensBlock(Properties p) {
            super(p);
        }

        @Override
        protected InteractionResult useItemOn(
                ItemStack held, BlockState state, Level level, BlockPos pos, Player player, InteractionHand hand, BlockHitResult hit) {
            String first = look(player);
            level.setBlock(pos.above(), Blocks.AIR.defaultBlockState(), 3);
            level.setBlock(pos.above(), ECHO.get().defaultBlockState(), 3);
            linger();
            say("lens " + pos.getX() + " " + first + " " + look(player));
            return InteractionResult.SUCCESS;
        }
    }

    /** 放下时说 "echo 4"（x）。从 lens 的回调里放下的话，是在那次回调里面又进来一次。 */
    static class EchoBlock extends Block {
        EchoBlock(Properties p) {
            super(p);
        }

        @Override
        protected void onPlace(BlockState state, Level level, BlockPos pos, BlockState oldState, boolean movedByPiston) {
            say("echo " + pos.getX());
        }
    }

    /** 右键 marker 的方块回调，说 "block p1 minecraft:stick"。 */
    static class MarkerBlock extends Block {
        MarkerBlock(Properties p) {
            super(p);
        }

        @Override
        protected InteractionResult useItemOn(
                ItemStack held, BlockState state, Level level, BlockPos pos, Player player, InteractionHand hand, BlockHitResult hit) {
            say("block " + who(player) + " " + player.getMainHandItem().getItem());
            return InteractionResult.SUCCESS;
        }
    }

    // ---- 哪一边 ----

    /** 说 "use client"、"use server"；isClientSide()、是不是 ServerLevel、玩家的世界几样对不上时说 "use mixed"。 */
    static void side(String what, Level level, Player p) {
        boolean client = level.isClientSide();
        boolean same = client != level instanceof ServerLevel && (p == null || p.level() == level);
        say(what + (!same ? " mixed" : client ? " client" : " server"));
    }

    /**
     * 每个回调说一句自己和哪一边。空手右键说 "use …"；手拿木棍右键什么都不看是哪一边，放一个 Probe、坐上去、给点的人发 note 9、
     * 开柜子的菜单，说 "add=true ride=true"。
     */
    static class SideBlock extends Block {
        SideBlock(Properties p) {
            super(p);
        }

        @Override
        protected InteractionResult useItemOn(
                ItemStack held, BlockState state, Level level, BlockPos pos, Player player, InteractionHand hand, BlockHitResult hit) {
            if (!held.is(Items.STICK)) {
                return InteractionResult.TRY_WITH_EMPTY_HAND;
            }
            Probe e = new Probe(PROBE.get(), level);
            e.setPos(pos.getX() + 0.5, pos.getY() + 1.0, pos.getZ() + 0.5);
            say("add=" + level.addFreshEntity(e) + " ride=" + player.startRiding(e));
            PacketDistributor.sendToPlayer((ServerPlayer) player, new Note(9));
            return InteractionResult.SUCCESS;
        }

        @Override
        protected InteractionResult useWithoutItem(BlockState state, Level level, BlockPos pos, Player player, BlockHitResult hit) {
            side("use", level, player);
            return InteractionResult.SUCCESS;
        }

        @Override
        public BlockState getStateForPlacement(BlockPlaceContext context) {
            side("placement", context.getLevel(), context.getPlayer());
            return super.getStateForPlacement(context);
        }

        @Override
        public void setPlacedBy(Level level, BlockPos pos, BlockState state, LivingEntity by, ItemStack stack) {
            side("placedBy", level, (Player) by);
        }

        @Override
        protected void onPlace(BlockState state, Level level, BlockPos pos, BlockState oldState, boolean movedByPiston) {
            side("onPlace", level, null);
        }

        @Override
        protected void affectNeighborsAfterRemoval(BlockState state, ServerLevel level, BlockPos pos, boolean movedByPiston) {
            side("removed", level, null);
        }
    }

    /**
     * 预测里都不该响的：邻居变了说 "neighbor"，计划刻说 "tick"，随机刻说 "random"，挖掉说 "event break"，掉东西说 "event drops"。
     * 右键什么都不看是哪一边：拿木棍排一个 1 刻以后的计划刻；拿碗开一个 {@link Loose}，说 "menu false"（开没开成）；
     * 空手让点的人下来，说 "off riding=false"（下来以后还坐没坐着）。
     */
    static class HushBlock extends Block {
        HushBlock(Properties p) {
            super(p);
        }

        @Override
        protected InteractionResult useItemOn(
                ItemStack held, BlockState state, Level level, BlockPos pos, Player player, InteractionHand hand, BlockHitResult hit) {
            if (held.is(Items.BOWL)) {
                say("menu " + player.openMenu(new Loose()).isPresent());
                return InteractionResult.SUCCESS;
            }
            if (!held.is(Items.STICK)) {
                return InteractionResult.TRY_WITH_EMPTY_HAND;
            }
            level.scheduleTick(pos, this, 1);
            return InteractionResult.SUCCESS;
        }

        @Override
        protected InteractionResult useWithoutItem(BlockState state, Level level, BlockPos pos, Player player, BlockHitResult hit) {
            player.stopRiding();
            say("off riding=" + player.isPassenger());
            return InteractionResult.SUCCESS;
        }

        @Override
        protected void neighborChanged(BlockState state, Level level, BlockPos pos, Block block, Orientation orientation, boolean movedByPiston) {
            say("neighbor");
        }

        @Override
        protected void tick(BlockState state, ServerLevel level, BlockPos pos, RandomSource random) {
            say("tick");
        }

        @Override
        protected void randomTick(BlockState state, ServerLevel level, BlockPos pos, RandomSource random) {
            say("random");
        }
    }

    /** 对空、对方块右键，说 "wand …"、"wandOn …"。 */
    static class Wand extends Item {
        Wand(Properties p) {
            super(p);
        }

        @Override
        public InteractionResult use(Level level, Player player, InteractionHand hand) {
            side("wand", level, player);
            return InteractionResult.SUCCESS;
        }

        @Override
        public InteractionResult useOn(UseOnContext context) {
            side("wandOn", context.getLevel(), context.getPlayer());
            return InteractionResult.SUCCESS;
        }
    }

    // ---- 网络包 ----

    private static <T extends CustomPacketPayload> CustomPacketPayload.Type<T> type(String path) {
        return new CustomPacketPayload.Type<>(Identifier.fromNamespaceAndPath(ID, path));
    }

    /** 发往服务端：说 "poke p1 5 0.5 minecraft:stick"（谁、内容、x、主手），再回一条加 1 的 note。 */
    public record Poke(int n) implements CustomPacketPayload {
        static final CustomPacketPayload.Type<Poke> TYPE = PlayersMod.type("poke");
        static final StreamCodec<RegistryFriendlyByteBuf, Poke> CODEC = StreamCodec.composite(ByteBufCodecs.VAR_INT, Poke::n, Poke::new);

        @Override
        public CustomPacketPayload.Type<Poke> type() {
            return TYPE;
        }
    }

    /** 发往客户端：说 "note 6"。 */
    public record Note(int n) implements CustomPacketPayload {
        static final CustomPacketPayload.Type<Note> TYPE = PlayersMod.type("note");
        static final StreamCodec<RegistryFriendlyByteBuf, Note> CODEC = StreamCodec.composite(ByteBufCodecs.VAR_INT, Note::n, Note::new);

        @Override
        public CustomPacketPayload.Type<Note> type() {
            return TYPE;
        }
    }

    private static void registerPayloads(RegisterPayloadHandlersEvent e) {
        e.registrar("1").playToClient(Note.TYPE, Note.CODEC).playToServer(Poke.TYPE, Poke.CODEC, (p, context) -> {
            Player player = context.player();
            say("poke " + who(player) + " " + p.n() + " " + player.getX() + " " + player.getMainHandItem().getItem());
            context.reply(new Note(p.n() + 1));
        });
    }

    private static ServerPlayer remembered;

    /**
     * 右键 bell 的监听。主手拿着木棍：记下点的人，说 "remember p1"。
     * 碗：sendToPlayer 给记下的人 note 1；
     * 钻石：sendToPlayersNear，方块的角为圆心、32 格、除了记下的人，note 2；
     * 金锭：sendToPlayersTrackingEntity，记下的人，note 3；
     * 桶：自己开一条线程 sendToPlayer 给记下的人 note 4，等它发完；
     * 三文鱼：读记下的人，说 "read p2 8.5 64.0 0.5 minecraft:bowl health=20.0 speed=false"；
     * 剪刀：改记下的人：扣 3 点血、给两个碗、冻结 40 刻、加速度，说 "change true true true"（扣血、给东西、加效果返回的）；
     * 鳕鱼：排一个 5 刻以后给点的人加速度的任务，到时候说 "later p1 true"（addEffect 返回的）。
     */
    private static void ring(ServerPlayer player, ServerLevel level, BlockPos pos) {
        ItemStack held = player.getMainHandItem();
        if (held.is(Items.STICK)) {
            remembered = player;
            // 这里不读他的位置：以后在别人的事里读到的不能靠这时留下的
            say("remember " + who(player));
        } else if (held.is(Items.BOWL)) {
            PacketDistributor.sendToPlayer(remembered, new Note(1));
        } else if (held.is(Items.DIAMOND)) {
            PacketDistributor.sendToPlayersNear(level, remembered, pos.getX(), pos.getY(), pos.getZ(), 32.0, new Note(2));
        } else if (held.is(Items.GOLD_INGOT)) {
            PacketDistributor.sendToPlayersTrackingEntity(remembered, new Note(3));
        } else if (held.is(Items.BUCKET)) {
            Thread t = new Thread(() -> PacketDistributor.sendToPlayer(remembered, new Note(4)), "rmc-test-own");
            t.start();
            try {
                t.join(5000);
            } catch (InterruptedException ex) {
                throw new IllegalStateException(ex);
            }
        } else if (held.is(Items.SALMON)) {
            ServerPlayer p = remembered;
            say("read " + who(p) + " " + p.getX() + " " + p.getY() + " " + p.getZ() + " " + p.getMainHandItem().getItem()
                    + " health=" + p.getHealth() + " speed=" + p.hasEffect(MobEffects.SPEED));
        } else if (held.is(Items.SHEARS)) {
            ServerPlayer p = remembered;
            boolean hurt = p.hurtServer(level, level.damageSources().generic(), 3.0F);
            boolean add = p.addItem(new ItemStack(Items.BOWL, 2));
            p.setTicksFrozen(40);
            say("change " + hurt + " " + add + " " + speed(p));
        } else if (held.is(Items.COD)) {
            LATER.add(new Later(player));
        }
    }

    static boolean speed(Player p) {
        return p.addEffect(new MobEffectInstance(MobEffects.SPEED, 200, 0));
    }

    private static final List<Later> LATER = new ArrayList<>();

    /** 等 5 刻的一个任务，照 MCreator 模组的 queueServerWork：在 ServerTickEvent.Post 里数。 */
    static final class Later {
        private final Player who;
        private int left = 5;

        Later(Player who) {
            this.who = who;
        }

        static void tick() {
            LATER.removeIf(l -> {
                if (--l.left > 0) {
                    return false;
                }
                say("later " + who(l.who) + " " + speed(l.who));
                return true;
            });
        }
    }

    // ---- 每刻 ----

    static final class Ticks {
        static int serverPre;
        static int serverPost;
        static int levelPre;
        static int levelPost;
        static int probe;
        /** 玩家对象的号 → Pre、Post 各几次。 */
        static final Map<Integer, int[]> PLAYERS = new TreeMap<>();

        static int[] of(Player p) {
            return PLAYERS.computeIfAbsent(number(p), k -> new int[2]);
        }
    }

    /** 哪也不去，每刻记一次。 */
    static class Probe extends Entity {
        Probe(EntityType<?> type, Level level) {
            super(type, level);
        }

        @Override
        public void tick() {
            super.tick();
            Ticks.probe++;
        }
    }

    /**
     * 右键，手拿木棍：放一个 Probe；碗：计数全部归零；钻石：说 "server 3 3 level 3 3 probe 3"（Pre、Post），
     * 再按号从小到大每个玩家说一句 "player p1 3 3"。
     */
    static class MeterBlock extends Block {
        MeterBlock(Properties p) {
            super(p);
        }

        @Override
        protected InteractionResult useItemOn(
                ItemStack held, BlockState state, Level level, BlockPos pos, Player player, InteractionHand hand, BlockHitResult hit) {
            if (!(level instanceof ServerLevel server)) {
                return InteractionResult.SUCCESS;
            }
            if (held.is(Items.STICK)) {
                Probe e = PROBE.get().create(server, null);
                e.setPos(pos.getX() + 0.5, pos.getY() + 1.0, pos.getZ() + 0.5);
                say("probe " + level.addFreshEntity(e));
            } else if (held.is(Items.BOWL)) {
                Ticks.serverPre = Ticks.serverPost = Ticks.levelPre = Ticks.levelPost = Ticks.probe = 0;
                Ticks.PLAYERS.clear();
            } else if (held.is(Items.DIAMOND)) {
                say("server " + Ticks.serverPre + " " + Ticks.serverPost + " level " + Ticks.levelPre + " " + Ticks.levelPost + " probe " + Ticks.probe);
                Ticks.PLAYERS.forEach((p, n) -> say("player p" + p + " " + n[0] + " " + n[1]));
            }
            return InteractionResult.SUCCESS;
        }
    }

    // ---- 座位 ----

    /** 没有乘客时移除自己。 */
    static class Seat extends Entity {
        Seat(EntityType<?> type, Level level) {
            super(type, level);
        }

        @Override
        public void tick() {
            super.tick();
            if (this.getPassengers().isEmpty()) {
                this.remove(RemovalReason.DISCARDED);
            }
        }
    }

    /**
     * 空手右键：这一格还没有 Seat 就放一个，让点的人骑上去。手拿木棍右键，说 "seats=1 passengers=1"（这一格里 Seat 的个数、乘客一共几个）。
     */
    static class StoolBlock extends Block {
        StoolBlock(Properties p) {
            super(p);
        }

        private static List<Seat> seats(Level level, BlockPos pos) {
            return level.getEntitiesOfClass(Seat.class, new AABB(pos));
        }

        @Override
        protected InteractionResult useItemOn(
                ItemStack held, BlockState state, Level level, BlockPos pos, Player player, InteractionHand hand, BlockHitResult hit) {
            if (!held.is(Items.STICK)) {
                return InteractionResult.TRY_WITH_EMPTY_HAND;
            }
            List<Seat> all = seats(level, pos);
            say("seats=" + all.size() + " passengers=" + all.stream().mapToInt(e -> e.getPassengers().size()).sum());
            return InteractionResult.SUCCESS;
        }

        @Override
        protected InteractionResult useWithoutItem(BlockState state, Level level, BlockPos pos, Player player, BlockHitResult hit) {
            if (level instanceof ServerLevel server && seats(level, pos).isEmpty()) {
                Seat e = SEAT.get().create(server, null);
                e.setPos(pos.getX() + 0.5, pos.getY() + 0.7, pos.getZ() + 0.5);
                if (level.addFreshEntity(e)) {
                    player.startRiding(e);
                }
            }
            return InteractionResult.SUCCESS;
        }
    }

    // ---- 柜子 ----

    /** 9 格。 */
    static class Cabinet extends BaseContainerBlockEntity {
        private NonNullList<ItemStack> items = NonNullList.withSize(9, ItemStack.EMPTY);

        Cabinet(BlockPos pos, BlockState state) {
            super(CABINET_BE.get(), pos, state);
        }

        @Override
        protected Component getDefaultName() {
            return Component.translatable("rmc_test_players.container.cabinet");
        }

        @Override
        protected NonNullList<ItemStack> getItems() {
            return this.items;
        }

        @Override
        protected void setItems(NonNullList<ItemStack> items) {
            this.items = items;
        }

        @Override
        public int getContainerSize() {
            return this.items.size();
        }

        @Override
        protected AbstractContainerMenu createMenu(int id, Inventory inventory) {
            CabinetMenu menu = new CabinetMenu(id, inventory, this, this.getBlockState().is(PANTRY.get()));
            say("open m" + menu.number + " " + who(inventory.player));
            return menu;
        }
    }

    /** 右键打开菜单。 */
    static class CabinetBlock extends Block implements EntityBlock {
        CabinetBlock(Properties p) {
            super(p);
        }

        @Override
        public BlockEntity newBlockEntity(BlockPos pos, BlockState state) {
            return new Cabinet(pos, state);
        }

        @Override
        protected InteractionResult useWithoutItem(BlockState state, Level level, BlockPos pos, Player player, BlockHitResult hit) {
            if (level.getBlockEntity(pos) instanceof MenuProvider m) {
                player.openMenu(m);
            }
            return InteractionResult.SUCCESS;
        }
    }

    /**
     * 柜子 9 格加玩家物品栏。pantry 的柜子格只收小麦，cabinet 的都收。Shift 点击在两边之间搬。
     * 柜子第 8 格放着剪刀时 stillValid 是 false。打开时说 "open m1 p1"，removed 时说 "removed m1 p1"。
     */
    static class CabinetMenu extends AbstractContainerMenu {
        private static int count;
        private final Container container;
        final int number = ++count;

        CabinetMenu(int id, Inventory inventory, Container container, boolean pantry) {
            super(CABINET_MENU.get(), id);
            checkContainerSize(container, 9);
            this.container = container;
            for (int i = 0; i < 9; i++) {
                this.addSlot(new Slot(container, i, 8 + i * 18, 18) {
                    @Override
                    public boolean mayPlace(ItemStack stack) {
                        return !pantry || stack.is(Items.WHEAT);
                    }
                });
            }
            this.addStandardInventorySlots(inventory, 8, 84);
        }

        @Override
        public ItemStack quickMoveStack(Player player, int index) {
            Slot slot = this.slots.get(index);
            if (!slot.hasItem()) {
                return ItemStack.EMPTY;
            }
            ItemStack stack = slot.getItem();
            ItemStack before = stack.copy();
            if (index < 9 ? !this.moveItemStackTo(stack, 9, 45, true) : !this.moveItemStackTo(stack, 0, 9, false)) {
                return ItemStack.EMPTY;
            }
            if (stack.isEmpty()) {
                slot.setByPlayer(ItemStack.EMPTY);
            } else {
                slot.setChanged();
            }
            return before;
        }

        @Override
        public boolean stillValid(Player player) {
            return this.container.stillValid(player) && !this.container.getItem(8).is(Items.SHEARS);
        }

        @Override
        public void removed(Player player) {
            super.removed(player);
            say("removed m" + this.number + " " + who(player));
        }
    }

    /** 不靠方块实体的菜单：预测里没有方块实体，cabinet 走不到 openMenu。要它造的时候说 "made"，不给（桥只开对着方块实体的）。 */
    static class Loose implements MenuProvider {
        @Override
        public Component getDisplayName() {
            return Component.literal("loose");
        }

        @Override
        public AbstractContainerMenu createMenu(int id, Inventory inventory, Player player) {
            say("made");
            return null;
        }
    }

    /** 没有登记界面的菜单打不开；这里不画。 */
    static class CabinetScreen extends AbstractContainerScreen<CabinetMenu> {
        CabinetScreen(CabinetMenu menu, Inventory inventory, Component title) {
            super(menu, inventory, title, 176, 166);
        }
    }
}
