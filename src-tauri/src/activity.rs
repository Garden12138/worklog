use crate::db::now_string;
use crate::error::{AppError, AppResult};
use crate::llm;
use crate::models::{
    ActivityEvidence, ActivitySource, ActivitySourceCandidate, DailyCaptureRun,
    DailyCaptureSettings, DailyCaptureSettingsRow, DailyWorkSummary, WorkLog,
};
use crate::secrets::SecretStore;
use chrono::{DateTime, Duration, NaiveDate, NaiveTime, TimeZone, Timelike, Utc};
use chrono_tz::{Asia::Shanghai, Tz};
use serde_json::{json, Value};
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{Connection, Row, SqliteConnection, SqlitePool};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use tokio::sync::Mutex;

const MAX_SUMMARY_BYTES: usize = 4 * 1024;
const MAX_LLM_INPUT_BYTES: usize = 64 * 1024;
const WORK_LOG_COLUMNS: &str = "id, work_date, start_date, end_date, project, task, progress, result, blockers, hours, priority, notes, origin, auto_capture_date, manually_edited, git_commit_count, agent_session_count, pending_evidence_count, created_at, updated_at";

#[derive(Debug, Clone)]
struct CollectedEvidence {
    source_id: i64,
    source_type: String,
    source_key: String,
    project: String,
    summary: String,
    occurred_at: DateTime<Utc>,
    metadata: Value,
}

pub fn validate_source_type(source_type: &str) -> AppResult<()> {
    if matches!(source_type, "git" | "codex" | "cursor" | "antigravity") {
        Ok(())
    } else {
        Err(AppError::validation(
            "source_type",
            "source_type must be git, codex, cursor, or antigravity",
        ))
    }
}

pub fn canonicalize_source_path(path: &str) -> AppResult<String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err(AppError::validation(
            "path",
            "A source directory is required",
        ));
    }
    let canonical = fs::canonicalize(trimmed)
        .map_err(|_| AppError::validation("path", "The selected directory does not exist"))?;
    if !canonical.is_dir() {
        return Err(AppError::validation(
            "path",
            "The selected path must be a directory",
        ));
    }
    Ok(canonical.to_string_lossy().to_string())
}

fn is_git_repo(path: &Path) -> bool {
    let git_dir = path.join(".git");
    git_dir.is_dir() || git_dir.is_file()
}

pub fn discover_git_repos(root: &Path) -> Vec<PathBuf> {
    let mut repos = Vec::new();
    if !root.is_dir() {
        return repos;
    }

    // 1. Check direct children for Git repositories
    if let Ok(entries) = fs::read_dir(root) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() && is_git_repo(&path) {
                repos.push(path);
            }
        }
    }

    // 2. If direct child git repos were found, root is a workspace containing child repos
    if !repos.is_empty() {
        if is_git_repo(root) {
            let has_commits = Command::new("git")
                .args(["-C"])
                .arg(root)
                .args(["rev-parse", "--verify", "HEAD"])
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false);
            if has_commits {
                repos.push(root.to_path_buf());
            }
        }
        repos.sort();
        return repos;
    }

    // 3. If root itself is a git repo, return it directly
    if is_git_repo(root) {
        return vec![root.to_path_buf()];
    }

    // 4. If no direct child git repos were found, check 1 more level (e.g. packages/repo)
    if let Ok(entries) = fs::read_dir(root) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir()
                && !path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .starts_with('.')
            {
                if let Ok(sub_entries) = fs::read_dir(&path) {
                    for sub_entry in sub_entries.flatten() {
                        let sub_path = sub_entry.path();
                        if sub_path.is_dir() && is_git_repo(&sub_path) {
                            repos.push(sub_path);
                        }
                    }
                }
            }
        }
    }

    if !repos.is_empty() {
        repos.sort();
        return repos;
    }

    // 5. Fallback: if root is a subdirectory inside a git repo
    let output = Command::new("git")
        .args(["-C"])
        .arg(root)
        .args(["rev-parse", "--show-toplevel"])
        .output();
    if let Ok(output) = output {
        if output.status.success() {
            let top_level = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !top_level.is_empty() {
                repos.push(PathBuf::from(top_level));
            }
        }
    }

    repos.sort();
    repos
}

pub async fn validate_source(source_type: &str, path: &str) -> AppResult<()> {
    validate_source_type(source_type)?;
    let path = PathBuf::from(path);
    match source_type {
        "git" => {
            let repos = discover_git_repos(&path);
            if repos.is_empty() {
                return Err(AppError::validation(
                    "path",
                    "The selected directory is not a Git repository or workspace containing Git repositories",
                ));
            }
        }
        "codex" => {
            if codex_state_dbs(&path).is_empty()
                && codex_history_dbs(&path).is_empty()
                && codex_session_roots(&path).is_empty()
            {
                return Err(AppError::validation(
                    "path",
                    "A Codex directory must contain state_*.sqlite, thread_history_*.sqlite, or a sessions directory",
                ));
            }
        }
        "cursor" => {
            if cursor_workspace_roots(&path).is_empty()
                && cursor_global_dbs(&path).is_empty()
                && cursor_molten_dbs(&path).is_empty()
                && cursor_agent_host_dirs(&path).is_empty()
            {
                return Err(AppError::validation(
                    "path",
                    "A Cursor directory must contain workspaceStorage, globalStorage, or molten data",
                ));
            }
        }
        "antigravity" => {
            if antigravity_summary_dbs(&path).is_empty()
                && antigravity_brain_dirs(&path).is_empty()
            {
                return Err(AppError::validation(
                    "path",
                    "An Antigravity directory must contain conversation_summaries.db or a brain directory",
                ));
            }
        }
        _ => unreachable!(),
    }
    Ok(())
}

pub async fn normalize_source_path(source_type: &str, path: &str) -> AppResult<String> {
    validate_source_type(source_type)?;
    let canonical = canonicalize_source_path(path)?;
    if source_type != "git" {
        validate_source(source_type, &canonical).await?;
        return Ok(canonical);
    }
    let candidate = PathBuf::from(&canonical);
    let repos = discover_git_repos(&candidate);
    if repos.is_empty() {
        return Err(AppError::validation(
            "path",
            "The selected directory is not a Git repository or workspace containing Git repositories",
        ));
    }
    // If it's a multi-repo workspace containing child git repositories, preserve canonical workspace root!
    if repos
        .iter()
        .any(|r| r.starts_with(&candidate) && r != &candidate)
    {
        return Ok(canonical);
    }
    // Single git repository: resolve top-level root
    let output = tokio::task::spawn_blocking(move || {
        Command::new("git")
            .args(["-C"])
            .arg(&candidate)
            .args(["rev-parse", "--show-toplevel"])
            .output()
    })
    .await
    .map_err(|error| AppError::new("git_error", error.to_string()))??;
    if !output.status.success() {
        return Err(AppError::validation(
            "path",
            "The selected directory is not a readable Git repository",
        ));
    }
    let root = String::from_utf8_lossy(&output.stdout).trim().to_string();
    canonicalize_source_path(&root)
}

pub fn default_source_candidates(home: &Path) -> Vec<ActivitySourceCandidate> {
    let mut candidates = Vec::new();
    let codex = home.join(".codex");
    if !codex_state_dbs(&codex).is_empty()
        || !codex_history_dbs(&codex).is_empty()
        || !codex_session_roots(&codex).is_empty()
    {
        candidates.push(ActivitySourceCandidate {
            source_type: "codex".into(),
            path: codex.to_string_lossy().to_string(),
            display_name: "Codex".into(),
        });
    }

    let antigravity = home.join(".gemini/antigravity");
    if !antigravity_summary_dbs(&antigravity).is_empty()
        || !antigravity_brain_dirs(&antigravity).is_empty()
    {
        candidates.push(ActivitySourceCandidate {
            source_type: "antigravity".into(),
            path: antigravity.to_string_lossy().to_string(),
            display_name: "Antigravity".into(),
        });
    }

    let cursor_paths = if cfg!(target_os = "macos") {
        vec![home.join("Library/Application Support/Cursor/User")]
    } else if cfg!(target_os = "windows") {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .map(|path| vec![path.join("Cursor/User")])
            .unwrap_or_default()
    } else {
        vec![home.join(".config/Cursor/User")]
    };
    for cursor in cursor_paths {
        if !cursor_workspace_roots(&cursor).is_empty() || !cursor_global_dbs(&cursor).is_empty() {
            candidates.push(ActivitySourceCandidate {
                source_type: "cursor".into(),
                path: cursor.to_string_lossy().to_string(),
                display_name: "Cursor".into(),
            });
        }
    }
    candidates
}

pub async fn load_settings(pool: &SqlitePool) -> AppResult<DailyCaptureSettings> {
    let row = sqlx::query_as::<_, DailyCaptureSettingsRow>(
        "SELECT enabled, run_time, timezone, lookback_days, last_success_at, created_at, updated_at FROM daily_capture_settings WHERE id=1",
    )
    .fetch_one(pool)
    .await?;
    let next_run_at = if row.enabled {
        Some(next_run(&row.run_time, Utc::now().with_timezone(&Shanghai))?.to_rfc3339())
    } else {
        None
    };
    Ok(DailyCaptureSettings {
        enabled: row.enabled,
        run_time: row.run_time,
        timezone: row.timezone,
        lookback_days: row.lookback_days,
        last_success_at: row.last_success_at,
        next_run_at,
        created_at: row.created_at,
        updated_at: row.updated_at,
    })
}

pub async fn list_runs(pool: &SqlitePool, limit: i64) -> AppResult<Vec<DailyCaptureRun>> {
    Ok(sqlx::query_as::<_, DailyCaptureRun>(
        "SELECT id, capture_date, status, work_log_id, used_llm, source_count, failed_source_count, git_commit_count, agent_session_count, pending_evidence_count, message, started_at, completed_at, created_at, updated_at FROM daily_capture_runs ORDER BY capture_date DESC LIMIT ?",
    )
    .bind(limit.clamp(1, 60))
    .fetch_all(pool)
    .await?)
}

pub async fn list_evidence(pool: &SqlitePool, date: NaiveDate) -> AppResult<Vec<ActivityEvidence>> {
    Ok(sqlx::query_as::<_, ActivityEvidence>(
        "SELECT id, activity_date, source_id, source_type, source_key, project, summary, occurred_at, metadata_json, created_at, updated_at FROM activity_evidence WHERE activity_date=? ORDER BY occurred_at, id",
    )
    .bind(date.to_string())
    .fetch_all(pool)
    .await?)
}

pub async fn run_capture(
    pool: &SqlitePool,
    secrets: &SecretStore,
    capture_lock: &Arc<Mutex<()>>,
    date: NaiveDate,
    force_overwrite: bool,
) -> AppResult<DailyCaptureRun> {
    let _guard = capture_lock.lock().await;
    let started_at = now_string();
    upsert_pending_run(pool, date, &started_at).await?;

    let sources = sqlx::query_as::<_, ActivitySource>(
        "SELECT id, source_type, path, display_name, enabled, discovered, last_scanned_at, last_error, created_at, updated_at FROM activity_sources WHERE enabled=1 ORDER BY id",
    )
    .fetch_all(pool)
    .await?;
    let mut workspaces = Vec::new();
    for source in sources.iter().filter(|s| s.source_type == "git") {
        let p = PathBuf::from(&source.path);
        workspaces.push((p.clone(), source.display_name.clone()));
        for child in discover_git_repos(&p) {
            if child != p {
                workspaces.push((child, source.display_name.clone()));
            }
        }
    }
    let source_count = sources.len() as i64;

    let mut source_errors = Vec::new();
    for source in &sources {
        match collect_source(source.clone(), date, workspaces.clone()).await {
            Ok(items) => {
                let source_keys = items
                    .iter()
                    .map(|item| item.source_key.clone())
                    .collect::<HashSet<_>>();
                for item in &items {
                    upsert_evidence(pool, date, item).await?;
                }
                prune_source_evidence(pool, source.id, date, &source_keys).await?;
                update_source_scan(pool, source.id, None).await?;
            }
            Err(error) => {
                let message = error.message.chars().take(500).collect::<String>();
                source_errors.push(format!("{}: {message}", source.display_name));
                update_source_scan(pool, source.id, Some(&message)).await?;
            }
        }
    }
    let failed_source_count = source_errors.len() as i64;

    let evidence = list_evidence(pool, date).await?;
    let git_commit_count = evidence
        .iter()
        .filter(|item| item.source_type == "git")
        .count() as i64;
    let agent_session_count = evidence.len() as i64 - git_commit_count;
    if evidence.is_empty() {
        let status = if source_errors.is_empty() {
            "skipped"
        } else {
            "failed"
        };
        let message = if source_errors.is_empty() {
            Some("当天没有发现已完成事项".to_string())
        } else {
            Some(source_errors.join("；"))
        };
        finish_run(
            pool,
            date,
            status,
            None,
            false,
            source_count,
            failed_source_count,
            0,
            0,
            0,
            message.as_deref(),
        )
        .await?;
        return load_run(pool, date).await;
    }

    let existing = load_auto_work_log(pool, date).await?;
    if let Some(current) = existing.as_ref().filter(|item| item.manually_edited) {
        if !force_overwrite {
            let pending = sqlx::query_scalar::<_, i64>(
                "SELECT COUNT(*) FROM activity_evidence WHERE activity_date=? AND julianday(updated_at) > julianday(?)",
            )
            .bind(date.to_string())
            .bind(&current.updated_at)
            .fetch_one(pool)
            .await?;
            sqlx::query(
                "UPDATE work_logs SET pending_evidence_count=?, updated_at=updated_at WHERE id=?",
            )
            .bind(pending)
            .bind(current.id)
            .execute(pool)
            .await?;
            let mut messages = source_errors;
            if pending > 0 {
                messages.push(format!("自动记录已手工编辑，另有 {pending} 条新来源待合并"));
            }
            let message = (!messages.is_empty()).then(|| messages.join("；"));
            finish_run(
                pool,
                date,
                if messages.is_empty() {
                    "success"
                } else {
                    "partial"
                },
                Some(current.id),
                false,
                source_count,
                failed_source_count,
                git_commit_count,
                agent_session_count,
                pending,
                message.as_deref(),
            )
            .await?;
            mark_capture_success(pool).await?;
            return load_run(pool, date).await;
        }
    }

    let evidence_text = evidence_prompt(&evidence);
    let config = llm::config_for_feature(pool, secrets, "daily_capture").await?;
    let (summary, used_llm, fallback_error) =
        match llm::summarize_daily_activity(config.as_ref(), &date.to_string(), &evidence_text)
            .await
        {
            Ok(summary) => (summary, true, None),
            Err(error) => (
                fallback_summary(date, &evidence),
                false,
                Some(format!(
                    "AI 汇总不可用，已生成规则化记录：{}",
                    error.message
                )),
            ),
        };
    let notes = format!(
        "自动采集：Git {} 条，Agent {} 条。{}",
        git_commit_count,
        agent_session_count,
        if used_llm {
            "已使用当前 LLM 汇总。"
        } else {
            "待 AI 优化。"
        }
    );
    let work_log_id = write_auto_work_log(
        pool,
        date,
        existing.as_ref().map(|item| item.id),
        &summary,
        &notes,
        git_commit_count,
        agent_session_count,
    )
    .await?;

    let mut messages = source_errors;
    if let Some(message) = fallback_error {
        messages.push(message);
    }
    let status = if messages.is_empty() {
        "success"
    } else {
        "partial"
    };
    let message = (!messages.is_empty()).then(|| messages.join("；"));
    finish_run(
        pool,
        date,
        status,
        Some(work_log_id),
        used_llm,
        source_count,
        failed_source_count,
        git_commit_count,
        agent_session_count,
        0,
        message.as_deref(),
    )
    .await?;
    mark_capture_success(pool).await?;
    load_run(pool, date).await
}

pub async fn run_due(pool: &SqlitePool, secrets: &SecretStore, capture_lock: &Arc<Mutex<()>>) {
    let Ok(settings) = load_settings(pool).await else {
        return;
    };
    if !settings.enabled {
        return;
    }
    let Ok(run_time) = parse_time(&settings.run_time) else {
        return;
    };
    let now = Utc::now().with_timezone(&Shanghai);
    if now.time().hour() != run_time.hour() || now.time().minute() != run_time.minute() {
        return;
    }
    let scheduled_at = local_datetime(now.date_naive(), run_time)
        .map(|value| value.with_timezone(&Utc).to_rfc3339())
        .unwrap_or_default();
    let yesterday = now.date_naive() - Duration::days(1);
    for date in [yesterday, now.date_naive()] {
        if !run_completed_since(pool, date, &scheduled_at).await {
            let _ = run_capture(pool, secrets, capture_lock, date, false).await;
        }
    }
}

pub async fn run_catchups(pool: &SqlitePool, secrets: &SecretStore, capture_lock: &Arc<Mutex<()>>) {
    let Ok(settings) = load_settings(pool).await else {
        return;
    };
    if !settings.enabled {
        return;
    }
    let Ok(run_time) = parse_time(&settings.run_time) else {
        return;
    };
    let now = Utc::now().with_timezone(&Shanghai);
    for date in catchup_dates(now, run_time, settings.lookback_days) {
        let scheduled = local_datetime(date, run_time)
            .map(|value| value.with_timezone(&Utc).to_rfc3339())
            .unwrap_or_default();
        if !run_completed_since(pool, date, &scheduled).await {
            let _ = run_capture(pool, secrets, capture_lock, date, false).await;
        }
    }
}

fn catchup_dates(now: DateTime<Tz>, run_time: NaiveTime, lookback_days: i64) -> Vec<NaiveDate> {
    let latest_due = if now.time() >= run_time {
        now.date_naive()
    } else {
        now.date_naive() - Duration::days(1)
    };
    (0..lookback_days.clamp(1, 30))
        .rev()
        .map(|offset| latest_due - Duration::days(offset))
        .collect()
}

async fn collect_source(
    source: ActivitySource,
    date: NaiveDate,
    workspaces: Vec<(PathBuf, String)>,
) -> AppResult<Vec<CollectedEvidence>> {
    match source.source_type.as_str() {
        "git" => tokio::task::spawn_blocking(move || collect_git(&source, date))
            .await
            .map_err(|error| AppError::new("git_error", error.to_string()))?,
        "codex" => collect_codex(&source, date, &workspaces).await,
        "cursor" => collect_cursor(&source, date, &workspaces).await,
        "antigravity" => collect_antigravity(&source, date, &workspaces).await,
        _ => Err(AppError::new("source_error", "Unsupported activity source")),
    }
}

fn collect_git(source: &ActivitySource, date: NaiveDate) -> AppResult<Vec<CollectedEvidence>> {
    let source_path = Path::new(&source.path);
    let repos = discover_git_repos(source_path);
    if repos.is_empty() {
        return Err(AppError::new(
            "git_error",
            "The configured Git repository or workspace directory was not found or contains no Git repositories",
        ));
    }

    let global_email = git_config(source_path, "user.email").unwrap_or_default();
    let global_name = git_config(source_path, "user.name").unwrap_or_default();

    let has_any_identity = !global_email.is_empty()
        || !global_name.is_empty()
        || repos.iter().any(|r| {
            !git_config(r, "user.email").unwrap_or_default().is_empty()
                || !git_config(r, "user.name").unwrap_or_default().is_empty()
        });
    if !has_any_identity {
        return Err(AppError::new(
            "git_identity_missing",
            "Git user.email or user.name is required to identify your commits",
        ));
    }

    let (start, end) = day_bounds(date)?;
    let format = "%x1e%H%x1f%cI%x1f%an%x1f%ae%x1f%s%x1f%b%x1d";
    let is_workspace = repos.len() > 1 || repos.first() != Some(&source_path.to_path_buf());

    let mut result = Vec::new();
    let mut seen_commits = HashSet::new();

    for repo in &repos {
        let repo_email = git_config(repo, "user.email").unwrap_or_default();
        let repo_name = git_config(repo, "user.name").unwrap_or_default();

        let effective_email = if !repo_email.is_empty() {
            repo_email
        } else {
            global_email.clone()
        };
        let effective_name = if !repo_name.is_empty() {
            repo_name
        } else {
            global_name.clone()
        };

        if effective_email.is_empty() && effective_name.is_empty() {
            continue;
        }

        let output = Command::new("git")
            .args(["-C"])
            .arg(repo)
            .args([
                "-c",
                "core.quotepath=false",
                "log",
                "--all",
                "--no-merges",
                &format!("--since={}", start.to_rfc3339()),
                &format!("--until={}", end.to_rfc3339()),
                &format!("--format={format}"),
                "--numstat",
            ])
            .output()?;
        if !output.status.success() {
            continue;
        }

        let text = String::from_utf8_lossy(&output.stdout);
        let repo_sub_name = repo.file_name().and_then(|n| n.to_str()).unwrap_or("");

        for record in text
            .split('\x1e')
            .filter(|record| !record.trim().is_empty())
        {
            let Some((header, file_text)) = record.split_once('\x1d') else {
                continue;
            };
            let fields = header.splitn(6, '\x1f').collect::<Vec<_>>();
            if fields.len() != 6 {
                continue;
            }
            let commit_sha = fields[0].trim();
            let author_name = fields[2].trim();
            let author_email = fields[3].trim();

            let author_matches = if !effective_email.is_empty() {
                author_email.eq_ignore_ascii_case(&effective_email)
                    || (!global_email.is_empty()
                        && author_email.eq_ignore_ascii_case(&global_email))
            } else {
                author_name == effective_name
                    || (!global_name.is_empty() && author_name == global_name)
            };
            if !author_matches {
                continue;
            }

            let source_key = format!("git:{}:{}", repo.display(), commit_sha);
            if !seen_commits.insert(source_key.clone()) {
                continue;
            }

            let occurred_at = match DateTime::parse_from_rfc3339(fields[1].trim()) {
                Ok(dt) => dt.with_timezone(&Utc),
                Err(_) => continue,
            };
            if occurred_at < start || occurred_at >= end {
                continue;
            }

            let stats = file_text
                .lines()
                .filter_map(parse_numstat)
                .collect::<Vec<_>>();
            let file_count = stats.len();
            let additions = stats.iter().map(|(added, _, _)| added).sum::<i64>();
            let deletions = stats.iter().map(|(_, deleted, _)| deleted).sum::<i64>();
            let files = stats
                .iter()
                .map(|(_, _, file)| file.as_str())
                .take(20)
                .collect::<Vec<_>>();
            let body = fields[5].trim();
            let commit_subject = fields[4].trim();

            let mut summary = if is_workspace && !repo_sub_name.is_empty() {
                format!("[{repo_sub_name}] {commit_subject}")
            } else {
                commit_subject.to_string()
            };

            let clean_body = clean_commit_body(body);
            if !clean_body.is_empty() {
                summary.push_str(" — ");
                summary.push_str(&clean_body);
            }
            if file_count > 0 {
                summary.push_str(&format!(
                    "（涉及 {file_count} 个文件，+{additions}/-{deletions} 行：{}）",
                    files.join("、")
                ));
            }
            result.push(CollectedEvidence {
                source_id: source.id,
                source_type: "git".into(),
                source_key,
                project: source.display_name.clone(),
                summary: truncate_utf8_bytes(&summary, MAX_SUMMARY_BYTES),
                occurred_at,
                metadata: json!({
                    "repo": repo_sub_name,
                    "commit": commit_sha,
                    "files_changed": file_count,
                    "lines_added": additions,
                    "lines_removed": deletions,
                    "files": files
                }),
            });
        }
    }
    Ok(result)
}

fn parse_numstat(line: &str) -> Option<(i64, i64, String)> {
    let mut fields = line.trim().splitn(3, '\t');
    let added = fields.next()?;
    let deleted = fields.next()?;
    let file = fields.next()?.trim();
    if file.is_empty() {
        return None;
    }
    Some((
        added.parse().unwrap_or(0),
        deleted.parse().unwrap_or(0),
        file.to_string(),
    ))
}

