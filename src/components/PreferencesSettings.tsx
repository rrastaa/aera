import { useEffect, useState } from "react";
import {
  AlertCircle,
  CheckCircle2,
  Save,
  ShieldCheck,
  SlidersHorizontal,
} from "lucide-react";

import {
  defaultUserPreferences,
  getUserPreferences,
  updateUserPreferences,
  type CommunicationStyle,
  type LearningLevel,
  type PreferredLanguage,
  type ResponseDetail,
  type UserPreferences,
} from "../services/preferences";

export default function PreferencesSettings() {
  const [preferences, setPreferences] = useState<UserPreferences>(
    defaultUserPreferences,
  );
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [notice, setNotice] = useState("");
  const [noticeType, setNoticeType] = useState<"success" | "error" | "info">(
    "info",
  );

  function showNotice(
    message: string,
    type: "success" | "error" | "info" = "info",
  ) {
    setNotice(message);
    setNoticeType(type);
  }

  // Muat preferensi tersimpan dari SQLite saat Settings dibuka
  useEffect(() => {
    let cancelled = false;

    async function load() {
      try {
        const saved = await getUserPreferences();
        if (!cancelled) {
          setPreferences(saved);
        }
      } catch (error) {
        if (!cancelled) {
          showNotice(`Failed to load preferences: ${String(error)}`, "error");
        }
      } finally {
        if (!cancelled) {
          setLoading(false);
        }
      }
    }

    void load();
    return () => {
      cancelled = true;
    };
  }, []);

  async function handleSave() {
    if (saving) return;
    setSaving(true);
    showNotice("");

    try {
      const saved = await updateUserPreferences(preferences);
      setPreferences(saved);
      showNotice("Your personalization preferences have been saved.", "success");
    } catch (error) {
      showNotice(`Failed to save preferences: ${String(error)}`, "error");
    } finally {
      setSaving(false);
    }
  }

  if (loading) {
    return (
      <div className="routing-loading">Loading personalization preferences...</div>
    );
  }

  return (
    <section className="routing-settings preferences-settings">
      <div className="routing-header">
        <div>
          <div className="routing-eyebrow">
            <SlidersHorizontal size={14} />
            PERSONALIZATION
          </div>
          <h2>Response Preferences</h2>
          <p>
            Tailor Aera&apos;s language, tone, depth, and explanation style
            across every conversation.
          </p>
        </div>
      </div>

      <article className="routing-mode-card">
        <div className="routing-fields">
          <div className="routing-field">
            <label htmlFor="pref-language">Preferred language</label>
            <select
              id="pref-language"
              value={preferences.language}
              onChange={(event) =>
                setPreferences((prev) => ({
                  ...prev,
                  language: event.target.value as PreferredLanguage,
                }))
              }
            >
              <option value="auto">Auto (match conversation)</option>
              <option value="id">Indonesian</option>
              <option value="en">English</option>
            </select>
          </div>

          <div className="routing-field">
            <label htmlFor="pref-style">Communication style</label>
            <select
              id="pref-style"
              value={preferences.communication_style}
              onChange={(event) =>
                setPreferences((prev) => ({
                  ...prev,
                  communication_style: event.target.value as CommunicationStyle,
                }))
              }
            >
              <option value="casual">Casual</option>
              <option value="balanced">Balanced</option>
              <option value="professional">Professional</option>
            </select>
          </div>

          <div className="routing-field">
            <label htmlFor="pref-detail">Response detail</label>
            <select
              id="pref-detail"
              value={preferences.response_detail}
              onChange={(event) =>
                setPreferences((prev) => ({
                  ...prev,
                  response_detail: event.target.value as ResponseDetail,
                }))
              }
            >
              <option value="concise">Concise</option>
              <option value="balanced">Balanced</option>
              <option value="detailed">Detailed</option>
            </select>
          </div>

          <div className="routing-field">
            <label htmlFor="pref-level">Learning level</label>
            <select
              id="pref-level"
              value={preferences.learning_level}
              onChange={(event) =>
                setPreferences((prev) => ({
                  ...prev,
                  learning_level: event.target.value as LearningLevel,
                }))
              }
            >
              <option value="beginner">Beginner</option>
              <option value="intermediate">Intermediate</option>
              <option value="advanced">Advanced</option>
            </select>
          </div>
        </div>

        <label className="preferences-toggle-row" htmlFor="pref-step-by-step">
          <div>
            <strong>Step-by-step explanations</strong>
            <span>
              Break complex topics and instructions into clear sequential steps.
            </span>
          </div>
          <span className="preferences-switch">
            <input
              id="pref-step-by-step"
              type="checkbox"
              className="preferences-checkbox"
              checked={preferences.step_by_step}
              onChange={(event) =>
                setPreferences((prev) => ({
                  ...prev,
                  step_by_step: event.target.checked,
                }))
              }
            />
            <span className="preferences-switch-track" aria-hidden="true" />
          </span>
        </label>
      </article>

      <div className="routing-footer">
        <div className="routing-save-info">
          <ShieldCheck size={16} />
          Preferences are stored locally in SQLite and applied to all modes.
        </div>

        <button
          type="button"
          className="routing-save"
          onClick={() => void handleSave()}
          disabled={saving}
        >
          <Save size={16} />
          {saving ? "Saving..." : "Save preferences"}
        </button>
      </div>

      {notice && (
        <div className={`routing-notice ${noticeType}`} role="status">
          {noticeType === "success" ? (
            <CheckCircle2 size={17} />
          ) : (
            <AlertCircle size={17} />
          )}
          <span>{notice}</span>
        </div>
      )}
    </section>
  );
}
