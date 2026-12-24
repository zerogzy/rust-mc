package net.minecraft.world.damagesource;

import net.minecraft.core.Holder;

public class DamageSource {
    private final Holder<DamageType> type;

    public DamageSource(Holder<DamageType> type) {
        this.type = type;
    }

    public DamageType type() {
        return this.type.value();
    }

    public Holder<DamageType> typeHolder() {
        return this.type;
    }

    public String getMsgId() {
        return this.type().msgId();
    }

    @Override
    public String toString() {
        return "DamageSource (" + this.getMsgId() + ")";
    }
}
