package net.neoforged.neoforge.common.damagesource;

/** 照 NeoForge 26.3 的同名接口。 */
@FunctionalInterface
public interface IReductionFunction {
    float modify(DamageContainer container, float reductionIn);
}
