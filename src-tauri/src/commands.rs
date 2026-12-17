use crate::activity;
use crate::db::now_string;
use crate::error::{AppError, AppResult};
use crate::llm;
use crate::mail;
use crate::models::*;
use crate::reports;
use crate::secrets::{email_secret_key, is_masked, llm_secret_key, mask_secret};
use crate::templates::{build_context, render_template, validate_template};
use crate::AppState;
use chrono::{Datelike, Utc};
use chrono_tz::Asia::Shanghai;
use sqlx::{QueryBuilder, Row, Sqlite};
use std::path::PathBuf;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_autostart::ManagerExt;

fn clean_optional(value: Option<String>) -> Option<String> {
    value.and_then(|value| {
        let value = value.trim().to_string();
        (!value.is_empty()).then_some(value)
    })
}

fn require_text(value: Option<String>, field: &str, max: Option<usize>) -> AppResult<String> {
    let value = value.unwrap_or_default().trim().to_string();
    if value.is_empty() {
        return Err(AppError::validation(field, format!("{field} is required")));
    }
    if max.is_some_and(|limit| value.chars().count() > limit) {
        return Err(AppError::validation(field, format!("{field} is too long")));
    }
    Ok(value)
}

#[tauri::command]
pub async fn list_work_logs(
    state: State<'_, AppState>,
    page: Option<i64>,
    page_size: Option<i64>,
    search: Option<String>,
    project: Option<String>,
    origin: Option<String>,
) -> AppResult<PaginatedWorkLogs> {
    let page = page.unwrap_or(1).max(1);
    let page_size = page_size.unwrap_or(10).clamp(1, 100);
    query_work_logs_filtered(
        &state.db.pool,
        page,
        page_size,
        search.as_deref(),
        project.as_deref(),
        origin.as_deref(),
    )
    .await
}

async fn query_work_logs_filtered(
    pool: &sqlx::SqlitePool,
    page: i64,
    page_size: i64,
    search: Option<&str>,
    project: Option<&str>,
    origin: Option<&str>,
) -> AppResult<PaginatedWorkLogs> {
    let search_clean = search.map(str::trim).filter(|value| !value.is_empty());
    let project_clean = project.map(str::trim).filter(|value| !value.is_empty());
    let origin_clean = origin
        .map(str::trim)
        .filter(|value| *value == "auto" || *value == "manual");

    let mut count_qb = QueryBuilder::<Sqlite>::new("SELECT COUNT(*) FROM work_logs");
    let mut has_where = false;
    let push_where = |qb: &mut QueryBuilder<Sqlite>, has_where: &mut bool| {
        if *has_where {
            qb.push(" AND ");
        } else {
            qb.push(" WHERE ");
            *has_where = true;
        }
    };

    if let Some(q) = search_clean {
        let pattern = format!("%{q}%");
        push_where(&mut count_qb, &mut has_where);
        count_qb
            .push("(project LIKE ")
            .push_bind(pattern.clone())
            .push(" OR task LIKE ")
            .push_bind(pattern.clone())
            .push(" OR progress LIKE ")
            .push_bind(pattern.clone())
            .push(" OR COALESCE(result, '') LIKE ")
            .push_bind(pattern.clone())
            .push(" OR COALESCE(notes, '') LIKE ")
            .push_bind(pattern)
            .push(")");
    }
    if let Some(proj) = project_clean {
        push_where(&mut count_qb, &mut has_where);
        count_qb.push("project = ").push_bind(proj);
    }
    if let Some(orig) = origin_clean {
        push_where(&mut count_qb, &mut has_where);
        count_qb.push("origin = ").push_bind(orig);
    }

    let total: i64 = count_qb.build_query_scalar().fetch_one(pool).await?;

    let mut items_qb = QueryBuilder::<Sqlite>::new(
        "SELECT id, work_date, start_date, end_date, project, task, progress, result, blockers, hours, priority, notes, origin, auto_capture_date, manually_edited, git_commit_count, agent_session_count, pending_evidence_count, created_at, updated_at FROM work_logs",
    );
    let mut items_has_where = false;
    if let Some(q) = search_clean {
        let pattern = format!("%{q}%");
        push_where(&mut items_qb, &mut items_has_where);
        items_qb
            .push("(project LIKE ")
            .push_bind(pattern.clone())
            .push(" OR task LIKE ")
            .push_bind(pattern.clone())
            .push(" OR progress LIKE ")
            .push_bind(pattern.clone())
            .push(" OR COALESCE(result, '') LIKE ")
            .push_bind(pattern.clone())
            .push(" OR COALESCE(notes, '') LIKE ")
            .push_bind(pattern)
            .push(")");
    }
    if let Some(proj) = project_clean {
        push_where(&mut items_qb, &mut items_has_where);
        items_qb.push("project = ").push_bind(proj);
    }
    if let Some(orig) = origin_clean {
        push_where(&mut items_qb, &mut items_has_where);
        items_qb.push("origin = ").push_bind(orig);
    }
    items_qb
        .push(" ORDER BY start_date DESC, end_date DESC, id DESC LIMIT ")
        .push_bind(page_size)
        .push(" OFFSET ")
        .push_bind((page - 1) * page_size);

    let items: Vec<WorkLog> = items_qb.build_query_as().fetch_all(pool).await?;

    Ok(PaginatedWorkLogs {
        items,
        total,
        page,
        page_size,
        total_pages: ((total + page_size - 1) / page_size).max(1),
    })
}

#[tauri::command]
pub async fn list_work_log_projects(state: State<'_, AppState>) -> AppResult<Vec<String>> {
    let rows: Vec<(String,)> = sqlx::query_as(
        "SELECT project FROM work_logs WHERE TRIM(project) != '' \
         GROUP BY project ORDER BY MAX(start_date) DESC, COUNT(*) DESC, project ASC LIMIT 100",
    )
    .fetch_all(&state.db.pool)
    .await?;
    Ok(rows.into_iter().map(|r| r.0).collect())
}

#[tauri::command]
pub async fn get_month_work_log_activity(
    state: State<'_, AppState>,
    month: String,
) -> AppResult<Vec<MonthWorkLogActivity>> {
    let parts: Vec<&str> = month.split('-').collect();
    if parts.len() != 2 {
        return Err(AppError::validation(
            "month",
            "month must be formatted as YYYY-MM",
        ));
    }
    let year: i32 = parts[0]
        .parse()
        .map_err(|_| AppError::validation("month", "invalid year"))?;
    let month_num: u32 = parts[1]
        .parse()
        .map_err(|_| AppError::validation("month", "invalid month"))?;
    let first_day = chrono::NaiveDate::from_ymd_opt(year, month_num, 1)
        .ok_or_else(|| AppError::validation("month", "invalid calendar month"))?;
    let next_month_first = if month_num == 12 {
        chrono::NaiveDate::from_ymd_opt(year + 1, 1, 1)
    } else {
        chrono::NaiveDate::from_ymd_opt(year, month_num + 1, 1)
    }
    .ok_or_else(|| AppError::validation("month", "invalid next month"))?;
    let last_day = next_month_first - chrono::Duration::days(1);
    let first_str = first_day.format("%Y-%m-%d").to_string();
    let last_str = last_day.format("%Y-%m-%d").to_string();

    let logs = sqlx::query_as::<_, WorkLog>(
        "SELECT id, work_date, start_date, end_date, project, task, progress, result, blockers, hours, priority, notes, origin, auto_capture_date, manually_edited, git_commit_count, agent_session_count, pending_evidence_count, created_at, updated_at \
         FROM work_logs \
         WHERE (start_date BETWEEN ? AND ?) \
            OR (end_date BETWEEN ? AND ?) \
            OR (work_date BETWEEN ? AND ?) \
            OR (start_date <= ? AND end_date >= ?)",
    )
    .bind(&first_str)
    .bind(&last_str)
    .bind(&first_str)
    .bind(&last_str)
    .bind(&first_str)
    .bind(&last_str)
    .bind(&first_str)
    .bind(&last_str)
    .fetch_all(&state.db.pool)
    .await?;

    let mut result = Vec::new();
    let mut cursor = first_day;
    while cursor <= last_day {
        let day_str = cursor.format("%Y-%m-%d").to_string();
        let day_logs: Vec<&WorkLog> = logs
            .iter()
            .filter(|l| {
                l.start_date == day_str
                    || l.end_date == day_str
                    || l.work_date == day_str
                    || (day_str >= l.start_date && day_str <= l.end_date)
            })
            .collect();
        if !day_logs.is_empty() {
            let explicit_sum: f64 = day_logs
                .iter()
                .filter_map(|l| l.hours)
                .filter(|h| *h > 0.0)
                .sum();
            let unassigned_count = day_logs
                .iter()
                .filter(|l| l.hours.is_none_or(|h| h <= 0.0))
                .count();
            let total_hours = if unassigned_count == 0 {
                explicit_sum
            } else if explicit_sum > 0.0 {
                explicit_sum + (unassigned_count as f64 * 2.0)
            } else {
                8.0
            };
            result.push(MonthWorkLogActivity {
                date: day_str,
                count: day_logs.len() as i64,
                total_hours: (total_hours * 10.0).round() / 10.0,
            });
        }
        cursor += chrono::Duration::days(1);
    }

    Ok(result)
}

#[tauri::command]
pub async fn list_work_logs_by_date(
    state: State<'_, AppState>,
    date: String,
) -> AppResult<Vec<WorkLog>> {
    let items = sqlx::query_as::<_, WorkLog>(
        "SELECT id, work_date, start_date, end_date, project, task, progress, result, blockers, hours, priority, notes, origin, auto_capture_date, manually_edited, git_commit_count, agent_session_count, pending_evidence_count, created_at, updated_at \
         FROM work_logs \
         WHERE start_date = ? OR work_date = ? OR (? BETWEEN start_date AND end_date) \
         ORDER BY id DESC",
    )
    .bind(&date)
    .bind(&date)
    .bind(&date)
    .fetch_all(&state.db.pool)
    .await?;
    Ok(items)
}

#[tauri::command]
pub async fn get_month_work_log_dates(
    state: State<'_, AppState>,
    month: String,
) -> AppResult<Vec<String>> {
    let pattern = format!("{}%", month);
    let rows: Vec<(String,)> = sqlx::query_as(
        "SELECT DISTINCT start_date FROM work_logs WHERE start_date LIKE ? \
         UNION \
         SELECT DISTINCT work_date FROM work_logs WHERE work_date LIKE ? \
         UNION \
         SELECT DISTINCT end_date FROM work_logs WHERE end_date LIKE ?",
    )
    .bind(&pattern)
    .bind(&pattern)
    .bind(&pattern)
    .fetch_all(&state.db.pool)
    .await?;
    let dates = rows
        .into_iter()
        .map(|r| r.0)
        .filter(|d| !d.is_empty())
        .collect();
    Ok(dates)
}