fn clean_commit_body(body: &str) -> String {
    let mut lines = Vec::new();
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("co-authored-by:")
            || lower.starts_with("signed-off-by:")
            || lower.starts_with("change-id:")
            || lower.starts_with("reviewed-by:")
        {
            continue;
        }
        lines.push(trimmed);
    }
    lines.join("；")
}

fn git_config(path: &Path, key: &str) -> AppResult<String> {
    let output = Command::new("git")
        .args(["-C"])
        .arg(path)
        .args(["config", "--get", key])
        .output()?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        Ok(String::new())
    }
}

#[derive(Debug, Clone)]
struct CodexThreadMeta {
    name: Option<String>,
    cwd: Option<PathBuf>,
}

fn sqlite_numbered_dbs(path: &Path, prefix: &str) -> Vec<PathBuf> {
    let mut dirs = vec![path.to_path_buf()];
    if path.file_name().and_then(|v| v.to_str()) == Some("sessions") {
        if let Some(parent) = path.parent() {
            dirs.push(parent.to_path_buf());
        }
    }
    let mut found: Vec<(i64, PathBuf)> = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    for dir in dirs {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let candidate = entry.path();
            if !candidate.is_file() {
                continue;
            }
            let Some(file_name) = candidate.file_name().and_then(|v| v.to_str()) else {
                continue;
            };
            let Some(rest) = file_name.strip_prefix(prefix) else {
                continue;
            };
            let Some(ver_str) = rest.strip_suffix(".sqlite") else {
                continue;
            };
            let Ok(ver) = ver_str.parse::<i64>() else {
                continue;
            };
            if seen.insert(candidate.clone()) {
                found.push((ver, candidate));
            }
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    found.into_iter().map(|(_, p)| p).collect()
}

fn codex_state_dbs(path: &Path) -> Vec<PathBuf> {
    sqlite_numbered_dbs(path, "state_")
}

fn codex_history_dbs(path: &Path) -> Vec<PathBuf> {
    sqlite_numbered_dbs(path, "thread_history_")
}

fn codex_session_roots(path: &Path) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let child = path.join("sessions");
    if child.is_dir() && !roots.contains(&child) {
        roots.push(child);
    }
    if path.file_name().and_then(|v| v.to_str()) == Some("sessions")
        && path.is_dir()
        && !roots.contains(&path.to_path_buf())
    {
        roots.push(path.to_path_buf());
    }
    roots
}

fn is_codex_subagent_source_value(val: &Value) -> bool {
    val.as_object()
        .map(|obj| obj.contains_key("subagent"))
        .unwrap_or(false)
}

fn is_codex_subagent_source_str(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
        return is_codex_subagent_source_value(&val);
    }
    trimmed.starts_with("{\"subagent\"")
}

