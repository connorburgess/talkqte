//! A small in-place radix-2 FFT for the echo canceller. Sizes are powers of
//! two; twiddles and the bit-reversal table are computed once per plan.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Complex {
    pub re: f32,
    pub im: f32,
}

impl Complex {
    pub const ZERO: Self = Self { re: 0.0, im: 0.0 };

    pub fn new(re: f32, im: f32) -> Self {
        Self { re, im }
    }

    pub fn times(self, other: Self) -> Self {
        Self::new(
            self.re * other.re - self.im * other.im,
            self.re * other.im + self.im * other.re,
        )
    }

    pub fn conj(self) -> Self {
        Self::new(self.re, -self.im)
    }

    pub fn norm_sqr(self) -> f32 {
        self.re * self.re + self.im * self.im
    }

    pub fn scale(self, by: f32) -> Self {
        Self::new(self.re * by, self.im * by)
    }

    pub fn plus(self, other: Self) -> Self {
        Self::new(self.re + other.re, self.im + other.im)
    }
}

/// A plan for one size.
pub struct Fft {
    size: usize,
    twiddles: Vec<Complex>,
    reversed: Vec<u32>,
}

impl Fft {
    /// `size` must be a power of two, at least 2.
    pub fn new(size: usize) -> Self {
        assert!(size >= 2 && size.is_power_of_two(), "FFT size {size}");
        let bits = size.trailing_zeros();
        let twiddles = (0..size / 2)
            .map(|k| {
                let angle = -2.0 * std::f64::consts::PI * k as f64 / size as f64;
                Complex::new(angle.cos() as f32, angle.sin() as f32)
            })
            .collect();
        let reversed = (0..size as u32)
            .map(|i| i.reverse_bits() >> (32 - bits))
            .collect();
        Self {
            size,
            twiddles,
            reversed,
        }
    }

    pub fn size(&self) -> usize {
        self.size
    }

    /// Forward transform in place, unscaled.
    pub fn forward(&self, data: &mut [Complex]) {
        self.run(data, false);
    }

    /// Inverse transform in place, scaled by 1/size.
    pub fn inverse(&self, data: &mut [Complex]) {
        self.run(data, true);
        let scale = 1.0 / self.size as f32;
        for value in data.iter_mut() {
            *value = value.scale(scale);
        }
    }

    /// The spectrum of `real` (zero-padded to the plan's size), all bins.
    pub fn forward_real(&self, real: &[f32], out: &mut Vec<Complex>) {
        out.clear();
        out.extend(real.iter().map(|&re| Complex::new(re, 0.0)));
        out.resize(self.size, Complex::ZERO);
        self.forward(out);
    }

    fn run(&self, data: &mut [Complex], inverse: bool) {
        let n = self.size;
        assert_eq!(data.len(), n, "FFT input length");
        for i in 0..n {
            let j = self.reversed[i] as usize;
            if j > i {
                data.swap(i, j);
            }
        }
        let mut half = 1;
        while half < n {
            let stride = n / (half * 2);
            for start in (0..n).step_by(half * 2) {
                for k in 0..half {
                    let mut w = self.twiddles[k * stride];
                    if inverse {
                        w = w.conj();
                    }
                    let a = data[start + k];
                    let b = data[start + k + half].times(w);
                    data[start + k] = a.plus(b);
                    data[start + k + half] = Complex::new(a.re - b.re, a.im - b.im);
                }
            }
            half *= 2;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dft(input: &[Complex]) -> Vec<Complex> {
        let n = input.len();
        (0..n)
            .map(|k| {
                let mut sum = (0.0f64, 0.0f64);
                for (t, x) in input.iter().enumerate() {
                    let angle = -2.0 * std::f64::consts::PI * (k * t) as f64 / n as f64;
                    let (s, c) = angle.sin_cos();
                    sum.0 += x.re as f64 * c - x.im as f64 * s;
                    sum.1 += x.re as f64 * s + x.im as f64 * c;
                }
                Complex::new(sum.0 as f32, sum.1 as f32)
            })
            .collect()
    }

    #[test]
    fn matches_a_direct_transform_and_inverts() {
        for size in [2, 8, 64, 512] {
            let input: Vec<Complex> = (0..size)
                .map(|i| Complex::new(((i * 7) % 13) as f32 - 6.0, ((i * 3) % 5) as f32 - 2.0))
                .collect();
            let plan = Fft::new(size);
            let mut data = input.clone();
            plan.forward(&mut data);
            for (got, want) in data.iter().zip(dft(&input)) {
                assert!((got.re - want.re).abs() < 1e-2 * size as f32, "{size}");
                assert!((got.im - want.im).abs() < 1e-2 * size as f32, "{size}");
            }
            plan.inverse(&mut data);
            for (got, want) in data.iter().zip(&input) {
                assert!((got.re - want.re).abs() < 1e-3);
                assert!((got.im - want.im).abs() < 1e-3);
            }
        }
    }
}
