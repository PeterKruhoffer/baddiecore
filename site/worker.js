// Safari only plays a video when the server answers byte ranges, and Cloudflare's static files do
// not. wrangler.jsonc sends the videos through here; every other file is served without this code.
export default {
  async fetch(request, env) {
    const file = await env.ASSETS.fetch(request);
    if (file.status !== 200) return file;
    const headers = new Headers(file.headers);
    headers.set("accept-ranges", "bytes");
    const range = /^bytes=(\d+)-(\d*)$/.exec(request.headers.get("range") ?? "");
    if (!range) return new Response(file.body, { headers });

    const body = await file.arrayBuffer();
    const from = Number(range[1]);
    const to = Math.min(range[2] ? Number(range[2]) : Infinity, body.byteLength - 1);
    if (from > to) return new Response(null, { status: 416, headers: { "content-range": `bytes */${body.byteLength}` } });
    headers.set("content-range", `bytes ${from}-${to}/${body.byteLength}`);
    headers.set("content-length", String(to - from + 1));
    return new Response(body.slice(from, to + 1), { status: 206, headers });
  },
};
