package rmc.bridge;

/** 把异常写成日志里的一段文字。 */
public final class Errors {
    private Errors() {}

    /** 异常类名、信息和最上面几层调用；有原因的接着写原因。 */
    public static String text(Throwable t) {
        StringBuilder s = new StringBuilder();
        for (int depth = 0; t != null && depth < 4; depth++) {
            if (depth > 0) {
                s.append("；原因 ");
            }
            s.append(t.getClass().getName());
            if (t.getMessage() != null) {
                s.append("：").append(t.getMessage());
            }
            StackTraceElement[] st = t.getStackTrace();
            for (int i = 0; i < Math.min(st.length, 6); i++) {
                s.append("\n    在 ").append(st[i].getClassName()).append('.').append(st[i].getMethodName()).append(':').append(st[i].getLineNumber());
            }
            t = t.getCause();
        }
        return s.toString();
    }
}
