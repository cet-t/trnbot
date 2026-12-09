use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

/// ```rust,norun
/// fn main() -> zip::result::ZipResult<()> {
///     let src = Path::new("./target_folder");
///     let dst = Path::new("./output.zip");
///
///     zip_directory(src, dst)?;
///     println!("output: {}", dst.display());
///     Ok(())
/// }
/// ```
pub fn zip_directory(src_dir: &Path, dst_file: &Path) -> anyhow::Result<()> {
    let file = File::create(dst_file)?;
    let mut zip = ZipWriter::new(file);

    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .unix_permissions(0o755);

    let mut buffer = Vec::new();

    for entry in WalkDir::new(src_dir) {
        let entry = entry?;
        let path = entry.path();
        let rel_path = path.strip_prefix(src_dir).map_err(io::Error::other)?;

        // skip root
        if rel_path.as_os_str().is_empty() {
            continue;
        }

        let zip_path = rel_path
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");

        if path.is_file() {
            zip.start_file(&zip_path, options)?;
            let mut f = File::open(path)?;
            f.read_to_end(&mut buffer)?;
            zip.write_all(&buffer)?;
            buffer.clear();
        } else if path.is_dir() {
            zip.add_directory(&zip_path, options)?;
        }
    }

    zip.finish()?;
    Ok(())
}
