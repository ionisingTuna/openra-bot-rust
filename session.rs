use crate::{
    Settings,
    build_order::{self, Button, Desktop, Point, Result, Size, Target},
    vision::{Hit, Template, read_png},
};
use image::GrayImage;
use std::{
    collections::HashMap,
    path::Path,
    thread,
    time::{Duration, Instant},
};

pub trait Surface {
    fn guard(&self) -> Result<()>;
    fn capture(&self) -> Result<GrayImage>;
    fn click(&self, local: Point, button: Button) -> Result<()>;
    fn buildings_tab(&self) -> Result<()>;
    fn deploy(&self) -> Result<()>;
    fn size(&self) -> Size;
}

pub struct Profile {
    normal: HashMap<Target, Vec<Template>>,
    ready: HashMap<Target, Vec<Template>>,
}

impl Profile {
    pub fn load(path: &Path, legacy: bool) -> Result<Self> {
        let mut p = Self {
            normal: HashMap::new(),
            ready: HashMap::new(),
        };
        let mut absent = Vec::new();
        for t in Target::ALL {
            let names = t
                .templates()
                .iter()
                .map(|s| (*s).to_owned())
                .collect::<Vec<_>>();
            let entries = load_group(path, &names)?;
            if entries.is_empty() {
                absent.push(format!("{}: {}", t.label(), names.join(" / ")));
            }
            p.normal.insert(t, entries);
            if !legacy && build_order::BUILDINGS.iter().any(|(b, _)| *b == t) {
                let names = names
                    .iter()
                    .map(|s| format!("ready-{s}"))
                    .collect::<Vec<_>>();
                let entries = load_group(path, &names)?;
                if entries.is_empty() {
                    absent.push(format!("{} ready: {}", t.label(), names.join(" / ")));
                }
                p.ready.insert(t, entries);
            }
        }
        if !absent.is_empty() {
            return Err(format!(
                "incomplete template profile at {}:\n  {}",
                path.display(),
                absent.join("\n  ")
            ));
        }
        Ok(p)
    }

    pub fn check_start(&self, frame: &GrayImage, confidence: f64) -> Result<Hit> {
        let mut best: Option<Hit> = None;
        for crop in &self.normal[&Target::Mcv] {
            if let Some(hit) = crop.locate(frame, confidence, || Ok(()))?
                && best.is_none_or(|previous| hit.score > previous.score)
            {
                best = Some(hit);
            }
        }
        best.ok_or_else(|| format!(
            "cannot find an undeployed MCV at confidence {confidence:.2}; check the camera, pixel scale and profile"
        ))
    }
}

fn load_group(path: &Path, names: &[String]) -> Result<Vec<Template>> {
    let mut found = Vec::new();
    for name in names {
        let file = path.join(name);
        if !file
            .try_exists()
            .map_err(|e| format!("{}: {e}", file.display()))?
        {
            continue;
        }
        let image = read_png(&file)?;
        let template = Template::new(image).map_err(|e| format!("{}: {e}", file.display()))?;
        found.push(template);
    }
    Ok(found)
}

pub fn run(surface: impl Surface, config: Settings, profile: Profile) -> Result<()> {
    let mut bot = Session {
        surface,
        profile,
        confidence: config.confidence,
    };
    build_order::run(&mut bot, config.spacing, config.delay_scale, config.legacy)?;
    println!("Opening actions sent; check the light tank queue in the game.");
    Ok(())
}

pub fn save_new(image: &GrayImage, path: &Path) -> Result<()> {
    let file = std::fs::File::create_new(path).map_err(|e| format!("{}: {e}", path.display()))?;
    image
        .write_to(&mut std::io::BufWriter::new(file), image::ImageFormat::Png)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(())
}

struct Session<S> {
    surface: S,
    profile: Profile,
    confidence: f64,
}

impl<S: Surface> Session<S> {
    fn search(
        &self,
        group: &[Template],
        confidence: f64,
        timeout: Duration,
        around: Option<Point>,
    ) -> Result<Option<Point>> {
        let expires = Instant::now() + timeout;
        loop {
            self.surface.guard()?;
            let frame = self.surface.capture()?;
            self.surface.guard()?;
            // The READY overlay must belong to the icon that we actually queued.
            let clipped = around.map(|Point(x, y)| {
                let x1 = (x - 48).max(0) as u32;
                let y1 = (y - 32).max(0) as u32;
                let x2 = ((x + 48) as u32).min(frame.width());
                let y2 = ((y + 32) as u32).min(frame.height());
                (
                    Point(x1 as i32, y1 as i32),
                    image::imageops::crop_imm(&frame, x1, y1, x2 - x1, y2 - y1).to_image(),
                )
            });
            let search_frame = clipped.as_ref().map_or(&frame, |(_, cropped)| cropped);
            let mut best: Option<Hit> = None;
            for template in group {
                if let Some(hit) =
                    template.locate(search_frame, confidence, || self.surface.guard())?
                    && best.is_none_or(|old| hit.score > old.score)
                {
                    best = Some(hit);
                    if hit.score >= 1.0 {
                        break;
                    }
                }
            }
            self.surface.guard()?;
            if let Some(hit) = best {
                let (dx, dy) = clipped.map_or((0, 0), |(Point(x, y), _)| (x, y));
                let Point(x, y) = hit.point;
                let absolute = Point(x + dx, y + dy);
                if around.is_none_or(|Point(cx, cy)| {
                    (cx - absolute.0).abs() <= 30 && (cy - absolute.1).abs() <= 22
                }) {
                    return Ok(Some(absolute));
                }
            }
            let remaining = expires.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Ok(None);
            }
            self.wait_guarded(remaining.min(Duration::from_millis(180)))?;
        }
    }

    fn wait_guarded(&self, duration: Duration) -> Result<()> {
        let until = Instant::now() + duration;
        loop {
            self.surface.guard()?;
            let remaining = until.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Ok(());
            }
            thread::sleep(remaining.min(Duration::from_millis(30)));
        }
    }
}

impl<S: Surface> Desktop for Session<S> {
    fn find(&mut self, target: Target, timeout: Duration) -> Result<Point> {
        self.search(
            &self.profile.normal[&target],
            self.confidence,
            timeout,
            None,
        )?
        .ok_or_else(|| {
            format!(
                "cannot find {} at confidence {:.2}; check your calibration",
                target.label(),
                self.confidence
            )
        })
    }
    fn find_ready(
        &mut self,
        target: Target,
        icon: Point,
        timeout: Duration,
    ) -> Result<Option<Point>> {
        self.search(
            &self.profile.ready[&target],
            self.confidence.max(0.91),
            timeout,
            Some(icon),
        )
    }
    fn click(&mut self, local: Point, button: Button) -> Result<()> {
        self.surface.guard()?;
        self.surface.click(local, button)?;
        self.wait_guarded(Duration::from_millis(90))
    }
    fn deploy(&mut self) -> Result<()> {
        self.surface.deploy()
    }
    fn buildings_tab(&mut self) -> Result<()> {
        self.surface.buildings_tab()
    }
    fn wait(&mut self, duration: Duration) -> Result<()> {
        self.wait_guarded(duration)
    }
    fn size(&self) -> Size {
        self.surface.size()
    }
}
