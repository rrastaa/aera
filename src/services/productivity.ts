import { invoke } from "@tauri-apps/api/core";

// ============================================================
// TYPES
// ============================================================

export type TaskStatus = "inbox" | "todo" | "in_progress" | "done" | "cancelled";
export type TaskPriority = "low" | "medium" | "high" | "urgent";
export type CalendarSource = "aera" | "apple" | "google";
export type SyncDirection = "import_only" | "export_only" | "two_way";

export interface Project {
  id: string;
  name: string;
  description: string | null;
  color: string;
  icon: string | null;
  archived: boolean;
  sort_order: number;
  created_at: string;
  updated_at: string;
}

export interface Subtask {
  id: string;
  task_id: string;
  title: string;
  completed: boolean;
  sort_order: number;
  created_at: string;
  updated_at: string;
}

export interface Task {
  id: string;
  project_id: string | null;
  title: string;
  description: string | null;
  status: TaskStatus;
  priority: TaskPriority;
  due_at: string | null;
  start_at: string | null;
  completed_at: string | null;
  estimated_minutes: number | null;
  actual_minutes: number | null;
  category: string | null;
  recurrence_rule: string | null;
  recurrence_timezone: string | null;
  reminder_at: string | null;
  archived: boolean;
  sort_order: number;
  created_at: string;
  updated_at: string;
  subtasks: Subtask[];
}

export interface CreateTaskInput {
  project_id?: string | null;
  title: string;
  description?: string | null;
  status?: TaskStatus;
  priority?: TaskPriority;
  due_at?: string | null;
  start_at?: string | null;
  estimated_minutes?: number | null;
  actual_minutes?: number | null;
  category?: string | null;
  recurrence_rule?: string | null;
  recurrence_timezone?: string | null;
  reminder_at?: string | null;
  subtasks?: string[];
}

export interface UpdateTaskInput {
  project_id?: string | null;
  title?: string;
  description?: string | null;
  status?: TaskStatus;
  priority?: TaskPriority;
  due_at?: string | null;
  start_at?: string | null;
  estimated_minutes?: number | null;
  actual_minutes?: number | null;
  category?: string | null;
  recurrence_rule?: string | null;
  recurrence_timezone?: string | null;
  reminder_at?: string | null;
  archived?: boolean;
  sort_order?: number;
}

export interface TaskFilter {
  view?: "inbox" | "today" | "upcoming" | "all" | "completed" | "archived";
  project_id?: string | null;
  status?: TaskStatus | null;
  priority?: TaskPriority | null;
  category?: string | null;
  search?: string;
  sort_by?: "due_at" | "priority" | "created_at" | "updated_at" | "title" | "sort_order";
  sort_dir?: "asc" | "desc";
  include_archived?: boolean;
}

export interface Calendar {
  id: string;
  name: string;
  description: string | null;
  color: string;
  source: CalendarSource;
  timezone: string;
  is_default: boolean;
  is_visible: boolean;
  is_read_only: boolean;
  external_connection_id: string | null;
  external_calendar_id: string | null;
  created_at: string;
  updated_at: string;
}

export interface CalendarEvent {
  id: string;
  calendar_id: string;
  task_id: string | null;
  title: string;
  description: string | null;
  location: string | null;
  start_at: string;
  end_at: string;
  all_day: boolean;
  timezone: string;
  recurrence_rule: string | null;
  status: string;
  source: CalendarSource;
  is_task_session: boolean;
  session_completed: boolean;
  external_event_id: string | null;
  external_etag: string | null;
  last_synced_at: string | null;
  created_at: string;
  updated_at: string;
  occurrence_id: string | null;
  calendar_name: string | null;
  calendar_color: string | null;
}

export interface CreateEventInput {
  calendar_id?: string | null;
  task_id?: string | null;
  title: string;
  description?: string | null;
  location?: string | null;
  start_at: string;
  end_at: string;
  all_day?: boolean;
  timezone?: string;
  recurrence_rule?: string | null;
  status?: string;
  is_task_session?: boolean;
}

export interface UpdateEventInput {
  calendar_id?: string;
  task_id?: string | null;
  title?: string;
  description?: string | null;
  location?: string | null;
  start_at?: string;
  end_at?: string;
  all_day?: boolean;
  timezone?: string;
  recurrence_rule?: string | null;
  status?: string;
  session_completed?: boolean;
}

