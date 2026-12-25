package com.mojang.renderpearl.api.pipeline;

import net.rmc.Extra;

/** 只是个名字：界面都由引擎的一条管线画。 */
public class RenderPipeline {
    private final String location;

    @Extra
    public RenderPipeline(String location) {
        this.location = location;
    }

    @Override
    public String toString() {
        return this.location;
    }
}
