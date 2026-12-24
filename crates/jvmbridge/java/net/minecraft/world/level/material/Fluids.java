package net.minecraft.world.level.material;

import java.util.Optional;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.world.level.LevelReader;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.LiquidBlock;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.StateDefinition;
import net.minecraft.resources.Identifier;

public class Fluids {
    public static final Fluid EMPTY = new Empty();
    public static final FlowingFluid FLOWING_WATER = new Liquid("flowing_water", false);
    public static final FlowingFluid WATER = new Liquid("water", false);
    public static final FlowingFluid FLOWING_LAVA = new Liquid("flowing_lava", true);
    public static final FlowingFluid LAVA = new Liquid("lava", true);

    private static final class Empty extends Fluid {
        private Empty() {
            super("empty");
        }

        @Override
        public int getTickDelay(LevelReader level) {
            return 0;
        }

        @Override
        protected boolean isEmpty() {
            return true;
        }

        @Override
        protected BlockState createLegacyBlock(FluidState fluidState) {
            return Blocks.AIR.defaultBlockState();
        }

        @Override
        public boolean isSource(FluidState fluidState) {
            return false;
        }

        @Override
        public int getAmount(FluidState fluidState) {
            return 0;
        }

        @Override
        public float getOwnHeight(FluidState fluidState) {
            return 0.0F;
        }
    }

    /** 水和岩浆各两种：源、流动的。流动的多一个 level。 */
    private static final class Liquid extends FlowingFluid {
        private final boolean lava;

        private Liquid(String name, boolean lava) {
            super(name);
            this.lava = lava;
        }

        @Override
        protected void createFluidStateDefinition(StateDefinition.Builder<Fluid, FluidState> builder) {
            super.createFluidStateDefinition(builder);
            // 父类的构造函数里就调到这里，自己的字段还没赋值，只能看名字
            if (this.toString().startsWith("minecraft:flowing_")) {
                builder.add(LEVEL);
            }
        }

        /** 岩浆在主世界是 30。 */
        @Override
        public int getTickDelay(LevelReader level) {
            return this.lava ? 30 : 5;
        }

        @Override
        public Fluid getFlowing() {
            return this.lava ? FLOWING_LAVA : FLOWING_WATER;
        }

        @Override
        public Fluid getSource() {
            return this.lava ? LAVA : WATER;
        }

        @Override
        public boolean isSame(Fluid other) {
            return other instanceof Liquid that && that.lava == this.lava;
        }

        @Override
        public boolean isSource(FluidState fluidState) {
            return !fluidState.hasProperty(LEVEL);
        }

        @Override
        public int getAmount(FluidState fluidState) {
            return fluidState.getValueOrElse(LEVEL, 8);
        }

        @Override
        protected BlockState createLegacyBlock(FluidState state) {
            int level = state.isSource() ? 0 : 8 - Math.min(state.getAmount(), 8) + (state.getValue(FALLING) ? 8 : 0);
            return (this.lava ? Blocks.LAVA : Blocks.WATER).defaultBlockState().setValue(LiquidBlock.LEVEL, level);
        }

        @Override
        public Optional<SoundEvent> getPickupSound() {
            return Optional.of(SoundEvent.createVariableRangeEvent(
                    Identifier.withDefaultNamespace(this.lava ? "item.bucket.fill_lava" : "item.bucket.fill")));
        }
    }
}