export interface TaskSession {
  id: string;
  task_id: string;
  calendar_event_id: string;
  planned_minutes: number;
  actual_minutes: number | null;
  status: "scheduled" | "in_progress" | "completed" | "skipped";
  notes: string | null;
  start_at: string;
  end_at: string;
  calendar_id: string;
  title: string;
  created_at: string;
  updated_at: string;
}

export interface ScheduleConflict {
  event_a_id: string;
  event_a_title: string;
  event_b_id: string;
  event_b_title: string;
  overlap_start: string;
  overlap_end: string;
  overlap_minutes: number;
}

export interface ExternalConnection {
  id: string;
  provider: "apple_calendar" | "google_calendar" | "apple_reminders";
  account_label: string;
  account_email: string | null;
  status: "disconnected" | "connected" | "permission_denied" | "error" | "needs_reauth";
  credential_ref: string | null;
  last_synced_at: string | null;
  last_error: string | null;
  created_at: string;
  updated_at: string;
}

export interface ExternalCalendarMapping {
  id: string;
  connection_id: string;
  external_calendar_id: string;
  external_calendar_name: string;
  external_color: string | null;
  local_calendar_id: string | null;
  enabled: boolean;
  sync_direction: SyncDirection;
  sync_token: string | null;
  last_synced_at: string | null;
  last_error: string | null;
  created_at: string;
  updated_at: string;
}

export interface SyncConflict {
  id: string;
  connection_id: string;
  entity_type: string;
  local_entity_id: string;
  external_entity_id: string;
  local_snapshot_json: string;
  external_snapshot_json: string;
  conflict_reason: string;
  resolution_status: string;
  resolved_at: string | null;
  created_at: string;
}

export interface SyncReport {
  connection_id: string;
  provider: string;
  imported: number;
  exported: number;
  updated: number;
  conflicts: number;
  skipped: number;
  errors: string[];
  synced_at: string;
}

export interface GoogleOAuthClientStatus {
  configured: boolean;
  source: "custom" | "built_in" | "none" | string;
  has_built_in: boolean;
  redirect_uri: string;
  has_client_secret: boolean;
}

export interface GoogleOAuthFlowEvent {
  ok: boolean;
  cancelled: boolean;
  account_email: string | null;
  connection_id: string | null;
  imported: number;
  updated: number;
  exported: number;
  error: string | null;
}

export interface GoogleAuthSession {
  auth_url: string;
  state: string;
  code_verifier: string;
  redirect_uri: string;
}

export interface NativePermissionsStatus {
  apple_calendar: string;
  apple_reminders: string;
  notifications: string;
}

export interface ReminderSchedule {
  id: string;
  entity_type: string;
  entity_id: string;
  title: string;
  body: string;
  scheduled_for: string;
  timezone: string;
  recurrence_rule: string | null;
  status: string;
  native_identifier: string | null;
  delivered_at: string | null;
  created_at: string;
  updated_at: string;
}

export interface WorkingHoursConfig {
  start_hour: number;
  end_hour: number;
  work_days: number[];
  timezone: string;
  buffer_minutes: number;
}

export interface AIProposal {
  id: string;
  proposal_type: "task_creation" | "task_breakdown" | "schedule_plan" | "reschedule";
  conversation_id: string | null;
  title: string;
  summary: string;
  payload_json: string;
  status: "pending" | "approved" | "rejected" | "applied" | "failed";
  created_at: string;
  reviewed_at: string | null;
  applied_at: string | null;
  result_json: string | null;
}

export interface ProductivityInsights {
  total_tasks: number;
  completed_tasks: number;
  active_tasks: number;
  overdue_tasks: number;
  completion_rate: number;
  by_priority: { label: string; count: number }[];
  by_project: { label: string; count: number }[];
  estimated_vs_actual: {
    sample_size: number;
    total_estimated_minutes: number;
    total_actual_minutes: number;
    average_variance_minutes: number | null;
  };
  weekly_trend: {
    week_start: string;
    created_count: number;
    completed_count: number;
  }[];
  scheduled_sessions_count: number;
  completed_sessions_count: number;
}

