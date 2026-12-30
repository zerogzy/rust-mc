package rmctest.events;

import java.util.ArrayList;
import java.util.List;
import java.util.function.Consumer;
import net.minecraft.core.BlockPos;
import net.minecraft.util.TriState;
import net.minecraft.world.effect.MobEffectInstance;
import net.minecraft.world.effect.MobEffects;
import net.minecraft.world.entity.item.ItemEntity;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.Blocks;
import net.neoforged.bus.api.EventPriority;
import net.neoforged.bus.api.IEventBus;
import net.neoforged.bus.api.SubscribeEvent;
import net.neoforged.fml.ModContainer;
import net.neoforged.fml.common.EventBusSubscriber;
import net.neoforged.fml.common.Mod;
import net.neoforged.fml.config.ModConfig;
import net.neoforged.fml.event.config.ModConfigEvent;
import net.neoforged.fml.event.lifecycle.FMLClientSetupEvent;
import net.neoforged.fml.event.lifecycle.FMLCommonSetupEvent;
import net.neoforged.fml.event.lifecycle.FMLLoadCompleteEvent;
import net.neoforged.fml.util.thread.SidedThreadGroups;
import net.neoforged.neoforge.common.ModConfigSpec;
import net.neoforged.neoforge.common.NeoForge;
import net.neoforged.neoforge.event.ServerChatEvent;
import net.neoforged.neoforge.event.entity.item.ItemTossEvent;
import net.neoforged.neoforge.event.entity.living.LivingDamageEvent;
import net.neoforged.neoforge.event.entity.living.LivingDeathEvent;
import net.neoforged.neoforge.event.entity.player.AttackEntityEvent;
import net.neoforged.neoforge.event.entity.player.ItemEntityPickupEvent;
import net.neoforged.neoforge.event.entity.player.PlayerEvent;
import net.neoforged.neoforge.event.entity.player.PlayerInteractEvent;
import net.neoforged.neoforge.event.level.BlockDropsEvent;
import net.neoforged.neoforge.event.level.BlockEvent;
import net.neoforged.neoforge.event.level.LevelEvent;
import net.neoforged.neoforge.event.level.block.BreakBlockEvent;
import net.neoforged.neoforge.event.tick.LevelTickEvent;
import net.neoforged.neoforge.event.tick.PlayerTickEvent;
import net.neoforged.neoforge.event.tick.ServerTickEvent;
import net.neoforged.neoforge.network.event.RegisterPayloadHandlersEvent;
import org.apache.logging.log4j.LogManager;
import org.apache.logging.log4j.Logger;

/** 兼容桥事件和配置的测试模组。每个监听做的事都用 {@link #say} 写进日志，各行的写法见各个监听。 */
@Mod("rmc_test_events")
public class EventsMod {
    private static final Logger LOG = LogManager.getLogger("rmc_test_events");

    /** 引擎日志里是 "[rmc_test_events] @@ ..."。 */
    static void say(String text) {
        LOG.warn("@@ " + text);
    }

    // ---- 配置：每一种写法一项 ----

    public enum Mode {
        SLOW,
        NORMAL,
        FAST
    }

    private static final ModConfigSpec SPEC;
    private static final ModConfigSpec.BooleanValue FLAG;
    private static final ModConfigSpec.IntValue COUNT;
    private static final ModConfigSpec.DoubleValue RATIO;
    private static final ModConfigSpec.ConfigValue<String> NAME;
    private static final ModConfigSpec.EnumValue<Mode> MODE;
    private static final ModConfigSpec.ConfigValue<List<? extends String>> NAMES;
    private static final ModConfigSpec STARTUP;
    private static final ModConfigSpec.IntValue STARTUP_COUNT;

    static {
        ModConfigSpec.Builder b = new ModConfigSpec.Builder();
        b.comment("general settings").push("general");
        FLAG = b.comment("a flag").define("flag", true);
        COUNT = b.comment("a count").defineInRange("count", 5, 1, 10);
        RATIO = b.comment("a ratio").defineInRange("ratio", 0.5, 0.0, 1.0);
        NAME = b.comment("a name").define("name", "steve");
        MODE = b.comment("a mode").defineEnum("mode", Mode.NORMAL);
        // 元素不能以 bad 开头
        NAMES = b.comment("some names").defineList("names", List.of("a", "b"), () -> "", o -> o instanceof String s && !s.startsWith("bad"));
        b.pop();
        SPEC = b.build();
        ModConfigSpec.Builder s = new ModConfigSpec.Builder();
        STARTUP_COUNT = s.defineInRange("count", 7, 1, 10);
        STARTUP = s.build();
    }

