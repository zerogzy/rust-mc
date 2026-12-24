package net.minecraft.network.chat;

import java.util.ArrayList;
import java.util.List;
import java.util.Objects;
import java.util.function.UnaryOperator;
import net.minecraft.ChatFormatting;

public final class MutableComponent implements Component {
    private final ComponentContents contents;
    private final List<Component> siblings;
    private Style style;

    MutableComponent(ComponentContents contents, List<Component> siblings, Style style) {
        this.contents = contents;
        this.siblings = siblings;
        this.style = style;
    }

    public static MutableComponent create(ComponentContents contents) {
        return new MutableComponent(contents, new ArrayList<>(), Style.EMPTY);
    }

    @Override
    public ComponentContents getContents() {
        return this.contents;
    }

    @Override
    public List<Component> getSiblings() {
        return this.siblings;
    }

    @Override
    public Style getStyle() {
        return this.style;
    }

    public MutableComponent setStyle(Style style) {
        this.style = style;
        return this;
    }

    public MutableComponent append(String text) {
        return text.isEmpty() ? this : this.append(Component.literal(text));
    }

    public MutableComponent append(Component component) {
        this.siblings.add(component);
        return this;
    }

    public MutableComponent withStyle(UnaryOperator<Style> updater) {
        return this.setStyle(updater.apply(this.style));
    }

    public MutableComponent withStyle(ChatFormatting... formats) {
        return this.setStyle(this.style.applyFormats(formats));
    }

    public MutableComponent withStyle(ChatFormatting format) {
        return this.setStyle(this.style.applyFormat(format));
    }

    @Override
    public boolean equals(Object o) {
        return this == o
                || o instanceof MutableComponent that
                        && this.contents.equals(that.contents)
                        && this.style.equals(that.style)
                        && this.siblings.equals(that.siblings);
    }

    @Override
    public int hashCode() {
        return Objects.hash(this.contents, this.style, this.siblings);
    }

    @Override
    public String toString() {
        return this.contents + (this.siblings.isEmpty() ? "" : "[siblings=" + this.siblings + "]");
    }
}
