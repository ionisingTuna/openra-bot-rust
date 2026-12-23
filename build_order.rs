#![cfg_attr(not(any(windows, target_os = "linux", test)), allow(dead_code))]

use std::time::Duration;

pub type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Point(pub i32, pub i32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size(pub i32, pub i32);

impl Size {
    pub fn contains(self, Point(x, y): Point) -> bool {
        x >= 0 && y >= 0 && x < self.0 && y < self.1
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    Mcv,
    Yard,
    Power,
    Barracks,
    Refinery,
    Factory,
    Depot,
    Vehicles,
    Tank,
}

impl Target {
    pub const ALL: [Self; 9] = [
        Self::Mcv,
        Self::Yard,
        Self::Power,
        Self::Barracks,
        Self::Refinery,
        Self::Factory,
        Self::Depot,
        Self::Vehicles,
        Self::Tank,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Mcv => "MCV",
            Self::Yard => "deployed construction yard",
            Self::Power => "power plant",
            Self::Barracks => "barracks",
            Self::Refinery => "ore refinery",
            Self::Factory => "war factory",
            Self::Depot => "service depot",
            Self::Vehicles => "vehicle production tab",
            Self::Tank => "light tank",
        }
    }

    pub fn templates(self) -> &'static [&'static str] {
        match self {
            Self::Mcv => &["mcv.png", "mcv_grass.png", "mcv_grass2.png"],
            Self::Yard => &[
                "deployed_mcv_grass_1.png",
                "deployed_mcv_grass_2.png",
                "deployed_mcv_grass_3.png",
                "deployed_mcv_grass_4.png",
            ],
            Self::Power => &[
                "power_plant_menu.png",
                "power_plant_menu2.png",
                "power_plant_menu_3.png",
            ],
            Self::Barracks => &["allied_barracks_menu_1.png", "allied_barracks_menu_2.png"],
            Self::Refinery => &["ore_menu_1.png"],
            Self::Factory => &["war_factory_menu_1.png"],
            Self::Depot => &["service_depot_menu_1.png"],
            Self::Vehicles => &["tank_context_menu.png", "tank_context_menu_2.png"],
            Self::Tank => &["light_tank_menu_1.png", "light_tank_menu_2.png"],
        }
    }
}

pub const BUILDINGS: [(Target, u64); 7] = [
    (Target::Power, 4_000),
    (Target::Barracks, 6_000),
    (Target::Refinery, 17_000),
    (Target::Factory, 24_000),
    (Target::Power, 4_000),
    (Target::Refinery, 17_000),
    (Target::Depot, 14_500),
];
pub const TANK_COUNT: usize = 5;
const PLACEMENT_ORDER: [(i32, i32); 7] =
    [(-1, -1), (-1, 0), (-1, 1), (0, 1), (1, 1), (1, 0), (1, -1)];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
}

pub trait Desktop {
    fn find(&mut self, target: Target, timeout: Duration) -> Result<Point>;
    fn find_ready(
        &mut self,
        target: Target,
        icon: Point,
        timeout: Duration,
    ) -> Result<Option<Point>>;
    fn click(&mut self, point: Point, button: Button) -> Result<()>;
    fn buildings_tab(&mut self) -> Result<()>;
    fn deploy(&mut self) -> Result<()>;
    fn wait(&mut self, duration: Duration) -> Result<()>;
    fn size(&self) -> Size;
}

fn slots(center: Point, spacing: i32, size: Size, sidebar_left: i32) -> Vec<Point> {
    let mut slots = Vec::new();
    for distance in [
        spacing,
        spacing * 4 / 3,
        spacing * 5 / 3,
        spacing * 2 / 3,
        spacing * 2,
        spacing * 7 / 3,
    ] {
        for (dx, dy) in PLACEMENT_ORDER.into_iter().chain([(0, -1)]) {
            let p = Point(center.0 + dx * distance, center.1 + dy * distance);
            if p.0 >= 16
                && p.1 >= 16
                && p.0 < sidebar_left
                && p.0 < size.0 - 16
                && p.1 < size.1 - 16
                && !slots.contains(&p)
            {
                slots.push(p);
            }
        }
    }
    slots
}

fn placements(
    desktop: &impl Desktop,
    yard: Point,
    spacing: i32,
    icon: Point,
) -> Result<Vec<Point>> {
    let points = slots(yard, spacing, desktop.size(), icon.0 - 90);
    if points.len() < BUILDINGS.len() {
        return Err(
            "not enough space in the visible playfield; centre the camera and restart".into(),
        );
    }
    Ok(points)
}

