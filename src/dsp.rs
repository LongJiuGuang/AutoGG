use std::f64::consts::TAU;

pub const HZ: [f64; 10] = [
    31.25, 62.5, 125., 250., 500., 1000., 2000., 4000., 8000., 16000.,
];
pub const PRE: usize = 10;
pub const BYPASS: usize = 11;
pub const MUTE: usize = 12;
pub type Params = [i32; 13];
pub const FLAT: Params = [0; 13];
pub const PRESETS: [(&str, [i32; 11]); 5] = [
    ("平直", [0; 11]),
    ("清晰人声", [-10, -6, -2, -2, -1, 0, 2, 3, 1, 0, -3]),
    ("温暖低音", [-5, -1, 3, 2, 0, -1, 0, 1, -1, -2, -3]),
    ("柔和齿音", [-7, -4, 0, 1, 0, 1, 0, -2, -5, -2, -1]),
    ("语音通话", [-12, -10, -5, -2, 0, 1, 3, 2, -2, -6, -3]),
];

#[derive(Clone, Copy, Default)]
struct Peak {
    b0: f64,
    b1: f64,
    b2: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}
impl Peak {
    // RBJ peaking equalizer. For the peaking filter a1 == b1.
    fn set(&mut self, hz: f64, db: f64) {
        let a = 10f64.powf(db / 40.);
        let (s, c) = (TAU * hz / 48000.).sin_cos();
        let alpha = s / (2. * 1.41421356237);
        let inv = 1. / (1. + alpha / a);
        self.b0 = (1. + alpha * a) * inv;
        self.b1 = -2. * c * inv;
        self.b2 = (1. - alpha * a) * inv;
        self.a2 = (1. - alpha / a) * inv;
    }
    #[inline]
    fn tick(&mut self, x: f64) -> f64 {
        let y = x * self.b0 + self.z1;
        self.z1 = self.b1 * (x - y) + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
    fn gain(&self, hz: f64) -> f64 {
        let w = TAU * hz / 48000.;
        let (s, c) = w.sin_cos();
        let (s2, c2) = (2. * w).sin_cos();
        let power =
            |p: f64, q: f64, r: f64| (p + q * c + r * c2).powi(2) + (q * s + r * s2).powi(2);
        10. * (power(self.b0, self.b1, self.b2) / power(1., self.b1, self.a2)).log10()
    }
}

pub fn curve(p: &Params) -> [f64; 181] {
    if p[BYPASS] != 0 {
        return [0.; 181];
    }
    let mut filters = [Peak::default(); 10];
    for i in 0..10 {
        filters[i].set(HZ[i], p[i] as f64)
    }
    std::array::from_fn(|i| {
        let hz = HZ[0] * 2f64.powf(i as f64 / 20.);
        filters.iter().map(|b| b.gain(hz)).sum::<f64>()
    })
}

pub struct Equalizer {
    bands: [Peak; 10],
    current: [f64; 11],
    target: [f64; 11],
    gain: f64,
    level: f64,
    limit: f64,
    mute: bool,
    countdown: u8,
}
impl Equalizer {
    pub fn new(p: &Params) -> Self {
        let mut this = Self {
            bands: [Peak::default(); 10],
            current: [0.; 11],
            target: [0.; 11],
            gain: 1.,
            level: 0.,
            limit: 1.,
            mute: false,
            countdown: 0,
        };
        this.set(p);
        this
    }
    pub fn set(&mut self, p: &Params) {
        for (i, v) in self.target.iter_mut().enumerate() {
            *v = if p[BYPASS] != 0 {
                0.
            } else {
                p[i].clamp(-12, 12) as f64
            };
        }
        self.mute = p[MUTE] != 0;
    }
    fn smooth(&mut self) {
        for (i, x) in self.current.iter_mut().enumerate() {
            if *x == self.target[i] {
                continue;
            }
            *x += (self.target[i] - *x).clamp(-0.5, 0.5);
            if i == PRE {
                self.gain = 10f64.powf(*x / 20.);
            } else if *x == 0. {
                self.bands[i] = Peak::default();
            } else {
                self.bands[i].set(HZ[i], *x);
            }
        }
    }
    #[inline]
    pub fn process(&mut self, sample: f32) -> f32 {
        if self.countdown == 0 {
            self.smooth();
            self.countdown = 32;
        }
        self.countdown -= 1;
        let mut x = if sample.is_finite() {
            sample.clamp(-4., 4.) as f64 * self.gain
        } else {
            0.
        };
        for (i, b) in self.bands.iter_mut().enumerate() {
            if self.current[i] != 0. {
                x = b.tick(x);
            }
        }
        // Avoid denormals after prolonged silence.
        if self.countdown == 0 {
            for b in &mut self.bands {
                if b.z1.abs() + b.z2.abs() < 1e-24 {
                    b.z1 = 0.;
                    b.z2 = 0.;
                }
            }
        }
        self.level = if self.mute {
            (self.level - 1. / 240.).max(0.)
        } else {
            (self.level + 1. / 240.).min(1.)
        };
        self.limit += (1. - self.limit) * 0.00025;
        if x.abs() * self.limit > 0.98 {
            self.limit = 0.98 / x.abs()
        }
        (x * self.limit * self.level) as f32
    }
}

// The ADC and virtual driver can run on different clocks. Keep a short FIFO
// and gently correct drift. Never grow memory or block on a late packet.
pub struct Queue {
    data: [f32; 4096],
    start: usize,
    len: usize,
    playing: bool,
    phase: f64,
    step: f64,
    average: f64,
    target: usize,
}
impl Queue {
    pub fn new(period: usize) -> Self {
        let target = (period * 2).clamp(960, 2048);
        Self {
            data: [0.; 4096],
            start: 0,
            len: 0,
            playing: false,
            phase: 0.,
            step: 1.,
            average: target as f64,
            target,
        }
    }
    #[inline]
    pub fn push(&mut self, x: f32) {
        if self.len == 4096 {
            self.start = (self.start + 1) & 4095;
            self.len -= 1;
        }
        self.data[(self.start + self.len) & 4095] = x;
        self.len += 1;
    }
    pub fn prepare(&mut self) {
        if !self.playing && self.len >= self.target {
            self.playing = true;
        }
        if self.playing {
            self.average += 0.02 * (self.len as f64 - self.average);
            self.step = 1. + ((self.average - self.target as f64) * 0.000003).clamp(-0.002, 0.002);
        }
    }
    #[inline]
    pub fn pop(&mut self) -> f32 {
        if !self.playing {
            return 0.;
        }
        if self.len < 2 {
            self.playing = false;
            self.phase = 0.;
            return 0.;
        }
        let x = self.data[self.start];
        let y = self.data[(self.start + 1) & 4095];
        let value = x + (y - x) * self.phase as f32;
        self.phase += self.step;
        let used = self.phase as usize;
        self.phase -= used as f64;
        self.start = (self.start + used) & 4095;
        self.len -= used;
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn response_matches_signal() {
        for (i, hz) in HZ.iter().enumerate() {
            for db in [-12, 6, 12] {
                let mut p = FLAT;
                p[i] = db;
                let mut eq = Equalizer::new(&p);
                let mut sum = 0.;
                let mut orig = 0.;
                for t in 0..48000 {
                    let v = 0.05 * (TAU * t as f64 * hz / 48000.).sin();
                    let y = eq.process(v as f32);
                    if t >= 24000 {
                        sum += (y as f64).powi(2);
                        orig += v * v;
                    }
                }
                assert!((10. * (sum / orig).log10() - db as f64).abs() < 0.03);
                assert!((curve(&p)[20 * i] - db as f64).abs() < 1e-6);
            }
        }
    }
    #[test]
    fn limiting_mute_bypass() {
        let mut p = [12; 13];
        p[MUTE] = 0;
        p[BYPASS] = 0;
        let mut eq = Equalizer::new(&p);
        for i in 0..48000 {
            assert!(eq.process((i as f32).sin()).abs() <= 0.981);
        }
        assert!(eq.process(f32::NAN).is_finite());
        p[MUTE] = 1;
        eq.set(&p);
        for _ in 0..500 {
            eq.process(0.2);
        }
        assert_eq!(eq.process(0.2), 0.);
        p[MUTE] = 0;
        p[BYPASS] = 1;
        eq.set(&p);
        for _ in 0..48000 {
            eq.process(0.2);
        }
        assert!((eq.process(0.2) - 0.2).abs() < 1e-4);
    }
    #[test]
    fn queue_handles_clock_drift() {
        for drift in [-1, 1] {
            let mut q = Queue::new(480);
            for i in 0..5000 {
                for _ in 0..480 + if i % 10 == 0 { drift } else { 0 } {
                    q.push(0.4)
                }
                q.prepare();
                for _ in 0..480 {
                    let x = q.pop();
                    if i > 5 {
                        assert_eq!(x, 0.4)
                    }
                }
                assert!(q.len < 1800);
            }
        }
    }
}
