//! Templates, component types and item types: loading, checking, saving and deleting them, and
//! their admin handlers. `src/validation.rs` checks pages and items against them.
use std::{
    collections::{HashMap, HashSet},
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
    ApiError, AppState, ComponentType, ComponentTypeId, Field, FieldKind, FieldValue, Item,
    ItemType, ItemTypeId, Json, Page, Region, Renderer, Result, Template, TemplateId, auth,
    db::{
        Locked, db_error, json, load_matching, load_naming, require_component_type,
        require_template,
    },
    fields::with_entry_fields,
    items, trash, uses,
    validation::{Definitions, validate_url},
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
    fn fields(&self) -> &[Field];
}

impl Definition for Template {
    type Id = TemplateId;
    const KIND: DefinitionKind = DefinitionKind::Template;
    fn id(&self) -> &TemplateId {
        &self.id
    }
    fn fields(&self) -> &[Field] {
        &self.fields
    }
}

impl Definition for ComponentType {
    type Id = ComponentTypeId;
    const KIND: DefinitionKind = DefinitionKind::ComponentType;
    fn id(&self) -> &ComponentTypeId {
        &self.id
    }
    fn fields(&self) -> &[Field] {
        &self.fields
    }
}

impl Definition for ItemType {
    type Id = ItemTypeId;
    const KIND: DefinitionKind = DefinitionKind::ItemType;
    fn id(&self) -> &ItemTypeId {
        &self.id
    }
    fn fields(&self) -> &[Field] {
        &self.fields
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

/// The fields of the definition with this ID, or none when it is not in `definitions`.
pub(crate) fn fields_of<'a, T: Definition>(
    definitions: &'a HashMap<T::Id, T>,
    id: &T::Id,
) -> &'a [Field] {
    definitions.get(id).map_or(&[], T::fields)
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
