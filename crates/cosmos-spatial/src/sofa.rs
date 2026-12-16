//! SOFA (AES69) HRTF loading, in pure Rust (HDF5 via the `hdf5-reader` crate).
//!
//! Coordinates: we keep SOFA's convention internally for datasets — azimuth in degrees,
//! counter-clockwise from the front (+90 = left), elevation +up. Public speaker APIs in
//! [`crate::layout`] use the "compass" convention (+ = right) and convert.
//!
//! Behaviour matches the libmysofa-based loader this replaced (`mysofa_load` +
//! `mysofa_check` + `mysofa_tospherical`): SimpleFreeFieldHRIR only, values as f32,
//! cartesian source positions converted to spherical with azimuth in [0, 360).

use hdf5_reader::Hdf5File;
use std::path::Path;

/// Built-in default HRTF: MIT KEMAR (normal pinna), Gardner & Martin 1994, as distributed
/// with libmysofa. See `assets/hrtf/README.md` for attribution.
pub static DEFAULT_SOFA: &[u8] = include_bytes!("../../../assets/hrtf/MIT_KEMAR_normal_pinna.sofa");

#[derive(Debug)]
pub enum SofaError {
    /// File missing, unreadable, or not HDF5.
    Open(String),
    /// Valid HDF5 but not a SOFA file this loader supports.
    Unsupported(String),
}

impl std::fmt::Display for SofaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SofaError::Open(e) => write!(f, "cannot open SOFA file ({e})"),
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
        // Read into memory (SOFA files are small) so the file is not kept mapped or locked.
        let data = std::fs::read(path).map_err(|e| SofaError::Open(e.to_string()))?;
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let f = Hdf5File::from_vec(data).map_err(|e| SofaError::Open(e.to_string()))?;
        Self::from_hdf5(&f, name)
    }

    pub fn from_bytes(data: &[u8], name: &str) -> Result<Self, SofaError> {
        let f = Hdf5File::from_bytes(data).map_err(|e| SofaError::Open(e.to_string()))?;
        Self::from_hdf5(&f, name.to_string())
    }

    fn from_hdf5(f: &Hdf5File, name: String) -> Result<Self, SofaError> {
        let un = |s: String| SofaError::Unsupported(s);
        let root = f.root_group().map_err(|e| SofaError::Open(e.to_string()))?;
        let gattr = |n: &str| root.attribute(n).ok().and_then(|a| a.read_string().ok()).map(|s| s.trim_end_matches('\0').to_string());
        if gattr("Conventions").as_deref() != Some("SOFA") {
            return Err(un("not a SOFA file (Conventions attribute missing)".into()));
        }
        match gattr("SOFAConventions").as_deref() {
            Some("SimpleFreeFieldHRIR") => {}
            other => return Err(un(format!("convention {:?} (need SimpleFreeFieldHRIR)", other.unwrap_or("none")))),
        }

        // Data.IR: [M, R, N]
        let ir_ds = f.dataset("Data.IR").map_err(|e| un(format!("Data.IR: {e}")))?;
        let shape = ir_ds.shape().to_vec();
        if shape.len() != 3 {
            return Err(un(format!("Data.IR has {} dimensions (need M x R x N)", shape.len())));
        }
        let (m, r, n) = (shape[0] as usize, shape[1] as usize, shape[2] as usize);
        if r != 2 {
            return Err(un(format!("{r} receivers (need 2 ears)")));
        }
        if m == 0 || n == 0 {
            return Err(un("empty Data.IR".into()));
        }
        let src = read_f32(f, "Data.IR")?;
        if src.len() != m * 2 * n {
            return Err(un("IR array size mismatch".into()));
        }

        let fs = read_f32(f, "Data.SamplingRate")?.first().copied().unwrap_or(0.0);
        if !(8000.0..=384_000.0).contains(&fs) {
            return Err(un(format!("sample rate {fs}")));
        }

        // SourcePosition: [M, 3], spherical (deg, deg, m) or cartesian (m).
        let pos_ds = f.dataset("SourcePosition").map_err(|e| un(format!("SourcePosition: {e}")))?;
        let pos_type = pos_ds.attribute("Type").ok().and_then(|a| a.read_string().ok()).unwrap_or_default();
        let pos = read_f32(f, "SourcePosition")?;
        if pos.len() < m * 3 {
            return Err(un("source positions".into()));
        }
        let cartesian = pos_type.trim_end_matches('\0').eq_ignore_ascii_case("cartesian");
        let positions: Vec<[f32; 3]> = pos[..m * 3]
            .chunks_exact(3)
            .map(|c| if cartesian { cart_to_sph([c[0], c[1], c[2]]) } else { [c[0], c[1], c[2]] })
            .collect();

        // Data.Delay: [1, R] or [M, R] samples; optional.
        let delays = if f.dataset("Data.Delay").is_ok() { read_f32(f, "Data.Delay")? } else { Vec::new() };

        // Apply Data.Delay (integer part) so every IR carries its own onset.
        let mut extra = 0usize;
        for d in &delays {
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
        Ok(Self { name, sample_rate: fs, len, positions, ir })
    }
}

/// Read a numeric dataset as f32 in row-major order (stored as f64 or f32 in SOFA files).
fn read_f32(f: &Hdf5File, path: &str) -> Result<Vec<f32>, SofaError> {
    let ds = f.dataset(path).map_err(|e| SofaError::Unsupported(format!("{path}: {e}")))?;
    match ds.read_array::<f64>() {
        Ok(a) => Ok(a.iter().map(|&v| v as f32).collect()),
        Err(_) => ds
            .read_array::<f32>()
            .map(|a| a.iter().copied().collect())
            .map_err(|e| SofaError::Unsupported(format!("{path}: {e}"))),
    }
}

/// Cartesian (x front, y left, z up) to SOFA spherical, as libmysofa's `mysofa_c2s`:
/// azimuth in [0, 360), elevation in degrees, radius in metres.
fn cart_to_sph(c: [f32; 3]) -> [f32; 3] {
    let [x, y, z] = c;
    let r = (x * x + y * y + z * z).sqrt();
    let theta = z.atan2((x * x + y * y).sqrt());
    let phi = y.atan2(x);
    [(phi.to_degrees() + 360.0) % 360.0, theta.to_degrees(), r]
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
    fn cartesian_conversion_matches_libmysofa() {
        let s = cart_to_sph([0.0, 1.0, 0.0]);
        assert!((s[0] - 90.0).abs() < 1e-4 && s[1].abs() < 1e-4 && (s[2] - 1.0).abs() < 1e-6);
        let s = cart_to_sph([0.0, -2.0, 0.0]);
        assert!((s[0] - 270.0).abs() < 1e-4 && (s[2] - 2.0).abs() < 1e-6);
        let s = cart_to_sph([1.0, 0.0, 1.0]);
        assert!(s[0].abs() < 1e-4 && (s[1] - 45.0).abs() < 1e-4);
    }

    #[test]
    fn bad_bytes_rejected() {
        assert!(HrirDataset::from_bytes(b"not a sofa file", "x").is_err());
    }
}
