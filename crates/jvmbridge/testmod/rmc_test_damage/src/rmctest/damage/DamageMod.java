package rmctest.damage;

import java.util.List;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.InteractionResult;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.Item;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.neoforged.bus.api.EventPriority;
import net.neoforged.bus.api.IEventBus;
import net.neoforged.bus.api.SubscribeEvent;
import net.neoforged.fml.common.Mod;
import net.neoforged.neoforge.common.NeoForge;
import net.neoforged.neoforge.event.entity.living.LivingDamageEvent;
import net.neoforged.neoforge.event.entity.living.LivingDeathEvent;
import net.neoforged.neoforge.event.entity.living.LivingIncomingDamageEvent;
import net.neoforged.neoforge.event.level.block.BreakBlockEvent;
import net.neoforged.neoforge.registries.DeferredRegister;
import org.apache.logging.log4j.LogManager;
import org.apache.logging.log4j.Logger;

/**
 * 规格 compat-bridge-hooks 里受伤、死亡事件和 receiveCanceled 的测试模组。
 *
 * <p>四个伤害事件每次都先说一行，"谁" 是 player 或种类的全名：
 * <ul>
 * <li>"incoming 谁 现在的伤害 原来的伤害"
 * <li>"pre 谁 要扣的 原来的伤害"
 * <li>"post 谁 扣掉的血 原来的伤害"
 * <li>"death 谁"
 * </ul>
 * 说完以后做什么看 {@link #mode}，对空使用物品 mode_* 换。
 *
 * <p>破坏方块的监听按方块分，各说一行 "break 名字"，见 {@link #listeners}。
 */
@Mod("rmc_test_damage")
public class DamageMod {
    private static final Logger LOG = LogManager.getLogger("rmc_test_damage");
    static final DeferredRegister.Items ITEMS = DeferredRegister.createItems("rmc_test_damage");

    /** off：什么都不做；cancel：取消受伤；change：3 改成 6 再改成 2；spare：取消死亡、留 4 点血；no_invul：受伤以后没有无敌时间。 */
    static final List<String> MODES = List.of("off", "cancel", "change", "spare", "no_invul");
    static String mode = "off";

    /** 引擎日志里是 "[rmc_test_damage] @@ ..."。 */
    static void say(String text) {
        LOG.warn("@@ " + text);
    }

    static class ModeItem extends Item {
        private final String name;

        ModeItem(Item.Properties p, String name) {
            super(p);
            this.name = name;
        }

        @Override
        public InteractionResult use(Level level, Player player, InteractionHand hand) {
            mode = this.name;
            say("mode " + mode);
            return InteractionResult.SUCCESS;
        }
    }

    private static String who(LivingEntity e) {
        return e instanceof Player ? "player" : e.typeHolder().getRegisteredName();
    }

    public DamageMod(IEventBus modBus) {
        for (String name : MODES) {
            ITEMS.registerItem("mode_" + name, p -> new ModeItem(p, name));
        }
        ITEMS.register(modBus);

        IEventBus bus = NeoForge.EVENT_BUS;
        bus.addListener((LivingIncomingDamageEvent e) -> {
            say("incoming " + who(e.getEntity()) + " " + e.getAmount() + " " + e.getOriginalAmount());
            switch (mode) {
                case "cancel" -> e.setCanceled(true);
                case "change" -> e.setAmount(6.0F);
                case "no_invul" -> e.setInvulnerabilityTicks(0);
                default -> {}
            }
        });
        bus.addListener((LivingDamageEvent.Pre e) -> {
            say("pre " + who(e.getEntity()) + " " + e.getNewDamage() + " " + e.getOriginalDamage());
            if (mode.equals("change")) {
                e.setNewDamage(2.0F);
            }
        });
        bus.addListener((LivingDamageEvent.Post e) ->
            say("post " + who(e.getEntity()) + " " + e.getHealthDamage() + " " + e.getOriginalDamage()));
        bus.addListener((LivingDeathEvent e) -> {
            say("death " + who(e.getEntity()));
            if (mode.equals("spare")) {
                e.setCanceled(true);
                e.getEntity().setHealth(4.0F);
            }
        });
        listeners(bus);
    }

    // ---------------- 收得到取消了的事件 ----------------

    private static void on(IEventBus bus, EventPriority priority, boolean receiveCanceled, Block block, String name, Boolean cancel) {
        bus.addListener(priority, receiveCanceled, (BreakBlockEvent e) -> hear(e, block, name, cancel));
    }

    /** 破坏 block 时说 "break 名字"；cancel 不是 null 时改成取消、不取消。 */
    static void hear(BreakBlockEvent e, Block block, String name, Boolean cancel) {
        if (e.getState().is(block)) {
            say("break " + name);
            if (cancel != null) {
                e.setCanceled(cancel);
            }
        }
    }

    private static void listeners(IEventBus bus) {
        EventPriority same = EventPriority.NORMAL;
        // 圆石：同一档，甲取消，乙没说要收，丙要收、改回不取消，丁没说要收
        on(bus, same, false, Blocks.COBBLESTONE, "a", true);
        on(bus, same, false, Blocks.COBBLESTONE, "b", null);
        on(bus, same, true, Blocks.COBBLESTONE, "c", false);
        on(bus, same, false, Blocks.COBBLESTONE, "d", null);
        // 砖块：丙只看，不改回来
        on(bus, same, false, Blocks.BRICKS, "a", true);
        on(bus, same, false, Blocks.BRICKS, "b", null);
        on(bus, same, true, Blocks.BRICKS, "c", null);
        // 砂岩：甲、丙不在同一档
        on(bus, EventPriority.HIGH, false, Blocks.SANDSTONE, "a", true);
        on(bus, EventPriority.NORMAL, false, Blocks.SANDSTONE, "b", null);
        on(bus, EventPriority.LOW, true, Blocks.SANDSTONE, "c", false);
        // 石砖：乙、丙用注解登记
        on(bus, same, false, Blocks.STONE_BRICKS, "a", true);
        bus.register(Deaf.class);
        bus.register(Hearing.class);
    }

    static class Deaf {
        @SubscribeEvent
        public static void onBreak(BreakBlockEvent e) {
            hear(e, Blocks.STONE_BRICKS, "b", null);
        }
    }

    static class Hearing {
        @SubscribeEvent(receiveCanceled = true)
        public static void onBreak(BreakBlockEvent e) {
            hear(e, Blocks.STONE_BRICKS, "c", false);
        }
    }
}
