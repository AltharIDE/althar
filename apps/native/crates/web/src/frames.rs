//! A page's frames, over shared memory: the window makes a mapping for each page, the helper paints into it, and a
//! line of the protocol ([`crate::protocol::FromHelper::Painted`]) says which slot holds the newest frame.
//!
//! The mapping is a file: in `/dev/shm` on Linux (memory, never disk), in the temporary folder elsewhere, where the
//! system keeps a mapped file's pages in memory while both ends hold it. Only the window makes or grows one: Windows
//! can't grow a file another process maps, so a page that outgrows its mapping gets a new file
//! ([`crate::protocol::ToHelper::Resize`]'s `frames`).
//!
//! The layout: a header of [`HEADER`] bytes, then two slots of `capacity` bytes each, BGRA, rows `width * 4` bytes
//! long. The helper paints into the slot the window isn't reading; each slot is a seqlock (its counter odd while it is
//! written), so a reader that raced a write sees it and drops the copy rather than tearing.

use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering, fence};

use memmap2::MmapMut;

/// Bytes before the first slot: room for the header, and a page's alignment for the pixels.
pub const HEADER: usize = 4096;
/// What the header starts with, so a stale or foreign file is never read as frames.
const MAGIC: u32 = 0x4657_4c41; // "ALWF"
/// How many slots: one painted while the other is read.
pub const SLOTS: u32 = 2;

// Offsets in the header.
const AT_MAGIC: usize = 0;
const AT_CAPACITY: usize = 8;
/// Each slot's counter, width and height: 16 bytes a slot from here.
const AT_SLOTS: usize = 64;

/// The bytes a frame of `width` by `height` pixels takes.
pub fn bytes_for(width: u32, height: u32) -> usize {
    (width as usize)
        .saturating_mul(height as usize)
        .saturating_mul(4)
}

/// Where the window makes a page's mapping, under a folder of the helper's run.
pub fn folder(run: &str) -> PathBuf {
    #[cfg(target_os = "linux")]
    {
        let shm = Path::new("/dev/shm");
        if shm.is_dir() {
            return shm.join(format!("{FOLDER}{run}"));
        }
    }
    std::env::temp_dir().join(format!("{FOLDER}{run}"))
}

/// What each run's folder starts with.
const FOLDER: &str = "althar-web-";
/// In a run's folder, the file it holds locked for as long as it runs: the system lets go of it however the run ends.
const HELD: &str = "held";

/// Makes a run's folder, the person's alone, and holds it for as long as what is given back is kept. A page's pictures are
/// what the page shows, so no one else on the computer may read them.
pub fn hold(folder: &Path) -> io::Result<File> {
    // Another run may be clearing what it found of an earlier one of this name.
    for _ in 0..5 {
        if let Some(all) = folder.parent() {
            std::fs::create_dir_all(all)?;
        }
        own_folder(folder)?;
        let held = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(folder.join(HELD));
        if let Ok(held) = held
            && held.try_lock().is_ok()
            && folder.join(HELD).exists()
        {
            return Ok(held);
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    Err(io::Error::other("another run holds the folder"))
}

/// Removes the folders of runs that ended without doing it, as one that crashed or was killed: what their pages showed
/// would stay, in memory on Linux, until the computer starts again. One still held is left.
pub fn sweep(beside: &Path) {
    let folders = beside.parent().and_then(|all| std::fs::read_dir(all).ok());
    for folder in folders.into_iter().flatten().flatten() {
        let (name, path) = (folder.file_name(), folder.path());
        if !name.to_string_lossy().starts_with(FOLDER) || path == beside {
            continue;
        }
        let Ok(held) = OpenOptions::new().write(true).open(path.join(HELD)) else {
            continue;
        };
        if held.try_lock().is_ok() {
            // Let go first: Windows removes no file that is open.
            drop(held);
            let _ = std::fs::remove_dir_all(path);
        }
    }
}

/// Makes a folder only the person's own programs may look in, `/dev/shm` and `/tmp` being every user's; one that is there
/// already must be theirs, as another user could have made it first to read what is put in it.
pub fn own_folder(folder: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _, PermissionsExt as _};
        match std::fs::DirBuilder::new().mode(0o700).create(folder) {
            Ok(()) => return Ok(()),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
        let there = std::fs::symlink_metadata(folder)?;
        // Elsewhere the temporary folder is the person's own.
        let own = match cfg!(target_os = "linux") {
            true => std::fs::metadata("/proc/self")?.uid(),
            false => there.uid(),
        };
        if !there.is_dir() || there.uid() != own {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the folder is another user's",
            ));
        }
        if there.permissions().mode() & 0o077 != 0 {
            std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))?;
        }
        Ok(())
    }
    #[cfg(not(unix))]
    std::fs::create_dir_all(folder)
}

