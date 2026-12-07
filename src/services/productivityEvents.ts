export type ProductivityDomain = "tasks" | "calendar" | "insights" | "notes" | "all";

const EVENT_NAME = "aera:productivity-updated";

export function emitProductivityUpdated(domains: ProductivityDomain[] | string[] = ["all"]) {
  const normalized = domains.length > 0 ? domains : ["all"];
  window.dispatchEvent(
    new CustomEvent<{ domains: string[] }>(EVENT_NAME, {
      detail: { domains: normalized },
    }),
  );
}

/**
 * Subscribes to real-time productivity updates with built-in coalescing (80ms)
 * to prevent duplicate refreshes and race conditions when multiple tools execute.
 */
export function subscribeProductivityUpdated(
  interestedDomains: ProductivityDomain[],
  onUpdate: () => void,
): () => void {
  let timer: number | null = null;

  const handler = (event: Event) => {
    const custom = event as CustomEvent<{ domains?: string[] }>;
    const changed = custom.detail?.domains ?? ["all"];
    const matches =
      changed.includes("all") ||
      interestedDomains.includes("all") ||
      changed.some((d) => interestedDomains.includes(d as ProductivityDomain));

    if (!matches) return;

    if (timer !== null) {
      window.clearTimeout(timer);
    }
    timer = window.setTimeout(() => {
      timer = null;
      onUpdate();
    }, 80);
  };

  window.addEventListener(EVENT_NAME, handler);
  return () => {
    window.removeEventListener(EVENT_NAME, handler);
    if (timer !== null) {
      window.clearTimeout(timer);
    }
  };
}
