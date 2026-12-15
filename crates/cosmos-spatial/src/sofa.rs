//! SOFA (AES69) HRTF loading via the vendored libmysofa.
//!
//! Coordinates: we keep SOFA's convention internally for datasets — azimuth in degrees,
//! counter-clockwise from the front (+90 = left), elevation +up. Public speaker APIs in
//! [`crate::layout`] use the "compass" convention (+ = right) and convert.

use std::ffi::{c_char, c_int, CStr, CString};
use std::path::Path;

#[repr(C)]
struct MysofaHrtf {
    _private: [u8; 0],
}

extern "C" {
    fn cosmos_sofa_load_file(path: *const c_char, err: *mut c_int) -> *mut MysofaHrtf;
    fn cosmos_sofa_load_bytes(data: *const c_char, size: usize, err: *mut c_int) -> *mut MysofaHrtf;
    fn cosmos_sofa_dims(h: *const MysofaHrtf, m: *mut u32, r: *mut u32, n: *mut u32);
    fn cosmos_sofa_samplerate(h: *const MysofaHrtf) -> f32;
    fn cosmos_sofa_ir(h: *const MysofaHrtf, count: *mut u32) -> *const f32;
    fn cosmos_sofa_positions(h: *const MysofaHrtf, count: *mut u32) -> *const f32;
    fn cosmos_sofa_delays(h: *const MysofaHrtf, count: *mut u32) -> *const f32;
    fn cosmos_sofa_attribute(h: *const MysofaHrtf, name: *const c_char) -> *const c_char;
    fn cosmos_sofa_free(h: *mut MysofaHrtf);
}

/// Built-in default HRTF: MIT KEMAR (normal pinna), Gardner & Martin 1994, as distributed
/// with libmysofa. See `assets/hrtf/README.md` for attribution.
pub static DEFAULT_SOFA: &[u8] = include_bytes!("../../../assets/hrtf/MIT_KEMAR_normal_pinna.sofa");

#[derive(Debug)]
pub enum SofaError {
    Open(i32),
    Unsupported(String),
}

impl std::fmt::Display for SofaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SofaError::Open(code) => write!(f, "libmysofa error {code} (file missing, not SOFA, or not SimpleFreeFieldHRIR)"),
            SofaError::Unsupported(s) => write!(f, "unsupported SOFA content: {s}"),
        }
    }
}
impl std::error::Error for SofaError {}

/// A measured HRIR dataset in memory (two receivers = left/right ear).
#[derive(Clone, Debug)]
pub struct HrirDataset {
    pub name: String,
    pub sample_rate: f32,
    /// IR length N.
    pub len: usize,
    /// (azimuth°, elevation°, radius m), SOFA convention.
    pub positions: Vec<[f32; 3]>,
    /// `ir[m][ear][n]` flattened: index `(m*2 + ear)*len + n`.
    pub ir: Vec<f32>,
}

struct Handle(*mut MysofaHrtf);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { cosmos_sofa_free(self.0) }
    }
}

impl HrirDataset {
    pub fn count(&self) -> usize {
        self.positions.len()
    }

    pub fn ear(&self, m: usize, ear: usize) -> &[f32] {
        let s = (m * 2 + ear) * self.len;
        &self.ir[s..s + self.len]
    }

    /// Load the built-in MIT KEMAR set.
    pub fn default_kemar() -> Self {
        Self::from_bytes(DEFAULT_SOFA, "MIT KEMAR (normal pinna)").expect("embedded SOFA must load")
    }

    pub fn from_file(path: &Path) -> Result<Self, SofaError> {
        let c = CString::new(path.to_string_lossy().as_bytes()).map_err(|_| SofaError::Unsupported("path contains NUL".into()))?;
        let mut err: c_int = 0;
        let h = unsafe { cosmos_sofa_load_file(c.as_ptr(), &mut err) };
        if h.is_null() {
            return Err(SofaError::Open(err));
        }
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        Self::from_handle(Handle(h), name)
    }

    pub fn from_bytes(data: &[u8], name: &str) -> Result<Self, SofaError> {
        let mut err: c_int = 0;
        let h = unsafe { cosmos_sofa_load_bytes(data.as_ptr() as *const c_char, data.len(), &mut err) };
        if h.is_null() {
            return Err(SofaError::Open(err));
        }
        Self::from_handle(Handle(h), name.to_string())
    }

