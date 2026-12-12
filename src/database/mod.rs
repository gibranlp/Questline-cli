// ─────────────────────────────────────────────────────────────────────────────
// database/mod.rs — la capa de acceso a datos, aquí vive toda la magia del SQLite
// ─────────────────────────────────────────────────────────────────────────────

pub mod schema;
pub mod sync_state;

use anyhow::{Context, Result, bail};
use chrono::{DateTime, Datelike, Local, NaiveDate, Timelike, Utc, Weekday};
use rusqlite::{Connection, MAIN_DB, OptionalExtension, params};
use std::path::{Path, PathBuf};
use uuid::Uuid;

use crate::models::{
    Achievement, ClassType, Codex, DailyAdventure, DailyReflection, FocusSession,
    GlobalChronicleEntry, JournalEntry, Milestone, Note, Project, RecurrenceType, Ritual,
    Statistics, Streak, Task, TaskPriority, User, XPEvent, ZenTree,
};

pub struct Database {
    pub conn: Connection,
}

pub struct DatabaseSavepoint<'a> {
    conn: &'a Connection,
    name: &'static str,
    active: bool,
}

impl std::ops::Deref for DatabaseSavepoint<'_> {
    type Target = Connection;
    fn deref(&self) -> &Connection { self.conn }
}

impl DatabaseSavepoint<'_> {
    pub fn commit(mut self) -> rusqlite::Result<()> {
        self.conn.execute_batch(&format!("RELEASE {}", self.name))?;
        self.active = false;
        Ok(())
    }
}

impl Drop for DatabaseSavepoint<'_> {
    fn drop(&mut self) {
        if self.active {
            let _ = self.conn.execute_batch(&format!("ROLLBACK TO {}; RELEASE {}", self.name, self.name));
        }
    }
}

