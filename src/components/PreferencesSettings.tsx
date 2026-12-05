import { useEffect, useState } from "react";
import { Save, ShieldCheck, SlidersHorizontal } from "lucide-react";

import SolidSelect from "./SolidSelect";
import { emitToast } from "./ToastNotice";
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
          emitToast(`Failed to load preferences: ${String(error)}`, "error");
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

    try {
      const saved = await updateUserPreferences(preferences);
      setPreferences(saved);
      emitToast("Your personalization preferences have been saved.", "success");
    } catch (error) {
      emitToast(`Failed to save preferences: ${String(error)}`, "error");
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
            <SolidSelect
              id="pref-language"
              value={preferences.language}
              options={[
                { value: "auto", label: "Auto (match conversation)" },
                { value: "id", label: "Indonesian" },
                { value: "en", label: "English" },
              ]}
              onChange={(val) =>
                setPreferences((prev) => ({
                  ...prev,
                  language: val as PreferredLanguage,
                }))
              }
            />
          </div>

          <div className="routing-field">
            <label htmlFor="pref-style">Communication style</label>
            <SolidSelect
              id="pref-style"
              value={preferences.communication_style}
              options={[
                { value: "casual", label: "Casual" },
                { value: "balanced", label: "Balanced" },
                { value: "professional", label: "Professional" },
              ]}
              onChange={(val) =>
                setPreferences((prev) => ({
                  ...prev,
                  communication_style: val as CommunicationStyle,
                }))
              }
            />
          </div>

          <div className="routing-field">
            <label htmlFor="pref-detail">Response detail</label>
            <SolidSelect
              id="pref-detail"
              value={preferences.response_detail}
              options={[
                { value: "concise", label: "Concise" },
                { value: "balanced", label: "Balanced" },
                { value: "detailed", label: "Detailed" },
              ]}
              onChange={(val) =>
                setPreferences((prev) => ({
                  ...prev,
                  response_detail: val as ResponseDetail,
                }))
              }
            />
          </div>

          <div className="routing-field">
            <label htmlFor="pref-level">Learning level</label>
            <SolidSelect
              id="pref-level"
              value={preferences.learning_level}
              options={[
                { value: "beginner", label: "Beginner" },
                { value: "intermediate", label: "Intermediate" },
                { value: "advanced", label: "Advanced" },
              ]}
              onChange={(val) =>
                setPreferences((prev) => ({
                  ...prev,
                  learning_level: val as LearningLevel,
                }))
              }
            />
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
    </section>
  );
}
