//! Templates, component types and item types: their admin handlers, and the validation that
//! checks pages and items against them.
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    hash::Hash,
};

use axum::{
    Extension,
    extract::{Path as AxumPath, State},
    http::{HeaderMap, StatusCode, header},
};
use mysql::prelude::Queryable;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};

use crate::{
    ApiError, AppState, Component, ComponentType, ComponentTypeId, Field, FieldKind, FieldValue,
    Fields, Item, ItemType, ItemTypeId, Json, Page, PageId, Region, Renderer, Result, Template,
    TemplateId,
    audience::{Audience, GroupId, ShownTo},
    auth,
    dates::is_date,
    db::{
        IDS, Locked, db_error, json, load_matching, load_naming, require_component_type,
        require_template,
    },
    items, media, member_groups, richtext, search, trash, uses,
    workflow::Access,
};

/// Which kind of definition a deletion targets.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum DefinitionKind {
    Template,
    ComponentType,
    ItemType,
}

impl DefinitionKind {
    pub(crate) fn table(self) -> &'static str {
        match self {
            Self::Template => "templates",
            Self::ComponentType => "component_types",
            Self::ItemType => "item_types",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Template => "template",
            Self::ComponentType => "component type",
            Self::ItemType => "item type",
        }
    }
}

/// A template, component type or item type. A site has few, so loading all of one kind stays
/// fast as its content grows.
pub(crate) trait Definition: DeserializeOwned {
    type Id: Clone + Eq + Hash;
    const KIND: DefinitionKind;
    fn id(&self) -> &Self::Id;
}

impl Definition for Template {
    type Id = TemplateId;
    const KIND: DefinitionKind = DefinitionKind::Template;
    fn id(&self) -> &TemplateId {
        &self.id
    }
}

impl Definition for ComponentType {
    type Id = ComponentTypeId;
    const KIND: DefinitionKind = DefinitionKind::ComponentType;
    fn id(&self) -> &ComponentTypeId {
        &self.id
    }
}

impl Definition for ItemType {
    type Id = ItemTypeId;
    const KIND: DefinitionKind = DefinitionKind::ItemType;
    fn id(&self) -> &ItemTypeId {
        &self.id
    }
}

/// Every stored definition of one kind, in ID order.
pub(crate) fn load_all<T: Definition>(db: &mut impl Queryable) -> Result<Vec<T>> {
    let query = format!("SELECT data FROM {} ORDER BY id", T::KIND.table());
    load_matching(db, &query, |_| true)
}

pub(crate) fn load_by_id<T: Definition>(db: &mut impl Queryable) -> Result<HashMap<T::Id, T>> {
    Ok(load_all::<T>(db)?
        .into_iter()
        .map(|definition| (definition.id().clone(), definition))
        .collect())
}

/// A definition about to replace its stored version.
#[derive(Clone, Copy)]
pub(crate) enum SchemaChange<'a> {
    Template(&'a Template),
    ComponentType(&'a ComponentType),
    ItemType(&'a ItemType),
}

impl<'a> From<&'a Template> for SchemaChange<'a> {
    fn from(item: &'a Template) -> Self {
        Self::Template(item)
    }
}

impl<'a> From<&'a ComponentType> for SchemaChange<'a> {
    fn from(item: &'a ComponentType) -> Self {
        Self::ComponentType(item)
    }
}

impl<'a> From<&'a ItemType> for SchemaChange<'a> {
    fn from(item: &'a ItemType) -> Self {
        Self::ItemType(item)
    }
}

impl SchemaChange<'_> {
    /// The regions of a component type. Those of a template are checked by `validate_template`.
    fn nested_regions(&self) -> &[Region] {
        match self {
            Self::ComponentType(item) => &item.regions,
            Self::Template(_) | Self::ItemType(_) => &[],
        }
    }

    pub(crate) fn fields(&self) -> &[Field] {
        match self {
            Self::Template(item) => &item.fields,
            Self::ComponentType(item) => &item.fields,
            Self::ItemType(item) => &item.fields,
        }
    }

    pub(crate) fn kind(self) -> DefinitionKind {
        match self {
            Self::Template(_) => DefinitionKind::Template,
            Self::ComponentType(_) => DefinitionKind::ComponentType,
            Self::ItemType(_) => DefinitionKind::ItemType,
        }
    }

    pub(crate) fn id(&self) -> &str {
        match self {
            Self::Template(item) => item.id.as_str(),
            Self::ComponentType(item) => item.id.as_str(),
            Self::ItemType(item) => item.id.as_str(),
        }
    }

    /// Every write also needs `check_accepted_types`, once all it may accept is stored.
    pub(crate) fn validate(self, db: &mut impl Queryable) -> Result<()> {
        match self {
            Self::Template(item) => validate_template(db, item),
            Self::ComponentType(item) => validate_component_type(item),
            Self::ItemType(item) => validate_item_type(item),
        }
    }

    pub(crate) fn json(self) -> Result<String> {
        match self {
            Self::Template(item) => json(item),
            Self::ComponentType(item) => json(item),
            Self::ItemType(item) => json(item),
        }
    }

    /// The fields of the stored definition this change would replace.
    fn stored_fields(self, db: &mut impl Queryable) -> Result<Vec<Field>> {
        Ok(match self {
            Self::Template(item) => require_template(db, &item.id)?.fields,
            Self::ComponentType(item) => require_component_type(db, &item.id)?.fields,
            Self::ItemType(item) => items::require_type(db, &item.id)?.fields,
        })
    }

    /// The `revision` of the stored definition this change would replace.
    fn stored_revision(self, db: &mut impl Queryable) -> Result<String> {
        match self {
            Self::Template(item) => revision(&require_template(db, &item.id)?),
            Self::ComponentType(item) => revision(&require_component_type(db, &item.id)?),
            Self::ItemType(item) => revision(&items::require_type(db, &item.id)?),
        }
    }
}

/// A template's or component type's revision: a digest of its content, so every way
/// of writing one, Git pushes included, changes it without keeping a counter.
pub(crate) fn revision(item: &impl Serialize) -> Result<String> {
    Ok(format!("{:x}", Sha256::digest(json(item)?)))
}

/// What a save expects to find stored.
pub(crate) enum Base {
    /// Nothing; the ID must be unused.
    New,
    /// Any version, for API clients that send no revision.
    Any,
    /// The version with this `revision`.
    Revision(String),
}

