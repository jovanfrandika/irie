//! Keeping irie's own player alive: when to check on it or start it again
//! (after the computer slept, or when it stops answering), and a small note
//! on disk that tells `irie play` in another terminal which device it is.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// A pause this long between one-second ticks means the computer slept.
pub const NAP: Duration = Duration::from_secs(15);
/// After a sleep this long Spotify has let go of the player, even when it
/// still lists it.
pub const LONG_SLEEP: Duration = Duration::from_secs(5 * 60);
/// Time for the network to come back, and for the player to recover by itself.
const SETTLE: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Task {
    /// Ask Spotify whether it still knows the player.
    Check,
    /// Start it again, unless it's heard playing.
    RestartIfQuiet,
    Restart,
}

/// What to do about the player next, and when.
#[derive(Debug, Default)]
pub struct Watch {
    due: Option<(Instant, Task)>,
    /// Starts since it was last ready.
    tries: u32,
    pub ever_ready: bool,
    /// Trying again won't help (no Premium, no DRM).
    pub hopeless: bool,
    pub woke_at: Option<Instant>,
    /// The page last said music started.
    pub started_at: Option<Instant>,
    /// The device ID it had before it was started again.
    pub old_id: Option<String>,
    /// It was the active device (or nothing was) when it went away.
    pub was_ours: bool,
}

impl Watch {
    /// Plan `task`, keeping whatever is due sooner.
    fn plan(&mut self, wait: Duration, task: Task) {
        let at = Instant::now() + wait;
        if self.due.is_none_or(|(t, _)| at < t) {
            self.due = Some((at, task));
        }
    }

    /// The player was started: give it time to get ready, longer each try.
    pub fn starting(&mut self) {
        let secs = [45, 60, 120][self.tries.min(2) as usize];
        self.tries += 1;
        self.due = Some((Instant::now() + Duration::from_secs(secs), Task::Restart));
    }

    pub fn ready(&mut self) {
        self.due = None;
        self.tries = 0;
        self.ever_ready = true;
    }

    /// The computer slept for about `gap`.
    pub fn woke(&mut self, gap: Duration) {
        self.woke_at = Some(Instant::now());
        self.plan(
            SETTLE,
            if gap >= LONG_SLEEP {
                Task::RestartIfQuiet
            } else {
                Task::Check
            },
        );
    }

    /// The player lost Spotify; it usually reconnects by itself.
    pub fn offline(&mut self) {
        self.plan(Duration::from_secs(30), Task::Restart);
    }

    /// The helper process ended.
    pub fn exited(&mut self) {
        let secs = [1, 5, 15, 60][self.tries.min(3) as usize];
        self.due = Some((Instant::now() + Duration::from_secs(secs), Task::Restart));
    }

    pub fn restart_now(&mut self) {
        self.plan(Duration::ZERO, Task::Restart);
    }

    pub fn check_again(&mut self) {
        self.plan(Duration::from_secs(15), Task::Check);
    }

    /// The task that's due, if any.
    pub fn take_due(&mut self) -> Option<Task> {
        let (at, task) = self.due?;
        if self.hopeless || Instant::now() < at {
            return None;
        }
        self.due = None;
        Some(task)
    }

    /// Music started after the computer woke up, so the player works.
    pub fn started_since_wake(&self) -> bool {
        matches!((self.started_at, self.woke_at), (Some(s), Some(w)) if s > w)
    }
}

/// `player.json`: the running irie and its player's device ID.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub pid: u32,
    /// `None` while the player is starting.
    pub device_id: Option<String>,
}

impl Note {
    #[cfg(test)]
    pub fn write(file: &Path, device_id: Option<&str>) {
        Self::write_as(file, std::process::id(), device_id);
    }

    fn write_as(file: &Path, pid: u32, device_id: Option<&str>) {
        let note = Note {
            pid,
            device_id: device_id.map(String::from),
        };
        let tmp = file.with_extension("json.tmp");
        let saved = serde_json::to_vec(&note)
            .map_err(std::io::Error::from)
            .and_then(|b| std::fs::write(&tmp, b))
            .and_then(|()| std::fs::rename(&tmp, file));
        if let Err(e) = saved {
            log::warn!("player note: {e}");
        }
    }

    /// The note of an irie that's still running.
    pub fn read(file: &Path) -> Option<Self> {
        let note: Note = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
        alive(note.pid).then_some(note)
    }

    /// Take the note away when irie quits, unless another irie wrote it.
    pub fn remove(file: &Path) {
        if Note::read(file).is_some_and(|n| n.pid == std::process::id()) {
            let _ = std::fs::remove_file(file);
        }
    }
}

#[cfg(unix)]
fn alive(pid: u32) -> bool {
    // SAFETY: signal 0 only asks whether the process exists.
    pid > 0 && unsafe { libc::kill(pid as i32, 0) } == 0
}

#[cfg(not(unix))]
fn alive(_pid: u32) -> bool {
    true
}

/// One irie per computer runs a player; the others are remotes for it. The
/// one that does holds a lock, which the system lets go of however it ends.
/// Another takes over by writing its own note, and the holder makes way.
#[derive(Debug)]
pub struct Seat {
    note: PathBuf,
    pid: u32,
    lock: Option<std::fs::File>,
    /// Ticks the lock was free although another irie's note is still there.
    free_for: u32,
}

