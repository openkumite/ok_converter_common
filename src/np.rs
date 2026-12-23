//! `np.linalg.svd` and `np.linalg.inv` of the converters' small float64 matrices, the same bits on every platform:
//! only + - * /, sqrt and fma in a fixed order (numpy's LAPACK and nalgebra go through the platform's BLAS or `hypot`).
//! Holds no game knowledge: both converters use it.
#![allow(clippy::needless_range_loop)] // matrix indices

pub type M3 = [[f64; 3]; 3];
pub type M4 = [[f64; 4]; 4];

/// `U, s, Vt = np.linalg.svd(a)`, the singular values descending. One-sided Jacobi: rotate pairs of a's
/// columns until they are orthogonal; their lengths are s, their directions U, the rotations V.
pub fn svd(a: &M3) -> (M3, [f64; 3], M3) {
    let mut w = *a;
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    // a column this short is rounding noise: a zero singular value, its direction not to be trusted
    let tol = f64::EPSILON * a.iter().flatten().fold(0.0, |s, x| s + x * x).sqrt();
    for _ in 0..60 {
        let mut done = true;
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            let (mut al, mut be, mut ga) = (0.0, 0.0, 0.0);
            for r in &w {
                al += r[p] * r[p];
                be += r[q] * r[q];
                ga += r[p] * r[q];
            }
            let (na, nb) = (al.sqrt(), be.sqrt());
            if ga == 0.0 || na <= tol || nb <= tol || ga.abs() <= f64::EPSILON * na * nb {
                continue;
            }
            done = false;
            let ze = (be - al) / (2.0 * ga);
            let t = ze.signum() / (ze.abs() + (1.0 + ze * ze).sqrt());
            let c = 1.0 / (1.0 + t * t).sqrt();
            let s = c * t;
            for m in [&mut w, &mut v] {
                for r in m.iter_mut() {
                    let (x, y) = (r[p], r[q]);
                    r[p] = c * x - s * y;
                    r[q] = s * x + c * y;
                }
            }
        }
        if done {
            break;
        }
    }
    let len = |k: usize| (w[0][k] * w[0][k] + w[1][k] * w[1][k] + w[2][k] * w[2][k]).sqrt();
    let mut ord = [0, 1, 2];
    let s = [len(0), len(1), len(2)];
    for i in 1..3 {
        for j in (1..=i).rev() {
            if s[ord[j]] > s[ord[j - 1]] {
                ord.swap(j, j - 1);
            }
        }
    }
    // U's columns (as rows here) and Vt's rows; a zero singular value's U column completes an orthonormal basis
    let mut u = [[0.0; 3]; 3];
    let mut rank = 0;
    for (k, &c) in ord.iter().enumerate() {
        if s[c] > tol {
            u[k] = [w[0][c] / s[c], w[1][c] / s[c], w[2][c] / s[c]];
            rank += 1;
        }
    }
    let cross =
        |a: &[f64; 3], b: &[f64; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    if rank == 0 {
        u = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    } else if rank == 1 {
        // the axis u0 leans on least, made orthogonal to u0
        let i = (0..3).fold(0, |m, i| if u[0][i].abs() < u[0][m].abs() { i } else { m });
        let mut e = u[0].map(|x| -u[0][i] * x);
        e[i] += 1.0;
        let n = (e[0] * e[0] + e[1] * e[1] + e[2] * e[2]).sqrt();
        u[1] = e.map(|x| x / n);
    }
    if rank < 3 {
        u[2] = cross(&u[0], &u[1]);
    }
    let ut = [0, 1, 2].map(|i| [u[0][i], u[1][i], u[2][i]]);
    let vt = ord.map(|c| [v[0][c], v[1][c], v[2][c]]);
    (ut, ord.map(|c| s[c]), vt)
}

