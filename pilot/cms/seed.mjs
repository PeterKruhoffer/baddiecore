// Fills the pilot CMS with made-up content through the same admin API the editor uses.
// Safe to rerun: it finds what exists by name, filename or path and only adds what is missing.
// Usage: PILOT_ADMIN_PASSWORD=… CMS_URL=https://… node pilot/cms/seed.mjs
import { createRequire } from "node:module";
import { randomUUID } from "node:crypto";
const sharp = createRequire(new URL("../site/package.json", import.meta.url))("sharp");

const base = "http://127.0.0.1:4100";
const origin = process.env.CMS_URL;
let cookie;
async function call(method, path, body, type = "application/json") {
  const response = await fetch(base + path, {
    method,
    headers: { Origin: origin, ...(cookie && { Cookie: cookie }), ...(body !== undefined && { "Content-Type": type }) },
    body: body === undefined || type !== "application/json" ? body : JSON.stringify(body),
  });
  if (response.headers.getSetCookie().length)
    cookie = response.headers.getSetCookie().map((c) => c.split(";")[0]).join("; ");
  const text = await response.text();
  if (!response.ok) throw new Error(`${method} ${path}: ${response.status} ${text}`);
  return text ? JSON.parse(text) : null;
}
const admin = (method, path, body, type) => call(method, `/api/admin/${path}`, body, type);
/** The same pseudo-random numbers on every run. */
let state = 20261224;
const random = () => ((state = (state * 1664525 + 1013904223) >>> 0) / 2 ** 32);
const pick = (list) => list[Math.floor(random() * list.length)];
const some = (list, n) => [...list].map((v) => [random(), v]).sort((a, b) => a[0] - b[0]).slice(0, n).map(([, v]) => v);

const p = (text) => ({ type: "paragraph", content: [{ type: "text", text }] });
const h = (text) => ({ type: "heading", attrs: { level: 2 }, content: [{ type: "text", text }] });
const doc = (...content) => JSON.stringify({ type: "doc", content: content.map((c) => (typeof c === "string" ? p(c) : c)) });
const slugOf = (text) =>
  text.toLowerCase().replaceAll("æ", "ae").replaceAll("ø", "oe").replaceAll("å", "aa").normalize("NFD").replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "").slice(0, 80).replace(/-$/, "");

