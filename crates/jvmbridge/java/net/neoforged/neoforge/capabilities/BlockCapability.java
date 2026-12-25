package net.neoforged.neoforge.capabilities;

import net.minecraft.core.Direction;
import net.minecraft.resources.Identifier;

/** 只有名字：引擎的漏斗直接存取方块实体的格子，不走能力（compat-bridge-3 design.md D4）。 */
public final class BlockCapability<T, C> {
    private final Identifier name;

    private BlockCapability(Identifier name) {
        this.name = name;
    }

    public static <T, C> BlockCapability<T, C> create(Identifier name, Class<T> typeClass, Class<C> contextClass) {
        return new BlockCapability<>(name);
    }

    public static <T> BlockCapability<T, Direction> createSided(Identifier name, Class<T> typeClass) {
        return create(name, typeClass, Direction.class);
    }

    public Identifier name() {
        return this.name;
    }
}