/// `np.linalg.inv` (None when singular: numpy raises): LU with partial pivoting, then solving for each column of the
/// identity (exact for rigid transforms with ±1 / 0 rotations).
pub fn inv4(m: &M4) -> Option<M4> {
    let mut a = *m;
    let mut perm = [0usize, 1, 2, 3];
    for j in 0..4 {
        let p = (j..4).fold(j, |p, i| if a[i][j].abs() > a[p][j].abs() { i } else { p });
        a.swap(j, p);
        perm.swap(j, p);
        if a[j][j] == 0.0 {
            return None;
        }
        for i in j + 1..4 {
            a[i][j] /= a[j][j];
            for k in j + 1..4 {
                a[i][k] -= a[i][j] * a[j][k];
            }
        }
    }
    let mut x = [[0.0; 4]; 4];
    for c in 0..4 {
        let mut y = [0.0; 4];
        for i in 0..4 {
            y[i] = if perm[i] == c { 1.0 } else { 0.0 };
            for k in 0..i {
                y[i] -= a[i][k] * y[k];
            }
        }
        for i in (0..4).rev() {
            for k in i + 1..4 {
                y[i] -= a[i][k] * y[k];
            }
            y[i] /= a[i][i];
        }
        for i in 0..4 {
            x[i][c] = y[i];
        }
    }
    Some(x)
}

/// `a * b + c` rounded once (numpy's fused products), the same bits everywhere: the CPU's FMA where it has one, else
/// libm's. Never `f64::mul_add` alone: without FMA in the target it calls the platform's `fma`, and Windows x64's
/// static C runtime rounds that twice; libm's software one is correct but slow, so x86_64 checks the CPU.
#[inline]
pub fn fma(a: f64, b: f64, c: f64) -> f64 {
    #[cfg(target_arch = "x86_64")]
    if std::is_x86_feature_detected!("fma") {
        // (with the feature on, mul_add is the vfmadd instruction)
        #[target_feature(enable = "fma")]
        fn hw(a: f64, b: f64, c: f64) -> f64 {
            a.mul_add(b, c)
        }
        // SAFETY: the CPU has FMA (checked just above)
        return unsafe { hw(a, b, c) };
    }
    #[cfg(target_arch = "wasm32")]
    return fma_of_sums(a, b, c);
    #[cfg(not(target_arch = "wasm32"))]
    libm::fma(a, b, c)
}

/// `f64::mul_add` of every crate in the program (the FLAC encoder's), in place of the slow one Rust brings.
#[cfg(target_arch = "wasm32")]
#[allow(unsafe_code)]
// SAFETY: the C library's function of this name, which gives the same bits
#[unsafe(export_name = "fma")]
extern "C" fn fma_symbol(a: f64, b: f64, c: f64) -> f64 {
    fma_of_sums(a, b, c)
}

/// The largest factor (and one over it the smallest) with which no step of [`fma_of`] overflows or loses bits near zero.
const FACTOR: f64 = 1e100;

/// A factor and its two halves: products of halves are exact.
#[derive(Clone, Copy)]
struct Factor {
    whole: f64,
    high: f64,
    low: f64,
}

impl Factor {
    #[inline]
    fn new(whole: f64) -> Self {
        let t = whole * 134_217_729.0;
        let high = t - (t - whole);
        Self { whole, high, low: whole - high }
    }
}

/// libm's fma, bit for bit, of plain sums and products: WebAssembly has no such instruction and libm's is slow there
/// (it was most of a conversion's time). Boldo and Melquiond, "Emulation of FMA and correctly rounded sums: proved
/// algorithms using rounding to odd" (2008). The factors are 0 or within [`FACTOR`]; `c` is 0, a sum of such products,
/// or within its square.
#[inline]
fn fma_of(a: Factor, b: Factor, c: f64) -> f64 {
    // a + b = the two results, exactly
    #[inline]
    fn sum(a: f64, b: f64) -> (f64, f64) {
        let s = a + b;
        let t = s - a;
        (s, (a - (s - t)) + (b - t))
    }
    let product = a.whole * b.whole;
    let rest = a.low * b.low - (((product - a.high * b.high) - a.low * b.high) - a.high * b.low);
    let (th, tl) = sum(c, rest);
    let (vh, vl) = sum(product, th);
    // the small part rounded to odd: the last sum then rounds as the whole would (no branch: it goes either way)
    let (z, lost) = sum(tl, vl);
    let even = u64::from(lost != 0.0) & !z.to_bits() & 1;
    let away = if (lost > 0.0) == (z > 0.0) { 1 } else { u64::MAX };
    vh + f64::from_bits(z.to_bits().wrapping_add(even.wrapping_mul(away)))
}

