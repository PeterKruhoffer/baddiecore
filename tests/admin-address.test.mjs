import assert from "node:assert/strict";
import test from "node:test";
import { addressOf, placeAt } from "../web/src/admin/address.ts";

const at = (address) => {
  const { pathname, search } = new URL(address, "http://cms");
  return placeAt({ pathname, search });
};

test("an address leads back to the place it was made for", () => {
  for (const place of [
    { section: "queue" },
    { section: "pages" },
    { section: "pages", id: "445bceb9", component: "a/b?c" },
    // IDs from Git and packages may hold any character.
    { section: "templates", id: "a b/ø%?#" },
    { section: "items", id: "mette-1" },
    { section: "webhooks" },
    { section: "media" },
    { section: "media", folder: "" },
    { section: "media", folder: "Løn & vilkår/2026/#1?" },
  ])
    assert.deepEqual(at(addressOf(place)), place);
  assert.deepEqual(at("/admin/pages/"), { section: "pages" });
});

test("an address that names nothing gives the work queue", () => {
  for (const address of ["/admin/", "/admin/nothing", "/admin/constructor", "/admin/media/x", "/admin/pages/a/b", "/admin/pages/%E0%A4%A"])
    assert.deepEqual(at(address), { section: "queue" }, address);
});
