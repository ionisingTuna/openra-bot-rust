mod build_order;
#[cfg(target_os = "linux")]
mod linux;
mod session;
mod vision;
#[cfg(target_os = "linux")]
use linux as platform;
#[cfg(windows)]
use windows as platform;
#[cfg(windows)]
mod windows;

use build_order::{BUILDINGS, Result, TANK_COUNT, Target};
use std::{
    env,
    path::{Path, PathBuf},
    process::ExitCode,
};

const DEFAULT_CONFIDENCE: f64 = 0.85;
const HELP: &str = "openra-bot

  openra-bot plan
  openra-bot profile <folder> [--legacy-timing]
  openra-bot capture <screenshot.png> [--window-title TITLE]
  openra-bot preflight <screenshot.png> [--templates reference-profile] [--confidence 0.85]
  openra-bot crop <screenshot.png> <template.png> <x> <y> <w> <h>
  openra-bot match <screenshot.png> <template.png> [--confidence 0.85]
  openra-bot run --offline-skirmish [--templates reference-profile] [--spacing 72]
      [--delay-scale 1.0] [--confidence 0.85] [--window-title TITLE] [--legacy-timing]

Live controls: Windows and Linux/Xorg. Use only in offline Allied Red Alert skirmishes.
Press and release F8 with OpenRA focused to start; press Esc to stop.";

#[derive(Debug)]
struct Settings {
    templates: PathBuf,
    spacing: i32,
    delay_scale: f64,
    confidence: f64,
    title: Option<String>,
    legacy: bool,
}

fn number<T>(name: &str, input: &str, lower: T, upper: T) -> Result<T>
where
    T: std::str::FromStr + PartialOrd + std::fmt::Display,
{
    let v: T = input
        .parse()
        .map_err(|_| format!("{name} must be a number"))?;
    if !(lower..=upper).contains(&v) {
        return Err(format!("{name} is out of range"));
    }
    Ok(v)
}

fn settings(args: &[String]) -> Result<Settings> {
    let mut s = Settings {
        templates: "reference-profile".into(),
        spacing: 72,
        delay_scale: 1.0,
        confidence: DEFAULT_CONFIDENCE,
        title: None,
        legacy: false,
    };
    let mut consent = false;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if arg == "--offline-skirmish" {
            consent = true;
            continue;
        }
        if arg == "--legacy-timing" {
            s.legacy = true;
            continue;
        }
        let value = args
            .next()
            .filter(|v| !v.starts_with("--"))
            .ok_or_else(|| format!("{arg} needs a value"))?;
        match arg.as_str() {
            "--templates" => s.templates = value.into(),
            "--spacing" => s.spacing = number(arg, value, 20, 1_000)?,
            "--delay-scale" => s.delay_scale = number(arg, value, 0.5, 10.0)?,
            "--confidence" => s.confidence = number(arg, value, 0.70, 1.0)?,
            "--window-title" if !value.trim().is_empty() => s.title = Some(value.clone()),
            _ => return Err(format!("invalid option: {arg}")),
        }
    }
    if !consent {
        return Err("run requires --offline-skirmish".into());
    }
    Ok(s)
}

fn settings_for_preflight(args: &[String]) -> Result<Settings> {
    let mut options = vec!["--offline-skirmish".to_string()];
    for pair in args.chunks(2) {
        if !matches!(pair, [name, _] if name == "--templates" || name == "--confidence") {
            return Err("preflight only accepts --templates and --confidence".into());
        }
        options.extend_from_slice(pair);
    }
    settings(&options)
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    match entry(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("openra-bot: {e}");
            ExitCode::FAILURE
        }
    }
}

