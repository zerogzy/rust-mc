package rmctest.items;

import java.util.function.Consumer;
import java.util.function.Function;
import java.util.function.UnaryOperator;
import net.minecraft.ChatFormatting;
import net.minecraft.core.component.DataComponents;
import net.minecraft.core.particles.ParticleTypes;
import net.minecraft.network.chat.Component;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.InteractionResult;
import net.minecraft.world.effect.MobEffectInstance;
import net.minecraft.world.effect.MobEffects;
import net.minecraft.world.entity.EntitySpawnReason;
import net.minecraft.world.entity.EntityTypes;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.food.FoodProperties;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.item.TooltipFlag;
import net.minecraft.world.item.alchemy.PotionContents;
import net.minecraft.world.item.alchemy.Potions;
import net.minecraft.world.item.component.Consumables;
import net.minecraft.world.item.component.TooltipDisplay;
import net.minecraft.world.item.consume_effects.ApplyStatusEffectsConsumeEffect;
import net.minecraft.world.item.consume_effects.RemoveStatusEffectsConsumeEffect;
import net.minecraft.world.item.context.UseOnContext;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.neoforged.bus.api.IEventBus;
import net.neoforged.fml.common.Mod;
import net.neoforged.neoforge.registries.DeferredRegister;

/** 兼容桥物品的测试模组：规格 compat-bridge-items 的场景里点名的物品。没有监听任何事件。 */
@Mod("rmc_test_items")
public class ItemsMod {
    static final DeferredRegister.Items ITEMS = DeferredRegister.createItems("rmc_test_items");

    /** 没特别说的食物都是营养 4、饱和系数 0.5。 */
    static final FoodProperties FOOD = new FoodProperties.Builder().nutrition(4).saturationModifier(0.5F).build();

    static final UnaryOperator<Item.Properties> EDIBLE = p -> p.food(FOOD);
    static final UnaryOperator<Item.Properties> NOTHING = p -> p;

    static void item(String name, Function<Item.Properties, Item> make, UnaryOperator<Item.Properties> with) {
        ITEMS.registerItem(name, p -> make.apply(with.apply(p)));
    }

    /** 吃完做的事。 */
    interface Finish {
        ItemStack run(ItemStack stack, ServerLevel level, LivingEntity eater, UnaryOperator<ItemStack> eat);
    }

    /** 重写 finishUsingItem 的食物；eat 是 super。 */
    static class FinishItem extends Item {
        private final Finish finish;

        FinishItem(Properties p, Finish finish) {
            super(p);
            this.finish = finish;
        }

        @Override
        public ItemStack finishUsingItem(ItemStack stack, Level level, LivingEntity eater) {
            return level instanceof ServerLevel server
                    ? this.finish.run(stack, server, eater, s -> super.finishUsingItem(s, level, eater))
                    : super.finishUsingItem(stack, level, eater);
        }
    }

    static void finish(String name, Finish f) {
        item(name, p -> new FinishItem(p, f), EDIBLE);
    }

    public ItemsMod(IEventBus bus) {
        // 属性
        item("snack", Item::new, p -> p.stacksTo(16)
                .food(new FoodProperties.Builder().nutrition(4).saturationModifier(0.3F).alwaysEdible().build(),
                        Consumables.defaultFood().consumeSeconds(0.8F).build())
                .usingConvertsTo(Items.BOWL));
        item("plain_food", Item::new, EDIBLE);
        item("drink", Item::new, p -> p.component(DataComponents.CONSUMABLE, Consumables.defaultDrink().build()));
        item("effects", Item::new, p -> p.food(FOOD, Consumables.defaultFood()
                .onConsume(new ApplyStatusEffectsConsumeEffect(new MobEffectInstance(MobEffects.SPEED, 200, 1)))
                .onConsume(new RemoveStatusEffectsConsumeEffect(MobEffects.POISON))
                .build()));

        // 吃完
        finish("glow", (s, level, eater, eat) -> {
            ItemStack out = eat.apply(s);
            eater.addEffect(new MobEffectInstance(MobEffects.GLOWING, 100));
            return out;
        });
        finish("swap", (s, level, eater, eat) -> new ItemStack(Items.DIAMOND));
        finish("throw_late", (s, level, eater, eat) -> {
            eat.apply(s);
            throw new IllegalStateException("late");
        });
        finish("throw_early", (s, level, eater, eat) -> {
            throw new IllegalStateException("early");
        });
        finish("player_cmds", (s, level, eater, eat) -> {
            ItemStack out = eat.apply(s);
            Player player = (Player) eater;
            player.addEffect(new MobEffectInstance(MobEffects.STRENGTH, 300, 1));
            player.removeEffect(MobEffects.POISON);
            player.setTicksFrozen(100);
            player.hurtServer(level, level.damageSources().generic(), 2.0F);
            player.sendSystemMessage(Component.literal("hello"));
            player.addItem(new ItemStack(Items.DIAMOND));
            return out;
        });
        finish("ignite", (s, level, eater, eat) -> {
            ItemStack out = eat.apply(s);
            eater.igniteForSeconds(3.0F);
            return out;
        });
        finish("world_cmds", (s, level, eater, eat) -> {
            ItemStack out = eat.apply(s);
            level.addParticle(ParticleTypes.SONIC_BOOM, eater.getX(), eater.getY(), eater.getZ(), 0.0, 2.0, 0.0);
            level.explode(null, eater.getX(), eater.getY(), eater.getZ(), 2.0F, Level.ExplosionInteraction.TNT);
            EntityTypes.CHICKEN.spawn(level, eater.blockPosition(), EntitySpawnReason.MOB_SUMMONED);
            return out;
        });
        // 引擎没有的原版效果
        finish("missing_effect",(s, level, eater, eat) -> {
            ItemStack out = eat.apply(s);
            eater.addEffect(new MobEffectInstance(MobEffects.LEVITATION, 100));
            return out;
        });

        // 使用
        item("to_gold", ToGold::new, NOTHING);
        item("picky_food", PickyFood::new, EDIBLE);
        item("chisel", Chisel::new, p -> p.durability(50));
        item("glow_wand", GlowWand::new, NOTHING);
        item("labelled", Labelled::new, NOTHING);
        item("potion_kit", PotionKit::new, NOTHING);
        ITEMS.register(bus);
    }