// Pictures ------------------------------------------------------------------------------------------
const palettes = [["#cfe3d4", "#15302b", "#f6cf4a"], ["#f6cf4a", "#b3361f", "#fff"], ["#15302b", "#8fb8a4", "#f3f4ef"], ["#e4b7a0", "#15302b", "#fff"], ["#bcd2e0", "#24485c", "#f6cf4a"], ["#f3f4ef", "#b3361f", "#15302b"]];
function scene(w, h) {
  const [ground, one, two] = pick(palettes);
  const shapes = {
    kontor: () => Array.from({ length: 24 }, (_, i) => `<rect x="${w * (0.08 + (i % 6) * 0.145)}" y="${h * (0.1 + Math.floor(i / 6) * 0.22)}" width="${w * 0.11}" height="${h * 0.15}" fill="${random() > 0.7 ? two : one}"/>`),
    papir: () => Array.from({ length: 6 }, (_, i) => `<g transform="translate(${w * (0.1 + i * 0.13)} ${h * (0.15 + random() * 0.25)}) rotate(${random() * 24 - 12})"><rect width="${w * 0.2}" height="${h * 0.5}" fill="${i % 2 ? one : two}"/>${[1, 2, 3, 4, 5].map((n) => `<rect x="${w * 0.02}" y="${h * 0.07 * n}" width="${w * (0.08 + random() * 0.08)}" height="${h * 0.012}" fill="${ground}"/>`).join("")}</g>`),
    trappe: () => Array.from({ length: 9 }, (_, i) => `<rect x="${(w / 9) * i}" y="${h * (0.9 - i * 0.085)}" width="${w / 9 + 1}" height="${h}" fill="${i === 5 ? two : one}"/>`),
    personer: () => Array.from({ length: 5 }, (_, i) => { const x = w * (0.14 + i * 0.18), y = h * (0.42 + random() * 0.14); return `<circle cx="${x}" cy="${y}" r="${h * 0.09}" fill="${i % 2 ? one : two}"/><path d="M${x - w * 0.075} ${h} V${y + h * 0.22} a${w * 0.075} ${h * 0.1} 0 0 1 ${w * 0.15} 0 V${h}z" fill="${i % 2 ? one : two}"/>`; }),
    vindue: () => [`<rect x="${w * 0.2}" y="${h * 0.12}" width="${w * 0.6}" height="${h * 0.7}" fill="${two}"/>`, `<circle cx="${w * (0.3 + random() * 0.4)}" cy="${h * 0.4}" r="${h * 0.14}" fill="${one}"/>`, `<rect x="${w * 0.49}" y="${h * 0.12}" width="${w * 0.02}" height="${h * 0.7}" fill="${ground}"/>`, `<rect y="${h * 0.86}" width="${w}" height="${h}" fill="${one}"/>`],
  };
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}"><rect width="${w}" height="${h}" fill="${ground}"/>${shapes[pick(Object.keys(shapes))]().join("")}</svg>`;
}
function portrait() {
  const [ground, one, two] = pick(palettes);
  const hair = pick([`<path d="M130 190a120 120 0 0 1 240 0v40H130z" fill="${one}"/>`, `<path d="M120 200a130 135 0 0 1 260 0v170H120z" fill="${one}"/>`, `<path d="M145 180a105 105 0 0 1 210 0z" fill="${one}"/>`]);
  return `<svg xmlns="http://www.w3.org/2000/svg" width="500" height="500"><rect width="500" height="500" fill="${ground}"/>${hair}<ellipse cx="250" cy="225" rx="88" ry="108" fill="${pick(["#e9bd9c", "#c98f68", "#8a5a3c", "#f0cdb2"])}"/><path d="M80 500c0-120 75-160 170-160s170 40 170 160z" fill="${two}"/></svg>`;
}

