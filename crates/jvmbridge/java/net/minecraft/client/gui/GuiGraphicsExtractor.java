package net.minecraft.client.gui;

import com.mojang.renderpearl.api.pipeline.RenderPipeline;
import net.minecraft.client.renderer.RenderPipelines;
import net.minecraft.network.chat.Component;
import net.minecraft.resources.Identifier;
import net.minecraft.world.item.ItemStack;
import net.rmc.Extra;
import net.rmc.Todo;
import org.joml.Matrix3x2fStack;
import rmc.bridge.Native;
import rmc.bridge.Texts;

/** 每个画法记进引擎的表，这一帧画完再由引擎照着画（compat-bridge-3 design.md D6）。 */
public class GuiGraphicsExtractor {
    private final Matrix3x2fStack pose = new Matrix3x2fStack(16);
    private final int width;
    private final int height;

    @Extra
    public GuiGraphicsExtractor(int width, int height) {
        this.width = width;
        this.height = height;
    }

    public int guiWidth() {
        return this.width;
    }

    public int guiHeight() {
        return this.height;
    }

    public Matrix3x2fStack pose() {
        return this.pose;
    }

    /** 引擎按先后画，不用分层。 */
    public void nextStratum() {}

    public void enableScissor(int x0, int y0, int x1, int y1) {
        Todo.once("界面画法的裁剪（enableScissor）");
    }

    public void disableScissor() {}

    public void horizontalLine(int x0, int x1, int y, int col) {
        this.fill(Math.min(x0, x1), y, Math.max(x0, x1) + 1, y + 1, col);
    }

    public void verticalLine(int x, int y0, int y1, int col) {
        this.fill(x, Math.min(y0, y1) + 1, x + 1, Math.max(y0, y1), col);
    }

    public void fill(int x0, int y0, int x1, int y1, int col) {
        this.fill(RenderPipelines.GUI, x0, y0, x1, y1, col);
    }

    public void fill(RenderPipeline pipeline, int x0, int y0, int x1, int y1, int col) {
        int x = this.pose.rmcX();
        int y = this.pose.rmcY();
        Native.guiFill(x + Math.min(x0, x1), y + Math.min(y0, y1), x + Math.max(x0, x1), y + Math.max(y0, y1), col);
    }

    public void fillGradient(int x0, int y0, int x1, int y1, int col1, int col2) {
        Todo.once("渐变的色块（fillGradient，按上面的颜色画）");
        this.fill(x0, y0, x1, y1, col1);
    }

    public void outline(int x, int y, int width, int height, int color) {
        this.fill(x, y, x + width, y + 1, color);
        this.fill(x, y + height - 1, x + width, y + height, color);
        this.fill(x, y + 1, x + 1, y + height - 1, color);
        this.fill(x + width - 1, y + 1, x + width, y + height - 1, color);
    }

    // ---- 文字 ----

    public void text(Font font, String str, int x, int y, int color) {
        this.text(font, str, x, y, color, true);
    }

    public void text(Font font, String str, int x, int y, int color, boolean dropShadow) {
        if (str != null) {
            this.text(font, Component.literal(str), x, y, color, dropShadow);
        }
    }

    public void text(Font font, Component str, int x, int y, int color) {
        this.text(font, str, x, y, color, true);
    }

    /** 26.3 里不透明度是 0 的文字不画。 */
    public void text(Font font, Component str, int x, int y, int color, boolean dropShadow) {
        if (color >>> 24 != 0) {
            Native.guiText(Texts.parts(str), this.pose.rmcX() + x, this.pose.rmcY() + y, color, dropShadow);
        }
    }

    public void centeredText(Font font, String str, int x, int y, int color) {
        this.text(font, str, x - font.width(str) / 2, y, color);
    }

    public void centeredText(Font font, Component text, int x, int y, int color) {
        this.text(font, text, x - font.width(text) / 2, y, color);
    }

    // ---- 贴图 ----

    public void blit(RenderPipeline renderPipeline, Identifier texture, int x, int y, float u, float v, int width, int height,
            int textureWidth, int textureHeight, int color) {
        this.blit(renderPipeline, texture, x, y, u, v, width, height, width, height, textureWidth, textureHeight, color);
    }

    public void blit(RenderPipeline renderPipeline, Identifier texture, int x, int y, float u, float v, int width, int height,
            int textureWidth, int textureHeight) {
        this.blit(renderPipeline, texture, x, y, u, v, width, height, width, height, textureWidth, textureHeight);
    }

    public void blit(RenderPipeline renderPipeline, Identifier texture, int x, int y, float u, float v, int width, int height,
            int srcWidth, int srcHeight, int textureWidth, int textureHeight) {
        this.blit(renderPipeline, texture, x, y, u, v, width, height, srcWidth, srcHeight, textureWidth, textureHeight, -1);
    }

    public void blit(RenderPipeline renderPipeline, Identifier texture, int x, int y, float u, float v, int width, int height,
            int srcWidth, int srcHeight, int textureWidth, int textureHeight, int color) {
        if (srcWidth != width || srcHeight != height) {
            Todo.once("拉伸着画贴图的一块（blit 的 srcWidth、srcHeight，不画）");
            return;
        }
        Native.guiBlit(texture.toString(), this.pose.rmcX() + x, this.pose.rmcY() + y, u, v, width, height, textureWidth, textureHeight, color);
    }

    public void blitSprite(RenderPipeline renderPipeline, Identifier location, int x, int y, int width, int height) {
        this.blitSprite(renderPipeline, location, x, y, width, height, -1);
    }

    public void blitSprite(RenderPipeline renderPipeline, Identifier location, int x, int y, int width, int height, int color) {
        Native.guiSprite(location.toString(), this.pose.rmcX() + x, this.pose.rmcY() + y, width, height, color);
    }

    // ---- 物品 ----

    public void item(ItemStack itemStack, int x, int y) {
        Todo.once("界面里自己画的物品（GuiGraphicsExtractor.item）");
    }

    public void itemDecorations(Font font, ItemStack itemStack, int x, int y) {}

    public void setTooltipForNextFrame(Component component, int x, int y) {
        Todo.once("界面里自己给的提示（setTooltipForNextFrame）");
    }

    /** 轮到画格子了：之前记的画在格子下面，之后的画在上面。 */
    @Extra
    public void rmcSlots() {
        Native.guiSlots();
    }
}
