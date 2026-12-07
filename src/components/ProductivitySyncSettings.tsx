import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { Bell, ChevronDown, ChevronRight, ExternalLink, Link2, Loader2, Plus, RefreshCw, Unlink, X } from "lucide-react";
import { openUrl } from "@tauri-apps/plugin-opener";
import SolidSelect from "./SolidSelect";
import { emitToast } from "./ToastNotice";
import { emitProductivityUpdated, subscribeProductivityUpdated } from "../services/productivityEvents";
import {
  cancelGoogleCalendarOAuth,
  clearGoogleOAuthClientConfig,
  completeGoogleCalendarOAuth,
  configureExternalCalendarMapping,
  connectAppleCalendar,
  connectAppleReminders,
  disconnectExternalConnection,
  dismissAllSyncConflicts,
  getAppleRemindersSyncConfig,
  getAutoSyncConfig,
  getGoogleOAuthClientStatus,
  getNativePermissionsStatus,
  getWorkingHoursConfig,
  listAppleReminderLists,
  listExternalCalendarMappings,
  listExternalConnections,
  listSyncConflicts,
  requestNotificationPermission,
  resolveSyncConflict,
  saveAppleRemindersSyncConfig,
  saveAutoSyncConfig,
  saveGoogleOAuthClientConfig,
  saveWorkingHoursConfig,
  startGoogleLoopbackOAuth,
  syncAllConnectedProviders,
  triggerExternalSync,
  type AppleRemindersSyncConfig,
  type AutoSyncConfig,
  type ExternalCalendarMapping,
  type ExternalConnection,
  type GoogleAuthSession,
  type GoogleOAuthClientStatus,
  type GoogleOAuthFlowEvent,
  type NativePermissionsStatus,
  type NativeReminderList,
  type SyncConflict,
  type SyncDirection,
  type WorkingHoursConfig,
} from "../services/productivity";

const inputClasses =
  "h-10 w-full rounded-[9px] border border-[#2b3a57] bg-[#0c1424] px-3 text-[12px] text-[#e8edf8] outline-none focus:border-[#7298ff]";
const labelClasses = "mb-1.5 block text-[11px] font-semibold text-[#a1aec4]";
const primaryBtnClasses =
  "inline-flex cursor-pointer items-center justify-center gap-1.5 rounded-[10px] border border-[rgba(130,163,255,0.35)] bg-gradient-to-br from-[#477ff5] to-[#5d8df2] px-4 py-2 text-[12px] font-[650] text-white transition-[transform,filter] duration-150 hover:enabled:-translate-y-[1px] hover:enabled:brightness-110 disabled:cursor-not-allowed disabled:opacity-60";
const secondaryBtnClasses =
  "inline-flex min-h-9 cursor-pointer items-center justify-center gap-1.5 rounded-lg border border-border-strong bg-elevated px-3.5 text-[11.5px] font-semibold text-text hover:bg-[#293b55] disabled:cursor-not-allowed disabled:opacity-50";
const dangerIconBtnClasses =
  "inline-flex min-h-9 cursor-pointer items-center justify-center gap-1.5 rounded-lg border border-[rgba(255,125,141,0.22)] bg-[rgba(255,125,141,0.08)] px-2.5 text-[11.5px] font-semibold text-danger hover:bg-[rgba(255,125,141,0.16)]";

const CALENDAR_DIRECTION_OPTIONS = [
  { value: "import_only", label: "Import Only" },
  { value: "export_only", label: "Export Only (Auto-Upload)" },
  { value: "two_way", label: "Two-Way (Auto-Upload)" },
];

const REMINDER_DIRECTION_OPTIONS = [
  { value: "two_way", label: "Two-Way (Import & Export)" },
  { value: "export_only", label: "Export Only (AERA → Apple)" },
  { value: "import_only", label: "Import Only (Apple → AERA)" },
];

const AUTO_SYNC_INTERVAL_OPTIONS = [
  { value: "30", label: "Every 30 seconds" },
  { value: "60", label: "Every 1 minute" },
  { value: "120", label: "Every 2 minutes (Recommended)" },
  { value: "300", label: "Every 5 minutes" },
  { value: "900", label: "Every 15 minutes" },
];

