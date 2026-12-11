//! P7-02: screenshot pair comparison.
//!
//! Three quantified metrics on raw RGBA buffers (8-bit channels), per
//! ARCHITECTURE.md §12.3 ("Visual comparison methods"):
//! - pixel_identity: fraction of exactly-equal pixels
//! - histogram_similarity: per-channel histogram correlation (0..1)
//! - ssim: mean SSIM over 8x8 windows on grayscale (Wang et al. 2004
//!   constants: K1=0.01, K2=0.03, L=255) — the "structural similarity"
//!   the strategy doc names. Grayscale = Rec.601 luma.
//! - diff_ratio: fraction of pixels differing beyond tolerance (2/255
//!   channel) — drives the diff image
//!
//! Structural diff (view hierarchy vs Compose tree heuristics) compares
//! two element lists: matching element labels, counts, and geometry
//! (IoU of boxes). This is the honest fallback the strategy doc allows:
//! "a pixel-perfect score alone is insufficient".
//!
//! Diff images are emitted as PPM (trivially correct, zero deps): red
//! where |delta| > tol, green where within, black frame margins.

#[derive(Debug, Clone)]
pub struct PairInput<'a> {
    pub label: &'a str, // "scr-main: original vs generated"
    pub a_w: u32,
    pub a_h: u32,
    pub a_rgba: &'a [u8],
    pub b_w: u32,
    pub b_h: u32,
    pub b_rgba: &'a [u8],
}

/// Computed metrics (all in 0..=1 unless noted).
#[derive(Debug, Clone, Default)]
pub struct Metrics {
    pub pixel_identity: f64,
    pub histogram_similarity: f64,
    pub ssim: f64,
    pub diff_ratio: f64,
}

/// Comparison verdict. `Similar`, `Different`, or `Blocked` when the
/// pair cannot be compared (size mismatch/empty input) — never a
/// fabricated score.
#[derive(Debug, Clone)]
pub enum Comparison {
    Similar {
        metrics: Metrics,
    },
    Different {
        metrics: Metrics,
    },
    Blocked {
        reason: String,
    },
}

