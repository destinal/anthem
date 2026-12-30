//! Which of Anathema's releases the set-up is of: the stable ones, or the previews of the next version. A channel is an
//! address and a key of its own: what one key signed is refused in the other channel, so whoever publishes previews can
//! never publish something that Stable takes. Each has its folder (`<work>/release`, `<work>/experimental`), so both can
//! be set up side by side and choosing one deletes nothing of the other.
//!
//!   <work>/channel      the chosen channel's id; without the file it is Stable

use super::{home, installer_image, parts, state, test_setting};
use crate::setup;
use crate::{paths, versions::Version};
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    Stable,
    Experimental,
}
use Channel::*;

pub const ALL: [Channel; 2] = [Stable, Experimental];

/// The public half of the key Anathema signs its releases with (crates/anathema-flash, sums.rs; MIT).
const STABLE_KEY: &str = "bo++Osqea+ROdaIokT0764V8K63te7v+SF35kVCUTZw=";
/// The public half of the key the previews are signed with. None: there is no such key yet, and the channel can't be chosen.
/// Never Anathema's own: a preview has to stay a preview, whatever its release page says.
const EXPERIMENTAL_KEY: Option<&str> = None;

/// (measured: docs/DESIGN.md)
const SELF_BUILT: &str = "No signed preview has been published yet, so 0.2.0 is built on this PC from its source code: 1 to 2 hours longer than Stable, 12 GB more disk space during set-up. It needs build tools (named below if any is missing) and, in addition, your acceptance of Apple's licence for the macOS SDK.";

thread_local!(static MEANT: Cell<Option<Channel>> = const { Cell::new(None) });
static FIXED: OnceLock<Channel> = OnceLock::new();

fn file() -> PathBuf {
    paths::work().join("channel")
}

/// The channel that is meant: `with`'s, else the one this process was started for (`fix`), else the chosen one.
pub fn now() -> Channel {
    MEANT.with(Cell::get).or_else(|| FIXED.get().copied()).unwrap_or_else(chosen)
}

pub fn chosen() -> Channel {
    std::fs::read_to_string(file()).ok().and_then(|t| Channel::named(t.trim()).ok()).unwrap_or(Stable)
}

/// A set-up's process stays with the channel it was started for, whatever is chosen while it runs.
pub fn fix(c: Channel) {
    let _ = FIXED.set(c);
}