/// Where the helper that runs as `process` writes the picture dragged out of a page.
pub fn dragged_folder(process: u32) -> PathBuf {
    std::env::temp_dir().join(format!("{DRAGGED}{process}"))
}

const DRAGGED: &str = "althar-dragged-";

/// Whether a file the helper says is dragged is one it wrote for that: another of the person's, which a page's process
/// taken over could name, goes nowhere.
pub fn is_dragged(file: &Path) -> bool {
    let Ok(within) = file.strip_prefix(std::env::temp_dir()) else {
        return false;
    };
    let mut parts = within.components();
    let folder = parts.next();
    folder.is_some_and(|folder| folder.as_os_str().to_string_lossy().starts_with(DRAGGED))
        && parts.all(|part| matches!(part, std::path::Component::Normal(_)))
}

/// Makes a folder and has it the person's alone to look in, as Chromium has the folder Electron kept the window's things
/// and its pages' in: other users of the computer may look in a home, as many systems leave it. One that was there already
/// is closed too; where that can't be done, it stays as it is.
pub fn private_folder(folder: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt as _, PermissionsExt as _};
        if let Some(parent) = folder.parent() {
            std::fs::create_dir_all(parent)?;
        }
        match std::fs::DirBuilder::new().mode(0o700).create(folder) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            made => return made,
        }
        let there = std::fs::metadata(folder)?;
        if there.is_dir() && there.permissions().mode() & 0o077 != 0 {
            let _ = std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700));
        }
        Ok(())
    }
    #[cfg(not(unix))]
    std::fs::create_dir_all(folder)
}

/// A page's mapping, as either end holds it.
pub struct Frames {
    map: MmapMut,
    capacity: usize,
    path: PathBuf,
    // Held so the mapping's file stays open where the system needs it.
    _file: File,
}

/// How much the disk or the memory a file is on has left, where the system says: a mapping larger than it is made all the same,
/// and ends whichever process first writes past what there is.
fn room_beside(path: &Path) -> Option<u64> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt as _;
        let path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
        let mut disk = std::mem::MaybeUninit::<libc::statvfs>::zeroed();
        // SAFETY: a path ended by a nul, and room for what is said of its disk, read only where the call filled it.
        unsafe {
            if libc::statvfs(path.as_ptr(), disk.as_mut_ptr()) != 0 {
                return None;
            }
            let disk = disk.assume_init();
            #[allow(clippy::unnecessary_cast)]
            Some((disk.f_bavail as u64).saturating_mul(disk.f_frsize as u64))
        }
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}

