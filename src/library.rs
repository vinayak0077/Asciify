//! Library storage: <data_dir>/awm/library/<id>/{meta.json, source.<ext>, thumb.png, output.<ext>}
//! No UI here. Nothing is written unless `save_item` is called.
#![allow(dead_code)] // wired into the UI in later steps

use crate::app::FileKind;
use crate::settings::Settings;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const SIZE_WARN_BYTES: u64 = 200 * 1024 * 1024;

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct LibraryItem {
    pub id: String,
    pub name: String,
    pub kind: FileKind,
    pub created: u64, // unix seconds
    pub source_file: String,
    pub thumb_file: Option<String>,
    pub output_file: Option<String>,
    #[serde(default)] // an entry saved before a Settings field existed still loads
    pub settings: Settings,
    pub source_bytes: u64,
}

#[cfg(test)]
thread_local! { static TEST_BASE: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) }; }

fn base_dir() -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(p) = TEST_BASE.with(|b| b.borrow().clone()) { return Some(p); }
    dirs::data_dir().map(|d| d.join("awm"))
}

/// The library folder, created if missing.
pub fn library_dir() -> Option<PathBuf> {
    let dir = base_dir()?.join("library");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

/// Ids are digits only; anything else is rejected so a bad id can't escape the library folder.
pub fn item_dir(id: &str) -> Option<PathBuf> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) { return None; }
    Some(library_dir()?.join(id))
}

pub fn source_path(item: &LibraryItem) -> Option<PathBuf> { Some(item_dir(&item.id)?.join(&item.source_file)) }
pub fn thumb_path(item: &LibraryItem) -> Option<PathBuf> {
    Some(item_dir(&item.id)?.join(item.thumb_file.as_ref()?))
}
pub fn output_path(item: &LibraryItem) -> Option<PathBuf> {
    Some(item_dir(&item.id)?.join(item.output_file.as_ref()?))
}

fn ext_of(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).filter(|e| !e.is_empty() && e.len() <= 8).unwrap_or_else(|| "bin".into())
}

fn write_meta(dir: &Path, item: &LibraryItem) -> Result<(), String> {
    let json = serde_json::to_string_pretty(item).map_err(|e| format!("Couldn't write library entry: {e}"))?;
    let path = dir.join("meta.json");
    let tmp = dir.join("meta.json.tmp");
    std::fs::write(&tmp, json).map_err(|e| format!("Couldn't write library entry: {e}"))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("Couldn't write library entry: {e}"))
}

fn read_meta(dir: &Path) -> Option<LibraryItem> {
    serde_json::from_str(&std::fs::read_to_string(dir.join("meta.json")).ok()?).ok()
}

