// The content model of Mellemregning, a made-up union magazine. Writes it in the format that
// `baddiecore push` reads. JSON is valid YAML, so no YAML library is needed.
// Usage: node pilot/cms/model.mjs [directory]
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const out = process.argv[2] ?? new URL("./content", import.meta.url).pathname;

const field = (kind) => (name, label, more) => ({ name, label, kind, required: false, ...more });
const [text, area, url, media, file, bool, number, date, page] = [
  "text", "textarea", "url", "media", "file", "boolean", "number", "date", "page",
].map(field);
const must = { required: true };
const rich = (name, label, features, more) => field("richtext")(name, label, { richtext: { features, icons: [] }, ...more });
const inline = ["bold", "italic", "link"];
const simple = [...inline, "bullet_list", "ordered_list"];
const prose = [...simple, "underline", "heading", "blockquote"];
const select = (name, label, options, more) =>
  field("select")(name, label, { options: Object.entries(options).map(([value, label]) => ({ value, label })), ...more });
const group = (name, label, fields, more) => field("group")(name, label, { fields, ...more });
const item = (name, label, types, more) => field("item")(name, label, { item_types: [types].flat(), ...more });
const items = (name, label, types, more) => field("items")(name, label, { item_types: [types].flat(), ...more });

const colors = { papir: "Papir", groen: "Grøn", gul: "Gul", blaek: "Blæk" };

// Shared items ---------------------------------------------------------------------------------
const itemTypes = [
  ["skribent", "Skribent", "Journalister, fotografer og gæsteskribenter", [
    text("titel", "Titel", must), media("foto", "Portræt"), rich("bio", "Om skribenten", inline),
    text("mail", "E-mail"), bool("ekstern", "Ekstern bidragyder"),
  ]],
  ["emne", "Emne", "Emneord, der går på tværs af sektioner", [
    area("beskrivelse", "Beskrivelse"), bool("fremhaevet", "Vis i emnelister"),
  ]],
  ["serie", "Serie", "Artikler, der hører sammen", [
    area("beskrivelse", "Beskrivelse", must), media("billede", "Billede"),
  ]],
  ["udgave", "Udgave", "Et nummer af magasinet", [
    number("nummer", "Nummer", must), number("aar", "Årgang", must), date("dato", "Udkommer", must),
    text("tema", "Tema"), media("forside", "Forside"), file("pdf", "Magasinet som PDF"),
  ]],
  ["faktaboks", "Delt faktaboks", "Fakta, som flere artikler viser", [
    rich("tekst", "Tekst", simple, must), text("kilde", "Kilde"), date("opdateret", "Opdateret"),
  ]],
  ["kampagne", "Kampagne", "Egne annoncer, der vises flere steder", [
    text("overskrift", "Overskrift", must), area("tekst", "Tekst"), text("knap", "Knaptekst"),
    url("link", "Link"), media("billede", "Billede"), select("farve", "Farve", colors),
  ]],
  ["menu", "Menu", "Sidens menuer", [
    group("punkter", "Menupunkter", [
      text("tekst", "Tekst", must), page("side", "Side"), url("link", "Link, hvis det ikke er en side"),
      bool("fremhaev", "Fremhæv"),
    ]),
  ]],
  ["sidefod", "Sidefod", "Nederst på alle sider", [
    rich("kolofon", "Kolofon", inline), text("redaktoer", "Ansvarshavende redaktør"),
    text("mail", "Redaktionens e-mail"), items("menuer", "Menuer", "menu"),
  ]],
];

// Component types --------------------------------------------------------------------------------
const heading = text("overskrift", "Overskrift");
const pages = (more) => group("artikler", "Artikler", [
  page("side", "Artikel", must), text("anden_overskrift", "Anden overskrift her"),
], more);
const T = (id, name, description, fields, regions) => ({
  id, name, description, renderer: "external", fields,
  ...(regions && { regions: regions.map(([name, allowed_component_types, max_components = 20]) => ({ name, allowed_component_types, max_components })) }),
});