fn extract_codex_agent_message_text(raw: &str) -> Option<String> {
    let val = serde_json::from_str::<Value>(raw).ok()?;
    if let Some(text) = val.get("text").and_then(Value::as_str) {
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    val.get("content")
        .and_then(response_text)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn format_titled_summary(title: Option<&str>, body: &str) -> String {
    let body_trimmed = body.trim();
    let Some(title) = title.map(str::trim).filter(|s| !s.is_empty()) else {
        return body_trimmed.to_string();
    };
    let first_line = body_trimmed.lines().next().unwrap_or("").trim();
    if first_line == title || body_trimmed.starts_with(title) {
        body_trimmed.to_string()
    } else {
        format!("{title}：{body_trimmed}")
    }
}

async fn sqlite_table_exists(conn: &mut SqliteConnection, table: &str) -> bool {
    sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?",
    )
    .bind(table)
    .fetch_one(conn)
    .await
    .unwrap_or(0)
        > 0
}

async fn sqlite_table_columns(conn: &mut SqliteConnection, table: &str) -> HashSet<String> {
    let sql = format!("PRAGMA table_info({table})");
    sqlx::query(&sql)
        .fetch_all(conn)
        .await
        .unwrap_or_default()
        .into_iter()
        .filter_map(|row| row.try_get::<String, _>("name").ok())
        .collect()
}

async fn load_codex_threads(
    state_dbs: &[PathBuf],
) -> (BTreeMap<String, CodexThreadMeta>, HashSet<String>) {
    let mut thread_map: BTreeMap<String, CodexThreadMeta> = BTreeMap::new();
    let mut subagent_ids: HashSet<String> = HashSet::new();

    for db_path in state_dbs {
        let options = SqliteConnectOptions::new()
            .filename(db_path)
            .read_only(true)
            .busy_timeout(std::time::Duration::from_secs(5));
        let mut conn = match SqliteConnection::connect_with(&options).await {
            Ok(c) => c,
            Err(_) => continue,
        };
        if !sqlite_table_exists(&mut conn, "threads").await {
            continue;
        }
        let cols = sqlite_table_columns(&mut conn, "threads").await;
        if !cols.contains("id") {
            continue;
        }
        let sel = |name: &str| {
            if cols.contains(name) {
                name.to_string()
            } else {
                format!("NULL AS {name}")
            }
        };
        let sql = format!(
            "SELECT id, {}, {}, {}, {}, {}, {} FROM threads",
            sel("source"),
            sel("cwd"),
            sel("name"),
            sel("model"),
            sel("agent_role"),
            sel("attached_thread_parent_id"),
        );
        let rows = sqlx::query(&sql).fetch_all(&mut conn).await.unwrap_or_default();
        for row in rows {
            let Ok(id) = row.try_get::<String, _>("id") else {
                continue;
            };
            let id = id.trim().to_string();
            if id.is_empty() {
                continue;
            }
            let source_str: String = row.try_get("source").ok().unwrap_or_default();
            let model: Option<String> = row.try_get("model").ok();
            let agent_role: Option<String> = row.try_get("agent_role").ok();
            let parent_id: Option<String> = row.try_get("attached_thread_parent_id").ok();

            let is_subagent = is_codex_subagent_source_str(&source_str)
                || parent_id.as_deref().is_some_and(|s| !s.trim().is_empty())
                || agent_role.as_deref().is_some_and(|s| !s.trim().is_empty())
                || model.as_deref() == Some("codex-auto-review");

            if is_subagent {
                subagent_ids.insert(id.clone());
                thread_map.remove(&id);
                continue;
            }
            if subagent_ids.contains(&id) || thread_map.contains_key(&id) {
                continue;
            }
            let name = row
                .try_get::<Option<String>, _>("name")
                .ok()
                .flatten()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let cwd = row
                .try_get::<Option<String>, _>("cwd")
                .ok()
                .flatten()
                .and_then(parse_file_uri_or_path_owned);
            thread_map.insert(id, CodexThreadMeta { name, cwd });
        }
    }
    (thread_map, subagent_ids)
}

fn parse_file_uri_or_path_owned(raw: String) -> Option<PathBuf> {
    parse_file_uri_or_path(&raw)
}

fn codex_record_turn_trigger(value: &Value) -> Option<&str> {
    value
        .get("payload")
        .and_then(|p| p.get("turn_attribution"))
        .and_then(|ta| ta.get("turn_trigger"))
        .and_then(Value::as_str)
}

fn is_codex_auto_review_model(value: &Value) -> bool {
    let payload = value.get("payload").unwrap_or(&Value::Null);
    let model = payload
        .get("thread_settings")
        .and_then(|s| s.get("model"))
        .and_then(Value::as_str)
        .or_else(|| {
            payload
                .get("collaboration_mode")
                .and_then(|m| m.get("model"))
                .and_then(Value::as_str)
        })
        .or_else(|| payload.get("model").and_then(Value::as_str));
    matches!(model, Some("codex-auto-review"))
}

fn is_codex_interactive_event(value: &Value) -> bool {
    let record_type = value
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let payload = value.get("payload").unwrap_or(&Value::Null);
    if record_type == "response_item"
        && payload.get("type").and_then(Value::as_str) == Some("message")
    {
        return matches!(
            payload.get("role").and_then(Value::as_str),
            Some("user" | "assistant")
        );
    }
    record_type == "event_msg"
        && payload.get("type").and_then(Value::as_str) == Some("task_complete")
}

async fn collect_codex(
    source: &ActivitySource,
    date: NaiveDate,
    workspaces: &[(PathBuf, String)],
) -> AppResult<Vec<CollectedEvidence>> {
    let path = Path::new(&source.path);
    let state_dbs = codex_state_dbs(path);
    let history_dbs = codex_history_dbs(path);
    let session_roots = codex_session_roots(path);
    collect_codex_with_options(
        source,
        date,
        workspaces,
        &state_dbs,
        &history_dbs,
        &session_roots,
    )
    .await
}

async fn collect_codex_with_options(
    source: &ActivitySource,
    date: NaiveDate,
    workspaces: &[(PathBuf, String)],
    state_dbs: &[PathBuf],
    history_dbs: &[PathBuf],
    session_roots: &[PathBuf],
) -> AppResult<Vec<CollectedEvidence>> {
    let (start, end) = day_bounds(date)?;
    let start_sec = start.timestamp();
    let end_sec = end.timestamp();
    let start_ms = start.timestamp_millis();
    let end_ms = end.timestamp_millis();

    let (thread_map, subagent_thread_ids) = load_codex_threads(state_dbs).await;
    let mut sqlite_covered_threads: HashSet<String> = HashSet::new();
    let mut seen_keys: HashSet<String> = HashSet::new();
    let mut result = Vec::new();

    // Layer 1: SQLite thread_history_*.sqlite
    for db_path in history_dbs {
        let options = SqliteConnectOptions::new()
            .filename(db_path)
            .read_only(true)
            .busy_timeout(std::time::Duration::from_secs(5));
        let mut conn = match SqliteConnection::connect_with(&options).await {
            Ok(c) => c,
            Err(_) => continue,
        };
        if !sqlite_table_exists(&mut conn, "thread_turns").await
            || !sqlite_table_exists(&mut conn, "thread_items").await
        {
            continue;
        }

        let covered: Vec<(String,)> =
            sqlx::query_as("SELECT DISTINCT thread_id FROM thread_turns")
                .fetch_all(&mut conn)
                .await
                .unwrap_or_default();
        for (tid,) in covered {
            if !tid.trim().is_empty() {
                sqlite_covered_threads.insert(tid);
            }
        }

        let turns = sqlx::query(
            "SELECT thread_id, turn_id, completed_at, duration_ms, final_agent_item_id \
             FROM thread_turns \
             WHERE status = 'completed' \
               AND ((completed_at >= ? AND completed_at < ?) OR (completed_at >= ? AND completed_at < ?)) \
             ORDER BY completed_at, rollout_ordinal",
        )
        .bind(start_sec)
        .bind(end_sec)
        .bind(start_ms)
        .bind(end_ms)
        .fetch_all(&mut conn)
        .await
        .unwrap_or_default();

        for row in turns {
            let Ok(thread_id) = row.try_get::<String, _>("thread_id") else {
                continue;
            };
            let Ok(turn_id) = row.try_get::<String, _>("turn_id") else {
                continue;
            };
            if thread_id.trim().is_empty()
                || turn_id.trim().is_empty()
                || subagent_thread_ids.contains(&thread_id)
            {
                continue;
            }
            let completed_raw: Option<i64> = row.try_get("completed_at").ok();
            let Some(occurred_at) = completed_raw.and_then(timestamp_from_millis) else {
                continue;
            };
            if occurred_at < start || occurred_at >= end {
                continue;
            }
            let source_key = format!("codex:{thread_id}:{turn_id}");
            if seen_keys.contains(&source_key) {
                continue;
            }

            let final_agent_item_id: Option<String> = row
                .try_get::<Option<String>, _>("final_agent_item_id")
                .ok()
                .flatten()
                .filter(|s| !s.trim().is_empty());

            let mut answer: Option<String> = None;
            if let Some(item_id) = final_agent_item_id.as_deref() {
                if let Ok(Some(item_json)) = sqlx::query_scalar::<_, String>(
                    "SELECT item_json FROM thread_items \
                     WHERE thread_id=? AND turn_id=? AND item_id=? AND item_type='agentMessage' LIMIT 1",
                )
                .bind(&thread_id)
                .bind(&turn_id)
                .bind(item_id)
                .fetch_optional(&mut conn)
                .await
                {
                    answer = extract_codex_agent_message_text(&item_json);
                }
            }
            if answer.is_none() {
                let fallback_rows: Vec<(String,)> = sqlx::query_as(
                    "SELECT item_json FROM thread_items \
                     WHERE thread_id=? AND turn_id=? AND item_type='agentMessage' \
                     ORDER BY rollout_ordinal DESC",
                )
                .bind(&thread_id)
                .bind(&turn_id)
                .fetch_all(&mut conn)
                .await
                .unwrap_or_default();
                for (item_json,) in fallback_rows {
                    if let Some(text) = extract_codex_agent_message_text(&item_json) {
                        answer = Some(text);
                        break;
                    }
                }
            }
            let Some(answer) = answer else {
                continue;
            };

            let meta = thread_map.get(&thread_id);
            let summary = format_titled_summary(meta.and_then(|m| m.name.as_deref()), &answer);
            let project = project_for_path(
                meta.and_then(|m| m.cwd.as_deref()),
                workspaces,
                &source.display_name,
            );
            let duration_ms: Option<i64> = row.try_get("duration_ms").ok();

            seen_keys.insert(source_key.clone());
            result.push(CollectedEvidence {
                source_id: source.id,
                source_type: "codex".into(),
                source_key,
                project,
                summary: truncate_utf8_bytes(&summary, MAX_SUMMARY_BYTES),
                occurred_at,
                metadata: json!({
                    "session_id": thread_id,
                    "turn_id": turn_id,
                    "duration_ms": duration_ms,
                    "source": "sqlite"
                }),
            });
        }
    }

    // Layer 2: JSONL fallback for threads not covered by SQLite
    let mut files = Vec::new();
    for root in session_roots {
        let _ = collect_files(&root, "jsonl", &mut files);
    }
    for file in files {
        if let Ok(modified) = fs::metadata(&file).and_then(|metadata| metadata.modified()) {
            let modified = DateTime::<Utc>::from(modified);
            if modified < start - Duration::days(1) {
                continue;
            }
        }
        let Ok(fp) = fs::File::open(&file) else {
            continue;
        };
        let reader = BufReader::new(fp);
        let mut session_id = file
            .file_stem()
            .and_then(|value| value.to_str())
            .unwrap_or("session")
            .to_string();
        let mut cwd: Option<PathBuf> = None;
        let mut final_answer: Option<String> = None;
        let mut is_excluded = false;
        let mut file_evidence = Vec::new();
        for line in reader.lines() {
            let Ok(line) = line else { continue };
            let Ok(value) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if is_codex_auto_review_model(&value) {
                is_excluded = true;
                break;
            }
            let record_type = value
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let payload = value.get("payload").unwrap_or(&Value::Null);
            if record_type == "session_meta" {
                if payload
                    .get("source")
                    .is_some_and(is_codex_subagent_source_value)
                {
                    is_excluded = true;
                    break;
                }
                if let Some(val) = payload
                    .get("session_id")
                    .or_else(|| payload.get("id"))
                    .and_then(Value::as_str)
                {
                    session_id = val.to_string();
                }
                if subagent_thread_ids.contains(&session_id)
                    || sqlite_covered_threads.contains(&session_id)
                {
                    is_excluded = true;
                    break;
                }
                cwd = payload
                    .get("cwd")
                    .and_then(Value::as_str)
                    .map(PathBuf::from);
            } else if record_type == "event_msg"
                && payload.get("type").and_then(Value::as_str) == Some("task_started")
            {
                if let Some(trigger) = codex_record_turn_trigger(&value) {
                    if trigger.eq_ignore_ascii_case("guardian_review") {
                        is_excluded = true;
                        break;
                    }
                }
            } else if record_type == "response_item"
                && payload.get("type").and_then(Value::as_str) == Some("message")
                && payload.get("role").and_then(Value::as_str) == Some("assistant")
                && payload.get("phase").and_then(Value::as_str) == Some("final_answer")
            {
                final_answer = response_text(payload.get("content").unwrap_or(&Value::Null));
            } else if record_type == "event_msg"
                && payload.get("type").and_then(Value::as_str) == Some("task_complete")
            {
                let Some(occurred_at) = record_timestamp(&value) else {
                    continue;
                };
                if occurred_at < start || occurred_at >= end {
                    continue;
                }
                let summary = payload
                    .get("last_agent_message")
                    .or_else(|| payload.get("final_response"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .or_else(|| final_answer.take());
                let Some(summary) = summary.filter(|text| !text.trim().is_empty()) else {
                    continue;
                };
                let ordinal = value
                    .get("ordinal")
                    .and_then(Value::as_i64)
                    .map(|value| value.to_string())
                    .unwrap_or_else(|| occurred_at.timestamp_millis().to_string());
                let source_key = format!("codex:{session_id}:{ordinal}");
                file_evidence.push(CollectedEvidence {
                    source_id: source.id,
                    source_type: "codex".into(),
                    source_key,
                    project: project_for_path(cwd.as_deref(), workspaces, &source.display_name),
                    summary: truncate_utf8_bytes(&summary, MAX_SUMMARY_BYTES),
                    occurred_at,
                    metadata: json!({"session_id": session_id, "source": "jsonl"}),
                });
            }
        }
        if !is_excluded
            && !subagent_thread_ids.contains(&session_id)
            && !sqlite_covered_threads.contains(&session_id)
        {
            for item in file_evidence {
                if seen_keys.insert(item.source_key.clone()) {
                    result.push(item);
                }
            }
        }
    }
    Ok(result)
}

#[derive(Debug, Clone)]
struct AntigravitySummaryRow {
    conversation_id: String,
    title: String,
    last_modified_time: Option<DateTime<Utc>>,
    last_user_input_time: Option<DateTime<Utc>>,
    workspace_uris: Vec<String>,
    status: String,
}

fn antigravity_summary_dbs(path: &Path) -> Vec<PathBuf> {
    let mut dbs = Vec::new();
    let mut candidates = vec![
        path.join("conversation_summaries.db"),
        path.join("antigravity/conversation_summaries.db"),
    ];
    if path.file_name().and_then(|v| v.to_str()) == Some("brain") {
        if let Some(parent) = path.parent() {
            candidates.push(parent.join("conversation_summaries.db"));
        }
    }
    for candidate in candidates {
        if candidate.is_file() && !dbs.contains(&candidate) {
            dbs.push(candidate);
        }
    }
    dbs
}

fn antigravity_brain_dirs(path: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut candidates = vec![path.join("brain"), path.join("antigravity/brain")];
    if path.file_name().and_then(|v| v.to_str()) == Some("brain") && path.is_dir() {
        candidates.push(path.to_path_buf());
    }
    if let Some(parent) = path.parent() {
        candidates.push(parent.join("brain"));
    }
    for candidate in candidates {
        if candidate.is_dir() && !dirs.contains(&candidate) {
            dirs.push(candidate);
        }
    }
    dirs
}

fn parse_antigravity_datetime(raw: &str) -> Option<DateTime<Utc>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return Some(dt.with_timezone(&Utc));
    }
    let normalized = trimmed.replacen(' ', "T", 1);
    if let Ok(dt) = DateTime::parse_from_rfc3339(&normalized) {
        return Some(dt.with_timezone(&Utc));
    }
    chrono::NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M:%S%.f")
        .or_else(|_| chrono::NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M:%S"))
        .ok()
        .map(|ndt| ndt.and_utc())
}

fn is_antigravity_polluted_cli(
    source: &str,
    app_data_dir: &str,
    title: &str,
    workspace_uris: &[String],
) -> bool {
    let is_cli = app_data_dir.trim() == "antigravity-cli"
        || source.trim() == "CORTEX_TRAJECTORY_SOURCE_CLI";
    if !is_cli {
        return false;
    }
    if title.trim().is_empty() && workspace_uris.is_empty() {
        return true;
    }
    workspace_uris.iter().any(|uri| {
        let lower = uri.to_ascii_lowercase();
        lower.contains("/.xcli/tasks")
            || lower.contains("\\.xcli\\tasks")
            || lower.contains("/tmp/")
            || lower.contains("/private/tmp/")
            || lower.contains("/var/folders/")
            || lower.contains("appdata/local/temp")
            || lower.contains("appdata\\local\\temp")
    })
}

fn parse_workspace_uris(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    serde_json::from_str::<Value>(trimmed)
        .ok()
        .and_then(|v| v.as_array().cloned())
        .map(|arr| {
            arr.into_iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .filter(|s| !s.trim().is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn find_antigravity_transcript(brain_dirs: &[PathBuf], conversation_id: &str) -> Option<PathBuf> {
    for dir in brain_dirs {
        let candidate = dir
            .join(conversation_id)
            .join(".system_generated")
            .join("logs")
            .join("transcript.jsonl");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

async fn load_antigravity_summaries(summary_dbs: &[PathBuf]) -> Vec<AntigravitySummaryRow> {
    let mut map: BTreeMap<String, AntigravitySummaryRow> = BTreeMap::new();
    for db_path in summary_dbs {
        let options = SqliteConnectOptions::new()
            .filename(db_path)
            .read_only(true)
            .busy_timeout(std::time::Duration::from_secs(5));
        let mut conn = match SqliteConnection::connect_with(&options).await {
            Ok(c) => c,
            Err(_) => continue,
        };
        if !sqlite_table_exists(&mut conn, "conversation_summaries").await {
            continue;
        }
        let cols = sqlite_table_columns(&mut conn, "conversation_summaries").await;
        if !cols.contains("conversation_id") {
            continue;
        }
        let sel = |name: &str| {
            if cols.contains(name) {
                name.to_string()
            } else {
                format!("NULL AS {name}")
            }
        };
        let sql = format!(
            "SELECT conversation_id, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {} FROM conversation_summaries",
            sel("title"),
            sel("step_count"),
            sel("last_modified_time"),
            sel("last_user_input_time"),
            sel("workspace_uris"),
            sel("status"),
            sel("source"),
            sel("parent_conversation_id"),
            sel("nesting_depth"),
            sel("killed"),
            sel("app_data_dir"),
        );
        let rows = sqlx::query(&sql)
            .fetch_all(&mut conn)
            .await
            .unwrap_or_default();
        for row in rows {
            let Ok(cid) = row.try_get::<String, _>("conversation_id") else {
                continue;
            };
            let cid = cid.trim().to_string();
            if cid.is_empty() || map.contains_key(&cid) {
                continue;
            }
            let parent_cid: String = row
                .try_get::<Option<String>, _>("parent_conversation_id")
                .ok()
                .flatten()
                .unwrap_or_default();
            if !parent_cid.trim().is_empty() {
                continue;
            }
            let nesting_depth: i64 = row
                .try_get::<Option<i64>, _>("nesting_depth")
                .ok()
                .flatten()
                .unwrap_or(0);
            if nesting_depth != 0 {
                continue;
            }
            let killed: i64 = row
                .try_get::<i64, _>("killed")
                .or_else(|_| row.try_get::<f64, _>("killed").map(|v| v as i64))
                .or_else(|_| {
                    row.try_get::<String, _>("killed").map(|s| {
                        let t = s.trim();
                        if t == "1" || t.eq_ignore_ascii_case("true") {
                            1
                        } else {
                            0
                        }
                    })
                })
                .unwrap_or(0);
            if killed != 0 {
                continue;
            }
            let step_count: i64 = row
                .try_get::<Option<i64>, _>("step_count")
                .ok()
                .flatten()
                .unwrap_or(0);
            if step_count <= 0 {
                continue;
            }
            let title: String = row
                .try_get::<Option<String>, _>("title")
                .ok()
                .flatten()
                .unwrap_or_default();
            let ws_raw: String = row
                .try_get::<Option<String>, _>("workspace_uris")
                .ok()
                .flatten()
                .unwrap_or_default();
            let workspace_uris = parse_workspace_uris(&ws_raw);
            let source_col: String = row
                .try_get::<Option<String>, _>("source")
                .ok()
                .flatten()
                .unwrap_or_default();
            let app_data_dir: String = row
                .try_get::<Option<String>, _>("app_data_dir")
                .ok()
                .flatten()
                .unwrap_or_default();
            if is_antigravity_polluted_cli(&source_col, &app_data_dir, &title, &workspace_uris) {
                continue;
            }
            let last_modified_time = row
                .try_get::<Option<String>, _>("last_modified_time")
                .ok()
                .flatten()
                .and_then(|s| parse_antigravity_datetime(&s));
            let last_user_input_time = row
                .try_get::<Option<String>, _>("last_user_input_time")
                .ok()
                .flatten()
                .and_then(|s| parse_antigravity_datetime(&s));
            let status: String = row
                .try_get::<Option<String>, _>("status")
                .ok()
                .flatten()
                .unwrap_or_default();
            map.insert(
                cid.clone(),
                AntigravitySummaryRow {
                    conversation_id: cid,
                    title,
                    last_modified_time,
                    last_user_input_time,
                    workspace_uris,
                    status,
                },
            );
        }
    }
    map.into_values().collect()
}

fn extract_antigravity_transcript_turns(
    path: &Path,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> Vec<(i64, DateTime<Utc>, String)> {
    let Ok(file) = fs::File::open(path) else {
        return Vec::new();
    };
    let reader = BufReader::new(file);
    let mut turns = Vec::new();
    let mut pending_final: Option<(i64, DateTime<Utc>, String)> = None;

    for line in reader.lines() {
        let Ok(line) = line else { continue };
        let Ok(val) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let step_type = val.get("type").and_then(Value::as_str).unwrap_or_default();
        if step_type == "USER_INPUT" {
            if let Some(turn) = pending_final.take() {
                if turn.1 >= start && turn.1 < end {
                    turns.push(turn);
                }
            }
            // Never read USER_INPUT.content
            continue;
        }
        if step_type == "PLANNER_RESPONSE" {
            let has_tool_calls = val
                .get("tool_calls")
                .and_then(Value::as_array)
                .map(|arr| !arr.is_empty())
                .unwrap_or(false);
            if has_tool_calls {
                continue;
            }
            let status = val.get("status").and_then(Value::as_str).unwrap_or("");
            if !status.is_empty() && status != "DONE" {
                continue;
            }
            let Some(content) = val
                .get("content")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let Some(created_at) = val
                .get("created_at")
                .and_then(Value::as_str)
                .and_then(parse_antigravity_datetime)
            else {
                continue;
            };
            let step_index = val.get("step_index").and_then(Value::as_i64).unwrap_or(0);
            pending_final = Some((step_index, created_at, content.to_string()));
        }
    }
    if let Some(turn) = pending_final.take() {
        if turn.1 >= start && turn.1 < end {
            turns.push(turn);
        }
    }
    turns
}

async fn collect_antigravity(
    source: &ActivitySource,
    date: NaiveDate,
    workspaces: &[(PathBuf, String)],
) -> AppResult<Vec<CollectedEvidence>> {
    let path = Path::new(&source.path);
    let summary_dbs = antigravity_summary_dbs(path);
    let brain_dirs = antigravity_brain_dirs(path);
    collect_antigravity_with_options(source, date, workspaces, &summary_dbs, &brain_dirs).await
}

async fn collect_antigravity_with_options(
    source: &ActivitySource,
    date: NaiveDate,
    workspaces: &[(PathBuf, String)],
    summary_dbs: &[PathBuf],
    brain_dirs: &[PathBuf],
) -> AppResult<Vec<CollectedEvidence>> {
    let (start, end) = day_bounds(date)?;
    let prune_cutoff = start - Duration::days(1);
    let summaries = load_antigravity_summaries(summary_dbs).await;
    let mut seen_keys: HashSet<String> = HashSet::new();
    let mut result = Vec::new();

    for row in summaries {
        if let Some(lm) = row.last_modified_time {
            if lm < prune_cutoff {
                continue;
            }
        }
        let ws_path = row
            .workspace_uris
            .iter()
            .find_map(|uri| parse_file_uri_or_path(uri));
        let project = project_for_path(ws_path.as_deref(), workspaces, &source.display_name);
        let title_trimmed = row.title.trim();

        if let Some(transcript_path) = find_antigravity_transcript(brain_dirs, &row.conversation_id)
        {
            if let Ok(modified) =
                fs::metadata(&transcript_path).and_then(|metadata| metadata.modified())
            {
                if DateTime::<Utc>::from(modified) < prune_cutoff {
                    continue;
                }
            }
            let turns = extract_antigravity_transcript_turns(&transcript_path, start, end);
            for (step_index, occurred_at, content) in turns {
                let source_key = format!("antigravity:{}:{}", row.conversation_id, step_index);
                if !seen_keys.insert(source_key.clone()) {
                    continue;
                }
                let summary = format_titled_summary(Some(title_trimmed), &content);
                result.push(CollectedEvidence {
                    source_id: source.id,
                    source_type: "antigravity".into(),
                    source_key,
                    project: project.clone(),
                    summary: truncate_utf8_bytes(&summary, MAX_SUMMARY_BYTES),
                    occurred_at,
                    metadata: json!({
                        "session_id": row.conversation_id,
                        "step_index": step_index,
                        "title": title_trimmed,
                        "source": "transcript"
                    }),
                });
            }
        } else if row.status == "CASCADE_RUN_STATUS_IDLE" && !title_trimmed.is_empty() {
            if let Some(occurred_at) = row.last_modified_time {
                if occurred_at >= start && occurred_at < end {
                    let source_key = format!("antigravity:{}", row.conversation_id);
                    if seen_keys.insert(source_key.clone()) {
                        result.push(CollectedEvidence {
                            source_id: source.id,
                            source_type: "antigravity".into(),
                            source_key,
                            project,
                            summary: truncate_utf8_bytes(title_trimmed, MAX_SUMMARY_BYTES),
                            occurred_at,
                            metadata: json!({
                                "session_id": row.conversation_id,
                                "title": title_trimmed,
                                "source": "summary_db"
                            }),
                        });
                    }
                }
            }
        }
    }
    Ok(result)
}

async fn collect_cursor(
    source: &ActivitySource,
    date: NaiveDate,
    workspaces: &[(PathBuf, String)],
) -> AppResult<Vec<CollectedEvidence>> {
    let ai_tracking_db = cursor_ai_tracking_db();
    collect_cursor_with_options(source, date, workspaces, ai_tracking_db.as_deref()).await
}

async fn collect_cursor_with_options(
    source: &ActivitySource,
    date: NaiveDate,
    workspaces: &[(PathBuf, String)],
    ai_tracking_db: Option<&Path>,
) -> AppResult<Vec<CollectedEvidence>> {
    let (start, end) = day_bounds(date)?;
    let start_ms = start.timestamp_millis();
    let end_ms = end.timestamp_millis();
    let mut result = Vec::new();
    let mut seen_keys = HashSet::new();

    let path = Path::new(&source.path);
    let workspace_roots = cursor_workspace_roots(path);
    let global_dbs = cursor_global_dbs(path);
    let molten_dbs = cursor_molten_dbs(path);
    let agent_host_dirs = cursor_agent_host_dirs(path);

    // 0. Load Cursor AI code tracking activity for this day (fast indexed query)
    let tracked_by_conv = match ai_tracking_db {
        Some(db_path) => load_cursor_ai_tracking_for_range(db_path, start_ms, end_ms).await,
        None => BTreeMap::new(),
    };

    // 1. Scan Cursor 3.x molten/molten-search-index.sqlite
    for db_path in molten_dbs {
        let options = SqliteConnectOptions::new()
            .filename(&db_path)
            .read_only(true)
            .busy_timeout(std::time::Duration::from_secs(5));
        let mut connection = match SqliteConnection::connect_with(&options).await {
            Ok(connection) => connection,
            Err(_) => continue,
        };

        let has_sessions = sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='sessions'",
        )
        .fetch_one(&mut connection)
        .await
        .unwrap_or(0);
        if has_sessions == 0 {
            continue;
        }

        let rows = sqlx::query(
            "SELECT s.session_id, s.title, s.updated_at, s.workspace, s.side_chat, s.host, COUNT(t.turn) AS turn_count \
             FROM sessions s \
             LEFT JOIN turns t ON t.session = s.id \
             GROUP BY s.id",
        )
        .fetch_all(&mut connection)
        .await
        .unwrap_or_default();

        for row in rows {
            let side_chat: i64 = row.try_get("side_chat").unwrap_or(0);
            if side_chat != 0 {
                continue;
            }
            let host: String = row.try_get("host").unwrap_or_default();
            if !host.is_empty() && host != "local" {
                continue;
            }
            let session_id: String = match row.try_get("session_id") {
                Ok(v) => v,
                Err(_) => continue,
            };
            if session_id.trim().is_empty() {
                continue;
            }

            let updated_at_ms: i64 = row.try_get("updated_at").unwrap_or(0);
            let turn_count: i64 = row.try_get("turn_count").unwrap_or(0);
            let tracked = tracked_by_conv.get(&session_id);
            let updated_in_day = updated_at_ms >= start_ms && updated_at_ms < end_ms;

            if !updated_in_day && tracked.is_none() {
                continue;
            }
            if turn_count == 0 && tracked.is_none() {
                continue;
            }

            let title: String = row.try_get("title").unwrap_or_default();
            let trimmed_title = title.trim();
            if trimmed_title.is_empty() && tracked.is_none() {
                continue;
            }

            let occurred_at = tracked
                .and_then(|t| timestamp_from_millis(t.max_ts))
                .or_else(|| timestamp_from_millis(updated_at_ms));
            let Some(occurred_at) = occurred_at else {
                continue;
            };

            let source_key = format!("cursor:{session_id}");
            if !seen_keys.insert(source_key.clone()) {
                continue;
            }

            let workspace_str: String = row.try_get("workspace").unwrap_or_default();
            let workspace_path = parse_file_uri_or_path(&workspace_str);
            let display_title = if trimmed_title.is_empty() {
                "Cursor 完成会话"
            } else {
                trimmed_title
            };
            let files_changed = tracked.map(|t| t.files.len() as i64).unwrap_or(0);
            let summary = if files_changed > 0 {
                format!("{display_title}（涉及 {files_changed} 个文件变更）")
            } else {
                display_title.to_string()
            };

            result.push(CollectedEvidence {
                source_id: source.id,
                source_type: "cursor".into(),
                source_key,
                project: project_for_path(
                    workspace_path.as_deref(),
                    workspaces,
                    &source.display_name,
                ),
                summary: truncate_utf8_bytes(&summary, MAX_SUMMARY_BYTES),
                occurred_at,
                metadata: json!({
                    "session_id": session_id,
                    "source": "molten",
                    "turns": turn_count,
                    "files_changed": files_changed
                }),
            });
        }
    }

    // 2. Scan Cursor Agent Host Daemon sessions/*/meta.json
    for host_dir in agent_host_dirs {
        let sessions_dir = host_dir.join("sessions");
        let Ok(entries) = fs::read_dir(&sessions_dir) else {
            continue;
        };
        let subagent_ids = cursor_agent_host_subagent_ids(&host_dir).await;

        for entry in entries.flatten() {
            let meta_path = entry.path().join("meta.json");
            if !meta_path.is_file() {
                continue;
            }
            let Ok(raw) = fs::read_to_string(&meta_path) else {
                continue;
            };
            let Ok(meta) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            let Some(session_id) = meta.get("sessionId").and_then(Value::as_str) else {
                continue;
            };
            if subagent_ids.contains(session_id) {
                continue;
            }
            let source_key = format!("cursor:{session_id}");
            if seen_keys.contains(&source_key) {
                continue;
            }

            let created_ms = meta.get("createdAtMs").and_then(Value::as_i64).unwrap_or(0);
            let updated_ms = meta.get("updatedAtMs").and_then(Value::as_i64).unwrap_or(0);
            let tracked = tracked_by_conv.get(session_id);
            let in_day = (updated_ms >= start_ms && updated_ms < end_ms)
                || (created_ms >= start_ms && created_ms < end_ms);

            if !in_day && tracked.is_none() {
                continue;
            }

            let title = meta
                .get("title")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or_default();
            if title.is_empty() && tracked.is_none() {
                continue;
            }

            let occurred_at = tracked
                .and_then(|t| timestamp_from_millis(t.max_ts))
                .or_else(|| timestamp_from_millis(updated_ms))
                .or_else(|| timestamp_from_millis(created_ms));
            let Some(occurred_at) = occurred_at else {
                continue;
            };

            let workspace_path = meta
                .get("workspacePaths")
                .and_then(Value::as_array)
                .and_then(|arr| arr.first())
                .and_then(Value::as_str)
                .and_then(parse_file_uri_or_path);

            let display_title = if title.is_empty() {
                "Cursor 完成会话"
            } else {
                title
            };
            let files_changed = tracked.map(|t| t.files.len() as i64).unwrap_or(0);
            let summary = if files_changed > 0 {
                format!("{display_title}（涉及 {files_changed} 个文件变更）")
            } else {
                display_title.to_string()
            };

            seen_keys.insert(source_key.clone());
            result.push(CollectedEvidence {
                source_id: source.id,
                source_type: "cursor".into(),
                source_key,
                project: project_for_path(
                    workspace_path.as_deref(),
                    workspaces,
                    &source.display_name,
                ),
                summary: truncate_utf8_bytes(&summary, MAX_SUMMARY_BYTES),
                occurred_at,
                metadata: json!({
                    "session_id": session_id,
                    "source": "agent_host",
                    "files_changed": files_changed
                }),
            });
        }
    }

    // 3. Scan legacy Cursor globalStorage/state.vscdb (composerHeaders table)
    for db_path in global_dbs {
        let options = SqliteConnectOptions::new()
            .filename(&db_path)
            .read_only(true)
            .busy_timeout(std::time::Duration::from_secs(5));
        let mut connection = match SqliteConnection::connect_with(&options).await {
            Ok(connection) => connection,
            Err(_) => continue,
        };

        let has_headers = sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='composerHeaders'",
        )
        .fetch_one(&mut connection)
        .await
        .unwrap_or(0);

        if has_headers > 0 {
            let rows = sqlx::query(
                "SELECT composerId, workspaceId, createdAt, lastUpdatedAt, isArchived, isSubagent, checkpointAt, value FROM composerHeaders",
            )
            .fetch_all(&mut connection)
            .await
            .unwrap_or_default();

            for row in rows {
                let is_subagent: Option<i64> = row.try_get("isSubagent").ok();
                if is_subagent == Some(1) {
                    continue;
                }
                let raw_value: Option<String> = row.try_get("value").ok();
                let Some(raw_value) = raw_value else {
                    continue;
                };
                let Ok(composer) = serde_json::from_str::<Value>(&raw_value) else {
                    continue;
                };

                if composer.get("isDraft").and_then(Value::as_bool) == Some(true)
                    || composer
                        .get("hasBlockingPendingActions")
                        .and_then(Value::as_bool)
                        == Some(true)
                    || composer.get("isEphemeral").and_then(Value::as_bool) == Some(true)
                    || composer.get("isSubagent").and_then(Value::as_bool) == Some(true)
                    || composer.get("subagentInfo").is_some()
                {
                    continue;
                }

                let composer_id_col: Option<String> = row.try_get("composerId").ok();
                let composer_id = composer
                    .get("composerId")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .or(composer_id_col);
                let Some(composer_id) = composer_id else {
                    continue;
                };

                let last_updated_col: Option<i64> = row.try_get("lastUpdatedAt").ok();
                let checkpoint_at_col: Option<i64> = row.try_get("checkpointAt").ok();
                let created_at_col: Option<i64> = row.try_get("createdAt").ok();

                let occurred_at = composer
                    .get("lastUpdatedAt")
                    .or_else(|| composer.get("conversationCheckpointLastUpdatedAt"))
                    .or_else(|| composer.get("createdAt"))
                    .and_then(json_timestamp)
                    .or_else(|| last_updated_col.and_then(timestamp_from_millis))
                    .or_else(|| checkpoint_at_col.and_then(timestamp_from_millis))
                    .or_else(|| created_at_col.and_then(timestamp_from_millis));

                let Some(occurred_at) = occurred_at else {
                    continue;
                };
                if occurred_at < start || occurred_at >= end {
                    continue;
                }

                let raw_name = composer.get("name").and_then(Value::as_str);
                let name = raw_name.unwrap_or("Cursor 完成会话");
                let subtitle = composer
                    .get("summary")
                    .or_else(|| composer.get("subtitle"))
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let raw_files = composer
                    .get("filesChangedCount")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                let added = composer
                    .get("totalLinesAdded")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                let removed = composer
                    .get("totalLinesRemoved")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);

                let edited_files_count = if let Some(files_str) = subtitle.strip_prefix("Edited ") {
                    files_str
                        .split(',')
                        .map(|s| s.trim())
                        .filter(|s| !s.is_empty())
                        .count() as i64
                } else {
                    0
                };
                let files = if raw_files > 0 {
                    raw_files
                } else {
                    edited_files_count
                };

                let is_edited =
                    subtitle.starts_with("Edited ") || files > 0 || added > 0 || removed > 0;
                let has_custom_name = raw_name
                    .map(|n| n != "Cursor 完成会话" && !n.trim().is_empty())
                    .unwrap_or(false);
                let is_read_only = subtitle.starts_with("Read ");

                if !is_edited && (!has_custom_name || is_read_only) {
                    continue;
                }

                let clean_subtitle =
                    if subtitle.starts_with("Edited ") || subtitle.starts_with("Read ") {
                        ""
                    } else {
                        subtitle
                    };
                let stats = if added > 0 || removed > 0 {
                    format!("（涉及 {files} 个文件变更，+{added}/-{removed} 行）")
                } else if files > 0 {
                    format!("（涉及 {files} 个文件变更）")
                } else {
                    String::new()
                };
                let summary = if name == "Cursor 完成会话" && !clean_subtitle.is_empty() {
                    format!("{clean_subtitle}{stats}")
                } else if clean_subtitle.is_empty() || clean_subtitle == name {
                    format!("{name}{stats}")
                } else {
                    format!("{name}：{clean_subtitle}{stats}")
                };

                let workspace_id_col: Option<String> = row.try_get("workspaceId").ok();
                let workspace_path = cursor_composer_workspace_path(
                    &composer,
                    workspace_id_col.as_deref(),
                    &workspace_roots,
                );

                let source_key = format!("cursor:{composer_id}");
                if !seen_keys.insert(source_key.clone()) {
                    continue;
                }

                result.push(CollectedEvidence {
                    source_id: source.id,
                    source_type: "cursor".into(),
                    source_key,
                    project: project_for_path(
                        workspace_path.as_deref(),
                        workspaces,
                        &source.display_name,
                    ),
                    summary: truncate_utf8_bytes(&summary, MAX_SUMMARY_BYTES),
                    occurred_at,
                    metadata: json!({
                        "composer_id": composer_id,
                        "files_changed": files,
                        "lines_added": added,
                        "lines_removed": removed
                    }),
                });
            }
        }
    }

    // 2. Scan legacy Cursor workspaceStorage/*/state.vscdb
    for root in &workspace_roots {
        let Ok(entries) = fs::read_dir(root) else {
            continue;
        };
        for entry in entries {
            let Ok(entry) = entry else {
                continue;
            };
            if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                continue;
            }
            let db_path = entry.path().join("state.vscdb");
            if !db_path.is_file() {
                continue;
            }
            let workspace_path = cursor_workspace_path(&entry.path().join("workspace.json"));
            let options = SqliteConnectOptions::new()
                .filename(&db_path)
                .read_only(true)
                .busy_timeout(std::time::Duration::from_secs(5));
            let mut connection = match SqliteConnection::connect_with(&options).await {
                Ok(connection) => connection,
                Err(_) => continue,
            };
            let raw = sqlx::query_scalar::<_, String>(
                "SELECT value FROM ItemTable WHERE key='composer.composerData' LIMIT 1",
            )
            .fetch_optional(&mut connection)
            .await
            .unwrap_or(None);
            let Some(raw) = raw else { continue };
            let Ok(value) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            let Some(composers) = value.get("allComposers").and_then(Value::as_array) else {
                continue;
            };
            for composer in composers {
                if composer.get("isDraft").and_then(Value::as_bool) == Some(true)
                    || composer
                        .get("hasBlockingPendingActions")
                        .and_then(Value::as_bool)
                        == Some(true)
                {
                    continue;
                }
                let Some(composer_id) = composer.get("composerId").and_then(Value::as_str) else {
                    continue;
                };
                let source_key = format!("cursor:{composer_id}");
                if !seen_keys.insert(source_key.clone()) {
                    continue;
                }
                let Some(occurred_at) = composer
                    .get("lastUpdatedAt")
                    .or_else(|| composer.get("createdAt"))
                    .and_then(json_timestamp)
                else {
                    continue;
                };
                if occurred_at < start || occurred_at >= end {
                    continue;
                }
                let raw_name = composer.get("name").and_then(Value::as_str);
                let name = raw_name.unwrap_or("Cursor 完成会话");
                let subtitle = composer
                    .get("summary")
                    .or_else(|| composer.get("subtitle"))
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let raw_files = composer
                    .get("filesChangedCount")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                let added = composer
                    .get("totalLinesAdded")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                let removed = composer
                    .get("totalLinesRemoved")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);

                let edited_files_count = if let Some(files_str) = subtitle.strip_prefix("Edited ") {
                    files_str
                        .split(',')
                        .map(|s| s.trim())
                        .filter(|s| !s.is_empty())
                        .count() as i64
                } else {
                    0
                };
                let files = if raw_files > 0 {
                    raw_files
                } else {
                    edited_files_count
                };

                let is_edited =
                    subtitle.starts_with("Edited ") || files > 0 || added > 0 || removed > 0;
                let has_custom_name = raw_name
                    .map(|n| n != "Cursor 完成会话" && !n.trim().is_empty())
                    .unwrap_or(false);
                let is_read_only = subtitle.starts_with("Read ");

                if !is_edited && (!has_custom_name || is_read_only) {
                    continue;
                }

                let clean_subtitle =
                    if subtitle.starts_with("Edited ") || subtitle.starts_with("Read ") {
                        ""
                    } else {
                        subtitle
                    };
                let stats = if added > 0 || removed > 0 {
                    format!("（涉及 {files} 个文件变更，+{added}/-{removed} 行）")
                } else if files > 0 {
                    format!("（涉及 {files} 个文件变更）")
                } else {
                    String::new()
                };
                let summary = if name == "Cursor 完成会话" && !clean_subtitle.is_empty() {
                    format!("{clean_subtitle}{stats}")
                } else if clean_subtitle.is_empty() || clean_subtitle == name {
                    format!("{name}{stats}")
                } else {
                    format!("{name}：{clean_subtitle}{stats}")
                };
                result.push(CollectedEvidence {
                    source_id: source.id,
                    source_type: "cursor".into(),
                    source_key,
                    project: project_for_path(
                        workspace_path.as_deref(),
                        workspaces,
                        &source.display_name,
                    ),
                    summary: truncate_utf8_bytes(&summary, MAX_SUMMARY_BYTES),
                    occurred_at,
                    metadata: json!({
                        "composer_id": composer_id,
                        "files_changed": files,
                        "lines_added": added,
                        "lines_removed": removed
                    }),
                });
            }
        }
    }
    Ok(result)
}

struct CursorTrackedActivity {
    max_ts: i64,
    files: HashSet<String>,
}

async fn load_cursor_ai_tracking_for_range(
    db_path: &Path,
    start_ms: i64,
    end_ms: i64,
) -> BTreeMap<String, CursorTrackedActivity> {
    let mut map: BTreeMap<String, CursorTrackedActivity> = BTreeMap::new();
    if !db_path.is_file() {
        return map;
    }
    let options = SqliteConnectOptions::new()
        .filename(db_path)
        .read_only(true)
        .busy_timeout(std::time::Duration::from_secs(3));
    let mut conn = match SqliteConnection::connect_with(&options).await {
        Ok(c) => c,
        Err(_) => return map,
    };
    let rows: Vec<(Option<String>, Option<String>, i64)> = sqlx::query_as(
        "SELECT conversationId, fileName, createdAt FROM ai_code_hashes \
         WHERE createdAt >= ? AND createdAt < ? AND source = 'composer'",
    )
    .bind(start_ms)
    .bind(end_ms)
    .fetch_all(&mut conn)
    .await
    .unwrap_or_default();

    for (conv_id, file_name, created_at) in rows {
        let Some(conv_id) = conv_id.filter(|s| !s.trim().is_empty()) else {
            continue;
        };
        let entry = map.entry(conv_id).or_insert_with(|| CursorTrackedActivity {
            max_ts: created_at,
            files: HashSet::new(),
        });
        if created_at > entry.max_ts {
            entry.max_ts = created_at;
        }
        if let Some(f) = file_name.filter(|s| !s.trim().is_empty()) {
            entry.files.insert(f);
        }
    }
    map
}

fn cursor_ai_tracking_db() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)?;
    let candidate = home.join(".cursor/ai-tracking/ai-code-tracking.db");
    candidate.is_file().then_some(candidate)
}

fn cursor_molten_dbs(path: &Path) -> Vec<PathBuf> {
    let mut dbs = Vec::new();
    let mut candidates = vec![
        path.join("molten/molten-search-index.sqlite"),
        path.join("molten-search-index.sqlite"),
    ];
    if let Some(parent) = path.parent() {
        candidates.push(parent.join("molten/molten-search-index.sqlite"));
    }
    for candidate in candidates {
        if candidate.is_file() && !dbs.contains(&candidate) {
            dbs.push(candidate);
        }
    }
    dbs
}

fn cursor_agent_host_dirs(path: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut ledger_candidates = vec![
        path.join("globalStorage/agent-host-import-ledger.json"),
        path.join("User/globalStorage/agent-host-import-ledger.json"),
    ];
    if let Some(parent) = path.parent() {
        ledger_candidates.push(parent.join("globalStorage/agent-host-import-ledger.json"));
    }
    for ledger_path in ledger_candidates {
        if let Ok(raw) = fs::read_to_string(&ledger_path) {
            if let Ok(value) = serde_json::from_str::<Value>(&raw) {
                if let Some(targets) = value.get("targets").and_then(Value::as_object) {
                    for key in targets.keys() {
                        let sock_str = key.split('\0').last().unwrap_or(key);
                        let sock_path = PathBuf::from(sock_str);
                        let candidate = if sock_path.extension().and_then(|e| e.to_str()) == Some("sock") {
                            sock_path.parent().map(Path::to_path_buf)
                        } else {
                            Some(sock_path)
                        };
                        if let Some(dir) = candidate {
                            if dir.join("sessions").is_dir() && !dirs.contains(&dir) {
                                dirs.push(dir);
                            }
                        }
                    }
                }
            }
        }
    }
    if let Some(home) = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
    {
        for fallback in [
            home.join(".cursor/agent-host-daemon"),
            home.join(".grok/agent-host-daemon"),
        ] {
            if fallback.join("sessions").is_dir() && !dirs.contains(&fallback) {
                dirs.push(fallback);
            }
        }
    }
    dirs
}

async fn cursor_agent_host_subagent_ids(host_dir: &Path) -> HashSet<String> {
    let mut ids = HashSet::new();
    let db_path = host_dir.join("data.sqlite");
    if !db_path.is_file() {
        return ids;
    }
    let options = SqliteConnectOptions::new()
        .filename(&db_path)
        .read_only(true)
        .busy_timeout(std::time::Duration::from_secs(3));
    let mut conn = match SqliteConnection::connect_with(&options).await {
        Ok(c) => c,
        Err(_) => return ids,
    };
    let rows: Vec<(String,)> = sqlx::query_as(
        "SELECT CAST(value AS TEXT) FROM ItemTable WHERE key LIKE 'agentHostDaemon:subagentChild:%'",
    )
    .fetch_all(&mut conn)
    .await
    .unwrap_or_default();
    for (raw,) in rows {
        let trimmed = raw.trim().trim_matches('"');
        if !trimmed.is_empty() {
            ids.insert(trimmed.to_string());
        }
    }
    ids
}

fn cursor_global_dbs(path: &Path) -> Vec<PathBuf> {
    let mut dbs = Vec::new();
    let candidates = [
        path.join("globalStorage/state.vscdb"),
        path.join("User/globalStorage/state.vscdb"),
        path.join("state.vscdb"),
    ];
    for candidate in candidates {
        if candidate.is_file() && !dbs.contains(&candidate) {
            dbs.push(candidate);
        }
    }
    if let Some(parent) = path.parent() {
        for candidate in [
            parent.join("globalStorage/state.vscdb"),
            parent.join("state.vscdb"),
        ] {
            if candidate.is_file() && !dbs.contains(&candidate) {
                dbs.push(candidate);
            }
        }
    }
    dbs
}

fn cursor_workspace_roots(path: &Path) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if path.file_name().and_then(|value| value.to_str()) == Some("workspaceStorage")
        && path.is_dir()
    {
        roots.push(path.to_path_buf());
    }
    for candidate in [
        path.join("workspaceStorage"),
        path.join("User/workspaceStorage"),
    ] {
        if candidate.is_dir() && !roots.contains(&candidate) {
            roots.push(candidate);
        }
    }
    if let Some(parent) = path.parent() {
        let sibling = parent.join("workspaceStorage");
        if sibling.is_dir() && !roots.contains(&sibling) {
            roots.push(sibling);
        }
    }
    roots
}

fn parse_file_uri_or_path(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(url) = url::Url::parse(trimmed) {
        if let Ok(path) = url.to_file_path() {
            return Some(path);
        }
    }
    if let Some(stripped) = trimmed.strip_prefix("file://") {
        return Some(PathBuf::from(stripped));
    }
    Some(PathBuf::from(trimmed))
}

fn cursor_workspace_path(path: &Path) -> Option<PathBuf> {
    let raw = fs::read_to_string(path).ok()?;
    let value: Value = serde_json::from_str(&raw).ok()?;
    let folder = value.get("folder").and_then(Value::as_str)?;
    parse_file_uri_or_path(folder)
}

fn cursor_composer_workspace_path(
    composer: &Value,
    workspace_id: Option<&str>,
    workspace_roots: &[PathBuf],
) -> Option<PathBuf> {
    if let Some(identifier) = composer.get("workspaceIdentifier") {
        if let Some(uri) = identifier.get("uri") {
            if let Some(fs_path) = uri.get("fsPath").and_then(Value::as_str) {
                if let Some(path) = parse_file_uri_or_path(fs_path) {
                    return Some(path);
                }
            }
            if let Some(p) = uri.get("path").and_then(Value::as_str) {
                if let Some(path) = parse_file_uri_or_path(p) {
                    return Some(path);
                }
            }
            if let Some(ext) = uri.get("external").and_then(Value::as_str) {
                if let Some(path) = parse_file_uri_or_path(ext) {
                    return Some(path);
                }
            }
            if let Some(raw) = uri.as_str() {
                if let Some(path) = parse_file_uri_or_path(raw) {
                    return Some(path);
                }
            }
        }
    }
    if let Some(repos) = composer.get("trackedGitRepos").and_then(Value::as_array) {
        for repo in repos {
            if let Some(repo_path) = repo.get("repoPath").and_then(Value::as_str) {
                if let Some(path) = parse_file_uri_or_path(repo_path) {
                    return Some(path);
                }
            }
        }
    }
    let target_wid = workspace_id.or_else(|| {
        composer
            .get("workspaceIdentifier")
            .and_then(|id| id.get("id"))
            .and_then(Value::as_str)
    });
    if let Some(wid) = target_wid {
        if wid != "empty-window" {
            for root in workspace_roots {
                let candidate = root.join(wid).join("workspace.json");
                if candidate.is_file() {
                    if let Some(path) = cursor_workspace_path(&candidate) {
                        return Some(path);
                    }
                }
            }
        }
    }
    None
}

fn collect_files(path: &Path, extension: &str, output: &mut Vec<PathBuf>) -> AppResult<()> {
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            collect_files(&entry.path(), extension, output)?;
        } else if file_type.is_file()
            && entry.path().extension().and_then(|value| value.to_str()) == Some(extension)
        {
            output.push(entry.path());
        }
    }
    Ok(())
}

