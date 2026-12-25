package net.minecraft.network.syncher;

import net.rmc.Extra;

/** 单机里实体只有一份，不用同步；要登记同步数据的模组用到时再加。 */
public class SynchedEntityData {
    @Extra
    private SynchedEntityData() {}

    public static class Builder {
        @Extra
        public Builder() {}
    }
}
