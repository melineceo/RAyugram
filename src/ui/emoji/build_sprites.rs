use std::{
    env,
    error::Error,
    fs,
    path::{Path, PathBuf},
};

use image::{ExtendedColorType, ImageEncoder, codecs::webp::WebPEncoder};

const CELL: usize = 72;
const COLUMNS: usize = 32;

pub fn generate() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-changed=src/ui/emoji/build_sprites.rs");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    for slot in 1..=8 {
        let input = format!("assets/emoji/emoji_{slot}.webp");
        println!("cargo:rerun-if-changed={input}");
        let destination = out.join(format!("emoji_{slot}.pack"));
        if fs::metadata(&destination)
            .and_then(|meta| meta.modified())
            .is_ok_and(|date| {
                [&input[..], "src/ui/emoji/build_sprites.rs"]
                    .iter()
                    .all(|path| {
                        fs::metadata(path)
                            .and_then(|meta| meta.modified())
                            .is_ok_and(|modified| modified <= date)
                    })
            })
        {
            continue;
        }
        pack(Path::new(&input), &destination)?;
    }
    Ok(())
}

fn pack(input: &Path, output: &Path) -> Result<(), Box<dyn Error>> {
    let image = image::open(input)?.into_rgba8();
    let (width, height) = (image.width() as usize, image.height() as usize);
    if width != CELL * COLUMNS || height == 0 || !height.is_multiple_of(CELL) {
        return Err(format!("Invalid emoji sprite sheet {}", input.display()).into());
    }
    let count = (height / CELL) * COLUMNS;
    let header_len = (count + 2) * size_of::<u32>();
    let mut bytes = vec![0; header_len];
    let mut cell = Vec::with_capacity(CELL * CELL * 4);
    bytes[..4].copy_from_slice(&(count as u32).to_le_bytes());
    for index in 0..count {
        let at = (index + 1) * 4;
        let offset = u32::try_from(bytes.len())?;
        bytes[at..at + 4].copy_from_slice(&offset.to_le_bytes());
        let x = index % COLUMNS * CELL;
        let y = index / COLUMNS * CELL;
        cell.clear();
        for row in y..y + CELL {
            let start = (row * width + x) * 4;
            cell.extend_from_slice(&image.as_raw()[start..start + CELL * 4]);
        }
        WebPEncoder::new_lossless(&mut bytes).write_image(
            &cell,
            CELL as u32,
            CELL as u32,
            ExtendedColorType::Rgba8,
        )?;
    }
    let last = u32::try_from(bytes.len())?;
    bytes[header_len - 4..header_len].copy_from_slice(&last.to_le_bytes());
    fs::write(output, bytes)?;
    Ok(())
}
