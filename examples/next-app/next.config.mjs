// Next.js reads these headers when it builds, so set CMS_URL for `next build` too.
import { previewHeaders } from "@baddiecore/kit/server";

export default {
  async headers() {
    const headers = Object.entries(previewHeaders(process.env.CMS_URL));
    return [{ source: "/cms-preview", headers: headers.map(([key, value]) => ({ key, value })) }];
  },
};
