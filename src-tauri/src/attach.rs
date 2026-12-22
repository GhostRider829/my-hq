//! Attachments for the composer. Everything ends up as a path Claude can open;
//! images are also sent inline so it sees them right away.

use crate::util::network_path;
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// The API takes images up to 5 MB of base64, which is 3.75 MB of file.
const MAX_INLINE: u64 = 3_750_000;
const MAX_SAVE: usize = 50_000_000;

#[derive(Clone, Debug, Serialize)]
pub struct Info {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub image: bool,
    /// data: URL for the chip's thumbnail.
    pub preview: Option<String>,
}

fn media_type(p: &Path) -> Option<&'static str> {
    match p.extension()?.to_str()?.to_lowercase().as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        _ => None,
    }
}

fn inline_image(p: &Path) -> Option<(&'static str, String)> {
    let mt = media_type(p)?;
    if p.metadata().ok()?.len() > MAX_INLINE {
        return None;
    }
    Some((mt, B64.encode(std::fs::read(p).ok()?)))
}

pub fn info(path: &str) -> Result<Info, String> {
    if network_path(path) {
        return Err(format!("{path} is on another computer. Copy it to this one first."));
    }
    let p = PathBuf::from(path);
    let m = p.metadata().map_err(|_| format!("Can't open {path}."))?;
    Ok(Info {
        path: path.into(),
        name: p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| path.into()),
        size: if m.is_dir() { 0 } else { m.len() },
        image: media_type(&p).is_some(),
        preview: inline_image(&p).map(|(mt, d)| format!("data:{mt};base64,{d}")),
    })
}

/// A pasted or dropped file that has no path of its own.
pub fn save(config_dir: &Path, name: &str, data: &str) -> Result<Info, String> {
    let bytes = B64.decode(data).map_err(|e| format!("Bad file data: {e}"))?;
    if bytes.is_empty() {
        return Err("That file is empty.".into());
    }
    if bytes.len() > MAX_SAVE {
        return Err("That file is over 50 MB. Use the attach button so it is read from where it is.".into());
    }
    let safe: String = name.chars().map(|c| if c.is_alphanumeric() || " ._-()".contains(c) { c } else { '_' }).collect();
    let safe = safe.trim_matches([' ', '.']);
    let dir = config_dir.join("attachments");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let p = dir.join(format!("{ms}-{}", if safe.is_empty() { "file" } else { safe }));
    std::fs::write(&p, bytes).map_err(|e| e.to_string())?;
    let mut i = info(&p.display().to_string())?;
    i.name = if safe.is_empty() { "file".into() } else { safe.into() };
    Ok(i)
}

/// Message content: the images, then the text with every path listed.
pub fn content(text: &str, paths: &[String]) -> Result<Vec<Value>, String> {
    if paths.is_empty() {
        return Ok(vec![json!({"type": "text", "text": text})]);
    }
    let mut out = vec![];
    let mut list = String::new();
    for p in paths {
        if network_path(p) {
            return Err(format!("{p} is on another computer. Copy it to this one first."));
        }
        if !Path::new(p).exists() {
            return Err(format!("This attachment is gone: {p}"));
        }
        if let Some((mt, data)) = inline_image(Path::new(p)) {
            out.push(json!({"type": "image", "source": {"type": "base64", "media_type": mt, "data": data}}));
        }
        list.push_str(&format!("\n- {p}"));
    }
    out.push(json!({"type": "text", "text": format!("{}\n\nAttached files:{list}", text.trim()).trim_start()}));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_then_send() {
        let d = std::env::temp_dir().join(format!("hq-att-{}", std::process::id()));
        let img = save(&d, "a:b/shot.png", &B64.encode(b"fakepng")).unwrap();
        assert!(img.image && img.preview.unwrap().starts_with("data:image/png;base64,"));
        assert!(PathBuf::from(&img.path).starts_with(d.join("attachments")));
        let txt = save(&d, "..\\..\\notes.txt", &B64.encode(b"hi")).unwrap();
        assert!(PathBuf::from(&txt.path).starts_with(d.join("attachments")) && !txt.image);
        let c = content("look", &[img.path.clone(), txt.path.clone()]).unwrap();
        assert_eq!(c.len(), 2);
        assert_eq!(c[0]["type"], "image");
        let t = c[1]["text"].as_str().unwrap();
        assert!(t.starts_with("look\n\nAttached files:\n- ") && t.contains(&txt.path));
        assert_eq!(content("hi", &[]).unwrap()[0]["text"], "hi");
        assert!(content("x", &["C:\\nope\\x.txt".into()]).is_err());
        assert!(save(&d, "x", "").is_err());
        for net in [r"\\host.invalid\s\a.png", "//host.invalid/s/a.png"] {
            assert!(info(net).unwrap_err().contains("another computer"));
            assert!(content("x", &[net.into()]).unwrap_err().contains("another computer"));
        }
    }
}