fn classify_commit(summary: &str) -> &'static str {
    let mut s = summary.trim();
    while s.starts_with('[') {
        if let Some(idx) = s.find(']') {
            s = s[idx + 1..].trim();
        } else {
            break;
        }
    }
    while s.starts_with('(') {
        if let Some(idx) = s.find(')') {
            s = s[idx + 1..].trim();
        } else {
            break;
        }
    }
    let lower = s.to_lowercase();
    if lower.starts_with("fix")
        || lower.starts_with("bug")
        || lower.starts_with("hotfix")
        || lower.starts_with("patch")
        || lower.starts_with("revert")
        || lower.starts_with("修复")
        || lower.starts_with("解决")
        || lower.starts_with("缺陷")
        || lower.contains("bugfix")
    {
        return "fix";
    }

    if lower.starts_with("feat")
        || lower.starts_with("feature")
        || lower.starts_with("add")
        || lower.starts_with("new")
        || lower.starts_with("新增")
        || lower.starts_with("新功能")
        || lower.starts_with("创建")
    {
        return "feature";
    }

    if lower.starts_with("refactor")
        || lower.starts_with("perf")
        || lower.starts_with("opt")
        || lower.starts_with("upgrade")
        || lower.starts_with("improve")
        || lower.starts_with("update")
        || lower.starts_with("style")
        || lower.starts_with("clean")
        || lower.starts_with("优化")
        || lower.starts_with("重构")
        || lower.starts_with("升级")
        || lower.starts_with("改进")
        || lower.starts_with("调整")
        || lower.starts_with("完善")
    {
        return "optimize";
    }

    "other"
}

#[tauri::command]
pub async fn get_work_report_summary(
    state: State<'_, AppState>,
    anchor_date: Option<String>,
) -> AppResult<WorkReportSummary> {
    let today = if let Some(ref d) = anchor_date {
        reports::parse_date(d, "anchor_date")?
    } else {
        Utc::now().with_timezone(&Shanghai).date_naive()
    };

    let days_from_monday = today.weekday().num_days_from_monday() as i64;
    let monday = today - chrono::Duration::days(days_from_monday);
    let sunday = monday + chrono::Duration::days(6);

    let monday_str = monday.format("%Y-%m-%d").to_string();
    let sunday_str = sunday.format("%Y-%m-%d").to_string();

    let logs = sqlx::query_as::<_, WorkLog>(
        "SELECT id, work_date, start_date, end_date, project, task, progress, result, blockers, hours, priority, notes, origin, auto_capture_date, manually_edited, git_commit_count, agent_session_count, pending_evidence_count, created_at, updated_at \
         FROM work_logs \
         WHERE (start_date BETWEEN ? AND ?) \
            OR (end_date BETWEEN ? AND ?) \
            OR (work_date BETWEEN ? AND ?) \
            OR (? BETWEEN start_date AND end_date)",
    )
    .bind(&monday_str)
    .bind(&sunday_str)
    .bind(&monday_str)
    .bind(&sunday_str)
    .bind(&monday_str)
    .bind(&sunday_str)
    .bind(&monday_str)
    .fetch_all(&state.db.pool)
    .await?;

    let day_names = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];
    let mut daily_stats = Vec::new();
    let mut week_total_hours = 0.0;
    let mut active_days = 0;
    let mut total_tasks = 0;
    let mut project_hours_map: std::collections::HashMap<String, (f64, i64)> =
        std::collections::HashMap::new();

    for i in 0..7 {
        let current_date = monday + chrono::Duration::days(i);
        let current_str = current_date.format("%Y-%m-%d").to_string();
        let is_today = current_date == today;

        let day_logs: Vec<&WorkLog> = logs
            .iter()
            .filter(|l| {
                l.start_date == current_str
                    || l.end_date == current_str
                    || l.work_date == current_str
                    || (current_str >= l.start_date && current_str <= l.end_date)
            })
            .collect();

        let day_tasks = day_logs.len() as i64;
        let day_hours: f64 = if day_tasks == 0 {
            0.0
        } else {
            let explicit_sum: f64 = day_logs
                .iter()
                .filter_map(|l| l.hours)
                .filter(|h| *h > 0.0)
                .sum();
            let unassigned_count = day_logs
                .iter()
                .filter(|l| l.hours.is_none_or(|h| h <= 0.0))
                .count();

            let total_for_day = if unassigned_count == 0 {
                explicit_sum
            } else if explicit_sum > 0.0 {
                explicit_sum + (unassigned_count as f64 * 2.0)
            } else {
                8.0
            };

            let unassigned_share = if unassigned_count > 0 {
                (total_for_day - explicit_sum) / (unassigned_count as f64)
            } else {
                0.0
            };

            for log in &day_logs {
                let log_h = if let Some(h) = log.hours {
                    if h > 0.0 {
                        h
                    } else {
                        unassigned_share
                    }
                } else {
                    unassigned_share
                };

                if log.project == "多项目" || log.origin == "auto" {
                    let evidence_projects: Vec<(String, i64)> = sqlx::query_as::<_, (String, i64)>(
                        "SELECT project, COUNT(*) as cnt FROM activity_evidence WHERE activity_date = ? GROUP BY project",
                    )
                    .bind(&current_str)
                    .fetch_all(&state.db.pool)
                    .await
                    .unwrap_or_default();

                    if !evidence_projects.is_empty() {
                        let total_cnt: i64 = evidence_projects.iter().map(|(_, c)| *c).sum();
                        for (proj, cnt) in evidence_projects {
                            let share = if total_cnt > 0 {
                                (cnt as f64 / total_cnt as f64) * log_h
                            } else {
                                log_h
                            };
                            let entry = project_hours_map.entry(proj).or_insert((0.0, 0));
                            entry.0 += share;
                            entry.1 += cnt;
                        }
                        continue;
                    }
                }

                let entry = project_hours_map
                    .entry(log.project.clone())
                    .or_insert((0.0, 0));
                entry.0 += log_h;
                entry.1 += 1;
            }

            total_for_day
        };

        if day_hours > 0.0 || day_tasks > 0 {
            active_days += 1;
        }
        week_total_hours += day_hours;
        total_tasks += day_tasks;

        daily_stats.push(DailyWorkStat {
            date: current_str,
            day_name: day_names[i as usize].to_string(),
            total_hours: (day_hours * 10.0).round() / 10.0,
            task_count: day_tasks,
            is_today,
        });
    }

    let mut top_projects: Vec<ProjectHourStat> = project_hours_map
        .into_iter()
        .map(|(project, (hours, count))| {
            let percentage = if week_total_hours > 0.0 {
                (hours / week_total_hours * 1000.0).round() / 10.0
            } else {
                0.0
            };
            ProjectHourStat {
                project,
                hours: (hours * 10.0).round() / 10.0,
                percentage,
                count,
            }
        })
        .collect();

    top_projects.sort_by(|a, b| {
        b.hours
            .partial_cmp(&a.hours)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let week_avg_hours = if active_days > 0 {
        ((week_total_hours / active_days as f64) * 10.0).round() / 10.0
    } else {
        0.0
    };

    let log_agent_sessions: i64 = logs.iter().map(|l| l.agent_session_count).sum();
    let agent_stats = activity::compute_agent_breakdown(&state.db.pool, monday, sunday).await;
    let agent_detected_sessions: i64 = agent_stats.iter().map(|s| s.session_count).sum();
    let agent_total_hours =
        (agent_stats.iter().map(|s| s.duration_hours).sum::<f64>() * 10.0).round() / 10.0;
    let agent_sessions = agent_detected_sessions.max(log_agent_sessions);

    let commit_summaries: Vec<String> = sqlx::query_scalar(
        "SELECT summary FROM activity_evidence WHERE source_type = 'git' AND (activity_date BETWEEN ? AND ?)",
    )
    .bind(&monday_str)
    .bind(&sunday_str)
    .fetch_all(&state.db.pool)
    .await
    .unwrap_or_default();

    let log_git_commits: i64 = logs.iter().map(|l| l.git_commit_count).sum();

    let mut git_commits = GitCommitBreakdown::default();
    if !commit_summaries.is_empty() {
        git_commits.total = commit_summaries.len() as i64;
        for summary in &commit_summaries {
            match classify_commit(summary) {
                "fix" => git_commits.fixes += 1,
                "feature" => git_commits.features += 1,
                "optimize" => git_commits.optimizations += 1,
                _ => git_commits.others += 1,
            }
        }
    } else if log_git_commits > 0 {
        git_commits.total = log_git_commits;
        git_commits.others = log_git_commits;
    }

    Ok(WorkReportSummary {
        week_total_hours: (week_total_hours * 10.0).round() / 10.0,
        week_avg_hours,
        active_days,
        total_tasks,
        daily_stats,
        top_projects,
        git_commits,
        agent_sessions,
        agent_total_hours,
        agent_stats,
    })
}

#[tauri::command]
pub async fn create_work_log(
    state: State<'_, AppState>,
    payload: WorkLogInput,
) -> AppResult<WorkLog> {
    let start = payload
        .start_date
        .or(payload.work_date)
        .ok_or_else(|| AppError::validation("start_date", "start_date is required"))?;
    let end = payload.end_date.unwrap_or_else(|| start.clone());
    let start_date = reports::parse_date(&start, "start_date")?;
    let end_date = reports::parse_date(&end, "end_date")?;
    if end_date < start_date {
        return Err(AppError::validation(
            "end_date",
            "end_date must be on or after start_date",
        ));
    }
    validate_hours(payload.hours)?;
    let priority = validate_priority(payload.priority.as_deref().unwrap_or("medium"))?;
    let project = require_text(payload.project, "project", Some(160))?;
    let task = require_text(payload.task, "task", Some(240))?;
    let progress = require_text(payload.progress, "progress", None)?;
    let now = now_string();
    let id = sqlx::query(
        "INSERT INTO work_logs(work_date, start_date, end_date, project, task, progress, result, blockers, hours, priority, notes, created_at, updated_at) \
         VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&start)
    .bind(&start)
    .bind(&end)
    .bind(project)
    .bind(task)
    .bind(progress)
    .bind(clean_optional(payload.result))
    .bind(clean_optional(payload.blockers))
    .bind(payload.hours)
    .bind(priority)
    .bind(clean_optional(payload.notes))
    .bind(&now)
    .bind(&now)
    .execute(&state.db.pool)
    .await?
    .last_insert_rowid();
    load_work_log(&state, id).await
}

#[tauri::command]
pub async fn update_work_log(
    state: State<'_, AppState>,
    id: i64,
    payload: WorkLogInput,
) -> AppResult<WorkLog> {
    let current = load_work_log(&state, id).await?;
    let start = payload
        .start_date
        .or(payload.work_date)
        .unwrap_or(current.start_date);
    let end = payload.end_date.unwrap_or(current.end_date);
    let start_date = reports::parse_date(&start, "start_date")?;
    let end_date = reports::parse_date(&end, "end_date")?;
    if end_date < start_date {
        return Err(AppError::validation(
            "end_date",
            "end_date must be on or after start_date",
        ));
    }
    validate_hours(payload.hours)?;
    let priority = validate_priority(payload.priority.as_deref().unwrap_or(&current.priority))?;
    let project = require_text(
        payload.project.or(Some(current.project)),
        "project",
        Some(160),
    )?;
    let task = require_text(payload.task.or(Some(current.task)), "task", Some(240))?;
    let progress = require_text(
        payload.progress.or(Some(current.progress)),
        "progress",
        None,
    )?;
    let now = now_string();
    sqlx::query(
        "UPDATE work_logs SET work_date=?, start_date=?, end_date=?, project=?, task=?, progress=?, result=?, blockers=?, hours=?, priority=?, notes=?, manually_edited=CASE WHEN origin='auto' THEN 1 ELSE manually_edited END, updated_at=? WHERE id=?",
    )
    .bind(&start)
    .bind(&start)
    .bind(&end)
    .bind(project)
    .bind(task)
    .bind(progress)
    .bind(clean_optional(payload.result))
    .bind(clean_optional(payload.blockers))
    .bind(payload.hours)
    .bind(priority)
    .bind(clean_optional(payload.notes))
    .bind(&now)
    .bind(id)
    .execute(&state.db.pool)
    .await?;
    load_work_log(&state, id).await
}

#[tauri::command]
pub async fn delete_work_log(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    let result = sqlx::query("DELETE FROM work_logs WHERE id=?")
        .bind(id)
        .execute(&state.db.pool)
        .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::not_found("Work log"));
    }
    Ok(())
}

