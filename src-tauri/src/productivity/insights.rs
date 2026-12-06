use std::collections::BTreeMap;

use chrono::{Datelike, Duration, Utc};

use crate::database::Database;
use crate::database::repositories::productivity as repo;
use crate::productivity::models::{
    EstimatedVsActualSummary, LabelCount, ProductivityInsights, WeeklyTrendPoint,
};
use crate::productivity::tasks::parse_rfc3339_utc;

/// Calculates real productivity metrics strictly from stored SQLite data (never fabricated).
pub fn compute_productivity_insights(db: &Database) -> Result<ProductivityInsights, String> {
    let tasks = repo::list_all_tasks(db, false)?;
    let projects = repo::list_projects(db, true)?;
    let sessions = repo::list_task_sessions(db, None)?;

    let project_names: BTreeMap<String, String> =
        projects.into_iter().map(|p| (p.id, p.name)).collect();

    let now = Utc::now();
    let total_tasks = tasks.len() as i64;
    let completed_tasks = tasks.iter().filter(|t| t.status == "done").count() as i64;
    let active_tasks = tasks
        .iter()
        .filter(|t| !matches!(t.status.as_str(), "done" | "cancelled"))
        .count() as i64;
    let overdue_tasks = tasks
        .iter()
        .filter(|t| {
            !matches!(t.status.as_str(), "done" | "cancelled")
                && t.due_at
                    .as_deref()
                    .and_then(|s| parse_rfc3339_utc(s).ok())
                    .map(|due| due < now)
                    .unwrap_or(false)
        })
        .count() as i64;

    let completion_rate = if total_tasks > 0 {
        ((completed_tasks as f64 / total_tasks as f64) * 1000.0).round() / 10.0
    } else {
        0.0
    };

    let mut prio_counts: BTreeMap<&str, i64> = BTreeMap::new();
    for key in ["urgent", "high", "medium", "low"] {
        prio_counts.insert(key, 0);
    }
    let mut proj_counts: BTreeMap<String, i64> = BTreeMap::new();

    let mut est_actual_sample = 0i64;
    let mut total_est = 0i64;
    let mut total_act = 0i64;

    for t in &tasks {
        if !matches!(t.status.as_str(), "done" | "cancelled") {
            if let Some(c) = prio_counts.get_mut(t.priority.as_str()) {
                *c += 1;
            }
        }
        let pname = t
            .project_id
            .as_deref()
            .and_then(|pid| project_names.get(pid).cloned())
            .unwrap_or_else(|| "No Project".to_string());
        *proj_counts.entry(pname).or_insert(0) += 1;

        if let (Some(est), Some(act)) = (t.estimated_minutes, t.actual_minutes) {
            est_actual_sample += 1;
            total_est += est;
            total_act += act;
        }
    }

    let by_priority = ["urgent", "high", "medium", "low"]
        .iter()
        .map(|k| LabelCount {
            label: (*k).to_string(),
            count: *prio_counts.get(k).unwrap_or(&0),
        })
        .collect();

    let mut by_project: Vec<LabelCount> = proj_counts
        .into_iter()
        .map(|(label, count)| LabelCount { label, count })
        .collect();
    by_project.sort_by(|a, b| b.count.cmp(&a.count));

    let average_variance_minutes = if est_actual_sample > 0 {
        Some(((total_act - total_est) as f64 / est_actual_sample as f64 * 10.0).round() / 10.0)
    } else {
        None
    };

    // Weekly trend for the last 6 calendar weeks (Monday start)
    let today = now.date_naive();
    let days_since_mon = today.weekday().num_days_from_monday() as i64;
    let this_week_mon = today - Duration::days(days_since_mon);
    let mut weekly_trend = Vec::with_capacity(6);
    for w in (0..6).rev() {
        let week_start = this_week_mon - Duration::weeks(w);
        let week_end = week_start + Duration::days(7);

        let created_count = tasks
            .iter()
            .filter(|t| {
                parse_rfc3339_utc(&t.created_at)
                    .map(|dt| {
                        let d = dt.date_naive();
                        d >= week_start && d < week_end
                    })
                    .unwrap_or(false)
            })
            .count() as i64;

        let completed_count = tasks
            .iter()
            .filter(|t| {
                t.completed_at
                    .as_deref()
                    .and_then(|s| parse_rfc3339_utc(s).ok())
                    .map(|dt| {
                        let d = dt.date_naive();
                        d >= week_start && d < week_end
                    })
                    .unwrap_or(false)
            })
            .count() as i64;

        weekly_trend.push(WeeklyTrendPoint {
            week_start: week_start.format("%Y-%m-%d").to_string(),
            created_count,
            completed_count,
        });
    }

    let scheduled_sessions_count = sessions.len() as i64;
    let completed_sessions_count =
        sessions.iter().filter(|s| s.status == "completed").count() as i64;

    Ok(ProductivityInsights {
        total_tasks,
        completed_tasks,
        active_tasks,
        overdue_tasks,
        completion_rate,
        by_priority,
        by_project,
        estimated_vs_actual: EstimatedVsActualSummary {
            sample_size: est_actual_sample,
            total_estimated_minutes: total_est,
            total_actual_minutes: total_act,
            average_variance_minutes,
        },
        weekly_trend,
        scheduled_sessions_count,
        completed_sessions_count,
    })
}