impl Base {
    /// The revision in `If-Match`, which the admin sends.
    fn from_headers(headers: &HeaderMap) -> Self {
        match headers.get(header::IF_MATCH) {
            None => Self::Any,
            Some(value) => Self::Revision(
                String::from_utf8_lossy(value.as_bytes())
                    .trim_matches('"')
                    .into(),
            ),
        }
    }
}

/// Validates and stores a template or component type, as an administrator. A dry run
/// makes every check against a snapshot and stores nothing.
pub(crate) async fn save<T>(
    state: &AppState,
    editor: auth::Editor,
    item: T,
    base: Base,
    dry_run: bool,
) -> Result<T>
where
    T: Send + 'static,
    for<'a> SchemaChange<'a>: From<&'a T>,
{
    if dry_run {
        return state
            .read_as(editor, move |db, access| {
                check_save(db, &access, SchemaChange::from(&item), &base)?;
                Ok(item)
            })
            .await;
    }
    state
        .run_as(editor, move |db, access| {
            let change = SchemaChange::from(&item);
            check_save(db, &access, change, &base)?;
            // No draft uses a new definition yet.
            let replaced = match base {
                Base::New => None,
                Base::Any | Base::Revision(_) => Some(change.stored_fields(db)?),
            };
            let table = change.kind().table();
            let statement = match base {
                Base::New => format!("INSERT INTO {table}(data,id) VALUES(?,?)"),
                Base::Any | Base::Revision(_) => format!("UPDATE {table} SET data=? WHERE id=?"),
            };
            db.exec_drop(statement, (change.json()?, change.id()))
                .map_err(db_error)?;
            if let Some(old) = replaced {
                uses::fields_changed(db, &old, change.fields())?;
            }
            Ok(item)
        })
        .await
}

fn check_save(
    db: &mut impl Queryable,
    access: &Access,
    change: SchemaChange<'_>,
    base: &Base,
) -> Result<()> {
    access.admin()?;
    let (kind, id) = (change.kind(), change.id());
    match base {
        Base::New => {
            let taken: Option<i64> = db
                .exec_first(format!("SELECT 1 FROM {} WHERE id=?", kind.table()), (id,))
                .map_err(db_error)?;
            if taken.is_some() {
                return Err(ApiError::conflict(format!(
                    "{} {id} already exists; send its revision to change it",
                    kind.name()
                )));
            }
        }
        Base::Any => {
            change.stored_revision(db)?;
        }
        Base::Revision(expected) => {
            if change.stored_revision(db)? != *expected {
                return Err(ApiError::stale_revision());
            }
        }
    }
    change.validate(db)?;
    check_accepted_types(db, change)?;
    validate_schema_change(db, change)
}

#[derive(Deserialize)]
pub(crate) struct NewTemplate {
    name: String,
    description: String,
    regions: Vec<Region>,
    #[serde(default)]
    fields: Vec<Field>,
    #[serde(default)]
    newest_first: bool,
}

pub(crate) async fn create_template(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    Json(input): Json<NewTemplate>,
) -> Result<(StatusCode, Json<Template>)> {
    let item = Template {
        id: TemplateId::new(),
        name: input.name,
        description: input.description,
        regions: input.regions,
        fields: input.fields,
        newest_first: input.newest_first,
    };
    let item = save(&state, editor, item, Base::New, false).await?;
    Ok((StatusCode::CREATED, Json(item)))
}

pub(crate) async fn update_template(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
    headers: HeaderMap,
    Json(item): Json<Template>,
) -> Result<Json<Template>> {
    if item.id != id.as_str() {
        return Err(ApiError::bad("template id does not match path"));
    }
    save(&state, editor, item, Base::from_headers(&headers), false)
        .await
        .map(Json)
}

pub(crate) async fn delete_template(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
) -> Result<StatusCode> {
    state
        .run_as(editor, move |db, access| {
            delete_in_admin(db, &access, DefinitionKind::Template, &id)?;
            Ok(StatusCode::NO_CONTENT)
        })
        .await
}

/// Deletes a definition that no draft and nothing in the trash uses. A deletion from Git skips
/// the trash, so that it cannot stop a deployment; Git can bring the same definition back.
fn delete_in_admin(
    db: &mut Locked<'_>,
    access: &Access,
    kind: DefinitionKind,
    id: &str,
) -> Result<()> {
    access.admin()?;
    delete_definition(db, kind, id)?;
    let users = trash::users_of_definition(db, kind, id)?;
    if users.is_empty() {
        return Ok(());
    }
    Err(still_used(kind, id, &users))
}

fn still_used(kind: DefinitionKind, id: &str, users: &[String]) -> ApiError {
    ApiError::conflict(format!(
        "{} {id} is still used by {}",
        kind.name(),
        users.join(", ")
    ))
}

/// `fields`, with the fields of each group's entries.
pub(crate) fn with_entry_fields(fields: &[Field]) -> impl Iterator<Item = &Field> {
    fields
        .iter()
        .flat_map(|f| std::iter::once(f).chain(&f.fields))
}

/// The names of the definitions with a field that `accepts` picks, for errors. Leaves out the
/// definition of `kind` with the ID `own`, which may accept itself.
fn accepting(
    db: &mut impl Queryable,
    kind: DefinitionKind,
    own: &str,
    accepts: impl Fn(&Field) -> bool,
) -> Result<Vec<String>> {
    let any = |fields: &[Field]| with_entry_fields(fields).any(&accepts);
    let mut users = Vec::new();
    for item in load_all::<Template>(db)? {
        if any(&item.fields) && !(kind == DefinitionKind::Template && item.id == own) {
            users.push(format!("template {}", item.name));
        }
    }
    for item in load_all::<ComponentType>(db)? {
        if any(&item.fields) {
            users.push(format!("component type {}", item.name));
        }
    }
    for item in load_all::<ItemType>(db)? {
        if any(&item.fields) && !(kind == DefinitionKind::ItemType && item.id == own) {
            users.push(format!("item type {}", item.name));
        }
    }
    Ok(users)
}