#[tauri::command]
pub async fn chat_modify_work_log(
    state: State<'_, AppState>,
    payload: ChatModifyWorkLogInput,
) -> AppResult<WorkLogDialogueResponse> {
    if payload.messages.is_empty() {
        return Err(AppError::validation("messages", "Messages cannot be empty"));
    }
    let last_user_msg = payload
        .messages
        .iter()
        .rev()
        .find(|m| m.role == "user")
        .ok_or_else(|| AppError::validation("messages", "Last message must be from user"))?;
    if last_user_msg.content.trim().is_empty() {
        return Err(AppError::validation(
            "messages",
            "User message cannot be empty",
        ));
    }

    let config = llm::config_for_feature(&state.db.pool, &state.secrets, "chat_modify_log").await?;
    let config = llm::require_config(config.as_ref())?;

    let mut target_ids = Vec::new();
    if let Some(ids) = payload.target_log_ids {
        for id in ids {
            if !target_ids.contains(&id) {
                target_ids.push(id);
            }
        }
    }
    if let Some(single_id) = payload.target_log_id {
        if !target_ids.contains(&single_id) {
            target_ids.push(single_id);
        }
    }

    let mut candidates: Vec<WorkLog> = Vec::new();

    for &id in &target_ids {
        if let Ok(target) = load_work_log(&state, id).await {
            candidates.push(target);
        }
    }
    if let Some(editing_id) = payload.current_editing_id {
        if candidates.iter().all(|l| l.id != editing_id) {
            if let Ok(editing) = load_work_log(&state, editing_id).await {
                candidates.push(editing);
            }
        }
    }

    let recent = sqlx::query_as::<_, WorkLog>(
        "SELECT id, work_date, start_date, end_date, project, task, progress, result, blockers, hours, priority, notes, origin, auto_capture_date, manually_edited, git_commit_count, agent_session_count, pending_evidence_count, created_at, updated_at \
         FROM work_logs ORDER BY start_date DESC, end_date DESC, id DESC LIMIT 30",
    )
    .fetch_all(&state.db.pool)
    .await?;

    for item in recent {
        if candidates.iter().all(|l| l.id != item.id) {
            candidates.push(item);
        }
    }

    let today = Utc::now()
        .with_timezone(&Shanghai)
        .format("%Y-%m-%d")
        .to_string();

    llm::chat_modify_work_log(
        config,
        &today,
        payload.current_editing_id,
        &target_ids,
        &candidates,
        &payload.messages,
    )
    .await
}

async fn load_work_log(state: &AppState, id: i64) -> AppResult<WorkLog> {
    sqlx::query_as::<_, WorkLog>(
        "SELECT id, work_date, start_date, end_date, project, task, progress, result, blockers, hours, priority, notes, origin, auto_capture_date, manually_edited, git_commit_count, agent_session_count, pending_evidence_count, created_at, updated_at FROM work_logs WHERE id=?",
    )
    .bind(id)
    .fetch_optional(&state.db.pool)
    .await?
    .ok_or_else(|| AppError::not_found("Work log"))
}

fn validate_hours(hours: Option<f64>) -> AppResult<()> {
    if hours.is_some_and(|hours| !(0.0..=24.0).contains(&hours)) {
        return Err(AppError::validation(
            "hours",
            "hours must be between 0 and 24",
        ));
    }
    Ok(())
}

fn validate_priority(priority: &str) -> AppResult<String> {
    match priority {
        "low" | "medium" | "high" | "urgent" => Ok(priority.into()),
        _ => Err(AppError::validation("priority", "Unsupported priority")),
    }
}

#[tauri::command]
pub async fn list_templates(
    state: State<'_, AppState>,
    template_type: Option<String>,
) -> AppResult<Vec<Template>> {
    if let Some(template_type) = template_type {
        reports::validate_report_type(&template_type)?;
        Ok(sqlx::query_as::<_, Template>(
            "SELECT id, name, template_type, content, is_default, created_at, updated_at FROM templates WHERE template_type=? ORDER BY is_default DESC, updated_at DESC",
        )
        .bind(template_type)
        .fetch_all(&state.db.pool)
        .await?)
    } else {
        Ok(sqlx::query_as::<_, Template>(
            "SELECT id, name, template_type, content, is_default, created_at, updated_at FROM templates ORDER BY template_type, is_default DESC, updated_at DESC",
        )
        .fetch_all(&state.db.pool)
        .await?)
    }
}

#[tauri::command]
pub async fn create_template(
    state: State<'_, AppState>,
    payload: TemplateInput,
) -> AppResult<Template> {
    let name = require_text(payload.name, "name", Some(160))?;
    let template_type = payload
        .template_type
        .ok_or_else(|| AppError::validation("template_type", "template_type is required"))?;
    reports::validate_report_type(&template_type)?;
    let content = require_text(payload.content, "content", None)?;
    validate_template(&content)?;
    let is_default = payload.is_default.unwrap_or(false);
    let mut transaction = state.db.pool.begin().await?;
    if is_default {
        sqlx::query("UPDATE templates SET is_default=0 WHERE template_type=?")
            .bind(&template_type)
            .execute(&mut *transaction)
            .await?;
    }
    let now = now_string();
    let id = sqlx::query(
        "INSERT INTO templates(name, template_type, content, is_default, created_at, updated_at) VALUES(?, ?, ?, ?, ?, ?)",
    )
    .bind(name)
    .bind(template_type)
    .bind(content)
    .bind(is_default)
    .bind(&now)
    .bind(&now)
    .execute(&mut *transaction)
    .await?
    .last_insert_rowid();
    transaction.commit().await?;
    load_template(&state, id).await
}

#[tauri::command]
pub async fn update_template(
    state: State<'_, AppState>,
    id: i64,
    payload: TemplateInput,
) -> AppResult<Template> {
    let current = load_template(&state, id).await?;
    let name = require_text(payload.name.or(Some(current.name)), "name", Some(160))?;
    let template_type = payload
        .template_type
        .unwrap_or(current.template_type.clone());
    reports::validate_report_type(&template_type)?;
    let content = require_text(payload.content.or(Some(current.content)), "content", None)?;
    validate_template(&content)?;
    let is_default = payload.is_default.unwrap_or(current.is_default);
    if current.template_type != template_type {
        let in_use: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM report_schedules WHERE template_id=?")
                .bind(id)
                .fetch_one(&state.db.pool)
                .await?;
        if in_use > 0 {
            return Err(AppError::new(
                "conflict",
                "Template type cannot change while used by a report schedule",
            ));
        }
    }
    if current.is_default && !is_default {
        return Err(AppError::new(
            "conflict",
            "A default template cannot be unset; select another default template instead",
        ));
    }
    let mut transaction = state.db.pool.begin().await?;
    if is_default {
        sqlx::query("UPDATE templates SET is_default=0 WHERE template_type=? AND id!=?")
            .bind(&template_type)
            .bind(id)
            .execute(&mut *transaction)
            .await?;
    }
    sqlx::query("UPDATE templates SET name=?, template_type=?, content=?, is_default=?, updated_at=? WHERE id=?")
        .bind(name)
        .bind(template_type)
        .bind(content)
        .bind(is_default)
        .bind(now_string())
        .bind(id)
        .execute(&mut *transaction)
        .await?;
    transaction.commit().await?;
    load_template(&state, id).await
}

#[tauri::command]
pub async fn delete_template(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    let template = load_template(&state, id).await?;
    if template.is_default {
        return Err(AppError::new(
            "conflict",
            "Default templates cannot be deleted",
        ));
    }
    let mut transaction = state.db.pool.begin().await?;
    sqlx::query("UPDATE report_schedules SET template_id=NULL WHERE template_id=?")
        .bind(id)
        .execute(&mut *transaction)
        .await?;
    sqlx::query("DELETE FROM templates WHERE id=?")
        .bind(id)
        .execute(&mut *transaction)
        .await?;
    transaction.commit().await?;
    Ok(())
}

async fn load_template(state: &AppState, id: i64) -> AppResult<Template> {
    sqlx::query_as::<_, Template>(
        "SELECT id, name, template_type, content, is_default, created_at, updated_at FROM templates WHERE id=?",
    )
    .bind(id)
    .fetch_optional(&state.db.pool)
    .await?
    .ok_or_else(|| AppError::not_found("Template"))
}

#[tauri::command]
pub async fn import_template_example(
    state: State<'_, AppState>,
    payload: TemplateImportInput,
) -> AppResult<TemplateTransformResponse> {
    reports::validate_report_type(&payload.template_type)?;
    if payload.example_content.trim().chars().count() < 20 {
        return Err(AppError::validation(
            "example_content",
            "Example must contain at least 20 characters",
        ));
    }
    let config = llm::config_for_feature(&state.db.pool, &state.secrets, "template_ai").await?;
    let generated = llm::template_from_example(
        config.as_ref(),
        &payload.template_type,
        &payload.example_content,
    )
    .await?;
    validate_template(&generated.content)?;
    Ok(TemplateTransformResponse {
        template_type: payload.template_type,
        content: generated.content,
        used_llm: generated.used_llm,
    })
}

#[tauri::command]
pub async fn optimize_template(
    state: State<'_, AppState>,
    payload: TemplateOptimizeInput,
) -> AppResult<TemplateTransformResponse> {
    reports::validate_report_type(&payload.template_type)?;
    validate_template(&payload.content)?;
    if payload.optimization_request.trim().chars().count() < 2 {
        return Err(AppError::validation(
            "optimization_request",
            "Optimization request is too short",
        ));
    }
    let config = llm::config_for_feature(&state.db.pool, &state.secrets, "template_ai").await?;
    let optimized = llm::optimize_template(
        config.as_ref(),
        &payload.template_type,
        &payload.content,
        payload.optimization_request.trim(),
    )
    .await?;
    validate_template(&optimized.content)?;
    Ok(TemplateTransformResponse {
        template_type: payload.template_type,
        content: optimized.content,
        used_llm: optimized.used_llm,
    })
}

#[tauri::command]
pub async fn preview_template_sample(
    payload: TemplatePreviewInput,
) -> AppResult<TemplatePreviewResponse> {
    reports::validate_report_type(&payload.template_type)?;
    let now = now_string();
    let sample_logs = vec![
        WorkLog {
            id: 1,
            work_date: "2026-12-15".into(),
            start_date: "2026-12-15".into(),
            end_date: "2026-12-15".into(),
            project: "核心工作台".into(),
            task: "完成数据查询筛选与索引优化".into(),
            progress: "上线关键字搜索、项目筛选与按日聚合统计接口，响应耗时下降 60%".into(),
            result: Some("核心列表查询 P95 降至 18ms，已合并至主干".into()),
            blockers: None,
            hours: Some(5.5),
            priority: "high".into(),
            notes: Some("补充了 6 个边界单元测试".into()),
            origin: "auto".into(),
            auto_capture_date: Some("2026-12-15".into()),
            manually_edited: false,
            git_commit_count: 4,
            agent_session_count: 2,
            pending_evidence_count: 0,
            created_at: now.clone(),
            updated_at: now.clone(),
        },
        WorkLog {
            id: 2,
            work_date: "2026-12-16".into(),
            start_date: "2026-12-16".into(),
            end_date: "2026-12-16".into(),
            project: "报告引擎".into(),
            task: "联调自动邮件投递与 DOCX 排版样式".into(),
            progress: "修复复杂 Markdown 表格导出列宽问题，并完成定时发送冒烟验证".into(),
            result: Some("周报导出和 SMTP 投递链路稳定可用".into()),
            blockers: Some("待确认财务部月报模板的字段顺序".into()),
            hours: Some(4.0),
            priority: "medium".into(),
            notes: None,
            origin: "manual".into(),
            auto_capture_date: None,
            manually_edited: false,
            git_commit_count: 0,
            agent_session_count: 0,
            pending_evidence_count: 0,
            created_at: now.clone(),
            updated_at: now.clone(),
        },
    ];
    let sample_ai = "## 本周期核心进展\n\n- **核心工作台**：完成数据筛选与按日聚合统计接口，列表查询 P95 降至 18ms。\n- **报告引擎**：修复 DOCX 表格导出列宽并验证定时邮件投递链路。\n\n## 风险与后续计划\n\n- 待与业务方确认月报模板字段顺序，完成后切换默认模板。".to_string();
    let context = build_context(
        &payload.template_type,
        "2026-12-14",
        "2026-12-20",
        &sample_logs,
        sample_ai,
        "2026-12-17 18:00".into(),
    );
    let rendered_markdown = render_template(&payload.content, &context)?;
    Ok(TemplatePreviewResponse { rendered_markdown })
}

