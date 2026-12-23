use crate::build_order::{Point, Result};
use image::{GrayImage, ImageReader, Limits};
use std::path::Path;

#[derive(Debug, Clone, Copy)]
pub struct Hit {
    pub point: Point,
    pub score: f64,
}

pub struct Template {
    pixels: GrayImage,
    samples: Vec<(usize, usize, u8)>,
    sample_norm: Moments,
    full_norm: Moments,
}

#[derive(Default)]
struct Moments {
    count: i64,
    sum: i64,
    sum_sq: i64,
}

impl Moments {
    fn add(&mut self, v: i64) {
        self.count += 1;
        self.sum += v;
        self.sum_sq += v * v;
    }
    fn variance(&self) -> i64 {
        self.sum_sq * self.count - self.sum * self.sum
    }
}

fn corr(a: &Moments, b: &Moments, dot: i64) -> f64 {
    let cov = dot * a.count - a.sum * b.sum;
    let variance = b.variance();
    if cov <= 0 || variance <= 0 {
        return 0.0;
    }
    cov as f64 / (a.variance() as f64 * variance as f64).sqrt()
}

pub fn read_png(path: &Path) -> Result<GrayImage> {
    let mut reader = ImageReader::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    reader.set_format(image::ImageFormat::Png);
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(160 * 1024 * 1024);
    reader.limits(limits);
    reader
        .decode()
        .map(|p| p.into_luma8())
        .map_err(|e| format!("{}: {e}", path.display()))
}

impl Template {
    pub fn new(pixels: GrayImage) -> Result<Self> {
        let (w, h) = pixels.dimensions();
        if !(2..=512).contains(&w) || !(2..=512).contains(&h) {
            return Err("template must be between 2x2 and 512x512 pixels".into());
        }
        let mut full_norm = Moments::default();
        for &v in pixels.as_raw() {
            full_norm.add(i64::from(v));
        }
        if full_norm.variance() <= 0 {
            return Err("template has no contrast".into());
        }
        let mut samples = Vec::new();
        let mut sample_norm = Moments::default();
        let (cols, rows) = (w.min(8), h.min(8));
        for row in 0..rows {
            let (lo_y, hi_y) = (row * h / rows, (row + 1) * h / rows);
            for col in 0..cols {
                let (lo_x, hi_x) = (col * w / cols, (col + 1) * w / cols);
                // Offset within each cell so regular artwork is less likely to alias.
                let x = lo_x + (row * 7 + col * 3 + 1) % (hi_x - lo_x);
                let y = lo_y + (row * 5 + col * 11 + 1) % (hi_y - lo_y);
                let v = pixels.get_pixel(x, y).0[0];
                samples.push((x as usize, y as usize, v));
                sample_norm.add(i64::from(v));
            }
        }
        if sample_norm.variance() == 0 {
            let other = pixels
                .enumerate_pixels()
                .find(|&(_, _, p)| p.0[0] != samples[0].2);
            if let Some((x, y, p)) = other {
                samples.push((x as usize, y as usize, p.0[0]));
                sample_norm.add(i64::from(p.0[0]));
            }
        }
        Ok(Self {
            pixels,
            samples,
            sample_norm,
            full_norm,
        })
    }

    pub fn locate(
        &self,
        screen: &GrayImage,
        confidence: f64,
        mut guard: impl FnMut() -> Result<()>,
    ) -> Result<Option<Hit>> {
        let (w, h) = (self.pixels.width() as usize, self.pixels.height() as usize);
        let (sw, sh) = (screen.width() as usize, screen.height() as usize);
        if w > sw || h > sh {
            return Ok(None);
        }
        let screen = screen.as_raw();
        let offsets: Vec<_> = self
            .samples
            .iter()
            .map(|&(x, y, v)| (y * sw + x, i64::from(v)))
            .collect();
        let (mut best, mut best_score) = (None, confidence);
        let screened = (confidence - 0.20).max(0.25);
        for y in 0..=sh - h {
            if y % 8 == 0 {
                guard()?;
            }
            for x in 0..=sw - w {
                let origin = y * sw + x;
                let mut a = Moments {
                    count: self.sample_norm.count,
                    ..Moments::default()
                };
                let mut dot = 0;
                for &(offset, v) in &offsets {
                    let p = i64::from(screen[origin + offset]);
                    a.sum += p;
                    a.sum_sq += p * p;
                    dot += p * v;
                }
                if corr(&self.sample_norm, &a, dot) < screened {
                    continue;
                }
                let mut a = Moments::default();
                let mut dot = 0;
                for (row, tr) in self.pixels.as_raw().chunks_exact(w).enumerate() {
                    let start = origin + row * sw;
                    for (&p, &v) in screen[start..start + w].iter().zip(tr) {
                        let p = i64::from(p);
                        a.add(p);
                        dot += p * i64::from(v);
                    }
                }
                let score = corr(&self.full_norm, &a, dot);
                if score >= best_score && (score > best_score || best.is_none()) {
                    best_score = score;
                    best = Some(Hit {
                        point: Point((x + w / 2) as i32, (y + h / 2) as i32),
                        score,
                    });
                    if score >= 1.0 {
                        return Ok(best);
                    }
                }
            }
        }
        Ok(best)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Luma;

    fn pattern() -> GrayImage {
        GrayImage::from_fn(13, 11, |x, y| {
            Luma([((x * 97 + y * 31 + x * y * 11) % 175) as u8])
        })
    }

    #[test]
    fn locates_brightness_shifted_template_at_bottom_right() {
        let pixels = pattern();
        let mut image = GrayImage::new(80, 60);
        for (x, y, p) in pixels.enumerate_pixels() {
            image.put_pixel(x + 67, y + 49, Luma([p.0[0] + 18]));
        }
        let matched = Template::new(pixels)
            .unwrap()
            .locate(&image, 0.85, || Ok(()))
            .unwrap()
            .unwrap();
        assert_eq!(matched.point, Point(73, 54));
        assert!((matched.score - 1.0).abs() < 1e-9);
    }

    #[test]
    fn rejects_flat_template_and_flat_or_too_small_screen() {
        assert!(Template::new(GrayImage::new(3, 3)).is_err());
        let template = Template::new(pattern()).unwrap();
        assert!(
            template
                .locate(&GrayImage::new(20, 20), 0.85, || Ok(()))
                .unwrap()
                .is_none()
        );
        assert!(
            template
                .locate(&GrayImage::new(3, 4), 0.85, || Ok(()))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn cancels_scans_and_does_not_match_inverted_pattern() {
        let pixels = pattern();
        let template = Template::new(pixels.clone()).unwrap();
        let inverted = GrayImage::from_fn(13, 11, |x, y| Luma([255 - pixels.get_pixel(x, y).0[0]]));
        assert!(
            template
                .locate(&inverted, 0.85, || Ok(()))
                .unwrap()
                .is_none()
        );
        assert!(
            template
                .locate(&inverted, 0.85, || Err("cancelled".into()))
                .is_err()
        );
    }
}