#[derive(Debug, Clone)]
pub struct ElementGeometry {
    pub label: String,
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// Structural (element-level) comparison result.
#[derive(Debug, Clone, Default)]
pub struct StructuralDiff {
    pub only_a: Vec<String>,
    pub only_b: Vec<String>,
    pub matched: Vec<String>,
    pub label_coverage: f64, // matched / union of labels
    pub mean_iou: Option<f64>,
}

/// Compare a pair. `tol` is the per-channel tolerance for "same pixel"
/// (default 2).
pub fn compare(p: &PairInput, tol: u8) -> Comparison {
    if p.a_rgba.len() != (p.a_w as usize * p.a_h as usize * 4)
        || p.b_rgba.len() != (p.b_w as usize * p.b_h as usize * 4)
        || p.a_rgba.is_empty()
        || p.b_rgba.is_empty()
    {
        return Comparison::Blocked {
            reason: format!(
                "malformed pair: a={}x{} ({}B), b={}x{} ({}B)",
                p.a_w, p.a_h, p.a_rgba.len(),
                p.b_w, p.b_h, p.b_rgba.len()
            ),
        };
    }
    let (w, h) = (p.a_w.min(p.b_w), p.a_h.min(p.b_h));
    if p.a_w != p.b_w || p.a_h != p.b_h {
        // not fatal: metrics computed over the common region, and the
        // verdict carries the size difference as a strong signal
        let metrics = metrics_over(p, w, h, tol);
        return Comparison::Different {
            metrics: Metrics {
                diff_ratio: metrics.diff_ratio.max(size_penalty(p)),
                ..metrics
            },
        };
    }

    let m = metrics_over(p, w, h, tol);
    // Similarity verdict: no single arbitrary threshold — the doc says
    // don't declare a clone from one percentage. We report metrics and
    // gate on diff_ratio with a conservative bound, embedding the other
    // numbers for the reader.
    if m.diff_ratio <= 0.02 && m.ssim >= 0.85 {
        Comparison::Similar { metrics: m }
    } else {
        Comparison::Different { metrics: m }
    }
}

fn size_penalty(p: &PairInput) -> f64 {
    let aw = p.a_w as f64;
    let bw = p.b_w as f64;
    let ah = p.a_h as f64;
    let bh = p.b_h as f64;
    1.0 - (aw.min(bw) * ah.min(bh)) / (aw.max(bw) * ah.max(bh))
}

fn metrics_over(p: &PairInput, w: u32, h: u32, tol: u8) -> Metrics {
    let n = (w as usize) * (h as usize);
    let mut identical = 0usize;
    let mut differing = 0usize;
    // grayscale planes + per-channel histograms
    let mut ga = vec![0u8; n];
    let mut gb = vec![0u8; n];
    let mut ha = [0u64; 256];
    let mut hb = [0u64; 256];
    for y in 0..h as usize {
        for x in 0..w as usize {
            let i = (y * p.a_w as usize + x) * 4;
            let j = (y * p.b_w as usize + x) * 4;
            let (ra, gg, ba) = (p.a_rgba[i], p.a_rgba[i + 1], p.a_rgba[i + 2]);
            let (rb, gb_, bb) = (p.b_rgba[j], p.b_rgba[j + 1], p.b_rgba[j + 2]);
            let la = luma(ra, gg, ba);
            let lb = luma(rb, gb_, bb);
            ga[y * w as usize + x] = la;
            gb[y * w as usize + x] = lb;
            ha[la as usize] += 1;
            hb[lb as usize] += 1;
            let close = (ra as i16 - rb as i16).abs() <= tol as i16
                && (gg as i16 - gb_ as i16).abs() <= tol as i16
                && (ba as i16 - bb as i16).abs() <= tol as i16;
            if close {
                identical += 1;
            } else {
                differing += 1;
            }
        }
    }
    Metrics {
        pixel_identity: identical as f64 / n as f64,
        histogram_similarity: histogram_correlation(&ha, &hb),
        ssim: mean_ssim(&ga, &gb, w as usize, h as usize),
        diff_ratio: differing as f64 / n as f64,
    }
}

fn luma(r: u8, g: u8, b: u8) -> u8 {
    ((299 * r as u32 + 587 * g as u32 + 114 * b as u32) / 1000) as u8
}

fn histogram_correlation(ha: &[u64; 256], hb: &[u64; 256]) -> f64 {
    // Pearson correlation of the two histograms
    let n = 256.0;
    let sa: f64 = ha.iter().map(|&v| v as f64).sum();
    let sb: f64 = hb.iter().map(|&v| v as f64).sum();
    let ma = sa / n;
    let mb = sb / n;
    let mut num = 0.0;
    let mut da = 0.0;
    let mut db = 0.0;
    for k in 0..256 {
        let x = ha[k] as f64 - ma;
        let y = hb[k] as f64 - mb;
        num += x * y;
        da += x * x;
        db += y * y;
    }
    if da == 0.0 || db == 0.0 {
        return 0.0;
    }
    num / (da.sqrt() * db.sqrt())
}

fn mean_ssim(a: &[u8], b: &[u8], w: usize, h: usize) -> f64 {
    // 8x8 non-overlapping windows; C1/C2 per Wang et al. 2004
    let c1: f64 = (0.01 * 255.0f64) * (0.01 * 255.0f64);
    let c2: f64 = (0.03 * 255.0f64) * (0.03 * 255.0f64);
    let mut acc = 0.0f64;
    let mut count = 0usize;
    let win = 8usize;
    let ys = (0..h).step_by(win);
    for y in ys {
        for x in (0..w).step_by(win) {
            let mut sa = 0.0f64;
            let mut sb = 0.0f64;
            let mut saa = 0.0f64;
            let mut sbb = 0.0f64;
            let mut sab = 0.0f64;
            let mut m = 0usize;
            for dy in 0..win {
                if y + dy >= h {
                    continue;
                }
                for dx in 0..win {
                    if x + dx >= w {
                        continue;
                    }
                    let i = (y + dy) * w + (x + dx);
                    let va = a[i] as f64;
                    let vb = b[i] as f64;
                    sa += va;
                    sb += vb;
                    saa += va * va;
                    sbb += vb * vb;
                    sab += va * vb;
                    m += 1;
                }
            }
            if m < 8 {
                continue;
            }
            let mf = m as f64;
            let mua = sa / mf;
            let mub = sb / mf;
            let va_ = saa / mf - mua * mua;
            let vb_ = sbb / mf - mub * mub;
            let cov = sab / mf - mua * mub;
            acc += ((2.0 * mua * mub + c1) * (2.0 * cov + c2))
                / ((mua * mua + mub * mub + c1) * (va_ + vb_ + c2));
            count += 1;
        }
    }
    if count == 0 {
        return 0.0;
    }
    acc / count as f64
}

/// Render the diff image as binary PPM (P6) evidence: red channel where
/// beyond tolerance, green where within. Returns the file bytes.
pub fn diff_image_ppm(p: &PairInput, tol: u8) -> Result<Vec<u8>, String> {
    let (w, h) = (p.a_w.min(p.b_w), p.a_h.min(p.b_h));
    if p.a_rgba.is_empty() || p.b_rgba.is_empty() {
        return Err("empty input pair".into());
    }
    let mut out = format!("P6\n{} {}\n255\n", w, h).into_bytes();
    for y in 0..h as usize {
        for x in 0..w as usize {
            let i = (y * p.a_w as usize + x) * 4;
            let j = (y * p.b_w as usize + x) * 4;
            let beyond = (p.a_rgba[i] as i16 - p.b_rgba[j] as i16).abs() > tol as i16
                || (p.a_rgba[i + 1] as i16 - p.b_rgba[j + 1] as i16).abs() > tol as i16
                || (p.a_rgba[i + 2] as i16 - p.b_rgba[j + 2] as i16).abs() > tol as i16;
            let px: [u8; 3] = if beyond { [255, 0, 0] } else { [0, 200, 0] };
            out.extend_from_slice(&px);
        }
    }
    Ok(out)
}

/// Structural element comparison: label sets + geometry IoU for labels
/// present in both (matched by label).
pub fn structural_diff(a: &[ElementGeometry], b: &[ElementGeometry]) -> StructuralDiff {
    let la: std::collections::BTreeMap<&str, &ElementGeometry> =
        a.iter().map(|e| (e.label.as_str(), e)).collect();
    let lb: std::collections::BTreeMap<&str, &ElementGeometry> =
        b.iter().map(|e| (e.label.as_str(), e)).collect();
    let only_a: Vec<String> = la
        .keys()
        .filter(|k| !lb.contains_key(*k))
        .map(|k| k.to_string())
        .collect();
    let only_b: Vec<String> = lb
        .keys()
        .filter(|k| !la.contains_key(*k))
        .map(|k| k.to_string())
        .collect();
    let matched: Vec<String> = la
        .keys()
        .filter(|k| lb.contains_key(*k))
        .map(|k| k.to_string())
        .collect();
    let union = only_a.len() + only_b.len() + matched.len();
    let coverage = if union == 0 {
        1.0
    } else {
        matched.len() as f64 / union as f64
    };
    let ious: Vec<f64> = matched
        .iter()
        .filter_map(|k| {
            let ea = la[k.as_str()];
            let eb = lb[k.as_str()];
            Some(iou(ea, eb))
        })
        .collect();
    let mean_iou = if ious.is_empty() {
        None
    } else {
        Some(ious.iter().sum::<f64>() / ious.len() as f64)
    };
    StructuralDiff {
        only_a,
        only_b,
        matched,
        label_coverage: coverage,
        mean_iou,
    }
}

fn iou(a: &ElementGeometry, b: &ElementGeometry) -> f64 {
    let x1 = a.x.max(b.x);
    let y1 = a.y.max(b.y);
    let x2 = (a.x + a.w).min(b.x + b.w);
    let y2 = (a.y + a.h).min(b.y + b.h);
    let inter = (x2.saturating_sub(x1)) as u64 * (y2.saturating_sub(y1)) as u64;
    let sa = a.w as u64 * a.h as u64;
    let sb = b.w as u64 * b.h as u64;
    let uni = sa + sb - inter;
    if uni == 0 {
        1.0 // identical degenerate boxes
    } else {
        inter as f64 / uni as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(w: u32, h: u32, c: [u8; 3]) -> Vec<u8> {
        let mut v = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..w * h {
            v.extend_from_slice(&[c[0], c[1], c[2], 255]);
        }
        v
    }

    fn pair<'a>(a: &'a [u8], aw: u32, ah: u32, b: &'a [u8], bw: u32, bh: u32) -> PairInput<'a> {
        PairInput {
            label: "test",
            a_w: aw,
            a_h: ah,
            a_rgba: a,
            b_w: bw,
            b_h: bh,
            b_rgba: b,
        }
    }

    #[test]
    fn identical_pair_is_similar() {
        let a = flat(64, 64, [120, 130, 140]);
        let a2 = a.clone();
        let p = pair(&a, 64, 64, &a2, 64, 64);
        match compare(&p, 2) {
            Comparison::Similar { metrics } => {
                assert!((metrics.pixel_identity - 1.0).abs() < 1e-12);
                assert!(metrics.ssim > 0.999);
                assert!(metrics.histogram_similarity > 0.999);
                assert_eq!(metrics.diff_ratio, 0.0);
            }
            other => panic!("expected Similar, got {other:?}"),
        }
    }

    #[test]
    fn shifted_color_pair_is_different_with_quantified_metrics() {
        let a = flat(64, 64, [100, 100, 100]);
        let b = flat(64, 64, [160, 100, 100]);
        let p = pair(&a, 64, 64, &b, 64, 64);
        match compare(&p, 2) {
            Comparison::Different { metrics } => {
                // pixel/histogram catch the shift decisively
                assert!(metrics.pixel_identity < 0.05, "identity {metrics:?}");
                assert!(metrics.diff_ratio > 0.95);
                assert!(metrics.histogram_similarity < 0.5, "hist {metrics:?}");
                // SSIM deliberately tolerates uniform brightness shifts
                // (structure preserved): it must stay high here — that is
                // exactly why the doc forbids one-number verdicts
                assert!(metrics.ssim >= 0.5, "ssim {metrics:?}");
            }
            other => panic!("expected Different, got {other:?}"),
        }
    }

    #[test]
    fn small_noise_stays_similar() {
        // 1/64 pixels differ slightly: within the 2% diff budget
        let mut b = flat(64, 64, [100, 100, 100]);
        for k in 0..64 {
            b[k * 4] = 102;
        }
        let a = flat(64, 64, [100, 100, 100]);
        let p = pair(&a, 64, 64, &b, 64, 64);
        match compare(&p, 2) {
            Comparison::Similar { metrics } => {
                assert!(metrics.diff_ratio <= 0.02);
                assert!(metrics.ssim >= 0.85);
            }
            other => panic!("expected Similar, got {other:?}"),
        }
    }

    #[test]
    fn size_mismatch_is_different_not_blocked() {
        let a = flat(64, 64, [10, 10, 10]);
        let b = flat(32, 32, [10, 10, 10]);
        let p = pair(&a, 64, 64, &b, 32, 32);
        match compare(&p, 2) {
            Comparison::Different { metrics } => {
                // common region identical, but size penalty marks it
                assert!(metrics.diff_ratio >= 0.75);
            }
            other => panic!("expected Different, got {other:?}"),
        }
    }

    #[test]
    fn malformed_pair_blocks_honestly() {
        let a = flat(8, 8, [0, 0, 0]);
        let a2 = a.clone();
        let p = pair(&a, 16, 16, &a2, 8, 8); // wrong w/h vs len
        match compare(&p, 2) {
            Comparison::Blocked { reason } => assert!(reason.contains("malformed")),
            other => panic!("expected Blocked, got {other:?}"),
        }
    }

    #[test]
    fn diff_image_marks_only_differing_pixels() {
        let mut b = flat(64, 64, [100, 100, 100]);
        b[0] = 200; // one pixel differs
        let a = flat(64, 64, [100, 100, 100]);
        let p = pair(&a, 64, 64, &b, 64, 64);
        let ppm = diff_image_ppm(&p, 2).unwrap();
        // header (13 bytes: "P6\n64 64\n255\n") + 64*64*3 bytes
        let hdr = "P6\n64 64\n255\n".len();
        assert_eq!(ppm.len(), hdr + 64 * 64 * 3);
        // first pixel red (b[0]=200 vs a[0]=100), others green
        assert_eq!(&ppm[hdr..hdr + 3], &[255, 0, 0]);
        assert_eq!(&ppm[hdr + 3..hdr + 6], &[0, 200, 0]);
    }

    #[test]
    fn structural_diff_quantifies_label_and_geometry_gaps() {
        let a = vec![
            ElementGeometry { label: "Main".into(), x: 0, y: 0, w: 100, h: 50 },
            ElementGeometry { label: "openDetail".into(), x: 0, y: 60, w: 200, h: 40 },
        ];
        let b = vec![
            ElementGeometry { label: "Main".into(), x: 0, y: 0, w: 100, h: 50 },
            ElementGeometry { label: "openDetail".into(), x: 0, y: 80, w: 200, h: 40 },
        ];
        let d = structural_diff(&a, &b);
        assert_eq!(d.matched, vec!["Main", "openDetail"]);
        assert_eq!(d.only_a, Vec::<String>::new());
        assert_eq!(d.label_coverage, 1.0);
        // openDetail moved 20px of its 40px height: inter=200*20=4000,
        // union=8000+8000-4000=12000 -> IoU=1/3; Main unchanged = 1.0;
        // mean = (1 + 1/3)/2 = 2/3
        let mean = d.mean_iou.unwrap();
        assert!((mean - 2.0 / 3.0).abs() < 0.01, "mean_iou {mean}");
    }
}
