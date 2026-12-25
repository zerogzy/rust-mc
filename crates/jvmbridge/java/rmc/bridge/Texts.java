package rmc.bridge;

import java.util.ArrayList;
import java.util.List;
import net.minecraft.network.chat.Component;
import net.minecraft.network.chat.contents.PlainTextContents;
import net.minecraft.network.chat.contents.TranslatableContents;

/** 把一段文字交给引擎翻译：语言文件在引擎那边。 */
public final class Texts {
    private Texts() {}

    /** 一段接一段，每段依次是 "k" 翻译键或 "t" 现成的文字、文字、参数个数、各个参数。颜色不带。 */
    public static String[] parts(Component c) {
        List<String> out = new ArrayList<>();
        add(c, out);
        return out.toArray(String[]::new);
    }

    private static void add(Component c, List<String> out) {
        if (c.getContents() instanceof TranslatableContents t) {
            out.add("k");
            out.add(t.getKey());
            out.add(Integer.toString(t.getArgs().length));
            for (Object a : t.getArgs()) {
                out.add(a instanceof Component inner ? inner.getString() : String.valueOf(a));
            }
        } else if (c.getContents() instanceof PlainTextContents plain) {
            out.add("t");
            out.add(plain.text());
            out.add("0");
        }
        for (Component sibling : c.getSiblings()) {
            add(sibling, out);
        }
    }
}