export default function ProductivitySyncSettings() {
  const [connections, setConnections] = useState<ExternalConnection[]>([]);
  const [mappingsByConn, setMappingsByConn] = useState<Record<string, ExternalCalendarMapping[]>>(
    {},
  );
  const [syncConflicts, setSyncConflicts] = useState<SyncConflict[]>([]);
  const [permissions, setPermissions] = useState<NativePermissionsStatus | null>(null);
  const [googleStatus, setGoogleStatus] = useState<GoogleOAuthClientStatus | null>(null);
  const [googleClientId, setGoogleClientId] = useState("");
  const [googleClientSecret, setGoogleClientSecret] = useState("");
  const [googleRedirectUri, setGoogleRedirectUri] = useState(
    "http://127.0.0.1:43821/oauth/google/callback",
  );
  const [googleSession, setGoogleSession] = useState<GoogleAuthSession | null>(null);
  const [googleSigningIn, setGoogleSigningIn] = useState(false);
  const [showManualCodeFallback, setShowManualCodeFallback] = useState(false);
  const [showAdvancedGoogleOAuth, setShowAdvancedGoogleOAuth] = useState(false);
  const [highlightGoogleSetup, setHighlightGoogleSetup] = useState(false);
  const [savingAndSigningIn, setSavingAndSigningIn] = useState(false);
  const [googleAuthCode, setGoogleAuthCode] = useState("");
  const [completingManualAuth, setCompletingManualAuth] = useState(false);
  const googleClientIdInputRef = useRef<HTMLInputElement | null>(null);
  const [syncingConnId, setSyncingConnId] = useState<string | null>(null);
  const [syncingAll, setSyncingAll] = useState(false);
  const [autoSyncConfig, setAutoSyncConfig] = useState<AutoSyncConfig>({
    enabled: true,
    interval_seconds: 120,
    sync_on_focus: true,
  });

  const [reminderLists, setReminderLists] = useState<NativeReminderList[]>([]);
  const [remindersConfig, setRemindersConfig] = useState<AppleRemindersSyncConfig>({
    enabled: true,
    sync_direction: "two_way",
    target_list_id: null,
    target_list_name: null,
    auto_upload: true,
  });

  const [workingHours, setWorkingHours] = useState<WorkingHoursConfig>({
    start_hour: 9,
    end_hour: 18,
    work_days: [1, 2, 3, 4, 5],
    timezone: Intl.DateTimeFormat().resolvedOptions().timeZone,
    buffer_minutes: 10,
  });

  const loadAll = useCallback(async () => {
    try {
      const [conns, sConfs, perms, gStat, wh, remCfg, autoCfg] = await Promise.all([
        listExternalConnections(),
        listSyncConflicts(true),
        getNativePermissionsStatus(),
        getGoogleOAuthClientStatus(),
        getWorkingHoursConfig(),
        getAppleRemindersSyncConfig(),
        getAutoSyncConfig().catch(() => null),
      ]);
      setConnections(conns);
      setSyncConflicts(sConfs);
      setPermissions(perms);
      setGoogleStatus(gStat);
      setWorkingHours(wh);
      setRemindersConfig(remCfg);
      if (autoCfg) setAutoSyncConfig(autoCfg);
      if (gStat.redirect_uri) setGoogleRedirectUri(gStat.redirect_uri);

      if (perms.apple_reminders === "authorized") {
        setReminderLists(await listAppleReminderLists().catch(() => []));
      }

      const mapEntries: Record<string, ExternalCalendarMapping[]> = {};
      for (const c of conns) {
        if (c.provider === "apple_calendar" || c.provider === "google_calendar") {
          mapEntries[c.id] = await listExternalCalendarMappings(c.id).catch(() => []);
        }
      }
      setMappingsByConn(mapEntries);
    } catch (error) {
      emitToast(`Failed to load productivity settings: ${String(error)}`, "error");
    }
  }, []);

  useEffect(() => {
    void loadAll();
    const unsubProd = subscribeProductivityUpdated(["tasks", "calendar", "all"], () => {
      void loadAll();
    });

    let unlistenGoogleOAuth: (() => void) | undefined;
    void listen<GoogleOAuthFlowEvent>("aera:google-oauth-result", (event) => {
      const payload = event.payload;
      setGoogleSigningIn(false);
      setGoogleSession(null);
      setShowManualCodeFallback(false);
      setGoogleAuthCode("");

      if (payload.ok) {
        void loadAll();
        emitProductivityUpdated(["calendar", "insights"]);
        const label = payload.account_email ?? "Google Calendar";
        emitToast(
          `Connected ${label}! Primary calendar enabled (${payload.imported} imported, ${payload.updated} updated).`,
          "success",
        );
      } else if (payload.cancelled) {
        emitToast("Google sign-in cancelled.", "info");
      } else if (payload.error) {
        emitToast(payload.error, "error");
      }
    }).then((unlisten) => {
      unlistenGoogleOAuth = unlisten;
    });

    return () => {
      unsubProd();
      if (unlistenGoogleOAuth) unlistenGoogleOAuth();
    };
  }, [loadAll]);

  async function handleStartGoogleSignIn(skipConfiguredCheck = false) {
    if (googleSigningIn) return;
    if (!skipConfiguredCheck && !googleStatus?.configured) {
      setShowAdvancedGoogleOAuth(true);
      setHighlightGoogleSetup(true);
      window.setTimeout(() => {
        googleClientIdInputRef.current?.focus();
      }, 60);
      window.setTimeout(() => {
        setHighlightGoogleSetup(false);
      }, 1800);
      return;
    }
    setGoogleSigningIn(true);
    setShowManualCodeFallback(false);
    setGoogleAuthCode("");
    try {
      const session = await startGoogleLoopbackOAuth();
      setGoogleSession(session);
      await openUrl(session.auth_url);
      emitToast("Google sign-in opened in your browser. Click Allow to connect automatically.", "info");
    } catch (error) {
      setGoogleSigningIn(false);
      setGoogleSession(null);
      emitToast(String(error), "error");
    }
  }

  async function handleSaveGoogleConfig(autoSignIn: boolean) {
    if (savingAndSigningIn) return;
    setSavingAndSigningIn(true);
    try {
      const updatedStatus = await saveGoogleOAuthClientConfig({
        clientId: googleClientId,
        clientSecret: googleClientSecret || undefined,
        redirectUri: googleRedirectUri || undefined,
      });
      setGoogleStatus(updatedStatus);
      setGoogleClientSecret("");
      setShowAdvancedGoogleOAuth(false);
      setHighlightGoogleSetup(false);
      await loadAll();
      if (autoSignIn) {
        await handleStartGoogleSignIn(true);
      } else {
        emitToast(
          "Google OAuth credentials saved. You can now click Sign in with Google!",
          "success",
        );
      }
    } catch (err) {
      emitToast(String(err), "error");
    } finally {
      setSavingAndSigningIn(false);
    }
  }

  async function handleCancelGoogleSignIn() {
    setGoogleSigningIn(false);
    setGoogleSession(null);
    setShowManualCodeFallback(false);
    setGoogleAuthCode("");
    await cancelGoogleCalendarOAuth().catch(() => false);
  }

  async function handleUpdateAutoSync(patch: Partial<AutoSyncConfig>) {
    const next = { ...autoSyncConfig, ...patch };
    setAutoSyncConfig(next);
    try {
      const saved = await saveAutoSyncConfig(next);
      setAutoSyncConfig(saved);
      emitToast("Automatic sync settings saved.", "success");
    } catch (error) {
      emitToast(`Failed to save auto-sync settings: ${String(error)}`, "error");
    }
  }

  async function handleSyncAllNow() {
    if (syncingAll) return;
    setSyncingAll(true);
    try {
      const summary = await syncAllConnectedProviders("manual", true);
      await loadAll();
      if (!summary.ran && summary.skipped_reason === "no_active_connections") {
        emitToast("No connected calendars or reminders to sync yet.", "info");
      } else if (!summary.ran && summary.skipped_reason === "already_syncing") {
        emitToast("A sync is already in progress.", "info");
      } else {
        emitProductivityUpdated(["tasks", "calendar", "insights"]);
        emitToast(
          `Synced ${summary.connections_synced} source(s): ${summary.imported} imported, ${summary.updated} updated, ${summary.exported} exported.`,
          summary.errors.length > 0 ? "error" : "success",
        );
      }
    } catch (error) {
      emitToast(String(error), "error");
    } finally {
      setSyncingAll(false);
    }
  }

  async function handleManualSync(connId: string, exportTasks = false) {
    setSyncingConnId(connId);
    try {
      const rep = await triggerExternalSync(connId, exportTasks);
      await loadAll();
      emitProductivityUpdated(["tasks", "calendar", "insights"]);
      emitToast(
        `Sync finished: ${rep.imported} imported, ${rep.updated} updated, ${rep.exported} exported, ${rep.conflicts} conflicts.`,
        rep.errors.length > 0 ? "error" : "success",
      );
    } catch (error) {
      emitToast(String(error), "error");
    } finally {
      setSyncingConnId(null);
    }
  }

  const reminderListSelectOptions = [
    { value: "", label: "Default Apple Reminders List" },
    ...reminderLists.map((l) => ({ value: l.id, label: l.title })),
  ];

  return (
    <div className="flex flex-col gap-4">
      {/* Automatic Background Sync */}
      <div className="flex flex-col gap-3.5 rounded-2xl border border-[#2b3c5e] bg-[#0d1628] p-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h4 className="m-0 flex items-center gap-2 text-[14px] font-semibold text-[#e8edf8]">
              Automatic Real-Time Sync
              {autoSyncConfig.enabled && (
                <span className="inline-flex items-center gap-1.5 rounded-full border border-success/30 bg-success/10 px-2 py-0.5 text-[10px] font-semibold text-success">
                  <span className="h-1.5 w-1.5 rounded-full bg-success" />
                  Active
                </span>
              )}
            </h4>
            <p className="m-0 mt-1 text-[11.5px] text-[#8998b2]">
              Automatically keeps Apple Calendar, Apple Reminders, and Google Calendar in sync at
              startup, periodically, on window focus, and in real time when macOS EventKit changes.
            </p>
          </div>
          <button
            type="button"
            disabled={syncingAll}
            onClick={() => void handleSyncAllNow()}
            className={primaryBtnClasses}
          >
            <RefreshCw size={13} className={syncingAll ? "animate-spin" : ""} />
            {syncingAll ? "Syncing..." : "Sync All Now"}
          </button>
        </div>

        <div className="grid grid-cols-2 gap-3 max-[720px]:grid-cols-1">
          <label className="flex cursor-pointer items-center justify-between gap-3 rounded-xl border border-[#25344f] bg-[#0c1424] px-3.5 py-2.5 text-[12px] text-[#c7d4eb]">
            <div>
              <strong className="block font-medium text-[#e8edf8]">Background Auto-Sync</strong>
              <span className="text-[11px] text-[#8998b2]">
                Periodically pull &amp; push connected calendars and reminders
              </span>
            </div>
            <input
              type="checkbox"
              checked={autoSyncConfig.enabled}
              onChange={(e) => void handleUpdateAutoSync({ enabled: e.target.checked })}
            />
          </label>

          <label className="flex cursor-pointer items-center justify-between gap-3 rounded-xl border border-[#25344f] bg-[#0c1424] px-3.5 py-2.5 text-[12px] text-[#c7d4eb]">
            <div>
              <strong className="block font-medium text-[#e8edf8]">Sync on Window Focus</strong>
              <span className="text-[11px] text-[#8998b2]">
                Refresh automatically when returning to AERA
              </span>
            </div>
            <input
              type="checkbox"
              disabled={!autoSyncConfig.enabled}
              checked={autoSyncConfig.sync_on_focus}
              onChange={(e) => void handleUpdateAutoSync({ sync_on_focus: e.target.checked })}
            />
          </label>
        </div>

        {autoSyncConfig.enabled && (
          <div className="max-w-[300px]">
            <label htmlFor="auto-sync-interval" className={labelClasses}>
              Background Sync Interval
            </label>
            <SolidSelect
              id="auto-sync-interval"
              value={String(autoSyncConfig.interval_seconds)}
              options={AUTO_SYNC_INTERVAL_OPTIONS}
              onChange={(val) => void handleUpdateAutoSync({ interval_seconds: Number(val) })}
            />
          </div>
        )}
      </div>

      {/* macOS Permissions & Notifications */}
      <div className="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-[#2b3c5e] bg-[#0d1628] p-4">
        <div className="flex flex-wrap items-center gap-4 text-[12px] text-[#a1aec4]">
          <span>
            Apple Calendar:{" "}
            <strong className="text-[#e8edf8]">{permissions?.apple_calendar ?? "checking..."}</strong>
          </span>
          <span>
            Apple Reminders:{" "}
            <strong className="text-[#e8edf8]">{permissions?.apple_reminders ?? "checking..."}</strong>
          </span>
          <span>
            Notifications:{" "}
            <strong className="text-[#e8edf8]">{permissions?.notifications ?? "checking..."}</strong>
          </span>
        </div>
        <button
          type="button"
          onClick={() =>
            void requestNotificationPermission()
              .then((ok) => {
                emitToast(
                  ok
                    ? "macOS notification permission granted."
                    : "Notification permission not granted.",
                  ok ? "success" : "info",
                );
                void loadAll();
              })
              .catch((e) => emitToast(String(e), "error"))
          }
          className={secondaryBtnClasses}
        >
          <Bell size={13} />
          Enable Notifications
        </button>
      </div>

      {/* Working Hours */}
      <div className="flex flex-col gap-3.5 rounded-2xl border border-[#2b3c5e] bg-[#0d1628] p-4">
        <div>
          <h4 className="m-0 text-[14px] font-semibold text-[#e8edf8]">
            Working Hours &amp; AI Planner
          </h4>
          <p className="m-0 mt-1 text-[11.5px] text-[#8998b2]">
            Used by AERA AI Planner to propose conflict-free focus blocks.
          </p>
        </div>
        <div className="grid grid-cols-3 gap-3 max-[700px]:grid-cols-1">
          <div>
            <label htmlFor="wh-start" className={labelClasses}>
              Start Hour
            </label>
            <input
              id="wh-start"
              type="number"
              min={0}
              max={23}
              value={workingHours.start_hour}
              onChange={(e) =>
                setWorkingHours((w) => ({ ...w, start_hour: Number(e.target.value) }))
              }
              className={inputClasses}
            />
          </div>
          <div>
            <label htmlFor="wh-end" className={labelClasses}>
              End Hour
            </label>
            <input
              id="wh-end"
              type="number"
              min={1}
              max={24}
              value={workingHours.end_hour}
              onChange={(e) =>
                setWorkingHours((w) => ({ ...w, end_hour: Number(e.target.value) }))
              }
              className={inputClasses}
            />
          </div>
          <div>
            <label htmlFor="wh-buffer" className={labelClasses}>
              Buffer (minutes)
            </label>
            <input
              id="wh-buffer"
              type="number"
              min={0}
              max={60}
              value={workingHours.buffer_minutes}
              onChange={(e) =>
                setWorkingHours((w) => ({ ...w, buffer_minutes: Number(e.target.value) }))
              }
              className={inputClasses}
            />
          </div>
        </div>
        <div className="flex justify-end">
          <button
            type="button"
            onClick={() =>
              void saveWorkingHoursConfig(workingHours)
                .then(() => emitToast("Working hours saved.", "success"))
                .catch((e) => emitToast(String(e), "error"))
            }
            className={secondaryBtnClasses}
          >
            Save Working Hours
          </button>
        </div>
      </div>

      {/* Apple Calendar */}
      <div className="flex flex-col gap-3.5 rounded-2xl border border-[#2b3c5e] bg-[#0d1628] p-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h4 className="m-0 text-[14px] font-semibold text-[#e8edf8]">
              Apple Calendar (EventKit)
            </h4>
            <p className="m-0 mt-1 text-[11.5px] text-[#8998b2]">
              Set any calendar to Export Only or Two-Way to auto-upload new AERA events &amp;
              sessions.
            </p>
          </div>
          <button
            type="button"
            onClick={() =>
              void connectAppleCalendar()
                .then(async () => {
                  await loadAll();
                  emitToast("Apple Calendar checked & connected.", "success");
                })
                .catch((e) => emitToast(String(e), "error"))
            }
            className={primaryBtnClasses}
          >
            <Link2 size={13} />
            Connect
          </button>
        </div>

        {connections
          .filter((c) => c.provider === "apple_calendar")
          .map((conn) => (
            <div key={conn.id} className="flex flex-col gap-2.5 border-t border-border pt-3">
              <div className="flex flex-wrap items-center justify-between gap-2 text-[12px]">
                <span className="text-[#a1aec4]">
                  Status: <strong className="text-[#e8edf8]">{conn.status}</strong>
                  {conn.last_synced_at && (
                    <span className="ml-2 text-[#7f8da7]">
                      Last sync: {new Date(conn.last_synced_at).toLocaleTimeString()}
                    </span>
                  )}
                </span>
                <div className="flex gap-2">
                  <button
                    type="button"
                    disabled={syncingConnId === conn.id}
                    onClick={() => void handleManualSync(conn.id)}
                    className={secondaryBtnClasses}
                  >
                    <RefreshCw
                      size={12}
                      className={syncingConnId === conn.id ? "animate-spin" : ""}
                    />
                    Sync Now
                  </button>
                  <button
                    type="button"
                    onClick={() =>
                      void disconnectExternalConnection(conn.id).then(() => {
                        void loadAll();
                        emitToast("Disconnected safely (external events untouched).", "info");
                      })
                    }
                    className={dangerIconBtnClasses}
                    title="Disconnect"
                  >
                    <Unlink size={13} />
                  </button>
                </div>
              </div>
              {conn.last_error && (
                <div className="rounded-lg border border-[rgba(255,100,120,0.2)] bg-[rgba(255,100,120,0.08)] px-3 py-2 text-[11px] text-[#ff9ba8]">
                  {conn.last_error}
                </div>
              )}
              {(mappingsByConn[conn.id] ?? []).map((m) => (
                <div
                  key={m.id}
                  className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-[#25344f] bg-[#0c1424] px-3.5 py-2.5 text-[12px]"
                >
                  <label className="flex cursor-pointer items-center gap-2.5">
                    <input
                      type="checkbox"
                      checked={m.enabled}
                      onChange={(e) =>
                        void configureExternalCalendarMapping({
                          mappingId: m.id,
                          enabled: e.target.checked,
                          syncDirection: m.sync_direction,
                        }).then(() => loadAll())
                      }
                    />
                    <span className="font-medium text-[#e8edf8]">{m.external_calendar_name}</span>
                  </label>
                  <div className="w-[220px] max-w-full">
                    <SolidSelect
                      id={`apple-cal-dir-${m.id}`}
                      value={m.sync_direction}
                      options={CALENDAR_DIRECTION_OPTIONS}
                      onChange={(val) =>
                        void configureExternalCalendarMapping({
                          mappingId: m.id,
                          enabled: m.enabled,
                          syncDirection: val as SyncDirection,
                        }).then(() => loadAll())
                      }
                    />
                  </div>
                </div>
              ))}
            </div>
          ))}
      </div>

      {/* Apple Reminders (Two-Way Task Sync) */}
      <div className="flex flex-col gap-3.5 rounded-2xl border border-[#2b3c5e] bg-[#0d1628] p-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h4 className="m-0 text-[14px] font-semibold text-[#e8edf8]">
              Apple Reminders (Two-Way Task Sync)
            </h4>
            <p className="m-0 mt-1 text-[11.5px] text-[#8998b2]">
              Auto-upload new, edited, and completed AERA tasks to your chosen Apple Reminders list
              and sync changes back.
            </p>
          </div>
          <button
            type="button"
            onClick={() =>
              void connectAppleReminders()
                .then(async () => {
                  await loadAll();
                  emitToast("Apple Reminders connected.", "success");
                })
                .catch((e) => emitToast(String(e), "error"))
            }
            className={primaryBtnClasses}
          >
            <Link2 size={13} />
            Connect
          </button>
        </div>

        <div className="grid grid-cols-2 gap-3.5 max-[700px]:grid-cols-1">
          <div>
            <label className={labelClasses}>Sync Mode</label>
            <SolidSelect
              id="apple-rem-sync-dir"
              value={remindersConfig.sync_direction}
              options={REMINDER_DIRECTION_OPTIONS}
              onChange={(val) => {
                const updated = {
                  ...remindersConfig,
                  sync_direction: val as SyncDirection,
                };
                setRemindersConfig(updated);
                void saveAppleRemindersSyncConfig(updated)
                  .then(() => emitToast("Apple Reminders sync mode updated.", "success"))
                  .catch((err) => emitToast(String(err), "error"));
              }}
            />
          </div>

          <div>
            <label className={labelClasses}>Target Apple Reminders List</label>
            <SolidSelect
              id="apple-rem-target-list"
              value={remindersConfig.target_list_id ?? ""}
              options={reminderListSelectOptions}
              onChange={(val) => {
                const chosen = reminderLists.find((l) => l.id === val);
                const updated: AppleRemindersSyncConfig = {
                  ...remindersConfig,
                  target_list_id: chosen ? chosen.id : null,
                  target_list_name: chosen ? chosen.title : null,
                };
                setRemindersConfig(updated);
                void saveAppleRemindersSyncConfig(updated)
                  .then(() => emitToast("Target Reminders list saved.", "success"))
                  .catch((err) => emitToast(String(err), "error"));
              }}
            />
          </div>
        </div>

        <label className="flex cursor-pointer items-center gap-2.5 rounded-xl border border-[#25344f] bg-[#0c1424] px-3.5 py-2.5 text-[12px] text-[#c7d4eb]">
          <input
            type="checkbox"
            checked={remindersConfig.auto_upload}
            onChange={(e) => {
              const updated = { ...remindersConfig, auto_upload: e.target.checked };
              setRemindersConfig(updated);
              void saveAppleRemindersSyncConfig(updated);
            }}
          />
          <span>Automatically upload new, edited, and completed AERA tasks to Apple Reminders</span>
        </label>

        {connections
          .filter((c) => c.provider === "apple_reminders")
          .map((conn) => (
            <div
              key={conn.id}
              className="flex flex-wrap items-center justify-between gap-2 border-t border-border pt-3 text-[12px]"
            >
              <span className="text-[#a1aec4]">
                Status: <strong className="text-[#e8edf8]">{conn.status}</strong>
                {conn.last_synced_at && (
                  <span className="ml-2 text-[#7f8da7]">
                    Last sync: {new Date(conn.last_synced_at).toLocaleTimeString()}
                  </span>
                )}
              </span>
              <div className="flex gap-2">
                <button
                  type="button"
                  disabled={syncingConnId === conn.id}
                  onClick={() => void handleManualSync(conn.id, false)}
                  className={secondaryBtnClasses}
                >
                  <RefreshCw
                    size={12}
                    className={syncingConnId === conn.id ? "animate-spin" : ""}
                  />
                  Sync Now
                </button>
                <button
                  type="button"
                  onClick={() => void disconnectExternalConnection(conn.id).then(() => loadAll())}
                  className={dangerIconBtnClasses}
                  title="Disconnect"
                >
                  <Unlink size={13} />
                </button>
              </div>
            </div>
          ))}
      </div>

      {/* Google Calendar */}
      {(() => {
        const googleConnections = connections.filter((c) => c.provider === "google_calendar");
        const hasConnectedGoogle = googleConnections.some((c) => c.status === "connected");

        return (
          <div className="flex flex-col gap-3.5 rounded-2xl border border-[#2b3c5e] bg-[#0d1628] p-4">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div>
                <h4 className="m-0 flex items-center gap-2 text-[14px] font-semibold text-[#e8edf8]">
                  Google Calendar
                  {googleStatus?.configured && (
                    <span className="rounded-full border border-white/[0.1] bg-white/[0.04] px-2 py-0.5 text-[10px] font-medium text-[#a1aec4]">
                      {googleStatus.source === "built_in"
                        ? "Built-in OAuth Ready"
                        : "Custom OAuth Configured"}
                    </span>
                  )}
                </h4>
                <p className="m-0 mt-1 text-[11.5px] text-[#8998b2]">
                  Sign in with your Google account to sync calendars two-way. Primary calendar
                  auto-enables on first login and tokens stay encrypted locally.
                </p>
              </div>

              <button
                type="button"
                disabled={googleSigningIn}
                onClick={() => void handleStartGoogleSignIn()}
                className="inline-flex cursor-pointer items-center justify-center gap-2 rounded-[10px] border border-white/20 bg-white px-4 py-2 text-[12px] font-semibold text-[#111827] shadow-sm transition-all duration-150 hover:enabled:-translate-y-[1px] hover:enabled:bg-[#f3f6fb] disabled:cursor-not-allowed disabled:opacity-60"
              >
                {googleSigningIn ? (
                  <Loader2 size={14} className="animate-spin text-[#4285F4]" />
                ) : hasConnectedGoogle ? (
                  <Plus size={14} className="text-[#4285F4]" />
                ) : (
                  <svg width="14" height="14" viewBox="0 0 24 24" aria-hidden="true">
                    <path
                      fill="#4285F4"
                      d="M23.49 12.27c0-.79-.07-1.54-.2-2.27H12v4.51h6.47a5.54 5.54 0 0 1-2.4 3.63v3h3.88c2.27-2.09 3.54-5.17 3.54-8.87Z"
                    />
                    <path
                      fill="#34A853"
                      d="M12 24c3.24 0 5.95-1.07 7.94-2.91l-3.88-3c-1.07.72-2.45 1.15-4.06 1.15-3.12 0-5.77-2.11-6.72-4.96H1.28v3.09A12 12 0 0 0 12 24Z"
                    />
                    <path
                      fill="#FBBC05"
                      d="M5.28 14.28A7.2 7.2 0 0 1 4.9 12c0-.79.14-1.56.38-2.28V6.63H1.28A12 12 0 0 0 0 12c0 1.94.46 3.77 1.28 5.37l4-3.09Z"
                    />
                    <path
                      fill="#EA4335"
                      d="M12 4.77c1.76 0 3.34.61 4.59 1.8l3.44-3.44C17.95 1.19 15.24 0 12 0A12 12 0 0 0 1.28 6.63l4 3.09C6.23 6.88 8.88 4.77 12 4.77Z"
                    />
                  </svg>
                )}
                {googleSigningIn
                  ? "Waiting for Google..."
                  : hasConnectedGoogle
                    ? "Add another Google account"
                    : "Sign in with Google"}
              </button>
            </div>

            {/* Active Browser Sign-In Waiting Banner + Cancel + Manual Code Fallback */}
            {googleSigningIn && googleSession && (
              <div className="flex flex-col gap-3 rounded-xl border border-[rgba(var(--aera-accent-rgb),0.32)] bg-[rgba(var(--aera-accent-rgb),0.08)] p-3.5">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-center gap-2.5 text-[12px] text-[#e8edf8]">
                    <Loader2 size={15} className="animate-spin text-accent" />
                    <span>
                      Waiting for Google sign-in in your browser... AERA will connect automatically
                      once you click <strong>Allow</strong>.
                    </span>
                  </div>
                  <div className="flex items-center gap-2">
                    <button
                      type="button"
                      onClick={() => void openUrl(googleSession.auth_url).catch(() => {})}
                      className={secondaryBtnClasses}
                    >
                      <Link2 size={12} />
                      Reopen browser
                    </button>
                    <button
                      type="button"
                      onClick={() => void handleCancelGoogleSignIn()}
                      className={dangerIconBtnClasses}
                    >
                      <X size={13} />
                      Cancel
                    </button>
                  </div>
                </div>

                <div>
                  <button
                    type="button"
                    onClick={() => setShowManualCodeFallback((v) => !v)}
                    className="cursor-pointer border-0 bg-transparent p-0 text-[11px] font-medium text-[#9fb8e8] underline underline-offset-2 hover:text-white"
                  >
                    {showManualCodeFallback
                      ? "Hide manual code fallback"
                      : "Having trouble with localhost redirect? Paste authorization code manually"}
                  </button>

                  {showManualCodeFallback && (
                    <form
                      onSubmit={(e) => {
                        e.preventDefault();
                        if (!googleAuthCode.trim() || completingManualAuth) return;
                        setCompletingManualAuth(true);
                        void completeGoogleCalendarOAuth({
                          code: googleAuthCode.trim(),
                          codeVerifier: googleSession.code_verifier,
                          redirectUri: googleSession.redirect_uri,
                        })
                          .then(async (conn) => {
                            setGoogleSigningIn(false);
                            setGoogleSession(null);
                            setShowManualCodeFallback(false);
                            setGoogleAuthCode("");
                            await loadAll();
                            emitProductivityUpdated(["calendar", "insights"]);
                            emitToast(
                              `Connected ${conn.account_email ?? conn.account_label}!`,
                              "success",
                            );
                          })
                          .catch((err) => emitToast(String(err), "error"))
                          .finally(() => setCompletingManualAuth(false));
                      }}
                      className="mt-2.5 flex items-center gap-2.5"
                    >
                      <input
                        type="text"
                        value={googleAuthCode}
                        onChange={(e) => setGoogleAuthCode(e.target.value)}
                        placeholder="Paste authorization code from redirect URL..."
                        className={inputClasses}
                      />
                      <button
                        type="submit"
                        disabled={completingManualAuth || !googleAuthCode.trim()}
                        className={primaryBtnClasses}
                      >
                        {completingManualAuth ? "Connecting..." : "Complete Auth"}
                      </button>
                    </form>
                  )}
                </div>
              </div>
            )}

            {/* Connected Google Accounts (Multi-Account) */}
            {googleConnections.map((conn) => (
              <div
                key={conn.id}
                className="flex flex-col gap-2.5 border-t border-border pt-3 text-[12px]"
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex flex-wrap items-center gap-2 text-[#a1aec4]">
                    <strong className="text-[#e8edf8]">
                      {conn.account_email ?? conn.account_label}
                    </strong>
                    <span>·</span>
                    <span>
                      Status: <strong className="text-[#e8edf8]">{conn.status}</strong>
                    </span>
                    {conn.last_synced_at && (
                      <span className="text-[#7f8da7]">
                        · Last sync: {new Date(conn.last_synced_at).toLocaleTimeString()}
                      </span>
                    )}
                  </div>
                  <div className="flex gap-2">
                    <button
                      type="button"
                      disabled={syncingConnId === conn.id}
                      onClick={() => void handleManualSync(conn.id)}
                      className={secondaryBtnClasses}
                    >
                      <RefreshCw
                        size={12}
                        className={syncingConnId === conn.id ? "animate-spin" : ""}
                      />
                      Sync Now
                    </button>
                    <button
                      type="button"
                      onClick={() =>
                        void disconnectExternalConnection(conn.id).then(() => loadAll())
                      }
                      className={dangerIconBtnClasses}
                      title="Disconnect"
                    >
                      <Unlink size={13} />
                    </button>
                  </div>
                </div>
                {(mappingsByConn[conn.id] ?? []).map((m) => (
                  <div
                    key={m.id}
                    className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-[#25344f] bg-[#0c1424] px-3.5 py-2.5"
                  >
                    <label className="flex cursor-pointer items-center gap-2.5">
                      <input
                        type="checkbox"
                        checked={m.enabled}
                        onChange={(e) =>
                          void configureExternalCalendarMapping({
                            mappingId: m.id,
                            enabled: e.target.checked,
                            syncDirection: m.sync_direction,
                          }).then(() => loadAll())
                        }
                      />
                      <span className="font-medium text-[#e8edf8]">
                        {m.external_calendar_name}
                      </span>
                    </label>
                    <div className="w-[220px] max-w-full">
                      <SolidSelect
                        id={`google-cal-dir-${m.id}`}
                        value={m.sync_direction}
                        options={CALENDAR_DIRECTION_OPTIONS}
                        onChange={(val) =>
                          void configureExternalCalendarMapping({
                            mappingId: m.id,
                            enabled: m.enabled,
                            syncDirection: val as SyncDirection,
                          }).then(() => loadAll())
                        }
                      />
                    </div>
                  </div>
                ))}
              </div>
            ))}

            {/* Collapsible Advanced: Custom Google OAuth Credentials */}
            <div className="border-t border-white/[0.07] pt-3">
              <button
                type="button"
                onClick={() => setShowAdvancedGoogleOAuth((v) => !v)}
                className="flex cursor-pointer items-center gap-1.5 border-0 bg-transparent p-0 text-[11.5px] font-semibold text-[#9aa9c4] hover:text-[#e8edf8]"
              >
                {showAdvancedGoogleOAuth ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
                Advanced: Custom Google OAuth Credentials
              </button>

              {showAdvancedGoogleOAuth && (
                <div
                  className={`mt-3 flex flex-col gap-3 rounded-xl border bg-[#0a1220] p-3.5 transition-colors duration-300 ${
                    highlightGoogleSetup
                      ? "border-[rgba(var(--aera-accent-rgb),0.75)] shadow-[0_0_0_2px_rgba(var(--aera-accent-rgb),0.18)]"
                      : "border-[#25344f]"
                  }`}
                >
                  {!googleStatus?.configured && (
                    <div className="rounded-lg border border-white/[0.08] bg-white/[0.02] p-3 text-[11.5px] leading-relaxed text-[#a1aec4]">
                      <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
                        <strong className="text-[#e8edf8]">
                          One-time setup (Google Cloud Console — Free):
                        </strong>
                        <button
                          type="button"
                          onClick={() =>
                            void openUrl(
                              "https://console.cloud.google.com/apis/credentials",
                            ).catch(() => {})
                          }
                          className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-white/[0.12] bg-white/[0.05] px-2.5 py-1 text-[11px] font-semibold text-[#cfe0ff] transition-colors hover:bg-white/[0.1]"
                        >
                          <ExternalLink size={11} />
                          Open Google Cloud Console
                        </button>
                      </div>
                      <ol className="m-0 list-decimal space-y-1 pl-4">
                        <li>
                          Create/select a project and enable <strong>Google Calendar API</strong>.
                        </li>
                        <li>
                          In <strong>OAuth consent screen</strong> → External (Testing) → add your
                          Gmail under <strong>Test users</strong>.
                        </li>
                        <li>
                          In <strong>Credentials → Create Credentials → OAuth client ID</strong> →
                          choose <strong>Desktop app</strong>, then paste below (or set{" "}
                          <code className="rounded bg-white/10 px-1">AERA_GOOGLE_CLIENT_ID</code> in{" "}
                          <code className="rounded bg-white/10 px-1">.env</code>).
                        </li>
                      </ol>
                    </div>
                  )}

                  <form
                    onSubmit={(e) => {
                      e.preventDefault();
                      void handleSaveGoogleConfig(!googleStatus?.configured);
                    }}
                    className="flex flex-col gap-3"
                  >
                    <div className="grid grid-cols-3 gap-3 max-[780px]:grid-cols-1">
                      <div>
                        <label htmlFor="g-client-id" className={labelClasses}>
                          Google OAuth Client ID
                        </label>
                        <input
                          ref={googleClientIdInputRef}
                          id="g-client-id"
                          type="text"
                          value={googleClientId}
                          onChange={(e) => setGoogleClientId(e.target.value)}
                          placeholder="xxx.apps.googleusercontent.com"
                          className={inputClasses}
                          autoComplete="off"
                        />
                      </div>
                      <div>
                        <label htmlFor="g-client-secret" className={labelClasses}>
                          Client Secret{" "}
                          <span className="font-normal text-[#7f8da7]">Recommended for Desktop</span>
                        </label>
                        <input
                          id="g-client-secret"
                          type="password"
                          value={googleClientSecret}
                          onChange={(e) => setGoogleClientSecret(e.target.value)}
                          placeholder="GOCSPX-..."
                          className={inputClasses}
                          autoComplete="off"
                        />
                      </div>
                      <div>
                        <label htmlFor="g-redirect" className={labelClasses}>
                          Loopback Redirect{" "}
                          <span className="font-normal text-[#7f8da7]">Auto dynamic port</span>
                        </label>
                        <input
                          id="g-redirect"
                          type="text"
                          value={googleRedirectUri}
                          onChange={(e) => setGoogleRedirectUri(e.target.value)}
                          placeholder="http://127.0.0.1:43821/oauth/google/callback"
                          className={inputClasses}
                          autoComplete="off"
                        />
                      </div>
                    </div>
                    <div className="flex flex-wrap items-center justify-end gap-2">
                      {googleStatus?.source === "custom" && (
                        <button
                          type="button"
                          onClick={() =>
                            void clearGoogleOAuthClientConfig()
                              .then(() => {
                                setGoogleClientId("");
                                setGoogleClientSecret("");
                                void loadAll();
                                emitToast(
                                  googleStatus.has_built_in
                                    ? "Reverted to AERA built-in Google OAuth."
                                    : "Custom Google OAuth credentials cleared.",
                                  "info",
                                );
                              })
                              .catch((err) => emitToast(String(err), "error"))
                          }
                          className={dangerIconBtnClasses}
                        >
                          {googleStatus.has_built_in
                            ? "Use Built-in Default"
                            : "Clear Custom Credentials"}
                        </button>
                      )}
                      {!googleStatus?.configured ? (
                        <>
                          <button
                            type="button"
                            disabled={savingAndSigningIn || !googleClientId.trim()}
                            onClick={() => void handleSaveGoogleConfig(false)}
                            className={secondaryBtnClasses}
                          >
                            Save only
                          </button>
                          <button
                            type="submit"
                            disabled={savingAndSigningIn || !googleClientId.trim()}
                            className={primaryBtnClasses}
                          >
                            {savingAndSigningIn ? (
                              <Loader2 size={13} className="animate-spin" />
                            ) : (
                              <Link2 size={13} />
                            )}
                            Save &amp; Sign in with Google
                          </button>
                        </>
                      ) : (
                        <button
                          type="submit"
                          disabled={savingAndSigningIn || !googleClientId.trim()}
                          className={secondaryBtnClasses}
                        >
                          Save OAuth Credentials
                        </button>
                      )}
                    </div>
                  </form>
                </div>
              )}
            </div>
          </div>
        );
      })()}

      {/* Sync Conflicts */}
      {syncConflicts.length > 0 && (
        <div className="flex flex-col gap-3 rounded-2xl border border-[rgba(255,125,141,0.3)] bg-[#0d1628] p-4">
          <div className="flex items-center justify-between gap-2">
            <h4 className="m-0 text-[14px] font-semibold text-danger">
              Sync Conflicts ({syncConflicts.length})
            </h4>
            <button
              type="button"
              onClick={() =>
                void dismissAllSyncConflicts().then((count) => {
                  void loadAll();
                  emitToast(`Dismissed ${count} conflict(s).`, "info");
                })
              }
              className={secondaryBtnClasses}
            >
              Dismiss All
            </button>
          </div>
          {syncConflicts.slice(0, 20).map((c) => {
            let titleLabel = c.local_entity_id;
            try {
              const snap = JSON.parse(c.local_snapshot_json) as { title?: string };
              if (snap.title) titleLabel = snap.title;
            } catch {
              // ignore
            }
            return (
              <div
                key={c.id}
                className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-[#25344f] bg-[#0c1424] p-3 text-[12px]"
              >
                <div>
                  <div className="font-semibold text-[#e8edf8]">{titleLabel}</div>
                  <div className="text-[11px] text-[#8998b2]">{c.conflict_reason}</div>
                </div>
                <div className="flex gap-2">
                  <button
                    type="button"
                    onClick={() =>
                      void resolveSyncConflict(c.id, "keep_local").then(() => {
                        void loadAll();
                        emitToast("Kept AERA version.", "success");
                      })
                    }
                    className={secondaryBtnClasses}
                  >
                    Keep AERA
                  </button>
                  <button
                    type="button"
                    onClick={() =>
                      void resolveSyncConflict(c.id, "keep_external").then(() => {
                        void loadAll();
                        emitProductivityUpdated(["calendar"]);
                        emitToast("Applied external version.", "success");
                      })
                    }
                    className={primaryBtnClasses}
                  >
                    Keep External
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
