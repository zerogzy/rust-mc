package modelref;

import java.util.List;

/**
 * 从“零件原始顶点 → 画出来的顶点”反推零件变换（3×4 仿射矩阵，最小二乘）。
 * 原版渲染器对零件做的是 旋转 / 平移 / 缩放 的组合，结果一定是仿射的，残差应该接近 0；
 * 残差大说明分段错了（零件顺序、漏画、多画），导出时会标出来。
 */
public final class Affine {
    /** 行主序 3×4：q = M · [p,1]。 */
    public final double[] m = new double[12];
    public double maxError;
    public boolean ok;
    /** 模板的点全在一个平面上（单片面）：沿法线方向的那一列解不出来，用最小范数解（那一列接近 0），残差照样有效。 */
    public boolean planar;

    public static Affine fit(List<Capture.V> template, List<Capture.V> drawn) {
        Affine r = new Affine();
        int n = Math.min(template.size(), drawn.size());
        double[][] ata = new double[4][4];
        double[][] atb = new double[4][3];
        for (int i = 0; i < n; i++) {
            Capture.V p = template.get(i);
            Capture.V q = drawn.get(i);
            double[] a = {p.x, p.y, p.z, 1};
            double[] b = {q.x, q.y, q.z};
            for (int j = 0; j < 4; j++) {
                for (int k = 0; k < 4; k++) ata[j][k] += a[j] * a[k];
                for (int k = 0; k < 3; k++) atb[j][k] += a[j] * b[k];
            }
        }
        double[][] x = solve(ata, atb);
        if (x == null) {
            for (int j = 0; j < 4; j++) ata[j][j] += 1e-9;
            x = solve(ata, atb);
            r.planar = x != null;
        }
        if (x == null) {
            r.ok = false;
            r.maxError = Double.NaN;
            return r;
        }
        for (int row = 0; row < 3; row++) {
            for (int col = 0; col < 4; col++) r.m[row * 4 + col] = x[col][row];
        }
        double worst = 0;
        for (int i = 0; i < n; i++) {
            Capture.V p = template.get(i);
            Capture.V q = drawn.get(i);
            double[] t = r.apply(p.x, p.y, p.z);
            worst = Math.max(worst, Math.max(Math.abs(t[0] - q.x), Math.max(Math.abs(t[1] - q.y), Math.abs(t[2] - q.z))));
        }
        r.maxError = worst;
        r.ok = worst < 1e-3;
        return r;
    }

    public double[] apply(double x, double y, double z) {
        return new double[] {
            m[0] * x + m[1] * y + m[2] * z + m[3],
            m[4] * x + m[5] * y + m[6] * z + m[7],
            m[8] * x + m[9] * y + m[10] * z + m[11]
        };
    }

    /** 高斯消元解 A·X = B（A 4×4，B 4×3）。奇异（零件所有点共面）返回 null。 */
    private static double[][] solve(double[][] a0, double[][] b0) {
        int n = 4;
        double[][] a = new double[n][];
        double[][] b = new double[n][];
        for (int i = 0; i < n; i++) {
            a[i] = a0[i].clone();
            b[i] = b0[i].clone();
        }
        for (int c = 0; c < n; c++) {
            int piv = c;
            for (int r = c + 1; r < n; r++) if (Math.abs(a[r][c]) > Math.abs(a[piv][c])) piv = r;
            if (Math.abs(a[piv][c]) < 1e-12) return null;
            double[] t = a[c];
            a[c] = a[piv];
            a[piv] = t;
            t = b[c];
            b[c] = b[piv];
            b[piv] = t;
            for (int r = 0; r < n; r++) {
                if (r == c) continue;
                double f = a[r][c] / a[c][c];
                for (int k = c; k < n; k++) a[r][k] -= f * a[c][k];
                for (int k = 0; k < 3; k++) b[r][k] -= f * b[c][k];
            }
        }
        double[][] x = new double[n][3];
        for (int i = 0; i < n; i++) for (int k = 0; k < 3; k++) x[i][k] = b[i][k] / a[i][i];
        return x;
    }
}
