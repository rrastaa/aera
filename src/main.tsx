// React application entry point
import React from "react";
import ReactDOM from "react-dom/client";

// Global AERA design system
import "./App.css";

// Main application component
import App from "./App";

// Mount React application into the root element
ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);