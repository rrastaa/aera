#[cfg(test)]
mod tests {
    use chrono::{Duration, Utc};
    use std::fs;
    use uuid::Uuid;

    use crate::ai::gateway::AIGateway;
    use crate::database::Database;
    use crate::database::repositories::productivity as repo;
    use crate::productivity::{
        ai_assistant, calendar, google_calendar, insights,
        models::{
            CreateCalendarInput, CreateEventInput, CreateProjectInput, CreateTaskInput,
            CreateTaskSessionInput, TaskFilter, UpdateEventInput, UpdateTaskInput,
            WorkingHoursConfig,
        },
        reminders, sync, tasks,
    };
    use crate::security::{CredentialStore, InMemoryCredentialStore};

    fn fresh_test_db() -> (Database, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("aera_prod_test_{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("aera.db");
        let db = Database::new(&db_path).unwrap();
        (db, dir)
    }

    #[test]
    fn database_migration_and_referential_integrity() {
        let (db, dir) = fresh_test_db();
        assert!(db.migration_version().unwrap() >= 5);

        // Default native calendar exists
        let cals = calendar::list_calendars(&db).unwrap();
        assert!(cals.iter().any(|c| c.is_default && c.source == "aera"));

        // Project -> Task -> Subtask referential integrity
        let proj = tasks::create_project(
            &db,
            CreateProjectInput {
                name: "Semester Finals".to_string(),
                description: None,
                color: Some("#6b9cff".to_string()),
                icon: None,
            },
        )
        .unwrap();

        let task = tasks::create_task(
            &db,
            CreateTaskInput {
                project_id: Some(proj.id.clone()),
                title: "Database assignment".to_string(),
                description: Some("ER diagram + SQL queries".to_string()),
                status: Some("todo".to_string()),
                priority: Some("high".to_string()),
                due_at: Some((Utc::now() + Duration::days(2)).to_rfc3339()),
                start_at: None,
                estimated_minutes: Some(90),
                actual_minutes: None,
                category: Some("School".to_string()),
                recurrence_rule: None,
                recurrence_timezone: None,
                reminder_at: None,
                subtasks: Some(vec![
                    "Draft schema".to_string(),
                    "Write queries".to_string(),
                ]),
            },
        )
        .unwrap();
        assert_eq!(task.subtasks.len(), 2);

        // Deleting project sets task.project_id to NULL rather than deleting task
        tasks::delete_project(&db, &proj.id).unwrap();
        let reloaded = tasks::get_task(&db, &task.id).unwrap().unwrap();
        assert_eq!(reloaded.project_id, None);

        // Deleting task cascades subtasks
        tasks::delete_task(&db, &task.id).unwrap();
        assert!(tasks::get_task(&db, &task.id).unwrap().is_none());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn task_engine_crud_recurrence_search_and_filters() {
        let (db, dir) = fresh_test_db();

        let due = (Utc::now() + Duration::hours(4)).to_rfc3339();
        let recurring = tasks::create_task(
            &db,
            CreateTaskInput {
                project_id: None,
                title: "Weekly Rust practice".to_string(),
                description: None,
                status: Some("todo".to_string()),
                priority: Some("urgent".to_string()),
                due_at: Some(due),
                start_at: None,
                estimated_minutes: Some(60),
                actual_minutes: None,
                category: Some("Learning".to_string()),
                recurrence_rule: Some("WEEKLY".to_string()),
                recurrence_timezone: Some("UTC".to_string()),
                reminder_at: None,
                subtasks: Some(vec!["Read chapter".to_string()]),
            },
        )
        .unwrap();
        assert_eq!(
            recurring.recurrence_rule.as_deref(),
            Some("FREQ=WEEKLY;INTERVAL=1")
        );

        // Search filter
        let found = tasks::list_tasks(
            &db,
            TaskFilter {
                search: Some("rust".to_string()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(found.len(), 1);

        // Completing recurring task spawns exactly one next occurrence
        let done = tasks::transition_task_status(&db, &recurring.id, "done").unwrap();
        assert_eq!(done.status, "done");
        assert!(done.completed_at.is_some());

        let all = tasks::list_tasks(&db, TaskFilter::default()).unwrap();
        assert_eq!(all.len(), 2);
        assert!(
            all.iter()
                .any(|t| t.id != recurring.id && t.status == "todo")
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn calendar_engine_recurrence_multiple_sessions_and_conflicts() {
        let (db, dir) = fresh_test_db();

        let cal = calendar::create_calendar(
            &db,
            CreateCalendarInput {
                name: "Deep Work".to_string(),
                description: None,
                color: Some("#65d6a4".to_string()),
                timezone: Some("Asia/Jakarta".to_string()),
                is_visible: Some(true),
            },
        )
        .unwrap();

        let base = Utc::now();
        let ev_start = (base + Duration::hours(2)).to_rfc3339();
        let ev_end = (base + Duration::hours(3)).to_rfc3339();

        // Recurring daily event
        let _ev = calendar::create_event(
            &db,
            CreateEventInput {
                calendar_id: Some(cal.id.clone()),
                task_id: None,
                title: "Daily Standup".to_string(),
                description: None,
                location: None,
                start_at: ev_start.clone(),
                end_at: ev_end.clone(),
                all_day: Some(false),
                timezone: Some("Asia/Jakarta".to_string()),
                recurrence_rule: Some("DAILY".to_string()),
                status: None,
                is_task_session: Some(false),
            },
        )
        .unwrap();

        let expanded = calendar::list_events_in_range(
            &db,
            &base.to_rfc3339(),
            &(base + Duration::days(5)).to_rfc3339(),
            None,
            None,
            false,
        )
        .unwrap();
        assert_eq!(expanded.len(), 5);

        // Task with multiple scheduled sessions
        let task = tasks::create_task(
            &db,
            CreateTaskInput {
                project_id: None,
                title: "Build sync engine".to_string(),
                description: None,
                status: Some("in_progress".to_string()),
                priority: Some("high".to_string()),
                due_at: None,
                start_at: None,
                estimated_minutes: Some(120),
                actual_minutes: None,
                category: None,
                recurrence_rule: None,
                recurrence_timezone: None,
                reminder_at: None,
                subtasks: None,
            },
        )
        .unwrap();

        // Session 1 overlaps Daily Standup -> conflict detection must catch it!
        let s1 = calendar::schedule_task_session(
            &db,
            CreateTaskSessionInput {
                task_id: task.id.clone(),
                calendar_id: Some(cal.id.clone()),
                title: None,
                start_at: (base + Duration::minutes(150)).to_rfc3339(),
                end_at: (base + Duration::minutes(210)).to_rfc3339(),
                timezone: Some("UTC".to_string()),
                notes: None,
            },
        )
        .unwrap();

        let _s2 = calendar::schedule_task_session(
            &db,
            CreateTaskSessionInput {
                task_id: task.id.clone(),
                calendar_id: Some(cal.id.clone()),
                title: None,
                start_at: (base + Duration::hours(5)).to_rfc3339(),
                end_at: (base + Duration::hours(6)).to_rfc3339(),
                timezone: Some("UTC".to_string()),
                notes: None,
            },
        )
        .unwrap();

        assert_eq!(
            calendar::list_task_sessions(&db, Some(&task.id))
                .unwrap()
                .len(),
            2
        );

        let conflicts = calendar::detect_conflicts(
            &db,
            &base.to_rfc3339(),
            &(base + Duration::days(1)).to_rfc3339(),
        )
        .unwrap();
        assert!(!conflicts.is_empty());

        // Completing a session MUST NOT automatically complete the parent task!
        let completed_session =
            calendar::complete_task_session(&db, &s1.id, "completed", Some(60)).unwrap();
        assert_eq!(completed_session.status, "completed");
        let task_after = tasks::get_task(&db, &task.id).unwrap().unwrap();
        assert_eq!(task_after.status, "in_progress");
        assert_eq!(task_after.actual_minutes, Some(60));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sync_engine_selective_duplicate_prevention_conflicts_and_safe_disconnect() {
        let (db, dir) = fresh_test_db();
        let store = InMemoryCredentialStore::new();

        let conn = repo::upsert_external_connection(
            &db,
            None,
            "google_calendar",
            "Google Work",
            Some("user@example.com"),
            "connected",
            None,
            None,
        )
        .unwrap();
        store
            .save_secret(&google_calendar::token_secret_ref(&conn.id), "secret-token")
            .unwrap();
        assert!(
            store
                .has_secret(&google_calendar::token_secret_ref(&conn.id))
                .unwrap()
        );

        let local_cal = calendar::list_calendars(&db).unwrap()[0].clone();
        let mapping = repo::upsert_external_calendar_mapping(
            &db,
            &conn.id,
            "ext-cal-1",
            "Work",
            Some("#65d6a4"),
            Some(&local_cal.id),
            true,
            "two_way",
        )
        .unwrap();

        let now = Utc::now();
        let payload = sync::ExternalEventPayload {
            external_event_id: "g-ev-100".to_string(),
            title: "Design Review".to_string(),
            description: Some("Quarterly roadmap".to_string()),
            location: None,
            start_at: (now + Duration::hours(4)).to_rfc3339(),
            end_at: (now + Duration::hours(5)).to_rfc3339(),
            all_day: false,
            timezone: "UTC".to_string(),
            status: "confirmed".to_string(),
            etag: Some("etag-1".to_string()),
            updated_at: Some(now.to_rfc3339()),
        };

        // First import -> imported
        let r1 = sync::reconcile_imported_event(
            &db,
            &conn.id,
            &mapping,
            &local_cal.id,
            "google",
            &payload,
        )
        .unwrap();
        assert_eq!(r1, "imported");

        // Second identical import -> skipped (no duplicates!)
        let r2 = sync::reconcile_imported_event(
            &db,
            &conn.id,
            &mapping,
            &local_cal.id,
            "google",
            &payload,
        )
        .unwrap();
        assert_eq!(r2, "skipped");
        assert_eq!(repo::list_raw_events(&db, None, true).unwrap().len(), 1);

        // Modify local event AND external event -> Conflict detected (never blindly overwrites!)
        let local_ev = repo::list_raw_events(&db, None, true)
            .unwrap()
            .pop()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(15));
        let _ = calendar::update_event(
            &db,
            &local_ev.id,
            UpdateEventInput {
                title: Some("Design Review (Local Edit)".to_string()),
                ..Default::default()
            },
        )
        .unwrap();

        let mut ext_changed = payload.clone();
        ext_changed.title = "Design Review (External Edit)".to_string();
        let r3 = sync::reconcile_imported_event(
            &db,
            &conn.id,
            &mapping,
            &local_cal.id,
            "google",
            &ext_changed,
        )
        .unwrap();
        assert_eq!(r3, "conflict");

        let pending_conflicts = repo::list_sync_conflicts(&db, true).unwrap();
        assert_eq!(pending_conflicts.len(), 1);

        // Resolve conflict by keeping external
        sync::resolve_sync_conflict(&db, &pending_conflicts[0].id, "keep_external").unwrap();
        let updated_ev = repo::get_event(&db, &local_ev.id).unwrap().unwrap();
        assert_eq!(updated_ev.title, "Design Review (External Edit)");

        // Export-only skips import
        let export_map =
            repo::configure_external_calendar_mapping(&db, &mapping.id, true, "export_only", None)
                .unwrap();
        let r4 = sync::reconcile_imported_event(
            &db,
            &conn.id,
            &export_map,
            &local_cal.id,
            "google",
            &ext_changed,
        )
        .unwrap();
        assert_eq!(r4, "skipped");

        // Apple Reminders duplicate prevention & completion-state mapping
        let rem_conn = repo::upsert_external_connection(
            &db,
            None,
            "apple_reminders",
            "Apple Reminders",
            None,
            "connected",
            None,
            None,
        )
        .unwrap();
        let rem_payload = sync::ExternalReminderPayload {
            external_task_id: "ek-rem-1".to_string(),
            list_id: "list-1".to_string(),
            list_name: "Personal".to_string(),
            title: "Renew passport".to_string(),
            description: None,
            completed: false,
            priority: 1,
            due_at: None,
            updated_at: Some(now.to_rfc3339()),
        };
        assert_eq!(
            sync::reconcile_imported_reminder(&db, &rem_conn.id, &rem_payload).unwrap(),
            "imported"
        );
        assert_eq!(
            sync::reconcile_imported_reminder(&db, &rem_conn.id, &rem_payload).unwrap(),
            "skipped"
        );

        // Retry queue enqueue
        let q_id = sync::enqueue_sync_retry(
            &db,
            &conn.id,
            "event",
            &local_ev.id,
            "update",
            "{}",
            Some("network timeout"),
        )
        .unwrap();
        assert!(!q_id.is_empty());

        // Safe disconnect removes vault token and marks disconnected without deleting events
        let disc = sync::disconnect_external_connection(&db, &store, &conn.id).unwrap();
        assert_eq!(disc.status, "disconnected");
        assert!(
            !store
                .has_secret(&google_calendar::token_secret_ref(&conn.id))
                .unwrap()
        );
        assert_eq!(repo::list_raw_events(&db, None, true).unwrap().len(), 1);

        // Apple Reminders sync config persistence & validation
        let rem_cfg = sync::AppleRemindersSyncConfig {
            enabled: true,
            sync_direction: "two_way".to_string(),
            target_list_id: Some("list-work".to_string()),
            target_list_name: Some("Work".to_string()),
            auto_upload: true,
        };
        let saved_cfg = sync::save_apple_reminders_config(&db, &rem_cfg).unwrap();
        assert_eq!(saved_cfg.target_list_id.as_deref(), Some("list-work"));
        assert_eq!(
            sync::load_apple_reminders_config(&db).sync_direction,
            "two_way"
        );
        assert!(
            sync::save_apple_reminders_config(
                &db,
                &sync::AppleRemindersSyncConfig {
                    sync_direction: "invalid_mode".to_string(),
                    ..rem_cfg
                }
            )
            .is_err()
        );

        // Sync conflict deduplication & Dismiss All
        let _ = repo::create_sync_conflict(
            &db,
            &conn.id,
            "event",
            &local_ev.id,
            "ext-dup-1",
            "{}",
            "{}",
            "Conflict 1",
        )
        .unwrap();
        let _ = repo::create_sync_conflict(
            &db,
            &conn.id,
            "event",
            &local_ev.id,
            "ext-dup-1",
            "{}",
            "{}",
            "Conflict 1 updated",
        )
        .unwrap();
        assert_eq!(repo::list_sync_conflicts(&db, true).unwrap().len(), 1);
        assert_eq!(repo::dismiss_all_pending_sync_conflicts(&db).unwrap(), 1);
        assert!(repo::list_sync_conflicts(&db, true).unwrap().is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reminder_engine_scheduling_rescheduling_cancellation_and_recovery() {
        let (db, dir) = fresh_test_db();

        let due_future = (Utc::now() + Duration::hours(3)).to_rfc3339();
        let task = tasks::create_task(
            &db,
            CreateTaskInput {
                project_id: None,
                title: "Submit report".to_string(),
                description: None,
                status: Some("todo".to_string()),
                priority: Some("high".to_string()),
                due_at: Some(due_future),
                start_at: None,
                estimated_minutes: None,
                actual_minutes: None,
                category: None,
                recurrence_rule: None,
                recurrence_timezone: None,
                reminder_at: None,
                subtasks: None,
            },
        )
        .unwrap();

        let pending = repo::list_reminder_schedules(&db, Some("pending")).unwrap();
        assert!(pending.len() >= 2); // upcoming (30m before) + due

        // Reschedule task due date -> old pending cancelled, new ones created
        let new_due = (Utc::now() + Duration::hours(6)).to_rfc3339();
        let _ = tasks::update_task(
            &db,
            &task.id,
            UpdateTaskInput {
                due_at: Some(Some(new_due)),
                ..Default::default()
            },
        )
        .unwrap();
        let cancelled = repo::list_reminder_schedules(&db, Some("cancelled")).unwrap();
        assert!(cancelled.len() >= 2);

        // Insert a due reminder (5m ago) and expired reminder (30h ago) -> test restart recovery
        let _ = repo::upsert_reminder_schedule(
            &db,
            "task_reminder",
            &task.id,
            "Due test",
            "Should deliver",
            &(Utc::now() - Duration::minutes(5)).to_rfc3339(),
            "UTC",
            None,
            Some("test-due-1"),
        )
        .unwrap();
        let _ = repo::upsert_reminder_schedule(
            &db,
            "task_reminder",
            &task.id,
            "Expired test",
            "Should expire",
            &(Utc::now() - Duration::hours(30)).to_rfc3339(),
            "UTC",
            None,
            Some("test-exp-1"),
        )
        .unwrap();

        let (delivered, expired) = reminders::reconcile_and_deliver_due_reminders(&db).unwrap();
        assert_eq!(delivered, 1);
        assert_eq!(expired, 1);

        // Running reconciliation again delivers 0 duplicates
        let (delivered_again, _) = reminders::reconcile_and_deliver_due_reminders(&db).unwrap();
        assert_eq!(delivered_again, 0);

        // Archiving task cancels remaining pending reminders
        let _ = tasks::archive_task(&db, &task.id, true).unwrap();
        assert!(
            repo::list_reminder_schedules(&db, Some("pending"))
                .unwrap()
                .is_empty()
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ai_proposals_enforce_explicit_approval_and_insights_use_real_data() {
        let (db, dir) = fresh_test_db();
        let gateway = AIGateway::new();
        let store = InMemoryCredentialStore::new();

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();

        // 1. Propose tasks from natural language -> MUST NOT silently insert tasks!
        let prop = rt
            .block_on(ai_assistant::propose_tasks_from_instruction(
                &db,
                &gateway,
                &store,
                "Break database assignment into smaller tasks tomorrow urgent 2 hours",
                None,
            ))
            .unwrap();
        assert_eq!(prop.status, "pending");
        assert!(
            tasks::list_tasks(&db, TaskFilter::default())
                .unwrap()
                .is_empty()
        );

        // 2. Approve proposal -> creates task with subtasks
        let applied = ai_assistant::approve_and_apply_proposal(&db, &prop.id, None).unwrap();
        assert_eq!(applied.status, "applied");
        let created_tasks = tasks::list_tasks(&db, TaskFilter::default()).unwrap();
        assert_eq!(created_tasks.len(), 1);
        assert!(!created_tasks[0].subtasks.is_empty());

        // 3. AI Schedule Proposal -> respects working hours, warns on errored external calendar, requires approval
        let _ = ai_assistant::save_working_hours(
            &db,
            &WorkingHoursConfig {
                start_hour: 0,
                end_hour: 24,
                work_days: vec![1, 2, 3, 4, 5, 6, 7],
                timezone: "UTC".to_string(),
                buffer_minutes: 10,
            },
        )
        .unwrap();
        let _ = repo::upsert_external_connection(
            &db,
            None,
            "google_calendar",
            "Work Google",
            None,
            "needs_reauth",
            None,
            Some("Token expired"),
        )
        .unwrap();

        let sched_prop = rt
            .block_on(ai_assistant::generate_scheduling_proposal(
                &db, &gateway, &store, "weekly", None,
            ))
            .unwrap();
        assert_eq!(sched_prop.status, "pending");
        // No sessions created yet before approval!
        assert!(calendar::list_task_sessions(&db, None).unwrap().is_empty());

        let parsed_sched: ai_assistant::ScheduleProposalPayload =
            serde_json::from_str(&sched_prop.payload_json).unwrap();
        assert!(!parsed_sched.warnings.is_empty());
        assert!(!parsed_sched.blocks.is_empty());

        // Approve schedule proposal -> creates sessions
        let applied_sched =
            ai_assistant::approve_and_apply_proposal(&db, &sched_prop.id, None).unwrap();
        assert_eq!(applied_sched.status, "applied");
        assert!(!calendar::list_task_sessions(&db, None).unwrap().is_empty());

        // 4. Insights reflect real stored data (1 task, 0 completed, 1+ scheduled session)
        let report = insights::compute_productivity_insights(&db).unwrap();
        assert_eq!(report.total_tasks, 1);
        assert_eq!(report.completed_tasks, 0);
        assert!(report.scheduled_sessions_count >= 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ai_chat_tools_crud_sessions_duplicates_failures_and_provider_schemas() {
        use crate::productivity::tools::{
            self, ToolCallRequest, gemini_compatible_tools_json, openai_compatible_tools_json,
        };
        use serde_json::json;

        let (db, dir) = fresh_test_db();

        // Provider tool-calling compatibility schemas (24 tools each)
        assert_eq!(tools::productivity_tool_definitions().len(), 24);
        let openai_tools = openai_compatible_tools_json();
        assert_eq!(openai_tools.as_array().unwrap().len(), 24);
        let gemini_tools = gemini_compatible_tools_json();
        assert_eq!(
            gemini_tools[0]["functionDeclarations"]
                .as_array()
                .unwrap()
                .len(),
            24
        );

        // Project + Task CRUD via tools + duplicate prevention
        let p1 = tools::execute_tool(
            &db,
            &ToolCallRequest {
                tool_name: "create_project".to_string(),
                arguments: json!({ "name": "Kriptografi" }),
            },
        );
        assert!(p1.ok);
        let project_id = p1.data["project"]["id"].as_str().unwrap().to_string();

        let t1 = tools::execute_tool(
            &db,
            &ToolCallRequest {
                tool_name: "create_task".to_string(),
                arguments: json!({
                    "title": "Belajar kriptografi",
                    "project_id": project_id,
                    "priority": "high",
                    "estimated_minutes": 120
                }),
            },
        );
        assert!(t1.ok);
        let task_id = t1.data["task"]["id"].as_str().unwrap().to_string();

        // Duplicate prevention on repeated create_task
        let t1_dup = tools::execute_tool(
            &db,
            &ToolCallRequest {
                tool_name: "create_task".to_string(),
                arguments: json!({ "title": "Belajar kriptografi" }),
            },
        );
        assert!(t1_dup.ok);
        assert_eq!(t1_dup.data["deduplicated"], json!(true));
        assert_eq!(t1_dup.data["task"]["id"].as_str().unwrap(), task_id);

        // Update + Read details
        let upd = tools::execute_tool(
            &db,
            &ToolCallRequest {
                tool_name: "update_task".to_string(),
                arguments: json!({ "task_id": task_id, "priority": "urgent" }),
            },
        );
        assert!(upd.ok);
        assert_eq!(upd.data["priority"], json!("urgent"));

        // Calendar Event + Task Session via tools
        let s_start = (Utc::now() + Duration::hours(3)).to_rfc3339();
        let s_end = (Utc::now() + Duration::hours(5)).to_rfc3339();
        let sess = tools::execute_tool(
            &db,
            &ToolCallRequest {
                tool_name: "create_task_session".to_string(),
                arguments: json!({
                    "task_id": task_id,
                    "start_at": s_start,
                    "end_at": s_end
                }),
            },
        );
        assert!(sess.ok);
        let session_id = sess.data["session"]["id"].as_str().unwrap().to_string();

        // Duplicate session prevented
        let sess_dup = tools::execute_tool(
            &db,
            &ToolCallRequest {
                tool_name: "create_task_session".to_string(),
                arguments: json!({
                    "task_id": task_id,
                    "start_at": s_start,
                    "end_at": s_end
                }),
            },
        );
        assert!(sess_dup.ok);
        assert_eq!(sess_dup.data["deduplicated"], json!(true));

        // Complete task session -> parent task stays incomplete!
        let done_sess = tools::execute_tool(
            &db,
            &ToolCallRequest {
                tool_name: "complete_task_session".to_string(),
                arguments: json!({ "session_id": session_id, "actual_minutes": 115 }),
            },
        );
        assert!(done_sess.ok);
        let details = tools::execute_tool(
            &db,
            &ToolCallRequest {
                tool_name: "get_task_details".to_string(),
                arguments: json!({ "task_id": task_id }),
            },
        );
        assert!(details.ok);
        assert_ne!(details.data["task"]["status"], json!("done"));
        assert_eq!(details.data["task"]["actual_minutes"], json!(115));

        // Explicit complete_task marks task done
        let comp = tools::execute_tool(
            &db,
            &ToolCallRequest {
                tool_name: "complete_task".to_string(),
                arguments: json!({ "task_id": task_id }),
            },
        );
        assert!(comp.ok);
        assert_eq!(comp.data["status"], json!("done"));

        // Tool failure must NOT produce fake success
        let bad = tools::execute_tool(
            &db,
            &ToolCallRequest {
                tool_name: "delete_calendar_event".to_string(),
                arguments: json!({ "event_id": "nonexistent-event-id" }),
            },
        );
        assert!(!bad.ok);
        assert!(bad.error.is_some());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn chat_orchestrator_multiturn_reference_ambiguity_approval_and_destructive_auth() {
        use crate::ai::providers::AIMessage;
        use crate::database::repositories::conversation as conv_repo;
        use crate::productivity::chat_orchestrator::{
            ProductivityIntent, ToolProposalPreview, approve_and_execute_tool_proposal,
            orchestrate_chat_productivity_turn,
        };
        use crate::productivity::tools::ToolRiskLevel;

        let (db, dir) = fresh_test_db();
        let conv = conv_repo::create(&db, "Productivity Chat".to_string()).unwrap();

        // Turn 1: "Buatkan task belajar kriptografi." -> creates pending proposal (not silently applied!)
        let hist1 = vec![AIMessage {
            role: "user".to_string(),
            content: "Buatkan task belajar kriptografi.".to_string(),
        }];
        let out1 = orchestrate_chat_productivity_turn(&db, &conv.id, &hist1).unwrap();
        assert_eq!(out1.intent, ProductivityIntent::CreateTask);
        let prop1 = out1
            .created_proposal
            .expect("expected task creation proposal");
        assert!(
            tasks::list_tasks(&db, TaskFilter::default())
                .unwrap()
                .is_empty()
        );

        // Approve Turn 1 proposal -> task created in SQLite + UI sync domains returned
        let exec1 = approve_and_execute_tool_proposal(&db, &prop1.id).unwrap();
        assert_eq!(exec1.proposal.status, "applied");
        assert!(exec1.affected_domains.contains(&"tasks".to_string()));
        assert_eq!(
            tasks::list_tasks(&db, TaskFilter::default()).unwrap().len(),
            1
        );

        // Turn 2 (Multi-turn contextual reference): "Jadwalkan besok jam 9 selama 2 jam."
        // Must link to existing "Belajar kriptografi" task rather than creating a duplicate!
        let hist2 = vec![
            AIMessage {
                role: "user".to_string(),
                content: "Buatkan task belajar kriptografi.".to_string(),
            },
            AIMessage {
                role: "assistant".to_string(),
                content: "Task Belajar kriptografi sudah dibuat.".to_string(),
            },
            AIMessage {
                role: "user".to_string(),
                content: "Jadwalkan besok jam 9 selama 2 jam.".to_string(),
            },
        ];
        let out2 = orchestrate_chat_productivity_turn(&db, &conv.id, &hist2).unwrap();
        let prop2 = out2
            .created_proposal
            .expect("expected calendar session proposal");
        let preview2: ToolProposalPreview = serde_json::from_str(&prop2.payload_json).unwrap();
        assert_eq!(preview2.risk_level, ToolRiskLevel::CalendarMutation);
        assert_eq!(preview2.actions.len(), 1);
        assert_eq!(preview2.actions[0].tool_name, "create_task_session");

        // Approve Turn 2 -> session scheduled, still only 1 task (no duplicate!)
        let exec2 = approve_and_execute_tool_proposal(&db, &prop2.id).unwrap();
        assert_eq!(exec2.proposal.status, "applied");
        assert!(exec2.affected_domains.contains(&"calendar".to_string()));
        assert_eq!(
            tasks::list_tasks(&db, TaskFilter::default()).unwrap().len(),
            1
        );
        assert_eq!(calendar::list_task_sessions(&db, None).unwrap().len(), 1);

        // Destructive action: "Hapus task belajar kriptografi" -> HighRiskDestructive confirmation required!
        let hist_del = vec![AIMessage {
            role: "user".to_string(),
            content: "Hapus task belajar kriptografi".to_string(),
        }];
        let out_del = orchestrate_chat_productivity_turn(&db, &conv.id, &hist_del).unwrap();
        assert_eq!(out_del.intent, ProductivityIntent::DeleteTask);
        let prop_del = out_del
            .created_proposal
            .expect("expected delete confirmation");
        let preview_del: ToolProposalPreview =
            serde_json::from_str(&prop_del.payload_json).unwrap();
        assert_eq!(preview_del.risk_level, ToolRiskLevel::HighRiskDestructive);
        assert!(preview_del.confirmation_required);
        // Reject destructive proposal -> task remains intact!
        ai_assistant::reject_proposal(&db, &prop_del.id).unwrap();
        assert_eq!(
            tasks::list_tasks(&db, TaskFilter::default()).unwrap().len(),
            1
        );

        // Ambiguous reference when multiple tasks exist -> asks clarification without mutating
        let _ = tasks::create_task(
            &db,
            CreateTaskInput {
                project_id: None,
                title: "Desain UI Dashboard".to_string(),
                description: None,
                status: Some("todo".to_string()),
                priority: Some("medium".to_string()),
                due_at: None,
                start_at: None,
                estimated_minutes: None,
                actual_minutes: None,
                category: None,
                recurrence_rule: None,
                recurrence_timezone: None,
                reminder_at: None,
                subtasks: None,
            },
        )
        .unwrap();
        let conv_new = conv_repo::create(&db, "Fresh Ambiguous Chat".to_string()).unwrap();
        let hist_ambig = vec![AIMessage {
            role: "user".to_string(),
            content: "Ubah deadline tugas itu menjadi Jumat.".to_string(),
        }];
        let out_ambig = orchestrate_chat_productivity_turn(&db, &conv_new.id, &hist_ambig).unwrap();
        assert!(out_ambig.clarification_needed.is_some());
        assert!(out_ambig.created_proposal.is_none());

        // Read intent executes immediately and injects factual SQLite context
        let hist_read = vec![AIMessage {
            role: "user".to_string(),
            content: "Apa jadwalku minggu ini?".to_string(),
        }];
        let out_read = orchestrate_chat_productivity_turn(&db, &conv.id, &hist_read).unwrap();
        assert_eq!(out_read.intent, ProductivityIntent::ReadCalendar);
        assert_eq!(out_read.executed_results.len(), 1);
        assert!(out_read.executed_results[0].ok);
        assert!(
            out_read
                .context_prompt_block
                .unwrap()
                .contains("get_weekly_schedule")
        );

        // Compound Indonesian phrasing: "tambahkan jadwal untuk nanti malam jam 7-9 untuk belajar kriptografi, dan masukkan ke task juga ya"
        let conv_night = conv_repo::create(&db, "Tonight Schedule Chat".to_string()).unwrap();
        let hist_night = vec![AIMessage {
            role: "user".to_string(),
            content: "tambahkan jadwal untuk nanti malam jam 7-9 untuk belajar kriptografi, dan masukkan ke task juga ya".to_string(),
        }];
        let out_night =
            orchestrate_chat_productivity_turn(&db, &conv_night.id, &hist_night).unwrap();
        let prop_night = out_night
            .created_proposal
            .expect("expected tonight proposal");
        let prev_night: ToolProposalPreview =
            serde_json::from_str(&prop_night.payload_json).unwrap();
        assert_eq!(
            prev_night.task_title.as_deref(),
            Some("Belajar kriptografi")
        );
        assert_eq!(prev_night.estimated_minutes, Some(120));
        let start_local = tasks::parse_rfc3339_utc(prev_night.start_at.as_deref().unwrap())
            .unwrap()
            .with_timezone(&chrono::Local);
        assert_eq!(start_local.date_naive(), chrono::Local::now().date_naive());
        assert_eq!(start_local.format("%H:%M").to_string(), "19:00");

        let _ = fs::remove_dir_all(&dir);
    }
}
