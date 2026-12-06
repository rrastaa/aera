import { useCallback, useState, type SetStateAction } from "react";

const STORAGE_PREFIX = "aera:ui:";

export function readStoredPreference<T>(
  key: string,
  fallback: T,
  validate?: (value: unknown) => value is T,
): T {
  if (typeof window === "undefined") return fallback;
  try {
    const raw = window.localStorage.getItem(`${STORAGE_PREFIX}${key}`);
    if (raw === null) return fallback;
    const parsed: unknown = JSON.parse(raw);
    if (validate && !validate(parsed)) {
      return fallback;
    }
    return parsed as T;
  } catch {
    return fallback;
  }
}

export function writeStoredPreference<T>(key: string, value: T): void {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.setItem(`${STORAGE_PREFIX}${key}`, JSON.stringify(value));
  } catch {
    // Ignore storage quota or private-mode errors
  }
}

export function usePersistentState<T>(
  key: string,
  defaultValue: T,
  validate?: (value: unknown) => value is T,
): [T, (next: SetStateAction<T>) => void] {
  const [state, setState] = useState<T>(() =>
    readStoredPreference<T>(key, defaultValue, validate),
  );

  const setPersistentState = useCallback(
    (next: SetStateAction<T>) => {
      setState((prev) => {
        const resolved =
          typeof next === "function" ? (next as (prevState: T) => T)(prev) : next;
        writeStoredPreference(key, resolved);
        return resolved;
      });
    },
    [key],
  );

  return [state, setPersistentState];
}
