package net.minecraft.world.damagesource;

import net.rmc.Extra;

/** 引擎还没有让模组造成的伤害，只留名字。 */
public final class DamageType {
    private final String msgId;

    @Extra
    public DamageType(String msgId) {
        this.msgId = msgId;
    }

    public String msgId() {
        return this.msgId;
    }
}
