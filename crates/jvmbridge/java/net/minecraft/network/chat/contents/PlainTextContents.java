package net.minecraft.network.chat.contents;

import net.minecraft.network.chat.ComponentContents;

public interface PlainTextContents extends ComponentContents {
    PlainTextContents EMPTY = new LiteralContents("");

    static PlainTextContents create(String text) {
        return text.isEmpty() ? EMPTY : new LiteralContents(text);
    }

    String text();

    record LiteralContents(String text) implements PlainTextContents {
        @Override
        public String toString() {
            return this.text.isEmpty() ? "empty" : "literal{" + this.text + "}";
        }
    }
}