/// Delete an unused template or component type. Published snapshots keep their own copies.
pub(crate) fn delete_definition(db: &mut Locked<'_>, kind: DefinitionKind, id: &str) -> Result<()> {
    let mut users = Vec::new();
    match kind {
        DefinitionKind::ItemType => {
            users = accepting(db, kind, id, |f| f.item_types.iter().any(|t| t == id))?;
            for item in load_naming::<Item>(db, "items", &HashSet::from([id]))? {
                if item.type_id == id {
                    users.push(format!("item {}", item.name));
                }
            }
        }
        DefinitionKind::Template => {
            users = accepting(db, kind, id, |f| f.templates.iter().any(|t| t == id))?;
            users.extend(
                load_naming::<Page>(db, "pages", &HashSet::from([id]))?
                    .iter()
                    .filter(|p| p.template_id == id)
                    .map(|p| format!("page {}", p.slug)),
            );
        }
        DefinitionKind::ComponentType => {
            let templates: Vec<Template> = load_all(db)?;
            let allows = |regions: &[Region]| {
                regions
                    .iter()
                    .any(|r| r.allowed_component_types.iter().any(|c| c == id))
            };
            users.extend(
                templates
                    .iter()
                    .filter(|t| allows(&t.regions))
                    .map(|t| format!("template {}", t.name)),
            );
            users.extend(
                load_all::<ComponentType>(db)?
                    .iter()
                    .filter(|c| c.id != id && allows(&c.regions))
                    .map(|c| format!("component type {}", c.name)),
            );
            users.extend(
                load_naming::<Page>(db, "pages", &HashSet::from([id]))?
                    .iter()
                    .filter(|p| p.components.iter().any(|b| b.type_id == id))
                    .map(|p| format!("page {}", p.slug)),
            );
        }
    }
    if !users.is_empty() {
        return Err(still_used(kind, id, &users));
    }
    db.exec_drop(format!("DELETE FROM {} WHERE id=?", kind.table()), (id,))
        .map_err(db_error)?;
    if db.affected_rows() == 0 {
        return Err(ApiError::not_found());
    }
    Ok(())
}

#[derive(Deserialize)]
pub(crate) struct NewComponentType {
    name: String,
    description: String,
    renderer: Renderer,
    fields: Vec<Field>,
    #[serde(default)]
    regions: Vec<Region>,
}

pub(crate) async fn create_component_type(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    Json(input): Json<NewComponentType>,
) -> Result<(StatusCode, Json<ComponentType>)> {
    let item = ComponentType {
        id: ComponentTypeId::new(),
        name: input.name,
        description: input.description,
        renderer: input.renderer,
        fields: input.fields,
        regions: input.regions,
    };
    let item = save(&state, editor, item, Base::New, false).await?;
    Ok((StatusCode::CREATED, Json(item)))
}

pub(crate) async fn update_component_type(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
    headers: HeaderMap,
    Json(item): Json<ComponentType>,
) -> Result<Json<ComponentType>> {
    if item.id != id.as_str() {
        return Err(ApiError::bad("component type id does not match path"));
    }
    save(&state, editor, item, Base::from_headers(&headers), false)
        .await
        .map(Json)
}

pub(crate) async fn delete_component_type(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
) -> Result<StatusCode> {
    state
        .run_as(editor, move |db, access| {
            delete_in_admin(db, &access, DefinitionKind::ComponentType, &id)?;
            Ok(StatusCode::NO_CONTENT)
        })
        .await
}

#[derive(Deserialize)]
pub(crate) struct NewItemType {
    name: String,
    description: String,
    fields: Vec<Field>,
}

pub(crate) async fn create_item_type(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    Json(input): Json<NewItemType>,
) -> Result<(StatusCode, Json<ItemType>)> {
    let item = ItemType {
        id: ItemTypeId::from_name(&input.name),
        name: input.name,
        description: input.description,
        fields: input.fields,
    };
    let item = save(&state, editor, item, Base::New, false).await?;
    Ok((StatusCode::CREATED, Json(item)))
}

pub(crate) async fn update_item_type(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
    headers: HeaderMap,
    Json(item): Json<ItemType>,
) -> Result<Json<ItemType>> {
    if item.id != id.as_str() {
        return Err(ApiError::bad("item type id does not match path"));
    }
    save(&state, editor, item, Base::from_headers(&headers), false)
        .await
        .map(Json)
}

pub(crate) async fn delete_item_type(
    State(state): State<AppState>,
    Extension(editor): Extension<auth::Editor>,
    AxumPath(id): AxumPath<String>,
) -> Result<StatusCode> {
    state
        .run_as(editor, move |db, access| {
            delete_in_admin(db, &access, DefinitionKind::ItemType, &id)?;
            Ok(StatusCode::NO_CONTENT)
        })
        .await
}

/// Rejects fields that accept an item type or template, and component regions that allow a
/// component type, that does not exist. A definition may accept itself.
pub(crate) fn check_accepted_types(
    db: &mut impl Queryable,
    change: SchemaChange<'_>,
) -> Result<()> {
    let mut item_types: HashSet<String> = db
        .query("SELECT id FROM item_types")
        .map_err(db_error)?
        .into_iter()
        .collect();
    let mut templates: HashSet<String> = db
        .query("SELECT id FROM templates")
        .map_err(db_error)?
        .into_iter()
        .collect();
    match change {
        SchemaChange::ItemType(item) => _ = item_types.insert(item.id.to_string()),
        SchemaChange::Template(item) => _ = templates.insert(item.id.to_string()),
        SchemaChange::ComponentType(_) => {}
    }
    for field in with_entry_fields(change.fields()) {
        if let Some(id) = field
            .item_types
            .iter()
            .find(|id| !item_types.contains(id.as_str()))
        {
            return Err(ApiError::bad(format!(
                "field {} accepts unknown item type {id}",
                field.name
            )));
        }
        if let Some(id) = field
            .templates
            .iter()
            .find(|id| !templates.contains(id.as_str()))
        {
            return Err(ApiError::bad(format!(
                "field {} accepts unknown template {id}",
                field.name
            )));
        }
    }
    if change.nested_regions().is_empty() {
        return Ok(());
    }
    let known: HashSet<String> = db
        .query("SELECT id FROM component_types")
        .map_err(db_error)?
        .into_iter()
        .collect();
    for region in change.nested_regions() {
        for id in &region.allowed_component_types {
            if !known.contains(id.as_str()) && id != change.id() {
                return Err(ApiError::bad(format!(
                    "region {} allows unknown component type {id}",
                    region.name
                )));
            }
        }
    }
    Ok(())
}

