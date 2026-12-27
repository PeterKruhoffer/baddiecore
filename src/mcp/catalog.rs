//! What an agent reads before it calls anything: the server's instructions, and each tool's
//! description, arguments and who may use it. `tests/mcp-tools.json` holds the same list as it
//! is sent.
use serde_json::{Map, Value, json};

use crate::{ApiError, Result};

pub(super) const INSTRUCTIONS: &str = "Baddiecore is a CMS. One server is one website: a tree of pages, each built from a template and holding components, which are instances of component types. Shared items, such as teachers or a footer, are content that several pages use by ID; publishing one changes all of them. Every change you make is a draft. Nothing reaches the live site until a person approves it, so finish page work with submit_for_review when the user wants it published. Start with get_site to find pages, and call get_schema before writing fields.";

/// Who may see and call a tool. Every tool must say, so none is open by omission.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Needs {
    Read,
    Write,
    Admin,
}

pub(super) struct Tool {
    pub(super) name: &'static str,
    title: &'static str,
    pub(super) needs: Needs,
    /// Whether it can replace existing draft content, which has no undo.
    overwrites: bool,
    description: &'static str,
    /// The arguments' JSON Schema properties, and the names of required ones.
    properties: fn() -> Value,
    required: &'static [&'static str],
}

const MESSAGE_ARGUMENT: &str =
    "What the reviewer should know, such as what changed and why. Shown beside the submission.";
const PAGE_ARGUMENT: &str = "The page's path, such as /about, or its ID.";
const REVISION_ARGUMENT: &str =
    "The page revision you read. The call fails if someone saved since.";
const FIELDS_ARGUMENT: &str =
    "Values by field name. get_schema lists the fields and the value each kind takes.";

fn page_argument() -> Value {
    json!({"page": {"type": "string", "description": PAGE_ARGUMENT}})
}

fn field_definitions(purpose: &str) -> Value {
    json!({
        "type": "array",
        "description": purpose,
        "items": {
            "type": "object",
            "properties": {
                "name": {"type": "string", "description": "Key in the stored values, such as reading_time."},
                "label": {"type": "string", "description": "What editors see."},
                "kind": {"type": "string", "enum": ["text", "textarea", "url", "richtext", "media", "file", "boolean", "number", "date", "select", "page", "pages", "group", "item", "items"]},
                "required": {"type": "boolean"},
                "options": {"type": "array", "description": "The choices of a select field.", "items": {"type": "object", "properties": {"value": {"type": "string"}, "label": {"type": "string"}}, "required": ["value", "label"]}},
                "fields": {"type": "array", "description": "The fields of each entry in a group field. Same shape; groups cannot nest.", "items": {"type": "object"}},
                "item_types": {"type": "array", "description": "The item type IDs an item or items field accepts.", "items": {"type": "string"}},
                "templates": {"type": "array", "description": "The template IDs of the pages that the admin offers for a page or pages field. Omit to offer every page.", "items": {"type": "string"}},
                "display_size": {"type": "object", "description": "How large a media field's image is shown, in CSS pixels. With a height, browsers crop the image to that shape. Omit to show it as large as it fits.", "properties": {"width": {"type": "integer", "minimum": 1}, "height": {"type": "integer", "minimum": 1}}, "required": ["width"]},
                "default": {"description": "What the admin fills in when an editor creates something with this field: a value of the field's kind, or today on a date field. Only for text, textarea, url, boolean, number, date and select. Tools do not fill it in."},
                "richtext": {"type": "object", "description": "Limits a richtext field: {features, icons}. Omit to allow all formatting."}
            },
            "required": ["name", "label", "kind", "required"]
        }
    })
}

fn region_definitions(description: &str) -> Value {
    json!({
        "type": "array",
        "description": description,
        "items": {
            "type": "object",
            "properties": {
                "name": {"type": "string", "description": "Such as main."},
                "allowed_component_types": {"type": "array", "items": {"type": "string"}, "description": "Component type IDs."},
                "max_components": {"type": "integer", "minimum": 1}
            },
            "required": ["name", "allowed_component_types", "max_components"]
        }
    })
}

