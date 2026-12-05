import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { emit, listen } from "@tauri-apps/api/event";
import Sidebar, { type Page } from "./Sidebar";

interface SidebarCursorPayload {
  x: number;
  y: number;
}

// Window terpisah khusus Floating Sidebar yang tersinkronisasi dengan Main Window
export default function SidebarWindow() {
  const [activePage, setActivePage] = useState<Page>("dashboard");
  const [hoveredPage, setHoveredPage] = useState<Page | null>(null);
  const lastPointingRef = useRef(false);

  useEffect(() => {
    let unlistenPage: (() => void) | undefined;
    let unlistenCursor: (() => void) | undefined;

    function updatePointerCursor(pointing: boolean) {
      if (lastPointingRef.current !== pointing) {
        lastPointingRef.current = pointing;
        void invoke("set_sidebar_cursor_pointer", { pointing });
      }
    }

    async function setupListeners() {
      unlistenPage = await listen<Page>("aera:active-page", (event) => {
        if (event.payload) {
          setActivePage(event.payload);
        }
      });

      unlistenCursor = await listen<SidebarCursorPayload>(
        "aera:sidebar-cursor",
        (event) => {
          const { x, y } = event.payload;
          if (x < 0 || y < 0) {
            setHoveredPage(null);
            updatePointerCursor(false);
            return;
          }

          const hit = document
            .elementFromPoint(x, y)
            ?.closest<HTMLElement>("[data-nav-page]");
          const page = (hit?.dataset.navPage as Page | undefined) ?? null;
          setHoveredPage(page);
          updatePointerCursor(page !== null);
        },
      );

      await emit("aera:request-active-page");
    }

    void setupListeners();

    return () => {
      if (unlistenPage) unlistenPage();
      if (unlistenCursor) unlistenCursor();
      if (lastPointingRef.current) {
        void invoke("set_sidebar_cursor_pointer", { pointing: false });
      }
    };
  }, []);

  function handleNavigate(page: Page) {
    setActivePage(page);
    void emit("aera:navigate", page);
  }

  return (
    <div
      className="h-screen w-screen overflow-hidden bg-transparent"
      onMouseDown={() => void emit("aera:sidebar-interacted")}
    >
      <Sidebar
        activePage={activePage}
        hoveredPage={hoveredPage}
        onNavigate={handleNavigate}
      />
    </div>
  );
}