pub(crate) fn validate_schema_change(
    db: &mut impl Queryable,
    change: SchemaChange<'_>,
) -> Result<()> {
    if let SchemaChange::ItemType(kind) = change {
        let mut items: Vec<Item> = load_naming(db, "items", &HashSet::from([kind.id.as_str()]))?;
        items.retain(|item| item.type_id == kind.id);
        let types = HashMap::from([(kind.id.clone(), kind.clone())]);
        let definitions = Definitions::load_for_items(db, &items, &types)?;
        for item in &items {
            definitions
                .validate_item(item, kind)
                .map_err(|e| ApiError(e.0, format!("item {}: {}", item.name, e.1)))?;
        }
        return Ok(());
    }
    let mut pages: Vec<Page> = load_naming(db, "pages", &HashSet::from([change.id()]))?;
    pages.retain(|page| match change {
        SchemaChange::ItemType(_) => false,
        SchemaChange::Template(t) => t.id == page.template_id,
        SchemaChange::ComponentType(c) => page.components.iter().any(|b| b.type_id == c.id),
    });
    let mut definitions = Definitions::load_types(db, &pages)?;
    match change {
        SchemaChange::Template(t) => {
            definitions.templates.insert(t.id.clone(), t.clone());
        }
        SchemaChange::ComponentType(c) => {
            definitions.component_types.insert(c.id.clone(), c.clone());
        }
        SchemaChange::ItemType(_) => {}
    }
    definitions.load_named(db, &pages)?;
    for page in &pages {
        definitions.validate(page)?;
    }
    Ok(())
}

/// How deep components nest, counting one placed directly on the page as level 1.
/// `web/src/lib/components.ts` holds the same limit for the editor.
pub(crate) const MAX_LEVELS: usize = 5;

// One operation's definitions, shared by validation and snapshot construction.
// Never retained across transactions, so schema changes need no cache invalidation.
#[derive(Default)]
pub(crate) struct Definitions {
    pub(crate) templates: HashMap<TemplateId, Template>,
    pub(crate) component_types: HashMap<ComponentTypeId, ComponentType>,
    /// Existing media that the pages reference; see `media::in_value`. Missing IDs are absent.
    pub(crate) media: HashMap<media::MediaId, media::Media>,
    /// The pages being validated, and the existing ones that their page fields name.
    pub(crate) pages: HashSet<String>,
    /// The type of each existing item that an item field names.
    pub(crate) items: HashMap<String, String>,
    /// Empty when no page being validated names a group.
    pub(crate) member_groups: HashSet<GroupId>,
}

impl Definitions {
    pub(crate) fn load(db: &mut impl Queryable, pages: &[Page]) -> Result<Self> {
        let mut definitions = Self::load_types(db, pages)?;
        definitions.load_named(db, pages)?;
        Ok(definitions)
    }

    /// As `load`, but without what the pages name, which depends on what the definitions say.
    fn load_types(db: &mut impl Queryable, pages: &[Page]) -> Result<Self> {
        let mut definitions = Self::default();
        for page in pages {
            if !definitions.templates.contains_key(&page.template_id) {
                definitions.templates.insert(
                    page.template_id.clone(),
                    require_template(db, &page.template_id)?,
                );
            }
            for component in &page.components {
                if !definitions.component_types.contains_key(&component.type_id) {
                    definitions.component_types.insert(
                        component.type_id.clone(),
                        require_component_type(db, &component.type_id)?,
                    );
                }
            }
        }
        if pages
            .iter()
            .any(|page| page.member_groups().next().is_some())
        {
            let groups = member_groups::load(db)?.groups;
            definitions.member_groups = groups.into_iter().map(|group| group.id).collect();
        }
        Ok(definitions)
    }

    /// Loads the pages, items and media that `pages` name under the current definitions.
    fn load_named(&mut self, db: &mut impl Queryable, pages: &[Page]) -> Result<()> {
        self.pages
            .extend(pages.iter().map(|page| page.id.to_string()));
        let mut linked = BTreeSet::new();
        let mut used = BTreeSet::new();
        for page in pages {
            let page_fields = self
                .templates
                .get(&page.template_id)
                .map_or(&[][..], |t| &t.fields);
            visit_page(page, page_fields, &self.component_types, |field, value| {
                linked.extend(page_ids(field, value));
            });
            used.extend(uses::of_page(page, page_fields, &self.component_types));
        }
        self.find(db, linked, &used)?;
        self.load_media(db, pages)
    }

    /// Adds those of `pages` and `items` that exist. Asks only about the ones not known yet, so
    /// that checking the whole site does not look up each of its pages.
    fn find(
        &mut self,
        db: &mut impl Queryable,
        mut pages: BTreeSet<&str>,
        items: &BTreeSet<String>,
    ) -> Result<()> {
        pages.retain(|id| !self.pages.contains(*id));
        if !pages.is_empty() {
            let query = format!("SELECT p.id FROM {IDS} JOIN pages p ON p.id=ids.id");
            let found: Vec<String> = db.exec(query, (json(&pages)?,)).map_err(db_error)?;
            self.pages.extend(found);
        }
        let items: Vec<&String> = items
            .iter()
            .filter(|id| !self.items.contains_key(*id))
            .collect();
        if !items.is_empty() {
            let query = format!("SELECT i.id,i.type_id FROM {IDS} JOIN items i ON i.id=ids.id");
            let found: Vec<(String, String)> =
                db.exec(query, (json(&items)?,)).map_err(db_error)?;
            self.items.extend(found);
        }
        Ok(())
    }

    /// What validating `items` needs, given their types. The items count as
    /// existing, so items saved together may reference each other.
    pub(crate) fn load_for_items(
        db: &mut impl Queryable,
        items: &[Item],
        types: &HashMap<ItemTypeId, ItemType>,
    ) -> Result<Self> {
        let mut definitions = Self::default();
        let mut linked = BTreeSet::new();
        let mut used = BTreeSet::new();
        for item in items {
            definitions
                .items
                .insert(item.id.to_string(), item.type_id.to_string());
            let Some(kind) = types.get(&item.type_id) else {
                continue;
            };
            visit_values(&kind.fields, &item.fields, &mut |field, value| {
                linked.extend(page_ids(field, value));
            });
            uses::collect(&kind.fields, &item.fields, &mut used);
            for id in media::referenced_values(&kind.fields, &item.fields) {
                if !definitions.media.contains_key(&id)
                    && let Some(found) = media::find(db, &id)?
                {
                    definitions.media.insert(id, found);
                }
            }
        }
        definitions.find(db, linked, &used)?;
        Ok(definitions)
    }

    pub(crate) fn validate_item(&self, item: &Item, kind: &ItemType) -> Result<()> {
        if item.name.trim().is_empty() {
            return Err(ApiError::bad("item name is required"));
        }
        validate_fields(&kind.fields, &item.fields, self, "")
    }

