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
export function PublicPage() {
  const request = createRequest(async () => {
    try {
      return await api.content(location.pathname);
    } catch (error) {
      // Without a 404 page of their own, visitors see the message below.
      if (error instanceof ApiError && error.status < 500) return api.content("/404");
      throw error;
    }
  });
  const content = request.value;
  return (
    <main {...stylex.attrs(styles.public)}>
      <Show when={request.loading()}>
        <div {...stylex.attrs(styles.state)}>Loading page…</div>
      </Show>
      <Show when={request.error()}>
        <div {...stylex.attrs(styles.state)}>
          <p {...stylex.attrs(common.eyebrow)}>404</p>
          <h1>Page not found</h1>
          <p>The address may have changed, or the page is no longer online.</p>
        </div>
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
