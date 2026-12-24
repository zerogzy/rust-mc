package net.minecraft.network.chat;

import java.util.ArrayList;
import java.util.List;
import net.minecraft.network.chat.contents.PlainTextContents;
import net.minecraft.network.chat.contents.TranslatableContents;

public interface Component {
    Style getStyle();

    ComponentContents getContents();

    List<Component> getSiblings();

    /** JVM 里没有语言文件，可翻译的给兜底文字或键本身；要翻译的地方取 TranslatableContents.getKey()。 */
    default String getString() {
        StringBuilder out = new StringBuilder();
        if (this.getContents() instanceof PlainTextContents plain) {
            out.append(plain.text());
        } else if (this.getContents() instanceof TranslatableContents translatable) {
            out.append(translatable.getFallback() != null ? translatable.getFallback() : translatable.getKey());
        }
        for (Component sibling : this.getSiblings()) {
            out.append(sibling.getString());
        }
        return out.toString();
    }

    default MutableComponent plainCopy() {
        return MutableComponent.create(this.getContents());
    }

    default MutableComponent copy() {
        return new MutableComponent(this.getContents(), new ArrayList<>(this.getSiblings()), this.getStyle());
    }

    static MutableComponent literal(String text) {
        return MutableComponent.create(PlainTextContents.create(text));
    }

    static MutableComponent empty() {
        return MutableComponent.create(PlainTextContents.EMPTY);
    }

    static MutableComponent translatable(String key) {
        return translatable(key, TranslatableContents.NO_ARGS);
    }

    static MutableComponent translatable(String key, Object... args) {
        return MutableComponent.create(new TranslatableContents(key, null, args));
    }

    static MutableComponent translatableWithFallback(String key, String fallback) {
        return MutableComponent.create(new TranslatableContents(key, fallback, TranslatableContents.NO_ARGS));
    }
}
