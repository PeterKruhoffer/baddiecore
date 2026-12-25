// Writes a made-up Danish magazine as Sitecore would serialize it. `tests/sitecore` holds
// the small one; a larger count makes a trial for `baddiecore sitecore convert`.
//
//   node scripts/sitecore-sample.mjs tests/sitecore
//   node scripts/sitecore-sample.mjs /tmp/magazine 5000 1000 200   # articles, images, KB each
import { createHash } from "node:crypto";
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

const [directory, articles = "3", images = "2", kilobytes = "0"] = process.argv.slice(2);
if (!directory) {
  console.error("usage: node scripts/sitecore-sample.mjs <directory> [articles] [images] [KB per image]");
  process.exit(2);
}

/** The same name gives the same ID in every run. */
function id(name) {
  const hex = createHash("sha256").update(name).digest("hex");
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-4${hex.slice(13, 16)}-8${hex.slice(17, 20)}-${hex.slice(20, 32)}`;
}
const braced = (name) => `{${id(name).toUpperCase()}}`;

const SYSTEM = {
  __Renderings: "f1a1fe9e-a60c-4ddb-a3a0-bb5b29fe732e",
  "__Final Renderings": "04bf00db-f5fb-41f7-8ab7-22408372a981",
  "__Display name": "b5e02ad9-d56f-4c41-a065-a133db87bdeb",
  "__Base template": "12c33f3f-86c5-43a5-aeb4-5598cec45116",
  "__Standard values": "f7d48a55-2158-4f02-9356-756654404f73",
  __Sortorder: "ba3f86a2-4a1c-4d78-b63d-91c2779c1b5e",
  __Security: "dec8d2d5-e3cf-48b6-a653-8e69e2716641",
  __Updated: "d9cf14b1-fa16-4ba6-9288-e8a174d4d522",
  Type: "ab162cc0-dc80-4abf-8871-998ee5d7ba32",
  Title: "19a69332-a23e-4e70-8d16-b2640cb24cc8",
  Blob: "40e50ed9-ba07-4702-992e-a912738d32dc",
  Extension: "c06867fe-9a43-4c7d-b739-48780492d06f",
  Alt: "65885c44-8fcd-4a7f-94f1-ee63703fe193",
  "Linked item": id("Linked item"),
};
const TEMPLATE = "ab86861a-6030-46c5-b394-e8f99e8b87db";
const SECTION = "e269fbb5-3750-427a-9149-7aa950b49301";
const FIELD = "455a3e98-a627-4b40-8035-e683a0331ac7";
const FOLDER = "a87a00b1-e6db-45ab-8b54-636fec3b5523";
const RENDERING = "99f8905d-4a87-4eb8-9f8b-a9bebfb3add6";
const IMAGE = "f1828a2c-7e5d-4bbd-98ca-320474871548";
const ALIAS = "54bcffb7-8f46-4948-ae74-da5b6b5afa86";

function scalar(value, indent) {
  const text = String(value);
  if (text.includes("\n")) {
    return `|\n${text.split("\n").map((line) => (line ? indent + "  " + line : "")).join("\n")}`;
  }
  return /^[\w/æøåÆØÅ][^"\\#]*$/.test(text) && !text.includes(": ") ? text : JSON.stringify(text);
}

function fields(values, indent) {
  return Object.entries(values).map(([name, value]) => {
    const start = `${indent}- ID: "${SYSTEM[name] ?? id(`field ${name}`)}"\n${indent}  Hint: ${name}\n`;
    if (name === "Blob") return `${start}${indent}  BlobID: "${id(value)}"\n${indent}  Value: ${value}\n`;
    return `${start}${indent}  Value: ${scalar(value, indent + "  ")}\n`;
  }).join("");
}

/** Items get their ID from their path. `versions` lists the field values of each version. */
function item(path, template, { shared = {}, versions = [{}], language = "da", itemId = id(path) } = {}) {
  let text = `---\nID: "${itemId}"\nParent: "${id(dirname(path))}"\nTemplate: "${template}"\nPath: ${path}\n`;
  if (Object.keys(shared).length) text += `SharedFields:\n${fields(shared, "")}`;
  text += `Languages:\n- Language: ${language}\n  Versions:\n`;
  versions.forEach((values, index) => {
    text += `  - Version: ${index + 1}\n    Fields:\n${fields({ __Updated: "20261201T080000Z", ...values }, "    ")}`;
  });
  const file = join(directory, `${path.replace("/sitecore/", "")}.yml`);
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, text);
}

const TEMPLATES = "/sitecore/templates/Magasin";
function template(name, definitions, { base = [], layout } = {}) {
  const path = `${TEMPLATES}/${name}`;
  const shared = {};
  if (base.length) shared["__Base template"] = base.map((other) => braced(`${TEMPLATES}/${other}`)).join("|");
  if (layout) shared["__Standard values"] = braced(`${path}/__Standard Values`);
  item(path, TEMPLATE, { shared, language: "en" });
  item(`${path}/Indhold`, SECTION, { language: "en" });
  Object.entries(definitions).forEach(([field, type], index) => {
    item(`${path}/Indhold/${field}`, FIELD, { shared: { Type: type, __Sortorder: (index + 1) * 100 }, language: "en" });
  });
  if (layout) item(`${path}/__Standard Values`, id(path), { shared: { __Renderings: layout } });
}
const of = (name) => id(`${TEMPLATES}/${name}`);

const RENDERINGS = "/sitecore/layout/Renderings/Magasin";
const DEVICE = "{FE5D7FDF-89C0-4D99-9AA3-B5FBD009C9F3}";
/** The first layer of a layout, which standard values hold. */
const full = (renderings) => `<r>\n  <d id="${DEVICE}">\n${renderings.map(([uid, name, place, source = ""]) =>
  `    <r id="${braced(`${RENDERINGS}/${name}`)}" ph="${place}" uid="${braced(uid)}" ds="${source}" />`).join("\n")}\n  </d>\n</r>`;
/** A page's own changes to it. */
const delta = (renderings) => `<r xmlns:p="p" xmlns:s="s" p:p="1">\n  <d id="${DEVICE}">\n${renderings.map(([uid, name, place, source = "", parameters = ""]) =>
  `    <r uid="${braced(uid)}" p:after="*[1=2]" s:id="${braced(`${RENDERINGS}/${name}`)}" s:ph="${place}" s:ds="${source}" s:par="${parameters}" />`).reverse().join("\n")}\n  </d>\n</r>`;

template("_SEO", { MetaTitle: "Single-Line Text", MetaDescription: "Multi-Line Text" });
template("Forside", { Overskrift: "Single-Line Text", Tophistorie: "Droptree" }, {
  base: ["_SEO"], layout: full([["nyhedsbrev", "Nyhedsbrev", "main", braced("/sitecore/content/Magasin/Data/Nyhedsbrev")]]),
});
template("Sektion", { Overskrift: "Single-Line Text" }, { base: ["_SEO"], layout: full([["liste", "Artikelliste", "main"]]) });
template("Artikel", {
  Overskrift: "Single-Line Text", Manchet: "Multi-Line Text", Brødtekst: "Rich Text", Billede: "Image",
  Udgivet: "Datetime", Skribent: "Droplink", Emner: "Treelist", Relaterede: "Multilist", Læsetid: "Integer", Låst: "Checkbox",
}, { base: ["_SEO"], layout: full([["kolonner", "Kolonner", "main"]]) });
template("Skribent", { Navn: "Single-Line Text", Titel: "Single-Line Text", Portræt: "Image" });
template("Emne", { Navn: "Single-Line Text" });
template("Citat", { Citat: "Multi-Line Text", Kilde: "Single-Line Text" });
template("Faktaboks", { Overskrift: "Single-Line Text", Tekst: "Rich Text", "Læs mere": "General Link" });
template("Nyhedsbrev", { Overskrift: "Single-Line Text", Tekst: "Rich Text" });
for (const name of ["Kolonner", "Citat", "Faktaboks", "Artikelliste", "Nyhedsbrev"]) {
  item(`${RENDERINGS}/${name}`, RENDERING, { language: "en" });
}

const pixel = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==", "base64");
const imagePath = (n) => `/sitecore/media library/Magasin/Billeder/foto-${n}`;
for (let n = 1; n <= Number(images); n++) {
  // Bytes after the end of a PNG are ignored, so these are still images of their own.
  const filler = Buffer.alloc(Number(kilobytes) * 1024);
  for (let at = 0; at + 32 <= filler.length; at += 32) createHash("sha256").update(`${n} ${at}`).digest().copy(filler, at);
  item(imagePath(n), IMAGE, {
    shared: { Blob: Buffer.concat([pixel, Buffer.from(String(n)), filler]).toString("base64"), Extension: "png" },
    versions: [{ Alt: n === 1 ? "" : `Foto nummer ${n}` }],
  });
}
const image = (n, alt) => `<image mediaid="${braced(imagePath(n))}" alt="${alt}" />`;
const pickImage = (n) => (n % Number(images)) + 1;

const HOME = "/sitecore/content/Magasin/Forside";
const DATA = "/sitecore/content/Magasin/Data";
item("/sitecore/content/Magasin", FOLDER);
for (const folder of ["", "/Skribenter", "/Emner"]) item(`${DATA}${folder}`, FOLDER);
item(`${DATA}/Nyhedsbrev`, of("Nyhedsbrev"), { versions: [{ Overskrift: "Få nyheder hver uge", Tekst: "<p>Skriv dig op til <em>nyhedsbrevet</em>.</p>" }] });
item(`${DATA}/Bruges ikke`, of("Citat"), { versions: [{ Citat: "Ingen side viser dette", Kilde: "Arkivet" }] });
const writers = [["Søren Ærø", "Redaktør"], ["Åse Lund", "Journalist"]];
for (const [name, title] of writers) {
  item(`${DATA}/Skribenter/${name}`, of("Skribent"), { versions: [{ Navn: name, Titel: title, Portræt: image(1, name) }] });
}
const topics = ["Løn", "Ledelse", "Arbejdsmiljø"];
for (const name of topics) item(`${DATA}/Emner/${name}`, of("Emne"), { versions: [{ Navn: name }] });

const sections = ["Nyheder", "Løn og karriere"];
const count = Number(articles);
const articlePath = (n) => `${HOME}/${sections[n % 2]}/Artikel ${n}: ${["Højere løn", "Bedre ledelse", "Ny på jobbet"][n % 3]}`.replace(":", "");
const link = (n) => `~/link.aspx?_id=${id(articlePath(n)).replaceAll("-", "").toUpperCase()}&amp;_z=z`;
const filler = "Overenskomsten giver de ansatte ret til mere i løn, og det mærker både ledere og medarbejdere. ";

item(HOME, of("Forside"), { versions: [{ Overskrift: "Magasinet", Tophistorie: braced(articlePath(1)), MetaDescription: "Nyt om løn & ledelse" }] });
for (const name of sections) item(`${HOME}/${name}`, of("Sektion"), { versions: [{ Overskrift: name }] });
for (let n = 1; n <= count; n++) {
  const path = articlePath(n);
  const next = (n % count) + 1;
  const body = [
    "<h2>Hvad sker der?</h2>",
    `<p>${n === 1 ? "" : filler.repeat(20)}Læs <a href="${link(next)}">den næste artikel</a> og <strong>del&nbsp;den</strong>.</p>`,
    "<ul>\n  <li>Løn</li>\n  <li>Pension</li>\n</ul>",
    ...(n % 3 === 1 ? [
      `<p><img src="-/media/${id(imagePath(pickImage(n))).replaceAll("-", "").toUpperCase()}.ashx" alt="Kontoret" /></p>`,
      "<table><tr><th>År</th><th>Løn</th></tr><tr><td>2026</td><td>42.000</td></tr></table>",
      "<iframe src=\"https://video.example/42\"></iframe>",
    ] : []),
  ].join("\n");
  item(path, of("Artikel"), {
    // Every tenth article is for members, as Sitecore's Require Login writes it.
    shared: n % 10 === 3 ? { __Security: "au|extranet\\Anonymous|pe|-item:read|pd|-item:read|" } : {},
    versions: [{ Overskrift: "Gammel overskrift" }, {
      Overskrift: `Artikel ${n}: Højere løn & bedre ledelse`,
      Manchet: "Først en linje.\nSå en til.",
      Brødtekst: body,
      Billede: image(pickImage(n), "Kontoret"),
      // Midnight in Copenhagen, in winter.
      Udgivet: `202601${String((n % 28) + 1).padStart(2, "0")}T230000Z`,
      Skribent: braced(`${DATA}/Skribenter/${writers[n % 2][0]}`),
      Emner: [topics[n % 3], topics[(n + 1) % 3]].map((name) => braced(`${DATA}/Emner/${name}`)).join("\n"),
      Relaterede: braced(articlePath(next)),
      Læsetid: (n % 9) + 1,
      Låst: n % 2 ? "1" : "",
      "__Final Renderings": delta([
        [`fakta ${n}`, "Faktaboks", `/main/venstre-${braced("kolonner")}-0`, "local:/Data/Fakta"],
        [`citat ${n}`, "Citat", `/main/hoejre-${braced("kolonner")}-0`, braced(`${path}/Data/Citat`), "Farve=bl%C3%A5"],
      ]),
    }],
  });
  item(`${path}/Data`, FOLDER);
  item(`${path}/Data/Fakta`, of("Faktaboks"), { versions: [{
    Overskrift: "Fakta", Tekst: "<p>En <em>kort</em> forklaring.</p>",
    "Læs mere": `<link text="Se tallene" linktype="external" url="https://statistik.example/tal?aar=2026" target="_blank" />`,
  }] });
  item(`${path}/Data/Citat`, of("Citat"), { versions: [{ Citat: "Det går godt.", Kilde: writers[n % 2][0] }] });
}
item("/sitecore/system/Aliases/loen", ALIAS, {
  shared: { "Linked item": `<link linktype="internal" id="${braced(`${HOME}/${sections[1]}`)}" />` }, language: "en",
});
