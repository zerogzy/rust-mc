package net.minecraft.world.entity;

/** entityInside 的参数类型。原版拿它把着火、冻结攒到一起，桥里没有，这里没有方法。 */
public interface InsideBlockEffectApplier {
    InsideBlockEffectApplier NOOP = new InsideBlockEffectApplier() {};
}