pub fn run(desktop: &mut impl Desktop, spacing: i32, delay_scale: f64, legacy: bool) -> Result<()> {
    let normal = Duration::from_secs(4);
    let mcv = desktop.find(Target::Mcv, normal)?;
    if !desktop
        .size()
        .contains(Point(mcv.0 - spacing, mcv.1 - spacing))
        || !desktop
            .size()
            .contains(Point(mcv.0 + spacing, mcv.1 + spacing))
    {
        return Err(
            "the MCV is too close to the window edge; centre the camera and restart".into(),
        );
    }
    desktop.click(mcv, Button::Left)?;
    desktop.deploy()?;
    let yard = desktop.find(Target::Yard, Duration::from_secs(10))?;
    desktop.buildings_tab()?;
    desktop.wait(Duration::from_millis(350))?;
    let power = desktop.find(Target::Power, normal)?;
    let locations = placements(desktop, yard, spacing, power)?;
    let mut used = Vec::new();

    for ((building, delay_ms), step) in BUILDINGS.into_iter().zip(1..) {
        println!("{step}/8  Build {}", building.label());
        if !legacy {
            desktop.buildings_tab()?;
            desktop.wait(Duration::from_millis(250))?;
        }
        let icon = desktop.find(building, normal)?;
        desktop.click(icon, Button::Left)?;
        let ready = if legacy {
            desktop.wait(Duration::from_millis(delay_ms).mul_f64(delay_scale))?;
            desktop.find(building, normal)?
        } else {
            let timeout = Duration::from_millis(delay_ms).mul_f64(3.0 * delay_scale)
                + Duration::from_secs(10);
            desktop
                .find_ready(building, icon, timeout)?
                .ok_or_else(|| {
                    format!(
                        "{} was never marked ready; no placement attempted",
                        building.label()
                    )
                })?
        };
        desktop.click(ready, Button::Left)?;
        desktop.wait(Duration::from_millis(250))?;
        let mut placed = false;
        let candidates = locations
            .iter()
            .copied()
            .filter(|p| !used.contains(p))
            .collect::<Vec<_>>();
        for (attempt, position) in candidates
            .into_iter()
            .take(if legacy { 1 } else { 35 })
            .enumerate()
        {
            if attempt > 0 {
                println!(
                    "  Trying another building spot at {}, {}",
                    position.0, position.1
                );
            }
            desktop.click(position, Button::Left)?;
            desktop.wait(Duration::from_millis(500))?;
            if legacy {
                used.push(position);
                placed = true;
                break;
            }
            desktop.buildings_tab()?;
            desktop.wait(Duration::from_millis(200))?;
            if desktop
                .find_ready(building, icon, Duration::from_millis(850))?
                .is_none()
            {
                let normal_icon = desktop.find(building, Duration::from_secs(2))?;
                if (normal_icon.0 - icon.0).abs() > 25 || (normal_icon.1 - icon.1).abs() > 22 {
                    return Err(format!(
                        "{} moved in the sidebar; cannot confirm placement",
                        building.label()
                    ));
                }
                used.push(position);
                placed = true;
                break;
            }
        }
        if !placed {
            return Err(format!(
                "{} stayed ready after trying the available building spots; check terrain and adjust --spacing",
                building.label()
            ));
        }
    }

    let vehicles = desktop.find(Target::Vehicles, normal)?;
    desktop.click(vehicles, Button::Left)?;
    let tank = desktop.find(Target::Tank, normal)?;
    println!("8/8  Queue {TANK_COUNT} light tanks");
    for _ in 0..TANK_COUNT {
        desktop.click(tank, Button::Left)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Debug, PartialEq, Eq)]
    enum Action {
        Find(Target),
        Ready(Target),
        Click(Point, Button),
        Buildings,
        Deploy,
        Wait(Duration),
    }

    #[derive(Default)]
    struct Fake {
        actions: Vec<Action>,
        missing: Option<Target>,
        cancel_on_wait: bool,
        mcv_near_edge: bool,
        ready: std::collections::VecDeque<bool>,
    }

    const CENTER: Point = Point(600, 400);
    const ICON: Point = Point(1_100, 200);

    impl Desktop for Fake {
        fn find(&mut self, target: Target, _: Duration) -> Result<Point> {
            self.actions.push(Action::Find(target));
            if self.missing == Some(target) {
                return Err(target.label().into());
            }
            Ok(match target {
                Target::Mcv if self.mcv_near_edge => Point(10, 10),
                Target::Mcv | Target::Yard => CENTER,
                _ => ICON,
            })
        }
        fn find_ready(&mut self, target: Target, _: Point, _: Duration) -> Result<Option<Point>> {
            self.actions.push(Action::Ready(target));
            Ok(self.ready.pop_front().filter(|&ready| ready).map(|_| ICON))
        }
        fn click(&mut self, point: Point, button: Button) -> Result<()> {
            self.actions.push(Action::Click(point, button));
            Ok(())
        }
        fn deploy(&mut self) -> Result<()> {
            self.actions.push(Action::Deploy);
            Ok(())
        }
        fn buildings_tab(&mut self) -> Result<()> {
            self.actions.push(Action::Buildings);
            Ok(())
        }
        fn wait(&mut self, duration: Duration) -> Result<()> {
            self.actions.push(Action::Wait(duration));
            if self.cancel_on_wait {
                Err("cancelled".into())
            } else {
                Ok(())
            }
        }
        fn size(&self) -> Size {
            Size(1_200, 800)
        }
    }

    #[test]
    fn original_opening_order_and_five_tanks() {
        let mut d = Fake::default();
        run(&mut d, 75, 1.0, true).unwrap();
        let finds: Vec<_> = d
            .actions
            .iter()
            .filter_map(|action| match action {
                Action::Find(target) => Some(*target),
                _ => None,
            })
            .collect();
        assert_eq!(
            finds,
            [
                Target::Mcv,
                Target::Yard,
                Target::Power,
                Target::Power,
                Target::Power,
                Target::Barracks,
                Target::Barracks,
                Target::Refinery,
                Target::Refinery,
                Target::Factory,
                Target::Factory,
                Target::Power,
                Target::Power,
                Target::Refinery,
                Target::Refinery,
                Target::Depot,
                Target::Depot,
                Target::Vehicles,
                Target::Tank
            ]
        );
        let tail = d
            .actions
            .iter()
            .rev()
            .take_while(|&a| *a == Action::Click(ICON, Button::Left))
            .count();
        assert_eq!(tail, 5);
        let positions: Vec<_> = d
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::Click(p, Button::Left) if *p != ICON && *p != CENTER => Some(*p),
                _ => None,
            })
            .collect();
        assert_eq!(positions, slots(CENTER, 75, d.size(), ICON.0 - 90)[..7]);
        assert_eq!(positions[0], Point(525, 325));
        assert_eq!(positions[6], Point(675, 325));
    }

    #[test]
    fn strict_mode_never_places_before_ready() {
        let mut d = Fake::default();
        assert!(
            run(&mut d, 75, 1.0, false)
                .unwrap_err()
                .contains("no placement attempted")
        );
        assert_eq!(d.actions.last(), Some(&Action::Ready(Target::Power)));
        let clicks: Vec<_> = d
            .actions
            .iter()
            .filter(|a| matches!(a, Action::Click(_, _)))
            .collect();
        assert_eq!(
            clicks,
            [
                &Action::Click(CENTER, Button::Left),
                &Action::Click(ICON, Button::Left)
            ]
        );
    }

    #[test]
    fn retries_rejected_grid_position_and_finishes_plan() {
        let mut ready = std::collections::VecDeque::from([true, true, false]);
        for _ in 1..BUILDINGS.len() {
            ready.extend([true, false]);
        }
        let mut d = Fake {
            ready,
            ..Default::default()
        };
        run(&mut d, 75, 1.0, false).unwrap();
        assert!(d.ready.is_empty());
        let actual: Vec<_> = d
            .actions
            .iter()
            .filter_map(|a| match a {
                Action::Click(p, Button::Left) if *p != ICON && *p != CENTER => Some(*p),
                _ => None,
            })
            .collect();
        assert_eq!(
            &actual[..3],
            &[Point(525, 325), Point(525, 400), Point(525, 325)]
        );
        assert_eq!(actual.len(), 8);
        assert!(d.actions.contains(&Action::Find(Target::Tank)));
    }

    #[test]
    fn no_click_without_mcv_or_room_to_build() {
        for mut desktop in [
            Fake {
                missing: Some(Target::Mcv),
                ..Fake::default()
            },
            Fake {
                mcv_near_edge: true,
                ..Fake::default()
            },
        ] {
            assert!(run(&mut desktop, 75, 1.0, true).is_err());
            assert_eq!(desktop.actions, [Action::Find(Target::Mcv)]);
        }
    }

    #[test]
    fn no_building_if_deploy_is_unconfirmed() {
        let mut d = Fake {
            missing: Some(Target::Yard),
            ..Fake::default()
        };
        assert!(run(&mut d, 75, 1.0, true).is_err());
        assert_eq!(d.actions.last(), Some(&Action::Find(Target::Yard)));
        assert_eq!(d.actions.len(), 4);
    }

    #[test]
    fn stops_on_missing_icon_or_cancelled_wait() {
        let mut d = Fake {
            missing: Some(Target::Factory),
            ..Fake::default()
        };
        assert_eq!(run(&mut d, 75, 1.0, true), Err("war factory".into()));
        assert_eq!(d.actions.last(), Some(&Action::Find(Target::Factory)));
        let mut d = Fake {
            cancel_on_wait: true,
            ..Fake::default()
        };
        assert_eq!(run(&mut d, 75, 1.0, true), Err("cancelled".into()));
        assert_eq!(
            d.actions.last(),
            Some(&Action::Wait(Duration::from_millis(350)))
        );
    }
}
