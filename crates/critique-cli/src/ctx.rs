//! Invocation context shared by the commands, and the state files.

use crate::args::{CliError, Result, err};
use crate::config::{self, Settings};
use crate::host::{Host, Instant};
use crate::paths;
use critique_core::agent::SessionSnapshot;
use critique_core::refmap::{self, ReferenceMap};
use critique_core::review::ReviewItem;
use std::io::Write;

/// Everything a command needs: host, settings and output streams.
pub struct Ctx<'a> {
    /// System access.
    pub host: &'a dyn Host,
    /// Global options.
    pub settings: Settings,
    /// Standard output.
    pub out: &'a mut dyn Write,
    /// Standard error.
    pub errw: &'a mut dyn Write,
    /// Cache of [`Ctx::project_root`].
    pub root: std::cell::OnceCell<std::path::PathBuf>,
}

impl Ctx<'_> {
    /// Writes to stdout.
    pub fn print(&mut self, text: &str) {
        let _ = self.out.write_all(text.as_bytes());
    }

    /// Program name for messages.
    pub fn program(&self) -> &'static str {
        config::program(self.host)
    }

    /// `cwd`-relative `/` path of `file`.
    pub fn rel(&self, file: &str) -> String {
        paths::relative_to(&self.host.cwd(), file)
    }

    /// Session snapshot path.
    pub fn session_path(&self) -> String {
        config::file_in(
            &config::state_dir(self.host, &self.settings),
            config::SESSION_FILE,
        )
    }

    /// Whether a session is active.
    pub fn has_session(&self) -> bool {
        self.host.exists(&self.session_path())
    }

    /// Reads the session snapshot.
    pub fn read_session(&self) -> Result<SessionSnapshot> {
        let path = self.session_path();
        if !self.host.exists(&path) {
            return err(format!(
                "No agent session snapshot found at {path}. Run {} session start first.",
                self.program()
            ));
        }
        let text = self.host.read_to_string(&path)?;
        let snapshot: SessionSnapshot = serde_json::from_str(&text)
            .map_err(|e| CliError(format!("Invalid agent session snapshot {path}: {e}")))?;
        Ok(self.session_paths(snapshot, |p| self.rel(&self.resolve_map_path(p))))
    }

    /// Writes the session snapshot. Its paths (cwd-relative or absolute in
    /// memory) are stored relative to [`Self::project_root`], like the
    /// reference map, so that session commands work from any directory;
    /// [`Self::read_session`] turns them back into cwd-relative paths.
    pub fn write_session(&self, snapshot: &SessionSnapshot) -> Result<()> {
        let stored = self.session_paths(snapshot.clone(), |p| self.map_path(p));
        let dir = config::state_dir(self.host, &self.settings);
        self.host.create_dir_all(&paths::slashes(&dir))?;
        let mut text = serde_json::to_string_pretty(&stored).unwrap_or_default();
        text.push('\n');
        self.host.write(&self.session_path(), &text)?;
        Ok(())
    }

    fn session_paths(
        &self,
        mut snapshot: SessionSnapshot,
        convert: impl Fn(&str) -> String,
    ) -> SessionSnapshot {
        for f in &mut snapshot.files {
            f.path = convert(&f.path);
        }
        for i in &mut snapshot.items {
            i.file = convert(&i.file);
        }
        snapshot
    }

    /// Whether `a` and `b` (cwd-relative or absolute) name the same file.
    pub fn same_file(&self, a: &str, b: &str) -> bool {
        self.map_path(a) == self.map_path(b)
    }

    /// Reads a text file.
    pub fn read_file(&self, file: &str) -> Result<String> {
        self.host
            .read_to_string(file)
            .map_err(|e| CliError(format!("{file}: {e}")))
    }

    pub(crate) fn read_map(&self) -> Result<ReferenceMap> {
        let path = config::file_in(
            &config::state_dir(self.host, &self.settings),
            config::MAP_FILE,
        );
        if !self.host.exists(&path) {
            return Ok(ReferenceMap::default());
        }
        let text = self.host.read_to_string(&path)?;
        ReferenceMap::parse(&text)
            .map_err(|e| CliError(format!("Invalid reference map {path}: {e}")))
    }

    pub(crate) fn write_map(&self, map: &ReferenceMap) -> Result<()> {
        let dir = config::state_dir(self.host, &self.settings);
        self.host.create_dir_all(&paths::slashes(&dir))?;
        self.host
            .write(&config::file_in(&dir, config::MAP_FILE), &map.to_json())?;
        Ok(())
    }

    /// The clock of every command: see [`now`].
    pub fn now(&self) -> Result<Instant> {
        now(self.host)
    }

    /// Directory the reference-map paths (and the paths ids hash) are
    /// relative to, so that ids do not depend on the cwd: the Git root, else
    /// the folder holding the state directory (the cwd for the default one).
    pub fn project_root(&self) -> std::path::PathBuf {
        self.root
            .get_or_init(|| {
                let cwd = self.host.cwd();
                let dir = config::git_root(self.host).unwrap_or_else(|| {
                    let state =
                        paths::normalize(&cwd.join(config::state_dir(self.host, &self.settings)));
                    state
                        .parent()
                        .map_or(cwd.clone(), std::path::Path::to_path_buf)
                });
                paths::normalize(&dir)
            })
            .clone()
    }

    /// `file` (cwd-relative or absolute) as the reference map names it:
    /// relative to [`Self::project_root`].
    pub fn map_path(&self, file: &str) -> String {
        let absolute = paths::normalize(&self.host.cwd().join(file));
        paths::relative_to(&self.project_root(), &paths::slashes(&absolute))
    }

    /// Path the host resolves for a reference-map path.
    pub fn resolve_map_path(&self, file: &str) -> String {
        paths::slashes(&paths::normalize(&self.project_root().join(file)))
    }

    /// Persistent ids of `items` of `file` (cwd-relative or absolute), updating the map file.
    /// `complete`: `items` are every item of the file, so the entries of the
    /// file none of them adopts can be marked orphaned.
    pub fn assign_ids(
        &self,
        file: &str,
        text: &str,
        items: &[ReviewItem],
        complete: bool,
    ) -> Result<Vec<String>> {
        if !complete && items.is_empty() {
            return Ok(Vec::new());
        }
        let now = self.now()?.unix_seconds;
        let anns: Vec<_> = items.iter().map(|i| i.ann.clone()).collect();
        let clock = complete.then_some(now);
        let key = self.map_path(file);
        let assigned = refmap::assign_persistent_ids(&key, text, &anns, &self.read_map()?, clock);
        if let Some(map) = assigned.write {
            self.write_map(&self.maintain(map, now)?)?;
        }
        Ok(assigned.ids)
    }

    /// TTL of orphaned map entries in days (0: no automatic purge):
    /// `--ids-ttl`, then `CRITIQUE_IDS_TTL_DAYS`, then 90.
    pub fn ids_ttl_days(&self) -> Result<u64> {
        if let Some(days) = self.settings.ids_ttl_option {
            return Ok(days);
        }
        match self
            .host
            .env("CRITIQUE_IDS_TTL_DAYS")
            .filter(|v| !v.is_empty())
        {
            Some(v) => config::parse_days("CRITIQUE_IDS_TTL_DAYS", &v),
            None => Ok(refmap::DEFAULT_TTL_DAYS),
        }
    }

    /// Upkeep run whenever the map is written: entries of missing files (map
    /// paths resolved from the project root) are
    /// marked orphaned, and orphans older than the TTL are dropped.
    fn maintain(&self, mut map: ReferenceMap, now: u64) -> Result<ReferenceMap> {
        refmap::mark_missing_files(
            &mut map,
            |f| self.host.is_file(&self.resolve_map_path(f)),
            now,
        );
        let ttl = self.ids_ttl_days()?;
        if ttl == 0 {
            return Ok(map);
        }
        Ok(refmap::purge_orphans(&map, now, ttl.saturating_mul(refmap::DAY)).0)
    }

    /// Ids that the display ids of `ids` are shortened over: every id of the
    /// project ([`refmap::project_ids`]), as the VS Code panel does, so both
    /// show the same short id. Read-only; call it after [`Self::assign_ids`].
    pub fn project_ids(&self, ids: &[String]) -> Result<Vec<String>> {
        Ok(refmap::project_ids(&self.read_map()?, ids))
    }
}

/// Now: `CRITIQUE_NOW` (unix seconds, for tests: stamps, session dates,
/// reference-map dates and "today" all follow it) in the local offset of
/// that instant, else the system clock.
pub fn now(host: &dyn Host) -> Result<Instant> {
    match host.env("CRITIQUE_NOW").filter(|v| !v.is_empty()) {
        Some(v) => {
            let unix_seconds: u64 = v
                .parse()
                .map_err(|_| CliError(format!("CRITIQUE_NOW must be unix seconds, got {v}")))?;
            Ok(Instant {
                unix_seconds,
                offset_minutes: host.local_offset_minutes(i64::try_from(unix_seconds).unwrap_or(0)),
                millis: 0,
            })
        }
        None => Ok(host.now()),
    }
}