// Words ----------------------------------------------------------------------------------------------
const SECTIONS = {
  arbejdsliv: ["Arbejdsliv", "Hverdagen på jobbet, fra mødekalenderen til mavefornemmelsen.", "groen", ["Hjemmearbejdsdagene", "De lange møder", "Pauserne", "Storrumskontorerne", "De stille kolleger", "Aftenmailene", "Fredagsmøderne", "Frokosten med kollegerne"]],
  loen: ["Løn og vilkår", "Om lønsedlen, aftalerne og det, der står med småt.", "gul", ["Lønsamtalerne", "De personlige tillæg", "Pensionsaftalerne", "Fritvalgsordningerne", "Den lokale lønpulje", "Overarbejdet", "Seniorordningerne", "Barselsvilkårene"]],
  jura: ["Jura", "Reglerne oversat, så du kan bruge dem i morgen.", "papir", ["Konkurrenceklausulerne", "Opsigelsesvarslerne", "Aktindsigterne", "Databeskyttelsen", "Fortrolighedspligten", "Habilitetsreglerne", "Kontrakterne", "Klagesagerne"]],
  ledelse: ["Ledelse", "Til dig, der har ansvaret, og dig, der gerne vil have det.", "blaek", ["De nye ledere", "Tilbagemeldingerne", "Forandringsprojekterne", "De svære samtaler", "Mellemlederne", "Strategidagene", "Tilliden i teamet", "Ledergrupperne"]],
  karriere: ["Karriere", "Jobskifte, faglighed og modet til at vælge om.", "groen", ["Jobskiftene", "Efteruddannelserne", "Det første job", "Mentorerne", "Ansøgningerne", "De faglige netværk", "Karrierepauserne", "Jobsamtalerne"]],
  samfund: ["Samfund", "Politik og forvaltning set fra maskinrummet.", "papir", ["Kommunernes budgetter", "Ministerbetjeningen", "De digitale løsninger", "Høringsfristerne", "Klimaplanerne", "Reformerne", "Algoritmerne i forvaltningen", "Embedsværkets råd"]],
  debat: ["Debat", "Medlemmernes og redaktionens meninger. Skriv med.", "gul", ["Arbejdstiden", "Titlerne", "Kaffeordningen", "Fagsproget", "Karakterræset", "Konsulenterne", "Målstyringen", "Høfligheden"]],
};
const ANGLES = [
  ["nyhed", (s) => `${s} fylder mere end for et år siden`, "En rundspørge blandt 1.200 medlemmer viser, at emnet er rykket op på dagsordenen. Især på de små arbejdspladser."],
  ["reportage", (s) => `En dag med ${low(s)}`, "Vi fulgte tre kolleger fra den første kop kaffe til den sidste mail og talte undervejs, hvor tit planen holdt."],
  ["interview", (s) => `»${s} skal vi tale højt om«`, "Hun har siddet på begge sider af bordet. Nu vil hun have flere til at sige, hvad de faktisk mener."],
  ["analyse", (s) => `Derfor er ${low(s)} blevet et stridspunkt`, "Der er tre forklaringer, og kun den ene handler om penge. Læs dem her, før du går til næste møde."],
  ["guide", (s) => `${s}: seks råd, du kan bruge i dag`, "Du behøver ikke vente på en ny politik. Her er det, du selv kan gøre, og det, du skal bede din leder om."],
  ["portraet", (s) => `Hun ændrede ${low(s)} på sin arbejdsplads`, "Det begyndte med en seddel på et køleskab og endte som en aftale, som 400 ansatte arbejder efter."],
];
const DEBATE = [
  ["debat", (s) => `${s} fortjener en bedre diskussion`, "Vi taler om det i krogene, men sjældent dér, hvor beslutningerne bliver taget. Det må vi kunne gøre bedre."],
  ["klumme", (s) => `Mit forhold til ${low(s)}`, "Jeg har prøvet at tage det alvorligt i tyve år. Her er, hvad jeg har fået ud af det."],
  ["brevkasse", (s) => `Spørg redaktionen: ${s} driver mig til vanvid`, "En læser er ved at miste tålmodigheden. Vi har spurgt tre, der har prøvet det samme."],
  ["debat", (s) => `Afskaf det meste af ${low(s)}`, "Hvis ingen kan forklare, hvad det er godt for, er svaret nok, at det ikke er godt for noget."],
  ["klumme", (s) => `${s}, set fra kælderen`, "I arkivet kan man se, hvad der var vigtigt for tredive år siden. Det er en god øvelse i ydmyghed."],
  ["debat", (s) => `Vi har brug for ${low(s)}`, "Det er blevet moderne at gøre grin med det. Men nogen skal sige, hvad vi mister, hvis det forsvinder."],
];
const low = (s) => s[0].toLowerCase() + s.slice(1);
const PEOPLE = ["Asta Winkel", "Birk Sandager", "Carla Nørremose", "Ditlev Aakær", "Elna Brohave", "Frode Lindeskov", "Gerda Munkholt", "Hjalte Overby", "Ingrid Solbakke", "Jeppe Tangaa", "Kamma Ravnholt", "Ludvig Engsø"];
const ROLES = ["Journalist", "Fotograf", "Redaktør", "Jurist og klummeskribent", "Journalist", "Gæsteskribent"];
const TOPICS = ["Arbejdsmiljø", "Stress", "Hjemmearbejde", "Overenskomst", "Pension", "Barsel", "Kunstig intelligens", "Offentlig forvaltning", "Ansættelsesret", "Nyuddannet", "Seniorliv", "Ligestilling", "Persondata", "Feedback", "Jobskifte", "Klima", "Kommuner", "Ministerier", "Selvstændig", "Tillidsvalgt", "Mødekultur", "Efteruddannelse", "Etik", "Netværk"];
const QUOTES = ["Hvis alt er vigtigt, er det kalenderen, der bestemmer.", "Vi skrev reglen ned, og så var der pludselig ingen, der brød den.", "Jeg troede, jeg var den eneste. Det var jeg den femte, der sagde den uge.", "Man kan godt være uenig og stadig spise frokost sammen.", "Det kostede ingenting. Det var derfor, det tog to år."];
const SOURCES = [["Mathilde Grønkær", "Specialkonsulent"], ["Osvald Birkedal", "Kontorchef"], ["Rikke Søndervang", "Tillidsvalgt"], ["Tage Holmstrup", "Arbejdslivsforsker"], ["Vibe Klintebjerg", "Afdelingsleder"]];
const FILLER = [
  (s) => `${s} har altid været der, men de færreste har skrevet ned, hvordan det skal foregå. Det betyder, at to kolleger med samme titel kan have helt forskellige vilkår, uden at nogen har besluttet det.`,
  () => "På en af de arbejdspladser, vi har talt med, begyndte det med et skema på en tavle. Hver gang planen skred, satte nogen en streg. Efter tre uger var tavlen fuld, og så var der ikke længere tvivl om, hvorvidt der var et problem.",
  (s) => `Det er let at gøre ${low(s)} til et spørgsmål om vilje. Men de fleste, vi har spurgt, peger på noget mere jordnært: for mange opgaver, for korte frister og for få, der må sige nej.`,
  () => "En leder fortæller, at hun i lang tid troede, at stilhed betød enighed. Først da to medarbejdere sagde op i samme måned, begyndte hun at spørge på en anden måde. Nu slutter hvert møde med, at alle nævner én ting, der ikke virker.",
  () => "Tallene skal læses med forbehold. Der er forskel på store og små arbejdspladser, og de, der svarer på en rundspørge, er ofte dem, der har noget på hjerte. Alligevel er retningen den samme som sidste år.",
  () => "Der findes ingen løsning, som passer alle. Til gengæld går tre ting igen dér, hvor det lykkes: Aftalen er kort, den er skrevet ned, og nogen har ansvaret for at tage den op igen efter et halvt år.",
  (s) => `Spørger man de yngste på arbejdspladsen, handler ${low(s)} mest om, hvad man må sige højt. Spørger man de ældste, handler det om, hvad man plejer. Det er sjældent den samme samtale.`,
  () => "Næste skridt er en fælles vejledning, som efter planen er klar til foråret. Indtil da er rådet at begynde i det små, holde fast i det, der virker, og droppe resten uden dårlig samvittighed.",
];

