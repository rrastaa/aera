import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { emit, listen } from "@tauri-apps/api/event";
import Sidebar, { type Page } from "./Sidebar";
import {
  applyAppearanceToDocument,
  loadAppearancePreferences,
  type AppearancePreferences,
} from "../services/appearance";

interface SidebarCursorPayload {
  x: number;
  y: number;
}

interface MainWindowBounds {
  x: number;
  y: number;
  width: number;
  height: number;
  is_fullscreen: boolean;
}

const LEFT_RESIZE_EDGE_PX = 7;

// Window terpisah khusus Floating Sidebar yang tersinkronisasi dengan Main Window
export default function SidebarWindow() {
  const [activePage, setActivePage] = useState<Page>("dashboard");
  const [hoveredPage, setHoveredPage] = useState<Page | null>(null);
  const [isFullscreen, setIsFullscreen] = useState(false);
  const isFullscreenRef = useRef(false);
  isFullscreenRef.current = isFullscreen;
  const lastCursorKindRef = useRef<string>("default");

  useEffect(() => {
    // Sinkronkan warna identitas & ukuran teks di sidebar window
    applyAppearanceToDocument(loadAppearancePreferences(), {
      applyNativeZoom: false,
      broadcast: false,
    });

    let unlistenPage: (() => void) | undefined;
    let unlistenCursor: (() => void) | undefined;
    let unlistenFullscreen: (() => void) | undefined;
    let unlistenAppearance: (() => void) | undefined;

    function handleKeyDown(event: KeyboardEvent) {
      if (!(event.metaKey || event.ctrlKey) || event.altKey) return;
      if (
        event.key === "=" ||
        event.key === "+" ||
        event.code === "Equal" ||
        event.code === "NumpadAdd"
      ) {
        event.preventDefault();
        void emit("aera:zoom-action", "in");
      } else if (
        event.key === "-" ||
        event.key === "_" ||
        event.code === "Minus" ||
        event.code === "NumpadSubtract"
      ) {
        event.preventDefault();
        void emit("aera:zoom-action", "out");
      } else if (
        event.key === "0" ||
        event.code === "Digit0" ||
        event.code === "Numpad0"
      ) {
        event.preventDefault();
        void emit("aera:zoom-action", "reset");
      }
    }

    window.addEventListener("keydown", handleKeyDown);

    function updateCursorKind(kind: "default" | "pointer" | "ew-resize") {
      if (lastCursorKindRef.current !== kind) {
        lastCursorKindRef.current = kind;
        void invoke("set_sidebar_cursor_kind", { kind });
      }
    }

    async function setupListeners() {
      try {
        const bounds = await invoke<MainWindowBounds>("get_main_window_bounds");
        setIsFullscreen(bounds.is_fullscreen);
      } catch {
        // Ignore outside Tauri runtime
      }

      unlistenPage = await listen<Page>("aera:active-page", (event) => {
        if (event.payload) {
          setActivePage(event.payload);
        }
      });

      unlistenFullscreen = await listen<boolean>("aera:fullscreen-changed", (event) => {
        setIsFullscreen(Boolean(event.payload));
      });

      unlistenAppearance = await listen<AppearancePreferences>(
        "aera:appearance-changed",
        (event) => {
          if (event.payload) {
            applyAppearanceToDocument(event.payload, {
              applyNativeZoom: false,
              broadcast: false,
            });
          }
        },
      );

      unlistenCursor = await listen<SidebarCursorPayload>(
        "aera:sidebar-cursor",
        (event) => {
          const { x, y } = event.payload;
          if (x < 0 || y < 0) {
            setHoveredPage(null);
            updateCursorKind("default");
            return;
          }

          if (!isFullscreenRef.current && x <= LEFT_RESIZE_EDGE_PX) {
            setHoveredPage(null);
            updateCursorKind("ew-resize");
            return;
          }

          const hit = document
            .elementFromPoint(x, y)
            ?.closest<HTMLElement>("[data-nav-page]");
          const page = (hit?.dataset.navPage as Page | undefined) ?? null;
          setHoveredPage(page);
          updateCursorKind(page !== null ? "pointer" : "default");
        },
      );

      await emit("aera:request-active-page");
    }

    const onStorage = (e: StorageEvent) => {
      if (e.key && e.key.includes("appearance")) {
        applyAppearanceToDocument(loadAppearancePreferences(), {
          applyNativeZoom: false,
          broadcast: false,
        });
      }
    };
    window.addEventListener("storage", onStorage);

    void setupListeners();

    return () => {
      window.removeEventListener("keydown", handleKeyDown);
      window.removeEventListener("storage", onStorage);
      if (unlistenPage) unlistenPage();
      if (unlistenCursor) unlistenCursor();
      if (unlistenFullscreen) unlistenFullscreen();
      if (unlistenAppearance) unlistenAppearance();
      if (lastCursorKindRef.current !== "default") {
        void invoke("set_sidebar_cursor_kind", { kind: "default" });
      }
    };
  }, []);

  function handleNavigate(page: Page) {
    setActivePage(page);
    void emit("aera:navigate", page);
  }

  async function beginMainWindowGesture(
    mode: "drag" | "resize-left",
    startScreenX: number,
    startScreenY: number,
  ) {
    if (isFullscreenRef.current) return;
    let initialBounds: MainWindowBounds;
    try {
      initialBounds = await invoke<MainWindowBounds>("get_main_window_bounds");
    } catch {
      return;
    }
    if (initialBounds.is_fullscreen) return;

    let rafPending = false;
    let latestScreenX = startScreenX;
    let latestScreenY = startScreenY;

    const flush = () => {
      rafPending = false;
      const dx = latestScreenX - startScreenX;
      const dy = latestScreenY - startScreenY;

      if (mode === "drag") {
        void invoke("set_main_window_bounds", {
          x: initialBounds.x + dx,
          y: initialBounds.y + dy,
          width: null,
          height: null,
        });
      } else {
        const nextWidth = Math.max(760, initialBounds.width - dx);
        const appliedDelta = initialBounds.width - nextWidth;
        void invoke("set_main_window_bounds", {
          x: initialBounds.x + appliedDelta,
          y: initialBounds.y,
          width: nextWidth,
          height: initialBounds.height,
        });
      }
    };

    const onMouseMove = (moveEvent: MouseEvent) => {
      latestScreenX = moveEvent.screenX;
      latestScreenY = moveEvent.screenY;
      if (!rafPending) {
        rafPending = true;
        window.requestAnimationFrame(flush);
      }
    };

    const onMouseUp = () => {
      window.removeEventListener("mousemove", onMouseMove);
      window.removeEventListener("mouseup", onMouseUp);
      window.removeEventListener("blur", onMouseUp);
    };

    window.addEventListener("mousemove", onMouseMove);
    window.addEventListener("mouseup", onMouseUp);
    window.addEventListener("blur", onMouseUp);
  }

  function handleSidebarMouseDown(e: React.MouseEvent<HTMLDivElement>) {
    void emit("aera:sidebar-interacted");
    if (e.button !== 0 || isFullscreen) return;

    // Left edge resizes main window + sidebar together
    if (e.clientX <= LEFT_RESIZE_EDGE_PX) {
      e.preventDefault();
      void beginMainWindowGesture("resize-left", e.screenX, e.screenY);
      return;
    }

    // Empty / non-button areas of sidebar drag main + sidebar together
    const target = e.target as HTMLElement | null;
    if (target?.closest("[data-nav-page], button, a, input")) {
      return;
    }

    e.preventDefault();
    void beginMainWindowGesture("drag", e.screenX, e.screenY);
  }

  return (
    <div
      className="relative h-screen w-screen overflow-hidden bg-transparent"
      onMouseDown={handleSidebarMouseDown}
    >
      {/* Subtle invisible left-edge resize zone when windowed */}
      {!isFullscreen && (
        <div
          aria-hidden="true"
          className="absolute inset-y-0 left-0 z-30 w-[7px] cursor-ew-resize"
        />
      )}
      <Sidebar
        activePage={activePage}
        hoveredPage={hoveredPage}
        onNavigate={handleNavigate}
      />
    </div>
  );
}