fn response_text(content: &Value) -> Option<String> {
    if let Some(text) = content.as_str() {
        return Some(text.to_string());
    }
    let text = content
        .as_array()?
        .iter()
        .filter_map(|item| item.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("\n");
    (!text.trim().is_empty()).then_some(text)
}

fn record_timestamp(value: &Value) -> Option<DateTime<Utc>> {
    value
        .get("timestamp")
        .and_then(Value::as_str)
        .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
        .map(|value| value.with_timezone(&Utc))
        .or_else(|| {
            value
                .get("payload")
                .and_then(|payload| payload.get("completed_at_ms"))
                .and_then(json_timestamp)
        })
}

fn timestamp_from_millis(value: i64) -> Option<DateTime<Utc>> {
    if value.abs() < 100_000_000_000 {
        DateTime::<Utc>::from_timestamp(value, 0)
    } else {
        DateTime::<Utc>::from_timestamp_millis(value)
    }
}

fn json_timestamp(value: &Value) -> Option<DateTime<Utc>> {
    if let Some(value) = value.as_str() {
        return DateTime::parse_from_rfc3339(value)
            .ok()
            .map(|value| value.with_timezone(&Utc));
    }
    value.as_i64().and_then(timestamp_from_millis)
}

fn project_for_path(
    path: Option<&Path>,
    workspaces: &[(PathBuf, String)],
    fallback: &str,
) -> String {
    let Some(path) = path else {
        return fallback.to_string();
    };
    workspaces
        .iter()
        .filter(|(workspace, _)| path.starts_with(workspace))
        .max_by_key(|(workspace, _)| workspace.components().count())
        .map(|(_, name)| name.clone())
        .or_else(|| {
            path.file_name()
                .and_then(|value| value.to_str())
                .map(str::to_string)
        })
        .unwrap_or_else(|| fallback.to_string())
}

fn clean_summary_for_display(summary: &str) -> String {
    let mut text = summary.trim();
    // Strip leading [repo-name] if present
    if text.starts_with('[') {
        if let Some(pos) = text.find(']') {
            text = text[pos + 1..].trim();
        }
    }
    // Strip conventional commit type but keep scope (e.g. docs(V3.20.2): -> (V3.20.2): )
    let raw_prefixes = [
        "feat", "fix", "docs", "chore", "refactor", "style", "perf", "test", "merge",
    ];
    for prefix in raw_prefixes {
        if text.starts_with(&format!("{prefix}:")) {
            text = text[prefix.len() + 1..].trim();
            break;
        } else if text.starts_with(&format!("{prefix}(")) {
            text = text[prefix.len()..].trim();
            break;
        }
    }
    // Strip trailing file / line stats like "（涉及 2 个文件，+44/-33 行：...）"
    if let Some(pos) = text.rfind("（涉及 ") {
        text = text[..pos].trim();
    }
    // Clean up cursor session subtitle file listings like "：Edited ..."
    if let Some(pos) = text.find("：Edited ") {
        text = text[..pos].trim();
    }
    if let Some(pos) = text.find("：Read ") {
        text = text[..pos].trim();
    }
    // Strip out git trailers like Co-authored-by
    let mut cleaned_parts = Vec::new();
    for part in text.split(" — ") {
        let p = part.trim();
        let lower = p.to_ascii_lowercase();
        if lower.starts_with("co-authored-by:")
            || lower.starts_with("signed-off-by:")
            || lower.starts_with("change-id:")
            || lower.starts_with("reviewed-by:")
        {
            continue;
        }
        cleaned_parts.push(p);
    }
    cleaned_parts.join(" — ")
}

fn evidence_prompt(evidence: &[ActivityEvidence]) -> String {
    let mut grouped: BTreeMap<&str, Vec<&ActivityEvidence>> = BTreeMap::new();
    for item in evidence {
        grouped.entry(&item.project).or_default().push(item);
    }
    let mut output = String::new();
    for (project, items) in grouped {
        output.push_str(&format!("## {project}\n"));
        for item in items {
            let clean = clean_summary_for_display(&item.summary);
            if clean.is_empty() {
                continue;
            }
            let repo_tag = serde_json::from_str::<Value>(&item.metadata_json)
                .ok()
                .and_then(|v| v.get("repo").and_then(Value::as_str).map(String::from))
                .filter(|r| !r.is_empty())
                .map(|r| format!("[{r}] "))
                .unwrap_or_default();
            let kind = match item.source_type.as_str() {
                "git" => "代码提交",
                "codex" => "开发任务",
                "cursor" => "开发任务",
                "antigravity" => "开发任务",
                _ => "开发活动",
            };
            output.push_str(&format!("- [{kind}] {repo_tag}{clean}\n"));
            if output.len() >= MAX_LLM_INPUT_BYTES {
                return truncate_utf8_bytes(&output, MAX_LLM_INPUT_BYTES);
            }
        }
    }
    output
}

fn fallback_summary(date: NaiveDate, evidence: &[ActivityEvidence]) -> DailyWorkSummary {
    let mut by_project: BTreeMap<&str, BTreeMap<String, Vec<String>>> = BTreeMap::new();
    let mut detected_version = None;
    let mut detected_topic = None;

    let has_git_commits = evidence.iter().any(|e| e.source_type == "git");

    for item in evidence {
        if detected_version.is_none() {
            if let Some(pos) = item.summary.find("V3.") {
                let slice = &item.summary[pos..];
                let v = slice
                    .split(|c: char| !c.is_alphanumeric() && c != '.')
                    .next()
                    .unwrap_or("");
                if v.len() >= 4 {
                    detected_version = Some(v.to_string());
                }
            }
        }
        if detected_topic.is_none()
            && (item.summary.contains("5G消息")
                || item.summary.contains("5gmc")
                || item.summary.to_lowercase().contains("5g message"))
        {
            detected_topic = Some("5G消息模板".to_string());
        }

        // If we already have git commits, skip cursor session slugs like "5G message template migration:fix"
        if has_git_commits && item.source_type == "cursor" {
            let lower = item.summary.to_lowercase();
            if lower.contains("migration:") || lower.starts_with("untitled-") || lower.is_ascii() {
                continue;
            }
        }

        let repo_name = serde_json::from_str::<Value>(&item.metadata_json)
            .ok()
            .and_then(|v| v.get("repo").and_then(Value::as_str).map(String::from))
            .filter(|r| !r.is_empty())
            .unwrap_or_else(|| {
                if item.source_type == "cursor" {
                    "开发任务".to_string()
                } else {
                    item.project.clone()
                }
            });

        let desc = clean_summary_for_display(&item.summary);
        if !desc.is_empty() {
            by_project
                .entry(&item.project)
                .or_default()
                .entry(repo_name)
                .or_default()
                .push(desc);
        }
    }

    let mut progress_lines = Vec::new();
    let mut item_idx = 1;
    for (project, modules) in by_project {
        for (module, items) in modules {
            let unique_items = items
                .into_iter()
                .collect::<HashSet<_>>()
                .into_iter()
                .collect::<Vec<_>>();
            let details = unique_items.join("；");
            if module == *project || module == "开发任务" {
                progress_lines.push(format!("{item_idx}、{details}"));
            } else {
                let friendly_name = match module.as_str() {
                    "biz-5gmc-edit-web" => "5G消息前端编辑器",
                    "biz-template-cloud" => "模板服务端与状态流转",
                    "biz-ai-pm" => "产品设计与验收文档",
                    "biz-bjzt-cloud" => "智推微服务",
                    other => other,
                };
                progress_lines.push(format!("{item_idx}、【{friendly_name}】{details}"));
            }
            item_idx += 1;
        }
    }

    let progress = if progress_lines.is_empty() {
        evidence_prompt(evidence)
    } else {
        progress_lines.join("\n")
    };

    let task = match (detected_version, detected_topic) {
        (Some(v), Some(t)) => format!("{v} {t} 研发进展"),
        (Some(v), None) => format!("{v} 业务功能研发进展"),
        (None, Some(t)) => format!("{t} 业务功能研发进展"),
        (None, None) => format!("{date} 核心业务功能研发"),
    };

    DailyWorkSummary {
        task,
        progress,
        result: Some(format!(
            "共完成 {} 项模块功能与接口提交验收。",
            evidence.len()
        )),
        blockers: None,
    }
}

async fn write_auto_work_log(
    pool: &SqlitePool,
    date: NaiveDate,
    existing_id: Option<i64>,
    summary: &DailyWorkSummary,
    notes: &str,
    git_commit_count: i64,
    agent_session_count: i64,
) -> AppResult<i64> {
    let now = now_string();
    let task = truncate_chars(summary.task.trim(), 240);
    if task.is_empty() || summary.progress.trim().is_empty() {
        return Err(AppError::new(
            "capture_error",
            "Daily summary did not contain a task and progress",
        ));
    }

    let primary_project: String = sqlx::query_scalar(
        "SELECT project FROM activity_evidence WHERE activity_date=? GROUP BY project HAVING COUNT(*) = (SELECT COUNT(*) FROM activity_evidence WHERE activity_date=?)",
    )
    .bind(date.to_string())
    .bind(date.to_string())
    .fetch_optional(pool)
    .await
    .ok()
    .flatten()
    .unwrap_or_else(|| "多项目".to_string());

    if let Some(id) = existing_id {
        sqlx::query(
            "UPDATE work_logs SET work_date=?, start_date=?, end_date=?, project=?, task=?, progress=?, result=?, blockers=?, hours=COALESCE(hours, 8.0), priority='medium', notes=?, origin='auto', auto_capture_date=?, manually_edited=0, git_commit_count=?, agent_session_count=?, pending_evidence_count=0, updated_at=? WHERE id=?",
        )
        .bind(date.to_string())
        .bind(date.to_string())
        .bind(date.to_string())
        .bind(&primary_project)
        .bind(task)
        .bind(summary.progress.trim())
        .bind(clean_text(summary.result.as_deref()))
        .bind(clean_text(summary.blockers.as_deref()))
        .bind(notes)
        .bind(date.to_string())
        .bind(git_commit_count)
        .bind(agent_session_count)
        .bind(&now)
        .bind(id)
        .execute(pool)
        .await?;
        return Ok(id);
    }
    Ok(sqlx::query(
        "INSERT INTO work_logs(work_date, start_date, end_date, project, task, progress, result, blockers, hours, priority, notes, origin, auto_capture_date, manually_edited, git_commit_count, agent_session_count, pending_evidence_count, created_at, updated_at) VALUES(?, ?, ?, ?, ?, ?, ?, ?, 8.0, 'medium', ?, 'auto', ?, 0, ?, ?, 0, ?, ?)",
    )
    .bind(date.to_string())
    .bind(date.to_string())
    .bind(date.to_string())
    .bind(&primary_project)
    .bind(task)
    .bind(summary.progress.trim())
    .bind(clean_text(summary.result.as_deref()))
    .bind(clean_text(summary.blockers.as_deref()))
    .bind(notes)
    .bind(date.to_string())
    .bind(git_commit_count)
    .bind(agent_session_count)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?
    .last_insert_rowid())
}

fn clean_text(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

async fn load_auto_work_log(pool: &SqlitePool, date: NaiveDate) -> AppResult<Option<WorkLog>> {
    Ok(sqlx::query_as::<_, WorkLog>(&format!(
        "SELECT {WORK_LOG_COLUMNS} FROM work_logs WHERE auto_capture_date=? LIMIT 1"
    ))
    .bind(date.to_string())
    .fetch_optional(pool)
    .await?)
}

async fn upsert_evidence(
    pool: &SqlitePool,
    date: NaiveDate,
    item: &CollectedEvidence,
) -> AppResult<()> {
    let now = now_string();
    sqlx::query(
        "INSERT INTO activity_evidence(activity_date, source_id, source_type, source_key, project, summary, occurred_at, metadata_json, created_at, updated_at) VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT(source_key) DO UPDATE SET activity_date=excluded.activity_date, source_id=excluded.source_id, source_type=excluded.source_type, project=excluded.project, summary=excluded.summary, occurred_at=excluded.occurred_at, metadata_json=excluded.metadata_json, updated_at=excluded.updated_at WHERE activity_evidence.activity_date<>excluded.activity_date OR activity_evidence.source_id<>excluded.source_id OR activity_evidence.source_type<>excluded.source_type OR activity_evidence.project<>excluded.project OR activity_evidence.summary<>excluded.summary OR activity_evidence.occurred_at<>excluded.occurred_at OR activity_evidence.metadata_json<>excluded.metadata_json",
    )
    .bind(date.to_string())
    .bind(item.source_id)
    .bind(&item.source_type)
    .bind(&item.source_key)
    .bind(&item.project)
    .bind(&item.summary)
    .bind(item.occurred_at.to_rfc3339())
    .bind(serde_json::to_string(&item.metadata)?)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;
    Ok(())
}

async fn prune_source_evidence(
    pool: &SqlitePool,
    source_id: i64,
    date: NaiveDate,
    current_keys: &HashSet<String>,
) -> AppResult<()> {
    let existing = sqlx::query_scalar::<_, String>(
        "SELECT source_key FROM activity_evidence WHERE source_id=? AND activity_date=?",
    )
    .bind(source_id)
    .bind(date.to_string())
    .fetch_all(pool)
    .await?;
    for source_key in existing {
        if !current_keys.contains(&source_key) {
            sqlx::query("DELETE FROM activity_evidence WHERE source_key=?")
                .bind(source_key)
                .execute(pool)
                .await?;
        }
    }
    Ok(())
}

async fn update_source_scan(
    pool: &SqlitePool,
    source_id: i64,
    error: Option<&str>,
) -> AppResult<()> {
    let now = now_string();
    sqlx::query(
        "UPDATE activity_sources SET last_scanned_at=?, last_error=?, updated_at=? WHERE id=?",
    )
    .bind(&now)
    .bind(error)
    .bind(&now)
    .bind(source_id)
    .execute(pool)
    .await?;
    Ok(())
}

async fn upsert_pending_run(pool: &SqlitePool, date: NaiveDate, started_at: &str) -> AppResult<()> {
    let now = now_string();
    sqlx::query(
        "INSERT INTO daily_capture_runs(capture_date, status, started_at, created_at, updated_at) VALUES(?, 'pending', ?, ?, ?) ON CONFLICT(capture_date) DO UPDATE SET status='pending', started_at=excluded.started_at, completed_at=NULL, updated_at=excluded.updated_at",
    )
    .bind(date.to_string())
    .bind(started_at)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn finish_run(
    pool: &SqlitePool,
    date: NaiveDate,
    status: &str,
    work_log_id: Option<i64>,
    used_llm: bool,
    source_count: i64,
    failed_source_count: i64,
    git_commit_count: i64,
    agent_session_count: i64,
    pending_evidence_count: i64,
    message: Option<&str>,
) -> AppResult<()> {
    let now = now_string();
    sqlx::query(
        "UPDATE daily_capture_runs SET status=?, work_log_id=?, used_llm=?, source_count=?, failed_source_count=?, git_commit_count=?, agent_session_count=?, pending_evidence_count=?, message=?, completed_at=?, updated_at=? WHERE capture_date=?",
    )
    .bind(status)
    .bind(work_log_id)
    .bind(used_llm)
    .bind(source_count)
    .bind(failed_source_count)
    .bind(git_commit_count)
    .bind(agent_session_count)
    .bind(pending_evidence_count)
    .bind(message)
    .bind(&now)
    .bind(&now)
    .bind(date.to_string())
    .execute(pool)
    .await?;
    Ok(())
}

async fn load_run(pool: &SqlitePool, date: NaiveDate) -> AppResult<DailyCaptureRun> {
    sqlx::query_as::<_, DailyCaptureRun>(
        "SELECT id, capture_date, status, work_log_id, used_llm, source_count, failed_source_count, git_commit_count, agent_session_count, pending_evidence_count, message, started_at, completed_at, created_at, updated_at FROM daily_capture_runs WHERE capture_date=?",
    )
    .bind(date.to_string())
    .fetch_one(pool)
    .await
    .map_err(Into::into)
}

async fn mark_capture_success(pool: &SqlitePool) -> AppResult<()> {
    let now = now_string();
    sqlx::query("UPDATE daily_capture_settings SET last_success_at=?, updated_at=? WHERE id=1")
        .bind(&now)
        .bind(&now)
        .execute(pool)
        .await?;
    Ok(())
}

async fn run_completed_since(pool: &SqlitePool, date: NaiveDate, scheduled_at: &str) -> bool {
    sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM daily_capture_runs WHERE capture_date=? AND completed_at IS NOT NULL AND datetime(completed_at) >= datetime(?))",
    )
    .bind(date.to_string())
    .bind(scheduled_at)
    .fetch_one(pool)
    .await
    .unwrap_or(false)
}

fn day_bounds(date: NaiveDate) -> AppResult<(DateTime<Utc>, DateTime<Utc>)> {
    let start = local_datetime(date, NaiveTime::MIN)?.with_timezone(&Utc);
    let end = local_datetime(date + Duration::days(1), NaiveTime::MIN)?.with_timezone(&Utc);
    Ok((start, end))
}

fn parse_time(value: &str) -> AppResult<NaiveTime> {
    NaiveTime::parse_from_str(value, "%H:%M:%S%.f")
        .or_else(|_| NaiveTime::parse_from_str(value, "%H:%M"))
        .map_err(|_| AppError::validation("run_time", "run_time must use HH:MM format"))
}

fn local_datetime(date: NaiveDate, time: NaiveTime) -> AppResult<DateTime<Tz>> {
    Shanghai
        .from_local_datetime(&date.and_time(time))
        .single()
        .ok_or_else(|| AppError::new("schedule_error", "Invalid local schedule time"))
}

fn next_run(value: &str, now: DateTime<Tz>) -> AppResult<DateTime<Tz>> {
    let time = parse_time(value)?;
    let today = local_datetime(now.date_naive(), time)?;
    if today > now {
        Ok(today)
    } else {
        local_datetime(now.date_naive() + Duration::days(1), time)
    }
}

fn truncate_chars(value: &str, limit: usize) -> String {
    let mut result = value.chars().take(limit).collect::<String>();
    if value.chars().count() > limit {
        result.push('…');
    }
    result
}

fn truncate_utf8_bytes(value: &str, limit: usize) -> String {
    if value.len() <= limit {
        return value.to_string();
    }
    let suffix = "…";
    let available = limit.saturating_sub(suffix.len());
    let mut result = String::new();
    for character in value.chars() {
        if result.len() + character.len_utf8() > available {
            break;
        }
        result.push(character);
    }
    if limit >= suffix.len() {
        result.push_str(suffix);
    }
    result
}

pub async fn compute_agent_breakdown(
    pool: &SqlitePool,
    monday: NaiveDate,
    sunday: NaiveDate,
) -> Vec<crate::models::AgentSessionStat> {
    let mut stats = Vec::new();
    let (start_utc, _) = match day_bounds(monday) {
        Ok(b) => b,
        Err(_) => return stats,
    };
    let (_, end_utc) = match day_bounds(sunday) {
        Ok(b) => b,
        Err(_) => return stats,
    };

    let monday_str = monday.format("%Y-%m-%d").to_string();
    let sunday_str = sunday.format("%Y-%m-%d").to_string();

    let sources: Vec<(i64, String, String, String)> = sqlx::query_as(
        "SELECT id, source_type, display_name, path FROM activity_sources WHERE source_type IN ('cursor', 'codex', 'antigravity') AND enabled=1 ORDER BY id",
    )
    .fetch_all(pool)
    .await
    .unwrap_or_default();

    let mut cursor_paths: Vec<PathBuf> = Vec::new();
    let mut codex_paths: Vec<PathBuf> = Vec::new();
    let mut antigravity_paths: Vec<PathBuf> = Vec::new();
    for (_, st, _, p) in &sources {
        let pb = PathBuf::from(p);
        match st.as_str() {
            "cursor" => {
                if !cursor_paths.contains(&pb) {
                    cursor_paths.push(pb);
                }
            }
            "codex" => {
                if !codex_paths.contains(&pb) {
                    codex_paths.push(pb);
                }
            }
            "antigravity" => {
                if !antigravity_paths.contains(&pb) {
                    antigravity_paths.push(pb);
                }
            }
            _ => {}
        }
    }

    // Strictly respect enabled activity_sources; do NOT fall back to default paths.

    // 1. Cursor
    if !cursor_paths.is_empty() {
        let evidence_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM activity_evidence WHERE source_type='cursor' AND (activity_date BETWEEN ? AND ?)",
        )
        .bind(&monday_str)
        .bind(&sunday_str)
        .fetch_one(pool)
        .await
        .unwrap_or(0);

        let ai_tracking_db = cursor_ai_tracking_db();
        let mut total_duration_sec: i64 = 0;
        let mut total_detected_sessions: usize = 0;
        for cp in &cursor_paths {
            let (duration_sec, detected_sessions) = compute_cursor_duration_with_options(
                cp,
                ai_tracking_db.as_deref(),
                start_utc,
                end_utc,
            )
            .await;
            total_duration_sec += duration_sec;
            total_detected_sessions += detected_sessions;
        }
        let final_count = evidence_count.max(total_detected_sessions as i64);
        let final_hours = if total_duration_sec > 0 {
            (total_duration_sec as f64 / 3600.0 * 10.0).round() / 10.0
        } else if final_count > 0 {
            ((final_count as f64 * 0.3) * 10.0).round() / 10.0
        } else {
            0.0
        };

        let formatted = format_hours_and_mins(final_hours, total_duration_sec);
        stats.push(crate::models::AgentSessionStat {
            agent: "Cursor".to_string(),
            session_count: final_count,
            duration_hours: final_hours,
            formatted_duration: formatted,
        });
    }

    // 2. Codex
    if !codex_paths.is_empty() {
        let evidence_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(DISTINCT COALESCE(NULLIF(json_extract(metadata_json, '$.session_id'), ''), source_key)) \
             FROM activity_evidence \
             WHERE source_type=? AND (activity_date BETWEEN ? AND ?)",
        )
        .bind("codex")
        .bind(&monday_str)
        .bind(&sunday_str)
        .fetch_one(pool)
        .await
        .unwrap_or(0);

        let mut total_duration_sec: i64 = 0;
        let mut total_detected_sessions: usize = 0;
        for cp in &codex_paths {
            let (duration_sec, detected_sessions) =
                compute_codex_duration(cp, monday, sunday).await;
            total_duration_sec += duration_sec;
            total_detected_sessions += detected_sessions;
        }
        let final_count = evidence_count.max(total_detected_sessions as i64);
        let final_hours = if total_duration_sec > 0 {
            (total_duration_sec as f64 / 3600.0 * 10.0).round() / 10.0
        } else if final_count > 0 {
            ((final_count as f64 * 0.3) * 10.0).round() / 10.0
        } else {
            0.0
        };

        let formatted = format_hours_and_mins(final_hours, total_duration_sec);
        stats.push(crate::models::AgentSessionStat {
            agent: "Codex".to_string(),
            session_count: final_count,
            duration_hours: final_hours,
            formatted_duration: formatted,
        });
    }

    // 3. Antigravity
    if !antigravity_paths.is_empty() {
        let evidence_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(DISTINCT COALESCE(NULLIF(json_extract(metadata_json, '$.session_id'), ''), source_key)) \
             FROM activity_evidence \
             WHERE source_type=? AND (activity_date BETWEEN ? AND ?)",
        )
        .bind("antigravity")
        .bind(&monday_str)
        .bind(&sunday_str)
        .fetch_one(pool)
        .await
        .unwrap_or(0);

        let mut total_duration_sec: i64 = 0;
        let mut total_detected_sessions: usize = 0;
        for ap in &antigravity_paths {
            let (duration_sec, detected_sessions) =
                compute_antigravity_duration(ap, monday, sunday).await;
            total_duration_sec += duration_sec;
            total_detected_sessions += detected_sessions;
        }
        let final_count = evidence_count.max(total_detected_sessions as i64);
        let final_hours = if total_duration_sec > 0 {
            (total_duration_sec as f64 / 3600.0 * 10.0).round() / 10.0
        } else if final_count > 0 {
            ((final_count as f64 * 0.3) * 10.0).round() / 10.0
        } else {
            0.0
        };

        let formatted = format_hours_and_mins(final_hours, total_duration_sec);
        stats.push(crate::models::AgentSessionStat {
            agent: "Antigravity".to_string(),
            session_count: final_count,
            duration_hours: final_hours,
            formatted_duration: formatted,
        });
    }

    stats
}

