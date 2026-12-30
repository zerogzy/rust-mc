package rmctest.mobs;

import com.mojang.serialization.MapCodec;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.InteractionResult;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.MobCategory;
import net.minecraft.world.entity.SpawnPlacementTypes;
import net.minecraft.world.entity.ai.attributes.Attributes;
import net.minecraft.world.entity.animal.Animal;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.CreativeModeTabs;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.SpawnEggItem;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.levelgen.Heightmap;
import net.neoforged.bus.api.IEventBus;
import net.neoforged.fml.common.Mod;
import net.neoforged.neoforge.client.event.EntityRenderersEvent;
import net.neoforged.neoforge.common.world.BiomeModifier;
import net.neoforged.neoforge.event.BuildCreativeModeTabContentsEvent;
import net.neoforged.neoforge.event.entity.EntityAttributeCreationEvent;
import net.neoforged.neoforge.event.entity.RegisterSpawnPlacementsEvent;
import net.neoforged.neoforge.registries.DeferredHolder;
import net.neoforged.neoforge.registries.DeferredItem;
import net.neoforged.neoforge.registries.DeferredRegister;
import net.neoforged.neoforge.registries.NeoForgeRegistries;
import org.apache.logging.log4j.LogManager;
import org.apache.logging.log4j.Logger;

/**
 * 走桥生物的测试模组（compat-bridge-4）。各种生物：
 * <ul>
 * <li>{@code hopper}：规格里的那只，类里重写的回调都在它身上；Goal 只有原版的四条。
 * <li>{@code plain}：只有原版 Goal、一个回调都不重写的，用来看"不进 JVM"。
 * <li>{@code scaredy}：一条继承 PanicGoal、重写 canUse 的。
 * <li>{@code jumper}：一条直接继承 Goal 的，进世界 10 刻以后跳。
 * <li>{@code walker}：一条直接继承 Goal 的，开始时让导航往 x 正方向走 4 格。
 * <li>{@code broken}：构造函数抛异常的。
 * </ul>
 * 做了什么都用 {@link #say} 写进日志。开关是三个物品，对空使用一次翻一次。
 */
@Mod("rmc_test_mobs")
public class MobsMod {
    static final String ID = "rmc_test_mobs";
    private static final Logger LOG = LogManager.getLogger(ID);

    /** 引擎日志里是 "[rmc_test_mobs] @@ ..."。 */
    static void say(String text) {
        LOG.warn("@@ " + text);
    }

    // ---- 开关 ----

    static boolean throwAiStep;
    static boolean slowAiStep;
    static boolean throwCanUse;
    static boolean throwSetupAnim;
    static boolean peekWorld;
    static boolean slowBuild;

    static final DeferredRegister<EntityType<?>> ENTITIES = DeferredRegister.create(Registries.ENTITY_TYPE, ID);
    static final DeferredRegister.Items ITEMS = DeferredRegister.createItems(ID);
    static final DeferredRegister<SoundEvent> SOUNDS = DeferredRegister.create(Registries.SOUND_EVENT, ID);
    static final DeferredRegister<MapCodec<? extends BiomeModifier>> MODIFIERS =
        DeferredRegister.create(NeoForgeRegistries.Keys.BIOME_MODIFIER_SERIALIZERS, ID);

    private static <T extends net.minecraft.world.entity.Entity> DeferredHolder<EntityType<?>, EntityType<T>> type(
        String name, EntityType.EntityFactory<T> factory) {
        return ENTITIES.register(name, id -> EntityType.Builder.of(factory, MobCategory.CREATURE)
            .sized(0.5F, 0.75F)
            .eyeHeight(0.6F)
            .clientTrackingRange(10)
            .build(ResourceKey.create(Registries.ENTITY_TYPE, id)));
    }

    static final DeferredHolder<EntityType<?>, EntityType<Hopper>> HOPPER = type("hopper", Hopper::new);
    static final DeferredHolder<EntityType<?>, EntityType<Kinds.Plain>> PLAIN = type("plain", Kinds.Plain::new);
    static final DeferredHolder<EntityType<?>, EntityType<Kinds.Scaredy>> SCAREDY = type("scaredy", Kinds.Scaredy::new);
    static final DeferredHolder<EntityType<?>, EntityType<Kinds.Jumper>> JUMPER = type("jumper", Kinds.Jumper::new);
    static final DeferredHolder<EntityType<?>, EntityType<Kinds.Walker>> WALKER = type("walker", Kinds.Walker::new);
    static final DeferredHolder<EntityType<?>, EntityType<Kinds.Broken>> BROKEN = type("broken", Kinds.Broken::new);

    private static DeferredHolder<SoundEvent, SoundEvent> sound(String name) {
        return SOUNDS.register(name, () -> SoundEvent.createVariableRangeEvent(Identifier.fromNamespaceAndPath(ID, name)));
    }