// ---------------------------------------------------------------------------------------------------
await call("POST", "/api/login", { username: "admin", password: process.env.PILOT_ADMIN_PASSWORD });
let site = await admin("GET", "overview");
const started = Date.now();

const mediaByName = new Map(site.media.map((m) => [m.filename, m.id]));
async function picture(name, svg, alt, folder) {
  if (mediaByName.has(name)) return mediaByName.get(name);
  const bytes = await sharp(Buffer.from(svg)).webp({ quality: 82 }).toBuffer();
  const { id } = await admin("POST", `media?filename=${encodeURIComponent(name)}`, bytes, "application/octet-stream");
  await admin("PUT", `media/${id}`, { alt });
  await admin("PUT", `media/${id}`, { folder });
  mediaByName.set(name, id);
  return id;
}
const itemByName = new Map(site.items.map((i) => [`${i.type_id}/${i.name}`, i]));
async function item(type_id, name, fields) {
  const found = itemByName.get(`${type_id}/${name}`);
  if (found) return found.id;
  const made = await admin("POST", "items", { type_id, name, fields });
  await admin("POST", `items/${made.id}/publish`, { revision: made.revision });
  itemByName.set(`${type_id}/${name}`, made);
  return made.id;
}

const scenes = [];
for (let i = 1; i <= 60; i++) scenes.push(await picture(`illustration-${String(i).padStart(2, "0")}.webp`, scene(1500, 1000), "Illustration i flade farver", "Illustrationer"));
const authors = [];
for (const [i, name] of PEOPLE.entries())
  authors.push(await item("skribent", name, {
    titel: ROLES[i % ROLES.length], foto: await picture(`portraet-${slugOf(name)}.webp`, portrait(), `Portræt af ${name}`, "Portrætter"),
    bio: doc(`${name} skriver om arbejdsliv og forvaltning og har været en del af Mellemregning i ${2 + i} år.`), mail: `${slugOf(name)}@mellemregning.example`, ekstern: i % 6 === 5,
  }));