fn sqlite_integrity_ok(path: &Path) -> Result<bool> {
    let connection = Connection::open_with_flags(
        path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let result: String = connection.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    Ok(result == "ok")
}

/// Before the first schema upgrade of the historical default/profile database,
/// preserve a SQLite-consistent snapshot beside it. `Connection::backup` reads
/// through SQLite rather than copying only the main file, so committed WAL pages
/// are included too. An existing verified snapshot is never overwritten.
fn backup_before_schema_upgrade(
    source: &Connection,
    database_path: &Path,
    from_version: i64,
    to_version: i64,
) -> Result<Option<PathBuf>> {
    if from_version >= to_version
        || database_path.file_name().and_then(|name| name.to_str()) != Some("questline.db")
    {
        return Ok(None);
    }
    let has_legacy_data: bool = source.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master
         WHERE type='table' AND name IN ('users', 'projects', 'tasks', 'notes'))",
        [],
        |row| row.get::<_, i32>(0).map(|value| value != 0),
    )?;
    if !has_legacy_data {
        return Ok(None);
    }

    let parent = database_path
        .parent()
        .context("Questline database has no parent directory")?;
    let backup_path = parent.join("questline-pre-v2.0.db");
    if backup_path.exists() {
        if sqlite_integrity_ok(&backup_path)? {
            return Ok(Some(backup_path));
        }
        bail!(
            "The existing pre-v2.0 backup is not a valid SQLite database: {}",
            backup_path.display()
        );
    }

    let temporary_path = parent.join(format!(".questline-pre-v2.0-{}.tmp", std::process::id()));
    if temporary_path.exists() {
        std::fs::remove_file(&temporary_path)?;
    }
    let backup_result = source
        .backup(MAIN_DB, &temporary_path, None)
        .map_err(Into::into)
        .and_then(|()| {
            if sqlite_integrity_ok(&temporary_path)? {
                Ok(())
            } else {
                bail!("The pre-v2.0 database snapshot failed its integrity check")
            }
        });
    if let Err(error) = backup_result {
        let _ = std::fs::remove_file(&temporary_path);
        return Err(error);
    }
    std::fs::rename(&temporary_path, &backup_path)?;
    Ok(Some(backup_path))
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CalendarReconcileResult {
    pub inserted: usize,
    pub updated: usize,
    pub cancelled: usize,
    pub unchanged: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskComment {
    pub id: String,
    pub task_id: String,
    pub project_id: String,
    pub author_identity: String,
    pub author_username: String,
    pub content: String,
    pub mentioned_identities: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
    pub edited_at: Option<String>,
    pub deleted_at: Option<String>,
}

#[derive(Debug, Clone)]
pub struct EncryptedInvitationRecord {
    pub id: String,
    pub project_id: String,
    pub project_name: String,
    pub inviter_identity: String,
    pub inviter_username: String,
    pub invitee_identity: String,
    pub role: String,
    pub status: String,
    pub created_at: String,
    pub routing_id: String,
    pub inviter_encryption_key: String,
    pub key_nonce: String,
    pub key_ciphertext: String,
    pub project_name_nonce: String,
    pub project_name_ciphertext: String,
    pub project_id_nonce: String,
    pub project_id_ciphertext: String,
}

fn ensure_updated_at_column(conn: &Connection, table: &str) -> Result<()> {
    let has_column: bool = conn.query_row(
        &format!(
            "SELECT count(*) FROM pragma_table_info('{}') WHERE name='updated_at'",
            table
        ),
        [],
        |row| row.get::<_, i32>(0).map(|count| count > 0),
    )?;
    if !has_column {
        conn.execute(
            &format!(
                "ALTER TABLE {} ADD COLUMN updated_at TEXT NOT NULL DEFAULT '';",
                table
            ),
            [],
        )?;
    }
    conn.execute(
        &format!(
            "UPDATE {} SET updated_at = created_at WHERE updated_at = '';",
            table
        ),
        [],
    )?;
    Ok(())
}

fn normalize_legacy_task_dates(
    due_date: Option<DateTime<Utc>>,
    set_date: Option<DateTime<Utc>>,
) -> (Option<DateTime<Utc>>, Option<DateTime<Utc>>) {
    // Set Date was the old scheduling field. Keep the column for wire/schema
    // compatibility, but expose one canonical Due Date to the application.
    (due_date.or(set_date), None)
}

#[derive(Debug, Default, PartialEq, Eq)]
struct LegacyRelationshipRepair {
    repaired_parents: usize,
    repaired_steps: usize,
    recovered_scrolls: usize,
    created_recovery_project: bool,
}

fn repair_legacy_sync_relationships(conn: &Connection) -> Result<LegacyRelationshipRepair> {
    let tx = conn.unchecked_transaction()?;
    let now = Utc::now().to_rfc3339();
    let mut repair = LegacyRelationshipRepair::default();

    // The old sync bug could clear a quest's campaign while leaving all of its steps
    // attached to the original campaign. Only infer the parent when every linked step
    // agrees, so an ambiguous tree is never silently moved.
    let inferred_parents = {
        let mut stmt = tx.prepare(
            "SELECT parent.id, MIN(step.project_id)
             FROM tasks parent
             JOIN tasks step ON step.parent_task_id = parent.id
             WHERE parent.project_id IS NULL AND step.project_id IS NOT NULL
             GROUP BY parent.id
             HAVING COUNT(DISTINCT step.project_id) = 1",
        )?;
        stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
    };
    for (parent_id, project_id) in inferred_parents {
        if tx.execute(
            "UPDATE tasks SET project_id = ?1, updated_at = ?2
             WHERE id = ?3 AND project_id IS NULL",
            params![project_id, now, parent_id],
        )? > 0
        {
            Database::log_change_on(&tx, "task", &parent_id, "update")?;
            repair.repaired_parents += 1;
        }
    }

    // Once the parent is trustworthy, its steps must live in the same campaign.
    let mismatched_steps = {
        let mut stmt = tx.prepare(
            "SELECT step.id, parent.project_id
             FROM tasks step
             JOIN tasks parent ON parent.id = step.parent_task_id
             WHERE parent.project_id IS NOT NULL
               AND COALESCE(step.project_id, '') != parent.project_id",
        )?;
        stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
    };
    for (step_id, project_id) in mismatched_steps {
        tx.execute(
            "UPDATE tasks SET project_id = ?1, updated_at = ?2 WHERE id = ?3",
            params![project_id, now, step_id],
        )?;
        Database::log_change_on(&tx, "task", &step_id, "update")?;
        repair.repaired_steps += 1;
    }

    // A codex is an unambiguous source for a scroll's missing campaign.
    let codex_scrolls = {
        let mut stmt = tx.prepare(
            "SELECT note.id, codex.project_id
             FROM notes note
             JOIN codices codex ON codex.id = note.codex_id
             WHERE note.project_id IS NULL",
        )?;
        stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
    };
    for (note_id, project_id) in codex_scrolls {
        tx.execute(
            "UPDATE notes SET project_id = ?1, updated_at = ?2 WHERE id = ?3",
            params![project_id, now, note_id],
        )?;
        Database::log_change_on(&tx, "note", &note_id, "update")?;
        repair.recovered_scrolls += 1;
    }

    let remaining_scroll_ids = {
        let mut stmt = tx.prepare("SELECT id FROM notes WHERE project_id IS NULL")?;
        stmt.query_map([], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    if !remaining_scroll_ids.is_empty() {
        let recovery_project_id = tx
            .query_row(
                "SELECT value FROM settings WHERE key = 'recovered_scrolls_project_id'",
                [],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .filter(|id| {
                tx.query_row(
                    "SELECT COUNT(*) FROM projects WHERE id = ?1",
                    params![id],
                    |row| row.get::<_, i64>(0),
                )
                .unwrap_or(0)
                    > 0
            })
            .unwrap_or_else(|| Uuid::new_v4().to_string());

        let project_exists: bool = tx.query_row(
            "SELECT COUNT(*) FROM projects WHERE id = ?1",
            params![recovery_project_id],
            |row| row.get::<_, i64>(0).map(|count| count > 0),
        )?;
        if !project_exists {
            tx.execute(
                "INSERT INTO projects
                    (id, name, description, created_at, updated_at, archived, completed, is_shared)
                 VALUES
                    (?1, 'Recovered Scrolls',
                     'Scrolls recovered from an older Questline sync issue.',
                     ?2, ?2, 0, 0, 0)",
                params![recovery_project_id, now],
            )?;
            Database::log_change_on(&tx, "project", &recovery_project_id, "create")?;
            repair.created_recovery_project = true;
        }
        tx.execute(
            "INSERT OR REPLACE INTO settings (key, value)
             VALUES ('recovered_scrolls_project_id', ?1)",
            params![recovery_project_id],
        )?;

        for note_id in remaining_scroll_ids {
            tx.execute(
                "UPDATE notes SET project_id = ?1, updated_at = ?2 WHERE id = ?3",
                params![recovery_project_id, now, note_id],
            )?;
            Database::log_change_on(&tx, "note", &note_id, "update")?;
            repair.recovered_scrolls += 1;
        }
    }

    tx.commit()?;
    Ok(repair)
}

const DEFAULT_STREAK_WORKDAY_MASK: u8 = 0b111_1111;
const STREAK_WORKDAY_MASK_KEY: &str = "streak_workday_mask";
const STREAK_ACTIVE_FROM_KEY: &str = "streak_active_from";
const STREAK_ACTIVE_TO_KEY: &str = "streak_active_to";
pub const SYNCED_STREAK_SETTING_KEYS: [&str; 3] = [
    STREAK_WORKDAY_MASK_KEY,
    STREAK_ACTIVE_FROM_KEY,
    STREAK_ACTIVE_TO_KEY,
];

const QUEST_VISIBILITY_HORIZON_KEY: &str = "quest_visibility_horizon_days";
pub const SYNCED_QUEST_SETTING_KEYS: [&str; 1] = [QUEST_VISIBILITY_HORIZON_KEY];
// 15 días — el mismo horizonte que antes vivía hardcodeado en el Planning Council.
pub const DEFAULT_QUEST_VISIBILITY_HORIZON_DAYS: i64 = 15;

pub const SYNCED_HYDRATION_SETTING_KEYS: [&str; 6] = [
    "hydration_enabled",
    "hydration_target",
    "hydration_interval_mins",
    "hydration_active_from",
    "hydration_active_to",
    "hydration_pause_focus",
];

/// True si esta clave de `settings` viaja a la nube — todo lo demás en esa tabla es
/// puramente local (tema, sonidos...). Una sola función para no repetir el `.contains()`
/// en cada punto del sync engine que decide qué settings sincronizar.
pub fn is_synced_setting_key(key: &str) -> bool {
    synced_setting_keys().any(|candidate| candidate == key)
        || SYNCED_PROGRESS_PREFIXES.iter().any(|prefix| key.starts_with(prefix))
}

pub const SYNCED_PROGRESS_PREFIXES: &[&str] = &[
    "class_quest_completed:", "class_quest_rewarded:", "celebrated_", "lore_notified_",
    "chapter_xp_rewarded_", "chapter_complete_modal_shown_",
];

pub const SYNCED_PREFERENCE_KEYS: &[&str] = &[
    "equipped_theme", "dashboard_layout", "sound_effects_enabled", "sound_effects_volume",
    "task_completion_ambient_effect", "external_notifications", "task_notifications_enabled",
    "ambient_effects_enabled", "active_ambient_effect", "archive_escaped", "backlog_escaped",
    "prologue_skip", "mentor_invite_count", "fellowship_onboarding_offered", "support_realm_shown",
];

pub fn synced_setting_keys() -> impl Iterator<Item = &'static str> {
    SYNCED_STREAK_SETTING_KEYS.into_iter().chain(SYNCED_QUEST_SETTING_KEYS)
        .chain(SYNCED_HYDRATION_SETTING_KEYS).chain(SYNCED_PREFERENCE_KEYS.iter().copied())
}

#[derive(Debug, Clone, Copy)]
pub struct StreakSchedule {
    pub workday_mask: u8,
    pub active_from: u32,
    pub active_to: u32,
}

impl Default for StreakSchedule {
    fn default() -> Self {
        Self {
            workday_mask: DEFAULT_STREAK_WORKDAY_MASK,
            active_from: 0,
            active_to: 24,
        }
    }
}

impl StreakSchedule {
    pub fn normalized_mask(mask: u8) -> u8 {
        let mask = mask & DEFAULT_STREAK_WORKDAY_MASK;
        if mask == 0 {
            DEFAULT_STREAK_WORKDAY_MASK
        } else {
            mask
        }
    }

    pub fn weekday_bit(day: Weekday) -> u8 {
        1 << day.num_days_from_monday()
    }

    pub fn counts_date(&self, date: NaiveDate) -> bool {
        self.workday_mask & Self::weekday_bit(date.weekday()) != 0
    }

    pub fn counts_at(&self, now_local: DateTime<Local>) -> bool {
        if !self.counts_date(now_local.date_naive()) {
            return false;
        }
        let hour = now_local.hour();
        if self.active_from == self.active_to {
            return true;
        }
        if self.active_from < self.active_to {
            hour >= self.active_from && hour < self.active_to
        } else {
            hour >= self.active_from || hour < self.active_to
        }
    }

    pub fn previous_counted_day(&self, from: NaiveDate) -> Option<NaiveDate> {
        let mut d = from.pred_opt()?;
        for _ in 0..7 {
            if self.counts_date(d) {
                return Some(d);
            }
            d = d.pred_opt()?;
        }
        None
    }

    pub fn anchor_day(&self, today: NaiveDate) -> Option<NaiveDate> {
        if self.counts_date(today) {
            Some(today)
        } else {
            self.previous_counted_day(today)
        }
    }

    pub fn counted_days_between(&self, after: NaiveDate, before: NaiveDate) -> i64 {
        let mut count = 0;
        let Some(mut d) = after.succ_opt() else {
            return 0;
        };
        while d < before {
            if self.counts_date(d) {
                count += 1;
            }
            let Some(next) = d.succ_opt() else {
                break;
            };
            d = next;
        }
        count
    }

    pub fn is_continuous_since(&self, last_day: NaiveDate, current_day: NaiveDate) -> bool {
        last_day < current_day && self.counted_days_between(last_day, current_day) == 0
    }
}

impl Database {
    pub fn savepoint(&self, name: &'static str) -> rusqlite::Result<DatabaseSavepoint<'_>> {
        assert!(name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'));
        self.conn.execute_batch(&format!("SAVEPOINT {name}"))?;
        Ok(DatabaseSavepoint { conn: &self.conn, name, active: true })
    }
    /// A process-scoped OS lock: released even if a sync worker crashes or the
    /// process is killed. All network operations for a profile use this lock.
    pub fn lock_sync(&self) -> Result<Option<std::fs::File>> {
        let path: String = self.conn.query_row(
            "SELECT file FROM pragma_database_list WHERE name = 'main'", [], |r| r.get(0),
        )?;
        if path.is_empty() { return Ok(None); }
        let lock = std::fs::OpenOptions::new().read(true).write(true).create(true)
            .truncate(false).open(Path::new(&path).with_extension("sync.lock"))?;
        lock.try_lock().map_err(|_| anyhow::anyhow!("Another sync or profile transfer is running; retry shortly"))?;
        Ok(Some(lock))
    }

    pub fn path(&self) -> Result<PathBuf> {
        let path: String = self.conn.query_row(
            "SELECT file FROM pragma_database_list WHERE name = 'main'", [], |r| r.get(0),
        )?;
        if path.is_empty() { bail!("The active database has no file path"); }
        Ok(PathBuf::from(path))
    }

    /// Read through SQLite so committed WAL pages are included. Publish only a
    /// complete, validated snapshot; never leave a partially written backup.
    pub fn backup_to(&self, destination: &Path) -> Result<()> {
        if destination.exists() && std::fs::canonicalize(destination)? == std::fs::canonicalize(self.path()?)? {
            bail!("Backup destination is the active database");
        }
        let temporary = destination.with_extension(format!("{}.tmp", Uuid::new_v4()));
        let result = (|| -> Result<()> {
            self.conn.backup(MAIN_DB, &temporary, None)?;
            #[cfg(unix)] {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&temporary, std::fs::Permissions::from_mode(0o600))?;
            }
            if !Self::verify_db_backup(&temporary)? { bail!("Backup failed SQLite integrity/relationship checks"); }
            std::fs::File::open(&temporary)?.sync_all()?;
            std::fs::rename(&temporary, destination)?;
            Ok(())
        })();
        if result.is_err() { let _ = std::fs::remove_file(&temporary); }
        result
    }
    /// Bump this whenever a migration is added to `Database::new`'s
    /// column-existence-check block below, so upgraded installs re-run that
    /// whole block once (idempotent either way) instead of it silently
    /// staying skipped forever via a stale `PRAGMA user_version`.
    const SCHEMA_VERSION: i64 = 5;

    pub fn database_size_bytes(&self) -> Result<u64> {
        let page_count: i64 = self
            .conn
            .query_row("PRAGMA page_count;", [], |row| row.get(0))?;
        let page_size: i64 = self
            .conn
            .query_row("PRAGMA page_size;", [], |row| row.get(0))?;
        Ok(u64::try_from(page_count)?.saturating_mul(u64::try_from(page_size)?))
    }

    /// Finish a clean local save before the process exits. Writes throughout
    /// Questline are committed immediately; this checkpoint folds committed
    /// WAL pages back into the main database so shutdown has an explicit,
    /// verifiable durability boundary as well.
    pub fn flush_for_shutdown(&self) -> Result<()> {
        let busy: i64 = self.conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))?;
        if busy != 0 { bail!("Local checkpoint is busy; pending database readers must finish first"); }
        Ok(())
    }

    pub fn new(path: &Path) -> Result<Self> {
        let conn = Connection::open(path)?;
        #[cfg(unix)] {
            use std::os::unix::fs::PermissionsExt;
            if path.exists() { std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?; }
        }

        // Read and protect the old database before CREATE TABLE or ALTER TABLE can
        // touch it. v1.x databases have user_version 0; newer migrations advance it.
        let schema_version: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        backup_before_schema_upgrade(&conn, path, schema_version, Self::SCHEMA_VERSION)?;

        // WAL mode: permite lecturas concurrentes mientras el sync thread escribe — sin esto la UI puede congelarse
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;")?;
        // Sin foreign keys el castillo de datos se cae — además le damos 5s para reintentar en caso de lock
        conn.execute("PRAGMA foreign_keys = ON;", [])?;
        conn.execute_batch("PRAGMA busy_timeout = 5000;")?;

        conn.execute_batch(schema::CREATE_TABLES_SQL)?;

        for (column, migration) in [
            ("hidden", "ALTER TABLE atlas_nodes ADD COLUMN hidden INTEGER NOT NULL DEFAULT 0"),
            ("color", "ALTER TABLE atlas_nodes ADD COLUMN color INTEGER"),
        ] {
            let exists: bool = conn.query_row(
                "SELECT count(*) FROM pragma_table_info('atlas_nodes') WHERE name=?1",
                [column],
                |row| row.get::<_, i64>(0).map(|count| count > 0),
            )?;
            if !exists { conn.execute(migration, [])?; }
        }

        // The column-existence-check migrations below are all idempotent —
        // safe to rerun — but there are ~80 of them, each its own round trip
        // to SQLite, run sequentially on every single launch forever. Gate
        // the whole batch behind a schema-version stamp so a launch where
        // nothing changed does one PRAGMA read instead of eighty queries;
        // an upgrade (stored version behind Self::SCHEMA_VERSION) still runs
        // every check, same as before.
        if schema_version < Self::SCHEMA_VERSION {
        // Encrypted invitation envelopes were added after the original local schema.
        // SQLite has no portable ADD COLUMN IF NOT EXISTS, so inspect the schema first
        // and keep genuine migration failures fatal.
        for (column, migration) in [
            (
                "routing_id",
                "ALTER TABLE invitations ADD COLUMN routing_id TEXT",
            ),
            (
                "inviter_encryption_key",
                "ALTER TABLE invitations ADD COLUMN inviter_encryption_key TEXT",
            ),
            (
                "key_nonce",
                "ALTER TABLE invitations ADD COLUMN key_nonce TEXT",
            ),
            (
                "key_ciphertext",
                "ALTER TABLE invitations ADD COLUMN key_ciphertext TEXT",
            ),
            (
                "project_name_nonce",
                "ALTER TABLE invitations ADD COLUMN project_name_nonce TEXT",
            ),
            (
                "project_name_ciphertext",
                "ALTER TABLE invitations ADD COLUMN project_name_ciphertext TEXT",
            ),
            (
                "project_id_nonce",
                "ALTER TABLE invitations ADD COLUMN project_id_nonce TEXT",
            ),
            (
                "project_id_ciphertext",
                "ALTER TABLE invitations ADD COLUMN project_id_ciphertext TEXT",
            ),
        ] {
            let exists = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM pragma_table_info('invitations') WHERE name = ?1)",
                params![column],
                |row| row.get::<_, i32>(0),
            )? != 0;
            if !exists {
                conn.execute(migration, [])?;
            }
        }
        // La autoría del movimiento llegó con los permisos de tesorería por rol: las
        // filas viejas quedan sin autor y solo un Owner/Steward puede tocarlas.
        let has_ledger_author = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('ledger_entries') WHERE name = 'created_by_identity')",
            [],
            |row| row.get::<_, i32>(0),
        )? != 0;
        if !has_ledger_author {
            conn.execute(
                "ALTER TABLE ledger_entries ADD COLUMN created_by_identity TEXT",
                [],
            )?;
        }

        let has_category_entry_type = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('ledger_categories') WHERE name = 'entry_type')",
            [],
            |row| row.get::<_, i32>(0),
        )? != 0;
        if !has_category_entry_type {
            // All categories before v2.0 were expense-oriented. Built-in income and
            // adjustment categories are reclassified by TreasuryService::ensure_campaign.
            conn.execute(
                "ALTER TABLE ledger_categories ADD COLUMN entry_type TEXT NOT NULL DEFAULT 'Expense'",
                [],
            )?;
        }

        for (column, definition) in [
            ("savings_status", "TEXT NOT NULL DEFAULT 'Available' CHECK(savings_status IN ('Available','Invested'))"),
            ("interest_rate_bps", "INTEGER NOT NULL DEFAULT 0 CHECK(interest_rate_bps BETWEEN 0 AND 1000000)"),
            ("interest_period", "TEXT NOT NULL DEFAULT 'Annual' CHECK(interest_period IN ('Monthly','Annual'))"),
        ] {
            let exists: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM pragma_table_info('treasury_accounts') WHERE name=?1)",
                params![column], |row| row.get(0))?;
            if !exists { conn.execute(&format!("ALTER TABLE treasury_accounts ADD COLUMN {column} {definition}"), [])?; }
        }

        for (column, migration) in [
            (
                "account_id",
                "ALTER TABLE ledger_entries ADD COLUMN account_id TEXT",
            ),
            (
                "transfer_account_id",
                "ALTER TABLE ledger_entries ADD COLUMN transfer_account_id TEXT",
            ),
        ] {
            let exists = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM pragma_table_info('ledger_entries') WHERE name = ?1)",
                params![column],
                |row| row.get::<_, i32>(0),
            )? != 0;
            if !exists {
                conn.execute(migration, [])?;
            }
        }
        conn.execute_batch(
            "CREATE INDEX IF NOT EXISTS idx_ledger_account
                 ON ledger_entries(campaign_id, account_id);
             CREATE INDEX IF NOT EXISTS idx_ledger_transfer_account
                 ON ledger_entries(campaign_id, transfer_account_id);",
        )?;

        // Migraciones por columna — ALTER TABLE si el campo no existe todavía (upgrades de versiones viejas)
        let has_lore_unlock_type: bool = conn.query_row(
            "SELECT count(*) FROM pragma_table_info('lore_library') WHERE name='unlock_type'",
            [],
            |row| row.get::<_, i32>(0).map(|c| c > 0),
        )?;
        if !has_lore_unlock_type {
            conn.execute(
                "ALTER TABLE lore_library ADD COLUMN unlock_type TEXT NOT NULL DEFAULT '';",
                [],
            )?;
        }

        let has_lore_unlock_chapter_id: bool = conn.query_row(
            "SELECT count(*) FROM pragma_table_info('lore_library') WHERE name='unlock_chapter_id'",
            [],
            |row| row.get::<_, i32>(0).map(|c| c > 0),
        )?;
        if !has_lore_unlock_chapter_id {
            conn.execute(
                "ALTER TABLE lore_library ADD COLUMN unlock_chapter_id TEXT;",
                [],
            )?;
        }

        let has_lore_unlock_display: bool = conn.query_row(
            "SELECT count(*) FROM pragma_table_info('lore_library') WHERE name='unlock_display'",
            [],
            |row| row.get::<_, i32>(0).map(|c| c > 0),
        )?;
        if !has_lore_unlock_display {
            conn.execute(
                "ALTER TABLE lore_library ADD COLUMN unlock_display TEXT;",
                [],
            )?;
        }

        let has_task_updated_at: bool = conn.query_row(
            "SELECT count(*) FROM pragma_table_info('tasks') WHERE name='updated_at'",
            [],
            |row| {
                let cnt: i32 = row.get(0)?;
                Ok(cnt > 0)
            },
        )?;
        if !has_task_updated_at {
            conn.execute(
                "ALTER TABLE tasks ADD COLUMN updated_at TEXT NOT NULL DEFAULT '';",
                [],
            )?;
            // Rellenar updated_at con created_at para tareas existentes — sin esto quedan vacías
            conn.execute(
                "UPDATE tasks SET updated_at = created_at WHERE updated_at = '';",
                [],
            )?;
        }
        let has_priority_col: bool = conn.query_row(
            "SELECT count(*) FROM pragma_table_info('tasks') WHERE name='priority'",
            [],
            |row| {
                let cnt: i32 = row.get(0)?;
                Ok(cnt > 0)
            },
        )?;
        if !has_priority_col {
            conn.execute(
                "ALTER TABLE tasks ADD COLUMN priority TEXT NOT NULL DEFAULT 'Medium';",
                [],
            )?;
        }

        // Especialización del héroe — se agregó después del lanzamiento inicial
        let has_specialization_col: bool = conn.query_row(
            "SELECT count(*) FROM pragma_table_info('users') WHERE name='specialization'",
            [],
            |row| {
                let cnt: i32 = row.get(0)?;
                Ok(cnt > 0)
            },
        )?;
        if !has_specialization_col {
            conn.execute("ALTER TABLE users ADD COLUMN specialization TEXT;", [])?;
        }

        // Los proyectos ahora pueden completarse, no nomás archivarse
        let has_completed_col: bool = conn.query_row(
            "SELECT count(*) FROM pragma_table_info('projects') WHERE name='completed'",
            [],
            |row| {
                let cnt: i32 = row.get(0)?;
                Ok(cnt > 0)
            },
        )?;
        if !has_completed_col {
            conn.execute(
                "ALTER TABLE projects ADD COLUMN completed INTEGER NOT NULL DEFAULT 0;",
                [],
            )?;
        }

        // El ambiente sonoro del focus llegó tarde — para usuarios viejos se pone Silent por defecto
        let has_soundscape_col: bool = conn.query_row(
            "SELECT count(*) FROM pragma_table_info('focus_sessions') WHERE name='soundscape'",
            [],
            |row| {
                let cnt: i32 = row.get(0)?;
                Ok(cnt > 0)
            },
        )?;
        if !has_soundscape_col {
            conn.execute(
                "ALTER TABLE focus_sessions ADD COLUMN soundscape TEXT NOT NULL DEFAULT 'Silent';",
                [],
            )?;
        }

        let has_focus_owner_col: bool = conn.query_row(
            "SELECT count(*) FROM pragma_table_info('focus_sessions') WHERE name='owner_identity'",
            [],
            |row| {
                let cnt: i32 = row.get(0)?;
                Ok(cnt > 0)
            },
        )?;
        if !has_focus_owner_col {
            conn.execute(
                "ALTER TABLE focus_sessions ADD COLUMN owner_identity TEXT;",
                [],
            )?;
        }

        // Migraciones del modo colaborativo (Stage 5B) — dueño e identidad por entidad
        let has_project_owner_identity: bool = conn.query_row(
            "SELECT count(*) FROM pragma_table_info('projects') WHERE name='owner_identity'",
            [],
            |row| row.get::<_, i32>(0).map(|c| c > 0),
        )?;
        if !has_project_owner_identity {
            conn.execute("ALTER TABLE projects ADD COLUMN owner_identity TEXT;", [])?;
            conn.execute("ALTER TABLE projects ADD COLUMN owner_username TEXT;", [])?;
            conn.execute(
                "ALTER TABLE projects ADD COLUMN is_shared INTEGER NOT NULL DEFAULT 0;",
                [],
            )?;
        }

        let has_task_owner_identity: bool = conn.query_row(
            "SELECT count(*) FROM pragma_table_info('tasks') WHERE name='owner_identity'",
            [],
            |row| row.get::<_, i32>(0).map(|c| c > 0),
        )?;
        if !has_task_owner_identity {
            conn.execute("ALTER TABLE tasks ADD COLUMN owner_identity TEXT;", [])?;
            conn.execute("ALTER TABLE tasks ADD COLUMN owner_username TEXT;", [])?;
        }

        let has_note_sharing_permission: bool = conn.query_row(
            "SELECT count(*) FROM pragma_table_info('notes') WHERE name='sharing_permission'",
            [],
            |row| row.get::<_, i32>(0).map(|c| c > 0),
        )?;
        if !has_note_sharing_permission {
            conn.execute("ALTER TABLE notes ADD COLUMN sharing_permission TEXT NOT NULL DEFAULT 'collaborative';", [])?;
        }

        let has_journal_visibility: bool = conn.query_row(
            "SELECT count(*) FROM pragma_table_info('journal_entries') WHERE name='visibility'",
            [],
            |row| row.get::<_, i32>(0).map(|c| c > 0),
        )?;
        if !has_journal_visibility {
            conn.execute("ALTER TABLE journal_entries ADD COLUMN visibility TEXT NOT NULL DEFAULT 'Private';", [])?;
        }

        let has_journal_author: bool = conn.query_row(
            "SELECT count(*) FROM pragma_table_info('journal_entries') WHERE name='author_username'",
            [],
            |row| row.get::<_, i32>(0).map(|c| c > 0),
        )?;
        if !has_journal_author {
            conn.execute(
                "ALTER TABLE journal_entries ADD COLUMN author_username TEXT NOT NULL DEFAULT '';",
                [],
            )?;
        }

        let has_milestone_created_at: bool = conn.query_row(
            "SELECT count(*) FROM pragma_table_info('milestones') WHERE name='created_at'",
            [],
            |row| row.get::<_, i32>(0).map(|c| c > 0),
        )?;
        if !has_milestone_created_at {
            conn.execute("ALTER TABLE milestones ADD COLUMN created_at TEXT NOT NULL DEFAULT '2000-01-01T00:00:00+00:00';", [])?;
        }

        let has_tier: bool = conn.query_row(
            "SELECT count(*) FROM pragma_table_info('milestones') WHERE name='tier'",
            [],
            |row| row.get::<_, i32>(0).map(|c| c > 0),
        )?;
        if !has_tier {
            conn.execute(
                "ALTER TABLE milestones ADD COLUMN tier INTEGER NOT NULL DEFAULT 0;",
                [],
            )?;
        }

        let has_template_id: bool = conn.query_row(
            "SELECT count(*) FROM pragma_table_info('milestones') WHERE name='template_id'",
            [],
            |row| row.get::<_, i32>(0).map(|c| c > 0),
        )?;
        if !has_template_id {
            conn.execute(
                "ALTER TABLE milestones ADD COLUMN template_id TEXT NOT NULL DEFAULT '';",
                [],
            )?;
        }

        // v1.0.5: subtareas — sin esto las tareas son todas huérfanas de jerarquía
        let has_parent_task_id: bool = conn.query_row(
            "SELECT count(*) FROM pragma_table_info('tasks') WHERE name='parent_task_id'",
            [],
            |row| row.get::<_, i32>(0).map(|c| c > 0),
        )?;
        if !has_parent_task_id {
            conn.execute("ALTER TABLE tasks ADD COLUMN parent_task_id TEXT;", [])?;
        }
        // CUIDADO: el índice debe crearse después de que la columna ya exista — no mover antes del bloque de migración
        conn.execute_batch(
            "CREATE INDEX IF NOT EXISTS idx_tasks_parent_task_id ON tasks(parent_task_id);",
        )?;

        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS codices (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                name TEXT NOT NULL,
                created_at TEXT NOT NULL,
                FOREIGN KEY(project_id) REFERENCES projects(id) ON DELETE CASCADE
            );
            CREATE INDEX IF NOT EXISTS idx_codices_project_id ON codices(project_id);",
        )?;

        let has_codex_id: bool = conn.query_row(
            "SELECT count(*) FROM pragma_table_info('notes') WHERE name='codex_id'",
            [],
            |row| row.get::<_, i32>(0).map(|c| c > 0),
        )?;
        if !has_codex_id {
            conn.execute("ALTER TABLE notes ADD COLUMN codex_id TEXT;", [])?;
        }
        conn.execute_batch("CREATE INDEX IF NOT EXISTS idx_notes_codex_id ON notes(codex_id);")?;

        let has_note_owner_identity: bool = conn.query_row(
            "SELECT count(*) FROM pragma_table_info('notes') WHERE name='owner_identity'",
            [],
            |row| row.get::<_, i32>(0).map(|c| c > 0),
        )?;
        if !has_note_owner_identity {
            conn.execute("ALTER TABLE notes ADD COLUMN owner_identity TEXT;", [])?;
        }

        // v1.0.6: contador acumulado de riegos — necesario para calcular contribuciones al capítulo global
        let has_total_waterings: bool = conn.query_row(
            "SELECT count(*) FROM pragma_table_info('zen_tree') WHERE name='total_waterings'",
            [],
            |row| row.get::<_, i32>(0).map(|c| c > 0),
        )?;
        if !has_total_waterings {
            conn.execute(
                "ALTER TABLE zen_tree ADD COLUMN total_waterings INTEGER NOT NULL DEFAULT 0;",
                [],
            )?;
        }

        // Tabla nueva para rastrear qué tanto ya mandamos al servidor del capítulo — evita doble-conteo
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS chapter_contribution_log (
                chapter_id TEXT NOT NULL,
                objective_type TEXT NOT NULL,
                last_sent_total INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY (chapter_id, objective_type)
            );",
        )?;

        let has_chronicle_hero_class: bool = conn.query_row(
            "SELECT count(*) FROM pragma_table_info('global_chronicle') WHERE name='hero_class'",
            [],
            |row| row.get::<_, i32>(0).map(|c| c > 0),
        )?;
        if !has_chronicle_hero_class {
            conn.execute(
                "ALTER TABLE global_chronicle ADD COLUMN hero_class TEXT;",
                [],
            )?;
        }

        // v1.0.7: xp_awarded — evita que reabrir y re-completar una tarea dé XP extra
        let has_xp_awarded: bool = conn.query_row(
            "SELECT count(*) FROM pragma_table_info('tasks') WHERE name='xp_awarded'",
            [],
            |row| row.get::<_, i32>(0).map(|c| c > 0),
        )?;
        if !has_xp_awarded {
            conn.execute(
                "ALTER TABLE tasks ADD COLUMN xp_awarded INTEGER NOT NULL DEFAULT 0;",
                [],
            )?;
            // Las tareas ya completadas antes de esta versión ya dieron XP — se marca como cobrado
            conn.execute("UPDATE tasks SET xp_awarded = 1 WHERE completed = 1;", [])?;
        }

        // v1.0.8: recurrence — tareas que renacen solas al completarse
        let has_recurrence: bool = conn.query_row(
            "SELECT count(*) FROM pragma_table_info('tasks') WHERE name='recurrence'",
            [],
            |row| row.get::<_, i32>(0).map(|c| c > 0),
        )?;
        if !has_recurrence {
            conn.execute("ALTER TABLE tasks ADD COLUMN recurrence TEXT;", [])?;
        }

        let has_set_date: bool = conn.query_row(
            "SELECT count(*) FROM pragma_table_info('tasks') WHERE name='set_date'",
            [],
            |row| row.get::<_, i32>(0).map(|c| c > 0),
        )?;
        if !has_set_date {
            conn.execute("ALTER TABLE tasks ADD COLUMN set_date TEXT;", [])?;
        }

        // v1.0.9: nested codices — un codex puede vivir dentro de otro
        let has_parent_codex: bool = conn.query_row(
            "SELECT count(*) FROM pragma_table_info('codices') WHERE name='parent_codex_id'",
            [],
            |row| row.get::<_, i32>(0).map(|c| c > 0),
        )?;
        if !has_parent_codex {
            conn.execute("ALTER TABLE codices ADD COLUMN parent_codex_id TEXT;", [])?;
        }

        let has_codex_collapsed: bool = conn.query_row(
            "SELECT count(*) FROM pragma_table_info('codices') WHERE name='collapsed'",
            [],
            |row| row.get::<_, i32>(0).map(|c| c > 0),
        )?;
        if !has_codex_collapsed {
            conn.execute(
                "ALTER TABLE codices ADD COLUMN collapsed INTEGER NOT NULL DEFAULT 0;",
                [],
            )?;
        }

        let has_ritual_daily_target: bool = conn.query_row(
            "SELECT count(*) FROM pragma_table_info('rituals') WHERE name='daily_target'",
            [],
            |row| row.get::<_, i32>(0).map(|c| c > 0),
        )?;
        if !has_ritual_daily_target {
            conn.execute(
                "ALTER TABLE rituals ADD COLUMN daily_target INTEGER NOT NULL DEFAULT 1;",
                [],
            )?;
        }

        // Conflict timestamps are added only after every legacy table/created_at migration above.
        for table in [
            "projects",
            "codices",
            "journal_entries",
            "rituals",
            "milestones",
        ] {
            ensure_updated_at_column(&conn, table)?;
        }
        repair_legacy_sync_relationships(&conn)?;

        let has_ritual_completion_count: bool = conn.query_row(
            "SELECT count(*) FROM pragma_table_info('ritual_history') WHERE name='completion_count'",
            [], |row| row.get::<_, i32>(0).map(|c| c > 0),
        )?;
        if !has_ritual_completion_count {
            // Existing rows count as 1 completion (fully done for that day)
            conn.execute("ALTER TABLE ritual_history ADD COLUMN completion_count INTEGER NOT NULL DEFAULT 1;", [])?;
        }

        let has_ritual_completed_at: bool = conn.query_row(
            "SELECT count(*) FROM pragma_table_info('ritual_history') WHERE name='completed_at'",
            [],
            |row| row.get::<_, i32>(0).map(|c| c > 0),
        )?;
        if !has_ritual_completed_at {
            conn.execute(
                "ALTER TABLE ritual_history ADD COLUMN completed_at TEXT;",
                [],
            )?;
        }

        // Hydration log table — created via schema, but add migration guard for older DBs
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS hydration_log (
                log_date TEXT PRIMARY KEY,
                count INTEGER NOT NULL DEFAULT 0,
                reward_given INTEGER NOT NULL DEFAULT 0,
                last_drink_at TEXT
            );
        ",
        )?;
        let has_hydration_last_drink_at: bool = conn.query_row(
            "SELECT count(*) FROM pragma_table_info('hydration_log') WHERE name='last_drink_at'",
            [],
            |row| row.get::<_, i32>(0).map(|c| c > 0),
        )?;
        if !has_hydration_last_drink_at {
            conn.execute(
                "ALTER TABLE hydration_log ADD COLUMN last_drink_at TEXT;",
                [],
            )?;
        }

        for (id, name, desc) in Achievement::static_list() {
            conn.execute(
                "INSERT OR IGNORE INTO achievements (id, name, description, unlocked_at) VALUES (?1, ?2, ?3, NULL)",
                params![id, name, desc],
            )?;
        }

        let count_rituals: i32 =
            conn.query_row("SELECT count(*) FROM rituals", [], |row| row.get(0))?;
        if count_rituals == 0 {
            let default_rituals = vec![
                (
                    "morning_planning",
                    "Morning Planning",
                    "Plan out your day's quests.",
                    "Daily",
                    25,
                ),
                (
                    "workout",
                    "Workout",
                    "Physical conditioning for the trials ahead.",
                    "Daily",
                    40,
                ),
                (
                    "read_pages",
                    "Read 10 Pages",
                    "Absorb ancient knowledge from scrolls.",
                    "Daily",
                    30,
                ),
                (
                    "review_tasks",
                    "Review Tasks",
                    "Audit and clean your to-do lists.",
                    "Daily",
                    20,
                ),
                (
                    "meditate",
                    "Meditate",
                    "Calm the mind-sage within.",
                    "Daily",
                    25,
                ),
            ];
            for (id, name, desc, freq, xp) in default_rituals {
                let now = Utc::now().to_rfc3339();
                conn.execute(
                    "INSERT INTO rituals (id, name, description, frequency, reward_xp, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
                    params![id, name, desc, freq, xp, now],
                )?;
            }
        }

        let count_tree: i32 =
            conn.query_row("SELECT count(*) FROM zen_tree", [], |row| row.get(0))?;
        if count_tree == 0 {
            let tree_id = Uuid::new_v4().to_string();
            conn.execute(
                "INSERT INTO zen_tree (id, growth, health, stage, last_watered, water_today) VALUES (?1, 0, 100, 1, NULL, 0)",
                params![tree_id],
            )?;
        }

        let count_streaks: i32 =
            conn.query_row("SELECT count(*) FROM streaks", [], |row| row.get(0))?;
        if count_streaks == 0 {
            conn.execute(
                "INSERT INTO streaks (id, current_streak, best_streak, last_active_day) VALUES ('streak_id', 0, 0, NULL)",
                [],
            )?;
        }

        let count_titles: i32 =
            conn.query_row("SELECT count(*) FROM legendary_titles", [], |row| {
                row.get(0)
            })?;
        if count_titles == 0 {
            let default_titles = vec![
                (
                    "relentless",
                    "The Relentless",
                    "Achieve a 30-day streak of questing.",
                ),
                (
                    "archivist",
                    "The Archivist",
                    "Amass 50 journal entries or scrolls of thought.",
                ),
                (
                    "focused",
                    "The Focused",
                    "Complete 100 deep work focus sessions.",
                ),
                (
                    "master_seasons",
                    "Master of Seasons",
                    "Experience the focus rituals of all four seasons.",
                ),
                (
                    "ancient_gardener",
                    "The Ancient Gardener",
                    "Nurture your Zen Tree to Stage 5.",
                ),
                (
                    "keeper_chronicles",
                    "Keeper of Chronicles",
                    "Record 50 entries in the Great Chronicle.",
                ),
            ];
            for (id, name, desc) in default_titles {
                conn.execute(
                    "INSERT INTO legendary_titles (title_id, title_name, description, unlocked, equipped) VALUES (?1, ?2, ?3, 0, 0)",
                    params![id, name, desc],
                )?;
            }
        }
        let class_capstone_titles = vec![
            (
                "class_capstone_code_warlock",
                "Keeper of Working Systems",
                "Complete the Level 100 Code Warlock class quest.",
            ),
            (
                "class_capstone_task_paladin",
                "Avatar of Completion",
                "Complete the Level 100 Task Paladin class quest.",
            ),
            (
                "class_capstone_mind_sage",
                "Lantern of the Silent Archive",
                "Complete the Level 100 Mind Sage class quest.",
            ),
            (
                "class_capstone_systems_architect",
                "Keeper of the Unified Schema",
                "Complete the Level 100 Systems Architect class quest.",
            ),
            (
                "class_capstone_time_chronomancer",
                "Keeper of Reality",
                "Complete the Level 100 Time Chronomancer class quest.",
            ),
            (
                "class_capstone_arch_accountant",
                "Keeper of the Eternal Ledger",
                "Complete the Level 100 Arch Accountant class quest.",
            ),
        ];
        for (id, name, desc) in class_capstone_titles {
            conn.execute(
                "INSERT OR IGNORE INTO legendary_titles (title_id, title_name, description, unlocked, equipped) VALUES (?1, ?2, ?3, 0, 0)",
                params![id, name, desc],
            )?;
        }

        let count_relics: i32 =
            conn.query_row("SELECT count(*) FROM relics", [], |row| row.get(0))?;
        if count_relics == 0 {
            let default_relics = vec![
                (
                    "ancient_quill",
                    "Ancient Quill",
                    "A feather plucked from an owl of the high canopy. It writes with invisible ink that glows only under moonlight. (Unlocked by Scholar achievement)",
                ),
                (
                    "crystal_compass",
                    "Crystal Compass",
                    "Its needle does not point north, but toward the nearest unfinished task. (Unlocked by Project Master achievement)",
                ),
                (
                    "rune_tablet",
                    "Rune Tablet",
                    "An ancient stone slab inscribed with glowing symbols that pulse in harmony with your tree. (Unlocked at Level 50)",
                ),
                (
                    "explorers_map",
                    "Explorer's Map",
                    "A dusty parchment depicting shifting landscapes that update as your streak grows. (Unlocked by 30-day streak)",
                ),
                (
                    "clock_of_focus",
                    "Clock of Focus",
                    "A pocket watch that ticks slower when you are concentrated, expanding time itself. (Unlocked by 50 focus sessions)",
                ),
            ];
            for (id, name, desc) in default_relics {
                conn.execute(
                    "INSERT INTO relics (id, name, description, unlocked, unlocked_at) VALUES (?1, ?2, ?3, 0, NULL)",
                    params![id, name, desc],
                )?;
            }
        }

            conn.execute(
                &format!("PRAGMA user_version = {}", Self::SCHEMA_VERSION),
                [],
            )?;
        }

        sync_state::install(&conn)?;
        let db = Self { conn };
        if db.get_user()?.is_some() && db.get_setting("sync_coverage_version")?.as_deref() != Some("1") {
            let upgrade = db.savepoint("seed_sync_coverage")?;
            match db.queue_full_state_sync() {
                Ok(_) => {
                    db.set_setting("sync_coverage_version", "1")?;
                    db.conn.execute("DELETE FROM settings WHERE key='sync_coverage_seed_error'", [])?;
                    upgrade.commit()?;
                }
                Err(error) => {
                    // An unhealthy historical profile must remain accessible
                    // locally. Do not partially queue it or mark repair done.
                    drop(upgrade);
                    db.set_setting("sync_coverage_seed_error", &error.to_string())?;
                }
            }
        }
        Ok(db)
    }

    // ── Métodos públicos para sembrar lore desde el LoreManager ──────────────
    //
    // Se usan INSERT OR IGNORE para no pisar el estado de desbloqueo del usuario.
    // Se llaman desde app/mod.rs después de que LoreManager descargó los datos.

    pub fn seed_lore_entries(
        &self,
        entries: &[crate::services::lore_manager::LoreEntry],
    ) -> Result<()> {
        // Recolecta los IDs que vienen del servidor para detectar eliminaciones
        let remote_ids: Vec<&str> = entries.iter().map(|e| e.id.as_str()).collect();

        for e in entries {
            let starts_unlocked = if e.category == "Memory" || e.unlock.unlock_type == "discovery" {
                0i32
            } else if e.unlock.unlock_type == "free" {
                1i32
            } else {
                0i32
            };

            // Inserta si no existe — preserva unlocked/unlocked_at del usuario
            self.conn.execute(
                "INSERT OR IGNORE INTO lore_library (id, category, title, content, unlock_type, unlock_chapter_id, unlock_display, unlocked, unlocked_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL)",
                rusqlite::params![
                    e.id,
                    e.category,
                    e.title,
                    e.content,
                    e.unlock.unlock_type,
                    e.unlock.chapter_id,
                    e.unlock.display,
                    starts_unlocked
                ],
            )?;

            // Actualiza contenido y reglas remotas en filas existentes — el admin puede editar el texto
            // sin tocar unlocked ni unlocked_at, que son progreso del usuario
            self.conn.execute(
                "UPDATE lore_library SET category = ?2, title = ?3, content = ?4, unlock_type = ?5, unlock_chapter_id = ?6, unlock_display = ?7 WHERE id = ?1",
                rusqlite::params![
                    e.id,
                    e.category,
                    e.title,
                    e.content,
                    e.unlock.unlock_type,
                    e.unlock.chapter_id,
                    e.unlock.display
                ],
            )?;
        }

        // Elimina entradas que el admin borró del JSON — si el ID ya no está en el servidor, no debe estar aquí
        // Solo borra las que aún están bloqueadas; si el usuario ya la desbloqueó se conserva como recuerdo
        if !remote_ids.is_empty() {
            let placeholders = remote_ids
                .iter()
                .enumerate()
                .map(|(i, _)| format!("?{}", i + 1))
                .collect::<Vec<_>>()
                .join(", ");
            let sql = format!(
                "DELETE FROM lore_library WHERE id NOT IN ({}) AND unlocked = 0",
                placeholders
            );
            let mut stmt = self.conn.prepare(&sql)?;
            for (i, id) in remote_ids.iter().enumerate() {
                stmt.raw_bind_parameter(i + 1, id)?;
            }
            stmt.raw_execute()?;
        }

        Ok(())
    }

    pub fn seed_class_quests(
        &self,
        quests: &[crate::services::lore_manager::ClassQuest],
    ) -> Result<()> {
        let remote_keys: Vec<(String, i32)> =
            quests.iter().map(|q| (q.class.clone(), q.level)).collect();

        for q in quests {
            // Inserta si no existe — preserva status y progress del usuario
            self.conn.execute(
                "INSERT OR IGNORE INTO class_quests (class_name, unlock_level, quest_name, description, status, progress, target, lore_reward) VALUES (?1, ?2, ?3, ?4, 'Locked', 0, ?5, ?6)",
                rusqlite::params![q.class, q.level, q.name, q.description, q.objective.target, q.lore_reward],
            )?;

            // Actualiza nombre, descripción y target si el admin los editó
            // No toca status ni progress — eso es progreso del usuario
            self.conn.execute(
                "UPDATE class_quests SET quest_name = ?3, description = ?4, target = ?5, lore_reward = ?6 WHERE class_name = ?1 AND unlock_level = ?2",
                rusqlite::params![q.class, q.level, q.name, q.description, q.objective.target, q.lore_reward],
            )?;
        }

        // Elimina quests obsoletas solo si no tienen avance del usuario.
        for q_existing in self.conn.prepare(
            "SELECT class_name, unlock_level FROM class_quests WHERE status != 'Completed' AND progress = 0"
        )?.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i32>(1)?))
        })?.flatten() {
            if !remote_keys.iter().any(|(c, l)| c == &q_existing.0 && *l == q_existing.1) {
                self.conn.execute(
                    "DELETE FROM class_quests WHERE class_name = ?1 AND unlock_level = ?2 AND status != 'Completed' AND progress = 0",
                    rusqlite::params![q_existing.0, q_existing.1],
                )?;
            }
        }

        Ok(())
    }

    pub fn get_user(&self) -> Result<Option<User>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, username, class, level, xp, created_at, specialization FROM users LIMIT 1",
        )?;
        let user_opt = stmt
            .query_row([], |row| {
                let id_str: String = row.get(0)?;
                let username: String = row.get(1)?;
                let class_str: String = row.get(2)?;
                let level: i32 = row.get(3)?;
                let xp: i32 = row.get(4)?;
                let created_str: String = row.get(5)?;
                let specialization: Option<String> = row.get(6)?;

                let id =
                    Uuid::parse_str(&id_str).map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
                let class =
                    ClassType::from_str(&class_str).ok_or(rusqlite::Error::QueryReturnedNoRows)?;
                let created_at = DateTime::parse_from_rfc3339(&created_str)
                    .map(|dt| dt.with_timezone(&Utc))
                    .map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;

                Ok(User {
                    id,
                    username,
                    class,
                    level,
                    xp,
                    created_at,
                    specialization,
                })
            })
            .optional()?;
        Ok(user_opt)
    }

    pub fn insert_user(&self, user: &User) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO users (id, username, class, level, xp, created_at, specialization) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                user.id.to_string(),
                user.username,
                user.class.name(),
                user.level,
                user.xp,
                user.created_at.to_rfc3339(),
                user.specialization
            ],
        )?;
        Self::log_change_on(&tx, "user", &user.id.to_string(), "create")?;
        tx.commit()?;
        Ok(())
    }

    pub fn update_user(&self, user: &User) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "UPDATE users SET username = ?1, class = ?2, level = ?3, xp = ?4, specialization = ?5 WHERE id = ?6",
            params![
                user.username,
                user.class.name(),
                user.level,
                user.xp,
                user.specialization,
                user.id.to_string()
            ],
        )?;
        Self::log_change_on(&tx, "user", &user.id.to_string(), "update")?;
        tx.commit()?;
        Ok(())
    }

    pub fn insert_project(&self, project: &Project) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        Self::insert_project_on(&tx, project)?;
        tx.commit()?;
        Ok(())
    }

    fn insert_project_on(conn: &Connection, project: &Project) -> Result<()> {
        conn.execute(
            "INSERT INTO projects (id, name, description, created_at, updated_at, archived, completed, owner_identity, owner_username, is_shared) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                project.id.to_string(),
                project.name,
                project.description,
                project.created_at.to_rfc3339(),
                project.updated_at.to_rfc3339(),
                if project.archived { 1 } else { 0 },
                if project.completed { 1 } else { 0 },
                project.owner_identity,
                project.owner_username,
                if project.is_shared { 1 } else { 0 }
            ],
        )?;
        Self::log_change_on(conn, "project", &project.id.to_string(), "create")?;
        Ok(())
    }

    /// Creates a Campaign and every Quest/step from a validated blueprint as
    /// one transaction, preventing partially imported templates.
    pub fn insert_campaign_template(
        &self,
        project: &Project,
        task_trees: &[(Task, Vec<Task>)],
    ) -> Result<()> {
        for (parent, steps) in task_trees {
            if parent.project_id != Some(project.id) || parent.parent_task_id.is_some() {
                return Err(anyhow::anyhow!(
                    "Every template Quest must be a parent in the new Campaign"
                ));
            }
            if steps.iter().any(|step| {
                step.project_id != Some(project.id) || step.parent_task_id != Some(parent.id)
            }) {
                return Err(anyhow::anyhow!(
                    "Every template step must belong to its Quest and Campaign"
                ));
            }
        }

        let tx = self.conn.unchecked_transaction()?;
        Self::insert_project_on(&tx, project)?;
        for (parent, steps) in task_trees {
            Self::insert_task_on(&tx, parent)?;
            for step in steps {
                Self::insert_task_on(&tx, step)?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn get_projects(&self) -> Result<Vec<Project>> {
        let mut stmt = self.conn.prepare("SELECT id, name, description, created_at, updated_at, archived, completed, owner_identity, owner_username, is_shared FROM projects")?;
        let rows = stmt.query_map([], |row| {
            let id_str: String = row.get(0)?;
            let name: String = row.get(1)?;
            let description: Option<String> = row.get(2)?;
            let created_str: String = row.get(3)?;
            let updated_str: String = row.get(4)?;
            let archived_int: i32 = row.get(5)?;
            let completed_int: i32 = row.get(6)?;
            let owner_identity: Option<String> = row.get(7)?;
            let owner_username: Option<String> = row.get(8)?;
            let is_shared_int: i32 = row.get(9)?;

            let id = Uuid::parse_str(&id_str).map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
            let created_at = DateTime::parse_from_rfc3339(&created_str)
                .map(|dt| dt.with_timezone(&Utc))
                .map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
            let updated_at = DateTime::parse_from_rfc3339(&updated_str)
                .map(|dt| dt.with_timezone(&Utc))
                .unwrap_or(created_at);

            Ok(Project {
                id,
                name,
                description,
                created_at,
                updated_at,
                archived: archived_int != 0,
                completed: completed_int != 0,
                owner_identity,
                owner_username,
                is_shared: is_shared_int != 0,
            })
        })?;

        let mut projects = Vec::new();
        for r in rows {
            projects.push(r?);
        }
        Ok(projects)
    }

    pub fn update_project(&self, project: &Project) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "UPDATE projects SET name = ?1, description = ?2, updated_at = ?3, archived = ?4, completed = ?5, owner_identity = ?6, owner_username = ?7, is_shared = ?8 WHERE id = ?9",
            params![
                project.name,
                project.description,
                Utc::now().to_rfc3339(),
                if project.archived { 1 } else { 0 },
                if project.completed { 1 } else { 0 },
                project.owner_identity,
                project.owner_username,
                if project.is_shared { 1 } else { 0 },
                project.id.to_string()
            ],
        )?;
        Self::log_change_on(&tx, "project", &project.id.to_string(), "update")?;
        tx.commit()?;
        Ok(())
    }

    pub fn delete_project_permanently(&self, id: Uuid) -> Result<()> {
        let project = self.get_projects()?.into_iter().find(|p| p.id == id);
        let tx = self.conn.unchecked_transaction()?;
        if let Some(project) = project {
            if let Ok(content_json) = serde_json::to_string(&project) {
                Self::create_revision_on(&tx, "project", &id.to_string(), &content_json)?;
            }
        }
        // Tombstone antes de borrar — los otros dispositivos necesitan saber que este proyecto ya no existe
        Self::log_change_on(&tx, "project", &id.to_string(), "delete")?;
        tx.execute(
            "DELETE FROM projects WHERE id = ?1",
            params![id.to_string()],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn insert_task(&self, task: &Task) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        Self::insert_task_on(&tx, task)?;
        tx.commit()?;
        Ok(())
    }

    /// Inserts a recurring quest and all of its reusable steps as one unit.
    /// Either every task and outbox entry is committed, or none of them are.
    pub fn insert_task_tree(&self, parent: &Task, steps: &[Task]) -> Result<()> {
        if parent.parent_task_id.is_some() {
            return Err(anyhow::anyhow!(
                "A task tree parent cannot itself be a step"
            ));
        }
        if steps.iter().any(|step| {
            step.parent_task_id != Some(parent.id) || step.project_id != parent.project_id
        }) {
            return Err(anyhow::anyhow!(
                "Every recurring step must belong to its new parent and campaign"
            ));
        }

        let tx = self.conn.unchecked_transaction()?;
        Self::insert_task_on(&tx, parent)?;
        for step in steps {
            Self::insert_task_on(&tx, step)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Atomically inserts imported calendar events that are not already present.
    /// Stable event-derived task IDs make repeated imports idempotent.
    pub fn insert_calendar_tasks_if_missing(
        &self,
        project_id: Uuid,
        tasks: &[Task],
    ) -> Result<usize> {
        if tasks
            .iter()
            .any(|task| task.project_id != Some(project_id) || task.parent_task_id.is_some())
        {
            return Err(anyhow::anyhow!(
                "Calendar imports must create parent Quests in the selected Campaign"
            ));
        }
        let mut seen = std::collections::HashSet::new();
        if tasks.iter().any(|task| !seen.insert(task.id)) {
            return Err(anyhow::anyhow!(
                "Calendar import contains duplicate event identifiers"
            ));
        }

        let tx = self.conn.unchecked_transaction()?;
        let mut inserted = 0usize;
        for task in tasks {
            let exists = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM tasks WHERE id = ?1)",
                params![task.id.to_string()],
                |row| row.get::<_, i32>(0),
            )? != 0;
            if !exists {
                Self::insert_task_on(&tx, task)?;
                inserted += 1;
            }
        }
        tx.commit()?;
        Ok(inserted)
    }

    /// Explicit reconciliation updates calendar-owned fields on matching stable
    /// IDs and marks cancellations visibly without deleting or completing Quests.
    pub fn reconcile_calendar_tasks(
        &self,
        project_id: Uuid,
        tasks: &[Task],
        cancelled_task_ids: &[Uuid],
    ) -> Result<CalendarReconcileResult> {
        if tasks
            .iter()
            .any(|task| task.project_id != Some(project_id) || task.parent_task_id.is_some())
        {
            return Err(anyhow::anyhow!(
                "Calendar reconciliation must target parent Quests in one Campaign"
            ));
        }
        let active_ids = tasks
            .iter()
            .map(|task| task.id)
            .collect::<std::collections::HashSet<_>>();
        let cancelled_ids = cancelled_task_ids
            .iter()
            .copied()
            .collect::<std::collections::HashSet<_>>();
        if active_ids.len() != tasks.len()
            || cancelled_ids.len() != cancelled_task_ids.len()
            || cancelled_task_ids.iter().any(|id| active_ids.contains(id))
        {
            return Err(anyhow::anyhow!(
                "Calendar reconciliation contains duplicate event identifiers"
            ));
        }

        let mut result = CalendarReconcileResult::default();
        let mut updates = Vec::<Task>::new();
        let mut inserts = Vec::<Task>::new();
        for imported in tasks {
            match self.find_task_by_id(imported.id)? {
                Some(mut existing) => {
                    let changed = existing.title != imported.title
                        || existing.description != imported.description
                        || existing.due_date != imported.due_date;
                    if changed {
                        existing.title = imported.title.clone();
                        existing.description = imported.description.clone();
                        existing.due_date = imported.due_date;
                        existing.set_date = None;
                        updates.push(existing);
                        result.updated += 1;
                    } else {
                        result.unchanged += 1;
                    }
                }
                None => {
                    inserts.push(imported.clone());
                    result.inserted += 1;
                }
            }
        }
        for task_id in cancelled_task_ids {
            let Some(mut existing) = self.find_task_by_id(*task_id)? else {
                result.unchanged += 1;
                continue;
            };
            if existing.project_id != Some(project_id) || existing.title.starts_with("[Cancelled] ")
            {
                result.unchanged += 1;
                continue;
            }
            existing.title = format!("[Cancelled] {}", existing.title);
            let cancellation_note = "Cancelled in the source calendar.";
            existing.description = Some(match existing.description.as_deref() {
                Some(description) if !description.trim().is_empty() => {
                    format!("{}\n\n{}", description, cancellation_note)
                }
                _ => cancellation_note.to_string(),
            });
            updates.push(existing);
            result.cancelled += 1;
        }

        let tx = self.conn.unchecked_transaction()?;
        for task in &inserts {
            Self::insert_task_on(&tx, task)?;
        }
        for task in &updates {
            Self::update_task_on(&tx, task, task.completed)?;
        }
        tx.commit()?;
        Ok(result)
    }

    /// Checks existence separately because the legacy row decoder uses
    /// `QueryReturnedNoRows` for malformed stored values as well as absence.
    /// Once existence is established, decoding errors must be propagated.
    fn find_task_by_id(&self, id: Uuid) -> Result<Option<Task>> {
        let exists = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM tasks WHERE id = ?1)",
            params![id.to_string()],
            |row| row.get::<_, i32>(0),
        )? != 0;
        if exists {
            Ok(Some(self.get_task_by_id(id)?))
        } else {
            Ok(None)
        }
    }

    fn insert_task_on(conn: &Connection, task: &Task) -> Result<()> {
        let due_date = task.due_date.or(task.set_date);
        conn.execute(
            "INSERT INTO tasks (id, project_id, title, description, due_date, set_date, completed, priority, created_at, updated_at, owner_identity, owner_username, parent_task_id, xp_awarded, recurrence) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                task.id.to_string(),
                task.project_id.map(|id| id.to_string()),
                task.title,
                task.description,
                due_date.map(|d| d.to_rfc3339()),
                Option::<String>::None,
                if task.completed { 1 } else { 0 },
                task.priority.name(),
                task.created_at.to_rfc3339(),
                task.updated_at.to_rfc3339(),
                task.owner_identity,
                task.owner_username,
                task.parent_task_id.map(|id| id.to_string()),
                if task.xp_awarded { 1 } else { 0 },
                task.recurrence.map(|r| r.name()),
            ],
        )?;
        Self::log_change_on(conn, "task", &task.id.to_string(), "create")?;
        if let Ok(content_json) = serde_json::to_string(task) {
            Self::create_revision_on(conn, "task", &task.id.to_string(), &content_json)?;
        }
        Ok(())
    }

    pub fn get_tasks(&self) -> Result<Vec<Task>> {
        let mut stmt = self.conn.prepare("SELECT id, project_id, title, description, due_date, set_date, completed, priority, created_at, updated_at, owner_identity, owner_username, parent_task_id, xp_awarded, recurrence FROM tasks")?;
        let rows = stmt.query_map([], |row| {
            let id_str: String = row.get(0)?;
            let project_id_str: Option<String> = row.get(1)?;
            let title: String = row.get(2)?;
            let description: Option<String> = row.get(3)?;
            let due_str: Option<String> = row.get(4)?;
            let set_str: Option<String> = row.get(5)?;
            let completed_int: i32 = row.get(6)?;
            let priority_str: String = row.get(7)?;
            let created_str: String = row.get(8)?;
            let updated_str: String = row.get(9)?;
            let owner_identity: Option<String> = row.get(10)?;
            let owner_username: Option<String> = row.get(11)?;
            let parent_task_id_str: Option<String> = row.get(12)?;
            let xp_awarded_int: i32 = row.get(13)?;
            let recurrence_str: Option<String> = row.get(14)?;

            let id = Uuid::parse_str(&id_str).map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
            let project_id = match project_id_str {
                Some(p) => {
                    Some(Uuid::parse_str(&p).map_err(|_| rusqlite::Error::QueryReturnedNoRows)?)
                }
                None => None,
            };
            let due_date = match due_str {
                Some(d) => Some(
                    DateTime::parse_from_rfc3339(&d)
                        .map(|dt| dt.with_timezone(&Utc))
                        .map_err(|_| rusqlite::Error::QueryReturnedNoRows)?,
                ),
                None => None,
            };
            let set_date = match set_str {
                Some(d) => Some(
                    DateTime::parse_from_rfc3339(&d)
                        .map(|dt| dt.with_timezone(&Utc))
                        .map_err(|_| rusqlite::Error::QueryReturnedNoRows)?,
                ),
                None => None,
            };
            let (due_date, set_date) = normalize_legacy_task_dates(due_date, set_date);
            let created_at = DateTime::parse_from_rfc3339(&created_str)
                .map(|dt| dt.with_timezone(&Utc))
                .map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
            let updated_at = DateTime::parse_from_rfc3339(&updated_str)
                .map(|dt| dt.with_timezone(&Utc))
                .unwrap_or(created_at);
            let priority = TaskPriority::from_str(&priority_str);
            let parent_task_id = match parent_task_id_str {
                Some(p) => {
                    Some(Uuid::parse_str(&p).map_err(|_| rusqlite::Error::QueryReturnedNoRows)?)
                }
                None => None,
            };

            Ok(Task {
                id,
                project_id,
                title,
                description,
                due_date,
                set_date,
                completed: completed_int != 0,
                priority,
                created_at,
                updated_at,
                owner_identity,
                owner_username,
                parent_task_id,
                xp_awarded: xp_awarded_int != 0,
                recurrence: recurrence_str.as_deref().and_then(RecurrenceType::from_str),
            })
        })?;

        let mut tasks = Vec::new();
        for r in rows {
            tasks.push(r?);
        }
        Ok(tasks)
    }

    pub fn get_tasks_for_project(&self, project_id: Uuid) -> Result<Vec<Task>> {
        let mut stmt = self.conn.prepare("SELECT id, project_id, title, description, due_date, set_date, completed, priority, created_at, updated_at, owner_identity, owner_username, parent_task_id, xp_awarded, recurrence FROM tasks WHERE project_id = ?1")?;
        let rows = stmt.query_map(params![project_id.to_string()], |row| {
            let id_str: String = row.get(0)?;
            let project_id_str: Option<String> = row.get(1)?;
            let title: String = row.get(2)?;
            let description: Option<String> = row.get(3)?;
            let due_str: Option<String> = row.get(4)?;
            let set_str: Option<String> = row.get(5)?;
            let completed_int: i32 = row.get(6)?;
            let priority_str: String = row.get(7)?;
            let created_str: String = row.get(8)?;
            let updated_str: String = row.get(9)?;
            let owner_identity: Option<String> = row.get(10)?;
            let owner_username: Option<String> = row.get(11)?;
            let parent_task_id_str: Option<String> = row.get(12)?;
            let xp_awarded_int: i32 = row.get(13)?;
            let recurrence_str: Option<String> = row.get(14)?;

            let id = Uuid::parse_str(&id_str).map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
            let project_id = match project_id_str {
                Some(p) => {
                    Some(Uuid::parse_str(&p).map_err(|_| rusqlite::Error::QueryReturnedNoRows)?)
                }
                None => None,
            };
            let due_date = match due_str {
                Some(d) => Some(
                    DateTime::parse_from_rfc3339(&d)
                        .map(|dt| dt.with_timezone(&Utc))
                        .map_err(|_| rusqlite::Error::QueryReturnedNoRows)?,
                ),
                None => None,
            };
            let set_date = match set_str {
                Some(d) => Some(
                    DateTime::parse_from_rfc3339(&d)
                        .map(|dt| dt.with_timezone(&Utc))
                        .map_err(|_| rusqlite::Error::QueryReturnedNoRows)?,
                ),
                None => None,
            };
            let (due_date, set_date) = normalize_legacy_task_dates(due_date, set_date);
            let created_at = DateTime::parse_from_rfc3339(&created_str)
                .map(|dt| dt.with_timezone(&Utc))
                .map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
            let updated_at = DateTime::parse_from_rfc3339(&updated_str)
                .map(|dt| dt.with_timezone(&Utc))
                .unwrap_or(created_at);
            let priority = TaskPriority::from_str(&priority_str);
            let parent_task_id = match parent_task_id_str {
                Some(p) => {
                    Some(Uuid::parse_str(&p).map_err(|_| rusqlite::Error::QueryReturnedNoRows)?)
                }
                None => None,
            };
            Ok(Task {
                id,
                project_id,
                title,
                description,
                due_date,
                set_date,
                completed: completed_int != 0,
                priority,
                created_at,
                updated_at,
                owner_identity,
                owner_username,
                parent_task_id,
                xp_awarded: xp_awarded_int != 0,
                recurrence: recurrence_str.as_deref().and_then(RecurrenceType::from_str),
            })
        })?;
        let mut tasks = Vec::new();
        for r in rows {
            tasks.push(r?);
        }
        Ok(tasks)
    }

    pub fn update_task(&self, task: &Task) -> Result<()> {
        let old_task = self.get_task_by_id(task.id).ok();
        let was_completed = old_task.map(|t| t.completed).unwrap_or(false);

        let tx = self.conn.unchecked_transaction()?;
        Self::update_task_on(&tx, task, was_completed)?;
        tx.commit()?;
        Ok(())
    }

    fn update_task_on(conn: &Connection, task: &Task, was_completed: bool) -> Result<()> {
        let due_date = task.due_date.or(task.set_date);
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE tasks SET project_id = ?1, title = ?2, description = ?3, due_date = ?4, set_date = ?5, completed = ?6, priority = ?7, updated_at = ?8, owner_identity = ?9, owner_username = ?10, parent_task_id = ?11, xp_awarded = ?12, recurrence = ?13 WHERE id = ?14",
            params![
                task.project_id.map(|id| id.to_string()),
                task.title,
                task.description,
                due_date.map(|d| d.to_rfc3339()),
                Option::<String>::None,
                if task.completed { 1 } else { 0 },
                task.priority.name(),
                now,
                task.owner_identity,
                task.owner_username,
                task.parent_task_id.map(|id| id.to_string()),
                if task.xp_awarded { 1 } else { 0 },
                task.recurrence.map(|r| r.name()),
                task.id.to_string()
            ],
        )?;

        // si pasó de incompleta a completa, el log va como "complete" — el sync server distingue ambos eventos
        let op = if task.completed && !was_completed {
            "complete"
        } else {
            "update"
        };
        Self::log_change_on(conn, "task", &task.id.to_string(), op)?;
        if let Ok(content_json) = serde_json::to_string(task) {
            Self::create_revision_on(conn, "task", &task.id.to_string(), &content_json)?;
        }
        Ok(())
    }

    pub fn delete_task(&self, id: Uuid) -> Result<()> {
        let task = self.get_task_by_id(id).ok();
        let tx = self.conn.unchecked_transaction()?;
        if let Some(task) = task {
            if let Ok(content_json) = serde_json::to_string(&task) {
                Self::create_revision_on(&tx, "task", &id.to_string(), &content_json)?;
            }
        }
        // Tombstone — sin esto la tarea resucita en el próximo pull desde otro dispositivo
        Self::log_change_on(&tx, "task", &id.to_string(), "delete")?;
        tx.execute("DELETE FROM tasks WHERE id = ?1", params![id.to_string()])?;
        tx.commit()?;
        Ok(())
    }

    pub fn insert_note(&self, note: &Note) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO notes (id, project_id, title, markdown_content, created_at, updated_at, sharing_permission, codex_id, owner_identity) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                note.id.to_string(),
                note.project_id.map(|id| id.to_string()),
                note.title,
                note.markdown_content,
                note.created_at.to_rfc3339(),
                note.updated_at.to_rfc3339(),
                note.sharing_permission,
                note.codex_id.map(|id| id.to_string()),
                note.owner_identity.as_deref()
            ],
        )?;
        Self::log_change_on(&tx, "note", &note.id.to_string(), "create")?;
        if let Ok(content_json) = serde_json::to_string(note) {
            Self::create_revision_on(&tx, "note", &note.id.to_string(), &content_json)?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn get_notes(&self) -> Result<Vec<Note>> {
        let mut stmt = self.conn.prepare("SELECT id, project_id, title, markdown_content, created_at, updated_at, sharing_permission, codex_id, owner_identity FROM notes")?;
        let rows = stmt.query_map([], |row| {
            let id_str: String = row.get(0)?;
            let project_id_str: Option<String> = row.get(1)?;
            let title: String = row.get(2)?;
            let content: String = row.get(3)?;
            let created_str: String = row.get(4)?;
            let updated_str: String = row.get(5)?;
            let sharing_permission: String = row.get(6)?;
            let codex_id_str: Option<String> = row.get(7)?;
            let owner_identity: Option<String> = row.get(8)?;

            let id = Uuid::parse_str(&id_str).map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
            let project_id = match project_id_str {
                Some(p) => {
                    Some(Uuid::parse_str(&p).map_err(|_| rusqlite::Error::QueryReturnedNoRows)?)
                }
                None => None,
            };
            let created_at = DateTime::parse_from_rfc3339(&created_str)
                .map(|dt| dt.with_timezone(&Utc))
                .map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
            let updated_at = DateTime::parse_from_rfc3339(&updated_str)
                .map(|dt| dt.with_timezone(&Utc))
                .map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
            let codex_id = match codex_id_str {
                Some(c) => {
                    Some(Uuid::parse_str(&c).map_err(|_| rusqlite::Error::QueryReturnedNoRows)?)
                }
                None => None,
            };

            Ok(Note {
                id,
                project_id,
                title,
                markdown_content: content,
                created_at,
                updated_at,
                sharing_permission,
                codex_id,
                owner_identity,
            })
        })?;

        let mut notes = Vec::new();
        for r in rows {
            notes.push(r?);
        }
        Ok(notes)
    }

    pub fn get_notes_for_project(&self, project_id: Uuid) -> Result<Vec<Note>> {
        let mut stmt = self.conn.prepare("SELECT id, project_id, title, markdown_content, created_at, updated_at, sharing_permission, codex_id, owner_identity FROM notes WHERE project_id = ?1")?;
        let rows = stmt.query_map(params![project_id.to_string()], |row| {
            let id_str: String = row.get(0)?;
            let project_id_str: Option<String> = row.get(1)?;
            let title: String = row.get(2)?;
            let content: String = row.get(3)?;
            let created_str: String = row.get(4)?;
            let updated_str: String = row.get(5)?;
            let sharing_permission: String = row.get(6)?;
            let codex_id_str: Option<String> = row.get(7)?;
            let owner_identity: Option<String> = row.get(8)?;

            let id = Uuid::parse_str(&id_str).map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
            let project_id = match project_id_str {
                Some(p) => {
                    Some(Uuid::parse_str(&p).map_err(|_| rusqlite::Error::QueryReturnedNoRows)?)
                }
                None => None,
            };
            let created_at = DateTime::parse_from_rfc3339(&created_str)
                .map(|dt| dt.with_timezone(&Utc))
                .map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
            let updated_at = DateTime::parse_from_rfc3339(&updated_str)
                .map(|dt| dt.with_timezone(&Utc))
                .map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
            let codex_id = match codex_id_str {
                Some(c) => {
                    Some(Uuid::parse_str(&c).map_err(|_| rusqlite::Error::QueryReturnedNoRows)?)
                }
                None => None,
            };
            Ok(Note {
                id,
                project_id,
                title,
                markdown_content: content,
                created_at,
                updated_at,
                sharing_permission,
                codex_id,
                owner_identity,
            })
        })?;
        let mut notes = Vec::new();
        for r in rows {
            notes.push(r?);
        }
        Ok(notes)
    }

    pub fn update_note(&self, note: &Note) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        Self::update_note_on(&tx, note)?;
        tx.commit()?;
        Ok(())
    }

    fn update_note_on(conn: &Connection, note: &Note) -> Result<()> {
        let updated_at = Utc::now();
        conn.execute(
            "UPDATE notes SET project_id = ?1, title = ?2, markdown_content = ?3, updated_at = ?4, sharing_permission = ?5, codex_id = ?6 WHERE id = ?7",
            params![
                note.project_id.map(|id| id.to_string()),
                note.title,
                note.markdown_content,
                updated_at.to_rfc3339(),
                note.sharing_permission,
                note.codex_id.map(|id| id.to_string()),
                note.id.to_string()
            ],
        )?;
        Self::log_change_on(conn, "note", &note.id.to_string(), "update")?;
        let mut revision_note = note.clone();
        revision_note.updated_at = updated_at;
        if let Ok(content_json) = serde_json::to_string(&revision_note) {
            Self::create_revision_on(conn, "note", &note.id.to_string(), &content_json)?;
        }
        Ok(())
    }

    pub fn update_shared_scroll(
        &self,
        note_id: Uuid,
        identity: &str,
        expected: (Uuid, &str, &str),
        updated: (Uuid, &str, &str),
    ) -> Result<bool> {
        let tx = rusqlite::Transaction::new_unchecked(&self.conn, rusqlite::TransactionBehavior::Immediate)?;
        let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM notes WHERE id = ?1)",
            [note_id.to_string()], |row| row.get(0))?;
        if !exists { return Ok(false); }
        let mut note = self.get_note_by_id(note_id)?;
        let (project_id, title, content) = expected;
        if updated.0 != project_id
            || note.project_id != Some(project_id)
            || note.title != title
            || !note.markdown_content.lines().eq(content.lines())
            || (note.sharing_permission == "read_only" && note.owner_identity.as_deref() != Some(identity))
            || !matches!(self.get_member_role(&project_id.to_string(), identity)?.as_deref(),
                Some("Owner" | "Steward" | "Companion"))
        {
            return Ok(false);
        }
        note.title = updated.1.to_string();
        note.markdown_content = updated.2.to_string();
        Self::update_note_on(&tx, &note)?;
        tx.commit()?;
        Ok(true)
    }

    pub fn move_note(&self, note_id: Uuid, project_id: Uuid, codex_id: Option<Uuid>) -> Result<()> {
        if let Some(codex_id) = codex_id {
            let codex_project_id: String = self.conn.query_row(
                "SELECT project_id FROM codices WHERE id = ?1",
                params![codex_id.to_string()],
                |row| row.get(0),
            )?;
            if codex_project_id != project_id.to_string() {
                return Err(anyhow::anyhow!(
                    "Cannot move scroll: the selected codex belongs to another campaign"
                ));
            }
        }

        let mut note = self.get_note_by_id(note_id)?;
        note.project_id = Some(project_id);
        note.codex_id = codex_id;
        self.update_note(&note)
    }

    pub fn delete_note(&self, id: Uuid) -> Result<()> {
        let note = self.get_note_by_id(id).ok();
        let tx = self.conn.unchecked_transaction()?;
        if let Some(note) = note {
            if let Ok(content_json) = serde_json::to_string(&note) {
                Self::create_revision_on(&tx, "note", &id.to_string(), &content_json)?;
            }
        }
        Self::log_change_on(&tx, "note", &id.to_string(), "delete")?;
        tx.execute("DELETE FROM notes WHERE id = ?1", params![id.to_string()])?;
        tx.commit()?;
        Ok(())
    }

    pub fn insert_xp_event(&self, event: &XPEvent) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO xp_events (id, event_type, xp_gained, timestamp) VALUES (?1, ?2, ?3, ?4)",
            params![
                event.id.to_string(),
                event.event_type,
                event.xp_gained,
                event.timestamp.to_rfc3339()
            ],
        )?;
        Self::log_change_on(&tx, "xp_event", &event.id.to_string(), "create")?;
        tx.commit()?;
        Ok(())
    }

    pub fn insert_journal_entry(&self, entry: &JournalEntry) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO journal_entries (id, project_id, entry_date, content, created_at, updated_at, visibility, author_username) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                entry.id.to_string(),
                entry.project_id.to_string(),
                entry.entry_date.to_string(),
                entry.content,
                entry.created_at.to_rfc3339(),
                entry.updated_at.to_rfc3339(),
                entry.visibility,
                entry.author_username
            ],
        )?;
        Self::log_change_on(&tx, "journal_entry", &entry.id.to_string(), "create")?;
        tx.commit()?;
        Ok(())
    }

    pub fn update_journal_entry(&self, id: Uuid, content: &str) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "UPDATE journal_entries SET content = ?1, updated_at = ?2 WHERE id = ?3",
            params![content, Utc::now().to_rfc3339(), id.to_string()],
        )?;
        Self::log_change_on(&tx, "journal_entry", &id.to_string(), "update")?;
        tx.commit()?;
        Ok(())
    }

    pub fn update_journal_visibility(&self, id: Uuid, visibility: &str) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "UPDATE journal_entries SET visibility = ?1, updated_at = ?2 WHERE id = ?3",
            params![visibility, Utc::now().to_rfc3339(), id.to_string()],
        )?;
        Self::log_change_on(&tx, "journal_entry", &id.to_string(), "update")?;
        tx.commit()?;
        Ok(())
    }

    pub fn get_journal_entries(&self) -> Result<Vec<JournalEntry>> {
        let mut stmt = self.conn.prepare("SELECT id, project_id, entry_date, content, created_at, updated_at, visibility, author_username FROM journal_entries ORDER BY created_at DESC")?;
        let rows = stmt.query_map([], |row| {
            let id_str: String = row.get(0)?;
            let project_id_str: String = row.get(1)?;
            let date_str: String = row.get(2)?;
            let content: String = row.get(3)?;
            let created_str: String = row.get(4)?;
            let updated_str: String = row.get(5)?;
            let visibility: String = row.get(6)?;
            let author_username: String = row.get(7)?;

            let id = Uuid::parse_str(&id_str).map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
            let project_id = Uuid::parse_str(&project_id_str)
                .map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
            let entry_date = NaiveDate::parse_from_str(&date_str, "%Y-%m-%d")
                .map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
            let created_at = DateTime::parse_from_rfc3339(&created_str)
                .map(|dt| dt.with_timezone(&Utc))
                .map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
            let updated_at = DateTime::parse_from_rfc3339(&updated_str)
                .map(|dt| dt.with_timezone(&Utc))
                .unwrap_or(created_at);

            Ok(JournalEntry {
                id,
                project_id,
                entry_date,
                content,
                created_at,
                updated_at,
                visibility,
                author_username,
            })
        })?;

        let mut entries = Vec::new();
        for r in rows {
            entries.push(r?);
        }
        Ok(entries)
    }

    pub fn get_journal_entries_for_project(&self, project_id: Uuid) -> Result<Vec<JournalEntry>> {
        let entries = self.get_journal_entries()?;
        let filtered = entries
            .into_iter()
            .filter(|e| e.project_id == project_id)
            .collect();
        Ok(filtered)
    }

    pub fn get_zen_tree(&self) -> Result<ZenTree> {
        let mut stmt = self.conn.prepare(
            "SELECT id, growth, health, stage, last_watered, water_today, COALESCE(total_waterings, 0) FROM zen_tree LIMIT 1",
        )?;
        let tree = stmt.query_row([], |row| {
            let id_str: String = row.get(0)?;
            let growth: i32 = row.get(1)?;
            let health: i32 = row.get(2)?;
            let stage: i32 = row.get(3)?;
            let last_watered_str: Option<String> = row.get(4)?;
            let water_today: i32 = row.get(5)?;
            let total_waterings: i32 = row.get(6)?;

            let id = Uuid::parse_str(&id_str).map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
            let last_watered = last_watered_str.and_then(|s| {
                DateTime::parse_from_rfc3339(&s)
                    .map(|dt| dt.with_timezone(&Utc))
                    .ok()
            });

            Ok(ZenTree {
                id,
                growth,
                health,
                stage,
                last_watered,
                water_today,
                total_waterings,
            })
        })?;
        Ok(tree)
    }

    pub fn update_zen_tree(&self, tree: &ZenTree) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "UPDATE zen_tree SET growth = ?1, health = ?2, stage = ?3, last_watered = ?4, water_today = ?5, total_waterings = ?6 WHERE id = ?7",
            params![
                tree.growth,
                tree.health,
                tree.stage,
                tree.last_watered.map(|dt| dt.to_rfc3339()),
                tree.water_today,
                tree.total_waterings,
                tree.id.to_string(),
            ],
        )?;
        Self::log_change_on(&tx, "zen_tree", &tree.id.to_string(), "update")?;
        tx.commit()?;
        Ok(())
    }

    pub fn get_streak(&self) -> Result<Streak> {
        let mut stmt = self.conn.prepare(
            "SELECT id, current_streak, best_streak, last_active_day FROM streaks LIMIT 1",
        )?;
        let streak = stmt.query_row([], |row| {
            let id: String = row.get(0)?;
            let current_streak: i32 = row.get(1)?;
            let best_streak: i32 = row.get(2)?;
            let last_active_day_str: Option<String> = row.get(3)?;

            let last_active_day =
                last_active_day_str.and_then(|s| NaiveDate::parse_from_str(&s, "%Y-%m-%d").ok());

            Ok(Streak {
                id,
                current_streak,
                best_streak,
                last_active_day,
            })
        })?;
        Ok(streak)
    }

    pub fn update_streak(&self, streak: &Streak) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "UPDATE streaks SET current_streak = ?1, best_streak = ?2, last_active_day = ?3 WHERE id = ?4",
            params![
                streak.current_streak,
                streak.best_streak,
                streak.last_active_day.map(|d| d.format("%Y-%m-%d").to_string()),
                streak.id,
            ],
        )?;
        Self::log_change_on(&tx, "streak", &streak.id, "upsert")?;
        tx.commit()?;
        Ok(())
    }

    pub fn get_achievements(&self) -> Result<Vec<Achievement>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, name, description, unlocked_at FROM achievements")?;
        let rows = stmt.query_map([], |row| {
            let id: String = row.get(0)?;
            let name: String = row.get(1)?;
            let description: String = row.get(2)?;
            let unlocked_str: Option<String> = row.get(3)?;

            let unlocked_at = unlocked_str.and_then(|s| {
                DateTime::parse_from_rfc3339(&s)
                    .map(|dt| dt.with_timezone(&Utc))
                    .ok()
            });

            Ok(Achievement {
                id,
                name,
                description,
                unlocked_at,
            })
        })?;

        let mut achievements = Vec::new();
        for r in rows {
            achievements.push(r?);
        }
        Ok(achievements)
    }

    pub fn unlock_achievement(&self, id: &str) -> Result<()> {
        let now_str = Utc::now().to_rfc3339();
        let tx = self.conn.unchecked_transaction()?;
        let changed = tx.execute(
            "UPDATE achievements SET unlocked_at = ?1 WHERE id = ?2 AND unlocked_at IS NULL",
            params![now_str, id],
        )?;
        if changed > 0 {
            Self::log_change_on(&tx, "achievement", id, "unlock")?;
        }
        tx.commit()?;
        Ok(())
    }

    // Devuelve TODAS las filas, de todos los días. Sólo para sync/full-state y tests: la UI y la
    // lógica de progreso deben usar get_daily_adventures_for(today), porque esta tabla ya no se
    // vacía en el rollover y ahora acumula historial.
    pub fn get_daily_adventures(&self) -> Result<Vec<DailyAdventure>> {
        self.query_daily_adventures(None)
    }

    // Los quests de un día concreto. El rollover ya no borra los del día anterior: ese DELETE no
    // se registraba en el sync_log, así que el otro PC los reenviaba como upsert y reaparecían
    // junto a los de hoy — de ahí los "daily quests duplicados". Ahora se conserva el historial
    // y se filtra por fecha al leer.
    pub fn get_daily_adventures_for(&self, date: NaiveDate) -> Result<Vec<DailyAdventure>> {
        self.query_daily_adventures(Some(date))
    }

    fn query_daily_adventures(&self, date: Option<NaiveDate>) -> Result<Vec<DailyAdventure>> {
        let base = "SELECT id, title, quest_type, target_count, current_count, completed, created_date FROM daily_adventures";
        let sql = match date {
            Some(_) => format!("{} WHERE created_date = ?1", base),
            None => base.to_string(),
        };
        let mut stmt = self.conn.prepare(&sql)?;
        let map_row = |row: &rusqlite::Row<'_>| {
            let id_str: String = row.get(0)?;
            let title: String = row.get(1)?;
            let quest_type: String = row.get(2)?;
            let target_count: i32 = row.get(3)?;
            let current_count: i32 = row.get(4)?;
            let completed_int: i32 = row.get(5)?;
            let created_date_str: String = row.get(6)?;

            let id = Uuid::parse_str(&id_str).map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
            let created_date = NaiveDate::parse_from_str(&created_date_str, "%Y-%m-%d")
                .map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;

            Ok(DailyAdventure {
                id,
                title,
                quest_type,
                target_count,
                current_count,
                completed: completed_int != 0,
                created_date,
            })
        };

        let mut adventures = Vec::new();
        match date {
            Some(d) => {
                let rows = stmt.query_map(params![d.format("%Y-%m-%d").to_string()], map_row)?;
                for r in rows {
                    adventures.push(r?);
                }
            }
            None => {
                let rows = stmt.query_map([], map_row)?;
                for r in rows {
                    adventures.push(r?);
                }
            }
        }
        Ok(adventures)
    }

    pub fn insert_daily_adventure(&self, adv: &DailyAdventure) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        // ON CONFLICT DO NOTHING y no un INSERT a secas: los ids son determinísticos por
        // (fecha, tipo, meta), así que el sync puede haber traído ya el quest de hoy desde el otro
        // PC antes de que check_new_day() lo genere. Sin esto, generarlo revienta por UNIQUE.
        tx.execute(
            "INSERT INTO daily_adventures (id, title, quest_type, target_count, current_count, completed, created_date) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO NOTHING",
            params![
                adv.id.to_string(),
                adv.title,
                adv.quest_type,
                adv.target_count,
                adv.current_count,
                if adv.completed { 1 } else { 0 },
                adv.created_date.format("%Y-%m-%d").to_string(),
            ],
        )?;
        Self::log_change_on(&tx, "daily_adventure", &adv.id.to_string(), "upsert")?;
        tx.commit()?;
        Ok(())
    }

    pub fn update_daily_adventure(&self, adv: &DailyAdventure) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "UPDATE daily_adventures SET current_count = ?1, completed = ?2 WHERE id = ?3",
            params![
                adv.current_count,
                if adv.completed { 1 } else { 0 },
                adv.id.to_string(),
            ],
        )?;
        Self::log_change_on(&tx, "daily_adventure", &adv.id.to_string(), "upsert")?;
        tx.commit()?;
        Ok(())
    }

    pub fn get_statistics(&self) -> Result<Statistics> {
        let tasks_completed: i32 = self.conn.query_row(
            "SELECT count(*) FROM tasks WHERE completed = 1",
            [],
            |row| row.get(0),
        )?;
        let notes_created: i32 = self
            .conn
            .query_row("SELECT count(*) FROM notes", [], |row| row.get(0))?;
        let journal_entries: i32 =
            self.conn
                .query_row("SELECT count(*) FROM journal_entries", [], |row| row.get(0))?;
        let projects_created: i32 =
            self.conn
                .query_row("SELECT count(*) FROM projects", [], |row| row.get(0))?;

        let streak = self.get_streak().unwrap_or(Streak {
            id: "streak_id".to_string(),
            current_streak: 0,
            best_streak: 0,
            last_active_day: None,
        });

        let tree = self.get_zen_tree().unwrap_or(ZenTree {
            id: Uuid::nil(),
            growth: 0,
            health: 100,
            stage: 1,
            last_watered: None,
            water_today: 0,
            total_waterings: 0,
        });

        let achievements_unlocked: i32 = self.conn.query_row(
            "SELECT count(*) FROM achievements WHERE unlocked_at IS NOT NULL",
            [],
            |row| row.get(0),
        )?;
        let total_xp_earned: i32 = self.conn.query_row(
            "SELECT COALESCE(SUM(xp_gained), 0) FROM xp_events",
            [],
            |row| row.get(0),
        )?;

        let focus_hours: f64 = self.conn.query_row(
            "SELECT COALESCE(SUM(duration_mins), 0) / 60.0 FROM focus_sessions",
            [],
            |row| row.get(0),
        )?;
        let sessions_completed: i32 =
            self.conn
                .query_row("SELECT count(*) FROM focus_sessions", [], |row| row.get(0))?;
        let rituals_completed: i32 =
            self.conn
                .query_row("SELECT count(*) FROM ritual_history", [], |row| row.get(0))?;
        let projects_completed: i32 = self.conn.query_row(
            "SELECT count(*) FROM projects WHERE completed = 1",
            [],
            |row| row.get(0),
        )?;
        let milestones_completed: i32 = self.conn.query_row(
            "SELECT count(*) FROM milestones WHERE completed = 1",
            [],
            |row| row.get(0),
        )?;

        let most_productive_day: String = self.conn.query_row(
            "SELECT date(timestamp) as d, SUM(xp_gained) as total FROM xp_events GROUP BY d ORDER BY total DESC LIMIT 1",
            [],
            |row| row.get(0)
        ).optional()?.unwrap_or_else(|| "None".to_string());

        let days_elapsed =
            match self
                .conn
                .query_row("SELECT created_at FROM users LIMIT 1", [], |row| {
                    row.get::<_, String>(0)
                }) {
                Ok(created_str) => {
                    if let Ok(created_at) = DateTime::parse_from_rfc3339(&created_str) {
                        let diff = Utc::now()
                            .signed_duration_since(created_at.with_timezone(&Utc))
                            .num_days();
                        diff.max(1)
                    } else {
                        1
                    }
                }
                _ => 1,
            };

        let avg_tasks_per_day = tasks_completed as f64 / days_elapsed as f64;
        let avg_xp_per_day = total_xp_earned as f64 / days_elapsed as f64;

        let sync_count: i32 = self
            .get_setting("sync_count")?
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let backup_count: i32 = self
            .get_setting("backup_count")?
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let conflict_count: i32 = self
            .get_setting("conflict_count")?
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let last_restore: String = self
            .get_setting("last_restore")?
            .unwrap_or_else(|| "Never".to_string());
        let devices_connected = self.get_devices().map(|d| d.len()).unwrap_or(0) as i32;
        let active_devices = self.count_active_devices(5).unwrap_or(0) as i32;

        Ok(Statistics {
            tasks_completed,
            notes_created,
            journal_entries,
            projects_created,
            current_streak: streak.current_streak,
            best_streak: streak.best_streak,
            tree_growth: tree.growth,
            achievements_unlocked,
            total_xp_earned,
            focus_hours,
            sessions_completed,
            rituals_completed,
            projects_completed,
            milestones_completed,
            most_productive_day,
            avg_tasks_per_day,
            avg_xp_per_day,
            sync_count,
            backup_count,
            devices_connected,
            active_devices,
            last_restore,
            conflict_count,
        })
    }

    pub fn insert_focus_session(&self, sess: &FocusSession) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO focus_sessions (id, project_id, task_id, duration_mins, xp_gained, completed_at, soundscape, owner_identity) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                sess.id.to_string(),
                sess.project_id.map(|u| u.to_string()),
                sess.task_id.map(|u| u.to_string()),
                sess.duration_mins,
                sess.xp_gained,
                sess.completed_at.to_rfc3339(),
                sess.soundscape,
                sess.owner_identity,
            ],
        )?;
        Self::log_change_on(&tx, "focus_session", &sess.id.to_string(), "insert")?;
        tx.commit()?;
        Ok(())
    }

    pub fn get_focus_sessions(&self) -> Result<Vec<FocusSession>> {
        let mut stmt = self.conn.prepare("SELECT id, project_id, task_id, duration_mins, xp_gained, completed_at, soundscape, owner_identity FROM focus_sessions")?;
        let rows = stmt.query_map([], |row| {
            let id_str: String = row.get(0)?;
            let proj_str: Option<String> = row.get(1)?;
            let task_str: Option<String> = row.get(2)?;
            let duration_mins: i32 = row.get(3)?;
            let xp_gained: i32 = row.get(4)?;
            let completed_str: String = row.get(5)?;
            let soundscape: String = row.get(6)?;
            let owner_identity: Option<String> = row.get(7)?;

            let id = Uuid::parse_str(&id_str).map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
            let project_id = proj_str.and_then(|s| Uuid::parse_str(&s).ok());
            let task_id = task_str.and_then(|s| Uuid::parse_str(&s).ok());
            let completed_at = DateTime::parse_from_rfc3339(&completed_str)
                .map(|dt| dt.with_timezone(&Utc))
                .map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;

            Ok(FocusSession {
                id,
                project_id,
                task_id,
                duration_mins,
                xp_gained,
                completed_at,
                soundscape,
                owner_identity,
            })
        })?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    pub fn get_last_soundscape_used(&self) -> Result<String> {
        let res: Option<String> = self
            .conn
            .query_row(
                "SELECT soundscape FROM focus_sessions ORDER BY completed_at DESC LIMIT 1",
                [],
                |row| row.get(0),
            )
            .optional()?;
        Ok(res.unwrap_or_else(|| "None".to_string()))
    }

    pub fn get_favorite_soundscape(&self) -> Result<String> {
        let res: Option<String> = self.conn.query_row(
            "SELECT soundscape FROM focus_sessions GROUP BY soundscape ORDER BY count(*) DESC LIMIT 1",
            [],
            |row| row.get(0)
        ).optional()?;
        Ok(res.unwrap_or_else(|| "None".to_string()))
    }

    pub fn get_most_productive_soundscape(&self) -> Result<String> {
        let res: Option<String> = self.conn.query_row(
            "SELECT soundscape FROM focus_sessions GROUP BY soundscape ORDER BY SUM(xp_gained) DESC LIMIT 1",
            [],
            |row| row.get(0)
        ).optional()?;
        Ok(res.unwrap_or_else(|| "None".to_string()))
    }

    pub fn count_focus_sessions_with_soundscape(&self, s_names: &[&str]) -> Result<i32> {
        if s_names.is_empty() {
            return Ok(0);
        }
        let placeholders = s_names.iter().map(|_| "?").collect::<Vec<_>>().join(",");
        let query = format!(
            "SELECT count(*) FROM focus_sessions WHERE soundscape IN ({})",
            placeholders
        );
        let mut stmt = self.conn.prepare(&query)?;

        let params = rusqlite::params_from_iter(s_names.iter().map(|s| s.to_string()));
        let count: i32 = stmt.query_row(params, |row| row.get(0))?;
        Ok(count)
    }

    pub fn count_unique_soundscapes_used(&self) -> Result<i32> {
        Ok(self.get_unique_soundscapes_used()?.len() as i32)
    }

    pub fn get_unique_soundscapes_used(&self) -> Result<Vec<String>> {
        let soundscapes = crate::audio::soundscapes::ATMOSPHERE_ACHIEVEMENT_SOUNDSCAPES;
        let placeholders = soundscapes
            .iter()
            .map(|_| "?")
            .collect::<Vec<_>>()
            .join(",");
        let query = format!(
            "SELECT DISTINCT soundscape FROM focus_sessions WHERE soundscape IN ({})",
            placeholders
        );
        let mut stmt = self.conn.prepare(&query)?;
        let params = rusqlite::params_from_iter(soundscapes.iter().copied());
        let rows = stmt.query_map(params, |row| row.get::<_, String>(0))?;
        let mut used = Vec::new();
        for row in rows {
            used.push(row?);
        }
        Ok(used)
    }

    pub fn get_max_focus_session_duration(&self) -> Result<i32> {
        let max: i32 = self.conn.query_row(
            "SELECT COALESCE(MAX(duration_mins), 0) FROM focus_sessions",
            [],
            |row| row.get(0),
        )?;
        Ok(max)
    }

    pub fn count_completed_tasks_where(&self, predicate: &str) -> Result<i32> {
        let query = format!(
            "SELECT count(*) FROM tasks WHERE completed = 1 AND {}",
            predicate
        );
        let count: i32 = self.conn.query_row(&query, [], |row| row.get(0))?;
        Ok(count)
    }

    pub fn hydration_total_glasses(&self) -> Result<i32> {
        let count: i32 = self.conn.query_row(
            "SELECT COALESCE(SUM(count), 0) FROM hydration_log",
            [],
            |row| row.get(0),
        )?;
        Ok(count)
    }

    pub fn hydration_goal_days(&self) -> Result<i32> {
        let count: i32 = self.conn.query_row(
            "SELECT count(*) FROM hydration_log WHERE reward_given != 0",
            [],
            |row| row.get(0),
        )?;
        Ok(count)
    }

    pub fn hydration_max_glasses_day(&self) -> Result<i32> {
        let count: i32 = self.conn.query_row(
            "SELECT COALESCE(MAX(count), 0) FROM hydration_log",
            [],
            |row| row.get(0),
        )?;
        Ok(count)
    }

    pub fn count_shared_projects(&self) -> Result<i32> {
        let count: i32 = self.conn.query_row(
            "SELECT count(*) FROM projects WHERE is_shared = 1",
            [],
            |row| row.get(0),
        )?;
        Ok(count)
    }

    pub fn count_chronicle_messages(&self) -> Result<i32> {
        let count: i32 =
            self.conn
                .query_row("SELECT count(*) FROM chronicle_messages", [], |row| {
                    row.get(0)
                })?;
        Ok(count)
    }

    pub fn count_invitations_sent(&self) -> Result<i32> {
        let count: i32 = self
            .conn
            .query_row("SELECT count(*) FROM invitations", [], |row| row.get(0))?;
        Ok(count)
    }

    pub fn count_daily_adventures_completed(&self) -> Result<i32> {
        let count: i32 = self.conn.query_row(
            "SELECT count(*) FROM daily_adventures WHERE completed = 1",
            [],
            |row| row.get(0),
        )?;
        Ok(count)
    }

    pub fn insert_ritual(&self, r: &Ritual) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO rituals (id, name, description, frequency, reward_xp, daily_target, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![r.id, r.name, r.description, r.frequency, r.reward_xp, r.daily_target, r.created_at.to_rfc3339(), r.updated_at.to_rfc3339()],
        )?;
        Self::log_change_on(&tx, "ritual", &r.id, "create")?;
        tx.commit()?;
        Ok(())
    }

    pub fn get_rituals(&self) -> Result<Vec<Ritual>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, description, frequency, reward_xp, daily_target, created_at, updated_at FROM rituals",
        )?;
        let rows = stmt.query_map([], |row| {
            let id: String = row.get(0)?;
            let name: String = row.get(1)?;
            let description: Option<String> = row.get(2)?;
            let frequency: String = row.get(3)?;
            let reward_xp: i32 = row.get(4)?;
            let daily_target: i32 = row.get(5)?;
            let created_str: String = row.get(6)?;
            let updated_str: String = row.get(7)?;

            let created_at = DateTime::parse_from_rfc3339(&created_str)
                .map(|dt| dt.with_timezone(&Utc))
                .map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
            let updated_at = DateTime::parse_from_rfc3339(&updated_str)
                .map(|dt| dt.with_timezone(&Utc))
                .unwrap_or(created_at);

            Ok(Ritual {
                id,
                name,
                description,
                frequency,
                reward_xp,
                daily_target,
                created_at,
                updated_at,
            })
        })?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    pub fn update_ritual(&self, ritual: &Ritual) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        let changed = tx.execute(
            "UPDATE rituals SET name = ?2, description = ?3, frequency = ?4, reward_xp = ?5, daily_target = ?6, updated_at = ?7 WHERE id = ?1",
            params![ritual.id, ritual.name, ritual.description, ritual.frequency, ritual.reward_xp,
                ritual.daily_target, ritual.updated_at.to_rfc3339()],
        )?;
        if changed == 0 { anyhow::bail!("Sidequest not found"); }
        Self::log_change_on(&tx, "ritual", &ritual.id, "update")?;
        tx.commit()?;
        Ok(())
    }

    pub fn delete_ritual(&self, id: &str) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM rituals WHERE id = ?1", params![id])?;
        Self::log_change_on(&tx, "ritual", id, "delete")?;
        tx.commit()?;
        Ok(())
    }

    // Increments today's completion count up to the ritual's daily_target.
    // Returns Some((new_count, target)) when incremented, None when already at target.
    pub fn complete_ritual(
        &self,
        ritual_id: &str,
        date: NaiveDate,
        completed_at: DateTime<Local>,
    ) -> Result<Option<(i32, i32)>> {
        let tx = self.conn.unchecked_transaction()?;
        let target: i32 = tx
            .query_row(
                "SELECT daily_target FROM rituals WHERE id = ?1",
                params![ritual_id],
                |row| row.get(0),
            )
            .unwrap_or(1);

        tx.execute(
            "INSERT OR IGNORE INTO ritual_history (ritual_id, completed_date, completion_count, completed_at) VALUES (?1, ?2, 0, ?3)",
            params![ritual_id, date.to_string(), completed_at.to_rfc3339()],
        )?;

        let changed = tx.execute(
            "UPDATE ritual_history SET completion_count = completion_count + 1, completed_at = ?4 WHERE ritual_id = ?1 AND completed_date = ?2 AND completion_count < ?3",
            params![ritual_id, date.to_string(), target, completed_at.to_rfc3339()],
        )?;

        if changed == 0 {
            tx.commit()?;
            return Ok(None);
        }
        Self::log_change_on(
            &tx,
            "ritual_history",
            &format!("{}__{}", ritual_id, date),
            "create",
        )?;

        let new_count: i32 = tx.query_row(
            "SELECT completion_count FROM ritual_history WHERE ritual_id = ?1 AND completed_date = ?2",
            params![ritual_id, date.to_string()],
            |row| row.get(0),
        ).unwrap_or(1);

        tx.commit()?;
        Ok(Some((new_count, target)))
    }

    // Returns ritual IDs that are fully done today (completion_count >= daily_target).
    pub fn get_ritual_history_for_date(&self, date: NaiveDate) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT rh.ritual_id FROM ritual_history rh
             JOIN rituals r ON r.id = rh.ritual_id
             WHERE rh.completed_date = ?1 AND rh.completion_count >= r.daily_target",
        )?;
        let rows = stmt.query_map(params![date.to_string()], |row| row.get::<_, String>(0))?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    // Returns (completion_count, daily_target) for every ritual for a given date.
    pub fn get_ritual_day_counts(
        &self,
        date: NaiveDate,
    ) -> Result<std::collections::HashMap<String, (i32, i32)>> {
        let mut stmt = self.conn.prepare(
            "SELECT r.id, COALESCE(rh.completion_count, 0), r.daily_target
             FROM rituals r
             LEFT JOIN ritual_history rh ON r.id = rh.ritual_id AND rh.completed_date = ?1",
        )?;
        let rows = stmt.query_map(params![date.to_string()], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i32>(1)?,
                row.get::<_, i32>(2)?,
            ))
        })?;
        let mut map = std::collections::HashMap::new();
        for r in rows.filter_map(|r| r.ok()) {
            map.insert(r.0, (r.1, r.2));
        }
        Ok(map)
    }

    // Consecutive-day streak for one ritual — only fully-completed days count.
    pub fn get_ritual_streak(&self, ritual_id: &str) -> Result<i32> {
        let target: i32 = self
            .conn
            .query_row(
                "SELECT daily_target FROM rituals WHERE id = ?1",
                params![ritual_id],
                |row| row.get(0),
            )
            .unwrap_or(1);

        let mut stmt = self.conn.prepare(
            "SELECT completed_date, completed_at FROM ritual_history WHERE ritual_id = ?1 AND completion_count >= ?2 ORDER BY completed_date DESC",
        )?;
        let rows = stmt.query_map(params![ritual_id, target], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
        })?;
        let schedule = self.get_streak_schedule();
        let dates: std::collections::HashSet<NaiveDate> = rows
            .filter_map(|r| r.ok())
            .filter_map(|(s, completed_at)| {
                let date = NaiveDate::parse_from_str(&s, "%Y-%m-%d").ok()?;
                if let Some(ts) = completed_at {
                    let completed_local = DateTime::parse_from_rfc3339(&ts)
                        .ok()?
                        .with_timezone(&Local);
                    schedule.counts_at(completed_local).then_some(date)
                } else {
                    schedule.counts_date(date).then_some(date)
                }
            })
            .collect();

        if dates.is_empty() {
            return Ok(0);
        }
        let today = chrono::Local::now().date_naive();
        let Some(mut expected) = schedule.anchor_day(today) else {
            return Ok(0);
        };
        // A streak remains active during the current counted day, before today's ritual is
        // completed. In that case, display the run ending on the previous counted day.
        if expected == today && !dates.contains(&today) {
            let Some(previous) = schedule.previous_counted_day(today) else {
                return Ok(0);
            };
            expected = previous;
        }
        let mut streak = 0i32;
        loop {
            if dates.contains(&expected) {
                streak += 1;
                let Some(prev) = schedule.previous_counted_day(expected) else {
                    break;
                };
                expected = prev;
            } else {
                break;
            }
        }
        Ok(streak)
    }

    // Streak for every ritual in one pass — only fully-completed days count.
    pub fn get_all_ritual_streaks(&self) -> Result<std::collections::HashMap<String, i32>> {
        let mut stmt = self.conn.prepare(
            "SELECT rh.ritual_id, rh.completed_date, rh.completed_at
             FROM ritual_history rh
             JOIN rituals r ON r.id = rh.ritual_id
             WHERE rh.completion_count >= r.daily_target
             ORDER BY rh.ritual_id, rh.completed_date DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
            ))
        })?;

        let today = chrono::Local::now().date_naive();
        let schedule = self.get_streak_schedule();
        let mut per_ritual: std::collections::HashMap<
            String,
            std::collections::HashSet<NaiveDate>,
        > = std::collections::HashMap::new();
        for r in rows.filter_map(|r| r.ok()) {
            if let Ok(d) = NaiveDate::parse_from_str(&r.1, "%Y-%m-%d") {
                let counts = if let Some(ts) = r.2 {
                    DateTime::parse_from_rfc3339(&ts)
                        .map(|dt| schedule.counts_at(dt.with_timezone(&Local)))
                        .unwrap_or(false)
                } else {
                    schedule.counts_date(d)
                };
                if counts {
                    per_ritual.entry(r.0).or_default().insert(d);
                }
            }
        }

        let mut out = std::collections::HashMap::new();
        for (id, dates) in per_ritual {
            let Some(mut expected) = schedule.anchor_day(today) else {
                out.insert(id, 0);
                continue;
            };
            // Keep yesterday's consecutive run visible until today's sidequest is completed.
            if expected == today && !dates.contains(&today) {
                let Some(previous) = schedule.previous_counted_day(today) else {
                    out.insert(id, 0);
                    continue;
                };
                expected = previous;
            }
            let mut streak = 0i32;
            loop {
                if dates.contains(&expected) {
                    streak += 1;
                    let Some(prev) = schedule.previous_counted_day(expected) else {
                        break;
                    };
                    expected = prev;
                } else {
                    break;
                }
            }
            out.insert(id, streak);
        }
        Ok(out)
    }

    // ── Hydration ──────────────────────────────────────────────────────────────

    // Returns (count_today, reward_already_given) for today.
    pub fn hydration_get_today(&self) -> Result<(i32, bool)> {
        let today = chrono::Local::now().date_naive().to_string();
        self.conn.execute(
            "INSERT OR IGNORE INTO hydration_log (log_date, count, reward_given) VALUES (?1, 0, 0)",
            params![today],
        )?;
        self.conn
            .query_row(
                "SELECT count, reward_given FROM hydration_log WHERE log_date = ?1",
                params![today],
                |row| Ok((row.get::<_, i32>(0)?, row.get::<_, i32>(1)? != 0)),
            )
            .map_err(Into::into)
    }

    pub fn hydration_last_drink_at(&self) -> Result<Option<DateTime<Utc>>> {
        let today = chrono::Local::now().date_naive().to_string();
        let last_drink_at: Option<String> = self
            .conn
            .query_row(
                "SELECT last_drink_at FROM hydration_log WHERE log_date = ?1",
                params![today],
                |row| row.get(0),
            )
            .optional()?
            .flatten();

        Ok(last_drink_at.and_then(|s| {
            DateTime::parse_from_rfc3339(&s)
                .map(|dt| dt.with_timezone(&Utc))
                .ok()
        }))
    }

    pub fn hydration_drink_at(&self, now: DateTime<Utc>) -> Result<i32> {
        let today = now.with_timezone(&Local).date_naive().to_string();
        let now_str = now.to_rfc3339();
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO hydration_log (log_date, count, reward_given, last_drink_at) VALUES (?1, 1, 0, ?2)
             ON CONFLICT(log_date) DO UPDATE SET count = count + 1, last_drink_at = excluded.last_drink_at",
            params![today, now_str],
        )?;
        Self::log_change_on(&tx, "hydration_log", &today, "upsert")?;
        let count = tx.query_row(
            "SELECT count FROM hydration_log WHERE log_date = ?1",
            params![today],
            |row| row.get(0),
        )?;
        tx.commit()?;
        Ok(count)
    }

    // Increments glass count; returns the new count.
    pub fn hydration_drink(&self) -> Result<i32> {
        self.hydration_drink_at(Utc::now())
    }

    // Marks the daily reward as claimed so it doesn't fire again today.
    pub fn hydration_mark_reward_given(&self) -> Result<()> {
        let today = chrono::Local::now().date_naive().to_string();
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO hydration_log (log_date, count, reward_given) VALUES (?1, 0, 1)
             ON CONFLICT(log_date) DO UPDATE SET reward_given = 1",
            params![today],
        )?;
        Self::log_change_on(&tx, "hydration_log", &today, "upsert")?;
        tx.commit()?;
        Ok(())
    }

    pub fn insert_milestone(&self, m: &Milestone) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO milestones (id, project_id, name, description, completed, xp_reward, created_at, updated_at, tier, template_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                m.id.to_string(),
                m.project_id.to_string(),
                m.name,
                m.description,
                if m.completed { 1 } else { 0 },
                m.xp_reward,
                m.created_at.to_rfc3339(),
                m.updated_at.to_rfc3339(),
                m.tier as i32,
                m.template_id,
            ],
        )?;
        Self::log_change_on(&tx, "milestone", &m.id.to_string(), "create")?;
        tx.commit()?;
        Ok(())
    }

    pub fn get_milestones_for_project(&self, project_id: Uuid) -> Result<Vec<Milestone>> {
        let mut stmt = self.conn.prepare("SELECT id, project_id, name, description, completed, xp_reward, created_at, updated_at, tier, template_id FROM milestones WHERE project_id = ?1")?;
        let rows = stmt.query_map(params![project_id.to_string()], |row| {
            let id_str: String = row.get(0)?;
            let proj_str: String = row.get(1)?;
            let name: String = row.get(2)?;
            let description: Option<String> = row.get(3)?;
            let completed_int: i32 = row.get(4)?;
            let xp_reward: i32 = row.get(5)?;
            let created_str: String = row.get(6)?;
            let updated_str: String = row.get(7)?;
            let tier_int: i32 = row.get(8).unwrap_or(0);
            let template_id: String = row.get(9).unwrap_or_default();

            let id = Uuid::parse_str(&id_str).map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
            let project_id =
                Uuid::parse_str(&proj_str).map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
            let created_at = DateTime::parse_from_rfc3339(&created_str)
                .map(|dt| dt.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now());
            let updated_at = DateTime::parse_from_rfc3339(&updated_str)
                .map(|dt| dt.with_timezone(&Utc))
                .unwrap_or(created_at);

            Ok(Milestone {
                id,
                project_id,
                name,
                description,
                completed: completed_int != 0,
                xp_reward,
                created_at,
                updated_at,
                tier: tier_int.clamp(0, 255) as u8,
                template_id,
            })
        })?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    pub fn update_milestone(&self, m: &Milestone) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "UPDATE milestones SET name = ?1, description = ?2, completed = ?3, xp_reward = ?4, updated_at = ?5, tier = ?6, template_id = ?7 WHERE id = ?8",
            params![
                m.name,
                m.description,
                if m.completed { 1 } else { 0 },
                m.xp_reward,
                Utc::now().to_rfc3339(),
                m.tier as i32,
                m.template_id,
                m.id.to_string(),
            ],
        )?;
        Self::log_change_on(&tx, "milestone", &m.id.to_string(), "update")?;
        tx.commit()?;
        Ok(())
    }

    pub fn delete_milestone(&self, id: Uuid) -> Result<()> {
        let revision = self
            .conn
            .query_row(
                "SELECT json_object(
                'id', id,
                'project_id', project_id,
                'name', name,
                'description', description,
                'completed', completed != 0,
                'xp_reward', xp_reward,
                'created_at', created_at,
                'updated_at', updated_at,
                'tier', tier,
                'template_id', template_id
            ) FROM milestones WHERE id = ?1",
                params![id.to_string()],
                |row| {
                    let content: String = row.get(0)?;
                    Ok(content)
                },
            )
            .ok();
        let tx = self.conn.unchecked_transaction()?;
        if let Some(content) = revision {
            Self::create_revision_on(&tx, "milestone", &id.to_string(), &content)?;
        }
        Self::log_change_on(&tx, "milestone", &id.to_string(), "delete")?;
        tx.execute(
            "DELETE FROM milestones WHERE id = ?1",
            params![id.to_string()],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn get_active_days_for_project(&self, project_id: Uuid) -> Result<i64> {
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM (
                SELECT date(entry_date) as d FROM journal_entries WHERE project_id = ?1
                UNION
                SELECT date(created_at) as d FROM tasks WHERE project_id = ?1
            )",
            params![project_id.to_string()],
            |row| row.get(0),
        )?;
        Ok(count)
    }

    pub fn get_daily_adventures_completed_count(&self) -> Result<i64> {
        let count: i64 = self.conn.query_row(
            "SELECT count(*) FROM xp_events WHERE event_type LIKE 'Daily Quest:%'",
            [],
            |row| row.get(0),
        )?;
        Ok(count)
    }

    pub fn get_unlocked_traits(&self) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare("SELECT id FROM traits")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    pub fn unlock_trait(&self, id: &str) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO traits (id, unlocked_at) VALUES (?1, ?2)",
            params![id, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    pub fn insert_reflection(&self, ref_obj: &DailyReflection) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO reflections (created_date, what_went_well, what_can_improve) VALUES (?1, ?2, ?3)",
            params![ref_obj.created_date.to_string(), ref_obj.what_went_well, ref_obj.what_can_improve],
        )?;
        Ok(())
    }

    pub fn get_reflection_for_date(&self, date: NaiveDate) -> Result<Option<DailyReflection>> {
        let mut stmt = self.conn.prepare("SELECT created_date, what_went_well, what_can_improve FROM reflections WHERE created_date = ?1")?;
        let ref_opt = stmt
            .query_row(params![date.to_string()], |row| {
                let date_str: String = row.get(0)?;
                let what_went_well: String = row.get(1)?;
                let what_can_improve: String = row.get(2)?;
                let created_date = NaiveDate::parse_from_str(&date_str, "%Y-%m-%d")
                    .map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
                Ok(DailyReflection {
                    created_date,
                    what_went_well,
                    what_can_improve,
                })
            })
            .optional()?;
        Ok(ref_opt)
    }

    pub fn get_reflections(&self) -> Result<Vec<DailyReflection>> {
        let mut stmt = self.conn.prepare("SELECT created_date, what_went_well, what_can_improve FROM reflections ORDER BY created_date DESC")?;
        let rows = stmt.query_map([], |row| {
            let date_str: String = row.get(0)?;
            let what_went_well: String = row.get(1)?;
            let what_can_improve: String = row.get(2)?;
            let created_date = NaiveDate::parse_from_str(&date_str, "%Y-%m-%d")
                .map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
            Ok(DailyReflection {
                created_date,
                what_went_well,
                what_can_improve,
            })
        })?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    pub fn get_most_productive_project(&self) -> Result<String> {
        let mut stmt = self.conn.prepare(
            "
            SELECT p.name, COUNT(t.id) as completed_count
            FROM projects p
            JOIN tasks t ON p.id = t.project_id
            WHERE t.completed = 1
            GROUP BY p.id
            ORDER BY completed_count DESC
            LIMIT 1
        ",
        )?;
        let name_opt = stmt
            .query_row([], |row| row.get::<_, String>(0))
            .optional()?;
        Ok(name_opt.unwrap_or_else(|| "None yet".to_string()))
    }

    pub fn get_xp_history(&self) -> Result<Vec<XPEvent>> {
        let mut stmt = self.conn.prepare("SELECT id, event_type, xp_gained, timestamp FROM xp_events ORDER BY timestamp DESC LIMIT 5")?;
        let rows = stmt.query_map([], |row| {
            let id_str: String = row.get(0)?;
            let event_type: String = row.get(1)?;
            let xp_gained: i32 = row.get(2)?;
            let timestamp_str: String = row.get(3)?;

            let id = Uuid::parse_str(&id_str).map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
            let timestamp = DateTime::parse_from_rfc3339(&timestamp_str)
                .map(|dt| dt.with_timezone(&Utc))
                .map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;

            Ok(XPEvent {
                id,
                event_type,
                xp_gained,
                timestamp,
            })
        })?;

        let mut events = Vec::new();
        for r in rows {
            events.push(r?);
        }
        Ok(events)
    }

    pub fn get_task_by_id(&self, id: Uuid) -> Result<Task> {
        let mut stmt = self.conn.prepare("SELECT id, project_id, title, description, due_date, set_date, completed, priority, created_at, updated_at, owner_identity, owner_username, parent_task_id, xp_awarded, recurrence FROM tasks WHERE id = ?1")?;
        let task = stmt.query_row(params![id.to_string()], |row| {
            let id_str: String = row.get(0)?;
            let project_id_str: Option<String> = row.get(1)?;
            let title: String = row.get(2)?;
            let description: Option<String> = row.get(3)?;
            let due_str: Option<String> = row.get(4)?;
            let set_str: Option<String> = row.get(5)?;
            let completed_int: i32 = row.get(6)?;
            let priority_str: String = row.get(7)?;
            let created_str: String = row.get(8)?;
            let updated_str: String = row.get(9)?;
            let owner_identity: Option<String> = row.get(10)?;
            let owner_username: Option<String> = row.get(11)?;
            let parent_task_id_str: Option<String> = row.get(12)?;
            let xp_awarded_int: i32 = row.get(13)?;
            let recurrence_str: Option<String> = row.get(14)?;

            let id = Uuid::parse_str(&id_str).map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
            let project_id = match project_id_str {
                Some(p) => {
                    Some(Uuid::parse_str(&p).map_err(|_| rusqlite::Error::QueryReturnedNoRows)?)
                }
                None => None,
            };
            let due_date = match due_str {
                Some(d) => Some(
                    DateTime::parse_from_rfc3339(&d)
                        .map(|dt| dt.with_timezone(&Utc))
                        .map_err(|_| rusqlite::Error::QueryReturnedNoRows)?,
                ),
                None => None,
            };
            let set_date = match set_str {
                Some(d) => Some(
                    DateTime::parse_from_rfc3339(&d)
                        .map(|dt| dt.with_timezone(&Utc))
                        .map_err(|_| rusqlite::Error::QueryReturnedNoRows)?,
                ),
                None => None,
            };
            let (due_date, set_date) = normalize_legacy_task_dates(due_date, set_date);
            let created_at = DateTime::parse_from_rfc3339(&created_str)
                .map(|dt| dt.with_timezone(&Utc))
                .map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
            let updated_at = DateTime::parse_from_rfc3339(&updated_str)
                .map(|dt| dt.with_timezone(&Utc))
                .unwrap_or(created_at);
            let priority = TaskPriority::from_str(&priority_str);
            let parent_task_id = match parent_task_id_str {
                Some(p) => {
                    Some(Uuid::parse_str(&p).map_err(|_| rusqlite::Error::QueryReturnedNoRows)?)
                }
                None => None,
            };

            Ok(Task {
                id,
                project_id,
                title,
                description,
                due_date,
                set_date,
                completed: completed_int != 0,
                priority,
                created_at,
                updated_at,
                owner_identity,
                owner_username,
                parent_task_id,
                xp_awarded: xp_awarded_int != 0,
                recurrence: recurrence_str.as_deref().and_then(RecurrenceType::from_str),
            })
        })?;
        Ok(task)
    }

    pub fn get_note_by_id(&self, id: Uuid) -> Result<Note> {
        let mut stmt = self.conn.prepare("SELECT id, project_id, title, markdown_content, created_at, updated_at, sharing_permission, codex_id, owner_identity FROM notes WHERE id = ?1")?;
        let note = stmt.query_row(params![id.to_string()], |row| {
            let id_str: String = row.get(0)?;
            let project_id_str: Option<String> = row.get(1)?;
            let title: String = row.get(2)?;
            let content: String = row.get(3)?;
            let created_str: String = row.get(4)?;
            let updated_str: String = row.get(5)?;
            let sharing_permission: String = row.get(6)?;
            let codex_id_str: Option<String> = row.get(7)?;
            let owner_identity: Option<String> = row.get(8)?;

            let id = Uuid::parse_str(&id_str).map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
            let project_id = match project_id_str {
                Some(p) => {
                    Some(Uuid::parse_str(&p).map_err(|_| rusqlite::Error::QueryReturnedNoRows)?)
                }
                None => None,
            };
            let created_at = DateTime::parse_from_rfc3339(&created_str)
                .map(|dt| dt.with_timezone(&Utc))
                .map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
            let updated_at = DateTime::parse_from_rfc3339(&updated_str)
                .map(|dt| dt.with_timezone(&Utc))
                .map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
            let codex_id = match codex_id_str {
                Some(c) => {
                    Some(Uuid::parse_str(&c).map_err(|_| rusqlite::Error::QueryReturnedNoRows)?)
                }
                None => None,
            };

            Ok(Note {
                id,
                project_id,
                title,
                markdown_content: content,
                created_at,
                updated_at,
                sharing_permission,
                codex_id,
                owner_identity,
            })
        })?;
        Ok(note)
    }

    pub fn insert_codex(&self, codex: &Codex) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO codices (id, project_id, name, created_at, updated_at, parent_codex_id, collapsed) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                codex.id.to_string(),
                codex.project_id.to_string(),
                codex.name,
                codex.created_at.to_rfc3339(),
                codex.updated_at.to_rfc3339(),
                codex.parent_codex_id.map(|id| id.to_string()),
                codex.collapsed as i32,
            ],
        )?;
        Self::log_change_on(&tx, "codex", &codex.id.to_string(), "create")?;
        if let Ok(json) = serde_json::to_string(codex) {
            Self::create_revision_on(&tx, "codex", &codex.id.to_string(), &json)?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn get_codices_for_project(&self, project_id: Uuid) -> Result<Vec<Codex>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, name, created_at, updated_at, parent_codex_id, collapsed FROM codices WHERE project_id = ?1 ORDER BY LOWER(name) ASC"
        )?;
        let rows = stmt.query_map(params![project_id.to_string()], |row| {
            let id_str: String = row.get(0)?;
            let pid_str: String = row.get(1)?;
            let name: String = row.get(2)?;
            let created_str: String = row.get(3)?;
            let updated_str: String = row.get(4)?;
            let parent_str: Option<String> = row.get(5)?;
            let collapsed: i32 = row.get(6).unwrap_or(0);
            let id = Uuid::parse_str(&id_str).map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
            let pid =
                Uuid::parse_str(&pid_str).map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
            let created_at = DateTime::parse_from_rfc3339(&created_str)
                .map(|dt| dt.with_timezone(&Utc))
                .map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
            let updated_at = DateTime::parse_from_rfc3339(&updated_str)
                .map(|dt| dt.with_timezone(&Utc))
                .unwrap_or(created_at);
            let parent_codex_id = match parent_str {
                Some(s) => {
                    Some(Uuid::parse_str(&s).map_err(|_| rusqlite::Error::QueryReturnedNoRows)?)
                }
                None => None,
            };
            Ok(Codex {
                id,
                project_id: pid,
                name,
                created_at,
                updated_at,
                parent_codex_id,
                collapsed: collapsed != 0,
            })
        })?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    pub fn get_codex_by_id(&self, id: &str) -> Result<Codex> {
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, name, created_at, updated_at, parent_codex_id, collapsed FROM codices WHERE id = ?1"
        )?;
        let codex = stmt.query_row(params![id], |row| {
            let id_str: String = row.get(0)?;
            let pid_str: String = row.get(1)?;
            let name: String = row.get(2)?;
            let created_str: String = row.get(3)?;
            let updated_str: String = row.get(4)?;
            let parent_str: Option<String> = row.get(5)?;
            let collapsed: i32 = row.get(6).unwrap_or(0);
            let id = Uuid::parse_str(&id_str).map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
            let pid =
                Uuid::parse_str(&pid_str).map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
            let created_at = DateTime::parse_from_rfc3339(&created_str)
                .map(|dt| dt.with_timezone(&Utc))
                .map_err(|_| rusqlite::Error::QueryReturnedNoRows)?;
            let updated_at = DateTime::parse_from_rfc3339(&updated_str)
                .map(|dt| dt.with_timezone(&Utc))
                .unwrap_or(created_at);
            let parent_codex_id = match parent_str {
                Some(s) => {
                    Some(Uuid::parse_str(&s).map_err(|_| rusqlite::Error::QueryReturnedNoRows)?)
                }
                None => None,
            };
            Ok(Codex {
                id,
                project_id: pid,
                name,
                created_at,
                updated_at,
                parent_codex_id,
                collapsed: collapsed != 0,
            })
        })?;
        Ok(codex)
    }

    pub fn set_codex_collapsed(&self, id: Uuid, collapsed: bool) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "UPDATE codices SET collapsed = ?1, updated_at = ?2 WHERE id = ?3",
            params![collapsed as i32, Utc::now().to_rfc3339(), id.to_string()],
        )?;
        Self::log_change_on(&tx, "codex", &id.to_string(), "update")?;
        tx.commit()?;
        Ok(())
    }

    pub fn update_codex_name(&self, id: Uuid, name: &str) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "UPDATE codices SET name = ?1, updated_at = ?2 WHERE id = ?3",
            params![name, Utc::now().to_rfc3339(), id.to_string()],
        )?;
        Self::log_change_on(&tx, "codex", &id.to_string(), "update")?;
        tx.commit()?;
        Ok(())
    }

    pub fn update_codex_parent(&self, id: Uuid, parent_codex_id: Option<Uuid>) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "UPDATE codices SET parent_codex_id = ?1, updated_at = ?2 WHERE id = ?3",
            params![
                parent_codex_id.map(|p| p.to_string()),
                Utc::now().to_rfc3339(),
                id.to_string()
            ],
        )?;
        Self::log_change_on(&tx, "codex", &id.to_string(), "update")?;
        tx.commit()?;
        Ok(())
    }

    pub fn delete_codex(&self, id: Uuid) -> Result<()> {
        let codex = self.get_codex_by_id(&id.to_string()).ok();
        let tx = self.conn.unchecked_transaction()?;
        if let Some(codex) = codex {
            if let Ok(content_json) = serde_json::to_string(&codex) {
                Self::create_revision_on(&tx, "codex", &id.to_string(), &content_json)?;
            }
        }
        Self::log_change_on(&tx, "codex", &id.to_string(), "delete")?;
        // los sub-codices huérfanos suben a raíz en vez de borrarse — el usuario no pierde jerarquía de golpe
        tx.execute(
            "UPDATE codices SET parent_codex_id = NULL WHERE parent_codex_id = ?1",
            params![id.to_string()],
        )?;
        // el ON DELETE SET NULL del schema ya desagrupa las notas — no hace falta UPDATE manual aquí
        tx.execute("DELETE FROM codices WHERE id = ?1", params![id.to_string()])?;
        tx.commit()?;
        Ok(())
    }

    pub fn count_codices(&self) -> Result<i32> {
        let count: i32 = self
            .conn
            .query_row("SELECT count(*) FROM codices", [], |row| row.get(0))?;
        Ok(count)
    }

    // synced=0 al insertar — el motor de sync sólo toma los pendientes; no tocar este default
    pub fn log_change(&self, entity_type: &str, entity_id: &str, operation: &str) -> Result<()> {
        Self::log_change_on(&self.conn, entity_type, entity_id, operation)
    }

    /// Re-publishing existing state is not a new edit. Keep its conflict time,
    /// so a manual reseed cannot resurrect state deleted on another device.
    pub fn queue_existing_state(&self, kind: &str, id: &str, operation: &str) -> Result<()> {
        let pending: bool = self.conn.query_row("SELECT EXISTS(SELECT 1 FROM sync_log WHERE synced=0 AND entity_type=?1 AND entity_id=?2)", params![kind,id], |r| r.get(0))?;
        if pending { return Ok(()); }
        let operation = if operation == "delete" { operation } else { "reseed" };
        let timestamp = self.conn.query_row(
            "SELECT timestamp FROM sync_entity_versions WHERE entity_type=?1 AND entity_id=?2",
            params![kind, id], |r| r.get::<_, String>(0),
        ).optional()?.unwrap_or_else(|| "1970-01-01T00:00:00Z".to_string());
        self.conn.execute("INSERT INTO sync_log (id,entity_type,entity_id,operation,timestamp,synced) VALUES (?1,?2,?3,?4,?5,0)",
            params![Uuid::new_v4().to_string(), kind, id, operation, timestamp])?;
        Ok(())
    }

    pub(crate) fn log_change_on(
        conn: &Connection,
        entity_type: &str,
        entity_id: &str,
        operation: &str,
    ) -> Result<()> {
        let id = Uuid::new_v4().to_string();
        let timestamp = Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO sync_log (id, entity_type, entity_id, operation, timestamp, synced) VALUES (?1, ?2, ?3, ?4, ?5, 0)",
            params![id, entity_type, entity_id, operation, timestamp],
        )?;
        conn.execute(
            "INSERT INTO sync_entity_versions (entity_type,entity_id,timestamp,event_id,deleted) VALUES (?1,?2,?3,?4,?5)
             ON CONFLICT(entity_type,entity_id) DO UPDATE SET timestamp=excluded.timestamp,event_id=excluded.event_id,deleted=excluded.deleted",
            params![entity_type, entity_id, timestamp, id, i32::from(operation == "delete")],
        )?;
        Ok(())
    }

    // el número de revisión se calcula como MAX+1 por entidad, no global — dos entidades distintas pueden tener rev 1
    pub fn create_revision(&self, entity_type: &str, entity_id: &str, content: &str) -> Result<()> {
        Self::create_revision_on(&self.conn, entity_type, entity_id, content)
    }

    pub(crate) fn create_revision_on(
        conn: &Connection,
        entity_type: &str,
        entity_id: &str,
        content: &str,
    ) -> Result<()> {
        let next_rev: i32 = conn.query_row(
            "SELECT COALESCE(MAX(revision_number), 0) + 1 FROM revisions WHERE entity_type = ?1 AND entity_id = ?2",
            params![entity_type, entity_id],
            |row| row.get(0),
        )?;
        let id = Uuid::new_v4().to_string();
        let timestamp = Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO revisions (id, entity_type, entity_id, revision_number, content, timestamp) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, entity_type, entity_id, next_rev, content, timestamp],
        )?;
        Ok(())
    }

    pub fn get_revisions(
        &self,
        entity_type: &str,
        entity_id: &str,
    ) -> Result<Vec<(i32, String, String)>> {
        let mut stmt = self.conn.prepare("SELECT revision_number, content, timestamp FROM revisions WHERE entity_type = ?1 AND entity_id = ?2 ORDER BY revision_number DESC")?;
        let rows = stmt.query_map(params![entity_type, entity_id], |row| {
            let num: i32 = row.get(0)?;
            let content: String = row.get(1)?;
            let ts: String = row.get(2)?;
            Ok((num, content, ts))
        })?;
        let mut revs = Vec::new();
        for r in rows {
            revs.push(r?);
        }
        Ok(revs)
    }

    pub fn register_device(&self, device_id: &str, device_name: &str) -> Result<()> {
        let now_str = Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT OR REPLACE INTO devices (device_id, device_name, created_at, last_sync) VALUES (?1, ?2, ?3, NULL)",
            params![device_id, device_name, now_str],
        )?;
        Ok(())
    }

    pub fn get_devices(&self) -> Result<Vec<(String, String, String, Option<String>)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT device_id, device_name, created_at, last_sync FROM devices")?;
        let rows = stmt.query_map([], |row| {
            let id: String = row.get(0)?;
            let name: String = row.get(1)?;
            let created: String = row.get(2)?;
            let last: Option<String> = row.get(3)?;
            Ok((id, name, created, last))
        })?;
        let mut dev = Vec::new();
        for r in rows {
            dev.push(r?);
        }
        Ok(dev)
    }

    pub fn update_device_sync_time(&self, device_id: &str) -> Result<()> {
        let now_str = Utc::now().to_rfc3339();
        self.conn.execute(
            "UPDATE devices SET last_sync = ?1 WHERE device_id = ?2",
            params![now_str, device_id],
        )?;
        Ok(())
    }

    /// Aplica un registro de dispositivo recibido desde otro nodo — upsert seguro.
    pub fn upsert_remote_device(
        &self,
        device_id: &str,
        device_name: &str,
        last_sync: Option<&str>,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO devices (device_id, device_name, created_at, last_sync)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(device_id) DO UPDATE SET device_name = excluded.device_name, last_sync = excluded.last_sync",
            params![device_id, device_name, Utc::now().to_rfc3339(), last_sync],
        )?;
        Ok(())
    }

    /// Cuenta cuántos dispositivos han sincronizado en los últimos N minutos (activos ahora mismo).
    pub fn count_active_devices(&self, within_minutes: i64) -> Result<usize> {
        let cutoff = (Utc::now() - chrono::Duration::minutes(within_minutes)).to_rfc3339();
        let count: i64 = self.conn.query_row(
            "SELECT count(*) FROM devices WHERE last_sync > ?1",
            params![cutoff],
            |r| r.get(0),
        )?;
        Ok(count as usize)
    }

    pub fn get_pending_sync_logs(&self) -> Result<Vec<(String, String, String, String, String)>> {
        self.get_pending_sync_log_batch_after(i64::MAX, 0)
    }

    pub fn pending_sync_count(&self) -> Result<usize> {
        Ok(self.conn.query_row("SELECT COUNT(*) FROM sync_log WHERE synced=0", [], |r| r.get::<_,i64>(0))? as usize)
    }

    pub fn get_pending_sync_log_batch(&self, limit: i64) -> Result<Vec<(String, String, String, String, String)>> {
        self.get_pending_sync_log_batch_after(limit, 0)
    }

    pub fn get_pending_sync_log_batch_after(&self, limit: i64, after: i64) -> Result<Vec<(String, String, String, String, String)>> {
        let mut stmt = self.conn.prepare("SELECT id, entity_type, entity_id, operation, timestamp FROM sync_log WHERE synced = 0 AND rowid > ?2 ORDER BY rowid ASC LIMIT ?1")?;
        let rows = stmt.query_map([limit, after], |row| {
            let id: String = row.get(0)?;
            let et: String = row.get(1)?;
            let ei: String = row.get(2)?;
            let op: String = row.get(3)?;
            let ts: String = row.get(4)?;
            Ok((id, et, ei, op, ts))
        })?;
        let mut logs = Vec::new();
        for r in rows {
            logs.push(r?);
        }
        Ok(logs)
    }

    /// Keep only the newest unsynced event per entity. Sync payloads contain the entity's
    /// complete current state, so older pending edits are redundant and can resurrect stale data.
    pub fn compact_pending_sync_logs(&self) -> Result<usize> {
        let deleted = self.conn.execute(
            "DELETE FROM sync_log
             WHERE synced = 0
               AND id NOT IN (SELECT id FROM sync_outbound_envelopes)
               AND rowid NOT IN (
                   SELECT MAX(rowid)
                   FROM sync_log
                   WHERE synced = 0
                   GROUP BY entity_type, entity_id
               )",
            [],
        )?;
        Ok(deleted)
    }

    // el IN dinámico con placeholders numerados es necesario porque rusqlite no acepta slices directamente en execute
    pub fn mark_sync_logs_synced(&self, ids: &[String]) -> Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        let tx = self.savepoint("ack_sync_outbox")?;
        for id in ids {
            tx.execute("UPDATE sync_log SET synced=1 WHERE id=?1", [id])?;
            tx.execute("DELETE FROM sync_outbound_envelopes WHERE id=?1", [id])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Carga todos los IDs de eventos remotos ya procesados en un HashSet para dedup O(1) durante el pull.
    pub fn load_processed_remote_ids(&self) -> Result<std::collections::HashSet<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id FROM processed_remote_events")?;
        let ids = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .filter_map(|r| r.ok())
            .collect();
        Ok(ids)
    }

    /// Registra los IDs de eventos remotos recién aplicados para no repetirlos en futuros syncs.
    pub fn mark_remote_events_processed(&self, ids: &[String]) -> Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        let now = Utc::now().to_rfc3339();
        for id in ids {
            self.conn.execute(
                "INSERT OR IGNORE INTO processed_remote_events (id, processed_at) VALUES (?1, ?2)",
                params![id, now],
            )?;
        }
        Ok(())
    }

    /// Limpia entradas antiguas de processed_remote_events para no crecer indefinidamente.
    pub fn cleanup_processed_remote_events(&self, days: i64) -> Result<()> {
        let cutoff = (Utc::now() - chrono::Duration::days(days)).to_rfc3339();
        let _ = self.conn.execute(
            "DELETE FROM processed_remote_events WHERE processed_at < ?1",
            params![cutoff],
        );
        Ok(())
    }

    pub fn cleanup_old_sync_logs(&self, days: i64) -> Result<usize> {
        let cutoff = (Utc::now() - chrono::Duration::days(days)).to_rfc3339();
        let deleted = self.conn.execute(
            "DELETE FROM sync_log WHERE synced = 1 AND timestamp < ?1",
            params![cutoff],
        )?;
        Ok(deleted)
    }

    /// Queues a full local-state snapshot for the next push.
    ///
    /// Normal sync is delta-based and only sends `sync_log.synced = 0`. If an older
    /// install marked/cleaned logs before the server actually had every entity, a
    /// second PC can pull forever and never receive those existing tasks/steps.
    /// A forced/manual sync uses this to reseed the server from the current DB.
    pub fn queue_full_state_sync(&self) -> Result<usize> {
        let total_notes: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM notes", [], |row| row.get(0))
            .unwrap_or(0);
        let projectless_notes: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM notes WHERE project_id IS NULL",
                [],
                |row| row.get(0),
            )
            .unwrap_or(0);
        if projectless_notes > 0 {
            return Err(anyhow::anyhow!(
                "Refusing full-state sync: {} of {} scrolls are missing project links",
                projectless_notes,
                total_notes
            ));
        }
        let total_tasks: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM tasks", [], |row| row.get(0))
            .unwrap_or(0);
        let projectless_tasks: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM tasks WHERE project_id IS NULL",
                [],
                |row| row.get(0),
            )
            .unwrap_or(0);
        if total_tasks > 0 && projectless_tasks * 2 >= total_tasks {
            return Err(anyhow::anyhow!(
                "Refusing full-state sync: {} of {} tasks are missing project links",
                projectless_tasks,
                total_tasks
            ));
        }
        let mismatched_steps: i64 = self.conn.query_row(
            "SELECT COUNT(*)
             FROM tasks step
             JOIN tasks parent ON parent.id = step.parent_task_id
             WHERE COALESCE(step.project_id, '') != COALESCE(parent.project_id, '')",
            [],
            |row| row.get(0),
        )?;
        if mismatched_steps > 0 {
            return Err(anyhow::anyhow!(
                "Refusing full-state sync: {} step(s) do not match their parent project",
                mismatched_steps
            ));
        }
        let mut queued = self.queue_record_sync()?;

        if let Ok(Some(user)) = self.get_user() {
            self.queue_existing_state("user", &user.id.to_string(), "upsert")?;
            queued += 1;
        }

        // Account-encrypted project keys must precede project-v1 events so a fresh
        // device can decrypt even when a snapshot spans multiple pull pages.
        let mut key_stmt = self
            .conn
            .prepare("SELECT project_id FROM project_encryption_keys")?;
        let key_project_ids = key_stmt
            .query_map([], |row| row.get::<_, String>(0))?
            .filter_map(|row| row.ok())
            .collect::<Vec<_>>();
        for id in key_project_ids {
            self.queue_existing_state("project_key", &id, "upsert")?;
            queued += 1;
        }

        let simple_tables = [
            ("project", "projects", "id"),
            ("codex", "codices", "id"),
            ("task", "tasks", "id"),
            ("note", "notes", "id"),
            ("atlas_chart", "atlas_charts", "id"),
            ("atlas_node", "atlas_nodes", "id"),
            ("journal_entry", "journal_entries", "id"),
            ("milestone", "milestones", "id"),
            ("achievement", "achievements", "id"),
            ("ritual", "rituals", "id"),
            ("focus_session", "focus_sessions", "id"),
            ("chronicle_message", "chronicle_messages", "id"),
            ("task_comment", "task_comments", "id"),
            ("campaign_treasury", "campaign_treasury", "campaign_id"),
            ("ledger_category", "ledger_categories", "id"),
            ("category_budget", "category_budgets", "category_id"),
            ("treasury_account", "treasury_accounts", "id"),
            ("ledger_entry", "ledger_entries", "id"),
            ("task_financials", "task_financials", "task_id"),
            ("xp_event", "xp_events", "id"),
            ("daily_adventure", "daily_adventures", "id"),
            ("hydration_log", "hydration_log", "log_date"),
            ("streak", "streaks", "id"),
        ];

        for (entity_type, table, id_col) in simple_tables {
            let mut stmt = self
                .conn
                .prepare(&format!("SELECT {} FROM {}", id_col, table))?;
            let ids = stmt
                .query_map([], |row| row.get::<_, String>(0))?
                .filter_map(|row| row.ok())
                .collect::<Vec<_>>();
            for id in ids {
                self.queue_existing_state(entity_type, &id, "upsert")?;
                queued += 1;
            }
        }

        let mut lore_stmt = self
            .conn
            .prepare("SELECT id FROM lore_library WHERE unlocked = 1")?;
        let lore_ids = lore_stmt
            .query_map([], |row| row.get::<_, String>(0))?
            .filter_map(|row| row.ok())
            .collect::<Vec<_>>();
        for id in lore_ids {
            self.queue_existing_state("lore_unlock", &id, "unlock")?;
            queued += 1;
        }

        let mut ritual_history_stmt = self
            .conn
            .prepare("SELECT ritual_id, completed_date FROM ritual_history")?;
        let ritual_history_ids = ritual_history_stmt
            .query_map([], |row| {
                let ritual_id: String = row.get(0)?;
                let completed_date: String = row.get(1)?;
                Ok(format!("{}__{}", ritual_id, completed_date))
            })?
            .filter_map(|row| row.ok())
            .collect::<Vec<_>>();
        for id in ritual_history_ids {
            self.queue_existing_state("ritual_history", &id, "upsert")?;
            queued += 1;
        }

        let setting_keys = self.conn.prepare("SELECT key FROM settings")?.query_map([], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        for key in setting_keys.into_iter().filter(|key| is_synced_setting_key(key)) {
            self.queue_existing_state("setting", &key, "upsert")?;
            queued += 1;
        }

        let mut notification_state_stmt = self
            .conn
            .prepare("SELECT notification_id FROM notification_states")?;
        let notification_state_ids = notification_state_stmt
            .query_map([], |row| row.get::<_, String>(0))?
            .filter_map(|row| row.ok())
            .collect::<Vec<_>>();
        for id in notification_state_ids {
            self.queue_existing_state("notification_state", &id, "upsert")?;
            queued += 1;
        }

        let mut assignment_stmt = self
            .conn
            .prepare("SELECT task_id, user_identity FROM task_assignments")?;
        let assignment_ids = assignment_stmt
            .query_map([], |row| {
                let task_id: String = row.get(0)?;
                let user_identity: String = row.get(1)?;
                Ok(format!("{}__{}", task_id, user_identity))
            })?
            .filter_map(|row| row.ok())
            .collect::<Vec<_>>();
        for id in assignment_ids {
            self.queue_existing_state("task_assignment", &id, "assign")?;
            queued += 1;
        }

        let mut status_stmt = self.conn.prepare("SELECT task_id FROM task_statuses")?;
        let status_ids = status_stmt
            .query_map([], |row| row.get::<_, String>(0))?
            .filter_map(|row| row.ok())
            .collect::<Vec<_>>();
        for id in status_ids {
            self.queue_existing_state("task_status", &id, "upsert")?;
            queued += 1;
        }

        let mut dependency_stmt = self
            .conn
            .prepare("SELECT task_id, depends_on_task_id FROM task_dependencies")?;
        let dependency_ids = dependency_stmt
            .query_map([], |row| {
                Ok(format!(
                    "{}__{}",
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?
                ))
            })?
            .filter_map(|row| row.ok())
            .collect::<Vec<_>>();
        for id in dependency_ids {
            self.queue_existing_state("task_dependency", &id, "upsert")?;
            queued += 1;
        }

        let mut member_stmt = self
            .conn
            .prepare("SELECT project_id, user_identity FROM project_members")?;
        let member_ids = member_stmt
            .query_map([], |row| {
                let project_id: String = row.get(0)?;
                let user_identity: String = row.get(1)?;
                Ok(format!("{}__{}", project_id, user_identity))
            })?
            .filter_map(|row| row.ok())
            .collect::<Vec<_>>();
        for id in member_ids {
            self.queue_existing_state("project_member", &id, "upsert")?;
            queued += 1;
        }

        if let Ok(tree) = self.get_zen_tree() {
            self.queue_existing_state("zen_tree", &tree.id.to_string(), "upsert")?;
            queued += 1;
        }

        Ok(queued)
    }

    pub fn prunable_task_ids(&self, days:i64)->Result<Vec<String>> {
        if !(1..=3650).contains(&days) {bail!("Choose a retention period between 1 and 3650 days");}
        let cutoff=(Utc::now()-chrono::Duration::days(days)).to_rfc3339();
        // Se conserva cualquier rama con pasos recientes o pendientes, y no se podan campañas compartidas.
        let mut stmt=self.conn.prepare("WITH RECURSIVE eligible(id) AS (
            SELECT t.id FROM tasks t LEFT JOIN projects p ON p.id=t.project_id
            WHERE t.completed=1 AND COALESCE(p.is_shared,0)=0 AND COALESCE(NULLIF(t.updated_at,''),t.created_at)<?1
        ), protected(id) AS (
            SELECT id FROM tasks WHERE id NOT IN (SELECT id FROM eligible)
            UNION SELECT t.parent_task_id FROM tasks t JOIN protected p ON p.id=t.id WHERE t.parent_task_id IS NOT NULL
        ) SELECT id FROM eligible WHERE id NOT IN (SELECT id FROM protected) ORDER BY id")?;
        Ok(stmt.query_map([cutoff],|r|r.get(0))?.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn count_prunable_tasks(&self, days:i64)->Result<usize> {Ok(self.prunable_task_ids(days)?.len())}

    pub fn prune_completed_tasks(&self,days:i64)->Result<usize> {
        let tx=self.savepoint("prune_completed_tasks")?;
        let ids=self.prunable_task_ids(days)?;
        for id in &ids {Self::log_change_on(&tx,"task",id,"delete")?;}
        for id in &ids {tx.execute("DELETE FROM tasks WHERE id=?",[id])?;}
        tx.commit()?;
        Ok(ids.len())
    }

    pub fn cleanup_local_history(&self) -> Result<(usize, usize, usize)> {
        let sync_logs = self
            .conn
            .execute("DELETE FROM sync_log WHERE synced = 1", [])?;
        let processed = self
            .conn
            .execute("DELETE FROM processed_remote_events", [])?;
        let revisions = self.conn.execute("DELETE FROM revisions", [])?;
        self.conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES ('sync_restore_hold', '1')",
            [],
        )?;
        self.conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES ('auto_sync', 'false')",
            [],
        )?;
        self.conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES ('conflict_count', '0')",
            [],
        )?;
        Ok((sync_logs, processed, revisions))
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT value FROM settings WHERE key = ?1")?;
        let val_opt = stmt
            .query_row(params![key], |row| row.get::<_, String>(0))
            .optional()?;
        Ok(val_opt)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn get_streak_schedule(&self) -> StreakSchedule {
        let defaults = StreakSchedule::default();
        let workday_mask = self
            .get_setting(STREAK_WORKDAY_MASK_KEY)
            .ok()
            .flatten()
            .and_then(|s| s.parse::<u8>().ok())
            .map(StreakSchedule::normalized_mask)
            .unwrap_or(defaults.workday_mask);
        let active_from = self
            .get_setting(STREAK_ACTIVE_FROM_KEY)
            .ok()
            .flatten()
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(defaults.active_from)
            .min(23);
        let active_to = self
            .get_setting(STREAK_ACTIVE_TO_KEY)
            .ok()
            .flatten()
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(defaults.active_to)
            .min(24);

        StreakSchedule {
            workday_mask,
            active_from,
            active_to,
        }
    }

    pub fn set_streak_schedule(&self, schedule: StreakSchedule) -> Result<()> {
        self.set_setting(
            STREAK_WORKDAY_MASK_KEY,
            &StreakSchedule::normalized_mask(schedule.workday_mask).to_string(),
        )?;
        self.set_setting(
            STREAK_ACTIVE_FROM_KEY,
            &schedule.active_from.min(23).to_string(),
        )?;
        self.set_setting(
            STREAK_ACTIVE_TO_KEY,
            &schedule.active_to.min(24).to_string(),
        )?;
        Ok(())
    }

    pub fn queue_streak_schedule_sync(&self) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        for key in SYNCED_STREAK_SETTING_KEYS {
            tx.execute(
                "DELETE FROM sync_log WHERE synced = 0 AND entity_type = 'setting' AND entity_id = ?1",
                params![key],
            )?;
            Self::log_change_on(&tx, "setting", key, "upsert")?;
        }
        tx.commit()?;
        Ok(())
    }

    // None = "All" (sin límite). Se guarda como "-1" para distinguirlo de un horizonte
    // real de 0 días ("Today").
    pub fn get_quest_visibility_horizon_days(&self) -> Option<i64> {
        match self.get_setting(QUEST_VISIBILITY_HORIZON_KEY).ok().flatten() {
            Some(raw) => match raw.parse::<i64>() {
                Ok(-1) => None,
                Ok(days) if days >= 0 => Some(days),
                _ => Some(DEFAULT_QUEST_VISIBILITY_HORIZON_DAYS),
            },
            None => Some(DEFAULT_QUEST_VISIBILITY_HORIZON_DAYS),
        }
    }

    pub fn set_quest_visibility_horizon_days(&self, days: Option<i64>) -> Result<()> {
        let raw = days.map(|d| d.to_string()).unwrap_or_else(|| "-1".to_string());
        self.set_setting(QUEST_VISIBILITY_HORIZON_KEY, &raw)
    }

    pub fn queue_quest_visibility_horizon_sync(&self) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        for key in SYNCED_QUEST_SETTING_KEYS {
            tx.execute(
                "DELETE FROM sync_log WHERE synced = 0 AND entity_type = 'setting' AND entity_id = ?1",
                params![key],
            )?;
            Self::log_change_on(&tx, "setting", key, "upsert")?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn queue_hydration_settings_sync(&self) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        for key in SYNCED_HYDRATION_SETTING_KEYS {
            tx.execute(
                "DELETE FROM sync_log WHERE synced = 0 AND entity_type = 'setting' AND entity_id = ?1",
                params![key],
            )?;
            Self::log_change_on(&tx, "setting", key, "upsert")?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn export_to_json(&self) -> Result<String> {
        let tx = self.conn.unchecked_transaction()?;
        let json = self.export_to_json_skipping(&[])?;
        tx.commit()?;
        Ok(json)
    }

    pub fn write_json_export(&self, destination: &Path) -> Result<()> {
        use std::io::Write;
        let json = self.export_to_json()?;
        let temporary = destination.with_extension(format!("{}.tmp", Uuid::new_v4()));
        let result = (|| -> Result<()> {
            let mut options = std::fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)] { use std::os::unix::fs::OpenOptionsExt; options.mode(0o600); }
            let mut output = options.open(&temporary)?;
            output.write_all(json.as_bytes())?;
            output.sync_all()?;
            std::fs::rename(&temporary, destination)?;
            Ok(())
        })();
        if result.is_err() { let _ = std::fs::remove_file(temporary); }
        result
    }

    pub fn export_to_recovery_json(&self) -> Result<String> {
        let tx = self.conn.unchecked_transaction()?;
        let json = self.export_to_json_skipping(&["processed_remote_events", "revisions", "sync_log", "sync_outbound_envelopes"])?;
        tx.commit()?;
        Ok(json)
    }

    fn export_to_json_skipping(&self, skipped_tables: &[&str]) -> Result<String> {
        let mut map = serde_json::Map::new();
        let mut metadata = serde_json::Map::new();
        metadata.insert(
            "app_name".to_string(),
            serde_json::Value::String("Questline".to_string()),
        );
        metadata.insert(
            "version".to_string(),
            serde_json::Value::String(env!("CARGO_PKG_VERSION").to_string()),
        );
        metadata.insert(
            "format".to_string(),
            serde_json::Value::String(if skipped_tables.is_empty() {
                "full".to_string()
            } else {
                "recovery_compact".to_string()
            }),
        );
        metadata.insert(
            "export_date".to_string(),
            serde_json::Value::String(Utc::now().to_rfc3339()),
        );

        if let Ok(Some(u)) = self.get_user() {
            let mut profile = serde_json::Map::new();
            profile.insert(
                "username".to_string(),
                serde_json::Value::String(u.username),
            );
            profile.insert(
                "class".to_string(),
                serde_json::Value::String(u.class.name().to_string()),
            );
            profile.insert(
                "level".to_string(),
                serde_json::Value::Number(u.level.into()),
            );
            profile.insert("xp".to_string(), serde_json::Value::Number(u.xp.into()));
            profile.insert(
                "specialization".to_string(),
                match u.specialization {
                    Some(s) => serde_json::Value::String(s),
                    None => serde_json::Value::Null,
                },
            );
            metadata.insert(
                "character_profile".to_string(),
                serde_json::Value::Object(profile),
            );
        }
        map.insert("_metadata".to_string(), serde_json::Value::Object(metadata));

        let mut stmt = self.conn.prepare(
            "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'",
        )?;
        let tables: Vec<String> = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .filter_map(|r| r.ok())
            .collect();

        for table in tables {
            if skipped_tables.contains(&table.as_str()) {
                continue;
            }
            let mut rows_list = Vec::new();
            let mut row_stmt = self.conn.prepare(&format!("SELECT * FROM {}", table))?;
            let col_names: Vec<String> = row_stmt
                .column_names()
                .into_iter()
                .map(|s| s.to_string())
                .collect();
            let col_count = row_stmt.column_count();

            let mut rows = row_stmt.query([])?;
            while let Some(row) = rows.next()? {
                let mut row_map = serde_json::Map::new();
                for i in 0..col_count {
                    let val_ref = row.get_ref(i)?;
                    let val = match val_ref {
                        rusqlite::types::ValueRef::Null => serde_json::Value::Null,
                        rusqlite::types::ValueRef::Integer(n) => {
                            serde_json::Value::Number(n.into())
                        }
                        rusqlite::types::ValueRef::Real(f) => {
                            if let Some(num) = serde_json::Number::from_f64(f) {
                                serde_json::Value::Number(num)
                            } else {
                                serde_json::Value::Null
                            }
                        }
                        rusqlite::types::ValueRef::Text(t) => {
                            let s = String::from_utf8_lossy(t).into_owned();
                            serde_json::Value::String(s)
                        }
                        rusqlite::types::ValueRef::Blob(b) => {
                            let hex_str: String = b.iter().map(|x| format!("{:02x}", x)).collect();
                            serde_json::Value::String(hex_str)
                        }
                    };
                    row_map.insert(col_names[i].clone(), val);
                }
                rows_list.push(serde_json::Value::Object(row_map));
            }
            map.insert(table, serde_json::Value::Array(rows_list));
        }

        Ok(serde_json::to_string_pretty(&serde_json::Value::Object(
            map,
        ))?)
    }

    /// Importa datos desde un JSON de export hacia el esquema actual.
    /// Las columnas del JSON que no existen en el esquema actual se ignoran — esto permite migrar
    /// de un schema viejo a uno nuevo sin romper el import cuando se renombran o eliminan columnas.
    /// Las tablas del JSON que no existen en el schema nuevo también se saltan silenciosamente.
    pub fn import_from_json(&self, json_str: &str) -> Result<()> {
        let value: serde_json::Value = serde_json::from_str(json_str)?;
        let map = value
            .as_object()
            .ok_or_else(|| anyhow::anyhow!("Invalid export format: root must be an object"))?;

        // Capture this machine's device_id before the import wipes settings.
        // The backup's device_id belongs to the source machine and must never replace ours —
        // if it did, the server pull filter (device_id != ?) would silently drop all of the
        // source machine's events on this device after the next restart.
        let pre_import_device_id: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM settings WHERE key = 'device_id'",
                [],
                |r| r.get(0),
            )
            .ok();

        // Import all tables atomically. Foreign keys are disabled only while the transaction
        // is active because exports are not required to list parent tables first.
        self.conn.execute("PRAGMA foreign_keys = OFF;", [])?;
        if let Err(error) = self.conn.execute_batch("BEGIN IMMEDIATE") {
            let _ = self.conn.execute("PRAGMA foreign_keys = ON;", []);
            return Err(error.into());
        }

        let res = (|| -> Result<()> {
            self.conn.execute("UPDATE sync_context SET enabled=0", [])?;
            for (table_name, rows_val) in map {
                if table_name.starts_with('_') {
                    continue;
                }
                if !table_name.chars().all(|c| c.is_alphanumeric() || c == '_') {
                    return Err(anyhow::anyhow!("Invalid table name: {}", table_name));
                }

                // Si la tabla ya no existe en el nuevo schema, se salta sin error
                let table_exists: bool = self.conn.query_row(
                    "SELECT count(*) FROM sqlite_master WHERE type='table' AND name=?1",
                    params![table_name],
                    |r| r.get::<_, i32>(0).map(|c| c > 0),
                )?;
                if !table_exists {
                    continue;
                }

                // Obtiene las columnas que realmente existen en la tabla del schema actual
                let mut col_stmt = self.conn.prepare(&format!(
                    "SELECT name FROM pragma_table_info('{}')",
                    table_name
                ))?;
                let existing_cols: std::collections::HashSet<String> = col_stmt
                    .query_map([], |r| r.get::<_, String>(0))?
                    .filter_map(|r| r.ok())
                    .collect();

                self.conn
                    .execute(&format!("DELETE FROM {}", table_name), [])?;

                let rows = rows_val
                    .as_array()
                    .ok_or_else(|| anyhow::anyhow!("Table data must be an array"))?;
                for row_val in rows {
                    let row_obj = row_val
                        .as_object()
                        .ok_or_else(|| anyhow::anyhow!("Row data must be an object"))?;
                    let mut cols = Vec::new();
                    let mut placeholders = Vec::new();
                    let mut vals: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();

                    for (col, val) in row_obj {
                        // Columnas del export que ya no existen en el schema nuevo se ignoran
                        if !existing_cols.contains(col) {
                            continue;
                        }
                        cols.push(col.clone());
                        placeholders.push(format!("?{}", cols.len()));

                        let to_sql: Box<dyn rusqlite::ToSql> = match val {
                            serde_json::Value::Null => Box::new(rusqlite::types::Null),
                            serde_json::Value::Bool(b) => {
                                let v: bool = *b;
                                Box::new(if v { 1 } else { 0 })
                            }
                            serde_json::Value::Number(n) => {
                                if let Some(i) = n.as_i64() {
                                    Box::new(i)
                                } else if let Some(f) = n.as_f64() {
                                    Box::new(f)
                                } else {
                                    Box::new(rusqlite::types::Null)
                                }
                            }
                            serde_json::Value::String(s) => Box::new(s.clone()),
                            serde_json::Value::Array(_) | serde_json::Value::Object(_) => {
                                Box::new(val.to_string())
                            }
                        };
                        vals.push(to_sql);
                    }

                    if cols.is_empty() {
                        continue;
                    }

                    let sql = format!(
                        "INSERT INTO {} ({}) VALUES ({})",
                        table_name,
                        cols.join(", "),
                        placeholders.join(", ")
                    );

                    let params: Vec<&dyn rusqlite::ToSql> =
                        vals.iter().map(|v| v.as_ref()).collect();
                    self.conn.execute(&sql, params.as_slice())?;
                }
            }
            // Restore this machine's own device_id — the import just overwrote settings with the
            // backup source's values. If we kept the source's device_id, the server pull filter
            // (device_id != ?) would hide all of the source device's events from this machine,
            // making sync silently diverge after the first restart post-restore.
            match pre_import_device_id {
                Some(ref id) => {
                    self.conn.execute(
                        "INSERT OR REPLACE INTO settings (key, value) VALUES ('device_id', ?1)",
                        params![id],
                    )?;
                }
                None => {
                    // This machine had no device_id before the import either; let App::new()
                    // generate a fresh one on next launch.
                    self.conn
                        .execute("DELETE FROM settings WHERE key = 'device_id'", [])?;
                }
            }
            // Reset the pull cursor — the restored machine must pull the full event history
            // so it reaches the same state as the backup source.
            self.conn
                .execute("DELETE FROM settings WHERE key = 'last_pull_seq'", [])?;
            self.conn.execute("DELETE FROM settings WHERE key IN ('last_pull_seq_v2', 'last_remote_head_seq', 'last_sync_lag', 'last_sync_downloaded', 'sync_history_generation_v2', 'sync_push_scan_after', 'last_sync_deferred')", [])?;
            self.conn.execute("UPDATE sync_log SET synced = 1", [])?;
            self.conn.execute("DELETE FROM sync_outbound_envelopes", [])?;
            // Clear dedup IDs from the backup source — they belong to a different device's
            // view of the event stream and would cause this machine to skip events it has
            // never actually applied.
            self.conn
                .execute("DELETE FROM processed_remote_events", [])?;
            self.conn.execute(
                "INSERT OR REPLACE INTO settings (key, value) VALUES ('auto_sync', 'false')",
                [],
            )?;
            self.conn.execute(
                "INSERT OR REPLACE INTO settings (key, value) VALUES ('sync_restore_hold', '1')",
                [],
            )?;

            // Older backups predate per-entity conflict timestamps. Give restored rows a
            // stable timestamp instead of leaving an empty value that could defeat LWW.
            for table in [
                "projects",
                "codices",
                "journal_entries",
                "rituals",
                "milestones",
            ] {
                self.conn.execute(
                    &format!(
                        "UPDATE {table} SET updated_at = created_at WHERE updated_at IS NULL OR updated_at = ''"
                    ),
                    [],
                )?;
            }

            let projectless_notes: i64 = self.conn.query_row(
                "SELECT COUNT(*) FROM notes WHERE project_id IS NULL OR project_id = ''",
                [],
                |row| row.get(0),
            )?;
            let mismatched_steps: i64 = self.conn.query_row(
                "SELECT COUNT(*) FROM tasks step
                 JOIN tasks parent ON parent.id = step.parent_task_id
                 WHERE COALESCE(step.project_id, '') != COALESCE(parent.project_id, '')",
                [],
                |row| row.get(0),
            )?;
            if projectless_notes > 0 || mismatched_steps > 0 {
                return Err(anyhow::anyhow!(
                    "Refusing unhealthy backup: {} projectless scroll(s), {} step mismatch(es)",
                    projectless_notes,
                    mismatched_steps
                ));
            }

            self.conn.execute("UPDATE sync_context SET enabled=1", [])?;
            let foreign_key_errors: i64 = self.conn.query_row(
                "SELECT COUNT(*) FROM pragma_foreign_key_check",
                [],
                |row| row.get(0),
            )?;
            if foreign_key_errors > 0 {
                return Err(anyhow::anyhow!(
                    "Imported backup contains {} foreign key violation(s)",
                    foreign_key_errors
                ));
            }

            if let Some(json) = self.get_setting("_profile_identity")? {
                let identity: crate::services::Identity = serde_json::from_str(&json)?;
                identity.validate()?;
                if self.get_user()?.is_some_and(|user| user.id != identity.user_uuid) {
                    bail!("Backup identity belongs to a different user profile");
                }
            }

            Ok(())
        })();

        let transaction_result = match res {
            Ok(()) => match self.conn.execute_batch("COMMIT") {
                Ok(()) => Ok(()),
                Err(error) => {
                    let _ = self.conn.execute_batch("ROLLBACK");
                    Err(error.into())
                }
            },
            Err(error) => {
                let _ = self.conn.execute_batch("ROLLBACK");
                Err(error)
            }
        };
        let foreign_key_result = self.conn.execute("PRAGMA foreign_keys = ON;", []);
        transaction_result?;
        foreign_key_result?;
        Ok(())
    }

    pub fn get_recent_revisions(&self) -> Result<Vec<(String, String, String, i32, String)>> {
        let mut stmt = self.conn.prepare("SELECT entity_id, entity_type, content, revision_number, timestamp FROM revisions ORDER BY timestamp DESC LIMIT 10")?;
        let rows = stmt.query_map([], |row| {
            let id: String = row.get(0)?;
            let et: String = row.get(1)?;
            let content: String = row.get(2)?;
            let num: i32 = row.get(3)?;
            let ts: String = row.get(4)?;
            Ok((id, et, content, num, ts))
        })?;
        let mut revs = Vec::new();
        for r in rows {
            revs.push(r?);
        }
        Ok(revs)
    }

    pub fn add_project_member(
        &self,
        project_id: &str,
        identity: &str,
        username: &str,
        role: &str,
    ) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT OR REPLACE INTO project_members (project_id, user_identity, user_username, role) VALUES (?1, ?2, ?3, ?4)",
            params![project_id, identity, username, role],
        )?;
        let compound_id = format!("{}__{}", project_id, identity);
        Self::log_change_on(&tx, "project_member", &compound_id, "add")?;
        tx.commit()?;
        Ok(())
    }

    /// Decodes a stored hex-encoded encryption key, returning an error
    /// instead of panicking on malformed input (an odd-length string used to
    /// slice `key_hex[i..i+2]` one byte past the end on its last step —
    /// reachable from a hand-edited or truncated recovery/backup file via
    /// `import_from_json`, which inserts arbitrary JSON string values into
    /// any column with no validation).
    fn decode_hex_key(key_hex: &str) -> Result<Vec<u8>> {
        if key_hex.len() % 2 != 0 {
            return Err(anyhow::anyhow!(
                "invalid stored project encryption key: odd-length hex ({} chars)",
                key_hex.len()
            ));
        }
        (0..key_hex.len())
            .step_by(2)
            .map(|i| {
                u8::from_str_radix(&key_hex[i..i + 2], 16)
                    .map_err(|e| anyhow::anyhow!("invalid stored project encryption key: {e}"))
            })
            .collect()
    }

    pub fn get_project_encryption_key(
        &self,
        project_id: &str,
    ) -> Result<Option<(String, [u8; 32])>> {
        let row: Option<(String, String)> = self
            .conn
            .query_row(
                "SELECT routing_id, key_hex FROM project_encryption_keys WHERE project_id = ?1",
                params![project_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        row.map(|(routing_id, key_hex)| {
            let bytes = Self::decode_hex_key(&key_hex)?;
            let key: [u8; 32] = bytes
                .try_into()
                .map_err(|_| anyhow::anyhow!("invalid stored project encryption key"))?;
            Ok((routing_id, key))
        })
        .transpose()
    }

    pub fn get_project_encryption_key_by_routing_id(
        &self,
        routing_id: &str,
    ) -> Result<Option<(String, [u8; 32])>> {
        let row: Option<(String, String)> = self
            .conn
            .query_row(
                "SELECT project_id, key_hex FROM project_encryption_keys WHERE routing_id = ?1",
                params![routing_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .or_else(|| {
                self.conn
                    .query_row(
                        "SELECT project_id, key_hex FROM project_encryption_key_history WHERE routing_id = ?1",
                        params![routing_id],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )
                    .optional()
                    .ok()
                    .flatten()
            });
        row.map(|(project_id, key_hex)| {
            let bytes = Self::decode_hex_key(&key_hex)?;
            let key: [u8; 32] = bytes
                .try_into()
                .map_err(|_| anyhow::anyhow!("invalid stored project encryption key"))?;
            Ok((project_id, key))
        })
        .transpose()
    }

    pub fn get_project_encryption_key_for_tombstone(
        &self,
        project_id: &str,
    ) -> Result<Option<(String, [u8; 32])>> {
        if let Some(active) = self.get_project_encryption_key(project_id)? {
            return Ok(Some(active));
        }
        let row: Option<(String, String)> = self
            .conn
            .query_row(
                "SELECT h.routing_id, h.key_hex FROM project_encryption_key_history h
                 WHERE h.project_id = ?1
                   AND NOT EXISTS (SELECT 1 FROM revoked_project_routes r WHERE r.routing_id = h.routing_id)
                 ORDER BY h.created_at DESC LIMIT 1",
                params![project_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        row.map(|(routing_id, key_hex)| {
            let bytes = Self::decode_hex_key(&key_hex)?;
            let key: [u8; 32] = bytes
                .try_into()
                .map_err(|_| anyhow::anyhow!("invalid stored project encryption key"))?;
            Ok((routing_id, key))
        })
        .transpose()
    }

    pub fn apply_project_route_revocation(
        &self,
        old_routing_id: &str,
        replacement_routing_id: &str,
    ) -> Result<Option<String>> {
        let Some((project_id, _)) =
            self.get_project_encryption_key_by_routing_id(old_routing_id)?
        else {
            return Ok(None);
        };
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT OR REPLACE INTO revoked_project_routes (routing_id, replacement_routing_id, project_id, revoked_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![old_routing_id, replacement_routing_id, project_id, Utc::now().to_rfc3339()],
        )?;
        tx.execute(
            "DELETE FROM project_encryption_keys WHERE project_id = ?1 AND routing_id = ?2",
            params![project_id, old_routing_id],
        )?;
        tx.execute(
            "UPDATE projects SET is_shared = 0, updated_at = ?2 WHERE id = ?1",
            params![project_id, Utc::now().to_rfc3339()],
        )?;
        tx.execute(
            "DELETE FROM project_members WHERE project_id = ?1",
            params![project_id],
        )?;
        tx.execute(
            "DELETE FROM sync_log WHERE synced = 0 AND (
                (entity_type = 'project' AND entity_id = ?1)
                OR (entity_type = 'project_member' AND entity_id LIKE ?2)
                OR (entity_type = 'task' AND entity_id IN (SELECT id FROM tasks WHERE project_id = ?1))
                OR (entity_type = 'task_status' AND entity_id IN (SELECT task_id FROM task_statuses WHERE project_id = ?1))
                OR (entity_type = 'task_comment' AND entity_id IN (SELECT id FROM task_comments WHERE project_id = ?1))
                OR (entity_type = 'task_dependency' AND entity_id IN (
                    SELECT task_id || '__' || depends_on_task_id FROM task_dependencies WHERE project_id = ?1
                ))
                OR (entity_type = 'task_assignment' AND entity_id IN (
                    SELECT tasks.id || '__' || task_assignments.user_identity
                    FROM task_assignments JOIN tasks ON tasks.id = task_assignments.task_id
                    WHERE tasks.project_id = ?1
                ))
                OR (entity_type = 'note' AND entity_id IN (SELECT id FROM notes WHERE project_id = ?1))
                OR (entity_type = 'codex' AND entity_id IN (SELECT id FROM codices WHERE project_id = ?1))
                OR (entity_type = 'atlas_chart' AND entity_id IN (SELECT id FROM atlas_charts WHERE project_id = ?1))
                OR (entity_type = 'atlas_node' AND entity_id IN (SELECT id FROM atlas_nodes WHERE project_id = ?1))
                OR (entity_type = 'journal_entry' AND entity_id IN (SELECT id FROM journal_entries WHERE project_id = ?1))
                OR (entity_type = 'milestone' AND entity_id IN (SELECT id FROM milestones WHERE project_id = ?1))
                OR (entity_type = 'focus_session' AND entity_id IN (SELECT id FROM focus_sessions WHERE project_id = ?1))
                OR (entity_type = 'chronicle_message' AND entity_id IN (SELECT id FROM chronicle_messages WHERE project_id = ?1))
                OR (entity_type = 'campaign_treasury' AND entity_id = ?1)
                OR (entity_type = 'ledger_category' AND entity_id IN (SELECT id FROM ledger_categories WHERE campaign_id = ?1))
                OR (entity_type = 'category_budget' AND entity_id IN (SELECT category_id FROM category_budgets WHERE campaign_id = ?1))
                OR (entity_type = 'treasury_account' AND entity_id IN (SELECT id FROM treasury_accounts WHERE campaign_id = ?1))
                OR (entity_type = 'ledger_entry' AND entity_id IN (SELECT id FROM ledger_entries WHERE campaign_id = ?1))
                OR (entity_type = 'task_financials' AND entity_id IN (SELECT task_id FROM task_financials WHERE campaign_id = ?1))
                OR (entity_type = 'project_key' AND entity_id = ?1)
            )",
            params![project_id, format!("{}__%", project_id)],
        )?;
        tx.commit()?;
        Ok(Some(project_id))
    }

    pub fn is_project_route_revoked(&self, routing_id: &str) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM revoked_project_routes WHERE routing_id = ?1)",
            params![routing_id],
            |row| row.get::<_, i32>(0),
        )? != 0)
    }

    pub fn save_project_encryption_key(
        &self,
        project_id: &str,
        routing_id: &str,
        key: &[u8; 32],
    ) -> Result<()> {
        self.save_project_encryption_key_inner(project_id, routing_id, key)?;
        self.log_change("project_key", project_id, "upsert")?;
        Ok(())
    }

    pub fn save_project_encryption_key_from_sync(
        &self,
        project_id: &str,
        routing_id: &str,
        key: &[u8; 32],
    ) -> Result<()> {
        self.save_project_encryption_key_inner(project_id, routing_id, key)
    }

    /// Promotes a key that arrived before its project during a fresh encrypted restore.
    /// The history table intentionally has no project foreign key so it can stage that
    /// key; once the project row exists, it must become the active collaboration key.
    pub fn activate_staged_project_encryption_key(&self, project_id: &str) -> Result<bool> {
        let changed = self.conn.execute(
            "INSERT INTO project_encryption_keys
             (project_id, routing_id, key_hex, key_version, created_at)
             SELECT h.project_id, h.routing_id, h.key_hex, h.key_version, h.created_at
             FROM project_encryption_key_history h
             WHERE h.project_id = ?1
               AND NOT EXISTS (
                   SELECT 1 FROM revoked_project_routes r WHERE r.routing_id = h.routing_id
               )
               AND NOT EXISTS (
                   SELECT 1 FROM project_encryption_keys active WHERE active.project_id = ?1
               )
             ORDER BY h.created_at DESC
             LIMIT 1",
            params![project_id],
        )?;
        Ok(changed > 0)
    }

    fn save_project_encryption_key_inner(
        &self,
        project_id: &str,
        routing_id: &str,
        key: &[u8; 32],
    ) -> Result<()> {
        let key_hex: String = key.iter().map(|b| format!("{b:02x}")).collect();
        self.conn.execute(
            "INSERT INTO project_encryption_keys (project_id, routing_id, key_hex, key_version, created_at)
             SELECT ?1, ?2, ?3, 1, ?4
             WHERE EXISTS (SELECT 1 FROM projects WHERE id = ?1)
               AND NOT EXISTS (SELECT 1 FROM revoked_project_routes WHERE routing_id = ?2)
             ON CONFLICT(project_id) DO UPDATE SET routing_id=excluded.routing_id, key_hex=excluded.key_hex",
            params![project_id, routing_id, key_hex, Utc::now().to_rfc3339()],
        )?;
        self.conn.execute(
            "INSERT INTO project_encryption_key_history (routing_id, project_id, key_hex, key_version, created_at)
             VALUES (?1, ?2, ?3, 1, ?4)
             ON CONFLICT(routing_id) DO UPDATE SET project_id=excluded.project_id, key_hex=excluded.key_hex",
            params![routing_id, project_id, key_hex, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    pub fn ensure_project_encryption_key(&self, project_id: &str) -> Result<(String, [u8; 32])> {
        if let Some(existing) = self.get_project_encryption_key(project_id)? {
            return Ok(existing);
        }
        use rand::RngCore;
        let mut key = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut key);
        let routing_id = Uuid::new_v4().to_string();
        self.save_project_encryption_key(project_id, &routing_id, &key)?;
        Ok((routing_id, key))
    }

    /// Retorna todos los miembros de un proyecto con su estado de presencia actual.
    /// El campo `is_online` se deriva: online=1 y last_seen dentro de los últimos 10 minutos.
    pub fn get_presence_for_project(
        &self,
        project_id: &str,
    ) -> Result<Vec<(String, String, String, bool, String, Option<String>)>> {
        let mut stmt = self.conn.prepare(
            "SELECT pm.user_identity, pm.user_username, pm.role,
                    COALESCE(p.online, 0), COALESCE(p.last_seen, ''), p.current_project
             FROM project_members pm
             LEFT JOIN presence p ON p.user_identity = pm.user_identity
             WHERE pm.project_id = ?1
             ORDER BY COALESCE(p.online, 0) DESC, pm.user_username ASC",
        )?;
        let cutoff = (Utc::now() - chrono::Duration::minutes(10)).to_rfc3339();
        let rows = stmt.query_map(params![project_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i32>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, Option<String>>(5)?,
            ))
        })?;
        let mut list = Vec::new();
        for r in rows {
            let (identity, username, role, online_int, last_seen, current_proj) = r?;
            let is_online = if online_int != 0 {
                // Validamos con el timestamp — si no es parseable asumimos que viene del server y está bien
                let stale = chrono::DateTime::parse_from_rfc3339(&last_seen)
                    .map(|dt| dt.to_rfc3339() < cutoff)
                    .unwrap_or(false);
                !stale
            } else {
                false
            };
            list.push((identity, username, role, is_online, last_seen, current_proj));
        }
        Ok(list)
    }

    /// Marca como offline a todos los usuarios cuyo last_seen sea más viejo que el cutoff.
    pub fn mark_stale_presence_offline(&self, older_than_minutes: i64) -> Result<()> {
        let cutoff = (Utc::now() - chrono::Duration::minutes(older_than_minutes)).to_rfc3339();
        let _ = self.conn.execute(
            "UPDATE presence SET online = 0 WHERE online = 1 AND last_seen < ?1 AND length(last_seen) > 10",
            params![cutoff],
        );
        Ok(())
    }

    pub fn get_project_members(&self, project_id: &str) -> Result<Vec<(String, String, String)>> {
        let mut stmt = self.conn.prepare(
            "SELECT user_identity, user_username, role FROM project_members WHERE project_id = ?1",
        )?;
        let rows = stmt.query_map(params![project_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    pub fn get_member_role(&self, project_id: &str, identity: &str) -> Result<Option<String>> {
        let role: Option<String> = self
            .conn
            .query_row(
                "SELECT role FROM project_members WHERE project_id = ?1 AND user_identity = ?2",
                params![project_id, identity],
                |row| row.get(0),
            )
            .optional()?;
        Ok(role)
    }

    pub fn remove_project_member(&self, project_id: &str, identity: &str) -> Result<()> {
        if self.get_project_encryption_key(project_id)?.is_some() {
            return Err(anyhow::anyhow!(
                "Encrypted Fellowship member removal requires atomic project-key rotation"
            ));
        }
        let tx = self.conn.unchecked_transaction()?;
        let changed = tx.execute(
            "DELETE FROM project_members WHERE project_id = ?1 AND user_identity = ?2",
            params![project_id, identity],
        )?;
        if changed > 0 {
            let compound_id = format!("{}__{}", project_id, identity);
            Self::log_change_on(&tx, "project_member", &compound_id, "delete")?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn commit_project_key_rotation_and_member_removal(
        &self,
        project_id: &str,
        removed_identity: &str,
        new_routing_id: &str,
        new_key: &[u8; 32],
    ) -> Result<()> {
        let key_hex: String = new_key.iter().map(|b| format!("{b:02x}")).collect();
        let now = Utc::now().to_rfc3339();
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO project_encryption_keys (project_id, routing_id, key_hex, key_version, created_at)
             VALUES (?1, ?2, ?3, 1, ?4)
             ON CONFLICT(project_id) DO UPDATE SET routing_id=excluded.routing_id, key_hex=excluded.key_hex, created_at=excluded.created_at",
            params![project_id, new_routing_id, key_hex, now],
        )?;
        tx.execute(
            "INSERT INTO project_encryption_key_history (routing_id, project_id, key_hex, key_version, created_at)
             VALUES (?1, ?2, ?3, 1, ?4)",
            params![new_routing_id, project_id, key_hex, now],
        )?;
        tx.execute(
            "DELETE FROM project_members WHERE project_id = ?1 AND user_identity = ?2",
            params![project_id, removed_identity],
        )?;
        // A removed Companion's open Quests must not silently vanish from the
        // workload/unassigned views — clear their assignments in this project
        // and let the remaining members re-claim them.
        let assigned_task_ids: Vec<String> = {
            let mut stmt = tx.prepare(
                "SELECT task_assignments.task_id FROM task_assignments
                 JOIN tasks ON tasks.id = task_assignments.task_id
                 WHERE tasks.project_id = ?1 AND task_assignments.user_identity = ?2",
            )?;
            let rows = stmt.query_map(params![project_id, removed_identity], |row| {
                row.get::<_, String>(0)
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        for task_id in &assigned_task_ids {
            tx.execute(
                "DELETE FROM task_assignments WHERE task_id = ?1 AND user_identity = ?2",
                params![task_id, removed_identity],
            )?;
            Self::log_change_on(
                &tx,
                "task_assignment",
                &format!("{}__{}", task_id, removed_identity),
                "delete",
            )?;
        }
        Self::log_change_on(&tx, "project_key", project_id, "upsert")?;
        Self::log_change_on(
            &tx,
            "project_member",
            &format!("{}__{}", project_id, removed_identity),
            "delete",
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn create_invitation(
        &self,
        project_id: &str,
        project_name: &str,
        inviter_id: &str,
        inviter_name: &str,
        invitee_id: &str,
        role: &str,
    ) -> Result<()> {
        let id = Uuid::new_v4().to_string();
        self.conn.execute(
            "INSERT INTO invitations (id, project_id, project_name, inviter_identity, inviter_username, invitee_identity, role, status, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'Pending', ?8)",
            params![id, project_id, project_name, inviter_id, inviter_name, invitee_id, role, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    pub fn get_invitations(
        &self,
    ) -> Result<
        Vec<(
            String,
            String,
            String,
            String,
            String,
            String,
            String,
            String,
            String,
        )>,
    > {
        let mut stmt = self.conn.prepare("SELECT id, project_id, project_name, inviter_identity, inviter_username, invitee_identity, role, status, created_at FROM invitations ORDER BY created_at DESC")?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, String>(8)?,
            ))
        })?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    pub fn upsert_encrypted_invitation(&self, invite: &EncryptedInvitationRecord) -> Result<()> {
        self.conn.execute(
            "INSERT INTO invitations
             (id, project_id, project_name, inviter_identity, inviter_username, invitee_identity,
              role, status, created_at, routing_id, inviter_encryption_key, key_nonce,
              key_ciphertext, project_name_nonce, project_name_ciphertext,
              project_id_nonce, project_id_ciphertext)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17)
             ON CONFLICT(id) DO UPDATE SET
              project_id=excluded.project_id, project_name=excluded.project_name,
              inviter_identity=excluded.inviter_identity, inviter_username=excluded.inviter_username,
              invitee_identity=excluded.invitee_identity, role=excluded.role,
              status=excluded.status, created_at=excluded.created_at,
              routing_id=excluded.routing_id, inviter_encryption_key=excluded.inviter_encryption_key,
              key_nonce=excluded.key_nonce, key_ciphertext=excluded.key_ciphertext,
              project_name_nonce=excluded.project_name_nonce,
              project_name_ciphertext=excluded.project_name_ciphertext,
              project_id_nonce=excluded.project_id_nonce,
              project_id_ciphertext=excluded.project_id_ciphertext
             WHERE invitations.status = 'Pending'",
            params![
                invite.id,
                invite.project_id,
                invite.project_name,
                invite.inviter_identity,
                invite.inviter_username,
                invite.invitee_identity,
                invite.role,
                invite.status,
                invite.created_at,
                invite.routing_id,
                invite.inviter_encryption_key,
                invite.key_nonce,
                invite.key_ciphertext,
                invite.project_name_nonce,
                invite.project_name_ciphertext,
                invite.project_id_nonce,
                invite.project_id_ciphertext,
            ],
        )?;
        Ok(())
    }

    pub fn get_encrypted_invitation(
        &self,
        invite_id: &str,
    ) -> Result<Option<EncryptedInvitationRecord>> {
        self.conn
            .query_row(
                "SELECT id, project_id, project_name, inviter_identity, inviter_username,
                 invitee_identity, role, status, created_at, COALESCE(routing_id, ''),
                 COALESCE(inviter_encryption_key, ''), COALESCE(key_nonce, ''),
                 COALESCE(key_ciphertext, ''), COALESCE(project_name_nonce, ''),
                 COALESCE(project_name_ciphertext, ''), COALESCE(project_id_nonce, ''),
                 COALESCE(project_id_ciphertext, '') FROM invitations WHERE id = ?1",
                params![invite_id],
                |row| {
                    Ok(EncryptedInvitationRecord {
                        id: row.get(0)?,
                        project_id: row.get(1)?,
                        project_name: row.get(2)?,
                        inviter_identity: row.get(3)?,
                        inviter_username: row.get(4)?,
                        invitee_identity: row.get(5)?,
                        role: row.get(6)?,
                        status: row.get(7)?,
                        created_at: row.get(8)?,
                        routing_id: row.get(9)?,
                        inviter_encryption_key: row.get(10)?,
                        key_nonce: row.get(11)?,
                        key_ciphertext: row.get(12)?,
                        project_name_nonce: row.get(13)?,
                        project_name_ciphertext: row.get(14)?,
                        project_id_nonce: row.get(15)?,
                        project_id_ciphertext: row.get(16)?,
                    })
                },
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn apply_accepted_fellowship(
        &self,
        invitation: &EncryptedInvitationRecord,
        project_id: Uuid,
        project_name: &str,
        project_key: &[u8; 32],
        username: &str,
    ) -> Result<()> {
        let project_id = project_id.to_string();
        let tx = self.conn.unchecked_transaction()?;
        let changed = tx.execute(
            "UPDATE invitations SET status = 'Accepted' WHERE id = ?1 AND status = 'Pending'
             AND routing_id = ?2 AND invitee_identity = ?3",
            params![invitation.id, invitation.routing_id, invitation.invitee_identity],
        )?;
        if changed == 0 {
            anyhow::ensure!(
                self.get_encrypted_invitation(&invitation.id)?.is_some_and(|current|
                    current.status == "Accepted" && current.routing_id == invitation.routing_id
                    && current.invitee_identity == invitation.invitee_identity),
                "Fellowship invitation changed before it could be saved"
            );
            return Ok(());
        }
        anyhow::ensure!(
            !self.is_project_route_revoked(&invitation.routing_id)?,
            "This Fellowship invitation has been superseded"
        );
        if let Some((route, _)) = self.get_project_encryption_key(&project_id)? {
            anyhow::ensure!(route == invitation.routing_id, "This Fellowship invitation has been superseded");
        }

        // La invitación sirve para abrir la campaña; el historial del dueño trae sus datos reales.
        tx.execute(
            "INSERT INTO projects (id, name, created_at, updated_at, owner_identity, owner_username, is_shared)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1)
             ON CONFLICT(id) DO UPDATE SET is_shared = 1,
                 owner_identity = COALESCE(projects.owner_identity, excluded.owner_identity),
                 owner_username = COALESCE(projects.owner_username, excluded.owner_username)",
            params![project_id, project_name, invitation.created_at, DateTime::<Utc>::UNIX_EPOCH.to_rfc3339(),
                invitation.inviter_identity, invitation.inviter_username],
        )?;
        for (identity, name, role) in [
            (invitation.inviter_identity.as_str(), invitation.inviter_username.as_str(), "Owner"),
            (invitation.invitee_identity.as_str(), username, invitation.role.as_str()),
        ] {
            tx.execute(
                "INSERT OR IGNORE INTO project_members (project_id, user_identity, user_username, role)
                 VALUES (?1, ?2, ?3, ?4)",
                params![project_id, identity, name, role],
            )?;
        }
        // Solo la llave de cuenta debe viajar a los demás dispositivos de esta persona.
        self.save_project_encryption_key(&project_id, &invitation.routing_id, project_key)?;
        tx.commit()?;
        Ok(())
    }

    pub fn update_invitation_status(&self, invite_id: &str, status: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE invitations SET status = ?1 WHERE id = ?2",
            params![status, invite_id],
        )?;
        Ok(())
    }

    pub fn add_chronicle_message(
        &self,
        project_id: &str,
        sender_identity: &str,
        sender_username: &str,
        content: &str,
        msg_type: &str,
    ) -> Result<String> {
        let id = Uuid::new_v4().to_string();
        let ts = Utc::now().to_rfc3339();
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO chronicle_messages (id, project_id, sender_identity, sender_username, content, message_type, timestamp) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![id, project_id, sender_identity, sender_username, content, msg_type, ts],
        )?;
        Self::log_change_on(&tx, "chronicle_message", &id, "create")?;
        tx.commit()?;
        Ok(id)
    }

    pub fn get_chronicle_messages(
        &self,
        project_id: &str,
    ) -> Result<Vec<(String, String, String, String, String, String, String)>> {
        let mut stmt = self.conn.prepare("SELECT id, project_id, sender_identity, sender_username, content, message_type, timestamp FROM chronicle_messages WHERE project_id = ?1 ORDER BY timestamp ASC")?;
        let rows = stmt.query_map(params![project_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
            ))
        })?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    pub fn search_chronicle_messages(
        &self,
        query: &str,
    ) -> Result<
        Vec<(
            String,
            String,
            String,
            String,
            String,
            String,
            String,
            String,
        )>,
    > {
        let query_param = format!("%{}%", query);
        let mut stmt = self.conn.prepare("SELECT m.id, m.project_id, m.sender_identity, m.sender_username, m.content, m.message_type, m.timestamp, p.name FROM chronicle_messages m JOIN projects p ON m.project_id = p.id WHERE m.content LIKE ?1 OR m.sender_username LIKE ?1 ORDER BY m.timestamp DESC")?;
        let rows = stmt.query_map(params![query_param], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
            ))
        })?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    pub fn add_message_reaction(
        &self,
        message_id: &str,
        user_identity: &str,
        emoji: &str,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO message_reactions (message_id, user_identity, emoji) VALUES (?1, ?2, ?3)",
            params![message_id, user_identity, emoji],
        )?;
        Ok(())
    }

    pub fn get_message_reactions(&self, message_id: &str) -> Result<Vec<(String, String)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT user_identity, emoji FROM message_reactions WHERE message_id = ?1")?;
        let rows = stmt.query_map(params![message_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    pub fn log_activity(
        &self,
        project_id: Option<&str>,
        event_type: &str,
        description: &str,
        user_identity: &str,
        user_username: &str,
    ) -> Result<()> {
        let id = Uuid::new_v4().to_string();
        self.conn.execute(
            "INSERT INTO activity_log (id, project_id, event_type, description, user_identity, user_username, timestamp) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![id, project_id, event_type, description, user_identity, user_username, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    pub fn get_recent_activities(
        &self,
        limit: i32,
    ) -> Result<
        Vec<(
            String,
            Option<String>,
            String,
            String,
            String,
            String,
            String,
        )>,
    > {
        let mut stmt = self.conn.prepare("SELECT id, project_id, event_type, description, user_identity, user_username, timestamp FROM activity_log ORDER BY timestamp DESC LIMIT ?1")?;
        let rows = stmt.query_map(params![limit], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
            ))
        })?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    pub fn get_activity_log_for_project(
        &self,
        project_id: &str,
        limit: usize,
    ) -> Result<
        Vec<(
            String,
            Option<String>,
            String,
            String,
            String,
            String,
            String,
        )>,
    > {
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, event_type, description, user_identity, user_username, timestamp FROM activity_log WHERE project_id = ?1 ORDER BY timestamp DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![project_id, limit as i64], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
            ))
        })?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    pub fn create_notification(
        &self,
        notif_type: &str,
        title: &str,
        content: &str,
        target_id: Option<&str>,
    ) -> Result<()> {
        let id = Uuid::new_v4().to_string();
        self.conn.execute(
            "INSERT INTO notifications (id, notification_type, title, content, target_id, read, created_at) VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6)",
            params![id, notif_type, title, content, target_id, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    pub fn create_notification_once(
        &self,
        id: &str,
        notif_type: &str,
        title: &str,
        content: &str,
        target_id: Option<&str>,
    ) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT OR IGNORE INTO notifications (id, notification_type, title, content, target_id, read, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, COALESCE((SELECT read FROM notification_states WHERE notification_id = ?1), 0), ?6)",
            params![id, notif_type, title, content, target_id, now],
        )?;
        Ok(())
    }

    pub fn get_notifications(
        &self,
    ) -> Result<Vec<(String, String, String, String, Option<String>, bool, String)>> {
        let mut stmt = self.conn.prepare("SELECT id, notification_type, title, content, target_id, read, created_at FROM notifications ORDER BY created_at DESC")?;
        let rows = stmt.query_map([], |row| {
            let read_int: i32 = row.get(5)?;
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, Option<String>>(4)?,
                read_int != 0,
                row.get::<_, String>(6)?,
            ))
        })?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    pub fn mark_notification_read(&self, id: &str) -> Result<()> {
        self.set_notification_read_state(id, true)
    }

    pub fn mark_notification_unread(&self, id: &str) -> Result<()> {
        self.set_notification_read_state(id, false)
    }

    fn set_notification_read_state(&self, id: &str, read: bool) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "UPDATE notifications SET read = ?1 WHERE id = ?2",
            params![read as i32, id],
        )?;
        tx.execute(
            "INSERT INTO notification_states (notification_id, read, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(notification_id) DO UPDATE SET read=excluded.read, updated_at=excluded.updated_at",
            params![id, read as i32, now],
        )?;
        Self::log_change_on(&tx, "notification_state", id, "upsert")?;
        tx.commit()?;
        Ok(())
    }

    pub fn mark_all_notifications_read(&self) -> Result<()> {
        let ids = self
            .get_notifications()?
            .into_iter()
            .map(|notice| notice.0)
            .collect::<Vec<_>>();
        for id in ids {
            self.set_notification_read_state(&id, true)?;
        }
        Ok(())
    }

    pub fn get_unread_notifications_count(&self) -> Result<i32> {
        let count: i32 = self.conn.query_row(
            "SELECT COUNT(*) FROM notifications WHERE read = 0",
            [],
            |row| row.get(0),
        )?;
        Ok(count)
    }

    pub fn assign_task(
        &self,
        task_id: &str,
        user_identity: &str,
        user_username: &str,
    ) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT OR REPLACE INTO task_assignments (task_id, user_identity, user_username) VALUES (?1, ?2, ?3)",
            params![task_id, user_identity, user_username],
        )?;
        let compound_id = format!("{}__{}", task_id, user_identity);
        Self::log_change_on(&tx, "task_assignment", &compound_id, "assign")?;
        tx.commit()?;
        Ok(())
    }

    pub fn get_task_assignments(&self, task_id: &str) -> Result<Vec<(String, String)>> {
        let mut stmt = self.conn.prepare(
            "SELECT user_identity, user_username FROM task_assignments WHERE task_id = ?1",
        )?;
        let rows = stmt.query_map(params![task_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    /// Bulk sibling of get_task_assignments — one query for every task in a project
    /// instead of one per task, for callers (e.g. the workspace task-list filter)
    /// that need assignments for many tasks at once.
    pub fn get_task_assignments_by_project(
        &self,
        project_id: &str,
    ) -> Result<std::collections::HashMap<String, Vec<(String, String)>>> {
        let mut stmt = self.conn.prepare(
            "SELECT task_assignments.task_id, task_assignments.user_identity, task_assignments.user_username
             FROM task_assignments
             JOIN tasks ON tasks.id = task_assignments.task_id
             WHERE tasks.project_id = ?1",
        )?;
        let rows = stmt.query_map(params![project_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        let mut map: std::collections::HashMap<String, Vec<(String, String)>> =
            std::collections::HashMap::new();
        for r in rows {
            let (task_id, identity, username) = r?;
            map.entry(task_id).or_default().push((identity, username));
        }
        Ok(map)
    }

    pub fn get_task_ids_assigned_to(&self, user_identity: &str) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT ta.task_id
             FROM task_assignments ta
             JOIN tasks t ON t.id = ta.task_id
             WHERE ta.user_identity = ?1
             ORDER BY t.completed ASC,
                      CASE t.priority WHEN 'High' THEN 0 WHEN 'Medium' THEN 1 ELSE 2 END,
                      COALESCE(t.due_date, '9999-12-31') ASC",
        )?;
        let rows = stmt.query_map(params![user_identity], |row| row.get::<_, String>(0))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn get_quest_status(
        &self,
        task_id: &str,
        completed: bool,
    ) -> Result<crate::models::QuestStatus> {
        if completed {
            return Ok(crate::models::QuestStatus::Done);
        }
        let stored = self
            .conn
            .query_row(
                "SELECT status FROM task_statuses WHERE task_id = ?1",
                params![task_id],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        let stored_status = stored
            .as_deref()
            .map(crate::models::QuestStatus::from_str)
            .unwrap_or(crate::models::QuestStatus::Backlog);
        // Dependencies temporarily obstruct a Quest without overwriting its chosen
        // stance. Once every blocker is resolved, the Quest returns to that stance;
        // a manually selected Path Obstructed stance remains blocked on its own.
        if stored_status != crate::models::QuestStatus::Blocked
            && self.has_unresolved_task_dependencies(task_id)?
        {
            Ok(crate::models::QuestStatus::Blocked)
        } else {
            Ok(stored_status)
        }
    }

    /// Bulk sibling of get_quest_status — computes every task's status for a whole
    /// project in two queries instead of one query (plus a dependency check) per task.
    pub fn get_quest_statuses_by_project(
        &self,
        project_id: &str,
    ) -> Result<std::collections::HashMap<String, crate::models::QuestStatus>> {
        let mut blocked_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
        {
            let mut stmt = self.conn.prepare(
                "SELECT DISTINCT d.task_id
                 FROM task_dependencies d
                 JOIN tasks blocker ON blocker.id = d.depends_on_task_id
                 WHERE d.project_id = ?1 AND blocker.completed = 0",
            )?;
            let rows = stmt.query_map(params![project_id], |row| row.get::<_, String>(0))?;
            for r in rows {
                blocked_ids.insert(r?);
            }
        }

        let mut map = std::collections::HashMap::new();
        let mut stmt = self.conn.prepare(
            "SELECT tasks.id, tasks.completed, task_statuses.status
             FROM tasks
             LEFT JOIN task_statuses ON task_statuses.task_id = tasks.id
             WHERE tasks.project_id = ?1",
        )?;
        let rows = stmt.query_map(params![project_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, bool>(1)?,
                row.get::<_, Option<String>>(2)?,
            ))
        })?;
        for r in rows {
            let (task_id, completed, stored) = r?;
            let status = if completed {
                crate::models::QuestStatus::Done
            } else {
                let stored_status = stored
                    .as_deref()
                    .map(crate::models::QuestStatus::from_str)
                    .unwrap_or(crate::models::QuestStatus::Backlog);
                if stored_status != crate::models::QuestStatus::Blocked
                    && blocked_ids.contains(&task_id)
                {
                    crate::models::QuestStatus::Blocked
                } else {
                    stored_status
                }
            };
            map.insert(task_id, status);
        }
        Ok(map)
    }

    pub fn set_quest_status(
        &self,
        task_id: &str,
        project_id: &str,
        status: crate::models::QuestStatus,
        actor_identity: &str,
        actor_username: &str,
    ) -> Result<()> {
        if status == crate::models::QuestStatus::Done {
            return Err(anyhow::anyhow!("Use quest completion to mark a quest Done"));
        }
        let now = Utc::now().to_rfc3339();
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO task_statuses (task_id, project_id, status, changed_by_identity, changed_by_username, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(task_id) DO UPDATE SET project_id=excluded.project_id, status=excluded.status,
                 changed_by_identity=excluded.changed_by_identity, changed_by_username=excluded.changed_by_username,
                 updated_at=excluded.updated_at",
            params![task_id, project_id, status.name(), actor_identity, actor_username, now],
        )?;
        Self::log_change_on(&tx, "task_status", task_id, "upsert")?;
        tx.commit()?;
        Ok(())
    }

    pub fn add_task_dependency(
        &self,
        task_id: &str,
        depends_on_task_id: &str,
        project_id: &str,
        actor_identity: &str,
        actor_username: &str,
    ) -> Result<()> {
        if task_id == depends_on_task_id {
            return Err(anyhow::anyhow!("A Quest cannot depend on itself"));
        }
        let task_project: Option<String> = self
            .conn
            .query_row(
                "SELECT project_id FROM tasks WHERE id = ?1 AND parent_task_id IS NULL",
                params![task_id],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        let blocker_project: Option<String> = self
            .conn
            .query_row(
                "SELECT project_id FROM tasks WHERE id = ?1 AND parent_task_id IS NULL",
                params![depends_on_task_id],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        if task_project.as_deref() != Some(project_id)
            || blocker_project.as_deref() != Some(project_id)
        {
            return Err(anyhow::anyhow!(
                "Quest dependencies must connect two Quests in the same Campaign"
            ));
        }

        let mut frontier = vec![depends_on_task_id.to_string()];
        let mut visited = std::collections::HashSet::new();
        while let Some(candidate) = frontier.pop() {
            if candidate == task_id {
                return Err(anyhow::anyhow!("That dependency would create a cycle"));
            }
            if !visited.insert(candidate.clone()) {
                continue;
            }
            let mut stmt = self
                .conn
                .prepare("SELECT depends_on_task_id FROM task_dependencies WHERE task_id = ?1")?;
            frontier.extend(
                stmt.query_map(params![candidate], |row| row.get::<_, String>(0))?
                    .filter_map(|row| row.ok()),
            );
        }

        let now = Utc::now().to_rfc3339();
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT OR IGNORE INTO task_dependencies
             (task_id, depends_on_task_id, project_id, created_by_identity, created_by_username, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![task_id, depends_on_task_id, project_id, actor_identity, actor_username, now],
        )?;
        if tx.changes() > 0 {
            Self::log_change_on(
                &tx,
                "task_dependency",
                &format!("{}__{}", task_id, depends_on_task_id),
                "upsert",
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn remove_task_dependency(&self, task_id: &str, depends_on_task_id: &str) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM task_dependencies WHERE task_id = ?1 AND depends_on_task_id = ?2",
            params![task_id, depends_on_task_id],
        )?;
        if tx.changes() > 0 {
            Self::log_change_on(
                &tx,
                "task_dependency",
                &format!("{}__{}", task_id, depends_on_task_id),
                "delete",
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn get_task_dependencies(&self, task_id: &str) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT depends_on_task_id FROM task_dependencies WHERE task_id = ?1 ORDER BY created_at",
        )?;
        let rows = stmt.query_map(params![task_id], |row| row.get::<_, String>(0))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn has_unresolved_task_dependencies(&self, task_id: &str) -> Result<bool> {
        self.conn
            .query_row(
                "SELECT EXISTS(
                SELECT 1 FROM task_dependencies d
                JOIN tasks blocker ON blocker.id = d.depends_on_task_id
                WHERE d.task_id = ?1 AND blocker.completed = 0
             )",
                params![task_id],
                |row| row.get(0),
            )
            .map_err(Into::into)
    }

    pub fn get_unresolved_task_dependency_titles(&self, task_id: &str) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT blocker.title
             FROM task_dependencies d
             JOIN tasks blocker ON blocker.id = d.depends_on_task_id
             WHERE d.task_id = ?1 AND blocker.completed = 0
             ORDER BY d.created_at, blocker.title",
        )?;
        let rows = stmt.query_map(params![task_id], |row| row.get::<_, String>(0))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn get_tasks_blocked_by(&self, blocker_task_id: &str) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT task_id FROM task_dependencies WHERE depends_on_task_id = ?1 ORDER BY created_at",
        )?;
        let rows = stmt.query_map(params![blocker_task_id], |row| row.get::<_, String>(0))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn add_task_comment(
        &self,
        task_id: &str,
        project_id: &str,
        author_identity: &str,
        author_username: &str,
        content: &str,
        mentioned_identities: &[String],
    ) -> Result<String> {
        let content = content.trim();
        if content.is_empty() {
            return Err(anyhow::anyhow!("A Council message cannot be empty"));
        }
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        let mentions = serde_json::to_string(mentioned_identities)?;
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO task_comments (id, task_id, project_id, author_identity, author_username, content, mentioned_identities, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
            params![id, task_id, project_id, author_identity, author_username, content, mentions, now],
        )?;
        Self::log_change_on(&tx, "task_comment", &id, "create")?;
        tx.commit()?;
        Ok(id)
    }

    pub fn get_task_comments(&self, task_id: &str) -> Result<Vec<TaskComment>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, task_id, project_id, author_identity, author_username, content,
                    mentioned_identities, created_at, updated_at, edited_at, deleted_at
             FROM task_comments WHERE task_id = ?1 ORDER BY created_at ASC",
        )?;
        let rows = stmt.query_map(params![task_id], |row| {
            let mentions: String = row.get(6)?;
            Ok(TaskComment {
                id: row.get(0)?,
                task_id: row.get(1)?,
                project_id: row.get(2)?,
                author_identity: row.get(3)?,
                author_username: row.get(4)?,
                content: row.get(5)?,
                mentioned_identities: serde_json::from_str(&mentions).unwrap_or_default(),
                created_at: row.get(7)?,
                updated_at: row.get(8)?,
                edited_at: row.get(9)?,
                deleted_at: row.get(10)?,
            })
        })?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn edit_task_comment(
        &self,
        comment_id: &str,
        author_identity: &str,
        content: &str,
        mentioned_identities: &[String],
    ) -> Result<()> {
        let content = content.trim();
        if content.is_empty() {
            return Err(anyhow::anyhow!("A Council message cannot be empty"));
        }
        let now = Utc::now().to_rfc3339();
        let mentions = serde_json::to_string(mentioned_identities)?;
        let tx = self.conn.unchecked_transaction()?;
        let changed = tx.execute(
            "UPDATE task_comments SET content = ?1, mentioned_identities = ?2,
                    updated_at = ?3, edited_at = ?3
             WHERE id = ?4 AND author_identity = ?5 AND deleted_at IS NULL",
            params![content, mentions, now, comment_id, author_identity],
        )?;
        if changed != 1 {
            return Err(anyhow::anyhow!(
                "Only the author may edit this Council message"
            ));
        }
        Self::log_change_on(&tx, "task_comment", comment_id, "upsert")?;
        tx.commit()?;
        Ok(())
    }

    pub fn withdraw_task_comment(&self, comment_id: &str, author_identity: &str) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let tx = self.conn.unchecked_transaction()?;
        let changed = tx.execute(
            "UPDATE task_comments SET content = '', updated_at = ?1, deleted_at = ?1
             WHERE id = ?2 AND author_identity = ?3 AND deleted_at IS NULL",
            params![now, comment_id, author_identity],
        )?;
        if changed != 1 {
            return Err(anyhow::anyhow!(
                "Only the author may withdraw this Council message"
            ));
        }
        Self::log_change_on(&tx, "task_comment", comment_id, "upsert")?;
        tx.commit()?;
        Ok(())
    }

    pub fn clear_task_assignments(&self, task_id: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM task_assignments WHERE task_id = ?1",
            params![task_id],
        )?;
        Ok(())
    }

    pub fn update_presence(
        &self,
        user_identity: &str,
        username: &str,
        online: bool,
        last_seen: &str,
        current_project: Option<&str>,
        privacy: &str,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO presence (user_identity, username, online, last_seen, current_project, privacy_status) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                user_identity,
                username,
                if online { 1 } else { 0 },
                last_seen,
                current_project,
                privacy
            ],
        )?;
        Ok(())
    }

    pub fn get_presence_list(
        &self,
    ) -> Result<Vec<(String, String, bool, String, Option<String>, String)>> {
        let mut stmt = self.conn.prepare("SELECT user_identity, username, online, last_seen, current_project, privacy_status FROM presence ORDER BY username ASC")?;
        let rows = stmt.query_map([], |row| {
            let online_int: i32 = row.get(2)?;
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                online_int != 0,
                row.get::<_, String>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, String>(5)?,
            ))
        })?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    pub fn add_chronicle_entry(&self, day_number: i32, text: &str) -> Result<()> {
        let id = Uuid::new_v4().to_string();
        self.conn.execute(
            "INSERT INTO great_chronicle (id, day_number, entry_text, timestamp) VALUES (?1, ?2, ?3, ?4)",
            params![id, day_number, text, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    pub fn get_chronicle_entries(&self) -> Result<Vec<(String, i32, String, String)>> {
        let mut stmt = self.conn.prepare("SELECT id, day_number, entry_text, timestamp FROM great_chronicle ORDER BY timestamp DESC")?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i32>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    pub fn get_class_quests(
        &self,
        class_name: &str,
    ) -> Result<Vec<(String, i32, String, String, String, i32, i32, String)>> {
        let mut stmt = self.conn.prepare("SELECT class_name, unlock_level, quest_name, description, status, progress, target, lore_reward FROM class_quests WHERE class_name = ?1 ORDER BY unlock_level ASC")?;
        let rows = stmt.query_map(params![class_name], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i32>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, i32>(5)?,
                row.get::<_, i32>(6)?,
                row.get::<_, String>(7)?,
            ))
        })?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    pub fn update_class_quest_progress(
        &self,
        class_name: &str,
        unlock_level: i32,
        progress: i32,
    ) -> Result<()> {
        self.conn.execute(
            "UPDATE class_quests SET progress = ?1 WHERE class_name = ?2 AND unlock_level = ?3",
            params![progress, class_name, unlock_level],
        )?;
        Ok(())
    }

    pub fn complete_class_quest(&self, class_name: &str, unlock_level: i32) -> Result<()> {
        self.conn.execute(
            "UPDATE class_quests SET status = 'Completed' WHERE class_name = ?1 AND unlock_level = ?2",
            params![class_name, unlock_level],
        )?;
        Ok(())
    }

    pub fn start_class_quest(&self, class_name: &str, unlock_level: i32) -> Result<()> {
        self.conn.execute(
            "UPDATE class_quests SET status = 'Active' WHERE class_name = ?1 AND unlock_level = ?2",
            params![class_name, unlock_level],
        )?;
        Ok(())
    }

    pub fn activate_class_quests_up_to_level(&self, class_name: &str, level: i32) -> Result<()> {
        self.conn.execute(
            "UPDATE class_quests SET status = 'Available' WHERE class_name = ?1 AND unlock_level <= ?2 AND status = 'Locked'",
            params![class_name, level],
        )?;
        Ok(())
    }

    pub fn get_legendary_titles(&self) -> Result<Vec<(String, String, String, bool, bool)>> {
        let mut stmt = self.conn.prepare("SELECT title_id, title_name, description, unlocked, equipped FROM legendary_titles ORDER BY title_name ASC")?;
        let rows = stmt.query_map([], |row| {
            let unlocked_int: i32 = row.get(3)?;
            let equipped_int: i32 = row.get(4)?;
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                unlocked_int != 0,
                equipped_int != 0,
            ))
        })?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    pub fn unlock_legendary_title(&self, title_id: &str) -> Result<bool> {
        let already_unlocked: Option<i32> = self
            .conn
            .query_row(
                "SELECT unlocked FROM legendary_titles WHERE title_id = ?1",
                params![title_id],
                |row| row.get(0),
            )
            .optional()?;

        match already_unlocked {
            None => Ok(false),
            Some(1) => Ok(false),
            Some(_) => {
                let changed = self.conn.execute(
                    "UPDATE legendary_titles SET unlocked = 1 WHERE title_id = ?1 AND unlocked = 0",
                    params![title_id],
                )?;
                Ok(changed > 0)
            }
        }
    }

    pub fn equip_legendary_title(&self, title_id: Option<&str>) -> Result<()> {
        self.conn
            .execute("UPDATE legendary_titles SET equipped = 0", [])?;
        if let Some(tid) = title_id {
            self.conn.execute(
                "UPDATE legendary_titles SET equipped = 1 WHERE title_id = ?1 AND unlocked = 1",
                params![tid],
            )?;
        }
        Ok(())
    }

    pub fn get_equipped_legendary_title(&self) -> Result<Option<String>> {
        let title_name: Option<String> = self
            .conn
            .query_row(
                "SELECT title_name FROM legendary_titles WHERE equipped = 1 LIMIT 1",
                [],
                |row| row.get(0),
            )
            .optional()?;
        Ok(title_name)
    }

    pub fn get_relics(&self) -> Result<Vec<(String, String, String, bool, Option<String>)>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, description, unlocked, unlocked_at FROM relics ORDER BY name ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            let unlocked_int: i32 = row.get(3)?;
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                unlocked_int != 0,
                row.get::<_, Option<String>>(4)?,
            ))
        })?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    pub fn unlock_relic(&self, id: &str) -> Result<bool> {
        let already_unlocked: Option<i32> = self
            .conn
            .query_row(
                "SELECT unlocked FROM relics WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()?;

        match already_unlocked {
            None => Ok(false),
            Some(1) => Ok(false),
            Some(_) => {
                let changed = self.conn.execute(
                    "UPDATE relics SET unlocked = 1, unlocked_at = ?2 WHERE id = ?1 AND unlocked = 0",
                    params![id, Utc::now().to_rfc3339()],
                )?;
                Ok(changed > 0)
            }
        }
    }

    pub fn add_companion_lore(&self, text: &str) -> Result<()> {
        let id = Uuid::new_v4().to_string();
        self.conn.execute(
            "INSERT INTO companion_lore (id, story_text, timestamp) VALUES (?1, ?2, ?3)",
            params![id, text, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    pub fn get_companion_lore(&self) -> Result<Vec<(String, String, String)>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, story_text, timestamp FROM companion_lore ORDER BY timestamp DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    pub fn get_lore_entries(
        &self,
    ) -> Result<Vec<(String, String, String, String, bool, Option<String>)>> {
        let mut stmt = self.conn.prepare("SELECT id, category, title, content, unlocked, unlocked_at FROM lore_library ORDER BY title ASC")?;
        let rows = stmt.query_map([], |row| {
            let unlocked_int: i32 = row.get(4)?;
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                unlocked_int != 0,
                row.get::<_, Option<String>>(5)?,
            ))
        })?;
        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }

        // orden custom: por categoría primero; World/Class se ordenan por número del ID, no por título — cambiarlo rompe la narrativa
        list.sort_by(|a, b| {
            if a.1 != b.1 {
                a.1.cmp(&b.1)
            } else if a.1 == "World" {
                let a_num =
                    a.0.strip_prefix("world_chapter_")
                        .and_then(|s| s.parse::<usize>().ok())
                        .unwrap_or(999);
                let b_num =
                    b.0.strip_prefix("world_chapter_")
                        .and_then(|s| s.parse::<usize>().ok())
                        .unwrap_or(999);
                a_num.cmp(&b_num)
            } else if a.1 == "Class" {
                // Ordena por clase primero (shared al inicio y al final), luego por nivel
                let class_sort_key = |id: &str| -> (usize, usize) {
                    if id == "class_six_orders" {
                        return (0, 0);
                    }
                    if id == "class_council_orders" {
                        return (99, 0);
                    }
                    let class_order = if id.starts_with("class_warlock_") {
                        1
                    } else if id.starts_with("class_paladin_") {
                        2
                    } else if id.starts_with("class_sage_") {
                        3
                    } else if id.starts_with("class_architect_") {
                        4
                    } else if id.starts_with("class_chronomancer_") {
                        5
                    } else if id.starts_with("class_accountant_") {
                        6
                    } else {
                        50
                    };
                    let level = id
                        .split('_')
                        .last()
                        .and_then(|s| s.parse::<usize>().ok())
                        .unwrap_or(0);
                    (class_order, level)
                };
                class_sort_key(&a.0).cmp(&class_sort_key(&b.0))
            } else {
                let title_cmp = a.2.cmp(&b.2);
                if title_cmp == std::cmp::Ordering::Equal {
                    a.0.cmp(&b.0)
                } else {
                    title_cmp
                }
            }
        });

        Ok(list)
    }

    pub fn unlock_lore_entry(&self, id: &str) -> Result<bool> {
        // el WHERE unlocked = 0 hace esto atómico — elimina la carrera SELECT→UPDATE y retorna 0 si ya estaba desbloqueado
        let tx = self.conn.unchecked_transaction()?;
        let changed = tx.execute(
            "UPDATE lore_library SET unlocked = 1, unlocked_at = ?2 WHERE id = ?1 AND unlocked = 0",
            params![id, Utc::now().to_rfc3339()],
        )?;
        if changed > 0 {
            Self::log_change_on(&tx, "lore_unlock", id, "unlock")?;
            tx.commit()?;
            Ok(true)
        } else {
            tx.commit()?;
            Ok(false)
        }
    }

    pub fn unlock_lore_for_chapter(&self, chapter_id: &str) -> Result<usize> {
        let mut stmt = self.conn.prepare(
            "SELECT id FROM lore_library WHERE unlocked = 0 AND unlock_type = 'chapter_reward' AND unlock_chapter_id = ?1",
        )?;
        let rows = stmt.query_map(params![chapter_id], |row| row.get::<_, String>(0))?;
        let mut ids = Vec::new();
        for row in rows {
            ids.push(row?);
        }

        let mut unlocked = 0usize;
        for id in ids {
            if self.unlock_lore_entry(&id)? {
                unlocked += 1;
            }
        }
        Ok(unlocked)
    }

    pub fn unlock_lore_by_title(&self, title: &str) -> Result<bool> {
        let row_opt: Option<(String, i32)> = self
            .conn
            .query_row(
                "SELECT id, unlocked FROM lore_library WHERE title = ?1 LIMIT 1",
                params![title],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;

        if let Some((id, unlocked)) = row_opt {
            if unlocked == 0 {
                self.conn.execute(
                    "UPDATE lore_library SET unlocked = 1, unlocked_at = ?2 WHERE id = ?1",
                    params![id, Utc::now().to_rfc3339()],
                )?;
                Ok(true)
            } else {
                Ok(false)
            }
        } else {
            Ok(false)
        }
    }

    pub fn insert_custom_lore_entry(
        &self,
        id: &str,
        category: &str,
        title: &str,
        content: &str,
        unlocked: bool,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO lore_library (id, category, title, content, unlocked, unlocked_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                id,
                category,
                title,
                content,
                if unlocked { 1 } else { 0 },
                if unlocked { Some(Utc::now().to_rfc3339()) } else { None }
            ],
        )?;
        Ok(())
    }

    pub fn discover_memory_fragment(
        &self,
        trigger: &str,
        chance_multiplier: f64,
    ) -> Result<Option<(String, String)>> {
        use rand::Rng;
        let mut rng = rand::thread_rng();

        let base_common: f64 = match trigger {
            "task" => 0.05,
            "high_priority_task" => 0.10,
            "project_complete" => 0.25,
            "level_up" => 0.15,
            "daily_adventure" => 0.10,
            "zen_water" => 0.02,
            _ => 0.05,
        };
        let common_chance = (base_common * chance_multiplier).min(1.0);
        let rare_chance = (0.01 * chance_multiplier).min(1.0);
        let legendary_chance = (0.001 * chance_multiplier).min(1.0);

        // se evalúa de mayor a menor rareza para que legendary no quede eclipsado por common al mismo tiempo
        let rarity = if rng.gen_bool(legendary_chance) {
            "legendary"
        } else if rng.gen_bool(rare_chance) {
            "rare"
        } else if rng.gen_bool(common_chance) {
            "common"
        } else {
            return Ok(None);
        };

        let candidates: &[&str] = match rarity {
            "legendary" => &["memory_999"],
            "rare" => &["memory_077", "memory_112", "memory_144", "memory_188"],
            _ => &[
                "memory_001",
                "memory_002",
                "memory_003",
                "memory_004",
                "memory_005",
                "memory_006",
                "memory_007",
                "memory_008",
                "memory_009",
                "memory_010",
            ],
        };

        let mut undiscovered: Vec<(String, String)> = Vec::new();
        for &id in candidates {
            let row: Option<(String, i32)> = self
                .conn
                .query_row(
                    "SELECT title, unlocked FROM lore_library WHERE id = ?1",
                    params![id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            if let Some((title, unlocked)) = row {
                if unlocked == 0 {
                    undiscovered.push((id.to_string(), title));
                }
            }
        }

        if undiscovered.is_empty() {
            return Ok(None);
        }

        let idx = rng.gen_range(0..undiscovered.len());
        let (id, title) = undiscovered.swap_remove(idx);
        self.conn.execute(
            "UPDATE lore_library SET unlocked = 1, unlocked_at = ?2 WHERE id = ?1",
            params![id, Utc::now().to_rfc3339()],
        )?;
        Ok(Some((id, title)))
    }

    pub fn verify_data_integrity(&self) -> Result<Vec<String>> {
        let mut reports = Vec::new();

        // las tareas huérfanas se desconectan (project_id = NULL) en vez de borrarse — el usuario no pierde el trabajo
        let orphaned_tasks: i32 = self.conn.query_row(
            "SELECT count(*) FROM tasks WHERE project_id IS NOT NULL AND project_id NOT IN (SELECT id FROM projects)",
            [],
            |row| row.get(0)
        )?;
        if orphaned_tasks > 0 {
            self.conn.execute(
                "UPDATE tasks SET project_id = NULL WHERE project_id IS NOT NULL AND project_id NOT IN (SELECT id FROM projects)",
                []
            )?;
            reports.push(format!(
                "Repaired {} orphaned task project references.",
                orphaned_tasks
            ));
        }

        let orphaned_notes: i32 = self.conn.query_row(
            "SELECT count(*) FROM notes WHERE project_id IS NOT NULL AND project_id NOT IN (SELECT id FROM projects)",
            [],
            |row| row.get(0)
        )?;
        if orphaned_notes > 0 {
            self.conn.execute(
                "UPDATE notes SET project_id = NULL WHERE project_id IS NOT NULL AND project_id NOT IN (SELECT id FROM projects)",
                []
            )?;
            reports.push(format!(
                "Repaired {} orphaned note project references.",
                orphaned_notes
            ));
        }

        // los milestones huérfanos sí se borran (a diferencia de tareas/notas) — sin proyecto no tienen contexto y el schema lo requiere
        let orphaned_milestones: i32 = self.conn.query_row(
            "SELECT count(*) FROM milestones WHERE project_id NOT IN (SELECT id FROM projects)",
            [],
            |row| row.get(0),
        )?;
        if orphaned_milestones > 0 {
            self.conn.execute(
                "DELETE FROM milestones WHERE project_id NOT IN (SELECT id FROM projects)",
                [],
            )?;
            reports.push(format!(
                "Cleaned up {} orphaned milestones with missing projects.",
                orphaned_milestones
            ));
        }

        let count_streaks: i32 =
            self.conn
                .query_row("SELECT count(*) FROM streaks", [], |row| row.get(0))?;
        if count_streaks == 0 {
            self.conn.execute(
                "INSERT INTO streaks (id, current_streak, best_streak, last_active_day) VALUES ('streak_id', 0, 0, NULL)",
                [],
            )?;
            reports.push("Initialized missing streak records.".to_string());
        }

        let count_tree: i32 = self
            .conn
            .query_row("SELECT count(*) FROM zen_tree", [], |row| row.get(0))?;
        if count_tree == 0 {
            let tree_id = Uuid::new_v4().to_string();
            self.conn.execute(
                "INSERT INTO zen_tree (id, growth, health, stage, last_watered, water_today) VALUES (?1, 0, 100, 1, NULL, 0)",
                params![tree_id],
            )?;
            reports.push("Initialized missing Zen Tree records.".to_string());
        }

        Ok(reports)
    }

    pub fn verify_db_backup(backup_path: &Path) -> Result<bool> {
        let conn = Connection::open_with_flags(backup_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let integrity: String = conn.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
        let foreign_keys: i64 = conn.query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |row| row.get(0))?;
        Ok(integrity == "ok" && foreign_keys == 0)
    }

    pub fn get_all_known_usernames(&self) -> Result<Vec<String>> {
        let mut names: std::collections::HashSet<String> = std::collections::HashSet::new();

        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT user_username FROM project_members WHERE user_username IS NOT NULL AND user_username != ''",
        )?;
        for row in stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .filter_map(Result::ok)
        {
            names.insert(row.to_lowercase());
        }

        let mut stmt2 = self.conn.prepare(
            "SELECT DISTINCT hero_name FROM global_chronicle WHERE hero_name IS NOT NULL AND hero_name != ''",
        )?;
        for row in stmt2
            .query_map([], |r| r.get::<_, String>(0))?
            .filter_map(Result::ok)
        {
            names.insert(row.to_lowercase());
        }

        let mut stmt3 = self.conn.prepare(
            "SELECT DISTINCT username FROM users WHERE username IS NOT NULL AND username != ''",
        )?;
        for row in stmt3
            .query_map([], |r| r.get::<_, String>(0))?
            .filter_map(Result::ok)
        {
            names.insert(row.to_lowercase());
        }

        Ok(names.into_iter().collect())
    }

    pub fn upsert_global_chronicle_entry(
        &self,
        id: &str,
        hero_name: &str,
        event_type: &str,
        description: &str,
        timestamp: &str,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO global_chronicle (id, hero_name, event_type, description, timestamp) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, hero_name, event_type, description, timestamp],
        )?;
        Ok(())
    }

    pub fn upsert_chronicle_entry(&self, e: &GlobalChronicleEntry) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO global_chronicle (id, hero_name, event_type, description, timestamp, hero_class) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            rusqlite::params![e.id, e.hero_name, e.event_type, e.description, e.timestamp, e.hero_class],
        )?;
        // si la fila llegó primero desde otro dispositivo sin hero_class, la completamos aquí — no sobreescribimos datos ya presentes
        if e.hero_class.is_some() {
            self.conn.execute(
                "UPDATE global_chronicle SET hero_class = ?1 WHERE id = ?2 AND hero_class IS NULL",
                rusqlite::params![e.hero_class, e.id],
            )?;
        }
        Ok(())
    }

    pub fn get_global_chronicle_entries(&self) -> Result<Vec<GlobalChronicleEntry>> {
        let cutoff = (Utc::now() - chrono::Duration::days(1)).to_rfc3339();
        let _ = self.cleanup_global_chronicle_entries(1);
        let mut stmt = self.conn.prepare(
            "SELECT id, hero_name, event_type, description, timestamp, hero_class
             FROM global_chronicle
             WHERE timestamp >= ?1
             ORDER BY timestamp DESC
             LIMIT 500",
        )?;
        let entries = stmt
            .query_map(params![cutoff], |row| {
                Ok(GlobalChronicleEntry {
                    id: row.get(0)?,
                    hero_name: row.get(1)?,
                    event_type: row.get(2)?,
                    description: row.get(3)?,
                    timestamp: row.get(4)?,
                    hero_class: row.get(5)?,
                })
            })?
            .filter_map(Result::ok)
            .collect();
        Ok(entries)
    }

    pub fn cleanup_global_chronicle_entries(&self, days: i64) -> Result<usize> {
        let cutoff = (Utc::now() - chrono::Duration::days(days)).to_rfc3339();
        let deleted = self.conn.execute(
            "DELETE FROM global_chronicle WHERE timestamp < ?1",
            params![cutoff],
        )?;
        Ok(deleted)
    }

    // el owner_identity filtra las tareas para que los pulls de proyectos compartidos no inflen el delta del capítulo
    pub fn get_contribution_snapshot(
        &self,
        owner_identity: &str,
    ) -> Result<std::collections::HashMap<String, u64>> {
        let mut map = std::collections::HashMap::new();

        let tasks: u64 = self
            .conn
            .query_row(
                // sólo tareas raíz propias — las subtareas y las de otros colaboradores no cuentan para el capítulo
                "SELECT COUNT(*) FROM tasks WHERE completed = 1 AND parent_task_id IS NULL
             AND (owner_identity IS NULL OR owner_identity = ?1)",
                params![owner_identity],
                |row| row.get::<_, i64>(0),
            )
            .unwrap_or(0) as u64;
        map.insert("tasks_completed".to_string(), tasks);

        let subtasks: u64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM tasks WHERE completed = 1 AND parent_task_id IS NOT NULL
             AND (owner_identity IS NULL OR owner_identity = ?1)",
                params![owner_identity],
                |row| row.get::<_, i64>(0),
            )
            .unwrap_or(0) as u64;
        map.insert("subtasks_completed".to_string(), subtasks);

        let focus: u64 = self.conn.query_row(
            "SELECT COUNT(*) FROM focus_sessions WHERE owner_identity = ?1 OR owner_identity IS NULL",
            params![owner_identity],
            |row| row.get::<_, i64>(0),
        ).unwrap_or(0) as u64;
        map.insert("focus_sessions".to_string(), focus);

        let waterings: u64 = self
            .conn
            .query_row(
                "SELECT COALESCE(total_waterings, 0) FROM zen_tree LIMIT 1",
                [],
                |row| row.get::<_, i64>(0),
            )
            .unwrap_or(0) as u64;
        map.insert("tree_waterings".to_string(), waterings);

        let rituals: u64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM ritual_history", [], |row| {
                row.get::<_, i64>(0)
            })
            .unwrap_or(0) as u64;
        map.insert("rituals_completed".to_string(), rituals);

        let reflections: u64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM reflections", [], |row| {
                row.get::<_, i64>(0)
            })
            .unwrap_or(0) as u64;
        map.insert("reflections_written".to_string(), reflections);

        let scrolls: u64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM notes", [], |row| row.get::<_, i64>(0))
            .unwrap_or(0) as u64;
        map.insert("scrolls_created".to_string(), scrolls);

        Ok(map)
    }

    // sin este log estaríamos mandando el total acumulado en cada sync en vez del delta — doble-conteo en el servidor
    pub fn get_last_sent_contributions(
        &self,
        chapter_id: &str,
    ) -> Result<std::collections::HashMap<String, u64>> {
        let mut stmt = self.conn.prepare(
            "SELECT objective_type, last_sent_total FROM chapter_contribution_log WHERE chapter_id = ?1",
        )?;
        let entries = stmt
            .query_map(params![chapter_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)? as u64))
            })?
            .filter_map(Result::ok)
            .collect::<std::collections::HashMap<_, _>>();
        Ok(entries)
    }

    pub fn save_sent_contributions(
        &self,
        chapter_id: &str,
        totals: &std::collections::HashMap<String, u64>,
    ) -> Result<()> {
        for (obj_type, &total) in totals {
            // INSERT OR REPLACE en vez de ON CONFLICT DO UPDATE — este último requiere SQLite ≥ 3.24
            // y en algunas builds de rusqlite falla silenciosamente, lo que causaría que el delta
            // se re-mandara en cada sync e inflara los contadores del capítulo
            self.conn.execute(
                "INSERT OR REPLACE INTO chapter_contribution_log (chapter_id, objective_type, last_sent_total)
                 VALUES (?1, ?2, ?3)",
                params![chapter_id, obj_type, total as i64],
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn accepting_fellowship_keeps_server_history_authoritative() {
        let db = Database::new(Path::new(":memory:")).unwrap();
        let project_id = Uuid::new_v4();
        let invitation = EncryptedInvitationRecord {
            id: "invite".into(), project_id: "route".into(), project_name: "[encrypted]".into(),
            inviter_identity: "owner".into(), inviter_username: "Owner".into(),
            invitee_identity: "guest".into(), role: "Companion".into(), status: "Pending".into(),
            created_at: Utc::now().to_rfc3339(), routing_id: "route".into(),
            inviter_encryption_key: String::new(), key_nonce: String::new(), key_ciphertext: String::new(),
            project_name_nonce: String::new(), project_name_ciphertext: String::new(),
            project_id_nonce: String::new(), project_id_ciphertext: String::new(),
        };
        db.upsert_encrypted_invitation(&invitation).unwrap();
        db.conn.execute_batch(
            "CREATE TEMP TRIGGER fail_membership BEFORE INSERT ON project_members
             BEGIN SELECT RAISE(ABORT, 'simulated failure'); END;",
        ).unwrap();
        assert!(db.apply_accepted_fellowship(&invitation, project_id, "Initial", &[3; 32], "Guest").is_err());
        assert!(db.get_projects().unwrap().is_empty());
        assert_eq!(db.get_encrypted_invitation("invite").unwrap().unwrap().status, "Pending");
        db.conn.execute_batch("DROP TRIGGER fail_membership").unwrap();
        db.apply_accepted_fellowship(&invitation, project_id, "Initial", &[3; 32], "Guest").unwrap();
        assert_eq!(db.get_member_role(&project_id.to_string(), "guest").unwrap().as_deref(), Some("Companion"));
        assert_eq!(db.get_projects().unwrap()[0].updated_at, DateTime::<Utc>::UNIX_EPOCH);
        db.conn.execute("UPDATE projects SET name = 'Latest' WHERE id = ?1", [project_id.to_string()]).unwrap();
        db.apply_accepted_fellowship(&invitation, project_id, "Initial", &[3; 32], "Guest").unwrap();
        assert_eq!(db.get_projects().unwrap()[0].name, "Latest");
        db.upsert_encrypted_invitation(&invitation).unwrap();
        assert_eq!(db.get_encrypted_invitation("invite").unwrap().unwrap().status, "Accepted");
        let events = db.get_pending_sync_log_batch_after(100, 0).unwrap();
        assert_eq!(events.iter().map(|(_, kind, _, _, _)| kind.as_str()).collect::<Vec<_>>(), ["project_key"]);
    }

    #[test]
    fn shared_scroll_rejects_stale_and_read_only_edits() {
        let db = Database::new(Path::new(":memory:")).unwrap();
        let project_id = Uuid::new_v4();
        let note_id = Uuid::new_v4();
        let now = Utc::now();
        db.insert_project(&Project {
            id: project_id, name: "Team".into(), description: None, created_at: now, updated_at: now,
            archived: false, completed: false, owner_identity: Some("owner".into()),
            owner_username: Some("Owner".into()), is_shared: true,
        }).unwrap();
        db.add_project_member(&project_id.to_string(), "guest", "Guest", "Companion").unwrap();
        db.insert_note(&Note {
            id: note_id, project_id: Some(project_id), title: "Plan".into(), markdown_content: "Original".into(),
            created_at: now, updated_at: now, sharing_permission: "collaborative".into(), codex_id: None,
            owner_identity: Some("owner".into()),
        }).unwrap();
        assert!(db.update_shared_scroll(note_id, "guest", (project_id, "Plan", "Original"),
            (project_id, "Plan", "Latest")).unwrap());
        assert!(!db.update_shared_scroll(note_id, "guest", (project_id, "Plan", "Original"),
            (project_id, "Plan", "Stale draft")).unwrap());
        let mut note = db.get_note_by_id(note_id).unwrap();
        assert_eq!(note.markdown_content, "Latest");
        note.sharing_permission = "read_only".into();
        db.update_note(&note).unwrap();
        assert!(!db.update_shared_scroll(note_id, "guest", (project_id, "Plan", "Latest"),
            (project_id, "Plan", "Overwrite")).unwrap());
        assert_eq!(db.get_note_by_id(note_id).unwrap().markdown_content, "Latest");
    }

    #[test]
    fn bundled_sqlite_contains_the_wal_reset_fix() {
        assert!(rusqlite::version_number() >= 3_051_003, "SQLite {} lacks the WAL-reset fix", rusqlite::version());
    }

    #[test]
    fn schema_upgrade_creates_a_verified_backup_and_preserves_existing_data() {
        let directory =
            std::env::temp_dir().join(format!("questline_v1_upgrade_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&directory).unwrap();
        let database_path = directory.join("questline.db");
        let backup_path = directory.join("questline-pre-v2.0.db");

        // Reproduce the core v1.1.3 schema before opening it with current code.
        // That release used SQLite's default user_version (zero).
        let legacy = Connection::open(&database_path).unwrap();
        legacy
            .execute_batch(
                "CREATE TABLE users (
                    id TEXT PRIMARY KEY, username TEXT NOT NULL, class TEXT NOT NULL,
                    level INTEGER NOT NULL DEFAULT 1, xp INTEGER NOT NULL DEFAULT 0,
                    created_at TEXT NOT NULL);
                 CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 CREATE TABLE projects (
                    id TEXT PRIMARY KEY, name TEXT NOT NULL, description TEXT,
                    created_at TEXT NOT NULL, updated_at TEXT NOT NULL DEFAULT '',
                    archived INTEGER NOT NULL DEFAULT 0, completed INTEGER NOT NULL DEFAULT 0,
                    owner_identity TEXT, owner_username TEXT,
                    is_shared INTEGER NOT NULL DEFAULT 0);
                 CREATE TABLE tasks (
                    id TEXT PRIMARY KEY, project_id TEXT, title TEXT NOT NULL, description TEXT,
                    due_date TEXT, set_date TEXT, completed INTEGER NOT NULL DEFAULT 0,
                    priority TEXT NOT NULL DEFAULT 'Medium', created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL DEFAULT '', owner_identity TEXT,
                    owner_username TEXT, parent_task_id TEXT,
                    xp_awarded INTEGER NOT NULL DEFAULT 0, recurrence TEXT,
                    FOREIGN KEY(project_id) REFERENCES projects(id) ON DELETE SET NULL,
                    FOREIGN KEY(parent_task_id) REFERENCES tasks(id) ON DELETE CASCADE);
                 CREATE TABLE notes (
                    id TEXT PRIMARY KEY, project_id TEXT, title TEXT NOT NULL,
                    markdown_content TEXT NOT NULL, created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    sharing_permission TEXT NOT NULL DEFAULT 'collaborative', codex_id TEXT,
                    FOREIGN KEY(project_id) REFERENCES projects(id) ON DELETE SET NULL);",
            )
            .unwrap();
        legacy
            .execute(
                "INSERT INTO users (id, username, class, level, xp, created_at)
                 VALUES ('legacy-user', 'Aria', 'Systems Architect', 17, 4242, ?1)",
                params![Utc::now().to_rfc3339()],
            )
            .unwrap();
        legacy
            .execute(
                "INSERT INTO projects
                 (id, name, description, created_at, updated_at, archived, completed, is_shared)
                 VALUES ('legacy-project', 'Old Campaign', 'Keep me', ?1, ?1, 0, 0, 0)",
                params![Utc::now().to_rfc3339()],
            )
            .unwrap();
        legacy
            .execute(
                "INSERT INTO tasks
                 (id, project_id, title, description, completed, priority, created_at, updated_at,
                  xp_awarded)
                 VALUES ('legacy-task', 'legacy-project', 'Old Quest', 'Still here', 0, 'High',
                         ?1, ?1, 0)",
                params![Utc::now().to_rfc3339()],
            )
            .unwrap();
        legacy
            .execute(
                "INSERT INTO notes
                 (id, project_id, title, markdown_content, created_at, updated_at)
                 VALUES ('legacy-note', 'legacy-project', 'Old Scroll', 'Preserved text', ?1, ?1)",
                params![Utc::now().to_rfc3339()],
            )
            .unwrap();
        legacy
            .execute("INSERT INTO settings VALUES ('theme', 'Legacy Theme')", [])
            .unwrap();
        legacy.execute("PRAGMA user_version = 0", []).unwrap();
        drop(legacy);

        let upgraded = Database::new(&database_path).unwrap();
        assert!(backup_path.exists());
        assert!(sqlite_integrity_ok(&backup_path).unwrap());
        assert_eq!(
            upgraded
                .conn
                .query_row(
                    "SELECT username FROM users WHERE id='legacy-user'",
                    [],
                    |row| row.get::<_, String>(0),
                )
                .unwrap(),
            "Aria"
        );
        assert_eq!(
            upgraded.get_setting("theme").unwrap().as_deref(),
            Some("Legacy Theme")
        );
        assert_eq!(
            upgraded
                .conn
                .query_row(
                    "SELECT COUNT(*) FROM tasks WHERE id='legacy-task'",
                    [],
                    |row| row.get::<_, i64>(0),
                )
                .unwrap(),
            1
        );
        assert_eq!(
            upgraded
                .conn
                .query_row(
                    "SELECT markdown_content FROM notes WHERE id='legacy-note'",
                    [],
                    |row| row.get::<_, String>(0),
                )
                .unwrap(),
            "Preserved text"
        );
        assert_eq!(
            upgraded
                .conn
                .query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))
                .unwrap(),
            Database::SCHEMA_VERSION
        );

        // The snapshot contains the original rows as well, and a second launch
        // leaves that safety copy untouched.
        let backup =
            Connection::open_with_flags(&backup_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                .unwrap();
        let backup_xp: i64 = backup
            .query_row("SELECT xp FROM users WHERE id='legacy-user'", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(backup_xp, 4242);
        drop(backup);
        drop(upgraded);
        Database::new(&database_path).unwrap();
        assert!(sqlite_integrity_ok(&backup_path).unwrap());

        let _ = std::fs::remove_dir_all(directory);
    }

    #[test]
    fn ritual_streak_stays_visible_until_todays_completion() {
        let db_file = Path::new("test_questline_active_ritual_streak.db");
        let _ = std::fs::remove_file(db_file);
        let db = Database::new(db_file).unwrap();
        let now = Utc::now();
        let ritual = Ritual {
            id: "active-streak".to_string(),
            name: "Workout".to_string(),
            description: None,
            frequency: "Daily".to_string(),
            reward_xp: 40,
            daily_target: 1,
            created_at: now,
            updated_at: now,
        };
        db.insert_ritual(&ritual).unwrap();

        let today = Local::now().date_naive();
        let yesterday = today.pred_opt().unwrap();
        let two_days_ago = yesterday.pred_opt().unwrap();
        for date in [two_days_ago, yesterday] {
            db.conn
                .execute(
                    "INSERT INTO ritual_history
                        (ritual_id, completed_date, completion_count)
                     VALUES (?1, ?2, 1)",
                    params![ritual.id, date.to_string()],
                )
                .unwrap();
        }

        assert_eq!(db.get_ritual_streak(&ritual.id).unwrap(), 2);
        assert_eq!(
            db.get_all_ritual_streaks()
                .unwrap()
                .get(&ritual.id)
                .copied(),
            Some(2)
        );

        db.complete_ritual(&ritual.id, today, Local::now()).unwrap();
        assert_eq!(db.get_ritual_streak(&ritual.id).unwrap(), 3);

        drop(db);
        let _ = std::fs::remove_file(db_file);
    }

    #[test]
    fn legacy_relationship_repair_recovers_steps_and_projectless_scrolls() {
        let db_file = Path::new("test_questline_legacy_relationship_repair.db");
        let _ = std::fs::remove_file(db_file);
        let db = Database::new(db_file).unwrap();
        let now = Utc::now().to_rfc3339();
        let project_id = Uuid::new_v4().to_string();
        let inferred_parent_id = Uuid::new_v4().to_string();
        let inferred_step_id = Uuid::new_v4().to_string();
        let known_parent_id = Uuid::new_v4().to_string();
        let mismatched_step_id = Uuid::new_v4().to_string();
        let codex_id = Uuid::new_v4().to_string();
        let codex_note_id = Uuid::new_v4().to_string();
        let loose_note_id = Uuid::new_v4().to_string();

        db.conn
            .execute(
                "INSERT INTO projects
                    (id, name, created_at, updated_at, archived, completed, is_shared)
                 VALUES (?1, 'Original Campaign', ?2, ?2, 0, 0, 0)",
                params![project_id, now],
            )
            .unwrap();
        let insert_task = |id: &str, task_project: Option<&str>, parent: Option<&str>| {
            db.conn
                .execute(
                    "INSERT INTO tasks
                        (id, project_id, title, completed, priority, created_at, updated_at,
                         parent_task_id, xp_awarded)
                     VALUES (?1, ?2, ?1, 0, 'Medium', ?3, ?3, ?4, 0)",
                    params![id, task_project, now, parent],
                )
                .unwrap();
        };
        insert_task(&inferred_parent_id, None, None);
        insert_task(
            &inferred_step_id,
            Some(&project_id),
            Some(&inferred_parent_id),
        );
        insert_task(&known_parent_id, Some(&project_id), None);
        insert_task(&mismatched_step_id, None, Some(&known_parent_id));

        db.conn
            .execute(
                "INSERT INTO codices
                    (id, project_id, name, created_at, updated_at, collapsed)
                 VALUES (?1, ?2, 'Recovered Codex', ?3, ?3, 0)",
                params![codex_id, project_id, now],
            )
            .unwrap();
        db.conn
            .execute(
                "INSERT INTO notes
                    (id, project_id, title, markdown_content, created_at, updated_at,
                     sharing_permission, codex_id)
                 VALUES (?1, NULL, 'Codex Scroll', 'preserved', ?2, ?2, 'collaborative', ?3)",
                params![codex_note_id, now, codex_id],
            )
            .unwrap();
        db.conn
            .execute(
                "INSERT INTO notes
                    (id, project_id, title, markdown_content, created_at, updated_at,
                     sharing_permission)
                 VALUES (?1, NULL, 'Loose Scroll', 'also preserved', ?2, ?2, 'collaborative')",
                params![loose_note_id, now],
            )
            .unwrap();

        let repaired = repair_legacy_sync_relationships(&db.conn).unwrap();
        assert_eq!(
            repaired,
            LegacyRelationshipRepair {
                repaired_parents: 1,
                repaired_steps: 1,
                recovered_scrolls: 2,
                created_recovery_project: true,
            }
        );

        for task_id in [
            inferred_parent_id.as_str(),
            inferred_step_id.as_str(),
            known_parent_id.as_str(),
            mismatched_step_id.as_str(),
        ] {
            let saved_project: Option<String> = db
                .conn
                .query_row(
                    "SELECT project_id FROM tasks WHERE id = ?1",
                    params![task_id],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(saved_project.as_deref(), Some(project_id.as_str()));
        }
        let codex_note_project: String = db
            .conn
            .query_row(
                "SELECT project_id FROM notes WHERE id = ?1",
                params![codex_note_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(codex_note_project, project_id);
        let loose_note_project: String = db
            .conn
            .query_row(
                "SELECT project_id FROM notes WHERE id = ?1",
                params![loose_note_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_ne!(loose_note_project, project_id);
        assert_eq!(
            db.conn
                .query_row(
                    "SELECT name FROM projects WHERE id = ?1",
                    params![loose_note_project],
                    |row| row.get::<_, String>(0),
                )
                .unwrap(),
            "Recovered Scrolls"
        );

        let pending_repairs: i64 = db
            .conn
            .query_row(
                "SELECT COUNT(*) FROM sync_log WHERE synced = 0",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(pending_repairs, 5);
        assert_eq!(
            repair_legacy_sync_relationships(&db.conn).unwrap(),
            LegacyRelationshipRepair::default(),
            "repair must be idempotent"
        );

        drop(db);
        let _ = std::fs::remove_file(db_file);
    }

    #[test]
    fn hydration_counts_12_glasses_in_one_day() {
        let db_file = Path::new("test_questline_db_hydration_12.db");
        let _ = std::fs::remove_file(db_file);
        let db = Database::new(db_file).unwrap();

        let today = Local::now().date_naive();
        let local_noon = Local
            .with_ymd_and_hms(today.year(), today.month(), today.day(), 12, 0, 0)
            .unwrap();
        for i in 0..12 {
            db.hydration_drink_at(
                (local_noon + chrono::Duration::minutes(i * 31)).with_timezone(&Utc),
            )
            .unwrap();
        }

        assert_eq!(db.hydration_max_glasses_day().unwrap(), 12);
        assert_eq!(db.hydration_total_glasses().unwrap(), 12);

        let _ = std::fs::remove_file(db_file);
    }

    #[test]
    fn hydration_drink_records_last_drink_time() {
        let db_file = Path::new("test_questline_db_hydration_last_drink.db");
        let _ = std::fs::remove_file(db_file);
        let db = Database::new(db_file).unwrap();
        let now = Utc::now();

        db.hydration_drink_at(now).unwrap();

        let last_drink_at = db.hydration_last_drink_at().unwrap().unwrap();
        assert_eq!(last_drink_at.timestamp(), now.timestamp());

        let _ = std::fs::remove_file(db_file);
    }

    #[test]
    fn backup_includes_committed_wal_and_does_not_overwrite_source() {
        let path = std::env::temp_dir().join(format!("questline-wal-{}.db", Uuid::new_v4()));
        let backup = path.with_extension("backup.db");
        let db = Database::new(&path).unwrap();
        db.conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)").unwrap();
        db.set_setting("latest-committed", "included").unwrap();
        db.backup_to(&backup).unwrap();
        let copy = Connection::open(&backup).unwrap();
        assert_eq!(copy.query_row("SELECT value FROM settings WHERE key='latest-committed'", [], |r| r.get::<_, String>(0)).unwrap(), "included");
        assert!(db.backup_to(&path).is_err());
        drop(copy); drop(db);
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_file(backup);
    }

    #[test]
    fn profile_operations_are_exclusive_and_lock_releases_on_drop() {
        let path = std::env::temp_dir().join(format!("questline-lock-{}.db", Uuid::new_v4()));
        let db = Database::new(&path).unwrap();
        let other = Database::new(&path).unwrap();
        let lock = db.lock_sync().unwrap();
        assert!(other.lock_sync().is_err());
        drop(lock);
        assert!(other.lock_sync().is_ok());
        drop(other); drop(db);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(path.with_extension("sync.lock"));
    }

    #[test]
    fn json_restore_resets_v2_cursors_and_preserves_destination_device() {
        let source = Database::new(Path::new(":memory:")).unwrap();
        source.set_setting("device_id", "source").unwrap();
        source.set_setting("last_pull_seq_v2", "9999").unwrap();
        source.set_setting("last_remote_head_seq", "10000").unwrap();
        let destination = Database::new(Path::new(":memory:")).unwrap();
        destination.set_setting("device_id", "destination").unwrap();
        destination.import_from_json(&source.export_to_json().unwrap()).unwrap();
        assert_eq!(destination.get_setting("device_id").unwrap().as_deref(), Some("destination"));
        assert!(destination.get_setting("last_pull_seq_v2").unwrap().is_none());
        assert!(destination.get_setting("last_remote_head_seq").unwrap().is_none());
    }

    #[test]
    fn failed_json_import_rolls_back_all_changes() {
        let db_file = Path::new("test_questline_db_import_rollback.db");
        let _ = std::fs::remove_file(db_file);
        let db = Database::new(db_file).unwrap();
        db.set_setting("import_rollback_test", "preserved").unwrap();

        let result = db.import_from_json(r#"{"settings":[42]}"#);

        assert!(result.is_err());
        assert_eq!(
            db.get_setting("import_rollback_test").unwrap().as_deref(),
            Some("preserved")
        );
        let foreign_keys_enabled: i64 = db
            .conn
            .query_row("PRAGMA foreign_keys", [], |row| row.get(0))
            .unwrap();
        assert_eq!(foreign_keys_enabled, 1);

        drop(db);
        let _ = std::fs::remove_file(db_file);
    }

    #[test]
    fn pending_sync_compaction_keeps_only_latest_entity_state() {
        let db_file = Path::new("test_questline_db_sync_compaction.db");
        let _ = std::fs::remove_file(db_file);
        let db = Database::new(db_file).unwrap();

        db.log_change("task", "task-a", "create").unwrap();
        db.log_change("task", "task-a", "update").unwrap();
        db.log_change("task", "task-a", "delete").unwrap();
        db.log_change("task", "task-b", "create").unwrap();

        assert_eq!(db.compact_pending_sync_logs().unwrap(), 2);
        let pending = db.get_pending_sync_logs().unwrap();
        assert_eq!(pending.len(), 2);
        assert!(
            pending
                .iter()
                .any(|row| row.2 == "task-a" && row.3 == "delete")
        );
        assert!(
            pending
                .iter()
                .any(|row| row.2 == "task-b" && row.3 == "create")
        );

        drop(db);
        let _ = std::fs::remove_file(db_file);
    }

    #[test]
    fn task_insert_rolls_back_when_sync_outbox_is_unavailable() {
        let db_file = Path::new("test_questline_atomic_task_outbox.db");
        let _ = std::fs::remove_file(db_file);
        let db = Database::new(db_file).unwrap();
        db.conn.execute("DROP TABLE sync_log", []).unwrap();

        let now = Utc::now();
        let task = Task {
            id: Uuid::new_v4(),
            project_id: None,
            title: "Must be atomic".to_string(),
            description: None,
            due_date: None,
            set_date: None,
            completed: false,
            priority: TaskPriority::Medium,
            created_at: now,
            updated_at: now,
            owner_identity: None,
            owner_username: None,
            parent_task_id: None,
            xp_awarded: false,
            recurrence: None,
        };

        assert!(db.insert_task(&task).is_err());
        let count: i64 = db
            .conn
            .query_row(
                "SELECT count(*) FROM tasks WHERE id = ?1",
                params![task.id.to_string()],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 0, "task survived without its sync outbox event");

        drop(db);
        let _ = std::fs::remove_file(db_file);
    }

    #[test]
    fn recurring_task_tree_inserts_parent_steps_and_outbox_together() {
        let db_file = Path::new("test_questline_recurring_task_tree.db");
        let _ = std::fs::remove_file(db_file);
        let db = Database::new(db_file).unwrap();
        let now = Utc::now();
        let parent = Task {
            id: Uuid::new_v4(),
            project_id: None,
            title: "Weekly review".to_string(),
            description: None,
            due_date: None,
            set_date: Some(now),
            completed: false,
            priority: TaskPriority::Medium,
            created_at: now,
            updated_at: now,
            owner_identity: None,
            owner_username: None,
            parent_task_id: None,
            xp_awarded: false,
            recurrence: Some(RecurrenceType::Weekly),
        };
        let step = Task {
            id: Uuid::new_v4(),
            title: "Clear inbox".to_string(),
            parent_task_id: Some(parent.id),
            recurrence: None,
            ..parent.clone()
        };

        db.insert_task_tree(&parent, &[step.clone()]).unwrap();

        let saved = db.get_tasks().unwrap();
        assert_eq!(saved.len(), 2);
        let saved_parent = saved.iter().find(|task| task.id == parent.id).unwrap();
        assert_eq!(saved_parent.due_date, Some(now));
        assert_eq!(saved_parent.set_date, None);
        assert!(saved.iter().any(|task| task.id == step.id));
        let pending = db.get_pending_sync_logs().unwrap();
        assert!(pending.iter().any(|row| row.2 == parent.id.to_string()));
        assert!(pending.iter().any(|row| row.2 == step.id.to_string()));

        drop(db);
        let _ = std::fs::remove_file(db_file);
    }

    #[test]
    fn note_updates_always_advance_conflict_timestamp() {
        let db_file = Path::new("test_questline_note_update_timestamp.db");
        let _ = std::fs::remove_file(db_file);
        let db = Database::new(db_file).unwrap();
        let old_time = Utc::now() - chrono::Duration::days(1);
        let mut note = Note {
            id: Uuid::new_v4(),
            project_id: None,
            title: "Permissions".to_string(),
            markdown_content: String::new(),
            created_at: old_time,
            updated_at: old_time,
            sharing_permission: "collaborative".to_string(),
            codex_id: None,
            owner_identity: None,
        };
        db.insert_note(&note).unwrap();
        note.sharing_permission = "read_only".to_string();
        db.update_note(&note).unwrap();

        let saved = db.get_note_by_id(note.id).unwrap();
        assert_eq!(saved.sharing_permission, "read_only");
        assert!(saved.updated_at > old_time);

        drop(db);
        let _ = std::fs::remove_file(db_file);
    }

    #[test]
    fn moving_a_scroll_across_campaigns_preserves_content_and_syncs_destination() {
        let db_file = Path::new("test_questline_cross_campaign_scroll_move.db");
        let _ = std::fs::remove_file(db_file);
        let db = Database::new(db_file).unwrap();
        let now = Utc::now();
        let source_project_id = Uuid::new_v4();
        let destination_project_id = Uuid::new_v4();
        for (id, name) in [
            (source_project_id, "Source"),
            (destination_project_id, "Destination"),
        ] {
            db.insert_project(&Project {
                id,
                name: name.to_string(),
                description: None,
                created_at: now,
                updated_at: now,
                archived: false,
                completed: false,
                owner_identity: None,
                owner_username: None,
                is_shared: false,
            })
            .unwrap();
        }
        let destination_codex_id = Uuid::new_v4();
        db.insert_codex(&Codex {
            id: destination_codex_id,
            project_id: destination_project_id,
            name: "Destination Codex".to_string(),
            created_at: now,
            updated_at: now,
            parent_codex_id: None,
            collapsed: false,
        })
        .unwrap();
        let note_id = Uuid::new_v4();
        db.insert_note(&Note {
            id: note_id,
            project_id: Some(source_project_id),
            title: "Movable Scroll".to_string(),
            markdown_content: "Content must survive the journey.".to_string(),
            created_at: now,
            updated_at: now,
            sharing_permission: "collaborative".to_string(),
            codex_id: None,
            owner_identity: None,
        })
        .unwrap();
        db.conn
            .execute("UPDATE sync_log SET synced = 1", [])
            .unwrap();

        db.move_note(note_id, destination_project_id, Some(destination_codex_id))
            .unwrap();

        let moved = db.get_note_by_id(note_id).unwrap();
        assert_eq!(moved.project_id, Some(destination_project_id));
        assert_eq!(moved.codex_id, Some(destination_codex_id));
        assert_eq!(moved.markdown_content, "Content must survive the journey.");
        let pending = db.get_pending_sync_logs().unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].1, "note");
        assert_eq!(pending[0].2, note_id.to_string());
        assert_eq!(pending[0].3, "update");

        let wrong_project = db.move_note(note_id, source_project_id, Some(destination_codex_id));
        assert!(wrong_project.is_err());
        let unchanged = db.get_note_by_id(note_id).unwrap();
        assert_eq!(unchanged.project_id, Some(destination_project_id));
        assert_eq!(unchanged.codex_id, Some(destination_codex_id));

        drop(db);
        let _ = std::fs::remove_file(db_file);
    }

    #[test]
    fn encrypted_fellowship_member_cannot_be_removed_without_key_rotation() {
        let db_file = Path::new("test_questline_encrypted_member_removal.db");
        let _ = std::fs::remove_file(db_file);
        let db = Database::new(db_file).unwrap();
        let project_id = Uuid::new_v4();
        let now = Utc::now();
        db.insert_project(&Project {
            id: project_id,
            name: "Encrypted Fellowship".to_string(),
            description: None,
            created_at: now,
            updated_at: now,
            archived: false,
            completed: false,
            owner_identity: Some("owner".to_string()),
            owner_username: Some("Owner".to_string()),
            is_shared: true,
        })
        .unwrap();
        db.add_project_member(
            &project_id.to_string(),
            "companion",
            "Companion",
            "Companion",
        )
        .unwrap();
        db.save_project_encryption_key(
            &project_id.to_string(),
            &Uuid::new_v4().to_string(),
            &[7u8; 32],
        )
        .unwrap();

        let error = db
            .remove_project_member(&project_id.to_string(), "companion")
            .unwrap_err();
        assert!(error.to_string().contains("project-key rotation"));
        assert!(
            db.get_project_members(&project_id.to_string())
                .unwrap()
                .iter()
                .any(|member| member.0 == "companion")
        );

        drop(db);
        let _ = std::fs::remove_file(db_file);
    }

    #[test]
    fn revoked_fellowship_route_becomes_a_private_project_copy() {
        let db_file = Path::new("test_questline_revoked_project_route.db");
        let _ = std::fs::remove_file(db_file);
        let db = Database::new(db_file).unwrap();
        let project_id = Uuid::new_v4();
        let route = Uuid::new_v4().to_string();
        let replacement = Uuid::new_v4().to_string();
        let now = Utc::now();
        db.insert_project(&Project {
            id: project_id,
            name: "Former Fellowship".to_string(),
            description: None,
            created_at: now,
            updated_at: now,
            archived: false,
            completed: false,
            owner_identity: Some("other-owner".to_string()),
            owner_username: Some("Other Owner".to_string()),
            is_shared: true,
        })
        .unwrap();
        db.add_project_member(
            &project_id.to_string(),
            "removed-user",
            "Removed User",
            "Companion",
        )
        .unwrap();
        db.save_project_encryption_key(&project_id.to_string(), &route, &[9u8; 32])
            .unwrap();

        assert_eq!(
            db.apply_project_route_revocation(&route, &replacement)
                .unwrap(),
            Some(project_id.to_string())
        );
        assert!(db.is_project_route_revoked(&route).unwrap());
        assert!(
            db.get_project_encryption_key(&project_id.to_string())
                .unwrap()
                .is_none()
        );
        assert!(
            db.get_project_encryption_key_by_routing_id(&route)
                .unwrap()
                .is_some()
        );
        assert!(
            !db.get_projects()
                .unwrap()
                .into_iter()
                .find(|project| project.id == project_id)
                .unwrap()
                .is_shared
        );
        assert!(
            db.get_project_members(&project_id.to_string())
                .unwrap()
                .is_empty()
        );

        drop(db);
        let _ = std::fs::remove_file(db_file);
    }

    #[test]
    fn staged_fellowship_key_becomes_active_after_project_restore() {
        let db_file = Path::new("test_questline_staged_project_key.db");
        let _ = std::fs::remove_file(db_file);
        let db = Database::new(db_file).unwrap();
        let project_id = Uuid::new_v4();
        let route = Uuid::new_v4().to_string();
        let key = [31u8; 32];

        db.save_project_encryption_key_from_sync(&project_id.to_string(), &route, &key)
            .unwrap();
        assert!(
            db.get_project_encryption_key(&project_id.to_string())
                .unwrap()
                .is_none()
        );
        assert!(
            db.get_project_encryption_key_by_routing_id(&route)
                .unwrap()
                .is_some()
        );

        let now = Utc::now();
        db.insert_project(&Project {
            id: project_id,
            name: "Restored Fellowship".to_string(),
            description: None,
            created_at: now,
            updated_at: now,
            archived: false,
            completed: false,
            owner_identity: Some("owner".to_string()),
            owner_username: Some("Owner".to_string()),
            is_shared: true,
        })
        .unwrap();
        assert!(
            db.activate_staged_project_encryption_key(&project_id.to_string())
                .unwrap()
        );
        assert_eq!(
            db.get_project_encryption_key(&project_id.to_string())
                .unwrap(),
            Some((route, key))
        );

        drop(db);
        let _ = std::fs::remove_file(db_file);
    }

    #[test]
    fn task_comments_preserve_stable_mention_identities() {
        let db_file = Path::new("test_questline_task_comments.db");
        let _ = std::fs::remove_file(db_file);
        let db = Database::new(db_file).unwrap();
        let project_id = Uuid::new_v4().to_string();
        let task_id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        db.conn.execute(
            "INSERT INTO projects (id, name, created_at, updated_at) VALUES (?1, 'Council Test', ?2, ?2)",
            params![project_id, now],
        ).unwrap();
        db.conn.execute(
            "INSERT INTO tasks (id, project_id, title, completed, priority, created_at, updated_at) VALUES (?1, ?2, 'Discuss launch', 0, 'Medium', ?3, ?3)",
            params![task_id, project_id, now],
        ).unwrap();
        let mentioned = vec!["companion-key-123".to_string()];
        let comment_id = db
            .add_task_comment(
                &task_id,
                &project_id,
                "author-key",
                "Aria",
                "@Ren review this",
                &mentioned,
            )
            .unwrap();
        let comments = db.get_task_comments(&task_id).unwrap();
        assert_eq!(comments.len(), 1);
        assert_eq!(comments[0].mentioned_identities, mentioned);
        assert_eq!(comments[0].content, "@Ren review this");
        assert!(
            db.edit_task_comment(&comment_id, "other-key", "tampered", &[])
                .is_err()
        );
        db.edit_task_comment(&comment_id, "author-key", "@Ren revised this", &mentioned)
            .unwrap();
        let revised = db.get_task_comments(&task_id).unwrap();
        assert_eq!(revised[0].content, "@Ren revised this");
        assert!(revised[0].edited_at.is_some());
        assert!(db.withdraw_task_comment(&comment_id, "other-key").is_err());
        db.withdraw_task_comment(&comment_id, "author-key").unwrap();
        let withdrawn = db.get_task_comments(&task_id).unwrap();
        assert!(withdrawn[0].deleted_at.is_some());
        assert!(withdrawn[0].content.is_empty());
        drop(db);
        let _ = std::fs::remove_file(db_file);
    }

    #[test]
    fn deterministic_notice_state_is_deduplicated_and_syncable() {
        let db_file = Path::new("test_questline_notification_state.db");
        let _ = std::fs::remove_file(db_file);
        let db = Database::new(db_file).unwrap();
        let notice_id = "fellowship:task_assignment:event-42";
        db.create_notification_once(
            notice_id,
            "task_assignment",
            "Quest entrusted",
            "Take the bridge.",
            Some("task-42"),
        )
        .unwrap();
        db.create_notification_once(
            notice_id,
            "task_assignment",
            "Duplicate",
            "Duplicate",
            Some("task-42"),
        )
        .unwrap();
        assert_eq!(db.get_notifications().unwrap().len(), 1);

        db.mark_notification_read(notice_id).unwrap();
        let notices = db.get_notifications().unwrap();
        assert!(notices[0].5);
        let state: (i32, String) = db
            .conn
            .query_row(
                "SELECT read, updated_at FROM notification_states WHERE notification_id = ?1",
                params![notice_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(state.0, 1);
        assert!(!state.1.is_empty());
        let queued: i32 = db.conn.query_row(
            "SELECT COUNT(*) FROM sync_log WHERE entity_type = 'notification_state' AND entity_id = ?1 AND synced = 0",
            params![notice_id],
            |row| row.get(0),
        ).unwrap();
        assert_eq!(queued, 1);

        db.mark_notification_unread(notice_id).unwrap();
        assert!(!db.get_notifications().unwrap()[0].5);
        drop(db);
        let _ = std::fs::remove_file(db_file);
    }

    #[test]
    fn task_dependencies_reject_cycles_and_track_unresolved_blockers() {
        let db_file = Path::new("test_questline_task_dependencies.db");
        let _ = std::fs::remove_file(db_file);
        let db = Database::new(db_file).unwrap();
        let project_id = Uuid::new_v4().to_string();
        let task_a = Uuid::new_v4().to_string();
        let task_b = Uuid::new_v4().to_string();
        let task_c = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        db.conn.execute(
            "INSERT INTO projects (id, name, created_at, updated_at) VALUES (?1, 'Dependency Test', ?2, ?2)",
            params![project_id, now],
        ).unwrap();
        for (id, title) in [(&task_a, "A"), (&task_b, "B"), (&task_c, "C")] {
            db.conn.execute(
                "INSERT INTO tasks (id, project_id, title, completed, priority, created_at, updated_at)
                 VALUES (?1, ?2, ?3, 0, 'Medium', ?4, ?4)",
                params![id, project_id, title, now],
            ).unwrap();
        }

        db.add_task_dependency(&task_a, &task_b, &project_id, "owner", "Owner")
            .unwrap();
        db.add_task_dependency(&task_b, &task_c, &project_id, "owner", "Owner")
            .unwrap();
        assert!(db.has_unresolved_task_dependencies(&task_a).unwrap());
        assert_eq!(
            db.get_quest_status(&task_a, false).unwrap(),
            crate::models::QuestStatus::Blocked
        );
        assert_eq!(
            db.get_unresolved_task_dependency_titles(&task_a).unwrap(),
            vec!["B".to_string()]
        );
        assert_eq!(
            db.get_tasks_blocked_by(&task_b).unwrap(),
            vec![task_a.clone()]
        );
        assert!(
            db.add_task_dependency(&task_c, &task_a, &project_id, "owner", "Owner")
                .is_err()
        );
        assert!(
            db.add_task_dependency(&task_a, &task_a, &project_id, "owner", "Owner")
                .is_err()
        );

        db.conn
            .execute(
                "UPDATE tasks SET completed = 1 WHERE id = ?1",
                params![task_b],
            )
            .unwrap();
        assert!(!db.has_unresolved_task_dependencies(&task_a).unwrap());
        assert_eq!(
            db.get_quest_status(&task_a, false).unwrap(),
            crate::models::QuestStatus::Backlog
        );
        assert!(
            db.get_unresolved_task_dependency_titles(&task_a)
                .unwrap()
                .is_empty()
        );
        db.remove_task_dependency(&task_a, &task_b).unwrap();
        assert!(db.get_task_dependencies(&task_a).unwrap().is_empty());

        let queued: i32 = db.conn.query_row(
            "SELECT COUNT(*) FROM sync_log WHERE entity_type = 'task_dependency' AND synced = 0",
            [],
            |row| row.get(0),
        ).unwrap();
        assert_eq!(queued, 3);
        drop(db);
        let _ = std::fs::remove_file(db_file);
    }

    #[test]
    fn invalid_campaign_template_leaves_no_partial_campaign() {
        let db_file = Path::new("test_questline_campaign_template_atomicity.db");
        let _ = std::fs::remove_file(db_file);
        let db = Database::new(db_file).unwrap();
        let project_id = Uuid::new_v4();
        let parent_id = Uuid::new_v4();
        let now = Utc::now();
        let project = Project {
            id: project_id,
            name: "Atomic Blueprint".to_string(),
            description: None,
            created_at: now,
            updated_at: now,
            archived: false,
            completed: false,
            owner_identity: None,
            owner_username: None,
            is_shared: false,
        };
        let make_task = |id, title: &str, parent_task_id, task_project_id| Task {
            id,
            project_id: task_project_id,
            title: title.to_string(),
            description: None,
            due_date: None,
            set_date: None,
            completed: false,
            priority: TaskPriority::Medium,
            created_at: now,
            updated_at: now,
            owner_identity: None,
            owner_username: None,
            parent_task_id,
            xp_awarded: false,
            recurrence: None,
        };
        let parent = make_task(parent_id, "Parent", None, Some(project_id));
        let invalid_step = make_task(
            Uuid::new_v4(),
            "Wrong Campaign",
            Some(parent_id),
            Some(Uuid::new_v4()),
        );

        assert!(
            db.insert_campaign_template(&project, &[(parent, vec![invalid_step])])
                .is_err()
        );
        assert!(db.get_projects().unwrap().is_empty());
        assert!(db.get_tasks().unwrap().is_empty());

        drop(db);
        let _ = std::fs::remove_file(db_file);
    }

    #[test]
    fn calendar_import_is_idempotent_and_queues_one_task_event() {
        let db_file = Path::new("test_questline_calendar_import.db");
        let _ = std::fs::remove_file(db_file);
        let db = Database::new(db_file).unwrap();
        let project_id = Uuid::new_v4();
        let now = Utc::now();
        db.insert_project(&Project {
            id: project_id,
            name: "Calendar Destination".to_string(),
            description: None,
            created_at: now,
            updated_at: now,
            archived: false,
            completed: false,
            owner_identity: None,
            owner_username: None,
            is_shared: false,
        })
        .unwrap();
        let events = vec![crate::calendar_import::CalendarEvent {
            uid: "stable-event@example.test".to_string(),
            summary: "Planning session".to_string(),
            description: Some("Prepare the next iteration".to_string()),
            due_at: now,
        }];
        let tasks =
            crate::calendar_import::materialize_events(project_id, &events, "owner-key", "Owner");

        assert_eq!(
            db.insert_calendar_tasks_if_missing(project_id, &tasks)
                .unwrap(),
            1
        );
        assert_eq!(
            db.insert_calendar_tasks_if_missing(project_id, &tasks)
                .unwrap(),
            0
        );
        assert_eq!(db.get_tasks_for_project(project_id).unwrap().len(), 1);
        let queued: i64 = db
            .conn
            .query_row(
                "SELECT COUNT(*) FROM sync_log WHERE entity_type = 'task' AND entity_id = ?1",
                params![tasks[0].id.to_string()],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(queued, 1);

        let mut local = db.get_task_by_id(tasks[0].id).unwrap();
        local.priority = TaskPriority::High;
        local.completed = true;
        db.update_task(&local).unwrap();
        let updated_events = vec![crate::calendar_import::CalendarEvent {
            uid: "stable-event@example.test".to_string(),
            summary: "Rescheduled planning session".to_string(),
            description: Some("New calendar description".to_string()),
            due_at: now + chrono::Duration::hours(2),
        }];
        let updated_tasks = crate::calendar_import::materialize_events(
            project_id,
            &updated_events,
            "owner-key",
            "Owner",
        );
        let reconciled = db
            .reconcile_calendar_tasks(project_id, &updated_tasks, &[])
            .unwrap();
        assert_eq!(reconciled.updated, 1);
        let updated = db.get_task_by_id(tasks[0].id).unwrap();
        assert_eq!(updated.title, "Rescheduled planning session");
        assert_eq!(updated.priority, TaskPriority::High);
        assert!(updated.completed);

        let cancelled = db
            .reconcile_calendar_tasks(project_id, &[], &[tasks[0].id])
            .unwrap();
        assert_eq!(cancelled.cancelled, 1);
        let cancelled_task = db.get_task_by_id(tasks[0].id).unwrap();
        assert!(cancelled_task.title.starts_with("[Cancelled] "));
        assert!(cancelled_task.completed);
        assert!(
            cancelled_task
                .description
                .as_deref()
                .unwrap_or_default()
                .contains("Cancelled in the source calendar")
        );

        assert!(
            db.reconcile_calendar_tasks(project_id, &[], &[tasks[0].id, tasks[0].id])
                .is_err()
        );
        db.conn
            .execute(
                "UPDATE tasks SET due_date = 'not-a-date' WHERE id = ?1",
                params![tasks[0].id.to_string()],
            )
            .unwrap();
        assert!(
            db.reconcile_calendar_tasks(project_id, &updated_tasks, &[])
                .is_err()
        );

        drop(db);
        let _ = std::fs::remove_file(db_file);
    }

    #[test]
    fn quest_visibility_horizon_round_trips_and_defaults_to_fifteen_days() {
        let db_file = Path::new("test_questline_quest_visibility_horizon.db");
        let _ = std::fs::remove_file(db_file);
        let db = Database::new(db_file).unwrap();

        // Sin nada guardado, cae al mismo horizonte que antes vivía hardcodeado.
        assert_eq!(
            db.get_quest_visibility_horizon_days(),
            Some(DEFAULT_QUEST_VISIBILITY_HORIZON_DAYS)
        );

        db.set_quest_visibility_horizon_days(Some(30)).unwrap();
        assert_eq!(db.get_quest_visibility_horizon_days(), Some(30));

        // "All" se guarda con el centinela -1, no confundirlo con un horizonte real.
        db.set_quest_visibility_horizon_days(None).unwrap();
        assert_eq!(db.get_quest_visibility_horizon_days(), None);

        db.set_quest_visibility_horizon_days(Some(0)).unwrap();
        assert_eq!(
            db.get_quest_visibility_horizon_days(),
            Some(0),
            "Today (0 days) must not be confused with unset/default"
        );

        drop(db);
        let _ = std::fs::remove_file(db_file);
    }

    #[test]
    fn quest_visibility_horizon_key_is_recognized_as_synced() {
        assert!(is_synced_setting_key(QUEST_VISIBILITY_HORIZON_KEY));
        assert!(is_synced_setting_key(STREAK_ACTIVE_FROM_KEY));
        assert!(!is_synced_setting_key("theme"));
        assert!(is_synced_setting_key("sound_effects_volume"));
        assert!(!is_synced_setting_key("device_id"));
        assert!(!is_synced_setting_key("local_music_folder"));
    }

    #[test]
    fn queue_quest_visibility_horizon_sync_logs_a_pending_change() {
        let db_file = Path::new("test_questline_quest_visibility_horizon_sync.db");
        let _ = std::fs::remove_file(db_file);
        let db = Database::new(db_file).unwrap();

        db.set_quest_visibility_horizon_days(Some(7)).unwrap();
        db.queue_quest_visibility_horizon_sync().unwrap();

        let pending: i64 = db
            .conn
            .query_row(
                "SELECT COUNT(*) FROM sync_log
                 WHERE synced = 0 AND entity_type = 'setting' AND entity_id = ?1",
                params![QUEST_VISIBILITY_HORIZON_KEY],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(pending, 1, "changing the horizon must queue exactly one pending sync row");

        drop(db);
        let _ = std::fs::remove_file(db_file);
    }
}