pub(super) const TOOLS: [Tool; 18] = [
    Tool {
        name: "get_site",
        title: "List pages",
        needs: Needs::Read,
        overwrites: false,
        description: "Lists every page you can edit, with its path, template, audience and status, plus your role and the paths you may edit. Use it to find a page or learn how the site is organised. It leaves out page content; use get_page for one page and search to find text.",
        properties: || json!({}),
        required: &[],
    },
    Tool {
        name: "get_page",
        title: "Read page",
        needs: Needs::Read,
        overwrites: false,
        description: "Reads one page's current draft: its components, page fields, SEO, aliases and revision, and its latest review with any feedback. The draft can be newer than the live page. Pass the revision back when you save.",
        properties: page_argument,
        required: &["page"],
    },
    Tool {
        name: "search",
        title: "Search content",
        needs: Needs::Read,
        overwrites: false,
        description: "Finds draft pages, components and shared items that contain every word of the query, ignoring case. Returns page and component IDs, or item IDs, with a snippet, at most 50.",
        properties: || json!({"query": {"type": "string", "description": "Words to find, such as opening hours."}}),
        required: &["query"],
    },
    Tool {
        name: "get_schema",
        title: "Read templates, component types and item types",
        needs: Needs::Read,
        overwrites: false,
        description: "Returns templates (the regions of a page, which component types each allows, and its page fields), component types (the fields of a component, and its own regions when other components can go inside it) and item types (the fields of a shared item), with the value each field kind takes. Call it before writing fields or components, and before changing a definition, for its revision.",
        properties: || json!({"template_id": {"type": "string", "description": "Return only this template and the component types it allows, directly or inside other components, with every item type. Omit for everything."}}),
        required: &[],
    },
    Tool {
        name: "list_media",
        title: "List images and PDFs",
        needs: Needs::Read,
        overwrites: false,
        description: "Lists uploaded images and PDFs, newest first, at most 50. Use an image's id as the value of a media field or as seo.image, and a PDF's id as the value of a file field. To link to either from rich text or a url field, use its path. audience says who may open a file; only a PDF can be for members. Files are uploaded in the admin, not here.",
        properties: || {
            json!({
                "query": {"type": "string", "description": "Keep files whose filename, alt text or folder contains this. Omit for the newest."},
                "kind": {"type": "string", "enum": ["media", "file"], "description": "Keep only what this kind of field accepts: media for images, file for PDFs. Omit for both."}
            })
        },
        required: &[],
    },
    Tool {
        name: "list_items",
        title: "List shared items",
        needs: Needs::Read,
        overwrites: false,
        description: "Lists shared items by name with their type and status, at most 50. Use an item's id as the value of an item field, or in the list of an items field.",
        properties: || {
            json!({
                "type_id": {"type": "string", "description": "Keep items of this type, from get_schema."},
                "query": {"type": "string", "description": "Keep items whose name contains this."}
            })
        },
        required: &[],
    },
    Tool {
        name: "get_item",
        title: "Read shared item",
        needs: Needs::Read,
        overwrites: false,
        description: "Reads one shared item's current draft and revision, its latest review with any feedback, and the live pages that show it, which publishing it would change.",
        properties: || json!({"id": {"type": "string", "description": "From list_items."}}),
        required: &["id"],
    },
    Tool {
        name: "get_history",
        title: "Read page history",
        needs: Needs::Read,
        overwrites: false,
        description: "Lists a page's publications, review submissions and review decisions with feedback, newest first. Draft saves are not recorded.",
        properties: page_argument,
        required: &["page"],
    },
    Tool {
        name: "create_page",
        title: "Create page",
        needs: Needs::Write,
        overwrites: false,
        description: "Creates a draft page without components and returns its ID and revision. It starts with the audience of the nearest page above it, so it can be for members only. Add content with save_page.",
        properties: || {
            json!({
                "title": {"type": "string"},
                "slug": {"type": "string", "description": "Full path, such as /news/summer-party: letters, digits, - and _ in each segment."},
                "template_id": {"type": "string", "description": "From get_schema."},
                "fields": {"type": "object", "description": "Page fields by name. Needed when the template has required page fields."}
            })
        },
        required: &["title", "slug", "template_id"],
    },
    Tool {
        name: "save_page",
        title: "Save page draft",
        needs: Needs::Write,
        overwrites: true,
        description: "Replaces a page's whole draft. Use it to add, remove, move, reorder or hide components, or to change the title, path, aliases, template or SEO. Start from get_page and send everything back, changed or not; what you leave out of components, fields or aliases is removed. Changing slug also moves all pages below it. To change only field values, use set_fields.",
        properties: || {
            json!({
                "id": {"type": "string", "description": "The page's ID, from get_page."},
                "revision": {"type": "integer", "description": REVISION_ARGUMENT},
                "title": {"type": "string"},
                "slug": {"type": "string", "description": "The page's path, such as /about."},
                "aliases": {"type": "array", "items": {"type": "string"}, "description": "Other paths that redirect to this page."},
                "template_id": {"type": "string"},
                "components": {
                    "type": "array",
                    "description": "All components in one flat list, in display order within each region. One inside another component names it in parent.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "id": {"type": "string", "description": "Keep an existing component's ID. For a new component, any text unique on the page, such as faq-1."},
                            "type_id": {"type": "string"},
                            "region": {"type": "string", "description": "A region that allows the component type: one of the template's, or with parent, one of the parent's component type."},
                            "parent": {"type": "string", "description": "The ID of the component this one is inside. Omit for a component placed directly on the page. At most 5 levels."},
                            "fields": {"type": "object", "description": FIELDS_ARGUMENT},
                            "hidden": {"type": "boolean", "description": "Keeps the component, and everything inside it, in the draft but out of publication."},
                            "shown_to": {"type": ["string", "object", "null"], "description": "Who sees the component: \"guests\" for visitors who are not signed in, \"members\", or {\"groups\": [\"students\"]} with IDs of member_groups from get_site. Null is everyone. Omit to keep what it has. Change it only when the user asks."},
                            "version_of": {"type": ["string", "null"], "description": "Makes the component another version of the one with this ID, in the same region. A visitor gets only the first version, in list order, that is shown to them."}
                        },
                        "required": ["id", "type_id", "region", "fields"]
                    }
                },
                "seo": {
                    "type": "object",
                    "properties": {
                        "title": {"type": "string", "description": "Empty uses the page title."},
                        "description": {"type": "string"},
                        "image": {"type": ["string", "null"], "description": "A media ID."}
                    }
                },
                "fields": {"type": "object", "description": "Page fields. Values as in components."},
                "audience": {"type": ["string", "object"], "description": "Who may read the page once it is published: \"public\", \"members\" for everyone who is signed in, or {\"groups\": [\"students\"]} with IDs of member_groups from get_site. Omit to keep what it has. Change it only when the user asks."},
                "published_revision": {"type": ["integer", "null"], "description": "Accepted so a page from get_page can be sent back. The server keeps its own value."}
            })
        },
        required: &[
            "id",
            "revision",
            "title",
            "slug",
            "aliases",
            "template_id",
            "components",
            "seo",
            "fields",
        ],
    },
    Tool {
        name: "set_fields",
        title: "Change field values",
        needs: Needs::Write,
        overwrites: true,
        description: "Changes some field values of one component, or the page's own fields, and leaves the rest of the draft as it is. Use it for text edits, swapping an image or changing a link. Returns the new revision, which the next save of this page needs.",
        properties: || {
            json!({
                "page": {"type": "string", "description": PAGE_ARGUMENT},
                "revision": {"type": "integer", "description": REVISION_ARGUMENT},
                "component_id": {"type": ["string", "null"], "description": "The component to change. Null changes the page's own fields."},
                "fields": {"type": "object", "description": "Only the fields to change, such as {\"title\": \"Opening hours\"}. Null clears a field. A group field's list is replaced whole."}
            })
        },
        required: &["page", "revision", "component_id", "fields"],
    },
    Tool {
        name: "save_item",
        title: "Save shared item draft",
        needs: Needs::Write,
        overwrites: true,
        description: "Creates a shared item, or replaces the whole draft of one. To change an item, start from get_item and send every field back; what you leave out of fields is removed. Live pages keep showing the published version until a person approves the draft.",
        properties: || {
            json!({
                "id": {"type": "string", "description": "The item to change. Omit to create one."},
                "revision": {"type": "integer", "description": "The item revision you read. Needed with id. The call fails if someone saved since."},
                "type_id": {"type": "string", "description": "From get_schema. An item cannot change type."},
                "name": {"type": "string", "description": "What editors pick the item by."},
                "fields": {"type": "object", "description": FIELDS_ARGUMENT}
            })
        },
        required: &["type_id", "name", "fields"],
    },
    Tool {
        name: "submit_item_for_review",
        title: "Submit shared item for review",
        needs: Needs::Write,
        overwrites: false,
        description: "Sends a shared item's saved draft to a reviewer. Approval changes every live page that uses the item at once. It replaces the item's earlier submission. Submit when the user asks for it or has asked to publish.",
        properties: || {
            json!({
                "id": {"type": "string", "description": "From list_items."},
                "revision": {"type": "integer", "description": "The item revision you read. The call fails if someone saved since."},
                "message": {"type": "string", "description": MESSAGE_ARGUMENT}
            })
        },
        required: &["id", "revision"],
    },
    Tool {
        name: "preview_link",
        title: "Get preview link",
        needs: Needs::Write,
        overwrites: false,
        description: "Returns a link that shows the page's saved draft in the site's own frontend, for the user to open. It works for one hour and needs no sign-in, so share it only with the user. url is null when the server has no frontend configured.",
        properties: page_argument,
        required: &["page"],
    },
    Tool {
        name: "submit_for_review",
        title: "Submit for review",
        needs: Needs::Write,
        overwrites: false,
        description: "Sends the page's saved draft to a reviewer, who publishes it or requests changes. It replaces the page's earlier submission, and a later save means submitting again. Submit when the user asks for it or has asked to publish.",
        properties: || {
            json!({
                "page": {"type": "string", "description": PAGE_ARGUMENT},
                "revision": {"type": "integer", "description": REVISION_ARGUMENT},
                "publish_at": {"type": "string", "description": "When approval should put it live, with a time zone, such as 2026-12-31T09:00:00+01:00. Omit to go live on approval."},
                "unpublish_at": {"type": "string", "description": "When the live page should go offline by itself, its expiry, with a time zone. It applies once a reviewer approves. Omit to keep the expiry the page has, if any."},
                "message": {"type": "string", "description": MESSAGE_ARGUMENT}
            })
        },
        required: &["page", "revision"],
    },
    Tool {
        name: "save_component_type",
        title: "Save component type",
        needs: Needs::Admin,
        overwrites: true,
        description: "Creates a component type or replaces its definition. Fails, naming the problem, if an existing draft would become invalid; call with dry_run first when pages use it. A new component type can be placed on pages once a region of a template or another component type allows it.",
        properties: || {
            json!({
                "id": {"type": "string", "description": "For a component type the frontend renders, the ID its code looks up, such as ProductPromo. Omit to have one made."},
                "revision": {"type": "string", "description": "From get_schema, to replace a component type. Omit to create one."},
                "name": {"type": "string"},
                "description": {"type": "string", "description": "Tells editors when to use it. May be empty."},
                "renderer": {"type": "string", "enum": ["external", "hero", "text", "callout", "cards"], "description": "external for a component type the site's own frontend renders. The others use Baddiecore's built-in rendering."},
                "fields": field_definitions("All fields of a component of this type, in editing order."),
                "regions": region_definitions("Places inside a component of this type for other components, such as the content of a tab. Usually empty. Add one only when the site's own frontend renders it."),
                "dry_run": {"type": "boolean", "description": "true checks the change and saves nothing. Default false."}
            })
        },
        required: &["name", "description", "renderer", "fields", "regions"],
    },
    Tool {
        name: "save_template",
        title: "Save template",
        needs: Needs::Admin,
        overwrites: true,
        description: "Creates a template or replaces its definition. Fails, naming the problem, if an existing draft would become invalid, such as after adding a required page field; call with dry_run first when pages use it. Published pages keep the version they were published with.",
        properties: || {
            json!({
                "id": {"type": "string", "description": "The template to replace. Omit when creating to have one made."},
                "revision": {"type": "string", "description": "From get_schema, to replace a template. Omit to create one."},
                "name": {"type": "string"},
                "description": {"type": "string", "description": "May be empty."},
                "regions": region_definitions("The places on the page for components."),
                "fields": field_definitions("Fields on the page itself, such as a date or category, that listings filter and sort by. Names use lowercase letters, digits and _."),
                "newest_first": {"type": "boolean", "description": "true lists the pages below a page of this template by date in the admin, newest first. Default false."},
                "dry_run": {"type": "boolean", "description": "true checks the change and saves nothing. Default false."}
            })
        },
        required: &["name", "description", "regions", "fields"],
    },
    Tool {
        name: "save_item_type",
        title: "Save item type",
        needs: Needs::Admin,
        overwrites: true,
        description: "Creates a type of shared item, such as teacher or category, or replaces its definition. Fails, naming the problem, if an existing item draft would become invalid; call with dry_run first when items use it. Editors can choose items of the type once an item or items field accepts it.",
        properties: || {
            json!({
                "id": {"type": "string", "description": "The type to replace. Omit when creating to have one made from the name."},
                "revision": {"type": "string", "description": "From get_schema, to replace a type. Omit to create one."},
                "name": {"type": "string"},
                "description": {"type": "string", "description": "May be empty."},
                "fields": field_definitions("All fields of an item of this type, in editing order. The item's name is not one of them."),
                "dry_run": {"type": "boolean", "description": "true checks the change and saves nothing. Default false."}
            })
        },
        required: &["name", "description", "fields"],
    },
];