#[cfg(any(target_arch = "wasm32", test))]
#[inline]
fn fma_of_sums(a: f64, b: f64, c: f64) -> f64 {
    if is_factor(a) & is_factor(b) {
        // (halves alone, such as sound samples, or a 0: the product is exact, so the sum's is the only rounding)
        if (a.to_bits() | b.to_bits()) & 0x7ff_ffff == 0 || a == 0.0 || b == 0.0 || c == 0.0 {
            return a * b + c;
        }
        if c.abs() >= 1.0 / (FACTOR * FACTOR) && c.abs() <= FACTOR * FACTOR {
            return fma_of(Factor::new(a), Factor::new(b), c);
        }
    }
    libm::fma(a, b, c)
}

/// Whether [`fma_of`] takes it as a factor. (a comparison of bits: one for both ends, NaN and infinity out)
#[inline]
fn is_factor(x: f64) -> bool {
    const LEAST: u64 = (1.0 / FACTOR).to_bits();
    (x.abs().to_bits().wrapping_sub(LEAST) <= FACTOR.to_bits() - LEAST) | (x == 0.0)
}

/// `a @ b` of 3 x 3 matrices, as [`gemm`]'s, without its memory: a pose takes one for every bone.
pub fn mm3(a: &M3, b: &M3) -> M3 {
    if cfg!(any(target_arch = "wasm32", test)) && a.iter().chain(b).flatten().fold(true, |all, &x| all & is_factor(x)) {
        let (a, b) = (a.map(|r| r.map(Factor::new)), b.map(|r| r.map(Factor::new)));
        let mut c = [[0.0; 3]; 3];
        for (b, l) in b.iter().zip(0..) {
            for (c, a) in c.iter_mut().zip(&a) {
                c.iter_mut().zip(b).for_each(|(c, b)| *c = fma_of(a[l], *b, *c));
            }
        }
        return c;
    }
    a.map(|a| [0, 1, 2].map(|j| (0..3).fold(0.0, |s, l| fma(a[l], b[l][j], s))))
}