const body = [
  T("broedtekst", "Brødtekst", "Almindelig artikeltekst", [rich("tekst", "Tekst", prose, must)]),
  T("mellemrubrik", "Mellemrubrik", "Overskrift mellem afsnit", [text("tekst", "Tekst", must)]),
  T("billede", "Billede", "Et billede med billedtekst", [
    media("billede", "Billede", must), area("billedtekst", "Billedtekst"), text("fotograf", "Foto"),
    select("bredde", "Bredde", { tekst: "Som teksten", bred: "Bred", fuld: "Fuld bredde" }),
  ]),
  T("galleri", "Billedgalleri", "Flere billeder at bladre i", [heading, group("billeder", "Billeder", [
    media("billede", "Billede", must), area("billedtekst", "Billedtekst"), text("fotograf", "Foto"),
  ], must)]),
  T("citat", "Citat", "Fremhævet citat", [
    area("citat", "Citat", must), text("navn", "Hvem siger det"), text("titel", "Titel"),
  ]),
  T("portraetcitat", "Citat med portræt", "Citat ved siden af et billede", [
    area("citat", "Citat", must), text("navn", "Hvem siger det", must), text("titel", "Titel"), media("foto", "Portræt"),
  ]),
  T("fakta", "Faktaboks", "Fakta, der kun hører til denne artikel", [
    text("overskrift", "Overskrift", must), rich("tekst", "Tekst", simple), select("farve", "Farve", colors),
  ]),
  T("delt-fakta", "Delt faktaboks", "Viser en faktaboks fra Shared content", [item("faktaboks", "Faktaboks", "faktaboks", must)]),
  T("noegletal", "Nøgletal", "Store tal med forklaring", [heading, group("tal", "Tal", [
    text("tal", "Tal", must), text("forklaring", "Forklaring", must),
  ], must), text("kilde", "Kilde")]),
  T("tabel", "Tabel", "Op til fire kolonner", [heading, group("raekker", "Rækker", [
    text("a", "Kolonne 1", must), text("b", "Kolonne 2"), text("c", "Kolonne 3"), text("d", "Kolonne 4"),
  ], must), text("kilde", "Kilde")]),
  T("tidslinje", "Tidslinje", "Forløb i punkter", [heading, group("punkter", "Punkter", [
    text("tid", "Tidspunkt", must), text("titel", "Titel", must), area("tekst", "Tekst"),
  ], must)]),
  T("raadliste", "Råd i punkter", "Nummererede råd", [heading, group("raad", "Råd", [
    text("titel", "Råd", must), area("tekst", "Uddybning"),
  ], must)]),
  T("spoergsmaal", "Spørgsmål og svar", "Interview eller brevkasse", [heading, group("svar", "Spørgsmål", [
    text("spoergsmaal", "Spørgsmål", must), area("svar", "Svar", must),
  ], must)]),
  T("laes-ogsaa", "Læs også", "Henvisning til én artikel", [page("side", "Artikel", must), text("etiket", "Etiket")]),
  T("relaterede", "Relaterede artikler", "Håndplukkede artikler", [heading, pages(must)]),
  T("download", "Hent PDF", "Et dokument at hente", [text("titel", "Titel", must), area("tekst", "Tekst"), file("fil", "PDF", must)]),
  T("video", "Video", "Video fra en ekstern tjeneste", [url("link", "Link til videoen", must), text("billedtekst", "Billedtekst"), media("stillbillede", "Stillbillede")]),
  T("lyd", "Lyd", "Podcast eller oplæst artikel", [text("titel", "Titel", must), url("link", "Link til lyden", must), text("varighed", "Varighed")]),
  T("skribentboks", "Om skribenten", "Portræt og bio fra Shared content", [items("skribenter", "Skribenter", "skribent", must)]),
  T("rettelse", "Rettelse", "Redaktionens rettelse af en udgivet artikel", [date("dato", "Rettet den", must), area("tekst", "Hvad er rettet", must)]),
];
const bodyIds = body.map(({ id }) => id);

const layout = [
  T("harmonika-punkt", "Harmonikapunkt", "Et punkt, der foldes ud", [text("titel", "Titel", must)], [["indhold", bodyIds]]),
  T("harmonika", "Harmonika", "Punkter, der foldes ud", [heading], [["punkter", ["harmonika-punkt"]]]),
  T("fane", "Fane", "En fane med valgfrit indhold", [text("titel", "Titel", must)], [["indhold", bodyIds]]),
  T("faner", "Faner", "Indhold i faner", [heading], [["faner", ["fane"], 6]]),
  T("to-spalter", "To spalter", "Indhold ved siden af hinanden", [
    select("fordeling", "Fordeling", { lige: "Lige brede", venstre: "Bredest til venstre", hoejre: "Bredest til højre" }),
  ], [["venstre", bodyIds, 10], ["hoejre", bodyIds, 10]]),
];

