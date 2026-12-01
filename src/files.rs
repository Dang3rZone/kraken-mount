// The Files tab's rename, move and delete (web.rs /api/files/*), with the checks ported from
// ps5-dump-forge's core/src/delete.rs (`check`, `move_`), cut down to local paths: no network
// shares, no job table. On top of those, Kraken Mount's own: never its data, a mounted image or
// the running game's source (quer3q, #144).
// ponytail: moves stay on one drive, as in dump-forge: a rename across drives can panic the PS5
// kernel, and a copy needs a free space check, progress and cancel (later, its own PR).

use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};

/// Why a rename, move or delete did not happen (dump-forge's DeleteError, cut down).
#[derive(Debug)]
pub enum Error {
    /// Checked first: nothing was changed.
    Refused(String),
    /// The change itself failed; a folder being deleted may be partly gone.
    Failed(String),
}

impl Error {
    /// The HTTP status for it: 409 refused, 500 failed.
    pub fn code(&self) -> u16 {
        match self {
            Error::Refused(_) => 409,
            Error::Failed(_) => 500,
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (Error::Refused(m) | Error::Failed(m)) = self;
        f.write_str(m)
    }
}

/// What a rename, move or delete never touches besides OWN (web.rs `files_busy`): a snapshot, a
/// game launched right after is not in it.
#[derive(Default)]
pub struct Busy {
    /// The image files mounted now (image::mounted): excluding one makes Kraken Mount release it.
    pub mounted: Vec<PathBuf>,
    /// The running titles' sources (Source::origin).
    pub running: Vec<PathBuf>,
}

impl Busy {
    /// Each busy path with the end of its refusal: what it is and what to do about it.
    fn all(&self) -> impl Iterator<Item = (&PathBuf, &'static str)> {
        let mounted = self.mounted.iter().map(|b| (b, "an image Kraken Mount has mounted; exclude it first so it is released"));
        let running = self.running.iter().map(|b| (b, "the game that is running; close the game first"));
        mounted.chain(running)
    }
}

/// Kraken Mount's own data: its config, caches and logs, and the image mount points.
pub const OWN: [&str; 2] = ["/data/krakenmount", crate::image::MOUNT_BASE];

/// `path` as typed, rebuilt from its components (no trailing `/`, no `.`); None for a relative
/// path or one with `..` (the checks compare paths as text too).
pub fn clean(path: &str) -> Option<PathBuf> {
    let p = Path::new(path);
    if !p.is_absolute() || path.chars().any(char::is_control) || p.components().any(|c| c == Component::ParentDir) {
        return None;
    }
    Some(p.components().collect())
}

/// Whether `a` is `b`, holds it or is inside it (whole components).
fn overlaps(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

/// Why `path` may not be renamed, moved or deleted (`verb` names it in the message), or None.
/// `busy`: a path that is one of them, holds one or lies inside one is refused. Checked as typed
/// and as resolved, so a link higher up the path does not get around them.
pub fn refusal(path: &Path, verb: &str, busy: &Busy) -> Option<String> {
    let shown = path.display();
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == ErrorKind::NotFound => return Some(format!("{shown} does not exist")),
        Err(e) => return Some(format!("reading {shown}: {e}")),
    };
    if meta.file_type().is_symlink() {
        return Some(format!("{shown} is a link; pick what it points at instead"));
    }
    if !meta.is_file() && !meta.is_dir() {
        return Some(format!("{shown} is not a file or folder"));
    }
    // A drive's root, or a folder another volume is mounted on (/data, /mnt/usb0, an image mount).
    let root = match path.parent() {
        None => true,
        Some(parent) => fs::metadata(parent).map_or(true, |p| p.dev() != meta.dev()),
    };
    if root {
        return Some(format!("{shown} is the root of a drive or volume, which is not {verb}d"));
    }
    let real = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    for own in OWN {
        let own = Path::new(own);
        let own_real = own.canonicalize().unwrap_or_else(|_| own.to_path_buf());
        if overlaps(path, own) || overlaps(&real, &own_real) {
            return Some(format!("{shown} is, or holds, Kraken Mount's own data ({}), which is not {verb}d", own.display()));
        }
    }
    for (b, what) in busy.all() {
        let b_real = b.canonicalize().unwrap_or_else(|_| b.clone());
        if !overlaps(path, b) && !overlaps(&real, &b_real) {
            continue;
        }
        return Some(if path == b || real == b_real {
            format!("{shown} is {what}")
        } else if b.starts_with(path) || b_real.starts_with(&real) {
            format!("{shown} holds {}, {what}", b.display())
        } else {
            format!("{shown} is inside {}, {what}", b.display())
        });
    }
    None
}

/// Why `name` is not a valid new name for an entry, or None.
pub fn bad_name(name: &str) -> Option<&'static str> {
    if name.is_empty() || name == "." || name == ".." {
        Some("the name is empty")
    } else if name.contains('/') || name.chars().any(char::is_control) {
        Some("the name has a / or a control character")
    } else if name.len() > 255 {
        Some("the name is longer than 255 bytes")
    } else {
        None
    }
}

