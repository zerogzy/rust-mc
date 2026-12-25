package net.minecraft.client.gui.screens;

import net.minecraft.client.gui.Font;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.network.chat.Component;
import net.rmc.Extra;

/** 只有画的那一半：按键、鼠标、按钮在引擎那边，模组自己加的按钮还不行（compat-bridge-3 design.md D6）。 */
public abstract class Screen {
    protected final Component title;
    protected final Font font = Font.INSTANCE;
    public int width;
    public int height;

    protected Screen(Component title) {
        this.title = title;
    }

    public Component getTitle() {
        return this.title;
    }

    public final void init(int width, int height) {
        this.width = width;
        this.height = height;
        this.init();
    }

    protected void init() {}

    public void removed() {}

    public boolean isPauseScreen() {
        return true;
    }

    public void extractRenderState(GuiGraphicsExtractor graphics, int mouseX, int mouseY, float a) {}

    /** 变暗的底由引擎画。 */
    public void extractBackground(GuiGraphicsExtractor graphics, int mouseX, int mouseY, float a) {}

    public boolean isInGameUi() {
        return false;
    }

    /** 窗口大小变了才重新排。 */
    @Extra
    public final void rmcResize(int width, int height) {
        if (this.width != width || this.height != height) {
            this.init(width, height);
        }
    }
}