    /// Whether `id` is an existing item of a type that `field` accepts.
    fn accepts_item(&self, field: &Field, id: &str) -> bool {
        self.items
            .get(id)
            .is_some_and(|kind| field.item_types.iter().any(|t| t == kind.as_str()))
    }

    /// Points the page fields of `page` and its components at the new page of each old ID.
    pub(crate) fn relink(&self, page: &mut Page, ids: &HashMap<String, PageId>) {
        if let Some(template) = self.templates.get(&page.template_id) {
            relink_values(&template.fields, &mut page.fields, ids);
        }
        for component in &mut page.components {
            if let Some(component_type) = self.component_types.get(&component.type_id) {
                relink_values(&component_type.fields, &mut component.fields, ids);
            }
        }
    }

    /// Removes what a draft from the trash can no longer hold, because a page, item, option
    /// or field is gone or a region stopped taking a component, and describes each in `left_out`.
    pub(crate) fn leave_out_missing(&self, page: &mut Page, left_out: &mut Vec<String>) {
        self.leave_out_misplaced(page, left_out);
        if let Some(template) = self.templates.get(&page.template_id) {
            let place = page.title.clone();
            self.leave_out_missing_values(&template.fields, &mut page.fields, &place, left_out);
        }
        for component in &mut page.components {
            if let Some(kind) = self.component_types.get(&component.type_id) {
                let place = format!("{}, {}", page.title, kind.name);
                self.leave_out_missing_values(
                    &kind.fields,
                    &mut component.fields,
                    &place,
                    left_out,
                );
            }
        }
    }

    /// Removes the components that their region no longer takes, with everything inside them.
    fn leave_out_misplaced(&self, page: &mut Page, left_out: &mut Vec<String>) {
        let types: HashMap<&str, &ComponentTypeId> = page
            .components
            .iter()
            .map(|component| (component.id.as_str(), &component.type_id))
            .collect();
        let mut counts: HashMap<(Option<&str>, &str), usize> = HashMap::new();
        let mut counted: HashSet<&str> = HashSet::new();
        let mut reasons: HashMap<String, String> = HashMap::new();
        for component in &page.components {
            let regions = match component.parent.as_deref() {
                None => self.templates.get(&page.template_id).map(|t| &t.regions),
                Some(id) => types
                    .get(id)
                    .and_then(|kind| self.component_types.get(*kind))
                    .map(|kind| &kind.regions),
            };
            let Some(regions) = regions else { continue };
            let name = &component.region;
            let reason = match regions.iter().find(|region| region.name == *name) {
                None => format!("the region {name} no longer exists"),
                Some(region) if !region.allowed_component_types.contains(&component.type_id) => {
                    format!("the region {name} no longer allows it")
                }
                Some(region) => {
                    let count = counts
                        .entry((component.parent.as_deref(), name))
                        .or_default();
                    // The versions of a component count as one; see `validate`.
                    *count += usize::from(counted.insert(component.versions()));
                    if *count <= region.max_components {
                        continue;
                    }
                    format!(
                        "the region {name} now takes at most {}",
                        region.max_components
                    )
                }
            };
            reasons.insert(component.id.clone(), reason);
        }
        if reasons.is_empty() {
            return;
        }
        let before = page.components.clone();
        page.remove_components(|component| reasons.contains_key(&component.id));
        let kept: HashSet<&str> = page.components.iter().map(|c| c.id.as_str()).collect();
        for component in before.iter().filter(|c| !kept.contains(c.id.as_str())) {
            let Some(kind) = self.component_types.get(&component.type_id) else {
                continue;
            };
            let text = search::snippet(&search::text_of(&kind.fields, &component.fields), &[]);
            let text = if text.is_empty() {
                text
            } else {
                format!(" “{text}”")
            };
            let reason = reasons
                .get(&component.id)
                .map_or("it is inside a component that is left out", String::as_str);
            left_out.push(format!("{}, {}{text}: {reason}", page.title, kind.name));
        }
    }

    /// `place` names the page, component or item that holds `values`.
    pub(crate) fn leave_out_missing_values(
        &self,
        fields: &[Field],
        values: &mut Fields,
        place: &str,
        left_out: &mut Vec<String>,
    ) {
        values.retain(|name, _| {
            let known = fields.iter().any(|field| field.name == *name);
            if !known {
                left_out.push(format!("{place}: the field {name} no longer exists"));
            }
            known
        });
        for field in fields {
            let Some(value) = values.get_mut(&field.name) else {
                continue;
            };
            let reason = match (field.kind, value) {
                (FieldKind::Page, FieldValue::Text(id)) => (!id.is_empty()
                    && !self.pages.contains(id.as_str()))
                .then_some("links to a page that is gone"),
                (FieldKind::Item, FieldValue::Text(id)) => (!id.is_empty()
                    && !self.accepts_item(field, id))
                .then_some("uses a shared item that is gone"),
                (FieldKind::Select, FieldValue::Text(value)) => (!value.is_empty()
                    && !field.options.iter().any(|option| option.value == *value))
                .then_some("has a choice that no longer exists"),
                (FieldKind::Items, FieldValue::Ids(ids)) => {
                    let before = ids.len();
                    ids.retain(|id| self.accepts_item(field, id));
                    if ids.len() < before {
                        left_out.push(format!(
                            "{place}: {} uses shared items that are gone",
                            field.label
                        ));
                    }
                    None
                }
                (FieldKind::Group, FieldValue::Entries(entries)) => {
                    for (index, entry) in entries.iter_mut().enumerate() {
                        let place = format!("{place}, {} entry {}", field.label, index + 1);
                        self.leave_out_missing_values(&field.fields, entry, &place, left_out);
                    }
                    None
                }
                _ => None,
            };
            if let Some(reason) = reason {
                values.remove(&field.name);
                left_out.push(format!("{place}: {} {reason}", field.label));
            }
        }
    }

    fn load_media(&mut self, db: &mut impl Queryable, pages: &[Page]) -> Result<()> {
        for page in pages {
            let page_fields = self
                .templates
                .get(&page.template_id)
                .map_or(&[][..], |t| &t.fields);
            for id in media::referenced(page, page_fields, &self.component_types) {
                if !self.media.contains_key(&id)
                    && let Some(item) = media::find(db, &id)?
                {
                    self.media.insert(id, item);
                }
            }
        }
        Ok(())
    }