/// Matrix product `op(a) @ op(b)`, every sum by [`fma`] from its first product on: op(a) is m x k, op(b) k x n, both
/// packed row by row as stored; `ta`, `tb`: before their transpose. Zeros when they are too short.
pub fn gemm(a: &[f64], ta: bool, b: &[f64], tb: bool, m: usize, n: usize, k: usize) -> Vec<f64> {
    let mut c = vec![0.0; m * n];
    let (Some(a), Some(b)) = (a.get(..m * k), b.get(..k * n)) else { return c };
    if c.is_empty() || k == 0 {
        return c;
    }
    let row = |i: usize, l: usize| if ta { l * m + i } else { i * k + l };
    let column = |l: usize, j: usize| if tb { j * k + l } else { l * n + j };
    if cfg!(any(target_arch = "wasm32", test)) && a.iter().chain(b).all(|&x| is_factor(x)) {
        // (a few long sums go side by side: none waits for another)
        let (mut x, mut y) = (vec![Factor::new(0.0); m], vec![Factor::new(0.0); n]);
        for l in 0..k {
            x.iter_mut().enumerate().for_each(|(i, x)| *x = Factor::new(a[row(i, l)]));
            y.iter_mut().enumerate().for_each(|(j, y)| *y = Factor::new(b[column(l, j)]));
            for (c, x) in c.chunks_exact_mut(n).zip(&x) {
                c.iter_mut().zip(&y).for_each(|(c, y)| *c = fma_of(*x, *y, *c));
            }
        }
        return c;
    }
    for (i, c) in c.chunks_exact_mut(n).enumerate() {
        for (j, c) in c.iter_mut().enumerate() {
            *c = (0..k).fold(0.0, |s, l| fma(a[row(i, l)], b[column(l, j)], s));
        }
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bits(m: &[[f64; 3]]) -> Vec<u64> {
        m.concat().iter().map(|v| v.to_bits()).collect()
    }

    fn mm(a: &M3, b: &M3) -> M3 {
        [0, 1, 2].map(|i| [0, 1, 2].map(|j| a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j]))
    }

    /// U diag(s) Vt gives a back, U and Vt are orthonormal, s descends; and the bits, which every platform must give.
    #[test]
    fn svd_golden() {
        let cases: [M3; 4] = [
            [[0.3, -1.7, 2.9], [1.1, 0.13, -0.77], [5.5, 2.25, 0.1]],
            [[1.0, 2.0, 3.0], [2.0, 4.0, 6.0], [-1.0, 0.5, 0.25]], // rank 2
            [[1.0, 2.0, 3.0], [2.0, 4.0, 6.0], [-3.0, -6.0, -9.0]], // rank 1
            [[0.0; 3]; 3],
        ];
        for a in &cases {
            let (u, _, vt) = svd(a);
            let ut = [0, 1, 2].map(|i| [u[0][i], u[1][i], u[2][i]]);
            let v = [0, 1, 2].map(|i| [vt[0][i], vt[1][i], vt[2][i]]);
            let s = mm(&mm(&ut, a), &v);
            for (x, y) in [(mm(&ut, &u), 1.0), (mm(&vt, &v), 1.0), (s, 0.0)] {
                for i in 0..3 {
                    for j in 0..3 {
                        let want = if i == j { if y == 1.0 { 1.0 } else { x[i][i] } } else { 0.0 };
                        assert!((x[i][j] - want).abs() < 1e-12, "{a:?}: {x:?}");
                    }
                }
            }
            assert!(s[0][0] >= s[1][1] - 1e-12 && s[1][1] >= s[2][2] - 1e-12, "{s:?}");
        }
        let (u, _, vt) = svd(&cases[0]);
        // U @ Vt (numpy on Accelerate differs by a few ulps)
        let want = [
            0x3fc8e2ab55e1c1c2,
            0xbfe2937ef7bd5034,
            0x3fe94d76a57c7d47,
            0x3fdcc421b54bf9ab,
            0xbfe53d8d7158b90f,
            0xbfe3215fe5186e50,
            0x3febe674869e2899,
            0x3fde2f21f6214b30,
            0x3fc0e135a1b87fc6,
        ];
        assert_eq!(bits(&mm(&u, &vt)), want);
    }

    #[test]
    fn inv4_golden() {
        let m = [[0.3, -1.7, 2.9, 0.0], [1.1, 0.13, -0.77, 0.0], [5.5, 2.25, 0.1, 0.0], [0.0, 0.0, 0.0, 1.0]];
        let x = inv4(&m).map(|x| x.concat().iter().map(|v| v.to_bits()).collect::<Vec<_>>());
        let want = [
            0x3fc12af34eaebf15,
            0x3fe0764afbc611b8,
            0x3fb255518e782be6,
            0,
            0xbfd55e153c1775a3,
            0xbff392922010c67d,
            0x3fd0d2d3263d3ece,
            0x8000000000000000,
            0x3fc14f75a894a01c,
            0xbfe8a66c749aea8b,
            0x3fc2c69f79533e89,
            0x8000000000000000,
            0,
            0,
            0,
            0x3ff0000000000000,
        ];
        assert_eq!(x, Some(want.to_vec()));
        assert_eq!(inv4(&[[1.0, 2.0, 0.0, 0.0], [2.0, 4.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0; 4]]), None);
        // a rigid transform's inverse is exact
        let r = [[0.0, -1.0, 0.0, 0.25], [1.0, 0.0, 0.0, -1.5], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
        let x = inv4(&r);
        assert_eq!(x, Some([[0.0, 1.0, 0.0, 1.5], [-1.0, 0.0, 0.0, 0.25], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]]));
    }

    #[test]
    fn gemm_sums_by_libms_fma() {
        let mut seed = 7u64;
        let mut number = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            if seed >> 60 == 0 {
                0.0
            } else {
                ((seed >> 11) as f64 / (1u64 << 52) as f64 - 1.0) * [1e-3, 1.0, 4096.0][(seed % 3) as usize]
            }
        };
        for (m, n, k) in [(3, 3, 3), (3, 3, 50), (50, 3, 3), (1, 1, 1), (2, 5, 7)] {
            for t in 0..4 {
                let (ta, tb) = (t & 1 == 1, t & 2 == 2);
                for big in [0.0, 1e150] {
                    let (mut a, b): (Vec<f64>, Vec<f64>) =
                        ((0..m * k).map(|_| number()).collect(), (0..k * n).map(|_| number()).collect());
                    // (a number too large for the quick way)
                    a[0] += big;
                    let want: Vec<f64> = (0..m * n)
                        .map(|c| {
                            (0..k).fold(0.0, |s, l| {
                                let (i, j) = (c / n, c % n);
                                libm::fma(
                                    if ta { a[l * m + i] } else { a[i * k + l] },
                                    if tb { b[j * k + l] } else { b[l * n + j] },
                                    s,
                                )
                            })
                        })
                        .collect();
                    assert_eq!(super::gemm(&a, ta, &b, tb, m, n, k), want, "{m} {n} {k} {ta} {tb} {big}");
                }
            }
        }
        assert_eq!(super::gemm(&[1.0], false, &[], false, 1, 1, 1), [0.0]);
        for x in [1.0, 1e-101, 1e101, f64::NAN, f64::INFINITY] {
            for _ in 0..1000 {
                let mut a: super::M3 = std::array::from_fn(|_| std::array::from_fn(|_| number()));
                let b: super::M3 = std::array::from_fn(|_| std::array::from_fn(|_| number()));
                a[1][2] *= x;
                let want = a.map(|a| [0, 1, 2].map(|j| (0..3).fold(0.0, |s, l| libm::fma(a[l], b[l][j], s))));
                let bits = |m: super::M3| m.map(|r| r.map(|x| if x.is_nan() { 0 } else { x.to_bits() }));
                assert_eq!(bits(super::mm3(&a, &b)), bits(want), "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn fma_of_sums_is_libms() {
        let same = |a: f64, b: f64, c: f64| {
            let (got, want) = (super::fma_of_sums(a, b, c), libm::fma(a, b, c));
            assert!(
                got.to_bits() == want.to_bits() || got.is_nan() && want.is_nan(),
                "{a:e} * {b:e} + {c:e}: {got:e}, not {want:e}"
            );
        };
        let edges = [
            0.0,
            -0.0,
            1.0,
            -1.0,
            1.0 + f64::EPSILON,
            1e100,
            1e-100,
            1e200,
            1e-200,
            f64::MAX,
            f64::MIN_POSITIVE,
            5e-324,
            f64::INFINITY,
            f64::NAN,
        ];
        for a in edges {
            for b in edges {
                for c in edges {
                    same(a, b, c);
                    same(-a, b, c);
                }
            }
        }
        let mut seed = 1u64;
        let mut bits = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        // any mantissa, sign and an exponent of so many around 1
        let mut number =
            |spread: u64| f64::from_bits(bits() & !(0x7ff << 52) | (1023 - spread / 2 + bits() % spread) << 52);
        for spread in [1, 4, 60, 120, 640] {
            for _ in 0..400_000 {
                let (a, b, c) = (number(spread), number(spread), number(spread));
                same(a, b, c);
                // what is left when the sum cancels, and ties: few bits
                same(a, b, -(a * b));
                same(a, b, -(a * b) * (1.0 + f64::EPSILON));
                let few = |x: f64| f64::from_bits(x.to_bits() & !0x7ff_ffff);
                same(few(a), few(b), c);
                same(few(a), few(b), few(c) * 9007199254740992.0);
            }
        }
    }

    /// The CPU's FMA (where fma uses it) gives libm's bits; a case a double rounding gets wrong.
    #[test]
    fn fma_rounds_once() {
        let mut x: u64 = 0x9E3779B97F4A7C15;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            f64::from_bits((x >> 12) | 0x3FF0_0000_0000_0000) - 1.5
        };
        for _ in 0..100_000 {
            let (a, b, c) = (next(), next() * 1e3, next());
            assert_eq!(fma(a, b, c).to_bits(), libm::fma(a, b, c).to_bits(), "{a:e} * {b:e} + {c:e}");
        }
        let (a, b, c) = (1.0478027277614266e-1, 3.502574670373677e2, 3.6587992443022754e-1);
        assert_eq!(fma(a, b, c), 3.706595286248641e1);
    }
}
