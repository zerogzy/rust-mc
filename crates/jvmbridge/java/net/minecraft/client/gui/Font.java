package net.minecraft.client.gui;

import net.minecraft.network.chat.Component;
import net.rmc.Extra;
import rmc.bridge.Native;
import rmc.bridge.Texts;

public class Font {
    @Extra
    public static final Font INSTANCE = new Font();

    public final int lineHeight = 9;

    private Font() {}

    public int width(String str) {
        return this.width(Component.literal(str));
    }

    /** 画界面的时候问引擎；别的时候量不了，按每个字 6 像素估。原版的参数是 FormattedText。 */
    @Extra
    public int width(Component text) {
        int w = Native.guiWidth(Texts.parts(text));
        return w >= 0 ? w : text.getString().length() * 6;
    }
}
