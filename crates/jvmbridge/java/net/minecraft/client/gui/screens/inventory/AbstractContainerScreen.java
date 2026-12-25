package net.minecraft.client.gui.screens.inventory;

import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.network.chat.Component;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.inventory.Slot;
import net.rmc.Extra;

/**
 * 格子里的东西、高亮、鼠标上拿着的、物品提示都由引擎画：轮到画格子时留一个记号（compat-bridge-3 design.md D6）。
 */
public abstract class AbstractContainerScreen<T extends AbstractContainerMenu> extends Screen implements MenuAccess<T> {
    protected static final int BACKGROUND_TEXTURE_WIDTH = 256;
    protected static final int BACKGROUND_TEXTURE_HEIGHT = 256;
    protected static final int DEFAULT_IMAGE_WIDTH = 176;
    protected static final int DEFAULT_IMAGE_HEIGHT = 166;

    protected final int imageWidth;
    protected final int imageHeight;
    protected int titleLabelX;
    protected int titleLabelY;
    protected int inventoryLabelX;
    protected int inventoryLabelY;
    protected final T menu;
    protected final Component playerInventoryTitle;
    protected Slot hoveredSlot;
    protected int leftPos;
    protected int topPos;

    public AbstractContainerScreen(T menu, Inventory inventory, Component title) {
        this(menu, inventory, title, DEFAULT_IMAGE_WIDTH, DEFAULT_IMAGE_HEIGHT);
    }

    public AbstractContainerScreen(T menu, Inventory inventory, Component title, int imageWidth, int imageHeight) {
        super(title);
        this.menu = menu;
        this.playerInventoryTitle = inventory.getDisplayName();
        this.imageWidth = imageWidth;
        this.imageHeight = imageHeight;
        this.titleLabelX = 8;
        this.titleLabelY = 6;
        this.inventoryLabelX = 8;
        this.inventoryLabelY = imageHeight - 94;
    }

    /** [宽, 高]，引擎排格子用。 */
    @Extra
    public int[] rmcSize() {
        return new int[] {this.imageWidth, this.imageHeight};
    }

    @Override
    protected void init() {
        this.leftPos = (this.width - this.imageWidth) / 2;
        this.topPos = (this.height - this.imageHeight) / 2;
    }

    @Override
    public void extractRenderState(GuiGraphicsExtractor graphics, int mouseX, int mouseY, float a) {
        this.extractContents(graphics, mouseX, mouseY, a);
        this.extractCarriedItem(graphics, mouseX, mouseY);
        this.extractTooltip(graphics, mouseX, mouseY);
    }

    public void extractContents(GuiGraphicsExtractor graphics, int mouseX, int mouseY, float a) {
        super.extractRenderState(graphics, mouseX, mouseY, a);
        graphics.pose().pushMatrix();
        graphics.pose().translate(this.leftPos, this.topPos);
        this.extractLabels(graphics, mouseX, mouseY);
        this.hoveredSlot = this.getHoveredSlot(mouseX, mouseY);
        this.extractSlots(graphics, mouseX, mouseY);
        graphics.pose().popMatrix();
    }

    public void extractCarriedItem(GuiGraphicsExtractor graphics, int mouseX, int mouseY) {}

    protected void extractTooltip(GuiGraphicsExtractor graphics, int mouseX, int mouseY) {}

    protected void extractSlots(GuiGraphicsExtractor graphics, int mouseX, int mouseY) {
        graphics.rmcSlots();
    }

    protected void extractLabels(GuiGraphicsExtractor graphics, int xm, int ym) {
        graphics.text(this.font, this.title, this.titleLabelX, this.titleLabelY, -12566464, false);
        graphics.text(this.font, this.playerInventoryTitle, this.inventoryLabelX, this.inventoryLabelY, -12566464, false);
    }

    private Slot getHoveredSlot(double x, double y) {
        for (Slot slot : this.menu.slots) {
            if (slot.isActive() && this.isHovering(slot.x, slot.y, 16, 16, x, y)) {
                return slot;
            }
        }
        return null;
    }

    protected boolean isHovering(int left, int top, int w, int h, double xm, double ym) {
        double x = xm - this.leftPos;
        double y = ym - this.topPos;
        return x >= left - 1 && x < left + w + 1 && y >= top - 1 && y < top + h + 1;
    }

    @Override
    public T getMenu() {
        return this.menu;
    }

    @Override
    public boolean isPauseScreen() {
        return false;
    }

    @Override
    public boolean isInGameUi() {
        return true;
    }
}