impl Frames {
    /// Makes a mapping for frames of up to `capacity` bytes, at `path` (the window does this).
    pub fn create(path: &Path, capacity: usize) -> io::Result<Self> {
        if let Some(parent) = path.parent() {
            own_folder(parent)?;
        }
        let _ = std::fs::remove_file(path);
        let mut options = OpenOptions::new();
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let file = (options.read(true).write(true))
            .create_new(true)
            .open(path)?;
        let size = HEADER + capacity * SLOTS as usize;
        if room_beside(path).is_some_and(|room| room < size as u64) {
            drop(file);
            let _ = std::fs::remove_file(path);
            return Err(io::ErrorKind::StorageFull.into());
        }
        file.set_len(size as u64)?;
        // SAFETY: the file is ours and sized; the other end only ever reads and writes through this same layout.
        let mut map = unsafe { MmapMut::map_mut(&file)? };
        map[AT_MAGIC..AT_MAGIC + 4].copy_from_slice(&MAGIC.to_le_bytes());
        map[AT_CAPACITY..AT_CAPACITY + 8].copy_from_slice(&(capacity as u64).to_le_bytes());
        Ok(Self {
            map,
            capacity,
            path: path.to_owned(),
            _file: file,
        })
    }

    /// Opens a mapping the window made (the helper does this).
    pub fn open(path: &Path) -> io::Result<Self> {
        let file = OpenOptions::new().read(true).write(true).open(path)?;
        // SAFETY: as in `create`; the header is checked before anything is read through it.
        let map = unsafe { MmapMut::map_mut(&file)? };
        if map.len() < HEADER
            || u32::from_le_bytes(map[0..4].try_into().unwrap_or_default()) != MAGIC
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "not a page's frames",
            ));
        }
        let capacity = u64::from_le_bytes(
            map[AT_CAPACITY..AT_CAPACITY + 8]
                .try_into()
                .unwrap_or_default(),
        ) as usize;
        if map.len() < HEADER + capacity * SLOTS as usize {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "frames cut short",
            ));
        }
        Ok(Self {
            map,
            capacity,
            path: path.to_owned(),
            _file: file,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Whether a frame of this size fits.
    pub fn fits(&self, width: u32, height: u32) -> bool {
        bytes_for(width, height) <= self.capacity
    }

    fn counter(&self, slot: u32) -> &AtomicU64 {
        let at = AT_SLOTS + slot as usize * 16;
        // SAFETY: inside the header, 8-aligned (the mapping is page-aligned), and only ever used atomically.
        unsafe { &*(self.map.as_ptr().add(at) as *const AtomicU64) }
    }

    fn size(&self, slot: u32) -> (&AtomicU32, &AtomicU32) {
        let at = AT_SLOTS + slot as usize * 16 + 8;
        // SAFETY: as `counter`.
        unsafe {
            (
                &*(self.map.as_ptr().add(at) as *const AtomicU32),
                &*(self.map.as_ptr().add(at + 4) as *const AtomicU32),
            )
        }
    }

    fn slot_ptr(&self, slot: u32) -> *mut u8 {
        // SAFETY: the slot lies inside the mapping, as `open` and `create` checked.
        unsafe {
            self.map
                .as_ptr()
                .add(HEADER + slot as usize * self.capacity) as *mut u8
        }
    }

    /// Paints a frame into `slot` from rows `stride` bytes apart (the helper does this); false where it doesn't fit.
    pub fn paint(&self, slot: u32, width: u32, height: u32, pixels: &[u8], stride: usize) -> bool {
        let row = width as usize * 4;
        if slot >= SLOTS
            || !self.fits(width, height)
            || stride < row
            || pixels.len() < stride * (height as usize).saturating_sub(1) + row
        {
            return false;
        }
        let counter = self.counter(slot);
        let at = counter.load(Ordering::Relaxed);
        counter.store(at | 1, Ordering::Relaxed);
        fence(Ordering::Release);
        let to = self.slot_ptr(slot);
        for y in 0..height as usize {
            // SAFETY: `fits` checked the slot holds `height` rows of `row` bytes, and the source was checked above.
            unsafe {
                std::ptr::copy_nonoverlapping(pixels.as_ptr().add(y * stride), to.add(y * row), row)
            };
        }
        let (w, h) = self.size(slot);
        w.store(width, Ordering::Relaxed);
        h.store(height, Ordering::Relaxed);
        counter.store((at | 1) + 1, Ordering::Release);
        true
    }

    /// Copies the frame in `slot` out (the window does this): its width, height and pixels, or none where it was being
    /// painted as it was read, which the next frame's line makes good.
    pub fn read(&self, slot: u32) -> Option<(u32, u32, Vec<u8>)> {
        if slot >= SLOTS {
            return None;
        }
        let counter = self.counter(slot);
        let before = counter.load(Ordering::Acquire);
        if before & 1 == 1 || before == 0 {
            return None;
        }
        let (w, h) = self.size(slot);
        let (width, height) = (w.load(Ordering::Relaxed), h.load(Ordering::Relaxed));
        if !self.fits(width, height) {
            return None;
        }
        let len = bytes_for(width, height);
        let mut out = vec![0u8; len];
        // SAFETY: `fits` checked the slot holds `len` bytes.
        unsafe { std::ptr::copy_nonoverlapping(self.slot_ptr(slot), out.as_mut_ptr(), len) };
        fence(Ordering::Acquire);
        (counter.load(Ordering::Relaxed) == before).then_some((width, height, out))
    }

    /// Removes the mapping's file (the window does this as the page closes); the mapping lasts while either end holds it.
    pub fn remove(&self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Lays a popup Chromium painted apart (a `<select>`'s list, `PET_POPUP`) over the page's own frame, at `x`, `y` in
/// the frame's pixels, cut where it runs past the frame's edge.
#[allow(clippy::too_many_arguments)]
pub fn composite(
    base: &mut [u8],
    width: u32,
    height: u32,
    top: &[u8],
    top_width: u32,
    top_height: u32,
    x: i32,
    y: i32,
) {
    let (width, height) = (width as i32, height as i32);
    for row in 0..top_height as i32 {
        let to_y = y + row;
        if to_y < 0 || to_y >= height {
            continue;
        }
        let from_x = (-x).max(0);
        let to_x = x.max(0);
        let count = (top_width as i32 - from_x).min(width - to_x);
        if count <= 0 {
            continue;
        }
        let from = (row * top_width as i32 + from_x) as usize * 4;
        let to = (to_y * width + to_x) as usize * 4;
        let bytes = count as usize * 4;
        if from + bytes <= top.len() && to + bytes <= base.len() {
            base[to..to + bytes].copy_from_slice(&top[from..from + bytes]);
        }
    }
}

/// Lays a picture over the page's own frame where it is dragged, at `at` in the frame's pixels: what it covers shows
/// through it by its alpha, which its colour is multiplied by already. Sizes are width and height.
pub fn blend(base: &mut [u8], size: (u32, u32), top: &[u8], top_size: (u32, u32), at: (i32, i32)) {
    let (width, height) = (size.0 as i32, size.1 as i32);
    for row in 0..top_size.1 as i32 {
        for column in 0..top_size.0 as i32 {
            let (x, y) = (at.0 + column, at.1 + row);
            if x < 0 || y < 0 || x >= width || y >= height {
                continue;
            }
            let from = (row * top_size.0 as i32 + column) as usize * 4;
            let to = (y * width + x) as usize * 4;
            let (Some(over), Some(under)) = (top.get(from..from + 4), base.get_mut(to..to + 4))
            else {
                continue;
            };
            let shows = 255 - u16::from(over[3]);
            for (under, over) in under.iter_mut().zip(over) {
                let through = (u16::from(*under) * shows + 127) / 255;
                *under = (through + u16::from(*over)).min(255) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        folder(&format!("test-{}", std::process::id())).join(name)
    }

    #[test]
    fn only_what_the_helper_wrote_is_dragged_out() {
        let own = dragged_folder(12).join("3").join("chart.png");
        assert!(is_dragged(&own));
        for other in [
            "/home/sam/.ssh/id_ed25519".into(),
            std::env::temp_dir().join("chart.png"),
            dragged_folder(12).join("../../home/sam/.ssh/id_ed25519"),
        ] {
            assert!(!is_dragged(&other), "{}", other.display());
        }
    }

    #[test]
    fn a_dragged_picture_shows_what_it_covers_by_its_alpha_and_is_cut_at_the_edge() {
        let mut base = [200u8, 100, 0, 255].repeat(4);
        // One pixel clear, one half white, one whole blue; the last past the frame's edge.
        let top = [[0, 0, 0, 0], [128, 128, 128, 128], [255, 0, 0, 255]].concat();
        blend(&mut base, (2, 2), &top, (3, 1), (0, 1));
        assert_eq!(
            base[..8],
            [200, 100, 0, 255, 200, 100, 0, 255],
            "the row above"
        );
        assert_eq!(base[8..12], [200, 100, 0, 255], "clear");
        assert_eq!(base[12..16], [228, 178, 128, 255], "half white");
        blend(&mut base, (2, 2), &top, (3, 1), (-2, -1));
        blend(&mut base, (2, 2), &top, (3, 1), (-2, 0));
        assert_eq!(base[..4], [255, 0, 0, 255], "cut on the left");
    }

    #[test]
    fn a_run_clears_what_those_that_ended_left_and_nothing_of_one_that_runs() {
        let all = std::env::temp_dir().join(format!("althar-runs-{}", std::process::id()));
        let named = |name: &str| all.join(name);
        let mine = named("althar-web-1");
        let _mine = hold(&mine).unwrap();
        assert!(hold(&mine).is_err(), "held twice");
        let runs = hold(&named("althar-web-2")).unwrap();
        // One that crashed, its page's pictures still there, and a folder that is no run's.
        drop(hold(&named("althar-web-3")).unwrap());
        std::fs::write(named("althar-web-3").join("page-1-0"), "what it showed").unwrap();
        std::fs::create_dir_all(named("althar-web-other")).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&mine).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700, "the person's alone");
        }
        sweep(&mine);
        let left = |name: &str| named(name).exists();
        assert!(left("althar-web-1") && left("althar-web-2") && left("althar-web-other"));
        assert!(!left("althar-web-3"));
        // Taken up again by a run of the same name.
        drop(runs);
        assert!(hold(&named("althar-web-2")).is_ok());
        let _ = std::fs::remove_dir_all(all);
    }

    #[test]
    fn a_frame_painted_at_one_end_is_read_at_the_other() {
        let path = temp("one");
        let window = Frames::create(&path, bytes_for(4, 3)).unwrap();
        let helper = Frames::open(&path).unwrap();
        assert_eq!(window.read(0), None, "nothing painted yet");
        // Rows of 4 pixels with 8 bytes of padding each, as CEF may hand them.
        let stride = 4 * 4 + 8;
        let pixels: Vec<u8> = (0..stride * 3).map(|i| i as u8).collect();
        assert!(helper.paint(1, 4, 3, &pixels, stride));
        let (width, height, read) = window.read(1).unwrap();
        assert_eq!((width, height), (4, 3));
        assert_eq!(&read[0..16], &pixels[0..16]);
        assert_eq!(&read[16..32], &pixels[stride..stride + 16]);
        window.remove();
    }

    #[test]
    fn a_closed_page_s_file_is_removed_at_once_while_either_end_still_holds_its_mapping() {
        let path = temp("gone");
        let window = Frames::create(&path, bytes_for(2, 2)).unwrap();
        let helper = Frames::open(&path).unwrap();
        // On Windows too, where a mapped file once couldn't be removed: nothing is left in the temporary folder.
        window.remove();
        assert!(!path.exists());
        // And the mapping lasts: a frame the helper was still painting is read, not torn.
        let pixels = vec![9u8; bytes_for(2, 2)];
        assert!(helper.paint(0, 2, 2, &pixels, 8));
        assert_eq!(window.read(0), Some((2, 2, pixels)));
    }

    #[test]
    fn a_frame_too_large_is_refused_and_a_foreign_file_is_not_read() {
        let path = temp("two");
        let window = Frames::create(&path, bytes_for(2, 2)).unwrap();
        assert!(!window.paint(0, 3, 3, &[0; 36], 12));
        assert!(!window.paint(2, 1, 1, &[0; 4], 4), "no third slot");
        window.remove();
        let foreign = temp("foreign");
        std::fs::write(&foreign, vec![1u8; HEADER * 2]).unwrap();
        assert!(Frames::open(&foreign).is_err());
        let _ = std::fs::remove_file(foreign);
    }

    #[test]
    fn a_popup_is_laid_over_the_frame_and_cut_at_its_edge() {
        // A 3 by 2 frame of zeros, and a 2 by 2 popup of ones laid at (2, 1): one pixel of it fits.
        let mut base = vec![0u8; 3 * 2 * 4];
        composite(&mut base, 3, 2, &[1u8; 2 * 2 * 4], 2, 2, 2, 1);
        let lit: Vec<usize> = (0..6).filter(|pixel| base[pixel * 4] == 1).collect();
        assert_eq!(lit, [5]);
        // Laid above and left of the frame: only what overlaps it is drawn.
        let mut base = vec![0u8; 3 * 2 * 4];
        composite(&mut base, 3, 2, &[1u8; 2 * 2 * 4], 2, 2, -1, -1);
        let lit: Vec<usize> = (0..6).filter(|pixel| base[pixel * 4] == 1).collect();
        assert_eq!(lit, [0]);
    }

    #[test]
    fn a_read_that_races_a_paint_is_dropped() {
        let path = temp("three");
        let window = Frames::create(&path, bytes_for(1, 1)).unwrap();
        assert!(window.paint(0, 1, 1, &[1, 2, 3, 4], 4));
        // A paint under way leaves the counter odd.
        let counter = window.counter(0);
        let at = counter.load(Ordering::Relaxed);
        counter.store(at | 1, Ordering::Relaxed);
        assert_eq!(window.read(0), None);
        counter.store(at + 2, Ordering::Relaxed);
        assert_eq!(window.read(0).map(|(_, _, p)| p), Some(vec![1, 2, 3, 4]));
        window.remove();
    }

    #[cfg(unix)]
    #[test]
    fn what_a_page_shows_is_the_persons_own_to_read() {
        use std::os::unix::fs::PermissionsExt as _;
        let folder = std::env::temp_dir().join(format!("althar-frames-own-{}", std::process::id()));
        // One made with the usual permissions, as by a version before, is closed to others.
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("page-1-0");
        std::fs::write(&path, "what another left").unwrap();
        let made = Frames::create(&path, 64).unwrap();
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&folder), mode(&path)), (0o700, 0o600));
        drop(made);
        // Another's folder, or a link to one, is never written in.
        let link = folder.with_extension("link");
        std::os::unix::fs::symlink(&folder, &link).unwrap();
        assert!(own_folder(&link).is_err());
        let _ = std::fs::remove_file(&link);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[cfg(unix)]
    #[test]
    fn frames_with_no_room_for_them_are_refused_rather_than_ending_who_writes_them() {
        let folder = std::env::temp_dir().join(format!("althar-frames-{}", std::process::id()));
        let path = folder.join("frames");
        std::fs::create_dir_all(&folder).unwrap();
        let room = room_beside(&folder).unwrap() as usize;
        let refused = Frames::create(&path, room).err().map(|why| why.kind());
        assert_eq!(refused, Some(io::ErrorKind::StorageFull));
        assert!(!path.exists());
        assert!(Frames::create(&path, 4096).is_ok());
        let _ = std::fs::remove_dir_all(&folder);
    }
}