fn cluster_timestamps_duration(timestamps: &mut [DateTime<Utc>]) -> (i64, usize) {
    if timestamps.is_empty() {
        return (0, 0);
    }
    timestamps.sort();
    let mut total_sec: i64 = 0;
    let mut cur_start = timestamps[0];
    let mut cur_end = timestamps[0];
    let mut clusters = 1;

    for t in timestamps.iter().skip(1) {
        let gap = (*t - cur_end).num_seconds();
        if gap <= 15 * 60 {
            cur_end = *t;
        } else {
            let session_dur = (cur_end - cur_start).num_seconds().max(60) + 120;
            total_sec += session_dur;
            clusters += 1;
            cur_start = *t;
            cur_end = *t;
        }
    }
    total_sec += (cur_end - cur_start).num_seconds().max(60) + 120;
    (total_sec, clusters)
}

async fn compute_cursor_duration_with_options(
    cursor_dir: &Path,
    ai_tracking_db: Option<&Path>,
    start_utc: DateTime<Utc>,
    end_utc: DateTime<Utc>,
) -> (i64, usize) {
    let start_ms = start_utc.timestamp_millis();
    let end_ms = end_utc.timestamp_millis();
    let mut timestamps: Vec<DateTime<Utc>> = Vec::new();
    let mut session_ids: HashSet<String> = HashSet::new();

    // 1. Fast indexed query against ~/.cursor/ai-tracking/ai-code-tracking.db
    if let Some(db_path) = ai_tracking_db {
        if db_path.is_file() {
            let options = SqliteConnectOptions::new()
                .filename(db_path)
                .read_only(true)
                .busy_timeout(std::time::Duration::from_secs(3));
            if let Ok(mut conn) = SqliteConnection::connect_with(&options).await {
                let rows: Vec<(Option<String>, i64)> = sqlx::query_as(
                    "SELECT conversationId, createdAt FROM ai_code_hashes \
                     WHERE createdAt >= ? AND createdAt <= ? AND source = 'composer'",
                )
                .bind(start_ms)
                .bind(end_ms)
                .fetch_all(&mut conn)
                .await
                .unwrap_or_default();

                for (conv_id, ts_ms) in rows {
                    if let Some(id) = conv_id.filter(|s| !s.trim().is_empty()) {
                        session_ids.insert(id);
                    }
                    if let Some(dt) = timestamp_from_millis(ts_ms) {
                        timestamps.push(dt);
                    }
                }
            }
        }
    }

    // 2. Supplement with Molten sessions (captures non-edit planning/research sessions)
    for db_path in cursor_molten_dbs(cursor_dir) {
        let options = SqliteConnectOptions::new()
            .filename(&db_path)
            .read_only(true)
            .busy_timeout(std::time::Duration::from_secs(3));
        if let Ok(mut conn) = SqliteConnection::connect_with(&options).await {
            let rows: Vec<(String, i64, i64)> = sqlx::query_as(
                "SELECT s.session_id, s.updated_at, COUNT(t.turn) \
                 FROM sessions s \
                 LEFT JOIN turns t ON t.session = s.id \
                 WHERE s.side_chat = 0 AND (s.host = 'local' OR s.host = '') \
                   AND s.updated_at >= ? AND s.updated_at <= ? \
                 GROUP BY s.id",
            )
            .bind(start_ms)
            .bind(end_ms)
            .fetch_all(&mut conn)
            .await
            .unwrap_or_default();

            for (sid, updated_ms, turn_count) in rows {
                if sid.trim().is_empty() || turn_count == 0 {
                    continue;
                }
                let is_new = session_ids.insert(sid);
                if is_new {
                    if let Some(dt) = timestamp_from_millis(updated_ms) {
                        timestamps.push(dt);
                    }
                }
            }
        }
    }

    // 3. Supplement with Agent Host Daemon meta.json (excluding subagents)
    for host_dir in cursor_agent_host_dirs(cursor_dir) {
        let sessions_dir = host_dir.join("sessions");
        let Ok(entries) = fs::read_dir(&sessions_dir) else {
            continue;
        };
        let subagent_ids = cursor_agent_host_subagent_ids(&host_dir).await;
        for entry in entries.flatten() {
            let meta_path = entry.path().join("meta.json");
            if !meta_path.is_file() {
                continue;
            }
            let Ok(raw) = fs::read_to_string(&meta_path) else {
                continue;
            };
            let Ok(meta) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            let Some(sid) = meta.get("sessionId").and_then(Value::as_str) else {
                continue;
            };
            if subagent_ids.contains(sid) {
                continue;
            }
            let updated_ms = meta.get("updatedAtMs").and_then(Value::as_i64).unwrap_or(0);
            let created_ms = meta.get("createdAtMs").and_then(Value::as_i64).unwrap_or(0);
            let in_range_ms = if updated_ms >= start_ms && updated_ms <= end_ms {
                Some(updated_ms)
            } else if created_ms >= start_ms && created_ms <= end_ms {
                Some(created_ms)
            } else {
                None
            };
            if let Some(ts_ms) = in_range_ms {
                let is_new = session_ids.insert(sid.to_string());
                if is_new {
                    if let Some(dt) = timestamp_from_millis(ts_ms) {
                        timestamps.push(dt);
                    }
                }
            }
        }
    }

    // 4. Legacy fallback: bounded composerHeaders query only (never full-scan cursorDiskKV!)
    if session_ids.is_empty() && timestamps.is_empty() {
        for db_path in cursor_global_dbs(cursor_dir) {
            let options = SqliteConnectOptions::new()
                .filename(&db_path)
                .read_only(true)
                .busy_timeout(std::time::Duration::from_secs(3));
            if let Ok(mut conn) = SqliteConnection::connect_with(&options).await {
                let has_headers = sqlx::query_scalar::<_, i64>(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='composerHeaders'",
                )
                .fetch_one(&mut conn)
                .await
                .unwrap_or(0);
                if has_headers == 0 {
                    continue;
                }
                let rows: Vec<(String, Option<i64>, Option<i64>)> = sqlx::query_as(
                    "SELECT composerId, createdAt, lastUpdatedAt FROM composerHeaders \
                     WHERE (isSubagent IS NULL OR isSubagent = 0) \
                       AND ((lastUpdatedAt >= ? AND lastUpdatedAt <= ?) OR (createdAt >= ? AND createdAt <= ?))",
                )
                .bind(start_ms)
                .bind(end_ms)
                .bind(start_ms)
                .bind(end_ms)
                .fetch_all(&mut conn)
                .await
                .unwrap_or_default();

                for (cid, created_opt, updated_opt) in rows {
                    session_ids.insert(cid);
                    if let Some(ts) = updated_opt.filter(|t| *t >= start_ms && *t <= end_ms) {
                        if let Some(dt) = timestamp_from_millis(ts) {
                            timestamps.push(dt);
                        }
                    } else if let Some(ts) = created_opt.filter(|t| *t >= start_ms && *t <= end_ms) {
                        if let Some(dt) = timestamp_from_millis(ts) {
                            timestamps.push(dt);
                        }
                    }
                }
            }
        }
    }

    let (total_sec, clusters) = cluster_timestamps_duration(&mut timestamps);
    let detected_sessions = session_ids.len().max(clusters);
    (total_sec, detected_sessions)
}

async fn compute_codex_duration(
    codex_dir: &Path,
    monday: NaiveDate,
    sunday: NaiveDate,
) -> (i64, usize) {
    let (start_utc, _) = match day_bounds(monday) {
        Ok(b) => b,
        Err(_) => return (0, 0),
    };
    let (_, end_utc) = match day_bounds(sunday) {
        Ok(b) => b,
        Err(_) => return (0, 0),
    };
    let state_dbs = codex_state_dbs(codex_dir);
    let history_dbs = codex_history_dbs(codex_dir);
    let session_roots = codex_session_roots(codex_dir);
    compute_codex_duration_with_options(
        &state_dbs,
        &history_dbs,
        &session_roots,
        start_utc,
        end_utc,
    )
    .await
}

async fn compute_codex_duration_with_options(
    state_dbs: &[PathBuf],
    history_dbs: &[PathBuf],
    session_roots: &[PathBuf],
    start_utc: DateTime<Utc>,
    end_utc: DateTime<Utc>,
) -> (i64, usize) {
    let start_sec = start_utc.timestamp();
    let end_sec = end_utc.timestamp();
    let start_ms = start_utc.timestamp_millis();
    let end_ms = end_utc.timestamp_millis();

    let (_, subagent_thread_ids) = load_codex_threads(state_dbs).await;
    let mut sqlite_covered_threads: HashSet<String> = HashSet::new();
    let mut timestamps: Vec<DateTime<Utc>> = Vec::new();
    let mut session_ids: HashSet<String> = HashSet::new();

    // Layer 1: SQLite thread_turns / thread_items
    for db_path in history_dbs {
        let options = SqliteConnectOptions::new()
            .filename(db_path)
            .read_only(true)
            .busy_timeout(std::time::Duration::from_secs(5));
        let mut conn = match SqliteConnection::connect_with(&options).await {
            Ok(c) => c,
            Err(_) => continue,
        };
        if !sqlite_table_exists(&mut conn, "thread_turns").await {
            continue;
        }
        let covered: Vec<(String,)> =
            sqlx::query_as("SELECT DISTINCT thread_id FROM thread_turns")
                .fetch_all(&mut conn)
                .await
                .unwrap_or_default();
        for (tid,) in covered {
            if !tid.trim().is_empty() {
                sqlite_covered_threads.insert(tid);
            }
        }

        let turn_rows = sqlx::query(
            "SELECT thread_id, started_at, completed_at FROM thread_turns \
             WHERE ((started_at >= ? AND started_at <= ?) OR (started_at >= ? AND started_at <= ?) \
                    OR (completed_at >= ? AND completed_at <= ?) OR (completed_at >= ? AND completed_at <= ?))",
        )
        .bind(start_sec)
        .bind(end_sec)
        .bind(start_ms)
        .bind(end_ms)
        .bind(start_sec)
        .bind(end_sec)
        .bind(start_ms)
        .bind(end_ms)
        .fetch_all(&mut conn)
        .await
        .unwrap_or_default();

        for row in turn_rows {
            let Ok(thread_id) = row.try_get::<String, _>("thread_id") else {
                continue;
            };
            if thread_id.trim().is_empty() || subagent_thread_ids.contains(&thread_id) {
                continue;
            }
            let mut matched = false;
            for col in ["started_at", "completed_at"] {
                if let Some(raw) = row.try_get::<Option<i64>, _>(col).ok().flatten() {
                    if let Some(dt) = timestamp_from_millis(raw) {
                        if dt >= start_utc && dt <= end_utc {
                            timestamps.push(dt);
                            matched = true;
                        }
                    }
                }
            }
            if matched {
                session_ids.insert(thread_id);
            }
        }

        if sqlite_table_exists(&mut conn, "thread_items").await {
            let item_rows = sqlx::query(
                "SELECT thread_id, created_at_ms FROM thread_items \
                 WHERE created_at_ms >= ? AND created_at_ms <= ?",
            )
            .bind(start_ms)
            .bind(end_ms)
            .fetch_all(&mut conn)
            .await
            .unwrap_or_default();

            for row in item_rows {
                let Ok(thread_id) = row.try_get::<String, _>("thread_id") else {
                    continue;
                };
                if thread_id.trim().is_empty() || subagent_thread_ids.contains(&thread_id) {
                    continue;
                }
                if let Some(ts_ms) = row.try_get::<Option<i64>, _>("created_at_ms").ok().flatten()
                {
                    if let Some(dt) = timestamp_from_millis(ts_ms) {
                        if dt >= start_utc && dt <= end_utc {
                            timestamps.push(dt);
                            session_ids.insert(thread_id);
                        }
                    }
                }
            }
        }
    }

    // Layer 2: JSONL fallback for threads not covered by SQLite
    let mut files = Vec::new();
    for root in session_roots {
        let _ = collect_files(&root, "jsonl", &mut files);
    }

    for file in files {
        if let Ok(metadata) = fs::metadata(&file) {
            if let Ok(modified) = metadata.modified() {
                let m_utc = DateTime::<Utc>::from(modified);
                if m_utc < start_utc - Duration::days(1) {
                    continue;
                }
            }
        }
        let Ok(f) = fs::File::open(&file) else {
            continue;
        };
        let reader = BufReader::new(f);
        let mut session_id = file
            .file_stem()
            .and_then(|value| value.to_str())
            .unwrap_or("session")
            .to_string();
        let mut is_excluded = false;
        let mut file_timestamps: Vec<DateTime<Utc>> = Vec::new();
        for line in reader.lines() {
            let Ok(l) = line else { continue };
            let Ok(v) = serde_json::from_str::<Value>(&l) else {
                continue;
            };
            if is_codex_auto_review_model(&v) {
                is_excluded = true;
                break;
            }
            let record_type = v.get("type").and_then(Value::as_str).unwrap_or_default();
            let payload = v.get("payload").unwrap_or(&Value::Null);
            if record_type == "session_meta" {
                if payload
                    .get("source")
                    .is_some_and(is_codex_subagent_source_value)
                {
                    is_excluded = true;
                    break;
                }
                if let Some(val) = payload
                    .get("session_id")
                    .or_else(|| payload.get("id"))
                    .and_then(Value::as_str)
                {
                    session_id = val.to_string();
                }
                if subagent_thread_ids.contains(&session_id)
                    || sqlite_covered_threads.contains(&session_id)
                {
                    is_excluded = true;
                    break;
                }
                continue;
            }
            if record_type == "event_msg"
                && payload.get("type").and_then(Value::as_str) == Some("task_started")
            {
                if let Some(trigger) = codex_record_turn_trigger(&v) {
                    if trigger.eq_ignore_ascii_case("guardian_review") {
                        is_excluded = true;
                        break;
                    }
                }
                continue;
            }
            if !is_codex_interactive_event(&v) {
                continue;
            }
            if let Some(ts) = record_timestamp(&v) {
                if ts >= start_utc && ts <= end_utc {
                    file_timestamps.push(ts);
                }
            }
        }
        if !is_excluded
            && !file_timestamps.is_empty()
            && !subagent_thread_ids.contains(&session_id)
            && !sqlite_covered_threads.contains(&session_id)
        {
            session_ids.insert(session_id);
            timestamps.extend(file_timestamps);
        }
    }

    let (total_sec, clusters) = cluster_timestamps_duration(&mut timestamps);
    (total_sec, session_ids.len().max(clusters))
}

async fn compute_antigravity_duration(
    antigravity_dir: &Path,
    monday: NaiveDate,
    sunday: NaiveDate,
) -> (i64, usize) {
    let (start_utc, _) = match day_bounds(monday) {
        Ok(b) => b,
        Err(_) => return (0, 0),
    };
    let (_, end_utc) = match day_bounds(sunday) {
        Ok(b) => b,
        Err(_) => return (0, 0),
    };
    let summary_dbs = antigravity_summary_dbs(antigravity_dir);
    let brain_dirs = antigravity_brain_dirs(antigravity_dir);
    compute_antigravity_duration_with_options(&summary_dbs, &brain_dirs, start_utc, end_utc).await
}