    pub(crate) fn validate(&self, page: &Page) -> Result<()> {
        if page.title.trim().is_empty() {
            return Err(ApiError::bad("title is required"));
        }
        let mut aliases = HashSet::new();
        for alias in &page.aliases {
            if alias == &page.slug || !aliases.insert(alias) {
                return Err(ApiError::bad(
                    "aliases must be unique and different from the page path",
                ));
            }
        }
        if let Some(image) = &page.seo.image
            && !self.media.get(image).is_some_and(media::Media::is_image)
        {
            return Err(ApiError::bad(
                "social image must reference an uploaded image",
            ));
        }
        let names_no_group = matches!(&page.audience, Audience::Groups(groups) if groups.is_empty())
            || page
                .components
                .iter()
                .any(|c| matches!(&c.shown_to, Some(ShownTo::Groups(groups)) if groups.is_empty()));
        if names_no_group {
            return Err(ApiError::bad("choose at least one member group"));
        }
        if let Some(id) = page
            .member_groups()
            .find(|id| !self.member_groups.contains(id))
        {
            return Err(ApiError::bad(format!(
                "there is no member group {}; an administrator adds it under Organization",
                String::from(id.clone())
            )));
        }
        let template = self
            .templates
            .get(&page.template_id)
            .ok_or_else(ApiError::not_found)?;
        validate_fields(&template.fields, &page.fields, self, "")?;
        let mut components: HashMap<&str, &Component> = HashMap::new();
        for component in &page.components {
            if component.id.trim().is_empty()
                || components.insert(&component.id, component).is_some()
            {
                return Err(ApiError::bad("component ids must be non-empty and unique"));
            }
        }
        // Two components may have regions of the same name, so a count belongs to one place.
        let mut counts: HashMap<(Option<&str>, &str), usize> = HashMap::new();
        // A visitor gets one of the versions of a component, so together they count as one.
        let mut places: HashMap<&str, (Option<&str>, &str)> = HashMap::new();
        for component in &page.components {
            let regions = match &component.parent {
                None => &template.regions,
                Some(_) => &self.parent_type(component, &components)?.regions,
            };
            let region = regions
                .iter()
                .find(|r| r.name == component.region)
                .ok_or_else(|| ApiError::bad(format!("unknown region: {}", component.region)))?;
            if !region.allowed_component_types.contains(&component.type_id) {
                return Err(ApiError::bad(format!(
                    "component type {} is not allowed in region {}",
                    component.type_id, component.region
                )));
            }
            let place = (component.parent.as_deref(), component.region.as_str());
            let count = counts.entry(place).or_default();
            match places.insert(component.versions(), place) {
                None => *count += 1,
                Some(other) if other == place => {}
                Some(_) => {
                    return Err(ApiError::bad(
                        "the versions of a component must be in the same region",
                    ));
                }
            }
            if *count > region.max_components {
                return Err(ApiError::bad(format!(
                    "region {} exceeds maximum",
                    region.name
                )));
            }
            let component_type = self
                .component_types
                .get(&component.type_id)
                .ok_or_else(ApiError::not_found)?;
            validate_component(component, component_type, self)?;
        }
        Ok(())
    }

    /// The type of the component that `component` is in, after checking that following
    /// parents from there ends at the page within `MAX_LEVELS`.
    fn parent_type(
        &self,
        component: &Component,
        components: &HashMap<&str, &Component>,
    ) -> Result<&ComponentType> {
        let parent_of = |child: &Component| {
            let id = child.parent.as_deref()?;
            Some(components.get(id).copied().ok_or_else(|| {
                ApiError::bad(format!(
                    "component {} is inside {id}, which is not on the page",
                    child.id
                ))
            }))
        };
        let mut ancestors = 0;
        let mut at = component;
        while let Some(parent) = parent_of(at) {
            at = parent?;
            ancestors += 1;
            if ancestors >= MAX_LEVELS {
                return Err(ApiError::bad(format!(
                    "component {} is more than {MAX_LEVELS} levels deep, or inside itself",
                    component.id
                )));
            }
        }
        let parent = parent_of(component).ok_or_else(ApiError::not_found)??;
        self.component_types
            .get(&parent.type_id)
            .ok_or_else(ApiError::not_found)
    }
}

/// `ids`, and every component type that can go inside one of those, at any depth.
pub(crate) fn with_nested_types<'a>(
    ids: impl Iterator<Item = &'a ComponentTypeId>,
    component_types: &'a [ComponentType],
) -> HashSet<ComponentTypeId> {
    let mut next: Vec<&ComponentTypeId> = ids.collect();
    let mut found = HashSet::new();
    while let Some(id) = next.pop() {
        if found.insert(id.clone())
            && let Some(component_type) = component_types.iter().find(|c| c.id == *id)
        {
            let regions = component_type.regions.iter();
            next.extend(regions.flat_map(|r| &r.allowed_component_types));
        }
    }
    found
}

/// Calls `visit` with every field that has a value in `values`, including the
/// fields of each group entry, in definition order.
pub(crate) fn visit_values<'f, 'v>(
    fields: &'f [Field],
    values: &'v Fields,
    visit: &mut impl FnMut(&'f Field, &'v FieldValue),
) {
    for field in fields {
        let Some(value) = values.get(&field.name) else {
            continue;
        };
        visit(field, value);
        if let FieldValue::Entries(entries) = value {
            for entry in entries {
                visit_values(&field.fields, entry, visit);
            }
        }
    }
}

/// The page IDs in the value of a page or pages field; none for other kinds.
pub(crate) fn page_ids<'v>(
    field: &Field,
    value: &'v FieldValue,
) -> impl Iterator<Item = &'v str> + use<'v> {
    let ids = match (field.kind, value) {
        (FieldKind::Page, FieldValue::Text(id)) if !id.is_empty() => std::slice::from_ref(id),
        (FieldKind::Pages, FieldValue::Ids(ids)) => ids,
        _ => &[],
    };
    ids.iter().map(String::as_str)
}

/// Points page fields at the page that `ids` gives for their value, group entries included.
fn relink_values(fields: &[Field], values: &mut Fields, ids: &HashMap<String, PageId>) {
    for field in fields {
        match values.get_mut(&field.name) {
            Some(FieldValue::Text(id)) if field.kind == FieldKind::Page => {
                if let Some(new) = ids.get(id) {
                    *id = new.to_string();
                }
            }
            Some(FieldValue::Ids(linked)) if field.kind == FieldKind::Pages => {
                for id in linked {
                    if let Some(new) = ids.get(id) {
                        *id = new.to_string();
                    }
                }
            }
            Some(FieldValue::Entries(entries)) => {
                for entry in entries {
                    relink_values(&field.fields, entry, ids);
                }
            }
            _ => {}
        }
    }
}

