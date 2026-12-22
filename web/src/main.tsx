import { render } from "@solidjs/web";
import "./styles.css";
import "./theme.css";
import { AdminApp } from "./admin/AdminApp";
import { ApproveAgent } from "./admin/ApproveAgent";
import { PublicPage } from "./PublicPage";
render(
  () =>
    location.pathname === "/admin/connect" ? (
      <ApproveAgent />
    ) : location.pathname === "/admin" || location.pathname.startsWith("/admin/") ? (
      <AdminApp />
    ) : (
      <PublicPage />
    ),
  document.getElementById("root")!,
);