// ============================================================
// PROJECTS & TASKS API
// ============================================================

export const listProjects = (includeArchived = false) =>
  invoke<Project[]>("list_projects", { includeArchived });

export const createProject = (input: {
  name: string;
  description?: string;
  color?: string;
  icon?: string;
}) => invoke<Project>("create_project", { input });

export const deleteProject = (id: string) => invoke<void>("delete_project", { id });

export const listTasks = (filter?: TaskFilter) =>
  invoke<Task[]>("list_tasks", { filter: filter ?? {} });

export const createTask = (input: CreateTaskInput) =>
  invoke<Task>("create_task", { input });

export const updateTask = (id: string, input: UpdateTaskInput) =>
  invoke<Task>("update_task", { id, input });

export const transitionTaskStatus = (id: string, status: TaskStatus) =>
  invoke<Task>("transition_task_status", { id, status });

export const archiveTask = (id: string, archived: boolean) =>
  invoke<Task>("archive_task", { id, archived });

export const deleteTask = (id: string) => invoke<void>("delete_task", { id });

export const createSubtask = (taskId: string, title: string) =>
  invoke<Subtask>("create_subtask", { taskId, title });

export const updateSubtask = (
  subtaskId: string,
  updates: { title?: string; completed?: boolean },
) => invoke<Subtask>("update_subtask", { subtaskId, ...updates });

export const deleteSubtask = (subtaskId: string) =>
  invoke<void>("delete_subtask", { subtaskId });

// ============================================================
// TASK NOTES API
// ============================================================

export interface TaskNote {
  id: string;
  title: string;
  content: string;
  project_id: string | null;
  accent_color: string | null;
  is_pinned: boolean;
  archived: boolean;
  created_at: string;
  updated_at: string;
}

export interface CreateNoteInput {
  title: string;
  content?: string | null;
  project_id?: string | null;
  accent_color?: string | null;
  is_pinned?: boolean;
}

export interface UpdateNoteInput {
  title?: string;
  content?: string;
  project_id?: string | null;
  accent_color?: string | null;
  is_pinned?: boolean;
  archived?: boolean;
}

export interface NoteFilter {
  search?: string;
  project_id?: string | null;
  only_pinned?: boolean;
  include_archived?: boolean;
}

export const listNotes = (filter?: NoteFilter) =>
  invoke<TaskNote[]>("list_notes", { filter: filter ?? null });

export const createNote = (input: CreateNoteInput) =>
  invoke<TaskNote>("create_note", { input });

export const updateNote = (noteId: string, input: UpdateNoteInput) =>
  invoke<TaskNote>("update_note", { noteId, input });

export const deleteNote = (noteId: string) =>
  invoke<void>("delete_note", { noteId });

export const convertNoteToTask = (noteId: string, priority?: TaskPriority) =>
  invoke<Task>("convert_note_to_task", { noteId, priority: priority ?? null });

// ============================================================
// CALENDAR & SESSIONS API
// ============================================================

export const listCalendars = () => invoke<Calendar[]>("list_calendars");

export const createCalendar = (input: {
  name: string;
  description?: string;
  color?: string;
  timezone?: string;
  is_visible?: boolean;
}) => invoke<Calendar>("create_calendar", { input });

export const updateCalendar = (
  id: string,
  input: {
    name?: string;
    color?: string;
    timezone?: string;
    is_visible?: boolean;
  },
) => invoke<Calendar>("update_calendar", { id, input });

export const deleteCalendar = (id: string) =>
  invoke<void>("delete_calendar", { id });

export const listCalendarEvents = (params: {
  rangeStart: string;
  rangeEnd: string;
  sources?: CalendarSource[];
  calendarIds?: string[];
  includeHidden?: boolean;
}) => invoke<CalendarEvent[]>("list_calendar_events", params);

export const createCalendarEvent = (input: CreateEventInput) =>
  invoke<CalendarEvent>("create_calendar_event", { input });

export const updateCalendarEvent = (id: string, input: UpdateEventInput) =>
  invoke<CalendarEvent>("update_calendar_event", { id, input });

export const deleteCalendarEvent = (id: string) =>
  invoke<void>("delete_calendar_event", { id });