#[tauri::command]
pub async fn list_reports(state: State<'_, AppState>) -> AppResult<Vec<Report>> {
    reports::list_reports(&state.db.pool).await
}

#[tauri::command]
pub async fn list_sent_report_ids(state: State<'_, AppState>) -> AppResult<Vec<i64>> {
    let rows: Vec<(i64,)> = sqlx::query_as(
        "SELECT DISTINCT report_id FROM report_email_deliveries WHERE status = 'sent'",
    )
    .fetch_all(&state.db.pool)
    .await?;
    Ok(rows.into_iter().map(|r| r.0).collect())
}

#[tauri::command]
pub async fn update_report(
    state: State<'_, AppState>,
    id: i64,
    payload: ReportUpdateInput,
) -> AppResult<Report> {
    let current = reports::load_report(&state.db.pool, id).await?;
    let title = payload.title.unwrap_or(current.title).trim().to_string();
    let content = payload
        .content_markdown
        .unwrap_or(current.content_markdown)
        .trim()
        .to_string();
    if title.is_empty() || content.is_empty() {
        return Err(AppError::validation(
            "content_markdown",
            "Report title and content are required",
        ));
    }
    let status = payload.status.unwrap_or(current.status);
    let now = now_string();
    sqlx::query(
        "UPDATE reports SET title=?, content_markdown=?, status=?, edited_at=?, updated_at=? WHERE id=?",
    )
    .bind(title)
    .bind(content)
    .bind(status)
    .bind(&now)
    .bind(&now)
    .bind(id)
    .execute(&state.db.pool)
    .await?;
    reports::load_report(&state.db.pool, id).await
}

#[tauri::command]
pub async fn delete_report(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    let result = sqlx::query("DELETE FROM reports WHERE id=?")
        .bind(id)
        .execute(&state.db.pool)
        .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::not_found("Report"));
    }
    Ok(())
}

#[tauri::command]
pub async fn optimize_report(
    state: State<'_, AppState>,
    id: i64,
    payload: ReportOptimizeInput,
) -> AppResult<ReportOptimizeResponse> {
    let report = reports::load_report(&state.db.pool, id).await?;
    if payload.optimization_request.trim().chars().count() < 2 {
        return Err(AppError::validation(
            "optimization_request",
            "Optimization request is too short",
        ));
    }
    let config = llm::config_for_feature(&state.db.pool, &state.secrets, "optimize_report").await?;
    let optimized = llm::optimize_report(
        config.as_ref(),
        &report.report_type,
        &report.period_start,
        &report.period_end,
        &payload.content,
        payload.optimization_request.trim(),
    )
    .await?;
    Ok(ReportOptimizeResponse {
        report_id: id,
        content: optimized.content,
        used_llm: optimized.used_llm,
    })
}

#[tauri::command]
pub async fn generate_report(
    state: State<'_, AppState>,
    payload: ReportGenerateInput,
) -> AppResult<GenerateResponse> {
    reports::generate(
        &state.db.pool,
        &state.secrets,
        &state.active_generations,
        payload,
    )
    .await
}

#[tauri::command]
pub async fn start_report_generation(
    app: AppHandle,
    state: State<'_, AppState>,
    payload: ReportGenerateInput,
) -> AppResult<GenerationTaskStatus> {
    reports::validate_report_type(&payload.report_type)?;
    let (period_start, period_end) = reports::resolve_period(
        &payload.report_type,
        payload.anchor_date.as_deref(),
        payload.period_start.as_deref(),
        payload.period_end.as_deref(),
    )?;
    let config = llm::config_for_feature(&state.db.pool, &state.secrets, &payload.report_type).await?;
    let is_xcli = config.as_ref().map(|c| c.provider.as_str()) == Some("xcli");

    if !is_xcli {
        let pool = state.db.pool.clone();
        let secrets = state.secrets.clone();
        let active = state.active_generations.clone();
        let app_handle = app.clone();
        let payload_clone = payload.clone();

        tokio::spawn(async move {
            match reports::generate(&pool, &secrets, &active, payload_clone).await {
                Ok(resp) => {
                    let _ = app_handle.emit(
                        "xcli:completed",
                        serde_json::json!({
                            "task_id": resp.task_id,
                            "report": resp.report,
                        }),
                    );
                }
                Err(err) => {
                    let _ = app_handle.emit(
                        "xcli:failed",
                        serde_json::json!({
                            "task_id": 0,
                            "error": err.message,
                        }),
                    );
                }
            }
        });

        return Ok(GenerationTaskStatus {
            id: 0,
            report_type: payload.report_type,
            period_start,
            period_end,
            status: "running".into(),
            message: None,
            report_id: None,
            xcli_task_id: None,
            last_seq: 0,
            step_progress: Some("正在生成报告...".into()),
            title: None,
        });
    }

    let xcli_path = crate::xcli::resolve_xcli_path(config.as_ref());
    let template =
        crate::reports::get_template(&state.db.pool, &payload.report_type, payload.template_id)
            .await?;
    let base_title = if period_start == period_end {
        format!(
            "{} {}",
            period_start,
            crate::templates::report_title(&payload.report_type)
        )
    } else {
        format!(
            "{} 至 {} {}",
            period_start,
            period_end,
            crate::templates::report_title(&payload.report_type)
        )
    };
    let title = reports::resolve_unique_title(&state.db.pool, &base_title, None).await?;

    let logs = sqlx::query_as::<_, WorkLog>(
        "SELECT id, work_date, start_date, end_date, project, task, progress, result, blockers, hours, priority, notes, origin, auto_capture_date, manually_edited, git_commit_count, agent_session_count, pending_evidence_count, created_at, updated_at \
         FROM work_logs WHERE end_date >= ? AND start_date <= ? ORDER BY start_date, end_date, id",
    )
    .bind(&period_start)
    .bind(&period_end)
    .fetch_all(&state.db.pool)
    .await?;

    let now = now_string();
    let generation_task_id = sqlx::query(
        "INSERT INTO generation_tasks(report_type, period_start, period_end, template_id, title, overwrite, status, step_progress, created_at, updated_at) \
         VALUES(?, ?, ?, ?, ?, ?, 'pending', '正在准备工作项...', ?, ?)",
    )
    .bind(&payload.report_type)
    .bind(&period_start)
    .bind(&period_end)
    .bind(template.id)
    .bind(&title)
    .bind(payload.overwrite)
    .bind(&now)
    .bind(&now)
    .execute(&state.db.pool)
    .await?
    .last_insert_rowid();

    let unique_id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let task_dir = std::env::temp_dir().join(format!(
        "worklog-xcli-task-{}-{}",
        generation_task_id, unique_id
    ));
    std::fs::create_dir_all(&task_dir)?;
    let work_items_file = task_dir.join("work-items.json");
    tokio::fs::write(&work_items_file, serde_json::to_string_pretty(&logs)?).await?;

    let goal = crate::xcli::build_report_goal(
        &payload.report_type,
        &period_start,
        &period_end,
        Some(&template.content),
    );

    let mut metadata = std::collections::HashMap::new();
    metadata.insert("app".into(), "worklog".into());
    metadata.insert("report_id".into(), generation_task_id.to_string());
    metadata.insert(
        "report_type".into(),
        match payload.report_type.as_str() {
            "daily_report" => "daily",
            "weekly_report" => "weekly",
            "monthly_report" => "monthly",
            "performance_review" => "performance",
            other => other,
        }
        .into(),
    );

    let (agent, agents) = if let Some(cfg) = config.as_ref() {
        let m = cfg.model.trim();
        if m.is_empty() {
            (None, Vec::new())
        } else if m.contains(',') {
            (
                None,
                m.split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect(),
            )
        } else {
            (Some(m.to_string()), Vec::new())
        }
    } else {
        (None, Vec::new())
    };
    let timeout_sec = config.as_ref().map(|c| c.timeout_seconds as u64);

    let xcli_req = crate::xcli::XcliRequest {
        version: 1,
        capability: "ask".into(),
        permission: Some("read".into()),
        goal,
        agent,
        agents,
        timeout_sec,
        inputs: vec![work_items_file.display().to_string()],
        schema: Some(crate::xcli::report_json_schema()),
        metadata,
    };

    let submit_res = crate::xcli::submit_task(&xcli_path, &xcli_req).await;
    let xcli_task_id = match submit_res {
        Ok(id) => id,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&task_dir);
            let now = now_string();
            let _ = sqlx::query(
                "UPDATE generation_tasks SET status='failed', message=?, step_progress='启动失败', updated_at=? WHERE id=?",
            )
            .bind(&e.message)
            .bind(&now)
            .bind(generation_task_id)
            .execute(&state.db.pool)
            .await;
            return Err(e);
        }
    };

    let now = now_string();
    sqlx::query(
        "UPDATE generation_tasks SET xcli_task_id=?, status='running', prompt_inputs=?, step_progress='任务已启动，正在规划...', updated_at=? WHERE id=?",
    )
    .bind(&xcli_task_id)
    .bind(work_items_file.display().to_string())
    .bind(&now)
    .bind(generation_task_id)
    .execute(&state.db.pool)
    .await?;

    let pool_clone = state.db.pool.clone();
    let xcli_path_clone = xcli_path.clone();
    let app_handle = app.clone();
    let task_id_val = generation_task_id;
    let xcli_id_val = xcli_task_id.clone();

    tokio::spawn(async move {
        let app_handle_for_progress = app_handle.clone();
        let xcli_id_for_progress = xcli_id_val.clone();
        let res = crate::xcli::execute_task_lifecycle(
            &pool_clone,
            &xcli_path_clone,
            task_id_val,
            move |status, progress| {
                let _ = app_handle_for_progress.emit(
                    "xcli:progress",
                    serde_json::json!({
                        "task_id": task_id_val,
                        "xcli_task_id": xcli_id_for_progress,
                        "status": status,
                        "progress": progress,
                    }),
                );
            },
        )
        .await;

        let _ = std::fs::remove_dir_all(&task_dir);

        match res {
            Ok(report) => {
                let _ = app_handle.emit(
                    "xcli:completed",
                    serde_json::json!({
                        "task_id": task_id_val,
                        "xcli_task_id": xcli_id_val,
                        "report": report,
                    }),
                );
            }
            Err(err) => {
                if err.code == "task_cancelled" {
                    let _ = app_handle.emit(
                        "xcli:cancelled",
                        serde_json::json!({
                            "task_id": task_id_val,
                            "xcli_task_id": xcli_id_val,
                        }),
                    );
                } else {
                    let _ = app_handle.emit(
                        "xcli:failed",
                        serde_json::json!({
                            "task_id": task_id_val,
                            "xcli_task_id": xcli_id_val,
                            "error": err.message,
                        }),
                    );
                }
            }
        }
    });

    Ok(GenerationTaskStatus {
        id: generation_task_id,
        report_type: payload.report_type,
        period_start,
        period_end,
        status: "running".into(),
        message: None,
        report_id: None,
        xcli_task_id: Some(xcli_task_id),
        last_seq: 0,
        step_progress: Some("任务已启动，正在规划...".into()),
        title: Some(title),
    })
}

