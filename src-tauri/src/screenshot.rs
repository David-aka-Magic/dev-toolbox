//! Ctrl+Alt+S: a picture of the tool on screen, saved into the Vault.
//!
//! The page says which part of the window the tool fills; that part is copied straight
//! from the screen, so the terminal and charts come out exactly as they look (a page can't
//! draw those into a picture of itself), and saved as a PNG in the vault's attachments.

use tauri::WebviewWindow;

/// Turns rows of blue, green, red, unused bytes, as Windows hands them over, into a PNG.
fn encode_png(width: u32, height: u32, bgra: &[u8]) -> Result<Vec<u8>, String> {
    let mut rgb = Vec::with_capacity((width * height * 3) as usize);
    for pixel in bgra.chunks_exact(4) {
        rgb.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
    }
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Default);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(&rgb).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

/// Copies a rectangle of the screen, in physical pixels, as blue-green-red-unused rows from the top.
#[cfg(windows)]
fn capture(x: i32, y: i32, width: i32, height: i32) -> Result<Vec<u8>, String> {
    use windows::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SelectObject,
        BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS, SRCCOPY,
    };
    unsafe {
        let screen = GetDC(None);
        if screen.is_invalid() {
            return Err("Couldn't read the screen.".into());
        }
        let memory = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, width, height);
        let previous = SelectObject(memory, bitmap.into());
        let copied = BitBlt(memory, 0, 0, width, height, Some(screen), x, y, SRCCOPY | CAPTUREBLT);

        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // Negative, so the rows come top first.
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        let rows = GetDIBits(memory, bitmap, 0, height as u32, Some(pixels.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);

        SelectObject(memory, previous);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);

        copied.map_err(|e| format!("Couldn't copy the screen: {e}"))?;
        if rows != height {
            return Err("Couldn't read the picture back.".into());
        }
        Ok(pixels)
    }
}

#[cfg(not(windows))]
fn capture(_x: i32, _y: i32, _width: i32, _height: i32) -> Result<Vec<u8>, String> {
    Err("Screenshots only work on Windows for now.".into())
}

/// Takes a picture of part of the window, given in page pixels from the top left of the
/// page, and saves it in the vault as `name`. Returns where it went, inside the vault.
#[tauri::command]
pub async fn vault_screenshot(window: WebviewWindow, root: String, name: String, x: f64, y: f64, width: f64, height: f64) -> Result<String, String> {
    let scale = window.scale_factor().map_err(|e| e.to_string())?;
    let origin = window.inner_position().map_err(|e| e.to_string())?;
    let (left, top) = (origin.x + (x * scale).round() as i32, origin.y + (y * scale).round() as i32);
    let (w, h) = ((width * scale).round() as i32, (height * scale).round() as i32);
    if w <= 0 || h <= 0 {
        return Err("There's nothing on screen to take a picture of.".into());
    }
    tokio::task::spawn_blocking(move || {
        let pixels = capture(left, top, w, h)?;
        let png = encode_png(w as u32, h as u32, &pixels)?;
        crate::vault::save_attachment(&root, &name, &png)
    })
    .await
    .map_err(|e| format!("Task join error: {e}"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_come_out_in_the_right_order() {
        // One blue pixel and one red, as Windows lays them out.
        let png = encode_png(2, 1, &[255, 0, 0, 0, 0, 0, 255, 0]).unwrap();
        let decoder = png::Decoder::new(std::io::Cursor::new(png));
        let mut reader = decoder.read_info().unwrap();
        let mut buffer = vec![0; reader.output_buffer_size()];
        let frame = reader.next_frame(&mut buffer).unwrap();
        assert_eq!((frame.width, frame.height), (2, 1));
        assert_eq!(&buffer[..6], &[0, 0, 255, 255, 0, 0]);
    }

    #[cfg(windows)]
    #[test]
    fn a_bit_of_the_screen_can_be_copied() {
        let pixels = capture(0, 0, 8, 4).unwrap();
        assert_eq!(pixels.len(), 8 * 4 * 4);
    }
}
