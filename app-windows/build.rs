use std::env;
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;

fn main() {
    slint_build::compile("ui/app.slint").expect("Failed to compile Slint UI");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
        let ico_path = out_dir.join("musicflow.ico");
        generate_cyber_glass_ico(&ico_path).expect("Failed to generate application icon");

        let mut res = winres::WindowsResource::new();
        res.set_icon(ico_path.to_str().unwrap());
        res.set("ProductName", "MusicFlow");
        res.set("FileDescription", "MusicFlow - Navidrome Spatial Studio");
        res.set("CompanyName", "MusicFlow Audio");
        res.set("LegalCopyright", "Copyright (c) 2026 MusicFlow");
        res.set("OriginalFilename", "navidrome-windows.exe");
        res.compile().expect("Failed to compile Windows resources");
    }
}

/// Generates a crisp 64x64 32-bit BGRA `.ico` featuring the Cyber-Glass violet gradient circle
/// and glowing cyan-violet equalizer bars.
fn generate_cyber_glass_ico(path: &PathBuf) -> std::io::Result<()> {
    let w: u32 = 64;
    let h: u32 = 64;
    let mut pixels = vec![0u8; (w * h * 4) as usize]; // Bottom-up BGRA for BMP-in-ICO

    let bar_heights: [f32; 4] = [14.0, 26.0, 18.0, 22.0];
    let bar_x_centers: [f32; 4] = [21.0, 28.5, 35.5, 43.0];

    for y_bmp in 0..h {
        let y = (h - 1 - y_bmp) as f32;
        for x_u in 0..w {
            let x = x_u as f32;
            let dx = x - 31.5;
            let dy = y - 31.5;
            let dist = (dx * dx + dy * dy).sqrt();

            let idx = ((y_bmp * w + x_u) * 4) as usize;
            if dist <= 30.0 {
                // Smooth anti-aliased outer edge
                let alpha = ((30.5 - dist).clamp(0.0, 1.0) * 255.0) as u8;
                // Dark Cyber-Glass core with violet radial glow
                let t = (dist / 30.0).clamp(0.0, 1.0);
                let mut r = (28.0 * (1.0 - t) + 104.0 * t) as u8;
                let mut g = (20.0 * (1.0 - t) + 12.0 * t) as u8;
                let mut b = (42.0 * (1.0 - t) + 186.0 * t) as u8;

                // Draw 4 equalizer bars in center
                for (bi, &bx) in bar_x_centers.iter().enumerate() {
                    let half_h = bar_heights[bi] * 0.5;
                    if (x - bx).abs() <= 2.3 && (y - 31.5).abs() <= half_h {
                        if bi % 2 == 0 {
                            // Tertiary cyan (#00DFC1)
                            r = 0x00;
                            g = 0xDF;
                            b = 0xC1;
                        } else {
                            // Primary neon violet (#E0B6FF)
                            r = 0xE0;
                            g = 0xB6;
                            b = 0xFF;
                        }
                    }
                }

                pixels[idx] = b;
                pixels[idx + 1] = g;
                pixels[idx + 2] = r;
                pixels[idx + 3] = alpha;
            }
        }
    }

    let and_mask_row_bytes = ((w + 31) / 32) * 4;
    let and_mask = vec![0u8; (and_mask_row_bytes * h) as usize];
    let dib_size = 40 + pixels.len() as u32 + and_mask.len() as u32;

    let mut f = File::create(path)?;
    // ICONDIR (6 bytes)
    f.write_all(&0u16.to_le_bytes())?; // Reserved
    f.write_all(&1u16.to_le_bytes())?; // Type = 1 (ICO)
    f.write_all(&1u16.to_le_bytes())?; // Count = 1 image

    // ICONDIRENTRY (16 bytes)
    f.write_all(&[w as u8, h as u8, 0, 0])?;
    f.write_all(&1u16.to_le_bytes())?; // Color planes
    f.write_all(&32u16.to_le_bytes())?; // Bits per pixel
    f.write_all(&dib_size.to_le_bytes())?;
    f.write_all(&22u32.to_le_bytes())?; // Offset (6 + 16)

    // BITMAPINFOHEADER (40 bytes)
    f.write_all(&40u32.to_le_bytes())?;
    f.write_all(&(w as i32).to_le_bytes())?;
    f.write_all(&((h * 2) as i32).to_le_bytes())?; // XOR + AND height
    f.write_all(&1u16.to_le_bytes())?; // Planes
    f.write_all(&32u16.to_le_bytes())?; // BitCount
    f.write_all(&0u32.to_le_bytes())?; // BI_RGB
    f.write_all(&(pixels.len() as u32).to_le_bytes())?;
    f.write_all(&0i32.to_le_bytes())?;
    f.write_all(&0i32.to_le_bytes())?;
    f.write_all(&0u32.to_le_bytes())?;
    f.write_all(&0u32.to_le_bytes())?;

    f.write_all(&pixels)?;
    f.write_all(&and_mask)?;
    Ok(())
}
