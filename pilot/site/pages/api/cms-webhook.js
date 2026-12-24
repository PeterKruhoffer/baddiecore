// The CMS calls this when live content changes.
import { createHmac, timingSafeEqual } from "node:crypto";
import { dropIndex } from "../../lib/cms";

export const config = { api: { bodyParser: false } };

export default async function handler(req, res) {
  const chunks = [];
  for await (const chunk of req) chunks.push(chunk);
  const body = Buffer.concat(chunks).toString("utf8");
  const timestamp = req.headers["x-baddiecore-timestamp"] ?? "";
  const signature = Buffer.from(req.headers["x-baddiecore-signature"] ?? "");
  const hash = createHmac("sha256", process.env.BADDIE_WEBHOOK_SECRET).update(`${timestamp}.${body}`).digest("hex");
  const expected = Buffer.from(`sha256=${hash}`);
  const fresh = Math.abs(Date.now() / 1000 - Number(timestamp)) < 300;
  if (!fresh || signature.length !== expected.length || !timingSafeEqual(signature, expected))
    return res.status(401).end();
  dropIndex();
  res.status(204).end();
}
