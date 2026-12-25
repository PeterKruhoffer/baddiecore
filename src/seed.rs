//! Starter content for an empty database: four component types, the homepage
//! template and an unpublished Home draft. Edit this to change what a new site
//! starts with.
use std::collections::BTreeMap;

use mysql::{Pool, prelude::Queryable};

use crate::{
    Component, ComponentType, Field, FieldKind, Page, Region, Renderer, Result, SitePath, Template,
    db::{self, StoredData, TransactionMode, db_error, json},
    import, serialization, store,
};

pub(crate) fn seed(db: &Pool) -> Result<()> {
    db::transaction(db, TransactionMode::Commit, |tx| {
        let count: i64 = tx
            .query_first("SELECT count(*) FROM component_types")
            .map_err(db_error)?
            .unwrap();
        if count != 0 {
            return Ok(());
        }
        let specs = [
            (
                "hero",
                "Hero",
                Renderer::Hero,
                vec![
                    ("eyebrow", false, FieldKind::Text),
                    ("title", true, FieldKind::Text),
                    ("body", false, FieldKind::Richtext),
                    ("button_label", false, FieldKind::Text),
                    ("button_url", false, FieldKind::Url),
                    ("image", false, FieldKind::Media),
                ],
            ),
            (
                "text",
                "Text",
                Renderer::Text,
                vec![
                    ("title", true, FieldKind::Text),
                    ("body", false, FieldKind::Richtext),
                ],
            ),
            (
                "callout",
                "Callout",
                Renderer::Callout,
                vec![
                    ("title", true, FieldKind::Text),
                    ("body", false, FieldKind::Richtext),
                    ("button_label", false, FieldKind::Text),
                    ("button_url", false, FieldKind::Url),
                ],
            ),
            (
                "cards",
                "Cards",
                Renderer::Cards,
                vec![
                    ("title", true, FieldKind::Text),
                    ("cards", false, FieldKind::Group),
                ],
            ),
        ];
        let mut component_types = Vec::new();
        for (id, name, renderer, fields) in specs {
            let component_type = ComponentType {
                id: id.parse().expect("seed component type id"),
                name: name.into(),
                description: format!("{name} component type"),
                renderer,
                fields: fields
                    .into_iter()
                    .map(|(name, required, kind)| {
                        let mut field = field(name, required, kind);
                        if kind == FieldKind::Group {
                            field.fields = vec![
                                self::field("title", true, FieldKind::Text),
                                self::field("body", false, FieldKind::Textarea),
                                self::field("link", false, FieldKind::Page),
                            ];
                        }
                        field
                    })
                    .collect(),
                regions: vec![],
            };
            tx.exec_drop(
                "INSERT INTO component_types(id,data) VALUES(?,?)",
                (&component_type.id, json(&component_type)?),
            )
            .map_err(db_error)?;
            component_types.push(component_type);
        }
        let template = Template {
            id: "homepage".parse().expect("seed template id"),
            name: "Homepage".into(),
            description: "A flexible homepage".into(),
            regions: vec![Region {
                name: "main".into(),
                allowed_component_types: component_types.iter().map(|c| c.id.clone()).collect(),
                max_components: 20,
            }],
            fields: vec![],
            newest_first: false,
        };
        tx.exec_drop(
            "INSERT INTO templates(id,data) VALUES(?,?)",
            (&template.id, json(&template)?),
        )
        .map_err(db_error)?;
        let components = vec![
            Component {
                id: "welcome-hero".into(),
                type_id: "hero".parse().expect("seed component type id"),
                region: "main".into(),
                parent: None,
                fields: BTreeMap::from([
                    ("eyebrow".into(), "Welcome".into()),
                    ("title".into(), "Build your site".into()),
                    (
                        "body".into(),
                        "Edit this starter page in the admin area.".into(),
                    ),
                ]),
                hidden: false,
                shown_to: None,
                version_of: None,
            },
            Component {
                id: "welcome-text".into(),
                type_id: "text".parse().expect("seed component type id"),
                region: "main".into(),
                parent: None,
                fields: BTreeMap::from([
                    ("title".into(), "Start publishing".into()),
                    (
                        "body".into(),
                        "Add content, preview your draft, and publish when it is ready.".into(),
                    ),
                ]),
                hidden: false,
                shown_to: None,
                version_of: None,
            },
        ];
        let page = Page {
            id: "home".parse().expect("seed page id"),
            title: "Home".into(),
            slug: SitePath::root(),
            aliases: vec![],
            template_id: template.id.clone(),
            components,
            seo: Default::default(),
            fields: Default::default(),
            audience: Default::default(),
            revision: 1,
            published_revision: None,
        };
        store::save_pages(tx, std::slice::from_ref(&page), None)?;
        import::record_starter(tx, page)?;
        serialization::record_base(
            tx,
            &StoredData {
                component_types,
                templates: vec![template],
                ..StoredData::default()
            },
        )
    })
}

fn field(name: &str, required: bool, kind: FieldKind) -> Field {
    Field {
        name: name.into(),
        label: title_case(name),
        kind,
        required,
        richtext: None,
        options: Vec::new(),
        fields: Vec::new(),
        item_types: Vec::new(),
        templates: Vec::new(),
        display_size: None,
        default: None,
    }
}

fn title_case(value: &str) -> String {
    let mut chars = value.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().collect::<String>() + chars.as_str())
        .unwrap_or_default()
        .replace('_', " ")
}
