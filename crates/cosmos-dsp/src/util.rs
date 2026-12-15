//! Small numeric helpers.

/// dB → linear amplitude.
#[inline]
pub fn db_to_lin(db: f32) -> f32 {
    10f32.powf(db * 0.05)
}

/// Linear amplitude → dB, floored at -180 dB.
#[inline]
pub fn lin_to_db(lin: f32) -> f32 {
    20.0 * lin.abs().max(1e-9).log10()
}

/// One-pole smoothing coefficient for a time constant in milliseconds.
/// `c = exp(-1 / (tau * fs))`; `tau <= 0` gives an instantaneous follower (c = 0).
#[inline]
pub fn time_coef(ms: f32, sample_rate: f32) -> f32 {
    if ms <= 0.0 {
        0.0
    } else {
        (-1.0 / (ms * 0.001 * sample_rate)).exp()
    }
}

/// Flush denormals / tiny values to zero (keeps IIR tails from going subnormal).
#[inline]
pub fn flush(x: f64) -> f64 {
    if x.abs() < 1e-25 {
        0.0
    } else {
        x
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn db_roundtrip() {
        for db in [-60.0f32, -6.0, 0.0, 3.0, 12.0] {
            assert!((lin_to_db(db_to_lin(db)) - db).abs() < 1e-4);
        }
    }
}