impl Channel {
    pub fn id(self) -> &'static str {
        if self == Stable { "stable" } else { "experimental" }
    }

    pub fn name(self) -> &'static str {
        if self == Stable { "Stable" } else { "Experimental" }
    }

    pub fn named(word: &str) -> Result<Channel> {
        ALL.into_iter().find(|c| c.id() == word).with_context(|| format!("there is no channel \"{word}\"; there are: stable, experimental"))
    }

    /// What stands for it where the others have a build of macOS, and its folder's name. (Stable's is from before there
    /// was a choice.)
    pub fn build(self) -> &'static str {
        if self == Stable { super::BUILD } else { "experimental" }
    }

    pub fn of_build(build: &str) -> Option<Channel> {
        ALL.into_iter().find(|c| c.build() == build)
    }

    /// The channel whose folder this file is in.
    pub fn of_file(file: &Path) -> Option<Channel> {
        let whole = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        let file = whole(file);
        ALL.into_iter().find(|c| file.starts_with(whole(&c.version().home())))
    }

    pub fn version(self) -> Version {
        Version { build: self.build().into(), known: None }
    }

    /// `f`, with everything of this module's parent meaning this channel.
    pub fn with<T>(self, f: impl FnOnce() -> T) -> T {
        struct Back(Option<Channel>);
        impl Drop for Back {
            fn drop(&mut self) {
                MEANT.with(|m| m.set(self.0));
            }
        }
        let _back = Back(MEANT.with(|m| m.replace(Some(self))));
        f()
    }

    pub fn about(self) -> &'static str {
        match self {
            Stable => "Anathema's final releases (github.com/summythq/anathema).",
            Experimental if self.self_built() => "Anathema 0.2.0, the next version, built on this PC from the fork it is developed in (github.com/destinal/anathema).",
            Experimental => "Previews of Anathema 0.2.0, the next version, from the fork it is developed in (github.com/destinal/anathema).",
        }
    }

    /// Said before it is chosen, in the window and on the command line.
    pub fn warning(self) -> Option<&'static str> {
        (self == Experimental).then_some(
            "A preview is less tested than a release: macOS can panic, fail to boot after an update, or lose data. Its system disk is set up \
             separately and needs its own disk space. Virtual machines stay with the channel they were created from.",
        )
    }

    pub(super) fn releases(self) -> &'static str {
        if self == Stable { "https://api.github.com/repos/summythq/anathema/releases?per_page=100" } else { "https://api.github.com/repos/destinal/anathema/releases?per_page=100" }
    }

    pub(super) fn downloads(self) -> &'static str {
        if self == Stable { "https://github.com/summythq/anathema/releases/download" } else { "https://github.com/destinal/anathema/releases/download" }
    }

    /// The key its releases are checked with, and no other. A debug build takes a test key from the environment, one for
    /// each channel, as Anathema's own tool does.
    pub(super) fn key(self) -> Option<String> {
        test_setting(if self == Stable { "ANTHEM_RELEASE_TEST_KEY" } else { "ANTHEM_PREVIEW_TEST_KEY" })
            .or_else(|| if self == Stable { Some(STABLE_KEY) } else { EXPERIMENTAL_KEY }.map(str::to_string))
    }

    /// A folder with a release's files, for our own tests.
    pub(super) fn folder(self) -> Option<String> {
        test_setting(if self == Stable { "ANTHEM_RELEASE_FROM" } else { "ANTHEM_PREVIEW_FROM" })
    }

    /// No preview can be verified, so the next version is built on this computer from its source text (parts.rs).
    pub fn self_built(self) -> bool {
        self == Experimental && self.key().is_none()
    }

    /// Whose installer is fetched. A build takes the companion app and the licence texts from a release: without a preview,
    /// from the final one.
    pub(super) fn source(self) -> Channel {
        if self.self_built() { Stable } else { self }
    }

    /// Said in the channel's row where it is built here. None: it is downloaded.
    pub fn note(self) -> Option<&'static str> {
        self.self_built().then_some(SELF_BUILT)
    }

    /// A version's numbers, for the newest of them; None: not one this channel takes. A preview is "0.2.0-preview.3", and
    /// comes before the "0.2.0" it is a preview of. Stable takes no preview, not even a signed one.
    pub(super) fn order(self, version: &str) -> Option<[u32; 4]> {
        let number = |n: &str| if (1..=4).contains(&n.len()) && n.bytes().all(|c| c.is_ascii_digit()) { n.parse().ok() } else { None };
        let (v, preview) = match version.split_once("-preview.") {
            Some((v, n)) if self == Experimental => (v, number(n)?),
            Some(_) => return None,
            None => (version, u32::MAX),
        };
        let mut p = v.split('.').map(number);
        let all = [p.next()??, p.next()??, p.next()??, preview];
        p.next().is_none().then_some(all)
    }

    /// The newest installer among GitHub's releases. Drafts never, and what GitHub calls a preview in Experimental only.
    pub(super) fn newest(self, all: &Value) -> Option<String> {
        all.as_array()?
            .iter()
            .filter(|r| r["draft"] != true && (r["prerelease"] != true || self == Experimental))
            .filter_map(|r| r["tag_name"].as_str()?.strip_prefix("installer-v"))
            .filter_map(|v| Some((self.order(v)?, v)))
            .max()
            .map(|(_, v)| v.to_string())
    }

    fn json(self) -> Value {
        self.with(|| {
            let (s, installed) = (state(), super::disk().is_some());
            // (what was built here has the installer of a release, and a version of its own)
            let built = parts::commit_of(s["made_with"].as_str().unwrap_or("")).is_some();
            let release = if built { s["built_version"].clone() } else if self.self_built() && !installed { Value::Null } else { s["version"].clone() };
            json!({"id": self.id(), "name": self.name(), "about": self.about(), "warning": self.warning(), "release": release, "installed": installed,
                "folder": home(), "available": true, "why_not": null, "how": if self.self_built() { "build" } else { "release" }, "note": self.note()})
        })
    }
}

/// {"chosen", "channels": [..]}: the choice for a window.
pub fn describe() -> Value {
    json!({"chosen": now().id(), "channels": ALL.map(Channel::json)})
}

/// From now on set-up, and `system=desktop` where no version is named, mean this channel.
pub fn choose(c: Channel) -> Result<()> {
    if c == chosen() {
        return Ok(());
    }
    if let Some(r) = setup::running_any() {
        bail!("a set-up of {} is running: stop it first, then choose the channel", r.label());
    }
    std::fs::create_dir_all(paths::work())?;
    let new = paths::work().join("channel.new");
    std::fs::write(&new, format!("{}\n", c.id()))?;
    Ok(std::fs::rename(new, file())?)
}

/// The channel whose system disk this is.
pub fn of_disk(disk: &Path) -> Option<Channel> {
    let whole = std::fs::canonicalize(disk).ok()?;
    ALL.into_iter().find(|c| c.with(super::disk).is_some_and(|d| std::fs::canonicalize(d).ok().as_ref() == Some(&whole)))
}

/// The installer image a machine is installed from by hand, once the one it was made with is gone: the same channel's now.
pub fn installer_like(gone: &Path) -> Option<PathBuf> {
    Channel::of_file(gone).unwrap_or(Stable).with(installer_image)
}