    static final DeferredHolder<SoundEvent, SoundEvent> SAY = sound("hopper.say");
    static final DeferredHolder<SoundEvent, SoundEvent> BABY = sound("hopper.baby");
    static final DeferredHolder<SoundEvent, SoundEvent> HURT = sound("hopper.hurt");

    static final DeferredItem<SpawnEggItem> HOPPER_EGG =
        ITEMS.registerItem("hopper_spawn_egg", p -> new SpawnEggItem(p.spawnEgg(HOPPER.get())));

    static {
        ITEMS.registerItem("throw_ai_step", p -> new Switch(p, "throw_ai_step"));
        ITEMS.registerItem("slow_ai_step", p -> new Switch(p, "slow_ai_step"));
        ITEMS.registerItem("throw_can_use", p -> new Switch(p, "throw_can_use"));
        ITEMS.registerItem("throw_setup_anim", p -> new Switch(p, "throw_setup_anim"));
        ITEMS.registerItem("peek_world", p -> new Switch(p, "peek_world"));
        ITEMS.registerItem("slow_build", p -> new Switch(p, "slow_build"));
        ITEMS.registerItem("report", p -> new Switch(p, "report"));
        MODIFIERS.register("add_spawn", () -> AddSpawn.CODEC);
    }

    /** 对空使用翻一次开关；{@code report} 说出 Java 里活着的副本数。 */
    static class Switch extends Item {
        private final String name;

        Switch(Item.Properties p, String name) {
            super(p);
            this.name = name;
        }

        @Override
        public InteractionResult use(Level level, Player player, InteractionHand hand) {
            switch (this.name) {
                case "throw_ai_step" -> say("switch throw_ai_step=" + (throwAiStep = !throwAiStep));
                case "slow_ai_step" -> say("switch slow_ai_step=" + (slowAiStep = !slowAiStep));
                case "throw_can_use" -> say("switch throw_can_use=" + (throwCanUse = !throwCanUse));
                case "throw_setup_anim" -> say("switch throw_setup_anim=" + (throwSetupAnim = !throwSetupAnim));
                case "peek_world" -> say("switch peek_world=" + (peekWorld = !peekWorld));
                case "slow_build" -> say("switch slow_build=" + (slowBuild = !slowBuild));
                default -> say("copies=" + rmc.bridge.Mobs.copies());
            }
            return InteractionResult.SUCCESS;
        }
    }

    public MobsMod(IEventBus bus) {
        ENTITIES.register(bus);
        ITEMS.register(bus);
        SOUNDS.register(bus);
        MODIFIERS.register(bus);
        bus.addListener(MobsMod::attributes);
        bus.addListener(MobsMod::tabs);
        bus.addListener(MobsMod::placements);
        bus.addListener(MobsMod::layers);
        bus.addListener(MobsMod::renderers);
    }

    private static void attributes(EntityAttributeCreationEvent e) {
        e.put(HOPPER.get(), Animal.createAnimalAttributes().add(Attributes.MAX_HEALTH, 6.0).add(Attributes.MOVEMENT_SPEED, 0.3).build());
        e.put(PLAIN.get(), Animal.createAnimalAttributes().build());
        e.put(SCAREDY.get(), Animal.createAnimalAttributes().build());
        e.put(JUMPER.get(), Animal.createAnimalAttributes().build());
        e.put(WALKER.get(), Animal.createAnimalAttributes().build());
        e.put(BROKEN.get(), Animal.createAnimalAttributes().build());
    }

    private static void tabs(BuildCreativeModeTabContentsEvent e) {
        say("tab " + e.getTabKey().identifier());
        if (e.getTabKey() == CreativeModeTabs.SPAWN_EGGS) {
            e.accept(HOPPER_EGG.get());
        }
    }

    /** 脚下是草方块且亮度大于 8。 */
    private static void placements(RegisterSpawnPlacementsEvent e) {
        e.register(HOPPER.get(), SpawnPlacementTypes.ON_GROUND, Heightmap.Types.MOTION_BLOCKING_NO_LEAVES,
            (type, level, reason, pos, random) -> level.getBlockState(pos.below()).is(Blocks.GRASS_BLOCK) && level.getRawBrightness(pos, 0) > 8,
            RegisterSpawnPlacementsEvent.Operation.AND);
    }

    private static void layers(EntityRenderersEvent.RegisterLayerDefinitions e) {
        e.registerLayerDefinition(HopperModel.MAIN, HopperModel::main);
        e.registerLayerDefinition(HopperModel.BABY, HopperModel::baby);
    }

    private static void renderers(EntityRenderersEvent.RegisterRenderers e) {
        e.registerEntityRenderer(HOPPER.get(), HopperRenderer::new);
    }
}