const lists = [
  T("tophistorie", "Tophistorie", "Forsidens største historie", [
    page("side", "Artikel", must), text("anden_overskrift", "Anden overskrift her"),
    area("anden_manchet", "Anden manchet her"), select("farve", "Farve", colors),
  ]),
  T("teaserraekke", "Teaserrække", "Håndplukkede artikler på række", [heading, pages(must), select("stoerrelse", "Størrelse", { stor: "Store billeder", lille: "Små billeder", tekst: "Kun tekst" })]),
  T("seneste", "Automatisk artikelliste", "Nyeste artikler efter sektion, emne eller serie", [
    heading, page("sektion", "Kun fra sektion"), item("emne", "Kun med emne", "emne"), item("serie", "Kun fra serie", "serie"),
    number("antal", "Antal", must), select("visning", "Visning", { kort: "Kort", liste: "Liste", overskrifter: "Kun overskrifter" }),
  ]),
  T("temabaand", "Temabånd", "Et tema på farvet baggrund", [
    text("overskrift", "Overskrift", must), area("tekst", "Tekst"), select("farve", "Farve", colors), pages(must),
  ]),
  T("debatliste", "Debat", "Nyeste debatindlæg med portræt", [heading, number("antal", "Antal", must)]),
  T("udgavevisning", "Udgave", "Forside og indhold af et nummer", [item("udgave", "Udgave", "udgave", must), area("tekst", "Tekst")]),
  T("udgavearkiv", "Udgavearkiv", "Alle numre, nyeste først", [heading]),
  T("kampagneboks", "Kampagne", "Viser en kampagne fra Shared content", [item("kampagne", "Kampagne", "kampagne", must)]),
  T("emneliste", "Emner", "Links til emner", [heading, items("emner", "Emner", "emne")]),
  T("skribentliste", "Skribenter", "Redaktionen eller udvalgte skribenter", [heading, items("skribenter", "Skribenter. Tom viser alle", "skribent")]),
  T("linkliste", "Linkliste", "Links med tekst", [heading, group("links", "Links", [
    text("tekst", "Tekst", must), page("side", "Side"), url("link", "Eksternt link"),
  ], must)]),
  T("nyhedsbrev", "Nyhedsbrev", "Tilmelding til nyhedsbrevet", [text("overskrift", "Overskrift", must), area("tekst", "Tekst"), text("knap", "Knaptekst", must)]),
  T("soegefelt", "Søgefelt", "Søgning i alle artikler", [heading, text("pladsholder", "Hjælpetekst i feltet")]),
  T("sektionshoved", "Sektionshoved", "Titel og introduktion", [text("overskrift", "Overskrift", must), area("tekst", "Introduktion")]),
];
const componentTypes = [...body, ...layout, ...lists];
const listIds = lists.map(({ id }) => id);
const layoutIds = ["harmonika", "faner", "to-spalter"];

// Templates ----------------------------------------------------------------------------------------
const nav = [text("menutitel", "Titel i menuer"), number("sortering", "Rækkefølge i menuer"), bool("skjul_i_menu", "Skjul i menuer")];
const region = (name, allowed_component_types, max_components) => ({ name, allowed_component_types, max_components });
const templates = [
  { id: "forside", name: "Forside", description: "Magasinets forside", regions: [
    region("top", ["tophistorie", "teaserraekke"], 3), region("indhold", [...listIds, "citat"], 30),
  ] },
  { id: "artikel", name: "Artikel", description: "Alle journalistiske artikler", regions: [
    region("indhold", [...bodyIds, ...layoutIds, "kampagneboks", "nyhedsbrev"], 80),
    region("efter", ["relaterede", "seneste", "kampagneboks", "nyhedsbrev", "skribentboks", "emneliste"], 8),
  ], fields: [
    select("genre", "Genre", { nyhed: "Nyhed", reportage: "Reportage", interview: "Interview", portraet: "Portræt", analyse: "Analyse", guide: "Guide", debat: "Debat", klumme: "Klumme", brevkasse: "Brevkasse" }, must),
    area("manchet", "Manchet", must), date("dato", "Dato", must), date("opdateret", "Opdateret"),
    media("billede", "Topbillede og teaserbillede"), text("fotograf", "Foto"),
    items("skribenter", "Skribenter", "skribent"), items("emner", "Emner", "emne"),
    item("serie", "Serie", "serie"), item("udgave", "Udgave", "udgave"), number("side_i_udgave", "Side i udgaven"),
    number("laesetid", "Læsetid i minutter"),
  ] },
  { id: "sektion", name: "Sektion", description: "Forside for en sektion", regions: [
    region("top", ["sektionshoved", "tophistorie", "teaserraekke"], 4), region("indhold", [...listIds, "citat"], 20),
  ], fields: [...nav, select("farve", "Sektionens farve", colors)] },
  { id: "udgave", name: "Udgave", description: "Side for et nummer af magasinet", regions: [
    region("indhold", [...listIds, "broedtekst", "citat", "download"], 20),
  ], fields: [item("udgave", "Udgave", "udgave", must)] },
  { id: "side", name: "Almindelig side", description: "Om os, kontakt, søgning og lignende", regions: [
    region("indhold", [...bodyIds, ...layoutIds, ...listIds], 40),
  ], fields: [area("manchet", "Manchet"), ...nav] },
];

const write = (folder, kind, list) => {
  mkdirSync(join(out, folder), { recursive: true });
  for (const data of list)
    writeFileSync(join(out, folder, `${data.id}.yaml`), JSON.stringify({ schema_version: 2, kind, data }, null, 2) + "\n");
};
write("item-types", "item_type", itemTypes.map(([id, name, description, fields]) => ({ id, name, description, fields })));
write("component-types", "component_type", componentTypes);
write("templates", "template", templates);
console.log(`${itemTypes.length} item types, ${componentTypes.length} component types, ${templates.length} templates → ${out}`);
