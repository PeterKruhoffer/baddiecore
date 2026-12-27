import { Show } from "solid-js";
import * as stylex from "@stylexjs/stylex";
import { createRequest } from "./lib/resource";
import { api, ApiError } from "./lib/api";
import { Components } from "./components/Renderer";
import { common } from "./common.stylex";
const styles = stylex.create({
  public: { minHeight: "100vh", backgroundColor: "#fff" },
  state: { padding: "15vh 10vw" },
});
/** The server answers 400 for an address that no page can have, such as `/file.html`. */
const isMissing = (error: unknown) =>
  error instanceof ApiError && (error.status === 404 || error.status === 400);
/** What visitors read when there is nothing to show. It leaves out the server's own error text. */
function failure(error: unknown) {
  if (isMissing(error))
    return {
      label: "404",
      title: "Page not found",
      advice: "The address may have changed, or the page is no longer online.",
    };
  // `fetch` throws a TypeError when no answer arrives.
  if (error instanceof TypeError)
    return {
      label: "No connection",
      title: "The site could not be reached",
      advice: "Check your internet connection, or try again in a few minutes.",
    };
  return {
    label: error instanceof ApiError ? `Error ${error.status}` : "Error",
    title: "The page could not be shown",
    advice: "Something went wrong on the site. Try again in a few minutes.",
  };
}
export function PublicPage() {
  const request = createRequest(async () => {
    try {
      return await api.content(location.pathname);
    } catch (error) {
      if (!isMissing(error)) throw error;
      // The page is missing, also when the site's own 404 page is not there or fails to load.
      return api.content("/404").catch(() => {
        throw error;
      });
    }
  });
  const content = request.value;
  return (
    <main {...stylex.attrs(styles.public)}>
      <Show when={request.loading()}>
        <div {...stylex.attrs(styles.state)}>Loading page…</div>
      </Show>
      <Show when={request.error()} keyed>
        {(error) => {
          const { label, title, advice } = failure(error);
          return (
            <div {...stylex.attrs(styles.state)}>
              <p {...stylex.attrs(common.eyebrow)}>{label}</p>
              <h1>{title}</h1>
              <p>{advice}</p>
            </div>
          );
        }}
      </Show>
      <Show when={content()} keyed>
        {(data) => (
          <Components
            components={data.page.components}
            componentTypes={data.component_types}
            regions={data.template.regions}
            media={data.media}
            links={data.links}
            items={data.items}
          />
        )}
      </Show>
    </main>
  );
}
