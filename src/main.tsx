// React application entry point
import React from "react";
import ReactDOM from "react-dom/client";

// Global AERA design system
import "./App.css";

// Main application, floating sidebar & floating bar window components
import App from "./App";
import FloatingBarApp from "./components/FloatingBarApp";
import SidebarWindow from "./components/SidebarWindow";

// Tampilkan scrollbar hanya saat elemen sedang aktif di-scroll (hilang saat diam)
function initAutoHideScrollbars() {
  const timers = new WeakMap<HTMLElement, number>();

  window.addEventListener(
    "scroll",
    (event) => {
      const target = event.target;
      if (!(target instanceof HTMLElement)) return;

      target.dataset.scrolling = "true";
      const prevTimer = timers.get(target);
      if (prevTimer !== undefined) {
        window.clearTimeout(prevTimer);
      }

      const nextTimer = window.setTimeout(() => {
        delete target.dataset.scrolling;
        timers.delete(target);
      }, 900);
      timers.set(target, nextTimer);
    },
    true,
  );
}

initAutoHideScrollbars();

const windowKind = new URLSearchParams(window.location.search).get("window");

// Mount React application into the root element
ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    {windowKind === "sidebar" ? (
      <SidebarWindow />
    ) : windowKind === "floating-bar" ? (
      <FloatingBarApp />
    ) : (
      <App />
    )}
  </React.StrictMode>,
);