const topics = [];
for (const [i, name] of TOPICS.entries()) topics.push(await item("emne", name, { beskrivelse: `Alt, hvad vi har skrevet om ${low(name)}.`, fremhaevet: i < 14 }));
const series = [];
for (const name of ["Mandag morgen", "Reglerne kort", "Dem, der blev", "Uden for referat"]) series.push(await item("serie", name, { beskrivelse: `Artikler i serien ${name}.`, billede: pick(scenes) }));
const issues = [];
const themes = ["Tid", "Tillid", "Regler", "Penge", "Uenighed", "Begyndelser", "Støj", "Magt"];
for (let i = 0; i < 16; i++) {
  const aar = 2025 + Math.floor(i / 8), nummer = (i % 8) + 1, dato = `${aar}-${String([2, 3, 4, 6, 8, 9, 10, 12][i % 8]).padStart(2, "0")}-05`;
  const tema = themes[(i * 3) % 8];
  const cover = scene(900, 1200).replace("</svg>", `<rect width="900" height="210" fill="#fff"/><text x="50" y="115" font-family="sans-serif" font-weight="800" font-size="92" letter-spacing="-5" fill="#15302b">Mellemregning</text><text x="52" y="175" font-family="sans-serif" font-size="38" fill="#15302b">Nr. ${nummer}, ${aar}. ${tema}</text></svg>`);
  issues.push({ dato, slug: `/udgaver/${aar}-${nummer}`, name: `Nr. ${nummer}, ${aar}`, id: await item("udgave", `Nr. ${nummer}, ${aar}`, { nummer, aar, dato, tema, forside: await picture(`forside-${aar}-${nummer}.webp`, cover, `Forsiden af nr. ${nummer}, ${aar}`, "Forsider") }) });
}
const facts = [];
for (const [name, text] of [
  ["Sådan har vi spurgt", "1.200 medlemmer af Forvalterkredsen har svaret på et spørgeskema. Svarene er vægtet efter alder og sektor."],
  ["Hvad er en lokalaftale?", "En aftale mellem ledelsen og de ansatte på én arbejdsplads. Den kan udfylde den generelle aftale, men ikke stille dig ringere."],
  ["Her kan du få hjælp", "Ring til Forvalterkredsens rådgivning, eller tag fat i den tillidsvalgte på din arbejdsplads."],
  ["Forvalterkredsen kort", "Et opdigtet fagforbund med 38.000 opdigtede medlemmer. Udgiver af Mellemregning."],
]) facts.push(await item("faktaboks", name, { tekst: doc(text), kilde: "Redaktionen", opdateret: "2026-11-02" }));
const ads = [
  await item("kampagne", "Vinterens gåhjemmøder", { overskrift: "Gåhjemmøder hele vinteren", tekst: "Otte aftener om løn, jura og ledelse. Gratis for medlemmer.", knap: "Se programmet", link: "/om/arrangementer", billede: scenes[3], farve: "gul" }),
  await item("kampagne", "Lønberegneren", { overskrift: "Hvad tjener de andre?", tekst: "Prøv lønberegneren, før du går til din næste lønsamtale.", knap: "Åbn beregneren", link: "/om/loenberegner", billede: scenes[8], farve: "groen" }),
];

