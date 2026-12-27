//! The data types that the API and the stored JSON share: definitions, pages, shared items and
//! their field values. `web/src/types.ts` mirrors them.
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize, de};

use crate::{
    Audience, ComponentTypeId, ItemId, ItemTypeId, PageId, SitePath, TemplateId, audience, items,
    media, richtext, seo,
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Field {
    pub name: String,
    pub label: String,
    pub kind: FieldKind,
    pub required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub richtext: Option<richtext::Config>,
    /// The choices of a select field.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<SelectOption>,
    /// The fields of each entry in a group field.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<Field>,
    /// The types an item or items field accepts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub item_types: Vec<ItemTypeId>,
    /// The templates of the pages that the admin offers for a page or pages field. Empty offers
    /// every page. Saves accept any page, because a page can change template after it was chosen.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub templates: Vec<TemplateId>,
    /// How large a media field's image is shown, unless the site's own code says otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_size: Option<DisplaySize>,
    /// What the admin fills in when it creates something with this field. On a date field it is
    /// `today`. Values are never changed by it later, and a request that leaves them out is not
    /// filled in, since the server does not know which day it is where the editor sits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<FieldValue>,
}
/// In CSS pixels. Images are never cut in the store: a browser crops to this shape.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct DisplaySize {
    pub width: u32,
    /// Without it, the image keeps its own shape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
}
/// A kind of shared item, such as a category, teacher or site footer.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ItemType {
    pub id: ItemTypeId,
    pub name: String,
    pub description: String,
    pub fields: Vec<Field>,
}
/// The draft of content that lives outside pages. Fields reference it by ID,
/// and readers see its latest publication. Its type never changes.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Item {
    pub id: ItemId,
    pub type_id: ItemTypeId,
    pub name: String,
    #[serde(default)]
    pub fields: Fields,
    pub revision: i64,
    pub published_revision: Option<i64>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SelectOption {
    pub value: String,
    pub label: String,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    Text,
    Textarea,
    Url,
    Richtext,
    /// The `MediaId` of an image, or empty.
    Media,
    /// The `MediaId` of a PDF, or empty.
    File,
    /// `true` or `false`; missing means false.
    Boolean,
    /// A JSON number, or missing.
    Number,
    /// A `YYYY-MM-DD` calendar date, or empty.
    Date,
    /// One of the field's option values, or empty.
    Select,
    /// A `PageId`, or empty. Readers resolve it to the page's published path.
    Page,
    /// An ordered list of `PageId`s.
    Pages,
    /// A list of entries, each a map of the field's own `fields`.
    Group,
    /// The `ItemId` of a shared item, or empty. Readers resolve it to the published item.
    Item,
    /// An ordered list of shared `ItemId`s.
    Items,
}
/// Values by field name. Sorted, so exports and hashes are stable.
pub type Fields = BTreeMap<String, FieldValue>;
/// A component or group-entry field value. Its JSON shape follows the field kind:
/// a string, a boolean, a number, or an array of entries. Objects are left
/// unused so that a later version can store per-language values as one.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum FieldValue {
    Text(String),
    Boolean(bool),
    Number(serde_json::Number),
    Entries(Vec<Fields>),
    /// The IDs of a `pages` or `items` field. An empty array always parses as `Entries`,
    /// so read either kind of list through its field definition.
    Ids(Vec<String>),
}
impl FieldValue {
    /// The string value of a text-like field, if this is one.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }
}
impl From<&str> for FieldValue {
    fn from(value: &str) -> Self {
        Self::Text(value.into())
    }
}
impl From<String> for FieldValue {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}
impl PartialEq<str> for FieldValue {
    fn eq(&self, other: &str) -> bool {
        self.as_str() == Some(other)
    }
}
impl PartialEq<&str> for FieldValue {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == Some(*other)
    }
}
impl PartialEq<String> for FieldValue {
    fn eq(&self, other: &String) -> bool {
        self.as_str() == Some(other.as_str())
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ComponentType {
    pub id: ComponentTypeId,
    pub name: String,
    pub description: String,
    pub renderer: Renderer,
    pub fields: Vec<Field>,
    /// Where other components can go inside one of this type.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub regions: Vec<Region>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Renderer {
    Hero,
    Text,
    Callout,
    Cards,
    External,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Region {
    pub name: String,
    pub allowed_component_types: Vec<ComponentTypeId>,
    pub max_components: usize,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Template {
    pub id: TemplateId,
    pub name: String,
    pub description: String,
    pub regions: Vec<Region>,
    /// Fields on the page itself, such as a teaser or date, that listings filter and sort by.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<Field>,
    /// Whether the admin's page tree lists the pages below by date, newest first.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub newest_first: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Component {
    pub id: String,
    pub type_id: ComponentTypeId,
    pub region: String,
    /// The component whose region this is; `None` for a region of the page's template.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    pub fields: Fields,
    /// Kept in the draft but left out of every publication, with everything inside it.
    /// See workflow::current_content.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// Who sees the component. Missing means everyone who may read the page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shown_to: Option<audience::ShownTo>,
    /// The component this one is another version of. A visitor gets the first of them, in the
    /// order of the page, that is shown to them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_of: Option<String>,
}
/// A server that only passes a page's components on reads them as `RawValue`, their JSON text.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Page<Components = Vec<Component>> {
    pub id: PageId,
    pub title: String,
    pub slug: SitePath,
    #[serde(default)]
    pub aliases: Vec<SitePath>,
    pub template_id: TemplateId,
    pub components: Components,
    #[serde(default)]
    pub seo: seo::Seo,
    /// Values of the template's page fields.
    #[serde(default)]
    pub fields: Fields,
    /// Who may read the page once it is published. Pages from before audiences are public.
    #[serde(default)]
    pub audience: Audience,
    pub revision: i64,
    pub published_revision: Option<i64>,
}
/// Stands in for the components of a page where only the page itself is needed. Reading skips
/// them; writing gives null, which no save accepts, so it cannot empty the page.
#[derive(Debug, Clone, Serialize)]
pub struct Omitted;
impl<'de> Deserialize<'de> for Omitted {
    fn deserialize<D: de::Deserializer<'de>>(input: D) -> std::result::Result<Self, D::Error> {
        de::IgnoredAny::deserialize(input).map(|_| Self)
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Content {
    pub page: Page,
    pub template: Template,
    pub component_types: Vec<ComponentType>,
    /// Metadata of the media the page references, links included, sorted by ID.
    #[serde(default)]
    pub media: Vec<media::Media>,
    /// The published pages that the page's page fields reference, sorted by ID,
    /// resolved when the content is read so links follow moved pages.
    #[serde(default)]
    pub links: Vec<PageLink>,
    /// The live shared items that the page reaches, sorted by ID, resolved when
    /// the content is read so publishing an item changes every page that uses it.
    #[serde(default)]
    pub items: Vec<items::PublishedItem>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PageLink {
    pub id: PageId,
    pub slug: SitePath,
    pub title: String,
    /// Whom the published page is for.
    #[serde(default)]
    pub audience: Audience,
}