export const detectCalendarConflicts = (rangeStart: string, rangeEnd: string) =>
  invoke<ScheduleConflict[]>("detect_calendar_conflicts", { rangeStart, rangeEnd });

export const scheduleTaskSession = (input: {
  task_id: string;
  calendar_id?: string;
  title?: string;
  start_at: string;
  end_at: string;
  timezone?: string;
  notes?: string;
}) => invoke<TaskSession>("schedule_task_session", { input });

export const listTaskSessions = (taskId?: string) =>
  invoke<TaskSession[]>("list_task_sessions", { taskId: taskId ?? null });

export const updateTaskSessionStatus = (
  sessionId: string,
  status: TaskSession["status"],
  actualMinutes?: number,
) =>
  invoke<TaskSession>("update_task_session_status", {
    sessionId,
    status,
    actualMinutes: actualMinutes ?? null,
  });

// ============================================================
// SYNC, EXTERNAL CONNECTIONS & NOTIFICATIONS API
// ============================================================

export const listExternalConnections = () =>
  invoke<ExternalConnection[]>("list_external_connections");

export const getNativePermissionsStatus = () =>
  invoke<NativePermissionsStatus>("get_native_permissions_status");

export const connectAppleCalendar = () =>
  invoke<ExternalConnection>("connect_apple_calendar");

export const connectAppleReminders = () =>
  invoke<ExternalConnection>("connect_apple_reminders");

export interface NativeReminderList {
  id: string;
  title: string;
  color: string | null;
  allows_modifications: boolean;
}

export interface AppleRemindersSyncConfig {
  enabled: boolean;
  sync_direction: SyncDirection;
  target_list_id: string | null;
  target_list_name: string | null;
  auto_upload: boolean;
}

export const listAppleReminderLists = () =>
  invoke<NativeReminderList[]>("list_apple_reminder_lists");

export const getAppleRemindersSyncConfig = () =>
  invoke<AppleRemindersSyncConfig>("get_apple_reminders_sync_config");

export const saveAppleRemindersSyncConfig = (config: AppleRemindersSyncConfig) =>
  invoke<AppleRemindersSyncConfig>("save_apple_reminders_sync_config", { config });

export interface AutoSyncConfig {
  enabled: boolean;
  interval_seconds: number;
  sync_on_focus: boolean;
}

export interface AutoSyncSummary {
  ran: boolean;
  reason: string;
  skipped_reason: string | null;
  connections_synced: number;
  imported: number;
  updated: number;
  exported: number;
  conflicts: number;
  errors: string[];
  domains: string[];
  synced_at: string;
}

export const getAutoSyncConfig = () =>
  invoke<AutoSyncConfig>("get_auto_sync_config");

export const saveAutoSyncConfig = (config: AutoSyncConfig) =>
  invoke<AutoSyncConfig>("save_auto_sync_config", { config });

export const syncAllConnectedProviders = (
  reason: "manual" | "focus" | "online" = "manual",
  force = false,
) =>
  invoke<AutoSyncSummary>("sync_all_connected_providers", {
    reason,
    force,
  });

export const getGoogleOAuthClientStatus = () =>
  invoke<GoogleOAuthClientStatus>("get_google_oauth_client_status");

export const saveGoogleOAuthClientConfig = (params: {
  clientId: string;
  clientSecret?: string;
  redirectUri?: string;
}) => invoke<GoogleOAuthClientStatus>("save_google_oauth_client_config", params);

export const clearGoogleOAuthClientConfig = () =>
  invoke<GoogleOAuthClientStatus>("clear_google_oauth_client_config");

export const startGoogleCalendarOAuth = () =>
  invoke<GoogleAuthSession>("start_google_calendar_oauth");

export const startGoogleLoopbackOAuth = () =>
  invoke<GoogleAuthSession>("start_google_loopback_oauth");

export const cancelGoogleCalendarOAuth = () =>
  invoke<boolean>("cancel_google_calendar_oauth");

export const completeGoogleCalendarOAuth = (params: {
  code: string;
  codeVerifier: string;
  redirectUri?: string;
  accountLabel?: string;
}) => invoke<ExternalConnection>("complete_google_calendar_oauth", params);

export const disconnectExternalConnection = (connectionId: string) =>
  invoke<ExternalConnection>("disconnect_external_connection", { connectionId });

