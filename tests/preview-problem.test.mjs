import assert from "node:assert/strict";
import test from "node:test";
import { mayFrame, previewProblem } from "../web/src/lib/previewProblem.ts";

const admin = new URL("https://cms.example.com");
const url = new URL("https://www.example.com/cms-preview?token=secret");
const answer = (changes) => ({
  status: 200,
  error: null,
  redirect: null,
  x_frame_options: null,
  content_security_policy: null,
  ...changes,
});

test("framing headers are read as browsers read them", () => {
  const csp = (value) => mayFrame(answer({ content_security_policy: value }), admin);
  for (const allowed of [
    "frame-ancestors https://cms.example.com",
    "default-src 'self'; frame-ancestors 'self' https://*.example.com",
    "frame-ancestors cms.example.com:443",
    "frame-ancestors https:",
    "default-src 'self'",
  ])
    assert.equal(csp(allowed), true, allowed);
  for (const refused of [
    "frame-ancestors 'none'",
    "frame-ancestors",
    "frame-ancestors http://cms.example.com",
    "frame-ancestors https://cms.example.com:8443",
    "frame-ancestors https://*.cms.example.com",
    // Two headers both have to allow it.
    "frame-ancestors https://cms.example.com, frame-ancestors 'self'",
  ])
    assert.equal(csp(refused), false, refused);
  assert.equal(mayFrame(answer({ x_frame_options: "SAMEORIGIN" }), admin), false);
  // A policy with frame-ancestors replaces the older header.
  const both = { x_frame_options: "DENY", content_security_policy: "frame-ancestors *" };
  assert.equal(mayFrame(answer(both), admin), true);
});

test("only a page that loaded stays on the canvas, and no message shows the token", () => {
  const explain = (changes, reachable = false) =>
    previewProblem(answer(changes), url, admin, reachable);
  const down = { status: null, error: "could not connect" };
  assert.equal(explain({}).visible, true);
  // The site may run where only this browser reaches it, such as on localhost.
  assert.equal(explain(down, true).visible, true);
  for (const changes of [
    down,
    { status: 302, redirect: "https://login.example" },
    { status: 401 },
    { status: 404 },
    { status: 500 },
    { x_frame_options: "DENY" },
  ]) {
    const { what, advice, visible } = explain(changes);
    assert.equal(visible, false, what);
    assert.doesNotMatch(what + advice, /secret/);
  }
});