async fn compute_antigravity_duration_with_options(
    summary_dbs: &[PathBuf],
    brain_dirs: &[PathBuf],
    start_utc: DateTime<Utc>,
    end_utc: DateTime<Utc>,
) -> (i64, usize) {
    let prune_cutoff = start_utc - Duration::days(1);
    let summaries = load_antigravity_summaries(summary_dbs).await;
    let mut timestamps: Vec<DateTime<Utc>> = Vec::new();
    let mut session_ids: HashSet<String> = HashSet::new();

    for row in summaries {
        if let Some(lm) = row.last_modified_time {
            if lm < prune_cutoff {
                continue;
            }
        }
        if let Some(transcript_path) = find_antigravity_transcript(brain_dirs, &row.conversation_id)
        {
            if let Ok(modified) =
                fs::metadata(&transcript_path).and_then(|metadata| metadata.modified())
            {
                if DateTime::<Utc>::from(modified) < prune_cutoff {
                    continue;
                }
            }
            let Ok(file) = fs::File::open(&transcript_path) else {
                continue;
            };
            let reader = BufReader::new(file);
            let mut matched = false;
            for line in reader.lines() {
                let Ok(line) = line else { continue };
                let Ok(val) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                let step_type = val.get("type").and_then(Value::as_str).unwrap_or_default();
                if step_type != "USER_INPUT" && step_type != "PLANNER_RESPONSE" {
                    continue;
                }
                if let Some(ts) = val
                    .get("created_at")
                    .and_then(Value::as_str)
                    .and_then(parse_antigravity_datetime)
                {
                    if ts >= start_utc && ts <= end_utc {
                        timestamps.push(ts);
                        matched = true;
                    }
                }
            }
            if matched {
                session_ids.insert(row.conversation_id);
            }
        } else if let Some(lm) = row.last_modified_time {
            if lm >= start_utc && lm <= end_utc {
                session_ids.insert(row.conversation_id);
                timestamps.push(lm);
                if let Some(lu) = row.last_user_input_time {
                    if lu >= start_utc && lu <= end_utc {
                        timestamps.push(lu);
                    }
                }
            }
        }
    }

    let (total_sec, clusters) = cluster_timestamps_duration(&mut timestamps);
    (total_sec, session_ids.len().max(clusters))
}

