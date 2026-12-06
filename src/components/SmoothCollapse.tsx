import { useLayoutEffect, useRef, useState, type ReactNode } from "react";

interface SmoothCollapseProps {
  open: boolean;
  children: ReactNode;
  className?: string;
  durationMs?: number;
}

/**
 * Zero-re-render-during-motion height + opacity + subtle slide collapse container.
 * Drives DOM styles imperatively and watches inner height changes (e.g. async data
 * loading inside an expanded task card) so open/close never snaps or stutters.
 */
export default function SmoothCollapse({
  open,
  children,
  className = "",
  durationMs = 360,
}: SmoothCollapseProps) {
  const outerRef = useRef<HTMLDivElement | null>(null);
  const innerRef = useRef<HTMLDivElement | null>(null);
  const prevOpenRef = useRef(open);
  const [shouldRender, setShouldRender] = useState(open);

  // Mount children synchronously before commit when opening
  if (open && !shouldRender) {
    setShouldRender(true);
  }

  useLayoutEffect(() => {
    const outer = outerRef.current;
    const inner = innerRef.current;
    if (!outer) return;

    const wasOpen = prevOpenRef.current;

    // Initial mount settle (no animation on first paint)
    if (wasOpen === open) {
      outer.style.transition = "";
      outer.style.height = open ? "auto" : "0px";
      outer.style.overflow = open ? "visible" : "hidden";
      if (inner) {
        inner.style.transition = "";
        inner.style.opacity = open ? "1" : "0";
        inner.style.transform = "translate3d(0, 0, 0)";
      }
      return;
    }

    if (!inner) return;
    prevOpenRef.current = open;

    let finished = false;
    let resizeObserver: ResizeObserver | null = null;
    let fallbackTimer = 0;

    const closeDuration = Math.max(220, Math.round(durationMs * 0.8));

    const finishOpen = () => {
      if (finished) return;
      finished = true;
      resizeObserver?.disconnect();
      window.clearTimeout(fallbackTimer);
      outer.removeEventListener("transitionend", onTransitionEnd);
      outer.style.transition = "";
      outer.style.willChange = "";
      outer.style.height = "auto";
      outer.style.overflow = "visible";
      inner.style.transition = "";
      inner.style.willChange = "";
      inner.style.opacity = "1";
      inner.style.transform = "translate3d(0, 0, 0)";
    };

    const finishClose = () => {
      if (finished) return;
      finished = true;
      window.clearTimeout(fallbackTimer);
      outer.removeEventListener("transitionend", onTransitionEnd);
      outer.style.transition = "";
      outer.style.willChange = "";
      outer.style.height = "0px";
      outer.style.overflow = "hidden";
      inner.style.transition = "";
      inner.style.willChange = "";
      setShouldRender(false);
    };

    const onTransitionEnd = (e: TransitionEvent) => {
      if (e.target !== outer || e.propertyName !== "height") return;
      if (open) {
        finishOpen();
      } else {
        finishClose();
      }
    };

    outer.addEventListener("transitionend", onTransitionEnd);

    if (open) {
      const startHeight = outer.getBoundingClientRect().height;
      const targetHeight = inner.scrollHeight;

      outer.style.transition = "none";
      outer.style.overflow = "hidden";
      outer.style.willChange = "height";
      outer.style.height = `${startHeight}px`;

      inner.style.transition = "none";
      inner.style.willChange = "opacity, transform";
      inner.style.opacity = "0";
      inner.style.transform = "translate3d(0, -8px, 0)";

      // Single synchronous layout flush so the browser latches the start frame
      void outer.offsetHeight;

      outer.style.transition = `height ${durationMs}ms cubic-bezier(0.16, 1, 0.3, 1)`;
      outer.style.height = `${targetHeight}px`;

      inner.style.transition = `opacity ${Math.round(durationMs * 0.72)}ms cubic-bezier(0.16, 1, 0.3, 1), transform ${durationMs}ms cubic-bezier(0.16, 1, 0.3, 1)`;
      inner.style.opacity = "1";
      inner.style.transform = "translate3d(0, 0, 0)";

      // Track async inner height changes (e.g., sessions loading) mid-open
      if (typeof ResizeObserver !== "undefined") {
        resizeObserver = new ResizeObserver(() => {
          if (!finished && innerRef.current && outerRef.current) {
            outerRef.current.style.height = `${innerRef.current.scrollHeight}px`;
          }
        });
        resizeObserver.observe(inner);
      }

      fallbackTimer = window.setTimeout(finishOpen, durationMs + 60);
    } else {
      const currentHeight = outer.getBoundingClientRect().height || inner.scrollHeight;

      outer.style.transition = "none";
      outer.style.overflow = "hidden";
      outer.style.willChange = "height";
      outer.style.height = `${currentHeight}px`;

      inner.style.transition = "none";
      inner.style.willChange = "opacity, transform";
      inner.style.opacity = "1";
      inner.style.transform = "translate3d(0, 0, 0)";

      void outer.offsetHeight;

      outer.style.transition = `height ${closeDuration}ms cubic-bezier(0.22, 1, 0.36, 1)`;
      outer.style.height = "0px";

      inner.style.transition = `opacity ${Math.round(closeDuration * 0.65)}ms ease-out, transform ${closeDuration}ms cubic-bezier(0.22, 1, 0.36, 1)`;
      inner.style.opacity = "0";
      inner.style.transform = "translate3d(0, -5px, 0)";

      fallbackTimer = window.setTimeout(finishClose, closeDuration + 60);
    }

    return () => {
      finished = true;
      resizeObserver?.disconnect();
      window.clearTimeout(fallbackTimer);
      outer.removeEventListener("transitionend", onTransitionEnd);
    };
  }, [open, shouldRender, durationMs]);

  return (
    <div ref={outerRef} aria-hidden={!open}>
      {shouldRender && (
        <div ref={innerRef} className={className}>
          {children}
        </div>
      )}
    </div>
  );
}
