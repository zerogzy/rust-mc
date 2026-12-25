package rmctest.nolayer;

import net.minecraft.client.model.EntityModel;
import net.minecraft.client.model.geom.ModelLayerLocation;
import net.minecraft.client.model.geom.ModelPart;
import net.minecraft.client.renderer.entity.EntityRendererProvider;
import net.minecraft.client.renderer.entity.MobRenderer;
import net.minecraft.client.renderer.entity.state.LivingEntityRenderState;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.entity.AgeableMob;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.MobCategory;
import net.minecraft.world.entity.animal.Animal;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.Level;
import net.neoforged.bus.api.IEventBus;
import net.neoforged.fml.common.Mod;
import net.neoforged.neoforge.client.event.EntityRenderersEvent;
import net.neoforged.neoforge.event.entity.EntityAttributeCreationEvent;
import net.neoforged.neoforge.registries.DeferredHolder;
import net.neoforged.neoforge.registries.DeferredRegister;

/** 渲染器要一个没登记的层的生物（compat-bridge-4「层没登记」）：建客户端内容时该报错。单独一个模组，免得别的测试也建不了客户端内容。 */
@Mod("rmc_test_mob_nolayer")
public class NoLayerMod {
    static final String ID = "rmc_test_mob_nolayer";
    static final ModelLayerLocation MISSING = new ModelLayerLocation(Identifier.fromNamespaceAndPath(ID, "ghost"), "missing");

    static final DeferredRegister<EntityType<?>> ENTITIES = DeferredRegister.create(Registries.ENTITY_TYPE, ID);
    static final DeferredHolder<EntityType<?>, EntityType<Ghost>> GHOST = ENTITIES.register("ghost",
        id -> EntityType.Builder.of(Ghost::new, MobCategory.CREATURE).sized(0.5F, 0.5F).build(ResourceKey.create(Registries.ENTITY_TYPE, id)));

    public NoLayerMod(IEventBus bus) {
        ENTITIES.register(bus);
        bus.addListener((EntityAttributeCreationEvent e) -> e.put(GHOST.get(), Animal.createAnimalAttributes().build()));
        bus.addListener((EntityRenderersEvent.RegisterRenderers e) -> e.registerEntityRenderer(GHOST.get(), GhostRenderer::new));
    }

    static class Ghost extends Animal {
        Ghost(EntityType<Ghost> type, Level level) {
            super(type, level);
        }

        @Override
        public AgeableMob getBreedOffspring(ServerLevel level, AgeableMob partner) {
            return null;
        }

        @Override
        public boolean isFood(ItemStack itemStack) {
            return false;
        }
    }

    static class GhostModel extends EntityModel<LivingEntityRenderState> {
        GhostModel(ModelPart root) {
            super(root);
        }
    }

    static class GhostRenderer extends MobRenderer<Ghost, LivingEntityRenderState, GhostModel> {
        GhostRenderer(EntityRendererProvider.Context context) {
            super(context, new GhostModel(context.bakeLayer(MISSING)), 0.3F);
        }

        @Override
        public LivingEntityRenderState createRenderState() {
            return new LivingEntityRenderState();
        }

        @Override
        public Identifier getTextureLocation(LivingEntityRenderState state) {
            return Identifier.fromNamespaceAndPath(ID, "textures/entity/ghost.png");
        }
    }
}