/// Whether `a` and `b` are the same file or folder (a case-only rename on exFAT finds the entry
/// itself at its new name).
fn same_entry(a: &Path, b: &Path) -> bool {
    match (fs::symlink_metadata(a), fs::symlink_metadata(b)) {
        (Ok(a), Ok(b)) => a.dev() == b.dev() && a.ino() == b.ino(),
        _ => false,
    }
}

/// Renames `path` to `name` in the same folder; never over another entry. The new path.
pub fn rename(path: &Path, name: &str, busy: &Busy) -> Result<PathBuf, Error> {
    if let Some(why) = refusal(path, "rename", busy) {
        return Err(Error::Refused(why));
    }
    if let Some(why) = bad_name(name) {
        return Err(Error::Refused(why.to_string()));
    }
    let to = path.parent().unwrap_or(Path::new("/")).join(name);
    if to == path {
        return Err(Error::Refused(format!("{} already has that name", path.display())));
    }
    if fs::symlink_metadata(&to).is_ok() && !same_entry(path, &to) {
        return Err(Error::Refused(format!("{} already exists", to.display())));
    }
    fs::rename(path, &to).map_err(|e| Error::Failed(format!("renaming {}: {e}", path.display())))?;
    Ok(to)
}

/// Moves `path` into the folder `to`, on the same drive only (same st_dev, as dump-forge's
/// `move_`); never over another entry, never into itself, Kraken Mount's data or a busy path. The
/// new path.
pub fn move_into(path: &Path, to: &Path, busy: &Busy) -> Result<PathBuf, Error> {
    if let Some(why) = refusal(path, "move", busy) {
        return Err(Error::Refused(why));
    }
    let (shown, shown_to) = (path.display(), to.display());
    let dest = match fs::symlink_metadata(to) {
        Ok(m) if m.is_dir() => m,
        Ok(_) => return Err(Error::Refused(format!("{shown_to} is not a folder"))),
        Err(e) => return Err(Error::Refused(format!("reading {shown_to}: {e}"))),
    };
    let real_to = to.canonicalize().unwrap_or_else(|_| to.to_path_buf());
    let real = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    if real_to.starts_with(&real) {
        return Err(Error::Refused(format!("{shown} can't be moved into itself")));
    }
    if path.parent() == Some(to) {
        return Err(Error::Refused(format!("{shown} is already in {shown_to}")));
    }
    let inside = |b: &Path| to.starts_with(b) || real_to.starts_with(b.canonicalize().unwrap_or_else(|_| b.to_path_buf()));
    if let Some(own) = OWN.iter().map(Path::new).find(|o| inside(o)) {
        return Err(Error::Refused(format!("{shown_to} is in Kraken Mount's own data ({}), which takes nothing moved in", own.display())));
    }
    if let Some((b, what)) = busy.all().find(|(b, _)| inside(b)) {
        return Err(Error::Refused(format!("{shown_to} is inside {}, {what}", b.display())));
    }
    let same_drive = fs::symlink_metadata(path).is_ok_and(|m| m.dev() == dest.dev());
    if !same_drive {
        return Err(Error::Refused(format!("can't move between drives: {shown_to} is on another drive than {shown}")));
    }
    let Some(name) = path.file_name() else { return Err(Error::Refused(format!("{shown} has no name"))) };
    let target = to.join(name);
    if fs::symlink_metadata(&target).is_ok() {
        return Err(Error::Refused(format!("{} already exists", target.display())));
    }
    fs::rename(path, &target).map_err(|e| Error::Failed(format!("moving {shown} to {shown_to}: {e}")))?;
    Ok(target)
}

/// Deletes `path`, a file or a folder with everything in it (links inside removed, not followed).
pub fn delete(path: &Path, busy: &Busy) -> Result<(), Error> {
    if let Some(why) = refusal(path, "delete", busy) {
        return Err(Error::Refused(why));
    }
    let shown = path.display();
    let r = if fs::symlink_metadata(path).is_ok_and(|m| m.is_dir()) { fs::remove_dir_all(path) } else { fs::remove_file(path) };
    r.map_err(|e| Error::Failed(format!("deleting {shown}: {e}; some of it may already be gone")))
}