#[tauri::command]
pub async fn get_active_generation_task(
    state: State<'_, AppState>,
) -> AppResult<Option<GenerationTaskStatus>> {
    let task = sqlx::query_as::<_, GenerationTask>(
        "SELECT id, report_type, period_start, period_end, status, message, report_id, completed_at, created_at, updated_at, \
         xcli_task_id, last_seq, step_progress, prompt_inputs, template_id, title, overwrite \
         FROM generation_tasks WHERE status IN ('pending', 'running', 'cancelling') ORDER BY id DESC LIMIT 1",
    )
    .fetch_optional(&state.db.pool)
    .await?;

    Ok(task.map(|t| GenerationTaskStatus {
        id: t.id,
        report_type: t.report_type,
        period_start: t.period_start,
        period_end: t.period_end,
        status: t.status,
        message: t.message,
        report_id: t.report_id,
        xcli_task_id: t.xcli_task_id,
        last_seq: t.last_seq.unwrap_or(0),
        step_progress: t.step_progress,
        title: t.title,
    }))
}

#[tauri::command]
pub async fn cancel_generation_task(
    app: AppHandle,
    state: State<'_, AppState>,
    task_id: i64,
) -> AppResult<()> {
    let report_type = sqlx::query_scalar::<_, String>(
        "SELECT report_type FROM generation_tasks WHERE id=?",
    )
    .bind(task_id)
    .fetch_optional(&state.db.pool)
    .await?;
    let config = if let Some(ref rt) = report_type {
        llm::config_for_feature(&state.db.pool, &state.secrets, rt).await?
    } else {
        llm::active_config(&state.db.pool, &state.secrets).await?
    };
    let xcli_path = crate::xcli::resolve_xcli_path(config.as_ref());
    crate::xcli::cancel_generation_task(&state.db.pool, &xcli_path, task_id).await?;
    let _ = app.emit(
        "xcli:progress",
        serde_json::json!({
            "task_id": task_id,
            "status": "cancelling",
            "progress": "正在取消任务...",
        }),
    );
    Ok(())
}

#[tauri::command]
pub async fn recover_generation_task(
    _app: AppHandle,
    state: State<'_, AppState>,
    task_id: i64,
) -> AppResult<GenerationTaskStatus> {
    let report_type = sqlx::query_scalar::<_, String>(
        "SELECT report_type FROM generation_tasks WHERE id=?",
    )
    .bind(task_id)
    .fetch_optional(&state.db.pool)
    .await?;
    let config = if let Some(ref rt) = report_type {
        llm::config_for_feature(&state.db.pool, &state.secrets, rt).await?
    } else {
        llm::active_config(&state.db.pool, &state.secrets).await?
    };
    let xcli_path = crate::xcli::resolve_xcli_path(config.as_ref());
    crate::xcli::recover_active_task(&state.db.pool, &xcli_path, task_id).await
}

#[tauri::command]
pub async fn list_active_generations(state: State<'_, AppState>) -> AppResult<Vec<String>> {
    let active = state.active_generations.lock().await;
    Ok(active.iter().cloned().collect())
}

#[tauri::command]
pub async fn export_report_docx(
    state: State<'_, AppState>,
    report_id: i64,
    path: String,
) -> AppResult<String> {
    let report = reports::load_report(&state.db.pool, report_id).await?;
    let bytes = crate::documents::markdown_to_docx(&report.content_markdown)?;
    let mut path = PathBuf::from(path);
    if path.extension().and_then(|value| value.to_str()) != Some("docx") {
        path.set_extension("docx");
    }
    tokio::fs::write(&path, bytes).await?;
    Ok(path.display().to_string())
}

#[tauri::command]
pub async fn list_report_email_deliveries(
    state: State<'_, AppState>,
    report_id: i64,
) -> AppResult<Vec<ReportEmailDelivery>> {
    let rows = sqlx::query_as::<_, ReportEmailDeliveryRow>(
        "SELECT id, report_id, subject, recipients_json, status, error_message, sent_at, created_at, updated_at \
         FROM report_email_deliveries WHERE report_id=? ORDER BY id DESC",
    )
    .bind(report_id)
    .fetch_all(&state.db.pool)
    .await?;
    Ok(rows.into_iter().map(Into::into).collect())
}

#[tauri::command]
pub async fn send_report_email(
    state: State<'_, AppState>,
    report_id: i64,
    payload: ReportEmailSendInput,
) -> AppResult<ReportEmailDelivery> {
    let report = reports::load_report(&state.db.pool, report_id).await?;
    if payload.subject.trim().is_empty() {
        return Err(AppError::validation("subject", "Email subject is required"));
    }
    mail::deliver_report(
        &state.db.pool,
        &state.secrets,
        &report,
        &payload.recipient_ids,
        &payload.additional_recipients,
        payload.subject.trim(),
    )
    .await
}

fn provider_defaults(provider: &str) -> AppResult<(&'static str, &'static str, i64)> {
    match provider {
        "xcli" => Ok((crate::xcli::DEFAULT_XCLI_PATH, "", 180)),
        "openai" => Ok(("https://api.openai.com/v1", "gpt-4.1-mini", 60)),
        "nvidia" => Ok((
            "https://integrate.api.nvidia.com/v1",
            "meta/llama-3.1-70b-instruct",
            180,
        )),
        "openrouter" => Ok(("https://openrouter.ai/api/v1", "openai/gpt-4.1-mini", 60)),
        "minimax" => Ok(("https://api.minimax.cn/v1", "MiniMax-M3", 180)),
        "bailian" | "dashscope" | "aliyun" => Ok((
            "https://dashscope.aliyuncs.com/compatible-mode/v1",
            "qwen-plus",
            60,
        )),
        _ => Err(AppError::validation("provider", "Unsupported LLM provider")),
    }
}

fn llm_read(row: LlmSettingRow, state: &AppState) -> LlmSetting {
    let secret = state
        .secrets
        .get(&llm_secret_key(row.id))
        .or_else(|| row.api_key.clone());
    LlmSetting {
        id: row.id,
        provider: row.provider,
        base_url: row.base_url,
        model: row.model,
        api_key: mask_secret(secret.as_deref()),
        extra_headers: row
            .extra_headers
            .as_deref()
            .and_then(|value| serde_json::from_str(value).ok())
            .unwrap_or_default(),
        timeout_seconds: row.timeout_seconds,
        note: row.note,
        is_active: row.is_active,
        created_at: row.created_at,
        updated_at: row.updated_at,
    }
}

async fn load_llm_row(state: &AppState, id: i64) -> AppResult<LlmSettingRow> {
    sqlx::query_as::<_, LlmSettingRow>(
        "SELECT id, provider, base_url, model, api_key, extra_headers, timeout_seconds, note, is_active, created_at, updated_at FROM llm_settings WHERE id=?",
    )
    .bind(id)
    .fetch_optional(&state.db.pool)
    .await?
    .ok_or_else(|| AppError::not_found("LLM setting"))
}

#[tauri::command]
pub async fn get_llm_setting(state: State<'_, AppState>) -> AppResult<Option<LlmSetting>> {
    let row = sqlx::query_as::<_, LlmSettingRow>(
        "SELECT id, provider, base_url, model, api_key, extra_headers, timeout_seconds, note, is_active, created_at, updated_at \
         FROM llm_settings WHERE is_active=1 ORDER BY id DESC LIMIT 1",
    )
    .fetch_optional(&state.db.pool)
    .await?;
    Ok(row.map(|row| llm_read(row, &state)))
}

#[tauri::command]
pub async fn list_llm_settings(state: State<'_, AppState>) -> AppResult<Vec<LlmSetting>> {
    let rows = sqlx::query_as::<_, LlmSettingRow>(
        "SELECT id, provider, base_url, model, api_key, extra_headers, timeout_seconds, note, is_active, created_at, updated_at FROM llm_settings ORDER BY id DESC",
    )
    .fetch_all(&state.db.pool)
    .await?;
    Ok(rows.into_iter().map(|row| llm_read(row, &state)).collect())
}

#[tauri::command]
pub async fn list_llm_feature_bindings(
    state: State<'_, AppState>,
) -> AppResult<Vec<LlmFeatureBinding>> {
    let rows = sqlx::query_as::<_, LlmFeatureBinding>(
        "SELECT feature_key, llm_setting_id, updated_at FROM llm_feature_bindings",
    )
    .fetch_all(&state.db.pool)
    .await?;
    let mut by_key = std::collections::HashMap::new();
    for row in rows {
        by_key.insert(row.feature_key.clone(), row);
    }
    let result = llm::LLM_FEATURE_KEYS
        .iter()
        .map(|key| {
            by_key.remove(*key).unwrap_or_else(|| LlmFeatureBinding {
                feature_key: (*key).to_string(),
                llm_setting_id: None,
                updated_at: String::new(),
            })
        })
        .collect();
    Ok(result)
}

#[tauri::command]
pub async fn update_llm_feature_binding(
    state: State<'_, AppState>,
    payload: LlmFeatureBindingInput,
) -> AppResult<LlmFeatureBinding> {
    llm::validate_feature_key(&payload.feature_key)?;
    if let Some(setting_id) = payload.llm_setting_id {
        load_llm_row(&state, setting_id).await?;
    }
    let now = now_string();
    sqlx::query(
        "INSERT INTO llm_feature_bindings(feature_key, llm_setting_id, updated_at) \
         VALUES(?, ?, ?) \
         ON CONFLICT(feature_key) DO UPDATE SET llm_setting_id=excluded.llm_setting_id, updated_at=excluded.updated_at",
    )
    .bind(&payload.feature_key)
    .bind(payload.llm_setting_id)
    .bind(&now)
    .execute(&state.db.pool)
    .await?;
    Ok(LlmFeatureBinding {
        feature_key: payload.feature_key,
        llm_setting_id: payload.llm_setting_id,
        updated_at: now,
    })
}

#[tauri::command]
pub async fn reset_llm_feature_bindings(
    state: State<'_, AppState>,
) -> AppResult<Vec<LlmFeatureBinding>> {
    let now = now_string();
    for key in llm::LLM_FEATURE_KEYS {
        sqlx::query(
            "INSERT INTO llm_feature_bindings(feature_key, llm_setting_id, updated_at) \
             VALUES(?, NULL, ?) \
             ON CONFLICT(feature_key) DO UPDATE SET llm_setting_id=NULL, updated_at=excluded.updated_at",
        )
        .bind(key)
        .bind(&now)
        .execute(&state.db.pool)
        .await?;
    }
    list_llm_feature_bindings(state).await
}

#[tauri::command]
pub async fn apply_recommended_llm_bindings(
    state: State<'_, AppState>,
) -> AppResult<Vec<LlmFeatureBinding>> {
    let rows = sqlx::query_as::<_, LlmSettingRow>(
        "SELECT id, provider, base_url, model, api_key, extra_headers, timeout_seconds, note, is_active, created_at, updated_at FROM llm_settings ORDER BY id DESC",
    )
    .fetch_all(&state.db.pool)
    .await?;
    let now = now_string();
    for key in llm::LLM_FEATURE_KEYS {
        let recommended = llm::recommend_setting_for_feature(key, &rows);
        sqlx::query(
            "INSERT INTO llm_feature_bindings(feature_key, llm_setting_id, updated_at) \
             VALUES(?, ?, ?) \
             ON CONFLICT(feature_key) DO UPDATE SET llm_setting_id=excluded.llm_setting_id, updated_at=excluded.updated_at",
        )
        .bind(key)
        .bind(recommended)
        .bind(&now)
        .execute(&state.db.pool)
        .await?;
    }
    list_llm_feature_bindings(state).await
}