impl Seat {
    pub fn new(note: PathBuf) -> Self {
        Self {
            note,
            pid: std::process::id(),
            lock: None,
            free_for: 0,
        }
    }

    pub fn held(&self) -> bool {
        self.lock.is_some()
    }

    /// Take the lock if nobody has it.
    pub fn take(&mut self) -> bool {
        if self.lock.is_some() {
            return true;
        }
        let file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.note.with_extension("lock"));
        match file.map(|f| (f.try_lock(), f)) {
            Ok((Ok(()), f)) => self.lock = Some(f),
            Ok((Err(std::fs::TryLockError::WouldBlock), _)) => {}
            // No locks on this disk: better two players than none.
            Ok((Err(std::fs::TryLockError::Error(e)), f)) => {
                log::warn!("player lock: {e}");
                self.lock = Some(f);
            }
            Err(e) => log::warn!("player lock: {e}"),
        }
        self.held()
    }

    /// As a remote, every second: take over if the irie with the player is
    /// gone, but leave the lock to one that's just taking over.
    pub fn take_if_left(&mut self) -> bool {
        if !self.take() {
            self.free_for = 0;
            return false;
        }
        self.free_for += 1;
        if self.other().is_some() && self.free_for < 10 {
            self.lock = None;
        }
        self.held()
    }

    /// The other irie that has the player, or is taking it.
    pub fn other(&self) -> Option<Note> {
        Note::read(&self.note).filter(|n| n.pid != self.pid)
    }

    pub fn write(&self, device_id: Option<&str>) {
        Note::write_as(&self.note, self.pid, device_id);
    }

    /// Let the other one have it.
    pub fn give_up(&mut self) {
        self.lock = None;
        self.free_for = 0;
    }

    pub fn note_file(&self) -> &Path {
        &self.note
    }
}

fn restart_file(note: &Path) -> PathBuf {
    note.with_extension("restart")
}

/// From the CLI: ask the running irie to start its player again, because
/// Spotify doesn't know `device_id` anymore.
pub fn ask_restart(note: &Path, device_id: &str) {
    let _ = std::fs::write(restart_file(note), device_id);
}

/// The device ID someone asked to restart, once.
pub fn restart_asked(note: &Path) -> Option<String> {
    let file = restart_file(note);
    let id = std::fs::read_to_string(&file).ok()?;
    let _ = std::fs::remove_file(&file);
    Some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_by_length_of_sleep() {
        let mut w = Watch::default();
        w.woke(Duration::from_secs(60));
        assert_eq!(w.due.unwrap().1, Task::Check);
        let mut w = Watch::default();
        w.woke(Duration::from_secs(3600));
        assert_eq!(w.due.unwrap().1, Task::RestartIfQuiet);
        // Not yet: the network needs a moment.
        assert_eq!(w.take_due(), None);
        // It reconnected by itself.
        w.ready();
        assert!(w.due.is_none());
    }

    #[test]
    fn keeps_the_sooner_task_and_gives_up_when_hopeless() {
        let mut w = Watch::default();
        w.starting();
        w.restart_now();
        w.offline();
        assert_eq!(w.take_due(), Some(Task::Restart));
        assert_eq!(w.take_due(), None);
        w.restart_now();
        w.hopeless = true;
        assert_eq!(w.take_due(), None);
    }

    #[cfg(unix)]
    #[test]
    fn one_player_at_a_time() {
        let dir = std::env::temp_dir().join(format!("irie-seat-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("player.json");
        let mut a = Seat::new(file.clone());
        let mut b = Seat::new(file.clone());
        // Another process that's alive.
        b.pid = std::os::unix::process::parent_id();
        assert!(a.take());
        a.write(Some("a"));
        assert!(!b.take() && !b.take_if_left());
        assert_eq!(b.other().unwrap().device_id.as_deref(), Some("a"));
        assert_eq!(a.other(), None);
        // b takes over: a sees it and makes way, without grabbing it back.
        b.write(Some("b"));
        assert!(a.other().is_some());
        a.give_up();
        assert!(!a.take_if_left());
        assert!(b.take());
        assert!(!a.take_if_left());
        // b quits, or crashes.
        b.give_up();
        std::fs::remove_file(&file).unwrap();
        assert!(a.take_if_left());
        a.give_up();
        // A note left behind whose process number is someone else's now.
        b.write(Some("b"));
        assert_eq!((0..20).position(|_| a.take_if_left()), Some(9));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn notes_who_is_running() {
        let dir = std::env::temp_dir().join(format!("irie-note-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("player.json");
        assert_eq!(Note::read(&file), None);
        Note::write(&file, Some("abc"));
        assert_eq!(Note::read(&file).unwrap().device_id.as_deref(), Some("abc"));
        ask_restart(&file, "abc");
        assert_eq!(restart_asked(&file).as_deref(), Some("abc"));
        assert_eq!(restart_asked(&file), None);
        Note::remove(&file);
        assert!(!file.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