    /** "<前缀> flag=… count=… ratio=… name=… mode=… names=[…, …]" */
    private static void sayConfig(String prefix) {
        say(prefix + " flag=" + FLAG.get() + " count=" + COUNT.getAsInt() + " ratio=" + RATIO.get() + " name=" + NAME.get() + " mode=" + MODE.get() + " names=" + NAMES.get());
    }

    // ---- 登记 ----

    public EventsMod(IEventBus modBus, ModContainer container) {
        container.registerConfig(ModConfig.Type.LOCAL, SPEC);
        container.registerConfig(ModConfig.Type.STARTUP, STARTUP);
        try {
            COUNT.get();
            say("early 没有抛异常");
        } catch (IllegalStateException e) {
            say("early IllegalStateException");
        }
        say("startup " + STARTUP_COUNT.get());

        // 启动阶段的事件，登记的先后和触发的先后相反
        modBus.addListener((FMLLoadCompleteEvent e) -> say("life FMLLoadCompleteEvent"));
        modBus.addListener((FMLClientSetupEvent e) -> say("life FMLClientSetupEvent"));
        modBus.addListener(this::commonSetup);
        modBus.addListener((ModConfigEvent.Loading e) -> say("life ModConfigEvent.Loading " + e.getConfig().getFileName()));
        modBus.addListener((RegisterPayloadHandlersEvent e) -> say("life RegisterPayloadHandlersEvent"));

        IEventBus bus = NeoForge.EVENT_BUS;
        // 六种写法（第六种是 Subscriber），石头："way <写法> <x> <y> <z> <方块>"
        bus.addListener((BreakBlockEvent e) -> way("lambda", e));
        bus.addListener(EventsMod::byReference);
        bus.addListener(new Consumer<BreakBlockEvent>() {
            @Override
            public void accept(BreakBlockEvent e) {
                way("anonymous", e);
            }
        });
        bus.register(new ByObject());
        bus.register(ByClass.class);

        // 石头："prio <优先级>"
        for (EventPriority p : new EventPriority[] {EventPriority.LOWEST, EventPriority.NORMAL, EventPriority.HIGHEST}) {
            bus.addListener(p, (BreakBlockEvent e) -> {
                if (e.getState().is(Blocks.STONE)) {
                    say("prio " + p);
                }
            });
        }

        // 登记错了："bad-register <异常>"
        try {
            bus.register(new Object());
            say("bad-register 没有抛异常");
        } catch (IllegalArgumentException e) {
            say("bad-register IllegalArgumentException");
        }

        // 金块：NORMAL 取消，LOW 说 "gold-low"
        bus.addListener((BreakBlockEvent e) -> {
            if (e.getState().is(Blocks.GOLD_BLOCK)) {
                e.setCanceled(true);
            }
        });
        bus.addListener(EventPriority.LOW, (BreakBlockEvent e) -> {
            if (e.getState().is(Blocks.GOLD_BLOCK)) {
                say("gold-low");
            }
        });
        // 铁块：前一个抛异常，后一个说 "iron-after"
        bus.addListener((BreakBlockEvent e) -> {
            if (e.getState().is(Blocks.IRON_BLOCK)) {
                throw new IllegalStateException("iron");
            }
        });
        bus.addListener((BreakBlockEvent e) -> {
            if (e.getState().is(Blocks.IRON_BLOCK)) {
                say("iron-after");
            }
        });
        // "place <x> <y> <z> <方块>"；钻石块取消
        bus.addListener((BlockEvent.EntityPlaceEvent e) -> {
            say("place " + at(e.getPos()) + " " + e.getPlacedBlock().getBlock());
            if (e.getPlacedBlock().is(Blocks.DIAMOND_BLOCK)) {
                e.setCanceled(true);
            }
        });
        // "left|right <x> <y> <z> <面> <手> <物品>"，"use <手> <物品>"
        bus.addListener((PlayerInteractEvent.LeftClickBlock e) -> say("left " + click(e)));
        bus.addListener((PlayerInteractEvent.RightClickBlock e) -> say("right " + click(e)));
        bus.addListener((PlayerInteractEvent.RightClickItem e) -> say("use " + e.getHand() + " " + e.getItemStack().getItem()));
        // "interact <种类> <手>"，"attack <种类>"；手里是木棍时取消攻击
        bus.addListener((PlayerInteractEvent.EntityInteract e) -> say("interact " + e.getTarget().typeHolder().getRegisteredName() + " " + e.getHand()));
        bus.addListener((AttackEntityEvent e) -> {
            say("attack " + e.getTarget().typeHolder().getRegisteredName());
            if (e.getEntity().getMainHandItem().is(Items.STICK)) {
                e.setCanceled(true);
            }
        });
        // 石头的挖掘速度乘 2；LOWEST 说 "speed <原来的> <新的>"
        bus.addListener((PlayerEvent.BreakSpeed e) -> {
            if (e.getState().is(Blocks.STONE)) {
                e.setNewSpeed(e.getNewSpeed() * 2.0F);
            }
        });
        bus.addListener(EventPriority.LOWEST, (PlayerEvent.BreakSpeed e) -> {
            if (e.getState().is(Blocks.STONE)) {
                say("speed " + e.getOriginalSpeed() + " " + e.getNewSpeed());
            }
        });
        // 泥土多掉一个钻石
        bus.addListener((BlockDropsEvent e) -> {
            if (e.getState().is(Blocks.DIRT)) {
                BlockPos p = e.getPos();
                e.getDrops().add(new ItemEntity(e.getLevel(), p.getX() + 0.5, p.getY() + 0.5, p.getZ() + 0.5, new ItemStack(Items.DIAMOND)));
            }
        });
        // 不许捡圆石；"picked <物品> <原来的数量> <剩下的数量>"；"toss <物品> <数量>"，木棍取消
        bus.addListener((ItemEntityPickupEvent.Pre e) -> {
            if (e.getItemEntity().getItem().is(Items.COBBLESTONE)) {
                e.setCanPickup(TriState.FALSE);
            }
        });
        bus.addListener((ItemEntityPickupEvent.Post e) ->
                say("picked " + e.getOriginalStack().getItem() + " " + e.getOriginalStack().getCount() + " " + e.getCurrentStack().getCount()));
        bus.addListener((ItemTossEvent e) -> {
            ItemStack s = e.getEntity().getItem();
            say("toss " + s.getItem() + " " + s.getCount());
            if (s.is(Items.STICK)) {
                e.setCanceled(true);
            }
        });
        // 玩家 "damage <多少>"，生物 "mob-damage <种类> <多少> <原来的>"，"death"，"clone <是不是死亡>"
        bus.addListener((LivingDamageEvent.Post e) -> say(e.getEntity() instanceof Player
                ? "damage " + e.getHealthDamage()
                : "mob-damage " + e.getEntity().typeHolder().getRegisteredName() + " " + e.getHealthDamage() + " " + e.getOriginalDamage()));
        bus.addListener((LivingDeathEvent e) -> say("death " + (e.getEntity() instanceof Player ? "player" : e.getEntity().typeHolder().getRegisteredName())));
        bus.addListener((PlayerEvent.Clone e) -> say("clone " + e.isWasDeath()));
        bus.addListener((LevelEvent.Load e) -> say("level load"));
        bus.addListener((LevelEvent.Save e) -> say("level save"));
        bus.addListener((LevelEvent.Unload e) -> say("level unload"));
        // 右键绿宝石块：上面一格换成玻璃，"glass <读回来的方块>"
        bus.addListener((PlayerInteractEvent.RightClickBlock e) -> {
            if (e.getLevel().getBlockState(e.getPos()).is(Blocks.EMERALD_BLOCK)) {
                BlockPos up = e.getPos().above();
                e.getLevel().setBlock(up, Blocks.GLASS.defaultBlockState(), 3);
                say("glass " + e.getLevel().getBlockState(up).getBlock());
            }
        });
        // 右键红石块：10 刻以后给速度 200 刻等级 1
        bus.addListener((PlayerInteractEvent.RightClickBlock e) -> {
            if (e.getLevel().getBlockState(e.getPos()).is(Blocks.REDSTONE_BLOCK)) {
                Player player = e.getEntity();
                queueServerWork(10, () -> {
                    say("work");
                    player.addEffect(new MobEffectInstance(MobEffects.SPEED, 200, 1));
                });
            }
        });
        // 每刻："tick <哪一个>"，服务端 Post 是 "tick server.post <刻数> <是不是服务端线程组>"
        bus.addListener((ServerTickEvent.Pre e) -> {
            say("tick server.pre");
            around("server.pre", e.getServer().overworld());
        });
        bus.addListener((LevelTickEvent.Pre e) -> {
            say("tick level.pre");
            around("level.pre", e.getLevel());
        });
        bus.addListener((PlayerTickEvent.Pre e) -> say("tick player.pre"));
        bus.addListener((PlayerTickEvent.Post e) -> say("tick player.post"));
        bus.addListener((LevelTickEvent.Post e) -> {
            say("tick level.post");
            around("level.post", e.getLevel());
        });
        bus.addListener((ServerTickEvent.Post e) -> {
            around("server.post", e.getServer().overworld());
            say("tick server.post " + e.getServer().getTickCount() + " " + (Thread.currentThread().getThreadGroup() == SidedThreadGroups.SERVER));
            List<Work> due = new ArrayList<>();
            for (Work w : WORK) {
                if (--w.ticks == 0) {
                    due.add(w);
                }
            }
            due.forEach(w -> w.action.run());
            WORK.removeAll(due);
        });
    }