#[tauri::command]
pub async fn benchmark_and_recommend_llm_bindings(
    state: State<'_, AppState>,
) -> AppResult<LlmBenchmarkRecommendationResponse> {
    let rows = sqlx::query_as::<_, LlmSettingRow>(
        "SELECT id, provider, base_url, model, api_key, extra_headers, timeout_seconds, note, is_active, created_at, updated_at FROM llm_settings ORDER BY id DESC",
    )
    .fetch_all(&state.db.pool)
    .await?;

    let results = llm::benchmark_all_settings(&rows, &state.secrets).await;
    let tested_count = results.len();
    let available_count = results.iter().filter(|item| item.available).count();

    if available_count > 0 {
        let now = now_string();
        for key in llm::LLM_FEATURE_KEYS {
            if let Some(recommended) = llm::recommend_setting_from_benchmarks(key, &rows, &results)
            {
                sqlx::query(
                    "INSERT INTO llm_feature_bindings(feature_key, llm_setting_id, updated_at) \
                     VALUES(?, ?, ?) \
                     ON CONFLICT(feature_key) DO UPDATE SET llm_setting_id=excluded.llm_setting_id, updated_at=excluded.updated_at",
                )
                .bind(key)
                .bind(recommended)
                .bind(&now)
                .execute(&state.db.pool)
                .await?;
            }
        }
    }

    let bindings = list_llm_feature_bindings(state).await?;
    Ok(LlmBenchmarkRecommendationResponse {
        results,
        bindings,
        tested_count,
        available_count,
    })
}

#[tauri::command]
pub async fn list_provider_models(
    state: State<'_, AppState>,
    payload: ProviderModelListInput,
) -> AppResult<Vec<ProviderModelOption>> {
    let defaults = provider_defaults(&payload.provider)?;
    let base_url = clean_optional(payload.base_url).unwrap_or_else(|| defaults.0.into());
    if payload.provider != "xcli" {
        url::Url::parse(&base_url)
            .map_err(|_| AppError::validation("base_url", "A valid base URL is required"))?;
    }

    let provided_secret = clean_optional(payload.api_key);
    let api_key = if let Some(secret) = provided_secret {
        secret
    } else if let Some(setting_id) = payload.setting_id {
        let row = load_llm_row(&state, setting_id).await?;
        llm::config_from_row(row, &state.secrets).api_key
    } else {
        let prior_id = sqlx::query_scalar::<_, i64>(
            "SELECT id FROM llm_settings WHERE provider=? ORDER BY is_active DESC, id DESC LIMIT 1",
        )
        .bind(&payload.provider)
        .fetch_optional(&state.db.pool)
        .await?;
        prior_id
            .and_then(|id| state.secrets.get(&llm_secret_key(id)))
            .unwrap_or_default()
    };

    let config = crate::llm::LlmConfig {
        provider: payload.provider,
        base_url,
        model: String::new(),
        api_key,
        extra_headers: payload.extra_headers,
        timeout_seconds: 12,
    };
    llm::fetch_provider_models(&config).await
}

#[tauri::command]
pub async fn test_xcli_connection(
    state: State<'_, AppState>,
    id: i64,
) -> AppResult<crate::xcli::ConnectionInfo> {
    let row = load_llm_row(&state, id).await?;
    if row.provider != "xcli" {
        return Err(AppError::validation(
            "provider",
            "Select a saved xcli configuration",
        ));
    }
    crate::xcli::probe(&llm::config_from_row(row, &state.secrets)).await
}

#[tauri::command]
pub async fn create_llm_setting(
    state: State<'_, AppState>,
    payload: LlmSettingInput,
) -> AppResult<LlmSetting> {
    let provider = payload.provider.clone();
    let defaults = provider_defaults(&provider)?;
    let base_url = clean_optional(payload.base_url).unwrap_or(defaults.0.into());
    if provider != "xcli" {
        url::Url::parse(&base_url)
            .map_err(|_| AppError::validation("base_url", "A valid base URL is required"))?;
    } else if base_url.trim().is_empty() {
        return Err(AppError::validation(
            "base_url",
            "xcli 可执行文件路径不能为空",
        ));
    }
    let model = if provider == "xcli" {
        clean_optional(payload.model).unwrap_or_default()
    } else {
        require_text(
            Some(clean_optional(payload.model).unwrap_or(defaults.1.into())),
            "model",
            Some(160),
        )?
    };
    let timeout_seconds = payload.timeout_seconds.unwrap_or(defaults.2);
    if !(5..=600).contains(&timeout_seconds) {
        return Err(AppError::validation(
            "timeout_seconds",
            "timeout_seconds must be between 5 and 600",
        ));
    }
    let provided_secret = clean_optional(payload.api_key);
    let reused_secret = if provided_secret.is_none() {
        let prior_id = sqlx::query_scalar::<_, i64>(
            "SELECT id FROM llm_settings WHERE provider=? ORDER BY id DESC LIMIT 1",
        )
        .bind(&provider)
        .fetch_optional(&state.db.pool)
        .await?;
        prior_id.and_then(|id| state.secrets.get(&llm_secret_key(id)))
    } else {
        None
    };
    let note = clean_optional(payload.note).unwrap_or_default();
    let now = now_string();
    let mut transaction = state.db.pool.begin().await?;
    sqlx::query("UPDATE llm_settings SET is_active=0, updated_at=?")
        .bind(&now)
        .execute(&mut *transaction)
        .await?;
    let id = sqlx::query(
        "INSERT INTO llm_settings(provider, base_url, model, api_key, extra_headers, timeout_seconds, note, is_active, created_at, updated_at) \
         VALUES(?, ?, ?, '', ?, ?, ?, 1, ?, ?)",
    )
    .bind(provider)
    .bind(base_url)
    .bind(model)
    .bind(serde_json::to_string(&payload.extra_headers)?)
    .bind(timeout_seconds)
    .bind(note)
    .bind(&now)
    .bind(&now)
    .execute(&mut *transaction)
    .await?
    .last_insert_rowid();
    transaction.commit().await?;
    if let Some(secret) = provided_secret.or(reused_secret) {
        if let Err(error) = state.secrets.set(&llm_secret_key(id), &secret) {
            let _ = sqlx::query("DELETE FROM llm_settings WHERE id=?")
                .bind(id)
                .execute(&state.db.pool)
                .await;
            return Err(error);
        }
    }
    Ok(llm_read(load_llm_row(&state, id).await?, &state))
}

#[tauri::command]
pub async fn update_llm_setting(
    state: State<'_, AppState>,
    id: i64,
    payload: LlmSettingInput,
) -> AppResult<LlmSetting> {
    let current = load_llm_row(&state, id).await?;
    let defaults = provider_defaults(&payload.provider)?;
    let base_url = clean_optional(payload.base_url).unwrap_or(defaults.0.into());
    if payload.provider != "xcli" {
        url::Url::parse(&base_url)
            .map_err(|_| AppError::validation("base_url", "A valid base URL is required"))?;
    } else if base_url.trim().is_empty() {
        return Err(AppError::validation(
            "base_url",
            "xcli 可执行文件路径不能为空",
        ));
    }
    if current.provider != payload.provider
        && current.provider == "xcli"
        && payload
            .api_key
            .as_deref()
            .is_none_or(|key| key.trim().is_empty() || is_masked(key))
    {
        return Err(AppError::validation("api_key", "Switching from xcli requires an independent token; create a separate provider configuration"));
    }
    let model = if payload.provider == "xcli" {
        clean_optional(payload.model).unwrap_or_default()
    } else {
        require_text(
            Some(clean_optional(payload.model).unwrap_or(defaults.1.into())),
            "model",
            Some(160),
        )?
    };
    let timeout_seconds = payload.timeout_seconds.unwrap_or(defaults.2);
    if !(5..=600).contains(&timeout_seconds) {
        return Err(AppError::validation(
            "timeout_seconds",
            "timeout_seconds must be between 5 and 600",
        ));
    }
    let note = clean_optional(payload.note).unwrap_or_default();
    let now = now_string();
    let mut transaction = state.db.pool.begin().await?;
    sqlx::query("UPDATE llm_settings SET is_active=0, updated_at=?")
        .bind(&now)
        .execute(&mut *transaction)
        .await?;
    sqlx::query(
        "UPDATE llm_settings SET provider=?, base_url=?, model=?, extra_headers=?, timeout_seconds=?, note=?, is_active=1, updated_at=? WHERE id=?",
    )
    .bind(payload.provider)
    .bind(base_url)
    .bind(model)
    .bind(serde_json::to_string(&payload.extra_headers)?)
    .bind(timeout_seconds)
    .bind(note)
    .bind(&now)
    .bind(id)
    .execute(&mut *transaction)
    .await?;
    transaction.commit().await?;
    if let Some(secret) = clean_optional(payload.api_key) {
        if !is_masked(&secret) {
            state.secrets.set(&llm_secret_key(id), &secret)?;
        }
    } else if current
        .api_key
        .as_deref()
        .is_some_and(|value| !value.is_empty())
    {
        state
            .secrets
            .set(&llm_secret_key(id), current.api_key.as_deref().unwrap())?;
        sqlx::query("UPDATE llm_settings SET api_key='' WHERE id=?")
            .bind(id)
            .execute(&state.db.pool)
            .await?;
    }
    Ok(llm_read(load_llm_row(&state, id).await?, &state))
}

#[tauri::command]
pub async fn apply_llm_setting(state: State<'_, AppState>, id: i64) -> AppResult<LlmSetting> {
    load_llm_row(&state, id).await?;
    let mut transaction = state.db.pool.begin().await?;
    let now = now_string();
    sqlx::query("UPDATE llm_settings SET is_active=0, updated_at=?")
        .bind(&now)
        .execute(&mut *transaction)
        .await?;
    sqlx::query("UPDATE llm_settings SET is_active=1, updated_at=? WHERE id=?")
        .bind(&now)
        .bind(id)
        .execute(&mut *transaction)
        .await?;
    transaction.commit().await?;
    Ok(llm_read(load_llm_row(&state, id).await?, &state))
}

#[tauri::command]
pub async fn delete_llm_setting(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    let row = load_llm_row(&state, id).await?;
    sqlx::query("UPDATE llm_feature_bindings SET llm_setting_id=NULL, updated_at=? WHERE llm_setting_id=?")
        .bind(now_string())
        .bind(id)
        .execute(&state.db.pool)
        .await?;
    sqlx::query("DELETE FROM llm_settings WHERE id=?")
        .bind(id)
        .execute(&state.db.pool)
        .await?;
    state.secrets.delete(&llm_secret_key(id));
    if row.is_active {
        if let Some(next_id) =
            sqlx::query_scalar::<_, i64>("SELECT id FROM llm_settings ORDER BY id DESC LIMIT 1")
                .fetch_optional(&state.db.pool)
                .await?
        {
            sqlx::query("UPDATE llm_settings SET is_active=1, updated_at=? WHERE id=?")
                .bind(now_string())
                .bind(next_id)
                .execute(&state.db.pool)
                .await?;
        }
    }
    Ok(())
}

