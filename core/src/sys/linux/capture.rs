//! Picking an area of the screen for the screen-capture translation. On X11 it works as on
//! Windows: the screen freezes under a dark veil, the owner drags a rectangle, Esc or a right click
//! cancels. A Wayland desktop lets no program read the screen, so there the desktop's own
//! screenshot tool asks the owner (the Screenshot portal) and hands over the picture.

use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

use super::linux::{portal, session, x11};
use super::neutral::RECT as Rect;

pub struct Shot {
    pub bgra: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// The rectangle on the screen, in physical pixels (zero when the desktop's tool chose it).
    pub rect: super::neutral::RECT,
}

/// Blocks until the owner has chosen or cancelled.
pub fn pick_area() -> Option<Shot> {
    if session::kind() == session::Kind::X11 {
        if let Some(shot) = pick_x11() {
            return shot;
        }
    }
    let path = portal::screenshot().ok()?;
    let shot = decode_png(&path);
    // The portal leaves its picture in the owner's Pictures folder only for its own tool; ours
    // is a temporary copy unless the desktop says otherwise.
    if path.starts_with(std::env::temp_dir()) || path.to_string_lossy().contains("/.cache/") {
        let _ = std::fs::remove_file(&path);
    }
    shot
}

fn decode_png(path: &std::path::Path) -> Option<Shot> {
    let file = std::fs::File::open(path).ok()?;
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let mut buffer = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buffer).ok()?;
    let pixels = &buffer[..info.buffer_size()];
    let mut bgra = Vec::with_capacity((info.width * info.height * 4) as usize);
    match info.color_type {
        png::ColorType::Rgba => pixels.as_chunks::<4>().0.iter().for_each(|p| bgra.extend_from_slice(&[p[2], p[1], p[0], 255])),
        png::ColorType::Rgb => pixels.as_chunks::<3>().0.iter().for_each(|p| bgra.extend_from_slice(&[p[2], p[1], p[0], 255])),
        png::ColorType::GrayscaleAlpha => pixels.as_chunks::<2>().0.iter().for_each(|p| bgra.extend_from_slice(&[p[0], p[0], p[0], 255])),
        png::ColorType::Grayscale => pixels.iter().for_each(|g| bgra.extend_from_slice(&[*g, *g, *g, 255])),
        png::ColorType::Indexed => return None,
    }
    Some(Shot { bgra, width: info.width, height: info.height, rect: Rect::default() })
}