impl Tool {
    pub(super) fn definition(&self) -> Value {
        json!({
            "name": self.name,
            "title": self.title,
            "description": self.description,
            "inputSchema": {
                "type": "object",
                "properties": (self.properties)(),
                "required": self.required,
                "additionalProperties": false,
            },
            "annotations": {
                "readOnlyHint": self.needs == Needs::Read,
                "destructiveHint": self.overwrites,
                "openWorldHint": false,
            },
        })
    }

    /// Names unknown and missing arguments. A typo would otherwise be ignored,
    /// and an omitted list would be saved as an empty one.
    pub(super) fn check(&self, arguments: &Map<String, Value>) -> Result<()> {
        let properties = (self.properties)();
        let unknown: Vec<&str> = arguments
            .keys()
            .filter(|name| properties.get(name.as_str()).is_none())
            .map(String::as_str)
            .collect();
        let missing: Vec<&str> = self
            .required
            .iter()
            .filter(|name| !arguments.contains_key(**name))
            .copied()
            .collect();
        let mut problems = Vec::new();
        if !unknown.is_empty() {
            problems.push(format!(
                "{} does not take {}",
                self.name,
                unknown.join(", ")
            ));
        }
        if !missing.is_empty() {
            problems.push(format!("missing required: {}", missing.join(", ")));
        }
        if problems.is_empty() {
            Ok(())
        } else {
            Err(ApiError::bad(problems.join("; ")))
        }
    }
}