fn email_read(row: &EmailSettingRow, state: &AppState) -> EmailSetting {
    let secret = state
        .secrets
        .get(&email_secret_key(row.id))
        .or_else(|| (!row.password.is_empty()).then_some(row.password.clone()));
    EmailSetting {
        host: row.host.clone(),
        port: row.port,
        security: row.security.clone(),
        username: row.username.clone(),
        password: mask_secret(secret.as_deref()),
        sender_address: row.sender_address.clone(),
        sender_name: row.sender_name.clone(),
    }
}

#[tauri::command]
pub async fn get_email_setting(state: State<'_, AppState>) -> AppResult<Option<EmailSetting>> {
    Ok(mail::active_email_setting(&state.db.pool)
        .await?
        .map(|row| email_read(&row, &state)))
}

#[tauri::command]
pub async fn update_email_setting(
    state: State<'_, AppState>,
    payload: EmailSettingInput,
) -> AppResult<EmailSetting> {
    let host = require_text(Some(payload.host), "host", Some(255))?;
    let username = require_text(Some(payload.username), "username", Some(320))?;
    let sender_address = mail::normalize_email(&payload.sender_address)?;
    if !(1..=65535).contains(&payload.port) {
        return Err(AppError::validation(
            "port",
            "port must be between 1 and 65535",
        ));
    }
    if payload.security != "ssl" && payload.security != "starttls" {
        return Err(AppError::validation(
            "security",
            "security must be ssl or starttls",
        ));
    }
    let existing = mail::active_email_setting(&state.db.pool).await?;
    let now = now_string();
    let id = if let Some(existing) = existing {
        sqlx::query(
            "UPDATE email_settings SET host=?, port=?, security=?, username=?, sender_address=?, sender_name=?, is_active=1, updated_at=? WHERE id=?",
        )
        .bind(host)
        .bind(payload.port)
        .bind(payload.security)
        .bind(username)
        .bind(sender_address)
        .bind(clean_optional(payload.sender_name))
        .bind(&now)
        .bind(existing.id)
        .execute(&state.db.pool)
        .await?;
        existing.id
    } else {
        sqlx::query(
            "INSERT INTO email_settings(host, port, security, username, password, sender_address, sender_name, is_active, created_at, updated_at) \
             VALUES(?, ?, ?, ?, '', ?, ?, 1, ?, ?)",
        )
        .bind(host)
        .bind(payload.port)
        .bind(payload.security)
        .bind(username)
        .bind(sender_address)
        .bind(clean_optional(payload.sender_name))
        .bind(&now)
        .bind(&now)
        .execute(&state.db.pool)
        .await?
        .last_insert_rowid()
    };
    if let Some(password) = clean_optional(payload.password) {
        if !is_masked(&password) {
            state.secrets.set(&email_secret_key(id), &password)?;
        }
    }
    let row = mail::active_email_setting(&state.db.pool)
        .await?
        .ok_or_else(|| AppError::not_found("Email setting"))?;
    Ok(email_read(&row, &state))
}

#[tauri::command]
pub async fn send_email_test(
    state: State<'_, AppState>,
    recipient_email: String,
) -> AppResult<bool> {
    let setting = mail::active_email_setting(&state.db.pool)
        .await?
        .ok_or_else(|| AppError::new("email_not_configured", "请先在设置中完成 SMTP 邮箱配置"))?;
    let password = state
        .secrets
        .get(&email_secret_key(setting.id))
        .or_else(|| (!setting.password.is_empty()).then_some(setting.password.clone()))
        .ok_or_else(|| AppError::new("email_not_configured", "SMTP password is required"))?;
    mail::send_test_email(&setting, &password, &recipient_email).await?;
    Ok(true)
}

#[tauri::command]
pub async fn list_recipients(state: State<'_, AppState>) -> AppResult<Vec<Recipient>> {
    Ok(sqlx::query_as::<_, Recipient>(
        "SELECT id, name, email, is_default, created_at, updated_at FROM recipients ORDER BY id",
    )
    .fetch_all(&state.db.pool)
    .await?)
}

#[tauri::command]
pub async fn create_recipient(
    state: State<'_, AppState>,
    payload: RecipientInput,
) -> AppResult<Recipient> {
    let name = require_text(payload.name, "name", Some(160))?;
    let email = mail::normalize_email(payload.email.as_deref().unwrap_or_default())?;
    let now = now_string();
    let id = sqlx::query(
        "INSERT INTO recipients(name, email, is_default, created_at, updated_at) VALUES(?, ?, ?, ?, ?)",
    )
    .bind(name)
    .bind(email)
    .bind(payload.is_default.unwrap_or(false))
    .bind(&now)
    .bind(&now)
    .execute(&state.db.pool)
    .await?
    .last_insert_rowid();
    load_recipient(&state, id).await
}

#[tauri::command]
pub async fn update_recipient(
    state: State<'_, AppState>,
    id: i64,
    payload: RecipientInput,
) -> AppResult<Recipient> {
    let current = load_recipient(&state, id).await?;
    let name = require_text(payload.name.or(Some(current.name)), "name", Some(160))?;
    let email = mail::normalize_email(payload.email.as_deref().unwrap_or(&current.email))?;
    sqlx::query("UPDATE recipients SET name=?, email=?, is_default=?, updated_at=? WHERE id=?")
        .bind(name)
        .bind(email)
        .bind(payload.is_default.unwrap_or(current.is_default))
        .bind(now_string())
        .bind(id)
        .execute(&state.db.pool)
        .await?;
    load_recipient(&state, id).await
}

#[tauri::command]
pub async fn delete_recipient(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    load_recipient(&state, id).await?;
    let in_use: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM report_schedule_recipients WHERE recipient_id=?")
            .bind(id)
            .fetch_one(&state.db.pool)
            .await?;
    if in_use > 0 {
        return Err(AppError::new(
            "conflict",
            "Recipient is used by a report schedule and cannot be deleted",
        ));
    }
    sqlx::query("DELETE FROM recipients WHERE id=?")
        .bind(id)
        .execute(&state.db.pool)
        .await?;
    Ok(())
}

async fn load_recipient(state: &AppState, id: i64) -> AppResult<Recipient> {
    sqlx::query_as::<_, Recipient>(
        "SELECT id, name, email, is_default, created_at, updated_at FROM recipients WHERE id=?",
    )
    .bind(id)
    .fetch_optional(&state.db.pool)
    .await?
    .ok_or_else(|| AppError::not_found("Recipient"))
}

#[tauri::command]
pub async fn list_report_schedules(state: State<'_, AppState>) -> AppResult<Vec<ReportSchedule>> {
    crate::scheduler::list_schedules(&state.db.pool).await
}

#[tauri::command]
pub async fn update_report_schedule(
    state: State<'_, AppState>,
    report_type: String,
    payload: ReportScheduleInput,
) -> AppResult<ReportSchedule> {
    reports::validate_report_type(&report_type)?;
    let run_time = chrono::NaiveTime::parse_from_str(&payload.run_time, "%H:%M:%S%.f")
        .or_else(|_| chrono::NaiveTime::parse_from_str(&payload.run_time, "%H:%M"))
        .map_err(|_| AppError::validation("run_time", "run_time must use HH:MM format"))?
        .format("%H:%M:%S")
        .to_string();
    if report_type == "weekly_report" {
        let weekday = payload
            .weekday
            .as_deref()
            .and_then(reports::weekday_from_code)
            .ok_or_else(|| {
                AppError::validation("weekday", "A weekday is required for weekly reports")
            })?;
        let _ = weekday;
        if payload.day_of_month.is_some() {
            return Err(AppError::validation(
                "day_of_month",
                "Weekly schedules do not use day_of_month",
            ));
        }
    } else {
        if payload.weekday.is_some() {
            return Err(AppError::validation(
                "weekday",
                "Monthly schedules do not use weekday",
            ));
        }
        if payload
            .day_of_month
            .is_some_and(|day| !(1..=28).contains(&day))
        {
            return Err(AppError::validation(
                "day_of_month",
                "day_of_month must be between 1 and 28",
            ));
        }
    }
    if let Some(template_id) = payload.template_id {
        let template_type: Option<String> =
            sqlx::query_scalar("SELECT template_type FROM templates WHERE id=?")
                .bind(template_id)
                .fetch_optional(&state.db.pool)
                .await?;
        if template_type.as_deref() != Some(&report_type) {
            return Err(AppError::validation(
                "template_id",
                "Template not found for report type",
            ));
        }
    }
    if !payload.recipient_ids.is_empty() {
        let unique = payload
            .recipient_ids
            .iter()
            .copied()
            .collect::<std::collections::HashSet<_>>();
        let mut builder =
            QueryBuilder::<Sqlite>::new("SELECT COUNT(*) FROM recipients WHERE id IN (");
        let mut separated = builder.separated(", ");
        for id in &unique {
            separated.push_bind(id);
        }
        separated.push_unseparated(")");
        let count: i64 = builder
            .build_query_scalar()
            .fetch_one(&state.db.pool)
            .await?;
        if count as usize != unique.len() {
            return Err(AppError::validation(
                "recipient_ids",
                "One or more recipients no longer exist",
            ));
        }
    }
    if payload.auto_send {
        if payload.recipient_ids.is_empty() {
            return Err(AppError::validation(
                "recipient_ids",
                "Auto-send requires at least one recipient",
            ));
        }
        if mail::active_email_setting(&state.db.pool).await?.is_none() {
            return Err(AppError::validation(
                "auto_send",
                "Configure SMTP before enabling auto-send",
            ));
        }
    }
    let row = sqlx::query_as::<_, ReportScheduleRow>(
        "SELECT id, report_type, enabled, weekday, day_of_month, template_id, run_time, auto_send, created_at, updated_at \
         FROM report_schedules WHERE report_type=?",
    )
    .bind(&report_type)
    .fetch_optional(&state.db.pool)
    .await?
    .ok_or_else(|| AppError::not_found("Report schedule"))?;
    let mut transaction = state.db.pool.begin().await?;
    sqlx::query(
        "UPDATE report_schedules SET enabled=?, weekday=?, day_of_month=?, template_id=?, run_time=?, auto_send=?, updated_at=? WHERE id=?",
    )
    .bind(payload.enabled)
    .bind(payload.weekday)
    .bind(payload.day_of_month)
    .bind(payload.template_id)
    .bind(run_time)
    .bind(payload.auto_send)
    .bind(now_string())
    .bind(row.id)
    .execute(&mut *transaction)
    .await?;
    sqlx::query("DELETE FROM report_schedule_recipients WHERE schedule_id=?")
        .bind(row.id)
        .execute(&mut *transaction)
        .await?;
    for recipient_id in payload.recipient_ids {
        sqlx::query(
            "INSERT INTO report_schedule_recipients(schedule_id, recipient_id) VALUES(?, ?)",
        )
        .bind(row.id)
        .bind(recipient_id)
        .execute(&mut *transaction)
        .await?;
    }
    transaction.commit().await?;
    state.scheduler_notify.notify_one();
    crate::scheduler::load_schedule(&state.db.pool, &report_type).await
}

#[tauri::command]
pub async fn list_activity_sources(state: State<'_, AppState>) -> AppResult<Vec<ActivitySource>> {
    Ok(sqlx::query_as::<_, ActivitySource>(
        "SELECT id, source_type, path, display_name, enabled, discovered, last_scanned_at, last_error, created_at, updated_at FROM activity_sources ORDER BY source_type, display_name, id",
    )
    .fetch_all(&state.db.pool)
    .await?)
}

#[tauri::command]
pub async fn discover_activity_sources(app: AppHandle) -> AppResult<Vec<ActivitySourceCandidate>> {
    let home = app
        .path()
        .home_dir()
        .map_err(|error| AppError::new("path_error", error.to_string()))?;
    Ok(activity::default_source_candidates(&home))
}

