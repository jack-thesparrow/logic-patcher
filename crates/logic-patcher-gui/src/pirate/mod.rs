//! Hidden pirate easter egg: engage registry, phrases, presentation-
//! layer status mapping (`mod`), pixel art (`art`), and the chiptune
//! player (`audio`). Entirely cosmetic — nothing here touches
//! patching, state, or the core engine. Pirate Mode shows either in
//! the About window where it was unlocked, or in its own standalone
//! window when opened via the hidden shortcut (see
//! `ui::pirate_view`); audio only ever starts from an explicit unlock
//! action in one of those windows.

pub mod art;
pub mod audio;

pub use art::{
    CHEST_BASE, CHEST_COINS, CHEST_LID, PARROT_A, PARROT_B, SHIP, SKULL, SWORDS, pixel_art,
};
pub use audio::{play_theme, set_volume, stop_theme};

use crate::state::StatusKind;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Whether Pirate Mode is currently on screen (an About window is in
/// Pirate/Unlocking mode). The contextual pirate status messages in the
/// main window follow this, not the merely-ever-unlocked past.
static ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn is_active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

pub fn set_active(active: bool) {
    ACTIVE.store(active, Ordering::Relaxed)
}

/// How many windows currently have Pirate Mode engaged. Playback is a
/// singleton, so the theme and the main window's pirate status text stay
/// on while *any* engaged window is open and only turn off when the last
/// one disengages — closing an unrelated window can never silence a
/// Pirate window that is still on screen (or vice versa).
static ENGAGED_VIEWS: AtomicUsize = AtomicUsize::new(0);

/// Mark one more window as showing Pirate Mode.
pub fn engage() {
    ENGAGED_VIEWS.fetch_add(1, Ordering::SeqCst);
    set_active(true);
}

/// Mark one engaged window as done. When the last one disengages, Pirate
/// Mode deactivates and the chiptune stops. Saturates at zero so a stray
/// extra call can neither underflow nor stop a fresh playback.
pub fn disengage() {
    loop {
        let current = ENGAGED_VIEWS.load(Ordering::SeqCst);
        if current == 0 {
            return;
        }
        if ENGAGED_VIEWS
            .compare_exchange_weak(current, current - 1, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            if current == 1 {
                set_active(false);
                stop_theme();
            }
            return;
        }
    }
}

pub const PARROT_PHRASES: [&str; 4] = [
    "Pieces of eight!",
    "Walk the plank!",
    "Arrr, patch that!",
    "Polly wants a binary!",
];

pub const CAPTAIN_LOGS: [&str; 5] = [
    "Another day, another binary plundered. No bugs were harmed. Probably.",
    "Day 42: The patcher lives. The bugs, unfortunately, do too.",
    "Day 43: Discovered an unpatched binary. A terrible omen.",
    "Day 44: The compiler be angry. We sail anyway.",
    "Day 45: The treasure was found. It was a missing semicolon.",
];

pub const CHEST_MESSAGE: &str =
    "Ye found the developer's buried treasure. Unfortunately, it's just more bugs.";

pub const FORBIDDEN_WARNING: &str =
    "WARNING: YE ARE ABOUT TO PATCH THE UNPATCHABLE. PROCEED, YE BRAVE SOUL?";

pub const FORBIDDEN_OUTCOME: &str =
    "BLESS YE. NOTHING WAS PATCHED. THE CURSE REMAINS. (IT WAS JUST MORE BUGS.)";

pub fn version_treasure() -> String {
    format!(
        "TREASURE FOUND: VERSION {} — PRICELESS, LIKE ALL GOOD BUGS.",
        env!("CARGO_PKG_VERSION")
    )
}

/// Small time-seeded LCG picker; `nonce` is caller-owned mutable state so
/// repeated clicks vary even within the same nanosecond.
pub fn pick_index(len: usize, nonce: &mut u64) -> usize {
    if len == 0 {
        return 0;
    }
    *nonce = nonce
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    let t = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    ((*nonce ^ t) % len as u64) as usize
}

/// Map a status to its Pirate Mode presentation variant by matching on
/// the typed `StatusKind` — never on the status wording, so rewording a
/// status string cannot silently change Pirate Mode behaviour.
/// `current` is passed through untouched for kinds with no pirate line.
pub fn status_message(kind: StatusKind, current: &str, running: bool) -> String {
    if running {
        return "Scrubbing the decks... patching the cargo...".into();
    }
    match kind {
        StatusKind::Cancelled => "Abandon ship! Operation aborted!".into(),
        StatusKind::InvalidInput => "The captain cannot sail without a map!".into(),
        StatusKind::InvalidFile => "This be no treasure map, matey!".into(),
        StatusKind::Error => "Blimey! The Kraken ate the input file!".into(),
        StatusKind::Done => "Arrr! The treasure has been patched!".into(),
        StatusKind::Verified => "Arrr! The treasure be genuine!".into(),
        StatusKind::Ready => "Ready to plunder, Captain!".into(),
        StatusKind::Running | StatusKind::Info => current.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_mapping_covers_the_table() {
        assert_eq!(
            status_message(StatusKind::Running, "Processing…", true),
            "Scrubbing the decks... patching the cargo..."
        );
        assert_eq!(
            status_message(StatusKind::Done, "Done — 3 file(s) patched", false),
            "Arrr! The treasure has been patched!"
        );
        assert_eq!(
            status_message(
                StatusKind::InvalidInput,
                "Error: add at least one file",
                false
            ),
            "The captain cannot sail without a map!"
        );
        assert_eq!(
            status_message(
                StatusKind::InvalidFile,
                "Inspect failed: not a .logic file",
                false
            ),
            "This be no treasure map, matey!"
        );
        assert_eq!(
            status_message(StatusKind::Error, "Verify failed: something broke", false),
            "Blimey! The Kraken ate the input file!"
        );
        assert_eq!(
            status_message(StatusKind::Cancelled, "Cancelled by user", false),
            "Abandon ship! Operation aborted!"
        );
        assert_eq!(
            status_message(StatusKind::Verified, "Verified: a.logic", false),
            "Arrr! The treasure be genuine!"
        );
        assert_eq!(
            status_message(StatusKind::Ready, "Ready", false),
            "Ready to plunder, Captain!"
        );
        // Info text passes through untouched.
        assert_eq!(
            status_message(StatusKind::Info, "Inspected: whatever", false),
            "Inspected: whatever"
        );
    }

    #[test]
    fn audio_controls_do_not_panic() {
        // Exercises the writer-thread lifecycle when a native audio
        // device is available; a silent no-op otherwise (including with
        // the pirate-audio feature disabled). Must never panic or hang.
        play_theme(0.5);
        set_volume(0.3);
        std::thread::sleep(std::time::Duration::from_millis(150));
        stop_theme();
        set_volume(0.9);
        stop_theme();
    }

    #[test]
    fn engage_disengage_keeps_mode_until_last_view_leaves() {
        engage();
        engage();
        assert!(is_active());
        disengage();
        // One engaged view remains: mode (and playback) must stay on.
        assert!(is_active());
        disengage();
        assert!(!is_active());
        // Saturating: an extra disengage neither panics nor goes negative.
        disengage();
        assert!(!is_active());
    }
}
