package net.minecraft.world.level.material;

import java.util.Optional;
import net.minecraft.core.Holder;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.tags.TagKey;
import net.minecraft.world.level.LevelReader;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.StateDefinition;
import net.rmc.Extra;

public abstract class Fluid {
    protected final StateDefinition<Fluid, FluidState> stateDefinition;
    private final Holder.Reference<Fluid> holder;
    private FluidState defaultFluidState;

    /** 原版在注册时才有名字，这里直接给。 */
    @Extra
    protected Fluid(String name) {
        this.holder = new Holder.Reference<>(ResourceKey.create(Registries.FLUID, Identifier.withDefaultNamespace(name)), this);
        StateDefinition.Builder<Fluid, FluidState> builder = new StateDefinition.Builder<>(this);
        this.createFluidStateDefinition(builder);
        this.stateDefinition = builder.build(FluidState::new);
        this.registerDefaultState(this.stateDefinition.any());
    }

    protected void createFluidStateDefinition(StateDefinition.Builder<Fluid, FluidState> builder) {}

    public StateDefinition<Fluid, FluidState> getStateDefinition() {
        return this.stateDefinition;
    }

    protected final void registerDefaultState(FluidState state) {
        this.defaultFluidState = state;
    }

    public final FluidState defaultFluidState() {
        return this.defaultFluidState;
    }

    public abstract int getTickDelay(LevelReader level);

    protected boolean isEmpty() {
        return false;
    }

    protected abstract BlockState createLegacyBlock(FluidState fluidState);

    public abstract boolean isSource(FluidState fluidState);

    /** 1 到 8，源是 8，空是 0。 */
    public abstract int getAmount(FluidState fluidState);

    public abstract float getOwnHeight(FluidState fluidState);

    public boolean isSame(Fluid other) {
        return other == this;
    }

    public boolean is(TagKey<Fluid> tag) {
        return this.holder.is(tag);
    }

    public Optional<SoundEvent> getPickupSound() {
        return Optional.empty();
    }

    public Holder.Reference<Fluid> builtInRegistryHolder() {
        return this.holder;
    }

    @Override
    public String toString() {
        return this.holder.key().identifier().toString();
    }
}