    /** 对空使用：消耗一个，手里换成金锭。 */
    static class ToGold extends Item {
        ToGold(Properties p) {
            super(p);
        }

        @Override
        public InteractionResult use(Level level, Player player, InteractionHand hand) {
            player.getItemInHand(hand).consume(1, player);
            return InteractionResult.SUCCESS.heldItemTransformedTo(new ItemStack(Items.GOLD_INGOT));
        }
    }

    /** 对空使用：说出手上这一叠装的药水，再灌一瓶水，放到手上读回来、给玩家一瓶、掉一瓶、手里换成它。 */
    static class PotionKit extends Item {
        PotionKit(Properties p) {
            super(p);
        }

        @Override
        public InteractionResult use(Level level, Player player, InteractionHand hand) {
            say(player, "given", player.getItemInHand(hand));
            ItemStack water = new ItemStack(Items.POTION);
            water.set(DataComponents.POTION_CONTENTS, new PotionContents(Potions.WATER));
            say(player, "made", water);
            player.setItemInHand(hand, water.copy());
            say(player, "held", player.getItemInHand(hand));
            player.addItem(water.copy());
            Block.popResource(level, player.blockPosition(), water.copy());
            return InteractionResult.SUCCESS.heldItemTransformedTo(water);
        }

        private static void say(Player player, String what, ItemStack stack) {
            PotionContents c = stack.get(DataComponents.POTION_CONTENTS);
            String has = c == null ? "none" : c.is(Potions.WATER) ? "water" : c.potion().map(p -> p.getRegisteredName()).orElse("empty");
            player.sendSystemMessage(Component.literal(what + " " + stack.is(Items.POTION) + " " + has));
        }
    }

    /** 潜行时不吃。 */
    static class PickyFood extends Item {
        PickyFood(Properties p) {
            super(p);
        }

        @Override
        public InteractionResult use(Level level, Player player, InteractionHand hand) {
            return player.isShiftKeyDown() ? InteractionResult.FAIL : super.use(level, player, hand);
        }
    }

    /** 右键石头换成圆石，磨损 1。 */
    static class Chisel extends Item {
        Chisel(Properties p) {
            super(p);
        }

        @Override
        public InteractionResult useOn(UseOnContext c) {
            if (!c.getLevel().getBlockState(c.getClickedPos()).is(Blocks.STONE)) {
                return InteractionResult.PASS;
            }
            c.getLevel().setBlockAndUpdate(c.getClickedPos(), Blocks.COBBLESTONE.defaultBlockState());
            c.getItemInHand().hurtAndBreak(1, c.getPlayer(), c.getHand());
            return InteractionResult.SUCCESS;
        }
    }

    /** 右键生物：给它发光 100 刻。 */
    static class GlowWand extends Item {
        GlowWand(Properties p) {
            super(p);
        }

        @Override
        public InteractionResult interactLivingEntity(ItemStack stack, Player player, LivingEntity target, InteractionHand hand) {
            target.addEffect(new MobEffectInstance(MobEffects.GLOWING, 100));
            return InteractionResult.SUCCESS;
        }
    }

    /** 提示：灰色的翻译键 tip.rmc_test_items.count，参数是数量和 "x"；写死的 "literal line"，没有颜色。 */
    static class Labelled extends Item {
        Labelled(Properties p) {
            super(p);
        }

        @Override
        public void appendHoverText(ItemStack stack, TooltipContext context, TooltipDisplay display, Consumer<Component> out, TooltipFlag flag) {
            out.accept(Component.translatable("tip.rmc_test_items.count", stack.getCount(), "x").withStyle(ChatFormatting.GRAY));
            out.accept(Component.literal("literal line"));
        }
    }
}