fn format_hours_and_mins(hours: f64, seconds: i64) -> String {
    if seconds >= 3600 {
        let h = seconds / 3600;
        let m = (seconds % 3600) / 60;
        if m > 0 {
            format!("{h}小时{m}分")
        } else {
            format!("{h}小时")
        }
    } else if seconds >= 60 {
        let m = seconds / 60;
        format!("{m}分钟")
    } else if hours > 0.0 {
        format!("{hours:.1}h")
    } else {
        "0h".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use crate::secrets::SecretStore;

    fn test_directory(label: &str) -> PathBuf {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "worklog-activity-{label}-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn run_git(path: &Path, args: &[&str], date: Option<&str>) -> String {
        let mut command = Command::new("git");
        command.args(["-C"]).arg(path).args(args);
        if let Some(date) = date {
            command.env("GIT_AUTHOR_DATE", date);
            command.env("GIT_COMMITTER_DATE", date);
        }
        let output = command.output().unwrap();
        assert!(
            output.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    fn commit_file(path: &Path, file: &str, content: &str, message: &str, date: &str) {
        fs::write(path.join(file), content).unwrap();
        run_git(path, &["add", "--", file], None);
        run_git(path, &["commit", "-m", message], Some(date));
    }

    #[test]
    fn truncates_agent_summaries() {
        let value = "中".repeat(MAX_SUMMARY_BYTES);
        let truncated = truncate_utf8_bytes(&value, MAX_SUMMARY_BYTES);
        assert!(truncated.len() <= MAX_SUMMARY_BYTES);
        assert!(truncated.ends_with('…'));
    }

    #[test]
    fn finds_cursor_workspace_roots() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("worklog-cursor-{unique}"));
        fs::create_dir_all(root.join("User/workspaceStorage")).unwrap();
        assert_eq!(cursor_workspace_roots(&root).len(), 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn groups_rule_fallback_by_project() {
        let evidence = vec![ActivityEvidence {
            id: 1,
            activity_date: "2026-09-17".into(),
            source_id: 1,
            source_type: "git".into(),
            source_key: "git:test".into(),
            project: "Worklog".into(),
            summary: "完成自动采集".into(),
            occurred_at: "2026-09-17T10:00:00Z".into(),
            metadata_json: "{}".into(),
            created_at: "2026-09-17T10:00:00Z".into(),
            updated_at: "2026-09-17T10:00:00Z".into(),
        }];
        let summary = fallback_summary(NaiveDate::from_ymd_opt(2026, 9, 17).unwrap(), &evidence);
        assert!(summary.progress.contains("完成自动采集"));
        assert!(summary.task.contains("研发"));
    }

    #[test]
    fn caps_llm_evidence_in_utf8_bytes() {
        let evidence = (0..20)
            .map(|id| ActivityEvidence {
                id,
                activity_date: "2026-09-17".into(),
                source_id: 1,
                source_type: "codex".into(),
                source_key: format!("codex:{id}"),
                project: "Worklog".into(),
                summary: "中".repeat(MAX_SUMMARY_BYTES),
                occurred_at: "2026-09-17T10:00:00Z".into(),
                metadata_json: "{}".into(),
                created_at: "2026-09-17T10:00:00Z".into(),
                updated_at: "2026-09-17T10:00:00Z".into(),
            })
            .collect::<Vec<_>>();
        let prompt = evidence_prompt(&evidence);
        assert!(prompt.len() <= MAX_LLM_INPUT_BYTES);
        assert!(prompt.is_char_boundary(prompt.len()));
    }

    #[test]
    fn computes_seven_day_catchup_window_before_daily_run() {
        let now = Shanghai
            .with_ymd_and_hms(2026, 9, 17, 17, 30, 0)
            .single()
            .unwrap();
        let dates = catchup_dates(now, NaiveTime::from_hms_opt(18, 0, 0).unwrap(), 7);
        assert_eq!(dates.len(), 7);
        assert_eq!(dates[0], NaiveDate::from_ymd_opt(2026, 9, 10).unwrap());
        assert_eq!(dates[6], NaiveDate::from_ymd_opt(2026, 9, 16).unwrap());
    }

    #[test]
    fn collects_only_current_author_git_commits_across_branches() {
        let repository = test_directory("git 中文 path");
        run_git(&repository, &["init"], None);
        run_git(&repository, &["config", "user.name", "Test User"], None);
        run_git(
            &repository,
            &["config", "user.email", "me@example.com"],
            None,
        );
        run_git(&repository, &["config", "commit.gpgsign", "false"], None);
        run_git(&repository, &["checkout", "-b", "main"], None);
        commit_file(
            &repository,
            "initial.txt",
            "base\n",
            "initial",
            "2026-09-16T10:00:00+08:00",
        );
        run_git(&repository, &["checkout", "-b", "feature"], None);
        commit_file(
            &repository,
            "中文 文件.txt",
            "完成\n",
            "完成跨分支功能",
            "2026-09-17T10:00:00+08:00",
        );
        run_git(&repository, &["checkout", "main"], None);
        fs::write(repository.join("other.txt"), "other\n").unwrap();
        run_git(&repository, &["add", "--", "other.txt"], None);
        run_git(
            &repository,
            &[
                "commit",
                "--author=Other User <other@example.com>",
                "-m",
                "其他作者提交",
            ],
            Some("2026-09-17T11:00:00+08:00"),
        );
        commit_file(
            &repository,
            "next-day.txt",
            "later\n",
            "次日边界",
            "2026-09-18T00:00:00+08:00",
        );

        let source = ActivitySource {
            id: 1,
            source_type: "git".into(),
            path: repository.to_string_lossy().to_string(),
            display_name: "Git 测试".into(),
            enabled: true,
            discovered: false,
            last_scanned_at: None,
            last_error: None,
            created_at: String::new(),
            updated_at: String::new(),
        };
        let evidence = collect_git(&source, NaiveDate::from_ymd_opt(2026, 9, 17).unwrap()).unwrap();
        assert_eq!(evidence.len(), 1);
        assert!(evidence[0].summary.contains("完成跨分支功能"));
        assert!(evidence[0].summary.contains("中文 文件.txt"));
        assert_eq!(evidence[0].metadata["files_changed"], 1);
        assert_eq!(evidence[0].metadata["lines_added"], 1);
        fs::remove_dir_all(repository).unwrap();
    }

    #[test]
    fn git_collects_across_multi_repo_workspace() {
        let workspace = test_directory("git-workspace");
        let repo_a = workspace.join("biz-a");
        let repo_b = workspace.join("biz-b");
        fs::create_dir_all(&repo_a).unwrap();
        fs::create_dir_all(&repo_b).unwrap();

        for (repo, file, msg) in [
            (&repo_a, "a.txt", "feat: 完成组件A开发"),
            (&repo_b, "b.txt", "fix: 修复组件B边界异常"),
        ] {
            run_git(repo, &["init"], None);
            run_git(repo, &["config", "user.name", "Test User"], None);
            run_git(repo, &["config", "user.email", "me@example.com"], None);
            run_git(repo, &["config", "commit.gpgsign", "false"], None);
            run_git(repo, &["checkout", "-b", "main"], None);
            commit_file(repo, file, "content\n", msg, "2026-09-17T10:00:00+08:00");
        }

        let source = ActivitySource {
            id: 1,
            source_type: "git".into(),
            path: workspace.to_string_lossy().to_string(),
            display_name: "多仓库工作区".into(),
            enabled: true,
            discovered: false,
            last_scanned_at: None,
            last_error: None,
            created_at: String::new(),
            updated_at: String::new(),
        };

        let evidence = collect_git(&source, NaiveDate::from_ymd_opt(2026, 9, 17).unwrap()).unwrap();
        assert_eq!(evidence.len(), 2);
        assert!(evidence.iter().all(|e| e.project == "多仓库工作区"));
        assert!(evidence
            .iter()
            .any(|e| e.summary.contains("[biz-a] feat: 完成组件A开发")));
        assert!(evidence
            .iter()
            .any(|e| e.summary.contains("[biz-b] fix: 修复组件B边界异常")));

        fs::remove_dir_all(workspace).unwrap();
    }

    #[tokio::test]
    async fn codex_requires_task_complete_and_only_keeps_final_answer() {
        let root = test_directory("codex");
        let sessions = root.join("sessions/2026/09/17");
        fs::create_dir_all(&sessions).unwrap();
        let records = [
            json!({"timestamp":"2026-09-17T01:59:00Z","type":"session_meta","payload":{"id":"session-1","cwd":"/workspace/project"}}),
            json!({"timestamp":"2026-09-17T02:00:00Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"text":"不应采集的用户提示"}]}}),
            json!({"timestamp":"2026-09-17T02:01:00Z","type":"response_item","payload":{"type":"message","role":"assistant","phase":"final_answer","content":[{"text":"已完成自动采集功能"}]}}),
            json!({"timestamp":"2026-09-17T02:02:00Z","type":"event_msg","payload":{"type":"task_complete"}}),
            json!({"timestamp":"2026-09-17T03:00:00Z","type":"response_item","payload":{"type":"message","role":"assistant","phase":"final_answer","content":[{"text":"尚未完成的内容"}]}}),
        ];
        let mut content = records
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n");
        content.push_str("\n{broken json}\n");
        fs::write(sessions.join("session-1.jsonl"), content).unwrap();
        let source = ActivitySource {
            id: 2,
            source_type: "codex".into(),
            path: root.to_string_lossy().to_string(),
            display_name: "Codex".into(),
            enabled: true,
            discovered: true,
            last_scanned_at: None,
            last_error: None,
            created_at: String::new(),
            updated_at: String::new(),
        };
        let evidence = collect_codex(&source, NaiveDate::from_ymd_opt(2026, 9, 17).unwrap(), &[])
            .await
            .unwrap();
        assert_eq!(evidence.len(), 1);
        assert_eq!(evidence[0].summary, "已完成自动采集功能");
        assert!(!evidence[0].summary.contains("用户提示"));
        assert_eq!(evidence[0].source_key, "codex:session-1:1789610520000");
        assert_eq!(evidence[0].metadata["source"], "jsonl");
        assert_eq!(evidence[0].metadata["session_id"], "session-1");
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn cursor_skips_drafts_and_reads_completion_statistics() {
        let root = test_directory("cursor");
        let workspace_root = root.join("User/workspaceStorage/workspace-a");
        let project = root.join("project");
        fs::create_dir_all(&workspace_root).unwrap();
        fs::create_dir_all(&project).unwrap();
        fs::write(
            workspace_root.join("workspace.json"),
            json!({"folder": url::Url::from_directory_path(&project).unwrap().to_string()})
                .to_string(),
        )
        .unwrap();
        let database_path = workspace_root.join("state.vscdb");
        let options = SqliteConnectOptions::new()
            .filename(&database_path)
            .create_if_missing(true);
        let mut connection = SqliteConnection::connect_with(&options).await.unwrap();
        sqlx::query("CREATE TABLE ItemTable(key TEXT PRIMARY KEY, value TEXT NOT NULL)")
            .execute(&mut connection)
            .await
            .unwrap();
        let data = json!({"allComposers":[
            {"composerId":"done","name":"实现采集器","summary":"支持 SQLite 固件","isDraft":false,"lastUpdatedAt":1789610400000_i64,"filesChangedCount":3,"totalLinesAdded":42,"totalLinesRemoved":7},
            {"composerId":"draft","name":"草稿","isDraft":true,"lastUpdatedAt":1789610400000_i64},
            {"composerId":"next-day","name":"边界外","isDraft":false,"lastUpdatedAt":1789660800000_i64}
        ]});
        sqlx::query("INSERT INTO ItemTable(key, value) VALUES('composer.composerData', ?)")
            .bind(data.to_string())
            .execute(&mut connection)
            .await
            .unwrap();
        connection.close().await.unwrap();
        let source = ActivitySource {
            id: 3,
            source_type: "cursor".into(),
            path: root.to_string_lossy().to_string(),
            display_name: "Cursor".into(),
            enabled: true,
            discovered: true,
            last_scanned_at: None,
            last_error: None,
            created_at: String::new(),
            updated_at: String::new(),
        };
        let evidence = collect_cursor(
            &source,
            NaiveDate::from_ymd_opt(2026, 9, 17).unwrap(),
            &[(project, "Cursor 项目".into())],
        )
        .await
        .unwrap();
        assert_eq!(evidence.len(), 1);
        assert_eq!(evidence[0].project, "Cursor 项目");
        assert!(evidence[0].summary.contains("+42/-7"));
        assert_eq!(evidence[0].source_key, "cursor:done");
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn cursor_collects_from_composer_headers_and_resolves_workspace() {
        let root = test_directory("cursor-global");
        let global_storage = root.join("User/globalStorage");
        let workspace_storage = root.join("User/workspaceStorage/workspace-hash");
        let project_dir = root.join("project-b");
        fs::create_dir_all(&global_storage).unwrap();
        fs::create_dir_all(&workspace_storage).unwrap();
        fs::create_dir_all(&project_dir).unwrap();

        fs::write(
            workspace_storage.join("workspace.json"),
            json!({"folder": url::Url::from_directory_path(&project_dir).unwrap().to_string()})
                .to_string(),
        )
        .unwrap();

        let database_path = global_storage.join("state.vscdb");
        let options = SqliteConnectOptions::new()
            .filename(&database_path)
            .create_if_missing(true);
        let mut connection = SqliteConnection::connect_with(&options).await.unwrap();

        sqlx::query(
            "CREATE TABLE composerHeaders (
                composerId TEXT PRIMARY KEY,
                workspaceId TEXT,
                createdAt INTEGER,
                lastUpdatedAt INTEGER,
                isArchived INTEGER,
                isSubagent INTEGER,
                recency INTEGER,
                checkpointAt INTEGER,
                value TEXT,
                subagentTypeName TEXT
            )",
        )
        .execute(&mut connection)
        .await
        .unwrap();

        // 1. Valid completed session with workspaceId mapping
        let val1 = json!({
            "composerId": "comp-1",
            "name": "重构 Cursor 采集",
            "subtitle": "支持 composerHeaders 表",
            "isDraft": false,
            "hasBlockingPendingActions": false,
            "lastUpdatedAt": 1789610400000_i64,
            "filesChangedCount": 5,
            "totalLinesAdded": 120,
            "totalLinesRemoved": 15,
            "workspaceIdentifier": {"id": "workspace-hash"}
        });
        sqlx::query(
            "INSERT INTO composerHeaders (composerId, workspaceId, createdAt, lastUpdatedAt, isArchived, isSubagent, value)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind("comp-1")
        .bind("workspace-hash")
        .bind(1789610400000_i64)
        .bind(1789610400000_i64)
        .bind(0)
        .bind(0)
        .bind(val1.to_string())
        .execute(&mut connection)
        .await
        .unwrap();

        // 2. Draft session (should be skipped)
        let val2 = json!({
            "composerId": "comp-draft",
            "name": "草稿任务",
            "isDraft": true,
            "lastUpdatedAt": 1789610400000_i64
        });
        sqlx::query(
            "INSERT INTO composerHeaders (composerId, workspaceId, createdAt, lastUpdatedAt, isArchived, isSubagent, value)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind("comp-draft")
        .bind("workspace-hash")
        .bind(1789610400000_i64)
        .bind(1789610400000_i64)
        .bind(0)
        .bind(0)
        .bind(val2.to_string())
        .execute(&mut connection)
        .await
        .unwrap();

        // 3. Subagent session (should be skipped)
        let val3 = json!({
            "composerId": "comp-subagent",
            "name": "内部探索子任务",
            "isDraft": false,
            "lastUpdatedAt": 1789610400000_i64,
            "isSubagent": true
        });
        sqlx::query(
            "INSERT INTO composerHeaders (composerId, workspaceId, createdAt, lastUpdatedAt, isArchived, isSubagent, value)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind("comp-subagent")
        .bind("workspace-hash")
        .bind(1789610400000_i64)
        .bind(1789610400000_i64)
        .bind(0)
        .bind(1)
        .bind(val3.to_string())
        .execute(&mut connection)
        .await
        .unwrap();

        // 4. Session with direct workspaceIdentifier fsPath
        let project_c = root.join("project-c");
        fs::create_dir_all(&project_c).unwrap();
        let val4 = json!({
            "composerId": "comp-direct",
            "name": "直接指定路径会话",
            "isDraft": false,
            "lastUpdatedAt": 1789610500000_i64,
            "filesChangedCount": 2,
            "totalLinesAdded": 30,
            "totalLinesRemoved": 5,
            "workspaceIdentifier": {
                "uri": {"fsPath": project_c.to_string_lossy().to_string()}
            }
        });
        sqlx::query(
            "INSERT INTO composerHeaders (composerId, workspaceId, createdAt, lastUpdatedAt, isArchived, isSubagent, value)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind("comp-direct")
        .bind("workspace-direct")
        .bind(1789610500000_i64)
        .bind(1789610500000_i64)
        .bind(0)
        .bind(0)
        .bind(val4.to_string())
        .execute(&mut connection)
        .await
        .unwrap();

        // 5. Agent session with no line stats but with Edited subtitle
        let val5 = json!({
            "composerId": "comp-agent",
            "name": "Phase S5 task completion",
            "subtitle": "Edited T4.10.md, v1.0.md",
            "isDraft": false,
            "lastUpdatedAt": 1789610600000_i64,
            "totalLinesAdded": 0,
            "totalLinesRemoved": 0,
            "workspaceIdentifier": {
                "uri": {"fsPath": project_c.to_string_lossy().to_string()}
            }
        });
        sqlx::query(
            "INSERT INTO composerHeaders (composerId, workspaceId, createdAt, lastUpdatedAt, isArchived, isSubagent, value)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind("comp-agent")
        .bind("workspace-agent")
        .bind(1789610600000_i64)
        .bind(1789610600000_i64)
        .bind(0)
        .bind(0)
        .bind(val5.to_string())
        .execute(&mut connection)
        .await
        .unwrap();

        // 6. Read-only session with Read subtitle (should be skipped)
        let val6 = json!({
            "composerId": "comp-read-only",
            "name": "探索会话",
            "subtitle": "Read a.txt, b.txt",
            "isDraft": false,
            "lastUpdatedAt": 1789610700000_i64,
            "totalLinesAdded": 0,
            "totalLinesRemoved": 0,
            "workspaceIdentifier": {
                "uri": {"fsPath": project_c.to_string_lossy().to_string()}
            }
        });
        sqlx::query(
            "INSERT INTO composerHeaders (composerId, workspaceId, createdAt, lastUpdatedAt, isArchived, isSubagent, value)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind("comp-read-only")
        .bind("workspace-read")
        .bind(1789610700000_i64)
        .bind(1789610700000_i64)
        .bind(0)
        .bind(0)
        .bind(val6.to_string())
        .execute(&mut connection)
        .await
        .unwrap();

        connection.close().await.unwrap();

        let source = ActivitySource {
            id: 10,
            source_type: "cursor".into(),
            path: root.join("User").to_string_lossy().to_string(),
            display_name: "Cursor".into(),
            enabled: true,
            discovered: true,
            last_scanned_at: None,
            last_error: None,
            created_at: String::new(),
            updated_at: String::new(),
        };

        let evidence = collect_cursor(
            &source,
            NaiveDate::from_ymd_opt(2026, 9, 17).unwrap(),
            &[
                (project_dir, "Project B".into()),
                (project_c, "Project C".into()),
            ],
        )
        .await
        .unwrap();

        assert_eq!(evidence.len(), 3);
        assert_eq!(evidence[0].source_key, "cursor:comp-1");
        assert_eq!(evidence[0].project, "Project B");
        assert!(evidence[0].summary.contains("+120/-15"));
        assert_eq!(evidence[1].source_key, "cursor:comp-direct");
        assert_eq!(evidence[1].project, "Project C");
        assert!(evidence[1].summary.contains("+30/-5"));
        assert_eq!(evidence[2].source_key, "cursor:comp-agent");
        assert_eq!(evidence[2].project, "Project C");
        assert_eq!(
            evidence[2].summary,
            "Phase S5 task completion（涉及 2 个文件变更）"
        );
        assert_eq!(
            evidence[2]
                .metadata
                .get("files_changed")
                .and_then(Value::as_i64),
            Some(2)
        );

        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn capture_is_idempotent_and_protects_manually_edited_logs() {
        let root = test_directory("capture");
        let database = Database::open_for_test(root.join("data"), None)
            .await
            .unwrap();
        let codex = root.join("codex");
        let sessions = codex.join("sessions/2026/09/17");
        fs::create_dir_all(&sessions).unwrap();
        let write_session = |name: &str, session_id: &str, minute: u32, summary: &str| {
            let records = [
                json!({"timestamp":format!("2026-09-17T02:{minute:02}:00Z"),"type":"session_meta","payload":{"id":session_id,"cwd":"/workspace/project"}}),
                json!({"timestamp":format!("2026-09-17T02:{:02}:10Z", minute),"type":"event_msg","payload":{"type":"task_complete","last_agent_message":summary}}),
            ];
            fs::write(
                sessions.join(name),
                records
                    .iter()
                    .map(Value::to_string)
                    .collect::<Vec<_>>()
                    .join("\n"),
            )
            .unwrap();
        };
        write_session("one.jsonl", "session-one", 10, "完成第一项");
        let now = now_string();
        sqlx::query(
            "INSERT INTO activity_sources(source_type, path, display_name, enabled, discovered, created_at, updated_at) VALUES('codex', ?, 'Codex', 1, 0, ?, ?)",
        )
        .bind(codex.to_string_lossy().to_string())
        .bind(&now)
        .bind(&now)
        .execute(&database.pool)
        .await
        .unwrap();
        let date = NaiveDate::from_ymd_opt(2026, 9, 17).unwrap();
        let secrets = SecretStore::memory();
        let capture_lock = Arc::new(Mutex::new(()));

        let first = run_capture(&database.pool, &secrets, &capture_lock, date, false)
            .await
            .unwrap();
        assert_eq!(first.agent_session_count, 1);
        assert_eq!(first.source_count, 1);
        assert_eq!(first.failed_source_count, 0);
        assert!(!first.used_llm);
        run_capture(&database.pool, &secrets, &capture_lock, date, false)
            .await
            .unwrap();
        let log_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM work_logs WHERE auto_capture_date='2026-09-17'",
        )
        .fetch_one(&database.pool)
        .await
        .unwrap();
        let evidence_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM activity_evidence WHERE activity_date='2026-09-17'",
        )
        .fetch_one(&database.pool)
        .await
        .unwrap();
        assert_eq!(log_count, 1);
        assert_eq!(evidence_count, 1);

        sqlx::query(
            "UPDATE work_logs SET progress='用户手工编辑', manually_edited=1, updated_at=? WHERE auto_capture_date='2026-09-17'",
        )
        .bind(now_string())
        .execute(&database.pool)
        .await
        .unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        write_session("two.jsonl", "session-two", 20, "完成第二项");
        let protected = run_capture(&database.pool, &secrets, &capture_lock, date, false)
            .await
            .unwrap();
        assert_eq!(protected.pending_evidence_count, 1);
        let protected_progress: String = sqlx::query_scalar(
            "SELECT progress FROM work_logs WHERE auto_capture_date='2026-09-17'",
        )
        .fetch_one(&database.pool)
        .await
        .unwrap();
        assert_eq!(protected_progress, "用户手工编辑");

        let overwritten = run_capture(&database.pool, &secrets, &capture_lock, date, true)
            .await
            .unwrap();
        assert_eq!(overwritten.pending_evidence_count, 0);
        assert_eq!(overwritten.agent_session_count, 2);
        let (manually_edited, progress): (bool, String) = sqlx::query_as(
            "SELECT manually_edited, progress FROM work_logs WHERE auto_capture_date='2026-09-17'",
        )
        .fetch_one(&database.pool)
        .await
        .unwrap();
        assert!(!manually_edited);
        assert!(progress.contains("完成第一项"));
        assert!(progress.contains("完成第二项"));
        database.pool.close().await;
        let _ = fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn capture_skips_empty_days_and_isolates_broken_sources() {
        let root = test_directory("partial");
        let database = Database::open_for_test(root.join("data"), None)
            .await
            .unwrap();
        let codex = root.join("codex");
        let sessions = codex.join("sessions");
        fs::create_dir_all(&sessions).unwrap();
        let now = now_string();
        sqlx::query(
            "INSERT INTO activity_sources(source_type, path, display_name, enabled, discovered, created_at, updated_at) VALUES('codex', ?, 'Codex', 1, 0, ?, ?)",
        )
        .bind(codex.to_string_lossy().to_string())
        .bind(&now)
        .bind(&now)
        .execute(&database.pool)
        .await
        .unwrap();
        let date = NaiveDate::from_ymd_opt(2026, 9, 17).unwrap();
        let secrets = SecretStore::memory();
        let capture_lock = Arc::new(Mutex::new(()));
        let empty = run_capture(&database.pool, &secrets, &capture_lock, date, false)
            .await
            .unwrap();
        assert_eq!(empty.status, "skipped");
        let log_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM work_logs")
            .fetch_one(&database.pool)
            .await
            .unwrap();
        assert_eq!(log_count, 0);

        fs::write(
            sessions.join("done.jsonl"),
            [
                json!({"timestamp":"2026-09-17T02:00:00Z","type":"session_meta","payload":{"id":"done","cwd":"/workspace"}}),
                json!({"timestamp":"2026-09-17T02:01:00Z","type":"event_msg","payload":{"type":"task_complete","last_agent_message":"完成可用来源"}}),
            ]
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n"),
        )
        .unwrap();
        sqlx::query(
            "INSERT INTO activity_sources(source_type, path, display_name, enabled, discovered, created_at, updated_at) VALUES('git', ?, '已删除仓库', 1, 0, ?, ?)",
        )
        .bind(root.join("missing-repository").to_string_lossy().to_string())
        .bind(&now)
        .bind(&now)
        .execute(&database.pool)
        .await
        .unwrap();
        let partial = run_capture(&database.pool, &secrets, &capture_lock, date, false)
            .await
            .unwrap();
        assert_eq!(partial.status, "partial");
        assert_eq!(partial.source_count, 2);
        assert_eq!(partial.failed_source_count, 1);
        assert_eq!(partial.agent_session_count, 1);
        assert!(partial.message.as_deref().unwrap().contains("已删除仓库"));
        let broken_error: Option<String> = sqlx::query_scalar(
            "SELECT last_error FROM activity_sources WHERE display_name='已删除仓库'",
        )
        .fetch_one(&database.pool)
        .await
        .unwrap();
        assert!(broken_error.is_some());
        database.pool.close().await;
        let _ = fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn cursor_collects_molten_and_ai_tracking_across_days() {
        let root = test_directory("cursor-molten");
        let user_dir = root.join("Cursor/User");
        let molten_dir = root.join("Cursor/molten");
        let project_dir = root.join("my-project");
        fs::create_dir_all(&user_dir).unwrap();
        fs::create_dir_all(&molten_dir).unwrap();
        fs::create_dir_all(&project_dir).unwrap();

        let molten_db = molten_dir.join("molten-search-index.sqlite");
        let m_opts = SqliteConnectOptions::new()
            .filename(&molten_db)
            .create_if_missing(true);
        let mut m_conn = SqliteConnection::connect_with(&m_opts).await.unwrap();
        sqlx::query(
            "CREATE TABLE sessions (
                id INTEGER PRIMARY KEY,
                session_id TEXT NOT NULL UNIQUE,
                host TEXT NOT NULL,
                root TEXT NOT NULL,
                title TEXT NOT NULL,
                updated_at INTEGER NOT NULL,
                workspace TEXT NOT NULL,
                project INTEGER NOT NULL,
                pr_url TEXT NOT NULL,
                side_chat INTEGER NOT NULL,
                branches TEXT NOT NULL
            )",
        )
        .execute(&mut m_conn)
        .await
        .unwrap();
        sqlx::query(
            "CREATE TABLE turns (
                session INTEGER NOT NULL,
                turn INTEGER NOT NULL,
                blob TEXT NOT NULL,
                user TEXT NOT NULL,
                steps BLOB NOT NULL,
                PRIMARY KEY (session, turn)
            )",
        )
        .execute(&mut m_conn)
        .await
        .unwrap();

        // Multi-day session updated on 2026-01-07
        let dec22_ts = Shanghai
            .with_ymd_and_hms(2026, 1, 5, 10, 30, 0)
            .single()
            .unwrap()
            .timestamp_millis();
        let dec24_ts = Shanghai
            .with_ymd_and_hms(2026, 1, 7, 15, 0, 0)
            .single()
            .unwrap()
            .timestamp_millis();

        sqlx::query(
            "INSERT INTO sessions (id, session_id, host, root, title, updated_at, workspace, project, pr_url, side_chat, branches)
             VALUES (1, 'sess-main', 'local', '', 'V3.25.6 fix', ?, ?, 0, '', 0, '')",
        )
        .bind(dec24_ts)
        .bind(project_dir.to_string_lossy().to_string())
        .execute(&mut m_conn)
        .await
        .unwrap();
        sqlx::query("INSERT INTO turns (session, turn, blob, user, steps) VALUES (1, 0, '', '', X'')")
            .execute(&mut m_conn)
            .await
            .unwrap();

        // Side chat should be ignored
        sqlx::query(
            "INSERT INTO sessions (id, session_id, host, root, title, updated_at, workspace, project, pr_url, side_chat, branches)
             VALUES (2, 'sess-side', 'local', '', 'Side chat', ?, ?, 0, '', 1, '')",
        )
        .bind(dec22_ts)
        .bind(project_dir.to_string_lossy().to_string())
        .execute(&mut m_conn)
        .await
        .unwrap();
        sqlx::query("INSERT INTO turns (session, turn, blob, user, steps) VALUES (2, 0, '', '', X'')")
            .execute(&mut m_conn)
            .await
            .unwrap();
        m_conn.close().await.unwrap();

        // ai-code-tracking.db has activity on 2026-12-22 for sess-main
        let tracking_db = root.join("ai-code-tracking.db");
        let t_opts = SqliteConnectOptions::new()
            .filename(&tracking_db)
            .create_if_missing(true);
        let mut t_conn = SqliteConnection::connect_with(&t_opts).await.unwrap();
        sqlx::query(
            "CREATE TABLE ai_code_hashes (
                hash TEXT PRIMARY KEY,
                source TEXT NOT NULL,
                fileExtension TEXT,
                fileName TEXT,
                requestId TEXT,
                conversationId TEXT,
                timestamp INTEGER,
                model TEXT,
                createdAt INTEGER NOT NULL
            )",
        )
        .execute(&mut t_conn)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO ai_code_hashes (hash, source, fileName, conversationId, createdAt) VALUES ('h1', 'composer', 'a.rs', 'sess-main', ?)",
        )
        .bind(dec22_ts)
        .execute(&mut t_conn)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO ai_code_hashes (hash, source, fileName, conversationId, createdAt) VALUES ('h2', 'composer', 'b.rs', 'sess-main', ?)",
        )
        .bind(dec22_ts + 10 * 60 * 1000)
        .execute(&mut t_conn)
        .await
        .unwrap();
        t_conn.close().await.unwrap();

        let source = ActivitySource {
            id: 20,
            source_type: "cursor".into(),
            path: user_dir.to_string_lossy().to_string(),
            display_name: "Cursor".into(),
            enabled: true,
            discovered: false,
            last_scanned_at: None,
            last_error: None,
            created_at: String::new(),
            updated_at: String::new(),
        };

        let date_dec22 = NaiveDate::from_ymd_opt(2026, 1, 5).unwrap();
        let evidence = collect_cursor_with_options(
            &source,
            date_dec22,
            &[(project_dir, "My Project".into())],
            Some(&tracking_db),
        )
        .await
        .unwrap();
        assert_eq!(evidence.len(), 1);
        assert_eq!(evidence[0].source_key, "cursor:sess-main");
        assert_eq!(evidence[0].project, "My Project");
        assert!(evidence[0].summary.contains("V3.25.6 fix"));
        assert!(evidence[0].summary.contains("2 个文件变更"));

        let (start_utc, end_utc) = day_bounds(date_dec22).unwrap();
        let (dur_sec, sessions) =
            compute_cursor_duration_with_options(&user_dir, Some(&tracking_db), start_utc, end_utc)
                .await;
        assert_eq!(sessions, 1);
        assert!(dur_sec >= 12 * 60);

        let _ = fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn agent_host_daemon_filters_subagents() {
        let root = test_directory("cursor-agent-host");
        let user_dir = root.join("Cursor/User");
        let global_dir = user_dir.join("globalStorage");
        let host_dir = root.join("daemon");
        let sess_parent = host_dir.join("sessions/parent-1");
        let sess_child = host_dir.join("sessions/child-1");
        fs::create_dir_all(&global_dir).unwrap();
        fs::create_dir_all(&sess_parent).unwrap();
        fs::create_dir_all(&sess_child).unwrap();

        let ledger = json!({
            "targets": {
                format!("molten-local\0{}", host_dir.join("daemon.sock").display()): {}
            }
        });
        fs::write(
            global_dir.join("agent-host-import-ledger.json"),
            ledger.to_string(),
        )
        .unwrap();

        let db_opts = SqliteConnectOptions::new()
            .filename(host_dir.join("data.sqlite"))
            .create_if_missing(true);
        let mut conn = SqliteConnection::connect_with(&db_opts).await.unwrap();
        sqlx::query("CREATE TABLE ItemTable (key TEXT UNIQUE, value BLOB)")
            .execute(&mut conn)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO ItemTable (key, value) VALUES ('agentHostDaemon:subagentChild:parent-1:call-1', '\"child-1\"')",
        )
        .execute(&mut conn)
        .await
        .unwrap();
        conn.close().await.unwrap();

        let test_date_ms = Shanghai
            .with_ymd_and_hms(2026, 1, 5, 14, 0, 0)
            .single()
            .unwrap()
            .timestamp_millis();
        fs::write(
            sess_parent.join("meta.json"),
            json!({
                "sessionId": "parent-1",
                "title": "Main agent task",
                "createdAtMs": test_date_ms - 600_000,
                "updatedAtMs": test_date_ms,
                "workspacePaths": [root.join("repo").to_string_lossy().to_string()]
            })
            .to_string(),
        )
        .unwrap();
        fs::write(
            sess_child.join("meta.json"),
            json!({
                "sessionId": "child-1",
                "title": "Subagent task",
                "createdAtMs": test_date_ms - 300_000,
                "updatedAtMs": test_date_ms,
                "workspacePaths": [root.join("repo").to_string_lossy().to_string()]
            })
            .to_string(),
        )
        .unwrap();

        let source = ActivitySource {
            id: 21,
            source_type: "cursor".into(),
            path: user_dir.to_string_lossy().to_string(),
            display_name: "Cursor".into(),
            enabled: true,
            discovered: false,
            last_scanned_at: None,
            last_error: None,
            created_at: String::new(),
            updated_at: String::new(),
        };
        let evidence = collect_cursor_with_options(
            &source,
            NaiveDate::from_ymd_opt(2026, 1, 5).unwrap(),
            &[],
            None,
        )
        .await
        .unwrap();
        assert_eq!(evidence.len(), 1);
        assert_eq!(evidence[0].source_key, "cursor:parent-1");
        let _ = fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn agent_breakdown_ignores_unconfigured_or_disabled_sources() {
        let root = test_directory("breakdown-strict");
        let database = Database::open_for_test(root.join("data"), None)
            .await
            .unwrap();
        let monday = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
        let sunday = NaiveDate::from_ymd_opt(2026, 12, 27).unwrap();

        // No enabled cursor or codex sources in DB -> must return empty (no HOME fallback)
        let stats = compute_agent_breakdown(&database.pool, monday, sunday).await;
        assert!(stats.is_empty());

        // Disabled codex source -> must still not appear
        let now = now_string();
        sqlx::query(
            "INSERT INTO activity_sources(source_type, path, display_name, enabled, discovered, created_at, updated_at) VALUES('codex', '/nonexistent/codex', 'Codex', 0, 0, ?, ?)",
        )
        .bind(&now)
        .bind(&now)
        .execute(&database.pool)
        .await
        .unwrap();
        let stats_after = compute_agent_breakdown(&database.pool, monday, sunday).await;
        assert!(stats_after.is_empty());

        database.pool.close().await;
        let _ = fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn codex_filters_subagent_and_guardian_review_but_keeps_automation() {
        let root = test_directory("codex-filter");
        let sessions = root.join("sessions/2026/12/28");
        fs::create_dir_all(&sessions).unwrap();

        // 1. guardian_review session (should be ignored)
        let guardian = [
            json!({"timestamp":"2026-12-28T00:00:00Z","type":"session_meta","payload":{"id":"g-1","cwd":"/ws"}}),
            json!({"timestamp":"2026-12-28T00:00:01Z","type":"event_msg","payload":{"type":"task_started","turn_attribution":{"turn_trigger":"guardian_review"}}}),
            json!({"timestamp":"2026-12-28T00:00:02Z","type":"event_msg","payload":{"type":"task_complete","last_agent_message":"auto review ok"}}),
        ];
        fs::write(
            sessions.join("guardian.jsonl"),
            guardian.iter().map(Value::to_string).collect::<Vec<_>>().join("\n"),
        )
        .unwrap();

        // 2. codex-auto-review model session (should be ignored)
        let auto_model = [
            json!({"timestamp":"2026-12-28T00:05:00Z","type":"event_msg","payload":{"type":"thread_settings_applied","thread_settings":{"model":"codex-auto-review"}}}),
            json!({"timestamp":"2026-12-28T00:05:10Z","type":"event_msg","payload":{"type":"task_complete","last_agent_message":"model review ok"}}),
        ];
        fs::write(
            sessions.join("auto-model.jsonl"),
            auto_model.iter().map(Value::to_string).collect::<Vec<_>>().join("\n"),
        )
        .unwrap();

        // 3. subagent session_meta.payload.source (should be ignored)
        let subagent = [
            json!({"timestamp":"2026-12-28T00:07:00Z","type":"session_meta","payload":{"id":"sub-1","cwd":"/ws","source":{"subagent":{"thread_spawn":{"parent_thread_id":"p-1"}}}}}),
            json!({"timestamp":"2026-12-28T00:07:10Z","type":"event_msg","payload":{"type":"task_complete","last_agent_message":"subagent output"}}),
        ];
        fs::write(
            sessions.join("subagent.jsonl"),
            subagent.iter().map(Value::to_string).collect::<Vec<_>>().join("\n"),
        )
        .unwrap();

        // 4. scheduled_task_setup session (should be KEPT)
        let scheduled = [
            json!({"timestamp":"2026-12-28T00:10:00Z","type":"session_meta","payload":{"id":"auto-1","cwd":"/ws"}}),
            json!({"timestamp":"2026-12-28T00:10:01Z","type":"event_msg","payload":{"type":"task_started","turn_attribution":{"turn_trigger":"scheduled_task_setup"}}}),
            json!({"timestamp":"2026-12-28T00:10:10Z","type":"event_msg","payload":{"type":"task_complete","last_agent_message":"定时巡检完成"}}),
        ];
        fs::write(
            sessions.join("scheduled.jsonl"),
            scheduled.iter().map(Value::to_string).collect::<Vec<_>>().join("\n"),
        )
        .unwrap();

        // 5. automation_heartbeat_scheduled session (should be KEPT)
        let heartbeat = [
            json!({"timestamp":"2026-12-28T00:20:00Z","type":"session_meta","payload":{"id":"auto-2","cwd":"/ws"}}),
            json!({"timestamp":"2026-12-28T00:20:01Z","type":"event_msg","payload":{"type":"task_started","turn_attribution":{"turn_trigger":"automation_heartbeat_scheduled"}}}),
            json!({"timestamp":"2026-12-28T00:20:10Z","type":"event_msg","payload":{"type":"task_complete","last_agent_message":"自动化日报汇总完成"}}),
        ];
        fs::write(
            sessions.join("heartbeat.jsonl"),
            heartbeat.iter().map(Value::to_string).collect::<Vec<_>>().join("\n"),
        )
        .unwrap();

        let source = ActivitySource {
            id: 30,
            source_type: "codex".into(),
            path: root.to_string_lossy().to_string(),
            display_name: "Codex".into(),
            enabled: true,
            discovered: false,
            last_scanned_at: None,
            last_error: None,
            created_at: String::new(),
            updated_at: String::new(),
        };

        let day = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let evidence = collect_codex(&source, day, &[]).await.unwrap();
        assert_eq!(evidence.len(), 2);
        let ids: HashSet<&str> = evidence
            .iter()
            .filter_map(|e| e.metadata.get("session_id").and_then(Value::as_str))
            .collect();
        assert!(ids.contains("auto-1"));
        assert!(ids.contains("auto-2"));
        assert!(!ids.contains("g-1"));
        assert!(!ids.contains("sub-1"));

        let (dur_sec, count) = compute_codex_duration(&root, day, day).await;
        assert!(dur_sec > 0);
        assert_eq!(count, 2);

        let _ = fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn codex_collects_sqlite_turns_filters_subagents_and_dedups_jsonl() {
        let root = test_directory("codex-sqlite");
        let codex_home = root.join(".codex");
        let sessions_dir = codex_home.join("sessions/2026/12/28");
        let project_dir = root.join("my-repo");
        fs::create_dir_all(&sessions_dir).unwrap();
        fs::create_dir_all(&project_dir).unwrap();

        // Only SQLite DBs exist initially -> validate_source & default_source_candidates must accept
        let state_db = codex_home.join("state_5.sqlite");
        let s_opts = SqliteConnectOptions::new()
            .filename(&state_db)
            .create_if_missing(true);
        let mut s_conn = SqliteConnection::connect_with(&s_opts).await.unwrap();
        sqlx::query(
            "CREATE TABLE threads (
                id TEXT PRIMARY KEY,
                source TEXT,
                cwd TEXT,
                title TEXT,
                name TEXT,
                model TEXT,
                agent_role TEXT,
                attached_thread_parent_id TEXT
            )",
        )
        .execute(&mut s_conn)
        .await
        .unwrap();

        // Top-level thread
        sqlx::query(
            "INSERT INTO threads (id, source, cwd, title, name, model, agent_role, attached_thread_parent_id)
             VALUES ('t-main', 'vscode', ?, '不应使用用户标题', '升级采集器', 'gpt-5', NULL, NULL)",
        )
        .bind(project_dir.to_string_lossy().to_string())
        .execute(&mut s_conn)
        .await
        .unwrap();
        // Subagent (guardian)
        sqlx::query(
            "INSERT INTO threads (id, source, cwd, name, model)
             VALUES ('t-guard', '{\"subagent\":{\"other\":\"guardian\"}}', ?, 'Guardian', 'gpt-5')",
        )
        .bind(project_dir.to_string_lossy().to_string())
        .execute(&mut s_conn)
        .await
        .unwrap();
        // Subagent (thread_spawn)
        sqlx::query(
            "INSERT INTO threads (id, source, cwd, name, model, attached_thread_parent_id)
             VALUES ('t-spawn', '{\"subagent\":{\"thread_spawn\":{\"parent\":\"t-main\"}}}', ?, 'Worker', 'gpt-5', 't-main')",
        )
        .bind(project_dir.to_string_lossy().to_string())
        .execute(&mut s_conn)
        .await
        .unwrap();
        // Auto-review model
        sqlx::query(
            "INSERT INTO threads (id, source, cwd, name, model)
             VALUES ('t-review', 'cli', ?, 'AutoReview', 'codex-auto-review')",
        )
        .bind(project_dir.to_string_lossy().to_string())
        .execute(&mut s_conn)
        .await
        .unwrap();
        // Agent role thread
        sqlx::query(
            "INSERT INTO threads (id, source, cwd, name, model, agent_role)
             VALUES ('t-role', 'cli', ?, 'Reviewer', 'gpt-5', 'reviewer')",
        )
        .bind(project_dir.to_string_lossy().to_string())
        .execute(&mut s_conn)
        .await
        .unwrap();
        s_conn.close().await.unwrap();

        let history_db = codex_home.join("thread_history_1.sqlite");
        let h_opts = SqliteConnectOptions::new()
            .filename(&history_db)
            .create_if_missing(true);
        let mut h_conn = SqliteConnection::connect_with(&h_opts).await.unwrap();
        sqlx::query(
            "CREATE TABLE thread_turns (
                thread_id TEXT NOT NULL,
                turn_id TEXT NOT NULL,
                rollout_ordinal INTEGER,
                status TEXT,
                started_at INTEGER,
                completed_at INTEGER,
                duration_ms INTEGER,
                final_agent_item_id TEXT,
                PRIMARY KEY (thread_id, turn_id)
            )",
        )
        .execute(&mut h_conn)
        .await
        .unwrap();
        sqlx::query(
            "CREATE TABLE thread_items (
                thread_id TEXT NOT NULL,
                turn_id TEXT NOT NULL,
                item_id TEXT NOT NULL,
                rollout_ordinal INTEGER,
                created_at_ms INTEGER,
                item_type TEXT,
                item_json TEXT,
                PRIMARY KEY (thread_id, turn_id, item_id)
            )",
        )
        .execute(&mut h_conn)
        .await
        .unwrap();

        let t1_start = Shanghai
            .with_ymd_and_hms(2026, 12, 28, 10, 0, 0)
            .single()
            .unwrap();
        let t1_end = Shanghai
            .with_ymd_and_hms(2026, 12, 28, 10, 5, 0)
            .single()
            .unwrap();
        let t2_start = Shanghai
            .with_ymd_and_hms(2026, 12, 28, 11, 0, 0)
            .single()
            .unwrap();
        let t2_end = Shanghai
            .with_ymd_and_hms(2026, 12, 28, 11, 10, 0)
            .single()
            .unwrap();
        let next_day = Shanghai
            .with_ymd_and_hms(2026, 12, 29, 9, 0, 0)
            .single()
            .unwrap();

        // Turn 1 (seconds timestamps, final_agent_item_id points to agentMessage)
        sqlx::query(
            "INSERT INTO thread_turns VALUES ('t-main', 'turn-1', 1, 'completed', ?, ?, 300000, 'item-final')",
        )
        .bind(t1_start.timestamp())
        .bind(t1_end.timestamp())
        .execute(&mut h_conn)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO thread_items VALUES ('t-main', 'turn-1', 'item-u1', 1, ?, 'userMessage', ?)",
        )
        .bind(t1_start.timestamp_millis())
        .bind(json!({"text": "绝不应采集的用户消息"}).to_string())
        .execute(&mut h_conn)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO thread_items VALUES ('t-main', 'turn-1', 'item-final', 2, ?, 'agentMessage', ?)",
        )
        .bind(t1_end.timestamp_millis())
        .bind(json!({"text": "完成 SQLite 索引扫描"}).to_string())
        .execute(&mut h_conn)
        .await
        .unwrap();

        // Turn 2 (ms timestamps, NULL final_agent_item_id -> fallback to last agentMessage)
        sqlx::query(
            "INSERT INTO thread_turns VALUES ('t-main', 'turn-2', 2, 'completed', ?, ?, 600000, NULL)",
        )
        .bind(t2_start.timestamp_millis())
        .bind(t2_end.timestamp_millis())
        .execute(&mut h_conn)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO thread_items VALUES ('t-main', 'turn-2', 'item-a1', 1, ?, 'agentMessage', ?)",
        )
        .bind(t2_start.timestamp_millis())
        .bind(json!({"text": "中间答复"}).to_string())
        .execute(&mut h_conn)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO thread_items VALUES ('t-main', 'turn-2', 'item-a2', 3, ?, 'agentMessage', ?)",
        )
        .bind(t2_end.timestamp_millis())
        .bind(json!({"text": "最终完成去重逻辑"}).to_string())
        .execute(&mut h_conn)
        .await
        .unwrap();

        // Failed turn (should be skipped)
        sqlx::query(
            "INSERT INTO thread_turns VALUES ('t-main', 'turn-fail', 3, 'failed', ?, ?, 1000, NULL)",
        )
        .bind(t2_end.timestamp())
        .bind(t2_end.timestamp() + 1)
        .execute(&mut h_conn)
        .await
        .unwrap();

        // Next day turn (should be skipped for 2026-12-28)
        sqlx::query(
            "INSERT INTO thread_turns VALUES ('t-main', 'turn-next', 4, 'completed', ?, ?, 1000, 'item-n1')",
        )
        .bind(next_day.timestamp())
        .bind(next_day.timestamp() + 10)
        .execute(&mut h_conn)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO thread_items VALUES ('t-main', 'turn-next', 'item-n1', 1, ?, 'agentMessage', ?)",
        )
        .bind(next_day.timestamp_millis())
        .bind(json!({"text": "次日任务"}).to_string())
        .execute(&mut h_conn)
        .await
        .unwrap();

        // Subagent turns (all should be skipped)
        for (tid, item_id) in [
            ("t-guard", "ig"),
            ("t-spawn", "is"),
            ("t-review", "ir"),
            ("t-role", "io"),
        ] {
            sqlx::query(
                "INSERT INTO thread_turns VALUES (?, 'turn-sub', 1, 'completed', ?, ?, 1000, ?)",
            )
            .bind(tid)
            .bind(t1_start.timestamp())
            .bind(t1_end.timestamp())
            .bind(item_id)
            .execute(&mut h_conn)
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO thread_items VALUES (?, 'turn-sub', ?, 1, ?, 'agentMessage', ?)",
            )
            .bind(tid)
            .bind(item_id)
            .bind(t1_end.timestamp_millis())
            .bind(json!({"text": "subagent noise"}).to_string())
            .execute(&mut h_conn)
            .await
            .unwrap();
        }
        h_conn.close().await.unwrap();

        // Duplicate JSONL for t-main (must NOT double-collect)
        let dup_jsonl = [
            json!({"timestamp":"2026-12-28T02:00:00Z","type":"session_meta","payload":{"id":"t-main","cwd":project_dir.to_string_lossy()}}),
            json!({"timestamp":"2026-12-28T02:05:00Z","type":"event_msg","payload":{"type":"task_complete","last_agent_message":"JSONL 重复内容"}}),
        ];
        fs::write(
            sessions_dir.join("dup.jsonl"),
            dup_jsonl.iter().map(Value::to_string).collect::<Vec<_>>().join("\n"),
        )
        .unwrap();

        // Legacy JSONL-only thread (MUST be collected as fallback)
        let legacy_jsonl = [
            json!({"timestamp":"2026-12-28T04:00:00Z","type":"session_meta","payload":{"id":"t-legacy","cwd":project_dir.to_string_lossy()}}),
            json!({"timestamp":"2026-12-28T04:05:00Z","type":"event_msg","payload":{"type":"task_complete","last_agent_message":"旧版 JSONL 降级采集成功"}}),
        ];
        fs::write(
            sessions_dir.join("legacy.jsonl"),
            legacy_jsonl.iter().map(Value::to_string).collect::<Vec<_>>().join("\n"),
        )
        .unwrap();

        // Validate source discovery
        validate_source("codex", &codex_home.to_string_lossy())
            .await
            .unwrap();
        let candidates = default_source_candidates(&root);
        assert!(candidates.iter().any(|c| c.source_type == "codex"));

        let source = ActivitySource {
            id: 40,
            source_type: "codex".into(),
            path: codex_home.to_string_lossy().to_string(),
            display_name: "Codex".into(),
            enabled: true,
            discovered: false,
            last_scanned_at: None,
            last_error: None,
            created_at: String::new(),
            updated_at: String::new(),
        };
        let day = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let evidence = collect_codex(&source, day, &[(project_dir.clone(), "MyRepo".into())])
            .await
            .unwrap();
        assert_eq!(evidence.len(), 3);

        let e1 = evidence
            .iter()
            .find(|e| e.source_key == "codex:t-main:turn-1")
            .unwrap();
        assert_eq!(e1.project, "MyRepo");
        assert_eq!(e1.summary, "升级采集器：完成 SQLite 索引扫描");
        assert_eq!(e1.metadata["source"], "sqlite");
        assert_eq!(e1.metadata["session_id"], "t-main");
        assert_eq!(e1.metadata["turn_id"], "turn-1");
        assert_eq!(e1.metadata["duration_ms"], 300000);

        let e2 = evidence
            .iter()
            .find(|e| e.source_key == "codex:t-main:turn-2")
            .unwrap();
        assert_eq!(e2.summary, "升级采集器：最终完成去重逻辑");
        assert_eq!(e2.metadata["source"], "sqlite");

        let e3 = evidence
            .iter()
            .find(|e| e.metadata["session_id"] == "t-legacy")
            .unwrap();
        assert_eq!(e3.summary, "旧版 JSONL 降级采集成功");
        assert_eq!(e3.metadata["source"], "jsonl");

        assert!(evidence.iter().all(|e| !e.summary.contains("JSONL 重复内容")));
        assert!(evidence.iter().all(|e| !e.summary.contains("绝不应采集")));
        assert!(evidence.iter().all(|e| !e.summary.contains("subagent noise")));

        // Verify duration & unique sessions
        let (dur_sec, detected_sessions) = compute_codex_duration(&codex_home, day, day).await;
        assert!(dur_sec >= 15 * 60);
        assert_eq!(detected_sessions, 3); // 3 clusters (> 15m apart): 10:00, 11:00, 12:00

        // Verify compute_agent_breakdown counts unique session_id from activity_evidence
        let database = Database::open_for_test(root.join("db"), None)
            .await
            .unwrap();
        let now = now_string();
        let src_id = sqlx::query(
            "INSERT INTO activity_sources(source_type, path, display_name, enabled, discovered, created_at, updated_at) VALUES('codex', '/nonexistent/codex-empty', 'Codex', 1, 0, ?, ?)",
        )
        .bind(&now)
        .bind(&now)
        .execute(&database.pool)
        .await
        .unwrap()
        .last_insert_rowid();
        for (key, sid) in [
            ("codex:t-main:turn-1", "t-main"),
            ("codex:t-main:turn-2", "t-main"),
            ("codex:t-legacy:1", "t-legacy"),
        ] {
            sqlx::query(
                "INSERT INTO activity_evidence(activity_date, source_id, source_type, source_key, project, summary, occurred_at, metadata_json, created_at, updated_at) VALUES('2026-12-28', ?, 'codex', ?, 'MyRepo', 'done', '2026-12-28T02:00:00Z', ?, ?, ?)",
            )
            .bind(src_id)
            .bind(key)
            .bind(json!({"session_id": sid}).to_string())
            .bind(&now)
            .bind(&now)
            .execute(&database.pool)
            .await
            .unwrap();
        }
        let breakdown = compute_agent_breakdown(&database.pool, day, day).await;
        assert_eq!(breakdown.len(), 1);
        assert_eq!(breakdown[0].agent, "Codex");
        assert_eq!(breakdown[0].session_count, 2); // 2 unique session_ids, not 3 turns!

        database.pool.close().await;
        let _ = fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn antigravity_collects_transcript_turns_across_days_and_filters_pollution() {
        let root = test_directory("antigravity");
        let ag_home = root.join(".gemini/antigravity");
        let brain_dir = ag_home.join("brain");
        #[cfg(windows)]
        let project_dir = PathBuf::from(r"C:\Users\dev\worklog-proj");
        #[cfg(not(windows))]
        let project_dir = PathBuf::from("/Users/dev/worklog-proj");
        fs::create_dir_all(&brain_dir).unwrap();

        let project_uri = url::Url::from_directory_path(&project_dir)
            .unwrap()
            .to_string();

        let db_path = ag_home.join("conversation_summaries.db");
        let opts = SqliteConnectOptions::new()
            .filename(&db_path)
            .create_if_missing(true);
        let mut conn = SqliteConnection::connect_with(&opts).await.unwrap();
        sqlx::query(
            "CREATE TABLE conversation_summaries (
                conversation_id TEXT PRIMARY KEY,
                title TEXT,
                preview TEXT,
                step_count INTEGER,
                last_modified_time DATETIME,
                last_user_input_time DATETIME,
                workspace_uris TEXT,
                status TEXT,
                source TEXT,
                parent_conversation_id TEXT,
                nesting_depth INTEGER,
                killed NUMERIC,
                app_data_dir TEXT
            )",
        )
        .execute(&mut conn)
        .await
        .unwrap();

        let insert = |cid: &'static str,
                      title: &'static str,
                      steps: i64,
                      lm: &'static str,
                      lu: &'static str,
                      ws: String,
                      status: &'static str,
                      source: &'static str,
                      parent: &'static str,
                      depth: i64,
                      killed: i64,
                      app_dir: &'static str| {
            (cid, title, steps, lm, lu, ws, status, source, parent, depth, killed, app_dir)
        };
        let rows = vec![
            // 1. Valid multi-day conversation (space-separated UTC datetime format)
            insert(
                "cid-main",
                "Antigravity 扫描器",
                10,
                "2027-01-02 03:00:00.123456+00:00",
                "2027-01-02 02:50:00.000000+00:00",
                json!([project_uri]).to_string(),
                "CASCADE_RUN_STATUS_IDLE",
                "",
                "",
                0,
                0,
                "antigravity",
            ),
            // 2. Valid CLI session in real project dir (should be KEPT)
            insert(
                "cid-cli-ok",
                "正常 CLI 开发",
                4,
                "2027-01-01 06:00:00.000000+00:00",
                "2027-01-01 05:50:00.000000+00:00",
                json!([project_uri]).to_string(),
                "CASCADE_RUN_STATUS_IDLE",
                "CORTEX_TRAJECTORY_SOURCE_CLI",
                "",
                0,
                0,
                "antigravity-cli",
            ),
            // 3. Fallback session without transcript (IDLE + non-empty title)
            insert(
                "cid-fallback",
                "无日志降级任务",
                3,
                "2027-01-01 08:30:00.845919+00:00",
                "2027-01-01 08:20:00.000000+00:00",
                json!([project_uri]).to_string(),
                "CASCADE_RUN_STATUS_IDLE",
                "",
                "",
                0,
                0,
                "antigravity",
            ),
            // 4. Subagent (parent_conversation_id != '')
            insert(
                "cid-sub-parent",
                "子会话1",
                5,
                "2027-01-01 07:00:00+00:00",
                "2027-01-01 07:00:00+00:00",
                json!([project_uri]).to_string(),
                "CASCADE_RUN_STATUS_IDLE",
                "",
                "cid-main",
                0,
                0,
                "antigravity",
            ),
            // 5. Subagent (nesting_depth > 0)
            insert(
                "cid-sub-depth",
                "子会话2",
                5,
                "2027-01-01 07:00:00+00:00",
                "2027-01-01 07:00:00+00:00",
                json!([project_uri]).to_string(),
                "CASCADE_RUN_STATUS_IDLE",
                "",
                "",
                1,
                0,
                "antigravity",
            ),
            // 6. Killed session
            insert(
                "cid-killed",
                "已终止会话",
                5,
                "2027-01-01 07:00:00+00:00",
                "2027-01-01 07:00:00+00:00",
                json!([project_uri]).to_string(),
                "CASCADE_RUN_STATUS_IDLE",
                "",
                "",
                0,
                1,
                "antigravity",
            ),
            // 7. Zero step count
            insert(
                "cid-zero",
                "空步数会话",
                0,
                "2027-01-01 07:00:00+00:00",
                "2027-01-01 07:00:00+00:00",
                json!([project_uri]).to_string(),
                "CASCADE_RUN_STATUS_IDLE",
                "",
                "",
                0,
                0,
                "antigravity",
            ),
            // 8. CLI pollution: .xcli/tasks
            insert(
                "cid-cli-xcli",
                "xcli task",
                3,
                "2027-01-01 07:00:00+00:00",
                "2027-01-01 07:00:00+00:00",
                json!(["file:///Users/me/.xcli/tasks/abc"]).to_string(),
                "CASCADE_RUN_STATUS_IDLE",
                "CORTEX_TRAJECTORY_SOURCE_CLI",
                "",
                0,
                0,
                "antigravity-cli",
            ),
            // 9. CLI pollution: /tmp/
            insert(
                "cid-cli-tmp",
                "tmp task",
                3,
                "2027-01-01 07:00:00+00:00",
                "2027-01-01 07:00:00+00:00",
                json!(["file:///tmp/scratch-repo"]).to_string(),
                "CASCADE_RUN_STATUS_IDLE",
                "",
                "",
                0,
                0,
                "antigravity-cli",
            ),
            // 10. CLI pollution: /var/folders/
            insert(
                "cid-cli-var",
                "var task",
                3,
                "2027-01-01 07:00:00+00:00",
                "2027-01-01 07:00:00+00:00",
                json!(["file:///var/folders/xx/temp"]).to_string(),
                "CASCADE_RUN_STATUS_IDLE",
                "CORTEX_TRAJECTORY_SOURCE_CLI",
                "",
                0,
                0,
                "antigravity",
            ),
            // 11. CLI pollution: AppData/Local/Temp
            insert(
                "cid-cli-win",
                "win temp task",
                3,
                "2027-01-01 07:00:00+00:00",
                "2027-01-01 07:00:00+00:00",
                json!(["C:\\Users\\me\\AppData\\Local\\Temp\\work"]).to_string(),
                "CASCADE_RUN_STATUS_IDLE",
                "CORTEX_TRAJECTORY_SOURCE_CLI",
                "",
                0,
                0,
                "antigravity-cli",
            ),
            // 12. CLI pollution: empty shell (empty title + empty workspace_uris)
            insert(
                "cid-cli-empty",
                "",
                3,
                "2027-01-01 07:00:00+00:00",
                "2027-01-01 07:00:00+00:00",
                "[]".to_string(),
                "CASCADE_RUN_STATUS_IDLE",
                "CORTEX_TRAJECTORY_SOURCE_CLI",
                "",
                0,
                0,
                "antigravity-cli",
            ),
        ];

        for (cid, title, steps, lm, lu, ws, status, source, parent, depth, killed, app_dir) in rows
        {
            sqlx::query(
                "INSERT INTO conversation_summaries VALUES (?, ?, 'should not read preview', ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(cid)
            .bind(title)
            .bind(steps)
            .bind(lm)
            .bind(lu)
            .bind(ws)
            .bind(status)
            .bind(source)
            .bind(parent)
            .bind(depth)
            .bind(killed)
            .bind(app_dir)
            .execute(&mut conn)
            .await
            .unwrap();
        }
        conn.close().await.unwrap();

        // Write transcript for cid-main spanning 2027-01-01 and 2027-01-02
        let main_log_dir = brain_dir.join("cid-main/.system_generated/logs");
        fs::create_dir_all(&main_log_dir).unwrap();
        let main_transcript = [
            // Turn 1 on 2027-01-01
            json!({"step_index":0,"source":"USER_EXPLICIT","type":"USER_INPUT","status":"DONE","created_at":"2027-01-01T02:00:00Z","content":"机密用户提示1"}),
            json!({"step_index":1,"source":"MODEL","type":"PLANNER_RESPONSE","status":"DONE","created_at":"2027-01-01T02:01:00Z","content":"中间工具调用","tool_calls":[{"name":"read_file"}]}),
            json!({"step_index":2,"source":"MODEL","type":"PLANNER_RESPONSE","status":"DONE","created_at":"2027-01-01T02:02:00Z","content":"第一轮临时答复"}),
            json!({"step_index":3,"source":"MODEL","type":"PLANNER_RESPONSE","status":"DONE","created_at":"2027-01-01T02:03:00Z","content":"完成第一轮设计"}),
            // Turn 2 on 2027-01-01 (with incomplete response ignored)
            json!({"step_index":4,"source":"USER_EXPLICIT","type":"USER_INPUT","status":"DONE","created_at":"2027-01-01T04:00:00Z","content":"机密用户提示2"}),
            json!({"step_index":5,"source":"MODEL","type":"PLANNER_RESPONSE","status":"RUNNING","created_at":"2027-01-01T04:01:00Z","content":"未完成响应"}),
            json!({"step_index":6,"source":"MODEL","type":"PLANNER_RESPONSE","status":"DONE","created_at":"2027-01-01T04:05:00Z","content":"完成第二轮实现"}),
            // Turn 3 on 2027-01-02
            json!({"step_index":7,"source":"USER_EXPLICIT","type":"USER_INPUT","status":"DONE","created_at":"2027-01-02T02:50:00Z","content":"机密用户提示3"}),
            json!({"step_index":8,"source":"MODEL","type":"PLANNER_RESPONSE","status":"DONE","created_at":"2027-01-02T03:00:00Z","content":"完成次日验收"}),
        ];
        fs::write(
            main_log_dir.join("transcript.jsonl"),
            main_transcript
                .iter()
                .map(Value::to_string)
                .collect::<Vec<_>>()
                .join("\n"),
        )
        .unwrap();

        // Validate registration & discovery
        validate_source("antigravity", &ag_home.to_string_lossy())
            .await
            .unwrap();
        let candidates = default_source_candidates(&root);
        assert!(candidates.iter().any(|c| c.source_type == "antigravity"));

        let source = ActivitySource {
            id: 50,
            source_type: "antigravity".into(),
            path: ag_home.to_string_lossy().to_string(),
            display_name: "Antigravity".into(),
            enabled: true,
            discovered: false,
            last_scanned_at: None,
            last_error: None,
            created_at: String::new(),
            updated_at: String::new(),
        };

        let day1 = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
        let day2 = NaiveDate::from_ymd_opt(2027, 1, 2).unwrap();
        let ws = vec![(project_dir.clone(), "Worklog".into())];

        let ev_day1 = collect_antigravity(&source, day1, &ws).await.unwrap();
        assert_eq!(ev_day1.len(), 4); // cid-main turn1, cid-main turn2, cid-cli-ok (fallback), cid-fallback (fallback)

        let m1 = ev_day1
            .iter()
            .find(|e| e.source_key == "antigravity:cid-main:3")
            .unwrap();
        assert_eq!(m1.project, "Worklog");
        assert_eq!(m1.summary, "Antigravity 扫描器：完成第一轮设计");
        assert_eq!(m1.metadata["source"], "transcript");
        assert_eq!(m1.metadata["session_id"], "cid-main");
        assert_eq!(m1.metadata["step_index"], 3);

        let m2 = ev_day1
            .iter()
            .find(|e| e.source_key == "antigravity:cid-main:6")
            .unwrap();
        assert_eq!(m2.summary, "Antigravity 扫描器：完成第二轮实现");

        let cli_ok = ev_day1
            .iter()
            .find(|e| e.source_key == "antigravity:cid-cli-ok")
            .unwrap();
        assert_eq!(cli_ok.metadata["source"], "summary_db");
        assert_eq!(cli_ok.summary, "正常 CLI 开发");

        let fb = ev_day1
            .iter()
            .find(|e| e.source_key == "antigravity:cid-fallback")
            .unwrap();
        assert_eq!(fb.metadata["source"], "summary_db");
        assert_eq!(fb.summary, "无日志降级任务");

        // Ensure no leaked USER_INPUT or polluted sessions
        for e in &ev_day1 {
            assert!(!e.summary.contains("机密用户提示"));
            assert!(!e.summary.contains("中间工具调用"));
            assert!(!e.summary.contains("未完成响应"));
            assert!(!e.summary.contains("第一轮临时答复"));
            assert!(!e.summary.contains("子会话"));
            assert!(!e.summary.contains("已终止"));
            assert!(!e.summary.contains("xcli task"));
            assert!(!e.summary.contains("tmp task"));
            assert!(!e.summary.contains("var task"));
            assert!(!e.summary.contains("win temp task"));
        }

        // Day 2 only gets turn 3 of cid-main
        let ev_day2 = collect_antigravity(&source, day2, &ws).await.unwrap();
        assert_eq!(ev_day2.len(), 1);
        assert_eq!(ev_day2[0].source_key, "antigravity:cid-main:8");
        assert_eq!(ev_day2[0].summary, "Antigravity 扫描器：完成次日验收");

        // Duration stats across day1..day2
        let (dur_sec, sessions) = compute_antigravity_duration(&ag_home, day1, day2).await;
        assert!(dur_sec > 0);
        assert_eq!(sessions, 5); // 5 clusters (>15m apart): main t1, main t2, cli-ok, fallback, main t3

        // Verify compute_agent_breakdown strict enabled=1 and unique session_id count
        let database = Database::open_for_test(root.join("db"), None)
            .await
            .unwrap();
        let now = now_string();
        // Disabled source -> must not appear
        let src_id = sqlx::query(
            "INSERT INTO activity_sources(source_type, path, display_name, enabled, discovered, created_at, updated_at) VALUES('antigravity', '/nonexistent/ag-empty', 'Antigravity', 0, 0, ?, ?)",
        )
        .bind(&now)
        .bind(&now)
        .execute(&database.pool)
        .await
        .unwrap()
        .last_insert_rowid();
        assert!(compute_agent_breakdown(&database.pool, day1, day2)
            .await
            .is_empty());

        // Enable source and insert 3 evidence rows representing 2 unique sessions
        sqlx::query("UPDATE activity_sources SET enabled=1 WHERE id=?")
            .bind(src_id)
            .execute(&database.pool)
            .await
            .unwrap();
        for (key, sid) in [
            ("antigravity:cid-main:3", "cid-main"),
            ("antigravity:cid-main:6", "cid-main"),
            ("antigravity:cid-fallback", "cid-fallback"),
        ] {
            sqlx::query(
                "INSERT INTO activity_evidence(activity_date, source_id, source_type, source_key, project, summary, occurred_at, metadata_json, created_at, updated_at) VALUES('2027-01-01', ?, 'antigravity', ?, 'Worklog', 'done', '2027-01-01T02:03:00Z', ?, ?, ?)",
            )
            .bind(src_id)
            .bind(key)
            .bind(json!({"session_id": sid}).to_string())
            .bind(&now)
            .bind(&now)
            .execute(&database.pool)
            .await
            .unwrap();
        }
        let breakdown = compute_agent_breakdown(&database.pool, day1, day2).await;
        assert_eq!(breakdown.len(), 1);
        assert_eq!(breakdown[0].agent, "Antigravity");
        assert_eq!(breakdown[0].session_count, 2);

        database.pool.close().await;
        let _ = fs::remove_dir_all(root);
    }
}