// Drafts first, so that pages can link to each other whatever their order.
site = await admin("GET", "overview");
const pageBySlug = new Map(site.pages.map((page) => [page.slug, page]));
async function draft(slug, title, template_id, fields) {
  const page = pageBySlug.get(slug) ?? (await admin("POST", "pages", { title, slug, template_id, fields }));
  pageBySlug.set(slug, page);
  return page;
}
const c = (type_id, fields, region = "indhold", parent) => ({ id: randomUUID(), type_id, region, fields, ...(parent && { parent }) });
let published = 0;
async function finish(slug, components, change = {}) {
  const summary = pageBySlug.get(slug);
  if (summary.published_revision) return;
  const page = await admin("GET", `pages/${encodeURIComponent(summary.id)}`);
  const saved = await admin("PUT", `pages/${encodeURIComponent(page.id)}`, { ...page, ...change, components });
  await admin("POST", `pages/${encodeURIComponent(page.id)}/publish`, { revision: saved.revision });
  published++;
}

const articles = [];
let order = 0;
for (const [key, [, , , subjects]] of Object.entries(SECTIONS))
  for (const subject of subjects)
    for (const [genre, title, manchet] of key === "debat" ? DEBATE : ANGLES) {
      // Spread over two years in an order that mixes the sections.
      const day = (order++ * 173) % 720;
      const dato = new Date(Date.UTC(2026, 11, 22) - day * 86400_000).toISOString().slice(0, 10);
      const issue = issues.findLast((i) => i.dato <= dato);
      articles.push({ key, subject, genre, title: title(subject), slug: `/${key}/${slugOf(title(subject))}`, fields: {
        genre, manchet, dato, billede: pick(scenes), fotograf: "Illustration: Mellemregning", skribenter: some(authors, random() > 0.8 ? 2 : 1),
        emner: some(topics, 1 + Math.floor(random() * 3)), laesetid: 2 + Math.floor(random() * 9),
        ...(random() > 0.85 && { serie: pick(series) }), ...(issue && random() > 0.45 && { udgave: issue.id, side_i_udgave: 4 + Math.floor(random() * 60) }),
      } });
    }
let n = 1;
for (const [key, [name, , farve]] of Object.entries(SECTIONS)) await draft(`/${key}`, name, "sektion", { menutitel: name, sortering: n++ * 10, farve });
for (const a of articles) a.id = (await draft(a.slug, a.title, "artikel", a.fields)).id;
console.log(`${articles.length} article drafts after ${Math.round((Date.now() - started) / 1000)}s`);