/// Calls `visit` with each value in `page`'s page fields, defined by `page_fields`, and in its
/// components under `component_types`, group entries included. Components of unknown component
/// types are skipped.
pub(crate) fn visit_page<'v>(
    page: &'v Page,
    page_fields: &[Field],
    component_types: &HashMap<ComponentTypeId, ComponentType>,
    mut visit: impl FnMut(&Field, &'v FieldValue),
) {
    visit_values(page_fields, &page.fields, &mut visit);
    for component in &page.components {
        if let Some(component_type) = component_types.get(&component.type_id) {
            visit_values(&component_type.fields, &component.fields, &mut visit);
        }
    }
}

fn validate_component(
    component: &Component,
    component_type: &ComponentType,
    definitions: &Definitions,
) -> Result<()> {
    validate_fields(&component_type.fields, &component.fields, definitions, "")
}

/// What item fields hold, for errors.
const ITEM_SHAPE: &str = "existing shared items of a type it accepts";

/// `prefix` names the enclosing group entry in errors, such as `faq entry 2 `.
fn validate_fields(
    fields: &[Field],
    values: &Fields,
    definitions: &Definitions,
    prefix: &str,
) -> Result<()> {
    for key in values.keys() {
        if !fields.iter().any(|f| &f.name == key) {
            return Err(ApiError::bad(format!("unknown field: {prefix}{key}")));
        }
    }
    for field in fields {
        let name = format!("{prefix}{}", field.name);
        let wrong_type = |shape: &str| ApiError::bad(format!("field {name} must be {shape}"));
        let empty = match (field.kind, values.get(&field.name)) {
            (_, None) => true,
            (FieldKind::Boolean, Some(FieldValue::Boolean(_))) => false,
            (FieldKind::Boolean, Some(_)) => return Err(wrong_type("true or false")),
            (FieldKind::Number, Some(FieldValue::Number(_))) => false,
            (FieldKind::Number, Some(_)) => return Err(wrong_type("a number")),
            (FieldKind::Group, Some(FieldValue::Entries(entries))) => {
                for (index, entry) in entries.iter().enumerate() {
                    let prefix = format!("{name} entry {} ", index + 1);
                    validate_fields(&field.fields, entry, definitions, &prefix)?;
                }
                entries.is_empty()
            }
            (FieldKind::Group, Some(_)) => return Err(wrong_type("a list of entries")),
            // JSON cannot tell an empty list of IDs from an empty group.
            (FieldKind::Pages | FieldKind::Items, Some(FieldValue::Entries(entries)))
                if entries.is_empty() =>
            {
                true
            }
            (FieldKind::Pages | FieldKind::Items, Some(FieldValue::Ids(ids))) => {
                let mut seen = HashSet::new();
                for id in ids {
                    if field.kind == FieldKind::Pages {
                        if !definitions.pages.contains(id) {
                            return Err(wrong_type("existing pages"));
                        }
                    } else if !definitions.accepts_item(field, id) {
                        return Err(wrong_type(ITEM_SHAPE));
                    }
                    if !seen.insert(id) {
                        return Err(ApiError::bad(format!("field {name} lists {id} twice")));
                    }
                }
                ids.is_empty()
            }
            (FieldKind::Pages, Some(_)) => return Err(wrong_type("a list of page IDs")),
            (FieldKind::Items, Some(_)) => return Err(wrong_type("a list of item IDs")),
            (_, Some(FieldValue::Text(text))) => !validate_text(field, &name, text, definitions)?,
            (_, Some(_)) => return Err(wrong_type("a string")),
        };
        if field.required && empty {
            return Err(ApiError::bad(format!("field {name} is required")));
        }
    }
    Ok(())
}

/// Validates the string value of a text-like field; returns whether it has content.
fn validate_text(field: &Field, name: &str, text: &str, definitions: &Definitions) -> Result<bool> {
    let value = text.trim();
    let uploaded = || media::MediaId::parse(value).and_then(|id| definitions.media.get(&id));
    let check_links = || {
        if media::in_value(field, text)
            .iter()
            .all(|id| definitions.media.contains_key(id))
        {
            return Ok(());
        }
        Err(ApiError::bad(format!(
            "field {name} links to a file that is not in the media library"
        )))
    };
    if field.kind == FieldKind::Richtext {
        let has_content = richtext::validate(text, field.richtext.as_ref())?;
        return check_links().map(|()| has_content);
    }
    if value.is_empty() {
        return Ok(false);
    }
    let valid = match field.kind {
        FieldKind::Url => {
            validate_link(value)?;
            return check_links().map(|()| true);
        }
        FieldKind::Media => uploaded().is_some_and(media::Media::is_image),
        FieldKind::File => uploaded().is_some_and(|media| !media.is_image()),
        FieldKind::Date => is_date(value),
        FieldKind::Select => field.options.iter().any(|option| option.value == text),
        FieldKind::Page => definitions.pages.contains(text),
        FieldKind::Item => definitions.accepts_item(field, text),
        _ => true,
    };
    if valid {
        return Ok(true);
    }
    Err(ApiError::bad(match field.kind {
        FieldKind::Media => format!("field {name} must reference an uploaded image"),
        FieldKind::File => format!("field {name} must reference an uploaded PDF"),
        FieldKind::Date => format!("field {name} must be a date such as 2026-12-31"),
        FieldKind::Select => format!("field {name} must be one of its options"),
        FieldKind::Item => format!("field {name} must be {ITEM_SHAPE}"),
        _ => format!("field {name} must reference an existing page"),
    }))
}

pub(crate) fn validate_component_type(item: &ComponentType) -> Result<()> {
    if item.name.trim().is_empty() {
        return Err(ApiError::bad("component type name is required"));
    }
    validate_regions(&item.regions)?;
    validate_field_definitions(&item.fields, false)
}

fn validate_item_type(item: &ItemType) -> Result<()> {
    if item.name.trim().is_empty() {
        return Err(ApiError::bad("item type name is required"));
    }
    validate_field_definitions(&item.fields, false)?;
    validate_query_names("item field", &item.fields)
}

