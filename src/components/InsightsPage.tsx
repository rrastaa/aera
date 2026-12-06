import { useEffect, useState } from "react";
import { AlertCircle, CheckCircle2, Clock, RefreshCw, TrendingUp } from "lucide-react";
import { emitToast } from "./ToastNotice";
import { subscribeProductivityUpdated } from "../services/productivityEvents";
import {
  getProductivityInsights,
  type ProductivityInsights,
} from "../services/productivity";

export default function InsightsPage() {
  const [data, setData] = useState<ProductivityInsights | null>(null);
  const [loading, setLoading] = useState(true);

  async function load() {
    setLoading(true);
    try {
      setData(await getProductivityInsights());
    } catch (error) {
      emitToast(`Failed to load insights: ${String(error)}`, "error");
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    void load();
    return subscribeProductivityUpdated(["tasks", "calendar", "insights", "all"], () => {
      void load();
    });
  }, []);

  if (loading) {
    return (
      <div className="rounded-[16px] border border-border bg-surface/70 p-8 text-center text-[13px] text-text-muted">
        Calculating productivity metrics from your stored data...
      </div>
    );
  }

  if (!data) {
    return null;
  }

  const maxWeekly = Math.max(
    1,
    ...data.weekly_trend.map((w) => Math.max(w.created_count, w.completed_count)),
  );

  return (
    <div className="flex max-w-[1050px] flex-col gap-5 [[data-fullscreen=true]_&]:max-w-none">
      <div className="flex items-center justify-between">
        <span className="text-[12px] text-text-muted">
          All metrics are computed strictly from your real SQLite tasks and scheduled sessions.
        </span>
        <button
          type="button"
          onClick={() => void load()}
          className="inline-flex items-center gap-1.5 rounded-lg border border-border bg-surface px-3 py-1.5 text-[12px] text-text-secondary hover:text-text"
        >
          <RefreshCw size={13} />
          Refresh
        </button>
      </div>

      {/* KPI Row */}
      <div className="grid grid-cols-4 gap-3.5 max-[880px]:grid-cols-2">
        <div className="rounded-[15px] border border-border bg-surface/85 p-4">
          <div className="flex items-center gap-2 text-[11.5px] text-text-muted">
            <CheckCircle2 size={14} className="text-success" />
            Completed Tasks
          </div>
          <div className="mt-2 text-[26px] font-bold text-text">{data.completed_tasks}</div>
          <div className="text-[11px] text-text-muted">of {data.total_tasks} total tasks</div>
        </div>

        <div className="rounded-[15px] border border-border bg-surface/85 p-4">
          <div className="flex items-center gap-2 text-[11.5px] text-text-muted">
            <TrendingUp size={14} className="text-accent" />
            Completion Rate
          </div>
          <div className="mt-2 text-[26px] font-bold text-text">{data.completion_rate}%</div>
          <div className="text-[11px] text-text-muted">{data.active_tasks} currently active</div>
        </div>

        <div className="rounded-[15px] border border-border bg-surface/85 p-4">
          <div className="flex items-center gap-2 text-[11.5px] text-text-muted">
            <AlertCircle size={14} className="text-danger" />
            Overdue Tasks
          </div>
          <div className="mt-2 text-[26px] font-bold text-text">{data.overdue_tasks}</div>
          <div className="text-[11px] text-text-muted">past due date</div>
        </div>

        <div className="rounded-[15px] border border-border bg-surface/85 p-4">
          <div className="flex items-center gap-2 text-[11.5px] text-text-muted">
            <Clock size={14} className="text-[#ffd091]" />
            Focus Sessions
          </div>
          <div className="mt-2 text-[26px] font-bold text-text">
            {data.completed_sessions_count}/{data.scheduled_sessions_count}
          </div>
          <div className="text-[11px] text-text-muted">completed sessions</div>
        </div>
      </div>

      {/* Workload Distribution & Estimated vs Actual */}
      <div className="grid grid-cols-2 gap-4 max-[880px]:grid-cols-1">
        <div className="flex flex-col gap-3 rounded-[16px] border border-border bg-surface/80 p-4">
          <h3 className="m-0 text-[14px]">Active Workload by Priority</h3>
          <div className="flex flex-col gap-2">
            {data.by_priority.map((item) => {
              const pct =
                data.active_tasks > 0 ? Math.round((item.count / data.active_tasks) * 100) : 0;
              return (
                <div key={item.label} className="flex flex-col gap-1 text-[12px]">
                  <div className="flex justify-between">
                    <span className="capitalize text-text-secondary">{item.label}</span>
                    <span className="font-semibold text-text">
                      {item.count} ({pct}%)
                    </span>
                  </div>
                  <div className="h-2 overflow-hidden rounded-full bg-bg">
                    <div
                      className="h-full rounded-full bg-accent"
                      style={{ width: `${pct}%` }}
                    />
                  </div>
                </div>
              );
            })}
          </div>
        </div>

        <div className="flex flex-col gap-3 rounded-[16px] border border-border bg-surface/80 p-4">
          <h3 className="m-0 text-[14px]">Estimated vs. Actual Duration</h3>
          {data.estimated_vs_actual.sample_size === 0 ? (
            <p className="m-0 text-[12.5px] text-text-muted">
              No tasks currently have both estimated and actual durations logged. Complete a
              scheduled work session or log actual minutes on a task to see accuracy metrics here.
            </p>
          ) : (
            <div className="flex flex-col gap-2 text-[12.5px]">
              <div className="flex justify-between">
                <span className="text-text-secondary">Measured tasks</span>
                <strong className="text-text">{data.estimated_vs_actual.sample_size}</strong>
              </div>
              <div className="flex justify-between">
                <span className="text-text-secondary">Total estimated</span>
                <strong className="text-text">
                  {data.estimated_vs_actual.total_estimated_minutes} min
                </strong>
              </div>
              <div className="flex justify-between">
                <span className="text-text-secondary">Total actual</span>
                <strong className="text-text">
                  {data.estimated_vs_actual.total_actual_minutes} min
                </strong>
              </div>
              <div className="flex justify-between border-t border-border pt-2">
                <span className="text-text-secondary">Average variance</span>
                <strong className="text-accent">
                  {data.estimated_vs_actual.average_variance_minutes != null
                    ? `${data.estimated_vs_actual.average_variance_minutes > 0 ? "+" : ""}${data.estimated_vs_actual.average_variance_minutes} min`
                    : "—"}
                </strong>
              </div>
            </div>
          )}
        </div>
      </div>

      {/* Weekly Productivity Trend */}
      <div className="flex flex-col gap-3 rounded-[16px] border border-border bg-surface/80 p-4">
        <div className="flex items-center justify-between">
          <h3 className="m-0 text-[14px]">Weekly Trend (Last 6 Weeks)</h3>
          <div className="flex items-center gap-3 text-[11px] text-text-muted">
            <span className="inline-flex items-center gap-1.5">
              <span className="h-2.5 w-2.5 rounded-sm bg-accent/60" /> Created
            </span>
            <span className="inline-flex items-center gap-1.5">
              <span className="h-2.5 w-2.5 rounded-sm bg-success" /> Completed
            </span>
          </div>
        </div>
        <div className="grid grid-cols-6 gap-3 pt-2">
          {data.weekly_trend.map((week) => (
            <div key={week.week_start} className="flex flex-col items-center gap-1.5">
              <div className="flex h-[100px] items-end gap-1.5">
                <div
                  className="w-4 rounded-t bg-accent/60 transition-all"
                  style={{ height: `${Math.max(4, (week.created_count / maxWeekly) * 90)}px` }}
                  title={`Created: ${week.created_count}`}
                />
                <div
                  className="w-4 rounded-t bg-success transition-all"
                  style={{ height: `${Math.max(4, (week.completed_count / maxWeekly) * 90)}px` }}
                  title={`Completed: ${week.completed_count}`}
                />
              </div>
              <span className="text-[10.5px] text-text-muted">{week.week_start.slice(5)}</span>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