    /** 同 rmc_test_early 的 around：它的 flipper 放着时说上面那格是什么，写成 "around <事件> events <那格>"。 */
    private static void around(String event, Level level) {
        BlockPos at = new BlockPos(5, 64, 5);
        if (level.getBlockState(at).getBlock().toString().contains("flipper")) {
            say("around " + event + " events " + level.getBlockState(at.above()).getBlock());
        }
    }

    private void commonSetup(FMLCommonSetupEvent e) {
        say("life FMLCommonSetupEvent");
        sayConfig("config");
        e.enqueueWork(() -> say("enqueued"));
    }

    // ---- 照 MCreator 的 queueServerWork ----

    private static final class Work {
        final Runnable action;
        int ticks;

        Work(Runnable action, int ticks) {
            this.action = action;
            this.ticks = ticks;
        }
    }

    private static final List<Work> WORK = new ArrayList<>();

    static void queueServerWork(int tick, Runnable action) {
        if (Thread.currentThread().getThreadGroup() == SidedThreadGroups.SERVER) {
            WORK.add(new Work(action, tick));
        }
    }

    // ---- 监听的几种写法 ----

    static void way(String how, BreakBlockEvent e) {
        if (e.getState().is(Blocks.STONE)) {
            say("way " + how + " " + at(e.getPos()) + " " + e.getState().getBlock());
        }
    }

    private static void byReference(BreakBlockEvent e) {
        way("reference", e);
    }

    static class ByObject {
        @SubscribeEvent
        public void onBreak(BreakBlockEvent e) {
            way("object", e);
        }
    }

    static class ByClass {
        @SubscribeEvent
        public static void onBreak(BreakBlockEvent e) {
            way("class", e);
        }

        /** 引擎没有这个事件。 */
        @SubscribeEvent
        public static void onChat(ServerChatEvent e) {
            say("chat");
        }
    }

    @EventBusSubscriber(modid = "rmc_test_events")
    static class Subscriber {
        @SubscribeEvent
        public static void onBreak(BreakBlockEvent e) {
            way("subscriber", e);
        }
    }

    private static String at(BlockPos p) {
        return p.getX() + " " + p.getY() + " " + p.getZ();
    }

    private static String click(PlayerInteractEvent e) {
        return at(e.getPos()) + " " + e.getFace() + " " + e.getHand() + " " + e.getItemStack().getItem();
    }
}