/// A default is a value that needs nothing else to exist: no page, item, file or rich text.
fn validate_default(field: &Field, default: &FieldValue) -> Result<()> {
    let valid = match (field.kind, default) {
        (FieldKind::Text | FieldKind::Textarea, FieldValue::Text(text)) => !text.trim().is_empty(),
        (FieldKind::Url, FieldValue::Text(url)) => return validate_url(url.trim()),
        (FieldKind::Date, FieldValue::Text(date)) => date == "today",
        (FieldKind::Select, FieldValue::Text(value)) => {
            field.options.iter().any(|option| option.value == *value)
        }
        (FieldKind::Boolean, FieldValue::Boolean(_))
        | (FieldKind::Number, FieldValue::Number(_)) => true,
        _ => false,
    };
    if valid {
        return Ok(());
    }
    Err(ApiError::bad(format!(
        "field {} has a default it cannot take: a text, URL, yes/no, number or select field takes one of its own values, a date field takes today, and other fields take none",
        field.name
    )))
}

fn validate_field_definitions(fields: &[Field], in_group: bool) -> Result<()> {
    let mut names = HashSet::new();
    for field in fields {
        if field.name.trim().is_empty()
            || field.label.trim().is_empty()
            || !names.insert(&field.name)
        {
            return Err(ApiError::bad("field names must be non-empty and unique"));
        }
        if let Some(config) = &field.richtext {
            if field.kind != FieldKind::Richtext {
                return Err(ApiError::bad("richtext options require a richtext field"));
            }
            config.validate()?;
        }
        if field.kind == FieldKind::Boolean && field.required {
            return Err(ApiError::bad("boolean fields cannot be required"));
        }
        if field.kind == FieldKind::Select {
            let mut values = HashSet::new();
            if field.options.is_empty()
                || !field.options.iter().all(|option| {
                    !option.value.trim().is_empty()
                        && !option.label.trim().is_empty()
                        && values.insert(&option.value)
                })
            {
                return Err(ApiError::bad(
                    "select fields need options with unique non-empty values and labels",
                ));
            }
        } else if !field.options.is_empty() {
            return Err(ApiError::bad("options require a select field"));
        }
        let references_items = matches!(field.kind, FieldKind::Item | FieldKind::Items);
        if references_items == field.item_types.is_empty() {
            return Err(ApiError::bad(
                "item fields need at least one accepted item type, and other fields take none",
            ));
        }
        if !matches!(field.kind, FieldKind::Page | FieldKind::Pages) && !field.templates.is_empty()
        {
            return Err(ApiError::bad("only page and pages fields take templates"));
        }
        if let Some(size) = &field.display_size {
            if field.kind != FieldKind::Media {
                return Err(ApiError::bad("only media fields take a display size"));
            }
            let sides = [Some(size.width), size.height];
            if !sides
                .iter()
                .flatten()
                .all(|side| (1..=10_000).contains(side))
            {
                return Err(ApiError::bad(
                    "a display size is 1 to 10000 pixels wide and high",
                ));
            }
        }
        if let Some(default) = &field.default {
            validate_default(field, default)?;
        }
        if field.kind == FieldKind::Group {
            if in_group || field.fields.is_empty() {
                return Err(ApiError::bad(
                    "group fields need fields for their entries and cannot contain other groups",
                ));
            }
            validate_field_definitions(&field.fields, true)?;
        } else if !field.fields.is_empty() {
            return Err(ApiError::bad(
                "only a group field can have fields of its own",
            ));
        }
    }
    Ok(())
}

fn validate_regions(regions: &[Region]) -> Result<()> {
    let mut names = HashSet::new();
    for region in regions {
        if region.name.trim().is_empty() || !names.insert(&region.name) {
            return Err(ApiError::bad("region names must be non-empty and unique"));
        }
        if region.max_components == 0 {
            return Err(ApiError::bad("region maximum must be positive"));
        }
    }
    Ok(())
}

fn validate_template(db: &mut impl Queryable, item: &Template) -> Result<()> {
    if item.name.trim().is_empty() {
        return Err(ApiError::bad("template name is required"));
    }
    validate_regions(&item.regions)?;
    for region in &item.regions {
        for id in &region.allowed_component_types {
            require_component_type(db, id)?;
        }
    }
    validate_field_definitions(&item.fields, false)?;
    validate_query_names("page field", &item.fields)
}

fn validate_query_names(what: &str, fields: &[Field]) -> Result<()> {
    for field in fields {
        if !is_page_field_name(&field.name) {
            return Err(ApiError::bad(format!(
                "{what} {} must be 1–64 lowercase letters, numbers or underscores, starting with a letter",
                field.name
            )));
        }
    }
    Ok(())
}

/// Page and item field names appear in query parameters such as `field.date.gte`, so they
/// avoid dots and anything that needs escaping.
fn is_page_field_name(name: &str) -> bool {
    name.len() <= 64
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// Where a link may point: what `validate_url` takes, or an email address or phone number.
pub(crate) fn validate_link(value: &str) -> Result<()> {
    let written = value.bytes().all(|b| !b.is_ascii_control())
        && !value.contains(|c: char| c.is_whitespace() || c == '\\');
    let known = value.split_once(':').is_some_and(|(scheme, rest)| {
        // `mailto:?subject=…` lets the reader choose who gets the message.
        (scheme.eq_ignore_ascii_case("mailto") && (rest.starts_with('?') || rest.contains('@')))
            || (scheme.eq_ignore_ascii_case("tel") && rest.contains(|c: char| c.is_ascii_digit()))
    });
    if written && known {
        return Ok(());
    }
    validate_url(value).map_err(|_not_a_url| {
        ApiError::bad(
            "a link must be a relative path, an http/https URL, or a mailto: or tel: address",
        )
    })
}

pub(crate) fn validate_url(value: &str) -> Result<()> {
    if value
        .chars()
        .any(|character| character.is_control() || character.is_whitespace() || character == '\\')
    {
        return Err(ApiError::bad(
            "URL must be a relative path or an http/https URL",
        ));
    }
    if value.starts_with('/') && !value.starts_with("//") {
        return Ok(());
    }
    let parsed = value.parse::<axum::http::Uri>().ok();
    if parsed.as_ref().is_some_and(|uri| {
        matches!(uri.scheme_str(), Some("http" | "https"))
            && uri
                .authority()
                .is_some_and(|authority| !authority.host().is_empty())
    }) {
        Ok(())
    } else {
        Err(ApiError::bad(
            "URL must be a relative path or an http/https URL",
        ))
    }
}