fn entry(args: &[String]) -> Result<()> {
    match args.first().map(String::as_str) {
        None | Some("--help" | "-h" | "help") => println!("{HELP}"),
        Some("--version") if args.len() == 1 => {
            println!("openra-bot {}", env!("CARGO_PKG_VERSION"))
        }
        Some("plan") if args.len() == 1 => {
            println!("1. Deploy the Allied MCV and find the construction yard.");
            for (i, (target, delay)) in BUILDINGS.into_iter().enumerate() {
                println!(
                    "{}. Build and place {} ({} s baseline wait).",
                    i + 2,
                    target.label(),
                    delay as f64 / 1_000.0
                );
            }
            println!(
                "9. Open {} and queue {TANK_COUNT} light tanks.",
                Target::Vehicles.label()
            );
        }
        Some("match") => {
            let (shot, pattern, confidence) = match &args[1..] {
                [shot, pattern] => (shot, pattern, DEFAULT_CONFIDENCE),
                [shot, pattern, flag, n] if flag == "--confidence" => {
                    (shot, pattern, number(flag, n, 0.70, 1.0)?)
                }
                _ => return Err(
                    "usage: openra-bot match <screenshot.png> <template.png> [--confidence 0.85]"
                        .into(),
                ),
            };
            let screen = vision::read_png(Path::new(shot))?;
            let template = vision::Template::new(vision::read_png(Path::new(pattern))?)?;
            let hit = template
                .locate(&screen, confidence, || Ok(()))?
                .ok_or_else(|| format!("no template match at confidence {confidence:.2}"))?;
            println!(
                "Match at ({}, {}), score {:.3}",
                hit.point.0, hit.point.1, hit.score
            );
        }
        Some("profile") => {
            let (path, legacy) = match &args[1..] {
                [path] => (path, false),
                [path, legacy] if legacy == "--legacy-timing" => (path, true),
                _ => return Err("usage: openra-bot profile <folder> [--legacy-timing]".into()),
            };
            let _ = session::Profile::load(Path::new(path), legacy)?;
            println!(
                "Template profile is complete ({})",
                if legacy {
                    "legacy timing"
                } else {
                    "ready-confirmed placement"
                }
            );
        }
        Some("preflight") => {
            let (shot, options) = args[1..]
                .split_first()
                .ok_or("preflight requires a screenshot of the undeployed MCV")?;
            let config = settings_for_preflight(options)?;
            let profile = session::Profile::load(&config.templates, false)?;
            let frame = vision::read_png(Path::new(shot))?;
            let hit = profile.check_start(&frame, config.confidence)?;
            println!(
                "MCV match at ({}, {}), score {:.3}. Profile complete; no inputs sent.",
                hit.point.0, hit.point.1, hit.score
            );
        }
        Some("capture") => {
            let (path, title) = match &args[1..] {
                [path] => (path, None),
                [path, flag, title] if flag == "--window-title" && !title.is_empty() => {
                    (path, Some(title.as_str()))
                }
                _ => {
                    return Err(
                        "usage: openra-bot capture <screenshot.png> [--window-title TITLE]".into(),
                    );
                }
            };
            #[cfg(any(windows, target_os = "linux"))]
            {
                use session::Surface;
                let surface = platform::connect(title)?;
                let shot = surface.capture()?;
                surface.guard()?;
                session::save_new(&shot, Path::new(path))?;
                println!(
                    "Saved {}x{} game client to {path}",
                    shot.width(),
                    shot.height()
                );
            }
            #[cfg(not(any(windows, target_os = "linux")))]
            {
                let _ = (path, title);
                return Err("capture requires Windows or Linux/Xorg".into());
            }
        }
        Some("crop") => {
            let [shot, output, x, y, w, h] = &args[1..] else {
                return Err(
                    "usage: openra-bot crop <screenshot.png> <template.png> <x> <y> <w> <h>".into(),
                );
            };
            let shot = vision::read_png(Path::new(shot))?;
            let x = number("x", x, 0, shot.width().saturating_sub(1))?;
            let y = number("y", y, 0, shot.height().saturating_sub(1))?;
            let w = number("width", w, 2, (shot.width() - x).min(512))?;
            let h = number("height", h, 2, (shot.height() - y).min(512))?;
            let crop = image::imageops::crop_imm(&shot, x, y, w, h).to_image();
            vision::Template::new(crop.clone())?;
            session::save_new(&crop, Path::new(output))?;
            println!("Saved {w}x{h} template to {output}");
        }
        Some("run") => {
            let config = settings(&args[1..])?;
            let profile = session::Profile::load(&config.templates, config.legacy)?;
            #[cfg(any(windows, target_os = "linux"))]
            {
                let surface = platform::connect(config.title.as_deref())?;
                session::run(surface, config, profile)?;
            }
            #[cfg(not(any(windows, target_os = "linux")))]
            {
                drop((config, profile));
                return Err("live input requires Windows or Linux/Xorg; use plan, profile, match, or crop here".into());
            }
        }
        _ => return Err("unknown command; see --help".into()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(args: &[&str]) -> Vec<String> {
        args.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn live_run_requires_offline_acknowledgement() {
        assert!(settings(&[]).is_err());
        let cfg = settings(&arguments(&[
            "--offline-skirmish",
            "--delay-scale",
            "2",
            "--spacing",
            "90",
        ]))
        .unwrap();
        assert_eq!(cfg.delay_scale, 2.0);
        assert_eq!(cfg.spacing, 90);
    }

    #[test]
    fn preflight_excludes_live_options() {
        assert!(settings_for_preflight(&arguments(&["--confidence", "0.9"])).is_ok());
        assert!(settings_for_preflight(&arguments(&["--confidence"])).is_err());
        assert!(settings_for_preflight(&arguments(&["--delay-scale", "2"])).is_err());
        assert!(settings_for_preflight(&arguments(&["--offline-skirmish"])).is_err());
    }

    #[test]
    fn rejects_unbounded_or_non_numeric_settings() {
        for (flag, val) in [
            ("--confidence", "NaN"),
            ("--spacing", "0"),
            ("--delay-scale", "inf"),
            ("--delay-scale", "0.4"),
            ("--unknown", "1"),
        ] {
            assert!(settings(&arguments(&["--offline-skirmish", flag, val])).is_err());
        }
    }
}
