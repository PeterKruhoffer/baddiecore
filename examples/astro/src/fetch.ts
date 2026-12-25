// Every request that no built file answers, such as the redirects in astro.config.mjs.
import type { Fetchable } from "astro";
import { astro, FetchState } from "astro/fetch";

export default {
  async fetch(request) {
    const state = new FetchState(request);
    const response = await astro(state);
    if (state.routeData?.type === "redirect") {
      // Browsers would keep the redirect for good. After an editor moved the page back, they would
      // go back and forth between its two addresses.
      response.headers.set("Cache-Control", "no-cache");
      // The query can hold campaign tags.
      response.headers.set("Location", response.headers.get("Location") + state.url.search);
    }
    return response;
  },
} satisfies Fetchable;