export const listExternalCalendarMappings = (connectionId: string) =>
  invoke<ExternalCalendarMapping[]>("list_external_calendar_mappings", { connectionId });

export const configureExternalCalendarMapping = (params: {
  mappingId: string;
  enabled: boolean;
  syncDirection: SyncDirection;
  localCalendarId?: string;
}) => invoke<ExternalCalendarMapping>("configure_external_calendar_mapping", params);

export const triggerExternalSync = (connectionId: string, exportLocalTasks = false) =>
  invoke<SyncReport>("trigger_external_sync", { connectionId, exportLocalTasks });

export const listSyncConflicts = (onlyPending = true) =>
  invoke<SyncConflict[]>("list_sync_conflicts", { onlyPending });

export const resolveSyncConflict = (
  conflictId: string,
  resolution: "keep_local" | "keep_external" | "dismiss",
) => invoke<SyncConflict>("resolve_sync_conflict", { conflictId, resolution });

export const dismissAllSyncConflicts = () =>
  invoke<number>("dismiss_all_sync_conflicts");

export const requestNotificationPermission = () =>
  invoke<boolean>("request_notification_permission");

export const listReminderSchedules = (status?: string) =>
  invoke<ReminderSchedule[]>("list_reminder_schedules", { status: status ?? null });

export const scheduleDailyBriefingReminder = (scheduledFor: string, timezone?: string) =>
  invoke<ReminderSchedule>("schedule_daily_briefing_reminder", {
    scheduledFor,
    timezone: timezone ?? Intl.DateTimeFormat().resolvedOptions().timeZone,
  });

// ============================================================
// AI PROPOSALS, PLANNER & INSIGHTS API
// ============================================================

export const getWorkingHoursConfig = () =>
  invoke<WorkingHoursConfig>("get_working_hours_config");

export const saveWorkingHoursConfig = (config: WorkingHoursConfig) =>
  invoke<WorkingHoursConfig>("save_working_hours_config", { config });

export const proposeTasksFromText = (instruction: string, conversationId?: string) =>
  invoke<AIProposal>("propose_tasks_from_text", {
    instruction,
    conversationId: conversationId ?? null,
  });

export const generateAIScheduleProposal = (horizon: "daily" | "weekly", startDate?: string) =>
  invoke<AIProposal>("generate_ai_schedule_proposal", {
    horizon,
    startDate: startDate ?? null,
  });

export const listAIProposals = (status?: string) =>
  invoke<AIProposal[]>("list_ai_proposals", { status: status ?? null });

export const approveAIProposal = (proposalId: string, editedPayloadJson?: string) =>
  invoke<AIProposal>("approve_ai_proposal", {
    proposalId,
    editedPayloadJson: editedPayloadJson ?? null,
  });

export const rejectAIProposal = (proposalId: string) =>
  invoke<AIProposal>("reject_ai_proposal", { proposalId });

export const getProductivityInsights = () =>
  invoke<ProductivityInsights>("get_productivity_insights");

// ============================================================
// AI CHAT × PRODUCTIVITY TOOL SYSTEM API
// ============================================================

export interface ToolProposalPreview {
  task_title?: string | null;
  project_name?: string | null;
  deadline?: string | null;
  priority?: string | null;
  calendar_name?: string | null;
  start_at?: string | null;
  end_at?: string | null;
  estimated_minutes?: number | null;
  task_session_relationship?: string | null;
  risk_level: "read" | "low_risk_mutation" | "calendar_mutation" | "high_risk_destructive";
  confirmation_required: boolean;
  actions: {
    tool_name: string;
    arguments: Record<string, unknown>;
    risk_level: string;
    human_label: string;
  }[];
}

export interface ProposalExecutionOutcome {
  proposal: AIProposal;
  results: {
    tool_name: string;
    ok: boolean;
    summary: string;
    error: string | null;
    affected_domains: string[];
  }[];
  affected_domains: string[];
  summary: string;
}

export const listConversationPendingProposals = (conversationId: string) =>
  invoke<AIProposal[]>("list_conversation_pending_proposals", { conversationId });

export const approveChatToolProposal = (proposalId: string) =>
  invoke<ProposalExecutionOutcome>("approve_chat_tool_proposal", { proposalId });
