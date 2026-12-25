import { render } from "@solidjs/web";
import "./styles.css";
import "./theme.css";
import { PublicPage } from "./PublicPage";
import { resumePage } from "./lib/signIn";
import { restoreTheme } from "./lib/theme";

/** Loads the admin only under /admin, so visitors of the built-in site never download it. */
async function view() {
  const path = location.pathname;
  if (path === "/admin/connect") return (await import("./admin/ApproveAgent")).ApproveAgent;
  if (path === "/admin" || path.startsWith("/admin/"))
    return (await import("./admin/AdminApp")).AdminApp;
  return PublicPage;
}

restoreTheme();
resumePage();
void view().then((View) => render(() => <View />, document.getElementById("root")!));