/// Claim a unique folder in `lib`: create_dir fails if it exists, so bump the id and retry.
fn claim_dir(lib: &Path, mut millis: u64) -> Result<(String, PathBuf), String> {
    loop {
        let dir = lib.join(millis.to_string());
        match std::fs::create_dir(&dir) {
            Ok(()) => return Ok((millis.to_string(), dir)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => millis += 1,
            Err(e) => return Err(format!("Couldn't create library entry: {e}")),
        }
    }
}

/// Copy `source` (and optional output) into a new library entry. Cleans up if anything fails.
pub fn save_item(
    name: &str, source: &Path, kind: FileKind, settings: &Settings,
    thumb_png: Option<Vec<u8>>, output: Option<&Path>,
) -> Result<LibraryItem, String> {
    let lib = library_dir().ok_or("Couldn't open the library folder.")?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let (id, dir) = claim_dir(&lib, now.as_millis() as u64)?;
    let result = (|| {
        let source_file = format!("source.{}", ext_of(source));
        let source_bytes = std::fs::copy(source, dir.join(&source_file)).map_err(|e| format!("Couldn't copy the source file: {e}"))?;
        let thumb_file = match thumb_png {
            Some(bytes) => {
                std::fs::write(dir.join("thumb.png"), bytes).map_err(|e| format!("Couldn't save the thumbnail: {e}"))?;
                Some("thumb.png".to_string())
            }
            None => None,
        };
        let output_file = match output {
            Some(out) => {
                let f = format!("output.{}", ext_of(out));
                std::fs::copy(out, dir.join(&f)).map_err(|e| format!("Couldn't copy the output file: {e}"))?;
                Some(f)
            }
            None => None,
        };
        let name = name.trim();
        let item = LibraryItem {
            id, name: if name.is_empty() { "Untitled".into() } else { name.into() },
            kind, created: now.as_secs(), source_file, thumb_file, output_file,
            settings: settings.clone(), source_bytes,
        };
        write_meta(&dir, &item)?;
        Ok(item)
    })();
    if result.is_err() { let _ = std::fs::remove_dir_all(&dir); }
    result
}

/// All readable items, newest first. Corrupt or foreign folders are skipped silently.
pub fn list_items() -> Vec<LibraryItem> {
    let Some(lib) = library_dir() else { return Vec::new() };
    let Ok(rd) = std::fs::read_dir(lib) else { return Vec::new() };
    let mut items: Vec<LibraryItem> = rd
        .flatten()
        .filter_map(|e| read_meta(&e.path()))
        .filter(|i| item_dir(&i.id).is_some_and(|d| d.join(&i.source_file).is_file()))
        .collect();
    items.sort_by(|a, b| b.created.cmp(&a.created).then_with(|| b.id.len().cmp(&a.id.len())).then_with(|| b.id.cmp(&a.id)));
    items
}

/// One item by id (Err = plain-language message).
pub fn get_item(id: &str) -> Result<LibraryItem, String> {
    read_meta(&item_dir(id).ok_or("Unknown library item.")?).ok_or_else(|| "That library item can't be read.".into())
}

/// Overwrite an item's settings (and thumbnail, if given). The source and name stay.
/// A kept output was rendered with the old settings, so it is dropped (Download re-renders).
pub fn update_item(id: &str, settings: &Settings, thumb_png: Option<Vec<u8>>) -> Result<LibraryItem, String> {
    let dir = item_dir(id).ok_or("Unknown library item.")?;
    let mut item = read_meta(&dir).ok_or("That library item can't be read.")?;
    if let Some(bytes) = thumb_png {
        std::fs::write(dir.join("thumb.png"), bytes).map_err(|e| format!("Couldn't save the thumbnail: {e}"))?;
        item.thumb_file = Some("thumb.png".to_string());
    }
    if let Some(f) = item.output_file.take() { let _ = std::fs::remove_file(dir.join(f)); }
    item.settings = settings.clone();
    write_meta(&dir, &item)?;
    Ok(item)
}

pub fn rename_item(id: &str, new_name: &str) -> Result<(), String> {
    let dir = item_dir(id).ok_or("Unknown library item.")?;
    let mut item = read_meta(&dir).ok_or("That library item can't be read.")?;
    let name = new_name.trim();
    if name.is_empty() { return Err("Name can't be empty.".into()); }
    item.name = name.to_string();
    write_meta(&dir, &item)
}

pub fn delete_item(id: &str) -> Result<(), String> {
    let dir = item_dir(id).ok_or("Unknown library item.")?;
    std::fs::remove_dir_all(&dir).map_err(|e| format!("Couldn't delete the item: {e}"))
}

fn dir_size(p: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(p) else { return 0 };
    rd.flatten().map(|e| match e.metadata() {
        Ok(m) if m.is_dir() => dir_size(&e.path()),
        Ok(m) => m.len(),
        Err(_) => 0,
    }).sum()
}

/// Total bytes used by the whole library (0 if it doesn't exist).
pub fn total_size_bytes() -> u64 {
    base_dir().map(|b| dir_size(&b.join("library"))).unwrap_or(0)
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let t = to.join(e.file_name());
        if e.file_type()?.is_dir() { copy_dir(&e.path(), &t)?; } else { std::fs::copy(e.path(), t)?; }
    }
    Ok(())
}

/// Copy the whole library into `dest`, which must not exist yet. Removes `dest` again on failure.
pub fn export_all(dest: &Path) -> Result<(), String> {
    let lib = library_dir().ok_or("Couldn't open the library folder.")?;
    if dest.exists() { return Err("That backup folder already exists.".into()); }
    if dest.starts_with(&lib) { return Err("Pick a folder outside the library.".into()); }
    copy_dir(&lib, dest).map_err(|e| { let _ = std::fs::remove_dir_all(dest); format!("Couldn't export the library: {e}") })
}

/// Copy one backup item folder into `lib` under a free id. Err = not a valid item; nothing is left behind.
fn import_one(lib: &Path, from: &Path, now: u64) -> Result<(), String> {
    let mut item = read_meta(from).ok_or("not a library item")?;
    // file names come from the backup, so they must be plain names that can't point outside the folder
    let plain = |f: &str| !f.is_empty() && f != "." && f != ".." && !f.contains(['/', '\\']);
    if !plain(&item.source_file) || !from.join(&item.source_file).is_file() { return Err("source file missing".into()); }
    let present = |f: &Option<String>| f.clone().filter(|f| plain(f) && from.join(f).is_file());
    item.thumb_file = present(&item.thumb_file);
    item.output_file = present(&item.output_file);
    let want = item.id.chars().all(|c| c.is_ascii_digit()).then(|| item.id.parse::<u64>().ok()).flatten().unwrap_or(now);
    let (id, dir) = claim_dir(lib, want)?;
    let files: Vec<String> = [Some(item.source_file.clone()), item.thumb_file.clone(), item.output_file.clone()].into_iter().flatten().collect();
    let result = (|| {
        for f in &files { std::fs::copy(from.join(f), dir.join(f)).map_err(|e| e.to_string())?; }
        item.id = id; // a taken id was bumped by claim_dir, so the stored id must follow
        write_meta(&dir, &item)
    })();
    if result.is_err() { let _ = std::fs::remove_dir_all(&dir); }
    result
}

