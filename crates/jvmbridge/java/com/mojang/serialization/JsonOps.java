package com.mojang.serialization;

import com.google.gson.JsonElement;
import net.rmc.Extra;

/** DFU 的同名类，只当记号用：桥里没有 Gson，它什么也做不了。模组的数据生成代码（游戏里不跑）会取 INSTANCE。 */
@Extra
public class JsonOps implements DynamicOps<JsonElement> {
    public static final JsonOps INSTANCE = new JsonOps(false);
    public static final JsonOps COMPRESSED = new JsonOps(true);

    private final boolean compressed;

    protected JsonOps(boolean compressed) {
        this.compressed = compressed;
    }

    public boolean compressMaps() {
        return this.compressed;
    }

    @Override
    public String toString() {
        return "JSON";
    }
}
