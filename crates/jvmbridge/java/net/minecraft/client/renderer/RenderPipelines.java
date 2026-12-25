package net.minecraft.client.renderer;

import com.mojang.renderpearl.api.pipeline.RenderPipeline;

public class RenderPipelines {
    public static final RenderPipeline GUI = new RenderPipeline("pipeline/gui");
    public static final RenderPipeline GUI_TEXTURED = new RenderPipeline("pipeline/gui_textured");
}