/// Copy every valid item folder of a backup into the library. Returns (imported, skipped).
/// Existing items are never overwritten: a taken id gets a new one.
pub fn import_all(src: &Path) -> Result<(usize, usize), String> {
    let lib = library_dir().ok_or("Couldn't open the library folder.")?;
    if matches!((src.canonicalize(), lib.canonicalize()), (Ok(a), Ok(b)) if a == b) {
        return Err("That is the live library folder, not a backup.".into());
    }
    let rd = std::fs::read_dir(src).map_err(|e| format!("Couldn't read the backup folder: {e}"))?;
    let mut dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    dirs.sort();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
    let (mut imported, mut skipped) = (0, 0);
    for d in dirs {
        if import_one(&lib, &d, now).is_ok() { imported += 1 } else { skipped += 1 }
    }
    Ok((imported, skipped))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Point the library at a fresh temp dir for this test's thread; returns (base, a sample source file).
    fn setup(tag: &str) -> (PathBuf, PathBuf) {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let base = std::env::temp_dir().join(format!("awm-test-{tag}-{nanos}"));
        std::fs::create_dir_all(&base).unwrap();
        TEST_BASE.with(|b| *b.borrow_mut() = Some(base.join("awm")));
        let src = base.join("pic.PNG");
        std::fs::write(&src, b"fake image bytes").unwrap();
        (base, src)
    }

    #[test]
    fn save_then_list_roundtrip() {
        let (base, src) = setup("roundtrip");
        let mut s = Settings::default();
        s.width = 77;
        let item = save_item("  My pic ", &src, FileKind::Image, &s, Some(vec![1, 2, 3]), None).unwrap();
        assert_eq!(item.name, "My pic");
        assert_eq!(item.source_file, "source.png");
        assert_eq!(item.source_bytes, 16);
        assert!(source_path(&item).unwrap().is_file());
        assert!(thumb_path(&item).unwrap().is_file());
        let listed = list_items();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].settings, s);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn ids_unique_and_newest_first() {
        let (base, src) = setup("order");
        let a = save_item("a", &src, FileKind::Image, &Settings::default(), None, None).unwrap();
        let b = save_item("b", &src, FileKind::Image, &Settings::default(), None, None).unwrap();
        assert_ne!(a.id, b.id);
        let names: Vec<_> = list_items().into_iter().map(|i| i.name).collect();
        assert_eq!(names, ["b", "a"]);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn rename_delete_and_size() {
        let (base, src) = setup("rename");
        let item = save_item("old", &src, FileKind::Text, &Settings::default(), None, None).unwrap();
        assert!(total_size_bytes() >= 16);
        rename_item(&item.id, "new").unwrap();
        assert_eq!(list_items()[0].name, "new");
        assert!(rename_item(&item.id, "  ").is_err());
        delete_item(&item.id).unwrap();
        assert!(list_items().is_empty());
        assert!(delete_item("../etc").is_err());
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn update_replaces_settings_and_drops_stale_output() {
        let (base, src) = setup("update");
        let out = base.join("out.png");
        std::fs::write(&out, b"render").unwrap();
        let item = save_item("x", &src, FileKind::Image, &Settings::default(), None, Some(&out)).unwrap();
        assert!(output_path(&item).unwrap().is_file());
        let mut s = Settings::default();
        s.width = 50;
        let u = update_item(&item.id, &s, Some(vec![9])).unwrap();
        assert_eq!(get_item(&item.id).unwrap().settings, s);
        assert!(u.output_file.is_none() && thumb_path(&u).unwrap().is_file());
        assert!(!item_dir(&item.id).unwrap().join("output.png").exists());
        assert!(update_item("../x", &s, None).is_err());
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn import_reassigns_colliding_ids_and_skips_invalid() {
        let (base, src) = setup("import");
        let a = save_item("a", &src, FileKind::Image, &Settings::default(), None, None).unwrap();
        let bk = base.join("bk");
        export_all(&bk).unwrap();
        std::fs::create_dir_all(bk.join("999")).unwrap();
        std::fs::write(bk.join("999").join("meta.json"), "{ nope").unwrap();
        assert_eq!(import_all(&bk).unwrap(), (1, 1)); // same id as `a` is already taken
        let items = list_items();
        assert_eq!(items.len(), 2);
        assert_ne!(items[0].id, items[1].id);
        assert!(items.iter().any(|i| i.id == a.id));
        assert!(items.iter().all(|i| source_path(i).unwrap().is_file()));
        assert!(export_all(&bk).is_err()); // never merges into an existing folder
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn corrupt_folders_are_skipped() {
        let (base, src) = setup("corrupt");
        save_item("ok", &src, FileKind::Image, &Settings::default(), None, None).unwrap();
        let bad = library_dir().unwrap().join("123");
        std::fs::create_dir_all(&bad).unwrap();
        std::fs::write(bad.join("meta.json"), "{ not json").unwrap();
        std::fs::create_dir_all(library_dir().unwrap().join("456")).unwrap(); // no meta at all
        assert_eq!(list_items().len(), 1);
        let _ = std::fs::remove_dir_all(base);
    }
}
