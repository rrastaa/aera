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
      <div className="py-5 text-[13px] text-text-secondary">
        Loading personalization preferences...
      </div>
    );
  }

  return (
    <section className="mt-10 flex flex-col gap-[18px] border-t border-border pt-7">
      <div className="flex flex-wrap items-center justify-between gap-4 max-[900px]:flex-col max-[900px]:items-start">
        <div className="min-w-0 flex-1">
          <div className="mb-[9px] flex items-center gap-[7px] text-[11px] font-bold tracking-[1.2px] text-[#8baeff]">
            <SlidersHorizontal size={14} />
            PERSONALIZATION
          </div>
          <h2 className="m-0 text-[22px] tracking-[-0.6px]">
            Response Preferences
          </h2>
          <p className="mt-[7px] mb-0 text-[13px] text-[#8998b2]">
            Tailor Aera&apos;s language, tone, depth, and explanation style
            across every conversation.
          </p>
        </div>
      </div>

      <article className="relative rounded-2xl border border-[rgba(155,190,255,0.11)] bg-[rgba(20,31,52,0.62)] p-[19px] backdrop-blur-md transition-[border-color,background-color] duration-150 focus-within:z-20 hover:border-[rgba(120,157,255,0.35)] hover:bg-[rgba(24,37,61,0.95)]">
        <div className="grid grid-cols-2 gap-[14px] max-[860px]:grid-cols-1">
          <div className="min-w-0">
            <label
              htmlFor="pref-language"
              className="mb-2 flex items-center gap-[7px] text-[11px] font-semibold text-[#a1aec4]"
            >
              Preferred language
            </label>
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

          <div className="min-w-0">
            <label
              htmlFor="pref-style"
              className="mb-2 flex items-center gap-[7px] text-[11px] font-semibold text-[#a1aec4]"
            >
              Communication style
            </label>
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

          <div className="min-w-0">
            <label
              htmlFor="pref-detail"
              className="mb-2 flex items-center gap-[7px] text-[11px] font-semibold text-[#a1aec4]"
            >
              Response detail
            </label>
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

          <div className="min-w-0">
            <label
              htmlFor="pref-level"
              className="mb-2 flex items-center gap-[7px] text-[11px] font-semibold text-[#a1aec4]"
            >
              Learning level
            </label>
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

        <label
          className="mt-4 flex cursor-pointer items-center justify-between gap-4 rounded-[10px] border border-white/[0.07] bg-white/[0.03] px-[14px] py-[13px] transition-[border-color,background-color] duration-150 hover:border-[rgba(120,157,255,0.28)] hover:bg-white/[0.045]"
          htmlFor="pref-step-by-step"
        >
          <div className="min-w-0">
            <strong className="block text-[13px] font-medium text-text">
              Step-by-step explanations
            </strong>
            <span className="mt-0.5 block text-[12px] text-text-secondary">
              Break complex topics and instructions into clear sequential steps.
            </span>
          </div>
          <span className="relative inline-flex h-[22px] w-10 shrink-0 items-center">
            <input
              id="pref-step-by-step"
              type="checkbox"
              className="peer absolute inset-0 z-[1] m-0 cursor-pointer opacity-0"
              checked={preferences.step_by_step}
              onChange={(event) =>
                setPreferences((prev) => ({
                  ...prev,
                  step_by_step: event.target.checked,
                }))
              }
            />
            <span
              className="relative h-[22px] w-10 rounded-full border border-white/12 bg-white/[0.14] transition-[background-color,border-color] duration-150 after:absolute after:top-[2px] after:left-[2px] after:h-4 after:w-4 after:rounded-full after:bg-[#e8edf8] after:shadow-[0_1px_4px_rgba(0,0,0,0.35)] after:transition-transform after:duration-150 peer-checked:border-[rgba(130,163,255,0.6)] peer-checked:bg-[#477ff5] peer-checked:after:translate-x-[18px] peer-focus-visible:outline-2 peer-focus-visible:outline-offset-2 peer-focus-visible:outline-accent"
              aria-hidden="true"
            />
          </span>
        </label>
      </article>

      <div className="flex flex-wrap items-center justify-between gap-[14px] pt-1 max-[650px]:flex-col max-[650px]:items-stretch">
        <div className="flex items-center gap-2 text-[11px] text-[#8998b2]">
          <ShieldCheck size={16} className="text-[#7ea5ff]" />
          Preferences are stored locally in SQLite and applied to all modes.
        </div>

        <button
          type="button"
          className="flex cursor-pointer items-center justify-center gap-2 rounded-[10px] border border-[rgba(130,163,255,0.35)] bg-gradient-to-br from-[#477ff5] to-[#5d8df2] px-[17px] py-[11px] text-[12px] font-[650] text-white transition-[transform,filter] duration-150 hover:enabled:-translate-y-[1px] hover:enabled:brightness-110 disabled:cursor-not-allowed disabled:opacity-60"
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
