package rmctest.mobhooks;

import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.ResourceKey;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.InteractionResult;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.InsideBlockEffectApplier;
import net.minecraft.world.entity.Mob;
import net.minecraft.world.entity.MobCategory;
import net.minecraft.world.entity.animal.Animal;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.SpawnEggItem;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.FenceBlock;
import net.minecraft.world.level.block.state.BlockBehaviour;
import net.minecraft.world.level.block.state.BlockState;
import net.neoforged.bus.api.IEventBus;
import net.neoforged.fml.common.Mod;
import net.neoforged.neoforge.event.entity.EntityAttributeCreationEvent;
import net.neoforged.neoforge.registries.DeferredHolder;
import net.neoforged.neoforge.registries.DeferredItem;
import net.neoforged.neoforge.registries.DeferredRegister;
import org.apache.logging.log4j.LogManager;
import org.apache.logging.log4j.Logger;

/** 规格 compat-bridge-hooks 的场景里点名的生物，各只看一件事，见 {@link Kinds}。要给测试看的用 {@link #say} 写进日志。 */
@Mod("rmc_test_mob_hooks")
public class MobHooksMod {
    static final String ID = "rmc_test_mob_hooks";
    private static final Logger LOG = LogManager.getLogger(ID);

    /** 引擎日志里是 "[rmc_test_mob_hooks] @@ ..."。 */
    static void say(String text) {
        LOG.warn("@@ " + text);
    }

    static final DeferredRegister<EntityType<?>> ENTITIES = DeferredRegister.create(Registries.ENTITY_TYPE, ID);
    static final DeferredRegister.Items ITEMS = DeferredRegister.createItems(ID);
    static final DeferredRegister.Blocks BLOCKS = DeferredRegister.createBlocks(ID);

    private static <T extends Mob> DeferredHolder<EntityType<?>, EntityType<T>> type(String name, EntityType.EntityFactory<T> factory) {
        return ENTITIES.register(name, id -> EntityType.Builder.of(factory, MobCategory.CREATURE)
            .sized(0.5F, 0.75F)
            .clientTrackingRange(10)
            .build(ResourceKey.create(Registries.ENTITY_TYPE, id)));
    }

    static final DeferredHolder<EntityType<?>, EntityType<Kinds.Plain>> PLAIN = type("plain", Kinds.Plain::new);
    static final DeferredHolder<EntityType<?>, EntityType<Kinds.Order>> ORDER = type("order", Kinds.Order::new);
    static final DeferredHolder<EntityType<?>, EntityType<Kinds.OrderAll>> ORDER_ALL = type("order_all", Kinds.OrderAll::new);
    static final DeferredHolder<EntityType<?>, EntityType<Kinds.Walker>> WALKER = type("walker", Kinds.Walker::new);
    static final DeferredHolder<EntityType<?>, EntityType<Kinds.Strider>> STRIDER = type("strider", Kinds.Strider::new);
    static final DeferredHolder<EntityType<?>, EntityType<Kinds.Frozen>> FROZEN = type("frozen", Kinds.Frozen::new);
    static final DeferredHolder<EntityType<?>, EntityType<Kinds.Glider>> GLIDER = type("glider", Kinds.Glider::new);
    static final DeferredHolder<EntityType<?>, EntityType<Kinds.Slider>> SLIDER = type("slider", Kinds.Slider::new);
    static final DeferredHolder<EntityType<?>, EntityType<Kinds.Finalizer>> FINALIZER = type("finalizer", Kinds.Finalizer::new);
    static final DeferredHolder<EntityType<?>, EntityType<Kinds.Toucher>> TOUCHER = type("toucher", Kinds.Toucher::new);
    static final DeferredHolder<EntityType<?>, EntityType<Kinds.Wrapper>> WRAPPER = type("wrapper", Kinds.Wrapper::new);
    static final DeferredHolder<EntityType<?>, EntityType<Kinds.LateThrower>> LATE_THROWER = type("late_thrower", Kinds.LateThrower::new);
    static final DeferredHolder<EntityType<?>, EntityType<Kinds.Refuser>> REFUSER = type("refuser", Kinds.Refuser::new);
    static final DeferredHolder<EntityType<?>, EntityType<Kinds.Quiet>> QUIET = type("quiet", Kinds.Quiet::new);
    static final DeferredHolder<EntityType<?>, EntityType<Kinds.Thrower>> THROWER = type("thrower", Kinds.Thrower::new);
    static final DeferredHolder<EntityType<?>, EntityType<Kinds.BadSounds>> BAD_SOUNDS = type("bad_sounds", Kinds.BadSounds::new);

    static final DeferredItem<SpawnEggItem> FINALIZER_EGG =
        ITEMS.registerItem("finalizer_spawn_egg", p -> new SpawnEggItem(p.spawnEgg(FINALIZER.get())));
    static final DeferredItem<Probe> PROBE_USED = ITEMS.registerItem("probe_used", p -> new Probe(p, "probe_used"));
    static final DeferredItem<Probe> PROBE_PASS = ITEMS.registerItem("probe_pass", p -> new Probe(p, "probe_pass"));

    /** 对空使用时说 "use <名字>"：看右键生物以后手里的物品还用不用。 */
    static class Probe extends Item {
        private final String name;

        Probe(Item.Properties p, String name) {
            super(p);
            this.name = name;
        }

        @Override
        public InteractionResult use(Level level, Player player, InteractionHand hand) {
            say("use " + this.name);
            return InteractionResult.SUCCESS;
        }
    }

    /** 身子碰着就说 "inside"。 */
    static class Thorns extends FenceBlock {
        Thorns(BlockBehaviour.Properties p) {
            super(p);
        }

        @Override
        protected void entityInside(BlockState state, Level level, BlockPos pos, Entity entity, InsideBlockEffectApplier effects, boolean precise) {
            say("inside");
        }
    }

    public MobHooksMod(IEventBus bus) {
        ENTITIES.register(bus);
        ITEMS.register(bus);
        BLOCKS.registerBlock("thorns", Thorns::new);
        BLOCKS.register(bus);
        bus.addListener(MobHooksMod::attributes);
    }

    private static void attributes(EntityAttributeCreationEvent e) {
        e.put(PLAIN.get(), Animal.createAnimalAttributes().build());
        e.put(ORDER.get(), Animal.createAnimalAttributes().build());
        e.put(ORDER_ALL.get(), Animal.createAnimalAttributes().build());
        e.put(WALKER.get(), Animal.createAnimalAttributes().build());
        e.put(STRIDER.get(), Animal.createAnimalAttributes().build());
        e.put(FROZEN.get(), Animal.createAnimalAttributes().build());
        e.put(GLIDER.get(), Animal.createAnimalAttributes().build());
        e.put(SLIDER.get(), Animal.createAnimalAttributes().build());
        e.put(FINALIZER.get(), Animal.createAnimalAttributes().build());
        e.put(TOUCHER.get(), Animal.createAnimalAttributes().build());
        e.put(WRAPPER.get(), Animal.createAnimalAttributes().build());
        e.put(LATE_THROWER.get(), Animal.createAnimalAttributes().build());
        e.put(REFUSER.get(), Animal.createAnimalAttributes().build());
        e.put(QUIET.get(), Animal.createAnimalAttributes().build());
        e.put(THROWER.get(), Animal.createAnimalAttributes().build());
        e.put(BAD_SOUNDS.get(), Animal.createAnimalAttributes().build());
    }
}