for (const a of articles) {
  const texts = some(FILLER, 6).map((f) => f(a.subject));
  const [name, titel] = pick(SOURCES);
  const near = some(articles.filter((b) => b.key === a.key && b !== a), 3);
  const blocks = [c("broedtekst", { tekst: doc(texts[0], texts[1]) })];
  const extras = [
    () => [c("citat", { citat: pick(QUOTES), navn: name, titel })],
    () => [c("delt-fakta", { faktaboks: pick(facts) })],
    () => [c("noegletal", { overskrift: "I tal", tal: [{ tal: `${20 + Math.floor(random() * 60)} %`, forklaring: "har talt med deres leder om det" }, { tal: `${2 + Math.floor(random() * 7)} timer`, forklaring: "bruger de fleste på det om ugen" }, { tal: "1.200", forklaring: "medlemmer har svaret" }], kilde: "Mellemregnings rundspørge" })],
    () => [c("billede", { billede: pick(scenes), billedtekst: "Redaktionens illustration.", fotograf: "Mellemregning", bredde: "bred" })],
    () => [c("galleri", { overskrift: "Billeder fra dagen", billeder: some(scenes, 4).map((billede, i) => ({ billede, billedtekst: `Dagen, del ${i + 1}.` })) })],
    () => [c("tidslinje", { overskrift: "Forløbet", punkter: [{ tid: "Januar", titel: "Den første klage", tekst: "To medarbejdere skriver til ledelsen." }, { tid: "April", titel: "Et forsøg", tekst: "Afdelingen prøver en ny ordning i otte uger." }, { tid: "Oktober", titel: "En aftale", tekst: "Ordningen bliver skrevet ned og gælder alle." }] })],
    () => [c("tabel", { overskrift: "Før og efter", raekker: [{ a: "", b: "Før", c: "Efter" }, { a: "Møder om ugen", b: "14", c: "9" }, { a: "Afbrydelser om dagen", b: "22", c: "12" }].map((r) => ({ ...r, a: r.a || "Måling" })), kilde: "Arbejdspladsens egen optælling" })],
    () => [c("laes-ogsaa", { side: near[0].id })],
    () => { const box = c("harmonika", { overskrift: "Spørgsmål, vi ofte får" }); return [box, ...["Gælder det også mig?", "Hvem afgør det?"].flatMap((q) => { const one = c("harmonika-punkt", { titel: q }, "punkter", box.id); return [one, c("broedtekst", { tekst: doc("Det kommer an på din aftale. Spørg den tillidsvalgte på din arbejdsplads, før du skriver under.") }, "indhold", one.id)]; })]; },
    () => { const box = c("faner", { overskrift: "To veje" }); return [box, ...["Hvis du er ansat", "Hvis du er leder"].flatMap((q) => { const one = c("fane", { titel: q }, "faner", box.id); return [one, c("broedtekst", { tekst: doc(pick(FILLER)(a.subject)) }, "indhold", one.id)]; })]; },
  ];
  const chosen = some(extras, 3);
  blocks.push(...chosen[0](), c("broedtekst", { tekst: doc(h("Det begynder i det små"), texts[2], texts[3]) }), ...chosen[1]());
  if (a.genre === "guide") blocks.push(c("raadliste", { overskrift: "Seks råd", raad: ["Skriv ned, hvad der sker nu", "Spørg to kolleger", "Foreslå én ændring", "Aftal en prøveperiode", "Mål det, I kan mærke", "Tag det op igen"].map((titel) => ({ titel, tekst: "Hold det kort, og sæt en dato på." })) }));
  if (a.genre === "interview" || a.genre === "brevkasse") blocks.push(c("spoergsmaal", { svar: [{ spoergsmaal: "Hvornår blev det et problem?", svar: "Da vi holdt op med at grine af det." }, { spoergsmaal: "Hvad ville du gøre anderledes?", svar: "Jeg ville have spurgt tidligere og lyttet længere." }] }));
  blocks.push(c("broedtekst", { tekst: doc(h("Hvad sker der nu?"), texts[4], texts[5]) }), ...chosen[2]());
  blocks.push(c("skribentboks", { skribenter: a.fields.skribenter }, "efter"), c("relaterede", { overskrift: "Læs videre", artikler: near.map((b) => ({ side: b.id })) }, "efter"));
  await finish(a.slug, blocks);
  if (published && published % 84 === 0) console.log(`${published} published after ${Math.round((Date.now() - started) / 1000)}s`);
}

