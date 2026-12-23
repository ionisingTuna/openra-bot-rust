use crate::{
    build_order::{Button, Point, Result, Size},
    session::Surface,
};
use image::GrayImage;
use std::{thread, time::Duration};
use x11rb::{
    CURRENT_TIME,
    connection::Connection,
    protocol::{
        xproto::{Atom, AtomEnum, ConnectionExt, ImageFormat, ImageOrder, MapState, Window},
        xtest::ConnectionExt as _,
    },
    rust_connection::RustConnection,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Bounds {
    origin: Point,
    size: Size,
}

struct Game {
    x: RustConnection,
    root: Window,
    window: Window,
    bounds: Bounds,
    escape: u8,
    building: u8,
    deploy: u8,
    bpp: u8,
    pad: u8,
    order: ImageOrder,
    masks: [u32; 3],
}

fn err(e: impl std::fmt::Display) -> String {
    format!("X11: {e}")
}

fn keycode(x: &RustConnection, symbol: u32) -> Result<u8> {
    let first = x.setup().min_keycode;
    let count = x.setup().max_keycode - first + 1;
    let map = x
        .get_keyboard_mapping(first, count)
        .map_err(err)?
        .reply()
        .map_err(err)?;
    let width = usize::from(map.keysyms_per_keycode);
    if width == 0 {
        return Err("X11 keyboard mapping is empty".into());
    }
    map.keysyms
        .chunks_exact(width)
        .position(|key| key.contains(&symbol))
        .map(|index| first + index as u8)
        .ok_or_else(|| format!("X11 key not mapped: {symbol:#x}"))
}

fn down(keymap: &[u8; 32], key: u8) -> bool {
    keymap[usize::from(key / 8)] & (1 << (key % 8)) != 0
}

fn keys(x: &RustConnection) -> Result<[u8; 32]> {
    Ok(x.query_keymap().map_err(err)?.reply().map_err(err)?.keys)
}

fn focus(x: &RustConnection) -> Result<Window> {
    Ok(x.get_input_focus()
        .map_err(err)?
        .reply()
        .map_err(err)?
        .focus)
}

fn title(x: &RustConnection, window: Window, utf8_name: Atom) -> Result<String> {
    if window <= 1 {
        return Ok(String::new());
    }
    for atom in [utf8_name, AtomEnum::WM_NAME.into()] {
        let p = x
            .get_property(false, window, atom, AtomEnum::ANY, 0, 64)
            .map_err(err)?
            .reply()
            .map_err(err)?;
        if !p.value.is_empty() {
            return Ok(String::from_utf8_lossy(&p.value).into_owned());
        }
    }
    Ok(String::new())
}

fn bounds(x: &RustConnection, root: Window, window: Window) -> Result<Bounds> {
    let attr = x
        .get_window_attributes(window)
        .map_err(err)?
        .reply()
        .map_err(err)?;
    if attr.map_state != MapState::VIEWABLE {
        return Err("OpenRA is not visible".into());
    }
    let g = x.get_geometry(window).map_err(err)?.reply().map_err(err)?;
    let origin = x
        .translate_coordinates(window, root, 0, 0)
        .map_err(err)?
        .reply()
        .map_err(err)?;
    let root = x.get_geometry(root).map_err(err)?.reply().map_err(err)?;
    let (ox, oy, w, h) = (
        i32::from(origin.dst_x),
        i32::from(origin.dst_y),
        i32::from(g.width),
        i32::from(g.height),
    );
    if !origin.same_screen
        || ox < 0
        || oy < 0
        || ox + w > i32::from(root.width)
        || oy + h > i32::from(root.height)
        || !(320..=8192).contains(&w)
        || !(240..=8192).contains(&h)
        || i64::from(w) * i64::from(h) > 16_777_216
    {
        return Err(
            "OpenRA must fit entirely on one X11 desktop (320x240 minimum, 16 MP maximum)".into(),
        );
    }
    Ok(Bounds {
        origin: Point(ox, oy),
        size: Size(w, h),
    })
}

fn is_descendant(
    x: &RustConnection,
    mut child: Window,
    ancestor: Window,
    root: Window,
) -> Result<bool> {
    for _ in 0..20 {
        if child == ancestor {
            return Ok(true);
        }
        if child <= 1 || child == root {
            return Ok(false);
        }
        child = x
            .query_tree(child)
            .map_err(err)?
            .reply()
            .map_err(err)?
            .parent;
    }
    Ok(false)
}

fn channel(pixel: u32, mask: u32) -> u32 {
    let shift = mask.trailing_zeros();
    ((pixel & mask) >> shift) * 255 / (mask >> shift)
}

impl Game {
    fn event(&self, kind: u8, detail: u8, x: i16, y: i16) -> Result<()> {
        self.x
            .xtest_fake_input(kind, detail, CURRENT_TIME, self.root, x, y, 0)
            .map_err(err)?
            .check()
            .map_err(err)
    }
}

impl Surface for Game {
    fn guard(&self) -> Result<()> {
        if down(&keys(&self.x)?, self.escape) {
            return Err("stopped by Escape".into());
        }
        if focus(&self.x)? != self.window {
            return Err("OpenRA lost focus; stopped".into());
        }
        if bounds(&self.x, self.root, self.window)? != self.bounds {
            return Err("OpenRA moved or resized; stopped".into());
        }
        Ok(())
    }

    fn capture(&self) -> Result<GrayImage> {
        let Bounds {
            origin: Point(x, y),
            size: Size(w, h),
        } = self.bounds;
        let screen = self
            .x
            .get_image(
                ImageFormat::Z_PIXMAP,
                self.root,
                x as i16,
                y as i16,
                w as u16,
                h as u16,
                u32::MAX,
            )
            .map_err(err)?
            .reply()
            .map_err(err)?;
        let row_len = (w as usize * usize::from(self.bpp)).div_ceil(usize::from(self.pad))
            * usize::from(self.pad)
            / 8;
        let bytes = usize::from(self.bpp / 8);
        if screen.data.len() < row_len * h as usize {
            return Err("X11 pixel buffer is incomplete".into());
        }
        let mut gray = Vec::with_capacity(w as usize * h as usize);
        for row in screen.data.chunks_exact(row_len).take(h as usize) {
            for sample in row.chunks_exact(bytes).take(w as usize) {
                let pixel = if self.order == ImageOrder::LSB_FIRST {
                    sample
                        .iter()
                        .enumerate()
                        .fold(0_u32, |n, (i, b)| n | (u32::from(*b) << (i * 8)))
                } else {
                    sample.iter().fold(0_u32, |n, b| (n << 8) | u32::from(*b))
                };
                let [r, g, b] = self.masks.map(|mask| channel(pixel, mask));
                gray.push(((77 * r + 150 * g + 29 * b + 128) >> 8) as u8);
            }
        }
        GrayImage::from_raw(w as u32, h as u32, gray).ok_or_else(|| "invalid X11 capture".into())
    }

    fn click(&self, point: Point, button: Button) -> Result<()> {
        if !self.bounds.size.contains(point) {
            return Err("refusing click outside the game window".into());
        }
        let Point(x, y) = self.bounds.origin;
        self.event(
            x11rb::protocol::xproto::MOTION_NOTIFY_EVENT,
            0,
            (x + point.0) as i16,
            (y + point.1) as i16,
        )?;
        let ptr = self
            .x
            .query_pointer(self.window)
            .map_err(err)?
            .reply()
            .map_err(err)?;
        let over = self
            .x
            .query_pointer(self.root)
            .map_err(err)?
            .reply()
            .map_err(err)?
            .child;
        if !ptr.same_screen || !is_descendant(&self.x, self.window, over, self.root)? {
            return Err("OpenRA is covered by a different window; stopped".into());
        }
        self.guard()?;
        let detail = match button {
            Button::Left => 1,
        };
        self.event(x11rb::protocol::xproto::BUTTON_PRESS_EVENT, detail, 0, 0)?;
        self.event(x11rb::protocol::xproto::BUTTON_RELEASE_EVENT, detail, 0, 0)
    }

    fn buildings_tab(&self) -> Result<()> {
        self.guard()?;
        self.event(
            x11rb::protocol::xproto::KEY_PRESS_EVENT,
            self.building,
            0,
            0,
        )?;
        self.event(
            x11rb::protocol::xproto::KEY_RELEASE_EVENT,
            self.building,
            0,
            0,
        )
    }
    fn deploy(&self) -> Result<()> {
        self.guard()?;
        self.event(x11rb::protocol::xproto::KEY_PRESS_EVENT, self.deploy, 0, 0)?;
        self.event(
            x11rb::protocol::xproto::KEY_RELEASE_EVENT,
            self.deploy,
            0,
            0,
        )
    }

    fn size(&self) -> Size {
        self.bounds.size
    }
}

pub fn connect(expected: Option<&str>) -> Result<impl Surface + use<>> {
    let (x, screen) = x11rb::connect(None)
        .map_err(|e| format!("X11 display unavailable ({e}); use an Xorg session"))?;
    let setup = x.setup();
    let root = &setup.roots[screen];
    let visual = root
        .allowed_depths
        .iter()
        .flat_map(|d| &d.visuals)
        .find(|v| v.visual_id == root.root_visual)
        .ok_or("X11 root visual not found")?;
    let format = setup
        .pixmap_formats
        .iter()
        .find(|p| p.depth == root.root_depth)
        .ok_or("X11 pixel format not found")?;
    let masks = [visual.red_mask, visual.green_mask, visual.blue_mask];
    if masks.contains(&0) || !matches!(format.bits_per_pixel, 24 | 32) || format.scanline_pad == 0 {
        return Err("unsupported X11 format; use a standard 24-bit TrueColor desktop".into());
    }
    x.xtest_get_version(2, 2)
        .map_err(err)?
        .reply()
        .map_err(err)?;
    let t = keycode(&x, 0xffc5)?;
    let building = keycode(&x, u32::from(b'e'))?;
    let deploy = keycode(&x, u32::from(b'f'))?;
    let escape = keycode(&x, 0xff1b)?;
    let utf8_name = x
        .intern_atom(false, b"_NET_WM_NAME")
        .map_err(err)?
        .reply()
        .map_err(err)?
        .atom;
    println!("Focus the offline OpenRA game and press and release F8. Esc cancels.");
    let mut before = down(&keys(&x)?, t);
    let window = loop {
        let k = keys(&x)?;
        if down(&k, escape) {
            return Err("stopped by Escape".into());
        }
        let active = down(&k, t);
        if active && !before {
            let window = focus(&x)?;
            let title = title(&x, window, utf8_name)?;
            if expected.map_or_else(
                || {
                    matches!(
                        title.as_str(),
                        "OpenRA - Red Alert" | "Red Alert" | "OpenRA"
                    )
                },
                |v| v == title,
            ) {
                break window;
            }
            eprintln!("F8 ignored: activate the OpenRA Red Alert window and try again");
        }
        before = active;
        thread::sleep(Duration::from_millis(25));
    };
    let session = Game {
        bounds: bounds(&x, root.root, window)?,
        root: root.root,
        window,
        escape,
        building,
        deploy,
        bpp: format.bits_per_pixel,
        pad: format.scanline_pad,
        order: setup.image_byte_order,
        masks,
        x,
    };
    while down(&keys(&session.x)?, t) {
        session.guard()?;
        thread::sleep(Duration::from_millis(25));
    }
    session.guard()?;
    Ok(session)
}