#[tauri::command]
pub async fn create_activity_source(
    state: State<'_, AppState>,
    payload: ActivitySourceInput,
) -> AppResult<ActivitySource> {
    let path = activity::normalize_source_path(&payload.source_type, &payload.path).await?;
    let default_name = PathBuf::from(&path)
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or(&payload.source_type)
        .to_string();
    let display_name = require_text(
        payload.display_name.or(Some(default_name)),
        "display_name",
        Some(160),
    )?;
    let now = now_string();
    let id = sqlx::query(
        "INSERT INTO activity_sources(source_type, path, display_name, enabled, discovered, created_at, updated_at) VALUES(?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(payload.source_type)
    .bind(path)
    .bind(display_name)
    .bind(payload.enabled)
    .bind(payload.discovered)
    .bind(&now)
    .bind(&now)
    .execute(&state.db.pool)
    .await?
    .last_insert_rowid();
    state.scheduler_notify.notify_one();
    load_activity_source(&state, id).await
}

#[tauri::command]
pub async fn update_activity_source(
    state: State<'_, AppState>,
    id: i64,
    payload: ActivitySourceInput,
) -> AppResult<ActivitySource> {
    let current = load_activity_source(&state, id).await?;
    let path = if !payload.enabled
        && payload.source_type == current.source_type
        && payload.path == current.path
    {
        current.path
    } else {
        activity::normalize_source_path(&payload.source_type, &payload.path).await?
    };
    let display_name = require_text(payload.display_name, "display_name", Some(160))?;
    sqlx::query(
        "UPDATE activity_sources SET source_type=?, path=?, display_name=?, enabled=?, discovered=?, last_error=NULL, updated_at=? WHERE id=?",
    )
    .bind(payload.source_type)
    .bind(path)
    .bind(display_name)
    .bind(payload.enabled)
    .bind(payload.discovered)
    .bind(now_string())
    .bind(id)
    .execute(&state.db.pool)
    .await?;
    state.scheduler_notify.notify_one();
    load_activity_source(&state, id).await
}

#[tauri::command]
pub async fn delete_activity_source(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    load_activity_source(&state, id).await?;
    sqlx::query("DELETE FROM activity_sources WHERE id=?")
        .bind(id)
        .execute(&state.db.pool)
        .await?;
    state.scheduler_notify.notify_one();
    Ok(())
}

async fn load_activity_source(state: &AppState, id: i64) -> AppResult<ActivitySource> {
    sqlx::query_as::<_, ActivitySource>(
        "SELECT id, source_type, path, display_name, enabled, discovered, last_scanned_at, last_error, created_at, updated_at FROM activity_sources WHERE id=?",
    )
    .bind(id)
    .fetch_optional(&state.db.pool)
    .await?
    .ok_or_else(|| AppError::not_found("Activity source"))
}

#[tauri::command]
pub async fn get_daily_capture_settings(
    state: State<'_, AppState>,
) -> AppResult<DailyCaptureSettings> {
    activity::load_settings(&state.db.pool).await
}

#[tauri::command]
pub async fn update_daily_capture_settings(
    state: State<'_, AppState>,
    payload: DailyCaptureSettingsInput,
) -> AppResult<DailyCaptureSettings> {
    let run_time = chrono::NaiveTime::parse_from_str(&payload.run_time, "%H:%M:%S%.f")
        .or_else(|_| chrono::NaiveTime::parse_from_str(&payload.run_time, "%H:%M"))
        .map_err(|_| AppError::validation("run_time", "run_time must use HH:MM format"))?
        .format("%H:%M:%S")
        .to_string();
    if payload.enabled {
        let enabled_sources: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM activity_sources WHERE enabled=1")
                .fetch_one(&state.db.pool)
                .await?;
        if enabled_sources == 0 {
            return Err(AppError::validation(
                "enabled",
                "Enable at least one activity source before starting daily capture",
            ));
        }
    }
    sqlx::query("UPDATE daily_capture_settings SET enabled=?, run_time=?, updated_at=? WHERE id=1")
        .bind(payload.enabled)
        .bind(run_time)
        .bind(now_string())
        .execute(&state.db.pool)
        .await?;
    state.scheduler_notify.notify_one();
    activity::load_settings(&state.db.pool).await
}

#[tauri::command]
pub async fn list_daily_capture_runs(
    state: State<'_, AppState>,
    limit: Option<i64>,
) -> AppResult<Vec<DailyCaptureRun>> {
    activity::list_runs(&state.db.pool, limit.unwrap_or(14)).await
}

#[tauri::command]
pub async fn list_activity_evidence(
    state: State<'_, AppState>,
    date: String,
) -> AppResult<Vec<ActivityEvidence>> {
    let date = reports::parse_date(&date, "date")?;
    activity::list_evidence(&state.db.pool, date).await
}

#[tauri::command]
pub async fn run_daily_capture(
    state: State<'_, AppState>,
    date: String,
    force_overwrite: Option<bool>,
) -> AppResult<DailyCaptureRun> {
    let date = reports::parse_date(&date, "date")?;
    activity::run_capture(
        &state.db.pool,
        &state.secrets,
        &state.capture_lock,
        date,
        force_overwrite.unwrap_or(false),
    )
    .await
}

#[tauri::command]
pub async fn get_desktop_preferences(
    app: AppHandle,
    state: State<'_, AppState>,
) -> AppResult<DesktopPreferences> {
    let row =
        sqlx::query("SELECT legacy_database_path, migrated_at FROM desktop_preferences WHERE id=1")
            .fetch_one(&state.db.pool)
            .await?;
    let launch_at_login = app
        .autolaunch()
        .is_enabled()
        .map_err(|error| AppError::new("autostart_error", error.to_string()))?;
    Ok(DesktopPreferences {
        launch_at_login,
        database_path: state.db.path.display().to_string(),
        legacy_database_path: row.try_get("legacy_database_path")?,
        migrated_at: row.try_get("migrated_at")?,
    })
}

#[tauri::command]
pub async fn set_launch_at_login(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
) -> AppResult<DesktopPreferences> {
    if enabled {
        app.autolaunch()
            .enable()
            .map_err(|error| AppError::new("autostart_error", error.to_string()))?;
    } else {
        app.autolaunch()
            .disable()
            .map_err(|error| AppError::new("autostart_error", error.to_string()))?;
    }
    sqlx::query("UPDATE desktop_preferences SET launch_at_login=?, updated_at=? WHERE id=1")
        .bind(enabled)
        .bind(now_string())
        .execute(&state.db.pool)
        .await?;
    get_desktop_preferences(app, state).await
}

#[tauri::command]
pub async fn get_startup_migration(state: State<'_, AppState>) -> AppResult<MigrationResult> {
    Ok(state.db.startup_migration.clone())
}

#[tauri::command]
pub async fn import_legacy_database(
    state: State<'_, AppState>,
    path: String,
) -> AppResult<MigrationResult> {
    let result = state.db.import_legacy(&PathBuf::from(path)).await?;
    state.secrets.migrate_plaintext(&state.db.pool).await?;
    state.scheduler_notify.notify_one();
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_work_log_fields() {
        assert!(validate_hours(Some(-1.0)).is_err());
        assert!(validate_hours(Some(24.0)).is_ok());
        assert_eq!(validate_priority("urgent").unwrap(), "urgent");
        assert!(validate_priority("unknown").is_err());
        assert!(require_text(Some("   ".into()), "project", Some(160)).is_err());
    }

    #[test]
    fn applies_provider_defaults() {
        assert_eq!(
            provider_defaults("openai").unwrap(),
            ("https://api.openai.com/v1", "gpt-4.1-mini", 60)
        );
        assert_eq!(
            provider_defaults("minimax").unwrap(),
            ("https://api.minimax.cn/v1", "MiniMax-M3", 180)
        );
        assert_eq!(
            provider_defaults("bailian").unwrap(),
            (
                "https://dashscope.aliyuncs.com/compatible-mode/v1",
                "qwen-plus",
                60
            )
        );
        assert!(provider_defaults("unsupported").is_err());
        assert_eq!(
            provider_defaults("xcli").unwrap(),
            ("xcli", "", 180)
        );
    }

    #[test]
    fn validates_chat_modify_work_log_empty_inputs() {
        let empty_payload = ChatModifyWorkLogInput {
            messages: vec![],
            current_editing_id: None,
            target_log_id: None,
            target_log_ids: None,
        };
        assert!(empty_payload.messages.is_empty());
        let ws_payload = ChatModifyWorkLogInput {
            messages: vec![ChatMessage {
                role: "user".into(),
                content: "   ".into(),
            }],
            current_editing_id: None,
            target_log_id: None,
            target_log_ids: Some(vec![1, 2]),
        };
        let last = ws_payload.messages.last().unwrap();
        assert!(last.content.trim().is_empty());
        assert_eq!(ws_payload.target_log_ids.unwrap().len(), 2);
    }

    #[tokio::test]
    async fn previews_template_with_sample_data_and_rejects_invalid_vars() {
        let valid = preview_template_sample(TemplatePreviewInput {
            template_type: "weekly_report".into(),
            content:
                "# {{ title }}\n\n周期：{{ period_start }} ~ {{ period_end }}\n\n{{ ai_content }}"
                    .into(),
        })
        .await
        .unwrap();
        assert!(valid.rendered_markdown.contains("2026-12-14"));
        assert!(valid.rendered_markdown.contains("核心工作台"));

        let invalid = preview_template_sample(TemplatePreviewInput {
            template_type: "weekly_report".into(),
            content: "{{ unknown_variable }}".into(),
        })
        .await;
        assert!(invalid.is_err());
    }

    #[tokio::test]
    async fn filters_work_logs_by_search_project_and_origin() {
        let temp_dir = std::env::temp_dir().join(format!(
            "distill-filter-test-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
        ));
        let db = crate::db::Database::open(temp_dir.clone()).await.unwrap();
        let now = now_string();
        sqlx::query(
            "INSERT INTO work_logs (work_date, start_date, end_date, project, task, progress, priority, origin, created_at, updated_at) \
             VALUES ('2026-12-15', '2026-12-15', '2026-12-15', 'Distill', '重构侧边栏', '移除冗余时钟与脉冲动画', 'high', 'manual', ?, ?), \
                    ('2026-12-16', '2026-12-16', '2026-12-16', 'Infra', 'CI 优化', '并行化构建脚本', 'medium', 'auto', ?, ?)",
        )
        .bind(&now)
        .bind(&now)
        .bind(&now)
        .bind(&now)
        .execute(&db.pool)
        .await
        .unwrap();

        let all = query_work_logs_filtered(&db.pool, 1, 10, None, None, None)
            .await
            .unwrap();
        assert_eq!(all.total, 2);

        let by_search = query_work_logs_filtered(&db.pool, 1, 10, Some("侧边栏"), None, None)
            .await
            .unwrap();
        assert_eq!(by_search.total, 1);
        assert_eq!(by_search.items[0].project, "Distill");

        let by_project = query_work_logs_filtered(&db.pool, 1, 10, None, Some("Infra"), None)
            .await
            .unwrap();
        assert_eq!(by_project.total, 1);
        assert_eq!(by_project.items[0].origin, "auto");

        let by_origin = query_work_logs_filtered(&db.pool, 1, 10, None, None, Some("manual"))
            .await
            .unwrap();
        assert_eq!(by_origin.total, 1);
        assert_eq!(by_origin.items[0].project, "Distill");

        let _ = std::fs::remove_dir_all(temp_dir);
    }
}