/// The X11 overlay. None: X11 could not do it (try the portal); Some(None): the owner cancelled.
fn pick_x11() -> Option<Option<Shot>> {
    let x = x11::open()?;
    let conn = &x.conn;
    let screen = conn.setup().roots.iter().find(|s| s.root == x.root)?.clone();
    let (width, height) = (screen.width_in_pixels, screen.height_in_pixels);
    let depth = screen.root_depth;
    let bits = conn.setup().pixmap_formats.iter().find(|f| f.depth == depth).map(|f| f.bits_per_pixel)?;
    if bits != 32 {
        return None;
    }
    let image = conn.get_image(ImageFormat::Z_PIXMAP, x.root, 0, 0, width, height, !0).ok()?.reply().ok()?;
    let bright = image.data;
    if bright.len() < width as usize * height as usize * 4 {
        return None;
    }
    // The veil: the frozen screen under 45 % black.
    let dimmed: Vec<u8> = bright.iter().map(|c| (*c as u16 * 55 / 100) as u8).collect();

    let bright_map = conn.generate_id().ok()?;
    let dimmed_map = conn.generate_id().ok()?;
    let gc = conn.generate_id().ok()?;
    let window = conn.generate_id().ok()?;
    conn.create_pixmap(depth, bright_map, x.root, width, height).ok()?;
    conn.create_pixmap(depth, dimmed_map, x.root, width, height).ok()?;
    conn.create_gc(gc, x.root, &CreateGCAux::new().foreground(0x00ff_ffff).graphics_exposures(0).line_width(2)).ok()?;
    upload(conn, bright_map, gc, &bright, width, height, depth);
    upload(conn, dimmed_map, gc, &dimmed, width, height, depth);
    drop(dimmed);

    let cursor = crosshair(conn).unwrap_or(0);
    let events = EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::POINTER_MOTION | EventMask::KEY_PRESS | EventMask::EXPOSURE;
    let aux = CreateWindowAux::new().override_redirect(1).background_pixmap(dimmed_map).event_mask(events).cursor(cursor);
    conn.create_window(depth, window, x.root, 0, 0, width, height, 0, WindowClass::INPUT_OUTPUT, screen.root_visual, &aux).ok()?;
    conn.map_window(window).ok()?;
    conn.flush().ok()?;

    // The window manager may hold the pointer for a moment after a shortcut; try for half a second.
    let mut grabbed = false;
    for _ in 0..50 {
        let pointer = conn
            .grab_pointer(false, window, EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::POINTER_MOTION,
                GrabMode::ASYNC, GrabMode::ASYNC, x11rb::NONE, cursor, x11rb::CURRENT_TIME)
            .ok()
            .and_then(|c| c.reply().ok())
            .is_some_and(|r| r.status == GrabStatus::SUCCESS);
        if pointer {
            let _ = conn.grab_keyboard(false, window, x11rb::CURRENT_TIME, GrabMode::ASYNC, GrabMode::ASYNC).ok().and_then(|c| c.reply().ok());
            grabbed = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    let mut start: Option<(i16, i16)> = None;
    let mut last = Rect::default();
    let mut chosen: Option<Rect> = None;
    let normalized = |a: (i16, i16), b: (i16, i16)| Rect {
        left: a.0.min(b.0) as i32,
        top: a.1.min(b.1) as i32,
        right: a.0.max(b.0) as i32,
        bottom: a.1.max(b.1) as i32,
    };
    // Without the pointer the overlay cannot work: fall through to the cleanup.
    loop {
        if !grabbed {
            break;
        }
        let Ok(event) = conn.wait_for_event() else { break };
        match event {
            Event::ButtonPress(e) if e.detail == 1 => start = Some((e.root_x, e.root_y)),
            Event::ButtonPress(_) => break,
            Event::KeyPress(e) if e.detail == 9 => break,
            Event::MotionNotify(e) => {
                let Some(a) = start else { continue };
                let rect = normalized(a, (e.root_x, e.root_y));
                // Put the veil back where the last frame was, then show the chosen part bright.
                let _ = conn.clear_area(false, window, (last.left - 2) as i16, (last.top - 2) as i16,
                    (last.right - last.left + 4) as u16, (last.bottom - last.top + 4) as u16);
                let (w, h) = ((rect.right - rect.left) as u16, (rect.bottom - rect.top) as u16);
                let _ = conn.copy_area(bright_map, window, gc, rect.left as i16, rect.top as i16, rect.left as i16, rect.top as i16, w, h);
                let _ = conn.poly_rectangle(window, gc, &[Rectangle { x: rect.left as i16, y: rect.top as i16, width: w, height: h }]);
                let _ = conn.flush();
                last = rect;
            }
            Event::ButtonRelease(e) if e.detail == 1 => {
                if let Some(a) = start {
                    let rect = normalized(a, (e.root_x, e.root_y));
                    if rect.right - rect.left > 3 && rect.bottom - rect.top > 3 {
                        chosen = Some(rect);
                    }
                }
                break;
            }
            _ => {}
        }
    }
    let _ = conn.ungrab_pointer(x11rb::CURRENT_TIME);
    let _ = conn.ungrab_keyboard(x11rb::CURRENT_TIME);
    let _ = conn.destroy_window(window);
    let _ = conn.free_pixmap(bright_map);
    let _ = conn.free_pixmap(dimmed_map);
    let _ = conn.free_gc(gc);
    let _ = conn.flush();
    if !grabbed {
        return None;
    }
    let Some(rect) = chosen else { return Some(None) };
    let (w, h) = ((rect.right - rect.left) as u32, (rect.bottom - rect.top) as u32);
    let mut bgra = Vec::with_capacity((w * h * 4) as usize);
    for row in rect.top..rect.bottom {
        let begin = (row as usize * width as usize + rect.left as usize) * 4;
        for pixel in bright[begin..begin + w as usize * 4].as_chunks::<4>().0 {
            bgra.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
        }
    }
    Some(Some(Shot { bgra, width: w, height: h, rect }))
}

/// Sends a picture to a pixmap in bands that fit the server's request size.
fn upload(conn: &impl Connection, pixmap: Pixmap, gc: Gcontext, data: &[u8], width: u16, height: u16, depth: u8) {
    let row = width as usize * 4;
    let rows = ((conn.maximum_request_bytes().saturating_sub(64)) / row).clamp(1, height as usize);
    let mut top = 0usize;
    while top < height as usize {
        let count = rows.min(height as usize - top);
        let band = &data[top * row..(top + count) * row];
        let _ = conn.put_image(ImageFormat::Z_PIXMAP, pixmap, gc, width, count as u16, 0, top as i16, 0, depth, band);
        top += count;
    }
}

/// The crosshair pointer of the X cursor font.
fn crosshair(conn: &impl Connection) -> Option<Cursor> {
    let font = conn.generate_id().ok()?;
    conn.open_font(font, b"cursor").ok()?;
    let cursor = conn.generate_id().ok()?;
    conn.create_glyph_cursor(cursor, font, font, 34, 35, 0, 0, 0, 0xffff, 0xffff, 0xffff).ok()?;
    let _ = conn.close_font(font);
    Some(cursor)
}