const latest = [...articles].sort((a, b) => b.fields.dato.localeCompare(a.fields.dato));
const refs = (list) => list.map(({ id }) => ({ side: id }));
for (const [key, [name, intro, farve]] of Object.entries(SECTIONS)) {
  const own = latest.filter((a) => a.key === key);
  await finish(`/${key}`, [
    c("sektionshoved", { overskrift: name, tekst: intro }, "top"), c("tophistorie", { side: own[0].id, farve: farve === "papir" ? "groen" : farve }, "top"),
    c("seneste", { overskrift: "Seneste", sektion: pageBySlug.get(`/${key}`).id, antal: 9, visning: "kort" }),
    c("kampagneboks", { kampagne: ads[n++ % 2] }), c("teaserraekke", { overskrift: "Redaktionen anbefaler", artikler: refs(own.slice(12, 16)), stoerrelse: "lille" }),
    c("seneste", { overskrift: "Mere fra sektionen", sektion: pageBySlug.get(`/${key}`).id, antal: 24, visning: "overskrifter" }),
  ]);
}
await draft("/udgaver", "Alle udgaver", "side", { menutitel: "Udgaver", sortering: 90 });
await finish("/udgaver", [c("udgavearkiv", {})]);
for (const issue of issues) {
  await draft(issue.slug, issue.name, "udgave", { udgave: issue.id });
  await finish(issue.slug, [c("udgavevisning", { udgave: issue.id }), c("kampagneboks", { kampagne: ads[0] })]);
}
const plain = [
  ["/om", "Om Mellemregning", "Magasinet udgives af Forvalterkredsen, et opdigtet fagforbund.", [c("broedtekst", { tekst: doc("Mellemregning er lavet for at prøve et CMS af. Alt indhold er opdigtet, og ligheder med rigtige personer er tilfældige.") }), c("skribentliste", { overskrift: "Redaktionen" })]],
  ["/om/kontakt", "Kontakt redaktionen", "Vi læser alt og svarer på det meste.", [c("broedtekst", { tekst: doc("Skriv til redaktion@mellemregning.example.") })]],
  ["/om/debatregler", "Sådan skriver du debat", "Hold dig under 3.000 tegn, og skriv under med navn.", [c("raadliste", { raad: [{ titel: "Én pointe" }, { titel: "Et eksempel" }, { titel: "Et forslag" }] })]],
  ["/om/arrangementer", "Arrangementer", "Vinterens program.", [c("tabel", { raekker: [{ a: "Dato", b: "Emne", c: "By" }, { a: "14. januar", b: "Løn", c: "Aarhus" }, { a: "28. januar", b: "Jura", c: "Odense" }] })]],
  ["/om/loenberegner", "Lønberegneren", "Kommer i det nye år.", [c("nyhedsbrev", { overskrift: "Få besked", knap: "Tilmeld" })]],
  ["/emner", "Emner", "Find artikler på tværs af sektionerne.", [c("emneliste", {}), c("soegefelt", { overskrift: "Søg" })]],
];
for (const [slug, title, manchet] of plain) await draft(slug, title, "side", { manchet });
for (const [slug, , , components] of plain) await finish(slug, components);

const link = (slug, tekst, fremhaev = false) => ({ tekst, side: pageBySlug.get(slug).id, fremhaev });
await item("menu", "Hovedmenu", { punkter: [...Object.entries(SECTIONS).map(([key, [name]]) => link(`/${key}`, name)), link("/udgaver", "Udgaver", true)] });
const menus = [
  await item("menu", "Sektioner", { punkter: Object.entries(SECTIONS).map(([key, [name]]) => link(`/${key}`, name)) }),
  await item("menu", "Om magasinet", { punkter: plain.slice(0, 4).map(([slug, title]) => link(slug, title)) }),
];
await item("sidefod", "Sidefod", { kolofon: doc("Mellemregning er medlemsmagasinet fra Forvalterkredsen. Alt er opdigtet."), redaktoer: "Carla Nørremose", mail: "redaktion@mellemregning.example", menuer: menus });

const front = latest.slice(0, 40);
const debate = (a) => a.key === "debat";
await finish("/", [
  c("tophistorie", { side: front.find((a) => !debate(a)).id, farve: "blaek" }, "top"),
  c("teaserraekke", { artikler: refs(front.filter((a) => !debate(a)).slice(1, 4)), stoerrelse: "stor" }, "top"),
  c("seneste", { overskrift: "Seneste nyt", antal: 9, visning: "overskrifter" }),
  c("temabaand", { overskrift: "Tema: Når reglerne møder hverdagen", tekst: "Fire historier om det, der sker mellem paragrafferne.", farve: "gul", artikler: refs(latest.filter((a) => a.key === "jura").slice(1, 5)) }),
  c("debatliste", { overskrift: "Debat", antal: 6 }), c("udgavevisning", { udgave: issues.at(-1).id, tekst: "Det nyeste nummer er på gaden." }),
  c("seneste", { overskrift: "Karriere", sektion: pageBySlug.get("/karriere").id, antal: 4, visning: "kort" }),
  c("kampagneboks", { kampagne: ads[0] }), c("emneliste", { overskrift: "Emner" }),
  c("nyhedsbrev", { overskrift: "Mellemregning i din indbakke", tekst: "Hver torsdag. Ingen fyld.", knap: "Tilmeld" }),
], { title: "Forside" });
console.log(`done: ${published} pages published in ${Math.round((Date.now() - started) / 1000)}s`);