    fn from_handle(h: Handle, name: String) -> Result<Self, SofaError> {
        let (mut m, mut r, mut n) = (0u32, 0u32, 0u32);
        unsafe { cosmos_sofa_dims(h.0, &mut m, &mut r, &mut n) };
        if r != 2 {
            return Err(SofaError::Unsupported(format!("{r} receivers (need 2 ears)")));
        }
        let (m, n) = (m as usize, n as usize);
        let fs = unsafe { cosmos_sofa_samplerate(h.0) };
        if !(8000.0..=384_000.0).contains(&fs) {
            return Err(SofaError::Unsupported(format!("sample rate {fs}")));
        }
        let mut cnt = 0u32;
        let irp = unsafe { cosmos_sofa_ir(h.0, &mut cnt) };
        if irp.is_null() || cnt as usize != m * 2 * n {
            return Err(SofaError::Unsupported("IR array size mismatch".into()));
        }
        let src = unsafe { std::slice::from_raw_parts(irp, cnt as usize) };
        let pp = unsafe { cosmos_sofa_positions(h.0, &mut cnt) };
        if pp.is_null() || (cnt as usize) < m * 3 {
            return Err(SofaError::Unsupported("source positions".into()));
        }
        let pos = unsafe { std::slice::from_raw_parts(pp, m * 3) };
        let positions: Vec<[f32; 3]> = pos.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
        let dp = unsafe { cosmos_sofa_delays(h.0, &mut cnt) };
        let delays = if dp.is_null() { &[][..] } else { unsafe { std::slice::from_raw_parts(dp, cnt as usize) } };

        // Apply Data.Delay (integer part) so every IR carries its own onset.
        let mut extra = 0usize;
        for d in delays {
            extra = extra.max(d.max(0.0).round() as usize);
        }
        let len = n + extra;
        let mut ir = vec![0.0f32; m * 2 * len];
        for mi in 0..m {
            for e in 0..2 {
                let d = match delays.len() {
                    2 => delays[e],
                    l if l == m * 2 => delays[mi * 2 + e],
                    _ => 0.0,
                }
                .max(0.0)
                .round() as usize;
                let s = &src[(mi * 2 + e) * n..(mi * 2 + e + 1) * n];
                let dst = &mut ir[(mi * 2 + e) * len + d..(mi * 2 + e) * len + d + n];
                dst.copy_from_slice(s);
            }
        }
        let _ = attribute(&h, "Title");
        Ok(Self { name, sample_rate: fs, len, positions, ir })
    }
}

fn attribute(h: &Handle, name: &str) -> Option<String> {
    let c = CString::new(name).ok()?;
    let p = unsafe { cosmos_sofa_attribute(h.0, c.as_ptr()) };
    if p.is_null() {
        None
    } else {
        Some(unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned())
    }
}

/// Unit vector for SOFA spherical (az CCW from front, el up): x front, y left, z up.
pub fn sph_to_unit(az_deg: f32, el_deg: f32) -> [f32; 3] {
    let (az, el) = (az_deg.to_radians(), el_deg.to_radians());
    [el.cos() * az.cos(), el.cos() * az.sin(), el.sin()]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn loads_embedded_kemar() {
        let d = HrirDataset::default_kemar();
        assert!(d.count() > 700, "{}", d.count());
        assert!(d.sample_rate == 44100.0 || d.sample_rate == 48000.0);
        assert!(d.len >= 128);
        // a source at +90 (left) must be louder in the left ear
        let m = (0..d.count())
            .min_by(|&a, &b| {
                let da = (d.positions[a][0] - 90.0).abs() + d.positions[a][1].abs();
                let db = (d.positions[b][0] - 90.0).abs() + d.positions[b][1].abs();
                da.partial_cmp(&db).unwrap()
            })
            .unwrap();
        let e = |x: &[f32]| x.iter().map(|v| v * v).sum::<f32>();
        assert!(e(d.ear(m, 0)) > 4.0 * e(d.ear(m, 1)));
    }

    #[test]
    fn bad_bytes_rejected() {
        assert!(HrirDataset::from_bytes(b"not a sofa file", "x").is_err());
    }
}
