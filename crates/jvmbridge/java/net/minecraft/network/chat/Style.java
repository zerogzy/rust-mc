package net.minecraft.network.chat;

import java.util.EnumSet;
import java.util.Set;
import net.minecraft.ChatFormatting;

/** 文字的颜色和粗斜体。只存模组设过的格式，颜色最多一个。 */
public final class Style {
    public static final Style EMPTY = new Style(EnumSet.noneOf(ChatFormatting.class));

    private final Set<ChatFormatting> formats;

    private Style(Set<ChatFormatting> formats) {
        this.formats = formats;
    }

    private static boolean isColor(ChatFormatting format) {
        return format.ordinal() <= ChatFormatting.WHITE.ordinal();
    }

    public Style applyFormat(ChatFormatting format) {
        if (format == ChatFormatting.RESET) {
            return EMPTY;
        }
        EnumSet<ChatFormatting> next = EnumSet.copyOf(this.formats);
        if (isColor(format)) {
            next.removeIf(Style::isColor);
        }
        next.add(format);
        return new Style(next);
    }

    public Style applyFormats(ChatFormatting... formats) {
        Style style = this;
        for (ChatFormatting format : formats) {
            style = style.applyFormat(format);
        }
        return style;
    }

    public boolean isEmpty() {
        return this.formats.isEmpty();
    }

    public boolean isBold() {
        return this.formats.contains(ChatFormatting.BOLD);
    }

    public boolean isItalic() {
        return this.formats.contains(ChatFormatting.ITALIC);
    }

    public boolean isUnderlined() {
        return this.formats.contains(ChatFormatting.UNDERLINE);
    }

    public boolean isStrikethrough() {
        return this.formats.contains(ChatFormatting.STRIKETHROUGH);
    }

    public boolean isObfuscated() {
        return this.formats.contains(ChatFormatting.OBFUSCATED);
    }

    @Override
    public boolean equals(Object o) {
        return this == o || o instanceof Style that && this.formats.equals(that.formats);
    }

    @Override
    public int hashCode() {
        return this.formats.hashCode();
    }

    @Override
    public String toString() {
        return "Style" + this.formats.stream().map(Enum::name).toList();
    }
}
